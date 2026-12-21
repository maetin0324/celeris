---
title: goal-loop 親 branch の main への取り込み（衝突 31 file の解消・main との同期の 11 file・migration 0130）
tasks: [01MA32SNPG6BW6YZTMZJK27365]
status: done
updated: 2026-12-21
---
# goal-loop 親 branch の main への取り込み（衝突 31 file の解消・main との同期の 11 file・migration 0130）

完了日: 2026-12-18（merge・衝突の解消・main との同期・migration の付け直し・merge 後の直し・検査・記録まで。main への取り込みは人の承認を待つ）

## 結論
- 親 branch `celeris/01M9297Q5X48W0KRTP7Q02MFMS` の ui-path の統合 commit を、main 起点のこの task の branch に `git merge --no-ff` で取り込んだ。
  衝突した 31 file は両側の意図を残して解いた。片側を捨てた所は 17 file で、理由はどれも「他方の側が同じ仕組みを置き換えた」
  「同じ値・同じ入出力の二重定義」「両側の同じ直しの別の書き方」のどれか（「片側を捨てた所と理由」の節）。
- その後に main が進んだ（決定ループの task の統合。migration 0129_objective_decisions・policy_version "15"・cos-operator の skill の version 14）ので、
  件名「integrate wu/gate-record (phase gate-record)」の main をこの branch に `git merge --no-ff` で取り込み、衝突した 11 file を両側の意図を残して解いた
  （「main との同期」の節）。
- 親の migration（`project_wakes` の kind に `evaluation_recorded`）は 0128 → 0129 → 0130 と 2 度付け直し、今は `0130_project_wake_evaluation_recorded.sql`。
  版 129 は main の `0129_objective_decisions.sql`。`SCHEMA_VERSION` は 130。試験は schema 129→130 と 128→130（「migration の付け直し」の節）。
- merge では解けたが build・試験で落ちた所を、WU merge-build・migration-test・list-fixture-fix・crate-test-fix・sync-migration・sync-test-fix で直した
  （「merge 後の直し」の節と「WU ごとの証拠」）。
- 検査: 提出時の HEAD で `cargo fmt --all -- --check` と `cargo clippy --workspace --all-targets -- -D warnings` が exit 0。
  全体の `bash scripts/dev/test-affected.sh` は WU sync-test-fix の 3 回目と段 sync の統合の検査で exit 0
  （統合の検査で `cargo nextest run --workspace` 9717 passed、37 skipped）。
- 本番への移行: 今の本番は release 9e2d0094f616・schema 128・config の `[cos.triage] policy_version` "14"。release d995aeb45c1c は単独では昇格しない。
  この branch を含む release の昇格で 0129_objective_decisions と 0130_project_wake_evaluation_recorded が当たり、schema は 128→130 になる。昇格した直後に、運用者が本番の config に
  `policy_version = "15"` と `[project_controller.budget]` の 3 欄を書いて reload する。前の release に戻すには `scripts/selfdeploy/rollback.sh --restore-db` が要り、
  昇格の後の DB の変更は失われる。code の既定の policy_version は main の "15" で、この branch は変えない（「本番への移行」の節）。
- 人がやること: 計画の承認の unit approve-main（子 task）で、run の成果物 `merge-review.md`（WU migration-steps の版）と
  `git diff main...celeris/01MA32SNPG6BW6YZTMZJK27365` を見て、main への取り込みを承認する。前の 3 回の承認（承認 task 01MA3NH3Y3FG・01MA5J286RBE・01MAB1XDN0QD）は
  古い本番への移行の手順を含む版に出たもので、この版の承認は approve-main で人が出す。承認の後の release・verify・promote と本番の config の書き換えは人と運用者が行う。

## 何を取り込んだか
- 取り込み先: この task の branch（main 起点）。親 branch `celeris/01M9297Q5X48W0KRTP7Q02MFMS` には push・rebase・commit していない。
- 取り込んだ親の commit: 件名「Merge branch 'celeris/01M985CY4Z8ZDXJVP7RJZXHNBE' (WU ui-path) into celeris/01M9297Q5X48W0KRTP7Q02MFMS」
  （2026-12-17T21:58:30Z、ui-path の統合）。これより後の親の commit（soak の子の統合など）は入れていない。
- 方法: `git merge --no-ff <上の commit>`。main と親の共通祖先は 2026-12-07 の main の commit（`git merge-base main celeris/01M9297Q5X48W0KRTP7Q02MFMS`）。
- 衝突: 31 file（content 29、add/add 2: `scripts/dev/long-horizon-pilot/pilot_route.py`・`test_pilot_route.py`）。
  各 file は base（共通祖先）・main 側・親側の 3 つを diff3 で比べて解いた。
- main との同期: 件名「integrate wu/gate-record (phase gate-record)」の main を `git merge --no-ff` で取り込んだ（WU main-sync。衝突 11 file）。
  提出時の `git merge-base HEAD main` はこの main の commit で、`git rev-list --count HEAD..main` は 0（この branch は main の先頭を含む）。

## 衝突した 31 file の解消

表は、merge commit の 2 つの親（main 側の先頭と取り込んだ親の commit）に `git merge-tree --write-tree --name-only` を当てた衝突の一覧
（content 29、add/add 2）と WU record で照合し、31 行すべてが一致した（足りない行は無かった）。
表の migration の番号（2・7・8 の「129」）は、この最初の merge の時点の値。main との同期で親の migration は 0130 になり、
2・7・8 の file は同期でもう一度変わった（「main との同期」の節の 5・8 と「migration の付け直し」の節）。

