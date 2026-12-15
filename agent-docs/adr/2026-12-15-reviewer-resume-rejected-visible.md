# 2026-12-15 reviewer run の resume の拒否を task の events に残し、拒否の連続を受信箱で区別する

状態: 採用（task 01M9WYWM47GDSX4B36CQC3SYG5）

関係: [ADR-0054](0054-stateful-sessions-and-streaming-chat.md) D1・D2（Phase 67b・113 の付記: Lead セッションの resume の拒否の
retire と、reviewer run 自身の infra failure の延期）、[ADR 2026-12-15-node-session-open-at-launch](2026-12-15-node-session-open-at-launch.md)
（作っただけの行を resume しない）、[ADR-0070](0070-task-failure-visibility-and-handoff-safe-runs.md) D1（failed の分類）、
[ADR 2026-10-29-cos-review-rework-reopen](2026-10-29-cos-review-rework-reopen.md)（CoS の review_rework の basis）。

## 背景

2026-12-14〜15、task 01M9TKRZ53Q50CC1CQ03FV1N1Q の review で reviewer run 12 本が起動直後に resume の拒否（stderr
`No conversation found with session ID: …`、stdout の `result` の `startup_failure_reason: resume_target_not_found`）で落ち、
reviewer infra failure ×3 で failed になった。task の events に残っていたのは
`reviewer run <id>: error(retryable=true): claude result: error_during_execution` と
`reviewer run infra failure: reviewer(<id>): reviewer run failed: …` だけで、原因は failed の後に run の dir（`stderr.log`・
`stdout.jsonl`）を読んで初めて分かった（進捗 `agent-docs/progress/2026-12-15-lead-session-open-at-launch.md` の提案 1）。

`ReviewerSink::session_resume_failed`（`crates/task-dispatch/src/dispatcher/sinks.rs`）は Lead セッションの行を retire して
`tracing::warn` を出すだけで、event を残さなかった。WU の継続 session（`StoreSink` の `continuation_key`）は
`CONTINUATION_RESUME_REJECTED` の `WorkerProgress` を残しているが、Lead セッションには同じ印が無かった。受信箱の failed の件は
verdict の文（`reviewer infra failure ×N: …`）をそのまま本文に出すので、resume の拒否が続いた失敗と process の失敗・`is_error` の
結果など他の reviewer infra failure を区別できなかった。

## 決定

D1（印）: `ReviewerSink::session_resume_failed` は、行の retire の前に、対象 run の `WorkerProgress` に
`reviewer run <reviewer run id>: lead session resume rejected: <harness の理由の 1 行目、200 字まで>` を残す（`ReviewerSink::progress`
と同じ形）。文の形は `task_ops::derive` に 1 か所で定義する（`REVIEWER_RESUME_REJECTED`・`reviewer_resume_rejected_note`）。
`session_key` の無い run でも印は残す（harness が拒否を報告した事実の記録）。

D2（延期）: 延期の数・上限・延期と上限の文は `review_decision::reviewer_failure`（純粋関数。`on_review_finished` が呼ぶ）が決める。
reviewer run 自身の infra failure（`pf.outcome` が `None`）の説明に、その reviewer run に D1 の印があれば `lead session resume rejected: ` を
頭に付ける（`derive::reviewer_infra_failure_message`）。延期の `WorkerProgress` は
`reviewer run infra failure: lead session resume rejected: reviewer(<id>): …` になる。`REVIEWER_INFRA_FAILURE_PREFIX` は変えないので、
`consecutive_reviewer_infra_failures` の数え方と `[review] max_reviewer_retries` の上限は変わらない。供給側の失敗（`pf.outcome` が
`Some`）の requeue の文は変えない。

D3（上限の verdict）: `derive::reviewer_infra_limit_message`。この run と、数えた延期がすべて resume の拒否なら
`reviewer infra failure ×<上限>: lead session resume rejected ×<本数>: reviewer(<id>): …` にする（本数は拒否された reviewer run の数で、
上限 + 1）。数えるのは `consecutive_reviewer_resume_rejections`（新しい順に D2 の印の付いた延期を数え、印の無い延期か `Transitioned`
で止まる。`consecutive_reviewer_infra_failures` と同じ範囲）。混ざっていれば今までの形のまま（この run が拒否なら、説明の頭に D2 の印が
残る）。頭の `reviewer infra failure ×` は変えない。`classify_task_failure`（`review_fail` は work）と CoS の review_rework の basis
（`reviewer(` で始まる verdict だけを reviewer の技術的な不合格と読む）は変わらない。

