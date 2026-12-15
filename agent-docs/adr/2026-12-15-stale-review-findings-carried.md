# 2026-12-15 review の途中で対象が進んで捨てた判定の指摘を、次の reviewer と手直しの worker に引き継ぐ

状態: 採用（task 01M9X8KD9G8T6DGC4K7RT557GD）

関係: [ADR-0118](0118-review-target-sync-and-merge-candidate.md) D4 と D4 付記（stale の扱い・`MAX_TARGET_RESYNCS`）、
[ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse](2026-10-27-review-resync-halt-visible-and-reviewer-reuse.md) D1〜D4（合格の束縛・
合格の流用・停止と再開）、[ADR-0006](0006-phase4-claude-code-adapter.md) D2（`context.prior_review`）、
[ADR 2026-11-07-health-review-integration](2026-11-07-health-review-integration.md) D5（advisory は次の run への申し送り）。

## 背景

task 01M9TKRZ7966（tick の外へ (e)）の 1 本目の reviewer run 01M9X40SB4AN は 2026-12-15 15:43:48Z に条件 5・8 を不合格と
判定した。review の途中で main が 7adecb65 から dc05227b に進んでいたので、daemon は ADR-0118 D4 付記のとおり判定を適用せず
（`ReviewTargetAdvanced` seq 303 と `review target stale: … re-syncing, re-checking and re-reviewing`、reviewer run は
`Cancelled`、2.44 USD）、4 秒後に 2 本目 01M9X5ZQQBSD を始めた。2 本目の入力に 1 本目の指摘は無く、2 本目は 1 本目の条件 5
の指摘（存在しない表 `celeris_instances`）を合格にし、条件 8 の 2 件目には触れなかった。worker にも指摘は届かず、CoS が
コメントで手で渡した。

原因は 2 つある。

1. 判定を捨てる経路（`review_verdict.rs` の stale の分岐）は、判定の中身をどこにも残さなかった。残る event は
   `ReviewTargetAdvanced`（SHA と attempt）と `WorkerProgress` だけだった。
2. reviewer run の `RunContext.prior_review` は常に空で、review の prompt は前の判定を出さなかった。worker の
   `prior_review`（`task_ops::derive::prior_review_from_events`）は最後に適用した review（`ReviewVerdict`）だけを読んだ。

## 決定

### D1. 捨てる判定の指摘を `ReviewTargetAdvanced.discarded` に残す

検査の後の stale（`ReviewOutcome::target_stale`）で判定を適用しないとき、`review_verdict.rs` は判定の verdict のうち
引き継ぐ指摘を `review_decision::discarded_findings` で選び、`Event::ReviewTargetAdvanced` の新しい欄
`discarded: Vec<DiscardedVerdict { criterion_idx, pass, reason }>` に残す（`dispatcher::defer_stale_verdict`）。

- 引き継ぐのは不合格の verdict（acceptance の command・artifact の不合格、reviewer の不合格、health の blocking を含む）と、
  health の advisory（合格の verdict で reason に `HEALTH_ADVISORY_MARKER` を持つもの）。
- reviewer を起こさなかった印（`REVIEWER_NOT_EVALUATED_REASON`）は reviewer の指摘ではないので外す。
- 合格は引き継がない。古い対象への合格を承認として扱わない（ADR-0118 D4）ことに加え、次の reviewer に「前は合格だった」
  という先入観を渡さないため。
- review の前の stale（同期中の target の再進行・delivery の base/head の不一致）と配送の再 review（`celeris::delivery`）の
  `ReviewTargetAdvanced` は判定を持たないので `discarded` は空（serde は空の欄を書かない。導入前の event も空で読む）。

### D2. 手直しの worker は `prior_review` で受け取る

`prior_review_from_events` は、最後に適用した review の判定（従来どおり criterion の順）の後ろに、

- その review の前（1 つ前の適用した review の後）に捨てた判定の指摘と、
- その review の後に捨てた判定の指摘（人が `reopen` などで work に戻した場合）

を足す。足す行の reason の頭には `[not applied: review run <id> judged candidate <sha12> but the target advanced to <sha12>
before celeris applied the verdict]` の印を付ける（`DISCARDED_REVIEW_NOTE_PREFIX`）。1 つ前の適用した review より前の
指摘は、その review と手直しの worker に渡り済みなので足さない。`ReviewNote`・`PriorReview` の形は変えないので、worker の
protocol・API の `prior_review` の型・各 adapter の prompt はそのまま読める。

### D3. 次の reviewer は `RunContext.prior_review` で受け取る

final review の reviewer run の `RunContext.prior_review` に、最後に適用した review の後に捨てた判定の指摘
（`task_ops::derive::stale_review_findings`。印は D2 と同じ）を入れる。`dispatcher::review_human_inputs` が集め、
`ReviewHumanInputs.stale_findings` から `run_reviewer` が写す。review の prompt（claude_code・codex・acp が共有する
`build_review_prompt`）は、空でなければ節「Findings of an earlier review that celeris did not apply (the review target
advanced)」を出す。節は「判定の基準は変わらない。各指摘が今の候補でまだ成り立つかを確かめ、その条件の verdict の reason に
書け」とだけ求める。reviewer の判定の基準そのものは変えない。

