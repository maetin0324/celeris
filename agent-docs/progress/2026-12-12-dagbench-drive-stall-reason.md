---
title: CelerisSide::drive が、poll の無い waiting の wait だけが残って静止したら、壁時計の上限まで回らず理由付きの Err を返す
tasks: [01M9P4M5FT6VSPWEV6CP8W5T9H]
status: done
updated: 2026-12-12
---
# CelerisSide::drive が、poll の無い waiting の wait だけが残って静止したら、壁時計の上限まで回らず理由付きの Err を返す

完了日: 2026-12-12

結論: `CelerisSide::drive`（`crates/campaign/src/dagbench/celeris_side.rs`）は、poll が無効（通知主導）で、どの通知も当たらない
`waiting` の wait だけが残って静止したとき、壁時計の上限を待たずに `stalled: …` の Err を返す。Err の文は残った wait ごとに
wait_id・状態・task・WorkUnit の id・run・job の直近の状態を挙げる。静止を決定的に作る試験を足し、直す前の commit で
exit 100（120 秒の壁時計の上限まで回って `wall cap` の Err）、直した後の commit で exit 0（約 3〜5 秒）を確かめた。

依頼: 人（rmaeda）の決定を運用者が 2026-12-12 に取り次いだ（chat message 01M9P4EQQXE5XYWBB7AG18R139）。task 01M9MMY3CPBA17GV9VNYGEXJ36 の
進捗 [2026-12-12-dagbench-notice-after-wait-stall](2026-12-12-dagbench-notice-after-wait-stall.md) の「提案」2。提案 1 は
[2026-12-12-dagbench-repro-stop](2026-12-12-dagbench-repro-stop.md) で済んでいる。設計は
[ADR 2026-12-12-dagbench-notice-after-wait-stall](../adr/2026-12-12-dagbench-notice-after-wait-stall.md) の「付記 2026-12-12（drive の静止）」。
基準は `git merge-base HEAD main`。

## 実装前 brief

1. 根本原因: drive の静止の分岐は、`waiting` の wait があれば「dispatcher の次の poll を待っている」とみなし、論理時計を進めずに
   壁時計の上限（`cap_wall`、fixture は 600 秒）まで tick を続けていた。poll が無効な通知主導の測定では来る poll が無いので、
   通知の届かない wait が残ると上限まで空回りし、process の試験では 240 秒の保険（`INSURANCE`）切れとして出ていた（task 01M9MMY3CPBA の調べ）。
2. 責務 owner: 静止を判定する drive の `None` の枝（`celeris_side.rs`。判定は `CelerisSide::check_stall`）。owner 地図では campaign の DAG 検証（`docs/architecture-map.md`）。
3. 既存の再利用先: 静止の判定 `quiescent`（`QUIESCENT_TICKS` = 3）、`waiting` の wait を読む `cluster_job_waits_waiting`、poll を
   無効にする `Shared::poll_disabled` と断った回数 `poll_attempts`、job の状態の 1 行 `task_core::cluster_job::status_line`、
   診断の `recent_events`。試験は `dagbench_ipc.rs` の `spawn_server`・`channel`・`RouterTransport`・`api_common::admin_env`。
4. 選択肢:
   - A（採用）: 静止して次の出来事が無いとき、`waiting` の wait を「poll を待つ」理由にするのを poll が有効な場合に限る。poll が
     無効なら `stuck` と同じく静止の時点で Err にし、文に残った wait を挙げる。条件は今の静止の判定（回数）だけで決まる。
   - B: poll が無効な間の静止の回数か壁時計の長さに別の上限を置く。上限の値に根拠が無く、負荷で長さが変わる。不採用。
   - C: dispatcher の poll 失敗の起床（`poll_failure_wake_secs`）を待つ。1800 秒で壁時計の上限（600 秒）より長く、通知主導の測定の外。不採用。
5. 新しい状態・分岐・fallback・port: 新しい状態・fallback・port は無し。`None` の枝の判定を `check_stall` に移し、そこで
   `poll_disabled`（既存の欄）を読む。`stuck` の文も `check_stall` に移した（文面は同じ）。wait の 1 行を作る `wait_line` を足した。
