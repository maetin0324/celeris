//! ADR 2026-12-09-wu-continuation-checkpoint D1/D2: 「unit の現在の窓の run のうち checkpoint を持つ最も新しい run」
//! を `runs` の行（checkpoint の正本は `runs.checkpoint_json`）から導く、store の唯一の導出。
//!
//! - 純粋な部分 [`checkpoint_window_start`]・[`last_checkpoint_run_id`] は、`started_at`（同じなら `seq`）の昇順に並べた
//!   行と `work_units.runs`・`work_units.last_run_id` だけから窓と導出値を決める。
//! - 読む部分 [`SqliteStore::fill_last_checkpoint_run_id_tx`] は unit の行を読んだのと同じ接続（transaction）で `runs` を
//!   読み、`WorkUnitRow.last_checkpoint_run_id` に導出値を入れる。work_units を読む SELECT（`work_units_for`・
//!   `work_unit_get`・`acquire_work_unit_lease`・木の 2 か所）と `recover_work_unit` はこれだけを使う。
//! - 窓の行の一覧は [`SqliteStore::work_unit_checkpoint_window`] が同じ純粋な部分で出す（dispatcher の前置きが読む）。
//!
//! 窓（D2）: 上限 `k = runs`（`last_run_id` の行が無ければ `runs - 1`。最新の試行が行を書く前に落ちた隙間）。最も新しい
//! 行から古い方へ、`seq` が `k` 以下で 1 つ新しい行の `seq` より小さい間を窓に入れ、外れた最初の行で止める。replan
//! （ADR-0072 D17）は `runs` を 0 に戻すので、replan の前の行は窓に入らない。

use rusqlite::{Connection, params};

use crate::execution_plan::{RunRow, WorkUnitRow};
use crate::store::{SqliteStore, StoreError};

/// 窓を決めるのに読む run の行の欄。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::store) struct WindowRun {
    pub(in crate::store) run_id: String,
    pub(in crate::store) seq: u32,
    pub(in crate::store) has_checkpoint: bool,
}

/// D2 の窓の始まり。`rows`（`started_at`・`seq` の昇順）のうち `rows[start..]` が窓。窓が空なら `rows.len()`。
pub(in crate::store) fn checkpoint_window_start(
    rows: &[WindowRun],
    runs: u32,
    last_run_id: Option<&str>,
) -> usize {
    let limit = match last_run_id {
        Some(id) if !rows.iter().any(|r| r.run_id == id) => runs.saturating_sub(1),
        _ => runs,
    };
    let mut start = rows.len();
    let mut newer: Option<u32> = None;
    for (i, row) in rows.iter().enumerate().rev() {
        if row.seq > limit || newer.is_some_and(|seq| row.seq >= seq) {
            break;
        }
        start = i;
        newer = Some(row.seq);
    }
    start
}

/// D1 の導出値: 窓の中で checkpoint を持つ最も新しい行の run_id。無ければ `None`。
pub(in crate::store) fn last_checkpoint_run_id<'a>(
    rows: &'a [WindowRun],
    runs: u32,
    last_run_id: Option<&str>,
) -> Option<&'a str> {
    let start = checkpoint_window_start(rows, runs, last_run_id);
    rows[start..]
        .iter()
        .rev()
        .find(|r| r.has_checkpoint)
        .map(|r| r.run_id.as_str())
}

impl SqliteStore {
    /// unit の run の行（窓の判定に要る欄だけ。D2 の並び）。
    fn window_runs_tx(conn: &Connection, work_unit_id: &str) -> Result<Vec<WindowRun>, StoreError> {
        let mut stmt = conn.prepare_cached(
            "SELECT run_id, seq, checkpoint_json IS NOT NULL FROM runs WHERE work_unit_id = ?1 \
             ORDER BY started_at ASC, seq ASC",
        )?;
        let rows = stmt.query_map(params![work_unit_id], |row| {
            Ok(WindowRun {
                run_id: row.get(0)?,
                seq: row.get(1)?,
                has_checkpoint: row.get(2)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// D1: `wu` の `runs`・`last_run_id` と、同じ接続で読んだ `runs` の行から導出値を求め、
    /// `wu.last_checkpoint_run_id` に入れる。work_units を読む SELECT と `recover_work_unit` の唯一の入口。
    pub(in crate::store) fn fill_last_checkpoint_run_id_tx(
        conn: &Connection,
        mut wu: WorkUnitRow,
    ) -> Result<WorkUnitRow, StoreError> {
        let rows = Self::window_runs_tx(conn, &wu.id)?;
        wu.last_checkpoint_run_id =
            last_checkpoint_run_id(&rows, wu.runs, wu.last_run_id.as_deref()).map(str::to_owned);
        Ok(wu)
    }

    /// D1/D4: `wu`（store から読んだ行。`runs`・`last_run_id` を使う）の現在の窓の run の行（D2 の並び）。
    /// 窓は `last_checkpoint_run_id` と同じ [`checkpoint_window_start`] で決める。
    pub fn work_unit_checkpoint_window(&self, wu: &WorkUnitRow) -> Result<Vec<RunRow>, StoreError> {
        let mut rows = self.runs_for_work_unit(&wu.id)?;
        let keys: Vec<WindowRun> = rows
            .iter()
            .map(|r| WindowRun {
                run_id: r.run_id.clone(),
                seq: r.seq,
                has_checkpoint: r.checkpoint.is_some(),
            })
            .collect();
        let start = checkpoint_window_start(&keys, wu.runs, wu.last_run_id.as_deref());
        Ok(rows.split_off(start))
    }
}

#[cfg(test)]
#[path = "checkpoint_window_tests.rs"]
mod tests;
