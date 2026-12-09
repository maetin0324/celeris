---
title: strategy-root / adr — ADR の付記: 承認済みの戦略を Outcome の root に渡す形と反証の後の経路
tasks: [01M9BP6YRRS6FHTWB8N9HSKEFA]
status: blocked
updated: 2026-12-08
---
# strategy-root / adr（WU）

基準は `$CELERIS_WU_BASE`。code は書いていない。LLM の run・実 LLM の pilot は起こしていない。本番に触れていない。

## 結論
- [ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の末尾に節
  『## 付記 2026-12-08（unit strategy-root: 承認済みの戦略を Outcome の root に渡す）』を足し、(1) snapshot の欄 `strategy` の形と導出の置き場、
  (2) `RootSpec.refs` と `validate_launch` の規則、(3) objective に足す文の正確な形、(4) `LaunchRootMeta.strategy` と checkpoints の strategy root の判定と
  それで controller の root に掛かる既存の規則、(5) 反証の後に次の root を誰が起こすか、(6) 試験の接頭辞と既存の試験で検出できない理由、を書いた。
- (5) の結論: **既存の規則では、承認済みの v2 を持つ次の root は起きない。** 目的の指示どおり新しい規則は足さず、下の『提案』に書き、
  result.json で `plan_issue`（replan）を申告した。
  - root が done・合格で grader 未達（経路 A）: TS 規則 9a の cp の枝は `pc/grader-not-reached/replan` の後 `pc/grader-not-reached/replan/waiting` で
    「同じ root の新しい判定」か「Outcome を名指す新しい root」だけを待つ。CoS は親の無い `task.create` を `project_controller_owns_launch` で断られる
    （`instructed_by` の人の引用があるときだけ通る）。`project_resume.rs` もこの待ちを解かない。
  - root が review 不合格で failed（経路 B。C11 は Outcome の `checks` の `measure` が落ちるのでこちら）: TS 規則 9b の `classifyFailure` が
    `worker_bug` を返し、CoS に聞かずに直ちに次の試行を起票する。その snapshot の戦略はまだ v1 なので同じ候補を指し、試行の上限（既定 2）で
    `pc/attempts-exhausted` に至る。v2 の承認の後に root を起票する規則は無い。
  - 実行中の checkpoint の pivot（経路 C）: v2 は作れるが走っている root は v1 のまま終わり、終わった後は A か B になる。

## 読んだ code（path）
- `control-ts/src/domains/project_controller.ts`（`POLICY`・`classifyFailure`・`parseInput`・`parseRoot`・`decide` の規則 1c〜10、`launch_root` の objective）、
  `control-ts/src/domains/project_controller.test.ts`（`goal_loop_` の試験、`cp`・`STRATEGY_REF`）
- `crates/task-core/src/project_proposal.rs`（`ProjectSnapshot`・`SnapshotCheckpoint`・`SnapshotRoot`・`RootSpec`・`validate_launch`・`validate_checkpoint_act`・
  `SnapshotLimits` の既定・`ROOT_OBJECTIVE_MAX`・`SIGNALS_MAX`）、`crates/task-core/src/project_proposal_fixture.rs`
- `crates/task-core/src/strategy/mod.rs`（`StrategyDocument`・`Candidate` の `selected`・`state`・`stop_when`・`reevaluate_when`、`approval_decision_key`・
  `approval_question`・`human_approval`・`approval_subject`）、`crates/task-core/src/strategy_ref.rs`、`crates/task-core/src/strategy_reads.rs`
- `crates/task-core/src/parent_checkpoint.rs`（`TriggerKind`・`triggers`・`STALL_K`・`stall`・`allowed_actions`・`children_per_checkpoint` の既定）
- `crates/task-core/src/project_wake.rs`（`ProjectWakeKind`）、`crates/task-core/src/execution.rs`（`plan_issue`）
- `crates/task-ops/src/project_overview.rs`（`Series`・`strategy_series`・`o2_approved`・`o3_to_o6`・決定と scope の読み）
- `crates/task-ops/src/project_snapshot.rs`（`LaunchRootMeta`・`build`・`checkpoints`・`launch_root_spec`・`launch_root_claim`・`artifact_bytes`・root の
  `failure_class`）、`crates/task-ops/src/add.rs`（`NewTaskSpec`・親の検査）
- `crates/task-dispatch/src/dispatcher/project_decider_ts.rs`（`script_for`・checkpoints の呼び出し・`LaunchRoot` の効果・`cos_input_text`）、
  `crates/task-dispatch/src/dispatcher/project_resume.rs`、`crates/task-dispatch/src/review/goal_grader.rs`（`for_task`）、
  `crates/task-dispatch/src/review/parent_evaluation.rs`、`crates/task-dispatch/src/run_settlement/work_unit.rs`（`plan_issue`）、
  `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs`（`make_strategy_root`、e2e-b）
- `crates/task-api/src/cos/goal_guard.rs`（`project_controller_owns_launch`）、`crates/task-api/src/cos/strategy_gate.rs`（X(v) の照会）
- `config/skills/cos-operator/strategy-review.md`（手順 1〜6、checkpoint の replan を受けたときの手順 1〜7）
- `scripts/dev/long-horizon-pilot/stub_harness.py`（`write_strategy_v1`、実行の run が oracle の手を当てる所）、`scripts/dev/long-horizon-pilot/driver.py`
  （`setup_strategy_v1`）、`tests/fixtures/long-horizon/public/C11/case.json`・`strategy-v1.json`
- ADR: 2026-11-22-parent-checkpoint-evaluator（D1.1・D1.2・D5.2・D5.4・D6）、2026-12-06-goal-loop-controller-holder（D3〜D6）、2026-11-27-r1-stall-shadow、
  2026-11-21-strategy-evidence-contract、`docs/architecture-map.md` の該当の行

## 検査（提出時の HEAD で実行）
- `sh scripts/dev/check-doc-links.sh agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md agent-docs/progress/2026-12-07-goal-loop-real-llm/strategy-root/adr.md`
- `sh scripts/dev/check-adr-numbers.sh`
- `sh scripts/dev/progress-index.sh --check`
- `sh "$CELERIS_WU_SCOPE_PATHS"`（範囲の確認）

## 証拠（提出時の HEAD で実行）
- `sh scripts/dev/check-doc-links.sh <ADR> <この記録>`: exit 0、`check-doc-links: ok`。
- `sh scripts/dev/check-adr-numbers.sh`: exit 0、`check-adr-numbers: ok (493 files)`。
- `sh scripts/dev/progress-index.sh --check`: exit 0、`progress-index --check: ok`。
- `sh "$CELERIS_WU_SCOPE_PATHS"`: 変更 path は ADR とこの記録の 2 件だけ（範囲外なし）。
- cargo・control-ts の試験は走らせていない（code の変更なし。`bash scripts/dev/test-affected.sh --list` の対象は文書だけ）。

## 未解決
- (5) の結論により、unit pivot-e2e（台本の pivot: v1 の root → 不到達 → CoS の v2 → Critic → 承認 → v2 の root）は、既存の規則では「v2 の root」まで
  届かない。計画の見直しが要る（下の提案）。
- `SnapshotStrategy` の系列が 2 つ以上あるときの選び方（承認の `answered_at` が最新の 1 件）は、今の案件（goal-loop・C11）では 1 系列なので実際には効かない。
- stub の C11 new で root の objective を読む検査は、試行の DB か API から root の objective を取る形を unit stub-c11 が決める（stub の worker は objective を読まない）。

## 提案
- 計画の見直し（replan。result.json の `plan_issue` と同じ内容）: 反証の後に v2 の root を起こす規則が無い。候補は次の 2 つで、どちらも controller の規則の追加
  （目的の「新しい状態・表・fallback を足さない」の範囲の外。planner と人の判断が要る）。
  1. TS 規則 9a の cp の枝: `pc/grader-not-reached/replan` の後、`snapshot.strategy` の版が root の起票時の版（`LaunchRootMeta.strategy` の `name`）より新しく
     `selected` が別の候補なら、試行の上限の内で次の試行 `outcome:<o>:<n+1>` を起票する（規則 `pc/grader-not-reached/pivot`）。Rust は (2) の `refs` の一致で
     同じ版を確かめる。新しい状態・表は要らない（snapshot の導出の欄と判断の行だけ）。
  2. TS 規則 9b: 戦略の参照を持つ root が `review_failed`・`worker_bug` で終わったとき、同じ版のまま直ちに再試行せず、1 と同じく CoS に次の版を頼み
     （`replan` `grader_not_reached` と同じ CoS 入力）、新しい版の承認の後に次の試行を起票する。C11 のように決定的 check が落ちる形の pivot はこれが無いと
     v1 の再試行で上限に達する。
  どちらも採らないなら、pivot の E2E は「人が `instructed_by` で CoS に v2 の root を起票させる」経路（既存）で通すことになり、
  実 LLM の pivot の再試行（runbook の節『pivot の再試行』）も人の chat の指示を 1 回含む。
- `root_strategy_ref`（(4)）は overview の O9（現在の実験と Task）にも使えるが、O9 の意味（実験の task）が違うのでこの task では触れない。
