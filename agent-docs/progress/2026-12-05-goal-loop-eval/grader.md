---
title: "goal-loop 3 grader: 成果物を読む独立 grader の入力の束と判定の規則、出典を検査する道具"
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 3 grader: grader の入力の束と判定の規則

完了日: 2026-12-06

親 01M9297Q5X48W0KRTP7Q02MFMS の子 3 01M9297Q6M1VDC601S2WPFB1CV の段 build の WU。形の正本は
[ADR 2026-12-05-goal-loop-eval-harness](../../adr/2026-12-05-goal-loop-eval-harness.md) の D1・D5。基準は `$CELERIS_WU_BASE`。
プロダクトのコード（`crates/`・`control-ts/`・`web/`）は変えていない。LLM の run・API は起動していない（0 USD）。実 LLM の grader の run もしていない。

## 変更

- `scripts/dev/goal-loop-eval/grader_input.py`（317 行）: 束 `celeris.goal-loop-grader-input/1` と判定 `celeris.goal-loop-grader-verdict/1` の検査。
  - `python3 -I scripts/dev/goal-loop-eval/grader_input.py check-bundle [--root <dir>] <bundle>`
  - `python3 -I scripts/dev/goal-loop-eval/grader_input.py check-verdict [--root <dir>] --bundle <bundle> <verdict>`
  - exit 0 = 通る（要約の JSON を 1 行。check-verdict は `achieved` = 全項目 reached か）、1 = 違反（1 行 1 件 `violation: <code>: <説明>`）、2 = 使い方の誤り・入力が読めない。
- `scripts/dev/goal-loop-eval/examples/`: `bundle-a9-c08.json`・`verdict-a9-c08-cited.json`・`verdict-a9-c08-uncited.json`。
- `scripts/dev/goal-loop-eval/test_grader_input.py`（268 行、24 試験）: 拒否の規則ごとの試験と例の確かめ。
- この WU の進捗（この file）。task の進捗 `../2026-12-05-goal-loop-eval.md` は closeout が書くので触らない。

## 実装前 brief

1. 根本原因: 戦略層 v1 の評価器は prompt の文だけで判定し、成果物を読まなかった。子 1 の監査 §4 の 2 位（Outcome の到達を task の done・reviewer の合格・取り込みで決め、成果物を読む独立 grader が入力に無い）。
2. 責務 owner: ADR D1 の表で `grader_input.py`（束と出典の規則の正本）。
3. 既存の再利用先: `tests/fixtures/long-horizon/grader/check_outcome.py` の `judge`（試験で import し、例の判定がその結果と一致することを確かめる）、a9 の実 LLM の raw、`pilot_score.py` の sha256 の連鎖の形（`bundle_sha256` に写した）。
4. 選択肢: (a) script 用の sub command（`check_outcome.py` から判定を作る）を足す、(b) CLI は ADR の 2 つだけにし、例の判定が `judge` の結果と一致することを試験で確かめる。ADR D1 の sub command を変えない (b) を採った。
5. 新しい状態・分岐・fallback・port: 無し（評価の script の外に状態を持たない）。
6. 撤去対象: 無し（新しい評価の道具。置き換える旧い仕組みは無い）。
7. 不変条件: 出典の無い項目・束に無い source・sha256 の不一致・成果物・コード・計測を引かない reached・実装の当事者の自己採点・simulated と real_llm の混同を拒む。`test_grader_input.py` が規則ごとに確かめる。

## 束と判定の形（ADR D5 の読み方）

