---
tasks: [01M985CY47M9DDTT43VJNZPJYG]
---
# ADR 2026-12-09: 起動しなかった reviewer run を費用 0 の既知の usage で閉じる

- 日付: 2026-12-09
- 状態: Accepted
- 関係: real-llm-loop（task 01M985CY47M9DDTT43VJNZPJYG）の WU reviewer-zero-usage。WU standin-e2e の記録
  `agent-docs/progress/2026-12-07-goal-loop-real-llm/standin-e2e.md`（WU の branch にある）の『結論』の計画の問題を解く。
  [ADR 2026-10-03-ownerless-running-runs](2026-10-03-ownerless-running-runs.md) D1（用意だけして起動しなかった reviewer run を review の完了で
  閉じる）の閉じ方のうち、usage だけを変える（その ADR の本文はこの WU の範囲の外なので付記を書かない。D1 の usage の正本はこの ADR）。
- 変えない契約: [ADR 2026-11-06-budget-usd-caps](2026-11-06-budget-usd-caps.md)（不変条件 `budget-unknown-cost-stops`。usage の無い終わった
  run と単価の無い model は費用不明として止める）、`SqliteStore::project_run_usage_between`（`crates/task-core/src/store/project_guard.rs`）・
  `task_ops::project_budget::usage_on_day`・`task_core::pricing::run_budget_cost` の数え方、`spawn_review`（`review_spawn.rs`）の順序
  （決定的な check の前に reviewer run を用意する）。

## 背景

`spawn_review` は決定的な check を流す前に reviewer run を用意する。`WorkerStarted{role: reviewer}` を書き、`runs` の行に
adapter・model・account を入れ、`quota_begin` で quota を登録する。review の非同期の処理（`review::review_task`）は決定的な check が
1 つでも落ちると reviewer を起動しない（`not evaluated: a deterministic check failed`）。reviewer の adapter を呼ぶのは `run_reviewer` だけで、
呼んだときは `ReviewOutcome.reviewer_run` に用意した run の id が入る。

`on_review_finished` は「用意したが起動しなかった」run（`ReviewEntry.review_run_id` があり、`outcome.reviewer_run` がその id を指さない）を
quota の解放の後に `close_aborted_run`（`leases.rs`）で閉じる。`close_aborted_run` は `WorkerFinished{usage: None, end: Cancelled}` を書き、
store が同じ transaction で `runs` の行を `cancelled` にする。行の `usage_json` は NULL のまま残る。

`project_run_usage_between` は adapter か model のある行を返し、`usage_json` が NULL の行を `usage: None` にする。`usage_on_day` はそれを
`run_budget_cost` の `Unknown` として `usd_unknown_runs` に数え、案件の controller は `pc/guard/budget`（問い
`budget:usd_unknown:<日>`）で `blocked` になる。CoS の chat run には起動前に終わった run の除外（ADR 2026-11-06-cos-run-launch-accounting-and-drain
D1-2、`not_launched_sql`）があるが、task の run には無い。

症状: WU standin-e2e の `test-strategy-pivot-stub.sh` で、試行 1 の root の review が決定的な check（`measure C11 o1 && check C11 o1`）で
不合格になった直後に、controller が `pc/guard/budget` で止まり、規則 9b（`pc/review-failed/strategy-replan`）に届かなかった。
同じ行は実 LLM の C11 の 9b の経路でも残る（決定的な check の不合格で review が不合格になる経路は stub と同じ）。

## 決定

### D1 起動しなかった reviewer run だけを費用 0 の既知の usage で閉じる

- `on_review_finished` の「用意したが起動しなかった」枝は、その run を
  `Usage { input_tokens: Some(0), output_tokens: Some(0), cost_usd: Some(0.0), その他 None }` で閉じる。
  （付記 2026-12-10（unit pivot-fix2）で `cache_read_tokens`・`cache_creation_tokens` も `Some(0)` にした。今の値は付記を見る。）
- 0 は推測ではなく、この枝の条件から決まる事実である。`run_reviewer` が用意した run で呼ばれていれば `outcome.reviewer_run` は
  その id を持つので、この枝には入らない。この枝に入った run は reviewer の adapter を一度も呼んでおらず、LLM の呼び出しも
  token の消費も無い。
- token の欄を `Some(0)` にするのは、`run_budget_cost` が token の欄が全部 `None` の usage を `Unknown` にするため。input と output を
  `Some(0)` にすると、単価の引ける model（単価表か `[budget_rates]`）なら `Known(0)` になる。単価の引けない model は、これまでどおり
  `Unknown` のまま（pricing の規則を変えない）。

### D2 閉じる本体は終わりの usage を引数で受け、usage を渡すのは D1 の枝だけ

