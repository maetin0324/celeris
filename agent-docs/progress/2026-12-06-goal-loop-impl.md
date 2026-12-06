---
title: goal-loop 8 本実装 controller-holder（案件 controller が目標を持ち、検証済みの grader の判定を到達の入力にする）
tasks: [01M94RJWH9PB5WQJCKZ2NXWCDQ, 01M95SC0XETYG0X4TFW68HKG9M]
status: done
updated: 2026-12-06
---
# goal-loop 8 本実装 controller-holder

完了日: 2026-12-06（closeout の提出時。task の完了はレビュアーが決める）

親 01M9297Q5X48W0KRTP7Q02MFMS（戦略実行基盤の実用化）の手順 4 の本実装。正本は `strategy/goal-loop/v3.json`（task 01M94P3J06WCCJG70G4E7XTGDR の成果物、
sha256 `b7ae34dad6ba35e34c5f12e3f74f4eae5429352307ffb1315db4ce3559172e8c`）の selected の候補 controller-holder。人は 2026-12-06T03:53:32Z に決定
`strategy-approve-v3` を approve と答えた（human:web）。契約は [ADR 2026-12-06-goal-loop-controller-holder](../adr/2026-12-06-goal-loop-controller-holder.md)。
基準は `git merge-base HEAD main`（WU では `$CELERIS_WU_BASE`）。

## 結論

- 範囲 7 項目は全て実装し、各項目の試験は提出時の HEAD で通る（下の「範囲 7 項目」）。approvals 項目 5〜8（実 LLM の検証・隔離環境の長時間実行・本番 shadow・
  canary）は実装していない。
- 費用は USD 63.66（上限 USD 100）、壁時計は 9.6 時間（起票から closeout の開始まで。上限 30 時間）。closeout の run の費用は run の終了後に記録されるので含まない。
- production LoC は +809（Rust +532・TypeScript +277）、試験は +3,493（外の試験 +3,465・inline +28）。repo-health の重複の rule は新規 0・悪化 0。
- v3 の受け入れの検査 (i) の `negative.py run` は exit 1 のまま。case (a) `neg-ts-decide-all-done` は met=true、case (b) の 2 件は a9 の旧方式の実 LLM の記録で
  met=false のまま（取り直すには実 LLM の run が要り、approvals 項目 5 の範囲。[e2e-b](2026-12-06-goal-loop-impl/e2e-b.md) の「v3 の検査 (i)」）。
- 本番の controller の mode・本番 config・本番 DB・release、評価の合格線・採点の規則・grader の版は変えていない（下の「変えていないもの」）。

## WU の記録

| unit | 記録 | 段 |
|---|---|---|
| adr | この file の骨組みと ADR | design |
| snapshot-reach | [snapshot-reach.md](2026-12-06-goal-loop-impl/snapshot-reach.md) | core |
| grader-review | [grader-review.md](2026-12-06-goal-loop-impl/grader-review.md) | core |
| pilot-fixes | [pilot-fixes.md](2026-12-06-goal-loop-impl/pilot-fixes.md) | core |
| ts-decider | [ts-decider.md](2026-12-06-goal-loop-impl/ts-decider.md) | core |
| effects | [effects.md](2026-12-06-goal-loop-impl/effects.md) | core |
| pilot-align | [pilot-align.md](2026-12-06-goal-loop-impl/pilot-align.md) | core |
| e2e-a | [e2e-a.md](2026-12-06-goal-loop-impl/e2e-a.md)、raw `raw/e2e-a/` | e2e |
| e2e-b | [e2e-b.md](2026-12-06-goal-loop-impl/e2e-b.md)、raw `raw/e2e-b/` | e2e |
| closeout | この file | close |

計画は v1 → v2 → v3 の 2 回の replan を経た（v1 の integrate-core は TS の `parseInput` が snapshot の新しい欄を拒んで test-affected が落ちた。v3 で ts-decider の範囲に
`crates/script-runtime/tests/script_host_runner.rs` を足し、段 core の鎖を snapshot-reach → ts-decider → effects → pilot-align にした）。

## 範囲 7 項目

各項目の試験の数は、提出時の HEAD で次の命令を実行した結果。

- Rust の接頭辞の試験: `cargo nextest run -p task-core -p task-ops -p task-dispatch -p celeris -E 'test(/goal_loop_reach_|goal_grader_|goal_loop_effects_/)'` → 22 passed
  （`goal_loop_reach_` 8・`goal_grader_` 11・`goal_loop_effects_` 3）。
- TS の決定器: `npx vitest run src/domains/project_controller.test.ts -t goal_loop`（control-ts）→ 13 passed。
- E2E: `bash scripts/dev/goal-loop-impl/run-e2e.sh "$TMPDIR/e2e-close" 'goal_loop_impl_e2e_a_|goal_loop_impl_e2e_b_'` → exit 0、13 passed、6 traces checked。
- 置き換えた既存の試験（`project_achievement`・`project_revocation`・`long_horizon_pilot`・`long_horizon_shadow`・celeris の `project_controller_e2e` など）は
  `bash scripts/dev/test-affected.sh` の nextest 9023 passed に含まれる。

### 1 到達の条件を 1 か所にする（ADR D1、A-6）

- code: `crates/task-core/src/project_proposal.rs` に `root_delivers`（done・合格・取り込み済み・stale でない・Outcome を名指す）と `root_satisfies`
  （加えて検証済みの grader の `reached`）、`satisfied_outcome_ids`、snapshot の保存しない導出の欄 `SnapshotRoot.graders`・`satisfied_outcome_ids`・
  `ProjectSnapshot.recorded_outcome_ids`。`crates/task-ops/src/project_snapshot.rs` の `attach_graders`・`recorded_outcome_times`（人の記録の読みの 1 か所）。
  `project_controller_view.rs`・`roadmap.rs`・`project_decider_ts.rs` はこの関数を読む。TS（`control-ts/src/domains/project_controller.ts`）の `satisfies` を消し、
  TS は導出の欄だけを読む。
