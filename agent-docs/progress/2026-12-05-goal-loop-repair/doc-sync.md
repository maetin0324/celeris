---
title: goal-loop 子 2 doc-sync — 承認の照合の一本化と R1 の答えの kind resume を、2 つの ADR の付記と SnapshotDecision の説明に書く
tasks: [01M9297Q6DFJ8AMHNJ404ZJTH4]
status: done
updated: 2026-12-05
completed: 2026-12-05
---
# goal-loop 子 2 doc-sync — 承認の照合の一本化と R1 の答えの kind resume を、2 つの ADR の付記と SnapshotDecision の説明に書く

段 fix（strategy-dedupe・r1-answer）で code が変わったのに説明が古いままの 3 か所を、今の code に合わせて書き直した。
code の挙動は変えていない（ADR の付記 2 件と doc comment 1 件だけ）。新しい状態・型・event・config の欄は足していない。
本番の config・controller の mode・release は変えていない。基準は `$CELERIS_WU_BASE`（この WorkUnit の base）。

## 結論
1. `agent-docs/adr/2026-11-22-external-llm-discussion-exchange.md`: D5.3 付記の後、D6 の前に
   「#### D5.4 付記: 人の承認の照合を 1 つに寄せる（2026-12-05、goal-loop 子 2 の strategy-dedupe）」を足した。照合の本体は
   `task_core::strategy::human_approval` 1 つで、呼ぶ 4 か所は比べる相手（name・版・sha256／`content_hash`／`strategy_id` と案件／
   task と `strategy_id` の系列）だけが違うことを書いた。
2. `agent-docs/adr/2026-11-23-project-observability-publish.md`: 末尾に「## 付記（goal-loop 子 2 strategy-dedupe、2026-12-05）」を足し、
   446 行目の `approving_human` は消え、今は `human_approval` が同じ照合をすることを書いた。446 行目の本文は書き換えていない。
3. `crates/task-core/src/project_proposal.rs`: `SnapshotDecision.kind` の doc comment に、人の答えの行は kind `resume` で載ること
   （task-dispatch の `project_decider_ts::decision_history` が再開の記録 `pc/resume/question` から作り、`root_key` は答えた問いの key）を足した。
   r1-answer の進捗の「未解決」の 1 件目に当たる。

## 実装前 brief
1. 根本原因: strategy-dedupe は ADR を変える範囲を持たず、付記の文面を進捗の「提案」に置いた。r1-answer は task-core を変えると
   test-affected の範囲が広がるので `SnapshotDecision.kind` の doc を変えなかった。その結果、ADR 2 件と型の説明 1 件が段 fix の後の code と合わない。
2. 責務 owner: 説明の正本である ADR 2 件と、snapshot の型の正本 `task_core::project_proposal::SnapshotDecision`。
3. 既存の再利用先: strategy-dedupe の進捗の「提案」の引用（D5.4 の文面の元）、TS の `SnapshotDecision.kind` の説明と task-dispatch の
   `ANSWER_DECISION_KIND`・`decision_history` の doc（kind `resume` の説明の元）。
4. 選択肢: (i) ADR 446 行目の本文を書き換える → 却下（本文は 2026-11-24 時点の記録。objective も書き換えないと決めている）。
   (ii) 末尾の付記で読み替えを書く → 採用。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 無し（説明の追記だけ。古い経路は strategy-dedupe と r1-answer で消えている）。
7. 不変条件: code の挙動は変わらない。確かめ方は `git diff -U0 -- crates` で doc comment（`///`）以外の行の差分が 0 件であることと、
   下の test-affected・clippy・fmt。

