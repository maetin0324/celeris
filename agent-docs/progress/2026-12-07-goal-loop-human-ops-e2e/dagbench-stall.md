---
title: goal-loop human-ops-e2e dagbench-stall（dagbench_process の celeris_after_wait が control 2 の完走の段で止まる不具合の調べ）
tasks: [01M985PAAG1T5AJKKCJXK0KR4Y]
status: blocked
updated: 2026-12-08
---
# goal-loop human-ops-e2e dagbench-stall（WorkUnit dagbench-stall）

## 結論
- この run では、止まる順序を決定的に再現できず、原因を特定できなかった。objective の指示どおり code（src・試験）は足さず、
  試したこと・確かめたこと・未確認の事項をここに書き、plan issue を出して止まった。
- 受け入れ条件 0・1（直す前は落ち、直した後は通る試験と owner の直し）は満たしていない。条件 2（INSURANCE 240 秒のまま、
  retries・`#[ignore]`・skip・nextest の設定の変更なし）は満たす（差分はこの記録だけ）。
- 基準は `$CELERIS_WU_BASE`。

## 症状（段 e2e の統合の check の log から）
- `integration-checks/integrate-e2e/1796706545662-5.log`: nextest 9082 試験のうち
  `celeris-campaign::dagbench_process recovery_notice_continuation_celeris_after_wait` だけが FAIL（360.089 s）。
  panic の文: `stage control_2_run_to_completion stalled (child did not exit; insurance 240s): control incarnation 2 ...;
  last stdout line: None; stderr tail: （空）`。同じ run で他の dagbench の試験は 61〜173 s の SLOW で通った。
- 読み取れること: control 2 は `CONTROL_RESUMED` の後に stdout へ何も出さず（libtest の `test role_entry ... ok` も出ていない）、
  stderr も空。つまり `CelerisSide::drive` は Err を返していない（Err なら `drive failed:` が stderr に出て exit 3）、
  campaign の status の assert も落ちていない（落ちれば panic の文が stderr に出る）。残る可能性は、(a) drive のループが
  終わらずに回り続ける（`cap_wall` = 600 s まで）、(b) どこかの呼び出しで塞がる、(c) drive の後の runtime の後始末で塞がる、のどれか。
  log からはどれかを区別できない。

## owner の経路（読んだ範囲）
- `crates/campaign/src/dagbench/celeris_side.rs` の `CelerisSide::drive`: tick → `pump_notices`（`NoticeChannel::receive`。
  保留中の通知があれば待ち 0、無ければ 50 ms の有界 receive）→ status の確認 → 静止（`quiescent`: in-flight の run の数 =
  論理時計の worker sleeper の数、かつ poll の数 = poll sleeper の数、が 3 tick 続く）なら最も早い期限（sleeper・到着・
  ext-sim の job の期限）へ論理時計と外部時計を進める。期限が無く `waiting` の wait があるときは何もせず tick を続ける
  （`None if !cluster_job_waits_waiting().is_empty() => {}`）。この枝は、通知が来ない限り `cap_wall`（600 s）まで回り続ける。
- 試験の control 1（`Tripwire`）は 2 件目の `wait_started` の ack の直後に、ext の Mutex を持ったまま tokio の worker thread で park する。
- `crates/campaign/src/dagbench/ipc.rs` の `NoticeChannel`: 登録前の通知は `hold` し、次の `receive` で再び渡す。
- `crates/task-dispatch/src/dispatcher/cluster_job_wait.rs` の `apply_cluster_job_notice`: wait が無ければ Held、閉じていれば Duplicate。

## 試したこと（どれも `$TMPDIR` の一時の仕掛けで行い、リポジトリには残していない）