- 試験: `goal_loop_reach_no_grader_is_not_reached`・`goal_loop_reach_rejected_verdict_is_not_reached`・`goal_loop_reach_not_reached_verdict_is_not_reached`・
  `goal_loop_reach_goal_mismatch_is_not_reached`・`goal_loop_reach_verified_reached_satisfies`・`goal_loop_reach_only_last_review_results_count`・
  `goal_loop_reach_unverified_counts_human_record_by_root_delivers`、TS の `goal_loop_parse_reads_the_derived_fields_and_treats_missing_ones_as_unverified`・
  `goal_loop_reach_comes_only_from_satisfied_outcome_ids_and_human_records`。fixture の一致 `script_fixtures_project_controller_match_committed_fixture`。
- commit:
  - `goal-loop 8 snapshot-reach: 到達の条件を root_satisfies（検証済みの grader の reached）1 か所にし、snapshot に graders・satisfied_outcome_ids・recorded_outcome_ids を導く`
  - `goal-loop 8 snapshot-reach: grader の結果の読みを attach_graders に分け、SnapshotContext と build_snapshot の形を base のまま保つ（範囲外の crate と dispatcher の行に写しを出さない）`
  - `goal-loop 8 ts-decider: TS の決定器が導出の欄を読み、到達を satisfied_outcome_ids と人の記録だけで決め、grader 未達で試行を重ねず、答えの後に進み、到達の記録を人に求める`
  - `goal-loop 8 closeout: goal_grader の結果の型と置き場の定数を task-core の 1 か所にし、…`（下の「closeout の変更」）
- 結果: 通る。到達の条件は Rust の `root_satisfies` だけにある。

### 2 grader の判定を check-verdict で検証して到達の入力にする（ADR D2、A-7・B §8）

- code: `crates/task-dispatch/src/review/goal_grader.rs`（新規。`GoalGrader::for_task`・`judge`・`persist`。`python3 -I <script> check-verdict --root --bundle` を
  60 秒の上限で呼び、goal の一致を受け入れ条件の文の集合で比べる）、`review.rs`（`ReviewExtras.goal_grader`、`command_checks` にだけ足し合否に入れない）、
  `dispatcher/review_spawn.rs`（`goal_grader_for`）、`dispatcher/review_verdict.rs`（同じ tx で event を書く）、`dispatcher/execution_config.rs`（`ExecutionConfig` を
  子 file に移し欄 `goal_grader_script` を足した）、`crates/celeris/src/config/{dispatch,mod}.rs`（`[review] goal_grader_script`、任意・絶対 path だけ）。
  結果の形 `GoalGraderResult`・`GraderResult` は closeout で task-core の `project_proposal.rs` に寄せ、書き手（task-dispatch）と読み手（task-ops）が同じ型を使う。
- 試験: `goal_grader_positive_example_is_reached`・`goal_grader_c08_unmet_is_not_reached_with_the_items`・`goal_grader_self_grading_is_rejected`・
  `goal_grader_missing_citations_are_rejected`・`goal_grader_goal_mismatch_is_rejected`・`goal_grader_missing_files_make_no_row_or_a_rejected_row`・
  `goal_grader_records_in_command_checks_without_changing_the_review_verdict`・`goal_grader_result_names_and_fields_follow_the_adr_layout`・
  `goal_grader_is_not_attached_without_a_strategy_reference`・`goal_grader_is_attached_to_a_strategy_root_only_with_the_script_setting`・
  `goal_grader_script_is_optional_and_must_be_absolute`（celeris）。
- commit:
  - `goal-loop 8 grader-review: strategy root の final review に goal_grader（check-verdict と goal の一致）を置き結果を記録する（WIP: health の size 未解決）`
  - `goal-loop 8 grader-review: 閾値を超えた関数に行を足さないよう review の event・集約の判定・goal_grader の組み立てを関数に移す`
  - `goal-loop 8 grader-review: goal_grader の結果の型と Outcome の読みを task-dispatch に寄せ、設定の欄を ExecutionConfig に置いて WU の範囲に収める`
  - `goal-loop 8 grader-review: check-verdict の呼び出しの引数を束と判定の組にして clippy の too_many_arguments を直す`
  - `goal-loop 8 grader-review: module の注釈から試作の関数名を外す`
  - `goal-loop 8 closeout: goal_grader の結果の型と置き場の定数を task-core の 1 か所にし、…`
- 結果: 通る。本番 config に `goal_grader_script` を書かないので、本番の review の挙動は変わらない（D5 の fail-closed）。

### 3 grader 未達なら同じ Outcome の試行を重ねず replan か escalate（ADR D3、A-1・A-2・A-4）

- code: TS の規則 9a（grader 無し → `pc/no-grader`、strategy root の未達・拒否 → `pc/grader-not-reached/replan`、ほかの root → `pc/grader-not-reached`。key と
  理由の先頭に判定の sha256 の先頭 16 桁・`result`・`not_reached`、`evidence_refs`・`context_refs` に `verdict_ref`）。Rust の `project_decider_ts::replan_key`
  （replan の `root_key` を TS の signal `key` から写す）。
- 試験: TS の `goal_loop_grader_not_reached_escalates_without_launching_the_next_attempt`・`goal_loop_grader_not_reached_on_a_strategy_root_replans_once_per_verdict`・
  `goal_loop_a_strategy_root_naming_the_outcome_stops_the_controller_own_attempt`、Rust の `goal_loop_effects_replan_signal_key_is_root_key`、E2E の
  `goal_loop_impl_e2e_a_c06_unmet_asks_once_and_answer_moves_on`・`goal_loop_impl_e2e_a_c08_unmet_is_not_reached`・
  `goal_loop_impl_e2e_b_unmet_strategy_root_replans_via_tick`・`goal_loop_impl_e2e_b_root_done_by_reviewer_keeps_outcome_open`。
