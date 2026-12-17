---
title: objective-decision-loop question-digest digest-core — urgency の読み取り・集約の時刻・digest_schedule・fallback の urgency
tasks: [01MA25NM00C177S2SR8VG1MKR4]
status: done
updated: 2026-12-17
---
# question-digest / digest-core: 送信側の決定的な部品（ADR 付記 A12-1〜A12-3）

完了日: 2026-12-17。基準は `$CELERIS_WU_BASE`（工程 design の統合後）。送信の選択（`select_routes_batch`）と tick_loop は変えていない
（digest-send の担当）。

## 結論

- `task_core::notify` に `Urgency`（`daily` | `immediate`、serde は snake_case）・`urgency_of`・`IMMEDIATE_SOURCE_KINDS`・
  `IMMEDIATE_DEADLINE_WINDOW`（24 時間）・`immediate_allowed`・`oldest_unsent_daily`・`next_digest_at` を置いた。時計はすべて引数。
  `next_digest_at` は `task_core::cron::next_after` を `CronTz::posix("UTC0")` で呼ぶ（host の zoneinfo に依らない）。
- `celeris::notify::NotifyConfig` に `digest_schedule`（既定 `"0 0 * * *"`、`DEFAULT_DIGEST_SCHEDULE`）と `digest_cron()`（式を読む唯一の関数。
  誤りは文字列）を足し、`Config::validate` が `digest_cron()` の誤りを `ConfigError::Invalid` にする。読めない式は
  `invalid config: [notify] digest_schedule: invalid cron expression …`、5 欄の日・月・曜日のどれかが `*` でない式は
  `invalid config: [notify] digest_schedule must fire at least once every day …` で読み込みエラー。
- `task_core::notify::fallback_urgency(source_kind, deadline, now)`: CoS が判断しない行の urgency（`immediate_allowed` の件は immediate、他は
  daily）。`task_dispatch::dispatcher::cos_chat::fallback::fallback_body` は `now` を受け、本文 JSON の `route` の隣にこの値を `urgency` として書く
  （`FallbackSource.due_at` は元の待ちの `InboxItem.due_at`、通知の束は `None`）。
- ADR A12 の文と違う点は 2 つ（どちらも検査の結果で、意味は A12-2 のまま）。ADR の本文はこの WU の範囲の外なので直していない。
  1. `NotifyConfig::validate` は置かない。`notify` から `config` を参照すると `config` ↔ `notify` の循環になり repo-health の `deps.cycle` が落ちる。
  2. `CronSchedule::fires_every_day` は置かない（`crates/task-core/src/cron.rs` はこの WU の範囲 check の外）。`digest_cron()` が欄の形を見て、
     日・月・曜日が `*` そのものの 5 欄の式だけを通す。毎日発火する式でも `@daily` などの別名と `1-31` の形は断る（誤りの文に書き方を出す）。
- `config/celeris.example.toml` の `[notify]` と `docs/ops/inbox-notifications.md` の表に `digest_schedule` を 1 行足した（`[cos.triage]` と
  `policy_version` は触っていない）。

## 実装前 brief

1. 根本原因: outbox の行に「即時か日次か」が無く、notifier（`select_routes_batch`）は通常の質問も escalate ごとに即時に送っていた。
   集約の時刻の決め方と即時の条件も Rust に無かった。
2. 責務 owner: 行の読み（`task_core::notify`）、cron 式（`task_core::cron`）、config（`celeris::notify::NotifyConfig`）、fallback の行の書き手
   （`cos_chat::fallback::fallback_body`）。
3. 既存の再利用先: `task_core::cron::CronSchedule` と `next_after`（cron_jobs の行は使わない。A12-2）、`ConfigError::Invalid`、
   `task_ops::cos_first_response::parse_ts`、fallback の試験の fixture（`fixture_script`・`fallback_body()`）。
4. 選択肢: (a) 本文 JSON の `urgency` を各読み手が読む、(b) `task_core::notify::urgency_of` 1 つで読む → (b)（A12-1。二重実装を避ける）。
   24 時間超の判定は式の走査でなく欄の形で決める（A12-2）。(c) `cron.rs` に `fires_every_day` を足す案は範囲 check の外、(d) `next_after` で日を
   走査する案は A12-2 が退けているので、(e) `digest_cron()` で 3 欄が `*` そのものかを見る案を採った。
5. 新しい状態・分岐・fallback・port: 本文 JSON の欄 `urgency`（表・列は足さない）と config の欄 `digest_schedule`。「欄が無い = daily」は
   定義（root の要約と同じ読み）で互換分岐ではない（A12-1）。新しい fallback・port は無し。
