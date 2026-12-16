---
title: reviewer infra failure の後に worker run を起こさない（attempts が残る間〈提案 5〉と木の子〈提案 1〉を判定のやり直しにそろえる）
tasks: [01M9XHZM5SNRHHR5EEKJDF533M]
status: done
updated: 2026-12-16
---
# reviewer infra failure の後に worker run を起こさない（attempts が残る間〈提案 5〉と木の子〈提案 1〉を判定のやり直しにそろえる）

完了日: 2026-12-15

## 結論
- 設計は新しい ADR [2026-12-15-reviewer-not-judged-no-worker-rerun](../adr/2026-12-15-reviewer-not-judged-no-worker-rerun.md)（D1〜D5）に書いた。
  ADR 2026-12-15-reviewer-not-judged-failure は別の task が直しているので参照だけにし、変えていない。
- 項目 1（提案 5）: 不合格の verdict がすべて `reviewer infra failure ×` で、task を rereview できる（execute・reviewer 条件・support でない）なら、
  新しい `Trigger::ReviewNotJudged` で attempts が残っていても `reviewing → failed`（attempts + 1、reason は `review_fail` のまま）。worker run は起こさない。
  failed からの rereview は今までどおり attempts を 1 戻すので、差し引きでは消費しない（D2）。新しい上限・設定は足さず、上限に当たった形は
  既存の failed の件・推奨なし・bad_news で見せる（D3）。
- 項目 2（提案 1）: 木の子が reviewer に判定されずに failed になったら、新しい子を作らず同じ子を 1 回 rereview する。rereview の後も判定されなければ、
  作り直さずに unit を `blocked(infra)` にし障害通知を 1 件出す（D4）。`MAX_CHILD_INFRA_RETRIES = 1` は値を変えず、rereview はそれに数えない
  （作り直しは worker の出力の作り直し、rereview は判定だけのやり直しで、原因も費用も違うため。理由の詳細は ADR D4）。
- 変えていないもの: reviewer が判定した不合格（work）の扱い、not-judged ADR の D1〜D5、resume-rejected-visible ADR の D1〜D4、ADR-0118 D4（ADR D5）。

## 変更（基準は `git merge-base HEAD main`。main の最新を取り込んだ上に並ぶ 4 commit）
- `reviewer-not-judged-no-worker-rerun adr: reviewer が判定できなかった review の後に worker run を起こさない設計（attempts が残る間は failed と rereview、木の子は同じ子の rereview 1 回）を決める`
- `reviewer-not-judged-no-worker-rerun repro: attempts が残る task の reviewer infra failure ×N の後に worker run が起き、木の子が新しい子に作り直されることを確かめる試験（直す前は (a)(b)(c) の 4 件が落ちる。対照 1 件は通る）`
  — `crates/task-dispatch/src/dispatcher/tests/reviewer_not_judged_rerun.rs`（新しい API を使わないので、この commit で compile できる）。
- `reviewer-not-judged-no-worker-rerun fix: reviewer に判定されなかっただけの不合格は attempts が残っても failed（ReviewNotJudged、rereview で attempts を戻す）にし、木の子は作り直さず同じ子を 1 回 rereview してからは blocked(infra) にする。replay と試行の履歴も failed からの rereview で 1 戻す`
  - `task_core::transition`: `Trigger::ReviewNotJudged`（reviewing からだけ。attempts + 1、reason `review_fail`）。`ReviewFail` と合わせて関数 `review_failed` に
    まとめた（`transition` の行は減った）。
  - `task_ops::derive::reviewer_not_judged`（1 つの review の不合格がすべて印か。`reviewer_not_judged_reviews` も同じ関数を使う）。
  - `task_ops::comment::rereviewable_kind` を `pub` にし、kind が execute であることを足した（`Trigger::Rereview` は execute だけを受ける）。
  - `task_dispatch::review_decision::review_fail_trigger`（純粋関数）。`on_review_finished` の不合格の枝はその結果で遷移する（行数は同じ）。
  - `task_dispatch::tree_child_infra`（新しい top-level module。`dispatcher` を使わない）: D4 の rereview・`blocked(infra)` と、D9 の作り直しを
    `tree_units.rs` から移した。`Dispatcher::handle_child_infra_failure` は `settle` を呼ぶだけ（dispatcher の module の行数を減らした）。
  - `task_ops::replay`: failed からの rereview で attempts を 1 戻す。`task_core::retry_policy::attempt_history`: failed からの rereview はその failed を
    作った記録を外す。
  - `WorkUnitBlockedReason::Infra` の注釈に D4 の入り方を足し、`docs/api/v1/api-v1.schema.json` を再生成（説明文だけ）。
  - `docs/architecture-map.md`: 木の子の行に `tree_child_infra.rs` と ADR D4、review の判断の行に `review_fail_trigger` と試験。
  - 試験: `review_fail_trigger` の表を `dispatcher/tests/reviewer_not_judged.rs` に、`transition/tests.rs`・`retry_policy/tests.rs`・`replay/tests.rs` に 1 件ずつ。
