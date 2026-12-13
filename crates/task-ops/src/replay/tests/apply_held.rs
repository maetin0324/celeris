//! ADR-0072 付記（2026-12-12）: `replay --apply`（`check_and_apply_execution` / `check_and_apply_decisions` の
//! `apply = true`）は、events から作れない行（再構築に無く DB にある行。presence の差で replayed が `<missing>`）を
//! 持つ task（`decisions` は表）を書き直さず、差を mismatch として返す。
//!
//! 守る不変条件: `--apply` は events から作れない行を消さない。作れない行の無い task は今までどおり書き直す。
//! 既存の試験（`check_and_apply_execution_fixes_a_corrupted_index`・
//! `replay_rebuilds_units_dropped_or_rewritten_by_a_phased_replan`・`replay_rebuilds_decisions_and_child_links`）は
//! 索引の値を events に無い値に壊すか、events にある行を索引から消すだけで、DB にだけある行に `--apply` を当てて
//! いないので、この消え方を検出できない。

use super::*;

/// unit `key` だけの計画を採用した task。
fn planned_task(store: &SqliteStore, key: &str) -> Task {
    let task = sample_task(Status::Running);
    store.insert(&task).expect("insert");
    let spec = ExecutionPlanSpec {
        stages: Vec::new(),
        units: Vec::new(),
        decisions: Vec::new(),
        schema: task_core::EXECUTION_PLAN_SCHEMA.to_string(),
        rationale: format!("{key} only"),
        work_units: vec![wu_spec(key, &[])],
        phases: Vec::new(),
        children: Vec::new(),
        design_brief: None,
    };
    crate::execution::adopt_plan(
        store,
        task.id,
        spec,
        task_core::PlanOrigin::Fixture,
        None,
        ExecutionLimits::default(),
        OffsetDateTime::now_utc(),
    )
    .expect("adopt plan");
    task
}

fn unit(store: &SqliteStore, task_id: TaskId, key: &str) -> WorkUnitRow {
    store
        .work_units_for(task_id)
        .expect("units")
        .into_iter()
        .find(|u| u.key == key)
        .expect(key)
}

fn unit_keys(store: &SqliteStore, task_id: TaskId) -> Vec<String> {
    let mut keys: Vec<String> = store
        .work_units_for(task_id)
        .expect("units")
        .into_iter()
        .map(|u| u.key)
        .collect();
    keys.sort();
    keys
}

/// 索引の unit `key` の状態だけを events に無い値（`blocked(question)`）に壊す（events は変えない）。
fn corrupt_status(store: &SqliteStore, task_id: TaskId, key: &str) {
    let rows = store
        .work_units_for(task_id)
        .expect("units")
        .into_iter()
        .map(|mut u| {
            if u.key == key {
                u.status = WorkUnitStatus::Blocked;
                u.blocked_reason = Some(WorkUnitBlockedReason::Question);
            }
            u
        })
        .collect();
    store.work_units_replace(task_id, rows).expect("corrupt");
}

/// `RepairScheduled.unit` を足す前の review の repair の行（ADR-0074 付記 2026-12-12 の 4.）。行と、writer が積んでいた
/// `pending → ready` の遷移と欄 `unit` の無い `RepairScheduled` を同じ書き込みに積む。replay はこの行を作れない。
fn legacy_repair_row(store: &SqliteStore, task_id: TaskId, key: &str) {
    let a = unit(store, task_id, "a");
    let mut spec = wu_spec(key, &[]);
    spec.kind = task_core::WorkUnitKind::Repair;
    let repair = WorkUnitRow::new(
        task_core::new_id(),
        task_id.to_string(),
        a.plan_id.clone(),
        a.seq + 1,
        spec,
        WorkUnitStatus::Ready,
        TS.to_string(),
    );
    store
        .work_units_apply(
            task_id,
            vec![repair.clone()],
            vec![],
            vec![
                wu_transitioned(
                    &repair,
                    WorkUnitStatus::Pending,
                    WorkUnitStatus::Ready,
                    "review_repair",
                    None,
                ),
                Event::RepairScheduled {
                    work_unit_id: repair.id.clone(),
                    key: repair.key.clone(),
                    class: "lint".to_string(),
                    origin: task_core::execution::RepairOrigin::Review,
                    unit: None,
                },
            ],
        )
        .expect("legacy repair row");
}

