---
title: 回収した作業単位の continuation の run に、前の run の checkpoint が渡らない不具合を直す
tasks: [01M9E8CT4JFYEM0D89KZ5CB6Y6]
status: running
updated: 2026-12-10
---
# 回収した作業単位の continuation の run に、前の run の checkpoint が渡らない不具合を直す

task 01M9E8CT4JFYEM0D89KZ5CB6Y6。人（rmaeda）の依頼（2026-12-09 20:34Z、operator が取り次ぎ）で、
`agent-docs/progress/2026-12-09-needed-before-hold-paths.md` の「提案」3 を実装する。基準は `git merge-base HEAD main`
（WU は `$CELERIS_WU_BASE`）。

## unit repro

直す前の今の code（crates/ の本体は変えていない）で、回収と credential の再開の後の continuation の run に checkpoint が
渡らないことを決定的な試験で再現した。試験は `crates/task-dispatch/src/dispatcher/tests/wu_continuation_checkpoint.rs`
（`tests/mod.rs` に登録）。一時 file の DB、`RunContext` を記録して終わらない probe の worker、store に直接組んだ run の
履歴、credential は `credential_e2e::E2e` の注入時計と mock 検証（`Scripted`）を使う。実 LLM・sleep・壁時計の待ちは
使わない（`tokio::time::timeout` は worker の起動を待つ上限だけ）。

### 守る不変条件

- どれかの run が checkpoint を残した unit が `needs_continuation` に戻ったら、次の continuation の run の前置き
  （`RunContext.continuation`）に、checkpoint を持つ前の run の checkpoint が入る。
- checkpoint を残した run の無い unit の回収は `ready` に戻り、次の run に前置きは無い。
- 最後の run が checkpoint を持つ通常の continuation（yield → `needs_continuation`）の前置きは今のまま（その checkpoint、`run_seq` = 2）。
- checkpoint の無い unit の credential の再開は `ready` に戻る。

### 既存の試験が検出できない理由

- `orphan_work_units::restart_with_checkpoint_preserves_continuation_and_counters` は回収の後の unit の状態と計数
  （`runs`・`retries`・`continuations`）だけを見て、再 dispatch した run の `RunContext.continuation` を見ない。
- `work_units::a_work_unit_yield_continues_with_a_checkpoint_scoped_to_that_work_unit` は最後の run が checkpoint を持つ
  通常の continuation だけを通る。
- `tree_decisions::needed_before_hold::needed_before_hold_reclaimed_run` は、答えの後の run の前置きが空になることを
  「範囲外」とコメントに書き、assert しない。
- credential の試験（`credential_e2e`・`credential_resume`）は checkpoint を持たない unit しか待たせない。

### 試験

| 試験 | 形 | 直す前 |
|---|---|---|
| `wu_cp_repro_reclaimed_continuation_gets_the_earlier_checkpoint` | (1) run 1 が checkpoint を残して yield（`continuations = 1`）→ run 2（continuation）が checkpoint 無しで `cancelled` → 割り込みで lease を外し `reconcile_ownerless_runs` が回収（遷移の reason `restart_reconcile` を assert）→ `needs_continuation`（`runs = 2`、`continuations = 1`）→ 次の run の前置きに run 1 の checkpoint | 落ちる |
| `wu_cp_repro_reclaimed_with_zero_continuations_gets_the_checkpoint` | (2) `restart_with_checkpoint` の形: run 1 が checkpoint を残して `cancelled`、`continuations = 0` のまま回収 → `needs_continuation` → 次の run の前置きにその checkpoint | 落ちる |
| `wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint` | (3) run 1 が checkpoint を残して yield した `needs_continuation` の unit を credential の gate（`credential_gate_hold`）で `blocked(waiting_for_auth)` → secret を置き mock 検証で再開 → `needs_continuation` に戻り、次の run の前置きに run 1 の checkpoint | 落ちる |
| `wu_cp_keep_reclaim_without_checkpoint_is_ready_without_prefix` | checkpoint の無い run 1 の回収 → `ready`（`restart_reconcile`）→ 次の run に前置き無し | 通る |
| `wu_cp_keep_yield_continuation_carries_the_last_checkpoint` | 最後の run が checkpoint を持つ通常の continuation → 前置きにその checkpoint、`run_seq` = 2 | 通る |
| `wu_cp_keep_credential_resume_without_checkpoint_is_ready` | checkpoint の無い unit の credential の再開 → `ready`、`blocked_reason` 無し → 次の run に前置き無し | 通る |

