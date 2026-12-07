//! crate の外の E2E（crates/celeris/tests の `goal_loop_human_ops_e2e_`）への口。feature `test-clock` の下だけで compile する
//! （ADR 2026-12-07-goal-loop-human-ops-e2e-harness D2）。中身は crate の中の試験（`Pilot::start_daemon`）が直に触る
//! `test_hooks.now`・`tick_project_controller`・停滞の判定の時期と同じ物で、別の経路を持たない。

use std::sync::{Arc, Mutex};

use time::OffsetDateTime;

use super::Dispatcher;

impl Dispatcher {
    /// 壁時計（`now_utc`・CoS chat の run の時計）を `clock` に差し替える。試験が `clock` の値を進める。
    pub fn set_wall_clock_for_test(&mut self, clock: Arc<Mutex<OffsetDateTime>>) {
        self.test_hooks.now = Some(clock);
    }

    /// controller の tick の段（`tick_cron_jobs` が呼ぶ `tick_project_controller` と同じ関数）だけを回す。
    pub fn tick_project_controller_for_test(&mut self) {
        self.tick_project_controller();
    }

    /// 停滞の判定の次の時期を決める時刻を置く（遠い未来にすると tick の停滞の判定が止まる。`Pilot::start_daemon` と同じ使い方）。
    pub fn set_stagnation_checked_at_for_test(&mut self, at: OffsetDateTime) {
        self.orchestration.set_stagnation_checked_at_for_test(at);
    }
}
