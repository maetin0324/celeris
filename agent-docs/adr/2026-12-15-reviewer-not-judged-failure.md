# 2026-12-15 reviewer が判定できずに failed になった task を infra に分け、受信箱で rereview を推す

状態: 採用（task 01M9X7EFYWNAQXCYYR54EZSXYH）

関係: [ADR-0070](0070-task-failure-visibility-and-handoff-safe-runs.md) D1（failed の分類）・D2（rereview の条件）、
[ADR-0054](0054-stateful-sessions-and-streaming-chat.md) D2・Phase 113 D3（reviewer infra failure の上限、failed からの rereview）、
[ADR 2026-12-15-reviewer-resume-rejected-visible](2026-12-15-reviewer-resume-rejected-visible.md)（D1〜D4）、
[ADR-0079](0079-recursive-task-decomposition.md) D9（木の子の作り直し）、[ADR 2026-10-29-cos-review-rework-reopen](2026-10-29-cos-review-rework-reopen.md)、
[ADR 2026-11-12-cos-triage-scope](2026-11-12-cos-triage-scope.md)、[ADR 2026-11-12-discord-person-or-operator](2026-11-12-discord-person-or-operator.md) D2。

## 背景

reviewer run が `[review] max_reviewer_retries` 回続けて reviewer 自身の infra failure（`is_error` の結果・process の失敗・adapter の
error・Lead session の resume の拒否・budget 切れ・判定の代わりの yield や job の wait。`review::ReviewerProviderFailure` の
`outcome = None`）で終わると、reviewer 条件は verdict `reviewer infra failure ×<上限>: …` で不合格になり、attempts を使い切っていれば
task は `review_fail` で failed になる。`task_ops::derive::classify_task_failure` は `review_fail` を常に work にするので、受信箱の failed の
件は `失敗: <題>（work）` と出て推奨が付かなかった（`human_inbox` の推奨は infra のときだけ `retry`）。reviewer は成果物を判定していない
のに、人が中身を見て判断する失敗（work）と同じに見えた（進捗 `agent-docs/progress/2026-12-15-reviewer-resume-rejected-visible.md` の提案 1）。

## 決定

D1（分類）: 最後の review の不合格の verdict がすべて `reviewer infra failure ×` で始まる failed は infra にする。判定は
`task_ops::derive::reviewer_not_judged_reviews`（純粋関数）が持つ。最後の `Transitioned` が `review_fail` で、その後ろの
`ReviewVerdict{pass: false}`（`apply_transition_with_events` は遷移の後に同じ transaction で verdict を書くので、その review の verdict）が
1 件以上あり、すべて頭が `REVIEWER_INFRA_LIMIT_PREFIX`（`reviewer infra failure ×`）なら 1。その review が `rereview` の遷移で始まって
いれば、前の `review_fail` の verdict も同じ規則で見て数え続ける。`classify_task_failure` はこの数が 1 以上なら infra を返す。理由の 1 行
（verdict の 1 行目）とディスク不足の注記は今までと同じ。reviewer が判定した不合格・command check・human・health の不合格、これらと
reviewer infra failure が混ざった review は今までどおり work。

D2（推奨）: 受信箱の failed の件（`human_inbox`）は、D1 の数が 1 以上で task を rereview できる（`TaskRef.actions` に `rereview`。
`comment::can_rereview`）なら、選択肢の先頭に `rereview`（「判定だけやり直す（実装 run を起こさない）」、`POST /tasks/{id}/rereview`）を
足す。推奨は次のとおり。

| D1 の数 | rereview できる | 推奨 | 本文 |
|---|---|---|---|
| 1（同じ worker の出力を reviewer が判定できなかったのが初めて） | はい | `rereview` | 今までと同じ |
| 2 以上（rereview の後も判定できなかった） | はい | なし | 頭に「rereview の後も reviewer が判定できなかった（N 回続いた）。同じ原因が続いているので推奨を付けない。」 |
| 1 以上 | いいえ（support task など） | なし | 今までと同じ |

それ以外の failed の件の推奨（infra は `retry`、work は無し）・選択肢・`answer.native`（`POST /api/v1/tasks/{id}/retry`）は変えない。
`rereview` の答えは既存の経路（`inbox_notifications::delegated_request` が failed の件の選択肢を `POST /api/v1/tasks/{id}/<option>` に
委ねる）で `comment::rereview` に届く。

D3（範囲）: reviewer infra failure ×N 全体。Lead session の resume の拒否が続いた件（ADR 2026-12-15-reviewer-resume-rejected-visible
D3 の verdict）だけに限らない。拒否の本数は今までどおり題に出る（同 D4）。分類が変わるので題は
`失敗: <題>（infra・reviewer の resume の拒否が <本数> 回続いた）` になる。

D4（運び方）: `AttentionItem::Failed` に API に出さない欄 `reviewer_not_judged`（serde・schemars の skip。`InboxItem.detail_full` と同じ
扱い）を足す。`inbox::build_attention` が events から D1 の関数で埋め、`human_inbox` が D2 で読む。API の型の形・`docs/api/v1`・
`web/api/generated`・web の画面は変わらない（web は題・本文・選択肢・推奨をそのまま出す）。

D5（変えないもの）: ADR 2026-12-15-reviewer-resume-rejected-visible の D1（`lead session resume rejected` の印）・D2（延期の文と
`consecutive_reviewer_infra_failures` の数え方）・D3（verdict の頭 `reviewer infra failure ×` と拒否の本数）・`[review] max_reviewer_retries`
の上限、D4 の題の本数と本文の頭の文。CoS の review_rework の basis（`reviewer(` で始まる verdict だけを差し戻しと読む）。