6. 撤去対象: poll が無効でも `waiting` の wait があれば壁時計の上限まで tick を続けた分岐（guard 付きの `None` の arm）。
7. 不変条件: (a) poll の無い `waiting` の wait だけが残った静止は、残った wait を名指しする Err で終わる（新しい試験）。
   (b) poll が有効な wait は今までどおり poll を待つ（`ipc_external_survives_control_exit_mid_poll`。再起動後に壁時計の poll を待つ経路で、35〜41 秒かかって通る）。
   (c) 通知で進む通知主導の経路は Err にならない（`dagbench_notice_celeris_side_resumes_by_push_with_polling_disabled`、
   `recovery_notice_continuation_celeris_*`、`recovery_notice_after_wait_stall_repro`、`recovery_lost_response`）。

## 変更（commit の件名）

- `phase 1: ADR 付記で drive の静止（poll の無い waiting の wait だけが残る）の判定と理由を決める`
  — ADR 2026-12-12-dagbench-notice-after-wait-stall の末尾に付記を足し、front matter の tasks にこの task を足した。
- `phase 1: 通知の届かない waiting の wait だけが残る静止を作る試験を足す（直す前は壁時計の上限まで回って落ちる）`
  — `crates/campaign/tests/dagbench_ipc.rs` に `dagbench_notice_celeris_side_stall_names_the_waits_no_notice_can_reach` を足した。
- `phase 1: drive は poll が無効で通知の届かない waiting の wait だけが残って静止したら、残った wait を挙げた理由の文で Err を返す`
  — `celeris_side.rs` の `drive` の `None` の枝と、Err の文を作る関数。試験に Err の文を stderr に出す 1 行（`eprintln!`）を足した。
- `phase 1: 進捗に drive の静止の判定・試験の exit code・検査の結果を書く` — この file の最初の版。
- `phase 1: drive の静止の判定を check_stall に寄せ、dagbench module の本体行を base より増やさない`
  — 前の commit の後の test-affected.sh で repo health の `size.responsibility-growth` が fail した（dagbench module の本体行の
  合計が閾値 8000 を超えていて、base 13182 → 13220 に増えた）。判定を `check_stall`（`None` の枝は 1 行）と `wait_line` に
  まとめ、WorkUnit の key の照会をやめた。同じ file の `std::sync::atomic::Ordering::SeqCst` の 9 か所を `use` の 1 行に寄せ、
  rustfmt の折り返しを減らした（挙動は変えない）。dagbench module の本体行は 13180（base 比 -2）。
- `phase 1: 進捗に提出時の HEAD の dagbench の試験と検査の結果を書く` — この file だけ。

## 静止の判定（条件と理由）

ADR の付記に同じ内容を書いた。

- 条件: drive の静止の分岐（`quiescent` が真で、次の出来事が無い `None` の枝。判定は `check_stall`）で、`waiting` の wait が 1 件以上あり、poll が無効
  （`enable_notices(_, true)`）なら Err を返す。
  - 静止は回数で決める（今までどおり）: 連続 `QUIESCENT_TICKS`（3）回の tick で、in-flight の run と走っている poll が全て論理時計の
    sleeper で、論理時計の generation が変わらない。各 tick は `dispatcher.tick()` と `pump_notices`（有界 receive。届いている通知は
    すぐ返り、保留の通知もその tick で `waiting` の wait と照合し直す）を含む。
  - 次の出来事が無い: sleeper の期限・未投入の campaign の到着・ext-sim の job の期限（論理時計で今より後）のどれも無い。
  - 壁時計の長さは条件に入れない。
- 理由: poll が無効なら、`waiting` の wait を閉じるのは通知だけである。External は drive が外部時計を進めたとき（`ExtBackend::advance`）
  にだけ通知を作り、作った通知は次の receive ですぐ届く。静止の 3 tick の receive で届いた通知はその wait に当たらなかった
  （当たれば wait は閉じ、continuation の run が in-flight になって静止が切れる）。進める期限も無いので新しい通知も来ない。
  dispatcher の側で通知なしに wait を閉じる経路は、失敗の poll が `poll_failure_wake_secs`（既定 1800 秒）続いたときの起床と、
  wait の期限（`MAX_WAIT_SECS_CEILING` の 14 日）の 2 つで、どちらも壁時計の上限（`max_wall_secs` 600 秒）より長い。