| # | file | main 側の意図 | 親側の意図 | 解消 | 片側を捨てた所と理由 |
|---|---|---|---|---|---|
| 1 | `agent-docs/adr/2026-11-18-rejected-worker-decisions-reach-human.md` | 付記 2026-12-09（答えを待っている決定の出し直し。worker-decision-reask D4） | 付記 2026-12-11（pivot-fix4: 文書の検査で返す承認の要求） | 両方の付記を日付順に残した | なし |
| 2 | `crates/campaign/src/ops_r1_trace.rs` | schema 128（`work_units.last_checkpoint_run_id` の削除）の注記 | schema 128（`project_wakes` の `evaluation_recorded`）の注記 | main の 128 の文を残し、親の文を 129（migration 0129）に直して足した。`SUPPORTED_SCHEMA_VERSIONS` に 129 を足した | なし |
| 3 | `crates/celeris-credentiald/tests/injection_ipc.rs` | 上限超えの拒否の 2 つの順の試験（`over_limit_call_*` の 2 本）と生の client（`send_with_sink`・`read_reply_code`・`offer_and_read_code`） | close が先の順の試験（`concurrent_first_request_denial_is_read_when_the_send_fails`）と生の client（`offer`・`read_reply`・`offer_and_read_reply`） | 試験は 3 本とも残した。生の client は親の `offer`・`read_reply` の 1 組にし、main の 2 本の試験をそれで書き直した | main の `send_with_sink`・`read_reply_code`・`offer_and_read_code` を消した。親の関数と入出力が同じで、二重実装になる（変更の規約 2）。既存の試験の呼び出しは親の側で `offer_and_read_reply` に移っていた |
| 4 | `crates/task-core/src/chat/run_store.rs` | `PURGED_PREFIX` を store の定数 `CHAT_EVENTS_PURGED_PREFIX` から import（chat gc の書き込みロックの batch 化） | `COS_RECOVER_KEY_PREFIX`・`thread_project_paused_tx`・`queued_message_is_human_tx`（pivot-fix5 D2: 停止中の案件の CoS の入力を止める） | main の import と親の追加を両方残した | 親の `const PURGED_PREFIX` の 1 行を捨てた。main の import と同じ値で、定数を 2 か所に置かないため |
| 5 | `crates/task-core/src/decision.rs` | `prepare_worker_decisions` に `waiting` を足し、出し直しを `waits` に入れる。`holds_self`・`wait_notes` | 入口を `prepare_worker_decisions_verified`（`RequestCheck` の検査、`returned`・`rewritten`）にし、`progress_lines`・`returned_outcome`・`returned_reasons` を足した | 本番の入口は `prepare_worker_decisions_verified` の 1 つで、main の `waiting` と親の `check` の両方を引数に取る。両側のメソッド・関数を残した。試験専用の `prepare_worker_decisions`（cfg(test)）は `waiting` を取る。出し直しの比較は、親の pivot-fix7 D1 に合わせて正規の問いの文で比べる | なし |
| 6 | `crates/task-core/src/decision/tests.rs` | `worker_redeclared_waiting_decision_waits`・`pending_line_lists_key_question_options_and_recommendation` | `returned_reason_next_run_reads_back_every_returned_reason` | 両方の試験を残した | なし（親の試験の `prepare_worker_decisions_verified` の呼び出しへの `waiting` の追加は WU merge-build） |
| 7 | `crates/task-core/src/migration_registry.rs` | 128 = `0128_drop_work_unit_last_checkpoint_run_id.sql` | 128 = `0128_project_wake_evaluation_recorded.sql` | main の 128 を残し、親の行を 129・`0129_project_wake_evaluation_recorded.sql` にした | なし |
| 8 | `crates/task-core/src/store/roadmap_tests.rs` | 0112 の fixture に `last_checkpoint_run_id` を戻す行と 128 の削除 | 128 の削除 | main の行に 129 の削除を足し、`SCHEMA_VERSION` の期待値を 129 にした | なし |
| 9 | `crates/task-core/src/strategy/tests.rs` | clippy の type_complexity の直し（型の別名 `Edit`） | 同じ直し（別名 `Mutation`） | main の `Edit` を採った | 親の別名 `Mutation` を捨てた。同じ型の別名で、file の中で他に使われていない |
| 10 | `crates/task-core/src/strategy/tests/review.rs` | 同上（`Edit`） | 同上（`Mutation`） | main の `Edit` を採った | 9 と同じ |
| 11 | `crates/task-dispatch/src/dispatcher.rs` | `mod wu_base` を `crate::wu_prepare` に移した（wu-finish-offtick）。`WorkerDecisions` から `held_rows` を消した（止めは書き込みの transaction の中） | `WorkerDecisions` を `tree_units.rs` に移した。`previous_check_failure_lines` の cfg(test) import を消した（pivot-fix8 の `previous_run` へ） | `use crate::wu_prepare::{…}` を残し、`WorkerDecisions` は親の移動先の宣言を使う（main の欄の変更はそこに当てた。16） | main の struct の宣言の位置を捨てた（中身は 16 に移した）。cfg(test) import は親の削除を採った（関数が無くなった） |
| 12 | `crates/task-dispatch/src/dispatcher/clock.rs` | module の説明に git の待ち方の切替・repair の git の上限の読み口を足した | `now` が feature `test-clock` でも有効と足した | 両方の説明を 1 つの文にした | なし |
| 13 | `crates/task-dispatch/src/dispatcher/review_spawn.rs` | `pre_review_sync` の import。status の検査を `filter(reviewing)` に移した | `fresh_reviewer_run_required`・`critic_subjects_in` の import。`halted_by_pause` の検査（pivot-fix4 D5） | import を和にし、main の status の検査の位置のまま、disk critical の条件に `halted_by_pause` を足した | なし |
| 14 | `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs` | `parse` を `parse_borrowed::<1>` に置き換え | 同じ置き換えを `parse_borrowed::<2>` で | main の `<1>` を採った | 親の `<2>` を捨てた。base の `parse` と同じ版 1 で、この書式の文字列は版 1 と 2 で同じ意味 |
| 15 | `crates/task-dispatch/src/dispatcher/tests/mod.rs` | `replay_nonwu_runs`・`replay_parallel_wu_runs`・`replay_repair_rows` | `parent_review_wait` | 両方の module を残した | なし |
| 16 | `crates/task-dispatch/src/dispatcher/tree_units.rs` | `use task_ops::decision::hold::*`。`waiting_keys` を渡す。`wait_notes` の進行の行。`self_hold`・`count` に `waits` を数える | `strategy_approval_check` の import、`WorkerDecisions` の宣言（`returned` 付き）、`prepare_worker_decisions_verified` に `verify` を渡す、`progress_lines` | struct は親の位置に置き、main の `held_rows` の削除と欄の説明を当て、親の `returned` を足した。呼び出しは `waiting` と `verify` の両方を渡す。進行の行は `progress_lines` の後に `wait_notes` | なし |
| 17 | `crates/task-dispatch/src/dispatcher/work_units.rs` | `units` を先に読む。`pending_decisions` を渡す | `work_unit_prompt_context` から `run_id` と `previous_check_failures` を消した（`previous_run` へ） | main の `units` の読みと `pending_decisions` を残し、親の `run_id`・`previous_check_failures` の削除を採った | main の `previous_check_failures` の欄を捨てた。親が同じ情報を `PreviousRunContext.check_failures` に移した（24） |
| 18 | `crates/task-dispatch/src/dispatcher/worker_finish.rs` | `repair_git` を消し（repair の完了の git を tick の外へ）、試験の hook `AFTER_RUN_END_HOLD_READ` を足した。初期化から `held_rows` を消した | `atomic_decisions` を足した。`WorkerDecisions` の初期化を `Default` の形にした | 親の `atomic_decisions` と main の hook を残し、`repair_git` は main のとおり消した。初期化は親の形（`held_rows` は無い） | 親の側に残っていた `repair_git` を捨てた。main で呼び出しが無くなり、親の新しい code も使わない |
| 19 | `crates/task-dispatch/src/execution_coordination.rs` | `awaiting_human` を理由つきの `review_holds` に広げた（reviewer-infra-backoff）。`repair_finish.holds_task` | `awaiting_children` を消した（子待ちは events から導く。review-children-wait-from-events） | `review_holds` と `repair_finish` を残し、`awaiting_children` を消した。構造の試験の field の一覧も同じにした | main の `awaiting_children` を捨てた（親が仕組みを events に置き換えた）。親の `awaiting_human` を捨てた（main が `review_holds` に置き換えた） |
| 20 | `crates/task-dispatch/src/lib.rs` | `pre_review_sync` | `previous_run` | 両方の module を残した | なし |
| 21 | `crates/task-dispatch/src/run_settlement.rs` | re-export に `WorkUnitSettlement`・`held_form`・`run_end_forms` | re-export に `return_to_writer` | re-export を和にした | なし |
| 22 | `crates/task-worker/src/claude_code/prompt.rs` | `stale_findings` の module。`pending_decisions_section` | `previous_run` の module。`previous_run::section` が `previous_check_failures_section` を置き換えた | 両方の module を残し、答え待ちの節の後に `previous_run` の節を置いた | main 側の `previous_check_failures_section` の呼び出しを捨てた（親が `previous_run::section` に置き換えた） |
| 23 | `crates/task-worker/src/claude_code/tests.rs` | `pending_decisions` を足した | `previous_check_failures` を消した | `pending_decisions` を残し、`previous_check_failures` の削除を採った | 17・22 と同じ |
| 24 | `crates/task-worker/src/protocol.rs` | `WorkUnitPromptContext.pending_decisions` | `previous_check_failures` を `PreviousRunContext.check_failures` に移した | 両方を残した | なし |
| 25 | `docs/architecture-map.md` | 行の説明の追記（木の子 task の基盤の失敗の決着、planner/reviewer の起動・判定、健全性の review、run を起こすかの判断、review の判断、実行の調整の状態の reviewer の待ち、決定の needed_before の待ち、必須の軽量差分検査） | 行の説明の追記（委譲の子 task の子待ちの親の判定、worker 起動・完了処理、goal_grader、run の終わりの判断、実行の調整の状態から子待ちを消す、決定の要求の検証）と新しい行（試験・計測の後片付けと soak の停止） | 行ごとに変えた側を採り、両側が変えた 2 行（実行の調整の状態・決定の要求）は両方の追記を合わせた。決定の要求の行の関数名は `prepare_worker_decisions_verified` に直した | 実行の調整の状態の行の「子待ち」は親の削除を採った（19 と同じ理由） |
| 26 | `docs/protocol/worker-protocol.md` | `context.work_unit` に `pending_decisions?` | `context.work_unit` から `previous_check_failures?` を消した | `pending_decisions?` を残し、`previous_check_failures?` を消した | 17 と同じ |
| 27 | `scripts/dev/long-horizon-pilot-llm.sh` | route を出せない試行で exit 4（pilot-route-refusal） | 同じ停止を pilot_budget の ledger・seed・trial-cut と合わせて移した（route-stop-port） | 親の版を採った | main の版の 3 か所を捨てた。exit 4・残りの試行を起こさない・log の写しは親の版に含まれる |
| 28 | `scripts/dev/long-horizon-pilot/driver.py` | `RefusalWatch` を直接作り、`route_refused` で op を書いて返す | `pilot_route.watch(trial)`、`finish("route_refused")`、old arm の `in_flight` | 親の版を採った（結果は親の file と同じ） | main の 2 か所を捨てた。同じ停止を親の版が `finish` と setup の task の除外つきで行う |
| 29 | `scripts/dev/long-horizon-pilot/pilot_route.py`（add/add） | route を出せない試行の検出（新規） | 同じ file に `in_flight` の関数化・setup の task の除外・`watch` を足した版 | 親の版を採った | main の版を捨てた。親の版は main の版を元にした上位の版（main の版から消えたのは `RefusalWatch.in_flight` だけで、同じ判定が関数 `in_flight` にある） |
| 30 | `scripts/dev/long-horizon-pilot/test_pilot_route.py`（add/add） | 29 の試験 | 親の driver の形（`end=route_refused`、setup の task）に合わせた試験 | 親の版を採った | main の版を捨てた。main の driver の形（`wall_limit_hit`）の試験で、28 で親の driver を採ったため |
| 31 | `scripts/dev/test-affected.sh` | pilot の試験の並びに `test_pilot_route.py` | 並びに `test_pilot_budget.py`・`test_pilot_drain.py`・`test_pilot_route.py` | 両側の和（= 親の並び）にした。他の部分は自動の merge で両側が残る | なし |