- commit: ts-decider の主 commit（上）、`goal-loop 8 effects: replan の signal key を root_key に写し、runaway_guard の key を no_progress:<epoch>:<k> にする試験と文書を足す`、
  `goal-loop 8 e2e-a: 本物の tick の E2E（実験 A の 4 入力・再起動 2 回の重複 0・grader_not_reached の答え）と run-e2e.sh、raw の写し`、
  `goal-loop 8 e2e-b: 本物の tick の E2E（実験 B の 2 組・root の取消・failed・done の形・答えの後の再 review・strategy root の grader 未達から checkpoint の replan）、trace を negative.py と patterns.py に通す、run-e2e.sh の trace の検査、raw と記録`。
- 結果: 通る。E2E の未達の入力はどれも root 1 本（余分な試行 0）。

### 4 人が答えた後は次の行動に進み、同じ問いを繰り返さない（ADR D4、A-3・B-2・子 2 の (a)）

- code: TS の `escalateOnce` は答えた key で待たず、`afterAnswer`（key ごとの次の行動）か `pc/answered/waiting` を返す。Rust の `runaway_guard` は問いの key を
  `no_progress:<epoch>:<k>` にし、答えの行より後から数え直す。`dispatcher/project_resume.rs` の `outcome_resolved` が `reach_record:<o>:…`・`no_grader:<o>:…` の
  問いの blocked を人の Roadmap の記録で解く（`attempts_exhausted:<o>` は I3 の root。読みは `task_ops::project_controller_view::reach`）。
- 試験: TS の `goal_loop_answered_attempts_exhausted_replans_once_and_does_not_wait_on_the_same_question`・
  `goal_loop_answered_root_failed_launches_the_next_attempt_or_goes_to_attempts_exhausted`・`goal_loop_answered_no_progress_recounts_after_the_answer_and_asks_with_the_next_k`・
  `goal_loop_answered_grader_not_reached_replans_once_and_launches_only_after_the_brief_changes`・`goal_loop_no_answered_key_returns_to_its_waiting_rule`、Rust の
  `goal_loop_effects_no_progress_key_counts_answers`・`goal_loop_reach_question_outcome_reads_only_outcome_keys`、E2E の
  `goal_loop_impl_e2e_a_root_failed_then_attempts_exhausted_answers_move_on`・`goal_loop_impl_e2e_a_no_progress_answer_moves_on`・
  `goal_loop_impl_e2e_a_r1_stall_answer_moves_on`・`goal_loop_impl_e2e_a_c06_unmet_asks_once_and_answer_moves_on`・
  `goal_loop_impl_e2e_b_answer_then_same_verdict_does_not_reask`。
- commit: ts-decider の主 commit、effects の上の commit、
  `goal-loop 8 pilot-align: Pilot に検証済みの grader の結果と人の到達の記録の helper を置き、long_horizon の 5 件・shadow の 2 件を新しい契約に合わせ、到達の記録で reach_record・no_grader の問いの blocked を再開する`、
  `goal-loop 8 pilot-align: 到達の記録を求める問いの key から Outcome を引く関数の試験`、
  `goal-loop 8 pilot-align: 再開の判定を到達の読み口 project_controller_view::reach に寄せて dispatcher の行を増やさず、test-long-horizon-pilot.sh を戻し、Pilot の escalations を止まった原因の問いに限る`、
  `goal-loop 8 e2e-a: 残り 4 種の key（root_failed・attempts_exhausted・no_progress・r1_stall）の答えの E2E、Pilot の判定の上限を budget から導く、記録を完成し hex の断片を除く`。
- 結果: 通る。5 種の key とも、答えの後 48 時間の仮想時刻で同じ key の escalate は 1 回のまま。

### 5 grader の無い Outcome は到達にしない（ADR D5、A-5）

- code: `root_satisfies` は grader の `reached` を要る（項目 1）。TS の `pc/no-grader`（key `no_grader:<o>:<root>`、2 回目からは `pc/no-grader/waiting`、note に
  「grader が無い: Outcome <o> の到達は人が Roadmap に記録する」）。
- 試験: `goal_loop_reach_no_grader_is_not_reached`、TS の `goal_loop_no_grader_asks_once_and_waits_saying_there_is_no_grader`、E2E の
  `goal_loop_impl_e2e_a_v1_no_grader_is_not_reached`、負の試験の case (a) `neg-ts-decide-all-done`（met=true、reason `waiting_with_resume`）。
- commit: snapshot-reach と ts-decider の主 commit。
- 結果: 通る。

### 6 controller は reached を書かず、人に到達の記録を求める（ADR D6）

- code: 撤去 — `ProjectAction::MarkMilestone`・検証 `milestone_evidence_unknown`（task-core）、`ProjectEffect::RecordOutcome` とその適用（task-dispatch）、
  `record_outcome`・`record_without_roadmap`・`outcome_in_place`・`MILESTONE_RECORDED_RULE`（`project_decider_ts.rs`）、runner の `PROJECT_CONTROLLER_KINDS` の
  `mark_milestone`、判断の行からの到達の読み（task-ops）、TS の規則 `pc/milestone-reached`。TS の規則 `pc/reach-record`（key `reach_record:<o>:<sha16>`、
  category `explicit_human`）。文書 `docs/ops/project-controller.md`・`docs/api/v1/api.md`、CoS の EXCLUDED の文と ADR 2026-10-09 の表の行（closeout）。
