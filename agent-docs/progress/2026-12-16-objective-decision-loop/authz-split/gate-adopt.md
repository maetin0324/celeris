---
title: objective-decision-loop authz-split gate-adopt — CoS の root 起票・accept・retry に adopt の判断と project_budget の述語を要る
tasks: [01MA1MGQ1M6TGT5QAWZME23Z2D]
status: done
updated: 2026-12-17
---
# authz-split / gate-adopt: CoS の root の起票・accept・retry に adopt の basis と累計の上限を要る

完了日: 2026-12-17。基準は `$CELERIS_WU_BASE`（gate-class の統合の後）。ADR 2026-12-16-objective-decision-loop の D4 の前半・付記 A1・A9。

## 実装前 brief

1. 根本原因: gate-class の後も、`instructed_by` の無い CoS の root の起票・下書きの開始は authority ledger の `launch_root` の許可だけで
   通り、採否（目的の `adopt` の判断）と累計の上限（D3 の述語）を見ていなかった。`adopt` から起こした root は結び付きの行
   （付記 A1）を書かれず、`adopted_lineage` の集合に入らないので、累計が数えられなかった。CoS の retry で `adopt` 由来の root を
   替えても上限を見なかった（付記 A9）。
2. 責務 owner: `task_api::cos::goal_guard::check`（門の 1 か所）。結び付きは CoS の `task.create` の起票の transaction
   （`handlers::tasks::create_task_adopted_op`）。
3. 再利用: 述語 `task_ops::project_budget::self_improvement_within`（数えない。呼ぶだけ）、判断の記録の読み口
   `task_core::objective_decisions::list_for_project`、結び付き `bind_adopted_root_tx`、`basis` の形 `DelegatedBasis` と既存の
   `BasisRefKind::Decision`（判断の id。検証は自由形式で意味が合うので種類を足さず、docs/api/v1 と web の生成物は変えない）、
   409 の `idempotency::taken`。
4. 選択肢: (a) authority_gate の中で予算を見る（許可の軸と採否の軸が混ざる）、(b) 新しい門を足す（4 か所目、D4 に反する）、
   (c) `check` の `task.create` の分岐を延ばし、`task.accept`・`task.retry` の分岐を足す（採用。D4 の文のとおり）。
5. 新しい状態・分岐・fallback・port: `DispatchEnv` に `budget_rates`（usage と同じ単価）と `adopted`（`check` が通した判断の id）。
   拒否の code 2 つ（`root_launch_needs_adopt`・`self_improvement_budget_exceeded`）。fallback・切替 flag は無し。
   `task_ops::objective_ledger::adopted_lineage_contains`（読むだけ。task-core は crate の外に読みの接続を公開しないので
   `write_tx` の中で読む）。
6. 撤去: 無し（`check` の旧い `task.create` の分岐は同じ関数の中で置き換えた）。
7. 不変条件: 採否（adopt + Within）と実行認可（launch_root の許可か `instructed_by`）はどちらも要る。累計は root を retry で替えても、
   別の adopt で新しい root を起こしても戻らない。拒否は token の主体で決まり、人の token の起票と retry は通る。
   `PROJECT_CONTROLLER_OWNS_LAUNCH` はそのまま。検査の順（EXCLUDED → human_only → check → strategy → authority_gate → 実行）は
   変えない。試験 `decision_loop_authz_adopt`（5 件）。

## 実装

- `goal_guard::check(store, env, matched, req) -> Result<Option<String>, ApiProblem>`: `instructed_by` の無い要求で、
  - `task.create`（`parent` なし、`project_id` あり）: controller が `enabled` なら従来どおり 422 `project_controller_owns_launch`。
    そうでなければ `launch_adopted`。通れば判断の id を返し、`create_operation` が `env.adopted` に置く。
  - `task.accept`（案件の task）: `launch_adopted`（結び付きは書かない。付記 A1 のとおり書き手は `task.create` だけ）。
  - `task.retry`: task が案件の root で `adopted_lineage` に入るときだけ `launch_adopted`（付記 A9）。集合の外は門の外。
  - `launch_adopted`: `basis.refs` の `kind = decision` の id のうち、対象の案件の `kind = adopt` の判断がちょうど 1 つ（無い・他の案件・
    adopt でない・2 つ以上は 422 `root_launch_needs_adopt`）。その後 `self_improvement_within(store, [project_controller.budget], project,
    now, [budget_rates])` が `Exceeded(cap)` なら 422 `self_improvement_budget_exceeded`（detail に `cap_unset`・`attempts` などを書く）。
