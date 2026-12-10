//! ADR 2026-12-10-evaluation-record-wake: 親の途中評価の最終の記録で案件の controller を起こす wake `evaluation_recorded`
//! の試験（接頭辞 `goal_loop_eval_wake_`）。`goal_loop_impl_e2e_strategy_pivot.rs` の子 module で、その [`Pilot`] の台本
//! （戦略 v1・v2 の文書・人の承認・Critic・評価の side run）をそのまま使う。LLM は 0、本番の DB・config・daemon に触れない。
//!
//! 守る不変条件（既存の試験では検出できない理由）:
//! - `goal_loop_eval_wake_final_record_wakes_once_and_nothing_else`: 案件の root の `ArtifactProduced` のうち、最終の記録
//!   （`parent_checkpoint::evaluation_decision_id` が `Some`）の event 1 件だけが wake `evaluation_recorded` を 1 件作る
//!   （key `evaluation_recorded:<root>:<event id>`）。試行の記録・他の成果物・案件の無い task・root でない task は 0 件、
//!   同じ event の再配送で増えない、mode `off` の案件には入らない、外からの入力として数えない。既存の `project_wake_kind_*`
//!   は kind ごとに 1 種の event しか流さず、`ArtifactProduced` を流す試験は無い（wake を作らないことも確かめていない）。
//! - `goal_loop_eval_wake_review_failed_pivot_without_cron_launches_attempt_2`: cron の wake が無い案件（試行の daemon と同じ）で、
//!   9b の経路（試行 1 の root が review 不合格 → v2 の承認 → 途中評価の side run）の最終の記録の後の tick が
//!   `pc/checkpoint/act` と `pc/review-failed/strategy-next` を判断し、試行 2 の root を起票する。既存の
//!   `goal_loop_strategy_root_pivot_review_failed_v1_root_then_v2_root_runs_the_other_candidate` は評価の後を 6 時間ごとの
//!   cron の wake で進めるので、評価の記録が controller を起こさない不具合（WU standin-e2e-b の stub の試行が `end=wall_limit`
//!   で切れた原因）を検出しなかった。

use super::*;
use task_core::project_wake::is_external_input;

impl Pilot {
    /// [`Pilot::run_until`] と同じ 5 分刻みで `until` 秒まで流すが、cron の wake を入れない（試行の daemon には案件の cron の
    /// job が無い）。tick は event 由来の wake と `next_wake_at` だけで起きる。
    fn run_without_cron(&mut self, until: i64) {
        self.tick_once();
        while self.secs() < until {
            self.env.advance(STEP_SECS);
            self.tick_once();
        }
    }

    fn wakes_of(&self, kind: ProjectWakeKind) -> Vec<task_core::project_wake::ProjectWake> {
        self.store
            .project_wakes_all(&self.id())
            .unwrap()
            .into_iter()
            .filter(|w| w.kind == kind)
            .collect()
    }
}

/// `task` の成果物 `name` の `ArtifactProduced` の全体の event id（`events.id`。wake の key と `source_event_id` が使う）。
fn artifact_event_id(store: &SqliteStore, task: TaskId, name: &str) -> u64 {
    store
        .events_since(0, 100_000)
        .unwrap()
        .into_iter()
        .rev()
        .find_map(|row| match row.event {
            Event::ArtifactProduced { artifact, .. }
                if row.task_id == task && artifact.name == name =>
            {
                Some(row.id)
            }
            _ => None,
        })
        .expect("the ArtifactProduced event")
}

/// 成果物 `name` の `ArtifactProduced` を `task` に追記し、全体の event id を返す。
fn produce(store: &SqliteStore, task: &Task, name: &str) -> u64 {
    store
        .append_event(
            task.id,
            &Event::ArtifactProduced {
                run_id: "eval-run".into(),
                artifact: task_core::ArtifactRef {
                    name: name.into(),
                    path: format!("artifacts/{name}"),
                    sha256: "0".repeat(64),
                    kind: "file".into(),
                    declared: true,
                },
            },
        )
        .unwrap();
    artifact_event_id(store, task.id, name)
}

fn wakes_of_kind(store: &SqliteStore, p: &Project, kind: ProjectWakeKind) -> Vec<String> {
    store
        .project_wakes_all(&p.id.to_string())
        .unwrap()
        .into_iter()
        .filter(|w| w.kind == kind)
        .map(|w| w.wake_key)
        .collect()
}

