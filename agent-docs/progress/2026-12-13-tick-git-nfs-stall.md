---
title: tick の中の同期の git が NFS で止まると heartbeat・handoff・dispatch が止まるのを直す
tasks: [01M9R6N4KZH4GBNCC9F5RAY3WN, 01M9RN5S1F6MTQVJC0ST06BZV8, 01M9SF7CEZETH07YRME1Q881YS]
status: done
updated: 2026-12-14
---
# tick の中の同期の git が NFS で止まると heartbeat・handoff・dispatch が止まるのを直す

完了日: 2026-12-14。

結論: 2026-12-13 04:43〜04:49Z に heartbeat と handoff を止めたのは、`Dispatcher::tick` の中で worktree の base を解決する上限なしの git（`resolve_base`）だった。
[ADR 2026-12-13-tick-git-nfs-stall](../adr/2026-12-13-tick-git-nfs-stall.md) の D2〜D5 で、配送の pass と base の解決を tick の thread の外へ出した。
直す前に落ちた再現の試験 3 件（exit 100）は、直した後に通る。DB・config は変えていない。提出時の HEAD の必須 3 検査（test-affected・clippy・fmt）は全て exit 0（「検査（提出時の HEAD）」）。

## 止まった git 呼び出しの呼び出し元
詳細と根拠は [trace.md](2026-12-13-tick-git-nfs-stall/trace.md)。行番号は trace の base のもので、`crates/` を省く。

- 止めた経路は `delivery::tick` ではなく `Dispatcher::tick` だった。経路は `Dispatcher::tick` → `dispatch_ready` → `dispatch_one` → `task_workspaces_for` →
  `worktree_base`（`task-dispatch/src/dispatcher/workspaces.rs:518-524`）→ `resolve_base`（`task-worker/src/local_worktree.rs:388-415`）。
  tick の thread で同期に走り、spawn_blocking を挟まず、git（`Command::output()`）に時間の上限が無かった。
- 本番の log（pid 2847866）では、heartbeat が止まった間の tick は 201.8 s と 131.7 s だった。そのうち 176.0 s と 126.0 s が
  `dispatch_ready.workspaces.worktree_base` だった。`slow tick` の計時は `daemon/tick_loop.rs:631` から始まるので、`delivery::tick` の時間はこの表に含まれない。
- 観測した `merge-base --is-ancestor <main の HEAD> <current release の sha>` は `local_worktree.rs:400-403` の形と一致する（`-c` が付かない、第 2 引数が 40 桁）。
  候補だった `delivery.rs` の 272・441・465・1049 行は、引数の順・桁・`-c` の有無が合わない。
- `task-ops/src/stranded.rs:119-140` の `release_contains` も同じ command line になるが、API の spawn_blocking の上で走り tick を塞がない。
  観測した process がどちらのものかは未確認。同時刻に D だった別の `git merge-base`（cwd 不明）の呼び出し元も未確認。
- tick loop の 1 周は `Supervisor::step`（heartbeat と handoff の応答）→ 裏方（`delivery::tick` を含む）→ `Dispatcher::tick` → sleep の直列だった。
  どれかが戻らなければ次の `step` は来ない。

### tick の中で登録 repo に同期で git を呼ぶ箇所（trace (d)）
この task で tick の thread の外へ出したもの:
- `task-worker/src/local_worktree.rs:389,398,400`（`resolve_base`: rev-parse・merge-base、上限なし）と `:310-311`（`is_git_repo`: rev-parse、上限なし）。
  `task_workspaces_for` から dispatch_ready・review・完了処理で呼ばれていた。既存の worktree は marker を正本にして git を呼ばず、初回の dispatch は repo の probe
  （blocking worker）の答えを読む（D5）。
- `celeris/src/delivery.rs` の配送の pass の git 全て: `maybe_retry_push`（`:144-178`、rev-list・push）、`is_dirty`（`:639`、status）、`check_candidate`
  （`:249-250,272`、rev-parse・merge-base）、必須検査の照合（`:306,313,324,603`、ls-tree・show ほか）、`validate_candidate`（`:441,456-457,465`）、
  `merge_reviewed`（`:477` 以降、current_branch・merge）、`has_remote`・`push_merged`（`:702-704`）、`make_repair`（`:529-531`）と `delivery/auto_resolve.rs:258-510`、
  修復後の再投入（`:826-829`）、`close_promoted_prepare_failure`（`:1047-1051`）。pass ごと tick の外の blocking worker で走る（D2）。

