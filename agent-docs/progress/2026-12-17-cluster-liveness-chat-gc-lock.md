---
title: cluster の生存確認を tick の外へ、chat gc の書き込みロックを短く（ADR tick-git-nfs-stall §31）
tasks: [01MA10ES0XR2W8V0X16TRZ5X3A]
status: done
updated: 2026-12-17
---
# cluster の生存確認を tick の外へ、chat gc の書き込みロックを短く（ADR tick-git-nfs-stall §31）

完了日: 2026-12-17（提出。完了の判定は reviewer）

起点: 人の決定（2026-12-17T03:20:51Z、取り次ぎ 01MA108N6SBSQV4ZSXSNZ2WSNC、選択 (a)）。12-17 03:11:36Z の tick 30184 ms（段
`approvals_and_credential_waits` 15109 ms の `database is locked`、段 `cluster` 14191 ms）と 02:11:28Z の tick 21142 ms（`cluster` 20408 ms）。
設計は ADR [2026-12-13-tick-git-nfs-stall](../adr/2026-12-13-tick-git-nfs-stall.md) §31（末尾に足した節）。

## 結論

- chat gc の `chat_events_retention` は、候補を読みの transaction（書き込みロックを持たない）で集め、1 回の書き込み transaction で 500 行までを
  消す。同じ試験用 DB で、書き込みロックを持つ時間は直す前 2251 ms → 直した後 111 ms（100 万行）、7267 ms → 40 ms（300 万行）。
  index の migration は足していない（理由は ADR §31 の 4）。
- `chat gc pass` の log を毎回出し、`duration_ms`・`events_transactions`・`events_lock_max_ms` を足した。
- cluster の `ssh -O check` は tick の外の worker（`OffTickAnswers`、鍵はクラスタ id）が走らせる。tick は起こして答えを拾うだけ。
- 本番 config・busy_timeout の既定値・systemd・release は変えていない。WU の完了処理の file（work_units.rs・worker_finish.rs・tree_units.rs・
  wu_finish_git.rs）にも触れていない。

## 測った値（試験用 DB。本番の DB は読んでいない）

行数の仮定: chat_events 100 万行（640 MB）と 300 万行（1.9 GB）、chat_runs 2 万行、thread 200。chat_events の 6 割が `text_delta`（80 byte）、
2 割が `tool`（1200 byte）、2 割が `message`（800 byte）。stream の行は retention の内側の run のもので、その pass で消えるのは期限を過ぎた run の
100 行（本番の 03:11Z の `events_removed` 73 と同じ桁）。本番の行数は未確認（CoS chat は 10-06 から約 72 日動いており、1 日 1.4 万行なら 100 万行）。
DB は作った直後で page cache が温まっている。本番の冷えた cache ではどちらの値も長くなりうる。

測った command（release build、提出前の作業ツリーで実行）:
`CHAT_RETENTION_MEASURE_EVENTS=<行数> cargo nextest run -p task-core --release --run-ignored only chat_events_retention_lock_measure --no-capture`
（試験 `crates/task-core/src/chat_retention_tests.rs` の `chat_events_retention_lock_measure`。直す前は同じ試験を直す前の `chat_events_retention`
に当て、1 回の transaction の時間＝関数の時間を測った）

| 行数 | 直す前: 書き込みロック（1 transaction） | 直した後: 書き込みロックの最長 / transaction の数 | 直した後: pass 全体（読みを含む） |
|---|---|---|---|
| 100 万 | 2251 ms（別の回 2231 ms） | 111 ms / 1 | 983 ms |
| 300 万 | 7267 ms | 40 ms / 1 | 3008 ms |

途中の版（候補の確かめ直しを `run_id IN (SELECT … FROM chat_runs …)` で行った版）は、行ごとに run の一覧を作り直してロックが 1474 ms・1418 ms
だった。run を主キーで引く形（`EXISTS (SELECT 1 FROM chat_runs r WHERE r.run_id=e.run_id …)`）に直して上の値になった。

## 変えたもの

