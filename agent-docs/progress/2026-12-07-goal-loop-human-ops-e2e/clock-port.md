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
- 3 回目の run で CoS の指示（受信箱の件 01M98AFZHS78・01M98AFZHSDT への答え）の 1〜4 を行った:
  `Dispatcher::new` と setter 8 個を `dispatcher/setup.rs` へ移した（中身は不変）。E2E の口を `impl Dispatcher` の method から
  自由関数 `task_dispatch::dispatcher::test_clock::{set_wall_clock, tick_project_controller, set_stagnation_checked_at}` に替えた。
  `scripts/dev/repo-health/` と ADR 2026-11-11 は変えていない。
- repo health の fail 級は 4 件 → 2 件。`source-size` と file の行の指摘は消えた。残る 2 件
  （`size.responsibility-growth` の `Dispatcher` の method の数と、dispatcher の module の論理行）は、base の検査器が `#[cfg(test)]`
  の後ろに隠していた既存の行が数えられた分で、移すだけでは消えない。CoS の指示 4 のとおり、同じ修復を繰り返さず決定
  `clock-port-health-growth` を出して止めた。
- 4 回目の run: 人は決定 `clock-port-health-growth` で fix-checker（検査器の数え方を直す task を先に起こす）を選んだ。
  検査器を直す follow-up task を起票し（draft。policy の変更で人が差分を承認する）、直した数え方を repo の外の一時 copy で
  この WorkUnit に当てて測った。method の数の指摘は消えるが、module の論理行の指摘は残る（下の節）。そのため決定
  `clock-port-module-lines` を出して止めた。コードは 3 回目の run から変えていない。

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
  `#[cfg(feature = "test-clock")] pub use test_hooks::e2e as test_clock;`、`mod setup;`、field `test_hooks` の cfg。
  `Dispatcher::new` と setter 8 個（`set_knowledge_probe`・`set_routing_context_registry`・`detect_container_runtime`・
  `set_accepting_new_work`・`set_variant_observation`・`set_orphan_takeover`・`set_eligible_tasks`・`apply_dispatch_config`）を消した
- `crates/task-dispatch/src/dispatcher/setup.rs`（新規。上の 9 個を移しただけ）
- `crates/task-dispatch/src/dispatcher/tests/hooks.rs`: `now` 以外の field を `#[cfg(test)]` に、末尾に feature の下の
  `pub mod e2e`（自由関数 3 つ）
- `crates/task-dispatch/src/dispatcher/tests/mod.rs`（`pub(super) mod hooks` を消す）
- `crates/task-dispatch/src/dispatcher/clock.rs`（`now_utc` の cfg、lock の poison で panic しない）、`cos_chat/launch.rs`（`ChatClock` の cfg）
- `crates/task-dispatch/src/project_orchestration.rs`（停滞の時期の setter の cfg）

## 試験の結果（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo check -p task-dispatch --features test-clock` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo clippy -p task-dispatch --features test-clock -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `cargo nextest run -p task-dispatch -E 'test(project_wake) | test(cos_chat_launch) | test(structure_guard)'` → 270 passed / 0 failed。
- 同じ filter に `--features test-clock` → 270 passed / 0 failed。
- 計画の範囲の check（`CELERIS_WU_SCOPE_PATHS` の path を許可の正規表現に当てる）→ exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 1。fail_grade 2（new 0・worsened 2・existing 740）:
  - `size.responsibility-growth` の `type_methods`（`crates/task-dispatch/src/dispatcher.rs:1070`、`impl Dispatcher`）: `Dispatcher` の
    method 373 → 419。
  - `size.responsibility-growth` の `module_lines`（module `crates/task-dispatch/src/dispatcher`）: 論理行 32138 → 32242。
  - `source-size` は pass（findings 0）。

## 残る 2 件の内訳（`rules/size_growth.py` の `_rust` を file ごとに当てて測った）
- base の `dispatcher.rs` に `test_hooks` の 2 行の属性の置き換え（`cfg(test)` → `cfg(any(test, feature = "test-clock"))`）だけを
  当てると、本体の行 1947 → 2077、論理行 1287 → 1373（+86）、`Dispatcher` の method 0 → 46。base の検査器は field の `#[cfg(test)]`
  から `new` の終わりまでを試験として隠し、`impl Dispatcher {` の行も隠すので、その block の method 46 個を数えていなかった。
- HEAD の `dispatcher.rs` + `setup.rs` は論理行 1378（+91）、method 46（37 + 9）。method の +46 は全て既存の method。
- 論理行の +104 の内訳: `dispatcher.rs` の隠れていた行 86、`clock.rs` 4（13 → 17）、`cos_chat/launch.rs` 9（1029 → 1038）、
  新しい宣言 5（`setup.rs` の `impl Dispatcher {` と `}`、`mod test_hooks` の `#[cfg]`・`#[path]`、`pub use … as test_clock` の `#[cfg]`）。
