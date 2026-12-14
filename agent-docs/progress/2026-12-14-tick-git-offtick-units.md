---
title: tick の外に残った同期 git を、結果を使う単位ごとに blocking worker へ移す（片付けの単位）
tasks: [01M9T1CGCHWKGSQB93PNDQ4NAR]
status: done
updated: 2026-12-14
---
# tick の外に残った同期 git を、結果を使う単位ごとに blocking worker へ移す（片付けの単位）

完了日: 2026-12-14

## 結論
- task 01M9R6N4KZH4 の進捗 `2026-12-13-tick-git-nfs-stall.md` の「提案」1 を扱った。trace (d) の「残り」を今の main（基準 `git merge-base HEAD main`）で
  確かめ直し、下の表に「移した」「残した（理由）」を書いた。
- 移したのは **片付け** の単位の 2 経路: 中止・終端の作業場所の片付け（`HostMaintenance::cleanup_cancelled_worktrees` の `worktree remove`・`worktree prune`・
  `branch -D`・`status --porcelain`）と、評価 run の試行の終端の `git worktree remove`（`eval_trials.rs` の `remove_eval_trial_files`）。どちらも
  `HostMaintenance` の片付けの worker（std の thread、同時に 1 本）が走らせ、tick はその終わりを待たない。
- 残したのは、git の結果をその tick の状態遷移（WU の起動・段の統合・review の起動と差し戻し・完了の確定・依存の待ち）に使う単位。移すには
  「git の結果を待つ」状態と、待つ間の見送り・再起動の後のやり直しの規則を単位ごとに決める必要があり、1 回の run の範囲を超える（「提案」1）。
  `worker_finish.rs` の `repair_git` は高 risk の path class `worker-finish` に当たる。
- 設計（待つ間の見せ方・daemon の再起動の扱い・残した単位の共通の理由）は [ADR 2026-12-13-tick-git-nfs-stall §17](../adr/2026-12-13-tick-git-nfs-stall.md)。
- 01M9R6N4KZH4 の提案 2（`task_ops::delivery::begin` の打ち切り）・提案 4（D3 の notice・`is_dirty`・D5 の残り）・提案 5（登録 repo の置き場・NFS・host の設定）
  には手を入れていない。DB・config・systemd は変えていない。

## trace (d) の確かめ直し（基準 `git merge-base HEAD main` の行番号。`crates/` を省く）
「単位」は git の結果を使う仕事のまとまり。「tick の段」は `Dispatcher::tick` の `steps.mark` の名前。

