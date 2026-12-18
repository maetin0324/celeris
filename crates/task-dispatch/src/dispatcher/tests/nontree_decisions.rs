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

use task_core::cluster_job::{ClusterJobState, ClusterJobWaitLimits, ClusterJobWaitState};
use task_core::decision::{BUNDLE_KEY, BUNDLE_OPTION_RECOMMENDED, DecisionRecord, REJECTED_KEY};
use task_ops::decision::ANSWERED_QUESTION_PREFIX;

use super::cluster_job_wait::{WaitDecisionAdapter, answer_vault, cluster, notice, tick_until};
use super::tree::{assert_replay_is_clean, tree_dispatcher, tree_limits};
use super::*;
use crate::dispatcher::ClusterJobNoticeOutcome as Notice;

/// worker の run は順に `per_run` の値を `result.json` の `decisions` に書き、尽きたら `decisions` の無い完了を書く。
/// run の文脈を記録する。
struct NontreeDecisionAdapter {
    per_run: StdMutex<std::collections::VecDeque<serde_json::Value>>,
    seen: StdMutex<Vec<task_worker::RunContext>>,
}

impl NontreeDecisionAdapter {
    /// 最初の run だけ `decisions` を書く。
    fn new(decisions: serde_json::Value) -> Self {
        Self::per_run(vec![decisions])
    }

