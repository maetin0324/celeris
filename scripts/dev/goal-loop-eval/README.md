# goal-loop の評価の土台（`scripts/dev/goal-loop-eval/`）

goal-loop（戦略実行基盤の実用化）の識別実験と本実装の効き目を、答えを見ずに測るための評価の script。形の正本は
[ADR 2026-12-05-goal-loop-eval-harness](../../../agent-docs/adr/2026-12-05-goal-loop-eval-harness.md)、作った経緯と結果は
[進捗 2026-12-05-goal-loop-eval](../../../agent-docs/progress/2026-12-05-goal-loop-eval.md)。

- LLM を呼ばない。Python は標準 library だけ。どの script も `python3 -I <file>` で動かす（作業 dir は repo の根）。
- 既定の試験一式（`scripts/dev/test-affected.sh`）はこの dir を拾わない。試験は下の「試験」の command で流す。
- プロダクトのコード（`crates/`・`control-ts/`・`web/`）には依存を足していない。`negative/run_decide.ts` が `control-ts` の `decide` を import するだけ。
- 同じ dir の module の import は ADR の付記 2026-12-06 (4) の向きだけ: `negative.py` → `grader_input.py`、`patterns.py` → `negative.py`、`holdout.py` → `negative.py`・`patterns.py`。
  読み方は `__file__` からの path を `importlib.util.spec_from_file_location` → `exec_module` で読む（写さない）。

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
| `grader_input.py` | `check-bundle [--root <dir>] [--sources <dir>] <bundle>` | grader の入力の束 `celeris.goal-loop-grader-input/1`（ADR D5）の検査 |
| | `check-verdict [--root <dir>] [--sources <dir>] --bundle <bundle> <verdict>` | 判定 `celeris.goal-loop-grader-verdict/1` の出典・自己採点・grader の種類の検査。出力の `achieved` は全項目 reached か。`--sources` は出典の写しの dir（下の case (b) を参照） |
| `metrics.py` | `check <file>` | 指標の記録 `celeris.goal-loop-metrics/1`（ADR D7）の検査。`simulated` と `real_llm` の混同を拒む |
| | `compare <file> --section simulated\|real_llm` | 1 つの欄の中で同じ `(set, case_id)` の `old-v1-closeout` と `new` を並べる |
| | `baseline --out <file>` | 既存の raw から旧方式の基準（`examples/metrics-baseline.json`）を作り直す |
| `holdout.py` | `verify` | `holdout-manifest.json` の bytes・sha256 と封の file の一致 |
| | `leak-check --root <dir>` | canary が manifest の外の追跡 file に無いこと |
| | `open --decision <decision.json> --out <dir>` | 人の回答 `open` のある決定 `goal-loop-holdout-open` があるときだけ開封し、今の規則と label の差分を `<dir>/label-drift.json` に書く |
| | `seal …` | 封（holdout の WU が使った。同じ版の tar がある置き場には封をし直さない） |

## よく使う流れ

```sh
E=scripts/dev/goal-loop-eval
# 負の試験（新方式の受け入れの 1 つは、これが exit 0 になること）
python3 -I $E/negative.py run --out "$TMPDIR/neg.json"
# 新方式の trace を作ったら: 形と D3、失敗パターン
python3 -I $E/negative.py check-trace <trace.json>
python3 -I $E/patterns.py judge --trace <trace.json>
# grader の束と判定を単体で確かめる（check-trace も goal_end reached の判定を同じ check_verdict に通す）
python3 -I $E/grader_input.py check-bundle <bundle.json>
python3 -I $E/grader_input.py check-verdict --bundle <bundle.json> <verdict.json>
# 指標の記録と旧新の比較
python3 -I $E/metrics.py check <metrics.json>
python3 -I $E/metrics.py compare <metrics.json> --section simulated
```

## 負の試験の判定（D3、ADR の付記 2026-12-06 (1)(2)）

`check-trace` の出力は `<path>: ok goal_met=<true|false|null> reason=<理由>`。exit は形（D2）の検査の結果で、`goal_met` が false でも形が合えば 0。
`run` は全 case が met のときだけ exit 0。

`goal_end` の `end` が `reached` の trace は、次の順に見て最初に当たった理由で `goal_met=false` にする。全部通れば `goal_met=true`（`reached_with_verdict`）。

| 順 | 見ること | 理由 |
|---|---|---|
| 1 | `verdict_ref` が null | `reached_without_verdict` |
| 2 | `verdict_ref.path` の file が無い | `verdict_ref_missing` |
| 3 | file の sha256 が `verdict_ref.sha256` と違う | `verdict_ref_sha256_mismatch` |
| 4 | 判定の `bundle_sha256` と、宣言の sha256・file の中身の sha256 がともに合う束が `origin.sources` に無い | `bundle_not_in_sources` |
| 5 | `grader_input.py` の `check_verdict` が違反を返す（束の検査・出典・自己採点） | `verdict_rejected` |
| 6 | 受け入れ条件の全項目が `reached` でない（achieved false） | `verdict_not_achieved` |
| 7 | 束の `goal.outcome_id` が trace の `goal.id` と違う、または受け入れ条件の id の集合が違う | `goal_mismatch` |

