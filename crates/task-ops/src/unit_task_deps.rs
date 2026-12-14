//! ADR 2026-11-11-unit-task-dependencies: 計画の unit の `task:<id>` 依存の事実を読む（store と git の読み取りだけ。LLM・書き込みなし）。
//!
//! 判断は task-core の純粋関数（`resolve_task_dependencies`・`task_dependency_errors`）。ここは事実を集めて渡すだけで、
//! 取り込みの判定は M10 の [`crate::dep_integration::dependency_integration`] をそのまま呼ぶ（判定のコードを写さない）。

use std::collections::BTreeSet;

use task_core::{
    ExecutionPlanSpec, SqliteStore, StoreError, Task, TaskDependencyContext, TaskDependencyError,
    TaskDependencyFact, TaskDependencyResolution, TaskId, WorkUnitRow, WorkUnitStatus,
};

use crate::dep_integration::{DepReader, dependency_integration};

/// 検証の循環の探索で辿る task の上限（深すぎる鎖で採用を止めない。超えた先は辿らない）。
const MAX_CYCLE_WALK: usize = 512;

/// D2: `task` の pending の unit が待つ `task:` 依存を解く（`units` は `task` の `work_units_for`）。依存元は計画を持つ `task`。
/// `reader` は M10 と同じ取り込みの読み（ADR 2026-12-13-tick-git-nfs-stall §21。dispatcher は tick の外の worker の答え、API は
/// その場の読み）。
pub fn resolve_pending_units(
    store: &SqliteStore,
    task: &Task,
    units: &[WorkUnitRow],
    reader: DepReader<'_>,
) -> Result<TaskDependencyResolution, StoreError> {
    let ids: BTreeSet<TaskId> = units
        .iter()
        .filter(|u| u.status == WorkUnitStatus::Pending)
        .flat_map(|u| task_core::unit_task_dependencies(u).collect::<Vec<_>>())
        .collect();
    if ids.is_empty() {
        return Ok(TaskDependencyResolution::default());
    }
    let mut facts = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(dep) = store.get(id)? else {
            continue;
        };
        let integration = dependency_integration(store, task, &dep, reader)?;
        facts.push(TaskDependencyFact {
            task_id: dep.id,
            status: dep.status,
            integration,
        });
    }
    Ok(task_core::resolve_task_dependencies(units, &facts))
}

/// D4: 採用の前の検証。計画を持つ `task` の木（[`own_tree`]）・案件と、依存先から辿れる「待つ」辺（[`waits_on`]）を
/// store から読み、task-core の `task_dependency_errors` に渡す。`task:` 依存の無い計画は何も読まない。
pub fn plan_errors(
    store: &SqliteStore,
    task: &Task,
    spec: &ExecutionPlanSpec,
) -> Result<Vec<TaskDependencyError>, StoreError> {
    let deps = task_core::plan_task_dependencies(spec);
    if deps.is_empty() {
        return Ok(Vec::new());
    }
    let mut ctx = TaskDependencyContext {
        project: task.project_id,
        own_tree: own_tree(store, task)?,
        ..Default::default()
    };
    let mut queue: Vec<TaskId> = Vec::new();
    for id in deps.iter().filter_map(|(_, _, id)| *id) {
        if ctx.targets.contains_key(&id) {
            continue;
        }
        if let Some(t) = store.get(id)? {
            ctx.targets.insert(t.id, t.project_id);
            queue.push(t.id);
        }
    }
    let mut seen: BTreeSet<TaskId> = queue.iter().copied().collect();
    while let Some(id) = queue.pop() {
        if ctx.waits_on.len() >= MAX_CYCLE_WALK {
            break;
        }
        let edges = waits_on(store, id)?;
        for next in &edges {
            if seen.insert(*next) && !ctx.own_tree.contains(next) {
                queue.push(*next);
            }
        }
        ctx.waits_on.insert(id, edges);
    }
    Ok(task_core::task_dependency_errors(spec, &ctx))
}

/// D4: 計画を持つ `task` の木。自分、祖先（`parent_id` と木の親〈`tree.parent_unit`〉を辿る。委譲の親を含む）、子孫
/// （`children` を辿る。委譲の子と木の子）、自分と祖先が属する木の節点（`tree_tasks`。採用で `parent_id` を書き換えない子を
/// 含む）。祖先は子孫の完了を待つので、祖先を指す依存は必ず循環する。委譲の兄弟（同じ親の別の子）は入らない（木の外の task）。
fn own_tree(store: &SqliteStore, task: &Task) -> Result<BTreeSet<TaskId>, StoreError> {
    let parents = |t: &Task| {
        t.parent_id
            .into_iter()
            .chain(task_core::tree::tree_parent(t))
    };
    let mut tree = BTreeSet::from([task.id]);
    let mut roots = BTreeSet::from([task_core::tree::root_id_of(task)]);
    let mut up: Vec<TaskId> = parents(task).collect();
    while let Some(id) = up.pop() {
        if tree.len() >= MAX_CYCLE_WALK || !tree.insert(id) {
            continue;
        }
        if let Some(t) = store.get(id)? {
            roots.insert(task_core::tree::root_id_of(&t));
            up.extend(parents(&t));
        }
    }
    for root in roots {
        tree.extend(store.tree_tasks(root)?.into_iter().map(|t| t.id));
    }
    // 木の節点として先に入った子の下（その子の委譲の子）も辿るので、訪問は `tree` と別に数える。
    let mut visited = BTreeSet::from([task.id]);
    let mut down = vec![task.id];
    while let Some(id) = down.pop() {
        for child in store.children(id)? {
            tree.insert(child.id);
            if visited.insert(child.id) {
                down.push(child.id);
            }
        }
    }
    Ok(tree)
}

/// `id` が待つ task: `depends_on`、委譲の子と木の子（`children`。親は子の完了を待つ）、有効な計画の終端でない unit の
/// `task:` 依存と kind task の unit の子（採用で `parent_id` を書き換えない子を含む）。
fn waits_on(store: &SqliteStore, id: TaskId) -> Result<Vec<TaskId>, StoreError> {
    let Some(t) = store.get(id)? else {
        return Ok(Vec::new());
    };
    let mut out: BTreeSet<TaskId> = t.depends_on.iter().copied().collect();
    out.extend(store.children(id)?.into_iter().map(|c| c.id));
    for u in store.work_units_for(id)? {
        if u.status.is_active() && !u.status.is_terminal() {
            out.extend(task_core::unit_task_dependencies(&u));
            out.extend(
                u.child_task_id
                    .as_deref()
                    .and_then(|c| c.parse::<TaskId>().ok()),
            );
        }
    }
    Ok(out.into_iter().collect())
}
