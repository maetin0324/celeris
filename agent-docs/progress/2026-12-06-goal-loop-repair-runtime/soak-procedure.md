---
title: goal-loop repair-runtime soak-procedure（soak を自分の PID で止める手順と、repo の試験の後片付けの pattern kill の lint）
tasks: [01M96297AKJ4B744X1PW46R2Y0]
status: done
updated: 2026-12-06
---
# goal-loop repair-runtime soak-procedure（WorkUnit soak-procedure）

完了日: 2026-12-06

## 結論
- soak は `bash scripts/dev/daemon-soak.sh stop <out>` で止める。各条件の driver（`daemon_soak.py run`）は起動の直後に自分の
  PID・/proc の開始時刻・boot id を `<out>/<label>-<cond>/driver.pid` に書き、終わるときに消す。stop はこの 3 つが一致する
  driver にだけ pidfd で SIGTERM を送り、終わるまで最大 120 秒待つ。名前・pattern で process を探さない。
- `sh scripts/dev/check-no-pattern-kill.sh`（lint）が、scripts/・crates/・web/ の `*.sh`・`*.py` のコメントでない行の `killall` と
  `pkill` の `-P` 以外の形を見つけて exit 1 にする。今の tree で exit 0。`scripts/dev/test-affected.sh` はこれらの file が
  変わったときに lint を走らせ、lint とその自己試験が変われば自己試験も走らせる。
- 規則は `agent-docs/guides/testing.md` の「後片付けと長時間の計測: 自分が起動した PID だけを止める」に書いた。

## 前回の soak の中断の原因と再発防止
- 事実（`agent-docs/progress/2026-11-06-phase5/n2.md`・`agent-docs/progress/2026-11-06-daemon-rss.md`）: 2026-11-05 22:56Z に始めた
  P4-F の 24 時間 soak（4 条件）は、2026-11-06 08:35:34Z（9.6 時間）に止まった。別 task（01M6QZ031R、RSS の調査）の worker が
  自分の計測の後片付けに `pkill -f daemon_soak; pkill -f "debug/celeris --config"` を打ち、cmdline が当たった無関係の 4 個の
  `daemon_soak.py run` に SIGTERM が届いた。当時の driver は SIGTERM を受けず即座に終わり、stop の記録と daemon.log を失った。
- 原因の owner は 2 つ: (1) 止める側の手順（試験・計測の後片付けが自分の起動した process を PID で同定せず、名前・pattern で
  止めた）、(2) soak の起動の手順（自分の driver を同定する記録が無く、止めるにも pattern を使うしかなかった）。
- 再発防止:
  - (2) soak の手順: driver が pid file（PID・開始時刻・boot id）を書き、`daemon-soak.sh stop <out>` がそれだけを止める。
    同じ `--out` で記録した driver が動いている間は、2 つ目の run を exit 2 で断る（pid file の上書きで 1 つ目を止められなくなるのを防ぐ）。
    SIGTERM の受け方（N2 で足した `Terminated`）は、pid file を書く前に入れるよう `cmd_run` に移した。以前は setup（daemon の起動）の
    間に SIGTERM が来ると Python が即座に終わり、daemon が残った。
  - (1) repo の試験・script: lint `check-no-pattern-kill.sh` と test-affected の節。testing.md に規則。
  - (1) worker が run の中で打つ command: 並行の WU soak-guard（worker の道具の方針、ADR 2026-12-06-worker-no-pattern-kill）。
    この WU は触れていない。

