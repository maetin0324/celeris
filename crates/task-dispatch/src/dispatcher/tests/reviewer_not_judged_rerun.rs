//! ADR 2026-12-15-reviewer-not-judged-no-worker-rerun: reviewer が判定できずに（`reviewer infra failure ×N`）終わった review の後に
//! worker run を起こさない。attempts が残る task も `ReviewNotJudged` で failed（attempts + 1、推奨 `rereview`、rereview で 1 戻す。
//! D1・D2）、木の子は新しい子を作らず同じ子を rereview し、rereview の後も判定できなければ unit `blocked(infra)`（D4）。
//!
//! 守る不変条件: 判定されていない成果物のために worker run（reviewer でない `WorkerStarted`）を増やさない。木の子の unit は判定されて
//! いない子を worker から作り直さない（`child_infra_retry` が出ない）。上限に当たった形は failed・推奨なし（task）、`blocked(infra)`・
//! 障害通知 1 件（木の子）。既存の試験（`reviewer_not_judged.rs` は `max_retries = 0`、`tree_replan.rs` の
//! `child_infra_failure_is_not_a_question` は harness の基盤の失敗）は attempts が残る task・reviewer が判定できなかった子を通らないので
//! 検出できない。偽の adapter は実時間の sleep を使わない（tick の間の待ちは `start_paused` の仮想の時計）。
use super::reviewer_resume_rejected::failed_inbox_item;
use super::tree::{assert_replay_is_clean, stage, tree_dispatcher, unit, unit_reasons, v3_plan};
use super::*;
use task_ops::derive::FailureClass;

/// planner run には計画を 1 回書く。`subject` の task の reviewer run（題 `Review: <subject>`）は初めの `fail_first` 回を reviewer の
/// infra failure（再試行できる harness の失敗）で終え、その後は全条件を合格にする。他の reviewer run は合格。worker run は作業ツリーに
/// `<key>.txt` を書いて done。`judged_fail` なら `subject` の reviewer run は判定の不合格（review.json）を書いて終わる。
struct NotJudgedAdapter {
    plan: StdMutex<Option<String>>,
    subject: String,
    fail_first: usize,
    judged_fail: bool,
    subject_reviews: AtomicUsize,
}

impl NotJudgedAdapter {
    fn new(subject: &str, fail_first: usize) -> Self {
        NotJudgedAdapter {
            plan: StdMutex::new(None),
            subject: subject.to_string(),
            fail_first,
            judged_fail: false,
            subject_reviews: AtomicUsize::new(0),
        }
    }

    fn with_plan(self, plan: String) -> Self {
        *self.plan.lock().unwrap() = Some(plan);
        self
    }

    fn judging_fail(mut self) -> Self {
        self.judged_fail = true;
        self
    }

