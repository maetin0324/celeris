//! 試験用フック（ADR 2026-11-11 dispatcher-state-ownership D6）。`Dispatcher` の試験用の field は
//! `test_hooks: TestHooks` の 1 個だけで、時計・遅延・停止点・CoS 予約の再現はすべてここに置く。新しい試験用の
//! 切替を `Dispatcher` や owner の struct に足さず、ここに足す（`structure_guard.rs` が struct の属性を数えて止める）。
//!
//! この module は `cfg(any(test, feature = "test-clock"))` で compile する。feature `test-clock` で有効になるのは壁時計の
//! `now` だけで、他の field は `#[cfg(test)]` のまま（ADR 2026-12-07-goal-loop-human-ops-e2e-harness D1）。

#[cfg(test)]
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
    /// 注入した壁時計（`clock.rs` の `wall_clock`・`now_utc`）。`None` なら実時計。feature `test-clock` でも有効。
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
}
