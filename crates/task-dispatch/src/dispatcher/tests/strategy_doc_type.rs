//! 再現（task「戦略の文書の型が合わないまま承認の決定に進む不具合…」の unit repro-rs）: 実 LLM の C11 の pivot の再試行
//! （2026-12-10 05:57Z〜07:57Z、HEAD 14c4ac38）で、CoS の v2 `strategy/c11-pilot/v2.json` は候補 `raise-write-size` の
//! `rejected_by` を文字列 `"ev-root-write-size"` で書いた。`celeris.strategy/1` の型（`Candidate.rejected_by: Vec<String>`）に
//! 合わない文書のまま、worker の `result.json` の `decisions` の `strategy-approve-v2` が決定の行になった。
//!
//! ここでは木を有効にした dispatcher で、文書の task（計画の無い Execute の非対話の task。worker の決定を受け付ける）の
//! worker の run が成果物 `strategy/c11-pilot/v2.json` を作り、`result.json` の `decisions` で `strategy-approve-v2`（問いは
//! [`strategy::approval_question`]）を出す。文書は承認済みの v1 を `supersedes` で指し、`rejected_by` の形だけが違う 2 通りを
//! 作る（文字列と並び）。試験の側で CoS の gate と同じ照合（[`strategy::validate_document`]、`Intent::Record`、参照は store で
//! 引けたもの）を当て、並びの文書は違反 0、文字列の文書は `Rule::Shape` の違反 1 件（serde の誤り「expected a sequence」）
//! だけであることを先に確かめる（2 つの文書の違いが型だけであることを固定する）。LLM・外部の通信は使わない。

use super::tree::tree_dispatcher;
use super::*;
use serde_json::{Value, json};
use task_core::decision::{
    CostOfReversal, DecisionKind, DecisionOption, DecisionOrigin, DecisionPathEntry,
    DecisionRaisedBy, DecisionRequest, DecisionStatus,
};
use task_core::project_proposal::sha256_hex;
use task_core::strategy;

/// 試行の DB の戦略の系列。
pub(super) const SID: &str = "c11-pilot";
/// v1 の selected（v2 で反証して却下する）。
const A: &str = "raise-write-size";
/// v2 の selected。
const B: &str = "defer-dir-fsync";
/// v2 の A の反証の証拠の id（試行の v2 が `rejected_by` に文字列で書いた値）。
const REFUTE: &str = "ev-root-write-size";
/// v1 の成果物を記録した run（v1 の `actor.id`）。
const V1_RUN: &str = "01M9STRATV1RUN000000000000";
const BASELINE: &str = include_str!("../../../../task-core/src/strategy/fixtures/baseline-v1.json");

/// 文書の bytes の 64 桁の小文字の 16 進の sha256（成果物の記録・承認の問いの sha256 と同じ値）。
pub(super) fn doc_sha256(bytes: &[u8]) -> String {
    task_core::script_compare::sha256_digest(bytes)
        .trim_start_matches("sha256:")
        .to_owned()
}

/// v2 の候補 A の `rejected_by` の書き方。
#[derive(Clone, Copy)]
pub(super) enum RejectedBy {
    /// 試行の v2 の形（`"ev-root-write-size"`。型に合わない）。
    String,
    /// `celeris.strategy/1` の形（`["ev-root-write-size"]`）。
    List,
}

/// 案件・承認済みの v1 の文書（成果物・人の承認）と、v2 を書く文書の task。
pub(super) struct Setup {
    dir: tempfile::TempDir,
    pub(super) store: Arc<SqliteStore>,
    project: Project,
    v1_task: Task,
    v1_bytes: Vec<u8>,
    v1_sha: String,
    pub(super) v2_task: Task,
}

