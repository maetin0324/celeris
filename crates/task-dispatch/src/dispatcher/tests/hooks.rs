//! 試験用フック（ADR 2026-11-11 dispatcher-state-ownership D6）。`Dispatcher` の試験用の field は
//! `test_hooks: TestHooks` の 1 個だけで、時計・遅延・停止点・CoS 予約の再現はすべてここに置く。新しい試験用の
//! 切替を `Dispatcher` や owner の struct に足さず、ここに足す（`structure_guard.rs` が struct の属性を数えて止める）。
//!
//! この file は `dispatcher.rs` が `#[cfg(any(test, feature = "test-clock"))]` と `#[path]` で `pub mod test_hooks` として読む
//! （ADR 2026-12-07-goal-loop-human-ops-e2e-harness D1）。feature `test-clock` で有効になるのは壁時計の `now` と、末尾の
//! crate の外の E2E への口 `task_dispatch::dispatcher::test_hooks::e2e`（D2）だけで、他の field は `#[cfg(test)]` のまま。
//! `TestHooks` は `pub(in crate::dispatcher)` なので、module が `pub` でも crate の外からは見えない。

use crate::dispatcher::Dispatcher;
use std::sync::{Arc, Mutex};
#[cfg(test)]
use std::time::{Duration, Instant};
#[cfg(test)]
use task_core::TaskId;
#[cfg(test)]
use task_core::llm_route::SourceId;
use time::OffsetDateTime;

#[derive(Default)]
pub(in crate::dispatcher) struct TestHooks {
    /// 注入した壁時計（`now_utc`・CoS chat の run の `ChatClock`）。`None` なら実時計。feature `test-clock` でも有効。
    pub(in crate::dispatcher) now: Option<Arc<Mutex<OffsetDateTime>>>,
    /// 注入した単調時計（`monotonic_now`・`monotonic_clock`）。`None` なら実時計。
    #[cfg(test)]
    pub(in crate::dispatcher) policy_clock: Option<Arc<Mutex<Instant>>>,
    /// spawn した worker task が `run_worker` に入る前に待つ時間（worker の終了が遅れる状況の再現）。
    #[cfg(test)]
    pub(in crate::dispatcher) worker_start_delay: Option<Duration>,
    /// WU の遷移を書いた直後に run の終了処理を打ち切る（その後の event が書かれる前の kill を再現）。
    #[cfg(test)]
    pub(in crate::dispatcher) halt_after_wu_transition: bool,
    /// この source の全 account を Claude 予約（`CosReservation`）として扱う（CoS の経路でも再現する）。
    #[cfg(test)]
    pub(in crate::dispatcher) cos_reserved_sources: std::collections::BTreeSet<SourceId>,
    /// 統合の状態確認直前に別の ready 戻しを差し込む一回フック（`start_integration` が `take` する）。
    #[cfg(test)]
    pub(in crate::dispatcher) before_integration_start: Option<fn(&mut Dispatcher, TaskId)>,
    /// lease の回収を決めた直後（`reclaim_expired_leases` が snapshot の lease で回収の理由を得た後、回収の書き込みの前）
    /// に 1 回だけ呼ぶ一回フック（`take` する）。別の接続（保持者の instance の store）の `renew_lease` の割り込みを再現する。
    #[cfg(test)]
    pub(in crate::dispatcher) after_reclaim_decision: Option<Box<dyn FnOnce(TaskId) + Send>>,
    /// ADR 2026-12-13-tick-git-nfs-stall §18・§20〜§24: `true` なら、tick の外の worker を起こす入口（§18 の review の同期、§20 の
    /// WU の起動の用意、§21 の依存先の読み、§22 の repair の完了処理の読み、§23 の評価 run の worktree と root 完了の進捗ファイル）
    /// は worker を起こして待たずに見送る（本番と同じ）。既定の `false` では、起こした worker の終わりをその場で待って答えを使う
    /// （同じ worker の経路を通り、git を tick の中で走らせていた時と tick の数を揃える）。読み口は `Dispatcher` の
    /// `clock::git_wait_here` の 1 つ（§24）で、owner の struct に写しは無い。
    #[cfg(test)]
    pub(in crate::dispatcher) git_off_tick: bool,
    /// ADR 2026-12-13-tick-git-nfs-stall §25: 統合の repair の完了処理の git の上限（`None` は本番の
    /// `repair_finish::GIT_LIMITS`）。読み口は `clock::repair_git_limits` の 1 つ。
    #[cfg(test)]
    pub(in crate::dispatcher) repair_git_limits: Option<crate::repair_finish::GitLimits>,
}

/// ADR 2026-12-13-tick-git-nfs-stall §25: 試験の中では切れない上限（nextest は 1 件を 600 s で止める）。repair の完了処理の git が最後に
/// 返る試験（試験が gate を開けて返させる・速い local の git）が [`TestHooks::repair_git_limits`] に渡す。本番の読みの上限 30 s の
/// ままだと、host の I/O の停滞で 1 本の git が 30 s を超えたときに「作業ツリーが読めない」と確定し、試験が待つ git は起きない。
#[cfg(test)]
pub(in crate::dispatcher) const REPAIR_GIT_NEVER_CUT: crate::repair_finish::GitLimits =
    crate::repair_finish::GitLimits {
        read: Duration::from_secs(3600),
        write: Duration::from_secs(3600),
    };

