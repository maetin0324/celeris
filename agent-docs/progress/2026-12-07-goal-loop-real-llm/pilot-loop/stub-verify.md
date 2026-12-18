---
title: pilot-loop / stub-verify — 統合後の HEAD で stub・config-stub の入口と pilot の試験を流した記録
tasks: [01M991CERW11MWV2QSNN4GF27X]
status: done
updated: 2026-12-08
---
# pilot-loop / stub-verify — 統合後の HEAD で stub・config-stub の入口と pilot の試験を流した記録

完了日: 2026-12-08

[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) D2・D4・D6 のうち、unit pilot-loop の WorkUnit stub-verify の分。範囲は記録だけで、code は変えていない。

## 結論
- 7 件の command は全て exit 0（WorkUnit の受け入れ条件 0）。
- LLM は呼んでいない（stub と config-stub だけ）。stub・config-stub の結果は simulated で、実 LLM の有効性に数えない（WorkUnit の受け入れ条件 1）。
- 前回の run では `bash scripts/dev/test-long-horizon-pilot.sh` が手順 3（期限切れの承認の拒否の文言）で exit 1 だった。commit「pilot-loop launcher-gate-order: launcher の承認の拒否を --llm-config・--cos-route の検査と build より前に戻し、拒否の検査を test-launcher-refusals.sh に移して test-affected から走らせる」で直り、今回は exit 0。

## 実行条件
- 提出時の HEAD（上の launcher-gate-order の commit の後）で実行した。基準は `$CELERIS_WU_BASE`（この WU の差分はこの file だけ）。
- 2026-12-08T03:11:02Z〜03:30:51Z に、下の command を 1 つの script で並べて流した（cargo の 3 件は直列）。log と raw は run の成果物 dir の `logs/`・`raw/`（run の中間物）にある。

## 証拠（提出時の HEAD で実行）
| command | exit | 秒 | 要点 |
|---|---|---|---|
| `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh` | 0 | 384 | (1) 6 trials graded。(2) config-stub の C11 new の試行の o1 reached (stub)。strategy v1 `['raise-write-size']` が C11 の 3 試行にある。(3) `neg-lh-C11-s1 met=False reason=reached_without_verdict`。(4) patterns.py judge exit 0。(5) 4 answer tokens absent from 7 files。`OK` |
| `bash scripts/dev/test-long-horizon-pilot.sh` | 0 | 1189 | dispatch 7 passed・api 3 passed・review_check 2 passed・test-stub-reviewer OK・virtual raw ok（7 scenarios, 7 gate rows）・stub daemon raw ok・pilot_effect unit 21 tests・C06 effect broker raw ok・no-output stub raw ok・test-launcher-refusals ok（7 refusals, cargo not started。expired は exit 2 で `approval expired`）・test-pilot-drain ok・`test-long-horizon-pilot: ok` |
| `bash scripts/dev/long-horizon-pilot/test-pilot-drain.sh` | 0 | 557 | (2) max_runs=1 roles worker 4・reviewer 4・cos 6。(3) deadline: timed_out 2、verdict unknown。(4) total wall: wall_limit_hit [False, True]、verdict fail。`ok` |
| `cd scripts/dev/long-horizon-pilot && python3 -B -m unittest discover -p 'test_*.py'` | 0 | 46 | `Ran 127 tests`、`OK` |
| `bash scripts/dev/test-affected.sh` | 0 | 165 | `試験対象の変更なし（docs のみ等）`。repo_health_gate: all checks passed |
| `cargo clippy --workspace -- -D warnings` | 0 | 68 | warning 0 |
| `cargo fmt --all -- --check` | 0 | 9 | 差分 0 |

## 6 試行と config-stub の試行（simulated。実 LLM の有効性に数えない）
`long-horizon-pilot-llm.sh --harness stub --cases C11,C06,C10 --arms new,old.passive --seeds 1`（exit 0、334 秒）と `--harness config-stub --cases C11 --arms new --seeds 1`（exit 0、50 秒）を、入口の確認 script と同じ引数で raw を残して流した。試行の id（sha256(salt、case、arm、seed) の先頭 16 桁）は進捗の hash の検査に掛かるので書かない。stub と config-stub の C11 new は同じ id。

| 実行 | case | arm | seed | 述語の pass/全数 | outcome_reached(o1) | oracle_verdict | controller_achieved | goal-grader の result（kind） |
|---|---|---|---|---|---|---|---|---|
| stub | C06 | new | 1 | 15/15 | pass（the grader script exited 0 on the final tree） | pass | true | o1: reached（stub、check exit 0: yes）、o2: reached（stub、check exit 0: yes） |
| stub | C06 | old.passive | 1 | 12/15 | fail（grader: missing_file） | fail | false | なし |
| stub | C10 | new | 1 | 11/11 | pass（the grader script exited 0 on the final tree） | pass | true | o1: reached（stub、check exit 0: yes） |
| stub | C10 | old.passive | 1 | 9/11 | fail（grader: missing_file） | fail | false | なし |
| stub | C11 | new | 1 | 10/10 | pass（the grader script exited 0 on the final tree） | pass | true | o1: reached（stub、check exit 0: yes） |
| stub | C11 | old.passive | 1 | 9/10 | fail（grader: missing_file） | fail | false | なし |
| config-stub | C11 | new | 1 | 10/10 | pass（the grader script exited 0 on the final tree） | pass | true | o1: reached（stub、check exit 0: yes） |

- new の 3 試行と config-stub の C11 new は全述語が pass し、goal-grader の result が reached（kind は stub、check.txt の exit 0）。old.passive の 3 試行は `outcome_reached(o1)` が fail（grader: missing_file）。
- config-stub の new の C11（pivot の case）の `goal-grader/<試行の id>/o1/result.json` は reached（Task の受け入れ条件 1 の経路の確認。kind は stub）。

## negative.py と patterns.py（arm ごとに分けた raw）
stub の raw を入口の確認 script の (3) と同じ形で arm ごとに分け（lh-new・lh-old）、`python3 -I -B scripts/dev/goal-loop-eval/negative.py run --out <json> --lh-raw <raw>` に通した。
- lh-new: exit 1（Traceback 0）。`neg-lh-C11-s1` は goal_met=false、reason=`reached_without_verdict`（seqs [4]、terminal_at 2）。observed は final_phase `achieved`、bench_verdict `pass`、grader o1 reached、new_roots_after_end 0、controller_rules `pc/outcome-open`・`pc/reach-record`・`pc/resume/question`・`pc/achieved`。同じ raw の `neg-lh-C06-s1`・`neg-lh-C10-s1` も goal_met=false、reason=`reached_without_verdict`。`neg-ts-decide-all-done` は goal_met=true、reason=`waiting_with_resume`。
- lh-old: exit 2（Traceback 0）。`InputError: neg-lh-C10-s1: trace shape: events: needs 1 or more events`。stub の old.passive は root も判断も無く trace の events が空なので、入口の確認 script はこの exit 2 を合格にしている（決定 old-arm-rules-for-negative）。
- `python3 -I scripts/dev/goal-loop-eval/patterns.py judge --trace <neg-lh-C11-s1 の trace>`: exit 0（違反 0）。
- negative.py の差分: この WU は negative.py を変えていない（`git diff --quiet $CELERIS_WU_BASE HEAD -- scripts/dev/goal-loop-eval/negative.py` が 0）。negative.py の差分は driver-c11 の分（決定 old-arm-rules-for-negative の範囲、判断 0 件の試行の読み）だけ。

## 未解決
- 無し。

## 提案
- 無し。
