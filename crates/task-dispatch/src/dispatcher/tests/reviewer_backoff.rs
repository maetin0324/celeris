//! ADR 2026-12-16-reviewer-infra-backoff: reviewer run が自身の基盤の都合で落ちて延期した review は、延期の event の時刻と連続数から
//! 導いた待ち（`base × 2^(n-1)`、上限 `max`）が明けるまで始めない。
//!
//! 守る不変条件: 待ちが明けるまで reviewer run は増えない。待ちは events だけで決まり、dispatcher を入れ替えても早くも二重にも
//! 起きない。上限の数え方と不合格の文は変わらない。待つ間の task は `reviewing` のまま理由と次の時刻が読め、`task_unscheduled`・
//! `StallDetected` は出ない。既存の試験（`review.rs`・`reviewer_not_judged*.rs`）は待ちを 0 にした設定で延期の数と結果だけを見るので、
//! 次の run が早く起きることを検出できない。
//!
//! 時刻は注入した時計（`test_hooks.now`）を、store が延期の event に付けた `ts` から進める。tick の間の `sleep` は spawn した run の
//! 終わりを待つためだけで、待ちの長さとは関係が無い。
use super::reviewer_not_judged_rerun::{
    children_titled, reviewed_task_unit, transition_triggers, tree_root, worker_runs,
};
use super::tree::{stage, tree_dispatcher, v3_plan};
use super::*;
use task_ops::stagnation::StagnationPolicy;

const BASE: i64 = 60;

/// reviewer run は `outage` の間だけ基盤の失敗（再試行できる harness の失敗）で終え、それ以外は全条件を合格にする。planner run には計画を
/// 1 回書く。worker run は done。
struct OutageAdapter {
    outage: std::sync::atomic::AtomicBool,
    reviews: AtomicUsize,
    plan: StdMutex<Option<String>>,
}

impl OutageAdapter {
    fn new() -> Arc<Self> {
        Arc::new(OutageAdapter {
            outage: std::sync::atomic::AtomicBool::new(true),
            reviews: AtomicUsize::new(0),
            plan: StdMutex::new(None),
        })
    }

    fn reviews(&self) -> usize {
        self.reviews.load(Ordering::SeqCst)
    }

    fn recover(&self) {
        self.outage.store(false, Ordering::SeqCst);
    }
}

#[async_trait]
impl WorkerAdapter for OutageAdapter {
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
        if req.task.kind != TaskKind::Review {
            return Ok(done_outcome());
        }
        self.reviews.fetch_add(1, Ordering::SeqCst);
        if self.outage.load(Ordering::SeqCst) {
            return Ok(RunOutcome {
                terminal: Terminal::Error {
                    message: "claude result: error_during_execution".into(),
                    retryable: true,
                    usage: None,
                },
                exit_code: Some(1),
            });
        }
        std::fs::write(
            req.artifacts_dir.join("review.json"),
            r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"ok"}],"health":{"findings":[]}}"#,
        )
        .unwrap();
        Ok(done_outcome())
    }
}

type Clock = Arc<StdMutex<OffsetDateTime>>;

/// 待ちの設定（秒）。
fn backoff(d: &mut Dispatcher, base: i64, max: i64) {
    d.config.reviewer_backoff =
        crate::reviewer_backoff::ReviewerBackoff::from_secs(base as u64, max as u64);
}

/// 壁時計を注入した dispatcher（待ちは 60 秒から、上限 600 秒）。
fn clocked(store: &Arc<SqliteStore>, adapter: &Arc<OutageAdapter>, clock: &Clock) -> Dispatcher {
    let mut d = dispatcher(store.clone(), adapter.clone(), 2);
    d.test_hooks.now = Some(clock.clone());
    backoff(&mut d, BASE, 600);
    d
}

fn set(clock: &Clock, at: OffsetDateTime) {
    *clock.lock().unwrap() = at;
}

