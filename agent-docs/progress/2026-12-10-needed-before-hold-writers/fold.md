---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: fold
status: done
completed: 2026-12-11
---
# WU fold: クラスタ job の終了の止めを通常の遷移の後の止めにし、release_rows の waited_units を消す

基準は `$CELERIS_WU_BASE`。ADR-0079 付記（2026-12-10）6. (a)・(b) の実装。

## 直し方

- `crates/task-dispatch/src/dispatcher/cluster_job_wait.rs`: `cluster_wait_unit_row`（外で読んだ unit から行を組み、`job_end_target` に行き先を聞く）を
  `write_cluster_wait_unit` に替えた。1 つの `write_tx` の中で `work_units_judge_node_tx` を呼び、行は transaction の中で読んだ unit
  （`blocked(cluster_jobs)` のものだけ）から組む。判定は `hold::judge_hold`。job の終了（satisfied・v2 の timed_out）は
  `blocked → needs_continuation` の後に、決定の待ちがあれば `needs_continuation → blocked(decision)` が同じ transaction で続く。
  v1 の上限は `blocked(question)` を書き、`judge_hold` は `blocked` の行を止めないので理由を保つ（回答の再開が止める）。
  止めの遷移の `from` が `blocked` の行は新しく書かない。
- `crates/task-ops/src/decision.rs`: `holds_unit`・`job_end_target`・`waited_units`、`release_rows` の `waited` 引数と
  `from` が `blocked` のときの `needs_continuation` の分岐、`Release::Answer.waited` を消した。doc を `from` の規則だけの説明に直した。
- `hold.rs` と store は変えていない。`hold.rs` の doc の参照だけ直した。
- ADR 2026-11-21-cluster-job-wait-worker-decisions D2 に置き換えの注記を足した。

## 試験

- repro-fold の 2 つ（`needed_before_hold_cluster_job_end`・`needed_before_hold_cluster_job_v1_limit`）が通る。
- 旧い形を前提にした assert を直した: `cluster_wait_decisions_job_end_first_holds_the_leaf_until_the_answer` の理由の列を
  `["dispatch", "cluster_jobs", "cluster_jobs_finished", "decision"]` に。`needed_before_hold_cluster_job_end` の doc から旧い形の説明を消した。
- 新規 `needed_before_hold_legacy_job_hold_sql`: 旧い形 1 件の store で 1 行、新しい形だけの store で 0 行（`blocked(cluster_jobs)` の待ちも 0 行）。
  守る不変条件は、昇格の前の確認の SQL が旧い形だけを数えること。既存の試験は SQL を持たないので書き損じを検出できない。
- `cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_/)'` → 47 passed。
  `-E 'test(/cluster_job|cluster_wait|timed_out_wait|a_leaf_unit_waits/)'` → 30 passed。

## 本番への移行

運用者が昇格の前に、本番の DB（`~/.local/celeris` の task DB）に読み取り専用で流す（worker は流さない）。

```sql
SELECT w.task_id, w.key
FROM work_units w
WHERE w.status = 'blocked' AND w.blocked_reason = 'decision'
  AND (SELECT json_extract(e.json, '$.from') FROM events e
       WHERE e.task_id = w.task_id
         AND json_extract(e.json, '$.type') = 'work_unit_transitioned'
         AND json_extract(e.json, '$.work_unit_id') = w.id
         AND json_extract(e.json, '$.to') = 'blocked'
       ORDER BY e.id DESC LIMIT 1) = 'blocked'
  AND (SELECT r.status FROM runs r WHERE r.work_unit_id = w.id
       ORDER BY r.started_at DESC, r.seq DESC LIMIT 1) = 'waiting';
```

- 期待する結果: 0 行。
- 行があったとき: 昇格しない。その unit は、答えで解放すると `needs_continuation` でなく `ready` か `pending` に戻り、job の wait の
  続き（前置き）を失う。先に、行の unit の決定に答えて解放し（旧い release が `needs_continuation` に戻す）、再度 SQL が 0 行になってから昇格する。
  答えられない決定が残るなら人に回す。
- config・daemon・本番の DB の書き換えは無い。

## 提出時の検査

提出時の HEAD（最後の同期の前の WU の HEAD）で実行:
- `bash scripts/dev/test-affected.sh` → exit 0。`7306 tests run: 7306 passed (31 slow), 33 skipped`。repo-health は `verdict=pass`（new 0・worsened 0）。
- `cargo clippy --workspace -- -D warnings` → 警告なしで終了。
- `cargo fmt --all -- --check` → exit 0。
- 範囲 check: 変更 path は上の 6 file（ADR 1・進捗 1・task-dispatch 2・task-ops 2）だけ。`hold.rs` は doc の参照 2 行のみ、store は無変更。

## closeout への引き継ぎ（範囲外のため fold では直さない doc）

- `crates/task-ops/src/decision/hold.rs` の module doc と `held_by_decisions` の doc が、消えた `decision::holds_unit` を指す。`cluster_job_wait` の `write_cluster_wait_unit`・`judge_hold` に直す（remove-rehold か closeout）。
- `agent-docs/adr/2026-11-21-cluster-job-wait-worker-decisions.md` の D2 に「ADR-0079 付記（2026-12-10）6. (a) で置き換え済み」の注を足す（closeout）。
