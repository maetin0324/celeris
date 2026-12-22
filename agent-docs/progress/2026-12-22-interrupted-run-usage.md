---
title: 再起動・割り込みで中断した run の usage を記録し、費用不明に数える範囲を狭める（soak の提案 (i)）
tasks: [01MAFBM9QEZ98AWSMXGXNWA1MQ]
status: running
updated: 2026-12-22
---
# 再起動・割り込みで中断した run の usage を記録し、費用不明に数える範囲を狭める（soak の提案 (i)）

## 設計 brief（実装の前に書いた。決定は ADR 2026-11-06-budget-usd-caps の付記 2026-12-22 A1〜A5）
1. 根本原因: run を中断で閉じる経路（daemon の停止 `Dispatcher::record_shutdown_interrupt`、orphan_takeover の
   `run_supervisor::reclaim_verdict`・`leases.rs`、コメントの割り込み `task_ops::comment::plan_human_comment`）は
   `WorkerFinished{usage: None}` を書く。harness が途中で報告した累積の usage は runs 索引の `usage_json` にだけあり
   （`run_index_progress_usage`、ADR 2026-10-20-mlsys-main2-fixes D1-3）、`close_run_row_for_event_tx` の `COALESCE` で行に残る。
   予算は runs 索引を読むので、この値は既に既知の費用として数えている。症状は記録の側に出ている: events に usage が無く、
   events を読む者（replay の `rebuild_work_units_and_runs`、events から数えた「usage 無しの run」の件数）は費用不明に見える。
   events（正本）と runs 索引（派生）が同じ run の usage で食い違う。daemon が何も知らない run（途中の usage を送らない harness。
   soak の stub はこれ）は、どの経路でも usage 無しで閉じる。
2. 責務 owner: `WorkerFinished` で runs 索引の行を閉じる `SqliteStore::close_run_row_for_event_tx` と、その呼び出し元の
   `SqliteStore::append_event_tx_at`（`crates/task-core/src/store/events.rs`。events の挿入はここ 1 か所）。
   中断の全経路はここを通る。費用の数え方の owner は `task_ops::project_budget`（判定の式は変えない）。
3. 既存の再利用先: runs 索引の `usage_json`（途中の usage の置き場）、`close_run_row_for_event_tx` の行の条件（`status = 'running'`）、
   `ProjectRunUsage`・`adopted_totals`・`budget_cost`（予算の読み）。試験は `dispatcher/tests/orphan_takeover.rs` の
   `running_orphan`・`new_active`・`slow_adapter`、`project_budget/decision_loop_tests.rs` の adopt の結び付けを使う。
4. 選択肢: (A) 下限を確定の費用として数える（採用。根拠は ADR 付記 A1）。(B) 下限に余裕を足す（足す量の根拠が無い）。
   (C) 下限を足したうえで費用不明にも数える（昇格のたびに止まり、claude-code の run では止まる範囲が今より広がる）。
   記録の場所は、(1) store の append の 1 か所で行の値を event に入れる（採用。同じ transaction で読むので途中の値と食い違わず、
   全経路に効く）、(2) 経路ごとに `run_index_get` で読んで `run_end_record` に渡す（3〜6 か所に同じ読みを重ね、コメントの経路は
   transaction の外で読むので、読んだ後の途中の値を古い値で上書きしうる）。
5. 新しい状態・分岐・fallback・port: 状態・fallback・port は無し。分岐は 1 つ（`append_event_tx_at` の中で、usage の無い
   `WorkerFinished` のときだけ runs の行を読む）。不変条件 `budget-unknown-cost-stops` の意味は変えない（費用不明でも止めない場合を
   足さない。usage を記録した run は ADR D2-3 の定義で既に費用不明ではない）ので、人の決定は要らないと判断した。
6. 撤去対象: 無し（旧い経路を置き換えない。ADR 2026-12-09 D2 の「起動した後に止めた run は従来どおり費用不明」は、
   ADR 2026-11-06 の付記 A1 が途中の usage のある run について上書きする）。
7. 不変条件と試験: (a) 中断までに報告された usage が停止・orphan_takeover・コメントの各経路で event と runs の行に残り、
   `usd_unknown_runs` 0・`self_improvement_within` が `Within` になる。(b) daemon が何も知らない run は event の usage 無しで閉じ、
   `usd_unknown_runs` 1・`UsdUnknown` で止まる。(c) event が usage を持つ閉じ方は変わらない。(d) 既にある event は書き換えない。
   既存の試験は中断の event の usage を見ていない（`orphan_takeover.rs` は outcome と end だけ、`decision_loop_tests.rs` は
   終わった行を直接置くだけ）ので、この食い違いを検出できない。

## 変更
（実装の後に書く）

## 未解決事項
（実装の後に書く）

## 提案
（実装の後に書く）
