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
- `crates/task-ops/src/project_snapshot/strategy_approval.rs`（新規。2 回目の run で dispatcher の `tree_units/strategy_approval.rs` から移した）:
  `strategy_approval_check`（`worker_decisions` に渡す `verify`）。key が `strategy-approve-v` で始まる要求の文書を読み、`validate_document`
  （`Intent::Record`）の違反を rule の code・path・detail で返す。成果物の file は `strategy_series` と同じ `artifact_bytes` で読む。
  `crates/task-ops/src/project_snapshot.rs` に `mod strategy_approval;` と `pub use strategy_approval::strategy_approval_check;` の 2 行。
- `crates/task-dispatch/src/dispatcher/tree_units.rs`: `worker_decisions` は `strategy_approval_check` を `verify` に渡す（値渡しの `impl FnMut`）。
  未回答の決定の上限の残り `cap` の計算（同じ式）を `task_core::decision::open_decision_room` に移した。dispatcher の module の本体の行は
  base の 32121 から 32117（repo health の `size.responsibility-growth` が悪化しない）。
- 試験: `tests/strategy_doc_type.rs`（`Setup`・`RejectedBy`・`run_v2_writer` を `pub(super)` にしただけ）、`tests/nontree_decisions.rs`（下）。
- `scripts/dev/long-horizon-pilot/stub_harness.py`: v1・v2 の `research_question.references` に文書を書く task 自身、v2 の反証の証拠に `source`。
- `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` の付記、`docs/architecture-map.md` の「決定の要求・plan/phase gate」の行。

## 実装前 brief
1. 根本原因: 決定を作る経路（`worker_decisions` → `prepare_worker_decisions`）が承認の要求の指す文書を読まない。症状は型の合わない v2 の
   `strategy-approve-v2` が決定になり、代役と controller が読めない文書を承認した。
2. 責務 owner: 決定の要求の検証（`task_core::decision`）と、その入力を集める dispatcher の `worker_decisions`。
3. 既存の再利用先: `validate_document`、`approval_subject`・`human_approval`、受け付けなかった要求の経路（ADR 2026-11-18）、
   `strategy_series` の文脈の導き方、`task_ops::workspace::local_dir`・`task_ops::knowledge::read_page`。
4. 選択肢: (a) 検証に `verify` を足し、`worker_decisions` が task-ops の `strategy_approval_check` で文書を照らす（採用。拒否は既存の経路に乗る。
   読み手は dispatcher の module に置くと repo health の `size.responsibility-growth` が悪化し、task-core の `strategy` は store を読まない module なので、
   `strategy_series` と同じ task-ops の `project_snapshot` に置いた）。(b) 決定を記録した後に取り下げる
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

## 実行したコマンドと結果
2 回目の run（run 01M9FXMM8RN9EZXW7R51P7AV3R）の commit「承認の要求の文書の照合を task-ops の project_snapshot に移し、dispatcher の module の行を
増やさない（cap の計算を task_core::decision に移す）」と、この記録の更新の commit で実行:
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（verdict pass、new 0・worsened 0。dispatcher の module 32121 → 32117）。
  1 回目の移動の直後は `arch-map.wrong_path`（architecture-map の旧い path）で exit 1、直して exit 0。
- `cargo nextest run -p task-dispatch -E 'test(strategy_doc_type_) | test(review_unlaunched_reviewer_) | test(nontree_) | test(tree_decisions) | test(goal_loop_impl_e2e_strategy) | test(decision)'`
  → exit 0、98 件 pass（`strategy_doc_type_` 2 件、`cap` を使う `nontree_decisions_over_the_open_limit_are_bundled` を含む）。
- `cargo nextest run -p task-core -E 'test(decision) | test(strategy)'` → exit 0、119 件 pass。`cargo nextest run -p task-ops -E 'test(strategy) | test(snapshot)'` → exit 0、40 件 pass。
- `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/pivot-stub-fix"` → exit 0（約 199 秒。9b: strategy-replan → stub CoS v2 →
  strategy_v2 approve → strategy-next root 2、end=achieved、o1 reached）。
