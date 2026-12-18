---
title: objective-decision-loop question-digest addendum — D5 の実装の細部を ADR 付記 A12 に固定する
tasks: [01MA25NM00C177S2SR8VG1MKR4]
status: done
updated: 2026-12-17
---
# question-digest / addendum: D5 の実装の細部（ADR 付記 A12）

完了日: 2026-12-17。基準は `$CELERIS_WU_BASE`（段 close の統合後の main）。code は変えていない。

## 結論

`agent-docs/adr/2026-12-16-objective-decision-loop.md` の末尾（A11 の後）に `### A12 question-digest の実装の細部` を足し、後続の 4 WU
（packet・digest-core・digest-send・inbox-route）が同じ前提で書けるよう、Objective の (1)〜(7) を A12-1〜A12-7 に、WU ごとの分担と試験の
名前を A12-8 に書いた。

- A12-1 `urgency` は outbox の行の本文 JSON の欄。読む関数は `task_core::notify::urgency_of` の 1 つ。`RootDoneSummary` は常に `daily`。列も表も足さない。
- A12-2 集約の時刻は `[notify] digest_schedule`（cron 式、UTC、既定 `0 0 * * *`）を `CronSchedule` で読み、`next_after(schedule, 最も古い未送信の daily の
  created_at)`。`cron_jobs` の行は使わず、D5 の「cron の job 1 件」の文を改めた（理由: job は task を作る仕組みで、通知のための分岐は共通の仕組みへの
  局所の hook と二重の正本になる）。24 時間を超える間隔は「日・月・曜日の 3 欄が `*`」の同値で config の読み込みエラーにする。
- A12-3 `immediate` の条件は `immediate_allowed(source_kind, deadline, now)` の 1 関数（`deadline` が 24 時間以内、または `IMMEDIATE_SOURCE_KINDS` の定数に入る）。
- A12-4 `to = human` の必須欄（`background`・`on_answer` を延ばし、`objective_key`・`decide_now_reason`・`options[].consequence`・`deadline_at`・
  `on_no_answer`・`urgency` を足す）と 422 の code（`cos_escalation_invalid`・`cos_escalation_urgency_not_allowed`・`cos_escalation_objective_settled`）、
  objective-ledger の `close`・`reject`・再評価前の `hold` の目的への質問を断ること。
- A12-5 集約の文面（`objective_key` ごと、各件に必須欄、`CONTENT_MAX_CHARS` で件の境目で分割、1 tick に 1 通、各件に `withdraw_if_resolved`。
  `RootDoneSummary` には当てない）。
- A12-6 `GET /api/v1/inbox` の `route`・`urgency`・`digest_at` と、運用者の台本が拾う条件。
- A12-7 撤去の名指し（`select_routes_batch` と試験 4 か所・harness の写し 4 か所、tick_loop の `RootDoneSummary` の即時の近道、daily の 1 件ごとの `render`）。

## 受け入れ条件ごとの証拠（提出時の HEAD で実行）

0. ADR に `### A12` の節があり (1)〜(7) がある: `grep -n '^### A12\|^#### A12-' agent-docs/adr/2026-12-16-objective-decision-loop.md` → `### A12` 1 行と
   `#### A12-1`〜`#### A12-8` の 8 行。
1. D5 の「cron の job 1 件」を改める理由: A12-2 の 4 つ目の項（`cron_jobs` は発火で task を作る仕組み。通知のための分岐は `local_hook_in_shared_interface`、
   job の行は `digest_schedule` との `dual_source_of_truth`）。
2. CoS の停止の知らせ（task 01M9Y7AAFFDE）が base にあるかの確認（A12-3 にも同じ command と結果を書いた）:
   - `git log --oneline $CELERIS_WU_BASE --grep='01M9Y7AAFFDE' | wc -l` → `0`
   - `git log --oneline $CELERIS_WU_BASE -i --grep='skill.hold\|停止の知らせ' | wc -l` → `0`
   - `grep -rln 'skill-hold\|skill_hold' crates/ config/ docs/` → 該当なし（語を持つのは `agent-docs/adr/2026-12-16-objective-decision-loop.md` だけ）
   結果: **base の main に入っていない**（`path-table.md` の S の行「未（main に無い commit 8 件）」と一致）。入った後に一覧へ足す経路は A12-3 に書いた。
3. この記録 `agent-docs/progress/2026-12-16-objective-decision-loop/question-digest/addendum.md` がある。

## 確認した base の code（A12 の行番号の根拠）

