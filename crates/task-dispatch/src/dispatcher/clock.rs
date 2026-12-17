//! dispatcher の時計（試験は `test_hooks.now` / `test_hooks.policy_clock` で差し替える。`now` は feature `test-clock` でも有効）と、
//! tick の外の git の待ち方の切替の読み口（`git_wait_here`。試験は `test_hooks.git_off_tick`）、repair の完了処理の git の上限の読み口
//! （`repair_git_limits`。試験は `test_hooks.repair_git_limits`）。`TestHooks` を読む口はこの file に集める。

use super::*;
use crate::repair_finish::{GIT_LIMITS, GitLimits};

/// ADR 2026-12-13-tick-git-nfs-stall §24: tick の外の worker を起こす入口（§18 の review の同期・§20 の WU の用意・§21 の依存先の
/// 読み・§22 の repair の完了処理の読み・§23 の評価 run の worktree と root 完了の進捗ファイル）が、起こした worker の終わりを
/// その場で待つか。本番は常に `false`（tick は git を待たない）。試験は `TestHooks::git_off_tick` の 1 つを読む（既定の `false` は
/// その場で待ち、`true` は本番と同じ）。owner の struct（`OffTickAnswers`・`RepairFinishRuns`・`DepReader` など）はこの値を欄に
/// 持たず、入口の引数で受ける（ADR 2026-11-11 dispatcher-state-ownership D6）。
#[cfg_attr(not(test), allow(unused_variables))]
pub(super) fn git_wait_here(dispatcher: &Dispatcher) -> bool {
    #[cfg(test)]
    if !dispatcher.test_hooks.git_off_tick {
        return true;
    }
    false
}

/// ADR 2026-12-13-tick-git-nfs-stall §25: 統合の repair の完了処理の git（worker の読みと確定の段の巻き戻し）の上限。本番は常に
/// [`GIT_LIMITS`]（§19 の値）。試験は `TestHooks::repair_git_limits` で短い上限を渡し、返らない git の打ち切りを待たずに確かめる。
#[cfg_attr(not(test), allow(unused_variables))]
pub(super) fn repair_git_limits(dispatcher: &Dispatcher) -> GitLimits {
    #[cfg(test)]
    if let Some(limits) = dispatcher.test_hooks.repair_git_limits {
        return limits;
    }
    GIT_LIMITS
}

impl Dispatcher {
    pub(super) fn now_utc(&self) -> OffsetDateTime {
        #[cfg(any(test, feature = "test-clock"))]
        if let Some(clock) = &self.test_hooks.now {
            return *clock.lock().unwrap_or_else(|e| e.into_inner());
        }
        OffsetDateTime::now_utc()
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
