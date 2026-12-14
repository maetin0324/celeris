---
tasks: [01M9MMY3CPBA17GV9VNYGEXJ36, 01M9MS9T3CBE822MAXF27SKTTA, 01M9P4M5FT6VSPWEV6CP8W5T9H]
---
# ADR 2026-12-12: WorkUnit の continuation に渡すクラスタ job の結果は、WU の遷移と同じ transaction で書かれた wait 行から導く

- 日付: 2026-12-12
- 状態: Accepted
- 関係: [ADR-0090](0090-durable-wait-for-cluster-jobs.md) D2（`blocked(cluster_jobs)` と wait 行は同じ transaction、continuation の
  前置き）、[ADR 2026-12-09-wu-continuation-checkpoint](2026-12-09-wu-continuation-checkpoint.md) D1・D2・D4（checkpoint の導出と
  `work_unit_continuation_context` の前置き）、[ADR 2026-10-03-ownerless-running-runs](2026-10-03-ownerless-running-runs.md)
  （持ち主の居ない `running` の run の行の回収）。worker protocol（`docs/protocol/worker-protocol.schema.json` の
  `ContinuationContext`）と task-core は変えない。
- task: 01M9MMY3CPBA17GV9VNYGEXJ36（dagbench-stall）。原因の記録は
  `agent-docs/progress/2026-12-12-dagbench-notice-after-wait-stall/repro.md`、直しの記録は同じ dir の `fix.md`。

## 1. 事象と原因

`crates/campaign/tests/dagbench_process.rs` の `recovery_notice_continuation_celeris_after_wait` は、負荷の下で段
`control_2_run_to_completion` が 240 秒止まり（`stalled (child did not exit; insurance 240s)`）、test-affected.sh を exit 100 にする
ことがあった。repro の WorkUnit が原因を次のとおり特定し、決定的な再現 `recovery_notice_after_wait_stall_repro`（同じ file。試験専用の
git で control 1 を止める）を置いた。直す前の code では試験自身の assert で nextest exit 100（約 5.5 秒）。

WorkUnit の run が `wait`（ADR-0090 D1）で終わるとき、dispatcher（`crates/task-dispatch/src/dispatcher/worker_finish.rs`）は run の
終わりを 2 回の transaction に分けて書く。

| 書き込み | 関数 | 書くもの |
|---|---|---|
| tx 1 | `write_run_end`（`task_ops::decision::hold::write_run_end`） | WU の `running → blocked(cluster_jobs)` と `cluster_job_waits` の行（`ClusterJobWaitStarted`）。ADR-0090 D2 |
| tx 2 | `run_index_finish` とそれに続く `append_event`（兄弟が走る間は event を 1 件ずつ） | `runs` の行を `waiting` で閉じ `checkpoint_json` を書く。`WorkerFinished{end: waiting}`・`CheckpointSaved` |

tx 1 と tx 2 の間で dispatcher の thread は `kb_use`（`work_unit_checkpoint_site`）と `record_run_write_sets` のために campaign の repo
で git（`rev-parse --git-dir`・`rev-parse --verify --quiet refs/heads/main`）を 2 組起こして終了を待つ（repro.md「書き込み 1 と 2 の
間で dispatcher の thread がすること」）。ここで daemon が落ちると DB には次が残る。

- WU: `blocked(cluster_jobs)`。wait 行: `waiting`。
- `runs` の行: `running`、`checkpoint_json` は NULL。`WorkerFinished` も `CheckpointSaved` も無い。

次の daemon は次のとおり進む。

1. `reconcile_ownerless_runs`（`dispatcher/ownerless_runs.rs`）が持ち主の居ない `running` の行を見つけ、`close_aborted_run`
   （`dispatcher/leases.rs`）が `WorkerFinished{end: cancelled, outcome: "interrupted: orphan_takeover: …"}` を積む。store は同じ
   transaction で `runs.status` を `cancelled` にする（`store/events.rs` の `UPDATE runs SET status = … WHERE … status = 'running'`。
   `checkpoint_json` は触らない）。`reconcile_work_unit_run` は `running` の WU だけを回収するので、`blocked` の WU は変わらない。
