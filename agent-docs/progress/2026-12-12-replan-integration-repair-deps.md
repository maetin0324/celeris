---
title: replan と統合の repair が統合 WU の依存を書き換える競合を、直す前に落ちる試験を置いてから直す
tasks: [01M9KX27182NFCEEGD255Q2S7H]
status: done
updated: 2026-12-12
---
# replan と統合の repair が統合 WU の依存を書き換える競合を、直す前に落ちる試験を置いてから直す

完了日: 2026-12-12

依頼は task 01M9E8CT4T25MBRKH0XPH7MZWT の進捗 [2026-12-10-needed-before-hold-writers](2026-12-10-needed-before-hold-writers.md) の
「提案」 2（ADR-0079 付記（2026-12-10）11. の「残る隙間」）。隙間は実在した。replan の読みと書きの間に daemon が段の統合の repair を
足すと、replan の後の統合 WU の `depends_on`・`spec.depends_on` から repair の key が消え、repair と統合が done になった後に
`task_core::stale_stage_integrations` が段を開き直し、replay が統合 WU の依存で DB と食い違った。直した後は依存が残り、段を開き直さず、
replay の差は repair の行の presence（既知の差）だけになる。

WU ごとの記録: [repro](2026-12-12-replan-integration-repair-deps/repro.md)・[fix](2026-12-12-replan-integration-repair-deps/fix.md)。
設計は [ADR-0079](../adr/0079-recursive-task-decomposition.md) の「付記（2026-12-12）: replan が統合 WU の daemon の依存を書き込みの
transaction の中で持ち越す」（付記（2026-12-10）11. の「残る隙間」の項は「直した」に書き換えた）。基準は `git merge-base HEAD main`。

## 変更（commit の件名）

- `replan-repair-deps repro: 統合の repair の組み立てを task-ops に移し、replan の読みの後に repair を足すと統合 WU の依存が消える再現の試験を置く`
  — dispatcher の `add_integration_repair` の組み立て closure を `task_ops::execution::integration_repair::integration_repair_build` に移し
  （振る舞いは不変）、試験 `needed_before_hold_race_replan_integration_repair`（task-ops）と `settle_phase_waits_for_stage_integration_repair`
  （task-dispatch）を置いた。
- `replan-repair-deps fix: replan が統合 WU の daemon の依存を書き込みの transaction の中で読み直した行から持ち越す`
  — 持ち越しの判定を task-ops の 1 関数 `tree_plan::carried_integration_deps` に置き、口 `tree_plan::IntegrationCarry` を
  `ReplanWrite.carry` から store の `execution_plan_replan_tx` の引数 `Carry` に渡す。store は id で読み直した行と `ReplanUpdate::onto` の
  結果を口に通すだけで、計画の key を知らない。replay の `apply_replan_step` も同じ関数を呼ぶ。ADR-0079 の付記（2026-12-12）。
- `replan-repair-deps fix: 記録に celeris の check の dagbench_process の負荷時の停止と再実行の exit 0 を足す` — fix.md の記録だけ。
- `replan-repair-deps closeout: 進捗のまとめと architecture-map の決定の待ちの行に付記 2026-12-12 を足す` — この file と
  `docs/architecture-map.md` の「決定の要求・plan/phase gate・決定の needed_before の待ち」の行（ADR 欄に付記 2026-12-12、
  `tree_plan.rs` の口に `carried_integration_deps`・`IntegrationCarry`、試験欄に `replan_repair_tests.rs`、不変条件に 1 文）。

## 直す前の失敗（repro の commit の HEAD で実行。repro.md）

- command: `cargo nextest run -p task-ops --lib needed_before_hold_race_replan_integration_repair`
- exit 100（`1 test run: 0 passed, 1 failed`）。panicked at `crates/task-ops/src/execution/replan_repair_tests.rs:339:5`
  （assert (a)「the integration unit keeps the repair dependency added between plan_replan's read and its write」）。