    fn subject_reviews(&self) -> usize {
        self.subject_reviews.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl WorkerAdapter for NotJudgedAdapter {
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
        std::fs::create_dir_all(&req.artifacts_dir).unwrap();
        if req.context.execution_planner.is_some() {
            if let Some(json) = self.plan.lock().unwrap().take() {
                std::fs::write(req.artifacts_dir.join("execution-plan.json"), json).unwrap();
            }
            return Ok(done_outcome());
        }
        if req.task.kind == TaskKind::Review {
            let verdicts = if req.task.title == format!("Review: {}", self.subject) {
                let n = self.subject_reviews.fetch_add(1, Ordering::SeqCst);
                if self.judged_fail {
                    r#"[{"criterion":0,"pass":false,"reason":"テストが足りない"}]"#.to_string()
                } else if n < self.fail_first {
                    return Ok(RunOutcome {
                        terminal: Terminal::Error {
                            message: "claude result: error_during_execution".into(),
                            retryable: true,
                            usage: None,
                        },
                        exit_code: Some(1),
                    });
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            let verdicts = match verdicts.is_empty() {
                false => verdicts,
                true => {
                    let all: Vec<String> = (0..req.task.acceptance.len().max(4))
                        .map(|i| format!(r#"{{"criterion":{i},"pass":true,"reason":"ok"}}"#))
                        .collect();
                    format!("[{}]", all.join(","))
                }
            };
            std::fs::write(
                req.artifacts_dir.join("review.json"),
                format!(r#"{{"verdicts":{verdicts}}}"#),
            )
            .unwrap();
            return Ok(done_outcome());
        }
        let key = req
            .task
            .title
            .strip_prefix("Child ")
            .unwrap_or("atomic")
            .to_string();
        let cwd = req
            .work_dir
            .clone()
            .unwrap_or_else(|| req.workspace.clone());
        std::fs::write(cwd.join(format!("{key}.txt")), &key).ok();
        Ok(done_outcome())
    }
}

/// worker run（reviewer でない run）の数。
pub(super) fn worker_runs(store: &SqliteStore, task: TaskId) -> usize {
    store
        .events_for(task)
        .unwrap()
        .iter()
        .filter(|(_, e)| matches!(e, Event::WorkerStarted { role: None, .. }))
        .count()
}

pub(super) fn transition_triggers(
    store: &SqliteStore,
    task: TaskId,
) -> Vec<(Status, Status, String)> {
    store
        .events_for(task)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::Transitioned { from, to, reason } => Some((from, to, reason)),
            _ => None,
        })
        .collect()
}

/// 木の試験の root（compound、`max_retries = 0`。子は親の `max_retries` を継ぐので、子は reviewer の 1 回の不合格で failed になる）。
pub(super) fn tree_root(dir: &std::path::Path, max_retries: u32) -> Task {
    let mut root = compound_task(dir);
    root.budget.max_retries = max_retries;
    root
}

/// reviewer の条件を受け入れに持つ kind task の unit（子 task `Child <key>`、gate atomic）。
pub(super) fn reviewed_task_unit(key: &str, stage: &str) -> serde_json::Value {
    let mut u = super::tree::task_unit(key, stage, &[], "true");
    u["acceptance"] = serde_json::json!([serde_json::to_value(task_core::Criterion {
        text: format!("{key} の成果物を reviewer が確かめる"),
        check: Check::Reviewer,
    })
    .unwrap()]);
    u
}

/// 決定を待って止めた仕事がある木は `ready` の task を残すので `idle` にならない。run・判定が 50 tick 続けて無ければ落ち着いたと
/// みなす（`tree_replan.rs` と同じ。tick の間の待ちは `start_paused` の仮想の時計）。
pub(super) async fn run_until_quiet(
    d: &mut Dispatcher,
    store: &Arc<SqliteStore>,
    max_ticks: usize,
) {
    let mut quiet = 0;
    for _ in 0..max_ticks {
        let r = d.tick().unwrap();
        if r.idle {
            return;
        }
        let busy = r.reclaimed + r.dispatched + r.finished + r.reviewed + r.in_flight > 0
            || !store.list(Some(Status::Running)).unwrap().is_empty()
            || !store.list(Some(Status::Reviewing)).unwrap().is_empty();
        match busy {
            true => quiet = 0,
            false => quiet += 1,
        }
        if quiet >= 50 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the dispatcher never settled");
}

pub(super) fn children_titled(store: &SqliteStore, root: TaskId, key: &str) -> Vec<Task> {
    let mut out: Vec<Task> = store
        .children(root)
        .unwrap()
        .into_iter()
        .filter(|c| c.title == format!("Child {key}"))
        .collect();
    out.sort_by_key(|c| c.created_at);
    out
}

pub(super) fn tree_infra_notes(store: &SqliteStore) -> Vec<task_core::Notification> {
    store
        .notification_recent(50)
        .unwrap()
        .into_iter()
        .filter(|n| n.key.starts_with("tree-infra:"))
        .collect()
}

/// (a) D1・D2: attempts が残る task（`max_retries = 2`）で reviewer infra failure ×3（`max_reviewer_retries = 2`）になると、worker run
/// を増やさずに failed（attempts 1）・infra・推奨 `rereview`。rereview で attempts は 0 に戻り、合格なら done（worker run は 1 のまま）。
#[tokio::test(start_paused = true)]
async fn reviewer_not_judged_rerun_task_with_attempts_left_fails_without_a_worker_run() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(dir.path(), Check::Reviewer, 2);
    store.insert(&task).unwrap();
    let adapter = Arc::new(NotJudgedAdapter::new("t", 3));
    let mut d = dispatcher(store.clone(), adapter.clone(), 2);
    d.config.max_reviewer_retries = 2;
    assert!(run_until_idle(&mut d, 500).await.idle);

    let t = store.get(task.id).unwrap().unwrap();
    assert_eq!(
        worker_runs(&store, task.id),
        1,
        "判定されていない成果物のために worker run を起こさない"
    );
    assert_eq!(adapter.subject_reviews(), 3);
    assert_eq!(
        (t.status, t.attempts),
        (Status::Failed, 1),
        "attempts が残っていても failed（attempts + 1）"
    );
    let transitions = transition_triggers(&store, task.id);
    assert_eq!(
        transitions.last(),
        Some(&(Status::Reviewing, Status::Failed, "review_fail".to_string())),
        "{transitions:?}"
    );
    let events = store.events_for(task.id).unwrap();
    assert_eq!(
        task_ops::derive::classify_task_failure(&events).0,
        FailureClass::Infra
    );
    let item = failed_inbox_item(&store, task.id);
    assert_eq!(item.title, "失敗: t（infra）");
    assert_eq!(item.recommended.as_deref(), Some("rereview"));

    task_ops::comment::rereview(store.as_ref(), task.id, Some(Status::Failed)).unwrap();
    assert_eq!(
        store.get(task.id).unwrap().unwrap().attempts,
        0,
        "failed からの rereview は attempts を 1 戻す"
    );
    assert!(run_until_idle(&mut d, 500).await.idle);
    let t = store.get(task.id).unwrap().unwrap();
    assert_eq!((t.status, t.attempts), (Status::Done, 0));
    assert_eq!(worker_runs(&store, task.id), 1);
    assert_eq!(adapter.subject_reviews(), 4);
    assert_replay_is_clean(&store);
}

/// (c) D1・D3: rereview の後も判定できなければ、attempts が残っていても failed のまま（worker run は 1、推奨なし、本文の頭が 2 回続いた
/// ことを言う）。dispatcher はその後 task を動かさない。
#[tokio::test(start_paused = true)]
async fn reviewer_not_judged_rerun_task_stops_after_the_rereview_also_fails() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(dir.path(), Check::Reviewer, 2);
    store.insert(&task).unwrap();
    let adapter = Arc::new(NotJudgedAdapter::new("t", usize::MAX));
    let mut d = dispatcher(store.clone(), adapter.clone(), 2);
    d.config.max_reviewer_retries = 2;
    assert!(run_until_idle(&mut d, 500).await.idle);
    task_ops::comment::rereview(store.as_ref(), task.id, Some(Status::Failed)).unwrap();
    assert!(run_until_idle(&mut d, 500).await.idle);
    for _ in 0..10 {
        d.tick().unwrap();
    }

    let t = store.get(task.id).unwrap().unwrap();
    assert_eq!((t.status, t.attempts), (Status::Failed, 1));
    assert_eq!(worker_runs(&store, task.id), 1);
    assert_eq!(adapter.subject_reviews(), 6);
    let events = store.events_for(task.id).unwrap();
    assert_eq!(task_ops::derive::reviewer_not_judged_reviews(&events), 2);
    assert_eq!(
        task_ops::derive::classify_task_failure(&events).0,
        FailureClass::Infra
    );
    let item = failed_inbox_item(&store, task.id);
    assert_eq!(item.recommended, None);
    let keys: Vec<&str> = item.options.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["rereview", "retry", "reopen", "cancel"]);
    let detail = item.detail.expect("本文");
    assert!(
        detail.starts_with("rereview の後も reviewer が判定できなかった（2 回続いた）。"),
        "{detail}"
    );
    assert_replay_is_clean(&store);
}

/// 対照（D5）: reviewer が判定した不合格は、attempts が残れば今までどおり ready に戻って worker run をやり直す。
#[tokio::test(start_paused = true)]
async fn reviewer_not_judged_rerun_judged_rejection_still_reruns_the_worker() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(dir.path(), Check::Reviewer, 1);
    store.insert(&task).unwrap();
    let adapter = Arc::new(NotJudgedAdapter::new("t", 0).judging_fail());
    let mut d = dispatcher(store.clone(), adapter.clone(), 2);
    assert!(run_until_idle(&mut d, 500).await.idle);

    let t = store.get(task.id).unwrap().unwrap();
    assert_eq!((t.status, t.attempts), (Status::Failed, 2));
    assert_eq!(worker_runs(&store, task.id), 2);
    let reasons: Vec<String> = transition_triggers(&store, task.id)
        .into_iter()
        .filter(|(from, _, _)| *from == Status::Reviewing)
        .map(|(_, to, reason)| format!("{to:?}:{reason}"))
        .collect();
    assert_eq!(reasons, ["Ready:review_fail", "Failed:review_fail"]);
    let events = store.events_for(task.id).unwrap();
    assert_eq!(
        task_ops::derive::classify_task_failure(&events).0,
        FailureClass::Work
    );
}

/// (b) D4: 木の子が reviewer に判定されずに failed になると、新しい子を作らず同じ子を rereview する（worker run は 1、unit は running の
/// まま、`child_infra_retry` は出ない）。rereview で合格すれば unit は done。
#[tokio::test(start_paused = true)]
async fn reviewer_not_judged_rerun_tree_child_is_rereviewed_not_recreated() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = tree_root(dir.path(), 0);
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let plan = v3_plan(
        vec![stage("s1", false)],
        vec![reviewed_task_unit("c", "s1")],
    );
    let adapter = Arc::new(NotJudgedAdapter::new("Child c", 3).with_plan(plan));
    let mut d = tree_dispatcher(&store, adapter.clone());
    d.config.max_reviewer_retries = 2;
    run_until_quiet(&mut d, &store, 1500).await;

