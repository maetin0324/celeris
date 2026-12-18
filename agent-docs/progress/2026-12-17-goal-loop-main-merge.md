---
title: goal-loop 親 branch の main への取り込み（衝突 31 file の解消と migration 0129）
tasks: [01MA32SNPG6BW6YZTMZJK27365]
status: done
updated: 2026-12-18
---
# goal-loop 親 branch の main への取り込み（衝突 31 file の解消と migration 0129）

完了日: 2026-12-18（merge・衝突の解消・migration の付け直し・merge 後の直し・検査・記録まで。main への取り込みは人の承認を待つ）

## 結論
- 親 branch `celeris/01M9297Q5X48W0KRTP7Q02MFMS` の ui-path の統合 commit を、main 起点のこの task の branch に `git merge --no-ff` で取り込んだ。
  衝突した 31 file は両側の意図を残して解いた。片側を捨てた所は 17 file で、理由はどれも「他方の側が同じ仕組みを置き換えた」
  「同じ値・同じ入出力の二重定義」「両側の同じ直しの別の書き方」のどれか（「片側を捨てた所と理由」の節）。
- 親の migration 0128（`project_wakes` の kind に `evaluation_recorded`）を 0129 に付け直した。schema は 128 → 129。
- merge では解けたが build・試験で落ちた所を、WU merge-build・migration-test・list-fixture-fix・crate-test-fix で直した（「merge 後の直し」の節）。
- 検査: 提出時の HEAD で `cargo fmt --all -- --check` と `cargo clippy --workspace --all-targets -- -D warnings` が exit 0。
  全体の `bash scripts/dev/test-affected.sh` は段 merge の統合の検査で exit 0（`cargo nextest run --workspace` 9584 passed、37 skipped）。
- 人がやること: run の成果物 `merge-review.md` と `git diff main...celeris/01MA32SNPG6BW6YZTMZJK27365` を見て、main への取り込みを承認する。
  承認の後の release・verify・promote は人と運用者が行う（「本番への移行」の節）。

## 何を取り込んだか
- 取り込み先: この task の branch（main 起点）。親 branch `celeris/01M9297Q5X48W0KRTP7Q02MFMS` には push・rebase・commit していない。
- 取り込んだ親の commit: 件名「Merge branch 'celeris/01M985CY4Z8ZDXJVP7RJZXHNBE' (WU ui-path) into celeris/01M9297Q5X48W0KRTP7Q02MFMS」
  （2026-12-17T21:58:30Z、ui-path の統合）。これより後の親の commit（soak の子の統合など）は入れていない。
- 方法: `git merge --no-ff <上の commit>`。main と親の共通祖先は 2026-12-07 の main の commit（`git merge-base main celeris/01M9297Q5X48W0KRTP7Q02MFMS`）。
- 衝突: 31 file（content 29、add/add 2: `scripts/dev/long-horizon-pilot/pilot_route.py`・`test_pilot_route.py`）。
  各 file は base（共通祖先）・main 側・親側の 3 つを diff3 で比べて解いた。

## 衝突した 31 file の解消

表は、merge commit の 2 つの親（main 側の先頭と取り込んだ親の commit）に `git merge-tree --write-tree --name-only` を当てた衝突の一覧
（content 29、add/add 2）と WU record で照合し、31 行すべてが一致した（足りない行は無かった）。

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
`crates/celeris/src/config/cos.rs` と `config/skills/cos-inbox-triage/` は main から変えていない（policy_version は 14 のまま）。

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

## migration の付け直し
- `crates/task-core/migrations/0128_project_wake_evaluation_recorded.sql` を `git mv` で `0129_project_wake_evaluation_recorded.sql` にし、
  1 行目を `-- Migration 129 (schema_version=129): …` にした。中身（`project_wakes` の作り直し、行の写し、index 0112・trigger 0118 の作り直し）は変えていない。