### 直す前の失敗の出力

`cargo nextest run -p task-dispatch --lib -E 'test(wu_cp_)' --no-fail-fast` → exit 100（6 tests run: 3 passed, 3 failed）。
build は通る。落ちた assert（行は `wu_continuation_checkpoint.rs`）:

- (1) `wu_cp_repro_reclaimed_continuation_gets_the_earlier_checkpoint` — 274 行
  `assertion left == right failed: the continuation after the reclaim carries run 1's checkpoint`、
  `left: None`、`right: Some(Array [String("run 1 の成果")])`。その前の assert（回収の reason が `restart_reconcile`、
  回収の後が `(NeedsContinuation, 2, 1)`）は通る。
- (2) `wu_cp_repro_reclaimed_with_zero_continuations_gets_the_checkpoint` — 302 行
  `the continuation after the reclaim carries the checkpoint`、`left: None`、`right: Some(Array [String("run 1 の成果")])`。
  回収の後が `(NeedsContinuation, 1, 0)` の assert は通る。
- (3) `wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint` — 375 行
  `the credential resume returns to needs_continuation and the run carries run 1's checkpoint`、
  `left: (Ready, None)`、`right: (NeedsContinuation, Some(Array [String("run 1 の成果")]))`。

### 原因（fix の unit への引き継ぎ）

- (1) `Dispatcher::work_unit_continuation_context`（`crates/task-dispatch/src/dispatcher/work_units.rs`）は最後の run
  （`runs_for_work_unit` の最後）の checkpoint しか読まない（`last.checkpoint.clone()?`）。`SqliteStore::recover_work_unit`
  （`crates/task-core/src/store/execution/work_units.rs`）は「どれかの run に `checkpoint_json` がある」で
  `needs_continuation` を選ぶ。回収した run（最後の run）が checkpoint を持たないと、`needs_continuation` なのに前置きが空になる。
- (2) 同じ関数は `wu.continuations == 0` かつ最後の run が `waiting` でなければ前置きを作らない。回収は `continuations` を
  増やさないので、最初の run が checkpoint を残して止まった unit は `needs_continuation` に戻っても前置きが空になる。
- (3) は下の「credential の再開の確かめた結果」。

### credential の再開の確かめた結果

食い違いはある。(3) は `wu_cp_keep_` ではなく `wu_cp_repro_` の試験にした。

- `credential_resume::requeue_work_unit` は `work_units.last_checkpoint_run_id` の有無で `needs_continuation` / `ready` を選ぶ。
  (3) の試験は、run 1 が checkpoint を残して yield した後でも、gate で止めた直後の unit の `last_checkpoint_run_id` が `None`
  であることを assert し、この assert は通る（writer が無いという `crates/task-ops/src/replay.rs` の doc の記述どおり。
  `grep -rn last_checkpoint_run_id crates/` でも、この欄に代入するのは `WorkUnitRow::new` の `None`、replan の持ち越し
（`crates/task-ops/src/execution.rs`）と replay（`crates/task-ops/src/replay.rs`）の `None` だけで、`Some` を書く経路は無い。
読む側は `requeue_work_unit` のほかに `crates/task-ops/src/view.rs`（画面の表示）と `crates/task-api/src/types.rs`（API の欄）がある）。
- そのため checkpoint を持つ `needs_continuation` の unit は再開で `ready` に戻る。`start_work_unit_run` は
  `wu.status == NeedsContinuation`（または auto_leaf）のときだけ `work_unit_continuation_context` を呼ぶので、`ready` から
  起きた run の前置きは空になる（試験の出力 `left: (Ready, None)`）。回収の (1)(2) と同じく、`needs_continuation` を選ぶ条件と
  前置きが読む checkpoint が runs の正本から導かれていないことが原因。

