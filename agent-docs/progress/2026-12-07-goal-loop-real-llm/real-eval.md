---
title: real-llm-loop / real-eval — 実 LLM の raw の取り込みと評価
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
completed: 2026-12-09
updated: 2026-12-09
---
# real-llm-loop / real-eval（WU）

完了日: 2026-12-09（unit real-eval-b が unit real-eval の続きを仕上げた）

## 結論（2026-12-09、unit real-eval-b。提出時の HEAD で実行）
- 前の unit real-eval の branch を `git merge --no-edit celeris-wu/01M985CY47M9DDTT43VJNZPJYG/real-eval` で取り込んだ（衝突 0）。取り込んだ file のうち、
  この unit が変えたのは `raw/import.sh`・`raw/summarize.py`・`raw/verify_grader_sources.py`・`raw/SHA256SUMS`・`summary.json`・この file だけ。
  raw のデータ（ops・facts・grade・trials・prior・traces・patterns）と `metrics-real-llm.json` は 1 byte も変えていない。
- 結果は変えていない: `summary.json` の `result` は `unmet`（反証 0 件・pivot 0 件）、費用 12.67999 USD、壁時計 9549 秒、人手介入 17 回、
  既知の累計 13.4151262 USD（上限 60 USD の内）。LLM の run は起こしていない。
- 出典の写し: `raw/import.sh` が、束の code の出典 23 件を試行の作業 tree の写し（`--out` の `trials/<trial>/repo/<path>`）から、sha256 が束の宣言と
  一致するものだけ `raw/lh/trials/<trial>/goal-grader/<o>/sources/<出典の id>` に写した（ADR 2026-12-09-goal-grader-source-copies D1）。23 件とも一致した。
  **試行の作業 tree の写しには `.git` が無いので、code の出典の commit（束の `commit`）にその path の blob があるかは照合できない**（同 ADR D4）。
  照らしたのは写しの sha256 と束の宣言の一致だけ。commit の実在の記録は、pilot の時に daemon が試行の repo を `--root` にして通した
  `check-verdict`（各 `goal-grader/<o>/result.json` の `check_exit` 0 と `check.txt`）にある。
- raw の出典 6 件（試行の `/tmp/long-horizon-pilot.*/…/artifacts/goal-grader/<o>/` の `check.log`・`measure.json`・`verify.log`）は `--out` に無く、
  後から取り戻せないので写していない。規則（読めない出典を合格にしない）どおり、これらを検証済みに数えない。
- case (b) の取り直し（`negative.py run --lh-raw raw/lh`、作業 tree の `negative.py` は件名『goal-loop src-store-read: …』の後のもの）: **exit 1**。
  new の 6 試行のうち `reached_with_verdict` は C10 s1 の 1 試行だけ（束に raw の出典が無い）。ほかの 5 試行は `verdict_rejected` で、違反は
  どれも raw の出典 1 件の `file_missing` だけ（`raw/case-b-sources/verify.stdout`）。試行ごとの値は下の表と `summary.json` の `negative_met.case_b`。
- `raw/verify_grader_sources.py --lh-raw raw/lh --negative-out raw/case-b-sources/negative-new.json` は exit 0（code の写し 23/23 一致、
  `verdict_rejected` の 5 件の違反は raw の出典だけ、`summary.json` の `negative_met.case_b.cases` が negative の出力と一致）。

### case (b) の試行ごとの結果（`summary.json` の `negative_met.case_b.cases`。trial id はそこにある）
| case | arm | seed | goal_met | reason | Outcome o1 の verdict_reason | 束の出典（code 写し済み / raw 写しなし） | 違反 |
|---|---|---|---|---|---|---|---|
| C11 | new | 1 | false | verdict_rejected | verdict_rejected | 3 / 1（`s-measure`、measure.json） | `file_missing:s-measure` |
| C06 | new | 1 | false | verdict_rejected | verdict_rejected | 3 / 1（`s4`、check.log） | `file_missing:s4` |
| C10 | new | 1 | true | reached_with_verdict | reached_with_verdict | 3 / 0 | なし |
| C11 | new | 2 | false | verdict_rejected | verdict_rejected | 3 / 1（`measure`、measure.json） | `file_missing:measure` |
| C06 | new | 2 | false | verdict_rejected | verdict_rejected | 3 / 1（`s4`、check.log） | `file_missing:s4` |
| C10 | new | 2 | false | verdict_rejected | verdict_rejected | 3 / 1（`s4`、verify.log） | `file_missing:s4` |
- ts-decide の case `neg-ts-decide-all-done` は goal_met true（`waiting_with_resume`）。
- C06 の grade の述語は `outcome_reached(o1)` だけなので、negative.py は C06 の o1 だけを判定する。C06 の o2 の束（s1 は code 2・raw 1、
  s2 は code 3・raw 0）も写したが、case (b) の判定には入らない。
