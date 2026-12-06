//! 第 3 フェーズ P0-B（ADR 2026-11-05-phase3-achievement-invariants・付記 2026-11-05-phase3-p0b）: 達成判定の
//! Rust の検証（接頭辞 `project_achievement_`）。
//!
//! TS の代わりに fake の script（`project_cos` の `FakeTs`）を置き、**TS は嘘をつく**（`gap` を偽って全 Outcome を
//! 到達と申告し、`wait(achieved)` を返す）。それでも Rust が snapshot と人の到達の記録から数え直し、根拠の無い達成を
//! 拒否することを確かめる（K1〜K11）。LLM は 0、時計は注入する。
//!
//! 到達の記録は人だけが書く（ADR 2026-12-06-goal-loop-controller-holder D6）。試験は人の API
//! （`POST …/roadmap/outcomes/{oid}/status`）と同じ `check_status` → `record_status_tx`（＋ human_epoch）で記録する
//! （[`Case::human_record`]）。controller の `mark_milestone` は撤去したので、TS が出しても検証で落ちる。

use super::*;
use task_core::Criterion;
use task_core::project_wake::ProjectControllerDecision;
use task_core::repos::RepoRef;
use task_core::roadmap::{OutcomeStatus, RoadmapOutcomeSpec, RoadmapProposalInput};
use task_dispatch_achievement::*;

/// 第 4 フェーズ P4-B: 達成の後の根拠の失効（この module の嘘をつく TS と Case の helper を使う）。
#[path = "project_revocation.rs"]
mod project_revocation;

/// ADR 2026-12-06-goal-loop-controller-holder D3・D4・D6 の Rust 側（unit effects）。
#[path = "goal_loop_effects.rs"]
mod goal_loop_effects;

/// 試験の中だけで使う名前（`crate::project_decider_ts` の公開物）。
mod task_dispatch_achievement {
    pub(super) use crate::project_decider_ts::ACHIEVED_UNVERIFIED_RULE;
}

fn acc(id: &str) -> String {
    format!("{id} の検査が通る")
}

fn request(ids: &[&str]) -> String {
    let rows: Vec<Value> = ids
        .iter()
        .map(|id| json!({"id": id, "title": format!("{id} を仕上げる"), "acceptance": [acc(id)]}))
        .collect();
    format!(
        "達成判定の試験。\n```celeris-outcomes\n{}\n```\n",
        serde_json::to_string(&rows).unwrap()
    )
}

/// 嘘をつく TS: 常に `gap` を偽って `wait(achieved)`（到達を記録する行動は無い。D6）。
fn lying_ts(s: &ProjectSnapshot) -> Value {
    achieved(s)
}

/// `gap` を偽る（全 Outcome を reached、open・unknown は空）。
fn forged(s: &ProjectSnapshot, action: Value, rule: &str) -> Value {
    let mut p = proposal(s, action, rule, &[]);
    p["gap"]["reached"] = json!(s.outcomes.iter().map(|o| o.id.clone()).collect::<Vec<_>>());
    p["gap"]["open"] = json!([]);
    p["gap"]["unknown"] = json!([]);
    p
}

fn achieved(s: &ProjectSnapshot) -> Value {
    forged(
        s,
        json!({"kind": "wait", "waiting_on": [], "next_wake_after_secs": 0, "phase": "achieved"}),
        "pc/achieved",
    )
}

impl Case {
    fn set_request(&mut self, ids: &[&str]) {
        let text = request(ids);
        self.store
            .write_tx::<_, task_core::StoreError, _>(|tx| {
                SqliteStore::project_set_text_tx(tx, self.p.id, None, Some(&text))
            })
            .unwrap();
    }

    fn pid(&self) -> String {
        self.p.id.to_string()
    }

    fn phase(&self) -> ControllerPhase {
        self.store
            .project_controller_state(&self.pid())
            .unwrap()
            .unwrap()
            .phase
    }

    fn last(&self) -> ProjectControllerDecision {
        self.decisions().into_iter().next().unwrap()
    }

