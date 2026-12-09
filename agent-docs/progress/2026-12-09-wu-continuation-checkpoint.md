---
title: 回収した作業単位の continuation の run に、前の run の checkpoint が渡らない不具合を直す
tasks: [01M9E8CT4JFYEM0D89KZ5CB6Y6]
status: running
updated: 2026-12-09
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

## 未解決

- `planner_budget::review_fail_replan_planner_gets_the_planner_budget` が全体の実行で落ちることがある（この task の範囲外）。
- ADR 2026-12-09-wu-continuation-checkpoint D2 の「残る隙間」: replan の後の最初の試行が run の行を書く前に落ち、その後の
  試行が回収されると、replan の前の最も新しい行（`seq` が小さく checkpoint を持つ）が窓に入りうる。閉じるには窓の始まりを
  記録する新しい状態が要るので、この task では足さない。

## 提案
