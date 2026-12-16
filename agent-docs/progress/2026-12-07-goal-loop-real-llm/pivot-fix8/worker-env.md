---
title: pivot-fix8 worker-env — worker の run が daemon と同じ build の celerisctl strategy check を流せるようにする
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: running
updated: 2026-12-16
---
# pivot-fix8 worker-env（WU、(a) の task-dispatch の部分）

未完了（2026-12-16 の run 1 は下の「未解決事項」の 1 件目で止めた）。ADR `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` の付記 pivot-fix8 D1 のうち task-dispatch の部分。
local の host の worker の run（task の run と WU の run）の env に、daemon の exe の dir を先頭に 1 回置いた `PATH` を渡す。
組み立ては CoS の run（`cos_run_env`）と同じ関数を使う。Remote・コンテナの run には渡さない。launcher の build（celerisctl を
同じ build で作る）と事前の確認は unit launcher-check、stub の `build_celerisctl` の撤去は unit stub-e2e が受け持つ。
行番号は提出時の HEAD の木のもの。

## 実装前 brief

1. 根本原因: worker の run の env（`RunAdapterPrep`）に PATH が無く、run の中の `celerisctl` は daemon が継いだ PATH
   （s2 では `~/.local/bin/celerisctl` → 本番 release）に解決した。daemon の exe の dir を PATH の先頭に置くのは CoS の run だけ
   （`cos_chat/launch.rs` の `cos_run_env`）だった。症状は書き手の `celerisctl strategy check` の `unrecognized subcommand`（exit 2）。
2. 責務 owner: run ごとの env を組む `crates/task-dispatch/src/dispatcher/worker_task.rs` の `RunAdapterPrep`・`prepare_run_adapter`・`run_worker`。
3. 既存の再利用先: `cos_chat/launch.rs` の `path_with_first` と `current_exe` の dir の求め方（共有の module に移した）。
   local の host の判定 `local_host`（`CARGO_TARGET_DIR` と同じ）。試験の小道具 `new_task`・`dispatcher`・`parallel_task`・`adopt_v2_plan`・
   `remote_task`・`write_stub_ssh`・`run_worker` の直の呼び出し、試験の binary を走らせ直す形（`build_cache.rs` の
   `inherited_sccache_env_passes_through` と同じ）。
4. 選択肢: (A) `RunAdapterPrep` に別の部分 `path_env` を足し、local の host だけに渡す（採用。ADR D1 のとおり）。(B) `followups_env` に
   入れる（却下。followups の無効な run に渡らず、意味の違う env を 1 つにまとめる）。(C) 試験のために `Dispatcher` に exe の dir を
   差し替える欄を足す（却下。本体に試験用の状態を増やす。試験の binary を hard link で走らせ直せば本物の `current_exe` で確かめられる）。
5. 新しい状態・分岐・fallback・port: `RunAdapterPrep.path_env`（env の 1 部分。状態は持たない）と module `dispatcher/daemon_path.rs`
   （既存の関数の移動先）。新しい分岐は `local_host` の判定を 1 回使うだけ。fallback・port は無し。
6. 撤去対象: `cos_chat/launch.rs` の `path_with_first` と `cos_run_env` の中の exe の dir の組み立て（共有の関数に置き換えた）。
   `cos_chat/launch/tests.rs` の `path_with_first` の assert は共有の module の試験に移した。
7. 不変条件: local の host の worker の run の PATH の先頭が daemon の exe の dir で 1 回だけ、継いだ PATH の要素は後ろに残る。
   Remote・コンテナの run の env に PATH は無い。CoS の run の env は変わらない（`cos_chat_run_launch_sets_api_url_env_and_path`）。
   reviewer の run（`review.rs`）は変えていない。試験は下の「試験」。

## 変えたもの（file:line）

- `crates/task-dispatch/src/dispatcher/daemon_path.rs:16` `daemon_first_path_env`（`("PATH", <exe の dir>:<継いだ PATH>)`）と
  `:25` `path_with_first`（`cos_chat/launch.rs` から移した）。`crates/task-dispatch/src/dispatcher.rs:126` で `mod daemon_path`。
- `crates/task-dispatch/src/dispatcher/cos_chat/launch.rs:66` `cos_run_env` は `daemon_first_path_env` を呼ぶだけ（組み立てを残さない。値は前と同じ）。
- `crates/task-dispatch/src/dispatcher/worker_task.rs:30` `RunAdapterPrep.path_env`、`:64` `prepare_run_adapter` の env の部分の最後
  （run の tmp の後）、`:624` `run_worker` が `local_host`（`:505`、`container_plan.is_none() && remote.is_none()`）のときだけ埋める。
  `followups_env` には入れていない。
- `crates/task-dispatch/src/dispatcher/tests/build_cache.rs:546` `scratch_runs_get_target_and_cargo_tuning_but_no_sccache` の run の env の
  許す key に `PATH` を足した（下の「試験の変更」）。

## 試験

`crates/task-dispatch/src/dispatcher/tests/worker_strategy_check.rs`（LLM 0）。既存の試験で検出できない理由はファイルの先頭の注釈:
PATH を見る試験は CoS の run の env（`cos_run_env` を直に呼ぶ）だけで、worker の run の env の試験（`run_tmpdir.rs`・`build_cache.rs`）は
`TMPDIR`・`CARGO_TARGET_DIR` の key しか見ないので、worker の run に PATH が無くても通る。

