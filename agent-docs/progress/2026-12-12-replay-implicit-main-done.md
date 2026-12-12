---
title: replay が計画を持たない task の repair の暗黙の unit main を done で作る
tasks: [01M9MYR730YAR9NKZCNBY25ZX7]
status: done
updated: 2026-12-12
---
# replay が計画を持たない task の repair の暗黙の unit main を done で作る

完了日: 2026-12-12

依頼は task 01M9KX271JWQ2J70GVM3FYBFHW の進捗 [2026-12-12-replay-daemon-repair-rows](2026-12-12-replay-daemon-repair-rows.md) の
「提案」 2（同じ進捗の「未解決」の 2 つ目）。規則と理由は [ADR-0074](../adr/0074-parallel-work-units-checkpoints-milestones-quota.md) の
「付記: replay が計画を持たない task の repair の暗黙の unit main を done で作る（2026-12-12）」（以下「付記」）。基準は `git merge-base HEAD main`。

## 結論

- replay（`task_ops::replay::rebuild_work_units_and_runs`）は、出どころ `repair` の版 v1 の `ExecutionPlanned`（計画を持たない task の repair だけが
  作る版）の行を、writer（`task_dispatch::review::repair_unit_rows`）と同じ形で作る: unit main は `done`、`seq` は spec の順（main が 0、repair が
  1）。カウンタと `last_run_id` は writer と同じ 0・無し。規則は task-core の `execution_plan::is_implicit_main_plan(origin, version)` と
  `execution_plan::IMPLICIT_MAIN_KEY` に置き、replay は版の外の repair の行を作る `DaemonRepairs` の中で当てる（付記 1.・2.）。
- `seq` も直した: ADR-0120 の統合の repair（key `integration-repair-1`）では、replay が採用の規則の並び（key の順）で main と repair の `seq` を
  入れ替えていた（replayed 1・0、stored 0・1）。main の `status` を直すとこの差が見えた。
- 試験の例外 `assert_replay_is_clean_but_implicit_main` を消し、celeris の `needed_before_hold_delivery_repair` は run を含めて例外なしの
  `assert_replay_is_clean` にした。
- event・欄・DB の列・migration・設定の欄は足していない。材料（`ExecutionPlanned` の `version`・`origin`・`plan`）は既存の event にあり、
  この変更の前に作られた行にも同じ規則が当たる（付記 3.）。
- repair の行の書き込み（`repair_unit_rows` の行と `review_repair_apply`・`delivery_repair_apply`）と待ちの規則（`task_ops::decision::hold`）は
  変えていない。`repair_unit_rows` は main の key を文字列 `"main"` から定数 `IMPLICIT_MAIN_KEY`（同じ値）で作るようにしただけで、書く行は
  同じ（既存の試験 `a_format_only_review_failure_is_repaired_without_consuming_attempts`・`integration_repair_schedules_atomic_and_preserves_results`
  が main の key・状態と行の並びを確かめ、通る）。

## 実装前 brief

1. 根本原因: `repair_unit_rows` は計画を持たない task に repair を足すとき、暗黙の WorkUnit を main（`done`、`seq` 0）として実体化した版 v1
   （出どころ `repair`）を書き、main の遷移の event を積まない。replay は版の unit を採用の規則（`materialize_work_units`。依存の無い v1 の unit は
   `ready`、並びは validate の topological order）で組むので、main は `ready`、`seq` は key の順になる。症状は試験の例外
   （`assert_replay_is_clean_but_implicit_main`）と `celerisctl replay --check` の差。
2. 責務 owner: 行の作り直しは `task_ops::replay::rebuild_work_units_and_runs`（版の外の daemon の repair の行は `DaemonRepairs`）。版の出どころと
   版の意味（どの版を誰が作るか）は task-core の `execution_plan`（`PlanOrigin`・`RepairUnit` と同じ所）。
3. 既存の再利用先: `ExecutionPlanned` の `version`・`origin`・`plan`（既存の欄）、`task_core::internal_view`（版の unit の並び）、`DaemonRepairs`
   の呼び出し（replay の event の loop で 1 か所）、試験の `replay_diffs`・`run_diffs`（`replay_repair_rows.rs`）・celeris の
   `assert_replay_is_clean`、`target_sync.rs` の fixture（`reviewing_task`・`set_check`・`commit_file`・`done_adapter`・`resolve_repair_rebase`）。
