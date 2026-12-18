//! migration 0130（ADR 2026-12-10-evaluation-record-wake）の試験。main の 0129（`objective_decisions`）まで当てた
//! schema 129 の DB に 0130 だけを当てる。
//!
//! 守る不変条件（no-data-loss）: 0130 は schema 129 の `project_wakes` の行（id・key・kind・出所・消費の記録。
//! 未消費の行も消費済みの行も）をそのまま写し、`kind` の CHECK に `evaluation_recorded` を足す。表と一緒に消える
//! index `project_wakes_pending`（0112）と、最大 id の行の DELETE を拒む trigger `project_wakes_keep_max`（0118）を
//! 作り直す。main の 0129 の表 `objective_decisions` とその行・index・追記専用の trigger、events の部分 index
//! `idx_events_retried_from` には触れない。schema_version は 130 になり、main の 0128・0129 の記録は残る。
//!
//! なぜこの試験が要るか: この migration は goal-loop の親 branch で 0128 として作られ、main の 0128
//! （`0128_drop_work_unit_last_checkpoint_run_id.sql`）と重なって 0129 に、さらに main の 0129
//! （`0129_objective_decisions.sql`）と重なって 0130 に付け直した。前の 128→129 の試験は schema 128 の DB を作って
//! 次の版を 1 つだけ当てていたので、付け直しの後に当たるのは main の 0129 で、0130 は「129 が当たった後」に当たる。
//! その試験は schema_version 129 を期待し、`objective_decisions` の行を置かないので、本番の順序（main の 0129 が
//! 当たった DB に 0130 だけが当たる）で 0130 の表の作り直しが 0129 の表・行・trigger を残すかを検出できない。
//! この試験は migration 1..=129 を実際に当てて main の d995aeb4 以降と同じ schema 129 の DB を作り、そこから
//! `SqliteStore::open` で 0130 だけを当てる。本番の current が schema 128 のまま取り込まれる場合（128→129→130 を
//! 1 回の起動で当てる）は、`schema_128_to_130_*` が同じ不変条件を確かめる。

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

type ObjectiveDecisionRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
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