    fn per_run(decisions: Vec<serde_json::Value>) -> Self {
        NontreeDecisionAdapter {
            per_run: StdMutex::new(decisions.into()),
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
        if let Some(decisions) = self.per_run.lock().unwrap().pop_front() {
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

// ---- 非木の task で既存の制限・拒否の配送・key の重複・クラスタ job の待ち・承認の照合を確かめる（WU guards） ----
//
// 以下の試験はどれも、既存の試験（`tree_decisions.rs`・`cluster_job_wait.rs` の決定の試験）が木の節点（木の子・v3 の
// 計画を持つ root）の run しか使わないため、非木の task（root が task 自身、WU の無い atomic の run）で同じ規則が効く
// ことを検出できない、という理由で足した。

/// 非木の atomic な task（親なし・`TaskKind::Execute`・対話でない・計画なし。check は `true`）を作る。
fn nontree_task(dir: &std::path::Path, store: &Arc<SqliteStore>) -> TaskId {
    let mut task = new_task(
        dir,
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        1,
    );
    task.title = "goal-loop strategy document".into();
    let id = task.id;
    store.create_task(&task, vec![]).unwrap();
    id
}

/// 前提: 木の節点でない（tree も計画も無い）Execute の対話でない task。
fn assert_nontree(store: &Arc<SqliteStore>, id: TaskId) {
    let task = store.get(id).unwrap().unwrap();
    assert!(task.tree.is_none());
    assert_eq!(task.kind, TaskKind::Execute);
    assert!(!task_core::is_conversation(&task));
    assert!(store.execution_plan_active(id).unwrap().is_none());
}

/// `needed_before: [self]` の決定 1 件。
fn self_decision(key: &str) -> serde_json::Value {
    serde_json::json!({
        "key": key,
        "question": format!("question {key}"),
        "options": [
            {"key": "go", "label": "このまま進める"},
            {"key": "stop", "label": "止めて直す"}
        ],
        "recommended": "go",
        "cost_of_reversal": "low",
        "needed_before": ["self"],
    })
}

/// すべての決定の行（task・key・状態）。
fn decision_rows(store: &Arc<SqliteStore>) -> Vec<(TaskId, String, task_core::DecisionStatus)> {
    store
        .decisions_list(None)
        .unwrap()
        .iter()
        .map(|r| (r.task_id, r.key.clone(), r.status))
        .collect()
}

/// 非木の task `id` の決定が `key` の 1 行だけで（root は task 自身なので `decisions_list(None)` も同じ）、open・
/// `needed_before: [self]`・origin worker・task の最初の run が出したもので、受信箱の未回答の決定もその 1 件だけ。
fn assert_open_self_decision(
    store: &Arc<SqliteStore>,
    id: TaskId,
    key: &str,
) -> task_core::DecisionRow {
    let rows = store.decisions_list(None).unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| (r.task_id, r.key.as_str()))
            .collect::<Vec<_>>(),
        vec![(id, key)]
    );
    let row = rows[0].clone();
    assert_eq!(row.status, task_core::DecisionStatus::Open);
    assert_eq!(row.needed_before, vec!["self".to_string()]);
    assert_eq!(
        row.request.raised_by.origin,
        task_core::DecisionOrigin::Worker
    );
    let first_run = store.runs_for_task(id).unwrap()[0].run_id.clone();
    assert_eq!(row.request.raised_by.run_id, Some(first_run));
    let inbox = task_ops::decision::open_rows(store.as_ref()).unwrap();
    assert_eq!(
        inbox.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec![row.id.as_str()]
    );
    row
}

/// 決定を待つ非木の task `id` は `ready`（wait の中なら `blocked`）のまま残る。`n` 回の tick のどれも run を起こさず、
/// task の run の数も増えない（出来事待ち。止めが外れていれば最初の tick が run を起こす）。
async fn assert_held_for_ticks(d: &mut Dispatcher, store: &Arc<SqliteStore>, id: TaskId, n: usize) {
    let runs = store.runs_for_task(id).unwrap().len();
    for _ in 0..n {
        let report = d.tick().unwrap();
        assert_eq!((report.dispatched, report.in_flight), (0, 0), "{report:?}");
        tokio::task::yield_now().await;
    }
    assert_eq!(store.runs_for_task(id).unwrap().len(), runs, "no new run");
}

fn answer_as(store: &Arc<SqliteStore>, id: &str, option: &str, by: &str) {
    task_ops::decision::answer(
        store.as_ref(),
        id,
        Some(option),
        None,
        by,
        OffsetDateTime::now_utc(),
    )
    .unwrap_or_else(|e| panic!("answer {id}: {e}"));
}

/// 答えの後の run の前置きの `answers` に、決定 `key` の答え（問い `人の決定（ADR-0079 D7）: <key> <問い>`）がある。
fn has_answer(context: &task_worker::RunContext, key: &str) -> bool {
    let head = format!("{ANSWERED_QUESTION_PREFIX}{key} ");
    context
        .answers
        .iter()
        .any(|a| a.question.starts_with(&head))
}

/// (a) ADR-0079 D3（`task_core::decision::prepare_worker_decisions` の `taken`）: 非木の task の次の run が、記録済みの
/// 決定と同じ key（`strategy-approve-v1`）・同じ問いの要求をもう一度書いても、決定の行は増えず、受け付けなかった要求の
/// まとめ（`rejected`）も出ず、task は止まらずに終わる（同じ要求の読み直しとして扱う既存の挙動。理由は進行の 1 行に残る）。
///
/// 守る不変条件: 非木の task でも同じ key・同じ問いの再提出で決定の行が重複せず、人への問いも増えない。`taken` は
/// `decisions_list(root_id_of(task))` のうちその task が出した行から組み、非木の task では root が task 自身になる。
/// 既存の試験で検出できない理由: key の重複の扱いを通る dispatcher の試験（`tree_decisions.rs`）は木の節点の run だけを
/// 使い、root が task 自身になる非木の task の経路を通らない。
#[tokio::test]
async fn nontree_resubmitted_same_key_and_question_adds_no_row() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let id = nontree_task(dir.path(), &store);
    let adapter = Arc::new(NontreeDecisionAdapter::per_run(vec![
        strategy_approve(),
        strategy_approve(),
    ]));
    let mut d = tree_dispatcher(&store, adapter.clone());
    run_until_quiet(&mut d, &store).await;
    assert_nontree(&store, id);
    let row = assert_open_self_decision(&store, id, "strategy-approve-v1");
    let first_run = row.request.raised_by.run_id.clone().unwrap();
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Ready);
    assert_held_for_ticks(&mut d, &store, id, 10).await;

    // 答える → 2 本目の run も同じ key・同じ問いの要求を書く。行は答えた 1 件のまま、拒否のまとめも未回答の決定も無い。
    answer_as(&store, &row.id, "approve", "human:test");
    run_until_task_terminal(&mut d, &store, id).await;
    assert_eq!(adapter.contexts().len(), 2);
    assert!(
        adapter.per_run.lock().unwrap().is_empty(),
        "the second run wrote the same request"
    );
    assert_eq!(
        decision_rows(&store),
        vec![(
            id,
            "strategy-approve-v1".to_string(),
            task_core::DecisionStatus::Answered
        )]
    );
    assert_eq!(task_ops::decision::open_count(store.as_ref()).unwrap(), 0);
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Done);
    assert_eq!(store.runs_for_task(id).unwrap().len(), 2);
    assert!(
        store.events_for(id).unwrap().iter().any(|(_, e)| matches!(
            e,
            Event::WorkerProgress { run_id, msg, .. }
                if *run_id != first_run
                    && msg.contains("decision strategy-approve-v1: the key is already used on this node")
        )),
        "the re-read is noted on the second run"
    );
    assert_replay_is_clean(&store);
}

