---
title: blocked(infra) の unit をやり直す入口（API と画面）を作り、子の rereview・reopen に unit を追わせる
tasks: [01M9Y6XH2C7YX7H21SGWJB8DQY]
status: done
updated: 2026-12-16
---
# blocked(infra) の unit をやり直す入口（API と画面）を作り、子の rereview・reopen に unit を追わせる

完了日: 2026-12-16

task 01M9XHZM5SNRHHR5EEKJDF533M（ADR 2026-12-15-reviewer-not-judged-no-worker-rerun）の進捗の提案 2 を実装した。

## 結論
- 人は `POST /api/v1/tasks/{id}/work-units/{wu_id}/retry`（管理系）か、task 詳細の「実行と routing」の「この unit をやり直す」で、
  `blocked(infra)` の unit をやり直せる。unit は `running` に戻る。子が reviewer に判定されずに終わっていれば同じ子の判定だけ
  （worker run なし）、それ以外は自動の作り直しと同じ組み立てで、同じ unit から新しい子を 1 つ作る。
- 子 task を直接 rereview・reopen すると、unit は次の tick で `running` に戻り（reason `child_resumed`）、子が done になれば unit も done に
  なって親が進む。
- 二重の要求、見た後に変わった状態、人の gate・計画の作り直し・答えの無い決定を待つ間は、409 `invalid_transition`（`detail` に日本語の理由）で
  断り、何も書かない（子・event・`human_epoch` は増えない）。
- 設計は ADR [2026-12-16-blocked-infra-unit-retry](../adr/2026-12-16-blocked-infra-unit-retry.md)（D1〜D5）。`blocked(infra)` にする条件と、
  A の提案 1・3・4 には触れていない。

## 直す前の再現（repro の commit の HEAD で実行）
- `cargo nextest run -p task-dispatch --lib -E 'test(blocked_infra_)' --no-fail-fast` → 2 件とも FAIL。
  - `blocked_infra_unit_follows_a_direct_rereview_of_the_child`: 子を直接 rereview した後も unit が `left: Blocked`・`right: Running`。
  - `blocked_infra_unit_follows_a_direct_reopen_of_the_child`: 子は done なのに unit が `left: Blocked`・`right: Done`。unit の理由は
    `["child_created","child_infra_retry","child_infra_failed"]` のままで、親は進まない。
- fix の commit では 2 件とも pass（下の試験）。確かめ直す手順: repro の commit を `git worktree add --detach <一時の場所> <repro の commit>` で
  開き、上の command を実行する。

## 決めたこと（ADR の要点）
- D1（API の形と認可）: path は `/tasks/{id}/work-units/{wu_id}/retry`（`{id}` は計画を持つ親、`{wu_id}` は `ExecutionWorkUnitView.id`）。本文は
  省略可の `UnitRetryBody { expected_child_task_id? }`、応答は `UnitRetryResult { task_id, work_unit_id, unit_key, action, child_task_id,
  previous_child_task_id }`。`action` は server が子の events から決める（`rereview` / `recreate`）。認可は rereview・reopen と同じ管理系
  （`require_admin`）。人の要求は `human_epoch` を同じ transaction で 1 増やす。CoS の操作には入れず、registry の EXCLUDED に `human_only` で
  登録した（CoS は子の rereview・reopen を使えて、unit は D4 で追う）。
- D2（中身）: A の規則にそろえる。判定されなかった子（`reviewer infra failure ×` または供給側の上限）で rereview できるなら同じ子を
  `reviewing`、それ以外は `unit_retry::recreated_child`（自動の作り直しと共有。attempt + 1・同じ基点・回答済みの決定）で新しい子。書き込みは
  1 つの `write_tx` で、親が非終端・子が今も `failed`・unit の行が読んだ行と同じ、を確かめてから書く。
- D3（人の gate・replan）: 計画の承認・途中確認・段階の人の review（`wait::human_gate_waits`）、planner 待ち・実行中、unit の決定待ち
  （`decision::hold::is_held`）の間は 409。予約はしない。
- D4（子への追従）: `reconcile_tree_units` は unit を読むときに `tree_child_infra::following_units` を通し、子が `failed` でなくなった
  `blocked(infra)` の unit を `running` に戻してから、今の写し（done・cancelled の経路は 1 つのまま）に渡す。
