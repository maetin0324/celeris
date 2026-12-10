---
title: fix-zero-cache — 起動しなかった reviewer run の usage の cache の 2 欄を既知の 0 にする
tasks: [01M9FNCG7NAJV1PSEMR3D7GC60]
status: done
completed: 2026-12-10
updated: 2026-12-10
---
# fix-zero-cache（WU）

状態: done（4 回目の run。replan で範囲 check が試験 file を許すようになり、計画の 4 つの check が全て exit 0）。
コードと試験は下の結論のとおりで、`review_unlaunched_reviewer_` の 5 件・clippy・fmt・repo health は通る。

基準は `$CELERIS_WU_BASE`（task の branch の先端。done の repro-rs・repro-py を含む）。変えたのは次の 4 file だけ。
`scripts/dev/long-horizon-pilot/`（`driver.py`・`pilot_gate.py`）・C11 の fixtures・oracle・`check_outcome.py`・評価器の prompt・
rubric・`approval-item5.json`・pricing・budget・store・`leases.rs` は変えていない。実 LLM は流していない。本番に触れていない。

- `crates/task-dispatch/src/dispatcher/review_verdict.rs`: `on_review_finished` の D1 の枝（用意したが起動しなかった reviewer run）の
  usage に `cache_read_tokens: Some(0)`・`cache_creation_tokens: Some(0)` を足した。
  repo health の `size.responsibility-growth` を増やさないため、同じ関数の `RequiredChecksEvaluated` を残す for 文を囲む不要な `{ }`
  を外し（挙動は同じ）、D1 の枝の注釈を 5 行のままにした（下の「2 回目の run」）。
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

## 試験を変えた理由（契約の変更）
- D1 の契約（起動しなかった reviewer run を閉じる usage の値）が、cache の 2 欄 `None` から `Some(0)` に変わった（ADR の付記 2026-12-10）。
  既存の試験 `review_unlaunched_reviewer_deterministic_failure_is_known_zero_cost` は `WorkerFinished`・`runs` の行・replay の usage を
  `Usage` の等値で helper `zero_usage()` と比べ、旧い契約（cache の 2 欄 `None`）を固定していた。このため helper を新しい D1 の値に直した。
  試験は消しておらず、比べる欄も減らしていない（`Usage` 全体の等値のまま、期待値に cache の 2 欄 `Some(0)` を足しただけ）。
- helper を `$CELERIS_WU_BASE` の内容に戻すと、この試験は落ちる（4 回目の run で再確認: nextest exit 100、left は cache 2 欄 `Some(0)`、
  right は `None`）。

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

## 2 回目の run（run 01M9FT2MKR8TF2AQC4GVCK7QTY）
1 回目の run の後の check が 2 つ落ちた。