- `WorkerFinished{end: Cancelled}` を書いて WU を回収する本体を、`leases.rs` の自由関数
  `close_cancelled_run(d, task_id, run_id, role, why, usage)` に移す。`usage` は `WorkerFinished.usage` にそのまま入れる。
- `Dispatcher::close_aborted_run(task_id, run_id, role, why)` は 4 引数のまま残し、`usage: None` で本体を呼ぶ。起動した後に止めた run
  （drain の打ち切り `abort_all_runs`、lease を失った worker run の `abort_stale_runs`、持ち主の居ない run と見失った review の
  `ownerless_runs`）はこの口を通り、従来どおり費用不明に数える。これらの run は起動した後に止めたことがあり、使った量が分からない。
- reviewer run の「quota の枠の解放 → 閉じる」は、`leases.rs` の自由関数 `close_review_run(d, task_id, entry, why, usage)` 1 つにまとめる。
  呼び出しは D1 の枝（`Some(費用 0)`）、停止時の `interrupt_runs_on_shutdown`（`None`）、review 中でなくなった task の `abort_stale_runs`
  （`None`）の 3 か所。これまでこの 3 か所に同じ quota の解放と閉じ方が別々に書かれていた。
- 値の正本は `WorkerFinished` の event で、`runs` の行の `usage_json` は store が同じ transaction で event から写す
  （`close_run_row_for_event_tx`）。replay の再構成（`rebuild_work_units_and_runs`）も同じ event から写すので、`replay --check` は
  食い違わない。新しい列・状態・分岐の flag は足さない。

`close_aborted_run` に 5 つ目の引数を足して全ての呼び出しを変える形（task の objective が挙げた形）を取らなかった理由:

- WU reviewer-zero-usage の範囲の check は `ownerless_runs.rs` を含まない。`close_aborted_run` の呼び出し 2 件がそこにあり、引数を足すと
  範囲の外の file を変える。4 引数の口を残すと、費用不明で閉じる呼び出しは変えずに済み、usage を渡す口は reviewer run の 1 つに限られる。
  守る契約（起動しなかった reviewer run だけが費用 0、他は `None`）は同じである。
- 2 つの関数を `Dispatcher` の method にせず自由関数にしたのは、repo health の `size.responsibility-growth` が `Dispatcher` の method の数
  （base 373、閾値 60）の増加を fail にするため。前例は [ADR 2026-11-18-knowledge-lifecycle-tx-boundary](2026-11-18-knowledge-lifecycle-tx-boundary.md)
  D2（`SqliteStore` を受ける関数）。module `crates/task-dispatch/src/dispatcher` の本体の行と `on_review_finished` の行も、上の重複を
  まとめたことで base より減る（記録 reviewer-zero-usage.md の証拠）。

## 不変条件 `budget-unknown-cost-stops` を弱めない理由

ADR 2026-11-06-budget-usd-caps は「usage の無い終わった run」を費用不明として止め、「黙って 0 USD にしない」と決めた。この規則が守るのは、
LLM を呼んだかもしれない run の費用を 0 と偽らないことである。D1 の run は LLM を呼んでいないことが分岐の条件で決まっており、0 は既知の
費用である。CoS の chat run の起動前の除外（cos-run-launch-accounting-and-drain D1-2）と同じ考え方で、起動の境界の手前で終わった run を
費用不明に数えない。

起動した後に usage が欠けた reviewer run（adapter が usage を返さない、provider の失敗）、lease の喪失・停止・持ち主の不在で閉じた run は、
これまでどおり `usage: None` で閉じ、費用不明に数えて止める。単価の無い model の run も、token が 0 でも `Unknown` のまま止める。

試験（`crates/task-dispatch/src/dispatcher/tests/review_unlaunched_reviewer.rs`）:

1. `review_unlaunched_reviewer_deterministic_failure_is_known_zero_cost`: 決定的な check が落ちた review の後、その日の `usage_on_day` の
   `usd_unknown_runs` が 0 で `usd_micros` が 0（行は数えに入り `Known(0)`）。`WorkerFinished` と `runs` の行と replay の再構成の usage が同じ。
2. `review_unlaunched_reviewer_launched_without_usage_stays_unknown`: reviewer を起動して usage が欠けた review は `usd_unknown_runs` 1。
3. `review_unlaunched_reviewer_lease_loss_stays_unknown`: lease を失って閉じた worker run は `usage: None` で、`usd_unknown_runs` 1。
4. `review_unlaunched_reviewer_launched_then_interrupted_stays_unknown`: 起動した reviewer run を review 中でなくなった task の
   `abort_stale_runs` が `close_review_run` で閉じたときも `usage: None` で、`usd_unknown_runs` 1（費用 0 は起動しなかった run だけ）。

