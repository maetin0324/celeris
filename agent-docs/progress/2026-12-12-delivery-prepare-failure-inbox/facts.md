---
title: "WU facts: 配送の差し戻しの分岐と受信箱の既存の口（2 回目以降の release 準備の失敗の届け先を決める材料）"
tasks: [01M9P4WQ5NJXGCDVV1GQE9FHFH]
unit: facts
status: done
updated: 2026-12-12
---
# WU facts: 配送の差し戻しの分岐と受信箱の既存の口

コードは変えていない。行番号は main の祖先 a2f281a5（この WU の base の HEAD）の file に当てたもの。
本番の DB は `sqlite3 'file:/local/celeris/data/db/celeris.sqlite3?mode=ro'` で読んだだけで、DB・config・release の dir には書いていない。

## 結論（先に）

- dagbench（01M9MMY3CPBA17GV9VNYGEXJ36）の 2 回目と replay 1（01M9MYR72RHTQ1G7PB47G7BBNR）の差は「その task に system の `[delivery-repair]` comment が既にあったか」だけ。どちらも gate の失敗は分類（`classify_delivery_failure`）に掛からず、`[delivery-repair]` の有無の分岐に落ちた。
  - replay 1 の release fa77e79ed776 は、その task で最初の配送の失敗だった → `[delivery-repair]` comment と `Trigger::Reopen`（`crates/celeris/src/delivery.rs:935-949`）。
  - dagbench の release f8d2f6693252 は、16:22Z の 1 回目（exit 75）で comment を使った後の 2 回目 → Reopen の分岐を飛ばし、部署 node（operations）への message と `d.notification` だけ（`crates/celeris/src/delivery.rs:951-982`）。受信箱・CoS の一次対応には何も積まれない。
- 既存の試験 `other_gate_failure_keeps_legacy_reopen_once`（`crates/celeris/src/delivery/tests.rs:262`）が、2 回目は部署への message 1 件だけで CoS には何も無いことを固定している。

## (a) `advance` の `State::Ready | State::Blocked` の分岐（`crates/celeris/src/delivery.rs`）

呼び出し元: `tick_with` が毎 tick `store.delivery_list()` の全行を回し（`delivery.rs:220`）、木の子を飛ばし、repo の `auto_integrates` が真の task だけ `advance` を呼ぶ（`delivery.rs:230`）。`advance` は `delivery.rs:611` から。

Blocked の作られ方（この task の対象の 2 つ）:
- 準備の結果: `State::Preparing` で `<deliveries>/<task>/<head>/result.json` を読み、`releases_dir/<release>/` の `verify.json`・`gate.json`・`manifest.json` を見て（`delivery.rs:766-769`）、全部揃えば Ready（`delivery.rs:770-772`）、そうでなければ Blocked・detail「リリース準備に失敗しました。ログ: …」（`delivery.rs:773-778`）。準備の process が死んで result.json も無ければ Blocked「リリース準備が中断しました」（`delivery.rs:781-786`）。

