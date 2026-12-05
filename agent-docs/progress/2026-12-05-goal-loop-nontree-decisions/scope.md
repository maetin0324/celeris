---
title: goal-loop 子 4 — WU scope（決定を受け付ける run の範囲の境界の試験）
tasks: [01M92GVGVFVPG1SH43Y73MEJ1Q]
status: done
updated: 2026-12-05
---
# goal-loop 子 4 — WU scope（決定を受け付ける run の範囲の境界の試験）

完了日: 2026-12-05

結論: 決定を受け付ける run の範囲（ADR-0079 付記（2026-12-05）1.・2.）の境界を 5 試験で固めた。5 試験とも通る。
プロダクションの code は変えていない（範囲と試験は食い違わなかった）。試験は新しい file
`crates/task-dispatch/src/dispatcher/tests/nontree_decision_scope.rs` に置き、`crates/task-dispatch/src/dispatcher/tests/mod.rs`
に登録した（objective の `tests.rs` は、この crate では `tests/mod.rs`。`nontree_decisions.rs` には書いていない。登録の行は
WU guards と衝突しないよう `mod nontree_decisions;` から離れた `mod reviewer_side_run;` の後に置いた）。

## 試験と結果

すべて `[execution.tree] enabled = true`（`tree_limits()`）で、worker の run の `result.json` に `needed_before: ["self"]` の
`decisions` を書かせて終える（s5 は書かせない）。`RunContext` は試験の adapter が受け取った `RunRequest` から読み、prompt は
本物の `task_worker::claude_code::build_prompt` で作って、`task_worker::preamble::decision_requests_section` の見出し
（`## 人への決定の要求（ADR-0079 D7）`）の有無を見る。

| 試験 | 確かめたこと | 結果 |
|---|---|---|
| s1 `scope_conversation_run_ignores_decisions` | 対話の task（`task_ops::conversation::start`。Execute・計画なし・`is_conversation` 真）: `accepts_worker_decisions` 偽、決定 0 行・受信箱 0 件・`DecisionRequested` なし、返事の行が書かれ task は done、run は 1 本で `decision_requests` 偽・prompt に節なし | PASS |
| s2 `scope_v1_v2_plan_work_unit_ignores_decisions` | v1 の計画（a → b → c）を持つ非木の task: `accepts_worker_decisions` 偽、3 WU とも 1 run で done・task done、各 WU の run は `decision_requests` 偽・prompt に節なし、決定 0 行 | PASS |
| s3 `scope_planner_run_ignores_decisions` | 計画の無い compound（人の明示）の非木の task（task 自体は `accepts_worker_decisions` 真）: planner の run は 1 本で `decision_requests` 偽・prompt に節なし、planner の `result.json` の決定は 0 行、v3 の計画を採用、対照として採用後の leaf の run は節あり、task done、replay の突き合わせ差分 0 | PASS |
| s4 `scope_non_execute_task_ignores_decisions` | `TaskKind::Plan` の非木の task は worker の run を起こす: `accepts_worker_decisions` 偽、run は 1 本で `decision_requests` 偽・prompt に節なし、決定 0 行、計画の review を経て done、子 3 件が draft。`Review`・`Approval` の task も `accepts_worker_decisions` 偽 | PASS |
| s5 `scope_decision_requests_true_for_atomic_and_tree` | 非木の atomic な Execute の task の run（範囲 (ii)）、v3 の計画を持つ root の leaf の WU の run と `task.tree` を持つ子 task の run（範囲 (i)）は `decision_requests` 真で prompt に節あり。root の planner の run は節なし。task は done、replay の突き合わせ差分 0 | PASS |

### s4: `Review`・`Approval` の task が worker の run を起こさない根拠

- `Approval`: `crates/task-core/src/transition.rs:413`（`Trigger::Dispatch` は `kind != Approval` のときだけ通る）と
  `crates/task-core/src/store/tasks.rs:366`〜`:371`（`ready_tasks` が SQL で `Approval` を除く）。人が答える task で、run は起きない。
