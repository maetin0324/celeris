---
title: 行の無い案件を指す task 1 件で dispatcher の tick 全体を Err にしない（D5.3 の task 単位の扱い・1 本目 dispatch-skip-core）
tasks: [01M929K5321Z84YKKXJH3Y7JYR]
status: running
updated: 2026-12-05
---
# 行の無い案件を指す task 1 件で dispatcher の tick 全体を Err にしない

WorkUnit dispatch-skip-core（1 本目）の記録。final review・設計 review の起動口の見送り（gate-paths）と統合後の仕上げは後続の WorkUnit。

## 直す前の失敗

試験 `crates/task-dispatch/src/dispatcher/tests/dispatch_project_row_missing.rs` を直す前の code で流した
（`cargo nextest run -p task-dispatch --lib -E 'test(dispatch_project_row_missing_)'` → exit 100、2 tests run: 0 passed, 2 failed）。

```
thread 'dispatcher::tests::dispatch_project_row_missing::dispatch_project_row_missing_skips_only_that_task' panicked at crates/task-dispatch/src/dispatcher/tests/dispatch_project_row_missing.rs:67:25:
one task with a missing project row must not fail the tick: Store(Invalid("project 01M92AV3ZMV3FF0SHEJ6HT4RVJ of task 01M92AV3ZMN1TN15R4DBHTZX8A is not in the store; the run's Project.request cannot be read"))

thread 'dispatcher::tests::dispatch_project_row_missing::dispatch_project_row_missing_store_failure_fails_the_tick' panicked at crates/task-dispatch/src/dispatcher/tests/dispatch_project_row_missing.rs:109:5:
assertion `left == right` failed
  left: Running
 right: Ready
```

- 1 件目: 行の無い案件を指す task 1 件で tick 全体が `Err` になり、同じ tick の普通の task も dispatch されない。
- 2 件目: store の失敗（`projects.request` の列が無い）で tick は `Err` になるが、その時点で task は既に Running だった。`run_extras` が
  lease と `WorkerStarted` の後に呼ばれるためで、直す前は行の無い task も lease・`WorkerStarted` を持ったまま tick が落ちていた。
- `tasks.project_id` に外部キーは無く（migration 0006）、store は `foreign_keys` を変えないので、行の無い案件を指す task は `insert` で置いた。
  `DROP TABLE projects` は毎 tick の `ready_tasks`（止めている案件を引く）も落とすので、store の失敗には列の名前の変更を使った。

## 変更
- `dispatch-skip-core: 行の無い案件を指す task だけを admit の案件の行の gate で見送り、tick 全体を Err にしない`
  - `prompt_ancestors.rs`: `chain_lineage` は `Result<Option<TaskLineageContext>, StoreError>`（行が無ければ `Ok(None)`、store の失敗だけ `Err`）。
    `chain_project`（列で最初に案件を持つ task）、`lineage_fact`（admit の fact。行が無ければ task id・案件 id を `tracing::warn!`）、
    `review_lineage`（review の起動口が `None` を今までと同じ `Err` に写す）を置き、`lineage`・`project_request` を消した。
  - `dispatch_admission.rs`: eligible の後・disk の critical の前に `AdmissionFact::ProjectRow` を求め、`AdmissionInput.project_row` が false なら
    `AdmissionStop::ProjectRowMissing` で止める（2 本目以降も）。module の doc の順の一覧と飛ばさない gate の一覧を直した。
  - `dispatch_run.rs`（`dispatch_one`）: lineage を fact として集めて値で持ち（作業場所の dir と同じ let-else で起動の前に取り出す）、
    `run_extras` に渡す。見送りは `Quiet` と同じく何もせず `Ok(false)`（warn は `lineage_fact` が出す）。
  - `run_context.rs`（`run_extras`）: 受けた lineage に子の要約を足すだけで、祖先と案件を読み直さない。
  - `review_spawn.rs`・`health_review/design_gate.rs`: `review_lineage` で `None` を今までと同じ `Err` に写す最小の変更だけ。
  - 試験: `dispatcher/tests/dispatch_project_row_missing.rs`（2 件）、`dispatch_admission/tests.rs` の `dispatch_project_row_missing_admit_*`（3 件）と
    既存の順の試験 2 件の一覧に `ProjectRow` を足した。`run_extras` を呼ぶ既存の試験は `run_extras_reading_lineage`（tests/mod.rs）に替えた。
  - ADR 2026-11-21-strategy-evidence-contract に「## 付記（2026-12-05、D5.3 の task 単位の扱い）」、ADR 2026-11-14-dispatch-admission-order に
    「## 付記（2026-12-05、案件の行の gate）」、`docs/architecture-map.md` の「run を起こすかの判断」の行の gate の一覧に案件の行を足した。

## 設計の判断（design_gate.rs は review-gate の高 risk class）
- run を起こさない境界は変えていない。行の無い task は今までどおり run を起こさず、変えたのは「tick 全体の Err」→「その task だけを ready のまま見送る」。
  見送りの記録は `tracing::warn!` だけで、新しい型・状態・event の種類・`TaskWait`・表・config の欄は足していない（足したのは既存の enum の variant 2 つと
  `AdmissionInput` の欄 1 つ）。
- `design_gate.rs` は `prompt_ancestors::lineage` を消したことに合わせ、`review_lineage(&self.store, &chain_to_root(&self.store, task)?)?` に替えただけで、
  挙動（行が無ければ `Err`、run を起こさない）は変えていない。見送りに替えるのは gate-paths。
- repo health の `size.responsibility-growth`（`dispatch_one` 1011 行・`run_extras` 415 行・dispatcher module の 32191 行が base の値）を増やさないため、
  warn を `lineage_fact` に置き、`run_extras` は子の要約を受けた lineage に直接 push する形にし、`dispatch_one` の冒頭の注釈を doc に移した。

## 直した後（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo nextest run -p task-dispatch --lib -E 'test(dispatch_project_row_missing_)'` → exit 0、5 tests run: 5 passed
  （`dispatch_project_row_missing_skips_only_that_task`・`dispatch_project_row_missing_store_failure_fails_the_tick`・
  `dispatch_project_row_missing_admit_eligible_wins`・`dispatch_project_row_missing_admit_stops_before_disk_critical`・
  `dispatch_project_row_missing_admit_second_unit_also_asks`）
- store の失敗の試験は、案件を持つ task が無ければ同じ壊れた store で tick が `Ok`、案件を持つ task を足すと `no such column: p.request` の `Err` で、
  その task は Ready のまま `WorkerStarted` 0 件（lease の前で落ちる）。
- `bash scripts/dev/test-affected.sh` → exit 0（repo-health verdict=pass new=0 worsened=0、4043 tests run: 4043 passed, 11 skipped）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/check-adr-numbers.sh` → ok、`sh scripts/dev/check-doc-links.sh` → ok

## 未解決
- final review（`review_human_inputs`）・設計 review（`design_gate.rs`）・親の途中評価の起動口は、行の無い task で今までどおり `Err` を返す（後続の WorkUnit gate-paths）。

## 提案