残り（tick の thread で登録 repo か worktree の git を待つ。ADR §7 と下の「提案」1）:
- `local_worktree.rs:113-137` の `ensure_blocking`（worktree prune/add ほか、上限なし）: `work_units.rs:827,902`、`phase_integration.rs:345,599` ほか。
- `dispatcher/workspaces.rs:325,502,504`（symbolic-ref・rev-parse。325 は 30 s 名目、502・504 は上限なし）。
- `task-ops/src/dep_integration.rs:171`、`stranded.rs:575`、`changes.rs:439-471`（dispatch_ready の `integration_wait`）。
- `dispatcher/wu_base.rs:25,45`（rev-parse・add・write-tree ほか、上限なし）。
- `task-dispatch/src/integration.rs:78-105`（rev-parse・merge-base・add・commit・worktree、上限なし。`integrate` 本体は spawn_blocking）。
- `dispatcher/worker_finish.rs:9-19` の `repair_git`（status・rev-parse・merge-base・reset、drain_completions）。
- `dispatcher/write_set_record.rs:66,93,143`（run_start_head・diff、30 s 名目）。
- `dispatcher/review_spawn.rs:502-656,922,1021-1023,1263` と `:535` の `sync_onto_target`（drain_completions・recover_reviews）。
- `dispatcher/stale_priority.rs:73` → `task-ops/src/behind_target.rs:29,46`（rev-list、30 s 名目）。
- `task-ops/src/delivery.rs:353-368` の `begin`（`review_spawn.rs:722` から。10 s 名目 × 4 本。D6 で変えないと決めた）。
- `task-dispatch/src/root_done_probe.rs:276-300`（grep・show、上限なし）、`dispatcher/eval_trials.rs:292,722`（worktree remove/add）。
- `health_review/policy.rs:239,289`（期限つき）、`host_maintenance.rs:782-` の `cleanup_cancelled_worktrees`、`celeris/src/doc_gardener.rs:162`（30 s 名目）。

`view.rs`・`notify`・`knowledge_*` の間接呼び出しまで網羅したかは未確認（trace (d) の注）。

## 方式
[ADR 2026-12-13-tick-git-nfs-stall](../adr/2026-12-13-tick-git-nfs-stall.md)。比べた案（持ち主の列・draining の instance を見る・上限の短縮・非同期 git）と退けた理由は ADR §3。

- D1: tick の thread は登録 repo とその worktree に git を起こさない。git は blocking worker で走らせ、tick は結果（DB の行・process 内の答え）だけを読む。
  結果が無ければその仕事を見送り、次の tick・次の pass に回す。
- D2: 配送の pass は tick の外の SingleFlight の blocking worker（`delivery::spawn_pass`）で走る。前の pass が走っている間は新しい pass を起こさない。
- D3: 配送の pass が読む git を `Merging` を保存する CAS の前（`claim`）に集め、0 成立／1 不成立／不明に分ける。不成立は `merge-base --is-ancestor` の
  打ち切られない exit 1 だけ。打ち切り・起動失敗・128 ほかは不明で、行も events も書かず `MergeQueued` のまま次の pass に回す。
  取得の後の `merge --ff-only`（と直後の照合）の打ち切りは `[merge-timeout]` の Blocked で、局所修復に回さない。
- D4: 書き込みの門（`delivery_writes::DeliveryWrites`）で、配送の書き込みの段と handoff の応答（draining の書き込み）を排他にする。
- D5: worktree の base は、既存の worktree なら marker が正本、初回の dispatch なら repo ごとの probe（`task_dispatch::repo_facts::RepoFacts`）の答え。
  答えが無い task は見送る。`None`（共有の workspace）にも `HEAD` への fallback にも倒さない。
- D6: `task_ops::delivery::begin`・task-api・`task-ops/src/stranded.rs` の `release_contains`・`releases.rs` の `on_main` は変えない。
- D7: 試験は FIFO で止める fake git と出来事待ちで決定的に作る（接頭辞 `tick_git_stall_`・`delivery_git_unknown_`）。実時間の sleep で成否を決めない。

## 直す前の失敗
- unit `repro` は、人の決定 replan-both に従い、配送の pass と D5（`resolve_base`）の両方を対象にした。
- commit の件名: `tick-git-stall repro: FIFO の git 停止中の heartbeat・handoff・dispatch を再現する`。この commit の変更は進捗と試験の 4 file だけで、本体のコードは変えていない。
- `cargo nextest run -p celeris -E 'test(tick_git_stall_)'` → **exit 100、3 failed**。落ちた試験は
  `tick_git_stall_heartbeat_and_handoff_progress_while_worktree_base_git_blocks`、`tick_git_stall_dispatch_sees_other_repo_while_one_repo_git_blocks`、
  `tick_git_stall_delivery_read_allows_heartbeat_handoff_and_dispatch`。3 件とも `heartbeat && handed_off && dispatched` の観測が false だった。
  handoff の要求は DB に残り、gate を開けた後に git が終わることは確かめた。
- fake git は対象 repo の `merge-base`（`resolve_base` と配送）と `rev-parse`（`resolve_base`）だけを FIFO の `read` で止める。観測は各 3 秒・合計最大 9 秒の出来事待ちで、
  git の 20 秒の上限より短い。別 repo の `WorkerStarted` を dispatch の証拠にする。
- 不変条件は「git が返らない間も heartbeat・handoff・別 repo の dispatch が進む」。既存の試験は git を止めないので検出できなかった。
  対照確認（gate の待ちを外すと 3 passed）と片付けは [repro.md](2026-12-13-tick-git-nfs-stall/repro.md)。

