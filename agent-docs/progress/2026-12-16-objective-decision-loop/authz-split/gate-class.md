---
title: objective-decision-loop authz-split gate-class — root の起票を LaunchRoot に分類し、門の対象の案件を操作の対象から決める（I13 の改め）
tasks: [01MA1MGQ1M6TGT5QAWZME23Z2D]
status: running
updated: 2026-12-17
---
# authz-split / gate-class: root の起票・accept を LaunchRoot に分類し、対象の案件で門を決める

完了日: 未完了（attempt 1 は yield で区切った。続きは checkpoint の `remaining`）。基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: `goal_guard::authority_gate` は `autonomous_project`（案件 thread かつ controller が `off` でない案件）でしか門に入らず、
   `action_class_of` に root の起票（`task.create`）・`task.accept` が無い。統括 CoS の thread・状態行の無い案件・`off` の案件の CoS は、
   許可も人の発言の引用も無しに root を起こせた。
2. 責務 owner: `task_api::cos::goal_guard`（`action_class_of`・`target_project`・`authority_gate`）。
3. 再利用: `ActionClass::LaunchRoot`、`authority_use`・`authority_audit_record`・`settle`、`instructed_message` の確かめ。
4. 選択肢: (a) `check` に root の起票の別の検査を足す（4 か所目の判定になり D4 に反する）、(b) `action_class_of` に足して既存の
   `authority_gate` に任せる（採用。D4 のとおり分類の正本を 1 か所に保つ）。body は `action_class_of(action, body)` の引数で渡す。
5. 新しい状態・分岐・fallback・port: 無し。拒否の code `root_launch_requires_human` を 1 つ足した（`launch_root` は取り消せる操作なので、
   従来 `class_refusal` が落としていた `irreversible_requires_human` は意味が合わない）。
6. 撤去: `goal_guard::autonomous_project`、ADR 2026-11-04-project-controller の I13 の「従来の gate のまま」の扱い（付記で改めた）、
   旧 I13 を確かめていた試験 `project_cos_irreversible_gate_only_in_autonomy`・`authority_ledger_off_project_is_unchanged`（新しい契約の
   試験 `project_cos_irreversible_gate_regardless_of_mode`・`authority_ledger_off_project_is_gated_too` に置き換えた）。
7. 不変条件: 拒否は認証済み token の主体で決まる（CoS は断られ、人の token は同じ本文で通る）。受信箱の答えは grant にならない。
   検査の順（EXCLUDED → human_only → goal_guard::check → authority_gate → 実行）は変えない（operations.rs は引数 `&req.request.body` を足しただけ）。

## commit（件名）

- `gate-class repro: root の起票・accept が統括 thread・状態行なし・off の案件でも門を通ることを確かめる decision_loop_authz_ の試験（直す前の code で 5 件とも落ちる）`
- `gate-class fix（途中）: action_class_of に root の起票と accept を LaunchRoot で足し、autonomous_project を target_project に替える`
- `gate-class fix（途中 2）: 案件の取り消しの契約の試験 2 件に対象の案件の試験用の許可を置く`
- `gate-class fix（途中 3）: 門の対象の案件に合わせて契約の試験の fixture に許可を置き、create_operation の本体の行を増やさない`
- `gate-class fix（途中 4）: ops_r1_measure の CoS の起票に試験用の launch_root の許可を置く`

## repro（直す前の code、提出時の HEAD の repro commit で実行）

`cargo nextest run -p task-api --test decision_loop_authz_target` → exit 100、5 tests run: 0 passed, 5 failed:
`decision_loop_authz_general_thread_root_launch_is_gated`（200 ≠ 422）、`decision_loop_authz_project_without_state_or_off_is_gated`（200 ≠ 422）、
`decision_loop_authz_launch_grant_passes_and_is_consumed`（consumed 0 ≠ 1）、`decision_loop_authz_human_token_passes_the_same_body`（200 ≠ 422）、
`decision_loop_authz_recommended_answer_is_not_delegation`（200 ≠ 422）。

