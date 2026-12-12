---
title: dagbench-stall repro — recovery_notice_continuation_celeris_after_wait の control_2_run_to_completion の停止の原因と決定的な再現
tasks: [01M9MMY3CPBA17GV9VNYGEXJ36]
status: done
updated: 2026-12-12
---
# dagbench-stall repro（WorkUnit repro）

結論: control 1 が待ちの run の終わりを「WU の `blocked(cluster_jobs)` と wait 行」（書き込み 1）まで書き、`runs` の行を
`waiting` で閉じる前（書き込み 2 の前）に SIGKILL されると、control 2 で通知が古い wait に当たり、continuation に job の
結果が渡らず、stub が同じ job に新しい wait を開く。その wait に当たる通知はもう無く、drive は壁時計の上限（600 秒）まで
空回りし、試験の保険（240 秒）が先に切れる。この順序を決定的に作る試験 `recovery_notice_after_wait_stall_repro` を
`crates/campaign/tests/dagbench_process.rs` に足した。直す前のコードで試験自身の assert により約 5.5 秒・nextest の
exit 100 で落ちる。直す owner は task-dispatch（`worker_finish.rs` = 高 risk class `worker-finish`、`ownerless_runs.rs` =
`lease`、`work_units.rs` の continuation の文脈）で、この WorkUnit では直していない。基準は `$CELERIS_WU_BASE`。

前回の run（attempt 1 の 1 回目）は「決定的な停止点が campaign の側に無い」として plan_issue にしたが、試験を置かずに
done で終わり、計画の check（`--no-tests=fail` で exit 4）で落ちた。今回の run で、書き込み 1 と 2 の間に dispatcher の
thread が git を起こして終了を待つことを見つけ、そこを試験専用の git で止める再現を置いた（下の「再現」）。

## 失敗の記録（task 01M9KX27182N の check の log）

- `work-unit-checks/fix/…-3.log` と `work-unit-checks/closeout/…-4.log`（どちらも task 01M9KX27182N の作業場所）は同じ文:
  `stage `control_2_run_to_completion` stalled (child did not exit; insurance 240s): control incarnation 2 …; last stdout line: None;`
  stderr の末尾は空。試験は 360 秒で FAIL（panic は `dagbench_process.rs:334` の `Insurance::stalled`。316 行の `Insurance::exit` から呼ばれる）。
- 読み取れること: control 2 は `CONTROL_RESUMED` の後に stdout へ何も出さず、stderr も空。つまり `CelerisSide::drive` は
  Err を返しておらず（返せば `drive failed:` を stderr に出して exit 3 になる。`dagbench_process.rs` の control_role）、
  240 秒の間ずっとループを回していた。

## 原因（log とコードの行）

行番号は提出時の HEAD のもの（`dagbench_process.rs` はこの WorkUnit の追加で base から 1〜17 行ずれた）。

### 1. control 1 の停止点と、半分だけ書かれた待ち

- control 1 は Tripwire が nth（seed 20261019 では 2）件目の `wait_started` の ack の直後で止まる
  （`crates/campaign/tests/dagbench_process.rs:428`）。止まるのは 2 件目の WU の stub の thread で、ext の Mutex を持ったまま。
- 1 件目の WU の stub は `wait_started`（`crates/campaign/src/dagbench/celeris_side.rs:663`）の後に `Terminal::Waiting`
  （同 665 行）を返して終わっている。dispatcher（drive の thread の tick）はこの run の終わりを次の 2 回に分けて書く:
  - tx 1: `write_run_end`（`crates/task-dispatch/src/dispatcher/worker_finish.rs:634`）。WU の `running → blocked(cluster_jobs)`
    と `cluster_job_waits` の行を同じ transaction で書く（同 621 行、ADR-0090 D2）。
  - tx 2: `run_index_finish`（同 860 行）が `runs` の行を `waiting` で閉じ、続けて `WorkerFinished` と `CheckpointSaved` を
    書く。兄弟の WU が走っている間は event を 1 件ずつ `append_event` する（同 1003 行）。下の「書き込み 1 と 2」は tx 1 と tx 2。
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
  （`dagbench_process.rs:598` の `enable_notices(ch, true)`、poller は `celeris_side.rs:757` で常に失敗）。
