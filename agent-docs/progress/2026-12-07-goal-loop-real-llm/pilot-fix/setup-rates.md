---
title: pilot-fix / setup-rates — C11 の setup の run の料金を試行の daemon でも数える
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-08
---
# pilot-fix / setup-rates（WU）

完了日: 2026-12-08

基準は `$CELERIS_WU_BASE`。検査は提出時の HEAD で実行した。LLM の run は起こしていない。

## 結論
- 運用者の実 LLM の pilot の 1 回目（2026-12-08 12:30:59Z）で C11 new s1 が root 0 のまま 43 秒で `blocked` になった原因は driver の
  `write_config` にあった。setup の daemon（harness は stub、model `model-1`）は `[budget_rates."model-1"]` を持つが、`--harness config` の試行の
  daemon の config は人の書く `--llm-config` だけで、`model-1` の料金が無かった。
- 直し: driver が、setup のある case（C11）の `--harness config` の試行の daemon の config に、setup と同じ `[budget_rates."model-1"]` を
  `--llm-config` の後ろに足す。route には入れない。`--llm-config` に同じ値の表があれば足さない（表は 1 つ）。値が違う、または足すと TOML が
  読めないときは、setup の daemon を起こす前に exit 1 で止める。
- 費用の欠測で止める規則（`pc/guard/budget`、`collect_usage` の missing、`pilot_budget.py`・`pilot_gate.py` の `usd_missing`）は変えていない。
- 運用者の回避（`--llm-config` に `[budget_rates."model-1"]` を同じ値で足す）は外してよい。残しても、値が driver と同じ（input 1.0・output 5.0・
  cache_read 0.1・cache_write 2.0。整数で書いても同じ値として扱う）なら表は 1 つにまとまり試行は動く。値が違えば試行は始まらない。
  運用者の file の実際の値はこの WU では見ていない（repo の外。未確認）。

## 出典（raw）
出力 dir は `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-aborted-20261208T1231Z`（以下 `<out>`）。
試行の id `<trial>` は sha256("a9-pilot|C11|new|1") の先頭 16 桁で、全桁は eb0e3c7b6e54e246c3fae81120003d6de17f54c696408d59fe1c273e9532027e。
- `<out>/ops/C11-new-s1.log`: `strategy_v1 {"setup": true, "harness": "stub", ...}` → `deploy_ts` → `set_mode enabled` →
  `state {"phase": "active", "roots": []}` → `state {"phase": "blocked", "roots": []}` → `end {"end": "blocked"}`、
  summary `end=blocked phase=blocked roots=- wall=43 goal_grader=-`。
- `<out>/pilot-budget.json`: `harness` は `config`、`stopped_by` は null。
- `<out>/facts/<trial>.json`・`<out>/ops/<trial>.json` には `usd_unknown` の文字列は無い。`budget:usd_unknown` は運用者の報告（一時 daemon の DB の
  controller の記録）による。この WU は一時 DB を見ていない。原因の仕組みは次の 2 点で確かめた: `crates/task-ops/src/project_budget.rs` の
  `usage_on_day` が run の model ごとに config の `[budget_rates]` で費用を数え、料金の無い run を `usd_unknown_runs` に数える。`severity` は
  `usd_unknown_runs > 0` を Dangerous にする。下の試験は、修正前の試行の config に `model-1` の料金が無いことを示す。

## 実装前 brief
1. 根本原因: driver の `write_config` は setup の daemon（stub）と試行の daemon（`--harness config`）の config を別々に書き、setup の run の model の
   料金を試行の config に写していなかった。症状は試行の daemon の controller の `pc/guard/budget`（`usd_unknown`）と C11 new の root 0 の `blocked` に出た。
2. 責務 owner: `scripts/dev/long-horizon-pilot/driver.py` の `Trial.write_config`（両 daemon の config を書く 1 か所）。
3. 既存の再利用先: stub の TOML の `[budget_rates."model-1"]`（値を定数 `STUB_RATES` に移し、stub の TOML も同じ定数から書く）。
4. 選択肢: (a) driver が試行の config に setup の料金を足す（採用。setup を起こす driver が料金も持つ）。(b) launcher で `--llm-config` に足す
   （不採用。driver を直接呼ぶ経路で漏れる）。(c) setup の run を daemon の予算の計数から外す（不採用。daemon の予算の規則
   `budget-unknown-cost-stops` を変える。範囲外）。(d) 人に `--llm-config` へ書かせる（不採用。運用者の回避そのもので、忘れると同じ止まり方をする）。
