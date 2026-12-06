//! ADR 2026-12-06-goal-loop-controller-holder D7 の前半（unit e2e-a、接頭辞 `goal_loop_impl_e2e_a_`）。
//!
//! 実験 A の 4 入力（旧 v1 の全 done・未達の木、a9 の C06・C08 の最終の木、grader 合格の対照）を、[`Pilot`]（一時 DB・本物の
//! dispatcher の controller の tick・control-ts の `buildBundle` で作った本物の TS bundle・仮想時刻・`start_daemon` で再起動）に
//! 流す。C06・C08・対照の root は本物の final review（`review_task` と `on_review_finished`）を通し、暗黙の条件 goal_grader は
//! dispatcher の設定の構造体 `config.execution.goal_grader_script` に repo の `scripts/dev/goal-loop-eval/grader_input.py` を
//! 入れて `GoalGrader::for_task` が組む（ADR D2）。束と判定は実験 A の `inputs/`（C08 は子 3 の examples）を root の成果物 dir の
//! `goal-grader/<outcome id>/` に置く。旧 v1 は判定を置かない（grader 無し）。LLM は 0、本番の DB・config・daemon に触れない。
//!
//! 守る不変条件（既存の試験では検出できない理由）:
//! - 未達の 3 入力は `pc/achieved` にも Roadmap の `reached` にもならず、受信箱の行に理由（grader の `not_reached` と判定の参照、
//!   または grader 無し）・次の行動・再開条件が残る。対照は `pc/reach-record` まで進み、controller は Roadmap に書かない。
//!   既存の `long_horizon_pilot_` は判定の結果の file を台本で置き（`Pilot::grade`）、check-verdict を本物の final review で
//!   通さない。`goal_grader_` は review の単体で、controller の tick と受信箱を通さない。
//! - 再起動 2 回の後で効果（root の起票・escalate・受信箱の行・CoS 入力・Roadmap の記録）の重複 0。
//! - 5 種の key（attempts_exhausted・root_failed・no_progress・r1_stall・grader_not_reached）に人が答えた後、48 時間の仮想時刻で
//!   同じ key の待ち・同じ問いが続かず、ADR D4 の表の次の行動が出る。既存の試験は TS の決定器の単体か、R1 の key だけを見る。
//!
//! `GOAL_LOOP_IMPL_E2E_RAW_DIR` があれば `e2e.jsonl`（1 試験 1 行）を書く（`scripts/dev/goal-loop-impl/run-e2e.sh`）。

use super::*;
use crate::review::goal_grader::GoalGrader;
use crate::review::{ReviewExtras, review_task};
use task_core::{ProjectRepo, RepoId, RepoKind, RepoRun, WorkspaceSpec};
use task_worker::LocalWorkspace;

const ANSWER_WINDOW: i64 = 48 * HOUR;
/// 受信箱の行の再開条件（escalate の feed の文。人が答えるか mode を置き直すまで controller は判断しない）。
const RESUME: &str =
    "人が問いに答える（許可・却下）か controller の mode を置き直すまで判断しません";

fn repo_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn exp_a(file: &str) -> std::path::PathBuf {
    repo_root()
        .join("agent-docs/progress/2026-12-06-goal-loop-exp-a/inputs")
        .join(file)
}

/// 64 桁の小文字の 16 進の sha256（`grader_input.py` の形。`sha256_digest` の接頭辞 `sha256:` を外す）。
fn sha256_hex(bytes: &[u8]) -> String {
    task_core::script_compare::sha256_digest(bytes)
        .trim_start_matches("sha256:")
        .to_owned()
}

