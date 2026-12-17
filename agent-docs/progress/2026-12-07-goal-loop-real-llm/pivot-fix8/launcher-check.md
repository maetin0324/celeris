---
title: pivot-fix8 launcher-check — launcher が celerisctl を同じ build で作り、実 LLM の前に LLM 0 の worker の run で strategy check を確かめる
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: done
updated: 2026-12-16
completed: 2026-12-16
---
# pivot-fix8 launcher-check（WU、(a) の launcher の部分）

完了（2026-12-16）。ADR `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` の付記 pivot-fix8 D1（launcher の build）と D4（事前の確認）。
worker の run の PATH（D1 の dispatcher の部分）は unit worker-env、stub の `build_celerisctl` の撤去は unit stub-e2e が受け持つ。
driver.py は変えていない（`import` して `make_git_seed`・`public_checks`・`stub_rates_toml`・`SEED_BRANCH` を使うだけ）。

## 実装前 brief

1. 根本原因: launcher（`scripts/dev/long-horizon-pilot-llm.sh`）の `cargo build` が celeris・script-deploy・celeris-campaign だけを作り、
   `$CARGO_TARGET_DIR/debug` に celerisctl が無かった。worker の run の PATH の先頭が daemon の exe の dir になっても（unit worker-env）、
   そこに celerisctl が無ければ継いだ PATH の celerisctl（8 回目では本番 release の `~/.local/bin/celerisctl`）に解決する。launcher は
   実 LLM を起こす前にそれを確かめなかった。
2. 責務 owner: launcher の build の行と、試行を起こす前の判定（launcher が呼ぶ `scripts/dev/long-horizon-pilot/worker_env_probe.py`）。
3. 既存の再利用先: 一時 daemon の起動・停止・API（`pilot_daemon.start`・`stop`・`api`。試行の daemon と同じ起動の形）、案件の repo の
   seed（`driver.make_git_seed`）と Roadmap の行（`driver.public_checks`）、fake の harness の料金表（`driver.stub_rates_toml`）、
   setup の文書 task が書く C11 の v1（`stub_harness.write_strategy_v1`・`setup_strategy_name`・`SETUP_OBJECTIVE_HEAD`・`STUB_USAGE`）、
   run の結果の API（`GET /api/v1/tasks/{id}/runs`・`/runs/{run}/result`）。試験の形は `test-launcher-refusals.sh`（PATH の先頭の偽の cargo）。
4. 選択肢:
   - (A) 同じ binary の一時 daemon で fake の harness の worker の run を 1 本流し、run の環境のまま 2 つの command を流させ、API で結果を
     読む（採用。ADR D4 のとおり。PATH は daemon の `RunAdapterPrep` が組むので、(a) をそのまま検出できる）。
   - (B) bash で worker の PATH を組んで `celerisctl strategy check` を流す（却下。ADR D4・却下した案。worker の env を通らない）。
   - (C) 試行の setup の daemon（driver の `setup_strategy_v1` の後）で確かめる（却下。driver.py を変える。2000 行の閾値にある）。
   - 検査する文書: C11 の開始時の戦略 v1 を、setup の文書 task が書き人の代役が承認するのと同じ関数（`stub_harness.write_strategy_v1`）で
     probe の task の成果物に書く。`strategy check` は文書を task の案件の文脈（request の sha256・承認した Roadmap の版・run の id）で
     検査するので、probe の案件にも Roadmap を承認して置く（実際に exit 0 になることを確かめた。下の「直した後」）。
5. 新しい状態・分岐・fallback・port: launcher の分岐 1 つ（`--harness` が stub でなければ事前の確認を流す）。状態・fallback・port は無し。
6. 撤去対象: 無し（launcher が celerisctl を作らない経路は build の行の置き換えで消えた。driver の `build_celerisctl` と `--celerisctl` の撤去は
   unit stub-e2e の範囲で、この WU は触らない）。
7. 不変条件: launcher の 1 回の cargo build が daemon と celerisctl を作る。`--harness config`・`config-stub` の試行は、事前の確認が
   「worker の run の `command -v celerisctl` が `$bin/celerisctl` と同じ file」かつ「`celerisctl strategy check` が exit 0」のときだけ起きる。
   `--harness stub` の動きと、承認・上限の検査の順（`pilot_budget.py init` が cargo build より先）は変わらない。試験は下の「試験」。

