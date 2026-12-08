---
title: goal-loop human-ops-e2e ops-decision（試験 3: 決定の回答で needs_decisions の unit だけが動く）
tasks: [01M985PAAG1T5AJKKCJXK0KR4Y]
status: done
updated: 2026-12-08
---
# goal-loop human-ops-e2e ops-decision（WorkUnit ops-decision）

完了日: 2026-12-08

## 結論
- WorkUnit の受け入れ条件 0・1 を満たす。`goal_loop_human_ops_e2e_decision_answer_releases_only_waiting_unit` を足し、
  `CELERIS_SCRIPT_REQUIRE_BUNDLE=1` で SKIP なしで通る。試験 1・2 と `project_controller_e2e` の 13 件も通る（計 16 件 pass・
  0 skipped）。
- 製品の不具合で試験が止まる所は無かった。製品のコードは変えていない（変更は試験 file と `support/human_ops.rs` だけ）。

## 守る不変条件
- 人が Web と同じ `POST /api/v1/decisions/{id}/answer`（人の token `human:web`）で計画の決定 d1 に答えると、d1 を
  `needs_decisions` に持つ unit a だけが `blocked(decision)` から戻り、次の `Dispatcher::tick` から走る。d2 を待つ unit b は
  止まったまま（run 0、`DecisionAnswered` は d1 の 1 件だけ）。決定を待たない unit c は計画の承認の後、d1 の回答の前に done に
  なる。再起動（`SqliteStore::open` と `build_dispatcher` の作り直し）の後も b は止まり、a は走り直さない。

## 既存の試験で検出できない理由
- `unanswered_decision_blocks_only_dependents_and_answers_flow_into_inputs`（task-dispatch の `dispatcher/tests/tree_decisions.rs`）は
  同じ規則を見るが、回答を `task_ops::decision::answer` の直呼びで入れ、計画の承認も `task_ops::plan_gate::plan_gate` の直呼びで
  入れる。人の token の経路（`require_admin`・`publish::check_before_sign`・回答と同じ tx の human_epoch の前進）と、本番の
  組み立て（`build_dispatcher`・config の `[execution]`・fake の harness の subprocess）を通らない。
- task-api の `tests/decisions.rs`（`answering_an_open_decision_resumes_and_records_the_event` など）は HTTP を通すが、dispatcher の
  tick と WU の run を通らない（回答の後に unit が実際に走ること、他の unit が走らないことを見ない）。

## 試験の手順（`crates/celeris/tests/goal_loop_human_ops_e2e.rs`）
- 世界: `HumanOpsWorld::start_with` に `[execution] gate = "on"` と `[execution.tree] enabled = true` を足す（task-dispatch の
  `tree_dispatcher` と同じ設定）。依頼文に Outcome の block を置かない（controller は root を起こさない）。
- 計画: 案件の compound の root（人の明示の compound）を試験が置き、その作業場所に `plan.json`（`celeris.execution-plan/3`、
  段階 s1 に leaf a・b・c、決定 d1 は `needed_before: ["a"]`、d2 は `needed_before: ["b"]`）を置く。planner の run は worker の stub
  （fake の harness の sh）が `plan.json` を `artifacts_dir/execution-plan.json` に写し、検証・採用・決定の要求・unit の停止は本物の
  dispatcher が行う（作り方は `tree_decisions.rs` の `with_decisions`・`leaf`・`v3_plan` に合わせた）。
- 手順と確かめること:
  1. `settle`（本物の `Dispatcher::tick` を落ち着くまで回す。`tree_decisions.rs` の `run_until_quiet` と同じ判定）。d1・d2 は
     `Open`・`origin = Planner`、a・b は `blocked(decision)`・run 0、c は計画の承認待ちで run 0。
  2. 人が `POST /api/v1/tasks/{root}/execution/plan-gate`（`approve`）で計画を承認 → `settle`。c は done（run 1）、a・b は止まった
     まま、root は `Ready`。
  3. 人が d1 に `POST /api/v1/decisions/{id}/answer`（`manual`）で答える。応答は `effect = resume`・`resumed = ["a"]`。回答だけでは
     a は走らない（run 0）。
  4. `settle`。a は done（run 1）、b は `blocked(decision)`・run 0、d1 は `Answered`、d2 は `Open`、root は `Ready`。
  5. events: `DecisionAnswered` は d1 の 1 件だけで `by = human:web`。c の done の遷移の seq は回答より前、a の running の遷移は
     すべて回答より後、b の running の遷移は無い。
  6. `restart` → `settle`。a は run 1 のまま、b は止まったまま、d2 は `Open`。

## `support/human_ops.rs` に足したもの
- `HumanOpsWorld::start_with(test, request, extra_toml, before_enable)`: config の末尾に節を足す。`start` はこれを空の節で呼ぶ
  （試験 1・2 の config は変わらない）。
- `HumanOpsWorld::dispatch()`: 本物の `Dispatcher::tick` を 1 回回す（仮想時刻は進めない）。
- `WORKER_STUB`（fake の harness の command）: 以前の stub と同じく `done` を返す。加えて、planner の run（stdin の要求に
  `execution_planner` がある）では cwd の `plan.json` を `execution-plan.json` に写し、それ以外の run では `result.json`
  （`summary` だけ）を書く。試験 1・2 と `project_controller_e2e` は worker の run を起こさないので挙動は変わらない。
- file 冒頭の `#![allow(dead_code)]` があるので、helper を使わない試験 target（`project_controller_e2e`）でも警告は出ない
  （clippy の結果で確認）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p celeris --test goal_loop_human_ops_e2e --test project_controller_e2e`:
  exit 0、16 tests run: 16 passed, 0 skipped（試験 3 は約 6.5 秒）。
- `cargo clippy -p celeris --test goal_loop_human_ops_e2e --test project_controller_e2e -- -D warnings`: exit 0。
- `cargo clippy --workspace -- -D warnings`: exit 0。
- `cargo fmt --all -- --check`: exit 0。
- `CELERIS_SCRIPT_REQUIRE_BUNDLE=1 bash scripts/dev/test-affected.sh`（対象 crate は celeris・celerisctl）: exit 0、983 tests run:
  983 passed, 2 skipped（`#[ignore]` の `long_run_soak_lease_holder`・`prod_copy_tick_steps`）、script bundle の SKIP 0 件。
- 前提: `control-ts/node_modules` が無かったので `pnpm install --offline --frozen-lockfile`（control-ts）を先に流した（exit 0）。
  入れる前は `CELERIS_SCRIPT_REQUIRE_BUNDLE=1` で bundle の組み立てが失敗した（SKIP ではなく失敗になることも確かめた）。

## 未解決事項
- 無し。

## 提案
- 無し。
