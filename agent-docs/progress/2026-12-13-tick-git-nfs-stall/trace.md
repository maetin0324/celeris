---
title: tick-git-stall trace — 止まった git 呼び出しの呼び出し元と tick の中の同期の git
tasks: [01M9R6N4KZH4GBNCC9F5RAY3WN]
status: done
updated: 2026-12-13
---
# trace: 止まった git 呼び出しの呼び出し元と tick の中の同期の git

完了日: 2026-12-13。コードは変えていない。行番号はこの WorkUnit の base（`$CELERIS_WU_BASE`）のもの。`crates/` は省く。

## 結論
- 04:43〜04:49Z に heartbeat と handoff を止めたのは、`delivery::tick` ではなく `Dispatcher::tick` の `dispatch_ready`。時間の大半は `dispatch_ready.workspaces.worktree_base`、つまり登録 repo への上限なしの git（本番の log で確認）。
- 観測した `merge-base --is-ancestor` に最も合う呼び出しは `task-worker/src/local_worktree.rs:400-403` の `resolve_base`。第 1 引数は **main の HEAD**、第 2 引数は **current release の sha**。
- 依頼にあった「第 1 が branch の head、第 2 が main」という想定と、候補の `delivery.rs` 272・441・465・1049 は合わない。

## (a) 呼び出し元

### resolve_base（`task-worker/src/local_worktree.rs:388-415`）
- `:389` `rev-parse refs/heads/main`、`:398` `rev-parse <current>^{commit}`、`:400-403` `merge-base --is-ancestor <main_sha> <current_full>`。
- 起動は `:473-481` の `git()`。`Command::new("git").arg("-C")…output()` で、**時間の上限が無い**。`-c` 引数も付かないので、観測した command line の形と一致する。
- `current_full` は `dispatcher/workspaces.rs:518-524` が `current/manifest.json` から読んだ値（`local_worktree.rs:419-432`）。`rev-parse` を通すので 40 桁になる。
- 引数の裏付け: `git reflog show main` では、main は 04:38:54Z の fast-forward から 05:10:14Z まで観測の第 1 引数の commit を指していた。第 2 引数は当時 active だった release の commit。main が本番より先に進んでいるので、結果は「祖先でない」（exit 1）になる。

### 本番の log（`journalctl --user`、pid 2847866。読んだだけ）
| tick の終了時刻 | `Dispatcher::tick` の所要 | `dispatch_ready` | うち `worktree_base` |
|---|---|---|---|
| 04:43:04Z | 9.5 s | 9.0 s | 8.8 s |
| 04:43:27Z | 15.5 s | 15.1 s | 14.8 s |
| 04:46:52Z | 201.8 s | 187.9 s | 176.0 s |
| 04:49:06Z | 131.7 s | 130.7 s | 126.0 s |
| 04:49:49Z | 22.8 s | 22.0 s | 21.7 s |

- 201.8 s と 131.7 s の tick は、heartbeat が進まなかった 04:43:29Z〜04:46:54Z、04:46:54Z〜04:48:51Z 以降と重なる。
- 観測した子 process は 04:48:51Z に 1 分 56 秒経過していたので、起動は 04:46:55Z ごろ。126 s を使った tick の開始直後にあたる。
- 04:46:54Z の `dropped a handoff request whose requester is gone`（request_age_secs 153）は、tick が返った後の最初の `Supervisor::step` が、1 回目の promote の要求を読んだ記録。
- `slow tick` の計時は `daemon/tick_loop.rs:631` から始まるので、`delivery::tick`（`:244`）の時間は上の表に含まれない。

### 同じ command line になる別の経路
`task-ops/src/stranded.rs:119-140` の `release_contains` も `git -C <repo> merge-base --is-ancestor <branch_head> <release_sha>` を上限なしで起こす。第 1 引数の commit は task branch の head がそのまま main に fast-forward されたものなので、command line だけではこの 2 つを区別できない。
- `release_contains` は API の一覧（`task-api/src/handlers/tasks.rs:360-362`、`?with=integrations`）と詳細（`:758`）から `view.rs:1618` 経由で呼ばれ、どちらも `state.blocking`（spawn_blocking）の上で走る。**tick は塞がない**。
- 観測された 1 本目の process がどちらのものかを直接示す情報（親 thread の stack など）は無い（**未確認**）。`resolve_base` を選んだ根拠は上の log の時間の一致。どちらであっても、tick を止めたのは `worktree_base` の時間。
- 同時刻に D だった別の `git merge-base`（cwd 不明）の呼び出し元は **未確認**。