## 守る不変条件と、既存の試験で検出できなかった理由
- soak を止める手順は、記録した driver（PID・開始時刻・boot id が一致する process）だけに signal を送り、同じ cmdline の無関係の
  process・PID を再利用した process・再起動前の記録には送らない。試験は `scripts/dev/daemon-soak/test_daemon_soak.py` の
  `StopRecorded`（4 本）: argv[0] が `daemon_soak.py` の `sleep 30` を 2 つ起こし、片方だけを記録して stop すると記録した方だけが
  SIGTERM で終わり、もう片方は動き続ける（関数と `bash scripts/dev/daemon-soak.sh stop` の両方）。開始時刻か boot id が違う
  記録では signal を送らない。記録した driver が動いている `--out` への run は exit 2 で、state を作らない。
  既存の `Terminate` は SIGTERM を受けた driver が記録を残すことだけを見ていて、誰に signal を送るかの手順を試していなかった。
- repo の `*.sh`・`*.py` に名前・pattern で止める形（`pkill -f`・`pkill <名前>`・`killall`）を置かない。自己試験
  `scripts/dev/test-check-no-pattern-kill.sh` は `$TMPDIR` の一時 repo に禁止の形 6 つ（未追跡の file を含む）と許す形
  （`pkill -P`・`pkill --parent`・`kill <pid>`・`kill -- -<pgid>`・コメント・範囲外の path `tools/`・`*.txt`）を置き、禁止の 6 行だけが出て exit 1、
  消すと exit 0 になることを確かめる。今の tree には禁止の形が無いので、tree に lint を当てるだけでは検出の側を確かめられない。
  lint から killall を外した変異では自己試験が落ちることを確かめた。

## 実装前 brief
1. 根本原因: 計測の後片付けが名前・pattern で process を止め、soak の driver を PID で同定する記録が無かった。症状は無関係の soak の中断。
2. 責務 owner: soak の起動と停止の手順（`scripts/dev/daemon-soak.sh`・`scripts/dev/daemon-soak/daemon_soak.py`）と、repo の
   script の書き方を守る検査（新しい lint を test-affected から呼ぶ）。worker の道具の方針は WU soak-guard。
3. 既存の再利用先: driver の SIGTERM の受け方（`Terminated`・`raise_terminated`）、`test_daemon_soak.py`、test-affected の script の節。
4. 選択肢: (A) daemon-soak.sh が `$!` を記録する、(B) driver が自分を記録する。B を採った。driver を daemon-soak.sh を通さず
   起動しても記録が残り、/proc の読み取りを Python の 1 か所に置ける。開始時刻の照合に加え、pidfd で送って照合と送信の間の
   PID の再利用の競合を除いた。
5. 新しい状態・分岐・fallback・port: pid file（`driver.pid`、run の間だけ在る）。`stop` サブコマンド。fallback なし。
6. 撤去対象: 無し（旧い停止の手順は無く、pattern kill の利用は repo に無かった）。
7. 不変条件: 上の節。試験は `StopRecorded` と `test-check-no-pattern-kill.sh`。

## 変えた file
- `scripts/dev/daemon-soak/daemon_soak.py`: `PID_FILE`・`proc_identity`・`write_pid_file`・`recorded_alive`・`read_pid_file`・
  `stop_recorded`・`cmd_stop`、`cmd_run` の pid file の記録と二重起動の拒否、SIGTERM の受け方の位置。
- `scripts/dev/daemon-soak.sh`: `stop <out>` と止め方の説明。
- `scripts/dev/daemon-soak/test_daemon_soak.py`: `StopRecorded`。
- `scripts/dev/check-no-pattern-kill.sh`・`scripts/dev/test-check-no-pattern-kill.sh`（新規）。
- `scripts/dev/test-affected.sh`: lint の節。
- `agent-docs/guides/testing.md`: 規則の節。

## 証拠（提出時の HEAD で実行。run 2 で再実行。基準は `$CELERIS_WU_BASE`）
- 計画の check 0 `sh scripts/dev/check-no-pattern-kill.sh && sh scripts/dev/test-check-no-pattern-kill.sh`: exit 0
  （`check-no-pattern-kill: ok`・`test-check-no-pattern-kill: OK`）。run 1 で dash と bash の両方で同じことを確かめた。