### 回帰の試験

`cargo nextest run -p task-dispatch --lib -E '(test(wu_cp_keep_) | test(needed_before_hold_) | test(/orphan_work_units::/) | test(/credential_e2e::/) | test(/credential_resume::/))' --no-fail-fast`
→ exit 0（56 tests run: 56 passed）。`wu_cp_repro_` を含めた同じ群は 59 件中 56 passed、3 failed（落ちたのは `wu_cp_repro_` の 3 件だけ）、exit 100。

### 検査（提出時の HEAD で実行）

- `cargo fmt --all -- --check` → exit 0
- `cargo clippy --workspace -- -D warnings` → exit 0
- `bash scripts/dev/test-affected.sh`（対象 crate: celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）→ exit 100。
  4123 tests run: 4119 passed、4 failed、11 skipped。落ちたのは `wu_cp_repro_` の 3 件（設計どおり。この unit の受け入れ条件 0）と
  `dispatcher::tests::planner_budget::review_fail_replan_planner_gets_the_planner_budget`（`left: (20, 1200)`、`right: (30, 1800)`）。
  後者はこの unit が触れていない試験で、単独で 3 回流すと 3 回とも通る
  （`cargo nextest run -p task-dispatch --lib -E 'test(=dispatcher::tests::planner_budget::review_fail_replan_planner_gets_the_planner_budget)'` → exit 0 ×3）。
  全体の実行の負荷の下でだけ落ちる既知の flake（未修正）。
- crates/ の本体の差分: `git diff --stat $CELERIS_WU_BASE -- crates/` は `crates/task-dispatch/src/dispatcher/tests/` の 2 file
  （`mod.rs` の登録 3 行と新しい `wu_continuation_checkpoint.rs`）だけ。

### 変更

- `test: 回収・credential の再開の後の continuation の checkpoint の再現` — 上の 6 件の試験を足した（試験だけ）。

## unit fix

設計は [ADR 2026-12-09-wu-continuation-checkpoint](../adr/2026-12-09-wu-continuation-checkpoint.md)。unit adr は ADR とこの節の
brief・adr を書いた（code は変えていない）。実装は unit store（task-core）と unit dispatch（task-dispatch）が続ける。

### brief

1. **根本原因**: checkpoint の正本は `runs.checkpoint_json` なのに、3 つの読み手が別の材料で checkpoint の有無を決めている。
   `recover_work_unit` は unit のどれかの run（replan の前も含む）、`work_unit_continuation_context` は最後の run だけ
   （かつ `continuations > 0` か wait の後だけ）、`credential_resume::requeue_work_unit` は writer の無い列
   `work_units.last_checkpoint_run_id`（常に NULL）を読む。症状は continuation の run の前置き（`RunContext.continuation`）が
   空になること（「## unit repro」の 3 件）。
2. **責務 owner**: 導出は task-core の store（`crates/task-core/src/store/execution/`。`runs` と `work_units` の行を持つ）。
   前置きの組み立ては task-dispatch の `Dispatcher::work_unit_continuation_context`。`credential_resume.rs` は導出値を読むだけで
   変えない。
3. **既存の再利用先**: `runs_for_work_unit`（窓の行の読み取り。並びを ADR D2 に揃える）、`WorkUnitRow.last_checkpoint_run_id`
   （欄と API の欄・画面の表示をそのまま使い、値を導出値にする）、試験の道具は `dispatcher/tests/wu_continuation_checkpoint.rs`・
   `orphan_work_units.rs`・`credential_e2e::E2e`。
