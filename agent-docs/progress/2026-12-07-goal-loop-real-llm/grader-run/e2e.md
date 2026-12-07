---
title: goal-loop real-llm grader-run e2e — 本物の tick の E2E を stub reviewer が判定を書く形に直す
tasks: [01M9882EG63ENY6CNJKJ80D6CX]
status: done
updated: 2026-12-07
---
# grader-run e2e（WU）

ADR 2026-12-07-goal-loop-real-llm-loop D1 の撤去の 2 つ目（試験が `goal-grader/<o>/` に束と判定を置く形）。基準は `$CELERIS_WU_BASE`。
検査は提出時の HEAD で実行した。

## commit（件名）
- grader-run e2e: goal_loop_impl_e2e の判定を stub reviewer の run が書く形にし、worker が置いた判定が rejected になる E2E を足す
- grader-run e2e: 進捗

## 実装前 brief
1. 根本原因: `goal_loop_impl_e2e.rs` の `Pilot::final_review` が試験から `goal-grader/<o>/` に束と判定を置き、reviewer run なしで
   `review_task` を呼んでいた。binding の規則（判定はこの review の reviewer run のものだけ）で `no_reviewer_run` になり 5 件が落ちた。
2. 責務 owner: 試験の `Pilot::final_review`（`crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs`）。
3. 既存の再利用先: `crate::review::tests::reviewer_run`（`ReviewerRun` の組み立て）、本物の `review_task`・`with_grader_run_id`
   （reviewer run の env の `CELERIS_RUN_ID`）・`ReviewRequest.goal_grader.outcomes[].dir`・`on_review_finished`。
4. 選択肢: (a) 試験が reviewer run id に合わせた束を置く → reviewer の経路を通らないので不採用。(b) `goal_grader_tests.rs` の
   `GraderReviewer` を共有 → binding の file を変え、fn pointer で入力の byte を持てないので不採用。(c) E2E の file に stub reviewer
   （`WorkerAdapter`）を置き `ReviewExtras.reviewer` に渡す → 採用。
5. 新しい状態・分岐・fallback・port: 無し（試験の stub adapter だけ）。
6. 撤去対象: `final_review` の試験による `goal-grader/` への書き込み、reviewer の条件の verdict を後から合格に書き換える loop、
   B-2 の判定を compact な書式で書き直す入力（`input2`）。
7. 不変条件: reviewer run が書いた判定だけを reached・not_reached に数える。worker の run が置いた判定は rejected・
   `grader_run_mismatch` で到達にならない。同じ判定の sha の再 review で答えた問いを聞き直さない。試験は下の「試験の結果」。

## 変更（`goal_loop_impl_e2e.rs` だけ）
- `StubReviewer`（試験の `WorkerAdapter`、LLM 0）: `configure` で受けた env の `CELERIS_RUN_ID` を読み、review の要求の
  `goal_grader.outcomes` の書く先に、入力の束の `bundle_id` を `review:<run id>:<outcome id>`、判定の `bundle_sha256` をその束の
  sha256 に差し替えた束と判定を書く（ほかの欄は入力のまま）。受け取った criterion を全部合格にした `review.json` を書き、費用 0 の
  usage で done を返す。要求に goal_grader が無い・env に run id が無いと書かないので、dispatcher の入力 1・2 の欠けは grader の
  結果の欠けとして試験に出る。
- `Pilot::final_review` → `review_with`: reviewer run（id `<対象の run>-reviewer`）を `ReviewExtras.reviewer` に渡し、
  `outcome.reviewer_run` の id と stub が見た `CELERIS_RUN_ID` がその id であることを確かめる。返り値は reviewer run の id。
- `rebind`・`bound_to`: 束の欄の書き換えと判定の `bundle_sha256` の付け直しを 1 つにした（`graded_input` の outcome_id の小文字化、
  対照の出典の path の置き換え、D1 の結び付けが使う）。
- `assert_bound`: c06・c08・対照・met・B-2 で、束の `bundle_id` がその review の reviewer run に結び付くことを確かめる。

## 試験の追加と変更
- 追加 `goal_loop_impl_e2e_a_worker_placed_verdict_is_rejected`: 対照（reviewer run が書けば reached の入力）を worker の run
  （`e2e-worker-1`）が D1 の形で `review:e2e-worker-1:<o>` に結び付けて review の前に置き、判定を書かない stub reviewer で final review
  を通す。結果は rejected・`grader_run_mismatch`（check-verdict は走らない）、`pc/reach-record` 0・Roadmap の reached 0・余分な root 0、
  受信箱の行は 1 件で rejected・`grader_run_mismatch`・root の id・再開条件を含む、再起動 2 回の後も重複 0。
  守る不変条件: worker の run が置いた判定を controller の到達の根拠に数えない。既存の試験で検出できない理由:
  `goal_grader_reviewer_` は review の単体で controller の tick と受信箱を通らず、旧い E2E は試験が判定を置いていた。
  この試験で worker の判定を置くのは `place_as_worker` だけで、ほかの試験は `goal-grader/` に書かない。
