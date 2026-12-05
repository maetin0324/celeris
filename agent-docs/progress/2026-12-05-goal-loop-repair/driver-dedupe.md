---
title: goal-loop 子 2 (e) driver の写しの除去（一時 daemon の手順を pilot_daemon.py に寄せる）
tasks: [01M9297Q6DFJ8AMHNJ404ZJTH4]
status: done
updated: 2026-12-05
---
# goal-loop 子 2 (e) driver の写しの除去（WorkUnit driver-dedupe）

完了日: 2026-12-05

## 結論
- `scripts/dev/parent-eval-blind/driver.py` の `Point` と `scripts/dev/long-horizon-pilot/driver.py` の `Trial` にあった一時 daemon の
  `start`・`stop`・`api`・`deploy_ts`（と環境の掃除 `clean_env`・token の file の書き込み）の写しを、共有の helper
  `scripts/dev/long-horizon-pilot/pilot_daemon.py` に移した。両方の driver の method は helper を呼ぶ 1〜3 行だけになった。
- 挙動（daemon の起動の引数・環境変数・token の file・API の URL・DB の UPDATE の対象の列と値）は変えていない。driver ごとの
  違い（`--release pilot`/`blind`、token の file 2 つ/1 つ、log の接頭辞、`updated_by` `human:pilot`/`human:blind`、
  失敗の報告 `die`）は引数で渡す。
- `crates/` は変えていない。

## 直す前の確認（今も残ることの証拠）
両方の driver の該当の手順を取り出して比べた（`$CELERIS_WU_BASE` の版。`artifacts/before-diff.txt` に全文）。
違いは名前と driver ごとの値だけで、手順は同じだった。

```
--- long-horizon-pilot/driver.py:Trial
+++ parent-eval-blind/driver.py:Point
 start:     token の file を 0600 で書く → Popen([celeris, --config, home/config.toml, --log-format, text, --release <名>],
            log=home/daemon.log, stdin=DEVNULL, env=CELERIS_*・CLAUDECODE・CLAUDE_CODE_SESSION_ID を除く, cwd=home)
            → 600 回 × 0.2 s で GET /api/v1/script/domains を待つ → token の file を消す
            差: "--release", "pilot" ↔ "blind"、token の file 2 つ ↔ 1 つ、long-horizon は _start に分割
 stop:      SIGTERM → wait 60 s → kill（差なし）
 api:       Bearer token・JSON・timeout 30 s、HTTPError を stderr に出して再送出
            差: 接頭辞 "pilot:" ↔ "blind:"、long-horizon は token 引数（既定は人の token）と flush=True
 deploy_ts: script-deploy --dist <bundle> --state-dir home/state → POST /api/v1/script/generations → stop
            → UPDATE script_domain_modes SET mode='ts', generation_id=?, version=version+1, updated_at=?,
              updated_by='human:pilot' ↔ 'human:blind' WHERE domain='project_controller'
            → total_changes != 1 なら die → UPDATE script_generations SET state='active' → commit
            差: updated_by の値、long-horizon は最後に self.op("deploy_ts", ...)
```

写しの印（`urllib.request.Request(`・`send_signal(signal.SIGTERM)`・`"--release"`・`UPDATE script_domain_modes`・
`UPDATE script_generations`・`os.O_CREAT`・`CLAUDE_CODE_SESSION_ID`・`/api/v1/script/generations`）の行数:

| file | `$CELERIS_WU_BASE` | 変更後 |
|---|---|---|
| `scripts/dev/long-horizon-pilot/driver.py` | 8 | 0 |
| `scripts/dev/parent-eval-blind/driver.py` | 8 | 0 |
| `scripts/dev/long-horizon-pilot/pilot_daemon.py` | （無し） | 8 |

