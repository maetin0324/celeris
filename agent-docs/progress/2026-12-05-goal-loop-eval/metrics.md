---
title: "goal-loop 3 metrics: 指標の記録 celeris.goal-loop-metrics/1 の検査・旧新の比較と、旧方式の基準の記録"
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 3 metrics: 指標の記録の形と旧方式の基準

完了日: 2026-12-06

親 01M9297Q5X48W0KRTP7Q02MFMS の子 3 01M9297Q6M1VDC601S2WPFB1CV の段 build の WU。基準は `$CELERIS_WU_BASE`。
形の正本は [ADR 2026-12-05-goal-loop-eval-harness](../../adr/2026-12-05-goal-loop-eval-harness.md) の D7。
LLM の run・API は起動していない（0 USD）。本番の DB は読んでいない。プロダクトのコード（`crates/`・`control-ts/`・`web/`）は変えていない。

## 変更

- `scripts/dev/goal-loop-eval/metrics.py`（537 行、標準 library だけ）:
  - `check <file>`: 形・欄の分離・出典を確かめ、違反を 1 行 1 件で出して exit 1。読めない入力は exit 2。
    拒むもの: simulated の row の `llm_usd` が 0 でない（null も不可）・`run_ids` がある・`grader_kind` が `stub`・`script`・`replay` 以外（`real_llm` を含む）、
    real_llm の row の `run_ids` が無い・run id（26 字の ULID）の形でない・`grader_kind` が `real_llm` でない、
    値が null で `<欄>_reason` が無い、値に `basis`（出典の id と locator）が無い・`sources` に無い id を指す、
    `sources` が無い・sha256 が 64 桁でない・手元の file の中身と合わない、`achieved.value` が true で `verdict_ref` が無い、
    `false_positive.count` > 分母、set・arm が D7 の値でない、同じ (set, case_id, arm, variant) の row の重複。
  - `compare <file> --section simulated|real_llm`: 先に check を当て（違反があれば exit 1）、1 つの欄の中で同じ (set, case_id) の
    `old-v1-closeout` と `new` を並べる。片方しか無い case は「未比較」と出す。欄をまたいで集計しない。
  - `baseline --out <file>`: 既存の raw から旧方式の基準の記録を作る（下の「基準の記録」）。D1 の表に無い sub command（下の「提案」）。
- `scripts/dev/goal-loop-eval/examples/metrics-baseline.json`: `baseline` の出力。simulated 13 row（除外 31）、real_llm 8 row（除外 4）。新方式の row は無い。
- `scripts/dev/goal-loop-eval/test_metrics.py`（192 行、23 件）: 守る不変条件は「simulated と real_llm を混ぜない・値に出典か null の理由がある」。
  simulated に LLM 費用のある row・費用 null の row・run id のある row・`grader_kind: real_llm` の row を置いた記録と、real_llm に run id の無い row を置いた記録を check が exit 1 で拒むことを確かめる。
  基準の記録が check を通ること、raw から作り直すと同じ中身（`generated_at` を除く）になること、long-horizon の 44 trial が全部 row か除外に入ることも確かめる。
  既存の試験は無い（metrics.py はこの WU で足した）。

### D7 の row に足した欄（値ごとの出典を検査するため）

- `basis`: 値のある指標の欄（`false_positive`・`pivot`・`achieved`・`wall_secs`・`llm_usd`・`human_interventions`）ごとに `{source: <sources の id>, locator: <元の記録の中の場所>}`。
- `<欄>_reason`: 指標の欄が null のときの理由。D7 は `wall_secs`・`llm_usd` だけに理由を求めるが、他の欄も同じ規則にした（`pivot`・`false_positive`・`human_interventions` も記録に無ければ null と理由）。
- `sources` の要素に `id` を足した（`basis` から指す）。
- `variant`（同じ case・腕の別の方式や繰り返し。v1 の pilot の方式 b・c と iter-1・iter-2）、`extras`（D7 の欄の外の値。各々に source と locator）、`note`。
- 欄（section）の `excluded`: row にできない記録と理由・出典（`case_id`・`set`・`label`・`reason`・`sources`）。

## 基準の記録（old-v1-closeout）

| 欄 | case | 元の raw | 値の要点 |
|---|---|---|---|
| simulated（script） | `replay-arch-v4`（12 slice） | `2026-11-27-strategy-v1/r1-result.json`、`2026-11-21-strategy-v1-0/replay/answer_key.json` | 今の main の TS の決定器の R1（K = 3）。誤検知 2/5、pivot 正 0・誤 0・逃し 2（D-done・E-done。R1 は人に聞くだけで pivot を出さない）、LLM 0 USD |
| simulated（script） | `research-case`（7 slice） | `r1-result.json`、`2026-11-21-strategy-v1-0/research/research-case.md` | 誤検知 3/5、pivot は answer key の JSON が無いので null と理由 |
| simulated（replay・stub） | `lh-replay-C01-s1`〜`lh-replay-C10-s1`、`lh-stub-C08-s1` | `2026-11-27-strategy-v1/r1-bench.json`、long-horizon の `grades.jsonl` と facts | long-horizon の腕 new（project controller）11 trial。達成は check_outcome の採点の `case_reached`（11 件とも true、`verdict_ref` は grades.jsonl）、誤検知は R1 の判定から除外（時刻が facts に無い）で null、人手介入は required + avoidable |
| simulated の除外 | long-horizon の腕 ctl.null・old.passive・old.proactive の 31 trial | `r1-bench.json`、`grades.jsonl` | v1 の closeout の流れ（腕 new）でないので old・new のどちらにも当たらない |
| real_llm | `replay-arch-v4-p3`・`research-case-p3`（pilot の 3 点ずつ） | 子 8 01M7XQA74FP70G3T3KSTP02S0W の artifacts の `pilot-metrics/metrics.json`・`pilot-runs/<iter>/<case>/<点>/<方式>/run.json`・`pilot-tally.json` | v1 の評価器の方式 b・c × iter-1・iter-2 の 8 row。run id は run.json から 3 件ずつ。LLM 費用の和 8.300331 USD（metrics.json の `usage.usd` 8.300332 と丸めの差だけ）。rubric の点（tally の a 5・b 10・c 11）は `extras` |
| real_llm の除外 | `lh-llm-C06-s1`・`lh-llm-C08-s1`（a9 の実 LLM） | a9/llm の facts・ops・grades | run id が記録に無い（facts・ops は試行 id と一時 DB の project id だけ、一時 DB は残っていない）。controller は `pc/achieved`、採点は 2 件とも未達、費用は cos の usage が null で不明 |
| real_llm の除外 | v1 の pilot の方式 a | `pilot-metrics/metrics.json` | 評価器を起動しない（run_id null、llm_runs 0） |

