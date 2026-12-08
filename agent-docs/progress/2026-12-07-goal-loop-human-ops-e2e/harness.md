---
title: goal-loop human-ops-e2e harness（crates/celeris/tests の人の操作の E2E の土台と試験 1: Roadmap の修正）
tasks: [01M985PAAG1T5AJKKCJXK0KR4Y]
status: done
updated: 2026-12-08
---
# goal-loop human-ops-e2e harness（WorkUnit harness）

完了日: 2026-12-08

## 結論
- WorkUnit の受け入れ条件 0〜2 を満たす。`goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject` は
  `CELERIS_SCRIPT_REQUIRE_BUNDLE=1` で SKIP なしで通り、`project_controller_e2e.rs` は support の helper を使って 13 件が通る。
- 製品の不具合は見つからなかった。run 2 で計画 v2 の check 2（`cargo clippy -p celeris --tests`）が WU の範囲外の既存の 3 file の
  clippy で落ち、plan_issue を申告した。計画 v3 は check をこの WU が書く試験 target だけの clippy と `cargo clippy --workspace` に
  絞った。run 3 で計画 v3 の check を提出時の HEAD で流し、すべて exit 0（証拠）。3 file の lint は範囲外で未解決（未解決事項）。

## 変えたもの
- `crates/celeris/Cargo.toml` の `[dev-dependencies]`: `task-dispatch`（feature `test-clock`。ADR
  [2026-12-07-goal-loop-human-ops-e2e-harness](../../adr/2026-12-07-goal-loop-human-ops-e2e-harness.md) D3 のとおり dev だけ）、
  `axum`・`tower`（router を `oneshot` で呼ぶ。task-api と同じ版）。
- `crates/celeris/tests/support/human_ops.rs`（`support/mod.rs` に `pub mod human_ops;`）:
  - `project_row`・`approve_roadmap`・`reached_grader`（`project_controller_e2e.rs` の `project_row`・`Harness::approve_roadmap` の本文・
    `Harness::grade` の行の作成を移した。`project_controller_e2e.rs` の method は support の関数を呼ぶだけで、写しは無い）と `outcome`。
  - `HumanOpsWorld`: 一時 dir の `SqliteStore`、本番の組み立て（`celeris::api_settings` → `ApiState::new` →
    daemon と同じ `with_project_controller`・`with_project_controller_budget` → `task_api::router`）を `human:web` の token と
    CoS の run の bearer（案件の CoS thread に message を queue して claim し `task_api::cos::issue_run_bearer`。LLM は起こさない）で
    `oneshot` で呼ぶ。dispatcher は本番の `build_dispatcher` に `TsProjectDecider::with_fixed_script`（bundle は
    `support::script_compare::dist_bundle`、領域 `project_controller`）を入れ、`test_hooks::e2e::set_wall_clock`・
    `set_stagnation_checked_at`（`Pilot::start_daemon` と同じ使い方）・`tick_project_controller` を使う。再起動は dispatcher と
    store を捨て、`SqliteStore::open` と `build_dispatcher` で作り直す（`restart`）。worker の adapter は既存の stub
    （`evidence_mode_e2e.rs` と同じ `[adapters.fake]` の command）で、この試験は controller の tick だけを回すので worker は起きない。
- `crates/celeris/tests/goal_loop_human_ops_e2e.rs`: 試験 `goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject`。

## 時刻（仮想時刻と API の実時計）
- API の handler は実時計（`OffsetDateTime::now_utc`）で行を書く（human_epoch の前進と wake の `created_at`・`coalesce_until`、
  Roadmap の版の時刻）。dispatcher は仮想時刻（`set_wall_clock`）で読む。
- 決め方: 仮想時刻は実時計より 1 日前から始め、人・CoS の API を呼ぶたびに直後に実時計の今まで進める（`sync_clock`。戻さない）。
  tick は毎回 5 分（`TICK_STEP_SECS = 300`、`Pilot` の刻みと同じ）進めてから回す。
- これで tick の時刻は常に API が書いた行の時刻より後になり、「wake や human_epoch の時刻が tick の今より未来」という逆転が起きない。
  API の人の操作の wake は 30 秒の coalesce（task-api `human_epoch::COALESCE_SECS`）の後に due になる。最初の実装は前進なしで
  tick して判断 0 件になったので、tick の前に 5 分進める形にした。

## 試験 1 が守る不変条件と、既存の試験で検出できない理由
- 不変条件: CoS が `/cos/operations` で出した Roadmap の版 2（`o1` を取り下げ `o2` を足す）を、人が `human:web` の token の
  `POST …/roadmap/proposals/2/decide` で承認すると、次の controller の tick は版 2 の Outcome で判定し（`pc/outcome-open` の
  `launch_root` が `o2`）、起きた root は版 2 を写す（`task_roadmap_specs`）。却下すると版 1 のまま（`GET …/roadmap` は版 1、
  判定は `o1`、root は版 1）。どちらも再起動の後の tick で root は 1 件のまま。