## 直した後
- `cargo nextest run -p celeris -E 'test(tick_git_stall_) or test(delivery_git_unknown_)'` → **exit 0、16 tests run、16 passed、787 skipped**（5.6 秒）。
  この WorkUnit（`record`）で実行した。この WorkUnit は crates/ を変えていないので、コードは提出時の HEAD と同じ。
  - 直す前に落ちた 3 件（`celeris::instance_handoff` の `tick_git_stall::*`）は全て通る。
  - 配送の 3 値: `delivery_git_unknown_ancestry_splits_exit_0_1_and_the_rest`、`delivery_git_unknown_timeout_keeps_merge_queued_and_writes_no_merging_row`、
    `delivery_git_unknown_exit_128_is_unknown_not_not_ancestor`、`delivery_git_unknown_spawn_failure_keeps_merge_queued`、
    `delivery_git_unknown_exit_1_still_blocks_with_merge_base`、`delivery_git_unknown_exit_0_without_candidate_still_requests_rereview`、
    `delivery_git_unknown_merge_timeout_blocks_without_local_repair`。
  - 書き込みの門と handoff: `tick_git_stall_handoff_waits_for_the_write_stage_then_drains`、`tick_git_stall_handoff_reading_pass_cannot_write_after_draining`、
    `tick_git_stall_handoff_closed_pass_preserves_delivery_and_git`、`tick_git_stall_handoff_gate_excludes_writes_and_can_reopen`、
    `tick_git_stall_handoff_write_stage_keeps_heartbeat_then_closes_writes`、`tick_git_stall_spawn_pass_admits_one_pass_per_flight_while_git_blocks`。
  - task-dispatch・task-worker 側の D5 の試験（`tick_git_stall_base_probe_*`・`tick_git_stall_repo_invalidation_rejects_an_inflight_answer` ほか。ADR §6）は
    `-p celeris` の filter の外で、`test-affected.sh` が流す。
- 不明を Merging の取得の前で判定する（ADR D3）: `rereview_before_merge` を `claim`（`Claim::{Merge, Rereview, Block, Unknown}`）に置き換え、
  `check_candidate` → 必須検査の証跡 → `validate_candidate` を全て取得の前に読む。`ancestry` が `merge-base --is-ancestor` を
  `Ancestor`（exit 0）・`NotAncestor`（exit 1）・`Unknown`（打ち切り・起動失敗・128 ほか）に分ける。`Claim::Unknown` は `delivery_save` も events も呼ばず、
  warn（`delivery: git read gave no answer; row left as merge_queued for the next pass`、task_id・repo・reason）を 1 行出して return する。
  取得の後に残る git は `ff_merge`（`merge --ff-only` と `rev-parse HEAD`）と push だけ。0・1 の判定（`[merge-base]` の Blocked と局所修復、再 review、on_main）は
  変えていない（`delivery_git_unknown_exit_1_still_blocks_with_merge_base` と既存の delivery の試験）。記録は [claim.md](2026-12-13-tick-git-nfs-stall/claim.md)。
- 書き込みの段と handoff の排他（ADR D4）: 配送の pass は `MergeQueued → Merging` の CAS から最後の保存までを 1 つの guard で持つ。
  `Supervisor::step` は `TickDecision::Drain` のとき、draining を書く前に `close_unless_writing` で門を閉じる。書き込みの段が持たれていれば、その tick は
  draining を書かず heartbeat だけ打ち、warn `handoff deferred: delivery write stage held`（`request_age_secs`・`held_secs`）を出す。
  draining を書けなかったときは門を開け直す。門を閉じた後の pass は行・events・git を変えない（`lease-single-holder`）。
- D5 の probe: `RepoFacts` が repo ごとに 1 本の blocking probe を持ち、答えと観測時刻を process 内に持つ。`local_worktree::probe_base` が従来の base の規則
  （ADR-0041 D1、木の子は ADR-0079 D6）をそのまま使う。probe の読み（`probe_read`）は 30 s、worktree の作成などの `git()` は 300 s の上限つき（`git_within`）。
  起動失敗・打ち切り・未定義の exit は「答え無し」で、ref の不在は `show-ref --exists` の exit 2 のときだけ（ADR §13）。答えの無い task は
  `repo_facts_pending; not dispatching yet`（debug）で見送る。自分の配送の ff が終わるとその repo の答えの世代を進め、古い世代の答えを捨てる。
- 撤去した経路（offtick.md §3）: tick loop の同期の `delivery::tick`、既存の worktree への毎回の `is_git_repo`・`resolve_base`、`local_worktree` の上限なしの
  `Command::output()`、`rereview_before_merge` の「ref を読めない失敗は merge_reviewed に任せる」分岐、`slow tick phases` の `dispatch_ready.workspaces.worktree_base`
  の計時。child task の修復（fixture 250 件・製品 5 件・campaign の停止点 1 件）の分類と owner は [offtick.md](2026-12-13-tick-git-nfs-stall/offtick.md)。