4. **選択肢**: A（`runs.checkpoint_json` を正本に「現在の窓の checkpoint を持つ最後の run」を store の導出 1 つで出し、SELECT が
   `WorkUnitRow.last_checkpoint_run_id` に入れる）を採る。B（列に writer を足す）は run の終わり・回収・replan・replay の全部に
   書き込みを足し、`runs.checkpoint_json` と列の 2 つが正本になるので採らない（規約 4）。C（`work_unit_continuation_context`
   だけ全 run を探す）は credential の再開（列を読む）と D17（replan の前の run を数えない）を覆わず、`recover_work_unit` との
   食い違いも残るので採らない。窓の案の比較は下の「### adr」。
5. **新しい状態・分岐・fallback・port**: 新しい状態は無い（列を消して導出に替える）。分岐は 2 つ: 窓の上限を
   `last_run_id` の行が無いときに 1 減らす（隙間の扱い）、`work_unit_continuation_context` が `needs_continuation` の unit に
   `continuations = 0` でも前置きを渡す。fallback・port は無し。
6. **撤去対象**: 列 `work_units.last_checkpoint_run_id`（新しい migration で DROP COLUMN）、INSERT・UPDATE の bind、
   replan（`crates/task-ops/src/execution.rs`）と replay（`crates/task-ops/src/replay.rs`）の `= None`、`replay.rs` の「未配線」の
   doc、`recover_work_unit` の独自の `EXISTS`、`work_unit_continuation_context` の最後の run だけを読む `last.checkpoint.clone()?`、
   `needed_before_hold_reclaimed_run` の「前置きは空（範囲外）」の注記、repro の試験の `None` の assert（`Some(run1)` に替える）。
7. **不変条件と試験**: checkpoint を持つ窓の run がある unit が `needs_continuation` に戻ったら、次の run の前置きにその
   checkpoint が入る（`wu_cp_repro_` 3 件）。replan の前の run の checkpoint は新しい版の unit に渡らず、回収・credential の
   再開は `ready` に戻る（`wu_cp_keep_replan_`）。checkpoint の無い unit の回収・credential の再開は `ready`、最後の run が
   checkpoint を持つ通常の continuation は今の前置き（`wu_cp_keep_` 3 件）。窓の規則（隙間・同値・空の窓）は task-core の
   `last_checkpoint_run_` の試験。待ちの規則・lease・credential の class は変えない（`needed_before_hold_`・`orphan_work_units::`・
   `credential_e2e::`・`credential_resume::` などが通る）。

### adr

窓の決め方（ADR D2）の要点:

- ADR-0072 D17 の replan は `work_units.runs` を 0 に戻し、`last_run_id` を落とす。run の行は残る。run の開始は
  (1) `runs + 1` と `last_run_id`（`acquire_work_unit_lease` か `work_unit_transition`）、(2) `run_index_start`
  （`seq = ` (1) の後の `runs`）の 2 つの書き込みで、間で落ちると「`runs` は増えたが行が無い」隙間ができる。
- `work_unit_id` を持つ行を書く経路は `start_work_unit_run` の `run_index_start` と replay の `runs_replace` の 2 つだけで、
  どちらも窓の i 番目の試行に `seq = i` を付ける（replan で 1 から数え直す）。
- 件数の窓（最後の `runs` 件）は隙間で replan の前の行を含む。時刻の窓（計画の採用より後に始まった run）は別の書き込みの
  壁時計を比べ、RFC 3339 の文字列を比べられず、固定の `started_at` を持つ既存の試験の前提を崩す。どちらも採らない。
- 採用: 行を `started_at`（同じなら `seq`）の順に並べ、上限 `k = runs`（`last_run_id` の行が無ければ `runs − 1`）から、新しい
  方へ遡って `seq` が k 以下で 1 つ新しい行の `seq` より小さい間を窓にする。導出値は窓の中で checkpoint を持つ最も新しい run。
