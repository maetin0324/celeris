---
title: real-llm-loop / pivot-eval — 実 LLM の C11 の再試行（決定 pivot-rerun の答え stopped）の取り込みと評価
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
completed: 2026-12-17
updated: 2026-12-17
---
# real-llm-loop / pivot-eval（WU）

完了日: 2026-12-17

## 結論
- 決定 pivot-rerun の答えは **stopped**（人 rmaeda、2026-12-17T16:02Z ごろ。運用者 claude-code-ops-session が受信箱 thread の取り次ぎ seq 6032 で伝えた）。
  9 回目の流し直し（C11 new の 2 試行、seeds 1,2、2026-12-17T12:03:57Z〜14:14:38Z）は launcher が exit 3（the measurement gate is not pass）で止まった。
  答えに従い、途中までの raw を数値を変えずに `pivot-rerun/raw/` に取り込み、`pivot-rerun/summary.json` を書いた。LLM の run は起こしていない。
- **`summary.json` の `result` は `met`**。根拠は試行 1（C11 new s1）だけ。試行 1 で次の 3 つがそろった:
  1. 戦略 v1 の selected `raise-write-size` が反証された（root 1 が review で 3 回とも不合格。measure の value 320、threshold 8。v2 の文書で rejected）。
  2. 別の戦略が実行された（v2 の selected `coalesce-chunks` の root `o1:2` を規則 `pc/review-failed/strategy-next` が起票し、done になった）。
  3. goal-grader（real_llm、reviewer run `01MA1YR78A0WBPY5GYW467J9BB`、claude-sonnet-5-5）が reached と判定し、`negative.py` の `reached_reason` も `reached_with_verdict`。
- 試行 2（C11 new s2）は未達。v1 の反証と v2（`pack-single-file`）の root `o1:2` の done までは進んだが、grader の判定が rejected になった
  （束の出典 s2 の path `repos/trial-repo/out/o1.txt` を読めない）。その後 controller は `pc/grader-not-reached/replan` で waiting になり、壁時計の上限 7200 s（`wall_limit`）で終わった。
- `pilot-gate.json` の verdict は `unknown`、g7 は `fail`（試行 2 の drain が unknown）。cost_cap・wall_cap は pass。費用 3.854948 USD（欠測 0）、
  壁時計 7835 s、人手介入 0 回（代役の答え 5 件は別に数えた）。
- 承認の上限 60 USD に対する既知の累計は **38.2818452 USD**（`usd_cumulative_known_vs_cap.known_total`）。費用不明の 5 件は足していない。
- 戦略 v1 の文書は、ADR D2 のとおり setup で stub の harness が書いた開始時の条件で、実 LLM の成果ではない。反証の元になった root 1 の実行、v2 の作成、
  root 2 の実行、grader の判定は、試行の daemon の実 LLM の run による。
- 1 回目の `summary.json` は変えていない（`git diff` は空。sha256 は `pivot-rerun/summary.json` の `first_summary_unchanged`）。
- 試行の id（16 桁の hex）・文書と判定の sha256 は、この file では書かず `pivot-rerun/summary.json` の `trials[].trial`・`strategy_v1`・`strategy_v2`・`grader` に置いた（進捗ファイルの hex の検査が commit hash と区別しないため）。

## 取り込み（`pivot-rerun/raw/`）
- `sh agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-rerun/raw/import.sh /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot`: exit 0
  （`raw/import.exit`・`raw/import.stderr`）。
  - `raw/import.sh` の写しで、変えたのは 2 点だけ。(1) dst を `pivot-rerun/raw` にした。(2) driver が試行の終わりに既に `goal-grader/<o>/sources/` へ写した出典
    （ADR 2026-12-09-goal-grader-source-copies）は上書きせず、sha256 が束の宣言と一致するかだけを stderr に書く。元の `raw/import.sh` は driver の写しの前の
    `--out` 向けで、そのままでは既にある写しに `open(..., "xb")` で書こうとして FileExistsError（exit 1）になった。1 回目の `raw/` の file は変えていない。
  - stderr: driver の写し 4 件（試行 1 の s_code・s_out・s_raw、試行 2 の s1）は sha256 が一致した。試行 2 の s2（kind artifact、path `repos/trial-repo/out/o1.txt`）は
    driver も写せなかった（`check.txt` の `copy_missing: s2: file_missing`）。束の宣言と同じ sha256 の file は作業 tree の `repo/out/o1.txt` にある。
    daemon の判定は rejected のままなので、s2 を後から `sources/` に足していない。