- drive は静止の判定で、sleeper も到着も期限も無いが waiting の wait があるとき、何もせずに tick を続ける
  （`celeris_side.rs:1269` の `None if !self.store.cluster_job_waits_waiting()…is_empty() => {}`）。この分岐は「前の制御
  process が残した poll を壁時計で待つ」ためのもので、上限は壁時計の `cap_wall`（同 1167・1228 行、fixture の
  `max_wall_secs` = 600 秒）。通知主導で poll が無効のときは来ない poll を待つことになる。試験の保険は 240 秒
  （`dagbench_process.rs:270`）なので、`ins.exit`（同 1197 行）が先に切れて `stalled (child did not exit …)` で落ちる。

### 依存の表（control_2_run_to_completion の中の待ち）

| 待ち | 何に依存するか | 止まる理由 |
|---|---|---|
| `Insurance::exit`（`dagbench_process.rs:1197`）| control 2 の child の exit | child の drive が終わらない |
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

## 書き込み 1 と 2 の間で dispatcher の thread がすること（停止点）

- WU の run の終わり（`crates/task-dispatch/src/dispatcher/worker_finish.rs`）:
  - 634 行 `write_run_end`（書き込み 1。WU の遷移と wait 行）。
  - 833 行 `crate::kb_use(self.work_unit_checkpoint_site(..))`（`work_units.rs:1097` で `task_workspaces_for` を呼ぶ）。
  - 843 行 `record_run_write_sets`（`dispatch_run.rs:1095–1097`。開始 HEAD が無いので `task_workspaces_for` を呼ぶ）。
  - 860 行 `run_index_finish`（書き込み 2 の始まり。`runs` の行を `waiting` で閉じる）、1003 行 `WorkerFinished`・
    `CheckpointSaved` の追記。
- `task_workspaces_for`（`dispatcher/workspaces.rs:272`）は campaign の repo（`<dir>/workspaces/repos/c0`）で
  `git rev-parse --git-dir` と `git rev-parse --verify --quiet refs/heads/main` を起こし、終了を待つ（`task_ops::changes::run`）。
- 確かめ方: 試験専用の git に、呼び出しごとに「exp-uring の wait 行の state / その run の `runs.status`」を DB から読んで
  log に書く行を一時的に足して control 1 を走らせた（commit には残していない）。exp-uring の checkpoint の収集
  （`git rev-list --count <base>..HEAD` など、634 行より前）の後、`waiting/running` の状態で `rev-parse --git-dir` と
  `rev-parse --verify --quiet refs/heads/main` が 2 組起き、その次から `waiting/waiting` になった。2 組は上の 833 行と
  843 行の 2 回の `task_workspaces_for` に合う。
- campaign の code（stub の adapter・poller・liveness probe・ext の backend）はこの間に呼ばれない（`WorkerAdapter` の
  呼び出しも無い）。WU の write-set の `git diff --name-only -z --no-renames` は dagbench の task に開始 HEAD が無いので
  起きない（最初の試行で確かめた）。`kb_use` は `is_file()` の通常の file しか読まない。

## 再現（recovery_notice_after_wait_stall_repro）

方法は testing guide の「試験専用の遅延フック」と「出来事待ち」。CPU 負荷・確率的な反復・保険の延長・再試行・ignore は使わない。

- 停止点: control 1 の `PATH` の先頭に置く試験専用の git（`write_git_shim`、`dagbench_process.rs:1477`）。
  `rev-parse --git-dir` の呼び出しのうち、worker の ledger（`worker.jsonl`）に exp-uring の `external_wait_started` が
  載った後のものだけで、この試験 binary の `git_probe` role（`git_probe_role`、同 1453 行）を起こす。role は DB を
  読み取り専用で開き、「exp-uring の wait 行が waiting で、その run の `runs` の行が running」なら exit 0 で終わる。
  そのとき shim は呼び出し元（control 1）を SIGKILL する。それ以外の git の呼び出しは本物の git に渡す。