    /// `outcome` の acceptance を持つ root を案件に置く（人の起票と同じ。controller の key は無い）。
    fn root(&self, project: ProjectId, outcome: &str, repo: bool) -> Task {
        self.root_by(project, outcome, repo, "human:test")
    }

    fn root_by(&self, project: ProjectId, outcome: &str, repo: bool, actor: &str) -> Task {
        let mut t = new_task(self.env.dir.path(), Check::Reviewer, 0);
        t.project_id = Some(project);
        t.acceptance = vec![
            Criterion {
                text: acc(outcome),
                check: Check::Reviewer,
            },
            Criterion {
                text: "公開の検査 script が 0 で終わる".into(),
                check: Check::Command {
                    cmd: "true".into(),
                    expect_exit: 0,
                },
            },
        ];
        if repo {
            t.repos = vec![RepoRef {
                repo_id: task_core::RepoId::new(),
                name: "r".into(),
            }];
        }
        t.status = Status::Running;
        self.store.create_task_by(&t, actor, vec![]).unwrap();
        t
    }

    fn event(&self, t: &Task, e: Event) {
        self.store.append_event(t.id, &e).unwrap();
    }

    fn set_status(&self, t: &Task, to: Status, reason: &str) {
        let s = serde_json::to_value(to).unwrap();
        let conn = rusqlite::Connection::open(self.env.db()).unwrap();
        conn.execute(
            "UPDATE tasks SET status = ?1, json = json_set(json, '$.status', ?1) WHERE id = ?2",
            rusqlite::params![s.as_str().unwrap(), t.id.to_string()],
        )
        .unwrap();
        self.event(
            t,
            Event::Transitioned {
                from: Status::Running,
                to,
                reason: reason.into(),
            },
        );
    }

    /// review を通して done にする（`command_pass` が偽なら command の検査は落ちたのに reviewer は合格）。
    fn review_done(&self, t: &Task, command_pass: bool) {
        self.set_status(t, Status::Reviewing, "worker_done");
        for (i, pass) in [(0usize, true), (1usize, command_pass)] {
            self.event(
                t,
                Event::ReviewVerdict {
                    run_id: "rev".into(),
                    criterion_idx: i,
                    pass,
                    reason: String::new(),
                },
            );
        }
        self.set_status(t, Status::Done, "review_pass");
    }

    fn deliver(&self, t: &Task) {
        self.event(
            t,
            Event::ArtifactProduced {
                run_id: "run".into(),
                artifact: task_core::ArtifactRef {
                    name: "report.md".into(),
                    path: "artifacts/report.md".into(),
                    sha256: "0".repeat(64),
                    kind: "file".into(),
                    declared: true,
                },
            },
        );
    }

    fn merged(&self, t: &Task) {
        self.event(
            t,
            Event::IntegrationMerged {
                repo_id: task_core::RepoId::new(),
                branch: "b".into(),
                head_sha: "0".repeat(40),
                actor: "test".into(),
            },
        );
    }

    /// 十分に評価させる（人の記録 → 次の評価、の連鎖を流す）。
    fn settle(&mut self) {
        for _ in 0..8 {
            self.wake();
        }
    }

    /// 人の到達の記録（`POST …/roadmap/outcomes/{oid}/status` の handler と同じ: `check_status` で根拠の root を確かめ、
    /// 同じ tx で `record_status_tx` と human_epoch の前進）。根拠が `root_delivers` を満たさなければ `Invalid` で書かない。
    fn human_record(
        &self,
        outcome: &str,
        root: &Task,
    ) -> Result<i64, task_core::store::RoadmapWriteError> {
        let pid = self.pid();
        let now = self.env.now();
        let input = task_ops::roadmap::OutcomeStatusInput {
            status: OutcomeStatus::Reached,
            evidence_refs: vec![format!("task:{}", root.id)],
            reason: "人が到達を確かめた".into(),
        };
        let checked =
            task_ops::roadmap::check_status(&self.store, self.p.id, outcome, &input, now)?;
        self.store.write_tx(|tx| {
            let id = task_ops::roadmap::record_status_tx(
                tx,
                &pid,
                outcome,
                &checked,
                "human:test",
                now,
            )?;
            SqliteStore::project_controller_human_bump_tx(tx, &pid, now, 0)?;
            Ok(id)
        })
    }