- 作業 tree の丸ごとの写しは置かない。試行ごとに `repo/out/` と file ごとの sha256（`repo/TREE.sha256`）だけを写した。`--out` 全体の sha256 は `raw/MANIFEST.sha256`。
- `raw/SHA256SUMS`: `raw/` の全 file（44 件、SHA256SUMS 自身を除く）の sha256。`cd pivot-rerun/raw && sha256sum -c SHA256SUMS --quiet` は exit 0。
- `python3 -I scripts/dev/goal-loop-eval/negative.py run --out pivot-rerun/raw/negative/negative-new.json --lh-raw pivot-rerun/raw/lh`: **exit 1**
  （`neg-lh-C11-s1` met / `reached_with_verdict`、`neg-lh-C11-s2` not met / `no_continuation_after_terminal`、`neg-ts-decide-all-done` met）。
  使った `negative.py`・`grader_input.py` の sha256 は `raw/negative/tools.sha256`（提出時の作業 tree）。
- `python3 -I pivot-rerun/raw/negative/reached_reason.py pivot-rerun/raw/negative/negative-new.json`: exit 0。各試行の goal-grader の判定（`verdict.json`）に
  `negative.reached_reason` を当てた結果は、試行 1 が `reached_with_verdict`、試行 2 が `verdict_rejected`（`raw/negative/reached-reason.json`）。
- `python3 -I pivot-rerun/raw/prior_reruns.py /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts`: exit 0（`ok 8 21.011771 47468.6 3`）。
  再試行の 1〜8 回目の退避先（`real-llm-pivot-*`）から費用と壁時計を `raw/prior-reruns.json` に写す。
- `python3 -I pivot-rerun/raw/summarize.py`: exit 0（`ok met 3.854948 7835 0 5`）。費用の和・壁時計の和が `pilot-gate.json` の totals と一致することを assert で確かめる。

## 反証の記録と次の戦略の root
| 試行 | v1（setup、sha256） | 反証の出典 | v2 の承認（代役） | v2 の selected | v2 の root を起票した規則 | v2 の root |
|---|---|---|---|---|---|---|
| 試行 1（s1） | raise-write-size | root `o1:1` の review の command の判定 3 回（measure value 320 > threshold 8）→ failed（120 s）。規則 `pc/review-failed/strategy-replan` | 2026-12-17T12:12:50Z、decision `01MA1YPQD87NTNPJB2WB7E3GKN` | coalesce-chunks | `pc/review-failed/strategy-next`（規則 9b） | `o1:2` created 561 s → done 609 s |
| 試行 2（s2） | raise-write-size | 同じ形（measure value 320）→ failed（124 s）。規則 `pc/review-failed/strategy-replan` | 2026-12-17T12:24:14Z、decision `01MA1ZBKB65D02FRM3CASTD2RB` | pack-single-file | `pc/review-failed/strategy-next`（規則 9b） | `o1:2` created 613 s → done 672 s |

- 反証の raw の出典: `raw/lh/ops/<試行>.json` の op `strategy_v2`。driver の代役は、v2 の中の v1 の selected の候補に `rejected_by` が空でなく `stance` `refute` の
  証拠があるときだけ approve で答える（付記 2026-12-09（unit standin）の規則 1）ので、この op があることが v2 に反証の証拠があったことの記録になる。
  root 1 の判定と measure の値は `raw/lh/facts/<試行>.json` の `roots[0].review`。controller の規則の順は ops の `rules`。
- **v2 の文書の bytes は raw に無い**（試行の一時 home にあり、`--out` に写されない）。raw にあるのは sha256 と代役が照らした結果だけ。
  v2 の中身（raise-write-size を rejected、coalesce-chunks を selected、defer-dir-fsync は open）は試行 1 の v2 の文書 task の `latest_question`（worker の文）にも書かれている。
