---
title: repro-usage — usage の無い reviewer の run の行ができる経路と再現の試験 usage_gap_（直す前に落ちる）
tasks: [01M9N1PHJKP3VEQVC3MZ1W0M24]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# repro-usage（WU、pivot-fix5）

結論: 試行 2（launcher の log の `C11 new s2`。id は raw の `facts/`・`ops/` の file 名）の invocations[16]（603 秒、usage null）と invocations[17]（605 秒、0.3855126 USD）は、
どちらも失敗した root `01M9N0R9ETJW9QP34SZ337JPHW` の**親の途中評価**の reviewer run（同じ `evaluate` の判断の評価の試行 1 と 2）である。
起こしたのは `review::parent_evaluation::launch_all` → `start_side_review` で、終わりは `on_side_review_finished` が閉じる。
閉じるときの usage は `design_gate::run_end_of` から取る。`run_end_of` は `Err(AdapterError)` に `None` を返し、
`Terminal::Error`・`Terminal::Question` では adapter が運んできた usage を捨てて `None` を返す。この経路は
ADR 2026-12-09-unlaunched-reviewer-run-usage の D1（`on_review_finished` の枝）を通らない。

再現の試験 `usage_gap_parent_evaluation_error_end_keeps_the_adapter_usage` を置いた。直す前の code で落ちる
（nextest exit 100、TIMEOUT なし）。製品の code は変えていない。LLM・daemon は使っていない。本番には触れていない。

基準は `$CELERIS_WU_BASE`（task の branch の先端）。

## raw の証拠

raw: `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-stopped-20261212T1149Z`

- `facts/` の試行 2 の file の `invocations`（reviewer の行だけ）: 4（66 秒、0 USD）、6（112、0）、9（365、0）、
  15（546、0.3026161）、**16（603、`usage: null`）**、**17（605、0.3855126）**。`usage.missing` は `run_usage_null:1`、
  `questions` は `["budget:usd_unknown:2026-12-12"]`。
- `ops/` の試行 2 の json の `reviews[0]`（root `01M9N0R9ETJW9QP34SZ337JPHW`）の `reviewer_runs`:
  `01M9N0S799BM18TJYGRYJ9SZJ2`・`01M9N0TM83FTR3J568TFKT9X9S`・`01M9N12B5BZKJM420CS7FW84DK`・
  **`01M9N19M3235XQZMC5YPYN9STW`**・**`01M9N19P77RHA0YAZWEX8FJADK`**。ULID の時刻は順に 11:39:01.289Z・11:39:47.331Z・
  11:44:00.171Z・**11:47:58.690Z**・**11:48:00.871Z**。
- 試行の t0: op `runs_after_end` の `end_utc`（11:49:01.488Z）と op `end` の `at`（666.4）から 11:37:55.088Z。
  ULID の時刻から t0 を引くと 66.2・112.2・365.1・603.6・605.8 秒で、invocations 4・6・9・16・17 の `at` と合う。
  invocation 15（546 秒）は root の `reviewer_runs` に無いので別の task の reviewer run である（どの task かは DB が無く未確認）。
- `ops/` の試行 2 の json の op `state`: root は 366.1 秒から `failed` のまま。`strategy_v2`（v2 の承認）は 522.9 秒、
  phase は 553.6 秒 `active` → 604.8 秒 `waiting` → 666.4 秒 `blocked`。`rules` は `pc/outcome-open`・
  `pc/review-failed/strategy-replan`・`.../waiting`・**`pc/checkpoint/evaluate`**・**`pc/review-failed/strategy-next/evaluating`**・
  **`pc/guard/budget`**。v2 の承認の後に controller が `evaluate` の判断を出し、評価の待ち（evaluating）の間に予算の guard が
  費用不明で案件を `blocked` にした。
- `ops/C11-new-s2.log` は同じ op の並び（`end=blocked`）。`ops/launcher-pivot-run-20261212T1121Z.log` は
  `pilot-budget: stopped_by=usd_missing (C11 new s2 (<試行 2 の id>): collect_usage=run_usage_null:1,...)`、exit 3。
