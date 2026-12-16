---
title: objective-decision-loop proposal-path followups — 人の依頼の無い followups.json を下書きにせず、件名を root の完了の提案に残す
tasks: [01M9ZQHKGB3RZC2ZCRK17XGM0V]
status: done
updated: 2026-12-16
---
# followups: 人の依頼の無い followups.json を下書きにせず、件名を facts の提案に写す

完了日: 2026-12-16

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

## 変更（commit は件名で挙げる。基準は `$CELERIS_WU_BASE`）

- `objective-decision-loop followups repro: 人の依頼の無い followups.json が下書きと「下書きの受け入れ」になり、件名が root の完了の提案に出ないことを示す試験と実装前 brief`
  — 新しい試験 7 件（下の表）とこの文書の実装前 brief だけを足した。既存の試験の helper は、同じ中身の `unasked_origin` を切り出しただけ
  （`origin` の中身は変えていない）。code は変えていない。
- `objective-decision-loop followups fix: 人が後続の起票を頼んだ run の followups.json だけを下書きにし、ほかは件名を root の完了の提案に残す`
  - `crates/task-ops/src/followup.rs`: `person_asked_for_followups`（人の依頼の判定。brief の 3 の既存の記録だけを読む）と
    `asks_for_followups`（「後続を起票」の決まった語と、打ち消し・問いの語の照合）を足した。`absorb_followups_file` は引数を
    `origin_id` から `lineage`（run の task から root までの列）に替え、依頼が無ければ task を作らず、件名を root の events に
    `WorkerProgress`（先頭が固定の文）で 1 件ずつ残す。run の task の進行には、作らなかった件数・root の id・applied file の名前を 1 行残す。
    依頼の判定は宣言の file を改名する前に行う（読めなければ file を残す）。`AbsorbOutcome.proposed` を足した。
  - `crates/task-dispatch/src/dispatcher/followups.rs`: `prompt_ancestors::chain_to_root`（worker の前置きの祖先と同じ列）を渡す。
    task と祖先の読みの失敗は warn して取り込まない（今の task の読みと同じ扱い）。dispatcher の module の行数を増やさないよう、
    読み取りの分岐を `inspect_err` の形にした。
  - `crates/task-ops/src/root_done.rs`: `RootDoneFacts.followup_proposals`（`ProposalFact` の列。出現順、同じ件名は 1 回）を足し、
    `collect` が `RootDoneInputs.events`（呼び出し側が既に読んで渡している root の events）から読む。`proposal_lines` は進捗の提案の後に
    `- followups.json <番号>. <件名>` を書く。進捗に提案が無ければ「提案:」の下に件名だけ、進捗ファイルが読めなければ
    「提案（進捗の提案は不明。進捗ファイルなし）:」の下に件名を書く。件名が無ければ今までどおり「提案: なし」「提案: 不明（進捗ファイルなし）」。
    tick の中の読み（`root_done_probe`）は変えていない。
  - `agent-docs/adr/0098-worker-created-tasks-inherit-the-origin-project.md` に付記 2026-12-16 を足した（同じ commit）。
  - 既存の試験の契約の変更（無条件の下書き化をやめたため）: `followup::tests` の `origin` は人の comment「残りは後続を起票して」を持つ
    起点にし、`dispatcher::tests::followups::a_run_declared_followup_is_created_in_the_origin_project_with_provenance` の起点にも同じ
    人の comment を足した。どちらも「人が頼んだ宣言は下書きになる」の試験として残り、検査は弱めていない。
- `objective-decision-loop followups record: …`（この記録の commit）。

## 回帰試験（repro → fix）

| 試験 | crate | repro の commit（直す前の code） | fix の commit |
|---|---|---|---|
| `followup::tests::decision_loop_root_done_followups_without_a_human_request_become_proposals` | task-ops | FAIL（2 件とも下書きになった） | PASS |
| `followup::tests::decision_loop_root_done_followups_of_a_tree_child_reach_the_root_facts` | task-ops | FAIL（planner の objective の子でも下書き） | PASS |
| `followup::tests::decision_loop_root_done_followups_asked_in_the_root_objective` | task-ops | FAIL（`instructed_by` の無い CoS の起票の root でも下書き） | PASS |
| `followup::tests::decision_loop_root_done_followups_are_not_drafted_on_other_words` | task-ops | FAIL（依頼でない comment でも下書き） | PASS |
| `dispatcher::tests::followups::decision_loop_root_done_run_followups_without_a_request_stay_proposals` | task-dispatch | FAIL（daemon の run の後に下書きができた） | PASS |
| `followup::tests::decision_loop_root_done_followups_a_person_asked_for_are_drafted` | task-ops | PASS（守り: 人が頼んだ宣言は下書きと「下書きの受け入れ」になる） | PASS |
| `reports::tests::decision_loop_root_done_proposal_reports_reach_neither_inbox_nor_notices` | task-dispatch | PASS（守り: code を変えていない経路） | PASS |

