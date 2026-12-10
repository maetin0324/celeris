-- Migration 128 (schema_version=128): ADR 2026-12-09-wu-continuation-checkpoint D5。
--
-- `work_units.last_checkpoint_run_id` を消す。列は migration 0026 で作られたが writer を持たず（INSERT・UPDATE は
-- 行の値をそのまま書き、その値はどの経路でも None）、全行が NULL だった。「unit の現在の窓の run のうち checkpoint を
-- 持つ最も新しい run」は `runs.checkpoint_json`（正本）から store が導く（`store/execution/checkpoint_window.rs`）。
-- 列は索引・trigger・view に使われていない。消す前に本番で `SELECT count(*) FROM work_units WHERE
-- last_checkpoint_run_id IS NOT NULL;` が 0 であることを人が確かめる（進捗の「本番への移行」）。
ALTER TABLE work_units DROP COLUMN last_checkpoint_run_id;