自動の merge の結果をそのまま残したもの: `config/skills/cos-operator/` の 5 file。親側の変更（`SKILL.md` の version 9 → 13 と変更履歴 4 行、
`SOURCE.md`・`operations.md`・`project-controller.md`・`strategy-review.md` の親の pivot-fix3〜8 の手順）と、main 側の変更（`operations.md` の
操作の表の「準備の失敗を閉じる」の 1 行）の両方が残っている（WU record で `git diff main HEAD` と `git diff <取り込んだ親の commit> HEAD` を見て確かめた）。
この 5 file のうち `SKILL.md`・`SOURCE.md`・`project-controller.md` は、後の main との同期で衝突し、main の version 14 の変更と合わせた（「main との同期」の節の 2〜4）。
`crates/celeris/src/config/cos.rs` と `config/skills/cos-inbox-triage/` はどの merge でも main から変えていない（policy_version は main の値のまま。同期の後の main は "15"）。

## 片側を捨てた所と理由（表の再掲）
片側を捨てたのは表の 17 file。捨てた理由は次の 3 種類で、どの場合も捨てた側が守っていた振る舞いは残した側が持つ。

| 理由 | 表の番号と file | 捨てたもの |
|---|---|---|
| 他方の側が同じ仕組みを置き換えた（旧い側を残さない。ADR 2026-10-11-breaking-changes-by-default） | 17 `work_units.rs`・22 `claude_code/prompt.rs`・23 `claude_code/tests.rs`・26 `worker-protocol.md` | main の `previous_check_failures`（親が `PreviousRunContext.check_failures` と `previous_run::section` に置き換えた） |
| 同上 | 19 `execution_coordination.rs`・25 `architecture-map.md` | main の `awaiting_children`（親が子待ちを events から導く形に置き換えた）と、親の `awaiting_human`（main が理由つきの `review_holds` に置き換えた） |
| 同上 | 18 `worker_finish.rs` | 親に残っていた base の `repair_git` と `rollback_integration_repair`（main が時間の上限つきで `repair_finish.rs` に移し、repair の完了の git を tick の外で走らせる。`worker_finish.rs` からの呼び出しは無い） |
| 同上 | 11 `dispatcher.rs` | main の `WorkerDecisions` の宣言の位置（親が `tree_units.rs` に移した。main の欄の変更は 16 で移動先に当てた）と、main の cfg(test) の import（関数が親で無くなった） |
| 同上 | 27 `long-horizon-pilot-llm.sh`・28 `driver.py`・29 `pilot_route.py`・30 `test_pilot_route.py` | main の「route を出せない試行の停止」の版（親が同じ停止を上位の版に移した。exit 4・残りの試行を起こさない・log の写しは親の版にある） |
| 同じ値・同じ入出力の二重定義（変更の規約 2・4） | 3 `injection_ipc.rs` | main の生の client 3 関数（親の `offer`・`read_reply` と入出力が同じ。main の 2 本の試験は親の関数で書き直して残した） |
| 同上 | 4 `chat/run_store.rs` | 親の `const PURGED_PREFIX`（main の import と同じ値） |
| 両側の同じ直しの別の書き方 | 9 `strategy/tests.rs`・10 `strategy/tests/review.rs` | 親の型の別名 `Mutation`（main の `Edit` と同じ型） |
| 同上 | 14 `goal_loop_impl_e2e.rs` | 親の `parse_borrowed::<2>`（main の `<1>` と同じ意味） |

## main との同期（WU main-sync）
最初の merge の後に main が 150 commit 進んだ（決定ループの task の統合）。main は migration `0129_objective_decisions.sql` を足し、
`default_policy_version()` を "15" に、`config/skills/cos-operator/SKILL.md` を version "14" にした。この branch の 0129 と版 129 が重なったので、
件名「integrate wu/gate-record (phase gate-record)」の main を `git merge --no-ff` で取り込み（commit「main-sync: main（決定ループの統合 integrate wu/gate-record まで）を
取り込み、11 file の衝突を解き、親の migration を 0130 に付け直す」）、親の migration を 0130 に付け直した。

衝突は 11 file（content 11）。表は merge commit の 2 つの親（同期の前のこの branch の先頭と取り込んだ main）に
`git merge-tree --write-tree --name-only` を当てた一覧と WU record-sync で照合し、11 行すべてが一致した。採った側と理由は WU main-sync の result.json の summary から写した。

| # | file | 採った側 | 理由 |
|---|---|---|---|
| 1 | `agent-docs/adr/2026-11-04-project-controller.md` | 両方 | 末尾に親の付記（2026-12-06、failed の root の基盤の失敗の待ちを撤去）と main の付記（2026-12-17、I13 の改め）を日付順に並べた。どちらも追記の節で、互いに矛盾しない |
| 2 | `config/skills/cos-operator/SKILL.md` | version は main の "14"。表の行の変更は親 | main の `SOURCE.md` が「10〜13 は goal-loop の branch が使うので飛ばした」と書いて 14 を使った。親の 10〜13 の変更はその前の版として入るので、version は 14 にした。親の strategy-review の表の行の変更は自動の merge で残った |
| 3 | `config/skills/cos-operator/SOURCE.md` | 両方 | 親の version 10〜13 の 4 行（2026-12-10〜12-12）の後に main の version 14 の行（2026-12-17）を日付順に置いた |
| 4 | `config/skills/cos-operator/project-controller.md` | 両方 | 親が足した `task.create` の 422（`project_cos_task_needs_project`・`project_cos_task_unroutable`）の項目を残した。promote 等の許可の門の項目は main の書き直し（mode によらず掛かる、`root_launch_requires_human`、`standing_rule.create`）を採った。親はこの項目を変えていなかった |
| 5 | `crates/campaign/src/ops_r1_trace.rs` | 両方 | doc の 129 は main の `objective_decisions` の説明にし、親の説明を 130（migration 0130、`project_wakes` の作り直し）として後に足した。`SUPPORTED_SCHEMA_VERSIONS` に 130 を足した（この export は `project_wakes` も `objective_decisions` も読まない） |
| 6 | `crates/task-api/src/cos/goal_guard.rs` | 両方の意図 | 親の `project_of_thread`（pivot-fix3 の検査が使う）を残し、main の `target_project` を採った。main が撤去した `autonomous_project` は消した（ADR の付記 2026-12-17 の撤去。呼び出し元は残っていない） |
| 7 | `crates/task-api/tests/common/cos_ops.rs` | 両方 | 親の `run_domain_inner` が受け取る cred をそのまま使い、main の `adopt_task_into_project(env, &thread, path)` をその直後に置いた |
| 8 | `crates/task-core/src/migration_registry.rs` | 両方 | 129 = main の `0129_objective_decisions.sql`、130 = `0130_project_wake_evaluation_recorded.sql`。注記を「main の 128・129 と番号が重なったので 130 に付け直した」に直した |
| 9 | `crates/task-worker/src/preamble/tests.rs` | 両方 | 同じ位置に足された試験 2 本（親の `strategy_rewrite_prompt_decision_section_…`・main の `decision_loop_root_done_preamble_never_asks_for_next_milestone`）を両方残した |
| 10 | `docs/ops/project-controller.md` | 両方 | 案件 CoS の 422 の文は main の書き直し（promote は許可の門で通る）を採り、親の `task.create` の 422 の項目 (i)(ii) を後に残した |
| 11 | `docs/protocol/worker-protocol.md` | 両方の意図 | main が消した Phase 41（milestone_review）の段落は消し、親が直した `context.previous_run.interrupt`（merge 後の `protocol.rs` の `PreviousRunContext.interrupt` と合う）を採った |

片側を捨てた所は 6 だけ: 親は `autonomous_project` の本体を `project_of_thread` を呼ぶ形に書き直していたが、main がこの関数を撤去して
`target_project` に置き換えた（ADR 2026-12-16-objective-decision-loop D4、ADR 2026-11-04-project-controller I13 の付記）ので、親の書き直しは関数ごと捨てた。
親が切り出した `project_of_thread` は pivot-fix3 の検査が使うので残した。11 の Phase 41 の段落は base にあり親は変えていない（main の撤去を採っただけ）。

衝突しなかったが同期で直した所（同じ commit）:
- migration の付け直し（file 名・冒頭の注記・`SCHEMA_VERSION` 130。「migration の付け直し」の節）。
- ADR `2026-12-10-evaluation-record-wake.md` の決定 5（migration の番号と付け直しの経緯、`SCHEMA_VERSION` 130、試験の記述）と、
  `docs/ops/project-controller.md` の schema の節（0130、`SCHEMA_VERSION` 130）。

