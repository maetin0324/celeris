//! ADR-0079 付記（2026-12-05）1.・2.: worker の `result.json` の `decisions` を受け付ける run の範囲の境界。
//! 受け付けるのは木の節点の run と、木の節点でない task のうち有効な計画が無い `TaskKind::Execute` の対話でない task の
//! worker の run だけ（`Dispatcher::accepts_worker_decisions`）。対話の run・v1/v2 の計画の WU の run・planner の run・
//! `Plan`/`Review`/`Approval` の task の run は受け付けない。読む側（`worker_decisions`）と前置きの節
//! （`RunContext.decision_requests` → `task_worker::preamble::decision_requests_section`）は同じ判定に従う。
//!
//! 各試験は `[execution.tree] enabled = true` で、worker の run の `result.json` に `needed_before: ["self"]` の
//! `decisions` を書かせて終える。受け付けない run の決定は 1 行も記録されず、task は付記の前と同じに進み、
//! worker に渡る `decision_requests` は偽。`nontree_decisions.rs`（範囲 (ii) の記録・止め・答えの流れ）と
//! `tree_decisions.rs`（木の節点の run）は受け付ける run だけを通すので、範囲を広げすぎる変更（判定から
//! 対話・kind・計画・planner の条件が落ちる）を検出できない。この file はその逆側を固める。
//! すべて偽のアダプタと一時ディレクトリだけで、外部ネットワークに出ない。

use std::collections::VecDeque;

use super::tree::{
    assert_replay_is_clean, leaf, stage, task_unit, tree_dispatcher, tree_limits, v3_plan,
};
use super::*;

/// 1 本の run の記録: 渡された task、`RunContext`、その run の本物の prompt（`claude_code::build_prompt`）。
#[derive(Clone)]
struct SeenRun {
    task: Task,
    context: task_worker::RunContext,
    prompt: String,
}

/// run の文脈と prompt を記録するアダプタ。planner の run には計画の列を順に `execution-plan.json` に書き、
/// `Plan` の task の run には `plan.json`（`VALID_PLAN`）を、reviewer の run には合格の `review.json` を書く。
/// reviewer でない run は必ず `result.json` を書き（前の run の `result.json` を読ませない）、`declares` が真を返す
/// run にだけ `decisions` を入れる。
struct ScopeAdapter {
    plans: StdMutex<VecDeque<String>>,
    decisions: serde_json::Value,
    declares: fn(&RunRequest) -> bool,
    seen: StdMutex<Vec<SeenRun>>,
}

impl ScopeAdapter {
    fn new(plans: Vec<String>, declares: fn(&RunRequest) -> bool) -> Self {
        ScopeAdapter {
            plans: StdMutex::new(plans.into_iter().collect()),
            decisions: self_decision("scope-approve-v1"),
            declares,
            seen: StdMutex::new(Vec::new()),
        }
    }

    fn runs(&self) -> Vec<SeenRun> {
        self.seen.lock().unwrap().clone()
    }

    /// reviewer の run を除いた run（worker・planner・WU の run）。
    fn worker_runs(&self) -> Vec<SeenRun> {
        self.runs()
            .into_iter()
            .filter(|r| r.task.kind != TaskKind::Review)
            .collect()
    }
}

fn every_run(_: &RunRequest) -> bool {
    true
}

fn planner_runs_only(req: &RunRequest) -> bool {
    req.context.execution_planner.is_some()
}

fn no_run(_: &RunRequest) -> bool {
    false
}

#[async_trait]
impl WorkerAdapter for ScopeAdapter {
    fn id(&self) -> &str {
        "instant"
    }
    async fn run(
        &self,
        req: RunRequest,
        run_id: &str,
        _limits: RunLimits,
        _sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        let prompt =
            task_worker::claude_code::build_prompt(&req.task, &req.context, run_id, "artifacts");
        self.seen.lock().unwrap().push(SeenRun {
            task: req.task.clone(),
            context: req.context.clone(),
            prompt,
        });
        std::fs::create_dir_all(&req.artifacts_dir).expect("artifacts dir");
        if req.task.kind == TaskKind::Review {
            std::fs::write(
                req.artifacts_dir.join("review.json"),
                r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"fine"}]}"#,
            )
            .expect("write review.json");
        } else {
            if req.context.execution_planner.is_some()
                && let Some(json) = self.plans.lock().unwrap().pop_front()
            {
                std::fs::write(req.artifacts_dir.join("execution-plan.json"), json)
                    .expect("write execution-plan.json");
            }
            if req.task.kind == TaskKind::Plan {
                std::fs::write(req.artifacts_dir.join("plan.json"), VALID_PLAN)
                    .expect("write plan.json");
            }
            let mut result = serde_json::json!({"summary": "ok", "evidence": []});
            if (self.declares)(&req) {
                result["decisions"] = self.decisions.clone();
            }
            std::fs::write(req.artifacts_dir.join("result.json"), result.to_string())
                .expect("write result.json");
        }
        Ok(RunOutcome {
            terminal: Terminal::Done {
                summary: "ok".into(),
                evidence: vec![],
                usage: None,
            },
            exit_code: Some(0),
        })
    }
}