- 最新の試行の行が無い隙間（落ちた直後の回収）は `last_run_id` で正しく扱う。残る隙間（replan の後の最初の試行の行が無く、
  replan の前の最も新しい行の `seq` が窓の最初の行の `seq` より小さく、その古い行が checkpoint を持つ）は受け入れ、
  「## 未解決」に書く。
- `work_unit_continuation_context` は、導出値があり、`continuations > 0`・窓の最も新しい行が `waiting`・unit が
  `needs_continuation` のどれかのときに前置きを渡す（auto-leaf と wait の後は今と同じ）。checkpoint は導出値の run、
  `previous_end` は窓の最も新しい行、`prior_runs` は窓の行、`run_seq` は `runs + 1`。
- 列 `work_units.last_checkpoint_run_id` は writer が無く全行 NULL（grep の結果は ADR D5）。人が本番で消す前に
  `SELECT count(*) FROM work_units WHERE last_checkpoint_run_id IS NOT NULL;` が 0 であることを確かめる。API の欄は残り、
  値は導出値になる。

### store

unit store（task-core・task-ops）。導出を store に 1 つ置き、SELECT と `recover_work_unit` をそれに揃え、列を消した。
task-dispatch は変えていない（unit dispatch が続ける）。

直した箇所:

- `crates/task-core/src/execution_plan/scheduling.rs`: ADR D2 の窓と D1 の導出値を決める純粋な関数（`pub`、
  `task_core::execution_plan` から出る）。`CheckpointWindowRun`（`run_id`・`seq`・`has_checkpoint`）、
  `checkpoint_window_start`（上限 `k = runs`、`last_run_id` の行が無ければ `runs - 1`。新しい行から `seq` が k 以下で
  1 つ新しい行の `seq` より小さい間）、`last_checkpoint_run_id`（窓の中で checkpoint を持つ最も新しい行）、窓の行の一覧
  `checkpoint_window(&WorkUnitRow, Vec<RunRow>) -> Vec<RunRow>`（同じ `checkpoint_window_start` を使う。unit dispatch は
  `checkpoint_window(&wu, store.runs_for_work_unit(&wu.id)?)` で前置きの `prior_runs`・`previous_end` を作る）。
- `crates/task-core/src/store/execution/checkpoint_window.rs`（新規）: work_units を読む SELECT の唯一の形
  `select_work_units(conn, filter, args)`（列の一覧はここだけ）と 1 行版 `select_work_unit(conn, id, task_id)`、導出の読む部分
  `with_last_checkpoint_run_id(conn, wu)`（同じ接続で `runs` の `run_id, seq, checkpoint_json IS NOT NULL` を
  `started_at, seq` の順に読み、`last_checkpoint_run_id` で `WorkUnitRow.last_checkpoint_run_id` を入れる）。どれも
  `pub(in crate::store)` の自由関数で、`SqliteStore` の method は増やしていない。`runs` は外の SELECT が行を返している間
  （外の文が終わるまで続く暗黙の読み取り transaction、または呼び出し側の transaction）に読むので、unit の行と同じ snapshot。
- `store/execution/work_units.rs`: `work_units_for`・`work_unit_get`・`acquire_work_unit_lease` の読み直しが
  `select_work_units`／`select_work_unit` を通す。`recover_work_unit` は独自の `EXISTS (... checkpoint_json IS NOT NULL)` を
  消し、同じ transaction で `with_last_checkpoint_run_id(expected)` の値で `needs_continuation` / `ready` を選ぶ。
  `insert_work_unit_tx`・`update_work_unit_tx` から列と bind を消し、`row_to_work_unit` の列の番号を詰めた（欄は `None` で
  組み、`select_work_units` が導出値を入れる）。
- `store/execution/tree.rs`: `tree_child_create` と木の取り込みの 2 つの SELECT も `select_work_unit` を通す。
- `store/execution/runs.rs`: `runs_for_work_unit` の並びを `started_at ASC, seq ASC`（ADR D2 の並び）にした。
- `crates/task-core/migrations/0128_drop_work_unit_last_checkpoint_run_id.sql`（`ALTER TABLE work_units DROP COLUMN
  last_checkpoint_run_id`）、`migration_registry.rs` に登録、`store/migrations.rs` の `SCHEMA_VERSION` を 128 にした。