2. job の通知（または poll）が tx 1 の wait 行に当たり、`ClusterJobWaitFinished{satisfied}` で WU は `needs_continuation` になる。
3. `start_work_unit_run`（`dispatcher/work_units.rs`）は `wu.status == NeedsContinuation` で `work_unit_continuation_context` を呼ぶ。
   この関数は (a) `wu.last_checkpoint_run_id`（窓の中で checkpoint を持つ最も新しい run。ADR 2026-12-09 D1）が無ければ文脈ごと
   `None` を返し、(b) `cluster_jobs` を窓の最も新しい run の `runs.status == waiting` のときだけ `work_unit_cluster_jobs`
   （`dispatcher/cluster_job_wait.rs`）で読む。この run の行は `cancelled` で checkpoint も無いので、(a) で `None` になる。
4. continuation の run は前置きに「クラスタ job の結果」を持たない。campaign の stub（`crates/campaign/src/dagbench/celeris_side.rs`
   の `(Some(ext), None)` の分岐）はこれを外部 node の最初の run として扱い、同じ論理 job を投げ直し、新しい wait を開く。
   元の通知は古い wait で ack 済み、重複の copy は `logical_consumed` で抑止、poll は試験で無効なので、新しい wait に当たる通知は
   来ない。`CelerisSide::drive` は waiting の wait があると壁時計の上限（600 秒）まで tick を続け、試験の保険（240 秒）が先に切れる。

原因は、continuation に渡す job の結果の有無を、WU の遷移とは別の transaction で書かれる `runs.status`（と checkpoint の有無）で
判定していることにある。wait 行は WU の遷移と同じ transaction で書かれる（ADR-0090 D2）ので、「この WU の最後の run は job を待って
終わった」ことを示す正本はそこにある。`runs` の行はそれを写した索引（ADR-0072 D5）で、2 回目の書き込みが落ちる・失敗する
（`run_index_finish` の Err は warn だけで run の遷移を止めない）と写し漏れる。

## 2. 案の比較

| 案 | 内容 | 利点 | 問題 |
|---|---|---|---|
| A | tx 1 と tx 2 を 1 つの transaction にする | 半分だけ書かれた状態そのものが無くなる | tx 1 と tx 2 の間に git の子 process（`kb_use`・`record_run_write_sets`）と `write_raised`（決定の要求。別の transaction）があり、1 つにするには worker_finish.rs（高 risk class `worker-finish`、関数は health の閾値超え）の順序を組み替える。`run_index_finish` は全 task の run の共通の口（ADR-0072 D5 (g)）で、WU の遷移の transaction に入れると atomic・planner・reviewer の run と書き方が分かれる。`run_index_finish` が Err（DB busy）で落ちた run は救えない。再現の試験の停止点が無くなり、試験の契約を書き直す（repro.md「提案」2） |
| B | `reconcile_ownerless_runs` が run を閉じるとき、その run の wait 行が `waiting` なら `WorkerFinished{end: waiting}` で閉じる | 現在の `work_unit_continuation_context` の判定を変えずに `runs.status` が `waiting` になる | checkpoint は worker の `result.json` と `merge_checkpoint` の産物で、回収の時点では失われている。`work_unit_continuation_context` は checkpoint が無いと文脈ごと `None` を返すので、B だけでは再現の試験は通らない。lease の回収（class `lease`）に WU の wait の意味を持ち込み、2 つ目の読み手が `runs.status` を組み立て直すことになる（owner の外の症状の直し。規約 1） |
| **C（採用）** | `work_unit_continuation_context` が job の結果を wait 行から導く。窓の最も新しい run の run_id で `work_unit_cluster_jobs` を引き、wait 行があって `waiting` でなければ渡す。`runs.status` を「待ちの後か」の判定に使わない。checkpoint の導出値が無くても、job の結果があれば文脈を作る | 正本（WU の遷移と同じ transaction の wait 行）から導くので、tx 2 が落ちた・失敗した run の後でも結果が渡る。変更は continuation の文脈の owner 1 か所。通常の待ちの後の出力は変わらない。再現の試験はそのまま通る | 2 回の書き込みに分かれていること自体は残る（`runs` の行が `cancelled`、`CheckpointSaved` 無し）。checkpoint を失った run の後の文脈の形を決める必要がある（§3） |