- `Review`: `crates/task-dispatch/src/review.rs:1138`〜`:1139`（`synthetic_review_task`。`Review` の task は永続化しない合成の task で、
  reviewer の run の記録に使う）。reviewer の run の終わりは `crates/task-dispatch/src/dispatcher/review_verdict.rs:23` の
  `on_review_finished` が受け、`on_worker_finished` を通らない。`worker_decisions` の呼び出しは
  `crates/task-dispatch/src/dispatcher/worker_finish.rs:543`（WU の run）と `:682`（atomic の run）の 2 か所だけ。
- `Plan`: worker の run を起こす（`crates/task-dispatch/src/dispatcher/worker_task.rs:394` の `TaskKind::Plan` の分岐が
  `plan.json` を消してから run を起こす）。そのため s4 は `Plan` の task の run を通して確かめた。

## 試験が境界の破れを検出することの確認（変異）

試験の後で、プロダクションの code を一時的に壊して試験が落ちることを確かめ、`git checkout --` で元に戻した（commit には含めない）。

1. `accepts_worker_decisions` を `Ok(limits.tree.enabled)` にし（対話・kind・計画の条件を全部外す）、`dispatch_run.rs` の
   `!is_planner_dispatch` を外した: `cargo nextest run -p task-dispatch nontree_decision_scope --no-fail-fast` は 5 試験とも FAIL
   （s1・s2・s4 は `accepts_worker_decisions` の直接の assert、s3・s5 は planner の run の `decision_requests`）。
2. 同じ変異で、s1・s2・s4 の `accepts_worker_decisions` の直接の assert を一時的に外した: 5 試験とも FAIL。s1・s2・s4 は
   `report.idle` が偽（決定が記録されて task か WU が答えを待って止まった）で落ちた。run の流れだけでも範囲の破れを検出する。

## 証拠（提出時の HEAD で実行）

- `cargo nextest run -p task-dispatch nontree_decision_scope tree_decisions conversation_cos` → exit 0、50 tests run: 50 passed、
  1965 skipped。
- `cargo nextest run -p task-dispatch nontree_decision_scope --status-level pass` → 5 passed（上の表の 5 試験）。
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo clippy -p task-dispatch --tests -- -D warnings` → exit 101。原因は base からある `crates/task-dispatch/src/dispatcher/tests/human_gates.rs:759`
  の `collapsible_if` 1 件だけ（この WU の file ではない。repo の検査コマンドは `--tests` を付けないので release gate には掛からない）。
  この WU の試験 file には lint の指摘が無い。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path は、この WU の 3 file（試験 file・`tests/mod.rs`・この進捗）だけ。

## LoC の差分（基準は `$CELERIS_WU_BASE`）

- production: 0 行（変えていない）。
- 試験: `nontree_decision_scope.rs` +476 行（新規）、`tests/mod.rs` +4 行。増えた理由: 範囲の外の 4 種の run（対話・v1 の WU・
  planner・Plan の task）と範囲の中の 3 種の run（非木の atomic・v3 の leaf・木の子 task）を、本物の dispatcher の流れと本物の
  prompt で 1 本ずつ通すため。adapter（`ScopeAdapter`）は計画・`plan.json`・`review.json`・`result.json` を書き分ける 1 つにまとめた。

## 未解決事項

- `cargo clippy -p task-dispatch --tests -- -D warnings` が base の `human_gates.rs:759` で落ちる（上記）。この WU の範囲の外。
- v2 の計画（並列の WU。git の worktree が要る）の WU の run は試験していない。v1 と v2 は同じ判定（`execution_plan_active` が
  `Some` で v3 でない）で範囲の外になるので、s2 は v1 で確かめた（objective の「v1 か v2」）。

## 提案

無し。
