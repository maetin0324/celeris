---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: fix-port
status: done
completed: 2026-12-10
---
# WU fix-port: 判定の口を store の書き込みの transaction に置き、recover_work_unit に当てる

基準は `$CELERIS_WU_BASE`。ADR-0079 付記（2026-12-10）に従う。

## 直し方と理由

- store（`crates/task-core/src/store/execution/judged.rs`）に判定の口を置いた。`Judge` = `&dyn Fn(&JudgeContext, WorkUnitRow, Vec<Event>) -> (WorkUnitRow, Vec<Event>)`
  （`instance_register_if` の `admit` と同じ形）。`JudgeContext` は writer の IMMEDIATE transaction の中で読んだ節点の決定の行と events。store は決定を解釈しない。
  store は task-ops を呼べない（依存は task-ops → task-core の一方向）ので、規則は呼び出し側が口として渡す。
- 規則は `task_ops::decision::hold::judge_hold` だけにある（`held_by_decisions` と `hold_row`。`after_answer` と同じ規則を `ready`・`needs_continuation` の leaf の書き込みに一般化）。
- `SqliteStore::recover_work_unit` は口を受ける。CAS の UPDATE と lease（`leases.rs`・`ownerless_runs.rs`）は変えない。UPDATE の後に行を読み直し、口に通して、
  行が変わったら書き直し、回収の遷移と止めの遷移を同じ transaction で追記する。CAS が外れたら口を呼ばない。
- 他の writer が使う `SqliteStore::work_unit_write_judged`（行の insert/update と event を書き、同じ transaction で口を当てる）を置いた。fix-credential・fix-repair が使う。
- `Dispatcher::reconcile_running_work_unit`（`phase_integration.rs`）が `judge_hold` を渡す。
- 新しい状態・分岐・fallback・新旧切替は無い。dispatch の前の止め直し（`rehold_ready`・`ready_holds`）の撤去は後の unit（remove-rehold）。

## 試験

- 新しい file `crates/task-core/src/store/judged_write_tests.rs`（`judged_write_`）: transaction の前に commit された決定を口が読む／回収の遷移の直後に止めの遷移が同じ commit で並ぶ／止めが無ければ writer の行のまま／古い回収（CAS 外れ）は口を呼ばない／`work_unit_write_judged` が行と event に口を当てる。
  既存の試験は口を持たない書き込みだけで、決定を読んで行を書き換える経路を検出できなかった。
- `needed_before_hold_reclaimed_run` は本文を変えずに通る（repro-writers の試験。直す前は「止めの遷移が無い」で落ちていた）。

## 通過の出力（作業ツリーの HEAD + 未 commit の変更。最後の同期の前）

- `cargo nextest run -p task-core -E 'test(/judged_write_|last_checkpoint_run_/)'` → 15 passed（exit 0）
- `cargo nextest run -p task-dispatch -p task-ops -E 'test(/needed_before_hold_|orphan_work_units|wu_cp_|decision/)'` → 148 passed、4 failed。落ちたのは他の WU が直す
  `needed_before_hold_credential_resume`・`needed_before_hold_race_credential_resume`・`needed_before_hold_review_repair`・`needed_before_hold_integration_repair` だけ。
- `cargo nextest run -p task-core -p task-ops -p task-dispatch --no-fail-fast` → 4328 件中 4324 passed、同じ 4 件が failed。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。

## 未解決・注意

- `bash scripts/dev/test-affected.sh` は repo-health の `size.responsibility-growth`（`SqliteStore` の method 数 514→515、`task-dispatch/dispatcher` の本体の行 +1）が既存の閾値超えの悪化として fail し、exit 1。`deps.cycle` の新しい組
  （`store -> tree`）は `root_id` を task の `tree` から直接導いて避けた。size の悪化は判定の口の公開 method（目的の (4)）に由来し、後の remove-rehold の削除で減る。試験は上のとおり直接流した。
- `hold.rs` の module doc の止め直しの説明は remove-rehold で消す（この WU では触らない）。
