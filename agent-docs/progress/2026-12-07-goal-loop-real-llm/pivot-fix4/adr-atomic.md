---
title: adr-atomic — ADR 付記 pivot-fix4 に D8（atomic の返しの owner と上限、lease・budget の path class の守り方）を足す
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# adr-atomic（WU、pivot-fix4）

結論: final review（設計の判定、path class `worker-finish`・`lease`・`budget`）の不合格を受けて、ADR 2026-12-07-goal-loop-real-llm-loop の
付記 pivot-fix4 に `### D8 atomic の run が返した承認の要求の上限` を足した。atomic の返しの判断は `run_settlement::task_run` の
`settle_task_run_decisions` に移し、返しを task の `max_retries` で数え、使い切れば `WorkerQuestion` で人に聞く。D4・D6・D7 と、ADR 2026-11-18・
2026-11-21 の付記 pivot-fix4 の「atomic は木の側の上限で止まる」趣旨の文を D8 に合わせて直した。code・skill・試験は変えていない
（code は leaf fix-atomic、skill の版 13 は leaf fix-skill3）。基準は `$CELERIS_WU_BASE`。

## 実装前 brief
1. 根本原因: D4 の atomic の返し（`task_core::decision::return_to_writer`。`dispatcher/tree_units.rs` の `hold_or_return` が呼ぶ）は `WorkerDone` と
   `WorkerError{..}` を `Continue{advance}` に置き換える。`advance` は transition で `attempts` を増やさず（`transition.rs` の `WorkerError` の枝だけが
   `attempts` +1）、`task_ops::derive::consecutive_continuations` も `continue` だけを数える。`continuation_hard_limit` と進捗なしの判定は
   `settle_task_run`（`run_settlement/task_run.rs`）の checkpoint を残す終わり方だけで通る。`tree_limit_hold_for`（`tree_units.rs`）は木の節点でない
   task では `false`。`accepts_worker_decisions`（`tree_units.rs`）は計画の無い Execute の非対話の task も受け付ける。症状は、木の節点でない
   top-level の atomic の文書 task で返しが上限なく続き、`retryable: false` も再 dispatch されること。
2. 責務 owner: run の終わりの判断は `task-dispatch::run_settlement`（owner 地図 `docs/architecture-map.md` の「run の終わりの判断」の行。atomic task の
   run の続け方は `settle_task_run`、worker の決定の要求による保留は `hold_task_for_worker_decisions`）。置き換えの判断が task-core と
   `tree_units.rs` にあったのが owner の外。
3. 既存の再利用先: transition の `WorkerError{retryable: true}` の retry（`attempts` +1、`attempts <= max_retries` なら `ready`）、
   `execution_scheduler` の質問の関数の並び（`no_progress_question`・`continuation_cap_question`。`question: ` で始める文）、
   `hold_task_for_worker_decisions`（self の止め）、`task_core::decision::returned_outcome`（返した理由の文）。試験は D4 の
   `dispatcher/tests/strategy_rewrite_approve.rs` と `run_settlement/task_run/tests.rs`。
4. 選択肢: (a) `Continue{continue}` にして `continuation_hard_limit` で数える — 返した run は checkpoint を残さないので、`build_continuation_context`
   （`worker_finish.rs`）が古い checkpoint を続きとして前置きに見せる。採らない。(b) 使い切りで `failed` — 人に聞かずに task を終える。採らない。
   (c) 返しをやめて `rejected` の決定に戻す — task の受け入れ条件 4 に反する。採らない。(d) `run_settlement::task_run` に判断を移し、`WorkerDone` だけを
   `WorkerError{retryable: true}`（余地があるとき）か `WorkerQuestion`（使い切り）にする。採用（transition の既存の retry と数えを使い、owner の中に置き、
   木の節点か否かに依らない）。
5. 新しい状態・分岐・fallback・port: 状態・event の種類・config 欄・migration は無し。`settle_task_run_decisions` の分岐は「self の止めが無く
   `returned` があり、trigger が `WorkerDone`」で、余地の有無の 2 つ。質問の文の関数 1 つ（`execution_scheduler`）。
6. 撤去対象: `tree_units.rs` の `hold_or_return`、`task_core::decision::return_to_writer`（と、その doc の回数の上限の説明）、
   ADR の D4・D6・D7 と ADR 2026-11-18・2026-11-21 の付記の「atomic は木の側の上限で止まる」「atomic は ready に戻す」趣旨の文（この WU で直した）。
   code の撤去は leaf fix-atomic。
7. 不変条件と試験: `completion-not-self-reported`（返した `WorkerDone` は `reviewing` に進まない）、`lease-single-holder`（置き換えは trigger と
   outcome の文だけで、遷移は同じ transaction の既存の遷移が lease を外す）、`budget-unknown-cost-stops`（usage・quota・予算の経路は変えず、
   run の数は `max_retries` と質問で有限）。試験は接頭辞 `strategy_rewrite_approve_atomic_`（純粋関数の表と、木の節点でない top-level の atomic task の
   dispatcher の試験。名は fix-atomic が決める）。

