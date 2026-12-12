---
title: replay が並列の WU の run の行の work_unit_id・seq を DB と同じに作る
tasks: [01M9MYR739890D1XF7VD3RYNTA]
status: done
updated: 2026-12-12
---
# replay が並列の WU の run の行の work_unit_id・seq を DB と同じに作る

完了日: 2026-12-12

依頼は人（rmaeda）の 2026-12-12T11:01:00Z の依頼（operator が取り次ぎ、chat message 01M9MYKKGH6273CR5K3P6R4V3H）。中身は task
01M9KX271JWQ2J70GVM3FYBFHW の進捗 [2026-12-12-replay-daemon-repair-rows](2026-12-12-replay-daemon-repair-rows.md) の「提案」 3
（同じ進捗の「未解決」の 3 つ目）。規則と理由は [ADR-0072](../adr/0072-task-execution-decomposition.md) の
「付記（2026-12-12、並列 WU の run）」（以下「付記」）。WU ごとの記録は
[repro.md](2026-12-12-replay-parallel-wu-run-rows/repro.md)・[fix.md](2026-12-12-replay-parallel-wu-run-rows/fix.md)・
[shared.md](2026-12-12-replay-parallel-wu-run-rows/shared.md)。基準は `git merge-base HEAD main`。

## 結論

- replay（`task_ops::replay::rebuild_work_units_and_runs`）は、`WorkUnitTransitioned{reason: "dispatch", run_id}` が `WorkerStarted` より
  先に来ても run をその WU に結ぶ。並列の WU（v2）の run の行の `work_unit_id` はその WU の行の id、`seq` はその WU の中の run 番号になり、
  DB と一致する。実装は `replay.rs` の新しい型 `RunSeqs`（replay の中だけの一時の対応表 run_id → (WU の行の id, WU の run 番号)）。
- 従来の順（v1。`WorkerStarted` の後に `dispatch`）の task と、計画を持たない task の run の行は変わらない（直す前も後も通る試験 2 件と、
  既存の replay の試験で確かめた）。
- 共有の replay の一致の検査 `tree::assert_replay_is_clean`（task-dispatch の試験）と同類の helper 4 つに run の差の確認を足した。
  task-dispatch の 3 つは WU に属す run に範囲を絞った（全件で比べると WU に属さない run の既知の差で 113 件が落ちるため）。
- run の本番の書き込み（task-core・task-dispatch の本体）と event の形は変えていない。本体で変えた file は `crates/task-ops/src/replay.rs`
  だけ。

## 記録の要点

### repro（[repro.md](2026-12-12-replay-parallel-wu-run-rows/repro.md)）

- 試験: task-dispatch `dispatcher/tests/replay_parallel_wu_runs.rs` の 2 件。dispatcher を偽のアダプタで走らせ、v2 の計画（段 build に
  WU a・b）の run の行を `check_and_apply_execution` の run の差で DB と比べる（欄を絞らず全件）。
  - `parallel_wu_run_rows_match_the_db_after_a_two_unit_stage`（a・b 各 1 run）
  - `parallel_wu_run_rows_number_a_retried_unit_run_within_the_unit`（b の 1 本目を `Terminal::Error{retryable: true}` で終え、`retry` の
    2 本目を持つ）
- 直す前（commit「replay-wu-runs repro: …」の HEAD）:
  `cargo nextest run -p task-dispatch --no-tests=fail -E 'test(/parallel_wu_run_rows_/)'` → **exit 100**、
  `2 tests run: 0 passed, 2 failed`（TIMEOUT 無し）。差は a・b の全 run の `work_unit_id`（replayed none）と、b の `seq`
  （1 件目: replayed 2 / stored 1。2 件目: replayed 2・3 / stored 1・2）。他の欄の差は無かった。

### fix（[fix.md](2026-12-12-replay-parallel-wu-run-rows/fix.md)）

- 直した後: `cargo nextest run -p task-dispatch -p task-ops --no-tests=fail -E 'test(/parallel_wu_run_rows_/) | test(/replay/)'`
  → **exit 0**、`45 tests run: 45 passed`。
- task-ops の単体試験 3 件（`replay/tests/parallel_wu_runs.rs`）を足した。直す前の `replay.rs` に戻して流すと
  `3 tests run: 2 passed, 1 failed`（nextest exit 100）。落ちたのは `parallel_wu_run_rows_bind_runs_dispatched_before_they_start`
  （replayed `[("rb1", None, 1), ("ra1", None, 2), ("rb2", None, 3)]`、期待は rb1 = (b, 1)、ra1 = (a, 1)、rb2 = (b, 2)）。
  `parallel_wu_run_rows_keep_runs_dispatched_after_they_start`（v1 の順）と `parallel_wu_run_rows_leave_runs_of_a_task_without_a_plan`
  （計画を持たない task）は直す前も後も通る（結果が変わらないことの確認）。
- `replay_repair_rows.rs` の `replay_rebuilds_the_integration_repair_row_and_its_run` の「run の行を突き合わせない」注記を消し、run の差が
  空であることを確かめるようにした。

