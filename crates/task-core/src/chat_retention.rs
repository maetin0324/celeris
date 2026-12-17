//! ADR 2026-10-05-cos-chat-home D2 の chat_events の retention（run が終わってから `retention` を過ぎた `text_delta`・`tool`
//! の行を消し、thread ごとの watermark〈`feed_cursor` の `chat_events_purged:<thread>`〉を上げる）。
//!
//! ADR 2026-12-13-tick-git-nfs-stall §31: 消す候補は読みの transaction（WAL。書き込みロックを持たない）で集め、書き込みの
//! transaction 1 回につき [`CHAT_EVENTS_RETENTION_BATCH`] 行までを id の昇順に消す。daemon の `chat gc`（`crates/celeris/src/chat_gc.rs`）
//! が 1 時間ごとに呼ぶ。

use rusqlite::{OptionalExtension, params};
use time::OffsetDateTime;

use crate::chat::ChatError;
use crate::chat::store::{
    CHAT_EVENTS_PURGED_PREFIX as PURGED_PREFIX, chat_ts, immediate, read_tx, writer,
};
use crate::store::SqliteStore;

impl SqliteStore {
    /// D2 retention: removes `text_delta`/`tool` events of runs that finished at or before
    /// `now - retention` and raises each affected thread's watermark. Messages, runs and other
    /// events stay.
    ///
    /// ADR 2026-12-13-tick-git-nfs-stall §31: the candidates are read in a read transaction (WAL: it
    /// does not hold the write lock), then removed in ascending id order, at most
    /// [`CHAT_EVENTS_RETENTION_BATCH`] rows per write transaction, each row re-checked against the
    /// target condition inside that transaction. Every commit leaves the removed rows at or below
    /// the thread's watermark, and after the last one the removed rows and the watermark are the
    /// ones the former single transaction produced.
    pub fn chat_events_retention(
        &self,
        now: OffsetDateTime,
        retention: time::Duration,
    ) -> Result<ChatRetentionReport, ChatError> {
        retention_batched(
            self,
            now,
            retention,
            CHAT_EVENTS_RETENTION_BATCH,
            CHAT_EVENTS_RETENTION_PAUSE,
        )
    }
}

/// [`SqliteStore::chat_events_retention`] with the batch size and the pause between write transactions
/// given (tests use a small batch and no pause).
pub(crate) fn retention_batched(
    store: &SqliteStore,
    now: OffsetDateTime,
    retention: time::Duration,
    batch: usize,
    pause: std::time::Duration,
) -> Result<ChatRetentionReport, ChatError> {
    let cutoff = chat_ts(now - retention);
    let candidates: Vec<i64> = read_tx(store, |conn| {
        let mut stmt = conn.prepare(&format!(
            "SELECT e.id FROM chat_events e WHERE {RETENTION_TARGET} ORDER BY e.id"
        ))?;
        Ok(stmt
            .query_map(params![cutoff], |row| row.get(0))?
            .collect::<Result<_, _>>()?)
    })?;
    let mut report = ChatRetentionReport::default();
    for (n, chunk) in candidates.chunks(batch.max(1)).enumerate() {
        if n > 0 && !pause.is_zero() {
            // Let writers waiting on busy_timeout take the lock between two batches.
            std::thread::sleep(pause);
        }
        let mut conn = writer(store)?;
        let tx = immediate(&mut conn)?;
        let held = std::time::Instant::now();
        let mut marks: std::collections::BTreeMap<String, i64> = Default::default();
        let mut removed = 0;
        {
            let mut pick = tx.prepare_cached(&format!(
                "SELECT e.thread_id FROM chat_events e WHERE e.id=?2 AND {RETENTION_TARGET}"
            ))?;
            let mut delete = tx.prepare_cached("DELETE FROM chat_events WHERE id=?1")?;
            for id in chunk {
                let Some(thread_id) = pick
                    .query_row(params![cutoff, id], |row| row.get::<_, String>(0))
                    .optional()?
                else {
                    continue;
                };
                removed += delete.execute(params![id])?;
                let mark = marks.entry(thread_id).or_insert(*id);
                *mark = (*mark).max(*id);
            }
        }
        for (thread_id, max_id) in marks {
            let name = format!("{PURGED_PREFIX}{thread_id}");
            let prev: i64 = tx
                .query_row(
                    "SELECT value FROM feed_cursor WHERE name=?1",
                    params![name],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            crate::feed::feed_cursor_put(&tx, &name, &prev.max(max_id).to_string())?;
        }
        tx.commit()?;
        let held = held.elapsed();
        drop(conn);
        report.removed += removed;
        report.note_transaction(chunk.len(), held);
    }
    Ok(report)
}

/// ADR 2026-12-13-tick-git-nfs-stall §31: rows removed by one write transaction of the chat event retention at most.
pub const CHAT_EVENTS_RETENTION_BATCH: usize = 500;
/// The pause between two write transactions of the retention: SQLite's busy handler sleeps at most 100 ms between
/// two tries, so a writer waiting on busy_timeout tries at least once while the retention does not hold the lock.
const CHAT_EVENTS_RETENTION_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);
/// The rows `e` of `chat_events` the retention removes (`?1` is the cutoff). The run is looked up by its primary key
/// per row: the former `run_id IN (SELECT … FROM chat_runs …)` rebuilt the whole run list at every execution, which
/// the per-row re-check inside the write transaction would repeat for every row.
const RETENTION_TARGET: &str = "e.type IN ('text_delta','tool') AND EXISTS \
     (SELECT 1 FROM chat_runs r WHERE r.run_id=e.run_id AND r.finished_at IS NOT NULL AND r.finished_at<=?1 \
      AND r.state IN ('completed','stopped','failed','interrupted'))";

/// What one [`SqliteStore::chat_events_retention`] did (the `chat gc pass` log).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChatRetentionReport {
    /// Removed events.
    pub removed: usize,
    /// Write transactions taken (0 when nothing was due).
    pub transactions: usize,
    /// The most candidate rows one write transaction touched.
    pub max_rows_per_transaction: usize,
    /// The longest time one write transaction held the write lock.
    pub lock_max: std::time::Duration,
    /// The write lock held, summed over the transactions.
    pub lock_total: std::time::Duration,
}

impl ChatRetentionReport {
    fn note_transaction(&mut self, rows: usize, held: std::time::Duration) {
        self.transactions += 1;
        self.max_rows_per_transaction = self.max_rows_per_transaction.max(rows);
        self.lock_max = self.lock_max.max(held);
        self.lock_total += held;
    }
}

#[cfg(test)]
#[path = "chat_retention_tests.rs"]
mod tests;
