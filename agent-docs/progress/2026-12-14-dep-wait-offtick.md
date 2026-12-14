---
title: 依存の待ち（依存先の取り込みの読み）の git を tick の外の worker へ移す（ADR tick-git-nfs-stall §21）
tasks: [01M9TKRZ2W0HAVXA635A04YJJK]
status: done
updated: 2026-12-14
---
# 依存の待ち（依存先の取り込みの読み）の git を tick の外の worker へ移す（ADR tick-git-nfs-stall §21）

完了日: 2026-12-14

## 結論
- task 01M9T1CGCHWKGSQB93PNDQ4NAR の進捗の「提案」1 の (c)（依存の待ち。trace (d) の表の #12）を扱った。#12 の 3 つの呼び出し元を今の main
  （基準 `git merge-base HEAD main`）で確かめ直し、下の表に「移した」「残した（理由）」を書いた。3 つとも移した。初回の review が見つけた
  4 つ目の tick の読み手（停滞の判定の `task_waits`、表の 12d）も attempt 2 で移した（下の「再提出（attempt 2）」）。
- 依存先の取り込み（`celeris/<id>` が repo の既定 branch に入ったか）の git（`rev-parse`・`symbolic-ref`・`merge-base --is-ancestor`）は、新しい
  module `task_ops::dep_integration::reads` の worker（std の thread、依存先ごとに高々 1 本）が走らせる。答えは `ExecutionCoordination` の欄
  `dep_reads`（`DepIntegrationReads`）が「最後に読めた答え」として持ち、`dispatch_ready` の `integration_wait`・`wu_dispatch_gate` の
  `settle_external`・`check_liveness_and_stagnation` の `node_liveness_facts` が同じ答えを `DepReader` で読む。答えが無い間は待ちの理由
  `reading`（`IntegrationWaitCause::Reading`・`TaskDependencyCause::Reading`。task-core・API の schema・GUI の `wait-reason.tsx`）で見せる（ADR §21）。
- `task_ops::wait::task_waits` の読み手は呼び元が決める。dispatcher の停滞の判定は `MemoryWaits::with_dep_reader(coord.dep_reader())` で worker の
  答えを読む。読み手を渡さない API の一覧・詳細・木と受信箱は `DepReader::inline` でその場で git を読む（今までと同じ。受信箱は draft だけを渡し、
  git を読まない。表の 12e）。
- 01M9R6N4KZH4 の提案 2（`task_ops::delivery::begin` の打ち切り）・提案 4（D3 の notice・`is_dirty`・D5 の残り）・提案 5（登録 repo の置き場・NFS・
  host の設定）には手を入れていない。本番の DB・config・systemd は変えていない。

## 表の #12 の確かめ直し（基準 `git merge-base HEAD main` の行番号）
「単位」は git の結果を使う仕事のまとまり。「tick の段」は `Dispatcher::tick` の `steps.mark` の名前。

