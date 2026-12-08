---
title: goal-loop human-ops-e2e clock-port（task-dispatch の feature test-clock で壁時計と controller の tick を crate の外へ出す）
tasks: [01M985PAAG1T5AJKKCJXK0KR4Y]
status: done
updated: 2026-12-08
---
# goal-loop human-ops-e2e clock-port（WorkUnit clock-port と作り直しの clock-port-r2）

完了日: 2026-12-08

## 結論
- WorkUnit の受け入れ条件 0〜3 を満たす。ADR [2026-12-07-goal-loop-human-ops-e2e-harness](../../adr/2026-12-07-goal-loop-human-ops-e2e-harness.md)
  があり、feature 付きの check と feature 無しの clippy が通り、`project_wake` の試験が feature の有無の両方で通り、repo health は
  exit 0（fail 級 0）。
- clock-port-r2 は、検査器の直し（task 01M98GVHATZ4）を取り込んだ基点で、旧 WorkUnit clock-port の branch を `--no-ff` で取り込み、
  直した数え方で残った dispatcher の module の論理行 +3 を消した。人の決定 clock-port-module-lines（test-feature-rule）のとおり、
  profile の例外・検査器・baseline は変えていない（`scripts/dev/` の差分 0）。
- 消し方（旧進捗の提案 2 のとおり）: `dispatcher/setup.rs` を消して `Dispatcher::new` と setter 8 個を `dispatcher.rs` に戻し
  （base の本文のまま）、`#[cfg(feature = "test-clock")] pub use test_hooks::e2e as test_clock;` をやめて
  `#[cfg(any(test, feature = "test-clock"))] #[path = "dispatcher/tests/hooks.rs"] pub mod test_hooks;` にした。
  crate の外の E2E の口は `task_dispatch::dispatcher::test_hooks::e2e::{set_wall_clock, tick_project_controller, set_stagnation_checked_at}`。
  WorkUnit harness はこの path を使う。

## repo health の実測（基点 `$CELERIS_WU_BASE` → 提出時の作業ツリー。`bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"`）

| 指標 | base | head | 判定 |
|---|---|---|---|
| `size.responsibility-growth` の `Dispatcher` の method の数（`type_methods`） | 430 | 430 | existing（worsened でない） |
| `size.responsibility-growth` の dispatcher の module（`crates/task-dispatch/src/dispatcher`）の論理行（`module_lines`） | 32226 | 32226 | existing（worsened でない） |
| `size.responsibility-growth` の `dispatcher.rs` の file の本体の行 | 2073 | 2073 | existing |
| `source-size` の `dispatcher.rs` の production_size（上限は baseline 2800 と base の値の小さい方 = 2073） | 2073 | 2073 | rule は pass（findings 0） |

- 全体: verdict=pass、exit 0、findings 744（fail 級 0・new 0・worsened 0・existing 744）。検査器の unit 試験 126 件 OK、
  `repo_health_gate.sh` の 7 項目 OK。
- 取り込みの直後（setup.rs を戻す前）の同じ検査は exit 1 で、fail 級は dispatcher の module の論理行 32226 → 32229（worsened）の 1 件だった。
  method の数は 430 → 430 で、旧 WorkUnit の 373 → 419 の指摘は検査器の直しで消えていた。
- +3 の内訳（`rules/size_growth.py` の `_logic_lines` を file ごとに当てた）: `setup.rs` の `impl Dispatcher {` と `}` の 2 行、
  `pub use … as test_clock` の `#[cfg(feature = "test-clock")]` の 1 行。`dispatcher.rs` + `setup.rs` は 1369 → 1372。直した後は
  `dispatcher.rs` 1369 → 1369、`clock.rs` 13 → 13、`cos_chat/launch.rs` 1029 → 1029。`mod test_hooks` の 3 行は `cfg(any(test, …))` の
  範囲として試験の行に数えられる（`dispatcher.rs` の試験の行 18 → 21）。

## 実装前 brief（clock-port-r2）
1. 根本原因: 検査器の直しの後も、旧 WorkUnit の 2 つの宣言（`setup.rs` の新しい `impl Dispatcher` の block と、別名の `pub use` に付けた
   feature だけの `#[cfg]`）が本体の論理行として数えられる。