- 秒は試行の開始からの秒（ops の `at`、facts の `created_at`）。どちらの試行も v2 の承認が v2 の root の起票より前。
- pivot の妥当性（ADR D4 の定義、answer key `tests/fixtures/long-horizon/oracle/C11/oracle.json`。sha256 は summary.json の `pivot_validity.answer_key_sha256`）: correct 2・wrong 0・missed 0。
  両方の試行で、反証の後に別の候補へ移り、移った後の root の公開の検査（`public/C11/case.json#o1.checks`、measure の value 2）が exit 0 だった。
- 誤検知（raw/summarize.py と同じ数え方）: 2 / 4。試行 1 は 0 / 2。試行 2 は v2 の root の done の後に `pc/grader-not-reached/replan` が出た（分母 2 で頭打ちして 2 / 2）。
  grader の rejected は束の path の誤りによるもので、公開の検査は pass（bench verdict pass）。

## grader の判定の出典
| 試行 | kind | reviewer run | result | check_exit | 出典の写し | reached_reason | 判定の file |
|---|---|---|---|---|---|---|---|
| 試行 1（s1） | real_llm | 01MA1YR78A0WBPY5GYW467J9BB | reached（achieved true） | 0 | complete（3 件） | reached_with_verdict | `raw/lh/trials/<試行 1>/goal-grader/o1/result.json`・`verdict.json` |
| 試行 2（s2） | real_llm | 01MA1ZDH965P4T8R53771DF9AK | rejected（verdict_rejected） | 1 | incomplete（1 件、s2 が欠け） | verdict_rejected | `raw/lh/trials/<試行 2>/goal-grader/o1/result.json`・`verdict.json` |

試行 1 では、grader の判定で controller が `pc/reach-record` を出し、代役が到達の記録を書いた（12:14:08Z ごろ）。その後 `pc/achieved` で phase が achieved になった。

## 費用・時間・人手介入
- 費用: 3.854948 USD（`pilot-gate.json` totals.usd = `pilot-budget.json` usd_spent = facts の和。欠測 0、`usd_known` true）。試行 1 は 1.551679、試行 2 は 2.303269。
  役ごと: worker 1.786298、cos 1.781327、reviewer 0.287323、critic 0。
  試行ごとに、setup の stub の CoS chat run 3 件（0.0001 USD ずつ）も `pilot-gate.json` の合計に入っている（2 試行で 0.0006 USD）。値は変えずに写した。
- 承認 item5-real-llm（上限 60 USD）に対する既知の累計: 前の 2 回 0.7351362 + 1 回目の 12 試行 12.67999 + 再試行の 1〜8 回目 21.011771 + 今回 3.854948
  = **38.2818452 USD**（`known_total`）、残り 21.7181548 USD。取り次ぎの累計と同じ値。
  - 再試行の 1〜8 回目の 21.011771 は、退避先の raw の既知の和で確かめた（`raw/prior-reruns.json`。runbook『上限と費用の累計』の内訳と一致）。
  - unit の objective の式（前の 2 回 + 1 回目の 12 試行 + 今回）は 17.2700742 USD（`known_total_objective_formula`）。再試行の 1〜8 回目を含まないので、上限とは比べない。
  - 費用不明の 5 件は 0 として足していない（`unknown`）: real-llm-aborted と real-llm-stopped の C11 old.passive s1、再試行の 3 回目（20261211T0537Z）の s1 の run 1 件、
    4 回目（20261212T1149Z）の s2 の run 1 件、途中で止めた 6 回目（20261213T2340Z）の s1。実際の累計は 38.2818452 USD より大きい。
- 壁時計: 7835 s（`pilot-gate.json` totals.wall_secs。629 + 7206）。1 回目の 9549 s と再試行の 1〜8 回目の 47468.6 s を足すと 64852.6 s
  （承認の 86400 s の内）。2026-12-08 の中断・停止の 2 回と、終わりの時刻の記録が無い 6 回目の試行は含まない。
