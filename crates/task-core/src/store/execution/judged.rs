//! ADR-0079 付記（2026-12-10）: 判定つきの書き込み。writer が書く WorkUnit の行・event を、writer の IMMEDIATE
//! transaction の中で store が読んだ決定・events と一緒に判定の口（[`Judge`]）に渡し、返った行・event を同じ transaction で
//! 書く（`instance_register_if` の `admit` と同じ形）。store は決定を解釈しない（規則は `task_ops::decision::hold`）。
//! store は task-ops を呼べないので、規則は呼び出し側が口として渡す。
//!
//! 公開の書き込み（[`work_units_apply_judged_tx`]）は `SqliteStore::work_units_apply` と同じ引数に口を足した形で、
//! [`SqliteStore::write_tx`] の中で呼ぶ関数にした（`SqliteStore` の method にしない。repo health の
//! `size.responsibility-growth` が `SqliteStore` の method の数を見る。前例は `task_core::chat::attachments::attachment_provenance`）。
//! 書く行を transaction の外で読んだ unit から組まない writer は [`work_units_judge_node_tx`] を使う（節点の unit を同じ
//! transaction の中で読み、呼び出し側の組み立て関数 [`Build`] が行を組む。付記 1. の「外で読んだ行を書く行の元にしない」）。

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

/// 判定つきの書き込み: [`SqliteStore::work_units_apply`] と同じ行・event を、呼び出し側の IMMEDIATE transaction `tx` の中で
/// 口に通して書く。節点 `task_id` の決定・events を `tx` で読み、`inserted`・`updated` の行を 1 行ずつ（足す行、書き換える行の
/// 順）`judge` に通してから、返った行と event を `work_units_apply` と同じ順で書く。他の crate の writer は
/// [`SqliteStore::write_tx`] の中で呼ぶ（同じ transaction で止めを積む必要のある credential の再開・repair の行など）。
pub fn work_units_apply_judged_tx(
    tx: &Connection,
    task_id: TaskId,
    inserted: Vec<WorkUnitRow>,
    updated: Vec<WorkUnitRow>,
    mut writes: Vec<Event>,
    judge: Judge<'_>,
) -> Result<(), StoreError> {
    let node = SqliteStore::get_locked(tx, task_id)?;
    let root = node
        .and_then(|t| t.tree)
        .map_or(task_id, |tree| tree.root_id);
    let mut decisions = decisions_tx(tx, Some(root))?;
    decisions.retain(|d| d.task_id == task_id);
    let events = events_tx(tx, task_id)?;
    let ctx = JudgeContext { decisions, events };
    let mut rows = [inserted, updated];
    for row in rows.iter_mut().flatten() {
        (*row, writes) = judge(&ctx, row.clone(), std::mem::take(&mut writes));
    }
    apply_rows_tx(tx, task_id, &rows[0], &rows[1], &writes)
}

/// 組み立て関数（[`Build`]）が返す書き込み: 足す行・書き換える行と、それまでに積む event（判定の口に通す前）。
pub struct NodeWrites {
    pub inserted: Vec<WorkUnitRow>,
    pub updated: Vec<WorkUnitRow>,
    pub events: Vec<Event>,
}

/// 組み立て関数: writer の IMMEDIATE transaction の中で読んだ節点の unit の行（`seq` 昇順。`work_units_for` と同じ形）を受け、
/// 書く行と event を返す（決定を出す側の止め `task_ops::decision::hold::raised_holds`、後からの採用の昇格の候補の読み直しが使う形）。
pub type Build<'a> = &'a dyn Fn(&[WorkUnitRow]) -> NodeWrites;

/// ADR-0079 付記（2026-12-10）1.: 節点の unit を読む判定つきの書き込み。呼び出し側の IMMEDIATE transaction `tx` の中で節点
/// `task_id` の unit を読み、`build` に渡して書く行と event を組み、[`work_units_apply_judged_tx`] と同じく 1 行ずつ `judge` に通して
/// 同じ transaction で書く。書く行は transaction の中で読んだ行から組むので、読みと書きの間に他の writer が書いた状態（解放・
/// replan の `superseded`・credential の再開など）を、外で読んだ古い行で書き戻さない。`build` が返さない行は書かない。
pub fn work_units_judge_node_tx(
    tx: &Connection,
    task_id: TaskId,
    build: Build<'_>,
    judge: Judge<'_>,
) -> Result<(), StoreError> {
    let filter = "WHERE task_id = ?1 ORDER BY seq ASC";
    let units = select_work_units(tx, filter, params![task_id.to_string()])?;
    let NodeWrites {
        inserted,
        updated,
        events,
    } = build(&units);
    work_units_apply_judged_tx(tx, task_id, inserted, updated, events, judge)
}