/// (b) ADR-0079 D3（`max_open_decisions`）: 非木の task の run が `max_open_decisions_per_plan`（試験の設定は既定の値）を
/// 2 件超える数の `self` の決定を書くと、既存どおり上限の 1 件前までを個別に記録し、残りの 3 件を 1 件（key `bundle`）に
/// 束ねる。行の数は上限と同じで、束ねの行に束ねた key が並び、task は全部に答えるまで走らない。
///
/// 守る不変条件: 非木の task でも未回答の決定の上限が効き、受信箱に上限を超える件が出ない（上限の残りは節点〈task 自身〉
/// と木〈root = task 自身〉の未回答の数から決まる）。束ねた決定も `self` の止めに数える。既存の試験で検出できない理由:
/// 束ねは `task_core::decision` の単体試験でしか確かめておらず、dispatcher の決定の試験は木の節点の run しか使わない。
#[tokio::test]
async fn nontree_decisions_over_the_open_limit_are_bundled() {
    let limits = tree_limits().tree;
    let max = limits.max_open_decisions_per_plan;
    assert!(
        (2..=limits.max_open_decisions_per_tree).contains(&max),
        "per plan {max}, per tree {}",
        limits.max_open_decisions_per_tree
    );
    let keys: Vec<String> = (1..=max + 2).map(|i| format!("pick-{i}")).collect();
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let id = nontree_task(dir.path(), &store);
    let adapter = Arc::new(NontreeDecisionAdapter::new(serde_json::Value::Array(
        keys.iter().map(|k| self_decision(k)).collect(),
    )));
    let mut d = tree_dispatcher(&store, adapter.clone());
    assert_eq!(d.config.execution.limits.tree, limits);
    run_until_quiet(&mut d, &store).await;
    assert_nontree(&store, id);

    // 上限の 1 件前（pick-1 … pick-<max-1>）を個別に、残り 3 件を束ねの 1 件に。すべて open・self・origin worker。
    let rows = store.decisions_list(Some(id)).unwrap();
    let mut recorded: Vec<String> = rows.iter().map(|r| r.key.clone()).collect();
    recorded.sort();
    let mut expected: Vec<String> = keys[..max - 1].to_vec();
    expected.push(BUNDLE_KEY.to_string());
    expected.sort();
    assert_eq!(recorded, expected);
    assert_eq!(rows.len(), max);
    for row in &rows {
        assert_eq!(row.task_id, id);
        assert_eq!(row.status, task_core::DecisionStatus::Open);
        assert_eq!(row.needed_before, vec!["self".to_string()], "{}", row.key);
        assert_eq!(
            row.request.raised_by.origin,
            task_core::DecisionOrigin::Worker
        );
    }
    let bundled = keys[max - 1..].join(", ");
    let bundle = rows.iter().find(|r| r.key == BUNDLE_KEY).unwrap();
    assert_eq!(
        bundle.request.cost_note.as_deref(),
        Some(format!("束ねた決定: {bundled}").as_str())
    );
    assert!(store.events_for(id).unwrap().iter().any(|(_, e)| matches!(
        e,
        Event::WorkerProgress { msg, .. }
            if msg.contains(&format!("（残り {max} 件）を超えたので、worker の決定 {bundled} を 1 件にまとめました"))
    )));
    assert_eq!(
        task_ops::decision::open_rows(store.as_ref()).unwrap().len(),
        max
    );
    assert_eq!(store.runs_for_task(id).unwrap().len(), 1);
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Ready);

    // 束ね以外に答えても、束ねが未回答の間は走らない。束ねに答えると次の run が起き、task が終わる。
    for row in rows.iter().filter(|r| r.key != BUNDLE_KEY) {
        answer_as(&store, &row.id, "go", "human:test");
    }
    assert_held_for_ticks(&mut d, &store, id, 10).await;
    assert_eq!(store.runs_for_task(id).unwrap().len(), 1);
    answer_as(&store, &bundle.id, BUNDLE_OPTION_RECOMMENDED, "human:test");
    run_until_task_terminal(&mut d, &store, id).await;
    assert_eq!(store.runs_for_task(id).unwrap().len(), 2);
    let contexts = adapter.contexts();
    assert_eq!(contexts.len(), 2);
    for key in &expected {
        assert!(
            has_answer(&contexts[1], key),
            "{key} in {:?}",
            contexts[1].answers
        );
    }
    assert_replay_is_clean(&store);
}

