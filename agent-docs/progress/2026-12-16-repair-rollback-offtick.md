---
title: 統合の repair の打ち切りの巻き戻しを tick の外の worker へ移し、巻き戻し待ちを DB に置く（ADR tick-git-nfs-stall §27）
tasks: [01M9X57WCTJP45GXBEXFT73AYB]
status: done
updated: 2026-12-16
---
# 統合の repair の打ち切りの巻き戻しを tick の外の worker へ移し、巻き戻し待ちを DB に置く（ADR tick-git-nfs-stall §27）

完了日: 2026-12-16（提出。完了の判定は reviewer）

起点: [2026-12-14-repair-finish-offtick](2026-12-14-repair-finish-offtick.md) の「提案」1（未解決事項「打ち切りの巻き戻し（表の 8e）は tick の thread に
残っている」）。人（rmaeda）が 2026-12-15 15:25Z に提案 1〜4 を起票すると決めた。提案 3（[2026-12-15-offtick-switch-unify](2026-12-15-offtick-switch-unify.md)）と
提案 2（[2026-12-16-repair-finish-git-limit](2026-12-16-repair-finish-git-limit.md)）の後に走った。設計は ADR
[2026-12-13-tick-git-nfs-stall](../adr/2026-12-13-tick-git-nfs-stall.md) §27（末尾に足した新しい節。§18〜§25 の本文は書き換えていない）。

## 結論

- 打ち切りが決まり作業ツリーが repair の前の commit から動いた run の確定は、巻き戻しの git を起こさずに、巻き戻し待ちの印
  `Event::IntegrationRepairRollbackPending { work_unit_id, run_id, reason }` だけを run の終わりの書き込みの transaction（他の unit の決定の止めの判定と
  同じ）に書いて返る。WU と task は `running` のまま。止めたときは今までどおり止める形を書き、巻き戻さない。
- 巻き戻し（`rollback_integration_repair`、§25 の上限つき）は `RepairFinishRuns` の worker（段 `Rollback`）で走り、答えの後に
  `Completion::RepairRollback(FinishedRun)` で同じ入力の確定をやり直す。打ち切りの記録（`IntegrationRepairExhausted`）・`WorkerFinished`・WU と task の
  遷移はこの確定が書く。中身は今までと同じ（巻き戻せたら `(true, Some(before))`、できなければ `(false, None)`）。
- 印は DB にあるので、daemon が入れ替わったら（巻き戻しの前・巻き戻した後で答えを書く前）、次の daemon の孤児の回収（`finalise_from_result_json`）が
  印を見て作業ツリーを読まずに巻き戻しからやり直す。巻き戻した tree を「信じてよい結果」と読まない。
- 作業ツリーに書く巻き戻しは作業ツリーの lock（`<task_dir>/.repair-rollback-<repo>.lock` の `flock`）を持つ 1 本だけ。持った後に DB の待ち
  （WU が `running` で `last_run_id` がこの run）を読み直し、終わっていれば git を起こさない。前の daemon の worker と次の daemon の worker は重ならない
  （ADR §27「巻き戻しの持ち主」）。
- DB の schema は変えていない（migration なし。events の json に新しい `type` が 1 つ増えるだけ）。

## 変えた行（基準 `git merge-base HEAD main`）

- `crates/task-core/src/model/events.rs`: `Event::IntegrationRepairRollbackPending` を足した。
- `crates/task-core/src/execution_plan/scheduling.rs`: `WorkUnitRow::running(units, run_id)`（run を走らせている unit。3 か所の同じ探索を 1 つにした）。
- `crates/task-dispatch/src/repair_finish.rs`: 答えを `Reading::{Tree, RolledBack, Pending}` にした。`rollback_integration_repair` は作業ツリーの lock
  （`hold_worktree`、排他 `flock`）を持ってから `waiting`（`wait_reader`: DB の WU を読む閉包）を読む。`RepairJob::lock`・`RepairJob::in_workspace`
  （task の作業場所から仕事を決める。`repair_wait` から移した）。`RepairFacts::exhaustion` は git を起こさない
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
- 試験: `dispatcher/tests/tick_git_stall_repair_finish/rollback.rs`（新規 3 件）、`limits.rs` の
  `rollback_reads_its_wait_after_holding_the_worktree_lock`（新規）、`repair_finish::tests::restarted_result_rebuilds_a_check_failure_only_from_its_marker`、
  `tick_git_stall_repair_finish/limits.rs` の 2 件の前提（確定の tick が巻き戻す）を §27 の形に直した、`target_sync.rs` の 1 件は消した method の代わりに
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
  回収で requeue になる（ADR §27「入れ替えの後に変わりうるもの」）。
