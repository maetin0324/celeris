---
title: strategy-root / snapshot — snapshot に承認済みの戦略の版を導出し、RootSpec.refs を validate_launch で照らす
tasks: [01M9BP6YRRS6FHTWB8N9HSKEFA]
status: done
updated: 2026-12-08
---
# strategy-root / snapshot（WU）

完了日: 2026-12-08

基準は `$CELERIS_WU_BASE`。[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-08（unit strategy-root）の (1)(2) を実装した。TS（`control-ts/`）・`LaunchRootMeta`・checkpoints の判定（(3)(4)、unit ts-launch・
root-link）には触れていない。LLM の run・実 LLM の pilot は起こしていない。本番に触れていない。

## 実装前 brief
1. 根本原因: controller の Outcome の root の objective に承認済みの戦略が入らないのは、TS の入力の snapshot に戦略の版が無く、
   承認済みの版の導出が `project_overview.rs` の `strategy_series`（O2）にしか無いため。`RootSpec` にも参照の欄が無い。
2. 責務 owner: 導出は `task-ops` の案件の読み（`strategy_series`）、snapshot の型と起票の検証は `task-core/src/project_proposal.rs`
   （`ProjectSnapshot`・`RootSpec`・`validate_launch`）。
3. 既存の再利用先: `strategy::approval_subject`・`human_approval`・`validate_document`（stale・content hash）、
   `project_snapshot::artifact_bytes`、overview の `strategy_series` そのもの（移すだけで中身は変えない）、`attach_graders` の形。
4. 選択肢: (a) 付記どおり top level の `src/strategy_series.rs` に置き `build` が呼ぶ。(b) `project_snapshot` の子 module に置き、
   `attach_strategy` を決定器が呼ぶ。(b) を採った。理由は下の「付記との違い」。
5. 新しい状態・分岐・fallback・port: 無し。`snapshot.strategy` は保存しない導出の欄。`RootSpec.refs` の `#[serde(default)]` は
   判断の行に保存済みの古い proposal を読むためで、新旧の切替 flag ではない（付記 (2)）。
6. 撤去対象: `project_overview.rs` の `Series`・`strategy_series`・`TASKS_MAX` と task の一覧・決定の絞り込み・`Events::artifact` の検索の本体
   （移した関数を呼ぶ。写しを残さない）。
7. 不変条件: 承認済みの版が無い案件の snapshot は base と同じ JSON（欄が無い）、overview の O2〜O6 の出力は変わらない、
   `validate_launch` は refs を snapshot の版の参照だけに限る。試験は下。

## 変更（commit は件名で挙げる）
- `strategy-root snapshot: 承認済みの戦略の版を snapshot に導出し、RootSpec.refs を validate_launch で照らす`
  - `crates/task-core/src/project_proposal.rs`: `ProjectSnapshot.strategy: Option<SnapshotStrategy>`（`skip_serializing_if = "Option::is_none"`）、
    型 `SnapshotStrategy`（`strategy_ref`・`task_id`・`name`・`sha256`・`strategy_id`・`version`・`selected`）と `SnapshotSelectedCandidate`
    （`id`・`title`・`stop_when`・`reevaluate_when` の 4 欄だけ）。`RootSpec.refs: Vec<String>`（`#[serde(default)]`）。
    `validate_launch` が `validate_root_refs` を呼ぶ: `root_refs_invalid`（16 件を超える、または `snapshot.strategy.strategy_ref` 以外の値）、
    `root_strategy_mismatch`（版があるのに refs が含まない、版が無いのに refs が空でない）。どちらも `safety: false`。
  - `crates/task-ops/src/project_snapshot/strategy_series.rs`（新）: overview から `Series`・`strategy_series` を移し、task の一覧
    （`project_tasks`）・決定の絞り込み（`project_decisions`）・最後の `ArtifactProduced` の検索（`last_artifact`）を共通にした。
    `approved_selected` が付記 (1) の規則 2〜5 で 1 件を選び、`attach_strategy` が `snapshot.strategy` に入れる。
  - `crates/task-ops/src/project_overview.rs`: 移した関数を呼ぶだけにした（O2〜O6・O10・O11 の入力は同じ `Series`）。
  - `crates/task-dispatch/src/dispatcher/project_decider_ts.rs`: `decide` が `attach_graders` の直後に `attach_strategy` を呼ぶ
    （TS に渡す snapshot と `parse_and_validate` が照らす snapshot は同じ値）。
  - `launch_root_spec` は変えていない: `refs` を `NewTaskSpec` に写さない（付記 (2)）。`launch_root_claim` の `request_hash` は `RootSpec` 全体の
    sha256 なので `refs` を含む。

### 付記との違い（2 点）
- 置き場: 付記 (1) は top level の `crates/task-ops/src/strategy_series.rs` と書いたが、`project_snapshot` の子 module
  `crates/task-ops/src/project_snapshot/strategy_series.rs` に置いた。top level に置くと `strategy_series → project_snapshot`
  （`artifact_bytes`・`parse_task_id`）と `project_snapshot → strategy_series` の両向きの依存になり、repo health の `deps.cycle` の単位
  （crate root の直下の module）に新しい循環ができる。子 module なら単位は `project_snapshot` のままで、overview からの辺も既存の
  `project_overview → project_snapshot` だけ。
- 入れる所: 付記 (1) は `project_snapshot::build` が入れると書いたが、`build` は `WorkspaceRoots` を受けず文書の bytes を読めない。
  `attach_graders`（ADR 2026-12-06-goal-loop-controller-holder D1）と同じ形の `attach_strategy` にし、決定器（`project_wake` が常に
  `configure` で足回りを渡す）が呼ぶ。呼ばない読み口（goal_grader・Roadmap の画面・試験の `build`）の snapshot は `strategy` が無く、
  承認済みの戦略の無い案件と同じ形。goal_grader の review ごとの読みは増えない。

## 試験（接頭辞 `goal_loop_strategy_root_`。守る不変条件と既存の試験で検出できない理由は各 file の頭に書いた）
- `crates/task-ops/src/project_snapshot/strategy_tests.rs`（新、3 本）
  - `_snapshot_carries_the_approved_selected_candidate`: 人の `approve` の v1 → 欄の 7 値（`strategy_ref` は `artifact:<task>/strategy/<id>/v1.json`、
    `sha256` は成果物の sha256、`selected` は文書の 4 欄）。直列化に `strategy` がある。
  - `_snapshot_omits_unapproved_stale_or_unselected`: 決定の無い案件・回答待ち・`reject`・`operator:` の承認・`selected` の無い版・
    `selected` が却下済み・`selected` が 2 件・request の stale・読めない文書・成果物の記録が無い・file が消えた・承認の sha256 の不一致・
    案件の外の文書で欄が無い（直列化にも無い）。
  - `_snapshot_takes_the_latest_approved_version`: 回答待ちの v2 は v1 を上書きしない、承認した v2 が v1 を上書きする、承認済みの最新の版が
    壊れていれば古い版に戻らない、系列が 2 つなら承認の回答の後の方。
- `crates/task-core/src/project_proposal_tests.rs`（2 本）
  - `_refs_must_match_the_snapshot_strategy`: 正しい参照は通る、読み落とし（空）、知らない参照、別の文書、未承認の版（v2）、17 件、
    戦略の無い snapshot の非空の refs をそれぞれの code で落とす。どちらの code も安全違反に入らない。
  - `_old_rows_read_and_absent_strategy_is_not_serialized`: `refs` の無い古い proposal を読める、戦略の無い snapshot の JSON に欄が無い、
    欄のある snapshot が往復する。
- O2 の出力が移動で変わらないこと: 既存の `crates/task-api/tests/project_overview.rs`（名前・中身は変えない）が test-affected で通った。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo nextest run -p task-ops goal_loop_strategy_root` → 3 passed
- `cargo nextest run -p task-core goal_loop_strategy_root` → 2 passed
- `cargo run -q -p task-core --example dump-project-controller-fixtures` の出力と `control-ts/fixtures/project_controller/invariants.jsonl` → `cmp` で同一
  （承認済みの戦略の無い行は変わらない）。`node control-ts/scripts/compare.mjs project_controller` → 19/19 matched（今の TS のまま）
- `bash scripts/dev/test-affected.sh` → exit 0（nextest 9056 passed・36 skipped、web の tsc -b と vitest 108 files・777 tests passed、
  test-ts-verify 20 passed。schema の一致の試験（`committed_schema_matches_generated` など）も含む）
- `cargo clippy --workspace -- -D warnings` → exit 0（vendor の deno_core の既存の warning 1 件だけ）
- `cargo fmt --all -- --check` → exit 0
- 生成物（`docs/api/v1/`・`docs/protocol/`・`web/api/generated/`）: `RootSpec`・`ProjectSnapshot` はどの生成 schema にも載っていない
  （`grep` で 0 件）。schema の一致の試験が test-affected で通り、作り直しの差分は無い。

## 未解決
- parity の fixture: 付記 (2) の「`project_proposal_fixture.rs` に `strategy` 付きの snapshot の行を足す」はこの unit ではしていない。
  今の TS は `refs` を出さないので、行を足すと TS の `launch_root` が `root_strategy_mismatch` で落ち、目的の「今の TS で compare が通る」を
  保てない。TS が `refs` を出す unit ts-launch（か integrate-build）で足す。
- この unit だけが入った状態で承認済みの戦略を持つ案件では、今の TS の `launch_root`（refs が空）を Rust が `root_strategy_mismatch` で落とし、
  controller は waiting になる。ts-launch と同じ段（build）で統合されるので本番には単独で出ない。
- `docs/architecture-map.md` の行（Outcome の到達の条件の行。`attach_graders` を挙げる）に `attach_strategy`・
  `project_snapshot/strategy_series.rs` を足すのは、並行の unit（root-link）との衝突を避けて closeout に回す。

## 提案
- 無し。
