//! ADR 2026-10-11-task-wait-reasons D3〜D5: 一覧・詳細・木の応答に載せる task の待ちの理由（`waits`）を組む。
//!
//! DB の理由は task-core の `db_waits`（`SqliteStore::db_waits_for`）と `plan_waits`、人の gate（D12）は events を
//! 読む [`human_gate_waits`]、dispatcher のメモリの理由は `DaemonSnapshot.task_waits`（[`MemoryWaits`]）から合わせる。
//! どれも決定的（LLM なし）で、dispatcher と同じ関数を呼ぶ。画面用の別の推測は作らない。

use std::collections::HashMap;

use task_core::{
    ChildFacts, DecisionKind, DecisionStatus, Event, ExecutionPlanRow, HumanGateKind, SqliteStore,
    StageReview, Status, Task, TaskId, TaskWait, WorkUnitRow,
};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::OpsError;
use crate::daemon::DaemonSnapshot;
use crate::dep_integration::{DepIntegrationReads, DepReader};

/// DB の外から渡す待ちの材料: dispatcher のメモリの見送り理由（task ごとに 1 件。`DaemonSnapshot.task_waits` の写し）と、
/// 実効の `max_parallel_child_tasks`（ADR 2026-11-24-paused-children-free-child-slots D3。`None` なら枠の待ちを推測しない）と、
/// 依存先の取り込みの読み手（ADR 2026-12-13-tick-git-nfs-stall §21。`None` ならその場で git を読む）。
#[derive(Debug, Clone, Default)]
pub struct MemoryWaits<'a> {
    waits: HashMap<TaskId, TaskWait>,
    child_slot_limit: Option<usize>,
    dep_reader: Option<DepReader<'a>>,
}

impl<'a> MemoryWaits<'a> {
    /// D4: snapshot が古すぎない（`last_tick_at` から `tick_ms × 10` 以内）ときだけ使う。古ければ空（推測しない）。
    pub fn from_snapshot(snapshot: Option<&DaemonSnapshot>, now: OffsetDateTime) -> Self {
        let Some(s) = snapshot else {
            return Self::default();
        };
        let Ok(last) = OffsetDateTime::parse(&s.last_tick_at, &Rfc3339) else {
            return Self::default();
        };
        let window =
            time::Duration::milliseconds(s.tick_ms.saturating_mul(10).min(i64::MAX as u64) as i64);
        if now - last > window {
            return Self::default();
        }
        Self {
            waits: s
                .task_waits
                .iter()
                .map(|w| (w.task_id, w.wait.clone()))
                .collect(),
            ..Self::default()
        }
    }

    /// dispatcher が自分のメモリの理由をそのまま渡す（ADR 2026-10-27-project-stagnation-inbox D1 の `task_unscheduled`）。
    pub fn from_waits(waits: impl IntoIterator<Item = (TaskId, TaskWait)>) -> Self {
        Self {
            waits: waits.into_iter().collect(),
            ..Self::default()
        }
    }

    /// ADR 2026-12-13-tick-git-nfs-stall §21: dispatcher の tick の読み手（停滞の判定）が自分の依存先の取り込みの読み手を渡す。
    /// `task:` 依存の取り込みは tick の外の worker の答えを読み、答えが無ければ `reading` の待ちにする（tick の thread で git を
    /// 待たない）。渡さない読み手（API の一覧・詳細・受信箱）はその場で git を読む。
    pub fn with_dep_reader(mut self, reader: DepReader<'a>) -> Self {
        self.dep_reader = Some(reader);
        self
    }

    /// ADR 2026-11-24-paused-children-free-child-slots D3: daemon と同じ実効の `max_parallel_child_tasks`（API は
    /// `ApiState` の `tree_limits`、dispatcher は自分の config）。渡したときだけ `plan_waits` が `child_slot` を出す。
    pub fn with_child_slot_limit(mut self, limit: usize) -> Self {
        self.child_slot_limit = Some(limit);
        self
    }

    pub fn get(&self, id: TaskId) -> Option<&TaskWait> {
        self.waits.get(&id)
    }
}

/// `ready && waits が空`（D5。web は再計算しない）。
pub fn is_runnable(task: &Task, waits: &[TaskWait]) -> bool {
    task.status == Status::Ready && waits.is_empty()
}

