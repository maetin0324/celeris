---
title: pivot-fix8 worker-env — worker の run が daemon と同じ build の celerisctl strategy check を流せるようにする
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: done
updated: 2026-12-16
completed: 2026-12-16
---
# pivot-fix8 worker-env（WU、(a) の task-dispatch の部分）

完了（2026-12-16、run 4）。実装は run 3 までに終わり、計画 v2 で直った check を run 4 で流して全部 exit 0 だった（下の「計画 v2 の check」）。ADR `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` の付記 pivot-fix8 D1 のうち、worker の run の PATH の部分。
local の host の worker の run（task の run と WU の run）では、PATH の先頭に daemon の exe の dir を 1 回だけ置く。PATH の組み立ては
CoS の run（`cos_run_env`）と同じ関数を使う。Remote・コンテナの run には渡さない。launcher の build（celerisctl を同じ build で作る）と
事前の確認は unit launcher-check、stub の `build_celerisctl` の撤去は unit stub-e2e が受け持つ。行番号は提出時の HEAD の木のもの。

## 実装前 brief

1. 根本原因: worker の run の env（`RunAdapterPrep`）に PATH が無く、run の中の `celerisctl` は daemon が継いだ PATH
   （s2 では `~/.local/bin/celerisctl` → 本番 release）に解決した。daemon の exe の dir を PATH の先頭に置くのは CoS の run だけ
   （`cos_chat/launch.rs` の `cos_run_env`）だった。症状は書き手の `celerisctl strategy check` の `unrecognized subcommand`（exit 2）。
2. 責務 owner: run ごとの設定を組む `crates/task-dispatch/src/dispatcher/worker_task.rs` の `RunAdapterPrep`・`prepare_run_adapter`・
   `run_worker`。run の設定を adapter の env に重ねるのは `crates/task-worker/src/adapter.rs` の `AdapterSettings::apply_env`。
3. 既存の再利用先: `cos_chat/launch.rs` の `path_with_first` と `current_exe` の dir の求め方（共有の場所に移した）。
   local の host の判定 `local_host`（`CARGO_TARGET_DIR` と同じ）。`AdapterSetting::Env` の受け方（新しい項目を足さない）。試験の小道具
   `new_task`・`dispatcher`・`parallel_task`・`adopt_v2_plan`・`remote_task`・`write_stub_ssh`・`run_worker` の直の呼び出し、試験の binary を
   走らせ直す形（`build_cache.rs` の `inherited_sccache_env_passes_through` と同じ）。
4. 選択肢:
   - (A) `RunAdapterPrep` に別の部分を足し、local の host だけに渡す（採用。ADR D1 のとおり）。
   - (A1) その部分を `("PATH", 値)` の env にする（run 1 の形。却下）。値を daemon の process の PATH から組むと、harness の adapter の env
     （`[harness.<id>] env` の `PATH`）より後に重なってそれを上書きし、adapter が足した道具の dir を落とした（回帰。下の「直した後」）。
   - (A2) その部分を dir だけ（`path_first`）にし、`task_worker::AdapterSettings::path_first` として渡す。各 adapter の `apply_env` が env を
     重ねた後の実効の PATH の前に置く（採用）。dispatcher からは adapter の env が見えないので、実効の PATH を知る adapter の側で組む。
   - (B) `followups_env` に入れる（却下。followups の無効な run に渡らず、意味の違う env を 1 つにまとめる）。
   - (C) 試験のために `Dispatcher` に exe の dir を差し替える欄を足す（却下。本体に試験用の状態を増やす。試験の binary を hard link で
     走らせ直せば本物の `current_exe` で確かめられる）。
5. 新しい状態・分岐・fallback・port: `RunAdapterPrep.path_first` と `AdapterSettings.path_first`（run ごとの設定の 1 欄。状態は持たない）、
   module `dispatcher/daemon_path.rs`（既存の関数の移動先）。新しい分岐は `local_host` の判定を 1 回使うだけ。fallback・port は無し。
   `AdapterSettings` は全 adapter の共通 interface だが、`path_first` は呼び出し側によらない汎用の設定（「実効の PATH の先頭に dir を置く」）で、
   既存の `apply_env` を呼ぶ全 adapter に同じく効く。受けない adapter は `AdapterSetting::Env` として `unsupported` に出る（新しい項目は無い）。
