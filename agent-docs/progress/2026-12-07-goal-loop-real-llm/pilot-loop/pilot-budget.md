---
title: goal-loop real-llm pilot-loop pilot-budget — --seeds と累計 60 USD・欠測・壁時計・期限で止める判定を pilot の script に入れる
tasks: [01M991CERW11MWV2QSNN4GF27X]
status: done
updated: 2026-12-07
---
# pilot-loop pilot-budget（WU）

[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) D2 の `--seeds` と D3 の予算・止める条件を、
`scripts/dev/long-horizon-pilot-llm.sh` と `scripts/dev/long-horizon-pilot/` に入れた。細目は同じ ADR の付記
「unit pilot-budget: --seeds・試行の上限・止める条件の細目」に書いた。基準は `$CELERIS_WU_BASE`。

## commit（件名）
- pilot-budget: --seeds と試行の上限・止める条件を pilot_budget.py に置き、pilot の script は呼ぶだけにする

## 変更
- `scripts/dev/long-horizon-pilot/pilot_budget.py`（新規）: `init` が試行の計画（seed → case → arm）と上限を ledger
  `<out>/pilot-budget.json` に書く。`--harness config` では、承認の不備（`pilot_gate.check_approval`）、承認の `max_wall_secs` を超える
  `--total-wall-secs`、case.json の `budget.usd_per_trial`・`budget.wall_secs_per_trial` の欠けで exit 2 になる。`next` は、前の試行の費用を
  facts から読み（後の判定 `usd_missing`）、次の試行の前の判定（`approval_expired`・`approval_invalid`・`wall_cap`・`usd_cap`）をして、
  次の試行の case・arm・seed・`max_usd_per_day`・壁時計・共有の期限を 1 行で出す。止めれば `stopped_by` を書いて exit 3 で終わる。
- `scripts/dev/long-horizon-pilot-llm.sh`: `--seeds` を足した。build の前に `pilot_budget.py init` を呼び、試行ごとに `next` を呼んで
  driver に `--seed`・`--max-wall-secs`・`--max-usd-per-day`（config だけ）・共有の期限を渡す。止めたら終わった試行を採点してから exit 3 で終わる。
  消したもの: `check-approval` の出力から `max_usd`・`max_wall_secs`・`expires_at` を取り出す処理、`--total-wall-secs` を承認の値で上書きする処理、
  試行の上限に承認の `max_usd` をそのまま渡す処理、case × arm の二重 loop。
- `scripts/dev/long-horizon-pilot/test_pilot_budget.py`（新規、23 件）と `scripts/dev/test-affected.sh` の一覧への追加。
- `scripts/dev/long-horizon-pilot/test-pilot-drain.sh`: `--before-rev` の写しに今の `pilot_budget.py` を symlink で置く（runner は今の版）。
- 変えていないもの: `pilot_gate.py`（`judge`・`check-approval`）、`tests/fixtures/long-horizon/grader/check_outcome.py`、
  `scripts/dev/goal-loop-eval/grader_input.py`、driver.py。case.json の上限の値は unit c11-case が足す。

## 試験が守る不変条件
今の試験（`test_pilot_gate.py` は全試行の後の judge だけ、`test-pilot-drain.sh` は 1 試行の中の期限だけ）は、試行の間の止める判定を検出できない。
`test_pilot_budget.py` は次を確かめる。
- `usd_missing`: collect_usage の missing と、invocations の数え直し（usage の無い CoS run）で止まる。欠測を 0 として足さない。最後の試行でも書く。
- `usd_cap`: 実測の和が 60 に達したら次の試行を起こさない。
- 試行の `max_usd_per_day` = min(case の上限, 60 − 実測の和): 55.25 の後の C06 は 3.5、58.5 の後の C06 は 1.5。
- `wall_cap`: 最初の試行から 82800 秒ちょうどなら起こし、82801 秒なら止める。
- `approval_expired`: 試行の間に期限を過ぎたら止める。承認の範囲が変われば `approval_invalid`。
- 止めない場合: 2 seed × 2 case × 2 arm の 8 試行が全部走り、`stopped_by` が null。
- `--total-wall-secs` 86401 は exit 2（承認 86400）。省略すると 86400（締切 82800）、50000 を渡すと 50000（上書きしない）。
- `--harness config` で case.json に上限が無ければ exit 2。stub・config-stub は USD の上限を使わず、欠測でも止めない。

## 証拠（提出時の HEAD で実行）
- `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_pilot_budget.py` → exit 0、23 件 OK。
- test-affected の long-horizon-pilot の節と同じ試験（`test_driver_usage.py` 24・`test_pilot_gate.py` 33・`test_pilot_effect.py` 21・
  `test_pilot_daemon.py` 11・`test_pilot_drain.py` 15、parent-eval-blind の 4 本、`test-git-seed.sh`・`test-stub-reviewer.sh`）→ 全部 exit 0。
- `bash scripts/dev/long-horizon-pilot-llm.sh --harness stub --out $TMPDIR/lhp-wire --cases C08 --arms new --seeds 1,1` → exit 2
  （`pilot-budget: --seeds has a duplicate (1,1)`。build の前に断り、ledger を書かない）。
- `git diff --quiet $CELERIS_WU_BASE -- tests/fixtures/long-horizon/grader/check_outcome.py scripts/dev/goal-loop-eval/grader_input.py scripts/dev/long-horizon-pilot/pilot_gate.py` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh` と `cargo clippy --workspace -- -D warnings` の結果は result.json の summary に書く（test-affected.sh を
  変えたので、ts-verify の crate 群の nextest と test-ts-verify.sh も対象になる）。

## 未解決
- 実 daemon の経路（`--harness stub`・`config-stub` の pilot、`test-pilot-drain.sh`）はこの WU で流していない。unit stub-verify が
  統合後に流す。
- `--harness config` は、unit c11-case が C06・C10・C11 の case.json に `budget.usd_per_trial`・`budget.wall_secs_per_trial` を足すまで exit 2 になる。

## 提案
- ADR D7 の手順 5 と runbook の command は `--total-wall-secs 86400`（承認の総量）にする（付記のとおり。締切 82800 は script が引く）。