/// `needed_before: ["self"]` の決定 1 件（D7 の形。受け付ける run なら記録されて仕事が答えまで止まる）。
fn self_decision(key: &str) -> serde_json::Value {
    serde_json::json!([{
        "key": key,
        "question": "この文書を承認するか",
        "options": [
            {"key": "approve", "label": "承認して次に進む"},
            {"key": "revise", "label": "差し戻して直す"}
        ],
        "recommended": "approve",
        "cost_of_reversal": "medium",
        "needed_before": ["self"],
    }])
}

/// 前置きの決定の要求の節の見出し（`decision_requests_section` の 1 行目）。
fn decision_heading() -> String {
    task_worker::preamble::decision_requests_section("artifacts")
        .lines()
        .next()
        .expect("the section has a heading")
        .to_string()
}

/// 決定が 1 行も無く、受信箱も空で、どの task にも `DecisionRequested` が無い。
fn assert_no_decisions(store: &Arc<SqliteStore>, ids: &[TaskId]) {
    assert!(
        store.decisions_list(None).unwrap().is_empty(),
        "{:?}",
        store.decisions_list(None).unwrap()
    );
    assert_eq!(task_ops::decision::open_count(store.as_ref()).unwrap(), 0);
    for id in ids {
        assert!(
            store
                .events_for(*id)
                .unwrap()
                .iter()
                .all(|(_, e)| !matches!(e, Event::DecisionRequested { .. })),
            "{id}"
        );
    }
}

/// run が決定の書き方を教えられていない（`decision_requests` が偽で、prompt に節の見出しが無い）。
fn assert_not_taught(run: &SeenRun, what: &str) {
    assert!(!run.context.decision_requests, "{what}");
    assert!(!run.prompt.contains(&decision_heading()), "{what}");
}

/// run が決定の書き方を教えられている（`decision_requests` が真で、prompt に節の見出しがある）。
fn assert_taught(run: &SeenRun, what: &str) {
    assert!(run.context.decision_requests, "{what}");
    assert!(
        run.prompt.contains(&decision_heading()),
        "{what}: {}",
        run.prompt
    );
}

fn command_task(dir: &std::path::Path) -> Task {
    new_task(
        dir,
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        1,
    )
}

/// (s1) 付記 2. の対話の run: 木の節点でない対話の task（`task_core::is_conversation` が真。`TaskKind::Execute` で
/// 計画も無いので、対話の条件が無ければ範囲 (ii) に入る）の run は、`result.json` に `self` の決定を書いても 1 行も
/// 記録せず、task は今までどおり返事を書いて done になり、worker に渡る `decision_requests` は偽。
///
/// 守る不変条件: 対話の task を答えまで止めない（人が話しかけた相手が受信箱の答えを待って返事をしなくなる）。既存の
/// 試験で検出できない理由: `conversation_cos.rs` の試験は `result.json` に `decisions` を書かせず、木も無効なので、
/// `accepts_worker_decisions` から対話の条件が落ちても通る。`nontree_decisions.rs` は対話でない task だけを見る。
#[tokio::test]
async fn scope_conversation_run_ignores_decisions() {
    let dir = tempfile::tempdir().unwrap();
    let workspace_root = dir.path().join("workspaces");
    std::fs::create_dir_all(&workspace_root).unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    seed_conversation_org(store.as_ref());
    let started = task_ops::conversation::start(
        store.as_ref(),
        "secretary",
        None,
        "戦略の文書を承認してよいか教えて",
        &[],
        &[],
        task_core::CONVERSATION_GENRE,
        OffsetDateTime::now_utc(),
    )
    .unwrap();
    let id = started.task.id;
    let adapter = Arc::new(ScopeAdapter::new(Vec::new(), every_run));
    let mut d = person_dispatcher(store.clone(), adapter.clone(), workspace_root, None);
    d.config.execution.gate = task_core::GateMode::On;
    d.config.execution.limits = tree_limits();

    // 前提: 木の節点でない、計画の無い Execute の対話の task。対話の条件だけが範囲の外に置く。
    let task = store.get(id).unwrap().unwrap();
    assert!(task_core::is_conversation(&task));
    assert_eq!(task.kind, TaskKind::Execute);
    assert!(task.tree.is_none());
    assert!(store.execution_plan_active(id).unwrap().is_none());
    assert!(!d.accepts_worker_decisions(&task).unwrap());

    let report = run_until_idle(&mut d, 400).await;
    assert!(report.idle, "{report:?}");
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Done);
    let thread = store.message_list("secretary", None, 20).unwrap();
    assert_eq!(thread.len(), 2, "{thread:?}");
    assert_eq!(thread[1].role, MessageRole::Node);
    assert_eq!(thread[1].text, "ok");
    let runs = adapter.worker_runs();
    assert_eq!(runs.len(), 1);
    assert_not_taught(&runs[0], "conversation run");
    assert_eq!(store.runs_for_task(id).unwrap().len(), 1);
    assert_no_decisions(&store, &[id]);
}

