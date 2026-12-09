---
title: pivot-rule / adr — ADR の付記: 戦略を持つ root の不成功の後、承認済みの次の版で次の試行を起票する
tasks: [01M9D19SPCQ01B3PPFSSABER87]
status: done
updated: 2026-12-09
completed: 2026-12-09
---
# pivot-rule / adr（WU）

基準は `$CELERIS_WU_BASE`。code（`crates/`・`control-ts/`）は書いていない。LLM の run・実 LLM の pilot は起こしていない。本番に触れていない。

## 結論
- [ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の末尾に節
  『## 付記 2026-12-09（unit pivot-rule: 戦略を持つ root の不成功の後、承認済みの次の版で次の試行を起票する）』を足した（新しい ADR は作っていない）。
- 決めた点（付記の (1)〜(10)）:
  1. `SnapshotCheckpoint` の導出の欄 `strategy_id: Option<String>`・`strategy_version: Option<u32>`・`strategy_candidate: Option<String>`
     （serde default・skip_serializing_if。出所は `root_strategy_ref` の `StrategyRef` と `strategy_artifact`）。
  2. TS の共有の関数 `strategyAdvanced(cp, strategy)`（同じ strategy_id・版が大きい・selected が別の候補。候補か版が不明なら偽）。
  3. 9b の戦略を持つ root（review_failed、分類を問わない）: 試行の上限 → `pc/review-failed/strategy-next`（起票）→
     `pc/review-failed/strategy-replan`（key `strategy_next:<root>`、reason_code `review_failed`、refs `[task:<root>, cp.strategy_ref]`）→
     `pc/review-failed/strategy-replan/waiting`。評価の実行中は `pc/review-failed/strategy-next/evaluating`。
  4. 9a の cp の枝: 次の版があれば `pc/grader-not-reached/strategy-next`（評価の実行中は `…/strategy-next/evaluating`）、無ければ今の replan・待ち。
  5. 規則 1d・6・6b が先に当たり、評価の side run と act の後の tick で起票する。
  6. 戦略の無い root、CoS の root（controller_key 無し）、review_failed でない終端は変えない。
  7. 再起動の重複は今の `launch_root_claim`（key `outcome:<o>:<n>`）と `validate_launch` の冪等で防ぐ。新しい root の版は snapshot の版と同じなので 2 本目は出ない。
  8. 付記 2026-12-08 の (5) の結論と (7)(g) を置き換えた。
  9. 試験の名前と置き場（control-ts の decide の試験、parity の 2 行、E2E `goal_loop_strategy_root_pivot_`・`goal_loop_strategy_root_pivot_review_failed_`）。
  10. 本番への移行（config・migration 無し。mode が off でない案件で戦略を持つ root の後の判断が変わる）。
- 付記は、新しい表・列・event・状態・fallback を足さないと明記した（付記の冒頭の「足すもの・足さないもの」）。

## 読んだ code と確かめた事実
- `control-ts/src/domains/project_controller.ts`: 規則 9a（`pc/grader-not-reached/*`、cp の枝は `replanOnce` → `…/replan/waiting`）・9b（`classifyFailure` が
  `worker_bug` なら直ちに `pc/review-failed/retry`、それ以外は `pc/review-failed` の replan → `…/waiting` → brief か 24 時間で retry）・6b（`c.running === null`
  の checkpoint だけを評価に出す。評価の実行中は 9 に落ちる）・10（`launch_root` の objective と `refs`）。
- `crates/task-core/src/project_proposal.rs`: `SnapshotCheckpoint` の欄（`root_id`・`strategy_ref`・`due`・`running`・`unmapped`・`stall`）。replan の検査は
  `reason_code` が空でない・`SHORT_TEXT_MAX` 以内だけで、値の表は `validate_checkpoint_act` の `allowed` だけ。`validate_launch` は同じ key の root があれば冪等、
  新しい key に `root_attempts_exceeded`・`open_roots_exceeded`・`roots_exceeded_today` と `validate_root_refs` を当てる。
- `crates/task-ops/src/project_snapshot.rs`: `checkpoints` は snapshot の全 root（終端を含む）について `root_strategy_ref` と `strategy_artifact` を呼ぶ。
  `root_strategy_ref` は CoS の `cos_operations` の行、無ければ冪等キーの行の `LaunchRootMeta.strategy` を返す。
- `crates/task-ops/src/project_snapshot/strategy_series.rs`: `strategy_series` は人の `approve`（`human_approval` が `Ok`）の版だけを `approved` に入れ、
  `Open` は `pending`。`approved_selected` は承認の無い・stale（`Stale`・`ContentHash`・`approval.sha256`・`artifact`）・selected が 1 件でない系列を捨てる。
  よって `snapshot.strategy` は未承認・stale の版を出さない。
- `crates/task-dispatch/src/dispatcher/project_decider_ts.rs`: CoS 入力の key は `pc-input:<project>:<revision>:<reason_code>`。
- `config/skills/cos-operator/strategy-review.md`: 「入力の見分け方」は `checkpoint_experiment`・`checkpoint_pivot`（`pc/checkpoint/act`）だけを挙げる。
  `grader_not_reached`・`review_failed` の戦略の次の版の依頼の受け方は unit closeout が書く（下の『未解決』）。
- `SnapshotCheckpoint` は `docs/api/v1/`・`docs/protocol/`・`web/api/generated/` に出ていない（`docs/architecture-map.md` だけが名指す）。

## 証拠（提出時の HEAD で実行）
| コマンド | 結果 |
|---|---|
| `grep -c '^## 付記 2026-12-09（unit pivot-rule' agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` | `1` |
| `git diff --name-only "$CELERIS_WU_BASE" -- crates control-ts` | 出力なし（code の差分 0） |
| `sh "$CELERIS_WU_SCOPE_PATHS"` | ADR と この記録の 2 path だけ |
| `sh scripts/dev/progress-index.sh --check` | exit 0 |
| `bash scripts/dev/check-doc-links.sh` | `check-doc-links: ok`（exit 0） |
| `bash scripts/dev/check-adr-numbers.sh` | `check-adr-numbers: ok (493 files)`（exit 0） |
| `sh scripts/dev/check-doc-layout.sh scripts/dev/docs-layout.tsv` | `check-doc-layout: ok`（exit 0） |

## 未解決
- CoS の skill `config/skills/cos-operator/strategy-review.md` に、`grader_not_reached`（`pc/grader-not-reached/replan`）と `review_failed`
  （`pc/review-failed/strategy-replan`）の戦略の次の版の依頼の受け方（参照の `strategy_ref` の次の版を root の子に起票し、selected を別の候補にする。
  起票は controller が行う）を書く。担当は unit closeout。
- runbook の実行前の確認 1 の書き直しは段 rerun-prep（この unit の範囲外）。

## 提案
- 無し。