## 書く前に確かめた関数名（今の code にあること。`git grep` の出力）
```
$ git grep -n -E "pub fn human_approval\(|pub fn human_approved\(|fn human_approvals\(|fn strategy_series\(|pub fn check_import\(|fn strategy_r10_|pub fn is_internal\(" -- crates
crates/task-api/src/cos/strategy_gate.rs:395:    fn human_approvals(
crates/task-core/src/discussion_exchange.rs:771:pub fn check_import(req: &ImportRequest, ctx: &InboundContext) -> Result<Inbound, ExchangeRefusal> {
crates/task-core/src/strategy/envelope.rs:117:pub fn human_approved(approval: Option<&DecisionRecord>, content_hash: &str) -> bool {
crates/task-core/src/strategy/envelope/tests.rs:494:fn strategy_r10_approval_field_only_is_not_approval() {
crates/task-core/src/strategy/envelope/tests.rs:527:fn strategy_r10_human_decision_record_approves() {
crates/task-core/src/strategy/mod.rs:317:    pub fn is_internal(&self) -> bool {
crates/task-core/src/strategy/mod.rs:497:pub fn human_approval(a: &DecisionRecord) -> Result<(ApprovalSubject, &str), String> {
crates/task-ops/src/project_overview.rs:680:fn strategy_series(
(exit=0)
$ git grep -n -E "fn human_approval\(&self\)" -- crates/task-core/src/strategy/mod.rs
crates/task-core/src/strategy/mod.rs:742:    fn human_approval(&self) -> Result<(), String> {
$ git grep -n -E "ANSWER_DECISION_KIND: |fn decision_history\(|fn answer_decision\(|QUESTION_RESUME_RULE: " -- crates/task-dispatch
crates/task-dispatch/src/dispatcher/project_decider_ts.rs:54:const ANSWER_DECISION_KIND: &str = "resume";
crates/task-dispatch/src/dispatcher/project_decider_ts.rs:688:fn decision_history(
crates/task-dispatch/src/dispatcher/project_decider_ts.rs:758:fn answer_decision(row: &ProjectControllerDecision) -> Option<SnapshotDecision> {
crates/task-dispatch/src/project_controller.rs:19:pub const QUESTION_RESUME_RULE: &str = "pc/resume/question";
```
→ `task_core::strategy::human_approval`（mod.rs:497）・`envelope::human_approved`・`Input::human_approval`（mod.rs:742）・task-api の
`human_approvals`・task-ops の `strategy_series`・`discussion_exchange::check_import`・`strategy_r10_` の 2 件はすべてある。
`approving_human` は crates・control-ts・web/src に 0 件（下の grep）。

## 直す前の grep の出力（3 か所が古いこと）
```
$ grep -n "^#### D5\|^### D6" agent-docs/adr/2026-11-22-external-llm-discussion-exchange.md
346:#### D5.1 直す前
351:#### D5.2 直した後
377:#### D5.3 付記: envelope-fix の実装（2026-11-22）
396:### D6: RDC home-dev → celeris-chat → MCP で thread_id・project_id・出典で続ける
$ grep -n "human_approval(&DecisionRecord)\|human_approvals\|strategy_series" agent-docs/adr/2026-11-22-external-llm-discussion-exchange.md
(exit=1)
$ grep -n "approving_human\|human_approval" agent-docs/adr/2026-11-23-project-observability-publish.md
446:  - O2 の承認の照合（option が `approve` で主体が人）は子 2 D2.2 と同じ `task_core::strategy::approving_human` を呼ぶ。
(exit=0)
$ grep -n "^## 付記" agent-docs/adr/2026-11-23-project-observability-publish.md
409:## 付記（close-audit、2026-11-24）
423:## 付記（drilldown-api、2026-11-24）
432:## 付記（reclose-audit、2026-11-24）
$ git grep -n "approving_human" -- crates control-ts web/src
(exit=1)
$ grep -n -A4 "pub struct SnapshotDecision" crates/task-core/src/project_proposal.rs
419:pub struct SnapshotDecision {
420-    pub id: String,
421-    /// `ProjectAction` の `kind`。
422-    pub kind: String,
423-    pub rule_id: String,
$ grep -n "resume" crates/task-core/src/project_proposal.rs
(exit=1)
```
→ (1) ADR 2026-11-22 に D5.4 が無く、D5.3 の最後の行は「子 5 の統合の後に、文書の検査が `human_approved` を呼ぶ形にそろえる」のまま。
`human_approval(&DecisionRecord)`・`human_approvals`・`strategy_series` は 0 件。(2) ADR 2026-11-23 は 446 行目だけが `approving_human` を書き、
code には `approving_human` が 0 件。付記は 2026-11-24 の 3 件まで。(3) `SnapshotDecision.kind` の doc は「`ProjectAction` の `kind`」だけで、
`resume` は 0 件。