## fix の後（attempt 1 の終わりの作業ツリーで実行）

- `cargo nextest run -p task-api --test decision_loop_authz_target --test project_cos_guard` → exit 0、14 passed
  （`decision_loop_authz_general_thread_without_target_stays_outside` を足して 6 件）。
- `cargo nextest run -p task-api --no-fail-fast` → 1076 run、1069 passed、7 failed。その後、案件の取り消しの 2 件に destructive の
  試験用の許可を置き、`cargo nextest run -p task-api --test cos_delivery_suite` → exit 0、50 passed。task-api の残りは 5 件（下の「残り」）。

## 既存の試験の直し方

- 門そのものを見ない試験の CoS の fixture（`common::cos_ops::cos_bearer`・`discussion_mode`・`decision_loop_objective_op`・`cos_live_fix_d1`・
  `unblocks`・`strategy_review_*`・`parent_checkpoint_pivot_chain`・`repository_required`・`project_wake_human`・`strategy_gate` の単体試験）に、
  試験用の許可 `common::grant_test_authority`（根拠は store の規則で読める `project.controller_put:<project>:test-fixture`）を足した。
  assert は消していない。`project_wake_human` は不可逆の拒否を確かめるので `launch_root` だけを置いた。

## attempt 2 の結果（提出時の HEAD で実行）

- 前回の check の不合格の原因: (1) task-api の試験 5 件は、task の操作が task の案件で判定されるのに fixture の task が案件を持たなかった。
  `common::cos_ops::adopt_task_into_project`（task を thread の案件の task にする。案件の path はその案件に許可を置く）を
  `run_domain`・`run_external`・`expect_refused` と 2 つの契約の試験に足した。`grant_test_authority` は `INSERT OR IGNORE` にした。
  (2) repo-health の `size.responsibility-growth`（`create_operation`）は、operations.rs の comment を 2 行から 1 行にして本体の行の純増を 0 にした。
  (3) 範囲の check の `exec failed (os error 2)` は spawn の失敗で、同じ command を手元で流すと out of scope は空（exit 0）。
- `cargo nextest run -p task-api --no-fail-fast` → 1076 run、1076 passed。
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base $CELERIS_WU_BASE --head HEAD --policy-version 1` → verdict=pass、new=0。
- `bash scripts/dev/test-affected.sh` → 6685 run、6684 passed、1 failed（`celeris::ops_r1_measure ops_r1_measure_cos_path_with_stub_harness`。
  CoS の stub の root 起票が `root_launch_requires_human`）。試験用の `launch_root` の許可を案件に置いて直し、
  `cargo nextest run -p celeris ops_r1_measure` → 1 passed。test-affected の全体は直した後に流し直していない（未確認）。
- `cargo clippy -p task-api -p celeris --all-targets -- -D warnings`・`cargo fmt --all -- --check` → exit 0。workspace 全体の clippy は未実行
  （main の取り込み前の branch では base の既存の指摘で落ちる）。

## 未解決事項

- 案件の無い task への操作を案件の thread の CoS が行うと、対象の案件は thread の案件（D4 の「どれも無ければ thread の案件」）になり、
  task の範囲がその案件に属さないので `unknown_scope` で常に断られる（人の発言の引用だけで通る）。D4 の文のとおりで fail closed だが、
  旧 I13 では `off` の案件の CoS は門の外だった。
- gate-adopt が `check` に adopt の `basis` を要るようにすると、`decision_loop_authz_launch_grant_passes_and_is_consumed` の通る例と
  試験用の許可で通していた fixture の root の起票に `basis` が要る（統合で調整する）。
- `config/skills/cos-operator/project-controller.md` と `docs/ops/project-controller.md` に旧 I13（`off` の案件は従来の gate）の説明が残る。
  config/skills は範囲外（触らない）。docs は close の unit で直す。

## 提案

なし
