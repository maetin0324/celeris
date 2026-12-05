---
title: script_compare の試験の isolate_epoch の期待を timeout のやり直しと合わせる（release の準備の失敗の修復、WorkUnit epoch-retry）
tasks: [01M9297Q6DFJ8AMHNJ404ZJTH4]
status: done
updated: 2026-12-05
completed: 2026-12-05
---
# script_compare の試験の isolate_epoch の期待を timeout のやり直しと合わせる

完了日: 2026-12-05

2026-12-05 の delivery-repair のコメントで差し戻された配送の修復。基準は `$CELERIS_WU_BASE`（この WorkUnit の base。
`git merge-base HEAD main` と同じ commit）。production code・dispatcher の deadline・`crates/script-runtime`・`scripts/selfdeploy` は変えていない。

## 何が落ちたか

release の準備（`/local/celeris/state/releases/.deliveries/01M9297Q6DFJ8AMHNJ404ZJTH4/d64972536b50f12a45bbccd95e25d455bff61c39/prepare.log`）の
段 script-bundle-tests が exit 1（157.188 s）で落ちた。`72 tests run: 71 passed, 1 failed`。

```
FAIL [   1.582s] (15/72) celeris::script_compare_lane_rules script_compare_dispatch_match_rollback_and_replay
thread 'script_compare_dispatch_match_rollback_and_replay' (3780827) panicked at crates/celeris/tests/script_compare_lane_rules.rs:172:5:
assertion `left == right` failed
  left: 2
 right: 1
```

## 原因

- `support/script_compare.rs` の `dispatch_until_compared`（と `script_compare_cos_digest.rs` の `compare_pass`）は、dispatcher の 50 ms の
  deadline（`task_dispatch::script_policy::SCRIPT_CALL_DEADLINE`）の `timeout` を環境の遅さとしてやり直す。
- JS の実行中に deadline を過ぎると、`crates/script-runtime/src/actor.rs` の watchdog が V8 を止め、`recycle(Recycle::Watchdog)` が isolate を
  作り直す（`RuntimeStats` の `watchdog_terminations`・`restarts`・`generation` が 1 ずつ増える）。
- 記録の `isolate_epoch` は答えた actor の generation + 1（`crates/celeris/src/daemon/script_policy.rs` の `isolate_epoch`）。やり直した compare に
  答えるのは作り直した isolate なので epoch は 2 になり、epoch を 1 に固定した期待と矛盾した。

この task の差分が原因でないことの確認:
- `git diff --name-only e756fba6...d6497253 -- crates/script-runtime crates/celeris/src/daemon crates/task-dispatch/src/script_policy.rs crates/task-dispatch/src/script_policy_tests.rs crates/celeris/tests control-ts/src/domains/lane_rules* control-ts/src/domains/route_priority* control-ts/src/domains/cos_digest* control-ts/src/index.ts control-ts/scripts`
  → 0 行。task の差分（48 file）の control-ts は `control-ts/src/domains/project_controller.ts` とその試験だけで、`lane_rules` の判定の経路に無い。
- 同じ試験は main 側の release e756fba6c812 の gate（`/local/celeris/state/releases/e756fba6c812/gate.json`）の script-bundle-tests で
  exit 0、`72 tests run: 72 passed`（158.889 s）だった。
- 手元（負荷なし）では、直す前の期待のままでも作り直しが起きなければ通る（下の再現の `none`）。落ちるのは timeout の間に watchdog が
  isolate を作り直したときだけで、時間に依存する試験の期待の誤り。

## 直し方

- `crates/celeris/tests/support/script_compare.rs` に `assert_isolate_epoch(handle, isolate_epoch)` を 1 つ置いた。
  `handle.stats()` を読み、(1) `restarts == watchdog_terminations`（作り直しは timeout の watchdog だけ。heap 上限・明示の restart は落とす）、
  (2) `isolate_epoch == restarts + 1` を確かめる。file 先頭の待ちの方針の説明にも 1 文足した。
- 3 file の `assert_eq!(record.isolate_epoch, 1);` を `assert_isolate_epoch(&handle, record.isolate_epoch);` に替えた
  （`script_compare_lane_rules.rs`・`script_compare_route_priority.rs`・`script_compare_cos_digest.rs`）。3 file に helper を写していない。
- 試験を弱めていない: timeout が無ければ `restarts` は 0 で、期待は 1 のまま。新しく「作り直しが watchdog だけ」も見るので、
  heap 上限や予期しない restart で epoch が進んだ場合は直す前より厳しく落ちる。既存の試験は epoch を 1 に固定していたので、正しい
  やり直し（watchdog の後の Match）を誤りとして落とし、heap 上限の作り直しとの区別もできなかった。

## 直す前の失敗の決定的な再現（負荷なし）

一時の試験 file `crates/celeris/tests/zz_epoch_repro.rs` を置いて流した（commit していない。写しは run の成果物 dir の
`zz_epoch_repro.rs`、出力は `epoch-repro.log`）。`script_compare_lane_rules.rs` の (2) と同じ組み立てで、compare の前に isolate を作り直す。
- `restart`: `handle.restart()` で 1 回作り直す（watchdog ではない）。
- `watchdog`: 本物の bundle の末尾に、CPU を使わずに止まる領域 `zz_block`（`Atomics.wait`。watchdog の TerminateExecution で起きる）を足し、
  deadline 50 ms で呼ぶ。`Err(Timeout)` が返り、watchdog が isolate を作り直す。busy loop は使っていない。
