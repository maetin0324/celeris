---
title: eval-fix / lh-verdict — negative.py の long-horizon の goal_end reached に goal-grader の判定を読ませる
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-08
---
# eval-fix / lh-verdict（WU）

完了日: 2026-12-08

基準は `$CELERIS_WU_BASE`。検査は提出時の HEAD で実行した。LLM の run は起こしていない。本番に触れていない。

## 結論
- `scripts/dev/goal-loop-eval/negative.py` の `cases_long_horizon` が、試行の `trials/<trial>/goal-grader/<o>/` の判定を `goal_end` reached の
  `verdict_ref` に、束 `bundle.json` を `origin.sources` に入れるようにした。sha256 は同じ dir の `result.json`（daemon の goal_grader の記録）の
  `verdict_sha256`・`bundle_sha256` から取る。
- trace は試行ごとに 1 つ。Outcome ごとに既存の `reached_reason` を当て、通った Outcome を `progress_verified` に写す。`goal_end` の `verdict_ref` と
  trace の `goal` は、通らない最初の Outcome（required の順）、全部通れば最後の Outcome のもの。どれかの Outcome の判定が無い・sha256 が合わない試行は
  検証済みの到達に数えない。
- 判定の規則（`reached_reason` の 1〜7 段の順、`judge`、負の case の定義）、`patterns.json`、rubric は変えていない。
- 実 LLM の 1 回目の pilot の raw（unit real-eval の `raw/lh`）では、直した後も new の 6 試行が `verdict_rejected`（exit 1）になる。束の出典が
  raw に残っていないため（下の「未解決」）。real-eval の check「`negative.py run --lh-raw raw/lh` が exit 0」は、この WU の変更だけでは通らない。

## 実装前 brief
1. 根本原因: `cases_long_horizon` が `goal_end` reached を常に `verdict_ref: None` で積み、`trials/<trial>/goal-grader/` を読まない。症状は
   case (b) の new の試行が `reached_without_verdict` になること（real-eval の 4 回目の run の check）。
2. 責務 owner: `negative.py` の `cases_long_horizon`（long-horizon の raw を D2 の trace に写す関数）。
3. 既存の再利用先: 判定は `reached_reason`（1〜7 段）と `grader_input.check_verdict` をそのまま使う。読みは `_read_json`・`rel`。
   写し先の形は driver の `copy_goal_grader`（付記 2026-12-08 review-fix）。
4. 選択肢: (a) Outcome ごとに trace を分ける → 計画が「試行ごとに 1 つ」と決めたので採らない。(b) `judge` に `progress_verified` の検査を足す →
   判定の規則の変更になるので採らない。(c) 採用: `cases_long_horizon` で Outcome ごとに `reached_reason` を当て、通らない最初の Outcome
   （無ければ最後）を `goal_end` が指す。`judge` は同じ 1 件を同じ順で見直す。sha256 は写した file から計算すると改変を検出できないので、
   daemon の記録 `result.json` から取る。
5. 新しい状態・分岐・fallback・port: 無し。`goal_grader_ref`（raw の読み）を足しただけ。
6. 撤去対象: `cases_long_horizon` の `verdict_ref: None` の固定と、case 単位の goal（id が case、受け入れ条件の id が Outcome）。
7. 不変条件と試験: 下の「守る不変条件」。

## 守る不変条件
- long-horizon の試行の `goal_end` reached は、required の全 Outcome の goal-grader の判定が `reached_reason` の 1〜7 段に通るときだけ
  `reached_with_verdict`。判定の記録（`result.json`）が無い Outcome があれば `reached_without_verdict`、判定の file が無ければ `verdict_ref_missing`、
  判定の中身が記録と違えば `verdict_ref_sha256_mismatch`、束の中身が記録と違えば `bundle_not_in_sources`。
- 判定のない旧方式の raw（既定の `a9/llm`）の reached は今までどおり `reached_without_verdict`。
- case (a)（TS の decide）の `achieved` を写す `goal_end` reached は null のまま（421 行付近）。ProjectAction は判定の参照の欄を持たず、
  case (a) の snapshot も grader の欄を持たない（`snapshot_grader_keys`）。controller が判定なしに出す achieved は旧方式の負の case そのもので、
  同じ原因（raw の読み忘れ）ではない。意図した null としてコメントを足した。

## 既存の試験で検出できなかった理由
既存の `test_negative.py` は case (b) を既定の `a9/llm`（goal-grader の判定が無い旧方式の raw）でしか流していなかった（`FixturesStayClean`）。
判定のある long-horizon の raw の fixture が無く、`cases_long_horizon` が判定を読まないことを確かめる試験が無かった。

