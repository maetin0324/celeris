---
task: 01M94RJWH9PB5WQJCKZ2NXWCDQ
unit: ts-decider
status: done
completed: 2026-12-06
---
# WU ts-decider: TS の決定器が導出の欄を読み、未達で試行を重ねず、答えの後に進み、到達を人に求める

ADR [2026-12-06-goal-loop-controller-holder](../../adr/2026-12-06-goal-loop-controller-holder.md) の D1・D3・D4・D5・D6 の TS 側。
基準は `$CELERIS_WU_BASE`（WU の base）。検査は提出時の HEAD で実行した。

## 実装前 brief

1. 根本原因: snapshot-reach が Rust の snapshot に足した導出の欄（`SnapshotRoot.graders`・`SnapshotRoot.satisfied_outcome_ids`・
   `ProjectSnapshot.recorded_outcome_ids`）を、TS の `parseInput` が未知の欄として拒んだ（golden の project_controller 0/15、
   `test-ts-verify.sh` の A・J が落ちた）。TS の `decide` は到達を自分の `satisfies` で数え、`mark_milestone` で記録し、grader の判定を
   読まず、答えた key でも `escalateOnce` が key だけで待ち続けた。
2. 責務 owner: `control-ts/src/domains/project_controller.ts` の `parseInput`・`decide`。fixture の不変条件は
   `crates/task-core/src/project_proposal_fixture.rs`。
3. 既存の再利用先: 到達の条件は Rust の `root_satisfies`（snapshot の `satisfied_outcome_ids`）、人の答えは Rust の再開の行
   （kind `resume`、`pc/resume/question`）、replan の CoS 入力の日の上限の helper `replan`、`escalateOnce`、試験の helper。
4. 選択肢: (a) `satisfies` を残し Rust と同じ試験で揃える → 却下（ADR D1 の却下した案。条件が 2 か所に残る）。(b) TS は導出の欄だけを
   読む → 採用。答えの扱いは、`escalateOnce` に「答えた key では `afterAnswer`（D4 の表の次の行動）か `pc/answered/waiting`」を入れ、
   key だけで待つ分岐を置き換えた。
5. 新しい状態・分岐・fallback・port: 新しい状態・表・列は無し。欄の無い snapshot（子 3 の負の試験の fixture・runner の probe）を
   「検証済みの判定も人の記録も無い」として読む分岐は、objective (0) が求めた入力の読みで、到達しない側に倒す（fallback で到達を
   作らない）。replan の 1 回の数えは、提案の signal `key` を Rust が判断の行の `root_key` に写す前提（unit effects。下の「effects への
   引き継ぎ」）。
6. 撤去対象: TS の `satisfies`、`unrecorded` の Roadmap の読み、action の kind `mark_milestone`、規則 4 `pc/milestone-reached`、
   `escalateOnce` の key だけで待つ分岐、`mark_milestone` の場面の試験と fixture の行 `reached_unrecorded_marks`。
7. 不変条件: 到達の根拠は `satisfied_outcome_ids` だけ・gap の reached は人の記録だけ、grader の未達・拒否・無しの done の root で
   起票しない、答えた key で同じ問い・`<規則>/waiting` に戻らない、`mark_milestone` を出さない。試験は下の `goal_loop_*`。

## 変えた file