- `reviewer-not-judged-no-worker-rerun record: 進捗と提出時の HEAD の検査の結果を書く`
- `reviewer-not-judged-no-worker-rerun fix: web/api/generated/schema.json を再生成する（WorkUnitBlockedReason::Infra の説明文の変更が release gate の web e2e の parity-x で stale と判定された）`
  （下の「release gate の差し戻し（2026-12-16）」）
- `reviewer-not-judged-no-worker-rerun record: release gate の差し戻しの原因・直し・提出時の HEAD の検査を進捗に書く`

## release gate の差し戻し（2026-12-16）
- 症状: この task の 4 commit を含む main の release 準備（`scripts/selfdeploy/release.sh`）が web e2e の段 `web-pnpm-e2e` で落ちた。
  落ちたのは `e2e/parity/gateway.spec.ts` の `parity-x: 型の再生成差分ゼロ・server/client 境界` の 1 件（308 passed・8 skipped・1 failed）。
  `node scripts/gen-types.mjs --check` が `gen-types: stale …/web/api/generated/schema.json` を出した。それより前の段（cargo-test・clippy・
  cargo-build・web の typecheck・unit）は exit 0。
- 原因: fix の commit で `WorkUnitBlockedReason::Infra` の注釈を変え `docs/api/v1/api-v1.schema.json` を再生成したが、その写しの
  `web/api/generated/schema.json` を `node web/scripts/gen-types.mjs` で作り直さなかった。変わったのは説明文だけなので `types.ts` は同じで、
  `test-affected.sh` の web の型検査（tsc -b）と unit 試験では検出できない。写しの一致を見るのは e2e の parity-x だけで、e2e は release gate だけで走る。
- 直し: `node web/scripts/gen-types.mjs` で再生成した（差分は schema.json の説明文 1 行。`types.ts` は変わらない）。code の変更は無い。
- 確かめたこと（提出時の HEAD で実行）: `node web/scripts/gen-types.mjs --check` → exit 0、`node web/scripts/check-boundaries.mjs` → exit 0
  （parity-x が実行する 2 command。e2e は走らせていない）。
- 再発の防ぎ: 下の提案 5（`test-affected.sh` の web の段に `gen-types.mjs --check` を足す）。

## 振る舞いの前後