- `:140` `worker_strategy_check_task_run_path_starts_with_daemon_exe_dir`: local の host の task の run の PATH の先頭が daemon の exe の dir。
- `:149` `worker_strategy_check_work_unit_run_path_starts_with_daemon_exe_dir`: v2 の計画の WU の run（自分の worktree）も同じ。
- `:197` `worker_strategy_check_resolves_daemon_build_celerisctl_over_inherited_one`（と内の試験 `:242`
  `worker_strategy_check_inner_run_in_release_dir`）: 試験の binary を同じ file system の `release/celeris` に hard link し、その隣に
  `strategy check` を知る celerisctl、継いだ PATH の先頭の `stale/` に `unrecognized subcommand`・exit 2 の偽の celerisctl を置いて
  走らせ直す。worker の run の env で流した `command -v celerisctl && celerisctl strategy check v1.json` が `release/celerisctl` に解決し exit 0。
- `:320` `worker_strategy_check_remote_run_gets_no_path`、`:347` `worker_strategy_check_container_run_gets_no_path`: `run_worker` を直に呼び、
  Remote・コンテナの run の env に PATH が無い（直す前も通る。PATH を判定なしに足す誤りを検出する）。
- `:399` `worker_strategy_check_path_with_first_puts_the_dir_first_once`: 共有の `path_with_first`（`cos_chat/launch/tests.rs` から移した assert）。

### 直す前に落ちた（WU の基準の木に試験だけを足して実行）

```
cargo nextest run -p task-dispatch --lib -E 'test(worker_strategy_check_)' --no-fail-fast
exit 100 — 6 tests run: 3 passed, 3 failed
FAIL worker_strategy_check_task_run_path_starts_with_daemon_exe_dir       — the run env has no PATH: Seen { work_unit: None, … }
FAIL worker_strategy_check_work_unit_run_path_starts_with_daemon_exe_dir  — the run env has no PATH: Seen { work_unit: Some("a"), … }
FAIL worker_strategy_check_resolves_daemon_build_celerisctl_over_inherited_one
     （内の試験: exit Some(2)、stdout `…/stale/celerisctl`、stderr `error: unrecognized subcommand 'strategy'`）
PASS remote_run_gets_no_path・container_run_gets_no_path・inner_run_in_release_dir（外から呼ばれないときは何もしない）
```

### 直した後（提出時の HEAD で実行）

- `cargo nextest run -p task-dispatch --lib -E 'test(worker_strategy_check_)' --status-level pass` → exit 0、7 passed。
- `cargo nextest run -p task-dispatch --lib -E 'test(worker_strategy_check_) | test(cos_chat_run_launch_) | test(cos_run_env_) | test(run_tmpdir_) | test(/build_cache::/)' --no-fail-fast`
  → exit 0、33 passed（CoS の run の env の試験と run の tmp・build cache の試験を含む）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh`（対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）→ exit 100。check-health は
  pass（1 回目は `run_worker` の行が増えて size.responsibility-growth が fail。run の tmp の作成を `local_run_tmp` に出して解消）。
  nextest は 4157 件のうち 4156 passed・1 failed: `celeris::cap_probe_real_daemon probe_runs_under_each_real_harness_adapter_env`
  （`claude-code/worker-env`: worker PATH lacks <adapter_tools>）。この変更が原因（未解決事項の 1 件目）。

### 試験の変更

- `build_cache.rs` の `scratch_runs_get_target_and_cargo_tuning_but_no_sccache` は scratch の run の env の key を列挙して
  sccache の族を足さないことを確かめる。この変更で run の env に `PATH` が加わる（ADR 付記 pivot-fix8 D1 の契約の変更）ので、許す key に
  `PATH` だけを足した。sccache の族（`RUSTC_WRAPPER`・`SCCACHE_*`）を足せば今までどおり落ちる。PATH の値は `worker_strategy_check.rs` が見る。
- `cos_chat/launch/tests.rs` の `path_with_first` の 2 つの assert は関数の移動に合わせて `worker_strategy_check.rs:399` に移し、dir だけ
  （継いだ PATH が無い）の場合を 1 つ足した。`cos_run_env` の PATH の assert（先頭が exe の dir、1 回、継いだ要素が残る）は残した。

## 未解決事項

- **直す必要がある（この変更の回帰）**: run の `path_env` は daemon の process の PATH から組むので、harness の adapter の env
  （`[harness.<id>] env` の `PATH`）より後に重なって上書きし、adapter が足した道具の dir を落とす。試験
  `crates/celeris/tests/cap_probe_real_daemon.rs:476` `probe_runs_under_each_real_harness_adapter_env` が落ちる。直し方の案:
  先頭に置く dir だけを run の設定で渡し、adapter が自分の実効の PATH（adapter の env の PATH、無ければ process の PATH）の先頭に
  `path_with_first` で置く（`task_worker::AdapterSettings::apply_env` の側。`path_with_first` は task-worker に置き、CoS の run も同じ経路にする）。
- launcher が `celerisctl` を daemon と同じ cargo build で作ることと、実 LLM の前に試行の daemon の worker の run で確かめることは unit
  launcher-check、stub の `build_celerisctl`・`--celerisctl` の撤去は unit stub-e2e。この WU だけでは実 LLM の試行の (a) は直らない
  （launcher の `$CARGO_TARGET_DIR/debug` に celerisctl がまだ無い）。
- `run_worker` を通る CoS の会話の task の run（ADR-0054）も local の host なら同じ PATH を受け取る。値は CoS の chat の run と同じ。

## 本番への移行

config の変更は無い。本番の release では local の host の worker の run の PATH の先頭が release の `bin/`（`celeris` と `celerisctl` の dir）
になる（CoS の run と同じ）。daemon の差し替えだけで効き、人の手順は無い。

## 提案

無し。
