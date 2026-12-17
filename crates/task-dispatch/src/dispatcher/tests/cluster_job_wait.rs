//! ADR-0090（Phase R7-1）: クラスタ job の durable wait。
//!
//! - run が `wait` で終わると task は `blocked(waiting_for_cluster_jobs)`、run は `runs.status = waiting` で閉じ、
//!   attempts・continuation の回数に数えず、lease・provider の枠を持たない。
//! - daemon の poll（偽の `qstat -xf`）が状態の変化だけを `ClusterJobWaitPolled` に残し、すべての job が `F` に
//!   なったら `satisfied` と `cluster_job_resume` で task を戻し、次の run は job の最終状態を前置きに持つ continuation。
//! - 上限を過ぎたら `timed_out` と人への質問（回答で再開）。中止は `cancelled`（qdel しない）。
//! - replay の差分 0。
//!
//! すべて偽のアダプタ・偽の poll と一時ディレクトリだけで、外部ネットワークにも ssh にも出ない。

use std::collections::VecDeque;

use task_core::cluster_job::{ClusterJobState, ClusterJobWaitState};

use super::tree::{
    assert_replay_is_clean, leaf, stage, tree_dispatcher, unit, unit_reasons, v3_plan,
};
use super::*;

/// 用意した終端を順に返す（尽きたら `Done`）。run ごとに `RunContext` を控える。
struct ScriptedAdapter {
    script: StdMutex<VecDeque<Terminal>>,
    seen: Arc<StdMutex<Vec<task_worker::RunContext>>>,
}

impl ScriptedAdapter {
    fn new(script: Vec<Terminal>) -> Self {
        ScriptedAdapter {
            script: StdMutex::new(script.into_iter().collect()),
            seen: Arc::new(StdMutex::new(Vec::new())),
        }
    }
}

#[async_trait]
impl WorkerAdapter for ScriptedAdapter {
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
        let terminal = self
            .script
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Terminal::Done {
                summary: "collected the results".into(),
                evidence: vec![],
                usage: None,
            });
        Ok(RunOutcome {
            terminal,
            exit_code: Some(0),
        })
    }
}

fn wait_terminal(jobs: &[&str], timeout_secs: Option<u64>) -> Terminal {
    Terminal::Waiting {
        request: task_core::cluster_job::ClusterJobWaitRequest {
            cluster: Some("sirius".into()),
            jobs: jobs.iter().map(|j| j.to_string()).collect(),
            poll_secs: Some(10),
            timeout_secs,
            summary: "submitted E1 v2".into(),
        },
        checkpoint: Some(serde_json::json!({
            "completed": ["submitted E1 v2 (42634, 42635)"],
            "remaining": ["collect the results"],
            "next_action": "collect results/e1 and compare"
        })),
        usage: None,
    }
}

fn qstat(jobs: &[(&str, &str, Option<i32>)]) -> task_worker::RemoteCommandOutput {
    let mut out = String::new();
    for (id, state, exit) in jobs {
        out.push_str(&format!(
            "Job Id: {id}.sirius-pbs\n    Job_Name = benchfs\n    job_state = {state}\n    queue = regular\n"
        ));
        if let Some(code) = exit {
            out.push_str(&format!("    Exit_status = {code}\n"));
        }
        out.push('\n');
    }
    task_worker::RemoteCommandOutput {
        exit: Some(0),
        stdout: out,
        stderr: String::new(),
    }
}

/// 偽の poll: 用意した出力を順に返し（尽きたら最後のものを繰り返す）、要求を控える。
type PollScript = Arc<StdMutex<VecDeque<task_worker::RemoteCommandOutput>>>;

fn fake_poller(
    script: PollScript,
    seen: Arc<StdMutex<Vec<ClusterJobPollRequest>>>,
) -> ClusterJobPoller {
    let last: Arc<StdMutex<Option<task_worker::RemoteCommandOutput>>> =
        Arc::new(StdMutex::new(None));
    Arc::new(move |req: &ClusterJobPollRequest| {
        seen.lock().unwrap().push(req.clone());
        let next = script.lock().unwrap().pop_front();
        let mut last = last.lock().unwrap();
        if let Some(n) = next {
            *last = Some(n);
        }
        last.clone().ok_or_else(|| "no scripted output".to_string())
    })
}

pub(super) fn cluster(job_wait: task_core::cluster_job::ClusterJobWaitLimits) -> ClusterSpec {
    ClusterSpec {
        id: "sirius".into(),
        host: "sirius".into(),
        concurrency: 1,
        sync: SyncMode::None,
        delete_on_push: false,
        setup: vec!["module load openpbs".into()],
        env: vec![],
        rsync_excludes: vec![],
        worktree: Default::default(),
        auth: "manual".into(),
        forwards: vec![],
        work_dir: None,
        keepalive_secs: 0,
        liveness_probe_secs: 0,
        scheduler: Some(task_core::cluster_job::ClusterScheduler::Pbs),
        job_wait,
    }
}

/// 試験の組（store・dispatcher・task・アダプタ・poll の要求の控え）。
type Setup = (
    Arc<SqliteStore>,
    Dispatcher,
    Task,
    Arc<ScriptedAdapter>,
    Arc<StdMutex<Vec<ClusterJobPollRequest>>>,
);

fn setup(
    dir: &std::path::Path,
    script: Vec<Terminal>,
    polls: Vec<task_worker::RemoteCommandOutput>,
) -> Setup {
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(
        dir,
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        2,
    );
    store.insert(&task).unwrap();
    let adapter = Arc::new(ScriptedAdapter::new(script));
    let mut d = dispatcher_with_test_clock(store.clone(), adapter.clone(), 1, true);
    // 試験の組織では実 ssh を打たない（クラスタの接続確認も偽物）。
    d.cluster()
        .set_cluster_liveness_probe(Arc::new(|_: &[String], _: &str| true));
    d.config.clusters.insert(
        "sirius".into(),
        cluster(task_core::cluster_job::ClusterJobWaitLimits::new(30, 3600)),
    );
    let seen = Arc::new(StdMutex::new(Vec::new()));
    d.set_cluster_job_poller(fake_poller(
        Arc::new(StdMutex::new(polls.into_iter().collect())),
        seen.clone(),
    ));
    (store, d, task, adapter, seen)
}

fn advance(d: &Dispatcher, secs: i64) {
    if let Some(clock) = &d.test_hooks.now {
        *clock.lock().unwrap() += time::Duration::seconds(secs);
    }
}

/// ADR-0125 (a)+(b): `pred`（store の状態・event・poll の控え）が真になるまで tick を駆動する。poll のスレッドと
/// worker は実 scheduler で進むので、tick の回数は失敗条件にせず、壁時計の保険（[`STATE_WAIT_GUARD`]）だけで止める。
/// poll の間隔・上限の判定は注入時計（[`advance`]）で進める。
pub(super) async fn tick_until(d: &mut Dispatcher, mut pred: impl FnMut(&Dispatcher) -> bool) {
    let started = Instant::now();
    let mut ticks = 0usize;
    loop {
        d.tick().unwrap();
        ticks += 1;
        if pred(d) {
            return;
        }
        if started.elapsed() >= STATE_WAIT_GUARD {
            panic!(
                "condition not reached within {:?} ({ticks} ticks, in_flight {}, polls in flight {})",
                STATE_WAIT_GUARD,
                d.in_flight(),
                d.cluster.job_polls_in_flight()
            );
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// 走っている poll の結果を tick が拾い終えるまで待つ（poll のスレッドの完了は scheduler 任せなので出来事で待つ）。
async fn settle_polls(d: &mut Dispatcher) {
    tick_until(d, |d| d.cluster.job_polls_in_flight() == 0).await;
}

/// 注入時計を進めない tick は、poll の結果を拾うだけで次の poll を起こさない。poll は tick の中で同期に
/// `ClusterRuntime` の poll の受け口へ載るので、1 回の tick の直後に空であれば「起こしていない」が決まる（スレッドの速さに依らない）。
fn tick_starts_no_poll(d: &mut Dispatcher) {
    assert!(
        (d.cluster.job_polls_in_flight() == 0),
        "a poll is still in flight"
    );
    d.tick().unwrap();
    assert!(
        (d.cluster.job_polls_in_flight() == 0),
        "a tick started a poll before poll_secs passed"
    );
}

fn last_reason(store: &Arc<SqliteStore>, id: TaskId) -> Option<String> {
    let events = store.events_for(id).unwrap();
    task_ops::phase_gate::last_transition_reason(&events).map(str::to_string)
}

/// 開く → poll（状態の変化だけ event）→ satisfied → continuation の run（前置きに job の最終状態）→ done。
#[tokio::test]
async fn a_wait_parks_the_task_polls_and_resumes_as_a_continuation() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut d, task, adapter, polls) = setup(
        dir.path(),
        vec![wait_terminal(&["42634", "42635"], None)],
        vec![
            qstat(&[("42634", "R", None), ("42635", "Q", None)]),
            qstat(&[("42634", "R", None), ("42635", "Q", None)]),
            qstat(&[("42634", "F", Some(0)), ("42635", "F", Some(271))]),
        ],
    );

    // 1. run が wait で終わる: task は blocked、attempts 据え置き、run は waiting で閉じる。
    let id = task.id;
    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Blocked
    })
    .await;
    let t = store.get(id).unwrap().unwrap();
    assert_eq!(t.attempts, 0);
    assert!(t.lease.is_none());
    assert_eq!(
        last_reason(&store, id).as_deref(),
        Some(task_core::cluster_job::REASON_WAITING)
    );
    assert_eq!(d.in_flight(), 0, "a waiting task holds no run slot");
    let runs = store.runs_for_task(id).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, task_core::RunIndexStatus::Waiting);
    let waits = store.cluster_job_waits_for_task(id).unwrap();
    assert_eq!(waits.len(), 1);
    assert_eq!(waits[0].state, ClusterJobWaitState::Waiting);
    // 申告の poll_secs（10）はクラスタの既定（30）より短くできない。
    assert_eq!(waits[0].poll_secs, 30);
    assert_eq!(waits[0].timeout_secs, 3600);
    // waiting の間は一般の回答で戻せない。
    assert!(task_ops::gate::answer(store.as_ref(), id, "go".into(), "human:test", None).is_err());
    // 受信箱の質問にも出ない。
    let questions = inbox_questions(&store);
    assert!(!questions.contains(&id), "{questions:?}");

    // 2. 最初の poll（状態が変わった: 未知 → R / Q）。
    tick_until(&mut d, |_| {
        store
            .events_for(id)
            .unwrap()
            .iter()
            .any(|(_, e)| matches!(e, Event::ClusterJobWaitPolled { .. }))
    })
    .await;
    {
        let seen = polls.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].host, "sirius");
        assert_eq!(
            seen[0].script,
            "{ module load openpbs; } && qstat -xf 42634 42635"
        );
    }
    let view = task_ops::view::active_cluster_job_wait(store.as_ref(), id)
        .unwrap()
        .expect("active wait in the task view");
    assert_eq!(view.status_line, "42634 (R) 42635 (Q)");
    assert!(view.next_poll_at.is_some());

    // poll_secs が経つまでは次の poll を起こさない（最初の poll は上で拾い終えている）。
    settle_polls(&mut d).await;
    tick_starts_no_poll(&mut d);
    assert_eq!(
        polls.lock().unwrap().len(),
        1,
        "at most one poll per poll_secs"
    );

    // 3. 2 回目の poll は状態が同じなので event を出さない。
    advance(&d, 31);
    // 2 回目の poll を起こし、その結果を tick が拾い終えるまで待つ（結果の反映前に event を数えない）。
    tick_until(&mut d, |d| {
        polls.lock().unwrap().len() == 2 && (d.cluster.job_polls_in_flight() == 0)
    })
    .await;
    tick_starts_no_poll(&mut d);
    assert_eq!(
        polls.lock().unwrap().len(),
        2,
        "at most one poll per poll_secs"
    );
    let polled = store
        .events_for(id)
        .unwrap()
        .iter()
        .filter(|(_, e)| matches!(e, Event::ClusterJobWaitPolled { .. }))
        .count();
    assert_eq!(polled, 1, "an unchanged poll records no event");
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Blocked);

    // 4. すべて F: satisfied → ready → continuation の run → review → done。
    advance(&d, 31);
    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Done
    })
    .await;
    let waits = store.cluster_job_waits_for_task(id).unwrap();
    assert_eq!(waits[0].state, ClusterJobWaitState::Satisfied);
    assert_eq!(waits[0].last_status[1].state, ClusterJobState::Finished);
    assert_eq!(waits[0].last_status[1].exit_status, Some(271));
    let reasons: Vec<String> = store
        .events_for(id)
        .unwrap()
        .iter()
        .filter_map(|(_, e)| match e {
            Event::Transitioned { reason, .. } => Some(reason.clone()),
            _ => None,
        })
        .collect();
    assert!(
        reasons
            .windows(2)
            .any(|w| w[0] == task_core::cluster_job::REASON_RESUME && w[1] == "dispatch"),
        "{reasons:?}"
    );
    let t = store.get(id).unwrap().unwrap();
    assert_eq!(t.attempts, 0, "the wait consumed no attempt");

    let seen = adapter.seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(seen[0].continuation.is_none());
    let cont = seen[1]
        .continuation
        .clone()
        .expect("the resumed run is a continuation");
    assert_eq!(cont.previous_end, "waiting(cluster_jobs)");
    assert_eq!(
        cont.checkpoint["next_action"],
        "collect results/e1 and compare"
    );
    let jobs = cont.cluster_jobs.clone().expect("cluster job results");
    assert_eq!(jobs.cluster, "sirius");
    assert_eq!(jobs.state, "satisfied");
    assert_eq!(jobs.summary, "submitted E1 v2");
    assert!(
        jobs.jobs[0].starts_with("42634: finished (Exit_status 0"),
        "{jobs:?}"
    );
    assert!(
        jobs.jobs[1].starts_with("42635: finished (Exit_status 271"),
        "{jobs:?}"
    );
    let preamble = task_worker::preamble::continuation_section(&seen[1]);
    assert!(preamble.contains("クラスタ job の結果"), "{preamble}");
    assert!(
        preamble.contains("42635: finished (Exit_status 271"),
        "{preamble}"
    );
    drop(seen);

    // wait の checkpoint は continuation の回数に数えない（`waiting_for_cluster_jobs` / `cluster_job_resume` は読み飛ばす）。
    assert_eq!(consecutive_continuations(&store.events_for(id).unwrap()), 0);
    assert!(
        task_ops::view::active_cluster_job_wait(store.as_ref(), id)
            .unwrap()
            .is_none()
    );
    assert_replay_is_clean(&store);
}