/// (c) ADR 2026-11-18-rejected-worker-decisions-reach-human D1・2026-11-21-worker-decisions-fail-closed D2: 非木の task の
/// run が受け付けられない `decisions` を書くと、受け付けなかった要求 1 件の決定（key `rejected`・`needed_before: [self]`・
/// origin worker・問いに `reason`）として記録して受信箱に出し、task は答えるまで走らない。答えると次の run の前置きの
/// `answers` に入り、task が終わる。
///
/// 守る不変条件: 非木の task でも書式の誤りの要求は黙って捨てず、人に届けて task を止める（fail-closed）。既存の試験で
/// 検出できない理由: 拒否のまとめを確かめる試験（`rejected_worker_decision_reaches_the_inbox_and_holds_the_leaf`・
/// `decision_fail_closed_non_array_decisions_hold_*`）は木の leaf と木の子の atomic の節点しか使わない。
async fn nontree_malformed_decisions_hold_the_task(decisions: serde_json::Value, reason: &str) {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let id = nontree_task(dir.path(), &store);
    let adapter = Arc::new(NontreeDecisionAdapter::new(decisions));
    let mut d = tree_dispatcher(&store, adapter.clone());
    run_until_quiet(&mut d, &store).await;
    assert_nontree(&store, id);

    let row = assert_open_self_decision(&store, id, REJECTED_KEY);
    assert_eq!(store.runs_for_task(id).unwrap().len(), 1);
    assert!(
        row.request.question.contains(reason),
        "{reason:?} in {}",
        row.request.question
    );
    assert!(store.events_for(id).unwrap().iter().any(|(_, e)| matches!(
        e,
        Event::WorkerProgress { msg, .. }
            if msg.contains("worker の決定の要求を記録できませんでした") && msg.contains(reason)
    )));
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Ready);
    assert_held_for_ticks(&mut d, &store, id, 10).await;

    answer_as(&store, &row.id, BUNDLE_OPTION_RECOMMENDED, "human:test");
    run_until_task_terminal(&mut d, &store, id).await;
    assert_eq!(store.runs_for_task(id).unwrap().len(), 2);
    let contexts = adapter.contexts();
    assert!(
        has_answer(&contexts[1], REJECTED_KEY),
        "{:?}",
        contexts[1].answers
    );
    assert_replay_is_clean(&store);
}

/// (c-1) `decisions` が配列でなく決定 1 件の形の object（1 件の配列に読み替えない）。守る不変条件と既存の試験で検出
/// できない理由は [`nontree_malformed_decisions_hold_the_task`]（木の leaf・木の子でしか確かめていない）。
#[tokio::test]
async fn nontree_non_array_decisions_hold_the_task() {
    nontree_malformed_decisions_hold_the_task(
        self_decision("strategy-approve-v1"),
        "decisions must be an array of decision objects (got object)",
    )
    .await;
}

/// (c-2) atomic の run の `needed_before` が unit の key（計画の無い run には unit が無い）。守る不変条件と既存の試験で
/// 検出できない理由は [`nontree_malformed_decisions_hold_the_task`]（木の leaf の integrate の名指ししか確かめていない）。
#[tokio::test]
async fn nontree_unit_needed_before_holds_the_task() {
    let mut spec = self_decision("pick");
    spec["needed_before"] = serde_json::json!(["fix"]);
    nontree_malformed_decisions_hold_the_task(
        serde_json::json!([spec]),
        r#"needed_before names an unknown unit "fix""#,
    )
    .await;
}

/// (c-3) atomic の run の `needed_before` が段階（計画の無い run には段階が無い）。守る不変条件と既存の試験で検出
/// できない理由は [`nontree_malformed_decisions_hold_the_task`]（段階の名指しの拒否は dispatcher の試験に無い）。
#[tokio::test]
async fn nontree_stage_needed_before_holds_the_task() {
    let mut spec = self_decision("pick");
    spec["needed_before"] = serde_json::json!(["stage:close"]);
    nontree_malformed_decisions_hold_the_task(
        serde_json::json!([spec]),
        r#"needed_before names an unknown stage "close""#,
    )
    .await;
}

