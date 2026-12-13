---
tasks: [01M9P4WQ5NJXGCDVV1GQE9FHFH]
---
# ADR 2026-12-12: 2 回目以降の release 準備の失敗を受信箱の項目にする（届け先は CoS の一次対応）

- 日付: 2026-12-12
- 状態: Accepted
- 関係: [ADR-0051](0051-supervised-delivery.md)（配送。技術的な差し戻しは部署内へ）、
  [ADR-0133](0133-inbox-and-notifications.md) D2・D4（受信箱は各領域の状態から導く派生の一覧で、答えると消える）、
  [ADR 2026-10-05-cos-chat-home](2026-10-05-cos-chat-home.md)（受信箱はまず CoS が一次対応する）、
  [ADR-0121](0121-root-delivery-without-assignee.md) D3（`delivery_skipped`。同じ形の先例）、
  [ADR-0041](0041-self-improvement-loop-hardening.md) D3（`promoted.json`）。
- task: 01M9P4WQ5NJXGCDVV1GQE9FHFH。材料は
  [facts.md](../progress/2026-12-12-delivery-prepare-failure-inbox/facts.md)（file:行 付きの分岐と既存の口）。
  進捗は [2026-12-12-delivery-prepare-failure-inbox.md](../progress/2026-12-12-delivery-prepare-failure-inbox.md)。
- 行番号は、この ADR を書いた branch の基準（`git merge-base HEAD main`、main の a2f281a5 の上）の file に当てたもの。
  この ADR の WorkUnit はコードを変えていない。

## 結論

1. [delivery-repair] を使い切った task の 2 回目以降の release 準備の失敗は、受信箱の新しい kind
   `delivery_prepare_failed` の項目にする。届け先は人に直接ではなく、既存の CoS の一次対応（`cos_inbox_items`）。
   `InboxKind::ALL` に足せば、追加の配線なしで一次対応の表に乗る。
2. 状態の正本は配送の行（`deliveries.json`）に足す欄 `prepare_failure` の 1 つ。受信箱の項目はそこから導く。
   events には同じ transaction で監査の写しを 2 種類積む。受信箱は events を読まない。
3. 選択肢は「後の release に任せる」（推奨）と「閉じる」の 2 つで、どちらも新しい API 1 本に写す。
   「準備をやり直す」はこの task では置かない。既存の rereview は head が既に main にあるため準備に戻れない
   （D1.3、コードで確認）。古い head で準備をやり直すと main より古い release ができる。
4. 項目は次の 3 つのどれかで閉じる: 配送の行が Blocked を出た（行が置き換わった）、
   同じ commit を含む release が昇格した（`promoted.json` と `git merge-base --is-ancestor`）、人か CoS が閉じた。
   昇格の判定は `advance` の notification の早期 return より前に置く。
5. 項目は (task, head) ごとに 1 件まで。tick の繰り返しや再起動では増えない。
6. 1 回目の差し戻し（[delivery-repair]・局所修復）、Ready の通知、部署への message は変えない。
   DB の migration は要らない。本番の config も変えない。

## 1. 事実（コードで確かめた結果）

### 1.1 `advance` の分岐（`crates/celeris/src/delivery.rs`）

`tick_with`（`delivery.rs:214-235`）は毎 tick に全ての配送の行を回す。木の子の task は飛ばし、repo の自動取り込みが
有効な task だけ `advance`（`delivery.rs:611`）を呼ぶ。release の準備は、取り込み（`merge --ff-only`）が成功した後に
始まる（`delivery.rs:684-685` で `state = Preparing`・`release = head[..12]`、`delivery.rs:749` で `start_prepare`）。
したがって準備が失敗した時点で、task の head は既に既定ブランチに入っている。

準備の失敗は `State::Preparing`（`delivery.rs:759-787`）で Blocked になる。detail は
「リリース準備に失敗しました」「リリース準備が中断しました」「リリース準備を起動できません」（`delivery.rs:1049`）のどれかで、
どれも `release` は `Some` のまま。

`State::Ready | State::Blocked`（`delivery.rs:790-984`）は上から順に見て、最初に当たったところで終わる:

