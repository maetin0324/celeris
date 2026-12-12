//! ADR-0079 付記（2026-12-10）の判定の口（`Judge`）の試験（名前は `judged_write_` で始める）。
//!
//! 守る不変条件: writer の IMMEDIATE transaction の中で store が読んだ決定・events を口に渡し、口が返した行・event を
//! 同じ transaction で書く。transaction の開始より前に commit された決定は口から見え、writer の遷移と口の足した遷移は
//! 1 回の commit で events に並ぶ（途中の状態は他の接続から見えない）。store は決定を解釈しない（口の中身は呼び出し側）。
//! 既存の試験は口を持たない書き込み（`work_unit_transition`・`recover_work_unit` の旧い形）だけで、決定を読んで行を
//! 書き換える経路を区別できない。

use std::cell::RefCell;

use crate::decision::{
    CostOfReversal, DecisionKind, DecisionOption, DecisionOrigin, DecisionPathEntry,
    DecisionRaisedBy, DecisionRequest, DecisionStatus,
};
use crate::execution_plan::{WorkUnitBlockedReason, WorkUnitRow, WorkUnitStatus};
use crate::model::{Event, TaskId};
use crate::store::tests::adopt_sample_plan_with_running_task;
use crate::store::{JudgeContext, SqliteStore, StoreError, work_units_judge_node_tx};

fn raise(store: &SqliteStore, task_id: TaskId, needed_before: &str) {
    let opt = |k: &str| DecisionOption {
        key: k.into(),
        label: k.into(),
        consequence: None,
    };
    let request = DecisionRequest {
        id: "01DEC".into(),
        key: "w".into(),
        kind: DecisionKind::Choice,
        question: "q".into(),
        options: vec![opt("a"), opt("b")],
        recommended: "a".into(),
        cost_of_reversal: CostOfReversal::Low,
        cost_note: None,
        needed_before: vec![needed_before.into()],
        path: vec![DecisionPathEntry {
            task_id,
            title: "root".into(),
            stage: None,
            unit: None,
        }],
        raised_by: DecisionRaisedBy {
            task_id,
            run_id: None,
            origin: DecisionOrigin::Planner,
        },
        status: DecisionStatus::Open,
        answer: None,
        withdrawn_reason: None,
    };
    store
        .append_event(
            task_id,
            &Event::DecisionRequested {
                decision: Box::new(request),
            },
        )
        .unwrap();
}

/// 口の例: 決定が `needed_before` に unit の key を持てば `blocked(decision)` にして遷移を足す。
fn hold_if_named(
    seen: &RefCell<Vec<usize>>,
) -> impl Fn(&JudgeContext, WorkUnitRow, Vec<Event>) -> (WorkUnitRow, Vec<Event>) + '_ {
    move |ctx, mut row, mut events| {
        seen.borrow_mut().push(ctx.decisions.len());
        if ctx
            .decisions
            .iter()
            .any(|d| d.request.needed_before.contains(&row.key))
        {
            events.push(Event::WorkUnitTransitioned {
                work_unit_id: row.id.clone(),
                key: row.key.clone(),
                from: row.status,
                to: WorkUnitStatus::Blocked,
                reason: "decision".into(),
                run_id: None,
            });
            row.status = WorkUnitStatus::Blocked;
            row.blocked_reason = Some(WorkUnitBlockedReason::Decision);
        }
        (row, events)
    }
}

/// `wu-a` を run で `running` にする（lease を取る）。
fn start_a(store: &SqliteStore, task_id: TaskId) {
    assert!(
        store
            .acquire_work_unit_lease(
                task_id,
                "wu-a",
                "run-1",
                std::time::Duration::from_secs(600),
                None,
                None
            )
            .unwrap()
            .is_some()
    );
}

fn transitions(
    store: &SqliteStore,
    task_id: TaskId,
) -> Vec<(WorkUnitStatus, WorkUnitStatus, String)> {
    store
        .events_for(task_id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkUnitTransitioned {
                key,
                from,
                to,
                reason,
                ..
            } if key == "a" && reason != "dispatch" => Some((from, to, reason)),
            _ => None,
        })
        .collect()
}

#[test]
fn judged_write_recover_holds_in_the_same_transaction() {
    let store = SqliteStore::open_in_memory().unwrap();
    let task = adopt_sample_plan_with_running_task(&store);
    start_a(&store, task.id);
    raise(&store, task.id, "a");
    let expected = store.work_unit_get("wu-a").unwrap().unwrap();
    assert_eq!(expected.status, WorkUnitStatus::Running);
    let seen = RefCell::new(Vec::new());
    assert!(
        store
            .recover_work_unit(task.id, &expected, "aborted", &hold_if_named(&seen))
            .unwrap()
    );
    // 口は、transaction の前に commit された決定を読んだ。
    assert_eq!(*seen.borrow(), vec![1]);
    let after = store.work_unit_get("wu-a").unwrap().unwrap();
    assert_eq!(after.status, WorkUnitStatus::Blocked);
    assert_eq!(after.blocked_reason, Some(WorkUnitBlockedReason::Decision));
    assert_eq!(after.lease_run_id, None);
    // 回収の遷移の直後に止めの遷移（`from` は回収の後の状態）。
    assert_eq!(
        transitions(&store, task.id),
        vec![
            (
                WorkUnitStatus::Running,
                WorkUnitStatus::Ready,
                "aborted".into()
            ),
            (
                WorkUnitStatus::Ready,
                WorkUnitStatus::Blocked,
                "decision".into()
            ),
        ]
    );
}

