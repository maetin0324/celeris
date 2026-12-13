//! ADR-0072 付記（2026-12-12、WU に属さない run）: `rebuild_work_units_and_runs` は WU に属さない run の行を writer（task-dispatch
//! `dispatch_run`）と同じ role・`seq` で作る。
//!
//! 守る不変条件: (1) planner run（`WorkerStarted{role: Planner}`）の行は role `planner`、`seq` は task の planner run の通し番号（writer は
//! 「その task の planner の行の件数 + 1」）。(2) 計画を持たない task の worker run（`work_unit_id` 無し）の `seq` は、その run を含めて
//! 始まった reviewer 以外の run（planner・WU の run を含む）の数 + 1（writer は `WorkerStarted` を積んだ後に `current_run_seq + 1`）。
//! (3) reviewer run の `seq` は reviewer の通し番号のまま。
//!
//! 既存の試験で検出できない理由: `parallel_wu_runs.rs` の `parallel_wu_run_rows_leave_runs_of_a_task_without_a_plan` は計画を持たない task の
//! worker run を replay の旧い数え方（writer より 1 小さい）で固定していた。planner run の行を replay した単体試験は無く、task-dispatch の
//! 共有の検査（`tree::assert_replay_is_clean`）はこの試験を足した時点で WU に属さない run の差を比べなかった。

use super::*;

fn replayed(store: &SqliteStore, task: &Task) -> Vec<(String, u32, RunIndexRole)> {
    let events = store
        .event_rows_for(task.id, None, usize::MAX)
        .expect("event_rows_for");
    let (_, runs) = rebuild_work_units_and_runs(task.id, &events);
    assert!(runs.iter().all(|r| r.work_unit_id.is_none()), "{runs:?}");
    runs.into_iter()
        .map(|r| (r.run_id, r.seq, r.role))
        .collect()
}

/// planner run が 2 本、その間に計画を持たない worker run と reviewer run が 1 本ずつある task。planner run は role planner・
/// `seq` 1・2、worker run の `seq` は「planner run を含めて始まった run の数（2）+ 1」= 3、reviewer run の `seq` は 1。
#[test]
fn nonwu_run_rows_number_planner_and_unplanned_worker_runs_like_the_writer() {
    let store = SqliteStore::open_in_memory().expect("open");
    let task = sample_task(Status::Running);
    store.insert(&task).expect("insert");
    for e in [
        worker_started("p1", Some(RunRole::Planner)),
        worker_finished("p1", task_core::RunEnd::Completed),
        worker_started("r1", None),
        worker_finished("r1", task_core::RunEnd::Completed),
        worker_started("rev-1", Some(RunRole::Reviewer)),
        worker_started("p2", Some(RunRole::Planner)),
        worker_finished("p2", task_core::RunEnd::Completed),
    ] {
        store.append_event(task.id, &e).expect("append");
    }
    assert_eq!(
        replayed(&store, &task),
        vec![
            ("p1".to_string(), 1, RunIndexRole::Planner),
            ("r1".to_string(), 3, RunIndexRole::Worker),
            ("rev-1".to_string(), 1, RunIndexRole::Reviewer),
            ("p2".to_string(), 2, RunIndexRole::Planner),
        ]
    );
}