1. `old.notification.is_some()` なら return（`delivery.rs:791-793`）。一度通知した行は以後どの分岐も通らない。
2. 局所修復の後の再検証（`delivery.rs:795-840`）。
3. `needs_user`（Ready か detail が `[needs-human]` で始まる）なら秘書 node、そうでなければ部署 node（`delivery.rs:841-851`）。
4. `!needs_user` で task が終端でなければ return（`delivery.rs:852-859`）。
5. 局所修復（`delivery.rs:861-933`）。`classify_delivery_failure`（`delivery.rs:49-64`）が MergeBase か
   `cargo-fmt-check` の Format を返したときだけ。
6. 一度きりの Reopen（`delivery.rs:935-949`）。条件は「task の system comment に `[delivery-repair]` で始まるものが 1 件も無い」。
   判定は task の comment 全体を見る。head や release ごとではない。
7. 部署 node への message と `d.notification = Some(id)`（`delivery.rs:951-982`）。CoS を起こすのは `needs_user` のときだけ
   （`delivery.rs:977-979`）。受信箱の event・`AttentionItem`・CoS の一次対応の行はここで何も作らない。

### 1.2 dagbench と replay 1 の条件の違い

コードと本番 DB（`mode=ro` で読んだだけ）の記録を突き合わせた結果、違いは
「その task に system の `[delivery-repair]` comment が既にあったか」だけだった（1.1 の 6 の条件）。
どちらの gate の失敗も分類（1.1 の 5）には当たらない。

| 準備 | gate の失敗 | 分類（5） | `[delivery-repair]` の comment | 通った分岐 |
|---|---|---|---|---|
| replay 1 01M9MYR72RHTQ1G7PB47G7BBNR、release fa77e79ed776 | cargo-test（範囲外の試験） | None | 無し（task で最初の失敗） | 6 Reopen |
| dagbench 01M9MMY3CPBA17GV9VNYGEXJ36 の 1 回目、a09778e824db | gate は走らず（lock 待ち切れ、exit 75） | None | 無し | 6 Reopen（16:22:18Z） |
| dagbench の 2 回目、release f8d2f6693252 | cargo-test（範囲外の試験） | None | 有り（1 回目で使った） | 7 部署 message と notification（17:14:38Z） |

- 分類が None になる理由は 2 つある。cargo-test は分類の対象外。加えて、落ちた gate は `gate.json` を
  `<releases_dir>/.build/<sha12>/` に書き（`scripts/selfdeploy/release.sh:132`・`494-506`）、
  `advance` は `<releases_dir>/<release>/gate.json` を読む（`delivery.rs:867-876`）ので、本番では `failed_step` が常に None になる。
- dagbench の 2 回目の後、task は done、配送の行は blocked・`notification` あり、受信箱の項目と CoS の一次対応の行は 0 件だった。
  22:01:30Z に同じ commit を含む release a2f281a5a48b が昇格した後も、配送の行は blocked のままだった（facts.md (b)）。
- 未確認: daemon の log は読んでいない。分岐は comment・event・message・配送の行と 1.1 の条件の対応から導いた。

### 1.3 既存の rereview では準備をやり直せない（コードで確認）

`POST /tasks/{id}/rereview` は done の task を reviewing に戻す（`crates/task-ops/src/comment.rs:381-390`・`431-487`）。
review を始めるときに `task_ops::delivery::begin`（`crates/task-dispatch/src/dispatcher/review_spawn.rs:722`）が
`prepare` を呼ぶ。`prepare` は head が既定ブランチの祖先（同じものを含む）なら `Skip NoCommits` を返す
（`crates/task-ops/src/delivery.rs:363-379`）。準備の失敗は取り込みの後なので head は必ず既定ブランチの祖先で、
`begin` は配送の行を作り直さない（`DeliverySkipped{NoCommits}` は受信箱にも出ない。`delivery.rs:75-85`）。
したがって rereview は reviewer の run を 1 本使ったうえで、準備には戻らない。
`POST /tasks/{id}/reopen` も、worker が新しい commit を作らなければ同じ所で止まる。
未確認: rereview を本物の daemon で通した結果は見ていない（コードを読んだだけ）。

### 1.4 既存の口

