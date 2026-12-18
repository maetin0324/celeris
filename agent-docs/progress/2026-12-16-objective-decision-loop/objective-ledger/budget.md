---
title: objective-decision-loop objective-ledger budget — 自己改善の累計の述語、同じ失敗の回数、config の 3 欄
tasks: [01MA0AD5A8CJNY7HST91Y91X4N]
status: done
updated: 2026-12-17
---
# objective-ledger / budget

完了日: 2026-12-17。[ADR 2026-12-16-objective-decision-loop](../../../adr/2026-12-16-objective-decision-loop.md) の D3 と付記 A2・A4 を実装した。

## 実装前 brief
1. 根本原因: 予算は 1 日ごとの量だけで、日か root を替えると戻る。同じ失敗は controller の wake から数えるので、controller が `off` の案件の失敗を数えられない。
2. 責務 owner: `task_ops::project_budget`（述語と回数）、`crates/celeris/src/config/project_controller.rs`（欄）。
3. 既存の再利用先: `task_core::objective_decisions::adopted_totals`、`budget_cost`、`failure_signature`、`usd_to_micros`。
4. 選択肢: (a) 1 日の `exceeded`・`BudgetKind` に足す、(b) 別の述語と種類。数える範囲が違い、1 日の guard に起きない種類が混ざるので (b)。
5. 新しい状態・分岐・fallback・port: 無し（上限 3 欄は未設定なら止まる）。
6. 撤去対象: `project_guard` の wake を数える loop。
7. 不変条件: 累計は日・root の交代で戻らない、費用不明は止める、述語は何も書かない。試験は下の表。

## 変更
- `objective-ledger budget repro: …（13 件が落ちる）`
- `objective-ledger budget fix: …`

| 受け入れ条件 | 実装 | 試験（`decision_loop_budget_`） |
|---|---|---|
| 0 述語 | `self_improvement_within` | `is_within_only_below_all_three_caps`、`total_survives_day_changes_and_new_roots`、`counts_only_the_adopted_lineage`、`unknown_cost_stops_before_any_other_cap`、`unset_cap_stops`、`within_creates_no_work`（全部の表の行数が不変） |
| 1 retry | 同上 | `retry_keeps_cost_attempts_and_slots`（主体 `cos:` と `human:`）、`retry_chain_never_restores_the_budget` |
| 2 同じ失敗 | `same_failure_count`、`project_guard` | `same_failure_counts_root_events_without_a_controller`、`same_failure_counts_from_since`、`guard_counts_root_failures_from_events` |
| 3 config | 3 欄、example、`docs/ops/project-controller.md` | `config_reads_the_three_caps_and_keeps_them_unset_by_default`、`config_rejects_zero_and_non_finite_caps` |
| 4 名前 | `grep -rn self_improvement_within crates/task-dispatch/src crates/task-worker/src` → 0 件（exit 1） | — |

ADR の署名との差: `self_improvement_within` に `rates` を足した（`[budget_rates]` の単価で換算するため。`usage` と同じ）。`now` は署名どおり受け取るが、日で切らないので使わない。

## repro と fix の出力
command: `cargo nextest run -p task-ops -p celeris -p task-dispatch --no-fail-fast decision_loop_budget_`
- repro の commit: exit 100、`13 tests run: 0 passed, 13 failed`。12 件は stub の `not implemented` か config の未知の欄・検査なし、guard の 1 件は元の loop が wake だけを数えて `the third failure stops` で落ちた。
- fix: `13 tests run: 13 passed`。
- fix から 1 つずつ外すと対応する試験が落ちた（戻した）: `since` の条件 → 2 件、retry の後継の試行数 → 4 件、費用不明 → 3 件、`review_failed` の種類 → 1 件。

## 証拠（fix の commit で実行。その後に変えたのはこの記録だけ）
- `bash scripts/dev/test-affected.sh` → exit 0（`7481 tests run: 7481 passed, 33 skipped`、web の unit 777 件 pass、`repo_health_gate: all checks passed`）
- `cargo clippy --workspace -- -D warnings`、`cargo clippy --workspace --all-targets -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- 既存の controller・guard の試験を含む 326 件 → pass。`project_guard.rs` の本体は 292 行 → 268 行。

## 本番への移行
- 人が `[project_controller.budget]` に 3 欄を書くまで `CapUnset`。値は決めていない。release を戻すときは先に 3 欄を消す。

## 未解決事項
- ADR D3 の案 (c)「費用の上限を置かない」は、未設定が `CapUnset` なので欄を省いては表せない（大きな値を書く）。
- `project_recovery_k32_*` は event を実時刻、数え始めを仮想時刻で書くので、人の変更の後の数え直しを確かめなくなった。代わりに `guard_counts_root_failures_from_events` が確かめる。
- `delegate.json` の子の費用は集合に入らない（store.md の未解決事項のまま）。
- 述語を呼ぶ起票の門は authz-split が足す。

## 提案
なし