/// D12: 人の gate（計画の承認・段の `review: human`・途中確認）。dispatcher の `human_gate_hold` もこの結果が
/// 空でないかで unit を止める（判定は 1 か所）。`plan` はその task の有効な計画、`events` はその task の events。
/// - 有効な計画の版が PlanGate を通っていない（`PlanGateState::Pending`）か、計画の承認待ちで止まっている
///   → `PlanApproval`。
/// - 段の後で止まっている（`phase_gate::is_awaiting_human`）→ 直近の `PhaseReported.phase` が /3 の計画の段で
///   `review: human` なら `StageReview{stage: 段 key}`、そうでなければ（/2 の `pause_after` など）
///   `PhaseCheckpoint{stage: phase}`。どちらも既存の事実だけで決め、推測しない。
pub fn human_gate_waits(
    task: &Task,
    plan: Option<&ExecutionPlanRow>,
    events: &[(u64, Event)],
) -> Vec<TaskWait> {
    let plan_pending =
        plan.is_some_and(|p| !crate::plan_gate::plan_gate_state(p, events).allows_dispatch());
    if plan_pending || crate::plan_gate::is_awaiting_plan_approval(task, events) {
        return vec![TaskWait::HumanGate {
            gate: HumanGateKind::PlanApproval,
            stage: None,
        }];
    }
    if !crate::phase_gate::is_awaiting_human(task, events) {
        return Vec::new();
    }
    let phase = events.iter().rev().find_map(|(_, e)| match e {
        Event::PhaseReported { report, .. } => Some(report.phase.clone()),
        _ => None,
    });
    let stage_review = phase.as_deref().is_some_and(|key| {
        plan.is_some_and(|p| {
            p.spec.schema == task_core::EXECUTION_PLAN_SCHEMA_V3
                && p.spec
                    .stages
                    .iter()
                    .any(|s| s.key == key && s.review == StageReview::Human)
        })
    });
    let gate = if stage_review {
        HumanGateKind::StageReview
    } else {
        HumanGateKind::PhaseCheckpoint
    };
    vec![TaskWait::HumanGate { gate, stage: phase }]
}

/// D11: 節点の未回答の `needed_before: self` の決定の key（dispatcher の `decision_self_hold` と同じ条件）。
fn open_self_decision_keys(rows: &[task_core::DecisionRow], task_id: TaskId) -> Vec<String> {
    rows.iter()
        .filter(|d| {
            d.task_id == task_id
                && d.status == DecisionStatus::Open
                && d.kind != DecisionKind::Limit
                && d.needed_before
                    .iter()
                    .any(|n| n == task_core::decision::NEEDED_BEFORE_SELF)
        })
        .map(|d| d.key.clone())
        .collect()
}

/// 計画の子 task の事実（`child_task_id` と `child-<key>` のラベルを持つ子）。
fn child_facts(
    store: &SqliteStore,
    task: &Task,
    units: &[WorkUnitRow],
    children_by_parent: &HashMap<TaskId, Vec<&Task>>,
) -> Result<Vec<ChildFacts>, OpsError> {
    let mut out: Vec<ChildFacts> = children_by_parent
        .get(&task.id)
        .map(|v| {
            v.iter()
                .map(|c| ChildFacts {
                    task_id: c.id,
                    status: c.status,
                    labels: c.labels.clone(),
                    self_paused: c.paused_at.is_some(),
                })
                .collect()
        })
        .unwrap_or_default();
    for u in units {
        let Some(id) = u
            .child_task_id
            .as_deref()
            .and_then(|s| s.parse::<TaskId>().ok())
        else {
            continue;
        };
        if out.iter().any(|c| c.task_id == id) {
            continue;
        }
        if let Some(c) = store.get(id)? {
            out.push(ChildFacts {
                task_id: c.id,
                status: c.status,
                labels: c.labels.clone(),
                self_paused: c.paused_at.is_some(),
            });
        }
    }
    Ok(out)
}