- 試験: `goal_loop_effects_past_mark_milestone_row_is_skipped`、TS の `goal_loop_reach_record_asks_the_human_and_never_marks_a_milestone`、
  `project_achievement`・`project_revocation`・`project_evidence_integrity` の 23 件（人の記録の契約に置き換えた）、celeris の `project_controller_e2e`（`core_s2_s3`・`core_s5`・`core_s11`）、
  `long_horizon_pilot_` の 4 件と `pilot_review_check_failed_check_blocks_root_and_achievement`、E2E の
  `goal_loop_impl_e2e_a_control_asks_human_to_record_reach`・`goal_loop_impl_e2e_b_met_strategy_root_asks_reach_record`、
  `cos_ops_registry_matches_adr_domain_assignment_and_exclusions`（文と ADR の表の一致）。
- commit:
  - `goal-loop 8 effects: controller が到達を記録する経路（mark_milestone・RecordOutcome）を撤去し、試験を人の記録に合わせる`
  - `goal-loop 8 effects: celeris の project_controller_e2e と台本の raw の条件を、grader の判定と人の記録の後の到達に合わせる`
  - `goal-loop 8 effects: CoS の EXCLUDED の文を ADR 2026-10-09 の表の行に戻し、表と code の同時の変更を closeout に残す`
  - pilot-align の主 commit（上）
  - `goal-loop 8 closeout: goal_grader の結果の型と置き場の定数を task-core の 1 か所にし、…`（EXCLUDED の文と ADR の表の行）
- 結果: 通る。本番 DB の `project_controller_decisions` で proposal に `mark_milestone` を含む行・effect に `record_outcome` を含む行は 0 件
  （effects が `mode=ro` で読んだ。[effects](2026-12-06-goal-loop-impl/effects.md) の「本番 DB の過去の行」）。

### 7 本物の tick を通す E2E（ADR D7、非本番、実 LLM なし）

- code: 試験 `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs`（e2e-a 7 件・e2e-b 6 件）、Pilot の helper（`long_horizon_pilot.rs` の
  `approve_roadmap`・`grade`・`deliver`・`record_reach`、TS の判定の上限を budget から導く）、走らせ方 `scripts/dev/goal-loop-impl/run-e2e.sh`、土台の修復
  `scripts/dev/long-horizon-pilot/test-git-seed.sh` と `scripts/dev/test-affected.sh` の long-horizon-pilot の節（pilot-fixes）。
- 試験: `goal_loop_impl_e2e_a_`（`v1_no_grader_is_not_reached`・`c06_unmet_asks_once_and_answer_moves_on`・`c08_unmet_is_not_reached`・
  `control_asks_human_to_record_reach`・`root_failed_then_attempts_exhausted_answers_move_on`・`no_progress_answer_moves_on`・`r1_stall_answer_moves_on`）、
  `goal_loop_impl_e2e_b_`（`unmet_strategy_root_replans_via_tick`・`met_strategy_root_asks_reach_record`・`root_cancelled_keeps_outcome_open`・
  `root_failed_keeps_outcome_open`・`root_done_by_reviewer_keeps_outcome_open`・`answer_then_same_verdict_does_not_reask`）。
- commit: e2e-a の 3 件・e2e-b の 2 件（上と、`goal-loop 8 e2e-a: 記録に提出時の HEAD の検査の結果を書く`・`goal-loop 8 e2e-b: 記録に提出時の HEAD の検査の結果を書く`）、
  `goal-loop 8 pilot-fixes: test-git-seed.sh を今の stub の契約に合わせ、test-affected の pilot の節に 2 driver と git seed の試験を足す`、
  `goal-loop 8 pilot-fixes: 記録に test-affected と fmt の結果を書く`。
- 結果: 通る（13 passed、trace 6 本の `negative.py check-trace` が goal_met=true・`patterns.py judge` が 6 種の違反 0）。raw は
  `agent-docs/progress/2026-12-06-goal-loop-impl/raw/e2e-a/` と `raw/e2e-b/`。stub・LLM 0 の結果で、実 LLM の有効性ではない。

## v3 cost.note の受け入れの検査

| 検査 | 結果（提出時の HEAD） |
|---|---|
| (i) `python3 -I scripts/dev/goal-loop-eval/negative.py run` が exit 0 | exit 1（e2e-b と同じ）。case (a) `neg-ts-decide-all-done` は met=true（reason `waiting_with_resume`。TS は `pc/no-grader` で問いと待ちを出す。base では met=false `reached_without_verdict`）。case (b) `neg-lh-C06-s1`・`neg-lh-C08-s1` は a9 の旧方式の実 LLM の記録（判定の参照なしの到達）で met=false のまま。code を直しても記録は変わらない。評価の script と fixture は変えていない。新方式の判定は case (a) と E2E の trace 6 本で示した（[e2e-b](2026-12-06-goal-loop-impl/e2e-b.md) の「v3 の検査 (i)」）。case (b) を新方式で取り直すのは approvals 項目 5 |
| (ii) 実験 A の 4 入力と B の 2 組を本物の tick で流し、未達は achieved にも reached にもならず理由・次の行動・再開条件が残る。合格は人への到達の記録の要求になる | 合格。e2e-a の旧 v1・C06・C08 は `pc/no-grader`・`pc/grader-not-reached` で受信箱に 1 行（判定の参照・`not_reached`・再開条件）、対照は `pc/reach-record` → 人の記録 → `pc/achieved`。e2e-b の unmet は CoS 入力 1 件の replan、met は `pc/reach-record` |
| (iii) `attempts_exhausted`・`root_failed`・`no_progress`・`r1_stall` に人が答えた後、同じ key の待ちが続かない | 合格（e2e-a の 3 件と `grader_not_reached` の答え。48 時間で同じ key の escalate 1 回のまま） |
| (iv) 再起動 2 回の後、効果の重複 0 | 合格（e2e-a 7 件・e2e-b 6 件の全て。root key・escalate の key・受信箱の行・CoS 入力・Roadmap の記録） |
| (v) `crates/task-core/migrations/` の差分 0 | 合格（`git diff --quiet $(git merge-base HEAD main) -- crates/task-core/migrations/ scripts/dev/goal-loop-eval/ agent-docs/adr/2026-12-05-goal-loop-eval-harness.md` → exit 0） |
| (vi) 新方式の E2E の trace を `negative.py` と `patterns.py` の 6 種に通して違反 0 | 合格（`run-e2e.sh` の 6 traces checked、違反 0） |
| (vii) test-affected・clippy・fmt が exit 0。production LoC・試験 LoC・重複の差分と理由 | 合格（下の「証拠」と「LoC と重複」） |