4. 選択肢: (a) 版と出どころの規則で replay が main を `done` にする（採用。依頼どおり。材料が既存の event にあり、過去の行にも当たる）。
   (b) writer が main の遷移の event（`pending → done`）を積む: 本番の書き込みを変える（依頼の制約に反する）うえ、過去の行は直らない。
   (c) `ExecutionPlanned` に main の状態の欄を足す: 版 v1・出どころ `repair` は 1 つの writer だけが作るので、欄は規則と同じ情報を二重に持つ。
   当てる場所は `DaemonRepairs`（`rebuild_work_units_and_runs` の行は増やさない。この関数は repo health の `fn_lines` の閾値を超えている）。
5. 新しい状態・分岐・fallback・port: task-core の `is_implicit_main_plan`・`IMPLICIT_MAIN_KEY` と、replay の「出どころ `repair` の版 v1 なら
   `seq` を spec の順・main を `done`」の分岐。fallback・新旧の切替は無い。
6. 撤去対象: 試験の `assert_replay_is_clean_but_implicit_main`。ADR-0074 の前の付記の「変えないもの」の該当項には、この付記で解いたことの
   注記を足した（歴史の記録として本文は残す）。
7. 不変条件と試験: 計画を持たない task の review・統合・配送の repair の後（統合は足した直後と done の後、review は done の後、配送は決定の
   解放の後）の replay が DB と一致し、main は `done`・`seq` 0・run 0 本（下の「## 試験」）。既存の replay の試験は通る（「## 証拠」の
   test-affected）。

## 変更（commit の件名）

- `replay-implicit-main: 直す前に落ちる試験（計画を持たない task の review・統合・配送の repair の後の replay の暗黙の unit main）` — 試験だけ
  （本体は変えない）。
- `replay-implicit-main: 版 v1・出どころ repair の計画の暗黙の unit main を replay が done（writer と同じ seq）で作る` — 本体・ADR・
  architecture-map。
- `replay-implicit-main: 進捗` — この file。

変えた file:

| file | 変更 |
|---|---|
| `crates/task-core/src/execution_plan/scheduling.rs` | `IMPLICIT_MAIN_KEY` と `is_implicit_main_plan` |
| `crates/task-ops/src/replay.rs` | `DaemonRepairs::apply`（`ExecutionPlanned` で規則を当て、他の event は既存の `add`）。呼び出しの名だけ変えた |
| `crates/task-dispatch/src/review.rs` | `repair_unit_rows` の main の key を `IMPLICIT_MAIN_KEY` から作る（同じ値） |
| `crates/task-ops/src/replay/tests/implicit_main.rs`（新規）・`crates/task-ops/src/replay/tests.rs` | 規則の単体の試験 3 件 |
| `crates/task-dispatch/src/dispatcher/tests/replay_repair_rows.rs`・`target_sync.rs` | 計画を持たない task の review・統合の repair の試験 2 件。`target_sync.rs` は fixture 2 つを `pub(super)` に |
| `crates/celeris/src/delivery/tests.rs` | `assert_replay_is_clean_but_implicit_main` を消し、`needed_before_hold_delivery_repair` を `assert_replay_is_clean` に |
| `agent-docs/adr/0074-…quota.md`・`docs/architecture-map.md` | 付記と注記、replay の行 |

## 試験（守る不変条件と、既存の試験で検出できなかった理由）

- task-ops `replay::tests::implicit_main`:
  - `replay_builds_the_implicit_main_of_a_repair_plan_done`: 版 v1・出どころ `repair` の unit main は遷移の event が無くても `done`、カウンタ 0、
    `last_run_id` 無し。repair の前の task の run は main に属さない。repair-1 は `ready`。
  - `replay_keeps_the_writer_order_of_an_integration_repair_plan`: key `integration-repair-1` の版でも `seq` は main 0・repair 1。
  - `replay_keeps_a_main_unit_of_another_origin_ready`: 出どころ `fixture`・`planner`・`human` の版 v1 の unit main は `ready` のまま（規則は
    出どころで決まる）。直す前も通る（負の対照）。
- task-dispatch `replay_repair_rows`:
  - `replay_rebuilds_the_implicit_main_of_an_unplanned_review_repair`: atomic な task の最終 review の fmt の不合格 → repair-1 → done の後。
  - `replay_rebuilds_the_implicit_main_of_an_unplanned_integration_repair`: review 前の target 同期の衝突で integration-repair-1 を足した直後と、
    衝突を解いて done になった後。
  - 共通の helper `assert_replay_rebuilds_implicit_main`: DB の main は `done`・run 0 本・`last_run_id` 無し、replay の main は `done`・`seq` 0、
    replay の差（task・work unit・計画・決定）は空、どの run も main に属さない。run の差は、repair の前の atomic な worker run の `seq` の既知の差
    （DB が 1 大きい。「## 未解決」）だけと一致することを確かめる（他の欄・他の run は一致）。
