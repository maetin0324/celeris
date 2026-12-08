//! 人の修正・採否が Web と同じ API から controller の tick と実行の入口に反映される E2E（接頭辞 `goal_loop_human_ops_e2e_`。
//! ADR 2026-12-07-goal-loop-human-ops-e2e-harness、記録は agent-docs/progress/2026-12-07-goal-loop-human-ops-e2e/）。
//!
//! 土台は `support::human_ops::HumanOpsWorld`: 一時 DB、本番の組み立ての API の router を人の token（`human:web`）と
//! CoS の run の bearer で in-process に呼び、本番の `build_dispatcher` に control-ts の bundle（`support::script_compare`）
//! の `TsProjectDecider` を入れて controller の tick を仮想時刻で回す。LLM を呼ばない。本番の DB・config・daemon に
//! 触れない。bundle が無いと SKIP になるので `CELERIS_SCRIPT_REQUIRE_BUNDLE=1` で走らせる（SKIP でなく失敗）。
//!
//! 守る不変条件と、既存の試験で検出できない理由:
//! - Roadmap の修正（CoS が版 2 を提案し、人が `POST …/roadmap/proposals/{v}/decide` で採否を決める）が、次の
//!   controller の tick の判定の入力（承認済みの版の Outcome）を決める。承認なら版 2 の Outcome で root を起こし、root は
//!   版 2 を写す。却下なら版 1 のまま（却下は human_epoch を進めないので、次の判定は人の `POST …/controller/wake` で
//!   求める）。どちらも再起動（`SqliteStore::open` と dispatcher の作り直し）の後の tick で root を重複して起こさない。既存の `authority_ledger_roadmap_*`（task-api）は API と許可の判定だけで tick を
//!   通さず、`long_horizon_pilot_`・`project_controller_core_` は Roadmap を store に直接書き、HTTP の経路（人の token の
//!   検査・承認と同じ tx の human_epoch の前進）と CoS の提案の経路を通さない。
//! - 戦略の承認・却下（戦略 review の task が出した決定 `strategy-approve-v<n>` に、人が Web と同じ
//!   `POST /api/v1/decisions/{id}/answer` で答える）が、案件の `GET …/overview` の承認戦略（`approved_strategy`）と、
//!   その戦略を参照する実行の入口（CoS の `/cos/operations` の `task.create` に欄 `strategy`。strategy gate）に
//!   反映される。答える前と却下の後は overview に承認の版が無く（`needs_decision`）、起票は `strategy_unapproved` で
//!   止まり task を作らない。承認の後は overview が v1（`confirmed`・`approved_by` は `human:web`）を出し、同じ起票が
//!   通る。v2 を人が承認した後は v1 を参照する起票が `strategy_stale` で止まり、v2 は通る。controller の tick は、
//!   回答の前は判断を記録せず、回答の後は回答の human_epoch と wake（`decision_answered`・`human_changed`）で判断する。
//!   再起動の後の tick で起票は増えない。既存の `strategy_gate_*`（task-api）は決定の回答を store に直接積み、人の
//!   token の回答の経路（`plan_answer` の live な節点の検査・回答と同じ tx の human_epoch の前進）、controller の
//!   tick、overview を通さない。`project_overview_*`（task-api）は人の回答の HTTP を通すが、実行の入口と
//!   controller の tick を通さない。
//! - 決定の回答（planner の計画の決定 d1・d2 に、人が Web と同じ `POST /api/v1/decisions/{id}/answer` で答える）は、
//!   その決定を `needs_decisions` に持つ unit だけを待ち（`blocked(decision)`）から戻す。計画は本物の dispatcher が
//!   planner の run（worker の stub が計画を写す）から検証・採用し、人の `POST /tasks/{id}/execution/plan-gate` の
//!   承認の後、本物の `Dispatcher::tick` で決定を待たない unit c が回答の前に done になり、d1 の回答の後に a だけが
//!   走り、b は d2 を待ち続ける。再起動の後も b は止まり、a は走り直さない。既存の
//!   `unanswered_decision_blocks_only_dependents_and_answers_flow_into_inputs`（task-dispatch）は回答を
//!   `task_ops::decision::answer` の直呼びで入れ、計画の承認も store に直接書くので、人の token の経路（`require_admin`・
//!   `publish::check_before_sign`・回答と同じ tx の human_epoch の前進）と本番の組み立て（`build_dispatcher`・config の
//!   `[execution]`・fake の harness の subprocess）を通さない。task-api の `tests/decisions.rs`（`answering_an_open_decision_resumes_and_records_the_event` など）は HTTP を通すが、dispatcher の
//!   tick と WU の run を通さない。
//! - 待ちの解除（root が failed で終わり、controller が `root_failed:<root>` を 1 回聞いて `blocked` で待つ。CoS が人の
//!   発言を引いて次の試行の起票の許可を `POST …/authority/proposals` で提案し、人が Web の受信箱・案件の画面の「許可」
//!   「却下」と同じ POST で答える）: 許可（提案から `POST …/authority/grants`）なら次の tick で controller が再開し
//!   （`pc/resume/question`、根拠 `authority_answered`）、次の試行の root を 1 本だけ起こす（`pc/root-ended/answered`）。
//!   却下（`POST …/authority/proposals/{p}/dismiss`）なら再開（根拠 `question_dismissed`）の後も起票の許可が無いので
//!   root を起こさない。どちらも同じ key の問いを再び出さず、再起動（`SqliteStore::open` と dispatcher の作り直し）の後に
//!   仮想時刻を進めて tick を重ねても root・起票の判断・問いの数が増えない。既存の `goal_loop_impl_e2e_a_root_failed_*`・
//!   `goal_loop_effects_root_failed_*`（task-dispatch）は答えを store に直接書き（`authority_grant_insert_tx` と
//!   `authority_unblock_tx`）、人の token の検査・提案の受理（`proposal_id`）・却下の経路と本番の組み立て
//!   （`build_dispatcher`）を通さない。task-api の `authority_ledger_*` は HTTP を通すが controller の tick を通さない。

mod support;

use std::path::PathBuf;

use serde_json::{Value, json};
use support::human_ops::{HUMAN_ACTOR, HumanOpsWorld, Resp, approve_roadmap, outcome};
use task_core::chat::{ChatOpenThreadRequest, ChatPostMessageRequest, ChatSendMode};
use task_core::decision::{
    CostOfReversal, DecisionKind, DecisionOption, DecisionOrigin, DecisionPathEntry,
    DecisionRaisedBy, DecisionRequest, DecisionStatus,
};
use task_core::model::{ArtifactRef, Event, Status, Task, TaskId};
use task_core::project_proposal::sha256_hex;
use task_core::project_wake::ProjectControllerDecision;
use task_core::strategy;
use task_core::{ProjectId, Trigger};
use time::OffsetDateTime;

const TEST: &str = "goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject";
const O1_ACCEPTANCE: &str = "計測 script が 3 回の反復で同じ値を出す";
const O2_ACCEPTANCE: &str = "報告に p50 と p95 の表がある";

