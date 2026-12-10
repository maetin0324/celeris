---
title: eval-wake — 親の途中評価の最終の記録で案件の controller を起こす wake（evaluation_recorded）を足す
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-10
completed: 2026-12-10
---
# eval-wake（WU）

完了日: 2026-12-10

基準は `$CELERIS_WU_BASE`（task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` の先端。WU reviewer-zero-usage の後）。
ADR: [2026-12-10-evaluation-record-wake](../../adr/2026-12-10-evaluation-record-wake.md)。

## 結論
- 途中評価の最終の記録（`parent-evaluation/<判断の id>.json` の `ArtifactProduced`、案件の root）が wake `evaluation_recorded` を 1 件作る。
  試行の記録・他の成果物・案件の無い task・root でない task は作らない。mode `off` には入らない。再配送で増えない。
- 実装の試験で、wake だけでは足りないことが分かった。wake は規則 1d の `pc/checkpoint/act` を起こすが、act（replan）は event を残さず
  phase を `waiting` にするので、9b の `pc/review-failed/strategy-next` が次の wake まで判定されない。ADR の D7 として、
  `pc/checkpoint/act` の判断（timer の無いもの）の記録の `next_wake_at` を 0 秒後にした（`ProjectDecision::next_wake_after`、
  `project_controller.rs`。tick の `project_wake.rs` が使う）。これで cron の wake なしで act → 試行 2 の
  root の起票まで進む（試験 `goal_loop_eval_wake_review_failed_pivot_without_cron_launches_attempt_2`）。D7 は objective に書かれていない
  追加の変更で、review で判断してほしい（下の『未解決』1）。
- `scripts/dev/long-horizon-pilot/`・control-ts・C11 の fixtures・approval-item5.json・評価器の prompt は変えていない。実 LLM は流していない。
  本番に触れていない。

## 実装前 brief
1. 根本原因: controller は wake か `next_wake_at` の期限でだけ tick する。`parent_evaluation::finish` → `write_record` が root に
   追記する最終の記録の `ArtifactProduced` を `wakes_for_event` が wake にしない。案件に cron の job が無いと、評価の記録の後に
   tick が来ず、規則 1d と 9b が判定されない（WU standin-e2e-b の記録 standin-e2e.md の『原因』）。症状は driver の試行の
   `end=wall_limit`。
2. 責務 owner: event から wake を導く `crate::project_controller::wakes_for_event`（task-dispatch）と wake の種類の型
   `task_core::project_wake::ProjectWakeKind`、表の CHECK（migration）。
3. 既存の再利用先: `parent_checkpoint::evaluation_decision_id`（最終の記録の name の判定。試行の記録を除く）、`task_core::is_root_task`、
   wake の key の組み立て（`push`）、mode の門 `ControllerMode::accepts_wake`、migration 0115 の表の作り直しの形。試験は
   `tests/project_wake.rs` の `Env`・`project`・`root_task`・`assert_one_decide_of` と `goal_loop_impl_e2e_strategy_pivot.rs` の `Pilot` の台本。
4. 選択肢: (a) driver が評価の後に wake を送る（owner の外の回避策なので退けた）、(b) 評価の待ちに短い timer（control-ts の規則の変更で
   範囲の外）、(c) `write_record` が直接 wake を積む（event の cursor を通らず再配送の扱いが別になる）、(d) 既存の種類を流用する
   （TTL と dry_run の扱いが違う）、(e) 新しい種類 `evaluation_recorded` を event から導く（採用）。実装の後に D7（act の 0 秒の timer）を足した。
5. 新しい状態・分岐・fallback・port: wake の種類 1 つ（`evaluation_recorded`）と `wakes_for_event` の分岐 1 つ、
   `ProjectDecision::next_wake_after` の `pc/checkpoint/act` の timer の分岐 1 つ。fallback・port は無し。
6. 撤去対象: 無し（旧い経路は無い）。試験の doc の「`ArtifactProduced` は wake を作らない」と cron で進む説明を今の挙動に直した。
7. 不変条件: 最終の記録 1 件で wake 1 件・他は 0 件・再配送で 1 件・mode off で 0 件（`goal_loop_eval_wake_final_record_wakes_once_and_nothing_else`）。
   cron なしで act と strategy-next と試行 2 の root（同 `…_without_cron_launches_attempt_2`）。migration は行を消さない
   （`migration_0128_keeps_wake_rows_and_accepts_evaluation_recorded`）。events は追記専用のまま。

## 変えたもの（commit 済み）
- `agent-docs/adr/2026-12-10-evaluation-record-wake.md`（新）: 原因・決定 D1〜D7・退けた案・不変条件・本番への影響。
- `crates/task-core/src/project_wake.rs`: `ProjectWakeKind::EvaluationRecorded`（`evaluation_recorded`）、`ALL` は 11 種、`is_external_input` は偽。
- `crates/task-core/migrations/0128_project_wake_evaluation_recorded.sql`（新）・`migration_registry.rs`・`store/migrations.rs`（SCHEMA_VERSION 128）、
  schema 版の assert（task-core の試験）、`roadmap_tests.rs` の 0112 への巻き戻しに 128 を足した。
- `crates/campaign/src/ops_r1_trace.rs`: `SUPPORTED_SCHEMA_VERSIONS` に 128 と migration の説明。
- `crates/task-dispatch/src/project_controller.rs`: `wakes_for_event` が最終の記録の `ArtifactProduced`（案件の root）を `evaluation_recorded` にする。
- `crates/task-dispatch/src/project_controller.rs`: `ProjectDecision::next_wake_after` が `pc/checkpoint/act` の timer の無い判断に 0 秒を返す（ADR D7）。
  `crates/task-dispatch/src/dispatcher/project_wake.rs`: tick が判断の記録の `next_wake_at` をこれで決める。
  1 回目の run は D7 を `project_decider_ts.rs` の `to_decision` に置き、範囲の check（`project_decider_ts.rs` は WU の範囲の外）で落ちた。
  2 回目の run で `to_decision` を base に戻し、D7 を上の 2 file に移した（ADR の D7 と『退けた案』を直した）。
- 試験（新）: `crates/task-dispatch/src/dispatcher/tests/goal_loop_eval_wake.rs`（`goal_loop_impl_e2e_strategy_pivot.rs` の子 module）、
  `crates/task-core/src/store/project_wake_migration_tests.rs`。
- `goal_loop_impl_e2e_strategy_pivot.rs`: doc の手順 8 と「直した理由」の cron と `ArtifactProduced` の説明を今の挙動に直した。9b の試験の
  `pc/no-progress` の assert を手順 8 の内に出る形に直した（act の 0 秒の timer で起票が早まり、no-progress の問いも再起動の前に出る。
  再起動の後の新しい判断は 0）。
- `docs/ops/project-controller.md`: wake の種類の一覧と `evaluation_recorded`、migration 0128 の行。

## 証拠（提出時の HEAD で実行）
報告の本文に command と結果を書く（下は要点）。
- `cargo nextest run -p task-dispatch -E 'test(/goal_loop_strategy_root_pivot|goal_loop_eval_wake_/)'`（bundle あり、`CELERIS_SCRIPT_REQUIRE_BUNDLE=1`）: 4 passed。
- `cargo nextest run -p task-core -E 'test(/migration_0128|migration_0127|project_roadmap_migration_0113|project_wake_store/)'`: 5 passed。
- `cargo nextest run -p task-dispatch -E 'test(/goal_loop|long_horizon|project_|checkpoint|parent_eval|decider/)'`（D7 の前）: 305 中 304 passed、
  落ちた 1 件（9b の試験の `pc/no-progress` の時刻）を上のとおり直した。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/test-affected.sh`（1 回目の commit の後）: exit 100。nextest 9075 件中 9072 passed・3 failed・36 skipped、test-ts-verify 20 passed。
  落ちた 3 件のうち 2 件はこの WU の assert の直し漏れ（`delivery::tests::migration_0042_fills_gaps_in_main_schema_41_database` の版の一覧、
  `project_wake::tests::kinds_round_trip_and_are_ten` の種類の数）で、2 つ目の commit で 128・11 に直し、2 件とも単独で pass。
  残る 1 件 `celeris-campaign::dagbench_process recovery_notice_continuation_celeris_after_wait`（子 process の停止、insurance 240 秒）は
  単独で流し直して pass（6.9 秒）。全体の負荷の下の停止で、この変更とは関係しない見込み（未確認）。直した後の test-affected の全体は
  壁時計の残りが足りず流し直していない。代わりに `cargo nextest run -p task-core` の全件を流した: 1540 passed。