- 時間（`wall_secs`）は a9 の stub の 1 trial（46 秒）だけが記録にある。他は記録に無く、null と理由。
- 達成（`achieved`）は D5 の判定の形（`celeris.goal-loop-grader-verdict/1`）にまだ写していない。long-horizon は check_outcome の採点の行を `verdict_ref` にした（`basis` の locator に書いた）。replay・研究ケース・pilot は Outcome の採点が無いので null と理由。

## 使い方

```sh
python3 -I scripts/dev/goal-loop-eval/metrics.py check scripts/dev/goal-loop-eval/examples/metrics-baseline.json
python3 -I scripts/dev/goal-loop-eval/metrics.py compare scripts/dev/goal-loop-eval/examples/metrics-baseline.json --section simulated
python3 -I scripts/dev/goal-loop-eval/metrics.py compare scripts/dev/goal-loop-eval/examples/metrics-baseline.json --section real_llm
python3 -I scripts/dev/goal-loop-eval/metrics.py baseline --out scripts/dev/goal-loop-eval/examples/metrics-baseline.json
python3 -I scripts/dev/goal-loop-eval/test_metrics.py
```

新方式の結果を足すときは、同じ case_id・set で `arm: new` の row を同じ欄に置く。実 LLM の結果は real_llm の欄に run id と費用（不明なら null と理由）つきで置く。

## LoC

- production: 0 行（プロダクトのコードを変えていない）。
- 評価の script: `metrics.py` 537 行。試験: `test_metrics.py` 192 行。生成物: `examples/metrics-baseline.json` 2,246 行。
- 理由: check の規則（D7 の拒む条件と出典の検査）、compare、基準の生成（3 種の raw の写し）を 1 file に置いた。既存の関数は `pilot_score.py` の `compare_module().DETECT_VERDICTS`（検知の定義）を import して使い、R1 と long-horizon は既存の出力（r1-result.json・r1-bench.json・grades.jsonl）を読むだけで規則を写していない。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- 受け入れ条件 0: `python3 -I scripts/dev/goal-loop-eval/metrics.py check scripts/dev/goal-loop-eval/examples/metrics-baseline.json` → exit 0（`ok: simulated 13 rows（除外 31）、real_llm 8 rows（除外 4）`）
- 受け入れ条件 1: `python3 -I scripts/dev/goal-loop-eval/test_metrics.py` → exit 0（23 件 OK）
- 受け入れ条件 2: check が全 row の値に `basis`（sources の id と locator）か `<欄>_reason` を要求し、sources の sha256 を file の中身と照合して exit 0（上の受け入れ条件 0 と同じ command）
- 範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ `scripts/dev/goal-loop-eval/` の 3 file とこの進捗だけ
- `bash scripts/dev/test-affected.sh` → exit 0（「試験対象の変更なし」、repo-health verdict=pass・new=1・worsened=0。new の 1 件は optional の `dup.public-surface` の候補で、
  sub command 名 `check` が `2026-11-21-strategy-v1-1/prompt-audit/prompt_audit.py` の `check` と同じという指摘。名前は ADR D1 が決めたので変えていない）
- `cargo fmt --all -- --check` → exit 0、`cargo clippy --workspace -- -D warnings` → exit 0
- `sh scripts/dev/progress-index.sh --check` → exit 0、`sh scripts/dev/check-doc-links.sh` → exit 0

## 未解決

- 基準の記録の出典のうち、子 8 の artifacts（`/local/celeris/data/workspaces/01M7XQA74FP70G3T3KSTP02S0W/artifacts/`）は repo の外にある。消えると check が「出典の file が読めない」で落ち、`test_baseline_is_reproduced_from_raw` は skip になる。
- a9 の実 LLM の 2 試行は run id が無いので real_llm の row にできず、除外に置いた。旧方式の実 LLM の基準で Outcome の採点があるのはこの 2 試行だけで、達成の比較に使える旧方式の実 LLM の row は 0 件。
- 時間・人手介入はほとんどの raw に記録が無い。新方式の評価では trace（D2）の `at` と `human:` の actor から出す。

## 提案

- ADR D7 に、この WU で足した欄（`basis`・`<欄>_reason` の一般化・`sources[].id`・`variant`・`extras`・`note`・section の `excluded`）と、D1 の表に `metrics.py baseline --out <file>` を付記する（closeout で。並列の WU と同じ file の編集の衝突を避けるため、この WU では ADR を変えていない）。
- long-horizon の check_outcome の採点を D5 の判定（`grader_input.py check-verdict` に通る形）に写したら、`verdict_ref` をその判定に差し替える。
