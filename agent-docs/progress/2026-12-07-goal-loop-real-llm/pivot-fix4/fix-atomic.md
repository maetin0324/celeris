---
title: fix-atomic — settle_task_run_decisions を run_settlement::task_run に置き、返しを max_retries で数えて上限で質問にする
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# fix-atomic（WU、pivot-fix4）

結論: ADR 2026-12-07-goal-loop-real-llm-loop の付記 pivot-fix4 D8 を実装した。atomic の run が文書の検査で返した承認の要求の判断を
`run_settlement::task_run` の `pub(crate) fn settle_task_run_decisions` に移し、`dispatcher/tree_units.rs` の atomic の返しの関数と
`task_core::decision` の atomic の返しの関数を消した（`returned_outcome` と `RETURNED_PREFIX` は残した）。返しの `WorkerDone` は task の
`max_retries` まで `WorkerError{retryable: true}`（`attempts` +1、`ready`）、使い切れば `WorkerQuestion`（問いは
`execution_scheduler::returned_cap_question`）になる。`WorkerError{retryable: true/false}` とその他の trigger は置き換えず理由を足すだけ。
固定の名前の 3 つの試験を足し、top-level の試験は直す前の code で落ちることを確かめた。基準は `$CELERIS_WU_BASE`。

前の試行は WU の範囲の check が `scripts/dev/long-horizon-pilot/test_stub_cos.py` を範囲外にしていたので plan_issue で返した。計画 v6 が
範囲に `test_stub_cos.py` を足したので、この試行は前の試行の commit を変えずに同じ worktree で全ての check と repo-health を流し直し、
done を返した（下の「範囲の check と plan_issue（解決済み）」）。

## 実装前 brief
1. 根本原因: 消した D4 の atomic の返しは `WorkerDone` と `WorkerError{..}` を `Continue{advance}` に置き換えていた。`advance` は transition で
   `attempts` を増やさず、`consecutive_continuations` にも数えられない。`tree_limit_hold_for` は木の節点でない task では掛からない。
   このため木の節点でない top-level の atomic の文書 task では、型に合わない文書で承認を求め続ける run が止まらず、`retryable: false` も
   再 dispatch された。症状は dispatcher の worker 完了の経路に出るが、置き換えの判断が run の終わりの判断の owner の外（task-core と
   `tree_units.rs`）にあったのが原因。
2. 責務 owner: `task-dispatch::run_settlement`（`docs/architecture-map.md` の「run の終わりの判断」の行。atomic task の run は `task_run`）。
3. 既存の再利用先: transition の `WorkerError{retryable: true}` の retry（`attempts` +1、`attempts <= max_retries` なら `ready`）、
   `hold_task_for_worker_decisions`（self の止め）、`task_core::decision::returned_outcome`（返した理由の文）、`execution_scheduler` の質問の
   関数の並び（`no_progress_question`・`continuation_cap_question`）。試験は `strategy_doc_type.rs` の setup と `run_v2_writers_in`。
4. 選択肢: ADR D8 の「選ばなかった案」のとおり（`Continue{continue}` で数える・使い切りで failed・`rejected` の決定に戻す、を採らない）。
   採用: `settle_task_run_decisions` で `WorkerDone` だけを retry か質問に置き換える（transition の既存の数えと同じ式で、木の節点か否かに依らない）。
5. 新しい状態・分岐・fallback・port: 状態・event の種類・config 欄・migration は無し。分岐は「self の止めが無く `returned` があり trigger が
   `WorkerDone`」の中の余地の有無の 2 つ。質問の文の関数 `returned_cap_question`、worker 完了の経路で値を詰めるだけの関数 `atomic_decisions`
   （`worker_finish.rs`、`finish_worker_result_with` の外。下の「検査で直した点」）。入力は位置の引数（`held`・`returned`・
   `(attempts, max_retries)`・`trigger`・`outcome`）で、入力の struct は置かない。
6. 撤去対象: `tree_units.rs` の atomic の返しの関数と `worker_finish.rs` の import、`task_core::decision` の atomic の返しの関数と doc の
   参照、`dispatcher.rs` の `WorkerDecisions.returned` の doc の旧い呼び元、`strategy_rewrite_approve_leaf.rs` の doc の旧い呼び元、
   `run_settlement.rs` の `hold_task_for_worker_decisions` の再公開（使う所が `task_run` の中だけになった）。
7. 不変条件と試験: `completion-not-self-reported`（返した `WorkerDone` は `reviewing` に進まない）・`budget-unknown-cost-stops`（返しの run は
   `max_retries + 1` 本で止まり質問になる。`retryable: false` は `failed`）・`lease-single-holder`（置き換えは trigger と outcome の文だけで、
   適用は呼び元の同じ transaction）。試験は下の 3 つ。