/// 上限を過ぎた wait は `timed_out` と人への質問。回答で ready に戻り、次の run は job の状態と回答を受け取る。
/// release e676a115a5a0 の verify（2026-10-28）: `--mode verify` の新版が staging DB の cluster 待ちを poll し、実の
/// Sirius に問い合わせて BenchFS task を Ready に書き換え、検査 5（n-1-compat）の tasks_digest を食い違わせた。
/// verify（`set_eligible_tasks` の目印）は poll を起こさず（クラスタに問い合わせない）、job が終わっていても
/// 上限を過ぎていても、待ち task・wait の行・event を書き換えない。
#[tokio::test]
async fn verify_mode_neither_polls_nor_resumes_nor_times_out_a_cluster_job_wait() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut d, task, _adapter, polls) = setup(
        dir.path(),
        vec![wait_terminal(&["48069"], None)],
        // 本番の daemon の poll では走っている。次に問い合わせれば「終わった」と返る（本番で task を Ready に
        // 戻した状況）。
        vec![
            qstat(&[("48069", "R", None)]),
            qstat(&[("48069", "F", Some(0))]),
        ],
    );
    let id = task.id;
    // 本番の daemon が task を wait に入れ、1 回 poll した状態（staging DB はこれのコピー）。
    tick_until(&mut d, |d| {
        store.get(id).unwrap().unwrap().status == Status::Blocked
            && polls.lock().unwrap().len() == 1
            && (d.cluster.job_polls_in_flight() == 0)
    })
    .await;
    let before_task = store.get(id).unwrap().unwrap();
    let before_events = store.events_for(id).unwrap().len();
    let before_waits = store.cluster_job_waits_for_task(id).unwrap();
    assert_eq!(before_waits.len(), 1);
    assert_eq!(before_waits[0].state, ClusterJobWaitState::Waiting);

    // ADR-0041 D5: `--mode verify` の目印（celeris は verify のときだけこれを呼ぶ）。
    d.set_eligible_tasks(Arc::new(|task: &Task| {
        task.genre.as_deref() == Some("smoke")
    }));
    // poll_secs（30）を過ぎた時点と、上限（3600）を過ぎた時点の両方で tick する。
    for secs in [31, 3600] {
        advance(&d, secs);
        for _ in 0..3 {
            d.tick().unwrap();
            assert!(
                (d.cluster.job_polls_in_flight() == 0),
                "verify started a cluster job poll"
            );
        }
    }

    assert_eq!(
        polls.lock().unwrap().len(),
        1,
        "verify asked the cluster about the jobs"
    );
    let after_task = store.get(id).unwrap().unwrap();
    assert_eq!(after_task.status, Status::Blocked);
    assert_eq!(after_task.updated_at, before_task.updated_at);
    assert_eq!(
        last_reason(&store, id).as_deref(),
        Some(task_core::cluster_job::REASON_WAITING)
    );
    assert_eq!(store.events_for(id).unwrap().len(), before_events);
    let after_waits = store.cluster_job_waits_for_task(id).unwrap();
    assert_eq!(after_waits.len(), 1);
    assert_eq!(after_waits[0].state, ClusterJobWaitState::Waiting);
    assert_eq!(
        after_waits[0].last_polled_at,
        before_waits[0].last_polled_at
    );
}

#[tokio::test]
async fn a_timed_out_wait_asks_a_human_and_the_answer_resumes() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut d, task, adapter, _polls) = setup(
        dir.path(),
        vec![wait_terminal(&["42634"], Some(60))],
        vec![qstat(&[("42634", "R", None)])],
    );
    let id = task.id;
    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Blocked
    })
    .await;
    // 上限は申告の 60 秒（poll_secs の 30 以上）。
    assert_eq!(
        store.cluster_job_waits_for_task(id).unwrap()[0].timeout_secs,
        60
    );
    tick_until(&mut d, |_| {
        store
            .events_for(id)
            .unwrap()
            .iter()
            .any(|(_, e)| matches!(e, Event::ClusterJobWaitPolled { .. }))
    })
    .await;
    advance(&d, 61);
    tick_until(&mut d, |_| {
        store.cluster_job_waits_for_task(id).unwrap()[0].state == ClusterJobWaitState::TimedOut
    })
    .await;
    let t = store.get(id).unwrap().unwrap();
    assert_eq!(t.status, Status::Blocked);
    let events = store.events_for(id).unwrap();
    let question = task_ops::derive::latest_question(&events);
    assert!(question.contains("上限（60 秒）"), "{question}");
    assert!(question.contains("42634 (R)"), "{question}");
    assert!(question.contains("延長する"), "{question}");
    assert!(inbox_questions(&store).contains(&id));

    // 回答で ready に戻り、次の run は continuation（timed_out の job の状態）と回答を受け取る。
    task_ops::gate::answer(
        store.as_ref(),
        id,
        "延長して待ち直す".into(),
        "human:test",
        None,
    )
    .unwrap();
    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Done
    })
    .await;
    let seen = adapter.seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    let cont = seen[1].continuation.clone().expect("continuation");
    let jobs = cont.cluster_jobs.expect("cluster job results");
    assert_eq!(jobs.state, "timed_out");
    assert!(jobs.jobs[0].starts_with("42634: Running (R"), "{jobs:?}");
    assert!(
        seen[1]
            .answers
            .iter()
            .any(|a| a.answer == "延長して待ち直す"),
        "{:?}",
        seen[1].answers
    );
    drop(seen);
    assert_replay_is_clean(&store);
}

/// 中止すると wait は `cancelled`（job は qdel しない）になり、もう poll しない。
#[tokio::test]
async fn cancelling_a_waiting_task_cancels_the_wait_without_qdel() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut d, task, _adapter, polls) = setup(
        dir.path(),
        vec![wait_terminal(&["42634"], None)],
        vec![qstat(&[("42634", "Q", None)])],
    );
    let id = task.id;
    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Blocked
    })
    .await;
    tick_until(&mut d, |_| polls.lock().unwrap().len() == 1).await;
    store
        .apply_transition_with_events(id, Trigger::Cancel, vec![])
        .unwrap();
    let waits = store.cluster_job_waits_for_task(id).unwrap();
    assert_eq!(waits[0].state, ClusterJobWaitState::Cancelled);
    let events = store.events_for(id).unwrap();
    assert!(events.iter().any(|(_, e)| matches!(
        e,
        Event::ClusterJobWaitFinished { state: ClusterJobWaitState::Cancelled, detail, .. }
            if detail.contains("no qdel")
    )));
    // 上限も poll_secs も過ぎた時刻でも、cancelled の wait は poll しない（tick の中で同期に決まる）。
    settle_polls(&mut d).await;
    advance(&d, 3600);
    tick_starts_no_poll(&mut d);
    assert_eq!(
        polls.lock().unwrap().len(),
        1,
        "a cancelled wait is not polled"
    );
    for seen in polls.lock().unwrap().iter() {
        assert!(!seen.script.contains("qdel"));
    }
    assert_replay_is_clean(&store);
}

/// 不正な wait（task が local で、設定に無いクラスタ）は retryable な失敗（attempts を 1 使う）で、待たない。
#[tokio::test]
async fn a_wait_on_an_unknown_cluster_is_a_retryable_failure() {
    let dir = tempfile::tempdir().unwrap();
    let mut bad = wait_terminal(&["1"], None);
    if let Terminal::Waiting { request, .. } = &mut bad {
        request.cluster = Some("nowhere".into());
    }
    let (store, mut d, task, _adapter, _polls) = setup(dir.path(), vec![bad], vec![]);
    let id = task.id;
    tick_until(&mut d, |_| store.get(id).unwrap().unwrap().attempts == 1).await;
    let t = store.get(id).unwrap().unwrap();
    assert_ne!(t.status, Status::Blocked);
    assert!(store.cluster_job_waits_for_task(id).unwrap().is_empty());
    let events = store.events_for(id).unwrap();
    assert!(events.iter().any(|(_, e)| matches!(
        e,
        Event::WorkerFinished { outcome, .. } if outcome.contains("invalid cluster job wait")
    )));
}

/// ADR 2026-11-25-cluster-scheduler-from-config D1: `[[clusters]] scheduler = "none"`（job scheduler の無いノード）の
/// クラスタへの wait は登録時に断る（retryable な失敗。行を作らず poll もしない）。守る不変条件: scheduler の正本は設定だけで、
/// 設定に scheduler が無いクラスタで poll の command を推測しない（旧い既定の `pbs` に落ちると 2026-11-25 の exit 127 の事象に
/// 戻る）。既存の試験はどれも scheduler のあるクラスタで登録するので、この経路を検出できない。
#[tokio::test]
async fn a_wait_on_a_cluster_without_a_job_scheduler_is_a_retryable_failure() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut d, task, _adapter, polls) =
        setup(dir.path(), vec![wait_terminal(&["1"], None)], vec![]);
    d.config
        .clusters
        .get_mut("sirius")
        .expect("setup configures the cluster")
        .scheduler = None;
    let id = task.id;
    tick_until(&mut d, |_| store.get(id).unwrap().unwrap().attempts == 1).await;
    let t = store.get(id).unwrap().unwrap();
    assert_ne!(t.status, Status::Blocked);
    assert!(store.cluster_job_waits_for_task(id).unwrap().is_empty());
    assert!(
        polls.lock().unwrap().is_empty(),
        "no poll for a cluster without a scheduler"
    );
    let events = store.events_for(id).unwrap();
    assert!(events.iter().any(|(_, e)| matches!(
        e,
        Event::WorkerFinished { outcome, .. }
            if outcome.contains("invalid cluster job wait") && outcome.contains("has no job scheduler")
    )));
}

fn inbox_questions(store: &Arc<SqliteStore>) -> Vec<TaskId> {
    let ctx = task_ops::view::ViewContext {
        workspace_roots: task_core::local_machine::WorkspaceRoots::new(
            PathBuf::from("/nonexistent"),
            None,
        ),
        retry_backoff_base: Duration::ZERO,
        retry_backoff_max: Duration::ZERO,
        max_requeues: 5,
        clusters: Default::default(),
    };
    task_ops::inbox::inbox(
        store.as_ref(),
        None,
        &ctx,
        OffsetDateTime::now_utc(),
        &|_, _| Vec::new(),
    )
    .unwrap()
    .questions
    .iter()
    .map(|q| q.task.id)
    .collect()
}

/// planner run には計画を書き、leaf `a` の最初の run だけ wait で終わる（他の run は `Done`）。
struct TreeWaitAdapter {
    wait_jobs: Vec<String>,
    plan: StdMutex<Option<String>>,
    waited: std::sync::atomic::AtomicBool,
    seen: Arc<StdMutex<Vec<task_worker::RunContext>>>,
}