- 却下は human_epoch を進めない（`post_decide` は承認のときだけ進める）ので、却下の直後の tick は判断 0 件。試験はこれも確かめ、
  次の判定を人の `POST …/controller/wake` で求める。
- 既存の試験で検出できない理由: `authority_ledger_roadmap_*`（task-api）は API と許可の判定だけで controller の tick を通さない。
  `long_horizon_pilot_`・`project_controller_core_` は Roadmap を store に直接書き、人の token の検査・承認と同じ tx の human_epoch の
  前進・CoS の提案の経路を通さない。

## 証拠（提出時の HEAD で実行したのは run 3 の項）
- run 1: `CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p celeris --test project_controller_e2e --test goal_loop_human_ops_e2e --no-fail-fast`
  → exit 0、14 件 pass・0 skipped（`project_controller_e2e` 13 件と試験 1）。
- run 1: `cargo fmt --all -- --check` → exit 0、`cargo clippy --workspace -- -D warnings` → exit 0。
- run 1: `bash scripts/dev/test-affected.sh`（`timeout 600` を付けて実行）→ 上限で打ち切り（exit 124）。`Cargo.lock` の変更で workspace
  のほぼ全体（nextest 9079 件）と web が対象になる。打ち切りまでに repo-health は verdict=pass（fail 級 0・new 0・worsened 0）、
  web の型検査と unit は fail 0、ts-verify は 20 件 pass、nextest は 1081 件のうち 1069 件 pass。残りの 12 件は打ち切りの時点で
  実行中だった celeris-campaign の dagbench の試験の SIGTERM で、試験の失敗ではない。残りの約 8000 件は未実行。
- run 2: 計画 v2 の check 2 の `cargo clippy -p celeris --tests -- -D warnings` → exit 101（範囲外の 3 file。未解決事項）。
- run 3（計画 v3 の check。提出時の HEAD で実行。試験とコードは run 2 から変えていない）:
  - `CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p celeris --test project_controller_e2e --test goal_loop_human_ops_e2e --no-fail-fast`
    → exit 0、`14 tests run: 14 passed, 0 skipped`（`goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject` と
    `project_controller_core_` の 13 件。`CELERIS_SCRIPT_REQUIRE_BUNDLE=1` は使えない bundle を SKIP でなく失敗にする）。
  - `cargo clippy -p celeris --test goal_loop_human_ops_e2e --test project_controller_e2e -- -D warnings` → exit 0。
  - `cargo clippy --workspace -- -D warnings` → exit 0。
  - `cargo fmt --all -- --check` → exit 0。
  - 範囲の検査（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ 変更 path は `Cargo.lock`・`crates/celeris/Cargo.toml`・`crates/celeris/tests/` の
    試験 2 file と `support/`・この進捗 file だけ。
  - `bash scripts/dev/test-affected.sh` は run 3 では流していない（上の run 1 の結果のとおり、`Cargo.lock` の変更で workspace の
    ほぼ全体が対象になり、この run の壁時計 2400 秒に収まらない）。
- 前提: `control-ts/node_modules` が無いと bundle が作れず失敗する（`CELERIS_SCRIPT_REQUIRE_BUNDLE=1`）。run 1 では
  `pnpm install --offline --frozen-lockfile`（control-ts）を先に流した。run 3 の時点では作業ツリーに既にあった。

## 未解決事項
- 計画の check 2: 計画 v3 で check を絞った（`cargo clippy -p celeris --tests` をやめ、この WU が書く試験 target だけの clippy と
  `cargo clippy --workspace` にした）。3 file の lint は範囲外で未解決（closeout の進捗に残す）。3 file はこの WU が触っていない
  既存の `clippy::empty_line_after_doc_comments`（doc comment の直後が空行で、item に付いていない）で、WU の基点と main で同じ内容:
  - `crates/celeris/src/model_discovery/tests.rs` 67 行目
  - `crates/celeris/tests/cap_probe_real_daemon.rs` 72 行目
  - `crates/celeris/tests/ops_r1_measure.rs` 38 行目
  3 file は main でも同じ内容なので、`cargo clippy -p celeris --tests -- -D warnings` は main でも同じ理由で落ちる（main での実行は
  未確認）。release gate（`scripts/selfdeploy/release.sh` の step cargo-clippy）は `cargo clippy --workspace -- -D warnings` で、
  `--tests` を付けないので 3 file を検査しない。
- 試験 2〜4（ops-strategy・ops-decision・ops-wait）は `HumanOpsWorld` の `human`・`cos`・`get`・`tick`・`restart` を使える。

## 提案
- 3 file の lint は、3 行の `///` を `//` に変える（振る舞いは変わらない）だけで消える。run 2 で 3 行を変えて
  `cargo clippy -p celeris --tests -- -D warnings` を流すと exit 0 になることを確かめ、変更は戻した。closeout か別の小さな task で
  直すことを提案する。後の unit（ops-strategy など）の check は、この WU と同じく試験 target を絞った clippy にする。
