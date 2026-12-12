---
title: dagbench_process の recovery_notice_continuation_celeris_after_wait が負荷の下で 240 秒止まる原因を特定し、決定的な再現を置いて製品側を直す
tasks: [01M9MMY3CPBA17GV9VNYGEXJ36]
status: done
updated: 2026-12-12
---
# dagbench_process の recovery_notice_continuation_celeris_after_wait が負荷の下で 240 秒止まる原因を特定し、決定的な再現を置いて製品側を直す

完了日: 2026-12-12

結論: 止まる原因は製品側（task-dispatch）にあった。WorkUnit の待ちの run の終わりは 2 回の transaction に分かれて書かれ、
間で control 1 が SIGKILL されると、control 2 の continuation の文脈から job の結果が落ちる。continuation は同じ job を投げ直して
誰も満たさない wait を開き、`CelerisSide::drive` は壁時計の上限（600 秒）まで空回りし、試験の保険（240 秒）が先に切れていた。
試験専用の git で control 1 をその間で止める決定的な再現 `recovery_notice_after_wait_stall_repro` を置き、
`work_unit_continuation_context`（`crates/task-dispatch/src/dispatcher/work_units.rs`）が job の結果を wait 行から導くように直した。
再現の試験は直す前の commit で exit 100、直した後の commit で exit 0。保険の延長・再試行・ignore・assert の弱化はしていない。

依頼: 人（rmaeda）が 2026-12-12 に決めた。task 01M9KX27182NFCEEGD255Q2S7H の進捗
[2026-12-12-replan-integration-repair-deps](2026-12-12-replan-integration-repair-deps.md) の「提案」3。
WU ごとの記録: [repro](2026-12-12-dagbench-notice-after-wait-stall/repro.md)・[fix](2026-12-12-dagbench-notice-after-wait-stall/fix.md)
（fix は子 task 01M9MS9T3CBE822MAXF27SKTTA の WU fix-ctx の記録）。設計は
[ADR 2026-12-12-dagbench-notice-after-wait-stall](../adr/2026-12-12-dagbench-notice-after-wait-stall.md) と、
[ADR-0090](../adr/0090-durable-wait-for-cluster-jobs.md)・[ADR 2026-12-09-wu-continuation-checkpoint](../adr/2026-12-09-wu-continuation-checkpoint.md)
の「付記 2026-12-12（dagbench-stall）」。基準は `git merge-base HEAD main`。

## 変更（commit の件名）

- `dagbench-stall repro: 停止の原因（待ちの run の終わりが 2 回の書き込みに分かれ、間の SIGKILL で continuation が job の結果を失う）を記録し、決定的な停止点が task-dispatch にしか無いので plan_issue にする`
  — repro.md の最初の版（原因の記録）。
- `dagbench-stall repro: 待ちの run の終わりの 2 回の書き込みの間で control 1 を殺す決定的な再現の試験を足す`
  — `crates/campaign/tests/dagbench_process.rs` に Tripwire の `lost_result_probe`、role `git_probe`、`write_git_shim`・
  `stall_repro_ctl`、試験 `recovery_notice_after_wait_stall_repro` を足した。repro.md を更新。
- `dagbench-stall adr: continuation の job の結果を WU の遷移と同じ transaction の wait 行から導く案 C を ADR に書き、ADR-0090 と 2026-12-09 に付記を足す`
  — ADR 2026-12-12-dagbench-notice-after-wait-stall（案 A・B・C の比較、D1〜D3）と 2 つの付記。
- `dagbench-stall fix: continuation の cluster_jobs を runs.status ではなく wait 行から導き、checkpoint を失った run の後も job の結果を渡す`
  — `work_units.rs` の `work_unit_continuation_context` と、試験 `wait_lost_run_end_continuation_carries_the_job_results_without_a_checkpoint`
  （`crates/task-dispatch/src/dispatcher/tests/cluster_job_wait.rs`）。
- `dagbench-stall fix: 直した箇所・理由・影響する経路と再現の試験の exit code、提出時の HEAD の検査を fix.md に記録する` — fix.md だけ。
- `dagbench-stall closeout: task の進捗に止まる原因・再現の試験の exit code・製品側の直しと守った制約を書く` — この file だけ。
- `dagbench-stall closeout: 進捗に提出時の HEAD の検査の結果・未解決・提案・本番への移行を書く` — この file だけ。

## 止まる原因（段 control_2_run_to_completion のどの待ちが何に依存して止まるか）

