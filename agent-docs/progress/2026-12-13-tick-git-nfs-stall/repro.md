---
title: tick の git 停止の再現試験
tasks: [01M9R6N4KZH4GBNCC9F5RAY3WN]
status: done
updated: 2026-12-14
---
# tick の git 停止の再現試験

完了日: 2026-12-13

## 実装前 brief
1. 根本原因: tick の thread が登録 repo に同期で git を起こして待つ。heartbeat・handoff・dispatch が止まる。
2. owner: `celeris::daemon::tick_loop`・`celeris::delivery` と `task_dispatch::dispatcher::workspaces` の base 解決。本 unit は試験だけを変える。
   owner の索引は `docs/architecture-map.md:116` の「ワークスペース/worktree 準備」（task-worker::local_worktree）。tick loop・配送の具体的な owner と設計は本 task の ADR §2・D1〜D7。
3. 再利用先: `tests/instance_handoff.rs` の Env・task fixture、`tests/support/wait.rs` の条件待ち、実際の daemon binary・SQLite store。
4. 選択肢: process 全体の PATH を変える方法は他の試験に影響する。子 daemon の PATH だけに shim を入れ、本物の tick loop を通す。
5. 追加: 試験専用の FIFO と child process の guard。本体の状態・分岐・fallback・port は追加しない。
6. 撤去: 無し。本体のコード経路は変更しない。
7. 不変条件: git が返らなくても heartbeat・handoff・別 repo の dispatch は進む。配送・task の状態の正本は SQLite、lease の active は 1 つ。
   既存の handoff 試験は git を gate で止めず、base 解決や配送の同期 git が tick を塞ぐことを検出できない。

## 再現の構成
- 変更は `crates/celeris/tests/instance_handoff.rs` と `tests/support/tick_git_stall.rs` のみ。本体の挙動を変える seam は不要だった。
- Env の task 作成を「Task を組み立てる部分」と insert に分け、登録 repo・案件・status を insert 前に指定する。既存試験の設定・挙動は変えない。
- 一時 repo は main と、その子の feature の 2 commit。試験用 current/manifest.json に feature の sha を置き、`resolve_base` が本番同様に 2 sha の
  `merge-base --is-ancestor` を呼ぶ。別の試験ではその前の `rev-parse refs/heads/main` を止める。
- 配送の試験は登録 repo を使う Done task と MergeQueued の配送行を置き、配送 pass の `merge-base --is-ancestor` を止める。
- shim は `git -C <指定 repo>` の指定 subcommand（追加の `-c` 引数も可）だけを対象にする。atomic mkdir で 1 回を取り、引数を entered に書いて FIFO の `read` で止まる。
  ほかの git は PATH の変更前に解決した本物の git に渡す。gate 開放後はその同じ引数を本物の git に渡し、終了を finished に書く。
- entered の後に別 repo の Ready task を insert。`WorkerStarted { role: None }` が 1 件以上になることを dispatch の証拠にする。
  gate を開ける前の観測なので、停止した repo の git の完了による dispatch 再開を取り違えない。
- 同じ間に old の `heartbeat_at` の前進を待つ。new daemon を起こし、`handoff_requested_at`、old の Draining、new の Active を DB で待つ。
  draining と要求の観測は latch に残し、後から掃除される行を同時に要求しない。fake worker は別の FIFO で保持し、正常な引き継ぎで old の run が途中で終わらないようにする。
- 各観測の上限は 3 秒、3 観測の合計は最大 9 秒で git の上限 20 秒より短い。起動時の entered と片付けの finished はそれぞれ最大 15 秒。
  条件が成立すれば直ちに抜ける。固定 sleep の経過で成否を決めず、CPU 負荷もかけない。
- 観測が終わっても git が保持されていることを確認し、成功・失敗どちらでも assert の前に gate を開けて finished を待つ。
  Drop guard も git・worker の gate を開け、子 daemon に SIGTERM を送り reap する（15 秒で戻らなければ kill/reap）。片付けの poll は成否判定には使わない。
- 本番 host・本番 DB は操作しない。全 DB と repo は TempDir。自己配送先は存在しない一時 path に設定し、release の準備・push は行わない。

## 対照確認
shim の FIFO `read` だけを一時的に no-op にし、同じ 3 試験を実行した。
`cargo nextest run -p celeris --test instance_handoff -E 'test(tick_git_stall_)'` → exit 0、3 passed / 8 skipped。
待ちを外せば heartbeat・handoff・dispatch の全条件が通ることを確認した。変更は元に戻し、提出する試験は必ず FIFO で止まる。

## 直す前の失敗
- commit 件名: `tick-git-stall repro: FIFO の git 停止中の heartbeat・handoff・dispatch を再現する`
- 基準: `$CELERIS_WU_BASE`。本体の実装は変更していない。
- `cargo nextest run -p celeris -E 'test(tick_git_stall_)'` → exit 100、3 failed。
- 落ちる assert は 3 件とも `heartbeat && handed_off && dispatched`。
  `heartbeat advanced=false, handoff draining+active=false, other repo WorkerStarted=false`。
- 対象: `tick_git_stall_heartbeat_and_handoff_progress_while_worktree_base_git_blocks`（merge-base）、
  `tick_git_stall_dispatch_sees_other_repo_while_one_repo_git_blocks`（rev-parse）、
  `tick_git_stall_delivery_read_allows_heartbeat_handoff_and_dispatch`（配送の merge-base）。
- gate 到達・handoff 要求の永続化・開放後の git 終了の assert は通り、目的の停止を検出した。

## 検査
提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`。同期・本体の変更は行っていない。
- `bash scripts/dev/test-affected.sh --list` → exit 0、対象は celeris・celerisctl。
- `bash scripts/dev/test-affected.sh` → exit 100。998 tests run、995 passed（2 slow）、3 failed、2 skipped。
  失敗は追加した `tick_git_stall_*` の 3 件のみ。意図した red 試験で、本体を直す offtick unit が green にする。nextest の失敗により後段の doc test は未実行。
- 同コマンド内の repo health → exit 0、new=0・worsened=0、検査器の試験と gate の試験も pass。
- 初回は control-ts の offline tarball 欠落で exit 1。`pnpm install --offline --frozen-lockfile` で postcss の欠落を確認し、
  `pnpm install --frozen-lockfile`（exit 0）で依存を取得した。lockfile の変更は無し。再試行は共有検査枠の read-only で exit 2。
  権限付きの同コマンドで既存の共有検査枠を使い、上記の 998 件を実行できた。検査枠の迂回はしていない。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（celeris の試験 target を含む）。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変更は task の進捗 2 file と celeris の試験 2 file のみ。
- `git diff --exit-code "$CELERIS_WU_BASE" -- crates/celeris/src crates/task-api crates/task-ops crates/task-dispatch crates/task-worker` → exit 0、本体の差分ゼロ。

## 変更の commit
- `tick-git-stall repro: FIFO の git 停止中の heartbeat・handoff・dispatch を再現する`
- `tick-git-stall repro: 再現の失敗と必須検査の結果を記録する`

## 未解決
- この unit は修正前の失敗を残す。tick の外への移動・handoff 排他・probe は後続 offtick unit の担当。
- 2026-12-14 追記（task 01M9SF7CEZETH07YRME1Q881YS の record）: 上の後続の担当は済んだ。child task 01M9RN5S1F6MTQVJC0ST06BZV8 が ADR D2・D4・D5 を実装し、この unit の 3 件は通る（親の進捗の「直した後」、[offtick.md](offtick.md) §5）。この unit の red の記録は変えていない。

## 提案
無し。
