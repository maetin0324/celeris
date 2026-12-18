---
title: objective-decision-loop proposal-path milestone-remnant — ADR-0038 の「次の途中目標の提案」の指示文と読み取りを消す
tasks: [01M9ZQHKGB3RZC2ZCRK17XGM0V]
status: done
updated: 2026-12-16
---
# milestone-remnant: ADR-0038 の残骸（次の途中目標の提案）を消す

完了日: 2026-12-16（再計画の後の run で全 check を提出時の HEAD で再実行した。下の「再計画の後の検査」）。

ADR 2026-12-16-objective-decision-loop D1 の 1 項目。起動の経路が無い ADR-0038 の「次の途中目標の提案」の指示文
（worker の前置き）と、結果ファイルの `milestone_proposal` の読み取り、`context.milestone_review` の詰め込みを消す。

## 起動の経路の確認（消す前）

基準は `$CELERIS_WU_BASE`（WU の base）。

| 段 | 場所 | 確認したこと |
|---|---|---|
| 判定 run の起票 | `crates/celeris/src/daemon/tick_loop.rs` の comment（ADR-0079 D13） | `milestone_review::schedule` は Phase R5a で消えている。code に呼び出しは無い |
| 対話 task の作成 | `crates/task-ops/src/conversation.rs`（`start` の task は `milestone_id: None`） | 対話の印（`conversation`）を付ける唯一の場所。`milestone_id` は付けない |
| やり直し | `crates/task-ops/src/retry.rs`（`conversation: None`） | 複製は対話の印を外すので、途中目標レビューの task にならない |
| 人の編集 | `crates/task-ops/src/edit.rs`（`PATCH /tasks/{id}` の `milestone_id`） | 人が対話 task に `milestone_id` を付けると `is_milestone_review` が真になるが、判定 run を起こす経路ではない（分類が変わるだけ）。消した後は普通の対話 run の前置きになる |
| 結果の取り込み | `crates/task-dispatch/src/dispatcher/worker_finish.rs`（歴史の comment だけ） | `milestone_proposal` の取り込みは R5a で消えている。`read_result_milestone_proposal` の呼び出し元は crates に無い（lib.rs の re-export と自分の試験だけ） |
| 前置き | `crates/task-worker/src/preamble.rs` の `milestone_review_section`・`milestone_review_instructions` | `context.milestone_review` が `Some` の run にだけ出る。書かせた `milestone_proposal` を読む側が無い |
| 詰め込み | `crates/task-dispatch/src/dispatcher/run_context.rs` の `milestone_review_of`（`Dispatcher` の method） | `task_core::milestone_review_of(task)` が `Some` のときだけ集める。上の 3 行のとおり新しくその task はできない |

結論: 「次の途中目標の提案」を起こす経路も、書かれた `milestone_proposal` を読む経路も無い。`context.milestone_review` は同じ変更で消す。

残すもの（消さない根拠）:
- `task_ops::milestone_review`（`latest_proposal`・`review_state`）: 呼び出し元は `crates/task-api/src/handlers/projects.rs` の
  `GET /projects/{id}?include_frozen=true`（凍結した途中目標の行とレビューの返事を履歴として読む）。`context.milestone_review`
  とは別の経路で、既存のデータを読むだけ。消すと API の欄（`MilestoneView` の review・proposal）と GUI の履歴の表示を消す別の変更になる。
- `task_core::is_milestone_review`・`milestone_review_of`・`support_kind` の `"milestone_review"`: 既存の行の分類（容量の数え方・
  報告の種類）に使う。データは失わない。
- task-core の表・migration・store と `worker_finish.rs`（歴史の comment を含む）は変えない。

## 実装前 brief（7 項目）

1. 根本原因: ADR-0079 D13（Phase R5a）で途中目標の判定 run の起票と `milestone_proposal` の取り込みを止めたとき、worker 側の
   指示文（`milestone_review_instructions`）・結果ファイルの読み取り（`MilestoneProposal`・`milestone_proposal_from_result_json`・
   `read_result_milestone_proposal`）・run の文脈（`context.milestone_review`）を残した。症状は、protocol の schema と worker の
   前置きに「次の途中目標の提案を書け」が残り、提案を人の TODO にする経路があるように読めること。
2. 責務 owner: `task_worker::preamble`（指示文と節）、`task_worker::result_report`（読み取り）、`task_worker::protocol`
   （`RunContext.milestone_review` と型）、`task_dispatch::dispatcher::run_context`（詰め込み）。