### 候補だったが合わないもの
| 箇所 | 合わない点 |
|---|---|
| `celeris/src/delivery.rs:272`（target, head） | 第 1 が main、第 2 が task branch の head。第 2 引数の release の commit を head に持つ配送が要る。`changes::git` 経由なので `-c core.quotePath=false` が付く |
| `delivery.rs:441`・`:465`（base, head） | 同上 |
| `delivery.rs:1049`（old.head, release.sha12） | 第 2 引数が 12 桁。`-c` が付く |
| `task-ops/src/delivery.rs:365-368`（head, base） | 第 2 が現在の main で、当時の main は第 2 引数の commit ではない。`-c` が付く |
| `celeris/src/releases.rs:285-286` | 第 2 引数が `main` という名前 |

`-c` による除外は、運用者の引用が command line をそのまま写していることを前提にする。

## (b) tick のどの段から同期に呼ばれるか
`daemon/tick_loop.rs` の 1 周は `supervisor.step`（`:130`。heartbeat と handoff の応答）→ 裏方（`delivery::tick` は `:244`）→ `dispatcher.tick()`（`:636`）→ `sleep`（`:692`）の順で、直列に走る。どれかが戻らなければ次の `step` は来ない。

止まった経路: `Dispatcher::tick`（`task-dispatch/src/dispatcher.rs:1615`）→ `dispatch_ready`（`:1876`）→ `dispatch_one`（`:1933`、`dispatcher/dispatch_run.rs:40`）→ `task_workspaces_for`（`dispatch_run.rs:292`・`:1097`・`:1108`、定義は `workspaces.rs:272`）→ `worktree_base_for`（`workspaces.rs:310`）→ `worktree_base`（`:518-524`）→ `resolve_base`。spawn_blocking は挟まらない。

`task_workspaces_for` は結果を cache せず、呼ぶたびに repo ごとに `is_git_repo`（`rev-parse --git-dir`）と `resolve_base`（git 2〜3 本）を起こす。review・統合・worker の完了処理など 30 か所以上からも呼ばれる（`grep -rn 'task_workspaces_for(' crates/task-dispatch/src`）。

## (c) 時間の上限は D state の git に効くか
- `task-ops/src/changes.rs:run`（`delivery.rs` の `git_text` 20 s と `task-ops/delivery.rs` の 10 s はこれを使う）は、`recv_timeout` が切れると `kill_group`（`kill` を起こして `.status()` で待つ）→ `kill_pid` → **上限の無い `rx.recv()`** → pipe を読む thread の上限の無い `join`。
- SIGKILL で子が終了すれば上限は効く。終了しなければ戻らない。
- `rpc_wait_bit_killable` は名前のとおりなら SIGKILL で起きる待ちだが、本番の NFS で実際に終了するかは **未確認**。
- `releases.rs:251-280` の `git_status` も `kill` の後の `child.wait()` に上限が無い（tick の外）。
- 今回止まった `resolve_base` には、そもそも上限が無い。

## (d) tick の中で登録 repo に同期で git を呼ぶ箇所
登録 repo の path か、その `.git` を共有する worktree への git を挙げる（worktree への git も NFS 上の `.git` を読む）。「Merging の前後」は `delivery.rs:664-665` の取得（`d.state = Merging` の保存）に対する位置で、配送以外は「—」。「名目」は (c) の条件つきの上限。