2. 責務 owner: `crates/task-dispatch/src/dispatcher.rs`（module の宣言と `impl Dispatcher`）。
3. 既存の再利用先: base の `dispatcher.rs` の本文（`new` と setter をそのまま戻す）、`dispatcher/tests/hooks.rs` の `pub mod e2e`。
4. 選択肢: (a) split を戻し module を `pub` にする（採用。base の本文に戻り、差分が小さい）。(b) split を残して別の既存の `impl` を
   消す（無関係の変更になる）。(c) 例外・検査器の変更（人の決定で不可）。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: `dispatcher/setup.rs`、`pub use test_hooks::e2e as test_clock`。
7. 不変条件: feature 無しの build は実時計だけを読む。`Dispatcher` の試験用の field は 1 個（`structure_guard`）。controller の判定は
   feature の有無で変わらない（`project_wake` の試験が両方で通る）。

## 変えた file（`$CELERIS_WU_BASE` との差分）
- `agent-docs/adr/2026-12-07-goal-loop-human-ops-e2e-harness.md`（新規。D1・D2・D4・§5 を r2 の形に合わせた）
- `crates/task-dispatch/Cargo.toml`（`[features] test-clock = []`）
- `crates/task-dispatch/src/dispatcher.rs`: `#[cfg(any(test, feature = "test-clock"))] #[path = "dispatcher/tests/hooks.rs"] pub mod test_hooks;`、
  field `test_hooks` と `new` の中の欄の cfg を `any(test, feature = "test-clock")` に。他は base のまま。
- `crates/task-dispatch/src/dispatcher/tests/hooks.rs`: `now` 以外の field を `#[cfg(test)]` に、末尾に feature の下の `pub mod e2e`（自由関数 3 つ）
- `crates/task-dispatch/src/dispatcher/tests/mod.rs`（`pub(super) mod hooks` を消す）
- `crates/task-dispatch/src/dispatcher/clock.rs`（`now_utc` の cfg、lock の poison で panic しない）、`cos_chat/launch.rs`（`ChatClock` の cfg）
- `crates/task-dispatch/src/project_orchestration.rs`（停滞の時期の setter の cfg）
- この進捗

## 変更（commit の件名）
- `goal-loop human-ops-e2e clock-port-r2: 旧 WU clock-port の成果（ADR・feature test-clock・setup.rs・hooks.rs・進捗）を取り込む`（merge）
- `goal-loop human-ops-e2e clock-port-r2: setup.rs の split を戻し test_hooks を pub mod にして dispatcher の module の論理行の +3 を消す`
- `goal-loop human-ops-e2e clock-port-r2: 進捗に test-affected と範囲の確認の結果を書く`

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo check -p task-dispatch --features test-clock` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo clippy -p task-dispatch --features test-clock -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `cargo nextest run -p task-dispatch -E 'test(project_wake) | test(cos_chat_launch) | test(structure_guard)'` → 270 passed / 0 failed。
- 同じ filter に `--features test-clock` → 270 passed / 0 failed。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（上の表）。
- `bash scripts/dev/test-affected.sh`（対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）→ exit 0、4096 passed / 0 failed / 11 skipped、script bundle SKIP 0 件。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 変更 path は上の「変えた file」の 9 件だけ（`scripts/dev/` と `agent-docs/adr/2026-11-11-dispatcher-state-ownership.md` の差分 0）。`sh scripts/dev/progress-index.sh --check` → ok。

## 経緯（旧 WorkUnit clock-port）
- run 1〜2: feature `test-clock` と ADR を足した。旧い検査器では `#[cfg(test)]` の field の後ろの行が隠れていたため、属性の置き換えだけで
  隠れていた既存の行が数えられ、`source-size` と `size.responsibility-growth` の 3 件が fail になった。
- run 3: CoS の指示で `Dispatcher::new` と setter を `setup.rs` へ移し、口を自由関数にした。`source-size` は消えたが 2 件が残り、決定
  clock-port-health-growth を出した。人は fix-checker を選んだ。
- run 4: 直した数え方を一時 copy で当て、method の数は消え module の論理行が残ると測った。決定 clock-port-module-lines を出し、人は
  test-feature-rule（検査器に `cfg(any(test, …))` の規則を足し、残る行は clock-port で消す）を選んだ。検査器の直しは task 01M98GVHATZ4 が
  main に入れ、task の branch に取り込まれた。clock-port は一時停止の後 clock-port-r2 として作り直した。

## 未解決
- `cargo clippy -p task-dispatch --all-targets -- -D warnings` は既存の試験 file の lint（`dispatcher/tests/goal_loop_impl_e2e.rs` の
  deprecated の `time::format_description::parse` など）で落ちる。この WorkUnit はその file を変えていない。repo の gate は通る。

## 提案
- 無し。