/// (s2) 付記 2. の v1/v2 の計画の WU の run: 木の節点でない task が v1 の計画（a → b → c）を持つとき、各 WU の run が
/// `result.json` に `self` の決定を書いても 1 行も記録せず、WU は止まらずに進んで task は done になり、
/// `decision_requests` は偽。
///
/// 守る不変条件: D7 の無い計画（v1/v2）の WU の run の決定は読まない（`needed_before` の止めと答えによる解放は v3 の
/// WU の行にしか無いので、読んでも止めと解放が効かない）。既存の試験で検出できない理由: `work_units.rs` の WU の
/// 試験は木を無効にし `decisions` を書かせない。`tree_decisions.rs` は v3 の計画の WU だけを通す。
/// `accepts_worker_decisions` から「有効な計画が無い」の条件が落ちる変更をどれも検出できない。
#[tokio::test]
async fn scope_v1_v2_plan_work_unit_ignores_decisions() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = command_task(dir.path());
    let id = task.id;
    store.insert(&task).unwrap();
    let plan = adopt_three_step_plan(&store, id);
    assert_eq!(plan.spec.schema, task_core::EXECUTION_PLAN_SCHEMA);
    let adapter = Arc::new(ScopeAdapter::new(Vec::new(), every_run));
    let mut d = tree_dispatcher(&store, adapter.clone());

    // 前提: 木の節点でない Execute の対話でない task で、有効な計画は v1。
    let task = store.get(id).unwrap().unwrap();
    assert!(task.tree.is_none());
    assert_eq!(task.kind, TaskKind::Execute);
    assert!(!task_core::is_conversation(&task));
    assert!(!d.accepts_worker_decisions(&task).unwrap());

    let report = run_until_idle(&mut d, 600).await;
    assert!(report.idle, "{report:?}");
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Done);
    let units = store.work_units_for(id).unwrap();
    assert_eq!(units.len(), 3);
    for u in &units {
        assert_eq!(u.status, task_core::WorkUnitStatus::Done, "{u:?}");
        assert_eq!(u.runs, 1, "{u:?}");
    }
    let runs = adapter.worker_runs();
    assert_eq!(
        runs.iter()
            .map(|r| r.context.work_unit.as_ref().map(|w| w.key.clone()))
            .collect::<Vec<_>>(),
        vec![Some("a".into()), Some("b".into()), Some("c".into())]
    );
    for r in &runs {
        assert_not_taught(r, "v1 work unit run");
    }
    assert_no_decisions(&store, &[id]);
}