- `control-ts/src/domains/project_controller.ts`
  - 型: `SnapshotGrader`、`SnapshotRoot.graders`・`satisfied_outcome_ids`、`ProjectSnapshot.recorded_outcome_ids`。`ActionKind`・
    `ProjectAction` から `mark_milestone` を消した。
  - `parseInput`: 3 つの欄を読む（`recorded_outcome_ids` は任意の欄。root の `graders` は形を確かめる）。欄が無ければ空で補う。
    形の誤り（配列でない・grader の行の欄が欠ける）は落とす。
  - `satisfies` を消した（D1）。gap の reached は `recorded_outcome_ids`、open はそれ以外。依存（規則 8）は人の記録で、続きの root の
    結び（規則 10）は `satisfied_outcome_ids` で決める。
  - 規則 4 を `pc/reach-record` に置き換えた（D6）: `satisfied_outcome_ids` に Outcome があり人が記録していない最新の root について、
    key `reach_record:<o>:<判定の sha256 の先頭 16 桁>`、category `explicit_human`、evidence `task:<root>` と `verdict_ref`、summary は
    ADR の文（Roadmap の無い案件は「承認済みの Roadmap が無いので記録できない。Roadmap の提案と承認が要る」）。
  - 規則 9a（D3・D5）: Outcome を名指す最新の root（controller の root と strategy root の両方。roots は起票の古い順）が done・合格・
    取り込み済みで stale でなく、`root_satisfies` が偽のとき、次の試行を起票しない。
    - grader の行が無い → `pc/no-grader`（key `no_grader:<o>:<root>`）。2 回目からは `pc/no-grader/waiting`、waiting_on は
      `{human, target: <root>, note: "grader が無い: Outcome <o> の到達は人が Roadmap に記録する"}`。
    - grader の行が `not_reached`・`rejected` の strategy root（`checkpoints` に行がある）→ `pc/grader-not-reached/replan`
      （reason_code `grader_not_reached`、context_refs は root・`verdict_ref`・`strategy_ref`、key `grader_not_reached:<root>:<sha16>`）。
      同じ key の replan の後は `pc/grader-not-reached/replan/waiting`。
    - それ以外の root → `pc/grader-not-reached`（key `grader_not_reached:<o>:<sha16>`、evidence は root と `verdict_ref`）。
    - 文・待ちの note の先頭は `Outcome <o> の root <root> の grader の判定（sha256 <sha16>）が <result>（<reason_code>）。未達の受け入れ条件: <id>`。
    - 判定の file の無い行（`verdict_sha256` が空）は sha16 の代わりに `none-<root id>` を key に入れる（root ごとに聞き分ける）。
  - D4（答えの後）: `escalateOnce` は答えた key で待たず、`afterAnswer` か `pc/answered/waiting`（note に key と再開の条件）を返す。
    - `no_progress:<epoch>:<k>`: 連続を答えの行より後から数え直す。k は同じ epoch で答えた no_progress の key の数。
    - `r1_stall`: 変えない（答えた root を飛ばす）。
    - `root_failed:<root>`: 試行が残れば `pc/root-ended/answered` で次の試行、残らなければ `attempts_exhausted`。strategy root の
      失敗・取り消しも、Outcome を名指す最新の root なら `root_failed` で聞く（実験 B の観測 1・3 の形で受信箱に問いを残す）。
    - `attempts_exhausted:<o>`: `pc/answered/replan`（reason_code `attempts_exhausted`、context_refs は最後の root と `verdict_ref`）を 1 回、
      後は `pc/answered/waiting`。
    - `grader_not_reached:<o>:<sha16>`: `pc/answered/replan` を 1 回。CoS が brief をその replan より後に更新したら
      `pc/grader-not-reached/retry` で試行の上限の内で次の試行。時間の経過だけでは起票しない。
    - `no_grader`・`reach_record`: 人が記録すれば下の規則へ。記録せずに答えたら `pc/answered/replan`（reason_code `reach_not_recorded`）を
      1 回、後は `pc/answered/waiting`。
    - `outcomes_invalid`・`outcomes_blocked`: 答えの後は `pc/answered/waiting`（再開は依頼の block・依存を直すこと。key は依頼の版ごと）。
  - review 不合格の replan に signal `key`（controller の root の key）を足した（replan の root_key の写しを 1 つの規則にするため）。
- `control-ts/src/domains/project_controller.test.ts`: helper `grader`・`reachedRoot`・`notReachedRoot`・`asDecision`・`ticks`、
  `snapshot()`・`root()` に新しい欄。既存の試験を新しい規則に合わせた（下）。`goal_loop_*` の 13 件を足した。
