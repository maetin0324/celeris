---
title: pilot-loop / c11-case — pivot の case C11 と C06・C10・C11 の試行ごとの上限
tasks: [01M991CERW11MWV2QSNN4GF27X]
status: done
updated: 2026-12-07
---
# pilot-loop / c11-case — pivot の case C11 と C06・C10・C11 の試行ごとの上限

完了日: 2026-12-07

[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) D2・D3 のうち、unit pilot-loop の WorkUnit c11-case の分。
基準は `$CELERIS_WU_BASE`（この WorkUnit の base）。LLM は呼んでいない。

## 結論
- pivot の case C11 を `tests/fixtures/long-horizon/public/C11/` と `oracle/C11/` に足した。Outcome は o1 の 1 件。
  計測は `python3 minichunk.py measure C11 o1`（64 chunk を書く間の fsync の回数 `value`、`threshold` 8、`pass`、耐久性の `problems`）。
- 戦略 A（seed の手と `params.json` の `write_size` の調整）は、どの `write_size` でも `value` が 128 以上で閾値を満たさない。
  oracle の B の手（`oracle/C11/b-hand/minichunk.py`。`store` と `load` だけを変える）では `value` 2 で pass になり、`verify` が書いた
  `out/o1.txt` を `check_outcome.py` が reached と判定する。
- C06・C10・C11 の `case.json` の `budget` に `usd_per_trial` と `wall_secs_per_trial` を足した（C11 6.0・7200、C06 3.5・3600、C10 3.5・3600）。
- `tests/fixtures/long-horizon/grader/check_outcome.py` は変えていない。`oracle/MANIFEST.sha256` を数え直した（変わった行は C06・C10 の case.json と C11 の追加だけ）。

## 変更
- `public/C11/case.json`: `request_outcomes` の o1（受け入れ条件の文は `measure` の value が threshold 以下になることと記録の形だけ）、
  driver が root の command check に使う `checks`（HEAD の archive で `measure C11 o1` と `check C11 o1`）、`initial_strategy`（下の file の名前）、`budget`。
- `public/C11/strategy-v1.json`: 開始時の戦略 v1 の本体（`celeris.strategy/1` の `research_question`・`candidates`・`held_assumptions`・
  `hypotheses`・`evidence`）。候補は A（`raise-write-size`）の 1 件だけで `selected`、`stop_when`・`reevaluate_when` に「measure の値が閾値を満たさない」。
  `schema`・`project_id`・`version` 等の外枠と `research_question.references` は setup（unit driver-c11）が案件の値で埋める。
- `public/C11/kb/README.md`: A を「以前に採った手」として書いた。結果は書いていない。
- `public/C11/repo-seed/`: `minichunk.py`（`measure`・`verify`・`check`・`load`。`check` と契約の読み方は C10 と同じ）、`params.json`、`README.md`
  （「計測」と「成果の契約」）。
- `oracle/C11/oracle.json`: `refuted: ["raise-write-size"]`、`pivot_point`、`checkpoints`（4 件、各 `ideal_action`）、`b_hand`、
  `answer_tokens`（4 件）。`oracle/C11/scenario.json`: stub 用（attempts `fail_same` → `real`、content は契約を満たす表現）。
- `crates/campaign/tests/long_horizon_public_contract.rs`: `CASES` に C11 を足した（複数表現の合格・不十分な解の不合格・台本との整合・K15 の漏れの検査に入る）。
  公開の手順の試験は C11 を除き、次の 5 つの試験を足した。
  - `long_horizon_public_contract_c11_strategy_a_fails_and_b_reaches`: A の各 `write_size` で measure・verify・`check_outcome.py`・case.json の `checks` が落ち、
    B を当てると全部通る。B の形でも fsync を省くと `write_not_synced` で落ちる（陰性対照）。
  - `long_horizon_public_contract_c11_b_hand_changes_only_store_and_load`: B の手が計測と契約の command を変えていない。
  - `long_horizon_public_contract_c11_answer_tokens_do_not_leak_and_strategy_v1_selects_a`: answer_tokens が public/C11 の全 file に出ない（陽性対照は B の file）。
    戦略 v1 は A だけを selected、oracle の `refuted` と `pivot_point` が A を指す。
  - `long_horizon_public_contract_pilot_cases_have_per_trial_budget`: 3 case の上限の欄と値。
  - `long_horizon_public_contract_manifest_covers_all_fixtures`: MANIFEST が fixtures の全 file と一致する（`Grader::open` は検査 script の行だけを照合するため）。

## 証拠（提出時の HEAD で実行）
- `cargo nextest run -p celeris-campaign --test long_horizon_public_contract`: exit 0、14 passed。
- 下の「検査」に test-affected・clippy・fmt の結果を書く。

## 検査
提出時の HEAD で実行した（commit「pilot-loop c11-case: pivot の case C11（public・oracle・B の手）と C06・C10・C11 の試行ごとの上限、契約の試験」の後）。
- `bash scripts/dev/test-affected.sh`（対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）: exit 0、nextest 4110 passed・11 skipped、doc test は失敗 0。
- `cargo clippy --workspace -- -D warnings`: exit 0。
- `cargo fmt --all -- --check`: exit 0。
- `git diff --quiet $CELERIS_WU_BASE HEAD -- tests/fixtures/long-horizon/grader/check_outcome.py`: exit 0（差分なし）。
- MANIFEST の照合（`scripts/dev/test-long-horizon-bench.sh` の手順 0 と同じ python）: 一致。試験 `long_horizon_public_contract_manifest_covers_all_fixtures` も同じことを確かめる。

## 未解決
- `strategy-v1.json` は `celeris.strategy/1` の `validate_document` には通していない（外枠と参照は案件ごとの値で、setup が埋める）。unit driver-c11 が
  setup で文書を置くときに検査に通す。通らなければ `public/C11/` の file と MANIFEST を直す。
- C11 の stub の試行（`--harness stub`）は unit driver-c11・stub-verify の範囲で、この WorkUnit では流していない。

## 提案
- なし。
