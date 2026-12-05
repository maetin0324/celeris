//! ADR-0079 付記（2026-12-05）: 木の節点でない task（`task.tree` も有効な計画も無い、`TaskKind::Execute` の対話でない
//! task。CoS が親の子として直接起票した atomic な task など）の worker の run が `result.json` に書いた `decisions` を、
//! 木の節点の atomic の run と同じ規則（D7）で記録する。`needed_before: [self]` の決定は決定の表と受信箱に出て、
//! 答えが出るまで task は review・done に進まず次の run も起きない。人が答えると次の run が起き、答えはその前置きの
//! `answers`（`Event::Answered`、問いの接頭辞 `ANSWERED_QUESTION_PREFIX`）に入り、task が終わる。
//!
//! 守る不変条件: 決定を受け付ける run（`Dispatcher::accepts_worker_decisions`）が木の節点だけでなく、計画の無い
//! Execute の非対話の task も含むこと。既存の試験（`tree_decisions.rs`）は木の節点（木の子・v3 の計画を持つ root）
//! の run しか通さず、`tree_disabled_ignores_worker_decisions` は木が無効なときだけを見るので、木が有効なときに
//! 非木の task の決定が捨てられる不具合（2026-12-05、goal-loop 子 1 の `strategy-approve-v1`）を検出できない。
//! すべて偽のアダプタと一時ディレクトリだけで、外部ネットワークに出ない。

use super::tree::{assert_replay_is_clean, tree_dispatcher};
use super::*;

/// 最初の worker の run だけ `result.json` に `decisions` を書き、以後の run は `decisions` の無い完了を書く。
/// run の文脈を記録する。
struct NontreeDecisionAdapter {
    first: StdMutex<Option<serde_json::Value>>,
    seen: StdMutex<Vec<task_worker::RunContext>>,
}

impl NontreeDecisionAdapter {
    fn new(decisions: serde_json::Value) -> Self {
        NontreeDecisionAdapter {
            first: StdMutex::new(Some(decisions)),
            seen: StdMutex::new(Vec::new()),
        }
    }

    fn contexts(&self) -> Vec<task_worker::RunContext> {
        self.seen.lock().unwrap().clone()
    }
}

