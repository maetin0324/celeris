---
title: fix-zero-cache — 起動しなかった reviewer run の usage の cache の 2 欄を既知の 0 にする
tasks: [01M9FNCG7NAJV1PSEMR3D7GC60]
status: done
updated: 2026-12-10
completed: 2026-12-10
---
# fix-zero-cache（WU）

完了日: 2026-12-10

基準は `$CELERIS_WU_BASE`（task の branch の先端。done の repro-rs・repro-py を含む）。変えたのは次の 4 file だけ。
`scripts/dev/long-horizon-pilot/`（`driver.py`・`pilot_gate.py`）・C11 の fixtures・oracle・`check_outcome.py`・評価器の prompt・
rubric・`approval-item5.json`・pricing・budget・store・`leases.rs` は変えていない。実 LLM は流していない。本番に触れていない。

- `crates/task-dispatch/src/dispatcher/review_verdict.rs`: `on_review_finished` の D1 の枝（用意したが起動しなかった reviewer run）の
  usage に `cache_read_tokens: Some(0)`・`cache_creation_tokens: Some(0)` を足した。
- `crates/task-dispatch/src/dispatcher/tests/review_unlaunched_reviewer.rs`: 既存の試験が比べる `zero_usage()` を cache 0 つきに直した
  （repro-rs の申し送り）。
- `agent-docs/adr/2026-12-09-unlaunched-reviewer-run-usage.md`: 付記 2026-12-10（unit pivot-fix2）を足し、D1 の箇条に付記への 1 行を足した。
- この記録。

## 結論
- 直した後の D1 の run の `runs.usage_json` は
  `{"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_creation_tokens":0,"cost_usd":0.0}`。repro-rs が足した
  `review_unlaunched_reviewer_cache_zero_usage` は直す前に落ち（repro-rs.md）、直した後は通る。
- 起動した後に止めた run の経路（`close_aborted_run` と、停止時・review 中でなくなった task の `close_review_run` の `usage: None`）は
  変えていない。`git diff "$CELERIS_WU_BASE" -- crates/task-dispatch/src/dispatcher/leases.rs` は空。その経路の試験
  （`review_unlaunched_reviewer_launched_without_usage_stays_unknown`・`_lease_loss_stays_unknown`・
  `_launched_then_interrupted_stays_unknown`、`usd_unknown_runs` 1）は変えずに通る。
- Rust の予算の数え（`run_budget_cost`）は cache の `None` を 0 として足すので、D1 の run の費用（`Known(0)`）は変わらない。

## 実装前 brief
1. 根本原因: D1 の枝が書く usage は cache の 2 欄が `None` で、`Usage` の serde は `None` を JSON に出さない。pilot の `driver.py` の
   `collect_usage` と `pilot_gate.py` は cache の欄の無い usage を `cache_missing` に数える。症状は C11 の再試行の
   `pilot_budget`（`stopped_by=usd_missing`、`collect_usage=cache_missing:3`）に出た。raw の facts で、cache の欄の無い 3 件が全て
   reviewer の `{"input_tokens":0,"output_tokens":0,"cost_usd":0.0}` であることを確かめた。
2. 責務 owner: 値を書く `on_review_finished` の D1 の枝（`review_verdict.rs`）。
3. 既存の再利用先: `close_review_run`（`leases.rs`、usage を引数で受ける）、repro-rs の試験 `review_unlaunched_reviewer_cache_zero_usage`、
   既存の `review_unlaunched_reviewer_` 4 件。
4. 選択肢: (a) D1 の値に cache 0 を足す（採用。LLM を呼んでいないので事実で、1 か所で済む）。(b) `pilot_gate.py`・`driver.py` で
   token 0・0 USD の reviewer の行を除く（症状の出た所の特例。`pilot_gate.py` を直すと runbook の規則で後の試行が real_llm に
   数えられない）。(c) `Usage` の serde で `None` を出す（全ての run の JSON が変わり、欠測と 0 の区別が無くなる）。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 無し（D1 の値を置き換えた。旧い値を比べていた `zero_usage()` を同じ変更で直した）。
7. 不変条件: `budget-unknown-cost-stops`（起動した後に止めた run は `usage: None` のまま費用不明）。試験は
   `review_unlaunched_reviewer_` の 5 件。

## 実行したコマンドと結果（提出時の HEAD で実行）
- `cargo nextest run -p task-dispatch -E 'test(review_unlaunched_reviewer_)'` → exit 0、5 件 pass（`review_unlaunched_reviewer_cache_zero_usage`
  を含む）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-doc-links.sh` → exit 0。`bash scripts/dev/check-adr-numbers.sh` → exit 0。
  `sh scripts/dev/progress-index.sh --check` → exit 0。`sh scripts/dev/check-doc-layout.sh scripts/dev/docs-layout.tsv` → exit 0（ok）。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 上の 4 file だけ。
- `bash scripts/dev/test-affected.sh` は流していない（計画の指示。後の WU fix-doc-type が直すまで
  `strategy_doc_type_string_rejected_by_makes_no_approval_decision` が落ちる。test-affected は fix-doc-type と段の統合が流す）。

## 未解決事項（後の unit への申し送り）
- fix-driver: D1 の新しい usage（cache の 2 欄つき）を `driver.py` の `collect_usage` と `pilot_gate.py` が欠測に数えないことの試験を
  `scripts/dev/long-horizon-pilot/` の既存の `test_*.py` に足す。`pilot_gate.py` は変えない。
- closeout: 本番への移行は release の後に新しく閉じる行だけが変わる（既に閉じた行は変えない）。本番の config・DB の書き換えは無い。