| # | 行（基準の時点） | git | 単位（tick の段） | 扱い | 理由・移した先 |
|---|---|---|---|---|---|
| 12a | `crates/task-dispatch/src/dispatcher.rs:1888`（`coord.integration_wait` ← `task_ops::dep_integration::integration_wait` → `dependency_integration` → `dependency_state`） | rev-parse、symbolic-ref（`resolve_default_branch`）、merge-base --is-ancestor（`stranded::ancestor`） | root 同士の `depends_on` の待ち（`dispatch_ready`） | **移した** | `DepIntegrationReads` の worker（`reads::read_git`）。答えが無ければ `TaskWait::DependsOnIntegration { cause: reading }` を見送りの理由に置く。答えは store の読み（`dependency_wait`）で今までと同じ理由（`unmerged`・`delivery_skipped`・`held`・`discarded`）になる |
| 12b | `crates/task-dispatch/src/dispatcher/work_units.rs:683`（`resolve_child_dependencies` → `task_ops::external_deps::settle_external` → `unit_task_deps::resolve_pending_units` → `dependency_integration`） | 同上 | 計画の unit の `task:` 依存の解決（`dispatch_ready` の `wu_dispatch_gate`。`dispatch_run.rs:182`） | **移した** | 同じ `DepReader`（`coord.dep_reader()`）。答えが無い依存先は `TaskDependencyCause::Reading` で満たされない扱い（unit は `pending` のまま、昇格も `dependency_failed` も書かない） |
| 12c | `crates/task-ops/src/tree.rs:786`（`node_liveness_facts` → `resolve_pending_units` ← `crates/task-dispatch/src/dispatcher/tree_units.rs:83` `check_tree_liveness`） | 同上 | 木の生存確認の事実（`check_liveness_and_stagnation`） | **移した** | 同じ `DepReader`。`reading` は `is_ended` でないので名指しの待ち `task_dependency`（停滞ではない。`StallDetected` を出さない） |
| 12d | `crates/task-ops/src/wait.rs:203`（`plan_waits_of` → `resolve_pending_units`）← `task_waits`（`crates/task-ops/src/stagnation.rs:328` `gather`）← `crates/task-dispatch/src/dispatcher/tree_units.rs:278` `check_stagnation` ← `crates/task-dispatch/src/dispatcher.rs:1612` | 同上 | 停滞の判定（`check_liveness_and_stagnation`。`task_unscheduled_secs` 既定 1800 s を過ぎた ready の task の待ちの理由） | **移した**（attempt 2） | `MemoryWaits::with_dep_reader(coord.dep_reader())` で同じ `DepReader` を渡す。答えが無い依存先は `reading` の待ちで、`ReadyTaskFact::waiting` が真（`task_unscheduled` にしない）。初回の表は「API の thread」として残したが、この tick の経路を見落としていた（初回の review の指摘） |
| 12e | `crates/task-ops/src/inbox.rs:831`（`build_drafts` → `task_waits`）← `InboxTaskSnapshot::parts` ← tick loop の notify の triage（`crates/celeris/src/notify/triage.rs:201`）・知識整理（`crates/celeris/src/knowledge_curation.rs:405`）・CoS chat の triage（`crates/task-dispatch/src/dispatcher/cos_chat/triage.rs:628`）と API の受信箱 | 無し（読まない） | 受信箱の draft の待ちの理由 | 残した（git を読まない） | `task_waits` に渡すのは draft だけ。draft の root は計画を採用しない（計画は run の終わりに採用し、draft は走らない）ので pending の unit が無く `resolve_pending_units` は依存先を読まない。木の子は `dependency_integration` の手前で返る |
| 12f | `crates/task-ops/src/view.rs:1201`・`1291`・`1310`・`1504`（`task_summary`・`task_list`・`task_detail`）、`crates/task-ops/src/tree_view.rs:377`（`task_tree`） | 同上 | API の一覧・詳細・木と `celerisctl` の待ちの理由 | 残した（その場で読む） | 呼び元は task-api の handler（`spawn_blocking`）と `celerisctl`。tick の thread ではない。`DepReader::inline` で今までと同じ同期の読み（1 回の `task_waits` の中で取り込み済みの答えを共有する）。NFS で止まれば API の request が止まるが、tick（heartbeat）は止まらない。「提案」3 |

表の元: `grep -rn "dependency_state\|dependency_integration\|resolve_pending_units\|settle_external\|node_liveness_facts" crates --include=*.rs` と、各呼び出し元を
`Dispatcher::tick` の段まで辿った結果。attempt 2 で `grep -rn "wait::task_waits\|task_waits_one\|stagnation::gather\|inbox::inbox(\|human_inbox" crates --include=*.rs`
を足し、`task_waits` の呼び元を tick loop まで辿った（12d〜12f）。`task_ops::unit_task_deps::plan_errors`（計画の採用の検証）は `dependency_integration` を呼ばず git を読まない。

## 変えた行
- `crates/task-ops/src/dep_integration.rs`: `dependency_state` を `reads::read_git`（git。worker か `wait_here` の読み手）と `dependency_wait`（store）に
  分けた。`integration_wait`・`dependency_integration` は `integrated: &mut BTreeSet<TaskId>` の代わりに `DepReader<'_>` を受ける。`local_repos` は
  `LocalRepo` を返す。`git_out` は `reads.rs` へ。
- `crates/task-ops/src/dep_integration/reads.rs`（新規）: `LocalRepo`・`DepGitState`・`read_git`・`DepIntegrationReads`（依存先ごとの flight: repos・開始
  時刻・`JoinHandle`・最後に読めた答え・最後に読んだ tick、取り込み済みの集合。`pending`・`join`・`is_running`・`integrated`）・`DepReader`
  （`new`・`inline`・`is_integrated`・`state`）。答えの TTL 600 s、`still running` の warn 600 s。
