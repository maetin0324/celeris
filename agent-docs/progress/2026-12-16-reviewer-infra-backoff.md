---
title: reviewer の基盤の失敗で延期した review に待ち（backoff）を入れる
tasks: [01M9Y6XH2V5QV6AJ92FM85MH0C]
status: done
updated: 2026-12-16
---
# reviewer の基盤の失敗で延期した review に待ち（backoff）を入れる

完了日: 2026-12-16

task 01M9XHZM5SNRHHR5EEKJDF533M（ADR 2026-12-15-reviewer-not-judged-no-worker-rerun）の進捗の提案 3 を実装した。

## 結論
- reviewer run が自身の基盤の都合で落ちて延期した review は、n 回目の延期の後 `min(60 秒 × 2^(n-1), 600 秒)` だけ待ってから始める（既定の上限 3 回で
  60・120・240 秒）。上限の数え方（`max_reviewer_retries`）と上限に達したときの不合格の文は変えていない。
- 待ちは保存しない。review の入口（`spawn_review`）が per-task の review lock を取った後に、最後の `Transitioned` より後の延期の数と、最後の延期の
  event の `ts` から毎回求める。daemon の入れ替え・再起動の後も同じ時刻まで起きず、2 つの daemon が重なっても 1 本だけ起きる。
- 待つ間、task は `reviewing` のまま。`waits` に `{kind: "backoff", cause: "reviewer_infra", until}` が出て、画面は「reviewer の基盤の失敗の後の
  再試行待ち（次は <時刻>）」。`task_unscheduled`・`StallDetected` は出ない。
- 設計は ADR [2026-12-16-reviewer-infra-backoff](../adr/2026-12-16-reviewer-infra-backoff.md)（D1〜D7）。A の提案 1・2・4 には触れていない。

## 直す前の再現（repro の commit の HEAD で実行）
- `cargo nextest run -p task-dispatch -E 'test(/reviewer_backoff/)' --no-fail-fast` → 7 件中 6 件が FAIL、供給側の対照 1 件
  （`reviewer_backoff_does_not_apply_to_supply_failures`）は pass。
  - `…_grows_to_the_cap_and_keeps_the_retry_limit`: 待ちの 1 秒前に reviewer run が増えた（`left: 6`・`right: 1`）。
  - `…_survives_a_daemon_replacement`: 入れ替えの後すぐ起きた（`left: 4`・`right: 1`）。
  - `…_is_not_skipped_while_two_daemons_overlap`: `assertion failed: old.supervisor.is_reviewing`（新しい側が待たずに起こした）。
  - `…_is_visible_and_raises_no_stall`: 待たずに上限まで進み `Failed`（`right: Reviewing`）。
  - `…_restarts_at_once_after_a_human_rereview_or_reopen`: rereview の後の延期の後もすぐ起きた（`left: 2`・`right: 1`）。
  - `…_keeps_waiting_when_the_target_advances`: 対象が進んだ後すぐ起きた（`left: 4`・`right: 1`）。
- fix の commit では 7 件とも pass（下の試験）。確かめ直す手順: repro の commit を `git worktree add --detach <一時の場所> <repro の commit>` で開き、
  上の command を実行する。

## 決めたこと（ADR の要点）
- D1: 長さは `task_ops::derive::retry_backoff`（worker の再試行と同じ関数）。`[review] reviewer_backoff_base_secs`（既定 60）・
  `reviewer_backoff_max_secs`（既定 600）。base 0 と max < base は読み込みエラー。reload の次の tick から効く。
- D2: 回数は上限と同じ数え方（`task_ops::derive::reviewer_infra_deferrals`。`consecutive_reviewer_infra_failures` はこれを使う）、起点は最後の延期の
  event の `ts`。判定は lock の後。
