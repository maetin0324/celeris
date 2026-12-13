//! ADR-0072 付記（2026-12-12、並列 WU の run）: `rebuild_work_units_and_runs` は `dispatch` の `WorkUnitTransitioned` で run をその WU
//! に結ぶ。遷移が `WorkerStarted` の前に来ても（v2 の `acquire_work_unit_lease`）後に来ても（v1 の `start_work_unit_run`）、run の行の
//! `work_unit_id` はその WU の行の id、`seq` はその WU の中の run 番号（writer の `start_work_unit_run` の `wu.runs + 1`）になる。
//!
//! 守る不変条件: (1) lease の順（`dispatch` の後に `WorkerStarted`）でも、run の行は WU に属し、同じ WU の 2 本目の run の `seq` は 2。
//! 2 つの WU の `dispatch` が両方の `WorkerStarted` より先に来ても、run ごとに正しい WU に結ぶ。(2) 従来の順（`WorkerStarted` の後に
//! `dispatch`）の結果は変わらない。(3) WU に属さない run（計画を持たない task の worker・reviewer の run）は WU に結ばない（`seq` の数え方は
//! writer と同じ。付記〈2026-12-12、WU に属さない run と lease の run 番号〉、`nonwu_runs.rs`）。
//!
//! 既存の試験で検出できない理由: `tests.rs` の run の行の試験（`rebuild_work_units_and_runs_matches_the_scheduler_written_index_for_the_e2_fixtures`
//! など）は全て従来の順で events を積み、lease の順の events を replay した単体試験は無かった。task-dispatch の
//! `replay_parallel_wu_runs.rs` は dispatcher を走らせて DB と比べるが、並列の a・b のどちらが先に `WorkerStarted` を積むかは実行ごとに
//! 変わりうるので、2 つの `dispatch` が両方の `WorkerStarted` より先に来る並びを決定的には作れない。

use super::*;

/// 段 build に WU `keys` を並べた v2 の計画を採用した task（DB の WU の行の id を引くため store に入れる）。
fn adopt_v2(keys: &[&str]) -> (SqliteStore, Task) {
    let store = SqliteStore::open_in_memory().expect("open");
    let task = sample_task(Status::Running);
    store.insert(&task).expect("insert");
    let spec = ExecutionPlanSpec {
        stages: Vec::new(),
        units: Vec::new(),
        decisions: Vec::new(),
        schema: task_core::EXECUTION_PLAN_SCHEMA_V2.to_string(),
        rationale: "parallel units".to_string(),
        work_units: keys
            .iter()
            .map(|k| {
                let mut w = wu_spec(k, &[]);
                w.phase = Some("build".to_string());
                w
            })
            .collect(),
        phases: vec![task_core::PhaseSpec {
            key: "build".to_string(),
            kind: task_core::WorkUnitKind::Implement,
            title: "build".to_string(),
        }],
        children: Vec::new(),
        design_brief: None,
    };
    crate::execution::adopt_plan(
        &store,
        task.id,
        spec,
        task_core::PlanOrigin::Fixture,
        None,
        ExecutionLimits::default(),
        OffsetDateTime::now_utc(),
    )
    .expect("adopt v2");
    (store, task)
}

fn unit(store: &SqliteStore, task: &Task, key: &str) -> WorkUnitRow {
    store
        .work_units_for(task.id)
        .expect("work units")
        .into_iter()
        .find(|w| w.key == key)
        .unwrap_or_else(|| panic!("unit {key}"))
}

fn append(store: &SqliteStore, task: &Task, events: Vec<Event>) {
    for e in events {
        store.append_event(task.id, &e).expect("append");
    }
}

/// replay の run の行を `(run_id, work_unit_id, seq, role)` で返す（積んだ順）。
fn replayed_runs(
    store: &SqliteStore,
    task: &Task,
) -> Vec<(String, Option<String>, u32, RunIndexRole)> {
    let events = store
        .event_rows_for(task.id, None, usize::MAX)
        .expect("event_rows_for");
    let (_, runs) = rebuild_work_units_and_runs(task.id, &events);
    runs.into_iter()
        .map(|r| (r.run_id, r.work_unit_id, r.seq, r.role))
        .collect()
}

fn worker(
    run_id: &str,
    wu: Option<&WorkUnitRow>,
    seq: u32,
) -> (String, Option<String>, u32, RunIndexRole) {
    (
        run_id.to_string(),
        wu.map(|w| w.id.clone()),
        seq,
        RunIndexRole::Worker,
    )
}

