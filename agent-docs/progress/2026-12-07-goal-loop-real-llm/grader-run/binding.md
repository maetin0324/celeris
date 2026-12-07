---
title: goal-loop real-llm grader-run binding — goal_grader を reviewer run に結び付け、goal_grader の root は reviewer run を省かない
tasks: [01M9882EG63ENY6CNJKJ80D6CX]
status: done
updated: 2026-12-07
---
# grader-run binding（WU）

ADR 2026-12-07-goal-loop-real-llm-loop D1 の task-dispatch の側。基準は `$CELERIS_WU_BASE`。検査は提出時の HEAD で実行した。

## commit（件名）
- grader-run binding: goal_grader を reviewer run に結び付け、goal_grader の root は reviewer run を省かない
- grader-run binding: review_task と run_reviewer_inner を repo health の関数の行の上限に収める
- grader-run binding: 進捗

## 変更
- `review/goal_grader.rs`: `judge` が結果のある reviewer run を受け、片方だけの file の後・check-verdict の前に照合する
  （`no_reviewer_run`・`grader_run_mismatch`、`reviewer_bundle_id` = `review:<run id>:<outcome id>`）。`for_task` は候補の Outcome 0 件で
  `None`、implementers を runs の索引の worker の行から集め、`request()` が `ReviewRequest.goal_grader` を組む。`result.json` の欄は不変。
- `review.rs`: `fresh_reviewer_run_required`（Critic・goal_grader）を `reviewer_run_required` と `review_task` の起こす条件で読む。
  reviewer run の env に `CELERIS_RUN_ID` を `configure_env` で足す（goal_grader の review だけ）。
- `dispatcher/review_spawn.rs`: `goal_grader_for` を reviewer の要否の判定より前に求め、goal_grader の review は `reviewer_reuse` しない。
- ADR に付記（分岐を読む 3 か所と実装の細目）。

## 試験の結果（提出時の HEAD）
- `cargo nextest run -p task-dispatch -E 'test(goal_grader_) | test(reviewer_reuse) | test(critic)'`: exit 0、35 passed。
- `goal_grader_reviewer_` の数: 8（task-dispatch）。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/test-affected.sh`: exit 100。repo-health は pass（new 0・worsened 0）。nextest 4104 件のうち 4099 passed・5 failed・
  11 skipped。落ちた 5 件は全て `goal_loop_impl_e2e_*`（a_c06・a_c08・a_control・b_met・b_unmet）で、理由は `reason_code: no_reviewer_run`
  （試験が `goal-grader/<o>/` に判定を置き、reviewer run なしで final review を呼ぶ形）。この unit の新しい規則どおりの結果で、
  直すのは計画の次の unit e2e（`dispatcher/tests/` を stub reviewer が書く形にする。binding に依存）。

## 未解決
- `goal_loop_impl_e2e_*` の 5 件は unit e2e が直すまで落ちる（上）。`crates/celeris/tests/project_controller_e2e.rs` は未確認（unit e2e の範囲）。
- `scripts/dev/goal-loop-eval/README.md` と `docs/architecture-map.md` の goal_grader の説明（ADR の「影響」）はこの unit の範囲の外。closeout か後の unit で直す。
- dispatcher の `spawn_review` を通した reuse の試験は置いていない（`dispatcher/tests/` は unit e2e の範囲）。持ち越しは `fresh_reviewer_run_required` だけを見るので、その単体の試験で守る。
