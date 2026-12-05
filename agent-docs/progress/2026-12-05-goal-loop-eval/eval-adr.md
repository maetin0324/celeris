---
title: "goal-loop 3 eval-adr: 評価の土台の契約を ADR に書く（trace・失敗パターン・grader の出典・holdout の封と開封・指標の欄）"
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: done
updated: 2026-12-05
completed: 2026-12-05
---
# goal-loop 3 eval-adr: 評価の土台の契約を ADR に書く

完了日: 2026-12-05

親 01M9297Q5X48W0KRTP7Q02MFMS の子 3 01M9297Q6M1VDC601S2WPFB1CV の段 design の WU。基準は `$CELERIS_WU_BASE`。

## 変更

- `agent-docs/adr/2026-12-05-goal-loop-eval-harness.md` を足した。決めたこと:
  - D1: 置き場 `scripts/dev/goal-loop-eval/`、5 module（`negative.py`・`patterns.py`・`grader_input.py`・`metrics.py`・`holdout.py`）はそれぞれ独立の CLI。共通の入口 file と共通の helper は作らない。
    段 build の 4 module は並列の branch で書かれるので互いを import しない。段 seal の `holdout.py` だけが `negative.py`・`patterns.py` を import する。既存の `check_outcome.py`・`r1_rule.py`・`r1_bench.py`・`replay.py`・`pilot_score.py` は import して使う。
  - D2: trace `celeris.goal-loop-trace/1` の event 14 種と必須の欄、本番の記録からの写し方。形の検査の正本は `negative.py check-trace`。
  - D3: Goal の終端は独立検証された達成か人の明示の中止・変更だけ。全 task 終端の後は replan か、理由・次の行動・再開条件つきの待ち。`negative.py run` の出力 `celeris.goal-loop-negative/1` と exit code。
  - D4: 目録 `celeris.goal-loop-failure-patterns/1` の書式と 6 種（stall-no-progress・refuted-retry・repeat-question・wait-after-answer・duplicate-create・over-limit）の期待・規則・既存の対応。
  - D5: 束 `celeris.goal-loop-grader-input/1`（artifact・code・raw・decision・task）と判定 `celeris.goal-loop-grader-verdict/1`。各項目に束の中の出典が要り、reached には artifact・code・raw の出典が要る。
  - D6: holdout の封（repo の外・sha256 を先に repo と task の comment に・canary・調整用と case id を重ねない）と開封（決定 `goal-loop-holdout-open` の人の回答 `open`）。v1 の `pilot-key.json`・long-horizon の `holdout.json` との対応表と残る弱さ。
  - D7: 指標 `celeris.goal-loop-metrics/1`（`simulated` と `real_llm` の欄を分ける、旧 `old-v1-closeout` と新 `new` を同じ case id で並べる）。
- task の進捗の骨組み `agent-docs/progress/2026-12-05-goal-loop-eval.md`（status running）を足した。
- 材料: 子 1 の `goal-loop-audit.md` §4・§6 と `artifacts/repro/`、本番 DB（`mode=ro`）の計画 `execution_plans` の各 leaf の目的（ADR の形を leaf の目的と合わせた）。

## 証拠（提出時の HEAD で実行）

- `sh scripts/dev/check-adr-numbers.sh` → exit 0（`ok (489 files)`）
- `sh scripts/dev/check-doc-links.sh` → exit 0（`ok`）
- `sh scripts/dev/progress-index.sh --check` → exit 0
- 計画の check（ADR の語 `goal-loop-trace/1`・`goal-loop-metrics/1`・`goal-loop-holdout-open`・`canary`・`sha256`・`real_llm`）→ exit 0
- `git diff --quiet $(git merge-base HEAD main) -- crates/ control-ts/ web/ docs/protocol/ docs/api/` → exit 0（プロダクトのコードの変更なし）
- 範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ 変更は ADR・task の進捗・この WU の進捗の 3 file だけ
- `bash scripts/dev/test-affected.sh` → exit 0（doc のみ。repo-health verdict=pass、new=0・worsened=0）
- `cargo fmt --all -- --check` → exit 0
- `cargo clippy --workspace -- -D warnings` → exit 0
- LLM の run・API は起動していない（0 USD）。本番の DB は `mode=ro` で計画の行を読んだだけ。

## 未解決

- 段 build の `patterns.py` は `negative.py` を import しないので、`fixtures/tuning/` の trace の全体の形は closeout が `negative.py check-trace` で確かめる（ADR D2）。
- `verdict_ref` つきの達成の陽性対照は、`negative.py` と `grader_input.py` が揃った後の closeout で確かめる（ADR D3）。

## 提案

- なし