- 受信箱の kind は `InboxKind`（`crates/task-ops/src/human_inbox.rs:29-67`、`ALL` は `70-97`）。
  `route_attention`（`human_inbox.rs:265-285`）が `AttentionItem` を kind に割り当てる。
- CoS の一次対応は `InboxKind::ALL` の全 kind の項目を `cos_inbox_items` に積む（`crates/task-dispatch/src/dispatcher/cos_chat/triage.rs:222-253`。
  `source_key = item.id`・`source_revision = item.created_at`）。項目が消えると、同じ kind の開いた行は片付く。
  CoS を通さず人へ直送するのは `CredentialWait` だけ（`triage.rs:256-258`）。
- 配送の行を書き換える API は無い（`GET /api/v1/deliveries` だけ。`crates/task-api/src/releases.rs:299`）。
- `promoted.json` を読むのは `crates/celeris/src/releases.rs`（module 文書 13 行、`scan` 184 行、読み取り 421 行）。
  `scan(root, None)` は git を起こさず、release ごとの `promoted_at` を返す。
- 通知 `NoticeKind::Delivery`（`crates/task-ops/src/notify_feed.rs:408-441`）は、Ready・Blocked になった全ての配送の行から
  key `delivery:<task>:<head>:<state>` で 1 件ずつ作られる。1 回目の失敗でも出る。誰かを動かす経路ではない。
- 本番の配送の行は 593 行で、blocked・`release` あり・`notification` ありの行は 52 行だった（2026-12-12 に `mode=ro` で数えた）。

## 2. 届け先

- 受信箱の新しい kind `delivery_prepare_failed`（`InboxKind::DeliveryPrepareFailed`）を足す。`InboxKind::ALL` に入れ、
  `STAGNATION_KINDS` には入れない。`route_attention` に `AttentionItem::DeliveryPrepareFailed => Some(InboxKind::DeliveryPrepareFailed)` を足す。
- 届け先は CoS の一次対応。1.4 のとおり `InboxKind::ALL` に入れるだけで `cos_inbox_items` に積まれる。
  CoS は既存の方針どおり、代わりに答える・判断不要として見るだけにする・人に上げる、のどれかを選ぶ。
  CoS が動かないときの人への退避は既存の規則（[ADR 2026-11-11-cos-fallback-timing](2026-11-11-cos-fallback-timing.md)）に任せる。
- 人に直接送らない理由: 人への通常の知らせは CoS だけに通す方針（ADR-0133 付記 2026-10-05）で、この項目は秘密も期限も持たない。
  直送の `is_direct` に kind を足すと例外が 2 つになる。

## 3. 項目の形

### 3.1 状態の正本: 配送の行の `prepare_failure`

`task_core::Delivery`（`crates/task-core/src/delivery.rs:98-136`）に欄を 1 つ足す:

```rust
/// ADR 2026-12-12-delivery-prepare-failure-inbox: [delivery-repair] を使い切った後の release 準備の失敗。
#[serde(default, skip_serializing_if = "Option::is_none")]
pub prepare_failure: Option<PrepareFailure>,

pub struct PrepareFailure {
    pub head: String,            // 失敗した head（行の head と同じ。項目の id と照合に使う）
    pub release: String,         // 失敗した release（head[..12]）
    pub at: OffsetDateTime,      // 項目を開いた時刻（受信箱の created_at）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<PrepareFailureClosed>,
}

pub struct PrepareFailureClosed {
    pub at: OffsetDateTime,
    pub reason: PrepareFailureCloseReason, // promoted | wait_release | dismissed
    pub by: String,                        // `daemon` か主体（ADR 2026-10-27-event-principals の形）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,           // promoted のとき、head を含んで昇格した release の sha12
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,              // dismissed では必須
}
```

- 項目が開いている条件（この 1 つの式から導く）: 行の `state == Blocked`、`prepare_failure` が `Some`、
  `prepare_failure.head == 行の head`、`closed` が `None`、task が done。
- 「配送が Blocked を出た」は書き込まずに導く。配送をやり直すと `begin` が `prepare_failure: None` の新しい行で置き換える
  （`crates/task-ops/src/delivery.rs:471-500`）ので、項目は構造として消える。
- 行は task ごとに 1 つ（`deliveries.task_id` が主キー）なので、開いた項目は task ごとに高々 1 件になる。