| # | trace (d) の行 → 今の main の位置 | git | 単位（tick の段） | 扱い | 理由 |
|---|---|---|---|---|---|
| 1 | `task-dispatch/src/host_maintenance.rs` の `cleanup_cancelled_worktrees`（中止: `task_repos.rs:112` `remove_for_cancel` → `local_worktree.rs` `remove_with_branch`。終端: `status_is_clean`） | worktree remove・prune、branch -D、status | 片付け（`scratch_and_build_caches`） | **移した** | 結果は log と「未コミットの変更」の 1 行だけで、tick の判断に使わない。片付けの worker へ（ADR §17） |
| 2 | `dispatcher/eval_trials.rs:291-304`（`remove_eval_trial_files`、上限なしの `Command::output()`） | worktree remove | 片付け（評価 run の終端。`drain_completions`・`tick_eval_trials`・起動時の回復） | **移した** | 同上。試行の root の下かの判断は tick に残し、git と削除を同じ worker の待ちに積む。git は上限つき（`GIT_WRITE_TIMEOUT`）に変えた |
| 3 | `local_worktree.rs` `resolve_base`・`is_git_repo` | rev-parse、merge-base | dispatch の base | 前の task で移した（D5） | `task_workspaces_for` は marker と repo facts を読む。`resolve_base` は本番の呼び出し元が無い（ADR §7。提案 4 の範囲で触らない） |
| 4 | `dispatcher/workspaces.rs:325,502,504` | symbolic-ref、rev-parse | — | 今の main に無い | D5 で marker が正本になり、`workspaces.rs` に git の呼び出しは残っていない（grep で 0 件） |
| 5 | `local_worktree.rs:107` `ensure_blocking` ← `dispatcher/dispatch_run.rs:329`（WU の `ScopeEnv`）、`dispatcher/work_units.rs:827`（`prepare_work_unit_workspace`）、`dispatcher/phase_integration.rs:345,599`、`integration.rs:252`（`ensure_wu_worktree`） | worktree prune・add ほか | WU の起動・段の統合（`dispatch_ready`・`drain_completions`） | 残した | 用意できたかを同じ tick の WU の起動・統合の開始に使う。移すには「worktree の用意を待つ」見送りの規則（D5 の repo facts と同じ形）が要る。#6・#7 と同じ単位 |
| 6 | `dispatcher/wu_base.rs:14-69` ← `dispatch_run.rs:347`、`work_units.rs:83` | rev-parse、add、write-tree ほか（上限なし） | WU の起動（`dispatch_ready`） | 残した | 起動の直前に scope の基準を作り、その結果で run を起こす。#5 と同じ単位 |
| 7 | `integration.rs` の `git`（:78）を使う `rev_parse`・`commit_in`・`is_ancestor`・`commit_all`・`uncommit`・`archive_wu_branch`・`diff_stat`・`remove_wu_worktree` ← `phase_integration.rs:353-443,894,1520`、`work_units.rs:858-902,1052,1061`、`tree_units.rs:907,919`、`worker_finish.rs:639` | rev-parse、merge-base、add、commit、worktree（上限なし） | 段の統合・WU の完了処理（`drain_completions`・`dispatch_ready`） | 残した | 結果（sha・祖先か・commit できたか）を同じ tick の WU と統合依頼の行に書く。`integrate` 本体は既に `phase_integration.rs:670` の spawn_blocking |
| 8 | `dispatcher/worker_finish.rs:9-49,143`（`repair_git`） | symbolic-ref、status、reflog、rev-parse、rebase --abort、reset（上限なし） | run の完了処理（`drain_completions`） | 残した | 作業ツリーを直してから完了を確定する。高 risk の path class `worker-finish`（`completion-not-self-reported`・`lease-single-holder`）で、完了処理を 2 段に分ける設計 review が要る |
| 9 | `dispatcher/write_set_record.rs:66,93,143` | run_start_head、diff（30 s 名目） | run の起動と完了処理 | 残した | 起動の前に開始の HEAD を読み、完了処理で差分を読む。読めなければ `incomplete` と記録する既存の規則がある。#5・#8 の単位と一緒に移す |
| 10 | `dispatcher/review_spawn.rs:502-656`（`rev_parse`・`is_ancestor`・`:535` `sync_onto_target`）、`:56`・`:922`（diff）、`:1021-1023`、`dispatcher/behind_target.rs:21`（`review_target`） | rev-parse、merge-base、merge、diff | review の起動（`drain_completions`・`recover_reviews`） | 残した | 同期の結果（UpToDate・Rebased・Conflict・Failed・Dirty）で review を起こすか差し戻すかを同じ tick に決めて DB に書く。「同期を待つ」review の状態と再起動の後のやり直しの規則が要る |
| 11 | `dispatcher/stale_priority.rs` → `review_spawn.rs:1189-1196` `observe_behind_target` → `task-ops/src/behind_target.rs:29-46` | rev-parse ×2、rev-list（30 s 名目） | review の順番（`recover_reviews`） | 残した | ADR-0130 D4 は順番を「同期の直前に測った値」で決める。cache の値にすると契約が変わる。#10 と一緒に移す |
| 12 | `task-ops/src/dep_integration.rs:74-95`（`dependency_state`。`stranded.rs:571` `ancestor`、`changes::resolve_default_branch`）← `dispatcher.rs:1923`（`integration_wait`）、`work_units.rs:687`（`settle_external`）、`task-ops/src/tree.rs:786`（`unit_task_deps`） | rev-parse、merge-base、symbolic-ref | 依存の待ち（`dispatch_ready`・`settle_and_tree_units`） | 残した | 同じ答え（依存先が既定 branch に入ったか）を 3 か所が同期に使う。依存先ごとの答えの cache と、答えが無いときの待ちの理由（`TaskWait` の新しい原因。task-core の型と画面）が要る |
| 13 | `task-ops/src/delivery.rs` の `begin` ← `review_spawn.rs:722` | rev-parse、merge-base（10 s 名目 ×4） | 配送の開始 | 範囲外 | 人の決定（提案 2 は起票しない） |
| 14 | `root_done_probe.rs:276-300`（`progress_markdown`、上限なし） | grep、show | CoS の root 完了の要約（`tick_cos_chat_launch`） | 残した | 集めた事実をその tick の起動の判断に使う（root_done の行の状態）。事実を集める段を行の状態に足す設計が要る |
| 15 | `dispatcher/eval_trials.rs:713-722`（`eval_prepare_worktree`、上限なし） | worktree add | 評価 run の起動（`tick_eval_trials`） | 残した | 切れたかで評価 run を起こすか試行を error にするかを同じ tick に決める。評価 run の起動の単位 |
| 16 | `health_review/policy.rs:219,260,290`、`health_review/check_item.rs:534`（`head_commit`）、`health_review/target_base.rs:40`、`checkpoint.rs:43`（`gather_repo_facts_from`。`review_verdict.rs:612`・`phase_integration.rs:1175`） | show、rev-parse、archive、diff ほか（policy は期限つき） | review の判定・段の統合 | 残した | review の判定の材料で、その tick の判定に使う。#10 の単位（check_item・target_base・checkpoint は trace (d) に無かった行。上限と tick の thread かは未確認） |
| 17 | `celeris/src/doc_gardener.rs:162` | resolve_default_branch（30 s 名目） | `doc_gardener::tick` | 残した | repo に既定 branch の名前が設定されていれば git を呼ばない。設定の無い repo だけの経路で、移すなら pass ごと worker へ（配送の pass と同じ形） |
| 18 | `dispatcher/run_context.rs:865`（`repo_doc_items`） | resolve_default_branch | run の文脈の組み立て | 残した | trace (d) に無かった行。tick の thread かは未確認。#5 の WU・run の起動の単位で確かめる |
| 19 | `celeris/src/delivery.rs` の配送の pass の git | — | 配送 | 前の task で移した（D2） | `delivery::spawn_pass` の blocking worker |

