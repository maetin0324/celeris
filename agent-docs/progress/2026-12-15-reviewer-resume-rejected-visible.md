---
title: reviewer の resume の拒否を event に残し、受信箱で「resume の拒否が続いた」と区別して見せる
tasks: [01M9WYWM47GDSX4B36CQC3SYG5]
status: done
updated: 2026-12-15
---
# reviewer の resume の拒否を event に残し、受信箱で「resume の拒否が続いた」と区別して見せる

完了日: 2026-12-15

設計: [ADR 2026-12-15-reviewer-resume-rejected-visible](../adr/2026-12-15-reviewer-resume-rejected-visible.md)（D1〜D4）。
起点: [2026-12-15-lead-session-open-at-launch](2026-12-15-lead-session-open-at-launch.md) の提案 1。

## 原因（CoS の見立てを確かめた）

見立てどおり。`ReviewerSink::session_resume_failed`（`crates/task-dispatch/src/dispatcher/sinks.rs`）は Lead セッションの行を
retire して `tracing::warn` を出すだけで、event を残さなかった（WU の継続 session の `StoreSink` は `CONTINUATION_RESUME_REJECTED`
の `WorkerProgress` を残す）。`on_review_finished` の延期は `reviewer run infra failure: <message>`、上限は
`reviewer infra failure ×N: <message>` で、`<message>` は adapter の終わり方（`claude result: error_during_execution` など）だけなので、
resume の拒否と他の infra failure の区別が無かった。受信箱の failed の件（`task-ops/src/human_inbox.rs` の `Builder::attention`）は
この verdict の文をそのまま本文に出していた。直す前の code で、試験は events に印が無いこと（下の 1）と、受信箱の件の題が
`失敗: t（work）` のままであること（下の 2）を示した。

## 変更

commit（件名。基準は `git merge-base HEAD main`）:

- `reviewer-resume-rejected repro: resume を拒否された reviewer run の印が task の events に無く、受信箱の failed の件が拒否の連続を区別しないことを確かめる試験（直す前は 2 件落ちる）`
- `reviewer-resume-rejected fix: reviewer run の Lead session の resume の拒否を task の events に残し、延期と上限の verdict に印を付け、拒否が続いた失敗を受信箱の failed の件の題と本文で区別する`
- `reviewer-resume-rejected record: ADR・architecture map・進捗を書く`

変えた行:

- `crates/task-ops/src/derive.rs`: `REVIEWER_RESUME_REJECTED`（`lead session resume rejected`）、`reviewer_resume_rejected_note`（D1 の
  印の本文）、`reviewer_infra_failure_message`（D2。その reviewer run に印があれば説明の頭に印）、`consecutive_reviewer_resume_rejections`
  と `reviewer_infra_limit_message`（D3。拒否だけが上限を使い切ったら `reviewer infra failure ×N: lead session resume rejected ×<本数>: …`）、
  `reviewer_resume_rejection_streak`（D4。理由の文から本数を読む）を足した。`REVIEWER_INFRA_FAILURE_PREFIX` と
  `consecutive_reviewer_infra_failures` は変えていない。
- `crates/task-dispatch/src/dispatcher/sinks.rs`（`ReviewerSink::session_resume_failed`）: 行の retire の前に
  `self.progress(&reviewer_resume_rejected_note(reason))` で印を残す（1 行）。`StoreSink`（WU の継続 session の
  `CONTINUATION_RESUME_REJECTED`）は触っていない。
- `crates/task-dispatch/src/review_decision.rs`: `ReviewerFailureFacts`・`ReviewerFailure`・`reviewer_failure` を足した（延期の数・上限・
  延期と上限の文。供給側の失敗は `max_requeues`・`REVIEWER_REQUEUED_PREFIX`・`requeue limit (N) reached: …` のまま）。
- `crates/task-dispatch/src/dispatcher/review_verdict.rs`（`on_review_finished`）: 延期の数・上限・延期の文・上限の文を
  `review_decision::reviewer_failure` から取る（if/else の 2 か所を置き換え）。`crates/task-dispatch/src/dispatcher.rs` は使わなくなった
  `task_ops::derive` の 4 つの import を外し、試験（`dispatcher/tests/mod.rs`）が import する。