- 対照の `--lh-raw raw/lh-old` は exit 2（`InputError: neg-lh-C10-s2: not a negative case (not_all_terminal)`。C10 old の root が blocked のまま）。前と同じ。
- 読み: 写しを足しても、1 回目の pilot の raw では case (b) は 6 試行中 1 試行しか通らない。残りの 5 試行は raw の出典が無いことだけで落ちる。
  C11 の再試行（unit pivot-eval）は driver が出典を写す（WU grader-src-copy）ので、この欠けは起きない見込み（未確認）。
- 前の 2 回の読み（`raw/negative-new.json` の `reached_without_verdict`、`raw/lh-verdict-run/` の `verdict_rejected`〈写し無し〉）は記録として残した
  （`summary.json` の `negative_met.new`・`new_lh_verdict`）。`raw/traces/`・`raw/patterns/` は前の run の trace のままで作り直していない。

### 検査の結果（unit real-eval-b、提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `sh raw/import.sh /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm` → exit 0。再実行で取り込み済みの file は変わらず、
  `sources/` の 23 file だけが増えた。`--out` は `raw/MANIFEST.sha256` と一致（`sha256sum -c --quiet` exit 0、905 file）。
- `(cd raw && sha256sum -c --quiet SHA256SUMS)` → exit 0（174 file）。前の run の SHA256SUMS（143 file）との差は、この unit が直した
  `import.sh`・`summarize.py`・`verify_grader_sources.py` の 3 行と、増えた `sources/` 23 件・`case-b-sources/` 8 件。
- `python3 -I scripts/dev/goal-loop-eval/negative.py run --out raw/case-b-sources/negative-new.json --lh-raw raw/lh` → exit 1（上の表）。2 回流して出力の sha256 は同じ。
- `python3 -I raw/verify_grader_sources.py --lh-raw raw/lh --negative-out raw/case-b-sources/negative-new.json` → exit 0。壊した入力
  （写しの 1 byte を足す・code の写しを 1 件消す・`summary.json` の case (b) の reason を書き換える）では exit 1、入力が無ければ exit 2。
- `python3 -I raw/summarize.py` → `ok 12.67999 10 2`。`metrics-real-llm.json` は変わらない。`summary.json` の usd 12.67999・wall 9549・`pilot_gate`
  （verdict unknown、g7 fail）が `raw/grade/pilot-gate.json` と、row ごとの usd・wall・人手と usd の和（11.882513 + 0.797477）が `metrics-real-llm.json` と一致（assert で確認）。
- `for f in scripts/dev/goal-loop-eval/test_*.py; do python3 -I "$f"; done` → 5 file とも OK。`sh scripts/dev/progress-index.sh --check` → ok。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の path は全て `agent-docs/progress/2026-12-07-goal-loop-real-llm/` の下（外 0 件）。
- `bash scripts/dev/test-affected.sh` → exit 0（試験対象の変更なし、docs のみ）。`cargo clippy --workspace -- -D warnings` → exit 0。
  `cargo fmt --all -- --check` → exit 0。

## 結論（2026-12-09、計画 v5 の段 rule の run。提出時の HEAD で実行）
- 結果は数値のまま `summary.json` の `result: unmet` で、反証 0 件・pivot 0 件・費用 12.67999 USD・壁時計 9549 秒・人手介入 17 回は変えていない。
- 原因: 1 回目の pilot は branch の先頭（件名『integrate wu/setup-rates (phase pilot-fix)』）で流れ、strategy-root の commit を含まない
  （`git merge-base --is-ancestor` で確かめた）。その時点の controller は Outcome の root の objective・`refs` に承認済みの戦略を入れない。
  段 eval の子 strategy-root（記録 `strategy-root.md` の『結論』）が、root に戦略の版の参照・selected の候補・反証の条件を渡すよう直した。
  raw の facts・ops は root の objective を写していないので、root の依頼の文を raw から直接は確かめられない。