同期の後の直し（「WU ごとの証拠」に詳細）:
- WU main-sync の 2 回目の run: main が `create_task_linked_op` の本体を `create_task_adopted_op` に移し、親が同じ関数に pivot-fix3 D2 の検査を足していたので、
  merge の後に関数が 202 行になり repo health の `size.responsibility-growth`（関数の上限 200 行）で落ちた。案件の thread の CoS の起票の判定と D2(i) の 422 を、
  拒否の owner の `goal_guard` に新しい関数 `project_cos_create` として移した（commit「main-sync: create_task_adopted_op の案件 CoS の起票の検査（pivot-fix3 D2(i)）を
  goal_guard::project_cos_create に移し、関数を health の上限 200 行に収める」）。検査の順（D2(i) が `repository_required` より先）と reject の監査は変えていない。
- WU sync-migration: migration の試験を schema 129→130・128→130 にし、task-core の試験の「最新の版」の期待値を 130 にした。
- WU sync-test-fix: 親側の試験 `strategy_next_create_trial2_shape_is_refused_as_needs_project` の fixture に authority の許可を置いた（main の門の後の検査を見る）。

## migration の付け直し
親の migration（`project_wakes` の kind の CHECK に `evaluation_recorded` を足す。表を作り直して行を写し、index 0112・trigger 0118 を作り直す）は、
2 度付け直した。SQL の文はどちらでも変えていない（変えたのは file 名と 1 行目の注記だけ）。

| 時点 | file | 理由 |
|---|---|---|
| 親 branch | `0128_project_wake_evaluation_recorded.sql` | 親で足した番号 |
| 最初の merge（WU merge-resolve） | `0129_project_wake_evaluation_recorded.sql` | main の `0128_drop_work_unit_last_checkpoint_run_id.sql` と番号が重なった |
| main との同期（WU main-sync） | `0130_project_wake_evaluation_recorded.sql`（今の名前） | main の `0129_objective_decisions.sql`（ADR 2026-12-16-objective-decision-loop）と番号が重なった |

今の状態（提出時の HEAD）:
- `crates/task-core/migrations/` の末尾は `0128_drop_work_unit_last_checkpoint_run_id.sql`（main）・`0129_objective_decisions.sql`（main、版 129）・
  `0130_project_wake_evaluation_recorded.sql`（親、版 130）。`0128_project_wake_…`・`0129_project_wake_…` は無い。
  0130 の 1 行目は `-- Migration 130 (schema_version=130): …`。
- `migration_registry.rs`: 128・129 は main の行のまま、130 = `0130_project_wake_evaluation_recorded.sql`。
- `store/migrations.rs` の `SCHEMA_VERSION` は 130。
- `crates/campaign/src/ops_r1_trace.rs` の注記に 128・129（main）と 130（親）を書き、`SUPPORTED_SCHEMA_VERSIONS` に 130 を足した。
- ADR `2026-12-10-evaluation-record-wake.md` の決定 5 を 0130 に直し、2 度付け直した経緯を書いた。`docs/ops/project-controller.md` の schema の節も 0130・`SCHEMA_VERSION` 130。
- 同じ ADR の「本番への影響」の節も 0130・schema 130 に直した（WU adr-wording、最終 review の指摘）: promote で migration 0130 が `project_wakes` を作り直し、`SCHEMA_VERSION` が 130 未満の古い binary（schema 128・129 の release を含む）は schema 130 の DB を開けない（`SchemaTooNew`）。親の進捗 `agent-docs/progress/2026-12-07-goal-loop-real-llm.md` と同 `/eval-wake.md` の 0128 の記述は 2026-12-10 時点の記録なので書き換えない。
- 試験の「最新の版」の期待値は 130（WU sync-migration が task-core の 10 file を直した: `cluster_job/tests.rs`、`cron/store_tests.rs`、`delivery.rs` の試験、
  `credential_wait_tests.rs`、`checkpoint_window_tests.rs`、`roadmap_tests.rs`（削除する版数の一覧にも 130）、`route_records.rs`・`routing_evidence.rs` の試験、
  `routing_log_tests.rs`、`store/tests.rs`）。main の 0129 そのものの試験（`objective_decisions/tests.rs`）と migration の SQL は変えていない。

### migration の試験（今の試験は WU sync-migration）
`crates/task-core/src/store/project_wake_migration_tests.rs` に次の 2 本がある。
- `schema_129_to_130_keeps_wake_rows_index_trigger_and_objective_decisions`: 版 1..=129（main の 0129 を含む）を `apply_migration_version` で実際に当てた
  schema 129 の DB に、`project_wakes` の行 2 件（消費済み id 3・未消費 id 7）と `objective_decisions` の行 2 件を置き、`SqliteStore::open` で 0130 だけを当てる。
  確かめること（不変条件 no-data-loss）: wake の行、index `project_wakes_pending`（0112）、trigger `project_wakes_keep_max`（0118）、`objective_decisions` の行・index・
  追記専用の trigger、`idx_events_retried_from` が残る。`schema_version()` は 130 になり、版数の記録には 130 だけが足される。
- `schema_128_to_130_keeps_wake_rows_index_and_trigger`: 本番の current が schema 128 の場合の経路（1 回の起動で 0129 と 0130 が当たる）。
- 試験の変更の理由（規約 10）: 前の試験（schema 128 → 129、WU migration-test）は、main の 0129 の後に親の migration が 0130 として当たる順序を通らないので、
  付け直しの後の不具合を検出できない。2 本はその順序を本番と同じ形で通す。

経緯（前の試験）: 親 branch の試験 `migration_0128_keeps_wake_rows_and_accepts_evaluation_recorded`（schema 127 → 128）は、最新の DB の版 128 の記録を消して
「schema 127」を作っていたので、最初の merge の後は main の 0128 の記録を消してしまい本番の順序を通らなかった。WU migration-test が
「版 1..=128 を実際に当てた DB に親の migration だけを当てる」形に書き直し（このときの名前は 128 → 129）、0129 の SQL から trigger の作り直しを一時的に外すと
落ちることも確かめた（SQL は戻した）。main との同期の後、WU sync-migration がこの形のまま上の 2 本に置き換えた。

## merge 後の直し
この節は最初の merge（WU merge-resolve）の後の直し。main との同期の後の直しは「main との同期」の節と「WU ごとの証拠」の WU main-sync・sync-migration・sync-test-fix にある。
merge commit（WU merge-resolve）の後に、build・lint・試験で落ちた所を直した。31 file の表に無い file（merge で自動に解けた file と、
merge で触れていない file）も含む。merge commit から提出時の HEAD までに変えた code・script は次の 14 file で、どれも build・試験・
試験の fixture の直し。本番の code の file は `decision.rs`（lint の allow）と `claude_code/prompt.rs`（module の宣言の並び）の 2 つで、どちらも振る舞いを変えない。

| file | 31 file の表 | 直した WU | 直し |
|---|---|---|---|
| `crates/task-core/src/decision.rs` | 5 | merge-build | clippy `too_many_arguments` の allow（引数 8 個） |
| `crates/task-core/src/decision/tests.rs` | 6 | merge-build | 親の試験の呼び出しに `waiting` の空の集合を渡す |
| `crates/task-core/src/delivery.rs` | 無し | migration-test | 適用済みの版の一覧の期待値に親の migration の版を足す（main との同期の後は WU sync-migration が 130 に直した） |
| `crates/task-core/src/store/project_wake_migration_tests.rs` | 無し | migration-test | 実際に当てた DB に親の migration だけを当てる試験に書き直す（main との同期の後は WU sync-migration が schema 129→130・128→130 の 2 本に置き換えた。「migration の付け直し」の節） |
| `crates/task-dispatch/src/dispatcher/tests/hooks.rs` | 無し | merge-build | main の hook 5 つに `#[cfg(test)]`、試験の path を `super::tests::…` に |
| `crates/task-dispatch/src/dispatcher/tests/mod.rs` | 15 | merge-build | `use super::test_hooks::{…}` |
| `crates/task-dispatch/src/dispatcher/tests/target_sync.rs`・`tests/tick_git_stall_repair_finish/limits.rs`・`…/rollback.rs` | 無し | merge-build | `crate::dispatcher::test_hooks::REPAIR_GIT_NEVER_CUT` |
| `crates/task-dispatch/src/dispatcher/tests/tree_decisions/reask.rs` | 無し | merge-build | `work_unit_prompt_context` の `run_id` の引数を消す |
| `crates/task-dispatch/src/dispatcher/tests/strategy_doc_type/v2_question.rs` | 無し | crate-test-fix | `#[tokio::test]` にする |
| `crates/task-dispatch/src/dispatcher/tests/review_unlaunched_reviewer.rs` | 無し | crate-test-fix | `tick_after_repo_facts` で回す |
| `crates/task-worker/src/claude_code/prompt.rs` | 22 | merge-build | `cargo fmt` の並び |
| `scripts/dev/tests/test-affected-list.sh` | 無し | list-fixture-fix | fixture (h) に `check-no-pattern-kill.sh` を写す |

