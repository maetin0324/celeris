# 2026-12-15 reviewer が判定できなかった review の後に worker run を起こさない（attempts が残る間と木の子）

状態: 採用（task 01M9XHZM5SNRHHR5EEKJDF533M）

関係: [ADR 2026-12-15-reviewer-not-judged-failure](2026-12-15-reviewer-not-judged-failure.md)（D1〜D5。この ADR はそれを変えず、
その前の 2 つの経路をそろえる）、[ADR 2026-12-15-reviewer-resume-rejected-visible](2026-12-15-reviewer-resume-rejected-visible.md)（D1〜D4）、
[ADR-0054](0054-stateful-sessions-and-streaming-chat.md) D2・Phase 113 D3（`[review] max_reviewer_retries`、failed からの rereview と
attempts の 1 戻し）、[ADR-0079](0079-recursive-task-decomposition.md) D9 と付記「R2b 実装時」7.（木の子の基盤の失敗の作り直し、
`task_core::tree::MAX_CHILD_INFRA_RETRIES = 1`）、[ADR-0118](0118-review-target-sync-and-merge-candidate.md) D4（古い対象への合格を承認しない）、
[ADR 2026-11-08-health-enforcement-loop](2026-11-08-health-enforcement-loop.md) D7（依存先の復帰で後続を戻す）。

## 背景

reviewer run が `[review] max_reviewer_retries` 回続けて reviewer 自身の infra failure で終わると、reviewer 条件は verdict
`reviewer infra failure ×<上限>: …` で不合格になり、review は `Trigger::ReviewFail` になる。ADR 2026-12-15-reviewer-not-judged-failure は、
これで attempts を使い切って failed になった task を infra に分け、受信箱で rereview（worker run を起こさず判定だけやり直す）を 1 回だけ
推すと決めた（D1・D2）。その前の 2 つの経路は、まだ worker からやり直していた（同 ADR の進捗の提案 5 と 1）。

1. attempts が残る task: `ReviewFail` は `retry_or_fail` で `reviewing → ready`（attempts + 1）にし、次の tick が worker run を起こす。
   成果物は判定されていないだけなのに、worker run の費用と attempts を 1 つ使う。reviewer の障害が続けば、attempts を使い切るまで
   「worker run → reviewer run ×(上限 + 1)」を繰り返す。
2. 木の子: 子が failed（同 ADR の D1 で infra）になると、`handle_child_infra_failure`（ADR-0079 D9）は同じ unit から新しい子を作り、
   worker から走らせる（`MAX_CHILD_INFRA_RETRIES` 回まで）。

## 決定

D1（attempts が残る間）: 最終 review の不合格のうち、不合格の verdict が 1 件以上あってすべて `reviewer infra failure ×` で始まり
（`task_ops::derive::reviewer_not_judged`。同 ADR の D1 が 1 つの review に当てる述語と同じ関数）、task を rereview できる
（`task_ops::comment::rereviewable_kind`: execute の task で、reviewer 条件を持ち、support task でない）なら、`Trigger::ReviewFail` の代わりに
新しい `Trigger::ReviewNotJudged` で遷移する。`ReviewNotJudged` は attempts が残っていても `reviewing → failed` にする。attempts は
`ReviewFail` と同じく + 1 し、`Transitioned.reason` は `review_fail` のまま（`Trigger::reason()`。`Interrupt` の `comment` と同じ形）。
worker run は起こさない。どちらの遷移にするかは `task_dispatch::review_decision::review_fail_trigger`（純粋関数）が決め、
`on_review_finished` はその結果で遷移する。

- 遷移の後の扱いは同 ADR の D1〜D5 のまま: 分類は infra、受信箱の failed の件は選択肢の先頭に `rereview` を足し、同じ worker の出力で
  初めてなら `rereview` を推し、rereview の後も判定できなければ推奨を付けない。
- 混ざった不合格（reviewer が判定した不合格・command check・human・health と reviewer infra failure が混ざる）と、rereview できない task
  （plan・approval・review の kind、support task）は今までどおり `ReviewFail`（attempts が残れば ready、worker からやり直す）。rereview
  できない task を failed にすると、人が retry（複製）するまで止まり、今の自動のやり直しより悪くなるため。

D2（attempts の数え方）: attempts は差し引きで消費しない。failed に入るときに + 1 し（`retry_or_fail` で failed になる他の review と同じ値に
そろえる。`human_approval_title` の `attempts + 1` と rereview の 1 戻しが今までどおり合う）、rereview（`Trigger::Rereview`、failed から）で 1 戻す
（ADR-0054 Phase 113 D3。変えない）。event から数え直す 2 つの読み手も同じにする。

- `task_ops::replay`（`replay --check` の attempts）: `rereview` で failed から出た遷移は 1 戻す（`saturating_sub`）。これまで failed からの
  rereview の後は、DB の attempts と replay の値が 1 ずれていた（既存の不一致。木の子の rereview が自動になるので直す）。
