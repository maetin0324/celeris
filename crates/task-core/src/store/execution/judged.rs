//! ADR-0079 付記（2026-12-10）: 判定つきの書き込み。writer が書く WorkUnit の行・event を、writer の IMMEDIATE
//! transaction の中で store が読んだ決定・events と一緒に判定の口（[`Judge`]）に渡し、返った行・event を同じ transaction で
//! 書く（`instance_register_if` の `admit` と同じ形）。store は決定を解釈しない（規則は `task_ops::decision::hold`）。
//! store は task-ops を呼べないので、規則は呼び出し側が口として渡す。
//!
//! store の外の writer の口は [`work_units_judge_node_tx`] だけ（節点の unit を writer の transaction の中で読み、呼び出し側の
//! 組み立て関数 [`Build`] が行を組む。付記 1. の「外で読んだ行を書く行の元にしない」）。[`SqliteStore::write_tx`] の中で呼ぶ関数に
//! した（`SqliteStore` の method にしない。repo health の `size.responsibility-growth` が `SqliteStore` の method の数を見る。前例は
//! `task_core::chat::attachments::attachment_provenance`）。渡された行をそのまま口に通して書く核（[`work_units_apply_judged_tx`]）は
//! store の中だけに見え、呼ぶのは [`work_units_judge_node_tx`] と、書く行の出所が決まった store の writer
//! （`execution_plan_adopt_tree_tx`・`execution_plan_replan_tx`〈書き換える既存の行は transaction の中で id で読み直した行に計画の欄・
//! 状態・明示の操作を当てたもの。`execution_plan::ReplanUpdate`〉・`recover_work_unit`〈CAS の後に transaction の中で読んだ行〉・
//! `repair_apply`〈新しく足す repair の行〉。`tree_adopt_apply_tx` は [`work_units_judge_node_tx`] を通る）だけ。受けた行を書いてよい
//! 理由は各 writer の doc にある。判定の材料（節点の決定の行・events・unit の行）の読みは [`judge_materials_tx`] の 1 か所で、解放
//! （`SqliteStore::decision_resolve_apply_tx_at`）も同じ読みを使う。

use rusqlite::{Connection, params};

use super::checkpoint_window::select_work_units;
use super::decisions::decisions_tx;
use super::work_units::apply_rows_tx;
use crate::decision::DecisionRow;
use crate::execution_plan::WorkUnitRow;
use crate::model::{Event, TaskId};
use crate::store::events::events_tx;
use crate::store::{SqliteStore, StoreError};

/// 口に渡す、writer の transaction の中で読んだ材料。`decisions` は節点（書く行の task）の決定の行（`created_at` 昇順）、
/// `events` はその節点の events（writer が追記する前の分）。
pub struct JudgeContext {
    pub decisions: Vec<DecisionRow>,
    pub events: Vec<(u64, Event)>,
}

/// 判定の口: writer が書くつもりの行と、それまでに積んだ event を受け、書く行と event を返す（止めの積み増し・解放・採用・
/// tick の書き込みが使う形）。
pub type Judge<'a> =
    &'a dyn Fn(&JudgeContext, WorkUnitRow, Vec<Event>) -> (WorkUnitRow, Vec<Event>);

/// 判定の材料の読み: 節点 `task_id` の決定の行（節点の木の root の決定のうち節点のもの。`decisions_list` と同じ順）と events を
/// 呼び出し側の IMMEDIATE transaction `tx` で読む。[`judge_materials_tx`] と、unit を読まない核 [`work_units_apply_judged_tx`] が使う。
fn judge_context_tx(tx: &Connection, task_id: TaskId) -> Result<JudgeContext, StoreError> {
    let tree = SqliteStore::get_locked(tx, task_id)?.and_then(|t| t.tree);
    let root = tree.map_or(task_id, |t| t.root_id);
    let mut decisions = decisions_tx(tx, Some(root))?;
    decisions.retain(|d| d.task_id == task_id);
    let events = events_tx(tx, task_id)?;
    Ok(JudgeContext { decisions, events })
}

