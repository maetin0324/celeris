---
tasks: [01M7XSGW4FH258N1K3AMW76Y6F]
---
# ADR 2026-11-21: worker の決定の要求は、読める `result.json` に書かれていれば記録するか拒否のまとめにする（fail-closed）

- 日付: 2026-11-21
- 状態: Accepted
- 関係: [ADR-0079](0079-recursive-task-decomposition.md) D7・§7 R3a 11.（worker の決定）、
  [ADR 2026-11-18-rejected-worker-decisions-reach-human](2026-11-18-rejected-worker-decisions-reach-human.md)（拒否した要求を 1 件の決定にする。
  以下「11-18 の ADR」）。この ADR は 11-18 の ADR の D1 を、要素の誤りから `decisions` の欄そのものの型の誤りに広げる。束ね・要素の拒否・
  D3（読み直し）・D4（`needed_before` を読み替えない）は変えない。
- task: 01M7XSGW4FH258N1K3AMW76Y6F（戦略層 v1 子 1 の unit decision-failclosed）
- 調査の表: [survey.md](../progress/2026-11-21-strategy-v1-1/decision-failclosed/survey.md)

## 背景

ADR-0079 R3a 11. は「捨てた要素は進行の 1 行に理由を残し、run は失敗させない」とした。2026-11-18 の事象（task 01M7Q5ZABN9NFQCH6QBTTP3EZ8、
`needed_before` に integrate の unit 名）でこの規則が人への要求を黙って捨てたので、11-18 の ADR は拒否した要素を key `rejected`・
`needed_before: [self]` の 1 件の決定にして、要求を出した仕事を止めるように改めた。

11-18 の ADR が扱ったのは `decisions` の**配列の要素**の誤りだけだった。HEAD のコードを読むと、要求が人に届かないまま仕事が進む経路が
まだ 3 つある（調査の表の to-fix の行）。

1. `decisions-not-array`: `decisions` が object・文字列・数のとき、`task_core::decision::worker_decisions_from_json` が空の配列を返し、
   `Dispatcher::worker_decisions` が `None` を返す。決定の行も進行の行も残らず、leaf は done になる。
2. `continuable-end`: leaf の run が yield・予算切れ・クラスタ job の wait で終わったとき、`run_settlement` は `decisions` を読まない
   （読むのは WU の遷移の理由が `completed` の run と、atomic の `WorkerDone` かつ `RunEnd::Completed` の run だけ）。
3. `failed-end`: leaf の run が `summary` と `decisions` を書き、checks が落ちて失敗に替えられたとき（または worker が失敗を返したとき）も読まない。

worker の前置き（`task_worker::preamble::decision_requests_section`）は「受け付けられない要求は理由を添えた 1 件の決定にまとめて人に出され、
この仕事は答えが出るまで止まります」と約束している。上の 3 つの経路はこの約束を破る。

## 決定

- D1（守る規則）: 木の節点の worker の run が読める `result.json` に `decisions` の欄を書いたら、daemon はその欄を次のどれかにする。
  (a) 受け付けた決定（束ねを含む）として記録する。(b) 11-18 の ADR D1 の拒否のまとめ（key `rejected`、`needed_before: [self]`〈leaf の run
  なら leaf の key〉）にする。(c) 欄が無い・`null`・空の配列なら何もしない。進行の 1 行だけ・何も残さない、のどちらにもしない。
  run が完了したかどうかは、この規則に関係しない（要求した仕事を止めるのは `needed_before` の効き目で、run の終わり方ではない）。
