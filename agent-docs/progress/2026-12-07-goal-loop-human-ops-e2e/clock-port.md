---
title: goal-loop human-ops-e2e clock-port（task-dispatch の feature test-clock で壁時計と controller の tick を crate の外へ出す）
tasks: [01M985PAAG1T5AJKKCJXK0KR4Y]
status: blocked
updated: 2026-12-07
---
# goal-loop human-ops-e2e clock-port（WorkUnit clock-port）

## 結論
- 実装と ADR [2026-12-07-goal-loop-human-ops-e2e-harness](../../adr/2026-12-07-goal-loop-human-ops-e2e-harness.md) はある。
  WorkUnit の受け入れ条件 0〜2（ADR、feature 付きの check と feature 無しの clippy、project_wake の試験の両方）は満たす。
- 計画の check `celeris:repo-health/1` は通らない。objective が決めた「同じ `TestHooks` の field を feature でも有効にする」変更そのものが、
  検査器の数え方の誤り（下の「未解決」）で隠れていた本体の 130 行と 46 個の method を数えさせるため。範囲の外（`scripts/dev/`、policy）を
  変えずには直せないので、run は計画の問題（plan_issue）として返した。
- 2 回目の run で直したこと: 範囲外の `agent-docs/adr/2026-11-11-dispatcher-state-ownership.md` の付記を取り消した（範囲の check は exit 0）。
  `TestHooks` と口を本体の path（`dispatcher/test_hooks.rs`・`dispatcher/test_clock.rs`）から `dispatcher/tests/hooks.rs` に戻した。
  壁時計の 1 本化（`wall_clock`）をやめ、`now_utc` と `ChatClock` の cfg だけを替えた（1 本化は module の行を増やす）。

## 実装前 brief
1. 根本原因: 本物の tick を仮想時刻で回す口（`TestHooks.now`・`tick_project_controller`・停滞の判定の時期）が task-dispatch の
   `cfg(test)`・`pub(crate)` の内側にだけあり、task-api の router と dispatcher の両方を使える crates/celeris の統合試験から見えない。
2. 責務 owner: 壁時計は `dispatcher/clock.rs`（と `cos_chat/launch.rs` の `ChatClock`）、試験の切替の置き場は `TestHooks`
   （ADR 2026-11-11 D6）、停滞の判定の時期は `project_orchestration.rs`。
3. 既存の再利用先: `TestHooks.now`（同じ field を feature でも有効にする）、`tick_project_controller`、
   `ProjectOrchestration::set_stagnation_checked_at_for_test`、ADR-0125 の「統合試験のフックは明示の cargo feature」。
4. 選択肢: A feature `test-clock`（採用）、B E2E を task-dispatch の中に置く、C 時計を本番の port にする、D 環境変数。理由は ADR §2。
5. 新しい状態・分岐・fallback・port: 無し。分岐は compile 時の `cfg(any(test, feature = "test-clock"))` だけ（本番の build に入らない）。
6. 撤去対象: `tests/mod.rs` の `pub(super) mod hooks`（`dispatcher.rs` の `#[path]` の宣言に替えた）。
7. 不変条件: feature 無しの build は実時計だけを読む。`Dispatcher` の試験用の field は 1 個（`structure_guard_dispatcher_has_one_test_field`）。
   controller の判定は feature の有無で変わらない（`project_wake` の試験が両方で通る）。

## 変えた file（`$CELERIS_WU_BASE` との差分）
- `agent-docs/adr/2026-12-07-goal-loop-human-ops-e2e-harness.md`（新規）
- `crates/task-dispatch/Cargo.toml`（`[features] test-clock = []`）
- `crates/task-dispatch/src/dispatcher.rs`: `#[cfg(any(test, feature = "test-clock"))] #[path = "dispatcher/tests/hooks.rs"] mod test_hooks;`、
  field `test_hooks` とその初期化の cfg
- `crates/task-dispatch/src/dispatcher/tests/hooks.rs`: `now` 以外の field を `#[cfg(test)]` に、末尾に feature の下の口 3 つ
  （`set_wall_clock_for_test`・`tick_project_controller_for_test`・`set_stagnation_checked_at_for_test`）
