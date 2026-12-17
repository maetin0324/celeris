---
title: objective-decision-loop objective-ledger decide-op — CoS の操作 objective.decide と冪等キーの接頭辞 objective: の拒否
tasks: [01MA0AD5A8CJNY7HST91Y91X4N]
status: done
updated: 2026-12-17
---
# objective-ledger / decide-op

完了日: 2026-12-17。[ADR 2026-12-16-objective-decision-loop](../../../adr/2026-12-16-objective-decision-loop.md) の D2 の操作 `objective.decide` と、付記 A1 の冪等キーの接頭辞の拒否を足した。

## 実装前 brief
1. 根本原因: 判断の表（store の WU）と読み取り（ledger-read の WU）はあるが、CoS が判断を書く経路が無い。また API の冪等キーは誰でも `objective:` で始まる鍵を名乗れるので、`adopt` と root の結び付きの行（付記 A1）を `bind_adopted_root_tx` 以外の経路が書けてしまう。
2. 責務 owner: `task_api::cos::ops::projects`（登録と dispatch）と、その下の新しい module `task_api::cos::ops::objectives`（本文・主体・案件の確かめ・監査の transaction）。冪等キーは `task_api::handlers::idempotency::claim`。
3. 既存の再利用先: `OperationAudit::apply_checked`（判断の行と `cos_operations` の監査を 1 transaction で書き、失敗は rejected の行にする）、`OperationAudit::by`（`cos:<thread>`）、`task_core::objective_decisions::append_tx`（欄の検証と `human_epoch` の写し）、`ADOPTED_ROOT_KEY_PREFIX`、`SqliteStore::task_project_id_tx`、`cos::cos_only`、`put_project_brief_op` の「案件 CoS は自分の案件だけ」の確かめ方。
4. 選択肢: path に案件 id を入れる（`/projects/{id}/…`）か、本文の `project_id` だけで指す（`POST /api/v1/objectives/decide`）か。計画の objective のとおり本文の `project_id` を正本にし、path に id を入れない（同じ値を 2 か所に持たない）。直接の route は置き、CoS の封筒の外からの呼び出しを 403 で断る（前例: `chat.proposal_forward`・`chat.review_report`。表の行が実在の endpoint を指す）。
5. 新しい状態・分岐・fallback・port: 状態と fallback は無し。port は操作 `objective.decide`（本文 `project_id`・`objective_key`・`kind`・`reason`・`reevaluate_when`・`refs`・`fingerprints`）と、直接の route `POST /api/v1/objectives/decide`（常に 403）。分岐は (a) thread の種類による可否（案件 CoS は自分の案件だけ、統括 CoS と定期の見直しの run（統括 CoS の裏 thread、kind `review`）は本文の案件、legacy は不可）、(b) `integrate` の `refs` の task が同じ案件にあること、(c) 冪等キーの接頭辞 `objective:` の 400。
6. 撤去対象: 無し（置き換える旧い仕組みは無い）。
7. 不変条件: 判断の行と監査は同じ transaction で、どちらかが書けなければどちらも残らない。`human_epoch`・controller の状態の行・`project_controller_decisions`・1 日の予算の量は変わらない。主体は credential から決まり、本文で名乗れない。結び付きの鍵を API の冪等キーで作れない。試験は下の表。

## 変更
- `objective-ledger decide-op repro: …（14 件が落ちる）` — API の試験だけ（本体の stub は要らない。未登録の操作として落ちる）。
- `objective-ledger decide-op fix: …` — `cos/ops/objectives.rs`（新規）、`cos/ops/projects.rs` の登録と dispatch、`cos/ops/mod.rs`・`cos/mod.rs` の route、`handlers/idempotency.rs` の接頭辞の拒否、`docs/api/v1/api.md`（77r、§3.129b、§3.4 の冪等キー、CoS 操作の一覧、改訂の行）、登録の一致を見る既存の試験 2 件（下の「範囲の外の行」）。