- D2（`decisions-not-array` を owner で直す）: owner は `task_core::decision` と `Dispatcher::worker_decisions`
  （`crates/task-dispatch/src/dispatcher/tree_units.rs`）。
  - `worker_decisions_from_json` は欄の値をそのまま返す（無い・`null`・JSON でないときは `None`）。配列でない値を空の配列にしない。
  - `prepare_worker_decisions` の入力を欄の値にする。配列でなければ、要素の拒否と同じ `RejectedRequest` を 1 件足す（要約は欄の型、理由は
    `decisions must be an array of decision objects (got <型>)`、後戻りは分からないので `high`）。まとめは既存の `rejected_decision` で作る。
  - 配列でない object が決定 1 件の形をしていても受け付けない。1 件の配列として読み替える案は採らない（承認の無い読み替えを増やさない。
    worker は答えの後の run の前置きで誤りを知る）。
  - `Dispatcher::worker_decisions` は、欄が無い・`null`・空の配列なら今と同じく `None` を返す。それ以外は `prepare_worker_decisions` に渡し、
    既存の経路（`WorkerDecisionBatch::recorded` → `DecisionRequested`、`self_hold` → `hold_for_worker_decisions`〈atomic は
    `hold_task_for_worker_decisions`〉、答えるまでは `decision_self_hold`）で人に届けて、要求を出した仕事を止める。
- D3（`continuable-end`・`failed-end` は owner の外。replan で直す）: 直す owner は `run_settlement`
  （`WorkUnitSettlement::reads_worker_decisions`・`task_reads_worker_decisions`）と、その呼び出し側の `worker_finish.rs`（高 risk の path class
  `worker-finish`）で、unit `fix` の対象のパス（`decision.rs`・`tree_units.rs`・`tree_decisions.rs`）の外にある。unit `fix` は D2 を直したうえで
  `plan_issue` を返し、`run_settlement`・`worker_finish.rs` を範囲に入れた unit を足す replan を求める。その unit の計画には設計 brief を書く。
  直し方の案（その unit の設計 brief で確かめる）:
  - leaf の run が `Yielded`・`BudgetExhausted`・`Waiting` で終わったときも `Dispatcher::worker_decisions` を呼ぶ。`self_hold` なら
    continuation・job の終了待ちの代わりに `blocked(decision)` にする（答えの後の run が checkpoint から続ける）。
  - checks の不合格・worker の失敗で終わった run も同じく読む。`self_hold` なら再試行の代わりに `blocked(decision)` にし、答えの後の run が
    再試行になる。
  - atomic の run も同じ規則にする（`task_reads_worker_decisions` を `RunEnd::Completed` だけにしない）。
  - `harness_error`・取り消しの run は読まない（run をやり直し、次の run の `result.json` が要求を出し直す）。
- D4（fail-closed と判定し、変えない経路）: 調査の表の判定のとおり。計画の `decisions` の誤り（`plan_invalid` の決定と `decision_self_hold`）、
  壊れた `result.json`（run が `error(retryable=true)` で失敗する）、atomic の run（`self` のまま節点の止め）、質問と `decisions` の併記
  （質問が最優先で WU は `blocked(question)`）は、人に届くか仕事が人の答えまで止まる。木の節点でない run・木が無効な run・planner の run は
  書き方の節を前置きに出さないので、`decisions` は契約の外の欄として読まない。
- D5（作らないもの）: 新しい通知の仕組み・Manager・DB 表・run の失敗の種類・決定の kind は作らない。11-18 の ADR D2 と同じ理由で、run の完了を
  拒んで worker に書き直させる方式も採らない。

## 試験の計画と守る不変条件

不変条件:

- I1: 木の節点の worker の run の読める `result.json` に、`null` でも空の配列でもない `decisions` の欄があれば、決定が 1 件以上記録される
  （受け付けた決定か `rejected` のまとめ）。
- I2: `rejected` のまとめの `needed_before` は要求を出した仕事（leaf の key、atomic なら `self`）で、答えるまでその leaf は done にならず、
  それを待つ unit（同じ段階の integrate を含む）も進まない。atomic の節点は最終レビューに進まない。
- I3: 欄が無い・`null`・空の配列の run は、今と 1 バイトも変わらない（`Dispatcher::worker_decisions` が `None`）。
- I4: 欄の値の内容によって受け付けを変えない（配列でなければ、決定 1 件の形の object でも拒否する）。