repro.md の「失敗の記録」「原因」から写す。行番号は提出時の HEAD のもの。ただし `work_units.rs` の行は直す前（repro の commit）の行。

### 失敗の log

task 01M9KX27182N の作業単位の check の log（`work-unit-checks/fix/…-3.log`、`work-unit-checks/closeout/…-4.log`）は同じ文だった:
`stage `control_2_run_to_completion` stalled (child did not exit; insurance 240s): control incarnation 2 …; last stdout line: None;`。
stderr の末尾は空。試験は 360 秒で FAIL し、panic は `dagbench_process.rs:322` の `Insurance::stalled`（`dagbench_process.rs:314` の
`Insurance::exit` から呼ばれる）。control 2 は `CONTROL_RESUMED` の後に stdout へ何も出さず、`drive failed:` も出していないので、
`CelerisSide::drive` は Err を返さずに 240 秒ループを回していた。

### 順序

1. control 1 は Tripwire（`Stop::AfterWait`）で 2 件目の WU の `wait_started` の ack の直後に止まる。1 件目の WU の stub は
   `wait_started`（`crates/campaign/src/dagbench/celeris_side.rs:663`）の後に `Terminal::Waiting`（同 665 行）を返して終わっている。
2. dispatcher はこの run の終わりを 2 回に分けて書く:
   - tx 1: `write_run_end`（`crates/task-dispatch/src/dispatcher/worker_finish.rs:634`）。WU の `running → blocked(cluster_jobs)` と
     `cluster_job_waits` の行を同じ transaction で書く（ADR-0090 D2）。
   - tx 2: `run_index_finish`（同 860 行）が `runs` の行を `waiting` で閉じ、`WorkerFinished`・`CheckpointSaved` を書く。
   - 間で dispatcher の thread は `kb_use`（833 行）と `record_run_write_sets`（843 行）のために campaign の repo で git
     （`rev-parse --git-dir`・`rev-parse --verify --quiet refs/heads/main`）を 2 組起こし、終了を待つ（`dispatcher/workspaces.rs:272`）。
3. observer は `CONTROL_ACKED` を読んで直ちに control 1 を SIGKILL する。tx 1 と tx 2 の間（通常の run の log で約 15 ms）に当たると、
   DB には「WU は blocked・wait 行は waiting・run の行は running・`WorkerFinished` も `CheckpointSaved` も無い」が残る。
4. control 2 で `reconcile_ownerless_runs`（`dispatcher/ownerless_runs.rs:87`）が run を `cancelled` で閉じる（同 161 行）。
   通知は tx 1 の wait 行に当たり、WU は `needs_continuation` になる。
5. `work_unit_continuation_context`（直す前の `work_units.rs:1629`）は `cluster_jobs` を窓の最後の run が `Waiting` のときだけ渡し
   （同 1637 行）、checkpoint が無ければ文脈ごと `None` を返す。最後の run は `cancelled` で checkpoint も無いので、文脈は `None`。
6. stub はこれを外部 node の最初の run として扱い、同じ論理 job を再投入して新しい wait を開く。新しい wait に当たる通知は来ない
   （元の通知は古い wait で ack 済み、重複の copy は `logical_consumed`（`celeris_side.rs:1015`）で抑止、poll は
   `dagbench_process.rs:598` の `enable_notices(ch, true)` で無効、poller は `celeris_side.rs:757` で常に失敗）。
7. drive は静止の判定で、waiting の wait があると何もせずに tick を続ける（`celeris_side.rs:1269`）。上限は fixture の
   `max_wall_secs`（600 秒）。試験の保険は 240 秒（`dagbench_process.rs:270`）なので、`ins.exit`（同 1197 行）が先に切れる。

### 依存の表

| 待ち | 何に依存するか | 止まる理由 |
|---|---|---|
| `Insurance::exit`（`dagbench_process.rs:1197`） | control 2 の child の exit | child の drive が終わらない |
| `CelerisSide::drive` の loop（`celeris_side.rs:1164` 以降） | 全 campaign の終端、または壁時計の `cap_wall`（600 秒） | 1 つの WU が blocked のまま終端にならない |
| 静止の分岐（`celeris_side.rs:1269`） | dispatcher の次の poll（壁時計） | poll は無効（`celeris_side.rs:757`）で来ない |
| `pump_notices` の有界 receive（`celeris_side.rs:1200`、50 ms） | External の push | 新しい wait に当たる通知は残っていない |
| continuation の `cluster_jobs`（直す前の `work_units.rs:1637`） | 最後の run の `runs.status == waiting` | 持ち主の居ない run が `cancelled` で閉じられた（`ownerless_runs.rs:161`） |

