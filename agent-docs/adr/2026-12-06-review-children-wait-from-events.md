---
tasks: [01M96297AKJ4B744X1PW46R2Y0]
---
# ADR 2026-12-06: 子の終端を待つ親（ADR-0016 M5）の待ちを events から導き、再起動で reviewer run を増やさない

- 日付: 2026-12-06
- 状態: Accepted
- 関係: goal-loop 親 01M9297Q5X48W0KRTP7Q02MFMS の子 repair-runtime（01M96297AKJ4B744X1PW46R2Y0）の WU review-wait。
  子 8 の進捗 [2026-12-06-goal-loop-impl](../progress/2026-12-06-goal-loop-impl.md) の『未解決』と、識別実験 B の観測
  「親の reviewer run が daemon の再起動ごとに 1 件増える」の修復。
- 置き換える契約: [ADR-0016](0016-roles-and-delegation.md) M5 の「ディスパッチャはメモリ上の `awaiting_children` に入れ」
  「再起動でメモリが消えた場合は既存の復旧経路（`recover_reviews`）が再レビューする」の 2 文。
  同じく当時の記録になる文（下の「置き換える記述」）は旧 ADR には書き足さず、この ADR が一覧で指す（この WU の範囲は
  `crates/task-dispatch/` とこの ADR・進捗・architecture-map だけ）。

## 背景（根本原因）

- `review_verdict.rs` は、review が全 pass で委譲した子が未終端のとき、`ReviewVerdict` と
  `WorkerProgress{"waiting for N delegated child task(s) …"}` を親の events に書き、遷移は適用せず（`reviewing` のまま）、
  `ExecutionCoordination::await_children`（プロセス内の `HashMap`）にだけ子待ちを入れていた。
- `leases.rs` の `recover_reviews` は `reviewing` の task のうち `!is_awaiting_children` のものに reviewer run を起こす。
  daemon を再起動するとメモリの map は空になり、子待ちの親にも reviewer run を起こし直す。親の reviewer run は再起動ごとに
  1 件増え（LLM の費用がかかる）、`ReviewVerdict` が重複する。
- Plan kind の親は、検証済みの `PlanOutput` もメモリの map にだけ持っていた（子が終わってから `complete_plan` する）。
- 子待ちの事実（判定が全 pass で記録され、その後に遷移も新しい run も無い）は、既に SQLite の events にある。
  メモリの map は同じ状態の 2 つめの正本だった（`dual_source_of_truth`）。

## 決定

- D1（導出の関数）: `task_dispatch::children_wait::review_passed_pending_completion(events)` を置く。events を後ろから見て、
  `Transitioned` か `WorkerStarted`（役割を問わない）に当たるまでの `ReviewVerdict` を集め、1 件以上あって全て pass なら
  その判定の `run_id`（review した worker run）を返す。後ろに新しい run（reviewer run を含む）か遷移があれば `None`。
  全 pass の後に遷移を書かない経路は M5 の子待ちだけなので（`ReviewVerdict` を書くのは `review_verdict.rs` だけで、
  子待ち以外の全 pass は同じ tx か直後に遷移を書く）、この関数が子待ちの正本になる。
- D2（読み口）: 同じ module の `review_children_wait(store, &Task)` が `reviewing` の task にだけ D1 を当て、
  `awaits_children_after_review` が「子待ち」（下の定義）を返す（`task_ops::delegate::pending_children` を読む）。dispatcher は
  この 2 つを読む（`Dispatcher` に method を足さない。repo health の `size.responsibility-growth` の単位 `Dispatcher` を増やさない）。
  置き場を `task-ops` ではなく `task-dispatch` の `children_wait.rs` にするのは、読むのが dispatcher だけで、この判定が
  ADR-0016 M5（dispatcher の契約）の一部だから。`task-ops` は web の型の元になる crate で、変えると web の検査まで広がる。
  - `settle_awaiting_children`: `reviewing` の task のうち D1 が `Some` で `pending_children == 0` のものを、
    今までどおり M4（集約）か `ReviewPass` に進める。子の失敗（ADR-0021）と policy の再 review（health D6.4）の扱いも同じ。
  - `recover_reviews`・`is_idle`・snapshot の `task_waits`（M7 `DelegatedChildren`）: 「子待ち」は D1 が `Some` かつ
    `pending_children > 0`。子が全て終端なのに `settle` が親を進めなかった場合（policy の再 review）は子待ちでないので、
    今までどおり `recover_reviews` が reviewer run を起こし、その `WorkerStarted` で D1 は `None` になる。
- D3（メモリの写しを消す）: `ExecutionCoordination` の `awaiting_children`・`AwaitingChildren`・`await_children`・
  `is_awaiting_children`・`awaiting_children_tasks`・`take_awaiting_children` を消す。DB から作り直す写しも置かない
  （毎回 events を読む。`reviewing` の task は数件で、tick ごとの読み取りは既存の `recover_reviews` の `events_for` と同じ規模）。
