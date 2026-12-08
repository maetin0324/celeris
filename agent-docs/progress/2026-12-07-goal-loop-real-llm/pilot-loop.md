---
title: pilot-loop — 実 LLM の閉ループの pilot の入口（pivot の case C11・失敗パターンの case・grader の設定・承認・runbook。LLM 0 で確かめる）
tasks: [01M991CERW11MWV2QSNN4GF27X]
status: running
updated: 2026-12-08
---
# pilot-loop — 実 LLM の閉ループの pilot の入口（LLM 0 で確かめる）

real-llm-loop（01M985CY47M9DDTT43VJNZPJYG、進捗 [2026-12-07-goal-loop-real-llm](../2026-12-07-goal-loop-real-llm.md)）の子 pilot-loop。
[ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) D2〜D4・D6・D7 の pilot の入口を作った。
WorkUnit ごとの記録は同名 dir の [c11-case](pilot-loop/c11-case.md)・[pilot-budget](pilot-loop/pilot-budget.md)・[driver-c11](pilot-loop/driver-c11.md)・
[launcher-gate-order](pilot-loop/launcher-gate-order.md)・[stub-verify](pilot-loop/stub-verify.md)・[review-fix](pilot-loop/review-fix.md)。この file は WorkUnit approval-runbook が書き、
plan v3 の final review の不合格 2 件（条件 1・4）を直した WorkUnit review-fix が結果と未解決を更新した。
基準は `git merge-base HEAD main`（WU は `$CELERIS_WU_BASE`）。

## 結論
- 実 LLM の pilot を流す準備ができた。流すのは人（運用者）で、手順は [runbook.md](runbook.md)、承認の記録は [approval-item5.json](approval-item5.json)。
  worker は実 LLM を流していない。この task の確認は全て stub・config-stub（LLM 0）で、実 LLM の有効性に数えない。
- pivot の case は C11、失敗パターンの case は C06（`wait-after-answer`）と C10（`refuted-retry`）。runbook の行頭の 2 行 `PIVOT_CASE=C11`・`PATTERN_CASES=C06,C10` に書いた。
- 人の決定: `approval-account-model` = personal-sonnet（人）、`c11-strategy-v1-setup` = setup-fake-harness（CoS の判断）、`old-arm-rules-for-negative` = fix-negative（人）。

## commit（件名）
- pilot-loop c11-case: pivot の case C11（public・oracle・B の手）と C06・C10・C11 の試行ごとの上限、契約の試験
- pilot-loop c11-case: 進捗に提出時の HEAD の検査の結果を書く
- pilot-budget: --seeds と試行の上限・止める条件を pilot_budget.py に置き、pilot の script は呼ぶだけにする
- pilot-loop driver-c11: stub の C11（oracle の手・verify の stdout）、collect の goal-grader の写しと check.txt、入口の確認 script
- pilot-loop driver-c11: 進捗に test-affected と clippy の結果を書く
- pilot-loop driver-c11: C11 の戦略 v1 の setup（stub の文書 task・人の代役の承認・Critic）、2 件目の候補、negative.py の判断 0 件の試行、入口の確認 script の arm の分割
- pilot-loop driver-c11: 進捗に計画の check 2 件と決定の不整合（計画の問題の申告）を書く
- pilot-loop driver-c11: 進捗に run 2 の plan_issue が届かなかった理由と clippy の結果を書く
- pilot-loop driver-c11: replan 後の run 4 で提出時の HEAD の check を再実行し、進捗を done にする
- pilot-loop launcher-gate-order: launcher の承認の拒否を --llm-config・--cos-route の検査と build より前に戻し、拒否の検査を test-launcher-refusals.sh に移して test-affected から走らせる（修復。原因は pilot-budget の commit が承認の検査を `pilot_budget.py init` へ移した際の順の回帰）
- pilot-loop launcher-gate-order: 進捗に原因・直した順・試験を移した理由と check の結果を書く
- pilot-loop stub-verify: launcher-gate-order の後の HEAD で LLM 0 の確認を流し直し、7 件の exit 0 と stub の試行・negative.py の結果を記録する
- pilot-loop approval-runbook: 承認 item5 の記録・人の runbook・ADR D7 の付記・task の進捗を書く
- pilot-loop approval-runbook: 進捗に提出時の HEAD の検査の結果を書く
- pilot-loop review-fix: fixtures に bytecode を書かない import と goal-grader の写し先 trials/<trial>/goal-grader/<o>/
- pilot-loop review-fix: ADR D4 の付記と進捗に原因・直した所・check の結果を書く
- pilot-loop review-fix: 進捗に文書の検査の結果を書き、試行の id を hash と読まれない形にする
- pilot-loop trial-cut: 試行の終わり方 end を ops・facts に書き、launcher が試行ごとの end の行を出して切られた模擬の試行を exit 1 にする
- pilot-loop trial-cut: ADR D4 の付記と進捗に原因・直した所・約 30 秒の空きの出所・check の結果を書く
- pilot-loop trial-cut: 戦略 v1 の setup の daemon を止める前に案件の CoS chat run の drain を待つ（check 3 の stub C11 new の blocked の修正）
- pilot-loop trial-cut: 進捗に check 3 の不合格の原因・SIGSTOP の再現・修正と提出時の HEAD の check 1〜6 の結果を書く
- 統合の commit（integrate wu/c11-case・wu/pilot-budget・wu/driver-c11）