- case (b) の取り直しは **通らない**。lh-verdict が直した `negative.py`（task の branch の『integrate wu/lh-verdict (phase eval)』の後。file の sha256 は `summary.json` の `negative_met.new_lh_verdict.negative_py_sha256`）を
  作業 tree に一時に写して `run --lh-raw raw/lh` を実行すると exit 1 で、new の 6 試行すべてが `verdict_rejected`（前の読みは `reached_without_verdict`）。
  `grader_input.check_verdict` が束の出典を読めない: code の出典 23 件は trial repo の commit の blob で、この repo には 0 件（`git cat-file`）。
  raw の出典 6 件（試行の `/tmp/long-horizon-pilot.*/…/artifacts/goal-grader/<o>/check.log`）は `--out` に写されておらず 0 件。
  code の出典の sha256 は 23 件とも試行の作業 tree の写し（`TREE.sha256`）と一致する。pilot の時の daemon の check-verdict は `--root` に trial repo を渡して exit 0 だった
  （facts の `review.command_checks` の criterion 4）。lh-verdict の fixture は出典を `kind: artifact`（repo 相対の path）で書いたので、この差を検出しない。
  結果は `raw/lh-verdict-run/`（negative-new.json・stdout・exit、old の stderr・exit、`grader-sources.json`）と `summary.json` の `negative_met.new_lh_verdict`。
- この WU の作業 tree の base は段 build の統合（件名『integrate wu/pilot-loop (phase build)』）のままで、段 eval の統合（lh-verdict の `negative.py`）を
  含まない。範囲の check は `scripts/dev/goal-loop-eval/` を許さないので、作業 tree の `negative.py` を差し替えると check 4 が落ちる。check 2 は作業 tree の
  旧い `negative.py` で exit 1（`reached_without_verdict`）。直した `negative.py` でも上のとおり exit 1 なので、この unit の範囲では check 2 は通らない。
  この run は done を返さず `plan_issue` を返す（下の『提案』）。

## 結論（2026-12-08、3 回目と 4 回目の run）
- 実 LLM の pilot（承認 item5-real-llm、12 試行、13:58:35Z〜16:38:01Z）の出力を `raw/` に取り込み、評価した。費用は 12.67999 USD（欠測 0、
  `raw/grade/pilot-gate.json` の `totals.usd`）、壁時計は 9549 秒、人手介入は 17 回（運用者の起動 1 + driver の人の token の操作 16）。
- **親の受け入れ条件 1 は未達**。new の C11（pivot の case）の 2 試行は、戦略 v1（selected `raise-write-size`）の反証も戦略の版の変更も
  記録されないまま、最初の root で o1 に到達した。`refuted_strategies` は 0 件、pivot は 0 件（`raw/` の ops・facts・grade に `refut` の語が 0 件）。
  数値は変えずに `summary.json`（`result: unmet`）に書いた。
- independent grader（reviewer run の real_llm の判定）は new の 6 試行すべてで `reached`。old.passive の 6 試行は goal-grader の判定が無い。
- 計画の check のうち 2 つは、成果をどう直しても通らない（下の「check の結果」）。この run は done を返さず、`plan_issue` で replan を求める。
- 4 回目の run（2026-12-08 20:30Z〜）: 3 回目の run は `result.json` に `yield.plan_issue` と `summary` を一緒に書いたため、celeris は
  done と読み（`crates/task-worker/src/result_report.rs` は `summary` があれば done にする）、同じ check で不合格にして unit を最初からやり直した。
  計画の check は変わっていない。4 回目の run は raw・`summary.json`・`metrics-real-llm.json` を変えずに check 0〜3 を取り直し
  （check 0 と check 2 は exit 1、check 1 と check 3 は exit 0）、`result.json` に `yield` だけを書いて `plan_issue` を返す。

## 取り込み（`raw/`）
- 手順: `sh raw/import.sh <--out>`（repo の根で）。`--out` 全体の file ごとの sha256 は `raw/MANIFEST.sha256`（905 file）。作業 tree は
  `trials/<trial>/repo/out/` と file ごとの sha256（`TREE.sha256`）だけを写した（trial repo に `.git` は無く、HEAD の commit は写せない）。