- D5（自動の上限）: 人のやり直しは自動の上限に数えない。この版で一度 `blocked(infra)` になった unit の子の基盤の失敗は自動でやり直さず、
  すぐ `blocked(infra)` に戻して障害通知を 1 件出す。通知の key は 2 回目から `tree-infra:<unit>:<子>:<n>`（同じ key は捨てられるため）。
- 撤去: `recreate_or_block` の中の子の組み立て（`recreated_child` に移した）と、通知の「再試行は人の操作で（ADR-0079 D9）」の文。通知は
  「原因を直したら、親の task の画面の「この unit をやり直す」で再開してください（子 task を直接 rereview・reopen しても戻ります）。」になった。

## 振る舞いの前後

| 場合 | 前 | 後 |
|---|---|---|
| `blocked(infra)` の unit を人がやり直したい | 入口が無い（replan だけ） | API と画面のボタン。unit は `running`（`child_infra_manual_retry`） |
| やり直す子が reviewer に判定されずに終わっていた | — | 同じ子が `reviewing`、worker run なし、子は増えない |
| それ以外の失敗 | — | 同じ unit から新しい子 1 つ（attempt + 1）。元の子と branch は残る |
| 子を直接 rereview・reopen した | unit は `blocked(infra)` のまま、子が done でも親は進まない | unit は `running`（`child_resumed`）、子の done で unit done、親が進む |
| 止まった後の子がまた基盤の失敗で終わる | （止まった後に動く経路が無かった） | 自動で続けず `blocked(infra)`、障害通知 1 件（key に回数） |
| 二重の要求・古い子を見たままの要求・同時の 2 要求 | — | 後のものは 409、子は 1 つしか増えない |
| gate・planner・決定の待ちの間 | — | 409（`detail` に先にすること） |
| 画面の 409 | 一般の文だけ | 一般の文に続けて「理由: <detail>」（`ActionResult.problem` を 409 でも残す） |

## 変更（基準は `git merge-base HEAD main`）
- `blocked-infra-unit-retry adr: blocked(infra) の unit を人がやり直す API の形と認可・自動の上限との関係・人の gate と replan の間の扱いと、子の rereview・reopen への追従を決める`
- `blocked-infra-unit-retry repro: blocked(infra) の unit の子を人が直接 rereview・reopen すると unit が子を追い、子の done で親が進むことを確かめる試験（直す前は unit が blocked のまま残り 2 件とも落ちる）`
- `blocked-infra-unit-retry fix: blocked(infra) の unit を人がやり直す API と task 詳細の操作を足し、子の直接の rereview・reopen に unit を追わせる。一度止まった unit は自動でやり直さず、止まるたびに障害通知を出す`
  - `task_ops::unit_retry`（新しい module）: `retry_blocked_unit`・`recreated_child`・`resume_unit_tx`・`is_blocked_infra`。`OpsError::WorkUnitNotFound`
    （404 `work_unit_not_found`）と `OpsError::WorkUnitNotRetryable`（409 `invalid_transition`、`trigger: work_unit_retry`）。
  - `task_core::store::tree_child_create_tx`: `SqliteStore::tree_child_create` の本体を transaction の中で呼べる関数に分けた（method は増やさない。
    `created_by` を受け、人のやり直しの子は `Created.created_by` に人の主体が残る）。
  - `task_dispatch::tree_child_infra`: `following_units`（D4）、`settle` の D5、通知の文と key。`reconcile_tree_units` は `following_units` を呼ぶ
    （行数は同じ）。
  - `task_api::execution::post_unit_retry`、`problem.rs` の写像、CoS の EXCLUDED、`schema.rs`（`PlanOperationsSchema` に計画の人の操作の型を
    まとめて flatten。`ApiV1Schema` の field の数は増やさない）。
  - web: `web/features/tasks/unit-retry.tsx`（`BlockedUnitRetry`）を `execution-panel.tsx` に置いた。`use-action-result.tsx` は 409 の本文を
    `problem` に残す（一般の文は変えない）。
  - 文書: `docs/api/v1/api.md`（エンドポイント 249、§3.126.24、code `work_unit_not_found`、`OpsError` の写像、改訂の記録）、
    `docs/api/v1/api-v1.schema.json`・`web/api/generated/{schema.json,types.ts}` の再生成、`docs/architecture-map.md` の木の子の行、
    ADR 2026-10-09（EXCLUDED の 2 つの表）と ADR 2026-11-04（`human_epoch` の表）に 1 行ずつ。
