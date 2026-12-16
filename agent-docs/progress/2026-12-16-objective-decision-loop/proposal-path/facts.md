---
title: objective-decision-loop proposal-path facts — root の完了に達成条件・証拠・未達点を出し、指示文から人の TODO を消す
tasks: [01M9ZQHKGB3RZC2ZCRK17XGM0V]
status: running
updated: 2026-12-16
---
# facts: root_done の facts に達成条件・証拠・未達点を出し、指示文から人の TODO を消す

ADR [2026-12-16-objective-decision-loop](../../../adr/2026-12-16-objective-decision-loop.md) D1 の facts と指示文の部分。
followups.json・ADR-0038 の残骸・CLAUDE.md と書式 guide の文は兄弟の unit（followups・milestone-remnant・docs）が持つ。

## 実装前 brief

1. 根本原因: `task_ops::root_done::progress_sections` は進捗の「## 未解決事項」「## 提案」を中身の有無の真偽
   （`has_unresolved`・`has_proposal`）にしか読まず、`facts_block` は「未解決事項: あり」「提案: あり」の 1 行と
   「受け入れ判定: 0:合格 1:合格」（番号と合否だけ）しか出さない。条件の文（`Task.acceptance[i].text`）・check の種類・
   証拠（`review_verdict` の `reason`、`review_command_checked` の exit）・未達の中身が facts に無い。そのうえ
   `cos_chat/root_done.rs` の `COS_INSTRUCTION` の (4) が「人が次にやること（本番への移行・未解決事項・提案・follow-up）」を
   書かせるので、CoS のまとめは提案を人の TODO として並べ、人に「起票するか」が回る。症状は CoS のまとめ（Discord の通知）に
   出るが、原因は facts の材料と指示文にある。
2. 責務 owner: facts は `task_ops::root_done`（`collect`・`progress_sections`・`facts_block`・`fallback_body`）、
   指示文は `task_dispatch::dispatcher::cos_chat::root_done` の `COS_INSTRUCTION`。読み出し（task・events・進捗の本文）は
   既に `root_done_probe::collect_facts` が `RootDoneInputs` に載せている（task 行に acceptance があり、events に
   `review_verdict`・`review_command_checked` がある）ので、新しい読み出しは要らない。
3. 既存の再利用先: `collect` の events の走査（`ReviewVerdict` の最後の判定）、`progress_sections` の節の切り出しと
   `is_none_note`、`excerpt`、check の種類名は `task_ops::project_snapshot` の `check_kind`（同じ crate。`pub(crate)` にして使い、
   3 つ目の写しを作らない）。試験は `root_done/tests.rs` の `task`・`artifact` の helper と、task-dispatch の
   `tests/cos_chat_root_done.rs` の fixture（`done_task`・root_done_summaries から投稿の本文を読む query）。
4. 選択肢: (a) facts の型に条件ごとの行（`CriterionFact`）・未解決事項の行・提案の項目を持たせ、`facts_block` が書く。
   (b) `facts_block` で `Task.acceptance` を直接読む。(c) CoS に task 詳細の API を読ませ、facts は変えない。
   採用は (a)。`collect` が DB の行から事実を作り、`facts_block`・`fallback_body` は事実を書くだけ、という既存の分担
   （ADR 2026-10-15-root-done-cos-summary D4）を保てる。(b) は `facts_block` が task を受け取る形に変わり、`fallback_body` と
   読み方が分かれる。(c) は「事実だけを根拠に」の前提を崩し、CoS の run ごとに読む材料が変わる。
5. 新しい状態・分岐・fallback・port: 無し。DB・event・config・API は変えない。型は `RootDoneFacts.acceptance` の要素を
   `(usize, bool)` から `CriterionFact`（番号・条件の文・check の種類・合否（判定の記録が無ければ `None`）・証拠）に、
   `ProgressSections` の `has_unresolved`・`has_proposal` を `unresolved`（行）・`proposals`（番号と 1 行目）に替える。
   見出しは今と同じ「## 未解決事項」だけを探す（2 つを探す分岐を置かない。書式 guide の見出しは docs unit が揃える）。
6. 撤去対象: `ProgressSections::has_unresolved`・`has_proposal`、facts の「未解決事項: あり」「提案: あり」「受け入れ判定: i:合否」
   の行、`COS_INSTRUCTION` の (4)「人が次にやること（本番への移行・未解決事項・提案・follow-up）」、それらを固定していた
   既存の試験の期待（`collect_reads_integration_release_artifacts_and_verdicts`・`progress_sections_and_task_front_matter`・
   `collect_falls_back_to_ready_delivery_head_and_reports_skips` の該当行は新しい書式の期待に替える）。
7. 不変条件と試験（接頭辞 `decision_loop_root_done_`）:
   - facts に条件の文と証拠（check の種類・command の exit・reviewer の verdict の 1 行目）が出る
     （task-ops `decision_loop_root_done_facts_show_condition_text_and_evidence`）。
   - 提案ゼロの進捗で facts が「提案: なし」になり、「提案: あり」と人の TODO の文が無い。決定的な短文（fallback）にも
     人の TODO の文が無い（task-ops `decision_loop_root_done_zero_proposals_is_normal`）。
   - 不合格の条件と未解決事項の中身が未達点として出る。提案は番号と 1 行目で出る
     （task-ops `decision_loop_root_done_unmet_points_and_proposal_lines`）。
   - CoS への投稿（指示文 + facts）に「人が次にやること」「起票するか」が無く、達成条件と条件の文がある
     （task-dispatch `decision_loop_root_done_instruction_asks_no_human_todo`）。
   既存の試験はどれも facts の文の「あり」の行と (4) の文をそのまま固定していたので、条件の文・証拠・未達点が無いことも
   指示文が人の TODO を求めることも検出できない。