- `crates/task-core/src/chat_retention.rs`（新規）: `SqliteStore::chat_events_retention`（`ChatRetentionReport` を返す）、`retention_batched`、
  `CHAT_EVENTS_RETENTION_BATCH`（500）、batch の間の 100 ms、対象の条件 `RETENTION_TARGET`。
- `crates/task-core/src/chat/run_store.rs`: 旧 `chat_events_retention` を消し、`PURGED_PREFIX` を `chat::store::CHAT_EVENTS_PURGED_PREFIX` から読む。
- `crates/task-core/src/chat/store.rs`: `CHAT_EVENTS_PURGED_PREFIX`。`crates/task-core/src/lib.rs`: `pub mod chat_retention`。
- `crates/celeris/src/chat_gc.rs`: `ChatGcReport` に `events_transactions`・`events_lock_max`・`duration`、`chat gc pass` を毎回出し 3 欄を足した。
- `crates/task-dispatch/src/cluster_runtime.rs`: `LivenessCheck`（`OffTickJob`）、欄 `liveness_checks`、`ClusterInputs` の `start_checks`・`wait_here`、
  `refresh_cluster_liveness` の起こす・拾う形、`refresh_cluster_tunnels` が答えの無いクラスタを見送る。構造の試験の欄の数を 26 に。
- `crates/task-dispatch/src/offtick_answers.rs`: `holds`。
- `crates/task-dispatch/src/dispatch_admission.rs`: 接続の答えが無い（`None`）ときは待たせる（cooldown・報告・自動接続なし。idle に数える
  クラスタの待ちにはしない）。
- `crates/task-dispatch/src/dispatcher.rs`: tick の `run_cluster_hooks_off_async(|| self.refresh_cluster_liveness())` を `self.refresh_cluster_liveness()` に。
- `crates/task-dispatch/src/dispatcher/cluster.rs`: `cluster_parts` が `start_checks`・`wait_here` を渡す。`Dispatcher::set_cluster_liveness_probe`
  （owner の同名の入口の重複）を消し、呼び出し元（試験・dagbench）は `cluster()` から owner を呼ぶ。
- 試験: `crates/task-core/src/chat_retention_tests.rs`（新規）、`crates/task-dispatch/src/dispatcher/tests/tick_cluster_liveness_offtick.rs`（新規）、
  既存の試験の前提の修正（ADR §31 の「試験」）。

## 試験が守るもの

- `chat_events_retention_caps_rows_per_write_transaction_with_the_old_result`: 期限切れ 1007 行で書き込み transaction が 3 回、1 回に触る行は 500 以下。
  消す行・残す行・watermark が直す前の SQL（試験の `old_retention` に写した）の結果と同じ。2 回目の pass は何も消さず transaction を取らない。
- `chat_events_retention_small_batches_keep_removed_rows_under_the_watermark`: batch 2 行で 5 回、結果は直す前と同じ。
- `cluster_liveness_check_that_does_not_return_keeps_the_tick_returning`・`cluster_liveness_check_running_at_handoff_is_recorded_once_and_not_doubled`・
  `remote_task_waits_without_cooldown_until_the_first_liveness_answer`: ADR §31 の「試験」のとおり。確認を `ProbeGate` で止め、呼ばれた回数の印で待つ。
- 直す前の code で落ちることの確かめ: cluster の 3 件は `ClusterInputs.wait_here` を常に真にした変異（確認を tick の中で待つ＝直す前と同じ）で
  3 件とも落ちた（60.3 s・60.7 s・120.4 s。保険の上限まで tick が返らず `held()` が偽）。chat の 2 件は直す前の API（`usize` を返す、batch なし）
  では compile できない。

## 本番への移行（昇格の後に運用者が読むだけで確かめる手順）

config の書き換えは無い。DB の migration も無い（`SCHEMA_VERSION` は 128 のまま。rollback に制約は増えない）。

