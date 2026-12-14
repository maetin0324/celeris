---
title: changes::run の SIGKILL の後の待ちに上限を足し、返らない子を切り離して handoff の待ちに上限を付ける
tasks: [01M9T1CGC94MFMEJ5EN01Y1N3Q]
status: done
updated: 2026-12-14
---
# changes::run の SIGKILL の後の待ちに上限を足し、返らない子を切り離して handoff の待ちに上限を付ける

完了日: 2026-12-14

## 結論
- `task_ops::changes::run` は、名目の上限（`timeout`）で SIGKILL を送った後、子の終了と pipe の EOF を `KILL_GRACE`（5 s）だけ待つ。
  それでも終わらない子（SIGKILL の効かない NFS の D state の git、子の終了の後も pipe を握る孫）は、終了待ちと読み切りの thread を切り離して
  打ち切り（`timed_out = true`）で返し、warn に `pid` と `command` を出す。切り離した子は、終わったときに終了待ちの thread が回収し（zombie を残さない）、
  info を出す。
- これで配送の書き込みの段（`merge --ff-only`・照合・`git remote`・push）はおよそ 780 s と `start_prepare` の起動で終わり、handoff の待ちに上限が付く。
- 設計は [ADR 2026-12-13-tick-git-nfs-stall §16](../adr/2026-12-13-tick-git-nfs-stall.md)（実装前 brief、比べた案、切り離した子の回収・資源・副作用、
  handoff の上限、範囲外）。D4 の「740 s は保証ではない」、§5 の表、§7 の該当の項目を §16 を指す記述に書き換えた。
- task 01M9R6N4KZH4 の進捗 `2026-12-13-tick-git-nfs-stall.md` の「提案」3 を扱った。提案 2（`delivery::begin` の打ち切り）・提案 4（D3 の notice・`is_dirty`・
  D5 の残り）・提案 5（登録 repo の置き場・NFS の mount・host の設定）には手を入れていない。

## 変更（commit は件名で挙げる。基準は `git merge-base HEAD main`）
- `kill-grace adr: SIGKILL の後の待ちの上限と返らない子の切り離しを ADR tick-git-nfs-stall §15 に書く`
- `kill-grace repro: SIGKILL の効かない子と pipe を握る孫で changes::run と handoff の待ちが返らないことを再現する`（試験だけ。本体は変えていない）
- `kill-grace fix: changes::run は SIGKILL の後に KILL_GRACE だけ待ち、返らない子を切り離して pid と command を log に残す`
- `kill-grace record: 進捗に変えた行・試験の結果・本番への移行を書く`（この file）

## 変えた行
- `crates/task-ops/src/changes.rs`
  - 定数 `KILL_GRACE`（5 s）と子の印 `CHILD_RUNNING`・`CHILD_DETACHED`・`CHILD_REAPED`（1 回の `run` の中だけの atomic）。
  - `enum Part`・`struct Parts` と `Parts::collect_until`: 終了待ちと 2 本の読み切りの結果を 1 つの channel で受け、期限までにそろったかを返す。
  - `describe`: log に出す command（program と引数。環境変数と cwd は出さない）。
  - `run`: 上限を子の終了と 2 本の pipe の EOF の全てにかけた。期限を過ぎたら `kill_group`、子が未回収なら `kill_pid`、その後 `KILL_GRACE` まで待つ。
    そろわなければ切り離し、warn `process did not finish within the grace after SIGKILL; detached`（`pid`・`command`・`exited`・`timeout_secs`・`grace_secs`）。
    終了待ちの thread は切り離された後に子を回収したら info `detached child exited and was reaped`（`pid`・`command`・`status`）を出す。呼び出し元の
    subscriber をその thread に渡す。
  - 撤去: SIGKILL の後の上限なしの `rx.recv()`、`wait_thread.join()`、pipe の `out_thread.join()`・`err_thread.join()`。`kill_group` の doc の古い記述
    （`child.kill()`）を直した。
  - 試験 module `kill_grace_tests` の宣言。
- `crates/task-ops/src/changes/kill_grace_tests.rs`（新規）: 試験 3 件と、log を捕まえる subscriber・FIFO の gate・何もしない `kill` の fixture。
- `crates/task-ops/Cargo.toml`・`Cargo.lock`: task-ops の依存に `tracing = "0.1"`（workspace の他の crate と同じ版。新しい crate の取得は無い）。
- `crates/celeris/src/delivery/git_unknown_tests.rs`: `FakeGit` の `Act::SurvivesKill`（gate で止まり、`PATH` の先頭に何もしない `kill` も置く。
  gate が開くと本物の git に委ねず exit 137）。