/// (s3) 付記 2. の planner の run: 計画の無い compound な非木の task（task そのものは範囲 (ii) に入る:
/// `accepts_worker_decisions` が真）の planner の run は `decision_requests` が偽で、`result.json` に書いた `self`
/// の決定を記録しない（計画の `decisions`〈D2〉が正本の経路）。planner が出した v3 の計画を採用した後の leaf の run は
/// 木の節点の run なので教えられる（対照）。
///
/// 守る不変条件: planner の run は `result.json` の `decisions` を読まず、書き方も教えない。既存の試験で検出できない
/// 理由: `tree_decisions.rs` の planner は `result.json` に `decisions` を書かず、`nontree_decisions.rs` は atomic の
/// task だけを通す。前置きの判定から `!is_planner_dispatch` が落ちる変更や、`on_planner_finished` が `result.json` の
/// `decisions` を読む変更を検出できない。
#[tokio::test]
async fn scope_planner_run_ignores_decisions() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = compound_task(dir.path());
    let id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let plan = v3_plan(vec![stage("s1", false)], vec![leaf("a", "s1", &[])]);
    let adapter = Arc::new(ScopeAdapter::new(vec![plan], planner_runs_only));
    let mut d = tree_dispatcher(&store, adapter.clone());

    // 前提: 計画の無い、木の節点でない Execute の対話でない task（task は範囲 (ii) に入る）。
    let task = store.get(id).unwrap().unwrap();
    assert!(task.tree.is_none());
    assert!(store.execution_plan_active(id).unwrap().is_none());
    assert!(d.accepts_worker_decisions(&task).unwrap());

    let report = run_until_idle(&mut d, 1500).await;
    assert!(report.idle, "{report:?}");
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Done);
    let runs = adapter.worker_runs();
    let planners: Vec<&SeenRun> = runs
        .iter()
        .filter(|r| r.context.execution_planner.is_some())
        .collect();
    assert_eq!(planners.len(), 1, "one planner run");
    assert_not_taught(planners[0], "planner run");
    let leaves: Vec<&SeenRun> = runs
        .iter()
        .filter(|r| r.context.work_unit.as_ref().is_some_and(|w| w.key == "a"))
        .collect();
    assert_eq!(leaves.len(), 1, "one leaf run");
    assert_taught(leaves[0], "v3 leaf run (contrast)");
    let adopted = store.execution_plan_active(id).unwrap().unwrap();
    assert_eq!(adopted.spec.schema, task_core::EXECUTION_PLAN_SCHEMA_V3);
    assert_no_decisions(&store, &[id]);
    assert_replay_is_clean(&store);
}

/// (s4) 付記 2. の `Plan`・`Review`・`Approval` の task: 木の節点でない `TaskKind::Plan` の task は worker の run を
/// 起こす（`plan.json` を書く run。`worker_task.rs` の `TaskKind::Plan` の分岐）。その run が `result.json` に `self`
/// の決定を書いても 1 行も記録せず、`decision_requests` は偽で、task は計画の review を経て done になり子が draft で
/// できる。`Review` と `Approval` の task は worker の run を起こさない（`Review` は reviewer の run の記録で、
/// `worker_decisions` の呼び出しは `worker_finish.rs` の 2 か所だけ。`Approval` は人が答える task）。根拠は
/// `scope.md` に書き、ここでは `accepts_worker_decisions` が偽を返すことを確かめる。
///
/// 守る不変条件: 計画・判定・承認の task の run は D7 の「答えまで止めて次の run に渡す」の対象にしない。既存の試験で
/// 検出できない理由: `planning_and_gate.rs` の `Plan` の task の試験は木を無効にし `decisions` を書かせない。
/// `accepts_worker_decisions` から `TaskKind::Execute` の条件が落ちる変更を検出できない。
#[tokio::test]
async fn scope_non_execute_task_ignores_decisions() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let plan_kind = plan_task(dir.path(), 0);
    let id = plan_kind.id;
    store.insert(&plan_kind).unwrap();
    let adapter = Arc::new(ScopeAdapter::new(Vec::new(), every_run));
    let mut d = tree_dispatcher(&store, adapter.clone());

    // 前提: 木の節点でない、計画の無い、対話でない Plan の task。kind の条件だけが範囲の外に置く。
    let task = store.get(id).unwrap().unwrap();
    assert_eq!(task.kind, TaskKind::Plan);
    assert!(task.tree.is_none());
    assert!(!task_core::is_conversation(&task));
    assert!(store.execution_plan_active(id).unwrap().is_none());
    assert!(!d.accepts_worker_decisions(&task).unwrap());
    // Review・Approval の task（run を起こさない）も同じ判定で偽。
    for kind in [TaskKind::Review, TaskKind::Approval] {
        let mut other = command_task(dir.path());
        other.kind = kind;
        assert!(!d.accepts_worker_decisions(&other).unwrap(), "{kind:?}");
    }

    let report = run_until_idle(&mut d, 600).await;
    assert!(report.idle, "{report:?}");
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Done);
    let runs: Vec<SeenRun> = adapter
        .worker_runs()
        .into_iter()
        .filter(|r| r.task.id == id)
        .collect();
    assert_eq!(runs.len(), 1, "one Plan worker run");
    assert_eq!(runs[0].task.kind, TaskKind::Plan);
    assert_not_taught(&runs[0], "Plan task run");
    let children = store.list(Some(Status::Draft)).unwrap();
    assert_eq!(children.len(), 3, "the plan's children are drafted");
    assert_no_decisions(&store, &[id]);
}