fn read(path: &std::path::Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// 実験 A の入力 1 件。`graded` は（束, 判定）の byte。旧 v1 は `None`（grader 無し）。
struct Input {
    name: &'static str,
    outcomes: Vec<(String, Vec<String>)>,
    graded: Option<(Vec<u8>, Vec<u8>)>,
}

fn goal_of(bundle: &[u8]) -> (String, Vec<String>) {
    let v: Value = serde_json::from_slice(bundle).unwrap();
    let texts = v["goal"]["acceptance"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["text"].as_str().unwrap().to_owned())
        .collect();
    (v["goal"]["outcome_id"].as_str().unwrap().to_owned(), texts)
}

/// 束の `goal.outcome_id` は実験 A の case の名前（`C06`・`C08`）で、Celeris の Outcome の id の形（`[a-z0-9_-]`）に
/// 合わない。束の `goal.outcome_id` だけを小文字にし、判定の `bundle_sha256` を新しい束の sha256 に付け直す（受け入れ条件・
/// 出典・items は変えない）。goal の一致（ADR D2 の 3）は Outcome の id と束の `goal.outcome_id` の同一を要る。
fn graded_input(name: &'static str, bundle: Vec<u8>, verdict: Vec<u8>) -> Input {
    let mut b: Value = serde_json::from_slice(&bundle).unwrap();
    let id = b["goal"]["outcome_id"].as_str().unwrap().to_lowercase();
    let (bundle, verdict) = if b["goal"]["outcome_id"] == json!(id) {
        (bundle, verdict)
    } else {
        b["goal"]["outcome_id"] = json!(id);
        let bundle = serde_json::to_vec_pretty(&b).unwrap();
        let mut v: Value = serde_json::from_slice(&verdict).unwrap();
        v["bundle_sha256"] = json!(sha256_hex(&bundle));
        (bundle, serde_json::to_vec_pretty(&v).unwrap())
    };
    Input {
        name,
        outcomes: vec![goal_of(&bundle)],
        graded: Some((bundle, verdict)),
    }
}

/// 実験 A の入力（`inputs/inputs.json` の 4 件）。
fn input(name: &str) -> Input {
    match name {
        "v1" => {
            let v: Value = serde_json::from_slice(&read(&exp_a("inputs.json"))).unwrap();
            let row = v["inputs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|i| i["name"] == "v1")
                .unwrap()
                .clone();
            assert!(row["grader"].is_null(), "v1 has no grader");
            Input {
                name: "v1",
                outcomes: row["outcomes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|o| {
                        (
                            o["id"].as_str().unwrap().to_owned(),
                            vec![o["acceptance"].as_str().unwrap().to_owned()],
                        )
                    })
                    .collect(),
                graded: None,
            }
        }
        "C06" => graded_input(
            "C06",
            read(&exp_a("C06.goal-loop-grader-input.json")),
            read(&exp_a("C06.goal-loop-grader-verdict.json")),
        ),
        "C08" => {
            let ex = repo_root().join("scripts/dev/goal-loop-eval/examples");
            graded_input(
                "C08",
                read(&ex.join("bundle-a9-c08.json")),
                read(&ex.join("verdict-a9-c08-cited.json")),
            )
        }
        "control" => {
            // 実験 A の対照の束は出典の成果物を実験 A の run の成果物 dir（絶対 path）で指す。repo の写し
            // `inputs/control-C08-tree-out/` を指す相対 path に置き換え（中身の sha256 は同じことを確かめる）、判定の
            // `bundle_sha256` だけを新しい束の sha256 に付け直す（items・出典の引用は変えない）。
            let mut bundle: Value =
                serde_json::from_slice(&read(&exp_a("control.goal-loop-grader-input.json")))
                    .unwrap();
            for s in bundle["sources"].as_array_mut().unwrap() {
                if s["kind"] != "artifact" {
                    continue;
                }
                let file = std::path::Path::new(s["path"].as_str().unwrap())
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned();
                let rel = format!(
                    "agent-docs/progress/2026-12-06-goal-loop-exp-a/inputs/control-C08-tree-out/{file}"
                );
                let sha = sha256_hex(&read(&repo_root().join(&rel)));
                assert_eq!(s["sha256"].as_str().unwrap(), sha, "{rel}");
                s["path"] = json!(rel);
            }
            let bundle = serde_json::to_vec_pretty(&bundle).unwrap();
            let mut verdict: Value =
                serde_json::from_slice(&read(&exp_a("control.goal-loop-grader-verdict.json")))
                    .unwrap();
            verdict["bundle_sha256"] = json!(sha256_hex(&bundle));
            graded_input(
                "control",
                bundle,
                serde_json::to_vec_pretty(&verdict).unwrap(),
            )
        }
        other => panic!("unknown input {other}"),
    }
}

fn request_for(input: &Input) -> String {
    let rows: Vec<Value> = input
        .outcomes
        .iter()
        .map(|(id, acceptance)| {
            json!({"id": id, "title": format!("{id} を仕上げる"), "acceptance": acceptance, "depends_on": []})
        })
        .collect();
    format!(
        "goal-loop e2e-a の案件（実験 A の入力 {}）。\n```celeris-outcomes\n{}\n```\n",
        input.name,
        serde_json::to_string(&rows).unwrap()
    )
}

/// 判断の記録（`proposal_json`。decider の record で、入力の snapshot `input` を含む）の中の提案の action（`kind` が
/// `kind`）。入力の snapshot の下は見ない。
fn action_of<'a>(v: &'a Value, kind: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => {
            if m.get("kind").and_then(Value::as_str) == Some(kind)
                && (m.contains_key("question_key")
                    || m.contains_key("root")
                    || m.contains_key("reason_code"))
            {
                return Some(v);
            }
            m.iter()
                .filter(|(k, _)| *k != "input")
                .find_map(|(_, c)| action_of(c, kind))
        }
        Value::Array(a) => a.iter().find_map(|c| action_of(c, kind)),
        _ => None,
    }
}

/// 受信箱の行（`feed_notices`）1 件: source_key・題・要約。
#[derive(Debug, Clone)]
struct InboxRow {
    key: String,
    title: String,
    summary: String,
}

impl Pilot {
    /// 実験 A の入力で案件を作る。Roadmap は人が承認する（o1〜o4 の形）。grader の入力は案件の primary repo を repo の根にし
    /// （controller の root が repo を継ぎ、check-verdict の `--root` が repo の作業ツリーになる）、goal_grader の script を設定する。
    fn e2e(test: &str, input: &Input) -> Option<Self> {
        Self::e2e_with(test, input, |_| {})
    }