- `crates/task-dispatch/src/dispatcher/tests/mod.rs`（`pub(super) mod hooks` を消す）
- `crates/task-dispatch/src/dispatcher/clock.rs`（`now_utc` の cfg、lock の poison で panic しない）、`cos_chat/launch.rs`（`ChatClock` の cfg）
- `crates/task-dispatch/src/project_orchestration.rs`（停滞の時期の setter の cfg）

## 試験の結果（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo check -p task-dispatch --features test-clock` → exit 0。`cargo check -p task-dispatch --tests --features test-clock` → exit 0。
- `cargo clippy -p task-dispatch --features test-clock -- -D warnings` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `cargo nextest run -p task-dispatch -E 'test(project_wake) | test(cos_chat_launch)'` → 256 passed / 0 failed。
- `cargo nextest run -p task-dispatch --features test-clock -E 'test(project_wake) | test(structure_guard) | test(cos_chat_launch)'`
  → 270 passed / 0 failed。
- 計画の範囲の check（`CELERIS_WU_SCOPE_PATHS` の path を許可の正規表現に当てる）→ exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 1。fail 級 4 件:
  `size.responsibility-growth` の `Dispatcher` の method 373 → 419（worsened）、dispatcher の module の本体の行（worsened）、
  `dispatcher.rs` の file の本体の行（new、閾値 2000 超え）、`source-size` の `dispatcher.rs` production_size（new、閾値 2000 超え）。

## 未解決
- **repo health が feature の cfg で落ちる（検査器の数え方の誤り）**。`scripts/dev/source-size-report.py` の `analyze_rust_file` は
  `#[cfg(test)]` の付いた struct の field と struct literal の欄を、次に同じ字下げの `}` が来る行まで試験として隠す。WU base の
  `dispatcher.rs` では field（1005 行）から `impl Dispatcher` の最初の関数の終わりまでと、初期化の欄（1096 行）から次の `}` までが隠れ、
  本体の 130 行と method 46 個が数えられていなかった。`CFG_TEST_RE`（`^\s*#\[cfg\((all\()?test`）は `cfg(any(test, …))` を試験と見ない。
  WU base の `dispatcher.rs` の 2 行の `#[cfg(test)]` を `#[cfg(any(test, feature = "test-clock"))]` に替えるだけで（他は変えずに）
  file の本体の行は 1947 → 2077、`Dispatcher` の method は 0 → 46（この file の分）になる（`$TMPDIR` で base の file に sed を当てて
  `rules/size_growth.py` の `_rust` で測った）。検査器は base の側（policy=base）を使い、`scripts/` は WorkUnit の範囲の外。
- `cargo clippy -p task-dispatch --all-targets -- -D warnings` は既存の試験 file の lint（`dispatcher/tests/goal_loop_impl_e2e.rs` の
  deprecated の `time::format_description::parse` など）で落ちる。この WorkUnit はその file を変えていない。repo の gate は通る。

## 提案
- 検査器を先に直す task（policy の変更なので人の承認が要る）: `source-size-report.py` で (1) `cfg(any(test, …))` も試験の印と見る、
  (2) field・struct literal の欄に付いた cfg は、その欄の終わり（`,` で終わる行）までだけを隠す。(2) で `dispatcher.rs` の本当の大きさ
  （約 2077 行、method 46 個増し）が base でも出るので、同じ変更で base の値の扱い（existing として受ける・分割の task を起こす・理由
  つきの例外）を決める。その後、この WorkUnit を rebase して check を流し直す。直した検査器では、この WorkUnit の差分は dispatcher の
  module の行と `Dispatcher` の method を増やさない見込み（未確認。試験用の code は `tests/` の下、本体の側は cfg の属性の置き換えだけ）。
- 別案: 人が `size.responsibility-growth` と `source-size` のこの 4 件に期限つきの例外を認める（`scripts/dev/repo-health/profiles/celeris.toml`、
  policy の変更）。
