---
title: fix-leaf — leaf（WU）の run が文書の検査で返した承認の要求を捨てず、check の後に WU の retry に回す
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# fix-leaf（WU、pivot-fix4）

結論: final review（設計の判定 `worker-finish`）の指摘を直した。leaf（WU）の run が型に合わない文書で `strategy-approve-v<n>` を出すと、
check が通っても WU は done にならず WU の retry（`retries` +1）になり、同じ WU の次の run が書き直す。正しい v2 で決定 `strategy-approve-v2` が
開き、leaf は `blocked(decision)` で止まる。ADR の付記 pivot-fix4 に D7 を足し、D4・D6 を直した。実 LLM の run は起こしていない。本番に触れていない。
基準は `$CELERIS_WU_BASE`。

## 実装前 brief
1. 根本原因: 付記 D4 は共有の `prepare_worker_decisions_verified` の契約を変え、文書の検査で落ちた要求を `batch.returned` に入れた。
   `Dispatcher::worker_decisions` は `returned` を出力の引数で返し、atomic の経路（`hold_or_return`）だけが読んだ。leaf の経路は
   `&mut Vec::new()` を渡して捨てた。症状は leaf の WU が check のとおり done になり、木が統合・最終レビューに進むこと。
2. 責務 owner: 決定の読み出しは `Dispatcher::worker_decisions`（`dispatcher/tree_units.rs`）。WU の run の決着（遷移・trigger・outcome）は
   `run_settlement/work_unit.rs`。WU の遷移の正本は `execution_scheduler`。
3. 既存の再利用先: WU の retry は `execution_scheduler::failed`（`RunEnd::Failed{retryable}` の遷移。`retries` と `max_retries`、使い切りの
   `failed` と依存先の `blocked(dependency_failed)`、lease を外す `now_wu`）。outcome の文は `work_unit_outcome`。WU の失敗の行き先
   （replan・質問・integration repair の打ち切り）は `settle_work_unit` の後段。返した理由の文は `RETURNED_PREFIX`。試験の作りは
   `strategy_doc_type` の文書 task と `tree` の /3 の計画の helper。
4. 選択肢: (a) check の前に決定を読み、返しがあれば check を走らせない — 決定の読み出しが 2 回になり、self の止めと順序が違う。採らない。
   (b) leaf の経路でも `hold_or_return`（task の trigger の置き換え）を使う — WU の行が done のまま残り、依存先が ready になる。採らない。
   (c) check の後の決着で、WU を done にする決着だけを `execution_scheduler::failed`（retryable）に置き換える。採用（self の止めと同じ順序、
   遷移の正本と数えを使い回す、決定の行を作らない）。
5. 新しい状態・分岐・fallback・port: 状態・event・config 欄・migration は無し。`WorkerDecisions` に戻り値の欄 `returned`（出力の引数を置き換える。
   process の中の値）。`run_settlement::return_to_writer` の分岐は「止めが無く `returned` があり、決着が `completed`」だけ。
6. 撤去対象: `worker_decisions` の出力の引数 `returned: &mut Vec<String>` と、atomic の経路の一時の `Vec`、leaf の経路の `&mut Vec::new()`。
   `hold_or_return` の引数 `returned` と doc の「leaf の決着は今どおり WU の検査が決める」の文。付記 D4 の前置きの節と RunContext の欄の文
   （実装していない）。
7. 不変条件と試験: completion-not-self-reported（返した leaf は done・統合・最終レビューに進まない）、lease-single-holder（置き換えた行は
   lease を外す）、budget-unknown-cost-stops（usage・予算の数えは変えず、run の数は `max_retries` が止める）。試験は下の 2 件。

## 変えたもの
- `crates/task-dispatch/src/dispatcher/tree_units.rs`: `worker_decisions` の出力の引数を消し、`batch.returned` を戻り値の `WorkerDecisions.returned` に入れた。
  `hold_or_return` は `found` の `returned` を読む（引数を 1 つ消した）。doc の leaf の文を D7 に合わせた。
- `crates/task-dispatch/src/dispatcher.rs`: `WorkerDecisions` に欄 `returned` と `Default`（auto-leaf の空の記録と、決定 0 件の戻り値に使う）。
- `crates/task-dispatch/src/dispatcher/worker_finish.rs`: leaf の経路で、self の止めが無ければ `run_settlement::return_to_writer` を呼ぶ（`else if` の 1 つ）。
  atomic の経路は `hold_or_return(worker_decisions.as_ref(), …)`。`finish_worker_result_with` の行は base と同じ 762。
- `crates/task-dispatch/src/run_settlement/work_unit.rs`: `return_to_writer`（D7）と、`settle_work_unit` の後段から切り出した `route_failure`
  （WU の失敗の行き先。2 つの関数が共に呼ぶ）。`work_unit_outcome` の引数名 `check_failure_suffix` を `retry_suffix` にした（retry の文の末尾）。
- `crates/task-dispatch/src/execution_scheduler.rs`: `failed` を `pub(crate)` にし、引数を `WuLimits` から `max_retries` にした（使うのはその値だけ）。
- `crates/task-core/src/decision.rs`: `returned_outcome`（`RETURNED_PREFIX` と理由の文）。atomic の `return_to_writer` と leaf の `return_to_writer` が使う
  （同じ文を 2 か所に書かない）。
