---
title: dagbench-stall repro — recovery_notice_continuation_celeris_after_wait の control_2_run_to_completion の停止の原因
tasks: [01M9MMY3CPBA17GV9VNYGEXJ36]
status: blocked
updated: 2026-12-12
---
# dagbench-stall repro（WorkUnit repro）

結論: 停止の原因は `crates/campaign` の外の高 risk の path にある。control 1 が待ちの run を「WU の `blocked(cluster_jobs)` と
wait 行」まで書き、run の終わり（`runs.status = waiting`・`CheckpointSaved`・`WorkerFinished`）を書く前に SIGKILL されると、
control 2 で通知が古い wait に当たり、continuation に job の結果が渡らず、stub が同じ job を再投入して新しい wait を開く。
その wait には通知が二度と来ない（通知は使い切り、重複の copy は抑止され、poll は無効）。drive は壁時計の上限（600 秒）まで
空回りし、試験の保険（240 秒）が先に切れる。直すべき owner は task-dispatch の `worker_finish.rs`（高 risk class
`worker-finish`）・`ownerless_runs.rs`（class `lease`）・`work_units.rs` の continuation の文脈で、この WorkUnit の範囲
（dagbench_process の試験と campaign の支え）では直せない。決定的に止める点も campaign の側には無い（下の「再現」）。
このため objective の定めどおり、この記録を書いて plan_issue で返す。基準は `$CELERIS_WU_BASE`。

## 失敗の記録（task 01M9KX27182N の check の log）

- `work-unit-checks/fix/…-3.log` と `work-unit-checks/closeout/…-4.log`（どちらも task 01M9KX27182N の作業場所）は同じ文:
  `stage `control_2_run_to_completion` stalled (child did not exit; insurance 240s): control incarnation 2 …; last stdout line: None;`
  stderr の末尾は空。試験は 360 秒で FAIL（panic は `dagbench_process.rs:334` の `Insurance::stalled`。316 行の `Insurance::exit` から呼ばれる）。
- 読み取れること: control 2 は `CONTROL_RESUMED` の後に stdout へ何も出さず、stderr も空。つまり `CelerisSide::drive` は
  Err を返しておらず（返せば `drive failed:` を stderr に出して exit 3 になる。`dagbench_process.rs` の control_role）、
  240 秒の間ずっとループを回していた。

## 原因（log とコードの行）

### 1. control 1 の停止点と、半分だけ書かれた待ち

- control 1 は Tripwire が nth（seed 20261019 では 2）件目の `wait_started` の ack の直後で止まる
  （`crates/campaign/tests/dagbench_process.rs:412`）。止まるのは 2 件目の WU の stub の thread で、ext の Mutex を持ったまま。
- 1 件目の WU の stub は `wait_started`（`crates/campaign/src/dagbench/celeris_side.rs:663`）の後に `Terminal::Waiting`
  （同 665 行）を返して終わっている。dispatcher（drive の thread の tick）はこの run の終わりを次の 2 回に分けて書く:
  - tx 1: `write_run_end`（`crates/task-dispatch/src/dispatcher/worker_finish.rs:634`）。WU の `running → blocked(cluster_jobs)`
    と `cluster_job_waits` の行を同じ transaction で書く（同 621 行、ADR-0090 D2）。
  - tx 2: `WorkerFinished` と `CheckpointSaved`（同 936 行）。兄弟の WU が走っている間は event を 1 件ずつ `append_event` する
    （同 1003 行）。`runs` の行が `waiting` で閉じるのはここ。
- observer は `CONTROL_ACKED` の行を読んで直ちに SIGKILL する。tx 1 と tx 2 の間（通常の run の log で約 15 ms）に SIGKILL が
  当たると、DB には「WU は blocked・wait 行は waiting・run の行は running・`WorkerFinished` も `CheckpointSaved` も無い」が残る。
  通常の run では 2 件とも tx 1 の前に止まり、control 2 が 2 件とも最初からやり直して通る（下の「単独の run」）。

### 2. control 2 での進み方

- `reconcile_ownerless_runs`（`crates/task-dispatch/src/dispatcher/ownerless_runs.rs:87`）が持ち主の居ない run を
  `cancelled`（`interrupted: orphan_takeover: no live daemon instance holds this run`）で閉じる（同 161 行）。WU は blocked の
  ままなので、WU の孤児回収（`reconcile_parallel_tasks`）の対象にはならない。
- `pump_notices` はその job の通知を waiting の wait（tx 1 の行）に当てる（`celeris_side.rs` の `cluster_job_waits_waiting`
  の検索）。`apply_cluster_job_notice` が `Finished` を返し、WU は `needs_continuation` になる。notice ledger には
  `notice_continuation` が残る。
- continuation の run の文脈は `work_unit_continuation_context`（`crates/task-dispatch/src/dispatcher/work_units.rs:1629`）が
  組む。`cluster_jobs` を渡すのは窓の最後の run が `Waiting` のときだけ（同 1637 行）。最後の run は `cancelled` なので
  `cluster_jobs` は `None`。