unit `fix` が足す試験（名前は `decision_fail_closed_` で始める。修正の前に落ちる出力を進捗に記録する）:

- `decision_fail_closed_non_array_decisions_become_one_rejected_decision`（task-core の `decision` の単体試験）: `decisions` が object（決定 1 件の
  形のものを含む）・文字列・数のとき、`rejected` のまとめが 1 件でき、`needed_before` が leaf の key（`self_key = None` なら `self`）、後戻りが
  `high`、問いに型の誤りの理由が入る（I1・I2・I4）。無い・`null`・空の配列は何もできない（I3）。修正前は `worker_decisions_from_json` が空を
  返すので落ちる。
- `decision_fail_closed_non_array_decisions_hold_the_leaf`（`crates/task-dispatch/src/dispatcher/tests/tree_decisions.rs`）: leaf が
  `decisions` に object を書くと、`rejected` の行（open・origin worker・`needed_before = [leaf]`）ができ、受信箱の未回答の決定
  （`task_ops::decision::open_rows`）に出て、leaf は `blocked(decision)`・integrate は done にならない。答えると leaf が走り直し、木が終わる
  （I1・I2）。修正前は leaf が done になり決定が 0 件なので落ちる。
- `decision_fail_closed_non_array_decisions_hold_the_atomic_node`（同じ file）: 木の子の atomic の節点が `decisions` に文字列を書くと、
  `needed_before = [self]` の `rejected` の行ができ、答えるまで節点が done にならない（I1・I2）。修正前は節点が done になるので落ちる。

D3 の replan の unit が足す試験の名前の案: `decision_fail_closed_yielded_leaf_records_decisions`、
`decision_fail_closed_check_failed_leaf_records_decisions`、`decision_fail_closed_yielded_atomic_node_records_decisions`。

既存の試験で検出できない理由:

- `rejected_worker_decisions_become_one_self_decision`・`rejected_worker_decision_reaches_the_inbox_and_holds_the_leaf`・
  `worker_declared_decisions`・`worker_decisions_are_validated_and_self_is_resolved` は、どれも `decisions` に配列を渡す。
  `worker_decisions_from_json` の確かめ（`worker_decisions_are_validated_and_self_is_resolved` の末尾）は、欄が無いときの 0 件と配列の 1 件しか
  見ないので、配列でない欄が空になることを検出できない。
- dispatcher の試験の adapter（`tree_decisions.rs` の `DecisionAdapter`）は常に `summary` 付きの完了で終わる。yield・失敗・checks の不合格の
  run に `decisions` を書く場面が無いので、`continuable-end`・`failed-end` を検出できない。

試験の変更: `worker_decisions_from_json` の戻り値を欄の値にするので、`worker_decisions_are_validated_and_self_is_resolved` の末尾の 2 つの
確かめは新しい戻り値に合わせて書き換える（守る契約〈無いときは何もしない・配列は要素を読む〉は変えず、配列でない欄の確かめは
`decision_fail_closed_non_array_decisions_become_one_rejected_decision` が足す）。

## 付記 2026-11-21（読む規則と止め方の順）

unit settle-leaf（WU の run）で D3 の直し方を確かめ、次のとおりに決めた。owner は `run_settlement`（`work_unit.rs`）と
読む順を持つ `worker_finish.rs`。atomic の節点の run は unit settle-atomic が同じ規則で直す（下の「atomic の規則」）。

- 読む規則（WU の run）: `WorkUnitSettlement::reads_worker_decisions` は「状態だけを戻す run（harness_error・取り消し。
  `reset_only`）でなく、WU の遷移が `cluster_jobs` でない」とき true。遷移の理由は列挙しない。completed・continue・
  auto_leaf_budget・limit・continuation_cap・plan_issue・question・retry・failed・merge_repair_failed の全てで読む。
  旧い規則（done の遷移 `completed` だけで読む）は廃止した。