    let children = children_titled(&store, root_id, "c");
    assert_eq!(
        children.len(),
        1,
        "判定されていない子を worker から作り直さない: {children:?}"
    );
    let child = &children[0];
    assert_eq!(worker_runs(&store, child.id), 1);
    assert_eq!(adapter.subject_reviews(), 4);
    let reasons: Vec<String> = transition_triggers(&store, child.id)
        .into_iter()
        .map(|(_, to, reason)| format!("{to:?}:{reason}"))
        .collect();
    assert!(
        reasons.ends_with(&[
            "Failed:review_fail".to_string(),
            "Reviewing:rereview".to_string(),
            "Done:review_pass".to_string(),
        ]),
        "{reasons:?}"
    );
    assert_eq!(child.status, Status::Done);
    let events = store.events_for(root_id).unwrap();
    assert_eq!(
        unit_reasons(&events, "c"),
        vec!["child_created", "child_done"],
        "{events:?}"
    );
    assert!(tree_infra_notes(&store).is_empty());
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "c").status, task_core::WorkUnitStatus::Done);
    assert_eq!(unit(&units, "c").child_task_id, Some(child.id.to_string()));
    assert_replay_is_clean(&store);
}

/// (c) D4: 木の子の rereview の後も判定できなければ、作り直さずに unit `blocked(infra)`・障害通知 1 件（本文は判定されなかったことを
/// 言う）。子は 1 つ、worker run は 1、unit の理由は `child_created`・`child_infra_failed` だけ。
#[tokio::test(start_paused = true)]
async fn reviewer_not_judged_rerun_tree_child_blocks_after_the_rereview_also_fails() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = tree_root(dir.path(), 0);
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let plan = v3_plan(
        vec![stage("s1", false)],
        vec![reviewed_task_unit("c", "s1")],
    );
    let adapter = Arc::new(NotJudgedAdapter::new("Child c", usize::MAX).with_plan(plan));
    let mut d = tree_dispatcher(&store, adapter.clone());
    d.config.max_reviewer_retries = 2;
    run_until_quiet(&mut d, &store, 1500).await;
    for _ in 0..10 {
        d.tick().unwrap();
    }

    let children = children_titled(&store, root_id, "c");
    assert_eq!(children.len(), 1, "{children:?}");
    let child = &children[0];
    assert_eq!(child.status, Status::Failed);
    assert_eq!(worker_runs(&store, child.id), 1);
    assert_eq!(adapter.subject_reviews(), 6);
    let child_events = store.events_for(child.id).unwrap();
    assert_eq!(
        task_ops::derive::reviewer_not_judged_reviews(&child_events),
        2
    );
    let units = store.work_units_for(root_id).unwrap();
    let c = unit(&units, "c");
    assert_eq!(c.status, task_core::WorkUnitStatus::Blocked);
    assert_eq!(
        c.blocked_reason,
        Some(task_core::WorkUnitBlockedReason::Infra)
    );
    assert_eq!(c.child_task_id, Some(child.id.to_string()));
    let events = store.events_for(root_id).unwrap();
    assert_eq!(
        unit_reasons(&events, "c"),
        vec!["child_created", "child_infra_failed"],
        "{events:?}"
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Ready);
    let notes = tree_infra_notes(&store);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].kind, NotificationKind::TaskFailed);
    assert!(
        notes[0]
            .body
            .contains("reviewer に判定されずに終わりました"),
        "{}",
        notes[0].body
    );
    assert!(notes[0].body.contains("Child c"), "{}", notes[0].body);
    assert!(
        store.decisions_list(Some(root_id)).unwrap().is_empty(),
        "人への質問・決定の要求にしない"
    );
    assert_replay_is_clean(&store);
}