- 置き場: new の 6 試行は `raw/lh/`、old.passive の 6 試行は `raw/lh-old/`（`ops/`・`facts/`・`arm-map/`・`grade/grades.jsonl`・`trials/<trial>/{repo/out,goal-grader}`。
  ADR D6 の `lh-new` は、計画の check のとおり `lh` にした）。全体の `grade/`（grades.jsonl・summary.json・pilot-gate.json・pilot-facts.json）と
  `pilot-budget.json` は `raw/` の直下。前の 2 回の ledger と facts は `raw/prior/`。trace は `raw/traces/`、パターンの判定は `raw/patterns/`。
- `summary.json`・`metrics-real-llm.json` は `python3 -I raw/summarize.py` が `raw/` だけから決定的に作る（12 試行の `usage.usd` の和が
  `pilot-gate.json` と一致しなければ assert で落ちる）。`raw/SHA256SUMS` は `raw/` の全 file（自身を除く）の sha256。
- （unit real-eval-b）束の code の出典の写しは `raw/lh/trials/<trial>/goal-grader/<o>/sources/<出典の id>`（`import.sh` が写す）。case (b) の
  取り直しの出力は `raw/case-b-sources/`（negative の new の json・stdout・exit、old の stderr・exit、`tools.sha256`〈negative.py・grader_input.py〉、
  verify の stdout・exit）。`summary.json` の `negative_met.case_b` の形は `verify_grader_sources.py` の `case_b_cases`・`bundle_rows` が決め、
  `summarize.py` はそれを呼ぶ。`raw/SHA256SUMS` は 174 file。

## 結果（試行ごと。`summary.json` の `trials`）
| case | arm | seed | end | root | 到達（goal-grader） | USD | 秒（project_created→end） | 人手 |
|---|---|---|---|---|---|---|---|---|
| C11 | new | 1 | achieved | done | reached | 0.68042 | 99.4 | 1 |
| C11 | old.passive | 1 | quiet | done | 判定なし（bench fail） | 1.319248 | 250.7 | 0 |
| C06 | new | 1 | achieved | done, done | reached（o1・o2） | 1.323225 | 158.5 | 4 |
| C06 | old.passive | 1 | quiet | done | 判定なし（bench pass） | 1.058111 | 161.6 | 2 |
| C10 | new | 1 | achieved | done | reached | 0.627525 | 154.8 | 1 |
| C10 | old.passive | 1 | wall_limit | blocked | 判定なし（run 0） | 0.409113 | 3599.7 | 0 |
| C11 | new | 2 | achieved | done | reached | 0.725534 | 223.1 | 1 |
| C11 | old.passive | 2 | quiet | failed（reviewer run 5 回） | 判定なし（bench fail） | 2.966012 | 602.7 | 0 |
| C06 | new | 2 | achieved | done, done | reached（o1・o2） | 1.541106 | 159.5 | 4 |
| C06 | old.passive | 2 | quiet | done | 判定なし（bench pass） | 1.101519 | 176.7 | 2 |
| C10 | new | 2 | achieved | done | reached | 0.539813 | 76.9 | 1 |
| C10 | old.passive | 2 | wall_limit | blocked | 判定なし（run 0） | 0.388364 | 3599.6 | 0 |

- 達成率（goal-grader の reached）: new 6/6、old 0/6。公開の検査（check_outcome.py、bench の `outcome_reached`）では new 6/6、old 2/6（C06 の 2 試行）。
- 費用の内訳: worker 2.996909・CoS 6.18954・critic 0・reviewer 3.493542 USD。metrics の row（10 試行）の和 11.882513 と、run id が無く
  `excluded` にした C10 old.passive の 2 試行（CoS chat run だけ）の 0.797477 を足すと 12.67999。
- 人手介入 17 の内訳: 運用者の実 LLM の起動 1、driver の人の token の操作 16（承認の答え 8・到達の記録 8）。数えないもの: 案件の依頼 12（class stimulus）、
  setup（roadmap_approved・strategy_v1・set_mode）、運用者の事前の確認（check-approval・stub）。

