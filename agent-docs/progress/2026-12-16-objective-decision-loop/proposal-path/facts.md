---
title: objective-decision-loop proposal-path facts — root の完了に達成条件・証拠・未達点を出し、指示文から人の TODO を消す
tasks: [01M9ZQHKGB3RZC2ZCRK17XGM0V]
status: done
updated: 2026-12-16
---
# facts: root_done の facts に達成条件・証拠・未達点を出し、指示文から人の TODO を消す

完了日: 2026-12-16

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
   `is_none_note`、`excerpt`、check の種類名は `task_core::Check` の serde の tag（`type`。`snake_case` の名前）をそのまま読み、
   名前の表の写しを作らない（初版は `task_ops::project_snapshot::check_kind` を `pub(crate)` にして使ったが、この unit の範囲
   check の外の file なので、範囲の中で同じ名前を得る serde の tag に替えた。下の「範囲 check の不合格と直し」）。試験は `root_done/tests.rs` の `task`・`artifact` の helper と、task-dispatch の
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

## 変更（commit は件名で挙げる。基準は `$CELERIS_WU_BASE`）

- `objective-decision-loop facts repro: root の完了の facts に条件の文・証拠・未達点が無く、指示文が人の TODO を求めることを示す試験と実装前 brief`
  — 新しい試験 4 件（下の表）と、この文書の実装前 brief だけを足した。code は変えていない。
- `objective-decision-loop facts fix: root の完了の facts に達成条件・証拠・未達点と提案の本文を出し、CoS の指示文から人の TODO を消す`
  - `crates/task-ops/src/root_done.rs`: `CriterionFact`（番号・条件の文・check の種類・合否・command の結果・verdict の 1 行目）と
    `ProposalFact`（番号と 1 行目）を足し、`RootDoneFacts.acceptance` を `Vec<CriterionFact>` にした。`collect` は
    `Task.acceptance` の全件を行にし、`review_verdict`・`review_command_checked` を条件の行に載せる。`ProgressSections` の
    `has_unresolved`・`has_proposal` を消し、`unresolved`（未解決事項の行）と `proposals`（提案の項目）にした。`facts_block` は
    「受け入れ判定: i:合否」「未解決事項: あり」「提案: あり」の行を消し、「達成条件（受け入れ条件ごと）」「未達点」「提案」
    （無ければ「提案: なし」）を書く。見出しは今までどおり「## 未解決事項」「## 提案」だけを探す。`fallback_body` は項目を変えない。
  - check の種類名は初版で `crates/task-ops/src/project_snapshot.rs` の `check_kind` を `pub(crate)` にして使った（次の commit で戻した）。
  - `crates/task-dispatch/src/dispatcher/cos_chat/root_done.rs`: `COS_INSTRUCTION` の (4) を「達成条件ごとの達成と未達・証拠・未達点」に
    替え、「提案と未達点は目的ごとの判断の材料として扱い、人の TODO にせず、起票の要否を人に問わないこと（提案が無いのは正常）」を足した。
    本番への移行の有無は (3) に入れた。「task や組織は変更しないこと」は残した（下の引き継ぎ）。
  - `agent-docs/adr/2026-10-15-root-done-cos-summary.md` に付記 2026-12-16 を足した（同じ commit）。
  - 既存の試験の期待を新しい書式に替えた（契約の変更。旧い行を固定していた期待だけを替え、検査は弱めていない）:
    `root_done::tests::collect_reads_integration_release_artifacts_and_verdicts`（条件の行・提案の本文・「未達点: なし」）、
    `collect_falls_back_to_ready_delivery_head_and_reports_skips`（「達成条件: 記録なし」「提案: 不明（進捗ファイルなし）」）、
    `progress_sections_and_task_front_matter`（未解決事項の行と提案の項目）、task-dispatch の
    `general_cos_consult_done_summary_returns_to_the_origin_thread`（「- 0 判定の記録なし: c」「- 0 合格: c」）。

- `objective-decision-loop facts scope fix: check の種類名を Check の serde の tag から読み、範囲の外の project_snapshot.rs を戻す`
  - `crates/task-ops/src/project_snapshot.rs` を `$CELERIS_WU_BASE` の内容に戻した（`check_kind` は private のまま）。
  - `crates/task-ops/src/root_done.rs`: `CriterionFact.check` を `Option<String>` にし、`check_type_name` が
    `serde_json::to_value(&Check)` の `type` を読む。名前は `Check` の `#[serde(tag = "type", rename_all = "snake_case")]` が正本で、
    root_done に名前の表を持たない。facts の文（「証拠: command（exit 0、期待 0）」「証拠: reviewer。…」）は変わらない。