- `migration_registry.rs`: main の 128（`0128_drop_work_unit_last_checkpoint_run_id.sql`）を残し、親の行を 129 にした。
- `store/migrations.rs` の `SCHEMA_VERSION` を 129 にした。
- `ops_r1_trace.rs` の注記に 128 と 129 の両方を書き、`SUPPORTED_SCHEMA_VERSIONS` に 129 を足した。
- ADR `2026-12-10-evaluation-record-wake.md` の決定 5 を 0129 に直し、付け直した理由を書いた。
- 試験の `SCHEMA_VERSION`・`schema_version()` の期待値 128 を 129 にした（task-core の 9 file）。
  `store/project_wake_migration_tests.rs` は WU migration-test が schema 128 の DB に 0129 を当てる試験に書き直した（下）。

### migration の試験の書き直し（WU migration-test）
- 親の試験 `migration_0128_keeps_wake_rows_and_accepts_evaluation_recorded`（schema 127 → 128）を、
  `schema_128_to_129_keeps_wake_rows_index_and_trigger`（schema 128 → 129）に置き換えた（`crates/task-core/src/store/project_wake_migration_tests.rs`）。
- 親の試験が使えなくなった理由: 親の試験は最新の DB を開いてから表を 0115 の形に戻し、`schema_migrations` の版 128 の記録を消して
  「schema 127」を作っていた。付け直しの後は版 128 の記録が main の 0128（`work_units.last_checkpoint_run_id` の削除）のものなので、
  その作り方では main の 0128 の記録が消え、開き直すと 0128 の `DROP COLUMN` がもう一度走って落ちる。本番の順序
  （main の 0128 が当たった schema 128 の DB に 0129 だけが当たる）を通らない。
- 新しい試験の作り方: 版 1..=128（`RESERVED_VERSIONS` を除く）の migration を `apply_migration_version` で実際に当てて本番と同じ schema 128 の
  DB を作る（`chat/tests.rs`・`delivery.rs` の試験と同じ作り方。接続は store と同じ WAL・`synchronous=NORMAL`）。`project_wakes` に
  消費済みの行（id 3）と未消費の行（id 7、最大）を置き、`SqliteStore::open` で 0129 だけを当てる。
- 確かめること（不変条件 no-data-loss）: 2 行の全列が 0129 の前後で同じ。index `project_wakes_pending`（0112）と trigger
  `project_wakes_keep_max`（0118）が前後で同じ定義で残り、最大 id の行の DELETE が拒まれる。未消費の行は pending のまま。
  `evaluation_recorded` は 128 で拒まれ 129 で入り、その id は写した最大 id より大きい。`schema_version()` と `SCHEMA_VERSION` が 129。
  `schema_migrations` は 128 までの記録に 129 が 1 つ足されるだけで、main の 0128 は当て直されない（列は無いまま）。
- 試験が不具合を拾うことの確認: 0129 の SQL から trigger の作り直しの 3 行を一時的に外すと、この試験が index・trigger の比較で落ちた
  （確認の後に `git checkout` で SQL を戻した。migration の SQL の中身は変えていない）。
- 同じ WU で直した期待値: `crates/task-core/src/delivery.rs` の `migration_0042_fills_gaps_in_main_schema_41_database` の適用済みの版の一覧の
  末尾に 129 を足した（merge-resolve は同じ試験の `SCHEMA_VERSION` の assert だけ 129 にしていた）。

## merge 後の直し
merge commit（WU merge-resolve）の後に、build・lint・試験で落ちた所を直した。31 file の表に無い file（merge で自動に解けた file と、
merge で触れていない file）も含む。merge commit から提出時の HEAD までに変えた code・script は次の 14 file で、どれも build・試験・
試験の fixture の直し。本番の code の file は `decision.rs`（lint の allow）と `claude_code/prompt.rs`（module の宣言の並び）の 2 つで、どちらも振る舞いを変えない。

| file | 31 file の表 | 直した WU | 直し |
|---|---|---|---|
| `crates/task-core/src/decision.rs` | 5 | merge-build | clippy `too_many_arguments` の allow（引数 8 個） |
| `crates/task-core/src/decision/tests.rs` | 6 | merge-build | 親の試験の呼び出しに `waiting` の空の集合を渡す |
| `crates/task-core/src/delivery.rs` | 無し | migration-test | 適用済みの版の一覧の期待値に 129 を足す |
| `crates/task-core/src/store/project_wake_migration_tests.rs` | 無し | migration-test | schema 128 → 129 の試験に書き直す（「migration の付け直し」の節） |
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

