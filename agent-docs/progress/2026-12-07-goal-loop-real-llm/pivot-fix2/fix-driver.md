---
title: fix-driver — driver の代役の rejected_by_not_list と rejected_unanswered、D1 の usage を欠測に数えないことの試験
tasks: [01M9FNCG7NAJV1PSEMR3D7GC60]
status: done
completed: 2026-12-10
updated: 2026-12-10
---
# fix-driver（WU）

完了日: 2026-12-10

基準は `$CELERIS_WU_BASE`（task の branch の先端。done の repro-rs・repro-py・fix-zero-cache・fix-doc-type を含む）。検査は提出時の HEAD で実行した。
LLM の run は起こしていない。本番に触れていない。`pilot_gate.py`・`check_outcome.py`・C11 の fixtures・oracle・評価器の prompt・rubric・
`approval-item5.json` は変えていない。設計の記録は ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-10（unit pivot-fix2）の (6)(7)。

## 変えたもの
- `scripts/dev/long-horizon-pilot/driver.py`
  - `strategy_v2_refusal`: v2 の中の v1 の `selected` の候補の `rejected_by` が並び（list）でなければ `("rejected_by_not_list", None)` を返す。
    文字列を 1 文字ずつ証拠の id として読まない。欄が無い候補は型の既定どおり空の並び（`no_refute_evidence` のまま）。docstring を直した。
  - `REJECTED_KEY = "rejected"`（`task_core::decision::REJECTED_KEY`）と `project_decisions(..., suffixed=False)`: `suffixed` なら `free_key` の
    接尾辞 `-<数>` の key も合わせる。行に `key` を足した（既存の呼び出しは `suffixed` を渡さず、結果は同じ）。
  - `Trial.note_rejected`: 案件の open の決定のうち key が `rejected` か `rejected-<数>` のものに答えず、決定ごとに 1 回だけ op `rejected_unanswered`
    （`decision_id`・`key`・`question`）を書く。`wait_end` の巡回で `serve_strategy_v2` の後に呼ぶ（`quiet_since` は戻さない。試行は終えない）。
    op `strategy_v1` の無い試行では読まない（規則 1・2 と同じ範囲）。
  - `standin_record`: `unanswered` に `rejected_unanswered` も数える。module の docstring に 1 行。
- `scripts/dev/long-horizon-pilot/test_driver_standin.py`: 不変条件 (6) と試験 3 件（下）、(5) の試験に `note_rejected` の 0 を足した。
- `scripts/dev/long-horizon-pilot/test_driver_usage.py`: class `UnlaunchedReviewerUsage`（試験 2 件）。
- `scripts/dev/long-horizon-pilot/test_pilot_gate.py`: class `UnlaunchedReviewerUsage`（試験 2 件）。
- `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md`: 付記 2026-12-10（unit pivot-fix2）に (6)（`rejected_by_not_list`・`rejected_unanswered`）と
  (7)（D1 の usage の数え方）。
- `agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md`: 『pivot の再試行』の実行前の確認 1 に pivot-fix2 の 2 つの直し（D1 の usage を欠測に
  数えない・型に合わない文書は承認の決定にならない）と「op `rejected_unanswered` が出たときの運用者の手順（試行を止めて人に返す）」、
  『流した後に見るもの』に step `rejected_unanswered` と `standin.unanswered` の中身、ops を読む command に `rejected_unanswered`。
- この記録。

## 実装前 brief
1. 根本原因: (a) `strategy_v2_refusal` が `old.get("rejected_by") or []` をそのまま反復し、文字列 `"ev-root-write-size"` を 1 文字ずつ evidence の id と
   照らして `no_refute_evidence` を返した（型の違反と反証の証拠の無さを区別しない）。(b) fix-doc-type の後、型に合わない文書の承認の要求は
   受け付けなかった要求のまとめの決定（key `rejected`、`needed_before: self`）になるが、代役はその決定を読まず、試行が壁時計まで待った理由が raw に残らない。
   (c) D1 の usage の修復後の行を driver・gate が欠測に数えないことを示す試験が無い。
2. 責務 owner: `driver.py` の `strategy_v2_refusal`（代役の規則 1 の判定）と `Trial` の代役の巡回（`wait_end` の中の `serve_*`）・`standin_record`。
   (c) は数える側（`collect_usage`・`invocation_gaps`）の試験。
3. 既存の再利用先: `project_decisions`（key・status で決定を読む。接尾辞の合わせ方だけ足した）、`standin_ops`（ops を正本にした 1 回だけの記録）、
   試験の一時 DB と `run_wait_end`（偽の時計）、`test_driver_usage.db()`・`test_pilot_gate.complete_facts()`・`Raw`。
4. 選択肢: (a) 代役が `rejected` に答える（代役の規則を広げる。人の決定が要るので採らない）。(b) op を書いたら試行を終える（`end` の値を増やす。
   止めるのは運用者という objective と合わないので採らない）。(c) 答えず op を 1 回書き、試行は上限まで待ち、運用者が止めて人に返す（採用）。
   読む範囲は、全試行（v1 の無い試行も）と、v1 のある試行だけ、の 2 案。代役の規則 1・2 と `standin` の集計が v1 のある試行だけで働く（付記
   2026-12-09（unit standin）、試験の不変条件 (5)「v1 の無い試行では DB を読まない」）ので、同じ範囲にした。型に合わない戦略の承認の要求が出るのは
   戦略の版を書く v1 のある試行（C11）。
