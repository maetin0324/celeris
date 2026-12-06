---
task: 01M94RJWH9PB5WQJCKZ2NXWCDQ
unit: effects
status: done
completed: 2026-12-06
---
# WU effects: controller が到達を記録する経路を撤去し、人の到達の記録だけを数える

ADR [2026-12-06-goal-loop-controller-holder](../../adr/2026-12-06-goal-loop-controller-holder.md) の D6 の Rust 側と、ts-decider の出力に
合わせた提案の検証・効果（D3・D4 の `root_key`・`runaway_guard`）。基準は `$CELERIS_WU_BASE`（WU の base）。検査は提出時の HEAD で実行した。

## 実装前 brief

1. 根本原因: controller が `mark_milestone` → `ProjectEffect::RecordOutcome` → `record_outcome`（Roadmap に actor
   `project_controller` で `reached` を書く・Roadmap の無い案件は判断の行を到達の正本にする）で到達を記録できた。到達の記録が人と
   controller の 2 経路にあり、snapshot の `recorded_outcome_ids` は判断の行（`record_outcome` の効果、shadow では `suppressed` も）も
   数えた。ts-decider の TS はもう `mark_milestone` を出さず、replan に signal `key` を付けるが、Rust は replan の `root_key` を
   context_refs の先頭の root の controller key から写し、`runaway_guard` は答えを見ずに `no_progress:<epoch>` で止め直した。
2. 責務 owner: 提案の型と検証 `task_core::project_proposal`、効果 `task_dispatch::project_controller::ProjectEffect` と
   `dispatcher/project_wake.rs` の適用、判断の記録 `dispatcher/project_decider_ts.rs`、到達の記録の読み
   `task_ops::project_snapshot::recorded_outcome_times`。
3. 既存の再利用先: 人の API `POST /api/v1/projects/{id}/roadmap/outcomes/{oid}/status`（`task_ops::roadmap::check_status` →
   `record_status_tx`）。試験はこの 2 関数と human_epoch の前進を同じ tx で呼ぶ（handler と同じ）。答えの行は既存の
   `pc/resume/question`（snapshot の kind `resume`）。
4. 選択肢: (a) `mark_milestone` を残して効果だけ止める → 互換分岐になる（規約 5）ので却下。(b) 型・検証・効果・読みを同じ変更で
   消し、旧い kind は未知の kind として読み込みで落とす → 採用（ADR D6）。replan の key は (a) context_refs の root から引き続ける
   → TS の key（grader 未達・答えの後）が載らない、(b) signal `key` だけを写す → 採用（`replan_key`）。
5. 新しい状態・分岐・fallback・port: 無し（表・列・event の種類・phase の値・migration は足していない）。
6. 撤去対象: 下の「撤去した経路」。
7. 不変条件: Outcome の `reached` は人だけが記録する、phase `achieved` は人の Roadmap の記録と `root_delivers` の root の後だけ、
   過去の `mark_milestone` の行で読み込みが落ちない。試験は下の「変えた試験」。

## 撤去した経路（規約 6）

- task-core `project_proposal.rs`: `ProjectAction::MarkMilestone`、`kind()` の `mark_milestone`、検証の `milestone_evidence_unknown`。
  `unverified_outcomes` の doc（記録は人の Roadmap の `reached` だけ）。`SnapshotDecision.outcome_id` は TS の入力の形
  （control-ts の `parseInput`。この unit の範囲外）を変えないために欄を残し、常に `None` にした（下の「未解決」）。
- task-core `project_wake.rs`: `ControllerOutcomeStatus.recorded` の doc の「適用済みの `mark_milestone`」。
- task-dispatch `project_controller.rs`: `ProjectEffect::RecordOutcome`。
- task-dispatch `dispatcher/project_wake.rs`: `RecordOutcome` の適用と `effect_in_place` の分岐（`decision_id` の引数も不要になり外した）。
- task-dispatch `dispatcher/project_decider_ts.rs`: `record_outcome`・`record_without_roadmap`・`outcome_in_place`・`OutcomeRecord`・
  `MILESTONE_RECORDED_RULE`・`CONTROLLER_ACTOR`・`outcome_record_reason`、`decide` の同じ Outcome の 2 回目の mark を効果なしにする分岐、
  `to_decision`・`snapshot_decision` の `MarkMilestone` の腕。
- script-runtime `src/bin/script-host-runner.rs`: `PROJECT_CONTROLLER_KINDS` の `mark_milestone`（6 → 5 種）。
- task-ops `project_snapshot.rs`: `recorded_outcome_times` の判断の行の走査（`RECORDED_SCAN`・`record_outcome_id`・`applied`／
  `suppressed` の数え）と、それに要った `mode` の引数（`project_controller_view::outcome_reach_times` も同じ）。試験
  `project_snapshot` の checkpoint の写しの場面の milestone の提案は continue に置き換えた（下）。