- `create_task_adopted_op(…, adopted)`（`create_task_linked_op` の本体を移し、`create_task_linked_op` は引数を変えずに `adopted = None`
  で呼ぶ。`integrate_task.rs` の呼び出しは変えない）: CoS の `task.create` は `env.adopted` を渡し、root を保存した同じ transaction で
  `bind_adopted_root_tx(tx, decision, root, audit.request_hash, now)` を呼ぶ。`ObjectiveRefusal` は 422 `validation`、先に結ばれた root が
  ある（`Taken`）なら 409 `idempotency_key_conflict` で 2 つ目の root を作らない。同じ `idempotency_key` の再送は `cos_operations` の
  既存の照合が先の操作を返す。
- `create_operation` の本体の行は増やしていない（`check` の呼び出しを 5 行から 4 行にし、comment を 1 行のままにした）。

## commit（件名）

- `gate-adopt repro: CoS の root の起票・accept・retry が adopt の basis と累計の上限を見ないことを確かめる decision_loop_authz_ の試験（直す前の code で 5 件とも落ちる）`
- `gate-adopt fix（途中）: goal_guard::check が CoS の root の起票・accept・adopt 由来の root の retry に adopt の basis と self_improvement_within の Within を要り、起票と同じ transaction で bind_adopted_root_tx を呼ぶ`
- `gate-adopt fix（途中 2）: 案件を持たない root は採否の門の外にし、門を主題にしない試験の API に試験用の adopt と累計の上限を置く`
- `gate-adopt fix（途中 3）: ops_r1_measure の stub の CoS の起票に試験用の adopt の basis と daemon.toml の自己改善の累計の上限を置く`
- `gate-adopt record: …`（この記録）
- `gate-adopt fix（範囲）: create_task_linked_op の引数を元に戻し、adopt を結ぶ起票を create_task_adopted_op に分ける（integrate_task.rs を変えない）`

前回の run の後の範囲の check は `crates/task-api/src/integrate_task.rs` を範囲外として exit 1 だった（`create_task_linked_op` に引数を
足したので、呼び出しに `None` を足していた）。範囲の fix の commit で `integrate_task.rs` を base に戻し、同じ check が exit 0 になった。

## repro（直す前の code = repro の commit で実行）

`cargo nextest run -p task-api --test decision_loop_authz_adopt` → exit 100、5 tests run: 0 passed, 5 failed:

- `decision_loop_authz_adopt_basis_missing_is_refused`（basis 無しの CoS 起票が 200 ≠ 422）
- `decision_loop_authz_adopt_within_and_grant_passes_and_binds`（結び付きの行が None ≠ 作った root）
- `decision_loop_authz_adopt_cap_unset_is_refused`（200 ≠ 422）
- `decision_loop_authz_adopt_attempts_exceeded_survives_root_swap`（API の起票が集合に入らず lineage の root 数 1 ≠ 2）
- `decision_loop_authz_adopt_other_project_or_not_adopt_is_refused`（他の案件の adopt を引いた起票が 200 ≠ 422）

## fix の後

- `cargo nextest run -p task-api --test decision_loop_authz_adopt` → 5 passed（fix の commit で実行）。
- 提出時の HEAD の検査の結果は下の「検査」の節。

## 試験（守る不変条件と、既存の試験で検出できない理由）

`crates/task-api/tests/decision_loop_authz_adopt.rs`。門そのものの試験なので、試験用の層を通らない `task_api::router` を直に使う。

| 試験 | 確かめること |
|---|---|
| `…_basis_missing_is_refused` | basis 無しの CoS 起票・accept は launch_root の許可があっても 422 `root_launch_needs_adopt`、draft は始まらない。人の token の同じ起票は 201 |
| `…_within_and_grant_passes_and_binds` | adopt の basis + Within + 許可で 200、結び付きの行（鍵 `objective:<project>:<decision>`）が作った root を指し、集合の root が 1。accept も同じ条件で通る |
| `…_cap_unset_is_refused` | 3 欄が未設定なら 422 `self_improvement_budget_exceeded`（`cap_unset`）、何も結ばない |
| `…_attempts_exceeded_survives_root_swap` | 試行数 2 の上限に達した後、別の adopt の起票・adopt 由来の root の CoS の retry は 422。人の token の retry は通り、後継が数えられ（root 3）、その後の CoS の起票も 422 |
| `…_other_project_or_not_adopt_is_refused` | 他の案件の adopt・同じ案件の hold を basis にした起票は 422、結び付きの行は無い |

既存の試験で検出できない理由: `decision_loop_authz_target` は launch_root の許可だけで CoS の root が通ることを確かめ、task-ops の
`decision_loop_budget_*` は述語だけを確かめる。API の門が述語と判断の記録を呼ぶこと・結び付きの行が起票と同じ操作でできることを
見る試験は無かった。