5. 新しい状態・分岐・fallback・port: op の step `rejected_unanswered` 1 つ（ops に書くだけ。driver の memory に別の表を持たない）と、
   `strategy_v2_unanswered` の reason `rejected_by_not_list`。他は無し。
6. 撤去対象: `rejected_by` を `or []` で読んで文字列を反復していた読み方（同じ行を置き換えた）。旧い経路・設定・API は無し。
7. 不変条件と試験:
   - 並びでない `rejected_by`（文字列・null）は `rejected_by_not_list`、欄が無い候補は `no_refute_evidence`: `test_rejected_by_not_list_string_v2`（repro-py）・
     `test_rejected_by_not_list_is_written_as_the_unanswered_reason`。
   - `rejected` の決定に API を呼ばず、決定ごとに op を 1 回、`standin.unanswered` に数える。接尾辞 `-<数>` は合わせ、`rejected-x`・他の案件・answered は
     合わせない: `test_rejected_unanswered_once_per_open_rejected_decision`。
   - `wait_end` は op を書いても試行を終えず上限まで待つ: `test_wait_end_records_rejected_unanswered_and_keeps_waiting`（`end=wall_limit`、120 秒）。
   - v1 の無い試行は DB を読まない: `test_trial_without_strategy_v1_does_not_read_the_db`（`note_rejected` が 0）。
   - 修復後の D1 の行は欠測でなく 0 を足す、修復前の形は `cache_missing`: `test_driver_usage.py` の `UnlaunchedReviewerUsage` の 2 件、
     `test_pilot_gate.py` の `UnlaunchedReviewerUsage` の 2 件（`usage_complete` は pass と unknown）。
   既存の試験で検出できない理由は各試験の docstring に書いた（これまでの一時 DB に key `rejected` の決定が無く、usage の行に Rust の D1 の JSON が無かった）。

## 試験の行の形（試行の DB の実データ）
- D1 の修復後: `{"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_creation_tokens":0,"cost_usd":0.0}`（repro-rs の
  `review_unlaunched_reviewer_cache_zero_usage` が assert する JSON と同じ文字列）。
- D1 の修復前: `{"input_tokens":0,"output_tokens":0,"cost_usd":0.0}`（2026-12-10 05:57Z の再試行の試行 1 の reviewer の run 3 件。試行の id は ADR 2026-12-09-unlaunched-reviewer-run-usage の付記 2026-12-10 にある）。
  3 行で `collect_usage` は `cache_missing:3`、tokens・cache・usd は null。
- 文字列の `rejected_by`: v1 の selected の候補の `rejected_by` が `"ev-root-write-size"`、evidence に同じ id の stance refute の行。

## 証拠（提出時の HEAD で実行）
- `for t in scripts/dev/long-horizon-pilot/test_*.py; do python3 -I $t -v; done`: 8 file とも exit 0。`test_copy_goal_grader` 7・`test_driver_standin` 20・
  `test_driver_usage` 39・`test_pilot_budget` 23・`test_pilot_daemon` 11・`test_pilot_drain` 15・`test_pilot_effect` 21・`test_pilot_gate` 44（全て OK）。
- 範囲・変えないものの確認、test-affected・clippy・fmt・文書の検査の結果は下の「検査」に書く。

## 検査
提出時の HEAD（commit「pivot-fix2 fix-driver: 記録の試行の id を hash と読まれない書き方にする」）で実行した。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path は 7 件（ADR・runbook・この記録・`driver.py`・`test_driver_standin.py`・`test_driver_usage.py`・
  `test_pilot_gate.py`）。`git diff --stat $CELERIS_WU_BASE HEAD -- scripts/dev/long-horizon-pilot/pilot_gate.py tests/fixtures/long-horizon
  agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json` は空（`check_outcome.py`・評価器の prompt・oracle は `tests/fixtures/long-horizon` の下）。
- `bash scripts/dev/test-affected.sh`: exit 0（231 秒）。Rust の crate の変更は無く、対象は long-horizon-pilot の単体試験（上の 8 file を含む）・
  `test-git-seed`・`test-stub-reviewer`・`test-launcher-refusals`（7 件の拒否）・`check-no-pattern-kill`・repo health
  （`verdict=pass exit=0 new=0 worsened=1`。worsened の 1 件は `dup.contract` の `UsageError`〈`pilot_budget.py` などの 3 file〉で、この WU の差分は触れていない）。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/check-doc-links.sh`: exit 0。`bash scripts/dev/check-adr-numbers.sh`: exit 0（496 files）。`sh scripts/dev/progress-index.sh --check`: exit 0
  （1 回目は記録の試行の id を commit の hash と読んで exit 1。書き方を直した）。`sh scripts/dev/check-doc-layout.sh scripts/dev/docs-layout.tsv`: exit 0。
- `test-strategy-pivot-stub.sh` は流していない（closeout の担当。driver の変更は `rejected` の決定が無い試行の挙動を変えない）。

## 未解決事項
- 代役は `rejected` の決定に答えないので、型に合わない文書を CoS が書いた試行は上限まで待つ。運用者が止めて人に返す手順は runbook に書いた。
  代役の規則を広げるか（例: `rejected` に答えて書き手に直させる）は人の決定。
- v1 の無い試行（old arm 等）では `rejected` の決定を読まない。その試行で worker の要求が受け付けられなかった場合の待ちの理由は、今までどおり raw に残らない。

## 本番への移行
無し。変えたのは pilot の driver（一時 daemon・一時 DB だけを読む script）とその試験、ADR の付記・runbook・この記録だけで、本番の daemon・DB・config・
release は変えない。
