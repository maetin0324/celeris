-- Migration 128 (schema_version=128): ADR 2026-12-10-evaluation-record-wake。wake の種類 `evaluation_recorded` を足す。
--
-- 案件の root に親の途中評価の最終の記録（`parent-evaluation/<判断の id>.json`）が書かれたとき、controller を起こす。
-- SQLite は CHECK を変えられないので、migration 0115 と同じく表を作り直す。行（未消費の wake・消費の記録）は
-- そのまま写す（消さない）。表と一緒に消える index（0112）と最大 id を守る trigger（0118）を作り直す。
CREATE TABLE project_wakes_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id TEXT NOT NULL,
    wake_key TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN (
        'root_done', 'root_failed', 'review_failed', 'children_settled', 'decision_answered',
        'external_released', 'stagnation', 'cron', 'human_changed', 'evidence_changed',
        'evaluation_recorded')),
    source_event_id INTEGER,
    source_ref TEXT,
    created_at TEXT NOT NULL,
    consumed_by TEXT,
    UNIQUE (project_id, wake_key)
);
INSERT INTO project_wakes_new (id, project_id, wake_key, kind, source_event_id, source_ref,
    created_at, consumed_by)
    SELECT id, project_id, wake_key, kind, source_event_id, source_ref, created_at, consumed_by
    FROM project_wakes;
DROP TABLE project_wakes;
ALTER TABLE project_wakes_new RENAME TO project_wakes;
CREATE INDEX IF NOT EXISTS project_wakes_pending
    ON project_wakes (project_id, id) WHERE consumed_by IS NULL;
CREATE TRIGGER project_wakes_keep_max BEFORE DELETE ON project_wakes
WHEN OLD.id = (SELECT MAX(id) FROM project_wakes)
BEGIN SELECT RAISE(ABORT, 'retention must preserve maximum id'); END;