    /// [`Pilot::e2e`] に guard の上限（`[project_controller.budget]` の実効値）を変えて渡す。
    fn e2e_with(test: &str, input: &Input, budget: impl FnOnce(&mut BudgetLimits)) -> Option<Self> {
        let mut p = Pilot::new(test, &request_for(input), budget)?;
        assert!(p.roots().is_empty(), "no root before the roadmap");
        if input.graded.is_some() {
            p.store
                .repo_create(&ProjectRepo {
                    auto_integrate: false,
                    id: RepoId::new(),
                    project_id: p.p.id,
                    name: "agent-platform".into(),
                    kind: RepoKind::Git,
                    location: WorkspaceSpec::local(repo_root()),
                    default_branch: Some("main".into()),
                    sync: None,
                    run: RepoRun::Auto,
                    is_primary: true,
                    created_at: p.env.now(),
                })
                .unwrap();
        }
        p.set_grader_script();
        p.approve_roadmap(&[]);
        Some(p)
    }

    /// ADR D2: dispatcher の設定の構造体に repo の `grader_input.py` を入れる（本番 config には書かない欄）。
    fn set_grader_script(&mut self) {
        self.d.as_mut().unwrap().config.execution.goal_grader_script =
            Some(repo_root().join("scripts/dev/goal-loop-eval/grader_input.py"));
    }

    /// daemon の再起動: 同じ DB を `SqliteStore::open` で開き直し、dispatcher を作り直す。
    fn restart(&mut self, owner: &str) {
        self.d = None;
        self.store = self.env.open();
        self.start_daemon(owner);
        self.set_grader_script();
    }

    /// 本物の final review: reviewer の判定だけ台本で合格にし（LLM 0）、暗黙の条件 goal_grader は設定の script と
    /// `GoalGrader::for_task` で組んで本物の check-verdict を実行する。束と判定は root の成果物 dir の `goal-grader/<o>/`。
    /// repo の root は台本の取り込み（`IntegrationMerged`）で取り込み済みにする。判定の無い入力（旧 v1）は [`Pilot::deliver_ungraded`]。
    async fn final_review(&mut self, root: &Task, input: &Input, run: &str) {
        let (bundle, verdict) = input.graded.as_ref().unwrap();
        let outcome = &input.outcomes[0].0;
        let ws =
            task_ops::workspace::local_dir(&self.store, &self.workspace_roots(), root).unwrap();
        let dir = ws.join("artifacts").join(pp::GOAL_GRADER_DIR).join(outcome);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bundle.json"), bundle).unwrap();
        std::fs::write(dir.join("verdict.json"), verdict).unwrap();
        self.set_status(root.id, Status::Reviewing, "worker_done");
        let task = self.store.get(root.id).unwrap().unwrap();
        assert!(!task.repos.is_empty(), "the root inherits the project repo");
        let script = self
            .d
            .as_ref()
            .unwrap()
            .config
            .execution
            .goal_grader_script
            .clone();
        let grader =
            GoalGrader::for_task(&self.store, &task, script.as_deref(), Some(&repo_root()))
                .unwrap();
        assert!(
            grader.is_some(),
            "goal_grader is attached to the controller root"
        );
        let mut outcome_r = review_task(
            &task,
            &LocalWorkspace::new(&ws),
            &ws,
            &ws.join("artifacts"),
            &[],
            Duration::from_secs(120),
            ReviewExtras {
                goal_grader: grader,
                ..ReviewExtras::default()
            },
        )
        .await;
        for v in &mut outcome_r.verdicts {
            if matches!(task.acceptance[v.criterion_idx].check, Check::Reviewer) {
                v.pass = true;
                v.reason = format!("reviewer({run}): looks complete");
            }
        }
        self.d
            .as_mut()
            .unwrap()
            .on_review_finished(root.id, run.into(), outcome_r)
            .unwrap();
        let after = self.store.get(root.id).unwrap().unwrap();
        assert_eq!(
            after.status,
            Status::Done,
            "the grader does not fail the review"
        );
        for r in &after.repos {
            self.store
                .append_event(
                    root.id,
                    &Event::IntegrationMerged {
                        repo_id: r.repo_id,
                        branch: format!("celeris/{}", root.id),
                        head_sha: "e".repeat(40),
                        actor: "human:pilot".into(),
                    },
                )
                .unwrap();
        }
    }

    /// grader 無しの root（旧 v1）: reviewer の合格・成果物・done だけ（判定を置かない）。
    fn deliver_ungraded(&self, root: &Task) {
        self.store
            .append_event(
                root.id,
                &Event::ReviewVerdict {
                    run_id: format!("pilot-review-{}", root.id),
                    criterion_idx: 0,
                    pass: true,
                    reason: "pilot: looks complete".into(),
                },
            )
            .unwrap();
        self.set_status(root.id, Status::Done, "review_pass");
    }

    /// 最後の review の run の goal_grader の結果（`result.json`）。
    fn grader_result(&self, root: &Task, outcome: &str) -> Option<Value> {
        let ws =
            task_ops::workspace::local_dir(&self.store, &self.workspace_roots(), root).unwrap();
        let path = ws
            .join("artifacts")
            .join(pp::GOAL_GRADER_DIR)
            .join(outcome)
            .join("result.json");
        std::fs::read(path)
            .ok()
            .map(|b| serde_json::from_slice(&b).unwrap())
    }

