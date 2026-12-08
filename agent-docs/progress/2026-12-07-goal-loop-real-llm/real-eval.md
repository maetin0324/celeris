---
title: real-llm-loop / real-eval — 実 LLM の raw の取り込みと評価
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: blocked
updated: 2026-12-08
---
# real-llm-loop / real-eval（WU）

## 結論（2026-12-08 14:00Z 時点、2 回目の run）
- 実 LLM の pilot の出力 `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm` はまだ無い（`ls` で
  `No such file or directory`）。取り込み・case (b) の取り直し・`summary.json`・`metrics-real-llm.json`・`raw/` は作っていない。
  LLM の run は起こしていない。数値を推測で埋めていない。
- 運用者は 13:57Z に、pilot-fix の後の確認として stub の C11 new・old.passive（費用 0）を流し始めたところだった
  （`ps` で `long-horizon-pilot-llm.sh --harness stub --out /local/celeris/data/scratch/goal-loop-real-llm/stub-recheck-out` を確認）。
  実 LLM の 12 試行はその後に流れる。この run の壁時計（3300 秒）の中には終わらない。
- 決定 `real-llm-pilot-run`（id 01M9ASMXAHHG22NCB6KWDTKABA、`needed_before: ["real-eval"]`）は `open` のまま（DB の `decisions` 表を
  読み取り専用で確認）。計画 v3 の unit real-eval も `needs_decisions: ["real-llm-pilot-run"]` を持つ。
- それでもこの unit は 13:56:48Z に `pending → ready`（reason `dependency_ready`）になり、走り出した。そこでこの run は決定
  `real-eval-pilot-output`（`needed_before: ["self"]`）を出して止まる。同じ key `real-llm-pilot-run` で出し直すと、同じ問いの
  重複として何も記録されず（`task_core::decision::prepare_worker_decisions`）、run が done 扱いになって check が落ちるだけになる。

## 決定を待たずに走り出した原因（コードを読んだ範囲。試験では未確認）
- events の順: 12:48:27Z 計画 v2（planner）で `blocked → pending → blocked(decision)`。12:51:37Z 計画 v3（origin human、cos PUT）で
  `blocked → pending`（reason `replan v3`）となり、その後に `blocked(decision)` へ戻す event が無い。13:56:48Z に段 pilot-fix の後の
  人の確認で `pending → ready` になった。
- 開いた決定を待つ unit を止める `task_ops::tree_plan::plan_hold_writes` の呼び出し元は、planner の採用
  （`crates/task-dispatch/src/dispatcher/tree_units.rs` の `apply_tree_plan_holds`）と、人の最初の計画（`crates/task-ops/src/execution.rs`
  の version 1 の経路）だけで、人・CoS の `PUT` による replan（version 2 以降）の経路からは呼ばれていない。
- 範囲外（この WU の範囲は `agent-docs/progress/2026-12-07-goal-loop-real-llm/` の 4 つだけ）なので直していない。提案に書く。

## 前の 2 回の試み（summary.json の prior_attempts に写す値。pilot-budget.json と facts の invocations から読んだ）
| 試み | 試行 | 状態 | 既知の USD | 欠測 | tokens（out / cache_read / cache_creation） |
|---|---|---|---|---|---|
| real-llm-aborted-20261208T1231Z | C11 new s1 | settled | 0.0003（invocations 0〜2、各 0.0001） | 無し | 15 / 300 / 60 |
| 同上 | C11 old.passive s1 | running のまま中断（運用者が止めた） | 不明 | facts が無い（試行の途中で中断） | 不明 |
| real-llm-stopped-20261208T1240Z | C11 new s1 | settled | 0.440565（pilot-budget.json の値。invocations の和 0.0003 + 0.1263192 + 0.1852457 + 0.1287002 = 0.4405651） | 無し | 10,991 / 401,908 / 100,111 |
| 同上 | C11 old.passive s1 | settled、`stopped_by: usd_missing` | 0.2942711（0.0003 + CoS chat run 0.2939711） | worker run 1 件（invocations[4]）の `cost_usd` が無い（`collect_usage=usd_missing:1`） | 7,860 / 397,193 / 92,130 |
- 既知の累計: 0.0003 + 0.440565 + 0.2942711 = 0.7351361 USD（承認の上限 60 USD に対する既知分）。欠測 2 件（中断した試行 1 件、
  費用の無い worker run 1 件）は 0 として足していない。runbook の既知の累計 0.440865 USD は old.passive s1 の既知分 0.2942711 を含まない
  （人の 13:56Z の補足と同じ。補足の約 0.7348 は old.passive s1 の stub の 0.0003 を含まない値）。
- stopped の `grade/pilot-gate.json` は `verdict: unknown`、`totals.usd: null`、`wall_secs: 408`、`gaps.usd_missing: 1`。

## 再開の条件
- 担当: 人（運用者）が runbook（[runbook.md](runbook.md)）の手順 1〜6 で 12 試行を流し、手順 7 のとおり決定 `real-llm-pilot-run` に答え、
  同じ答えを決定 `real-eval-pilot-output` にも入れる。
- 答えが `ran` か `stopped` なら、次の run が `--out` の raw を `raw/` に取り込み、目的のとおり評価する（`stopped` は途中までの raw を
  数値を変えずに書く）。上の表を `summary.json` の `prior_attempts` に写す。
- 答えが `not-run` なら、次の run は取り込まずに失敗として報告し、親の受け入れ条件 1 を未達として記録する。

## 検査（提出時の HEAD で実行）
- `sh scripts/dev/progress-index.sh --check` と範囲 check（`CELERIS_WU_SCOPE_PATHS`）の結果は報告に書く。
- WU の check 1〜4（summary.json・metrics-real-llm.json・negative.py --lh-raw・SHA256SUMS）は raw が無いので通らない（未実施の成果）。

## 未記入（raw が来るまで書けない）
- 反証された戦略・別の戦略の実行・grader の判定の出典・費用・時間・人手介入: 未計測。

## 提案
- 人・CoS の `PUT` による replan（`crates/task-ops/src/execution.rs` の version 2 以降の経路）でも `plan_hold_writes` を呼び、
  答えの無い `needs_decisions` を持つ leaf を `blocked(decision)` に戻す。試験は「worker の決定で `blocked(decision)` の leaf を
  `PUT` の replan で持ち越すと、決定が open の間は `ready` にならない」。今回は real-eval が決定を待たずに 2 回目の run を起こした。