/// (d) ADR 2026-11-21-cluster-job-wait-worker-decisions D1・D5: 非木の atomic な task の run が `needed_before: [self]` の
/// 決定を書いてクラスタ job の wait（job 42634）で終わる。決定の行と受信箱の項目ができ、task は `blocked`（wait）。
/// `job_first` なら job の終了で task は `ready` に戻るが、`decision_self_hold` が答えまで run を起こさない。そうでなければ
/// 答えの後も job の終了まで `blocked` のまま。どちらでも次の run は job の wait の続き（前置きに job の結果）で、
/// 前置きの `answers` に答えが入り、task が終わる。
///
/// 守る不変条件: wait を開く非木の run の決定も記録され、job の終了と答えの両方が揃うまで次の run が起きない。既存の
/// 試験で検出できない理由: `cluster_job_wait.rs` の決定の試験は木の leaf と木の子の atomic の節点しか使わない。道具
/// （`WaitDecisionAdapter`・`notice` など）は `cluster_job_wait.rs` のものを使う。
async fn nontree_waits_for_job_and_answer(job_first: bool) {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let id = nontree_task(dir.path(), &store);
    // 計画の無い task なので planner の run は起きない（計画の文字列は使われない）。題名が `Child ` で始まらない run の
    // key は `atomic`。
    let adapter = Arc::new(WaitDecisionAdapter::new(String::new(), "atomic", "self"));
    let mut d = tree_dispatcher(&store, adapter.clone());
    d.cluster()
        .set_cluster_liveness_probe(Arc::new(|_: &[String], _: &str| true));
    d.config.clusters.insert(
        "sirius".into(),
        cluster(ClusterJobWaitLimits::new(30, 7200)),
    );
    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Blocked
            && !store.cluster_job_waits_for_task(id).unwrap().is_empty()
    })
    .await;
    assert_nontree(&store, id);
    let row = assert_open_self_decision(&store, id, "vault");
    let waits = store.cluster_job_waits_for_task(id).unwrap();
    assert_eq!(waits.len(), 1, "{waits:?}");
    assert_eq!(waits[0].state, ClusterJobWaitState::Waiting);
    let done = notice(
        &waits[0].wait_id,
        "42634",
        "n1",
        ClusterJobState::Finished,
        Some(0),
    );
    if job_first {
        assert_eq!(d.apply_cluster_job_notice(&done).unwrap(), Notice::Finished);
        assert_eq!(store.get(id).unwrap().unwrap().status, Status::Ready);
        assert_held_for_ticks(&mut d, &store, id, 30).await;
        assert_eq!(
            adapter.runs_of("atomic").len(),
            1,
            "the task does not run before the answer"
        );
        assert_eq!(store.get(id).unwrap().unwrap().status, Status::Ready);
        answer_vault(&store, &row.id);
    } else {
        answer_vault(&store, &row.id);
        assert_held_for_ticks(&mut d, &store, id, 30).await;
        assert_eq!(
            adapter.runs_of("atomic").len(),
            1,
            "the task waits for the job"
        );
        assert_eq!(store.get(id).unwrap().unwrap().status, Status::Blocked);
        assert_eq!(d.apply_cluster_job_notice(&done).unwrap(), Notice::Finished);
    }
    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Done
    })
    .await;
    let runs = adapter.runs_of("atomic");
    assert_eq!(
        runs.len(),
        2,
        "one run after both the job end and the answer"
    );
    let cont = runs[1]
        .continuation
        .clone()
        .expect("the run after the job end and the answer continues the wait");
    assert_eq!(
        cont.cluster_jobs.expect("cluster job results").state,
        "satisfied"
    );
    assert!(has_answer(&runs[1], "vault"), "{:?}", runs[1].answers);
    assert_replay_is_clean(&store);
}

/// (d-1) job が先に終わる。守る不変条件と既存の試験で検出できない理由は [`nontree_waits_for_job_and_answer`]
/// （wait の決定の試験は木の節点しか使わない）。
#[tokio::test]
async fn nontree_cluster_wait_decisions_job_end_first() {
    nontree_waits_for_job_and_answer(true).await;
}

/// (d-2) 答えが先。守る不変条件と既存の試験で検出できない理由は [`nontree_waits_for_job_and_answer`]
/// （wait の決定の試験は木の節点しか使わない）。
#[tokio::test]
async fn nontree_cluster_wait_decisions_answer_first() {
    nontree_waits_for_job_and_answer(false).await;
}

