---
title: "goal-loop 3 consumers: patterns.py の待ちの条件を negative.py に寄せ、holdout open が今の規則との label の差分を書く"
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 3 consumers: 待ちの条件の重複の除去と holdout の label の差分

完了日: 2026-12-06

親 01M9297Q5X48W0KRTP7Q02MFMS の子 3 01M9297Q6M1VDC601S2WPFB1CV の差し戻しの修正（段 fix の WU、verdict-judge の後）。基準は `$CELERIS_WU_BASE`。
ADR 2026-12-05-goal-loop-eval-harness の付記 2026-12-06 の (4)(5) を実装した。プロダクトのコードは変えていない。LLM 0（0 USD）。holdout v1 の tar は開いていない。

## 実装前 brief

1. 根本原因: (a) stall の規則（`patterns.py` の `stall_no_progress`）は、D3 の「理由・次の行動・再開条件の揃った解けていない待ち」の条件式を自分で書いていた。ADR D1 が段 build の module 同士の import を禁じたため、`negative.py` の式を写していた（review の advisory の duplicate_implementation）。
   (b) holdout v1 の label（`negative_met`・`patterns`）は、付記の前の `negative.py` の `judge`（判定の中身を読まない）で作った。開封しても、今の規則との違いを示す経路が無かった。
2. 責務 owner: 待ちの条件の正本は `negative.py` の `is_open_wait_with_resume`（verdict-judge が置いた）。label と今の規則の照合は開封を受け持つ `holdout.py` の `open`。
3. 既存の再利用先: `negative.is_open_wait_with_resume`・`negative.check_trace`・`negative.judge`・`patterns.judge`。`holdout.py` が既に `__file__` からの path で読んでいる `negative`・`patterns` をそのまま使う。試験の合成の封は `holdout.tar_bytes`（seal と同じ決定的な tar）と、`test_holdout.py` の `CLOSE_UNMET`・`label`・`decision` を使う。
4. 選択肢: (a) は、`patterns.py` から `negative.py` を読む案（付記 (4) の表）を採った。`negative.py` 側に patterns 用の欄の検査を足す案は、`negative.py` → `patterns.py` の逆向きの知識を持たせるので採らない。
   (b) は、seal の時の label を正にして今の規則を採点し直す案もあるが、付記 (5) が禁じている。open は今の判定と label の違いを書くだけにした。
5. 新しい状態・分岐・fallback・port: 新しい出力の file `label-drift.json`（schema `celeris.goal-loop-holdout-drift/1`。付記 (5) が定めた）。新しい関数は `patterns.open_wait_with_resume`（KeyError を判定不能に写す薄い包み）、`holdout.label_drift`・`case_drift`・`drift_item`。fallback・切替の flag は無し。
6. 撤去対象: `patterns.py` の stall の規則の中の待ちの条件式、それだけが使っていた `OPEN_WAIT` と `filled`。
7. 不変条件: 下の「守る不変条件」。

## 変更

- `scripts/dev/goal-loop-eval/patterns.py`
  - `negative.py` を `__file__` からの path で読む（`negative = load("goal_loop_negative", NEGATIVE)`。付記 (4) の `patterns.py` → `negative.py`。`negative.py` は `patterns.py`・`holdout.py` を読まない。grep で確認）。
  - `open_wait_with_resume(e)`: `negative.is_open_wait_with_resume(e)` を呼び、KeyError（欄の名）を `Undecidable` に写す。欄が無いときの判定不能（`judge` の exit 2）は変更の前と同じ。
  - `stall_no_progress` の応答の条件を `kind in ("replan", "decision_requested") or open_wait_with_resume(e)` にした。条件式の写しと `OPEN_WAIT`・`filled` を消した。docstring に import の向きを書いた。