## 却下した案

- **`spawn_review` で決定的な check の後に reviewer run を用意する。** 用意（`WorkerStarted`・`runs` の行・quota・同時実行の admission）は
  review の非同期 task に入る前の同期の処理で、check は非同期 task の中で流れる。順序を変えると admission と quota の登録を非同期 task から
  戻す経路が要り、変更が大きい。この WU の範囲（`review_spawn.rs` の順序を変えない）の外。
- **`project_run_usage_between` の SQL で、起動しなかった reviewer の行を outcome の文言で除く。** budget の数え方が `WorkerFinished.outcome`
  の文言に依存し、木の上限（`tree_counters`）など usage を読む他の所にも同じ除外が要る（同じ判定の二重化）。store（高 risk の
  path class）を変える。
- **`runs` に「起動したか」の列を足し、chat run の `not_launched_sql` と同じく除く。** migration と store の変更が要り、event からの再構成にも
  新しい欄が要る。D1 の usage は既存の欄で同じ事実を表せる。
- **reviewer run を閉じる全ての呼び出し（`close_review_run` の中）で費用 0 にする。** lease の喪失・停止で閉じた run は起動した後で、使った量が分からない。費用を 0 と
  偽ることになり、不変条件 `budget-unknown-cost-stops` を壊す。
- **`runs` の行や `WorkerStarted` を消す・書き換える。** events は追記専用で、`runs` の行は event から再構成できる必要がある。

## 影響

- release の後、本番でも決定的な check で不合格になった review の reviewer run は費用 0 の既知の usage で閉じ、案件の日次予算の guard と
  木の上限を費用不明で止めない。本番の config・DB の書き換えは無い。既に `usage_json` が NULL で閉じた過去の行は変えない（その日の
  費用不明は残る）。
- GUI と API は、その run の usage を token 0・0 USD で表示する。

## 付記 2026-12-10（unit pivot-fix2）: D1 の usage の cache の 2 欄を 0 にする

関係: task 01M9FNCG7NAJV1PSEMR3D7GC60（pivot-fix2）の WU fix-zero-cache。記録は
`agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix2/fix-zero-cache.md`。

### 起きたこと

実 LLM の C11 の pivot の再試行（2026-12-10 05:57Z〜07:57Z、HEAD 14c4ac38、raw は
`/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-stopped-20261210T0557Z`）は exit 3 で止まった。
試行 1（`eb0e3c7b6e54e246`）の reviewer の run 3 件（試行開始から 51・87・128 秒）は D1 の枝で閉じ、`runs.usage_json` は
`{"input_tokens":0,"output_tokens":0,"cost_usd":0.0}` だった。`Usage` の cache の 2 欄は `None` なら JSON に出ない
（`skip_serializing_if`）。`scripts/dev/long-horizon-pilot/driver.py` の `collect_usage` は実 LLM の harness で cache の 2 欄が整数でない
usage を `cache_missing` に数え、試行の tokens・cache_tokens・usd を null にする（欠測を 0 として足さない）。facts は
`missing: cache_missing:3` になり、`pilot_budget` は試行の usd を null と見て試行 2 の前に `stopped_by=usd_missing`（`stop_detail`
`collect_usage=cache_missing:3,cache_missing:3,usage.usd=null`）で止めた。`pilot_gate.py` の欠測の数え方（`CACHE_KEYS` の 2 欄が整数で
なければ `cache_missing`）も同じで、gate もこの 3 件を欠測に数える。

### 決定

- D1 の枝の usage に `cache_read_tokens: Some(0)`・`cache_creation_tokens: Some(0)` を足す。閉じた run の `runs.usage_json` は
  `{"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_creation_tokens":0,"cost_usd":0.0}` になる。
- 0 は D1 の token 0 と同じく、枝の条件から決まる事実である。この枝の run は reviewer の adapter を一度も呼んでおらず、prompt cache の
  読み書きも無い。cache の欄を欠けたままにすると、「量が分からない」と「0 と分かっている」の区別が JSON から消える。
- 他の欄（`duplicate_reads`・`session_resumed`・`context_tokens`）は `None` のまま。adapter が観測して埋める欄で、起動していない run には
  観測の対象が無い。予算と pilot の script はこれらの欄を数えに使わない。
- Rust の予算の数え（`run_budget_cost`・`usage_on_day`・`Usage::budget_tokens`）は cache の `None` を 0 として足すので、D1 の run の
  費用（`Known(0)`）と token の数は変わらない。pricing・budget・store の規則と code は変えない。

### `pilot_gate.py`（と `driver.py`）を変えない理由

