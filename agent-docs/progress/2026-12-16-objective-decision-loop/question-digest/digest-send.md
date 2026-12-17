---
title: objective-decision-loop question-digest digest-send — notifier を即時と日次の集約に分け、1 件ごとの即時送信を消す
tasks: [01MA25NM00C177S2SR8VG1MKR4]
status: done
updated: 2026-12-17
---
# question-digest / digest-send: 日次の集約と即時の送信（ADR 付記 A12-5・A12-7）

完了日: 2026-12-17。基準は `$CELERIS_WU_BASE`（digest-core の完了後）。

## 結論

- `urgency = immediate` の行は今までどおり次の tick で 1 件ずつ送る。日次の行（`CosEscalation`・`CosFallback`・`RootDoneSummary`）は
  `[notify] digest_schedule` の時刻（既定は毎日 0 時 UTC）まで送らず、過ぎた最初の tick で目的（`objective_key`）ごとに並べた 1 通にまとめる。
- 各件に経緯・今決める理由・選択肢と結果・推奨・答えると・期限・無回答時・web の link を出す。packet に無い欄は「記載なし: …」の 1 行に出す。
- 1 通（1900 字）に入らない件は残し、次の tick が送信の直前の確認からやり直して続きの 1 通を作る。1 tick に 1 通。
- 送った行は `notification_mark` で sent になり、次の集約に入らない。集約の時刻の後に来た行は次の集約まで待つ。
- 部品は 4 つ: `celeris::notify::select_send`（行の選択）、`notify::outbound::next_message`（選択 → 送信の直前の確認 → 文面）、
  `notify::digest::render`（集約の文面）、`notify::triage::render`（即時の 1 件の文面）。`tick_loop` は `next_message` を呼び、POST と記録だけをする。

## 実装前 brief

1. 根本原因: notifier の選択が行の urgency を見ず、届いてよい kind の最も古い行を毎回の interval で 1 件ずつ送っていた。
2. 責務 owner: 行の選択は `celeris::notify`、送信の直前の確認は `celeris::notify::triage`、集約の時刻は `task_core::notify::next_digest_at`。
3. 既存の再利用先: `urgency_of`・`next_digest_at`・`NotifyConfig::digest_cron`（digest-core）、`withdraw_if_resolved`、`excerpt`、`record`、
   `cos_notification_routes` の UNIQUE と `cos_fallback::take_route`（同じ件が 2 行にならない）、`tests/support/webhook.rs`。
4. 選択肢: (a) `tick_loop` の中に集約の分岐を足す、(b) 選択から文面までを `outbound::next_message` 1 つにし、tick と試験の harness が同じ関数を呼ぶ
   → (b)。harness が tick の順を手で写す必要が無くなる。集約の順番は (c) `k/n` を状態で持つ、(d) 残りの件数だけを毎回数える → (d)（状態を足さない）。
5. 新しい状態・分岐・fallback・port: 新しい状態は無い（未送信の正本は `notifications` の行のまま）。分岐は `Selection::Immediate` と `Selection::Digest` の
   2 つ（A12-5 が決めた区別）。新しい fallback・port・config の欄は無い。
6. 撤去対象: 下の「撤去した物」。
7. 不変条件と試験: 下の表。

## 撤去した物

- `celeris::notify` の旧い選択の関数（届いてよい最も古い 1 行を返す関数。A12-7 の名指し）と、それを直接呼ぶ試験の assert。`crates/` に名前は残っていない。
- `tick_loop.rs` の、`RootDoneSummary` を確認なしで 1 root ごとに即時に送る分岐と、どの行も `triage::render` で 1 件ずつ送る入口。
  `triage::render` の `RootDoneSummary` の分岐（届かなくなった）。
- 試験の harness が tick の順を手で写していた 4 か所（`cos_chat_triage_scenarios`・`root_done_summary`・`credential_wait_notify`・
  `daemon/classify_tick/e2e`）。`tests/support/notifier.rs` の 1 つに替えた。`tests/support/webhook.rs` の、読み手の無くなった `seen` も消した。
- `task_core::notify::oldest_unsent_daily`（行ごとに時刻を見る選択にしたので呼び手が無い）。
- config の欄で消す物は無い（A12-7）。

## ADR A12 の文と違う点（ADR の本文はこの WU の範囲の外。unit record が直す）

1. 集約に入れるのは「最古の行の集約の時刻を過ぎたときの日次の行の全部」ではなく「自分の集約の時刻（`next_digest_at(schedule, created_at)`）を過ぎた行」。
   前者だと、続きの通を送っている間に来た行が次の集約を待たずに届く（A12-2 の (a) に反する）。1 件目が届く時刻は同じ。
   このため `next_digest_at` の引数を `created_at` 1 つにした。inbox-route の `digest_at` も同じ関数を行の `created_at` で呼べば送信と一致する。
