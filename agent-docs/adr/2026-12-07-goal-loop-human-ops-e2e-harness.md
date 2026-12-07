# ADR 2026-12-07: 人の操作の E2E のために dispatcher の壁時計と controller の tick を feature `test-clock` で crate の外へ出す

- 日付: 2026-12-07
- 状態: 実装済み（task 01M985PAAG1T5AJKKCJXK0KR4Y、WorkUnit clock-port。crates/celeris 側の dev-dependency の有効化は WorkUnit harness）。
  repo health の size の検査は未合格（§5）
- 関連: [ADR 2026-11-11 dispatcher-state-ownership](2026-11-11-dispatcher-state-ownership.md) D6（`Dispatcher` の試験用 field は
  `test_hooks` の 1 個）、[ADR-0125](0125-deterministic-time-tests.md)（時間依存の試験の決定化。統合試験のフックは明示の cargo feature）、
  [ADR 2026-12-06 goal-loop-controller-holder](2026-12-06-goal-loop-controller-holder.md) D7（`Pilot` の E2E）、
  [ADR 2026-11-04 project-controller](2026-11-04-project-controller.md)

## 1. 文脈

親 task（ui-path）の受け入れ条件は、人の修正・採否（Roadmap の修正、戦略の承認・却下、決定の回答、待ちの解除）が、Web の button と同じ
HTTP の経路（task-api の router を人の token `human:web` で呼ぶ）から、本物の dispatcher の controller の tick と計画の実行まで通ることを
E2E で確かめることを求める。

- task-api は task-dispatch に依存しない。router と dispatcher の両方を 1 本の試験で使えるのは、両方に依存する crates/celeris の
  統合試験（`crates/celeris/tests/`）だけである。control-ts の bundle を本物の deno_core host で動かす共通部分（`support::script_compare`）
  もそこにある。
- 本物の tick を仮想時刻で回す口は、今は task-dispatch の `#[cfg(test)]` の内側にしか無い。
  - 壁時計の差し替え: `Dispatcher` の `test_hooks.now`（`TestHooks`、`#[cfg(test)]`）。`Dispatcher::now_utc` が読む。
  - controller の tick の入口: `Dispatcher::tick_project_controller` は `pub(crate)`。
  - 停滞の判定の時期: `Orchestration::set_stagnation_checked_at_for_test` は `#[cfg(test)]`。`Pilot::start_daemon`
    （`dispatcher/tests/long_horizon_pilot.rs`）はこれで tick ごとの停滞の判定を止め、controller の判定だけを回す。
- 統合試験から依存先の library を build するとき、library の `cfg(test)` は有効にならない。crates/celeris/tests からは上の 3 つが見えない。

## 2. 選択肢

- A（採用）: task-dispatch に cargo feature `test-clock` を置く。既存の `TestHooks.now` を同じ field のまま feature でも有効にし、feature の
  下だけに薄い `pub` の自由関数を置く。feature は crates/celeris の `[dev-dependencies]` だけが有効にする。ADR-0125 が統合試験のフックに
  決めた方式（task-worker の `attack-test-hooks`、celeris-credentiald の `same-uid-harness`）と同じ。
- B: E2E を task-dispatch の `cfg(test)` の中に置き、task-dispatch の dev-dependency に task-api を足す。不採用。task-dispatch の全ての
  単体試験の build に axum と API の全体が入り、`support::script_compare`（crates/celeris/tests）と同じ bundle の起動を task-dispatch 側にも
  作ることになる（二重の harness）。
- C: 時計を本番の port にする（`DispatchConfig` に `Arc<dyn Clock>` を置き、daemon が実時計を渡す）。不採用。試験のためだけの port が
  本番の型と config に入り、D6（試験の切替は `TestHooks` に置く）にも反する。
- D: 環境変数で仮想時刻を入れる。不採用。本番の binary で誤って有効にできる（ADR-0125 が env だけのフックを退けた理由と同じ）。

## 3. 決定

### D1. feature `test-clock` と `TestHooks` の置き場

- `crates/task-dispatch/Cargo.toml` に `[features] test-clock = []` を置く。既定では無効。
- `TestHooks` の file は `dispatcher/tests/hooks.rs` のまま置き、`dispatcher.rs` が `#[cfg(any(test, feature = "test-clock"))]` と
  `#[path = "dispatcher/tests/hooks.rs"]` で module `test_hooks` として読む（`tests/mod.rs` の `pub(super) mod hooks` は消す）。試験用の
  code を本体の path に置かない（source-size と size.responsibility-growth は `tests/` の下を本体と数えない）。`Dispatcher` の field
  `test_hooks` も同じ条件にする。`Dispatcher` の試験用の field は 1 個のまま（ADR 2026-11-11 D6。`structure_guard` は `any(test, …)` も
  1 個と数える）。ADR 2026-11-11 の D6 の「`#[cfg(test)]` の field」はこの ADR から `cfg(any(test, feature = "test-clock"))` と読む。