- D4（Plan の復元）: Plan kind の親が子待ちを抜けるときは、review と同じ `PlanCheck`（`review::plan_check` に切り出して
  `spawn_review` と共有。祖先の Plan の数を数える `plan_depth` も `Dispatcher` の method から `review.rs` の関数に移した）で
  `<artifacts_dir>/plan.json` を読み直して検証する（`review::reread_plan` → `review::read_plan`。review の暗黙の条件と同じ関数）。
  読めない・検証に落ちたときは、review 直後の `(true, Plan, None)` と同じく `ReviewFail`（計画をやり直す）にし、理由を
  `WorkerProgress` に残す。子の終端までの間に設定（`genres`・案件の repo）が変わっていれば、今の設定で検証する。
- D5（orphan の定義）: `ExecutionCoordination::holds_task` から子待ちを外し、`crate::orphan` の定義 1. の列挙からも消す。
  子待ちの親は `reviewing` で lease も run も持たない。`holds_task_in_hand` を呼ぶ 3 か所（`reclaim_expired_leases` は
  `running`、`reconcile_ownerless_runs` は `running`・`ready`・`blocked`、`reconcile_parallel_tasks` は `running`・`ready`）は
  `reviewing` の task を見ないので、判定は変わらない。
- 新しい event kind・列・設定・状態は足さない。

## 設計 brief（high-risk class `lease`: `leases.rs`・`orphan.rs` を変える）

1. 根本原因: 子待ちの正本がメモリの map で、再起動で消えると `recover_reviews` が reviewer run を起こし直す。
2. 責務 owner: 子待ちの判定は M5 の owner（`dispatcher/child_tasks.rs` の `settle_awaiting_children` と、その読み口）。
   events の解釈と store を引く読み口は `task_dispatch::children_wait`（dispatcher の外の純粋な判定。`Dispatcher` の method にしない）。
3. 既存の再利用先: `task_ops::delegate::pending_children`、`review.rs` の plan の検証（`check_plan_file` を `read_plan` として公開）、
   `spawn_review` の `PlanCheck` の組み立て（`review::plan_check` に切り出し）。
4. 選択肢: (a) メモリの map を起動時に DB から作り直す — 正本が 2 つ残り、作り直しの漏れ（Plan の plan）が同じ不具合を生む。
   (b) 新しい event kind か列で子待ちを記録する — 既存の events で足り、objective が禁じる。(c) 毎回 events から導く — 採用。
5. 新しい状態・分岐・fallback・port: 無し。Plan の読み直しの失敗は既存の `(true, Plan, None)` と同じ `ReviewFail`。
6. 撤去対象: D3 の field と method、`holds_task` の子待ち、orphan の文書の `awaiting_children`、ADR-0016 M5 の旧い 2 文（この ADR が置換）、
   field の一覧の試験の `awaiting_children`、既存の試験の `coord.is_awaiting_children` の参照。
7. 不変条件: `lease-single-holder`（子待ちの親は lease を持たず、回収の判定は変わらない）、`task-state-in-sqlite`（子待ちは
   SQLite の events から導く）、`events-append-only`（読むだけ）、`no-llm-in-dispatcher`（純粋な判定）。
   試験 `parent_review_wait_*`（`dispatcher/tests/parent_review_wait.rs`）: 同じ DB の file で dispatcher を 2 回作り直しても
   親の reviewer の `WorkerStarted` が 1 件のまま、子を done にすると reviewer run を足さずに `done`。D1 の単体試験は
   `children_wait.rs` の `tests`。

## 置き換える記述（旧 ADR の当時の記録。旧 ADR 本文は変えず、この一覧が正）

- [ADR-0016](0016-roles-and-delegation.md) M5: 「ディスパッチャはメモリ上の `awaiting_children` に入れ」「再起動でメモリが消えた場合は
  既存の復旧経路（`recover_reviews`）が再レビューする（判定が二重に記録されるだけで状態は変わらない）」→ 子待ちは events から導き、
  再起動しても reviewer run を起こし直さない。
- [ADR 2026-10-11-task-wait-reasons](2026-10-11-task-wait-reasons.md) M7（`DelegatedChildren`）: 出どころは dispatcher のメモリの
  `awaiting_children` ではなく、snapshot が reviewing の task ごとに D2 で導く。再起動の直後から M7 が出る。
- [ADR 2026-11-09-unscheduled-restart-hold](2026-11-09-unscheduled-restart-hold.md): 「`awaiting_children` は再起動で空になる」は解消した。
- [ADR 2026-11-11-dispatcher-state-ownership](2026-11-11-dispatcher-state-ownership.md) D1 の表の `awaiting_children` の行: field は消した
  （正本は SQLite の events）。`holds_task` も子待ちを含めない。

## 結果

- 再起動しても子待ちの親に reviewer run を起こさない。費用と `ReviewVerdict` の重複が止まる。
- 子待ちの判定のたびに `reviewing` の task の events を読む。数件の規模で、tick の読み取りは既存の `recover_reviews` と同じ程度。