## 既存の試験の直し方（assert は消していない）

- `tests/common`: `TestEnv::router()` に試験用の累計の上限（`within_test_budget`）を置き、`adopt_fixture::layer` を挟む。この層は
  `instructed_by` の無い root の起票・案件の task の accept・adopt 由来の root の retry の `/cos/operations` の本文に、対象の案件の試験用の
  adopt を 1 行書いて `basis.refs` に引く（同じ `idempotency_key` には同じ判断）。本番の code には何も足さない。門の契約は
  `decision_loop_authz_adopt` が層を通らずに確かめる。`project_wake_human` は自前の router を同じ層で包んだ。
- `cos::strategy_gate::tests`（crate 内の試験）: `post` が root の起票に試験用の adopt を引き、API に同じ上限を置く。
- `celeris::ops_r1_measure`: stub の起票に `basis`（試験用の adopt）を足し、daemon.toml に `[project_controller.budget]` の 3 欄を足す。

## 検査（提出時の HEAD で実行。範囲の fix の commit の後のコード）

- 範囲の check（計画の check と同じ command、`CELERIS_WU_SCOPE_PATHS` あり）→ exit 0。
- `cargo nextest run -p task-api --test decision_loop_authz_adopt` → 5 tests run: 5 passed。
- `bash scripts/dev/test-affected.sh`（1 回目）→ exit 100。nextest 7536 run: 7535 passed、1 failed（33 skipped）。落ちたのは
  `task-dispatch dispatcher::tests::conversation_cos::a_delegation_inside_the_same_department_still_creates_children`（子の数 0 ≠ 1）。
  この WU は task-dispatch と task-core を変えていない。同じ試験を単独で 3 回流すと 3 回とも passed（並走の負荷の下だけで落ちる。
  原因は未確認）。repo-health verdict=pass（fail_grade=0、new=2・worsened=1 は fail の等級でない）。2 回目の結果は下の行。
- `bash scripts/dev/test-affected.sh`（2 回目、同じコード）→ exit 0。nextest 7536 run: 7536 passed（33 skipped）。repo-health verdict=pass
  （fail_grade=0）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。

## 未解決事項

- 案件を持たない root（本文に `project_id` の無い CoS の起票・案件の無い task の accept）は採否の門の外にした（どの案件の累計にも
  入らず、`adopt` に結べないため。D4 の「同じ案件の adopt」の文は案件のある起票を前提にしている）。案件の thread の CoS の案件の無い
  root は authority_gate の許可（thread の案件）を要るが、統括 CoS の thread からの案件の無い root は門の外のまま（gate-class の
  「対象の案件が決まらない操作は門の外」）。案件の無い root を自己改善の累計に数えるかは objective-ledger の範囲（D3 の数える範囲）の
  不備として close の記録で扱う。
- `task.accept` は結び付きを書かない（付記 A1）。人が作った draft の root を CoS が adopt を引いて始めても、その root は集合に入らず
  累計に数えられない。CoS が `task.create` で作った draft は結ばれて数えられる（同時実行枠に draft も入るので、枠の上限ちょうどで
  draft を作ると、その draft の accept は `concurrent` で断られる）。objective-ledger の範囲（A1 の書き手）の不備として記録する。
- `adopted_lineage_contains` は task-core に公開の読みの接続が無いので `write_tx`（IMMEDIATE）の中で読む。CoS の retry 1 回ごとに
  書き込みの lock を短く取る。task-core は変えない約束なので、読みの口を task-core に足すかは objective-ledger の範囲として記録する。
- `basis` は `cos_operations` の要求の hash にも監査の payload にも入らない（待ちに答える要求だけが payload に `basis` を写す。
  `create_operation` の本体の行を増やせないため触らなかった）。結び付きの行が判断と root の対応の記録になる。
- skill（`config/skills/cos-operator`）に「root の起票・accept・adopt 由来の root の retry は `basis.refs` に `{"kind":"decision","id":<adopt の判断の id>}`
  を引く。422 `root_launch_needs_adopt`・`self_improvement_budget_exceeded` の意味と、超過時は人に聞くか hold/close を記録する」を書く必要が
  ある。config/skills と policy 版はこの WU では変えない（skills-v15 への引き継ぎ）。
- 本番の config に `[project_controller.budget]` の 3 欄が無ければ、CoS の案件の root の起票は全て `cap_unset` で断られる（D3 のとおり。
  人が値を決めて書く手順は D8・report の unit）。

## 提案

なし
