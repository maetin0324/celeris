---
title: objective-decision-loop question-digest — 人への質問の必須欄・日次の集約と即時の区別・外部運用者への二重転送の防止（統合後の検査と受け入れ条件ごとの証拠）
tasks: [01MA25NM00C177S2SR8VG1MKR4]
status: done
updated: 2026-12-17
---
# question-digest（子 task のまとめ）

完了日: 2026-12-17。[ADR 2026-12-16-objective-decision-loop](../../adr/2026-12-16-objective-decision-loop.md) の D5 と付記 A12 を実装した
子 task のまとめ。WU ごとの記録は `question-digest/` の下にある（[addendum](question-digest/addendum.md)・[packet](question-digest/packet.md)・
[digest-core](question-digest/digest-core.md)・[digest-send](question-digest/digest-send.md)・[inbox-route](question-digest/inbox-route.md)）。
WU record は code を変えず、段 api の統合の後の HEAD で検査を流し、この記録と ADR の付記 A12-9（実装で変わった細部）を書いた。

## 結論

- CoS が人に回す質問（`to = human` の escalation packet）は、既存の `background`・`on_answer` と、足した `objective_key`・`decide_now_reason`・
  `deadline_at`・`on_no_answer`・`urgency`・各 `options[].consequence` が揃わないと API が 422 で断る。別の必須欄の型は作っていない
  （`EscalationPacket` と `EscalationOption` を延ばした）。objective-ledger で `close`・`reject`・再評価前の `hold` の目的への質問も 422。
- `urgency = immediate` を許すのは `deadline_at` が 24 時間以内か、件の種類が重大障害の一覧（`disk_full`・`unroutable`・`stalled`・
  `project_stalled`・`review_resync_halted`・`cluster_login`）のときだけ。判定は `task_core::notify::immediate_allowed` の 1 関数（Rust、決定的）。
- 通常（`daily`）の質問・CoS 不在の退避・root の完了の要約は、`[notify] digest_schedule`（既定 `0 0 * * *`、UTC）の時刻に目的ごとに並べた 1 通で届く。
  `immediate` の行だけが次の tick で 1 件ずつ届く。送った行は再送しない。
- 同じ件は 1 経路だけ（`cos_notification_routes` の UNIQUE）。`to = operator` の件は outbox の行を作らず、`GET /api/v1/inbox/items` の各件の
  `route`・`urgency`・`digest_at` で外部の運用者がどの件を拾うかを決められる。外部の台本の変更は下の「運用者の作業」の手順。
- 旧い即時の送信経路（`select_routes_batch`、`RootDoneSummary` の即時の近道、daily の 1 件ごとの `triage::render`）は消した。消した config の欄は無い。
  足した欄は `[notify] digest_schedule` の 1 つ。

## 検査（提出時の HEAD で実行）

基準は `git merge-base HEAD main`（`env -u CELERIS_WU_BASE` で test-affected を流す。WU の基準 `$CELERIS_WU_BASE` は段 api の統合後の tree なので、
そのままでは packet・digest-core・digest-send・inbox-route の変更が対象に入らない）。この WU が変えたのは文書だけ（この記録と ADR の付記 A12-9）。