tick の外と確かめたもの（対象外）: `host_maintenance.rs:733`（seed の更新の別 thread）、`health_review/inventory.rs:301`（`InventoryRuns` の blocking pool）、
`stranded.rs` の `release_contains`・`releases.rs`・`release_notes.rs`（API）、`daemon/stranded_sweep.rs`（spawn_blocking）、`scratch_gc.rs:560` の
`commit_distance`（`worker_task.rs` の spawn_blocking。trace (d) の注）。`view.rs`・`notify`・`knowledge_*` の間接呼び出しまで網羅したかは今回も **未確認**。
表は `crates/{celeris,task-dispatch}/src` の `Command::new("git")`・`task_ops::changes::{git,resolve_default_branch,...}` の grep と、trace (d) の各行の
呼び出し元の追跡で作った。

## 方式（ADR §17）
- tick の片付けの段は、store を読んで片付ける task を決め（`plan_workspace_cleanup` は変えない）、`task_workspaces` の記録を手放し、git を伴う部分
  （`WorkspaceCleanupJob`: 中止の `RemoveCancelled`、終端の `KeepTerminal`、評価 run の `RemoveEvalWorktree`）を片付けの worker に渡して返る。
- worker は同時に 1 本（`WorkspaceCleanupFlight`。`JoinHandle` と開始時刻）。走っている間の tick は何も決めず、`workspace cleanup still running`
  （`running_secs`。600 s 未満 debug、以上 warn）を出す。評価 run の片付けは worker の待ちの列に積み、次の片付けの段で起こす。