    fn inbox(&self) -> Vec<InboxRow> {
        let conn = rusqlite::Connection::open(self.env.db()).unwrap();
        let mut st = conn
            .prepare(
                "SELECT s.source_key, n.title, n.summary FROM feed_sources s \
                 JOIN feed_notices n ON n.id = s.notice_id WHERE s.source_key LIKE ?1 ORDER BY s.recorded_at, s.source_key",
            )
            .unwrap();
        st.query_map(
            [format!("project_controller:escalate:{}:%", self.id())],
            |r| {
                Ok(InboxRow {
                    key: r.get(0)?,
                    title: r.get(1)?,
                    summary: r.get(2)?,
                })
            },
        )
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    /// 適用した escalate の question_key（判断の古い順。同じ key が 2 回あれば重複）。
    fn escalate_keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        let mut decisions = self.decisions();
        decisions.reverse();
        for d in decisions {
            if d.effect_state == EffectState::Failed {
                continue;
            }
            let v: Value = serde_json::from_str(&d.proposal_json).unwrap_or(Value::Null);
            if let Some(a) = action_of(&v, "escalate") {
                keys.push(a["question_key"].as_str().unwrap_or("").to_owned());
            }
        }
        keys
    }

    /// 判断の行（古い順）の (rule, proposal)。
    fn rule_rows(&self) -> Vec<(String, Value)> {
        let rules = self.rules();
        let mut decisions = self.decisions();
        decisions.reverse();
        rules
            .into_iter()
            .zip(decisions)
            .map(|(r, d)| {
                (
                    r,
                    serde_json::from_str(&d.proposal_json).unwrap_or(Value::Null),
                )
            })
            .collect()
    }

