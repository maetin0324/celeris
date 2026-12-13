---
title: stub-e2e — 段 fix の統合後に test-strategy-pivot-stub.sh を流し、直した経路を stub で確かめられるかを記録する
tasks: [01M9PGVBDE0TQCM7S1QCSPPV80]
status: done
completed: 2026-12-13
updated: 2026-12-13
---
# stub-e2e（WU、pivot-fix6）

結論: 段 fix の統合後の code（commit『integrate wu/fix-path (phase fix)』が HEAD）で `test-strategy-pivot-stub.sh` を流し、exit 0 だった
（launcher の壁時計 260 秒）。`runs_after_end` の `task_runs`・`chat_runs` は []、op `strategy_v2` は 1 件（option approve）、`strategy_v2_unanswered`
は 0 件、`grade/pilot-gate.json` の gaps は全て 0。直した経路（planner・人の /3 計画の decisions に `strategy-approve-v2` を書く）は、stub の台本に
小さな場面を足すだけでは起こせない。このため台本は足さず、どの file も code を変えていない（理由は「直した経路を stub で確かめなかった理由」）。直した経路は、
Rust の `v2_question_` の 6 件と、driver の Python 試験 `unanswered_trace_` の 5 件で LLM 0 のまま確かめた。どちらも提出時の HEAD で exit 0。
LLM・本番・userns の試験は使っていない。基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: 段 fix が直した原因は、/3 計画の decisions が戦略文書の検査を通らずに `strategy-approve-v<n>` を開けたこと（repro-path、ADR 付記
   2026-12-13（pivot-fix6）D1）。この WU は直しの後の code を stub の手順で流し、その経路を stub で起こせるかを調べる。
2. 責務 owner: stub の手順は `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh` と `stub_harness.py`（台本）、raw の op は `driver.py`。
3. 既存の再利用先: 既存の stub の手順（C11 new s1、knob `LONG_HORIZON_PILOT_STUB_PIVOT=1`）と、段 fix の試験 `v2_question_*`・`unanswered_trace_*`。
4. 選択肢: (a) 台本に「台本の CoS が compound の task を作り、stub の planner が予約 key の決定を持つ /3 計画を書く」場面を足す。(b) 足さずに理由を書き、
   決定的な再現の試験を証拠にする。(b) を採った。(a) は小さな場面では済まず、既存の assert と driver を変える必要がある（下の 1〜5）。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 無し（この WU は記録だけを足す）。
7. 不変条件: test-strategy-pivot-stub.sh の既存の assert を消さず、弱めない（この WU は script を変えていないので削除行は 0）。C11 の fixtures・oracle・
   `check_outcome.py`・`pilot_gate.py` は変えない。

## 実行した command と結果（提出時の HEAD で実行）

```
d=$(mktemp -d "${TMPDIR:?}/pivot-fix6-stub.XXXXXX")
bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"
```

| 項目 | 結果 |
|---|---|
| exit code | 0 |
| 所要時間 | launcher の壁時計（script の `wall`）260 秒。試行の時間（raw の `wall_secs`）158 秒 |
| 試行 | C11 new s1（launcher の名。raw の `ops/`・`facts/` の file 名が試行の id）、end=achieved、phase=achieved、root_statuses [failed, done]、goal_grader o1 reached |
| rules | `pc/outcome-open`・`pc/review-failed/strategy-replan`・`pc/checkpoint/evaluate`・`pc/checkpoint/act`・`pc/review-failed/strategy-next`・`pc/reach-record`・`pc/resume/question`・`pc/achieved`（`pc/review-failed/retry` は無い） |
| op `strategy_v2` | 1 件。at 114.6 秒、option approve、by human:pilot、sha256 は書き直した v2（`stub_v2_check` の sha256 と同じ）、selected raise-write-size → defer-dir-fsync |
| op `strategy_v2_unanswered` | 0 件。`rejected_unanswered`・`no_progress_unanswered` も 0 件。代役の記録は answered 1・unanswered 0 |
| 文書 task の決定 | `strategy-approve-v2` が 1 件、answered。task は done、`strategy_critic` は pass、`conflict_mentions` は events 0・decisions 0 |
| end と pause | op `end` は 150.0 秒（`runs_after_end.end_utc` 2026-12-13T18:50:16.585Z）。`pause_after_end` は status 200 |
| `runs_after_end` | `task_runs` []（案件の task の run 13 本のうち end の後に始まったもの 0）、`chat_runs` []（CoS の chat run 10 本のうち 0）、`unparsed` [] |
| `grade/pilot-gate.json` totals.gaps | `run_usage_null` 0、`usd_missing` 0、`cos_usage_null` 0、`cos_drain_timeout` 0、`cache_missing` 0 |
| facts | `drain.timed_out` 0（waited_secs 2.0）、op `usage_null_runs` は無い。invocations 23 本（cos 10・worker 7・reviewer 6） |
| `summary.json` の `errors` | [] |

script の最後の行: `test-strategy-pivot-stub: OK (9b: strategy-replan → stub CoS: 422 needs_project → 422 unroutable → v2 task … → strategy_v2 approve
(no idempotency conflict, v2 task done, strategy_critic pass) → strategy-next root 2; end=achieved, o1 reached; 0 runs after end, usd_missing 0, no usage_null_runs)`。

直した経路の決定的な試験（LLM 0）:

```
cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/v2_question_/)'
  Summary 6 tests run: 6 passed, 4346 skipped   exit 0（build を含めて 147 秒）
python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py -v -k unanswered_trace
  Ran 5 tests  OK   exit 0
```