## 変えた file
- `crates/task-dispatch/src/run_settlement/task_run.rs`: `settle_task_run_decisions`（D8 の判断の順 1〜5。入力は位置の引数）。
- `crates/task-dispatch/src/run_settlement.rs`: 再公開に `settle_task_run_decisions` を足し、`hold_task_for_worker_decisions` を外した。
- `crates/task-dispatch/src/execution_scheduler.rs`: `returned_cap_question`（`question: ` で始め、`max_retries`・retry の回数・返した理由・
  出す前の `celerisctl strategy check <file>`・選択肢を書く）。
- `crates/task-dispatch/src/dispatcher/worker_finish.rs`: atomic の経路は `atomic_decisions` を呼ぶだけ（`self_hold` と `count`・`returned`・
  `task.attempts`・`task.budget.max_retries` を詰めて `settle_task_run_decisions` を呼ぶ）。呼ぶ位置は今どおり `settle_task_run` の後、
  `questions_of_run` の前。leaf の経路（D7）は変えていない。
- `crates/task-dispatch/src/dispatcher/tree_units.rs`・`crates/task-core/src/decision.rs`: 旧い関数を消し、doc を D8 に直した。
- `crates/task-dispatch/src/dispatcher.rs`・`dispatcher/tests/strategy_rewrite_approve_leaf.rs`: doc の呼び元を直した。
- `docs/architecture-map.md`: 前の試行で「run の終わりの判断」の行に `settle_task_run_decisions` を足したが、WU の範囲の外なので戻した
  （下の「提案」）。
- `scripts/dev/long-horizon-pilot/stub_harness.py`・`test_stub_cos.py`: stub の CoS が作る次の版の文書 task の `max_retries` を 0 から
  API の既定 2（`task_ops::add::DEFAULT_MAX_RETRIES`）にした。0 のままだと D8 で最初の返しが質問になり、stub の手順の
  「返された run が検査して同じ版を書き直す」（`later_runs >= 1`・`stub_v2_check` 1 件）が成り立たない。`test-strategy-pivot-stub.sh` の
  期待は trigger の名を見ないので変えていない。pilot_gate.py・C11 の fixtures・評価の script・collect_usage は変えていない。
- 既存の `strategy_rewrite_approve.rs`・`strategy_doc_type.rs` の試験は直さずに通った（文書 task の `max_retries` は 1 で、1 本目の返しが
  retry になり 2 本目の run が正しい v2 を書く）。

## 試験（名前は固定）
- `run_settlement::task_run::tests::strategy_rewrite_approve_atomic_settlement_retries_then_asks`: 残りあり（attempts/max_retries が 0/1・0/2・1/2・2/3）は
  `WorkerError{retryable: true}`、使い切り（0/0・1/1・2/2・3/2）は `WorkerQuestion` と `returned_cap_question` の文。空の `returned` は変えない、
  self の止めが返しより先に勝つ、`WorkerQuestion` と `Continue{continue}` は残して理由を足す。
- `run_settlement::task_run::tests::strategy_rewrite_approve_atomic_worker_error_not_replaced`: `WorkerError{retryable: true}`・`{retryable: false}` を
  残りの有無とも置き換えず、outcome に理由を足すだけ（`retryable: false` は transition のとおり `failed`。受け入れ条件 2）。
- `dispatcher::tests::strategy_rewrite_approve::strategy_rewrite_approve_top_level_atomic_return_stops_at_max_retries`: 木の節点でない計画の無い
  Execute の task（`tree` なし・計画なし、`max_retries` 2）の書き手が毎回型に合わない v2 で `strategy-approve-v2` を出す（台本は 6 本）。
  run は 3 本（`max_retries + 1`）で止まり、遷移は `worker_error` 2 回の後 `blocked`（`worker_question`）、`attempts` 2、決定の行 0、
  `reviewing`・`done`・`failed` に入らず、最後の outcome は `question: ` で始まり `max_retries = 2`・`expected a sequence`・
  `celerisctl strategy check` を含む。さらに 40 tick 回しても run は 3 本のまま、task は `blocked`。

## 直す前後の試験の結果
- 直す前（code の 8 file を `git checkout <base> -- …` で base に戻し、試験の file だけ新しいものにして実行）:
  `cargo nextest run -p task-dispatch -E 'test(strategy_rewrite_approve_top_level_atomic_return_stops_at_max_retries)'` → **FAIL**。
  `assertion left == right failed: the returned runs stop at max_retries + 1; status Done, attempts 0, transitions [(Running, "dispatch"), (Ready, "advance"), …（6 回）…, (Running, "dispatch"), (Reviewing, "worker_done"), (Done, "review_pass")]`、`left: 6`、`right: 3`。
  `Continue{advance}` で run が 6 本起き（`attempts` は 0 のまま）、台本が尽きた 7 本目の run が `WorkerDone` で `reviewing` から `done` に
  進んだ。上限で止まらないので、書き手が型に合わない文書を出し続ければ run は起き続ける。純粋関数の 2 つの試験は消した関数の置き換えを
  前提にしないので直す前の code ではコンパイルできない（新しい関数を呼ぶ）。
