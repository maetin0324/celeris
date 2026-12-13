//! migration 0128（ADR 2026-12-10-evaluation-record-wake）の試験。
//!
//! 守る不変条件（no-data-loss）: 0128 は schema 127 の `project_wakes` の行（id・key・kind・出所・消費の記録）を残し、
//! `kind` の CHECK に `evaluation_recorded` を足す。表と一緒に消える index `project_wakes_pending` と trigger
//! `project_wakes_keep_max`（0118）を作り直す。既存の試験は schema 127 の表に行を置いてから上げる経路を通らない
//! （`project_roadmap_migration_0113_*` は 0112 から上げ、`project_wakes` に行を置かない）。

use super::*;
use rusqlite::Connection;

type ProjectWakeRow = (i64, String, String, Option<i64>, Option<String>);

fn t(s: &str) -> OffsetDateTime {
    OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).unwrap()
}

fn wake(key: &str, kind: ProjectWakeKind) -> NewProjectWake {
    NewProjectWake {
        project_id: "p1".into(),
        wake_key: key.into(),
        kind,
        source_event_id: Some(7),
        source_ref: Some("root-1".into()),
    }
}

fn rows(conn: &Connection) -> Vec<ProjectWakeRow> {
    let mut stmt = conn
        .prepare(
            "SELECT id, wake_key, kind, source_event_id, consumed_by FROM project_wakes ORDER BY id",
        )
        .unwrap();
    stmt.query_map([], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

#[test]
fn migration_0128_keeps_wake_rows_and_accepts_evaluation_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("celeris.db");
    let now = t("2026-12-10T00:00:00Z");
    {
        let s = SqliteStore::open(&path).unwrap();
        s.project_controller_set_mode("p1", ControllerMode::Enabled, None, "human:t", now)
            .unwrap();
        s.project_wake_ingest(
            &[
                wake("cron:a", ProjectWakeKind::Cron),
                wake(
                    "evidence_changed:root-1:7",
                    ProjectWakeKind::EvidenceChanged,
                ),
            ],
            None,
            0,
            now,
        )
        .unwrap();
    }
    let before = {
        // schema 127 の表に戻す（0115 の CHECK で作り直し、0118 の trigger を置き直す）。1 行を消費済みにする。
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(include_str!(
            "../../migrations/0115_project_wake_evidence_changed.sql"
        ))
        .unwrap();
        conn.execute_batch(
            "CREATE TRIGGER project_wakes_keep_max BEFORE DELETE ON project_wakes \
             WHEN OLD.id = (SELECT MAX(id) FROM project_wakes) \
             BEGIN SELECT RAISE(ABORT, 'retention must preserve maximum id'); END; \
             UPDATE project_wakes SET consumed_by = 'decision-1' WHERE wake_key = 'cron:a'; \
             DELETE FROM schema_migrations WHERE version = 128;",
        )
        .unwrap();
        assert!(
            conn.execute(
                "INSERT INTO project_wakes (project_id, wake_key, kind, created_at) \
                 VALUES ('p1', 'old', 'evaluation_recorded', '2026-12-10T00:00:00Z')",
                [],
            )
            .is_err(),
            "schema 127 rejects evaluation_recorded"
        );
        rows(&conn)
    };
    assert_eq!(before.len(), 2);
    let s = SqliteStore::open(&path).unwrap();
    assert_eq!(s.schema_version().unwrap(), 128);
    assert_eq!(crate::SCHEMA_VERSION, 128);
    assert_eq!(
        s.project_wake_ingest(
            &[wake(
                "evaluation_recorded:root-1:9",
                ProjectWakeKind::EvaluationRecorded
            )],
            None,
            0,
            now,
        )
        .unwrap(),
        1
    );
    let all = s.project_wakes_all("p1").unwrap();
    assert_eq!(all.len(), 3, "{all:?}");
    assert_eq!(all[2].kind, ProjectWakeKind::EvaluationRecorded);
    assert_eq!(s.project_wakes_pending("p1").unwrap().len(), 2);
    drop(s);
    let conn = Connection::open(&path).unwrap();
    assert_eq!(rows(&conn)[..2], before[..], "0128 keeps the 127 rows");
    let objects: Vec<String> = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE tbl_name = 'project_wakes' \
             AND type IN ('index', 'trigger') AND sql IS NOT NULL ORDER BY name",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        objects,
        vec!["project_wakes_keep_max", "project_wakes_pending"]
    );
    let max: i64 = conn
        .query_row("SELECT MAX(id) FROM project_wakes", [], |r| r.get(0))
        .unwrap();
    assert!(
        conn.execute("DELETE FROM project_wakes WHERE id = ?1", [max])
            .is_err(),
        "the trigger keeps the maximum id"
    );
}
