---
title: "goal-loop 3 reclose: 進捗と README を差し戻しの修正に合わせて直し、提出時の HEAD で検査する"
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 3 reclose: 進捗と README の直し

完了日: 2026-12-06

親 01M9297Q5X48W0KRTP7Q02MFMS の子 3 01M9297Q6M1VDC601S2WPFB1CV の差し戻しの修正（段 reclose の WU、段 fix の後）。基準は `$CELERIS_WU_BASE`。
変えたのは文書だけ（task の進捗・README・この file）。コードは変えていない。LLM 0（0 USD）。holdout v1 の tar は開いていない。

## 実装前 brief

1. 根本原因: 段 amend・fix が ADR の付記 2026-12-06 と `negative.py`・`patterns.py`・`holdout.py` を直したが、task の進捗と README は差し戻しの前の状態を書いていた（「`negative.py` は `verdict_ref` の sha256 しか見ない」、出典なしの判定でも met になる陽性対照の行、直した 2 項目が「未解決」に残る、ADR の項目が「提案」に残る、LoC が古い）。
2. 責務 owner: task の進捗 `agent-docs/progress/2026-12-05-goal-loop-eval.md` と `scripts/dev/goal-loop-eval/README.md`。
3. 既存の再利用先: 段 amend・fix の WU の進捗（adr-amend・verdict-judge・consumers）の内容、ADR の付記の表、`negative.py`・`holdout.py` の docstring。
4. 選択肢: 進捗に差し戻しの節を足し、各節を今の状態に書き換えた。WU の進捗の詳細は写さずにリンクした。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 進捗の古い記述（陽性対照の `goal_met=true` の行、「未解決」の 2 項目、「提案」の ADR の付記と import の項目、写しの残りの記述）、README の「`negative.py` は `verdict_ref` の sha256 しか見ない」。
7. 不変条件: 進捗と README の記述が今の実装と同じ結果を書く。提出時の HEAD で command を流して確かめた（下の証拠）。

## 変更

- `agent-docs/progress/2026-12-05-goal-loop-eval.md`
  - 「差し戻しと修正」の節を足した（review の不合格の理由と再現、advisory 2 件、段 amend・fix・reclose で直したこと）。計画の表に段 amend・fix・reclose の 4 WU を足した。
  - 負の試験の期待の文を付記 (1)(2) に合わせた。holdout の節に開封の後の `label-drift.json` と、v1 の label を開封時に今の規則で判定し直すことを書いた。
  - D3 の陽性対照の表を今の結果にした（review の再現 → `bundle_not_in_sources`、束と goal を合わせると `verdict_not_achieved`、出典なし → `verdict_rejected`）。
  - LoC を測り直した（下）。commit の件名を足した。「未解決」から直した 2 項目（`verdict_ref` の中身を見ない件・待ちの条件の重複）を消し、段 fix の WU に残った 3 項目を足した。「提案」から ADR に付記した項目を消した。
- `scripts/dev/goal-loop-eval/README.md`
  - import の向き（付記 (4)）、「負の試験の判定」の節（`goal_end reached` の 7 段の理由の表、束を `origin.sources` で渡すこと、人の中止・変更と T の後の継続の理由、`check-trace` の exit の意味）を足した。
  - `holdout.py open` の行と holdout の節に `label-drift.json`（欄・exit・v1 の label の扱い）を書いた。「sha256 しか見ない」の注を消した。

## LoC（`wc -l`、提出時の HEAD）

- production 0。評価の script 2,412 行（最初の提出から +148: `negative.py` +77・`holdout.py` +69・`patterns.py` +2）。試験 1,565 行（+212: `test_negative.py` +128・`test_holdout.py` +64・`test_patterns.py` +20）。
- この WU の差分は文書だけ（README 71 → 105 行、task の進捗、この file）。

## 証拠（提出時の HEAD で実行）

task の進捗の「証拠」の節と同じ command・結果。要点:

- 評価の試験一式 → exit 0（24・18・23・31・49、計 145 試験 OK）。
- `negative.py run --out $TMPDIR/neg.json` → exit 1、3 case とも `met=false reason=reached_without_verdict`、`negative-main.json` と `generated_at` を除いて一致。
- 陽性対照 → `goal_met=true reason=reached_with_verdict`。review の再現の写し → `goal_met=false reason=bundle_not_in_sources`、束と goal を合わせた写し → `verdict_not_achieved`、出典なしの写し → `verdict_rejected`。
- `holdout.py verify` → exit 0、`leak-check --root .` → exit 0、`patterns.py check-catalog` → exit 0。
- check-doc-links・check-adr-numbers・progress-index --check、test-affected・clippy・fmt の結果は task の進捗の「証拠」の節。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → `scripts/dev/goal-loop-eval/README.md` と `agent-docs/progress/2026-12-05-goal-loop-eval*` だけ。

## 未解決

- 無し（task 全体の未解決は task の進捗の「未解決」）。

## 提案

- 無し。