- `none`: 作り直さない。

command（bundle は `control-ts/scripts/build-bundle.mjs` で `$TMPDIR/bundle` に作った。test-affected と同じ手順）:

```
CELERIS_SCRIPT_BUNDLE_DIR=$TMPDIR/bundle CELERIS_SCRIPT_REQUIRE_BUNDLE=1 \
  cargo nextest run -p celeris --test zz_epoch_repro --no-fail-fast
```

出力（exit 100、`5 tests run: 2 passed, 3 failed, 0 skipped`）:

```
FAIL repro_old_expectation_restart
  mode=restart record.isolate_epoch=2 stats=RuntimeStats { generation: 1, ..., watchdog_terminations: 0, heap_limit_hits: 0, restarts: 1, ..., timeouts: 0, ... }
  panicked at crates/celeris/tests/zz_epoch_repro.rs:79:5: assertion `left == right` failed  left: 2  right: 1
FAIL repro_old_expectation_watchdog
  mode=watchdog record.isolate_epoch=2 stats=RuntimeStats { generation: 1, ..., watchdog_terminations: 1, heap_limit_hits: 0, restarts: 1, ..., timeouts: 1, ... }
  panicked at crates/celeris/tests/zz_epoch_repro.rs:86:5: assertion `left == right` failed  left: 2  right: 1
FAIL repro_new_expectation_restart_rejected
  mode=restart record.isolate_epoch=2 stats=RuntimeStats { ..., watchdog_terminations: 0, restarts: 1, ... }
  panicked at crates/celeris/tests/support/script_compare.rs:766:5: only the timeout watchdog recycles the isolate  left: 1  right: 0
（通った 2 件: repro_new_expectation_watchdog・repro_new_expectation_none）
```

- 直す前の期待（epoch 1 の固定）は、明示の restart でも watchdog の作り直しでも release の準備と同じ `left: 2 right: 1` で落ちる。
- 新しい期待は、watchdog の作り直しの後（epoch 2 = restarts 1 + 1）と作り直しなし（epoch 1）で通り、watchdog でない restart は落とす（意図どおり）。

## 試験 LoC

`git show <base>:scripts/dev/source-size-report.py`・`.toml` を取り出し、base と HEAD の両方に
`--exclusive-classes --rev <rev> --format json` で当てた（両方 exit 0、consistent true）。

| 区分 | base | HEAD | 差 |
|---|---:|---:|---:|
| production（全言語） | 変化なし | 変化なし | 0 |
| 試験 external_test（全言語。差は Rust だけ） | 500,717 | 500,741 | +24 |
| own_total_with_tests | 1,094,950 | 1,094,974 | +24（Rust +24） |

+24 の内訳（`git diff --numstat`）: `support/script_compare.rs` +24 −1（helper の関数と doc comment、file 先頭の待ちの方針の説明 2 行）、`script_compare_route_priority.rs` +4 −3、
`script_compare_lane_rules.rs` +3 −3、`script_compare_cos_digest.rs` +3 −3（import の折り返しと assert の置き換え）。

## 変更（commit の件名）

- `goal-loop 2 epoch-retry: script_compare の isolate_epoch の期待を、timeout のやり直しでの watchdog の作り直しの回数 + 1 にする`
- `goal-loop 2 epoch-retry: 進捗に配送の修復の原因・再現・検査の結果を書く`

## 証拠（提出時の HEAD で実行。基準は $CELERIS_WU_BASE）

- `bash scripts/dev/test-affected.sh` → exit 0。`test-affected: crates: celeris celerisctl`、
  `control-ts の source から bundle を作った（…/script-bundle）。bundle を読む試験はこれを使い、SKIP を失敗にする`、
  `Summary [  91.484s] 979 tests run: 979 passed (2 slow), 2 skipped`、`test-affected: script bundle SKIP: 0 件`
- `CELERIS_SCRIPT_BUNDLE_DIR=$TMPDIR/bundle CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p celeris --test script_compare_lane_rules --test script_compare_route_priority --test script_compare_cos_digest --status-level pass`
  → exit 0、`25 tests run: 25 passed, 0 skipped`（`script_compare_dispatch_match_rollback_and_replay`・
  `script_compare_route_priority_dispatch_match_rollback_and_replay`・`script_compare_cos_digest_dispatch_match_replay_and_rollback` を含む）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `grep -rn "isolate_epoch, 1)" crates/celeris/tests/script_compare_*.rs` → 0 行

## 本番への移行

- config・DB の変更は無い。production code も変えていない（試験だけ）。
- 反映は人が行う: `scripts/selfdeploy/release.sh` で release を作り（gate の script-bundle-tests が通ることを確かめる）、
  `scripts/selfdeploy/verify.sh` で本番のデータに対して検証し、GUI の「リリース」画面から昇格する（`docs/ops/selfdeploy.md`）。
  この WorkUnit は release を作らず、昇格もしない。

## 未解決

- 無し。timeout が起きる頻度（50 ms の deadline）そのものは変えていない（範囲外。dispatcher の deadline は変えない指示）。

## 提案

- 無し。