### 提出時の HEAD（WU record。基準は `$CELERIS_WU_BASE`。record は文書だけを変えた）
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（103 s。出る警告は vendor の `deno_core` の `set_linger` の非推奨 1 件だけで、workspace の lint の外）。
- `bash scripts/dev/test-affected.sh` → exit 0（170 s。repo health は `verdict=pass exit=0`。この WU の変更は文書だけで「試験対象の変更なし（docs のみ等）」）。
- `sh scripts/dev/check-doc-links.sh` → exit 0（`check-doc-links: ok`）。`sh scripts/dev/check-adr-numbers.sh` → exit 0（515 files）。
  `sh scripts/dev/progress-index.sh --check` → exit 0。
- 不変の確認: `test -f crates/task-core/migrations/0129_project_wake_evaluation_recorded.sql && test ! -e crates/task-core/migrations/0128_project_wake_evaluation_recorded.sql`
  → exit 0。取り込んだ親の commit が HEAD の祖先（`git merge-base --is-ancestor <その commit> HEAD` → exit 0）。
  `git diff --quiet main HEAD -- crates/celeris/src/config/cos.rs config/skills/cos-inbox-triage` → exit 0（`default_policy_version()` は `"14"`）。

### 全体の test-affected（段 merge の統合の検査 integrate-merge。基準は `git merge-base HEAD main`）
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
各 WU がその時点の HEAD で流した記録。提出時の HEAD の結果は上の 2 節。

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
- `cargo nextest run -p task-core -E 'test(/schema_128_to_129/)'` → 1 passed（1.0 s）。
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
- 不変の検査: `default_policy_version()` は `"14"`。`test -f crates/task-core/migrations/0129_project_wake_evaluation_recorded.sql && test ! -e crates/task-core/migrations/0128_project_wake_evaluation_recorded.sql` → exit 0。
  親の統合 commit「Merge branch 'celeris/01M985CY4Z8ZDXJVP7RJZXHNBE' (WU ui-path) into celeris/01M9297Q5X48W0KRTP7Q02MFMS」が HEAD の
  祖先であること（`git merge-base --is-ancestor <その commit> HEAD`）→ exit 0。list-fixture-fix の後の HEAD から
  `crates/task-core/migrations`・`config/skills/cos-inbox-triage`・`crates/celeris/src/config/cos.rs` の差分なし（`git diff --quiet` exit 0）。
  親 branch の ref は統合 commit「Merge branch 'celeris/01M985CY4Z8ZDXJVP7RJZXHNBE' (WU ui-path) into celeris/01M9297Q5X48W0KRTP7Q02MFMS」のまま。
- 2 回目 `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh`（直した後の HEAD）→ run の壁時計に収めるため `timeout 1230` で打ち切った（exit 124）。script・web・control-ts の段は通り、nextest は 6306/9584 件まで走って 6294 passed。「failed」と数えた 12 件はすべて打ち切りの SIGTERM（`long_horizon_shadow_c03`〜`c10` と `goal_loop_impl_e2e` の 4 件）で、FAIL の行は 0 件。最後まで流す全体の再実行は残り（統合の検査が行う）。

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

## 未解決
- main への取り込みは人の承認を待つ（task の受け入れ条件 6）。人は run の成果物 `merge-review.md` と
  `git diff main...celeris/01MA32SNPG6BW6YZTMZJK27365` を見る。
- 承認までに main が進んだら、取り込みの前に main との同期と検査の再実行が要る（celeris の review 前の同期が行う）。
  とくに main が別の migration 0129 を足していたら、この branch の 0129 を次の番号に付け直す。
- 親 branch `celeris/01M9297Q5X48W0KRTP7Q02MFMS` の ref は取り込んだ commit を指したままで、それより後の親の commit は 0 件
  （WU record で `git log <取り込んだ commit>..celeris/01M9297Q5X48W0KRTP7Q02MFMS` を見た）。この取り込みが main に入った後に親 branch が
  main を取り込むと、0128 → 0129 の付け直しと merge 後の直しが親にも入る。親で 0128 の名前や schema 128 を前提に code を足していれば、
  そのときに直す（今は該当の commit が無い）。