#[async_trait]
impl WorkerAdapter for TreeWaitAdapter {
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
        if req.context.execution_planner.is_some() {
            if let Some(json) = self.plan.lock().unwrap().take() {
                std::fs::create_dir_all(&req.artifacts_dir).ok();
                std::fs::write(req.artifacts_dir.join("execution-plan.json"), json).unwrap();
            }
        } else if req.context.work_unit.as_ref().is_some_and(|w| w.key == "a")
            && !self.waited.swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            return Ok(RunOutcome {
                terminal: wait_terminal(
                    &self
                        .wait_jobs
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>(),
                    None,
                ),
                exit_code: Some(0),
            });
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

/// v3 の計画の leaf の run が wait で終わると、その unit だけが `blocked(cluster_jobs)` になり、同じ段階の兄弟は
/// 走り切る。task は `ready` のまま run を起こさず、生存確認は名指しの待ち（StallDetected を出さない）。job が終われば
/// unit は `needs_continuation` に戻り、続きの run（前置きに job の結果）の後に段階の統合と最終レビューへ進む。
#[tokio::test]
async fn a_leaf_unit_waits_alone_and_liveness_names_the_wait() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = compound_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let plan = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("a", "s1", &[]), leaf("b", "s1", &[])],
    );
    let adapter = Arc::new(TreeWaitAdapter {
        wait_jobs: vec!["42634".into()],
        plan: StdMutex::new(Some(plan)),
        waited: std::sync::atomic::AtomicBool::new(false),
        seen: Arc::new(StdMutex::new(Vec::new())),
    });
    let mut d = tree_dispatcher(&store, adapter.clone());
    d.cluster()
        .set_cluster_liveness_probe(Arc::new(|_: &[String], _: &str| true));
    d.config.clusters.insert(
        "sirius".into(),
        cluster(task_core::cluster_job::ClusterJobWaitLimits::new(30, 7200)),
    );
    // 尽きたら最後の出力（R）を繰り返す。
    let polls = Arc::new(StdMutex::new(VecDeque::from(vec![qstat(&[(
        "42634", "R", None,
    )])])));
    let seen_polls = Arc::new(StdMutex::new(Vec::new()));
    let poll_script = polls.clone();
    // 偽の時計（生存確認の 600 秒・poll の間隔を進める）。
    let t0 = OffsetDateTime::now_utc();
    let clock = Arc::new(StdMutex::new(t0));
    d.test_hooks.now = Some(clock.clone());

    // 1. a は wait、b は done。task は ready で、unit a は blocked(cluster_jobs)。
    tick_until(&mut d, |_| {
        let units = store.work_units_for(root_id).unwrap();
        units.iter().any(|u| {
            u.key == "a" && u.blocked_reason == Some(task_core::WorkUnitBlockedReason::ClusterJobs)
        }) && units
            .iter()
            .any(|u| u.key == "b" && u.status == task_core::WorkUnitStatus::Done)
            && store.get(root_id).unwrap().unwrap().status == Status::Ready
    })
    .await;
    let waits = store.cluster_job_waits_for_task(root_id).unwrap();
    assert_eq!(waits.len(), 1);
    let a_id = unit(&store.work_units_for(root_id).unwrap(), "a")
        .id
        .clone();
    assert_eq!(waits[0].work_unit_id.as_deref(), Some(a_id.as_str()));
    let a_runs = store.runs_for_work_unit(&a_id).unwrap();
    assert_eq!(
        a_runs.last().unwrap().status,
        task_core::RunIndexStatus::Waiting
    );
    assert_eq!(
        unit(&store.work_units_for(root_id).unwrap(), "a").continuations,
        0
    );

    // 2. 生存確認: 名指しの待ち（600 秒を超えても StallDetected にしない）。poll は R のまま。
    d.set_cluster_job_poller(fake_poller(poll_script, seen_polls.clone()));
    for secs in [0i64, 40, 640, 1300] {
        *clock.lock().unwrap() = t0 + time::Duration::seconds(secs);
        // この時刻の tick（生存確認・due なら poll）を回し、起こした poll の結果を拾い終えるまで待つ。
        d.tick().unwrap();
        settle_polls(&mut d).await;
    }
    let events = store.events_for(root_id).unwrap();
    assert!(
        !events
            .iter()
            .any(|(_, e)| matches!(e, Event::StallDetected { .. })),
        "a unit waiting on cluster jobs is a named wait"
    );
    let facts = task_ops::tree::node_liveness_facts(
        store.as_ref(),
        &store.get(root_id).unwrap().unwrap(),
        true,
        true,
        2,
        task_ops::dep_integration::DepReader::inline(&Default::default()),
    )
    .unwrap();
    let verdict = task_core::tree::liveness(&task_core::TreeSnapshot { nodes: vec![facts] });
    assert_eq!(
        verdict[0].class,
        task_core::LivenessClass::Waiting,
        "{verdict:?} {:?}",
        store
            .work_units_for(root_id)
            .unwrap()
            .iter()
            .map(|u| (u.key.clone(), u.status, u.blocked_reason))
            .collect::<Vec<_>>()
    );
    assert_eq!(verdict[0].reason, "cluster_jobs");
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Ready);

    // 3. F になったら unit a は needs_continuation → 続きの run → 統合 → 最終レビュー → done。
    polls.lock().unwrap().clear();
    polls
        .lock()
        .unwrap()
        .push_back(qstat(&[("42634", "F", Some(0))]));
    *clock.lock().unwrap() = t0 + time::Duration::seconds(1400);
    tick_until(&mut d, |_| {
        store.get(root_id).unwrap().unwrap().status == Status::Done
    })
    .await;
    let waits = store.cluster_job_waits_for_task(root_id).unwrap();
    assert_eq!(waits[0].state, ClusterJobWaitState::Satisfied);
    let reasons = unit_reasons(&store.events_for(root_id).unwrap(), "a");
    assert!(
        reasons.iter().any(|r| r == "cluster_jobs_finished"),
        "{reasons:?}"
    );
    let seen = adapter.seen.lock().unwrap();
    let cont = seen
        .iter()
        .filter(|c| c.work_unit.as_ref().is_some_and(|w| w.key == "a"))
        .nth(1)
        .and_then(|c| c.continuation.clone())
        .expect("the second run of a is a continuation");
    assert_eq!(cont.previous_end, "waiting(cluster_jobs)");
    let jobs = cont.cluster_jobs.expect("cluster job results");
    assert_eq!(jobs.state, "satisfied");
    assert!(
        jobs.jobs[0].starts_with("42634: finished (Exit_status 0"),
        "{jobs:?}"
    );
    drop(seen);
    assert_replay_is_clean(&store);
}

/// ADR-0090 D2: WU の run が wait で終わった直後（`blocked(cluster_jobs)` の遷移を書いた後、他の event を書く前）に
/// 止められても、`blocked(cluster_jobs)` の WU には必ず `cluster_job_waits` の行がある（遷移と同じトランザクション）。
#[tokio::test]
async fn a_leaf_unit_blocked_on_cluster_jobs_always_has_its_wait_row_after_a_halt() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = compound_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let plan = v3_plan(vec![stage("s1", false)], vec![leaf("a", "s1", &[])]);
    let adapter = Arc::new(TreeWaitAdapter {
        wait_jobs: vec!["42634".into()],
        plan: StdMutex::new(Some(plan)),
        waited: std::sync::atomic::AtomicBool::new(false),
        seen: Arc::new(StdMutex::new(Vec::new())),
    });
    let mut d = tree_dispatcher(&store, adapter);
    d.test_hooks.halt_after_wu_transition = true;
    d.config.clusters.insert(
        "sirius".into(),
        cluster(task_core::cluster_job::ClusterJobWaitLimits::new(30, 7200)),
    );
    tick_until(&mut d, |_| {
        store.work_units_for(root_id).unwrap().iter().any(|u| {
            u.key == "a" && u.blocked_reason == Some(task_core::WorkUnitBlockedReason::ClusterJobs)
        })
    })
    .await;
    let a_id = unit(&store.work_units_for(root_id).unwrap(), "a")
        .id
        .clone();
    let waits = store.cluster_job_waits_for_task(root_id).unwrap();
    assert_eq!(waits.len(), 1, "{waits:?}");
    assert_eq!(waits[0].work_unit_id.as_deref(), Some(a_id.as_str()));
    assert_eq!(waits[0].state, ClusterJobWaitState::Waiting);
}

/// ADR 2026-12-12-dagbench-notice-after-wait-stall D1・D2: 待ちの run の終わりの 1 回目の書き込み（`write_run_end` = WU の
/// `blocked(cluster_jobs)` と wait 行）の後、2 回目（`run_index_finish` = `runs` の行を `waiting` で閉じ checkpoint を書く）の
/// 前で daemon が落ちる。次の active の回収（`reconcile_ownerless_runs`）が run を `cancelled` で閉じ、通知がその wait に当たって
/// WU が `needs_continuation` になった後の continuation を見る。
///
/// 守る不変条件: WU の遷移と同じ transaction で wait 行が書かれた run の後の continuation には、`runs` の行の状態と checkpoint
/// の有無に依らず job の結果（`cluster_jobs`）が渡る。checkpoint は JSON `null`、`previous_end` は wait 行に合わせて
/// `waiting(cluster_jobs)`、`prior_runs` は索引の値（`Run #1 cancelled`）のまま。新しい wait は開かれず、replay の差分は 0。
///
/// 既存の試験で検出できない理由: `a_leaf_unit_blocked_on_cluster_jobs_always_has_its_wait_row_after_a_halt` は止めた後の
/// wait 行の存在だけを見て、再起動も continuation も見ない。`a_leaf_unit_waits_alone_and_liveness_names_the_wait` と
/// `notice_wait_*` は 2 回目の書き込みまで済んだ run（`runs.status = waiting`・checkpoint あり）の後だけを通る。`wu_cp_*` は
/// wait を使わず、`orphan_takeover`・`ownerless_runs` の試験は回収した run の後に job の結果が要る WU を持たない。
#[tokio::test]
async fn wait_lost_run_end_continuation_carries_the_job_results_without_a_checkpoint() {
    use super::orphan_takeover::{SELF_ID, instance};
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = compound_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let plan = v3_plan(vec![stage("s1", false)], vec![leaf("a", "s1", &[])]);
    let adapter = Arc::new(TreeWaitAdapter {
        wait_jobs: vec!["42634".into()],
        plan: StdMutex::new(Some(plan)),
        waited: std::sync::atomic::AtomicBool::new(false),
        seen: Arc::new(StdMutex::new(Vec::new())),
    });
    let limits = task_core::cluster_job::ClusterJobWaitLimits::new(30, 7200);

    // 1. 旧い daemon（`daemon_instances` に行が無い）は `write_run_end` の直後で止まる。
    let mut old = tree_dispatcher(&store, adapter.clone());
    old.test_hooks.halt_after_wu_transition = true;
    old.config.clusters.insert("sirius".into(), cluster(limits));
    failing_poller(&mut old);
    tick_until(&mut old, |_| {
        store.work_units_for(root_id).unwrap().iter().any(|u| {
            u.key == "a" && u.blocked_reason == Some(task_core::WorkUnitBlockedReason::ClusterJobs)
        })
    })
    .await;
    let a = unit(&store.work_units_for(root_id).unwrap(), "a").clone();
    let run_a = a.last_run_id.clone().expect("the run of a");
    assert_eq!(a.last_checkpoint_run_id, None);
    let row = store.run_index_get(&run_a).unwrap().expect("runs row of a");
    assert_eq!(row.status, task_core::RunIndexStatus::Running);
    assert!(row.checkpoint.is_none(), "{row:?}");
    let waits = store.cluster_job_waits_for_task(root_id).unwrap();
    assert_eq!(waits.len(), 1, "{waits:?}");
    assert_eq!(waits[0].run_id, run_a);
    assert_eq!(waits[0].state, ClusterJobWaitState::Waiting);
    let wait_id = waits[0].wait_id.clone();

    // 2. 新しい active の回収が持ち主の居ない run を `cancelled` で閉じる。WU は `blocked(cluster_jobs)` のまま。
    drop(old);
    store
        .instance_register(&instance(SELF_ID, InstanceRole::Active, std::process::id()))
        .unwrap();
    let mut d = tree_dispatcher(&store, adapter.clone());
    d.set_orphan_takeover(crate::orphan::OrphanTakeover {
        instance_id: SELF_ID.into(),
        freshness: Duration::from_secs(60),
        pid_alive: Arc::new(crate::orphan::proc_pid_alive),
    });
    d.config.clusters.insert("sirius".into(), cluster(limits));
    failing_poller(&mut d);
    tick_until(&mut d, |_| {
        store.run_index_get(&run_a).unwrap().map(|r| r.status)
            == Some(task_core::RunIndexStatus::Cancelled)
    })
    .await;
    let closes: Vec<(String, Option<RunEnd>)> = store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkerFinished {
                run_id,
                outcome,
                end,
                ..
            } if run_id == run_a => Some((outcome, end)),
            _ => None,
        })
        .collect();
    assert_eq!(closes.len(), 1, "{closes:?}");
    assert_eq!(closes[0].1, Some(RunEnd::Cancelled), "{closes:?}");
    assert!(closes[0].0.starts_with("interrupted: "), "{closes:?}");
    let a = unit(&store.work_units_for(root_id).unwrap(), "a").clone();
    assert_eq!(
        a.blocked_reason,
        Some(task_core::WorkUnitBlockedReason::ClusterJobs)
    );
    assert_eq!(a.last_checkpoint_run_id, None);

    // 3. 通知がその wait を満たし、continuation の run は job の結果を前置きに持つ。
    let finished = notice(&wait_id, "42634", "n1", ClusterJobState::Finished, Some(0));
    assert_eq!(
        d.apply_cluster_job_notice(&finished).unwrap(),
        Notice::Finished
    );
    tick_until(&mut d, |_| {
        store.get(root_id).unwrap().unwrap().status == Status::Done
    })
    .await;
    let seen = adapter.seen.lock().unwrap();
    let cont = seen
        .iter()
        .filter(|c| c.work_unit.as_ref().is_some_and(|w| w.key == "a"))
        .nth(1)
        .and_then(|c| c.continuation.clone())
        .expect("the second run of a is a continuation");
    let jobs = cont.cluster_jobs.as_ref().expect("cluster job results");
    assert_eq!(jobs.state, "satisfied");
    assert!(
        jobs.jobs[0].starts_with("42634: finished (Exit_status 0"),
        "{jobs:?}"
    );
    assert_eq!(cont.previous_end, "waiting(cluster_jobs)");
    assert_eq!(cont.checkpoint, serde_json::Value::Null);
    assert_eq!(cont.prior_runs, vec!["Run #1 cancelled".to_string()]);
    assert_eq!(cont.run_seq, 2);
    drop(seen);
    let waits = store.cluster_job_waits_for_task(root_id).unwrap();
    assert_eq!(waits.len(), 1, "no new wait was opened: {waits:?}");
    assert_eq!(waits[0].state, ClusterJobWaitState::Satisfied);
    assert_replay_is_clean(&store);
}

