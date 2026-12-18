---
title: objective-decision-loop objective-ledger review-due — 定期の見直しの入力の節「再評価の来た保留」
tasks: [01MA0AD5A8CJNY7HST91Y91X4N]
status: done
updated: 2026-12-17
---
# objective-ledger / review-due

完了日: 2026-12-17。[ADR 2026-12-16-objective-decision-loop](../../../adr/2026-12-16-objective-decision-loop.md) 付記 A5 の経路 (3) を作った。`cos_review` の cron が統括 CoS の裏 thread に積む入力に、節「再評価の来た保留」が出る。

## 実装前 brief
1. 根本原因: `due_reevaluations` は判定だけで、呼ぶのは受信箱の件の照合だけだった。root が完了せず受信箱の件も無い間は、期限や違う指紋の失敗が来た保留が CoS に届かない。
2. 責務 owner: 材料の読み・判定・行の文は `task_ops::objective_ledger`、入力の組み立ては `dispatcher/cos_chat/review.rs` の `review_text`。
3. 既存の再利用先: `due_reevaluations`・`evidence_scopes`・`fingerprint_of`・`reevaluation_line`・`list_for_project`・`SqliteStore::latest_event_ts`・`event_rows_for`・`list_page`、`review.rs` の `cut`・`wait_line`・`push_list`。
4. 選択肢: (a) `last_reviewed` の後の当たりだけを出す。(b) 判断の記録だけで扱い済みを決める。(b) を採った。(a) だと、見直しの run が記録せずに落ちたとき材料が消える。
5. 新しい状態・分岐・fallback・port: 状態・fallback は無し。port は `review_due_lines(store, now)` と、`review_text` の引数 `now`。分岐は「指紋か証拠を待つ保留が無い案件では失敗の event を読まない」。wake・cron の種類は足していない。
6. 撤去対象: `review.rs` の `cut`・`wait_line`・`push_list`・`REVIEW_LIST_MAX`（`task_ops::cos_review` へ移した）。
7. 不変条件: 当たった保留は、同じ鍵の新しい判断が記録されるまで見直しのたびに出る。当たっていない保留・close 済みの目的は出ない。同じ store と `now` なら入力は同じ文。dispatcher は LLM を呼ばない。確かめる試験は下の表。

## 変更
- `objective-ledger review-due repro: …（8 件が落ちる）` — 試験と、空を返す stub。
- `objective-ledger review-due fix: …` — `objective_ledger/review_due.rs` の本体、`review.rs` の節と指示文、`task_ops::cos_review`。試験の期待値も 3 か所直した（節の見出しの切り方、失敗の署名の形、2 回目の run の終わりの待ち方）。

| 受け入れ条件 | 実装 | 試験（接頭辞 `decision_loop_objective_review_`） |
|---|---|---|
| 0 節と置き場所 | `review_due_lines`。`review.rs` は呼んで `push_list` に渡すだけ | `input_lists_the_due_holds`、`lists_the_due_deadline_and_the_new_failure`、`leaves_out_what_is_not_due`、`reads_the_failures_of_the_tree_and_the_retries`、`lists_a_hold_waiting_for_the_same_failure` |
| 1 扱い済み | 判断の記録だけから決まる。前回の見直しの時刻を引数に持たない | `repeats_until_a_newer_decision`（adopt・reject・新しい hold）、`survives_a_run_that_recorded_nothing`（cron の tick と落ちる run） |
| 2 指示文 | `COS_REVIEW_INSTRUCTION` に 1 文 | `instruction_asks_for_a_decision_not_a_question` |

## repro と fix の出力
- repro の commit: `cargo nextest run --no-fail-fast -p task-ops -p task-dispatch -E 'test(decision_loop_objective_review_) | test(cron_cos_review)'` → exit 100、`15 tests run: 7 passed, 8 failed`。落ちた 8 件は `decision_loop_objective_review_` の全部（節が無い、行が空）。通った 7 件は既存の見直しの試験。
- fix の commit: 範囲を `test(decision_loop_objective_) | test(cron_cos_review)` に広げて → exit 0、`29 tests run: 29 passed`。
- 期待値を直した後の試験を stub に当て直してはいない。stub には節の見出しが無く、直した 3 件は `due_section` の `no section` で落ちる作りのまま。

## 証拠（fix の commit で実行。この記録の commit は文書だけを足す。基準は `$CELERIS_WU_BASE`）
- `bash scripts/dev/test-affected.sh` → exit 0（`7504 tests run: 7504 passed (24 slow), 33 skipped`、web の型検査と unit 試験も通過）。repo health は `verdict=pass`、`fail_grade=0 new=1 worsened=0`、`size.responsibility-growth` は pass。`new=1` は fail 級ではなく、中身は調べていない。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- 計画の範囲 check → 範囲の外の path は無い。

## 未解決事項
- cron job の `template.objective` が空でないと `COS_REVIEW_INSTRUCTION` は使われず、指示の 1 文が届かない（節は出る）。本番の job の値は未確認。
- 証拠の材料は task の失敗だけ。repo health の新しい指摘は、triage の候補（付記 A5 (2)）だけが届ける。
- 1 つの節に出るのは 20 件まで。21 件目からは「ほか N 件」と数だけ出て、前の件が記録されると出る。
- `docs/architecture-map.md` に `task_ops::cos_review` の行を足していない（この WU の範囲の外）。

## 提案
なし
