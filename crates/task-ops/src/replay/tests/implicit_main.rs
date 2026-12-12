//! ADR-0074 付記（2026-12-12、暗黙の main）: 計画を持たない task の repair（`task_dispatch::review::repair_unit_rows`）が作る版 v1・
//! 出どころ `repair` の計画の暗黙の unit main を、replay（`rebuild_work_units_and_runs`）は `done` で作る。
//!
//! 守る不変条件: 版 v1・出どころ `repair` の `ExecutionPlanned` の unit main は、遷移の event が無くても replay で `done` になり、カウンタ
//! （`runs`・`continuations`・`retries`）は 0、`last_run_id` は無い（writer が `WorkUnitRow::new(…, Done, …)` で書く行と同じ）。task の run
//! （repair の前の atomic の run）は main に属さない。版の行の `seq` は writer と同じ spec の順（main が 0、repair が 1。key の順が逆の
//! `integration-repair-1` でも）。同じ版の repair の行の状態と、他の出どころの版の unit main は採用の規則のまま（依存の無い v1 の unit は
//! `ready`）。
//!
//! 既存の試験で検出できない理由: replay の試験（`tests.rs`）は計画の版を出どころ `fixture`・`planner` で積むか計画を積まず、版 v1・
//! 出どころ `repair` の版を replay した試験は無かった。e2e で唯一その版を replay した celeris の `needed_before_hold_delivery_repair` は、
//! main の差（replayed `ready`、stored `done`）を試験の helper の例外で許していた（この変更で helper を消した）。

use super::*;

const PLAN: &str = "01PLANIMPLICITMAIN000000000";

/// 計画を持たない task に repair を足した events（`repair_unit_rows` と `apply_review_repair` が積む形）: task の run r1 が済み、
/// 出どころ `origin` の版 v1（unit main と repair の unit `repair_key`）と、repair の行を載せた `RepairScheduled{origin: review}` を積む。
fn repaired_events(origin: task_core::PlanOrigin, repair_key: &str) -> (TaskId, Vec<EventRow>) {
    let store = SqliteStore::open_in_memory().expect("open");
    let task = sample_task(Status::Running);
    store.insert(&task).expect("insert");
    store
        .append_event(task.id, &worker_started("r1", None))
        .expect("r1 started");
    store
        .append_event(
            task.id,
            &worker_finished("r1", task_core::RunEnd::Completed),
        )
        .expect("r1 finished");
    let mut repair = wu_spec(repair_key, &[]);
    repair.kind = task_core::WorkUnitKind::Repair;
    let plan = ExecutionPlanSpec::v1(
        "reviewer repair: 暗黙の WorkUnit を実体化".into(),
        vec![wu_spec("main", &[]), repair.clone()],
    );
    store
        .append_event(
            task.id,
            &Event::ExecutionPlanned {
                plan_id: PLAN.into(),
                version: 1,
                origin,
                supersedes: None,
                reason: Some("review_repair".into()),
                plan: Box::new(plan),
            },
        )
        .expect("planned");
    let row = WorkUnitRow::new(
        "01WUREPAIR1000000000000000".into(),
        task.id.to_string(),
        PLAN.into(),
        1,
        repair,
        WorkUnitStatus::Ready,
        TS.into(),
    );
    let origin = task_core::execution::RepairOrigin::Review;
    store
        .append_event(task.id, &Event::repair_scheduled(&row, "format", origin))
        .expect("repair scheduled");
    let events = store
        .event_rows_for(task.id, None, usize::MAX)
        .expect("event rows");
    (task.id, events)
}

fn unit<'a>(units: &'a [WorkUnitRow], key: &str) -> &'a WorkUnitRow {
    units
        .iter()
        .find(|u| u.key == key)
        .unwrap_or_else(|| panic!("no unit {key}: {units:?}"))
}

#[test]
fn replay_builds_the_implicit_main_of_a_repair_plan_done() {
    let (task_id, events) = repaired_events(task_core::PlanOrigin::Repair, "repair-1");
    let (units, runs) = rebuild_work_units_and_runs(task_id, &events);
    let main = unit(&units, "main");
    assert_eq!(
        (
            main.status,
            main.runs,
            main.continuations,
            main.retries,
            main.last_run_id.as_deref()
        ),
        (WorkUnitStatus::Done, 0, 0, 0, None),
        "the implicit main of a repair plan v1 is done with no runs: {main:?}"
    );
    assert_eq!(main.plan_id, PLAN);
    assert_eq!(
        unit(&units, "repair-1").status,
        WorkUnitStatus::Ready,
        "the repair unit of the same plan keeps the adoption rule"
    );
    let r1 = runs.iter().find(|r| r.run_id == "r1").expect("run r1");
    assert_eq!(
        r1.work_unit_id, None,
        "the task's run before the repair does not belong to main"
    );
}

/// ADR-0120 の統合の repair の key（`integration-repair-1`）は key の順で main より前に来る。replay の行の `seq` は writer と同じ spec の順
/// （main が 0、repair が 1）で、採用の規則の並び（[`topological_order`]）にしない。
#[test]
fn replay_keeps_the_writer_order_of_an_integration_repair_plan() {
    let (task_id, events) = repaired_events(task_core::PlanOrigin::Repair, "integration-repair-1");
    let (units, _) = rebuild_work_units_and_runs(task_id, &events);
    let seqs: Vec<(&str, u32, WorkUnitStatus)> = units
        .iter()
        .map(|u| (u.key.as_str(), u.seq, u.status))
        .collect();
    assert_eq!(
        seqs,
        vec![
            ("main", 0, WorkUnitStatus::Done),
            ("integration-repair-1", 1, WorkUnitStatus::Ready)
        ]
    );
}

/// 規則は版と出どころで決める。出どころが `repair` でない版 v1 の unit main は、採用の規則のまま（依存が無ければ `ready`）。
#[test]
fn replay_keeps_a_main_unit_of_another_origin_ready() {
    for origin in [
        task_core::PlanOrigin::Fixture,
        task_core::PlanOrigin::Planner,
        task_core::PlanOrigin::Human,
    ] {
        let (task_id, events) = repaired_events(origin, "repair-1");
        let (units, _) = rebuild_work_units_and_runs(task_id, &events);
        assert_eq!(
            unit(&units, "main").status,
            WorkUnitStatus::Ready,
            "origin {origin:?}"
        );
    }
}
