//! migration 0129（ADR 2026-12-10-evaluation-record-wake）の試験。schema 128 の DB に 0129 だけを当てる。
//!
//! 守る不変条件（no-data-loss）: 0129 は schema 128 の `project_wakes` の行（id・key・kind・出所・消費の記録。
//! 未消費の行も消費済みの行も）をそのまま写し、`kind` の CHECK に `evaluation_recorded` を足す。表と一緒に消える
//! index `project_wakes_pending`（0112）と、最大 id の行の DELETE を拒む trigger `project_wakes_keep_max`（0118）を
//! 作り直す。schema_version は 129 になり、main の 0128（`work_units.last_checkpoint_run_id` の削除）の記録は残る。
//!
//! なぜこの試験が要るか: この migration は goal-loop の親 branch で 0128 として作られ、main の 0128
//! （`0128_drop_work_unit_last_checkpoint_run_id.sql`）と番号が重なったので、main への取り込みで 0129 に付け直した。
//! 本番の DB は main の 0128 まで当たった schema 128 で、次の起動では 0129 だけが当たる。親の試験（127→128）は
//! 最新の DB を開いてから表を 0115 の形に戻し、版 128 の記録を消して「schema 127」を作っていた。付け直しの後は
//! 版 128 の記録が main の 0128 のものなので、その作り方では main の 0128 が当たっていない DB になり、
//! 「main の 0128 が当たった後に 0129 が当たる」本番の順序を通らない（開き直すと 0128 の DROP COLUMN が
//! もう一度走る）。この試験は migration 1..=128 を実際に当てて本番と同じ schema 128 の DB を作り、そこから
//! `SqliteStore::open` で 0129 だけを当てる。

use super::*;
use rusqlite::Connection;

type ProjectWakeRow = (
    i64,
    String,
    String,
    String,
    Option<i64>,
    Option<String>,
    String,
    Option<String>,
);

fn t(s: &str) -> OffsetDateTime {
    OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).unwrap()
}

/// `project_wakes` の全列（id の順）。
fn rows(conn: &Connection) -> Vec<ProjectWakeRow> {
    let mut stmt = conn
        .prepare(
            "SELECT id, project_id, wake_key, kind, source_event_id, source_ref, created_at, \
             consumed_by FROM project_wakes ORDER BY id",
        )
        .unwrap();
    stmt.query_map([], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
            r.get(6)?,
            r.get(7)?,
        ))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