### DB 側の seq の数え方（fix がコードで確かめた）

- v2 の WU の run: task-dispatch `dispatcher/dispatch_run.rs` が task-core `store/execution/work_units.rs` の `acquire_work_unit_lease` を
  呼ぶ。1 つのトランザクションで WU を `running` にし、`runs` を 1 増やし、`last_run_id` を書き、`dispatch` の遷移を積む。その後に
  `WorkerStarted` を積む。
- run の行は task-dispatch `dispatcher/work_units.rs` の `start_work_unit_run` が `work_unit_id: Some(wu.id)`・`seq: wu.runs + 1` で書く
  （`wu` は lease の前に読んだ WU の行）。したがって `seq` は WU の中の run 番号。継続（`continue`）・再試行（`retry`）の run も同じ口を
  通るので 2, 3, … になる。
- v1 の WU の run は `start_work_unit_run` が `WorkerStarted` の後に `dispatch` の遷移を積み、同じ `wu.runs + 1` で書く。
- WU に属さない run: 計画を持たない task の worker run は `current_run_seq(events) + 1`、planner run は planner の行の件数 + 1。
  この task はこれらに触れていない。

### shared（[shared.md](2026-12-12-replay-parallel-wu-run-rows/shared.md)）

- 足した範囲:
  - task-dispatch `tree.rs` の `assert_replay_is_clean`・`tree_branches.rs` の `assert_replay_is_clean`・
    `tree_decisions/needed_before_hold.rs` の `assert_replay_is_clean_but`: WU に属す run（DB か replay の行に `work_unit_id` がある run）の
    差が空であること。新しい helper `tree::wu_run_replay_mismatches`。
  - task-ops `external_deps_tests.rs`・task-api `tests/tree_adopt.rs` の `assert_replay_is_clean`: run の差の全件が空であること
    （run の行を書かない fixture）。
  - celeris `delivery/tests.rs` の `assert_replay_is_clean` は既に全件を確かめていたので変えていない。
- 全件にできない理由: task-dispatch の helper に全件の確認を一時的に足すと `cargo nextest run -p task-dispatch --no-fail-fast` →
  exit 100、`2129 tests run: 2016 passed, 113 failed`。差 218 行は全て WU に属さない run の既知の 2 つの差（planner run の `role`・`seq`
  〈ADR-0079「付記: R1b」16.〉と、計画を持たない task の worker run の `seq` が DB で 1 大きい差）で、WU に属す run の差は 0 件だった。
- 範囲を絞った後: `cargo nextest run -p task-dispatch --no-fail-fast` → exit 0、`2129 tests run: 2129 passed`。

## ADR の付記の場所

- `agent-docs/adr/0072-task-execution-decomposition.md` の末尾の節「付記（2026-12-12、並列 WU の run）: replay は `dispatch` の遷移で run を
  WU に結ぶ（遷移が `WorkerStarted` の前でも後でも）」。背景・1. 規則・2. WU に属さない run は従来どおり・3. 理由・4. 変えないもの。
- ADR-0079 ではなく ADR-0072 にした理由（fix.md）: 規則の対象が ADR-0072 の D5 の `runs` 索引、E1 の `run_seq`、E2 の「`WorkerStarted` に
  `work_unit_id` を足さなかった」判断だから。ADR-0079 の本文は変えていない。

## 変更（commit の件名）

- `replay-wu-runs repro: 直す前に落ちる試験（並列の WU の run の行の work_unit_id・seq を replay と DB で比べる）`
- `replay-wu-runs fix: replay が dispatch の遷移の後の WorkerStarted を WU に結び付け、並列の WU の run の work_unit_id・seq を DB と同じに作る`
- `replay-wu-runs fix: 記録に test-affected.sh・clippy の結果を書く`
- `replay-wu-runs shared: 共有の replay の一致の検査（tree::assert_replay_is_clean ほか）に WU に属す run の差の確認を足す`
- `replay-wu-runs shared: 記録に test-affected.sh の結果を書く`
- `replay-wu-runs closeout: task の進捗に依頼の出どころ・repro/fix/shared の要点・ADR の付記の場所・変えていないもの・本番への移行を書く`
- `replay-wu-runs closeout: 進捗に提出時の HEAD の検査（test-affected.sh・clippy・fmt・文書の検査）の結果を書く`
- ほかに celeris の統合の commit（`integrate wu/<key> (phase <stage>)`）。

## 変えていないもの

- run の本番の書き込みと event の形: `git diff --name-only $(git merge-base HEAD main) HEAD -- crates/task-core crates/task-dispatch/src
  ':!crates/task-dispatch/src/dispatcher/tests' crates/celeris/src crates/task-api/src` → 出力 0 行。
  `crates/task-core/src/model/events.rs`・`crates/task-core/migrations`・`docs/` も差分 0 行。基準からの差分で試験でも文書でもない file は
  `crates/task-ops/src/replay.rs` だけ。