6. 撤去対象: この WU には無い。旧い送信経路（`select_routes_batch`・RootDoneSummary の即時の近道・daily への `triage::render`）は digest-send が
   同じ工程で消す（A12-7）。
7. 不変条件と試験: 下の 6 件。

## 試験（守る不変条件と、既存の試験で検出できない理由）

| 試験 | 不変条件 | 既存で検出できない理由 |
|---|---|---|
| `task-core` `decision_loop_question_urgency_of_reads_only_cos_bodies` | 即時は CoS の 2 kind の本文 JSON の `urgency = "immediate"` だけ。root の要約・欄なし・JSON でない・別の値は daily | 本文 JSON の `urgency` を読む試験が無い |
| `task-core` `decision_loop_question_immediate_allowed_by_kind_or_deadline` | 即時を許すのは障害の 6 kind か期限 24 時間以内（過ぎた件を含む）だけ | 即時の条件が無かった |
| `task-core` `decision_loop_question_next_digest_at_from_oldest_unsent_daily` | 次の集約 = 未送信の daily の最古の後の最初の発火（UTC）。即時・送信済みは数えない。発火を跨いだ行は過去の時刻になる | 集約の時刻の関数が無かった |
| `celeris` `config::tests::decision_loop_question_digest_schedule_rejects_gap_over_24h` | 既定 `0 0 * * *`。日・月・曜日が `*` でない式（`0 0 * * 1-5`・`0 0 1 * *`・`0 0 1-31 * *`・`@weekly`・`@daily` など 8 件）と読めない式は `Config::load_text` の読み込みエラー | 既存の `[notify]` の試験は未知の欄の拒否だけを見る |
| `task-dispatch` `decision_loop_question_fallback_urgency_only_listed_kinds_immediate` | fallback の行は障害の kind（`InboxKind::as_str` の綴りであることも確かめる）と期限 24 時間以内だけ immediate、他は daily | fallback の試験は `urgency` を読まない |
| `task-dispatch` `decision_loop_question_fallback_urgency_question_is_daily` | CoS 不在の通常の質問の fallback の行は `daily`（fixture の通しの経路） | 同上 |

## commit（件名）

- `digest-core repro: urgency の読み取り・即時の条件・集約の時刻・digest_schedule の 24 時間超の拒否・fallback の urgency を確かめる decision_loop_question_ の試験（直す前の code で落ちる）`
- `digest-core fix: task_core::notify に Urgency・urgency_of・immediate_allowed・next_digest_at、CronSchedule::fires_every_day、[notify] digest_schedule と読み込みの検査、fallback の packet の urgency を足す`
- `digest-core record: repro と fix の試験の結果・検査・本番への移行・未解決事項を digest-core.md に書く`
- `digest-core fix（循環）: notify から config への依存を消し、digest_schedule の読み込みエラーは Config::validate が digest_cron の誤りから作る。config の読み込みの試験を config/tests.rs に移す`
- `digest-core record: 循環の修正と試験の移動を digest-core.md に書く`
- `digest-core repro（欄の形）: digest_schedule は 5 欄で日・月・曜日が * の式だけを通すことを確かめる（直す前の code は 1-31 と別名を通して落ちる）`
- `digest-core fix（範囲と責務）: cron.rs の fires_every_day を消して digest_cron の欄の形の検査に置き換え、fallback の urgency の判定を task_core::notify::fallback_urgency に移して dispatcher module の行を増やさない`
- `digest-core record: 前回の check の不合格 2 件の原因と直し方・検査の結果を digest-core.md に書く`
- `digest-core record: test-affected の結果を digest-core.md に書く`

## 前回の check の不合格と直し方（run 2）

| 落ちた check | 原因 | 直し方 | 直した後 |
|---|---|---|---|
| 範囲 check（`out of scope: crates/task-core/src/cron.rs`） | `fires_every_day` を範囲の外の `cron.rs` に足していた | `cron.rs` を base に戻し、`digest_cron()` が欄の形を見る | exit 0 |
| `celeris:repo-health/1` の `size.responsibility-growth`（単位 `crates/task-dispatch/src/dispatcher`） | `fallback.rs` の追加 10 行で、閾値 8000 を超えている module の本体が 31377 行に増えた | 判定を `task_core::notify::fallback_urgency` に移し、`notice_source` は `..FallbackSource::default()` を使い、`fallback_inbox_item` の同じ表の 2 回引きを 1 回にした（返す値は同じ） | 31366 行（base より 1 行少ない）、verdict=pass |