- `blocked-infra-unit-retry record: 進捗と提出時の HEAD の検査の結果を書く`

## 試験
- task-dispatch `crates/task-dispatch/src/dispatcher/tests/blocked_infra_retry.rs`（5 件。偽の adapter は実時間の sleep を使わず、tick の間の待ちは
  `start_paused` の仮想の時計）:
  - `blocked_infra_unit_follows_a_direct_rereview_of_the_child` / `…_direct_reopen_of_the_child`: 子を直接 rereview・reopen すると unit が
    `running`、子 done で unit done・親が進む（直す前は落ちる。上の再現）。
  - `blocked_infra_retry_rereviews_the_child_the_reviewer_could_not_judge`: 判定されなかった子のやり直しは同じ子の判定だけ（子は reviewing、
    worker run は 1 のまま、子は増えない）。基盤が直っていなければ自動で続けずに止まり、同じ子でも障害通知がもう 1 件出る。直ってからのやり直しで木が終わる。
  - `blocked_infra_retry_recreates_one_child_from_the_same_unit`: 新しい子を 1 つだけ作る（attempt + 1・同じ基点）。二重の要求と、前の子を
    見たままの要求は断り、子は増えない。新しい子がまた基盤の失敗なら自動で作り直さない。
  - `blocked_infra_retry_does_not_chain_into_an_automatic_rereview`: 人のやり直しの子が初めて判定されずに終わったときも自動で続けずに止まる。
- task-api `crates/task-api/tests/unit_retry.rs`（7 件。store と HTTP だけ）: `unit_retry_rereviews_the_child_that_was_not_judged`、
  `unit_retry_recreates_one_child_and_a_second_request_adds_none`、`unit_retry_concurrent_requests_make_one_child`（同時の 2 要求は 200 と 409、
  子は 1 つ）、`unit_retry_refuses_a_changed_state`（expected 違い・子が直接 rereview された・親が終端・blocked でない unit）、
  `unit_retry_waits_for_gates_replans_and_decisions`（途中確認・replan 待ち・決定待ち）、`unit_retry_checks_the_path_the_body_and_the_caller`
  （404 ×3・未知の欄・401・CoS の操作では断られる）、`unit_retry_counts_only_a_human_in_the_same_transaction`（人は `human_epoch` + 1、operator は
  数えない、`project_wakes` の書き込みが失敗すればやり直しも残らない）。各試験の後の replay は不一致なし。
- web `web/features/tasks/unit-retry.test.tsx`（5 件。fixture は `web/features/tasks/fixtures/unit-retry*`、Chromium）: `blocked(infra)` の kind
  task の unit にだけ操作が出る（決定待ち・実行中・done・葉は出ない）。押すと確認が出て、確認するまで API を呼ばない。確認すると
  `POST /api/tasks/T%201/work-units/WU%2F1/retry` に `{expected_child_task_id}` を送り、`rereview` / `recreate` の成功の文と子への link を、unit が
  `running` に戻ってボタンが消えた後も見せる。409 は一般の文と「理由: <detail>」を見せ、状態を読み直す。360px と 1440px で axe の serious 以上が
  0、ボタンの高さ 44px 以上。
- 実行（fix の commit の HEAD）: `cargo nextest run -p task-dispatch --lib -E 'test(blocked_infra_) | test(reviewer_not_judged) | test(tree_replan)'`
  → 21 passed。`cargo nextest run -p task-api --test unit_retry` → 7 passed。
  `cargo nextest run -p task-core -p task-ops -p task-dispatch -p task-api -E 'test(tree) | test(unit_retry) | test(blocked_infra) | test(reviewer_not_judged) | test(child_infra) | test(schema) | test(cos_op) | test(exclude)'`
  → 438 passed。`vitest run features/tasks/unit-retry.test.tsx` → 5 passed。

## 証拠（基準は `git merge-base HEAD main`）
- `bash scripts/dev/test-affected.sh` → exit 0（44 分。main の cos-skill-rereview-answer と trusted-login-reply-wait の commit を rebase で取り込む前の HEAD で
  実行。取り込んだ commit とこの branch が変えた file は重ならない）。対象は task-core とその逆依存の crate（celeris・celeris-campaign・celeris-credentiald・
  celeris-mcp・celeris-script・celerisctl・e2e・llm-proxy・routing-eval・task-api・task-core・task-dispatch・task-ops・task-worker）と web の
  型検査（tsc -b）・unit・test-ts-verify。nextest 9287 passed・35 skipped、web の vitest 109 files・782 tests passed、`node --test server/*.test.mjs`
  110 pass・0 fail、doc test 失敗なし、script bundle の SKIP 0 件、repo-health verdict=pass（new 0・worsened 0）、repo_health_gate all checks passed。