- repro の commit で `cargo nextest run -p task-ops -p task-dispatch -E 'test(decision_loop_root_done_) | test(followup)' --no-fail-fast`
  → exit 100（24 tests run: 19 passed, 5 failed。落ちたのは上の表の FAIL の 5 件）。
- fix の commit で計画の check `cargo nextest run -p task-ops -p task-dispatch -E 'test(decision_loop_root_done_) | test(followup) | test(root_done) | test(human_inbox)'`
  → exit 0（77 passed。新しい 7 件と既存の followup・root_done・human_inbox の試験を含む）。

## `report.kind = proposal` を変えない根拠

- ADR D1 は「`report.kind = proposal`（`task_dispatch::reports`）は変えない（人には届かず、部署のまとめとして CoS の triage に届く経路は
  D2 の材料として正しい）」と決めた。path-table の調査のとおり、`reports::declared_kind` は固定表で `ReportKind::Proposal` に写すだけで、
  受信箱の待ちを作らない。通知の取り込み（`task_ops::notify_feed::sync_reports`）は `Proposal` を飛ばす。
- 守りの試験 `decision_loop_root_done_proposal_reports_reach_neither_inbox_nor_notices`（`crates/task-dispatch/src/reports/tests.rs`）が、
  秘書の task の `proposal` の報告は通知の出来事にならず、受信箱の件も 0 件であることを示す。同じ取り込みで普通の結果の報告は通知になる
  ことも確かめ、取り込みが動いていない状態で通る試験にはしていない。直す前の code（repro の commit）でも通る（code を変えていないため）。
- code は変えていない（`crates/task-dispatch/src/reports.rs` の差分なし）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- 計画の check 1: `cargo nextest run -p task-ops -p task-dispatch -E 'test(decision_loop_root_done_) | test(followup) | test(root_done) | test(human_inbox)'` → exit 0（77 passed）
- `cargo nextest run -p task-ops -p celerisctl -E 'package(task-ops) | test(followup)'` → exit 0（722 passed。task-ops の全試験と celerisctl の followups の試験）
- 計画の check 2 より広く: `cargo clippy --workspace --all-targets -- -D warnings` → exit 0、`cargo fmt --all -- --check` → exit 0
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（verdict=pass、new=0、worsened=0。初版は dispatcher の module の
  本体の行が基準を 8 行超えて fail だったので、`dispatcher/followups.rs` の読み取りの分岐を短くして直した）
- `sh scripts/dev/check-doc-links.sh` → exit 0、`sh scripts/dev/check-adr-numbers.sh` → exit 0
- 計画の check 3（この file の有無・`decision_loop_root_done_` の語・`sh scripts/dev/progress-index.sh --check`）→ exit 0
- 計画の check 4（範囲。`sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path を計画の正規表現に当てる）→ exit 0（範囲の外の path なし。変更は 8 file）
- `bash scripts/dev/test-affected.sh` はこの unit では走らせていない（unit close が段の統合の後に走らせる）。

## 範囲の外で残るもの（未解決事項）

- `crates/celerisctl/src/commands/add.rs:239` の run の中の `celerisctl add` の出力「celeris creates it as a draft in this run's project … when the
  run ends」は、人の依頼が無い run では事実と違う（件名が root の提案に残る）。この unit の範囲（計画の範囲 check）に celerisctl が無いので
  変えていない。unit close か objective-ledger で「人が頼んでいれば下書き、頼んでいなければ root の提案に残る」に直す。
  `crates/task-worker/src/claude_code/prompt.rs` の worker への指示（「If a human asked you to file follow-up tasks」）は条件つきなので事実と合う。
- 依頼の判定は決まった語の照合なので、「後続を起票」と言わずに頼んだ文（例「残りは別 task にして」）は読み落とす。読み落とした宣言は
  消えずに root の提案として CoS に届く（task を作る側には倒さない）。人の依頼の文を引用しただけの文（「『後続を起票』の指示が無ければ」）は
  依頼に数えうる（そのときは今までどおり下書きになる）。
- 親（`parent_id`）も木の親も持たない support task（日次整理など）の run の宣言は、その task 自身が root になる。support task は root の完了の
  まとめの対象外なので、件名はその task の events と applied file にだけ残る。

## 引き継ぎ

- unit objective-ledger（ADR D2）: 完了の事実の「提案」の `followups.json <番号>. <件名>` を目的ごとの判断の材料にする。指紋は進捗の提案の
  `proposal:<task id の先頭 12 字>:p<番号>` と番号の空間が違う（followups の番号は root の events の出現順）ので、`fingerprint_of` で
  followups の件名をどう鍵にするか（例: 件名そのもの）を決める。
- unit close: 上の celerisctl の出力の文。

## 提案

- なし
