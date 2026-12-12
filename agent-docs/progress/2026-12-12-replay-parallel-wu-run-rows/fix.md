---
title: "WU fix: replay が dispatch の遷移の後の WorkerStarted を WU に結び付け、並列の WU の run の work_unit_id・seq を DB と同じに作る"
tasks: [01M9MYR739890D1XF7VD3RYNTA]
unit: fix
status: done
updated: 2026-12-12
---
# WU fix: replay が dispatch の遷移の後の WorkerStarted を WU に結び付け、並列の WU の run の work_unit_id・seq を DB と同じに作る

完了日: 2026-12-12

replay（`task_ops::replay::rebuild_work_units_and_runs`）は、`dispatch` の `WorkUnitTransitioned` が `WorkerStarted` より先に来ても
run をその WU に結ぶようになった。並列の WU（v2）の run の行の `work_unit_id` はその WU の行の id、`seq` はその WU の中の run 番号に
なり、DB と一致する。従来の順（v1）の task と計画を持たない task の run の行は変わらない。run の本番の書き込み（task-core・
task-dispatch の本体）と event の形は変えていない。基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: run を WU に結ぶ event は `dispatch` の遷移（`run_id` を持つ）だけである。v2 の writer は `dispatch` の遷移を
   `WorkerStarted` より先に積むのに、replay は遷移の時点で既にある run の行（`runs.get_mut(rid)`）しか埋めなかった。症状は replay の
   run の差（`check_and_apply_execution` の 2 つ目の戻り値）に出る（記録 `repro.md`）。
2. 責務 owner: replay の run の行の組み立て（`task_ops::replay::rebuild_work_units_and_runs`）。
3. 既存の再利用先: 既存の `dispatch` の枝（v1 の順で run を埋める処理）を、新しい型 `RunSeqs` の `dispatch` に移して両方の順を扱う。
   試験は task-ops の `replay/tests.rs` の helper（`sample_task`・`wu_spec`・`worker_started`・`worker_finished`・`wu_transitioned`）と、
   task-dispatch の repro の試験 2 件・`replay_repair_rows.rs` の `run_diffs`。
4. 選択肢: (A) replay で結び付きを覚え、`WorkerStarted` で当てる。(B) v2 の writer の順を `WorkerStarted` の後に変える。(C)
   `WorkerStarted` に `work_unit_id` を足す。(A) を採った。task の制約（run の本番の書き込みと event の形を変えない）に合い、
   (B) は lease の取得と遷移を 1 トランザクションに置いた ADR-0074 D1.5 を崩し、(C) は event の形を変える。
5. 新しい状態・分岐・fallback・port: replay の中の一時の対応表 1 つ（`RunSeqs.unit_of`: run_id → (WU の行の id, その WU の run 番号)）。
   行がまだ無い run の `dispatch` の結び付きを `WorkerStarted` まで持つために要る。永続の状態・fallback・flag は無し。
6. 撤去対象: `WorkerStarted` の枝の誤ったコメント（「dispatch の WorkUnitTransitioned（WorkerStarted の直後に来る）が来れば埋める」）、
   関数の中の `worker_seq`・`reviewer_seq` の変数（`RunSeqs` の欄に移した。数え方は同じ）、`replay_repair_rows.rs` の
   `replay_rebuilds_the_integration_repair_row_and_its_run` の「run の行を突き合わせない」注記。
7. 不変条件: v2 の WU の run の行は replay でも DB と同じ `work_unit_id` と `seq` を持つ（task-dispatch の repro の試験 2 件、
   `replay_rebuilds_the_integration_repair_row_and_its_run`、task-ops の `parallel_wu_run_rows_bind_runs_dispatched_before_they_start`）。
   v1 の順の run と WU に属さない run の行は変わらない（`parallel_wu_run_rows_keep_runs_dispatched_after_they_start`・
   `parallel_wu_run_rows_leave_runs_of_a_task_without_a_plan`、既存の replay の試験）。

## DB 側の seq の数え方（コードで確かめた）