## 未解決
1. ADR の D7（`pc/checkpoint/act` の 0 秒の timer）は objective に無い追加の変更。objective は「評価の記録の後の tick で act と strategy-next が
   判断される」と書くが、wake だけでは act の後に止まった。D7 を入れないなら、9b の起票は act の CoS 入力への応答か cron を待つ。
2. 実 LLM の C11 と driver の stub の試行（`test-strategy-pivot-stub.sh`）での確認は WU standin-e2e-c が行う（この WU では流していない）。
   stub の試行で、試行 2 の root の後の `pc/no-progress`（規則 1b）が act の 0 秒の timer で早く出るかは未確認（driver の代役が答える、WU standin）。

## 本番への移行
- release の後、`shadow`・`enabled` の案件では途中評価の最終の記録ごとに wake `evaluation_recorded` が 1 件入り、次の tick で controller が判断する。
  `pc/checkpoint/act` の判断は 0 秒の timer を持ち、次の tick でもう 1 回判断する（`dry_run` の案件でも timer で 1 回判断する。効果は `suppressed`）。
  `off` の案件は変わらない。本番の goal-loop の案件の controller の mode は off（2026-12-05 時点の記録）なので、mode を上げるまで挙動は変わらない（今の mode は未確認）。
- promote で migration 0128 が `project_wakes` を作り直す（行・index・trigger を保つ）。古い binary は schema 128 の DB を開けない（`SchemaTooNew`）。
  戻すときは `docs/ops/project-controller.md` の「schema migration の戻し方」（`rollback.sh --restore-db`）。config の変更は無い。

## 提案
- 無し。