## repro（直す前の code = repro の commit で実行）

新しい関数・欄が無いため、3 crate とも試験の build が失敗した（試験は 1 件も走らない）。

- `cargo test --no-run --lib -p task-core` → exit 101、`could not compile task-core (lib test) due to 31 previous errors`
  （E0425 `immediate_allowed`・`next_digest_at`・`oldest_unsent_daily`・`urgency_of`・`Urgency`・`IMMEDIATE_SOURCE_KINDS` が無い、
  E0599 `CronSchedule::fires_every_day` が無い）
- `cargo test --no-run --lib -p task-dispatch` → exit 101、`due to 3 previous errors`（E0061 `fallback_body` が 3 引数、
  E0425 `task_core::notify::IMMEDIATE_SOURCE_KINDS` が無い、E0560 `FallbackSource` に `due_at` が無い）
- `cargo test --no-run --lib -p celeris` → exit 101、`due to 4 previous errors`（E0609 `NotifyConfig.digest_schedule` が無い ×3、
  E0599 `digest_cron` が無い）

repro（欄の形）の commit で実行（`digest_cron` が `fires_every_day` を使っていた code）:

- `cargo nextest run --lib -p celeris -E 'test(decision_loop_question_)'` → exit 100、`1 test run: 0 passed, 1 failed`
  （`config/tests.rs:2648` で panic。`0 0 1-31 * *` が読み込みエラーにならず通った）

repro の後に試験を変えた所は次の 3 つ。他の試験は repro のまま。

- `next_digest_at` の期待 1 か所: `2026-12-17T08:00:00+09:00`（= UTC 12-16 23:00）の次の発火は UTC 12-17 0:00 で、repro の期待（12-18）が誤りだった。
- celeris の試験は `notify/tests.rs` から `config/tests.rs` に移した（`Config` を `notify` の下から参照しないため）。
- `decision_loop_question_fires_every_day_by_field_shape` は、対象の関数と一緒に消した。絞った式を断ることは celeris の
  `decision_loop_question_digest_schedule_rejects_gap_over_24h` が config の読み込みで確かめる（`0 0 * 1-6 *`・`0 0 1 * 1` をそちらに移した）。

## fix（提出時の HEAD で実行）

- `cargo nextest run --lib -p task-core -p task-dispatch -p celeris -E 'test(decision_loop_question_) | test(cos_chat_triage_fallback) | test(/^notify::/) | test(notify_defaults) | test(/^cron::/)'`
  → exit 0、53 tests run: 53 passed（新しい 6 件と、既存の fallback・notify・cron の試験）
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- 計画の範囲 check（`CELERIS_WU_SCOPE_PATHS`）→ exit 0
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base "$CELERIS_WU_BASE" --head worktree --policy-version 1` → exit 0、
  verdict=pass、fail_grade=0・new=0・worsened=0
- `bash scripts/dev/test-affected.sh` → exit 0、9375 tests run: 9375 passed・35 skipped（web の型検査と unit 試験、ts-verify、repo-health の
  verdict=pass を含む。21 分 22 秒）。この行を書いた record の commit だけが後にあり、code は同じ

## 本番への移行

- 消した config の欄は無い。`[notify] digest_schedule` は既定 `0 0 * * *`（UTC）なので、本番 config は書き換えなくても読める。
  本番 config に日・月・曜日が `*` でない式や `@daily` などの別名を書くと daemon は起動しない（読み込みエラー）。
- この WU だけでは送信の挙動は変わらない（notifier は digest-send が置き換える）。fallback の行の本文に `urgency` が増えるだけ。

## 未解決事項

- ADR A12-2・A12-8 は `CronSchedule::fires_every_day` と `NotifyConfig::validate` を名指ししている。実装は `NotifyConfig::digest_cron` と
  `Config::validate` なので、ADR を変えられる unit（record）がこの 2 か所の文を直す。
- CoS の停止の知らせ（task 01M9Y7AAFFDE）の source kind は base に無いので `IMMEDIATE_SOURCE_KINDS` に入れていない（A12-3）。入った後に
  1 行足し、試験 `decision_loop_question_cos_hold_immediate` を `crates/task-dispatch` の fallback の試験に足す。
- `IMMEDIATE_SOURCE_KINDS` の綴りと `InboxKind::as_str` の一致は task-dispatch の試験が確かめる（task-core は task-ops に依存できない）。

## 提案

なし