- 中止の片付けは target の錠を tick が取り、git が終わるまで worker が持つ。`in_flight` には数えない（drain・handoff を延ばさない）。
- 再起動: worker と待ちの列は process 内だけ。途中で終わると作業場所は残り、DB は変わらない（今までの `task_workspaces` の扱いと同じ）。

## 変更（commit は件名で挙げる。基準は `git merge-base HEAD main`）
- `tick-git-offtick adr: 片付けの git を tick の外の worker へ移す設計と、待つ間の見せ方・再起動の扱い・残した単位を ADR tick-git-nfs-stall §17 に書く`
- `tick-git-offtick repro: 中止した task の worktree remove を FIFO で止めると Dispatcher::tick が返らないことを再現する`（試験だけ）
- `tick-git-offtick fix: 中止・終端の作業場所の片付けの git を tick の外の blocking worker（同時に 1 本）で走らせる`
- `tick-git-offtick repro: 評価 run の試行の worktree remove を FIFO で止めると Dispatcher::tick が返らないことを再現する`（試験だけ）
- `tick-git-offtick fix: 評価 run の試行の worktree の片付け（git worktree remove）を片付けの worker に回す`
- `tick-git-offtick record: 進捗に trace (d) の確かめ直しの表・試験の結果・本番への移行を書く`（この file）

## 変えた行
- `crates/task-dispatch/src/host_maintenance.rs`
  - `cleanup_cancelled_worktrees`: git を呼ばず、`WorkspaceCleanupJob` を集めて `WorkspaceCleanupFlight::start` に渡す。前の worker が走っていれば何もしない。
    判断の部分は `plan_cleanup_jobs` に分け、store の読みが途中で失敗して `Err` を返すときも、それまでに手放した作業場所と待ちの片付けは worker に渡す
    （記録を手放した後に捨てない）。
  - 足したもの: 定数 `WORKSPACE_CLEANUP_WARN_AFTER`（600 s）、`enum WorkspaceCleanupJob`、`struct WorkspaceCleanupFlight`（`still_running`・`queue`・
    `take_queued`・`start`）、worker の本体 `run_workspace_cleanup`、`HostMaintenance` の欄 `workspace_cleanup`、`queue_eval_worktree_removal`、
    試験用の `workspace_cleanup_running`・`join_workspace_cleanup`（`#[cfg(test)]`）。
  - `KeepTerminal` の記録の失敗（`events_for`・`append_event`）は tick の `Err` でなく worker の warn になった。
  - 試験 `structure_guard_host_maintenance` の欄の一覧に `workspace_cleanup` を足した（新しい欄も private で `HostMaintenance` が持つ。
    guard の不変条件「欄は private、owner の module は `Dispatcher` を受けない」は変えていない）。
- `crates/task-dispatch/src/dispatcher/eval_trials.rs`: `remove_eval_trial_files` の上限なしの `git worktree remove` と `remove_dir_all` を
  `self.maint.queue_eval_worktree_removal` に置き換えた（root の下かの判断と scratch の target の削除は今のまま）。
- `crates/task-dispatch/src/dispatcher/housekeeping.rs`: 試験用の `Dispatcher::settle_workspace_cleanup`（`#[cfg(test)]`）。
- 試験: `dispatcher/tests/tick_git_stall_cleanup.rs`（新規。偽の git `GitGate` と `tick_waited_for_git`）、`dispatcher/tests/mod.rs`（module の登録）、
  `dispatcher/tests/eval_trial_dispatch.rs`（新しい試験 1 件と既存 3 件の待ち）、`dispatcher/tests/git_workspace.rs`（既存 3 件の待ち）。
- 文書: ADR `2026-12-13-tick-git-nfs-stall.md`（§17 を足し、§7 の 1 項目目・状態の行・front matter の tasks を更新）、この進捗。

