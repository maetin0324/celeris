//! ADR 2026-12-09-wu-continuation-checkpoint D1: work_units を読む SELECT の唯一の形と、`WorkUnitRow.last_checkpoint_run_id`
//! の導出の読む部分。checkpoint の正本は `runs.checkpoint_json`。窓と導出値を決める純粋な部分は
//! `execution_plan::{checkpoint_window_start, last_checkpoint_run_id}`（D2）。`recover_work_unit` も同じ導出を当てる。

use rusqlite::{Connection, Params, params};

use crate::execution_plan::{CheckpointWindowRun, WorkUnitRow, last_checkpoint_run_id};
use crate::model::TaskId;
use crate::store::{SqliteStore, StoreError};

/// work_units を読む SELECT の唯一の形（`filter` は WHERE 以降）。各行の `last_checkpoint_run_id` には、同じ接続で読んだ
/// `runs` の行から D1 の導出値を入れる。`runs` は外の文が行を返している間（外の文が終わるまで続く暗黙の読み取り
/// transaction、または呼び出し側の transaction の中）に読むので、unit の行と同じ snapshot になる。
pub(in crate::store) fn select_work_units(
    conn: &Connection,
    filter: &str,
    args: impl Params,
) -> Result<Vec<WorkUnitRow>, StoreError> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT id, task_id, plan_id, key, seq, kind, status, blocked_reason, depends_on_json, runs, \
         continuations, retries, last_run_id, json, created_at, updated_at, phase, lease_run_id, \
         lease_expires_at, branch, base_commit, head_commit, integrated_commit, child_task_id, \
         needs_decisions_json, rebase_pending FROM work_units {filter}"
    ))?;
    let rows = stmt.query_map(args, SqliteStore::row_to_work_unit)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(with_last_checkpoint_run_id(conn, row??)?);
    }
    Ok(out)
}

/// task `task_id` の unit `id` の 1 行（`select_work_units` の形）。無ければ `None`。
pub(in crate::store) fn select_work_unit(
    conn: &Connection,
    id: &str,
    task_id: TaskId,
) -> Result<Option<WorkUnitRow>, StoreError> {
    let filter = "WHERE id = ?1 AND task_id = ?2";
    Ok(select_work_units(conn, filter, params![id, task_id.to_string()])?.pop())
}

/// D1: `wu` の `runs`・`last_run_id` と、`conn` で読んだ unit の `runs` の行（D2 の並び: `started_at`、同じなら `seq` の
/// 昇順）から導出値を `wu.last_checkpoint_run_id` に入れる。
pub(in crate::store) fn with_last_checkpoint_run_id(
    conn: &Connection,
    mut wu: WorkUnitRow,
) -> Result<WorkUnitRow, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT run_id, seq, checkpoint_json IS NOT NULL FROM runs WHERE work_unit_id = ?1 \
         ORDER BY started_at ASC, seq ASC",
    )?;
    let rows = stmt
        .query_map(params![wu.id], |row| {
            Ok(CheckpointWindowRun {
                run_id: row.get(0)?,
                seq: row.get(1)?,
                has_checkpoint: row.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    wu.last_checkpoint_run_id =
        last_checkpoint_run_id(&rows, wu.runs, wu.last_run_id.as_deref()).map(str::to_owned);
    Ok(wu)
}

#[cfg(test)]
#[path = "checkpoint_window_tests.rs"]
mod tests;
