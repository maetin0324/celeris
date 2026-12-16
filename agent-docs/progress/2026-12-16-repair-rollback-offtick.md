---
title: 統合の repair の打ち切りの巻き戻しを tick の外の worker へ移し、巻き戻し待ちを DB に置く（ADR tick-git-nfs-stall §26）
tasks: [01M9X57WCTJP45GXBEXFT73AYB]
status: running
updated: 2026-12-16
---
# 統合の repair の打ち切りの巻き戻しを tick の外の worker へ移し、巻き戻し待ちを DB に置く（ADR tick-git-nfs-stall §26）

完了日: 未確定（再検査中）

起点: [2026-12-14-repair-finish-offtick](2026-12-14-repair-finish-offtick.md) の「提案」1（未解決事項「打ち切りの巻き戻し（表の 8e）は tick の thread に
残っている」）。人（rmaeda）が 2026-12-15 15:25Z に提案 1〜4 を起票すると決めた。提案 3（[2026-12-15-offtick-switch-unify](2026-12-15-offtick-switch-unify.md)）と
提案 2（[2026-12-16-repair-finish-git-limit](2026-12-16-repair-finish-git-limit.md)）の後に走った。設計は ADR
[2026-12-13-tick-git-nfs-stall](../adr/2026-12-13-tick-git-nfs-stall.md) §26（末尾に足した新しい節。§18〜§25 の本文は書き換えていない）。

## 結論

- 打ち切りが決まり作業ツリーが repair の前の commit から動いた run の確定は、巻き戻しの git を起こさずに、巻き戻し待ちの印
  `Event::IntegrationRepairRollbackPending { work_unit_id, run_id, reason }` だけを run の終わりの書き込みの transaction（他の unit の決定の止めの判定と
  同じ）に書いて返る。WU と task は `running` のまま。止めたときは今までどおり止める形を書き、巻き戻さない。
- 巻き戻し（`rollback_integration_repair`、§25 の上限つき）は `RepairFinishRuns` の worker（段 `Rollback`）で走り、答えの後に
  `Completion::RepairRollback(FinishedRun)` で同じ入力の確定をやり直す。打ち切りの記録（`IntegrationRepairExhausted`）・`WorkerFinished`・WU と task の
  遷移はこの確定が書く。中身は今までと同じ（巻き戻せたら `(true, Some(before))`、できなければ `(false, None)`）。
- 印は DB にあるので、daemon が入れ替わったら（巻き戻しの前・巻き戻した後で答えを書く前）、次の daemon の孤児の回収（`finalise_from_result_json`）が
  印を見て作業ツリーを読まずに巻き戻しからやり直す。巻き戻した tree を「信じてよい結果」と読まない。
- DB の schema は変えていない（migration なし。events の json に新しい `type` が 1 つ増えるだけ）。

## 変えた行（基準 `git merge-base HEAD main`）

- `crates/task-core/src/model/events.rs`: `Event::IntegrationRepairRollbackPending` を足した。
- `crates/task-core/src/execution_plan/scheduling.rs`: `WorkUnitRow::running(units, run_id)`（run を走らせている unit。3 か所の同じ探索を 1 つにした）。
- `crates/task-dispatch/src/repair_finish.rs`: 答えを `Reading::{Tree, RolledBack, Pending}` にした。`RepairFacts::exhaustion` は git を起こさない
  （巻き戻しの答えを読むだけ）。`rollback_needed`・`rollback_forms`（印の形）・`pending_rollback`（印の読み）・`rollback_marker`・`scheduled`・
  `exhaustion_record`（`Dispatcher::integration_repair_exhaustion` から移した）・`rerun`・`saved_checkpoint_or`・`restarted_result`、
  `RepairFinishRuns::{start_rollback, mark_pending, restarted, launch}`、`pending` は段 `Rollback` の答えを 1 tick 残す。
- `crates/task-dispatch/src/run_settlement.rs`: `FinishedRun<F>`（run の終わりの確定の入力の組）。
- `crates/task-dispatch/src/dispatcher/worker_finish.rs`: `finish_worker_result_with` の引数を `FinishedRun` に、確定の段で印を書いて巻き戻しの worker を
  起こす（`rollback_later`）、答えの後の確定（`finish_after_rollback`）、`repair_wait` の印の読み、`on_worker_finished` のすり替え、memory の追記を確定した
  run の終わりへ移した（送り直しで 2 回追記しない）、D15 の完了の要約を free function `plan_complete_summary` にした（行の移動だけ）。
  `integration_repair_exhaustion` を消した。
- `crates/task-dispatch/src/dispatcher/completion.rs`（新規）: `Completion` を `dispatcher.rs` から移し、`RepairRollback` を足した。
  `crates/task-dispatch/src/dispatcher.rs`: `drain_completions` の `RepairRollback` の腕。`dispatcher/work_units.rs`: `FinishedRun` で確定を呼ぶ。