- `bash scripts/dev/test-affected.sh` → exit 0（9078 件 pass・36 skipped、web の型検査と unit、repo health は verdict pass）。repo health は基準が
  main との merge-base なので、task の branch の先行の変更による `dup.contract` の候補の warning（`UsageError` が `pilot_budget.py` を含む 3 file）が
  worsened 1 として出る。fail 級ではなく、この unit の変更ではない。
- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
- 範囲 check（計画の `"scope": true` の command）→ exit 1。範囲の外は `crates/task-ops/src/project_snapshot.rs`（上の 2 行）だけ。下の「範囲の外の path」。

1 回目の run（run 01M9FVP5ESZ34738MPH0W9Y4GT）: 照合を dispatcher の `tree_units/strategy_approval.rs` に置き、`test-affected` が repo health の
`size.responsibility-growth`（dispatcher の module 32121 → 32382、worsened）で exit 1。stub を直す前の stub の E2E は 1 回目 exit 1（v1 の setup task が
ready のまま。`research_question.references` が空）、2 回目 exit 1（v2 の承認の要求が決定にならず wall_limit。反証の証拠に `source` が無い）。

## 範囲の外の path（replan の申告）
照合の読み手の置き場所の候補と、範囲 check との関係:
- dispatcher の `tree_units/`（範囲の中）: dispatcher の module の本体の行が増え、repo health の `size.responsibility-growth` が fail（1 回目の run）。
- `crates/task-core/src/strategy/`（範囲の中）: この module は「store を読まない」純関数の module（ADR 2026-11-21-strategy-evidence-contract、
  `strategy/mod.rs` の冒頭）で、照合の読み手（events・決定・案件・参照を store で引く）を置くとその設計を崩す。範囲の外の回避策に当たるので選ばない。
- `crates/task-ops/src/project_snapshot/`（範囲の中、採用）: 文脈の導き方の `strategy_series` と成果物の読み `artifact_bytes` と同じ module。
  ただし module の宣言と crate の外への公開の 2 行は `crates/task-ops/src/project_snapshot.rs` に要り、範囲 check の正規表現
  `crates/task-ops/src/project_snapshot/` はこの file を含まない。
申告: 範囲 check の許す path に `crates/task-ops/src/project_snapshot\.rs$` を足す replan。この branch の成果は足した範囲 check で exit 0 になる
（範囲の外の path はこの 1 file だけ）。

## 次の run でやること
- replan で範囲 check に `crates/task-ops/src/project_snapshot\.rs$` が入ったら、範囲 check を流し直し、提出時の HEAD で check（`strategy_doc_type_`・
  test-affected・fmt・clippy・ADR の grep・stub の E2E）を確かめ、この記録の front matter を `status: done` にする。

## 未解決事項（後の unit への申し送り）
- fix-driver: 受け付けなかった要求のまとめの決定（key `rejected`）に代役の driver が答えないと、実 LLM の試行は文書の task で止まり壁時計で終わる。
  代役が答えるか、止めて人に返すかを決め、ADR の同じ付記に書き足す（`rejected_by_not_list` も同じ付記）。
- 提案: CoS の `task.create` の gate（`crates/task-api/src/cos/strategy_gate.rs` の `Reader` の `chain`・`references`・`lookup`）は、この unit が
  `strategy::previous_versions`・`lookup_references` と task-ops の `project_snapshot/strategy_approval.rs` に置いた鎖・参照の引き方と同じ処理を持つ。task-api は
  この unit の範囲の外なので変えていない。gate の鎖と参照の並べ方を `strategy::previous_versions`・`lookup_references` に替え、参照 1 件の引き方
  （task・artifact・commit・chat・knowledge）を task-ops の `project_snapshot/strategy_approval.rs` の 1 か所に寄せる後続を提案する。
