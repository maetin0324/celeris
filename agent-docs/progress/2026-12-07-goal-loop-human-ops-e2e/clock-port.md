---
title: goal-loop human-ops-e2e clock-port（task-dispatch の feature test-clock で壁時計と controller の tick を crate の外へ出す）
tasks: [01M985PAAG1T5AJKKCJXK0KR4Y]
status: done
updated: 2026-12-07
---
# goal-loop human-ops-e2e clock-port（WorkUnit clock-port）

完了日: 2026-12-07

## 結論
- ADR [2026-12-07-goal-loop-human-ops-e2e-harness](../../adr/2026-12-07-goal-loop-human-ops-e2e-harness.md) を書いた（文脈・選択肢 A〜D と
  A の採用・出す口・本番の build に出ない理由・撤去の条件）。
- `crates/task-dispatch` に feature `test-clock`（既定で無効）を足した。crates/celeris の dev-dependency での有効化は次の WorkUnit harness。
- feature の下だけの `pub` の口は 3 つ（`dispatcher/test_clock.rs`）:
  `Dispatcher::set_wall_clock_for_test(Arc<Mutex<OffsetDateTime>>)`・`Dispatcher::tick_project_controller_for_test()`・
  `Dispatcher::set_stagnation_checked_at_for_test(OffsetDateTime)`。どれも `Pilot::start_daemon` が crate の中で触る物（`test_hooks.now`・
  `tick_project_controller`・`orchestration.set_stagnation_checked_at_for_test`）をそのまま呼ぶ。単調時計は出さない（controller の tick と
  project wake は読まない）。

## 実装前 brief
1. 根本原因: 本物の tick を仮想時刻で回す口（`TestHooks.now`・`tick_project_controller`・停滞の判定の時期）が task-dispatch の
   `cfg(test)`・`pub(crate)` の内側にだけあり、task-api の router と dispatcher の両方を使える crates/celeris の統合試験から見えない。
2. 責務 owner: 壁時計は `dispatcher/clock.rs`、試験の切替の置き場は `TestHooks`（ADR 2026-11-11 D6）、停滞の判定の時期は
   `project_orchestration.rs` の `Orchestration`。
3. 既存の再利用先: `TestHooks.now`（同じ field を feature でも有効にする）、`tick_project_controller`、
   `Orchestration::set_stagnation_checked_at_for_test`、ADR-0125 の「統合試験のフックは明示の cargo feature」の方式。
4. 選択肢: A feature `test-clock`（採用）、B E2E を task-dispatch の中に置き task-api を dev-dependency に足す、C 時計を本番の port に
   する、D 環境変数。理由は ADR の §2。
5. 新しい状態・分岐・fallback・port: 新しい状態・port は無し。分岐は `cfg(any(test, feature = "test-clock"))` の compile 時の条件だけ
   （本番の build には入らない）。
6. 撤去対象: `cos_chat/launch.rs` が `test_hooks.now` を自分で読んでいた `#[cfg(test)]`/`#[cfg(not(test))]` の分岐（`clock.rs` の
   `wall_clock()` に 1 本化）。`dispatcher/tests/hooks.rs` の置き場（`dispatcher/test_hooks.rs` へ移した）。
7. 不変条件: feature 無しの build は実時計だけを読む（`clock.rs`。workspace の clippy が feature 無しで通る）。`Dispatcher` の試験用の
   field は 1 個（`structure_guard_dispatcher_has_one_test_field` が `any(test, …)` も数える）。controller の判定は feature の有無で
   変わらない（`project_wake` の試験 241 件が両方で通る）。

## 変えた file
- `agent-docs/adr/2026-12-07-goal-loop-human-ops-e2e-harness.md`（新規）、`agent-docs/adr/2026-11-11-dispatcher-state-ownership.md`（付記
  2026-12-07: `TestHooks` の置き場の移動）