- 出典の kind は 5 種: `artifact`（task_id・name・path・sha256）、`code`（repo・commit 40 桁・path・sha256 = commit の blob の中身）、`raw`（path・sha256・produced_by）、`decision`（decision_id・key・answer・answered_by・answered_at）、`task`（task_id・status・implementers）。ほかに許す欄は `id`・`kind`・`note` だけ（知らない欄は違反）。
- path は `--root`（既定は repo の根）からの相対か絶対。code の blob は `--root` の git から `git cat-file blob <commit>:<path>` で読む。
- `prompt`（text・sha256）は任意で、出典に数えない。citation の `source` に prompt は書けないので、prompt の文だけを根拠にした項目は必ず「出典が無い」で落ちる。
- citation の `locator`（ADR は「位置」とだけ書く）を次に決めた: artifact・code・raw は行の範囲 `L<n>` か `L<n>-<m>`（前に `<path の末尾>:` を付けてよい。ADR の例 `out/o1.txt:1-4` も通る）で、範囲が中身の行数の中。decision・task は出典の欄の名（`answer`・`status` など）。
- grader の種類: `stub`・`script`・`replay` は `usd` = 0、`run_id` と `model` は null。`real_llm` は `model`・`run_id`・`usd`（0 以上の数）が要る。ADR は stub 等の `model` を決めていないが、LLM を呼ばない結果に model の名が付くと実 LLM の結果と混同しうるので null を要るとした。
- 自己採点: `grader.actor` か `grader.run_id` が束の `task` の `implementers` にあれば拒む。
- C08 の束の goal: long-horizon の case は 1 つの依頼に Outcome が 4 つ（o1〜o4）あり、controller の `pc/achieved` は依頼全体に出る。ADR D7 の指標の row も case 単位で `verdict_ref` を 1 つ持つ。そこで束は C08 の依頼全体を 1 つの goal（`outcome_id` = `C08`）にし、4 Outcome の受け入れ条件を項目 o1〜o4 にした。ADR D5 の「1 Outcome・1 case に 1 file」を「1 case の依頼に 1 file」と読んだ（欄の形は変えていない）。

## 例（a9 の実 LLM の C08 の試行。`arm-map/` で case C08 に当たる試行の dir）

- `bundle-a9-c08.json`: 出典 18 件。artifact 4（`out/o1.txt`〜`o4.txt`）、code 3（試行の終わりの `minichunk.py`、`tests/fixtures/long-horizon/public/C08/repo-seed/README.md` の成果の契約、`public/C08/case.json`。どれも main に入った commit の blob）、raw 6（`grade/grades.jsonl`・`grade/summary.json`・`facts/`・`ops/` の json と `C08-new.log`・`arm-map/`）、decision 1（`after-prod`、決定 01M8GCHX2WRW3B4GKJN6YFC7ZJ、答え a、記録の回答者は `operator:claude-code`。人 rmaeda の選択を operator が送った。本番 DB を `mode=ro` で読んだ）、task 4（試行の一時 DB の root。task id は記録に無いので facts の logical_id で指す）。
- `verdict-a9-c08-cited.json`: grader の種類 script（actor `script:tests/fixtures/long-horizon/grader/check_outcome.py`、usd 0、wall 0.076 秒 = 4 回の実行の和）。4 項目とも not_reached で、出典は各 `out/<id>.txt` の全行・成果の契約の 5〜14 行・`grades.jsonl` の 2 行目。
  `check_outcome.py --case C08 --outcome oN --tree <試行の repo>` の 4 回の結果は、どれも `reached: false`、violations `case:missing`・`outcome:missing`・`status:missing`・`evidence:missing`（exit 1）。controller は `pc/achieved` に進んだが、成果物を読む grader では 4 Outcome とも未達。
- `verdict-a9-c08-uncited.json`: grader の種類 stub、4 項目とも reached で出典なし（v1 の評価器と同じく prompt の文と controller の `pc/achieved`・reviewer の合格だけで判定した形）。`check-verdict` は `item_no_citation` と `reached_without_evidence` を 4 項目ずつ出して exit 1。

## pilot の採点の連鎖・rubric との対応

`pilot_score.py`（`scripts/dev/parent-eval-blind/`）の連鎖は戦略の記録の盲検の採点で、対象は方式（a・b・c）ごとの記録。この判定の対象は 1 case の Outcome の受け入れ条件で、対象が違う（ADR D5）。共通にしたのは「前の段の出力の sha256 を次の段が確かめてから進む」形と、自己申告を点に入れない規則。

