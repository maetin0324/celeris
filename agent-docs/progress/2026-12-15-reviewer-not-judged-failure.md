---
title: reviewer が判定できずに failed になった task を infra に分け、受信箱で rereview を推す
tasks: [01M9X7EFYWNAQXCYYR54EZSXYH]
status: done
updated: 2026-12-15
---
# reviewer が判定できずに failed になった task を infra に分け、受信箱で rereview を推す

完了日: 2026-12-15

設計: [ADR 2026-12-15-reviewer-not-judged-failure](../adr/2026-12-15-reviewer-not-judged-failure.md)（D1〜D5）。
起点: [2026-12-15-reviewer-resume-rejected-visible](2026-12-15-reviewer-resume-rejected-visible.md) の提案 1（人の決定 2026-12-15 16:07Z）。

## 決定（要点。理由と採らなかった案は ADR）

- (a) 分類: infra。最後の review の不合格の verdict がすべて `reviewer infra failure ×` なら `classify_task_failure` が infra を返す。新しい分類は
  足さない（`FailureClass` は API の enum で、D9・planner の文・view の全消費者に効くため）。
- (b) 推奨: `rereview`（worker run を起こさず判定だけやり直す）。同じ worker の出力で reviewer が判定できなかったのが 1 回目のときだけ推し、
  rereview の後も判定できなければ推奨なし（CoS が推奨を answer して rereview を繰り返さないため）。rereview できない task は推奨なし。
  `retry`・`reopen` は worker run の費用が無駄になるので採らない。
- (c) 範囲: reviewer infra failure ×N 全体（resume の拒否に限らない）。reviewer の供給側の上限（`requeue limit (N) reached`）は範囲外（提案 2）。
- 運び方: `AttentionItem::Failed` に API に出さない欄 `reviewer_not_judged` を足した。API の型の形・`docs/api/v1`・`web/api/generated` は変えない。

## 変更

commit（件名。基準は `git merge-base HEAD main`）:

- `reviewer-not-judged repro: ADR と、reviewer infra failure ×N で failed になった task が work と出て受信箱に rereview の推奨が無いことを確かめる試験（直す前は 2 件落ちる）`
- `reviewer-not-judged fix: reviewer が判定できずに failed になった task を infra に分け、受信箱の failed の件で rereview を選択肢の先頭に足して 1 回目だけ推す`
- `reviewer-not-judged record: ADR-0070 と reviewer-resume-rejected-visible の付記、architecture map`
- `reviewer-not-judged fix: inbox の failed の件の組み立てを build_attention から failed_attention に出す（関数の行の閾値）`
- `reviewer-not-judged record: 進捗`
- `reviewer-not-judged record: 提出時の HEAD の検査の結果を進捗に書く`

変えた行:

- `crates/task-ops/src/derive.rs`: `REVIEWER_INFRA_LIMIT_PREFIX`（`reviewer infra failure ×`。`reviewer_infra_limit_message` と
  `reviewer_resume_rejection_streak` の文字列をこの定数に置き換えた。文は同じ）、`reviewer_not_judged_reviews`（D1。最後の `review_fail` の
  後ろの不合格の verdict がすべてこの頭なら 1、`rereview` でつながる前の review も数える）を足した。`classify_task_failure` の `review_fail`
  の枝は、この数が 1 以上なら infra（理由の 1 行・ディスク不足の注記は同じ）。
- `crates/task-ops/src/inbox.rs`: `AttentionItem::Failed.reviewer_not_judged`（`#[serde(skip)]`・`#[schemars(skip)]`）。failed の件の組み立てを
  `build_attention` から `failed_attention` に出した（`build_attention` が関数の行の閾値 200 を 1 行超えたため。中身は同じ）。
- `crates/task-ops/src/human_inbox/failed.rs`（新規）: failed の件の題・本文・選択肢・推奨。`human_inbox.rs` の `failed_title`・
  `failed_detail` と `Builder::attention` の failed の枝をここへ移し、`rereview` の選択肢（先頭、`POST /tasks/{id}/rereview`）と
  `failed_recommendation`（ADR D2 の表）、2 回目からの本文の頭を足した。`human_inbox.rs` は 1978 → 1920 行。