/// ADR 2026-12-13-tick-git-nfs-stall §24: tick の外の git の待ち方は `TestHooks::git_off_tick` の 1 つから読む（既定はその場で待つ、
/// `true` は本番と同じ見送り）。tick の始めの写しを経ずに、hook を変えた直後の入口がその値を見る。守る不変条件: 切替の正本が
/// 1 つで、owner の struct の欄を別に置かない（structure_guard の D6 と合わせて）。他の試験は tick を回して間接に見るので、写しが
/// 残っていても気づかない。
#[test]
fn git_wait_here_reads_the_single_test_hook_without_a_tick() {
    let store: Arc<task_core::SqliteStore> =
        Arc::new(task_core::SqliteStore::open_in_memory().expect("in-memory store"));
    let mut d = super::tests::dispatcher(store, super::tests::done_adapter(), 1);
    assert!(
        crate::dispatcher::clock::git_wait_here(&d),
        "既定の試験はその場で待つ"
    );
    d.test_hooks.git_off_tick = true;
    assert!(
        !crate::dispatcher::clock::git_wait_here(&d),
        "hook を変えた直後に tick を経ずに本番と同じ見送りになる"
    );
}

/// Prepare through the existing query path, waking on flight completion rather than elapsed sleep.
/// Subscribe before reading so completion between the read and wait cannot be lost.
#[cfg(test)]
pub(super) fn wait_for_repo_facts<T>(
    facts: &crate::repo_facts::RepoFacts,
    mut read: impl FnMut() -> Result<T, ()>,
) -> T {
    let runtime = tokio::runtime::Handle::try_current().err().map(|_| {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("probe runtime")
    });
    let _entered = runtime.as_ref().map(|rt| rt.enter());
    let deadline = Instant::now() + Duration::from_secs(30);
    let (sequence, changed) = &facts.completed;
    loop {
        let observed = *sequence.lock().expect("probe completion sequence");
        if let Ok(value) = read() {
            return value;
        }
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .expect("repo facts did not finish");
        let (current, timeout) = changed
            .wait_timeout_while(
                sequence.lock().expect("probe completion sequence"),
                remaining,
                |current| *current == observed,
            )
            .expect("probe completion wait");
        assert!(
            !timeout.timed_out() || *current != observed,
            "repo facts did not finish"
        );
    }
}

// Existing workspace fixtures only check the final base, not the read-to-wait race.
#[test]
fn tick_git_stall_repo_completion_between_read_and_wait_is_retained() {
    let facts = crate::repo_facts::RepoFacts::default();
    let mut reads = 0;
    let value = wait_for_repo_facts(&facts, || {
        reads += 1;
        if reads == 1 {
            let (sequence, changed) = &facts.completed;
            *sequence.lock().unwrap() += 1;
            changed.notify_all();
            Err(())
        } else {
            Ok("ready")
        }
    });
    assert_eq!(value, "ready");
    assert_eq!(reads, 2);
}

#[test]
fn tick_git_stall_repo_completion_wakes_all_preparation_waiters() {
    let facts = crate::repo_facts::RepoFacts::default();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let waiters: Vec<_> = (0..2)
            .map(|_| {
                let facts = &facts;
                let tx = tx.clone();
                scope.spawn(move || {
                    let mut first = true;
                    wait_for_repo_facts(facts, || {
                        if first {
                            first = false;
                            tx.send(()).unwrap();
                            Err(())
                        } else {
                            Ok(())
                        }
                    });
                })
            })
            .collect();
        for _ in 0..2 {
            rx.recv_timeout(Duration::from_secs(30)).unwrap();
        }
        let (sequence, changed) = &facts.completed;
        *sequence.lock().unwrap() += 1;
        changed.notify_all();
        for waiter in waiters {
            waiter.join().unwrap();
        }
    });
}

/// One dispatch round with settled repository inputs. This prepares facts only; it does
/// not retry the tick, start a worker, or alter the assertions about the round's effects.
#[cfg(test)]
pub(super) fn tick_after_repo_facts(
    d: &mut Dispatcher,
) -> Result<super::TickReport, super::DispatchError> {
    for task in d.store.list(None)? {
        wait_for_repo_facts(&d.repo_facts, || d.try_task_workspaces_for(&task));
    }
    d.tick()
}

/// crate の外の E2E（crates/celeris/tests の `goal_loop_human_ops_e2e_`）への口（ADR 2026-12-07-goal-loop-human-ops-e2e-harness
/// D2）。crate の外からは `task_dispatch::dispatcher::test_hooks::e2e` として呼ぶ。`Dispatcher` の method にせず自由関数にする
/// （`impl Dispatcher` を増やさない）。中身は crate の中の試験（`Pilot::start_daemon`）が直に触る `test_hooks.now`・
/// `tick_project_controller`・停滞の判定の時期と同じ物で、別の経路を持たない。
#[cfg(feature = "test-clock")]
pub mod e2e {
    use super::Dispatcher;
    use std::sync::{Arc, Mutex};
    use time::OffsetDateTime;

    /// 壁時計（`now_utc`・CoS chat の run の時計）を `clock` に差し替える。試験が `clock` の値を進める。
    pub fn set_wall_clock(dispatcher: &mut Dispatcher, clock: Arc<Mutex<OffsetDateTime>>) {
        dispatcher.test_hooks.now = Some(clock);
    }

    /// controller の tick の段（`tick_cron_jobs` が呼ぶ `tick_project_controller` と同じ関数）だけを回す。
    pub fn tick_project_controller(dispatcher: &mut Dispatcher) {
        dispatcher.tick_project_controller();
    }

    /// 停滞の判定の次の時期を決める時刻を置く（遠い未来にすると tick の停滞の判定が止まる。`Pilot::start_daemon` と同じ使い方）。
    pub fn set_stagnation_checked_at(dispatcher: &mut Dispatcher, at: OffsetDateTime) {
        dispatcher
            .orchestration
            .set_stagnation_checked_at_for_test(at);
    }
}