止まりは lease（lease_grace 600 秒）や孤児の引き継ぎの待ちではなく、continuation の文脈の欠落と drive の静止の分岐から起きる。
負荷の下で起きやすいのは、SIGKILL が tx 1 と tx 2 の間（約 15 ms）に当たる確率が上がるためと見ている（負荷との関係は未確認）。

## 再現の試験（recovery_notice_after_wait_stall_repro）

方法は testing guide の「試験専用の遅延フック」と「出来事待ち」。CPU 負荷・stress-ng・cargo の並走・確率的な反復は使っていない。

- 停止点: control 1 の `PATH` の先頭に置く試験専用の git（`write_git_shim`、`dagbench_process.rs:1477`）。worker の ledger に
  exp-uring の `external_wait_started` が載った後の `rev-parse --git-dir` で、role `git_probe`（`git_probe_role`、同 1453 行）を起こす。
  role は DB を読み取り専用で開き、「exp-uring の wait 行が waiting で、その run の `runs` の行が running」なら exit 0 で終わり、
  shim は control 1 を SIGKILL する。dispatcher の thread はその git の終了を待っているので、kill の前に tx 2 へ進めない。
  状態は時刻や負荷に依らずこの順で決まる。
- control 2: Tripwire の `lost_result_probe` が `wait_started` の ack の後に `notice.jsonl` を読み、その論理 job の通知が既に
  `notice_continuation` になっていれば `CONTROL_LOST_RESULT` を出して止まる。試験は試験自身の assert（同 1659 行）で落ちる。
  直した後は control 2 が走り切り、全通知の ack を確かめて通る。

| commit（件名） | コマンド | exit | 要点 |
|---|---|---|---|
| 直す前: `dagbench-stall repro: 待ちの run の終わりの 2 回の書き込みの間で control 1 を殺す決定的な再現の試験を足す` | `cargo nextest run -p celeris-campaign --test dagbench_process --no-tests=fail --no-fail-fast -E 'test(=recovery_notice_after_wait_stall_repro)'` | 100 | `1 test run: 0 passed, 1 failed`、約 5.5 秒。「the continuation of exp-uring lost the job result … CONTROL_LOST_RESULT c0/exp-uring」。出力に TIMEOUT・保険切れは無い（repro.md） |
| 直す前: `dagbench-stall adr: continuation の job の結果を …` | `cargo nextest run -p celeris-campaign --test dagbench_process --no-tests=fail -E 'test(=recovery_notice_after_wait_stall_repro)'` | 100 | 7.1 秒、同じ assert で落ちる（fix.md） |
| 直した後: `dagbench-stall fix: continuation の cluster_jobs を runs.status ではなく wait 行から導き、checkpoint を失った run の後も job の結果を渡す` | 同じ | 0 | 1 passed（fix.md） |
| 直した後: 同じ | `cargo nextest run -p celeris-campaign --test dagbench_process --no-tests=fail` | 0 | 16 tests run: 16 passed（`recovery_notice_continuation_*` の 6 件を含む。fix.md） |

## 製品側の直し（理由と影響する経路）

ADR 2026-12-12-dagbench-notice-after-wait-stall の D1・D2（案 C）のとおり。

- 直した箇所: `work_unit_continuation_context` だけ。`runs.status == Waiting`（`after_wait`）の判定を消し、`cluster_jobs` を窓の
  最も新しい run の run_id で `work_unit_cluster_jobs`（`dispatcher/cluster_job_wait.rs`。変えていない）から導く。checkpoint の
  導出値が無く `cluster_jobs` が `Some` なら checkpoint を JSON `null` にして文脈を作り、`previous_end` は `waiting(cluster_jobs)` にする。
- 理由: wait 行は WU の `blocked(cluster_jobs)` への遷移と同じ transaction（`write_run_end`。ADR-0090 D2）で書かれるので、
  「最後の run は job を待って終わった」ことの正本になる。`runs` の行は別の transaction（`run_index_finish`）で書かれる索引で、間で
  daemon が落ちると `cancelled` で閉じられる。案 A（2 回の書き込みを 1 つの transaction にする）は高 risk の `worker-finish` の順序の
  組み替えが要り、案 B（回収で `waiting` で閉じる）は checkpoint が失われているので通らず、lease の回収に WU の意味を持ち込む（ADR §2）。
