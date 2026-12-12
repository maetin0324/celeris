---
tasks: [01M9E8CT4JFYEM0D89KZ5CB6Y6, 01M9ECAY8BXEEGTYTSSE4SDXV4]
---
# ADR 2026-12-09: checkpoint を持つ最後の run を runs から 1 つの導出で求め、回収・continuation・credential の再開で同じ値を読む

- 日付: 2026-12-09
- 状態: Accepted
- 関係: [ADR-0072](0072-task-execution-decomposition.md) D5（`runs` 索引）・D9（continuation）・D17（replan の窓）、
  [ADR 2026-11-14-atomic-task-credential-verified](2026-11-14-atomic-task-credential-verified.md)（credential の待ちと resumer の `requeue_work_unit`）。
  待ちの規則（`task_ops::decision::hold`）と dispatch の前の止め直し（`ready_holds`・`rehold_ready`）は変えない。
- task: 01M9E8CT4JFYEM0D89KZ5CB6Y6（`agent-docs/progress/2026-12-09-needed-before-hold-paths.md` の「提案」3）。
  記録は `agent-docs/progress/2026-12-09-wu-continuation-checkpoint.md`。

## 事象と原因

checkpoint を残した run の後に回収された WorkUnit は `needs_continuation` に戻るのに、次の continuation の run の前置き
（`RunContext.continuation`）が空になる。credential の再開では、checkpoint を残した `needs_continuation` の unit が `ready` に
戻り、やはり前置きが空になる。進捗の「## unit repro」の 3 つの試験（`wu_cp_repro_`）が直す前の code で落ちる。

原因は、checkpoint の有無を 3 つの読み手がそれぞれ別の材料から決めていること:

| 読み手 | 今の判定 | 食い違い |
|---|---|---|
| `SqliteStore::recover_work_unit`（`crates/task-core/src/store/execution/work_units.rs`） | `runs` に `work_unit_id` が同じで `checkpoint_json` を持つ行が 1 つでもあれば `needs_continuation` | replan の前の run も数える（D17 の窓を見ない） |
| `Dispatcher::work_unit_continuation_context`（`crates/task-dispatch/src/dispatcher/work_units.rs`） | 最後の run の checkpoint だけを読む。`continuations == 0` かつ最後の run が `waiting` でなければ前置きを作らない | 回収した run（最後の run）は checkpoint を持たないので空になる。回収は `continuations` を増やさないので、最初の run が checkpoint を残して止まった unit も空になる |
| `credential_resume::requeue_work_unit`（`crates/task-dispatch/src/credential_resume.rs`） | 列 `work_units.last_checkpoint_run_id` の有無 | 列に writer が無く常に NULL なので、常に `ready` に戻る |

checkpoint の正本は `runs.checkpoint_json`（`run_index_finish` が run の終わりに書く）なのに、3 つの読み手が同じ正本から同じ
規則で導いていない。

## 決定

### D1. 正本は `runs.checkpoint_json`、導出は store に 1 つ

「unit の現在の窓の run のうち、checkpoint を持つ最も新しい run」を `runs` の行から導く関数を task-core の store に 1 つ置く。
窓は D2 で決める。導出値は次のとおり使う。

- work_units を読む SELECT（`store/execution/work_units.rs` の `work_units_for`・`work_unit_get`・
  `acquire_work_unit_lease` の読み直し、`store/execution/tree.rs` の 2 か所）は、`WorkUnitRow.last_checkpoint_run_id` に
  導出値（run_id、無ければ `None`）を入れる。この欄は読み取り専用の導出値で、INSERT・UPDATE は書かない。メモリで組んだ行
  （`WorkUnitRow::new`・replan・replay の再構築）は store から読み直すまで `None` を持つ。
- `recover_work_unit` は transaction の中で同じ導出を当て、値があれば `needs_continuation`、無ければ `ready` を選ぶ。
  独自の `EXISTS (... checkpoint_json IS NOT NULL)` は消す。
- `work_unit_continuation_context` は導出値が指す run の checkpoint を前置きに入れる（D4）。
- `credential_resume::requeue_work_unit` は変えない。`work_units_for` が入れる導出値を今の `is_some()` で読むので、
  同じ導出で直る。

導出の関数は純粋な部分（窓の行の並び・`work_units.runs`・`work_units.last_run_id` から run_id を返す）と、`runs` から行を
読む部分に分け、純粋な部分を task-core の試験（名前は `last_checkpoint_run_` で始める）で確かめる。窓の行の一覧も同じ
関数から出し、`work_unit_continuation_context` の `prior_runs` と `previous_end` はその一覧から作る（D4）。

### D2. 窓の決め方（ADR-0072 D17 との関係）