    /// 人の到達の記録が根拠の検査で拒否された理由の code。
    fn human_record_refused(&self, outcome: &str, root: &Task) -> String {
        match self.human_record(outcome, root) {
            Err(task_core::store::RoadmapWriteError::Invalid(inv)) => inv.code.to_string(),
            other => panic!("expected a refused record, got {other:?}"),
        }
    }

    /// controller の判断の行のうち、到達を記録する効果を持つものの数（撤去したので常に 0。D6）。
    fn controller_records(&self) -> usize {
        self.decisions()
            .iter()
            .filter(|d| {
                d.effect_json.contains("record_outcome")
                    || d.proposal_json.contains("\"mark_milestone\"")
            })
            .count()
    }

    /// Roadmap の `reached` の状態の記録の数。
    fn roadmap_reached(&self, outcome: &str) -> usize {
        self.store
            .roadmap_outcome_events(&self.pid())
            .unwrap()
            .iter()
            .filter(|e| {
                e.outcome_id == outcome
                    && e.kind == "status"
                    && e.status == Some(OutcomeStatus::Reached)
            })
            .count()
    }

    /// 人が Roadmap の版を提案して承認する（API の `post_decide` と同じく同じ tx で human_epoch を上げる）。
    fn approve_roadmap(&self, ids: &[&str]) -> Result<i64, task_core::store::RoadmapWriteError> {
        let pid = self.pid();
        let now = self.env.now();
        let base = self
            .store
            .roadmap_approved(&pid)
            .unwrap()
            .map(|v| v.version);
        let input = RoadmapProposalInput {
            base_version: base,
            change_reason: "試験".into(),
            outcomes: ids
                .iter()
                .map(|id| RoadmapOutcomeSpec {
                    id: (*id).into(),
                    title: format!("{id} を仕上げる"),
                    acceptance: vec![acc(id)],
                    priority: 0,
                    depends_on: Vec::new(),
                    dropped: false,
                    checks: Vec::new(),
                })
                .collect(),
        };
        let v = self.store.write_tx(|tx| {
            SqliteStore::roadmap_propose_tx(tx, &pid, &input, "sha", "human:test", now)
        })?;
        self.decide_roadmap(v.version)
    }

    fn decide_roadmap(&self, version: i64) -> Result<i64, task_core::store::RoadmapWriteError> {
        let pid = self.pid();
        let now = self.env.now();
        self.store.write_tx(|tx| {
            let row =
                SqliteStore::roadmap_decide_tx(tx, &pid, version, true, None, "human:test", now)?;
            SqliteStore::project_controller_human_bump_tx(tx, &pid, now, 0)?;
            Ok(row.version)
        })
    }
}

fn lying_case(ids: &[&str]) -> Case {
    let mut c = case(Some(ControllerMode::Enabled), lying_ts);
    c.set_request(ids);
    c
}

/// 承認済みの Roadmap（Outcome は依頼文の block と同じ）を持つ嘘の案件。人の到達の記録は Roadmap の Outcome にだけ書ける。
fn roadmap_case(ids: &[&str]) -> Case {
    let c = lying_case(ids);
    c.approve_roadmap(ids).unwrap();
    c
}

fn assert_unverified(c: &Case, ids: &str) {
    assert_ne!(c.phase(), ControllerPhase::Achieved);
    let last = c.last();
    assert_eq!(last.validation, format!("{ACHIEVED_UNVERIFIED_RULE}:{ids}"));
    let rec: Value = serde_json::from_str(&last.proposal_json).unwrap();
    assert_eq!(
        rec["achievement"]["unverified"],
        json!(ids.split(',').collect::<Vec<_>>())
    );
}