/// events から作れない repair の行を持つ task は、`--apply` で 3 つの表を書き直さない（行も、壊れた別の行もそのまま）。
/// 差はその task の mismatch として返る。同じ呼び出しで、作れない行の無い task は今までどおり書き直す。
#[test]
fn apply_keeps_a_task_whose_work_unit_rows_events_cannot_rebuild() {
    let store = SqliteStore::open_in_memory().expect("open");
    let held = planned_task(&store, "a");
    legacy_repair_row(&store, held.id, "repair-1");
    corrupt_status(&store, held.id, "a");
    let fixed = planned_task(&store, "a");
    let fixed_a = unit(&store, fixed.id, "a").status;
    corrupt_status(&store, fixed.id, "a");

    // --check は今までどおり repair-1 を presence の差（replayed <missing>）として出す。
    let (wu_mm, run_mm, _, _) = check_and_apply_execution(&store, false).expect("check");
    assert_eq!(run_mm, Vec::new(), "the run rows were not corrupted");
    assert!(
        wu_mm.iter().any(|m| m.task_id == held.id
            && m.key == "repair-1"
            && m.field == "presence"
            && m.replayed == "<missing>"
            && m.stored == "present"),
        "{wu_mm:?}"
    );

    let (wu_mm, run_mm, plan_mm, applied) = check_and_apply_execution(&store, true).expect("apply");
    assert_eq!(
        unit_keys(&store, held.id),
        vec!["a".to_string(), "repair-1".to_string()],
        "--apply が events から作れない行を消した"
    );
    assert_eq!(
        unit(&store, held.id, "a").status,
        WorkUnitStatus::Blocked,
        "作れない行のある task は書き直さない"
    );
    let held_diffs: BTreeSet<(TaskId, String, String)> = wu_mm
        .iter()
        .map(|m| (m.task_id, m.key.clone(), m.field.clone()))
        .collect();
    assert_eq!(
        held_diffs,
        BTreeSet::from([
            (held.id, "a".to_string(), "status".to_string()),
            (held.id, "a".to_string(), "blocked_reason".to_string()),
            (held.id, "repair-1".to_string(), "presence".to_string()),
        ]),
        "{wu_mm:?}"
    );
    assert_eq!(run_mm, Vec::new());
    assert_eq!(plan_mm, Vec::new());
    assert_eq!(
        unit(&store, fixed.id, "a").status,
        fixed_a,
        "作れない行の無い task は書き直す"
    );
    // 書き直さなかった task と理由（events から作れない行）が戻り値に出る。
    assert_eq!(
        applied,
        ReplayApplyOutcome {
            rewritten: 1,
            held: vec![ReplayApplyHeld {
                task_id: Some(held.id),
                rows_not_in_events: vec!["work_units:repair-1".to_string()],
            }],
        }
    );
}

