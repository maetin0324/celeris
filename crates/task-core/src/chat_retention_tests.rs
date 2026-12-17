//! ADR 2026-12-13-tick-git-nfs-stall §31: chat の retention の書き込み transaction。
//!
//! 守る不変条件: 1 回の書き込み transaction で触る行は [`CHAT_EVENTS_RETENTION_BATCH`] 以下で、消す行・残す行・feed cursor の
//! 結果は直す前の 1 回の transaction（`old_retention` に直す前の SQL をそのまま写した）と同じ。既存の試験（`store_tests` の
//! `chat_store_event_retention_and_cursor_expiry_use_injected_clock`）は数行の DB で結果だけを見るので、transaction の数と
//! 1 回に触る行の数を検出できない。
//!
//! 測定（`#[ignore]`）: `cargo nextest run -p task-core --release --run-ignored only chat_events_retention_lock_measure
//! --no-capture`。結果は進捗に写す。
//!
//! 行数の仮定（本番の DB は読まない）: chat_events 100 万行（`CHAT_RETENTION_MEASURE_EVENTS` で変える）、chat_runs 2 万行・
//! thread 200。chat_events の 6 割が `text_delta`（80 byte）、2 割が `tool`（1200 byte）、2 割が `message`（800 byte）。
//! stream の行（text_delta・tool）は retention の内側の run（全 run の 1 割）のもので、今回の pass で消えるのは
//! 期限を過ぎた run 1 つの 100 行だけ（本番の 12-17 03:11Z の `events_removed` 73 と同じ桁）。

use std::time::Instant;

use rusqlite::{Connection, OptionalExtension, params};
use time::{Duration, OffsetDateTime};

use super::CHAT_EVENTS_RETENTION_BATCH;
use crate::chat::store as chat_store;
use crate::store::SqliteStore;

const RUNS: i64 = 20_000;

fn build(path: &std::path::Path, events: i64) {
    drop(SqliteStore::open(path).expect("migrate"));
    let conn = Connection::open(path).expect("open");
    conn.execute_batch("PRAGMA journal_mode=WAL; BEGIN;")
        .expect("begin");
    conn.execute(
        "WITH RECURSIVE n(x) AS (SELECT 0 UNION ALL SELECT x+1 FROM n WHERE x<?1-1)
         INSERT INTO chat_runs(run_id,thread_id,input_message_id,state,started_at,finished_at)
         SELECT 'r'||x, 't'||(x%200), 'm'||x, 'completed', '2026-01-01T00:00:00.000Z',
                CASE WHEN x < ?1*9/10 THEN '2026-01-01T00:00:00.000Z' ELSE '2026-12-16T00:00:00.000Z' END
         FROM n",
        params![RUNS],
    )
    .expect("runs");
    conn.execute(
        "INSERT INTO chat_runs(run_id,thread_id,input_message_id,state,started_at,finished_at)
         VALUES('r-expired','t7','m-expired','completed','2026-11-01T00:00:00.000Z','2026-11-01T00:00:00.000Z')",
        [],
    )
    .expect("expired run");
    conn.execute(
        "WITH RECURSIVE n(x) AS (SELECT 0 UNION ALL SELECT x+1 FROM n WHERE x<?1-1)
         INSERT INTO chat_events(thread_id,run_id,message_id,type,payload_json,created_at)
         SELECT 't'||(x%200),
                CASE WHEN x%10<8 THEN 'r'||(?2*9/10 + x%(?2/10)) ELSE 'r'||(x%?2) END,
                NULL,
                CASE WHEN x%10<6 THEN 'text_delta' WHEN x%10<8 THEN 'tool' ELSE 'message' END,
                printf('%.*c', CASE WHEN x%10<6 THEN 80 WHEN x%10<8 THEN 1200 ELSE 800 END, 'x'),
                '2026-12-16T00:00:00.000Z'
         FROM n",
        params![events, RUNS],
    )
    .expect("events");
    conn.execute(
        "WITH RECURSIVE n(x) AS (SELECT 0 UNION ALL SELECT x+1 FROM n WHERE x<99)
         INSERT INTO chat_events(thread_id,run_id,message_id,type,payload_json,created_at)
         SELECT 't7','r-expired',NULL,'text_delta',printf('%.*c',80,'x'),'2026-11-01T00:00:00.000Z' FROM n",
        [],
    )
    .expect("expired events");
    conn.execute_batch("COMMIT; PRAGMA wal_checkpoint(TRUNCATE);")
        .expect("commit");
}