- replan の後の統合 WU `integrate-s1` は `depends_on=["x"]`・`spec.depends_on=["x"]`（hook の中では `repair-s1-1` があった）。
- repair と統合を done にした後の `stale_stage_integrations` は `[("<統合 WU の id>", ["repair-s1-1"])]`（段 s1 を開き直す判定）。
- replay（`check_and_apply_execution`）の差: `("integrate-s1", "depends_on", "x,repair-s1-1", "x")`、`integrate-s1` の `spec_json`
  （`spec.depends_on` が `["x","repair-s1-1"]` 対 `["x"]`）、`("repair-s1-1", "presence", "<missing>", "present")`（既知の差）。
- 対照: repair を replan の読みの前に足す一時の変更（commit していない）では同じ試験が `1 passed`。失敗の原因は読みと書きの間の repair だけ。

## 直した後の通過

- fix の WU（fix.md）: `cargo nextest run -p task-ops --lib needed_before_hold_race` → 5 passed（上の試験・`needed_before_hold_race_replan_stale`・
  `needed_before_hold_race_adoption_hold` を含む）。直した後は統合 WU の依存が `x,repair-s1-1` のまま残り、`stale_stage_integrations` が空、
  replay の差が repair の presence だけになる（試験の assert (a)・(b)・(c)）。
- 段の統合の開始（repro の WU が足した試験）: `settle_phase_waits_for_stage_integration_repair`（task-dispatch）。統合 WU が repair に
  依存する形でも依存を失った形でも、repair が `ready` の間は `Advance`、done にすると `Integrate`。統合は repair の done より前に始まらない。
- この WU が提出時の HEAD で再実行: `cargo nextest run -p task-ops --lib -E 'test(/needed_before_hold_race_replan_integration_repair$/)'`
  → exit 0（`1 test run: 1 passed, 676 skipped`）。

## 変えた file（`git diff --name-only $(git merge-base HEAD main)`）

- `agent-docs/adr/0079-recursive-task-decomposition.md`
- `agent-docs/progress/2026-12-12-replan-integration-repair-deps.md`（この file）
- `agent-docs/progress/2026-12-12-replan-integration-repair-deps/fix.md`
- `agent-docs/progress/2026-12-12-replan-integration-repair-deps/repro.md`
- `crates/task-api/src/execution.rs`
- `crates/task-core/src/store/execution/judged.rs`
- `crates/task-core/src/store/execution/repair.rs`
- `crates/task-core/src/store/mod.rs`
- `crates/task-core/src/store/tests.rs`
- `crates/task-dispatch/src/dispatcher/phase_integration.rs`
- `crates/task-dispatch/src/dispatcher/tests/stage_reopen.rs`
- `crates/task-dispatch/src/execution_scheduler/tests.rs`
- `crates/task-ops/src/execution.rs`
- `crates/task-ops/src/execution/integration_repair.rs`
- `crates/task-ops/src/execution/replan_repair_tests.rs`
- `crates/task-ops/src/replay.rs`
- `crates/task-ops/src/tree_plan.rs`
- `docs/architecture-map.md`

## 守った制約（提出時の HEAD で確認）

- unit の状態の CAS を足していない（人の決定 2026-12-11 01:51Z）。依存は読み直した行の和集合で決まり、CAS の失敗と再試行を使わない
  （ADR-0079 付記（2026-12-12）4.）。
- `git diff --stat $(git merge-base HEAD main) -- crates/task-ops/src/execution/race_tests.rs crates/task-ops/src/execution/replan_stale_tests.rs crates/task-core/migrations/ crates/task-core/src/model/events.rs`
  → 出力なし（exit 0）。race_tests.rs・replan_stale_tests.rs の試験の本文と期待値、migration、event の種類は変わっていない。
- `rebase_replan_transition`（`crates/task-ops/src/tree_plan.rs`）の本文: base と HEAD の関数本文の diff → 差分なし（exit 0）。
- `crates/task-ops/src/replay.rs` の差分は `apply_replan_step` の 1 hunk だけで、統合 WU の依存を組む loop（新しい版の依存に、前の行の依存のうち
  前の版の key と superseded の repair の key に無いものを足す）を `crate::tree_plan::carried_integration_deps(&new_spec.depends_on,
  &row.depends_on, &prev_keys, &superseded_repair_keys)` の呼び出しに置き換えただけ（`git diff $(git merge-base HEAD main) -- crates/task-ops/src/replay.rs`）。