/// ADR-0079 付記（2026-12-10）1.・12.: 判定の材料（節点の決定の行・events と、節点の unit の行〈`seq` 昇順。`work_units_for` と
/// 同じ形〉）を呼び出し側の IMMEDIATE transaction `tx` で読む 1 つの関数。節点の unit を読む判定つきの書き込み
/// [`work_units_judge_node_tx`] と、解放 [`SqliteStore::decision_resolve_apply_tx_at`] が同じ読みを使う（読む場所が 2 つにならない）。
pub(in crate::store) fn judge_materials_tx(
    tx: &Connection,
    task_id: TaskId,
) -> Result<(JudgeContext, Vec<WorkUnitRow>), StoreError> {
    let ctx = judge_context_tx(tx, task_id)?;
    let filter = "WHERE task_id = ?1 ORDER BY seq ASC";
    let units = select_work_units(tx, filter, params![task_id.to_string()])?;
    Ok((ctx, units))
}

/// 判定つきの書き込みの核: [`SqliteStore::work_units_apply`] と同じ行・event を、呼び出し側の IMMEDIATE transaction `tx` の中で
/// 口に通して書く。節点 `task_id` の決定・events を `tx` で読み（[`judge_context_tx`]）、`inserted`・`updated` の行を 1 行ずつ
/// （足す行、書き換える行の順）`judge` に通してから、返った行と event を `work_units_apply` と同じ順で書く。行の出所は確かめない
/// ので、store の外には出さない（呼び出し元は module doc）。
pub(in crate::store) fn work_units_apply_judged_tx(
    tx: &Connection,
    task_id: TaskId,
    inserted: Vec<WorkUnitRow>,
    updated: Vec<WorkUnitRow>,
    writes: Vec<Event>,
    judge: Judge<'_>,
) -> Result<(), StoreError> {
    let ctx = judge_context_tx(tx, task_id)?;
    judge_rows_tx(tx, task_id, &ctx, inserted, updated, writes, judge)
}

/// 核の書く側: 読んだ材料 `ctx` で `inserted`・`updated` の行を 1 行ずつ `judge` に通し、返った行と event を書く。
fn judge_rows_tx(
    tx: &Connection,
    task_id: TaskId,
    ctx: &JudgeContext,
    inserted: Vec<WorkUnitRow>,
    updated: Vec<WorkUnitRow>,
    mut writes: Vec<Event>,
    judge: Judge<'_>,
) -> Result<(), StoreError> {
    let mut rows = [inserted, updated];
    for row in rows.iter_mut().flatten() {
        (*row, writes) = judge(ctx, row.clone(), std::mem::take(&mut writes));
    }
    apply_rows_tx(tx, task_id, &rows[0], &rows[1], &writes)
}

/// 組み立て関数: writer の IMMEDIATE transaction の中で読んだ節点の unit の行（`seq` 昇順。`work_units_for` と同じ形）を受け、
/// 足す行・書き換える行・それまでに積む event（判定の口に通す前）を返す（決定を出す側の止め
/// `task_ops::decision::hold::raised_holds`、後からの採用の昇格の候補の読み直しが使う形）。
pub type Build<'a> = &'a dyn Fn(&[WorkUnitRow]) -> (Vec<WorkUnitRow>, Vec<WorkUnitRow>, Vec<Event>);

/// ADR-0079 付記（2026-12-10）1.: 節点の unit を読む判定つきの書き込み。呼び出し側の IMMEDIATE transaction `tx` の中で節点
/// `task_id` の判定の材料を読み（[`judge_materials_tx`]）、unit の行を `build` に渡して書く行と event を組み、
/// [`work_units_apply_judged_tx`] と同じく 1 行ずつ `judge` に通して同じ transaction で書く。書く行は transaction の中で読んだ行から
/// 組むので、読みと書きの間に他の writer が書いた状態（解放・replan の `superseded`・credential の再開など）を、外で読んだ古い行で
/// 書き戻さない。`build` が返さない行は書かない。
pub fn work_units_judge_node_tx(
    tx: &Connection,
    task_id: TaskId,
    build: Build<'_>,
    judge: Judge<'_>,
) -> Result<(), StoreError> {
    let (ctx, units) = judge_materials_tx(tx, task_id)?;
    let (inserted, updated, events) = build(&units);
    judge_rows_tx(tx, task_id, &ctx, inserted, updated, events, judge)
}