/// baseline の文書（`fixtures/baseline-v1.json`）の候補・仮説の id を C11 の名前に替え、案件の前提に合わせた v1。候補は
/// A（selected）と B、証拠は store で引ける参照（v1 の文書の task）1 件（`goal_loop_impl_e2e_strategy_pivot` の v1 と同じ作り）。
fn strategy_v1(project: &Project, v1_task: &Task) -> Value {
    let text = BASELINE
        .replace("cut-min-edges", A)
        .replace("continue-pilots", B)
        .replace("h-cycle-edges", "h-write-size")
        .replace("h-pilots-enough", "h-dir-fsync");
    let mut doc: Value = serde_json::from_str(&text).unwrap();
    doc["project_id"] = json!(project.id.to_string());
    doc["strategy_id"] = json!(SID);
    doc["version"] = json!(1);
    doc["idempotency_key"] = json!(strategy::idempotency_key(SID, 1));
    doc["actor"]["id"] = json!(V1_RUN);
    doc["source_revision"] =
        json!({"request_sha256": sha256_hex(&project.request), "roadmap_version": null});
    doc["research_question"]["text"] =
        json!("C11 の書き込みの遅さは write と fsync の回数のどちらで決まるか。");
    doc["research_question"]["references"] =
        json!([{"kind": "task", "task_id": v1_task.id.to_string()}]);
    doc["evidence"] = json!([{
        "id": "ev-v1-baseline", "stance": "support", "hypothesis": "h-write-size",
        "statement": "開始時の計測では小さい write が多かった",
        "observed_at": "2026-12-10T05:00:00Z",
        "source": {"kind": "celeris_task_run", "label": "開始時の計測"},
        "references": [{"kind": "task", "task_id": v1_task.id.to_string()}]
    }]);
    doc["hypotheses"][0]["evidence"] = json!(["ev-v1-baseline"]);
    doc["hypotheses"][1]["confidence"] = json!("estimated");
    doc["hypotheses"][1]["evidence"] = json!([]);
    for c in doc["candidates"].as_array_mut().unwrap() {
        c["selected"] = json!(c["id"] == A);
        c["state"] = json!("open");
    }
    doc
}

/// v1 から作る v2: A を反証 [`REFUTE`] で却下し（`rejected_by` は `shape` の形）、B を selected にする。`actor.id` は v2 を
/// 記録する run。
pub(super) fn strategy_v2(setup: &Setup, run_id: &str, shape: RejectedBy) -> Value {
    let mut doc: Value = serde_json::from_slice(&setup.v1_bytes).unwrap();
    doc["version"] = json!(2);
    doc["idempotency_key"] = json!(strategy::idempotency_key(SID, 2));
    doc["actor"]["id"] = json!(run_id);
    doc["timestamp"] = json!("2026-12-10T06:30:00Z");
    doc["supersedes"] = json!({
        "task_id": setup.v1_task.id.to_string(),
        "name": strategy::artifact_name(SID, 1),
        "sha256": setup.v1_sha,
    });
    doc["change_reason"] = json!(format!(
        "v1 の root は未達。A（{A}）を反証 {REFUTE} で却下し、B（{B}）を選ぶ"
    ));
    doc["evidence"].as_array_mut().unwrap().push(json!({
        "id": REFUTE, "stance": "refute", "hypothesis": "h-write-size",
        "statement": "A を実行した root は write_size を上げても閾値を満たさなかった",
        "observed_at": "2026-12-10T06:20:00Z",
        "source": {"kind": "celeris_task_run", "label": "v1 の root の計測"},
        "references": [{"kind": "task", "task_id": setup.v1_task.id.to_string()}]
    }));
    doc["hypotheses"][0]["confidence"] = json!("contradicted");
    doc["hypotheses"][0]["evidence"] = json!(["ev-v1-baseline", REFUTE]);
    for c in doc["candidates"].as_array_mut().unwrap() {
        if c["id"] == A {
            c["selected"] = json!(false);
            c["state"] = json!("rejected");
            c["rejected_by"] = match shape {
                RejectedBy::String => json!(REFUTE),
                RejectedBy::List => json!([REFUTE]),
            };
        } else {
            c["selected"] = json!(true);
        }
    }
    doc
}

/// 文書の task の worker の run: n 本目の run は `templates[n]` の v2 を成果物 `strategy/c11-pilot/v2.json` に書いて
/// `ArtifactProduced` にし、`result.json` の `decisions` に `strategy-approve-v2`（問いは [`strategy::approval_question`]、
/// `needed_before: [self]`）を書く。`templates` を使い切った後の run は `decisions` を書かない。書いた (run, bytes) を残す。
/// 文書の task が木の root なら、planner の run は `plan` を `execution-plan.json` に書き、v2 は leaf の run が書く。
struct V2Writer {
    plan: Option<String>,
    templates: Vec<Value>,
    written: StdMutex<Vec<(String, Vec<u8>)>>,
}

