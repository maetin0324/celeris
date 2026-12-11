---
title: repro-doc — 再現の試験 strategy_rewrite_detail_・key_・approve_（直す前に assert で落ちる）
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# repro-doc（WU、pivot-fix4）

結論: 付記 2026-12-11（pivot-fix4）D2〜D4 の再現の試験を 3 件足した。どれも今の code で compile が通り、assert で落ちる
（`cargo nextest run -p task-ops -p task-dispatch --no-fail-fast -E 'test(strategy_rewrite_)'` は exit 100、5 件中 3 件が落ち、対照 2 件が通る）。
本体（production の code）は変えていない。実 LLM は流していない。本番に触れていない。
基準は `$CELERIS_WU_BASE`（task の branch の先端）。

## 足した試験
| 試験 | file | 守る不変条件 | 直す前の結果 |
|---|---|---|---|
| `strategy_rewrite_detail_string_rejected_by_names_path_type_and_example` | `crates/task-ops/src/project_snapshot/strategy_rewrite_tests.rs`（新規。`project_snapshot.rs` に `mod` 宣言） | D2: `candidates[0].rejected_by` を文字列で書いた v2 を `strategy_approval_check` に掛けると、拒否の文に欄の path `candidates[0].rejected_by`、期待する型（「期待」と「並び」か「配列」）、正しい例（空白を除いて `"rejected_by":["`）が入る | FAIL（path が無い） |
| `strategy_rewrite_detail_valid_v2_passes_the_approval_check`（対照） | 同上 | 同じ作りの正しい v2 は `Ok(())`（文書の作りが型の 1 か所のほかは正しいことの固定） | PASS |
| `strategy_rewrite_key_invalid_first_v2_does_not_hold_the_key` | 同上 | D3: 同じ task が型に合わない v2 の後に正しい v2（同じ idempotency の key、違う sha256）を出すと、`strategy_idempotency_conflict` にならず `Ok(())` | FAIL（conflict） |
| `strategy_rewrite_key_two_valid_v2_still_conflict`（対照） | 同上 | 型に合う v2 どうしで sha256 が違えば今どおり `strategy_idempotency_conflict` | PASS |
| `strategy_rewrite_approve_valid_rewrite_reaches_human_without_answering_rejected` | `crates/task-dispatch/src/dispatcher/tests/strategy_rewrite_approve.rs`（新規。`tests/mod.rs` に `mod` 宣言） | D4: 型に合わない v2 で `strategy-approve-v2` を出して受け付けられなかった後、同じ文書 task の次の run が正しい v2 で `strategy-approve-v2` を出すと、どの決定にも答えなくても決定 `strategy-approve-v2`（open、問いは正しい v2 の sha256、出した run は 2 本目）が記録される | FAIL（2 本目の run が起きない） |

- 各試験の doc comment に、守る不変条件と既存の試験で検出できない理由を書いた。
- 既存の helper を再利用した: task-ops は `strategy_tests.rs` の `World`（`new`・`task`・`doc`・`produce`・`approved`）と `SID` を `pub(super)` にした。
  task-dispatch は `strategy_doc_type.rs` の `V2Writer` を「n 本目の run が `templates[n]` を書く」形にし、`run_v2_writers(&[RejectedBy])` を足して
  `run_v2_writer` をその上に置いた（既存の 2 試験と `nontree_decisions` の呼び出しは変えていない）。`SID`・`doc_sha256`・`rows_with_key`・`NOT_A_SEQUENCE` を `pub(super)` にした。
- 文書の作りは付記 pivot-fix4 の raw と同じ: 人が承認した v1 を `supersedes` で指す v2 が、候補 A を反証の証拠で却下し（`rejected_by` は文字列か並び）、
  B を selected にする。参照は store で引ける v1 の task。

## 直す前の失敗の要点（提出時の HEAD で実行）
`cargo nextest run -p task-ops -p task-dispatch --no-fail-fast -E 'test(strategy_rewrite_)'`: exit 100、`5 tests run: 2 passed, 3 failed`。
- detail: `strategy_rewrite_tests.rs` の path の assert で panic。拒否の文は
  `strategy_invalid : 欄の型・語彙が違う: invalid type: string "ev-root-write-size-refute", expected a sequence`（path が空、期待する型・例が無い。raw の 1 回目と同じ形）。
- key: `strategy_idempotency_conflict` の assert で panic。正しい v2 の結果は
  `Err("…; 1 violation(s)): strategy_idempotency_conflict idempotency_key: 同じ版（同じ idempotency の key）に違う sha256 の記録がある")`。違反はこの 1 件だけなので、
  正しい v2 は key のほかは検査を通る（raw の 4・5 回目の衝突と同じ原因）。