- v2 の WU の run: task-dispatch `dispatcher/dispatch_run.rs` が task-core `store/execution/work_units.rs` の
  `acquire_work_unit_lease` を呼ぶ。1 トランザクションで WU を `running` にし、`runs` を 1 増やし、`last_run_id` を書き、
  `WorkUnitTransitioned{reason: "dispatch", run_id}` を積む。その後に `dispatch_run.rs` が `WorkerStarted` を積む。
- run の行は task-dispatch `dispatcher/work_units.rs` の `start_work_unit_run` が `run_index_start` で書く。`work_unit_id` は
  `Some(wu.id)`、`seq` は `wu.runs + 1`。`wu` は `dispatch_run.rs` の `current_wu`（gate が返した lease の前の WU の行）なので、
  `seq` は lease の後の WU の `runs`、つまり WU の中の run 番号である。
- v1 の WU の run（`lease_taken == false`）: `start_work_unit_run` が `WorkerStarted` の後に `work_unit_transition` で `dispatch` の
  遷移を積み、同じ `seq = wu.runs + 1` で行を書く。
- 継続・再試行の run: run の終わりで WU が `needs_continuation`（`continue`）か `ready`（`retry`）に戻り（task-dispatch
  `execution_scheduler.rs`）、次の run は同じ `acquire_work_unit_lease`（v2）か `start_work_unit_run`（v1）を通るので、`dispatch` の遷移で
  `runs` が 1 増え、`seq` は 2, 3, … になる（repro の 2 件目の試験で b の `seq` 1・2 を確かめた）。
- WU に属さない run: 計画を持たない task の worker run は `dispatch_run.rs` が `current_run_seq(events) + 1`（task-ops
  `derive.rs`。reviewer 以外の `WorkerStarted` の件数。planner の run と WU の run も数える）、planner run は planner の行の件数 + 1 で
  書く。この task はこれらの数え方に触れない。

## 変えた file

- `crates/task-ops/src/replay.rs`:
  - 新しい型 `RunSeqs`（関数の外）。`start`（`WorkerStarted`）は role ごとの task の通し番号を従来どおり進め、先に来た `dispatch` の結び付きが
    あればその WU の id と run 番号を返す。`dispatch`（遷移）は run の行が既にあればその行に当て、無ければ覚える。説明は型と関数の
    doc comment に書いた。
  - `rebuild_work_units_and_runs` の中は既存の行の置き換えだけ（`worker_seq`・`reviewer_seq` の宣言 → `RunSeqs::default()`、
    `dispatch` の枝の行の書き込み → `run_seqs.dispatch(..)`、`WorkerStarted` の枝の番号付け → `run_seqs.start(..)`）。関数の行は減った。
    関数の doc comment に `RunSeqs` を指す 1 項を足した。
- `crates/task-ops/src/replay/tests/parallel_wu_runs.rs`（新規、`tests.rs` に `mod parallel_wu_runs;`）: events を store に積んで
  `rebuild_work_units_and_runs` を呼ぶ単体試験 3 件。
  - `parallel_wu_run_rows_bind_runs_dispatched_before_they_start`: v2 の段 build（a・b）で a・b の `dispatch` が両方の `WorkerStarted`
    より先に来て（b が先に始まる）、b の 1 本目が `retry`、2 本目も `dispatch` の後に始まる。期待は rb1 = (b, 1)、ra1 = (a, 1)、
    rb2 = (b, 2)。この並びは dispatcher を走らせる試験では決定的に作れない（a・b のどちらが先に `WorkerStarted` を積むかは実行ごとに変わる）。
  - `parallel_wu_run_rows_keep_runs_dispatched_after_they_start`: v1 の順（`WorkerStarted` の後に `dispatch`）で a の 1 本目・継続の
    2 本目は (a, 1)・(a, 2)、reviewer の run は WU 無しの reviewer 1。
  - `parallel_wu_run_rows_leave_runs_of_a_task_without_a_plan`: 計画を持たない task の worker 1・2、reviewer 1・2（交互に並べても番号が
    飛ばない）。