- 止めの判定と印の書き込みの後に決定が来て、答えの後の確定がその決定を見ない（止める形を外す）ことを直接確かめる試験は足していない（判定は
  `rollback_forms` の 1 行。印の transaction の止めの判定は (6) が確かめる）。
- 範囲外（人が起票しないと決めた）: RunEnd の読みの間の lease の延長、§22 の 3 件の試験の tick の間の 10 ms の眠り。

## 提案

1. 入れ替えの後のやり直しで、WU の検査の不合格の記録（cmd・exit・usage）を印に持たせるか（今は理由だけ）。
2. `checkpoint::gather_from` と `commit_work_unit` の git も確定の tick で走る（巻き戻し待ちの確定の 2 回目でも読む。結果は待つ前の checkpoint で
   置き換えて使わない）。tick の外へ移す task の候補。

## 再試行の経過

### attempt 2（2026-12-16）

受け入れ検査が `store::tests::event_row_schema_matches_committed` で落ちた（`docs/api/v1/event.schema.json` の再生成漏れ）。再生成し、task-api の
`query::tests::{cluster_job_wait_event_types_match_their_serde_names, routing_feedback_event_types_match_their_serde_names}` の event の総数の期待値を
92 から 93 にした。main の試験の待機関数（`tick_until`・`tick_until_blocked`）に合わせ、入れ替えの後の dispatcher も `REPAIR_GIT_NEVER_CUT` を使う。
commit: `phase 1: repair rollback の event row schema を再生成し main の試験待機関数に合わせる`・`phase 1: 追加した rollback pending event に API 試験の件数を揃える`・
`phase 1: 巻き戻しの入れ替え試験の失敗と再試行の残件を記録する`・`phase 1: 最後の main 同期後の検査と未完了の引き継ぎを記録する`。

### attempt 3（2026-12-16）: 巻き戻しの持ち主

- 差し戻しの理由: test-affected で `tick_git_stall_repair_finish_rollback_wait_survives_a_replacement_before_the_rollback` が落ちた（記録が
  `(false, None)`）。設計 review は「巻き戻しを今だれが走らせているかが process 内の flight にしか無く、次の daemon が 2 本目の巻き戻しを起こす。
  同じ作業ツリーに 2 つの holder が書く（lease-single-holder）。持ち主を 1 つの正本から決める設計が要る」と判定した。
- 原因: 入れ替えの前の試験は、前の daemon の worker（drop した後も生きている）と新しい daemon の worker の `reset --hard` を `gate.release(2)` で同時に
  通していた。同じ作業ツリーの 2 本の git が `index.lock` を取り合い、片方が失敗する。§27 の「同じ commit への reset なので結果は同じ」は誤り。
- 直し方（ADR §27「巻き戻しの持ち主」と付記）: 巻き戻しは作業ツリーの lock（排他 `flock`）を持つ 1 本だけが書き、持った後に DB の待ちを読み直す。
  lock は持つ process の寿命と一緒に外れ、その process の git の子は `KillMode=control-group` で一緒に止まる。DB の印に持ち主を書く案は、死んだ
  持ち主と生きた git を DB から見分けられないので採らなかった。
- 試験: 入れ替えの前の試験は「前の worker が lock を持つ間（20 tick）、新しい daemon の巻き戻しは git を起こさない」「前の git の後に新しい daemon が
  巻き戻し、記録は `(true, Some(before))`」を確かめる形にした（成否を時刻に依らせない。前の git は gate が開くまで返らない）。lock の単体の試験
  `rollback_reads_its_wait_after_holding_the_worktree_lock` を足した（守る不変条件: lock を持てるまで書かない・持った後に読んだ待ちが終わっていれば
  書かない。§25 の表の試験は lock を持つ者が居ない経路だけを通るので検出できない）。