| 検査 | 結果 |
|---|---|
| `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` | exit 0（19:15〜19:34 UTC、1150 秒、load 約 14）。nextest `9391 tests run: 9391 passed (17 slow), 35 skipped`。doc test 14 crate とも `test result: ok`。repo-health `verdict=pass exit=0 fail_grade=0 new=3 worsened=1`、`repo_health_gate: all checks passed`。web の tsc と unit `108 files / 777 tests passed`。`test-ts-verify: 20 passed, 0 failed`。末尾に scratch の `.trash-*` を消せない `rm: Permission denied` が 3 行出たが exit は 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0（107 秒） |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo nextest run -p task-api -p celeris -p task-core -p task-dispatch --no-fail-fast -E 'test(/decision_loop_question_/)'` | exit 0。`24 tests run: 24 passed, 5677 skipped` |
| `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check`（文書の検査 3 本） | 3 本とも exit 0（`check-doc-links: ok`、`check-adr-numbers: ok (504 files)`、`progress-index --check: ok`）。`check-doc-layout.sh scripts/dev/docs-layout.tsv`（`ok`）と `check-architecture-map.py`（`OK: 1201 件`）も通った |
| `! grep -rn 'select_routes_batch' crates/ config/ docs/` | exit 0（該当なし）。`grep -rn oldest_unsent_daily crates/` も 0 件 |
| 範囲 check `sh "$CELERIS_WU_SCOPE_PATHS"` | exit 0。変更 path は ADR とこの記録の 2 file だけ |

repo-health の `new=3 worsened=1` は fail 級ではない（`fail_grade=0`。中身は調べていない。authz-split の close の時点は `new=2 worsened=1`）。
この表を書いた record の commit だけが検査の後にあり、変えたのはこの記録だけ（code は同じ）。

## 受け入れ条件ごとの証拠（task の受け入れ条件 0〜3）

- 0 `bash scripts/dev/test-affected.sh` が exit 0: 上の表の 1 行目。
- 1 clippy と fmt が exit 0: 上の表の 2・3 行目。
- 2 `decision_loop_question_` の回帰試験が通り、直す前の code で落ちた: 統合後の HEAD で 24 件 pass（上の表の 4 行目）。直す前の code で落ちたことは
  下の「repro → fix」（各 WU の repro の commit で exit 100 か、新しい関数・欄が無く試験の build が exit 101）。
- 3 必須欄・集約と即時・2 回届かない・二重転送の防止・外部側の手順:
  - 必須欄の欠けた質問は断られる: `decision_loop_question_packet_requires_every_human_field`、`…_packet_rejects_malformed_fields`、
    `…_objective_settled`（決着した目的への質問）。
  - 通常は日次以内に集約: `…_digest_waits_until_schedule`、`…_digest_row_after_fire_waits_for_next`、`…_root_done_summary_joins_digest`、
    `…_digest_splits_one_message_per_tick`、`…_next_digest_at_is_first_fire_after_created_at`、`…_digest_schedule_rejects_gap_over_24h`
    （24 時間を超えうる式は config の読み込みエラー）。
  - 重大障害・期限切迫は即時: `…_immediate_sent_before_digest`、`…_cos_stop_notice_stays_immediate`、`…_urgency_not_allowed`、
    `…_immediate_allowed_by_kind_or_deadline`、`…_fallback_urgency_only_listed_kinds_immediate`。
  - 同じ質問が 2 回届かない（旧い即時の経路が消えている）: `…_digest_not_resent`、`…_same_item_not_sent_twice`、`…_select_send_by_kind_and_time`、
    上の表の `select_routes_batch` の grep、下の「撤去した送信経路」。
  - 外部運用者への二重転送が起きない（`Addressee` と route）: `…_operator_skips_fields`、`…_inbox_route_fields`、
    `…_end_to_end_daily_immediate_operator`。外部側の手順は下の「運用者の作業」。

WU record 自身の受け入れ条件: (0) 検査は上の表。(1) 「本番への移行」（人の作業と運用者の作業を分ける）と「切り戻し」の節がある。
(2) 運用者の台本の変更手順（`route == "operator"` の件だけを拾う。確かめる command）は「運用者の作業」。(3) commit は件名で挙げ、hash を書いていない。

## 試験の一覧（`decision_loop_question_`、24 件）

| crate・file（WU） | 試験（接頭辞 `decision_loop_question_` を省く） | 守る不変条件 |
|---|---|---|
| task-api `tests/cos_delivery_suite_b/decision_loop_question.rs`（packet） | `packet_requires_every_human_field`、`packet_rejects_malformed_fields`、`urgency_not_allowed`、`objective_settled`、`operator_skips_fields` | `to = human` の必須欄・形・immediate の条件・決着した目的への質問の拒否。operator 宛ては経路の行だけ |
| task-api 同上（inbox-route） | `inbox_route_fields` | 受信箱の各件が `route`・`urgency`・`digest_at` を持ち、値は経路の行と outbox の行から導く |
| task-core `src/notify.rs`（digest-core・digest-send） | `urgency_of_reads_only_cos_bodies`、`immediate_allowed_by_kind_or_deadline`、`next_digest_at_is_first_fire_after_created_at` | urgency の読みは 1 関数。即時の条件。集約の時刻は作成の後の最初の発火（UTC） |
| task-dispatch `src/dispatcher/tests/cos_chat_triage_fallback.rs`（digest-core） | `fallback_urgency_only_listed_kinds_immediate`、`fallback_urgency_question_is_daily` | CoS が判断しない fallback の行は障害の種類と期限 24 時間以内だけ immediate |
| celeris `src/config/tests.rs`（digest-core） | `digest_schedule_rejects_gap_over_24h` | 日・月・曜日が `*` でない式・別名・読めない式は読み込みエラー |
| celeris `src/notify/tests.rs`（digest-send） | `select_send_by_kind_and_time` | 選ぶのは届いてよい 3 kind だけ。即時が先 |
| celeris `tests/cos_delivery_suite/decision_loop_question_digest.rs`（digest-send） | `digest_waits_until_schedule`、`immediate_sent_before_digest`、`digest_not_resent`、`same_item_not_sent_twice`、`cos_stop_notice_stays_immediate`、`root_done_summary_joins_digest`、`digest_splits_one_message_per_tick`、`digest_row_after_fire_waits_for_next`、`digest_withdraws_resolved_items`、`digest_bad_item_does_not_block_others` | 集約まで送らない・1 通・再送しない・同じ件を 2 回送らない・即時が先・1900 字で件の境目で分割・取り下げ |
| celeris `tests/cos_delivery_suite/decision_loop_question_inbox_route.rs`（inbox-route） | `end_to_end_daily_immediate_operator` | resolve API → outbox → 送信 → 受信箱の `route` の通し。operator の件は送られず `route = operator` |

既存の試験で検出できない理由は各 WU の記録の表にある（どれも、直す前は欄・関数・経路が無いか、「pending の行は次の tick で 1 件ずつ送る」を前提にしていた）。

## repro → fix（commit は件名で挙げる）

repro の結果は各 WU が repro の commit の上で流した結果（WU の記録）。統合後の HEAD では fix の側（全件 pass）を流し直した（上の表）。
repro の側は統合後に流し直していない。

| WU | repro の commit（件名） | repro の結果 | fix の commit（件名） |
|---|---|---|---|
| packet | question-digest packet repro: decision_loop_question_ の試験（to = human の必須欄の欠けと形の誤りが 422、immediate の条件、決着した目的への質問が 422、operator は影響なし）を足す（直す前の code で落ちる） | `cargo nextest run -p task-api --test cos_delivery_suite_b --no-fail-fast -E 'test(/decision_loop_question_/)'` → exit 100、5 run / 4 failed（欄が無く 400 `unknown field deadline_at` など。通った 1 件は operator の見張り） | question-digest packet fix: to = human の escalation packet に objective_key・decide_now_reason・deadline_at・on_no_answer・urgency・options[].consequence を足して background・on_answer と共に必須にし、immediate の条件と objective-ledger で決着した目的への質問を 422 にする（既存の試験の packet を新しい形に直し、API の schema と説明を更新）／question-digest packet health: 今の時刻を validate_packet の中で human_packet::check に渡し、resolve の行数を base に戻す（size.responsibility-growth）。WU の記録に不合格の原因と検査の結果を書く |
| digest-core | digest-core repro: urgency の読み取り・即時の条件・集約の時刻・digest_schedule の 24 時間超の拒否・fallback の urgency を確かめる decision_loop_question_ の試験（直す前の code で落ちる） | `cargo test --no-run --lib` を task-core・task-dispatch・celeris で → 3 つとも exit 101（`Urgency`・`urgency_of`・`immediate_allowed`・`next_digest_at`・`NotifyConfig.digest_schedule`・`fallback_body` の引数が無い） | digest-core fix: task_core::notify に Urgency・urgency_of・immediate_allowed・next_digest_at、CronSchedule::fires_every_day、[notify] digest_schedule と読み込みの検査、fallback の packet の urgency を足す／digest-core fix（循環）: notify から config への依存を消し、digest_schedule の読み込みエラーは Config::validate が digest_cron の誤りから作る。config の読み込みの試験を config/tests.rs に移す |
| digest-core（欄の形） | digest-core repro（欄の形）: digest_schedule は 5 欄で日・月・曜日が * の式だけを通すことを確かめる（直す前の code は 1-31 と別名を通して落ちる） | `cargo nextest run --lib -p celeris -E 'test(decision_loop_question_)'` → exit 100、1 run / 1 failed（`0 0 1-31 * *` が通った） | digest-core fix（範囲と責務）: cron.rs の fires_every_day を消して digest_cron の欄の形の検査に置き換え、fallback の urgency の判定を task_core::notify::fallback_urgency に移して dispatcher module の行を増やさない |
| digest-send | digest-send repro: 通常の質問が日次の集約まで送られず 1 通にまとまること・即時の件は 1 件ずつ・再送しない・fallback と escalation で 2 回届かないことを確かめる decision_loop_question_ の試験（直す前の送信の選択で落ちる） | `cargo nextest run -p celeris --test cos_delivery_suite --no-fail-fast -E 'test(/decision_loop_question_/)'` → exit 100、10 run / 10 failed（集約の前の tick で 1 件ずつ送られた、先に作られた daily が即時より先に送られた、1 通に 1 件） | digest-send fix: notifier を即時と日次の集約に分ける。select_send が行を選び、outbound::next_message が送信の直前の確認と文面までを組み立て、digest::render が目的ごとに並べた 1 通を作る |
| inbox-route | inbox-route repro: GET /api/v1/inbox/items の各件に route・urgency・digest_at が無く、API から webhook までの通しで operator の件が route = operator で見えないことを確かめる decision_loop_question_ の試験（直す前の code で落ちる） | `cargo nextest run -p task-api -p celeris --test cos_delivery_suite_b --test cos_delivery_suite -E 'test(/decision_loop_question_inbox_route_fields\|decision_loop_question_end_to_end/)' --no-fail-fast` → exit 100、2 run / 2 failed（`route missing`、`left: Null, right: "operator"`） | inbox-route fix: GET /api/v1/inbox/items の各件に route・urgency・digest_at を出す（cos_notification_routes の経路と task_core::notify の urgency_of・next_digest_at を読むだけ）。human_packet.rs の一時の写しを消して task_core の Urgency・immediate_allowed・is_objective_key を使い、docs/api/v1 と web/api/generated を作り直す／inbox-route fix（責務の大きさ）: [notify] の 3 欄（secret_id・web_base_url・digest_schedule）を ApiSettings.notify と Inner.notify の 1 欄にまとめ、size.responsibility-growth（型の field の数）を base より増やさない |

repro の後に試験の期待を直した所（どれも期待の誤りで、守る不変条件は変えていない）は各 WU の記録にある: packet の 2 か所（enum にした欄の空白と未知の値は
body の読み込みの 422 `validation`、`deadline_at` のずれ）、digest-core の `next_digest_at` の期待 1 か所、digest-send の `attempts` の期待 1 か所。
digest-core の `decision_loop_question_fires_every_day_by_field_shape` は対象の関数と一緒に消し、同じ式の拒否を `…_digest_schedule_rejects_gap_over_24h` に移した。

ADR A12-3 が名を挙げた `decision_loop_question_cos_hold_immediate` は無い。CoS の停止の知らせ（task 01M9Y7AAFFDE）は提出時の HEAD にも main にも無い
（`git log --oneline main --grep='01M9Y7AAFFDE' | wc -l` → 0、`grep -rln 'skill-hold\|skill_hold' crates/ config/ | wc -l` → 0）。送信の側は
「`urgency = immediate` の fallback の行は待たない」ことを `…_cos_stop_notice_stays_immediate` で固定した。

## 撤去した送信経路

| 撤去した物 | 置き換えた物 | 確認 |
|---|---|---|
| `celeris::notify::select_routes_batch`（届いてよい最も古い 1 行を毎回の interval で送る選択）と、それを直接呼ぶ試験の assert | `celeris::notify::select_send`（即時の 1 件か、集約の時刻を過ぎた daily の束） | `grep -rn 'select_routes_batch' crates/ config/ docs/` → 該当なし |
| `daemon/tick_loop.rs` の、`RootDoneSummary` を送信の直前の確認なしで 1 root ごとに即時に送る分岐（`Ok(Sendable::Send)`） | 日次の集約に入る（`…_root_done_summary_joins_digest`）。確認を飛ばす理由（元の待ちが無い）は `notify::digest` の側に移った | `grep -n 'RootDoneSummary' crates/celeris/src/daemon/tick_loop.rs crates/celeris/src/notify/triage.rs` → 該当なし |
| daily の行に 1 件ごとに `notify::triage::render` を当てる経路（tick の入口）と、`triage::render` の `RootDoneSummary` の分岐 | `notify::outbound::next_message` → `notify::digest::render`（目的ごとの 1 通）。`triage::render` は immediate の 1 件の文面だけに残る | tick_loop の送信は `notify::outbound::next_message` の 1 か所（`tick_loop.rs:449`） |
| 試験の harness が tick の順を手で写していた 4 か所（`cos_chat_triage_scenarios`・`root_done_summary`・`credential_wait_notify`・`daemon/classify_tick/e2e`） | `crates/celeris/tests/support/notifier.rs`（tick と同じ `next_message` を呼ぶ） | digest-send の記録 |
| `task_core::notify::oldest_unsent_daily`（digest-core が足し、digest-send が呼び手を無くして消した） | `next_digest_at(schedule, created_at)` を行ごとに当てる | `grep -rn oldest_unsent_daily crates/` → 該当なし |
| packet の一時の写し（`human_packet.rs` の `Urgency`・`immediate_allowed`・`IMMEDIATE_SOURCE_KINDS`・`IMMEDIATE_WINDOW`・`is_objective_key` と unit 試験 2 件） | `task_core::notify::{Urgency, immediate_allowed}`・`task_core::objective_decisions::is_objective_key`（`pub` にした） | inbox-route の記録 |

## config の欄

- 消した欄は無い（`git diff --stat $(git merge-base HEAD main) HEAD -- crates/celeris/src/notify.rs` の `NotifyConfig` の差分は `digest_schedule` の追加 1 行だけ。
  `fallback_after_secs`・`interval_secs` は意味が違うので残した。D5・A12-7）。
- 足した欄は `[notify] digest_schedule`（文字列、5 欄の cron 式、UTC 固定、既定 `"0 0 * * *"`）。日・月・曜日のどれかが `*` でない式、`@daily` などの別名、
  読めない式は config の読み込みエラーで daemon は起動しない。`config/celeris.example.toml` の `[notify]` と `docs/ops/inbox-notifications.md` の表に 1 行ある。
- API の型 `ApiSettings` の `notify_secret_id`・`notify_web_base_url` は `notify: NotifySettings { secret_id, web_base_url, digest_schedule }` の 1 欄に
  まとめた（config の欄ではなく celeris から task-api に渡す内部の型。inbox-route）。

## ADR A12 と実装の違い

ADR の付記 A12-9 に足した（A12-2 の `NotifyConfig::validate`・`CronSchedule::fires_every_day`、A12-5 の集約の時刻と文面の細部、A12-6 の欄の置き場所と
endpoint、A12-8 の試験の名前）。D5・A12 の意味（必須欄・即時の条件・集約の時刻の決め方・1 件 1 経路・撤去の対象）は変わっていない。

## 本番への移行

DB の migration は無い。消した config の欄は無いので、本番 config は書き換えなくても読める。昇格の後に変わること: 通常の質問・CoS 不在の退避・root の
完了の要約は毎日 00:00Z（9 時 JST）の 1 通で届き、重大障害の種類と期限 24 時間以内の件だけが次の tick で届く。昇格の時点で未送信の行のうち、直前の
集約の時刻より前に作られた行は最初の tick で、後の行は次の集約で届く。API キーの登録のお願い（`credential_wait`）も一覧に無いので日次になる
（受信箱にはすぐ出る）。

### 人の作業

1. 必須欄と CoS の skill の版を同じ release で入れる。この task の code は `to = human` の escalate に必須欄を求めるが、CoS の skill
   （`config/skills/cos-inbox-triage`。提出時の HEAD で `policy_version = "13"`）の escalate の説明には必須欄がまだ無い（`grep -rln 'decide_now_reason'
   config/` → 該当なし）。skill が新しい欄を書く版（unit skills-v15）を含まない release を昇格すると、CoS の `to = human` の escalate は全て
   422 `cos_escalation_invalid` になり、人への質問は CoS の判断を経ずに fallback（`fallback_after_secs` の後）でだけ届く。昇格は skills-v15 が
   main に入った後の release にし、`[cos.triage] policy_version = "15"` への書き換えと reload を同じ回で行う（ADR D8 の人の作業 (2)。版を上げると
   書き換えるまで CoS run が止まる）。
2. 集約の時刻を既定（`0 0 * * *` = 00:00Z）から変えるときだけ、本番 config（`~/.config/celeris/config.toml`）の `[notify]` に
   `digest_schedule = "<5 欄の式>"` を書いて reload する。日・月・曜日は `*` のまま（例 `0 22 * * *` = 7 時 JST）。変えないなら書かない。
3. GUI の「リリース」画面から昇格する（運用者の作業の 1 の後）。

### 運用者の作業（Celeris の外、本番 host。昇格の前に行う）

外部の運用者の台本は本番 host の `~/.local/celeris/inbox_watch_6h.sh`（10 行）と `inbox_diff.py`（45 行）。今の版は
`http://127.0.0.1:7710/api/v1/inbox` を読み、`approvals`・`questions`・`drafts`・`attention`・`browser_waits`・`decisions` の新しい件を全て拾う
（既読は `inbox_seen.txt`）。このままだと CoS が Discord で人に送った件も運用者から人に届く。`docs/ops/external-operator.md` §1 は旧い巡回を
廃止すると書いているが、台本は本番 host に残っている（台本が今も起動されているかは未確認）。使い続けるなら、昇格の前に次のように替える。