- `TestHooks` の field のうち feature でも有効にするのは壁時計の `now` だけ。`policy_clock`（単調時計）・`worker_start_delay`・
  `halt_after_wu_transition`・`cos_reserved_sources`・`before_integration_start`・`after_reclaim_decision` は `#[cfg(test)]` のまま。
  単調時計の読み手は cluster の probe・lane assist・dispatch の admission の窓で、controller の tick と project wake の判定は読まない。
- 壁時計の 2 つの読み手（`dispatcher/clock.rs` の `now_utc` と `cos_chat/launch.rs` の `ChatClock`）の条件を
  `cfg(any(test, feature = "test-clock"))` にする（`launch.rs` の実時計の側は `cfg(not(any(…)))`）。feature の下で両方が同じ差し替えを読む。
  2 つを 1 つの関数にまとめると `Dispatcher` の method か dispatcher の module の行が増え、size.responsibility-growth が worsened に
  なるので、ここではまとめない。差し替えが無い（`now` が `None`）ときは `OffsetDateTime::now_utc` を返す。lock の poison は中の値を
  そのまま使う（`now_utc` の `expect` をやめた。feature の build は試験以外の code として compile されるため）。
- `Dispatcher::new` と、daemon が起動時・設定の再読み込みで呼ぶ setter 8 個（`set_knowledge_probe`・`set_routing_context_registry`・
  `detect_container_runtime`・`set_accepting_new_work`・`set_variant_observation`・`set_orphan_takeover`・`set_eligible_tasks`・
  `apply_dispatch_config`）を `dispatcher.rs` から同じ module の `dispatcher/setup.rs` へ移す（中身は変えない）。上の属性の置き換えで
  `dispatcher.rs` の本体の行が source-size の閾値 2000 を超えるため（§5。CoS の指示 2026-12-07）。

### D2. 出す口（feature `test-clock` の下だけ。`task_dispatch::dispatcher::test_clock` の自由関数）

- 置き場は `dispatcher/tests/hooks.rs` の末尾の `#[cfg(feature = "test-clock")] pub mod e2e`。`dispatcher.rs` が
  `#[cfg(feature = "test-clock")] pub use test_hooks::e2e as test_clock;` で再公開する。`Dispatcher` の method にしない
  （`impl Dispatcher` の method と行を増やさない。CoS の指示 2026-12-07）。

| 口 | 中身 | 使う試験 |
|---|---|---|
| `test_clock::set_wall_clock(&mut Dispatcher, clock: Arc<Mutex<OffsetDateTime>>)` | `test_hooks.now = Some(clock)` | crates/celeris/tests の人の操作の E2E（`goal_loop_human_ops_e2e_`） |
| `test_clock::tick_project_controller(&mut Dispatcher)` | `tick_project_controller()`（`tick_cron_jobs` が呼ぶ段と同じ関数） | 同上 |
| `test_clock::set_stagnation_checked_at(&mut Dispatcher, at: OffsetDateTime)` | `orchestration.set_stagnation_checked_at_for_test(at)`（`Pilot::start_daemon` と同じ使い方） | 同上 |

- `Orchestration::set_stagnation_checked_at_for_test` を `#[cfg(any(test, feature = "test-clock"))]` にする（中身は変えない）。
- 次は出さない。crate の外の E2E は `Dispatcher::new`・`set_cos_chat_launch`・`set_project_controller`・`TsProjectDecider::with_fixed_script`・
  `tick` を既に `pub` で使える。`config` の欄は `DispatchConfig` を組むときに決める。crash の境界の hook・効果の失敗の注入・
  `project_controller_last` は crate の中の試験だけが使う。

### D3. 本番の build に出ない理由

- feature は既定で無効で、通常の依存（`[dependencies]`）では誰も有効にしない。有効にするのは crates/celeris の `[dev-dependencies]` だけ。
- workspace は resolver 2。dev-dependency の features は試験・example を build するときだけ統合され、`cargo build --release -p celeris
  -p celerisctl -p celeris-credentiald`（`scripts/selfdeploy/release.sh` の cargo-build の段）と `cargo clippy --workspace -- -D warnings`
  （`--all-targets` 無し）には入らない。