/// `task` の今の reviewing の、最後の延期（reviewer の基盤の失敗）の event の時刻。
fn last_deferral_at(store: &SqliteStore, task: TaskId) -> OffsetDateTime {
    let rows = store.event_rows_for(task, None, 100_000).unwrap();
    let row = (rows.iter().rev())
        .find(|r| {
            matches!(&r.event, Event::WorkerProgress { msg, .. }
                if msg.starts_with(task_ops::derive::REVIEWER_INFRA_FAILURE_PREFIX))
        })
        .expect("延期の event がある");
    OffsetDateTime::parse(&row.ts, &time::format_description::well_known::Rfc3339).unwrap()
}

/// 手元の run と review が終わり、`task` が reviewing か終端になるまで tick を回し、その後さらに 5 tick 回す（待ちが無ければここで
/// 次の reviewer run が起きる）。
async fn settle(d: &mut Dispatcher, store: &SqliteStore, task: TaskId) {
    let mut quiet = 0;
    for _ in 0..2000 {
        d.tick().unwrap();
        let status = store.get(task).unwrap().unwrap().status;
        let rested = status == Status::Reviewing || status.is_terminal();
        quiet = match rested && !d.holds_task_in_hand(task) {
            true => quiet + 1,
            false => 0,
        };
        if quiet > 5 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the review never settled");
}

fn wait_json(d: &Dispatcher, task: TaskId) -> Option<serde_json::Value> {
    (d.snapshot_task_waits().into_iter())
        .find(|w| w.task_id == task)
        .map(|w| serde_json::to_value(&w.wait).unwrap())
}

fn secs(n: i64) -> time::Duration {
    time::Duration::seconds(n)
}

/// D1・D2: 待ちは 60・120 秒と伸びて上限（200 秒）で止まり、待ちが明ける 1 秒前には起きず、明けた時刻に 1 本だけ起きる。上限の数え方
/// （延期 5 回の後の 6 本目で不合格）と不合格の文は、待ちの有無で変わらない。
#[tokio::test(start_paused = true)]
async fn reviewer_backoff_grows_to_the_cap_and_keeps_the_retry_limit() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(dir.path(), Check::Reviewer, 0);
    store.insert(&task).unwrap();
    let adapter = OutageAdapter::new();
    let clock: Clock = Arc::new(StdMutex::new(OffsetDateTime::now_utc()));
    let mut d = clocked(&store, &adapter, &clock);
    d.config.max_reviewer_retries = 5;
    backoff(&mut d, BASE, 200);

    settle(&mut d, &store, task.id).await;
    for (n, wait) in [60, 120, 200, 200, 200].into_iter().enumerate() {
        assert_eq!(adapter.reviews(), n + 1, "延期 {} 回目の直後", n + 1);
        let at = last_deferral_at(&store, task.id);
        set(&clock, at + secs(wait - 1));
        settle(&mut d, &store, task.id).await;
        assert_eq!(adapter.reviews(), n + 1, "待ち {wait} 秒の 1 秒前");
        assert_eq!(
            store.get(task.id).unwrap().unwrap().status,
            Status::Reviewing
        );
        set(&clock, at + secs(wait));
        settle(&mut d, &store, task.id).await;
        assert_eq!(
            adapter.reviews(),
            n + 2,
            "待ち {wait} 秒が明けたら 1 本だけ"
        );
    }

    let t = store.get(task.id).unwrap().unwrap();
    assert_eq!((t.status, t.attempts), (Status::Failed, 1));
    let events = store.events_for(task.id).unwrap();
    let last_transition = events
        .iter()
        .rposition(|(_, e)| matches!(e, Event::Transitioned { .. }))
        .unwrap();
    assert_eq!(
        consecutive_reviewer_infra_failures(&events[..last_transition]),
        5
    );
    let last_run = events
        .iter()
        .rev()
        .find_map(|(_, e)| match e {
            Event::WorkerStarted {
                run_id,
                role: Some(RunRole::Reviewer),
                ..
            } => Some(run_id.clone()),
            _ => None,
        })
        .unwrap();
    let reasons: Vec<String> = events
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::ReviewVerdict {
                pass: false,
                reason,
                ..
            } => Some(reason),
            _ => None,
        })
        .collect();
    assert_eq!(
        reasons,
        [format!(
            "reviewer infra failure ×5: reviewer({last_run}): reviewer run failed: claude result: error_during_execution"
        )]
    );
}