- 直した後（code を戻して実行）: `cargo nextest run -p task-dispatch -E 'test(strategy_rewrite_approve) | test(strategy_doc_type) | test(decision_fail_closed) | test(settle_task_run)'`
  → **25 tests run: 25 passed**（新しい 3 つ、D4・D7 の既存の試験、`decision_fail_closed_*`、`settle_task_run_*` を含む）。

## 検査で直した点
- 前の試行の提出の後、計画の check の repo-health（`celeris:repo-health/1`）が `size.responsibility-growth`（module の本体の行の合計の finding）で落ちた。
  module `crates/task-dispatch/src/dispatcher` の本体の行の合計が base の 32116 から 32120 に増えた（`atomic_decisions` が入力の struct を
  詰める 15 行で、消した atomic の返しの関数の 11 行より 4 行多い）。`settle_task_run_decisions` の入力を位置の引数にして
  `atomic_decisions` を 11 行にし、合計を 32116（base と同じ）に戻した。`finish_worker_result_with` は 762 行で base と同じ。
  確認: `python3 scripts/dev/repo-health/repo_health.py --repo . --base $CELERIS_WU_BASE --head worktree --policy-version 1 --rules size.responsibility-growth`
  → `verdict=pass`、`worsened=0`。
- 最初の `test-affected.sh` は exit 1。repo health の `size.responsibility-growth`（必須）が `finish_worker_result_with` の行が 772 に
  増えたことを fail にした。入力を詰める処理を関数の外の `atomic_decisions` に移し、関数の中の行数を base と同じにした（呼び出しは
  置き換え前と同じ 2 行）。

## 提出時の HEAD の検査
提出時の HEAD（この試行の code の commit「settle_task_run_decisions を位置の引数にして dispatcher の module の行を base と同じにし、
範囲外の owner 地図の変更を戻す」の後）で実行した。
- `bash scripts/dev/test-affected.sh` → **exit 0**（02:42Z〜03:03Z）。repo-health `verdict=pass`（fail_grade 0）、crates の nextest
  `9119 tests run: 9119 passed (22 slow), 36 skipped`、long-horizon-pilot の単体試験、`script bundle SKIP: 0 件`。
- `cargo clippy --workspace -- -D warnings` → **exit 0**。
- `cargo fmt --all -- --check` → **exit 0**。
- `cargo nextest run -p task-dispatch -E 'test(strategy_rewrite_approve) | test(strategy_doc_type) | test(decision_fail_closed) | test(settle_task_run)'`
  → **25 tests run: 25 passed**（固定の名前の 3 つを含む）。
- WU の範囲の check（計画の `scope` の command）→ 前の試行は exit 1（範囲外は `scripts/dev/long-horizon-pilot/test_stub_cos.py` だけ）。
  計画 v6 の範囲では exit 0（下の「計画 v6 での流し直し」）。

## 計画 v6 での流し直し
計画 v6 で範囲が直った後、前の試行の commit（code・`stub_harness.py`・`test_stub_cos.py`）を変えずに、提出時の HEAD（記録の commit
「記録の範囲の check と plan_issue を計画 v6 で解決済みにする」の後。その後の commit はこの記録の結果を書くだけ）で計画の check を全て流し直した。
- 範囲の check（`scope`）→ **exit 0**（範囲内の変更 path 13 件、範囲外 0 件）。
- `cargo test -p task-dispatch --lib strategy_rewrite_` → **exit 0**、`7 passed; 0 failed`（固定の名前の 3 つ
  `strategy_rewrite_approve_top_level_atomic_return_stops_at_max_retries`・`strategy_rewrite_approve_atomic_settlement_retries_then_asks`・
  `strategy_rewrite_approve_atomic_worker_error_not_replaced` を含む）。
- `settle_task_run_decisions` の有無と旧い 2 つの関数の無さの grep → **exit 0**。
- C11 の fixtures・`pilot_gate.py`・評価の script・`approval-item5.json` が pivot-fix4 の最初の commit の親と同じで、`collect_usage` の本体が同じ → **exit 0**。
- `bash scripts/dev/test-affected.sh && cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check` → **exit 0**（04:12Z〜04:34Z）。
  repo-health（基準は main との merge-base）`verdict=pass`・`fail_grade=0`・`new=0`・`worsened=3`（3 つは warning の `dup.contract` 2 件と
  `dup.public-surface` 1 件で、この WU が変えていない `crates/campaign` と `scripts/dev/long-horizon-pilot/pilot_budget.py` の finding）。
  crates の nextest `9119 tests run: 9119 passed (11 slow), 36 skipped`、`script bundle SKIP: 0 件`。