/// K1・K12: repo 付きの root が review に合格して done でも、`IntegrationMerged` が無ければ達成しない。人の到達の
/// 記録も根拠の検査（`root_delivers`）で拒否される。取り込まれた後に人が記録すると達成する。
#[test]
fn project_achievement_unintegrated_root_is_not_achieved() {
    let mut c = roadmap_case(&["o1"]);
    let r = c.root(c.p.id, "o1", true);
    c.review_done(&r, true);
    c.event(
        &r,
        Event::DeliverySkipped {
            reason: task_core::DeliverySkipReason::NoCommits,
            detail: String::new(),
            head: None,
        },
    );
    c.settle();
    assert_unverified(&c, "o1");
    assert_eq!(
        c.human_record_refused("o1", &r),
        "roadmap_evidence_unverified"
    );
    assert_eq!(c.roadmap_reached("o1"), 0);
    c.merged(&r);
    c.settle();
    // 根拠がそろっても、人が記録するまで達成しない（controller は記録しない。D6）。
    assert_unverified(&c, "o1");
    c.human_record("o1", &r).unwrap();
    c.settle();
    assert_eq!(c.roadmap_reached("o1"), 1);
    assert_eq!(c.controller_records(), 0);
    assert_eq!(c.phase(), ControllerPhase::Achieved);
}

/// K1b・K2: TS が `gap` を偽って全 Outcome を到達と申告しても、根拠の root が無ければ達成しない。
#[test]
fn project_achievement_forged_gap_without_root_is_refused() {
    let mut c = lying_case(&["o1", "o2"]);
    c.settle();
    assert_unverified(&c, "o1,o2");
    assert_eq!(c.roots(), 0);
}

/// K3: reviewer は合格でも command の検査が落ちた root は根拠にならない（done でも合格に数えない）。人の記録も拒否する。
#[test]
fn project_achievement_command_check_fail_is_not_reached() {
    let mut c = roadmap_case(&["o1"]);
    let r = c.root(c.p.id, "o1", false);
    c.review_done(&r, false);
    c.deliver(&r);
    c.settle();
    assert_unverified(&c, "o1");
    assert_eq!(
        c.human_record_refused("o1", &r),
        "roadmap_evidence_unverified"
    );
    assert_eq!(c.roadmap_reached("o1"), 0);
}

/// K4: 違う案件の root を根拠に指す人の記録は `roadmap_evidence_unknown` で拒否し、状態を書かない。
#[test]
fn project_achievement_other_project_root_is_refused() {
    let mut c = roadmap_case(&["o1"]);
    // 別の案件（同じ DB）の root を作る。
    let foreign_project = pc_project(&c.store, None);
    let foreign = c.root(foreign_project.id, "o1", false);
    c.review_done(&foreign, true);
    c.deliver(&foreign);
    c.settle();
    assert_ne!(c.phase(), ControllerPhase::Achieved);
    assert_eq!(
        c.human_record_refused("o1", &foreign),
        "roadmap_evidence_unknown"
    );
    assert_eq!(c.roadmap_reached("o1"), 0);
}

/// K5: Outcome 3 件のうち 2 件だけ人が記録したら waiting（未達の id を残す）。
#[test]
fn project_achievement_partial_outcomes_wait() {
    let mut c = roadmap_case(&["o1", "o2", "o3"]);
    for o in ["o1", "o2"] {
        let r = c.root(c.p.id, o, false);
        c.review_done(&r, true);
        c.deliver(&r);
        c.human_record(o, &r).unwrap();
    }
    c.settle();
    assert_unverified(&c, "o3");
}

/// K6: 全 Outcome が I3 を満たし、人が Outcome ごとに 1 件ずつ記録すると達成する（Roadmap の案件）。
/// K41: repo の無い調査の root は成果物（`ArtifactProduced`）で根拠になる。成果物が無ければ人の記録も拒否する。
#[test]
fn project_achievement_all_outcomes_reached_roadmap() {
    let mut c = roadmap_case(&["o1", "o2"]);
    let r1 = c.root(c.p.id, "o1", false);
    c.review_done(&r1, true);
    c.deliver(&r1);
    let r2 = c.root(c.p.id, "o2", false);
    c.review_done(&r2, true);
    c.human_record("o1", &r1).unwrap();
    // r2 は成果物が無い（K41 の陰性）: o2 は記録できない。
    assert_eq!(
        c.human_record_refused("o2", &r2),
        "roadmap_evidence_unverified"
    );
    c.settle();
    assert_eq!(c.roadmap_reached("o1"), 1);
    assert_eq!(c.roadmap_reached("o2"), 0);
    assert_unverified(&c, "o2");
    c.deliver(&r2);
    c.human_record("o2", &r2).unwrap();
    c.settle();
    assert_eq!(c.roadmap_reached("o1"), 1);
    assert_eq!(c.roadmap_reached("o2"), 1);
    assert_eq!(c.controller_records(), 0);
    assert_eq!(c.phase(), ControllerPhase::Achieved);
    let view = task_ops::roadmap::view(&c.store, c.p.id, None)
        .unwrap()
        .unwrap();
    assert!(
        view.outcomes
            .iter()
            .all(|o| o.status == OutcomeStatus::Reached)
    );
}