/// `objective_decisions`（0129）の行の必須の列（id の順）。
fn objective_rows(conn: &Connection) -> Vec<ObjectiveDecisionRow> {
    conn.prepare(
        "SELECT id, project_id, objective_key, kind, reason, refs, fingerprints, created_at \
         FROM objective_decisions ORDER BY id",
    )
    .unwrap()
    .query_map([], |r| {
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

/// 表 `table` の index と trigger の名前と SQL（名前の順）。
fn table_objects(conn: &Connection, table: &str) -> Vec<(String, String, String)> {
    conn.prepare(
        "SELECT type, name, sql FROM sqlite_master WHERE tbl_name = ?1 \
         AND type IN ('index', 'trigger') AND sql IS NOT NULL ORDER BY name",
    )
    .unwrap()
    .query_map([table], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

/// 0129 が足す index `idx_events_retried_from` の SQL（無ければ `None`）。
fn retried_index(conn: &Connection) -> Option<String> {
    conn.query_row(
        "SELECT sql FROM sqlite_master WHERE type = 'index' AND name = 'idx_events_retried_from'",
        [],
        |r| r.get(0),
    )
    .ok()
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

/// 版 1..=`upto`（`RESERVED_VERSIONS` を除く）の migration を順に当てた DB。
/// 接続の PRAGMA は store の接続と同じ WAL・`synchronous=NORMAL`（既定の journal では版ごとの fsync で遅い）。
fn schema_db(path: &std::path::Path, upto: u32) -> Connection {
    let mut conn = Connection::open(path).unwrap();
    conn.pragma_update(None, "synchronous", "NORMAL").unwrap();
    let _: String = conn
        .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
        .unwrap();
    conn.execute_batch(
        "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL)",
    )
    .unwrap();
    for version in 1..=upto {
        if crate::migration_registry::RESERVED_VERSIONS.contains(&version) {
            continue;
        }
        SqliteStore::apply_migration_version(&mut conn, version).unwrap();
    }
    assert_eq!(*applied_versions(&conn).last().unwrap(), upto);
    conn
}

/// 0130 の前の `project_wakes` に行を置き、0130 の前の形（CHECK・index・trigger）を確かめる。
/// id は飛ばして置く（0130 が id を写すことを見る）。id 3 は消費済み、id 7（最大）は未消費。
fn seed_wakes(conn: &Connection) {
    // main の 0128 が当たっている（列が無い）。
    assert!(!has_column(conn, "work_units", "last_checkpoint_run_id"));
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
        "the schema before 0130 rejects evaluation_recorded"
    );
    assert!(
        conn.execute("DELETE FROM project_wakes WHERE id = 7", [])
            .is_err(),
        "the schema before 0130 has the 0118 trigger"
    );
    let objects = table_objects(conn, "project_wakes");
    let names: Vec<&str> = objects.iter().map(|(_, n, _)| n.as_str()).collect();
    assert_eq!(names, ["project_wakes_keep_max", "project_wakes_pending"]);
    assert_eq!(rows(conn).len(), 2);
}

/// store を開いて 0130 を当て、wake の行・index・trigger が残り、`evaluation_recorded` が入ることを確かめる。
/// 戻り値は開き直した接続（版数の記録を呼び出し側で見る）。
fn open_and_check_wakes(
    path: &std::path::Path,
    before_rows: &[ProjectWakeRow],
    before_objects: &[(String, String, String)],
) -> Connection {
    let now = t("2026-12-18T00:00:00Z");
    let s = SqliteStore::open(path).unwrap();
    assert_eq!(s.schema_version().unwrap(), 130);
    assert_eq!(crate::SCHEMA_VERSION, 130);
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
        "schema 130 accepts evaluation_recorded"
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

    let conn = Connection::open(path).unwrap();
    assert_eq!(
        rows(&conn)[..2],
        before_rows[..],
        "0130 keeps the wake rows"
    );
    assert_eq!(
        table_objects(&conn, "project_wakes"),
        before_objects,
        "0130 recreates the 0112 index and the 0118 trigger with the same definitions"
    );
    let max: i64 = conn
        .query_row("SELECT MAX(id) FROM project_wakes", [], |r| r.get(0))
        .unwrap();
    assert!(
        conn.execute("DELETE FROM project_wakes WHERE id = ?1", [max])
            .is_err(),
        "the trigger keeps the maximum id"
    );
    // main の 0128 は当て直されない（列は無いまま）。
    assert!(!has_column(&conn, "work_units", "last_checkpoint_run_id"));
    conn
}

#[test]
fn schema_129_to_130_keeps_wake_rows_index_trigger_and_objective_decisions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("celeris.db");
    let (before_rows, before_objects, before_versions, before_decisions, before_decision_objects) = {
        let conn = schema_db(&path, 129);
        seed_wakes(&conn);
        // main の 0129 の表に行を置く（0130 の表の作り直しが触れないことを見る）。
        conn.execute_batch(
            "INSERT INTO objective_decisions (id, project_id, objective_key, kind, reason, \
             reevaluate_when, refs, fingerprints, decided_by, thread_id, run_id, human_epoch, \
             created_at) VALUES \
             ('od-1', 'p1', 'o1', 'adopt', '採る', NULL, '[\"r1\"]', '[\"f1\"]', 'cos', NULL, NULL, \
              3, '2026-12-17T00:00:00Z'), \
             ('od-2', 'p1', 'o1', 'hold', '待つ', '{\"after\":\"x\"}', '[]', '[]', 'cos', 't1', \
              'run-1', NULL, '2026-12-17T00:00:01Z');",
        )
        .unwrap();
        let decision_objects = table_objects(&conn, "objective_decisions");
        let names: Vec<&str> = decision_objects
            .iter()
            .map(|(_, n, _)| n.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "objective_decisions_no_delete",
                "objective_decisions_no_update",
                "objective_decisions_project"
            ]
        );
        assert!(
            retried_index(&conn).is_some(),
            "schema 129 has 0129's index"
        );
        (
            rows(&conn),
            table_objects(&conn, "project_wakes"),
            applied_versions(&conn),
            objective_rows(&conn),
            decision_objects,
        )
    };
    assert_eq!(before_decisions.len(), 2);

    let conn = open_and_check_wakes(&path, &before_rows, &before_objects);
    // 0130 だけが足され、main の 0128・0129 は当て直されない（記録はそのまま）。
    let mut expected = before_versions;
    expected.push(130);
    assert_eq!(applied_versions(&conn), expected);
    // main の 0129 の表・行・index・追記専用の trigger は残る。
    assert_eq!(
        objective_rows(&conn),
        before_decisions,
        "0130 keeps the objective_decisions rows"
    );
    assert_eq!(
        table_objects(&conn, "objective_decisions"),
        before_decision_objects,
        "0130 keeps the objective_decisions index and triggers"
    );
    assert!(retried_index(&conn).is_some(), "0130 keeps 0129's index");
    assert!(
        conn.execute("DELETE FROM objective_decisions WHERE id = 'od-1'", [])
            .is_err(),
        "objective_decisions is still append-only"
    );
}

/// 本番の current が schema 128（main の 0129 の前）のまま取り込まれる場合: 1 回の起動で 0129 と 0130 が当たり、
/// wake の行・index・trigger は同じく残る。
#[test]
fn schema_128_to_130_keeps_wake_rows_index_and_trigger() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("celeris.db");
    let (before_rows, before_objects, before_versions) = {
        let conn = schema_db(&path, 128);
        seed_wakes(&conn);
        assert!(retried_index(&conn).is_none(), "schema 128 has no 0129");
        (
            rows(&conn),
            table_objects(&conn, "project_wakes"),
            applied_versions(&conn),
        )
    };
    let conn = open_and_check_wakes(&path, &before_rows, &before_objects);
    let mut expected = before_versions;
    expected.extend([129, 130]);
    assert_eq!(applied_versions(&conn), expected);
    assert!(objective_rows(&conn).is_empty());
    assert!(retried_index(&conn).is_some());
}