- 決定的な理由: 状態を見て kill する git は dispatcher の thread が起こして終了を待っているので、kill の前にその thread は
  860 行（書き込み 2）へ進めない。状態は時刻や負荷に依らずこの順で決まる。試験は kill の後に DB を開き、
  exp-uring の wait が waiting・その run が `RunIndexStatus::Running` であることを assert する（同 1625 行）。
- control 2: Tripwire の `lost_result_probe`（同 380・415 行、CTL_ENV の `lost_result_probe`）が `wait_started` の
  ack の後に `notice.jsonl` を読み、その論理 job の通知が既に `notice_continuation` になっていれば
  `CONTROL_LOST_RESULT` を stdout に出して止まる。試験はその行を受けて両方の child を回収し、試験自身の assert
  （同 1658 行の panic）で落ちる。直した後は control 2 が走り切って exit 0 になり、全通知の ack を確かめて通る。
- 既存の試験との関係: `recovery_notice_continuation_*` の試験・`notice_run`・`INSURANCE`（240 秒）は変えていない。
  Tripwire の新しい欄は CTL_ENV に `lost_result_probe` が無ければ働かない。

## 再現の試験の結果（提出時の HEAD で実行）

- commit: 「dagbench-stall repro: 待ちの run の終わりの 2 回の書き込みの間で control 1 を殺す決定的な再現の試験を足す」
- 計画の check（`cargo nextest run -p celeris-campaign --test dagbench_process --no-tests=fail --no-fail-fast -E 'test(=recovery_notice_after_wait_stall_repro)'`
  の exit が 100 で、出力に `TIMEOUT|stalled \(|insurance [0-9]` が無いこと）→ check は exit 0。nextest は exit 100、
  `1 test run: 0 passed, 1 failed`、約 5.5 秒。失敗の文言:
  `the continuation of exp-uring lost the job result: control 1 died after the work unit was blocked on wait <wait_id> (run <run_id> left running), control 2 applied the notice of c0/exp-uring to that wait, and the continuation run re-submitted c0/exp-uring and opened a new wait that no notice can reach (CONTROL_LOST_RESULT c0/exp-uring wait_id=Some(..) run_id=Some(..) notice_seq=Some(2) copy=Some(0))`
- 同じ binary の他の 15 件（`-E 'not test(=recovery_notice_after_wait_stall_repro)'`）→ exit 0、`15 tests run: 15 passed`（42 秒）。
- `bash scripts/dev/test-affected.sh` はこの再現の試験を含むので、直すまで exit 100 になる（意図どおり。fix の unit で通す）。

## 範囲

- 変えた file: `crates/campaign/tests/dagbench_process.rs`（Tripwire の `lost_result_probe`、role `git_probe`、
  `write_git_shim`・`stall_repro_ctl`・試験 `recovery_notice_after_wait_stall_repro`）とこの記録。`crates/campaign/src`・
  task-dispatch・`INSURANCE` は変えていない。

## 提案（fix の unit へ）

1. 直し方の候補（どれを採るかは未決。高 risk の path なので設計の brief、必要なら ADR の付記を置く）:
   - A: 書き込み 1 と run の終わり（`runs.status = waiting`・`CheckpointSaved`・`WorkerFinished`）を同じ transaction にする
     （ADR-0090 D2 の「遷移と wait 行は同じ transaction」を run の行まで広げる）。
   - B: 持ち主の居ない run を閉じるとき、その run の wait 行が waiting なら `waiting` として閉じる（`ownerless_runs.rs`）。
   - C: `work_unit_continuation_context` が `after_wait` を run の状態ではなく、その run の wait 行（satisfied）から導く
     （`work_units.rs:1637`）。
2. A を採ると書き込み 1 だけが残る状態が無くなり、この試験の control 1 は shim が発火せずに走り切る（試験は
   `the git shim did not fire` で落ちる）。その場合は fix の unit が、停止点が無くなったことを試験の契約として書き直す
   （例: 同じ shim で「`waiting/running` の状態が一度も観測されない」ことを assert する）。B・C なら試験はそのまま通るはず（未確認）。
3. campaign の drive の静止の分岐（`celeris_side.rs:1269`）は、通知主導で poll が無効のときは来ない poll を待つ。
   同じ形の不整合で 600 秒回らずに理由を出して Err にするかを fix の unit で決める（直すかは未決）。