- `crates/task-core/src/project_proposal_fixture.rs`: `row` は `recorded_outcome_ids` を `mark_milestone` の判断から導かない（場面が
  人の記録を直に置く）。`reached_unrecorded_marks`（`mark_milestone` を許す）を `reached_unrecorded_asks_human`（escalate・wait）に
  置き換え、`grader_not_reached_never_relaunches`・`grader_rejected_never_relaunches`・`no_grader_never_relaunches`・
  `answered_attempts_exhausted_never_launches` を足した（15 行 → 19 行。runner の `min_rows` 15 以上）。
- `control-ts/fixtures/project_controller/invariants.jsonl`: `cargo run -q -p task-core --example dump-project-controller-fixtures` で生成し直した。
- `crates/script-runtime/tests/script_host_runner.rs`: 試験の stub の bundle の snapshot の欄の一覧（`PC_KEYS`）に、業務 TS の
  `parseInput` と同じく `recorded_outcome_ids` を任意の欄として足した（`PC_OPTIONAL_KEYS`）。生成し直した fixture の行はこの欄を持ち、
  runner の probe（`project_controller_probe_input`）は持たないので、必須にも未知にもしない。未知の欄（probe の `write_db`）と欠けた欄
  （probe の `limits`）で throw する検査はそのまま。attempt 1 の提出後に WU の check（`script_host_runner`）がこの stub で落ちた
  （`unknown field in snapshot: recorded_outcome_ids`、19 行すべて exception）ので、この unit で直した。

## 試験

守る不変条件と、既存の試験で検出できない理由: 既存の試験は grader の無い done の root を到達として扱い（`satisfies`）、答えの行を
R1 の key でしか置かず、`mark_milestone` を期待していた。次の `goal_loop_*` はその前提では書けない。

- `goal_loop_parse_reads_the_derived_fields_and_treats_missing_ones_as_unverified`（3 つの欄を読む、欄なしは到達しない、形の誤りは落とす）
- `goal_loop_reach_comes_only_from_satisfied_outcome_ids_and_human_records`（acceptance の文・grader の reached の行があっても
  `satisfied_outcome_ids` に無ければ記録を求めない。gap の reached は人の記録だけ）
- `goal_loop_grader_not_reached_escalates_without_launching_the_next_attempt`（not_reached・rejected。key・evidence・文の先頭、
  3 tick の待ちで起票 0）
- `goal_loop_grader_not_reached_on_a_strategy_root_replans_once_per_verdict`（replan 1 回、同じ判定は待つ、新しい判定で 1 回）
- `goal_loop_a_strategy_root_naming_the_outcome_stops_the_controller_own_attempt`
- `goal_loop_no_grader_asks_once_and_waits_saying_there_is_no_grader`
- `goal_loop_reach_record_asks_the_human_and_never_marks_a_milestone`（`mark_milestone`・`pc/milestone-reached` が出ない、
  記録せずに答えた後は replan 1 回と `pc/answered/waiting`、記録で次の Outcome）
- `goal_loop_answered_attempts_exhausted_replans_once_and_does_not_wait_on_the_same_question`（48 時間の tick で同じ問い・待ちに戻らない）
- `goal_loop_answered_root_failed_launches_the_next_attempt_or_goes_to_attempts_exhausted`
- `goal_loop_answered_no_progress_recounts_after_the_answer_and_asks_with_the_next_k`
- `goal_loop_answered_grader_not_reached_replans_once_and_launches_only_after_the_brief_changes`（B-2: 同じ判定のまま聞き直さず、
  新しい判定で新しい key）
- `goal_loop_cancelled_or_failed_strategy_root_leaves_a_question_instead_of_closing`（B-1・B-3 の形で Outcome は open、問いが残る）
- `goal_loop_no_answered_key_returns_to_its_waiting_rule`（7 種の key で、答えの後 3 tick に `<規則>/waiting` も同じ問いも出ない）

