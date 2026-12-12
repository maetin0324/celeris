---
title: replay（task_ops::replay）が daemon の足した repair の行を作るようにし、試験の replay の例外を消す
tasks: [01M9KX271JWQ2J70GVM3FYBFHW]
status: done
updated: 2026-12-12
---
# replay（task_ops::replay）が daemon の足した repair の行を作るようにし、試験の replay の例外を消す

完了日: 2026-12-12

依頼は task 01M9E8CT4T25MBRKH0XPH7MZWT の進捗 [2026-12-10-needed-before-hold-writers](2026-12-10-needed-before-hold-writers.md) の
「提案」 3（同じ進捗の「未解決」の 2 つ目）。task 01M9KX27182NFCEEGD255Q2S7H（replan と統合の repair の競合）の変更を前提にする。
規則と理由は [ADR-0074](../adr/0074-parallel-work-units-checkpoints-milestones-quota.md) の「付記: replay が daemon の足した repair の行を
作る（`RepairScheduled.unit`、2026-12-12）」（以下「付記」）。基準は `git merge-base HEAD main`。

## 結論

- `Event::RepairScheduled` に省略できる欄 `unit`（`task_core::execution_plan::RepairUnit` = 行の `plan_id`・`seq`・`spec`）を足した。
  `RepairScheduled` は 1 つの関数 `Event::repair_scheduled(row, class, origin)` で作り、origin が planner 以外なら行の値を載せる。daemon が
  計画の版の外で repair の行を書く 3 つの writer（review の repair と ADR-0120 の統合の repair〈`Dispatcher::apply_review_repair`〉、配送の
  局所修復〈celeris `delivery::make_repair`〉、段の統合の repair〈`task_ops::execution::integration_repair::integration_repair_build`〉）と
  planner の replan はこの関数で作り、行と同じ書き込みに積む。配送の局所修復は `RepairScheduled{origin: delivery}` を新たに積む（付記 2.）。
- replay（`task_ops::replay::rebuild_work_units_and_runs`）は `RepairScheduled.unit` を先に集め、その `work_unit_id` が初めて出る event で
  `pending` の行を作り、以降の遷移（`ready`・止め・解放・dispatch・done・replan の superseded）とカウンタを既存の規則で当てる（付記 3.）。
- 試験の replay の例外 `assert_replay_is_clean_but_repair` を消し、T2 の試験（`needed_before_hold_review_repair`・
  `needed_before_hold_integration_repair`）を例外なしの `tree::assert_replay_is_clean` にした。replan と統合の repair の競合の試験
  （`needed_before_hold_race_replan_integration_repair`）の同じ例外（repair の presence だけを許す assert）も外した。配送の repair の後の
  replan の試験（`replan_after_a_done_delivery_repair_unit_without_a_phase_is_adopted`）も `delivery.rs` と同じ
  `RepairScheduled{origin: delivery, unit}` を積み、repair-2 の presence を許す例外を外した（2 回目の試行。下の「## 2 回目の試行」）。
- repair の行の書き込み（`repair_unit_rows`・`integration_repair_build` の行、`review_repair_apply`・`delivery_repair_apply`・
  `work_units_judge_node_tx`）と待ちの規則（ADR-0079 付記、`task_ops::decision::hold`）は変えていない。新しい event の種類・DB の列・
  migration・設定の欄は足していない。

## 実装前 brief

1. 根本原因: replay は行を計画の版（`ExecutionPlanned`）と版から導く統合 WU からしか作らない。daemon が版の外で足す repair の行は spec
   （title・objective・budget・checks・phase）を運ぶ event が無く、replay は行を作らずにその行の `WorkUnitTransitioned` を飛ばしていた。症状は
   試験の replay の例外（`presence`、replayed `<missing>`）と、`celerisctl replay --check` の差。
2. 責務 owner: event の正本は task-core の `Event::RepairScheduled`（ADR-0074 D6.2。repair WU を起こしたことの event）。行の作り直しは
   `task_ops::replay::rebuild_work_units_and_runs`。
3. 既存の再利用先: `RepairScheduled`（3 つの writer のうち 2 つが既に積む）、`WorkUnitRow::new`（writer と同じ行の組み立て）、replay の既存の
   遷移・カウンタ・replan の規則（`apply_replan_step` の daemon の足した行の扱い）。