直す前の既存の試験（`$CELERIS_WU_BASE` の版で実行）:
- `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_driver_usage.py` → exit 0（15 tests OK）
- `python3 -I scripts/dev/parent-eval-blind/test_driver.py` → exit 0（19 tests OK）
- `scripts/dev/long-horizon-pilot/test_pilot_daemon.py` は無かった（start・stop・api・deploy_ts の試験はどちらの driver にも無く、
  実 daemon の経路 `scripts/dev/test-long-horizon-pilot.sh` でしか通らなかった）。

## 変更
- `driver-dedupe: 一時 daemon の手順を pilot_daemon.py に寄せ、2 つの driver の写しを消す` — 次の内容。
  - `scripts/dev/long-horizon-pilot/pilot_daemon.py`（新規）: `clean_env`・`put_secret`・`api`・`start`・`stop`・`deploy_ts`。
  - `scripts/dev/long-horizon-pilot/driver.py`: `put_secret`・`_start` を消し、`start`・`stop`・`api`・`deploy_ts` は helper を
    呼ぶだけにした。broker の token は `pilot_daemon.put_secret` で書く。使わなくなった `signal`・`urllib.request` の import を消した。
  - `scripts/dev/parent-eval-blind/driver.py`: `clean_env` を消し（seed・render の子 process も `pilot_daemon.clean_env()`）、
    `start`・`stop`・`api`・`deploy_ts` は helper を呼ぶだけにした。helper は `research.py` と同じく path で import する
    （両方の dir に `driver.py` があるので、long-horizon-pilot の dir を `sys.path` に足さない）。使わなくなった `signal`・
    `urllib.error`・`urllib.request` の import を消した。
  - `scripts/dev/long-horizon-pilot/test_pilot_daemon.py`（新規）: 下の「試験」。
  - `scripts/dev/long-horizon-pilot/test_driver_usage.py`・`scripts/dev/parent-eval-blind/test_driver.py`: `DaemonDelegation` を足した。

挙動の扱いの細部:
- `deploy_ts` の UPDATE は `updated_by` を literal から bind 引数（`updated_by=?`）にした。更新する列・値・WHERE は同じ。
- `api` の HTTP の誤りの出力は両方 `flush=True`。Python 3.9 以降の stderr は行 buffer なので、出力の内容と順は同じ。
- `start` は失敗（`die` を含む）のときに、起こした daemon を `stop` と同じ手順（SIGTERM・60 s・kill）で止めてから失敗を伝える。
  以前は driver の `self.proc` が起動直後に入り、`main` の `finally` の `stop` が同じ手順で止めていた。helper は成功時にだけ
  process を返すので、止める責任を helper に移した（止め方と順は同じ。daemon が残らない）。

## 試験（守る不変条件と、既存の試験で検出できない理由）
- `test_pilot_daemon.py`（11 件。実 daemon・cargo・LLM・外部 network を使わない。daemon と script-deploy は一時 dir の偽の sh、
  API は loopback の http.server、DB は `crates/task-core/migrations` の 0103・0104・0105・0109・0111 を当てた一時 sqlite）:
  - start の引数・cwd・環境（CELERIS_*・CLAUDECODE・CLAUDE_CODE_SESSION_ID を除く）・token の file（probe の間は 0600 で在り、
    後は無い）・probe の URL、daemon が先に終われば die と daemon.log の末尾、失敗した start が daemon を止めること。
  - stop: SIGTERM で終わる、None・終了済みでは何もしない。
  - api: Bearer・Content-Type・JSON の本文・返り値、空の本文は None、HTTP 404 の接頭辞つきの出力と再送出。
  - deploy_ts: script-deploy の引数、POST の URL と本文、stop は UPDATE の前、project_controller が mode ts・世代・version 1・
    updated_by、他の領域は不変、世代は active。project_controller の行が無ければ die し、世代は loaded のまま。
  - 検出できない理由: 手順は 2 つの driver の写しで、どちらにも試験が無かった（既存の試験は集計・引数・出力だけを見る）。