ADR-0072 D17 の replan は、未完了で持ち越す unit の `work_units.runs`・`continuations`・`retries` を 0 に戻し、`last_run_id` を
落とす（`crates/task-ops/src/execution.rs`）。run の行は消さないので、持ち越した unit の `runs` には replan の前の行が残る。
D17 は replan の前の run を新しい版の試行に数えないので、replan の前の run の checkpoint を新しい版の continuation に渡さない。

run の開始は 2 つの書き込みに分かれる。

1. `work_units.runs` を 1 足し、`last_run_id` に run_id を書く（v2 の unit は `acquire_work_unit_lease` の transaction、
   それ以外は `start_work_unit_run` の `work_unit_transition`）。
2. `start_work_unit_run` の `run_index_start` が run の行を書く。`seq` は 1. の後の `work_units.runs` と同じ値
   （`seq = wu.runs + 1`。`wu` は 1. の前に読んだ行）。

1. と 2. は別の transaction なので、間で daemon が落ちる・`run_index_start` が失敗すると、`runs` は増えたのに行が無い
「隙間」ができる。daemon が落ちた場合、unit は `running` のまま残り、次の起動の `restart_reconcile` で `recover_work_unit` が
呼ばれる。導出が隙間を扱わなければならないのはこの場面である。

`runs` に `work_unit_id` を持つ行を書く経路は次の 2 つだけ（`grep -rn "run_index_start\|insert_run_row_tx\|INSERT INTO runs"
crates/ --include=*.rs` から試験を除いた結果）。

- `Dispatcher::start_work_unit_run` の `run_index_start`（上の 2.）。
- replay の `runs_replace`（`crates/task-ops/src/replay.rs` の `rebuild_work_units_and_runs` が組んだ行）。dispatch の event
  ごとに `wu.runs += 1` の後で `r.seq = wu.runs` を入れ、replan の `WorkUnitTransitioned{reason: "replan v<n>"}` で
  `runs = 0` に戻すので、`seq` の付け方は 1. 2. と同じになる。

ほかの `run_index_start`（計画の無い task の worker run、planner run、eval の run、試験）は `work_unit_id = None` を書く。
`run_index_finish`・`run_record_selection`・`run_index_progress_usage` は既存の行を更新するだけで、行を足さない。
したがって「窓の中の i 番目の試行の行は `seq = i` を持ち、replan の後の最初の試行は `seq = 1` から数え直す」が成り立つ。

比べた案:

- **件数の窓**: `started_at`（同じなら `seq`）の順で最後の `work_units.runs` 件。D17 の数え方に合うが、隙間があると窓が
  行の欠けた数だけ前に広がり、replan の前の行（checkpoint を持ちうる）を含む。隙間の起きる場面（落ちた直後の回収）で
  D17 を破る。
- **時刻の窓**: `started_at` が今の計画の採用（`execution_plans.created_at`、持ち越した unit は replan で `plan_id` が
  新しい版に替わる）より後の run。隙間を自然に扱うが、別の書き込みで取った壁時計の値どうしを比べる（時計が戻ると窓を
  誤る）。`started_at` は RFC 3339 の文字列で小数部の桁が変わるので文字列のまま比べられない（`…:00Z` は `…:00.5Z` より
  後に並ぶ）。既存の試験の run の行は固定の `started_at`（`2026-12-09T00:00:00Z`）を持ち、計画は試験の実行時刻に採用される
  ので、窓が空になって `wu_cp_repro_` の前提が崩れる。採らない。
- **採用: 件数と `seq` の窓**。次の手順で窓を決める。
  1. unit の行を `started_at` の昇順、同じなら `seq` の昇順に並べる（`runs_for_work_unit` も同じ並びにする）。
  2. 上限 k を決める。`k = work_units.runs`。ただし `work_units.last_run_id` が `Some` で、その run_id の行が無ければ
     `k = runs − 1`（最新の試行は行を持たない隙間）。
  3. 最も新しい行から古い方へ、行の `seq` が k 以下、かつ 1 つ新しい（直前に窓へ入れた）行の `seq` より小さい間だけ
     窓に入れ、条件を外れた最初の行で止める。行は多くても k 件になる。
  4. 導出値は、窓の中で `checkpoint_json` を持つ最も新しい行の run_id。窓に無ければ `None`。

  `work_units.runs = 0`（replan の直後・未着手）なら窓は空で、導出値は `None` になる。

隙間の扱い:

- **最新の試行の行が無い**（落ちた直後の回収）: `last_run_id` は 1. と同じ transaction で書かれるので、その行の有無で
  隙間が分かる。k を 1 減らすので、replan の後の最初の試行が行を持たずに落ちた unit でも、replan の前の行
  （`seq` ≥ 1 > k = 0）は窓に入らず、unit は `ready` に戻る。