- 新しい task・WU の状態、`blocked_reason`、DB の列・migration、event の種類は無い（`git diff $(git merge-base HEAD main) -- crates/` の追加行に
  `BlockedReason::`・`enum `・`ALTER TABLE`・`CREATE TABLE`・`EventKind::` の新しい定義が無い。migration と `events.rs` の差分は空）。
- 本番の DB・config・release・daemon を変えていない。goal-loop の task（01M9297Q5X48W0KRTP7Q02MFMS とその子孫）と、その branch・決定・WU に
  触れていない（この task の 4 つの WU は自分の worktree と branch の中だけで作業した）。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

- `cargo nextest run -p task-ops --lib -E 'test(/needed_before_hold_race_replan_integration_repair$/)'` → exit 0（`1 test run: 1 passed, 676 skipped`）。
- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh`（基準は main）→ exit 0（closeout の 2 回目の run、840 秒。nextest: `Summary [ 599.693s] 9118 tests run: 9118 passed (8 slow), 35 skipped`。web: `Tests  777 passed (777)`。test-ts-verify: `20 passed, 0 failed`。repo-health: `verdict=pass`、new=0・worsened=0）。1 回目の run の実行も exit 0（1108 秒）だったが、その後の celeris の check は dagbench_process の停止で exit 100（未解決を参照）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `diff <(git show $(git merge-base HEAD main):crates/task-ops/src/tree_plan.rs | sed -n '/^fn rebase_replan_transition/,/^}/p') <(sed -n '/^fn rebase_replan_transition/,/^}/p' crates/task-ops/src/tree_plan.rs)` → exit 0（49 行の本文が同じ）。
- `bash scripts/dev/check-doc-links.sh` → exit 0、`bash scripts/dev/check-adr-numbers.sh` → exit 0、`sh scripts/dev/progress-index.sh --check` → exit 0。
- 上の検査は closeout の commit（この file と architecture-map の行、未解決への check の停止の記入）の後に実行した。その後の変更はこの節の結果の記入だけ（コードは変えていない）。

## 未解決

- replay は daemon の repair の行そのもの（presence）を作らない（ADR-0079 R7-12）。試験はこの差だけを許す。この task では直していない。
- repro で見つかったもの: 依存を失った統合 WU が、依存の昇格（`pending` → `ready`）で repair の done より先に `ready` になるかは確かめていない
  （未確認）。直した後は依存が残るので昇格は repair の done を待つ。`settle_phase` は段の非統合の行で統合の開始を決めるので、直す前でも統合は
  repair の done まで始まらない（`settle_phase_waits_for_stage_integration_repair`）。
- repro で見つかったもの: `cargo clippy -p task-ops -p task-dispatch --tests -- -D warnings` は exit 101（3 件。この task が触れていない
  `dispatcher/tests/goal_loop_impl_e2e.rs:1117`・`dispatcher/work_units.rs:21`・`dispatcher/tests/human_gates.rs:759`）。workspace の
  `cargo clippy --workspace -- -D warnings`（試験の target を含まない）は exit 0。
- fix で見つかったもの: `crates/campaign/tests/dagbench_process.rs` の `recovery_notice_continuation_celeris_after_wait` は負荷の下で段
  `control_2_run_to_completion` が 240 秒止まり、test-affected.sh を exit 100 にした（コードを変えずに再実行して exit 0）。この task の変更の
  経路には入らない。closeout の 1 回目の run の後に celeris が走らせた check（test-affected.sh・clippy・fmt）も同じ試験の同じ段の停止
  （`stalled (child did not exit; insurance 240s)`、360 秒）で exit 100 になった。2 回目の run はコードを変えずに check を再実行した（下の証拠）。
- 本番への移行: 無し（config・DB の書き換えは無い。release に入った後の daemon で効く）。

## 提案

1. replay が daemon の repair の行（`RepairScheduled`）を組み立てる形にすれば、試験の許す差（presence）を無くせる。組み立ては
   `integration_repair_build` に移したので、replay から同じ関数を呼べるかを別 task で調べる。
2. `cargo clippy --workspace --tests -- -D warnings` が落ちる 3 件を直し、試験の target も clippy の対象にするかを別 task で決める。
3. `recovery_notice_continuation_celeris_after_wait` の負荷時の停止を、時計の差し替えか出来事待ちで決定的にする（testing guide）。