## 範囲 check の不合格と直し

前回の run（fix の commit まで）は done を返したが、計画の範囲 check（変更 path が `crates/task-ops/src/root_done*`・
`crates/task-dispatch/src/dispatcher/cos_chat/`・`crates/task-dispatch/src/dispatcher/tests/`・ADR 2026-10-15-root-done-cos-summary・
`agent-docs/progress/2026-12-16-objective-decision-loop/` の中だけ）が `out of scope: crates/task-ops/src/project_snapshot.rs` で
exit 1 になった。原因は fix の commit が `check_kind` の可視性を変えたこと。範囲を広げる replan は要らない（同じ名前を `Check` の
serde の tag から読める）ので、scope fix の commit で `project_snapshot.rs` を戻した。

指示文の文言の注記: Objective の (4) の文例は『起票するか』の問いを書かない、だが、同じ Objective が「指示文に『起票するか』が
無い」ことを試験に求めるので、指示文では「起票の要否を人に問わない」と書いた（意味は同じ。試験は字句の不在で確かめる）。

## 回帰試験（repro → fix）

| 試験 | crate | repro の commit（直す前の code） | fix の commit |
|---|---|---|---|
| `root_done::tests::decision_loop_root_done_facts_show_condition_text_and_evidence` | task-ops | FAIL | PASS |
| `root_done::tests::decision_loop_root_done_zero_proposals_is_normal` | task-ops | FAIL | PASS |
| `root_done::tests::decision_loop_root_done_unmet_points_and_proposal_lines` | task-ops | FAIL | PASS |
| `dispatcher::tests::cos_chat_triage::root_done::decision_loop_root_done_instruction_asks_no_human_todo` | task-dispatch | FAIL（投稿に「人が次にやること」） | PASS |

- repro の commit で `cargo nextest run -p task-ops -E 'test(decision_loop_root_done_)' --no-fail-fast` → exit 100（3 tests run: 0 passed, 3 failed）。
- repro の commit で `cargo nextest run -p task-dispatch -E 'test(decision_loop_root_done_)' --no-fail-fast` → exit 100（1 test run: 0 passed, 1 failed）。
- fix の commit で `cargo nextest run -p task-ops -E 'test(root_done)' --no-fail-fast` → exit 0（9 passed。新しい 3 件を含む）。
- fix の commit で `cargo nextest run -p task-dispatch -E 'test(root_done)' --no-fail-fast` → exit 0（18 passed。新しい 1 件を含む）。

## 証拠（提出時の HEAD（scope fix の commit の後）で実行。基準は `$CELERIS_WU_BASE`）

- `cargo nextest run -p task-ops -E 'test(decision_loop_root_done_) | test(root_done)'` → exit 0（9 passed。新しい 3 件を含む）
- `cargo nextest run -p task-dispatch -E 'test(decision_loop_root_done_) | test(root_done)' --no-fail-fast` → exit 0（18 passed。新しい 1 件を含む）
- 範囲 check（計画の command と同じ）→ exit 0（出力なし）
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `bash scripts/dev/test-affected.sh` はこの unit では走らせていない（unit close が工程の統合の後に走らせる）。

## 引き継ぎ

- unit objective-ledger: `COS_INSTRUCTION` の「task や組織は変更しないこと」は、`objective.decide` が入る同じ変更で
  「変更は `objective.decide` と、その記録を `basis` に持つ操作だけ」に替える（ADR 2026-12-16-objective-decision-loop D1・D2・D4）。
  facts に「案件の待ち」「同じ署名の失敗の回数」「判断済み: <鍵> <種類> <理由>」を足すのも同じ unit（D2・D3）。
- unit followups: `followups.json` の件名を facts の提案に写すときは `ProgressSections.proposals`（`ProposalFact`）か
  `RootDoneFacts` に同じ形の項目を足し、`facts_block` の `proposal_lines` が書く（別の書き方を作らない）。
- `config/skills/cos-operator/consult.md` の「事実ブロックの受け入れ判定（`review_verdict`）にある『合格』だけを合格と書く」は、
  facts の見出しが「達成条件（受け入れ条件ごと）」に変わった。合否の語（「合格」「判定の記録なし」）は同じなので意味は保たれるが、
  語の揃えは skill を変える unit（policy の版を上げる側）で行う。この unit は `config/skills/` を変えていない。

## 未解決事項

- なし

## 提案

- なし