### 3.2 events（監査の写し。状態は変えない）

`crates/task-core/src/model/events.rs` に 2 つ足す。行を書く `delivery_save` と同じ transaction で積む
（task-core に `delivery_save_with_events(old, new, events)` を足す。CAS に負けたら event も積まない）。

- `DeliveryPrepareFailed { head: String, release: String, detail: String }`（serde の type は `delivery_prepare_failed`）
- `DeliveryPrepareFailureClosed { head: String, reason: PrepareFailureCloseReason, by: String, release: Option<String>, note: Option<String> }`
  （type は `delivery_prepare_failure_closed`）

受信箱・tick はこの events を読まない。行が後で置き換わっても「この head の準備が 2 回目で落ち、誰が・なぜ閉じたか」が残る。
task の状態は変えないので、replay・遷移・表示に event の種類を網羅する match があれば、何もしない arm を足すだけにする。`task-api` の `query.rs:373` の種類の名前と
`docs/api/v1/event.schema.json` の再生成も同じ変更で行う。

### 3.3 `AttentionItem` と受信箱の項目

`crates/task-ops/src/inbox.rs` に足す（`DeliverySkipped` の導出 `inbox.rs:1199-1245` の隣）:

```rust
DeliveryPrepareFailed {
    task: TaskRef,
    head: String,
    release: String,
    department: String,
    detail: String,   // 行の detail（prepare.log の場所を含む）
    at: String,       // prepare_failure.at
}
```

導出は `store.delivery_list()` の行に 3.1 の式を当てる（events の部分 index は要らない）。
`human_inbox.rs` の写し（`DeliverySkipped` の写し `human_inbox.rs:1199-1227` の隣）:

| 欄 | 値 |
|---|---|
| `id` | `delivery_prepare_failed-<task id>-<release>`（release は head の先頭 12 桁） |
| `kind` | `delivery_prepare_failed` |
| `title` | `release 準備の再失敗: <task の題>` |
| `detail` | 行の detail と「main には取り込み済み（head）。同じ commit を含む release が昇格すると自動で閉じます」 |
| `options` | `wait_release`（後の release に任せる）、`close`（閉じる、note 必須）。4 節 |
| `recommended` | `wait_release` |
| `due_at` | なし |
| `blocking` | その task だけ |
| `native` | `POST /api/v1/tasks/{id}/delivery/prepare-failure/close` |
| `created_at` | `prepare_failure.at` |
| `links` | release 画面 `/releases`、task の変更 `/tasks/{id}?tab=changes` |

## 4. 選択肢

| 選択肢 | 既存の口で足りるか | 決定 |
|---|---|---|
| 準備をやり直す | 足りない。rereview・reopen は準備に戻らない（1.3）。行を Preparing に戻す API は無く、`Preparing` の分岐は前回の `result.json` を読んで即 Blocked に戻す（`delivery.rs:760-779`） | この task では置かない |
| 後の release に任せる（`wait_release`） | 足りない。配送の行を書く API が無い（1.4） | 置く。新しい API で `closed.reason = wait_release` を書く |
| 閉じる（`close`） | 足りない（同上） | 置く。同じ API で `closed.reason = dismissed`、note 必須 |

- 新しい API は 1 本: `POST /api/v1/tasks/{id}/delivery/prepare-failure/close`、body `{"head": "<40 桁>", "reason": "wait_release" | "dismissed", "note": "…"}`。
  `task_ops::delivery::close_prepare_failure` が 3.1 の式で開いた項目を確かめ、`head` が一致するときだけ `closed` を書き、
  3.2 の `DeliveryPrepareFailureClosed` を同じ transaction で積む。開いていない・head が違うなら 409。
  主体は token から取る（`api-principal-from-token`）。
- 受信箱で答える経路: `crates/task-api/src/inbox_notifications.rs` の写し（`202-347`）に `InboxKind::DeliveryPrepareFailed` を足し、
  2 つの選択肢を上の API に写す（`native_required` の組 `334-347` には入れない）。CoS もこの経路で代わりに答えられる。