- `trials/` の試行 2 の dir には repo の写し（README.md・minichunk.py・params.json）だけがあり、events・daemon の log は無い。

### invocations の `at` と task の確かめ方（driver.py）

- `scripts/dev/long-horizon-pilot/driver.py` の `collect` が `secs(iso)` = `int(started_at − t0)`（下限 0）を作り、
  `collect_usage` の `add(role, r["started_at"], r["usage_json"], "run_usage_null")` が `runs` の行ごとに
  `{"at": secs(started_at), "role": runs.role, "usage": usage_json}` を積む。`at` は **run の始まりの時刻**（終わりではない）。
- `review_record` の `reviewer_runs` は `SELECT run_id FROM runs WHERE task_id = <root> AND role = 'reviewer' ORDER BY started_at, seq`。
  16・17 の run は root の行である。

## usage の無い reviewer の run の行ができる経路（file・関数・条件）

1. `crates/task-dispatch/src/review/parent_evaluation.rs` の `launch_all`（tick の `tick_project_controller` の段）: mode が `enabled`、
   root に実行中の `evaluate` の判断があり、root の run を手元に持たず（`supervisor.has_task_run`）、試行の数が上限（既定 2）未満なら
   `start_side_review(root, review, SideReviewKind::ParentEvaluation)` を呼び、試行の記録 `parent-evaluation/<判断>.attempt-<n>.json` を書く。
   root の status（`failed`）は条件に入らない。
2. `crates/task-dispatch/src/health_review/design_gate.rs` の `start_side_review`: `WorkerStarted{role: reviewer}` と `runs` の行
   （adapter・model・account あり）を書き、`quota_begin` し、`run_side_reviewer` → `review::run_within_token_budget` → `adapter.run`
   を起こす。木の token の予算が起動の前に尽きているとき以外は、必ず reviewer の adapter を呼ぶ。
3. 同じ file の `on_side_review_finished`: `let (run_end, outcome, usage) = run_end_of(&end.result, kind.label())` の `usage` を
   `run_end_record` で `WorkerFinished.usage` に入れ、`run_index_finish(.., usage, ..)` で `runs` の行に書く。
4. 同じ file の `run_end_of`（**原因**）: `Err(_)` → `None`。`Terminal::Question { .. }` → `None`。`Terminal::Error { .. }` → `None`。
   `Terminal::Error.usage` は「run の途中までに観測できた usage」（`crates/task-worker/src/adapter.rs`）で、claude_code の adapter は
   result の message があれば値を入れる（`claude_code.rs` の `terminal_usage_slot`）。`run_end_of` はそれを捨てる。
   worker の run の閉じ方（`crates/task-dispatch/src/run_settlement.rs`、ADR 2026-10-20-mlsys-main2-fixes D5「失敗までに観測できた
   usage を残す」）は同じ終端の usage を残しており、`run_end_of` は同じ写し方を別に書いて違う結果を出している。
   `run_end_of` は planner の run（`dispatcher/planner_flow.rs`）も使う。
5. `review/parent_evaluation.rs` の `settle` → `finish`: `done` でない終わりは節の無い `invalid` で、試行が上限未満なら最終の記録を書かず
   「the next tick retries」。`on_side_review_finished` が `take_running_by_run_id` で手元の run を外すので、次の tick の `launch_all` が
   試行 2 を起こす。

条件: 親の途中評価（または設計 review）の reviewer run が `Terminal::Error`・`Terminal::Question`・`Err(AdapterError)` で終わる
（`done` でも adapter が usage を返さなければ同じく `None`）。`project_run_usage_between` は adapter か model のある行を数え、
`usage_on_day` は `usage_json` が NULL の行を `usd_unknown_runs` に数え、controller は `pc/guard/budget` で `blocked` になる。

### 試行 2 の run 16 の終わり方について

- 確かなこと: run 16 は 603.6 秒に始まり、run 17 は 605.8 秒に始まった。`launch_all` は root の run を手元に持つ間は起こさない
  （条件 1）ので、run 16 は約 2.2 秒のうちに手元から外れた。run 17 は同じ判断の試行 2 で、`done` 以外の終わり → 上限の前の
  `invalid` → 次の tick で試行し直す（上の 5）の形と合う。
