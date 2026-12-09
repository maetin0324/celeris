---
title: standin-e2e — LLM 0 の stub で 9b の経路から v2 の代役の承認・試行 2 の root・到達までを確かめる
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: blocked
updated: 2026-12-09
---
# standin-e2e（WU）

基準は `$CELERIS_WU_BASE`（段 standin の開始時）。attempt 1 の記録。実 LLM（`--harness config`）は流していない。本番に触れていない。

## 結論
- `test-strategy-pivot-stub.sh` は **exit 1**。試行 1 の root の review 不合格（(a)）までは通ったが、その直後に controller が
  `pc/guard/budget`（問い `budget:usd_unknown:2026-12-09`）で `blocked` になり、規則 9b（`pc/review-failed/strategy-replan`）に届かない。
- 原因: 試行 1 の root の review で決定的な check（`measure C11 o1`）が落ちると、reviewer run は起動されない
  （`not evaluated: a deterministic check failed`、`crates/task-dispatch/src/review.rs`）。その review の run の行は usage が null のまま残り
  （facts の invocations の role reviewer、3 件とも `usage: null`）、`crates/task-core/src/store/project_guard.rs` の
  `project_run_usage_between` が `adapter` 等のある usage 無しの行を費用不明に数え、`crates/task-ops/src/project_budget.rs` の guard が止める。
- これは stub だけの問題ではない。C11 の 9b の経路（決定的な check の不合格で review 不合格）は実 LLM でも同じ行を残すので、
  operator が C11 の new の 2 試行を流しても試行 1 の後に `budget:usd_unknown` で止まる見込み（未確認。実 LLM は流していない）。
- 直すには `crates/`（高 risk の path class `budget`・`store`）を変える必要があり、この unit の範囲（controller の規則・control-ts・crates を変えない）の外。
  result.json で計画の問題（`yield.plan_issue`）を申告した。

## 作ったもの（commit 済み。次の attempt か後続の unit が使う）
- `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh`（新）: launcher を `LONG_HORIZON_PILOT_STUB_PIVOT=1` で流し、raw の
  `ops/<trial>.json` で rules（strategy-replan・strategy-next があり retry が無い）、試行 1 の root の不合格、op `stub_cos_v2`・`strategy_v2`
  （approve、直前の state の root が 1 本）、`pc/no-progress` があれば `no_progress_answer`、end=achieved・o1 reached を assert する。exit 0/1/2。
- `scripts/dev/long-horizon-pilot-llm.sh`: `LONG_HORIZON_PILOT_STUB_PIVOT=1`（stub だけ）→ driver の `--stub-pivot`。
- `scripts/dev/long-horizon-pilot/driver.py`: `--stub-pivot`（`--harness stub` だけ）。stub に `--pivot` を渡し、台本の CoS
  `stub_cos_next_version` が `pc/review-failed/strategy-replan` の判断の後に次の版の文書 task（parent = 不成功の root、決定 strategy-approve-v2、
  reviewer の条件）を人の token で起票し op `stub_cos_v2` を書く。開始時の戦略 v1 を置く試行（C11）では試行の daemon も
  `[execution.tree] enabled` にした（下の『決めたこと』）。
- `scripts/dev/long-horizon-pilot/stub_harness.py`: `--pivot` で、戦略 v1 を参照する root は oracle の手を写さず計測の出力
  `out/<o>-measure.json` だけを commit する。次の版の文書 task（objective の書き出し `案件の戦略の次の版を成果物 \``）の run は
  public の initial_strategy から v<n> を作り（前の selected を `rejected`・`rejected_by` に refute の証拠、selected は別の最初の open の候補）、
  `strategy-approve-v<n>` を出す。stub の Critic の基準は v1 以外の版の名も読む。候補の名はどの file にも書いていない。

## 決めたこと
- **試行の daemon の `[execution.tree] enabled`（C11 のように開始時の戦略 v1 を置く試行だけ）。** 無効（既定）だと、CoS が試行の中で起票する
  次の版の文書 task の run の `decisions`（`strategy-approve-v2`）を `Dispatcher::accepts_worker_decisions` が受け付けず、代役の承認も controller の
  strategy-next も起きない（[pilot-loop/driver-c11.md](pilot-loop/driver-c11.md) の未解決のまま残っていた点）。実 LLM の再試行でも要る。
  ADR の付記はまだ書いていない（未解決 2）。
- 台本の CoS は driver の試験用の knob に置いた。試験の script は一時 daemon の token を持たない（token は driver の memory だけ。ADR 2026-11-05-phase3-p0d D7）。

## 証拠（attempt 1 の HEAD で実行）
| 条件 | command | 結果 |
|---|---|---|
| 0 | `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <artifacts>/pivot-stub` | **exit 1**、97 秒。`trial C11 new s1 end=blocked phase=blocked roots=failed wall=95`、rules `['pc/outcome-open', 'pc/guard/budget']`、試行 1 の root の verdict は criterion 0 `not evaluated: a deterministic check failed`・criterion 1 の command check の不合格、facts の questions `["budget:usd_unknown:2026-12-09"]`、invocations の reviewer 3 件が `usage: null`。代役の op は 0 件（v2 の手前で止まった） |
| 0（使い方） | `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh` | exit 2 |
| 1 | `bash scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh <artifacts>/root-stub-pre`（変更の前の HEAD） | exit 0、118 秒、`end=achieved`、o1 reached |
| 単体 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py`・`test_driver_usage.py`・`test_copy_goal_grader.py` | exit 0（16・37・7 件） |

変更の後の `test-strategy-root-stub.sh`・`test-real-llm-entry.sh`・`test-affected.sh`・clippy・fmt は流していない（壁時計の残り。未解決 3）。

## 未解決
1. reviewer run を起動しなかった review の run の行（usage null）を controller の予算の guard が費用不明に数える（crates）。直す unit が要る。
2. ADR 2026-12-07-goal-loop-real-llm-loop に、試行の daemon の `[execution.tree] enabled` と `--stub-pivot` の付記を書く。
3. runbook の『pivot の再試行』の実行前の確認 1 と『流した後に見るもの』の書き直しは未着手。
4. 変更の後の `test-strategy-root-stub.sh`・`test-real-llm-entry.sh` と repo の検査は未実行。

## 提案
- 計画に crates の修復の unit（review で決定的な check が落ちて reviewer run を起動しなかったとき、その run の行を予算の費用不明に数えない。
  または usage 0 を書く。path class `budget`・`store` なので設計 review を通す）を standin-e2e の前に置き、その後に standin-e2e を流し直す。
