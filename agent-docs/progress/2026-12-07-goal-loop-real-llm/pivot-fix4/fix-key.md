---
title: fix-key — 型に合わない記録は key を占めず、文書の検査で落ちた承認の要求は書き手に返す
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# fix-key（WU、pivot-fix4）

結論: 付記 2026-12-11（pivot-fix4）D3・D4 を実装した。strategy_rewrite_ の Rust の試験は全部通る。実 LLM は流していない。本番に触れていない。基準は `$CELERIS_WU_BASE`。

## D3（key を占める記録の判定は 1 つの関数）
- `task_core::strategy::record_sha256s`（新規 `crates/task-core/src/strategy/records.rs`）: 同じ task の同じ name の記録のうち、file がその sha256 で型に合う記録・file が読めない記録（fail closed）を数える。型に合わない記録と、同じ path の書き直しで別の sha256 に書き換わった記録は数えない。
- `task_core::strategy::approval_request`: 承認の要求の決定（開いた・答えた。状態を問わない）が指す版は key を占める（task-ops の検査が使う）。
- 使う読み手: task-ops `project_snapshot/strategy_approval.rs`（dispatcher の承認の要求の検査と `celerisctl strategy check`）、task-api `cos/strategy_gate.rs`。
- 使わない読み手と理由: task-api `publish.rs` は publish の manifest の key で型が違う（汎用規約 8。意味の違うものをまとめない）。task-dispatch `cos_context/discussion_files.rs` は `validate_document` を通った file だけを添付（記録）するので、記録は全て型に合う。
- 上書きされた記録: 書き直しは同じ path を上書きするので、先の版の byte 列は残らない。型に合わない先の版と型に合う先の版を区別できる記録は events にも file にも無い（events の新しい欄・種類は足さない）。そこで「書き換わった記録は数えない、人に出した版は承認の要求の決定が占める」とした。変わる契約: 承認の要求を一度も受け付けていない下書きを同じ path で書き直すと、先の下書きは key を占めない。対照の試験 `strategy_rewrite_key_two_valid_v2_still_conflict` は、先の v2 の承認の要求が決定として開いた（dispatcher の経路）・人が却下した場合に今どおり衝突することを確かめる形に直した。

## D4（文書の検査で落ちた承認の要求は書き手に返す）
- `prepare_worker_decisions_verified` の `verify` の Err は `rejected`・`escalated` に入れず `WorkerDecisionBatch::returned` に入れる。形・指す先・key の誤りは今どおり `rejected`（ADR 2026-11-18・2026-11-21 は変えない）。
- 進行の 1 行は `WorkerDecisionBatch::progress_lines`、trigger の置き換えは `task_core::decision::return_to_writer`（WorkerDone・WorkerError → Continue{advance}、質問ほかは残して理由を足す）。dispatcher は `worker_finish.rs` の atomic の経路から `tree_units.rs` の free function `hold_or_return`（`needed_before: self` の止めか書き手への返しかを選ぶ純粋関数）を呼ぶ。決定の新しい状態・event・flag は無い。
- 高 risk の path `worker_finish.rs`: atomic の経路の 5 行を 4 行（`worker_decisions` の呼び出しと `hold_or_return`）に替えただけ。返した run は done にも review にも進まない（completion-not-self-reported）。run の usage と予算の数え方は変えていない（budget-unknown-cost-stops）。書き直しの回数は既存の continuation と節点の run の上限が止める。
- leaf（WU）の run が返した要求は進行の 1 行に残り、leaf の決着は今どおり WU の検査が決める。

## 試験
- task-ops `strategy_rewrite_key_invalid_first_v2_does_not_hold_the_key`（repro-doc）: PASS。
- task-ops `strategy_rewrite_key_two_valid_v2_still_conflict`（対照。上の理由で直した）と `strategy_rewrite_key_overwritten_unrequested_draft_and_unreadable_record`（新規。書き換わった下書きは数えず、読めない記録は数える）: PASS。
- task-dispatch `strategy_rewrite_approve_valid_rewrite_reaches_human_without_answering_rejected`（repro-doc）: PASS。`rejected` の行が無いことと、返した理由が 1 本目の run の進行にあることの assert を足した。

## 実行した command（提出時の HEAD で実行。attempt 2 の直しの後）
- 範囲の check（計画の command）: exit 0、範囲の外の path 0。
- `cargo nextest run -p task-core -p task-ops`: exit 0（2239 passed、1 skipped）。
- `cargo nextest run -p task-dispatch -p task-api -E 'test(/strategy|decision|publish/)'`: exit 0（202 passed）。`strategy_rewrite_` の task-dispatch と task-ops の 6 件も PASS。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base $CELERIS_WU_BASE --head HEAD --policy-version 1`（WU の check `celeris:repo-health/1` と同じ基準）: exit 0、verdict=pass、new=0、worsened=0。`Dispatcher` の method 373（base 373）、`dispatcher` の module の本体の行 32116（base 32117）、`finish_worker_result_with` の行 762（base 763）。
- `bash scripts/dev/test-affected.sh`: exit 0。Summary [ 738.751s] 9106 tests run: 9106 passed (19 slow), 36 skipped。repo-health（main との merge-base が基準）: verdict=pass exit=0 fail_grade=0 new=0 worsened=3 existing=706。

## 再試行（attempt 2）: repo-health の size.responsibility-growth
- 前回の run の後の check `celeris:repo-health/1` が落ちた。WU の base（`$CELERIS_WU_BASE`）に対して、`Dispatcher` の method の数が 373 → 374、`dispatcher` の module の本体の行が 32117 → 32118 に増えていた（前回は test-affected の基準で見ていて、WU の base では見ていなかった）。
- 直し: `Dispatcher::atomic_worker_decisions`（method）を消し、`tree_units.rs` の free function `hold_or_return` にした（`Dispatcher` の状態を読まない純粋関数。`tree_units::next_run` と同じ形）。`WorkerDecisions` の欄（`dispatcher.rs`）は WU の範囲の外なので変えず、返した理由は今どおり `worker_decisions` の出力の引数で受ける。Rust の依存の単位は論理 module の第 1 要素（`dispatcher` 全体）なので、`worker_finish` → `tree_units` の辺は循環の検査に入らない。
- 結果（WU の base に対して）: method 373（base と同じ）、本体の行は base 以下。`finish_worker_result_with` の atomic の経路は base の 5 行に対して 4 行。

## 未解決事項
- 付記 D4 の「次の run の前置きに返した理由の節を載せる」は RunContext（WU の範囲の外）なので入れていない。理由は進行の 1 行と run の outcome にある。書き手は `celerisctl strategy check` で同じ違反を読める。
- 付記 D3 の「読めないものは数える」に、上の「書き換わった記録は数えない」を足す必要がある（ADR は範囲の外）。

## 提案
- closeout か統合で、ADR の付記 pivot-fix4 D3 に「書き換わった記録の扱い」、D4 に「前置きの節は未実装」を書く。
- trigger の置き換えの正本は run_settlement に寄せる（今は範囲の都合で task_core::decision）。