C を採る理由: 症状の出た箇所は continuation の文脈で、その owner は `work_unit_continuation_context` である。判定の材料を「同じ
transaction で書かれた正本」に替えるだけで、A のように高 risk の 2 class（`worker-finish`・`lease`）の transaction の境界を動かさず、
B のように索引の値を回収の経路で作り直さない。`work_unit_cluster_jobs` は既に run_id と wait の state で引いているので、新しい
読み手も新しい状態も要らない。A が将来要るなら別の ADR で、2 回の書き込みの統一を目的に決める。

## 3. 決定

### D1. `cluster_jobs` は wait 行から導く

`work_unit_continuation_context`（`crates/task-dispatch/src/dispatcher/work_units.rs`）は、窓
（`task_core::execution_plan::checkpoint_window`）の最も新しい run `last` について、`work_unit_cluster_jobs(task_id, &wu.id, &last.run_id)`
を呼ぶ。この関数は `cluster_job_waits_for_task` から `work_unit_id` と `run_id` が一致する最も新しい wait 行を探し、無ければ `None`、
`waiting` なら `None`、それ以外（`satisfied | timed_out | cancelled`）なら `ClusterJobsContinuation` を返す（既存の挙動。変えない）。
`last.status == RunIndexStatus::Waiting` の判定（`after_wait`）は消す。

窓に `cancelled` で閉じた run が入ることは code で確かめた: `checkpoint_window_start` は行の `seq` と `work_units.runs`・`last_run_id`
だけで窓を決め、`runs.status` を見ない。`wu.runs` と `last_run_id` は run の開始（v2 は `acquire_work_unit_lease`、それ以外は
`start_work_unit_run` の `work_unit_transition`）で書かれ、`run_index_start` が `seq = runs` の行を書く。`close_aborted_run` は
`runs.status` だけを変える。したがって、落ちた run は `seq = wu.runs` の行として窓の最も新しい run になる。

### D2. checkpoint の導出値が無い run の後の文脈

`ContinuationContext`（`crates/task-worker/src/protocol.rs`）の wire の形と `docs/protocol/worker-protocol.schema.json` は変えない。
`checkpoint` は schema で型を持たない（任意の JSON）ので、JSON `null` を入れられる。

- **checkpoint**: 導出値 `wu.last_checkpoint_run_id` が `Some` なら、今までどおり窓の中のその run の `checkpoint_json`
  （窓にその run の行が無ければ前置きを作らない。ADR 2026-12-09 D4）。導出値が `None` で `cluster_jobs` が `Some` なら
  `serde_json::Value::Null`。表示は `crates/task-worker/src/preamble.rs` の `checkpoint_bullets` に任せる。`null` からは
  「完了: （なし）」「残り: （なし）」が出て、`decisions`・`files_changed` などの節は出ない（既存の寛容な読み方。code を変えない）。
  導出値が `None` で `cluster_jobs` も `None` なら、今までどおり文脈を作らない。
- **previous_end**: `cluster_jobs` が `Some` なら `"waiting(cluster_jobs)"`。それ以外は今までどおり窓の最も新しい run の
  `runs.status`（`yielded` → `yielded`、ほかは `as_str()`）。理由: `previous_end` は「直前の run がどう終わったか」を worker に伝える
  文字列（schema の説明: 人が読む前置き用。遷移の判断には使わない）で、wait 行が「run は wait で終わった」ことの正本である。
  索引の `cancelled` は、daemon が run の終わりを写す前に居なくなったことを回収が記録した値で、run の終わり方ではない。
  `cluster_jobs` と `previous_end` を同じ材料から出すので、前置きの「前の Run は waiting(cluster_jobs) で終わりました」と
  「クラスタ job の結果」の節が食い違わない。