3. 既存の再利用先: 生成 schema の一致試験 `committed_schema_matches_generated`（`UPDATE_SCHEMA=1` で再生成）、
   `RunContext` の未知の欄を無視する deserialize（試験で旧い形の JSON を読ませる）。
4. 選択肢: (a) 指示文と読み取りだけを消し `context.milestone_review` を残す。(b) `context.milestone_review` も消す。
   (c) `task_ops::milestone_review` と API の履歴まで消す。採用は (b)。起動の経路が無いことを上の表で確かめた。
   (c) は既存の行を読む API と GUI の変更で、この unit の範囲（D1 の「指示文と読み取り」）を越え、データの表示を失う。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: `preamble.rs` の `milestone_review_section`・`milestone_review_instructions` と呼び出し、`result_report.rs` の
   `MilestoneProposal`・`milestone_proposal_from_result_json`・`read_result_milestone_proposal` とその試験、`lib.rs` の re-export、
   `protocol.rs` の `MilestoneReviewContext`・`MilestoneBrief`・`MilestoneTaskResult` と `RunContext.milestone_review`、
   `run_context.rs` の `milestone_review_of`・`milestone_artifacts_excerpt`、`dispatcher.rs` の `MILESTONE_REVIEW_*` 定数と
   `RunExtras.milestone_review`、`worker_task.rs`・`cos_context.rs`・`cos_chat.rs` の詰め込みと消去、前置きの旧い試験
   `a_milestone_review_shows_the_results_and_asks_for_the_next_proposal`、`docs/protocol/worker-protocol.schema.json` の欄
   （再生成）と `docs/protocol/worker-protocol.md` の説明。
7. 不変条件: 生成した protocol schema に `milestone_review`・`milestone_proposal` が無い。対話 run の前置きに `milestone_proposal`
   と「次の途中目標の提案」の指示が出ない（旧い形の `context.milestone_review` を持つ JSON を読ませても出ない）。
   試験は `decision_loop_root_done_` で始める（下の「試験」）。既存の試験は、前置きが `context.milestone_review` を
   出す側の契約しか見ておらず、出さないことを検出できない。

## 試験

足した試験（`crates/task-worker`。どちらも `decision_loop_root_done_` で始まる）:
- `protocol::tests::decision_loop_root_done_protocol_schema_has_no_milestone_review`: 生成した protocol schema に
  `milestone_review`・`milestone_proposal`・`MilestoneReviewContext` が無い（`MilestoneProposal` は base の schema にも
  載っていないので探す語から外した。attempt 2）。
- `preamble::tests::decision_loop_root_done_preamble_never_asks_for_next_milestone`: 旧い形の `context.milestone_review` を持つ
  対話 run の文脈を読ませても、前置きに `milestone_proposal`・「次の途中目標の提案」・「途中目標の判定をお願いする返事です」が
  出ず、`milestone_review` の無い文脈と同じ前置きになる。

消した試験（契約を廃止したため）: `preamble::tests::a_milestone_review_shows_the_results_and_asks_for_the_next_proposal`
（節と指示文を出す契約）、`result_report::milestone_proposal_tests` の 2 件（読み取りの契約）。代わりに上の 2 件が
「出さない・読まない」側を検出する。

| commit（件名） | コマンド | 結果 |
|---|---|---|
| milestone-remnant repro: 生成した protocol schema と対話 run の前置きに … を示す試験を足す（直す前は落ちる）と実装前 brief | `cargo nextest run -p task-worker -E 'test(decision_loop_root_done_)'` | exit 100。2 件とも FAIL（`the protocol schema still carries "milestone_review"`、前置きに「途中目標の判定をお願いする返事です」と `milestone_proposal` が出る） |
| milestone-remnant fix: ADR-0038 の次の途中目標の提案の指示文・… を消し、protocol schema を再生成し、ADR-0038 に付記を書く | `UPDATE_SCHEMA=1 cargo nextest run -p task-worker -E 'test(committed_schema_matches_generated)'` の後、`cargo nextest run -p task-worker -E 'test(decision_loop_root_done_) \| test(committed_schema_matches_generated)'` | exit 0。3 passed（schema は 81 行減） |

検査は下の「再計画の後の検査」に書いた（提出時の HEAD で実行）。

## 前回の check の不合格（attempt 2）

attempt 1 は done を返したが、計画の check 2 件が不合格だった。

