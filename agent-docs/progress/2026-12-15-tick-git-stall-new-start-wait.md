---
title: tick_git_stall の試験の harness は new の daemon の起動を引き継ぎの観測の窓（3 s）の外で待つ
tasks: [01M9XBY5KV3GQ3514HB9KFTHST]
status: done
updated: 2026-12-15
---
# tick_git_stall の試験の harness は new の daemon の起動を引き継ぎの観測の窓（3 s）の外で待つ

完了日: 2026-12-15

起点: [2026-12-15-tick-git-stall-startup-wait](2026-12-15-tick-git-stall-startup-wait.md) の「未解決事項」と「提案」1。
人（rmaeda）が 2026-12-15 17:25Z に後続の task として起票すると決めた。

## 原因

`crates/celeris/tests/support/tick_git_stall.rs` の `stalled_git` は、偽の git に届いた後、`new`（引き継ぐ側の daemon）を
spawn し、spawn から `OBSERVE`（3 s）の中で `new` の起動と引き継ぎ（`old` が draining、`new` が active）の両方を待っていた。
`new` は tick の loop に入ってから standby → active に昇格するので、host の負荷で `new` の起動が 3 s を超えると、引き継ぎの
不具合が無くても落ちた。

## 決定: 偽の git を止めている時間と daemon の git の打ち切り（20 s・30 s）

決めたこと: 偽の git を止めている時間（止めた印を見た時から gate を開けるまで）に上限 `HOLD_LIMIT` = 17 s を置く。止めている
間の観測（dispatch・heartbeat・引き継ぎの `OBSERVE` 3 回）と `new` の起動の待ちは、すべてこの中に収める。`new` の起動の待ちの
上限は「止めた時から `HOLD_LIMIT` − `OBSERVE`（14 s）までの残り」で、dispatch と heartbeat の観測が窓を使い切っても 8 s 残る
（直す前の 3 s より長い）。どの結果でも止めている時間は 17 s 以内になる。ADR と本番の code は変えない。

理由:
- daemon は返らない git を打ち切る。delivery の pass の読み（`merge-base --is-ancestor`）は 20 s
  （`crates/celeris/src/delivery.rs` の `PASS_LIMITS.read`）、worktree の base と dispatch の probe の読みは 30 s
  （`task_ops::changes::GIT_TIMEOUT`）。打ち切り（process group への SIGKILL）を受けた偽の git は gate を開けても `finished` を
  書かず、その後の観測は「git が止まっている間に tick が進んだ」証拠にならない。3 件で最も短い 20 s より 3 s 短くし、git の
  起動から印を見るまでの遅れと、gate を開けた後に本物の git が終わるまでの分を残した。
- 「`new` の起動を git を止める前に済ませる」は採れない。`new` は登録（`Supervisor::start`、`crates/celeris/src/instance.rs`）の
  時に `old` へ引き継ぎを要求し、`old` は次の tick（100 ms）で draining になって新しい仕事を dispatch しない。登録は重い起動の
  処理（`build_daemon_dispatcher`、`crates/celeris/src/daemon/run.rs`）の後、API・script layer の前にある。偽の git を止める前に
  `new` を起こすと、`old` は偽の git に届く前に draining になる。重い処理を済ませて登録だけを止める口は本番の code に無い
  （この試験は本番の口を足さない方針。file の冒頭の注釈）。
- 「本番の git の打ち切りを延ばす・試験から設定できるようにする」は採らない。試験のためだけの config 欄を足すことになり、
  ADR 2026-12-13-tick-git-nfs-stall D3 の「試験は短い値を引数で渡す（`OnceLock`・env は使わない）」と合わない。本物の daemon の
  試験が本番の 20 s を通らなくなる。
- `OBSERVE` 3 s と `FAKE_GIT_WAIT` 15 s は延ばさない（task の約束）。

残る制約: `new` の起動が残りの時間（多くは 13〜14 s、最短 8 s）を超えると、試験は「new daemon did not start」で落ちる。
引き継ぎの不具合とは message で区別できる（下の「変えた行」）。

## 変えた行（基準は `git merge-base HEAD main`。行番号は提出時の HEAD）