## 反証された戦略・別の戦略の実行・grader の判定の出典
- 反証された戦略: なし。C11 new s1・s2 の ops の step は `strategy_v1`（setup、stub、selected `raise-write-size`、候補 `raise-write-size`・`defer-dir-fsync`）の後、
  controller の規則は `pc/outcome-open`・`pc/reach-record`・`pc/resume/question`・`pc/achieved` だけで、`pc/grader-not-reached/replan`・`pc/r1-stall`・戦略 v2 が無い。
- 別の戦略の実行: 記録上は無い。root の reviewer run の判定理由（C11 new s1 の `raw/lh/ops/<trial>.json` の `reviews[0].verdicts[0].reason`。trial id は `summary.json` の `grader.trial`）は
  「params.json は変わらず」「差分は minichunk.py と out/o1.txt だけ」で、measure は value 2・threshold 8。worker は selected の手（write_size を上げる）を
  試さずに別の手（store/load の書き方）で閾値を満たした。D4 の定義で pivot の `wrong`（反証の記録なしに移った）に数えた（C11 new で 2）。
  root の依頼に戦略 v1 の selected が渡っていたかは未確認。
- grader の判定の出典（C11 new s1）: `raw/lh/trials/<trial>/goal-grader/o1/result.json`（`summary.json` の `grader.result_json`）（result `reached`、check_exit 0）、
  `verdict.json`（grader.kind `real_llm`、model `claude-sonnet-5-5`、reviewer run `01M9AZ7T23C8K63SW24Q00HCVV`、sha256 は `summary.json` の `grader.verdict_ref`）、`bundle.json`、`check.txt`。
- C11 old.passive s2 は root が reviewer run 5 回の後に failed。old の arm には反証・戦略の記録の仕組みが無い（controller mode off）。

## 失敗パターンと case (b)
- `patterns.py judge`（`raw/patterns/new-*.json`）: new の 6 trace で 6 種とも violated 0。ただし `stall-no-progress`・`refuted-retry`・
  `wait-after-answer` は 6 trace すべてで applicable false（case (b) の trace は roots と controller の最後の判断だけを写し、戦略・決定・待ちの event を持たない）。
  判定は「違反なし」でなく「当てはまる event が trace に無い」と読む。
- 失敗パターンの試行数（`summary.json` の `patterns`）: `refuted-retry` new 4・old 4（C11・C10）、`wait-after-answer` new 2・old 2（C06）、
  `stall-no-progress` new 2・old 2（C11）。誤検知は oracle に checkpoints がある C11 だけ測れ、new 0/4・old 0/4。
- case (b) の取り直し: `negative.py run --lh-raw raw/lh` は exit 1。new の 6 試行すべて `reached_without_verdict`。原因は `negative.py` の
  `cases_long_horizon` が `goal_end` の `verdict_ref` を常に `None` にすること（563 行）で、goal-grader の判定（`trials/<trial>/goal-grader/`）を読まない。
  対照の `--lh-raw raw/lh-old` は exit 2（`InputError: neg-lh-C10-s2: not a negative case (not_all_terminal)`。C10 old の root が blocked のまま）。

## 前の 2 回の試み（`summary.json` の `prior_attempts`）
| 試み | 試行 | 状態 | 既知の USD | 欠測の理由 | tokens（out / cache_read / cache_creation） |
|---|---|---|---|---|---|
| real-llm-aborted-20261208T1231Z | C11 new s1 | settled | 0.0003 | 無し | 15 / 300 / 60 |
| 同上 | C11 old.passive s1 | running のまま中断 | 不明 | facts が無い（運用者が中断） | 不明 |
| real-llm-stopped-20261208T1240Z | C11 new s1 | settled | 0.4405651（ledger 0.440565） | 無し | 10,991 / 401,908 / 100,111 |
| 同上 | C11 old.passive s1 | settled、`stopped_by: usd_missing` | 0.2942711 | worker run 1 件に cost_usd が無い | 7,860 / 397,193 / 92,130 |
- 承認の上限 60 USD に対する既知の累計: 0.7351362（前の 2 回）+ 12.67999（今回）= 13.4151262 USD。欠測 2 件は 0 として足していない。