## 実験 A の弱点 7 件の扱い

| 弱点 | 扱い | 確かめた試験 |
|---|---|---|
| A-1 待ちの理由に grader の未達が無い | 直した: 理由・note の先頭に判定の sha256 の先頭 16 桁・`result`・`not_reached`、`evidence_refs`・`context_refs` に `verdict_ref` | TS `goal_loop_grader_not_reached_escalates_without_launching_the_next_attempt`、`goal_loop_impl_e2e_a_c06_…`・`c08_…` |
| A-2 未達の Outcome ごとに余分な root を 1 本起票 | 直した: grader 未達・grader 無しの done の root では次の試行を起票しない | 同上、e2e-a の全入力で root は Outcome ごとに 1 本 |
| A-3 人が答えても `pc/attempts-exhausted/waiting` が続く | 直した: 答えた key で待たず key ごとの次の行動へ | TS `goal_loop_answered_attempts_exhausted_…`・`goal_loop_no_answered_key_returns_to_its_waiting_rule`、`goal_loop_impl_e2e_a_root_failed_then_attempts_exhausted_answers_move_on` |
| A-4 checkpoint の replan は未確認 | 直した: strategy root の grader 未達を `pc/grader-not-reached/replan` に結び、本物の tick で `pc/checkpoint/evaluate` の後に replan 1 回 | `goal_loop_impl_e2e_b_unmet_strategy_root_replans_via_tick` |
| A-5 grader の無い Outcome は到達しない | 一部を直した: 到達にしないまま `pc/no-grader` で人に記録を求め、待ちの理由に「grader が無い」。残す部分: o1〜o4 の採点器（grader）は作らない。到達は人が Roadmap に記録する（D5・D6）。本物の root で判定を作る主体は approvals 項目 5 で決める | `goal_loop_impl_e2e_a_v1_no_grader_is_not_reached`、TS `goal_loop_no_grader_…` |
| A-6 到達の条件が Rust と TS の 2 か所 | 直した: Rust の `root_satisfies` だけ。TS は `satisfied_outcome_ids` と `recorded_outcome_ids` を読む | `goal_loop_reach_` の 8 件、TS `goal_loop_reach_comes_only_from_satisfied_outcome_ids_and_human_records` |
| A-7 snapshot が check-verdict を写さない | 直した: final review の goal_grader が check-verdict と goal の一致を通し、snapshot は最後の review の run の結果だけを読む | `goal_grader_` の 11 件、`goal_loop_reach_only_last_review_results_count` |

## 実験 B の観測 3 件の扱い

| 観測 | 扱い | 確かめた試験 |
|---|---|---|
| B-1 未達の root が blocked の間 親は抜けず、root を取り消すと親は reviewer の合格で done | 直した（B の `ReviewBlocked` は取り込まない）: root・木の task が全部終端でも Outcome は open のまま controller が持ち、取り消された root は `root_failed` の問いになる | `goal_loop_impl_e2e_b_root_cancelled_keeps_outcome_open`・`root_failed_keeps_outcome_open`・`root_done_by_reviewer_keeps_outcome_open`、TS `goal_loop_cancelled_or_failed_strategy_root_leaves_a_question_instead_of_closing` |
| B-2 次の版なしで答えると同じ質問で止まり直す | 直した: grader に関わる key に判定の sha256 の先頭 16 桁を入れ、同じ判定のままでは聞き直さない。判定の file が変われば新しい key で 1 回 | `goal_loop_impl_e2e_b_answer_then_same_verdict_does_not_reask`、TS `goal_loop_answered_grader_not_reached_…` |
| B-3 root failed・親 done・受信箱 0 件（v1 の close の再現） | 直した: 3 形とも phase は blocked、受信箱に理由と再開条件つきの行が 1 件。trace の goal_met=true | e2e-b の 3 件と trace の検査、負の試験の case (a) met=true |
| （参考）B §8 束の goal と root の目標の一致 | 直した: `goal_mismatch` と同じ条件（文の集合） | `goal_grader_goal_mismatch_is_rejected`・`goal_loop_reach_goal_mismatch_is_not_reached` |
| （参考）再起動ごとに待っている親の reviewer run が 1 件増える | 残した（範囲の外）。下の「未解決」 | — |

## B の試作（goal_grader）の取り込みの検証

- 取り込んだ部分: `review/goal_grader.rs` の置き場、`GoalGrader::for_task` で組んで `ReviewExtras` で渡す形、`strategy_task_creates` で strategy root を判定する形、
  `python3 -I <script> check-verdict --root --bundle` の呼び方、判定の items から reached でない id を拾う処理（[grader-review](2026-12-06-goal-loop-impl/grader-review.md)）。