- celeris `needed_before_hold_delivery_repair`: 配送の局所修復（計画を持たない task）で決定を解放した後、run を含めて例外なしに一致。
- 既存の試験で検出できなかった理由: 計画を持たない task の review・統合の repair の試験（`a_format_only_review_failure_is_repaired_without_consuming_attempts`、
  `integration_repair_schedules_atomic_and_preserves_results` など）は DB の行と events を見るが replay を見ない。replay の単体の試験は出どころ
  `repair` の版を積んでいない。唯一その版を replay した `needed_before_hold_delivery_repair` は main の差を helper の例外で許していた。

## 証拠

直す前に落ちる（試験だけの commit。本体は基準と同じ。直した後の本体を作業ツリーから外して実行）:

```
cargo nextest run -p task-ops --no-fail-fast -E 'test(/implicit_main|main_unit_of_another_origin|writer_order/)'
  → exit 100。3 件中 2 件 FAIL（replay_builds_the_implicit_main_of_a_repair_plan_done:
    left (Ready, 0, 0, 0, None) / right (Done, 0, 0, 0, None)、
    replay_keeps_the_writer_order_of_an_integration_repair_plan:
    left [("integration-repair-1", 0, Ready), ("main", 1, Ready)] / right [("main", 0, Done), ("integration-repair-1", 1, Ready)]）。
    負の対照 replay_keeps_a_main_unit_of_another_origin_ready は PASS。
cargo nextest run -p task-dispatch --no-fail-fast -E 'test(/replay_rebuilds_the_implicit_main_of_an_unplanned/)'
  → exit 100。2 件とも FAIL（replay の main の状態 left Ready / right Done）。
cargo nextest run -p celeris --no-fail-fast -E 'test(=delivery::tests::needed_before_hold_delivery_repair)'
  → exit 100。FAIL: [WorkUnitMismatch { key: "main", field: "status", replayed: "ready", stored: "done" }]
```

直した後（作業ツリー、本体の commit の内容）:

```
cargo nextest run -p task-ops --no-fail-fast            → exit 0。687 passed, 1 skipped
cargo nextest run -p task-dispatch --no-fail-fast -E 'test(/replay_repair_rows|target_sync::integration_repair|a_format_only_review_failure/)'
                                                         → exit 0。18 passed
```

提出時の HEAD の検査は下の「## 提出時の検査」。

## 提出時の検査

提出時の HEAD（commit `replay-implicit-main: 進捗` の時点。この節を足した commit は文書だけ）で実行:

```
bash scripts/dev/test-affected.sh            → exit 0（26 分）
  repo-health: verdict=pass exit=0 fail_grade=0 new=0 worsened=0 existing=742
  crates: celeris celeris-campaign celeris-credentiald celeris-mcp celeris-script celerisctl e2e llm-proxy routing-eval
          task-api task-core task-dispatch task-ops task-worker
  nextest: 9131 tests run: 9131 passed (11 slow), 35 skipped
  web: tsc -b 通過、vitest Test Files 108 passed、Tests 777 passed
  test-ts-verify: 20 passed, 0 failed
cargo clippy --workspace -- -D warnings      → exit 0
cargo fmt --all -- --check                   → exit 0
test -z "$(git grep -n assert_replay_is_clean_but_implicit_main -- crates)"  → exit 0
sh scripts/dev/progress-index.sh --check     → exit 0（ok）
```

## 未解決

- 計画を持たない task の worker run（暗黙の WorkUnit の run。`work_unit_id` 無し）の `seq` は DB が replay より 1 大きい（`dispatch_run` の
  `run_index_start` は `WorkerStarted` を積んだ後の `current_run_seq` に 1 を足す。`dispatcher/tests/review.rs` の reviewer run の試験の注記と
  同じ既知の差）。暗黙の main と関係しないので変えていない。task-dispatch の新しい 2 件の試験はこの差だけを許し、他の run の一致を確かめる。
- 進捗 [2026-12-12-replay-daemon-repair-rows](2026-12-12-replay-daemon-repair-rows.md) の「未解決」3（並列 WU の run の行）は後続の task の範囲。

## 提案

- 上の worker run の `seq` の差は、`dispatch_run` の `run_index_start` の `seq` を `current_run_seq`（`WorkerStarted` を積んだ後の値）にすれば
  replay と揃う（本番の書き込みの変更なので、既存の DB の行の扱い〈replay --check に差が残る〉と合わせて別の task で決める）。

## 本番への移行

無し（event・DB・設定を変えていない。本番の DB・config・release・daemon は触っていない）。