- D3: 待つ間は review 全体（対象の同期・check・reviewer run）を始めない。token 予算の判定は待ちより前。待ちの見送りは ADR-0130 D5 の救済に数えない。
- D4: `TaskWait::Backoff { cause: ReviewerInfra }`（`BackoffCause` に値を 1 つ追加）。
- D5: 供給側の失敗は変えない（cooldown が待ちを持つ）。D6: 設計 review には入れない（本番の記録で実害なし）。
- D7: 人・CoS の rereview・reopen・コメント、木の子の自動の rereview はすぐ始め回数も 0 から。対象が進んでも残りを待つ。stale の判定は待ちを作らない。

## 変更（基準は `git merge-base HEAD main`）
- `reviewer-infra-backoff adr: reviewer の基盤の失敗で延期した review の待ちの長さ・起点・対象・人の操作と対象の更新の扱いを決める`
- `reviewer-infra-backoff repro: 基盤の失敗で延期した review が待たずに次の reviewer run を起こすことを確かめる試験（直す前は 7 件中 6 件が落ちる。供給側の対照 1 件は通る）`
- `reviewer-infra-backoff fix: reviewer の基盤の失敗で延期した review は、延期の event の時刻と連続数から導いた待ち（60 秒から倍々、上限 600 秒）が明けてから始める。待つ間は理由と次の時刻を waits に出す`
  - `task_dispatch::reviewer_backoff`（新しい module）: `ReviewerBackoff { base, max }`・`from_secs`・`wait`（events から `TaskWait` を返す）。
  - `ExecutionCoordination`: `awaiting_human: HashSet` を理由つきの `review_holds: HashMap<TaskId, TaskWait>` に広げた（field と method の数は同じ。
    `set_awaiting_human`・`retain_awaiting_human`・`awaiting_human()` は `hold_review`・`begin_review_round`・`review_holds()` に置き換えて消した）。
    巡回の始めに期限つきの待ちは消え、人の承認待ちだけが残る。`is_idle` は人の承認待ちだけを idle とみなす（今までどおり）。
  - `spawn_review`: lock の後の読み直しの直後（token 予算の判定の後、再同期の上限の判定の前）に待ちの判定。人の承認待ちの記録も `hold_review` で書く。
  - `DispatchConfig.reviewer_backoff`、`celeris` の `[review]` 2 欄と検証、`task_core::BackoffCause::ReviewerInfra`、
    `task_ops::derive::reviewer_infra_deferrals`。
  - API: `docs/api/v1/api-v1.schema.json`・`web/api/generated/{schema.json,types.ts}` を再生成（`BackoffCause` に `reviewer_infra`）、
    `docs/api/v1/api.md` に改訂と §3.20 の説明。web の待ちの理由の文（`web/features/tasks/wait-reason.tsx`）。
  - 文書: `docs/architecture-map.md`（planner/reviewer の行・実行の調整の状態の行）、ADR-0054 D2 に付記 1 つ。
  - 行数の上限（`size.responsibility-growth`・source-size）に合わせ、`spawn_review` の reviewing の確かめを `filter` にまとめ、`DispatchConfig` の
    `max_reviewer_retries` の説明を 2 行にし、dagbench の `ClusterJobWaitLimits` を import した。
- `reviewer-infra-backoff record: 進捗と提出時の HEAD の検査の結果を書く`

## 試験
- `crates/task-dispatch/src/dispatcher/tests/reviewer_backoff.rs`（7 件。時計は `test_hooks.now` を延期の event の `ts` から進める）: 1 秒前は起きず
  明けた時刻に 1 本、60・120・200・200・200 秒（上限 200 に設定）で止まる、延期 5 回で `reviewer infra failure ×5: …` の文が今までと同じ、入れ替え・
  重なり、`waits` の `backoff`/`reviewer_infra`/`until` と `task_unscheduled`・`StallDetected` が無いこと、rereview・reopen の後はすぐ、対象が進んでも
  残りを待ち明けた review は今の main に同期、供給側は対象外。
