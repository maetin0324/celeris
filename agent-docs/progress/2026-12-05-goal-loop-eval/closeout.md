---
title: "goal-loop 3 closeout: 進捗の仕上げ・README・D3 の陽性対照・提出時の HEAD の検査"
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 3 closeout

完了日: 2026-12-06

親 01M9297Q5X48W0KRTP7Q02MFMS の子 3 01M9297Q6M1VDC601S2WPFB1CV の段 close の WU。基準は `$CELERIS_WU_BASE`。
プロダクトのコードは変えていない。LLM の run・API は起動していない（0 USD）。本番の DB は `mode=ro` で計画の行を読んだだけ。holdout は開封していない。

## 変更

- task の進捗 [2026-12-05-goal-loop-eval.md](../2026-12-05-goal-loop-eval.md) を status done にし、置き場と使い方・負の試験の結果・失敗パターン・holdout・grader・指標・LoC・証拠・未解決・提案を書いた。
- `scripts/dev/goal-loop-eval/README.md`（使い方の要点）。
- `scripts/dev/goal-loop-eval/examples/positive/`（4 file・195 行）: ADR D3 が closeout に割り当てた陽性対照（合成）。`grader_input.py check-verdict` に通る判定を `verdict_ref` に持つ reached の trace が `negative.py` で met になることを確かめる。
  bench の答え（long-horizon の evidence の hash）を repo に書かないため、成果物は合成にし、判定は stub にした。
- ADR D2 が closeout に割り当てた `fixtures/tuning/` 19 件への `negative.py check-trace` を流した（exit 0）。

結果と証拠は task の進捗の「D3 の陽性対照」「D2: 調整用 fixture の形の確認」「証拠」の節に書いた。

## 未解決・提案

task の進捗の「未解決」「提案」の節に集めた。この WU で見つけたもの: `negative.py` は `verdict_ref` の sha256 だけを見るので、D5 に通らない判定を指しても met true になる。
holdout を使う後の評価の task で、`holdout.py` から `grader_input.py` の `check_verdict` を import して組で当てる検査を足すことを提案した。