#[async_trait]
impl WorkerAdapter for V2Writer {
    fn id(&self) -> &str {
        "instant"
    }
    async fn run(
        &self,
        req: RunRequest,
        run_id: &str,
        _limits: RunLimits,
        sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        let n = self.written.lock().unwrap().len();
        std::fs::create_dir_all(&req.artifacts_dir).unwrap();
        if req.context.execution_planner.is_some() {
            let plan = self.plan.as_deref().expect("only a tree root plans");
            std::fs::write(req.artifacts_dir.join("execution-plan.json"), plan).unwrap();
            return Ok(RunOutcome {
                terminal: Terminal::Done {
                    summary: "planned".into(),
                    evidence: vec![],
                    usage: None,
                },
                exit_code: Some(0),
            });
        }
        let mut result = json!({"summary": "v2 を書いた", "evidence": []});
        if let Some(template) = self.templates.get(n) {
            let mut doc = template.clone();
            doc["actor"]["id"] = json!(run_id);
            let bytes = serde_json::to_vec_pretty(&doc).unwrap();
            let name = strategy::artifact_name(SID, 2);
            let file = req.artifacts_dir.join(&name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, &bytes).unwrap();
            // worker の報告と同じく作業場所からの相対 path（WU の run の `artifacts_rel` は絶対 path）。
            let rel = file.strip_prefix(&req.workspace).unwrap().to_string_lossy();
            let artifact =
                task_worker::artifact::resolve(&req.workspace, &name, &rel, None).unwrap();
            sink.artifact(&artifact);
            result["decisions"] = json!([{
                "key": strategy::approval_decision_key(2),
                "question": strategy::approval_question(SID, 2, &doc_sha256(&bytes)),
                "options": [
                    {"key": strategy::APPROVE_OPTION, "label": "v2 を承認して B を実行する"},
                    {"key": strategy::REJECT_OPTION, "label": "v2 を却下して書き直させる"}
                ],
                "recommended": strategy::APPROVE_OPTION,
                "cost_of_reversal": "high",
                "needed_before": ["self"],
            }]);
            self.written
                .lock()
                .unwrap()
                .push((run_id.to_string(), bytes));
        }
        std::fs::write(req.artifacts_dir.join("result.json"), result.to_string()).unwrap();
        Ok(RunOutcome {
            terminal: Terminal::Done {
                summary: "v2 を書いた".into(),
                evidence: vec![],
                usage: None,
            },
            exit_code: Some(0),
        })
    }
}

/// task の作業場所を一時 dir の下の task ごとの dir にする。
fn own_workspace(dir: &std::path::Path, task: &mut Task) {
    let ws = dir.join(format!("ws-{}", task.id));
    std::fs::create_dir_all(&ws).unwrap();
    task.workspace = WorkspaceSpec::Local {
        path: ws,
        mode: None,
    };
}

/// 案件、v1 の文書の task（blocked で走らない。成果物 v1 と人の承認 `strategy-approve-v1`）、v2 を書く文書の task（ready。計画の無い
/// Execute の非対話の task。check は `true`）を入れる。
fn setup() -> Setup {
    setup_with(|dir| {
        let check = Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        };
        new_task(dir, check, 1)
    })
}

/// [`setup`] と同じ案件と v1 の文書の task を入れ、v2 を書く文書の task を `make_v2`（一時 dir を受け取る）で作る。
pub(super) fn setup_with(make_v2: impl FnOnce(&std::path::Path) -> Task) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let project = titled_project("C11 pilot");
    store.project_create(&project).unwrap();
    let check = || Check::Command {
        cmd: "true".into(),
        expect_exit: 0,
    };

    let mut v1_task = new_task(dir.path(), check(), 0);
    own_workspace(dir.path(), &mut v1_task);
    v1_task.title = "戦略の文書 c11-pilot v1".into();
    v1_task.project_id = Some(project.id);
    // 走らせない（決定に答えられるよう終端にはしない）。
    v1_task.status = Status::Blocked;
    store.create_task(&v1_task, vec![]).unwrap();
    let v1_name = strategy::artifact_name(SID, 1);
    let v1_bytes = serde_json::to_vec_pretty(&strategy_v1(&project, &v1_task)).unwrap();
    let v1_sha = doc_sha256(&v1_bytes);
    let WorkspaceSpec::Local { path: v1_ws, .. } = &v1_task.workspace else {
        unreachable!()
    };
    let v1_path = format!("artifacts/{v1_name}");
    std::fs::create_dir_all(v1_ws.join(&v1_path).parent().unwrap()).unwrap();
    std::fs::write(v1_ws.join(&v1_path), &v1_bytes).unwrap();
    store
        .append_event(
            v1_task.id,
            &Event::ArtifactProduced {
                run_id: V1_RUN.into(),
                artifact: ArtifactRef {
                    name: v1_name,
                    path: v1_path,
                    sha256: v1_sha.clone(),
                    kind: "file".into(),
                    declared: true,
                },
            },
        )
        .unwrap();
    approve_v1(&store, &v1_task, &v1_sha);

    let mut v2_task = make_v2(dir.path());
    own_workspace(dir.path(), &mut v2_task);
    v2_task.title = "戦略の文書 c11-pilot v2".into();
    v2_task.project_id = Some(project.id);
    store.create_task(&v2_task, vec![]).unwrap();
    Setup {
        dir,
        store,
        project,
        v1_task,
        v1_bytes,
        v1_sha,
        v2_task,
    }
}