// ---- 通知接点（notice_wait_*）: 通知が poll と同じ完了判定・finish・continuation を通る ----

use crate::dispatcher::{ClusterJobNotice, ClusterJobNoticeOutcome as Notice};

pub(super) fn notice(
    wait_id: &str,
    job: &str,
    id: &str,
    state: ClusterJobState,
    exit: Option<i32>,
) -> ClusterJobNotice {
    ClusterJobNotice {
        wait_id: wait_id.into(),
        job_id: job.into(),
        notice_id: id.into(),
        state,
        exit_status: exit,
    }
}

/// poll は呼ばれるたびに失敗する（完了状態の polling を無効化した試験フック）。呼ばれた回数を返す。
fn failing_poller(d: &mut Dispatcher) -> Arc<StdMutex<usize>> {
    let calls = Arc::new(StdMutex::new(0usize));
    let c = calls.clone();
    d.set_cluster_job_poller(Arc::new(move |_: &ClusterJobPollRequest| {
        *c.lock().unwrap() += 1;
        Err("polling disabled by the test".to_string())
    }));
    calls
}

async fn park(d: &mut Dispatcher, store: &Arc<SqliteStore>, id: TaskId) -> String {
    tick_until(d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Blocked
            && !store.cluster_job_waits_for_task(id).unwrap().is_empty()
    })
    .await;
    store.cluster_job_waits_for_task(id).unwrap()[0]
        .wait_id
        .clone()
}

fn finished_count(store: &Arc<SqliteStore>, id: TaskId) -> usize {
    store
        .events_for(id)
        .unwrap()
        .iter()
        .filter(|(_, e)| matches!(e, Event::ClusterJobWaitFinished { .. }))
        .count()
}

/// polling が失敗し続ける間は何 tick・何秒進めても再開せず、通知で一度だけ再開する。
#[tokio::test]
async fn notice_wait_resumes_by_notice_only_and_once() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut d, task, adapter, _) = setup(
        dir.path(),
        vec![wait_terminal(&["42634", "42635"], None)],
        vec![],
    );
    let calls = failing_poller(&mut d);
    let id = task.id;
    let wait_id = park(&mut d, &store, id).await;

    for _ in 0..3 {
        advance(&d, 31);
        tick_until(&mut d, |d| d.cluster.job_polls_in_flight() == 0).await;
    }
    assert!(
        *calls.lock().unwrap() >= 1,
        "the failing poll was attempted"
    );
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Blocked);
    assert_eq!(
        adapter.seen.lock().unwrap().len(),
        1,
        "no resume without a notice"
    );

    let f0 = notice(&wait_id, "42634", "n1", ClusterJobState::Finished, Some(0));
    let f1 = notice(&wait_id, "42635", "n2", ClusterJobState::Finished, Some(0));
    assert_eq!(d.apply_cluster_job_notice(&f0).unwrap(), Notice::Applied);
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Blocked);
    assert_eq!(d.apply_cluster_job_notice(&f1).unwrap(), Notice::Finished);
    // 再送・再開後の重複は消費しない。
    assert_eq!(d.apply_cluster_job_notice(&f1).unwrap(), Notice::Duplicate);
    assert_eq!(d.apply_cluster_job_notice(&f0).unwrap(), Notice::Duplicate);

    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Done
    })
    .await;
    assert_eq!(d.apply_cluster_job_notice(&f1).unwrap(), Notice::Duplicate);
    assert_eq!(finished_count(&store, id), 1);
    let seen = adapter.seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "exactly one continuation run");
    let jobs = seen[1].continuation.clone().unwrap().cluster_jobs.unwrap();
    assert_eq!(jobs.state, "satisfied");
    assert!(jobs.jobs[0].starts_with("42634: finished"), "{jobs:?}");
    drop(seen);
    assert_replay_is_clean(&store);
}

/// 登録前到着は保留（何も消費しない）、別 wait・別 job の通知は wait を進めない。
#[tokio::test]
async fn notice_wait_holds_early_and_ignores_foreign_notices() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut d, task, adapter, _) =
        setup(dir.path(), vec![wait_terminal(&["42634"], None)], vec![]);
    failing_poller(&mut d);
    let id = task.id;
    let before = notice(
        "not-yet-registered",
        "42634",
        "n0",
        ClusterJobState::Finished,
        Some(0),
    );
    assert_eq!(d.apply_cluster_job_notice(&before).unwrap(), Notice::Held);
    let wait_id = park(&mut d, &store, id).await;
    let events_before = store.events_for(id).unwrap().len();

    // 別 wait（未知の id）は保留のまま、別 job は拒否。どちらも event を増やさない。
    assert_eq!(d.apply_cluster_job_notice(&before).unwrap(), Notice::Held);
    let other_job = notice(&wait_id, "99999", "n1", ClusterJobState::Finished, Some(0));
    assert_eq!(
        d.apply_cluster_job_notice(&other_job).unwrap(),
        Notice::UnknownJob
    );
    assert_eq!(store.events_for(id).unwrap().len(), events_before);
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Blocked);

    // 登録後に同じ通知（再送）が届けば一度だけ再開する。
    let real = notice(&wait_id, "42634", "n0", ClusterJobState::Finished, Some(0));
    assert_eq!(d.apply_cluster_job_notice(&real).unwrap(), Notice::Finished);
    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Done
    })
    .await;
    assert_eq!(finished_count(&store, id), 1);
    assert_eq!(adapter.seen.lock().unwrap().len(), 2);
}

/// 途中経過（Running）の通知は状態の変化だけ `ClusterJobWaitPolled` に残し、同じ通知の再送は何も足さない。
#[tokio::test]
async fn notice_wait_progress_notice_records_change_once() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut d, task, _adapter, _) = setup(
        dir.path(),
        vec![wait_terminal(&["42634", "42635"], None)],
        vec![],
    );
    failing_poller(&mut d);
    let id = task.id;
    let wait_id = park(&mut d, &store, id).await;
    let running = notice(&wait_id, "42634", "n1", ClusterJobState::Running, None);
    assert_eq!(
        d.apply_cluster_job_notice(&running).unwrap(),
        Notice::Applied
    );
    assert_eq!(
        d.apply_cluster_job_notice(&running).unwrap(),
        Notice::Duplicate
    );
    let polled = store
        .events_for(id)
        .unwrap()
        .iter()
        .filter(|(_, e)| matches!(e, Event::ClusterJobWaitPolled { .. }))
        .count();
    assert_eq!(polled, 1);
    assert_eq!(finished_count(&store, id), 0);
}

/// Existing all-finished tests cannot detect a failed job hidden behind live jobs.
#[tokio::test]
async fn partial_failure_resumes_atomic_with_every_job_and_can_wait_again() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut d, task, adapter, _) = setup(
        dir.path(),
        vec![
            wait_terminal(&["1", "2", "3"], None),
            wait_terminal(&["2", "3", "4"], None),
        ],
        vec![qstat(&[
            ("1", "F", Some(-14)),
            ("2", "Q", None),
            ("3", "R", None),
        ])],
    );
    tick_until(&mut d, |_| {
        store.cluster_job_waits_for_task(task.id).unwrap().len() == 2
    })
    .await;
    let waits = store.cluster_job_waits_for_task(task.id).unwrap();
    assert_eq!(waits[1].jobs, ["2", "3", "4"]);
    let seen = adapter.seen.lock().unwrap();
    let context = seen[1]
        .continuation
        .as_ref()
        .unwrap()
        .cluster_jobs
        .as_ref()
        .unwrap();
    assert_eq!(context.state, "job_failed");
    assert_eq!(context.jobs.len(), 3);
    assert!(context.jobs[0].contains("Exit_status -14"));
    assert!(context.jobs[1].contains("Q"));
    assert!(context.jobs[2].contains("R"));
    let prompt = task_worker::preamble::continuation_section(&seen[1]);
    assert!(prompt.contains("他の job の終了を待たず"));
    assert!(prompt.contains("qstat -x"));
    let events = store.events_for(task.id).unwrap();
    assert_eq!(consecutive_continuations(&events), 0);
    assert_eq!(task_ops::derive::no_progress_streak(&events, None), 0);
}

/// Invariant: a failure wakes the task once. The continuation may wait again on the very same
/// jobs, including the inspected failure; later polls must not start a run per poll_secs, and
/// the re-wait resumes as `satisfied` once the remaining jobs finish. The partial-failure test
/// above re-waits without the failed job, so it cannot detect a wake storm on a kept failure.
#[tokio::test]
async fn rewaiting_with_an_inspected_failure_does_not_wake_again_until_the_rest_finish() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut d, task, adapter, _) = setup(
        dir.path(),
        vec![
            wait_terminal(&["1", "2", "3"], None),
            wait_terminal(&["1", "2", "3"], None),
        ],
        vec![],
    );
    let failed = qstat(&[("1", "F", Some(-14)), ("2", "Q", None), ("3", "R", None)]);
    let script: PollScript = Arc::new(StdMutex::new(VecDeque::from([failed])));
    let polls = Arc::new(StdMutex::new(Vec::new()));
    d.set_cluster_job_poller(fake_poller(script.clone(), polls.clone()));
    let id = task.id;
    tick_until(&mut d, |_| {
        let waits = store.cluster_job_waits_for_task(id).unwrap();
        waits.len() == 2 && (waits[1].last_polled_at.is_some() || waits[1].finished_at.is_some())
    })
    .await;
    settle_polls(&mut d).await;
    assert_eq!(
        store.cluster_job_waits_for_task(id).unwrap()[1].state,
        ClusterJobWaitState::Waiting,
        "the kept failure woke the task again"
    );
    assert_eq!(adapter.seen.lock().unwrap().len(), 2);
    assert_eq!(
        adapter.seen.lock().unwrap()[1]
            .continuation
            .as_ref()
            .and_then(|c| c.cluster_jobs.as_ref())
            .map(|j| j.state.clone())
            .as_deref(),
        Some("job_failed")
    );
    assert_eq!(
        store.cluster_job_waits_for_task(id).unwrap()[1].jobs,
        ["1", "2", "3"]
    );
    // The same [1(F), 2(Q), 3(R)] is polled again and again: no wake, no new run.
    for _ in 0..3 {
        let before = polls.lock().unwrap().len();
        advance(&d, 31);
        tick_until(&mut d, |d| {
            polls.lock().unwrap().len() == before + 1 && d.cluster.job_polls_in_flight() == 0
        })
        .await;
        let waits = store.cluster_job_waits_for_task(id).unwrap();
        assert_eq!(waits[1].state, ClusterJobWaitState::Waiting);
        assert_eq!(waits[1].last_status[0].exit_status, Some(-14));
        assert_eq!(
            finished_count(&store, id),
            1,
            "only the first failure woke the task"
        );
        assert_eq!(store.get(id).unwrap().unwrap().status, Status::Blocked);
    }
    assert_eq!(adapter.seen.lock().unwrap().len(), 2);
    // The remaining jobs finish: the re-wait resumes as satisfied (unchanged rule).
    script.lock().unwrap().push_back(qstat(&[
        ("1", "F", Some(-14)),
        ("2", "F", Some(0)),
        ("3", "F", Some(0)),
    ]));
    advance(&d, 31);
    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Done
    })
    .await;
    let waits = store.cluster_job_waits_for_task(id).unwrap();
    assert_eq!(waits[1].state, ClusterJobWaitState::Satisfied);
    let seen = adapter.seen.lock().unwrap();
    assert_eq!(seen.len(), 3);
    let jobs = seen[2]
        .continuation
        .as_ref()
        .and_then(|c| c.cluster_jobs.as_ref())
        .expect("cluster job results");
    assert_eq!(jobs.state, "satisfied");
    assert!(jobs.jobs[0].contains("Exit_status -14"), "{jobs:?}");
    drop(seen);
    let events = store.events_for(id).unwrap();
    assert_eq!(consecutive_continuations(&events), 0);
    assert_eq!(task_ops::derive::no_progress_streak(&events, None), 0);
}

