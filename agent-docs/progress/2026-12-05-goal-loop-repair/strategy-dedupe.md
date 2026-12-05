---
title: goal-loop 子 2 strategy-dedupe — 人の承認の照合を 1 か所に寄せ、is_internal の写しを消す
tasks: [01M9297Q6DFJ8AMHNJ404ZJTH4]
status: done
updated: 2026-12-05
---
# goal-loop 子 2 strategy-dedupe — 人の承認の照合を 1 か所に寄せ、is_internal の写しを消す

完了日: 2026-12-05

対象は task の (b)（envelope の R10 と承認の照合の重複）と (e) の is_internal・ParentCheckpointCriterion。
基準は `$CELERIS_WU_BASE`（この WorkUnit の base）。高 risk の path（store・transition.rs など）は触っていない。

## 結論
- (b) R10 は直す前から自己申告の承認を拒否していた（既に直っていた）。`strategy_r10_` の試験 2 件を足し、直す前の
  コードで pass することを確かめた。取り込みの経路（task-core の `discussion_exchange`、task-api の import、MCP の propose）も
  `approval` の欄を名前で拒否し、R10 の文脈に決定の記録を渡さない（`approval: None`）。既存の試験が pass する。
- (b) 承認の照合の重複を `task_core::strategy::human_approval(&DecisionRecord)` 1 つに寄せた。照合の条件は弱めていない。
- (e) `strategy::Reference::is_internal` を `pub` にし、`parent_checkpoint.rs` と `project_overview.rs` の写しを消した。
- (e) `ParentCheckpointCriterion` は既に無い（`git grep` 0 件）。

## 実装前 brief
1. 根本原因: 人の承認の照合（D2.2）を、envelope 側（`envelope::human_approved`）と文書の検査（`Input::human_approval`）が
   それぞれ書いていた（ADR 2026-11-22-external-llm-discussion-exchange D5.3 付記の「子 5 の統合の後にそろえる」が未実施）。
   CoS の strategy の門（`task-api` の `human_approvals`）と案件の概要（`task-ops` の `strategy_series`）も key・answered・
   最後の回答の照合を手で並べていた。is_internal は子 8 の時に `parent_checkpoint.rs` と `project_overview.rs` に写した。
2. 責務 owner: `crates/task-core/src/strategy/mod.rs`（D2.2 の承認の決定の key・問い・照合の正本）と `strategy::Reference`。
3. 既存の再利用先: `approval_subject`・`approval_decision_key`・`DecisionRecord::from_row`・`crate::is_human_principal`。
   試験は envelope の `external_exchange_envelope_*`、strategy の `strategy_contract_*`、`discussion_exchange` の `external_exchange_*`。
4. 選択肢: (i) `envelope::human_approved`（真偽）を文書の検査から呼ぶ — 文書の検査は違反の理由を要るので不採用。
   (ii) 照合の本体を `strategy::human_approval(&DecisionRecord) -> Result<(ApprovalSubject, &str), String>` に置き、
   呼ぶ側は問いの文書が照らす相手と同じかだけを比べる — 採用。理由を返せ、概要が承認した人も取れる。
5. 新しい状態・分岐・fallback・port: 無し（新しい型も無い。戻り値は既存の `ApprovalSubject` と `&str` の組）。
6. 撤去対象: `strategy::approving_human`（`human_approval` に入れた）、`Input::human_approval` と `envelope::human_approved` の
   照合の本体、`strategy_gate::human_approvals` と `project_overview::strategy_series` の手書きの照合、
   `parent_checkpoint::is_internal` と `project_overview::is_internal`。
7. 不変条件: 承認は決定の記録（問いが name と sha256 を 1 回ずつ、key が問いの版の `strategy-approve-v<n>`、answered、最後の回答が
   `human:<名前>` の approve、問いの sha256 が内容と同じ）からだけ導く。envelope の `approval` の欄は承認にも外へ出す許可にもならない。
   確かめる試験: `strategy_r10_*`・`external_exchange_envelope_*`・`strategy_contract_approval_*`・`strategy_gate_*`・`project_overview_*`。

