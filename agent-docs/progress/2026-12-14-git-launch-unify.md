---
title: git_within と changes::run の上限つき git 起動を 1 つにし、返らない子は切り離す（ADR tick-git-nfs-stall §19）
tasks: [01M9TK04JT56WR2PND2M4VR6ZX]
status: done
updated: 2026-12-14
---
# git_within と changes::run の上限つき git 起動を 1 つにし、返らない子は切り離す（ADR tick-git-nfs-stall §19）

完了日: 2026-12-14

## 結論
- `task_worker::local_worktree` の git（repo facts の probe の読み 30 s、worktree の作成・片付け・submodule の 300 s）は、全て
  `task_ops::changes::git_with_env` → `changes::run` を通る。上限つきで git を起こす実装は `changes::run` の 1 つになった。task-worker は task-ops に
  依存する（repo health の層の規則で runtime → services は許可されている）。
- SIGKILL の後も子が返らないときの扱いは §16（`KILL_GRACE` 5 s の後に切り離して `timed_out` で返す）に決めた。§10（回収まで probe の枠を握る）は取らない。
  理由: 待ち続けると呼び出し元が持つもの（`ensure_blocking` の `.celeris-worktree.lock` の flock、§17 の片付けの worker、run の blocking thread）が
  子と一緒に止まり、同じ root の他の repo の worktree の作成まで止まる。
- §10 の性質（同じ repo の probe の git を増やさない）は `RepoFacts` が保つ。`changes::run` は `git -C <dir>` の子を回収する前に切り離したら、
  回収するまでその dir の数に数える（`changes::detached_in`）。`RepoFacts::get` は数が 0 でない repo に probe を起こさない。
- 設計は [ADR 2026-12-13-tick-git-nfs-stall §19](../adr/2026-12-13-tick-git-nfs-stall.md)。D5・§10・§16・§7 の記述を §19 を指すように直した。
- 範囲: task 01M9T1CGC94MFMEJ5EN01Y1N3Q の進捗の「提案」2 を扱った。「提案」3（切り離した子の件数の上限）、task 01M9R6N4KZH4 の提案 2・4・5
  （`task_ops::delivery::begin`、D3 の notice・`is_dirty`、登録 repo の置き場・host の設定）には手を入れていない。`ensure_blocking` の外側の形
  （名前・引数・戻り値）は変えていない（後続の提案 1 (b) が触る）。

## 変更（commit は件名で挙げる。基準は `git merge-base HEAD main`）
- `git-launch-unify repro: SIGKILL でも終わらない git で local_worktree::git_within が上限の後も返らないことを再現する`（試験だけ。本体は変えていない）
- `git-launch-unify fix: local_worktree の git を task_ops::changes の上限つき起動に通し、切り離した git が残る repo に repo facts の probe を起こさない`
- `git-launch-unify record: ADR §19 と進捗に、扱いの決定・呼び出し元の差・本番への移行を書く`（ADR とこの file）
- `git-launch-unify fix: repo facts の切り離しの試験を別の file に移し、inline の試験の行数の上限を守る`（source-size の `inline_test_size`）
- `git-launch-unify fix: dagbench の probe を止める偽の git を、changes::git_with_env の引数の並びに合わせる`
- `git-launch-unify record: 最終の HEAD の検査の結果を進捗に書く`

## 呼び出し元の振る舞いの差（前 → 後）

上限つきの起動の共通の差（`local_worktree` の全ての git）:
- SIGKILL の後: 前は `rx.recv()` で子の回収と pipe の EOF を上限なく待った。後は `KILL_GRACE`（5 s）の後に切り離して `timed_out = true` で返す。
  warn `process did not finish within the grace after SIGKILL; detached` と、後で回収したときの info `detached child exited and was reaped` が出る（§16）。
- kill の送り方: 前は `nix` の `killpg`・`kill`。後は `kill(1)` で group と（未回収なら）pid に送る（§16 の `kill_group`・`kill_pid`）。
- 環境変数: 前は `GIT_TERMINAL_PROMPT=0`・`GIT_OPTIONAL_LOCKS=0`・`LC_ALL=C`。後はこれに `-c core.quotePath=false`・`GIT_PAGER=cat`・
  `GIT_CONFIG_NOSYSTEM=1`（`changes::git` の組）が加わる。`LC_ALL=C` は `local_worktree` だけに残した。同じ登録 repo への配送・同期の git は前から
  `changes::git` の組で動いている。
