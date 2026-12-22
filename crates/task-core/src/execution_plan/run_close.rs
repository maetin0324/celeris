//! runs 索引の行を `WorkerFinished` で閉じる（events の派生。`SqliteStore::append_event_tx_at` が event と同じ transaction で
//! 呼ぶ。`crate::cluster_job::apply_event_tx` と同じ形）。
//!
//! - Phase F5-fix3: `WorkerFinished` を書いたら、その run の `runs` 行がまだ `running` なら同じ transaction で終端にする（status は
//!   `end` から、無ければ `harness_error`。`finished_at` は event の ts）。`task_ops::replay::rebuild_work_units_and_runs` と同じ規則
//!   なので `replay --check` と食い違わない。既に `run_index_finish` で閉じた行（checkpoint 等を持つ）には触れない。dogfood 4 回目、
//!   lease 失効の requeue（`reclaim_expired_leases`）は `WorkerFinished` だけを書き、`runs` 行は `running` のまま残っていた。
//!   どの経路で run を終えても行が閉じるよう、ここで保証する。
//! - ADR 2026-11-06-budget-usd-caps 付記 2026-12-22 A2: 閉じる event が usage を持たず、行が読める `usage_json`（harness が途中で
//!   報告した累積。`SqliteStore::run_index_progress_usage`）を持つなら、その値を usage に入れた event を返し、呼び出し側はそれを
//!   追記する（既にある event は書き換えない。付記 A4）。中断で閉じる全経路（停止・orphan_takeover・コメント・drain・
//!   `abort_stale_runs`・R6-1）がここを通るので、events と runs 索引が同じ usage を持つ。daemon が何も知らない run（`usage_json`
//!   が NULL か読めない）は usage 無しのまま（費用不明。付記 A3）。

use std::borrow::Cow;

use rusqlite::{Connection, OptionalExtension, params};

use super::RunIndexStatus;
use crate::model::{Event, Usage};

/// `event` が `WorkerFinished` なら runs の行を閉じ、追記する event を返す（上の 2 つの規則）。それ以外の event はそのまま返す。
/// 誤りは `rusqlite::Error` で返す（store の型に依存しない。呼び出し側の store が `StoreError` に写す）。
pub(crate) fn close_run_row_tx<'e>(
    conn: &Connection,
    event: &'e Event,
    ts: &str,
) -> rusqlite::Result<Cow<'e, Event>> {
    let json = |v: Result<String, serde_json::Error>| {
        v.map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
    };
    let Event::WorkerFinished {
        run_id,
        usage,
        metrics,
        end,
        ..
    } = event
    else {
        return Ok(Cow::Borrowed(event));
    };
    let reported: Option<Usage> = match usage {
        Some(_) => None,
        None => conn
            .query_row(
                "SELECT usage_json FROM runs WHERE run_id = ?1 AND status = 'running'",
                params![run_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok()),
    };
    let status = end
        .map(RunIndexStatus::from_run_end)
        .unwrap_or(RunIndexStatus::HarnessError);
    conn.execute(
        "UPDATE runs SET status = ?1, usage_json = COALESCE(?2, usage_json), \
         metrics_json = COALESCE(?3, metrics_json), finished_at = ?4 \
         WHERE run_id = ?5 AND status = 'running'",
        params![
            status.as_str(),
            usage
                .as_ref()
                .map(|u| json(serde_json::to_string(u)))
                .transpose()?,
            metrics
                .as_ref()
                .map(|m| json(serde_json::to_string(m)))
                .transpose()?,
            ts,
            run_id,
        ],
    )?;
    let Some(reported) = reported else {
        return Ok(Cow::Borrowed(event));
    };
    let mut filled = event.clone();
    if let Event::WorkerFinished { usage, .. } = &mut filled {
        *usage = Some(reported);
    }
    Ok(Cow::Owned(filled))
}