- 未確認: run 16 が `Terminal::Error` で終わったか、`Err(AdapterError)`（`Throttled`・`Spawn` など。供給側の失敗なら account の
  cooldown も書く）で終わったか。試行の DB と daemon の log は script が消した。どちらでも `run_end_of` が `None` を返す。
  直した後の driver が usage の無い run の行（outcome を含む）を raw に写せば、次の試行で区別できる（fix-driver）。
- 除外した経路（code で確かめた）:
  - `abort_stale_runs`（`leases.rs`）: 走っている評価の run は `holds_side_review` → `pe::in_flight` が試行の記録で真になり止めない。
  - `reconcile_ownerless_runs`（`ownerless_runs.rs`）: task が終端（root は `failed`）の行は飛ばす。
  - `reap_lost_reviews`・`close_review_run`（`interrupt_runs_on_shutdown`・`abort_stale_runs` の review の段）: `ReviewEntry`
    （final review）だけを扱い、side review の run は持たない。試行の間に daemon は止まっていない（drain は 674.5 秒）。
  - `on_review_finished` の D1 の枝・`recover_reviews`・main 同期の resync: root が `reviewing` のときだけ。root は 366.1 秒から `failed`。
  - strategy critic: 戦略の文書 task の final review で、root の reviewer run ではない。

## D1 が閉じない理由

- D1 は `crates/task-dispatch/src/dispatcher/review_verdict.rs` の `on_review_finished` の枝で、`spawn_review` が用意した final review の
  run（`ReviewEntry.review_run_id`）のうち `outcome.reviewer_run` がその id を指さないものを費用 0 で閉じる。
- 親の途中評価の run は `ReviewEntry` を持たず、`Completion::SideReview` で `on_side_review_finished` に届く。ここに D1 の枝は無く、
  usage は `run_end_of` だけから来る。ADR の D2 が挙げた `usage: None` の呼び出し（drain の打ち切り・lease の喪失・ownerless・停止）にも
  side review の閉じ方は入っていない。
- この run は reviewer の adapter を起こしている（試験でも adapter の呼び出しは 2 回）。D1 の費用 0 は「起動しなかった」ことが条件で
  決まるときだけの値なので、この run に当てるのは誤り。正しい閉じ方は adapter の usage を書くことである（task の objective の
  「起動した run は usage を書く」）。

## 再現の試験

- 名前: `usage_gap_parent_evaluation_error_end_keeps_the_adapter_usage`
- file: `crates/task-dispatch/src/dispatcher/tests/project_checkpoint.rs`（親の途中評価の dispatcher 側の試験の file。module path は
  `dispatcher::tests::project_wake::project_cos::project_checkpoint`）
- 形: 既存の fixture `cp_case`（fake の TS の decider・注入した時計・`max_cos_runs = 0`）に返し方 `Reply::ErrorThenValid` を足した。
  fake の adapter は 1 回目の評価の run を usage つきの `Terminal::Error`（`API Error: 529 overloaded`、retryable、`review.json` なし）で
  終え、2 回目は `Valid` と同じ `review.json` と usage つきの `done`（invocations[17] の値）で終える。wake → 試行 1 → 終わり →
  wake → 試行 2 → 終わり、の後に、試行 2 の usage・試行 1 の `WorkerFinished.usage` と `runs` の行の usage・`usage_on_day` の
  `usd_unknown_runs == 0` を見る。LLM 0、外部ネットワークなし、CPU の負荷なし（run の終わりは既存の `finish_runs` の短い sleep で待つ）。
- 守る不変条件: 起動した side review の reviewer run は、adapter が観測した usage で `WorkerFinished` と `runs` の行を閉じる。
  案件の日次予算はその run を費用不明に数えない。`budget-unknown-cost-stops` は保つ（usage を捏造しない。adapter が usage を
  返さない run を 0 にしない。この試験は adapter が usage を返した場合だけを求める）。