### release gate の dagbench_fault の余分な再起動（unit `gate-repro`・`gate-fix`）
- 配送 prepare（`1cb83697…/prepare.log`）の cargo-test で、`celeris-campaign::dagbench_fault runner_stop_is_distinguished_from_control_stop` が
  `restarts: 2`（期待は 1）で落ちた。原因は D5 の repo facts の読みによる dispatch の見送りを dagbench の drive の静止判定が数えないことだった
  （[gate-flake.md](2026-12-13-tick-git-nfs-stall/gate-flake.md)）。
- 直し（ADR §15）: task-dispatch の `RepoFacts` に読み取り専用の口 `pending_reads`（スナップショット `PendingReads`。観測の無い query を読む flight が走って
  いる間 `is_pending` が真）を足した。campaign の `CelerisSide::drive` は、`is_pending` の間は静止と数えず、tick の間の待ちを `PendingReads::wait(TICK_GAP)`
  （読みが走っていれば完了の通知で起き、走っていなければ今までの sleep）にした。dispatch の判定・base の解決・cache、`QUIESCENT_TICKS`・`TICK_GAP` は変えていない。
- repo health（attempt 2）: attempt 1 の形は `size.responsibility-growth` の `module_lines:crates/campaign/src/dagbench`（base 13180 → 13188、閾値 8000）で
  check `celeris:repo-health/1` に落ちた。待ち方の分岐を owner の `PendingReads::wait` へ移し、dagbench の本体の行を base と同じ 13180 にした（gate-flake.md）。
  `repo_health.py --base "$CELERIS_WU_BASE" --head worktree` → exit 0、`verdict=pass`・`worsened=0`。
- 結果（unit `gate-fix` の attempt 2 の作業ツリーで実行。結果の詳細は gate-flake.md の「直した後」）:
  - `cargo nextest run -p celeris-campaign -E 'test(dagbench_probe_hold_) or binary(dagbench_fault) or binary(dagbench_process)'` → **exit 0**、24 passed、970 skipped。
    直す前に exit 100（`stuck`）で落ちた `dagbench_probe_hold_drive_outlasts_a_held_repo_facts_read` も通る。
  - `cargo nextest run -p task-dispatch -E 'test(repo_facts)'` → **exit 0**、6 passed（足した 2 件を含む）。
  - 静止判定で `pending_reads` を無視する変異を一時に当てると、再現の試験は同じ `stuck` で exit 100 に戻った（変異は戻した）。
  - 本当に止まった状態の Err: `dagbench_notice_celeris_side_stall_names_the_waits_no_notice_can_reach` → exit 0（`stalled:` で落ち、壁時計の上限まで回らない）。

## 検査（提出時の HEAD）
unit `gate-verify` が、gate-repro・gate-fix の後の HEAD（commit `tick-git-stall gate-fix: gate-flake.md の repo health の finding を鍵で書く`。
code の最後の変更は commit `tick-git-stall gate-fix: 待ち方を PendingReads::wait へ移し、dagbench の module の行を base から増やさない`）で実行した。
基準は `git merge-base HEAD main`（commit `integrate wu/resync-config (phase resync)`。main はこの commit を含む）で、`env -u CELERIS_WU_BASE` により
WorkUnit の基準を外した。この HEAD には、main のその後の commit（件名 `pilot-route-refusal: …` の 2 件）は入っていない。前の unit の合格は転載していない。
この節と gate-flake.md を書いた commit（件名 `tick-git-stall gate-verify: …`）は agent-docs の 2 file だけで、code は変えていない。
ログは run の成果物（`artifacts/test-affected.log`・`artifacts/clippy.log`・`artifacts/nextest-celeris.log`・`artifacts/nextest-campaign.log`）にある。

- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → **exit 0**（837 秒）。
  - 対象 crate: celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch（`--list` と同じ 5 crate）。基準からの code の変更が task-dispatch と
    campaign だけなので、下の unit `resync-config` の 7 crate より少ない。web の型検査と unit 試験は対象外（`--list` に `web:` の行が無い）。
  - repo-health: verdict pass、exit 0、findings 741（new 0・worsened 0・existing 741・fail_grade 0）。`repo_health_gate: all checks passed`。
  - nextest: 4201 tests run、4201 passed、0 failed、11 skipped（14 slow、501.2 秒）。
  - doc test: 失敗 0（task_core 3 passed、ほかの crate は 0 件か ignored）。script bundle の SKIP は 0 件。
  - 出力に `rm: cannot remove '/local/celeris/data/scratch/tr-1001/.trash-*/…/own-eval': Permission denied` が 6 行出た（前回と同じ）。exit code と
    試験の結果には影響していない。原因は調べていない。
- `bash scripts/dev/test-affected.sh`（WorkUnit の基準 `$CELERIS_WU_BASE`。この基準の tree は HEAD と同じ）→ **exit 0**（203 秒）。
  `試験対象の変更なし（docs のみ等）`、`repo_health_gate: all checks passed`。