/// D2: 待ちの間に dispatcher を入れ替えても（メモリは空）、events から同じ終わりの時刻を出す。早く起きず、明けたら 1 本だけ起きる。2 回目の
/// 延期の待ち（120 秒）も入れ替えをまたいで続く。
#[tokio::test(start_paused = true)]
async fn reviewer_backoff_survives_a_daemon_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(dir.path(), Check::Reviewer, 0);
    store.insert(&task).unwrap();
    let adapter = OutageAdapter::new();
    let clock: Clock = Arc::new(StdMutex::new(OffsetDateTime::now_utc()));
    let mut first = clocked(&store, &adapter, &clock);
    settle(&mut first, &store, task.id).await;
    assert_eq!(adapter.reviews(), 1);
    drop(first);

    let mut second = clocked(&store, &adapter, &clock);
    let at = last_deferral_at(&store, task.id);
    set(&clock, at + secs(BASE - 1));
    settle(&mut second, &store, task.id).await;
    assert_eq!(adapter.reviews(), 1, "入れ替えの後も待ちが残る");
    set(&clock, at + secs(BASE));
    settle(&mut second, &store, task.id).await;
    assert_eq!(adapter.reviews(), 2, "待ちが明けたら 1 本だけ起きる");
    drop(second);

    adapter.recover();
    let mut third = clocked(&store, &adapter, &clock);
    let at = last_deferral_at(&store, task.id);
    set(&clock, at + secs(2 * BASE - 1));
    settle(&mut third, &store, task.id).await;
    assert_eq!(adapter.reviews(), 2, "回数（2 回目）も events から数える");
    set(&clock, at + secs(2 * BASE));
    settle(&mut third, &store, task.id).await;
    assert_eq!(adapter.reviews(), 3);
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    assert_eq!(worker_runs(&store, task.id), 1);
}

/// D2: live handoff の間、旧 daemon（draining）が review を持っている間も、延期を書いて review lock を放した後も、新 daemon は 2 本目を
/// 起こさない。新 daemon は旧 daemon の延期から待ちを数える。
#[tokio::test(start_paused = true)]
async fn reviewer_backoff_is_not_skipped_while_two_daemons_overlap() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(dir.path(), Check::Reviewer, 0);
    store.insert(&task).unwrap();
    let adapter = OutageAdapter::new();
    let clock: Clock = Arc::new(StdMutex::new(OffsetDateTime::now_utc()));
    let mut old = clocked(&store, &adapter, &clock);
    settle(&mut old, &store, task.id).await;
    let at = last_deferral_at(&store, task.id);
    set(&clock, at + secs(BASE));
    let mut new = clocked(&store, &adapter, &clock);

    // 待ちが明けた tick で旧 daemon が review を始め、run が進む前に draining になる。
    old.tick().unwrap();
    assert!(old.supervisor.is_reviewing(task.id));
    old.set_accepting_new_work(false);
    new.tick().unwrap();
    assert!(
        !new.supervisor.is_reviewing(task.id),
        "旧 daemon が持つ review を新 daemon は始めない"
    );
    settle(&mut old, &store, task.id).await;
    assert_eq!(adapter.reviews(), 2);
    settle(&mut new, &store, task.id).await;
    assert_eq!(
        adapter.reviews(),
        2,
        "旧 daemon が書いた 2 回目の延期から待ちを数える"
    );

    let at = last_deferral_at(&store, task.id);
    set(&clock, at + secs(2 * BASE));
    settle(&mut old, &store, task.id).await;
    assert_eq!(adapter.reviews(), 2, "draining の daemon は起こさない");
    settle(&mut new, &store, task.id).await;
    assert_eq!(adapter.reviews(), 3);
}