4. 選択肢: (a) `RepairScheduled` に行の欄を足す（採用。同じ意味の event で、`work_unit_id`・`key` を二重に持たない）。(b) 新しい event の種類
   （`work_unit_id`・`key` を 2 つの event に持つ）。(c) `WorkUnitTransitioned` に欄を足す（全 unit の共通の event に repair だけの欄を足す）。
   replay の作る時点は、writer が `RepairScheduled` より先に積む `pending → ready` に合わせ、id が初めて出る event にした（event の順を
   変えない）。
5. 新しい状態・分岐・fallback・port: 欄 `unit`（`Option`。planner の repair と欄を足す前の event は `None`）と、replay の「欄があり同じ key の
   行が無ければ作る」の分岐。fallback・新旧の切替は無い。欄の無い旧い event の行は作らない（付記 4.）。
6. 撤去対象: 試験の `assert_replay_is_clean_but_repair` と、`replan_repair_tests.rs` の repair の presence を許す assert・doc。
   ADR-0079 の「replay は repair の行を作らない」の 2 か所には、付記で解いたことの注記を足した（歴史の記録として本文は残す）。
7. 不変条件と試験: 計画を持つ task で daemon が repair を足した後と、repair の run が終わった後の replay が DB と一致する（下の試験）。既存の
   replay の試験は通る（「## 証拠」の test-affected）。

## 変更（commit の件名）

- `replay-repair-rows: 直す前に落ちる試験（review・配送・統合の repair の行の replay）` — 試験だけの commit（本体は変えない）。
- `replay-repair-rows: RepairScheduled.unit から daemon の足した repair の行を replay で作る` — 本体・schema・ADR。
- `replay-repair-rows: 進捗と architecture-map の replay の行`
- `replay-repair-rows: RepairScheduled を 1 つの関数で作り、RepairUnit を execution_plan に置き、replay の追加を helper に出す` —
  test-affected の repo health（`scripts/dev/check-health.sh`）が落ちたので直した（振る舞いは前の commit と同じ）。落ちた理由: `RepairUnit` を
  `task_core::execution` に置いたため既存の module の循環の内部に `execution -> execution_plan` が増えた（`deps.cycle` new）。閾値を超えている
  `task-dispatch` の `dispatcher`（module の行 32044 → 32045）・`task_ops::execution::plan_replan`（516 → 518）・
  `task_ops::replay::rebuild_work_units_and_runs`（367 → 403）の行が増えた（`size.responsibility-growth` worsened）。直した後は
  `repo-health: verdict=pass … new=0 worsened=0`。replay の追加は `DaemonRepairs`（行を作る）に、既存の統合 WU の repair の依存の足し方は
  `depend_on_repair` に出した（同じ規則のまま関数に移しただけ）。
- `replay-repair-rows: 試験の doc から旧い helper の名を消し、ADR と進捗を RepairUnit の置き場所に合わせる`
- `replay-repair-rows: 進捗に提出時の検査の結果を書く`
- `replay-repair-rows: 配送の repair の replan の試験も RepairScheduled{origin: delivery} を積み、replay の例外を外す` — 2 回目の試行。
- `replay-repair-rows: 進捗に 2 回目の試行の直しと提出時の検査を書く`

変えた file:

| file | 変更 |
|---|---|
| `crates/task-core/src/execution_plan/scheduling.rs` | `RepairUnit`（`plan_id`・`seq`・`spec`）と `RepairUnit::of` |
| `crates/task-core/src/model/events.rs` | `RepairScheduled.unit`（`serde(default, skip_serializing_if = "Option::is_none")`）と `Event::repair_scheduled` |
| `crates/task-dispatch/src/dispatcher/review_verdict.rs` | `apply_review_repair` は `Event::repair_scheduled` で作る |
| `crates/task-ops/src/execution/integration_repair.rs` | `integration_repair_build` は `Event::repair_scheduled` で作る |
| `crates/celeris/src/delivery.rs` | `make_repair` が `Event::repair_scheduled(…, Delivery)` を積む |
| `crates/task-ops/src/execution.rs` | planner の repair も `Event::repair_scheduled`（`unit` は `None`） |
| `crates/task-ops/src/replay.rs` | `DaemonRepairs` が `RepairScheduled.unit` から行を作る。統合 WU の repair の依存は `depend_on_repair` に移した |
| `docs/api/v1/event.schema.json`・`docs/api/v1/api-v1.schema.json`・`web/api/generated/{schema.json,types.ts}` | 生成物（`UPDATE_SCHEMA=1`、`node web/scripts/gen-types.mjs`） |
| `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_writers.rs` | `assert_replay_is_clean_but_repair` を消し、2 件を `assert_replay_is_clean` に |
| `crates/task-ops/src/execution/replan_repair_tests.rs` | (c) の replay の例外を外す |
| `crates/task-ops/src/execution/tests.rs` | `replan_after_a_done_delivery_repair_unit_without_a_phase_is_adopted` が `RepairScheduled{origin: delivery, unit}` を積み、replay の例外を外す（2 回目の試行） |
| `crates/task-dispatch/src/dispatcher/tests/replay_repair_rows.rs`（新規）・`tests/mod.rs` | review・段の統合の repair を run まで通す試験 |
| `crates/celeris/src/delivery/tests.rs` | 計画を持つ task の配送の局所修復の試験 |
| `crates/task-core/src/execution_metrics/tests.rs`・`crates/task-dispatch/src/health_review/limits_tests.rs`・`crates/task-ops/src/replay/tests.rs` | struct literal に `unit: None` |
| `agent-docs/adr/0074-…quota.md`・`agent-docs/adr/0079-recursive-task-decomposition.md`・`docs/architecture-map.md` | 付記と注記、replay の行 |

## 試験（守る不変条件と、既存の試験で検出できなかった理由）

| 経路 | 試験 | 不変条件 | 既存で検出できなかった理由 |
|---|---|---|---|
| review | `needed_before_hold_review_repair`（task-dispatch） | 待ちのある repair-1 の止めと解放の後、replay が例外なしに DB と一致 | 例外 `assert_replay_is_clean_but_repair` が repair の presence を許していた |
| review | `replay_rebuilds_the_review_repair_row_and_its_run`（task-dispatch、新規） | 計画 v1 の task の review の repair を run まで走らせた後、repair の行（id・kind・done・`runs` 1・`last_run_id`）と run の行（`work_unit_id`）を含め replay が DB と一致 | review の repair の e2e の試験は replay を見ない |
| 配送 | `replay_rebuilds_the_delivery_repair_row_of_a_planned_task`（celeris、新規） | 計画を持つ task の配送の局所修復の直後と repair-1 の done の後、replay（task・work unit・run・計画・決定）が DB と一致 | 配送の試験は計画を持たない task だけ（repair の行は版 v1 にある） |
| 段の統合 | `needed_before_hold_integration_repair`（task-dispatch） | review と同じ | review と同じ |
| 段の統合 | `replay_rebuilds_the_integration_repair_row_and_its_run`（task-dispatch、新規） | v2 の統合後の検査の repair を run まで走らせた後、repair の行（段・依存・`runs`・`last_run_id`）を含め replay（task・work unit・計画・決定）が DB と一致 | 統合の repair の e2e の試験は replay を見ない |
| 段の統合 | `needed_before_hold_race_replan_integration_repair`（task-ops） | replan の読みと書きの間に足した repair の行も replay が DB と一致 | 同じ例外を inline の assert で許していた |
| 配送 | `replan_after_a_done_delivery_repair_unit_without_a_phase_is_adopted`（task-ops） | done の配送の repair-2 を書かない planner・人の replan の後も、repair-2 の行を含め replay が DB と一致 | 試験が `RepairScheduled{origin: delivery}` を積まず、repair-2 の presence の差を inline の assert で許していた |

ADR-0120 の統合の repair（`try_integration_repair`）は review と同じ `apply_review_repair` を通る。既存の試験（`target_sync.rs`）は計画を
持たない task で、暗黙の unit main の差（「## 未解決」）があるため replay の一致の試験を足していない。

## 直す前の失敗と直した後の通過

同じ command（6 件の filter）:

```
cargo nextest run [--status-level pass] -p task-dispatch -p task-ops -p celeris --no-fail-fast -E 'test(=dispatcher::tests::tree_decisions::needed_before_hold_writers::needed_before_hold_review_repair) | test(=dispatcher::tests::tree_decisions::needed_before_hold_writers::needed_before_hold_integration_repair) | test(/replay_rebuilds_the_/) | test(/needed_before_hold_race_replan_integration_repair/)'
```