- 試験: `dispatcher/tests/strategy_rewrite_approve_leaf.rs`（新規）、`run_settlement/work_unit/tests.rs` に 1 件。`dispatcher/tests/strategy_doc_type.rs` は
  v2 を書く文書 task を作る関数を受け取る形（`setup_with`）と、木の root の planner の計画を書く形（`run_v2_writers_in`）にした。成果物の path は
  worker の報告と同じく作業場所からの相対にした（WU の run の `artifacts_rel` は絶対 path で、`artifact::resolve` が受け付けない）。
- ADR `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` の付記 pivot-fix4: D4 の前置きの節と RunContext の欄の文を消し、「返されたかは
  `celerisctl strategy check` の exit 1 で知る」と前置きを作らない理由を書いた。書き直しの上限に leaf の `max_retries` を足した。D6 の表の
  `strategy_rewrite_approve_` の行を直し、`strategy_rewrite_prompt_`（leaf fix-prompt）の行を足した。節 D7 を足した。

## 試験
- `strategy_rewrite_approve_leaf_returned_request_retries_the_unit_then_valid_v2_holds_it`（守る不変条件: 返した要求は leaf でも捨てず、WU を done に
  せず retry にし、決定の行を作らず、木を最終レビューに進めない。既存の試験で検出できない理由: D4 の試験は文書 task を atomic にして atomic の経路
  だけを通し、`tree_decisions` は形の誤りの `rejected` だけを見る）。
- `strategy_rewrite_approve_leaf_settlement_replaces_only_the_completion`（守る不変条件: `completed`・`plan_complete` だけを retry に置き換え、使い切りは
  `failed` と既存の失敗の扱い、integration repair は打ち切り、他の決着は outcome に理由を足すだけ、auto-leaf の止めと空の `returned` は何も変えない。
  既存の試験で検出できない理由: dispatcher の経路の試験は retry の余地がある 1 つの組み合わせしか通さない）。

### 直す前の失敗（試験と試験の helper だけを足した状態で実行）
`cargo nextest run -p task-dispatch -E 'test(/strategy_rewrite_approve|strategy_doc_type/)' --no-fail-fast`: exit 100。4 tests run: 3 passed, 1 failed。
```
FAIL strategy_rewrite_approve_leaf::strategy_rewrite_approve_leaf_returned_request_retries_the_unit_then_valid_v2_holds_it
panicked at strategy_rewrite_approve_leaf.rs:66:5:
assertion `left != right` failed: the returned request must not complete the leaf; reasons=["dispatch", "completed"] outcome="done: v2 を書いた"
units: doc status Done runs 1 retries 0 / integrate-s1 status Done
```

### 直した後
- 同じ command: exit 0。4 tests run: 4 passed（`strategy_doc_type` の 2 件、`strategy_rewrite_approve_valid_rewrite_reaches_human_without_answering_rejected`、
  `strategy_rewrite_approve_leaf_…`）。
- `cargo nextest run -p task-dispatch -E 'test(/strategy_rewrite_approve|strategy_doc_type|tree_decisions|run_settlement|execution_scheduler|nontree_decision/)'`:
  exit 0、86 tests run: 86 passed（既存の `strategy_rewrite_approve_`・`strategy_doc_type`・`tree_decisions` を含む）。

## 提出時の HEAD の検査
Rust の変更を含む最後の commit（件名『pivot-fix4 fix-leaf: 付記 pivot-fix4 の D4 から前置きの節の文を消し D7…』）で実行した。その後の commit はこの記録の
この節だけを変えた（文書の検査は最後の commit の後に再実行した）。
- `bash scripts/dev/test-affected.sh`: exit 0。Summary [637.287s] 9114 tests run: 9114 passed (10 slow), 36 skipped。web の typecheck・unit と
  test-ts-verify も通った。script bundle SKIP 0 件。repo-health（main との merge-base が基準）: verdict=pass、fail_grade=0、new=0、worsened=3、existing=706
  （worsened の 3 件は fix-key の記録と同じ数）。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base $CELERIS_WU_BASE --head HEAD --policy-version 1 --out …`: exit 0、verdict=pass、
  new=0、worsened=0。初めの commit では `finish_worker_result_with` の行 762 → 763 と `dispatcher` の module の本体の行が base より 1 行増えて worsened 2 件
  だったので、注釈の 1 行を `run_settlement::return_to_writer` の doc に寄せ、`returned` を batch から直接移して base 以下に戻した。
- `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check`: どれも ok（exit 0）。
- 範囲（`sh "$CELERIS_WU_SCOPE_PATHS"`）: 変えた path は ADR、この記録、`crates/task-core/src/decision.rs`、`crates/task-dispatch/src/` の
  dispatcher.rs・dispatcher/tree_units.rs・dispatcher/worker_finish.rs・execution_scheduler.rs・run_settlement.rs・run_settlement/work_unit.rs・
  run_settlement/work_unit/tests.rs・dispatcher/tests/mod.rs・dispatcher/tests/strategy_doc_type.rs・dispatcher/tests/strategy_rewrite_approve_leaf.rs だけ。
  C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・goal-loop-eval・評価器の prompt・rubric・`approval-item5.json` は変えていない。

## 未解決事項
- 文書 task の WU が `max_retries` を使い切った後は既存の WU の失敗の扱い（自動 replan か人への確認）になる。書き直しの回数を文書の検査に専用の
  上限で数えることはしていない（既存の数えを使い回す方針）。
- 前置きに検査の手順を書くのは leaf fix-prompt、skill の版 12 は leaf fix-skill2 が担う（この WU の範囲の外）。

## 提案
- 無し。