## 確かめた code（base の HEAD で読んだ）
- `crates/task-core/src/decision.rs` の `return_to_writer`: `WorkerDone | WorkerError { .. }` を `Continue{why: Advance}` にする。
- `crates/task-dispatch/src/dispatcher/tree_units.rs`: `hold_or_return`（self の止めが無ければ `return_to_writer`）、`accepts_worker_decisions`
  （`is_tree_node || (Execute && 非対話 && 計画が無い)`）、`tree_limit_hold_for`（木の節点でなければ `false`）。
- `crates/task-dispatch/src/dispatcher/worker_finish.rs`: atomic の経路は `settle_task_run` の後に `hold_or_return` を呼び、その後に
  `questions_of_run`、`stop_at_token_budget`、`apply_transition_with_events` の順。`task.budget.max_retries` と `task.attempts` を読める。
- `crates/task-core/src/transition.rs`: `WorkerError{retryable}` は `attempts + 1` で `retryable && attempts <= max_retries` なら `ready`、他は `failed`。
  `WorkerQuestion` は `blocked`（`attempts` は変えない）。`Answer` は `blocked → ready`（`attempts` は変えない）。
- `crates/task-ops/src/derive.rs` の `consecutive_continuations`: 理由 `continue` だけを数える。
- `crates/task-dispatch/src/dispatcher/worker_finish.rs` の `build_continuation_context`: `consecutive_continuations > 0` なら最新の checkpoint を続きにする。

## 直した文
- ADR 2026-12-07-goal-loop-real-llm-loop の付記 pivot-fix4: `### D8 atomic の run が返した承認の要求の上限` を D7 の後に足した（原因・決めた仕組みの
  判断の順 1〜5・選ばなかった案 3 つ・path ごとの不変条件の守り方 5 つ・試験）。D4 の「返した要求だけの atomic の run は … `Continue{advance}` で ready に
  戻し」と「書き直しの回数は既存の上限で止まる: atomic の run は …」の 2 文を D8 への参照に直し、D4 の末尾の守り方の文に D8 を足した。D6 の表の
  `strategy_rewrite_approve_` の行に D8 の atomic の挙動と既存の試験で検出できない理由を足した。D7 の現在の挙動の文（atomic の呼び出し元、
  `returned_outcome` を共有する相手）を `settle_task_run_decisions` に直し、指摘の時点の `hold_or_return` に「D8 で消した」と書いた。
- ADR 2026-11-18-rejected-worker-decisions-reach-human・2026-11-21-worker-decisions-fail-closed の付記 pivot-fix4: 返し方の atomic の文を D8 に直し、
  2026-11-18 の「書き直しの run は既存の上限で止まり」の文を task の `max_retries` と使い切りの行き先に直した。詳細の link に D8 を足した。

## 提出時の HEAD の検査
提出時の HEAD（この WU の commit の後）で実行した。結果は下の「結果」に書く。
- `sh scripts/dev/check-doc-links.sh`
- `sh scripts/dev/check-adr-numbers.sh`
- `sh scripts/dev/progress-index.sh --check`
- 古い文が消えたことの確認: `grep -n '木の[上]限' agent-docs/adr/2026-11-18-rejected-worker-decisions-reach-human.md agent-docs/adr/2026-11-21-worker-decisions-fail-closed.md`
  と、ADR 2026-12-07 の付記 pivot-fix4（見出しの行から末尾まで）に同じ grep（記録に古い語をそのまま書かないため、pattern は括弧の文字の組で書く）。
- 範囲の確認: `git diff --name-only $CELERIS_WU_BASE` が ADR 3 つとこの記録だけ。

### 結果
- `check-doc-links.sh`: exit 0（`check-doc-links: ok`）。
- `check-adr-numbers.sh`: exit 0（`ok (496 files)`）。
- `progress-index.sh --check`: exit 0（`progress-index --check: ok`）。
- 古い語の grep: ADR 2026-11-18・2026-11-21 とも 0 件、ADR 2026-12-07 の付記 pivot-fix4 も 0 件。
- 範囲: `git diff --name-only $CELERIS_WU_BASE HEAD` は ADR 3 つとこの記録の 4 path だけ（code・skill・試験の変更は無い）。
- 受け入れ条件 0 の確認: D8 の節に `settle_task_run_decisions`・`max_retries`・`WorkerQuestion`・`retryable: false`・3 つの不変条件・5 つの path
  （`worker_finish.rs`・`run_settlement.rs`・`run_settlement/task_run.rs`・`run_settlement/work_unit.rs`・`run_settlement/work_unit/tests.rs`）が
  それぞれ 1 件以上ある（`grep -cF` で数えた）。
- cargo の試験・clippy・fmt は流していない（code を変えていない文書だけの WU）。

## 未解決事項
- code（`settle_task_run_decisions`・`returned_cap_question`・`hold_or_return` と `task_core::decision::return_to_writer` の撤去・試験
  `strategy_rewrite_approve_atomic_`）は leaf fix-atomic が入れる。それまでは D8 は code より先にある。
- skill `cos-operator` の返しの上限の文は leaf fix-skill3 が版 13 で D8 に揃える。

## 提案
- 無し。