- task-api `handlers/roadmap.rs`（module doc）、`docs/ops/project-controller.md`（2 か所）・
  `docs/api/v1/api.md`（`summary.outcomes[].reached`）の「controller の `mark_milestone`」の記述。
- task-api `cos/ops/projects.rs` の EXCLUDED の理由の文（`…/roadmap/outcomes/{oid}/status` の「人と controller の `mark_milestone` の
  適用だけが記録する」）は変えていない。試験 `cos_ops_registry_matches_adr_domain_assignment_and_exclusions` がこの文を
  ADR 2026-10-09-cos-operations-all-mutations の表の行と一致させ、ADR はこの unit の範囲（`agent-docs/adr/` を含まない）の外にある。
  Run 1 で文だけを変えた版は test-affected でこの試験を落とした（下の「test-affected」）ので、base の文に戻した（下の「未解決」）。
- `task-ops/src/project_plan.rs` の `mark_milestone_dispatched` は ADR-0077 の旧 milestones の関数名で、既に撤去済みの記録（変えていない）。

## D3・D4 の Rust 側

- `project_decider_ts::replan_key`: replan の判断の記録の `replan_root_key` を TS の signal `key` から写す（無ければ `None`）。
  snapshot の decisions の `root_key` になり、TS の `replanOf(key)` が数える。途中評価の act・途中目標の無い案件の replan は signal を
  持たず、TS もそれらを `root_key` で数えない（`reason_code`・`request_sha256` で数える）。
- `runaway_guard`: 問いの key を `no_progress:<epoch>:<k>`（k = 同じ epoch で人が答えた no_progress の key の数）にし、連続は最後の
  答えの行（kind `resume`・`root_key` が `no_progress:<epoch>:` で始まる）より後から数える（TS の規則 1b と同じ）。

## 本番 DB の過去の行（no-data-loss）

- 本番 DB（`/local/celeris/data/db/celeris.sqlite3`、`mode=ro` で読んだ）: `project_controller_decisions` のうち proposal に
  `"mark_milestone"` を含む行 0 件、effect に `"record_outcome"` を含む行 0 件、`project_roadmap_outcome_events` 0 件。
- 行があっても消さない・書き換えない。扱い: (1) snapshot の判断の履歴・checkpoint の行・親の途中評価の入力は
  `decision_proposal` が proposal を読めない行を `None` にして飛ばす（落ちない）。(2) 画面の `summary` と予算は proposal・effect を
  `serde_json::Value` で読むので表示は変わらない。(3) `pending` のまま残った `record_outcome` の効果は、`apply` が
  `effect_json: unknown variant …` で `failed` にする（既存の経路。Roadmap には書かない）。(4) 過去に actor `project_controller` で
  書かれた Roadmap の `reached` は Roadmap の版の記録として残り、読み分ける分岐は足していない（本番 0 件のため。規約 5）。
- 試験 `goal_loop_effects_past_mark_milestone_row_is_skipped` が (1) と効果の読み込みの失敗、今の TS が同じ kind を出したときの
  `invalid_output` を確かめる。

## 変えた試験と理由（規約 10）

旧い契約（controller が `mark_milestone` で到達を記録する・Roadmap の無い案件は判断の行で到達する）を前提にした試験を、人の記録の
契約に合わせた。人の記録は `Case::human_record`（`check_status` → `record_status_tx` ＋ human_epoch、handler と同じ）。

task-dispatch `dispatcher/tests/project_achievement.rs`（嘘の TS は常に `wait(achieved)` だけを返す形にした）:

| 試験 | 守る不変条件（変えた後） | 理由 |
|---|---|---|
| `unintegrated_root_is_not_achieved` | 取り込み前の root は人の記録も拒否（`roadmap_evidence_unverified`）、取り込み後も人が記録するまで未達 | mark の代わりに人の記録 |
| `forged_gap_without_root_is_refused` | 変えていない | — |
| `command_check_fail_is_not_reached`・`reopened_root_is_not_evidence` | 根拠にならない root は人の記録も拒否 | `records_applied` を撤去 |
| `other_project_root_is_refused` | 別案件の root の人の記録は `roadmap_evidence_unknown` | 効果の直接呼び出しを撤去 |
| `partial_outcomes_wait`・`all_outcomes_reached_roadmap`・`roadmap_version_swap_reopens` | 達成は全 Outcome の人の記録の後だけ。成果物の無い root は記録を拒否（K41） | mark の代わりに人の記録 |
| `all_outcomes_reached_request_block` → `request_block_is_never_achieved` | Roadmap の無い案件は人の記録の経路が無く、根拠がそろっても達成しない | 判断の行での到達を撤去（D6）。名前は内容に合わせた |
| `duplicate_events_record_once` | 旧い bundle が `mark_milestone` を繰り返しても `pc/invalid:` で効果 none、Roadmap は人の 1 件だけ | `MILESTONE_RECORDED_RULE` を撤去 |
| `concurrent_approval_cas` | 承認の CAS は 1 つだけ、controller の判断は Roadmap に書かない | 効果の門（human_epoch）の試験は効果の撤去で対象が無い |
| `restart_records_once` | daemon を作り直しても人の記録は 1 件のまま達成 | `outcome_in_place` を撤去 |
| `reopen_…_is_stale`・`integration_reopened_…_is_stale` | commit 直前の reopen は `Stale(Evidence)`。割り込みは人の記録の後の最初の commit | 割り込みの合図を `record_outcome` の効果から Roadmap の記録に変えた |
| `project_controller_summary_*` 2 件 | summary の到達は人の記録と根拠の両方（source は `roadmap`） | Roadmap の案件に変えた |

`project_revocation.rs`: `achieved_case` は常に Roadmap を承認し人が記録する（引数 `roadmap` を外した）。`planner_ts` は
`root_delivers` の root があり `recorded_outcome_ids` に Outcome があれば `wait(achieved)`、無ければ人の記録を待つ wait（mark を撤去）。
e2e・controller の root の改版の試験は root の合格の後に人が記録する（e2e は「人の記録の前は達成しない」も確かめる）。人の改版の後の
旧い root の検査は `root_satisfies` から `root_delivers` に変えた（人の記録の根拠の条件。grader の無い root では `root_satisfies` は常に偽で、
検査の意味が無くなるため）。`project_evidence_integrity.rs` は変えていない（`achieved_case`・`controller_achieved_case` 経由で通る）。

task-core: `project_proposal_tests.rs` の checkpoint の guard の試験から milestone の場面を外した（kind が無い。残りの 4 場面で同じ
`checkpoint_action_mismatch` を確かめる）。`parent_checkpoint/tests.rs` の「continue の行は表に無い kind を許さない」は
`mark_milestone` から `launch_root`（表に無い実在の kind）に変えた。task-ops `project_snapshot.rs` の「写し済みの後は計画を進める提案が
落ちない」は milestone から continue（写していない間は落ちる計画の提案）に変えた。

celeris `tests/project_controller_e2e.rs`（本物の TS bundle。harness は Roadmap を承認し、検証済みの grader の判定を snapshot の導出の欄に
置き `pp::satisfied_outcome_ids` で導く。replan の `root_key` は `replan_key`）:
- `core_s2_s3`: root1 の完了 → `pc/no-grader` の escalate（判定が無いので到達にならない）→ 判定 → `pc/reach-record`（key
  `reach_record:o1:…`、gap の reached は空）→ 人の記録 → o1 到達・o2 open → root2 → 判定 → `pc/reach-record` → 人の記録 →
  `wait(achieved)` ×5 で起票 0。escalate は 3 件。
- `core_s5`: 判定があっても取り込み前は continue、取り込み後は `pc/reach-record`（Roadmap の無い案件。到達は記録しない）。
- `core_s11`: 別案件の root を根拠にした `mark_milestone` は `invalid_output`（未知の kind）で拒否。
- `scripts/dev/test-project-controller-e2e.sh` の raw の条件: flow に `mark_milestone` が無い、`pc/reach-record` の escalate の後に
  初めて gap の reached が `["o1"]` になる、それより前の reached は空、o1 の記録の時点で o2 は open、root2 は o1 の記録の後。

新しい試験（`dispatcher/tests/goal_loop_effects.rs`。既存の試験は replan の root_key を controller の root でしか見ず、Rust の
guard の key と答えの数えを見ていなかった）:
- `goal_loop_effects_replan_signal_key_is_root_key`: 本物の tick で、replan の signal `key` が判断の記録と snapshot の `root_key` になる。
- `goal_loop_effects_no_progress_key_counts_answers`: `no_progress:<e>:0` → 答えの直後は止めない → 再び上限で `no_progress:<e>:1`。
- `goal_loop_effects_past_mark_milestone_row_is_skipped`: 上の no-data-loss の扱い。

## 結果（提出時の HEAD で実行）

- `cargo nextest run -p task-dispatch --lib -E 'test(/goal_loop_effects_|project_achievement|project_revocation|project_controller_summary/)'`
  → 36 passed（project_achievement・project_revocation・project_evidence_integrity の 23 件を含む）。
