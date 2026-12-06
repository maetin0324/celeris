# goal-loop の評価の土台（`scripts/dev/goal-loop-eval/`）

goal-loop（戦略実行基盤の実用化）の識別実験と本実装の効き目を、答えを見ずに測るための評価の script。形の正本は
[ADR 2026-12-05-goal-loop-eval-harness](../../../agent-docs/adr/2026-12-05-goal-loop-eval-harness.md)、作った経緯と結果は
[進捗 2026-12-05-goal-loop-eval](../../../agent-docs/progress/2026-12-05-goal-loop-eval.md)。

- LLM を呼ばない。Python は標準 library だけ。どの script も `python3 -I <file>` で動かす（作業 dir は repo の根）。
- 既定の試験一式（`scripts/dev/test-affected.sh`）はこの dir を拾わない。試験は下の「試験」の command で流す。
- プロダクトのコード（`crates/`・`control-ts/`・`web/`）には依存を足していない。`negative/run_decide.ts` が `control-ts` の `decide` を import するだけ。

## 入力の形

1 case = 1 file の trace `celeris.goal-loop-trace/1`（ADR D2）。event は 14 種（`task_created`・`task_terminal`・`decision_requested`・`decision_answered`・
`strategy_started`・`strategy_refuted`・`progress_verified`・`controller_decision`・`replan`・`wait`・`cost`・`action_attempted`・`restart`・`goal_end`）。
`set` と `case_id` の接頭辞は `tuning`→`tuning-`、`holdout`→`ho-`、`negative`→`neg-`、`replay`→`replay-`、`research`→`research-`、`long-horizon`→`lh-`。

## CLI

exit code はどの CLI も 0 = 通る、1 = 違反・期待を満たさない、2 = 入力が読めない・使い方の誤り。

| script | command | 何をするか |
|---|---|---|
| `negative.py` | `run --out <file> [--decide-fixture <json>] [--lh-raw <dir>]` | 負の試験（ADR D3）。全 task 終端・Outcome 未達の close の 3 case を判定する。今の main では exit 1 が期待どおり |
| | `check-trace <trace>...` | trace の形の検査（D2 の正本）と D3 の判定 `goal_met`・`reason` |
| `patterns.py` | `judge --trace <trace>` | 失敗パターン 6 種（`patterns.json`）の判定。出力 `celeris.goal-loop-pattern-verdict/1` |
| | `check-catalog` | 目録の欄・規則の関数・既存の対応の path・調整用 fixture の判定を確かめる |
| `grader_input.py` | `check-bundle [--root <dir>] <bundle>` | grader の入力の束 `celeris.goal-loop-grader-input/1`（ADR D5）の検査 |
| | `check-verdict [--root <dir>] --bundle <bundle> <verdict>` | 判定 `celeris.goal-loop-grader-verdict/1` の出典・自己採点・grader の種類の検査。出力の `achieved` は全項目 reached か |
| `metrics.py` | `check <file>` | 指標の記録 `celeris.goal-loop-metrics/1`（ADR D7）の検査。`simulated` と `real_llm` の混同を拒む |
| | `compare <file> --section simulated\|real_llm` | 1 つの欄の中で同じ `(set, case_id)` の `old-v1-closeout` と `new` を並べる |
| | `baseline --out <file>` | 既存の raw から旧方式の基準（`examples/metrics-baseline.json`）を作り直す |
| `holdout.py` | `verify` | `holdout-manifest.json` の bytes・sha256 と封の file の一致 |
| | `leak-check --root <dir>` | canary が manifest の外の追跡 file に無いこと |
| | `open --decision <decision.json> --out <dir>` | 人の回答 `open` のある決定 `goal-loop-holdout-open` があるときだけ開封する |
| | `seal …` | 封（holdout の WU が使った。同じ版の tar がある置き場には封をし直さない） |

## よく使う流れ

```sh
E=scripts/dev/goal-loop-eval
# 負の試験（新方式の受け入れの 1 つは、これが exit 0 になること）
python3 -I $E/negative.py run --out "$TMPDIR/neg.json"
# 新方式の trace を作ったら: 形と D3、失敗パターン
python3 -I $E/negative.py check-trace <trace.json>
python3 -I $E/patterns.py judge --trace <trace.json>
# 達成の主張は、grader の判定が D5 に通ることを先に確かめる（negative.py は verdict_ref の sha256 しか見ない）
python3 -I $E/grader_input.py check-bundle <bundle.json>
python3 -I $E/grader_input.py check-verdict --bundle <bundle.json> <verdict.json>
# 指標の記録と旧新の比較
python3 -I $E/metrics.py check <metrics.json>
python3 -I $E/metrics.py compare <metrics.json> --section simulated
```

`examples/positive/` は D3 の陽性対照（合成）: 戦略 A の反証 → replan → 戦略 B → D5 に通る判定つきの reached。
`check-verdict` が exit 0（achieved true）、`check-trace` が `goal_met=true reason=reached_with_verdict` になる。

## holdout（見ない）と調整用（見てよい）

- 調整用: `fixtures/tuning/`（case id は `tuning-`）。規則の調整に使ってよい。
- holdout: 中身は repo の外（manifest の `path`）。repo には `holdout-manifest.json`（sha256 と canary）だけを置く。中身を読まない。
- 開封の手順: (1) holdout を使う評価の task が result.json の `decisions` に key `goal-loop-holdout-open` を出し、問いに manifest の sha256（64 桁）を書き、選択肢に `open` を置く。
  (2) 人が Web の受信箱で `open` と答える。(3) 評価の task が決定の行の `json` 列を file に書き、`holdout.py open --decision <file> --out <dir>` で開く。
  (4) 開いた holdout は調整用と同じ扱いになる。次の評価には版を上げて封をし直す。

## 試験

```sh
for f in scripts/dev/goal-loop-eval/test_*.py; do python3 -I "$f" || exit 1; done
python3 -I scripts/dev/goal-loop-eval/holdout.py verify
python3 -I scripts/dev/goal-loop-eval/patterns.py check-catalog
```
