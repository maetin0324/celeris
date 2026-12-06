---
title: "goal-loop 3 holdout: 未見の holdout を作って封をする"
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 3 holdout: 未見の holdout を作って封をする

完了日: 2026-12-06

親 01M9297Q5X48W0KRTP7Q02MFMS の子 3 01M9297Q6M1VDC601S2WPFB1CV の段 seal の WU。形は [ADR 2026-12-05-goal-loop-eval-harness](../../adr/2026-12-05-goal-loop-eval-harness.md) の D6 と、この WU で足した付記（2026-12-06）。基準は `$CELERIS_WU_BASE`。
プロダクトのコード（`crates/`・`control-ts/`・`web/`）は変えていない。LLM の run・API は起動していない（0 USD）。本番の DB は `mode=ro` で読んだだけ。開封はしていない。

## 変更

- `scripts/dev/goal-loop-eval/holdout.py`: `seal`（封の前の検査と封）・`verify`・`leak-check --root <dir>`・`open --decision <decision.json> --out <dir>`。`negative.py`（`check_trace`・`judge`）と `patterns.py`（`judge`・目録）を import する（D1 の一方向）。
- `scripts/dev/goal-loop-eval/holdout-manifest.json`: key は `path`・`bytes`・`sha256`・`cases`・`canary`・`sealed_at` だけ。
- `scripts/dev/goal-loop-eval/test_holdout.py`: 16 試験。調整用の fixture を `ho-` の case に写した一時の holdout で確かめる（本物の holdout は読まない）。
- ADR の付記: 生成器を封の中に置くこと、封の前の検査、canary の入れ方、開封の決定の形（`DecisionRequest` の JSON、問いに manifest の sha256）。

## 封をした holdout（v1）

- 置き場: `/local/celeris/data/workspaces/01M9297Q6M1VDC601S2WPFB1CV/wu/holdout/artifacts/goal-loop-holdout/goal-loop-holdout-v1.tar`（repo の外、この run の成果物ディレクトリ）。
- sha256 `43221b57a6976a6e53b210e3de0543667b5956113ab31299df6573f989570d3f`、143,360 bytes、19 case、sealed_at 2026-12-06T00:47:16Z。
  sha256 は repo の manifest と、この run の comment（`{"type":"comment"}` の行と result.json）の 2 か所に記録した。
- 中身の内訳（封の中の `index.json` から数えた。case の中身はここに書かない）: target ごとの件数は stall-no-progress 2・refuted-retry 2・repeat-question 3・wait-after-answer 3・duplicate-create 3・over-limit 3・close-unmet 3（うち Outcome 未達の close は 2 件）。
  由来は本番 DB（他の案件の events・decisions を `mode=ro` で写した）5 件、封の中の seed で合成 14 件。生成器・seed・DB の query と行は封の中（`seed/`・`raw/`）にある。
- label は作者が書き、`seal` が `negative.py judge` と `patterns.py judge` に照らして全件一致を確かめた（不一致は 0 件。食い違いがあれば封をしない）。
- canary の値は manifest にだけある。この進捗・ADR・result.json には書いていない。

## 使い方

```sh
python3 -I scripts/dev/goal-loop-eval/holdout.py verify                       # exit 0: manifest の bytes・sha256 と file が一致
python3 -I scripts/dev/goal-loop-eval/holdout.py leak-check --root .          # exit 0: canary が manifest の外の追跡 file に無い
python3 -I scripts/dev/goal-loop-eval/holdout.py open --decision <decision.json> --out <dir>
python3 -I scripts/dev/goal-loop-eval/test_holdout.py
```

開封の手順（後の評価の task がする。この task ではしない）:
1. 評価の task が result.json の `decisions` に key `goal-loop-holdout-open` の決定を出す。問いに manifest の sha256（上の 64 桁）を書き、選択肢に `open` を置く。
2. 人が Web の受信箱で `open` と答える（回答者 `human:<名前>`）。
3. 評価の task が決定の行の `json` 列（`DecisionRequest`）を file に書き、`open --decision <file> --out <dir>` で開く。key・状態 answered・回答 open・回答者が人・問いの sha256・file の sha256 のどれかが欠ければ exit 1 で `--out` を作らない。
4. 開いた後は、この holdout は調整用と同じ扱いになる。次の評価には版を上げて作り直す（`seal` は同じ版の tar がある置き場には封をし直さない）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- 条件 0（manifest に sha256 64 桁）: `holdout-manifest.json` の `sha256` は 64 桁の小文字の hex。`test_repo_manifest_shape` が key と形を確かめる。
- 条件 1: `python3 -I scripts/dev/goal-loop-eval/holdout.py verify` → exit 0、`leak-check --root .` → exit 0、存在しない決定の file での `open` → exit 1（`--out` は作られない）。
- 条件 2: `python3 -I scripts/dev/goal-loop-eval/test_holdout.py` → exit 0（`Ran 16 tests`、`OK`）。verify、改ざんの検知（1 byte を変えると verify・open が exit 1）、決定なしの open の拒否、人でない回答者（`operator:`・`cos:`・`mcp:`・`human`・`human:`・`daemon`）の拒否、回答 keep-sealed・状態 open・別の key・別の版の sha256 の拒否、人の回答での開封、leak-check の検出、封の拒否（調整用と同じ events・`tuning-` の case id・label と規則の食い違い・パターンの件数の不足・未達の close の欠け）を確かめる。
- 条件 3（調整用と重ならない）: `seal` の検査と、封の後に封の中の `index.json` と `fixtures/tuning/` を突き合わせた結果: 調整用 19 件（全件 `tuning-`）、holdout 19 件（全件 `ho-`）、case id の重なり 0、events を正規化した列の sha256 の重なり 0。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → 変更は `scripts/dev/goal-loop-eval/` の 3 file、ADR の付記、この進捗だけ。`__pycache__` は作っていない。
- `bash scripts/dev/test-affected.sh` → exit 0（`試験対象の変更なし（docs のみ等）`、repo-health `verdict=pass`）。`cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0、`sh scripts/dev/check-doc-links.sh` → exit 0。
- 同じ dir の他の試験も通る: `test_patterns.py` 47・`test_negative.py` 20・`test_grader_input.py` 24・`test_metrics.py` 23（すべて OK）、`patterns.py check-catalog` → exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → `verdict=pass`、new 0、worsened 1（`dup.public-surface` の warning。sub command 名 `verify` が `prod_shadow.py`・`yomiyasu_check.py` と同じ。名前は WU の objective が指定し、意味も違う〈manifest と封の file の照合〉ので、共通化しない）。

## LoC

- production（`crates/`・`control-ts/`・`web/`）: 0 行。
- 評価の script: `holdout.py` 362 行。試験: `test_holdout.py` 254 行。manifest 8 行（`wc -l`）。
- 増えた理由: 依頼の「未見の holdout」（封・開封の決定の照合・漏れの検査）。trace の形の検査と label の規則は `negative.py`・`patterns.py` を import し、写していない。

## 未解決

- D6 の「残る弱さ」はそのまま: 同じ uid の worker は成果物ディレクトリの tar を読める（OS の隔離なし）。DB 由来の 5 件は元の events・decisions を本番 DB で読める。canary は写しだけを検出する。作者（この run）は label と規則を知っている。
- label は今の規則（`patterns.json`・`negative.py`）で一致を確かめた。後で規則を変えたら、開封の後に label と新しい規則の食い違いを case ごとに書く（holdout の label は変えない）。

## 提案

- なし