- `wait_release` と `close` は同じ書き込みで、記録する理由が違う。`wait_release` は「main には入っており、次に作る release が含む」
  という判断で、CoS が範囲外の不安定な試験や lock の待ち切れ（exit 75）のときに選べる。`close` は「release に入れなくてよい・
  手で処理した」で、理由を note に残す。
- 答えなくても、5 節の昇格の判定が同じ結果（項目が閉じる）を出す。

## 5. 閉じる条件

1. 配送の行が Blocked を出た: 3.1 の式から導く。書き込みは無い。
2. 同じ commit を含む release が昇格した: `advance` の `State::Ready | State::Blocked` の先頭、
   **notification の早期 return（`delivery.rs:791-793`）より前**で、項目が開いている行だけを見る
   （開いた項目を持つ行は必ず `notification` を持つので、早期 return の後に置くと一度も動かない）。
   - `crate::releases::scan(&config.selfdeploy.releases_dir, None)` の項目のうち `promoted_at` を持つもの（`promoted.json` がある release）を選ぶ。
     `promoted.json` の読み方を delivery.rs に二重に書かない。
   - その release ごとに、配送の repo で `git merge-base --is-ancestor <行の head> <release の sha12>` を流す。
     exit 0 なら `closed = {reason: promoted, by: "daemon", release: <sha12>}` を書き、3.2 の event を積む。
     exit 1 は含まない。それ以外（128 など）は判定しない（閉じない。次の tick でまた見る）。
   - `current` かどうかは見ない。昇格した後に人が前の release へ戻しても、その release が head を含んで昇格した事実は変わらない。
   - 費用: 開いた項目を持つ行だけが scan と git を起こす。release の dir は掃除で数件に保たれる（`release.sh:724` 以降）。
3. 人か CoS が閉じた: 4 節の API が `closed` を書く。
- `tick_with` は自動取り込みが有効な repo の task だけを `advance` に渡す（`delivery.rs:230`）。repo の自動取り込みを切ると
  2 の判定は止まり、項目は 1 か 3 で閉じるまで残る。

## 6. 重複の抑え

- 開くのは 1.1 の 7 の分岐の中だけ。条件は `!needs_user`、`old.state == Blocked`、`old.release.is_some()`、
  `old.decision == Some(true)`、task が done。このとき 6 の Reopen は既に飛ばされている（`[delivery-repair]` の comment がある）。
- `prepare_failure` は `d.notification = Some(id)` と**同じ** `delivery_save`（CAS）で書く。一度書けば次の tick から
  1.1 の 1 の早期 return に当たり、7 は二度と動かない。
- 再起動: 行は DB にある。message を足した後・行を書く前に落ちた場合、次の tick は同じ id の message を見つけて足さず
  （既存の `delivery.rs:956-960` の照合）、行の書き込みからやり直す。event は行の書き込みと同じ transaction なので 1 回だけ積まれる。
- 項目の id は (task, release) で決まり、CoS の一次対応の行は `UNIQUE(source_kind, source_key, source_revision)` なので、
  tick や受信箱の読み直しで増えない。
- 同じ head の準備が別の経路で再び走り、また 2 回目以降として落ちたとき（今は起きない。将来の再準備の API を足したとき）は、
  `prepare_failure` を新しい `at` で上書きする。id は同じで revision（`created_at`）が変わるので、一次対応では新しい 1 件になる。

## 7. 変えないこと

- 1 回目の差し戻し: 分類（`classify_delivery_failure`）・局所修復・`[delivery-repair]` の Reopen の条件と順は変えない。
  `gate.json` の場所の食い違い（1.2）もこの task では直さない。直すと本番で `cargo-fmt-check` の 1 回目が Reopen から
  局所修復に変わり、この条件に反する。
- Ready: `needs_user` の秘書 node への message・`cos_messages_project`・`notice_label` は変えない。Ready の行に
  `prepare_failure` は書かない。
- 7 の分岐で `release` が None の Blocked（取り込みの中断、レビュアーの判定が無いまま終わった等）は今のまま。
- 試験 `other_gate_failure_keeps_legacy_reopen_once`（`crates/celeris/src/delivery/tests.rs:262`）と
  `technical_failure_is_repaired_once_with_no_cos_review_or_message`（同 294）は書き換えずに通る。前者は `release` が None なので
  新しい欄に触れない。
