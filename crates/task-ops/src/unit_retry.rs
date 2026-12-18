//! ADR 2026-12-16-blocked-infra-unit-retry: 木の子の基盤の失敗で `blocked(infra)` になった kind task の unit のやり直し。
//!
//! - [`retry_blocked_unit`]: 人のやり直し（`POST /tasks/{id}/work-units/{wu_id}/retry`。D1〜D3）。子が reviewer に判定されずに終わり
//!   rereview できるなら同じ子の判定だけを、それ以外は同じ unit から新しい子で、やり直す。
//! - [`recreated_child`]: 失敗した子の unit から次の子を組み立てる。daemon の自動の作り直し（ADR-0079 D9。task-dispatch の
//!   `tree_child_infra`）も同じものを使う。
//! - [`resume_unit_tx`]: `blocked(infra)` の unit を `running` に戻す 1 つの書き込み。人のやり直しと、子の直接の rereview・reopen への
//!   追従（D4。`tree_child_infra::following_units`）が使う。

use rusqlite::Connection;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use task_core::{
    Event, ExecutionPlanRow, GenreSpec, RoleSpec, RunIndexRole, RunIndexStatus, SqliteStore,
    Status, StoreError, Task, TaskId, Trigger, WorkUnitBlockedReason, WorkUnitKind, WorkUnitRow,
    WorkUnitStatus,
};
use time::OffsetDateTime;

use crate::OpsError;

/// `POST /tasks/{id}/work-units/{wu_id}/retry` の本文（省略可）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnitRetryBody {
    /// 見ている unit の子 task の id。今の子と違えば 409（その間に別のやり直しで子が替わった）。省略すると照合しない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_child_task_id: Option<TaskId>,
}

/// やり直しの形（D2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UnitRetryAction {
    /// 同じ子の判定だけをやり直した（worker run は起きない）。
    Rereview,
    /// 同じ unit から新しい子 task を作った。
    Recreate,
}

/// `POST /tasks/{id}/work-units/{wu_id}/retry` の応答。unit は `running` になっている。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UnitRetryResult {
    /// 計画を持つ task（親）。
    pub task_id: TaskId,
    pub work_unit_id: String,
    pub unit_key: String,
    pub action: UnitRetryAction,
    /// これから走る子 task（`rereview` なら `previous_child_task_id` と同じ）。
    pub child_task_id: TaskId,
    /// 基盤の失敗で終わっていた子 task。
    pub previous_child_task_id: TaskId,
}

/// [`retry_blocked_unit`] の要求。
pub struct UnitRetryRequest<'a> {
    pub task_id: TaskId,
    pub work_unit_id: &'a str,
    pub expected_child_task_id: Option<TaskId>,
    /// やり直した主体（`human:<name>` など）。
    pub by: &'a str,
}

/// [`recreated_child`] の結果（まだ書いていない）。
pub struct RecreatedChild {
    pub child: Task,
    /// `running`・`child_task_id` = 新しい子の unit の行。
    pub unit: WorkUnitRow,
    /// 親の events に積む `ChildTaskCreated`。
    pub created: Event,
    /// 同じ unit から作る何回目の子か。
    pub attempt: u32,
}

/// 木の子の基盤の失敗で止まった unit か。
pub fn is_blocked_infra(u: &WorkUnitRow) -> bool {
    u.kind == WorkUnitKind::Task
        && u.status == WorkUnitStatus::Blocked
        && u.blocked_reason == Some(WorkUnitBlockedReason::Infra)
}