2. `digest::render` の戻り値は `Vec<SendBatch>` ではなく次の 1 通と文面を作れなかった行。先頭の行は `日次の集約 <k>/<n>` ではなく
   `日次の集約: N 件（続きの M 件は次の通で送る）`。残りは次の tick が選び直すので、`k/n` だと 2 通目が再び `1/…` になる。
3. `withdraw_if_resolved` は `triage::SourceRecheck` の method にした。受信箱の組み立て（全 task を読む）を 1 通につき 1 回にする。
4. 上限を 1 件で超える件は、各欄の上限を半分にし、それでも超えれば link を残して切る（`clamp_content` は link を切る）。
5. fallback の行は、即時の文面も含めて `options`（文字列の列）・`unavailable_reason`・`recommendation_text` を読む。直す前の `triage::render` は
   escalation の欄の名前で読んでいて、本物の fallback の行では「選択肢: : / : 」になり不在理由が出なかった（repro の試験の出力で確認）。
6. `select_send` は `Result<Option<Selection>, CronError>`。誤りは tick が warn に出す。

## 試験（守る不変条件と、既存の試験で検出できない理由）

直す前の送信の試験は「pending の行は次の tick で 1 件ずつ送る」を前提にしていたので、下のどれも検出できない。時計はすべて引数で渡す。
送信は 127.0.0.1 の偽 webhook まで通す。1〜10 は `crates/celeris/tests/cos_delivery_suite/decision_loop_question_digest.rs`。

| # | 試験（`decision_loop_question_` を省く） | 不変条件 |
|---|---|---|
| 1 | `digest_waits_until_schedule` | daily の 2 件が集約の時刻まで 0 通、時刻に 1 通。目的ごとに並び、必須欄が全部ある |
| 2 | `immediate_sent_before_digest` | immediate は次の tick で 1 件で届き、先に作られた daily を連れて行かない |
| 3 | `digest_not_resent` | 集約の後の tick・次の日・その次の日の集約で再送しない |
| 4 | `same_item_not_sent_twice` | fallback の後に CoS が人に回した件は CoS の文が 1 回。escalation が先なら fallback は行を作らない。送った後は経路を取り直せない |
| 5 | `cos_stop_notice_stays_immediate` | CoS の停止の知らせ（immediate の fallback の行）は待っている daily より先に届く |
| 6 | `root_done_summary_joins_digest` | root の完了の要約は質問と同じ 1 通に、本文を変えずに入る |
| 7 | `digest_splits_one_message_per_tick` | 1900 字以内、1 tick に 1 通、件を跨いで切らない、どの件も 1 回・link つき。巨大な 1 件も収まる |
| 8 | `digest_row_after_fire_waits_for_next` | 時刻の後に来た件は次の集約まで待つ |
| 9 | `digest_withdraws_resolved_items` | 待つ間に web で答えた件は取り下げ、残りは送る |
| 10 | `digest_bad_item_does_not_block_others` | link が不正な件は失敗として記録し、他の件を止めない |
| 11 | `select_send_by_kind_and_time`（`notify/tests.rs`） | 選ぶのは届いてよい 3 kind だけ（`NotificationKind::ALL` で確かめる）。即時が先 |
| 12 | `next_digest_at_is_first_fire_after_created_at`（task-core。`…_from_oldest_unsent_daily` の置き換え） | 時刻は作成の後の最初の発火（UTC）。即時・送信済みを数えない点は 2・3・11 が見る |

既存の試験の変更:

- `cos_chat_triage_only_escalation_and_fallback_are_sendable` と `root_done_summary_is_selected_and_rendered_as_is` は対象の関数と一緒に消した。
  届いてよい kind の限定は 11、root の要約の本文がそのまま届くことは 6 と `root_done_summary.rs`、同じ鍵の行が 2 つできないことは
  `root_done_summary.rs` の `restart_does_not_duplicate` が見る。
- `cos_chat_triage_scenarios` の packet は `immediate` にした（即時の文面の契約はそのまま見る）。旧い kind が届かないことは集約の時刻の後でも確かめる。
- `root_done_summary`・`credential_wait_notify`・`classify_tick/e2e` は、集約の前の tick で 0 通、後の tick で 1 通を確かめる形にした。

## commit（件名）

