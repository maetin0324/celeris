---
title: goal-loop repair-decider snapshot-shape（SnapshotDecision.outcome_id の撤去）
tasks: [01M96295SEVE35Z63P2KTP70HS]
status: done
updated: 2026-12-06
---
# goal-loop repair-decider snapshot-shape（WorkUnit snapshot-shape）

完了日: 2026-12-06

## 結論
- [ADR 2026-12-06-goal-loop-controller-holder の付記「決定器の契約の修復」](../../adr/2026-12-06-goal-loop-controller-holder.md) の R3 に従い、
  常に `None` だった `SnapshotDecision.outcome_id` を task-core の型・Rust の構築・TS の型と試験の helper・fixture から消した。
- `SnapshotDecision` は `deny_unknown_fields` のまま。欄を持つ旧い入力は読み込みで落ちる（互換の読み分けを置いていない）。
- DB の列・migration・task-ops の `failure_class` の導出は変えていない。`Outcome`・`SnapshotGrader`・grader の結果の `outcome_id`
  （別の型の欄）は残した。
- ts-decider の申し送り（R1 の撤去の残り）: `crates/celeris/tests/project_controller_e2e.rs` の s7 の期待値を、廃止した待ち（`wait`・1800 秒）
  から `root_failed:<root>` の問いに置き換えた（下の「置き換えた試験」）。

## 消した箇所
- 型: `crates/task-core/src/project_proposal.rs` の `SnapshotDecision.outcome_id` の欄と doc comment（3 行）。
- Rust の構築（8 か所・7 file）:
  - `crates/task-dispatch/src/dispatcher/project_decider_ts.rs`: `snapshot_decision`・`answer_decision` の 2 か所。
  - `crates/task-core/src/project_proposal_fixture.rs`: helper `decision` の欄と引数 `outcome`（呼び出し 2 か所はどちらも `None` を渡していた。
    判断の id は `reason.or(key)` で作り、fixture の id は変わらない）。
  - `crates/task-dispatch/src/dispatcher/tests/goal_loop_effects.rs`: helper `row` の 1 か所。
  - `crates/task-api/tests/parent_checkpoint_regression.rs`・`parent_checkpoint_pivot_chain.rs`・`parent_checkpoint_shadow.rs`: 各 1 か所。
  - `crates/celeris/tests/project_controller_e2e.rs`: `Harness::apply` の 1 か所。
  - ADR の付記は「構築 10 か所」と書いたが、実際に欄を書いていたのは上の 8 か所（`goal_loop_effects.rs` は helper 1 か所、fixture は
    helper 1 か所と引数）。`cargo check --workspace --tests` が通るので、残りの構築は無い。
- TS: `control-ts/src/domains/project_controller.ts` の `SnapshotDecision` の `outcome_id: string | null`、
  `control-ts/src/domains/project_controller.test.ts` の helper `decision` の `outcome_id: null`。
- fixture: `cargo run -q -p task-core --example dump-project-controller-fixtures > control-ts/fixtures/project_controller/invariants.jsonl`
  で作り直した。差分は decision 2 件（`no_outcomes_asked_waits`・`answered_attempts_exhausted_never_launches`）の `"outcome_id":null` だけ。
- 確かめた grep: `rg -n 'outcome_id: None' crates` は 0 件（exit 1）。`control-ts/src` に decision の `outcome_id` は無い（残る `outcome_id` は
  `SnapshotGrader` と grader の結果の欄）。`docs/api/script-host/`・`scripts/dev/goal-loop-eval/` の fixture に decision の `outcome_id` は無かった。

## 置き換えた試験（ts-decider の申し送り）
- 試験: `project_controller_core_s7_infra_failure_waits`（`crates/celeris/tests/project_controller_e2e.rs`）。
- 廃止した契約: 基盤の失敗（`WorkerError { retryable: false }`）で failed の root に `wait`（`next_wake_after_secs` 1800）。ADR の付記 R1 が
  廃止した（failed は終端で dispatcher は再試行しない）。ts-decider の TS ではこの試験が落ちる。