/// v1 の文書の task の決定 `strategy-approve-v1`（問いは v1 の sha256）に人が approve で答える。
fn approve_v1(store: &Arc<SqliteStore>, v1_task: &Task, v1_sha: &str) {
    let id = ulid::Ulid::new().to_string();
    let opt = |key: &str| DecisionOption {
        key: key.into(),
        label: key.into(),
        consequence: None,
    };
    store
        .append_event(
            v1_task.id,
            &Event::DecisionRequested {
                decision: Box::new(DecisionRequest {
                    id: id.clone(),
                    key: strategy::approval_decision_key(1),
                    kind: DecisionKind::Choice,
                    question: strategy::approval_question(SID, 1, v1_sha),
                    options: vec![opt(strategy::APPROVE_OPTION), opt(strategy::REJECT_OPTION)],
                    recommended: strategy::APPROVE_OPTION.into(),
                    cost_of_reversal: CostOfReversal::High,
                    cost_note: None,
                    needed_before: vec!["self".into()],
                    path: vec![DecisionPathEntry {
                        task_id: v1_task.id,
                        title: v1_task.title.clone(),
                        stage: None,
                        unit: None,
                    }],
                    raised_by: DecisionRaisedBy {
                        task_id: v1_task.id,
                        run_id: Some(V1_RUN.into()),
                        origin: DecisionOrigin::Worker,
                    },
                    status: DecisionStatus::Open,
                    answer: None,
                    withdrawn_reason: None,
                }),
            },
        )
        .unwrap();
    task_ops::decision::answer(
        store,
        &id,
        Some(strategy::APPROVE_OPTION),
        None,
        "human:pilot",
        OffsetDateTime::now_utc(),
    )
    .unwrap();
}

/// CoS の gate と同じ照合（`goal_loop_impl_e2e_strategy_pivot` の `produce_strategy` と同じ文脈: `Intent::Record`、鎖は v1、
/// 人が承認した最大の版は 1、参照は store で引けたもの）で v2 の bytes を検査する。
fn gate_violations(setup: &Setup, run_id: &str, bytes: &[u8]) -> Vec<strategy::Violation> {
    let sha256 = doc_sha256(bytes);
    let pid = setup.project.id.to_string();
    let found = |task: &Task| {
        (
            strategy::Reference::Task {
                task_id: task.id.to_string(),
            },
            strategy::RefStatus::Found {
                project_id: Some(pid.clone()),
            },
        )
    };
    let ctx = strategy::CheckContext {
        intent: strategy::Intent::Record,
        project_id: pid.clone(),
        request_sha256: sha256_hex(&setup.project.request),
        roadmap_version: None,
        artifact: strategy::ArtifactFacts {
            name: strategy::artifact_name(SID, 2),
            sha256: sha256.clone(),
            run_id: run_id.into(),
        },
        key_sha256s: vec![sha256],
        chain: vec![strategy::PreviousVersion {
            pointer: strategy::ArtifactPointer {
                task_id: setup.v1_task.id.to_string(),
                name: strategy::artifact_name(SID, 1),
                sha256: setup.v1_sha.clone(),
            },
            bytes: Some(setup.v1_bytes.clone()),
            task_project_id: Some(pid.clone()),
        }],
        approval: None,
        latest_approved_version: Some(1),
        references: vec![found(&setup.v1_task)],
    };
    strategy::validate_document(bytes, &ctx)
}