/// 依頼文の block は `o1` だけ（Roadmap の版が依頼文の block に代わることも見る）。
const REQUEST: &str = "BenchFS の長期改善。\n\
```celeris-outcomes\n\
[{\"id\":\"o1\",\"title\":\"計測の土台\",\"acceptance\":[\"計測 script が 3 回の反復で同じ値を出す\"]}]\n\
```\n";

/// 人が版 1（`o1`）を承認済みの案件で、CoS が版 2（`o1` を取り下げ `o2` を足す）を提案した世界。controller はまだ
/// tick していない。
async fn with_v2_proposed() -> Option<HumanOpsWorld> {
    let mut w = HumanOpsWorld::start(TEST, REQUEST, |store, project| {
        let v1 = approve_roadmap(
            store,
            project,
            vec![outcome("o1", &[O1_ACCEPTANCE], &[])],
            HUMAN_ACTOR,
            OffsetDateTime::now_utc(),
        );
        assert_eq!(v1, 1);
    })
    .await?;
    let body = json!({
        "base_version": 1,
        "change_reason": "計測の土台は別の案件で済んだので、性能の報告に切り替える",
        "outcomes": [
            {"id": "o1", "title": "計測の土台", "acceptance": [O1_ACCEPTANCE], "priority": 0,
             "depends_on": [], "dropped": true},
            {"id": "o2", "title": "性能の報告", "acceptance": [O2_ACCEPTANCE], "priority": 0,
             "depends_on": [], "dropped": false},
        ],
    });
    let path = w.project_path("/roadmap/proposals");
    let r = w.cos("POST", &path, body).await;
    assert!(
        r.status == 200 || r.status == 201,
        "CoS roadmap_propose: {} {}",
        r.status,
        r.body
    );
    assert_eq!(version_status(&w, 2).await.as_deref(), Some("proposed"));
    assert_eq!(
        approved_version(&w).await,
        1,
        "a proposal does not move the version"
    );
    assert!(w.roots().is_empty(), "no tick yet");
    Some(w)
}

