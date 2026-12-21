---
tasks: [01M985CY47M9DDTT43VJNZPJYG]
---
# ADR 2026-12-10: 途中評価の最終の記録で案件の controller を起こす（wake `evaluation_recorded`）

- 日付: 2026-12-10
- 状態: Accepted
- 関係: real-llm-loop（task 01M985CY47M9DDTT43VJNZPJYG）の WU eval-wake。WU standin-e2e-b の記録
  `agent-docs/progress/2026-12-07-goal-loop-real-llm/standin-e2e.md`（branch standin-e2e-b にある）の『原因』『提案』を解く。
  [ADR 2026-11-04-project-controller](2026-11-04-project-controller.md) D12（wake の種類の表）に種類を 1 つ足す。
  wake の種類を足す前例は [ADR 2026-11-05-phase4-p4b-evidence-revocation](2026-11-05-phase4-p4b-evidence-revocation.md)（`evidence_changed`、migration 0115）。
- 変えない契約: 途中評価の起動・決着・記録（`crates/task-dispatch/src/review/parent_evaluation.rs` の `launch`・`settle`・`finish`・
  `write_record`）、control-ts の規則（1d の `pc/checkpoint/act`、9a・9b）、決定器の入力の snapshot の形、wake の消費と mode の扱い
  （`ControllerMode::accepts_wake`）、cron の照合（`post_reconcile_wake`）。

## 背景（原因）

案件の controller は wake（`project_wakes` の未消費の行）か `next_wake_at` の期限が来たときだけ tick で判断する（`project_controller_due`）。
wake は events から `wakes_for_event`（`crates/task-dispatch/src/project_controller.rs`）が作り、cron の job（`post_reconcile_wake`）・停滞の検出・
人や外部の `POST …/controller/wake` からも入る。

規則 6b の `pc/checkpoint/evaluate` が起こした途中評価の side run は、決着すると `parent_evaluation::finish` → `write_record` で
root に最終の記録 `parent-evaluation/<判断の id>.json` の `ArtifactProduced` を追記する。`wakes_for_event` はこの event を wake にしない。
評価の実行中の判断（`pc/checkpoint/evaluate` の後の `…/evaluating` の待ち）は評価の判断を外部の待ちとして持つだけで、
`next_wake_at` を短くしない。このため、案件に cron の job が無いと、評価の記録の後に controller の tick が来ず、規則 1d
（`pc/checkpoint/act`）も 9b の `pc/review-failed/strategy-next`・9a の cp の枝の `…/strategy-next` も判断されない。

WU standin-e2e-b の stub の試行（`test-strategy-pivot-stub.sh`）では、評価の最終の記録（23:52:46Z）の後、試行の終わりの driver の wake
（23:55:49Z）まで `project_wakes` に行が無く、試行は `end=wall_limit` で切れた。Rust の E2E
`goal_loop_impl_e2e_strategy_pivot.rs` は仮想時刻の 6 時間ごとの cron の wake で先へ進むので、この穴を検出しなかった。

## 決定

1. `ProjectWakeKind` に `EvaluationRecorded`（`evaluation_recorded`）を足す（`crates/task-core/src/project_wake.rs`）。
2. `wakes_for_event` は、案件の root（`task_core::is_root_task`）の `ArtifactProduced` のうち、name が
   `parent_checkpoint::evaluation_decision_id` で `Some` になる最終の記録だけを wake にする。key は
   `evaluation_recorded:<root>:<event id>`、`source_event_id` は event の id、`source_ref` は root。
   試行の記録（`parent-evaluation/<id>.attempt-<n>.json`）・他の成果物・案件の無い task・root でない task の成果物は wake にしない。
3. `is_external_input` は偽にする。評価は controller 自身が `pc/checkpoint/evaluate` で起こしたもので、その結果は外からの入力ではない
   （cron・停滞・`brief:`・`authority-denied:` と同じ扱い。phase `waiting` の TTL を延ばさず、`ttl` の止まりを解かない）。
4. mode の扱いは他の event 由来の wake と同じ（`accepts_wake` の `from_event = true`）。`shadow`・`enabled` だけで積み、`off`・`dry_run` では積まない。
5. `project_wakes` の `kind` の CHECK に `evaluation_recorded` を足す migration 0130（`0130_project_wake_evaluation_recorded.sql`）を置く（当初 0128 で置いたが、main の 0128（`work_units.last_checkpoint_run_id` の削除）と番号が重なったので、main への取り込みで 0129 に付け直し、さらに main の 0129（`objective_decisions`、ADR 2026-12-16-objective-decision-loop）と重なったので、main との同期で 0130 に付け直した）。
   SQLite は CHECK を変えられないので、migration 0115 と同じく表を作り直し、行をそのまま写す（未消費の wake・消費の記録を消さない）。
   0112 の index `project_wakes_pending` と 0118 の trigger `project_wakes_keep_max`（表と一緒に消える）を作り直す。SCHEMA_VERSION は 130。
