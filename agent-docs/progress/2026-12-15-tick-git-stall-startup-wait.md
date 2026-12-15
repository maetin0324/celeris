---
title: tick_git_stall の試験の harness は daemon の起動の出来事を待ってから偽の git の待ちを数える
tasks: [01M9X57WBXRC60F5ZRSK7KF49N]
status: done
updated: 2026-12-15
---
# tick_git_stall の試験の harness は daemon の起動の出来事を待ってから偽の git の待ちを数える

完了日: 2026-12-15

起点: [2026-12-14-repair-finish-offtick](2026-12-14-repair-finish-offtick.md) の「提案」4。attempt 4 の 1 回目の
`bash scripts/dev/test-affected.sh` で、`celeris::instance_handoff` の `tick_git_stall_*` の 3 件が同じ時刻（host の load average
約 25）に「fake git did not reach the requested subcommand」で落ちた（単独では 3 件とも pass）。

## 原因

`crates/celeris/tests/support/tick_git_stall.rs` の `stalled_git` は、本物の daemon（`old`）を spawn した直後から、偽の git が
止めた印（`entered`）を実時間の上限 15 s で待っていた。daemon の起動の処理（instance の行の登録の後の dispatcher・API・
script layer の用意）が終わり tick の loop に入るまで、偽の git を読む処理（dispatch・delivery の pass）は始まらない。
host の負荷で起動が 15 s を超えると、偽の git の不具合が無くても落ちた。

## 変えた行（基準は `git merge-base HEAD main`。行番号は提出時の HEAD）

- `crates/celeris/tests/support/tick_git_stall.rs`
  - `:13` `FAKE_GIT_WAIT`（15 s）: 偽の git に届くまでの待ちの上限。起動の出来事を見た時から数える。値は直す前の 15 s と同じ。
  - `:17` `DaemonState`（`Starting`・`Ticking`・`Exited`）と `:157` `Daemon::state`: 起動の出来事は「`old` の instance の行の
    `heartbeat_at` が `started_at` より進んだ」こと。登録（`Supervisor::start`）は `heartbeat_at = started_at` で書き、tick の
    loop の最初の `supervise_role`（`Supervisor::step`）が heartbeat を進める。偽の git を読む tick の処理はこの後に始まる。
    process が先に終われば（config の誤りなど）`Exited` を返し、待ち続けない。
  - `:30` `NotReached`（`DaemonNotStarted`・`FakeGitNotReached`）と `Display`: 落ちたときの message を分ける。
    - 起動しなかった: `daemon did not start: its instance row got no tick heartbeat within 120s of spawning`
    - 起動の前に終わった: `daemon did not start: it exited before its first tick (<exit status>)`
    - 起動したが届かなかった: `daemon started (first tick <経過> after spawning), but the fake git did not reach the requested subcommand within 15s of that tick`
  - `:59` `await_fake_git`: 起動の出来事を上限 `STATE_WAIT`（120 s。`instance_handoff.rs` の既存の定数で、同じ file の
    起動と引き継ぎの待ちが使う）で待ち、起動を見てから偽の git を上限 `FAKE_GIT_WAIT` で待つ。
  - `:361` `stalled_git` の待ちを `await_fake_git` に替えた（message に subcommand・delivery と `old.log` の全文を付ける）。
  - `:178` `Daemon::drop`: `state` が終わった子を回収した後に、同じ pid へ SIGTERM を送らない（回収済みの pid は再利用されうる）。
  - `:441` 試験 `tick_git_stall_harness_counts_the_fake_git_wait_from_the_daemon_start`（新規、`#[tokio::test(start_paused = true)]`）。
- `crates/celeris/tests/support/wait.rs`: `wait_until` の期限を `std::time::Instant` から `tokio::time::Instant` に替えた。
  眠り（`tokio::time::sleep`）と同じ時計で期限を測るので、時計を止めた試験でも上限が切れる。時計を止めない試験では
  2 つは同じ時刻を返す（読み手の `instance_handoff.rs`・`unpromoted_release.rs` の動きは変わらない）。
- `agent-docs/guides/testing.md`: 方法 1 に `start_paused` の例（この試験と `script_exhaustive_tests.rs`）を足し、
  「このリポジトリには例が無い」を消した。方法 2 に「前の出来事に依る待ちは、前の出来事を見てから数える」の例を足した。

### 変えていないもの

- 偽の git に届いた後の観測: `OBSERVE`（3 s、`:10`）の 3 回の待ち（dispatch・heartbeat・引き継ぎ）、合計 9 s が delivery の
  git read timeout 20 s より短いこと、assert（`finished`・`held`・`requested`・`heartbeat && handed_off && dispatched`）。
- `:405` の `finished` の待ち（15 s）は同じ形ではない。試験が gate を開けた後に、gate の `read` で止まっていた偽の git が
  本物の git を終えるまでの待ちで、daemon の起動を含まない。変えていない。
- 本番の code（`crates/*/src`）、ADR `2026-12-13-tick-git-nfs-stall`、`Cargo.toml`（`tokio` の `test-util` は celeris の
  dev-dependencies に既にある）。

### 新しい試験が守る不変条件と、既存の試験で検出できない理由