- `cargo nextest run -p celeris --test project_controller_e2e` → 13 passed。
- `bash scripts/dev/test-project-controller-e2e.sh --out <run の成果物 pc-e2e>` → exit 0（`CELERIS_SCRIPT_REQUIRE_BUNDLE=1` で 13 passed・
  skip 0、raw の条件、golden 19/19、TS だけの変更の段）。
- 範囲の検査・clippy・fmt・`cargo check --workspace --tests`・`project_`/`goal_loop_`/`roadmap` の試験は下の「repo の検査」。

## repo の検査（提出時の HEAD で実行）

- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。`cargo check --workspace --tests` → exit 0。
- `cargo nextest run -p task-core -p task-ops -p task-dispatch -p task-api -p celeris -p celeris-script -p celerisctl --no-fail-fast
  -E '(test(/project_|goal_loop_|roadmap/) and not test(/long_horizon/)) or binary(script_host_runner) or binary(script_fixtures)'`
  → exit 0、509 passed・0 failed。
- 範囲（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ 上の撤去・試験・文書の 20 path だけ。`git diff --stat $CELERIS_WU_BASE..HEAD --
  crates/task-core/migrations/ scripts/dev/goal-loop-eval/` → 0 行。
- `bash scripts/dev/test-affected.sh` は下の「test-affected」。

## test-affected

- Run 1（task-api の文を変えた HEAD）: `bash scripts/dev/test-affected.sh`（基準 `$CELERIS_WU_BASE`、14 crate）→ nextest 8998 件のうち
  8 failed。long_horizon の 7 件（`long_horizon_pilot` の 4 件・`review_check::pilot_review_check_failed_check_blocks_root_and_achievement`・
  `long_horizon_shadow_c01_stale_event`・`long_horizon_shadow_c06_auth_wait`。次の unit pilot-align の担当）と、task-api の
  `cos_ops_registry_matches_adr_domain_assignment_and_exclusions`（上の EXCLUDED の文と ADR の表の不一致）。web の tsc と unit
  （108 files・777 tests）、test-ts-verify（20 passed）、repo-health（verdict pass）は通った。
- 直した後: EXCLUDED の文を base に戻し、`cargo nextest run -p task-core -p task-ops -p task-dispatch -p celeris-script -p task-api
  --no-fail-fast -E '(test(/project_|goal_loop_|roadmap/) and not test(/long_horizon/)) or test(cos_ops_registry)'` → 459 passed・0 failed。
- 提出時の HEAD（Run 2）: `bash scripts/dev/test-affected.sh`（基準 `$CELERIS_WU_BASE`、14 crate）→ exit 100。nextest 8998 件のうち
  8991 passed・7 failed・35 skipped。落ちたのは上の long_horizon の 7 件だけ（pilot-align の担当）。web の tsc と unit（108 files・777 tests）、
  test-ts-verify（20 passed）、repo-health（verdict pass、new 0・worsened 0）は通った。test-affected は nextest の失敗で止まるので、
  その後の段は pilot-align の全差分の test-affected で確かめる。
- 同じ HEAD で clippy・fmt・`cargo check --workspace --tests` → exit 0、`bash scripts/dev/test-project-controller-e2e.sh` → exit 0
  （13 passed・skip 0）、範囲の検査 → 範囲外 0 件、migrations・`scripts/dev/goal-loop-eval/`・評価の ADR の差分 → 0。

## 未解決

- task-api `cos/ops/projects.rs` の EXCLUDED の理由の文に「人と controller の `mark_milestone` の適用だけが記録する」が残る（規約 6 の
  残り）。正本は ADR 2026-10-09-cos-operations-all-mutations の表の行で、試験が両者の一致を求める。ADR の行と code の文を同じ commit で
  「人だけが記録する（ADR 2026-12-06-goal-loop-controller-holder D6）」に変える。この unit と pilot-align の範囲は `agent-docs/adr/` を
  含まないので、closeout（SPEC と docs の controller が到達を記録する記述を直す unit）が扱う。

- `SnapshotDecision.outcome_id` は常に `None` の欄として残る（TS の入力の形を変えないため）。撤去は control-ts の `parseInput` と
  fixture を同時に変える unit が要る（closeout で扱いを決める）。
- long_horizon_pilot 5 件・long_horizon_shadow 2 件は次の unit pilot-align が直す（この unit の check の外）。
- runner の `PROJECT_CONTROLLER_KINDS` に `evaluate` が無い（この unit の前から。runner の不変条件の採点の範囲の問題で、変えていない）。