- 影響する経路（ADR §4）:
  - tx 1 と tx 2 の間で daemon が落ちた run の後の continuation（本件）: 直す前は文脈 `None`、直した後は `cluster_jobs` を渡す。
  - `run_index_finish` が Err（warn だけ）で `runs` の行が `running` のまま回収された run の後: 本件と同じく結果が渡る。
  - 通常の待ちの後・wait が `timed_out`/`cancelled` の後・yield・予算切れ・回収・credential の再開の後: 値は変わらない。
- 変えていないもの: `worker_finish.rs`・`ownerless_runs.rs`・`leases.rs`・task-core・`docs/`（`ContinuationContext` の wire の形）・
  `crates/campaign/src`。fix の WU は `dagbench_process.rs` を 1 字も変えていない。
- 足した試験 `wait_lost_run_end_continuation_carries_the_job_results_without_a_checkpoint`: 直す前（`work_units.rs` だけを戻した作業ツリー）
  で exit 100、直した後で exit 0。`assert_replay_is_clean` で replay の差 0 も確かめた（fix.md）。

## 守った制約（提出時の HEAD で確認）

- `INSURANCE` は `dagbench_process.rs:270` で `Duration::from_secs(240)` のまま。
- `git diff $(git merge-base HEAD main) HEAD -- crates/campaign/tests/dagbench_process.rs` は追加だけ（削除 0 行）で、
  `recovery_notice_continuation_*` の 6 件・`notice_run`・`Insurance` の行は変わっていない。`#[ignore]`・再試行の追加は無い。
- 変えた file は dagbench_process の試験、task-dispatch の `work_units.rs` とその試験、ADR 3 本、進捗 3 本（下の一覧）。

## 変えた file（`git diff --name-only $(git merge-base HEAD main)`）

- `agent-docs/adr/0090-durable-wait-for-cluster-jobs.md`（付記）
- `agent-docs/adr/2026-12-09-wu-continuation-checkpoint.md`（付記）
- `agent-docs/adr/2026-12-12-dagbench-notice-after-wait-stall.md`
- `agent-docs/progress/2026-12-12-dagbench-notice-after-wait-stall.md`（この file）
- `agent-docs/progress/2026-12-12-dagbench-notice-after-wait-stall/fix.md`
- `agent-docs/progress/2026-12-12-dagbench-notice-after-wait-stall/repro.md`
- `crates/campaign/tests/dagbench_process.rs`（追加 265 行・削除 0 行）
- `crates/task-dispatch/src/dispatcher/tests/cluster_job_wait.rs`（追加 129 行）
- `crates/task-dispatch/src/dispatcher/work_units.rs`（追加 17 行・削除 18 行）

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

検査は commit「dagbench-stall closeout: task の進捗に止まる原因・再現の試験の exit code・製品側の直しと守った制約を書く」の HEAD で流した。
その後の commit はこの file の結果の追記だけ。

- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → exit 0（989 秒）。repo health は `mode=full`、base は main の merge-base、
  `verdict=pass`（fail_grade 0・new 0・worsened 0）。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
  nextest は `4157 tests run: 4157 passed (14 slow), 11 skipped`（603 秒）。`recovery_notice_after_wait_stall_repro` は 69.5 秒で pass。
  script bundle の SKIP は 0 件。fix.md に書いた `celeris::script_compare_cos_digest_ts_mode_falls_back_to_rust` の失敗はこの run では起きなかった。
- `cargo clippy --workspace -- -D warnings` → exit 0（68 秒）。
- `cargo fmt --all -- --check` → exit 0（出力なし）。
- `bash scripts/dev/check-doc-links.sh` → exit 0（`check-doc-links: ok`）。
- `bash scripts/dev/check-adr-numbers.sh` → exit 0（`check-adr-numbers: ok (494 files)`）。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。

## release の差し戻し（2026-12-12、exit 75 EX_TEMPFAIL）

release の準備は、別の release.sh が Cargo の成果物の lock を 30 分放さなかったため exit 75 で止まった。gate の試験は 1 本も走っておらず、
差し戻しはこの task のコードの不備によるものではない。コード・試験・ADR・config・scripts は変えていない（WU release-recheck の差分はこの file だけ）。

- release の準備の log `/local/celeris/state/releases/.deliveries/01M9MMY3CPBA17GV9VNYGEXJ36/<sha>/prepare.log` は 3 行だけで、`step` の行は 0 行:
  - `2026-12-12T15:51:47Z [release] host test sudo off by no_new_privs: …`
  - `2026-12-12T16:22:07Z [release] another release.sh sharing Cargo artifacts is running and did not finish within 1800s (lock: /local/celeris/state/releases/.lock-release)`
  - `2026-12-12T16:22:07Z [release] exit 75 (EX_TEMPFAIL) = busy, not broken; try again later or raise SD_VERIFY_LOCK_WAIT`