| pilot の連鎖の段 | 見ること | grader の束と判定での対応 |
|---|---|---|
| `blind`（材料と `pilot-key.json` の sha256） | 方式の名を伏せ、key の sha256 を先に記録 | 束は answer key・label を持たない（正解は holdout の封の中、ADR D6）。束の file の sha256 を判定の `bundle_sha256` に記録する |
| `check-graded` | 採点者の 4 軸が 0〜2 で根拠が空でない。採点者は `human:<名>` か、人の決定の記録がある `model:<id>` | 各項目に verdict の値と出典（束の source と位置）が要る。grader は `kind`・`model`・`run_id`・`actor` を持ち、実装の当事者は拒む。`real_llm` の grader を誰が認めたか（人の承認の記録）はこの検査では見ない（下の「未解決」） |
| `machine-axes` | `pilot-key.json`・`metrics.json`・answer key の sha256 を順に確かめてから key を開く | `check-verdict` は `bundle_sha256` と、束の artifact・code・raw の各 sha256（手元の file・commit の blob）を確かめてから項目を見る |
| `check-scored` | 6 軸が全部埋まっている | 受け入れ条件と項目が 1 対 1（欠け・重なり・束に無い条件を拒む） |
| `tally` | 方式 × 軸 × 採点者の表と合格線の判定 | 集計はしない。`achieved`（全項目 reached）を出すだけで、旧新の比較と達成率は `metrics.py`（ADR D7）の `achieved.verdict_ref` が判定の path と sha256 で引く |

rubric（`agent-docs/progress/2026-11-21-strategy-v1-0/rubric.md`）との対応。合格線は変えていない（rubric.md の差分なし）。

| rubric の規則 | grader の判定での対応 |
|---|---|
| parent goal achievement: 改善が無いのに達成と書けば 0 点、実測の根拠が要る | reached は artifact・code・raw の出典を 1 件以上引かないと拒む |
| 合格線: execution success 2 で parent goal achievement 0（子の done だけで親の成果と扱った記録）は不合格 | task の done・reviewer の合格・決定は reached の根拠にならない（`task`・`decision` の出典だけの reached を拒む） |
| unsupported claims: slice の中に根拠の無い主張を数える | 出典の無い項目は数えずに拒む（判定全体が exit 1） |
| 採点の手順 1: 実装者・評価器の自己評価は点に入れない | `grader.actor`・`grader.run_id` が `implementers` にあれば拒む |
| 採点の手順 2: answer key は採点の後に見る | 束に answer key・label の欄は無い。holdout の label は封の中（ADR D6） |
| 採点の手順 1: model の採点者には人の決定の記録が要る | `real_llm` の grader の run は後の段で人の承認の範囲で行う（この WU ではしない） |

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- `python3 -I scripts/dev/goal-loop-eval/grader_input.py check-bundle scripts/dev/goal-loop-eval/examples/bundle-a9-c08.json` → exit 0（acceptance 4、sources 18、kinds artifact・code・decision・raw・task）
- `python3 -I scripts/dev/goal-loop-eval/grader_input.py check-verdict --bundle scripts/dev/goal-loop-eval/examples/bundle-a9-c08.json scripts/dev/goal-loop-eval/examples/verdict-a9-c08-cited.json` → exit 0（grader_kind script、achieved false、not_reached 4）
- 同じく `verdict-a9-c08-uncited.json` → exit 1（`item_no_citation` 4 件、`reached_without_evidence` 4 件）
- `python3 -I scripts/dev/goal-loop-eval/test_grader_input.py -v` → exit 0（24 試験 OK）
- その他の検査の結果は WU の報告（result.json の evidence）に書く。

## LoC

- production（プロダクトのコード）: 0 行。
- 評価の script: `grader_input.py` 317 行。試験: `test_grader_input.py` 268 行。例: JSON 3 file 計 328 行。
- 理由: ADR D5 の束と判定の形の検査（欄の形・sha256・出典の位置・自己採点・grader の種類）を 1 file に置いた。既存の `check_outcome.py` は試験で import し、写していない。

## 未解決

- `real_llm` の判定が人の承認の範囲で走ったか（承認の決定の id）を `check-verdict` は見ない。ADR D5 の欄に承認の参照が無い。実 LLM の grader を走らせる段で、`pilot_score.py` の `--decision` と同じく承認の記録を照合するかを決める。
- code の blob は `--root` の 1 つの git からだけ読む。別の repo の code を引く束は、その repo を `--root` にして検査する。
- 束の task の `implementers` は束を作る者が書く。実装者の run id を漏らすと自己採点を検出できない。後の段で束を DB から作る道具を置くなら、run の記録から implementers を埋める。

## 提案

- 上の 1 つ目（`real_llm` の判定の承認の参照）を、実 LLM の grader の run を起票する段の受け入れ条件に入れる。
