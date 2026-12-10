---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: fix-port
status: done
completed: 2026-12-10
---
# WU fix-port: 判定の口を store の書き込みの transaction に置き、recover_work_unit に当てる

基準は `$CELERIS_WU_BASE`（この WU の base）。ADR-0079 付記（2026-12-10）に従う。

## 直し方と理由

- 判定の口（`crates/task-core/src/store/execution/judged.rs`）: `Judge` = `&dyn Fn(&JudgeContext, WorkUnitRow, Vec<Event>) -> (WorkUnitRow, Vec<Event>)`
  （`instance_register_if` の `admit` と同じ形）。`JudgeContext` は writer の IMMEDIATE transaction の中で store が読んだ節点の決定の行
  （木の root の決定のうち `task_id` が節点のもの。`hold::held_unit_ids` と同じ選び方）と、writer が追記する前の節点の events。
  store は決定を解釈しない。store は task-ops を呼べない（依存は task-ops → task-core の一方向）ので、規則は呼び出し側が口として渡す。
- 判定つきの書き込み（公開の関数）: `task_core::store::work_units_apply_judged_tx(tx, task_id, inserted, updated, events, judge)`。
  `SqliteStore::work_units_apply` と同じ引数に口を足した形で、足す行・書き換える行を 1 行ずつ口に通し、返った行と event を
  `work_units_apply` と同じ順で書く。他の crate の writer（fix-credential の `requeue_work_unit`、fix-repair の統合の repair など）は
  `SqliteStore::write_tx` の中で呼び、store の writer（`review_repair_apply`・`delivery_repair_apply`）は自分の transaction の中で呼ぶ。
  insert と update を 1 回で書けるので、統合の repair（repair の行の insert と統合 WU の update）にもそのまま使える。
- 規則は `task_ops::decision::hold::judge_hold` だけにある（`held_by_decisions` と `hold_row`。`after_answer` の形を、`ready`・
  `needs_continuation` の leaf の書き込みに一般化。integrate・task の unit は止めない）。
- `SqliteStore::recover_work_unit` は口を受ける。CAS の UPDATE と lease（`leases.rs`・`ownerless_runs.rs`）は変えない。UPDATE の後に
  同じ transaction で行を読み直し、回収の遷移の event と一緒に `work_units_apply_judged_tx` に通す（待ちのある unit は回収の遷移の直後に
  止めの遷移が積まれ、`blocked(decision)` で commit される）。CAS が外れたら口を呼ばない。
- `Dispatcher::reconcile_running_work_unit`（`phase_integration.rs`）が `judge_hold` を渡す。
- 新しい task・WU の状態、分岐、fallback、新旧切替は無い。dispatch の前の止め直し（`rehold_ready`・`ready_holds`）の撤去は後の unit（remove-rehold）。

### repo health に合わせた形（前の run の不合格の原因と直し方）

前の run は check の 2 件で落ちた。
1. 範囲 check: `crates/task-core/src/lib.rs` に re-export を足していた。lib.rs は base に戻し、`task_core::store::{Judge, JudgeContext, work_units_apply_judged_tx}` の path で使う。
2. `celeris:repo-health/1` の `size.responsibility-growth` worsened 3 件: `SqliteStore` の method 514→515（公開の書き込みを method にしていた）、
   store module の本体の行 16890→16974、dispatcher module の本体の行 32165→32166（呼び出しが rustfmt で 2 行になった）。
   - 公開の書き込みは `SqliteStore` の method にせず、`write_tx` の中で呼ぶ関数にした（前例は `task_core::chat::attachments::attachment_provenance`）。
   - store の中の同じ読み方・書き方を 1 つの関数に寄せ、足した分を相殺した（挙動は同じ）:
     `events_tx`（`events_for`・`tasks_with_events` と口の材料）、`decisions_tx`（`decisions_list` と口の材料）、
     `select_runs`（`run_index_get`・`runs_for_task`・`runs_running`・`runs_for_work_unit`）、`apply_rows_tx`（`work_units_apply` と判定つきの書き込み）。
   - `phase_integration.rs` の呼び出しは `SqliteStore::recover_work_unit(&self.store, …, &judge_hold)` の 1 行にした。
   - 途中で出た `deps.cycle`（`store -> tree` の新しい組）は、root を `task.tree.root_id` から直接読んで避けた。
   - 口の中身の名前を `judge` にすると `dup.public-surface`（`fn judge` が 3 module）が出るので、`judge_hold` のままにした。

## 試験

- 新しい file `crates/task-core/src/store/judged_write_tests.rs`（名前は `judged_write_`）。守る不変条件: writer の IMMEDIATE transaction の中で
  store が読んだ決定・events を口に渡し、口が返した行・event を同じ transaction で書く。
  - `judged_write_recover_holds_in_the_same_transaction`: transaction の前に commit された決定を口が読み、回収の遷移（running→ready）の直後に
    止めの遷移（ready→blocked）が同じ commit で並び、行は `blocked(decision)`・lease 無し。
  - `judged_write_recover_without_a_hold_writes_the_writers_row`: 待ちが無ければ writer の行（ready）と遷移 1 件のまま。
  - `judged_write_stale_recover_does_not_call_the_judge`: CAS が外れた回収は口を呼ばず何も書かない。
  - `judged_write_update_applies_the_judge_to_the_row_and_events`: `work_units_apply_judged_tx` が書き換える行と event に口を当てる。
  既存の試験は口を持たない書き込みだけで、決定を読んで行を書き換える経路を検出できなかった。
- 既存の試験の呼び出しの直し: `checkpoint_window_tests.rs`（口は行と event をそのまま返す）、`orphan_work_units.rs`（`judge_hold` を渡す）。期待値は変えていない。
- `needed_before_hold_reclaimed_run`（repro-writers の試験）は本文を変えずに通る。

## 通過の出力（作業ツリー、Run #3 で実行）

- `cargo nextest run -p task-core -p task-ops --no-fail-fast` → 2230 tests run: 2230 passed, 1 skipped（exit 0）。
- `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(needed_before_hold_) | test(orphan_work_units) | test(wu_cp_)'` →
  45 tests run: 41 passed, 4 failed（exit 100）。`needed_before_hold_reclaimed_run` 1 件・`orphan_work_units` 9 件・`wu_cp_` 8 件・`needed_before_hold.rs` の既存 23 件は passed。
  落ちた 4 件は他の WU が直す writer の再現の試験だけ: `needed_before_hold_credential_resume`・`needed_before_hold_race_credential_resume`（fix-credential）、
  `needed_before_hold_review_repair`・`needed_before_hold_integration_repair`（fix-repair）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（verdict=pass、new 0・worsened 0）。store module の本体の行 16890→16889、
  `SqliteStore` の method 514→514、dispatcher module の本体の行 32165→32165。
- 範囲 check（計画の command）→ exit 0。

## 未解決・注意

- `bash scripts/dev/test-affected.sh` は流していない。上の 4 件（と celeris crate の `needed_before_hold_delivery_repair`）は fix-credential・fix-repair が直すまで落ちる。統合（integrate-writers）で同じ段に取り込む。
- `hold.rs` の module doc の止め直しの説明と `rehold_ready`・`ready_holds` は remove-rehold で消す（この WU では触らない）。