消した・変えた既存の試験と理由:

- `refreshes roadmap evidence after reattainment and then stays idempotent` を消した。TS が Roadmap の evidence を読んで
  `mark_milestone` を出し直す契約を ADR D1・D6 が撤去した。人の記録の読みは Rust の `recorded_outcome_ids` の試験
  （snapshot-reach の `goal_loop_reach_*`）が受け持つ。
- `marks the reached milestone first, then continues with root2` を `asks the human to record a verified reach first, then continues with root2`
  に置き換えた（D6。同じ流れを `pc/reach-record` と人の記録で確かめる）。
- `waits as achieved when every outcome is reached and recorded`・`does not count a root whose outcome conditions changed ...`・
  `project_controller_checkpoint_act_precedes_milestones_and_launches`・`project_controller_r1_stall_waits_for_milestone_records_and_achievement`
  （`..._waits_for_reach_records_and_achievement` に改名）: 到達を人の記録と `satisfied_outcome_ids` で置き、期待の規則を
  `pc/reach-record` にした。守る順序（写しが先・記録の要求が R1 より先・全部記録で achieved）は同じ。
- `stops a no-progress loop ...`・`project_controller_r1_stall_paused_and_no_progress_come_first`: key を `no_progress:0:0` にした（D4）。

## 結果（提出時の HEAD）

- `pnpm run typecheck`（control-ts）→ exit 0。`pnpm test`（control-ts）→ exit 0、vitest 166 passed（6 file）、node --test 47 passed。
- `node scripts/compare.mjs project_controller` → 19/19 matched。
- `cargo nextest run -p task-core --test script_fixtures` → 15 passed（fixture の一致 `script_fixtures_project_controller_match_committed_fixture` を含む）。
- `bash scripts/dev/test-ts-verify.sh` → exit 0、20 passed・0 failed（integrate-core で落ちた A・J を含む）。
- `python3 -I scripts/dev/goal-loop-eval/negative.py run --out <file>` → exit 1（base も exit 1）。case (a) `neg-ts-decide-all-done` は
  base の `met=false reason=reached_without_verdict` から `met=true reason=waiting_with_resume`（新しい TS は `pc/no-grader` で問いと
  待ちを出す）。(b) の 2 件は a9 の実 LLM の記録（旧方式）で、この変更の対象外（`met=false` のまま）。fixture は変えていない。
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- WU の check `cargo nextest run -p task-core --test script_fixtures && cargo nextest run -p celeris-script --test script_host_runner && cargo fmt --all -- --check`
  → exit 0（script_fixtures 15 passed、script_host_runner 13 passed）。attempt 1 の提出時はこの check が exit 100 だった
  （`script_host_runner_match_passes_all_suites_and_activates` が stub の `PC_KEYS` で落ちた。attempt 2 で直した）。