1. 直す前の commit（`replay-repair-rows: 直す前に落ちる試験…`）で実行: exit 100、`6 tests run: 0 passed, 6 failed`。
2. 最終の試験の版を直す前の本体に当てて実行（統合の e2e 試験の形を 1. の後に変えたため。本体の 10 file を
   `git checkout $(git merge-base HEAD main) -- <file>` で戻して流し、`git checkout HEAD -- .` で戻した）: exit 100、
   `6 tests run: 0 passed, 6 failed`。要点:
   - `needed_before_hold_review_repair`: `[WorkUnitMismatch { key: "repair-1", field: "presence", replayed: "<missing>", stored: "present" }]`
   - `needed_before_hold_integration_repair`: `[WorkUnitMismatch { key: "repair-s1-1", field: "presence", replayed: "<missing>", stored: "present" }]`
   - `replay_rebuilds_the_delivery_repair_row_of_a_planned_task`: `[WorkUnitMismatch { key: "repair-1", field: "presence", replayed: "<missing>", stored: "present" }]`
   - `needed_before_hold_race_replan_integration_repair`: `(c) replay work unit diffs: … replay work unit diffs=[("repair-s1-1", "presence", "<missing>", "present")]`
   - `replay_rebuilds_the_review_repair_row_and_its_run`: `replay builds the repair row repair-1: [WorkUnitRow { … key: "a", … }]`（行が a だけ）
   - `replay_rebuilds_the_integration_repair_row_and_its_run`: `replay builds the repair row repair-build-1: [WorkUnitRow { … key: "a", … }]`
3. 提出時の HEAD で実行: exit 0、`6 tests run: 6 passed`（PASS: `needed_before_hold_race_replan_integration_repair`・
   `needed_before_hold_review_repair`・`replay_rebuilds_the_delivery_repair_row_of_a_planned_task`・`needed_before_hold_integration_repair`・
   `replay_rebuilds_the_review_repair_row_and_its_run`・`replay_rebuilds_the_integration_repair_row_and_its_run`）。

関係する既存の試験（filter `test(/replay/) | test(/needed_before_hold/) | test(/delivery::tests/) | test(/execution_metrics/) |
test(/repair/) | test(/schema/)`、task-ops・task-core・task-dispatch・celeris）: `312 tests run: 312 passed`。

## 2 回目の試行（review の差し戻し）

1 回目の review は、`crates/task-ops/src/execution/tests.rs` の `replan_after_a_done_delivery_repair_unit_without_a_phase_is_adopted` に
旧い挙動の例外が残っていると指摘した。doc は `delivery.rs` と同じ行・event を書くと言うが、配送の repair が新たに積む
`RepairScheduled{origin: delivery, unit}` を書かず、repair-2 の `presence` の差を「spec を運ぶ event が無い（ADR-0079 R7-12「残したもの」）」
として許していた。

直したこと（試験だけ。本体は変えていない）:

- repair-2 の行と同じ書き込みに、`delivery::make_repair` と同じ順で `WorkUnitTransitioned{pending → ready, "delivery_repair"}` と
  `Event::repair_scheduled(&repair, class.bucket(), RepairOrigin::Delivery)` を積む。class は `RepairClass::MergeBase`（main の移動で開き直す
  場面）にし、title・budget も `make_repair` と同じく `class.bucket()`・`class.budget()` から作る（旧い title の `other` は `RepairClass` に無い）。
- replay の検査を `wu_mm.is_empty()` にし、doc と注釈から「replay は作らない」の説明を消した。
- 他の試験に repair の行の `presence` の差を許す assert が無いことを `git grep -n '"presence"' -- crates` で確かめた（残るのは
  `replay/tests.rs` の索引を壊して `--apply` で戻す試験 2 件で、repair の例外ではない）。

この試験が直した挙動を検出すること: `crates/task-ops/src/replay.rs` だけを基準（`git merge-base HEAD main`）の内容に戻して
`cargo nextest run -p task-ops --no-fail-fast -E 'test(/replan_after_a_done_delivery_repair_unit_without_a_phase_is_adopted/)'` を流すと
exit 100、`1 test run: 0 passed, 1 failed`、`[WorkUnitMismatch { … key: "repair-2", field: "presence", replayed: "<missing>", stored: "present" }]`。
HEAD の `replay.rs` に戻すと exit 0、`1 test run: 1 passed`。