1. `! grep -rn 'MilestoneProposal\|milestone_review_instructions\|read_result_milestone_proposal' crates/ docs/protocol/`（exit 1）:
   当たったのは自分の試験 `decision_loop_root_done_protocol_schema_has_no_milestone_review` の探す語 `"MilestoneProposal"` の行だけ。
   `MilestoneProposal` は結果ファイルの読み取り側の型で、base の `docs/protocol/worker-protocol.schema.json` にも載っていない
   （`git show "$CELERIS_WU_BASE":docs/protocol/worker-protocol.schema.json | grep -n Milestone` に無い）。探す語から外した。
   - commit「milestone-remnant fix: protocol schema の試験の探す語から MilestoneProposal を外す（…）」
   - 同じ check: exit 0（当たり 0 行）。
   - `cargo nextest run -p task-worker -E 'test(decision_loop_root_done_) | test(committed_schema_matches_generated)'`: exit 0、3 passed。
2. 範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"` の path から許す正規表現を除く）（exit 1）: 範囲外として
   `crates/task-dispatch/src/cos_context.rs` と `crates/task-dispatch/src/dispatcher/worker_task.rs` が出る。
   この 2 file は `task_worker::protocol::RunContext` を構造体リテラルで作る場所で、base の `crates/task-worker/src/protocol.rs`
   の `pub milestone_review: Option<MilestoneReviewContext>`（566 行）を消すと、`milestone_review: None`（cos_context.rs）と
   `milestone_review: extras.milestone_review`（worker_task.rs）の行を消さないと compile が通らない。変更はこの 3 行だけ。
   計画の正規表現は詰め込みの場所として `dispatcher.rs` と `dispatcher/run_context.rs` を挙げたが、この 2 file を落としている。
   欄を残せば範囲 check は通るが、Objective の「context.milestone_review も同じ変更で消す」と規則 6（`removal_missing`）に反する。
   成果をどう直してもこの check と Objective の両方は満たせないので、計画の問題として replan に回した
   （範囲 check の正規表現に `crates/task-dispatch/src/cos_context\.rs` と `crates/task-dispatch/src/dispatcher/worker_task\.rs` を足す）。

## 再計画の後の検査

再計画で Objective に「RunContext を構造体リテラルで作る task-dispatch の cos_context.rs・dispatcher/worker_task.rs の
milestone_review の行」も消す対象として入った。code は attempt 2 から変えていない（この run の commit は進捗だけ）。
提出時の HEAD で実行し、基準は `$CELERIS_WU_BASE`。

| 検査 | 結果 |
|---|---|
| `! grep -rn 'MilestoneProposal\|milestone_review_instructions\|read_result_milestone_proposal' crates/ docs/protocol/` | exit 0（当たり 0 行） |
| 範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"` の path から、計画の許可に `crates/task-dispatch/src/cos_context\.rs` と `crates/task-dispatch/src/dispatcher/worker_task\.rs` を足した正規表現を除く） | exit 0（範囲外 0 件）。変えた path は task-worker（7 file）・task-dispatch（`cos_context.rs`・`dispatcher.rs`・`dispatcher/run_context.rs`・`dispatcher/worker_task.rs`）・task-ops（`actions.rs` の comment 1 行）・`docs/protocol/` の 2 file・ADR-0038・この進捗 |
| `cargo nextest run -p task-worker -E 'test(decision_loop_root_done_) \| test(committed_schema_matches_generated)'` | exit 0。3 passed（protocol schema の再生成物と code が一致） |
| `bash scripts/dev/test-affected.sh` | exit 0。対象は celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・task-dispatch・task-ops・task-worker と web（typecheck+unit）。nextest 7457 passed・33 skipped、web 108 file・777 passed、repo-health verdict=pass（new=0・worsened=0）。1365 s |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0（222 s） |
| `cargo fmt --all -- --check` | exit 0 |
| `sh scripts/dev/progress-index.sh --check` | exit 0 |

crates の `.rs` に残る `milestone_proposal` は、comment を除くと上の 2 件の試験が「無い」ことを確かめる文字列
（`preamble/tests.rs` の `assert!(!out.contains("milestone_proposal"))` と `protocol/tests.rs` の探す語）だけ。残る comment は
`worker_finish.rs` の歴史の comment と `task_ops::milestone_review` の module の説明（R5a で外したものの記録）。

## 未解決事項

なし

## 提案

なし