/// `project_wakes` の index と trigger の名前と SQL（名前の順）。
fn wake_objects(conn: &Connection) -> Vec<(String, String, String)> {
    conn.prepare(
        "SELECT type, name, sql FROM sqlite_master WHERE tbl_name = 'project_wakes' \
         AND type IN ('index', 'trigger') AND sql IS NOT NULL ORDER BY name",
    )
    .unwrap()
    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

fn applied_versions(conn: &Connection) -> Vec<u32> {
    conn.prepare("SELECT version FROM schema_migrations ORDER BY version")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn has_column(conn: &Connection, table: &str, column: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info(?1) WHERE name = ?2",
        [table, column],
        |r| r.get(0),
    )
    .unwrap()
}

/// 本番と同じ schema 128 の DB: 版 1..=128（`RESERVED_VERSIONS` を除く）の migration を順に当てる。
/// 接続の PRAGMA は store の接続と同じ WAL・`synchronous=NORMAL`（既定の journal では版ごとの fsync で遅い）。
fn schema_128_db(path: &std::path::Path) -> Connection {
    let mut conn = Connection::open(path).unwrap();
    conn.pragma_update(None, "synchronous", "NORMAL").unwrap();
    let _: String = conn
        .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
        .unwrap();
    conn.execute_batch(
        "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL)",
    )
    .unwrap();
    for version in 1..=128 {
        if crate::migration_registry::RESERVED_VERSIONS.contains(&version) {
            continue;
        }
        SqliteStore::apply_migration_version(&mut conn, version).unwrap();
    }
    conn
}

#[test]
fn schema_128_to_129_keeps_wake_rows_index_and_trigger() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("celeris.db");
    let (before_rows, before_objects, before_versions) = {
        let conn = schema_128_db(&path);
        // schema 128 の形: main の 0128 が当たり（列が無い）、0129 はまだ当たっていない。
        assert_eq!(*applied_versions(&conn).last().unwrap(), 128);
        assert!(!has_column(&conn, "work_units", "last_checkpoint_run_id"));
        // id は飛ばして置く（0129 が id を写すことを見る）。id 3 は消費済み、id 7（最大）は未消費。
        conn.execute_batch(
            "INSERT INTO project_wakes (id, project_id, wake_key, kind, source_event_id, source_ref, \
             created_at, consumed_by) VALUES \
             (3, 'p1', 'cron:a', 'cron', NULL, NULL, '2026-12-10T00:00:00Z', 'decision-1'), \
             (7, 'p1', 'evidence_changed:root-1:7', 'evidence_changed', 7, 'root-1', \
              '2026-12-10T00:00:01Z', NULL);",
        )
        .unwrap();
        assert!(
            conn.execute(
                "INSERT INTO project_wakes (project_id, wake_key, kind, created_at) \
                 VALUES ('p1', 'old', 'evaluation_recorded', '2026-12-10T00:00:00Z')",
                [],
            )
            .is_err(),
            "schema 128 rejects evaluation_recorded"
        );
        assert!(
            conn.execute("DELETE FROM project_wakes WHERE id = 7", [])
                .is_err(),
            "schema 128 has the 0118 trigger"
        );
        let objects = wake_objects(&conn);
        let names: Vec<&str> = objects.iter().map(|(_, n, _)| n.as_str()).collect();
        assert_eq!(names, ["project_wakes_keep_max", "project_wakes_pending"]);
        (rows(&conn), objects, applied_versions(&conn))
    };
    assert_eq!(before_rows.len(), 2);

    let now = t("2026-12-18T00:00:00Z");
    let s = SqliteStore::open(&path).unwrap();
    assert_eq!(s.schema_version().unwrap(), 129);
    assert_eq!(crate::SCHEMA_VERSION, 129);
    s.project_controller_set_mode("p1", ControllerMode::Enabled, None, "human:t", now)
        .unwrap();
    let pending = s.project_wakes_pending("p1").unwrap();
    assert_eq!(
        pending.iter().map(|w| w.id).collect::<Vec<_>>(),
        [7],
        "the unconsumed row is still pending"
    );
    assert_eq!(
        s.project_wake_ingest(
            &[NewProjectWake {
                project_id: "p1".into(),
                wake_key: "evaluation_recorded:root-1:9".into(),
                kind: ProjectWakeKind::EvaluationRecorded,
                source_event_id: Some(9),
                source_ref: Some("root-1".into()),
            }],
            None,
            0,
            now,
        )
        .unwrap(),
        1,
        "schema 129 accepts evaluation_recorded"
    );
    let all = s.project_wakes_all("p1").unwrap();
    assert_eq!(all.len(), 3, "{all:?}");
    assert_eq!(all[2].kind, ProjectWakeKind::EvaluationRecorded);
    assert!(
        all[2].id > 7,
        "AUTOINCREMENT continues after the copied max id"
    );
    assert_eq!(s.project_wakes_pending("p1").unwrap().len(), 2);
    drop(s);

    let conn = Connection::open(&path).unwrap();
    assert_eq!(rows(&conn)[..2], before_rows[..], "0129 keeps the 128 rows");
    assert_eq!(
        wake_objects(&conn),
        before_objects,
        "0129 recreates the 0112 index and the 0118 trigger with the same definitions"
    );
    let max: i64 = conn
        .query_row("SELECT MAX(id) FROM project_wakes", [], |r| r.get(0))
        .unwrap();
    assert!(
        conn.execute("DELETE FROM project_wakes WHERE id = ?1", [max])
            .is_err(),
        "the trigger keeps the maximum id"
    );
    // 0129 だけが足され、main の 0128 は当て直されない（記録はそのまま、列は無いまま）。
    let mut expected = before_versions;
    expected.push(129);
    assert_eq!(applied_versions(&conn), expected);
    assert!(!has_column(&conn, "work_units", "last_checkpoint_run_id"));
}
