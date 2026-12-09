---
title: pivot-rule / snapshot — SnapshotCheckpoint に root の起票時の戦略の版と候補を導出の欄で出す
tasks: [01M9D19SPCQ01B3PPFSSABER87]
status: done
updated: 2026-12-09
completed: 2026-12-09
---
# pivot-rule / snapshot（WU）

基準は `$CELERIS_WU_BASE`。[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-09（unit pivot-rule）の (1) を実装した。TS（`control-ts/`）は変えていない（TS の欄と規則は unit ts-rule）。
LLM の run・実 LLM の pilot は起こしていない。本番に触れていない。

## 結論
- `crates/task-core/src/project_proposal.rs` の `SnapshotCheckpoint` に保存しない導出の欄 3 つを足した（どれも
  `#[serde(default, skip_serializing_if = "Option::is_none")]`）: `strategy_id: Option<String>`・`strategy_version: Option<u32>`・
  `strategy_candidate: Option<String>`。
- `crates/task-ops/src/project_snapshot.rs` の `checkpoints` が、既に呼んでいる `root_strategy_ref` の `StrategyRef.candidate` と、
  既に計算している `strategy_artifact(&sref.name)` の `(strategy_id, version)` から埋める。checkpoint の行は `strategy_artifact` が
  `None` なら作られない（今の `continue`）ので、行があれば `strategy_id`・`strategy_version` は常に `Some`。
- 新しい表・列・event・状態・fallback は足していない。既存の struct literal（`project_proposal_tests.rs` の `checkpoint`）は `None` で埋めた。
  `control-ts/fixtures/project_controller/invariants.jsonl` は byte 一致（fixture の行は足していない。fixture の snapshot は
  `checkpoints: Vec::new()` で、欄は出ない）。
- `ProjectSnapshot` は `docs/api/v1/`・`docs/protocol/`・`web/api/generated/` に出ていない（`SnapshotCheckpoint` を名指す生成物は無い）ので、
  生成物の作り直しは無い。

## 実装前 brief
1. 根本原因: TS の決定器が「承認済みの版が root の起票時の版より新しく、selected が別の候補か」を判断できない。起票時の版と候補は
   `root_strategy_ref` の `StrategyRef`（controller の root では冪等キーの行の `LaunchRootMeta.strategy`）にあるが、snapshot の
   checkpoint は `strategy_ref` の文字列（文書の task と name）しか出さず、候補を持たない。
2. 責務 owner: snapshot の組み立て `task_ops::project_snapshot::checkpoints` と、その出力の型 `task_core::project_proposal::SnapshotCheckpoint`。
3. 既存の再利用先: `root_strategy_ref`（CoS の root は `cos_operations`、controller の root は `LaunchRootMeta.strategy`）、
   `task_core::strategy_critic::strategy_artifact`。どちらも `checkpoints` が既に呼んでいる。試験の足場は `root_link_tests` の起票の形と
   `checkpoint_tests::strategy_root`、`strategy_tests` の承認の World。
4. 選択肢: (a) TS が `strategy_ref` の文字列から版を切り出す → 候補が取れず、Rust と TS で name の分解を二重に持つ（規約 2）ので不採用。
   (b) 新しい列か event に起票時の版を記録 → 付記が禁じる。正本は既に `LaunchRootMeta.strategy` にある（規約 4）ので不採用。
   (c) checkpoint に導出の欄を足す（付記 (1)）を採用。
5. 新しい状態・分岐・fallback・port: 無し。snapshot の導出の欄 3 つだけ（保存しない）。
6. 撤去対象: 無し（置き換える仕組みは無い）。試験の helper `World::launch`・`World::checkpoints_of` の本体を、`strategy_tests` も使う
   free 関数 `launch_controller_root`・`checkpoints_for` に移した（同じ手順を 2 つの試験の module に写さないため）。
7. 不変条件と試験: 下の「試験」。

## 試験（接頭辞 `goal_loop_strategy_root_pivot_`）
| 試験 | 置き場 | 守る不変条件 | 既存の試験で検出できない理由 |
|---|---|---|---|
| `goal_loop_strategy_root_pivot_checkpoint_carries_the_launch_strategy_version_and_candidate` | `crates/task-ops/src/project_snapshot/root_link_tests.rs` | controller の root（`LaunchRootMeta.strategy`）の checkpoint は起票時の strategy_id・版・`selected` の候補を持ち、直列化の欄名は付記 (1) のとおり。v2 で次の root を起票しても先の root は v1 と v1 の候補のまま | 既存の `goal_loop_strategy_root_controller_root_with_meta_is_a_strategy_root` は checkpoint の有無と `strategy_ref` の文字列だけを見る（候補の欄は無かった） |
| `goal_loop_strategy_root_pivot_cos_root_checkpoint_carries_its_candidate_or_none` | 同上 | CoS の root（`cos_operations` の `strategy`）は参照の版と `candidate` を持つ。`candidate` の無い root は `strategy_candidate` が `None` で直列化に欄が無い。欄の無い checkpoint の JSON は `None` として読める | 既存の `goal_loop_strategy_root_cos_root_still_reads_cos_operations` は `strategy_ref` だけを見る |
| `goal_loop_strategy_root_pivot_unapproved_or_stale_next_version_is_not_exposed` | `crates/task-ops/src/project_snapshot/strategy_tests.rs` | v1 で起票した root の checkpoint は v1 のまま。次の版が回答待ち（stale な文書でも）・却下・人でない承認なら `snapshot.strategy` は v1、人が承認した stale な版なら `None`（v1 にも戻らない）。起票時の版より新しい版は、人が承認した stale でない版でしか出ない | 既存の `goal_loop_strategy_root_snapshot_takes_the_latest_approved_version`・`_omits_unapproved_stale_or_unselected` は `snapshot.strategy` だけを見て root の起票時の版と並べない。承認済みの壊れた次の版は `selected` の無い版だけで、stale な次の版は無かった |

- 目的の「v2 が未承認・stale のとき snapshot.strategy は v1 のまま」について: 未承認（回答待ち・却下・人でない承認）の v2 は、文書が stale でも
  v1 のままだった。人が承認した stale な版では `snapshot.strategy` は `None`（v1 に戻らない。付記 (2) と `approved_selected` の挙動どおり）。
  どちらも起票時の版より新しい版は出ないので、TS の `strategyAdvanced` は偽になる。3 本目の試験が両方を確かめる。
- 付記 (9) の表は 1 本目の試験の名前を `goal_loop_strategy_root_checkpoint_carries_the_launch_strategy_version_and_candidate` と書いたが、
  この WorkUnit の目的が接頭辞 `goal_loop_strategy_root_pivot_` を指定したので `_pivot_` を入れた名前にした。ADR は変えていない（下の「提案」）。

## 証拠（提出時の HEAD で実行）
| 受け入れ条件 | コマンド | 結果 |
|---|---|---|
| 0 | `cargo test -p task-ops --lib goal_loop_strategy_root` | exit 0、11 passed（新しい 3 件と既存の 8 件） |
| 1 | `cargo run -q -p task-core --example dump-project-controller-fixtures > $TMPDIR/inv.jsonl && cmp $TMPDIR/inv.jsonl control-ts/fixtures/project_controller/invariants.jsonl` | 両方 exit 0（byte 一致） |
| 1・2 | `git diff --name-only "$CELERIS_WU_BASE" -- control-ts crates/task-core/migrations crates/task-core/src/model/events.rs crates/task-core/src/store/events.rs` | 出力なし（TS・fixture・migrations・events の差分 0） |
| 3 | `bash scripts/dev/test-affected.sh` | exit 0。nextest `9067 tests run: 9067 passed (10 slow), 36 skipped`。web の tsc -b と unit `Test Files 108 passed`・`Tests 777 passed`。`test-ts-verify: 20 passed, 0 failed`。`repo_health_gate: all checks passed`。script bundle SKIP 0 件。task-dispatch の planner_budget の flake は出なかった |
| 3 | `cargo clippy --workspace -- -D warnings` | exit 0 |
| 3 | `cargo fmt --all -- --check` | exit 0 |
| — | `grep -l SnapshotCheckpoint docs/api/v1/* docs/protocol/* web/api/generated/*` | 出力なし（生成物に出ない） |
| — | `sh "$CELERIS_WU_SCOPE_PATHS"` | 変更の path は `crates/task-core/src/project_proposal.rs`・`project_proposal_tests.rs`・`crates/task-ops/src/project_snapshot.rs`・`project_snapshot/root_link_tests.rs`・`project_snapshot/strategy_tests.rs` とこの記録だけ |

test-affected の末尾に scratch の片付けの `rm: cannot remove '.../own-eval': Permission denied` が 3 行出たが、exit は 0（試験の結果ではない）。

## 未解決
- TS の `SnapshotCheckpoint` の欄（`strategy_id?`・`strategy_version?`・`strategy_candidate?`）と `strategyAdvanced`・規則 9a・9b は unit ts-rule。
  TS の `parseInput` は checkpoint の要素の欄を照らさないので、この unit の Rust の変更だけで既存の TS bundle は壊れない（test-affected の
  ts-verify と bundle を読む試験が通った）。
- `docs/architecture-map.md` の `SnapshotCheckpoint` の行への欄の追記は unit closeout。

## 提案
- 付記 (9) の表の 1 行目の試験名を、実装した `goal_loop_strategy_root_pivot_checkpoint_carries_the_launch_strategy_version_and_candidate` に
  直す（unit closeout で ADR の付記に注を足すか、表の名前を直す）。