- lock を持っていたのは task 01M9MYR72RHTQ1G7PB47G7BBNR（replay-apply-hold）の release.sh。その log
  `/local/celeris/state/releases/.deliveries/01M9MYR72RHTQ1G7PB47G7BBNR/<sha>/prepare.log` は 15:28:15Z に始まり、15:41:03Z から
  16:28:42Z（verify の段）まで build と gate の段を書き続けていて、この task の待ち（15:51:47Z〜16:22:07Z）と重なる。
  lock file（0 byte）は持ち主を記録しないので、持ち主はこの時刻の重なりから判断した。
- 開始時の HEAD は main と同じ commit だった（`git log --oneline HEAD..main` は 0 行、`main..HEAD` も 0 行）。main の取り込み・rebase はしていない。

再検査（提出時の HEAD で実行。HEAD は main と同じ commit で、その上でこの file だけを変えた作業ツリー。commit『dagbench-stall release-recheck: …』はこの file だけを変える）:

- `cargo nextest run -p celeris-campaign --test dagbench_process --no-tests=fail` → exit 0。`16 tests run: 16 passed (1 slow), 0 skipped`
  （71.2 秒。slow は `recovery_notice_after_wait_stall_repro` の 71.2 秒）。build を含めて 166 秒。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（110 秒、`Finished dev profile`）。
- `cargo fmt --all -- --check` → exit 0（出力なし）。
- `bash scripts/dev/test-affected.sh` → exit 0（18 秒）。repo health は `mode=doc-only`、`verdict=pass`（fail_grade 0・new 0・worsened 0）、
  `test-affected: 試験対象の変更なし（docs のみ等）`。変えたのがこの file だけなので crate の試験は走らない。対象の試験は上の dagbench_process で流した。
  この task の crate の変更に対する test-affected.sh（nextest 4157 件 pass）は上の「証拠」節の closeout の run。
- `sh scripts/dev/check-doc-links.sh` → exit 0（`check-doc-links: ok`）。
- `sh scripts/dev/check-adr-numbers.sh` → exit 0（`check-adr-numbers: ok (494 files)`）。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。

## 未解決

- 待ちの run の終わりが 2 回の transaction（`write_run_end` と `run_index_finish`）に分かれること自体は残る。間で落ちた run は events では
  「cancelled で閉じた run」に見え、`CheckpointSaved` も残らない（ADR §6）。
- atomic task の continuation（`worker_finish.rs` の `build_continuation_context`）で同じ区間に落ちた場合の挙動は未確認（ADR D3・§6）。
- `CelerisSide::drive` の静止の分岐（`celeris_side.rs:1269`）は、通知主導で poll が無効のときも来ない poll を壁時計の上限（600 秒）まで待つ。
  同じ形の不整合が他にあれば、また 240 秒の保険切れとして出る（repro.md「提案」3。この task では変えていない）。
- `celeris::script_compare_cos_digest_ts_mode_falls_back_to_rust` は fix の WU の test-affected.sh で 1 回落ちた（CoS の fallback の行が 1 行多い）。
  単独では通り、この closeout の run でも通った。原因は未確認。

## 提案

1. `recovery_notice_after_wait_stall_repro` は直した後に約 67〜69 秒かかる。うち約 60 秒は試験の終わりで External の child が graceful の
   猶予（`stop_grace` 60 秒）を待つ時間。ほかの試験と同じく `ext.stop(Some(&mut || obs.shutdown_server()), "run_done")` で止めれば約 60 秒
   縮む（fix.md の提案）。
2. `CelerisSide::drive` は、poll が無効で waiting の wait だけが残って静止したとき、壁時計の上限まで回らずに理由を出して Err を返す方がよい。
   不整合が起きたときに 240 秒の保険切れではなく原因の文で落ちる（別の task。直すかは未決）。
3. 2 回の書き込みを 1 つの transaction にする案 A は、必要になったら別の ADR で、書き込みの統一を目的に決める（ADR §2）。
4. `script_compare_cos_digest_ts_mode_falls_back_to_rust` が負荷の下で落ちる原因を調べる task を起こす（再現できるかは未確認）。

## 本番への移行

無し（config・DB・migration の変更は無い）。