- `crates/task-api/src/query.rs`・`web/api/realtime/event-kinds.ts`・`web/api/realtime/invalidation-map.ts`: event の語彙に `integration_repair_rollback_pending`
  （GUI の再取得は他の `integration_repair_*` と同じ `TLE`）。
  `docs/api/v1/api-v1.schema.json`（`UPDATE_SCHEMA=1`）・`web/api/generated/{schema.json,types.ts}`（`node web/scripts/gen-types.mjs`）を再生成した。
- 試験: `dispatcher/tests/tick_git_stall_repair_finish/rollback.rs`（新規 3 件）、`repair_finish::tests::restarted_result_rebuilds_a_check_failure_only_from_its_marker`、
  `tick_git_stall_repair_finish/limits.rs` の 2 件の前提（確定の tick が巻き戻す）を §26 の形に直した、`target_sync.rs` の 1 件は消した method の代わりに
  `exhaustion_record` を呼ぶ。

## 試験の結果

- 関係する試験（提出時の HEAD、`cargo nextest run -p task-dispatch --lib -E 'test(/integration_repair|tick_git_stall_repair_finish|needed_before_hold_settle_race|repair_finish::|rollback/)'`）:
  下の「提出時の HEAD の検査」に書く。
- 直す前の code で落ちることの確かめ（変異）:
  - 巻き戻しを tick の thread で走らせる変異（`rollback_later` の `wait_here` を `true` に固定）: rollback.rs の 3 件が
    `tick_git_stall_repair_finish.rs:61`（tick は git を待たない）で落ちた（5 run 中 3 failed）。
  - 印を読まない変異（`repair_wait` の `pending_rollback` を無視）: 入れ替えの 2 件が落ちた（巻き戻しの前: 印が 2 件になる「印を足さない」、
    巻き戻しの後: 打ち切りが記録されず「the condition never held」）。
- 既存の `target_sync.rs` の `integration_repair_exhausted_*`・`needed_before_hold_settle_race.rs` の (6)・§22 の 3 件・§25 の 4 件は通る（記録の中身・遷移先・
  止めたときに巻き戻さないこと）。

## 本番への移行

- migration は無い。config の変更も無い。
- 昇格の後に運用者が読むだけで確かめる手順（本番 DB は読むだけ）:
  - 待ちの印の数: `sqlite3 -readonly <本番 DB> "SELECT count(*) FROM events WHERE json_extract(json, '$.type') = 'integration_repair_rollback_pending';"`
  - 印を書いた後に記録まで進んだか: 同じ task の `integration_repair_exhausted` が印の後にあること
    （`SELECT task_id, seq, json_extract(json,'$.type') FROM events WHERE task_id = '<task>' AND json_extract(json,'$.type') LIKE 'integration_repair_%' ORDER BY seq;`）。
  - log: `integration repair exhausted; rolling the worktree back off the tick before recording it`（印を書いた確定）。
- この版より前へ rollback する前に、上の印の数を読む。0 でなければ、旧い版はその task の events を読めない（未知の `type`）。旧い版へ戻すなら
  その task を先に確かめる（人の判断）。

## 未解決事項

- 入れ替えの後のやり直しは process 内だけにあった入力（待つ前の checkpoint・WU の検査の不合格の記録と usage・account）を持たない。予算切れで打ち切った
  run の checkpoint の機械的な欄は巻き戻した tree から組み直しうる。`result.json` を書かずに終わった run は孤児の回収が拾わず、今までどおり lease の
  回収で requeue になる（ADR §26「入れ替えの後に変わりうるもの」）。
- 止めの判定と印の書き込みの後に決定が来て、答えの後の確定がその決定を見ない（止める形を外す）ことを直接確かめる試験は足していない（判定は
  `rollback_forms` の 1 行。印の transaction の止めの判定は (6) が確かめる）。
- 範囲外（人が起票しないと決めた）: RunEnd の読みの間の lease の延長、§22 の 3 件の試験の tick の間の 10 ms の眠り。

## 提案

1. 入れ替えの後のやり直しで、WU の検査の不合格の記録（cmd・exit・usage）を印に持たせるか（今は理由だけ）。
2. `checkpoint::gather_from` と `commit_work_unit` の git も確定の tick で走る（巻き戻し待ちの確定の 2 回目でも読む。結果は待つ前の checkpoint で
   置き換えて使わない）。tick の外へ移す task の候補。

## 再試行（2026-12-16、attempt 2）

前回の受け入れ検査は `store::tests::event_row_schema_matches_committed` の schema 不一致で exit 100。
`IntegrationRepairRollbackPending` を足したとき、API と web の schema は再生成したが、保存する event row の
`docs/api/v1/event.schema.json` を再生成していなかった。既存の生成試験でこの file を更新した。実装の状態・分岐・migration は増やしていない。

作業の始めに main を rebase で取り込んだ。ADR §25 の main の付記を全文残し、この task の §26 をその後に置いた。
試験の共通待機関数は main の `tick_until` / `tick_until_blocked`（store・task を渡す形）を使い、巻き戻しの答えの後の記録まで待つ。
入れ替え後の dispatcher でも `REPAIR_GIT_NEVER_CUT` を使う。試験が gate を開く前の自然な timeout を防ぎ、git を止めても tick が返るという検査は維持する。

