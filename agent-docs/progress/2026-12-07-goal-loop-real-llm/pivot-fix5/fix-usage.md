---
title: fix-usage — reviewer・planner の run の終端の usage を写す口を 1 つにし、Spawn だけ費用 0 で閉じる（usage_gap_ を通す）
tasks: [01M9N1PHJKP3VEQVC3MZ1W0M24]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# fix-usage（WU、pivot-fix5）

結論: 付記 2026-12-12（pivot-fix5）D1（[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md)）のとおり、
終端（`task_worker::Terminal`）が運ぶ usage の取り出しを終端の型の 1 か所にまとめ、`design_gate::run_end_of` が
`Terminal::Error`・`Terminal::Question` の usage を残すようにした。`Err(AdapterError)` は `Spawn` だけを費用 0 の既知の usage にし、
他の variant は今どおり `None`（費用不明で止める）。再現の試験 `usage_gap_parent_evaluation_error_end_keeps_the_adapter_usage` が通る。
`on_side_review_finished`・`on_review_finished`・`planner_flow` に特例は足していない。LLM・daemon は使っていない。本番には触れていない。

基準は `$CELERIS_WU_BASE`（task の branch の先端）。検査は提出時の HEAD で実行した。

## 実装前 brief

1. 根本原因: `health_review/design_gate.rs` の `run_end_of` が variant ごとに usage を取り出し、`Error`・`Question` の usage を捨てていた。
   worker の run（`run_settlement.rs` の `settle_terminal`）は同じ終端の usage を残す（ADR 2026-10-20-mlsys-main2-fixes D5）。
   同じ match が `review.rs` の `run_reviewer_inner`（Question で捨てる）、`cos_chat/rollover.rs` の `outcome_usage`、
   task-worker `claude_code.rs` の `terminal_usage_slot` にもあった（写し方の二重実装）。症状は親の途中評価の reviewer run の `usage: null`。
2. 責務 owner: 終端の型の owner `crates/task-worker/src/adapter.rs`（`Terminal`・`AdapterError`）。費用 0 の値は `task_core::Usage`（`model.rs`）。
3. 既存の再利用先: `settle_terminal` の写し方（全 variant の usage を残す）、ADR 2026-12-09 D1 の費用 0 の値、試験 fixture `cp_case`。
4. 選択肢: (a) `run_end_of` の 2 枝だけ usage を返す（二重実装が残る）、(b) `run_end_of` が `run_settlement` の関数を呼ぶ（`run_settlement` の提案の型は
   worker の run 専用で、`RunEnd` の決め方も違う）、(c) 付記 D1 の案: `Terminal` の method に寄せ、5 か所の呼び出し元がそれを呼ぶ。(c) を採った。
5. 新しい状態・分岐・fallback・port: 無し。method 3 つ（`Terminal::usage`・`Terminal::usage_mut`・`AdapterError::ended_before_prompt`）と
   構築の関数 1 つ（`Usage::before_prompt`）を足した。新しい型は無い。
6. 撤去対象: `claude_code.rs` の `terminal_usage_mut`・`terminal_usage_slot`、`rollover.rs` の `outcome_usage` の match、`run_end_of`・
   `settle_terminal`・`run_reviewer_inner` の variant ごとの usage の受け渡し、`review_verdict.rs` の D1 の枝の struct の直書き。
7. 不変条件: `budget-unknown-cost-stops`（adapter が usage を返さない run、`Spawn` 以外の `Err` は `None` のまま `usd_unknown_runs` に数える）。
   試験は下の「足した試験」と既存の `review_unlaunched_reviewer_*`。

## 変えた file と関数

| file | 関数・型 | 変更 |
|---|---|---|
| `crates/task-worker/src/adapter.rs` | `Terminal::usage`・`Terminal::usage_mut`（新）、macro `terminal_usage_field` | 全 variant の `usage` 欄を取る match を 1 つにし、`&` と `&mut` の method が同じ match を使う |
| 同 | `AdapterError::ended_before_prompt`（新） | `Spawn` だけ真（付記 D1 の判定。理由は doc comment） |
| `crates/task-core/src/model.rs` | `Usage::before_prompt`（新） | token・cache 0、`cost_usd` 0.0、他は `None`（ADR 2026-12-09 D1 と同じ値） |
| `crates/task-dispatch/src/health_review/design_gate.rs` | `run_end_of` | usage を `terminal.usage()` から取る。`Err(e)` は `e.ended_before_prompt()` のときだけ `Usage::before_prompt()`。`RunEnd` と outcome の文は今と同じ |
| `crates/task-dispatch/src/run_settlement.rs` | `settle_terminal` | match の前に `terminal.usage()` を取り、各 variant の値は今と同じ（純粋な置き換え） |
| `crates/task-dispatch/src/review.rs` | `run_reviewer_inner` | `record.usage = outcome.terminal.usage()` を match の前に 1 回。Question の枝も usage を残す。`Err` の経路は変えない |
| `crates/task-dispatch/src/dispatcher/cos_chat/rollover.rs` | `outcome_usage` | `terminal.usage()` を呼ぶ 1 行に。`Err` は今どおり `None` |
| `crates/task-dispatch/src/dispatcher/review_verdict.rs` | `on_review_finished` の D1 の枝 | `Usage::before_prompt()` を使う（値は同じ） |
| `crates/task-worker/src/claude_code.rs` | `terminal_usage_mut`・`terminal_usage_slot`（削除）、run の後始末 | `usage_mut()` を使う |
| `crates/task-worker/src/claude_code/tests.rs` | resume 拒否の試験 | `terminal.usage()` を使う |
| `crates/task-dispatch/src/dispatcher/tests/project_checkpoint.rs` | `Reply::{SpawnFailThenValid, IoFailThenValid}`、`Reply::fails_first`、試験 1 件 | 下の「足した試験」 |