- `cargo clippy --workspace --all-targets -- -D warnings` → **exit 0**（87 秒）。
- `cargo fmt --all -- --check` → **exit 0**、出力なし。
- `cargo nextest run -p celeris -E 'test(tick_git_stall_) or test(delivery_git_unknown_) or binary(instance_handoff)'` → **exit 0**、24 tests run、24 passed、779 skipped。
- `cargo nextest run -p celeris-campaign -E 'test(dagbench_probe_hold_) or binary(dagbench_fault)'` → **exit 0**、8 tests run、8 passed、986 skipped。
  release gate で落ちた `runner_stop_is_distinguished_from_control_stop` と再現の試験 `dagbench_probe_hold_drive_outlasts_a_held_repo_facts_read` を含む
  （8 件のうち `child_control`・`child_probe_hold` は子 process の入口）。
- `sh scripts/dev/check-doc-links.sh` → **exit 0**（`check-doc-links: ok`）、`sh scripts/dev/check-adr-numbers.sh` → **exit 0**（`ok (496 files)`）、
  `sh scripts/dev/progress-index.sh --check` → **exit 0**（`progress-index --check: ok`）。この節を書く前と、書いて commit した後の両方で実行した。
- 全体の試験（release gate の cargo-test。nextest の全件と doc test の一括）は、この task では流していない（ADR 2026-10-20-full-tests-at-release-only）。
  gate で落ちた `runner_stop_is_distinguished_from_control_stop` が gate の 12 並列の負荷の下で通るかは、配送のリリース準備（release gate）で再び確かめる。

### 前回（unit `resync-config`、gate-repro・gate-fix の前の HEAD）
unit `resync-config` が、main を取り込んだ後に試験の config の重複を直した HEAD（commit
`tick-git-stall resync: stalled_git の試験 config から土台と重なる [dispatch]・[maintenance] を消す`）で実行した。基準は `git merge-base HEAD main` で、
`env -u CELERIS_WU_BASE` により WorkUnit の基準を外し、task 全体の変更 crate を対象にした。子 task と前回の verify の合格は転載していない。
原因と変えた行は [resync.md](2026-12-13-tick-git-nfs-stall/resync.md)。ログは run の成果物（`artifacts/test-affected.log`・`artifacts/clippy.log`）にある。

- 取り込みで壊れた試験: `tick_git_stall_*` の 3 件。main の commit `inbox-host-disk fix: dispatcher を作る受信箱関連の試験の config で disk guard と disk_watch を止める` が
  `instance_handoff.rs` の `Env::with_body_and_grace` の土台に足した `[dispatch]`・`[maintenance]` と、`stalled_git` の extra の同じ表が重なり、TOML の duplicate key で
  daemon が起動しなかった。extra から 2 表を消して直した。ほかに壊れた試験は無かった（下の test-affected）。
- `cargo nextest run -p celeris -E 'test(tick_git_stall_) or test(delivery_git_unknown_) or binary(instance_handoff)'` → **exit 0**、24 tests run、24 passed、779 skipped。
- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → **exit 0**（872 秒）。
  - 対象 crate: celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker（`--list` と同じ 7 crate）。
    web の型検査と unit 試験は対象外（`--list` に `web:` の行が無い）。
  - repo-health: verdict pass、exit 0、findings 741（new 0・worsened 0・existing 741・fail_grade 0）。`repo_health_gate: all checks passed`。
  - nextest: 6591 tests run、6591 passed、0 failed、32 skipped（10 slow、539.6 秒）。
  - doc test: 失敗 0（task_core 3 passed、ほかの crate は 0 件か ignored）。script bundle の SKIP は 0 件。
  - 出力に `rm: cannot remove '/local/celeris/data/scratch/tr-1001/.trash-*/…/own-eval': Permission denied` が 6 行出た。exit code と試験の結果には
    影響していない。scratch の片付けの警告で、原因は調べていない。
- `cargo clippy --workspace --all-targets -- -D warnings` → **exit 0**。
- `cargo fmt --all -- --check` → **exit 0**、出力なし。
- `sh scripts/dev/check-doc-links.sh && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/progress-index.sh --check` → **exit 0**
  （`check-doc-links: ok`、`check-adr-numbers: ok (496 files)`、`progress-index --check: ok`。resync.md とこの節を書いた後の作業ツリーで実行）。
- その前の検査（unit `verify`、main の取り込みの前の HEAD）は [verify.md](2026-12-13-tick-git-nfs-stall/verify.md) にある。gate-fix の後の HEAD では
  この節の最初（unit `gate-verify`）の結果が正。

