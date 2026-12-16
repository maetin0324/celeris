# 2026-12-16 `blocked(infra)` の unit を人がやり直す入口と、子の rereview・reopen への追従

状態: 採用（task 01M9Y6XH2C7YX7H21SGWJB8DQY。人の決定 2026-12-16T01:16:43Z）

関係: [ADR 2026-12-15-reviewer-not-judged-no-worker-rerun](2026-12-15-reviewer-not-judged-no-worker-rerun.md)（D4。以下 A。この ADR は
A の進捗の提案 2 を実装する）、[ADR-0079](0079-recursive-task-decomposition.md) D9・付記「R2b 実装時」7.（基盤の失敗の作り直しと
`blocked(infra)`。「人の再試行の入口」は作られていなかった）・付記「R6-1」D1/D2（人の gate の間は子を作らない）、
[ADR 2026-11-24-paused-children-free-child-slots](2026-11-24-paused-children-free-child-slots.md) D2、
[ADR 2026-10-09-cos-operations-all-mutations](2026-10-09-cos-operations-all-mutations.md) D2/D3、
[ADR 2026-11-04-project-controller](2026-11-04-project-controller.md) D12（`human_epoch`）。

## 背景

木の子 task が基盤の失敗で終わり、自動のやり直し（作り直し 1 回、または reviewer に判定されなかった子の rereview 1 回）の後も
終わらないと、unit は `blocked(infra)`（reason `child_infra_failed`）になり、障害通知が 1 件出る。親は `ready` のまま待つ。

- 通知は「再試行は人の操作で」と書くが、その操作（API・画面）が無い。
- 人や CoS が子を直接 rereview・reopen しても unit は戻らない。`reconcile_tree_units` は `running` の unit だけを子の状態に写すので、
  子が done になっても unit は `blocked(infra)` のまま残り、親は進まない。

## 設計 brief

1. 根本原因: `blocked(infra)` から出る遷移が replan しか無い。人の操作の入口が無く、照合も `blocked(infra)` の unit を子に結び付いた
   unit として見ない。
2. 責務 owner: 子の作り直しの組み立てと人のやり直しは `task_ops::unit_retry`（新しい module）、自動の決着と子への追従は
   `task_dispatch::tree_child_infra`、HTTP への写しは `task_api::execution`。
3. 再利用: `tree::build_child_task`、`SqliteStore::tree_child_create`（transaction の中の本体を `tree_child_create_tx` に分ける）、
   `work_units_judge_node_tx`、`comment::can_rereview` と `Trigger::Rereview`、`wait::human_gate_waits`、`tree::planner_pending`、
   `decision::hold::is_held`、画面の `ConfirmDialog` と `useActionResult`。
4. 選択肢: 下の「採らなかった案」。
5. 新しい状態・event の種類・migration・設定・fallback: 無し。`WorkUnitTransitioned.reason` に `child_infra_manual_retry`（人のやり直し）と
   `child_resumed`（子への追従）を足す。どちらも `blocked → running`。
6. 撤去: `recreate_or_block` の中の子の組み立て（`unit_retry::recreated_child` に移す）。通知の「再試行は人の操作で」の文。
7. 不変条件: unit は同時に 1 つの子だけを持つ（やり直しが重なっても子は 1 つしか増えない）。状態の真実は SQLite（unit・子・親の event は
   1 つの transaction で書く）。events は追記だけ。基盤の失敗を自動でやり直す回数は A と ADR-0079 D9 から増えない。

## 決定

### D1（a）: API の形と認可

`POST /api/v1/tasks/{id}/work-units/{wu_id}/retry`（`{id}` は計画を持つ親の task、`{wu_id}` は `work_units.id`）。

- 本文（省略可）: `UnitRetryBody { expected_child_task_id?: TaskId }`。画面で見た子の id。今の子と違えば、
  ほかの断りと同じ 409 `invalid_transition` で断る。`ReopenBody.expected_status` と同じく任意で、画面は必ず送る。
- 応答 200 `UnitRetryResult { task_id, work_unit_id, unit_key, action, child_task_id, previous_child_task_id }`。`action` は
  `rereview`（同じ子の判定だけをやり直した。`child_task_id` は `previous_child_task_id` と同じ）か `recreate`（新しい子を作った）。
- 断り方: task が無い 404 `task_not_found`、その task にその unit が無い 404 `work_unit_not_found`、子を組み立てられない（unit が有効な計画に
  無い・repos が親の部分集合でないなど）422 `validation`、今の状態では受けられないものはすべて既存の 409 `invalid_transition`
  （`OpsError::WorkUnitNotRetryable`。`detail` に日本語の理由）。409 になるのは、親が終端・unit が `blocked(infra)` でない・子が `failed` でない（人が直接
  rereview・reopen した）・`expected_child_task_id` が違う・D3 の gate・書き込みの時点で読んだ行が変わっていた、のどれか。