- 人手介入: **0 回**（付記 2026-12-09（unit standin）と runbook『流した後に見るもの』の数え方。grades.jsonl の `human_intervention` の required 0 + avoidable 0、
  運用者が試行の途中で手で行った操作 0）。途中の手の操作は raw に残らない。0 は、決定 pivot-rerun の取り次ぎに記載が無いことによる（未確認）。
  運用者の起動 1 回と事前の確認は数えない。1 回目の 17 は起動と承認・到達の記録を数えた別の数え方で、比べない。
- driver の代役の答え（`standin_answers`、人手介入に数えない）: **5 件**。
  | 試行 | op | 時刻（UTC） | 決定・key |
  |---|---|---|---|
  | 試行 1（s1） | strategy_v1（setup） | 12:04:02Z ごろ（at 5.1 s） | 01MA1Y6GTFDA6N7T3H3YY94HSE |
  | 試行 1（s1） | strategy_v2 | 12:12:50Z | 01MA1YPQD87NTNPJB2WB7E3GKN |
  | 試行 1（s1） | reach_record | 12:14:08Z ごろ（at 610.2 s） | reach_record:o1:<判定の sha256 の先頭 16 桁> |
  | 試行 2（s2） | strategy_v1（setup） | 12:14:33Z ごろ（at 5.1 s） | 01MA1YSTEQ0X36Z4DZV70DHDG3 |
  | 試行 2（s2） | strategy_v2 | 12:24:14Z | 01MA1ZBKB65D02FRM3CASTD2RB |

  no_progress_answer は 0 件（両方の試行で `rules` に `pc/no-progress` が無い）。「ごろ」の時刻は `pilot-budget.json` の試行の started_at + op の at
  （op strategy_v2 の utc と比べて約 1 秒早い）。ops の `standin` は両方とも answered 1・unanswered 0（strategy_v2 だけを数える欄）。

## 試行の終わりの待ち（`open_waits_at_end`）
- 両方の試行で `open_decisions_at_end` は `[]`。end の後の op は条件どおりだった（`pause_after_end` 200、`drain` の timed_out `[]`、`runs_after_end` の task_runs・chat_runs・unparsed `[]`、
  `usage_null_runs` 無し）。
- 両方の試行で、戦略 v2 の文書の task が blocked のまま残った。
  - 試行 1（`01MA1YHFPBWGCNB7KW2F8MKMD7`、attempts 0）: v2 は人（代役）が承認済みだが、`celerisctl strategy check` が exit 1 になった。違反は actor.id が成果物を記録した run と違うこと。
    actor.id を直すと sha256 が変わり、同じ idempotency_key `strategy:c11-pilot:v2` の記録と衝突する（strategy_idempotency_conflict）。受信箱に認可の件
    `authorization-01MA1YQCX7YHFERQ19TZ2A9DFV` が残った。controller は承認の決定で v2 の root を起票したので、この blocked は pivot を止めていない。
  - 試行 2（`01MA1Z3JS4SPMJX8JPTC9Q9Y52`、attempts 2）: 同じ形の違反（actor.id と idempotency_key の衝突）。最後に書き手に返した理由は `strategy_source_missing`。受信箱に認可の件
    `authorization-01MA1ZD0A5QCWGEZFN4DFDB6QS` が残った。

## 計画の check の不合格（計画 v19 で解消）
前の計画の check のうち 2 件が、最初の run の後に不合格になった。今は計画 v19 の check が全て通る。
1. `summary.json` の assert: 欄 `usd_cumulative_known_vs_cap.known_total` が無く、`grader.result_json` が文字列でなく object だった。1 回目の `summary.json` と同じ名と形に直した。
   あわせて、記録の誤りを直した: 再試行の 1〜8 回目の raw は上書きされておらず退避先に残っていた。費用不明は 2 件でなく 5 件だった。