## 変更（commit の件名）
- `goal-loop strategy-dedupe: 人の承認の照合を strategy::human_approval 1 つに寄せ、is_internal の写しを消す`
  - `crates/task-core/src/strategy/mod.rs`: `approving_human` を消し `human_approval` を置いた。`Input::human_approval` は
    `human_approval` を呼び、問いの文書（name・版・sha256）が文書と同じかだけを比べる。`Reference::is_internal` を `pub` にした。
  - `crates/task-core/src/strategy/envelope.rs`: `human_approved` は `human_approval` を呼び、問いの sha256 と `content_hash` を比べるだけにした。
  - `crates/task-api/src/cos/strategy_gate.rs`: `human_approvals` は `human_approval` を呼び、`strategy_id` と案件を比べるだけにした。
  - `crates/task-ops/src/project_overview.rs`: 承認済みの版は `human_approval` で決める。`is_internal` の写しを消し `Reference::is_internal` を呼ぶ。
  - `crates/task-core/src/parent_checkpoint.rs`: `is_internal` の写しを消し `Reference::is_internal` を呼ぶ。
  - `crates/task-core/src/strategy/envelope/tests.rs`: `strategy_r10_approval_field_only_is_not_approval` と
    `strategy_r10_human_decision_record_approves` を足した（守る不変条件と既存の試験で足りない理由は試験の doc に書いた）。

## 直す前と後の試験の出力
直す前（試験だけを足し、production の code は base のまま）:
```
$ cargo nextest run -p task-core --status-level pass strategy_r10_ external_exchange_import_injection_stays_discussion \
    external_exchange_propose_is_mcp_draft external_exchange_envelope_
        PASS ... task-core strategy::envelope::tests::strategy_r10_approval_field_only_is_not_approval
        PASS ... task-core strategy::envelope::tests::strategy_r10_human_decision_record_approves
        PASS ... task-core strategy::envelope::tests::external_exchange_envelope_self_reported_approval_rejected
        PASS ... task-core discussion_exchange::tests::external_exchange_propose_is_mcp_draft
        PASS ... task-core discussion_exchange::tests::external_exchange_import_injection_stays_discussion
     Summary [   0.283s] 14 tests run: 14 passed, 1522 skipped
```
→ R10 は直す前から、`approval` の欄だけの文書（approved・proposed・discussion のどれでも）を `R10` だけで拒否し、
confidential を外へ出すときは `R10`・`R13` で拒否していた。欄を消して `human:` の決定の記録を渡すと受理し、`mcp:`・`cos:`・
`operator:` の回答では受理しなかった。取り込み（import）は `approval` の欄を `SELF_REPORTED` で拒否し、MCP の propose の
`approved` は `R10`・`R11` で拒否していた。task-api の `chat_exchange_consent_granted_by_is_caller`・
`chat_exchange_import_injection_not_approval` と celeris-mcp の `mcp_discussion` も同じ拒否を試験している（下の test-affected で pass）。

直した後（同じ command）: `14 tests run: 14 passed, 1522 skipped`。`cargo nextest run -p task-core strategy parent_checkpoint discussion_exchange`
→ `106 tests run: 106 passed`。

重複の前後（`git grep`）:
```
直す前
$ git grep -n "fn is_internal(" -- crates/task-core crates/task-ops crates/task-api
crates/task-core/src/parent_checkpoint.rs:653:fn is_internal(r: &Reference) -> bool {
crates/task-core/src/strategy/mod.rs:316:    fn is_internal(&self) -> bool {
crates/task-ops/src/project_overview.rs:355:fn is_internal(r: &Reference) -> bool {
$ git grep -c ParentCheckpointCriterion -- crates web scripts docs   → 出力なし、exit=1（0 件）
照合: envelope.rs の human_approved の本体、mod.rs の Input::human_approval の本体、approving_human、
      strategy_gate.rs と project_overview.rs の手書きの照合（approving_human を呼ぶ）

直した後
$ git grep -n "fn is_internal(" -- crates/task-core crates/task-ops crates/task-api
crates/task-core/src/strategy/mod.rs:317:    pub fn is_internal(&self) -> bool {
$ git grep -c ParentCheckpointCriterion -- crates web scripts docs   → 出力なし、exit=1（0 件）
照合の本体: crates/task-core/src/strategy/mod.rs の pub fn human_approval だけ。
呼ぶ側: envelope.rs の human_approved、mod.rs の Input::human_approval、strategy_gate.rs の human_approvals、
        project_overview.rs の strategy_series。approving_human は 0 件。
```

## LoC と重複の差分（基準は `$CELERIS_WU_BASE`、`git diff --numstat`）
- production（Rust）: +52 −81（純減 29 行）。`strategy/mod.rs` +30 −32、`envelope.rs` +8 −16、`strategy_gate.rs` +6 −10、
  `project_overview.rs` +6 −13、`parent_checkpoint.rs` +2 −10。
