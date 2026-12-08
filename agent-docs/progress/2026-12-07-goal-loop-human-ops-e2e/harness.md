---
title: goal-loop human-ops-e2e harness（crates/celeris/tests の人の操作の E2E の土台と試験 1: Roadmap の修正）
tasks: [01M985PAAG1T5AJKKCJXK0KR4Y]
status: blocked
updated: 2026-12-08
---
# goal-loop human-ops-e2e harness（WorkUnit harness）

完了日: 2026-12-08

## 結論
- WorkUnit の受け入れ条件 0〜2 を満たす。`goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject` は
  `CELERIS_SCRIPT_REQUIRE_BUNDLE=1` で SKIP なしで通り、`project_controller_e2e.rs` は support の helper を使って 13 件が通る。
- 製品の不具合は見つからなかった。計画の check 2 が WU の範囲外の既存の 3 file の clippy で落ちるので、plan_issue を申告した（未解決事項）。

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

## 証拠（提出時の HEAD で実行）
- `CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p celeris --test project_controller_e2e --test goal_loop_human_ops_e2e --no-fail-fast`
  → exit 0、14 件 pass・0 skipped（`project_controller_e2e` 13 件と試験 1）。
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `bash scripts/dev/test-affected.sh`（`timeout 600` を付けて実行）→ 上限で打ち切り（exit 124）。`Cargo.lock` の変更で workspace
  のほぼ全体（nextest 9079 件）と web が対象になる。打ち切りまでに repo-health は verdict=pass（fail 級 0・new 0・worsened 0）、
  web の型検査と unit は fail 0、ts-verify は 20 件 pass、nextest は 1081 件のうち 1069 件 pass。残りの 12 件は打ち切りの時点で
  実行中だった celeris-campaign の dagbench の試験の SIGTERM で、試験の失敗ではない。残りの約 8000 件は未実行。
- run 2（提出時の HEAD で実行）: check 1 の command（`CELERIS_SCRIPT_REQUIRE_BUNDLE=1` と SKIP log）→ 14 件 pass・0 skipped・
  SKIP log 空。`cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。範囲の検査 → 範囲外 0。
  `cargo clippy -p celeris --test goal_loop_human_ops_e2e --test project_controller_e2e -- -D warnings` → exit 0。
  `cargo clippy -p celeris --tests -- -D warnings` → exit 101（下の未解決事項）。
- 前提: `control-ts/node_modules` が無いと bundle が作れず失敗する（`CELERIS_SCRIPT_REQUIRE_BUNDLE=1`）。この run では
  `pnpm install --offline --frozen-lockfile`（control-ts）を先に流した。

## 未解決事項
- 計画の check 2（`cargo clippy -p celeris --tests -- -D warnings && cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check`）
  が exit 101 で落ちる（run 2 で確認、提出時の HEAD で実行）。原因はこの WU が触っていない 3 file の
  `clippy::empty_line_after_doc_comments`（どの doc comment も直後が空行で、item に付いていない）:
  - `crates/celeris/src/model_discovery/tests.rs` 67 行目
  - `crates/celeris/tests/cap_probe_real_daemon.rs` 72 行目
  - `crates/celeris/tests/ops_r1_measure.rs` 38 行目
  3 file とも WU の基点（`$CELERIS_WU_BASE`）と main で同じ内容で、main でも同じ check は落ちる。この WU が足した試験の target
  （`goal_loop_human_ops_e2e`・`project_controller_e2e`・`support/`）は `cargo clippy -p celeris --tests --keep-going -- -D warnings`
  でエラー 0。
- 3 file を直すと check 3（範囲の検査。許すのは `crates/celeris/Cargo.toml`・試験 2 file・`crates/celeris/tests/support/`・
  `Cargo.lock`・`agent-docs/progress/`）が落ちるので、この WU では直さず、計画の問題（plan_issue）として申告した。
- 試験 2〜4（ops-strategy・ops-decision・ops-wait）は `HumanOpsWorld` の `human`・`cos`・`get`・`tick`・`restart` を使える。

## 提案
- 計画の直し（どちらか）:
  1. 推奨: harness の check 3 の許可に上の 3 file を足し、3 行の `///` を `//` に変える（振る舞いは変わらない）。
     この run で 3 行を変えて `cargo clippy -p celeris --tests -- -D warnings` を流すと exit 0 になることを確かめ、変更は戻した。
     後の unit（ops-strategy など）に同じ clippy の check があっても、ここで直せば同じ理由では落ちない。
  2. check 2 の `--tests` を `--test goal_loop_human_ops_e2e --test project_controller_e2e` に絞る（この形は exit 0 を確認済み）。