| 対象 | 場所（base） |
| --- | --- |
| `select_routes_batch` | `crates/celeris/src/notify.rs:117-134`（呼び出し: `tick_loop.rs:449`、試験 `notify/tests.rs:82`、`tests/notify.rs:214,274,355`、`cos_chat_triage_notify.rs:35-37`、harness の写し `credential_wait_notify.rs:324`・`classify_tick/e2e.rs:375`・`cos_chat_triage_scenarios.rs:59`・`root_done_summary.rs:273`） |
| `RootDoneSummary` の即時の近道 | `crates/celeris/src/daemon/tick_loop.rs:455-462`（`Ok(Sendable::Send)`） |
| `render`・`source_unresolved`・`withdraw_if_resolved` | `crates/celeris/src/notify/triage.rs:24,164,215` |
| `CONTENT_MAX_CHARS`・`excerpt`・`clamp_content` | `crates/celeris/src/notify.rs:27,99,109` |
| `EscalationPacket`・`EscalationOption`・`validate_packet`・`outbox_body` | `crates/task-api/src/cos/inbox.rs:105-125,82-89,372-450,768-791` |
| `fallback_body` | `crates/task-dispatch/src/dispatcher/cos_chat/fallback.rs:244-283`（`route: "fallback"` の本文 JSON） |
| `CronSchedule`・`next_after`・`CronTz` | `crates/task-core/src/cron.rs:441,636,372-392` |
| `notifications`・`cos_notification_routes` | `crates/task-core/migrations/0008_notifications.sql`、`0124_cos_operator_route.sql`（`route IN ('escalation','fallback','operator')`） |
| `cos_triage_outbox_claim`・`cos_triage_outbox_sendable` | `crates/task-core/src/chat/triage.rs:332,437` |
| `NotifyConfig`・`Config::validate` | `crates/celeris/src/notify.rs:36-64`、`crates/celeris/src/config/mod.rs:213,621` |
| objective-ledger の読み | `crates/task-ops/src/objective_ledger.rs:75,105,150`（`latest_by_key`・`settled_answer`・`due_reevaluations`）、`crates/task-core/src/objective_decisions.rs:193`（`is_objective_key`、private） |
| `InboxKind::as_str`・`InboxItem` | `crates/task-ops/src/human_inbox.rs:144-170,221` |
| `GET /api/v1/inbox` | `crates/task-api/src/handlers.rs:61` |

## 検査（提出時の HEAD で実行）

- `sh scripts/dev/progress-index.sh --check`、文書の検査、`sh "$CELERIS_WU_SCOPE_PATHS"`: 結果は下の「検査の結果」に書く。
- `bash scripts/dev/test-affected.sh`・clippy・fmt: この WU は文書だけを変えた（Rust・web の変更なし）。段の統合と unit record が流す。

## 検査の結果

提出時の HEAD で実行（文書だけの変更）。

| command | 結果 |
| --- | --- |
| `sh scripts/dev/progress-index.sh --check` | `progress-index --check: ok`、exit 0 |
| `sh scripts/dev/check-adr-numbers.sh` | `ok (504 files)`、exit 0 |
| `sh scripts/dev/check-doc-links.sh` | `check-doc-links: ok`、exit 0 |
| `sh scripts/dev/check-doc-layout.sh scripts/dev/docs-layout.tsv` | exit 0 |
| `python3 -I scripts/dev/check-architecture-map.py` | `OK: 1198 件のパスを確認した`、exit 0 |
| `sh "$CELERIS_WU_SCOPE_PATHS"` | 変更 path は ADR とこの記録の 2 file だけ、exit 0 |
| `grep -n '^### A12\|^#### A12-' agent-docs/adr/2026-12-16-objective-decision-loop.md` | `### A12` 1 行と `#### A12-1`〜`A12-8` の 8 行 |

## 本番への移行

この WU には無い（文書だけ）。config の欄 `[notify] digest_schedule` は digest-core が足し、既定値で動くので本番 config の書き換えは要らない。
運用者の台本の変更は inbox-route と unit record が手順として書く（A12-6）。

## 未解決事項

- CoS の停止の知らせ（task 01M9Y7AAFFDE、`cos:skill-hold`）は base の main に無い。`IMMEDIATE_SOURCE_KINDS` にその source kind を足す行と試験
  `decision_loop_question_cos_hold_immediate` は、S が main に入った後に足す（A12-3 の経路）。この task の中では digest-core が「未」と記録する。
- `CronTz::posix("UTC0")` が jiff で受理されることは digest-core の unit 試験で確かめる（この WU では code を動かしていない）。

## 提案

なし
