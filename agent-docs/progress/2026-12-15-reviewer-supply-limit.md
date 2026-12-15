---
title: reviewer の供給側の上限で failed になった件を infra に分けて rereview を推し、推奨が rereview の件の照合を task_scope にする
tasks: [01M9XHZM6526J2MBQH07411QF1]
status: done
updated: 2026-12-15
---
# reviewer の供給側の上限で failed になった件を infra に分けて rereview を推し、推奨が rereview の件の照合を task_scope にする

完了日: 2026-12-15

設計: [ADR 2026-12-15-reviewer-not-judged-failure](../adr/2026-12-15-reviewer-not-judged-failure.md) の付記 A1〜A4。
起点: [2026-12-15-reviewer-not-judged-failure](2026-12-15-reviewer-not-judged-failure.md) の提案 2・3（人の決定 2026-12-15 19:10Z の取り次ぎ）。
同 ADR の D1〜D5、reviewer が判定した不合格（work）の件の形、`config/skills/` と `policy_version` は変えていない。

## 決定（要点。理由と採らなかった案は ADR の付記）

- A1 分類: 最後の review の不合格の verdict がすべて `requeue limit (` で始まる failed は infra（`derive::reviewer_supply_limited_reviews`）。
- A2 見せ方: 題 `失敗: <題>（infra・reviewer の供給側の上限）`、選択肢の先頭に `rereview`（「cooldown が明けてから判定だけやり直す
  （実装 run を起こさない）」）、本文の頭で判定が出ていないことと、rereview の後の reviewer run は cooldown が明けるまで起きないことを言う。
- A3 いつ推すか・待ちの時刻: failed になった時点から `rereview` を推し、時刻では変えない。rereview の後の reviewer run は routing が
  cooldown 中の account・source を選ばずに待たせ（延期は `max_requeues` に数えない）、「待ってから判定」は Celeris が行う。待ちの時刻は
  受信箱に写さない（正本は account の台帳と routing の source cooldown）。推すのは rereview でつながる未判定の review が 1 回目のときだけ。
- A4 照合: `triage_match::MatchInput.recommended` を足し、failed の件で推奨が `rereview` なら review_rework でなく `task_scope` の候補を出す。

## 変更

commit（件名。基準は `git merge-base HEAD main`）:

- `reviewer-supply-limit repro: requeue limit で failed になった件の分類・題・選択肢・推奨と、推奨が rereview の件の CoS の照合を確かめる試験（直す前は 3 件落ちる）`
- `reviewer-supply-limit fix: reviewer の供給側の上限で failed になった件を infra に分け、受信箱で cooldown の明けを待つ rereview を 1 回目だけ推し、推奨が rereview の件の照合を task_scope の候補にする`
- `reviewer-supply-limit fix: cargo fmt`
- `reviewer-supply-limit record: ADR の付記・architecture map・進捗`
- `reviewer-supply-limit record: 提出時の HEAD の検査の結果を進捗に書く`

変えた所:

- `crates/task-ops/src/derive.rs`: D1 の走査を `unjudged_review_chain`（条件を引数で受ける private 関数）に出し、
  `reviewer_not_judged_reviews` はそれを `reviewer infra failure ×` の条件で呼ぶ（挙動は同じ。既存の試験がそのまま通る）。
  `reviewer_supply_limited_reviews` を足した。`REQUEUE_LIMIT_MARKER` を pub にし、`classify_task_failure` の `review_fail` の枝は 2 つの数の和で
  infra を決める。
- `crates/task-dispatch/src/review_decision.rs`: `reviewer_failure` の `limit_message` を `REQUEUE_LIMIT_MARKER` で書く（文は同じ）。
- `crates/task-ops/src/inbox.rs`: `AttentionItem::Failed.reviewer_supply_limited`（serde・schemars の skip）。`failed_attention` を
  `pub(crate)` にし、欄を埋める。
- `crates/task-ops/src/human_inbox/failed.rs`: 推奨・rereview の可否・件の id を `FailedFacts` にまとめ、A2 の題・本文・選択肢を足した。
  `failed_item_recommendation`（daemon の照合が failed の件の今の推奨を読む口。受信箱の件と同じ `failed_attention` と規則）を足した。
- `crates/task-ops/src/triage_match.rs`: `MatchInput.recommended` と A4 の枝。
- `crates/task-dispatch/src/cos_context.rs`（`with_triage_match`）: failed の件だけ `failed_item_recommendation` で推奨を読んで渡す。
- `crates/task-api/src/cos/inbox.rs`（`reserved`）: 派生の件の `recommended` を渡す。
- 試験: 下の「試験」。`crates/task-api/tests/cos_delivery_suite_a/{cos_chat_triage_scenarios,cos_job_wait_extend}.rs` は `MatchInput` の欄を
  足しただけ（確かめる内容は同じ）。