- `crates/task-dispatch/Cargo.toml`（`[features] test-clock = []`）
- `crates/task-dispatch/src/dispatcher/tests/hooks.rs` → `crates/task-dispatch/src/dispatcher/test_hooks.rs`（`now` 以外の field は `#[cfg(test)]`）
- `crates/task-dispatch/src/dispatcher/test_clock.rs`（新規。feature の下の 3 つの口）
- `crates/task-dispatch/src/dispatcher.rs`（module 宣言と `test_hooks` の field の cfg）、`dispatcher/clock.rs`（`wall_clock()`）、
  `dispatcher/cos_chat/launch.rs`（`ChatClock` を `wall_clock()` から作る）、`project_orchestration.rs`（停滞の時期の setter の cfg）、
  `dispatcher/tests/mod.rs`・`dispatcher/tests/structure_guard.rs`（`hooks` の module の参照）

## 試験の結果（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo check -p task-dispatch --features test-clock` → exit 0、警告 0。
- `cargo clippy -p task-dispatch --features test-clock -- -D warnings` → exit 0。
- `cargo clippy --workspace -- -D warnings`（feature 無し）→ exit 0。
- `cargo nextest run -p task-dispatch -E 'test(project_wake)'` → 241 passed / 0 failed。
- `cargo nextest run -p task-dispatch --features test-clock -E 'test(project_wake) | test(structure_guard)'` → 255 passed / 0 failed
  （project_wake 241・structure_guard 14）。
- `cargo nextest run -p task-dispatch -E 'test(cos_chat)'`（CoS chat の run の時計を `wall_clock()` に替えたため）→ 224 passed / 0 failed。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh` → exit 1。先頭の health の検査（`check-health.sh`）で止まり、試験は走っていない。
  落ちた rule は `source-size`（`crates/task-dispatch/src/dispatcher.rs` の production_size 2083 > 閾値 2000。WU base では通る）と
  `size.responsibility-growth`（同じ file の本体の行 2083 > 2000、`Dispatcher` の method 数 423、module の合計 32246 が worsened）。
  原因は下の「未解決」。

## 未解決
- **repo health の source-size が dispatcher.rs で落ちる（数え方の差）**。`scripts/dev/source-size-report.py` の `CFG_TEST_RE`
  （`^\s*#\[cfg\((all\()?test`）は `#[cfg(any(test, …))]` を試験の印と見ない。さらに `#[cfg(test)]` の付いた struct の field の行は
  `block_end` で囲む block の終わりまで試験として隠される。WU base の `dispatcher.rs` では `test_hooks` の field の行から
  1005〜1111 行（107 行。struct の残りと次の impl の先頭）と初期化の行から 1096〜1134 行（39 行）が隠れ、production_size は 1948 だった。
  この WorkUnit で field と初期化を `any(test, feature = "test-clock")` に替えたので隠れなくなり、2084 行（本当の本番の行）が数えられた。
  この WorkUnit が `dispatcher.rs` に足した行は 6 行（module 宣言 2 行と注釈 2 行と cfg 2 行の置き換え）。直し方は人の決定
  `clock-port-source-size`（result.json の decisions。closeout の前に要る）に出した。検査器と例外の TOML の変更は policy の変更で
  人の承認が要り、この WorkUnit の範囲の外なので、ここでは回避策を置いていない。
- `cargo clippy -p task-dispatch --all-targets -- -D warnings` は既存の試験 file の lint 2 件（`dispatcher/tests/goal_loop_impl_e2e.rs:1121` の
  `time::format_description::parse` の deprecated、`dispatcher/tests/human_gates.rs:759` の collapsible_if）で落ちる。この WorkUnit は
  この 2 file を変えていない。repo の gate（`--all-targets` 無し）は通る。

## 提案
- `source-size-report.py` の Rust の試験の判定を直す: `cfg(any(test, …))` も試験と見る。struct の field・struct literal の欄に付いた
  `#[cfg(test)]` はその欄の行だけを隠す（今は囲む block の終わりまで隠し、本番の行を数えない）。直すと `dispatcher.rs` の本当の
  production_size（約 2080）が出るので、同じ変更で閾値の扱い（分割か理由つきの例外）を決める。