/// (s5) 付記 1. の受け付ける run: 木の節点でない atomic な Execute の task の run（範囲 (ii)）と、木の節点の run
/// （v3 の計画を持つ root の leaf の WU の run と、`task.tree` を持つ子 task の run。範囲 (i)）には
/// `decision_requests` が真で渡り、本物の prompt に前置きの節（`decision_requests_section` の見出し）が出る。
/// planner の run には出ない。
///
/// 守る不変条件: 書き方を教える run と読む run が同じ判定（`accepts_worker_decisions`）に従う（教えずに読む run・
/// 教えたのに読まない run を作らない）。既存の試験で検出できない理由: `tree_decisions.rs` は木の run の
/// `decision_requests` を `any` でしか見ず、prompt の節を見ない。`nontree_decisions.rs` は非木の atomic の run の
/// `decision_requests` だけを見て、prompt の節と木の子 task の run を見ない。s1〜s4 と合わせて範囲の両側を固める。
#[tokio::test]
async fn scope_decision_requests_true_for_atomic_and_tree() {
    // 範囲 (ii): 木の節点でない atomic な Execute の task。
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = command_task(dir.path());
    let id = task.id;
    store.create_task(&task, vec![]).unwrap();
    let adapter = Arc::new(ScopeAdapter::new(Vec::new(), no_run));
    let mut d = tree_dispatcher(&store, adapter.clone());
    let report = run_until_idle(&mut d, 400).await;
    assert!(report.idle, "{report:?}");
    let stored = store.get(id).unwrap().unwrap();
    assert_eq!(stored.status, Status::Done);
    assert!(stored.tree.is_none());
    assert!(store.execution_plan_active(id).unwrap().is_none());
    assert!(d.accepts_worker_decisions(&stored).unwrap());
    let runs = adapter.worker_runs();
    assert_eq!(runs.len(), 1);
    assert!(runs[0].context.execution_planner.is_none());
    assert!(runs[0].context.work_unit.is_none());
    assert_taught(&runs[0], "non-tree atomic Execute run");

    // 範囲 (i): v3 の計画を持つ root の leaf の WU の run と、`task.tree` を持つ子 task の run。
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut root = compound_task(dir.path());
    // 子が継ぐ予算（tree_decisions の `root_task` と同じ）。
    root.budget.max_turns = 30;
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let plan = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("a", "s1", &[]), task_unit("k", "s1", &[], "true")],
    );
    let adapter = Arc::new(ScopeAdapter::new(vec![plan], no_run));
    let mut d = tree_dispatcher(&store, adapter.clone());
    let report = run_until_idle(&mut d, 1500).await;
    assert!(report.idle, "{report:?}");
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    let runs = adapter.worker_runs();
    let planner: Vec<&SeenRun> = runs
        .iter()
        .filter(|r| r.context.execution_planner.is_some())
        .collect();
    assert_eq!(planner.len(), 1);
    assert_not_taught(planner[0], "planner run of the tree root");
    let leaf_runs: Vec<&SeenRun> = runs
        .iter()
        .filter(|r| r.context.work_unit.as_ref().is_some_and(|w| w.key == "a"))
        .collect();
    assert_eq!(leaf_runs.len(), 1);
    assert_eq!(leaf_runs[0].task.id, root_id);
    assert_taught(leaf_runs[0], "v3 leaf run");
    let child_runs: Vec<&SeenRun> = runs
        .iter()
        .filter(|r| r.task.parent_id == Some(root_id) && r.context.execution_planner.is_none())
        .collect();
    assert_eq!(child_runs.len(), 1, "one atomic run of the child task");
    let child = store.get(child_runs[0].task.id).unwrap().unwrap();
    assert!(child.tree.is_some());
    assert!(child_runs[0].context.work_unit.is_none());
    assert!(d.accepts_worker_decisions(&child).unwrap());
    assert_taught(child_runs[0], "tree child task run");
    assert_no_decisions(&store, &[root_id, child.id]);
    assert_replay_is_clean(&store);
}