6. 撤去対象: `cos_chat/launch.rs` の `path_with_first` と `cos_run_env` の中の exe の dir の組み立て。`cos_chat/launch/tests.rs` の
   `path_with_first` の assert は `crates/task-worker/src/adapter_path_tests.rs` に移した。run 1 の `RunAdapterPrep.path_env`（env の形）は
   `path_first` に置き換えて消した。
7. 不変条件: local の host の worker の run の PATH の先頭が daemon の exe の dir で 1 回だけ。adapter の実効の PATH（adapter の env の PATH、
   無ければ process の PATH）の要素は後ろに残る。Remote・コンテナの run の env に PATH は足さない。CoS の run の env の値は変わらない
   （`cos_chat_run_launch_sets_api_url_env_and_path`）。reviewer の run（`review.rs`）は変えていない。試験は下の「試験」。

## 変えたもの（file:line）

- `crates/task-worker/src/adapter.rs:371` `AdapterSettings.path_first`、`:412` `requested` は `path_first` だけでも `Env` を返す、
  `:448` `apply_env` は env を重ねた後、最後の `PATH`（無ければ process の `PATH`）の前に `path_first` を置いた `PATH` を末尾に足す、
  `:476` `path_with_first`（`cos_chat/launch.rs` から移した。run の PATH の組み立ての唯一の実装）。`crates/task-worker/src/lib.rs` で `pub use`。
- `crates/task-dispatch/src/dispatcher/daemon_path.rs:15` `daemon_exe_dir`、`:23` `daemon_first_path_env`（CoS の run 用。daemon の
  process の PATH に `task_worker::path_with_first` を当てる。値は前と同じ）。`crates/task-dispatch/src/dispatcher.rs:126` で `mod daemon_path`。
- `crates/task-dispatch/src/dispatcher/cos_chat/launch.rs:66` `cos_run_env` は `daemon_first_path_env` を呼ぶだけ（組み立てを残さない）。
- `crates/task-dispatch/src/dispatcher/worker_task.rs:31` `RunAdapterPrep.path_first`、`:72` `prepare_run_adapter` が `AdapterSettings` に渡す
  （`:87` 受けない adapter の debug log の一覧にも出す）、`:621` `run_worker` が `local_host`（`:508`、`container_plan.is_none() && remote.is_none()`）
  のときだけ埋める。`followups_env` には入れていない。`:609` run の tmp の作成は `run_worker` の中で短く書いた（動きは同じ。run 1 で
  足した helper `local_run_tmp` は消した。下の「run 3」）。
- `crates/task-dispatch/src/dispatcher/tests/build_cache.rs:546` scratch の run の env の許す key に `PATH` を足した（下の「試験の変更」）。
- ADR 付記 pivot-fix8 D1 の「PATH の組み立て」の項に、実装で決めた置き場（`path_first` と `apply_env`、`path_with_first` は task-worker）と
  理由を補記した。`docs/architecture-map.md` の行「Adapter 選択・設定」に `daemon_path.rs` と試験を足した。

## 試験

`crates/task-dispatch/src/dispatcher/tests/worker_strategy_check.rs`（LLM 0）。既存の試験で検出できない理由はファイルの先頭の注釈に書いた。
PATH を見る試験は CoS の run の env（`cos_run_env` を直に呼ぶ）だけだった。worker の run の env の試験（`run_tmpdir.rs`・`build_cache.rs`）は
`TMPDIR`・`CARGO_TARGET_DIR` の key しか見ないので、worker の run に PATH が無くても通る。