6. achieved の案件の数え直し（`project_guard::evidence_wake`）には入れない。評価の記録は達成の根拠の失効ではない。
7. 規則 1d の判断（rule `pc/checkpoint/act`）で timer の無いもの（replan・escalate）は、判断の記録の `next_wake_at` を
   0 秒後にし、次の tick で判定する。秒は `ProjectDecision::next_wake_after`（`crates/task-dispatch/src/project_controller.rs`）が
   決め、tick（`crates/task-dispatch/src/dispatcher/project_wake.rs`）が判断の記録に書く。TS の行動の写し（`to_decision`）は変えない。
   実装の試験（下の 2 つ目）で、1〜5 だけでは act の後に止まることが分かった。act の replan は CoS 入力を積んで phase を
   `waiting` にし、event を残さないので、写しを待っていた規則（9b の `pc/review-failed/strategy-next`・9a の cp の枝）が
   次の wake まで判定されない。写しは効果の状態によらず写し済みになる（`project_snapshot` の D5.3。`failed` だけ除く）ので、
   次の tick の判断は別の規則になり、0 秒の timer は繰り返さない。前例は guard の失効の再判定（`project_guard.rs` の
   `next_wake_after_secs = Some(0)`）。control-ts の規則と snapshot の形は変えない。写し済みは記録した判断から導く controller の
   状態の規則なので、決定器の種類によらず controller の判断の型に置く。guard の判断の rule は `pc/guard/…` で、この規則に当たらない。

## 退けた案

- **driver（`scripts/dev/long-horizon-pilot/driver.py`）が途中評価の後に wake を送る**: stub の試行は通るが、本番と実 LLM の試行で
  controller が起きない原因（crates）は残る。症状の出た所の回避策で、owner を直さない（変更の規約 1・9）。
- **評価の実行中の待ちに短い `next_wake_at` を付ける（control-ts の規則で polling）**: 評価が決着するまで tick を空回しし、決着の時刻と
  判断の時刻がずれる。規則と snapshot の形を変えない範囲の外でもある。
- **`parent_evaluation::write_record` が直接 wake を積む**: wake は events から導く派生（ADR 2026-11-04-project-controller I2）で、
  event の cursor（`ingest_events`）を通らない経路は再配送・再起動で重複・欠落の扱いが別になる。`wakes_for_event` が event から作れば、
  key（`<event id>`）で再配送しても 1 件のまま。
- **既存の種類（`external_released`・`children_settled` 等）を流用する**: `external_released` は外からの入力として TTL を延ばし、
  `dry_run` の扱いも違う。意味の違うものを 1 つにまとめない（変更の規約 8）。
- **D7 を control-ts の規則 1d の replan に `next_wake_after_secs` を足して行う**: proposal の replan は timer の欄を持たず、
  形を変えると TS と Rust の契約（`ProjectAction::Replan`）が変わる。この WU は control-ts の規則と snapshot の形を変えない。
- **D7 を `to_decision`（`crates/task-dispatch/src/dispatcher/project_decider_ts.rs`）に置く**: 1 回目の実装はここに置いた。
  `to_decision` は TS の proposal の行動を効果・phase・timer に写す所で、写し済みが記録した判断から導かれる（D5.3）という
  controller の状態の性質を持たない。計画の WU eval-wake の範囲の外でもあった（範囲の check が落ちた）。
- **D7 を act の後の CoS の run の終わりで起こす**: 試行の daemon と Pilot の E2E では act の CoS 入力が Busy の延期（効果 `pending`）の
  まま CoS の run が起きないことがあり、起票が CoS に依存する。9b の次の版の起票は CoS 入力を待たない（付記 2026-12-09 (5)）。
- **全ての `ArtifactProduced` を wake にする**: 評価の side run の試行の記録・worker の成果物ごとに tick が起き、評価の記録を書く tick が
  自分を起こし続ける恐れがある。最終の記録だけに絞る。

## 不変条件と試験

- 最終の記録の event 1 件で wake 1 件。試行の記録・他の成果物・案件の無い task では 0 件。同じ event の再配送で増えない。mode `off`
  では入らない: `crates/task-dispatch/src/dispatcher/tests/goal_loop_eval_wake.rs` の `goal_loop_eval_wake_final_record_wakes_once_*`。
- cron の wake なしで、9b の経路（試行 1 の root が review 不合格 → v2 の承認 → 途中評価の side run）の評価の記録の後の tick で
  `pc/checkpoint/act` と `pc/review-failed/strategy-next` が判断され、試行 2 の root が起票される: 同 file の
  `goal_loop_eval_wake_review_failed_pivot_without_cron_launches_attempt_2`（評価の wake が act の判断に消費され、act の後の
  tick で起票される）。既存の `goal_loop_strategy_root_pivot_review_failed_*` は、`pc/no-progress` が手順 8 の内に出る形に直した。
- migration 0130 は schema 129 の `project_wakes` の行を残し、`evaluation_recorded` の行を入れられる。`project_wakes_keep_max` が残る:
  `crates/task-core/src/store/project_wake_migration_tests.rs`（schema 129 の DB に 0130 だけを当てる試験）。
- `events` は書き換えない（追記専用）。wake は派生のまま（I2）。

## 本番への影響

release の後、`shadow`・`enabled` の案件では途中評価の最終の記録ごとに wake が 1 件入り、次の tick で controller が判断する。
`dry_run`・`shadow`・`enabled` の案件の `pc/checkpoint/act` の判断は `next_wake_at` が 0 秒後になり、次の tick でもう 1 回判断する。
`off`・`dry_run` の案件は変わらない。promote で migration 0130 が `project_wakes` を作り直す（表と 0112 の index・0118 の trigger を
作り直し、行は写す）。`SCHEMA_VERSION` が 130 未満の古い binary（schema 128・129 の release を含む）は schema 130 の DB を開けない
（`SchemaTooNew`）。戻し方は `docs/ops/project-controller.md` の「schema migration の戻し方」。
