---
title: tick-git-stall campaign-boundary — 待ちの run の終わりの停止点を SQLite の更新から取る
tasks: [01M9S13Z7FJ5HBF2QC6137HEMY]
status: done
updated: 2026-12-14
---
# campaign-boundary: `recovery_notice_after_wait_stall_repro` の停止点の修復

基準は `git merge-base HEAD main`（この task は WU ではなく `$CELERIS_WU_BASE` は無い）。この task だけの差分の基準は `git merge-base HEAD celeris-wu/01M9RN5S1F6MTQVJC0ST06BZV8/base-contract`（親 task が最後に統合した WU の先端。親の branch の ref は repro の commit のままなので使わない）。完了日: 2026-12-14。

結論: 試験専用の git（shim）を消し、control 1 の process の中の SQLite の update hook で、待ちの run の終わりの tx 1（wait 行）の後・tx 2（`runs` の行を閉じる）の前に止めるようにした。対象の試験は exit 0。直しを戻した dispatcher では元の不具合（continuation が job の結果を失う）を同じ assert で検出する。設計は [ADR §14](../../adr/2026-12-13-tick-git-nfs-stall.md) に先に書き、[dagbench-notice ADR](../../adr/2026-12-12-dagbench-notice-after-wait-stall.md) に付記した。製品の code は変えていない。

## 起点（前回の失敗）

- 前の unit の記録: `test-affected.sh` で `recovery_notice_after_wait_stall_repro` だけが落ち、「git shim が発火せず control 1 が exit 0」（[dispatch-fixtures.md](dispatch-fixtures.md)、[base-contract.md](base-contract.md)）。
- この run の最初に同じ状態を確かめた: `cargo nextest run -p celeris-campaign --test dagbench_process -E 'test(recovery_notice_after_wait_stall_repro)'` → exit 100、66.2 秒、`the git shim did not fire (No such file or directory (os error 2)); control 1 exited ExitStatus(unix_wait_status(0))`（`dagbench_process.rs:1594`）。

## 失敗の分類

- 分類: 試験の停止点が消えた（製品の不具合ではない）。
- 理由: shim が捕まえていたのは、tx 1（`write_run_end`）と tx 2（`run_index_finish`）の間に `task_workspaces_for` が起こしていた `git rev-parse --git-dir`。ADR D5 で既存の worktree は marker が正本になり、この git は消えた（意図した撤去）。shim は発火せず、control 1 は DAG を最後まで走って exit 0 になる。
- tx 1 と tx 2 の間に残っているのは store の読み書きと marker・台帳の file の読みだけ。campaign の code（stub の adapter・poller・ext の backend）も外部の process も呼ばれない（`worker_finish.rs` の 634〜860 行と `work_unit_checkpoint_site`・`record_run_write_sets`・`kb_use` を読んで確かめた）。

## 実装前 brief

1. 根本原因: 停止点を、D5 で撤去された同期の git に置いていた。症状は shim の不発火と control 1 の exit 0。
2. 責務 owner: tx 1・tx 2 の順序は `task_dispatch::dispatcher::worker_finish`（高 risk class `worker-finish`）、その狭い試験境界は `TestHooks::halt_after_wu_transition`（`cluster_job_wait::wait_lost_run_end_continuation_carries_the_job_results_without_a_checkpoint` が同じ境界の回復を単体で固定）。process を越えた再現は `crates/campaign/tests/dagbench_process.rs` が持つ。
3. 既存の再利用先: 旧 `git_probe` の SQL の条件、Tripwire の `park`（出来事を stdout に出して observer の SIGKILL を待つ）、`OwnedProc::kill`、`Insurance`、SQLite の update hook と自動拡張（rusqlite の `auto_extension`・`ffi`。既存の依存）。
4. 選択肢: 別の git を捕まえる（区間に git は無い。`rev-parse --git-dir` の復活は禁止）、`halt_after_wu_transition` を feature か公開の setter で campaign に出す（共通 interface への局所の口）、別 process から lock・inotify・poll で捕まえる（区間は約 15 ms で決定的でない）、marker を FIFO にする（製品の正本を書き換える）を退け、control 1 の process の中の update hook を採った（ADR §14）。
5. 新しい状態・分岐・fallback・port: 製品には無し。試験の control の設定（`DAGBENCH_TEST_CTL` の JSON）に止める WU の key `halt_run_end` を足した。
6. 撤去対象: `write_git_shim`、`git_probe_role` と role `git_probe`、env `DAGBENCH_GIT_PROBE_DB`、control 1 の `PATH` の書き換え、shim を停止点とする説明（試験の節の comment・`stall_repro_ctl` の doc）と assert の文「killed by the git shim」、定数名 `GIT_SHIM_WU`（`RUN_END_HALT_WU` に改名）。
7. 不変条件: kill の時点で tx 1 は commit 済み、`runs` の行は `running`、tx 2 は commit されていない。control 2 の continuation は job の結果を受け取り、新しい wait を開かない。全ての通知が ack される。

## 変更（owner の修正）

`crates/campaign/tests/dagbench_process.rs` だけを変えた。