- `digest-send repro: 通常の質問が日次の集約まで送られず 1 通にまとまること・即時の件は 1 件ずつ・再送しない・fallback と escalation で 2 回届かないことを確かめる decision_loop_question_ の試験（直す前の送信の選択で落ちる）`
- `digest-send fix: notifier を即時と日次の集約に分ける。select_send が行を選び、outbound::next_message が送信の直前の確認と文面までを組み立て、digest::render が目的ごとに並べた 1 通を作る`
- `digest-send record: repro と fix の試験の結果・撤去・ADR と違う点・本番への移行を digest-send.md に書く`

## repro（直す前の code = repro の commit で実行）

repro の commit の harness（`tests/support/notifier.rs`）は、直す前の `tick_loop` と同じ順（旧い選択 → 確認 → `triage::render`）で送る。build は通り、
試験は動作の assert で落ちる。

- `cargo nextest run -p celeris --test cos_delivery_suite --no-fail-fast -E 'test(/decision_loop_question_/)'` → exit 100、
  `10 tests run: 0 passed, 10 failed, 32 skipped`（表の 1〜10）
- 例: 4 は集約の前の tick で `left: Some(SendBatch { … content: "[統括 CoS] CoS 不在のため直接通知\n要点: 元の待ちの文\n選択肢: : / : …` / `right: None`、
  6 は `left: Some(SendBatch { … content: "完了: 仕事1…` / `right: None`、2 と 5 は先に作られた daily の行が送られて id が違う、
  3 は 1 通に 1 件（`left: 1, right: 2`）

repro の後に試験を変えた所: harness の中身を `next_message` に替えた。3 の `attempts` の期待を 0 から 1 に直した（送信の成功も 1 回と数えるのが既存の
`notification_mark` の仕様で、期待が誤りだった）。1〜10 の他の assert は repro のまま。11・12 は新しい関数の unit 試験なので fix の commit に入れた。

## fix（提出時の HEAD で実行）

- `cargo nextest run -p celeris -p task-core --no-fail-fast -E 'test(/decision_loop_question_/)'` → exit 0、15 tests run: 15 passed
- `cargo nextest run -p celeris --no-fail-fast -E 'test(/notify|cos_chat|credential_wait|classify_tick|stagnation/)'` → exit 0、39 tests run: 39 passed
- `! grep -rn 'select_routes_batch' crates/` → exit 0（該当なし）
- `cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check` → exit 0
- 計画の範囲 check（`CELERIS_WU_SCOPE_PATHS`）→ exit 0
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base "$CELERIS_WU_BASE" --head worktree --policy-version 1 --out <file>` → exit 0、
  verdict=pass、fail_grade=0・new=0・worsened=0
- `bash scripts/dev/test-affected.sh` → exit 0、19 分 39 秒。nextest 9384 tests run: 9384 passed・35 skipped、web の unit 777 passed（108 files）、
  repo-health verdict=pass（基準は `git merge-base HEAD main` で、前の WU の分を含めて new=2・worsened=1、fail_grade=0。WU の基準では上の行のとおり
  new=0・worsened=0）。この結果を書いた record の commit だけが後にあり、code は同じ

## 本番への移行

- config の書き換えは要らない（`digest_schedule` の既定は毎日 0 時 UTC = 9 時 JST）。時刻を変えるなら人が `[notify] digest_schedule` を書く。
- 昇格の後に変わること: 通常の質問・CoS 不在の退避・root の完了の要約は日次の 1 通で届く。昇格の時点で未送信の行のうち、直前の集約の時刻より前に
  作られた行は最初の tick で、後の行は次の集約で届く。
- API キーの登録のお願い（`credential_wait`）も `IMMEDIATE_SOURCE_KINDS` に無いので日次になり、登録を待つ unit は最長 24 時間知らされない
  （受信箱にはすぐ出る）。即時にするかは A12-3 の一覧の変更になる。
- 切り戻し: release の rollback だけでよい。未送信の日次の行は、旧い release が 30 秒ごとに 1 件ずつ送る。

## 未解決事項

- CoS の停止の知らせ（task 01M9Y7AAFFDE）の source kind は base に無い。送信の側は「urgency = immediate の fallback の行は待たない」ことを試験 5 で
  固定した。kind が入った後に `IMMEDIATE_SOURCE_KINDS` に足すのは A12-3 のとおり。
- 即時の 1 件の文面（`triage::render`）は A12-5 のとおり変えていないので、今決める理由・選択の結果・期限・無回答時は出ない（link 先で読む）。
- POST の途中（最長 10 秒）に CoS が同じ件の fallback を取り下げて人に回すと 2 回届きうる。POST の後、記録の前に daemon が落ちた場合も同じ。どちらも直す前から
  ある限界で（`task_core::cos_fallback::withdraw_unsent` の注記）、この変更で窓は広がっていない。
- packet の WU の API が必須欄を書くまで（統合の前）、escalation の行には「記載なし」の行が出る。

## 提案

なし