- `crates/task-ops/src/human_inbox.rs`: failed の件の題と本文を `failed_title`・`failed_detail` で作る。本数が読めたら題は
  `失敗: <題>（<分類>・reviewer の resume の拒否が <本数> 回続いた）`、本文の頭は
  `reviewer run が <本数> 本続けて部署の Lead session の resume を拒否され、判定できなかった（成果物の不合格ではない）。`。
  読めなければ今までと同じ。推奨・分類・選択肢は変えない。
- API の型（`InboxItem`・`AttentionItem`）・`docs/api/v1`・`web/api/generated`・web の画面は変えていない（web は題と本文をそのまま出す）。
- 文書: ADR 2026-12-15-reviewer-resume-rejected-visible（新規）、`docs/architecture-map.md` の継続セッションの行と review の判断の行。

## 試験（守る不変条件と、既存の試験で検出できなかった理由）

不変条件: resume の拒否は task の events から読める。拒否だけが `max_reviewer_retries` を使い切った失敗は、受信箱の failed の件で他の
reviewer infra failure と区別できる。延期の数え方・上限・verdict の頭は変わらない。既存の試験（`review.rs` の
`a_rejected_lead_session_resume_*`・`a_resume_rejection_that_still_produced_a_result_*`・`reviewer_infra_failure_retry_limit_*`）は行の
retire・延期・上限だけを見て、events の印と受信箱の文を見ないので検出できなかった。偽の adapter は実時間の sleep を使わない。

1. `crates/task-dispatch/src/dispatcher/tests/reviewer_resume_rejected.rs` の
   `reviewer_resume_rejected_leaves_a_mark_on_the_task_events`（受け入れ 2）: 同じ部署の 2 本目の review で、resume を頼んだ reviewer run
   （1 本目）が拒否されると、events に `reviewer run <その id>: lead session resume rejected: No conversation found with session ID: …` が
   1 件残り、その run の延期の文が `reviewer run infra failure: lead session resume rejected: reviewer(<その id>): …` になる。拒否の後の
   新しい session の run には印が無い。直す前は印が 0 件で落ちた（repro の commit の HEAD で
   `cargo nextest run -p task-dispatch reviewer_resume_rejected` → 3 件中 2 件 FAIL）。
2. 同じ file の `reviewer_resume_rejected_streak_is_named_in_the_failed_inbox_item`（受け入れ 3・4）: `max_reviewer_retries = 2` で reviewer
   run 3 本がすべて `resume = true` で拒否されると、task は failed（attempts 1）、`consecutive_reviewer_infra_failures` は 2、
   `consecutive_reviewer_requeues` は 0、印は 3 本それぞれに 1 件、verdict は
   `reviewer infra failure ×2: lead session resume rejected ×3: reviewer(<3 本目>): …`、受信箱の件の題は
   `失敗: t（work・reviewer の resume の拒否が 3 回続いた）`、本文の頭は上の 1 文で、verdict の文を含む。直す前は印の数で落ちた。
   偽の adapter は拒否の後に同じ部署の使用済みの行（turns 1）を作り直し、次の reviewer run も resume で起動させる（拒否が続く形を作る
   ため。ADR 2026-12-15-node-session-open-at-launch D2 の後は、作っただけの行では続かない）。
3. 同じ file の `reviewer_resume_rejected_other_infra_failures_keep_the_plain_form`（受け入れ 3・4 の対照）: 同じ形で落ちるが拒否を
   報告しない reviewer infra failure は、印が無く、verdict は今までと同じ
   `reviewer infra failure ×2: reviewer(<id>): reviewer run failed: claude result: error_during_execution`、受信箱の件の題は `失敗: t（work）`。
   直す前も後も通る。
4. `crates/task-ops/src/derive/tests.rs` の `reviewer_resume_rejection_streak_needs_every_counted_failure_to_be_a_rejection`: 拒否と
   他の失敗が混ざると本数を書かない、この run が拒否でなければ書かない、`Transitioned` で数えるのを止める、理由の文からの読み取り。
5. `crates/task-dispatch/src/review_decision/tests.rs` の `reviewer_failure_keeps_the_two_counters_apart_and_marks_only_rejected_runs`
   （受け入れ 4）: 供給側の失敗とインフラ都合の失敗で数・上限・文が分かれ、供給側の文は今までと同じ。
6. `crates/task-api/src/cos/basis/review_rework.rs` の `rejection_is_none_without_a_reviewer_verdict_or_after_a_reopen`（受け入れ 4）:
   D3 の文は reviewer の技術的な不合格（review_rework の basis）に読まない。