- release の gate の中身（試験の対象・合否）は変えない。

## 8. 部署の message

残す。本文も変えない。

- 部署の message は部署の記録で、`notification` はこの行を処理済みにする印も兼ねる。消すと Ready と `release` の無い
  Blocked の経路まで変わる。
- 部署の message は run を起こさない（CoS を起こすのは `needs_user` のときだけ）。誰かを動かすのは受信箱の項目が担い、
  message は記録として並ぶ。
- 通知 `NoticeKind::Delivery`（1.4）も残す。これは全ての Ready・Blocked の状態の変化の知らせで、1 回目の失敗でも出る。
  受信箱の項目は「差し戻しを使い切った」という別の出来事から作るので、ADR-0133 D1.5 の「1 つの出来事を 2 系統に出さない」には当たらない。

## 9. DB の migration と本番への移行

- migration は要らない。`prepare_failure` は `deliveries.json` の中の欄で、`#[serde(default)]` なので旧い行も読める
  （`pushed_at`・`push_error` と同じ形）。SQL で絞らず、index も張らない。events は既存の表に追記するだけで、受信箱は events を読まない。
- 旧いバイナリが新しい行を読んでも、`Delivery` は `deny_unknown_fields` を持たないので欄を無視する。ただし旧いバイナリが
  その行を書き直すと欄は消える。昇格の後に前の release へ戻すと、開いていた項目はその時点で消える（events は残る）。
- 本番の config は変えない。
- 既存の 52 行（1.4）には `prepare_failure` が無いので、昇格しても項目は出ない。遡って作らない（dagbench の行は既に
  同じ commit を含む release が昇格している）。
- 昇格の後に確かめること（task の進捗の「本番への移行」に手順を書く）: 次に 2 回目以降の準備の失敗が起きたとき、
  `GET /api/v1/inbox/items` に kind `delivery_prepare_failed` の項目が 1 件出ること、`cos_inbox_items` に
  `source_kind = 'delivery_prepare_failed'` の行が 1 件積まれること、同じ commit を含む release の昇格の後に
  行の `prepare_failure.closed.reason` が `promoted` になり項目が消えること。

## 10. 試験

- 名前の接頭辞は `prepare_failure_inbox_`。
- 置き場所は新しい file `crates/celeris/src/delivery/prepare_failure_inbox_tests.rs`（`delivery.rs` の末尾に
  `#[cfg(test)] #[path = "delivery/prepare_failure_inbox_tests.rs"] mod prepare_failure_inbox_tests;`）。
  `tests.rs`（2333 行）には足さない。fixture（`stored_delivery`・`cfg_for`・`advance_bundled`）は `tests.rs` から
  `pub(super)` で使う。
- 3 つの試験:
  1. `prepare_failure_inbox_first_failure_reopens_without_an_item` — `[delivery-repair]` の comment が無い task の準備の失敗は、
     comment と Reopen を積み、`prepare_failure` を書かず、受信箱にその task の項目を作らない（今の挙動を固定する）。
  2. `prepare_failure_inbox_second_failure_opens_one_item_per_head` — comment を使い切った task の準備の失敗は、部署の message
     1 件に加えて、受信箱にその task の項目を 1 件作る。`advance` を繰り返しても、行を読み直して再起動を模しても 1 件のまま。
     判定は `task_ops::human_inbox::human_inbox_touching` の項目の数で行い、新しい型を使わない。
     このため直す前の commit でも compile でき、項目が 0 件で落ちる（nextest の exit 100）。その commit の件名と exit code を進捗に書く。
  3. `prepare_failure_inbox_later_promoted_release_containing_the_head_closes_it` — 2 の後、head を含まない commit の release に
     `promoted.json` を置いても閉じない。head を子孫に持つ commit の release に `promoted.json` を置くと、次の `advance` で
     `closed.reason == promoted`・`closed.release` がその sha12 になり、受信箱の項目が消える。
- 4 節の API の試験（409 の条件、主体の記録、受信箱の答えの写し）は task-ops と task-api に、同じ接頭辞で置く。
- 守る不変条件と、既存の試験で検出できない理由: 既存の `other_gate_failure_keeps_legacy_reopen_once` は 2 回目に部署の
  message が 1 件で CoS には何も無いことを固定しており、受信箱を見ていない。昇格で閉じる経路は今は存在しない。