#[tokio::test]
async fn goal_loop_eval_wake_final_record_wakes_once_and_nothing_else() {
    let env = Env::new();
    let store = env.open();
    let p = project(&store, Some(ControllerMode::Enabled));
    let off = project(&store, Some(ControllerMode::Off));
    let mut d = env.daemon(&store, "i1", none());
    prime(&mut d);
    let before = store.latest_event_id().unwrap();
    let root = root_task(&env, &store, &p, Status::Failed);
    let decision = "01M9EVALWAKE0000000000000D";
    // 評価の試行の記録・root の他の成果物・root でない task（root の子）の最終の記録・案件の無い task の最終の記録。
    produce(&store, &root, &pc::attempt_artifact_name(decision, 1));
    produce(&store, &root, "out/report.md");
    let mut child = new_task(env.dir.path(), Check::Reviewer, 0);
    child.project_id = Some(p.id);
    child.parent_id = Some(root.id);
    store.create_task(&child, vec![]).unwrap();
    produce(&store, &child, &pc::evaluation_artifact_name(decision));
    let loose = new_task(env.dir.path(), Check::Reviewer, 0);
    store.create_task(&loose, vec![]).unwrap();
    produce(&store, &loose, &pc::evaluation_artifact_name(decision));
    // mode off の案件の root の最終の記録。
    let off_root = root_task(&env, &store, &off, Status::Failed);
    produce(&store, &off_root, &pc::evaluation_artifact_name(decision));
    // 案件の root の最終の記録（1 件だけ wake になる）。
    let final_event = produce(&store, &root, &pc::evaluation_artifact_name(decision));
    let key = format!("evaluation_recorded:{}:{final_event}", root.id);
    assert!(!is_external_input(
        ProjectWakeKind::EvaluationRecorded,
        &key
    ));

    tick(&mut d);
    let wakes = store.project_wakes_all(&p.id.to_string()).unwrap();
    assert_eq!(wakes.len(), 1, "{wakes:?}");
    assert_eq!(wakes[0].kind, ProjectWakeKind::EvaluationRecorded);
    assert_eq!(wakes[0].wake_key, key);
    assert_eq!(wakes[0].source_event_id, Some(final_event as i64));
    assert_eq!(
        wakes[0].source_ref.as_deref(),
        Some(root.id.to_string().as_str())
    );
    assert!(
        store
            .project_wakes_all(&off.id.to_string())
            .unwrap()
            .is_empty(),
        "mode off takes no wake"
    );

    // 再配送: 全体の cursor を event の前に戻して取り込み直しても 1 件のまま。
    for _ in 0..3 {
        store
            .feed_cursor_set(
                crate::dispatcher::cron_tick::project_wake::PROJECT_WAKE_CURSOR,
                &before.to_string(),
            )
            .unwrap();
        tick(&mut d);
        env.advance(31);
        tick(&mut d);
    }
    assert_eq!(
        wakes_of_kind(&store, &p, ProjectWakeKind::EvaluationRecorded),
        vec![key]
    );
    assert_eq!(store.project_wakes_all(&p.id.to_string()).unwrap().len(), 1);
    assert!(
        store
            .project_wakes_all(&off.id.to_string())
            .unwrap()
            .is_empty()
    );
    // wake は controller の評価を 1 回起こし、消費される。
    assert_one_decide_of(&env, ProjectWakeKind::EvaluationRecorded);
    assert_eq!(pending_wakes(&store, &p), 0);
}