- 文書: ADR の付記 A1〜A4、`docs/architecture-map.md` の受信箱の行。
- 変えていないもの: dispatcher の判定（`on_review_finished`・延期・上限・`max_requeues`）、routing、D1〜D5 の挙動、`config/skills/`、
  `policy_version`、API の型の形（`docs/api/v1`・`web/api/generated`）、web、worker protocol。

## 挙動の前後

| 場面 | 前 | 後 |
|---|---|---|
| reviewer の供給側の上限（verdict `requeue limit (N) reached: reviewer(…): …`）で failed（1 回目） | 分類 work、題 `失敗: <題>（work）`、選択肢 `retry, reopen, cancel`、推奨なし | 分類 infra、題 `失敗: <題>（infra・reviewer の供給側の上限）`、選択肢 `rereview`（cooldown が明けてから判定だけやり直す）`, retry, reopen, cancel`、推奨 `rereview`、本文の頭に A2 の 2 文 |
| 同じ件を rereview した後にまた供給側の上限で failed | 同上（work・推奨なし） | infra・同じ選択肢・推奨なし、本文の頭に「rereview の後も reviewer が判定できなかった（2 回続いた）。…」 |
| 供給側の上限で failed、rereview できない task（support task など） | work・推奨なし | infra・選択肢 `retry, reopen, cancel`・推奨なし |
| `view` の `TaskDetail.failure.class`・`tree::child_failure`・planner に渡す子の失敗の文 | work | infra（木の子は ADR-0079 D9 の作り直しの対象になる。D1 の件と同じ効き方） |
| CoS に渡す照合: reviewer infra failure ×N の件（推奨 `rereview`。D2） | `review_rework の候補`（basis が 422 で断る） | `task_scope の候補` |
| CoS に渡す照合: 供給側の上限の件（1 回目、推奨 `rereview`） | `review_rework の候補` | `task_scope の候補` |
| CoS に渡す照合: 2 回目以降の未判定の件（推奨なし） | `review_rework の候補` | 同じ（未解決 1） |
| reviewer が判定した不合格（work）の件 | work・`失敗: <題>（work）`・`retry, reopen, cancel`・推奨なし・照合 `review_rework の候補` | 同じ |
| reviewer infra failure ×N の件（D1・D2） | infra・推奨 `rereview`（1 回目） | 同じ（題・本文・選択肢・推奨。照合だけが上の行のとおり変わる） |
| worker の requeue limit（`WorkerFinished` の outcome に `requeue limit (`） | infra・推奨 `retry` | 同じ |

効き方の補足:

- 分類と推奨は読むたびに events から作る（DB に持たない）ので、昇格の前に failed になった件にも遡って効く（受信箱は 24 時間以内の件）。
- 通知（bad_news・受信箱の件の通知）は分類も推奨も見ないので変わらない。CoS 不在の退避の packet は推奨を写すので `rereview` と出る。
- CoS の escalate の検査（`reserved_options`）: 推奨が `rereview` になる件は、CoS が `rereview` を人に残す選択肢に挙げずに人へ回すと
  422（`cos_answer_unreserved_recommendation`）で断られ、`task_scope` で `rereview` を答えることになる（D1 の件と同じ）。

## 試験（守る不変条件と、既存の試験で検出できなかった理由）

不変条件: reviewer が成果物を判定していない failed（供給側の上限）は work と出ない。推す rereview は同じ worker の出力につき 1 回。
推奨が rereview の件で CoS の照合が review_rework を出さない。reviewer が判定した不合格の件は今までどおり。既存の試験は供給側の上限の
verdict の頭と延期の数（`review.rs` の `reviewer_requeue_limit_fails_reviewer_criteria`）だけを見て分類・受信箱を見ず、照合の試験
（`triage_match_tests.rs`）は本文だけで決まる規則しか見ていなかったので検出できなかった。偽の adapter は実時間の sleep を使わない。

1. (a) `crates/task-dispatch/src/dispatcher/tests/reviewer_not_judged.rs` の `reviewer_not_judged_supply_limit_recommends_one_rereview`:
   `max_requeues = 2` で reviewer run 3 本が `Throttled` で failed（attempts 1）になると、分類 infra（理由 `requeue limit (2) reached: reviewer(…`）、
   題 `失敗: t（infra・reviewer の供給側の上限）`、選択肢 `rereview, retry, reopen, cancel`（先頭の label は「cooldown が明けてから…」）、
   推奨 `rereview`、本文の頭、照合 `task_scope の候補`。`comment::rereview` の後にまた上限に達すると worker run は 1 本のまま、推奨なし、
   本文の頭が「rereview の後も…（2 回続いた）。…」。