### build の誤り（WU merge-build）
merge-resolve の merge commit の上で `cargo clippy --workspace --all-targets -- -D warnings` が 3 つの compile 単位（task-core の lib と lib test、
task-dispatch の lib（feature `test-clock`）、task-dispatch の lib test）で順に落ちた。直した file と、どちらの側の API に合わせたかを下に書く。
直したのは build・lint だけで、試験の期待値は変えていない。

| file | 誤り | 直し方 | 合わせた側 |
|---|---|---|---|
| `crates/task-core/src/decision.rs` | `prepare_worker_decisions_verified` の引数が 8 個になり clippy の `too_many_arguments`（表の 5: main の `waiting` と親の `check` の両方を取る） | 関数に `#[allow(clippy::too_many_arguments)]` を付けた（`delegate.rs`・`plan.rs`・`quota.rs` などと同じ書き方）。引数はどちらも残した。他は `cargo fmt` の折り返しだけ | 両側（引数を減らすと main の出し直しの待ちか親の文書の検査のどちらかが落ちる） |
| `crates/task-core/src/decision/tests.rs` | 親の試験 `worker_approval_question_is_rewritten_and_a_reread_opens_nothing` の 3 か所の呼び出しが 7 引数（`waiting` が無い） | `waiting` に空の集合 `&BTreeSet::new()` を渡した。この試験は答え待ちを扱わず、空の集合は親の branch での振る舞いと同じ | 合わせた後の API（両側） |
| `crates/task-dispatch/src/dispatcher/tests/hooks.rs` | 親はこの file を `dispatcher.rs` の `#[cfg(any(test, feature = "test-clock"))] pub mod test_hooks` にし、feature `test-clock` で有効なのは `now` と `e2e` だけ、他は `#[cfg(test)]` とした。main が足した欄 `git_off_tick`・`repair_git_limits`、定数 `REPAIR_GIT_NEVER_CUT`、関数 `wait_for_repo_facts`・`tick_after_repo_facts` は cfg が無く（main ではこの file 全体が試験専用だった）、feature `test-clock` の build で `Duration`・`Instant` が無いと落ちた | 5 つに `#[cfg(test)]` を付けた。読み口の `clock::git_wait_here`・`clock::repair_git_limits` は main のとおり `#[cfg(test)]` の中で読むので、本番の振る舞いは変わらない。main の試験 `git_wait_here_reads_the_single_test_hook_without_a_tick` の `super::dispatcher`・`super::done_adapter` は、module の親が `tests` から `dispatcher` に変わったので `super::tests::…` にした | 親（module の置き場所と feature の規則）。main の hook の中身はそのまま |
| `crates/task-dispatch/src/dispatcher/tests/mod.rs` | main の `use hooks::{tick_after_repo_facts, wait_for_repo_facts}` の `hooks`（main の `pub(super) mod hooks`）が親の移動で無い | `use super::test_hooks::{…}` にした。`mod parent_review_wait` の並びは `cargo fmt` の並べ替え | 親（`dispatcher::test_hooks`） |
| `crates/task-dispatch/src/dispatcher/tests/target_sync.rs`・`tests/tick_git_stall_repair_finish/limits.rs`・`…/rollback.rs` | main の試験が `super::hooks::REPAIR_GIT_NEVER_CUT`・`super::super::hooks::…` を指す | `crate::dispatcher::test_hooks::REPAIR_GIT_NEVER_CUT` にした | 親（`dispatcher::test_hooks`） |
| `crates/task-dispatch/src/dispatcher/tests/tree_decisions/reask.rs` | main の試験（worker-decision-reask）が `work_unit_prompt_context(root_id, &units, &y, "run-reask")` を 4 引数で呼ぶ。親は `run_id` を消した（表の 17。前の run の情報は `previous_run` へ） | `run_id` の引数を消した | 親 |
| `crates/task-worker/src/claude_code/prompt.rs` | `cargo fmt --check` の差分（`mod previous_run` と `mod stale_findings` の並び） | `cargo fmt --all` | なし（並びだけ） |

生成物: `UPDATE_SCHEMA=1 cargo nextest run -p task-api -E 'test(committed_schema_matches_generated)'`（1 passed）と
`node web/scripts/gen-types.mjs`（exit 0）の後、`docs/api` と `web/api/generated` に差分は無かった（merge-resolve の自動の merge の結果が
生成した schema と一致していた）。task-core・task-worker の committed schema の試験 7 件も差分なしで通った。

### test-affected-list の fixture（WU list-fixture-fix）
段 merge の統合の検査 `bash scripts/dev/test-affected.sh`（基準 `git merge-base HEAD main`）が `sh scripts/dev/tests/test-affected-list.sh` の
case (h) で `FAIL: (h) selfdeploy run: ... sh: 0: cannot open scripts/dev/check-no-pattern-kill.sh: No such file` と落ちた。
検査は提出時の HEAD で実行した。

- 原因: 親側が `test-affected.sh` に足した lint の段（親の commit「goal-loop repair-runtime soak-procedure: soak を記録した PID だけで止め、
  試験の後片付けの pattern kill を lint で禁じる」。`scripts/`・`crates/`・`web/` の `*.sh`・`*.py` が変わると cwd 相対で
  `sh scripts/dev/check-no-pattern-kill.sh` を呼ぶ）と、main 側が足した case (h)（main の commit「selfdeploy-tests-auto fix: scripts/selfdeploy/tests
  の全試験を cargo の試験で起こし、test-affected が scripts/selfdeploy の変更でその binary を選ぶ」。fixture の一時 repo で
  `scripts/selfdeploy/promote.sh` を変えて `test-affected.sh` を最後まで走らせる）が、この merge で初めて出会った。fixture にその script が無い。
- 直した file: `scripts/dev/tests/test-affected-list.sh`。fixture の準備（`scripts/dev/lib/check-slot.sh`・`test-tmp-lifecycle.sh` を写す行の後）で
  本物の `scripts/dev/check-no-pattern-kill.sh` を fixture の `scripts/dev/` に写す 1 行（と注記）を足した。
- 理由: fixture は `test-affected.sh` が実行で呼ぶ script を自分で用意する（`lib/` の helper は本物を写し、`check-health.sh`・`ts-verify.sh`
  は最小版を置く）。lint は git と awk だけで動き、fixture の `scripts/` の `*.sh` に `pkill`・`killall` は無いので本物を写した。
  `test-affected.sh` の呼び方（cwd 相対）は他の段（`check-health.sh`・`ts-verify.sh`・`test-ts-verify.sh` など）と同じなので変えていない。
  両側の段（lint と case (h)）はどちらも残し、試験は消していない・弱めていない。
- 直す前の再現: HEAD の `test-affected-list.sh` を同じ worktree で流し、上と同じ case (h) の FAIL を確かめた。
- `sh scripts/dev/tests/test-affected-list.sh` → exit 0（`test-affected-list: ok`、4.4 s。case (h) を含む）。
- `sh scripts/dev/check-no-pattern-kill.sh` → exit 0（`check-no-pattern-kill: ok`）。
- `sh scripts/dev/test-check-no-pattern-kill.sh` → exit 0（`test-check-no-pattern-kill: OK`）。
- `bash scripts/dev/test-ts-verify.sh`（`test-affected.sh` が `test-affected-list.sh` の次に呼ぶ段）→ exit 0（20 passed、0 failed、2 分 7 秒）。
- 他の merge が原因の失敗: `test-affected.sh` の script の段は `test-affected-list.sh` より前で落ちておらず、後の `test-ts-verify.sh` も通った。
  scripts/dev/ の中で他に直したものは無い。cargo の試験の段は WU crate-test-fix が流す。

### crate の試験（WU crate-test-fix）
`env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh`（基準 `git merge-base HEAD main`。workspace 共通 file の変更で全 crate・web・
control-ts・ts-verify が対象）を list-fixture-fix の後の HEAD で流した。script の段・web・control-ts はすべて通り、最後の
`cargo nextest run --workspace` が 9584 件中 9582 passed、2 failed、37 skipped（857.9 s）で落ちた（exit 100）。落ちた 2 件はどちらも
親側が足した task-dispatch の試験で、main 側の repo facts の probe（main の commit「tick-git-stall offtick: implement repo probes and
record remaining fixture failures」と「phase 1: repair dispatcher fixtures and defer pending workspace recovery」）と初めて出会って落ちた。
code は変えず、試験の呼び方を main 側の試験と同じ形にした。assert は消していない・弱めていない。