#[test]
fn judged_write_recover_without_a_hold_writes_the_writers_row() {
    let store = SqliteStore::open_in_memory().unwrap();
    let task = adopt_sample_plan_with_running_task(&store);
    start_a(&store, task.id);
    raise(&store, task.id, "b");
    let expected = store.work_unit_get("wu-a").unwrap().unwrap();
    let seen = RefCell::new(Vec::new());
    assert!(
        store
            .recover_work_unit(task.id, &expected, "aborted", &hold_if_named(&seen))
            .unwrap()
    );
    assert_eq!(
        store.work_unit_get("wu-a").unwrap().unwrap().status,
        WorkUnitStatus::Ready
    );
    assert_eq!(transitions(&store, task.id).len(), 1);
}

#[test]
fn judged_write_stale_recover_does_not_call_the_judge() {
    let store = SqliteStore::open_in_memory().unwrap();
    let task = adopt_sample_plan_with_running_task(&store);
    start_a(&store, task.id);
    raise(&store, task.id, "a");
    let mut stale = store.work_unit_get("wu-a").unwrap().unwrap();
    stale.updated_at = "2000-01-01T00:00:00Z".into();
    let seen = RefCell::new(Vec::new());
    assert!(
        !store
            .recover_work_unit(task.id, &stale, "aborted", &hold_if_named(&seen))
            .unwrap()
    );
    assert!(seen.borrow().is_empty());
    assert!(transitions(&store, task.id).is_empty());
}

/// 守る不変条件: store の外の writer が外で組んだ遷移（書き換える行の行き先と `WorkUnitTransitioned`）は、
/// [`work_units_judge_node_tx`] の組み立て関数が transaction の中で読んだ行に行き先だけを当てて書き（dispatch の
/// `hold::transitions_build` と同じ形）、その行と event は口に通る（口の足した止めの遷移が writer の遷移の後ろに並ぶ）。
/// 外で組んだ行をそのまま受ける公開の口は無い（核は store の中だけ）。
#[test]
fn judged_write_update_applies_the_judge_to_the_row_and_events() {
    let store = SqliteStore::open_in_memory().unwrap();
    let task = adopt_sample_plan_with_running_task(&store);
    raise(&store, task.id, "b");
    // wu-b は ready（key b）。writer が `needs_continuation` で書くつもりの行に口が止めを足す。
    let mut row = store.work_unit_get("wu-b").unwrap().unwrap();
    let from = row.status;
    row.status = WorkUnitStatus::NeedsContinuation;
    let write = Event::WorkUnitTransitioned {
        work_unit_id: row.id.clone(),
        key: "b".into(),
        from,
        to: WorkUnitStatus::NeedsContinuation,
        reason: "test".into(),
        run_id: None,
    };
    // 外で組んだ行は unit の特定と行き先にだけ使い、書く行は transaction の中で読んだ行から組む。
    let build = |units: &[WorkUnitRow]| {
        let updated: Vec<WorkUnitRow> = units
            .iter()
            .filter(|u| u.id == row.id && u.status == from)
            .map(|u| WorkUnitRow {
                status: row.status,
                ..u.clone()
            })
            .collect();
        let events = if updated.is_empty() {
            Vec::new()
        } else {
            vec![write.clone()]
        };
        (Vec::new(), updated, events)
    };
    let seen = RefCell::new(Vec::new());
    store
        .write_tx(|tx| work_units_judge_node_tx(tx, task.id, &build, &hold_if_named(&seen)))
        .map_err(|e: StoreError| e)
        .unwrap();
    let after = store.work_unit_get("wu-b").unwrap().unwrap();
    assert_eq!(after.status, WorkUnitStatus::Blocked);
    let moves: Vec<_> = store
        .events_for(task.id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkUnitTransitioned { key, to, .. } if key == "b" => Some(to),
            _ => None,
        })
        .collect();
    assert_eq!(
        moves,
        vec![WorkUnitStatus::NeedsContinuation, WorkUnitStatus::Blocked]
    );
}