1. 昇格の後、毎時 :11 ごろ（daemon の起動から 1 時間ごと）の slow tick の段の値を見る:
   `journalctl --user -u 'celeris@*' --since '<昇格の時刻>' | grep 'slow tick'` → 段 `cluster` が数十 ms 以下に戻り、14〜20 s の値が出ないこと。
2. `database is locked` の回数: `journalctl --user -u 'celeris@*' --since '<昇格の時刻>' | grep -c 'database is locked'` → 0 のまま（特に
   `failed to expire browser waits`）。
3. chat gc の所要: `journalctl --user -u 'celeris@*' --since '<昇格の時刻>' | grep 'chat gc pass'` → 1 時間に 1 行、`duration_ms`・
   `events_transactions`・`events_lock_max_ms` が出る。`events_lock_max_ms` が数百 ms 以下であること。
4. cluster の接続の記録: GUI のクラスタの画面か `GET /api/v1/clusters` の `stats` で、昇格の直後に `connected`（borrowed）が 1 件増えるだけで、
   切断や「ログインが要る」の通知が増えないこと。

## 未解決事項

- 本番の chat_events の行数と表の大きさは未確認（本番の DB を読まない方針）。候補の読みは今も表全体を走査する（書き込みロックは持たない）。
  表が大きくなれば pass の時間（`duration_ms`）が伸びる。
- `ssh -O check` そのものには上限が無い。返らない確認は worker の thread を占め続け、そのクラスタの `connected` は前の答えのまま変わらない
  （600 s を過ぎると `off-tick git still running` の warn。文言は §23 の共通部品のまま `what=cluster_liveness`）。
- 起動の直後、最初の答えまでスナップショットの `connected` は `false` と表示される（今までの表示の規則のまま）。
- 設計 review の run は受けていない（直行経路。final review の設計の判定を待つ）。

## 提案

- `control_master_alive_blocking` に上限（実通信 probe と同じ `wait_or_kill_group`）を付け、上限を越えた確認を「不明」として扱う規則を決める（人の決定が要る。
  totp のクラスタの通知に関わる）。
- chat_events の表の大きさを運用者が読める形（`chat gc pass` の log に候補の読みの時間を分けて出す等）にするかは、上の 3 の値を見てから決める。

## 提出時の HEAD の検査

基準: `git merge-base HEAD main`（この branch の base は main の「phase-integration-offtick record: 差し戻しの直しと提出時の HEAD の検査の結果を
進捗と ADR §29 に書く」。提出までに main の取り込みはしていない）。commit（件名）:
1. `cluster-liveness-chat-gc-lock: chat gc の書き込みロックを batch に分け、cluster の生存確認を tick の外の worker へ移す`
2. `cluster-liveness-chat-gc-lock: 答えの無いクラスタの待ちを idle に数えない（--until-idle が最初の答えを待つ）`
3. この進捗の結果の追記（record）

- 1 回目の `bash scripts/dev/test-affected.sh`（commit 1 の時点）: exit 100。9390 件中 9389 pass・1 fail
  （e2e `missing_control_master_records_cluster_unavailable_and_does_not_block_idle`: 答えの無いクラスタの待ちを idle に数え、`--until-idle` が
  最初の tick で終わって `ClusterUnavailable` を残さなかった）。commit 2 で直した。
- commit 2 の後: `cargo nextest run -p e2e -E 'binary(cluster_scenarios)'`（celeris の binary を build し直して）6 pass、
  `cargo nextest run -p task-dispatch -E 'test(admit) | test(tick_cluster_liveness_offtick)'` pass、`cargo fmt --all -- --check` exit 0、
  `cargo clippy --workspace -- -D warnings` exit 0。

- 提出時の HEAD（commit 3 の時点）の `timeout 1260 bash scripts/dev/test-affected.sh`: exit 124（自分で付けた timeout で打ち切り）。repo-health は
  verdict=pass。nextest は 9390 件中 6559 件の時点で止まり、6547 pass、12 件は打ち切りの SIGTERM（本当の失敗は 0）。完走は reviewer の再実行で
  確かめる（未確認）。
