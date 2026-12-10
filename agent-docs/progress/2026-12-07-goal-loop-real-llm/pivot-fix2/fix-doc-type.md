---
title: fix-doc-type — 型に合わない戦略の文書では承認の決定を作らず、違反を書いた側に返す
tasks: [01M9FNCG7NAJV1PSEMR3D7GC60]
status: running
updated: 2026-12-10
---
# fix-doc-type（WU）

基準は `$CELERIS_WU_BASE`（task の branch の先端。done の repro-rs・repro-py・fix-zero-cache を含む）。`worker_finish.rs`・task-core の store・events・
`scripts/dev/long-horizon-pilot/` の `driver.py`・`pilot_gate.py`・`check_outcome.py`・C11 の fixtures・oracle・評価器の prompt・`approval-item5.json` は
変えていない。実 LLM は流していない。本番に触れていない。設計の記録は ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-10（unit pivot-fix2）。

## 変えたもの
- `crates/task-core/src/decision.rs`: `prepare_worker_decisions` を `prepare_worker_decisions_verified`（引数 `verify`）にした。形・指す先・key の検査を
  通った要求ごとに `verify` を呼び、`Err(理由)` の要求を既存の `rejected` と受け付けなかった要求のまとめの決定に入れる。
  単体試験（`decision/tests.rs`、範囲の外で変えていない）は `#[cfg(test)]` の 6 引数の入口（`verify` が全て通す）を呼ぶ。
- `crates/task-core/src/strategy/mod.rs`: 記録の意図の文脈 `record_context`、鎖の `previous_versions`（型 `ArtifactRead`）、参照の `lookup_references`。
- `crates/task-ops/src/project_snapshot/strategy_series.rs`: 系列の stale の文脈を `record_context` で作る（`project_id` は文書の task の案件。
  使う違反は今までどおり `Stale`・`ContentHash` だけで、結果は変わらない）。
- `crates/task-dispatch/src/dispatcher/tree_units/strategy_approval.rs`（新規）と `tree_units.rs`: `worker_decisions` の `verify`。key が
  `strategy-approve-v` で始まる要求の文書を読み、`validate_document`（`Intent::Record`）の違反を rule の code・path・detail で返す。
- 試験: `tests/strategy_doc_type.rs`（`Setup`・`RejectedBy`・`run_v2_writer` を `pub(super)` にしただけ）、`tests/nontree_decisions.rs`（下）。
- `scripts/dev/long-horizon-pilot/stub_harness.py`: v1・v2 の `research_question.references` に文書を書く task 自身、v2 の反証の証拠に `source`。
- `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` の付記、`docs/architecture-map.md` の「決定の要求・plan/phase gate」の行。

## 実装前 brief
1. 根本原因: 決定を作る経路（`worker_decisions` → `prepare_worker_decisions`）が承認の要求の指す文書を読まない。症状は型の合わない v2 の
   `strategy-approve-v2` が決定になり、代役と controller が読めない文書を承認した。
2. 責務 owner: 決定の要求の検証（`task_core::decision`）と、その入力を集める dispatcher の `worker_decisions`。
3. 既存の再利用先: `validate_document`、`approval_subject`・`human_approval`、受け付けなかった要求の経路（ADR 2026-11-18）、
   `strategy_series` の文脈の導き方、`task_ops::workspace::local_dir`・`task_ops::knowledge::read_page`。
4. 選択肢: (a) 検証に `verify` を足し、dispatcher が文書を照らす（採用。拒否は既存の経路に乗る）。(b) 決定を記録した後に取り下げる
   （人に一度出てしまう）。(c) 違反の規則を `Shape` に絞る（検査を緩める。他の違反の文書も承認に進む）。
5. 新しい状態・分岐・fallback・port: 無し（`verify` は検証の 1 段。event の種類・表・状態は足さない）。
6. 撤去対象: 6 引数の `prepare_worker_decisions` の本番の呼び出し（`_verified` に置き換え。6 引数は単体試験の入口だけ）。
7. 不変条件: 型・契約に合わない文書の承認の要求は決定にならず書いた run に理由が返る（`strategy_doc_type_string_…`）。型の合う文書は従来どおり
   決定になる（`strategy_doc_type_valid_…`、`nontree_recorded_strategy_approval_matches_only_a_human_answer`）。

