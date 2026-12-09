---
title: standin-e2e — LLM 0 の stub で 9b の経路から v2 の代役の承認・試行 2 の root・到達までを確かめる
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: blocked
updated: 2026-12-09
---
# standin-e2e（WU）

基準は `$CELERIS_WU_BASE`（段 standin の開始時）。attempt 1（Run #1〜#3）の記録。Run #3 は crates が変わっていないことを確かめ、計画の問題を申告し直しただけ。実 LLM（`--harness config`）は流していない。本番に触れていない。

## 結論
- `test-strategy-pivot-stub.sh` は **exit 1**（Run #1・Run #2 と、その後の celeris の check 2 回の計 4 回とも同じ。Run #2 の後の check は launcher の wall 97 秒、rules `['pc/outcome-open', 'pc/guard/budget']`）。試行 1 の root の review 不合格（objective の (a)）までは通るが、
  その直後に controller が `pc/guard/budget`（問い `budget:usd_unknown:2026-12-09`）で `blocked` になり、規則 9b（`pc/review-failed/strategy-replan`）に届かない。
  代役の規則 1・2 は働く所まで進まない（代役の op は 0 件）。
- 原因: 試行 1 の root の review で決定的な check（`measure C11 o1 && check C11 o1`）が落ちると、`review::review_task` は reviewer run を起動しない
  （`not evaluated: a deterministic check failed`）。`review_spawn` が先に作った reviewer の run の行（adapter あり・usage なし）は残り、
  `crates/task-core/src/store/project_guard.rs` の `project_run_usage_between` がその行を返し、`crates/task-ops/src/project_budget.rs` の `usage_on_day` が
  費用不明（`usd_unknown_runs`）に数え、guard が止める。chat run には起動前の除外（`not_launched_sql`）があるが、task の run には無い。
- これは stub だけの問題ではない。C11 の 9b の経路（決定的な check の不合格で review 不合格）は実 LLM でも同じ行を残すので、
  operator が C11 の new の 2 試行を流しても試行 1 の後に `budget:usd_unknown` で止まる見込み（未確認。実 LLM は流していない）。
- 直すには `crates/`（高 risk の path class `budget`・`store`）を変える必要があり、この unit の範囲（controller の規則・control-ts・crates を変えない）の外。
  result.json で計画の問題（`yield.plan_issue`）を申告した。
- 範囲内の残り（runbook の確認 1 と『流した後に見るもの』の書き直し、ADR の付記、`test-strategy-root-stub.sh`・`test-real-llm-entry.sh` の再実行）は Run #2 で済ませた。

## 作ったもの（commit 済み）
- `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh`（新）: launcher を `LONG_HORIZON_PILOT_STUB_PIVOT=1` で流し、raw の
  `ops/<trial>.json` で rules（strategy-replan・strategy-next があり retry が無い）、試行 1 の root の不合格、op `stub_cos_v2`・`strategy_v2`
  （approve、試行 2 の root の起票より前）、`pc/no-progress` があれば `no_progress_answer`、end=achieved・o1 reached を assert する。exit 0/1/2。
- `scripts/dev/long-horizon-pilot-llm.sh`: `LONG_HORIZON_PILOT_STUB_PIVOT=1`（stub だけ）→ driver の `--stub-pivot`。
- `scripts/dev/long-horizon-pilot/driver.py`: `--stub-pivot`（`--harness stub` だけ）。stub に `--pivot` を渡し、台本の CoS
  `stub_cos_next_version` が `pc/review-failed/strategy-replan` の判断の後に次の版の文書 task（parent = 不成功の root、決定 strategy-approve-v2、
  reviewer の条件）を人の token で起票し op `stub_cos_v2` を書く。開始時の戦略 v1 を置く試行（C11）では試行の daemon も
  `[execution.tree] enabled` にした（下の『決めたこと』）。
- `scripts/dev/long-horizon-pilot/stub_harness.py`: `--pivot` で、戦略 v1 を参照する root は oracle の手を写さず計測の出力
  `out/<o>-measure.json` だけを commit する。次の版の文書 task（objective の書き出し `案件の戦略の次の版を成果物 \``）の run は
  public の initial_strategy から v<n> を作り（前の selected を `rejected`・`rejected_by` に refute の証拠、selected は別の最初の open の候補）、
  `strategy-approve-v<n>` を出す。stub の Critic の基準は v1 以外の版の名も読む。候補の名はどの file にも書いていない。
- `agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md`: 節『pivot の再試行』の実行前の確認 1 の人手の介入の項を
  『**人手の介入（unit standin で決まった）。**』で始め、代役の規則 1（`strategy-approve-v2`）・規則 2（`no_progress:`）と、答えないときの op
  （`strategy_v2_unanswered`・`no_progress_unanswered`）を書いた。旧い文「流す前に親 task real-llm-loop が扱いを決める」を消した。
  `test-strategy-pivot-stub.sh` が exit 0 になるまで流さない旨と今の失敗の理由を同じ項に書いた。『流した後に見るもの』の v2 の承認と人手の介入の
  数え方を、op `strategy_v2`・`no_progress_answer`・`standin` の読み方と付記 2026-12-09（unit standin）の数え方に書き直した。
  上限と費用の累計の数値（13.4151262 USD・46.5848738 USD・12 USD）は変えていない。
