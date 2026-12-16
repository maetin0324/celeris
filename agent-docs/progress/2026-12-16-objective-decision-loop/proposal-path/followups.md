---
title: objective-decision-loop proposal-path followups — 人の依頼の無い followups.json を下書きにせず、件名を root の完了の提案に残す
tasks: [01M9ZQHKGB3RZC2ZCRK17XGM0V]
status: running
updated: 2026-12-16
---
# followups: 人の依頼の無い followups.json を下書きにせず、件名を facts の提案に写す

ADR [2026-12-16-objective-decision-loop](../../../adr/2026-12-16-objective-decision-loop.md) D1 の `followups.json` の部分と、
`report.kind = proposal` を変えない根拠。facts の型と指示文は unit facts（[facts.md](facts.md)）が変えた。

## 実装前 brief

1. 根本原因: worker への指示は「人が後続の起票を頼んだ場合」に限っているが、daemon の取り込み
   （`task_ops::followup::absorb_followups_file`）は頼まれたかを確かめず、宣言した件を全て `draft` の root にする。`draft` は
   受信箱の `InboxKind::DraftAccept`（「受け入れて始める / 取り消す」）になるので、worker の提案が「起票するか」の問いに変わる。
   症状は受信箱に出るが、原因は取り込みの側に依頼の有無の判定が無いこと。
2. 責務 owner: 依頼の判定と取り込みは `task_ops::followup`。どの run の宣言かを決めて渡すのは `task_dispatch::dispatcher::followups`。
   件名を facts の「提案」に写すのは `task_ops::root_done`（`collect`・`proposal_lines`）。
   受信箱（`task_ops::human_inbox`）は下書きを写すだけで、原因を持たないので変えない。
3. 既存の再利用先:
   - 「人の依頼」の記録: `TaskComment.author_kind`（`CommentAuthorKind`）、`Event::Created.created_by`、CoS の取り次ぎは
     `Event::CosOperation` の `operation_id` から `SqliteStore::cos_operation_get` で読む `payload.instructed_by`
     （`task_api::cos::operations` が確かめて書いた値）。新しい印・表・列は作らない。
   - 文の読み方: `task_ops::delegate::child_wait::is_wait_instruction` と同じ、決まった語の照合（LLM は使わない）。
   - root までの列: `task_dispatch::prompt_ancestors::chain_to_root`（worker の前置きの祖先の節と同じ列）を呼び出し側が渡す。
   - 宣言の記録: `followups.<run_id>.applied.json`（本文の全部）と `Event::WorkerProgress`（今も取り込みの結果を残す event）。
   - facts: unit facts の `ProposalFact` と `proposal_lines`。
4. 選択肢:
   - (a) root の events に件名を 1 行ずつ `WorkerProgress` で残し、`collect` が `RootDoneInputs.events` から読む。
   - (b) 完了のまとめのときに、木の全ての run の成果物ディレクトリの applied file を読む。
   - (c) 宣言した task の events だけに残し、完了のまとめのときに子孫の events を全て読む。
   - (d) `draft` を作り、受信箱の側で依頼の無いものを隠す。
   - 採用は (a)。完了のまとめは既に root の events を読んで渡しているので、tick の中の読みが増えない。(b)(c) は tick の中の読みが木の大きさに
     比例する。(d) は原因を直さず受信箱に特例を足すことになり、下書きの root も残る。
5. 新しい状態・分岐・fallback・port: 状態・表・列・event の種類・config・port・fallback は無し。分岐は 1 つ（人の依頼が有れば今までどおり
   下書き、無ければ提案として残す）。ADR D1 の決定そのもので、新旧の切替ではない。
6. 撤去対象: 依頼の有無を見ない無条件の下書き化と、それを前提にした説明（`followup.rs`・`followups.rs` の冒頭、ADR-0098 は付記）。
   無条件の下書き化を前提にしていた既存の試験は、起点の task に人の依頼を足して、頼まれた場合の契約の試験にする。
7. 不変条件と試験（接頭辞 `decision_loop_root_done_`）:
   - 人の依頼の無い宣言は task を作らず、`DraftAccept` も出ず、件名が facts の「提案」に 1 回だけ出る。本文は applied file に残る（task-ops）。
   - 木の子の run の宣言は root の facts に出る。planner（daemon）が書いた objective の文は人の依頼に数えない（task-ops）。
   - 人の依頼（人の comment、人が作った親の objective、`instructed_by` つきの CoS の comment・起票）があれば下書きになり、`DraftAccept` が
     出る。CoS だけの判断・worker・外部 operator の comment、打ち消しの文では下書きにならない（task-ops）。
   - daemon が起こした run でも同じで、件名が root の events から facts に出る（task-dispatch）。
   - `report.kind = proposal` の報告は受信箱にも通知にも出ない（task-dispatch。直す前の code でも通る守りの試験）。
   既存の試験は依頼の無い起点で下書きができることを固定していたので、提案が人の問いに変わることを検出できない。