- `crates/task-core/src/execution_plan/scheduling.rs`: `WorkUnitRow.last_checkpoint_run_id` の doc を「列を持たない読み取り
  専用の導出値」にした。
- repo health（`bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"`）: 1 回目の run の形（純粋な部分も store に置き、
  `SqliteStore` の method 3 つ）は `size.responsibility-growth` の 2 件（`SqliteStore` の method 514 → 517、store の module の
  本体の行 16893 → 16975）で落ちた。2 回目の run で純粋な部分を `execution_plan` に移し、読む部分を自由関数にし、5 つの
  SELECT の列の一覧を `select_work_units` の 1 か所に寄せた。method は 514 のまま、store の行は base を超えない。
- `crates/task-ops/src/execution.rs`（replan の持ち越し）と `replay.rs`（再構築の replan）の `= None` を消した。`replay.rs` の
  `rebuild_work_units_and_runs` の doc の「未配線」を、欄が導出値で replay は書かない（`wu_field_pairs` は比べない）ことに
  書き直した（`runs.session_id` の「未配線」は残る）。
- 版 127 を固定していた試験を 128 にし、新しい DB を巻き戻して古い DB を模す試験に、0126 の前例と同じく
  `ALTER TABLE work_units ADD COLUMN last_checkpoint_run_id TEXT` を足した（`store/tests.rs`・`routing_log_tests.rs`・
  `routing_evidence.rs`・`route_records.rs`・`roadmap_tests.rs`・`script_domains_tests.rs`、範囲の外の `delivery.rs`・
  `cron/store_tests.rs`・`cluster_job/tests.rs`、`crates/campaign/src/ops_r1_trace.rs` の対応版数に 128）。
- 試験の fixture `store/tests.rs` の `adopt_sample_plan_with_running_task` を `pub(crate)` にした。

試験（`crates/task-core/src/store/execution/checkpoint_window_tests.rs`。名前は `last_checkpoint_run_`）:

| 試験 | 確かめること |
|---|---|
| `last_checkpoint_run_picks_the_newest_checkpoint_in_the_window` | 窓の中で checkpoint を持つ最も新しい run を選ぶ |
| `last_checkpoint_run_is_none_without_a_checkpoint_in_the_window` | checkpoint が無ければ `None` |
| `last_checkpoint_run_excludes_runs_before_the_replan` | replan の直後（`runs = 0`）の窓は空、replan の前の行は窓の外 |
| `last_checkpoint_run_treats_a_missing_latest_attempt_as_a_gap` | `last_run_id` の行が無い隙間（上限 `runs - 1`） |
| `last_checkpoint_run_skips_a_missing_older_attempt` | 窓の中の古い試行の行が無い隙間 |
| `last_checkpoint_run_accepts_the_documented_residual_gap` | ADR D2 の「残る隙間」の挙動を固定する |
| `last_checkpoint_run_select_fills_the_derived_value` | `work_unit_get`・`work_units_for` が導出値を、`checkpoint_window` が同じ窓を出す |
| `last_checkpoint_run_orders_equal_started_at_by_seq` | 同じ `started_at` の行を `seq` の順に並べる（rowid の順に頼らない） |
| `last_checkpoint_run_recover_work_unit_uses_the_derivation` | 回収: checkpoint 無し → `ready`、窓に checkpoint → `needs_continuation`（最後の run が持たなくても、行を書く前に落ちても） |
| `last_checkpoint_run_recover_after_replan_ignores_earlier_checkpoints` | replan の前の run だけが checkpoint を持つ unit の回収は `ready`（旧い `EXISTS` は `needs_continuation` を選んだ） |
| `last_checkpoint_run_column_is_dropped_by_migration_128` | schema 127 の DB に 0128 を当てると列が消え、行は残る |

