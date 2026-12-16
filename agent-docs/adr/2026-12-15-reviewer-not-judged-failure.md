# 2026-12-15 reviewer が判定できずに failed になった task を infra に分け、受信箱で rereview を推す

状態: 採用（task 01M9X7EFYWNAQXCYYR54EZSXYH。付記 A1〜A4 は task 01M9XHZM6526J2MBQH07411QF1）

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

## 付記 2026-12-15: reviewer の供給側の上限と、推奨が rereview の件の照合（task 01M9XHZM6526J2MBQH07411QF1）

起点: 進捗 `agent-docs/progress/2026-12-15-reviewer-not-judged-failure.md` の提案 2・3（人の決定 2026-12-15 19:10Z の取り次ぎ）。
D1〜D5 と、reviewer が判定した不合格（work）の件の形は変えない。CoS の skill（`config/skills/cos-inbox-triage`）の文と
`policy_version` も変えない（後続の task が変える。文の案は進捗 `agent-docs/progress/2026-12-15-reviewer-supply-limit.md`）。

背景: reviewer run がプロバイダの分類できた供給側の失敗（`ProviderOutcome::Throttled`・`Exhausted`。`AuthFailed` は数えない）で
`max_requeues` 回続けて延期されると、`review_decision::reviewer_failure` は reviewer 条件を verdict `requeue limit (N) reached: reviewer(<run>): …`
で不合格にし、attempts を使い切っていれば task は `review_fail` で failed になる。D1 はこの verdict を数えないので、受信箱の件は
`失敗: <題>（work）`・推奨なしで、reviewer が判定した不合格と同じに見えた。また `triage_match` は failed の件の本文に `reviewer(` があれば
review_rework の候補を出すので、推奨が `rereview` の件（D2）でも CoS は reopen を試して basis の 422 で断られていた。

A1（分類）: 最後の review の不合格の verdict が 1 件以上あり、すべて `requeue limit (`（`derive::REQUEUE_LIMIT_MARKER`。
`review_decision::reviewer_failure` の `limit_message` もこの定数で書く）で始まる failed は infra にする。数は
`derive::reviewer_supply_limited_reviews`（純粋関数）が持つ: 最後の review が供給側の上限なら、`rereview` でつながる、reviewer が判定
できなかった review（供給側の上限か `reviewer infra failure ×N`）の数。D1 と同じ走査（`unjudged_review_chain` に 1 つにした）を条件だけ
変えて使う。D1 の数（`reviewer_not_judged_reviews`）は今までどおり `reviewer infra failure ×` だけを数え、供給側の上限の review で止まる。
`classify_task_failure` は 2 つの数の和が 1 以上なら infra。決定的な不合格と混ざった review、reviewer が判定した不合格は work のまま。

A2（題・選択肢・推奨）: 受信箱の failed の件は次のとおり。`AttentionItem::Failed` に D4 と同じ扱い（serde・schemars の skip）の欄
`reviewer_supply_limited` を足して運ぶ。

| A1 の数 | rereview できる | 題 | 選択肢 | 推奨 | 本文の頭 |
|---|---|---|---|---|---|
| 1 | はい | `失敗: <題>（infra・reviewer の供給側の上限）` | `rereview`（「cooldown が明けてから判定だけやり直す（実装 run を起こさない）」）, `retry`, `reopen`, `cancel` | `rereview` | 「reviewer run が供給側の失敗（rate limit・枠切れ・起動の失敗）で続けて延期され、上限（max_requeues）に達して判定できなかった（成果物の不合格ではない）。rereview すると、reviewer run は account・source の cooldown が明けるまで起きない（routing が待つ。cooldown の終わりは GUI の LLM の画面か GET /api/v1/llm/accounts で見る）。」 |
| 2 以上 | はい | 同じ | 同じ | なし | D2 の「rereview の後も reviewer が判定できなかった（N 回続いた）。…」の後に、上の 1 文目 |
| 1 以上 | いいえ | 同じ | `retry`, `reopen`, `cancel` | なし | 上の 1 文目 |

`answer.native`（`POST /api/v1/tasks/{id}/retry`）と `rereview` の答えの経路（`delegated_request` → `comment::rereview`）は D2 と同じ。

A3（いつ推すか・待ちの時刻）: 推奨は failed になった時点から `rereview`（1 回目だけ）にし、時刻で変えない。待ちの時刻は受信箱の件に
写さない。理由:
- 「待ってから rereview」は Celeris が行う。rereview の後の reviewer run は `pick_reviewer` → `select_route` で選ばれ、供給側の失敗で
  cooldown にした account（account の台帳）・source（routing の source cooldown）は選ばれない。選べなければ reviewer run は起きず
  （`review_spawn.rs` の「reviewer run deferred (no admissible route)」）、延期は `max_requeues` に数えない。すぐ rereview しても、
  reviewer run が起きるのは cooldown が明けた後になる。