- `scripts/dev/goal-loop-eval/holdout.py`
  - `open` は、決定の照合と tar の展開（変更の前と同じ）の後に `label_drift(out, manifest)` を呼び、`<--out>/label-drift.json` を書く。
  - `label_drift` は seal と同じ配置（`cases/<case_id>.json`・`labels.json`）を読み、case ごとに `case_drift` を当てる。出力の欄は `schema`・`holdout_sha256`・`catalog_sha256`・`judged_by`・`cases`・`drift`。
  - `drift` の各要素は `{case_id, field, label, current, reason}`。`field` は `negative_met` か `patterns.<パターン id>`、`label` は labels.json の値、`current` は今の判定（`negative.judge` の `met`、`patterns.judge` の `violated`）、`reason` は今の判定の理由（`negative.judge` の `reason`、`patterns.judge` の `detail`）。
    今の規則で判定できない case（trace の形の違反、判定不能のパターン、目録に無いパターン、形の崩れた束で `judge` が例外を上げる）は `current: null` と理由を書く。
  - 差分があっても `open` の exit は 0。stdout に差分の件数を書く。`labels.json` が無い・読めないときは exit 1（展開した中身は残る）。docstring に書いた。
- `scripts/dev/goal-loop-eval/test_patterns.py`: 47 → 49 試験。
- `scripts/dev/goal-loop-eval/test_holdout.py`: 16 → 18 試験。

## 守る不変条件と、既存の試験で検出できなかった理由

- 不変条件 1: D3 の待ちの条件は `negative.is_open_wait_with_resume` の 1 か所にあり、stall の規則はそれを使う。欄が無ければ判定不能で、黙って合格にしない。
  試験: `StallNoProgress.test_wait_condition_is_the_one_in_negative_py`（`negative` の関数を差し替えると stall の判定が変わる）、`test_wait_missing_a_field_is_undecidable`（`state`・`reason`・`next_action`・`resume_when` のどれが欠けても `Undecidable`）。
  check: `! grep -n '"reason", "next_action", "resume_when"' patterns.py` が通る。
  既存の試験で検出できなかった理由: 既存の `test_wait_needs_reason_next_action_and_resume_condition` は待ちの判定の結果だけを見るので、条件が 2 か所にあっても通る。wait の欄の欠けの試験は stall の規則に無かった（`test_missing_field_is_undecidable_exit_2` は `decision_requested` の `question_key` の欠けだけを見る）。
- 不変条件 2: `open` は今の規則と違う label の case を `label-drift.json` に書き、差分があっても exit 0。label が今の規則と合う case は書かない。seal を通した封では差分は 0。
  試験: `OpenLabelDrift.test_open_reports_label_drift`（seal を通さず `tar_bytes` で作った合成の封。sha256 だけ合う判定を指す reached の trace に label `negative_met: true` を付けた case と、label が合う対照の case を入れる。人の回答の決定で open すると exit 0、drift は前の case の `negative_met`・label true・current false・`bundle_not_in_sources` の 1 件だけ）、
  `test_pattern_label_drift_names_the_pattern`（パターンの label を反転すると `patterns.stall-no-progress` の 1 件）、`SealedCase.test_open_with_human_answer_extracts`（seal を通した 20 case の封の open で drift が空）。
  既存の試験で検出できなかった理由: 変更の前の `open` は展開だけで label を読まなかった。seal は label を規則に照らすので、seal を通した封だけを使う既存の試験では、前の規則で作った label を作れなかった。

## 試験の変更

- 足した試験 4 件（`test_patterns.py` 2 件、`test_holdout.py` 2 件）。`test_open_with_human_answer_extracts` に drift の期待（schema・sha256・case 数・差分 0）を足した。消した試験・弱めた期待は無い。

## 証拠（提出時の HEAD で実行）

