---
title: strategy-root / pivot-e2e — LLM 0 の台本の pivot（v1 の root の不到達 → 反証つきの v2 → Critic → 承認）と、次の root が起きないことの確認
tasks: [01M9BP6YRRS6FHTWB8N9HSKEFA]
status: done
updated: 2026-12-09
---
# strategy-root / pivot-e2e（WU）

完了日: 2026-12-09

基準は `$CELERIS_WU_BASE`。[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-08（unit strategy-root）の (5)(6) に従い、本物の TS bundle と dispatcher の controller の tick を通す LLM 0 の試験を足した。
新しい規則・状態・fallback は足していない。LLM の run・実 LLM の pilot は起こしていない。本番に触れていない。

## 実装前 brief
1. 根本原因: この unit は不具合の修正ではなく検査。既存の試験（`goal_loop_impl_e2e_b_unmet_strategy_root_replans_via_tick`）は replan までで、
   承認済みの戦略を持つ案件の root の objective・`refs`、v2 の反証・承認・Critic、v2 の後の controller の判断を通していない（付記 (6) の表）。
2. 責務 owner: 試験だけ（`crates/task-dispatch/src/dispatcher/tests/`）。本体の code は変えない。
3. 既存の再利用先: `Pilot`（`long_horizon_pilot.rs`。一時 DB・仮想時刻・再起動・本物の TS bundle）、`Pilot::final_review`（本物の
   final review と goal_grader の check-verdict）、`StubReviewer`、`exp_b_group("unmet-a9-c08")`（grader が `not_reached` の束と判定）、
   `strategy::validate_document`（CoS の gate と同じ照合）、`strategy_critic::critic_subjects`（review が Critic の対象を導く関数）、
   `project_snapshot::build`・`attach_strategy`（決定器と同じ snapshot の組み立て）、`root_strategy_ref`。
4. 選択肢: (a) `goal_loop_impl_e2e.rs` の子 module の新 file に置き、親の helper を使う。(b) `goal_loop_impl_e2e.rs` に直接足す
   （1986 行の file がさらに伸びる）。(c) Critic 用の別の stub adapter を作る（`StubReviewer` と 40 行ほど重複）。(a) を採り、
   Critic は既存の `StubReviewer` に `critic` の欄を 1 つ足して書かせた（規約 2）。
5. 新しい状態・分岐・fallback・port: 無し（本体の code を変えていない）。試験の `StubReviewer` に `critic: Option<Value>` を足した
   （`None` の既存の呼び出しは `review.json` が前と同じ）。
6. 撤去対象: 無し。
7. 不変条件: 試験の頭の doc comment に書いた 3 件（下の「試験」）。

## 変更（commit は件名で挙げる）
- `strategy-root pivot-e2e: v1 の root の不到達 → 反証つきの v2 → Critic → 承認、次の root が起きないことの E2E`
  - `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e_strategy_pivot.rs`（新）: 試験
    `goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate` と台本の helper（文書の task、v1・v2 の文書、
    成果物の記録と gate の照合、承認の決定と人の approve、Critic つきの final review、CoS の `task.create` の監査の行）。
  - `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs`: 子 module の宣言 1 つと、`StubReviewer` の `critic` の欄。

## 試験（接頭辞 `goal_loop_strategy_root_pivot_`）
流れ（LLM 0。worker・CoS・人は台本、reviewer と Critic は stub reviewer、grader は本物の check-verdict）:
1. v1 の文書 task（案件の task、C11 の setup と同じ形）が `strategy/pivot-e2e/v1.json` を書く（gate の照合の違反 0）。人が
   `strategy-approve-v1` を approve、final review の Critic が合格して done。snapshot の `strategy` は v1（selected A = `cut-min-edges`）。
2. controller が Outcome の root を 1 本起票。root の objective に付記 (3) の段落（v1 の参照・sha256 の先頭 16 桁・A・指示の文）と
   `反証の条件（stop_when）:` の行、判断の行の `root.refs` が `[v1 の参照]`、`root_strategy_ref` が v1 と candidate A。
3. 本物の final review で root は done、grader は `not_reached`（束は reviewer run に結び付く）。
4. 既存の規則 `pc/grader-not-reached/replan` が 1 回、`context_refs` に v1 の参照と判定の参照、CoS 入力 1 件の本文に v1 の参照。
5. 台本の CoS の `task.create`（`cos_operations` の行 1 件、`parent` = root）で v2 の文書 task。v2 は A を `rejected`・
   `rejected_by: [e-a-not-reached]` にし、その `refute` の証拠が root の `goal-grader/c08/verdict.json`（sha256 つき）を参照する。B
   （`continue-pilots`）を selected。gate の照合（鎖に v1）の違反 0。人が `strategy-approve-v2` を approve、Critic が合格して done。
6. snapshot の `strategy` は v2（selected B）。
7. 48 時間（再起動 2 回）流しても controller の root は 1 本、`launch_root` は 1 件、replan・CoS 入力は 1 件、escalate 0、重複 0、
   Outcome は open。

守る不変条件と、既存の試験で検出できない理由は試験の file の頭に書いた（承認済みの戦略の版が objective・`refs`・起票の記録・replan の
参照を通して同じであること、反証と v2 の承認・Critic が DB と成果物に残り snapshot が v2 になること、v2 の後に root が起きないこと）。

### 観察: 付記 (5)(A) の 3 と違う点
付記 (5)(A) の 3 は「承認の答えや文書の task の done で tick が起きても、判定は同じ `pc/grader-not-reached/replan/waiting` に戻る」と書く。
実際は、v2 の文書（同じ strategy_id で `refute` の証拠を持つ）が done の root の subtree（root の子の文書 task）に置かれると、親の途中評価の
trigger `refute:…:v2:e-a-not-reached` が due になり、規則 6b が `pc/checkpoint/evaluate` を出した（v2 の承認の後の判断はこの 1 件だけ。
raw の `rules_after_v2_approval`）。新しい root が起きないという (5) の結論は変わらない。この harness は controller の tick だけを回すので、
評価の side run の完了とその後の `pc/checkpoint/act`（`continue`・`replan`・`escalate`）は通していない。その後も root が起きないことは
**未確認**（`validate_checkpoint_act` の行動に `launch_root` は無いので起きない見込みだが、試験では確かめていない）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `bash scripts/dev/goal-loop-impl/run-e2e.sh "$TMPDIR/pivot-raw" goal_loop_strategy_root_pivot_` → exit 0。
  `Summary 1 test run: 1 passed, 2068 skipped`、`run-e2e: 1 passed, 0 traces checked`、skip.log 無し（SKIP 0）。e2e.jsonl に 1 行
  （`unit` `pivot-e2e`、`rules` = `pc/outcome-open`・`pc/grader-not-reached/replan`・`pc/checkpoint/evaluate`、`controller_roots` 1、
  `launch_root_actions` 1、`evaluate_refute_v2_trigger` [true]、`snapshot_strategy_after_v2.selected.id` `continue-pilots`、
  `duplicates` の dup 全て 0、`llm_calls` 0、仮想時刻 55 時間）。
- `bash scripts/dev/test-affected.sh` → exit 0（対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
  nextest 4112 passed・11 skipped、script bundle の SKIP 0 件）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。

## 未解決事項
- 上の「観察」: 付記 (5)(A) の 3 の文は、v2 の文書が root の subtree に置かれる場合の `pc/checkpoint/evaluate` を書いていない。
  評価の side run の後に root が起きないことは未確認。

## 提案
- closeout で付記 (5)(A) の 3 に、v2 の文書が root の子に置かれると `refute` の trigger で `pc/checkpoint/evaluate` が先に出ることを
  書き足す（結論の「次の root は起きない」は同じ）。runbook の『pivot の再試行』の実行前の確認にも、v2 の後に root が起きないこと
  （人が後続を決める必要）を書く。