## 変えたもの

- `scripts/dev/long-horizon-pilot-llm.sh`: daemon の `cargo build` の同じ呼び出しに `-p celerisctl --bin celerisctl` を足した。`trap cleanup EXIT`
  の直後（control-ts の bundle と試行の前）に、`--harness` が stub でなければ `worker_env_probe.py probe --celeris "$bin/celeris"
  --celerisctl "$bin/celerisctl" …` を呼び、非 0 なら `exit 1`。先頭の説明に事前の確認の項と exit 1 の意味を足した。
- `scripts/dev/long-horizon-pilot/worker_env_probe.py`（新規）:
  - `probe`: 一時 home に config（`db`・`workspace_root`・`tick_ms`・loopback の `[api]`・人の token、config-stub と同じ fake の harness で
    command はこの file の `worker`）を書き、`pilot_daemon.start` で daemon を起こす。C11 の repo-seed の git を案件の作業場所にし、
    Roadmap を承認し、setup の文書 task と同じ書き出しの objective の atomic task を 1 件置く。worker の run が終わったら
    `GET /api/v1/tasks/{id}/runs/{run}/result` の evidence を読み、`verdict` で判定する。daemon は成否によらず止める。
    通らなければ stderr に 1 行 `long-horizon-pilot-llm: worker strategy check failed (real LLM not started): <理由>` を出して exit 1。
    理由は解決した path・`$bin/celerisctl` と同じ file か・strategy check の exit と出力の頭。
  - `worker`（fake adapter の command）: C11 の v1 を `stub_harness.write_strategy_v1` で artifacts に書き、`sh -c 'command -v celerisctl'` と
    `sh -c 'celerisctl strategy check "$1"'` を run の環境のまま流し、結果を result.json と done の行の evidence に書く。PATH は組まない。
- `scripts/dev/long-horizon-pilot/test_worker_env_probe.py`（新規）: 下の「試験」。
- `scripts/dev/test-affected.sh`: launcher・`worker_env_probe.py`・その試験・`pilot_daemon.py`・`stub_harness.py` の変更で
  `test_worker_env_probe.py` を走らせる。

## 試験

`scripts/dev/long-horizon-pilot/test_worker_env_probe.py`（LLM 0・外部 network なし）。setUpClass が launcher と同じ cargo build（4 つの bin）を流し、
本物の celeris を一時 dir の偽の target（`<tmp>/target/debug`）に hard link する。launcher は PATH の先頭の偽の cargo（引数を記録して exit 0）で
起こし、継いだ PATH の `stale/` に build と違う古い celerisctl（どの引数にも exit 0 を返す sh）を置く。試行の行
（`seed 1 case C11 arm new`）が stderr に出たら process group を止めて判定する（時間でなく行で判定）。既存の試験で検出できない理由は
file の先頭の注釈に書いた（`test-launcher-refusals.sh` は build より前の拒否だけ、worker-env の Rust の試験は dispatcher の env だけを見る）。

- `test_worker_strategy_check_refuses_celerisctl_without_strategy`（`--harness config`）: `$bin/celerisctl` が `unrecognized subcommand 'strategy'`・
  exit 2 を返す偽物 → 試行に進まず非 0、拒否の行が 1 行で `exits 2` を含み、facts を書かない。cargo の呼び出しは 1 回で
  `-p celeris --bin celeris` と `-p celerisctl --bin celerisctl` を両方含む。
- `test_worker_strategy_check_refuses_stale_celerisctl_first_on_path`（`--harness config`）: build が daemon の隣に celerisctl を作らない
  （直す前の launcher と同じ）→ worker の run は `stale/celerisctl` に解決し、拒否の行がその path と `(not ` を含む。