| # | 仮説 | 方法（決定的な順序の注入） | 結果 |
|---|---|---|---|
| 1 | （基準） | `DAGBENCH_PROCESS_RAW_DIR` を付けて単独で 1 回 | pass、6.77 s。control 1 では exp-uring・exp-posix の wait は DB に入らず、control 2 で両 node が再実行され、保留の通知が新しい wait に解決された |
| 2 | control 1 が 1 件目の wait を DB に確定してから kill されると（負荷で親の kill が遅れる順序）、control 2 が終わらない | 試験の側で、`CONTROL_ACKED` の後に control 1 の `celeris.db` の `cluster_job_waits` が 1 行になるのを待ってから kill（73 ms で成立） | pass、7.77 s。control 2 は 1 件目の通知を最初の receive で既存の wait に適用し、2 件目は再実行の後に解決した。この順序では止まらない |
| 3 | 壁時計に依る処理（poll の間隔 30 s・instance の freshness 60 s・lease 等）が、control 2 が長く止められた後に止まる順序を作る | control 2 の起動から 0.8 s・2.0 s 後に control 2 だけを SIGSTOP し、35 s・65 s 後に SIGCONT（3 通りを並走） | 3 通りとも pass（42.5 s・72.6 s・72.7 s） |
| 4 | 親が stdout を読まず pipe が詰まって child が塞がる | `crates/campaign/src/dagbench/process.rs` を読んだ | 否定。stdout は読み取りの thread が無制限の `mpsc::channel` へ流し続ける |
| 5 | host の check slot（ADR 2026-11-12-host-check-slots）を、外側の test-affected が持つ枠と取り合って待つ | コードを読んだ | 否定（未実測）。枠を取るのは celeris の config（`SlotSource::from_env`）だけで、dagbench の dispatcher は枠を使わない |

- 前回の調べ（`agent-docs/progress/2026-11-21-strategy-v1-3/dagbench-flake.md`）の、control 全体への短い SIGSTOP/SIGCONT の stutter
  （20〜300 ms）でも止まらなかった。

## 未確認の事項
- 止まった control 2 が (a)・(b)・(c) のどれか。統合の run の raw（`process-events.jsonl`・`notice.jsonl`・`worker.jsonl`・`celeris.db`）は
  `DAGBENCH_PROCESS_RAW_DIR` が無いので残っていない。
- control 2 の中の thread の順序（drive のループの main thread と、run の後処理をする tokio の worker thread）による競合。
  例: `pump_notices` が wait を見つけて適用する時刻と、run の終了処理（`worker_finish` の transaction の後の処理・in-flight の
  集合からの除去）の前後。process 全体への SIGSTOP では作れず、試験の側からは割り込めない（src に試験専用の遅延フックが要る）。
- 静止の判定（in-flight の数 = worker sleeper の数）が、取り消された run の論理時計の sleeper（`spawn_blocking` の thread は
  run の future を落としても眠り続ける）で永久に崩れる順序があるか。dispatcher が自分の run を中断する経路
  （orphan takeover・run の期限）が control 2 の中で起きるかは確かめていない。
- 同じ試験が単独・並走（3 本）・SIGSTOP の下で 6〜73 s で通り、止まるのは workspace 全体の nextest（9000 試験超）の中だけ。

## 直し・足した試験
- 無し（原因を特定できなかったため、objective の指示で code を足していない）。

## 検査の結果（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- 下の「証拠」に書く。

## 提案
- 次の run（または replan した WU）は、止まった場合に (a)・(b)・(c) を区別できる情報を先に残す。例: control 2 の stall の報告で、
  panic の前に control 2 へ SIGQUIT 相当の thread dump を取る仕組みは Rust には無いので、代わりに統合の check の環境で
  `DAGBENCH_PROCESS_RAW_DIR` を設定して raw（`notice.jsonl`・`worker.jsonl`・`celeris.db`）を残し、保険が切れたときにその path を
  panic の文に出す（試験の側だけの変更で src は増えない）。
- raw が取れたら、`notice.jsonl` の最後の出来事と `cluster_job_waits` の state から、`waiting` の wait が通知を失った（(a) の枝）か、
  静止しない（in-flight と sleeper の数の食い違い）かを判定し、その順序に試験専用の遅延フックを置いて決定的に再現する。