- 時刻の正本は account の台帳（`task-dispatch::accounts` の file）と routing の source cooldown で、受信箱の件は SQLite の events から
  作る。写すと正本が 2 つになり、再失敗での延長・再ログインでの解除とずれる。events の `ProviderThrottled.until` は account の pool の
  無い source でしか書かれない。
- 時刻まで推奨を出さない形にすると、CoS は件を受け取った時点で推奨なしの件として人に回せてしまい、明けた後に推奨が変わっても
  一次対応の入口が無い。
- cooldown が明けた後も供給側の失敗が続けば、rereview は同じ上限に当たる（人が待つ時刻を延ばしても、cooldown より良い時刻を
  知る手段は無い）。D2 と同じく推すのは 1 回に限り、2 回目からは人か運用者が account・source の状態を確かめる。数は 2 種類の未判定を
  通して数えるので、reviewer infra failure ×N と供給側の上限が交互に続いても、供給側の上限の件を推すのは 1 回で止まる
  （D1 の件の推奨は D2 のまま）。

A4（照合）: `triage_match::MatchInput` に `recommended`（件の推奨）を足す。failed の件で推奨が `rereview`（D2・A2）なら、本文に
`reviewer(` があっても review_rework の候補を出さず、`task_scope` の候補にする。推奨が無い・`rereview` 以外の failed の件は今までどおり
本文から review_rework の候補を出す（reviewer が判定した不合格の件は変わらない）。埋め方:
- resolve API（`task-api cos/inbox.rs` の `reserved`）: 派生の受信箱の件の `recommended`。
- daemon（`cos_context::with_triage_match`）: CoS の受信箱の行（`cos_inbox_items`）は推奨を持たないので、failed の件だけ
  `human_inbox::failed_item_recommendation`（受信箱の件と同じ `inbox::failed_attention` と推奨の規則。件の task が failed でない、
  件の id が今の failed の件でなければ `None`）で読む。他の kind は照合が推奨を読まないので `None`。

採らなかった案:
- 新しい分類（`supply` など）: 上の「採らなかった案」の (a) と同じ理由（`FailureClass` は API の enum で全消費者に効く）。
- `retry`・`reopen` を推す: worker run の費用が無駄になる（D2 と同じ）。
- cooldown の終わりまで推奨なし、または `due_at` に時刻を入れる: A3 のとおり時刻の正本は受信箱の外にあり、CoS の一次対応の時点と
  ずれる。`due_at` は人の期限の欄で、待ちの明けではない。
- 受信箱の件の作りで account の台帳を読む: task-ops の受信箱に台帳の file を読む口を足すことになり、正本が 2 つになる。
- 供給側の上限を D1 の数に入れる: D1 の数と D2 の表（`reviewer infra failure ×N` の件の題・本文・推奨）が変わる。D1〜D5 は変えない。
- daemon の照合で推奨が無い failed の件をすべて review_rework から外す: 推奨の無い reviewer が判定した不合格の件（work）の照合が
  変わる。範囲は推奨が rereview の件に限った（2 回目以降の未判定の件は今までどおり review_rework の候補が出る。進捗の未解決）。
- `CosChatInboxItem` に推奨を足す: worker protocol の schema が変わり、CoS の prompt の形が変わる。照合の行で足りる。

試験: `crates/task-ops/src/derive/tests.rs`（`classify_task_failure_marks_a_review_the_reviewer_supply_limit_stopped_as_infra`・
`reviewer_supply_limited_reviews_counts_unjudged_rereviews`）、`crates/task-ops/src/human_inbox/tests.rs`
（`human_inbox_failed_supply_limit_recommends_rereview_after_the_cooldown`）、`crates/task-ops/src/triage_match_tests.rs`
（`triage_match_failed_rereview_item_is_task_scope_not_review_rework`）、`crates/task-dispatch/src/dispatcher/tests/reviewer_not_judged.rs`
（`reviewer_not_judged_supply_limit_recommends_one_rereview`・`reviewer_not_judged_rereview_item_matches_task_scope_not_review_rework`、
対照の `reviewer_not_judged_judged_rejection_keeps_work_and_no_recommendation` に照合の確かめを足した）。

本番への移行: config・DB・systemd の書き換えは無い。確かめ方は進捗 `agent-docs/progress/2026-12-15-reviewer-supply-limit.md`。

## 付記 2026-12-16 A5: CoS の skill §3 の答え方と policy_version 14（task 01M9XHZM6FSF4K7D09EKBXMF6K）