/// 付記 2026-12-09 (3)(5) の 9b の経路を cron の wake なしで通す: 試行 1 の root が決定的 check の不合格で review に落ちて
/// failed → `pc/review-failed/strategy-replan` → 台本の CoS の v2（A を反証、B を selected）→ 人の承認・Critic →
/// `pc/checkpoint/evaluate` → 評価の side run の最終の記録 → wake `evaluation_recorded` → `pc/checkpoint/act` →
/// `pc/review-failed/strategy-next` で試行 2 の root（B）。
#[tokio::test]
async fn goal_loop_eval_wake_review_failed_pivot_without_cron_launches_attempt_2() {
    let test = "goal_loop_eval_wake_review_failed_pivot_without_cron_launches_attempt_2";
    let input = exp_b_group("unmet-a9-c08");
    let outcome = input.outcomes[0].0.clone();
    let Some(mut p) = Pilot::e2e_checked(test, &input) else {
        return;
    };

    // 1. 承認済みの戦略 v1（selected A）と試行 1 の root。
    let s1 = p.approved_v1().await;
    let (doc1, v1) = (s1.doc.clone(), &s1.v1);
    p.run_without_cron(p.secs() + HOUR);
    let roots = p.controller_roots(doc1.id);
    assert_eq!(roots.len(), 1, "{:?}", p.rules());
    let root = roots[0].clone();

    // 2. 本物の review で決定的 check が落ちて failed。9b が CoS に次の版を頼む。
    p.fail_by_review(&root).await;
    let before_failure = p.decisions().len();
    p.run_without_cron(p.secs() + HOUR);
    let rules: Vec<String> = p
        .decisions_after(before_failure)
        .into_iter()
        .map(|(_, r, _)| r)
        .collect();
    assert!(
        rules
            .iter()
            .any(|r| r == "pc/review-failed/strategy-replan"),
        "{rules:?}"
    );

    // 3. 台本の CoS の v2（A を root の review の不合格で反証、B を selected）・人の承認・Critic の合格。
    let ended = format!("の決定的 check（{REVIEW_CHECK}）が落ちて review で不合格になった");
    let refute_in = Refute {
        ended: &ended,
        label: "v1 の root の final review の決定的 check",
        references: json!([{"kind": "task", "task_id": root.id.to_string()}]),
    };
    let s2 = p
        .approved_v2(&root, v1, "pc/review-failed/strategy-replan", &refute_in)
        .await;
    let (doc2, v2) = (s2.doc.clone(), &s2.v2);

    // 4. 規則 6b の `pc/checkpoint/evaluate`（v2 の反証の trigger）。
    let before_v2 = p.decisions().len();
    p.run_without_cron(p.secs() + HOUR);
    let (evaluate_id, _, _) = p
        .decisions_after(before_v2)
        .into_iter()
        .find(|(_, rule, _)| rule == "pc/checkpoint/evaluate")
        .unwrap_or_else(|| panic!("規則 6b evaluates the failed root: {:?}", p.rules()));
    assert_eq!(p.controller_roots(doc1.id).len(), 1);

    // 5. 評価の side run（stub reviewer）。最終の記録が wake `evaluation_recorded` を 1 件作る。
    let evaluation = json!({
        "schema": pc::EVALUATION_SCHEMA,
        "verdict": "off_track", "next": "pivot",
        "axes": {"execution": "partial", "epistemic": "advanced", "goal": "not_met"},
        "measured": [], "learned": [],
        "refuted": [{
            "hypothesis": "h-cycle-edges",
            "statement": format!("A（{A}）を実行した root は決定的 check が落ちて review で不合格になり、v2 が反証 {REFUTE} で A を却下した"),
            "references": [
                {"kind": "task", "task_id": root.id.to_string()},
                {"kind": "artifact", "task_id": doc2.id.to_string(), "name": v2.name, "sha256": v2.sha256}
            ]
        }],
        "uncertainty": [],
        "reason": "v1 の root は決定的 check の不合格で review に落ちた。A の仮説は反証され、v2 が B を選んだ",
    });
    let record = p.run_evaluation(&root, &evaluate_id, evaluation).await;
    assert_eq!(record["status"], "checked", "{record}");
    let final_name = pc::evaluation_artifact_name(&evaluate_id);
    let final_event = artifact_event_id(&p.store, root.id, &final_name);

    // 6. cron の wake も外からの wake も入れずに流す。評価の記録の wake の tick で規則 1d の `pc/checkpoint/act`、
    //    続いて 9b の `pc/review-failed/strategy-next` が試行 2 の root を起票する。
    let evaluated = p.decisions().len();
    p.run_without_cron(p.secs() + HOUR);
    let after_eval = p.decisions_after(evaluated);
    let after_rules: Vec<String> = after_eval.iter().map(|(_, r, _)| r.clone()).collect();
    let eval_wakes = p.wakes_of(ProjectWakeKind::EvaluationRecorded);
    assert_eq!(eval_wakes.len(), 1, "{eval_wakes:?}");
    assert_eq!(
        eval_wakes[0].wake_key,
        format!("evaluation_recorded:{}:{final_event}", root.id)
    );
    let act_id = after_eval
        .iter()
        .find(|(_, r, _)| r == "pc/checkpoint/act")
        .map(|(id, _, _)| id.clone())
        .unwrap_or_else(|| panic!("規則 1d acts on the evaluation: {after_rules:?}"));
    assert_eq!(
        eval_wakes[0].consumed_by.as_deref(),
        Some(act_id.as_str()),
        "the evaluation record wakes the act: {after_rules:?}"
    );
    let pos = |r: &str| {
        after_rules
            .iter()
            .position(|x| x == r)
            .unwrap_or_else(|| panic!("{r}: {after_rules:?}"))
    };
    assert!(
        pos("pc/checkpoint/act") < pos("pc/review-failed/strategy-next"),
        "{after_rules:?}"
    );
    let roots = p.controller_roots(doc1.id);
    assert_eq!(roots.len(), 2, "{after_rules:?}");
    let launch2 = p.launch_actions().last().cloned().unwrap();
    assert_eq!(
        launch2["root"]["key"],
        json!(format!("outcome:{outcome}:2"))
    );
    assert_eq!(launch2["root"]["refs"], json!([v2.strategy_ref()]));
    let meta2 = task_ops::project_snapshot::root_strategy_ref(&p.store, &roots[1])
        .unwrap()
        .expect("the attempt 2 records the strategy");
    assert_eq!(meta2.candidate.as_deref(), Some(B));
    assert!(
        p.wakes_of(ProjectWakeKind::Cron).is_empty(),
        "no cron wake in this test"
    );
}