/// lease の順（v2）: a・b の `dispatch` が両方とも `WorkerStarted` より先に来て（b の run が先に始まる）、b の 1 本目は再試行できる
/// 失敗で `retry` になり、b の 2 本目も `dispatch` の後に始まる。run の行は a・b の行に属し、`seq` は WU の中の run 番号（a 1、b 1・2）。
#[test]
fn parallel_wu_run_rows_bind_runs_dispatched_before_they_start() {
    let (store, task) = adopt_v2(&["a", "b"]);
    let a = unit(&store, &task, "a");
    let b = unit(&store, &task, "b");
    use WorkUnitStatus::{Done, Ready, Running};
    append(
        &store,
        &task,
        vec![
            wu_transitioned(&a, Ready, Running, "dispatch", Some("ra1")),
            wu_transitioned(&b, Ready, Running, "dispatch", Some("rb1")),
            worker_started("rb1", None),
            worker_started("ra1", None),
            worker_finished("rb1", task_core::RunEnd::Failed { retryable: true }),
            wu_transitioned(&b, Running, Ready, "retry", Some("rb1")),
            wu_transitioned(&b, Ready, Running, "dispatch", Some("rb2")),
            worker_started("rb2", None),
            worker_finished("ra1", task_core::RunEnd::Completed),
            wu_transitioned(&a, Running, Done, "completed", Some("ra1")),
            worker_finished("rb2", task_core::RunEnd::Completed),
            wu_transitioned(&b, Running, Done, "completed", Some("rb2")),
        ],
    );
    assert_eq!(
        replayed_runs(&store, &task),
        vec![
            worker("rb1", Some(&b), 1),
            worker("ra1", Some(&a), 1),
            worker("rb2", Some(&b), 2),
        ]
    );
}

/// 従来の順（v1 の `start_work_unit_run`）: `WorkerStarted` の後に `dispatch` が来る。run の行は直す前と同じく遷移が埋める
/// （a の 1 本目・2 本目は a に属し `seq` 1・2）。同じ task の reviewer の run は WU に属さず、reviewer の通し番号 1。
#[test]
fn parallel_wu_run_rows_keep_runs_dispatched_after_they_start() {
    let store = SqliteStore::open_in_memory().expect("open");
    let task = sample_task(Status::Running);
    store.insert(&task).expect("insert");
    crate::execution::adopt_plan(
        &store,
        task.id,
        ExecutionPlanSpec::v1("one unit".into(), vec![wu_spec("a", &[])]),
        task_core::PlanOrigin::Fixture,
        None,
        ExecutionLimits::default(),
        OffsetDateTime::now_utc(),
    )
    .expect("adopt v1");
    let a = unit(&store, &task, "a");
    use WorkUnitStatus::{Done, NeedsContinuation, Ready, Running};
    append(
        &store,
        &task,
        vec![
            worker_started("r1", None),
            wu_transitioned(&a, Ready, Running, "dispatch", Some("r1")),
            worker_finished("r1", task_core::RunEnd::Yielded),
            wu_transitioned(&a, Running, NeedsContinuation, "continue", Some("r1")),
            worker_started("r2", None),
            wu_transitioned(&a, NeedsContinuation, Running, "dispatch", Some("r2")),
            worker_finished("r2", task_core::RunEnd::Completed),
            wu_transitioned(&a, Running, Done, "completed", Some("r2")),
            worker_started("rev-1", Some(RunRole::Reviewer)),
        ],
    );
    assert_eq!(
        replayed_runs(&store, &task),
        vec![
            worker("r1", Some(&a), 1),
            worker("r2", Some(&a), 2),
            ("rev-1".to_string(), None, 1, RunIndexRole::Reviewer),
        ]
    );
}

/// 計画を持たない task: worker・reviewer の run は WU に属さず、`seq` は role ごとの task の通し番号（worker 1・2、reviewer 1）。
/// reviewer の run が worker の run の間に入っても worker の番号は飛ばない。
#[test]
fn parallel_wu_run_rows_leave_runs_of_a_task_without_a_plan() {
    let store = SqliteStore::open_in_memory().expect("open");
    let task = sample_task(Status::Running);
    store.insert(&task).expect("insert");
    append(
        &store,
        &task,
        vec![
            worker_started("r1", None),
            worker_finished("r1", task_core::RunEnd::Completed),
            worker_started("rev-1", Some(RunRole::Reviewer)),
            worker_started("r2", None),
            worker_finished("r2", task_core::RunEnd::Completed),
            worker_started("rev-2", Some(RunRole::Reviewer)),
        ],
    );
    assert_eq!(
        replayed_runs(&store, &task),
        vec![
            worker("r1", None, 2),
            ("rev-1".to_string(), None, 1, RunIndexRole::Reviewer),
            worker("r2", None, 3),
            ("rev-2".to_string(), None, 2, RunIndexRole::Reviewer),
        ]
    );
}