- 新しい期待値: 同じ snapshot（`failure_class` `infra`）で `escalate`（規則 `pc/root-ended`、`question_key` `root_failed:<root>`）を 1 回、
  続く 2 回の tick は `wait`（規則 `pc/root-ended/waiting`）、escalate 1 件・root 1 件・CoS 入力 0。
- 既存の試験で足りない理由: TS の `goal_loop_failed_root_asks_root_failed_once` は TS の単体で、本物の DB の遷移から作った snapshot・本物の
  bundle・Rust の検証を通る経路はこの試験だけが確かめる。
- 名前は据え置いた: raw を読む `scripts/dev/test-project-controller-e2e.sh`（110 行）がこの名前を引き、その script はこの unit の範囲の外。
  聞いた後は人の答えを待つので「waits」は今の挙動とも矛盾しない。doc comment に新しい契約と名前を据え置いた理由を書いた。script の検査
  （最後の行の `roots_total == 1`）は新しい挙動でも成り立つ。
- raw（`CELERIS_PC_E2E_OUT` に書かせた 4 行）: `launch_root pc/outcome-open` → `escalate pc/root-ended`（escalations 1）→
  `wait pc/root-ended/waiting` ×2。roots_total は全行 1、cos_inputs 0。

## 足した試験
- 無し。ADR の付記 R3 のとおり、Rust の側は既存の `script_fixtures_project_controller_match_committed_fixture` が、TS の側は unit の check の
  grep（型の `outcome_id: string | null` と fixture の decision の `outcome_id` が 0 件）が残りを検出する。

## 受け入れ条件ごとの証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- 条件 0（`SnapshotDecision` に `outcome_id` が無く、Rust の構築・TS の型・fixture に decision の `outcome_id` が無い）:
  - unit の check 1（struct の本文に `outcome_id` が無い）: `False`、exit 0。
  - unit の check 2（fixture の decision の `outcome_id` が 0 件、TS に `outcome_id: string | null` が無い）: `0`、exit 0。
  - `rg -n 'outcome_id: None' crates`: 0 件。
- 条件 1（fixture の一致試験と script_host_runner が通り、workspace の試験が compile できる）:
  - `cargo check --workspace --tests`: exit 0（警告は既存の vendor の `deno_core` と `goal_loop_impl_e2e.rs` の deprecated だけ）。
  - `cargo nextest run -p task-core --test script_fixtures`: exit 0、15 件 pass。
  - `cargo nextest run -p celeris-script --test script_host_runner`: exit 0、13 件 pass。
  - `CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p celeris --test project_controller_e2e`: exit 0、13 件 pass（SKIP 0）。
  - `corepack pnpm@12.6.0 -C control-ts typecheck` と `... test`: exit 0、vitest 6 file・167 件 pass。

## 検査（提出時の HEAD で実行）
- `bash scripts/dev/test-affected.sh`: exit 0。cargo の対象は task-core とその逆依存の計 14 crate（e2e を含む）で nextest 9023 件 pass・35 skipped、
  script bundle の SKIP 0 件。web の typecheck と unit（108 file・777 件）、control-ts の typecheck と test（6 file・167 件）、
  `test-ts-verify.sh`（20 passed, 0 failed）が通った。`ts-verify.sh --grade` は rust の変更に分類して cargo の経路に委ねた。
  repo-health verdict=pass（new 0・worsened 0）。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
- 範囲（unit の scope の check）: 変更 path は上の 11 file とこの記録だけで、範囲外 0。

## commit（件名）
- 「goal-loop repair-decider snapshot-shape: SnapshotDecision.outcome_id を型・構築・TS の型・fixture から撤去し、s7_infra の期待値を root_failed の問いに置き換える」
- この記録の commit。

## 後続の unit への申し送り
- effects-e2e: `goal_loop_effects.rs` の helper `row` から `outcome_id` を消した（他の欄は変えていない）。新しい試験で `SnapshotDecision` を
  作るときは `outcome_id` を書かない。
- 提案（範囲外）: s7 の試験の名前を挙動に合わせて変えるなら、`scripts/dev/test-project-controller-e2e.sh` の 110 行の名前と一緒に変える。