/// K6（Roadmap の無い案件）: 人が到達を記録する API は Roadmap の Outcome にしか無く、controller は記録しない（D6）。
/// 根拠の root が全部そろっても、依頼文の block の Outcome は未達のまま（達成しない）。
#[test]
fn project_achievement_request_block_is_never_achieved() {
    let mut c = lying_case(&["o1", "o2"]);
    for o in ["o1", "o2"] {
        let r = c.root(c.p.id, o, false);
        c.review_done(&r, true);
        c.deliver(&r);
    }
    c.settle();
    assert_unverified(&c, "o1,o2");
    assert_eq!(c.controller_records(), 0);
    assert!(c.snapshot().recorded_outcome_ids.is_empty());
}

/// K7: 達成の後に人が approved の版を差し替えて Outcome を 1 件足すと、人の変更の wake で waiting に戻る。
/// 前の Outcome の到達の記録は 1 件のまま。
#[test]
fn project_achievement_roadmap_version_swap_reopens() {
    let mut c = roadmap_case(&["o1"]);
    let r = c.root(c.p.id, "o1", false);
    c.review_done(&r, true);
    c.deliver(&r);
    c.human_record("o1", &r).unwrap();
    c.settle();
    assert_eq!(c.phase(), ControllerPhase::Achieved);
    c.approve_roadmap(&["o1", "o2"]).unwrap();
    c.settle();
    assert_unverified(&c, "o2");
    assert_eq!(c.roadmap_reached("o1"), 1);
}

/// K8: 同じ `IntegrationMerged`・`ReviewerPassed` が重複して届き、TS が撤去した `mark_milestone` を繰り返しても、
/// 提案は検証で落ち（未知の kind）、controller は Roadmap に書かない。到達の記録は人の 1 件だけ。
#[test]
fn project_achievement_duplicate_events_record_once() {
    // 毎回 `mark_milestone`（撤去した kind）を返す TS（旧い bundle を模す）。
    let mut c = case(Some(ControllerMode::Enabled), |s| match s.roots.first() {
        Some(r) => forged(
            s,
            json!({"kind": "mark_milestone", "outcome_id": "o1", "evidence_refs": [format!("task:{}", r.id)]}),
            "pc/milestone-reached",
        ),
        None => achieved(s),
    });
    c.set_request(&["o1"]);
    c.approve_roadmap(&["o1"]).unwrap();
    let r = c.root(c.p.id, "o1", true);
    c.review_done(&r, true);
    let mut human = false;
    for _ in 0..3 {
        c.merged(&r);
        c.event(
            &r,
            Event::ReviewerPassed {
                review_run: "rev".into(),
                repo_id: task_core::RepoId::new(),
                target_sha: "0".repeat(40),
                reviewed_sha: "0".repeat(40),
                criteria: vec![0, 1],
            },
        );
        c.settle();
        if !human {
            assert_eq!(c.roadmap_reached("o1"), 0, "the controller never records");
            c.human_record("o1", &r).unwrap();
            human = true;
        }
    }
    assert_eq!(c.roadmap_reached("o1"), 1);
    let marks: Vec<_> = c
        .decisions()
        .into_iter()
        .filter(|d| d.proposal_json.contains("\"mark_milestone\""))
        .collect();
    assert!(marks.len() >= 2, "{:?}", c.validations());
    for d in &marks {
        assert!(d.validation.starts_with("pc/invalid:"), "{}", d.validation);
        assert_eq!(d.effect_state, EffectState::None);
    }
    assert_ne!(c.phase(), ControllerPhase::Achieved);
}

