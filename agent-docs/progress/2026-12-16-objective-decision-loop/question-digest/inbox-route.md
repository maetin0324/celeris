---
title: objective-decision-loop question-digest inbox-route — 受信箱の各件の route・urgency・digest_at と、API から webhook までの通しの試験
tasks: [01MA25NM00C177S2SR8VG1MKR4]
status: done
updated: 2026-12-17
---
# question-digest / inbox-route: 受信箱の各件に route・urgency・digest_at を出し、API から送信までを通しで確かめる

完了日: 2026-12-17。基準は `$CELERIS_WU_BASE`（段 impl の統合後）。ADR `2026-12-16-objective-decision-loop` の D5・付記 A12-6 を実装した。

## 結論

- `GET /api/v1/inbox/items` と `GET /api/v1/inbox/items/{id}` の各件（API の型 `InboxItem`）が `route`・`urgency`・`digest_at` を必ず持つ（値が無ければ null）。
  - `route` は `cos_notification_routes.route`（`escalation` | `fallback` | `operator`）。件の今の版（`(kind, id, created_at)`、dispatcher の取り込みと同じ鍵）に経路の行が無ければ null。
  - `urgency` はその件の outbox の行に `task_core::notify::urgency_of` を当てた値。行が無ければ null（未判定・`operator`）。
  - `digest_at` は `daily` で未送信の行に `task_core::notify::next_digest_at` を `[notify] digest_schedule` で当てた時刻（RFC 3339）。`immediate`・送信済み・行なしは null。
- 宛先は `EscalationPacket.to`（`Addressee`）が resolve で書いた経路の行を読むだけで、API に別の宛先の判定は足していない。`task_ops::human_inbox` の判定も変えていない。
- 通しの試験で次を確かめた。resolve API で `to = human` の daily 2 件と immediate 1 件、`to = operator` 1 件を escalate した。immediate だけが次の tick で届き、daily の 2 件は集約の時刻の後に 1 通で届き、次の集約では何も届かない。operator の件は outbox の行を作らず、受信箱では `route = operator` で出る。
- packet の WU が `human_packet.rs` に置いた一時の写し（`Urgency`・`immediate_allowed`・`IMMEDIATE_SOURCE_KINDS`・`IMMEDIATE_WINDOW`・`is_objective_key` とその unit 試験 2 件）を消した。今は `task_core::notify::{Urgency, immediate_allowed}` と `task_core::objective_decisions::is_objective_key`（`pub` にした）を使う。
- `docs/api/v1`（schema・`api.md` §3.130 と改訂の行・`inbox-notifications.md`）を直し、`web/api/generated` を `node web/scripts/gen-types.mjs` で作り直した。生成物には packet の WU が足した `EscalationPacket` の 5 欄・`EscalationOption.consequence`・`OnNoAnswer`・`Urgency` も入っている。新しい欄は省略できる欄なので、web の fixture は直さなくても型検査が通った。

## commit（件名）

1. `inbox-route repro: GET /api/v1/inbox/items の各件に route・urgency・digest_at が無く、API から webhook までの通しで operator の件が route = operator で見えないことを確かめる decision_loop_question_ の試験（直す前の code で落ちる）`
2. `inbox-route fix: GET /api/v1/inbox/items の各件に route・urgency・digest_at を出す（cos_notification_routes の経路と task_core::notify の urgency_of・next_digest_at を読むだけ）。human_packet.rs の一時の写しを消して task_core の Urgency・immediate_allowed・is_objective_key を使い、docs/api/v1 と web/api/generated を作り直す`
3. `inbox-route fix（責務の大きさ）: [notify] の 3 欄（secret_id・web_base_url・digest_schedule）を ApiSettings.notify と Inner.notify の 1 欄にまとめ、size.responsibility-growth（型の field の数）を base より増やさない`
4. この記録の commit

## 実装前 brief