/// Queue wakeup must carry scheduling evidence and survive a re-wait without storms.
#[tokio::test]
async fn queued_job_wakes_once_across_rewait_with_scheduling_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let mut output = qstat(&[("1", "Q", None), ("2", "R", None)]);
    output.stdout = output.stdout.replacen("    queue = regular", "    Resource_List.select = 1:host=a15\n\t:ncpus=32\n    Resource_List.place = scatter\n    comment = Not Running: Insufficient amount of resource\n    estimated.start_time = Thu Nov 12 14:34:00 2026\n    queue = regular", 1);
    let (store, mut d, task, adapter, _) = setup(
        dir.path(),
        vec![
            wait_terminal(&["1", "2"], None),
            wait_terminal(&["1", "2"], None),
        ],
        vec![
            output.clone(),
            task_worker::RemoteCommandOutput {
                stdout: output.stdout.replacen("job_state = Q", "job_state = H", 1),
                ..output
            },
        ],
    );
    d.config
        .clusters
        .get_mut("sirius")
        .unwrap()
        .job_wait
        .queued_wake_secs = 60;
    tick_until(&mut d, |_| {
        store
            .cluster_job_waits_for_task(task.id)
            .unwrap()
            .first()
            .is_some_and(|w| w.last_status.len() == 2)
    })
    .await;
    // Recreate the dispatcher: queue timing must come from SQLite, not its memory.
    let clock = d.test_hooks.now.clone();
    let poller = d.cluster.job_poller().unwrap();
    d = dispatcher_with_test_clock(store.clone(), adapter.clone(), 1, true);
    d.test_hooks.now = clock;
    d.config.clusters.insert(
        "sirius".into(),
        cluster(task_core::cluster_job::ClusterJobWaitLimits {
            poll_secs: 30,
            max_wait_secs: 3600,
            queued_wake_secs: 60,
            poll_failure_wake_secs: task_core::cluster_job::default_poll_failure_wake_secs(),
        }),
    );
    d.cluster()
        .set_cluster_liveness_probe(Arc::new(|_: &[String], _: &str| true));
    d.set_cluster_job_poller(poller);
    advance(&d, 59);
    d.tick().unwrap();
    settle_polls(&mut d).await;
    assert_eq!(adapter.seen.lock().unwrap().len(), 1);
    advance(&d, 31);
    tick_until(&mut d, |_| {
        store.cluster_job_waits_for_task(task.id).unwrap().len() == 2
    })
    .await;
    {
        let seen = adapter.seen.lock().unwrap();
        let jobs = seen[1]
            .continuation
            .as_ref()
            .unwrap()
            .cluster_jobs
            .as_ref()
            .unwrap();
        assert_eq!(jobs.state, "queue_stalled");
        assert!(jobs.jobs[0].contains("1:host=a15:ncpus=32"));
        assert!(jobs.jobs[0].contains("Resource_List.place = scatter"));
        assert!(jobs.jobs[0].contains("Not Running: Insufficient"));
        assert!(jobs.jobs[0].contains("estimated.start_time"));
        assert!(jobs.jobs[1].contains("R"));
    }
    settle_polls(&mut d).await;
    advance(&d, 120);
    d.tick().unwrap();
    settle_polls(&mut d).await;
    assert_eq!(adapter.seen.lock().unwrap().len(), 2);
    assert_eq!(
        store.cluster_job_waits_for_task(task.id).unwrap()[1].state,
        ClusterJobWaitState::Waiting
    );
    let events = store.events_for(task.id).unwrap();
    assert_eq!(consecutive_continuations(&events), 0);
    assert_eq!(task_ops::derive::no_progress_streak(&events, None), 0);
}

/// v2 and v3 must wake the waiting unit, carrying all jobs through the real run context.
#[tokio::test]
async fn partial_failure_resumes_v2_and_v3_work_units() {
    let mut v2: serde_json::Value =
        serde_json::from_str(&plan_json(vec![v2_wu("a", "s1", &[])])).unwrap();
    v2["schema"] = task_core::EXECUTION_PLAN_SCHEMA_V2.into();
    v2["phases"] = serde_json::json!([{"key": "s1", "kind": "implement", "title": "s1"}]);
    for plan in [
        v2.to_string(),
        v3_plan(vec![stage("s1", false)], vec![leaf("a", "s1", &[])]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
        let root = compound_task(dir.path());
        store.create_task(&root, vec![]).unwrap();
        let adapter = Arc::new(TreeWaitAdapter {
            wait_jobs: vec!["1".into(), "2".into(), "3".into()],
            plan: StdMutex::new(Some(plan)),
            waited: std::sync::atomic::AtomicBool::new(false),
            seen: Arc::new(StdMutex::new(Vec::new())),
        });
        let mut d = tree_dispatcher(&store, adapter.clone());
        d.cluster()
            .set_cluster_liveness_probe(Arc::new(|_: &[String], _: &str| true));
        d.config
            .clusters
            .insert("sirius".into(), cluster(Default::default()));
        d.set_cluster_job_poller(fake_poller(
            Arc::new(StdMutex::new(VecDeque::from(vec![qstat(&[
                ("1", "F", Some(1)),
                ("2", "Q", None),
                ("3", "R", None),
            ])]))),
            Arc::new(StdMutex::new(Vec::new())),
        ));
        tick_until(&mut d, |_| {
            adapter.seen.lock().unwrap().iter().any(|c| {
                c.continuation
                    .as_ref()
                    .and_then(|c| c.cluster_jobs.as_ref())
                    .is_some_and(|j| j.state == "job_failed")
            })
        })
        .await;
        let seen = adapter.seen.lock().unwrap();
        let context = seen
            .iter()
            .find(|c| {
                c.continuation
                    .as_ref()
                    .and_then(|c| c.cluster_jobs.as_ref())
                    .is_some_and(|j| j.state == "job_failed")
            })
            .unwrap();
        let jobs = context
            .continuation
            .as_ref()
            .unwrap()
            .cluster_jobs
            .as_ref()
            .unwrap();
        assert_eq!(jobs.jobs.len(), 3);
        assert!(jobs.jobs[0].contains("Exit_status 1"));
        assert!(jobs.jobs[1].contains("Q"));
        assert!(jobs.jobs[2].contains("R"));
        let prompt = task_worker::preamble::continuation_section(context);
        assert!(prompt.contains("他の job の終了を待たず"));
        let units = store.work_units_for(root.id).unwrap();
        let waiting_unit = unit(&units, "a");
        assert_eq!(waiting_unit.continuations, 0);
        assert_eq!(
            task_ops::derive::no_progress_streak(
                &store.events_for(root.id).unwrap(),
                Some(&waiting_unit.id)
            ),
            0
        );
        drop(seen);
        assert_replay_is_clean(&store);
    }
}

// ---- ADR 2026-11-21-cluster-job-wait-worker-decisions: wait で終わった run の決定の要求（cluster_wait_decisions_*） ----

/// planner run には計画を書く。worker の run は key（WU の key、子 task なら題名の `Child ` の後）が `waiter` の最初の
/// run だけ、`result.json` に `decisions` を書いてクラスタ job の wait（job 42634）で終わる。他の run は `Done`。
pub(super) struct WaitDecisionAdapter {
    waiter: String,
    decisions: serde_json::Value,
    plan: StdMutex<Option<String>>,
    waited: std::sync::atomic::AtomicBool,
    seen: StdMutex<Vec<(String, task_worker::RunContext)>>,
}

impl WaitDecisionAdapter {
    pub(super) fn new(plan: String, waiter: &str, needed_before: &str) -> Self {
        WaitDecisionAdapter {
            waiter: waiter.to_string(),
            decisions: serde_json::json!([{
                "key": "vault",
                "question": "question vault",
                "options": [{"key": "org-vault", "label": "org vault"}, {"key": "manual", "label": "manual entry"}],
                "recommended": "org-vault",
                "cost_of_reversal": "medium",
                "needed_before": [needed_before],
            }]),
            plan: StdMutex::new(Some(plan)),
            waited: std::sync::atomic::AtomicBool::new(false),
            seen: StdMutex::new(Vec::new()),
        }
    }

    /// `key` の run の文脈（古い順）。
    pub(super) fn runs_of(&self, key: &str) -> Vec<task_worker::RunContext> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, c)| c.clone())
            .collect()
    }
}

#[async_trait]
impl WorkerAdapter for WaitDecisionAdapter {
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
        std::fs::create_dir_all(&req.artifacts_dir).ok();
        if req.context.execution_planner.is_some() {
            if let Some(json) = self.plan.lock().unwrap().take() {
                std::fs::write(req.artifacts_dir.join("execution-plan.json"), json).unwrap();
            }
            return Ok(RunOutcome {
                terminal: Terminal::Done {
                    summary: "planned".into(),
                    evidence: vec![],
                    usage: None,
                },
                exit_code: Some(0),
            });
        }
        let key = match &req.context.work_unit {
            Some(w) => w.key.clone(),
            None => req
                .task
                .title
                .strip_prefix("Child ")
                .unwrap_or("atomic")
                .to_string(),
        };
        self.seen
            .lock()
            .unwrap()
            .push((key.clone(), req.context.clone()));
        if key == self.waiter && !self.waited.swap(true, std::sync::atomic::Ordering::SeqCst) {
            let result = serde_json::json!({"decisions": self.decisions});
            std::fs::write(req.artifacts_dir.join("result.json"), result.to_string()).unwrap();
            return Ok(RunOutcome {
                terminal: wait_terminal(&["42634"], None),
                exit_code: Some(0),
            });
        }
        std::fs::write(
            req.artifacts_dir.join("result.json"),
            serde_json::json!({"summary": "ok", "evidence": []}).to_string(),
        )
        .unwrap();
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

fn wait_decision_setup<A: WorkerAdapter + 'static>(
    dir: &std::path::Path,
    adapter: &Arc<A>,
) -> (Arc<SqliteStore>, Dispatcher, TaskId) {
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = compound_task(dir);
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let mut d = tree_dispatcher(&store, adapter.clone());
    d.cluster()
        .set_cluster_liveness_probe(Arc::new(|_: &[String], _: &str| true));
    d.config.clusters.insert(
        "sirius".into(),
        cluster(task_core::cluster_job::ClusterJobWaitLimits::new(30, 7200)),
    );
    (store, d, root_id)
}

/// 決定 `vault` の行（open・origin worker・`needed_before`）と、それが受信箱の未回答の決定に出ること。
fn assert_open_worker_decision(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    raised_on: TaskId,
    needed_before: &str,
) -> task_core::DecisionRow {
    let rows = store.decisions_list(Some(root_id)).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
        vec!["vault"],
        "{rows:?}"
    );
    let row = rows[0].clone();
    assert_eq!(row.status, task_core::DecisionStatus::Open);
    assert_eq!(row.task_id, raised_on);
    assert_eq!(row.needed_before, vec![needed_before.to_string()]);
    assert_eq!(
        row.request.raised_by.origin,
        task_core::DecisionOrigin::Worker
    );
    let inbox = task_ops::decision::open_rows(store.as_ref()).unwrap();
    assert_eq!(
        inbox.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec![row.id.as_str()]
    );
    row
}

/// 決定を待つ task は `ready` のまま残るので `run_until_idle` は idle にならない。`n` 回の tick のどれも run を起こさない
/// こと（出来事待ち。止めが外れていれば最初の tick が run を起こし `dispatched` が 1 になる）。
async fn assert_ticks_dispatch_nothing(d: &mut Dispatcher, n: usize) {
    for _ in 0..n {
        let report = d.tick().unwrap();
        assert_eq!((report.dispatched, report.in_flight), (0, 0), "{report:?}");
        tokio::task::yield_now().await;
    }
}

pub(super) fn answer_vault(
    store: &Arc<SqliteStore>,
    id: &str,
) -> task_ops::decision::DecisionOutcome {
    task_ops::decision::answer(
        store.as_ref(),
        id,
        Some("org-vault"),
        None,
        "human",
        OffsetDateTime::now_utc(),
    )
    .unwrap_or_else(|e| panic!("answer {id}: {e}"))
}

fn unit_state(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
) -> (
    task_core::WorkUnitStatus,
    Option<task_core::WorkUnitBlockedReason>,
) {
    let units = store.work_units_for(root_id).unwrap();
    units
        .iter()
        .find(|u| u.key == key)
        .map_or((task_core::WorkUnitStatus::Pending, None), |u| {
            (u.status, u.blocked_reason)
        })
}

/// leaf `a` の最初の run が `needed_before: [a]` の決定を書いて wait で終わり、b が done になって止まるまで回す。
/// 決定の行・受信箱の項目ができ、a は `blocked(cluster_jobs)` のまま（wait の行は `waiting`）。wait の id と決定の行。
async fn park_leaf_with_decision(
    d: &mut Dispatcher,
    store: &Arc<SqliteStore>,
    root_id: TaskId,
) -> (String, task_core::DecisionRow) {
    tick_until(d, |_| {
        unit_state(store, root_id, "a")
            == (
                task_core::WorkUnitStatus::Blocked,
                Some(task_core::WorkUnitBlockedReason::ClusterJobs),
            )
            && unit_state(store, root_id, "b").0 == task_core::WorkUnitStatus::Done
    })
    .await;
    let row = assert_open_worker_decision(store, root_id, root_id, "a");
    let waits = store.cluster_job_waits_for_task(root_id).unwrap();
    assert_eq!(waits.len(), 1, "{waits:?}");
    assert_eq!(waits[0].state, ClusterJobWaitState::Waiting);
    let events = store.events_for(root_id).unwrap();
    assert_eq!(unit_reasons(&events, "a"), vec!["dispatch", "cluster_jobs"]);
    assert!(events.iter().any(|(_, e)| matches!(
        e,
        Event::WorkerFinished { outcome, .. }
            if outcome.ends_with("。人の決定を待ちます（決定の要求 1 件。ADR-0079 D7）")
    )));
    (waits[0].wait_id.clone(), row)
}