- feature 無しの build では、`clock.rs` の壁時計は `OffsetDateTime::now_utc` を直接返し、単調時計は `Instant::now` を返す（前と同じ）。
  `Dispatcher` の型にも分岐にも試験用の物は残らない。
- `cargo test` が crates/celeris の試験のために build する `celeris` の binary は feature 付きになるが、daemon の code は `test_clock::set_wall_clock`
  を呼ばないので `now` は `None` のままで、実時計を使う。この binary は target dir の試験用の出力で、release の成果物ではない。

### D4. 撤去の条件と責任者

- 次のどれかが起きたら、feature `test-clock`、`dispatcher/tests/hooks.rs` の D2 の `pub mod e2e` と `dispatcher.rs` の `pub use … as test_clock`、`TestHooks`・`now_utc`・
  `ChatClock`・`set_stagnation_checked_at_for_test` の `any(test, feature = "test-clock")` を消して `#[cfg(test)]` に戻し、`hooks` を
  `tests/mod.rs` の `pub(super) mod hooks` に戻す。
  1. crates/celeris/tests の `goal_loop_human_ops_e2e_` の試験が全て消える、または task-dispatch の中へ移る。
  2. dispatcher の壁時計が本番の port（選択肢 C）に置き換わる。
- 責任者: 1 は E2E を消す・移す変更の作者、2 は `dispatcher/clock.rs` を置き換える変更の作者。どちらも同じ変更で消す（ADR
  2026-10-11-breaking-changes-by-default）。

## 4. 確かめ方

- `cargo check -p task-dispatch --features test-clock` と feature 無しの `cargo clippy --workspace -- -D warnings` が通る。
- 既存の `project_wake` の試験が feature の有無の両方で通る（`cargo nextest run -p task-dispatch [--features test-clock] project_wake`）。
- 口を crate の外から呼ぶ試験は WorkUnit harness 以降の `crates/celeris/tests/goal_loop_human_ops_e2e.rs` に置く。

## 5. 未解決: repo health の行数の数え方（2026-12-07）

- `scripts/dev/source-size-report.py` の `analyze_rust_file` は `#[cfg(test)]` の付いた struct の field・struct literal の欄・式を、次に
  同じ字下げの `}` が来る行まで試験として隠す。WU base（a619c807）の `dispatcher.rs` では `test_hooks` の field（1005 行）から
  `impl Dispatcher` の最初の関数（`new`）の終わりまでが隠れ、`impl Dispatcher {` の行も隠れるので、その block の method 46 個が
  `Dispatcher` の method に数えられていなかった。`clock.rs`（`now_utc` の `if let`）と `cos_chat/launch.rs`（`ChatClock` の block）も同じ。
- `cfg(any(test, …))` は試験の印と見ない（`CFG_TEST_RE`）。D1 の属性の置き換えだけで、隠れていた既存の行が数えられる。
  base の `dispatcher.rs` に属性の置き換えだけを当てると、本体の行 1947 → 2077、module の論理行 1287 → 1373、method 0 → 46。
- D1 の `setup.rs` への移動で `source-size`（`dispatcher.rs` の production_size）と `size.responsibility-growth` の file の行は消えた
  （`dispatcher.rs` の本体の行 1937）。残る fail 級は 2 件で、どちらも隠れていた既存の行が数えられた分（D2 の口は `tests/` の下で数えない）:
  - `size.responsibility-growth:49dda14ab6e05ab2`（`Dispatcher` の method 373 → 419）: +46 は全て base の `dispatcher.rs` の
    `impl Dispatcher` の既存の method（移動後は `dispatcher.rs` 37 個・`setup.rs` 9 個）。
  - `size.responsibility-growth:5ac03d663ce8b3be`（module `task-dispatch/src/dispatcher` の論理行 32138 → 32242）: +104 の内訳は
    `dispatcher.rs` の隠れていた行 86、`clock.rs` 4、`cos_chat/launch.rs` 9、新しい宣言 5（`setup.rs` の `impl` の 2 行、`mod test_hooks`
    の属性 2 行、`pub use … as test_clock` の属性 1 行）。
- 移すだけでは消えない（size.responsibility-growth の鍵は module と型で、同じ module の file に分けても合計は変わらない）。
  直し方は検査器か policy の変更（この WorkUnit の範囲の外）か、計画の変更で、人の決定に回した（進捗
  `agent-docs/progress/2026-12-07-goal-loop-human-ops-e2e/clock-port.md` の「提案」）。