1. 今の台本を写して残す: `cp ~/.local/celeris/inbox_diff.py ~/.local/celeris/inbox_diff.py.pre-digest` と `inbox_watch_6h.sh` も同じ。
2. `inbox_watch_6h.sh` の読む API を `/api/v1/inbox` から `/api/v1/inbox/items` に替える（旧来の `GET /inbox` には `route` が無い）。
3. `inbox_diff.py` が拾う件を `route == "operator"` の件（CoS が外部の運用者に回した件。Discord には送られない）だけに限る。鍵は
   `<kind>:<id>@<created_at>`（件の版）にする。時間の条件は置かない（repair-1、ADR 付記 A12-10）。
   `route` が null の件は拾わない。daemon が CoS の判定（escalation）か fallback で必ず人への経路を書き、fallback の時計は `created_at` ではなく
   到着・件の run の開始・thread の直前の run の終わりの遅い時刻から数える。`created_at + fallback_after_secs` で拾うと、前の run の後ろで待った件を
   運用者が拾った後に CoS か fallback が人にも送る（二重転送）。
   `route` が `"escalation"`・`"fallback"` の件も拾わない（Celeris が Discord で人に届ける。`urgency = "daily"` の件は `digest_at` に、
   `"immediate"` の件は次の tick に届く）。
   ```python
   # inbox_diff.py の判定の核（stdin は GET /api/v1/inbox/items の JSON）
   import json, sys
   for it in json.load(sys.stdin).get("items") or []:
       if it.get("route") == "operator":
           print(f'{it["kind"]}:{it["id"]}@{it["created_at"]}')
   ```