/// 答えと job の終了が揃った後、a の続きの run（前置きに job の結果）を経て木が終わる。
async fn finish_leaf_as_a_continuation(
    d: &mut Dispatcher,
    store: &Arc<SqliteStore>,
    adapter: &WaitDecisionAdapter,
    root_id: TaskId,
) {
    tick_until(d, |_| {
        store.get(root_id).unwrap().unwrap().status == Status::Done
    })
    .await;
    let runs = adapter.runs_of("a");
    assert_eq!(
        runs.len(),
        2,
        "one run after both the job end and the answer"
    );
    let cont = runs[1]
        .continuation
        .clone()
        .expect("the run after the job end and the answer continues the wait");
    assert_eq!(cont.previous_end, "waiting(cluster_jobs)");
    assert_eq!(
        cont.cluster_jobs.expect("cluster job results").state,
        "satisfied"
    );
    assert_replay_is_clean(store);
}

/// ADR 2026-11-21-cluster-job-wait-worker-decisions D1・D2・D3（不変条件 I1〜I4）: 木の節点の leaf a の run が
/// `result.json` に `needed_before: [a]` の決定を書いてクラスタ job の wait で終わる。決定の行と受信箱の項目ができ、a は
/// `blocked(cluster_jobs)` のまま。job が先に終わると a は `needs_continuation` でなく `blocked(decision)` になり、tick を
/// 回しても走らない。答えると a は `needs_continuation` に戻り、続きの run（前置きに job の結果）の後に木が終わる。修正の
/// 前は wait の run の `decisions` を読まず（決定 0 件）、job の終了で a は `needs_continuation` になって答え無しに進んだ。
/// 既存の `a_leaf_unit_waits_alone_and_liveness_names_the_wait` は `decisions` を書かず、`tree_decisions.rs` の試験は
/// wait で終わらないので、これを検出できない。
#[tokio::test]
async fn cluster_wait_decisions_job_end_first_holds_the_leaf_until_the_answer() {
    let dir = tempfile::tempdir().unwrap();
    let plan = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("a", "s1", &[]), leaf("b", "s1", &[])],
    );
    let adapter = Arc::new(WaitDecisionAdapter::new(plan, "a", "a"));
    let (store, mut d, root_id) = wait_decision_setup(dir.path(), &adapter);
    let (wait_id, row) = park_leaf_with_decision(&mut d, &store, root_id).await;

    // job が先に終わる: wait は閉じ、a は答えを待つ（blocked(decision)）。
    let done = notice(&wait_id, "42634", "n1", ClusterJobState::Finished, Some(0));
    assert_eq!(d.apply_cluster_job_notice(&done).unwrap(), Notice::Finished);
    assert_eq!(
        store.cluster_job_wait_get(&wait_id).unwrap().unwrap().state,
        ClusterJobWaitState::Satisfied
    );
    assert_eq!(
        unit_state(&store, root_id, "a"),
        (
            task_core::WorkUnitStatus::Blocked,
            Some(task_core::WorkUnitBlockedReason::Decision)
        )
    );
    assert_ticks_dispatch_nothing(&mut d, 30).await;
    assert_eq!(
        adapter.runs_of("a").len(),
        1,
        "a does not run before the answer"
    );
    assert_eq!(
        unit_state(&store, root_id, "a").1,
        Some(task_core::WorkUnitBlockedReason::Decision)
    );
    assert_ne!(
        unit_state(&store, root_id, "integrate-s1").0,
        task_core::WorkUnitStatus::Done
    );
    assert_ne!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    assert_eq!(
        unit_reasons(&store.events_for(root_id).unwrap(), "a"),
        vec![
            "dispatch",
            "cluster_jobs",
            "cluster_jobs_finished",
            "decision"
        ]
    );

    // 答える: a は job の wait の続き（needs_continuation）に戻る。
    let outcome = answer_vault(&store, &row.id);
    assert_eq!(outcome.resumed, vec!["a".to_string()]);
    assert_eq!(
        unit_state(&store, root_id, "a"),
        (task_core::WorkUnitStatus::NeedsContinuation, None)
    );
    finish_leaf_as_a_continuation(&mut d, &store, &adapter, root_id).await;
}

/// ADR 2026-11-21-cluster-job-wait-worker-decisions D4（不変条件 I3・I4）: 同じ run で答えが先。答えは
/// `blocked(cluster_jobs)` の a を触らず（job の待ちの正本はそのまま）、job が終わると a は `needs_continuation` に
/// なって続きの run が走る。
#[tokio::test]
async fn cluster_wait_decisions_answer_first_resumes_on_the_job_end() {
    let dir = tempfile::tempdir().unwrap();
    let plan = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("a", "s1", &[]), leaf("b", "s1", &[])],
    );
    let adapter = Arc::new(WaitDecisionAdapter::new(plan, "a", "a"));
    let (store, mut d, root_id) = wait_decision_setup(dir.path(), &adapter);
    let (wait_id, row) = park_leaf_with_decision(&mut d, &store, root_id).await;

    let outcome = answer_vault(&store, &row.id);
    assert!(outcome.resumed.is_empty(), "{outcome:?}");
    assert_eq!(
        unit_state(&store, root_id, "a"),
        (
            task_core::WorkUnitStatus::Blocked,
            Some(task_core::WorkUnitBlockedReason::ClusterJobs)
        )
    );
    assert_ticks_dispatch_nothing(&mut d, 30).await;
    assert_eq!(adapter.runs_of("a").len(), 1, "a waits for the job");

    let done = notice(&wait_id, "42634", "n1", ClusterJobState::Finished, Some(0));
    assert_eq!(d.apply_cluster_job_notice(&done).unwrap(), Notice::Finished);
    assert_eq!(
        unit_state(&store, root_id, "a"),
        (task_core::WorkUnitStatus::NeedsContinuation, None)
    );
    assert_eq!(
        unit_reasons(&store.events_for(root_id).unwrap(), "a"),
        vec!["dispatch", "cluster_jobs", "cluster_jobs_finished"]
    );
    finish_leaf_as_a_continuation(&mut d, &store, &adapter, root_id).await;
}

/// ADR 2026-11-21-cluster-job-wait-worker-decisions D1・D5（不変条件 I1〜I3）: 木の子の atomic の節点 k の run が
/// `needed_before: [self]` の決定を書いてクラスタ job の wait で終わる。決定の行と受信箱の項目ができ、k は `blocked`
/// （wait）。`job_first` なら job の終了で k は `ready` に戻るが run は起きず、答えの後に走る。そうでなければ答えの後も
/// k は job の終了まで `blocked` のまま。どちらでも次の run は job の wait の続きで、k と root が終わる。修正の前は
/// `Waiting` の run の `decisions` を読まず、job の終了で k が答え無しに走った。
async fn atomic_node_waits_for_job_and_answer(job_first: bool) {
    let dir = tempfile::tempdir().unwrap();
    let plan = v3_plan(
        vec![stage("s1", false)],
        vec![super::tree::task_unit("k", "s1", &[], "true")],
    );
    let adapter = Arc::new(WaitDecisionAdapter::new(plan, "k", "self"));
    let (store, mut d, root_id) = wait_decision_setup(dir.path(), &adapter);
    let child_of = |store: &Arc<SqliteStore>| {
        store
            .children(root_id)
            .unwrap()
            .into_iter()
            .find(|c| c.title == "Child k")
    };
    tick_until(&mut d, |_| {
        child_of(&store).is_some_and(|c| {
            c.status == Status::Blocked
                && !store.cluster_job_waits_for_task(c.id).unwrap().is_empty()
        })
    })
    .await;
    let child = child_of(&store).unwrap();
    let row = assert_open_worker_decision(&store, root_id, child.id, "self");
    let wait_id = store.cluster_job_waits_for_task(child.id).unwrap()[0]
        .wait_id
        .clone();
    let done = notice(&wait_id, "42634", "n1", ClusterJobState::Finished, Some(0));
    if job_first {
        assert_eq!(d.apply_cluster_job_notice(&done).unwrap(), Notice::Finished);
        assert_eq!(store.get(child.id).unwrap().unwrap().status, Status::Ready);
        assert_ticks_dispatch_nothing(&mut d, 30).await;
        assert_eq!(
            adapter.runs_of("k").len(),
            1,
            "k does not run before the answer"
        );
        assert_eq!(store.get(child.id).unwrap().unwrap().status, Status::Ready);
        answer_vault(&store, &row.id);
    } else {
        answer_vault(&store, &row.id);
        assert_ticks_dispatch_nothing(&mut d, 30).await;
        assert_eq!(adapter.runs_of("k").len(), 1, "k waits for the job");
        assert_eq!(
            store.get(child.id).unwrap().unwrap().status,
            Status::Blocked
        );
        assert_eq!(d.apply_cluster_job_notice(&done).unwrap(), Notice::Finished);
    }
    tick_until(&mut d, |_| {
        store.get(root_id).unwrap().unwrap().status == Status::Done
    })
    .await;
    let runs = adapter.runs_of("k");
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
    assert!(
        runs[1].answers.iter().any(|a| a
            .question
            .starts_with(task_ops::decision::ANSWERED_QUESTION_PREFIX)),
        "{:?}",
        runs[1].answers
    );
}

#[tokio::test]
async fn cluster_wait_decisions_atomic_node_job_end_first() {
    atomic_node_waits_for_job_and_answer(true).await;
}

#[tokio::test]
async fn cluster_wait_decisions_atomic_node_answer_first() {
    atomic_node_waits_for_job_and_answer(false).await;
}

/// ADR 2026-11-24-cluster-job-wait-nqsv: NEC NQSV（Pegasus）の wait。
///
/// 不変条件: NQSV の wait の poll は非ログインの ssh でも qstat を見つける形（`bash -lc` の中で env・setup・`qstat -f`）
/// で流し、Q・R の request では解けず、`Batch Request: <id> does not exist on nqsv.`（2026-11-24 に Pegasus で取った
/// 出力）で `satisfied` になって continuation の run に戻る。既存の試験は PBS（`qstat -xf`）の出力しか流さないので、
/// NQSV の poll の形と終わり方の読み方の誤り（本番で 3 件の wait が期限切れでしか解けなかった）を検出できない。
///
/// ADR 2026-11-25-cluster-scheduler-from-config D1: scheduler は申告に無く、クラスタの設定（`ClusterSpec.scheduler
/// = nqsv`）で決まる。申告（`wait_terminal`）は scheduler を持たないので、行の `scheduler` と poll の script が
/// NQSV になるのは設定から来たときだけ（修正を外して申告の既定の `pbs` に戻すと、行は `pbs` で `qstat -xf` を流す）。
#[tokio::test]
async fn an_nqsv_wait_polls_in_a_login_shell_and_resumes_when_the_request_no_longer_exists() {
    let dir = tempfile::tempdir().unwrap();
    let Terminal::Waiting {
        request,
        checkpoint,
        usage,
    } = wait_terminal(&["315477"], None)
    else {
        unreachable!("wait_terminal builds a wait")
    };
    let nqsv = |stdout: &str| task_worker::RemoteCommandOutput {
        exit: Some(0),
        stdout: stdout.to_string(),
        stderr: String::new(),
    };
    let (store, mut d, task, adapter, polls) = setup(
        dir.path(),
        vec![Terminal::Waiting {
            request,
            checkpoint,
            usage,
        }],
        vec![
            // 合成（Q・R の `qstat -f` の書式は実機で未取得。ADR D4 の想定の形）。
            nqsv(
                "Request ID: 315477.nqsv\n    Request Name: pilot-run.sh\n    Current State: QUE\n",
            ),
            nqsv(
                "Request ID: 315477.nqsv\n    Request Name: pilot-run.sh\n    Current State: RUNNING\n",
            ),
            // 実機の出力（stdout、exit 0）。
            nqsv("Batch Request: 315477.nqsv does not exist on nqsv.\n"),
        ],
    );
    d.config
        .clusters
        .get_mut("sirius")
        .expect("setup configures the cluster")
        .scheduler = Some(task_core::cluster_job::ClusterScheduler::Nqsv);
    let id = task.id;
    tick_until(&mut d, |_| {
        store
            .events_for(id)
            .unwrap()
            .iter()
            .any(|(_, e)| matches!(e, Event::ClusterJobWaitPolled { .. }))
    })
    .await;
    settle_polls(&mut d).await;
    assert_eq!(
        polls.lock().unwrap()[0].script,
        "bash -lc '{ module load openpbs; } && qstat -f 315477'"
    );
    let waits = store.cluster_job_waits_for_task(id).unwrap();
    assert_eq!(
        waits[0].scheduler,
        task_core::cluster_job::ClusterScheduler::Nqsv
    );
    assert_eq!(waits[0].state, ClusterJobWaitState::Waiting);
    assert_eq!(waits[0].last_status[0].state, ClusterJobState::Queued);
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Blocked);

    // R の間も解けない。
    advance(&d, 31);
    tick_until(&mut d, |d| {
        polls.lock().unwrap().len() == 2 && d.cluster.job_polls_in_flight() == 0
    })
    .await;
    let waits = store.cluster_job_waits_for_task(id).unwrap();
    assert_eq!(waits[0].state, ClusterJobWaitState::Waiting);
    assert_eq!(waits[0].last_status[0].state, ClusterJobState::Running);
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Blocked);

    // request が消えた: satisfied → continuation の run → done。
    advance(&d, 31);
    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Done
    })
    .await;
    let waits = store.cluster_job_waits_for_task(id).unwrap();
    assert_eq!(waits[0].state, ClusterJobWaitState::Satisfied);
    assert_eq!(waits[0].last_status[0].state, ClusterJobState::Gone);
    let seen = adapter.seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    let jobs = seen[1]
        .continuation
        .clone()
        .expect("the resumed run is a continuation")
        .cluster_jobs
        .expect("cluster job results");
    assert_eq!(jobs.scheduler, "nqsv");
    assert_eq!(jobs.state, "satisfied");
    assert!(jobs.jobs[0].starts_with("315477: "), "{jobs:?}");
    let preamble = task_worker::preamble::continuation_section(&seen[1]);
    assert!(preamble.contains("does not exist"), "{preamble}");
    drop(seen);
    assert_replay_is_clean(&store);
}

