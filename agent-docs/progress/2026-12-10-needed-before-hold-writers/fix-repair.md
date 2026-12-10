---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: fix-repair
status: done
completed: 2026-12-10
---
# WU fix-repair: review・配送・統合の repair の行に、書く transaction の中で止めを積む

基準は `$CELERIS_WU_BASE`（この WU の base。fix-port の成果を含む）。ADR-0079 付記（2026-12-10）の 3. の表の 3・4・5 を直す。
口（`task_core::store::Judge`・`work_units_apply_judged_tx`）と規則（`task_ops::decision::hold::judge_hold`）は fix-port のものを使い、
`hold.rs`・`judged.rs`・`task_dispatch::review::repair_unit_rows` は変えていない。

## 実装前 brief

1. 根本原因: repair の WU を足す 3 つの writer（store の `review_repair_apply`・`delivery_repair_apply`、`Dispatcher::add_integration_repair`）は
   決定を読まずに repair の行を `ready` で commit していた。待ちのある repair の WU は、次の dispatch の前の止め直し（`hold::ready_holds`）までは
   `ready` として DB・GUI に見えた（付記 2026-12-09 10.）。
2. 責務 owner: 書き込みの transaction を持つ store の `SqliteStore::repair_apply`（review・配送の 2 つの入口の共通の本体）と、
   統合の repair の書き込み `Dispatcher::add_integration_repair`。規則の owner は `task_ops::decision::hold`（変えない）。
3. 既存の再利用先: fix-port の `work_units_apply_judged_tx`（行を 1 行ずつ口に通し、返った行と event を同じ transaction で書く）と
   `judge_hold`。統合の repair の insert（repair の行）と update（統合 WU）は `work_units_apply` と同じ引数のまま 1 回で書ける。
4. 選択肢: (a) store の writer が口を受け、通常の遷移を書いた後に同じ transaction で口を呼ぶ（採用。付記の 2. の案 A）。
   (b) `repair_unit_rows` に規則を写す（不採用。二重実装で、objective が禁じる）。(c) 止め直しに任せる（不採用。付記の 4. の案 D）。
5. 新しい状態・分岐・fallback・port: 足す port は `review_repair_apply`・`delivery_repair_apply`・`repair_apply` の口の引数
   （`Judge<'_>`。`Option` にしない。crate の中の API）だけ。新しい状態・分岐・fallback は無い。
6. 撤去対象: `add_integration_repair` の口を持たない `work_units_apply` の呼び出し。口を持たない repair の writer は残していない。
   dispatch の前の止め直しの撤去は remove-rehold（この WU では触らない）。
7. 不変条件: 他の unit の open の決定に指された repair の WU は、writer の commit の直後に `ready` で記録されず、通常の遷移の後に
   同じ transaction で止めの遷移（`from` は `ready`、理由 `decision`）が積まれて `blocked(decision)` になる。答えると `ready` に戻る。
   試験は repro-writers の `needed_before_hold_review_repair`・`needed_before_hold_integration_repair` と repro-delivery の
   `needed_before_hold_delivery_repair`（本文は変えていない）。

## 直し方と理由

- `crates/task-core/src/store/execution/repair.rs`: `repair_apply` が口 `judge` を受ける。IMMEDIATE transaction の中で
  計画の版（atomic な task）を書き、`apply_transition_tx` で task の遷移（`ReviewRepair`・`Reopen`）と通常の遷移（`extra_events`。
  repair の WU の `pending` → `ready`、atomic な task では `ExecutionPlanned` v1）を書いた後に、repair の行（atomic な task では
  `main`〈done〉も）を `work_units_apply_judged_tx` に通して書く。待ちのある repair の WU は止めの遷移が通常の遷移の後ろに積まれ、
  `blocked(decision)` で commit される。`review_repair_apply`・`delivery_repair_apply` は口を受けて `repair_apply` に渡す。
  - 理由（順序）: objective の「repair の行の通常の遷移（ready）を書いた後に同じ transaction で口を呼ぶ」に従う。event の順は
    基準と同じ（task の遷移 → `extra_events`）で、止めの遷移だけが後ろに足される。行の insert は event の後になるが、同じ transaction の
    中なので commit の内容は変わらない（`apply_transition_tx` は `ReviewRepair`・`Reopen` で work_units を読まない）。
  - 理由（口が読む events）: 口が読む節点の events は、この writer が書いた版・遷移を含む。atomic な task の `ExecutionPlanned`（origin
    repair）を含めて判定するので、`replan` と答えた決定の扱いが commit の後に解放（`release_rows`）が読む状態と同じになる（含めずに
    止めると、commit の後はその決定が止めていない扱いになり、止めた行を起こす者がいなくなる）。基準の止め直しも commit の後の events で
    判定していたので、規則の意味は変わらない。