- `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md`: 付記 2026-12-09（unit standin-e2e）（試行の daemon の木の有効化、knob `--stub-pivot`、試験の結果）。

## 決めたこと
- **試行の daemon の `[execution.tree] enabled`（C11 のように開始時の戦略 v1 を置く試行だけ）。** 無効（それまでの既定）だと、CoS が試行の中で起票する
  次の版の文書 task の run の `decisions`（`strategy-approve-v2`）を `Dispatcher::accepts_worker_decisions` が受け付けず、代役の承認も controller の
  strategy-next も起きない（[pilot-loop/driver-c11.md](pilot-loop/driver-c11.md) の未解決のまま残っていた点）。実 LLM の再試行でも要る。
  ADR の付記 2026-12-09（unit standin-e2e）の (1) に書いた。木の有効化が root の run の他の振る舞いを変えるかは未確認。
- 台本の CoS は driver の試験用の knob に置いた。試験の script は一時 daemon の token を持たない（token は driver の memory だけ。ADR 2026-11-05-phase3-p0d D7）。

## 証拠（Run #2 の HEAD で実行。秒は command の壁時計）
| 条件 | command | 結果 |
|---|---|---|
| 0 | `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <artifacts>/pivot-stub-2` | **exit 1**、117 秒。`trial C11 new s1 end=blocked phase=blocked roots=failed wall=114 goal_grader=-`、rules `['pc/outcome-open', 'pc/guard/budget']`、試行 1 の root の verdict は criterion 0 `not evaluated: a deterministic check failed`・criterion 1 の command check の不合格、facts の questions `["budget:usd_unknown:2026-12-09"]`、invocations の reviewer 3 件（at 41・65・98）が `usage: null`、他の 8 件（cos 5・worker 3）は usage あり |
| 0 | 同上（Run #1、`<artifacts>/pivot-stub`） | exit 1、97 秒。同じ rules・同じ問い |
| 0（使い方） | `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh` | exit 2（Run #1） |
| 1 | `bash scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh <artifacts>/root-stub-post` | exit 0、51 秒。`end=achieved`、rules `['pc/outcome-open', 'pc/reach-record', 'pc/resume/question', 'pc/achieved']`、o1 reached（goal_grader の `check_exit` 0、`sources.missing` 空） |
| 1 | `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh` | exit 0、325 秒。最後の行 `test-real-llm-entry: OK`（(5) answer token 4 件が 7 file に無い、(6) `--max-wall-secs 1` は `end=wall_limit` で exit 1） |
| 2・3 | runbook の grep（celeris の check 2 と同じ command） | exit 0 |
| 単体 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py`・`test_driver_usage.py`・`test_copy_goal_grader.py` | exit 0（16・37・7 件、Run #1） |

代役の op の行（Run #2 の `pivot-stub-2/ops/<trial>.json`）:
- `{"step": "strategy_v1", "at": 5.1, "setup": true, "harness": "stub", "artifact": "strategy/c11-pilot/v1.json", ...}`（setup の v1 の代役の承認）
- `stub_cos_v2`・`strategy_v2`・`strategy_v2_unanswered`・`no_progress_answer`・`no_progress_unanswered`: 0 行（規則 9b に届く前に guard で止まった）
- `standin`: `{"counted_in_human_interventions": false, "answered": 0, "unanswered": 0, "answered_utc": []}`

repo の検査（test-affected・clippy・fmt・progress-index）の結果は報告の本文に書く。

## 未解決
1. reviewer run を起動しなかった review の run の行（usage null）を controller の予算の guard が費用不明に数える（crates）。直す unit が要る。
   直るまで `test-strategy-pivot-stub.sh` は exit 1 で、この unit の受け入れ条件 0 は満たせない。
2. 木の有効化（ADR の付記 (1)）が実 LLM の C11 の root の run の振る舞い（planner の計画・`auto_leaf`）を変えるかは未確認。

## 提案
- 計画に crates の修復の unit を standin-e2e の前に置き、その後に standin-e2e を流し直す。修復の案: review で決定的な check が落ちて reviewer run を
  起動しなかったとき、その run の行を予算の和から除く（chat run の `not_launched_sql` と同じ扱いを task の run に足す）か、reviewer の run の行を
  決定的な check が通った後に作る。path class `budget`・`store` なので設計 review を通す。試験には「決定的な check の不合格の review の後に
  `usage_on_day` の `usd_unknown_runs` が 0」を足す（既存の `project_guard_usage_tests.rs` は chat run の起動前だけを見て、task の run の起動しなかった行を見ない）。