- **窓の中の古い試行の行が無い**: 行の欠けた試行は窓の中で飛ばす（残りの行の `seq` は下がり続けるので窓に入る）。
  replan の前の行は、窓の最初の試行（`seq = 1`）の行があれば、その `seq`（≥ 1）が 1 より小さくないので窓に入らない。
- **残る隙間（受け入れる）**: replan の後の最初の試行の行が無く、その後の試行が行を持ち、replan の前の最も新しい行の
  `seq` がその試行の `seq` より小さく、その古い行が checkpoint を持つときだけ、古い行が窓に入る。例: replan の前の
  試行が 1 回だけで checkpoint を残し、replan の後の試行 1 が行を書く前に落ち（回収で `ready`）、試行 2 が checkpoint を
  残さずに回収された。2 つの別の失敗が重なる場合に限られる。これを閉じるには窓の始まりを記録する新しい状態（writer を
  持つ列か event の読み取り）が要り、状態の正本を増やす（規約 4）。この ADR では足さず、進捗の「未解決」に残す。

並びの同値: replan をまたぐ 2 つの行が同じ `started_at` を持つと、`seq` の順では replan の後の `seq = 1` が前の `seq = 2`
より先に並ぶ。本番の `started_at` は run の開始時刻の小数部まで持ち、replan の前の run の終わり・planner の run・replan の
採用が間に入るので同じ値にならない。replan をまたぐ試験は行ごとに違う `started_at` を与える。

### D3. 3 つの読み手は同じ導出を読む

| 読み手 | 読むもの | 直した後の選び方 |
|---|---|---|
| `recover_work_unit` | D1 の関数を transaction の中で当てた値（`expected` の `runs`・`last_run_id` を使う。UPDATE の WHERE が `last_run_id`・`updated_at` で行の不変を確かめる） | 値があれば `needs_continuation`、無ければ `ready`。checkpoint の無い unit の回収は今と同じ `ready` |
| `work_unit_continuation_context` | 渡された `wu.last_checkpoint_run_id`（SELECT が入れた導出値）と、同じ関数の窓の行 | D4 |
| `credential_resume::requeue_work_unit` | `work_units_for` の `last_checkpoint_run_id`（導出値） | 値があれば `needs_continuation`、無ければ `ready`（code は変えない） |

credential の gate（`credential_gate.rs`）は run を始める前の `ready`・`needs_continuation` の unit を `blocked(waiting_for_auth)`
にするので、待っている間に `runs`・`last_run_id`・run の行は増えない。再開の時点の導出値は止めた時点の値と同じになる。

### D4. `work_unit_continuation_context` の前置き

`start_work_unit_run` が呼ぶ条件（`wu.status == NeedsContinuation`、または auto-leaf の unit で `continuations > 0`）は変えない。
関数の中は次のとおりにする。

- **前置きを渡す条件**: 導出値が `Some` で、次のどれかを満たす。
  - `wu.continuations > 0`（yield の後の continuation。auto-leaf もこの条件で今と同じ）。
  - 窓の最も新しい行が `waiting`（cluster job の待ちの後。今と同じ）。
  - `wu.status == NeedsContinuation`（新しい条件。回収は `continuations` を増やさないので、`continuations = 0` でも渡す。
    credential の再開もこの条件で渡る）。
- **checkpoint**: 導出値が指す run の `checkpoint_json`。最後の run だけを読む `last.checkpoint.clone()?` は消す。
  窓の行に導出値の run が無ければ（SELECT と窓の読み取りの間に行が変わった）前置きを作らない。
- **previous_end**: 窓の最も新しい行の終わり方（今の対応: `yielded` → `yielded`、`waiting` → `waiting(cluster_jobs)`、
  ほかは状態の名前）。回収した run なら `cancelled` などになり、checkpoint の run と違ってよい。
- **cluster_jobs**: 窓の最も新しい行が `waiting` のとき、その run の job を読む（今と同じ）。
- **prior_runs**: 窓の行だけを `Run #<seq> <status>` で並べる。replan の前の行は出さない（同じ `seq` が 2 度出ない）。
- **run_seq**: `wu.runs + 1`（今と同じ。次の run の行の `seq` と一致する）。

### D5. 列 `work_units.last_checkpoint_run_id` を消す

列は writer を持たず、全行が NULL である。根拠（`grep -rn "last_checkpoint_run_id" crates/ --include=*.rs`、2026-12-09、この ADR を
書いた時点の tree）:

- 値を作る箇所は `WorkUnitRow::new`（`crates/task-core/src/execution_plan/scheduling.rs`、`None`）、replan の持ち越し
  （`crates/task-ops/src/execution.rs`、`= None`）、replay の再構築（`crates/task-ops/src/replay.rs`、`= None`）だけで、
  `Some` を代入する箇所は無い。