- stub はこれを外部 node の最初の run として扱い（`celeris_side.rs` の `(Some(ext), None)` の分岐）、`node_started` から
  やり直し、同じ論理 job を再投入し（ext は `submit_deduped`）、`wait_started` の後に新しい wait（同じ job id）を開く。
- 新しい wait に当たる通知は来ない: 元の通知は古い wait で ack 済み。fault の重複の copy（`DuplicateNotice`）は
  `logical_consumed`（`celeris_side.rs:1015`）で `duplicate` として抑止され ack される。poll は無効
  （`dagbench_process.rs:581` の `enable_notices(ch, true)`、poller は `celeris_side.rs:757` で常に失敗）。
- drive は静止の判定で、sleeper も到着も期限も無いが waiting の wait があるとき、何もせずに tick を続ける
  （`celeris_side.rs:1269` の `None if !self.store.cluster_job_waits_waiting()…is_empty() => {}`）。この分岐は「前の制御
  process が残した poll を壁時計で待つ」ためのもので、上限は壁時計の `cap_wall`（同 1167・1228 行、fixture の
  `max_wall_secs` = 600 秒）。通知主導で poll が無効のときは来ない poll を待つことになる。試験の保険は 240 秒
  （`dagbench_process.rs:269`）なので、`ins.exit`（同 1180 行）が先に切れて `stalled (child did not exit …)` で落ちる。

### 依存の表（control_2_run_to_completion の中の待ち）

| 待ち | 何に依存するか | 止まる理由 |
|---|---|---|
| `Insurance::exit`（`dagbench_process.rs:1180`）| control 2 の child の exit | child の drive が終わらない |
| `CelerisSide::drive` の loop（`celeris_side.rs:1164` 以降）| 全 campaign の終端、または `cap_wall`（壁時計 600 秒）| 1 つの WU が blocked のまま終端にならない |
| 静止の分岐（`celeris_side.rs:1269`）| dispatcher の次の poll（壁時計）| poll は無効（`celeris_side.rs:757`）で来ない |
| `pump_notices` の有界 receive（`celeris_side.rs:1200`、50 ms）| External の push | 新しい wait に当たる通知は残っていない（元は古い wait で ack、copy は `logical_consumed` で抑止）|
| continuation の `cluster_jobs`（`work_units.rs:1637`）| 最後の run の `runs.status == waiting` | 持ち主の居ない run が `cancelled` で閉じられた（`ownerless_runs.rs:161`）|

仮説（task の objective の 1.）との違い: 「nth 件目の wait が DB に無いまま止まる」こと自体は通常の run でも起き、そのときは
通る（通知は hold され、やり直しの wait に当たる）。止まるのは、nth より前の件の待ちが tx 1 まで書かれ tx 2 の前に止まった
ときで、lease（lease_grace 600 秒）・孤児の引き継ぎの待ちではなく、上の continuation の文脈の欠落と drive の静止の分岐が原因。

## 単独の run（base のまま）

- `DAGBENCH_PROCESS_RAW_DIR=$TMPDIR/raw1 cargo nextest run -p celeris-campaign --test dagbench_process recovery_notice_continuation_celeris_after_wait`
  → exit 0（`1 test run: 1 passed`、8.9 秒）。
- DB: control 1 の 2 件の run はどちらも `harness_error`（`orphan_takeover: the daemon holding this run is gone`）、WU は
  `running → ready`（reason `orphan_takeover`）。wait 行は control 2 の run のものだけ。notice ledger では 2 件の通知が
  `notice_held` を繰り返し、やり直しの wait ができてから `notice_resolved`・`notice_continuation` になる。

## 実験（出来事待ちで順序を変える。リポジトリには残していない）

- 改変: Tripwire が nth 件目の `wait_started` の ack の後、止まる前に、自分の DB を読み取り（`SqliteStore::cluster_job_waits_waiting`）、
  それより前の件の wait 行が waiting で見えるまで待つ（5 ms ごと）。保険は env で 45 秒。差分は成果物
  `experiment-settle-before-park.patch`、raw は `experiment-raw/`（どちらも run の成果物 dir）。
- `EXP_SETTLE=1 EXP_INS=45 DAGBENCH_PROCESS_RAW_DIR=$TMPDIR/raw2 cargo nextest run -p celeris-campaign --test dagbench_process recovery_notice_continuation_celeris_after_wait`
  → exit 100（`1 test run: 0 passed, 1 failed`）。1 回目で再現。文は本番の失敗と同じ形
  （`stage `control_2_run_to_completion` stalled (child did not exit; insurance 45s)`、last stdout line: None、stderr は空）。