| 受け入れ条件 | 実装 | 試験（`crates/task-api/tests/cos_delivery_suite_b/decision_loop_objective_op.rs`） |
|---|---|---|
| 0 登録と監査の transaction | `objective.decide` → `objectives::decide` → `audit.apply_checked` の中で `append_tx` | `decision_loop_objective_op_records_the_five_kinds`、`_refuses_missing_and_bad_fields`、`_appends_a_second_decision_of_the_same_key`、`_and_its_audit_are_one_transaction`、`_general_cos_names_the_project_in_the_body`、`_review_run_decides_like_the_general_cos`、`_project_cos_decides_only_its_own_project`、`_integrate_refuses_a_task_of_another_project`、`_runs_only_inside_the_audited_envelope`、`_is_refused_in_a_discussion_run` |
| 1 human_epoch・0112・usage_on_day | `human_epoch` は `append_tx` が写すだけ。`task_api::human_epoch` を通らない | `decision_loop_objective_op_leaves_the_controller_and_its_budget_untouched`（状態の行・判断の行数・wake・task の数・`usage_on_day` が同じ。写しは 7） |
| 2 冪等キーの接頭辞 | `idempotency::claim` が `objective:` を 400 | `decision_loop_objective_op_idempotency_keys_cannot_claim_a_binding`（`POST /tasks`・`/retry` の人の token は 400、CoS の `task.create`・`task.retry` の本文の鍵は今までどおり 400、`task_idempotency_keys` の行は増えない） |
| 3 API の retry の後継 | 変更なし（store の `adopted_lineage` が数える） | `decision_loop_budget_retry_api_counts_the_successor_of_a_cos_retry`（CoS の token で `/cos/operations` の `task.retry`）、`decision_loop_budget_retry_api_counts_the_successor_of_a_person_retry`（人の token の直接の retry）。どちらも後継が集合に入り、試行数 2・枠 1、`self_improvement_within` が上限 2 で `Attempts`、枠 1 で `Concurrent` |
| 4 範囲 | `goal_guard.rs`・`config/skills`・`ProjectAction` は変えていない | 範囲の check（下） |

- 断る code: 欄の誤り（必須欄の欠け・空白・形・未知の `kind`・本文の `decided_by`・`human_epoch`・無い案件・他の案件の task・`hold` の再評価条件の欠け・`close` の `refs` の欠け）は 422 `validation`、他の案件の案件 CoS は 403 `objective_decision_forbidden`、話し合いの run は 403 `discussion_mode_forbidden`、直接の呼び出しは 403 `cos_credential_required`（CoS run は 422 `cos_audit_context_required`）。断った要求は rejected の監査だけが残る。
- 「書き込みの失敗で監査も残らない」の意味: 判断の行が書けなければ applied の監査の行・event は残らず、断った記録（rejected の行）だけが残る（`cos_operation_apply` の既存の規則）。監査の行が書けなければ判断の行も残らない。どちらも trigger で書き込みを止めて確かめた。

## repro と fix の出力
command: `cargo nextest run -p task-api --no-fail-fast --test cos_delivery_suite_b -E 'test(decision_loop_objective_op_) | test(decision_loop_budget_retry_api_)'`
- repro の commit: exit 100、`14 tests run: 0 passed, 14 failed`。落ち方は 422 `cos_operation_not_allowed`（`POST /api/v1/objectives/decide is not a registered CoS operation`）と、直接の呼び出しの 404。
- fix の commit: exit 0（`--lib --test cos_delivery_suite_b --test task_idempotency` を合わせて `179 tests run: 179 passed, 2 skipped`）。
- repro は未登録の操作として一様に落ちるので、fix の code から仕組みを外して、対応する試験だけが落ちることも確かめた（確かめた後に戻した）。3 つを同時に外して `14 tests run: 11 passed, 3 failed`。

| 外したもの | 落ちた試験 |
|---|---|
| `claim` の接頭辞 `objective:` の拒否 | `decision_loop_objective_op_idempotency_keys_cannot_claim_a_binding` |
| `integrate` の `refs` の案件の確かめ | `decision_loop_objective_op_integrate_refuses_a_task_of_another_project` |
| 案件 CoS の案件の確かめ | `decision_loop_objective_op_project_cos_decides_only_its_own_project` |