## 変更
commit を件名で挙げる（unit ごと）。child task 01M9RN5S1F6MTQVJC0ST06BZV8 の修復の commit は各 leaf の記録にある。
- `tick-git-stall trace: 止まった git 呼び出しの呼び出し元と tick の中の同期の git を記録する` — [trace.md](2026-12-13-tick-git-nfs-stall/trace.md)
- `tick-git-stall adr: git が返らなくても heartbeat・handoff・dispatch を止めない方式を ADR で決める` — ADR の新規作成
- `tick-git-stall claim: 配送の照合を Merging の取得の前へ移し、merge-base の打ち切り・起動失敗・128 を不明として行を書かない` ほか claim の 3 件 — ADR D3
- `tick-git-stall repro: FIFO の git 停止中の heartbeat・handoff・dispatch を再現する` — 直す前に落ちる試験 3 件
- `tick-git-stall offtick: checkpoint delivery worker and handoff write gate`・`tick-git-stall offtick: implement repo probes and record remaining fixture failures` — ADR D2・D4・D5
- `phase 1: …`（inherit・probe-events・dispatch-fixtures）、`base-contract: …`、`campaign-boundary: …`、`delivery-contract: …` — child task の修復。
  記録は [inherit.md](2026-12-13-tick-git-nfs-stall/inherit.md)・[probe-events.md](2026-12-13-tick-git-nfs-stall/probe-events.md)・
  [dispatch-fixtures.md](2026-12-13-tick-git-nfs-stall/dispatch-fixtures.md)・[base-contract.md](2026-12-13-tick-git-nfs-stall/base-contract.md)・
  [campaign-boundary.md](2026-12-13-tick-git-nfs-stall/campaign-boundary.md)・[delivery-contract.md](2026-12-13-tick-git-nfs-stall/delivery-contract.md)
- `closeout: offtick の修復結果を集約し、ADR D2〜D5・§9/§10 を実装に合わせ、本番への移行を書く` — offtick.md の集約
- `tick-git-stall record: …`（この task 01M9SF7CEZETH07YRME1Q881YS）— この進捗の節を整え、本番への移行を書いた。記録は [record.md](2026-12-13-tick-git-nfs-stall/record.md)
- `tick-git-stall verify: 提出時の HEAD で必須 3 検査・対象試験・文書の検査を実行し、結果を記録する`（この task）— 「検査（提出時の HEAD）」を書いた。
  記録は [verify.md](2026-12-13-tick-git-nfs-stall/verify.md)
- `tick-git-stall resync: stalled_git の試験 config から土台と重なる [dispatch]・[maintenance] を消す`（unit `resync-config`）— main の取り込みの後、
  `crates/celeris/tests/support/tick_git_stall.rs` の `stalled_git` の extra から `[dispatch] min_free_disk_pct = 0` と `[maintenance] disk_watch = []` の 4 行を消し、
  土台がその値を入れる旨の comment を 3 行足した（`[selfdeploy]` は残した）。製品のコードと ADR は変えていない。記録は [resync.md](2026-12-13-tick-git-nfs-stall/resync.md)
- `tick-git-stall resync: 原因・変えた行・検査の結果を記録する`（unit `resync-config`）— resync.md を足し、この進捗の「検査（提出時の HEAD）」と「変更」を更新した
- `tick-git-stall gate-repro: repo facts の読みを止めて dagbench の drive の stuck を再現する試験と記録を足す`（unit `gate-repro`）— release gate の
  `dagbench_fault` の `restarts: 2` の原因の記録と、直す前に落ちる試験 `dagbench_probe_hold_drive_outlasts_a_held_repo_facts_read`。記録は [gate-flake.md](2026-12-13-tick-git-nfs-stall/gate-flake.md)
- `tick-git-stall gate-fix: dagbench の drive の静止判定が repo facts の読みの未完了を見るように直す`（unit `gate-fix`）— `crates/task-dispatch/src/repo_facts.rs`
  （`RepoFacts::pending_reads`・`PendingReads::is_pending`・`PendingReads::wait` と単体試験 2 件）、`crates/campaign/src/dagbench/celeris_side.rs`（`quiescent`・`drive`）、
  ADR §15、gate-flake.md とこの進捗の更新
- `tick-git-stall gate-fix: 待ち方を PendingReads::wait へ移し、dagbench の module の行を base から増やさない`（unit `gate-fix` の attempt 2）— repo health の
  `size.responsibility-growth` の不合格を直した。`PendingReads::wait` を async にして読みの無いときの sleep を含め、drive の `match` を 1 行の `wait` にした。
  ADR §15 の付記、gate-flake.md とこの進捗の更新

## 解決済みの記載（D5 の扱い・scope の決定）
途中の記録にあった「D5 は未実装」「D5 の対象化・scope は人の決定待ち」は、次のとおり解決した。
- D5 を対象にするか: 旧 ADR §9 は「repro・offtick の対象に D5 を足す replan が要る。この判断は人に回す」と書いていた。人は replan-both を選び、
  repro は配送の pass と D5 の両方を対象にした（上の「直す前の失敗」）。ADR §9 の旧記載は取り除いた（[inherit.md](2026-12-13-tick-git-nfs-stall/inherit.md)）。
- D5 の scope: 旧leaf offtick の scope check が拒んだ 6 path（`task-dispatch` の `dispatcher.rs`・`lib.rs`・`phase_timing.rs`・`repo_facts.rs`、`task-worker` の
  `local_worktree.rs`・`local_worktree/tests.rs`）は、child task 01M9RN5S1F6MTQVJC0ST06BZV8 の計画が expected_write_paths と scope check に含めて承認された
  （ADR §9、[offtick.md](2026-12-13-tick-git-nfs-stall/offtick.md) §4）。人の決定を待つ項目は残っていない。