`v2_question_` の 6 件: task-core `execution_plan::tests::v2_question_plan_reserves_prefix_at_both_levels_and_keeps_general_decisions`、task-dispatch
`strategy_doc_type::v2_question::` の `v2_question_planner_plan_must_not_open_unbound_approval`・`v2_question_human_plan_must_not_open_unbound_approval`・
`v2_question_plan_key_must_not_shadow_valid_worker_request`・`v2_question_worker_without_recorded_document_is_returned`、task-ops
`replay::tests::v2_question_replay_keeps_historical_reserved_decision_plan_sequences`。`unanswered_trace_` の 5 件は [driver-trace](driver-trace.md) の (7)。

## 直した経路を stub で確かめなかった理由

stub の手順で直した経路を起こすには、次の 1〜5 が要る。台本に小さな場面を足すだけでは済まない。

1. stub の流れには planner の run が無い。raw の facts の invocations 23 本は cos・worker・reviewer だけ。台本の CoS が作る v2 の文書 task は
   `execution: "atomic"`（`stub_harness.py` の `next_version_task`）で、dispatcher は planner を起こさない。`stub_harness.py` の planner の扱いは
   「そのまま done を返す」だけで、/3 計画（`plan.json`）を書く実装が無い。
2. 計画の経路を起こすには、台本の CoS の task の形を compound に変え、stub に /3 計画を書く planner を足す必要がある。そうすると v2 の文書 task の
   run の構成が変わる（文書を書く run が task の run から WorkUnit の run になる）。既存の assert（`stub_cos_v2_task` の runs・decisions・verdicts、
   `stub_v2_type_rejected`・`stub_v2_check` の task）の前提が変わる。
3. 直した後は、予約 key を持つ計画は採用時に拒まれ、planner に返される（`planner_flow.rs` の `give_up_or_retry_planner`。2 回とも採用できなければ
   人の決定 `plan_invalid`）。代役は `plan_invalid` に答えない。試行を到達させるには、stub の planner が 2 回目に正しい計画を書く台本も要る。
4. 計画が拒まれたことを raw に写す op が driver に無い。driver の `strategy_v2_unanswered` などの op は、開いた決定に代役が答えなかったときだけ書かれる。
   直した後はこの経路で決定が開かないので、op の key・問い・出どころはこの経路では出ない。拒否を raw で確かめるには `driver.py` に読み取りを足す
   必要がある。driver.py はこの WU の範囲の外で、1996 行（`size.responsibility-growth` の閾値 2000 の手前）。
5. op の key・問い・出どころを stub で出すには、開いたまま答えられない決定が要る。その場面は、この試行の既存の assert（`strategy_v2_unanswered` 0 件、
   `rejected_unanswered` 0 件、end=achieved）と両立しない。別の試行にするには launcher か driver に knob を足す必要がある。

C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py` を変えずに済む可能性はあるが、未確認。2 と 4 は既存の assert の前提と driver を変える。
Objective の「台本に小さな場面を足すだけで確かめられるなら」に当たらないので、足していない。直した経路の証拠は上の決定的な試験とする。
`v2_question_planner_plan_must_not_open_unbound_approval` と `v2_question_human_plan_must_not_open_unbound_approval` は、planner と人の計画が
文書を名指さない問いで戦略承認を開かないこと（計画が拒まれること）を確かめる。`unanswered_trace_*` は、代役が答えなかった決定の op に key・問い・出どころ
（planner・worker・daemon・controller、task と run）が出ることを確かめる。

## 範囲と保護した path の検査

- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path はこの記録だけ。`test-strategy-pivot-stub.sh`・`stub_harness.py`・`driver.py` は変えていない
  （script の削除行 0）。
- 保護した path: `git diff --quiet $CELERIS_WU_BASE -- tests/fixtures/long-horizon scripts/dev/long-horizon-pilot/pilot_gate.py scripts/dev/goal-loop-eval
  agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json` は exit 0。`git diff --quiet HEAD -- scripts/dev/long-horizon-pilot` も exit 0。

## 検査（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`、同期は無し）

- `bash scripts/dev/test-affected.sh --list`: exit 0、対象の crate は無い（出力 0 行）。
- `bash scripts/dev/test-affected.sh`: exit 0、165 秒。repo-health は verdict=pass（fail_grade 0、new 0）。検査器の 126 試験と gate の検査 7 件が通過。
  記録だけの変更なので crate の試験は対象外（「試験対象の変更なし（docs のみ等）」）。
- `cargo clippy --workspace -- -D warnings`: exit 0、59 秒。`cargo fmt --all -- --check`: exit 0。
- `sh scripts/dev/progress-index.sh --check`: exit 0。`sh scripts/dev/check-doc-links.sh`: exit 0。

## 未解決事項

- 直した経路（計画の予約 key の拒否）は stub の手順では確かめていない（上の理由）。実 LLM の試行での確認もしていない（この task は実 LLM の run を起こさない）。
- 実 LLM の試行 2 で消えた DB の決定の出どころは未確認のまま（repro-path と同じ）。次の実 LLM の試行では、driver-trace の op が出どころを raw に残す。

## 提案

- stub の手順で計画の経路を確かめるなら、別の knob の試行として計画する。中身は、台本の CoS が compound の task を作る場面、stub の planner が 1 回目に予約 key の
  計画・2 回目に正しい計画を書く場面、driver が計画の拒否（planner に返された理由）を op に写す読み取りの 3 つ。driver.py は行数の閾値の手前なので、
  置き場は計画で決める。

## 本番への移行

この WU は記録だけを足した。本番操作・DB の変更・設定の変更は無い。task 全体の移行は closeout が pivot-fix6.md に書く。

## commit

- `pivot-fix6 stub-e2e: record stub run and why the plan path is not staged in the stub`
- `pivot-fix6 stub-e2e: record check results`