- **prior_runs**: 今までどおり窓の行を `Run #<seq> <runs.status>` で並べる。落ちた run は `Run #1 cancelled` のように索引の値で出る。
  索引が run の終わりを写せなかった事実を人が前置きで読めるように、書き換えない。
- **run_seq**: `wu.runs + 1`（変えない）。

通常の待ちの後（tx 2 まで書かれた run）は、`runs.status == waiting` と「wait 行が `waiting` 以外」が同時に成り立つので、
checkpoint・previous_end・cluster_jobs・prior_runs のどれも今と同じ値になる。

### D3. 変えないもの

- `write_run_end` と `run_index_finish` の 2 回の書き込み（worker_finish.rs）。`reconcile_ownerless_runs`・`close_aborted_run`
  （ownerless_runs.rs・leases.rs）。`work_unit_cluster_jobs`・`continuation_of`・`wake_reason`（cluster_job_wait.rs）。
- checkpoint の導出（ADR 2026-12-09 D1・D2）と、`recover_work_unit`・`credential_resume::requeue_work_unit` が `needs_continuation`
  を選ぶ条件。
- `start_work_unit_run` が `work_unit_continuation_context` を呼ぶ条件（`NeedsContinuation`、または auto-leaf で `continuations > 0`）。
- atomic task の continuation（worker_finish.rs の `build_continuation_context`。events の `last_worker_run_waited` と
  `cluster_jobs_from_events` で組む）。この経路は `runs` 索引を読まないので本件の判定とは別で、この task では触らない。
  同じ 2 回の書き込み（`Trigger::ClusterJobWait` の遷移と `WorkerFinished`・`CheckpointSaved`）の間で落ちた場合の挙動は未確認
  （進捗の「未解決」に残す）。
- campaign の `CelerisSide::drive` の静止の分岐（`celeris_side.rs`。来ない poll を壁時計で待つ）。症状の回避に使わない
  （task の目的の「しないこと」）。
- `INSURANCE`（240 秒）、`recovery_notice_continuation_*` の各試験と `recovery_notice_after_wait_stall_repro` の中身。

## 4. 影響する経路

| 経路 | 直す前 | 直した後 |
|---|---|---|
| 待ちの run の終わりの tx 1 と tx 2 の間で daemon が落ちた run の後の continuation（本件） | `runs.status = cancelled`・checkpoint 無しで文脈 `None`。job を投げ直して誰も満たさない wait を開く | wait 行が `satisfied` なので `cluster_jobs` を渡す。checkpoint は `null`、previous_end は `waiting(cluster_jobs)`、prior_runs は `Run #1 cancelled` |
| `run_index_finish` が Err（warn だけ）で `runs` の行が `running` のまま残った run の後の continuation | 同上（回収で `cancelled`）。これまで気づかれていなかった同じ穴 | 同上 |
| 通常の待ちの後（tx 2 まで書かれた run）| checkpoint・`waiting(cluster_jobs)`・`cluster_jobs`・prior_runs | 同じ値（D2 の最後の段落） |
| yield・予算切れの後の continuation | `cluster_jobs = None` | 同じ。最も新しい run に wait 行が無いので `None` |
| 回収（`recover_work_unit`）の後の continuation（最も新しい run は `cancelled`・`harness_error`、wait 行は無い） | 導出値があれば checkpoint だけの文脈、無ければ `ready` で文脈無し | 同じ |
| credential の再開 | 同じ導出値で `needs_continuation` か `ready` | 同じ |
| wait が `timed_out`・`cancelled` で `needs_continuation` になった後 | `runs.status == waiting` なので `cluster_jobs`（state は `wake_reason` で上書き） | 同じ値。tx 2 が落ちていても渡る |

## 5. 試験