## 試験を変えた理由（契約の変更）
- `strategy-approve-v<n>` は、問いが指す文書が照合を通るときだけ決定になる key になった。`nontree_decisions.rs` の汎用の決定の試験 3 件
  （`nontree_atomic_decisions_recorded_with_parent`・`_without_parent`・`nontree_resubmitted_same_key_and_question_adds_no_row`）は、文書の無い
  `strategy-approve-v1` を汎用の決定の例に使っていたので、key を `plan-approve-v1` にした。守る不変条件（非木の task の決定の記録・再提出で
  行が増えない）と assert は同じ。
- (e) `nontree_recorded_strategy_approval_matches_only_a_human_answer` は文書の無い承認の要求を記録していた。型の合う v2 を成果物にして承認を
  求める `strategy_doc_type` の作り（非木の task）に替え、人・`cos:`・`operator:` の答えの照合の assert は同じにした。

## 実行したコマンドと結果（提出時の HEAD で実行）
1 回目の run（run 01M9FVP5ESZ34738MPH0W9Y4GT）の commit「承認の要求 strategy-approve-v<n> は指す戦略の文書が照合を通るときだけ決定にし、違反を書いた run に返す」で実行:
- `cargo nextest run -p task-dispatch -E 'test(strategy_doc_type_) | test(review_unlaunched_reviewer_) | test(nontree_) | test(tree_decisions) | test(goal_loop_impl_e2e_strategy)'`
  → exit 0、42 件 pass（`strategy_doc_type_` 2 件を含む）。
- `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/pivot-stub-fix"` → exit 0（9b: strategy-replan → stub CoS v2 → strategy_v2 approve →
  root 2、end=achieved、o1 reached）。stub を直す前は 1 回目 exit 1（v1 の setup task が ready のまま。`research_question.references` が空）、2 回目 exit 1
  （v2 の承認の要求が決定にならず wall_limit。反証の証拠に `source` が無い）。
- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
- `bash scripts/dev/test-affected.sh` → exit 1。repo health の `size.responsibility-growth` が fail（module `crates/task-dispatch/src/dispatcher` の本体の行
  32382、worsened 2）。新しい file `dispatcher/tree_units/strategy_approval.rs` と `worker_decisions` の呼び出しの行が dispatcher の module に増えたため。
  試験の段には進んでいない。

## 次の run でやること（health の fail の直し）
- 文書の読みを dispatcher の module の外に移す: `dispatcher/tree_units/strategy_approval.rs` を `crates/task-core/src/strategy/` の下の submodule に移し、
  task-ops の `workspace::local_dir`（成果物の file の読み）と `knowledge::read_page`（knowledge の参照）は dispatcher から closure で渡す。
  `strategy` の module の注釈（store を読まない）に、この submodule だけが store を読むことを書く。
- `worker_decisions` の呼び出しを base と同じ 3 行に収める（`verify` を変数にし、引数を 1 行に）。dispatcher の module の本体の行を base から増やさない。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0 を確かめてから test-affected・clippy・fmt・stub の E2E・範囲 check を流し直す。

## 未解決事項（後の unit への申し送り）
- fix-driver: 受け付けなかった要求のまとめの決定（key `rejected`）に代役の driver が答えないと、実 LLM の試行は文書の task で止まり壁時計で終わる。
  代役が答えるか、止めて人に返すかを決め、ADR の同じ付記に書き足す（`rejected_by_not_list` も同じ付記）。
- 提案: CoS の `task.create` の gate（`crates/task-api/src/cos/strategy_gate.rs` の `Reader` の `chain`・`references`・`lookup`）は、この unit が
  `strategy::previous_versions`・`lookup_references` と dispatcher の `strategy_approval.rs` に置いた鎖・参照の引き方と同じ処理を持つ。task-api は
  この unit の範囲の外なので変えていない。gate の鎖と参照の並べ方を `strategy::previous_versions`・`lookup_references` に替え、参照 1 件の引き方
  （task・artifact・commit・chat・knowledge）を task-ops の 1 か所に寄せる後続を提案する。