- 変えないもの: poll が有効な wait の分岐（再起動した dispatcher が壁時計で `poll_secs` 経つまで poll し直さない間は tick を続ける）、
  `waiting` の wait が無い静止の `stuck: …`（文面も同じ）、`QUIESCENT_TICKS`、通知の receive の待ち時間。

## 試験（dagbench_notice_celeris_side_stall_names_the_waits_no_notice_can_reach）

方法は testing guide の方法 4（試験専用の注入）。CPU 負荷・stress-ng・cargo の並走・確率的な反復・process の kill は使っていない。

- 注入: 通知の窓口（`NoticeChannel`）を、job を 1 件も受けない別の External（試験の中の IPC server、ledger は `jobless-ext.jsonl`）に
  つなぐ。job は `CelerisSide::new` の in-process の ExtSim で完了する。通知は窓口に届かないので、外部 node（k2-mini の exp-posix・
  exp-uring）の wait は `waiting` のまま残る。この静止は時刻・負荷に依らずに起きる。
- 試験は `spec.caps.max_wall_secs` を 120 秒に縮める（fixture の 600 秒は nextest の打ち切りの 600 秒と同じ）。直した後の drive は
  上限より前に静止を判定するので、通過はこの値に依らない。
- assert: drive が Err を返す。文が `stalled:` で始まり `wall cap` を含まない。DB の `waiting` の wait が 1 件以上あり、その全ての
  wait について文が `wait <wait_id> (waiting,` を含む。注入が効いたこと（窓口の External の `physical_launch` が 0 件、通知の受信が
  0 件、各 wait の job が in-process の ExtSim で `external_job_completed`）。
- 守る不変条件と、既存の試験で検出できない理由: 試験の doc comment に書いた（既存の dagbench の試験は全て通知が wait に当たって
  走り切るので静止の分岐を通らない。`recovery_notice_after_wait_stall_repro` も製品側の直しの後は静止しない）。

| commit（件名） | コマンド | exit | 要点 |
|---|---|---|---|
| 直す前: `phase 1: 通知の届かない waiting の wait だけが残る静止を作る試験を足す（直す前は壁時計の上限まで回って落ちる）` | `cargo nextest run -p celeris-campaign --test dagbench_ipc --no-tests=fail -E 'test(=dagbench_notice_celeris_side_stall_names_the_waits_no_notice_can_reach)'` | 100 | `FAIL [ 120.790s]`、`1 test run: 0 passed, 1 failed`。panic は試験の `expect_err` の後の assert で、drive の Err は `wall cap 120s exceeded at logical 1620 (2672 ticks, statuses [Ready])`（壁時計の上限まで 2672 tick 回った） |
| 直した後: `phase 1: drive は poll が無効で通知の届かない waiting の wait だけが残って静止したら、残った wait を挙げた理由の文で Err を返す` | 同じ（`--no-capture` を付けて Err の文を見た） | 0 | `PASS [ 4.998s]`（もう 1 回は 2.779 秒）。Err は `stalled: …` で、exp-posix・exp-uring の 2 件の wait を `work unit <id> <key>` の形で挙げた |
| 直した後（提出の形）: `phase 1: drive の静止の判定を check_stall に寄せ、dagbench module の本体行を base より増やさない` | 同じ（`--no-capture`） | 0 | `PASS [ 5.122s]`。Err の文の先頭: `stalled: only cluster job waits that neither a poll nor a notice can reach remain at logical 1620 (polling disabled, 2 poll attempts refused; no received notice matched them and nothing is due on the external clock): wait 01M9PANB8P44… (waiting, task 01M9PAN7P2QS…, unit 01M9PAN8903Z…, run 01M9PANAKC98…, jobs 1 (?)); wait 01M9PANBC0EB… (waiting, task 01M9PAN7P2QS…, unit 01M9PAN8902N…, run 01M9PANAG1WZ…, jobs 2 (?)); campaigns [Ready]; recent events: …`（id は試験の一時 DB の値。ここでは途中を略した） |

直す前と直した後で静止の論理時刻（1620）は同じで、直した後は静止を判定した時点で止まる。

## 正常に進む経路（既存の試験）

提出時の HEAD（commit『phase 1: drive の静止の判定を check_stall に寄せ、dagbench module の本体行を base より増やさない』）で、
campaign の dagbench の試験 binary（`dagbench_*`）を全部流した。