- task-dispatch（`crates/task-dispatch/src/dispatcher/tests/cluster_job_wait.rs` か新しい module。名前は `wait_lost_run_end_` で始める）:
  - `wait_lost_run_end_continuation_carries_the_job_results_without_a_checkpoint`: `TreeWaitAdapter` の leaf a が wait で終わる。
    旧 dispatcher に `test_hooks.halt_after_wu_transition = true` を置き、`write_run_end` の直後で止める
    （`a_leaf_unit_blocked_on_cluster_jobs_always_has_its_wait_row_after_a_halt` と同じ止め方）。`runs` の行が `running`・
    `checkpoint_json` 無し・wait 行が `waiting` であることを assert。新しい active（`orphan_takeover::new_active` の形）が
    `reconcile_ownerless_runs` で run を `cancelled` で閉じたことを assert してから、通知（`notice(..)` と `apply_cluster_job_notice`
    で `Notice::Finished`）で WU を `needs_continuation` にし、次の run の `RunContext.continuation` を見る: `cluster_jobs` は
    `Some` で `state == "satisfied"`・`jobs[0]` が `42634: finished (Exit_status 0` で始まる、`previous_end == "waiting(cluster_jobs)"`、
    `checkpoint == serde_json::Value::Null`、`prior_runs == ["Run #1 cancelled"]`。最後に `assert_replay_is_clean`。
    守る不変条件: WU の遷移と同じ transaction で wait 行が書かれた run の後の continuation には、`runs` の行の状態に依らず job の
    結果が渡る。既存の試験で検出できない理由: `a_leaf_unit_blocked_on_cluster_jobs_always_has_its_wait_row_after_a_halt` は止めた
    後の wait 行の存在だけを見て再起動も continuation も見ない。`tree_wait_*`・`notice_wait_*` は tx 2 まで書かれた run の後だけを通る。
    `wu_cp_*` は wait を使わない。`orphan_takeover` の試験は WU が `ready` に戻ることだけを見る。
  - 既存の `cluster_job_wait::`（通常の待ちの後の `previous_end`・`cluster_jobs` の assert を含む）・`wu_continuation_checkpoint::`
    （`wu_cp_`）・`orphan_takeover::`・`ownerless_runs::`・`orphan_work_units::`・`credential_resume::` が変わらず通る。
- campaign: `recovery_notice_after_wait_stall_repro` が直した後の commit で exit 0（直す前の commit で exit 100。fix.md に commit の
  件名と exit code を書く）。`dagbench_process` の全件（16 件）が通る。
- 提出時の HEAD で `bash scripts/dev/test-affected.sh`・`cargo clippy --workspace -- -D warnings`・`cargo fmt --all -- --check` が exit 0。

## 6. 残るもの

- 待ちの run の終わりが 2 回の transaction に分かれること自体（§2 の A）。`CheckpointSaved`・`WorkerFinished{end: waiting}` が落ちた
  run は events からは「cancelled で閉じた run」に見える。replay（`task_ops::replay`）は events の `WorkerFinished{end: cancelled}` から
  `runs.status = cancelled` を再構築するので索引と一致するはず（この ADR では未確認。fix の unit の試験の `assert_replay_is_clean` で確かめる）。
- atomic task の同じ区間（D3）。
- `CelerisSide::drive` が通知主導で poll が無効のとき、来ない poll を壁時計の上限まで待つこと（repro.md「提案」3）。