- 文書: ADR 2026-12-15-reviewer-not-judged-failure（新規）、ADR-0070 と ADR 2026-12-15-reviewer-resume-rejected-visible の付記、
  `docs/architecture-map.md` の受信箱の行。
- 変えていないもの: dispatcher（`on_review_finished`・`review_decision::reviewer_failure`・`ReviewerSink`）、`tree_units.rs`（D9）、
  `config/skills/`、API の型の形、web。

## 効き方（変わる所・変わらない所）

1. `classify_task_failure` の呼び手
   - `view::task_failure`（`TaskDetail.failure`）: reviewer が判定できなかった failed の `class` が `infra` になる。`reason` は同じ。
   - `inbox::failed_attention`（`AttentionItem::Failed.class`）: 同じく `infra`。受信箱の題が `失敗: <題>（infra）`（resume の拒否が続いた
     件は `失敗: <題>（infra・reviewer の resume の拒否が <本数> 回続いた）`）になる。
   - `tree::child_failure`: 子の分類が `infra` になり、下の 2. と、planner に渡す子の失敗の文（`planner_flow.rs` の 2 か所、`(infra): …`）
     が変わる。cancelled の子は今までどおり work。
   - 分類は events から読むたびに作る（DB に持たない）ので、昇格の前に failed になった task にも遡って効く。
2. 木の子の自動の作り直し（`tree_units.rs` の `handle_child_infra_failure`、ADR-0079 D9、`MAX_CHILD_INFRA_RETRIES = 1`）: 子が reviewer
   infra failure ×N で failed になると、今までは work なので unit が failed を写して親の replan（planner の run）になった。これからは infra
   なので、同じ unit から 1 回だけ子を作り直し（worker から。同じ基点）、それも失敗すると unit `blocked(infra)` と障害通知（`TaskFailed`）
   になる（親の段階は止まり、兄弟は続く）。`tree_units.rs` は変えていない。子をその場で rereview する方が安い（提案 1）。
3. 受信箱の推奨（`human_inbox`）: ADR D2 の表のとおり。reviewer が判定した不合格・command check の不合格・混ざった review の件、worker の
   infra の件は、分類・推奨・選択肢・`native` が今までと同じ（試験 2・4・5）。`rereview` の答えは既存の `delegated_request`
   （`POST /api/v1/tasks/{id}/<option>`）で `comment::rereview` に届く。`native` は `POST /retry` のままなので、CoS が `/cos/operations` で
   直接 `task.rereview` を送っても受信箱の待ちには結び付かない（今までと同じ）。
4. CoS
   - review_rework の basis（`task-api/src/cos/basis/review_rework.rs`）: 変わらない。`reviewer(` で始まる verdict だけを差し戻しと読み、
     reviewer infra failure の verdict は差し戻しに読まない（既存の `rejection_is_none_without_a_reviewer_verdict_or_after_a_reopen` と
     `cos_review_rework.rs` の `review_rework_leaves_human_checks_labels_and_other_failures_to_a_person`）。
   - daemon の照合（`task_ops::triage_match`）: 変えていない。failed の件の本文に `reviewer(` があれば review_rework の候補を出すので、
     reviewer infra failure の件（verdict が `reviewer(<id>)` を含む）にも候補が出続ける。CoS がそれで reopen を答えると basis が 422
     （`cos_basis_invalid`）で断る（今までと同じ）。照合の直しは提案 3。
   - 人への escalate（ADR 2026-11-12-discord-person-or-operator D2、`reserved_options.rs`）: 推奨が `rereview` になったので、CoS が
     `rereview` を人に残す選択肢に挙げずに人へ回すと `cos_answer_unreserved_recommendation`（422）で断られ、CoS は `task_scope` で
     `rereview` を答えることになる（`rereview` は basis の特別な規則が無く、`task_scope` で答えられる）。今までは推奨なしなので人へ回せた。
     2 回目（推奨なし）は今までどおり人へ回せる。
   - CoS の skill（`config/skills/cos-inbox-triage`）: 変えていない。§3 の (e) の除外「reviewer の判定以外の失敗（command check・infra・
     予算切れ）」は review_rework についての文で、rereview には触れていない。文の案は提案 4。