- 外す経路と理由:
  - harness_error・取り消し: run をやり直すだけで、WU は `ready` に戻る。次の run の `result.json` が要求を出し直す。
  - WU のクラスタ job の wait（`RunEnd::Waiting`、遷移 `cluster_jobs`）: 待ちの正本は WU の行の `blocked(cluster_jobs)`
    と wait の行で、job の終了による再開（`cluster_job_wait.rs`）は `blocked(cluster_jobs)` の行からだけ動く。待ちの理由の
    欄は 1 つなので、`blocked(decision)` に置き換えると job の待ちの正本が 2 つになり、job が終わっても再開できない。
    直すには `cluster_job_wait.rs`・`task_ops::decision` の変更が要り、この段の範囲の外なので読まない（要求は job の後の
    run の `result.json` が出し直す。close の未解決に入れる）。
- 止め方の順（`worker_finish.rs`）: `settle_work_unit` の直後に決定を読み、`needed_before: self` の要求があれば
  `hold_for_worker_decisions` で止める（決定の要求の数には settlement の auto-leaf の要求を含める）。その後に integration repair の打ち切り（`integration_repair_exhaustion`）と WU の
  失敗の処理（`settle_work_unit_failure`。自動 replan・質問・replan の使い切りの `limit:max_replans` の決定）を回すが、
  止めた settlement では `failure`・`integration_repair_exhaust`・`auto_replan` が空なので何も起きない。1 つの leaf を
  止めるのは決定 1 か所になる。auto-leaf の上限の決定の要求と worker の決定は 1 つの `WorkerDecisions` で両方記録する
  （旧い「worker の決定を読まないときだけ auto-leaf の要求を記録する」分岐は消した）。self でない決定だけの run は
  決定を記録し、遷移と失敗の処理は今のまま。
- 止めた leaf の行: どの遷移でも `blocked(decision)`（`WorkUnitTransitioned.reason = "decision"`）、task は
  `Continue{advance}`、待つ unit は ready にせず失敗も伝播しない。行は `running` の行を `blocked(decision)` にしたもので、
  この run の遷移の数え（`continue` の continuation・`retry` の再試行）は動かさない。replay（`task_ops::replay`）は
  WU の数えを遷移の理由から復元し、`decision` では数えを動かさないので、行と events が一致する。足す event は
  `DecisionRequested` と進行の行だけで、遷移の event は 1 本のまま。auto-leaf の上限の遷移（`auto_leaf_budget`）は
  理由と continuation の数えを残す（replay はこの理由で continuation を数えて `blocked(decision)` にする）。task の
  試行・replan の数え・予算の記録・checkpoint の記録は変えない。質問で終わる提案（trigger が `WorkerQuestion`。worker の
  質問・計画の問題・進捗なし・固い上限）を止めたときは、質問の文を outcome の末尾（`。止めた質問: …`）に残す。
- 答えの後の run: 答えは既存の解放（`task_ops::decision` の `decision_answered`）で leaf を `pending`/`ready` に戻す。
  `needs_continuation` ではないので、次の run は continuation でなく最初から走り、前置きの「人の決定」節に答えが入る。
  同じ条件（進捗なし・上限・失敗）なら、その run の終わりで数えと上限・replan が効く。
- atomic の規則（unit settle-atomic が入れる）: atomic の節点の run は、終わり方が分かり（`Some`）harness_error・取り消し・
  `Waiting` でなければ読む（trigger を列挙しない）。self の要求なら `WorkerDone`・`WorkerQuestion`・`WorkerError` を
  `Continue{advance}` に置き換え、`Continue{continue}`・`Continue{children_wait}` は残す。次の run は
  `dispatch_admission` の `decision_self_hold` が答えまで止める（止めの正本は decisions の行 1 つ）。
