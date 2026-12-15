---
title: review の途中で対象が進んで捨てた判定の指摘を、次の reviewer と worker に引き継ぐ
tasks: [01M9X8KD9G8T6DGC4K7RT557GD]
status: done
updated: 2026-12-15
---
# review の途中で対象が進んで捨てた判定の指摘を、次の reviewer と worker に引き継ぐ

完了日: 2026-12-15

設計は [ADR 2026-12-15-stale-review-findings-carried](../adr/2026-12-15-stale-review-findings-carried.md)（ADR-0118 D4 と
ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse に付記）。

## 変更（commit の件名）
- `stale-review-findings repro: 対象が進んで捨てた不合格の判定の指摘が次の reviewer と worker に届かない再現の試験` —
  試験だけを先に入れた。直す前の code で `stale_failing_review_findings_reach_the_next_reviewer_and_the_worker` が
  reviewer 2 の `prior_review` が空（`[]`）で落ちた（`cargo nextest run -p task-dispatch --lib stale_review_findings` →
  1 failed、`stale_review_findings.rs:199` の `assert!(carries(&prior_2, FIRST_FINDING))`）。
- `stale-review-findings fix: 対象が進んで捨てた判定の指摘を ReviewTargetAdvanced に残し、次の reviewer と手直しの worker に渡す`
- `stale-review-findings record: ADR・付記・architecture map・進捗`
- `stale-review-findings fix: defer_stale_verdict を Dispatcher の method から free function にし、dispatcher.rs の import を戻す（repo-health の型の method 数・file の行）` —
  1 回目の test-affected の repo-health が `size.responsibility-growth` の worsened 2 件（`Dispatcher` の method 431、
  `dispatcher.rs` の本体の行 2033）で落ちたので直した。`defer_stale_verdict` は `review_spawn.rs` の free function。
- `stale-review-findings fix: worker protocol の schema を再生成（RunContext.prior_review の注釈）` — 2 回目の test-affected で
  `task-worker protocol::tests::committed_schema_matches_generated` だけが落ちた（9236 件中 1 件）。`UPDATE_SCHEMA=1` で
  `docs/protocol/worker-protocol.schema.json` の説明 1 行を更新した。
- `stale-review-findings record: 提出時の HEAD の検査の結果を進捗に書く`

## 変えた行
- `crates/task-core/src/model/events.rs`: `Event::ReviewTargetAdvanced` に `discarded: Vec<DiscardedVerdict>`（serde は空なら
  書かない・無ければ空で読む）、型 `DiscardedVerdict { criterion_idx, pass, reason }`。`task-core` の `lib.rs`・`model.rs` で公開。
- 生成物: `docs/api/v1/event.schema.json`・`docs/api/v1/api-v1.schema.json`・`docs/protocol/worker-protocol.schema.json`（`UPDATE_SCHEMA=1` の試験で再生成）、
  `web/api/generated/schema.json`・`web/api/generated/types.ts`（`node web/scripts/gen-types.mjs`）。
- `crates/task-dispatch/src/review_decision.rs`: `discarded_findings`（不合格と advisory を選ぶ。reviewer を起こさなかった
  印と合格は外す）、`HEALTH_ADVISORY_MARKER`、`pre_review_stale_state`（`review_spawn.rs` から移した。中身は同じ）。
- `crates/task-dispatch/src/dispatcher/review_verdict.rs`: stale の分岐で `defer_stale_verdict(…, discarded_findings(&outcome.verdicts))`。
- `crates/task-dispatch/src/dispatcher/review_spawn.rs`: free function `defer_stale_verdict`（event に `discarded` を書く本体）、
  `defer_stale_review`（review の前の stale の口。空で渡す。呼び元 `spawn_review` は変えていない）、`review_human_inputs` が
  `stale_review_findings` を `ReviewHumanInputs.stale_findings` に入れる。
- `crates/task-dispatch/src/review.rs`: `ReviewHumanInputs.stale_findings`、`run_reviewer` の `RunContext.prior_review`。
- `crates/task-dispatch/src/health_review/verdict.rs`: advisory の印を `HEALTH_ADVISORY_MARKER` から作る（文字列は同じ）。
- `crates/task-ops/src/derive.rs`: `prior_review_from_events`（最後に適用した review の判定の後ろに、その前後に捨てた判定の
  指摘を印付きで足す）、`stale_review_findings`（最後の適用した review の後の指摘）、`DISCARDED_REVIEW_NOTE_PREFIX`。