- 以下は提出時の HEAD（main の取り込みの後）で実行:
  - `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
  - `cargo fmt --all -- --check` → exit 0。
  - `node web/scripts/gen-types.mjs --check` → exit 0（差分ゼロ）。`node web/scripts/check-boundaries.mjs` → exit 0。
    `cargo nextest run -p task-api --lib -E 'test(committed_schema)'` → 1 passed（docs/api/v1/api-v1.schema.json が生成と一致）。
  - `cargo nextest run -p task-dispatch -p task-api -p task-worker -E 'test(blocked_infra_) | test(reviewer_not_judged) | test(tree_replan) | binary(unit_retry) | test(standing) | test(cos_op)'`
    → 106 passed（cos-skill-rereview-answer の取り込みの後。task-worker の standing を含む）。trusted-login-reply-wait の取り込みの後に
    `cargo nextest run -p task-dispatch -p task-api -E 'test(blocked_infra_) | binary(unit_retry) | test(committed_schema)'` → 13 passed。`vitest run features/tasks/unit-retry.test.tsx` → 5 passed。
  - `sh scripts/dev/progress-index.sh --check` → ok。
- この run では、test-affected の全体を main の取り込みの後に再実行していない（期限内に 44 分を取れなかった）。その後、celeris の review の検査が
  record の commit の HEAD で `bash scripts/dev/test-affected.sh` を実行し、exit 0 だった。

## release gate の差し戻し（2026-12-16）

結論: 落ちた試験は無い。release の準備が 7200 秒の上限で切られた。この task の code は変えていない。

原因:
- `prepare.sh` は `release.sh` の全体に `timeout 7200` を掛ける。この 7200 秒には、`test-parallel.sh` が host の検査の枠（2 本）を待つ時間も入る。
- この gate は 06:59:17Z に枠を待ち始め、08:46 頃に枠を取った（約 1 時間 47 分の待ち）。試験の build に 3 分 49 秒かかり、nextest（9344 件）は
  08:50:20Z に始まった。08:55:57Z に開始から 7200 秒になり、`timeout` が止めた。それまでの log に FAIL・SLOW の行は無い。`cargo-test` 段の exit の行も無い。
- 枠には順番が無い。gate より後に待ち始めた review の検査（07:22・07:29・07:47・07:54Z）が、gate より先に枠を取った。待つ側は
  どちらも 10 秒ごとに空きを見るだけで、先に待った順には渡らない。
- 同じ時間帯に `repair-finish-git-limit` の release の準備も、この gate の `.lock-release` を 1800 秒待って exit 75（busy）で終わった。

したこと:
- task branch を main に fast-forward した（`repair-finish-git-limit fix: release gate の差し戻し…` など 3 件。前の gate で落ちた §22 の試験の直しを含む）。
- この節と提案 4 を足した（commit `blocked-infra-unit-retry record: release gate の差し戻しの原因（枠の待ちで 7200 秒の上限に達した）と提出時の HEAD の検査を進捗に書く`）。
- `prepare.sh` は直していない。`selfdeploy` は高 risk の path で、この task の範囲の外にある。準備を走らせるのは昇格済みの release の
  `current/scripts/prepare.sh` なので、ここで直しても次の準備には効かない。

提出時の HEAD の検査（main の取り込みの後）:
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `cargo nextest run -p task-dispatch -p task-api -p task-ops -p task-core --no-fail-fast -E 'test(blocked_infra_) | binary(unit_retry) | test(committed_schema) | test(matches_committed) | test(reviewer_not_judged) | test(tree_replan) | test(child_infra) | test(tick_git_stall_repair_finish) | test(tick_git_stall_wu_prepare) | test(exclude)'`
  → exit 0、80 passed。
- web: `tsc -b`・`node scripts/gen-types.mjs --check`（差分ゼロ）・`node scripts/check-boundaries.mjs`・`vite build`・`node scripts/check-secrets.mjs` → すべて
  exit 0。`vitest run features/tasks/unit-retry.test.tsx` → 5 passed。`biome check` はこの task が変えた file で指摘なし。
- `bash scripts/dev/test-affected.sh` → exit 0（main との差分が進捗だけなので repo-health だけが走り、verdict=pass・new 0・worsened 0。試験の対象は無い）。
- `sh scripts/dev/progress-index.sh --check` → ok。

残る危険: 次の gate も、枠が長く埋まれば同じ理由で切られうる。切られたら、枠が空いてから release の準備をやり直す（code の直しは要らない）。
web の e2e は release gate だけで走るので、この task の変更ではまだ一度も走っていない。

## 本番への移行

config・DB（migration）・systemd の変更は無い。新しい event の種類も無い（`WorkUnitTransitioned.reason` に `child_infra_manual_retry` と
`child_resumed` が増えるだけ）。昇格の時点の `blocked(infra)` の unit にもそのまま効き、既に人が子を rereview・reopen した unit は最初の tick で
`running` に戻る（その子が done なら同じ tick で done）。

昇格の後に人が確かめる手順:
1. 今 `blocked(infra)` の unit があるかを読む（DB は `mode=ro`）:
   `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT task_id, key, child_task_id FROM work_units WHERE kind='task' AND status='blocked' AND blocked_reason='infra';"`
