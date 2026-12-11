//! ADR-0074 D3.7（Phase F4b (f)）・ADR 2026-11-11-unit-task-dependencies D2: 計画の unit の `child:<key>`（子 Task）と `task:<id>`
//! （木の外の task）の依存を解き、unit の行を書く（[`settle_external`]）。依存の事実を読むのは [`crate::unit_task_deps`]（読み取り
//! だけ）、決定の待ちの規則は [`crate::decision::hold`]（ADR-0079 付記 2026-12-09 8.）。dispatcher の `resolve_child_dependencies`
//! だけが呼ぶ。`unit_task_deps` から分けたのは、`unit_task_deps` を読む module（`tree`・`wait`）と `decision` の循環に、この書き込みの
//! `decision::hold` への依存を入れないため。LLM なし。

use std::collections::BTreeSet;

use task_core::store::{JudgeContext, work_units_judge_node_tx};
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
/// ADR-0079 付記（2026-12-09）8.・付記（2026-12-10）1.・3. の表の 10: `dependency_failed` と `ready` への昇格は 1 つの IMMEDIATE
/// transaction で `task_core::store::work_units_judge_node_tx` に通す。書く行は、その transaction の中で読んだ節点の unit から
/// [`settle_build`] が組む（子・木の外の task の事実は外で読んでよい。引数の `units` は先読みと事実の解決にだけ使い、書く行の元に
/// しない）。決定の待ちがある unit は同じ transaction で読んだ決定の行と events で `blocked(decision)` に止める（[`judge_settle`] →
/// `decision::hold::judge_promotion`。`pending` → `blocked`、解放は決定の回答で、戻った `pending` を次の呼び出しが上げる）。
/// transaction の外で読んだ決定・unit では `ready` を書かない。
/// dispatcher の `resolve_child_dependencies` が呼ぶ（`integrated` は M10 と同じ取り込み済みの記憶の写し）。
pub fn settle_external(
    store: &SqliteStore,
    task_id: TaskId,
    units: &[WorkUnitRow],
    integrated: &BTreeSet<TaskId>,
) -> Result<ExternalSettle, StoreError> {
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
    let waiting_on_children = !waiting_units.is_empty();
    // 子・木の外の task の事実（`done`・`failed`）は外で読んでよい。外で読んだ unit は先読み（書く行があるか）にだけ使う。
    let build = settle_build(&done, &failed);
    if build(units).1.is_empty() {
        return Ok(ExternalSettle {
            changed: false,
            waiting_on_children,
        });
    }
    #[cfg(test)]
    if let Some(hook) = BEFORE_SETTLE_WRITE.with(|h| h.borrow_mut().take()) {
        hook();
    }
    // ADR-0079 付記（2026-12-10）1.・3. の表の 10: 書く行は書き込みの transaction の中で読んだ unit から組み、決定の待ちは同じ
    // transaction の中で判定する（待ちがある unit は `ready` にせず `blocked(decision)` に止める）。
    store.write_tx(|tx| work_units_judge_node_tx(tx, task_id, &build, &judge_settle))?;
    Ok(ExternalSettle {
        changed: true,
        waiting_on_children,
    })
}

/// [`settle_external`] の組み立て関数（`task_core::store::work_units_judge_node_tx` の `build`）。書き込みの transaction の中で
/// 読んだ節点の unit `units` から、失敗した依存（`failed`）を待つ `pending` の unit を `blocked(dependency_failed)` にする行と遷移を
/// 組む。それが無いときだけ、満たされた依存（`done`）で上がる `pending` の unit（`task_core::newly_ready_with`）を `ready` にする行と
/// 遷移（理由 `child_done`・`task_dependency_met`）を組む。読みの後に他の writer が書き換えた unit（replan の `superseded`・解放の
/// 前の `blocked` など。`pending` でないもの）は書かない。
fn settle_build<'a>(
    done: &'a BTreeSet<String>,
    failed: &'a BTreeSet<String>,
) -> impl Fn(&[WorkUnitRow]) -> (Vec<WorkUnitRow>, Vec<WorkUnitRow>, Vec<Event>) + 'a {
    move |units: &[WorkUnitRow]| {
        let mut writes: Vec<(WorkUnitRow, Event)> = units
            .iter()
            .filter(|u| {
                u.status == WorkUnitStatus::Pending
                    && u.depends_on.iter().any(|d| failed.contains(d))
            })
            .map(|u| {
                let mut row = u.clone();
                row.status = WorkUnitStatus::Blocked;
                row.blocked_reason = Some(WorkUnitBlockedReason::DependencyFailed);
                (
                    row,
                    transition_event(u, WorkUnitStatus::Blocked, "dependency_failed"),
                )
            })
            .collect();
        if writes.is_empty() {
            for id in task_core::newly_ready_with(units, done) {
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
                writes.push((row, transition_event(u, WorkUnitStatus::Ready, reason)));
            }
        }
        let (rows, events) = writes.into_iter().unzip();
        (Vec::new(), rows, events)
    }
}

/// [`settle_external`] の判定の口: 昇格の行（`ready`）は [`crate::decision::hold::judge_promotion`] に通し（待ちがあれば昇格の
/// 遷移を `pending` → `blocked(decision)` に替える）、`blocked(dependency_failed)` の行は止めずにそのまま書く（`judge_promotion` は
/// `pending` からの遷移を昇格とみなすので、失敗の行は通さない）。
fn judge_settle(
    ctx: &JudgeContext,
    row: WorkUnitRow,
    events: Vec<Event>,
) -> (WorkUnitRow, Vec<Event>) {
    if row.status == WorkUnitStatus::Ready {
        crate::decision::hold::judge_promotion(ctx, row, events)
    } else {
        (row, events)
    }
}

#[cfg(test)]
thread_local! {
    /// 試験専用の hook（ADR-0079 付記〈2026-12-10〉1. の古い行の書き戻しの再現）。[`settle_external`] が呼び出し側の渡した
    /// unit の行（transaction の外で読んだもの）で書く行があると先読みした後・書き込みの transaction（`write_tx`）を開く前に
    /// 1 回だけ呼ぶ。別の thread（API の replan など）がその間に unit の行を書き換える形を、sleep・壁時計に頼らずに作る。hook の中で
    /// store に書いてよい（store の lock を持たずに呼ぶ）。
    pub(crate) static BEFORE_SETTLE_WRITE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

fn has_child_deps(u: &WorkUnitRow) -> bool {
    let prefix = task_core::CHILD_DEP_PREFIX;
    u.depends_on.iter().any(|d| d.starts_with(prefix))
}

fn has_task_deps(u: &WorkUnitRow) -> bool {
    task_core::unit_task_dependencies(u).next().is_some()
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
