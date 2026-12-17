---
title: objective-decision-loop objective-ledger — 目的ごとの判断の記録と、自己改善の累計の上限（統合後の検査と受け入れ条件ごとの証拠）
tasks: [01MA0AD5A8CJNY7HST91Y91X4N]
status: done
updated: 2026-12-17
---
# objective-ledger（unit のまとめ）

完了日: 2026-12-17。[ADR 2026-12-16-objective-decision-loop](../../adr/2026-12-16-objective-decision-loop.md) の D2・D3 と付記
objective-ledger（A1〜A10）を実装した unit のまとめ。WU ごとの記録は `objective-ledger/` の下にある（[adr-addendum](objective-ledger/adr-addendum.md)・
[store](objective-ledger/store.md)・[budget](objective-ledger/budget.md)・[ledger-read](objective-ledger/ledger-read.md)・
[decide-op](objective-ledger/decide-op.md)・[facts](objective-ledger/facts.md)・[review-due](objective-ledger/review-due.md)）。
WU close は実装をせず、段 wire の統合の後の HEAD で検査を流し、ADR の付記に A10（実装で決まった細部）を足した。

## 検査（段 wire の統合の HEAD「integrate wu/review-due (phase wire)」で実行）

基準は 2 つ。(1) `git merge-base HEAD main`（`env -u CELERIS_WU_BASE` で test-affected を流す）、(2) WU の基準 `$CELERIS_WU_BASE`
（「WU tracked scope base」。統合の HEAD との差は 0 commit）。検査の後にこの WU が変えたのは ADR の付記 A10 とこの記録だけ（文書のみ）。