4. 確かめる command（昇格の後、read-only）:
   - 全件に 3 つの鍵があること:
     `curl -s -H "Authorization: Bearer $(cat ~/.config/celeris/api.token)" http://127.0.0.1:7710/api/v1/inbox/items | jq '[.items[] | has("route") and has("urgency") and has("digest_at")] | all'` → `true`
   - 拾う件の一覧と経路: `… /api/v1/inbox/items | jq -c '.items[] | {kind, id, created_at, route, urgency, digest_at}'`。台本が出した件が
     `route == "operator"` の件だけであることを照らし合わせる。
   - operator 宛ての件が送られていないこと: `GET /api/v1/cos/inbox?state=escalated` の `addressee == "operator"` の件が、上の一覧で
     `route == "operator"`・`urgency == null` であること。
   - 集約の時刻（既定 00:00Z）の後に同じ一覧を読み、その前に `urgency == "daily"` で `digest_at` を持っていた件の `digest_at` が null
     （送信済み）になったこと、Discord に集約の 1 通（1900 字を超えるときは続きの通）が届いたことを確かめる。ADR D8 が挙げた `GET /api/v1/notify`
     は提出時の HEAD に無い（outbox を読む API は `GET /api/v1/inbox/items` の 3 欄だけ。`GET /api/v1/notifications` は notice の一覧で outbox ではない）。