- `crates/task-worker/src/claude_code/prompt/stale_findings.rs`（新規）と `prompt.rs` の 2 行: review の prompt の節。
  `crates/task-worker/src/protocol.rs`: `RunContext.prior_review` の注釈（worker run と reviewer run での意味）。
- `crates/celeris/src/delivery.rs`: 配送の再 review の `ReviewTargetAdvanced` は `discarded: Vec::new()`。
- 試験: `crates/task-dispatch/src/dispatcher/tests/stale_review_findings.rs`（新規 2 件）、`crates/task-ops/src/derive/tests.rs`
  （2 件）、`crates/task-dispatch/src/review_decision/tests.rs`（1 件）、`crates/task-worker/src/claude_code/tests.rs`（1 件）。
  既存の試験の `ReviewTargetAdvanced` の struct literal に `discarded: Vec::new()` を足した（5 か所）。`cex_review_authority.rs`
  の `claim_all`・`lines` を `pub(super)` にした。

## 試験
- 再現（受け入れ条件 3）: `stale_review_findings::stale_failing_review_findings_reach_the_next_reviewer_and_the_worker`。
  reviewer 1 が不合格を書いている間に target が進む → 判定を捨て（reviewer run `Cancelled`、attempts 不変、`review_fail` 無し）、
  `ReviewTargetAdvanced.discarded` に条件 1 の不合格が残る → reviewer 2 の `RunContext.prior_review` に reviewer 1 の指摘がある →
  reviewer 2 も不合格 → 手直しの worker run の `prior_review` に reviewer 2 と reviewer 1 の両方の指摘がある。待ちは
  `run_until_state`（出来事待ち）と adapter の gate で、実時間の待ちに依らない。直す前の code で落ち、直した後に通る（上の
  repro の commit と下の証拠）。
- 変えないもの（受け入れ条件 4）:
  - `stale_review_findings::stale_passing_review_is_neither_approved_nor_carried`（新規）: 古い対象への合格は承認にならず
    （reviewing のまま、attempts 不変、`review_pass` 無し）、`discarded` は空、reviewer 2 の入力も空。
  - 既存のまま通る: `cex_review_authority::cex_review_late_pass_on_the_old_candidate_does_not_pass_the_rebased_candidate`
    （ADR-0118 D4）、`target_sync::{reviewer_pass_is_reused_when_target_advances_without_overlap,
    reviewer_runs_again_when_target_advances_touching_the_task_files, reuse_pass_records_candidate,
    reuse_pass_delivery_reaches_merge}`（合格の流用 D2）、`target_sync::{pre_review_sync_target_advanced_keeps_attempts,
    pre_review_sync_target_advanced_limit_halts_visibly_and_rereview_resumes, delivery_rereview_loop_halts_visibly_at_the_cap,
    pre_review_sync_halted_review_resumes_when_target_is_quiet}`（再同期の上限・`ReviewResyncHalted`・再開）、
    `review_decision::tests` の `resync_gate` の試験。
  - 純粋関数: `derive::tests::{prior_review_from_events_appends_findings_of_discarded_verdicts,
    stale_review_findings_are_those_after_the_last_applied_review}`、`review_decision::tests::discarded_findings_keep_failures_and_advisories_only`、
    `claude_code::tests::review_prompt_lists_findings_of_a_discarded_verdict`。
- 直した後の対象の試験（`cargo nextest run -p task-dispatch -p task-ops -p task-worker --lib -E '…stale_review_findings |
  discarded_findings | prior_review_from_events | review_prompt | cex_review | target_sync:: | health_review::verdict |
  review_decision::…'`）: 91 件中 90 件 pass、1 件は新しい試験の比較の誤り（reason の頭の `reviewer(<run>): ` を等号で比べた）
  で、`contains` に直して再実行 → 2 passed。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）