- SQL で書く箇所は `store/execution/work_units.rs` の INSERT と UPDATE（行の値をそのまま bind する）だけ。
- 列を作った `migrations/0026_execution.sql` は既定値も索引も置いていない。ほかの migration は列に触れない。
- 読む箇所は `credential_resume.rs`（D3）、`crates/task-ops/src/view.rs`（画面）、`crates/task-api/src/types.rs`（API の欄）と
  SELECT の各所、試験。ADR-0072 の記録（「`last_checkpoint_run_id` へ代入している箇所はコード全体に無い」）とも一致する。

導出値を正本から出すので、列を残すと状態の正本が 2 つになる。新しい migration で
`ALTER TABLE work_units DROP COLUMN last_checkpoint_run_id` を行い、INSERT・UPDATE の bind と、replan・replay の `= None` を
消す。`replay.rs` の「未配線」の doc は、欄が導出値になったことに書き直す（`wu_field_pairs` は今もこの欄を比べない）。

人が本番で消す前に確かめること（読み取りだけ。値が 0 でなければ release を止め、行の由来を調べる）:

```sql
SELECT count(*) FROM work_units WHERE last_checkpoint_run_id IS NOT NULL;
-- 期待: 0
```

API の欄 `last_checkpoint_run_id`（`task-api` の型と `docs/api/v1` の schema）と画面の表示は残る。値は列ではなく D2 の導出値に
なる（今まで常に `null` だった欄が、checkpoint を持つ窓の run の id を返す）。

### D6. 試験

- task-dispatch の `wu_cp_repro_` 3 件（回収 2 件・credential の再開 1 件）が通る。
  `wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint` の `last_checkpoint_run_id == None` の assert は、
  不具合（writer が無い）を固定していたので、導出値の確かめ（`Some(run1)`）に替える。試験の最後の前置きの assert は
  この値に依る。ほかの assert は変えない。
- 新しい `wu_cp_keep_replan_`（D17）: replan の前の run だけが checkpoint を持つ unit の回収と credential の再開は `ready` に
  戻り、次の run に前置きが無い。
- task-core の導出の試験（`last_checkpoint_run_`）: 窓の中の最も新しい checkpoint、replan で `runs = 0` に戻った後の空の窓、
  最新の試行の行が無い隙間（`last_run_id`）、古い試行の行が無い隙間、`started_at` の同値、checkpoint の無い窓。
- 既存の `wu_cp_keep_`・`needed_before_hold_`・`orphan_work_units::`・`credential_e2e::`・`credential_resume::`・
  `cluster_job_wait::`・`continuation_cap::`・`session_resume::`・replay の試験が通る。

## 変えないもの

- 待ちの規則（`task_ops::decision::hold`）、dispatch の前の止め直し、credential・lease の class の file（`credential_resume.rs`・
  `credential_gate.rs`・`leases.rs` など）。
- checkpoint を残した run の無い unit の回収（`ready`）、最後の run が checkpoint を持つ通常の continuation の前置き。
- `start_work_unit_run` が `work_unit_continuation_context` を呼ぶ条件と、auto-leaf の扱い。

> 付記 2026-12-12（dagbench-stall）: D4 の「前置きを渡す条件」と「cluster_jobs」の条件を [continuation の job の結果を wait 行から導く](2026-12-12-dagbench-notice-after-wait-stall.md) D1・D2 で次のとおり変えた。(1) `cluster_jobs` は「窓の最も新しい行が `waiting`」ではなく、窓の最も新しい行の run_id を持つ `cluster_job_waits` の行（ADR-0090 D2 で unit の遷移と同じ transaction に書かれる）が `waiting` 以外のとき、その行から渡す（`work_unit_cluster_jobs`。読み手は変えない）。`runs.status` は「待ちの後か」の判定に使わない。(2) 前置きを渡す条件に「導出値が `None` でも `cluster_jobs` が `Some`」を足す。このとき `checkpoint` は JSON `null`（worker の `checkpoint_bullets` が「（なし）」を出す）。導出値が `Some` のときの checkpoint の読み方（窓の中の導出値の run の `checkpoint_json`。窓に無ければ前置きを作らない）は変えない。(3) `previous_end` は `cluster_jobs` が `Some` なら `"waiting(cluster_jobs)"`、それ以外は今までどおり窓の最も新しい行の状態。`prior_runs` は変えない（索引の値のまま。失われた run は `Run #<seq> cancelled` と出る）。理由: 待ちの run の終わりは `write_run_end`（tx 1）と `run_index_finish`（tx 2）に分かれ、間で daemon が落ちると `runs` の行は回収で `cancelled` になり checkpoint も残らないので、D4 の条件では continuation に job の結果が渡らなかった。D1〜D3（導出と 3 つの読み手）・D5・`recover_work_unit` と credential の再開が `needs_continuation` を選ぶ条件は変えない。