| 場合 | 前 | 後 |
|---|---|---|
| attempts が残る execute の task で、reviewer infra failure ×N（不合格は印だけ） | `reviewing → ready`（attempts + 1）、次の tick が worker run を起こし、reviewer run をまた上限 + 1 本。障害が続けば attempts を使い切るまで繰り返す | `reviewing → failed`（attempts + 1、reason `review_fail`）。worker run なし。分類 infra、受信箱 `失敗: <題>（infra）`・推奨 `rereview` |
| 上の後に rereview（人・CoS） | （前は failed にならないので無い） | attempts − 1 で reviewing、reviewer run だけ。合格なら done（worker run は 1 本のまま） |
| rereview の後も判定されない（上限） | （attempts を使い切ってから failed・推奨なし） | failed（attempts は rereview の前と同じ値）・推奨なし・本文の頭「rereview の後も reviewer が判定できなかった（2 回続いた）。…」。dispatcher は動かさない |
| 判定した不合格・command check などと印が混ざる | `ReviewFail` | 同じ（`ReviewFail`。attempts が残れば worker からやり直す） |
| rereview できない task（plan・approval・review の kind、support task、reviewer 条件なし） | `ReviewFail` | 同じ |
| 木の子が判定されずに failed（子の数 1） | D9: 作り直しの回数が残れば新しい子（attempt + 1）を worker から、無ければ `blocked(infra)` | 同じ子を `rereview`。unit は `running`、`child_task_id` も同じ、`child_infra_retry` は出ない |
| 木の子が rereview の後も判定されない（子の数 2 以上） | （上の D9 の経路） | 作り直さずに unit `blocked(infra)`（`child_infra_failed`）、障害通知 1 件（`tree-infra:<unit>:<子>`、本文「…reviewer に判定されずに終わりました（rereview の後も N 回続いた。worker から作り直さない）…」） |
| 木の子の attempts が残るときの判定されない review | 子の中で worker run をやり直す | 子は failed になり、上の 2 行の扱い |
| 木の子のその他の基盤の失敗（harness・lease・準備・requeue の上限） | D9 | 同じ（D9） |
| failed からの rereview の後の `replay --check` の attempts | DB と 1 ずれる（既存の不一致） | ずれない |
| lane の試行の履歴（`attempt_history`） | 判定されていない review を ReviewFailed に数える | failed からの rereview でその記録を外す |
| execute でない task の `can_rereview` | true になりえた（選択肢に出ても遷移は 409） | false |
| 後続（`depends_on`） | attempts が残る間は触れない | failed で `DependencyFailed`（cancelled）、rereview で `DependencyReopened` により戻る（既存の経路） |

本番の DB（`mode=ro`、2026-12-15）では、`reviewer infra failure ×` の verdict で終わった review は 7 回で、そのうち 6 回（5 task:
01M4D3XKDZEKDCBR0ZE78KD078・01M530Y2P44GZ4P78W7YEFM6J7・01M6N7XY9W412TA8G2WV0726Z0・01M9TKRZ53Q50CC1CQ03FV1N1Q・01M9W8GCN4PY4JAHVB6ENSGPQA）が
`reviewing → ready`（worker からやり直し）、1 回が failed だった。後の版では前の 6 回が failed・推奨 `rereview` になる。

## 試験（提出時の HEAD で実行）
- `cargo nextest run -p task-dispatch reviewer_not_judged` → 8 passed（`reviewer_not_judged_rerun.rs` の 5 件、`reviewer_not_judged.rs` の表 1 件と既存の 2 件）。
  - (a) `reviewer_not_judged_rerun_task_with_attempts_left_fails_without_a_worker_run`: `max_retries = 2`・`max_reviewer_retries = 2` で reviewer run 3 本が
    infra failure → failed（attempts 1）・worker run 1・最後の遷移 `reviewing → failed`（`review_fail`）・infra・推奨 `rereview`。rereview で attempts 0、
    合格して done（attempts 0、worker run 1、reviewer run 4）、replay の不一致なし。
  - (c) `reviewer_not_judged_rerun_task_stops_after_the_rereview_also_fails`: rereview の後も判定されず failed（attempts 1）・worker run 1・reviewer run 6・
    推奨なし・選択肢 `rereview, retry, reopen, cancel`・本文の頭・replay の不一致なし。
  - 対照 `reviewer_not_judged_rerun_judged_rejection_still_reruns_the_worker`: 判定した不合格は `Ready:review_fail` → `Failed:review_fail`、worker run 2、work。
  - (b) `reviewer_not_judged_rerun_tree_child_is_rereviewed_not_recreated`: 子は 1 つ、worker run 1、子の遷移の最後が `Failed:review_fail`・`Reviewing:rereview`・
    `Done:review_pass`、unit の理由は `child_created`・`child_done`、障害通知なし、replay の不一致なし。
  - (c) `reviewer_not_judged_rerun_tree_child_blocks_after_the_rereview_also_fails`: 子は 1 つ（failed）、worker run 1、reviewer run 6、unit `blocked(infra)`・
    理由 `child_created`・`child_infra_failed`、root は ready、障害通知 1 件（`TaskFailed`、本文に「reviewer に判定されずに終わりました」と `Child c`）、決定の要求なし。
  - `reviewer_not_judged_review_fail_trigger_table`（`reviewer_not_judged.rs`）: `review_fail_trigger` の 6 行。
  - 偽の adapter は実時間の sleep を使わない。tick の間の待ちは `#[tokio::test(start_paused = true)]` の仮想の時計。