/// 決定を待って `ready` のまま止まった task があると `idle` にならない。run・判定が 50 tick 続けて無ければ落ち着いた
/// とみなす（`nontree_decisions` と同じ）。
pub(super) async fn run_until_quiet(d: &mut Dispatcher, store: &Arc<SqliteStore>) {
    let mut quiet = 0;
    for _ in 0..1500 {
        let r = d.tick().unwrap();
        if r.idle {
            return;
        }
        let busy = r.reclaimed + r.dispatched + r.finished + r.reviewed + r.in_flight > 0
            || !store.list(Some(Status::Running)).unwrap().is_empty()
            || !store.list(Some(Status::Reviewing)).unwrap().is_empty();
        if busy {
            quiet = 0;
        } else {
            quiet += 1;
            if quiet >= 50 {
                return;
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the dispatcher never settled");
}

/// v2 の文書の task の worker の run を走らせ（n 本目の run が `shapes[n]` の v2 を書く）、落ち着くまで回す。
/// (setup, v2 を書いた (run, bytes) の並び) を返す。
pub(super) async fn run_v2_writers(shapes: &[RejectedBy]) -> (Setup, Vec<(String, Vec<u8>)>) {
    let (setup, written, mut d) = run_v2_writers_in(setup(), None, shapes).await;
    d.abort_all_runs();
    (setup, written)
}

/// [`run_v2_writers`] を `setup` の文書の task で走らせる。`plan` は文書の task が木の root のときの planner の計画。
/// 落ち着いた後の dispatcher も返す（さらに tick して run が起きないことを見る）。
pub(super) async fn run_v2_writers_in(
    setup: Setup,
    plan: Option<String>,
    shapes: &[RejectedBy],
) -> (Setup, Vec<(String, Vec<u8>)>, Dispatcher) {
    let adapter = Arc::new(V2Writer {
        plan,
        templates: shapes
            .iter()
            .map(|shape| strategy_v2(&setup, "", *shape))
            .collect(),
        written: StdMutex::new(Vec::new()),
    });
    let mut d = tree_dispatcher(&setup.store, adapter.clone());
    assert!(d.config.execution.limits.tree.enabled);
    run_until_quiet(&mut d, &setup.store).await;
    let written = adapter.written.lock().unwrap().clone();
    (setup, written, d)
}

/// v2 の文書の task の worker の run を 1 本走らせ、落ち着くまで回す。(setup, v2 を書いた run, v2 の bytes) を返す。
pub(super) async fn run_v2_writer(shape: RejectedBy) -> (Setup, String, Vec<u8>) {
    let (setup, written) = run_v2_writers(&[shape]).await;
    assert_eq!(written.len(), 1, "the v2 writer ran once");
    let (run_id, bytes) = written.into_iter().next().unwrap();
    assert!(
        setup
            .store
            .runs_for_task(setup.v2_task.id)
            .unwrap()
            .iter()
            .any(|r| r.run_id == run_id),
        "the adapter's run id is the task's run"
    );
    assert!(
        setup
            .store
            .runs_for_task(setup.v1_task.id)
            .unwrap()
            .is_empty(),
        "the v1 task never ran"
    );
    let _ = &setup.dir;
    (setup, run_id, bytes)
}

/// `task` の決定の行のうち key が `key` のもの。
pub(super) fn rows_with_key(setup: &Setup, key: &str) -> Vec<task_core::decision::DecisionRow> {
    setup
        .store
        .decisions_list(None)
        .unwrap()
        .into_iter()
        .filter(|r| r.task_id == setup.v2_task.id && r.key == key)
        .collect()
}

/// v2 の文書の task の event のうち、本文（JSON）に `run_id` と `needle` の両方を含むもの。
fn run_events_containing(setup: &Setup, run_id: &str, needle: &str) -> Vec<String> {
    setup
        .store
        .events_for(setup.v2_task.id)
        .unwrap()
        .into_iter()
        .map(|(_, e)| serde_json::to_string(&e).unwrap())
        .filter(|s| s.contains(run_id) && s.contains(needle))
        .collect()
}

/// serde が並びでない値に返す誤りの語（`Rule::Shape` の detail に入る）。
pub(super) const NOT_A_SEQUENCE: &str = "expected a sequence";

/// 不変条件: `celeris.strategy/1` の型に合わない戦略の文書（候補の `rejected_by` が文字列）を成果物にした run の
/// `strategy-approve-v<n>` は承認の決定の行にならず、`validate_document` の違反（`Rule::Shape`、serde の誤り
/// 「expected a sequence」）がその run の event に残る（書いた側に違反が返る）。
///
/// 既存の試験で検出できない理由: worker の決定の試験（`nontree_decisions.rs`・`tree_decisions.rs`）は決定の形・指す先・
/// key の重複・上限だけを見て、問いが指す戦略の文書を読まない。文書の検査（`validate_document`）の試験
/// （`task-core` の `strategy/tests.rs`・`task-api` の `strategy_gate`）は CoS の `task.create` の gate の経路だけを通り、
/// worker の `result.json` の `decisions` から決定を作る経路を通らない。`goal_loop_impl_e2e_strategy_pivot` は型の合う文書を
/// 試験の側で検査してから決定の event を直接書くので、型の合わない文書が決定になる経路を通らない（2026-12-10 の実 LLM の
/// C11 の pivot の再試行で初めて出た）。
#[tokio::test]
async fn strategy_doc_type_string_rejected_by_makes_no_approval_decision() {
    let (setup, run_id, bytes) = run_v2_writer(RejectedBy::String).await;

    // 前提: 試行の v2 の形。gate の照合の違反は型の 1 件（serde の「expected a sequence」）だけ。
    let doc: Value = serde_json::from_slice(&bytes).unwrap();
    let a = doc["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == A)
        .unwrap();
    assert_eq!(a["rejected_by"], json!(REFUTE));
    let violations = gate_violations(&setup, &run_id, &bytes);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].rule, strategy::Rule::Shape, "{violations:?}");
    assert!(
        violations[0].detail.contains(NOT_A_SEQUENCE),
        "{violations:?}"
    );

    let key = strategy::approval_decision_key(2);
    let rows = rows_with_key(&setup, &key);
    assert!(
        rows.is_empty(),
        "a document that does not match celeris.strategy/1 must not become {key}: {:?}",
        rows.iter()
            .map(|r| (&r.id, &r.status, &r.request.question))
            .collect::<Vec<_>>()
    );
    let returned = run_events_containing(&setup, &run_id, NOT_A_SEQUENCE);
    assert!(
        !returned.is_empty(),
        "the run's events carry the validate_document violation ({NOT_A_SEQUENCE})"
    );
}

/// 不変条件: 型の合う戦略の文書（`rejected_by` が並びの同じ v2）を成果物にした run の `strategy-approve-v2` は従来どおり
/// 決定の行 1 件（open、`needed_before: [self]`、出した run）になり、違反の語は event に出ない（修復が型の合う文書まで
/// 弾かないことを守る）。
///
/// 既存の試験で検出できない理由: 型の合う戦略の文書を worker の run が成果物にし、同じ run の `result.json` の `decisions` で
/// 承認を求める経路を通す試験は無い（`nontree_decisions.rs` の `strategy-approve-v1` は文書を作らず、問いも
/// `approval_question` の形でない）。文書を読む検査を決定の経路に足したとき、文書の場所・鎖・参照の引き方を誤って
/// 型の合う文書まで弾いても、既存の試験は落ちない。
#[tokio::test]
async fn strategy_doc_type_valid_v2_still_makes_approval_decision() {
    let (setup, run_id, bytes) = run_v2_writer(RejectedBy::List).await;

    // 前提: 文字列の試験と同じ文書で、`rejected_by` だけが並び。gate の照合の違反は 0。
    let violations = gate_violations(&setup, &run_id, &bytes);
    assert!(violations.is_empty(), "{violations:?}");

    let key = strategy::approval_decision_key(2);
    let rows = rows_with_key(&setup, &key);
    assert_eq!(rows.len(), 1, "{rows:?}");
    let row = &rows[0];
    assert_eq!(row.status, task_core::DecisionStatus::Open);
    assert_eq!(row.needed_before, vec!["self".to_string()]);
    assert_eq!(
        row.request.raised_by.run_id.as_deref(),
        Some(run_id.as_str())
    );
    assert_eq!(
        row.request.question,
        strategy::approval_question(SID, 2, &doc_sha256(&bytes))
    );
    assert!(
        run_events_containing(&setup, &run_id, NOT_A_SEQUENCE).is_empty(),
        "no type violation for a valid document"
    );
}

mod returned_reason;
mod v2_question;
mod worker_question;