試験を足す理由: 既存の試験は列 `last_checkpoint_run_id` が常に NULL であること（writer が無い）を前提にしていて、導出値を
読む試験が無い。`recover_work_unit` の試験（`orphan_work_units::`）は「どれかの run に checkpoint」の判定を通るだけで、
replan の前の run・行を書く前に落ちた run・同じ `started_at` を区別しない。窓の規則と列の削除はここでしか確かめられない。

試験の出力（4 回目の run の提出時の HEAD で実行）:

- `cargo nextest run -p task-core -p task-ops -p celeris-campaign --no-fail-fast` → exit 0。3207 tests run: 3207 passed
  （11 slow）、10 skipped。`-E 'test(last_checkpoint_run_) | test(credential_wait::tests::migration_creates_tables_and_version_is_81) | test(ops_r1_trace)'`
  に絞ると 15 tests run: 15 passed（`last_checkpoint_run_` の 11 件、版の固定の試験、`ops_r1_trace` の試験）。
- `cargo check --workspace --tests` → exit 0（警告は vendor の deno_core と `goal_loop_impl_e2e.rs` の既存の 2 件だけ）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- task の受け入れ条件 6 の command（credential・lease の class と `task_ops::decision` の差分、`credential_wait_tests.rs` の
  版の固定 1 行の例外）→ exit 0（差分の一覧も、版の固定以外の行も空）。