- 直す前に落ちること（repro の commit の HEAD を一時の worktree で開いて実行）: `cargo nextest run -p task-dispatch reviewer_not_judged_rerun --no-fail-fast`
  → 5 件中 4 件 FAIL・対照 1 件 pass。
  - (a) `reviewer_not_judged_rerun_task_with_attempts_left_fails_without_a_worker_run`: worker run が `left: 2`・`right: 1`。
  - (b) `reviewer_not_judged_rerun_tree_child_is_rereviewed_not_recreated`: 子が `left: 2`・`right: 1`（attempt 1 の failed の後に attempt 2 の子が作られる）。
  - (c) `…_task_stops_after_the_rereview_also_fails`: `left: (Failed, 3)`・`right: (Failed, 1)`。`…_tree_child_blocks_after_the_rereview_also_fails`: 子が 2 つ。
  - fix の commit では 5 件とも pass。確かめ直す手順: repro の commit を `git worktree add --detach <一時の場所> <repro の commit>` で開き、上の command を実行する。

## 証拠（提出時の HEAD で実行。基準は `git merge-base HEAD main`。最後の main の取り込みの後）
（この節は 2026-12-15 の提出時の結果。release gate の差し戻しへの直しの後の結果は末尾の「差し戻しの後の検査」。）
- `bash scripts/dev/test-affected.sh` → exit 0。対象は task-core とその逆依存の crate（celeris・celeris-campaign・celeris-credentiald・celeris-mcp・
  celeris-script・celerisctl・e2e・llm-proxy・routing-eval・task-api・task-core・task-dispatch・task-ops・task-worker など）と web の型検査（tsc -b）・unit・
  ts-verify。nextest 9264 passed・35 skipped、web の vitest 108 files・777 tests passed、test-ts-verify 20 passed、doc test 失敗なし、
  repo-health verdict=pass（new 0・worsened 0）、repo_health_gate all checks passed。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → ok。
- `cargo nextest run -p task-dispatch reviewer_not_judged` → 8 passed。

## 本番への移行

config・DB・systemd の変更は無い。新しい event の種類・API の欄・migration も無い（`Trigger` は保存しない。`Transitioned.reason` は今までどおり
`review_fail`）。昇格の後、次に reviewer infra failure ×N で終わった review から効く。昇格の前に ready に戻って worker run を待っている task はそのまま走る。
運用者が読むだけで確かめる手順（DB は `mode=ro` で開く）:

1. 昇格の後に reviewer infra failure ×N で終わった review の直前の遷移が `reviewing → failed` になっている（前は `reviewing → ready`）:
   `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT v.task_id, v.seq, v.ts, (SELECT json_extract(t.json,'\$.from')||'->'||json_extract(t.json,'\$.to')||':'||json_extract(t.json,'\$.reason') FROM events t WHERE t.task_id=v.task_id AND t.seq<v.seq AND json_extract(t.json,'\$.type')='transitioned' ORDER BY t.seq DESC LIMIT 1) FROM events v WHERE json_extract(v.json,'\$.type')='review_verdict' AND json_extract(v.json,'\$.reason') LIKE 'reviewer infra failure ×%' AND v.ts >= '<昇格の時刻 RFC3339>' ORDER BY v.id;"`
   （execute でない task・support task・判定した不合格が混ざる review は今までどおり `reviewing->ready` でよい。）
2. その task で、failed の後に reviewer でない `worker_started` が増えていない（`role` が null の行が failed の遷移の seq より後に無い。rereview の後の
   reviewer run は `role` を持つ）:
   `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT seq, json_extract(json,'\$.type'), json_extract(json,'\$.reason'), json_extract(json,'\$.role') FROM events WHERE task_id='<task id>' AND json_extract(json,'\$.type') IN ('transitioned','worker_started') ORDER BY seq DESC LIMIT 12;"`
