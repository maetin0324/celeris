---
task: 01M94RJWH9PB5WQJCKZ2NXWCDQ
unit: snapshot-reach
status: done
completed: 2026-12-06
---
# WU snapshot-reach: 到達の条件を Rust の root_satisfies 1 か所にし、検証済みの grader の判定だけを到達の入力にする

ADR [2026-12-06-goal-loop-controller-holder](../../adr/2026-12-06-goal-loop-controller-holder.md) の D1・D5 と D2 の読む側。
基準は `$CELERIS_WU_BASE`（WU の base）。検査は提出時の HEAD で実行した。

## 変えた file

- `crates/task-core/src/project_proposal.rs`
  - `root_delivers`（base の `root_satisfies` の中身: done・`reviewer_passed`・`integrated`・stale でない・Outcome を名指すか acceptance を全部含む）。
  - `root_satisfies` = `root_delivers` かつ `graders` にその Outcome の `result == "reached"` の行。到達の条件の正本はこれだけ。
  - `satisfied_outcome_ids(root, outcomes)`、`SnapshotGrader`、定数 `GRADER_REACHED`・`GRADER_NOT_REACHED`・`GRADER_REJECTED`・
    `GRADER_RESULT_UNREADABLE`・`GOAL_GRADER_DIR`・`GOAL_GRADER_RESULT_SCHEMA`、`goal_grader_result_outcome`（成果物の name から Outcome の id）、
    `goal_grader_verdict_ref`。
  - snapshot の導出の欄（保存しない。`deny_unknown_fields` は残し `#[serde(default)]` なし）: `SnapshotRoot.graders`・
    `SnapshotRoot.satisfied_outcome_ids`・`ProjectSnapshot.recorded_outcome_ids`。
  - `unverified_outcomes`（I1）の第 2 項を `root_delivers` にした（D6。人は grader の無い Outcome も記録できる）。
- `crates/task-ops/src/project_snapshot.rs`
  - `attach_graders(store, workspace_roots, &mut snapshot)` を足した。各 root について `goal_graders` が、root の最後の review の run
    （最後の `ReviewVerdict` の run。reopen・retry で捨てる）が `ReviewCommandChecked` を書いたときだけ、同じ run の `ArtifactProduced`
    （`goal-grader/<o>/result.json`）を root の足回りから読む。file の sha256 が event と違う・読めない・schema・Outcome の id・result の値が違う →
    `rejected`・`result_unreadable`。続けて `satisfied_outcome_ids` を `pp::satisfied_outcome_ids` で導く。足回りの基準で成果物を読む形は
    既存の `checkpoints` と同じ。
  - `build`（`root_row`）は `graders`・`satisfied_outcome_ids` を空で作る。`attach_graders` を呼ばない読み口（人の到達の記録の検査・I1 の
    数え直し・画面の到達。どれも `root_delivers` だけを使う）では、どの Outcome も満たさない（到達にしない側。D5）。
  - `build` が `recorded_outcome_ids` を埋める。到達の記録の読み（`recorded_outcome_times`）を `project_controller_view` からここへ移した。
    Roadmap の evidence の検査は `root_delivers`。
  - `SnapshotContext` と dispatcher の `build_snapshot` の引数は base のまま（欄・引数を足さない）。
- `crates/task-ops/src/project_controller_view.rs`: `recorded_outcomes(snapshot)` は snapshot の `recorded_outcome_ids` を返すだけ。
  `summary` の到達は `pp::unverified_outcomes`（I1 と同じ関数）、`evidence_root_ids` は `root_delivers`。`reach` は `attach_graders` を呼ばない。
- `crates/task-ops/src/roadmap.rs`: 人の到達の記録の根拠の検査（`check_status`）を `root_delivers` にした。
- `crates/task-dispatch/src/dispatcher/project_decider_ts.rs`: `decide` は `configure` で受けた足回りの基準があるとき（daemon の
  `project_wake` は毎回 `configure` を呼ぶ）、`checkpoint_section` の前に `ps::attach_graders` を呼ぶ。`recorded` は snapshot の欄を読む
  （2 つ目の読みを作らない）。`recheck_achievement` は `attach_graders` を呼ばない（`root_delivers` だけを使う）。
  dispatcher module の本体の行は base と同じ（+2・−2）。
- `control-ts/fixtures/project_controller/invariants.jsonl` を `cargo run -q -p task-core --example dump-project-controller-fixtures` で生成し直した
  （fixture の done・合格・取り込み済みの root は reached の grader の行を持つ形。`satisfied_outcome_ids`・`recorded_outcome_ids` は同じ関数で導く）。

## 試験（接頭辞 `goal_loop_reach_`）

守る不変条件: done・合格・取り込み済み（`root_delivers`）の root でも、grader 無し・検証不合格・未達・goal 不一致は到達にならない。base の試験は
`root_satisfies` を done・合格・取り込みだけで真にする形で grader の判定を入力に持たないため、この違いを検出できない。

- `crates/task-ops/src/project_snapshot/reach_tests.rs`（store と本物の events・成果物の file を `root_row` と `attach_graders` で読む）
  - `goal_loop_reach_no_grader_is_not_reached`（grader 無し）
  - `goal_loop_reach_rejected_verdict_is_not_reached`（検証不合格 `verdict_rejected`）
  - `goal_loop_reach_not_reached_verdict_is_not_reached`（未達。`not_reached`・`verdict_sha256` を写す）
  - `goal_loop_reach_goal_mismatch_is_not_reached`（goal 不一致 `goal_mismatch`）
  - `goal_loop_reach_verified_reached_satisfies`（合格。`verdict_ref` の形、`satisfied_outcome_ids`、取り込みが欠ける・stale なら満たさない）
  - `goal_loop_reach_only_last_review_results_count`（worker の run の結果は数えない、reopen で前の review の結果を捨てる、sha256 の不一致は
    `result_unreadable`、`attach_graders` を通さない行は grader を持たず満たさない）