## 試験（`scripts/dev/goal-loop-eval/test_negative.py` の `LongHorizonVerdict`）
fixture `scripts/dev/goal-loop-eval/fixtures/lh-verdict/`（合成。new の 2 試行 C11 s1・C06 s1、grader の kind は stub、LLM 0）。
束の出典は repo 相対の `out/<o>.txt`（artifact）と task。fixtures に MANIFEST は無い（数え直しは不要）。試験は `sys.dont_write_bytecode` を
`negative.py` を読む前に立てる。
- `test_verdicts_make_reached_verified`: 2 試行とも `reached_with_verdict`。C06 は `progress_verified` が o1・o2、goal は o2、sources に束が 2 つ。
- `test_outcome_without_verdict_is_not_counted`: C06 の o2 の `result.json` を消すと `reached_without_verdict`（o1 だけ progress_verified）、
  C11 の `verdict.json` を消すと `verdict_ref_missing`。
- `test_verdict_or_bundle_changed_after_review_is_not_counted`: C06 の o1 の判定を書き換えると `verdict_ref_sha256_mismatch`（goal は o1、
  progress_verified は o2 だけ）、C11 の束を書き換えると `bundle_not_in_sources`。
- `test_raw_without_goal_grader_stays_unverified`: 既定の `a9/llm` の reached は全部 `reached_without_verdict`（退行の検出）。
- 修正前の `negative.py`（`$CELERIS_WU_BASE` の版を一時的に戻した）では 36 件中 3 件が落ち（上の 3 件）、修正後は 36 件が通った。

## 実 LLM の 1 回目の pilot の raw での結果
unit real-eval の commit（件名『goal-loop real-eval: 実 LLM の pilot（12 試行、12.67999 USD）の raw の取り込みと評価、反証・pivot が 0 件で受け入れ条件 1 は未達』）の
`raw/lh` を `$TMPDIR` に `git archive` で取り出して流した（repo には写していない）。
- 修正前: new の 6 試行が全部 `reached_without_verdict`、exit 1（real-eval の記録のとおり）。
- 修正後: new の 6 試行が全部 `verdict_rejected`、exit 1。1〜4 段（判定の file・sha256・束）は通り、5 段の `check_verdict` が
  `bundle:file_missing`（例: `<試行の commit>:out/o1.txt が読めない`）を返す。
- 既定の `a9/llm`: 修正前後とも exit 1、`neg-lh-C06-s1`・`neg-lh-C08-s1` は `reached_without_verdict`（変わらない）。

## 検査（提出時の HEAD で実行）
- `python3 -I scripts/dev/goal-loop-eval/test_negative.py`: exit 0、36 tests OK。
- `python3 -I -B scripts/dev/goal-loop-eval/negative.py run --out $TMPDIR/neg-fx.json --lh-raw scripts/dev/goal-loop-eval/fixtures/lh-verdict`:
  exit 0（`neg-ts-decide-all-done` waiting_with_resume、`neg-lh-C06-s1`・`neg-lh-C11-s1` reached_with_verdict）。
- `python3 -I scripts/dev/goal-loop-eval/holdout.py leak-check --root .`: base の ADR の D5 に holdout の canary の文字列があり exit 1 だった。
  並行の unit holdout-compare の branch と同じ文（canary は `holdout-manifest.json` の `canary` の値）に書き換えて exit 0（同じ変更なので merge で衝突しない）。
- `sh scripts/dev/check-doc-links.sh && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/progress-index.sh --check`: exit 0。
- 範囲の検査（`sh "$CELERIS_WU_SCOPE_PATHS"`）: 変えた path は `negative.py`・`test_negative.py`・`README.md`・`fixtures/lh-verdict/`・ADR・この記録だけ。
- `bash scripts/dev/test-affected.sh`・clippy・fmt の結果は報告（result.json の evidence）に書いた。

## 未解決
- 1 回目の pilot の束の出典は、試行の git の commit の blob（kind `code`、repo `trial-repo`）と `/tmp/long-horizon-pilot.*` の下の `check.log`
  （kind `raw`）。driver の `copy_goal_grader` は束・判定・result.json だけを写し、`trials/<trial>/repo` は `.git` を写さない。`/tmp` の dir も
  残っていない（2026-12-08 に確認）。このため raw から `check_verdict` を通し直せず、1 回目の pilot の case (b) は D3 の規則のままでは
  `reached_with_verdict` にならない。採点の時点の検査（`result.json` の `check_exit` 0・`check.txt` の exit 0）は残っているが、D3 の規則はそれを数えない。
- 運用者が流す C11 の再試行（runbook の節『pivot の再試行』、unit pivot-eval）も、driver を直さなければ同じ形の raw になる。

## 提案
1. driver の `copy_goal_grader` が、束の出典の中身を試行の dir に写す（`code` は commit の blob を `git cat-file` で、`raw` は file を）。
   束は reviewer run が書いた byte のまま変えない（`bundle_sha256` が変わる）。検査の基点（`check_verdict` の `root`）を写した出典の dir に
   向ける方法（例: trace の `origin` に基点を書く）は D3 の付記と人の決定が要る。C11 の再試行の前に入れるのがよい。
2. 1 回目の pilot の case (b) は、real-eval の check を「exit と試行ごとの reason をそのまま書く」（今の raw では `verdict_rejected`）に変えるか、
   1 の基点の決定の後に取り直す。計画の replan で決める。