- `crates/celeris/src/delivery/handoff_pass_tests.rs`: 試験 `tick_git_stall_handoff_bounded_when_killed_merge_never_returns`。
- `agent-docs/adr/2026-12-13-tick-git-nfs-stall.md`: §16 を追加。D4・§5・§7 の記述を §16 を指すように書き換えた。

## 試験（守る不変条件と、既存の試験で検出できない理由）
- 不変条件: `run` は `timeout + KILL_GRACE` を超えて呼び出し元を止めない。切り離した子は終わったときに回収される。handoff の待ちに上限が付く。
- 既存の `run_wait_tests` と delivery の試験は、SIGKILL で終わる子（FIFO の `read` で止まる sh・fake git）しか使わないので、SIGKILL の後の待ちが
  返らない場合を検出できない。
- 「SIGKILL が効かない」は `PATH` の先頭に置いた何もしない `kill`（`kill_group`・`kill_pid` が起こす `kill(1)`）で作る。子は FIFO の `read` で止まり
  CPU を使わない。gate を開けるまで子は終わらないので、名目の上限は必ず打ち切りになり、成否は時刻に依らない。30 s・60 s の上限は「返らない」を
  失敗として報告するためだけのもの。

| 試験 | 何を確かめるか |
|---|---|
| `kill_grace_unkillable_child_is_detached_with_pid_and_command`（task-ops） | SIGKILL が効かない子 → 上限と grace の後に `timed_out` で返る。子は生きている。warn に `pid=<子の pid>`・command（`read _ <`）・`exited=false`。gate を開けると info の `reaped` が同じ pid で出て、`/proc/<pid>` が消える（zombie なし） |
| `kill_grace_pipe_held_after_the_child_exits_is_detached`（task-ops） | 子は自分で終わり、SIGKILL の効かない孫が pipe を握る → 同じ上限で返る。warn に `exited=true` |
| `kill_grace_group_kill_ends_a_grandchild_holding_the_pipes`（task-ops） | 子の終了の後に pipe を握る同じ group の孫は、本物の `kill` で上限のときに殺され、切り離さずに返る（warn なし） |
| `tick_git_stall_handoff_bounded_when_killed_merge_never_returns`（celeris） | 書き込みの段の `merge --ff-only` が SIGKILL で終わらない → merge の上限 1 s + `KILL_GRACE` の後に pass が返り、行は `[merge-timeout]` の Blocked、次の step で `Draining`、新 instance は `Promoted`。既定ブランチは動かない |

### 直す前の失敗（repro の commit で実行）
- `cargo nextest run -p task-ops -E 'test(kill_grace_)'` → **exit 100、3 failed**。3 件とも 30 s の上限で `run must return within timeout + KILL_GRACE …`
  （`logs: []`）で落ちた。
- `cargo nextest run -p celeris --lib -E 'test(tick_git_stall_handoff_bounded_when_killed_merge_never_returns)'` → **exit 100、1 failed**
  （60.4 s。`handoff_pass_tests.rs:208` の `the write stage must end within the merge limit + KILL_GRACE although SIGKILL leaves git running`）。

### 直した後（fix の commit で実行）
- `cargo nextest run -p task-ops -E 'test(kill_grace_) | test(run_wait_tests)'` → exit 0、5 passed（`kill_grace_unkillable_…` 5.31 s、
  `kill_grace_pipe_held_…` 5.32 s、`kill_grace_group_kill_…` 0.31 s）。
- `cargo nextest run -p celeris --lib -E 'test(tick_git_stall_) | test(delivery_git_unknown_)'` → exit 0、14 passed。
  `tick_git_stall_handoff_bounded_when_killed_merge_never_returns` は 6.45 s（merge の上限 1 s + grace 5 s）。

