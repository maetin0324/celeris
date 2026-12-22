---
title: 再起動・割り込みで中断した run の usage を記録し、費用不明に数える範囲を狭める（soak の提案 (i)）
tasks: [01MAFBM9QEZ98AWSMXGXNWA1MQ]
status: done
updated: 2026-12-22
---
# 再起動・割り込みで中断した run の usage を記録し、費用不明に数える範囲を狭める（soak の提案 (i)）

完了日: 2026-12-22

## 結論
- 中断までに harness が報告した usage（runs 索引の途中の累積）は、その run の費用として数える（費用の下限を確定の費用にする）。
  daemon が何も知らない run は今までどおり費用不明に数えて止める。決定と根拠は ADR 2026-11-06-budget-usd-caps の付記 2026-12-22 A1〜A5。
  不変条件 `budget-unknown-cost-stops` の意味（usage の無い終わった run は止める）は変えていないので、人の決定は求めていない。
- 実装は、run を閉じる `WorkerFinished` が usage を持たないときに、runs の行の途中の usage を同じ transaction で event に入れて追記する
  1 か所（`task_core::execution_plan::close_run_row_tx`）。停止・orphan_takeover・コメントの割り込み・drain・`abort_stale_runs`・R6-1 の全部が通る。
- 予算の判定（`project_run_usage_between`・`adopted_totals`・`tree_counters`）は前から runs 索引を読んでいて、行の途中の usage は既知の費用に
  数えていた。この変更で events（正本）にも同じ値が残り、events と runs 索引と replay の行が食い違わなくなる。
- soak の 11 件は stub の harness が途中の usage を出さない（下の「調べ」2）ので、この変更の後も費用不明に数える。
- 提案 (ii)（人が上限を引き上げて mode を置き直したときに費用不明を解く経路）はしていない（付記 A5）。

## 設計 brief（実装の前に書いた。決定は ADR 2026-11-06-budget-usd-caps の付記 2026-12-22 A1〜A5）
1. 根本原因: run を中断で閉じる経路（daemon の停止 `Dispatcher::record_shutdown_interrupt`、orphan_takeover の
   `run_supervisor::reclaim_verdict`・`leases.rs`、コメントの割り込み `task_ops::comment::plan_human_comment`）は
   `WorkerFinished{usage: None}` を書く。harness が途中で報告した累積の usage は runs 索引の `usage_json` にだけあり
   （`run_index_progress_usage`、ADR 2026-10-20-mlsys-main2-fixes D1-3）、`close_run_row_for_event_tx` の `COALESCE` で行に残る。
   予算は runs 索引を読むので、この値は既に既知の費用として数えている。症状は記録の側に出ている: events に usage が無く、
   events を読む者（replay の `rebuild_work_units_and_runs`、events から数えた「usage 無しの run」の件数）は費用不明に見える。
   events（正本）と runs 索引（派生）が同じ run の usage で食い違う。daemon が何も知らない run（途中の usage を送らない harness。
   soak の stub はこれ）は、どの経路でも usage 無しで閉じる。
2. 責務 owner: `WorkerFinished` で runs 索引の行を閉じる `SqliteStore::close_run_row_for_event_tx` と、その呼び出し元の
   `SqliteStore::append_event_tx_at`（`crates/task-core/src/store/events.rs`。events の挿入はここ 1 か所）。
   中断の全経路はここを通る。費用の数え方の owner は `task_ops::project_budget`（判定の式は変えない）。
3. 既存の再利用先: runs 索引の `usage_json`（途中の usage の置き場）、`close_run_row_for_event_tx` の行の条件（`status = 'running'`）、
   `ProjectRunUsage`・`adopted_totals`・`budget_cost`（予算の読み）。試験は `dispatcher/tests/orphan_takeover.rs` の
   `running_orphan`・`new_active`・`slow_adapter`、`project_budget/decision_loop_tests.rs` の adopt の結び付けを使う。