提出時の HEAD は commit `stale-review-findings fix: worker protocol の schema を再生成（RunContext.prior_review の注釈）`
（この後の commit は本節を書く進捗だけ）。main はこの task の間に進まず、同期は無い（`git log HEAD..main` が 0 件）。
- `bash scripts/dev/test-affected.sh` → exit 0（約 18 分。repo-health verdict=pass new=0 worsened=0、nextest 9236 passed・
  35 skipped、web の vitest 108 files・777 passed、ts-verify ok）。対象は celeris・celeris-campaign・celeris-credentiald・
  celeris-mcp・celeris-script・celerisctl・e2e・llm-proxy・routing-eval・task-api・task-core・task-dispatch・task-ops・
  task-worker・web・ts-verify。
- `cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check` → exit 0
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/progress-index.sh --check` → ok、`python3 scripts/dev/check-architecture-map.py` → exit 0、
  `bash scripts/dev/check-doc-links.sh` → exit 0

## 本番への移行
- DB の migration は無い。config の変更は無い。`events` の JSON の `review_target_advanced` に欄 `discarded` が増えるだけで、
  既存の event は空として読む。前の release に戻しても、旧い daemon は知らない欄を読み飛ばす（`Event` は未知の欄を拒まない）。
- 運用者が対象が進んだときに指摘が引き継がれたことを確かめる手順（読むだけ）:
  1. 捨てた判定の指摘: `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "select seq, ts, json_extract(json,'$.review_run'), json_extract(json,'$.discarded') from events where task_id='<task>' and json_extract(json,'$.type')='review_target_advanced' order by seq"`。
     検査の後の stale なら `discarded` に不合格の criterion と reason が並ぶ（合格だけの判定・review の前の stale は NULL）。
     daemon の log の `review snapshot is stale; re-syncing before review (ADR-0118 D4)` の行にも `findings=<件数>` が出る。
  2. 次の reviewer に届いたこと: 次の reviewer run の `/local/celeris/data/workspaces/<task>/runs/<reviewer run>/request.json` の
     `context.prior_review` に、reason が `[not applied: review run <1 本目の run> judged candidate …` で始まる行がある
     （`jq '.context.prior_review' request.json`）。prompt には節 `## Findings of an earlier review that celeris did not apply` が出る。
  3. worker に届いたこと: 次の review も不合格で work に戻ったら、手直しの worker run の `request.json` の `context.prior_review` に、
     2 本目の判定の後ろに同じ印の行がある。task の詳細の `prior_review`（`task_ops::view`）も同じ関数で同じ行を返す。

## (e) 01M9TKRZ7966 と同じ場面で何が起きるか
1 本目の reviewer が条件 5・8 を不合格と書いている間に main が進むと、daemon はこれまでどおり判定を適用せず、reviewer run を
`Cancelled` で閉じ、attempts を使わず reviewing のまま再同期する（stale の数え方・上限 2・`ReviewResyncHalted` は同じ）。
違いは 3 つ。

1. `ReviewTargetAdvanced` の `discarded` に、1 本目の条件 5・8 の不合格の reason（と advisory があればそれも）が残る。
2. 2 本目の reviewer の prompt に「celeris が適用しなかった前の review の指摘」の節が出て、条件 5 の `celeris_instances` の指摘と
   条件 8 の 2 件が並ぶ。2 本目は判定の基準を変えずに、各指摘が今の候補でまだ成り立つかを確かめ、その条件の reason に書く。
3. 2 本目が不合格なら、手直しの worker の `prior_review` に 2 本目の判定と 1 本目の指摘（印付き）の両方が入る。CoS が
   コメントで手で渡す必要は無い。2 本目が合格なら task は通り、1 本目の指摘は event に残る（合格を引き継がないので、2 本目が
   1 本目の合格を写すことも無い）。

## 未解決
- 実 LLM の reviewer が新しい節に従って各指摘に触れるかは、本番の次の stale で確かめる（上の手順 2 の request.json と
  reviewer の `review.json` の reason）。この run では未確認。

## 提案
- 指摘の引き継ぎは final review だけに入れた。WU の review・段の統合の検査は stale の概念が別（段の統合は ADR-0118 D5）で、
  今回は変えていない。同じ問題が出たら同じ欄で揃える。