- `task_core::retry_policy::attempt_history`（lane の escalation の試行の履歴）: failed からの `rereview` は、その failed を作った試行
  （直前の記録）を履歴から外す。判定されていない review を、worker の出力の品質の失敗として数えない。

D3（繰り返しの上限と見え方）: 新しい上限・設定は足さない。自動で起こす reviewer run は次の 2 つで抑える。

- 1 回の review の中: `[review] max_reviewer_retries`（既定 3。reviewer run は上限 + 1 本）。今までどおり。
- review をまたぐ: rereview を推すのは同じ worker の出力につき 1 回（同 ADR D2）。CoS が推奨を答えても、rereview の後にまた判定できなければ
  推奨なしで人に回る。木の子は D4 の 1 回だけ。

worker run を挟まないので、1 つの worker の出力について自動で起こす reviewer run は最大 2 ×（上限 + 1）本（既定 8 本）で、その後は人が
reviewer の基盤を確かめる。上限に達したときの見え方は、新しい event の種類も受信箱の種類も足さず、既存のものを使う。

- task の events: `transitioned`（`reviewing → failed`、reason `review_fail`）、`review_verdict`（`reviewer infra failure ×<上限>: …`）、
  reviewer run の `worker_finished`（`error(retryable=false): reviewer infra failure ×…`）、延期の `worker_progress`（`reviewer run infra failure: …`）。
  reviewer でない `worker_started` は増えない。
- 受信箱: failed の件 `失敗: <題>（infra）`（resume の拒否が続いた件は同 ADR D3 の題）。1 回目は推奨 `rereview`、2 回目からは推奨なしで、
  本文の頭に「rereview の後も reviewer が判定できなかった（N 回続いた）。…」。
- 報告: failed になれば原因を問わず bad_news（`reports.rs`。今までと同じ）。木の子は D4 の障害通知。

D4（木の子）: 子が failed で、子の events の `derive::reviewer_not_judged_reviews` が 1 以上、子を rereview できる（`comment::can_rereview`）
とき、D9 の作り直しの前に次のとおりにする（`crate::tree_child_infra::settle`。`Dispatcher::handle_child_infra_failure` はそれを呼ぶだけ）。

| 子の `reviewer_not_judged_reviews` | 扱い |
|---|---|
| 1（同じ worker の出力で初めて判定できなかった） | 同じ子を `Trigger::Rereview` で reviewing に戻す（子の events に遷移と理由の `worker_progress`、親の events に `worker_progress`）。unit は `running` のまま、`child_task_id` も同じ。新しい子は作らない |
| 2 以上（rereview の後も判定できなかった） | 作り直さずに unit を `blocked(infra)`（reason `child_infra_failed`）にし、障害通知（`TaskFailed`、key `tree-infra:<unit id>:<子 id>`）を出す。本文は「子 task「…」が reviewer に判定されずに終わりました（rereview の後も N 回続いた。worker から作り直さない）」 |
| 0、または子を rereview できない | 今までどおり D9（`MAX_CHILD_INFRA_RETRIES` までの作り直し、使い切れば `blocked(infra)`） |

`MAX_CHILD_INFRA_RETRIES`（1）との関係: 別に数える。値は変えない。`child_infra_retries`（`WorkUnitTransitioned{child_infra_retry}` の数）は
worker からの作り直しだけを数え、rereview は数えない。rereview の回数は子の events から読む（`reviewer_not_judged_reviews`。親に数を持たない）。
理由: 作り直しは worker run の費用がかかる「出力の作り直し」、rereview は reviewer run だけの「判定のやり直し」で、原因も費用も違う。1 つの数に
すると、worker の基盤の失敗で作り直した後の子が reviewer の障害で初めて落ちたとき rereview できず止まる（逆の順では、rereview の後の worker の
基盤の失敗で作り直せない）。分けても、rereview は同じ worker の出力につき 1 回、作り直しは版ごとに 1 回で、どちらも上限がある。

`blocked(infra)` になった後に人がやり直す入口と、子の直接の rereview・reopen への追従、その後の基盤の失敗の扱いは
[ADR 2026-12-16-blocked-infra-unit-retry](2026-12-16-blocked-infra-unit-retry.md)（D1〜D5）。

D5（変えないもの）: reviewer が判定した不合格（work）の扱い（`ReviewFail`、attempts が残れば worker からやり直す）。ADR
2026-12-15-reviewer-not-judged-failure の D1〜D5（分類・推奨・範囲・運び方・変えないもの）。ADR 2026-12-15-reviewer-resume-rejected-visible の
D1〜D4（印・延期の数え方・上限の verdict・受信箱の本数）。ADR-0118 D4（stale の判定は適用しない。rereview も review の入口の同期・check を
通るので、古い対象への合格を承認しない）。`[review] max_reviewer_retries` と延期の数え方。供給側の上限（`requeue limit (N) reached`）の扱い。

## 採らなかった案