## 直した後の grep の出力（同じ command）
```
$ grep -n "^#### D5\|^### D6" agent-docs/adr/2026-11-22-external-llm-discussion-exchange.md
346:#### D5.1 直す前
351:#### D5.2 直した後
377:#### D5.3 付記: envelope-fix の実装（2026-11-22）
396:#### D5.4 付記: 人の承認の照合を 1 つに寄せる（2026-12-05、goal-loop 子 2 の strategy-dedupe）
410:### D6: RDC home-dev → celeris-chat → MCP で thread_id・project_id・出典で続ける
$ grep -n "human_approval(&DecisionRecord)\|human_approvals\|strategy_series" agent-docs/adr/2026-11-22-external-llm-discussion-exchange.md
398:- D5.3 の最後の提案は、`human_approved` を文書の検査から呼ぶ形ではなく、照合の本体を `task_core::strategy::human_approval(&DecisionRecord)` 1 つに
403:  （`envelope::human_approved`）は `content_hash`、CoS の strategy の門（`task-api` の `human_approvals`）は `strategy_id` と task の案件、
404:  案件の概要の承認済みの版（`task-ops` の `strategy_series`）は task と `strategy_id` の系列。照合の条件は変えていない（弱めていない）。
(exit=0)
$ grep -n "approving_human\|human_approval" agent-docs/adr/2026-11-23-project-observability-publish.md
446:  - O2 の承認の照合（option が `approve` で主体が人）は子 2 D2.2 と同じ `task_core::strategy::approving_human` を呼ぶ。
458:- 446 行目（付記 reclose-audit の WU dedup-api の読み替え）の「O2 の承認の照合は `task_core::strategy::approving_human` を呼ぶ」の
459:  `approving_human` は消えた。今は `task_core::strategy::human_approval(&DecisionRecord)` が同じ照合（option が `approve` で主体が人）を
461:  `approve`）とまとめて行い、問いの文書と承認した人を返す。O2（`task_ops::project_overview` の `strategy_series`）は `human_approval` を呼び、
(exit=0)
$ grep -n "^## 付記" agent-docs/adr/2026-11-23-project-observability-publish.md
409:## 付記（close-audit、2026-11-24）
423:## 付記（drilldown-api、2026-11-24）
432:## 付記（reclose-audit、2026-11-24）
456:## 付記（goal-loop 子 2 strategy-dedupe、2026-12-05）
$ git grep -n "approving_human" -- crates control-ts web/src
(exit=1)
$ grep -n -A4 "pub struct SnapshotDecision" crates/task-core/src/project_proposal.rs
419:pub struct SnapshotDecision {
420-    pub id: String,
421-    /// `ProjectAction` の `kind`。人の答えで問いの止まりを解いた行は `resume` で載る: task-dispatch の
422-    /// `project_decider_ts::decision_history` が再開の記録（validation `pc/resume/question`）から作り、`root_key` は
423-    /// 答えた問いの key（判断の履歴の窓より古い答えも末尾に載る）。
$ grep -n "resume" crates/task-core/src/project_proposal.rs
421:    /// `ProjectAction` の `kind`。人の答えで問いの止まりを解いた行は `resume` で載る: task-dispatch の
422:    /// `project_decider_ts::decision_history` が再開の記録（validation `pc/resume/question`）から作り、`root_key` は
(exit=0)
```
→ (1) D5.4 が 396 行目（D5.3 の後、D6 の前）にある。(2) 付記が 456 行目（末尾）にあり、446 行目の本文はそのまま。(3) kind の doc に `resume` がある。

## 文面について
- D5.4 は strategy-dedupe の進捗の「提案」の引用を元にした。見出しの番号を D5.4 にしたほか、次の 2 点を今の code に合わせて直した:
  1 行目の「上の提案は」を「D5.3 の最後の提案は」にした（D5.3 の直後でなく D5.4 の節になったため）。CoS の strategy の門と案件の概要が比べる
  相手を「`strategy_id`」から、code のとおり「`strategy_id` と task の案件」（`strategy_gate.rs` の `human_approvals`）と
  「task と `strategy_id` の系列」（`project_overview.rs` の `strategy_series`）にした。
- doc comment は `JsonSchema` の description に入る。repo に生成済みの schema の file は無い（`git grep -ln progress_epoch -- '*.json' ':!agent-docs/progress'`
  が 0 件、`schema_for!` で `SnapshotDecision` を出す所も 0 件）。task-core は task-dispatch に依存しないので intra-doc link にせず backtick で書いた。

## 変更（commit の件名）
- `goal-loop doc-sync: 承認の照合の一本化と R1 の答えの kind resume を ADR 2 件の付記と SnapshotDecision の doc に書く`
- `goal-loop doc-sync: 進捗に提出時の HEAD の test-affected の結果を書き、status を done にする`

## LoC の差分（基準は `$CELERIS_WU_BASE`、`git diff --numstat`）
- production の code: 0 行（`project_proposal.rs` は doc comment の +3 −1 だけ）。試験: 0 行。文書: ADR +25（D5.4 の 14 行、付記の 11 行）。
- 重複: 変えていない（説明の追記だけ）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `git diff -U0 -- crates | grep '^[+-]' | grep -v '^[+-][+-]' | grep -v '^[+-] *///'` → 出力なし、exit 1（doc comment 以外の差分 0 件）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `bash scripts/dev/test-affected.sh` → exit 0（Rust: 8973 tests run, 8973 passed, 35 skipped。web: Test Files 108 passed (108)  Tests 777 passed (777)。test-ts-verify: 20 passed。repo-health: 出力なし）。対象は task-core の逆依存の crate 13 個と web・ts-verify
- 範囲の check: `sh "$CELERIS_WU_SCOPE_PATHS"` → 上の 3 path と、この進捗 1 path だけ

## 本番への移行
- 無し（文書と doc comment だけ。config・DB・release の変更は無い）。

## 未解決
- r1-answer の「未解決」の 2 件目（`no_progress:`・`root_failed:`・`attempts_exhausted:` の答えの後の待ち）は、この WorkUnit の範囲の外で未確認のまま。

## 提案
- 無し。
