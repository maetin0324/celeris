//! ADR-0074 D3.7（Phase F4b (f)）・ADR 2026-11-11-unit-task-dependencies D2: 計画の unit の `child:<key>`（子 Task）と `task:<id>`
//! （木の外の task）の依存を解き、unit の行を書く（[`settle_external`]）。依存の事実を読むのは [`crate::unit_task_deps`]（読み取り
//! だけ）、決定の待ちの規則は [`crate::decision::hold`]（ADR-0079 付記 2026-12-09 8.）。dispatcher の `resolve_child_dependencies`
//! だけが呼ぶ。`unit_task_deps` から分けたのは、`unit_task_deps` を読む module（`tree`・`wait`）と `decision` の循環に、この書き込みの
//! `decision::hold` への依存を入れないため。LLM なし。

use std::collections::BTreeSet;

use task_core::store::work_units_apply_judged_tx;
use task_core::{
    Event, SqliteStore, StoreError, TaskDependencyResolution, TaskId, WorkUnitBlockedReason,
    WorkUnitRow, WorkUnitStatus,
};

/// [`settle_external`] の結果。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExternalSettle {
    /// unit の行を書き換えた（呼び出し側は読み直す）。
    pub changed: bool,
    /// まだ終わっていない子（`child:<key>`）を待つ pending の unit がある。
    pub waiting_on_children: bool,
}

/// ADR-0074 D3.7（Phase F4b (f)）: `depends_on: ["child:<key>"]` の WU を、子 Task（`child-<key>` の印を持つ
/// `parent_id = task_id` の Task）の状態で進める。子が `done` なら（他の依存も満たされていれば）`pending → ready`、
/// 子が `failed` / `cancelled` なら `pending → blocked(dependency_failed)`（D17 の replan の対象）。
/// ADR 2026-11-11-unit-task-dependencies D2・D3: `task:<id>`（木の外の task）の依存も同じ所で解く（[`crate::unit_task_deps::resolve_pending_units`]）。満たされた
/// unit は `pending → ready`（`task_dependency_met`）。依存先の失敗では上げも止めもしない（人に知らせるのは生存確認）。
/// ADR-0079 付記（2026-12-09）8.・付記（2026-12-10）3. の表の 10: `ready` への昇格は 1 つの IMMEDIATE transaction で判定つきの
/// 書き込み（`task_core::store::work_units_apply_judged_tx`）に通し、決定の待ちがある unit は同じ transaction で読んだ決定の行と
/// events で `blocked(decision)` に止める（`decision::hold::judge_promotion`。`pending` → `blocked`、解放は決定の回答で、戻った
/// `pending` を次の呼び出しが上げる）。transaction の外で読んだ決定では `ready` を書かない。
/// dispatcher の `resolve_child_dependencies` が呼ぶ（`integrated` は M10 と同じ取り込み済みの記憶の写し）。
pub fn settle_external(
    store: &SqliteStore,
    task_id: TaskId,
    units: &[WorkUnitRow],
    integrated: &BTreeSet<TaskId>,
) -> Result<ExternalSettle, StoreError> {
    let prefix = task_core::CHILD_DEP_PREFIX;
    let has_child_deps = |u: &WorkUnitRow| u.depends_on.iter().any(|d| d.starts_with(prefix));
    let has_task_deps = |u: &WorkUnitRow| task_core::unit_task_dependencies(u).next().is_some();
    if !units
        .iter()
        .any(|u| u.status == WorkUnitStatus::Pending && (has_child_deps(u) || has_task_deps(u)))
    {
        return Ok(ExternalSettle::default());
    }
    let task_deps = match store.get(task_id)? {
        Some(task) => crate::unit_task_deps::resolve_pending_units(
            store,
            &task,
            units,
            &mut integrated.clone(),
        )?,
        None => TaskDependencyResolution::default(),
    };
    // ADR 2026-10-11-task-wait-reasons D3: 子の状態での解決と「子待ち」は task-core の `resolve_children`
    // （一覧・木の `Children` と同じ関数）。
    let children: Vec<task_core::ChildFacts> = store
        .children(task_id)?
        .into_iter()
        .map(|c| task_core::ChildFacts {
            task_id: c.id,
            status: c.status,
            self_paused: c.paused_at.is_some(),
            labels: c.labels,
        })
        .collect();
    let task_core::ChildResolution {
        mut done,
        failed,
        waiting_units,
    } = task_core::resolve_children(units, &children);
    done.extend(task_deps.met.iter().cloned());
    let mut changed = false;
    for u in units.iter().filter(|u| {
        u.status == WorkUnitStatus::Pending && u.depends_on.iter().any(|d| failed.contains(d))
    }) {
        let mut row = u.clone();
        row.status = WorkUnitStatus::Blocked;
        row.blocked_reason = Some(WorkUnitBlockedReason::DependencyFailed);
        let event = transition_event(u, row.status, "dependency_failed");
        store.work_unit_transition(task_id, row, event)?;
        changed = true;
    }
    if !changed {
        let mut promoted = Vec::new();
        for id in task_core::newly_ready_with(units, &done) {
            let Some(u) = units.iter().find(|u| u.id == id) else {
                continue;
            };
            let reason = if has_child_deps(u) {
                "child_done"
            } else if has_task_deps(u) {
                "task_dependency_met"
            } else {
                continue;
            };
            let mut row = u.clone();
            row.status = WorkUnitStatus::Ready;
            promoted.push((row, transition_event(u, WorkUnitStatus::Ready, reason)));
        }
        // ADR-0079 付記（2026-12-10）3. の表の 10: 決定の待ちは書き込みの transaction の中で判定し、待ちがある unit は
        // `ready` にせず `blocked(decision)` に止める。
        if !promoted.is_empty() {
            let (rows, events): (Vec<_>, Vec<_>) = promoted.into_iter().unzip();
            #[cfg(test)]
            if let Some(hook) = BEFORE_SETTLE_WRITE.with(|h| h.borrow_mut().take()) {
                hook();
            }
            let judge = &crate::decision::hold::judge_promotion;
            store.write_tx(|tx| {
                work_units_apply_judged_tx(tx, task_id, Vec::new(), rows, events, judge)
            })?;
            changed = true;
        }
    }
    Ok(ExternalSettle {
        changed,
        waiting_on_children: !waiting_units.is_empty(),
    })
}

#[cfg(test)]
thread_local! {
    /// 試験専用の hook（ADR-0079 付記〈2026-12-10〉1. の古い行の書き戻しの再現）。[`settle_external`] が昇格の行を呼び出し側の
    /// 渡した unit の行（transaction の外で読んだもの）から組んだ後・書き込みの transaction（`write_tx`）を開く前に 1 回だけ
    /// 呼ぶ。別の thread（API の replan など）がその間に unit の行を書き換える形を、sleep・壁時計に頼らずに作る。hook の中で
    /// store に書いてよい（store の lock を持たずに呼ぶ）。
    pub(crate) static BEFORE_SETTLE_WRITE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

fn transition_event(from: &WorkUnitRow, to: WorkUnitStatus, reason: &str) -> Event {
    Event::WorkUnitTransitioned {
        work_unit_id: from.id.clone(),
        key: from.key.clone(),
        from: from.status,
        to,
        reason: reason.to_string(),
        run_id: None,
    }
}

#[cfg(test)]
#[path = "external_deps_tests.rs"]
mod tests;