- `crates/task-ops/src/unit_task_deps.rs`・`external_deps.rs`・`tree.rs`・`wait.rs`: `resolve_pending_units`・`settle_external`・`node_liveness_facts`・
  `plan_waits_of` が `DepReader` を受ける。`external_deps_tests.rs` も同じ。
- `crates/task-ops/src/wait.rs`（attempt 2）: `MemoryWaits<'a>` に欄 `dep_reader: Option<DepReader<'a>>` と `with_dep_reader` を足した（`PartialEq` の
  derive は使われておらず外した）。`task_waits` は渡された読み手を使い、無ければ `DepReader::inline`。
- `crates/task-dispatch/src/dispatcher/tree_units.rs`（attempt 2）: `check_stagnation` が `.with_dep_reader(self.coord.dep_reader())` を渡す
  （`MemoryWaits` の組み立てを詰め、dispatcher module の行は増やしていない）。`crates/task-api/src/state.rs`: `memory_waits` の戻り値を
  `MemoryWaits<'static>`（読み手を持たない）と書いた。
- `crates/task-core/src/wait.rs`・`wait/task_deps.rs`: `IntegrationWaitCause::Reading`・`TaskDependencyCause::Reading`（`as_str` は `reading`、
  `From` の対応）。`TaskWait::awaits_integration`（dispatcher の idle の判定。`reading` を含まない）。
- `crates/task-dispatch/src/execution_coordination.rs`: 欄 `integrated_deps` を `dep_reads` と `git_wait_here`（本番は `false`。試験は
  `TestHooks::git_off_tick` の写し）に替え、`integration_wait`・`dep_reader`・`dep_reads`・`set_git_wait_here`（cfg(test)）。structure guard の欄の一覧。
- `crates/task-dispatch/src/dispatcher.rs`: `TickReport::wu_prepare_pending` を `offtick_pending` に改名し依存先の読みの pending も含める。`is_idle` は
  `TaskWait::awaits_integration`。`dispatcher/work_units.rs`・`tree_units.rs`: `coord.dep_reader()` を渡す。`dispatcher/script_canary.rs` の `begin_tick`:
  試験の写し（cfg(test)）。
- `crates/campaign/src/dagbench/celeris_side.rs`: `report.offtick_pending`（行数は変えていない）。
- `docs/api/v1/api-v1.schema.json`・`web/api/generated/{schema.json,types.ts}`（生成）・`web/features/tasks/wait-reason.tsx`（`reading` の文言）。
- `docs/architecture-map.md`: `reads.rs` と試験 `tick_git_stall_dep_integration.rs` を unit の依存の行に足した。
- 試験: `crates/task-dispatch/src/dispatcher/tests/tick_git_stall_dep_integration.rs`（新規、3 件。3 件目
  `tick_git_stall_stagnation_unit_task_dependency_tick_returns_while_merge_base_blocks` は attempt 2）。`dep_integration.rs`・`unit_task_deps.rs` の helper を
  `pub(super)` に。`cluster_job_wait.rs`・`finished_plan.rs`・`tree_approval.rs`・`needed_before_hold.rs`・`cron_jobs.rs` は引数の置き換えだけ（判定は変えていない）。

## 試験の結果
- 直す前（commit『dep-wait-offtick repro: …』の時点）: `cargo nextest run -p task-dispatch tick_git_stall_dep_integration tick_git_stall_unit_task_dependency`
  は exit 100、2 件とも落ちる（`tick は依存先の取り込みの git（merge-base --is-ancestor）の終わりを待たない` が 5.3 s、unit の方は `settle_external` と
  生存確認の 2 本で 10.4 s。見張りが gate を開けて tick を返した）。
- 直した後の部分実行: `cargo nextest run -p task-dispatch -p task-ops -p task-core -E '…'`（新しい 2 件・`dep_integration`・`unit_task_deps`・`task_waits`・
  `needed_before_hold`・`cron_jobs`・`external_deps`・`task_deps`・`liveness`・`unscheduled_restart`・`structure_guard`・`tree_approval`）: 136 passed。
- attempt 2 の直す前（commit『dep-wait-offtick repro: 停滞の判定（check_stagnation → task_waits）が…』の時点）:
  `cargo nextest run -p task-dispatch --lib -E 'test(tick_git_stall_stagnation_unit_task_dependency)'` は exit 100（1 件 FAIL、10.34 s。停滞の判定が
  走る 2 回目の tick で `停滞の判定は依存先の取り込みの git（merge-base --is-ancestor）の終わりを待たない` が落ちる。worker と停滞の判定の 2 本の
  git を見張りが 2 回開けて tick を返した）。