4. 選択肢: (A) 下限を確定の費用として数える（採用。根拠は ADR 付記 A1）。(B) 下限に余裕を足す（足す量の根拠が無い）。
   (C) 下限を足したうえで費用不明にも数える（昇格のたびに止まり、claude-code の run では止まる範囲が今より広がる）。
   記録の場所は、(1) store の append の 1 か所で行の値を event に入れる（採用。同じ transaction で読むので途中の値と食い違わず、
   全経路に効く）、(2) 経路ごとに `run_index_get` で読んで `run_end_record` に渡す（3〜6 か所に同じ読みを重ね、コメントの経路は
   transaction の外で読むので、読んだ後の途中の値を古い値で上書きしうる）。
5. 新しい状態・分岐・fallback・port: 状態・fallback・port は無し。分岐は 1 つ（`append_event_tx_at` の中で、usage の無い
   `WorkerFinished` のときだけ runs の行を読む）。不変条件 `budget-unknown-cost-stops` の意味は変えない（費用不明でも止めない場合を
   足さない。usage を記録した run は ADR D2-3 の定義で既に費用不明ではない）ので、人の決定は要らないと判断した。
6. 撤去対象: 無し（旧い経路を置き換えない。ADR 2026-12-09 D2 の「起動した後に止めた run は従来どおり費用不明」は、
   ADR 2026-11-06 の付記 A1 が途中の usage のある run について上書きする）。
7. 不変条件と試験: (a) 中断までに報告された usage が停止・orphan_takeover・コメントの各経路で event と runs の行に残り、
   `usd_unknown_runs` 0・`self_improvement_within` が `Within` になる。(b) daemon が何も知らない run は event の usage 無しで閉じ、
   `usd_unknown_runs` 1・`UsdUnknown` で止まる。(c) event が usage を持つ閉じ方は変わらない。(d) 既にある event は書き換えない。
   既存の試験は中断の event の usage を見ていない（`orphan_takeover.rs` は outcome と end だけ、`decision_loop_tests.rs` は
   終わった行を直接置くだけ）ので、この食い違いを検出できない。

## 変更
commit（件名。基準は `git merge-base HEAD main`）:
- `phase 1: 中断した run の usage の設計 brief と ADR budget-usd-caps の付記 2026-12-22` — この進捗の設計 brief と ADR の付記 A1〜A5（実装より先）。
- `phase 2: 中断した run の WorkerFinished に、runs 索引の途中の usage を同じ transaction で記録する（停止・orphan_takeover・コメントの試験）`
  — 記録と試験 11 件。
- `phase 2: run の行の閉じ方と usage の記録を store の外の execution_plan::close_run_row_tx に移す（store の責務の増加を止める）`
  — 1 つ前の commit は記録を store（`store/events.rs`）に置き、`test-affected` の repo health `size.responsibility-growth` が 2 件の悪化で
  fail した（module `crates/task-core/src/store` の本体の行 16829 → 16868、閾値 8000。`SqliteStore` の method の数、閾値 60）。
  store の `close_run_row_for_event_tx`（Phase F5-fix3 の行の閉じ方）と記録を `crates/task-core/src/execution_plan/run_close.rs` の
  `close_run_row_tx` に移した（`cluster_job::apply_event_tx` と同じく、event から行を作る処理を store の外に置く）。設計 brief の 2・5 の
  「store の 1 か所」は、この関数 1 か所に読み替える（ADR の付記 A2 に同じことを書いた）。`docs/architecture-map.md` の実行計画の行に足した。
- `phase 3: 進捗に結論・変更・調べ（soak の run・infra・question）・本番への移行・提案を書く` — この進捗。
- `phase 3: close_run_row_tx の誤りを rusqlite::Error にし、execution_plan から store への依存を足さない（deps.cycle）`
  — 移した版は `use crate::store::StoreError` で、repo health の `deps.cycle` が「既存の循環の内部に新しい組 `execution_plan -> store`」で fail した。
  `close_run_row_tx` は `rusqlite::Result` を返し（JSON の失敗は `rusqlite::Error::ToSqlConversionFailure`）、store が `StoreError` に写す。

コード:
- `crates/task-core/src/execution_plan/run_close.rs`（新）: `close_run_row_tx`。`WorkerFinished` で `running` の行を閉じ（status・metrics・
  `finished_at`。`usage_json` は `COALESCE` で途中の値を残す。F5-fix3 と同じ）、event が usage を持たず行が読める `usage_json` を持つなら、
  その値を入れた event を返す。usage のある event・行が無い・閉じている・NULL・読めない値は、渡された event をそのまま返す。
