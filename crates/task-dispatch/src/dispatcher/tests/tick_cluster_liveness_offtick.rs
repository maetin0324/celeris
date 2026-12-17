//! ADR 2026-12-13-tick-git-nfs-stall §31: クラスタの master の生存確認（`ssh -O check`）を tick の外の worker へ。
//!
//! 守る不変条件: (1) 確認が返らない間も tick は返り、同じクラスタに 2 本目の確認を起こさない。(2) 確認が返った後の tick は、
//! 今までの同期の確認（試験の既定 `git_off_tick = false` はその場で待つ）と同じ記録（`cluster_connection_log`）・遷移・
//! 報告にする。(3) daemon の入れ替え（draining の旧い instance と新しい active）で、旧い instance は新しい確認を起こさず、
//! 走っていた確認の答えは旧い instance が記録し（失わない）、新しい instance の確認と記録が重ならない。
//! 既存の試験（`cluster_tunnel.rs` の `liveness_round` など）は確認をその場で待つ形しか通らないので、返らない確認を検出できない。
//! 確認は [`ProbeGate`] で止め、印（呼ばれた回数）と解放で進める。実時間の sleep は答えを拾う tick の間の譲りだけ。

use super::*;
use std::sync::Condvar;

/// 止めた `ssh -O check`。呼ばれるたびに印を数え、`release` で答えを 1 つ渡されるまで返らない（保険の上限を過ぎたら
/// `timed_out` を立てて `false` を返す。上限に達した試験は落ちる）。
#[derive(Default)]
struct ProbeGate {
    state: StdMutex<GateState>,
    changed: Condvar,
}

#[derive(Default)]
struct GateState {
    calls: usize,
    answers: std::collections::VecDeque<bool>,
    returned: usize,
    timed_out: bool,
}

impl ProbeGate {
    fn probe(self: &Arc<Self>) -> ClusterLivenessProbe {
        let gate = Arc::clone(self);
        Arc::new(move |_ssh: &[String], _host: &str| {
            let mut state = gate.state.lock().unwrap();
            state.calls += 1;
            gate.changed.notify_all();
            let deadline = Instant::now() + STATE_WAIT_GUARD;
            loop {
                if let Some(answer) = state.answers.pop_front() {
                    state.returned += 1;
                    gate.changed.notify_all();
                    return answer;
                }
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    state.timed_out = true;
                    state.returned += 1;
                    return false;
                }
                state = gate.changed.wait_timeout(state, left).unwrap().0;
            }
        })
    }

    fn release(&self, answer: bool) {
        self.state.lock().unwrap().answers.push_back(answer);
        self.changed.notify_all();
    }

    /// 確認が `n` 回呼ばれるまで待つ（出来事待ち）。
    fn wait_calls(&self, n: usize) {
        let deadline = Instant::now() + STATE_WAIT_GUARD;
        let mut state = self.state.lock().unwrap();
        while state.calls < n {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "the liveness check was not started");
            state = self.changed.wait_timeout(state, left).unwrap().0;
        }
    }

    fn calls(&self) -> usize {
        self.state.lock().unwrap().calls
    }

    fn held(&self) -> bool {
        let state = self.state.lock().unwrap();
        !state.timed_out && state.returned < state.calls
    }
}

fn liveness_dispatcher(store: &Arc<SqliteStore>, gate: Option<&Arc<ProbeGate>>) -> Dispatcher {
    let mut d = instant_done_dispatcher(Arc::clone(store));
    d.config.clusters.insert(
        "sirius".into(),
        cluster_spec_with_auth("sirius", "sirius", "manual"),
    );
    if let Some(gate) = gate {
        d.test_hooks.git_off_tick = true;
        d.cluster().set_cluster_liveness_probe(gate.probe());
    }
    d
}

/// 次の tick に確認を起こさせる（間引きの時刻を外す）。
fn make_due(d: &mut Dispatcher) {
    *d.cluster.last_liveness_mut() = None;
}

/// 答えを拾う tick を、接続の状態が `want` になるまで回す（判定は状態だけ。sleep は worker の終わりへの譲り）。
fn tick_until_connected(d: &mut Dispatcher, want: bool) {
    let deadline = Instant::now() + STATE_WAIT_GUARD;
    while d.cluster.connected("sirius") != Some(want) {
        assert!(
            Instant::now() < deadline,
            "the liveness answer was not applied"
        );
        std::thread::sleep(Duration::from_millis(2));
        d.tick().unwrap();
    }
}

fn records(store: &Arc<SqliteStore>) -> Vec<(String, Option<String>, Option<String>)> {
    connection_log(store)
        .into_iter()
        .map(|r| (r.kind, r.method, r.cause))
        .collect()
}

fn report_count(store: &Arc<SqliteStore>) -> usize {
    store
        .report_list(&task_core::ReportFilter::default())
        .unwrap()
        .len()
}

