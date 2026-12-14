---
title: tick-git-stall resync — main 取り込み後の試験 config の重複を直し、提出時の HEAD で検査を流し直す
tasks: [01M9R6N4KZH4GBNCC9F5RAY3WN]
status: done
updated: 2026-12-14
---
# resync: main 取り込み後の試験 config の重複を直し、提出時の HEAD で検査を流し直す

完了日: 2026-12-14。変えたのは試験の支援 file 1 つ（`crates/celeris/tests/support/tick_git_stall.rs`）だけで、製品のコード（`crates/*/src`）と ADR は変えていない。
検査の基準は `git merge-base HEAD main`（`env -u CELERIS_WU_BASE` で WorkUnit の基準を外した）。

## 原因
- task の branch に main を取り込んだ（merge の commit `Merge commit '…' into celeris/01M9R6N4KZH4GBNCC9F5RAY3WN`）。main 側の commit
  `inbox-host-disk fix: dispatcher を作る受信箱関連の試験の config で disk guard と disk_watch を止める` が、`crates/celeris/tests/instance_handoff.rs` の
  `Env::with_body_and_grace` の土台に `[dispatch] min_free_disk_pct = 0.0` と `[maintenance] disk_watch = []` を足していた。
- この task の `stalled_git`（`crates/celeris/tests/support/tick_git_stall.rs`、`instance_handoff.rs` に `mod tick_git_stall` で入る）は `Env::with_extra` の extra に
  同じ 2 つの表を書いていた。土台と extra が 1 つの config.toml に連結され、TOML の duplicate key（`[dispatch]`）で daemon が config を読めず起動しなかった。
- 症状（最終 review の criterion 7）: `tick_git_stall_heartbeat_and_handoff_progress_while_worktree_base_git_blocks` が
  `fake git did not reach the requested subcommand; inspect error: failed to parse config: TOML parse error at line 45, column 2 … [dispatch] … duplicate key` で panic した。

## 変えた行
- `stalled_git` の `Env::with_extra` に渡す extra から次の 4 行を消した。`[selfdeploy]` の表（`repo = "not-self"`・`releases_dir = "releases"`・`push = false`）は残した。
  ```toml
  [dispatch]
  min_free_disk_pct = 0
  [maintenance]
  disk_watch = []
  ```
- 同じ関数の先頭に comment を 3 行足した: host の disk を見ない設定（`min_free_disk_pct = 0.0`、`disk_watch = []`）は `Env::with_body_and_grace` の土台が入れること、
  ここで同じ表を書くと duplicate key で daemon が起動しないこと。
- host の disk を見ない条件は保たれる。土台の値は extra の旧い値と同じ意味（`min_free_disk_pct` は `<= 0` で guard を止める。`0` と `0.0` の違いは型だけ）で、
  `disk_watch = []` は同じ。
- 取り込みで壊れたほかの試験は無かった（下の test-affected で 6591 件が全て通った）。

## 検査（提出時の HEAD）
commit `tick-git-stall resync: stalled_git の試験 config から土台と重なる [dispatch]・[maintenance] を消す` の HEAD で実行した。ログは run の成果物
（`artifacts/test-affected.log`・`artifacts/clippy.log`）にある。

- `cargo nextest run -p celeris -E 'test(tick_git_stall_) or test(delivery_git_unknown_) or binary(instance_handoff)'` → **exit 0**、24 tests run、24 passed、779 skipped
  （内訳: `celeris` の lib の `delivery_git_unknown_*` 13 件、`instance_handoff` の binary 11 件。うち `tick_git_stall_*` 3 件）。
- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → **exit 0**（872 秒）。
  - 対象 crate: celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker（`--list` と同じ 7 crate）。web は対象外（`--list` に `web:` の行が無い）。
  - repo-health: verdict pass、exit 0、findings 741（new 0・worsened 0・existing 741・fail_grade 0）。`repo_health_gate: all checks passed`。
  - nextest: 6591 tests run、6591 passed、0 failed、32 skipped（10 slow、539.6 秒）。
  - doc test: 失敗 0（task_core 3 passed、ほかは 0 件か ignored）。script bundle の SKIP は 0 件。
  - 出力に `rm: cannot remove '/local/celeris/data/scratch/tr-1001/.trash-*/…/own-eval': Permission denied` が 6 行出た。exit code と試験の結果には影響していない
    （前回の verify と同じ scratch の片付けの警告。原因は調べていない）。
- `cargo clippy --workspace --all-targets -- -D warnings` → **exit 0**。
- `cargo fmt --all -- --check` → **exit 0**、出力なし。
- `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check` → いずれも **exit 0**
  （`check-doc-links: ok`、`check-adr-numbers: ok (496 files)`、`progress-index --check: ok`）。この記録と親の進捗を書いた後の作業ツリーで実行した。
- この記録の commit（`tick-git-stall resync: 原因・変えた行・検査の結果を記録する`）は agent-docs の 2 file だけを変える。その後の HEAD で clippy・fmt・対象試験・文書の 3 検査を
  再実行した結果は run の result.json に書く。

## 本番への移行
DB・config の変更は無いまま（`git diff --stat $(git merge-base HEAD main) HEAD -- crates/task-core/migrations crates/celeris/src/config` が空）。この unit は試験の config だけを変えた。