- 確かめ（作業中、この run の中）:
  - `cargo nextest run -p task-dispatch --lib --stress-count 30 -E 'test(/tick_git_stall_repair_finish::rollback::|rollback_reads_its_wait_after_holding/)'`:
    30/30 iterations passed（4 件 × 30 回）。直す前は入れ替えの前の試験が 30 回中 11 回落ちていた（設計 review の記録）。
  - 変異（`rollback_integration_repair` で `hold_worktree` を呼ばず `waiting` を読まない）: `rollback_reads_its_wait_after_holding_the_worktree_lock`
    （`limits.rs:197`、作業ツリーが `before` に動いた）と入れ替えの前の試験（lock を持つ者が居ない）の 2 件が落ちた。戻した後は通る。
  - `cargo nextest run -p task-dispatch --lib -E 'test(/tick_git_stall_repair_finish|needed_before_hold_race_run_end_repair_untrusted|integration_repair_exhausted_|restarted_result_rebuilds|untaken_answer_is_dropped/)'`:
    17 passed。
- dispatcher module の行: `repair_wait` の作業場所の探索を `RepairJob::in_workspace` に移し、`worker_finish.rs` はこの attempt で 4 行足して 9 行消した。
- commit: `repair-rollback-offtick fix: 巻き戻しの持ち主を作業ツリーの lock（flock）にし、持った後に DB の待ちを読み直す。入れ替えの前後の 2 本の巻き戻しが同じ作業ツリーに重ならない`、
  `repair-rollback-offtick record: 巻き戻しの持ち主の決定と再試行の結果を ADR §27 と進捗に書く`。

### main の取り込みと節の番号

- 作業の始めに main（`selfdeploy-tests-auto record: 進捗（経路一覧・設計の決定・提出時の HEAD の検査）`）を rebase で取り込んだ（衝突なし）。
- 提出の前に main が `eval-prep-mark record: main の ADR tick-git-nfs-stall §25（repair-finish-git-limit）と節の番号が重なったので…` まで進み、ADR の §26 を
  eval-prep-mark が使った。rebase の衝突は ADR の 1 file だけで、main の側（§25 の付記と §26 eval-prep-mark）を全文残し、この task の節を末尾の
  §27 にした（本文は番号のほか変えていない）。この task の code の注釈・event の doc（`docs/api/v1/*.schema.json`・`web/api/generated/schema.json` に写る）・
  進捗の参照も §27 に直した（commit `repair-rollback-offtick record: main の ADR §26（eval-prep-mark）と番号が重なったので、この task の節と参照を §27 にする`）。
  この run の始めの test-affected（12:09〜12:40Z、exit 0、nextest 9341 件 passed / 35 skipped、976.942 s）はこの取り込みの前の HEAD のもので、下に
  取り込みの後の結果を書く。

## 提出時の HEAD の検査

基準は `git merge-base HEAD main`（提出時の main の先頭と同じ）。

（提出の直前に記入する）

- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0。`cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check`: exit 0。
- `sh scripts/dev/progress-index.sh --check`: ok。`node web/scripts/gen-types.mjs --check`: exit 0（§27 への書き換えの後も生成物と一致）。
- `bash scripts/dev/test-affected.sh`（12:47〜13:32Z、`timeout 2700`）: exit 124。repo-health は `verdict=pass`（new=0・worsened=0）、web の typecheck と unit は
  fail 0、ts-verify は 20 passed。その後の Rust の試験は host の検査の枠 2 本が他の task（test-affected と review）で埋まり、枠を待ったまま上限に達した
  （log の `check-slot: 枠を待つ`）。Rust の試験は始まっていない。取り込みの前の HEAD では同じ script が exit 0（nextest 9341 passed）。取り込んだ main の
  変更（eval-prep-mark）とこの task の code は重なる file が無い。取り込みの後の完走は未確認（reviewer の再実行に委ねる）。
- 作業中の関係試験（取り込みの前）: rollback の 4 件の 30 回の stress は全て pass。関係する 17 件は pass。

## 状態

実装・試験・ADR §27・進捗は commit 済み。完了は reviewer と決定的な検査が決める。