- `crates/celeris/tests/support/tick_git_stall.rs`
  - `:19` `DELIVERY_GIT_READ`（20 s、本番の `PASS_LIMITS.read` の写し）、`:26` `HOLD_LIMIT`（17 s）。
    `:27`〜`:30` の const assert: `HOLD_LIMIT` + 3 s ≤ 20 s、20 s ≤ `GIT_TIMEOUT`（30 s）、`HOLD_LIMIT` > 4 × `OBSERVE`
    （dispatch と heartbeat が窓を使い切っても `new` の起動に `OBSERVE` より長い時間が残る）。
  - `:47` `Watch`（daemon の名前・見えなかったときの文・窓）と `:57` `FAKE_GIT`・`:63` `HANDOFF`。
  - `:71` `NotObserved`（`NotStarted { watch, state, limit }`・`Missed { watch, started_after }`）。前の task の `NotReached` を
    置き換えた（old の偽の git の待ちと new の引き継ぎの待ちで同じ形を使う）。
  - `:118` `Watch::after_start`: 起動の出来事を上限 `start_limit` で待ち、起動を見てから出来事を窓の上限で待つ。前の task の
    `await_fake_git` の本体をここへ移した。
  - `:151` `await_fake_git`（old: 起動の上限 `STATE_WAIT`、窓 `FAKE_GIT_WAIT`）と `:162` `await_handoff`（new: 起動の上限は
    `HOLD_LIMIT` − `OBSERVE` までの残り、窓 `OBSERVE`）。
  - `stalled_git`: `:458` 止めた時刻 `held_since`、`:475` `new` の spawn、`:487` `await_handoff`。`requested` と
    `saw_draining` は `new` の起動の待ちの間も拾う（`new` の登録と `old` の draining は `new` の最初の tick より前に起きうる）。
    `:522` `new` が起動しなかったら、`requested` の assert より先に「new daemon did not start」と `new.log` で落とす。
    「released git did not finish」の message に止めていた時間と daemon の git の打ち切りを足した。
  - 失敗の message（`new` について）:
    - 起動しなかった: `new daemon did not start: its instance row got no tick heartbeat within <残り> of spawning (… the hold is capped at 17s, below the daemons' git timeouts)`
    - 起動の前に終わった: `new daemon did not start: it exited before its first tick (<exit status>) (…)`
    - 起動したが引き継ぎが見えない: `git … blocked (delivery=…): heartbeat advanced=…, other repo WorkerStarted=…, handoff: new daemon started (first tick <経過> after spawning), but the handoff (old draining, new active) was not seen within 3s of that tick`
  - `:558` `after`・`:563` `ticking_after`: 時計を止めた 2 つの試験が共有する道具（前の試験の中の closure を移した）。
  - `:672` 試験 `tick_git_stall_harness_counts_the_handoff_window_from_the_new_daemon_start`（新規、`start_paused`）。
  - `:577` の既存の試験は型の名前（`NotObserved`）と message（`old daemon …`）に合わせた。確かめる時刻と順は変えていない。
- `agent-docs/guides/testing.md`: 方法 1 の `start_paused` の例に新しい試験を足し、方法 2 に「止めている時間に上限がある所では、
  前の出来事の待ちを上限の残りで切り、切れたら別の message で落とす」の例を足した。

### 変えていないもの

- `OBSERVE`（3 s）、`FAKE_GIT_WAIT`（15 s）、`STATE_WAIT`（120 s）、gate を開けた後の `finished` の待ち（15 s）。
- assert の条件: `finished`・`held`・`requested`・`heartbeat && handed_off && dispatched`（`handed_off` は `Ok` であること）。
- 本番の code（`crates/*/src`）、ADR、config。

### 新しい試験が守る不変条件と、既存の試験で検出できない理由

守る不変条件: 引き継ぎの観測（`OBSERVE`）は `new` の起動の出来事（`new` の行の heartbeat が `started_at` より進む）を見た後から
数え、`new` の起動の待ちは窓の外にある。`new` の起動の待ちは止めた時から `HOLD_LIMIT` − `OBSERVE` までの残りで切れ、どの結果でも
止めている時間は `HOLD_LIMIT` 以内。起動しない・起動の前に終わる・起動の後に引き継ぎが見えないは、別の失敗と別の message になる。
daemon を起こす 3 件は、`new` の起動が 3 s を超える host でしか直す前との差が出ない。新しい試験は時計を止め、時刻を仮想の時刻で
決めて確かめる（実時間も負荷も使わない）。
- 止めてから 1 s、`new` の起動 8 s（`OBSERVE` より長い）、起動から 1 s で引き継ぎ → `Ok(())`。引き継ぎは起動を見るまで読まない。
- 止めてから 6 s（dispatch と heartbeat が窓を使い切った）、`new` が起動しない → `NotStarted { state: Starting, limit: 8 s }`、
  止めてから 14 s で返る。
- 止めてから 6 s、`new` の起動 7.9 s、引き継ぎが見えない → `Missed { started_after: 7.9 s }`、止めている時間は 17 s 以内。
- `new` が起動の前に終わる → `NotStarted { state: Exited(..) }`、待ちは 0。
- message: 「new daemon did not start … no tick heartbeat」「new daemon started … the handoff (old draining, new active) was not seen」
  「new daemon did not start … exited」。