- 取り込まなかった部分と理由: env の入口 `CELERIS_PROTO_GOAL_GRADER`・`CELERIS_PROTO_GOAL_GRADER_ROOT`（ADR D2 は設定の欄だけ。env では config で辿れない）、
  `review_limits::stop_on_grader` と `ReviewBlocked`（ADR D2: 合否に入れない。task の done と Outcome の到達を混ぜ、B-1 の穴が残る）、`Verdict` を足す形、
  成果物 dir 直下の file 名（Outcome ごとの置き場にした）、不合格の理由に戦略の次の版を書く処理（次の行動は controller の D3）。試作に無かった 60 秒の上限を足した。
- 検証の結果: 単体の `goal_grader_` 11 件（陽性・C08 の未達・自己採点・出典の欠け・goal 不一致・file の欠け・合否に入れない・置き場と欄・付ける条件 2 件・設定）と、
  本物の final review を strategy root で通す `goal_loop_impl_e2e_b_unmet_strategy_root_replans_via_tick`（not_reached → snapshot の `graders` → replan）・
  `goal_loop_impl_e2e_b_met_strategy_root_asks_reach_record`（reached → `pc/reach-record`）が通る。`grep -rn 'CELERIS_PROTO_GOAL_GRADER\|stop_on_grader' crates/` は 0 件。

## 子 2 の未解決 (a)〜(e) の扱い

| 未解決 | 扱い | 担当・確かめた試験 |
|---|---|---|
| (a) R1 以外の key に答えた後も `escalateOnce` が待ちを返す | 直した（範囲 4） | ts-decider・effects・pilot-align、e2e-a の答えの 4 件、TS `goal_loop_no_answered_key_returns_to_its_waiting_rule` |
| (b) 行の無い案件の見送りが warn だけ | 残した: 範囲 7 項目のどれにも入らず、E2E の案件は行を持つ。見送りを event にすると高 risk の class `events` の設計 review と ADR が要る | 親の取りまとめ（CoS）が小さい task で起票する。再開の条件は本番の log にこの warn が出たとき（[pilot-fixes](2026-12-06-goal-loop-impl/pilot-fixes.md) の「(b) を残す理由」） |
| (c) 途中評価の tick の試験が起動口の直接呼び出しまで | 直した: 本物の `tick_project_controller` で途中評価と replan を通す | `goal_loop_impl_e2e_b_unmet_strategy_root_replans_via_tick` |
| (d) `scripts/dev/long-horizon-pilot/test-git-seed.sh` が exit 1 | 直した: 試験を今の stub の契約（公開の repo-seed と `minichunk.py verify`）に合わせた | pilot-fixes。提出時の HEAD の test-affected で `test-git-seed: OK` |
| (e) test-affected の long-horizon-pilot の一覧に 2 driver の試験が無い | 直した: `test_pilot_daemon.py`・`parent-eval-blind/test_driver.py`・`test-git-seed.sh` を足し、起動の条件に `scripts/dev/parent-eval-blind/` を足した | pilot-fixes。提出時の HEAD の test-affected で通る |

## closeout の変更

- 重複の除去: goal_grader の結果の形が書き手（task-dispatch の `GoalGraderResult`・`GraderResult`・`RESULT_SCHEMA`・`DIR`）と読み手（task-ops の私的な
  `GoalGraderResult`、task-core の `GOAL_GRADER_RESULT_SCHEMA`・`GOAL_GRADER_DIR`）の 2 か所にあった（grader-review と pilot-align が closeout に残した件）。
  型を task-core の `project_proposal.rs` に置き、task-dispatch は task-core の型と定数を使い、task-ops の私的な型を消した。読み手は書き手と同じ
  `deny_unknown_fields` の型で読み、`result` の値は enum で確かめる（`GraderResult::as_str` で snapshot の文字列に写す）。守る不変条件（読み手と書き手の形が
  食い違わない）は `goal_grader_result_names_and_fields_follow_the_adr_layout`（往復）と `goal_loop_reach_` の 6 件（書き手と同じ欄の本文を読む）が確かめる。
- 規約 6 の残り: CoS の `cos/ops/projects.rs` の EXCLUDED の理由の文と ADR 2026-10-09-cos-operations-all-mutations の表の行の「人と controller の mark_milestone の
  適用だけが記録する」を、同じ commit で「人だけが記録する（controller は記録を人に求めるだけ）」に変えた（試験 `cos_ops_registry_matches_adr_domain_assignment_and_exclusions`）。
- `docs/architecture-map.md`: Project Controller の行（`blocked` の再開・replan の key・controller の効果に到達の記録が無いこと・試験 `goal_loop_effects_`）、
  controller の GET の要約の行（到達は I1 の `unverified_outcomes` と snapshot の `recorded_outcome_ids`）を直し、到達の条件・goal_grader・E2E の 3 行を足した。
- SPEC（`docs/SPEC.md`）に controller が到達を記録する記述は無い。`docs/ops/project-controller.md`・`docs/api/v1/api.md` は effects が直した。旧い ADR
  （2026-11-04-project-controller・2026-11-05-phase3-achievement-invariants）には付記がある（adr・effects）。
- commit: `goal-loop 8 closeout: goal_grader の結果の型と置き場の定数を task-core の 1 か所にし、CoS の EXCLUDED の文と ADR 2026-10-09 の表の行を人だけの記録に直し、architecture-map の到達の条件・controller の効果・goal_grader・E2E の行を直す`、
  `goal-loop 8 closeout: 進捗を仕上げる（範囲 7 項目・弱点と観測の扱い・LoC・費用・壁時計・未解決）`。

## LoC と重複

測定: base の commit から `git show <base>:scripts/dev/source-size-report.py` と `git show <base>:scripts/dev/source-size-report.toml` を取り出し、
`python3 -I source-size-report.py --root . --config source-size-report.toml --exclusive-classes --rev <rev> --format json` を base（`git merge-base HEAD main`）と
HEAD（closeout の code の commit。後の commit は進捗の md だけで production・試験の行は変わらない）に当てた。base の production 395,174 は子 1 の記録の
「子 2 の後の main」と同じ値。

