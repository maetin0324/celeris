---
title: "goal-loop 3 adr-amend: ADR 2026-12-05-goal-loop-eval-harness に付記 2026-12-06 を足す（D3 (a) の判定の手順と実装のずれ）"
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 3 adr-amend: ADR に付記 2026-12-06 を足す

完了日: 2026-12-06

親 01M9297Q5X48W0KRTP7Q02MFMS の子 3 01M9297Q6M1VDC601S2WPFB1CV の差し戻しの修正（段 amend の WU）。基準は `$CELERIS_WU_BASE`。コードは変えていない。LLM 0。holdout v1 の tar は開いていない。

## 変更

`agent-docs/adr/2026-12-05-goal-loop-eval-harness.md` の末尾に「## 付記 2026-12-06（review の差し戻し）」を足した（追記だけ。本文の 300 行は変えていない）。書いたこと:

- (1) D3 (a) の判定の手順。`goal_end reached` を 7 段の順に見る表（`reached_without_verdict` → `verdict_ref_missing` → `verdict_ref_sha256_mismatch` → `bundle_not_in_sources` → `verdict_rejected` → `verdict_not_achieved` → `goal_mismatch`、全部通れば `reached_with_verdict`）。
  束の置き場は `origin.sources` で渡し、D2 の形は変えない。本文 D3 (a) の 3 条件と手順の対応。
- (2) D3 の T は「開いた task の集合を空にした最後の `task_terminal` の seq」。待ちは T の後だけ、`cause` が `human` の起票は継続に数えない。判定の理由（`continued_after_terminal`・`waiting_with_resume`・`wait_missing_fields`・`no_continuation_after_terminal`・`not_all_terminal`）。
- (3) D2 の set と接頭辞の表（`replay-`・`research-`・`lh-` を足した）。
- (4) D1 の import の向きの表（`negative.py` → `grader_input.py`、`patterns.py` → `negative.py`、`holdout.py` → `negative.py`・`patterns.py`）。逆向きと表に無い組を禁止。
- (5) D6: 決定の JSON は `DecisionRequest`。`open` の照合（`key`・`status`・`answer.option`・`answer.by`・`question` の manifest の sha256）。独立の label は `target` だけで、`negative_met`・`patterns` は規則から導いた値。
  holdout v1 は開封の時に今の規則で判定し直し、差分を `--out` の中の `label-drift.json` に書く。評価は今の規則の判定を使う。`seal` の sub command。
- (6) D7: `metrics.py` の欄（`basis`・`<欄>_reason`・`sources[].id`・`variant`・`extras`・`note`・`excluded`）、`human_interventions` の null と理由、`baseline --out <file>`。

欄の名前は、今の `negative.py`（`judge`・`SET_PREFIX`・`CONTINUE_CAUSES`）、`holdout.py`（`decision_problems`・`label_problems`・`CLOSE_TARGET`）、
`metrics.py`（`ROW_KEYS`・`EXCLUDED_KEYS`・`row_problems`・`problems`）、`grader_input.py`（`check_verdict`）、`crates/task-core/src/lib.rs`（`is_human_principal`）を読んで合わせた。

## 証拠（提出時の HEAD で実行）

- 本文が変わっていないこと: 付記の前の ADR を `$TMPDIR` に写し、`diff <(head -n 300 <ADR>) <写し>` → 差分 0。`git diff --numstat "$CELERIS_WU_BASE" -- <ADR>` → 追加 101 行・削除 0 行。
- `sh scripts/dev/check-doc-links.sh` → exit 0。
- `sh scripts/dev/check-adr-numbers.sh` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0。
- 範囲: `git diff --name-only "$CELERIS_WU_BASE"` は ADR と この進捗 file の 2 件だけ。
- test-affected・clippy・fmt は変更が文書だけなので WU では走らせていない（コードの変更 0。repo の check は統合で流れる）。

## 未解決

- (1)(4)(5) のコード（`negative.py` の `judge` の 4〜7、`patterns.py` の待ちの条件の import、`holdout.py open` の `label-drift.json`）は段 fix（WU verdict-judge・consumers）が書く。それまで本文の付記とコードはずれる。
- `label-drift.json` の中の欄の名前は付記で決めていない（case id・違う欄・label の値・今の判定の値を持つことだけを決めた）。段 fix の consumers が決め、README に書く。

## 提案

- 無し。