- WU merge-build の check の spawn の `No such file or directory` の原因は未確認（「提案」の節）。

## 本番への移行
release・verify・promote は人と運用者が行う（worker は本番 host を変えない）。この branch が main に入った後の release で次が変わる。
- schema が 128 から 129 に上がる。migration 0129（`crates/task-core/migrations/0129_project_wake_evaluation_recorded.sql`）が `project_wakes` を
  作り直し、wake の kind に `evaluation_recorded` を足す。行・index `project_wakes_pending`（0112）・最大 id の trigger `project_wakes_keep_max`（0118）は
  写して残す（試験 `schema_128_to_129_keeps_wake_rows_index_and_trigger`）。
- 昇格の後に前の release（schema 128）に戻すには `scripts/selfdeploy/rollback.sh --restore-db` が要る。`--restore-db` は DB を `backups/` の直近の
  昇格前のコピー（`*-pre-*.sqlite3`）に書き戻すので、昇格の後に DB に入った変更（task・events・決定など）は失われる。`--restore-db` を付けない
  rollback は、前の release の `SCHEMA_VERSION`（128）が DB の版（129）より低いため拒まれる。
- `config/skills/cos-operator/` の 5 file（`SKILL.md` の version 9 → 13、`SOURCE.md`・`operations.md`・`project-controller.md`・`strategy-review.md`）が
  変わり、CoS の手順が変わる。案件の controller から戦略の次の版の依頼（review 不合格・grader 未達）を受けたときの節が増え、`strategy-approve-v<n>` を
  出す前に `celerisctl strategy check` を流して exit 0 を確かめる手順（strategy check）と、文書の検査で返された承認の要求の書き直しの手順が入る。
  案件の thread の `task.create` の 422（`project_cos_task_needs_project`・`project_cos_task_unroutable`）の直し方も入る。main 側の `operations.md` の
  「準備の失敗を閉じる」の行も残る。
- `[cos.triage] policy_version` は 14 のまま変わらない（`crates/celeris/src/config/cos.rs` の `default_policy_version` と
  `config/skills/cos-inbox-triage/` は main から変えていない）。本番の config の書き換えは要らない。

## 提案
- なし。WU merge-build の 1 回目の check の失敗（2026-12-18T00:05Z、spawn の `No such file or directory`）の原因は、この merge で
  main に入る直しで消える見込み（推定。journal に db guard の誤りの行は無く、再現は未確認）。worker の DB の保護
  （`crates/task-worker/src/db_guard.rs`、ADR-0095）は親で DB のディレクトリ（本番は `/local/celeris/data/db`）の子を列挙し、子の process が
  1 つずつ bind し直す。`knowledge_curation::save_state` は同じディレクトリに `celeris.knowledge-curation.json.tmp`（約 19 MB）を書いて
  rename する（日次の job が進む間は約 3 s ごと）ので、列挙と bind の間に tmp が消えると bind が ENOENT になる。消えた子を飛ばす直し
  （`bind_keep`・`skip_vanished`、親の commit「goal-loop pilot-stub-align guard-race: DB guard の keep の bind で数えた後に消えた子を飛ばす」）は
  親 branch にだけあり、main と本番の release には無い。この merge で main に入る。
- 3 回目の run で確かめた事実（2026-12-18T00:3xZ）: 本番の release は main と同じ版で、`db_guard.rs` に `skip_vanished` が無い。
  `celeris.knowledge-curation.json` は約 2.7 s ごとに書き直されており、journal の「knowledge curation: daily job progressed」は
  12-17 の 0 時台から 1 分ごとに続いている。同じ `exec failed: io error: No such file or directory (os error 2)` は 12-17 に他の
  task（01MA0AD5A8CJ の 2 回、01MA1MGQ1M6T の 1 回）でも出ている。daemon の journal に db guard の準備の失敗の warn は無い
  （子の `pre_exec` の失敗は log に出ない）。tmp が DB のディレクトリにある時間は負荷の低い時に 50 ms 間隔で 160 回見て 1 回で、
  負荷の高い時の値と、この競合が原因であることは未確認。