守る不変条件: 偽の git の待ちは daemon の起動の出来事を見た後から数える（起動に 15 s を超えてかかっても、起動の後 15 s 以内に
届けば通る）。起動しない・起動の前に終わる・起動の後に届かないは、別の失敗と別の message になる。偽の git の印は起動を見る
まで読まない。daemon を起こす 3 件は、起動が速い host では順を区別できない（起動が 15 s を超えたときだけ差が出る）。新しい試験は
時計を止め（`start_paused`）、起動と偽の git の時刻を仮想の時刻で決めて確かめる。実時間の負荷は使わない。
- 起動 40 s・起動から 10 s 後に届く → `Ok(())`。起動の前に偽の git の印を読んでいない。
- 起動 1 s・届かない → `FakeGitNotReached { started_after: 1 s 台 }`、待ちは 16 s 台（起動から 15 s）。
- 起動しない → `DaemonNotStarted(Starting)`、待ちは `STATE_WAIT`。偽の git の印を読まない。
- 起動の前に終わる → `DaemonNotStarted(Exited(..))`、待ちは 0。
- 3 つの message が「daemon started … fake git did not reach」「daemon did not start … no tick heartbeat」
  「daemon did not start … exited」で区別される。

## 試験の結果

直す前の harness（基準の `tick_git_stall.rs`）で落ちたか:
- 一時的な変更（commit していない）で、`old` の起動の前に `sh -c 'sleep 16; exec celeris …'` の 16 s の眠りを入れた（`new` は
  眠らない。CPU を使わない）。`cargo nextest run -p celeris --test instance_handoff tick_git_stall` は 3 件とも
  `fake git did not reach the requested subcommand` で落ちた（exit 100、3 failed、16.5 s。基準の `:270` の assert）。
- 同じ眠りを入れた直した後の harness: 4 passed（exit 0、17.9 s）。
- `old` を `exit 2` で起動の前に終わらせた一時的な変更: 3 件とも 0.8 s で
  `daemon did not start: it exited before its first tick (exit status: 2)` で落ちた（直す前は 15 s 待って「fake git did not reach」）。
- 新しい試験に、`await_fake_git` を直す前の待ち（起動を見ずに spawn から 15 s だけ偽の git を待つ）に戻した一時的な変更を
  当てると、`left: Err(FakeGitNotReached { started_after: 15s }) / right: Ok(())` で落ちた（0.02 s）。直した後は pass。

直した後:
- `cargo nextest run -p celeris --test instance_handoff tick_git_stall`: 4 passed（exit 0、1.8 s）。
- 受け入れ条件の検査は下の「提出時の HEAD の検査」。

commit（件名）:
- `tick-git-stall-startup fix: tick_git_stall の harness は daemon の最初の tick（instance の行の heartbeat）を待ってから偽の git の待ち 15 s を数え、起動しなかった失敗と偽の git に届かなかった失敗を分ける`
- `tick-git-stall-startup record: testing.md の例と進捗を書く`
- `tick-git-stall-startup record: 提出時の HEAD の検査の結果を進捗に書く`

## 本番への移行

無し（試験の support と文書だけ。DB・config・systemd の変更は無い）。

## 提出時の HEAD の検査

commit『tick-git-stall-startup record: testing.md の例と進捗を書く』の時点で実行した（この節を足す commit は進捗だけ）。
main は作業の間に動いていない。提出時の HEAD と main との merge-base は `git merge-base HEAD main` = main の先頭
（commit『reviewer-resume-rejected record: 提出時の HEAD の検査の結果を進捗に書く』）で、rebase・merge はしていない。
- `bash scripts/dev/test-affected.sh`: exit 0（7 分 38 秒）。対象 crate は celeris・celerisctl。nextest 1006 passed・2 skipped
  （111 s。`tick_git_stall_*` の 4 件を含む）、script bundle の SKIP 0 件。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0。
- `cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)`: exit 0、verdict pass、finding 739 件はすべて existing
  （new 0・worsened 0）。
- `sh scripts/dev/progress-index.sh --check`: exit 0。

## 未解決事項

- `new`（引き継ぐ側の daemon）の起動は、偽の git に届いた後の観測の窓（`OBSERVE` 3 s の引き継ぎの待ち、`:387`）の中にある。
  観測の上限はこの task では変えない約束なので、負荷で `new` の起動が 3 s を超えると `handoff draining+active=false`
  （または `standby did not persist handoff_requested_at`）で落ちうる。attempt 4 の失敗は 3 件とも `old` の待ちで、`new` の
  起動の遅れで落ちた記録は今のところ無い。

## 提案

1. `new` の起動を観測の窓の外に出す。案: `new` の起動の出来事（`new` の行の heartbeat が `started_at` より進む。この task の
   `Daemon::state` と同じ）を上限付きで待ってから、引き継ぎ（`draining` と `active`）の観測 3 s を数える。`new` は登録の時に
   引き継ぎを要求するので、この待ちの間も偽の git は止まったままになり、止まる時間は 9 s より延びうる。delivery の git read
   timeout 20 s との関係（合計を 20 s 未満に保つか、`new` の起動を git を止める前に済ませる形にするか）を先に決める。