/// D4: 待ちの間の task は reviewing のまま、待ちの理由（`backoff`・`reviewer_infra`）と次に起こす時刻が task の `waits` に出る。
/// `task_unscheduled` と `StallDetected` は、閾値を越える時間がたっても子にも root にも出ない。待ちが明けて判定されれば待ちの理由は消える。
#[tokio::test(start_paused = true)]
async fn reviewer_backoff_is_visible_and_raises_no_stall() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = tree_root(dir.path(), 0);
    store.create_task(&root, vec![]).unwrap();
    let plan = v3_plan(
        vec![stage("s1", false)],
        vec![reviewed_task_unit("c", "s1")],
    );
    let adapter = OutageAdapter::new();
    *adapter.plan.lock().unwrap() = Some(plan);
    let clock: Clock = Arc::new(StdMutex::new(OffsetDateTime::now_utc()));
    let mut d = tree_dispatcher(&store, adapter.clone());
    d.test_hooks.now = Some(clock.clone());
    backoff(&mut d, BASE, 600);
    // 待ち（60 秒）より短い閾値で、停滞を毎 tick 判定する。
    d.set_stagnation(
        StagnationPolicy {
            task_unscheduled_secs: 10,
            ..Default::default()
        },
        0,
    );
    let mut child = None;
    for _ in 0..2000 {
        d.tick().unwrap();
        child = children_titled(&store, root.id, "c").pop();
        if adapter.reviews() > 0
            && let Some(c) = &child
            && !d.holds_task_in_hand(c.id)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let child = child.expect("子 task がある").id;
    let at = last_deferral_at(&store, child);
    let until = at + secs(BASE);
    let want = serde_json::json!({
        "kind": "backoff",
        "until": rfc3339(until),
        "cause": "reviewer_infra",
    });
    for step in [1, 20, 40, BASE - 1] {
        set(&clock, at + secs(step));
        for _ in 0..20 {
            d.tick().unwrap();
        }
        let task = store.get(child).unwrap().unwrap();
        assert_eq!(task.status, Status::Reviewing);
        assert_eq!(wait_json(&d, child), Some(want.clone()), "{step} 秒後");
        // task 詳細・一覧が読む `waits` も同じ 1 件。
        let memory = task_ops::wait::MemoryWaits::from_waits(
            (d.snapshot_task_waits().into_iter()).map(|w| (w.task_id, w.wait)),
        );
        let waits = task_ops::wait::task_waits_one(&store, &task, &memory).unwrap();
        assert_eq!(
            serde_json::to_value(&waits).unwrap(),
            serde_json::json!([want])
        );
        assert!(d.stagnation_known(), "停滞の判定が走っている");
        assert!(
            d.orchestration.stagnation_findings().is_empty(),
            "{:?}",
            d.orchestration.stagnation_findings()
        );
        assert!(d.coord.liveness().stalled_tasks().is_empty());
    }
    assert_eq!(adapter.reviews(), 1);
    for id in [root.id, child] {
        let events = store.events_for(id).unwrap();
        assert!(
            !(events.iter()).any(|(_, e)| matches!(e, Event::StallDetected { .. })),
            "{events:?}"
        );
    }

    adapter.recover();
    set(&clock, until);
    settle(&mut d, &store, child).await;
    assert_eq!(store.get(child).unwrap().unwrap().status, Status::Done);
    assert_eq!(wait_json(&d, child), None);
}

/// D7: 人の rereview は待たずにすぐ始め、回数も 0 から数える（次の延期の待ちは 60 秒）。reopen も worker run の後の review をすぐ始める。
/// 待ちの間の rereview は今までどおり断る。時計は rereview・reopen の前から動かさない。
#[tokio::test(start_paused = true)]
async fn reviewer_backoff_restarts_at_once_after_a_human_rereview_or_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(dir.path(), Check::Reviewer, 0);
    store.insert(&task).unwrap();
    let adapter = OutageAdapter::new();
    let clock: Clock = Arc::new(StdMutex::new(OffsetDateTime::now_utc()));
    let mut d = clocked(&store, &adapter, &clock);
    d.config.max_reviewer_retries = 1;
    settle(&mut d, &store, task.id).await;
    assert_eq!(adapter.reviews(), 1);
    assert!(
        task_ops::comment::rereview(store.as_ref(), task.id, None).is_err(),
        "待ちの間（reviewing）の rereview は断る"
    );
    let at = last_deferral_at(&store, task.id);
    set(&clock, at + secs(BASE));
    settle(&mut d, &store, task.id).await;
    assert_eq!(adapter.reviews(), 2);
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Failed);

    task_ops::comment::rereview(store.as_ref(), task.id, Some(Status::Failed)).unwrap();
    settle(&mut d, &store, task.id).await;
    assert_eq!(adapter.reviews(), 3, "rereview の後は時計を進めずに起きる");
    let at = last_deferral_at(&store, task.id);
    set(&clock, at + secs(BASE - 1));
    settle(&mut d, &store, task.id).await;
    assert_eq!(adapter.reviews(), 3);
    set(&clock, at + secs(BASE));
    settle(&mut d, &store, task.id).await;
    assert_eq!(
        adapter.reviews(),
        4,
        "rereview の後の待ちは 1 回目（60 秒）から"
    );
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Failed);

    adapter.recover();
    task_ops::comment::reopen(store.as_ref(), task.id, None).unwrap();
    settle(&mut d, &store, task.id).await;
    assert_eq!(adapter.reviews(), 5, "reopen の後の review も待たない");
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    assert_eq!(worker_runs(&store, task.id), 2);
    let reasons: Vec<String> = (transition_triggers(&store, task.id).into_iter())
        .map(|(_, _, reason)| reason)
        .collect();
    assert!(reasons.contains(&"rereview".to_string()), "{reasons:?}");
    assert!(reasons.contains(&"reopen".to_string()), "{reasons:?}");
}