- `for f in scripts/dev/goal-loop-eval/test_*.py; do python3 -I "$f" || exit 1; done` → exit 0（test_grader_input 24、test_holdout 18、test_metrics 23、test_negative 31、test_patterns 49、全部 OK）。
- `cd scripts/dev/goal-loop-eval && ! grep -n '"reason", "next_action", "resume_when"' patterns.py` → exit 0。
- `python3 -I scripts/dev/goal-loop-eval/patterns.py check-catalog` → exit 0（6 種、fixture 19 件の判定、問題 0 件）。
- `python3 -I scripts/dev/goal-loop-eval/holdout.py verify` → exit 0（sha256 43221b57a6976a6e53b210e3de0543667b5956113ab31299df6573f989570d3f が封の file と一致）。`holdout.py leak-check --root .` → exit 0。
- `git diff --quiet $(git merge-base HEAD main) -- crates/ control-ts/ web/ docs/protocol/ docs/api/` → exit 0（プロダクトのコードの差分 0）。
- `git diff --quiet "$CELERIS_WU_BASE" -- scripts/dev/goal-loop-eval/holdout-manifest.json scripts/dev/goal-loop-eval/patterns.json scripts/dev/goal-loop-eval/fixtures/tuning/` → exit 0。
- 範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ 範囲外の path 0。
- test-affected・clippy・fmt: 変更は `scripts/dev/goal-loop-eval/` と進捗だけで、test-affected の対象（cargo・web・control-ts）に入らない。repo の check は統合で流れる。

## LoC（`git diff --numstat "$CELERIS_WU_BASE"`、この進捗 file を除く）

- 評価の script `patterns.py`: +12 −10（写しの条件式・`OPEN_WAIT`・`filled` を消し、`negative` の読み込みと薄い包みを足した）。
- 評価の script `holdout.py`: +70 −1（`label_drift`・`case_drift`・`drift_item`、open の後段、docstring）。
- 試験 `test_patterns.py` +20 −0、`test_holdout.py` +65 −1。プロダクトのコード 0。

## 未解決

- stall の規則は `progress_verified` の `verdict_ref` の中身を見ない（file の有無も sha256 も確かめず、event があれば進捗に数える）。この WU では直さない。理由:
  1. ADR D3・D4 と付記は「検証済みの進捗」の判定を定めていない。`negative.reached_reason` は全項目 `reached` と goal の一致を求める Goal の終端の条件で、部分の進捗（一部の項目の reached）には合わない。流用すると進捗のほとんどが数えられなくなる。
  2. 調整用の `fixtures/tuning/tuning-stall-01.json` の `progress_verified` は仮の参照（`verdicts/o1.json`、sha256 0000000000000000000000000000000000000000000000000000000000000001）を指す。中身を見る規則にすると、この fixture の判定が変わる。この WU は `fixtures/tuning/`・`patterns.json` を変えない。
  3. 封をした holdout v1 の `patterns` の label も、今の規則（中身を見ない）で作った。規則を変えると全 case の stall の label が差分になりうる。
  影響: 偽の `progress_verified` を持つ trace は、stall の規則で連続の数え直しを受ける（違反を見逃す方向）。D3 の Goal の終端の判定（`negative.py`）は付記 (1) で中身を読むので、負の試験の合否には影響しない。
- `scripts/dev/goal-loop-eval/README.md` の記述（`negative.py` は sha256 しか見ない、等）と、`open` が `label-drift.json` を書くことの説明は、段 reclose が直す。
- 実行時に作られる `scripts/dev/goal-loop-eval/__pycache__/`（`test_negative.py`・`test_grader_input.py`・`test_metrics.py` が `sys.dont_write_bytecode` を置かないため）は `.gitignore` の対象で追跡されない。この WU では変えていない。

## 提案

- 「検証済みの進捗」の判定（例: `progress_verified` の判定が `check_verdict` に通り、前の判定に無い `reached` の項目が 1 つ以上ある）を ADR に付記し、`negative.py` に関数を置いて `patterns.py` の stall の規則から使う。調整用の fixture と holdout の版を上げる task として起票する。