- 起動の数え方: `changes::git_spawns_in` に `local_worktree` の git も数えられる（試験用の数）。
- 起動の失敗以外で `None` にならない: 前は `wait_with_output` の I/O の失敗でも `None` だった。後は起動の失敗だけ `None`。

呼び出し元ごと:

| 呼び出し元（経路） | 上限 | 出力の扱い | 打ち切りと git の失敗の区別 | 変えたもの / 変えないもの |
|---|---|---|---|---|
| `probe_read`（`probe_base` ← `RepoFacts` の probe。blocking worker） | 30 s（`changes::GIT_TIMEOUT`、前と同じ値） | exit code・stdout・stderr を `probe_revision`・`probe_ref`・`probe_head` が読む | 打ち切りは `Err("… no answer (timed out)")`、exit code の無い終わりは `Err("… no answer (no exit code)")`、git の失敗は exit code と stderr を答えとして読む | 変えた: 文言を 2 つに分けた（前はどちらも `no answer`）。SIGKILL の後に返らない git で枠を握り続けず、答え無しで返る。切り離した git が残る repo には `RepoFacts` が probe を起こさない。変えない: 0・1・2 の exit code の判定（§13） |
| `ensure_tree_blocking`（`ensure`・`ensure_blocking` ← run の起動・WU の起動・段の統合・`integration.rs`） | 300 s（`changes::GIT_WRITE_TIMEOUT`、前と同じ値） | `worktree prune` は結果を捨てる。`branch_exists` は真偽。`worktree add` は成否と stderr | `worktree add` の打ち切りは `cannot create the git worktree … : git timed out after 300 s`、失敗は `(exit N): <stderr>` | 変えた: 打ち切りの文言（前は signal で殺された場合と同じ `exit None`）。flock を持つ時間が 300 s + 5 s で上から抑えられる。変えない: `ensure_blocking` の名前・引数・戻り値、`branch_exists` の打ち切りは `false` |
| `init_submodules_with`（`ensure_blocking` の後） | 300 s | `submodule status` の行、`config --get-regexp` の行 | `status` の打ち切りは失敗と同じ `Err`（`exit None`）。`update` は 1 つずつ best-effort | 変えない（上限の後の待ちだけ変わる） |
| `remove_with_branch`（`TaskWorkspaces::remove_for_cancel` ← §17 の片付けの worker、`work_units.rs` の WU の片付け） | 300 s | 成否だけ | 打ち切りも失敗も「消せなかった」（prune と `remove_dir_all` に進む、`branch -D` は `Unknown`） | 変えない（上限の後の待ちだけ変わる。片付けの worker は 1 本の git で 305 s を超えて止まらない） |
| `status_is_clean`（§17 の片付けの worker、`host_maintenance.rs`） | 300 s | stdout が空か | 打ち切りも失敗も `None`（不明） | 変えない |
| `is_git_repo`（本番の呼び出し元は無い。lib の公開と試験） | 300 s | 成否 | 打ち切りは `false` | 変えない |
| `changes::run` の全ての呼び出し元（`git`・`git_with_env`・`gh`・`run_with_timeout`。配送・同期・統合・API など） | 呼び出し元ごと（前と同じ） | `CmdOutput` | `timed_out` | 変えない（結果・切り離し・log は前と同じ）。足したもの: `git`・`git_with_env` の子を切り離したら dir ごとに数える（`detached_in`）。`gh`・`run_with_timeout` は数えない |

残した別の起動（理由）:
- `local_worktree::git_admin_dirs` の `Command::output()`（上限なし）: codex の run の準備で worktree の管理領域を読む。上限つきの 2 つの実装の外で、
  tick と handoff の外。`GIT_DIR` などを消す環境が要る。上限を足すのは別の変更。
- `releases.rs` の `git_status`、`eval_trials.rs` の検査と版の読み、`routing-eval` の `recheck` の `try_wait` の起動、task-dispatch の `integration.rs` などの
  上限なしの git: どれも 2 つの上限つき起動の統合の外（ADR §7・§16 の範囲外の記述のとおり）。

## 変えた行
- `crates/task-worker/Cargo.toml`・`Cargo.lock`: task-worker の依存に `task-ops`（新しい外部 crate の取得は無い）。
- `crates/task-worker/src/local_worktree.rs`
  - `git_within` は `changes::git_with_env(dir, args, &[("LC_ALL", "C")], timeout)` を呼ぶだけにした。`git` は `changes::GIT_WRITE_TIMEOUT`（300 s）。
  - `probe_read` は `changes::GIT_TIMEOUT`（30 s）で読み、新しい `probe_answer` で答えと答え無しに分ける（打ち切りと exit code 無しの文言を分けた）。
  - `ensure_tree_blocking` の `worktree add` の打ち切りの文言（`git timed out after 300 s`）。
  - 撤去: `GitOutput`、`Command` の組み立て・`process_group(0)`・`nix` の `killpg`・`kill`・上限なしの `rx.recv()`、`CommandExt`・`Stdio` の import。
  - 試験 module `unkillable_git_tests` の宣言。