- control 1 の stderr: `EXP settled waits [(["1"], …)]`（exp-uring の wait 行が見えてから止まった）。
- DB（`experiment-raw/exp-uring-events.txt`・`runs.txt`・`cluster_job_waits.txt`）:
  - control 1: exp-uring の WU `running → blocked(cluster_jobs)` と `cluster_job_wait_started`（job 1）は有る。
    その run の `WorkerFinished`・`CheckpointSaved` は無い。
  - control 2: その run は `cancelled`（`orphan_takeover: no live daemon instance holds this run`）。古い wait は
    `satisfied`、WU は `blocked → needs_continuation → running`。次の run は `waiting` で終わり、2 つ目の wait（job 1）が
    `waiting` のまま残る。WU exp-uring は blocked、後続（integrate-l3・analyze・report・review）は pending。
  - worker ledger: exp-uring の `node_started` が logical 1620 にもう一度あり（やり直し）、`consumed` は exp-posix だけ。
  - notice ledger: exp-uring の copy 0 は古い wait に `notice_continuation`、copy 1 は `notice_duplicate_suppressed`。
- この改変は決定的ではない: 5 ms の読み取りの間に dispatcher が tx 2 まで進めば再現しない。再現の試験としては使わない。

## 再現の試験（recovery_notice_after_wait_stall_repro）を置いていない理由

- 止めるべき点は `worker_finish.rs` の tx 1（634 行）と tx 2（936・1003 行）の間で、そこでは campaign の code
  （stub の adapter・poller・liveness probe・ext の backend）は呼ばれない。Tripwire・CTL_ENV・`crates/campaign/src` の口からは、
  drive の thread をこの窓の中で止められない。
- 試した・検討した方法と、決定的にならない理由:
  - 出来事待ち（上の実験）: wait 行が見えた時点で dispatcher が tx 2 を書き終えている場合がある。
  - 自分の process への SIGSTOP・別接続での SQLite の書き込み lock・store の Mutex の先取り: どれも tx 1 の commit と
    tx 2 の開始の間に割り込む競争で、順序を保証できない（SQLite の busy 待ちも std の Mutex も先着順ではない）。
  - rusqlite の hook（`update_hook`・`commit_hook`・`progress_handler`）: task-core の rusqlite は `hooks` の feature を
    有効にしていない。campaign の dev-dependency で有効にすると feature の統合で試験の build の rusqlite と task-core 以下が
    別の版になり、build の重複が増える。
  - 親が tx 1 の状態を store に直に書いてから control 2 を起こす: 決定的にはなるが、停止点ではなく製品の状態を試験が
    手で書くことになり、objective の「停止点は CTL_ENV・Tripwire か campaign の試験専用の口」に合わない。
- 決定的に止められる点は task-dispatch の既存の試験フック `test_hooks.halt_after_wu_transition`
  （`worker_finish.rs:644`、`#[cfg(test)]`）だけ。既存の試験
  `a_leaf_unit_blocked_on_cluster_jobs_always_has_its_wait_row_after_a_halt`（`dispatcher/tests/cluster_job_wait.rs:857`）は
  この窓で止めて wait 行の有無だけを確かめ、再起動の後の進み方は見ない。再起動の型は
  `cex_restart_after_wu_done_promotes_dependents_once`（`dispatcher/tests/cex_lease_restart.rs`）にある。

## 再現の試験の commit・exit code

- 置いていない（上の理由）。直す前に落ちる決定的な試験の commit と exit code は、計画を直した後の unit で記録する。

## 範囲

- この WorkUnit の変更はこの file だけ。`crates/campaign/tests/dagbench_process.rs`・`INSURANCE`（240 秒）・既存の
  `recovery_notice_continuation_*` の試験は変えていない（実験の改変は revert 済み）。

## 提案（計画の直し。plan_issue）

1. 再現の unit を task-dispatch の試験にする: `dispatcher/tests/cluster_job_wait.rs` に、WU の run が wait で終わる所を
   `halt_after_wu_transition` で止め、dispatcher を作り直して（孤児の回収を有効にし、poll は失敗させる）通知を当て、
   (a) continuation の run の文脈に `cluster_jobs` が渡ること、(b) 同じ job の 2 つ目の wait が開かないこと、を assert する
   試験を置く。直す前は (a) で落ちる見込み（未確認）。dagbench_process の側は、直した後で既存の
   `recovery_notice_continuation_celeris_after_wait` が通ることで確かめる。
2. fix の unit は高 risk の path（`worker_finish.rs` = `worker-finish`、`ownerless_runs.rs` = `lease`）に触れるので、設計の
   brief（必要なら ADR の付記）を置く。直し方の候補（どれを採るかは未決）:
   - A: tx 1 と run の終わり（`runs.status = waiting`・`CheckpointSaved`・`WorkerFinished`）を同じ transaction にする
     （ADR-0090 D2 の「遷移と wait 行は同じ transaction」を run の行まで広げる）。
   - B: 持ち主の居ない run を閉じるとき、その run の wait 行が waiting なら `waiting` として閉じる（`ownerless_runs.rs`）。
   - C: `work_unit_continuation_context` が `after_wait` を run の状態ではなく、その run の wait 行（satisfied）から導く。
3. campaign の drive の静止の分岐（`celeris_side.rs:1269`）は、通知主導で poll が無効のときは来ない poll を待つ。fix の後も
   同じ形の不整合が起きたときに 600 秒回らず止まった理由を出して Err にするかを、fix の unit で決める（直すかは未決）。