5. 新しい状態・分岐・fallback・port: `Trial.setup_rates`（試行の config に足す TOML。`__init__` で決める）。分岐は「setup のある case かつ
   `--harness config`」の 1 つ。fallback は無し（値が違えば止める）。
6. 撤去対象: stub の TOML の料金の直書き（`STUB_RATES` から書く形に置き換えた）。
7. 不変条件: setup の run の model は試行の daemon の config に同じ料金で載る・route に入らない・表は 1 つ・値の食い違いは daemon を起こす前に止まる
   （下の試験）。費用の欠測で止める規則は変わらない（`pilot_budget.py`・`pilot_gate.py`・`test_driver_usage.py`・runbook は差分なし）。

## 試験
`scripts/dev/long-horizon-pilot/test_pilot_gate.py` の class `SetupRates`（7 件、名前は `test_setup_rates_` で始まる）。新しい file を作らず、
driver の費用の欠測（`collect_usage`）の試験がある既存の file に置いた。test-affected.sh の一覧は変えていない（test-affected.sh を変えると
celeris-script と逆依存の crate・ts-verify の試験まで走る）。test_pilot_gate.py は test-affected の long-horizon-pilot の単体試験の一覧に既にある。
- `test_setup_rates_trial_config_prices_the_setup_runs`: `model-2` の料金だけを持つ `--llm-config`（`--harness config` 相当、LLM なし）で C11 の
  Trial を作り、setup の config と試行の config を書かせて tomllib で読む。setup の `[llm_sources]` の model（`model-1`）が試行の
  `[budget_rates]` に同じ値で載り、試行の route に `model-1` が無いことを確かめる。
- `..._same_table_in_llm_config_is_kept_once`・`..._config_stub_toml_is_kept_once`: 同じ値の表（launcher の config-stub の TOML を含む）では表は 1 つ。
- `..._different_table_stops_before_any_daemon`・`..._inline_budget_table_stops_before_any_daemon`: 値が違う・inline の表では Trial の作成で
  exit 1、`pilot_daemon.start` は呼ばれず config.toml も書かれない。
- `..._not_added_without_setup`（C06）・`..._stub_trial_config_has_one_table`（stub）。

| command | driver | exit | 要点 |
|---|---|---|---|
| `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_pilot_gate.py -v` | 修正前（`$CELERIS_WU_BASE` の driver.py を一時に戻した） | 1 | 40 件中 FAIL 3（prices・different・inline）、ERROR 1（config_stub: `setup_rates_for_trial` が無い） |
| 同上 | 修正後（提出時の HEAD） | 0 | 40 件 OK |

## 検査（提出時の HEAD で実行）
- `bash scripts/dev/test-affected.sh`: exit 0（long-horizon-pilot と parent-eval-blind の単体試験、test-launcher-refusals.sh など。crate の試験は対象外）。
- `cargo fmt --all -- --check`: exit 0。`cargo clippy --workspace -- -D warnings`: exit 0（警告なし）。Rust の差分は無い。

## commit（件名）
- pilot-fix setup-rates: test_setup_rates_ の試験（試行の daemon の config が setup の run の料金を持つ）を先に足す
- pilot-fix setup-rates: 試行の daemon の config に開始時の戦略 v1 の setup の run の料金を足す（--llm-config の同じ表は 1 つにまとめ、違う値は試行の前に止める）。試験は test_pilot_gate.py の test_setup_rates_ に移す
- pilot-fix setup-rates: ADR の付記（段 pilot-fix）と進捗
- pilot-fix setup-rates: 進捗に提出時の HEAD の fmt・clippy の結果を書く

## 未解決
- 実 daemon での確認（`--harness config` 相当の TOML で C11 new を流し、root が作られること）はしていない。cargo build が要り、この run の壁時計に
  収まらないため。運用者が 2 回目の pilot を流すと確かめられる。

## 提案
- 無し。
