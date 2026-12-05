---
title: goal-loop 子 3 評価の土台（負の試験・失敗パターン・封をした holdout・成果物を読む独立 grader の入力・指標の記録、LLM 0）
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: running
updated: 2026-12-05
---
# goal-loop 子 3 評価の土台

親 01M9297Q5X48W0KRTP7Q02MFMS（戦略実行基盤の実用化）の子 3。子 1 01M9297Q66MS329DFNS1R0QBN4 の監査 `goal-loop-audit.md` の §4・§6 と再現の raw を入力にする。
形の正本は [ADR 2026-12-05-goal-loop-eval-harness](../adr/2026-12-05-goal-loop-eval-harness.md)。この task はプロダクトのコード（`crates/`・`control-ts/`・`web/`）を変えず、LLM の run を起動しない（0 USD）。

## 計画（WorkUnit と状態）

| 段 | WU | 担当の成果 | 状態 |
|---|---|---|---|
| design | eval-adr | ADR（D1 置き場と module・D2 trace・D3 負の試験の期待・D4 失敗パターン・D5 grader の入力・D6 holdout・D7 指標）、この進捗の骨組み | done（[eval-adr](2026-12-05-goal-loop-eval/eval-adr.md)） |
| build | neg-close | `scripts/dev/goal-loop-eval/negative.py`、`negative-main.json` | 未着手 |
| build | patterns | `patterns.json`・`patterns.py`・`fixtures/tuning/` | 未着手 |
| build | grader | `grader_input.py`・`examples/` | 未着手 |
| build | metrics | `metrics.py`・`examples/metrics-baseline.json` | 未着手 |
| seal | holdout | `holdout.py`・`holdout-manifest.json`、封の中身は repo の外 | 未着手 |
| close | closeout | この進捗の仕上げ、README、提出時の HEAD の検査 | 未着手 |

## 置き場と使い方

（closeout が書く。各 CLI の呼び方は ADR の D1 の表）

## 負の試験の今の main の結果

（neg-close と closeout が書く。期待は ADR の D3。今の main では exit 1 の見込み）

## 失敗パターン

（patterns と closeout が書く。ADR の D4 の 6 種以上）

## holdout

（holdout と closeout が書く。sha256 は 64 桁で書く。canary の値はここに書かない）

## grader の入力と規則・指標の形

（grader・metrics と closeout が書く。ADR の D5・D7）

## LoC

- production: 0 行の見込み（プロダクトのコードを変えない）。評価の script と試験の行数は closeout が `wc -l` で書く。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

（closeout が書く）

## 未解決

- holdout の封の弱さ（同じ uid の読み取り、本番 DB から写した case の元の記録、canary は写しだけを検出）は ADR の D6 に書いた。対策は未定。

## 提案