/// 確認が返らない間も tick は返り、2 本目の確認は起きない。返った後の tick は、同期の確認と同じ記録・遷移・報告にする。
/// 直す前の code は tick の中で確認を待つので、最初の tick が保険の上限まで返らず `held()` が偽になって落ちる。
#[tokio::test]
async fn cluster_liveness_check_that_does_not_return_keeps_the_tick_returning() {
    // 今までの挙動（その場で待つ確認）の記録を参照に取る: 繋がる → 切れる。
    let sync_store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut sync_d = liveness_dispatcher(&sync_store, None);
    let answers = Arc::new(StdMutex::new(std::collections::VecDeque::from([
        true, false,
    ])));
    let feed = Arc::clone(&answers);
    sync_d
        .cluster()
        .set_cluster_liveness_probe(Arc::new(move |_: &[String], _: &str| {
            feed.lock().unwrap().pop_front().unwrap_or(false)
        }));
    sync_d.tick().unwrap();
    assert_eq!(sync_d.cluster.connected("sirius"), Some(true));
    make_due(&mut sync_d);
    sync_d.tick().unwrap();
    assert_eq!(sync_d.cluster.connected("sirius"), Some(false));

    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let gate = Arc::new(ProbeGate::default());
    let mut d = liveness_dispatcher(&store, Some(&gate));
    d.tick().unwrap();
    gate.wait_calls(1);
    assert!(gate.held(), "the tick returned only after the check");
    assert_eq!(d.cluster.connected("sirius"), None, "no answer yet");
    assert!(records(&store).is_empty());
    // 確認が返らない間の tick: 間隔が過ぎても同じクラスタに 2 本目を起こさない。
    for _ in 0..3 {
        make_due(&mut d);
        d.tick().unwrap();
    }
    assert_eq!(
        gate.calls(),
        1,
        "a second check was started while one was running"
    );
    assert!(gate.held());
    gate.release(true);
    tick_until_connected(&mut d, true);
    make_due(&mut d);
    d.tick().unwrap();
    gate.wait_calls(2);
    gate.release(false);
    tick_until_connected(&mut d, false);

    assert_eq!(records(&store), records(&sync_store));
    assert_eq!(
        records(&store),
        vec![
            ("connected".into(), Some("borrowed".into()), None),
            ("lost".into(), None, Some("check_failed".into())),
        ]
    );
    assert_eq!(report_count(&store), report_count(&sync_store));
    assert_eq!(
        d.cluster.conn_map()["sirius"].stats.losses,
        sync_d.cluster.conn_map()["sirius"].stats.losses
    );
}

/// daemon の入れ替え: draining の旧い instance は新しい確認を起こさず、走っていた確認の答えを記録する。新しい instance は
/// 自分の確認を 1 本だけ起こし、同じ切断を 2 回記録しない。直す前の code は確認を tick の中で待つので、最初の tick が
/// 保険の上限まで返らず落ちる（draining の旧い instance も間隔ごとに確認を起こしていた）。
#[tokio::test]
async fn cluster_liveness_check_running_at_handoff_is_recorded_once_and_not_doubled() {
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let old_gate = Arc::new(ProbeGate::default());
    let mut old = liveness_dispatcher(&store, Some(&old_gate));
    old.tick().unwrap();
    old_gate.wait_calls(1);
    old_gate.release(true);
    tick_until_connected(&mut old, true);
    // 次の確認が走っている（返らない）ところで handoff の要求が来て draining になる。
    make_due(&mut old);
    old.tick().unwrap();
    old_gate.wait_calls(2);
    old.set_accepting_new_work(false);
    let new_gate = Arc::new(ProbeGate::default());
    let mut new = liveness_dispatcher(&store, Some(&new_gate));
    new.set_accepting_new_work(true);
    for _ in 0..3 {
        make_due(&mut old);
        old.tick().unwrap();
    }
    assert!(old_gate.held(), "the draining tick waited for the check");
    assert_eq!(
        old_gate.calls(),
        2,
        "the draining instance started a new check"
    );
    // 旧い instance の確認が返る（master は入れ替えの間に切れた）。旧い instance が記録する。
    old_gate.release(false);
    tick_until_connected(&mut old, false);
    for _ in 0..3 {
        make_due(&mut old);
        old.tick().unwrap();
    }
    assert_eq!(old_gate.calls(), 2);
    // 新しい instance は自分の確認を 1 本だけ起こし、同じ切断を記録し直さない。
    new.tick().unwrap();
    new_gate.wait_calls(1);
    make_due(&mut new);
    new.tick().unwrap();
    assert_eq!(new_gate.calls(), 1);
    new_gate.release(false);
    tick_until_connected(&mut new, false);
    assert_eq!(
        records(&store),
        vec![
            ("connected".into(), Some("borrowed".into()), None),
            ("lost".into(), None, Some("check_failed".into())),
        ]
    );
}

/// 一度も答えの無いクラスタの remote task は、切れたと読まず（使えないという記録・cooldown・自動接続をしない）、答えが届く
/// tick まで待つ。直す前の code は答えの無い状態を作れない（最初の tick の中で確認を待つ）。
#[tokio::test]
async fn remote_task_waits_without_cooldown_until_the_first_liveness_answer() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut t = new_task(
        dir.path(),
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        0,
    );
    t.workspace = WorkspaceSpec::Remote {
        cluster: "sirius".into(),
        path: dir.path().to_path_buf(),
        mode: None,
    };
    store.insert(&t).unwrap();
    let gate = Arc::new(ProbeGate::default());
    let mut d = liveness_dispatcher(&store, Some(&gate));
    let connects = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hook = Arc::clone(&connects);
    d.cluster()
        .set_cluster_connector(Arc::new(move |_: &str, _: &str| {
            hook.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err("test: no ssh".to_string())
        }));
    let report = d.tick().unwrap();
    gate.wait_calls(1);
    assert_eq!(report.dispatched, 0);
    assert_eq!(d.cluster.connected("sirius"), None);
    assert_eq!(
        d.cluster.cooldown_until("sirius"),
        None,
        "unknown is not an outage"
    );
    assert_eq!(connects.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert_eq!(report_count(&store), 0);
    gate.release(false);
    drop(gate);
}