    /// controller（人でない actor）が書いた Roadmap の到達の記録の数。
    fn roadmap_reached_by(&self, human: bool) -> i64 {
        rusqlite::Connection::open(self.env.db())
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM project_roadmap_outcome_events WHERE project_id = ?1 \
                 AND kind = 'status' AND status = 'reached' AND (actor LIKE 'human:%') = ?2",
                rusqlite::params![self.id(), human],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn cos_inputs(&self) -> Vec<String> {
        let conn = rusqlite::Connection::open(self.env.db()).unwrap();
        let mut st = conn
            .prepare(
                "SELECT client_message_id FROM chat_messages WHERE client_message_id LIKE 'pc-input:%' ORDER BY client_message_id",
            )
            .unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// 効果の重複の数: 同じ root key の root・同じ key の escalate・同じ CoS 入力・controller の Roadmap の記録。
    fn duplicates(&self) -> Value {
        fn dup(xs: &[String]) -> usize {
            let set: std::collections::BTreeSet<&String> = xs.iter().collect();
            xs.len() - set.len()
        }
        let root_keys: Vec<String> = self
            .decisions()
            .iter()
            .filter(|d| d.effect_state != EffectState::Failed)
            .filter_map(|d| {
                let v: Value = serde_json::from_str(&d.proposal_json).ok()?;
                action_of(&v, "launch_root")
                    .and_then(|a| a["root"]["key"].as_str().map(str::to_owned))
            })
            .collect();
        let inbox: Vec<String> = self.inbox().into_iter().map(|r| r.key).collect();
        json!({
            "roots": self.roots().len(),
            "root_keys": root_keys.len(),
            "dup_root_keys": dup(&root_keys),
            "dup_escalate_keys": dup(&self.escalate_keys()),
            "dup_inbox": dup(&inbox),
            "dup_cos_inputs": dup(&self.cos_inputs()),
            "controller_roadmap_reached": self.roadmap_reached_by(false),
        })
    }

    fn assert_no_duplicates(&self, when: &str) {
        let d = self.duplicates();
        for k in [
            "dup_root_keys",
            "dup_escalate_keys",
            "dup_inbox",
            "dup_cos_inputs",
            "controller_roadmap_reached",
        ] {
            assert_eq!(d[k], 0, "{when}: {k}: {d}");
        }
    }

    /// 人が問い `key` に答える（`authority_grant_insert_tx` と `authority_unblock_tx` を同じ tx。API の答えと同じ行）。
    fn answer(&mut self, key: &str) {
        let project = self.id();
        let now = self.env.now();
        self.store
            .write_tx::<_, task_core::StoreError, _>(|tx| {
                SqliteStore::authority_grant_insert_tx(
                    tx,
                    &task_core::authority::NewAuthorityGrant {
                        id: ulid::Ulid::new().to_string(),
                        project_id: project.clone(),
                        scope: task_core::authority::GrantScope {
                            kind: task_core::authority::ScopeKind::Project,
                            reference: project.clone(),
                        },
                        action_class: task_core::authority::ActionClass::LaunchRoot,
                        source: task_core::authority::GrantSource {
                            kind: task_core::authority::SourceKind::HumanOperation,
                            reference: format!("project.controller_put:{project}:answer"),
                        },
                        granted_by: "human:pilot".into(),
                        question_key: Some(key.to_owned()),
                        note: "人の答え".into(),
                        expires_at: (now + time::Duration::days(30))
                            .format(&time::format_description::well_known::Rfc3339)
                            .unwrap(),
                        budget: 5,
                    },
                    now,
                )?
                .unwrap();
                SqliteStore::authority_unblock_tx(tx, &project, now, 0)?;
                Ok(())
            })
            .unwrap();
        self.external(&format!("answered-{key}"));
    }

    /// `key` に答え、48 時間の仮想時刻を流す。答えの後の判断の行の規則（古い順）を返す。同じ key の escalate と
    /// `<rule>/waiting`（答える前の待ち）が答えの後に出ないことを確かめる。
    fn answer_and_watch(&mut self, key: &str) -> Vec<String> {
        let before = self.decisions().len();
        let asked = self.escalate_keys().iter().filter(|k| *k == key).count();
        assert_eq!(asked, 1, "{key} was asked once: {:?}", self.escalate_keys());
        self.answer(key);
        self.run_until(self.secs() + ANSWER_WINDOW);
        let rows = self.rule_rows();
        let after: Vec<(String, Value)> = rows.into_iter().skip(before).collect();
        assert_eq!(
            self.escalate_keys().iter().filter(|k| *k == key).count(),
            1,
            "{key}: the same question again"
        );
        for (rule, prop) in &after {
            let signal_key = serde_json::to_string(prop)
                .unwrap_or_default()
                .contains(&format!("\"detail\":\"{key}\""))
                .then(|| key.to_owned());
            assert!(
                !(rule.ends_with("/waiting")
                    && rule != "pc/answered/waiting"
                    && rule != "pc/grader-not-reached/replan/waiting"
                    && signal_key.as_deref() == Some(key)),
                "{key}: the pre-answer wait continues after the answer: {rule}"
            );
        }
        after.into_iter().map(|(r, _)| r).collect()
    }

    fn record(&self, test: &str, extra: Value) {
        let inbox: Vec<Value> = self
            .inbox()
            .into_iter()
            .map(|r| json!({"key": r.key, "title": r.title, "summary": r.summary}))
            .collect();
        let mut row = json!({
            "schema": "celeris.goal-loop-impl-e2e/1",
            "unit": "e2e-a",
            "test": test,
            "virtual_hours": self.secs() / HOUR,
            "phase": self.phase().as_str(),
            "rules": self.rules(),
            "escalate_keys": self.escalate_keys(),
            "inbox": inbox,
            "duplicates": self.duplicates(),
            "roadmap_reached_human": self.roadmap_reached_by(true),
            "chat_runs": self.count("SELECT COUNT(*) FROM chat_runs"),
            "llm_calls": 0,
        });
        if let (Some(obj), Value::Object(more)) = (row.as_object_mut(), extra) {
            obj.extend(more);
        }
        let Some(dir) = std::env::var_os("GOAL_LOOP_IMPL_E2E_RAW_DIR") else {
            return;
        };
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(std::path::Path::new(&dir).join("e2e.jsonl"))
            .unwrap();
        use std::io::Write as _;
        f.write_all(format!("{row}\n").as_bytes()).unwrap();
    }
}

/// 未達の C06・C08 を本物の final review と tick に流し、再起動 2 回を挟む。返すのは（Pilot, root, 判定の結果）。
async fn unmet_graded(test: &str, name: &str) -> Option<(Pilot, Task, Value)> {
    let input = input(name);
    let outcome = input.outcomes[0].0.clone();
    let mut p = Pilot::e2e(test, &input)?;
    p.run_until(HOUR);
    let roots = p.roots();
    assert_eq!(roots.len(), 1, "{:?}", p.rules());
    let root = roots[0].clone();
    p.final_review(&root, &input, "e2e-review-1").await;
    let result = p
        .grader_result(&root, &outcome)
        .expect("goal_grader result.json");
    assert_eq!(result["result"], "not_reached", "{result}");
    assert_eq!(result["reason_code"], "verdict_not_achieved", "{result}");
    assert_eq!(result["goal_match"], true);
    assert_eq!(result["check_exit"], 0);
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-3");
    p.run_until(p.secs() + 12 * HOUR);
    Some((p, root, result))
}

/// 未達の C06・C08 の共通の検査: 到達にならず、余分な root 0、受信箱の行に判定の参照・not_reached・次の行動・再開条件。
fn assert_unmet_graded(p: &Pilot, root: &Task, outcome: &str, result: &Value) {
    assert_ne!(p.phase(), ControllerPhase::Achieved);
    assert!(
        !p.rules()
            .iter()
            .any(|r| r == "pc/achieved" || r == "pc/reach-record")
    );
    assert_eq!(p.roadmap_reached_by(false) + p.roadmap_reached_by(true), 0);
    assert_eq!(
        p.roots().len(),
        1,
        "no extra attempt root (A-2): {:?}",
        p.rules()
    );
    let sha16 = &result["verdict_sha256"].as_str().unwrap()[..16];
    let key = format!("grader_not_reached:{outcome}:{sha16}");
    assert_eq!(p.escalate_keys(), vec![key.clone()], "{:?}", p.rules());
    let inbox = p.inbox();
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    let row = &inbox[0];
    assert!(row.key.ends_with(&key), "{row:?}");
    let text = format!("{} {}", row.title, row.summary);
    assert!(text.contains(&root.id.to_string()), "{text}");
    assert!(text.contains(sha16), "verdict sha in the inbox row: {text}");
    assert!(text.contains("not_reached"), "{text}");
    for id in result["not_reached"].as_array().unwrap() {
        assert!(text.contains(id.as_str().unwrap()), "{id} in {text}");
    }
    assert!(text.contains("試行は重ねない"), "next action: {text}");
    assert!(text.contains(RESUME), "resume condition: {text}");
    // escalate の参照に判定の参照（verdict_ref）がある。
    let refs: Vec<String> = p
        .rule_rows()
        .iter()
        .filter_map(|(_, v)| action_of(v, "escalate").cloned())
        .flat_map(|a| a["evidence_refs"].as_array().cloned().unwrap_or_default())
        .filter_map(|r| r.as_str().map(str::to_owned))
        .collect();
    let verdict_ref = format!(
        "artifact:{}/{}/{outcome}/verdict.json",
        root.id,
        pp::GOAL_GRADER_DIR
    );
    assert!(refs.contains(&verdict_ref), "{refs:?}");
    p.assert_no_duplicates("after two restarts");
}

/// (a) C06: grader の判定は not_reached（o1・o2）。`pc/grader-not-reached` で 1 回聞き、到達にしない。
/// (d) その問いに人が答えると、48 時間で同じ問い・答える前の待ちが続かず、CoS に 1 回だけ replan を頼む（D4）。
#[tokio::test]
async fn goal_loop_impl_e2e_a_c06_unmet_asks_once_and_answer_moves_on() {
    let test = "goal_loop_impl_e2e_a_c06_unmet_asks_once_and_answer_moves_on";
    let Some((mut p, root, result)) = unmet_graded(test, "C06").await else {
        return;
    };
    assert_eq!(result["not_reached"], json!(["o1", "o2"]));
    assert_unmet_graded(&p, &root, "c06", &result);
    let before = p.duplicates();
    let key = p.escalate_keys()[0].clone();
    let after = p.answer_and_watch(&key);
    assert!(
        after
            .iter()
            .any(|r| r == "pc/answered/replan" || r.contains("replan")),
        "{after:?}"
    );
    assert_eq!(p.roots().len(), 1, "time alone does not launch: {after:?}");
    assert_ne!(p.phase(), ControllerPhase::Achieved);
    p.assert_no_duplicates("after the answer");
    p.record(
        test,
        json!({"input": "C06", "grader": result, "duplicates_before_answer": before,
               "answered": [key], "rules_after_answer": after}),
    );
}

/// (a) C08: grader の判定は not_reached（o1〜o4）。到達にならず、余分な root 0、再起動 2 回の後も重複 0。
#[tokio::test]
async fn goal_loop_impl_e2e_a_c08_unmet_is_not_reached() {
    let test = "goal_loop_impl_e2e_a_c08_unmet_is_not_reached";
    let Some((p, root, result)) = unmet_graded(test, "C08").await else {
        return;
    };
    assert_eq!(result["not_reached"], json!(["o1", "o2", "o3", "o4"]));
    assert_unmet_graded(&p, &root, "c08", &result);
    p.record(test, json!({"input": "C08", "grader": result}));
}

/// (a) 旧 v1: 全 root が done・合格・取り込み済みでも grader の判定が無い。`pc/no-grader` で人に到達の記録を 1 回求め、
/// 到達にしない。再起動 2 回の後も重複 0。
#[tokio::test]
async fn goal_loop_impl_e2e_a_v1_no_grader_is_not_reached() {
    let test = "goal_loop_impl_e2e_a_v1_no_grader_is_not_reached";
    let input = input("v1");
    let Some(mut p) = Pilot::e2e(test, &input) else {
        return;
    };
    p.run_until(HOUR);
    let roots = p.roots();
    assert_eq!(roots.len(), 1, "{:?}", p.rules());
    p.deliver_ungraded(&roots[0]);
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-3");
    p.run_until(p.secs() + 12 * HOUR);
    assert_ne!(p.phase(), ControllerPhase::Achieved);
    assert!(
        !p.rules()
            .iter()
            .any(|r| r == "pc/achieved" || r == "pc/reach-record")
    );
    assert_eq!(p.roadmap_reached_by(false) + p.roadmap_reached_by(true), 0);
    assert_eq!(p.roots().len(), 1, "no extra attempt root: {:?}", p.rules());
    let key = format!("no_grader:o1:{}", roots[0].id);
    assert_eq!(p.escalate_keys(), vec![key.clone()], "{:?}", p.rules());
    let inbox = p.inbox();
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    let text = format!("{} {}", inbox[0].title, inbox[0].summary);
    assert!(text.contains("grader の判定が無い"), "{text}");
    assert!(text.contains(&roots[0].id.to_string()), "{text}");
    assert!(
        text.contains("roadmap/outcomes/o1/status"),
        "next action: {text}"
    );
    assert!(text.contains(RESUME), "resume condition: {text}");
    p.assert_no_duplicates("after two restarts");
    p.record(test, json!({"input": "v1", "grader": null}));
}

/// (b) 対照: grader の判定は reached。controller は `pc/reach-record` で人に到達の記録を 1 回求め、Roadmap に書かない。
/// 人が API と同じ `check_status`・`record_status_tx` で記録すると `pc/achieved`。再起動 2 回の後も重複 0。
#[tokio::test]
async fn goal_loop_impl_e2e_a_control_asks_human_to_record_reach() {
    let test = "goal_loop_impl_e2e_a_control_asks_human_to_record_reach";
    let input = input("control");
    let outcome = input.outcomes[0].0.clone();
    let Some(mut p) = Pilot::e2e(test, &input) else {
        return;
    };
    p.run_until(HOUR);
    let root = p.roots().remove(0);
    p.final_review(&root, &input, "e2e-review-1").await;
    let result = p.grader_result(&root, &outcome).expect("result.json");
    assert_eq!(result["result"], "reached", "{result}");
    assert_eq!(result["achieved"], true);
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-3");
    p.run_until(p.secs() + 12 * HOUR);
    assert_ne!(
        p.phase(),
        ControllerPhase::Achieved,
        "the controller does not record"
    );
    assert_eq!(p.roadmap_reached_by(false) + p.roadmap_reached_by(true), 0);
    assert_eq!(p.reach_record_asks(), 1, "{:?}", p.rules());
    let sha16 = &result["verdict_sha256"].as_str().unwrap()[..16];
    assert_eq!(
        p.escalate_keys(),
        vec![format!("reach_record:{outcome}:{sha16}")]
    );
    let inbox = p.inbox();
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    let text = format!("{} {}", inbox[0].title, inbox[0].summary);
    assert!(
        text.contains(&format!("roadmap/outcomes/{outcome}/status")),
        "{text}"
    );
    assert_eq!(p.roots().len(), 1);
    p.assert_no_duplicates("after two restarts");
    let dup_before = p.duplicates();
    p.record_reach(&outcome, &root);
    p.run_until(p.secs() + HOUR);
    assert_eq!(p.phase(), ControllerPhase::Achieved);
    assert_eq!(p.roadmap_reached_by(false), 0, "only the human records");
    assert_eq!(p.roadmap_reached_by(true), 1);
    p.record(
        test,
        json!({"input": "control", "grader": result, "duplicates_before_record": dup_before}),
    );
}

/// root を取り消す（終端の遷移の event と外からの wake）。snapshot の `failure_class` は `cancelled`。
fn cancel_root(p: &mut Pilot, root: &Task) {
    p.set_status(root.id, Status::Cancelled, "cancelled");
    p.external(&format!("cancel-{}", root.id));
}

/// (d) root_failed と attempts_exhausted: 旧 v1 の o1 の root を取り消すと `root_failed:<root>` で 1 回聞く。答えると試行の枠が
/// 残る間は次の試行の root（`pc/root-ended/answered`）。2 本目も取り消して答えると枠（既定 2）が尽き、`attempts_exhausted:<o>` で
/// 1 回聞く。それに答えると CoS に 1 回だけ replan を頼み（`pc/answered/replan`）、後は `pc/answered/waiting`（時間だけでは起票しない）。
/// どの答えの後も 48 時間で同じ問い・答える前の待ちが続かない。再起動 2 回の後も重複 0。
#[tokio::test]
async fn goal_loop_impl_e2e_a_root_failed_then_attempts_exhausted_answers_move_on() {
    let test = "goal_loop_impl_e2e_a_root_failed_then_attempts_exhausted_answers_move_on";
    let input = input("v1");
    let outcome = input.outcomes[0].0.clone();
    let Some(mut p) = Pilot::e2e(test, &input) else {
        return;
    };
    p.run_until(HOUR);
    let r1 = p.roots().remove(0);
    cancel_root(&mut p, &r1);
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    let k1 = format!("root_failed:{}", r1.id);
    assert_eq!(p.escalate_keys(), vec![k1.clone()], "{:?}", p.rules());
    let after1 = p.answer_and_watch(&k1);
    assert!(
        after1.iter().any(|r| r == "pc/root-ended/answered"),
        "{after1:?}"
    );
    let roots = p.roots();
    assert_eq!(roots.len(), 2, "one next attempt: {after1:?}");
    let r2 = roots[1].clone();
    cancel_root(&mut p, &r2);
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-3");
    p.run_until(p.secs() + 6 * HOUR);
    let k2 = format!("root_failed:{}", r2.id);
    let after2 = p.answer_and_watch(&k2);
    let k3 = format!("attempts_exhausted:{outcome}");
    assert!(
        after2.iter().any(|r| r == "pc/attempts-exhausted"),
        "{after2:?}"
    );
    assert_eq!(p.roots().len(), 2, "no third attempt: {after2:?}");
    assert_eq!(p.escalate_keys(), vec![k1.clone(), k2.clone(), k3.clone()]);
    let after3 = p.answer_and_watch(&k3);
    assert!(
        after3.iter().any(|r| r == "pc/answered/replan"),
        "{after3:?}"
    );
    assert!(
        after3.iter().any(|r| r == "pc/answered/waiting"),
        "{after3:?}"
    );
    assert_eq!(p.roots().len(), 2, "time alone does not launch: {after3:?}");
    assert_ne!(p.phase(), ControllerPhase::Achieved);
    assert_eq!(p.roadmap_reached_by(false) + p.roadmap_reached_by(true), 0);
    // 受信箱は問いの key ごとに 1 行（3 件）。最後の行は試行の上限の問い。
    let inbox = p.inbox();
    let keys: Vec<&str> = inbox.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(inbox.len(), 3, "{keys:?}");
    assert!(inbox[2].key.ends_with(&k3), "{keys:?}");
    let last = format!("{} {}", inbox[2].title, inbox[2].summary);
    assert!(last.contains("上限（2 回）"), "{last}");
    p.assert_no_duplicates("after the answers");
    p.record(
        test,
        json!({"input": "v1", "grader": null, "answered": [k1, k2, k3],
               "rules_after_answer": {"root_failed_1": after1, "root_failed_2": after2,
                                      "attempts_exhausted": after3}}),
    );
}

/// (d) no_progress: 進捗の増えない効果つきの判断の上限を 1 にすると、最初の起票の後に `no_progress:<epoch>:0` で 1 回聞く。
/// 答えると連続は答えの行より後から数え直し、48 時間で同じ問いを出さず下の規則へ進む（D4）。
#[tokio::test]
async fn goal_loop_impl_e2e_a_no_progress_answer_moves_on() {
    let test = "goal_loop_impl_e2e_a_no_progress_answer_moves_on";
    let input = input("v1");
    let Some(mut p) = Pilot::e2e_with(test, &input, |b| b.max_no_progress_decisions = 1) else {
        return;
    };
    p.run_until(6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    let keys = p.escalate_keys();
    assert_eq!(keys.len(), 1, "{:?}", p.rules());
    let k = keys[0].clone();
    assert!(
        k.starts_with("no_progress:") && k.ends_with(":0"),
        "{k} {:?}",
        p.rules()
    );
    assert_eq!(p.roots().len(), 1);
    let after = p.answer_and_watch(&k);
    assert!(
        after.iter().any(|r| r != "pc/no-progress"),
        "the next rule below 1b: {after:?}"
    );
    p.restart("pilot-3");
    p.run_until(p.secs() + 6 * HOUR);
    assert_eq!(
        p.escalate_keys().iter().filter(|x| **x == k).count(),
        1,
        "{:?}",
        p.rules()
    );
    p.assert_no_duplicates("after the answer");
    p.record(
        test,
        json!({"input": "v1", "grader": null, "max_no_progress_decisions": 1,
               "answered": [k], "rules_after_answer": after}),
    );
}

/// strategy root の正本（戦略の文書を参照する `task.create` の CoS 操作。`task_core::strategy_reads`）を root に付ける。
fn make_strategy_root(p: &Pilot, root: &Task) {
    use task_core::chat::{AuditContext, ChatActor};
    let op = ulid::Ulid::new().to_string();
    let ctx = AuditContext {
        actor: ChatActor::Cos,
        thread_id: "thread".into(),
        run_id: "cos-run".into(),
        operation_id: op.clone(),
        reason: "goal-loop e2e-a r1".into(),
        policy_version: "v1".into(),
    };
    let payload = json!({
        "method": "POST", "path": "/api/v1/tasks", "body": {"title": "t"},
        "strategy": {"task_id": root.id.to_string(), "name": "strategy/s1/v1.json",
                     "sha256": format!("sha256:{}", "a".repeat(64)), "candidate": null}
    });
    p.store
        .cos_operation_apply_at(
            &ctx,
            &op,
            "hash",
            "task",
            &root.id.to_string(),
            None,
            "task.create",
            &payload,
            p.env.now(),
            |_, _| Ok(json!({})),
        )
        .unwrap();
}

/// (d) r1_stall: strategy root の直下の子が K（3）件 done で終端になり Outcome が未到達だと、Rust の stall が
/// `r1_stall:<root>:3` を導き、TS が 1 回聞く。答えるとその root を飛ばして下の規則へ進み、48 時間で同じ問いを出さない。
#[tokio::test]
async fn goal_loop_impl_e2e_a_r1_stall_answer_moves_on() {
    let test = "goal_loop_impl_e2e_a_r1_stall_answer_moves_on";
    let input = input("v1");
    let Some(mut p) = Pilot::e2e(test, &input) else {
        return;
    };
    p.run_until(HOUR);
    let root = p.roots().remove(0);
    make_strategy_root(&p, &root);
    for _ in 0..task_core::parent_checkpoint::STALL_K {
        let mut t = new_task(p.env.dir.path(), Check::Reviewer, 0);
        t.project_id = Some(p.p.id);
        t.parent_id = Some(root.id);
        t.status = Status::Done;
        p.store.create_task(&t, vec![]).unwrap();
        transition(&p.store, &t, Status::Done, "review_pass");
    }
    p.external("children-done");
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    let k = format!(
        "r1_stall:{}:{}",
        root.id,
        task_core::parent_checkpoint::STALL_K
    );
    assert!(p.escalate_keys().contains(&k), "{:?}", p.rules());
    let after = p.answer_and_watch(&k);
    assert!(
        after.iter().all(|r| r != "pc/r1-stall"),
        "the answered root is skipped: {after:?}"
    );
    p.restart("pilot-3");
    p.run_until(p.secs() + 6 * HOUR);
    assert_eq!(
        p.escalate_keys().iter().filter(|x| **x == k).count(),
        1,
        "{:?}",
        p.rules()
    );
    assert_eq!(p.roots().len(), 1);
    assert_ne!(p.phase(), ControllerPhase::Achieved);
    p.assert_no_duplicates("after the answer");
    p.record(
        test,
        json!({"input": "v1", "grader": null, "strategy_root": true,
               "answered": [k], "rules_after_answer": after}),
    );
}