分岐の順（上から見て最初に当たったもので終わる）:
1. notification の早期 return: `old.notification.is_some()` なら何もしない（`delivery.rs:791-793`）。一度 message を出した行は以後この分岐の何も見ない。新しい処理（閉じる条件の判定など）を足すならこれより前に置かないと動かない。
2. repair 後の再検証: 最新の repair WU（`delivery.rs:795-799`）が done で、`[delivery-repair-requeued] <key>` の comment がまだ無い（`delivery.rs:800-807`）、かつ Blocked・`decision == Some(true)`・task done（`delivery.rs:808-813`）なら、base・head を読み直して MergeQueued に戻し（`delivery.rs:814-822`）、`[delivery-repair-requeued] <key>` の system comment を足して return（`delivery.rs:823-839`）。
3. `needs_user`: `old.state == Ready` か detail が `[needs-human]` で始まる（`delivery.rs:841-842`）。真なら届け先は秘書 node（`OrgKind::Secretary`）、偽なら `old.department` の node（`delivery.rs:843-850`）。node が無ければ return（`delivery.rs:851`）。
4. task が終端でないときの return: `!needs_user` で task が終端でなければ何もしない（`delivery.rs:852-859`。worker の再試行が先）。
5. 局所修復（`[delivery-repair]` の定数 `delivery.rs:861`）: `!needs_user`・`decision == Some(true)`・task done（`delivery.rs:862-866`）のとき、`releases_dir/<release>/gate.json` の `failed_step` を読み（`delivery.rs:867-876`）、`classify_delivery_failure`（`delivery.rs:49-64`）に掛ける。分類は Blocked のときだけで（`delivery.rs:54-56`）、detail が `[merge-base] ` で始まれば MergeBase（`delivery.rs:57-59`）、detail が「リリース準備に失敗」で始まり `failed_step == "cargo-fmt-check"` なら Format（`delivery.rs:60-62`）、他は None。
   - MergeBase は先に定型衝突の自動解消（`auto_resolve::attempt`、`delivery.rs:879-895`）。
   - `make_repair`（`delivery.rs:500`）が repair WU を作れれば `[delivery-repair] repair-N class=…` の system comment（`delivery.rs:897-903`）。上限（全体 `max_repairs`・同分類 `max_repairs_per_class`、`delivery.rs:519-523`）に達していれば `auto_resolve::limit_request` で統合依頼を記録（`delivery.rs:904-930`）。分類に当たったらどちらでも return（`delivery.rs:932`）。
6. 一度きりの Reopen: `!needs_user`・`decision == Some(true)`・task done で、system の comment に `[delivery-repair]` で始まるものが 1 件も無い（`delivery.rs:935-944`）なら、`[delivery-repair] 部署内の取り込み・リリース検証で差し戻し。…\n<detail>` の comment と `Trigger::Reopen` を同じ transaction で積み（`delivery.rs:945-948`）、return（`delivery.rs:949`）。notification は立てない。
   - 判定は task の comment 全体を見る（head・release ごとではない）。5 の `[delivery-repair] repair-N …` の comment もこの判定に数える。`[delivery-repair-requeued]` は `]` の位置が違うので数えない。
7. 部署 node への message と notification: message の id は `review_run` の ULID（読めなければ task id）と `0x64656c6976657279` の XOR（`delivery.rs:951-955`）。同じ id の message が node に無ければ「【<label>・自動引き渡し結果】」の message を足し（`delivery.rs:956-976`）、`needs_user` のときだけ `cos_messages_project()` を呼ぶ（`delivery.rs:977-979`）。最後に `d.notification = Some(id)` を保存（`delivery.rs:981-982`）。見出しは Blocked なら「取り込み・リリース準備の確認が必要」（`notice_label`、`delivery.rs:988-996`）。
   - 受信箱の event・`AttentionItem`・CoS の triage 行はここで何も作らない。

gate.json の場所の食い違い（事実。影響の判断は ADR の unit に渡す）:
- 落ちた gate は release の dir を作らず、`.build/<sha12>/gate.json` に書く（`scripts/selfdeploy/release.sh:132`・`release.sh:494-506`、`scripts/selfdeploy/lib.sh:40` の `SD_BUILD_ROOT="$SD_RELEASES/.build"`）。
- 5 の `advance` は `releases_dir/<release>/gate.json` を読む（`delivery.rs:867-872`）。このため本番の gate の失敗では `failed_step` が None になり、`cargo-fmt-check` の失敗でも Format に分類されない（読み取りだけで確かめた。本番で fmt の失敗が起きた記録は未確認）。試験 `technical_failure_is_repaired_once_with_no_cos_review_or_message`（`crates/celeris/src/delivery/tests.rs:294`）は gate.json を `releases_dir/<release>/` に置いている。

## (b) dagbench と replay 1 の条件の違い

### dagbench 01M9MMY3CPBA17GV9VNYGEXJ36