- `crates/task-core/src/store/events.rs`: `append_event_tx_at` が挿入の前に `close_run_row_tx` を呼び、返った event を書く。
  `close_run_row_for_event_tx` を消した（上に移した）。
- 経路ごとの code（`leases.rs`・`run_supervisor.rs`・`task_ops::comment`・`run_settlement.rs`・`project_budget.rs`）は変えていない。

試験（守る不変条件は各 file の先頭に書いた。既存の試験は中断の event の outcome と end だけを見ていて、usage を見ていない）:
- `crates/task-core/src/store/interrupted_usage_tests.rs`（5 件）: 途中の usage が event と行に残る / 途中の usage が無ければ usage 無し /
  読めない `usage_json` は写さない / usage のある event は上書きしない（role・end も保つ）/ 閉じた行と既にある event は書き換えない。
- `crates/task-dispatch/src/dispatcher/tests/interrupted_run_usage.rs`（4 件）: SIGTERM の shutdown（`interrupt_runs_on_shutdown`）と
  次の daemon の orphan_takeover（`running_orphan_with`、`new_active` の tick）のそれぞれで、途中の usage あり → event・行に残り
  `usd_unknown_runs` 0・`usd_micros` 2,500・`self_improvement_within` が `Within`、途中の usage なし → event・行とも usage 無し、
  `usd_unknown_runs` 1・`Exceeded(UsdUnknown)`。案件の task を `adopt` の判断に結び、自己改善の累計の集合に入れて確かめる。
- `crates/task-ops/src/project_budget/decision_loop_tests.rs` に 2 件（`decision_loop_budget_comment_interrupt_*`）: 人のコメントの割り込み
  （`post_human_comment_as`）で、途中の usage あり → event・行に残り、1 日の `usd_unknown_runs` 0・`usd_micros` 2 USD、累計は上限 10 USD で
  `Within`・上限 2 USD で `Exceeded(Usd)`（下限を費用に数える）。途中の usage なし → `usd_unknown_runs` 1・`Exceeded(UsdUnknown)`。
- `crates/task-dispatch/src/dispatcher/tests/orphan_takeover.rs`: `running_orphan` を、保存の前に task を変える `running_orphan_with` に分けた（挙動は同じ）。
- 変更を外す確認: 記録を無効にした build（`with_reported_usage_tx` を呼ばない）で 11 件を流し、「途中の usage あり」の 4 件（store 1・停止 1・
  orphan 1・コメント 1）だけが落ちた。戻して 11 件とも通る（移した後も同じ 11 件を流して通った。下の「証拠」）。

## 調べ（受け入れ条件 5。code と raw・本番 DB の読み取り）
1. op `start` の直前の SIGTERM で interrupted と記録された run `01MA4H4Z6E9W9MFTPXH6GRTE8T`（案件 `01MA4H4YRDWV5D06X3PKV3Y6ER`、`…Y6ER`）が
   `usd_unknown_runs` に数えられなかった理由: 数える範囲の外にあった。数え方の誤りではない。
   - run の開始は 2026-12-18T12:13:39.918Z（ULID の時刻。soak-collect の daemon.log 127 行の SIGTERM と同じ秒）。
   - driver は各案件を cycle の開始からしか snapshot しない（branch `celeris/01MA31V05NQBYER2DMZECMBGCR` の raw で、24 案件とも最初の snapshot の
     秒が `ops.jsonl` の `cycle_start` と同じ）。`…Y6ER` の cycle 17 の開始は t=57600（2026-12-19T04:13:40Z）で、最初の snapshot は
     `snapshots.jsonl` 1775 行。`…Y6ER` の snapshot 105 行は全部 `budget.day` が 2026-12-19。
   - 1 日の予算は run の `started_at` がその UTC 日の中にある run だけを数える（daemon の `usage_on_day`・`project_run_usage_between`、driver の
     `goal_loop.py` の snapshot の `r.started_at LIKE '<day>%'`）。12-18 に始まったこの run は、12-19 の数には入らない。
   - よって 12-18 の `…Y6ER` の `usd_unknown_runs` は snapshot が無く観測していない。soak-collect の「12-18 の間 0 のままだった」は raw の
     snapshot では裏付けられない。直す要は daemon には無い（提案 3 に記録の直しを書いた）。