- `:154` `worker_strategy_check_task_run_path_starts_with_daemon_exe_dir`: local の host の task の run の PATH の先頭が daemon の exe の dir。
- `:167` `worker_strategy_check_task_run_keeps_the_adapter_env_path`（run 2 で足した）: adapter 自身の env が `PATH` を持つとき、run の PATH は
  `<daemon の exe の dir>:<adapter の PATH>` で、adapter の道具の dir を落とさない。
- `:191` `worker_strategy_check_work_unit_run_path_starts_with_daemon_exe_dir`: v2 の計画の WU の run（自分の worktree）も同じ。
- `:239` `worker_strategy_check_resolves_daemon_build_celerisctl_over_inherited_one`（と内の試験 `:284`
  `worker_strategy_check_inner_run_in_release_dir`）: 試験の binary を同じ file system の `release/celeris` に hard link する。その隣に
  `strategy check` を知る celerisctl を置き、継いだ PATH の先頭の `stale/` には `unrecognized subcommand`・exit 2 を返す偽の celerisctl を
  置いて走らせ直す。worker の run の env で流した `command -v celerisctl && celerisctl strategy check v1.json` は `release/celerisctl` に
  解決し、exit 0 になる。
- `:362` `worker_strategy_check_remote_run_gets_no_path`、`:389` `worker_strategy_check_container_run_gets_no_path`: `run_worker` を直に呼び、
  Remote・コンテナの run の env に PATH が無い（直す前も通る。PATH を判定なしに足す誤りを検出する）。
- `crates/task-worker/src/adapter_path_tests.rs:17` `adapter_settings_path_first_goes_before_the_effective_path`（`path_first` は adapter の env の
  最後の PATH の前、無ければ process の PATH の前。`path_first` だけでも `Env` の指定）、`:51` `path_with_first_puts_the_dir_first_once`
  （`cos_chat/launch/tests.rs` から移した assert と、継いだ PATH が無い場合）。`settings_tests` に置くと inline 試験の上限（300 行）を超えるので
  別ファイルにした。

### 直す前に落ちた（run 1。WU の基準の木に試験だけを足して実行）

```
cargo nextest run -p task-dispatch --lib -E 'test(worker_strategy_check_)' --no-fail-fast
exit 100 — 6 tests run: 3 passed, 3 failed
FAIL worker_strategy_check_task_run_path_starts_with_daemon_exe_dir       — the run env has no PATH: Seen { work_unit: None, … }
FAIL worker_strategy_check_work_unit_run_path_starts_with_daemon_exe_dir  — the run env has no PATH: Seen { work_unit: Some("a"), … }
FAIL worker_strategy_check_resolves_daemon_build_celerisctl_over_inherited_one
     （内の試験: exit Some(2)、stdout `…/stale/celerisctl`、stderr `error: unrecognized subcommand 'strategy'`）
PASS remote_run_gets_no_path・container_run_gets_no_path・inner_run_in_release_dir（外から呼ばれないときは何もしない）
```

### run 1 の実装の回帰と、それが落ちることの確認（run 2）

run 1 の実装（PATH を daemon の process の PATH から組んだ env として重ねる）で `bash scripts/dev/test-affected.sh` は exit 100 だった。
`celeris::cap_probe_real_daemon probe_runs_under_each_real_harness_adapter_env` が `claude-code/worker-env: worker PATH lacks <adapter_tools>`
で落ちた（run の PATH が `[harness.<id>] env` の PATH を上書きした）。run 2 で足した試験は、run 1 の実装（commit「run の tmp の作成を
local_run_tmp に出し、run_worker を伸ばさない」の木の `adapter.rs`・`lib.rs`・`worker_task.rs`・`daemon_path.rs`・`launch.rs`）に戻して流すと落ちる:

```
cargo nextest run -p task-dispatch --lib -E 'test(worker_strategy_check_)' --no-fail-fast
exit 100 — 7 tests run: 6 passed, 1 failed
FAIL worker_strategy_check_task_run_keeps_the_adapter_env_path
     left:  [<exe dir>, ~/.local/bin, ~/.cargo/bin, …, /usr/bin, /bin]      （process の PATH。adapter-tools が無い）
     right: [<exe dir>, …/adapter-tools, /usr/bin, /bin]
```

