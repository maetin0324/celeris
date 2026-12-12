//! 段の統合の repair WU の行の組み立て（ADR-0079 付記 2026-12-10 1. と 3. の表の 5）。
//!
//! `Dispatcher::add_integration_repair`（統合の merge の衝突・統合後の検査の不合格）が使う組み立て関数を、試験（`replan_repair_tests`）
//! が同じ書き込みの口（`task_core::store::work_units_judge_node_tx` + `decision::hold::judge_hold`）に渡せるよう task-ops に置く。
//! 試験に組み立てを写さない（同じ入出力の経路を二重に持たない）。

use task_core::{Event, TaskId, WorkUnitRow, WorkUnitSpec, WorkUnitStatus};

/// 統合 WU `integ_id` に repair WU（`spec`）を足す組み立て関数を返す（`task_core::store::Build` に渡す形）。
///
/// 組み立て関数は書き込みの transaction の中で読んだ節点の unit の行を受け、統合 WU がまだ `running` のときだけ次を返す
/// （`running` でなければ何も書かない）:
/// - 足す行: repair WU の行（`ready`。統合 WU の `plan_id` と `seq` を使う）。
/// - 書き換える行: 統合 WU を `pending` に戻し lease を外し、`depends_on` と `spec.depends_on` の末尾に repair の key を足した行
///   （既にあれば足さない）。
/// - event: 統合 WU の `running` → `pending`（`reason`）、repair WU の `pending` → `ready`（`integration_repair`）、
///   `RepairScheduled`（`class`、origin `Integration`、`unit` は足す行。replay が行を作る。ADR-0074 付記 2026-12-12）。
///
/// 待ち（決定の `needed_before`）の止めは呼び出し側が口（`judge_hold`）で同じ transaction の中で当てる。
pub fn integration_repair_build<'a>(
    task_id: TaskId,
    integ_id: &'a str,
    spec: &'a WorkUnitSpec,
    class: &'a str,
    reason: &'a str,
    now: &'a str,
) -> impl Fn(&[WorkUnitRow]) -> (Vec<WorkUnitRow>, Vec<WorkUnitRow>, Vec<Event>) + 'a {
    move |units: &[WorkUnitRow]| {
        let Some(cur) = units
            .iter()
            .find(|u| u.id == integ_id && u.status == WorkUnitStatus::Running)
        else {
            return (Vec::new(), Vec::new(), Vec::new());
        };
        let key = &spec.key;
        let row = WorkUnitRow::new(
            task_core::new_id(),
            task_id.to_string(),
            cur.plan_id.clone(),
            cur.seq,
            spec.clone(),
            WorkUnitStatus::Ready,
            now.to_string(),
        );
        let mut pending = cur.clone();
        pending.status = WorkUnitStatus::Pending;
        pending.clear_lease();
        pending.updated_at = now.to_string();
        if !pending.depends_on.contains(key) {
            pending.depends_on.push(key.clone());
            pending.spec.depends_on.push(key.clone());
        }
        let events = vec![
            Event::WorkUnitTransitioned {
                work_unit_id: cur.id.clone(),
                key: cur.key.clone(),
                from: WorkUnitStatus::Running,
                to: WorkUnitStatus::Pending,
                reason: reason.to_string(),
                run_id: None,
            },
            Event::WorkUnitTransitioned {
                work_unit_id: row.id.clone(),
                key: row.key.clone(),
                from: WorkUnitStatus::Pending,
                to: WorkUnitStatus::Ready,
                reason: "integration_repair".to_string(),
                run_id: None,
            },
            Event::RepairScheduled {
                work_unit_id: row.id.clone(),
                key: row.key.clone(),
                class: class.to_string(),
                origin: task_core::execution::RepairOrigin::Integration,
                unit: Some(Box::new(task_core::execution::RepairUnit::of(&row))),
            },
        ];
        (vec![row], vec![pending], events)
    }
}