production の行の差（`git diff --numstat`、試験 file を除く）: adapter.rs +39、model.rs +14、design_gate.rs −5、review.rs −9、
run_settlement.rs −8、rollover.rs −12、review_verdict.rs −2（`on_review_finished` の中の行は減った）、claude_code.rs −18。合計 −1。
閾値超えの関数（`spawn_review`・`on_review_finished`・cos_chat の launch）の行は増やしていない。新しい型は無い（`dup.contract` に当たらない）。
task-dispatch の中の新しい module の依存の組は無い（`task_core::Usage`・`task_worker::adapter` は既存の依存）。

範囲（付記 D1 のとおり）: `Spawn` の費用 0 は `run_end_of`（side review と planner の run）だけ。worker の run の `settle_adapter_failure` と
final review の `run_reviewer_inner` の `Err` の経路は変えていない（どちらも今どおり `None`）。`Spawn` は `provider_failure_reason` が
`spawn` の供給側の失敗に分類するので、side review では今どおり account の cooldown を書き、判定には流さない（閉じる usage だけが変わる）。

## 足した試験

- `usage_gap_parent_evaluation_adapter_error_zero_only_before_the_prompt`（`crates/task-dispatch/src/dispatcher/tests/project_checkpoint.rs`）
  - 形: 既存の `cp_case`（fake の TS の decider・fake の adapter・LLM 0）で、評価の run の 1 回目を `Err(AdapterError::Spawn)` と
    `Err(AdapterError::Io)` で終える 2 つの場合を回す。`WorkerFinished.usage`・`runs` の行の usage・`usage_on_day` の `usd_unknown_runs` を見る。
  - 守る不変条件: `Spawn`（prompt を送る前）だけ `Usage::before_prompt()` で閉じて `usd_unknown_runs` 0。起動の後にも起きる `Io` は
    `usage: None` のまま閉じて `usd_unknown_runs` 1（欠測を 0 として足さない。`budget-unknown-cost-stops`）。
  - 既存の試験で検出できない理由: `usage_gap_parent_evaluation_error_end_keeps_the_adapter_usage` は `Ok(Terminal::Error)` だけを見る。
    `review_unlaunched_reviewer_*` は final review の D1 の枝（`on_review_finished`）だけを見て、`run_end_of` の `Err` の枝を通らない。
    `Spawn` を 0 にしない code（直す前）では `spawn` の場合の assert で落ち、`Spawn` 以外も 0 にする code では `io` の場合の assert で落ちる
    （`run_end_of` の `Err` の枝だけを一時的に直す前と同じ `None` に戻して流すと、`spawn` の場合の assert で落ちた
    〈`left: [None]`、nextest exit 100〉。確かめた後に戻した）。
- 変えた試験: `Reply` に 2 つの返し方を足し、2 回目の `done` の usage の条件を `ErrorThenValid` から `fails_first()` に広げた。
  既存の試験（`Valid`・`Missing`・`ErrorThenValid`）の返し方は変わらない。試験を消した・弱めたものは無い。

## 試験の結果（提出時の HEAD で実行）

- `cargo nextest run -p task-dispatch -E 'test(/usage_gap_|review_unlaunched_reviewer_|planner|run_settlement|reviewer_side_run_|project_controller_checkpoint_|design_gate|side_review|rollover/)'`
  → exit 0、118 件 pass（`usage_gap_` 2 件、`review_unlaunched_reviewer_` 5 件、planner の run の試験を含む）。
- `cargo nextest run -p task-dispatch -p task-worker -p task-core -E 'not test(/after_end_chat_/)'` → 4985 件のうち 4984 pass、1 fail
  （`strategy_next_replan_question_and_wait_note_say_do_not_wait_for_the_failure_item`。`control-ts` の `node_modules` が無く esbuild が
  見つからない環境の不備）。`control-ts` で `pnpm install --offline --frozen-lockfile` の後、同じ試験は pass。
  `after_end_chat_` は後の leaf fix-chat が通す（この leaf の範囲外）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo clippy --workspace --all-targets --keep-going -- -D warnings` → exit 101。指摘は全て変えていない試験 file（task-core・task-ops・
  task-api・campaign・celeris の試験、task-dispatch の `review_unlaunched_reviewer.rs:112`・`human_gates.rs:759`・`goal_loop_impl_e2e.rs:1359`・
  `goal_grader_tests.rs:188`、task-worker の `cluster_login/tests.rs:1336`）と、`adapter.rs` の既存の試験 module の型（base では 561 行目、
  この変更で 600 行目に移っただけ）。足した試験の file（`project_checkpoint.rs`）と変えた production の行に新しい指摘は無い。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh` は流していない（base に意図して落ちる `after_end_chat_` の再現の試験があり、fix-chat の前は必ず exit 100 になる）。

## 未解決

- `run_reviewer_inner`（final review）と worker の run の `Err(AdapterError::Spawn)` は今どおり費用不明（付記 D1 の範囲の外。別の設計 review が要る）。