起点: 進捗 `agent-docs/progress/2026-12-15-reviewer-not-judged-failure.md` の提案 4（人の決定 2026-12-15 19:10Z の取り次ぎ）。文の案は
進捗 `agent-docs/progress/2026-12-15-reviewer-supply-limit.md` の提案 1。D1〜D5・A1〜A4 と
[ADR 2026-12-15-reviewer-not-judged-no-worker-rerun](2026-12-15-reviewer-not-judged-no-worker-rerun.md) の D1〜D5 の挙動は変えない。
code の判定（分類・推奨・照合・basis の検査）も変えない。

決定: `config/skills/cos-inbox-triage/SKILL.md` §3 の answer の箇条に、次の答え方を書く。

- 推奨が `rereview` の failed の件（D2・A2。題 `（infra）`・`（infra・reviewer の resume の拒否が N 回続いた）`・`（infra・reviewer の供給側の上限）`。
  照合の行は A4 で `task_scope の候補`）は、§0 の人に残す件に当たらなければ `task_scope` で `rereview` を答える。refs にこの ADR
  （と task）を入れる。`review_rework`（reopen）は basis が 422 で断るので使わない。worker run を起こす `retry`・`reopen` も選ばない。
  attempts が残る task もこの件になる（no-worker-rerun D1）。
- 供給側の上限の件も、cooldown を待たずにすぐ `rereview` を答える（A3: 待つのは Celeris の routing。時刻を note に写さない）。
- 推奨の無い未判定の件（D2・A2 の 2 行目。rereview の後も判定できなかった）は答えず、`operator` へ escalate する。照合の行に
  `review_rework の候補` が出ても reopen を答えない（A4 の範囲外。supply-limit の進捗の未解決 1）。
- 木の子は 1 回目を daemon が自動で rereview する（no-worker-rerun D4）。子の件が推奨 `rereview` のまま開いていれば同じく答え、
  2 回目（unit が `blocked(infra)`）の子の件は推奨が無いので `operator` へ escalate する。
- 選択肢に `rereview` が無い件（rereview できない task）はこの規則に当たらない。

理由:
- 今の skill は rereview にも供給側の上限にも触れていない。CoS は照合の行か escalate の 422（`cos_answer_unreserved_recommendation`）から
  推奨に辿り着くことになり、間違った category を試す run が増える。
- 2 回目を人でなく `operator` に回すのは、原因が Celeris の外（adapter・account・source・Lead session）にあることが多く、§0 の人に残す件の
  どれにも当たらないため（§0 の「Celeris の外の操作が要る件」）。推奨が無いので、CoS が rereview を繰り返す経路も作らない（D2・D3）。
- 人に残す件の列挙（§0）・§2 の表・他の category の条件は変えない。(e) の除外の注記にこの箇条への参照を足しただけで、除外は緩めない。

版: 判定の基準（CoS が何に何を答えるか）が変わるので、ADR 2026-11-11-cos-skill-sync D4 の手順で policy_version を "14" に上げる。同じ commit で
SKILL.md の `metadata.version`・description・見出し、`[cos.triage]` の既定（`crates/celeris/src/config/cos.rs`）、`config/celeris.example.toml`・
`docs/ops/cos-chat.md` の例、`SOURCE.md` の変更記録、評価契約（`docs/ops/mlsys-main-4-ops-r1.md` §8）の行、CoS の常設の文脈の方針の要点の見出し
（`task_worker::cos_chat::standing::TRIAGE_POLICY` の「policy 14 の要点」）、KB の skill を既定の版で作る試験の fixture
（`credential_wait_notify`・`root_done_summary`・`classify_tick/e2e`）を変える。方針の要点の本文は変えない（800 字の上限に 7 字しか余りが無く、
この規則は failed の件だけの詳細なので skill §3 に置く）。

採らなかった案:
- 版を上げない（2026-11-11 の fallback の文の直しと同じ扱い）: 文の直しでなく、CoS の答えの選び方が変わる。操作の記録の `policy_version`
  （監査）と評価契約の condition は版で判定の基準を分けるので、同じ版のまま基準を変えると区別できない。また昇格の写し（`sync-skills.sh`）が
  失敗して KB の skill が古いまま残っても、版が同じなので ADR 2026-11-11-cos-skill-sync D3 の門が検出せず、CoS は古い方針で動く。
- 2 回目を人（`human`）へ回す: §0 の人に残す件に当たらず、人は reviewer の基盤を確かめる操作をしない（運用者の作業）。

本番への移行: 昇格で KB の skill が版 14 になり、運用者が本番 config の `[cos.triage] policy_version` を "14" に書き換えて reload するまで、
CoS run は止まる（ADR 2026-11-11-cos-skill-sync D3）。手順・止まる間の受信箱・確かめ方は進捗
`agent-docs/progress/2026-12-16-cos-skill-rereview-answer.md` の「本番への移行」。