2. soak の 11 件（TERM 6・KILL 5）が usage 無しになった理由: soak の stub（`scripts/dev/long-horizon-pilot/stub_harness.py`）は usage
   （`STUB_USAGE`）を終わりの行（done・question）にだけ付け、run の途中に `usage_progress` を出さない。中断された run は終わりの行を出す前に
   止められたので、runs の行の `usage_json` は NULL で、daemon は何も知らない。この変更の後も費用不明に数える（付記 A3）。
3. infra で終わった run が usage 無しになる理由（本番の planner run `01MA31V4WWKRDMM3TW9MTAJ64X`、2026-12-17）: dispatcher は
   `WorkerStarted`（adapter・model）を書いた後、harness を起動する前に worktree を用意し（`worker_task.rs` の `worktree prepare`）、
   それが失敗した（`cannot create the git worktree … exit 128`）。`workspace_error_to_adapter`（`dispatcher/workspaces.rs`）は
   `WorkspaceError::Unreachable` だけを `AdapterError::Spawn` にし、他は `AdapterError::Other` にする。`run_end_of`（`health_review/design_gate.rs`）は
   `ended_before_prompt()`（`Spawn` だけ）のときだけ費用 0 の usage を付けるので、この run は usage 無しで閉じ、行に adapter・model があるので
   `COUNTED_TASK_RUN_SQL` に数えられ、費用不明になる。harness を起動していないので実際の費用は 0。直すのは範囲外（提案 1）。
4. question で終わった run が usage 無しになる理由（本番の planner run `01MA05KS5KEBFH27NQJQXSR94C`、2026-12-16）: 当時の本番 release
   9e2d0094f616 の `run_end_of` は `Terminal::Question` の usage を捨てていた（`(Some(RunEnd::Question), format!("question: {text}"), None)`）。
   main の現行（本番 e61db44ff377 を含む）は `Terminal::usage()` で終端の usage を運ぶ（ADR 2026-12-07-goal-loop-real-llm-loop 付記
   2026-12-12（pivot-fix5）D1）ので、新しい question の run には当たらない。この run の runs の行は途中の usage
   （input 30・output 129・cache read 2,016,020・cache creation 203,230）を持ち、予算は既知の費用に数えている。event の usage だけが無い。
5. コメントの割り込みの planner run（本番 `01M9FNCH1NHE5H62XEW8JR9JYA`・`01MACZ3FG2SY4H6TY83A9Q2WPG`）: 行は途中の usage を持ち、event は usage 無し。
   予算は既知の費用に数えている。この変更の後の同じ割り込みは event にも途中の usage が入る。

## 本番への移行
- migration は無い（schema は 130 のまま）。config の欄も変えない。昇格だけで効く。
- 既にある run の記録と events は書き換えない（付記 A4）。予算は runs の行を読むので、既にある run の数え方は昇格の前後で変わらない:
  - 行に途中の usage がある run（上の 4・5 の 3 件など）は、今も既知の費用に数えている。event の usage は無いまま残る。
  - 行に usage が無い run は費用不明のまま。1 日の予算ではその run が始まった UTC 日だけに効き、自己改善の累計では `adopt` の集合に入っていれば残る。
  - 本番 DB の読み取り（2026-12-22 17:4xZ、`sqlite3 -readonly`）: agent-platform 案件（`01M2WTS3DKNZBSZ2JMVB4CZMBW`）の 2026-12-15 以後に始まった
    予算に数える task run（langmem を除く）373 件のうち、行の `usage_json` が NULL のものは 15 件、`WorkerFinished.usage` が null の event を持つものは
    17 件（うち 2 件は行に途中の usage がある）。`objective_decisions` は 0 行、`task_idempotency_keys` の `objective_adopt` は 0 行で、
    自己改善の累計の集合は空だった（この時点で累計の判定に入る usage の無い run は無い）。
  - replay: `replay --check` は runs の行の `usage_json` を比べる（`task_ops::replay::run_field_pairs`）。既にある「行に途中の usage があり、event に usage が無い」
    run は、events から作り直した行（usage 無し）と食い違う見込み（code を読んだ限り。本番 DB で `replay --check` は流していない、未確認）。
    昇格の後に閉じた run は event に同じ値が入るので食い違わない。