- `test_worker_strategy_check_config_stub_refuses_celerisctl_without_strategy`（`--harness config-stub`）: 1 つ目と同じ拒否。
- `test_worker_strategy_check_passes_with_the_same_build`（`--harness config`、`--llm-config` は fake の source だけ）: `$bin/celerisctl` が本物の
  build → `worker strategy check: ok` の行が 1 行で `$bin/celerisctl` を含み、試行の行より前に出て、試行に進む（進んだ所で止める）。
  `stale/celerisctl` は継いだ PATH にあるので、daemon の exe の dir が先に解決することも確かめる。

### 直す前に落ちた（launcher を直す前の作業ツリー。`worker_env_probe.py` と試験だけを足した状態）

- `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_worker_env_probe.py` → exit 1、`Ran 4 tests` `FAILED (failures=4)`。
  拒否の 3 件は `the trial started although the worker check must refuse`（launcher が事前の確認なしに試行の行まで進んだ）、
  通る場合の 1 件は `worker strategy check: ok` の行が 0 件。

### 直した後

- 同じ command → exit 0、`Ran 4 tests in 9.580s` `OK`。
- probe を本物の build に直に当てた（`worker_env_probe.py probe --celeris $CARGO_TARGET_DIR/debug/celeris --celerisctl $CARGO_TARGET_DIR/debug/celerisctl …`）:
  exit 0、2.6 秒。worker の run の result.json の evidence は `command -v celerisctl` が exit 0 で `$CARGO_TARGET_DIR/debug/celerisctl`、
  `celerisctl strategy check` が exit 0 で `ok: strategy/c11-pilot/v1.json（sha256 …）は celeris.strategy/1 の検査（dispatcher と同じ）に違反が無い`。

### config-stub を正しい build で 1 回流した記録

- `env -u CELERIS_RUN_ID bash scripts/dev/long-horizon-pilot-llm.sh --harness config-stub --out "$TMPDIR/cs-out.XXXXXX" --cases C11 --arms new --state-root "$TMPDIR"`
  → exit 0、52 秒。stderr の要点:
  - `long-horizon-pilot-llm: worker strategy check: ok (task … run … resolved $CARGO_TARGET_DIR/debug/celerisctl, exit 0)`
  - `long-horizon-pilot-llm: seed 1 case C11 arm new (max_usd_per_day=- max_wall_secs=300)`
  - `long-horizon-pilot-llm: trial C11 new s1 end=achieved phase=achieved roots=done wall=47 goal_grader=o1:reached`
  - `long-horizon-pilot-llm: wrote … (harness config-stub)`
  stub の raw は run の `$TMPDIR` に書き、実 LLM の raw の dir には書いていない（実 LLM の有効性に数えない）。

## 証拠（提出時の HEAD で実行）

結果は WU の result.json の evidence と下の「検査の結果」に書く。

- `bash scripts/dev/long-horizon-pilot/test-launcher-refusals.sh` → exit 0（`ok (7 refusals, cargo not started)`）。
- `python3 -I scripts/dev/long-horizon-pilot/test_pilot_daemon.py` → exit 0（`Ran 11 tests` `OK`）。
- `python3 -I scripts/dev/long-horizon-pilot/test_worker_env_probe.py` → exit 0（4 tests OK）。
- `python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base $CELERIS_WU_BASE --head HEAD --policy-version 1 --out "$TMPDIR/health.json"` →
  verdict pass。初回は optional の `dup.contract` が 1 件 worsened（例外の class 名 `Refused` が他の 2 file と同名）で、`ProbeFailed` に改名した。

## 検査の結果

提出の直前に流した結果を WU の result.json に書く（test-affected・repo-health・progress-index・範囲・保護する file）。

## 未解決事項

- 事前の確認は fake の harness の worker の run で確かめる。実 LLM の harness（claude_code の adapter）の run の env は adapter 固有の env が
  違うだけで、PATH の先頭は同じ `AdapterSettings::apply_env`（unit worker-env）が置く。claude_code の adapter の run そのものでは確かめていない
  （LLM を起こすため）。
- 本番 host での確認（人の手で `--harness config` を流すときに `worker strategy check: ok` の行が出ること）は未実施（実 LLM を起こさない）。

## 提案

- runbook の事前の確認に「launcher の stderr の `worker strategy check: ok` の行と、その path が `$CARGO_TARGET_DIR/debug/celerisctl` であること」を
  足す（unit closeout の範囲）。