- `DaemonDelegation`（test_driver_usage.py 3 件・test_driver.py 2 件）: 各 driver が helper に自分の値を渡すこと
  （`pilot`/`blind`、token、log の接頭辞、`human:pilot`/`human:blind`、long-horizon の操作の記録 `deploy_ts`）と、
  対照 pilot の driver が long-horizon-pilot の `pilot_daemon.py` を読むこと。検出できない理由: 既存の試験は start 等を呼ばないので、
  helper に移したときに driver の値が入れ替わっても落ちなかった。
- 消した・弱めた試験は無い。

## 行数と重複の差分（基準は `$CELERIS_WU_BASE`、`git diff --numstat`）
| 区分 | file | 増 | 減 |
|---|---|---|---|
| production（Python の script） | `long-horizon-pilot/driver.py` | 10 | 69 |
| production（Python の script） | `parent-eval-blind/driver.py` | 16 | 61 |
| production（Python の script） | `long-horizon-pilot/pilot_daemon.py` | 110 | 0 |
| 試験 | `long-horizon-pilot/test_pilot_daemon.py` | 296 | 0 |
| 試験 | `long-horizon-pilot/test_driver_usage.py` | 52 | 0 |
| 試験 | `parent-eval-blind/test_driver.py` | 41 | 0 |

- production の Python は +136 −130（純増 +6）。driver は 934→875 行と 716→671 行。増えた分は helper の docstring（driver ごとに
  違う値と、失敗時に daemon を止める責任の説明）と関数の引数の行。Rust の production は 0。
- 試験は +389。上の不変条件の試験で、手順を初めて単体で確かめる分。
- 重複: 約 60 行の同じ手順（start・stop・api・deploy_ts・clean_env）が 2 か所 → 1 か所。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- 受け入れ 0（写しが無く helper を呼ぶ）: 上の表の grep（両 driver 0 行）と
  `grep -n "pilot_daemon\.\(start\|stop\|api\|deploy_ts\)" scripts/dev/*/driver.py` → 両方の driver に 4 つの呼び出し
- 受け入れ 1:
  - `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_pilot_daemon.py` → exit 0（11 tests OK）
  - `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_driver_usage.py` → exit 0（18 tests OK。直す前は 15）
  - `python3 -I scripts/dev/parent-eval-blind/test_driver.py` → exit 0（21 tests OK。直す前は 19）
  - driver を import する他の試験も通る: test_pilot_gate 33・test_pilot_effect 21・test_pilot_drain 15・test_research 16・
    test_pilot_score 26・test_pilot_compare 20（すべて OK）、`sh scripts/dev/long-horizon-pilot/test-stub-reviewer.sh` → exit 0、
    両 driver の `python3 -I driver.py --help` → exit 0
- 受け入れ 2: `git diff --quiet $CELERIS_WU_BASE -- crates/` → exit 0（差分なし）
- `bash scripts/dev/test-affected.sh` → exit 0（crate は対象外。repo health の試験 126 件 OK、long-horizon-pilot の test_driver_usage 18・test_pilot_gate 33・test_pilot_effect 21 件 OK）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0

## 未解決
- `sh scripts/dev/long-horizon-pilot/test-git-seed.sh` は `FAIL: out/o1.txt is not on main` で exit 1。`$CELERIS_WU_BASE` の版でも
  同じく落ちる（driver の `make_git_seed` は通り、落ちるのは `stub_harness.py` の commit の検査）。この WorkUnit の範囲外で、
  test-affected の対象でもない。直していない。

## 提案
- `scripts/dev/test-affected.sh` の long-horizon-pilot の一覧に `test_pilot_daemon.py` を足し、同じ節で
  `python3 -I scripts/dev/parent-eval-blind/test_driver.py` も走らせる（対照 pilot の driver が helper を使うため）。
  この WorkUnit では足さなかった。`test-affected.sh` を変えると test-affected 自身が ts-verify と celeris-script とその逆依存
  （celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）の nextest を走らせ、1 行の一覧の変更に対して重すぎるため。
  足すまでは、この 2 つの試験は手で走らせる（上の「証拠」のコマンド）。