## repair-1（最終 review の不合格 2 点、2026-12-17）

- (1) 期限切迫と一覧の障害の即時を Rust が決めるようにした。`task_core::notify::fallback_urgency` を `required_urgency` に改名し、API の packet の
  検査（`human_packet.rs`）が packet の `urgency` をこの値と照らす。`daily` で期限 24 時間以内か一覧の障害の件は 422 `cos_escalation_urgency_required`
  （経路の行と outbox の行を作らない）。fallback の行は前と同じ関数の値。ADR 付記 A12-10。
- (2) 運用者の台本は `route == "operator"` の件だけを拾う（「運用者の作業」3 を書き換えた）。`route` が null で `created_at + fallback_after_secs` を
  過ぎた件を拾う規則は、daemon の fallback の時計（到着・件の run の開始・直前の run の終わりの遅い時刻）とずれて二重転送になるので消した。
  `docs/api/v1/api.md`・`docs/api/v1/inbox-notifications.md`・`question-digest/inbox-route.md` も同じ規則に直した。
- 足した試験: `decision_loop_question_urgency_required_when_deadline_near`・`decision_loop_question_operator_picks_only_operator_route`（task-api）、
  `decision_loop_question_required_urgency_imminent_or_failure_is_immediate`（task-core）。直す前の code での実行はしていない（未実行）。
  直す前は 422 の code `cos_escalation_urgency_required` が無く、期限 2 時間の `daily` は 200 で通るので、前者は落ちる。
