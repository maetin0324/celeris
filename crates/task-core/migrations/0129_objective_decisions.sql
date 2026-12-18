-- Migration 129 (schema_version=129): ADR 2026-12-16-objective-decision-loop D2・付記 A1・A2。
--
-- `objective_decisions` — 目的（`objective_key`）ごとの CoS の判断の記録。追記専用で、UPDATE・DELETE は trigger が拒む
-- （`project_retention` の GC の許可は見ない。GC の対象の表に入っていない）。controller の判断
-- （`project_controller_decisions`、0112）とは別の表で、0112 の行には触れない。各欄の検証（鍵の形・種類ごとの必須欄）は
-- `task_core::objective_decisions` が持つ。`adopt` と root の結び付きは `task_idempotency_keys`（0094）の行で、ここには列が無い。
--   reevaluate_when: JSON か NULL。refs・fingerprints: 文字列の JSON 配列。human_epoch: 読んだ値の写し（増やさない。
--   controller の状態の行が無い案件は NULL）。
CREATE TABLE IF NOT EXISTS objective_decisions (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    objective_key TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('integrate', 'adopt', 'hold', 'reject', 'close')),
    reason TEXT NOT NULL,
    reevaluate_when TEXT,
    refs TEXT NOT NULL,
    fingerprints TEXT NOT NULL,
    decided_by TEXT NOT NULL,
    thread_id TEXT,
    run_id TEXT,
    human_epoch INTEGER,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS objective_decisions_project
    ON objective_decisions (project_id, objective_key);

CREATE TRIGGER IF NOT EXISTS objective_decisions_no_update
BEFORE UPDATE ON objective_decisions
BEGIN
    SELECT RAISE(ABORT, 'objective_decisions is append-only');
END;
CREATE TRIGGER IF NOT EXISTS objective_decisions_no_delete
BEFORE DELETE ON objective_decisions
BEGIN
    SELECT RAISE(ABORT, 'objective_decisions is append-only');
END;

-- `Event::Retried { from }` の後継を `from` から引く部分 index（adopt 由来の集合。付記 A2）。式は
-- `objective_decisions.rs` の `LINEAGE_SQL` と同じにすること（でなければ SQLite が使わず events を走査する）。
CREATE INDEX IF NOT EXISTS idx_events_retried_from ON events(json_extract(json,'$.from'))
  WHERE json_extract(json,'$.type')='retried';
