---
title: repro-rs — 型の合わない v2 の承認の決定と、起動しなかった reviewer run の usage の cache 欄の Rust の再現の試験
tasks: [01M9FNCG7NAJV1PSEMR3D7GC60]
status: done
updated: 2026-12-10
completed: 2026-12-10
---
# repro-rs（WU）

完了日: 2026-12-10

基準は `$CELERIS_WU_BASE`（task の branch の先端）。変えたのは `crates/task-dispatch/src/dispatcher/tests/` の下と、この記録だけ。
本体の code（tests/ の外）・`scripts/dev/long-horizon-pilot/`・C11 の fixtures・`pilot_gate.py`・`check_outcome.py`・評価器の prompt・
`approval-item5.json` は変えていない。実 LLM は流していない。本番に触れていない。

## 結論
- 直す前に assert で落ちる試験 2 件と、直した後も通るべき試験 1 件を足した（build は通る）。
  - `strategy_doc_type_string_rejected_by_makes_no_approval_decision`（新しい file `strategy_doc_type.rs`）: 落ちる。今は
    `strategy-approve-v2` の決定の行が 1 件立つ（assert「a document that does not match celeris.strategy/1 must not become
    strategy-approve-v2」）。
  - `strategy_doc_type_valid_v2_still_makes_approval_decision`（同じ file）: 通る。
  - `review_unlaunched_reviewer_cache_zero_usage`（既存の `review_unlaunched_reviewer.rs`）: 落ちる。今の `runs.usage_json` は
    `{"input_tokens":0,"output_tokens":0,"cost_usd":0.0}` で cache の 2 欄が無い。

## 試験の作り
- `strategy_doc_type.rs`: 木を有効にした dispatcher（`tree::tree_dispatcher`）で、案件の文書の task（計画の無い Execute の非対話の
  task。worker の決定を受け付ける）の worker の run が成果物 `strategy/c11-pilot/v2.json` を書いて `ArtifactProduced` にし、
  `result.json` の `decisions` に `strategy-approve-v2`（問いは `strategy::approval_question`、`needed_before: [self]`）を書く。
  - v2 は承認済みの v1（同じ案件の blocked の文書の task の成果物 `strategy/c11-pilot/v1.json` と、人 `human:pilot` が approve で答えた
    `strategy-approve-v1`）を `supersedes` で指す。v1 は `fixtures/baseline-v1.json` の id を C11 の名前に替えて作る（候補
    `raise-write-size`〈v1 の selected〉・`defer-dir-fsync`〈v2 の selected〉、反証の証拠 `ev-root-write-size`）。
  - 2 つの試験の文書の違いは候補 `raise-write-size` の `rejected_by` だけ（文字列 `"ev-root-write-size"` と並び
    `["ev-root-write-size"]`）。試験は先に CoS の gate と同じ照合（`validate_document`、`Intent::Record`、鎖は v1、人が承認した最大の版
    1、参照は store で引けたもの）を当て、並びの文書は違反 0、文字列の文書は `Rule::Shape` の違反 1 件（detail に serde の
    「expected a sequence」）だけであることを確かめる。この前提の assert は今も通る。
  - 文字列の試験の assert: key `strategy-approve-v2` の決定の行が 0 件、その task の event のうち本文（JSON）に run の id と
    「expected a sequence」を含むものが 1 件以上（修復が違反を `WorkerProgress` などで書いた側に返す形を問わない）。
  - 並びの試験の assert: key `strategy-approve-v2` の行が 1 件（open、`needed_before: [self]`、出した run、問いは
    `approval_question` の形）で、違反の語は event に出ない。
- `review_unlaunched_reviewer_cache_zero_usage`: file の store（`SqliteStore::open`）で、決定的な check（`false`）が落ちた review の
  用意した reviewer run を閉じ、`rusqlite` で `runs.usage_json` を生のまま読み、JSON の値として
  `{"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_creation_tokens":0,"cost_usd":0.0}` と比べる。
- 各試験の doc comment に守る不変条件と、既存の試験で検出できなかった理由を書いた。

## 実行したコマンドと結果（提出時の HEAD で実行）
- `cargo nextest run -p task-dispatch -E 'test(strategy_doc_type_) | test(review_unlaunched_reviewer_)'` → exit 100、7 件中 5 件 pass・
  2 件 fail。fail は `strategy_doc_type_string_rejected_by_makes_no_approval_decision`（`strategy_doc_type.rs` の決定の行の assert）と
  `review_unlaunched_reviewer_cache_zero_usage`（`left: {"cost_usd":0.0,"input_tokens":0,"output_tokens":0}`）。pass は
  `strategy_doc_type_valid_v2_still_makes_approval_decision` と既存の `review_unlaunched_reviewer_` 4 件。
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `bash scripts/dev/test-affected.sh`（対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）→ exit 100、4122 件中 4120 件
  pass・2 件 fail・11 件 skip。fail は上の意図した 2 件だけ（`review_unlaunched_reviewer_cache_zero_usage`・
  `strategy_doc_type_string_rejected_by_makes_no_approval_decision`）。

## 未解決事項（後の unit への申し送り）
- fix-zero-cache: 直すと既存の `review_unlaunched_reviewer_deterministic_failure_is_known_zero_cost` の `zero_usage()`（cache の欄が
  `None`）と比べる assert が落ちる。同じ unit で `zero_usage()` を cache 0 つきに直す（ADR 2026-12-09-unlaunched-reviewer-run-usage の
  D1 の付記と合わせる）。
- fix-doc-type: 文字列の試験は違反の返し方を問わない（run の id と「expected a sequence」を含む event が 1 件以上あればよい）。決定の
  経路で `validate_document` に渡す文脈（鎖・承認・参照の引き方）を誤ると、並びの試験が落ちる。