- 計画の check 1 `python3 -I -m unittest discover -s scripts/dev/daemon-soak -p 'test_*.py'`: exit 0（`Ran 27 tests`、`OK`）。
- 計画の check 2（grep 3 つ ＋ `bash scripts/dev/test-affected.sh`）: exit 0（776 秒）。repo-health `verdict=pass`（new 0・worsened 0）、
  daemon-soak の 27 tests OK、`check-no-pattern-kill: ok`、`test-check-no-pattern-kill: OK`、`runner-tmp-lifecycle: ok（199 checks）`・
  `runner-tmp-repro: ok`、`test-ts-verify: 20 passed, 0 failed`、crate の nextest `4170 tests run: 4170 passed (10 slow), 11 skipped`、
  bundle の SKIP 0 件。crate が選ばれるのは `scripts/dev/test-affected.sh` の変更が `celeris-script` とその逆依存を足すため
  （Rust の差分は 0 件）。
- 計画の check 3（範囲 check）: exit 0（範囲外の path なし）。この記録を commit した後に再実行した。
- `sh scripts/dev/check-doc-links.sh`: exit 0（`check-doc-links: ok`）。run 1 の初回の test-affected は check-health の doc.links で落ちた
  （自己試験の範囲外の fixture の path `docs/outside.sh` を repo の参照と読んだ）。fixture を `tools/` に移して直した。
- `cargo fmt --all -- --check`: exit 0。
- `cargo clippy --workspace -- -D warnings`: exit 0（`Finished`）。
- `sh scripts/dev/progress-index.sh --check`: exit 0（`progress-index --check: ok`）。

## 前回の run の後の check の不合格（run 1 の後）
- 事実（本番 DB の events を読み取り専用で読んだ）: run 1 の後の 5 つの check のうち 0・1・2（test-affected、695 秒）・4（repo health）は
  合格し、3 の範囲 check だけが 44 ms で `exec failed: io error: No such file or directory (os error 2)` になった。この check の
  log file（`work-unit-checks/soak-procedure/<ms>-3.log`）は作られていない。log は spawn の後に開くので、`sh -c` の spawn そのものが
  ENOENT で失敗した。同じ check を同じ cwd・同じ `CELERIS_WU_SCOPE_PATHS` で run 2 の冒頭に走らせると exit 0（範囲外の path なし）。
- 推定の原因（未確認。経路は code で確かめた）: 本番 daemon の worker DB guard（`crates/task-worker/src/db_guard.rs`）は spawn の前に
  `writable_children` で DB の dir の子を数え、fork 後の `pre_exec` でそれらを bind し直す。同じ dir には daemon が
  `celeris.knowledge-curation.json.tmp`（約 18 MB）を書いて rename する（`crates/celeris/src/knowledge_curation.rs` の `save_state`）。
  数えた後・bind の前にその一時 file が rename で消えると、bind が ENOENT になり spawn が失敗する。成果物の不備ではない。
  本番の events に同じ文面の check の不合格は 2 件ある。
- 扱い: 成果は変えず、同じ check を提出時の HEAD で再実行して exit 0 を確かめた（下の証拠）。db_guard は高 risk の sandbox の class で、
  この WU の範囲外。提案 1 に書いた。

## 未解決
- worker が run の中で打つ pattern kill の禁止と検出は WU soak-guard の範囲（この WU の差分に無い）。
- 2026-11-06 の N2 の提案 2（driver が一時 home の DB を消す前に要約を `--out` に写す）は範囲外で未着手。
- check の spawn が DB guard の競合で ENOENT になる件（上の節）。担当は未定（この WU の範囲外）。

## 提案
1. `crates/task-worker/src/db_guard.rs` の `writable_children` と `pre_exec` の bind の間に DB の dir の一時 file が消える競合を除く
   （例: daemon の状態 file を DB の dir の外に置く、または bind の ENOENT を「もう無い子」として飛ばす）。sandbox の class なので設計 brief を伴う
   task として起票するのがよい。
