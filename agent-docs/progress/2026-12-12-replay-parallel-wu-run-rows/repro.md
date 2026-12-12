---
title: "WU repro: 並列の WU の run の行の work_unit_id・seq が replay と DB で食い違うことを、直す前に落ちる試験で示す"
tasks: [01M9MYR739890D1XF7VD3RYNTA]
unit: repro
status: done
updated: 2026-12-12
---
# WU repro: 並列の WU の run の行の work_unit_id・seq が replay と DB で食い違うことを、直す前に落ちる試験で示す

完了日: 2026-12-12

並列の WU（v2）の run の行は、replay で `work_unit_id` が空、`seq` が task の worker run の通し番号になり、DB と食い違う。run の差を
見る試験 2 件（接頭辞 `parallel_wu_run_rows_`）が直す前の HEAD で落ちる（nextest exit 100、TIMEOUT 無し）。基準は `$CELERIS_WU_BASE`。
本体のコードは変えていない（変えたのは試験の file・`tests/mod.rs`・この記録だけ）。

## 実装前 brief

1. 根本原因: v2 の WU の run は `dispatch_run.rs` で `acquire_work_unit_lease` が `WorkUnitTransitioned{reason: "dispatch", run_id}` を
   積んでから `WorkerStarted` を積む。`task_ops::replay::rebuild_work_units_and_runs` は run の行を `WorkerStarted` で
   `work_unit_id: None`・`seq` = task の worker run の通し番号で作り、`dispatch` の遷移はその時点で既にある run の行だけを埋める
   （`runs.get_mut(rid)`）。v2 では遷移の時点で run の行がまだ無いので埋まらない。症状は replay の run の差（`check_and_apply_execution`
   の 2 つ目の戻り値）に出る。
2. 責務 owner: replay の run の行の組み立て（`task_ops::replay::rebuild_work_units_and_runs`）。直しは WU fix が持つ。この WU は
   再現の試験だけを置く。
3. 既存の再利用先: task-dispatch の試験の fixture（`parallel_task`・`v2_wu`・`adopt_v2_plan`・`ParallelWuAdapter`・
   `parallel_dispatcher`・`run_until_idle`）と、`ParallelWuAdapter::with_script` の `Terminal::Error{retryable: true}`（同じ WU の
   2 本目の run を `retry` で決定的に起こす。`scope_checks.rs` の `wu_base_dispatch_case` と同じ終わり方）。
4. 選択肢: (A) 試験で events を手で組んで `rebuild_work_units_and_runs` に渡す。(B) dispatcher を偽のアダプタで走らせ、DB と replay を
   `check_and_apply_execution` で比べる。(B) を採った（production の event の順をそのまま使う。(A) は順を試験が決めてしまう）。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 無し（`replay_repair_rows.rs` の v2 の試験の「run の行を突き合わせない」注記は、直した後に WU fix か shared が外す）。
7. 不変条件: v2 の WU の run の行は replay でも DB と同じ `work_unit_id` と `seq`（WU の中の通し番号）を持つ。試験 2 件が守る
   （直す前は落ち、直した後に通る）。

## 変えた file

- `crates/task-dispatch/src/dispatcher/tests/replay_parallel_wu_runs.rs`（新規）:
  - `parallel_wu_run_rows_match_the_db_after_a_two_unit_stage`: v2 の計画（段 build に WU a・b）を done まで走らせ、replay の run の差の
    うちこの task の分が空であることを確かめる。
  - `parallel_wu_run_rows_number_a_retried_unit_run_within_the_unit`: 同じ計画で b の最初の run を `Terminal::Error{retryable: true}` で
    終わらせ、b が `retry` で 2 本目の run を持つ（DB の b の run の `seq` は 1・2）。replay の run の差が空であることを確かめる。
  - 比較はこの task の run の差の全件（欄を絞らない）。失敗の message は 1 件ごとに WU の key・DB の seq・run id・field・replayed・
    stored を出す。試験の doc に守る不変条件と、既存の試験で検出できない理由（`tree::assert_replay_is_clean` は run の差を捨てる、
    `replay_repair_rows.rs` の v2 の試験は run を比べない、run を比べる v1 の試験は `WorkerStarted` の後に `dispatch` が来る順）を書いた。
- `crates/task-dispatch/src/dispatcher/tests/mod.rs`: `mod replay_parallel_wu_runs;` を `mod replay_repair_rows;` の隣に登録した
  （`cargo fmt` が名前の順で前に置いた）。

## DB 側の数え方（コードで確かめた）

- v2 の WU の run: `dispatch_run.rs` の `acquire_work_unit_lease`（task-core `store/execution/work_units.rs`）が WU の `runs` を 1 増やし、
  `last_run_id` を書き、`dispatch` の遷移を積む。その後に `WorkerStarted` を積む。run の行は `start_work_unit_run`
  （task-dispatch `dispatcher/work_units.rs`）が `work_unit_id: Some(wu.id)`・`seq: wu.runs + 1`（lease の前に読んだ WU の行の `runs`
  に 1 を足す。WU の中の通し番号）で書く。
- 再試行（`retry`）の 2 本目の run も同じ口を通り、DB の `seq` は 2 になる（試験 2 件目で確かめた）。

## 証拠（直す前の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- `cargo nextest run -p task-dispatch --no-tests=fail -E 'test(/parallel_wu_run_rows_/)'` → **exit 100**。
  `Summary 2 tests run: 0 passed, 2 failed, 2127 skipped`。TIMEOUT は無い（各 1.2〜1.4 秒）。
- `cargo fmt --all -- --check` → exit 0
- `cargo clippy -p task-dispatch --all-targets -- -D warnings` → exit 0（この WU は workspace 全体の clippy と test-affected.sh を
  流していない。統合と closeout が流す）

## 差の一覧（直す前の HEAD、run id は実行ごとに変わるので伏せた）

試験 1 件目（WU a・b、各 1 run）:

| WU | DB の seq | field | replayed | stored |
|---|---|---|---|---|
| a | 1 | `work_unit_id` | none | a の行の id |
| b | 1 | `work_unit_id` | none | b の行の id |
| b | 1 | `seq` | 2 | 1 |

試験 2 件目（WU a 1 run、WU b 2 run。b の 1 本目は failed、2 本目は completed）:

| WU | DB の seq | field | replayed | stored |
|---|---|---|---|---|
| a | 1 | `work_unit_id` | none | a の行の id |
| b | 1 | `work_unit_id` | none | b の行の id |
| b | 1 | `seq` | 2 | 1 |
| b | 2 | `work_unit_id` | none | b の行の id |
| b | 2 | `seq` | 3 | 2 |

- `work_unit_id`・`seq` 以外の欄（`status`・`role`・`adapter`・`model`・`usage`・`started_at` など）の差は出なかった。
- WU に属さない run の差は出なかった（この 2 件の fixture は reviewer の run を持たない。DB の run の行は WU の run だけ）。
  そのため試験の比較は欄を絞らず、この task の run の差の全件を見る。
- `seq` の差は task の worker run の通し番号と WU の中の通し番号の違い。並列の a・b のうちどちらが先に `WorkerStarted` を積むかは
  実行ごとに変わりうる（この WU で流した 3 回はどれも a が先）。`work_unit_id` の差は a・b の両方に必ず出るので、どちらの順でも試験は落ちる。

## 未解決

- 直しは WU fix、共有の replay の検査への run の差の追加は WU shared が持つ。

## 提案

- 無し。