- `crates/task-worker/src/local_worktree/unkillable_git_tests.rs`（新規）: 試験 2 件と偽の git・何もしない `kill`・FIFO の gate。
- `crates/task-ops/src/changes.rs`
  - `detached_children`・`lock_detached`・`pub fn detached_in`: 切り離した後にまだ回収していない git の数（dir ごと）。
  - `run` に引数 `scope: Option<&Path>`。切り離すときに印の変更と数の加算を同じ錠の中で行い、終了待ちの thread が回収したときに減らす。
    `git_with_env` は `Some(dir)`、`gh`・`run_with_timeout` は `None`。
  - module の doc に、`local_worktree` も通る唯一の実装であること。
- `crates/task-ops/src/changes/tests.rs`・`kill_grace_tests.rs`、`changes.rs` の `run_wait_tests`: `run` の呼び出しに `None` を足しただけ（判定は変えていない）。
- `crates/task-dispatch/src/repo_facts.rs`: `RepoFacts::get` は probe を起こす条件がそろっても、`changes::detached_in(repo) > 0` なら起こさない
  （debug `repo facts probe held: a detached git still runs in the repo`）。試験 module `detached_git_tests` の宣言。
- `crates/task-dispatch/src/repo_facts/detached_git_tests.rs`（新規）: 試験 1 件と偽の git（`hang` で止まり、他は本物の git に委ねる）・何もしない `kill` の
  fixture。`repo_facts.rs` の inline の試験 module に置くと source-size の `inline_test_size`（上限 300 行）を超えるので別の file にした。
- `crates/campaign/tests/dagbench_fault.rs`: `ProbeHold` の偽の git が止める引数の並びを、`-C <repo> rev-parse --verify --quiet refs/heads/main`（6 個）から
  `-C <repo> -c core.quotePath=false rev-parse --verify --quiet refs/heads/main`（8 個）に直した。probe の git が `changes::git_with_env` を通るように
  なったため（test-affected で `dagbench_probe_hold_drive_outlasts_a_held_repo_facts_read` が `the repo facts probe to be held` を待つ間に制御 process が
  終わって落ちた。偽の git が probe の読みを止めなくなっていた）。判定は変えていない。doc comment の上限の記述も §19 に合わせた。
- `agent-docs/adr/2026-12-13-tick-git-nfs-stall.md`: §19 を追加。front matter の tasks、状態の行、D5・§10・§16・§7 の記述を §19 を指すように直した。

## 試験（守る不変条件と、既存の試験で検出できない理由）
- 不変条件: `local_worktree` の git は SIGKILL でも終わらなくても名目の上限 + `KILL_GRACE` で返る。呼び出し元は打ち切りと git の失敗を区別できる。
  切り離した git が残る repo には probe を起こさず、回収の後は probe を起こす。
- 既存の `local_worktree` の試験は本物の git がすぐ返る場面だけで、SIGKILL の後に返らない場合を通らない。既存の `repo_facts` の試験は Flight を手で
  作るか、git がすぐ返るので、切り離した後に probe が増えることを見ない。
- `local_worktree::unkillable_git_tests::git_within_returns_after_the_grace_when_git_survives_sigkill`: 偽の git（引数 `hang`）は `setsid` の孫に
  stdout・stderr を握らせ、本人も FIFO の `read` で止まる。`PATH` の先頭の何もしない `kill` で SIGKILL を効かなくする。名目の上限 300 ms。
  - 直す前の code（repro の commit の HEAD）: `cargo nextest run -p task-worker --lib -E 'test(git_within_returns_after_the_grace_when_git_survives_sigkill)'`
    → exit 100、`1 failed`、`git_within must return within the timeout and the kill grace although SIGKILL did not end git`（`LIMIT` 30.009 s まで返らない。
    `nix` の `killpg` で本人は死ぬが、別の session の孫が pipe を握り、`wait_with_output` が返らない）。
  - 直した後: pass（5.3 s。300 ms + `KILL_GRACE`）。