2. 行があれば、web の `/tasks/<task_id>` の「実行と routing」に「基盤の失敗で止まった unit」の欄と「この unit をやり直す」が出る（他の unit には出ない）。
   原因が直っていれば押し、確認の画面で「<key> をやり直す」を押す。成功の文（「同じ子タスクの判定だけをやり直しています。」か「同じ unit から新しい
   子タスクを作りました。」）と「やり直した子タスクを開く」が出て、unit は実行中に戻る。
3. 親の task の timeline に「human:<名前> が unit <key> をやり直しました: …」の `worker_progress` が 1 件、unit の遷移 `blocked → running`
   （`child_infra_manual_retry`）が 1 件ある。
4. 止まった unit の子を直接 rereview・reopen した場合は、次の tick で unit の遷移 `blocked → running`（`child_resumed`）と「…直接やり直されたので、
   unit <key> は blocked(infra) から戻り…」の `worker_progress` が出る。
5. 行が無ければ 2〜4 は次に `blocked(infra)` が出たときに確かめる。障害通知の本文が「…親の task の画面の「この unit をやり直す」で再開してください…」に
   なっていることも見る。

## 未解決
- CoS はこの操作を使えない（EXCLUDED `human_only`）。子の rereview・reopen は使え、unit は追う。下の提案 1。
- 子が 1 つの tick の間に reopen され、また基盤の失敗で `failed` に戻ると、unit は `blocked(infra)` のままで新しい通知も出ない（tick の間隔より短い
  run の失敗だけ。実害は見込まないが未確認）。
- 画面の e2e（`web/e2e/parity`）は足していない。web の unit 試験（Chromium の fixture）で示した。e2e は release gate だけで走る。

## 提案
- 提案 1: CoS の run が `/cos/operations` でこの操作を使えるようにするか決める。使えるようにするなら、registry の ALLOWED への移動・cos-operator の
  skill の手順・`policy_version` の更新が要る（ADR 2026-10-09 D2/D3）。受信箱の障害通知に CoS が答える経路ができる。
- 提案 2: `celerisctl` に同じ操作の command（例: `celerisctl task unit-retry <task> <unit>`）を足す。今は API と画面だけ。
- 提案 3: task 一覧の待ちの理由「WU 停止中」（`units_blocked`、reason `infra`）の「詳細」の link を `#task-tree` から `#execution-panel` に向ける。
  やり直しの操作はその区画にある。
- 提案 4（release gate の差し戻しから）: `prepare.sh` の 7200 秒に host の検査の枠の待ちを数えない。ADR 2026-11-12-host-check-slots は「枠の待ちは
  timeout に数えない」と決めたが、release の準備だけがそうなっていない。案は 2 つある。(1) 枠を取ってから時間を数える。(2) 枠に順番（先に待った検査が
  先に取る）を付ける。どちらも `scripts/selfdeploy/` か `check_slots`（Rust と shell の両方）を変えるので、別の task で設計 review を通す。
  効くのは、その release を昇格した後の準備から。