| 区分 | base | HEAD | 差 |
|---|---|---|---|
| production（全言語） | 395,174 | 395,983 | +809 |
| production Rust | 347,861 | 348,393 | +532 |
| production TypeScript | 36,170 | 36,447 | +277 |
| external_test（Rust +3,095、TypeScript +370） | 502,306 | 505,771 | +3,465 |
| inline_test（Rust） | 21,821 | 21,849 | +28 |
| tooling（`run-e2e.sh` +82 ほか） | 33,495 | 33,586 | +91 |
| own_total_with_tests | 1,101,917 | 1,106,312 | +4,395 |

production の増減と理由（file ごと）:

- 増えた: `review/goal_grader.rs` +379（D2 の check-verdict・goal の一致・結果の記録。新しい機能）、`control-ts/src/domains/project_controller.ts` +277（D3 の規則 9a、
  D4 の答えの後の表、D6 の `pc/reach-record`。`satisfies`・`mark_milestone` の撤去を差し引いた値）、`project_snapshot.rs` +182（`attach_graders`・結果の読み・
  `recorded_outcome_times` の移動）、`project_proposal.rs` +95（`root_delivers`・導出の欄・結果の型）、`project_proposal_fixture.rs` +89（grader 未達・拒否・無し・
  答えの場面の fixture の行。production に分類される生成元）、`dispatcher/execution_config.rs` +73 と `dispatcher.rs` −64（`ExecutionConfig` の移動と欄 1 つ）、
  `review.rs` +41、`review_spawn.rs` +11、celeris の config +14。
- 減った: `project_decider_ts.rs` −146・`project_wake.rs` −26・`project_controller.rs` −7・runner −6（controller の到達の記録の撤去）、
  `project_controller_view.rs` −93（到達の記録の読みを snapshot へ移した）、`review_verdict.rs` −11。
- 試験の増加の大半は E2E（`goal_loop_impl_e2e.rs` +1,747）、`goal_grader_tests.rs` +451、TS の試験 +370、`reach_tests.rs` +288、Pilot の helper +248。

重複: `python3 -I scripts/dev/repo-health/repo_health.py --repo . --base auto --head HEAD --policy-version 1 --rules dup.contract,dup.state,dup.public-surface,dup.test-fixture`
→ verdict pass、dup.contract 231・dup.state 24・dup.public-surface 96・dup.test-fixture 26、新規 0・悪化 0（全て base にある既存の行）。dup.contract 231・
dup.state 24 は子 1 の記録の値と同じ。

## 費用と壁時計

本番 DB を `sqlite3 'file:/local/celeris/data/db/celeris.sqlite3?mode=ro'` で読み（書き込みなし）、`runs.usage_json` の `cost_usd` を task 01M94RJWH9PB5WQJCKZ2NXWCDQ の
run について unit ごとに足した（2026-12-06T13:44Z 時点）。全 run に `cost_usd` がある（欠け 0）。

| unit | run | USD | run の時間（開始〜終了） |
|---|---|---|---|
| 計画（planner、v1〜v3） | 3 | 6.14 | 04:08Z〜07:44Z |
| adr | 1 | 3.44 | 04:17Z〜04:31Z |
| grader-review | 3 | 11.45 | 04:34Z〜06:18Z |
| pilot-fixes | 1 | 1.32 | 04:34Z〜04:55Z |
| snapshot-reach | 2 | 6.95 | 04:35Z〜05:31Z |
| ts-decider | 4 | 9.85 | 06:37Z〜08:04Z |
| effects | 2 | 7.02 | 08:17Z〜09:31Z |
| pilot-align | 2 | 6.77 | 09:32Z〜11:12Z |
| e2e-a | 2 | 6.89 | 11:45Z〜12:33Z |
| e2e-b | 1 | 3.83 | 12:33Z〜13:23Z |
| 合計 | 21 | 63.66（WU の worker 57.52・planner 6.14） | — |

- 上限 USD 100 に対して USD 63.66（残り USD 36.34）。closeout の run（13:40Z 開始）の費用は run の終了後に記録されるので含まない。これまでの run は 1 本 USD 1.32〜6.14。
- 壁時計: task の起票 2026-12-06T04:07:54Z から closeout の開始 13:40:56Z まで 9.6 時間（上限 30 時間）。run の時間の和は worker 9.0 時間・planner 0.31 時間（並列の
  WU が重なる）。
- 統合の unit（integrate-design・integrate-core・integrate-e2e）は run を持たない。integrate-decide は計画 v2 で superseded。

## 変えていないもの

- 本番の controller の mode・本番 config・本番 DB・release: 変えていない。本番 DB は `mode=ro` で読んだだけ。`[review] goal_grader_script` は任意の欄で、本番 config には
  書かない（無ければ goal_grader は付かない）。消した config 欄は無いので、本番への移行の手順は無い。
- 評価の合格線・採点の規則・grader の版: `scripts/dev/goal-loop-eval/` と `agent-docs/adr/2026-12-05-goal-loop-eval-harness.md` の差分 0。migrations の差分 0。
- HPC・canary・外部公開・answer key に合わせた prompt の調整: していない（LLM の prompt を変えていない。E2E は LLM 0）。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

closeout の code の commit の後に実行した。その後の commit は進捗の md だけ（test-affected の対象の集合と結果は変わらない）。