- 試験: +60 −0（`strategy/envelope/tests.rs` の `strategy_r10_` 2 件。増えた理由: task が `strategy_r10_` の試験を求めたため）。
- 文書: ADR は変えていない（この WorkUnit の範囲の外。付記の文面は「提案」に書いた）。
- 重複: `is_internal` の実装 3 → 1。人の承認の照合の実装 2（envelope・文書の検査）＋ 手書きの照合 2（strategy の門・案件の概要）→ 1。
  `ParentCheckpointCriterion` 0 → 0。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `bash scripts/dev/test-affected.sh` → exit 0（Rust: 8964 tests run, 8964 passed, 35 skipped。web: 108 files, 777 tests passed。
  test-ts-verify: 20 passed。repo-health: verdict=pass new=0 worsened=0。attempt 2 の ADR の取り消しの commit の後に再実行した）
- `cargo nextest run -p task-core strategy_r10_ external_exchange_import_injection_stays_discussion external_exchange_propose_is_mcp_draft external_exchange_envelope_`
  → 14 tests run: 14 passed
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- 範囲の check（計画の check と同じ command）→ exit 0。`sh "$CELERIS_WU_SCOPE_PATHS"` は上の 7 path（code 6・進捗 1）だけ

## 差し戻しの対応（attempt 2）
- 前回の run の後の範囲の check が `agent-docs/adr/2026-11-22-external-llm-discussion-exchange.md` を範囲外として落とした
  （この WorkUnit の範囲は strategy・parent_checkpoint・discussion_exchange・project_overview・strategy_gate・task-api の試験・進捗）。
- ADR の付記を取り消し（base と同じ内容に戻した）、同じ文面を下の「提案」に移した。code と試験は前回の commit から変えていない。

## 未解決
- 無し。publish の署名の照合（`task_core::publish::signoff_state`）は key・問いの形・意味が違う（manifest の署名）ので寄せていない（規約 8）。

## 提案
- ADR 2026-11-22-external-llm-discussion-exchange の D5.3 の後に、次の付記を足す（この WorkUnit は ADR を変える範囲を持たないので、
  統合か closeout で足す）。D5.3 の「子 5 の統合の後に、文書の検査が `human_approved` を呼ぶ形にそろえる」を実施した記録になる。

  > #### D5.3 付記: 人の承認の照合を 1 つに寄せる（2026-12-05、goal-loop 子 2 の strategy-dedupe）
  >
  > - 上の提案は、`human_approved` を文書の検査から呼ぶ形ではなく、照合の本体を `task_core::strategy::human_approval(&DecisionRecord)` 1 つに
  >   置く形で実施した。文書の検査は違反の理由を要り、`human_approved` は真偽しか返さないため。`human_approval` は D2.2 の 2〜5（問いが name と
  >   sha256 を 1 回ずつ書く、key が問いの版の `strategy-approve-v<n>`、answered、最後の回答が `human:<名前>` の `approve`）を照らし、
  >   問いの文書と承認した人を返す。満たさなければ理由を返す。
  > - 呼ぶ側は、問いの文書が照らす相手と同じかだけを比べる: 文書の検査（`Input::human_approval`）は name・版・sha256、envelope の R10・R13
  >   （`envelope::human_approved`）は `content_hash`、CoS の strategy の門（`task-api` の `human_approvals`）と案件の概要の承認済みの版
  >   （`task-ops` の `strategy_series`）は `strategy_id`。照合の条件は変えていない（弱めていない）。
  > - 最後の回答だけを見る `strategy::approving_human` は消した（`human_approval` の中に入れた）。ADR 2026-11-23-project-observability-publish の
  >   O2 が呼ぶと書いた `approving_human` は、今は `human_approval` を指す。
  > - envelope の `approval` の欄（自己申告）は今も R10 で拒否し、取り込み（`discussion_exchange::check_import`）は欄の名前で拒否する。試験は
  >   `strategy_r10_approval_field_only_is_not_approval` と `strategy_r10_human_decision_record_approves`。
- ADR 2026-11-23-project-observability-publish の 446 行目（O2 の照合は `task_core::strategy::approving_human` を呼ぶ）は、上の付記で
  `human_approval` を指すと読み替える。同じ統合か closeout で ADR 側に付記を足すのがよい。