- 本番の DB・config・release・daemon: この task の run はどれも触れていない（変えたのは repo の file だけ。上の差分の 15 file）。
- goal-loop の task（01M9297Q5X48W0KRTP7Q02MFMS とその子孫）と、その branch・決定・WU: 触れていない。差分と commit の件名に
  この id は出ない（`git diff … | grep -c 01M9297Q5X48W0KRTP7Q02MFMS` → 0、`git log --format=%s … | grep -c …` → 0）。

## 提出時の検査

提出時の HEAD（commit「replay-wu-runs closeout: task の進捗に…」の時点。この節を足した commit は文書だけ）で実行。基準は
`git merge-base HEAD main`（`CELERIS_WU_BASE` を外した）:

```
env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh   → exit 0（956 秒）
  repo-health: mode=full、verdict=pass exit=0 findings=742 fail_grade=0 new=0 worsened=0 existing=742、repo_health_gate: all checks passed
  crates: celeris celeris-campaign celeris-mcp celerisctl llm-proxy task-api task-dispatch task-ops task-worker
  nextest: 7333 tests run: 7333 passed (13 slow), 33 skipped
  web（task-api・task-ops の変更が web の型の元のため）: tsc -b 通過、Test Files 108 passed (108)、Tests 777 passed (777)
  script bundle SKIP: 0 件
  終わりの rm の own-eval の Permission denied は scratch の後片付けの出力で、exit は 0 のまま
cargo clippy --workspace -- -D warnings                    → exit 0（59 秒）
cargo clippy --workspace --all-targets -- -D warnings      → exit 0（91 秒）
cargo fmt --all -- --check                                 → exit 0（出力 0 行）
cargo nextest run -p task-dispatch -p task-ops --no-tests=fail -E 'test(/parallel_wu_run_rows_/) | test(/replay/)'
                                                           → exit 0。45 tests run: 45 passed, 2776 skipped
  （parallel_wu_run_rows_ の 5 件と replay_rebuilds_the_integration_repair_row_and_its_run が PASS）
sh scripts/dev/check-doc-links.sh                          → exit 0（check-doc-links: ok）
sh scripts/dev/check-adr-numbers.sh                        → exit 0（ok、493 files）
sh scripts/dev/progress-index.sh --check                   → exit 0（ok）
```

- 文書の検査 3 つはこの節を書いた後にも流し直した（結果は同じ）。
- 検査の間に main は 21 commit 進んだ（dagbench-stall の task と replay-apply-hold の進捗）。この branch の変えた file との重なりは
  0 件で、`git merge-tree --write-tree HEAD main` は exit 0（衝突なし）。この WorkUnit は main を取り込んでいない。main の取り込みは
  review の前に celeris が task branch で行い、その後の検査は統合が流す。

## 未解決

- WU に属さない run の 2 つの差は残る（この task の範囲外。shared.md の表）。
  - replay の planner run の行は role が `worker`（DB は `planner`）、`seq` が worker の通し番号（DB は planner の行の件数 + 1）。
  - 計画を持たない task の worker run の `seq` は DB が replay より 1 大きい（`dispatch_run` の `run_index_start` は `WorkerStarted` を
    積んだ後の `current_run_seq` に 1 を足す）。
- この 2 つがあるため、共有の検査（task-dispatch）は run の差を WU に属す run に絞っている。2 つを直した task は範囲を全件に広げられる。
- 1 つの試験の中で `check_and_apply_execution` の run の差を捨てている呼び出し（task-dispatch `mod.rs`・`cex_lease_restart.rs`・
  `work_units.rs`・`work_unit_dependency_base.rs`、task-ops `execution/*tests.rs` ほか）は変えていない。

## 提案

1. 上の 2 つの差を別の task で直す。planner run は replay が role `planner`・planner の行の件数 + 1 で作る。計画を持たない task の
   worker run は、本番の書き込み（`run_index_start`）か replay のどちらに揃えるかを、既存の DB の行の扱いと合わせて決める。
2. 直した後に `tree::wu_run_replay_mismatches` の範囲の絞りを外し、run の差を全件で比べる。
3. 1 つの試験の中で run の差を捨てている呼び出しも、同じ helper か全件の確認に揃える。

## 本番への移行

- config の変更は無い。event・DB の列・migration も変えていない。
- 人が確かめる手順（この変更を含む release の昇格の後。`--apply` を付けないので DB は書かない）:
  1. 昇格の後の release の `celerisctl` で `celerisctl replay --check > replay-check.txt` を実行する（全 task を見る。差があると exit は 0 で
     ない）。
  2. `grep -E '^RUN_MISMATCH .* field=work_unit_id ' replay-check.txt` が、並列の WU（v2）の計画を持つ task について 0 行であることを
     確かめる。昇格の前の release で同じ command を流すと、v2 の task の WU の run に `field=work_unit_id replayed=none` の行が出る。
  3. `RUN_MISMATCH` の `field=role`（planner run）と、`work_unit_id` を持たない run の `field=seq` は WU に属さない run の既知の差
     （「未解決」）なので残ってよい。v2 の task の WU の run の `field=seq` の行が残っていれば、この変更の不具合として報告する。