適用した review（`ReviewVerdict`）が 1 つでも後にあれば、それより前の指摘は次の reviewer に渡さない（その review と worker に
渡り済み）。stale が続けば（上限まで）全部の指摘を渡す。`ReviewResyncHalted` の後の再開（人の `rereview`・target が静かに
なったときの自動再開）でも、適用した review が無い限り指摘は残る。

### D4. 変えないもの

- stale は合格でも不合格でもない（ADR-0118 D4 付記）。判定は適用せず、reviewer run は `Cancelled` で閉じ、遷移しない。
  attempts を使わない。
- stale の数え方（`review_decision::pre_review_stale_state`。直近の遷移か `ReviewResyncResumed` 以後の
  `ReviewTargetAdvanced` の数）と `MAX_TARGET_RESYNCS`（2）、`ReviewResyncHalted`・再開の経路。`discarded` の有無は数に
  影響しない（`ReviewTargetAdvanced` 1 件は 1 回の stale のまま）。`pre_review_stale_state` は純粋関数なので
  `review_spawn.rs` から `review_decision.rs` に移した（中身は変えない）。
- 合格の流用（ADR 2026-10-27 D2）の条件。`ReviewerPassed` は reviewer 条件を全部合格にした review にだけ残るので、不合格を
  捨てた review は流用の材料を作らない。流用は同期前の HEAD に束縛された合格だけを使い、target が進んで候補を載せ直せば
  候補の SHA が変わるので、捨てた不合格の後に、同じ候補への古い合格が流用されることも無い。
- reviewer の判定の基準と verdict の読み方。

## 採らなかった案

- **不合格なら、対象の進みが候補の差分と重ならないときは捨てずに差し戻す**（合格の流用 D2 の対称）: review_fail は
  attempts を使い、worker は進む前の target を基に手直しする。daemon が「この snapshot の判定は無効」と決めた判定で遷移する
  ことになり、ADR-0118 D4 付記の「stale は不合格ではない」と食い違う。重なりの判定には `git diff` が要り、判定の適用は tick の
  上で走るので、tick の外へ git を出している作業（tick-git-nfs-stall）と逆向きになる。重なるときは結局捨てるので、指摘を引き
  継ぐ仕組みは別に要る。引き継ぐ仕組みは重なりの有無に依らず働き、代価は次の reviewer run 1 本（今と同じ）。
- **捨てる判定を `ReviewVerdict` として残す**: `ReviewVerdict` は適用した判定の正本で、`retry_policy::attempt_history`・
  受信箱・`root_done`・goal loop の到達・task の画面が「最後の判定」として読む。捨てた判定を混ぜると、それらが stale の
  判定を本物の判定として扱う。
- **新しい event（例 `ReviewVerdictDiscarded`）を足す**: 捨てたことの記録は既に `ReviewTargetAdvanced` で、同じ review run・
  同じ snapshot の情報を 2 つの event に分けると、どちらが正本かを決める必要が出る。欄の追加は導入前の event と互換。
- **合格も含めて全部を次の reviewer に渡す**: 古い合格を見せると、reviewer が確かめずに合格を写す誘因になる（ADR-0118 D4 の
  「古い review を無言で承認扱いしない」の趣旨に反する）。worker にも合格を足す意味は無い（手直しの対象ではない）。
- **`ReviewRequest` に専用の欄を足す**: `RunContext.prior_review` は「前の review の判定」を運ぶ既存の欄で、reviewer run では
  空だった。新しい欄は worker の protocol の版・各 adapter・試験の struct を広く変える。reviewer run での意味（捨てた判定の
  指摘）は `protocol.rs` の注釈に書いた。

## 実装

- `crates/task-core/src/model/events.rs`: `ReviewTargetAdvanced.discarded`、`DiscardedVerdict`。生成物 `docs/api/v1/{event,api-v1}.schema.json`・
  `web/api/generated/{schema.json,types.ts}`。
- `crates/task-dispatch/src/review_decision.rs`: `discarded_findings`・`HEALTH_ADVISORY_MARKER`・`pre_review_stale_state`（移動）。
- `crates/task-dispatch/src/dispatcher/review_verdict.rs`: stale の分岐で `defer_stale_verdict` に指摘を渡す。
- `crates/task-dispatch/src/dispatcher/review_spawn.rs`: `defer_stale_verdict`（`defer_stale_review` は判定の無い stale の口）、
  `review_human_inputs` の `stale_findings`。
- `crates/task-dispatch/src/review.rs`: `ReviewHumanInputs.stale_findings` → reviewer run の `RunContext.prior_review`。
- `crates/task-dispatch/src/health_review/verdict.rs`: advisory の印を `HEALTH_ADVISORY_MARKER` から作る（文字列は同じ）。
- `crates/task-ops/src/derive.rs`: `prior_review_from_events`（D2）、`stale_review_findings`（D3）、`DISCARDED_REVIEW_NOTE_PREFIX`。
- `crates/task-worker/src/claude_code/prompt/stale_findings.rs`: review の prompt の節。

試験: `crates/task-dispatch/src/dispatcher/tests/stale_review_findings.rs`（再現と変えないもの）、
`crates/task-ops/src/derive/tests.rs`（`prior_review_from_events_appends_findings_of_discarded_verdicts`・
`stale_review_findings_are_those_after_the_last_applied_review`）、`crates/task-dispatch/src/review_decision/tests.rs`
（`discarded_findings_keep_failures_and_advisories_only`）、`crates/task-worker/src/claude_code/tests.rs`
（`review_prompt_lists_findings_of_a_discarded_verdict`）。