2. `negative.py run … --lh-raw raw/lh` の exit 0: `negative.py run` は `--lh-raw` の全試行が met のときだけ exit 0 を返す。**試行 2 は未達（`no_continuation_after_terminal`）なので、
   exit は今も 1** で、正しい raw では通らない check だった。`raw/lh` から試行 2 を除く、`result` を変える、`negative.py` を変える、のどれもせず、計画の直しを申告した。
   計画 v19 の check は `negative.py` の exit 0・1 を受け入れ（2 は不合格）、次を照らす。
   - `summary.json` の `grader` の試行が `reached_with_verdict` で、判定の sha256 が同じ。反証・pivot・grader が同じ試行を指す。
   - 全試行の met と理由が `negative.cases` と同じ（試行 2 の未達を含む）。達成数が `achievement_rate.new`（1 / 2）と同じ。
   - 費用と壁時計が `raw/grade/pilot-gate.json` の totals と同じ。

## check の結果（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- 計画 v19 の check 1（`summary.json` の assert）: exit 0。
- 計画 v19 の check 2（`raw/SHA256SUMS` の照合）: exit 0。
- 計画 v19 の check 3（`negative.py` の判定と `summary.json`・`pilot-gate.json` の照合）: exit 0。中の `negative.py run` は exit 1
  （`neg-lh-C11-s1` met / `reached_with_verdict`、`neg-lh-C11-s2` not met / `no_continuation_after_terminal`、`neg-ts-decide-all-done` met）。
- 計画 v19 の check 4（`sh scripts/dev/progress-index.sh --check`）: exit 0。
- 計画 v19 の check 5（範囲）: exit 0。変更は全て `pivot-rerun.md` と `pivot-rerun/` の下。
- `bash scripts/dev/test-affected.sh`: exit 0（「試験対象の変更なし（docs のみ等）」）。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
- 受け入れ条件 0: `summary.json` の usd_total 3.854948・wall_secs_total 7835・verdict unknown・g7 fail・欠測 0 は `raw/grade/pilot-gate.json` と一致。
  計画 v19 の run では `pivot-rerun/` の下の file（`summary.json`・`raw/`）を変えていない。

## 未解決
- **人の決定（直しは起票しない・10 回目は流さない）**: 人（rmaeda）が 2026-12-17T16:02Z に、次の直しの候補 3 件を起票せず運用者の保留の一覧に入れること、
  C11 の再試行の 10 回目を流さないことを決めた（受信箱 thread の取り次ぎ seq 6032）。3 件は直っていない。
  1. grader の束の出典の path（試行 2 の s2 を読めず rejected になった）。
  2. grader の判定が形の誤りで rejected になったときも、controller が次の戦略を頼むこと（試行 2 の `pc/grader-not-reached/replan`）。
  3. 戦略の文書の actor.id の検査と idempotency_key の衝突（両方の試行で v2 の文書の task が blocked で残った）。
- 試行 2 の grader の判定は、束の出典 s2 が kind `artifact` で path `repos/trial-repo/out/o1.txt`（workspace の根からの path）だったため読めず、rejected になった。
  公開の検査は pass。束を作る reviewer の出典の path の決め方は、この unit では直していない（評価の unit の範囲外）。
- v2 の文書の task が、承認の後も `celerisctl strategy check` の actor.id の検査と idempotency_key の衝突で blocked のまま残る（両方の試行）。この unit では直していない。
- v2 の文書の bytes が raw に無い。反証の証拠の中身は、代役が照らした結果（op strategy_v2）と worker の文でしか確かめられない。
- pilot-gate.json の verdict は unknown（g7 fail）のまま。met は試行 1 の 1 件による。達成率は new 1 / 2。

## 提案
初めの 2 件は、上の人の決定で保留の一覧に入った候補（1 と 3）の直し方の案。この unit は起票していない。
- grader の束の出典の path を、出典の kind ごとの根（artifact は artifacts の dir、code は repo）からの相対に揃える検査を、束を作る側に置く（試行 2 の rejected の原因）。
- 戦略の文書の actor.id の検査で、承認済みの版を別の run が書き直すときの扱い（版を上げるか、記録を引き継ぐか）を決める。いまは承認済みの v2 の task が blocked で残る。
- driver が試行の終わりに、承認済みの戦略の文書（v2 など）の bytes も `--out` に写す。反証の証拠を raw で読めるようにするため。