/// 2026-11-25 の事象の poll の出力（Pegasus の非ログインのシェルに PBS の `qstat -xf` を流したとき）。
fn qstat_not_found() -> task_worker::RemoteCommandOutput {
    task_worker::RemoteCommandOutput {
        exit: Some(127),
        stdout: String::new(),
        stderr: "bash: 行 1: qstat: コマンドが見つかりません\n".into(),
    }
}

fn setup_poll_failure_wake(
    dir: &std::path::Path,
    polls: Vec<task_worker::RemoteCommandOutput>,
) -> Setup {
    let (store, mut d, task, adapter, seen) =
        setup(dir, vec![wait_terminal(&["318985", "318986"], None)], polls);
    let mut limits = task_core::cluster_job::ClusterJobWaitLimits::new(30, 3600);
    limits.poll_failure_wake_secs = 90;
    d.config.clusters.insert("sirius".into(), cluster(limits));
    (store, d, task, adapter, seen)
}

/// `n` 回目の poll を起こして結果を拾い終えるまで進める（注入時計を `poll_secs` + 1 秒進める）。
async fn poll_number(
    d: &mut Dispatcher,
    polls: &Arc<StdMutex<Vec<ClusterJobPollRequest>>>,
    n: usize,
) {
    if n > 1 {
        advance(d, 31);
    }
    tick_until(d, |d| {
        polls.lock().unwrap().len() == n && d.cluster.job_polls_in_flight() == 0
    })
    .await;
}

/// ADR 2026-11-25-cluster-scheduler-from-config D4。
///
/// 不変条件: poll が job の状態を返さない失敗（exit 127・stderr だけ）を続けると、最初の失敗から
/// `poll_failure_wake_secs` 経った失敗の poll で wait は `satisfied`（detail `poll_failed`）になり、続きの run が
/// 起きて前置きに失敗の要約が出る。それより前は `waiting` のままで、失敗の連続の時刻は `last_status` に残る。
/// 既存の試験は poll の失敗を「次の poll で再試行」としか見ておらず、期限まで黙って待つ形を検出できない。
#[tokio::test]
async fn polls_that_keep_failing_wake_the_run_after_poll_failure_wake_secs() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut d, task, adapter, polls) =
        setup_poll_failure_wake(dir.path(), vec![qstat_not_found()]);
    let id = task.id;
    // 1 回目（t0）〜 3 回目（t0 + 62 秒）: 閾値 90 秒の前なので待ち続ける。
    for n in 1..=3 {
        poll_number(&mut d, &polls, n).await;
        let waits = store.cluster_job_waits_for_task(id).unwrap();
        assert_eq!(waits[0].state, ClusterJobWaitState::Waiting, "poll {n}");
        let failure = waits[0].last_status[0]
            .poll_failure
            .clone()
            .expect("the failed poll is recorded");
        assert!(failure.error.starts_with("exit 127: "), "{failure:?}");
        assert!(failure.error.contains("qstat"), "{failure:?}");
        assert_eq!(store.get(id).unwrap().unwrap().status, Status::Blocked);
    }
    // 4 回目（t0 + 93 秒）: 閾値を超えた失敗 → satisfied（poll_failed）→ 続きの run → done。
    advance(&d, 31);
    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Done
    })
    .await;
    let waits = store.cluster_job_waits_for_task(id).unwrap();
    assert_eq!(waits[0].state, ClusterJobWaitState::Satisfied);
    let events = store.events_for(id).unwrap();
    assert!(
        events.iter().any(|(_, e)| matches!(
            e,
            Event::ClusterJobWaitFinished { state: ClusterJobWaitState::Satisfied, detail, .. }
                if detail == task_core::cluster_job::WAKE_POLL_FAILED
        )),
        "{events:?}"
    );
    assert_eq!(polls.lock().unwrap().len(), 4);
    let seen = adapter.seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    let jobs = seen[1]
        .continuation
        .clone()
        .expect("the resumed run is a continuation")
        .cluster_jobs
        .expect("cluster job results");
    assert_eq!(jobs.state, "poll_failed");
    assert!(
        jobs.jobs[0].contains("celeris poll failing since"),
        "{jobs:?}"
    );
    let preamble = task_worker::preamble::continuation_section(&seen[1]);
    assert!(
        preamble.contains("poll が job の状態を返さない失敗を続けたため再開しました"),
        "{preamble}"
    );
    assert!(preamble.contains("exit 127"), "{preamble}");
    drop(seen);
    assert_replay_is_clean(&store);
}

/// ADR 2026-11-25-cluster-scheduler-from-config D4「Q・R の間に早く起こさない」。
///
/// 不変条件: job の状態（R・Q）を返す poll は失敗に数えず、閾値（90 秒）を超えて R を返し続けても起きない。
/// 失敗の間に Q を返す poll が挟まると連続が切れ、最初の失敗から閾値を超えても、切れた後の失敗が閾値に
/// 届くまでは起きない。上の試験だけでは、連続でない失敗を足し合わせて早く起こす形を検出できない。
#[tokio::test]
async fn polls_that_report_q_or_r_never_count_towards_the_poll_failure_wake() {
    let dir = tempfile::tempdir().unwrap();
    let running = qstat(&[("318985", "R", None), ("318986", "R", None)]);
    let queued = qstat(&[("318985", "Q", None), ("318986", "R", None)]);
    let (store, mut d, task, _adapter, polls) = setup_poll_failure_wake(
        dir.path(),
        vec![
            running.clone(),   // t0
            running.clone(),   // +31
            running.clone(),   // +62
            running,           // +93（R が閾値を超えて続いても起きない）
            qstat_not_found(), // +124 失敗の連続の始まり
            qstat_not_found(), // +155
            queued,            // +186 Q を読めた: 連続が切れる
            qstat_not_found(), // +217 新しい連続の始まり（+124 から 93 秒）
            qstat_not_found(), // +248
            qstat_not_found(), // +279
        ],
    );
    let id = task.id;
    for n in 1..=10 {
        poll_number(&mut d, &polls, n).await;
        let waits = store.cluster_job_waits_for_task(id).unwrap();
        assert_eq!(waits[0].state, ClusterJobWaitState::Waiting, "poll {n}");
        assert_eq!(
            store.get(id).unwrap().unwrap().status,
            Status::Blocked,
            "poll {n}"
        );
        let failure = waits[0].last_status[0].poll_failure.clone();
        match n {
            1..=4 | 7 => assert!(failure.is_none(), "poll {n}: {failure:?}"),
            _ => assert!(failure.is_some(), "poll {n}"),
        }
        if n == 7 {
            assert_eq!(waits[0].last_status[0].state, ClusterJobState::Queued);
        }
        if n >= 8 {
            // 失敗の poll は前の観測（Q）を消さない。
            assert_eq!(waits[0].last_status[0].state, ClusterJobState::Queued);
        }
    }
    // 11 回目（+310、新しい連続の始まりの +217 から 93 秒）で初めて起きる。
    advance(&d, 31);
    tick_until(&mut d, |_| {
        store.get(id).unwrap().unwrap().status == Status::Done
    })
    .await;
    assert_eq!(polls.lock().unwrap().len(), 11);
    let waits = store.cluster_job_waits_for_task(id).unwrap();
    assert_eq!(waits[0].state, ClusterJobWaitState::Satisfied);
    assert_replay_is_clean(&store);
}

// ---- ADR-0079 付記（2026-12-10）6. (a): クラスタ job の終了の止めを通常の遷移の後の止めにする（needed_before_hold_cluster_job_*） ----

/// unit `key` の遷移（`from`・`to`・理由）のうち、`seq` が `after` より後のもの。
fn unit_transitions_after(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
    after: u64,
) -> Vec<(task_core::WorkUnitStatus, task_core::WorkUnitStatus, String)> {
    store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .filter(|(seq, _)| *seq > after)
        .filter_map(|(_, e)| match e {
            Event::WorkUnitTransitioned {
                key: k,
                from,
                to,
                reason,
                ..
            } if k == key => Some((from, to, reason)),
            _ => None,
        })
        .collect()
}

/// 節点の最後の event の `seq`。
fn last_seq(store: &Arc<SqliteStore>, root_id: TaskId) -> u64 {
    store
        .events_for(root_id)
        .unwrap()
        .last()
        .map_or(0, |(seq, _)| *seq)
}

/// ADR-0079 付記（2026-12-10）6. (a): v3 の leaf a の run が `needed_before: [a]` の決定を書いてクラスタ job の wait で終わる
/// （a は `blocked(cluster_jobs)`、決定は open）。job が終わると、a の遷移は通常の再開の遷移
/// （`blocked` → `needs_continuation`、理由 `cluster_jobs_finished`）の後に止めの遷移（`needs_continuation` → `blocked`、
/// 理由 `decision`）が同じ書き込みで並び、a は `blocked(decision)` で走らない。答えると、解放は最後の止めの遷移の `from`
/// （`needs_continuation`）だけで a を `needs_continuation` に戻し、続きの run（前置きに job の結果）の後に木が終わる。
///
/// 守る不変条件: クラスタ job の終了の止めは、回答の再開（付記 2026-12-09 4.）と同じ「通常の遷移 → 止めの遷移」の形で書く。
/// 止めの遷移の `from` が `needs_continuation` なので、解放は `decision::release_rows` が `from` の規則だけで
/// job の wait の続きに戻す（最後の run の状態は見ない）。replay は DB の行と一致する。
///
/// 既存の試験で検出できない理由: `cluster_wait_decisions_job_end_first_holds_the_leaf_until_the_answer` は a の遷移の理由の
/// 列と答えの後の状態だけを見る。この試験は遷移の `from`・`to` の並びを見るので、止めの遷移の `from` が `blocked` の形に戻ると落ちる。
#[tokio::test]
async fn needed_before_hold_cluster_job_end() {
    let dir = tempfile::tempdir().unwrap();
    let plan = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("a", "s1", &[]), leaf("b", "s1", &[])],
    );
    let adapter = Arc::new(WaitDecisionAdapter::new(plan, "a", "a"));
    let (store, mut d, root_id) = wait_decision_setup(dir.path(), &adapter);
    let (wait_id, row) = park_leaf_with_decision(&mut d, &store, root_id).await;
    let before = last_seq(&store, root_id);

    // job の終了: 通常の遷移（blocked → needs_continuation）の後に、同じ書き込みで止めの遷移（needs_continuation → blocked）。
    let done = notice(&wait_id, "42634", "n1", ClusterJobState::Finished, Some(0));
    assert_eq!(d.apply_cluster_job_notice(&done).unwrap(), Notice::Finished);
    assert_eq!(
        store.cluster_job_wait_get(&wait_id).unwrap().unwrap().state,
        ClusterJobWaitState::Satisfied
    );
    assert_eq!(
        unit_transitions_after(&store, root_id, "a", before),
        vec![
            (
                task_core::WorkUnitStatus::Blocked,
                task_core::WorkUnitStatus::NeedsContinuation,
                "cluster_jobs_finished".to_string()
            ),
            (
                task_core::WorkUnitStatus::NeedsContinuation,
                task_core::WorkUnitStatus::Blocked,
                task_ops::decision::hold::HOLD_REASON.to_string()
            ),
        ],
        "a: the job end writes the normal resume and then the hold"
    );
    assert_eq!(
        unit_state(&store, root_id, "a"),
        (
            task_core::WorkUnitStatus::Blocked,
            Some(task_core::WorkUnitBlockedReason::Decision)
        )
    );
    assert_ticks_dispatch_nothing(&mut d, 30).await;
    assert_eq!(
        adapter.runs_of("a").len(),
        1,
        "a does not run before the answer"
    );

    // 答える: 最後の止めの遷移の from（needs_continuation）に戻る。
    let answered = last_seq(&store, root_id);
    let outcome = answer_vault(&store, &row.id);
    assert_eq!(outcome.resumed, vec!["a".to_string()]);
    assert_eq!(
        unit_state(&store, root_id, "a"),
        (task_core::WorkUnitStatus::NeedsContinuation, None)
    );
    assert_eq!(
        unit_transitions_after(&store, root_id, "a", answered)
            .into_iter()
            .map(|(from, to, _)| (from, to))
            .collect::<Vec<_>>(),
        vec![(
            task_core::WorkUnitStatus::Blocked,
            task_core::WorkUnitStatus::NeedsContinuation
        )]
    );
    finish_leaf_as_a_continuation(&mut d, &store, &adapter, root_id).await;
}