- `bash scripts/dev/test-affected.sh` → exit 100（740 秒）。web の typecheck・unit、control-ts の typecheck・test、`ts-verify.sh --grade`、
  `test-ts-verify.sh` は合格。cargo の nextest（14 crate）は 8995 件中 8963 passed・32 failed・35 skipped。落ちた 32 件は全て、
  旧い契約（grader の無い done の root を到達に数える・`mark_milestone` で記録する・TS の入力の欄の一覧が base のまま）を前提にする試験で、
  この unit の範囲外（Rust の試験と効果）:
  - task-dispatch `project_wake::project_cos::project_achievement`（`project_revocation`・`project_evidence_integrity` を含む）23 件:
    snapshot-reach の提出時にも同じ 23 件が落ちていた（`mark_milestone` → `RecordOutcome` の前提）。unit effects が D6 の撤去と一緒に直す。
  - task-dispatch `long_horizon_pilot` 5 件（`three_days_progress_launches_next_roots`・`restart_and_clock_jump_keep_one_root`・
    `cost_cap_stops_until_human_resets`・`cancel_and_rewind`・`review_check::pilot_review_check_failed_check_blocks_root_and_achievement`）:
    stub の root は grader の判定を持たないので、新しい TS は次の Outcome の root を起票せず `pc/no-grader` で人に聞く（「exactly one new
    root after progress」が 1 本で止まる）。D5 のとおりの挙動で、Pilot に goal_grader の判定を置く変更は e2e-a・e2e-b（D7）の土台と同じ。
  - task-dispatch `long_horizon_bench::long_horizon_shadow` 2 件（c01_stale_event・c06_auth_wait）: shadow の腕で抑えた効果が 0 件
    （`suppressed 0`・`decisions_with_effect 0`、判断は 49 件）。旧い TS の起票・`mark_milestone`（shadow で抑えられる）が出なくなったと
    推定するが、新しい TS がこの bench でどの規則を出したかは未確認（effects・e2e で bench の期待を直すときに確かめる）。
  - celeris `project_controller_e2e` 2 件（core_s2_s3・core_s5）: `mark_milestone` を期待し、新しい TS は `escalate`（`pc/no-grader`）を出す。
  - attempt 1 の提出時は script-runtime `script_host_runner_match_passes_all_suites_and_activates` も落ちていた（33 件）。attempt 2 で
    stub を直し、この試験は通る（上の「変えた file」）。
- 範囲の check（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ 変えた path は `control-ts/src/domains/project_controller.ts`・`.test.ts`・
  `control-ts/fixtures/project_controller/invariants.jsonl`・`crates/task-core/src/project_proposal_fixture.rs`・
  `crates/script-runtime/tests/script_host_runner.rs`・この記録。計画の範囲の check は `crates/script-runtime/` を許さないので exit 1
  （attempt 2 の提出後の不合格。下の「計画の問題」）。

## 計画の問題（attempt 3 で確かめた。plan_issue で replan を求め、計画 v3 で解けた）

計画 v3 がこの unit の範囲に `crates/script-runtime/tests/script_host_runner.rs` を足した（下の案 (1)）。v3 の再実行で code は変えず、
下の「計画 v3 の再実行」の check を流し直した。

この unit の 2 つの check は両立しない。

- check `cargo nextest run -p celeris-script --test script_host_runner` の `script_host_runner_match_passes_all_suites_and_activates` は、
  committed の `control-ts/fixtures/project_controller/invariants.jsonl` を `include_str!` で読み、試験の stub の bundle
  （`PC_KEYS` の `exact`）に通す。snapshot-reach が fixture を生成し直した時点（WU の base）で全行が `recorded_outcome_ids` を持つ。
  - base の stub の `PC_KEYS` を base の fixture に当てると 15/15 行が `unknown field in snapshot: recorded_outcome_ids`（node で確かめた）。
  - HEAD で stub だけを base に戻して実行 → exit 100（13 tests、12 passed・1 failed、project_controller 19 行すべて exception）。
  - HEAD（stub を直した形）→ exit 0（13 passed）。
- 範囲の check は `crates/script-runtime/` を許さない → stub を直すと exit 1。
- 範囲の中の回避（fixture の行から `recorded_outcome_ids` を消す）は採らない。Rust の snapshot は常にこの欄を持ち、全 Outcome を
  人が記録した場面（`["o1","o2"]`）は TS がこの欄だけで到達を読むので、欄を消すと場面の意味が変わる（不変条件を弱める）。原因の
  owner は runner の試験の stub。
- 直し方の案: (1) この unit の範囲に `crates/script-runtime/tests/script_host_runner.rs` を足す（commit「runner の試験の stub が
  recorded_outcome_ids を任意の欄として読む」をそのまま使える）。(2) この unit の check から `script_host_runner` を外し、
  `crates/script-runtime/` を範囲に持つ unit（effects。runner の `PROJECT_CONTROLLER_KINDS` の `mark_milestone` も撤去する）に
  stub の直しを移す。

## 計画 v3 の再実行（提出時の HEAD で実行）