/// 守る不変条件（`work_units_judge_node_tx`。ADR-0079 付記 2026-12-10 1.）: 組み立て関数は writer の IMMEDIATE transaction の
/// 中で読んだ節点の unit を受け、書く行はそこから組まれる。外で読んだ後に他の writer が commit した状態（ここでは dispatch が
/// `wu-b` の lease を取った `running`）は組み立てに見え、外で読んだ古い行（`ready`）で書き戻されない。
/// 既存の試験で検出できない理由: 既存の `judged_write_*` は呼び出し側が組んだ行を渡す形（判定つきの書き込みの核
/// `work_units_apply_judged_tx`・`recover_work_unit`）だけで、書く行を transaction の外で読んだか中で読んだかを区別できない。
#[test]
fn judged_write_judge_node_builds_from_the_rows_read_in_the_transaction() {
    let store = SqliteStore::open_in_memory().unwrap();
    let task = adopt_sample_plan_with_running_task(&store);
    raise(&store, task.id, "b");
    let read_outside = store.work_unit_get("wu-b").unwrap().unwrap();
    assert_eq!(read_outside.status, WorkUnitStatus::Ready);
    // 外の読みの後・書き込みの transaction の前に、他の writer（dispatch）が wu-b を走らせる。
    let leased = store
        .acquire_work_unit_lease(
            task.id,
            "wu-b",
            "run-b",
            std::time::Duration::from_secs(600),
            None,
            None,
        )
        .unwrap();
    assert!(leased.is_some());
    // 組み立て: 読んだ行のうち `ready` の b を止める（決定を出す側の口と同じ形）。
    let built = RefCell::new(Vec::new());
    let build = |units: &[WorkUnitRow]| {
        built
            .borrow_mut()
            .extend(units.iter().map(|u| (u.key.clone(), u.status)));
        let updated = units
            .iter()
            .filter(|u| u.key == "b" && u.status == WorkUnitStatus::Ready)
            .map(|u| WorkUnitRow {
                status: WorkUnitStatus::Blocked,
                blocked_reason: Some(WorkUnitBlockedReason::Decision),
                ..u.clone()
            })
            .collect();
        (Vec::new(), updated, Vec::new())
    };
    let judged = RefCell::new(Vec::new());
    store
        .write_tx(|tx| work_units_judge_node_tx(tx, task.id, &build, &hold_if_named(&judged)))
        .unwrap();
    assert_eq!(
        *built.borrow(),
        vec![
            ("a".to_string(), WorkUnitStatus::Ready),
            ("b".to_string(), WorkUnitStatus::Running)
        ],
        "the builder sees the rows as of the writer's transaction"
    );
    assert!(judged.borrow().is_empty(), "no row built, none judged");
    let after = store.work_unit_get("wu-b").unwrap().unwrap();
    assert_eq!(
        (after.status, after.lease_run_id.as_deref()),
        (WorkUnitStatus::Running, Some("run-b")),
        "the running row is not written back from the row read outside"
    );
}

/// 守る不変条件（`work_units_judge_node_tx`）: 組み立て関数が返した行と event は、`work_units_apply_judged_tx` と同じく 1 行ずつ
/// 口に通され（口は transaction の前に commit された決定を読む）、組み立ての event の後ろに口の遷移が並んで 1 回で commit する。
/// 既存の試験で検出できない理由: 組み立て関数を受ける書き込みはこの試験で初めて口に通す。
#[test]
fn judged_write_judge_node_passes_the_built_rows_through_the_judge() {
    let store = SqliteStore::open_in_memory().unwrap();
    let task = adopt_sample_plan_with_running_task(&store);
    raise(&store, task.id, "b");
    let build = |units: &[WorkUnitRow]| {
        let b = units.iter().find(|u| u.key == "b").cloned();
        let (updated, events) = b
            .map(|row| {
                let write = Event::WorkUnitTransitioned {
                    work_unit_id: row.id.clone(),
                    key: row.key.clone(),
                    from: row.status,
                    to: WorkUnitStatus::NeedsContinuation,
                    reason: "test".into(),
                    run_id: None,
                };
                let row = WorkUnitRow {
                    status: WorkUnitStatus::NeedsContinuation,
                    ..row
                };
                (vec![row], vec![write])
            })
            .unwrap_or_default();
        (Vec::new(), updated, events)
    };
    let seen = RefCell::new(Vec::new());
    store
        .write_tx(|tx| work_units_judge_node_tx(tx, task.id, &build, &hold_if_named(&seen)))
        .unwrap();
    assert_eq!(*seen.borrow(), vec![1]);
    let after = store.work_unit_get("wu-b").unwrap().unwrap();
    assert_eq!(
        (after.status, after.blocked_reason),
        (
            WorkUnitStatus::Blocked,
            Some(WorkUnitBlockedReason::Decision)
        )
    );
    let moves: Vec<_> = store
        .events_for(task.id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkUnitTransitioned { key, to, .. } if key == "b" => Some(to),
            _ => None,
        })
        .collect();
    assert_eq!(
        moves,
        vec![WorkUnitStatus::NeedsContinuation, WorkUnitStatus::Blocked]
    );
}