## 受け入れ条件ごとの証拠
0. stub で pivot の case と失敗パターンの case が new・old.passive の両 arm で最後まで流れ、採点できる
   - `bash scripts/dev/long-horizon-pilot-llm.sh --harness stub --cases C11,C06,C10 --arms new,old.passive --seeds 1`: exit 0、6 試行を採点（[stub-verify](pilot-loop/stub-verify.md) の表）。
     new の 3 試行は全述語 pass、old.passive の 3 試行は `outcome_reached(o1)` が fail（grader: missing_file）。simulated。
1. config-stub の new の arm で pivot の case の root の goal-grader/<o>/result.json が reached になる
   - 受け入れ条件 1 と同じ command（out は `${TMPDIR:-/tmp}/glr-cstub-fix`）: exit 0。glob `goal-grader/*/result.json` が
     `trials/<試行の id>/goal-grader/o1/result.json` を見つけ、reached（kind stub、check.txt の exit 0）（review-fix。提出時の HEAD で実行）。
   - plan v3 の final review では不合格だった。driver.py が写しを `--out/goal-grader/<試行の id>/o1/` に書き、glob に一致しなかった（file は reached）。
     review-fix が写し先を `--out/trials/<試行の id>/goal-grader/<o>/` に変え、旧い `--out/goal-grader/` は書かない。ADR D4 は末尾の付記 2026-12-08 で直した。
     stub-verify の記録の path は旧い写し先のまま（その WU の時点の記録）。
2. pilot の script の試験が通る（stub-verify。launcher-gate-order の後の HEAD で実行。review-fix の後の HEAD で下の 2 件を流し直した）
   - review-fix: 条件 2 の command（long-horizon-pilot と goal-loop-eval の `test_*.py` を `python3 -I` で全部）: exit 0、11 file とも OK。
     `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh`: exit 0（新しい写し先・glob・旧い写し先なしを (2) で確かめる）。
   - `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh`: exit 0、`test-real-llm-entry: OK`。
   - `bash scripts/dev/test-long-horizon-pilot.sh`: exit 0、`test-long-horizon-pilot: ok`（test-launcher-refusals ok: 7 refusals, cargo not started）。
   - `bash scripts/dev/long-horizon-pilot/test-pilot-drain.sh`: exit 0。
   - `cd scripts/dev/long-horizon-pilot && python3 -B -m unittest discover -p 'test_*.py'`: exit 0、`Ran 127 tests`、`OK`。
3. 承認の記録が pilot_gate の承認の検査に通り、上限が USD 60・86400 秒・期限 2027-01-31 以内
   - `python3 -I scripts/dev/long-horizon-pilot/pilot_gate.py check-approval --approval agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json --cases C11,C06,C10 --arms new,old.passive`:
     exit 0、`"ok": true`、`max_usd` 60、`max_wall_secs` 86400、`expires_at` `2027-01-31T14:59:59Z`。`--max-wall-secs 86400` を付けても exit 0。
   - `approved_at` は決定 `item5-real-llm` の `answered_at`（`2026-12-06T16:07:43.11459947Z`）を DB（`$CELERIS_RUN_DB`）を `mode=ro` で開いて写した。
     `account`・`model` は決定 `approval-account-model` の答え（`claude_max_personal`・`claude-sonnet-5-5`、answered_at `2026-12-07T20:09:40.476686399Z`）。
4. repo の検査と文書の検査が通る（下の「検査」）。
   - plan v3 の final review では不合格だった。`test_grader_input.py` と `negative.py` が `check_outcome.py` を import して
     `tests/fixtures/long-horizon/grader/__pycache__` を書き、その後の test-affected で `long_horizon_public_contract_manifest_covers_all_fixtures` が落ちた。
     review-fix が 2 file に `sys.dont_write_bytecode = True` を置き、2 つの試験で fixtures の下に `__pycache__` が無いことを確かめる。
     python の試験の後の `cargo nextest run -p celeris-campaign --test long_horizon_public_contract` は 14 件 pass（review-fix）。