2. (b) 同じ file の `reviewer_not_judged_rereview_item_matches_task_scope_not_review_rework`: reviewer infra failure ×2 で failed（推奨
   `rereview`、本文に `reviewer(`）の件の daemon の照合（`cos_context::with_triage_match`）が `task_scope の候補`。
3. (c) 同じ file の `reviewer_not_judged_judged_rejection_keeps_work_and_no_recommendation` に照合の確かめを足した: reviewer が判定した不合格の
   件は `review_rework の候補`。直す前も後も通る。
4. `crates/task-ops/src/derive/tests.rs` の `classify_task_failure_marks_a_review_the_reviewer_supply_limit_stopped_as_infra`（供給側の上限だけ
   なら infra、決定的な不合格と混ざれば work、判定した不合格は work）と `reviewer_supply_limited_reviews_counts_unjudged_rereviews`（rereview で
   つながる数、最後が infra なら 0 で D1 の数は供給側の上限で止まる、判定した review で数え直す）。
5. `crates/task-ops/src/human_inbox/tests.rs` の `human_inbox_failed_supply_limit_recommends_rereview_after_the_cooldown`（A2 の表の 3 行）。
   既存の D2 の試験（`human_inbox_failed_recommends_rereview_once_when_the_reviewer_could_not_judge`・`human_inbox_failed_recommends_retry_only_for_infra`）
   は欄を足しただけで内容は同じ。
6. `crates/task-ops/src/triage_match_tests.rs` の `triage_match_failed_rereview_item_is_task_scope_not_review_rework`（推奨 `rereview` の 2 種の本文で
   `task_scope の候補`、推奨なし・`retry` の件は `review_rework の候補`）。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

main は base から進んでいなかった（`git log HEAD..main` が空）ので、取り込みは無い。次の結果は commit
`reviewer-supply-limit record: ADR の付記・architecture map・進捗` の HEAD で実行した。その後の commit はこの節の追記だけ。

- `bash scripts/dev/test-affected.sh` → exit 0（1340 秒。対象 celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・
  task-dispatch・task-ops・task-worker と web の型検査（tsc -b）・unit。nextest 7450 passed・33 skipped、web の vitest 108 files・777 tests
  passed、repo-health verdict=pass・new 0・worsened 0、repo_health_gate all checks passed）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
  `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → ok。
- `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)` → verdict=pass・new 0・worsened 0。
- 直す前に落ちること（commit `reviewer-supply-limit repro: …` の内容に作業ツリーを戻して実行）:
  `cargo nextest run -p task-ops -p task-dispatch --no-fail-fast -E 'test(reviewer_not_judged) | test(classify_task_failure)'` → 11 件中 3 件 FAIL:
  `classify_task_failure_marks_a_review_the_reviewer_supply_limit_stopped_as_infra`（`left: (Work, "requeue limit (3) reached: …")`、`right: (Infra, …)`）、
  `reviewer_not_judged_supply_limit_recommends_one_rereview`（`left: Work`、`right: Infra`）、
  `reviewer_not_judged_rereview_item_matches_task_scope_not_review_rework`（`left: Some("review_rework の候補")`、`right: Some("task_scope の候補")`）。
  対照（c）の `reviewer_not_judged_judged_rejection_keeps_work_and_no_recommendation` を含む残り 8 件は pass。fix の後は全部 pass。
  `reviewer_supply_limited_reviews_counts_unjudged_rereviews`・`human_inbox_failed_supply_limit_recommends_rereview_after_the_cooldown`・
  `triage_match_failed_rereview_item_is_task_scope_not_review_rework` は新しい関数・欄を使うので、直す前の commit では build できない（fix の commit で足した）。
- `docs/api/v1`・`web/api/generated`・`config/skills/`・`docs/protocol` に差分は無い（`git diff --stat $(git merge-base HEAD main) HEAD` に出ない）。

## 本番への移行

config・DB・systemd の書き換えは無い。分類・推奨・照合は読むたびに events から作る。運用者が読むだけで確かめる手順:

1. reviewer の供給側の上限の verdict がある task を探す（2026-12-15 に本番 DB を読みだけで見たときは 0 件。延期
   `reviewer run requeued:` は 2026-12-10 などにあるが、上限には達していない）:
   `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT task_id, seq, ts, substr(json_extract(json,'\$.reason'),1,100) FROM events WHERE json_extract(json,'\$.type')='review_verdict' AND json_extract(json,'\$.reason') LIKE 'requeue limit (%' ORDER BY id DESC LIMIT 5;"`
