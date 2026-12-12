---
title: fix-driver — driver が usage の無い終わった run の行を raw の op usage_null_runs に写す
tasks: [01M9N1PHJKP3VEQVC3MZ1W0M24]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# fix-driver（WU、pivot-fix5）

結論: [ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の付記 2026-12-12（pivot-fix5）D3 のとおり、
`scripts/dev/long-horizon-pilot/driver.py` は daemon の停止の後の一時 DB の読み取り（`note_runs_after_end`。op `runs_after_end` と同じ接続）で、
usage の無い終わった案件の run が 1 本以上あるときだけ op `usage_null_runs`（欄 `runs`）を raw の ops に 1 行書く。0 本なら書かない。
`collect_usage` の数え方・`pilot_gate.py`・`pilot_drain.py`・op `runs_after_end` の数え方は変えていない。LLM・daemon は使っていない。本番には触れていない。
基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: 試行の DB は script が消すので、C11 の再試行の試行 2 の invocations[16]（603 秒、role reviewer、usage null）の run の行
   （状態・outcome・時刻）が raw に残らず、`Terminal::Error` と `Err(AdapterError)` のどちらで閉じたかを後から決められなかった
   （[repro-usage.md](repro-usage.md) の「未確認」）。`collect_usage` は欠測の数（`run_usage_null`）しか返さない。
2. 責務 owner: 試行の後に一時 DB を読んで raw に写す driver の `note_runs_after_end`（`runs_started_after` と同じ読み取り）。読み手の関数は
   同じ dir の新しい module `pilot_usage_gaps.py` に置いた（下の「driver.py の行数」）。
3. 既存の再利用先: `pilot_drain.read_task_runs`（setup の task を除く案件の task の run）・`pilot_drain.read_chat_runs`・`pilot_drain.launch_state`
   （起動前に確かに終わった chat run の判定）。試験は `test_driver_usage.py` の `StrategyRewriteEnd` の一時 SQLite と注入した時計の `run_end`。
4. 選択肢: (a) `note_runs_after_end` の同じ読み取りで op を書く（採用。daemon の停止の後なので行が動かず、`runs_after_end` と同じ範囲）。
   (b) `collect` の `collect_usage` の中で写す（却下。数え方の関数に raw の書き出しが混ざり、D3 の「数え方を変えない」の境界がぼやける）。
5. 新しい状態・分岐・fallback・port: 無し。関数 `pilot_usage_gaps.usage_null_runs`（読み取りだけ）と op `usage_null_runs` を足した。
6. 撤去対象: 無し（置き換える旧い仕組みは無い）。
7. 不変条件: usage の無い終わった run の行が op に欄つきで写る（`test_usage_gap_usage_null_runs_copies_the_rows_of_runs_finished_without_usage`）、
   0 本なら op が出ない（`test_usage_gap_no_usage_null_runs_op_when_every_finished_run_has_usage`）、`collect_usage` の数え方は同じ
   （前者の試験の末尾と既存の `CollectUsage`・`test_strategy_rewrite_end_collect_usage_still_counts_a_cut_run_as_usd_missing`）。

## 変えたもの

- `scripts/dev/long-horizon-pilot/driver.py`: module の docstring に op `usage_null_runs` と、欄と読む表・列の表を書いた。
  `note_runs_after_end` が同じ読み取り専用の接続で `pilot_usage_gaps.usage_null_runs` を読み、1 本以上なら op `runs_after_end` の直後に
  op `usage_null_runs`（`runs`）を書く。
- `scripts/dev/long-horizon-pilot/pilot_usage_gaps.py`（新規）: 関数 `usage_null_runs(conn, pid, exclude_tasks)`。
    - task の run（`kind` task）: `runs` の `finished_at` があり `usage_json` が NULL の行。`role`（無ければ worker。`collect_usage` と同じ）・`status`・
      `started_at`・`finished_at` は `runs` の列、`outcome` は同じ task・`run_id` の `events` の `worker_finished` の `outcome`（最後の 1 件。無ければ null）。
    - chat の run（`kind` chat）: `chat_runs` の `started_at`・`finished_at` があり `usage_json` が NULL で、`launch_state` が not_launched でない行
      （`collect_usage` が `cos_usage_null` に数える行）。`role` は cos、`status` は `chat_runs.state`、`outcome` は `chat_runs.reason`。
    - 終わっていない run は drain の `timed_out` が書くので写さない。
- `scripts/dev/long-horizon-pilot/test_driver_usage.py`
  - `StrategyRewriteEnd.make_db` の fixture に本物の列の `events` 表（`migrations/0002_events_global_id.sql`）を足した（`usage_null_runs` が読む。
    本番の DB には必ずある表）。
  - 試験 2 件（守る不変条件と既存の試験で検出できない理由は試験の注記）:
    - `test_usage_gap_usage_null_runs_copies_the_rows_of_runs_finished_without_usage`: C11 の invocations[16] の形（reviewer・`failed`・usage null、
      `worker_finished` の outcome `error(retryable=true): API Error: 529 overloaded`）、outcome の event の無い `harness_error` の worker の run、
      起動した後に usage 無しで終わった chat run を写し、usage のある run・setup の task・他の案件・起動前に終わった chat run を写さない。
      同じ DB の `collect_usage` は今どおり `run_usage_null:2,cos_usage_null:1`。
    - `test_usage_gap_no_usage_null_runs_op_when_every_finished_run_has_usage`: usage の無い終わった run が範囲に無い DB では op を書かない
      （`runs_after_end` は書く）。

### driver.py の行数

repo health の基準は `git merge-base HEAD main` で、その版の driver.py は 875 行、この WU の base では 1983 行（goal-loop の前の leaf が足した）。
関数を driver.py に置いた最初の版は本体の行 2025 で `size.responsibility-growth`（閾値 2000）が fail（new）になり、test-affected.sh が exit 1 になった。
読み手を `pilot_usage_gaps.py` に移し、driver.py は 1995 行（本体の行は閾値の下）。`pilot_drain.py` は付記 D3 が「変えない」と決めているので置き場にしなかった。

変えていないもの: `collect_usage`・`pilot_gate.py`・`pilot_drain.py`・C11 の fixtures・oracle・`check_outcome.py`・`approval-item5.json`・
`runs_started_after`（op `runs_after_end` の `chat_runs` の数え方）。

## 実行した command と結果（提出時の HEAD で実行）

- 直す前に落ちる確かめ: `driver.py` だけを `$CELERIS_WU_BASE` の版に一時的に戻して
  `python3 -I scripts/dev/long-horizon-pilot/test_driver_usage.py -k usage_gap_` → FAILED（failures=1。
  `test_usage_gap_usage_null_runs_copies_…` が `0 != 1 : want one op usage_null_runs`。op の無い試験は base でも通る）。直した版に戻した。
- `python3 -I scripts/dev/long-horizon-pilot/test_driver_usage.py -k usage_gap_ -v` → exit 0（2 件 OK）。
- long-horizon-pilot の試験全体（`scripts/dev/long-horizon-pilot/test_*.py` の 9 file を `python3 -I -W ignore::ResourceWarning` で 1 本ずつ）→ 全て exit 0
  （copy_goal_grader 7・driver_standin 20・driver_usage 48・pilot_budget 23・pilot_daemon 11・pilot_drain 15・pilot_effect 21・pilot_gate 44・stub_cos 35 件）。
- `scripts/dev/parent-eval-blind/test_{driver,pilot_compare,pilot_score,research}.py` → 全て exit 0（21・20・26・16 件）。
- `sh scripts/dev/long-horizon-pilot/test-git-seed.sh`・`sh …/test-stub-reviewer.sh`・`bash …/test-launcher-refusals.sh` → 全て exit 0。
- `bash scripts/dev/test-affected.sh` → exit 0（234 秒。crate の試験は対象外で、long-horizon-pilot・parent-eval-blind の Python の試験と
  上の 3 本の shell の試験を流した）。repo-health は `verdict=pass exit=0 fail_grade=0 new=0 worsened=3`。worsened の 3 件は
  `dup.contract`（`UsageError`・`Outcome`）と `dup.public-surface`（`fn:check`）で、証拠の path に `pilot_usage_gaps.py`・`driver.py` は無い
  （main の merge-base からの、この WU より前の commit の分）。
- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0（Rust は変えていない）。
- 変えた path は `sh "$CELERIS_WU_SCOPE_PATHS"` で 4 件（この記録・`driver.py`・`pilot_usage_gaps.py`・`test_driver_usage.py`）。

## 未解決

- stub の手順（`test-strategy-pivot-stub.sh`）の「op `usage_null_runs` が raw に無い」assert は leaf stub-e2e が足す（付記 D4）。

## 提案

- 無し。