/// `GET …/roadmap` の版（今の approved の版）。
async fn approved_version(w: &HumanOpsWorld) -> i64 {
    let r = w.get(&w.project_path("/roadmap")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body["version"].as_i64().expect("version")
}

/// `GET …/roadmap/history` の版 `version` の状態。
async fn version_status(w: &HumanOpsWorld, version: i64) -> Option<String> {
    let r = w.get(&w.project_path("/roadmap/history")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body["versions"]
        .as_array()
        .expect("versions")
        .iter()
        .find(|v| v["version"].as_i64() == Some(version))
        .and_then(|v| v["status"].as_str().map(str::to_owned))
}

/// 人の token で版 `version` を決める（Web の「承認」「却下」の button と同じ POST）。
async fn decide(w: &HumanOpsWorld, version: i64, decision: &str) -> Value {
    let path = w.project_path(&format!("/roadmap/proposals/{version}/decide"));
    let r = w
        .human(
            "POST",
            &path,
            json!({"decision": decision, "note": "人が確かめた"}),
        )
        .await;
    assert_eq!(r.status, 200, "decide {decision}: {}", r.body);
    r.body
}

/// 次の tick で root が 1 件起き、その root が `outcome` を提案し、Roadmap の版 `version` を写したことを確かめる。
/// 再起動（`SqliteStore::open` と dispatcher の作り直し）の後の tick でも root は増えない。
fn assert_next_tick_launches(w: &mut HumanOpsWorld, outcome: &str, version: i64) {
    w.tick();
    assert_eq!(
        w.launched_outcomes(),
        vec![vec![outcome.to_owned()]],
        "decisions: {:?}",
        w.decisions()
            .iter()
            .map(|d| (&d.validation, &d.proposal_json))
            .collect::<Vec<_>>()
    );
    let roots = w.roots();
    assert_eq!(roots.len(), 1, "one root");
    assert_eq!(
        w.root_versions().get(&roots[0].to_string()).copied(),
        Some(version),
        "the root captures the approved roadmap version"
    );
    w.restart();
    w.tick();
    assert_eq!(w.roots().len(), 1, "no duplicate root after a restart");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject() {
    // 承認: 人が版 2 を承認すると、次の tick は版 2 の Outcome（o2）で判定する。
    let Some(mut w) = with_v2_proposed().await else {
        return;
    };
    let row = decide(&w, 2, "approve").await;
    assert_eq!(row["status"], "approved", "{row}");
    assert_eq!(approved_version(&w).await, 2);
    assert_eq!(version_status(&w, 1).await.as_deref(), Some("superseded"));
    assert_next_tick_launches(&mut w, "o2", 2);

    // 却下: 別の案件で人が版 2 を却下すると、次に判定する tick は版 1 の Outcome（o1）のまま判定する。却下は方針を
    // 変えないので human_epoch を進めず（`post_decide` は承認のときだけ進める）、却下だけでは controller は起きない。
    // 次の判定は人の `POST …/controller/wake`（Web・CoS と同じ API）で求める。
    let Some(mut w) = with_v2_proposed().await else {
        return;
    };
    let row = decide(&w, 2, "reject").await;
    assert_eq!(row["status"], "rejected", "{row}");
    assert_eq!(approved_version(&w).await, 1);
    w.tick();
    assert!(
        w.decisions().is_empty(),
        "a rejection alone does not wake the controller"
    );
    let r = w
        .human(
            "POST",
            &w.project_path("/controller/wake"),
            json!({"external_ref": "roadmap-v2-rejected", "note": "却下の後の判定を求める",
                   "idempotency_key": "reject-1"}),
        )
        .await;
    assert!(
        r.status == 200 || r.status == 201,
        "wake: {} {}",
        r.status,
        r.body
    );
    assert_next_tick_launches(&mut w, "o1", 1);
}

// ---------------------------------------------------------------------------
// 試験 2: 戦略の承認・却下（決定 `strategy-approve-v<n>`）
// ---------------------------------------------------------------------------

const STRATEGY_TEST: &str = "goal_loop_human_ops_e2e_strategy_approve_and_reject";
/// 戦略の文書の基準（task-core の strategy gate の試験と同じ fixture。案件・依頼・参照はこの世界のものに差し替える）。
const BASELINE: &str = include_str!("../../task-core/src/strategy/fixtures/baseline-v1.json");
/// 依頼文に Outcome の block を置かない（controller は root を起こさず、strategy root だけが案件の root になる）。
const STRATEGY_REQUEST: &str = "task-core の循環を減らす戦略を決めて実行する。";
/// 文書を作った run（文書の `actor.id` と成果物の `run_id`）。
const STRATEGY_RUN: &str = "01M7ZRUN00000000000000STV1";
/// 証拠の発言（chat の参照の sha256 はこの本文の SHA-256）。
const EVIDENCE_TEXT: &str = "最小の辺の集合を先に測りたい";
const EVIDENCE_TSV: &str = "scc\t55\n";
/// 実験を起票する open の候補。
const CANDIDATE: &str = "cut-min-edges";
const EXPERIMENT_TITLE: &str = "戦略の実行: cut-min-edges";

/// 案件の task の行（worker の stub の代わりに、試験が遷移を積む）。
fn project_task(project: ProjectId, title: &str) -> Task {
    let id = TaskId::new();
    let now = OffsetDateTime::now_utc();
    Task {
        harness_id: None,
        requirements: Default::default(),
        tree: None,
        paused_at: None,
        routing: None,
        mode: Default::default(),
        skills: Vec::new(),
        repos: Vec::new(),
        id,
        parent_id: None,
        kind: task_core::TaskKind::Execute,
        title: title.into(),
        objective: title.into(),
        acceptance: vec![task_core::Criterion {
            text: "文書がある".into(),
            check: task_core::Check::Human,
        }],
        inputs: vec![],
        depends_on: vec![],
        status: Status::Ready,
        priority: 0,
        worker_hint: task_core::WorkerHint {
            tier: task_core::Tier::Standard,
        },
        workspace: task_core::WorkspaceSpec::Local {
            path: PathBuf::from(id.to_string()),
            mode: None,
        },
        budget: task_core::Budget {
            max_turns: 10,
            max_wall_secs: 600,
            max_retries: 2,
            max_tokens: None,
        },
        attempts: 0,
        lease: None,
        created_at: now,
        updated_at: now,
        role: None,
        genre: None,
        aggregate: false,
        project_id: Some(project),
        milestone_id: None,
        assignee: None,
        conversation: None,
        labels: Vec::new(),
        category: Default::default(),
    }
}

/// 戦略の材料（証拠の task とその成果物、案件の thread の発言）を置いた世界。
struct StrategyWorld {
    w: HumanOpsWorld,
    evidence: TaskId,
    thread: String,
    message: String,
}

impl StrategyWorld {
    async fn start() -> Option<Self> {
        let mut w = HumanOpsWorld::start(STRATEGY_TEST, STRATEGY_REQUEST, |_, _| {}).await?;
        // CoS の run の入力は人の依頼の発言（起票の `instructed_by` が引く）。証拠の発言はその後に置く。
        w.cos_instruction();
        let evidence = project_task(w.project, "アーキの測定");
        w.store.create_task(&evidence, vec![]).expect("evidence");
        finish(&w, evidence.id);
        let now = OffsetDateTime::now_utc();
        let thread = w
            .store
            .cos_thread_open(
                &ChatOpenThreadRequest {
                    project_id: Some(w.project.to_string()),
                },
                now,
            )
            .expect("thread")
            .thread
            .id;
        let message = w
            .store
            .chat_message_post(
                &thread,
                &ChatPostMessageRequest {
                    client_message_id: "message-evidence".into(),
                    text: EVIDENCE_TEXT.into(),
                    attachment_ids: vec![],
                    reply_to_id: None,
                    mode: ChatSendMode::Queue,
                    resume_queue: false,
                    discussion_mode: None,
                },
                now,
            )
            .expect("message")
            .response
            .message
            .id;
        let s = Self {
            w,
            evidence: evidence.id,
            thread,
            message,
        };
        s.produce(s.evidence, "struct-deps.tsv", EVIDENCE_TSV);
        Some(s)
    }

    /// `task` の workspace に file を書き、`ArtifactProduced` を積む（worker の run の成果物の記録と同じ event）。
    fn produce(&self, task: TaskId, name: &str, text: &str) -> String {
        let path = format!("artifacts/{name}");
        let file = self
            .w
            .config
            .workspace_root
            .join(task.to_string())
            .join(&path);
        std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
        std::fs::write(&file, text).expect("write");
        let sha256 = sha256_hex(text);
        self.w
            .store
            .append_event(
                task,
                &Event::ArtifactProduced {
                    run_id: STRATEGY_RUN.into(),
                    artifact: ArtifactRef {
                        name: name.into(),
                        path,
                        sha256: sha256.clone(),
                        kind: "file".into(),
                        declared: true,
                    },
                },
            )
            .expect("artifact");
        sha256
    }

    /// 版 `version` の文書（承認前の `proposed`。案件・依頼の sha256・参照はこの世界のもの）。
    fn document(&self, version: u32, supersedes: Option<&Value>) -> Value {
        let mut doc: Value = serde_json::from_str(BASELINE).expect("fixture");
        let project = self.w.project.to_string();
        doc["project_id"] = json!(project);
        doc["version"] = json!(version);
        doc["idempotency_key"] = json!(format!("strategy:arch-v4-cycle:v{version}"));
        doc["actor"]["id"] = json!(STRATEGY_RUN);
        doc["source_revision"] =
            json!({"request_sha256": sha256_hex(STRATEGY_REQUEST), "roadmap_version": null});
        let evidence_task = json!({"kind": "task", "task_id": self.evidence.to_string()});
        doc["research_question"]["references"] = json!([evidence_task]);
        doc["evidence"][0]["references"] = json!([
            {"kind": "artifact", "task_id": self.evidence.to_string(), "name": "struct-deps.tsv",
             "sha256": sha256_hex(EVIDENCE_TSV)},
            {"kind": "chat", "thread_id": self.thread, "message_id": self.message, "revision": 1,
             "sha256": sha256_hex(EVIDENCE_TEXT)},
        ]);
        doc["evidence"][1]["references"] =
            json!([evidence_task, {"kind": "url", "url": "https://arxiv.org/abs/2401.00001"}]);
        doc["evidence"][2]["source"]["thread_id"] = json!(self.thread);
        doc["evidence"][2]["references"] = json!([evidence_task]);
        if let Some(prev) = supersedes {
            doc["supersedes"] = prev.clone();
            doc["change_reason"] = json!("反証を受けて候補を絞った");
        }
        doc
    }

    /// 戦略 review の task が文書を成果物に置き、決定 `strategy-approve-v<n>` を出す（worker の run が書く event と同じ。
    /// 人の答えではない）。返り値は文書の参照 `{task_id, name, sha256}` と決定の id。
    fn review(&self, review: TaskId, doc: &Value) -> (Value, String) {
        let version = u32::try_from(doc["version"].as_u64().expect("version")).expect("u32");
        let name = strategy::artifact_name("arch-v4-cycle", version);
        let text = serde_json::to_string_pretty(doc).expect("json");
        let sha256 = self.produce(review, &name, &text);
        let id = format!("d-{}", TaskId::new());
        let opt = |key: &str| DecisionOption {
            key: key.into(),
            label: key.into(),
            consequence: None,
        };
        let request = DecisionRequest {
            id: id.clone(),
            key: strategy::approval_decision_key(version),
            kind: DecisionKind::Choice,
            question: strategy::approval_question("arch-v4-cycle", version, &sha256),
            options: vec![opt(strategy::APPROVE_OPTION), opt(strategy::REJECT_OPTION)],
            recommended: strategy::APPROVE_OPTION.into(),
            cost_of_reversal: CostOfReversal::Medium,
            cost_note: None,
            needed_before: vec!["self".into()],
            path: vec![DecisionPathEntry {
                task_id: review,
                title: "戦略 review".into(),
                stage: None,
                unit: None,
            }],
            raised_by: DecisionRaisedBy {
                task_id: review,
                run_id: Some(STRATEGY_RUN.into()),
                origin: DecisionOrigin::Worker,
            },
            status: DecisionStatus::Open,
            answer: None,
            withdrawn_reason: None,
        };
        self.w
            .store
            .append_event(
                review,
                &Event::DecisionRequested {
                    decision: Box::new(request),
                },
            )
            .expect("decision");
        (
            json!({"task_id": review.to_string(), "name": name, "sha256": sha256}),
            id,
        )
    }

    /// 戦略 review の task（版ごとに 1 件）を作り、文書と承認の決定を出す。
    fn new_review(&self, doc: &Value) -> (TaskId, Value, String) {
        let review = project_task(self.w.project, "戦略 review");
        self.w.store.create_task(&review, vec![]).expect("review");
        let (pointer, decision) = self.review(review.id, doc);
        (review.id, pointer, decision)
    }

    /// 人の token で決定に答える（Web の決定の回答の button と同じ `POST /api/v1/decisions/{id}/answer`）。
    async fn answer(&self, decision: &str, option: &str) {
        let r = self
            .w
            .human(
                "POST",
                &format!("/api/v1/decisions/{decision}/answer"),
                json!({"option": option, "note": "人が文書を読んだ"}),
            )
            .await;
        assert_eq!(r.status, 200, "answer {option}: {}", r.body);
    }

    /// CoS が戦略を参照して実験の task を起票する（`/cos/operations` の `task.create` に欄 `strategy`）。controller が
    /// `enabled` の案件の root なので、run の入力の人の発言を `instructed_by` に引く（無ければ
    /// `project_controller_owns_launch` で戦略の検査の前に止まる）。
    async fn execute(&mut self, pointer: &Value) -> Resp {
        let mut strategy = pointer.clone();
        strategy["candidate"] = json!(CANDIDATE);
        let body = json!({
            "title": EXPERIMENT_TITLE,
            "objective": "承認された戦略の候補を試す",
            "acceptance": [{"type": "artifact_exists", "name": "result.md"}],
            "project_id": self.w.project.to_string(),
            "execution": "atomic",
        });
        let instruction = self.w.cos_instruction();
        self.w
            .cos_op(
                "POST",
                "/api/v1/tasks",
                body,
                json!({"strategy": strategy, "instructed_by": instruction}),
            )
            .await
    }

    /// 起票を拒否されたことと、その code（`codes` にも含む）。実験の task は増えない。
    async fn refused(&mut self, pointer: &Value, code: &str) {
        let before = self.experiments().len();
        let r = self.execute(pointer).await;
        assert_eq!(r.status, 422, "{}", r.body);
        assert_eq!(r.body["code"], code, "{}", r.body);
        assert!(
            r.body["codes"]
                .as_array()
                .is_some_and(|c| c.contains(&json!(code))),
            "{}",
            r.body
        );
        assert_eq!(
            self.experiments().len(),
            before,
            "a refused entry created a task"
        );
    }

    /// 起票が通り、実験の task が案件の root として 1 件増えたこと。その task の id。
    async fn accepted(&mut self, pointer: &Value) -> TaskId {
        let before = self.experiments().len();
        let r = self.execute(pointer).await;
        assert_eq!(r.status, 200, "{}", r.body);
        assert_eq!(r.body["operation"]["action"], "task.create", "{}", r.body);
        let after = self.experiments();
        assert_eq!(after.len(), before + 1, "the entry creates one task");
        *after.last().expect("experiment")
    }

    /// CoS が起票した実験の task（作られた順）。
    fn experiments(&self) -> Vec<TaskId> {
        let mut rows: Vec<Task> = self
            .w
            .store
            .list(None)
            .expect("list")
            .into_iter()
            .filter(|t| t.project_id == Some(self.w.project) && t.title == EXPERIMENT_TITLE)
            .collect();
        rows.sort_by_key(|t| t.created_at);
        rows.into_iter().map(|t| t.id).collect()
    }

    /// 案件の overview の `approved_strategy` の entry（`<review の task>/arch-v4-cycle`）。
    async fn overview_entry(&self, review: TaskId) -> Value {
        let r = self.w.get(&self.w.project_path("/overview")).await;
        assert_eq!(r.status, 200, "{}", r.body);
        let item = r.body["items"]
            .as_array()
            .expect("items")
            .iter()
            .find(|i| i["key"] == "approved_strategy")
            .cloned()
            .expect("approved_strategy");
        let id = format!("{review}/arch-v4-cycle");
        item["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .find(|e| e["id"] == id.as_str())
            .cloned()
            .unwrap_or_else(|| panic!("no entry {id}: {item}"))
    }

    /// controller の判断を 1 回回し、新しい判断が人の回答の human_epoch（`after` 以上）と回答の wake
    /// （`decision_answered`・`human_changed`）で判定したことを確かめる。
    fn tick_sees_human(&mut self, after: i64) -> ProjectControllerDecision {
        let before = self.w.decisions().len();
        self.w.tick();
        let rows = self.w.decisions();
        assert!(rows.len() > before, "the human answer wakes the controller");
        let last = rows.last().cloned().expect("decision");
        assert!(
            last.human_epoch >= after,
            "the tick judges with the human's epoch: {} < {after}",
            last.human_epoch
        );
        let record: Value = serde_json::from_str(&last.proposal_json).expect("record");
        let wakes: Vec<&str> = record["input"]["wakes"]
            .as_array()
            .expect("wakes")
            .iter()
            .filter_map(|w| w["kind"].as_str())
            .collect();
        for kind in ["decision_answered", "human_changed"] {
            assert!(wakes.contains(&kind), "{kind} in {wakes:?}");
        }
        last
    }
}

/// 戦略 review の task を、worker の stub の run と final review（Critic）が通った done にする（人の操作ではない）。
fn finish(w: &HumanOpsWorld, task: TaskId) {
    for (name, trigger) in [
        ("dispatch", Trigger::Dispatch),
        ("worker done", Trigger::WorkerDone),
        ("review pass", Trigger::ReviewPass),
    ] {
        w.store
            .apply_transition(task, trigger, None)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    assert_eq!(
        w.store.get(task).expect("get").expect("task").status,
        Status::Done
    );
}

/// 案件の controller の human_epoch（`GET …/controller`）。
async fn human_epoch(w: &HumanOpsWorld) -> i64 {
    let r = w.get(&w.project_path("/controller")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body["state"]["human_epoch"]
        .as_i64()
        .expect("human_epoch")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goal_loop_human_ops_e2e_strategy_approve_and_reject() {
    // 却下: 人が v1 を却下すると、overview に承認戦略が出ず、CoS の起票は未承認で止まる。
    let Some(mut s) = StrategyWorld::start().await else {
        return;
    };
    s.w.tick();
    let v1 = s.document(1, None);
    let (review, pointer, decision) = s.new_review(&v1);
    let entry = s.overview_entry(review).await;
    assert_eq!(entry["mark"], "needs_decision", "{entry}");
    assert_eq!(entry["detail"]["pending_versions"], json!([1]), "{entry}");
    s.w.tick();
    assert!(s.w.decisions().is_empty(), "no judgment before the answer");
    let epoch = human_epoch(&s.w).await;
    s.answer(&decision, strategy::REJECT_OPTION).await;
    assert!(human_epoch(&s.w).await > epoch, "the answer is a human op");
    finish(&s.w, review);
    s.tick_sees_human(epoch + 1);
    let entry = s.overview_entry(review).await;
    assert_eq!(entry["detail"]["approved"], Value::Null, "{entry}");
    assert_eq!(entry["mark"], "needs_decision", "{entry}");
    s.refused(&pointer, "strategy_unapproved").await;
    s.w.tick();
    assert_eq!(s.w.roots(), vec![s.evidence, review], "no experiment root");

    // 承認: 別の案件で人が v1 を承認すると、overview の承認戦略が v1 になり、同じ起票が通る。承認の前は未承認で止まる。
    let Some(mut s) = StrategyWorld::start().await else {
        return;
    };
    s.w.tick();
    let v1 = s.document(1, None);
    let (review, pointer, decision) = s.new_review(&v1);
    s.refused(&pointer, "strategy_unapproved").await;
    s.w.tick();
    assert!(s.w.decisions().is_empty(), "no judgment before the answer");
    let epoch = human_epoch(&s.w).await;
    s.answer(&decision, strategy::APPROVE_OPTION).await;
    finish(&s.w, review);
    s.tick_sees_human(epoch + 1);
    let entry = s.overview_entry(review).await;
    assert_eq!(entry["mark"], "confirmed", "{entry}");
    assert_eq!(entry["detail"]["approved"]["version"], 1, "{entry}");
    assert_eq!(
        entry["detail"]["approved"]["approved_by"], HUMAN_ACTOR,
        "{entry}"
    );
    assert_eq!(entry["detail"]["stale"], json!([]), "{entry}");
    let experiment = s.accepted(&pointer).await;
    // controller の次の tick は、起票された実験の task を strategy root（v1 の文書を参照する root）として読む。
    s.w.tick();
    assert_eq!(s.w.roots(), vec![s.evidence, review, experiment]);
    let creates = task_core::strategy_reads::strategy_task_creates(&s.w.store, Some(experiment))
        .expect("strategy_task_creates");
    assert_eq!(creates.len(), 1, "{creates:?}");
    assert_eq!(json!(creates[0].1.name), pointer["name"]);

    // stale: 承認の後に版を上げる（v2 を別の review で出し、人が承認する）と、v1 を参照する起票は strategy_stale で
    // 止まり、v2 を参照する起票は通る。
    let v2 = s.document(2, Some(&pointer));
    let (review2, pointer2, decision2) = s.new_review(&v2);
    s.refused(&pointer2, "strategy_unapproved").await;
    let epoch = human_epoch(&s.w).await;
    s.answer(&decision2, strategy::APPROVE_OPTION).await;
    finish(&s.w, review2);
    s.tick_sees_human(epoch + 1);
    let entry = s.overview_entry(review2).await;
    assert_eq!(entry["mark"], "confirmed", "{entry}");
    assert_eq!(entry["detail"]["approved"]["version"], 2, "{entry}");
    s.refused(&pointer, "strategy_stale").await;
    s.accepted(&pointer2).await;
    s.w.restart();
    s.w.tick();
    assert_eq!(
        s.experiments().len(),
        2,
        "no duplicate entry after a restart"
    );
}

// ---------------------------------------------------------------------------
// 試験 3: 決定の回答（計画の決定 d1・d2 と、それを `needs_decisions` に持つ unit）
// ---------------------------------------------------------------------------

const DECISION_TEST: &str = "goal_loop_human_ops_e2e_decision_answer_releases_only_waiting_unit";
/// 依頼文に Outcome の block を置かない（controller は root を起こさない。計画の root は試験が置く）。
const DECISION_REQUEST: &str = "計画の決定に人が答えた所だけを進める。";
/// 木の分解を有効にする（dispatcher の tree の試験の `tree_dispatcher` と同じ: gate `on`・`[execution.tree]`）。
const TREE_CONFIG: &str = "\n[execution]\ngate = \"on\"\n\n[execution.tree]\nenabled = true\n";
/// 落ち着くまで回す tick の上限と、run・判定の無い tick がこの数だけ続いたら落ち着いたとみなす数（tree_decisions の
/// `run_until_quiet` と同じ）。
const SETTLE_MAX_TICKS: usize = 1500;
const SETTLE_QUIET_TICKS: usize = 50;

/// 計画の leaf の unit（段階 `s1`、check は `true`）。
fn plan_leaf(key: &str) -> Value {
    json!({
        "key": key,
        "stage": "s1",
        "kind": "implement",
        "title": format!("Leaf {key}"),
        "objective": format!("Implement {key} thoroughly and completely"),
        "depends_on": [],
        "done_when": [format!("{key} is done")],
        "checks": [{"cmd": "true", "expect_exit": 0}],
    })
}

/// 計画の決定（`needed_before` は unit の key）。
fn plan_decision(key: &str, unit: &str) -> Value {
    json!({
        "key": key,
        "question": format!("{unit} の前に決める {key}"),
        "options": [{"key": "org-vault", "label": "組織の金庫"}, {"key": "manual", "label": "手で入れる"}],
        "recommended": "org-vault",
        "cost_of_reversal": "medium",
        "needed_before": [unit],
    })
}

/// planner の計画（`celeris.execution-plan/3`）: 段階 s1 に leaf a・b・c。a は d1、b は d2 を待ち、c は決定を待たない。
fn decision_plan() -> Value {
    json!({
        "schema": task_core::EXECUTION_PLAN_SCHEMA_V3,
        "rationale": "a と b は人の決定を待ち、c は待たない",
        "stages": [{"key": "s1", "kind": "implement", "title": "Stage s1"}],
        "units": [plan_leaf("a"), plan_leaf("b"), plan_leaf("c")],
        "decisions": [plan_decision("d1", "a"), plan_decision("d2", "b")],
    })
}

/// 案件の compound の root（人の明示の compound。子が継ぐ予算は 30 turns）。作業場所に planner の stub が写す
/// `plan.json` を置く。
fn plan_root(w: &HumanOpsWorld) -> TaskId {
    let mut root = project_task(w.project, "決定を持つ計画");
    let ws = w.config.workspace_root.join(root.id.to_string());
    std::fs::create_dir_all(&ws).expect("root workspace");
    std::fs::write(ws.join("plan.json"), decision_plan().to_string()).expect("plan.json");
    root.workspace = task_core::WorkspaceSpec::Local {
        path: ws,
        mode: None,
    };
    root.budget.max_turns = 30;
    root.routing = Some(task_core::TaskRouting {
        execution_hint: Some(task_core::ExecutionHintSpec {
            mode: task_core::ExecutionMode::Compound,
            explicit: true,
        }),
        ..Default::default()
    });
    w.store.create_task(&root, vec![]).expect("root");
    root.id
}

/// 本物の `Dispatcher::tick` を落ち着くまで回す（決定を待つ unit が残る木は `idle` にならないので、run・判定・
/// 実行中の task の無い tick が [`SETTLE_QUIET_TICKS`] 続いたら止める）。
async fn settle(w: &mut HumanOpsWorld) {
    let mut quiet = 0;
    for _ in 0..SETTLE_MAX_TICKS {
        let r = w.dispatch();
        if r.idle {
            return;
        }
        let in_db = |status| !w.store.list(Some(status)).expect("list").is_empty();
        let busy = r.reclaimed + r.dispatched + r.finished + r.reviewed + r.in_flight > 0
            || in_db(Status::Running)
            || in_db(Status::Reviewing);
        quiet = if busy { 0 } else { quiet + 1 };
        if quiet >= SETTLE_QUIET_TICKS {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the dispatcher never settled");
}

fn plan_unit(w: &HumanOpsWorld, root: TaskId, key: &str) -> task_core::WorkUnitRow {
    w.store
        .work_units_for(root)
        .expect("work units")
        .into_iter()
        .find(|u| u.key == key)
        .unwrap_or_else(|| panic!("no unit {key}"))
}

fn plan_decision_row(w: &HumanOpsWorld, root: TaskId, key: &str) -> task_core::DecisionRow {
    w.store
        .decisions_list(Some(root))
        .expect("decisions")
        .into_iter()
        .rfind(|r| r.key == key)
        .unwrap_or_else(|| panic!("no decision {key}"))
}

/// unit `key` が決定を待って止まり（`blocked(decision)`）、一度も run していない。
fn assert_waits(w: &HumanOpsWorld, root: TaskId, key: &str, decision: &str) {
    let u = plan_unit(w, root, key);
    assert_eq!(u.status, task_core::WorkUnitStatus::Blocked, "{key}: {u:?}");
    assert_eq!(
        u.blocked_reason,
        Some(task_core::WorkUnitBlockedReason::Decision),
        "{key}: {u:?}"
    );
    assert_eq!(u.runs, 0, "{key} has not run");
    assert_eq!(u.needs_decisions, vec![decision.to_owned()], "{key}");
}

/// unit `key` が 1 回 run して done になった。
fn assert_done_once(w: &HumanOpsWorld, root: TaskId, key: &str) {
    let u = plan_unit(w, root, key);
    assert_eq!(u.status, task_core::WorkUnitStatus::Done, "{key}: {u:?}");
    assert_eq!(u.runs, 1, "{key} ran once");
}

/// root の event のうち、unit `key` の遷移（seq と遷移先）。
fn unit_moves(events: &[(u64, Event)], key: &str) -> Vec<(u64, task_core::WorkUnitStatus)> {
    events
        .iter()
        .filter_map(|(seq, e)| match e {
            Event::WorkUnitTransitioned { key: k, to, .. } if k == key => Some((*seq, *to)),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goal_loop_human_ops_e2e_decision_answer_releases_only_waiting_unit() {
    let Some(mut w) =
        HumanOpsWorld::start_with(DECISION_TEST, DECISION_REQUEST, TREE_CONFIG, |_, _| {}).await
    else {
        return;
    };
    let root = plan_root(&w);

    // planner の run（stub が計画を写す）を本物の dispatcher が検証・採用する。決定を持つ root の計画は人の承認を待ち、
    // 決定 d1・d2 は planner が出した path 付きの要求になり、a と b は `blocked(decision)` で止まる。
    settle(&mut w).await;
    for (key, unit) in [("d1", "a"), ("d2", "b")] {
        let row = plan_decision_row(&w, root, key);
        assert_eq!(row.status, DecisionStatus::Open, "{key}");
        assert_eq!(
            row.request.raised_by.origin,
            DecisionOrigin::Planner,
            "{key}"
        );
        assert_eq!(row.needed_before, vec![unit.to_owned()], "{key}");
    }
    assert_waits(&w, root, "a", "d1");
    assert_waits(&w, root, "b", "d2");
    assert_eq!(plan_unit(&w, root, "c").runs, 0, "the plan awaits approval");

    // 人が Web と同じ `POST /tasks/{id}/execution/plan-gate` で計画を承認すると、決定を待たない c だけが走る。
    let r = w
        .human(
            "POST",
            &format!("/api/v1/tasks/{root}/execution/plan-gate"),
            json!({"action": "approve", "note": "計画を読んだ"}),
        )
        .await;
    assert_eq!(r.status, 200, "plan-gate: {}", r.body);
    settle(&mut w).await;
    assert_done_once(&w, root, "c");
    assert_waits(&w, root, "a", "d1");
    assert_waits(&w, root, "b", "d2");
    assert_eq!(
        w.store.get(root).expect("get").expect("root").status,
        Status::Ready,
        "the root waits for its units"
    );

    // 人が Web と同じ `POST /api/v1/decisions/{id}/answer` で d1 だけに答える。回答は a だけを待ちから戻す。
    let d1 = plan_decision_row(&w, root, "d1");
    let r = w
        .human(
            "POST",
            &format!("/api/v1/decisions/{}/answer", d1.id),
            json!({"option": "manual", "note": "まず手で試す"}),
        )
        .await;
    assert_eq!(r.status, 200, "answer d1: {}", r.body);
    assert_eq!(r.body["effect"], "resume", "{}", r.body);
    assert_eq!(r.body["resumed"], json!(["a"]), "{}", r.body);
    assert_eq!(
        plan_unit(&w, root, "a").runs,
        0,
        "the answer itself runs nothing"
    );

    // 次の tick から a だけが走り、b は d2 を待ち続ける。
    settle(&mut w).await;
    assert_done_once(&w, root, "a");
    assert_waits(&w, root, "b", "d2");
    assert_done_once(&w, root, "c");
    assert_eq!(
        plan_decision_row(&w, root, "d1").status,
        DecisionStatus::Answered
    );
    let d2 = plan_decision_row(&w, root, "d2");
    assert_eq!(d2.status, DecisionStatus::Open);
    assert_eq!(
        w.store.get(root).expect("get").expect("root").status,
        Status::Ready,
        "b still holds the stage"
    );

    // events: 人の回答は d1 の 1 件だけ（主体は人の token の `human:web`）。c は回答の前に done、a は回答の後に初めて
    // 走り、b は一度も走らない。
    let events = w.store.events_for(root).expect("events");
    let answers: Vec<(u64, &str, &str)> = events
        .iter()
        .filter_map(|(seq, e)| match e {
            Event::DecisionAnswered { id, by, .. } => Some((*seq, id.as_str(), by.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(answers.len(), 1, "{answers:?}");
    let (answered_at, id, by) = answers[0];
    assert_eq!((id, by), (d1.id.as_str(), HUMAN_ACTOR));
    let running = task_core::WorkUnitStatus::Running;
    let done = task_core::WorkUnitStatus::Done;
    assert!(
        unit_moves(&events, "c")
            .iter()
            .any(|(seq, to)| *to == done && *seq < answered_at),
        "c finished before the answer"
    );
    let a_moves = unit_moves(&events, "a");
    assert!(
        a_moves.iter().any(|(_, to)| *to == running),
        "a ran: {a_moves:?}"
    );
    assert!(
        a_moves
            .iter()
            .filter(|(_, to)| *to == running)
            .all(|(seq, _)| *seq > answered_at),
        "a ran only after the answer: {a_moves:?}"
    );
    assert!(
        !unit_moves(&events, "b")
            .iter()
            .any(|(_, to)| *to == running),
        "b never ran"
    );

    // 再起動（`SqliteStore::open` と dispatcher の作り直し）の後も、b は止まったまま、a は走り直さない。
    w.restart();
    settle(&mut w).await;
    assert_done_once(&w, root, "a");
    assert_waits(&w, root, "b", "d2");
    assert_eq!(
        plan_decision_row(&w, root, "d2").status,
        DecisionStatus::Open
    );
}

// 試験 4（WU ops-wait）: controller の問いへの人の回答で待ちが解け、再起動の後も重複起票 0。

const WAIT_TEST: &str = "goal_loop_human_ops_e2e_wait_release_survives_restart";

/// 判断の記録の規則（`explanation.rule_id`。無ければ検証の結果）。
fn rule_of(d: &ProjectControllerDecision) -> String {
    let v: Value = serde_json::from_str(&d.proposal_json).unwrap_or(Value::Null);
    [
        &v["proposal"]["explanation"]["rule_id"],
        &v["explanation"]["rule_id"],
        &v["rule_id"],
    ]
    .into_iter()
    .find_map(|r| r.as_str().map(str::to_owned))
    .unwrap_or_else(|| d.validation.clone())
}

/// 効果が失敗していない `escalate` の問いの key（判断の古い順。同じ key が 2 回あれば聞き直し）。
fn escalate_keys(w: &HumanOpsWorld) -> Vec<String> {
    w.decisions()
        .iter()
        .filter(|d| d.effect_state != task_core::project_wake::EffectState::Failed)
        .filter_map(|d| serde_json::from_str::<Value>(&d.proposal_json).ok())
        .filter(|v| v["proposal"]["action"]["kind"] == "escalate")
        .filter_map(|v| {
            v["proposal"]["action"]["question_key"]
                .as_str()
                .map(str::to_owned)
        })
        .collect()
}

/// 案件の controller の phase（`GET …/controller`）。
async fn phase(w: &HumanOpsWorld) -> String {
    let r = w.get(&w.project_path("/controller")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body["state"]["phase"].as_str().expect("phase").to_owned()
}

/// 人が controller の mode を置く（Web の mode の button と同じ `PUT …/controller`）。`extra` は本文に足す欄。
async fn put_mode(w: &HumanOpsWorld, mode: &str, extra: Value) {
    let r = w.get(&w.project_path("/controller")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let revision = r.body["state"]["revision"].as_i64().expect("revision");
    let mut body = json!({"mode": mode, "expected_revision": revision,
                          "reason": "次の試行の起票は人が受信箱で 1 回ずつ許す"});
    if let (Value::Object(body), Value::Object(extra)) = (&mut body, extra) {
        body.extend(extra);
    }
    let r = w.human("PUT", &w.project_path("/controller"), body).await;
    assert_eq!(r.status, 200, "controller put {mode}: {}", r.body);
}

/// root を worker の再試行しない error で failed にする（worker の run の結果の代役。人の操作ではない。
/// `project_controller_core_s7_infra_failure_waits` と同じ遷移）。
fn fail_root(w: &HumanOpsWorld, root: TaskId) {
    if w.store.get(root).expect("get").expect("root").status == Status::Draft {
        w.store
            .apply_transition(root, Trigger::Accept, None)
            .expect("accept");
    }
    for (name, trigger) in [
        ("dispatch", Trigger::Dispatch),
        ("worker error", Trigger::WorkerError { retryable: false }),
    ] {
        w.store
            .apply_transition(root, trigger, None)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    assert_eq!(
        w.store.get(root).expect("get").expect("root").status,
        Status::Failed
    );
}

/// 今から `days` 日後（RFC3339）。
fn later(days: i64) -> String {
    (OffsetDateTime::now_utc() + time::Duration::days(days))
        .format(&time::format_description::well_known::Rfc3339)
        .expect("rfc3339")
}

/// 待ちの世界: 人が Roadmap v1（`o1`）を承認し、起票の許可を 1 回に絞って controller を上げ直した（`shadow` → `enabled`、
/// `launch_grant_budget` 1）案件。人は案件の CoS thread に指示を書く（CoS の提案の根拠）。最初の tick が `o1` の root を
/// 起こし（許可を使い切る）、その root が failed で終わると、controller は `root_failed:<root>` を 1 回聞いて `blocked` で
/// 待つ。答える前は tick を重ねても聞き直さず、root を起こさない。返り値は世界・root・問いの key・人の発言の id。
async fn with_root_failed_question() -> Option<(HumanOpsWorld, TaskId, String, String)> {
    let mut w = HumanOpsWorld::start(WAIT_TEST, REQUEST, |store, project| {
        approve_roadmap(
            store,
            project,
            vec![outcome("o1", &[O1_ACCEPTANCE], &[])],
            HUMAN_ACTOR,
            OffsetDateTime::now_utc(),
        );
    })
    .await?;
    put_mode(&w, "shadow", json!({})).await;
    put_mode(&w, "enabled", json!({"launch_grant_budget": 1})).await;
    let r = w
        .human(
            "POST",
            "/api/v1/chat/threads",
            json!({"project_id": w.project.to_string()}),
        )
        .await;
    assert!(r.status == 200 || r.status == 201, "thread: {}", r.body);
    let thread = r.body["thread"]["id"].as_str().expect("thread").to_owned();
    let r = w
        .human(
            "POST",
            &format!("/api/v1/chat/threads/{thread}/messages"),
            json!({"client_message_id": "human-ops-wait-1",
                   "text": "root が失敗したら、次の試行を起こすかは私が受信箱で決める",
                   "attachment_ids": [], "reply_to_id": null, "mode": "queue", "resume_queue": false}),
        )
        .await;
    assert_eq!(r.status, 202, "message: {}", r.body);
    let said = r.body["message"]["id"]
        .as_str()
        .expect("message id")
        .to_owned();

    w.tick();
    let roots = w.roots();
    assert_eq!(roots.len(), 1, "rules: {:?}", rules(&w));
    let root = roots[0];
    fail_root(&w, root);
    w.tick();
    let key = format!("root_failed:{root}");
    assert_eq!(
        escalate_keys(&w),
        vec![key.clone()],
        "rules: {:?}",
        rules(&w)
    );
    assert!(
        w.decisions().iter().any(|d| rule_of(d) == "pc/root-ended"),
        "rules: {:?}",
        rules(&w)
    );
    assert_eq!(phase(&w).await, "blocked");
    assert!(
        w.store
            .project_controller_notice_recorded(&format!(
                "project_controller:escalate:{}:{key}",
                w.project
            ))
            .expect("notice"),
        "the question reaches the human's inbox"
    );
    for _ in 0..3 {
        w.tick();
    }
    assert_eq!(escalate_keys(&w), vec![key.clone()], "asked once");
    assert_eq!(w.roots().len(), 1, "no root before the answer");
    assert_eq!(phase(&w).await, "blocked");
    Some((w, root, key, said))
}

fn rules(w: &HumanOpsWorld) -> Vec<String> {
    w.decisions().iter().map(rule_of).collect()
}

/// CoS が人の発言を引いて、問い `key` に答える次の試行の起票の許可（`launch_root`、案件の範囲、1 回）を提案する
/// （`authority.grant_propose`）。返り値は提案の行。
async fn cos_proposes_next_attempt(w: &mut HumanOpsWorld, key: &str, said: &str) -> Value {
    let body = json!({
        "question_key": key,
        "scope": {"kind": "project", "ref": w.project.to_string()},
        "action_class": "launch_root",
        "source": {"kind": "human_message", "ref": said},
        "expires_at": later(7),
        "budget": 1,
        "note": "人の発言のとおり、失敗した root の次の試行の起票を 1 回許すかを人に聞く",
    });
    let path = w.project_path("/authority/proposals");
    let r = w.cos("POST", &path, body).await;
    assert_eq!(r.status, 200, "CoS proposal: {}", r.body);
    let result = &r.body["operation"]["result"];
    assert_eq!(result["already_asked"], false, "{}", r.body);
    assert_eq!(result["proposal"]["question_key"], key, "{}", r.body);
    result["proposal"].clone()
}

/// 判断の記録に、問い `key` を根拠 `reason` で解いた再開（`pc/resume/question`）があるか。
fn resumed_by(w: &HumanOpsWorld, key: &str, reason: &str) -> bool {
    w.decisions().iter().any(|d| {
        rule_of(d) == "pc/resume/question"
            && d.proposal_json
                .contains(&format!("\"reason\":\"{reason}\""))
            && d.proposal_json.contains(key)
    })
}

/// 再起動の後に仮想時刻を進めて tick を重ねても、root・起票の判断・問いが増えないことを確かめる。
async fn assert_restart_adds_nothing(w: &mut HumanOpsWorld, roots: usize, key: &str) {
    let launched = w.launched_outcomes();
    let keys = escalate_keys(w);
    w.restart();
    for _ in 0..12 {
        w.advance(3600);
        w.tick();
    }
    w.restart();
    w.tick();
    assert_eq!(w.roots().len(), roots, "no duplicate root after restarts");
    assert_eq!(
        w.launched_outcomes(),
        launched,
        "no new launch after restarts"
    );
    assert_eq!(escalate_keys(w), keys, "no new question after restarts");
    assert_eq!(
        escalate_keys(w).iter().filter(|k| *k == key).count(),
        1,
        "{key} is asked once"
    );
    // 起票の判断の root key に重複が無い（同じ root を 2 回起こさない）。
    let mut root_keys: Vec<String> = w
        .decisions()
        .iter()
        .filter_map(|d| serde_json::from_str::<Value>(&d.proposal_json).ok())
        .filter(|v| v["proposal"]["action"]["kind"] == "launch_root")
        .filter_map(|v| {
            v["proposal"]["action"]["root"]["key"]
                .as_str()
                .map(str::to_owned)
        })
        .collect();
    let n = root_keys.len();
    root_keys.sort();
    root_keys.dedup();
    assert_eq!(root_keys.len(), n, "duplicate root keys: {root_keys:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goal_loop_human_ops_e2e_wait_release_survives_restart() {
    // 許可: 人が CoS の提案を受けて許可する（Web の「許可」と同じ `POST …/authority/grants`、`proposal_id` つき）。
    let Some((mut w, root1, key, said)) = with_root_failed_question().await else {
        return;
    };
    let proposal = cos_proposes_next_attempt(&mut w, &key, &said).await;
    let r = w
        .human(
            "POST",
            &w.project_path("/authority/grants"),
            json!({"scope": proposal["scope"], "action_class": proposal["action_class"],
                   "source": proposal["source"], "expires_at": proposal["expires_at"],
                   "budget": proposal["budget"], "note": proposal["note"],
                   "proposal_id": proposal["id"]}),
        )
        .await;
    assert_eq!(r.status, 201, "grant: {}", r.body);
    assert_eq!(r.body["question_key"], key.as_str(), "{}", r.body);
    assert_eq!(r.body["granted_by"], HUMAN_ACTOR, "{}", r.body);
    assert_eq!(w.roots().len(), 1, "the answer alone launches nothing");
    w.tick();
    assert!(
        resumed_by(&w, &key, "authority_answered"),
        "rules: {:?}",
        rules(&w)
    );
    let roots = w.roots();
    assert_eq!(roots.len(), 2, "one next attempt: {:?}", rules(&w));
    assert_eq!(roots[0], root1);
    assert!(
        rules(&w).iter().any(|r| r == "pc/root-ended/answered"),
        "rules: {:?}",
        rules(&w)
    );
    assert_eq!(
        w.launched_outcomes(),
        vec![vec!["o1".to_owned()], vec!["o1".to_owned()]]
    );
    assert_ne!(phase(&w).await, "blocked");
    assert_eq!(escalate_keys(&w), vec![key.clone()], "not asked again");
    assert_restart_adds_nothing(&mut w, 2, &key).await;

    // 却下: 人が CoS の提案を断る（Web の「却下」と同じ `POST …/authority/proposals/{p}/dismiss`）。controller は再開
    // するが、起票の許可が無いので次の試行の root を起こさない。同じ問いは聞き直さない。
    let Some((mut w, root1, key, said)) = with_root_failed_question().await else {
        return;
    };
    let proposal = cos_proposes_next_attempt(&mut w, &key, &said).await;
    let pid = proposal["id"].as_str().expect("proposal id").to_owned();
    let before = human_epoch(&w).await;
    let r = w
        .human(
            "POST",
            &w.project_path(&format!("/authority/proposals/{pid}/dismiss")),
            json!({}),
        )
        .await;
    assert_eq!(r.status, 200, "dismiss: {}", r.body);
    assert_eq!(
        human_epoch(&w).await,
        before + 1,
        "a dismissal is a human change"
    );
    w.tick();
    assert!(
        resumed_by(&w, &key, "question_dismissed"),
        "rules: {:?}",
        rules(&w)
    );
    assert_eq!(
        w.roots(),
        vec![root1],
        "no next attempt after the dismissal"
    );
    assert_eq!(
        escalate_keys(&w).iter().filter(|k| **k == key).count(),
        1,
        "not asked again: {:?}",
        escalate_keys(&w)
    );
    assert_restart_adds_nothing(&mut w, 1, &key).await;
}