3. web の受信箱（または `GET /api/v1/inbox/items`）の failed の件が `失敗: <題>（infra）`・選択肢の先頭が rereview・推奨 `rereview`。rereview の後も判定
   されなければ推奨なしで、本文の頭が「rereview の後も reviewer が判定できなかった（2 回続いた）。…」。
4. 木の子: reviewer に判定されなかった子の unit に `child_infra_retry` が出ず、子の events に `rereview` の遷移と「同じ子の判定だけをやり直します」の
   `worker_progress` がある。止まった unit の障害通知の本文は「reviewer に判定されずに終わりました」:
   `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT task_id, seq, json_extract(json,'\$.key'), json_extract(json,'\$.reason') FROM events WHERE json_extract(json,'\$.type')='work_unit_transitioned' AND json_extract(json,'\$.reason') IN ('child_infra_retry','child_infra_failed') AND ts >= '<昇格の時刻 RFC3339>' ORDER BY id;"`
   `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT kind, key, substr(body,1,160) FROM notifications WHERE key LIKE 'tree-infra:%' ORDER BY rowid DESC LIMIT 5;"`
5. 昇格した release の `celerisctl replay --check` で、failed から rereview された task の `attempts` の差（`stored = replayed - 1`）が出なくなる
   （前の版の既存の不一致。読みだけ）。

## CoS の受信箱への効き方
- 推奨 `rereview` の failed の件が、attempts の残る task でも出る（前は attempts を使い切った task だけ）。件の題・選択肢・本文・推奨の作り方は
  not-judged ADR の D1〜D5 のまま（`human_inbox/failed.rs` を変えていない）。CoS は同 ADR の効き方のとおり `task_scope` で `rereview` を答える。
  rereview の後も判定されなければ推奨なしで人に回る（CoS が推奨を答えても rereview と reviewer infra failure ×N を繰り返さない）。
- 照合（`triage_match`）: review_rework の候補と basis（`reviewer(` で始まる verdict だけを差し戻しと読む）は変えていない。reviewer infra failure の
  件に review_rework の候補が出て basis が 422 で断るのは今までと同じ（not-judged の進捗の提案 3。下の提案 3）。件の数は増える（前は ready に戻って
  受信箱に出なかった review が failed の件になる）ので、提案 3 の効きが大きくなる。
- 木の子の D4 の rereview は自動で、受信箱にも CoS にも件を出さない。止まったときは今までどおり障害通知（`TaskFailed`）1 件。
- 報告: failed は原因を問わず bad_news（`reports.rs`。今までと同じ）なので、attempts の残る task の判定されない review も bad_news に出る。

## 親 branch（項目 5 の親）との衝突の見込み
- 対象: `celeris/01M985CY47M9DDTT43VJNZPJYG` と `celeris/01M9WPT84ZFPJFX1ZACGX82HNN`（main に無い。どちらも `tree_units.rs`・`review_verdict.rs`・
  `run_settlement` を変える）。`git merge-tree --write-tree` で、main と各 branch、この branch の HEAD と各 branch の衝突を比べた（作業ツリーは変えない）。
  - 衝突する file の集合は同じ（どちらも main との衝突の 19 file。この branch が足す file は無い）。
  - 衝突の hunk が増えるのは `docs/architecture-map.md` の 1 か所だけ: この branch が直した「木の子task の gate…」の行（62 行目）の隣の行
    「委譲/承認の子task 作成」を親 branch が変える。両方の行を残せばよい（機械的）。
  - `tree_units.rs`（hunk 4 → 4）・`review_verdict.rs`（0）・`derive.rs`・`replay.rs`・`lib.rs`（0）は増えない。合わせた結果に
    `tree_child_infra::settle` と `review_fail_trigger` の呼び出しが残る。
  - 意味の衝突: 親 branch が足す `Trigger::ReviewFail` は 1 か所（子待ちの親の計画の再確認の失敗）で、reviewer infra failure の経路ではない。
    この branch の `review_fail_trigger` を通す必要は無い。