/// 失敗した子 `failed` の unit `unit` から次の子を組み立てる（attempt + 1、基点は失敗した子と同じ。親のブランチは段階の途中では
/// 動かない〈ADR-0079 D6〉）。`parent_events` は親の events。`Ok(Err(理由))` はこの unit から子を作れない。
#[allow(clippy::too_many_arguments)]
pub fn recreated_child(
    store: &SqliteStore,
    roles: &[RoleSpec],
    genres: &[GenreSpec],
    parent: &Task,
    plan: &ExecutionPlanRow,
    unit: &WorkUnitRow,
    failed: &Task,
    parent_events: &[(u64, Event)],
    now: OffsetDateTime,
) -> Result<Result<RecreatedChild, String>, OpsError> {
    let Some(spec) = plan.spec.units.iter().find(|s| s.key == unit.key) else {
        return Ok(Err(format!("unit {} is not in the active plan", unit.key)));
    };
    let decisions = crate::tree::answered_decisions(store, parent.id, &unit.needs_decisions)?
        .unwrap_or_default();
    let built = crate::tree::build_child_task(
        store, parent, &plan.id, spec, &decisions, roles, genres, now,
    );
    let mut child = match built {
        Ok((child, _downgrades)) => child,
        Err(reason) => return Ok(Err(reason)),
    };
    let attempt = crate::tree::child_attempts(parent_events, &unit.key) + 1;
    if let Some(tree) = child.tree.as_mut() {
        tree.base_commit = task_core::tree::child_base_commit(failed).map(str::to_string);
        if let Some(pu) = tree.parent_unit.as_mut() {
            pu.attempt = attempt;
        }
    }
    let created = Event::ChildTaskCreated {
        plan_id: plan.id.clone(),
        unit_key: unit.key.clone(),
        child_task_id: child.id,
        depth: task_core::tree::depth_of(&child),
    };
    let mut row = unit.clone();
    row.status = WorkUnitStatus::Running;
    row.blocked_reason = None;
    row.child_task_id = Some(child.id.to_string());
    row.updated_at = crate::decision::rfc3339(now);
    Ok(Ok(RecreatedChild {
        child,
        unit: row,
        created,
        attempt,
    }))
}

/// `blocked(infra)` の unit を `running` に戻す（`blocked → running`、`reason`。続けて `note` を親の `worker_progress` に書く）。
/// 呼び出し側の IMMEDIATE transaction `tx` の中で unit を読み直し、外で読んだ行 `read` と同じときだけ書く。違えば（別のやり直し・
/// replan が先に書いた）何も書かずに `false`。
pub fn resume_unit_tx(
    tx: &Connection,
    parent_id: TaskId,
    read: &WorkUnitRow,
    reason: &str,
    note: &str,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let unchanged = std::cell::Cell::new(false);
    let build = |units: &[WorkUnitRow]| {
        unchanged.set(is_blocked_infra(read) && units.iter().any(|u| u == read));
        if !unchanged.get() {
            return (Vec::new(), Vec::new(), Vec::new());
        }
        let now = crate::decision::rfc3339(now);
        let (row, mut events) =
            crate::tree::mirror_row(read, (WorkUnitStatus::Running, reason), None, &now);
        events.push(Event::worker_progress(String::new(), note.to_string()));
        (Vec::new(), vec![row], events)
    };
    task_core::store::work_units_judge_node_tx(tx, parent_id, &build, &|_, row, events| {
        (row, events)
    })?;
    Ok(unchanged.get())
}