5. 障害・失敗の通知
   - bad_news（`task-dispatch/src/reports.rs`、failed になれば原因を問わず 1 件）: 変わらない。
   - 受信箱の件の通知（`task-api/src/inbox_notifications.rs`）: 分類と推奨を見ないので、通知が出る・出ないは変わらない。CoS 不在の退避の
     packet（`cos_chat/fallback.rs`）は推奨を写すので `rereview` と出る。
   - `TaskFailed`: D9 と生存確認の経路だけ。上の 2. のとおり、木の子が作り直しの後も reviewer infra failure で落ちると出るようになる。
6. 変わらない所: `project_snapshot` の `failure_class`（最後の遷移が `review_fail` なら `review_failed`。`classify_task_failure` を使わない）、
   attempts が残っている間の reviewer infra failure ×N（`review_fail` で ready に戻り worker run をやり直す。提案 5）、
   `comment::can_rereview` と `Trigger::Rereview`（failed からは attempts を 1 戻す）。

## 試験（守る不変条件と、既存の試験で検出できなかった理由）

不変条件: reviewer が成果物を判定していない failed は work と出ない。推す rereview は同じ worker の出力につき 1 回。reviewer が判定した
不合格の件は今までどおり。既存の試験は上限・verdict の頭・題の拒否の本数（`review.rs` の `reviewer_infra_failure_retry_limit_*`、
`reviewer_resume_rejected.rs`）と、reviewer が判定した不合格の分類（`classify_task_failure_marks_review_fail_and_worker_error_as_work`）
だけを見て、reviewer infra failure ×N の分類・推奨・選択肢を見ないので検出できなかった。偽の adapter は実時間の sleep を使わない。

1. `crates/task-ops/src/derive/tests.rs` の `classify_task_failure_marks_a_review_the_reviewer_could_not_judge_as_infra`（受け入れ 3・4）:
   reviewer infra failure ×3 だけの review は infra（理由は verdict の 1 行目）、command check の不合格と混ざれば work、reviewer が判定した
   不合格は work。直す前は 1 つ目の確かめで落ちた（`left: (Work, …)`）。
2. `crates/task-dispatch/src/dispatcher/tests/reviewer_not_judged.rs` の `reviewer_not_judged_failed_item_recommends_one_rereview`
   （受け入れ 3）: `max_reviewer_retries = 2` で reviewer run 3 本が判定できずに failed（attempts 1）になると、分類と `tree::child_failure`
   が infra、受信箱の件は題 `失敗: t（infra）`・選択肢 `rereview, retry, reopen, cancel`・推奨 `rereview`。`comment::rereview` の後、reviewer
   run 3 本がまた判定できずに failed になると、worker run は 1 本のまま、推奨なし、本文の頭が
   `rereview の後も reviewer が判定できなかった（2 回続いた）。…`。直す前は分類の確かめで落ちた（`left: Work`）。
3. 同じ file の `reviewer_not_judged_judged_rejection_keeps_work_and_no_recommendation`（受け入れ 4 の対照）: reviewer が判定した不合格の件は
   work・題 `失敗: t（work）`・選択肢 `retry, reopen, cancel`・推奨なし。直す前も後も通る。
4. `crates/task-ops/src/derive/tests.rs` の `reviewer_not_judged_reviews_counts_rereviews_of_the_same_output`: rereview でつながる間だけ数え、
   reviewer が判定した review・worker の新しい出力で止まる。