- repo-health を WU の基準で実行: `python3 scripts/dev/repo-health/repo_health.py --repo . --base $CELERIS_WU_BASE --head worktree --policy-version 1`
  → **exit 0**、`verdict=pass`・`fail_grade=0`・`new=0`・`worsened=0`。
- stub の手順は流し直していない。code は「stub の手順」（下）を流した後に入力の渡し方だけを変え、判断は同じ。段の統合の後の提出時の HEAD では
  reclose2 が流し直す。

## 範囲の check と plan_issue（解決済み）
- stub の CoS が作る次の版の文書 task の `max_retries` は D8 で 1 以上が要る。base の 0 のまま（`stub_harness.py` と `test_stub_cos.py` を
  base に戻し）この WU の code で `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/stub0"` を流すと **exit 1**
  （launcher `exit=1 wall=353s`、試行 C11 new s1 `end=wall_limit`・phase `waiting`。op `stub_v2_type_rejected` の後、v2 の文書 task は
  worker の run 1 本で `blocked`。最初の返しが D8 の質問になり、書き直しの run が起きない）。log は run の成果物
  `stub-max-retries-0.log`。
- `stub_harness.py`（範囲内）の task の body を変えると、同じ body をそのまま比べる `test_stub_cos.py` の `expected_task` も変える必要がある。
  `test_stub_cos.py` は範囲の正規表現 `stub_[a-z_]*\.py` に当たらない。どう直しても範囲の check か stub の手順のどちらかが落ちるので、
  done を返さず plan_issue で返した（直し方: fix-atomic の範囲に `^scripts/dev/long-horizon-pilot/test_stub_cos\.py$` を足す。変更は
  このブランチに commit 済み）。
- 解決: 計画 v6 が fix-atomic の範囲に `^scripts/dev/long-horizon-pilot/test_stub_cos\.py$` を足した。この試行で範囲の check は exit 0
  （範囲内の変更 path は 13 件、範囲外 0 件）。code と `stub_harness.py`・`test_stub_cos.py` は前の試行の commit のままで変えていない。

## 未解決事項
- stub の手順は下の「stub の手順」のとおり前の試行の HEAD（`max_retries` 2、入力の struct の版）で通った。この試行の code の変更は
  入力の渡し方だけで判断は同じなので、この試行では max_retries 0 の対照（上）だけを流した。段の統合の後の提出時の HEAD では reclose2 が流し直す。
- 使い切った後は書き直し 1 回ごとに人の答えが要る（D8 の 3）。実 LLM の CoS が文書 task を `max_retries` 0 で作ると最初の返しで人に聞く。
  CoS の skill の版 13（leaf fix-skill3）で上限と戻り方を書く。

## stub の手順
前の試行の code と記録の commit の後の HEAD で実行した（LLM 0、本番に触れない）。
- `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/fix-atomic-stub"` → **exit 0**（01:59Z〜02:03Z、launcher `exit=0 wall=230s`）。
  - 試行 C11 new s1: `end=achieved`・phase `achieved`・root `failed`,`done`・wall 143 秒・goal_grader の o1 `reached`。
  - op `stub_v2_type_rejected`: shape `rejected_by_string`、version 2、key `strategy:c11-pilot:v2`、返しの 1 行は path `candidates[0].rejected_by`・
    期待・例を含む、`rejected_decisions` は空、`later_runs` 1（返しが retry になり次の run が起きた。文書 task の `max_retries` は 2）。
  - op `stub_v2_check`: 検査 exit 1 → exit 0、同じ version・key、sha256 は書き直した別の値。op `strategy_v2`: 代役の approve 1 件。
  - v2 の文書 task は `done`（worker の run 3 本・reviewer 1 本、`strategy_critic: ok`、衝突の言及 0）。
  - end の後: `task_runs=0/13 chat_runs=0/10`、pilot-gate の gaps は `usd_missing` 0 を含め全て 0、`drain.waited_secs=2.0`。

## 提案
- `docs/architecture-map.md` の「run の終わりの判断」の行に `settle_task_run_decisions`（atomic task の run の保留と、文書の検査で返した
  承認の要求の retry。`max_retries` で数え、使い切れば質問。付記 pivot-fix4 D8）を足す。この WU の範囲の外なので、範囲に含む unit
  （reclose2 など）か計画の直しで行う。