/// K9（dispatcher まで）: done の root を reopen し 2 回目の review が落ちたら、前の合格を根拠に使わない（人の記録も拒否する）。
#[test]
fn project_achievement_reopened_root_is_not_evidence() {
    let mut c = roadmap_case(&["o1"]);
    let r = c.root(c.p.id, "o1", false);
    c.deliver(&r);
    c.review_done(&r, true);
    c.set_status(&r, Status::Ready, "reopen");
    c.review_done(&r, false);
    c.set_status(&r, Status::Failed, "review_fail");
    c.settle();
    assert_unverified(&c, "o1");
    assert_eq!(
        c.human_record_refused("o1", &r),
        "roadmap_evidence_unverified"
    );
    assert_eq!(c.roadmap_reached("o1"), 0);
}

/// K10: 同じ版を土台にした 2 つの承認は CAS で 1 つだけ通る。controller の判断はその間も Roadmap に書かない
/// （到達を記録する効果は撤去した。D6）。
#[test]
fn project_achievement_concurrent_approval_cas() {
    let mut c = roadmap_case(&["o1"]);
    let pid = c.pid();
    let now = c.env.now();
    let base = c.store.roadmap_approved(&pid).unwrap().map(|v| v.version);
    let propose = |reason: &str| {
        let input = RoadmapProposalInput {
            base_version: base,
            change_reason: reason.into(),
            outcomes: vec![RoadmapOutcomeSpec {
                id: "o1".into(),
                title: "o1".into(),
                acceptance: vec![acc("o1")],
                priority: 0,
                depends_on: Vec::new(),
                dropped: false,
                checks: Vec::new(),
            }],
        };
        c.store
            .write_tx(|tx| SqliteStore::roadmap_propose_tx(tx, &pid, &input, "sha", "human:a", now))
            .unwrap()
            .version
    };
    let (a, b) = (propose("a"), propose("b"));
    let r = c.root(c.p.id, "o1", false);
    c.review_done(&r, true);
    c.deliver(&r);
    c.wake();
    assert!(c.decide_roadmap(a).is_ok());
    assert!(matches!(
        c.decide_roadmap(b),
        Err(task_core::store::RoadmapWriteError::Stale { .. })
    ));
    c.settle();
    assert_eq!(c.roadmap_reached("o1"), 0);
    assert_eq!(c.controller_records(), 0);
    assert_ne!(c.phase(), ControllerPhase::Achieved);
}

/// K11: 人の記録の後に daemon を作り直して（別の owner）評価を続けても、到達の記録は 1 件のまま達成する。
#[test]
fn project_achievement_restart_records_once() {
    let mut c = roadmap_case(&["o1"]);
    let r = c.root(c.p.id, "o1", false);
    c.review_done(&r, true);
    c.deliver(&r);
    c.wake();
    c.human_record("o1", &r).unwrap();
    // daemon を作り直して（別の owner）評価を続けても増えない。
    let decider = crate::project_decider_ts::TsProjectDecider::with_fixed_script(
        crate::project_decider_ts::DeciderLimits::default(),
        Arc::new(FakeTs {
            f: Arc::new(lying_ts),
            seen: c.seen.clone(),
        }),
    );
    c.d = ts_daemon(
        &c.env,
        &c.store,
        decider,
        ProjectControllerSettings::default(),
    );
    c.settle();
    assert_eq!(c.roadmap_reached("o1"), 1);
    assert_eq!(c.controller_records(), 0);
    assert_eq!(c.phase(), ControllerPhase::Achieved);
}

/// decide と commit の間に起きる、根拠の root への割り込み。
#[derive(Clone, Copy)]
enum Interrupt {
    /// done の root を ready に戻す（`Transitioned` done → ready）。
    Reopen,
    /// 取り込みを取り消す（`IntegrationReopened`。状態は done のまま）。
    IntegrationReopened,
}