#[test]
#[ignore = "measurement: builds a large DB in TMPDIR"]
fn chat_events_retention_lock_measure() {
    let events: i64 = std::env::var("CHAT_RETENTION_MEASURE_EVENTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1_000_000);
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("measure.sqlite3");
    let built = Instant::now();
    build(&path, events);
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    eprintln!(
        "built events={events} runs={RUNS} db_bytes={size} in {} ms",
        built.elapsed().as_millis()
    );
    let now = OffsetDateTime::parse(
        "2026-12-17T03:11:22Z",
        &time::format_description::well_known::Rfc3339,
    )
    .expect("now");
    let s = SqliteStore::open(&path).expect("store");
    let started = Instant::now();
    let report = s
        .chat_events_retention(now, Duration::days(30))
        .expect("retention");
    eprintln!(
        "retention: wall_ms={} report={report:?}",
        started.elapsed().as_millis()
    );
}

const CUTOFF_NOW: &str = "2026-12-17T03:11:22Z";

fn now() -> OffsetDateTime {
    OffsetDateTime::parse(CUTOFF_NOW, &time::format_description::well_known::Rfc3339).expect("now")
}

/// thread 3 つ・run 6 つ（期限を過ぎた終端の run・retention の内側の run・走っている run・期限を過ぎた queued の run）、
/// stream と message の行を交ぜ、thread `t1` には既に watermark（小さい値）、`t2` には大きい値を置く。
fn fixture(s: &SqliteStore, expired_rows: i64) {
    let conn = chat_store::writer(s).expect("writer");
    conn.execute_batch(
        "INSERT INTO chat_runs(run_id,thread_id,input_message_id,state,started_at,finished_at) VALUES
           ('old1','t1','m1','completed','2026-10-01T00:00:00.000Z','2026-10-01T00:00:00.000Z'),
           ('old2','t2','m2','failed','2026-10-02T00:00:00.000Z','2026-10-02T00:00:00.000Z'),
           ('old3','t3','m3','interrupted','2026-10-03T00:00:00.000Z','2026-10-03T00:00:00.000Z'),
           ('recent','t1','m4','completed','2026-12-10T00:00:00.000Z','2026-12-10T00:00:00.000Z'),
           ('live','t2','m5','running','2026-12-17T00:00:00.000Z',NULL),
           ('queued_old','t3','m6','queued','2026-10-01T00:00:00.000Z','2026-10-01T00:00:00.000Z');
         INSERT INTO feed_cursor(name,value) VALUES ('chat_events_purged:t1','1'),('chat_events_purged:t2','999999');",
    )
    .expect("runs");
    let mut insert = conn
        .prepare(
            "INSERT INTO chat_events(thread_id,run_id,message_id,type,payload_json,created_at)
             VALUES(?1,?2,NULL,?3,'{}','2026-10-01T00:00:00.000Z')",
        )
        .expect("insert");
    for i in 0..expired_rows {
        let (thread, run) = match i % 3 {
            0 => ("t1", "old1"),
            1 => ("t2", "old2"),
            _ => ("t3", "old3"),
        };
        let kind = if i % 2 == 0 { "text_delta" } else { "tool" };
        insert
            .execute(params![thread, run, kind])
            .expect("expired row");
        // 期限を過ぎた run の stream 以外の行と、他の run の stream の行を間に挟む。
        let (thread, run, kind) = match i % 4 {
            0 => ("t1", "old1", "message"),
            1 => ("t1", "recent", "text_delta"),
            2 => ("t2", "live", "tool"),
            _ => ("t3", "queued_old", "text_delta"),
        };
        insert
            .execute(params![thread, run, kind])
            .expect("kept row");
    }
}

/// 直す前の `chat_events_retention`（1 回の BEGIN IMMEDIATE で選び、消し、watermark を上げる）の SQL をそのまま写したもの。
fn old_retention(s: &SqliteStore, now: OffsetDateTime, retention: Duration) -> usize {
    let cutoff = chat_store::chat_ts(now - retention);
    let mut conn = chat_store::writer(s).expect("writer");
    let tx = chat_store::immediate(&mut conn).expect("tx");
    const TARGET: &str = "type IN ('text_delta','tool') AND run_id IN \
         (SELECT run_id FROM chat_runs WHERE finished_at IS NOT NULL AND finished_at<=?1 \
          AND state IN ('completed','stopped','failed','interrupted'))";
    let marks: Vec<(String, i64)> = {
        let mut stmt = tx
            .prepare(&format!(
                "SELECT thread_id,MAX(id) FROM chat_events WHERE {TARGET} GROUP BY thread_id"
            ))
            .expect("select");
        stmt.query_map(params![cutoff], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("marks")
            .collect::<Result<_, _>>()
            .expect("marks")
    };
    let removed = tx
        .execute(
            &format!("DELETE FROM chat_events WHERE {TARGET}"),
            params![cutoff],
        )
        .expect("delete");
    for (thread_id, max_id) in marks {
        let name = format!("chat_events_purged:{thread_id}");
        let prev: i64 = tx
            .query_row(
                "SELECT value FROM feed_cursor WHERE name=?1",
                params![name],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .expect("prev")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        crate::feed::feed_cursor_put(&tx, &name, &prev.max(max_id).to_string()).expect("put");
    }
    tx.commit().expect("commit");
    removed
}

type Snapshot = (Vec<(i64, String, String, String)>, Vec<(String, String)>);

fn snapshot(s: &SqliteStore) -> Snapshot {
    let conn = chat_store::writer(s).expect("writer");
    let events = conn
        .prepare("SELECT id,thread_id,COALESCE(run_id,''),type FROM chat_events ORDER BY id")
        .expect("events")
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .expect("events")
        .collect::<Result<_, _>>()
        .expect("events");
    let cursors = conn
        .prepare("SELECT name,value FROM feed_cursor WHERE name LIKE 'chat_events_purged:%' ORDER BY name")
        .expect("cursors")
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .expect("cursors")
        .collect::<Result<_, _>>()
        .expect("cursors");
    (events, cursors)
}

/// 期限を過ぎた行が上限の 2 倍より多いとき、書き込み transaction は 3 回で、どれも上限以下の行しか触らない。消した行・残した
/// 行・watermark は直す前の 1 回の transaction と同じ。直す前の code は 1 回の transaction で全てを消す（数を返さない）。
#[test]
fn chat_events_retention_caps_rows_per_write_transaction_with_the_old_result() {
    let expired = i64::try_from(CHAT_EVENTS_RETENTION_BATCH).expect("batch") * 2 + 7;
    let retention = Duration::days(30);
    let old = SqliteStore::open_in_memory().expect("old");
    let new = SqliteStore::open_in_memory().expect("new");
    fixture(&old, expired);
    fixture(&new, expired);
    let before = snapshot(&new);
    let old_removed = old_retention(&old, now(), retention);
    let report = new
        .chat_events_retention(now(), retention)
        .expect("retention");
    assert_eq!(report.removed, old_removed);
    assert_eq!(report.removed, usize::try_from(expired).expect("expired"));
    assert_eq!(report.transactions, 3);
    assert_eq!(report.max_rows_per_transaction, CHAT_EVENTS_RETENTION_BATCH);
    let after = snapshot(&new);
    assert_eq!(
        after,
        snapshot(&old),
        "removed rows, kept rows and watermarks"
    );
    assert!(after.0.len() < before.0.len());
    // t2 の watermark は前の大きい値のまま、t1・t3 は消した最大の id。
    assert!(
        after
            .1
            .contains(&("chat_events_purged:t2".into(), "999999".into()))
    );
    // 2 回目は何も消さず、書き込み transaction を取らない。
    let again = new.chat_events_retention(now(), retention).expect("again");
    assert_eq!((again.removed, again.transactions), (0, 0));
    assert_eq!(snapshot(&new), after);
}

/// 上限が小さい（2 行）ときも、途中の commit のたびに消した行は thread の watermark 以下にあり、最後の結果は直す前と同じ。
#[test]
fn chat_events_retention_small_batches_keep_removed_rows_under_the_watermark() {
    let retention = Duration::days(30);
    let old = SqliteStore::open_in_memory().expect("old");
    let new = SqliteStore::open_in_memory().expect("new");
    fixture(&old, 9);
    fixture(&new, 9);
    old_retention(&old, now(), retention);
    let report = super::retention_batched(&new, now(), retention, 2, std::time::Duration::ZERO)
        .expect("retention");
    assert_eq!(report.removed, 9);
    assert_eq!(report.transactions, 5);
    assert_eq!(report.max_rows_per_transaction, 2);
    assert_eq!(snapshot(&new), snapshot(&old));
}