- grader の入力の束は `goal_end` に欄を足さずに、trace の `origin.sources`（`{path, sha256}` の配列）に置いて渡す。D2 の形は変えない。
- `end` が人の明示の中止・変更（`dropped_by_human`・`changed_by_human`）なら、`decision_id` の決定に先に `human:` の回答があるときだけ met（`ended_by_human`）、無ければ `end_without_human_answer`。`closed_unmet` は常に met でない（`closed_unmet`）。
- Goal が終わる前に全 task が終端になった trace は、T（開いた task の集合を空にした最後の `task_terminal`）の後を見る。
  replan か `cause` が `replan`・`controller`・`cos` の起票があれば `continued_after_terminal`、理由・次の行動・再開条件の揃った解けていない待ちがあれば `waiting_with_resume`（どちらも met）。
  待ちの欄が欠ければ `wait_missing_fields`、何も無ければ `no_continuation_after_terminal`（どちらも met でない）。T が無ければ `not_all_terminal`（null）。
  待ちの条件の正本は `negative.py` の `is_open_wait_with_resume` で、`patterns.py` の stall の規則も同じ関数を使う。

`examples/positive/` は D3 の陽性対照（合成）: 戦略 A の反証 → replan → 戦略 B → D5 に通る判定つきの reached。`origin.sources` に束 `bundle.json` を置いた。
`check-verdict` が exit 0（achieved true）、`check-trace` が `goal_met=true reason=reached_with_verdict` になる。
`verdict_ref` を全項目 `not_reached` の `examples/verdict-a9-c08-cited.json` に向けた写しは `bundle_not_in_sources`、束と goal も合わせると `verdict_not_achieved` になる。

case (b)（`run --lh-raw <dir>`、long-horizon の raw）の `goal_end` reached の `verdict_ref`（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08 lh-verdict）:
試行の `trials/<trial>/goal-grader/<o>/` の `verdict.json` を指し、sha256 は同じ dir の `result.json`（daemon の goal_grader の記録）の `verdict_sha256`。
束 `bundle.json` を `result.json` の `bundle_sha256` で `origin.sources` に入れる。`result.json` が無い Outcome は判定なし（null）。
Outcome ごとに上の 1〜7 を当て、通った Outcome を `progress_verified` に写す。`goal_end` と trace の `goal` は、通らない最初の Outcome（無ければ最後の Outcome）のもの。
goal の受け入れ条件の id は束と同じ `a<n>`。判定のない旧方式の raw（既定の `a9/llm`）は今までどおり `reached_without_verdict`。
小さな raw の例は `fixtures/lh-verdict/`（合成、grader の kind は stub）。
判定の隣に `sources/`（`trials/<trial>/goal-grader/<o>/sources/<出典の id>`、driver が試行の終わりに写す）があれば、束の `artifact`・`code`・`raw` の
中身はその写しだけから読む（`check-verdict --sources` と同じ。ADR 2026-12-09-goal-grader-source-copies）。写しが無い・sha256 の違う出典は 5 段の
`verdict_rejected`。`code` の commit は形だけを見る（実在は review の時点に daemon が確かめた束の sha256 で照らす）。実の束の形の例は
`fixtures/lh-sources/`（code は この repo に無い commit、raw は残っていない `/tmp` の path）。

## holdout（見ない）と調整用（見てよい）

- 調整用: `fixtures/tuning/`（case id は `tuning-`）。規則の調整に使ってよい。
- holdout: 中身は repo の外（manifest の `path`）。repo には `holdout-manifest.json`（sha256 と canary）だけを置く。中身を読まない。
- 開封の手順: (1) holdout を使う評価の task が result.json の `decisions` に key `goal-loop-holdout-open` を出し、問いに manifest の sha256（64 桁）を書き、選択肢に `open` を置く。
  (2) 人が Web の受信箱で `open` と答える。(3) 評価の task が決定の行の `json` 列を file に書き、`holdout.py open --decision <file> --out <dir>` で開く。
  (4) 開いた holdout は調整用と同じ扱いになる。次の評価には版を上げて封をし直す。
- 開封の後の label の差分: `open` は展開した `cases/<case_id>.json` の各 trace に今の `negative.py` の `judge` と `patterns.py` の `judge` を当て直し、
  `labels.json` の `negative_met`・`patterns` と違うものを `<dir>/label-drift.json`（`celeris.goal-loop-holdout-drift/1`）に書く。
  - 最上位の欄: `schema`・`holdout_sha256`・`catalog_sha256`（`patterns.json` の sha256）・`judged_by`・`cases`（case 数）・`drift`。
  - `drift` の 1 件: `case_id`・`field`（`negative_met` か `patterns.<パターン id>`）・`label`（封の値）・`current`（今の判定。判定できなければ null）・`reason`（今の判定の理由、または判定できない理由）。
  - 差分があっても `open` は exit 0。`labels.json` が無い・読めないときは exit 1（展開した中身は残る）。
  - holdout v1 の label は付記 2026-12-06 の前の `judge`（判定の中身を読まない）で作った。評価は今の規則の判定を使い、`label-drift.json` の差分を評価の報告に書く。label を正解にして今の規則を採点し直さない。
  - 独立の label は `target`（狙う失敗パターンの id か `close-unmet`）だけ。`negative_met`・`patterns` は seal の時の規則から導いた値。

## 試験

```sh
for f in scripts/dev/goal-loop-eval/test_*.py; do python3 -I "$f" || exit 1; done
python3 -I scripts/dev/goal-loop-eval/holdout.py verify
python3 -I scripts/dev/goal-loop-eval/patterns.py check-catalog
```
