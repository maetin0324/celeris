---
title: strategy-root / root-link — 戦略つきで起票した controller の root を strategy root として checkpoints に載せる
tasks: [01M9BP6YRRS6FHTWB8N9HSKEFA]
status: done
updated: 2026-12-09
---
# strategy-root / root-link（WU）

完了日: 2026-12-08

基準は `$CELERIS_WU_BASE`。[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-08（unit strategy-root）の (4) を実装した。TS（`control-ts/`）の `launch_root`（(3)、unit ts-launch）には触れていない。
LLM の run・実 LLM の pilot は起こしていない。本番に触れていない。

## 実装前 brief
1. 根本原因: controller が起票した Outcome の root は `cos_operations` を通らないので、strategy root の判定
   （`task_core::strategy_reads::strategy_task_creates` の行）に入らず、`project_snapshot::checkpoints` が checkpoint を出さない。
   そのため TS の規則 9a は controller の root の不到達で `pc/grader-not-reached/replan`（CoS に戦略の次の版を頼む）でなく
   `escalate` に進み、親の途中評価（`parent_evaluation::request`）も run を起こさない。
2. 責務 owner: 起票の記録は `crates/task-ops/src/project_snapshot.rs` の `LaunchRootMeta`（冪等キーの行の `result_json`）、
   strategy root の判定は同じ file の `checkpoints` と `crates/task-dispatch/src/review/parent_evaluation.rs` の `request`。
3. 既存の再利用先: 冪等キーの行（`task_idempotency_keys.result_json`、`idempotency_keys_with_prefix`）、`StrategyRef`（`task_core::strategy_ref`）、
   unit snapshot が足した `snapshot.strategy`（`SnapshotStrategy`）、`checkpoints` の本体（trigger・R1 の stall・写していない評価）はそのまま。
4. 選択肢: (a) 付記 (4) どおり `LaunchRootMeta.strategy` に起票時の版を残し、判定を `root_strategy_ref` 1 つにまとめる。
   (b) controller の起票でも `cos_operations` に `task.create` の行を書く（監査の表に CoS でない行が入り、意味が変わる）。
   (c) checkpoints が `snapshot.strategy`（今の版）を controller の root 全部に当てる（起票時の版でなくなり、戦略なしで起票した root も
   strategy root になる）。(a) を採った。
5. 新しい状態・分岐・fallback・port: 無し。新しい表・列・event も無い。`LaunchRootMeta.strategy` は既存の `result_json` の欄で、
   `#[serde(default)]` は欄の無い古い行を「戦略なし」と読むためのもの（新旧の切替 flag ではない）。
6. 撤去対象: `checkpoints` と `parent_evaluation::request` の `strategy_task_creates(store, Some(root))` の直接の呼び出し
   （`root_strategy_ref` に置き換えた。写しを残さない）。
7. 不変条件: 戦略つきで起票した root の checkpoint の `strategy_ref` は起票時の版、戦略なしの root と欄の無い古い行では checkpoint が出ない、
   CoS の root は今までどおり。試験は下。

## 変更（commit は件名で挙げる）
- `strategy-root root-link: 戦略つきで起票した controller の root を strategy root として checkpoints に載せる`
  - `crates/task-ops/src/project_snapshot.rs`
    - `LaunchRootMeta.strategy: Option<StrategyRef>`（`#[serde(default, skip_serializing_if = "Option::is_none")]`）。値は起票を決めた
      snapshot の `strategy` の `task_id`・`name`・`sha256` と `candidate = Some(selected.id)`。戦略なしの root の行の JSON は base と同じ形。
    - `LaunchRootMeta::for_root(root, outcomes, strategy)` と `launch_root_claim(project, root, outcomes, strategy)` が snapshot の
      `strategy` を受ける（TS の `refs` から逆算しない。`refs` との一致は unit snapshot の `validate_launch` が確かめる）。
    - `pub fn root_strategy_ref(store, root: &Task) -> Result<Option<StrategyRef>, StoreError>`: (a) `strategy_task_creates(store, Some(root.id))`
      の最初の行、(b) 無ければ案件の冪等キー `pc:<project>:` の行のうち `task_id` が root のものの `LaunchRootMeta.strategy`。
      読めない行・欄の無い行は `None`。
    - `checkpoints` が `root_strategy_ref` で strategy root を決める（本体は変えない。controller の root にも trigger・R1 の stall・
      写していない評価がそのまま掛かる）。
  - `crates/task-dispatch/src/dispatcher/project_decider_ts.rs`: `to_decision` の `LaunchRoot` が `snapshot.strategy` を
    `LaunchRootMeta::for_root` に渡す（`attach_strategy` が入れ、`parse_and_validate` が refs と照らした同じ snapshot）。
  - `crates/task-dispatch/src/review/parent_evaluation.rs`: `request`（D3.1 の入力）が `root_strategy_ref` を使う。
  - `crates/celeris/tests/project_controller_e2e.rs`: 試験の起票の helper `launch` が snapshot の `strategy` を `launch_root_claim` に渡す
    （本番の経路と同じ値。この試験の案件は承認済みの戦略を持たないので記録は変わらない）。
- 変えていないもの（付記 (4)）: `goal_grader::for_task` の判定、`strategy_gate` の X(v)（`strategy_task_creates(store, None)`）、
  overview の O9、TS の規則、`launch_root_spec`（`NewTaskSpec` に `refs` も戦略も写さない）。

### controller の root に掛かる既存の規則（付記 (4) のとおり。新しい分岐は足していない）
- 規則 9a: done・合格・取り込み済みで grader が `not_reached`・`rejected` の、戦略つきで起票した root は checkpoint を持つので
  `pc/grader-not-reached/replan` になる（戦略なしの root は今までどおり `escalate`）。
- 親の途中評価: `children:<k>`・`child_failed:<id>`・`refute:<id>:v<n>:<evidence>`・`budget` は `checkpoints` の本体のまま。直下の子の無い
  root では `children`・`child_failed` は発火しない。`parent_evaluation::request` は戦略つきの controller の root で入力を作る。
- R1（`pc/r1-stall`）: `checkpoints` の本体のまま。直下の子の無い root では発火しない。

## 試験（接頭辞 `goal_loop_strategy_root_`。守る不変条件と既存の試験で検出できない理由は各 file の頭・doc comment に書いた）
- `crates/task-ops/src/project_snapshot/root_link_tests.rs`（新、4 本）
  - `_controller_root_with_meta_is_a_strategy_root`: 戦略 v1（selected `raise-write-size`）つきで起票した root の `root_strategy_ref` は
    `StrategyRef`（candidate 込み）、checkpoint は 1 件で `strategy_ref` は v1。後の root を v2 で起票しても、先の root は v1 のまま。
  - `_controller_root_without_strategy_has_no_checkpoint`: 戦略なしで起票した root は `None`、checkpoint 0 件、行の JSON に `strategy` が無い。
  - `_old_meta_row_without_field_reads_as_no_strategy`: base の形の行（`root_key`・`outcome_ids`・`continues_root_ids`・`outcome_specs`）は
    読めて `strategy` は `None`、checkpoint 0 件。読めない JSON の行も戦略なし。
  - `_cos_root_still_reads_cos_operations`: `cos_operations` の root は今までどおり（`artifact:S/strategy/s1/v1.json`）。
- `crates/task-ops/src/project_snapshot.rs` の `launch_root_spec_tests::goal_loop_strategy_root_launch_meta_records_the_strategy`:
  `for_root` の `strategy` の値、戦略なしで `None`、`NewTaskSpec` に参照が入らない、`request_hash` が `refs` を含む、行の JSON の往復。
- `crates/task-dispatch/src/review/parent_evaluation/tests.rs` の `goal_loop_strategy_root_parent_evaluation_reads_the_controller_root_meta`:
  戦略つきの controller の root で `request` が入力を作り `strategy` が起票の記録の値、戦略なしの root では `None`。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo nextest run -p task-ops -p task-dispatch -E 'test(goal_loop_strategy_root_) | test(parent_evaluation_input_) | test(project_controller_checkpoint_) | test(parent_checkpoint_) | test(launch_root_spec)'`
  → 25 passed（このうち本 unit の `goal_loop_strategy_root_` は 6 本）
- `bash scripts/dev/test-affected.sh` → exit 0（対象 celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・task-dispatch・
  task-ops・task-worker と web。nextest 7276 passed・34 skipped、web の vitest 108 files・777 tests passed。
  `crates/task-api/tests/parent_checkpoint_regression.rs`・`goal_loop_impl_e2e` も含む）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → 7 path（この file、`crates/celeris/tests/project_controller_e2e.rs`、
  `crates/task-dispatch/src/dispatcher/project_decider_ts.rs`、`crates/task-dispatch/src/review/parent_evaluation.rs` と `parent_evaluation/tests.rs`、
  `crates/task-ops/src/project_snapshot.rs` と `project_snapshot/root_link_tests.rs`）。すべて unit の範囲（replan で `parent_evaluation*` と
  `project_controller_e2e.rs` が入った）の中。
- 上の 5 つは 2 回目の run（2026-12-09）の HEAD で取り直した（結果は同じ）。

## 未解決
- `docs/architecture-map.md` の行に `root_strategy_ref` を足すのは、unit snapshot の未解決と同じく closeout に回す（並行の unit との衝突を避ける）。
- `root_strategy_ref` は root ごとに案件の冪等キーの行を前方一致で読む（root 数 × 行数）。今の案件の root は数件なので索引は足していない。
- 付記 (5) の結論（承認済みの v2 を持つ次の root を起こす規則が無い）はこの unit では変わらない。pivot の経路は unit pivot-e2e が確かめる。

## 提案
- 無し。