## 採らなかった案

- 毎回 Reopen する（一度きりの制限を外す）: 1 回目の差し戻しの挙動が変わる（7 節）。範囲外の不安定な試験や lock の待ち切れは
  task の worker が直せないので、Reopen を繰り返して run を使うだけになる。
- event を正本にする（`delivery_skipped` と同じ形）: 受信箱が読むには `LatestEventKind` と部分 index の migration が要る。
  event と行の書き込みが 2 段になり、再起動の間で重複を抑える照合が別に要る。配送の状態の正本は既に行で、行は task ごとに 1 つ。
- 欄を足さず、既存の行（Blocked・release あり・notification あり）から項目を導く: 昇格した時点で既存の 52 行が受信箱に出る。
  人が閉じた事実を書く場所も無い。
- 通知（`NoticeKind::Delivery`）を強める: 通知は人や CoS を動かす経路ではない。今回の事象は通知が出ていても誰も動かなかった。
- 人に直送する: 2 節の理由。
- 「準備をやり直す」を rereview に写す: 1.3 のとおり準備に戻らない。
- 「準備をやり直す」の新しい API を今置く: tick に新しい分岐（前回の `result.json` の退避、Preparing への遷移）が要る。
  既定ブランチが head より先へ進んだ後に同じ head で準備すると main より古い release ができ、`release.sh` には祖先の検査が無いので、
  それを昇格すると他の task の変更を戻してしまう。head が既定ブランチの先端のときだけ許す形なら安全だが、この project では
  main が頻繁に進むので使える場面が少ない。task の進捗の「提案」に残す。
- 昇格の判定を `current` の release だけで行う: 昇格の後すぐ前の release へ戻すと判定が tick の間隔に左右される。
  `promoted.json` がある全ての release を見る方が条件が単純になる。
- `gate.json` の読み先を `.build/<sha12>/` に直す: 7 節の理由でこの task では行わない。進捗の「提案」に残す。

## 帰結

- 実装の変更は `crates/celeris/src/delivery.rs`（7 の分岐で欄を書く、早期 return の前の昇格の判定）、
  `crates/task-core/src/delivery.rs`（欄と `delivery_save_with_events`）、`crates/task-core/src/model/events.rs`（events 2 種類）、
  `crates/task-ops/src/inbox.rs`・`human_inbox.rs`（項目）、`crates/task-ops/src/delivery.rs`（閉じる処理）、
  `crates/task-api`（route と受信箱の答えの写し）、`docs/api/v1/` の再生成、`web/` の型（新しい kind と欄）に及ぶ。
- `crates/task-core/src/model/events.rs` は高 risk の class `events`（不変条件 `events-append-only`）なので、実装の計画には設計 brief が要る。
  `crates/celeris/src/releases.rs` は変えない（`scan` を呼ぶだけ）。
- 「準備をやり直す」は選べない。範囲外の失敗で今すぐ release が要るときは、運用者が既存の手順で main の先端の release を作る。

## 付記（閉じる操作の入口）

- 4 節の入口を `POST /api/v1/tasks/{id}/delivery/prepare-failure/{release}/close`、body `{reason, note}` に確定する。head の代わりに release を照合する。reason は `wait_release`・`dismissed`、後者の note は空白だけを認めない。
- task-ops の `prepare_close_prepare_failure` が transaction の外で task と配送を読み、done・開いた項目・release の一致を検証し、previous・next・event を作る。`close_prepare_failure_via` は OpWrites の CAS で適用する。daemon 用の `Promoted { release }` も同じ準備を使う。
- PlainWrites は `delivery_save_with_events`、WritesAlso は 1 つの write_tx 内で CAS に勝った場合だけ event と also を書く。CAS の負けは 409。transaction 内で配送を読み直す入口は作らない。
- API は token の主体を event に記録し、Human のときだけ同じ transaction で human_epoch を数える。CoS の `delivery.prepare_failure_close` は同じ準備を使い、拒否を audit.reject、適用を apply_checked に渡す。配送・event・操作監査を同時に書き、epoch は数えない。