### 再試行中の検査（最後の文書のみの main 同期より前）

基準は `git merge-base HEAD main`。以下は最初の main 同期後の結果。最後の同期後の検査は末尾に分けて記録する。

- `UPDATE_SCHEMA=1 cargo test -p task-core --lib store::tests::event_row_schema_matches_committed`: exit 0、1 passed。
- `node web/scripts/gen-types.mjs --check`: exit 0、生成物の差分なし。
- `bash scripts/dev/test-affected.sh`: 最初の sandbox 外の実行は exit 100。nextest 9,298 件中 9,296 passed、API の event 件数の期待値 2 件が failed（945.110 s）。その 2 件は修正・commit 済み。修正後の再実行は repo-health・web・TS 検証を通過したが、約 27 分の host 検査枠待ちで Rust 試験未開始のまま終了（exit 143）。完走は未達。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0（2m52s）。
- `cargo fmt --all -- --check`: exit 0。

再試行中の追加修正: task-api の `query::tests::{cluster_job_wait_event_types_match_their_serde_names,
routing_feedback_event_types_match_their_serde_names}` は event の総数を 92 件と固定していた。
追加した event を含む 93 件に期待値を更新した。event の serde 名と一覧の一致という検査は変えていない。
最初の sandbox 内の test-affected は共有 runner cache の書き込みが read-only で exit 2。sandbox 外の再実行はこの問題を解消した。

### 再検査で見つかった未解決の失敗（完了扱いにしない）

- 提出時の HEAD で `cargo nextest run --workspace --lib -E 'test(/event_row_schema_matches_committed|cluster_job_wait_event_types_match_their_serde_names|routing_feedback_event_types_match_their_serde_names|integration_repair_exhausted_|tick_git_stall_repair_finish|needed_before_hold_race_run_end_repair_untrusted|restarted_result_rebuilds/)'` を実行: exit 100、18 件中 17 passed、1 failed（7.021 s）。
- 失敗したのは `tick_git_stall_repair_finish_rollback_wait_survives_a_replacement_before_the_rollback`。
  `rollback.rs` の巻き戻し結果の検査で、期待 `(true, Some(before))` に対して実際は `(false, None)` だった。
  前の全対象試験では同じ試験が通っており、失敗は毎回ではない。
- この試験は古い dispatcher を drop した後も残る worker と、新しい dispatcher の worker の git を `gate.release(2)` で同時に解放する。
  2 本の `reset --hard` の git lock 競合が原因候補。§26 の「同じ commit だから結果は同じ」だけでは同時実行の排他を保証しない。
  stderr を保存する git wrapper を PATH に置いた単独再実行は exit 0（1 passed、3.860 s）で、失敗時の stderr はまだ得られていない。
  **原因は未確定。試験を直列化したり、成功の検査を弱めたりしていない。**
- 次の作業: git の失敗理由を決定的に採取して原因を確定し、古い git が生きたままの入れ替えを `repair_finish` の owner で扱う。
  DB の待ちを維持して安全にやり直す規則と排他の寿命を ADR に記録してから直す。単に試験の gate を順番に開く修正では受け入れない。
- このため受け入れ条件 0（test-affected 完走）と 3・4（入れ替え後のやり直しと結果の維持）は未完了。
  設計を含む最終 review も未実施。今回の schema/API 期待値の修正だけで task を完了にしない。

### 今回の commit（件名）

- `phase 1: repair rollback の event row schema を再生成し main の試験待機関数に合わせる`
- `phase 1: 追加した rollback pending event に API 試験の件数を揃える`
- `phase 1: 巻き戻しの入れ替え試験の失敗と再試行の残件を記録する`

修正後の schema/API だけの確認:
`cargo nextest run --workspace --lib -E 'test(/event_row_schema_matches_committed|cluster_job_wait_event_types_match_their_serde_names|routing_feedback_event_types_match_their_serde_names/)'`
は exit 0、3 passed（0.099 s）。文書リンク・ADR 番号・進捗の形式・`git diff --check` も exit 0。
この確認の直後、main に他 task の進捗更新が 1 件増えたため再度 rebase した（コードの変更なし、衝突なし）。提出時の HEAD と main の基準は `git merge-base HEAD main`。


### 最後の main 同期後（提出時の HEAD）の検査

- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0（2m25s）。
- `cargo fmt --all -- --check`: exit 0。
- `cargo nextest run --workspace --lib -E 'test(/event_row_schema_matches_committed|cluster_job_wait_event_types_match_their_serde_names|routing_feedback_event_types_match_their_serde_names/)'`: exit 0、3 passed（0.101 s、build 3m06s）。
- `bash scripts/dev/test-affected.sh`: この同期後は未実行。同期前の修正後再実行も枠待ちで中断しており、受け入れ条件 0 は未達。
- 巻き戻しの入れ替え前の失敗は未解決。今回の変更を完了とは報告せず、checkpoint と result の yield に引き継ぐ。

- commit: `phase 1: 最後の main 同期後の検査と未完了の引き継ぎを記録する`。