| 試験 | 落ち方 | 原因 | 直し |
|---|---|---|---|
| `dispatcher::tests::strategy_doc_type::v2_question::v2_question_worker_without_recorded_document_is_returned`（親の commit「phase 1: pivot-fix6 repro-current: restore existing reproduction tests on lint-integrated base」） | `repo_facts.rs:94` で `there is no reactor running` の panic | main 側で `work_unit_checkpoint_site` → `task_workspaces_for` → `RepoFacts::base_for` が probe を `tokio::task::spawn_blocking` に起こすようになり、tokio の runtime が要る。親の試験は同期の `#[test]` だった | `#[tokio::test] async fn` にした（同じ file の他の 2 件、main 側の `tree_decisions/reask.rs` と同じ）。理由を doc comment に 1 行足した |
| `dispatcher::tests::review_unlaunched_reviewer::review_unlaunched_reviewer_lease_loss_stays_unknown`（親の commit「pivot-fix6 lint-dispatch: fix existing task-dispatch test clippy」の file） | `reclaimer.tick().unwrap().reclaimed` が 0（期待 1） | main 側で workspace の回復と回収を repo facts の probe が揃った tick に回すようになり、probe を起こしただけの最初の tick では回収しない。main 側の同じ形の試験（`cex_lease_restart.rs`）は `tick_after_repo_facts` で回す | `tick_after_repo_facts(&mut reclaimer)` にした（期待値 `reclaimed == 1` はそのまま）。理由を注記に 1 行足した |

両側の意図: main 側の「tick で git を待たない」（probe を blocking pool で起こし、揃うまで回収を待つ）はそのまま残し、親側の試験の不変条件
（文書未記録の worker の決定の要求は returned になる、lease を失った run は費用不明のまま `usd_unknown_runs` 1）もそのまま検査している。

## 検査の結果

### 提出時の HEAD（WU migration-steps。基準は `$CELERIS_WU_BASE`。migration-steps は文書だけを変えた）
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（1 分 46 秒。出る警告は vendor の `deno_core` の `set_linger` の非推奨 1 件だけ）。
- `bash scripts/dev/test-affected.sh` → exit 0（「試験対象の変更なし（docs のみ等）」、repo health の gate は all checks passed）。`--list` は空。
- `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`（516 files）・`sh scripts/dev/progress-index.sh --check` → exit 0。
- 本番の値（read-only）: `curl -s http://127.0.0.1:7710/api/v1/health` → `release` "9e2d0094f616"・`schema_version` 128・`cos_policy_version` "14"（2026-12-21T19:01Z）。

### WU record-sync の HEAD（基準は `$CELERIS_WU_BASE`。record-sync は文書だけを変えた）
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（1 分 43 秒。出る警告は vendor の `deno_core` の `set_linger` の非推奨 1 件だけで、workspace の lint の外）。
- `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check` → 結果は下の「WU record-sync」。
- 全体の `bash scripts/dev/test-affected.sh` はこの WU では流していない。record-sync の変更は文書だけで、code は WU sync-test-fix の 3 回目と
  段 sync の統合の検査（下）が流した HEAD と同じ。
- 不変の確認: `test -f crates/task-core/migrations/0130_project_wake_evaluation_recorded.sql && test -f crates/task-core/migrations/0129_objective_decisions.sql
  && test ! -e crates/task-core/migrations/0129_project_wake_evaluation_recorded.sql && test ! -e crates/task-core/migrations/0128_project_wake_evaluation_recorded.sql` → exit 0。
  `SCHEMA_VERSION` は 130。取り込んだ親の commit と main の先頭（件名「integrate wu/gate-record (phase gate-record)」）が HEAD の祖先（`git merge-base --is-ancestor` → exit 0）。
  `git diff --quiet main HEAD -- crates/celeris/src/config/cos.rs config/skills/cos-inbox-triage` → exit 0（`default_policy_version()` は main と同じ `"15"`）。

### 全体の test-affected（段 sync の統合の検査 integrate-sync。基準は `git merge-base HEAD main`）
- HEAD は件名「integrate wu/sync-test-fix (phase sync)」の commit（record-sync の base と同じ tree）。exit 0（統合 integrate-sync は done）。log の要点:
  - repo health: `verdict=pass exit=0`（base は main の先頭、fail_grade=0）。
  - web: vitest Test Files 110 passed（793 tests）。control-ts: Test Files 6 passed（187 tests）。
  - script の試験: `runner-tmp-lifecycle: ok（199 checks）`、`test-affected-list: ok`、`test-ts-verify: 20 passed, 0 failed`。
  - `cargo nextest run --workspace`: 9717 tests run、9717 passed（13 slow）、37 skipped（690.7 s）。doc test は ok。script bundle の SKIP は 0 件。
- 同じ統合の検査で `cargo clippy --workspace --all-targets -- -D warnings`（1 分 37 秒）・task-core の nextest（1606 passed、1 skipped）・
  task-core の試験を 1 件に絞った check（1 passed、1606 skipped）も通った。
- log は celeris の task の dir の `integration-checks/integrate-sync/` にある（health の出力 `repo-health: mode=full` で始まる file）。

### 全体の test-affected（段 merge の統合の検査 integrate-merge。main との同期の前。基準は `git merge-base HEAD main`）
- 1 回目（migration-test の統合の後の HEAD）: `sh scripts/dev/tests/test-affected-list.sh` の case (h) で落ちた
  （`FAIL: (h) selfdeploy run: … check-no-pattern-kill.sh`）。WU list-fixture-fix で直した（「merge 後の直し」の節）。
- 2 回目（crate-test-fix の統合の後の HEAD。record の base と同じ tree）: exit 0（統合 integrate-merge は done）。log の要点:
  - repo health: `verdict=pass exit=0`（required の検査はすべて pass。`doc.links`・`adr.numbers`・`progress.index` を含む）。
  - web: `tsc -b` と vitest（Test Files 110 passed）。control-ts: `tsc --noEmit` と vitest（Test Files 6 passed）。
  - script の試験（long-horizon-pilot・runner の一時領域など）が通り、`test-affected-list.sh` は ok、`test-ts-verify.sh` は 20 passed・0 failed。
  - `cargo nextest run --workspace`（対象は 15 crate すべて）: 9584 tests run、9584 passed（13 slow）、37 skipped（767.9 s）。doc test は ok。
    script bundle の SKIP は 0 件。
- log は celeris の task の dir の `integration-checks/integrate-merge/` にある（health の出力 `repo-health: mode=full` で始まる file）。

### WU ごとの証拠
各 WU がその時点の HEAD で流した記録。提出時の HEAD の結果は上の「提出時の HEAD」と「段 sync の統合の検査」の節。

#### WU merge-resolve（基準は `$CELERIS_WU_BASE`）
- 衝突の印: 31 file に `<<<<<<<`・`|||||||`・`>>>>>>>` の行が無い（grep の該当 0 件）。
- `python3 scripts/dev/check-architecture-map.py` → exit 0。
- long-horizon-pilot の python の試験（`test-affected.sh` の並びと同じ）: `test_driver_usage.py` 48・`test_pilot_gate.py` 44・
  `test_pilot_budget.py` 27・`test_pilot_effect.py` 21・`test_pilot_daemon.py` 11・`test_pilot_drain.py` 15・`test_pilot_route.py` 16
  件がすべて OK（exit 0）。parent-eval-blind の `test_driver.py` 21・`test_pilot_compare.py` 20・`test_pilot_score.py` 26・
  `test_research.py` 16 件も OK。
- cargo の build・clippy・fmt は WU merge-build で実行（下）。`test-affected.sh` はこの WU では流していない（list-fixture-fix・crate-test-fix と統合の検査が流した。上の「全体の test-affected」）。

#### WU merge-build
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（出る警告は vendor の `deno_core` の `set_linger` の非推奨 1 件だけで、
  workspace の lint の外）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `UPDATE_SCHEMA=1 cargo nextest run -p task-api -E 'test(committed_schema_matches_generated)'` → 1 passed、`docs/api` の差分なし。
- `node web/scripts/gen-types.mjs` → exit 0、`git status --porcelain -- web/api/generated docs/api` は空。
- `cargo nextest run -p task-core -p task-worker -E 'test(/committed_schema/)'` → 7 passed。
- web の型検査（`web/` で `pnpm install --offline --frozen-lockfile` の後 `tsc -b`）→ exit 0。
- 2026-12-18 の再実行（WU merge-build の 2 回目の run）: 1 回目の run の後の計画の check
  `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings` は、command が始まる前の
  `exec failed: io error: No such file or directory (os error 2)` で落ちた（code の誤りではない。原因は下の「提案」）。同じ command を同じ
  worktree で再実行して exit 0（clippy 34.56 s、出る警告は上と同じ `deno_core` の 1 件）。
  `cargo nextest run -p task-api -E 'test(committed_schema_matches_generated)'` → 1 passed、`node web/scripts/gen-types.mjs` の後の
  `git status --porcelain -- web/api/generated docs/api` は空。code・生成物の変更は無い。
