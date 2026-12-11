---
title: fix-create — 案件の CoS の task.create を needs_project・unroutable の 422 で書いた run に返す
tasks: [01M9GYPX19NPZQDVTP1KNT8RF6]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# fix-create（WU、pivot-fix3）

結論: ADR [2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の付記 2026-12-10（pivot-fix3）D2 を実装した。
案件の thread（kind `project`）の CoS が `/cos/operations` で送る `task.create` は、(i) body に `parent` も `project_id` も無ければ
422 `project_cos_task_needs_project`、(ii) 組み立てた task が dispatcher と同じ matching で振り分け不能なら 422 `project_cos_task_unroutable`
で返り、task は作られず `rejected` の監査が残る。(i) を先に判定する。人の `POST /tasks`・統括 CoS・integrate の起票は変えていない。
repro-api の `strategy_next_create_` 4 件が通る。LLM 0、本番に触れていない。

## 実装前 brief

1. 根本原因: task-api の task 作成の CoS の経路（`create_task_linked_op`）は、案件の thread の CoS が案件の外の task（parent も project_id も無い）や
   組織の誰も受けられない genre の task を作っても受け付けた。欠けは作成の後に dispatcher の matching で unroutable の質問（人への質問）として出て、
   書いた CoS には返らなかった（試行 2〈seed 2〉の v2 の文書 task）。
2. 責務 owner: `crates/task-api/src/handlers/tasks.rs` の `create_task_linked_op` の CoS の検査の並び（`repository_required` の 2 か所の隣）と、
   案件の thread の判定・拒否の code を持つ `crates/task-api/src/cos/goal_guard.rs`。
3. 既存の再利用先: 拒否と監査は既存の `reject`（`audit.reject`、`rejected` の監査）。振り分けの判断は `task_ops::matching::assign`
   （dispatcher と同じ純粋関数 `decide` を store の組織で呼ぶ。複製しない）。thread の種類の読み方は `goal_guard::autonomous_project` と同じ
   `chat_thread_get` で、新しい `project_of_thread` に寄せて両方が使う。試験は repro-api の `strategy_next_create_`。
4. 選択肢: (a) 422 で書いた run に返す（採用。ADR 付記 D2 の決定）。(b) root の案件・repo・genre を補う案は採らない（ADR の理由: matching の結果が
   変わらない、書いた値を黙って捨てる、承認の無い既定値）。置き場は goal_guard の `check`（`instructed_by` があると通らない）ではなく
   `create_task_linked_op`（`instructed_by` があっても外れない。`repository_required` と同じ扱い）。
5. 新しい状態・分岐・fallback・port: 新しい状態・fallback・port は無し。分岐は `create_task_linked_op` に 2 つ（(i)・(ii)。案件の thread の
   CoS の `task.create` だけ）。拒否の code の定数 2 つ（`goal_guard.rs` の `PROJECT_CONTROLLER_OWNS_LAUNCH` の隣）。
6. 撤去対象: 無し（置き換える旧い経路は無い。`autonomous_project` の thread の読み出しは `project_of_thread` に寄せた）。
7. 不変条件: 案件の thread の CoS は案件の外の task と振り分け不能な task を作らない。断った操作は `rejected` の監査が残る（cos-audit-same-tx）。
   人の起票と統括 CoS は変わらない。試験は `strategy_next_create_`（4 件。(d) が人と統括 CoS）と既存の task-api の試験。

## 変えたもの

- `crates/task-api/src/cos/goal_guard.rs`: code の定数 `PROJECT_COS_TASK_NEEDS_PROJECT`・`PROJECT_COS_TASK_UNROUTABLE`（既存の 422 の code
  `PROJECT_CONTROLLER_OWNS_LAUNCH` の隣）。`project_of_thread`（kind `project` の thread なら案件 id。`autonomous_project` もこれを使う）、
  `project_cos_needs_project`（detail は `"parent":"<root of this project>"` と thread の案件の `"project_id":"<id>"` を書き、新しい
  `idempotency_key` で送り直すよう求める）、`project_cos_unroutable`（`task_ops::matching::assign` を引き、`Unroutable { question }` なら
  detail に質問の文そのものと「`genre`（と genre を決める `role`）を外して送り直す」を書く。`Assigned`・`NotApplicable` なら `None`。担当は書かない）。
  module の doc comment に D2 の 2 つを足した。
- `crates/task-api/src/handlers/tasks.rs` の `create_task_linked_op`: `action == "task.create"` かつ audit のある操作だけ thread の案件を引く。
  (i) は `idempotency_key` の検査の後、repo だけの `repository_required` の前。(ii) は `build_task_with_roles` と `missing_repository_reason` の後。
  どちらも既存の `reject` で返す。handlers → cos の依存は既存（`OperationAudit`）で、repo health の `deps.cycle` の単位（第 1 要素）の新しい組は無い。
- `docs/ops/project-controller.md`（案件 CoS の 422 の一覧）と `docs/api/v1/api.md` §3.4（CoS 経由の作成の 422）に 2 つの code を書いた。
  `config/skills/` の表は leaf fix-skill が直す。

## 直した既存の試験と理由

次の 6 件は、案件の thread の CoS（`common::cos_ops::cos_bearer` と `common::project_cos_thread` はどちらも案件の thread を作る）から
parent も project_id も無い `task.create` を送っていた。D2(i) でこの形は 422 になる。どの試験も守る対象は task の形ではない（envelope・冪等・
thread の範囲・添付の pin・unblocks の結び）ので、body に thread の案件の `project_id` を足して正しい形にした。期待値は変えていない。

| 試験 | 守る不変条件（変えない） | 直し |
|---|---|---|
| `cos_operations_domains::cos_chat_ops_domain_task_create`（cos_delivery_suite） | 直の呼び出しは 422、envelope は applied | `run_domain_in`（呼び出し側が作った credential で同じ検査）で thread の案件を body に書く |
| `cos_chat_ops_api_idempotency_same_hash_same_operation_different_hash_409` | 同じ hash は同じ操作、違う body は 409 | 3 つの body に `project_id` |
| `cos_chat_ops_api_task_create_writes_domain_audit_and_card_together` | task・監査・card が一緒に書かれる、domain の失敗は何も残さない | 成功と `no objective` の body に `project_id`（後者は D2(i) ではなく `validation` で落ちることを見続ける） |
| `cos_chat_ops_api_get_operation_is_scoped_to_the_thread` | 操作の GET は thread の範囲 | body に `project_id` |
| `cos_live_fix_d1_cos_task_create_pins_and_audits` | 添付の pin と他の thread の添付の拒否 | body に `project_id` |
| `unblocks::unblocks_cos_task_create_writes_the_link_in_the_audited_transaction`（unmapped_suite_b） | unblocks の結びが監査の transaction で書かれる | body に `project_id` |

試験の helper: `common::thread_project`（thread の案件 id。`common/mod.rs`）と `common::cos_ops::run_domain_in`（`run_domain` の検査を、
呼び出し側が `cos_bearer` で作った credential で走らせる）を足し、`run_domain_inner` は credential を受け取る形にした（他の呼び出しは
今どおり `cos_bearer(env, key)` を渡す）。`strategy_next.rs` は変えていない（兄弟の reroute・skill を含む）。

## 実行した command（提出時の HEAD で実行）

1. `cargo nextest run -p task-api --test strategy_next --no-fail-fast -E 'test(/^strategy_next_create_/)'`: exit 0。`4 tests run: 4 passed, 5 skipped`
   （直す前は repro-api の記録のとおり 2 件が 200 で落ちた）。
2. `cargo nextest run -p task-api -E 'not test(/strategy_next_(reroute|skill)_/)'`（unit の check）: exit 0。`1052 tests run: 1052 passed, 11 skipped`。
   code を直した後、既存の試験を直す前の同じ command（`--no-fail-fast`）は `1052 tests run: 1046 passed, 6 failed`（上の表の 6 件）。
3. `cargo nextest run -p task-dispatch -E 'test(/long_horizon_bench|goal_loop_impl_e2e_strategy_pivot/)'`（unit の check、control-ts の node_modules あり）:
   exit 0。`50 tests run: 50 passed, 2036 skipped`。
4. `cargo clippy --workspace -- -D warnings`: exit 0。`cargo clippy -p task-api --test cos_operations --test cos_live_fix_d1 --test cos_delivery_suite
   --test unmapped_suite_b --test strategy_next -- -D warnings`: exit 0。
5. `cargo fmt --all -- --check`: exit 0（初回は `cos_ops.rs` の改行で差分。`cargo fmt --all` で直した）。
6. `bash scripts/dev/test-affected.sh`: exit 100。対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker と
   web の typecheck+unit。`6519 tests run: 6515 passed (9 slow), 4 failed, 33 skipped`。落ちた 4 件は兄弟の再現の試験だけ:
   `strategy_next_reroute_edit_after_org_gains_receiver_returns_to_ready`・`strategy_next_reroute_edit_without_receiver_stays_blocked`（leaf fix-reroute が直す）、
   `strategy_next_skill_next_version_section_does_not_wait_for_the_failure_item`・`strategy_next_skill_refusal_table_has_the_two_create_codes`（leaf fix-skill が直す）。
   web: `tsc -b` 通過、vitest `Test Files 108 passed`・`Tests 777 passed`、`node --test` `pass 110`・`fail 0`。
7. `sh scripts/dev/progress-index.sh --check`: exit 0（`progress-index --check: ok`）。`bash scripts/dev/check-doc-links.sh`: exit 0（`check-doc-links: ok`）。
   `python3 scripts/dev/check-human-text.py`: exit 0（`11 files, 217 literals, 0 findings`）。
8. 範囲の確認 `sh "$CELERIS_WU_SCOPE_PATHS"`: 変えた path は `crates/task-api/src/cos/goal_guard.rs`・`crates/task-api/src/handlers/tasks.rs`・
   `crates/task-api/tests/`（上の 6 件と common の helper）・`docs/api/v1/api.md`・`docs/ops/project-controller.md`・この記録。

## 本番への影響

- release の昇格の後、案件の thread の CoS が parent も project_id も無い task や、組織に受け手の無い genre の task を起票すると 422 が返る
  （今は作られて、案件の外の task か unroutable の質問になる）。CoS は detail を読んで body を直し、`idempotency_key` を変えて送り直す
  （skill の表は leaf fix-skill が書く）。DB・config・migration の変更は無い。人の確認の手順は記録 pivot-fix3.md の『本番への移行』に closeout が書く。

## 未解決事項

- 無し（兄弟の再現の試験は同じ段の fix-reroute・fix-skill が通し、integrate-fix で取り込む）。

## 提案

- 無し。