受け入れ 4 の「変わっていない」ことは、上の 2・3・5・6 に加えて既存の試験が示す: `dispatcher/tests/review.rs` の
`reviewer_infra_failure_retry_limit_fails_reviewer_criteria`（上限と verdict の頭）・`requeue_limit` の試験（供給側の上限の文）、
`dispatcher/tests/session_resume.rs` の `session_resume_session_reuse_rejected_resume_falls_back_to_checkpoint`
（`CONTINUATION_RESUME_REJECTED`）、`task-ops/src/derive/tests.rs` の `classify_task_failure_marks_review_fail_and_worker_error_as_work`。
数え方・上限・`CONTINUATION_RESUME_REJECTED` の判定・review_rework の basis は変えていない。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

main（repair-finish-offtick の commit）の上に rebase した後の HEAD（commit `reviewer-resume-rejected record: ADR・architecture map・進捗を書く`）で実行した。
その後の commit はこの節の追記だけ。

- `bash scripts/dev/test-affected.sh` → exit 0（1095 秒。対象 celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・
  task-dispatch・task-ops・task-worker と web の型検査・unit。nextest 7414 passed・33 skipped、web の vitest 108 files・777 tests passed、
  repo-health verdict=pass・new 0・worsened 0、repo_health_gate all checks passed）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → ok。
- `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)`（rebase の前の fix の後）→ verdict=pass、new 0、worsened 0。
  size.responsibility-growth: dispatcher module の本体の行 31698 → 31688、`Dispatcher` の method の数 430 → 430、`dispatcher.rs` 2035 → 2033、
  `on_review_finished` 508 → 495、`human_inbox::Builder::attention` 445 → 445。rebase の後も test-affected の repo-health が pass。
- `cargo nextest run -p task-dispatch reviewer_resume_rejected`: repro の commit の HEAD（直す前）で 3 件中 2 件 FAIL
  （`..._leaves_a_mark_on_the_task_events` は印 0 件、`..._streak_is_named_in_the_failed_inbox_item` は印の数 0）、fix の後に 3 件 pass。

## 本番への移行

config・DB・systemd の書き換えは無い。昇格の後、運用者が読むだけで確かめる手順:

1. reviewer run が resume を拒否されたとき（`stderr.log` に `No conversation found with session ID`）、その task の events に印がある:
   `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT seq, json_extract(json,'\$.msg') FROM events WHERE task_id='<task id>' AND json_extract(json,'\$.msg') LIKE '%lead session resume rejected%' ORDER BY seq;"`
   （列 `json`・鍵 `$.msg` は 2026-12-15 に本番の schema と task 01M9TKRZ53Q50CC1CQ03FV1N1Q の行で読みだけで確かめた）。
   拒否された reviewer run ごとに `reviewer run <id>: lead session resume rejected: …` と
   `reviewer run infra failure: lead session resume rejected: reviewer(<id>): …` の 2 行が出る。
2. 拒否だけで reviewer 条件が不合格になった task は、受信箱の failed の件の題が `失敗: <題>（work・reviewer の resume の拒否が N 回続いた）`
   で、本文の頭が `reviewer run が N 本続けて部署の Lead session の resume を拒否され、判定できなかった（成果物の不合格ではない）。`。
   他の reviewer infra failure の件は今までと同じ `失敗: <題>（work）`。
3. 昇格の前に failed になった task の件は、verdict の文に本数が無いので今までと同じ形で出る（遡って書き換えない）。

## 未解決

- 進捗 2026-12-15-lead-session-open-at-launch の「未解決」3 件（重なった reviewer run の touch、同じ試行の中ですぐ新規でやり直すこと、
  本番の turns 0 の retired の行 556 件の内訳）は範囲外（人の決定）で、触っていない。
- reviewer infra failure ×N の failed の分類は今までどおり `work`（`classify_task_failure` は `review_fail` を work にする）で、推奨は
  付かない。resume の拒否が続いた件の推奨（開き直す・やり直す）は決めていない。

## 提案

- 提案 1: reviewer infra failure ×N で failed になった task の分類を `infra` にし、推奨を付けるかを決める（今は `work` で推奨なし。
  成果物の不合格ではないのに「work」と出る）。変えると CoS の review_rework・通知・受信箱の推奨に効くので、別の task で扱う。