- `crates/task-dispatch/src/dispatcher/tests/replay_repair_rows.rs`: `replay_rebuilds_the_integration_repair_row_and_its_run` の「run の行を
  突き合わせない」注記を消し、repair の run が repair の行に属することと、run の差が空であることを確かめる。module の doc も v2 を含めた。
- `agent-docs/adr/0072-task-execution-decomposition.md`: 末尾に「付記（2026-12-12、並列 WU の run）」を足した（規則・WU に属さない run・
  理由・変えないもの）。

## ADR の付記の場所

- `agent-docs/adr/0072-task-execution-decomposition.md` の末尾の節「付記（2026-12-12、並列 WU の run）: replay は `dispatch` の遷移で run
  を WU に結ぶ（遷移が `WorkerStarted` の前でも後でも）」。
- ADR-0079 ではなく ADR-0072 に書いた理由: 規則の対象は D5 の `runs` 索引（`work_unit_id`・`seq`）と E1 の `run_seq`、E2 の
  「`WorkerStarted` に `work_unit_id` を足さなかった」（run と WU の結び付きを `dispatch` の遷移だけで賄う判断）で、どれも ADR-0072 に
  ある。ADR-0079 の「付記: R1b」16. はこの差を既知として挙げただけなので、付記の背景から参照した（ADR-0079 の本文は変えていない）。

## 証拠（直した後の作業ツリーで実行。基準は `$CELERIS_WU_BASE`）

- 直す前の `replay.rs`（HEAD の版を一時的に戻して）で `cargo nextest run -p task-ops --no-tests=fail -E 'test(/parallel_wu_run_rows_/)'`
  → `3 tests run: 2 passed, 1 failed`。落ちたのは `parallel_wu_run_rows_bind_runs_dispatched_before_they_start`
  （replayed `[("rb1", None, 1), ("ra1", None, 2), ("rb2", None, 3)]`）。従来の順・計画を持たない task の 2 件は直す前も通る
  （結果が変わらないことの確認）。その後 `replay.rs` を直した版に戻した。
- `cargo nextest run -p task-dispatch -p task-ops --no-tests=fail -E 'test(/parallel_wu_run_rows_/) | test(/replay/)'` → exit 0、
  `45 tests run: 45 passed, 2776 skipped`。新しい 6 件（task-dispatch の repro 2 件と `replay_rebuilds_the_integration_repair_row_and_its_run`、
  task-ops の 3 件）を `cargo nextest list` で対象に含むことを確かめた。
- `cargo fmt --all -- --check` → exit 0
- `cargo clippy -p task-ops -p task-dispatch --all-targets -- -D warnings` → exit 0
- `python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base "$(git merge-base HEAD main)" --head worktree --policy-version 1`
  → exit 0、verdict pass、new 0・worsened 0（`rebuild_work_units_and_runs` の `size.responsibility-growth` は existing のまま）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（99 秒）

## test-affected.sh（commit「replay-wu-runs fix: …」の作業ツリーで実行）

- `bash scripts/dev/test-affected.sh` → **exit 0**（1114 秒）。対象は celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・
  task-api・task-dispatch・task-ops・task-worker と web の typecheck+unit（task-ops の変更が web の型の元になるため）。
  - repo health: `verdict=pass exit=0 findings=742 fail_grade=0 new=0 worsened=0 existing=742`、`repo_health_gate: all checks passed`
  - nextest: `7333 tests run: 7333 passed (18 slow), 33 skipped`
  - web: `Test Files 108 passed (108)`、`Tests 777 passed (777)`
- この後に変えたのはこの記録だけ（試験の対象の file は変えていない）。

## 未解決

- replay の planner の run の行は role が `worker`（DB は `planner`）、`seq` が worker の通し番号（DB は planner の行の件数 + 1）のまま
  （コードを読んで確かめた。ADR-0079「付記: R1b」16. の planner の分）。この task の範囲外で、この WU は変えていない。
- 共有の replay の一致の検査（`tree::assert_replay_is_clean`）への run の差の追加は WU shared が持つ。

## 提案

- 無し。