- `install_run_end_halt`: control の role の process で、`halt_run_end` があるときだけ、store を開く前に SQLite の自動拡張を登録する。以後この process が開く全ての接続に update hook を置く。
- `halt_at_run_end`: `runs` の行の UPDATE のたびに、別の読み取り専用の接続で commit 済みの状態を読む。更新中の行（rowid）が「exp-uring の `waiting` の wait 行の run で、まだ `running`」なら `CONTROL_RUN_END_HALTED wu=… wait=… run=…` を出して thread を止める。hook は `sqlite3_step` の中で同期に呼ばれるので、kill まで tx 2 は commit されない。tx 1 の中の UPDATE では wait 行がまだ commit されていないので止まらない。
- 試験: 境界到達の出来事は `CONTROL_RUN_END_HALTED` の行、止める run はその行の `run=`。試験は行を読んでから control 1 を SIGKILL し、`("killed", Some(9))` を確かめる。kill の後の DB で、exp-uring の wait 行が `waiting`、その run が `RunIndexStatus::Running` で、wait と run の id が行の id と一致することを確かめる（一致の assert は新しく足した）。control 1 が境界に届かずに終わったら、exit の状態を挙げて落ちる（旧「the git shim did not fire」に当たる）。
- そのまま保った assert: control 1 の signal 9、kill 時点の wait 行と `runs` の行、`c0/exp-uring` の物理起動、control 不在の間の完了と `unacked >= 1`、control 2 の Tripwire `lost_result_probe`（`CONTROL_LOST_RESULT` で落ちる）、control 2 の成功、全通知の ack。`INSURANCE` は変えていない。sleep・timeout の延長・同期の git は足していない。

## 確かめたこと

- 検出力: `work_unit_continuation_context`（`crates/task-dispatch/src/dispatcher/work_units.rs`）の先頭に、直す前の規則 `wu.last_checkpoint_run_id.as_deref()?;` を一時的に足して同じ試験を流した → exit 100、3.3 秒、`the continuation of exp-uring lost the job result: control 1 died after the work unit was blocked on wait … (run … left running) … (CONTROL_LOST_RESULT c0/exp-uring … notice_seq=Some(2) copy=Some(0))`。元の repro の失敗の文と同じ。変異は `git checkout` で戻し、作業ツリーに残っていない。
- 直した試験: `cargo nextest run -p celeris-campaign --test dagbench_process -E 'test(recovery_notice_after_wait_stall_repro)'` → exit 0、1 passed（5.9 秒）。
- 受け入れ 1 のコマンド: `cargo nextest run -p celeris-campaign -E 'test(recovery_notice_after_wait_stall_repro)'` → exit 0、1 passed・991 skipped（6.3 秒）。
- 同じ binary の全件: `cargo nextest run -p celeris-campaign --test dagbench_process --no-fail-fast` → exit 0、16 passed。
- 旧 shim を説明する文が現行の code と ADR に残っていないこと: `grep -rn "git_probe\|write_git_shim\|GIT_PROBE_DB\|git shim\|git-shim"` → 残りは完了済みの進捗（履歴）と ADR §14 の撤去の記述だけ。

## 必須検査（提出時の HEAD で実行）

最後のコードの commit `campaign-boundary: stop the wait-run end between its two writes with a SQLite update hook instead of the git shim` の HEAD で実行した。その後の commit はこの記録の更新だけで、main の取り込み・rebase・merge は無い。

- `bash scripts/dev/test-affected.sh` → exit 0（860 秒）。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker（基準 `git merge-base HEAD main` なので親 task の変更も含む）。repo-health は verdict pass（new 0・worsened 0）、gate の検査も pass。nextest は 6590 tests run: 6590 passed、32 skipped（535 秒）。doc test も成功。web の型検査・unit は `--list` に web の行が無く対象外。log の末尾の `rm: cannot remove …/.trash-…: Permission denied` は scratch の片付けの警告で、exit には影響していない。
- 前の unit まで落ちていた campaign の `recovery_notice_after_wait_stall_repro` はこの実行で成功（失敗 0）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（86 秒）。
- `cargo fmt --all -- --check` → exit 0、差分なし。
- 標準の範囲検査（`crates/task-dispatch/src/dispatcher/wu_base.rs` の `SCOPE_PATHS` と同じ手順の台本。使い捨ての index に未追跡の file も入れて `git diff --cached --name-only <base>`。base は `git merge-base HEAD celeris-wu/01M9RN5S1F6MTQVJC0ST06BZV8/base-contract`）→ exit 0、4 path。許した 4 path（下の「範囲」）の外は 0 件（`grep -vxF -f <許可の一覧>` が exit 1）。D6 の `task_ops::delivery::begin`・task-api・`task-ops/src/stranded.rs`・migration・config への差分は無い。
- `sh scripts/dev/progress-index.sh --check`・`sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`・`git diff --check` → いずれも exit 0。

## commit（件名）

- `campaign-boundary: stop the wait-run end between its two writes with a SQLite update hook instead of the git shim`
- `campaign-boundary: record checks`

## 範囲

- 変えた file: `crates/campaign/tests/dagbench_process.rs`、`agent-docs/adr/2026-12-13-tick-git-nfs-stall.md`（§14 と §2 の再利用先の注記）、`agent-docs/adr/2026-12-12-dagbench-notice-after-wait-stall.md`（付記）、この記録。
- 変えていないもの: 製品の code、D6 の `task_ops::delivery::begin`、task-api、`task-ops/src/stranded.rs`、DB・config、`INSURANCE`、他の試験。

## 未解決

- 無し（この unit の範囲）。親 task の影響試験全体の合格は、統合の後の再検査で決まる。

## 本番への移行

DB・config の変更は無い。本番の操作は無い。試験だけの変更。

## 提案

- 無し。