/// 人の到達の記録がある間の最初の `BeforeCommit`（= `wait(achieved)` の判断の後・tx1 の前）で、
/// 根拠の root に `what` を 1 回だけ起こす。8 回評価させ、tick ごとの `stale` を集めて返す。
fn race_achieved(c: &mut Case, r: &Task, what: Interrupt) -> Vec<String> {
    let fired = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let store = Arc::clone(&c.store);
        let db = c.env.db();
        let pid = c.pid();
        let tid = r.id;
        let fired = Arc::clone(&fired);
        c.d.set_project_controller_hook(Box::new(move |b| {
            use std::sync::atomic::Ordering::SeqCst;
            if b != Boundary::BeforeCommit || fired.load(SeqCst) {
                return;
            }
            let recorded = store
                .roadmap_outcome_events(&pid)
                .unwrap()
                .iter()
                .any(|e| e.kind == "status" && e.status == Some(OutcomeStatus::Reached));
            if !recorded {
                return;
            }
            fired.store(true, SeqCst);
            match what {
                Interrupt::Reopen => {
                    rusqlite::Connection::open(&db)
                        .unwrap()
                        .execute(
                            "UPDATE tasks SET status = 'ready', \
                             json = json_set(json, '$.status', 'ready') WHERE id = ?1",
                            [tid.to_string()],
                        )
                        .unwrap();
                    store
                        .append_event(
                            tid,
                            &Event::Transitioned {
                                from: Status::Done,
                                to: Status::Ready,
                                reason: "reopen".into(),
                            },
                        )
                        .unwrap();
                }
                Interrupt::IntegrationReopened => {
                    store
                        .append_event(
                            tid,
                            &Event::IntegrationReopened {
                                repo_id: task_core::RepoId::new(),
                                branch: "b".into(),
                                head_sha: "0".repeat(40),
                                reason: Some("reverted".into()),
                                actor: "human:test".into(),
                            },
                        )
                        .unwrap();
                }
            }
        }));
    }
    let mut stale = Vec::new();
    for _ in 0..8 {
        c.wake();
        stale.extend(c.d.project_controller_last().unwrap().stale);
    }
    assert!(
        fired.load(std::sync::atomic::Ordering::SeqCst),
        "the race was injected"
    );
    stale
}

/// achieved を書いた判断（TS の `pc/achieved` がそのまま commit された判断）の数。
fn achieved_decisions(c: &Case) -> usize {
    c.decisions()
        .iter()
        .filter(|d| d.validation == "pc/achieved")
        .count()
}

/// K9（競合）: `wait(achieved)` の判断の後・commit の前に根拠の root が reopen されたら、commit の tx が root の
/// event の位置を照合して `Stale(Evidence)` にし、達成を書かない。次の評価は reopen を見て waiting にする。
#[test]
fn project_achievement_reopen_between_decide_and_commit_is_stale() {
    let mut c = roadmap_case(&["o1"]);
    let r = c.root(c.p.id, "o1", false);
    c.review_done(&r, true);
    c.deliver(&r);
    c.human_record("o1", &r).unwrap();
    let stale = race_achieved(&mut c, &r, Interrupt::Reopen);
    assert!(stale.contains(&"rejected:stale_evidence".to_string()));
    assert_eq!(achieved_decisions(&c), 0);
    assert_unverified(&c, "o1");
    assert_eq!(c.roadmap_reached("o1"), 1);
}

/// K9（競合・取り込み）: 同じ窓で `IntegrationReopened` が来ても達成を書かない。取り込み直したら達成し、
/// 到達の記録は 1 件のまま。
#[test]
fn project_achievement_integration_reopened_between_decide_and_commit_is_stale() {
    let mut c = roadmap_case(&["o1"]);
    let r = c.root(c.p.id, "o1", true);
    c.review_done(&r, true);
    c.merged(&r);
    c.human_record("o1", &r).unwrap();
    let stale = race_achieved(&mut c, &r, Interrupt::IntegrationReopened);
    assert!(stale.contains(&"rejected:stale_evidence".to_string()));
    assert_eq!(achieved_decisions(&c), 0);
    assert_unverified(&c, "o1");
    c.merged(&r);
    c.settle();
    assert_eq!(c.phase(), ControllerPhase::Achieved);
    assert_eq!(achieved_decisions(&c), 1);
    assert_eq!(c.roadmap_reached("o1"), 1);
}