/// 戦略の文書 `strategy/goal-loop/v1.json`（sha256 `sha`）の承認の決定 `strategy-approve-v1`。問いは
/// `task_core::strategy::approval_question` の形（`approval_subject` が名前と sha256 を読める）。
fn strategy_approve_for(sha: &str) -> serde_json::Value {
    serde_json::json!([{
        "key": task_core::strategy::approval_decision_key(1),
        "question": task_core::strategy::approval_question("goal-loop", 1, sha),
        "options": [
            {"key": task_core::strategy::APPROVE_OPTION, "label": "承認して識別実験に進む"},
            {"key": task_core::strategy::REJECT_OPTION, "label": "却下して文書を直す"}
        ],
        "recommended": task_core::strategy::APPROVE_OPTION,
        "cost_of_reversal": "medium",
        "needed_before": ["self"],
    }])
}

/// 非木の task の run が `strategy-approve-v1` を書き、`by` が `approve` で答えた後、`decisions_list(None)` から task と
/// key で選んだ行の `DecisionRecord` を `envelope::human_approved` が承認と読むか。
async fn recorded_strategy_approval_is_human_approved(by: &str) -> bool {
    let sha = "c3".repeat(32);
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let id = nontree_task(dir.path(), &store);
    let adapter = Arc::new(NontreeDecisionAdapter::new(strategy_approve_for(&sha)));
    let mut d = tree_dispatcher(&store, adapter.clone());
    run_until_quiet(&mut d, &store).await;
    assert_nontree(&store, id);
    let key = task_core::strategy::approval_decision_key(1);
    let open = store.decisions_list(Some(id)).unwrap();
    let row = open.iter().find(|r| r.key == key).expect("approval row");
    // 未回答の間は承認にならない。
    assert!(!task_core::strategy::envelope::human_approved(
        Some(&DecisionRecord::from_row(row)),
        &format!("sha256:{sha}")
    ));
    answer_as(&store, &row.id, task_core::strategy::APPROVE_OPTION, by);

    let rows = store.decisions_list(None).unwrap();
    let row = rows
        .iter()
        .find(|r| r.task_id == id && r.key == key)
        .expect("approval row");
    assert_eq!(row.status, task_core::DecisionStatus::Answered);
    let record = DecisionRecord::from_row(row);
    assert_eq!(
        record.last_answer,
        Some((
            task_core::strategy::APPROVE_OPTION.to_string(),
            by.to_string()
        ))
    );
    let subject = task_core::strategy::approval_subject(&record.question).expect("subject");
    assert_eq!(
        (
            subject.strategy_id.as_str(),
            subject.version,
            subject.sha256.as_str()
        ),
        ("goal-loop", 1, sha.as_str())
    );
    task_core::strategy::envelope::human_approved(Some(&record), &format!("sha256:{sha}"))
}

/// (e) 承認の照合（`task_core::strategy::envelope::human_approved`。ADR 2026-11-21-strategy-evidence-contract D2.2・R10）:
/// 非木の task の worker が書いて記録された `strategy-approve-v1`（問いは `approval_question` の形）に `human:test` が
/// `approve` で答えると、`decisions_list(None)` から task と key で選んだ行の `DecisionRecord::from_row` が承認になり、
/// `cos:`・`operator:` の答えでは承認にならない（未回答の間も承認にならない）。子 2 の照合の変更は main に入っていない
/// （この WU の起点の main で `crates/task-core/src/strategy/envelope.rs` は変わっていない）ので、今の照合で確かめる。
///
/// 守る不変条件: 非木の task の決定の記録は、承認の照合が読む task・key・問い・最後の回答の主体を揃えて残す（戦略の承認
/// が人に届き、人の答えだけが承認になる）。既存の試験で検出できない理由: 照合の試験（`task_core::strategy` の単体試験）は
/// 手で組んだ `DecisionRecord` しか使わず、dispatcher が worker の `result.json` から記録した行を通さない。
/// `tree_decisions.rs` は承認の照合を見ない。
#[tokio::test]
async fn nontree_recorded_strategy_approval_matches_only_a_human_answer() {
    assert!(recorded_strategy_approval_is_human_approved("human:test").await);
    assert!(!recorded_strategy_approval_is_human_approved("cos:chief").await);
    assert!(!recorded_strategy_approval_is_human_approved("operator:test").await);
}