### run 3: 健全性の check の不合格と直し方

run 2 の提出の後、celeris の check `celeris:repo-health/1` が size.responsibility-growth で落ちた。base を `$CELERIS_WU_BASE` にすると
dispatcher module の本体の行が 32092 → 32101 に増えていた。`test-affected.sh` の中の check-health は base が `git merge-base HEAD main`
（32158 行）なので pass になり、run 2 では見えなかった。増えた分は run 1 の helper `local_run_tmp` の枠（signature・早期 return）だった。
helper を消し、run の tmp の作成を `run_worker` の中で `local_host.then(..)` と `inspect_err(..).ok()` で書いた。module は 32090 行、
`run_worker` は 803 → 800 行になった。

```
python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base $CELERIS_WU_BASE --head HEAD --policy-version 1 --out <file>
直す前: verdict=fail exit=1 fail_grade=1 worsened=1 / 直した後: verdict=pass exit=0 fail_grade=0 worsened=0
```

### 計画 v1 の check で通せなかったもの（計画 v2 で直った）

- `cargo clippy --workspace --all-targets -- -D warnings && …` は exit 101。`--keep-going` で出る指摘は全部、この unit が変えていない試験の
  code にある（`crates/campaign` の `src/ops_r1_intake_tests.rs`・`tests/long_horizon_bench.rs`・`tests/support_cases/mod.rs`、`crates/celeris` の
  `src/model_discovery/tests.rs`・`tests/cap_probe_real_daemon.rs`・`tests/ops_r1_measure.rs`、`crates/task-api/tests/` の
  `parent_checkpoint_{live,pivot_chain,shadow}.rs`、`crates/task-worker` の `src/adapter.rs` の `settings_tests`・`src/cluster_login/tests.rs`）。
  main は commit「clippy-tests fix: cargo clippy --workspace --tests -- -D warnings の 21 件の指摘を直す（#[allow] は使わない）」で直したが、
  この task の branch はまだ取り込んでいない。この unit が変えた task-dispatch は `cargo clippy -p task-dispatch --all-targets -- -D warnings`
  が exit 0。
- 範囲の check は `crates/task-worker/src/{adapter.rs,adapter_path_tests.rs,lib.rs}` と `docs/architecture-map.md` を範囲の外とする。
  run の PATH は adapter の env（`[harness.<id>] env`）を重ねた後の PATH の前に置く必要がある。`WorkerAdapter` は env を外に見せないので、
  dispatcher だけの変更では run 1 の形（adapter の PATH を上書きし、`cap_probe_real_daemon` が落ちる）になる。owner の task-worker で直した。

### 計画 v2 の check（run 4。提出時の HEAD で実行。code は run 3 から変えていない）

計画 v2 は上の 2 つの誤りを直した。clippy は `cargo clippy --workspace -- -D warnings` と task-core・task-ops・task-dispatch・celerisctl の
`--all-targets` に限った（base の試験の code の既存の指摘は main の取り込みで消えるので、親の task に任せる）。範囲の正規表現に
`crates/task-worker/src/(adapter|adapter_path_tests|lib)\.rs` と `docs/architecture-map\.md` が入った。

- `cargo nextest run -p task-dispatch -p task-worker -E 'test(/worker_strategy_check_/)'` → exit 0、7 passed。
- `bash scripts/dev/test-affected.sh` → exit 0、18 分 27 秒。nextest は 6560 tests run: 6560 passed、33 skipped。check-health は
  verdict=pass（fail_grade 0）。
- `cargo clippy --workspace -- -D warnings && cargo clippy -p task-core -p task-ops -p task-dispatch -p celerisctl --all-targets -- -D warnings && cargo fmt --all -- --check`
  → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0。