1 回目（head a09778e824db）:
- `/local/celeris/state/releases/.deliveries/01M9MMY3CPBA17GV9VNYGEXJ36/a09778e824db6fb65d09fb2633b89ab2c994cb3f/prepare.log` は 3 行で、16:22:07Z「another release.sh sharing Cargo artifacts is running and did not finish within 1800s (lock: /local/celeris/state/releases/.lock-release)」「exit 75 (EX_TEMPFAIL) = busy, not broken」（文は `scripts/selfdeploy/lib.sh:1155-1156`）。result.json は `{"ok":false}`。gate は走っていない。
- 通った分岐: Preparing → Blocked「リリース準備に失敗」（`delivery.rs:773-778`）→ 次の tick で 5 の分類は None（`releases_dir/a09778e824db/gate.json` が無く `failed_step` None）→ 6 の Reopen（comment がまだ無い）。
- DB: system comment `[delivery-repair] 部署内の取り込み・リリース検証で差し戻し。…` 16:22:18.284Z、event seq 692 `transitioned done→ready reason reopen` 16:22:18.363Z。

2 回目（head f8d2f6693252）:
- `prepare.log` 17:14:25Z「gate failed at step 'cargo-test'; no release directory created」、落ちた試験は `celeris-credentiald::injection_ipc concurrent_first_request_streams_over_the_limit_are_denied_unread`（task の範囲外）。`/local/celeris/state/releases/.build/f8d2f6693252/gate.json` は `{"ok":false,"failed_step":"cargo-test"}`。`/local/celeris/state/releases/f8d2f6693252` は無い。result.json は `{"ok":false}`。
- 通った分岐: Preparing → Blocked「リリース準備に失敗」→ 5 の分類は None（release の dir が無いので `failed_step` None。仮に読めても cargo-test は分類外）→ 6 は 16:22:18Z の `[delivery-repair]` comment があるので飛ばす → 7 で operations の node に message。
- DB: deliveries の行は state `blocked`、release `f8d2f6693252`、`decision: true`、`notification: 01M9NJ9ANGNWT758F6STDKQ039`、`review_run: 01M9NJ9ANGNWT1DH4AMZPNXWGG`。review_run と `0x64656c6976657279` の XOR を計算すると `01M9NJ9ANGNWT758F6STDKQ039` になり、7 の id と一致する。messages の行は node `operations`、17:14:38.009Z、本文「【取り込み・リリース準備の確認が必要・自動引き渡し結果】…」。task は done のまま（event seq 863 `reviewing→done` 16:52:45Z の後に遷移が無い）。`[delivery-repair]` 以外の system comment は無い。
- cos_inbox_items: 17:14Z〜22:05Z に dagbench の task id・「dagbench」を本文に含む行は 0 件。task id を含む行は disk 使用率の notice 3 件（13:18Z・15:26Z・15:38Z）だけ。
- 後の release: `/local/celeris/state/releases/a2f281a5a48b/promoted.json` は `promoted_at: 2026-12-12T22:01:30Z`・`mode: live`・`from: 4aff94b52688`・`actor: external_operator:claude-code-ops-session`、`included.tasks` に 01M9MMY3CPBA17GV9VNYGEXJ36。`git merge-base --is-ancestor f8d2f6693252261c3ff6111b0684a7729be02057 a2f281a5a48b` は exit 0。昇格の後も deliveries の行は blocked のまま（読んだ時点）。

### replay 1 01M9MYR72RHTQ1G7PB47G7BBNR

1 回目（head fa77e79ed776）:
- `prepare.log` 13:16:12Z「gate failed at step 'cargo-test'; no release directory created」、落ちた試験は `celeris-campaign::dagbench_process recovery_notice_continuation_celeris_after_wait`（範囲外）。`.build/fa77e79ed776/gate.json` は `{"ok":false,"failed_step":"cargo-test"}`、`/local/celeris/state/releases/fa77e79ed776` は無い。result.json は `{"ok":false}`。
- 通った分岐: Preparing → Blocked → 5 の分類は None → 6 の Reopen（この task に `[delivery-repair]` comment がまだ無かった）。
- DB: system comment `[delivery-repair] …` 13:16:23.205Z、event seq 285 `transitioned done→ready reason reopen` 13:16:23.285Z。
2 回目（head 4aff94b52688）: result.json `{"ok":true}`、verify ok。deliveries の行は state `ready`、`notification: 01M9ND2CD8XCHG3M4ZWGFFC00K`（review_run `01M9ND2CD8XCHPBDFKHNM96WKA` の XOR と一致）。message は node `cos`（`needs_user` が真の秘書 node）16:30:06Z「【デプロイ準備完了・自動引き渡し結果】…」。