## 検査（提出時の HEAD で実行）
review-fix の後の HEAD の検査（test-affected・clippy・fmt・文書の検査）は [review-fix](pilot-loop/review-fix.md) の「検査」にある。下の表は approval-runbook の時点のもの。
2026-12-08T04:14:28Z〜04:18:25Z に、WorkUnit approval-runbook の commit「pilot-loop approval-runbook: 承認 item5 の記録・人の runbook・ADR D7 の付記・task の進捗を書く」の後の HEAD で実行した。

| command | exit | 秒 | 要点 |
|---|---|---|---|
| `sh scripts/dev/check-doc-links.sh` | 0 | 9 | `check-doc-links: ok` |
| `sh scripts/dev/check-adr-numbers.sh` | 0 | 0 | `check-adr-numbers: ok (493 files)` |
| `sh scripts/dev/progress-index.sh --check` | 0 | 1 | `progress-index --check: ok` |
| `pilot_gate.py check-approval`（受け入れ条件 3 の command） | 0 | 0 | `"ok": true`、`problems` 空 |
| `head -2 runbook.md` と `grep` | 0 | 0 | 1 行目 `PIVOT_CASE=C11`、2 行目 `PATTERN_CASES=C06,C10`、`--harness config --approval` の command 1 件 |
| `cargo fmt --all -- --check` | 0 | 9 | 差分 0 |
| `cargo clippy --workspace -- -D warnings` | 0 | 56 | warning 0 |
| `bash scripts/dev/test-affected.sh` | 0 | 162 | `試験対象の変更なし（docs のみ等）`、`repo_health_gate: all checks passed` |

範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path は 4 件（ADR・approval-item5.json・pilot-loop.md・runbook.md）。

## 未解決
- （trial-cut、2026-12-08）plan v4 の final review の条件 1 の `fs=[]` は、config-stub の試行が壁時計で root の作成の前に切られ、launcher が exit 0 を
  返した形と同じだった（review の raw は消えており、切られたことは未確認）。今は driver が試行の終わり方 `end` を記録し、launcher は試行ごとに
  `end=` の行を出して stub・config-stub の `end=wall_limit` を exit 1 にする。root の作成までの約 30 秒は `crates/task-api` の API の wake の
  coalesce（固定 30 秒）によるもので、範囲外のため直していない。前の review の test-affected の exit 100 は再現しなかった。
  また、stub の C11 new の試行が約 10 回に 1 回 `blocked`（root なし）で終わっていた。setup の daemon を案件の CoS chat run の途中で止めていたためで、
  driver が止める前に drain を待つように直した（SIGSTOP で再現と修正を確認）。詳細は [pilot-loop/trial-cut.md](pilot-loop/trial-cut.md)。
- Task の受け入れ条件 4 の command（基準 `git merge-base HEAD main` の test-affected）を python の試験の後に流す確認は、review-fix の WU では
  していない（WU の test-affected は `$CELERIS_WU_BASE` が基準）。統合 integrate-repair と final review が流す。
- 実 LLM の pilot は未実施（人が runbook で流す）。費用・時間・pivot の妥当性・達成率は未計測。
- `docs/ops/project-controller.md` の実 LLM の pilot の段落（「daemon の USD 予算は承認の `max_usd`」）は、unit pilot-budget の後の規則
  （試行の `max_usd_per_day` = min(case の上限, 60 − 実測の和)、`--seeds`・`--total-wall-secs`・止める条件）を反映していない。この WorkUnit の範囲の外なので直していない。
- runbook の `[accounts]` の pool に置く credential を、一時 daemon の claude_code が token の更新で書き換えるかは未確認。runbook では pool を `~/.local/celeris` の外に置き、
  用意の仕方は人が決めるとした。

## 提案
- 親（real-llm-loop）の unit real-eval の前に、決定 `real-llm-pilot-run`（`needed_before: ["real-eval"]`、選択肢 `ran`・`stopped`・`not-run`。ADR D7 の手順 7、runbook の手順 7）を
  人に出す。この WorkUnit の計画には real-eval が無く、`needed_before` で指せないので、ここでは出していない。
- `docs/ops/project-controller.md` の実 LLM の pilot の段落を、ADR の付記 unit pilot-budget と runbook に合わせて直す（後の task）。