- 範囲の check（計画 v2 の正規表現、`$CELERIS_WU_SCOPE_PATHS` の変更 path）→ exit 0、範囲外の path は無い。
- `python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base $CELERIS_WU_BASE --head HEAD --policy-version 1 --out <file>`
  → exit 0、verdict=pass、worsened 0。dispatcher module の本体は 32092 → 32090 行（`$CELERIS_WU_BASE` から増やしていない）。

### 直した後（run 3 で実行）

- `cargo nextest run -p task-dispatch --lib -E 'test(worker_strategy_check_) | test(cos_chat_run_launch_) | test(cos_run_env_) | test(run_tmpdir_) | test(/build_cache::/) | test(route_launch)' --no-fail-fast`
  → exit 0、44 passed（`worker_strategy_check_` の 7 本と、CoS の run の env・run の tmp・build cache・route の起動の試験）。
- `cargo nextest run -p task-worker --lib -E 'test(adapter_settings_) | test(path_with_first_) | test(run_tmpdir)'` → exit 0、15 passed。
- `cargo nextest run -p celeris --test cap_probe_real_daemon --no-fail-fast` → exit 0、6 passed（回帰の試験を含む）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo clippy -p task-dispatch --all-targets -- -D warnings` → exit 0。
  `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh` → exit 0、15 分 40 秒。nextest は 6560 tests run: 6560 passed、33 skipped。check-health は
  verdict=pass（fail_grade 0）。web の型検査と unit 試験は script の対象に入らなかった。

### 試験の変更

- `build_cache.rs` の `scratch_runs_get_target_and_cargo_tuning_but_no_sccache` は、scratch の run の env の key を列挙して sccache の族を
  足さないことを確かめる試験。この変更で run の env の末尾に `PATH` が加わる（ADR 付記 pivot-fix8 D1 の契約の変更）ので、許す key に `PATH`
  だけを足した。sccache の族（`RUSTC_WRAPPER`・`SCCACHE_*`）を足せば今までどおり落ちる。PATH の値は `worker_strategy_check.rs` が見る。
- `cos_chat/launch/tests.rs` の `path_with_first` の 2 つの assert は、関数の移動に合わせて `crates/task-worker/src/adapter_path_tests.rs:51`
  に移した。dir だけ（継いだ PATH が無い）の場合を 1 つ足した。dir が無い場合の assert は、引数が `&Path` になり型で表せなくなったので
  消した（dir が分からないときに PATH を作らないことは `daemon_first_path_env` の `?` と `run_worker` の `flatten` が受け持つ）。
  `cos_run_env` の PATH の assert（先頭が exe の dir、1 回、継いだ要素が残る）は残した。

## 未解決事項

- launcher が `celerisctl` を daemon と同じ cargo build で作ることと、実 LLM の前に試行の daemon の worker の run で確かめることは unit
  launcher-check が受け持つ。stub の `build_celerisctl`・`--celerisctl` の撤去は unit stub-e2e が受け持つ。この WU だけでは実 LLM の試行の
  (a) は直らない（launcher の `$CARGO_TARGET_DIR/debug` に celerisctl がまだ無い）。
- `run_worker` を通る CoS の会話の task の run（ADR-0054）も、local の host なら同じ PATH を受け取る。値は CoS の chat の run と同じ dir が先頭。

## 本番への移行

config の変更は無い。本番の release では、local の host の worker の run の PATH の先頭が release の `bin/`（`celeris` と `celerisctl` の dir）
になる（CoS の run と同じ）。`[harness.<id>] env` に `PATH` があれば、その PATH の前に置く。daemon の差し替えだけで効き、人の手順は無い。

## 提案

- CoS の chat・triage の run（`cos_run_env`）は、今も daemon の process の PATH から組んだ `PATH` を env に重ねるので、CoS の harness の
  `[harness.<id>] env` に `PATH` があると、それを上書きする（worker の run で直した回帰と同じ形）。ADR D1 は `cos_run_env` の挙動を
  変えないとしたので、この WU では変えていない。CoS の run も `AdapterSettings::path_first` に移せば、組み立ての入口が 1 つになる。