- attempt 2 の直した後の部分実行: `cargo nextest run -p task-dispatch -p task-ops --lib -E 'test(tick_git_stall_) | test(stagnation) | test(unit_task_deps) |
  test(dep_integration) | test(task_waits) | test(disk_forecast)'`: 53 passed（新しい 1 件を含む）。
- HEAD（最後の fix の後）の検査は下の「提出時の HEAD の検査」。

## 本番への移行（昇格後に運用者が読むだけで確かめる手順）
DB・config・systemd の変更は無い。昇格の後に次を読む。
1. `slow tick` の log（`tick_loop.rs`。`?report` の `step_us`）: 段 `dispatch_ready`・`check_liveness_and_stagnation` の時間に、依存先の git の時間が
   入らない。依存先の取り込みの読みが遅い間（NFS の遅れ）は代わりに `dependency integration read still running`（`dep_id`・`running_secs`。600 s 未満は
   debug、以上は warn）が tick ごとに出る。
2. active の heartbeat の遅れ（`celeris_instances` の `heartbeat_at`、GUI の instance の表示）: 登録 repo の git が返らない間も、依存の待ちで tick が延びない。
   以前は依存元の root が `ready` で依存先が done のとき、tick ごとに `merge-base` の時間だけ heartbeat が遅れていた。計画の unit の `task:` 依存を
   待つ ready の task が 30 分（`task_unscheduled_secs`）を過ぎた後の停滞の判定（`scan_interval_secs` ごと）でも、段 `check_liveness_and_stagnation`
   に git の時間が入らない。
3. 受信箱の「起きない task」（`task_unscheduled`）: 依存先の取り込みを読んでいる間（`reading`）の task は出ない（待ちの理由がある）。
4. GUI の待ちの理由: 依存元の root に「依存先 <id> の取り込みを確かめている」（`depends_on_integration` / `reading`）が 1〜2 tick 出てから、今までの
   「成果が main に未取り込み」などに変わる。計画の unit の `task:` 依存は一覧・詳細では今までの理由（API がその場で読む）。
5. `dep_integration_pending; started off the tick`（debug）が依存先ごとに最初の読みで 1 回出る。
6. 依存元の起動は、依存先が既定 branch に入ってから最大 2 tick 遅れる（最後に読めた答えのまま 1 tick、読み直しの答えで起動）。

## 範囲の確認
- ADR tick-git-nfs-stall §21 に、結果を待つ間の状態の見せ方と daemon の再起動時の扱いを書いた。
- 01M9R6N4KZH4 の提案 2・4・5 の範囲（`delivery::begin`・D3 の notice・`is_dirty`・D5 の残り・登録 repo の置き場・NFS・host の設定）は変えていない。
- repo-health: `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)` で verdict=pass（new 0・worsened 0）。
  `size.responsibility-growth` の dispatcher module の本体の行は基準 31707 → HEAD 31705、`Dispatcher` の method は 430 → 430
  （attempt 2 の fix の後に実行）。`ExecutionCoordination` の method は 60 で閾値 60 以内。

## 再提出（attempt 2）
初回の review（run 01M9V540Q0F66ZX9FS61PMAMZC の reviewer）は criterion 2・6 を fail にした: 表の 12d（`task_waits`）を「API の thread」として
残したが、tick の段 `check_liveness_and_stagnation` の停滞の判定（`check_stagnation` → `stagnation::gather` → `task_waits` → `plan_waits_of` →
`resolve_pending_units` → `DepReader::inline` → `read_git`）が tick の thread で `merge-base` を同期に読む。本番は `task_unscheduled_secs` 既定 1800 s
で、`task:` 依存の unit を待つ ready の task が 30 分経つと `scan_interval_secs` ごとにこの経路を通る。ADR §21 と本番への移行の手順 2 も、この点で
事実と違っていた。

attempt 2 で行ったこと:
1. 落ちる試験を先に置いた（commit『dep-wait-offtick repro: 停滞の判定（check_stagnation → task_waits）が…』）。
   `tick_git_stall_stagnation_unit_task_dependency_tick_returns_while_merge_base_blocks` は、停滞の判定を有効にし（`task_unscheduled_secs` 1800 s、
   `scan_interval_secs` 60 s、注入した時計を 1 h 先に置き、tick ごとに 120 s 進める）、依存先の `merge-base --is-ancestor <head>` を `GitGate` で止める。
   停滞の判定は `dispatch_ready` が 1 回終わるまで走らない（ADR 2026-11-09-unscheduled-restart-hold D1）ので、2 回目の tick で停滞の判定が走ることを
   `stagnation_known` で確かめる。既存の 2 件は停滞の判定の閾値に届かない時計で走るので、この経路を検出できなかった。