- D5 の実装: child task が実装し（ADR §10）、上の「直した後」の試験が通る。未実装の残り（`resolve_base` の撤去ほか）は ADR §7 と下の「未解決」にある。
- leaf の記録のうち、書いた時点の予定（repro.md の「後続 offtick unit の担当」、claim.md の「D2・D4・D5 は unit offtick が行う」、inherit.md の
  「fixture 修復は未実施・campaign の停止境界も未修復」、dispatch-fixtures.md の「campaign-boundary の修復と統合後の再検査を待つ」）は、
  offtick.md §2・§5 のとおり後の unit で済んだ。各 leaf の記録にもその旨を 1 行足した。

## 本番への移行
**DB・config の変更は無い。** migration・config の欄の追加・削除・改名は無い（`git diff --stat $(git merge-base HEAD main) HEAD -- crates/task-core/migrations crates/celeris/src/config`
が空。main の取り込みと unit `resync-config` の後の HEAD でも空であることを確かめた）。本番の config の書き換えも要らない。昇格は人が GUI の「リリース」画面から行う。

昇格の後に、人（運用者）が次を実行して確かめる。どれも読むだけで、本番 DB には書かない。`<昇格時刻>` は UTC の時刻、`<本番 DB>` は本番の `config.toml` の
`[db].path`（docs/ops/selfdeploy.md §5b）に置き換える。

1. **`slow tick` の出方。**
   ```sh
   journalctl --user -u 'celeris@*' --since '<昇格時刻>' --no-pager | grep -E 'slow tick'
   ```
   確認方法: `slow tick`（tick が `max(1 s, tick 間隔 × 2)` 以上）と `slow tick phases`（1 s 以上、`steps_us` に段の内訳）の行に
   `dispatch_ready.workspaces.worktree_base` が出ないこと（この段の計時は消した）。NFS が遅い・load が高いときも `duration_ms` が数十秒〜分の単位に
   ならないこと。障害の時は 15535 ms・201.8 s・131.7 s の tick が出た。数十秒以上の tick が出たら、`steps_us` の大きい段を trace (d) の「残り」と照らす。
2. **`daemon_instances.heartbeat_at` の遅れ。**
   ```sh
   sqlite3 -readonly '<本番 DB>' "select instance_id, \"release\", pid, role, heartbeat_at, handoff_requested_at,
     cast(strftime('%s','now') - strftime('%s', heartbeat_at) as integer) as lag_secs
     from daemon_instances order by heartbeat_at desc limit 3"
   ```
   確認方法: 数分おきに数回読み、`role = 'active'` の行の `lag_secs` が tick の間隔の数倍に収まること（障害の時は 3 分 25 秒と 2 分弱 進まなかった）。
   load が高い・git が D state のときも進むこと。`handoff_requested_at` が立ったまま `heartbeat_at` が止まる組み合わせが出ないこと。
3. **配送の pass が重なって起こされなかった log。**
   ```sh
   journalctl --user -u 'celeris@*' --since '<昇格時刻>' --no-pager | grep 'delivery pass still running'
   ```
   確認方法: 前の pass が走っている間、tick は新しい pass を起こさず、この行を出す。経過が 600 s（`MERGE_TIMEOUT`）未満なら debug、600 s 以上なら warn で、
   `running_secs` に経過秒数が入る。debug の行は debug の log を有効にしたときだけ見える。warn が出たら、配送の git が D state でないかを
   `ps -eo pid,stat,etime,wchan:24,args | grep '[g]it '`（STAT が `D`、wchan が `rpc_wait_bit_killable` など）で見る。git が答えを返さない配送の行は
   `MergeQueued` のまま残り、`delivery: git read gave no answer; row left as merge_queued for the next pass`（warn）だけが出る（受信箱の notice は未実装。「未解決」）。
4. **書き込みの段のために handoff が待った log と所要。**
   ```sh
   journalctl --user -u 'celeris@*' --since '<昇格時刻>' --no-pager | grep -E 'handoff deferred: delivery write stage held|active -> draining'
   ```
   確認方法: promote の handoff の要求が配送の書き込みの段と重なると、旧 active は毎 tick `handoff deferred: delivery write stage held`（warn）を出し、
   draining を書かない。`request_age_secs` は handoff の要求が立ってからの秒数、`held_secs` は書き込みの段が持たれてからの秒数。所要は、最初の
   `handoff deferred` の行から `active -> draining` の行までの時間で測る。この間も heartbeat は進み、promote.sh の `poll …/health` は旧 release の `role=active` を
   見続ける（heartbeat が止まった障害とは区別できる）。promote.sh は 60 秒で諦めるので、書き込みの段が終わって `handoff deferred` が出なくなってから
   promote をやり直す。