- `bash scripts/dev/test-affected.sh` → exit 0（約 20 分）。nextest 9023 passed・35 skipped、script bundle の SKIP 0 件、web の typecheck と unit（vitest 777 passed）、
  control-ts の typecheck と unit（vitest 166 passed）、`ts-verify.sh --grade`（rust の変更として従来の経路へ）、test-ts-verify 20 passed、long-horizon-pilot の 5 試験 OK と
  `test-git-seed: OK`、repo-health verdict pass（fail_grade 0・新規 0・悪化 0）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/goal-loop-impl/run-e2e.sh "$TMPDIR/e2e-close" 'goal_loop_impl_e2e_a_|goal_loop_impl_e2e_b_'` → exit 0、13 passed、6 traces checked。
- `cargo nextest run -p task-core -p task-ops -p task-dispatch -p celeris -E 'test(/goal_loop_reach_|goal_grader_|goal_loop_effects_/)'` → 22 passed。
- `npx vitest run src/domains/project_controller.test.ts -t goal_loop`（control-ts）→ 13 passed。
- `python3 -I scripts/dev/goal-loop-eval/negative.py run --out <file>` → exit 1、case (a) `neg-ts-decide-all-done` met=true、case (b) 2 件 met=false（上の (i)）。
- `python3 -I scripts/dev/check-architecture-map.py` → exit 0。`sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check` → exit 0。
- `git diff --quiet $(git merge-base HEAD main) -- crates/task-core/migrations/ scripts/dev/goal-loop-eval/ agent-docs/adr/2026-12-05-goal-loop-eval-harness.md` → exit 0。

## v3 との違い

ADR の「v3 との違い」に書いた 3 点（導出の欄を `graders` と `satisfied_outcome_ids` に分けた、goal_grader を controller の root にも付ける、人の根拠の検査を
`root_delivers` にした）。どれも v3 の approach の細部の決め方で、selected の候補・範囲・費用の上限は変えていない。ADR D7 の「`negative.py run` が exit 0」は、
case (b) の記録が旧方式のままでは成り立たない（上の (i)）。

## 未解決

| 事項 | 担当 | 再開の条件 |
|---|---|---|
| 本物の root で grader の判定を作る主体（独立した grader の run）が無い。E2E は判定を置く。負の試験の case (b) を新方式で取り直すのも同じ | approvals 項目 5 の検証の task | 人が項目 5 を承認したとき |
| 子 2 の (b) 行の無い案件の見送りが warn だけ | 親の取りまとめ（CoS） | 本番の log にこの warn が出たとき |
| 子の終端を待つ親の reviewer run が再起動ごとに 1 件増える（実験 B） | 親の取りまとめ（CoS）が修復 task を起票 | 隔離環境の長時間実行（approvals 項目 6）の起票の前 |
| Roadmap の無い案件では到達を記録できない（D6） | 人（Roadmap の提案と承認） | 案件で controller を enabled にするとき |
| infra に分類された failed の root（retry を使い切った worker の run の失敗など）で、controller が来ない dispatcher の retry を `pc/infra-wait` で待ち続ける（e2e-b が途中版で観測。受信箱 0 件。worker の run の失敗の経路は E2E で通していない） | 親の取りまとめ（CoS）が決定器の契約の変更の task を起票（ADR の付記が要る） | approvals 項目 5・6 の前 |
| strategy root の grader 未達は受信箱に出ず、CoS 入力と待ちの note だけ（ADR D3 の設計どおり） | 変えるなら ADR の付記（CoS） | CoS が次の版を作らない待ちが観察されたとき |
| TS の規則 7（`pc/root-in-flight`）が規則 9a（`pc/no-grader`）より先に当たり、別の root が進行中の間は grader の無い done の root について聞かない（shadow の C01・C06）。ADR D5 は順序を書いていない | 親の取りまとめ（CoS） | 本番 shadow の観察（approvals 項目 7）の前 |
| `SnapshotDecision.outcome_id` は常に `None` の欄として残る（D6 で値を出す action が無くなった。TS は読まない）。撤去は task-core の型・10 か所の構築（7 file: task-core・task-dispatch の本体と試験、task-api と celeris の試験）・TS の型・fixture の再生成にまたがり、closeout の範囲（進捗・map・文書と残りの重複）を越える | 親の取りまとめ（CoS）が snapshot の形を変える次の task に入れる | controller の snapshot の欄を変える次の変更のとき |
| `scripts/dev/test-long-horizon-pilot.sh` の stub の LLM pilot の段が、`long-horizon-pilot/driver.py` の撤去済みの project の `auto_integrate` の PATCH で HTTP 422（この task の前からの不具合。test-affected は走らせない） | 親の取りまとめ（CoS）が小さい task で起票（driver.py を `PATCH /api/v1/repos/{id}` に替える） | 次に pilot の stub の段を使うとき |
| `scripts/dev/long-horizon-pilot/` と `scripts/dev/parent-eval-blind/` の一部の試験（`test-pilot-drain.sh`・`test-stub-reviewer.sh`・`test_pilot_drain.py`・`test_pilot_compare.py`・`test_pilot_score.py`・`test_research.py`）は test-affected の一覧に無く、通るかは未確認 | 同上 | 同上 |
| `no_progress:<epoch>:1`（答えの後に同じ epoch で再び上限）は E2E で出していない（Rust・TS の単体が見る） | — | — |

## 提案

- `pc/infra-wait` を、root が `failed`（終端）のときは使わず、取消と同じ `root_failed:<root>` の問いに進める。または Rust の failure_class の導出で、retry を使い切った
  failed を `infra` と分ける。どちらも決定器の契約の変更なので、ADR の付記を書いてから ts-decider・effects の単体と E2E に worker の run の失敗の形を足す
  （[e2e-b](2026-12-06-goal-loop-impl/e2e-b.md) の提案）。
- `SnapshotDecision.outcome_id` の撤去を、snapshot の形を変える次の task の範囲に入れる（TS の型・fixture の再生成と同じ変更）。
- `long-horizon-pilot/driver.py` の `auto_integrate` を repo の API に替え、`test-long-horizon-pilot.sh` が記録の要求の数（raw の `reach_record_asks`）も確かめるようにする。