/// D3・D7: 待ちの間に review の対象（main）が進んでも残りを待つ。待つ間は対象の同期もせず、明けた review は今の main に同期して判定する。
#[tokio::test]
async fn reviewer_backoff_keeps_waiting_when_the_target_advances() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let ws = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut task = super::target_sync::reviewing_task(repo.path(), &store);
    task.acceptance[0].check = Check::Reviewer;
    store.insert(&task).unwrap();
    let adapter = OutageAdapter::new();
    let clock: Clock = Arc::new(StdMutex::new(OffsetDateTime::now_utc()));
    let mut d = worktree_dispatcher(store.clone(), adapter.clone(), ws.path(), None);
    d.test_hooks.now = Some(clock.clone());
    backoff(&mut d, BASE, 600);
    let wt = d.local_worktree_for(&task).unwrap();
    wt.ensure_blocking().unwrap();
    super::target_sync::commit_file(&wt.dir, "task.txt", "task\n");
    let synced = || -> Vec<String> {
        (store.events_for(task.id).unwrap().into_iter())
            .filter_map(|(_, e)| match e {
                Event::ReviewTargetSynced { target_sha, .. } => Some(target_sha),
                _ => None,
            })
            .collect()
    };
    settle(&mut d, &store, task.id).await;
    assert_eq!(adapter.reviews(), 1);
    assert_eq!(synced().len(), 1);

    let target = super::target_sync::commit_file(repo.path(), "main.txt", "main\n");
    let at = last_deferral_at(&store, task.id);
    set(&clock, at + secs(BASE - 1));
    settle(&mut d, &store, task.id).await;
    assert_eq!(adapter.reviews(), 1, "対象が進んでも残りを待つ");
    assert_eq!(synced().len(), 1, "待つ間は対象の同期もしない");

    adapter.recover();
    set(&clock, at + secs(BASE));
    settle(&mut d, &store, task.id).await;
    assert_eq!(adapter.reviews(), 2);
    assert_eq!(
        synced().last(),
        Some(&target),
        "今の main に同期して判定する"
    );
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
}

/// D5: 供給側と分類できた失敗の延期はこの待ちに入れない（account・source の cooldown が待ちを持つ）。注入した時計を止めたままでも
/// `max_requeues` まで進む。
#[tokio::test]
async fn reviewer_backoff_does_not_apply_to_supply_failures() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(dir.path(), Check::Reviewer, 0);
    store.insert(&task).unwrap();
    let adapter = Arc::new(AlwaysThrottledAdapter {
        calls: AtomicUsize::new(0),
        review_only: true,
    });
    let mut d = dispatcher(store.clone(), adapter.clone(), 2);
    d.test_hooks.now = Some(Arc::new(StdMutex::new(OffsetDateTime::now_utc())));
    d.config.max_requeues = 2;
    backoff(&mut d, BASE, 600);
    assert!(run_until_idle(&mut d, 500).await.idle);
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Failed);
    assert_eq!(adapter.calls.load(Ordering::SeqCst), 3);
}