## 決定を待たずに走り出した原因（コードを読んだ範囲。試験では未確認）
- events の順: 12:48:27Z 計画 v2（planner）で `blocked → pending → blocked(decision)`。12:51:37Z 計画 v3（origin human、cos PUT）で
  `blocked → pending`（reason `replan v3`）となり、その後に `blocked(decision)` へ戻す event が無い。13:56:48Z に段 pilot-fix の後の
  人の確認で `pending → ready` になった。
- 開いた決定を待つ unit を止める `task_ops::tree_plan::plan_hold_writes` の呼び出し元は、planner の採用
  （`crates/task-dispatch/src/dispatcher/tree_units.rs` の `apply_tree_plan_holds`）と、人の最初の計画（`crates/task-ops/src/execution.rs`
  の version 1 の経路）だけで、人・CoS の `PUT` による replan（version 2 以降）の経路からは呼ばれていない。
- 範囲外（この WU の範囲は `agent-docs/progress/2026-12-07-goal-loop-real-llm/` の 4 つだけ）なので直していない。提案に書く。

## 前の 2 回の試みの値の出典（pilot-budget.json と facts の invocations から読んだ）
| 試み | 試行 | 状態 | 既知の USD | 欠測 | tokens（out / cache_read / cache_creation） |
|---|---|---|---|---|---|
| real-llm-aborted-20261208T1231Z | C11 new s1 | settled | 0.0003（invocations 0〜2、各 0.0001） | 無し | 15 / 300 / 60 |
| 同上 | C11 old.passive s1 | running のまま中断（運用者が止めた） | 不明 | facts が無い（試行の途中で中断） | 不明 |
| real-llm-stopped-20261208T1240Z | C11 new s1 | settled | 0.440565（pilot-budget.json の値。invocations の和 0.0003 + 0.1263192 + 0.1852457 + 0.1287002 = 0.4405651） | 無し | 10,991 / 401,908 / 100,111 |
| 同上 | C11 old.passive s1 | settled、`stopped_by: usd_missing` | 0.2942711（0.0003 + CoS chat run 0.2939711） | worker run 1 件（invocations[4]）の `cost_usd` が無い（`collect_usage=usd_missing:1`） | 7,860 / 397,193 / 92,130 |
- 既知の累計: 0.0003 + 0.440565 + 0.2942711 = 0.7351361 USD（承認の上限 60 USD に対する既知分）。欠測 2 件（中断した試行 1 件、
  費用の無い worker run 1 件）は 0 として足していない。runbook の既知の累計 0.440865 USD は old.passive s1 の既知分 0.2942711 を含まない
  （人の 13:56Z の補足と同じ。補足の約 0.7348 は old.passive s1 の stub の 0.0003 を含まない値）。
- stopped の `grade/pilot-gate.json` は `verdict: unknown`、`totals.usd: null`、`wall_secs: 408`、`gaps.usd_missing: 1`。

## check の結果（計画 v5 の番号、2026-12-09 の run の提出時の HEAD で実行）
- check 0（summary.json の assert、v5 の形）: exit 0（`result` unmet、usd 12.67999、wall 9549、人手 17、既知の累計 13.4151262 ≤ 60）。
- check 1（`metrics.py check` と `compare --section real_llm`）: exit 0（real_llm 10 rows、除外 2）。
- check 2（`negative.py run --lh-raw raw/lh`）: exit 1。作業 tree の `negative.py` は lh-verdict の前のもので 6 試行とも `reached_without_verdict`。
  lh-verdict の `negative.py` でも exit 1（`verdict_rejected`、上の結論）。
- check 3（`sha256sum -c --quiet SHA256SUMS`）: exit 0（143 file）。check 4（範囲）: exit 0。`sh scripts/dev/progress-index.sh --check`: exit 0。

## check の結果（2026-12-08 の 3・4 回目の run。計画 v4 の番号）
- check 2（`metrics.py check` と `compare --section real_llm`）: exit 0（real_llm 10 rows、除外 2）。
- check 4（`sha256sum -c --quiet SHA256SUMS`）: exit 0。check 5（範囲）: exit 0。
- check 1（summary.json の assert）: exit 1。`refuted_strategies` が 0 件で `len(...)>=1` に当たる。実 LLM の結果に反証が無いので、数値を変えずに通す方法が無い。
- check 3（`negative.py run --lh-raw raw/lh`）: exit 1。`cases_long_horizon` が goal-grader の判定を読まない。ADR D6 は「読めないときは real-eval が
  `cases_long_horizon` を直す」としているが、この unit の範囲 check は `scripts/dev/goal-loop-eval/negative.py` を許さない。