- `local_worktree::unkillable_git_tests::git_within_tells_a_timeout_from_a_git_failure`: 引数 `fail` は exit 128 と stderr を返し、`timed_out = false`・
  `code = Some(128)` で、`probe_answer` は答えとして返す。引数 `hang` は `timed_out = true` で、`probe_answer` は `no answer (timed out)` の `Err`。
- `repo_facts::detached_git_tests::tick_git_stall_repo_detached_git_holds_new_probes_until_reaped`: `changes::git(repo, ["hang"], 200 ms)` が切り離されて返り
  `detached_in(repo) = 1`。3 tick の `get` は答え無しで、probe を起こさず（`running = false`、pending でない、`git_spawns_in(repo)` が増えない）。gate を
  開けて git が回収された後（`detached_in = 0`）の `get` が probe を起こし、完了の後の答えが `main` の sha（`BaseKind::Main`）。
- 対象の試験の実行（fix の commit の後）: `cargo nextest run -p task-ops -p task-worker -p task-dispatch --lib -E 'test(/unkillable_git_tests|local_worktree::|kill_grace|run_wait_tests|repo_facts::tests/)'`
  → exit 0、26 passed（試験を別の file に移す前）。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main。最後の code の commit は `git-launch-unify fix: dagbench の probe を止める偽の git を、…`）
- `bash scripts/dev/test-affected.sh` → exit 0（13 分 33 秒）。nextest 9252 passed・35 skipped・失敗 0、web の tsc と unit 試験 777 passed（108 file）、
  test-ts-verify 20 passed、repo health `verdict=pass`（fail_grade 0・new 0・worsened 0）。
  - 1 回前の実行（dagbench の偽の git を直す前）は exit 100 で、`celeris-campaign::dagbench_fault dagbench_probe_hold_drive_outlasts_a_held_repo_facts_read`
    の 1 件が落ちた（9251 passed）。原因と直し方は「変えた行」の `dagbench_fault.rs`。その前の実行は repo health の source-size（`repo_facts.rs` の
    inline の試験 367 行 > 300 行）で exit 1 だった。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → ok。

## 本番への移行
- DB・config・systemd の変更は無い。昇格の後に運用者が読むだけで確かめる。
- 切り離しの warn の件数（0 が普通。NFS が止まると出る）:
  `journalctl --user -u 'celeris@*' --since '<昇格の時刻>' | grep -c 'did not finish within the grace after SIGKILL'`
  と、回収の info の件数 `… | grep -c 'detached child exited and was reaped'`。warn の `command` に `git -C <repo> -c core.quotePath=false rev-parse …` のような
  probe の読み、`worktree add`・`worktree remove` が出るようになる（前は `local_worktree` の git は warn を出さず、返るまで待った）。
- probe の答え無し: `… | grep 'repo facts probe gave no answer'` の `error` が `no answer (timed out)` なら、probe の git が 30 s で打ち切られた。
  その repo の task は `repo_facts_pending` で見送られ、切り離した git が回収されるまで次の probe は起きない（この held の行は debug で、既定の log には出ない）。
- daemon を親に持つ git の数と D state:
  `pid=$(systemctl --user show -p MainPID --value <active の celeris@<sha12>.service>)` の後に
  `ps -o pid,stat,etime,args --ppid "$pid" | grep '[g]it '`。切り離した git は daemon の子のまま残る（終了待ちの thread が回収する）。
  repo facts の probe の読み（`rev-parse`・`show-ref`・`symbolic-ref`・`merge-base --is-ancestor`）が同じ `-C <repo>` で 2 本以上 `D` で並んでいれば、
  この変更の性質（切り離した git が残る repo に probe を起こさない）が守られていない。他の呼び出し元（`worktree add`・配送の git）は §16 のとおり件数の
  上限を持たない。
- `worktree add` の打ち切り: run の失敗の文言 `cannot create the git worktree … git timed out after 300 s` が出れば、worktree の作成が 300 s で打ち切られた。

## 未解決
- trace (c) の「NFS の D state の git が SIGKILL で終わるか」は今も未確認（§19 はどちらでも上限が付く）。
- 切り離しの数は dir の path を渡されたまま比べる。配送が登録 path で、task の workspace が別の書き方の path で同じ repo を指すと、配送の切り離しは
  probe を止めない（ADR §19 の決定に記した）。

## 提案
1. `local_worktree::git_admin_dirs` の上限なしの `Command::output()` も上限つきの起動に通す（`GIT_DIR` などを消す環境の扱いを決めて）。
2. `is_git_repo`・`branch_exists` の打ち切りを `false` に畳まず不明にする（`is_git_repo` は本番の呼び出し元が無いので、撤去でもよい）。