- `cargo nextest run -p celeris-campaign --no-tests=fail --no-fail-fast --status-level pass -E 'binary(/^dagbench_/)'` → exit 0。
  `147 tests run: 147 passed (8 slow), 5 skipped`（154 秒）。skip は `#[ignore]` の反復・再生成の入口（dagbench_harness.rs）で、この task では変えていない。
- うち通知主導で poll が無効の経路: `dagbench_notice_celeris_side_resumes_by_push_with_polling_disabled`（10.0 秒）、
  `recovery_notice_continuation_celeris_after_accept`（12.1 秒）・`_after_wait`（12.0 秒）・`_probe`（6.9 秒）、
  `recovery_notice_after_wait_stall_repro`（12.3 秒）、`recovery_lost_response`（14.8 秒）。どれも Err にならずに通った。
- poll が有効で、再起動後に壁時計の poll を待つ経路: `ipc_external_survives_control_exit_mid_poll`（41.1 秒）が通った。
- 新しい試験 `dagbench_notice_celeris_side_stall_names_the_waits_no_notice_can_reach` は 5.1 秒で通った。
- 直しの最初の形（commit『phase 1: drive は poll が無効で…』）でも同じ 147 件が通った（161 秒）。

## 守った制約（提出時の HEAD で確認）

- `crates/campaign/tests/dagbench_process.rs` は変えていない（`git diff $(git merge-base HEAD main) HEAD -- crates/campaign/tests/dagbench_process.rs`
  は空）。`INSURANCE` は `Duration::from_secs(240)` のまま。`#[ignore]`・再試行の追加、assert の弱化は無い。
- task 01M9MMY3CPBA の直し（`work_unit_continuation_context` が `cluster_jobs` を wait 行から導く。`work_units.rs` の
  `self.work_unit_cluster_jobs(t, &wu.id, &last.run_id)`）は残っている。`crates/task-dispatch` の差分は空。
- 本番の DB・config は変えていない。

## 変えた file（`git diff --name-only $(git merge-base HEAD main)`）

- `agent-docs/adr/2026-12-12-dagbench-notice-after-wait-stall.md`（付記と front matter の tasks）
- `agent-docs/progress/2026-12-12-dagbench-drive-stall-reason.md`（この file）
- `crates/campaign/src/dagbench/celeris_side.rs`
- `crates/campaign/tests/dagbench_ipc.rs`

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

検査は commit『phase 1: drive の静止の判定を check_stall に寄せ、dagbench module の本体行を base より増やさない』の HEAD で流した。
その後の commit はこの file の結果の追記だけ。開始時と提出時に `git log --oneline HEAD..main` は 0 行（main の取り込み・rebase はしていない）。

- `bash scripts/dev/test-affected.sh` → exit 0（896 秒）。repo health は `mode=full`、base は main の merge-base、`verdict=pass`
  （fail_grade 0・new 0・worsened 0・existing 742）。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
  nextest は `4167 tests run: 4167 passed (11 slow), 11 skipped`（549 秒）。script bundle の SKIP は 0 件。
  - 1 回前（commit『phase 1: 進捗に drive の静止の判定…』の HEAD）の test-affected.sh は exit 1（199 秒）だった。repo health の
    `size.responsibility-growth` が `crates/campaign/src/dagbench` の本体行の合計 13220（base 13182、閾値 8000）を worsened として
    fail にした。直しを短くまとめた commit の後は 13180（base 比 -2）で pass。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（117 秒、`Finished dev profile`）。
- `cargo fmt --all -- --check` → exit 0（出力なし）。
- `sh scripts/dev/check-doc-links.sh` → exit 0（`check-doc-links: ok`）。
- `sh scripts/dev/check-adr-numbers.sh` → exit 0（`check-adr-numbers: ok (494 files)`）。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。

## 未解決

- `pump_notices` の保留の通知（`NoticeChannel::hold`）が残っている間、receive は待たずに返り（`wait_ms` 0）、通知主導の drive は
  `TICK_GAP` も挟まないので、tick の間隔が短くなる。保留の通知が残ったまま静止したときの drive の挙動（判定までの tick の間隔を含む）は
  試験していない（未確認。この task では変えていない）。

## 提案

無し。

## 本番への移行

無し（config・DB・migration の変更は無い。変えたのは測定の driver と試験と文書）。