## 証拠（提出時の HEAD で実行。基準は `git merge-base HEAD main`）
- `bash scripts/dev/test-affected.sh` → exit 0（1151 秒）。nextest 9241 passed・35 skipped・失敗 0（`Cargo.lock` の変更で workspace の全 crate が対象）、
  web の型検査と unit（vitest 108 file・777 passed）、`test-ts-verify` 20 passed、repo health gate の全 check が pass。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。受け入れ条件の `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- 範囲の確認: `git diff --stat $(git merge-base HEAD main)..HEAD` → 変えた file はこの進捗と、上の「変えた行」の 7 file だけ。`crates/task-ops/src/delivery.rs`、
  `crates/celeris/src/delivery.rs`（本体）、`crates/task-dispatch/`、`crates/task-worker/`、DB の migration、config、`scripts/` は変えていない。

## 本番への移行
DB・config・systemd の変更は無い。release を昇格した後、運用者は次を読むだけで確かめる（書き込みはしない）。

1. **切り離しが起きたか。**
   ```sh
   journalctl --user -u 'celeris@*' --since '<昇格時刻>' --no-pager \
     | grep -E 'did not finish within the grace after SIGKILL|detached child exited and was reaped'
   ```
   確認方法: 普段は 0 行。warn の行が出たら `pid`・`command`・`exited` を見る。`exited=false` は SIGKILL の後も子が生きていたこと、
   `exited=true` は子は終わったが pipe を握る孫が残ったことを示す。その pid を
   `ps -o pid,ppid,stat,etime,wchan:24,args -p <pid>` で見る（STAT が `D`、wchan が `rpc_wait_bit_killable` などなら NFS の待ち）。
   子が終わると、同じ `pid` の info `detached child exited and was reaped` が出る。出た後は `ps -p <pid>` が何も出さない（zombie が残らない）。
2. **切り離した子が増えていないか。**
   ```sh
   ps -eo pid,ppid,stat,etime,args | grep '[g]it '
   ```
   確認方法: `ppid` が daemon の pid で STAT が `D` の git の数を見る（走っている途中の git も数に入る）。切り離した子は warn の行の pid と照らす。NFS が止まり続けると、呼び出しの周期で
   増えうる（件数の上限は置いていない。ADR §16）。増え続けるときは NFS の状態を人が確かめる。
3. **handoff の待ちに上限が付いたか。**
   ```sh
   journalctl --user -u 'celeris@*' --since '<昇格時刻>' --no-pager \
     | grep -E 'handoff deferred: delivery write stage held|active -> draining'
   ```
   確認方法: `handoff deferred` の行の `held_secs` は、書き込みの段の git が返らなくてもおよそ 780 s（`merge --ff-only` 600 s・照合 20 s・
   `git remote` 20 s・push 120 s と、それぞれの grace 5 s）を超えずに止まり、続いて `active -> draining` が出る。超えて増え続けるなら、
   `start_prepare` の `prepare.sh` の起動（この上限の外。ADR §16）か別の経路で止まっているので、上の `ps` で daemon の子を見て人が判断する。
4. **昇格した release にこの変更が入っているか。** 昇格した release の sha について
   `git -C /home/rmaeda/workspace/agent-platform log --format=%s <release の sha> | grep -c '^kill-grace fix:'` が 1。

## 未解決
- NFS の D state の git が SIGKILL で終わるか（trace (c)）は今も未確認。§16 はどちらでも上限が付く。
- 切り離した子の件数に上限は無い（ADR §16 の理由）。warn の行と `ps` で運用者が見る。
- この上限の外に残るもの: `start_prepare` の `spawn`（`prepare.sh` の exec）、`crates/celeris/src/releases.rs` の `git_status` の `kill` の後の `wait()`、
  `task_worker::local_worktree::git_within` の SIGKILL の後の `rx.recv()`（probe の枠を握り続けて同じ repo の probe を増やさない、という ADR §10 の
  設計。tick と handoff は止めない）。

## 提案
1. 予定どおり、同じ提案の 1（tick の thread に残る同期の git を blocking worker へ移す）を後続 task で進める。切り離しの後に呼び出しが周期的に
   起こす git の数は、SingleFlight の pass ごとに 1 本へ絞られる。
2. `task_worker::local_worktree::git_within` と `changes::run` の上限つき起動を 1 つにする（ADR D5 の残り）。そのとき、probe の枠を握り続ける
   ADR §10 の設計と、切り離しの §16 のどちらを取るかを決める。
3. warn の行が本番で出続けるなら、切り離した子の件数の上限（新しい起動を拒む）を検討する。拒んだ起動を「git が無い」と区別できない呼び出し元
   （`gh_authenticated` など）を先に直す必要がある。