> 付記 2026-12-12（drive の静止。task 01M9P4M5FT6VSPWEV6CP8W5T9H）: §6 の 3 つ目（`CelerisSide::drive` が通知主導で poll が
> 無効のとき、来ない poll を壁時計の上限まで待つ）を次のとおり決めた。D1〜D3（製品側の直し）は変えない。同じ種類の不整合
> （どの通知も当たらない `waiting` の wait）が起きたとき、試験は 240 秒の保険切れではなく、残った wait を挙げた drive の Err で落ちる。
>
> - **静止の判定**: drive の静止の分岐（`crates/campaign/src/dagbench/celeris_side.rs` の `quiescent` が真で、次の出来事が無い
>   `None` の枝。判定は `CelerisSide::check_stall`）で、`waiting` の wait が 1 件以上あり、poll が無効（`enable_notices(_, true)`）なら、壁時計の上限を待たずに Err を返す。
>   静止は今までどおり回数で決める: 連続 `QUIESCENT_TICKS`（3）回の tick で、in-flight の run と走っている poll が全て論理時計の
>   sleeper で、論理時計の generation が変わらない。各 tick は `dispatcher.tick()` と `pump_notices`（有界 receive。届いている通知は
>   すぐ返り、保留の通知もその tick で `waiting` の wait と照合し直す）を含む。次の出来事が無いとは、sleeper の期限・未投入の
>   campaign の到着・ext-sim の job の期限（論理時計で今より後）のどれも無いこと。壁時計の長さは条件に入れない。
> - **理由**: poll が無効なら、`waiting` の wait を閉じるのは通知だけである。External は drive が外部時計を進めたとき
>   （`ExtBackend::advance`）にだけ通知を作り、作った通知は次の receive ですぐ届く。静止の 3 tick の receive で届いた通知はその
>   wait に当たらなかった（当たれば wait は閉じ、continuation の run が in-flight になって静止が切れる）。進める期限も無いので、
>   新しい通知も来ない。dispatcher の側で通知なしに wait を閉じる経路は、失敗の poll が `poll_failure_wake_secs`（既定 1800 秒。
>   ADR-0090 の付記 2026-11-25）続いたときの起床と、wait の期限（台本は `timeout_secs` を書かないので `MAX_WAIT_SECS_CEILING` の
>   14 日）の 2 つで、どちらも dagbench の壁時計の上限（scenarios.json の `max_wall_secs` 600 秒）より長く、通知主導の測定
>   （`polling_for_completion: false`）の外にある。待っても壁時計の上限で落ちるだけなので、静止を判定した時点で落とす。
> - **Err の文**: `stalled: …` で始め、残った wait ごとに wait_id・状態（`waiting`）・task・WorkUnit の id・run・job の
>   直近の状態（`task_core::cluster_job::status_line`）を書き、無効にした poller が断った回数、campaign の状態、各 campaign の
>   直近の event を添える。`waiting` の wait が無い静止は今までどおり `stuck: …`。
> - **変えないもの**: poll が有効な wait の分岐（前の制御 process が SIGKILL された poll の `last_polled_at` が残ると、再起動した
>   dispatcher は壁時計で `poll_secs` 経つまで同じ wait を poll し直さない。論理時計を進めずに tick を続け、上限は `cap_wall`）。
>   `QUIESCENT_TICKS`・通知の receive の待ち時間・`INSURANCE`・既存の試験の assert。
> - **試験**: `crates/campaign/tests/dagbench_ipc.rs` の `dagbench_notice_celeris_side_stall_names_the_waits_no_notice_can_reach`。
>   試験専用の注入として、通知の窓口を job を 1 件も受けない別の External（試験の中の IPC server）につなぎ、job は in-process の
>   ExtSim で完了させる。通知は窓口に届かないので、外部 node の wait は `waiting` のまま残る。時刻・負荷・process の kill に
>   依らずにこの静止になる。直す前は `max_wall_secs`（試験では 120 秒）まで回って `wall cap` の Err で終わる。

> 付記 2026-12-14（再現の停止点の差し替え。task 01M9S13Z7FJ5HBF2QC6137HEMY）: §1 の `recovery_notice_after_wait_stall_repro` の停止点
> （tx 1 と tx 2 の間で `task_workspaces_for` が起こす `git rev-parse --git-dir` を捕まえる試験専用の git と `git_probe` role）は、
> [ADR 2026-12-13-tick-git-nfs-stall](2026-12-13-tick-git-nfs-stall.md) D5 でその git が消えたので働かなくなった（control 1 が最後まで走って
> exit 0）。停止点を control 1 の process の中の SQLite の update hook に替え、shim・role・env を消した（同 ADR §14）。止める境界（tx 1 は
> commit 済み、`runs` の行は `running`、tx 2 は commit されていない）、control 2 の Tripwire の `lost_result_probe`、試験の assert、D1〜D3 は
> 変えない。§2 の案 A を採ったときの「再現の試験の停止点が無くなる」は、hook が止めずに control 1 が走り切り、試験が「境界に届かずに終わった」
> で落ちる形で現れる。