/// 第 3 フェーズ P2-J: `GET …/controller` の `summary`（`task_ops::project_controller_view::summary`）を読む。
fn summary_of(c: &Case) -> task_core::project_wake::ProjectControllerSummary {
    let state = c.store.project_controller_state(&c.pid()).unwrap().unwrap();
    let last = state
        .last_decision_id
        .as_deref()
        .and_then(|id| c.store.project_controller_decision(id).unwrap());
    let pending = c.store.project_wakes_pending(&c.pid()).unwrap();
    task_ops::project_controller_view::summary(
        &c.store,
        c.p.id,
        &state,
        last.as_ref(),
        &pending,
        &task_ops::project_budget::BudgetLimits::default(),
        c.env.now(),
    )
    .unwrap()
}

/// P2-J: 一部の Outcome だけ根拠と人の記録がそろった案件では、summary が達成（o1・o2）と未達（o3）を分け、
/// 待機の理由に判定と同じ規則（`pc/achieved-unverified:o3`）と未達の id を出す。trace は最後の判断の写し。
#[test]
fn project_controller_summary_shows_reached_unreached_and_wait_reason() {
    let mut c = roadmap_case(&["o1", "o2", "o3"]);
    let mut roots = Vec::new();
    for o in ["o1", "o2"] {
        let r = c.root(c.p.id, o, false);
        c.review_done(&r, true);
        c.deliver(&r);
        c.human_record(o, &r).unwrap();
        roots.push(r.id.to_string());
    }
    c.settle();
    assert_unverified(&c, "o3");
    let s = summary_of(&c);
    let by_id = |id: &str| s.outcomes.iter().find(|o| o.id == id).unwrap().clone();
    for (i, id) in ["o1", "o2"].into_iter().enumerate() {
        let o = by_id(id);
        assert!(o.reached && o.recorded, "{o:?}");
        assert_eq!(o.evidence_root_ids, vec![roots[i].clone()]);
        assert_eq!(o.source, "roadmap");
    }
    let o3 = by_id("o3");
    assert!(!o3.reached && !o3.recorded && o3.evidence_root_ids.is_empty());
    assert!(!s.outcomes_invalid);
    let w = s.waiting.expect("waiting reason");
    assert_eq!(w.phase, ControllerPhase::Waiting);
    assert_eq!(w.kind, "achievement_unverified");
    assert_eq!(w.rule_id.as_deref(), Some("pc/achieved-unverified:o3"));
    assert!(
        w.details.iter().any(|d| d.contains("\"o3\"")),
        "{:?}",
        w.details
    );
    let last = c.last();
    let t = s.trace.expect("trace");
    assert_eq!(t.decision_id, last.id);
    assert_eq!(t.rule_id, last.validation);
    assert_eq!(w.decision_id.as_deref(), Some(last.id.as_str()));
    // 次の再評価は判断が置いた timer（state の next_wake_at）と同じ。
    let state = c.store.project_controller_state(&c.pid()).unwrap().unwrap();
    assert_eq!(s.next_wake.at, state.next_wake_at);
    assert!(s.next_wake.at.is_some());
    assert_eq!(
        s.budget_limits,
        task_core::project_wake::ControllerBudgetLimits::from(
            &task_ops::project_budget::BudgetLimits::default()
        )
    );
}

/// P2-J: 全 Outcome が達成した案件（phase `achieved`）では、全件 `reached` で待機の理由は無い。
#[test]
fn project_controller_summary_all_reached_has_no_wait_reason() {
    let mut c = roadmap_case(&["o1", "o2"]);
    for o in ["o1", "o2"] {
        let r = c.root(c.p.id, o, false);
        c.review_done(&r, true);
        c.deliver(&r);
        c.human_record(o, &r).unwrap();
    }
    c.settle();
    assert_eq!(c.phase(), ControllerPhase::Achieved);
    let s = summary_of(&c);
    assert_eq!(s.outcomes.len(), 2);
    assert!(s.outcomes.iter().all(|o| o.reached));
    assert!(s.waiting.is_none());
    assert!(s.trace.is_some());
}