## 試験の結果

一時的な変更（commit していない）で確かめた。眠りは `sleep`（CPU を使わない）、止めるのは SIGSTOP。
- `new` だけを `sh -c 'sleep 5; exec celeris …'` で 5 s 遅らせた:
  - 直す前の harness（基準の `tick_git_stall.rs`）: `cargo nextest run -p celeris --test instance_handoff tick_git_stall` は
    3 件とも `standby did not persist handoff_requested_at` で落ちた（exit 100、3 failed・1 passed、4.6 s）。
  - 直した後の harness: 5 passed（exit 0、6.8 s）。
- 直した後の harness で `new` を 30 s 眠らせた: 3 件とも `new daemon did not start: its instance row got no tick heartbeat within
  13.7…s of spawning (… the hold … 17s …)` で落ちた（exit 100、15.3 s）。止めてから約 0.3 s で dispatch と heartbeat を見て、
  残りの 13.7 s を待った。
- 直した後の harness で `new` を `exit 2` で終わらせた: 3 件とも `new daemon did not start: it exited before its first tick
  (exit status: 2)` で落ちた（exit 100、1.3 s）。
- 直した後の harness で、偽の git に届いた直後に `old` を SIGSTOP し、gate を開ける前に SIGCONT した（tick が git を待つ形に戻った
  ときと同じく、止めている間に `old` が進まない）: 3 件とも `heartbeat advanced=false, other repo WorkerStarted=false, handoff:
  new daemon started (first tick 0.2…s after spawning), but the handoff (old draining, new active) was not seen within 3s of that
  tick` で落ちた（exit 100、10.4 s）。3 つの実 daemon の試験が、止めている間に `old` が進まないと落ちる性質は残っている。
- 新しい試験に、`await_handoff` を直す前の待ち（spawn から `OBSERVE` の中で起動と引き継ぎの両方を待つ）に戻した変更を当てると、
  `left: Err(Missed { … started_after: 0ns }) / right: Ok(())` で落ちた（0.01 s）。直した後は pass。

直した後: `cargo nextest run -p celeris --test instance_handoff tick_git_stall` は 5 passed（exit 0、2.5 s）。
受け入れ条件の検査は下の「提出時の HEAD の検査」。

commit（件名）:
- `tick-git-stall-new-start fix: new の daemon の起動を引き継ぎの観測の窓の外で待ち、偽の git を止める時間を 17 s 以内に収める`
- `tick-git-stall-new-start record: testing.md の例と進捗を書く`
- `tick-git-stall-new-start record: 提出時の HEAD の検査の結果を進捗に書く`

## 本番への移行

無し（試験の support と文書だけ。DB・config・systemd・本番の code の変更は無い）。

## 提出時の HEAD の検査

commit『tick-git-stall-new-start record: testing.md の例と進捗を書く』の時点で実行した（この節を足す commit は進捗だけ）。
main は作業の間に動いていない。`git merge-base HEAD main` は main の先頭（commit『stale-review-findings record: 提出時の HEAD
の検査の結果を進捗に書く』）で、rebase・merge はしていない。main で `tick_git_stall.rs`・`instance_handoff.rs`・`testing.md` は
変わっていない。
- `bash scripts/dev/test-affected.sh`: exit 0（608 s）。対象 crate は celeris・celerisctl。nextest 1007 passed・2 skipped
  （180 s。`tick_git_stall_*` の 5 件を含む）、script bundle の SKIP 0 件。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0。
- `cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)`: exit 0、verdict pass、finding 739 件はすべて existing
  （new 0・worsened 0）。
- `sh scripts/dev/progress-index.sh --check`: exit 0。

## 未解決事項

- `new` の起動の待ちは止めている時間の中にあり、上限は残りの時間（多くは 13〜14 s、最短 8 s）。前の task の attempt 4 では、
  host の load average 約 25 の下で `old` の起動が 15 s を超えた。同じ負荷で `new` の起動が残りの時間を超えると、3 件は
  「new daemon did not start」で落ちる（引き継ぎの不具合とは区別できるが、負荷で落ちることは残る）。

## 提案

1. 上の落ち方が出たら、`new` の重い起動（`build_daemon_dispatcher`）を偽の git を止める前に済ませ、登録（引き継ぎの要求）だけを
   止めた後に行う形を検討する。今の本番の code には登録だけを遅らせる口が無いので、口を足すか（`DaemonTestHooks` は in-process の
   daemon だけに効き、この試験は binary を起こす）、別の要求元を使うかを設計で決める必要がある。