- `crates/task-dispatch/src/dispatcher/review_verdict.rs`（`apply_review_repair`）: `review_repair_apply` に `judge_hold` を渡す。
  統合の merge の repair（`IntegrationRepairInput` のある経路）も同じ関数を通るので、同じく書く時点で止まる。
- `crates/celeris/src/delivery.rs`（`make_repair`）: `delivery_repair_apply` に `judge_hold` を渡す。
- `crates/task-dispatch/src/dispatcher/phase_integration.rs`（`add_integration_repair`）: `self.store.work_units_apply(…)` を
  `self.store.write_tx(|tx| work_units_apply_judged_tx(tx, task.id, [repair の行], [統合 WU の行], events, &judge_hold))` に替えた。
  統合 WU（`pending`、kind integrate）は口が止めない。repair の行の止めの遷移は `RepairScheduled` の後ろに積まれる。task の
  `Continue{advance}` は基準どおり別の書き込み（変えていない）。
- 既存の試験の呼び出しの直し（期待値は変えていない）: `crates/task-core/src/store/tests.rs` の 3 件（`review_repair_apply_*`・
  `delivery_repair_apply_*`。task-core の試験は task-ops を使えないので、口は行と event をそのまま返す）、
  `crates/task-dispatch/src/dispatcher/tests/planning_and_gate.rs` の 1 件（`judge_hold` を渡す）。
- 高 risk の class: store（`crates/task-core/src/store/execution/repair.rs`）。列・表・migration・event の種類は足していない。書くのは
  既存の `WorkUnitTransitioned`（理由 `decision`）と行だけ。lease・credential の class は変えていない。

## 直す前の失敗の出力（再現の unit の記録から）

- `needed_before_hold_review_repair`・`needed_before_hold_integration_repair`: `agent-docs/progress/2026-12-10-needed-before-hold-writers/repro-writers.md`
  の「直す前の失敗の出力」。どちらも exit 100 で、`left: [(Pending, Ready, "review_repair")]`（統合は `"integration_repair"`）、
  `right` は同じ遷移の後に `(Ready, Blocked, "decision")`。
- `needed_before_hold_delivery_repair`: `repro-delivery.md` の同じ節。exit 100 で、`left: ["planned v1 Repair [\"main\", \"repair-1\"]"]`、
  `right` はその後に `"repair-1 Ready -> Blocked (decision)"`。

## 直した後の通過の出力（作業ツリー、この run で実行）

- `cargo nextest run -p task-dispatch -p celeris --status-level pass -E 'test(needed_before_hold_review_repair) | test(needed_before_hold_integration_repair) | test(needed_before_hold_delivery_repair)'` → exit 0
  ```
  PASS [   0.312s] (1/3) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold_writers::needed_before_hold_integration_repair
  PASS [   0.314s] (2/3) celeris delivery::tests::needed_before_hold_delivery_repair
  PASS [   0.322s] (3/3) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold_writers::needed_before_hold_review_repair
  Summary [   0.340s] 3 tests run: 3 passed, 2877 skipped
  ```
- 試験の本文は変えていない: `git diff --stat "$CELERIS_WU_BASE" -- crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_writers.rs crates/celeris/src/delivery/tests.rs` → 出力なし。
- 既存の repair と delivery の試験: `cargo nextest run -p task-core -p task-dispatch -p celeris --no-fail-fast -E 'test(/repair|delivery/)'` →
  166 tests run: 166 passed（exit 0）。
- 3 つの crate の全体: `cargo nextest run -p task-core -p task-dispatch -p celeris --no-fail-fast` → 4432 tests run: 4430 passed, 2 failed, 2 skipped。
  落ちた 2 件は fix-credential が直す再現の試験だけ（`needed_before_hold_credential_resume`・`needed_before_hold_race_credential_resume`）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0（`cargo fmt --all` を当てた後）。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（verdict=pass、new 0・worsened 0）。

## 未解決・注意

- `bash scripts/dev/test-affected.sh` は流していない。fix-credential の再現の試験 2 件がこの branch では落ちる。統合（integrate-writers）で
  同じ段に取り込む。
- `hold.rs` の module doc と `ready_holds` の doc の「repair の行は止め直しに頼る」の説明は remove-rehold で消す（objective のとおり
  `hold.rs` は変えていない）。