2. 直した（commit『dep-wait-offtick fix: 停滞の判定の待ちの理由（task_waits）は…』）。`MemoryWaits`（dispatcher のメモリの待ちの材料）に読み手を
   載せ（`with_dep_reader`）、`check_stagnation` が `coord.dep_reader()` を渡す。同じ tick の 3 つの読み手と同じ答えを読み、答えが無ければ `reading`
   の待ちになり、`task_unscheduled` に数えない。`task_waits` が呼ぶたびに作っていた空の `DepIntegrationReads` は、読み手を渡さない呼び元
   （API・受信箱）のときだけ作る。
3. `task_waits` の呼び元を tick loop まで辿り直し、表に 12d（移した）・12e（受信箱の draft。git を読まない）・12f（API。残した）を書いた。
4. ADR §21 の brief・決定・見せ方・試験を直した（commit『dep-wait-offtick adr: §21 に停滞の判定（task_waits）の読み手と…』）。本番への移行に
   停滞の判定と受信箱の `task_unscheduled` の確認を足した。

初回の review の advisory の扱い:
- `symptom_fix_outside_owner`（停滞の判定が owner の答えを使わない）: 上の 2 で直した。
- `dual_source_of_truth`（dispatcher と API の答えが別）: API はその場で読む（12f）。1 つにする案は「提案」3。
- `duplicate_implementation`（§18・§20・§21 の worker の形と試験の切替）: 「提案」2 のまま。この task では揃えていない。

## 未解決事項
- `reads::read_git` の git（`rev-parse`・`resolve_default_branch`・`stranded::ancestor`）は上限なし。worker の thread は git が返るまで残り、その間
  依存元は `reading` のまま（tick は返る）。上限を付けるなら、`rev-parse` の打ち切りを「不在」（取り込む物が無い → 取り込み済み）に畳まない形が要る
  （§13 の「不在は git が証明したときだけ」と同じ）。
- worker の panic は答え無しとして次の読み手がやり直す（warn 1 行）。繰り返す panic の上限は無い。

## 提案
1. `read_git` の git に `task_ops::changes::git`（`GIT_TIMEOUT` 30 s + `KILL_GRACE`）の上限を付け、打ち切りを `DepGitState` の新しい値（読めなかった）に
   して `reading` のまま読み直す（上の未解決事項）。
2. §18（`review_spawn.rs`）・§20（`dispatch_run.rs`）の `#[cfg(test)] let wait_here = …; #[cfg(not(test))] let wait_here = false;` を、この task の
   `ExecutionCoordination::git_wait_here`（`begin_tick` で test hook から写す）に揃える（dispatcher module の行が 6 行減る）。
3. API の `task_waits` のその場の読み（表の 12f）も NFS で止まりうる。dispatcher の `dep_reads` の答えを snapshot に載せ、API はそれを読む形
   （task-api に git を持たせない。dispatcher と API の答えが 1 つになる）にする案。`tree_view.rs`・`view.rs` が同じ `task_waits` を呼ぶ。
4. 残りの単位（01M9T1CGCHWKGSQB93PNDQ4NAR の進捗の提案 1 の (d) `repair_git`・(e) その他）は別 task（起票済みの下書き）。

## 提出時の HEAD の検査（attempt 2。record の commit『dep-wait-offtick record: 進捗に attempt 2（…）を書く』の時点。この節を足す commit は進捗だけ）
- `bash scripts/dev/test-affected.sh`: exit 0（約 16 分）。対象 celeris・celeris-campaign・celeris-credentiald・celeris-mcp・celeris-script・celerisctl・e2e・
  llm-proxy・routing-eval・task-api・task-core・task-dispatch・task-ops・task-worker、nextest 9212 passed（35 skipped）、web tsc と unit 777 passed
  （108 file）、ts-verify 20 passed、repo-health verdict=pass（new 0・worsened 0）。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0。`cargo clippy --workspace -- -D warnings`: exit 0。
- `cargo fmt --all -- --check`: exit 0（差分なし）。
- `sh scripts/dev/progress-index.sh --check`: ok。