5. `crates/task-ops/src/human_inbox/tests.rs` の `human_inbox_failed_recommends_rereview_once_when_the_reviewer_could_not_judge`（ADR D2 の表）と、
   既存の `human_inbox_failed_recommends_retry_only_for_infra`（`reviewer_not_judged = 0` の infra は `retry`、work は推奨なし。work の選択肢も
   `retry, reopen, cancel` のままであることを足した）。
6. `crates/task-dispatch/src/dispatcher/tests/reviewer_resume_rejected.rs`: 題の分類を `work` から `infra` に直し、推奨 `rereview` を足した
   （`..._streak_is_named_in_the_failed_inbox_item` と `..._other_infra_failures_keep_the_plain_form`）。印・延期の数（`consecutive_reviewer_infra_failures`
   が 2）・上限の reviewer run の数・verdict の頭と本数（`reviewer infra failure ×2: lead session resume rejected ×3: …`）・本文の頭の確かめは
   変えていない。

受け入れ 4 の「01M9WYWM47GD の D1〜D4 が変わっていない」ことは、上の 6. に加えて既存の試験が示す: `review.rs` の
`reviewer_infra_failure_retry_limit_fails_reviewer_criteria`（上限と verdict の頭）、`derive/tests.rs` の
`reviewer_resume_rejection_streak_needs_every_counted_failure_to_be_a_rejection`（印・延期・上限の文・本数の読み取り）、
`review_decision/tests.rs` の `reviewer_failure_keeps_the_two_counters_apart_and_marks_only_rejected_runs`、`review_rework.rs` の
`rejection_is_none_without_a_reviewer_verdict_or_after_a_reopen`。変えたのは D4 の題の分類の語（`work` → `infra`）と推奨（無し → `rereview`）
だけで、これはこの task の決定（ADR 2026-12-15-reviewer-not-judged-failure D1・D2）。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

main（tick-git-stall-startup の 3 commit）の上に衝突なしで rebase した後の HEAD（commit `reviewer-not-judged record: 進捗`）で実行した。
その後の commit はこの節の追記と status だけ。

- `bash scripts/dev/test-affected.sh` → exit 0（1226 秒。対象 celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・
  task-dispatch・task-ops・task-worker と web の型検査（tsc -b）・unit。nextest 7420 passed・33 skipped、web の vitest 108 files・777 tests
  passed、repo-health verdict=pass・new 0・worsened 0、repo_health_gate all checks passed）。rebase の前の HEAD でも exit 0（7419 passed）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → ok。
- `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)`（rebase の前）: 1 回目は `size.responsibility-growth` が fail
  （`inbox::build_attention` が 267 行で閾値 200 を 1 行悪化）。`failed_attention` に分けた後は verdict=pass・new 0・worsened 0。
- 直す前に落ちること（repro の commit の HEAD）: `cargo nextest run -p task-ops classify_task_failure_marks_a_review_the_reviewer_could_not_judge_as_infra`
  → 1 件 FAIL（`left: (Work, "reviewer infra failure ×3: …")`、`right: (Infra, …)`）。`cargo nextest run -p task-dispatch reviewer_not_judged`
  → 2 件中 1 件 FAIL（`reviewer_not_judged_failed_item_recommends_one_rereview` が `left: Work`、`right: Infra`）、対照の
  `reviewer_not_judged_judged_rejection_keeps_work_and_no_recommendation` は pass。fix の後は両方 pass。
- `docs/api/v1`・`web/api/generated` に差分は無い（`git diff --stat $(git merge-base HEAD main) HEAD` に出ない）。

## 本番への移行

config・DB・systemd の書き換えは無い。分類と推奨は読むたびに events から作るので、昇格の後すぐ、24 時間以内に failed になった件に効く。
運用者が読むだけで確かめる手順:

1. reviewer infra failure ×N の verdict のある task を探す（2026-12-15 に読みだけで確かめた: task 01M9W8GCN4PY4JAHVB6ENSGPQA の
   seq 235 が `transitioned`（`review_fail`）、238〜247 が verdict で、そのうち 240〜243 が `reviewer infra failure ×3: reviewer(…)`）:
   `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT task_id, seq, substr(json_extract(json,'\$.reason'),1,80) FROM events WHERE json_extract(json,'\$.type')='review_verdict' AND json_extract(json,'\$.reason') LIKE 'reviewer infra failure ×%' ORDER BY id DESC LIMIT 5;"`
2. その task が failed のまま 24 時間以内なら、web の受信箱（または `GET /api/v1/inbox/items`）の failed の件の題が `失敗: <題>（infra）`
   （resume の拒否が続いた件は `（infra・reviewer の resume の拒否が N 回続いた）`）で、選択肢の先頭が「判定だけやり直す（実装 run を
   起こさない）」、推奨が `rereview` になっている。task の詳細（`GET /api/v1/tasks/<id>`）の `failure.class` は `infra`。
3. reviewer が判定した不合格で failed になった件は、今までどおり `失敗: <題>（work）`・推奨なし・選択肢は「やり直す（複製）」「同じ task を
   開き直す」「諦める」。
4. CoS が推奨どおり `rereview` を答えたら、その task の events に `transitioned`（`rereview`）があり、reviewer でない `worker_started`（新しい worker run）が
   増えていない:
   `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT seq, json_extract(json,'\$.type'), json_extract(json,'\$.reason') FROM events WHERE task_id='<task id>' AND json_extract(json,'\$.type') IN ('transitioned','worker_started') ORDER BY seq DESC LIMIT 10;"`

## 未解決

- reviewer の基盤の障害が続くと、CoS が 1 回 rereview を答えた後の failed（推奨なし）は人に回る。そのときの人の手順（reviewer の基盤の
  確かめ方）は書いていない。
- `triage_match` の review_rework の候補が reviewer infra failure の件にも出る（今までと同じ。提案 3）。

## 提案

- 提案 1: 木の子が D1 で infra になったときは、D9 の作り直し（worker から）ではなく、同じ子を 1 回 rereview する（worker の出力は判定されて
  いないだけなので）。`tree_units.rs` の `handle_child_infra_failure` の変更で、D9 の数え方（`MAX_CHILD_INFRA_RETRIES`）との関係を決める要がある。
- 提案 2: reviewer の供給側の上限（verdict `requeue limit (N) reached: …`）で failed になった task の分類を決める（今は work・推奨なし）。
  次の手は account の cooldown を待つことなので、推奨は rereview ではなく「待ってから rereview」になる。
- 提案 3: `triage_match` の failed の件の review_rework の候補を、受信箱の件の推奨が `rereview` の件では出さず、`task_scope` の候補にする
  （`MatchInput` に推奨を足す）。今は basis が 422 で断るまで CoS が誤った category を試す。
- 提案 4（CoS の skill の文。この task では変えていない）: `config/skills/cos-inbox-triage/SKILL.md` §3 の answer の箇条に次を足す。
  「failed の件で推奨が `rereview`（reviewer が判定できなかった。題が `（infra…）`）なら、`task_scope` で `rereview` を答える（refs に
  `{"kind":"adr","id":"agent-docs/adr/2026-12-15-reviewer-not-judged-failure.md"}`）。推奨の無い reviewer infra failure の件（rereview の後も
  判定できなかった）は答えず、`operator` へ escalate する（reviewer の基盤の確かめが要る）。」理由: 今の skill は rereview に触れておらず、
  CoS は escalate の 422（`cos_answer_unreserved_recommendation`）で初めて rereview を答えることになる。2 回目を `operator` に回すのは、
  原因が Celeris の外（adapter・アカウント・Lead session）にあることが多いため。
- 提案 5: attempts が残っている間に reviewer infra failure ×N になると、`review_fail` で ready に戻り worker run をやり直す（成果物は判定
  されていないだけ）。attempts を消費せず reviewing のまま止めるか、rereview と同じ扱いにするかを決める。