D4（受信箱）: failed の件（`human_inbox` の `AttentionItem::Failed`）は、理由（`AttentionItem::Failed.reason`。worker の outcome と
最後の worker run の不合格の verdict）から `derive::reviewer_resume_rejection_streak` で D3 の本数を読む。読めたら題を
`失敗: <task の題>（<分類>・reviewer の resume の拒否が <本数> 回続いた）` にし、本文の頭に
`reviewer run が <本数> 本続けて部署の Lead session の resume を拒否され、判定できなかった（成果物の不合格ではない）。` を置き、
空行の後に今までの理由を続ける。読めなければ今までと同じ（`失敗: <題>（<分類>）`、本文は理由）。推奨（`recommended`）と分類
（`class`）は変えない。API の型（`InboxItem`・`AttentionItem`）に欄は足さない。web の受信箱は題と本文（Markdown）をそのまま出すので、
web・`docs/api/v1`・`web/api/generated` は変わらない。

## 採らなかった案

- 新しい event の種類（例: `ReviewerResumeRejected`）: events の schema（`crates/task-core/src/model/events.rs`）・web の event kind・
  `docs/api/v1` の変更が要る。読み手（延期の文と受信箱）は結局 reviewer run の id で照合するので、`WorkerProgress` の印で足りる。
- `AttentionItem::Failed`・`InboxItem` に欄（例: 拒否の本数）を足す: 共通の型に failed の 1 経路だけの欄を足すことになり、web に
  使う所が無い。
- 印の数だけを数える（延期と突き合わせない）: codex の adapter は resume の拒否を報告した後に同じ run の中で新しい session で
  やり直す（`crates/task-worker/src/codex.rs` の `resume_retry`）。印のある run が infra failure で終わったとは限らないので、延期の文に
  印を載せ、延期そのものを数える。

## 試験

- `crates/task-dispatch/src/dispatcher/tests/reviewer_resume_rejected.rs`（`reviewer_resume_rejected_`）: D1・D2（印と延期の文。直す前は
  落ちる）、D3・D4（拒否が上限を使い切った review の verdict と受信箱の件。直す前は落ちる）、対照（拒否でない reviewer infra failure は
  今までの形のまま）。延期の数・上限の reviewer run の数・`consecutive_reviewer_requeues` も同じ試験で確かめる。
- `crates/task-ops/src/derive/tests.rs` の `reviewer_resume_rejection_streak_needs_every_counted_failure_to_be_a_rejection`: 拒否と
  他の失敗が混ざった形、`Transitioned` で止まること、受信箱の読み取り。
- `crates/task-dispatch/src/review_decision/tests.rs` の `reviewer_failure_keeps_the_two_counters_apart_and_marks_only_rejected_runs`:
  供給側の失敗とインフラ都合の失敗の数・上限・文が分かれ、印は拒否された run の文にだけ付く。
- `crates/task-api/src/cos/basis/review_rework.rs` の `rejection_is_none_without_a_reviewer_verdict_or_after_a_reopen`: D3 の文は
  reviewer の技術的な不合格に読まない。
- 変わらないことは既存の試験が示す: `dispatcher/tests/review.rs` の `reviewer_infra_failure_retry_limit_fails_reviewer_criteria`
  （上限と verdict の頭）、`dispatcher/tests/session_resume.rs` の
  `session_resume_session_reuse_rejected_resume_falls_back_to_checkpoint`（WU の継続 session の `CONTINUATION_RESUME_REJECTED`）。

## 本番への移行

config・DB の書き換えは無い。昇格の後、運用者は次の reviewer run が resume を拒否されたときに、その task の events に
`lead session resume rejected` の `WorkerProgress` があることを読みだけで確かめる（手順は進捗
`agent-docs/progress/2026-12-15-reviewer-resume-rejected-visible.md` の「本番への移行」）。

## 付記: 分類と推奨（2026-12-15、task 01M9X7EFYWNAQXCYYR54EZSXYH）

D3・D4 の「`classify_task_failure`（`review_fail` は work）は変わらない」「推奨と分類は変えない」は
[ADR 2026-12-15-reviewer-not-judged-failure](2026-12-15-reviewer-not-judged-failure.md) で改めた。reviewer infra failure ×N で failed になった
task（resume の拒否の連続を含む）は infra に分け、受信箱の failed の件は rereview を推す。題は
`失敗: <題>（infra・reviewer の resume の拒否が <本数> 回続いた）` になる。D1〜D3 の印・延期の数え方・上限・verdict の頭・本数と、
D4 の本数の読み取りと本文の頭の文は変えていない。