/// 節点 `node_id` に人の決定 `vault`（`needed_before: [target]`）を commit する（`hold::write_raised`）。API の採用・replan と
/// 同じく、決定の行と、それが指す `pending`・`ready`・`needs_continuation` の unit の止めを 1 つの transaction で書く。raiser は
/// 空の key（どの unit とも一致しない）。`None` は atomic の run の決定とみなされ unit を止めないので使わない。`blocked(*)` の
/// unit はこの時点では止めない（付記 2026-12-09 1.。そこから戻る時点で止める）。
fn commit_vault_decision(store: &Arc<SqliteStore>, node_id: TaskId, target: &str) -> String {
    let node = store.get(node_id).unwrap().unwrap();
    let spec: task_core::decision::DecisionSpec = serde_json::from_value(serde_json::json!({
        "key": "vault",
        "question": "question vault",
        "options": [{"key": "org-vault", "label": "org vault"}, {"key": "manual", "label": "manual entry"}],
        "recommended": "org-vault",
        "cost_of_reversal": "medium",
        "needed_before": [target],
    }))
    .unwrap();
    let request = task_core::decision::request_from_spec(
        &spec,
        task_ops::tree::decision_path(store.as_ref(), &node).unwrap(),
        task_core::DecisionRaisedBy {
            task_id: node_id,
            run_id: None,
            origin: task_core::DecisionOrigin::Human,
        },
    );
    let id = request.id.clone();
    task_ops::decision::hold::write_raised(
        store.as_ref(),
        node_id,
        vec![Event::DecisionRequested {
            decision: Box::new(request),
        }],
        Some(""),
        "api-thread",
    )
    .unwrap();
    id
}

/// 本番の DB に残りうる旧い形の行（`blocked(decision)` で、最後の止めの遷移の `from` が `blocked`、最後の run が `Waiting`）を数える
/// 読み取り専用の SQL。付記（2026-12-10）6. の後は書かれない形で、`decision::release_rows` は `from` が `blocked` の止めを
/// `needs_continuation` に戻さない。運用者が昇格の前に流す（進捗 `fold.md` の「本番への移行」に同じ文を書く）。
const LEGACY_JOB_HOLD_SQL: &str = "\
SELECT w.task_id, w.key
FROM work_units w
WHERE w.status = 'blocked' AND w.blocked_reason = 'decision'
  AND (SELECT json_extract(e.json, '$.from') FROM events e
       WHERE e.task_id = w.task_id
         AND json_extract(e.json, '$.type') = 'work_unit_transitioned'
         AND json_extract(e.json, '$.work_unit_id') = w.id
         AND json_extract(e.json, '$.to') = 'blocked'
       ORDER BY e.id DESC LIMIT 1) = 'blocked'
  AND (SELECT r.status FROM runs r WHERE r.work_unit_id = w.id
       ORDER BY r.started_at DESC, r.seq DESC LIMIT 1) = 'waiting'";

fn legacy_job_hold_rows(store: &Arc<SqliteStore>) -> Vec<(String, String)> {
    store
        .write_tx::<_, task_core::StoreError, _>(|tx| {
            let mut stmt = tx.prepare(LEGACY_JOB_HOLD_SQL).unwrap();
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            Ok(rows)
        })
        .unwrap()
}

/// ADR-0079 付記（2026-12-10）6.・「本番への移行」: 旧い形の行を数える SQL（[`LEGACY_JOB_HOLD_SQL`]）は、旧い形 1 件の store で
/// その 1 行を返し、新しい形（job の終了が通常の遷移の後に止める）だけの store では 0 行を返す。
///
/// 守る不変条件: 昇格の前の確認の SQL が、旧い形だけを数える（新しい形の `blocked(decision)`〈止めの `from` が `needs_continuation`〉
/// と、`blocked(cluster_jobs)` の待ちは数えない）。既存の試験は SQL を持たないので、SQL の書き損じ（`from` の比較・最後の run の
/// 比較の落ち）を検出できない。
#[tokio::test]
async fn needed_before_hold_legacy_job_hold_sql() {
    let plan = || {
        v3_plan(
            vec![stage("s1", false)],
            vec![leaf("a", "s1", &[]), leaf("b", "s1", &[])],
        )
    };
    // 旧い形: job の終了の止めを `blocked(cluster_jobs)` から直接 `blocked(decision)` に書く（旧い `job_end_target` の形）。
    let dir = tempfile::tempdir().unwrap();
    let adapter = Arc::new(WaitDecisionAdapter::new(plan(), "a", "a"));
    let (store, mut d, root_id) = wait_decision_setup(dir.path(), &adapter);
    let (_wait_id, _row) = park_leaf_with_decision(&mut d, &store, root_id).await;
    assert!(
        legacy_job_hold_rows(&store).is_empty(),
        "a waiting job is not a legacy hold"
    );
    let a = store
        .work_units_for(root_id)
        .unwrap()
        .into_iter()
        .find(|u| u.key == "a")
        .unwrap();
    let mut held = a.clone();
    held.status = task_core::WorkUnitStatus::Blocked;
    held.blocked_reason = Some(task_core::WorkUnitBlockedReason::Decision);
    store
        .work_units_apply(
            root_id,
            Vec::new(),
            vec![held],
            vec![Event::WorkUnitTransitioned {
                work_unit_id: a.id.clone(),
                key: a.key.clone(),
                from: task_core::WorkUnitStatus::Blocked,
                to: task_core::WorkUnitStatus::Blocked,
                reason: task_ops::decision::hold::HOLD_REASON.to_string(),
                run_id: None,
            }],
        )
        .unwrap();
    assert_eq!(
        legacy_job_hold_rows(&store),
        vec![(root_id.to_string(), "a".to_string())]
    );

    // 新しい形: job の終了が通常の遷移の後に止める。0 行。
    let dir2 = tempfile::tempdir().unwrap();
    let adapter2 = Arc::new(WaitDecisionAdapter::new(plan(), "a", "a"));
    let (store2, mut d2, root2) = wait_decision_setup(dir2.path(), &adapter2);
    let (wait_id, _row2) = park_leaf_with_decision(&mut d2, &store2, root2).await;
    let done = notice(&wait_id, "42634", "n1", ClusterJobState::Finished, Some(0));
    assert_eq!(
        d2.apply_cluster_job_notice(&done).unwrap(),
        Notice::Finished
    );
    assert_eq!(
        unit_state(&store2, root2, "a"),
        (
            task_core::WorkUnitStatus::Blocked,
            Some(task_core::WorkUnitBlockedReason::Decision)
        )
    );
    assert!(legacy_job_hold_rows(&store2).is_empty());
}

/// ADR-0079 付記（2026-12-10）6. (a)（付記 2026-12-09 1.）: v1 の計画（段階なし）の WU a の run がクラスタ job の wait で終わり、
/// a は `blocked(cluster_jobs)`、task は `blocked`（wait）になる。その間に a を指す決定 vault（`needed_before: [a]`）が出る
/// （v1 の計画を持つ task は worker の決定を受け付けない〈`accepts_worker_decisions`〉ので、API の採用と同じ書き込み
/// `hold::write_raised` で出す。`blocked(cluster_jobs)` の a はこの時点では止まらない）。job が上限を過ぎる（`timed_out`）と、
/// 止める決定があっても a は v1 の上限の形（`blocked(question)`、遷移の理由 `cluster_jobs_timed_out`）を保ち、task は人への
/// 質問で `blocked`。質問に答えると、dispatch gate の回答の再開（`resume_after_answer`）が a を `ready` に戻し、同じ書き込みで
/// 止めの遷移（`ready` → `blocked`、理由 `decision`）を積む。決定に答えると a は `ready` に戻り、2 回目の run の後に task が終わる。
///
/// 守る不変条件: v1 の上限の質問待ち（`blocked(question)`）を決定の止めで上書きしない（付記 2026-12-09 1. の「理由を保つ」）。
/// 上書きすると、質問への回答の再開（`blocked(question|limit|continuation_cap|plan_issue)` だけを戻す）が a を戻さず、上限の質問の
/// 答えと決定の答えのどちらが a を戻すかが最後の run の状態（`Waiting` か）に依る。止めは質問への回答の再開の時点
/// （`hold::judge_hold`）で当て、解放は最後の止めの遷移の `from`（`ready`）に戻す。replay は DB の行と一致する。
///
/// 既存の試験で検出できない理由: `a_timed_out_wait_asks_a_human_and_the_answer_resumes` は WU の無い task の上限で、決定が無い。
/// `cluster_wait_decisions_*` は v3 の leaf・atomic の節点で job が終わる（上限を過ぎない）形だけを見る。v1 の WU の上限で決定が
/// 止める形を走らせる試験は無い。
#[tokio::test]
async fn needed_before_hold_cluster_job_v1_limit() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = Arc::new(TreeWaitAdapter {
        wait_jobs: vec!["42634".into()],
        plan: StdMutex::new(Some(plan_json(vec![wu_spec("a", &[])]))),
        waited: std::sync::atomic::AtomicBool::new(false),
        seen: Arc::new(StdMutex::new(Vec::new())),
    });
    let (store, mut d, root_id) = wait_decision_setup(dir.path(), &adapter);
    let t0 = OffsetDateTime::now_utc();
    let clock = Arc::new(StdMutex::new(t0));
    d.test_hooks.now = Some(clock.clone());
    let runs_of_a = || {
        adapter
            .seen
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.work_unit.as_ref().is_some_and(|w| w.key == "a"))
            .count()
    };

    // 1. a は wait（blocked(cluster_jobs)）、task は wait で blocked。a を指す決定 vault を出す（a はまだ止まらない）。
    tick_until(&mut d, |_| {
        unit_state(&store, root_id, "a")
            == (
                task_core::WorkUnitStatus::Blocked,
                Some(task_core::WorkUnitBlockedReason::ClusterJobs),
            )
            && store.get(root_id).unwrap().unwrap().status == Status::Blocked
    })
    .await;
    assert_eq!(
        last_reason(&store, root_id).as_deref(),
        Some(task_core::cluster_job::REASON_WAITING)
    );
    let waits = store.cluster_job_waits_for_task(root_id).unwrap();
    assert_eq!(waits.len(), 1, "{waits:?}");
    let wait_id = waits[0].wait_id.clone();
    let decision = commit_vault_decision(&store, root_id, "a");
    assert_eq!(
        unit_state(&store, root_id, "a"),
        (
            task_core::WorkUnitStatus::Blocked,
            Some(task_core::WorkUnitBlockedReason::ClusterJobs)
        )
    );
    let before = last_seq(&store, root_id);

    // 2. 上限: a は blocked(question)（理由 cluster_jobs_timed_out）を保ち、決定で上書きしない。task は質問待ち。
    *clock.lock().unwrap() = t0 + time::Duration::seconds(7201);
    tick_until(&mut d, |_| {
        store.cluster_job_wait_get(&wait_id).unwrap().unwrap().state
            == ClusterJobWaitState::TimedOut
    })
    .await;
    assert_eq!(
        unit_transitions_after(&store, root_id, "a", before),
        vec![(
            task_core::WorkUnitStatus::Blocked,
            task_core::WorkUnitStatus::Blocked,
            "cluster_jobs_timed_out".to_string()
        )],
        "a: the v1 limit keeps its own transition even though the decision holds a"
    );
    assert_eq!(
        unit_state(&store, root_id, "a"),
        (
            task_core::WorkUnitStatus::Blocked,
            Some(task_core::WorkUnitBlockedReason::Question)
        )
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Blocked);
    let question = task_ops::derive::latest_question(&store.events_for(root_id).unwrap());
    assert!(question.contains("上限（7200 秒）"), "{question}");

    // 3. 質問に答える: 回答の再開が a を ready に戻し、同じ書き込みで ready → blocked(decision) を積む。a は走らない。
    let asked = last_seq(&store, root_id);
    task_ops::gate::answer(
        store.as_ref(),
        root_id,
        "延長して待ち直す".into(),
        "human:test",
        None,
    )
    .unwrap();
    tick_until(&mut d, |_| {
        unit_transitions_after(&store, root_id, "a", asked)
            .iter()
            .any(|(_, _, reason)| reason == "answer")
    })
    .await;
    assert_eq!(
        unit_transitions_after(&store, root_id, "a", asked),
        vec![
            (
                task_core::WorkUnitStatus::Blocked,
                task_core::WorkUnitStatus::Ready,
                "answer".to_string()
            ),
            (
                task_core::WorkUnitStatus::Ready,
                task_core::WorkUnitStatus::Blocked,
                task_ops::decision::hold::HOLD_REASON.to_string()
            ),
        ],
        "a: the answer resumes a to ready and the decision holds it in the same write"
    );
    assert_eq!(
        unit_state(&store, root_id, "a"),
        (
            task_core::WorkUnitStatus::Blocked,
            Some(task_core::WorkUnitBlockedReason::Decision)
        )
    );
    assert_ticks_dispatch_nothing(&mut d, 30).await;
    assert_eq!(
        runs_of_a(),
        1,
        "a does not run before the decision's answer"
    );

    // 4. 決定に答える: 最後の止めの遷移の from（ready）に戻り、2 回目の run の後に task が終わる。
    let outcome = answer_vault(&store, &decision);
    assert_eq!(outcome.resumed, vec!["a".to_string()]);
    assert_eq!(
        unit_state(&store, root_id, "a"),
        (task_core::WorkUnitStatus::Ready, None)
    );
    tick_until(&mut d, |_| {
        store.get(root_id).unwrap().unwrap().status == Status::Done
    })
    .await;
    assert_eq!(runs_of_a(), 2);
    assert_replay_is_clean(&store);
}