- runbook（`agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md` の「守ること」）と
  [ADR 2026-12-07-goal-loop-real-llm-loop](2026-12-07-goal-loop-real-llm-loop.md) の決定（共通）は、運用者が pilot の途中で
  reviewer の指示文・`check_outcome.py`・`pilot_gate.py` を直したら、その後の試行を real_llm に数えないと定める。`pilot_gate.py` を
  直すと、再試行は real_llm の結果にならない。
- script の規則（cache の欄の無い usage を欠測として fail closed にする）は、起動した run には正しい。adapter が cache の量を返さなかった
  run は、cache の費用が分からない。欠けているのは script の規則ではなく、Celeris が記録した D1 の usage の値である。症状の出た
  script に「token 0・0 USD の reviewer の行を除く」特例を足さず、値を書く owner（`on_review_finished` の D1 の枝）を直す。
- `driver.py` もこの WU では変えない。D1 の usage を `driver.py` の `collect_usage` と `pilot_gate.py` が欠測に数えないことの試験は、
  同じ task の WU fix-driver が `scripts/dev/long-horizon-pilot/` の既存の `test_*.py` に足す。

### 不変条件 `budget-unknown-cost-stops` を弱めない

- 変えるのは D1 の枝の値だけである。起動した後に止めた run（`close_aborted_run`、停止時と review 中でなくなった task の
  `close_review_run`）は、これまでどおり `usage: None` で閉じ、費用不明に数えて止める。D2 の口と呼び出しは変えない。
- 起動した後に adapter が cache の欄を返さなかった run は、これまでどおり `driver.py`・`pilot_gate.py` が `cache_missing` に数える。
  単価の無い model の run は、token が 0 でも `Unknown` のまま。
- 試験（`crates/task-dispatch/src/dispatcher/tests/review_unlaunched_reviewer.rs`）:
  - `review_unlaunched_reviewer_cache_zero_usage`（WU repro-rs が足し、直す前に落ちた）: file の store の `runs.usage_json` を生の JSON で
    読み、cache の 2 欄を含む上の値と比べる。
  - `review_unlaunched_reviewer_deterministic_failure_is_known_zero_cost`: 比べる値（`zero_usage()`）を cache 0 つきに直した。
    `WorkerFinished`・`runs` の行・replay の再構成の usage が同じ値で、`usd_unknown_runs` 0・`usd_micros` 0。
  - 本文の試験 2〜4（起動した後に usage が欠けた・lease を失った・起動した後に止めた run は `usd_unknown_runs` 1）は変えずに通る。

### 影響

- release の後、新しく D1 の枝で閉じる reviewer run の usage に cache の 2 欄（0）が入る。既に閉じた行は変えない（events は追記専用。
  C11 の再試行の raw の 3 件も cache の欄が無いまま残る）。本番の config・DB の書き換えは無い。

## 付記 2026-12-12（pivot-fix5）: side review と planner の run の `AdapterError::Spawn` も同じ費用 0 で閉じる

関係: task 01M9N1PHJKP3VEQVC3MZ1W0M24（pivot-fix5）の WU adr。決定の本文は
[ADR 2026-12-07-goal-loop-real-llm-loop](2026-12-07-goal-loop-real-llm-loop.md) の付記 2026-12-12（pivot-fix5）D1、記録は
`agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix5/adr.md`。

- 実 LLM の C11 の再試行（2026-12-12）で usage の無い reviewer run の行を作ったのは、親の途中評価の side review（`on_side_review_finished`）だった。
  閉じるときの usage は `health_review/design_gate.rs` の `run_end_of` から取り、この経路は D1 の枝を通らない。
- 費用 0 の既知の usage で閉じる run が、D1 の枝の外に 1 つ増える: `run_end_of`（side review と planner の run）が `Err(AdapterError::Spawn(_))` を
  受けたとき。`Spawn` は process の spawn の失敗・workspace の `Unreachable`・ACP の Phase A の分類できない失敗だけで作られ、どれも prompt を送る前である
  （根拠の file と行は上の付記 D1）。D1 と同じく、0 は分岐の条件から決まる事実である。
- 値（input・output・cache の 2 欄が 0、`cost_usd` 0.0、他は `None`）は `task_core::Usage` の構築の関数 1 つに置き、D1 の枝（`review_verdict.rs`）と
  `run_end_of` が同じ関数を使う（付記 2026-12-10 の値は変えない）。
- D1 の枝の条件と D2 の口（`close_cancelled_run`・`close_review_run`、`close_aborted_run` の 4 引数）は変えない。起動した後に止めた run、`Spawn` 以外の
  `Err` の run、adapter が usage を返さない run は今どおり `usage: None` で費用不明に数える。worker の run と final review の `Err` の経路は変えない。