## 範囲の外の行（登録の一致を見る既存の試験）
- `cos_operator_skill_table_matches_allowed`（`cos/operations.rs`）は `config/skills/cos-operator/operations.md` の表と `ALLOWED` の一致を見る。`config/skills` はこの WU で変えない（skills-v15 の範囲）ので、表に行の無い登録済みの操作を `AWAITING_SKILL_VERSION = ["objective.decide"]` に書き、残りの一致を今までどおり確かめる。skills-v15 が表に行を足すと `awaiting` と表の両方に現れて試験が落ちるので、その unit がこの欄を消す（撤去の条件と責任者）。
- `cos_ops_registry_matches_adr_domain_assignment_and_exclusions`（`cos/ops/tests.rs`）は ADR 2026-10-09-cos-operations-all-mutations の表から領域の割り当てを読む。この ADR はこの WU の範囲の外なので、領域を決めた ADR 2026-12-16 D2 の文（`` `task_api::cos::ops::projects`（操作 `objective.decide` ``）を `ASSIGNED_BY_LATER_ADR` から読んで確かめる。表に行を足すと重複の assert が落ちるので、割り当ては常に 1 か所。
- `config/skills/cos-operator/operations.md` の行が無い間、CoS の skill はこの操作を知らない。facts の WU が完了のまとめの指示文に `objective.decide` を書く。CoS が本文の形を読む場所は skills-v15 が足すまで `docs/api/v1/api.md` §3.129b だけ。
- API の型の生成物（`web/api/generated/`・`docs/api/v1/api-v1.schema.json`）は変えていない。`request.body` は JSON のまま受ける（`chat.review_report` 以外の操作と同じ）ので、schema の root に型は足していない。

## 証拠（fix の commit で実行。その後に変えたのはこの記録だけ。基準は `$CELERIS_WU_BASE`）
- `bash scripts/dev/test-affected.sh` → exit 0（`6673 tests run: 6673 passed (13 slow), 32 skipped`、web の tsc と unit 試験 `777 passed`）。repo health は `verdict=pass`、`fail_grade=0 new=2 worsened=0`（`size.responsibility-growth`・`deps.cycle` は pass）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `sh "$CELERIS_WU_SCOPE_PATHS"` → `crates/task-api/src/cos/{mod.rs,operations.rs,ops/mod.rs,ops/objectives.rs,ops/projects.rs,ops/tests.rs}`、`crates/task-api/src/handlers/idempotency.rs`、`crates/task-api/tests/cos_delivery_suite_b/{decision_loop_objective_op.rs,main.rs}`、`docs/api/v1/api.md`、この記録。範囲の check の正規表現に当たらない path は無い（`goal_guard.rs`・`config/skills`・`ProjectAction`・`crates/task-core` は変えていない）。

## 本番への移行
- migration・config の変更は無い。昇格の後、CoS が `objective.decide` を使えるのは skill の表に行が入ってから（skills-v15 と policy 15 の切替。ADR D6・D8）。

## 未解決事項
- ADR 2026-10-09-cos-operations-all-mutations の表と `config/skills/cos-operator/operations.md` に `objective.decide` の行が無い（上の「範囲の外の行」）。skills-v15 が skill の行を足し、`AWAITING_SKILL_VERSION` を消す。ADR の表の行は、足すなら `ASSIGNED_BY_LATER_ADR` の行を同じ commit で消す。
- 統括 CoS の `instructed_by`（人の発言の引用）付きの `objective.decide` は、対象が path に無いので「案件の件は案件 CoS に取り次ぐ」の確かめ（`instructions::target_project`）に掛からない。判断の記録は `instructed_by` を要らないので、今の経路では使われない。
- `integrate` の `refs` で task id の形の文字列は全て task として確かめる。同じ形の別の id（判断の id など）を `integrate` の `refs` に入れると 422 になる。

## 提案
なし