- 実行（提出時の HEAD）: `cargo nextest run -p task-core -p task-dispatch -p task-api -p celeris --no-fail-fast -E 'test(/decision_loop_question_/) | test(committed_schema_matches_generated)'`
  → 34 tests run: 34 passed。`docs/api/v1/api-v1.schema.json` と `web/api/generated/schema.json` は `UPDATE_SCHEMA=1` と `node web/scripts/gen-types.mjs` で
  作り直した（`EscalationPacket.urgency` の説明の 1 行）。全体の `bash scripts/dev/test-affected.sh` はこの repair の壁時計（1800 秒）では流していない。

## 切り戻し

1. release の rollback（GUI の「リリース」画面、または `scripts/selfdeploy/promote.sh` で前の release へ。人の作業）で code は戻る。
   DB の migration は無いので DB の扱いは要らない。未送信の日次の行は、戻した release の notifier が 30 秒ごとに 1 件ずつ送る（本文に足した欄は読まれないだけ）。
2. `[notify] digest_schedule` を本番 config に書いていたら、rollback の前に消して reload する（戻した release はこの欄を知らず、知らない欄は読み込みエラーで
   daemon が起動しない）。書いていなければ何もしない。
3. `policy_version` を 15 に上げていたら 14 に戻す（ADR D8）。
4. 外部の台本を旧版に戻す（運用者の作業）: `cp ~/.local/celeris/inbox_diff.py.pre-digest ~/.local/celeris/inbox_diff.py`、`inbox_watch_6h.sh` も同じ。
   戻した release の `GET /api/v1/inbox/items` には `route` が無く、新しい台本は 1 件も拾わない（旧い release では operator 宛ての件も旧い台本で拾う）。

## 未解決事項

- CoS の停止の知らせ（task 01M9Y7AAFFDE）の source kind は main に無いので `IMMEDIATE_SOURCE_KINDS` に入っていない。入った後に 1 行足し、試験
  `decision_loop_question_cos_hold_immediate` を task-dispatch の fallback の試験に足す（A12-3）。
- 即時の 1 件の文面（`triage::render`）は変えていないので、今決める理由・選択の結果・期限・無回答時は Discord の文に出ない（web の link 先で読む）。
- POST の途中（最長 10 秒）に CoS が同じ件の fallback を取り下げて人に回すと 2 回届きうる。POST の後、記録の前に daemon が落ちた場合も同じ。
  直す前からある限界で、この変更で窓は広がっていない（digest-send の記録）。
- `credential_wait` は日次になる（上の「本番への移行」）。即時にするかは A12-3 の一覧の変更。
- 旧来の `GET /api/v1/inbox` には `route` を足していない。消すかは決めていない。
- 運用者の台本が今も起動されているか、人の端末への push の条件は未確認（`path-table.md`）。

## 提案

なし