#[async_trait]
impl WorkerAdapter for NontreeDecisionAdapter {
    fn id(&self) -> &str {
        "instant"
    }
    async fn run(
        &self,
        req: RunRequest,
        _run_id: &str,
        _limits: RunLimits,
        _sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        self.seen.lock().unwrap().push(req.context.clone());
        std::fs::create_dir_all(&req.artifacts_dir).ok();
        let mut result = serde_json::json!({"summary": "ok", "evidence": []});
        if let Some(decisions) = self.first.lock().unwrap().take() {
            result["decisions"] = decisions;
        }
        std::fs::write(req.artifacts_dir.join("result.json"), result.to_string())
            .expect("write result.json");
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

/// 決定 `strategy-approve-v1`（戦略の文書の人の承認。`needed_before: [self]`）。
fn strategy_approve() -> serde_json::Value {
    serde_json::json!([{
        "key": "strategy-approve-v1",
        "question": "戦略の文書 v1 を承認するか",
        "options": [
            {"key": "approve", "label": "承認して識別実験に進む"},
            {"key": "revise", "label": "差し戻して文書を直す"}
        ],
        "recommended": "approve",
        "cost_of_reversal": "medium",
        "needed_before": ["self"],
    }])
}

/// 決定を待って `ready` のまま止まった task があると `idle` にならない。run・判定が 50 tick 続けて無ければ落ち着いた
/// とみなす（tree_decisions と同じ）。
async fn run_until_quiet(d: &mut Dispatcher, store: &Arc<SqliteStore>) {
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

/// 非木の atomic な task（`parent` があれば親の子として起票。親は `blocked` で走らない）の worker が
/// `strategy-approve-v1` を書いて run を終えたときの流れを確かめる。
async fn nontree_atomic_decision_flow(with_parent: bool) {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let check = || Check::Command {
        cmd: "true".into(),
        expect_exit: 0,
    };
    let mut task = new_task(dir.path(), check(), 1);
    task.title = "goal-loop strategy document".into();
    if with_parent {
        let mut parent = new_task(dir.path(), check(), 1);
        parent.title = "goal-loop parent".into();
        parent.status = Status::Blocked;
        store.create_task(&parent, vec![]).unwrap();
        task.parent_id = Some(parent.id);
    }
    let id = task.id;
    store.create_task(&task, vec![]).unwrap();
    let adapter = Arc::new(NontreeDecisionAdapter::new(strategy_approve()));
    let mut d = tree_dispatcher(&store, adapter.clone());
    assert!(d.config.execution.limits.tree.enabled);
    run_until_quiet(&mut d, &store).await;

    // 前提: 木の節点でない（tree も計画も無い）Execute の対話でない task で、gate は atomic（planner の run 無し）。
    let stored = store.get(id).unwrap().unwrap();
    assert!(stored.tree.is_none());
    assert_eq!(stored.kind, TaskKind::Execute);
    assert!(!task_core::is_conversation(&stored));
    assert!(store.execution_plan_active(id).unwrap().is_none());
    assert!(
        adapter
            .contexts()
            .iter()
            .all(|c| c.execution_planner.is_none()),
        "no planner run"
    );
    assert!(
        store.events_for(id).unwrap().iter().all(|(_, e)| match e {
            Event::ExecutionGated { decision } => decision.mode == task_core::ExecutionMode::Atomic,
            _ => true,
        }),
        "the gate is atomic"
    );

    // 決定の表に 1 行、受信箱に 1 件。task は review・done に進まず ready のまま、run は 1 本。
    let runs = store.runs_for_task(id).unwrap();
    let rows = store.decisions_list(Some(id)).unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| (r.task_id, r.key.as_str()))
            .collect::<Vec<_>>(),
        vec![(id, "strategy-approve-v1")],
        "decision rows (task status {:?}, runs {})",
        stored.status,
        runs.len()
    );
    let row = &rows[0];
    assert_eq!(row.status, task_core::DecisionStatus::Open);
    assert_eq!(row.needed_before, vec!["self".to_string()]);
    assert_eq!(
        row.request.raised_by.origin,
        task_core::DecisionOrigin::Worker
    );
    assert_eq!(runs.len(), 1);
    assert_eq!(
        row.request.raised_by.run_id.as_deref(),
        Some(runs[0].run_id.as_str())
    );
    let inbox = task_ops::decision::open_rows(store.as_ref()).unwrap();
    assert_eq!(
        inbox.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec![row.id.as_str()]
    );
    assert_eq!(stored.status, Status::Ready);
    assert!(
        adapter.contexts()[0].decision_requests,
        "the preamble taught the run how to write decisions"
    );
    for _ in 0..10 {
        d.tick().unwrap();
    }
    assert_eq!(
        store.runs_for_task(id).unwrap().len(),
        1,
        "no run before the answer"
    );
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Ready);

    // 人が答える → 次の run が起き、答えはその前置きの `answers` に入り、task が終わる。
    task_ops::decision::answer(
        store.as_ref(),
        &row.id,
        Some("approve"),
        None,
        "human:test",
        OffsetDateTime::now_utc(),
    )
    .unwrap();
    run_until_task_terminal(&mut d, &store, id).await;
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Done);
    assert_eq!(store.runs_for_task(id).unwrap().len(), 2);
    assert!(
        store.events_for(id).unwrap().iter().any(|(_, e)| matches!(
            e,
            Event::Answered { question, .. }
                if question.starts_with(task_ops::decision::ANSWERED_QUESTION_PREFIX)
                    && question.contains("strategy-approve-v1")
        )),
        "Answered with the D7 prefix"
    );
    let contexts = adapter.contexts();
    assert_eq!(contexts.len(), 2);
    assert!(
        contexts[1].answers.iter().any(|a| a
            .question
            .starts_with(task_ops::decision::ANSWERED_QUESTION_PREFIX)
            && a.question.contains("strategy-approve-v1")),
        "{:?}",
        contexts[1].answers
    );
    assert_replay_is_clean(&store);
}

#[tokio::test]
async fn nontree_atomic_decisions_recorded_without_parent() {
    nontree_atomic_decision_flow(false).await;
}

#[tokio::test]
async fn nontree_atomic_decisions_recorded_with_parent() {
    nontree_atomic_decision_flow(true).await;
}