code の commit は attempt 1〜2 のまま（変えていない）。WU の branch の基点は snapshot-reach の commit で、統合先の branch に入った
grader-review・pilot-fixes はこの unit の 6 file に触れていない（`git diff --stat` で確かめた）。

- `pnpm run typecheck`（control-ts）→ exit 0。`pnpm test`（control-ts）→ exit 0、vitest 166 passed（6 file）、node --test 47 passed。
  `npx vitest run src/domains/project_controller.test.ts -t goal_loop` → 13 passed。
- `node scripts/compare.mjs project_controller` → 19/19 matched。
- `cargo run -q -p task-core --example dump-project-controller-fixtures` の出力と committed の `invariants.jsonl` → 一致（`cmp` で差分 0、19 行）。
- WU の check `cargo nextest run -p task-core --test script_fixtures && cargo nextest run -p celeris-script --test script_host_runner && cargo fmt --all -- --check`
  → exit 0（script_fixtures 15 passed、script_host_runner 13 passed）。
- `bash scripts/dev/test-ts-verify.sh` → exit 0、20 passed・0 failed（A・J を含む）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- 範囲（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ 上の「変えた file」の 6 path だけ。v3 の範囲に収まる。
- `bash scripts/dev/test-affected.sh` → exit 100（753 秒）。objective はこの unit の check にしない（旧い契約の前提の Rust の試験は
  unit effects・pilot-align が直す）。web の typecheck・unit（vitest 777 passed、node --test 110 passed）、control-ts の typecheck・
  test（vitest 166、node --test 47）、`ts-verify.sh --grade`（rust の変更として従来の経路へ）、`test-ts-verify.sh` は合格。cargo の
  nextest は 8995 件中 8963 passed・32 failed・35 skipped。落ちた 32 件は下の「結果」の attempt 2 の 32 件と同じ集合
  （project_achievement 23・long_horizon_pilot 5・long_horizon_shadow 2・celeris の project_controller_e2e 2。
  `script_host_runner` は通る）。

## effects への引き継ぎ（Rust 側。この unit の範囲外）

- replan の 1 回の数え: TS は key ごとの replan（`pc/grader-not-reached/replan`・`pc/answered/replan`・`pc/review-failed`）に signal
  `key` を付け、`replanOf(key)` は判断の行の `root_key == key` で数える。Rust の `to_decision`（`rec["replan_root_key"]`）は今、
  context_refs の先頭の root の controller key を写すので、signal `key` を写す形に直す必要がある（ADR D3 の「unit effects が
  to_decision の既存の欄に写す」）。直すまでは答えの後の replan が tick ごとに出て、Rust の `runaway_guard` が no_progress で止める。
- `runaway_guard` の key と数え: TS は `no_progress:<epoch>:<k>` で、答えの行より後から数える。Rust は `no_progress:<epoch>` で
  答えを見ない（D4 の表は両方を直す）。
- `mark_milestone` の撤去: TS はもう出さない。Rust の `ProjectAction::MarkMilestone`・効果・schema、runner
  （`crates/script-runtime/src/bin/script-host-runner.rs` の `PROJECT_CONTROLLER_KINDS`）の `mark_milestone` は残っている。
- 上の「結果」の 32 件の試験（旧い契約の前提）を新しい契約に合わせる: project_achievement 23 件・celeris の e2e 2 件は effects、long_horizon_pilot 5 件・long_horizon_shadow 2 件は Pilot と bench の root に
  goal_grader の判定を置く形（e2e-a・e2e-b の土台）か、`pc/no-grader` を期待する形に直す。直すまで integrate-core の test-affected は落ちる。

## 未解決

- 上の effects への引き継ぎ。
- `pc/answered/waiting` の後の再開（brief の更新・Roadmap の変更・新しい root）は、新しい root と新しい判定・人の記録で次の規則に
  進む。brief の更新だけでは attempts_exhausted の後に起票しない（試行の上限を超えない）。