- (a) reviewing のまま止める（attempts を消費しない）: 止めた状態の新しい記録（event の種類）・受信箱の種類・`can_rereview` の reviewing の
  条件・`recover_reviews` の見送り・生存確認の扱いを、再同期の停止（ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse）と並べて
  作ることになる。同じ「reviewer が判定できなかった」が、attempts が残れば reviewing の停止、使い切れば failed（同 ADR D1）と 2 つの形になる。
  failed の形には rereview の選択肢・1 回だけの推奨・通知が既にある。
- (b) reviewing のまま自動で 1 回 rereview する（延期の数を数え直す）: 延期の間に待ちが無いので、`max_reviewer_retries` を 2 倍にするのと
  同じで、同じ原因が続けば同じく落ちる。failed になる時点で同 ADR D1 の数が 2 になり、同 ADR D2 の「1 回目は rereview を推す」行に入らなく
  なる（D1〜D5 を変えないという条件に反する）。
- (c) 今までどおり worker からやり直す: 背景の問題そのもの。
- (d) attempts を据え置いて ready に戻す: worker run を起こすことは変わらない。
- (e) failed にするが attempts を + 1 しない: failed からの rereview の 1 戻し（状態機械は events を持たない）で 1 少なくなり、人の承認の
  子 task の title（`attempts + 1`）とずれて人に二度承認させる。
- (f) 木の子の rereview を `MAX_CHILD_INFRA_RETRIES` と同じ数で数える: D4 の理由。
- (g) 木の子の rereview の後も判定できなければ D9 の作り直しへ進む: 判定されていない出力を worker から作り直すことになり、この ADR の目的に
  反する。reviewer の基盤の障害は作り直しでは直らない。
- (h) 新しい設定（例 `max_reviewer_not_judged_reviews`）: 同 ADR D2 の「1 回だけ推す」と D4 の「1 回だけ rereview」で足り、運用で変える
  理由が今は無い。

## 効き方（詳細は進捗 `agent-docs/progress/2026-12-15-reviewer-not-judged-no-worker-rerun.md`）

- failed になるので、後続（`depends_on`）は `DependencyFailed` で cancelled になり、rereview（failed → reviewing）で
  `DependencyReopened` により戻る（ADR 2026-11-08-health-enforcement-loop D7。既存の経路）。今までは attempts が残る間は後続に触れなかった。
- 案件の controller: root がこの形で failed になると、`project_snapshot` の `failure_class` は今までどおり `review_failed`（最後の遷移の reason
  で決める）なので、controller は review 不合格の wake として扱う（attempts を使い切った同じ失敗と同じ。進捗の提案）。
- CoS: 推奨 `rereview` の件が attempts の残る task でも出る。CoS は同 ADR の効き方のとおり `task_scope` で rereview を答える。照合
  （`triage_match`）の review_rework の候補と review_rework の basis（`reviewer(` で始まる verdict だけを差し戻しと読む）は変えない。
- `can_rereview` は kind が execute でない task（plan など）で false になる（`rereviewable_kind` に kind を足した。`Trigger::Rereview` は
  execute だけを受けるので、今までは選択肢に出ても遷移が 409 で断られた）。

## 試験

- `crates/task-dispatch/src/dispatcher/tests/reviewer_not_judged_rerun.rs`（`reviewer_not_judged_rerun_`）: (a) attempts が残る task
  （`max_retries = 2`）で reviewer infra failure ×N になると、worker run を増やさずに failed（attempts 1）・infra・推奨 `rereview`、rereview の後に
  reviewer が合格を出せば done（attempts 0、worker run 1 本、replay の不一致なし）。(c) rereview の後も判定できなければ failed のまま推奨なし、
  worker run は 1 本。(b) 木の子が判定されずに failed になると、新しい子を作らず同じ子を rereview し、合格すれば unit は done。(c) 木の子の
  rereview の後も判定できなければ、作り直さずに unit `blocked(infra)`・障害通知 1 件・子は 1 つ・worker run は 1 本。対照: reviewer が判定した
  不合格は attempts が残れば今までどおり worker からやり直す。この file は新しい API を使わないので、直す前の commit でも compile でき、
  (a)(b)(c) はそこで落ちる。
- `crates/task-dispatch/src/dispatcher/tests/reviewer_not_judged.rs`: `review_fail_trigger` の表（判定できなかっただけ・合格との組・
  混ざった不合格・判定した不合格・execute でない task・reviewer 条件の無い task）。
- `crates/task-core/src/transition/tests.rs`: `ReviewNotJudged` は reviewing からだけ、attempts が残っても failed、attempts + 1、reason `review_fail`。
- `crates/task-core/src/retry_policy/tests.rs`・`crates/task-ops/src/replay/tests.rs`: failed からの rereview で試行の履歴と attempts が 1 戻る。

## 本番への移行

config・DB・systemd の変更は無い。新しい event の種類・API の欄も無い。昇格の後に読むだけで確かめる手順は進捗の「本番への移行」。