- 変更 `goal_loop_impl_e2e_b_answer_then_same_verdict_does_not_reask`（B-2）: D1 では review ごとに新しい reviewer run が
  `bundle_id` の違う束を書くので、判定の sha256 は review ごとに変わる。「同じ判定のまま再 review」は、再 review の reviewer run が
  判定を書かず前の review の file が残る形にした（結果は rejected・`grader_run_mismatch`、`verdict_sha256` は 1 回目と同じ）。
  controller の key `grader_not_reached:<o>:<sha16>` は同じで、答えた問いを聞き直さない、試行の root も増えない、を前と同じに
  確かめる。「判定の file が変わると新しい key で 1 回だけ聞く」は、新しい reviewer run が書き直す形（sha256 が変わる）で確かめる。
  弱めていない理由: 確かめる不変条件（同じ判定の sha では同じ key で聞き直さない・違う sha では 1 回だけ聞く）と assert は同じで、
  加えて 2 回目の結果が rejected・`grader_run_mismatch` であることと 3 回目の束の結び付けを確かめる。
- 消した処理: `final_review` の reviewer の条件の verdict を後から合格に書き換える loop（stub reviewer が `review.json` で合格を返す）。
  root が done になることは `review_with` の assert で確かめる。

## 洗い出し（`grep -rn "goal-grader\|GOAL_GRADER_DIR" crates`）
- `goal_loop_impl_e2e.rs`: 上のとおり直した。
- `long_horizon_pilot.rs` の `Pilot::grade`・`long_horizon_pilot_review.rs`（`grade` を使う）・`crates/celeris/tests/project_controller_e2e.rs`
  の `grade`: 束と判定でなく、goal_grader の出力（`result.json` と `ReviewCommandChecked`、または snapshot の `SnapshotGrader`）を
  controller の入力として置く。goal_grader を通らないので D1 の結び付けに関わらず、変えていない。
- `goal_loop_impl_e2e_worker_fail.rs`・`review_check_wins.rs`: 判定を置かない（`goal_grader: None`）。変えていない。
- `crates/task-core`・`crates/task-ops`・`crates/task-worker` の当たりは定数・schema・prompt の試験で、判定を置く前提でない。
- `scripts/dev/long-horizon-pilot/`（`stub_harness.py`・`test-stub-reviewer.sh`）は計画の unit stub-harness の範囲。

## 試験の結果（提出時の HEAD で実行）
- `bash scripts/dev/goal-loop-impl/run-e2e.sh <artifacts>/e2e-raw 'goal_loop_impl_e2e_'`: exit 0、15 tests run: 15 passed、
  `skip.log` なし（SKIP 0）、`e2e.jsonl` 15 行、7 traces checked。worker 置きの試験の行は `rejected`・`grader_run_mismatch`。
- `bash scripts/dev/test-affected.sh`: exit 0。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
  nextest 4105 tests run: 4105 passed、11 skipped。script bundle SKIP 0 件。repo-health（基準 `git merge-base HEAD main`）は pass
  （new 0・worsened 0）。
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base $CELERIS_WU_BASE --head HEAD --profile celeris --policy-version 1`:
  exit 0、verdict=pass、new 0・worsened 0・existing 742。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"`: `goal_loop_impl_e2e.rs` と この進捗だけ。

## 未解決
- D1 では review ごとに判定の sha256 が変わるので、controller の key `grader_not_reached:<o>:<sha16>`（control-ts
  `verdictShort`）は、新しい reviewer run が同じ内容の判定を書き直すたびに新しくなり、人に聞き直す。done の root の再 review は
  reopen の後だけなので今の経路では起きにくいが、依頼の方針 3「同じ質問の反復の防止」に関わる。key の導き方は control-ts の
  範囲でこの unit の外（下の提案）。
- `fail_by_review` は reviewer の判定を後から不合格に書き換える形のまま（goal_grader を付けない review で、D1 の撤去の対象外）。
- stub reviewer は `goal_grader_tests.rs` の `GraderReviewer` と別に E2E の file に置いた（上の brief 4）。

## 提案
- controller の grader の key を、判定の file の sha256 でなく結び付けの欄（`bundle_id`・`bundle_sha256`・`grader.run_id`）を
  除いた判定の内容（`items`・`achieved` など）から導くかを、closeout か後の task で決める。決めるまでは B-2 の試験が今の挙動
  （書き直しで 1 回聞く）を固定している。