- 認可: `rereview`・`reopen` と同じ管理系（`require_admin`。config の token の `human:` と `operator:`）。MCP の token は guard が変更系を
  403 で断る。`Principal::Human` の要求は `human_epoch` を同じ transaction で増やす（ADR 2026-11-04 D12 の表に行を足す）。
- CoS の操作（`/cos/operations`）には入れない。registry の `EXCLUDED` に `human_only` として登録し、ADR 2026-10-09 の表に行を足す。
  許すかは cos-operator の skill と `policy_version` の変更を伴うので、人の決定を待つ（進捗の提案）。CoS は今も子の rereview・reopen を
  使えて、D4 で unit が追う。

理由: path は読み手の `…/work-units/{wu_id}/check-log` と同じ資源を指す。操作の対象は子でなく unit なので、どちらのやり直しにするかは
daemon と同じ規則で server が決め、呼び手に選ばせない。新しい error code を 409 に作らないのは、呼び手がすることがどの断りでも
同じ（最新の状態を読み直し、`detail` の理由を見る）ため。画面は 409 の一般の文に続けて `detail` を出す（`useActionResult` は 409 の本文を
捨てていたので、`ActionResult.problem` に残すようにした）。

### D2（中身）: A の規則にそろえる

子の events を読み、次のどちらかにする（`task_ops::unit_retry::retry_blocked_unit`）。

| 子 | 扱い |
|---|---|
| reviewer に判定されずに終わり（`derive::reviewer_not_judged_reviews` か `derive::reviewer_supply_limited_reviews` が 1 以上）、`comment::can_rereview` | 同じ子を `Trigger::Rereview` で `reviewing` に戻す。worker run は起きない。新しい子は作らない |
| それ以外 | daemon の作り直しと同じ組み立て（`unit_retry::recreated_child`。attempt + 1・同じ基点・回答済みの決定）で、同じ unit から新しい子を 1 つ作る。元の子の task と branch は残る |

どちらも unit は `blocked(infra) → running`（`child_infra_manual_retry`）。誰がやり直したかは親と子の events の `worker_progress` に書く。

供給側の上限（`requeue limit`）で判定されなかった子も rereview に入れるのは、reviewer が判定していない点が同じで、受信箱が同じ子に rereview を
推す（ADR 2026-12-15-reviewer-not-judged-failure 付記 A2）ため。自動の決着（`settle`）の分け方は変えない（A の D5）。

書き込みは 1 つの `SqliteStore::write_tx` で行う。その中で (1) 親が終端でない、(2) 子が今も `failed`、(3) unit の行が読んだ行と同じ、を
確かめてから、unit の遷移・子の遷移または作成・親の event・`human_epoch` を書く。どれかが違えば何も書かずに 409。計画が置き換わると
行の `plan_id`・状態が変わるので (3) で断る。2 つの要求が重なれば、後の要求は (3) で断るので子は 1 つしか増えない。

### D3（c）: 人の gate・replan・決定の待ち

次の間は、rereview になる場合も作り直しになる場合も 409 で断る（`detail` に理由と、先にすること）。

- 人の gate が親を止めている（計画の承認待ち・承認待ちの版に replan を求めた後・途中確認・段階の `review: human`。
  `wait::human_gate_waits`。dispatcher の `human_gate_hold` と同じ判定）。
- 親の次の run が planner（`tree::planner_pending`）か、planner run が走っている。
- その unit が人の決定を待っている（`decision::hold::is_held`。子の作成と同じ判定）。

理由: 止まっている間は子を作らないと決めてある（R6-1 D1/D2）。replan は `blocked(infra)` の unit を新しい版の `ready` に戻して子の
結び付きを外すか、消す。先にやり直すと、人が答えた後の計画が捨てる子に worker か reviewer の費用を使う。受け付けて後で実行する予約は、
新しい状態を持つことになるので作らない。gate が解けた後も unit が `blocked(infra)` なら、そのまま押し直せる。

受け付けるもの:

- 親が `running`（同じ段階の leaf が走っている）。自動の作り直しも親の状態を見ない。
- 親か祖先が一時停止中。子は今の規則どおり、再開まで走らない。
- 同時の子の上限（`max_parallel_child_tasks`）に達している。ADR 2026-11-24 D2 と同じく、既にある unit のやり直しは待たせず、超えている間は
  新しい unit の子を作らない。