1. 根本原因: 受信箱の API は、CoS がその件を人（Discord）と外部の運用者のどちらに回したかを出していなかった。外部の運用者の台本は受信箱の新しい件を全て拾うので、CoS が人に送った件も運用者から人に届きうる（`path-table.md` の「外部の運用者への二重転送」）。
2. 責務 owner: 経路の読み出しは `task_core::notify`（outbox と経路の行の store。範囲の check が `crates/task-core/src/notify` を許す）。API の形は `task_api::inbox_route`（新しい module）と `inbox_notifications` の handler。
3. 既存の再利用先: `cos_notification_routes`（migration 0124）、`task_core::notify::{urgency_of, next_digest_at, Urgency}`（digest-core）、`[notify] digest_schedule`（digest-core）、通しの試験の部品 `support/notifier.rs`・`support/webhook.rs`・`cos_chat_triage_scenarios::{question_task, view, config}`、API の起動は `releases_api.rs` と同じ `celeris::api_settings` → `ApiState::new` → `serve_with_listener`。
4. 選択肢: (a) A12-6 のとおり `task_ops::human_inbox::InboxItem` に欄を足す。(b) task-api に `InboxItemView`（`InboxItem` を `#[serde(flatten)]` で包む）を置く。(b) を採った。`task_ops` はこの WU の範囲の check の外で、A12-6 も「`human_inbox()` の純関数の部分は変えない」としている。API の型名は `#[schemars(rename = "InboxItem")]` で保ち、web の生成型の名前を変えない。集約の時刻の式は `ApiSettings.notify.digest_schedule`（文字列）で渡し、`ApiState::new` が読む（読めなければ `ApiError::DigestSchedule`。`celeris::api_settings` は `Result` を返さないので、式を読む場所を `ApiState::new` に置いた。毎日発火するかの検査は celeris の config の読み込みが済ませる）。
5. 新しい状態・分岐・fallback・port: 状態は無し（DB は読むだけで、表と列は足していない）。`ApiError::DigestSchedule`（起動時の誤り）と型 `NotifySettings`・`NotifyState` を足した。fallback と切替の flag は無し。
6. 撤去対象: `human_packet.rs` の一時の写し（上記）とその unit 試験 2 件。同じ契約は `task_core::notify` の `decision_loop_question_immediate_allowed_by_kind_or_deadline` と `objective_decisions/tests.rs` の `decision_loop_objective_store_checks_the_objective_key_shape` が確かめる。`ApiSettings`・`Inner` の `notify_secret_id`・`notify_web_base_url` は `notify` の 1 欄に置き換えた。
7. 不変条件: (i) 受信箱の各件が 3 欄を持ち、値は経路の行と outbox の行から導く（`decision_loop_question_inbox_route_fields`）。(ii) operator の件は outbox の行を作らない（同じ試験と通しの試験）。(iii) 同じ件が 2 回届かず、daily は 1 通にまとまり、immediate だけが先に届く（`decision_loop_question_end_to_end_daily_immediate_operator`）。

## 足した試験と、既存の試験では見えない理由

- `crates/task-api/tests/cos_delivery_suite_b/decision_loop_question.rs::decision_loop_question_inbox_route_fields`: daily・immediate・operator・未判定の 4 件を、dispatcher と同じ鍵で取り込む。`/inbox/items` の全件が 3 欄を持つこと、daily の `digest_at` が outbox の行の `created_at` からの `next_digest_at` と一致すること、immediate と operator と未判定では null になることを確かめる。operator の件には経路の行があり `notification_id` が無いこと、`/inbox/items/{id}` も同じ欄を返すことも確かめる。直す前の API はこの 3 欄を出さず、既存の試験はこの欄を見ていなかった。
- `crates/celeris/tests/cos_delivery_suite/decision_loop_question_inbox_route.rs::decision_loop_question_end_to_end_daily_immediate_operator`: 本番と同じ `celeris::api_settings` で組んだ API を 127.0.0.1 で動かし、resolve API で 4 件を escalate する。notifier の 1 tick（`support/notifier.rs`）を偽 webhook（127.0.0.1）に向け、時計は引数で注入する。digest-send の試験は outbox の行を直に作るので、resolve API → outbox → 送信 → 受信箱の `route` までを 1 本で通す試験は無かった。

## repro と fix の結果

- repro（commit 1 の時点の code）: `cargo nextest run -p task-api -p celeris --test cos_delivery_suite_b --test cos_delivery_suite -E 'test(/decision_loop_question_inbox_route_fields|decision_loop_question_end_to_end/)' --no-fail-fast`
  → exit 100、`2 tests run: 0 passed, 2 failed, 146 skipped`。
  - `decision_loop_question_inbox_route_fields`: `decision_loop_question.rs:485` で `d-route-daily: route missing in {…}` になった。
  - `decision_loop_question_end_to_end_daily_immediate_operator`: `decision_loop_question_inbox_route.rs:313` で `left: Null, right: "operator"` になった。
- fix（commit 2・3 の後）: 同じ command → exit 0、`2 tests run: 2 passed, 146 skipped`。
- 範囲を広げた確認: `cargo nextest run -p task-api -p celeris -p task-core -E 'test(/decision_loop_question|committed_schema_matches_generated|schema_uses_defs/)' --no-fail-fast` → exit 0、`30 tests run: 30 passed, 3472 skipped`。

## 検査（提出時の HEAD で実行）

- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cd web && pnpm run typecheck`（`tsc -b`）→ exit 0。
- `node web/scripts/gen-types.mjs` を流し直しても `git status --porcelain -- web/api/generated` に差分は無い（commit した生成物は schema と一致する）。
- `bash scripts/dev/test-affected.sh` → exit 0（19 分 12 秒、load 約 20）。結果は次のとおり。
  - repo-health: `verdict=pass`、fail_grade 0。
  - nextest: `9391 tests run: 9391 passed (11 slow), 35 skipped`。
  - web: typecheck が通り、unit は `Test Files 108 passed`・`Tests 777 passed`。
  - ts-verify: 全段 ok。
  - 1 回目は repo-health の `size.responsibility-growth` で exit 1 だった。原因は `ApiSettings` が 41 欄（閾値 40）、`Inner` が 48 欄になったこと。commit 3 で `[notify]` の 3 欄を 1 欄にまとめ、`ApiSettings` を 39 欄、`Inner` を 46 欄（base の 47 より 1 少ない）にした。
- 範囲 check: `sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path は `crates/celeris/src/daemon/api.rs`・`crates/celeris/tests/cos_delivery_suite/`・`crates/task-api/`・`crates/task-core/src/notify.rs`・`crates/task-core/src/objective_decisions.rs`・`docs/api/v1/`・`web/api/generated/` と、この記録だけ。

## ADR A12 の文と違う点（ADR の本文はこの WU の範囲の外。unit record が直す）

1. A12-6 は欄を `task_ops::human_inbox::InboxItem` に足すと書いた。実装では、task-api の `inbox_route::InboxItemView`（`InboxItem` を flatten で包み、schema の型名は `InboxItem`）に足した。`task_ops` は範囲の外で、`human_inbox()` も変えない。API と生成型の形は A12-6 と同じ。
2. A12-6 は store の関数を `task_core::chat::triage` の `cos_notification_routes_for` に置くと書いた。実装は `task_core::notify` の `SqliteStore::notification_routes_of`（戻り値は `NotificationRoute`）。`chat/triage.rs` は範囲の外。
3. A12-6 は `handlers.rs:61` の `inbox`（旧来の `GET /inbox`、応答 `task_ops::inbox::Inbox`）を挙げた。この応答の件の型（承認・質問・下書きなど）は triage の取り込みの鍵（`human_inbox` の `InboxItem.id`）を持たない。そのため、欄は後継の `GET /inbox/items`・`/inbox/items/{id}` に出した。旧来の `GET /inbox` は `Link: …; rel="successor-version"` で後継を示している。外部の運用者の台本は後継を読む（下の手順）。
4. A12-6 は `ApiState` に `notify_digest_schedule` の 1 欄を渡すと書いた。実装は `ApiSettings.notify: NotifySettings { secret_id, web_base_url, digest_schedule }` の 1 欄（理由は上の検査の 1 回目）。

## 本番への移行

- config の欄は足していない・消していない（`[notify] digest_schedule` は digest-core が足した欄で、既定は `"0 0 * * *"`）。本番 config の書き換えは要らない。
- DB の migration は無い。

## 運用者の作業（Celeris の外、本番 host。D8）

外部の運用者の台本（本番 host の `~/.local/celeris/inbox_watch_6h.sh` と `inbox_diff.py`）を、release の昇格の前に次の手順へ変える。台本が今も動いているかは未確認。

1. 読む API を `GET /api/v1/inbox` から `GET /api/v1/inbox/items` に変える（各件の `id`・`kind`・`created_at`・`route`・`urgency`・`digest_at` を読む）。
2. 拾う件を `route == "operator"` の件（CoS が外部の運用者に回した件。Discord には送られない）だけに限る。`route` が null の件は
   拾わない（repair-1 で変えた。ADR 付記 A12-10。daemon の fallback の時計は `created_at` より後から数えるので、時間で拾うと人にも届く）。
3. `route` が `"escalation"` または `"fallback"` の件は拾わない（Celeris が Discord で人に届ける。`urgency = daily` の件は `digest_at` に届く）。
4. 確認方法: 昇格の後に `curl -s -H "authorization: Bearer <token>" <base>/api/v1/inbox/items | jq '[.items[] | {id, route, urgency, digest_at}]'` を見る。全件に 3 つの鍵があり、台本が拾った件が手順 2 の件だけであることを確かめる。

## 未解決事項

- ADR A12-6 の本文（上の「違う点」1〜4）を実装に合わせて直すのは unit record の仕事。
- 旧来の `GET /api/v1/inbox`（後継あり）を消すかどうかは、この WU では決めていない。

## 提案

なし
