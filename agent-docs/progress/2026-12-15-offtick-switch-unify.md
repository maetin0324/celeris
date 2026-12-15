---
title: 試験用の git の待ちの切替（cfg(test) の wait_here と set_git_wait_here の写し）を 1 つにまとめる
tasks: [01M9X57WC6NWJZ969649Y7BNWP]
status: done
updated: 2026-12-15
---
# 試験用の git の待ちの切替（cfg(test) の wait_here と set_git_wait_here の写し）を 1 つにまとめる

完了日: 2026-12-15

起点: [2026-12-14-repair-finish-offtick](2026-12-14-repair-finish-offtick.md) の「提案」3（ADR tick-git-nfs-stall §21 の提案と同じ）。
人（rmaeda）が 2026-12-15 15:25Z に提案 1〜4 を起票すると決めた。設計は ADR
[2026-12-13-tick-git-nfs-stall](../adr/2026-12-13-tick-git-nfs-stall.md) §24（新しい節。既存の節は書き換えていない）。

## 直す前と後

直す前は切替が 2 通りに分かれていた。§18・§20 は呼び元の `#[cfg(test)]`/`#[cfg(not(test))]` の対で `TestHooks::git_off_tick` を読んで
引数に渡し、§21・§22・§23 は owner の struct の欄（`ExecutionCoordination::git_wait_here`、`RepairFinishRuns::wait_here`、
`OffTickAnswers::wait_here`）に `begin_tick` の `copy_git_off_tick` が写していた（`set_git_wait_here` → `set_wait_here`）。

直した後は、正本は `TestHooks::git_off_tick` の 1 つ、読み口は `dispatcher/clock.rs` の `git_wait_here(&Dispatcher) -> bool` の 1 つ
（本番は `false`）で、5 つの入口はすべて引数 `wait_here: bool` で受ける。owner の欄と `set_*`・`copy_git_off_tick` は消した。

## 変えた行

- `crates/task-dispatch/src/dispatcher/clock.rs`: `git_wait_here`（free function。`Dispatcher` の method を増やさない）。
- `crates/task-dispatch/src/dispatcher/script_canary.rs`: `begin_tick` の `#[cfg(test)] self.copy_git_off_tick()` と `copy_git_off_tick` を撤去。
- `crates/task-dispatch/src/dispatcher/review_spawn.rs`・`dispatch_run.rs`: cfg の対を `git_wait_here(self)` に（§18・§20）。
- `crates/task-dispatch/src/dispatcher/worker_finish.rs`: `repair_wait` が `needs_wait(.., wait_here)` に渡す（§22）。
- `crates/task-dispatch/src/dispatcher/eval_trials.rs`: `start_eval_trial` が `take_or_start(.., wait_here)` に渡す（§23）。
- `crates/task-dispatch/src/dispatcher/work_units.rs`・`tree_units.rs`・`dispatcher.rs`: `dep_reader(wait_here)`・
  `integration_wait(.., wait_here)`（§21。`dispatcher.rs` は `let now` と組にして行を増やしていない）。
- `crates/task-dispatch/src/dispatcher/cos_chat/root_done.rs`: `root_done_tick` → `root_done_advance_all` → `root_done_advance` に
  `wait_here` を通し、`facts_unless_delivery_waits`/`collect_facts` に渡す（§23）。
- `crates/task-dispatch/src/root_done_probe.rs`: `facts_unless_delivery_waits`・`collect_facts`・`facts_with_delivery` の引数 `wait_here`。
- `crates/task-dispatch/src/offtick_answers.rs`: 欄 `wait_here`・`set_wait_here` を撤去、`take_or_start(key, job, wait_here)`。
  inline の試験 3 件は引数で mode を指定する。
- `crates/task-dispatch/src/repair_finish.rs`: 欄 `wait_here`・`set_wait_here` を撤去、`needs_wait(.., wait_here)`。
- `crates/task-dispatch/src/execution_coordination.rs`: 欄 `git_wait_here`・`set_git_wait_here` を撤去、`dep_reader(wait_here)`・
  `integration_wait(.., wait_here)`。structure guard の欄の一覧から `git_wait_here` を外した。
- 試験: `dispatcher/tests/hooks.rs`（`git_off_tick` の注釈と新規の試験 `git_wait_here_reads_the_single_test_hook_without_a_tick`）、
  `dispatcher/tests/eval_trial_dispatch.rs`・`eval_trial_dispatch/prep_terminal.rs`（`eval_worktrees().set_wait_here(false)` →
  `test_hooks.git_off_tick = true`）。
- 文書: ADR §24、この進捗 file。

本番の挙動: 変わらない（`git_wait_here` が `false` を返し、各入口は直す前と同じ `false` の経路）。

## 試験の結果（提出時の HEAD で実行。基準は `git merge-base HEAD main`）

- 絞った集合 `cargo nextest run -p task-dispatch -E 'test(tick_git_stall) | test(offtick_answers) | test(eval_trial) | test(repair_finish) |
  test(root_done) | test(git_wait_here) | test(structure_guard) | test(execution_coordination) | test(lead_session_unused) | test(replan_rebase) |
  test(dep_integration) | test(hooks)'`: 97 passed（8 s）。tick の外の mode（`git_off_tick = true`）とその場で待つ mode（既定）の両方の試験を含む。
- 最初の実行（load average 35 の下、compile を含む 84 s）では `tick_git_stall_repair_finish_tick_returns_while_trust_read_blocks` が 60 s の
  出来事待ち（`ROUNDS` 6000 × 10 ms）の超過で 1 回落ちた。単独（3 passed、0.9 s）と絞った集合の 2 回目（97 passed）、下の test-affected では
  通った。直しとは独立の負荷の超過と見る（`agent-docs/guides/testing.md` の負荷の項）。

## 本番への移行

無し（試験の切替だけ。本番の config・DB・API は変えない）。

## 未解決

- 無し。

## 提案

- §22 の本文は `set_git_wait_here` の名前で写しを説明したまま（既存の節は書き換えない方針）。§24 が現状の説明。

## 提出時の HEAD の検査（commit『offtick-switch-unify fix: …』の時点。この節を書く commit は進捗だけ）

基準は `git merge-base HEAD main`（main は task の開始から動いていない。rebase なし）。

- `bash scripts/dev/test-affected.sh`: exit 0（1151 s）。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
  nextest 4245 passed・11 skipped（644 s）、script bundle の SKIP 0 件。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0。
- `cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check`（受け入れ条件 1 の command）: exit 0。
- `bash scripts/dev/check-health.sh`: exit 0、verdict pass、finding 739 件はすべて existing（new 0・worsened 0）。`Dispatcher` の method の数
  428、dispatcher module の本体の行 31613、`dispatcher.rs` の行 2032 は base と同じ。
- `sh scripts/dev/progress-index.sh --check`: exit 0。