/// 計画の待ち（D7〜D11・D13）。`units` はその task の `work_units_for`。
fn plan_waits_of(
    store: &SqliteStore,
    task: &Task,
    units: &[WorkUnitRow],
    children_by_parent: &HashMap<TaskId, Vec<&Task>>,
    decisions: &mut HashMap<TaskId, Vec<task_core::DecisionRow>>,
    child_slot_limit: Option<usize>,
    reader: DepReader<'_>,
) -> Result<Vec<TaskWait>, OpsError> {
    let root = task_core::tree::root_id_of(task);
    if let std::collections::hash_map::Entry::Vacant(e) = decisions.entry(root) {
        e.insert(store.decisions_list(Some(root))?);
    }
    let keys = decisions
        .get(&root)
        .map(|rows| open_self_decision_keys(rows, task.id))
        .unwrap_or_default();
    if units.is_empty() && keys.is_empty() {
        return Ok(Vec::new());
    }
    let children = child_facts(store, task, units, children_by_parent)?;
    let mut waits = task_core::plan_waits(units, &children, &keys, child_slot_limit);
    // ADR 2026-11-11-unit-task-dependencies D5（M11）: pending の unit が `task:<id>` で待つ木の外の task（DB と、M10 と同じ
    // git の祖先判定をその場で読む。`task:` の依存が無ければ何も読まない）。
    let task_deps = crate::unit_task_deps::resolve_pending_units(store, task, units, reader)?;
    waits.extend(task_deps.first_wait());
    Ok(waits)
}

/// D3/D5: task ごとの `waits`（DB → 計画 → 人の gate → メモリの順。終端の task は空）。
/// `all_tasks` は子の事実を引くための全件（一覧で既に読んだ `list(None)`）。
pub fn task_waits(
    store: &SqliteStore,
    tasks: &[Task],
    all_tasks: &[Task],
    memory: &MemoryWaits,
) -> Result<HashMap<TaskId, Vec<TaskWait>>, OpsError> {
    let live: Vec<Task> = tasks
        .iter()
        .filter(|t| !t.status.is_terminal())
        .cloned()
        .collect();
    let mut out: HashMap<TaskId, Vec<TaskWait>> =
        tasks.iter().map(|t| (t.id, Vec::new())).collect();
    if live.is_empty() {
        return Ok(out);
    }
    let mut db = store.db_waits_for(&live)?;
    let mut children_by_parent: HashMap<TaskId, Vec<&Task>> = HashMap::new();
    for t in all_tasks {
        if let Some(p) = task_core::wait::parent_of(t) {
            children_by_parent.entry(p).or_default().push(t);
        }
    }
    let mut decisions = HashMap::new();
    // ADR 2026-12-13-tick-git-nfs-stall §21: dispatcher の読み手は渡された worker の答えを読む。渡さない読み手（API の一覧・
    // 詳細・受信箱）はその場で git を読む（1 回の呼び出しの中で取り込み済みの答えを共有する）。
    let reads = DepIntegrationReads::default();
    let reader = memory
        .dep_reader
        .unwrap_or_else(|| DepReader::inline(&reads));
    for task in &live {
        let mut waits = db.remove(&task.id).unwrap_or_default();
        let units = store.work_units_for(task.id)?;
        waits.extend(plan_waits_of(
            store,
            task,
            &units,
            &children_by_parent,
            &mut decisions,
            memory.child_slot_limit,
            reader,
        )?);
        let plan = store.execution_plan_active(task.id)?;
        waits.extend(human_gate_waits(
            task,
            plan.as_ref(),
            &store.events_for(task.id)?,
        ));
        if let Some(w) = memory.get(task.id)
            && !waits.contains(w)
        {
            waits.push(w.clone());
        }
        out.insert(task.id, waits);
    }
    Ok(out)
}

/// 1 件分（詳細・木の節点）。
pub fn task_waits_one(
    store: &SqliteStore,
    task: &Task,
    memory: &MemoryWaits,
) -> Result<Vec<TaskWait>, OpsError> {
    if task.status.is_terminal() {
        return Ok(Vec::new());
    }
    let children: Vec<Task> = store
        .list_page(
            &task_core::ListFilter {
                parent_id: Some(task.id),
                ..Default::default()
            },
            task_core::ListOrder::CreatedDesc,
            None,
            10_000,
        )?
        .items;
    let mut all = children;
    all.push(task.clone());
    Ok(task_waits(store, std::slice::from_ref(task), &all, memory)?
        .remove(&task.id)
        .unwrap_or_default())
}

#[cfg(test)]
mod tests;
