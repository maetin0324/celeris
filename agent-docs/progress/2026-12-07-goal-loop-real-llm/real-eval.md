---
title: real-llm-loop / real-eval — 実 LLM の raw の取り込みと評価
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: blocked
updated: 2026-12-08
---
# real-llm-loop / real-eval（WU）

## 結論（2026-12-08 12:20Z 時点、attempt 1）
- 実 LLM の pilot の出力 `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm` は無い（`ls` で
  `No such file or directory`）。別の置き場（`$HOME/scratch/goal-loop-real-llm`、task の workspace の下の `pilot-budget.json`）にも無い。
  取り込み・case (b) の取り直し・`summary.json`・`metrics-real-llm.json` は作っていない。LLM の run は起こしていない。
- runbook の手順 7 と ADR 2026-12-07-goal-loop-real-llm-loop D7 は、real-eval の前に決定 `real-llm-pilot-run`（`needed_before: ["real-eval"]`、
  選択肢 `ran`・`stopped`・`not-run`）に人が答えることを前提にしている。この決定は DB に無い（`decisions` 表の `key` を読んだ。
  あったのは `item5-real-llm` だけ）。unit pilot-loop は計画に real-eval が無く `needed_before` で指せなかったので出さず、
  `pilot-loop.md` の「提案」に残しただけだった。段 build の後の人の確認（2026-12-08 12:17Z「次の工程へ進める」）は、
  pilot を流すかをこの決定で別に答えるとしている。
- そこで real-eval の run（attempt 1）が決定 `real-llm-pilot-run`（`needed_before: ["self"]`）を出し、答えが出るまでこの WU を止めた。
- 承認は有効: `python3 -I scripts/dev/long-horizon-pilot/pilot_gate.py check-approval --approval agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json --cases C11,C06,C10 --arms new,old.passive`
  → exit 0、`"ok": true`、`max_usd` 60、`max_wall_secs` 86400、`expires_at` `2027-01-31T14:59:59Z`。

## 再開の条件
- 担当: 人（運用者）が runbook（[runbook.md](runbook.md)）の手順 1〜6 で pilot を流し、手順 7 のとおり決定 `real-llm-pilot-run` に答える。
- 答えが `ran` か `stopped` なら、次の run が `--out` の raw を取り込み、目的のとおり評価する（`stopped` は途中までの raw を数値を変えずに書く）。
- 答えが `not-run` なら、次の run は取り込まずに失敗として報告し、親の受け入れ条件 1 を未達として記録する。

## 未記入（raw が来るまで書けない）
- 反証された戦略・別の戦略の実行・grader の判定の出典・費用・時間・人手介入: 未計測。
