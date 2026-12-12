---
task: 01M9KX27182NFCEEGD255Q2S7H
unit: fix
status: done
completed: 2026-12-12
---
# WU fix: replan が統合 WU の daemon の依存を書き込みの transaction の中で持ち越す

基準は `$CELERIS_WU_BASE`。ADR は agent-docs/adr/0079-recursive-task-decomposition.md の「付記（2026-12-12）」（付記 11. の「残る隙間」は直したと書き換えた）。

## 変えた file

- `crates/task-ops/src/tree_plan.rs`: 持ち越しの判定の 1 関数 `carried_integration_deps`（新しい版の依存・前の行の依存・前の版の key・superseded にした repair の key）と、
  口の型 `IntegrationCarry`（`PlanHolds` と同じ形）を足した。
- `crates/task-ops/src/execution.rs`: `plan_replan` の持ち越しの loop が関数を呼ぶ。`ReplanWrite.carry` を足した。`replan` は `write_tx` の中で `execution_plan_replan_tx` を呼ぶ。
- `crates/task-ops/src/replay.rs`: `apply_replan_step` の同じ loop が同じ関数を呼ぶ（`plan_keys` と `prev_keys` は同じ集合なので集合は変えない）。
- `crates/task-core/src/store/execution/repair.rs`・`judged.rs`・`store/mod.rs`: `execution_plan_replan_tx` に `Carry`（読み直した行と `onto` の結果を受ける口）を足した。store は計画の key を知らない。
  store の production 行を増やさない（repo-health の size.responsibility-growth）ため、tx を持たない wrapper `execution_plan_replan` を消し、呼び出し（task-ops の `replan`、store と dispatcher の試験）は `write_tx` + `_tx` にした。
- `crates/task-api/src/execution.rs`: `put_plan_audited` が同じ口を渡す。
- 試験の呼び出しの形だけ変更: `crates/task-core/src/store/tests.rs`・`crates/task-dispatch/src/dispatcher/tests/stage_reopen.rs`（本文・期待値は変えない）。
- ADR-0079 の付記（2026-12-12）。

変えていない: `race_tests.rs`・`replan_stale_tests.rs`・migration・`events.rs`・`rebase_replan_transition` の本文。unit の状態の CAS・WU の状態・DB の列・event の種類は足していない。

## 試験

- 直す前（repro の commit）: `needed_before_hold_race_replan_integration_repair` は exit 100。統合 WU の `depends_on` が `["x"]` に戻り、`stale_stage_integrations` が段 s1 を開き直し、replay の差は `depends_on`・`spec_json`（repro.md）。
- 直した後: `cargo nextest run -p task-ops --lib needed_before_hold_race` → 5 passed（上の試験・`_replan_stale`・`_adoption_hold` を含む）。
- `cargo nextest run -p task-ops -p task-core -p task-api --lib -E 'test(/replay/) | test(/replan/) | test(/needed_before_hold/) | test(/integration/)'` → 97 passed。

## 検査（提出時の HEAD、最後の変更の後で実行）

- `bash scripts/dev/test-affected.sh` → exit 0（nextest 9118 passed・35 skipped・599 秒、web の vitest 777 passed、test-ts-verify 20 passed、repo-health は verdict=pass・new=0・worsened=0）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- 1 回目の run の後に celeris が走らせた check（`bash scripts/dev/test-affected.sh`）は exit 100 だった。落ちたのは
  `crates/campaign/tests/dagbench_process.rs` の `recovery_notice_continuation_celeris_after_wait` だけで、段
  `control_2_run_to_completion` が insurance 240 秒で止まった（0 passed・1 failed、360 秒）。この WU の変更（replan の持ち越し）は
  この試験の経路に入らない、負荷時の既知の停止である。2 回目の run で同じ command をコードを変えずに再実行し、exit 0（上の行。
  dagbench_process はこのとき通った）。
- 途中で repo-health の size.responsibility-growth（`plan_replan` 518 行、store 本体の行の増加）が worsened で落ちた。`plan_keys` を所有の集合にして `plan_replan` を base と同じ 516 行に戻し、wrapper を消して store を増やさない形にして通した。

## 未解決・既知の差

- replay は repair の行そのものの presence を作らない（R7-12。既知の差として残す）。
- 本番の変更は無い。
