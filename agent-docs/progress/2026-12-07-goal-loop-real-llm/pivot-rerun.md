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
- 1 回目の `summary.json` は変えていない（`git diff` は空。sha256 は `pivot-rerun/summary.json` の `first_summary_unchanged`）。
- 試行の id（16 桁の hex）・文書と判定の sha256 は、この file では書かず `pivot-rerun/summary.json` の `trials[].trial`・`strategy_v1`・`strategy_v2`・`grader` に置いた（進捗ファイルの hex の検査が commit hash と区別しないため）。

## 取り込み（`pivot-rerun/raw/`）
- `sh agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-rerun/raw/import.sh /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot`: exit 0
  （`raw/import.exit`・`raw/import.stderr`）。
  - `raw/import.sh` の写しで、変えたのは 2 点だけ。(1) dst を `pivot-rerun/raw` にした。(2) driver が試行の終わりに既に `goal-grader/<o>/sources/` へ写した出典
    （ADR 2026-12-09-goal-grader-source-copies）は上書きせず、sha256 が束の宣言と一致するかだけを stderr に書く。元の `raw/import.sh` は driver の写しの前の
    `--out` 向けで、そのままでは既にある写しに `open(..., "xb")` で書こうとして FileExistsError（exit 1）になった。1 回目の `raw/` の file は変えていない。
  - stderr: driver の写し 4 件（試行 1 の s_code・s_out・s_raw、試行 2 の s1）は sha256 が一致した。試行 2 の s2（kind artifact、path `repos/trial-repo/out/o1.txt`）は
    driver も写せず（`check.txt` の `copy_missing: s2: file_missing`）、`--out` に無い。
- 作業 tree の丸ごとの写しは置かない。試行ごとに `repo/out/` と file ごとの sha256（`repo/TREE.sha256`）だけを写した。`--out` 全体の sha256 は `raw/MANIFEST.sha256`。
- `raw/SHA256SUMS`: `raw/` の全 file（42 件、SHA256SUMS 自身を除く）の sha256。`cd pivot-rerun/raw && sha256sum -c SHA256SUMS --quiet` は exit 0。
- `python3 -I scripts/dev/goal-loop-eval/negative.py run --out pivot-rerun/raw/negative/negative-new.json --lh-raw pivot-rerun/raw/lh`: **exit 1**
  （`neg-lh-C11-s1` met / `reached_with_verdict`、`neg-lh-C11-s2` not met / `no_continuation_after_terminal`、`neg-ts-decide-all-done` met）。
  使った `negative.py`・`grader_input.py` の sha256 は `raw/negative/tools.sha256`（提出時の作業 tree）。
- `python3 -I pivot-rerun/raw/negative/reached_reason.py pivot-rerun/raw/negative/negative-new.json`: exit 0。各試行の goal-grader の判定（`verdict.json`）に
  `negative.reached_reason` を当てた結果は、試行 1 が `reached_with_verdict`、試行 2 が `verdict_rejected`（`raw/negative/reached-reason.json`）。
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
- 承認 item5-real-llm（上限 60 USD）に対する既知の累計:
  - objective の式（前の 2 回 0.7351362 + 1 回目の 12 試行 12.67999 + 今回 3.854948）: **17.2700742 USD**。
  - 上の式は 2〜8 回目の流し直しの費用を含まない。取り次ぎの累計（pivot-fix8 の後 34.4268972）に今回を足すと **38.2818452 USD**、残り 21.7181548 USD。
    2〜8 回目の 21.011771 USD は取り次ぎの値で、同じ `--out` に上書きされたため、この unit は raw で確かめていない。
  - 費用不明の 2 件（real-llm-aborted と real-llm-stopped の C11 old.passive s1）は 0 として足していない。
- 壁時計: 7835 s（`pilot-gate.json` totals.wall_secs。629 + 7206）。1 回目の 9549 s と足すと 17384 s。2〜8 回目の壁時計は raw に無い（取り次ぎの累計は約 67000 s、未確認）。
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

## check の結果（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `bash scripts/dev/test-affected.sh`: exit 0（約 3 分。「試験対象の変更なし（docs のみ等）」。scripts の unittest 126 件 OK、repo_health_gate all checks passed）。`--list` は空。
- `cargo clippy --workspace -- -D warnings`: exit 0。
- `cargo fmt --all -- --check`: exit 0。
- `sh scripts/dev/progress-index.sh --check`: exit 0（初めは試行の id と sha256 の hex で落ちたので、summary.json の欄の参照に置き換えた）。
- 受け入れ条件 0: summary.json の usd_total 3.854948・wall_secs_total 7835・pilot_gate の verdict unknown と g7 fail・usd_missing 0 が `pivot-rerun/raw/grade/pilot-gate.json` と一致（python で照合して True）。
- `cd pivot-rerun/raw && sha256sum -c SHA256SUMS --quiet`: exit 0。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の path は全て `agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-rerun.md` と `pivot-rerun/` の下。

## 未解決
- 試行 2 の grader の判定は、束の出典 s2 が kind `artifact` で path `repos/trial-repo/out/o1.txt`（workspace の根からの path）だったため読めず、rejected になった。
  公開の検査は pass。束を作る reviewer の出典の path の決め方は、この unit では直していない（評価の unit の範囲外）。
- v2 の文書の task が、承認の後も `celerisctl strategy check` の actor.id の検査と idempotency_key の衝突で blocked のまま残る（両方の試行）。この unit では直していない。
- v2 の文書の bytes が raw に無い。反証の証拠の中身は、代役が照らした結果（op strategy_v2）と worker の文でしか確かめられない。
- 2〜8 回目の流し直しの費用 21.011771 USD と壁時計は、取り次ぎの値で raw では確かめていない。
- pilot-gate.json の verdict は unknown（g7 fail）のまま。met は試行 1 の 1 件による。達成率は new 1 / 2。

## 提案
- grader の束の出典の path を、出典の kind ごとの根（artifact は artifacts の dir、code は repo）からの相対に揃える検査を、束を作る側に置く（試行 2 の rejected の原因）。
- 戦略の文書の actor.id の検査で、承認済みの版を別の run が書き直すときの扱い（版を上げるか、記録を引き継ぐか）を決める。いまは承認済みの v2 の task が blocked で残る。
- driver が試行の終わりに、承認済みの戦略の文書（v2 など）の bytes も `--out` に写す。反証の証拠を raw で読めるようにするため。