- `sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path に `crates/task-dispatch` は無い（`git merge-base HEAD main` からの
  `crates/task-dispatch` の差分は unit repro の試験 2 file だけ）。

2 回目の run の出力（参考。`credential_wait_tests.rs` を直す前）:

- `cargo nextest run -p task-core -p task-ops --no-fail-fast` → exit 100。2226 tests run: 2225 passed、1 failed、1 skipped。
  落ちたのは `store::credential_wait::tests::migration_creates_tables_and_version_is_81`（`left: 128`、`right: 127`）だけ。
- `cargo nextest run -p task-dispatch -p celeris -p celerisctl -p task-api -p celeris-campaign --no-fail-fast -E 'test(wu_cp_) | test(project_evidence_integrity) | test(orphan_work_units::) | test(credential_e2e::) | test(credential_resume::) | test(needed_before_hold_) | test(cluster_job_wait::) | test(continuation_cap::) | test(session_resume::) | test(work_units::) | test(ops_r1_trace) | test(instance_handoff) | test(unpromoted) | test(no_migrate) | test(replay)'`
  → exit 100。205 tests run: 202 passed、3 failed。落ちたのは `wu_cp_repro_` の 3 件だけ（unit dispatch が直す）。
  `wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint` は 369 行の `last_checkpoint_run_id == None` の assert で
  `left: Some("<run 1 の id>")` になった（導出値が run 1 を指す。unit dispatch が `Some(run1)` に替える）。回収の 2 件は前置き
  （`work_unit_continuation_context`）が今のままなので、直す前と同じ assert で落ちる。
- `cargo check --workspace --tests` → exit 0（警告は vendor の deno_core と `goal_loop_impl_e2e.rs` の既存の 2 件だけ）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（verdict=pass、new 0・worsened 0）。
- WU の check の grep（`last_checkpoint_run_id *= *(\?|None)` が無い・`EXISTS (SELECT 1 FROM runs WHERE work_unit_id` が無い・
  `DROP COLUMN last_checkpoint_run_id` の migration がある）→ exit 0。credential・lease の class と `task_ops::decision` の
  `git diff --quiet $(git merge-base HEAD main) -- …` → exit 0。

範囲の衝突（解決済み）:

- 列を消す migration 0128 は `SCHEMA_VERSION` を 128 に上げる。版を固定する試験が credential の class の
  `crates/task-core/src/store/credential_wait_tests.rs:56` にあり、2・3 回目の run の計画では、この 1 行を直すと WU の check
  （credential の class の差分 0）と task の受け入れ条件 3 に反した。3 回目の run は `yield.plan_issue` で計画の直しを申告した
  （そのときの nextest の check は exit 100、2226 tests run: 2225 passed、1 failed。範囲 check は下の 4 file で exit 1）。
- 人の決定 cred-pin の答えは a（人〈rmaeda〉が選び、operator が取り次いだ。2026-12-10 02:43Z）。列を消し、
  `credential_wait_tests.rs` の `assert_eq!(crate::SCHEMA_VERSION, N);` の 1 行だけを例外とする。credential・lease の class と
  `task_ops::decision` の挙動は変えない。task の受け入れ条件（6・7）と目的の「変えないもの」は CoS がこの例外を含む文に書き換えた。
- 4 回目の run の差分（commit「store: credential_wait_tests.rs の版の固定 1 行を migration 0128 の版 128 に合わせる（人の決定 cred-pin a）」）:

  ```diff
  @@ -56 +56 @@ fn migration_creates_tables_and_version_is_81() {
  -    assert_eq!(crate::SCHEMA_VERSION, 127);
  +    assert_eq!(crate::SCHEMA_VERSION, 128);
  ```

  この file のほかの行は変えていない。`grep -rnE 'SCHEMA_VERSION, *1[0-9]{2}|schema_version\(\)[^;]*1[0-9]{2}\)' crates --include=*.rs`
  に 128 以外の版の固定は残っていない。
- 版の固定と巻き戻しの fixture を直した範囲外の 4 file（`crates/task-core/src/delivery.rs`・`crates/task-core/src/cron/store_tests.rs`・
  `crates/task-core/src/cluster_job/tests.rs`・`crates/campaign/src/ops_r1_trace.rs` の対応版数）は計画 v2 の範囲に入った。
- 旧い記述の撤去の記録（commit「adr: ADR-0072 に列 work_units.last_checkpoint_run_id の置き換え（ADR 2026-12-09-wu-continuation-checkpoint）の付記を足す」）:
  `agent-docs/adr/0072-task-execution-decomposition.md` の末尾に節「ADR 2026-12-09-wu-continuation-checkpoint による置き換え
  （2026-12-09）」を足した。D5 の表 `work_units` の列 `last_checkpoint_run_id`（173 行）、「Phase E2b 実装時の逸脱・明確化」の
  「`runs.session_id` と `work_units.last_checkpoint_run_id` は常に `None` にした」（1233〜1236 行）、「Phase E4b 実装時の逸脱・明確化」の
  「『常に `None`』で妥協している」（1421 行）の `last_checkpoint_run_id` の部分が、migration 0128 と `runs.checkpoint_json` からの導出
  で置き換わったことを書いた。既存の 1695 行は変えていない（足す前の file と先頭 1695 行の `diff` が差分 0）。

## 未解決

- `planner_budget::review_fail_replan_planner_gets_the_planner_budget` が全体の実行で落ちることがある（この task の範囲外）。
- （解決済み、2026-12-10）unit store: 列を消す migration の版 128 と、credential の class の試験 `credential_wait_tests.rs` の版 127 の
  固定の衝突。人の決定 cred-pin a でこの 1 行を例外にし、128 に直した（「### store」の「範囲の衝突（解決済み）」）。
- ADR 2026-12-09-wu-continuation-checkpoint D2 の「残る隙間」: replan の後の最初の試行が run の行を書く前に落ち、その後の
  試行が回収されると、replan の前の最も新しい行（`seq` が小さく checkpoint を持つ）が窓に入りうる。閉じるには窓の始まりを
  記録する新しい状態が要るので、この task では足さない。

## 提案

- 版を固定する試験（`assert_eq!(SCHEMA_VERSION, N)`）は migration のたびに範囲外の file（credential の class を含む）を
  書き換えさせる。版の固定を `migration_registry` の最大の版との比較 1 か所に寄せると、migration を足す task が
  無関係の class に触れずに済む（別の task の候補）。