- 昇格の後に運用者が確かめる方法（読み取りだけ）: 昇格の再起動・コメントの割り込みで中断した claude-code の run について、event と行の usage を比べる。
  ```sh
  sqlite3 -readonly "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "
  SELECT json_extract(e.json,'$.run_id'), e.ts, json_extract(e.json,'$.usage') IS NOT NULL AS ev_usage, r.usage_json IS NOT NULL AS row_usage
    FROM events e JOIN runs r ON r.run_id = json_extract(e.json,'$.run_id')
   WHERE json_extract(e.json,'$.type')='worker_finished' AND json_extract(e.json,'$.outcome') LIKE 'interrupted:%'
     AND e.ts >= '<昇格の時刻>' ORDER BY e.ts;"
  ```
  期待: 昇格の後の行で `row_usage` が 1 なら `ev_usage` も 1。`row_usage` が 0（daemon が何も知らない run）なら `ev_usage` も 0 で、その案件の
  `GET /api/v1/projects/{id}/controller` の `budget_today.usd_unknown_runs` は 1 以上のまま（fail-closed）。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）
- `cargo nextest run -p task-core -p task-dispatch -p task-ops -E 'test(/interrupted_usage_tests|interrupted_run_usage|decision_loop_budget_|orphan_takeover|replay|runs_index|run_index|close_open_runs|r6_1/)'`
  → 91 passed（移した後の build）。
- 変更を外す確認（上の「試験」）→ 11 件中 4 件 fail、戻して 11 件 pass。
- `bash scripts/dev/test-affected.sh` → exit 0。repo health verdict=pass（fail_grade 0、new 0、worsened 0）、web の型検査と unit 793 passed、
  test-ts-verify 20 passed、`cargo nextest` 9,684 passed・37 skipped（333 binaries）、doc test pass。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → ok。`sh scripts/dev/check-doc-links.sh` → ok。

## 未解決事項
- 実 daemon 全体（soak の driver・本物の claude-code の harness）でこの経路を通した確認はしていない。soak の stub は途中の usage を出さないので、
  soak ではこの経路を通らない（提案 2）。試験は dispatcher の停止・orphan_takeover の経路と task-ops のコメントの経路を一時 SQLite で通した。
- 本番 DB で `celerisctl replay --check` を流していないので、既にある run の usage の食い違いの件数は未確認。
- objective の「本番の終わった run 76 件中 4 件が usage 無し」と同じ範囲は特定できなかった。上の 373 件は数えた範囲が違う。objective の
  「CoS の自己改善の起票が 422 で止まり続ける」は、読み取りの時点で adopt の集合が空だったので、本番では観測していない（未確認）。

## 提案
- 受け入れ条件 5（infra の run）: harness を起動する前に終わった run（worktree の用意の失敗など、`workspace_error_to_adapter` が `AdapterError::Other`
  にする失敗）を、`ended_before_prompt()` と同じく費用 0 の既知の usage で閉じる（ADR 2026-11-06 D2-3 の例外「harness を起動する前に終わった run」に当たる）。
  今は費用不明に数え、予算の上限を持つ案件をその日止める。owner は `AdapterError::ended_before_prompt` と `workspace_error_to_adapter`。
- soak の提案 (i)（goal-loop 項目 6、task 01MA31V05NQB）: soak の stub（`stub_harness.py`）に、worker の run の途中で `usage_progress` の行を出させる。
  今の stub では再起動で中断した run が常に「daemon が何も知らない run」になり、soak がこの付記の経路（A1・A2）を確かめられない。
- soak の記録（task 01MA31V05NQB の soak-collect の「未解決」）: run `01MA4H4Z6E9W9MFTPXH6GRTE8T` は driver の snapshot の範囲外（上の「調べ」1）。
  soak-collect の「12-18 の間 0 のままだった」は raw で裏付けられないので、次に soak の記録を直すときに「観測していない」に改める。