- `crates/task-dispatch/src/execution_coordination.rs` の `review_holds_are_not_skipped_reviews_and_only_the_human_gate_outlives_a_round`、
  `crates/task-ops/src/derive/tests.rs` の `reviewer_infra_deferrals_start_from_the_last_deferral_after_the_last_transition`、
  `crates/celeris/src/config/tests.rs` の `reviewer_backoff_defaults_apply_and_a_zero_base_is_rejected`、`web/features/tasks/wait-reason.test.ts`。
- 既存の試験（`review.rs`・`reviewer_not_judged*.rs` など）は `DispatchConfig` を `ReviewerBackoff::from_secs(0, 0)`（待ちなし）で作り、延期の数と結果を
  今までどおり見る。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）
- `bash scripts/dev/test-affected.sh` → exit 0。nextest 9304 passed / 35 skipped（celeris・celeris-campaign・task-api・task-core・task-dispatch・
  task-ops・task-worker など 14 crate）、doc test ok、web の tsc -b ok・vitest 109 files / 783 tests passed、test-ts-verify ok、repo-health pass。
  実行は main の最後の取り込みの前（取り込んだ main の差分は他 task の進捗 file 1 つだけで、コードの差分は無い）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（取り込みの後に再実行）。
- `cargo fmt --all -- --check` → exit 0（取り込みの後に再実行）。
- `bash scripts/dev/check-health.sh --base "$(git merge-base HEAD main)"` → `verdict=pass`（fail_grade 0、new 0、worsened 0）。
- `node web/scripts/gen-types.mjs --check` → exit 0（差分なし）。`node web/scripts/check-boundaries.mjs` → exit 0。
- `python3 scripts/dev/check-architecture-map.py` → OK。`sh scripts/dev/check-doc-links.sh` → ok。`sh scripts/dev/progress-index.sh --check` → 下の記録。

## 本番への移行
- config: 変更なし。`[review] reviewer_backoff_base_secs`・`reviewer_backoff_max_secs` は書かなければ 60・600 秒。書くなら base ≥ 1・max ≥ base
  （それ以外は daemon が読み込みエラーで起きない）。
- DB・migration・systemd: 変更なし。新しい event の種類も無い。API は `waits[].cause` に値 `reviewer_infra` が 1 つ増える（追加）。
- 昇格の時点で延期の後の reviewing がある task は、最後の延期の event の `ts` から数えた待ちになる（昇格の前に延期して 60 秒以上たっていれば、
  すぐ起きる）。
- 昇格の後の確かめ（人が実行）:
  1. `sqlite3 'file:<本番 DB>?mode=ro' "SELECT task_id, seq, ts FROM events WHERE json LIKE '%reviewer run infra failure: %' ORDER BY id DESC LIMIT 5"`
     で直近の延期を見る。
  2. 延期のあった task の `GET /api/v1/tasks/{id}` の `waits` に `{"kind":"backoff","cause":"reviewer_infra","until":…}` が出て、`until` が延期の `ts`
     + 60 秒（2 回目は + 120 秒）であること。画面の task 詳細に「reviewer の基盤の失敗の後の再試行待ち（次は …）」が出ること。
  3. 次の `WorkerStarted`（role reviewer）の時刻が `until` より後であること。待つ間に受信箱に `task_unscheduled` が無いこと。

## 未解決
- 実機（本番の daemon）での待ちの確かめは未実施（この run は本番に触れない）。上の手順で人が確かめる。
- test-affected は main の最後の取り込み（他 task の進捗 file 1 つ）の前の HEAD で実行した。取り込みの後はコードが同じなので再実行していない。

## 提案
- 木の子の自動の rereview（ADR 2026-12-15-reviewer-not-judged-no-worker-rerun D4）は 1 本目がすぐ起きる。障害が続く例が出たら、自動の rereview の
  1 本目にも待ちを置くかを決める。
- 設計 review（`design_review_hold`）で基盤の失敗の連続が上限に達する例が出たら、run の終わり方を分ける規則と合わせて同じ待ちを入れるかを決める。
- 待ちの間に「今すぐ始める」操作が要ると分かったら（`max` を大きくした場合など）、rereview の受け付けを広げる案を検討する。