- 置き換えた試験: `worker_decisions_hold_a_completed_leaf_only`（`run_settlement/work_unit/tests.rs`）は「done の遷移
  だけで読む」旧い契約を確かめていたので消し、`decision_fail_closed_reads_every_end_but_reset_and_cluster_jobs`（読む
  規則。状態だけを戻す run の trigger・outcome を残す確かめを引き継いだ）と `decision_fail_closed_hold_clears_failure_side_effects`
  （止め方。done の止めの outcome・待つ unit・trigger の確かめを引き継いだ）に置き換えた。auto-leaf の試験
  `continuation_disabled_retries_the_unit_unless_the_auto_leaf_limit_stops_it` の `assert!(!s.reads_worker_decisions())`
  は、auto-leaf の上限の run も読む新しい規則に合わせて `assert!(s.reads_worker_decisions())` にした（`auto_leaf_request`
  の確かめは残した）。auto-leaf の要求が worker の決定と並んでも記録されることは
  `decision_fail_closed_auto_leaf_request_recorded_with_and_without_worker_decisions`（`dispatcher/tests/tree_gate.rs`）が守る。

## 付記 2026-11-21（atomic の規則の実装）

unit settle-atomic が上の「atomic の規則」を入れた。owner は `run_settlement/task_run.rs` と、その呼び出し側の
`worker_finish.rs`（atomic の run の決定の読み取りの 1 か所）。

- 読む規則: `task_reads_worker_decisions(end)` は `end` が `Some` で、`HarnessError`・`Cancelled`・`Waiting` でなければ
  true。引数から trigger を外した（旧: `WorkerDone` かつ `Completed` のときだけ true）。atomic の呼び出しの位置では
  `Completed` の run は必ず `WorkerDone` なので、旧い規則は「done の run だけ」と同じだった。
  - `Waiting`（クラスタ job の wait）を読まない理由は WU の run と同じで、要求は job の後の run の `result.json` が
    出し直す。harness_error・取り消しは run をやり直す。
  - 終わり方が分からない run（`None`。adapter が結果を返さなかった供給側・インフラの失敗の requeue・infra 再試行・
    browser の前提の block）は読まない。requeue・infra 再試行は run をやり直し、次の run の `result.json` が要求を
    出し直す。
  - 失敗の run を読んでも、前の run の `result.json` を読み直すことは無い。subprocess の adapter（claude_code・codex・
    pi・acp・fake）は run の始めに `prepare_run`（`task_worker::subprocess`）で `result.json` を消す。
- 止め方: `hold_task_for_worker_decisions(trigger, outcome, count)` は `WorkerDone`・`WorkerQuestion`・`WorkerError` を
  `Continue{advance}` にし、outcome を `decision: 人の決定を待ちます（決定の要求 N 件。ADR-0079 D7）` にする。
  `WorkerQuestion`（worker の質問・進捗なし・固い上限）なら末尾に `。止めた質問: <質問の文>` を足す。それ以外の
  trigger（`Continue{continue}`・`Continue{children_wait}`）は trigger と outcome の文を残し、末尾に
  `。人の決定を待ちます（決定の要求 N 件。ADR-0079 D7）` を足す。文の接頭辞 `continue: ` を残すので、run の一覧の
  分類（`task_ops::view`・`task_api::stats` の `classify_outcome`）は continuation のまま。
- 数え: continuation の遷移（`continue`）と checkpoint（`CheckpointSaved`）はそのまま残すので、continuation の数えと
  進捗なしの窓は変わらない。答えの後の run は checkpoint の続き（continuation）として走る。失敗を `Continue{advance}`
  に替えた run は試行（`attempts`）を消費しない（`Continue` の遷移は試行を据え置く。WU の run の `retry` の数えを
  動かさないのと同じ）。答えの後の run がまた失敗すれば、その run で試行を数える。予算の記録と木の token 予算の
  止め（`stop_at_token_budget`。止めた trigger も「次の run を起こす」trigger なので今までどおり当たる）は変えない。