- `crates/task-core/src/project_proposal_tests.rs`: `goal_loop_reach_unverified_counts_human_record_by_root_delivers`（I1 は人の記録と
  `root_delivers` を数える。grader が reached になると `root_satisfies`・`satisfied_outcome_ids` が真）

## 結果（提出時の HEAD）

- `cargo nextest run -p task-core -p task-ops goal_loop_reach_` → 7 passed。
- `cargo nextest run -p task-core -p task-ops` → 2213 passed, 1 skipped（`script_fixtures` の fixture の一致を含む）。
- `cargo check --workspace --tests` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- 計画の範囲の check（`$CELERIS_WU_SCOPE_PATHS` の path を許可の正規表現に当てる）→ exit 0（範囲外の path 0）。
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base "$CELERIS_WU_BASE" --head worktree --policy-version 1` →
  verdict=pass、new 0・worsened 0。
- `git diff --stat $CELERIS_WU_BASE -- crates/task-core/migrations/ scripts/dev/goal-loop-eval/` → 0 行。
- `bash scripts/dev/test-affected.sh` → exit 1。web の typecheck・unit（777 件）、control-ts の typecheck・unit（154 件）、repo-health は合格。
  `test-ts-verify.sh` が 18 passed・2 failed（A・J）で止まり、その後の cargo の試験は走っていない。原因は TS の入力検査
  （`control-ts/src/domains/project_controller.ts` の `validateInput` の既知の欄の一覧）が snapshot の新しい欄を未知の欄として拒むこと
  （golden の project_controller 0/15、`unknown field recorded_outcome_ids`）。`control-ts/src` はこの WU の範囲外で、TS が新しい欄を
  読む変更は次の段の ts-decider の担当（objective「TS の決定器はこの段で変えない」）。
- `cargo nextest run -p task-dispatch --no-fail-fast` → 2032 件中 2009 passed・23 failed。落ちたのは全て
  `dispatcher::tests::project_wake::project_cos::project_achievement`（`project_revocation` を含む）で、grader の無い root を controller が
  到達として記録する（`mark_milestone` → `RecordOutcome`）前提の試験。新しい契約では `root_satisfies` が検証済みの grader の reached を要るので
  記録されない。objective の指示どおり、D6 の撤去と同じ変更として次の段の effects が直す。log は run の成果物 `logs/` にある。

## 直した既存の試験と理由

- 既存の試験の期待値は変えていない。`project_proposal_fixture.rs` の done・合格・取り込み済みの root に reached の grader の行を足した
  （fixture の行の意味「到達を満たす root」を新しい契約で保つため。TS の決定器はこの段で変えないので、生成した jsonl の不変条件の行は同じ）。

## 既知の食い違い（次の段で直す）

- TS の `satisfies` は base の条件のまま（ts-decider が消す）。TS が `mark_milestone` を出しても Rust の `validate` は `root_satisfies`
  （grader の reached が要る）で拒むので、grader の無い案件で controller の到達を前提にする task-dispatch の試験（`project_achievement` など）は
  落ちうる。objective の指示どおり effects が同じ契約の変更として直す（controller の記録の経路は D6 で撤去）。
- `recorded_outcome_times` の判断の到達（`mark_milestone`・mode による読み分け）は残した（D6 の撤去は effects）。
- goal_grader の結果の読み手の形（`GoalGraderResult`）は ADR D2 の欄の名で書いた。並行の WU grader-review が書き手の型を task-core に置いたら、
  integrate-core で読み手をその型に寄せる（同じ形を 2 つ持たない）。

## 1 回目の check の不合格と直し

1 回目の run の提出は計画の check 2 件で落ちた。

- 範囲の check: `SnapshotContext` に欄 `workspace_roots`、`build_snapshot` に引数を足したため、compile を通す写しが範囲外の
  `crates/celeris/tests/project_controller_e2e.rs`・`project_controller_replay.rs` に及んだ。
- repo-health の `size.responsibility-growth`: 同じ写し（`project_resume.rs`・`record_without_roadmap` の literal、`build_snapshot` の引数）で
  module `crates/task-dispatch/src/dispatcher` の本体の行が 32188 → 32189 に増えた（閾値 8000 を超えた既存の単位の悪化）。

直し: 欄と引数を足すのをやめ、grader の結果の読みを `ps::attach_graders` に分けた（足回りの基準を持つ decider だけが呼ぶ）。
`crates/celeris`・task-api の試験・`project_resume.rs`・`project_revocation.rs` は base のまま（差分 0）。

## ADR との違い

- ADR D1 は到達の記録を読むのを `project_controller_view::recorded_outcomes` の 1 か所とした。`project_snapshot::build` がその欄を埋めると
  `project_snapshot → project_controller_view` の依存が足され module の循環になるので、読みの本体（`recorded_outcome_times`）を
  `project_snapshot` に移し、`project_controller_view::recorded_outcomes` は snapshot の欄を返すだけにした（読む場所は 1 か所のまま）。
- ADR D1 は `graders`・`satisfied_outcome_ids` を `build` が毎回作ると書いた。結果の file を読むには足回りの基準が要り、`build` の入力
  （`SnapshotContext`）に足すと範囲外の crate の試験と dispatcher の行に写しが及ぶので、`attach_graders` に分けた。dispatcher の決定器は
  `configure` で受けた足回りの基準で毎回呼ぶ。保存しない導出の欄である点は変わらない。