### 差の要約

| | gate の失敗 | 分類（5） | `[delivery-repair]` の comment | 通った分岐 |
|---|---|---|---|---|
| replay 1 fa77e79ed776 | cargo-test | None | 無し | 6 Reopen |
| dagbench a09778e824db | 走らず（exit 75） | None | 無し | 6 Reopen |
| dagbench f8d2f6693252 | cargo-test | None | 有り（16:22:18Z） | 7 部署 message + notification |

未確認:
- daemon の log（tick ごとの分岐の記録）は読んでいない。分岐は comment・event・message・deliveries の行と上の条件の対応から推定した。
- `celerisctl show` などの CLI は使わず、同じ内容を `mode=ro` の sqlite3 で読んだ。

## (c) 既存の口の棚卸し

- `AttentionItem::DeliverySkipped`（`crates/task-ops/src/inbox.rs:237-249`）: `store.latest_event_rows(LatestEventKind::DeliverySkipped)`（task ごとに最新 1 件、`inbox.rs:1200`）から作る。対象は done・案件あり・木の子でない・support でない task（`inbox.rs:1201-1209`）、`skip_needs_attention` が真（`inbox.rs:1218-1220`）、同じ head（head が None なら何でも）の delivery 行がまだ無い（`inbox.rs:1221-1226`）。欄は task・reason・summary・detail・head・at（event の ts）。
  - 元の event `Event::DeliverySkipped { reason, detail, head }` は `task_ops::delivery::record_skip` が (task, reason, head) ごとに高々 1 件積む（`crates/task-ops/src/delivery.rs:415-437`）。`latest_event_rows` の SQL は部分 index（migration 0037）に合わせる（`crates/task-core/src/store/events.rs:11-40`、種類は `LatestEventKind` の DeliverySkipped・DependentsReopened の 2 つ）。
  - 受信箱の id は `delivery_skipped-<task>-<ts_part(at)>`、選択肢は `assign`（note に担当、`PATCH /tasks/{id}`）と `skip`、native は `PATCH /api/v1/tasks/{id}`（`crates/task-ops/src/human_inbox.rs:1199-1227`）。
- `InboxKind`（`crates/task-ops/src/human_inbox.rs:29-67`、`ALL` の 26 件 `human_inbox.rs:70-97`）。`DeliverySkipped`（`human_inbox.rs:46`）と `ReleaseUnpromoted`（`human_inbox.rs:54`）がある。
  - 受信箱で答える（`POST /api/v1/inbox/items/{id}/answer` が既存の endpoint に写す）kind: AcceptanceCheck・DraftAccept・Failed・ReviewResyncHalted・PlanGate・PhaseGate・ProjectPlan・BrowserWait・Unroutable・DependentsReopened・Unintegrated・IntegrationRequest（integrate task へ渡す選択肢のとき）など（`crates/task-api/src/inbox_notifications.rs:202-333`）。
  - 答えない（`native_required("use the linked domain action")` を返す）kind: IntegrationRequest（その他の選択肢）・DeliverySkipped・ClusterLogin・DiskFull・Stalled・ProjectStalled・HumanWaitAging・ReleaseUnpromoted・TaskUnscheduled・ScriptControl・HealthRepeat・CredentialWait（`inbox_notifications.rs:334-347`）。
  - `ReleaseUnpromoted` は停滞の判定から作る（`human_inbox.rs:1779-1885`。`native: None`、選択肢 `promote` 1 件、id は判定の key）。`STAGNATION_KINDS` の 1 つ（`human_inbox.rs:115-121`）。