| 検査 | 結果 |
|---|---|
| `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh`（基準 (1)、07:46〜08:05 UTC） | exit 0。nextest `9354 tests run: 9354 passed (13 slow), 35 skipped`。doc test 全 pass。repo-health `verdict=pass exit=0 fail_grade=0 new=2 worsened=1`、`repo_health_gate: all checks passed`。web の tsc と unit `108 files / 777 tests passed`、`node --test` pass。`test-ts-verify.sh` 全段 ok |
| `bash scripts/dev/test-affected.sh`（基準 (2)） | exit 0。`試験対象の変更なし（docs のみ等）`、`repo_health_gate: all checks passed` |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0（1 分 42 秒） |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo nextest run -p task-core -p task-ops -p task-dispatch -p task-api -p celeris --no-fail-fast -E 'test(/decision_loop_(objective|budget)_/)'` | exit 0。`73 tests run: 73 passed, 6345 skipped` |
| `bash scripts/dev/check-doc-links.sh`・`bash scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check` | 提出時の HEAD で実行。結果は下の「提出時の文書の検査」 |

repo-health の `new=2 worsened=1` は fail 級ではない（`fail_grade=0`）。中身は調べていない。

## 受け入れ条件ごとの証拠（task の受け入れ条件 0〜5）

- 0 `bash scripts/dev/test-affected.sh` が exit 0: 上の表の 1・2 行目（基準 (1) で 9354 件 pass、基準 (2) で対象なし）。
- 1 clippy と fmt が exit 0: 上の表の 3・4 行目。
- 2 `decision_loop_objective_`・`decision_loop_budget_` の回帰試験が通り、直す前の code で落ちた: 73 件 pass（上の表）。WU ごとの repro と
  fix は下の「repro → fix」の表。
- 3 5 種の判断・提案ゼロでの調査か再計画・達成後の停止・同じ指紋の再送で何もしない:
  - 5 種と必須欄: `decision_loop_objective_store_records_the_five_kinds`・`_store_requires_the_fields_of_each_kind`・
    `decision_loop_objective_op_records_the_five_kinds`・`_op_refuses_missing_and_bad_fields`。
  - 提案ゼロ + 未達・障害で判断を求める: `decision_loop_objective_facts_zero_proposals_with_unmet_or_incident_asks_for_a_judgment`。
  - 達成で close を求め、close の後の再完了で task も問いも作らない: `decision_loop_objective_facts_achieved_asks_close_and_a_resend_after_close_is_decided`・
    `decision_loop_objective_facts_resend_after_close_makes_no_task_or_question`。
  - 同じ指紋の再送の照合: `decision_loop_objective_ledger_settles_a_resend_only_by_close_reject_hold`・`_ledger_triage_marks_a_decided_failure`。
  - hold の再評価条件に当たる新しい証拠で再評価: 下の「保留の再評価の 3 経路」。
- 4 human_epoch を増やさず、予算の述語は project_budget の 1 か所: 下の「保存先と human_epoch」「予算の述語と数え上げ」。
- 5 累計が root を替えても戻らず、空き枠を埋める仕事を作らない: `decision_loop_budget_total_survives_day_changes_and_new_roots`・
  `decision_loop_budget_retry_keeps_cost_attempts_and_slots`・`decision_loop_budget_retry_chain_never_restores_the_budget`・
  `decision_loop_budget_retry_api_counts_the_successor_of_a_cos_retry`・`decision_loop_budget_retry_api_counts_the_successor_of_a_person_retry`・
  `decision_loop_budget_within_creates_no_work`（`Within` のとき全部の表の行数が変わらない）。

WU close 自身の受け入れ条件: (0) この記録に上の証拠と下の表・本番への移行・切り戻し・未解決事項・提案がある。(1) 付記と WU の決定の照合は
下の「付記と WU の決定の照合」。(2) 検査は上の表と「提出時の文書の検査」。

## 試験の一覧（73 件）

| 接頭辞（件数、WU） | 試験の名前（接頭辞を除く） | 守る不変条件 | 既存の試験で検出できない理由 |
|---|---|---|---|
| `decision_loop_objective_store_`（16、store） | `records_the_five_kinds`、`requires_the_fields_of_each_kind`、`checks_the_objective_key_shape`、`checks_the_reevaluation_condition`、`is_append_only_for_raw_sql`、`migration_only_adds`、`leaves_the_controller_rows_untouched`、`binds_one_root_per_adopt`、`refuses_to_bind_other_decisions`、`lineage_ignores_rows_of_other_operations`、`lineage_is_empty_without_a_binding`、`lineage_usage_matches_the_project_budget_rows`、`lineage_uses_the_indexes`、`lineage_counts_the_retry_of_a_root`、`lineage_follows_a_chain_of_retries`、`lineage_follows_the_retry_of_a_task_in_the_tree` | 判断は追記だけ（raw SQL の UPDATE・DELETE も拒む）、0112 の行と human_epoch は変わらない、1 つの adopt に root は 1 つ、集合は結び付きの行だけから始まり木と retry の後継をたどる | 表・結び付き・集合が無かった。既存の controller の試験は 0112 の行だけを見る |
| `decision_loop_budget_`（13、budget） | `is_within_only_below_all_three_caps`、`total_survives_day_changes_and_new_roots`、`counts_only_the_adopted_lineage`、`unknown_cost_stops_before_any_other_cap`、`unset_cap_stops`、`within_creates_no_work`、`retry_keeps_cost_attempts_and_slots`、`retry_chain_never_restores_the_budget`、`same_failure_counts_root_events_without_a_controller`、`same_failure_counts_from_since`、`guard_counts_root_failures_from_events`、`config_reads_the_three_caps_and_keeps_them_unset_by_default`、`config_rejects_zero_and_non_finite_caps` | 累計は日と root の交代で戻らない、費用不明は止める（budget-unknown-cost-stops）、未設定は CapUnset、述語は何も書かない、同じ失敗は controller の有無によらず root の event から数える | 既存の予算は 1 日の量だけを数え、同じ失敗は controller の wake から数えていた（controller が off の案件を数えない） |
| `decision_loop_budget_retry_api_`（2、decide-op） | `counts_the_successor_of_a_cos_retry`、`counts_the_successor_of_a_person_retry` | API の `task.retry`（CoS の token と人の token）の後継も累計に入る | API を通した retry と累計を結ぶ試験が無かった |
| `decision_loop_objective_ledger_`（15、ledger-read） | `reads_the_last_decision_of_each_key`、`fingerprints_use_the_existing_keys`、`settles_a_resend_only_by_close_reject_hold`、`reevaluates_a_hold_only_on_its_condition`、`a_newer_decision_handles_the_hit`、`a_due_hold_is_not_also_decided`、`evidence_scope_follows_the_tree_and_retries`、`failed_item_is_the_last_failure`、`draft_item_names_its_keys_findings_and_followups`、`decision_item_names_the_proposals_it_asks_about`、`triage_marks_a_decided_failure`、`triage_reevaluates_a_due_hold`、`triage_needs_every_draft_and_proposal_decided`、`prompt_lines_show_the_decisions_on_record`、`matches_the_derived_inbox_items` | 同じ指紋の再送は前の判断（close・reject・hold）と照合され、違う指紋・判断の無い仕事・他の案件は判断済みにならない。再評価は条件に当たったときだけ来る | triage の照合は判断の表を読まず、受信箱の同じ件を毎回新しい件として出していた |
| `decision_loop_objective_op_`（12、decide-op） | `records_the_five_kinds`、`refuses_missing_and_bad_fields`、`appends_a_second_decision_of_the_same_key`、`and_its_audit_are_one_transaction`、`general_cos_names_the_project_in_the_body`、`review_run_decides_like_the_general_cos`、`project_cos_decides_only_its_own_project`、`integrate_refuses_a_task_of_another_project`、`is_refused_in_a_discussion_run`、`runs_only_inside_the_audited_envelope`、`idempotency_keys_cannot_claim_a_binding`、`leaves_the_controller_and_its_budget_untouched` | 判断と監査は同じ transaction（cos-audit-same-tx）、human_epoch・0112・`usage_on_day` は変わらない、`objective:` の冪等キーは API で名乗れない | 操作 `objective.decide` が無かった |
| `decision_loop_objective_facts_`（7、facts） | `zero_proposals_with_unmet_or_incident_asks_for_a_judgment`、`achieved_asks_close_and_a_resend_after_close_is_decided`、`hold_settles_a_resend_and_reevaluates_on_evidence_and_deadline`、`waiting_roots_and_same_failure_counts`、`names_proposals_followups_and_the_adopted_key`、`instruction_allows_only_recorded_decisions`、`resend_after_close_makes_no_task_or_question` | 提案ゼロでも未達・障害で判断を求め、達成で close を求め、close の後の再完了で task・問い・通知・wake を作らない | root_done の試験は判断の表を読まず、「要判断」「達成」「判断済み」の行も再完了で何も作らないことも見ていない |
| `decision_loop_objective_review_`（8、review-due） | `input_lists_the_due_holds`、`lists_the_due_deadline_and_the_new_failure`、`leaves_out_what_is_not_due`、`reads_the_failures_of_the_tree_and_the_retries`、`lists_a_hold_waiting_for_the_same_failure`、`repeats_until_a_newer_decision`、`survives_a_run_that_recorded_nothing`、`instruction_asks_for_a_decision_not_a_question` | 期限だけで当たる保留も定期の見直しで届き、扱い済みは判断の記録だけで決まる（前回の見直しの時刻を使わない） | 定期の見直しの入力に保留の節が無かった |

## repro → fix（commit は件名で挙げる）

| WU | repro の commit（件名） | repro の結果 | fix の commit（件名） | fix の結果 |
|---|---|---|---|---|
| store | objective-ledger store repro: 判断の記録・結び付き・adopt 由来の集合の試験と最小の stub（16 件が落ちる） | exit 100、16 run / 16 failed | objective-ledger store fix: migration 0129 objective_decisions（追記専用）と task_core::objective_decisions（記録・bind_adopted_root_tx・adopted_lineage・3 つの数え上げ）… | exit 0、16 passed |
| budget | objective-ledger budget repro: self_improvement_within・same_failure_count・[project_controller.budget] の 3 欄の試験と最小の stub（13 件が落ちる） | exit 100、13 run / 13 failed（guard の 1 件は元の wake の loop で落ちた） | objective-ledger budget fix: project_budget::self_improvement_within（adopt 由来の集合の累計費用・試行数・同時実行枠）・same_failure_count（root の失敗の event）と [project_controller.budget] … | 13 passed |
| ledger-read | objective-ledger ledger-read repro: 目的ごとの判断の読み取り・件の指紋・triage の候補の試験と最小の stub（15 件が落ちる） | exit 100、15 run / 15 failed | objective-ledger ledger-read fix: task_ops::objective_ledger（今の判断・開いている目的・指紋・判断済みの照合・再評価の来た保留・受信箱の件の指紋）と triage … | exit 0、15 passed |
| decide-op | objective-ledger decide-op repro: CoS の操作 objective.decide・冪等キーの接頭辞 objective: の拒否・API の task.retry の後継の累計の試験（14 件が落ちる） | exit 100、14 run / 14 failed（`retry_api_` の 2 件を含む。未登録の操作の 422 と 404） | objective-ledger decide-op fix: CoS の操作 objective.decide（監査と同じ transaction で objective_decisions に追記、案件 CoS は自分の案件だけ）と、API の冪等キーの接頭辞… | exit 0（同じ範囲を広げて 179 passed） |
| facts | objective-ledger facts repro: root の完了の facts に開いている目的・判断済み・再評価・要判断・達成・待ち・失敗の回数が無いことと、指示文の旧い文を… | exit 100、6 run / 6 failed | objective-ledger facts fix: root の完了の facts に開いている目的・指紋ごとの判断済みと再評価・要判断・達成・案件の待ち・同じ署名の失敗の回数を出し… | exit 0、6 passed |
| facts（足した試験） | （objective-ledger facts test: … の 1 件を repro の commit の stub に当て直した） | exit 100、5 run / 5 failed（task-ops 側） | objective-ledger facts test: 進捗の提案・followups の指紋と、adopt から作った root（retry の後継を含む）の目的の鍵の試験を足す | 7 passed（facts 全件） |
| review-due | objective-ledger review-due repro: 定期の見直しの入力の「再評価の来た保留」の試験と最小の stub（8 件が落ちる） | exit 100、15 run / 8 failed（落ちたのは `decision_loop_objective_review_` の 8 件全部） | objective-ledger review-due fix: 定期の見直しの入力に節「再評価の来た保留」（task_ops::objective_ledger::review_due_lines）、指示文に objective.decide の 1 文… | exit 0、29 passed |

stub で一様に落ちる repro の弱さを補うため、各 WU は fix の code から仕組みを 1 つずつ外し、対応する試験だけが落ちることも確かめた
（表は各 WU の記録）。review-due は fix の commit で期待値を 3 件直し、直した試験を stub に当て直していない（review-due.md の記録のまま）。

## 保存先と human_epoch（ADR D2）

- 保存先は `project_controller_decisions`（migration 0112）ではなく、追記専用の別の表 `objective_decisions`（migration 0129）。根拠は ADR D2:
  (1) 0112 の行は TS の controller の proposal・validation・effect・`based_on_revision`・`snapshot_sha256`・`request_sha256` を必須に持ち、
  CoS の判断はどれも持たない。(2) `project_budget::usage_on_day` は 0112 の行から `create_root`・`queue_cos_input` を数え、runaway guard は
  判断の連続を数える。CoS の `hold` を書くと no-progress に数えられ、`adopt` は controller の起票と二重に数えられる。(3) controller view は
  controller の判断だけを前提に読む。(4) controller の無い案件（状態行なし・`off`）にも目的ごとの判断が要る。`ProjectAction` と controller の
  行に種類は足していない。
- human_epoch を増やさない試験: `decision_loop_objective_op_leaves_the_controller_and_its_budget_untouched`（状態の行・0112 の行数・wake・
  task の数・`usage_on_day` が同じ）と `decision_loop_objective_store_leaves_the_controller_rows_untouched`。`objective.decide` の本文で
  `human_epoch`・`decided_by`・`run_id` を送ると断る（`decision_loop_objective_op_refuses_missing_and_bad_fields`）。行の `human_epoch` は
  読んだ値の写しで、`task_api::human_epoch` を通らない。
- 判断と監査が同じ transaction: `decision_loop_objective_op_and_its_audit_are_one_transaction`・`_op_runs_only_inside_the_audited_envelope`。

## 保留の再評価の 3 経路と、同じ失敗の数え方

- 再評価の判定は `task_ops::objective_ledger::due_reevaluations` の 1 関数で、呼び出し元は 3 経路だけ（`grep -rn "due_reevaluations(" crates/`
  の本体の呼び出しは `objective_ledger.rs`（triage の件）・`objective_ledger/review_due.rs`・`root_done/objectives.rs` の 3 か所）。
  - 完了のまとめ: `decision_loop_objective_facts_hold_settles_a_resend_and_reevaluates_on_evidence_and_deadline`
  - triage の候補 `objective_reevaluate`: `decision_loop_objective_ledger_triage_reevaluates_a_due_hold`
  - 定期の見直しの節「再評価の来た保留」: `decision_loop_objective_review_input_lists_the_due_holds`・`_review_lists_the_due_deadline_and_the_new_failure`
- 同じ失敗の回数は `task_ops::project_budget::same_failure_count` の 1 関数。呼び出し元は `task_dispatch::dispatcher::project_guard`（2 段目）と
  `task_ops::root_done::objectives`（facts）の 2 か所だけ（grep で確認）。種類と署名は `project_budget::failure_event_signature` の 1 か所
  （`objective_ledger::fingerprint_of` の失敗の腕も呼ぶ）。試験: `decision_loop_budget_same_failure_counts_root_events_without_a_controller`・
  `decision_loop_budget_same_failure_counts_from_since`・`decision_loop_budget_guard_counts_root_failures_from_events`・
  `decision_loop_objective_facts_waiting_roots_and_same_failure_counts`。

## 予算の述語と数え上げ（ADR D3・付記 A2）

- 述語 `self_improvement_within` の定義は `crates/task-ops/src/project_budget.rs` の 1 か所。`grep -rln self_improvement_within crates/ --include=*.rs`
  の本体は `project_budget.rs` と、doc comment で名を挙げるだけの `crates/celeris/src/config/project_controller.rs` の 2 file。
  task-dispatch・task-worker・task-api の本体からは呼んでいない（task.create の門への組み込みは authz-split）。`goal_guard.rs` は変えていない。
- 費用・試行数・枠は `task_core::objective_decisions::adopted_lineage` の集合 1 つから導く。述語は `adopted_totals`（集合から root の数・
  終端でない root の数・run の usage を読む口）を 1 回呼ぶ。`adopted_totals`・`adopted_lineage` を objective_decisions の外で呼ぶのは
  `project_budget.rs` だけ（grep で確認）。集合は `Event::Retried { from }` をたどるので、`task.retry` の後継の root とその木を数える。
- 試験: `decision_loop_objective_store_lineage_counts_the_retry_of_a_root`・`_store_lineage_follows_a_chain_of_retries`・
  `_store_lineage_follows_the_retry_of_a_task_in_the_tree`・`_store_lineage_usage_matches_the_project_budget_rows`、
  `decision_loop_budget_retry_keeps_cost_attempts_and_slots`・`decision_loop_budget_retry_chain_never_restores_the_budget`、
  `decision_loop_budget_retry_api_counts_the_successor_of_a_cos_retry`・`decision_loop_budget_retry_api_counts_the_successor_of_a_person_retry`。

## 付記と WU の決定の照合

WU の進捗と main の code を付記 A1〜A9 と照らした。食い違い・付記に無い細部は ADR の付記 A10 に足した:

| 項目 | 付記 | WU の決定（code） | 扱い |
|---|---|---|---|
| migration の番号 | 「main の最後の番号の次」 | `0129_objective_decisions.sql`（表・trigger・部分 index `idx_events_retried_from`）、DB の版 129 | A10 に番号と中身を足した |
| 結び付きの鍵 | `objective:<project id>:<decision id>`、operation `objective_adopt` | `adopted_root_key`・`ADOPTED_ROOT_KEY_PREFIX`・`ADOPT_OPERATION` が同じ形 | 一致（A10 に定数名を足した） |
| `self_improvement_within` の署名 | `(store, limits, project_id, now)` | `rates` を足した | A10 に足した |
| `item_fingerprints` の署名 | `project_id` を取る | 取らない（案件は件の task から決める） | A10 に足した |
| `due_reevaluations` の署名 | `store` を取る | 取らない純粋関数 | A10 に足した |
| 失敗の署名の対応 | A4 | `failure_event_signature` の 1 か所 | A10 に足した |
| `objective.decide` の断る code と skill の待ち | 無し | 403 `objective_decision_forbidden`、`AWAITING_SKILL_VERSION` | A10 に足した |
| 数え上げの始点 | A2（結び付きの行） | `cos_operations` の `basis` を読まない | A10 に足した |

## authz-split への引き継ぎ（付記 A1・A9）

- root の起票（`task.create` で `basis` が `adopt` を指す CoS の起票）は、`task_core::objective_decisions::bind_adopted_root_tx` を起票と
  同じ transaction で呼ぶ。数え上げは結び付きの行（operation `objective_adopt`）だけを始点にし、`cos_operations` の `basis` からは数えない。
  結び付けないで起票すると、その root は累計に入らない。
- CoS の `task.retry` で集合の root を替える操作も、`task.create` と同じ述語の門（`goal_guard::check` → `project_budget::self_improvement_within`）
  を通し、`Exceeded` なら 422 にする（付記 A9）。人の token の retry は通すが、後継は集合に入り数えられる
  （`decision_loop_budget_retry_api_counts_the_successor_of_a_person_retry`）。
- `self_improvement_within` は `rates`（`[budget_rates]`）を要る。門は `usage` と同じ単価を渡す。

## skills-v15・question-digest への引き継ぎ

- skills-v15: `config/skills/cos-operator/operations.md` に `objective.decide` の行を足し、`cos/operations.rs` の `AWAITING_SKILL_VERSION`
  を消す。ADR 2026-10-09-cos-operations-all-mutations の表に行を足すなら同じ commit で（decide-op.md の未解決事項）。skill に D3 の
  「研究を遅らせる影響と改善の価値の比べ方」の規則を書く（code は材料を facts に出すだけ）。
  [ADR 2026-10-15-root-done-cos-summary](../../adr/2026-10-15-root-done-cos-summary.md) の付記 2026-12-16 の「task や組織は変更しないこと」を
  「残す」とした文は、差し替えが済んだので直す（facts.md の未解決事項）。
- question-digest: triage の候補 `objective_decided`・`objective_reevaluate` は CoS が同じ理由で閉じる・判断を記録するためのもので、人への
  問いを作らない。digest は判断済みの指紋の件を人に再送しない前提で組む。

## 本番への移行

- 運用者の作業: 昇格のときに daemon が migration 0129 を当てる（追加のみ。events の部分 index を作るので events を 1 回走査する。本番の
  DB での所要時間は未計測）。昇格の後に `GET /api/v1/health` の `schema_version` が 129 であることを確かめる。
- 人の作業（ADR D8）: `[project_controller.budget]` の 3 欄 `self_improvement_max_usd_total`・`self_improvement_max_attempts`・
  `self_improvement_max_concurrent` は未設定のまま出荷する。未設定の間、述語は `Exceeded(CapUnset)` を返す（門は authz-split が足す）。
  値は人が決めて書く（ADR D3 の案 (a)(b)(c)。案 (c) は欄を省けないので大きな値を書く）。
- CoS が `objective.decide` を使えるのは skill の表に行が入ってから（skills-v15 と policy 15 の切替。ADR D6・D8）。

## 切り戻し

- release の rollback で code は戻る。ただし版 128 の release は版 129 の DB を開けない。戻すときの DB の扱いは ADR D8 に従う
  （`objective_decisions` の行は消さない。追記専用）。
- 3 欄を書いた後に戻すときは、戻す前に 3 欄を config から消す（戻した release が知らない欄は読み込みエラーになる）。

## 未解決事項

- 委譲（`delegate.json`）の子は集合に入らない（`tasks.root_id` が NULL で、付記 A2 の 2 つの規則でたどれない）。adopt の root が計画を
  持たずに委譲すると、子の費用が累計から漏れる（store.md・budget.md）。
- 版 128 の release に戻すと版 129 の DB を開けない。rollback の手順で DB をどう扱うかは、この unit では確かめていない（ADR D8 は表を
  残すとだけ書く）。
- close の後の同じ指紋は「判断済み」で、実際の再発と再送を区別しない（再評価条件は hold にだけ効く。付記 D2 のとおり。ledger-read.md・facts.md）。
- reviewer の不合格の署名は案件のすべての review の不合格で同じになり、1 件の close・reject が別の review の不合格も判断済みの候補にする
  （ledger-read.md）。
- `docs/architecture-map.md` に `task_core::objective_decisions`・`task_ops::objective_ledger`・`root_done::objectives`・`task_ops::cos_review`
  の行が無い（どの WU の範囲にも無かった）。
- API の冪等キーの claim は接頭辞 `pc:` を断っていない（adr-addendum.md）。
- 定期の見直しの cron job の `template.objective` が空でないと、見直しの指示文の 1 文が届かない。本番の job の値は未確認（review-due.md）。

## 提出時の文書の検査

提出時の HEAD（この記録の commit）で実行:

- `bash scripts/dev/check-doc-links.sh` → exit 0（`check-doc-links: ok`）
- `bash scripts/dev/check-adr-numbers.sh` → exit 0（`check-adr-numbers: ok (504 files)`）
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）
- `bash scripts/dev/test-affected.sh`（基準 `$CELERIS_WU_BASE`）→ exit 0（文書だけの変更で試験の対象なし、`repo_health_gate: all checks passed`）
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 変えた path は ADR 2026-12-16-objective-decision-loop.md とこの記録の 2 つだけ

## 提案

なし