## 採らなかった案

- (a) 新しい分類を足す（例 `reviewer_infra`）: `FailureClass` は API の enum（`AttentionItem::Failed.class`・`TaskDetail.failure.class`・
  web の型）で、木の子の作り直し（D9 の `== Infra`）・planner に渡す子の失敗の文 `(infra)`・view など全ての消費者に第 3 の値の扱いを
  足すことになる。ADR-0070 D1 の二分（work = 人が中身を見て判断する、infra = 基盤の都合）で足りる。reviewer が判定していない失敗は
  中身の判断ではない。区別が要るのは受信箱の推奨だけなので、D4 の欄で運ぶ。
- (a) work のまま: 成果物の不合格ではないのに work と出て、木の子は親の replan（planner の run）に回る。
- (b) `retry`: 複製の task で worker run から全部やり直す。成果物は判定されていないだけなので、実装の run の費用が無駄になる。
- (b) `reopen`: 同じ task で worker run を起こし直す。worker に直す内容が無い。CoS の review_rework（reopen）の basis は `reviewer(` で
  始まる verdict だけを差し戻しと読むので、この失敗には使えない。
- (b) 推奨なし: 人か CoS が理由の文を読んで rereview を選ぶ必要があり、背景の問題が残る。
- (b) 毎回 `rereview` を推す: CoS は推奨が人に残す選択肢でなければ推奨を answer する（ADR 2026-11-12-discord-person-or-operator D2）。
  同じ原因（壊れた adapter・Lead session の不具合など）が続く限り、rereview → reviewer infra failure ×N → failed → rereview が止まらず、
  1 周ごとに reviewer run を `max_reviewer_retries + 1` 本使う。推すのは 1 回に限り、2 回目からは人が reviewer の基盤を確かめる。
- (c) resume の拒否だけ: 拒否以外の reviewer infra failure（`is_error`・process の失敗・budget 切れ）も reviewer が判定していない点は
  同じで、分ける理由が無い。
- 範囲に reviewer の供給側の上限（`requeue limit (N) reached: …`。`max_requeues` で数える）を入れる: 供給側の失敗は account の
  cooldown を待つのが次の手で、すぐの rereview は同じ上限に当たる。数え方も別（ADR-0054 D2）。この task の範囲外とし、進捗の提案に書く。
- 推奨を分類と rereview の可否だけで決める（D4 の欄なし）: ディスク不足の注記で infra になった `review_fail`（reviewer が判定した不合格を
  含む）の推奨も `retry` から `rereview` に変わり、reviewer が判定した失敗の推奨を変えないという条件を破る。
- 受信箱の件の理由の文（`AttentionItem::Failed.reason`）から読む: 理由は worker の outcome と最後の worker run の全 review の不合格の
  verdict をつないだ文で、最後の review だけを取り出せない（rereview の前の verdict や worker の要約の引用を読み違える）。
- `AttentionItem::Failed` に API の欄として足す: web に使い道が無い（題・本文・選択肢・推奨で出る）。

## 効き方（詳細は進捗）

- `view` の `TaskDetail.failure`・`tree::child_failure`・planner に渡す子の失敗の文: class が infra になる。
- 木の子（ADR-0079 D9）: 子が D1 で infra になると、親の replan ではなく同じ unit から 1 回だけ子を作り直し（worker から）、それも失敗すると
  unit を `blocked(infra)` にして障害通知（`TaskFailed`）を出す。子をその場で rereview する方が安いが、D9 の変更は範囲外（進捗の提案）。
- 通知: bad_news（failed になれば原因を問わず）と受信箱の件の通知は分類も推奨も見ないので変わらない。`TaskFailed` は D9 と生存確認の
  経路だけ。
- CoS: review_rework の basis は変わらない。`triage_match` は本文に `reviewer(` があれば review_rework の候補を出し続ける（reviewer infra
  failure の verdict も `reviewer(<id>)` を含む）が、basis が 422 で断る。推奨が `rereview` になるので、CoS は skill §3 の規則で `task_scope`
  の rereview を答えることになる。skill の文と照合の変更は進捗の提案。
- `project_snapshot` の `failure_class`（`review_fail` → `review_failed`）は `classify_task_failure` を使わないので変わらない。

## 試験

- `crates/task-ops/src/derive/tests.rs`: D1（reviewer infra failure ×N だけの review は infra、混ざれば work、rereview でつながる数、
  判定した review で止まる）。分類の試験は直す前に落ちる。
- `crates/task-ops/src/human_inbox/tests.rs`: D2 の表と、`reviewer_not_judged = 0` の件の選択肢・推奨が今までと同じこと。
- `crates/task-dispatch/src/dispatcher/tests/reviewer_not_judged.rs`（`reviewer_not_judged_`）: dispatcher を回し、reviewer infra failure ×N で
  failed になった件が infra・推奨 `rereview` になり、rereview の後も判定できなければ推奨なしになること（直す前に落ちる）。対照として、
  reviewer が判定した不合格の件は work・推奨なし・選択肢は今までと同じ。
- `crates/task-dispatch/src/dispatcher/tests/reviewer_resume_rejected.rs`: 題の分類を `work` から `infra` に直し、推奨を確かめる。印・
  延期・上限・verdict の頭・本数の確かめは変えない。

## 本番への移行

config・DB の書き換えは無い。昇格の後に読むだけで確かめる手順は進捗 `agent-docs/progress/2026-12-15-reviewer-not-judged-failure.md` の
「本番への移行」。