- CoS の一次対応: `cos_inbox_items`（`crates/task-core/src/cos_inbox.rs:93-108`）は triage の表 `cos_inbox_items` を state で絞って新しい順に読むだけ。表に積むのは task-dispatch の triage で、`InboxKind::ALL` の全 kind（停滞の snapshot が無いときは `STAGNATION_KINDS` を除く）の受信箱の項目を `source_kind = kind.as_str()`・`source_key = item.id`・`source_revision = item.created_at` にする（`crates/task-dispatch/src/dispatcher/cos_chat/triage.rs:222-253`）。CredentialWait だけは CoS を通さず直送（`triage.rs:255-258`）。表は `UNIQUE(source_kind, source_key, source_revision)`（本番 DB の schema）。つまり `InboxKind::ALL` に足した kind は追加の配線なしで CoS の一次対応に乗る。本番の表に `delivery_skipped` の行は 0 件、`release_unpromoted` は 55 件（読んだ時点）。
- `POST /tasks/{id}/rereview` の可否 `can_rereview`（`crates/task-ops/src/comment.rs:381-390`）: Reviewing は再同期の停止があるときだけ、Done は `rereviewable_kind`（reviewer 条件を持ち support でない、`comment.rs:393-398`）、Failed は加えて review_fail だけが失敗の理由のとき。本体 `rereview_via`（`comment.rs:431-`）。配送の行は review の合格時に `review_spawn.rs:722` の `task_ops::delivery::begin`（`crates/task-ops/src/delivery.rs:439-500`）が Reviewing・`notification: None` の行で置き換える。rereview の後に同じ head で配送が準備をやり直すかは、コードを最後まで追っていない（未確認）。
- `promoted.json` の読み取り（`crates/celeris/src/releases.rs:13` の module 文書 `{promoted_at, mode, from}`、`releases.rs:421` で読み、`releases.rs:468` で `promoted_at` を ReleaseItem に写す）。release ごとに `on_main`（`releases.rs:470`）もある。
- `StagnationKind::ReleaseUnpromoted`（`crates/task-ops/src/stagnation.rs:56`）: key は `release_unpromoted-selfdeploy` の 1 件（`stagnation.rs:197-219`）。事実は `read_unpromoted_releases`（`stagnation.rs:358-420`）で、`verify.json` ok・`promoted.json` 無し・最新の昇格済み release（`promoted_at` 最大）より `built_at` が新しい release。閾値は `release_unpromoted_secs`（`stagnation.rs:34`）。

## (d) deliveries の行

- 表: `deliveries(task_id TEXT PRIMARY KEY REFERENCES tasks(id), json TEXT NOT NULL, target_sha, reviewed_sha, merge_candidate_sha)`（本番 DB の schema）。行は task ごとに 1 つで、配送をやり直すと `begin` が同じ行を新しい head で置き換える（`crates/task-ops/src/delivery.rs:487-500`）。前の head の行は残らない。
- 型 `Delivery`（`crates/task-core/src/delivery.rs:98-136`）。欄は task_id・project_id・repo_id・repo・branch・base・head・target_sha・reviewed_sha・merge_candidate_sha・default_branch・department・review_run・worker_run・criterion_idx・decision（`Option<bool>`）・state（`DeliveryState`: Reviewing・MergeQueued・Merging・Preparing・Ready・Blocked、`delivery.rs:10-17`）・detail・release（`Option<String>`、sha12）・prepare_pid・notification（`Option<MessageId>`）・pushed_at・push_error。
- `delivery_save`（`crates/task-core/src/delivery.rs:160-183`）は compare-and-swap: 前の json と一致する行だけを `UPDATE … SET json, target_sha, reviewed_sha, merge_candidate_sha` で書く。新規は `INSERT OR IGNORE`。
- migration の要否の材料:
  - json の欄（`Delivery` の struct）に `#[serde(default)]` の欄を足すだけなら、表の列は増えず、旧い行も読める（`pushed_at`・`push_error` が同じ形、`delivery.rs:126-135`）。
  - 列として持つのは target_sha・reviewed_sha・merge_candidate_sha だけ（migration 0042、試験 `migration_0042_reads_existing_0036_delivery_and_saves_candidate_atomically`、`delivery.rs:203`）。SQL で絞る・index を張る欄を足すなら列と migration が要る。
  - 受信箱の項目を event で持つ場合、`latest_event_rows` で読むには `LatestEventKind` に種類を足し、同じ式の部分 index の migration が要る（`crates/task-core/src/store/events.rs:11-28`、DeliverySkipped は 0037）。
