//! ADR-0079 付記（2026-12-10）: 判定つきの書き込み。writer が書く WorkUnit の行・event を、writer の IMMEDIATE
//! transaction の中で store が読んだ決定・events と一緒に判定の口（[`Judge`]）に渡し、返った行・event を同じ transaction で
//! 書く（`instance_register_if` の `admit` と同じ形）。store は決定を解釈しない（規則は `task_ops::decision::hold`）。
//! store は task-ops を呼べないので、規則は呼び出し側が口として渡す。

use rusqlite::{Connection, TransactionBehavior};

use crate::decision::DecisionRow;
use crate::execution_plan::WorkUnitRow;
use crate::model::{Event, TaskId};
use crate::store::{SqliteStore, StoreError};

/// 口に渡す、writer の transaction の中で読んだ材料。`decisions` は節点（`row.task_id` の task）の決定の行
/// （`created_at` 昇順）、`events` はその節点の events（writer が追記する前の分）。
pub struct JudgeContext {
    pub decisions: Vec<DecisionRow>,
    pub events: Vec<(u64, Event)>,
}

/// 判定の口: writer が書くつもりの行・event を受け、書く行・event を返す（止めの積み増し・解放・採用・tick の書き込みが使う形）。
pub type Judge<'a> =
    &'a dyn Fn(&JudgeContext, WorkUnitRow, Vec<Event>) -> (WorkUnitRow, Vec<Event>);

/// [`SqliteStore::work_unit_write_judged`] が行をどう書くか。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WuWrite {
    Insert,
    Update,
}

/// 節点 `node_id` の判定の材料を `tx` で読む。節点が無ければ空。
pub(in crate::store) fn judge_context_tx(
    tx: &Connection,
    node_id: TaskId,
) -> Result<JudgeContext, StoreError> {
    let Some(node) = SqliteStore::get_locked(tx, node_id)? else {
        return Ok(JudgeContext {
            decisions: Vec::new(),
            events: Vec::new(),
        });
    };
    let sql = format!(
        "SELECT {} FROM decisions WHERE root_id = ?1 AND task_id = ?2 ORDER BY created_at, id",
        SqliteStore::DECISION_COLUMNS
    );
    let mut stmt = tx.prepare(&sql)?;
    let rows = stmt.query_map(
        rusqlite::params![
            node.tree
                .as_ref()
                .map_or(node.id, |t| t.root_id)
                .to_string(),
            node.id.to_string()
        ],
        SqliteStore::row_to_decision,
    )?;
    let mut decisions = Vec::new();
    for row in rows {
        decisions.push(row??);
    }
    let mut stmt =
        tx.prepare("SELECT seq, json FROM events WHERE task_id = ?1 ORDER BY seq ASC")?;
    let rows = stmt.query_map(rusqlite::params![node.id.to_string()], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut events = Vec::new();
    for row in rows {
        let (seq, json) = row?;
        events.push((seq as u64, serde_json::from_str(&json)?));
    }
    Ok(JudgeContext { decisions, events })
}

impl SqliteStore {
    /// `row` の書き込み（`write`）と `events` の追記を、同じ IMMEDIATE transaction で `judge` に通してから行う。`judge` は
    /// transaction の中で読んだ決定・events と `row`・`events` を受け、書く行・event を返す。
    pub fn work_unit_write_judged(
        &self,
        task_id: TaskId,
        row: WorkUnitRow,
        write: WuWrite,
        events: Vec<Event>,
        judge: Judge<'_>,
    ) -> Result<(), StoreError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ctx = judge_context_tx(&tx, task_id)?;
        let (row, events) = judge(&ctx, row, events);
        match write {
            WuWrite::Insert => Self::insert_work_unit_tx(&tx, &row)?,
            WuWrite::Update => Self::update_work_unit_tx(&tx, &row)?,
        }
        for ev in &events {
            Self::append_event_tx(&tx, task_id, ev)?;
        }
        tx.commit()?;
        Ok(())
    }
}