- 2026-12-18 の再実行（WU merge-build の 3 回目の run）: 2 回目の run の後は fmt・clippy の check が通り、
  `cargo nextest run -p task-api --no-tests=fail -E 'test(committed_schema_matches_generated)'` が同じ
  `exec failed: io error: No such file or directory (os error 2)` で落ちた。落ちた check だけ出力の log
  （`<task の dir>/work-unit-checks/merge-build/<開始 ms>-<番号>.log`）が作られておらず、spawn の段で落ちている（command は動いていない）。
  同じ command を同じ worktree で再実行して exit 0（1 passed、1081 skipped）。`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings`
  も exit 0、`node web/scripts/gen-types.mjs` の後の `git status --porcelain -- web/api/generated docs/api` は空。code・生成物の変更は無い。

#### WU migration-test
- 当時の migration の試験（親の migration だけを当てる試験。main との同期の後に WU sync-migration が置き換え、今は無い）→ 1 passed（1.0 s）。
- `cargo nextest run -p task-core` → 1585 passed、1 skipped（書き直しの前は `delivery.rs` の版の一覧の試験 1 件が落ちていた。上の節で直した）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（警告は vendor の `deno_core` の `set_linger` の 1 件だけ）。
- `cargo fmt --all -- --check` → exit 0。

#### WU crate-test-fix
- 1 回目 `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh`（直す前の HEAD）→ exit 100。script・web・control-ts の段は通り、
  `cargo nextest run --workspace` で 9584 tests run: 9582 passed、2 failed（上の表の 2 件）、37 skipped。
- 直した後: 落ちた 2 件だけを `cargo nextest run -p task-dispatch` の `-E 'test(=...v2_question_worker_without_recorded_document_is_returned) | test(=...review_unlaunched_reviewer_lease_loss_stays_unknown)'`
  で再実行 → 2 passed。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（2 分 59 秒）。
- `cargo fmt --all -- --check` → exit 0。
- 不変の検査（当時の HEAD。main との同期の前）: `default_policy_version()` は当時の main と同じ値。親の migration は当時の名前（版 129 の file）にあり、0128 の名前の file は無い → exit 0。
  親の統合 commit「Merge branch 'celeris/01M985CY4Z8ZDXJVP7RJZXHNBE' (WU ui-path) into celeris/01M9297Q5X48W0KRTP7Q02MFMS」が HEAD の
  祖先であること（`git merge-base --is-ancestor <その commit> HEAD`）→ exit 0。list-fixture-fix の後の HEAD から
  `crates/task-core/migrations`・`config/skills/cos-inbox-triage`・`crates/celeris/src/config/cos.rs` の差分なし（`git diff --quiet` exit 0）。
  親 branch の ref は統合 commit「Merge branch 'celeris/01M985CY4Z8ZDXJVP7RJZXHNBE' (WU ui-path) into celeris/01M9297Q5X48W0KRTP7Q02MFMS」のまま。
- 2 回目 `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh`（直した後の HEAD）→ run の壁時計に収めるため `timeout 1230` で打ち切った（exit 124）。script・web・control-ts の段は通り、nextest は 6306/9584 件まで走って 6294 passed。「failed」と数えた 12 件はすべて打ち切りの SIGTERM（`long_horizon_shadow_c03`〜`c10` と `goal_loop_impl_e2e` の 4 件）で、FAIL の行は 0 件。最後まで流す全体の再実行は残り（統合の検査が行う）。

#### WU main-sync（基準は `$CELERIS_WU_BASE`。結果は WU main-sync の result.json から写した）
- 衝突の印: 11 file に `<<<<<<<`・`=======`・`>>>>>>>` の行が無い（grep の該当 0 件）。
- `git merge-base --is-ancestor` で main の先頭（件名「integrate wu/gate-record (phase gate-record)」）と取り込んだ親の commit が HEAD の祖先 → exit 0。
  merge commit の 2 つの親は、同期の前のこの branch の先頭と main の先頭。
- 0130 と main の 0129 があり、`0129_project_wake_…`・`0128_project_wake_…` が無い → exit 0。`SCHEMA_VERSION` は 130。
- `git diff --quiet <main の先頭> HEAD -- crates/celeris/src/config/cos.rs config/skills/cos-inbox-triage/` → exit 0。cos-operator の `SKILL.md` は version "14"、
  `default_policy_version()` は "15"。
- 2 回目の run（関数の行数の直しの後）: `python3 scripts/dev/repo-health/repo_health.py --base <同期の前のこの branch の先頭> --head worktree` → exit 0
  （`verdict=pass`、fail_grade=0。1 回目の run の後は `size.responsibility-growth` の 1 件で fail）。`cargo nextest run -p task-api --test project_cos_guard` → 8 passed。
  `cargo fmt --all -- --check` → exit 0、`cargo check --workspace --all-targets` → exit 0。

#### WU sync-migration
- `cargo nextest run -p task-core -E 'test(/schema_1[23][0-9]_to_130/)'` → 2 passed（schema 129→130 と 128→130 の 2 本）。
- `cargo nextest run -p task-core` → 1606 passed、1 skipped。
- `cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check` → exit 0。
- 全体の `bash scripts/dev/test-affected.sh` → exit 100（9673 件中 1 件: task-api の `strategy_next_create_trial2_shape_is_refused_as_needs_project`）。
  sync-migration の変更は task-core の cfg(test) の中だけで、この失敗の原因ではない。WU sync-test-fix が直した（下）。

#### WU sync-test-fix（main との同期の後。基準は `git merge-base HEAD main` = main の統合 commit「integrate wu/gate-record (phase gate-record)」）
main-sync（main の取り込み・11 file の解消・migration 0130）と sync-migration（0130 の試験を schema 129→130・128→130 に）の後の HEAD で、
全体の `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` を流した（workspace 共通 file の変更で全 15 crate・web・control-ts・ts-verify が対象）。

| 回 | HEAD | 結果 |
|---|---|---|
| 1 | sync-migration の後 | exit 1。`test-runner-tmp-lifecycle.sh` の 199 件のうち `FAIL: HUP: rc: got '0' want '129'` の 1 件で止まり、crate の試験は流れていない。原因は起動の仕方で、code ではない: `setsid nohup` で起動したので SIGHUP が無視のまま継承され、bash は起動時に無視されていた signal を trap できない。2 回目からは INT・QUIT・TERM・HUP・PIPE を既定に戻してから `setsid` で起動した |
| 2 | 同じ | exit 100。health（`verdict=pass exit=0`）・web（vitest 110 file passed）・control-ts（6 file passed）・script の試験（`runner-tmp-lifecycle: ok（199 checks）`、`test-affected-list: ok`、`test-ts-verify: 20 passed, 0 failed`）は通った。`cargo nextest run --workspace` は 9717 tests run: 9716 passed、1 failed、37 skipped（654.8 s）。落ちたのは下の 1 件 |
| 3 | 下の直しの commit の後 | exit 0。health `verdict=pass exit=0`、web（vitest 110 file passed）・control-ts（6 file passed）・script の試験（`runner-tmp-lifecycle: ok（199 checks）`、`test-affected-list: ok`、`test-ts-verify: 20 passed, 0 failed`）が通り、`cargo nextest run --workspace` は 9717 tests run: 9717 passed（8 slow）、37 skipped（640.2 s）。doc test も ok |

落ちた試験と直し:

| 試験 | 落ち方 | 原因 | 直し |
|---|---|---|---|
| `task-api::strategy_next strategy_next_create_trial2_shape_is_refused_as_needs_project`（親側の pivot-fix3 D2(i) の試験） | 期待 `project_cos_task_needs_project`、実際 `root_launch_requires_human`（`authority ledger: no_grant (launch_root)`） | main 側の決定ループ（ADR 2026-12-16-objective-decision-loop D4・ADR 2026-11-04-project-controller I13 の付記）で、`/cos/operations` は `goal_guard::authority_gate` を handler より先に呼び、案件の thread の CoS の root の起票（`parent` なしの `task.create`）は人の発言の引用か authority の許可を要る。親の試験の fixture は許可を置いていないので、D2(i)（handler の中の `goal_guard::project_cos_create`）に届く前に門で断られた | `crates/task-api/tests/strategy_next.rs` の fixture `project_cos_next` に `grant_test_authority(&env.store, &project, &GATED_CLASSES)` を置いた。main 側の fixture `common::cos_ops::cos_bearer` の「門より後の検査を見る」と同じ形。code は変えていない |