| 箇所（file:line） | git | 上限 | tick の段 | Merging の前後 |
|---|---|---|---|---|
| `task-worker/src/local_worktree.rs:389,398,400`（`resolve_base`） | rev-parse, merge-base | **無** | dispatch_ready・review・完了処理（`task_workspaces_for`） | — |
| `local_worktree.rs:310-311`（`is_git_repo`） | rev-parse | 無 | 同上（`workspaces.rs:308,474`） | — |
| `local_worktree.rs:113-137`（`ensure_blocking`） | worktree prune/add ほか | 無 | `dispatch_run.rs:329`、`work_units.rs:827,902`、`phase_integration.rs:345,599` | — |
| `dispatcher/workspaces.rs:325,502,504` | symbolic-ref, rev-parse | 325 は 30 s 名目、502/504 は無 | 同上 | — |
| `task-ops/src/dep_integration.rs:171`、`stranded.rs:575`、`changes.rs:439-471` | rev-parse, merge-base, resolve_default_branch | 無（changes は 30 s 名目） | dispatch_ready の `integration_wait`（`dispatcher.rs:1921`） | — |
| `dispatcher/wu_base.rs:25,45` | rev-parse, add, write-tree ほか | 無 | `dispatch_run.rs:347`、`work_units.rs:83` | — |
| `task-dispatch/src/integration.rs:78-105`（`rev_parse` ほか） | rev-parse, merge-base, add, commit, worktree | 無 | `work_units.rs:858-902,1061`、`phase_integration.rs:353-443,1520`、`tree_units.rs:910-919`（`integrate` 本体は `phase_integration.rs:673` で spawn_blocking） | — |
| `dispatcher/worker_finish.rs:9-19`（`repair_git`） | status, rev-parse, merge-base, reset | 無 | drain_completions | — |
| `dispatcher/write_set_record.rs:66,93,143` | run_start_head, diff | 30 s 名目 | dispatch・完了処理 | — |
| `dispatcher/review_spawn.rs:502-656,922,1021-1023,1263`、`:535` `sync_onto_target` | rev-parse, merge-base, merge, diff | 無（integration の関数）／名目（changes） | drain_completions・recover_reviews | — |
| `dispatcher/stale_priority.rs:73` → `task-ops/src/behind_target.rs:29,46` | rev-list | 30 s 名目 | review の順番決め（recover_reviews） | — |
| `task-ops/src/delivery.rs:353-368`（`begin`） | rev-parse, merge-base | 10 s 名目 | `review_spawn.rs:722` | 配送の行を作る段（取得より前） |
| `task-dispatch/src/root_done_probe.rs:276-300`（`progress_markdown`） | grep, show | 無 | `tick_cos_chat_launch`（`cos_chat/root_done.rs:336`） | — |
| `dispatcher/eval_trials.rs:292,722` | worktree remove/add | 無 | 評価 run の完了・起動 | — |
| `health_review/policy.rs:239,289`（`gate.rs`・`design_gate.rs` 経由） | show, rev-parse, archive ほか | 期限つき（名目） | review の判定 | — |
| `host_maintenance.rs:782-`（`cleanup_cancelled_worktrees`） | status, worktree remove, branch -D | 無 | 中止した task の後片付け | — |
| `celeris/src/doc_gardener.rs:162` | resolve_default_branch | 30 s 名目（設定名があれば git を呼ばない） | `doc_gardener::tick` | — |
| `delivery.rs:144-178`（`maybe_retry_push`→`:105-141`） | rev-list, push | 20 s / 120 s 名目 | delivery::tick | 前 |
| `delivery.rs:639`（`is_dirty`） | status | 30 s 名目 | delivery::tick（MergeQueued） | 前 |
| `delivery.rs:249-250,272`（`check_candidate`） | rev-parse, merge-base | 20 s 名目 | delivery::tick | 前 |
| `delivery.rs:306,313,324,603`（必須検査の照合） | ls-tree/show ほか | 20 s 名目 | delivery::tick | 前 |
| `delivery.rs:441,456-457,465`（`validate_candidate`） | merge-base, rev-parse | 20 s 名目 | delivery::tick | **後** |
| `delivery.rs:477` 以降（`merge_reviewed`） | current_branch, merge | 30 s / 600 s 名目 | delivery::tick | **後** |
| `delivery.rs:702-704`（`has_remote`・`push_merged`） | remote, rev-list, push | 20 s / 120 s 名目 | delivery::tick | **後** |
| `delivery.rs:529-531`（`make_repair`）、`delivery/auto_resolve.rs:258-510` | rev-parse, merge, update-ref ほか | 20 s / 600 s 名目 | delivery::tick（Blocked） | 配送の失敗後 |
| `delivery.rs:826-829` | rev-parse | 20 s 名目 | delivery::tick（修復後の再投入） | 前（MergeQueued に戻す） |
| `delivery.rs:1047-1051`（`close_promoted_prepare_failure`） | merge-base（昇格済み release の数だけ） | 20 s 名目 | delivery::tick（Ready/Blocked） | 後の状態 |

tick の外なので対象外: `stranded.rs` の `release_contains`（API の spawn_blocking）、`releases.rs` の `on_main`・`release_notes.rs`（API）、`daemon/stranded_sweep.rs`（spawn_blocking）、`dispatcher.rs:280-292` の `commit_distance`（`worker_task.rs:549` の spawn_blocking）。

一覧は `crates/{celeris,task-ops,task-dispatch,task-worker}` の grep と呼び出し元の追跡で作った。`view.rs`・`notify`・`knowledge_*` の間接呼び出しまで網羅したかは **未確認**。

## ADR と後続 unit への申し送り
- 配送の pass（`delivery::tick`）だけを tick の外に出しても、今回の停止は直らない。`resolve_base` と `task_workspaces_for` を含む dispatcher の git が対象に要る。
- `resolve_base` が打ち切られた場合、`rev_parse(main)` の失敗は `HEAD` への fallback（`local_worktree.rs:390-395`）、`merge-base` の失敗は「祖先でない」と同じ扱いになる。上限を足すなら、打ち切りを「不明」として dispatch を見送る区別が要る（誤った base から worktree を切らない）。