## 試験（守る不変条件と、既存の試験で検出できない理由）
- 不変条件: tick の thread は片付けの git の終わりを待たない（git が返らない間も `Dispatcher::tick` が返り、tick loop の次の `Supervisor::step` が
  heartbeat を打てる）。既存の片付けの試験は速い local の git を使い、git を止めないので検出できない。
- 偽の git（`GitGate`）: `PATH` の先頭に置く台本で、`arm` の後は引数に ` worktree remove ` を含む呼び出しだけ FIFO から 1 行読むまで止まり、他は本物の git に
  委ねる。git は gate を開けるまで返らないので、成否は時間に依らない。見張りの thread は tick が 5 s（`OBSERVE`）で返らなければ gate を 1 本開けて
  tick を返させ「待った」と答える（直す前の code で試験が永く止まらないための保険）。実時間の sleep で成否を決めていない。
- `tick_git_stall_cancel_cleanup_tick_returns_while_worktree_remove_blocks`: 中止の片付けで tick が返る、worker が走っている間の 2 回目の tick も返り
  2 本目を起こさない、gate を開けると worktree とブランチが消える。
- `tick_git_stall_eval_cleanup_tick_returns_while_worktree_remove_blocks`: 評価 run の試行が終わるまでの全ての tick と、片付けの後の tick が返る。
  git が返るまで worktree は残り、gate を開けると消える。
- 既存の試験の変更（弱めていない）: `cancelling_a_task_removes_its_worktree_and_branch`・`a_dirty_worktree_is_kept_and_a_progress_line_is_appended`・
  `a_worktree_survives_the_terminal_state_together_with_its_branch`（`git_workspace.rs`）と `eval_trial_target_removed_after_scoring`・
  `eval_recovery_errors_trial_of_dead_owner_and_cancels_run_row`・`live_handoff_keeps_running_eval_trial`・`eval_cleanup_refuses_paths_outside_roots`（`eval_trial_dispatch.rs`）は、tick の後に worker の終わりを待つ 1 行（`join_workspace_cleanup`・
  `settle_workspace_cleanup`。出来事待ち）を足しただけで、assert は変えていない。

### 直す前の失敗
- 中止の片付け: commit `tick-git-offtick repro: 中止した task の …` の時点（本体は基準のまま）で
  `cargo nextest run -p task-dispatch -E 'test(tick_git_stall_cancel_cleanup_)'` → **exit 100、1 failed**
  （`tick は片付けの git（worktree remove）の終わりを待たない`。5.40 s）。
- 評価 run の片付け: commit `tick-git-offtick repro: 評価 run の …` の時点（本体は中止の片付けの fix まで）で
  `cargo nextest run -p task-dispatch -E 'test(tick_git_stall_eval_cleanup_)'` → **exit 100、1 failed**
  （`tick は評価 run の片付けの git（worktree remove）の終わりを待たない`。5.32 s）。
- repro の試験は直す前の code で使える口（`Dispatcher::tick`）だけを使い、fix の commit で worker の終わりを待つ assert を足した。

### 直した後
- `cargo nextest run -p task-dispatch -E 'test(tick_git_stall_) or test(/eval_/) or test(/git_workspace::/) or test(/cleanup/) or test(/cancel/)'`
  → **exit 0、90 passed**（評価 run の fix の後の作業ツリーで実行）。
- 提出時の HEAD の結果は「検査」。

## 検査（提出時の HEAD で実行。基準は `git merge-base HEAD main`）
コードの最後の変更（`tick-git-offtick fix: 評価 run の …`）の後、この進捗の file だけを変えた HEAD で実行した（基準からの差分の crate は同じ）。
- `bash scripts/dev/test-affected.sh` → **exit 0**。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
  nextest **4204 tests run: 4204 passed、11 skipped**（482 s）。script bundle の SKIP 0 件。repo-health は `verdict=pass`・`new=0`・`worsened=0`（全体 744 s）。
  - 途中の 1 回目は exit 100: `task-dispatch host_maintenance::structure_guard_tests::structure_guard_host_maintenance` が、`HostMaintenance` の欄の一覧に
    新しい欄 `workspace_cleanup` が無いことで落ちた（4203 passed、1 failed）。一覧に足して片付けの fix の commit にまとめた。2 回目（exit 0、4204 passed）の後、
    `plan_cleanup_jobs` の分離（store の読みの失敗で片付けを失わない）を評価 run の fix の commit にまとめ、3 回目が上の結果。