- size.responsibility-growth の鍵は module と型なので、同じ module の file に移しても合計は変わらない。`setup.rs` を dispatcher の
  module の外へ出すと private の field を `pub(crate)` にする必要があり、「移すだけ」ではなくなる。

## 検査器の数え方を直したときの結果（4 回目の run。提出時の HEAD に当てた）
- 原因: `source-size-report.py` の `analyze_rust_file` と `repo-health/health/source_size.py` の `rust_test_mask` は、
  `#[cfg(test)]` の次の行が `,` で終わる 1 行の item（struct の field・struct literal の欄）でも block と見て、後ろの別の block の
  `}` まで試験の範囲にする。
- 試した直し方: その分岐で `;` に加えて `,` で終わる行は 1 行だけを隠す。検査器を `$TMPDIR` に写して直し、
  `python3 <copy>/repo_health.py --repo . --base "$CELERIS_WU_BASE" --head worktree --policy-version 1` で測った
  （copy には `check-architecture-map.py` が無いので arch-map の rule は unsupported。下の 2 件の数には関わらない）:
  - `size.responsibility-growth` の `Dispatcher` の method の数: 373 → 419（worsened）が 430 → 430（existing）になる。
  - `size.responsibility-growth` の dispatcher の module の論理行: 32226 → 32248（+22、worsened のまま）。内訳は `clock.rs` +4、
    `cos_chat/launch.rs` +9、`dispatcher.rs` と `setup.rs` で +9。feature `test-clock` の cfg が付いた行は試験の行と数えられない。
  - さらに `CFG_TEST_RE` が `cfg(any(test, …))` も試験と見ると +3（`setup.rs` の `impl Dispatcher {` と `}`、`pub use … as test_clock`
    の `#[cfg]`）。それでも worsened のまま。
- 材料: run の成果物 dir の `checker-probe/`（`field-fix.diff`・`any-test-extra.diff`・`measurements.json`）。
- check の基点: WU の health の check は WU の base の commit の検査器を使う（`task_core::required_checks::health::applicability`
  は base の検査器を release に同梱の物より優先する）。retry は同じ base を使う。検査器の修正が main に入っても、task の branch に
  main を取り込み、この WorkUnit を新しい base で起こし直すまで、check は古い数え方のまま。

## 未解決
- dispatcher の module の論理行の指摘（決定 `clock-port-module-lines` で人に聞いた）。検査器を直す follow-up task は draft で起票した。
- `cargo clippy -p task-dispatch --all-targets -- -D warnings` は既存の試験 file の lint（`dispatcher/tests/goal_loop_impl_e2e.rs` の
  deprecated の `time::format_description::parse` など）で落ちる。この WorkUnit はその file を変えていない。repo の gate は通る。

## 提案
- 決定 `clock-port-module-lines` の選択肢（推奨は 1）:
  1. 検査器を直す task の同じ policy の差分に、module の論理行の指摘への理由・期限つきの例外（`profiles/celeris.toml`）を足す。
     増えた行は feature `test-clock` の build にだけ入り、本番の build に入らない。clock-port のコードは変えない。
  2. 検査器を直す task に「profile に挙げた試験専用の feature の `cfg(any(test, feature = …))` は試験と数える」規則を足し、
     残る +3 は clock-port で消す（split を戻す・`mod test_hooks` を pub にする。split を戻した後に source-size が通るかは未確認）。
  3. 方式 B へ replan（E2E を task-dispatch の `cfg(test)` の中に置く）。
- （済）決定 `clock-port-health-growth` の選択肢:
  1. 検査器を先に直す task を起こす（policy の変更で人の承認が要る）: `source-size-report.py` で `cfg(any(test, …))` も試験の印と見る、
     または field・struct literal の欄・式に付いた cfg はその欄の終わりまでだけを隠す。base の値が正しく数えられ、この 2 件は existing になる見込み
     （未確認）。その後この WorkUnit の check を流し直す。
  2. この 2 件に理由つき・期限つきの例外を置く（`scripts/dev/repo-health/profiles/celeris.toml`。policy の変更で人の承認が要る）。
  3. 方式 B に替える（E2E を task-dispatch の `cfg(test)` の中に置き、task-dispatch の dev-dependency に task-api を足す）。field の cfg を
     替えないので 2 件は出ない。計画（E2E を crates/celeris/tests に置く）と ADR §2 の変更で、replan が要る。