- 他の unit の失敗で replan が要るが planner がまだ選ばれていない短い間。自動の作り直しと同じで、replan は走っている子を `running` のまま
  持ち越す（`carries_child`）。

### D4: 子の直接の rereview・reopen への追従

`reconcile_tree_units` は unit を読むとき、`blocked(infra)` で子が `failed` でなくなった unit を `running` に戻し（`child_resumed`）、同じ tick の
今の写しに渡す（`tree_child_infra::following_units`）。

- 子が非終端: unit は `running`。
- 子が `done`: `running` に戻した後、今の done の写し（子の branch の commit・決定の待ちの判定・`child_done`）を通る。done の経路は 1 つのまま。
- 子が `cancelled`: 同じく今の写しで `failed`（`child_cancelled`）。
- 子が `failed` のまま: `blocked(infra)` のまま。

人の gate の間も行う（R6-1 は子の状態の写しを止めない）。子を動かしたのは人か CoS の操作で、unit は追うだけなので D3 の断りは当たらない。
書き込みは、読んだ行と同じときだけ書く（API のやり直しと重なっても、新しい子の結び付きを古い行で書き戻さない）。

### D5（b）: 自動の上限との関係

- 人のやり直しは `MAX_CHILD_INFRA_RETRIES` にも A の rereview 1 回にも数えない（`child_infra_retry` の event を書かない）。人のやり直しに
  回数の上限は置かない。
- 今の計画の版で 1 回でも `blocked(infra)` になった unit は、その後の子の基盤の失敗を自動でやり直さない。作り直しの子が reviewer に初めて
  判定されなかった場合も、人が子を直接 reopen・rereview した場合も、すぐ `blocked(infra)` に戻し、障害通知を 1 件出す。判定は親の events の、
  最後の `ExecutionPlanned` より後の `child_infra_failed` の数（`tree::child_infra_blocks`）。
- 通知の key は 2 回目から `tree-infra:<unit id>:<子 id>:<n>`（n は今の版で何回目の `blocked(infra)` か）。1 回目は今のまま。通知は key で重複を
  捨てる（`INSERT OR IGNORE`）ので、同じ子の rereview がまた失敗したときに今の key のままでは通知が出ない。
- 計画の版が替わると、自動の上限は今までどおり数え直す。

理由: `blocked(infra)` は自動の上限を使い切った印で、人のやり直しは「基盤が直ったと人が見た 1 回」。上限に数えると最初から使い切った数に
足すだけで意味が無く、上限を戻すと障害が続く間に人の 1 回が自動の複数回に増える。

## 採らなかった案

- 子の rereview・reopen だけを入口にし、API を作らない（D4 だけ）: 作り直しが要る失敗（worker の基盤の失敗）の子を reopen すると、同じ
  worktree と履歴で続きから走り、A の「新しい子」と違う形になる。通知から画面で 1 回で直せない。
- unit を `ready` に戻し、次の tick に子を作らせる: 判定だけのやり直し（同じ子）を表せない。`ready` の unit は子の結び付きを外すので、
  元の子の基点を引き継げない。
- 本文で `rereview` / `recreate` を選ばせる: daemon の規則と違う選び方が増え、画面が子の events を解釈することになる。worker からやり直したい
  人は子を reopen すればよい（D4 で追う）。
- gate の間に受け付けて予約する: D3 の理由。
- 新しい event の種類（`UnitRetried`）: `WorkUnitTransitioned`・`ChildTaskCreated`・`worker_progress` で replay も画面も足りる。

## 試験

- `crates/task-dispatch/src/dispatcher/tests/blocked_infra_retry.rs`（`blocked_infra_`）: 子を直接 rereview・reopen すると unit が `running`、done で
  unit も done・親が進む（直す前の commit で落ちる）。人のやり直しの 2 つの形、やり直した子がまた基盤の失敗なら自動で続けず `blocked(infra)` と
  通知 1 件、replay の不一致なし。
- `crates/task-api/tests/unit_retry.rs`: HTTP の 200・404・409（二重・状態の変化・gate・replan・決定の待ち）・認可・`human_epoch`。
- `web/features/tasks/unit-retry.test.tsx`: `blocked(infra)` の unit にだけ操作が出る。押すと API を呼び、成功と断りを見せる。

## 本番への移行

config・DB・systemd・migration の変更は無い。昇格の時点で `blocked(infra)` の unit にもそのまま効く（既に人が子を rereview・reopen した unit は
最初の tick で追う）。確かめ方は進捗 `agent-docs/progress/2026-12-16-blocked-infra-unit-retry.md`。