- `cargo clippy --workspace --all-targets -- -D warnings` → **exit 0**。`cargo clippy --workspace -- -D warnings` → **exit 0**。
- `cargo fmt --all -- --check` → **exit 0**。
- `sh scripts/dev/progress-index.sh --check` → **exit 0**（`progress-index --check: ok`）。

## 本番への移行
- DB・config・systemd の変更は無い。昇格した release の daemon が新しい挙動になる。運用者は次を **読むだけ** で確かめる。
1. slow tick の phases: `journalctl --user -u 'celeris@*' --since '<昇格の時刻>' | grep 'slow tick'` の `report` の `step_us` で、`scratch_and_build_caches` が
   中止の片付けの git の時間を含まなくなる（中止した task がある tick でも数 ms〜数百 ms）。数十秒以上が出たら、表の「残した」行の段
   （`drain_completions`・`dispatch_ready`・`recover_reviews`・`tick_cos_chat_launch`）と照らす。
2. active の heartbeat の遅れ: `sqlite3 -readonly <本番 DB> "select instance_id, role, heartbeat_at from daemon_instances where role='active'"` を 2 回、
   tick の間隔（config の `tick_ms`）より長く空けて読み、`heartbeat_at` が進むこと。中止した task の片付けの最中（下の log が出ている間）も進むこと。
3. 片付けの worker の log: `grep 'workspace cleanup still running'`。600 s 以上で warn に上がる。warn が続くなら、その間 `ps -eo pid,stat,etime,args | grep 'git .*worktree remove'`
   で D state の git を探す（NFS の待ち）。heartbeat は進み続けるのが正しい挙動。worker が返らない間、次の片付け（他の中止 task・評価 run の試行）は
   待つ。
4. 片付けの結果は今までと同じ行（`cancelled: the worktree and its branch are gone`、`cancelled: could not remove the worktree; leaving it for a human`、
   `eval trials: could not remove the work tree`）で、tick の後に遅れて出る。
- 片付けの途中で daemon が再起動（handoff を含む）すると、その作業場所は残る（ADR §17）。気になるときは `git -C <repo> worktree list` で
  `celeris/<task_id>` の worktree を確かめ、人が `git worktree remove` する（今までと同じ）。

## 未解決
- 表の「残した」行（#5〜#12、#14〜#18）は tick の thread で git を待つ。heartbeat・handoff はそこで止まりうる。
- trace (d) に無かった #16 の一部と #18 が tick の thread かは未確認。`view.rs`・`notify`・`knowledge_*` の間接呼び出しも未確認。
- 片付けの worker が返らない git に握られると、後続の片付けはその間待つ（tick は止まらない）。`remove_for_cancel` の git は task-worker の
  `git_within`（300 s、SIGKILL の後は回収まで待つ。ADR §7 の D5 の残り「`git_within` と `changes::run` の統合」）を使う。

## 提案
1. 残した単位を 1 単位ずつ別 task で移す（どれも設計 review が要る。推奨の順）:
   (a) review の起動の同期（#10・#11・#16。`sync_onto_target` を review の run の前段の blocking worker にし、「同期を待つ」状態と再起動の後のやり直しを決める）、
   (b) WU の起動と段の統合（#5・#6・#7・#9。D5 の repo facts と同じ「答えが無ければ見送る」形）、
   (c) 依存の待ち（#12。依存先ごとの答えの cache と `TaskWait` の原因）、
   (d) run の完了処理の `repair_git`（#8。`worker-finish` の高 risk の path）、
   (e) CoS の root 完了の要約の事実（#14）、評価 run の起動（#15）、`doc_gardener`（#17）。
2. #16 の一部と #18 が tick の thread かを確かめ、trace の表に足す。