- approve: `strategy_rewrite_approve.rs` の `written.len() == 2` の assert で panic（left 1、right 2）。v2 の文書 task の決定の行は
  `("rejected", Open, "worker が出した決定の要求 1 件を受け付けられなかったため、この仕事を答えが出るまで止めました。…")` の 1 件で、`needed_before: self` が
  2 本目の run を止めた（raw の書き直しが、誰かが決定を閉じたときだけ起きたのと同じ）。
- 出力の全文は run の成果物 `nextest-strategy-rewrite-before-fix.log`（run の artifacts。repo には置かない）。

## 後続の leaf への注意（fix-key）
- 書き直しは同じ task の artifacts の同じ path（`artifacts/strategy/<id>/v2.json`）を上書きする（試験 key の前提で固定した。dispatcher の試験でも 2 本の run が同じ path に書く）。
  検査の時点で、先の型に合わない v2 の `ArtifactProduced` の sha256 の byte 列はもう workspace に無い。付記 D3 の「byte 列を読んで型に合うものだけを数え、
  読めないものは今どおり数える」をそのまま実装すると、上書きされた先の記録は「読めない」側に入り key を占め続け、試験 key は通らない。
  fix-key は、上書きされた記録の扱い（例: 記録の時点での型の判定を使う、受け付けた承認の要求の問いの sha256 だけを key の記録に数える等）を決め、ADR の付記か記録に理由を書く必要がある。
- 試験 approve は D3 と D4 の両方が要る（2 本目の run が起きても、先の v2 が key を占めれば `strategy-approve-v2` は開かない）。
- 試験 approve は `rejected` の行が無いことまでは見ていない（D4 は「`rejected` を作らない」と書くが、leaf fix-key の目的は「開いた rejected に答えなくても進む」）。
  `rejected` を作らないことを固定するなら fix-key が assert を足す。D4 の「次の run の前置きに理由が入る」も、まだ RunContext の欄が無く compile できないので、この試験には入れていない。
- 試験 detail の期待する型の語は「期待」と「並び」か「配列」、例は `"rejected_by": [ "…" ]` の形（空白は問わない）を求める。fix-detail が別の語を選ぶなら、
  試験の assert と doc comment を同じ commit で直す。

## 実行した command（提出時の HEAD で実行）
- `cargo nextest run -p task-ops strategy_rewrite_`: exit 100（4 件中 2 件 FAIL、対照 2 件 PASS）。
- `cargo nextest run -p task-dispatch -E 'test(strategy_rewrite_) | test(strategy_doc_type_) | test(/nontree_decisions/)'`: exit 100、13 件中 12 件 PASS（既存の `strategy_doc_type_`・`nontree_decisions` は通る）、
  `strategy_rewrite_approve_` 1 件 FAIL。
- `cargo nextest run -p task-ops -p task-dispatch --no-fail-fast -E 'test(strategy_rewrite_)'`: exit 100、5 件中 3 件 FAIL。
- repo の検査の結果は下の「検査」に書く。

## 検査（提出時の HEAD で実行）
- `cargo fmt --all -- --check`: exit 0。
- `cargo clippy --workspace -- -D warnings`: exit 0。
- `cargo clippy -p task-ops -p task-dispatch --tests`: exit 0。警告は既存の file（`strategy_tests.rs` の既存の試験の型、`goal_loop_impl_e2e.rs` 等）だけで、足した file には無い。
- `bash scripts/dev/test-affected.sh`: exit 100（対象 crate は celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・task-dispatch・task-ops・task-worker と web）。
  nextest は `7308 tests run: 7305 passed (19 slow), 3 failed, 34 skipped`。落ちたのは上の再現の 3 件だけ（意図どおり）。web は tsc -b が通り、vitest 777 passed、
  node --test 110 pass。nextest が落ちたので script の doc test（`cargo test --doc --workspace`）は走っていない。
- `cargo test --doc -p task-ops -p task-dispatch`: exit 0（doc test は 0 件）。
- `sh scripts/dev/progress-index.sh --check`: exit 0（`progress-index --check: ok`）。

## 変えていないもの
C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・goal-loop-eval・評価器の prompt・rubric・`approval-item5.json`、production の code、skill、scripts。

## 未解決事項
- 上の「後続の leaf への注意」の上書きの扱いは fix-key が決める。

## 提案
- なし（D3 の上書きの扱いは上の注意に書いた）。