提出時の HEAD で、上の 6 件に `test(/replan_after_a_done_delivery_repair_unit_without_a_phase_is_adopted/)` を足した 7 件の filter は exit 0、
`7 tests run: 7 passed`。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

commit `replay-repair-rows: 配送の repair の replan の試験も RepairScheduled{origin: delivery} を積み、replay の例外を外す` の HEAD で実行した。
その後の commit はこの進捗 file だけを変える。

- 受け入れ 1: `test -z "$(git grep -n assert_replay_is_clean_but_repair -- crates)"` → exit 0。
- 受け入れ 3: `bash scripts/dev/test-affected.sh` → exit 0（約 20 分）。repo health `verdict=pass exit=0 … fail_grade=0 new=0 worsened=0`、
  web の型検査（`tsc -b`）と unit 試験 `Test Files 108 passed (108)`・`Tests 777 passed (777)`、`test-ts-verify: 20 passed, 0 failed`、
  nextest（celeris・celeris-campaign・celeris-credentiald・celeris-mcp・celeris-script・celerisctl・e2e・llm-proxy・routing-eval・task-api・
  task-core・task-dispatch・task-ops・task-worker）`9121 tests run: 9121 passed (21 slow), 35 skipped`。
- 受け入れ 3: `cargo clippy --workspace -- -D warnings` → exit 0。
- 受け入れ 3: `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → `progress-index --check: ok`。
- 1 回目の test-affected（commit `replay-repair-rows: 進捗と architecture-map の replay の行` の HEAD）は repo health で exit 1（試験の前に止まる）。
  理由と直し方は「## 変更」の 4 つ目。

## 本番を変えていないことと、触れていないもの

- 本番の DB・config・release・daemon には触れていない（in-memory の DB と一時 dir の試験だけ）。本番への移行は無い（欄は省略できる。欄の無い
  旧い event はそのまま読め、旧い repair の行は付記 4. のとおり replay の差に残る）。
- goal-loop の task（01M9297Q5X48W0KRTP7Q02MFMS とその子孫）と、その branch・決定・WU に触れていない。

## 未解決

- 欄を足す前に作られた repair の行（欄の無い `RepairScheduled`、または `RepairScheduled` の無い配送の repair）は replay が作れず、
  `replay --check` に `presence` の差として残る（付記 4.）。その task に `replay --apply` を使うと行が消える（この変更の前と同じ）。
- 計画を持たない task で `repair_unit_rows` が書く暗黙の unit main の差（replayed `ready`、stored `done`）は残る。celeris の
  `needed_before_hold_delivery_repair` は `assert_replay_is_clean_but_implicit_main` で終える。repair の行ではなく、replay の他の行の結果を変えない
  制約のため触れていない。
- 並列の WU（v2）の run の行は、repair に限らず replay で `work_unit_id` が空・`seq` が task の通し番号になる（WU の lease の `dispatch` の遷移が
  `WorkerStarted` より先に積まれる）。`replay_rebuilds_the_integration_repair_row_and_its_run` で確かめた run の差は 3 本（a・b・repair）とも
  `work_unit_id`（replayed `none`）と、b・repair の `seq`（replayed 2・3、stored 1）。基準からの差で、この task では変えていない（共有の
  `tree::assert_replay_is_clean` も run の差を見ない）。
- `execution_metrics::summarize` の `repairs_by_class` は、計画を持つ task の配送の repair も数えるようになる（付記 2.）。

## 提案

1. `replay --apply` は、events から作れない行（欄の無い旧い repair の行など）が DB にある task を書き直さず、差だけを報告する。
2. 暗黙の unit main（`repair_unit_rows` が計画を持たない task に書く `done` の行）を replay が `done` で作る（版 v1・出どころ `repair` の規則）。
   試験の `assert_replay_is_clean_but_implicit_main` を消せる。
3. 並列の WU の run の行の `work_unit_id`・`seq` を replay が DB と同じに作る（`dispatch` の遷移の後に来る `WorkerStarted` に結び付ける）。