2. その task が failed のまま 24 時間以内なら、web の受信箱（または `GET /api/v1/inbox/items`）の failed の件の題が
   `失敗: <題>（infra・reviewer の供給側の上限）`、選択肢の先頭が「cooldown が明けてから判定だけやり直す（実装 run を起こさない）」、推奨が
   `rereview`。`GET /api/v1/tasks/<id>` の `failure.class` は `infra`。
3. CoS がその件（と reviewer infra failure ×N の件）を一次対応した結果を CoS の受信箱の行で読む。`state` が `answered` で、`reason` が
   `task_scope` の rereview の答えであること（`review_rework` を試して断られた跡が無いこと）:
   `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT id, state, substr(reason,1,120), updated_at FROM cos_inbox_items WHERE source_kind='failed' AND source_key LIKE 'failed-<task id>-%' ORDER BY created_at DESC LIMIT 3;"`
   CoS が照合の行をどう読んだかは skill の文（提案 1）に依るので、skill の task が入るまでは escalate になることもある（未確認）。
4. CoS が `rereview` を答えたら、その task の events に `transitioned`（`rereview`）があり、reviewer でない `worker_started` が増えていない。
   reviewer run の `worker_started` は account・source の cooldown が明けた後に出る:
   `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT seq, ts, json_extract(json,'\$.type'), json_extract(json,'\$.reason'), json_extract(json,'\$.role') FROM events WHERE task_id='<task id>' AND json_extract(json,'\$.type') IN ('transitioned','worker_started') ORDER BY seq DESC LIMIT 10;"`
   cooldown は `GET /api/v1/llm/accounts` の各 account の cooldown で読む。
5. reviewer が判定した不合格の件は今までどおり `失敗: <題>（work）`・推奨なし・照合 `review_rework の候補`。

## 未解決

1. 2 回目以降の未判定の件（推奨なし）は、照合が今までどおり本文から `review_rework の候補` を出す。CoS がそれで reopen を答えると basis が
   422 で断る（今までと同じ）。照合が推奨しか見ないためで、この件を外すには照合に「reviewer が判定していない」ことを渡す要がある（提案 2）。
2. 供給側の上限に達する原因が起動の失敗（本番の延期の例 `failed to spawn worker: No such file or directory`）のとき、cooldown は
   `fallback_cooldown_secs`・`source_error_cooldown` で、rereview しても同じ上限に当たりうる。1 回目だけ推す規則で止まるが、本文の
   「cooldown が明けるまで」の文はこの原因では意味が薄い。原因の別の見せ方は決めていない。
3. 実 LLM の CoS が `task_scope の候補` の行を読んで rereview を答えるかは、本番で次の件が出たときに確かめる（未確認）。

## 提案

- 提案 1（後続の task〈提案 4〉向けの CoS の skill §3 の文の案。この task では skill と `policy_version` を変えていない）:
  `config/skills/cos-inbox-triage/SKILL.md` §3 の answer の箇条（または (e) の注記の後）に次を足す。
  「failed の件で推奨が `rereview`（reviewer が判定できなかった。題が `（infra）`・`（infra・reviewer の resume の拒否が N 回続いた）`・
  `（infra・reviewer の供給側の上限）`）なら、照合の行は `task_scope の候補` になる。`task_scope` で `rereview` を答える（refs に
  `{"kind":"adr","id":"agent-docs/adr/2026-12-15-reviewer-not-judged-failure.md"}` と `{"kind":"task","id":"<task id>"}`）。`review_rework`（reopen）
  は使わない（reviewer が判定していないので差し戻しが無く、basis が 422 で断る）。題が `（infra・reviewer の供給側の上限）` の件も、cooldown
  の明けを待たずにすぐ `rereview` を答えてよい（rereview の後の reviewer run は、account・source の cooldown が明けるまで Celeris の routing
  が起こさない。待つ時刻を note に書かない）。推奨の無い未判定の件（本文の頭が「rereview の後も reviewer が判定できなかった」）は答えず、
  `operator` へ escalate する（reviewer の基盤か account・source の状態の確かめが要る。供給側の上限の件は `GET /api/v1/llm/accounts` の
  各 account の `excluded_reason`・cooldown を reason に書く）。」
  理由: 今の skill は rereview にも供給側の上限にも触れていない。CoS は照合の行と escalate の 422 から推奨に辿り着くことになる。
- 提案 2: 照合（`MatchInput`）に「reviewer が判定していない failed」（D1・A1 の数）を渡し、推奨の無い 2 回目以降の未判定の件でも
  review_rework の候補を出さない（未解決 1）。照合の入力が推奨より広がるので、別の task で決める。
- 提案 3: 供給側の上限の原因が起動の失敗のとき（未解決 2）は、本文で cooldown でなく adapter・binary の確かめを促す。原因の区別は
  `ProviderOutcome` の分類（`Exhausted` と spawn の失敗）を verdict に残すところから要る。