5. **`repo_facts_pending` の見送り（任意）。** probe の答えが出るまで dispatch は見送られ、`repo_facts_pending; not dispatching yet`（debug）が出る。
   同じ task の見送りが数分を超えて続くなら、3 と同じ `ps` でその repo の git が D state でないかを見る。

**gate-fix の直し（ADR §15）は本番に影響しない。** DB・config を変えない（migration・config の欄の差分は無い）。`RepoFacts::pending_reads` と
`PendingReads::wait` の呼び出し元は dagbench の drive（`crates/campaign/src/dagbench/celeris_side.rs`）だけで、本番の daemon は呼ばない。tick・dispatch・heartbeat・handoff の挙動は変わらず、
昇格の後に確かめることも増えない（上の 1〜5 のまま）。

**handoff の待ちの上限についての制約（ADR D4・§7）。** 書き込みの段の長さの名目の値は、`MERGE_TIMEOUT` 600 s + 照合 20 s + `PUSH_TIMEOUT` 120 s
（+ `start_prepare` の起動）で、およそ 740 s である。これは**保証ではない**。上限の実装（`task_ops::changes::run`）は打ち切りの SIGKILL の後に上限なく
待つ（`rx.recv()`・pipe の `join`）。書き込みの段の git が NFS の D state で SIGKILL でも回収できなければ、書き込みの段は終わらず、handoff の待ちに
厳密な上限は無い。NFS の D state の git が SIGKILL で終わるかは未確認（trace (c)）。この場合も heartbeat は進み、`handoff deferred` の行が `held_secs` を増やしながら
出続ける。`held_secs` が 740 を超えて増え続けるときは、3 の `ps` で書き込みの段の git（`merge --ff-only`・`rev-parse HEAD`・`push`）が D state かを確かめ、
人が判断する（この task は対処の手順を決めていない。上限を足すのは「提案」3）。

## 未解決
- D3 の残り: 不明が 1 時間を超えて続く配送の行の受信箱の notice は未実装（`Delivery` に `updated_at` が要り、DB の変更になる）。`is_dirty` の `None` は今も
  Blocked「未コミットの変更」のまま（不明に統一していない）。ADR D3 の実装の注・§7。
- 必須検査の照合の読み（`ls-tree`・`show`・`rev-parse ^{tree}`）の失敗は今も再 review の理由で、ADR D3 の表の「不明」に入れていない（試験 `required_definition_absence_is_allowed_but_git_and_parse_failures_are_rejected` が今の挙動を固定。[claim.md](2026-12-13-tick-git-nfs-stall/claim.md) の未解決）。
- D5 の残り: 本番の呼び出し元の無い `resolve_base` の撤去、`RepoFacts::base_for` の `is_dir()` の stat 失敗を不明にすること、読めない `.git` と中身の空の
  `.git` を分ける規則（ADR §13）、`git_within` と `changes::run` の上限つき起動の統合、merge の後の世代破棄を配送から dispatcher まで通して見る integration 試験。
- `task_ops::changes::run` の SIGKILL の後の待ちに上限が無い。書き込みの段の git が D state のとき、handoff の待ちは名目の 740 s を超えうる（上の制約）。
- NFS で D の git が SIGKILL で終わるか、同時刻に D だった別の `git merge-base` の呼び出し元、観測した process が `resolve_base` と `release_contains` の
  どちらのものかは未確認。
- trace (d) の「残り」の同期の git は tick の thread に残っている。
- release gate の `dagbench_fault` の失敗（gate-flake.md）: gate の run の中で落ちた系（baseline・celeris）と drive の Err の文は、制御 process の log が残って
  いないので未確認。直しは決定的な再現の試験で確かめた。gate そのものでの再確認は次の release gate になる（全体の試験は release gate だけで流す）。
- dagbench の通知主導の drive は、repo facts の読みの完了では起きない（受信の有界の待ちが間隔を兼ねる。ADR §15）。静止と数えないので誤った `stuck` にはならない。

## 提案
1. trace (d) の「残り」（`ensure_blocking`・`integration.rs`・`worker_finish::repair_git`・`review_spawn::sync_onto_target`・`wu_base.rs`・`integration_wait` ほか）を、
   ADR D1 の原則で結果を使う単位（review の完了処理・段の統合・片付け）ごとに blocking worker へ移す後続 task。
2. `task_ops::delivery::begin` の打ち切りを `RefsUnresolvable`・`NoCommits` の skip にせず、不明として review の完了を「配送の開始待ち」で止める後続 task（ADR D6・§7）。
3. `changes::run` の SIGKILL の後の待ちに上限を足し、返らない子を切り離す（thread を detach し pid を log に残す）後続 task。これで handoff の待ちに上限が付く（ADR §7）。
4. D3 の notice と `is_dirty` の不明化（DB の変更を伴う）、D5 の残り（`resolve_base` の撤去ほか）の後続 task。
5. 範囲外（この task では扱わない）: 登録 repo の置き場（`/home/rmaeda/workspace/agent-platform` は NFS 上）と host の設定。登録 repo の `.git` を local disk に置く案、
   NFS の mount の設定、scratch gc と load の重なりは、別 task で検討する。