試験の変更の理由（規約 10）: assert は消していない・弱めていない（422 `project_cos_task_needs_project`、task が作られない、`rejected` の監査が 1 行増える、をそのまま見る）。
fixture に許可を置いたのは、許可が無いと (a) の形は main の門の試験になり、親の D2(i)（「`instructed_by` の有無によらない」案件 CoS の起票の拒否）を検出できなくなるため。
許可が無いときに root の起票が `root_launch_requires_human` で断られることは main 側の試験（`crates/task-api/tests/decision_loop_authz_target.rs`・`decision_loop_authz_table.rs`・`decision_loop_replay.rs`）が見ている。
同じ file の他の 11 件は、`parent` がある起票（root の起票でないので門の対象外）か、統括 CoS の thread（対象の案件が無く門の外）で、許可の有無で結果は変わらない。
両側の意図: main 側の門（許可の無い CoS の root の起票を断る）と、親側の D2(i)・D2(ii)（案件 CoS の起票の拒否）の両方を残した。

直した file: `crates/task-api/tests/strategy_next.rs`（commit「sync-test-fix: strategy_next の案件 CoS の fixture に authority の許可を置き、D2(i) の試験が main の root の起票の門（root_launch_requires_human）の後の検査を見るようにする」）。
API の schema（`docs/api/`）・protocol（`docs/protocol/`）・web の生成型は変えていない（test-affected の task-api の `committed_schema` の試験と web の `tsc -b` が通る）。

その他の検査（提出時の HEAD で実行）:
- `cargo nextest run -p task-api --test strategy_next` → 12 passed（直した後）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（104 s。出る警告は vendor の `deno_core` の `set_linger` の非推奨 1 件だけで、workspace の lint の外）。
- `cargo fmt --all -- --check` → exit 0。

## 未解決事項
- main への取り込みは人の承認を待つ（task の受け入れ条件 6）。前の 3 回の承認（承認 task 01MA3NH3Y3FG・01MA5J286RBE・01MAB1XDN0QD）は古い本番への移行の手順を
  含む版に出たもので、この版の承認は計画の承認の unit approve-main（子 task）で人が出す。人は run の成果物 `merge-review.md`（WU migration-steps の版）と
  `git diff main...celeris/01MA32SNPG6BW6YZTMZJK27365` を見る。
- 承認までに main がまた進んだら、取り込みの前に main との同期と検査の再実行が要る（celeris の review 前の同期が行う）。
  とくに main が別の migration 0130 を足していたら、この branch の 0130 を次の番号に付け直す。版数の重なりは `store/migrations.rs` の
  `SCHEMA_VERSION` が両側で同じ値になると衝突せずに merge されるので、`migration_registry.rs` と migration の file 名で確かめる。
- 親 branch `celeris/01M9297Q5X48W0KRTP7Q02MFMS` の ref は取り込んだ commit を指したままで、それより後の親の commit は 0 件
  （WU record-sync で `git rev-list --count <取り込んだ commit>..celeris/01M9297Q5X48W0KRTP7Q02MFMS` → 0）。この取り込みが main に入った後に親 branch が
  main を取り込むと、0128 → 0130 の付け直しと merge 後の直しが親にも入る。親で 0128 の名前や schema 128 を前提に code を足していれば、
  そのときに直す（今は該当の commit が無い）。
- WU merge-build の check の spawn の `No such file or directory`（2026-12-18T00:05Z ほか）の原因は未確認。調べた事実:
  worker の DB の保護（`crates/task-worker/src/db_guard.rs`、ADR-0095）は親で DB のディレクトリ（本番は `/local/celeris/data/db`）の子を列挙し、子の process が
  1 つずつ bind し直す。`knowledge_curation::save_state` は同じディレクトリに `celeris.knowledge-curation.json.tmp`（約 19 MB）を書いて
  rename する（日次の job が進む間は約 2.7〜3 s ごと）ので、列挙と bind の間に tmp が消えると bind が ENOENT になりうる。消えた子を飛ばす直し
  （`bind_keep`・`skip_vanished`、親の commit「goal-loop pilot-stub-align guard-race: DB guard の keep の bind で数えた後に消えた子を飛ばす」）は
  親 branch にだけあり、この取り込みで main に入る。同じ誤りは 12-17 に他の task（01MA0AD5A8CJ の 2 回、01MA1MGQ1M6T の 1 回）でも出ている。
  daemon の journal に db guard の準備の失敗の warn は無い（子の `pre_exec` の失敗は log に出ない）。この競合が原因であることは未確認（推定）。

## 本番への移行
release・verify・promote と本番の config の書き換えは人と運用者が行う（worker は本番 host を変えない）。昇格・config・切り戻しの手順の正本は
[2026-12-16-objective-decision-loop.md](2026-12-16-objective-decision-loop.md) の「人の作業」「切り戻し」で、この節はそれをこの branch を含む release に当てはめた。

今の本番: release 9e2d0094f616・schema 128・config の `[cos.triage] policy_version` "14"（2026-12-21T18:54Z の `GET /api/v1/health`。
WU migration-steps が 2026-12-21T19:01Z に同じ API を読み、同じ値だった）。release d995aeb45c1c（schema 129）は昇格していない。

- schema は 0130 まで上がる。release d995aeb45c1c は単独では昇格しない。この branch が main に入った後の release を昇格すると、1 回の起動で main の
  0129（`0129_objective_decisions.sql`、`objective_decisions` の表）とこの branch の 0130（`0130_project_wake_evaluation_recorded.sql`）が当たり、
  schema は 128→130 になる（試験 `schema_128_to_130_keeps_wake_rows_index_and_trigger`）。0130 は `project_wakes` を作り直し、wake の kind に
  `evaluation_recorded` を足す。行・index `project_wakes_pending`（0112）・最大 id の trigger `project_wakes_keep_max`（0118）は写して残す。
- 昇格した直後に、運用者が本番の `~/.config/celeris/config.toml` を 1 回で書き換えて reload する:
  - `[cos.triage] policy_version = "15"`
  - `[project_controller.budget]` に `self_improvement_max_usd_total = 300`・`self_improvement_max_attempts = 60`・`self_improvement_max_concurrent = 3`
  - `[notify] digest_schedule` は書かない（既定の `0 0 * * *` のまま）

  昇格の前には書かない（今の release 9e2d0094f616 は `[project_controller.budget]` の 3 欄を読めない）。昇格から書き換えまでの間は、KB の
  `skills/cos-inbox-triage/SKILL.md` の version 15（`promote.sh` が写す）と config の "14" が食い違い、daemon は CoS の run を claim しない
  （ADR 2026-11-11-cos-skill-sync、`crates/task-ops/src/cos_skill_gate.rs`）。
- 確かめること: `curl -s http://127.0.0.1:7710/api/v1/health` で `schema_version` が 130、`release` が昇格した版。reload の後に `cos_policy_version` が "15"。
- 前の release（9e2d0094f616、`SCHEMA_VERSION` 128）に戻すには `scripts/selfdeploy/rollback.sh --restore-db` が要る。DB の版（130）が前の release の版より高いので、
  `--restore-db` を付けない rollback は SchemaTooNew として拒まれる。`--restore-db` は DB を `backups/` の直近の昇格前のコピー（`*-pre-*.sqlite3`）に書き戻すので、
  昇格の後に DB に入った変更（task・events・決定など）は失われる。rollback の前に、運用者が config の `policy_version` を "14" に戻し、
  `[project_controller.budget]` の 3 欄を消す（戻す先の release は知らない欄があると起動できない）。
- `config/skills/cos-operator/` の 5 file（`SKILL.md`・`SOURCE.md`・`operations.md`・`project-controller.md`・`strategy-review.md`）は、親の version 10〜13 の変更と
  main の version 14 の変更を両方持つ（`SKILL.md` の version は "14"）。main から見て CoS の手順が次のように変わる:
  - 戦略を付けた root の review 不合格・grader 未達の後に、案件の controller から戦略の次の版の依頼が来る。CoS は受信箱の root の失敗の件の回答を待たずに
    次の版の文書 task を起票し、人の判断は決定 `strategy-approve-v<n>` で受ける（`strategy-review.md`・`project-controller.md`）。
  - `strategy-approve-v<n>` を出す前に `celerisctl strategy check <path>` を流して exit 0 を確かめ、文書の検査で返された承認の要求は同じ版で書き直す（`strategy-review.md`）。
  - 案件の thread の `task.create` の 422（`project_cos_task_needs_project`・`project_cos_task_unroutable`）の直し方（`operations.md`・`project-controller.md`・`strategy-review.md`）。
  - main の version 14 の変更（`objectives.md` の目的ごとの判断、許可の門の書き直しなど）はそのまま残る。
- code の `[cos.triage] policy_version` の既定（`crates/celeris/src/config/cos.rs` の `default_policy_version`）は main の "15" で、この branch は変えない
  （`config/skills/cos-inbox-triage/` も main と差分 0）。本番の config の "14" → "15" は、上の手順で運用者が昇格の直後に書く。

## 提案
なし