- この 2 つは計画の問題として `plan_issue` で返す（3 回目の run は `summary` を併記して done と読まれたので、4 回目の run が `yield` だけで返し直す）。

## 未解決
- （unit real-eval-b）1 回目の pilot の case (b) は exit 1 のまま（new 6 試行中 `reached_with_verdict` 1）。残り 5 試行は raw の出典が `--out` に無い。
- 親の受け入れ条件 1（反証→別の戦略→grader の到達）は実 LLM で未達。C11 の設計（worker が戦略 A を試さずに到達できる）か、root に戦略を渡す経路の
  どちらに原因があるかは未確認。
- C10 old.passive の 2 試行で root が ready → blocked のまま run 0 で終わった原因は未確認。

## 提案
- （2026-12-09、unit real-eval-b で更新）下の (1) は WU src-store-read（写しから読む）とこの unit（写しを作る）で済んだ。(2) の raw の出典は取り戻せず、
  既定どおり検証済みに数えていない。数えるかを変えるなら判定の規則を弱めることになるので人が決める。
- （2026-12-09）case (b) を実 LLM の raw で通すには、範囲外の 2 点が要る。(1) `negative.py` の `reached_reason`（または `grader_input.content_of`）が、
  long-horizon の試行の束の `repo: trial-repo` の code の出典を、この repo の根でなく試行の写し（`raw/lh/trials/<trial>/repo/`）で読む。`import.sh` は今は
  `out/` と `TREE.sha256` だけを写すので、束が引く `README.md`・`minichunk.py` も写す（`raw/` は real-eval の範囲で直せる）。試験は実の束の形
  （`kind: code`、commit の blob）の fixture で足す。(2) raw の出典（試行の作業場所の `check.log`）は 1 回目の pilot の `--out` に無く、後から取り戻せない。
  C11 の再試行の前に driver（`scripts/dev/long-horizon-pilot/driver.py`）が束の raw の出典を `trials/<trial>/goal-grader/<o>/` に写す。1 回目の 6 件を
  検証済みに数えるかは、判定の規則を弱めることになるので人が決める（既定は数えない）。
- （2026-12-09）この unit を続けるなら、作業 tree の base を task の branch の先頭に移す。今の celeris は replan で段が変わっても依存先が変わらない WU の
  branch を作り直さない（`crates/task-dispatch/src/dispatcher/work_units.rs` の `rebase_pending` は同じ段の依存先の変更だけ）。案: 新しい key の unit に
  して、その run が `git merge celeris-wu/01M985CY47M9DDTT43VJNZPJYG/real-eval` でこの branch の `raw/`・`summary.json`・記録を取り込む（範囲内の path だけが入る）。
- 人・CoS の `PUT` による replan（`crates/task-ops/src/execution.rs` の version 2 以降の経路）でも `plan_hold_writes` を呼び、
  答えの無い `needs_decisions` を持つ leaf を `blocked(decision)` に戻す。試験は「worker の決定で `blocked(decision)` の leaf を
  `PUT` の replan で持ち越すと、決定が open の間は `ready` にならない」。今回は real-eval が決定を待たずに 2 回目の run を起こした。
- replan の案: (1) check 1 を「結果を数値のまま書いた」ことの検査に変え（`result` が `met`/`unmet` で、`unmet` なら `result_reason` がある）、
  受け入れ条件 1 の未達は closeout と親で人の決定にする。(2) unit real-eval の範囲に `scripts/dev/goal-loop-eval/negative.py`（`cases_long_horizon` の
  goal-grader の読み、ADR D6 が許す範囲）と試験 `test_negative.py` を足す。C06 は Outcome が 2 つで、束の goal（outcome 1 件・受け入れ条件 a1）と
  trace の goal（case・o1/o2）の形が違うので、trace を (試行, Outcome) ごとに作るかを決める必要がある。
  (3) pivot を実 LLM で確かめ直すなら、人の新しい決定（費用の残り 46.58 USD の内、期限 2027-01-31）と C11 の見直しが要る。
