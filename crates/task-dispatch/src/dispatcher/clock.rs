//! dispatcher の時計（試験は `test_hooks.now` / `test_hooks.policy_clock` で差し替える）。
//!
//! 壁時計の差し替え（`test_hooks.now`）は `cfg(test)` と feature `test-clock`（crate の外の E2E。
//! ADR 2026-12-07-goal-loop-human-ops-e2e-harness D1）で有効。単調時計の差し替えは `cfg(test)` だけ。

use super::*;

/// `Dispatcher::now_utc` と同じ壁時計を、`Dispatcher` を借りない形で返す（CoS chat の run の `ChatClock` に渡す）。
/// 壁時計の読み手はこの関数だけ（`Dispatcher` の method は閾値を超えているので、method を足さずに module の関数に置く）。
pub(super) fn wall_clock(
    dispatcher: &Dispatcher,
) -> impl Fn() -> OffsetDateTime + Send + Sync + 'static {
    #[cfg(any(test, feature = "test-clock"))]
    let test_clock = dispatcher.test_hooks.now.clone();
    #[cfg(not(any(test, feature = "test-clock")))]
    let _ = dispatcher;
    move || {
        #[cfg(any(test, feature = "test-clock"))]
        if let Some(clock) = &test_clock {
            return *clock.lock().unwrap_or_else(|e| e.into_inner());
        }
        OffsetDateTime::now_utc()
    }
}

impl Dispatcher {
    pub(super) fn now_utc(&self) -> OffsetDateTime {
        wall_clock(self)()
    }

    pub(super) fn monotonic_now(&self) -> Instant {
        (self.monotonic_clock())()
    }

    /// `monotonic_now` と同じ時計を、`Dispatcher` を借りない形で返す（owner の method に渡す）。
    pub(super) fn monotonic_clock(&self) -> impl Fn() -> Instant + 'static {
        #[cfg(test)]
        let test_clock = self.test_hooks.policy_clock.clone();
        move || {
            #[cfg(test)]
            if let Some(clock) = &test_clock {
                return *clock.lock().expect("test monotonic clock mutex");
            }
            Instant::now()
        }
    }
}