- 既存の試験で検出できない理由: `review_unlaunched_reviewer_*`（`dispatcher/tests/review_unlaunched_reviewer.rs`）は final review
  （`spawn_review` → `on_review_finished`）の reviewer run だけを見て、`on_side_review_finished` を通らない。
  `project_controller_checkpoint_*`・`reviewer_side_run_*` の fake の adapter は usage の無い `done` か `Err` で終わり、usage を見ない。
- 既存の試験への影響: `Reply` に variant を足し、`parent_evaluation` を書く条件を `== Valid` から `!= Missing` にした
  （`Valid`・`Missing` の挙動は同じ）。同じ file の `project_controller_checkpoint_` 11 件は通る。

### 落ちた出力の要点（提出時の HEAD で実行）

```
$ cargo nextest run -p task-dispatch --no-fail-fast -E 'test(usage_gap_) | test(project_controller_checkpoint_)'
FAIL ... project_checkpoint::usage_gap_parent_evaluation_error_end_keeps_the_adapter_usage
panicked at crates/task-dispatch/src/dispatcher/tests/project_checkpoint.rs:833:5:
assertion `left == right` failed: the launched evaluation run ended with an error that carried the adapter's usage; WorkerFinished must keep it (usage None counts the run as usd unknown)
  left: [None]
 right: [Some(Usage { input_tokens: Some(1200), output_tokens: Some(40), cache_read_tokens: Some(0), cache_creation_tokens: Some(9000), cost_usd: Some(0.0405), ... })]
Summary 12 tests run: 11 passed, 1 failed
exit=100
```

- 試行 2 の usage（0.3855126 USD）の assert は通り、試行 1 の assert で落ちた。TIMEOUT は無い（1.1 秒）。
- 確かめのため一時的に入れた出力（commit していない。`git checkout` で戻した）: 直す前の code で `usage_on_day` は
  `usd_unknown_runs: 1`、試行 1 の `runs` の行は `status Failed`・`usage None`・`model "m"`、`WorkerFinished.outcome` は
  `error(retryable=true): API Error: 529 overloaded`。

## 実行した command と結果

- `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(usage_gap_) | test(project_controller_checkpoint_)'` → exit 100（12 件中 11 pass、
  `usage_gap_` 1 件 fail）
- `cargo fmt --all -- --check` → exit 0
- `cargo clippy --workspace -- -D warnings` → exit 0（試験を含まない repo の gate）
- `cargo clippy -p task-dispatch --tests -- -D warnings` → exit 101。指摘 4 件はどれもこの WU が触れていない file（`goal_loop_impl_e2e.rs`・`review_unlaunched_reviewer.rs`・`human_gates.rs`・`goal_grader_tests.rs`）で、`project_checkpoint.rs` の指摘は 0 件
- `sh scripts/dev/progress-index.sh --check` → exit 0
- `bash scripts/dev/test-affected.sh` は走らせていない（再現の試験が設計どおり落ちるので exit 100 になる。統合の段が走らせる）
- `git diff --name-only $CELERIS_WU_BASE HEAD` → 試験の file とこの記録だけ（製品の code は変えていない）

## 未解決

- run 16 の終わり（`Terminal::Error` か `Err(AdapterError)` か）は raw から決められない（上の「未確認」）。
- `Err(AdapterError)` の終わりは adapter の usage が無い。起動の前に落ちた（`Spawn` など）か、起動の後に落ちたかで正しい閉じ方が違う。
  この試験は `Terminal::Error` に usage がある場合だけを固定する。

## 提案（fix-usage へ）

- owner は `design_gate::run_end_of`。`on_side_review_finished` に特例を足さず、`run_end_of` が `Terminal::Error`・`Terminal::Question` の
  usage を残すように直すと、worker の run（`run_settlement.rs` の D5）と同じ写し方になる。planner の run（`planner_flow.rs`）も同じ
  関数なので、同じ直しで planner の run の usage も残る（範囲は fix-usage の判断）。
- `Err(AdapterError)` の扱い（起動しなかった run を D1 と同じ費用 0 にするか、費用不明のまま止めるか）は、起動の境界を code で
  決められるときだけ費用 0 にする（ADR 2026-12-09 の考え方）。決められなければ `None` のまま止める（`budget-unknown-cost-stops`）。