1. repo health（`celeris:repo-health/1`）の `size.responsibility-growth` が worsened 2 件:
   関数 `Dispatcher::on_review_finished` の行が 495 → 498（注釈 1 行と cache の 2 欄）、module `crates/task-dispatch/src/dispatcher` の
   本体の行が 2 行増えた。直し: 同じ関数の `RequiredChecksEvaluated` の for 文を囲む不要な block の `{`・`}` を外し、注釈を既存の 5 行に
   収めた。関数の行は 495、module の本体の行は base と同じ。
   `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（`verdict=pass`、`new=0 worsened=0 existing=710`）。
2. 範囲 check（scope）が `crates/task-dispatch/src/dispatcher/tests/review_unlaunched_reviewer.rs` を範囲外として exit 1。
   この file の変更（`zero_usage()` に cache 0 を足す）を戻すと、既存の試験
   `review_unlaunched_reviewer_deterministic_failure_is_known_zero_cost` が落ちる。この試験は `WorkerFinished`・`runs` の行・replay の
   usage を `Usage` の等値で `zero_usage()` と比べ、cache の欄が `None` であることを正しいとして固定している（repro-rs の試験の注釈にも
   同じ記述がある）。このため、受け入れ条件 0（`review_unlaunched_reviewer_` の試験が全部通る）と範囲 check（許す path は
   `review_verdict.rs`・ADR・`agent-docs/progress/` だけ）は同時に満たせない。計画の問題として申告した（result.json の
   `yield.plan_issue`）。直し方の案: この WU の範囲 check の許す path に
   `crates/task-dispatch/src/dispatcher/tests/review_unlaunched_reviewer\.rs` を足す。

提出時の HEAD で実行（この run）:
- `cargo nextest run -p task-dispatch -E 'test(review_unlaunched_reviewer_)'` → exit 0、5 件 pass。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0。
- 範囲 check（計画の cmd）→ exit 1（`out of scope: crates/task-dispatch/src/dispatcher/tests/review_unlaunched_reviewer.rs`）。

## 3 回目の run（run 01M9FTQT023GZDRRGWS1ZW2X73）
2 回目の run の申告は replan に届かなかった。result.json に `yield.plan_issue` と `summary` を両方書いたため、
`interpret_result_text`（`crates/task-worker/src/result_report.rs`。優先は `question` > `wait` > `summary` > `yield`）が done と
読み、celeris が同じ check を流して範囲 check で落とした。この run は `summary` を書かず `yield.plan_issue` だけを返す。
成果（branch の 4 file）は 2 回目の run から変えていない。

提出時の HEAD で実行（この run）:
- `cargo nextest run -p task-dispatch -E 'test(review_unlaunched_reviewer_)'` → exit 0、5 件 pass。
- 範囲 check（計画の cmd）→ exit 1（`out of scope: crates/task-dispatch/src/dispatcher/tests/review_unlaunched_reviewer.rs`）。
- 試験 file だけを `$CELERIS_WU_BASE` の内容に戻して同じ nextest → exit 100、
  `review_unlaunched_reviewer_deterministic_failure_is_known_zero_cost` が落ちる（left は cache 2 欄 `Some(0)`、right は `None`）。
  確かめた後に HEAD の内容へ戻した。
- `git diff "$CELERIS_WU_BASE" -- crates/task-dispatch/src/dispatcher/leases.rs scripts/dev/long-horizon-pilot/` は空。

## 4 回目の run（replan の後）
計画の replan で範囲 check の許す path に `crates/task-dispatch/src/dispatcher/tests/review_unlaunched_reviewer.rs` が入った。
成果（branch の 4 file）は 3 回目の run から変えず、check を流し直した。

提出時の HEAD で実行（この run）:
- `cargo nextest run -p task-dispatch -E 'test(review_unlaunched_reviewer_)'` → exit 0、5 件 pass（2081 件 skip）。
- `cargo fmt --all -- --check && cargo clippy --workspace -- -D warnings` → exit 0。
- `grep -q 'unit pivot-fix2' agent-docs/adr/2026-12-09-unlaunched-reviewer-run-usage.md` → exit 0。
- 範囲 check（計画の cmd、`sh "$CELERIS_WU_SCOPE_PATHS"` の 4 file）→ exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（`verdict=pass`、`new=0 worsened=0`、
  `size.responsibility-growth` pass）。
- 試験 file だけを `$CELERIS_WU_BASE` の内容に戻して同じ nextest → exit 100（上の「試験を変えた理由」）。確かめた後に HEAD の内容へ戻した。
- `git diff "$CELERIS_WU_BASE" -- crates/task-dispatch/src/dispatcher/leases.rs scripts/dev/long-horizon-pilot/ crates/task-core/` は空。

## 未解決事項（後の unit への申し送り）
- fix-driver: D1 の新しい usage（cache の 2 欄つき）を `driver.py` の `collect_usage` と `pilot_gate.py` が欠測に数えないことの試験を
  `scripts/dev/long-horizon-pilot/` の既存の `test_*.py` に足す。`pilot_gate.py` は変えない。
- closeout: 本番への移行は release の後に新しく閉じる行だけが変わる（既に閉じた行は変えない）。本番の config・DB の書き換えは無い。