## 未解決
- `blocked(infra)` の unit を人がやり直す入口（API・画面）が無い（ADR-0079 D9 からの既存の欠け）。D4 で止まった子は、人が子を rereview
  （`POST /api/v1/tasks/<子>/comments` の rereview）しても unit は `blocked` のまま残る。下の提案 2。
- reviewer の延期の間に待ちが無い（`max_reviewer_retries` の数だけ続けて起こす）。障害が数分続くと 2 ×（上限 + 1）本を短い間に使い切る。下の提案 3。

## 提案
- 提案 1: 案件の controller の分類をそろえる。`project_snapshot` の `failure_class` は最後の遷移の reason（`review_fail`）で `review_failed` と読み、
  controller は spec_gap として replan に向かう。reviewer に判定されなかった root の failed は `derive::classify_task_failure` の infra に合わせ、
  rereview を待つ（replan しない）とよい。
- 提案 2: `blocked(infra)` の unit を人がやり直す入口（unit の再試行の API と画面）を作る。子を rereview・reopen したときに unit を `running` に戻す
  照合（`reconcile_tree_units` が子の今の状態を写す）も要る。
- 提案 3: reviewer の infra failure の延期の間に待ち（backoff）を入れる。同じ障害が続く間の reviewer run を減らし、rereview の 1 回が障害の
  明けた後に当たる見込みを上げる。
- 提案 4（not-judged の進捗の提案 3 と同じ）: `triage_match` の failed の件で、推奨が `rereview` の件には review_rework の候補を出さず `task_scope` にする。
  この task で件の数が増えるので優先を上げたい。
- 提案 5: `scripts/dev/test-affected.sh` の web の段（web/・docs/api/ の変更で走る）に `node web/scripts/gen-types.mjs --check` を足す。
  今は `web/api/generated/schema.json` の説明文だけのずれを release gate の e2e（parity-x）でしか検出できず、release の準備 1 回（約 40 分）を使って
  差し戻しになる（この task の 2026-12-16 の実例）。
- 提案 6（final review の advisory）: 木の子の rereview（`tree_child_infra` の `rereview_child`）は `store.apply_transition_with_events` を直接呼び、
  人・CoS の rereview の操作 `task_ops::comment::rereview_via` を通らない。今は条件も遷移も同じで不具合は無いが、rereview の操作に手順が増えたときに
  自動の経路だけが取りこぼす。`rereview_via` に `OpWrites` で `worker_progress` を渡す形にそろえるとよい。
- 提案 7（final review の advisory）: ADR-0021 の委譲の子は、attempts が残っていても判定されないと failed になるので、親の `Trigger::ChildFailed`
  （親の worker run か人への質問）が子の rereview を待たずに走りうる。attempts を使い切った子では前の ADR でも同じ経路を通る。本番 DB では
  delegated の event の最後が 2026-11-10、child_failed の遷移の最後が 2026-09-19（reviewer の読み）。委譲の子の failed が推奨 rereview のときは
  `ChildFailed` を待たせるかを決める。

## 差し戻しの後の検査（提出時の HEAD で実行。基準は `git merge-base HEAD main`）
- 基準の main はこの task の 4 commit を含む。最後の同期で main の offtick-switch-unify の 2 commit（fix・record）を rebase で取り込み、以下はその後の HEAD で実行した。
- `bash scripts/dev/test-affected.sh` → exit 0（約 3 分 40 秒）。対象は web の型検査（tsc -b）と unit（理由: web/ の変更）。vitest 108 files・777 tests passed、
  `node --test server/*.test.mjs` 110 pass・0 fail。Rust の crate は対象外（変えた file は `web/api/generated/schema.json` と進捗だけ）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check` → exit 0。
- `node web/scripts/gen-types.mjs --check` → exit 0、`node web/scripts/check-boundaries.mjs` → exit 0（release gate で落ちた parity-x の 2 command）。
- `sh scripts/dev/progress-index.sh --check` → 結果は報告に書く（この file を含む commit の後に実行）。