/// `runs`・`execution_plans` の作れない行（`WorkerStarted` の無い run の行、`ExecutionPlanned` の無い版の行）も同じ。
#[test]
fn apply_keeps_a_task_whose_run_or_plan_rows_events_cannot_rebuild() {
    let store = SqliteStore::open_in_memory().expect("open");
    let task = planned_task(&store, "a");
    let a = unit(&store, task.id, "a");
    store
        .run_index_start(run_row(
            "r-orphan",
            task.id,
            &a.id,
            1,
            RunIndexStatus::Running,
        ))
        .expect("run row without WorkerStarted");
    let mut plans = store.execution_plan_list(task.id).expect("plans");
    let mut orphan = plans[0].clone();
    orphan.id = "plan-orphan".to_string();
    orphan.version = 2;
    orphan.status = PlanStatus::Superseded;
    plans.push(orphan);
    store
        .execution_plans_replace(task.id, plans)
        .expect("plan row without ExecutionPlanned");

    let (wu_mm, run_mm, plan_mm, applied) = check_and_apply_execution(&store, true).expect("apply");
    assert!(
        store.run_index_get("r-orphan").expect("get").is_some(),
        "--apply が events から作れない run の行を消した"
    );
    assert_eq!(
        store.execution_plan_list(task.id).expect("plans").len(),
        2,
        "--apply が events から作れない版の行を消した"
    );
    assert_eq!(wu_mm, Vec::new());
    // run の差は events から作れない r-orphan の 1 件だけ（全件を比べる）。
    assert_eq!(
        run_mm
            .iter()
            .map(|m| (m.run_id.as_str(), m.field.as_str(), m.replayed.as_str()))
            .collect::<Vec<_>>(),
        vec![("r-orphan", "presence", "<missing>")],
        "{run_mm:?}"
    );
    assert!(
        plan_mm
            .iter()
            .any(|m| m.version == 2 && m.field == "presence" && m.replayed == "<missing>"),
        "{plan_mm:?}"
    );
    assert_eq!(
        applied,
        ReplayApplyOutcome {
            rewritten: 0,
            held: vec![ReplayApplyHeld {
                task_id: Some(task.id),
                rows_not_in_events: vec![
                    "runs:r-orphan".to_string(),
                    "execution_plans:v2".to_string(),
                ],
            }],
        }
    );
}

/// `decisions` も表を丸ごと置き換える（`decisions_replace`）ので、`DecisionRequested` の無い行は同じ消え方をする。
/// その行があれば表を書き直さず（壊れた別の行もそのまま）、差を返す。
#[test]
fn apply_keeps_the_decisions_table_with_a_row_events_cannot_rebuild() {
    let store = SqliteStore::open_in_memory().expect("open");
    let mut root = sample_task(Status::Running);
    root.tree = Some(task_core::TreeInfo::root(root.id));
    store.insert(&root).expect("insert root");
    store
        .append_event(
            root.id,
            &Event::DecisionRequested {
                decision: Box::new(decision_request(&root, "h1", "p2")),
            },
        )
        .expect("decision requested");
    let mut rows = store.decisions_list(None).expect("decisions");
    assert_eq!(rows.len(), 1);
    rows[0].status = task_core::DecisionStatus::Withdrawn;
    rows.push(task_core::DecisionRow::from_request(
        root.id,
        &decision_request(&root, "stray", "p3"),
        TS,
    ));
    store
        .decisions_replace(rows)
        .expect("decision row without DecisionRequested");

    let (mm, applied) = check_and_apply_decisions(&store, true).expect("apply");
    let stored = store.decisions_list(None).expect("decisions");
    assert!(
        stored.iter().any(|d| d.id == "dec-stray"),
        "--apply が events から作れない決定の行を消した"
    );
    assert_eq!(
        stored.iter().find(|d| d.id == "dec-h1").map(|d| d.status),
        Some(task_core::DecisionStatus::Withdrawn),
        "作れない行があれば表を書き直さない"
    );
    let diffs: BTreeSet<(String, String)> =
        mm.iter().map(|m| (m.id.clone(), m.field.clone())).collect();
    assert!(
        diffs.contains(&("dec-stray".to_string(), "presence".to_string()))
            && diffs.contains(&("dec-h1".to_string(), "status".to_string())),
        "{mm:?}"
    );
    assert_eq!(
        applied,
        ReplayApplyOutcome {
            rewritten: 0,
            held: vec![ReplayApplyHeld {
                task_id: None,
                rows_not_in_events: vec!["decisions:dec-stray".to_string()],
            }],
        }
    );
}