/// D1〜D3: 人が `blocked(infra)` の unit をやり直す。`also` は同じ transaction で書く呼び出し側の書き込み（`human_epoch`）。
/// 断るときは何も書かない。
pub fn retry_blocked_unit<F>(
    store: &SqliteStore,
    roles: &[RoleSpec],
    genres: &[GenreSpec],
    req: &UnitRetryRequest<'_>,
    now: OffsetDateTime,
    also: F,
) -> Result<UnitRetryResult, OpsError>
where
    F: FnOnce(&Connection) -> Result<(), StoreError>,
{
    let parent = store
        .get(req.task_id)?
        .ok_or(OpsError::NotFound(req.task_id))?;
    let units = store.work_units_for(parent.id)?;
    let unit = units
        .iter()
        .find(|u| u.id == req.work_unit_id)
        .ok_or_else(|| OpsError::WorkUnitNotFound {
            task_id: parent.id,
            work_unit_id: req.work_unit_id.to_string(),
        })?;
    let refuse = |reason: String| OpsError::WorkUnitNotRetryable {
        key: unit.key.clone(),
        reason,
    };
    let parent_events = store.events_for(parent.id)?;
    let (plan, child) = retryable(store, &parent, unit, &parent_events, req)?
        .map_err(|reason| refuse(reason.to_string()))?;

    let child_events = store.events_for(child.id)?;
    let not_judged = crate::derive::reviewer_not_judged_reviews(&child_events) > 0
        || crate::derive::reviewer_supply_limited_reviews(&child_events) > 0;
    let next = if not_judged && crate::comment::can_rereview(&child, &child_events) {
        None
    } else {
        let built = recreated_child(
            store,
            roles,
            genres,
            &parent,
            &plan,
            unit,
            &child,
            &parent_events,
            now,
        )?;
        Some(built.map_err(OpsError::Validation)?)
    };

    let (by, key) = (req.by, &unit.key);
    let note = match &next {
        None => format!(
            "{by} が unit {key} をやり直しました: reviewer に判定されずに終わった子 task「{}」（{}）の判定だけをやり直します。",
            child.title, child.id
        ),
        Some(r) => format!(
            "{by} が unit {key} をやり直しました: 基盤の失敗で終わった子 task「{}」（{}）に代えて、同じ unit から子を作り直します（attempt {}）。",
            child.title, child.id, r.attempt
        ),
    };
    store.write_tx(|tx| {
        // 読みの後に親が終わった・子が rereview / reopen された・unit が動いた（別のやり直し・replan）なら、何も残さずに断る。
        let status = |id| SqliteStore::task_status_tx(tx, id);
        let reason = crate::tree::CHILD_INFRA_MANUAL_RETRY_REASON;
        let written = !status(parent.id)?.is_none_or(Status::is_terminal)
            && status(child.id)? == Some(Status::Failed)
            && resume_unit_tx(tx, parent.id, unit, reason, &note, now)?
            && match &next {
                None => {
                    let note = vec![Event::worker_progress(String::new(), note.clone())];
                    SqliteStore::apply_transition_tx(tx, child.id, Trigger::Rereview, note)?;
                    true
                }
                Some(r) => task_core::store::tree_child_create_tx(
                    tx,
                    parent.id,
                    &r.child,
                    &r.unit,
                    std::slice::from_ref(&r.created),
                    unit.child_task_id.as_deref(),
                    by,
                )?,
            };
        if !written {
            return Err(refuse(CHANGED.to_string()));
        }
        also(tx).map_err(OpsError::from)
    })?;
    Ok(UnitRetryResult {
        task_id: parent.id,
        work_unit_id: unit.id.clone(),
        unit_key: unit.key.clone(),
        action: match next {
            None => UnitRetryAction::Rereview,
            Some(_) => UnitRetryAction::Recreate,
        },
        child_task_id: next.map_or(child.id, |r| r.child.id),
        previous_child_task_id: child.id,
    })
}

const CHANGED: &str = "その間に状態が変わりました。最新の状態を確かめてください。";

/// D1・D3: unit を今やり直せるなら有効な計画と失敗した子、やり直せないなら画面に出す理由。
fn retryable(
    store: &SqliteStore,
    parent: &Task,
    unit: &WorkUnitRow,
    parent_events: &[(u64, Event)],
    req: &UnitRetryRequest<'_>,
) -> Result<Result<(ExecutionPlanRow, Task), &'static str>, OpsError> {
    if parent.status.is_terminal() {
        return Ok(Err("計画を持つ task が終わっています。"));
    }
    if !is_blocked_infra(unit) {
        return Ok(Err(
            "基盤の失敗で止まった unit（blocked(infra)）ではありません。もうやり直されたか、計画が替わりました。",
        ));
    }
    let child_id = unit
        .child_task_id
        .as_deref()
        .and_then(|s| s.parse::<TaskId>().ok());
    if req.expected_child_task_id.is_some() && req.expected_child_task_id != child_id {
        return Ok(Err(CHANGED));
    }
    let Some(child) = child_id.map(|id| store.get(id)).transpose()?.flatten() else {
        return Ok(Err("やり直す子 task がありません。"));
    };
    if child.status != Status::Failed {
        return Ok(Err(
            "子 task が直接やり直されています。unit はその子の結果を待ちます。",
        ));
    }
    let Some(plan) = store.execution_plan_active(parent.id)? else {
        return Ok(Err(CHANGED));
    };
    if !crate::wait::human_gate_waits(parent, Some(&plan), parent_events).is_empty() {
        return Ok(Err(
            "計画の承認か途中確認を待っています。先にそちらに答えてください。",
        ));
    }
    let planner_running = || -> Result<bool, StoreError> {
        Ok(store
            .runs_for_task(parent.id)?
            .iter()
            .any(|r| r.role == RunIndexRole::Planner && r.status == RunIndexStatus::Running))
    };
    if crate::tree::planner_pending(parent_events) || planner_running()? {
        return Ok(Err(
            "計画の作り直しを待っています。新しい計画が決まってから確かめてください。",
        ));
    }
    if crate::decision::hold::is_held(store, parent.id, unit)? {
        return Ok(Err(
            "この unit が待つ決定に答えがありません。先に決定に答えてください。",
        ));
    }
    Ok(Ok((plan, child)))
}