- 置き換えた試験: `worker_decisions_hold_an_atomic_run_only_when_done`（`run_settlement/task_run/tests.rs`）は
  「done の run だけで読む」「止めた trigger は常に `Continue{advance}`、outcome は固定の文」の旧い契約を確かめていた
  ので消し、`decision_fail_closed_task_reads_every_end_but_reset_and_waiting` に置き換えた（done の run を読むこと・
  終わり方不明の run を読まないこと・done を `Continue{advance}` と固定の文にすることは引き継いだ。質問の後の trigger
  で読まないことの確かめは、trigger を見ない新しい規則で廃止した）。経路全体の試験として
  `decision_fail_closed_yielded_atomic_node_records_decisions`・`decision_fail_closed_failed_atomic_node_records_decisions`
  （`dispatcher/tests/tree_decisions.rs`）を足した。

## 付記（2026-12-05）: 決定を受け付ける run の範囲

- [ADR-0079 の付記（2026-12-05）: 木の節点でない task の worker の決定](0079-recursive-task-decomposition.md)
  で、決定を受け付ける run を広げた。木の節点の worker の run に加え、木の節点でない task のうち有効な計画が無く、`TaskKind::Execute` で、
  対話でない task の worker の run も受け付ける（D7 の atomic の run と同じ規則。判定は `Dispatcher::accepts_worker_decisions` の 1 か所）。
- D1・I1 の「木の節点の worker の run」は、この範囲の run に読み替える。D2（配列でない `decisions` の拒否）・付記の読む規則
  （終わり方によらず読む）・止め方は、範囲に入った木の節点でない task の run にもそのまま当たる。
- D4 の「木の節点でない run・木が無効な run・planner の run は … 読まない」は、対話の run・`Plan`・`Review`・`Approval` の task の run・
  v1/v2 の計画の WU の run・木が無効な run（`[execution.tree] enabled = false`）・planner の run だけに当たる。理由は ADR-0079 の付記の 2.・4.。
- 契機: 2026-12-05 の goal-loop 子 1（task 01M9297Q66MS329DFNS1R0QBN4）の決定 `strategy-approve-v1` が、木の節点でない task の run だったため
  記録されなかった。

## 付記 2026-12-11（pivot-fix4）: 文書の検査で返す戦略の承認の要求

- 例外の範囲: key が `strategy-approve-v<n>` の承認の要求のうち、形・指す先（`needed_before`）・key の検査を通った後に、戦略の文書の検査
  （task-ops `project_snapshot::strategy_approval::strategy_approval_check`。`celeris.strategy/1` の `validate_document` と、問いが指す成果物と
  file の照合）だけで落ちたもの。`task_core::decision::prepare_worker_decisions_verified` はこの要求を D1 (b) の `rejected` のまとめに入れず、
  batch の `returned` に入れて書き手の次の run に返す。
- 返し方: atomic の run は、木の節点か否かに依らず、返しを task の `max_retries` で数える（task-dispatch
  `run_settlement::settle_task_run_decisions`。[付記 pivot-fix4 D8](2026-12-07-goal-loop-real-llm-loop.md)）。余地があれば
  `WorkerError{retryable: true}` の retry（`attempts` +1、`ready`）、使い切れば `WorkerQuestion` で人に聞く。`WorkerError{retryable: false}` は
  置き換えない。leaf（WU）の run は WU の check の後の決着で、WU を done に
  する決着を WU の retry に置き換える（task-dispatch `run_settlement::return_to_writer`。`retries` +1、使い切れば既存の WU の失敗の扱い）。
  どちらも決定の行と `blocked(decision)` を作らない。
- 形の誤り（key・`needed_before`・配列でない欄）・計画に無い unit・他の key の要求の拒否は、今どおり D1 (b) の `rejected` の決定にする。
- D1 の「進行の 1 行だけ・何も残さない、のどちらにもしない」は次で守る: 返した run の task（leaf なら WU）は done にならず、書き手は
  `celerisctl strategy check <file>` の exit 1 で同じ違反を知る（dispatcher と同じ関数 `strategy_document_violations`）。理由は進行の 1 行と
  run の outcome の文（`task_core::decision::returned_outcome`）にも残る。
- 詳細と理由: [ADR 2026-12-07-goal-loop-real-llm-loop の付記 pivot-fix4 D4・D7・D8](2026-12-07-goal-loop-real-llm-loop.md)。
