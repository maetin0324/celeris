---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: unify-store
status: done
completed: 2026-12-11
---
# WU unify-store: replan が書く既存の行を transaction の中で読み直した unit から組む（付け替えは残す）と、その試験

ADR-0079 付記（2026-12-10）1. の原則（外で読んだ unit の行を書く行の元にしない）を replan（`execution_plan_replan_tx`）に当てた。
人の決定（2026-12-11 01:51Z）に従い、replan の状態の競合は fix-adopt の付け替え（`tree_plan::rebase_replan_transition`）で通し、unit の
状態の CAS は足していない。基準は `$CELERIS_WU_BASE`。範囲の中で直せたので replan は申告していない。

## 実装前 brief

1. 根本原因: `plan_replan`（と CoS の `put_plan_audited`）は節点の unit を transaction の外で読み、`existing.clone()` で行全体を組む。
   `execution_plan_replan_tx` はその行をそのまま `update_work_unit_tx` で書くので、読みと書きの間に別の writer が状態を変えずに書いた欄
   （子の作り直しの `child_task_id`、lease の延長、`head_commit` など）を古い値で書き戻す。状態の競合は口の付け替えで直っていたが、他の
   欄は直っていなかった。
2. 責務 owner: 書き込み（`SqliteStore::execution_plan_replan_tx`、`crates/task-core/src/store/execution/repair.rs`）と、書く行の組み立て
   （`task_ops::execution::plan_replan`）。
3. 既存の再利用先: transaction の中の行の読み `checkpoint_window::select_work_unit`、判定つきの書き込みの核 `work_units_apply_judged_tx`、
   試験専用の hook `execution::AFTER_REPLAN_READ`、replay の検査（`task_ops::replay`）。
4. 選択肢: (a) 状態の CAS で `InUse` にする → 人の決定で不採用（並行の状態の変更で人・CoS の replan を落とさない）。(b) store が外の行と
   読み直した行の差から明示の操作を推す → 外の行の `None` から推すことになり、目的が禁じる。(c) 採用: 外で組んだ行から使う欄を決め、
   明示の操作は replan が指示として渡す型（`ReplanUpdate { row, ops: ReplanOps }`）にし、store は読み直した行にそれだけを当てる。
5. 新しい状態・分岐・fallback・port: 新しい task・WU の状態は無し。新しい型 `task_core::execution_plan::{ReplanOps, ReplanUpdate}`
   （明示の操作を指示として渡すため）。fallback・切替 flag は無し。
6. 撤去対象: `plan_replan` の中で行の欄を直接消していた 3 か所（窓の作り直し・依存の変わった葉の作り直し・子の結び付きの解除）は
   `ReplanOps::apply` 1 か所に置き換えた。`execution_plan_replan_tx` が外の行をそのまま書く経路は無くなった。
7. 不変条件: replan が書き換える既存の行のうち replan の値になるのは計画の欄・状態・明示の操作の欄だけで、他の欄は書き込みの
   transaction の中で読み直した値になる。replay は一致する（`needed_before_hold_race_replan_stale`）。状態の競合は付け替えで通る
   （`needed_before_hold_race_adoption_hold`、変えていない）。

## 直し方と理由

- `crates/task-core/src/execution_plan/scheduling/replan_update.rs`（新。`WorkUnitRow` を定義する `scheduling` の子 module で、
  `scheduling` の `pub use` から `task_core::execution_plan::{ReplanOps, ReplanUpdate}` として見える）: `ReplanOps`（`reset_window`・`rebase`・`unlink_child`）と `apply`、
  `ReplanUpdate { row, ops }` と `onto(current)`。`onto` は読み直した行 `current` に、`row` の計画の欄（`plan_id`・`seq`・`kind`・
  `depends_on`・`phase`・`spec`・`needs_decisions`）・状態（`status`・`blocked_reason`・`updated_at`）を写し、`ops` を当てる。
  `child_task_id`・`head_commit`・`base_commit`・`branch`・`lease_run_id`・`lease_expires_at`・`integrated_commit`・`rebase_pending` は
  `current` の値のまま（明示の操作が消すときだけ消える）。
  - store の module に置かない理由: repo health の `size.responsibility-growth`（`crates/task-core/src/store` の本体の行の合計。閾値超えで
    増やせない）。最初の版は型を `store/execution/repair.rs` に置き、base 16890 → head 16914 で worsened になった。`execution_plan` から
    `store::StoreError` を参照すると store ↔ execution_plan の新しい循環になる（`deps.cycle`）ので、`onto` は行だけを受け、行が無いときの
    失敗は store が出す。
- `SqliteStore::execution_plan_replan(_tx)`: `updated_work_units` の型を `Vec<ReplanUpdate>` にし、旧版の計画の CAS と版の挿入の後、
  同じ transaction で各行を id で読み直して（`select_work_unit`）`onto` を当て、その行を口 `judge` に通して書く。読み直す行が無ければ
  書かずに失敗する（`QueryReturnedNoRows`）。口の付け替え（`rebase_replan_transition`）はそのまま。
- `task_ops::execution::plan_replan`: 持ち越す未完了の unit で、窓の作り直し・依存の変わった葉の作り直し（`rebase`）・子を持ち越さない
  kind task の unit の結び付きの解除を `ReplanOps` として決め、同じ `apply` を外で組む行にも当てる（止めと依存の検査が読む採用後の
  行は前と同じ）。`ReplanWrite::updated_work_units` は `Vec<ReplanUpdate>`（`replan_updates` が操作の無い行に既定の操作を付ける）。
  `replan`・`plan_replan` の引数は変えていない。`plan_replan` の本体の行は 7 行減った。
- 呼び出し側: task-api の CoS の監査の経路（`put_plan_audited`）は `write.updated_work_units` をそのまま `execution_plan_replan_tx` に渡す
  ので変更なし。`stage_reopen.rs` は `Vec::new()` を渡すので変更なし。store の replan の試験（`store/tests.rs`）は `ReplanUpdate` で包んだ。
- doc: `repair.rs` の `execution_plan_replan` の doc、`judged.rs` の module doc（呼び出し元の説明）、ADR-0079 付記（2026-12-10）11.
  （付け替えて通す・CAS を選ばない理由・読み直した行に当てる欄・残る隙間・試験名）。

## 試験

`needed_before_hold_race_replan_stale`（`crates/task-ops/src/execution/replan_stale_tests.rs`。`execution.rs` に `#[cfg(test)] mod`）。
/3 の計画（段 s1 に kind task の unit p と leaf a）で、p は子 c1 を持って `running`、a は run `run-a1` が lease（期限 T1）を持って
`running`。人の replan（v2。p と a の objective を変える）の `plan_replan` の読みの後・書き込みの前（`AFTER_REPLAN_READ` の中）に、
別の writer が状態を変えずに p の子を c2 に作り直し（`ChildTaskCreated`）、a の lease を T2 に延ばし、a の commit を記録する
（`WorkUnitCommitted`）。replan の後に c2・T2・`head_commit`・branch・base が残り、`plan_id`・spec が v2 になり、a は `ready` で窓が
0 に戻り、遷移の列が切れず、replay が一致することを assert する。守る不変条件と既存の試験で検出できない理由は file の module doc に
書いた（`race_tests.rs` の試験は hook の中で状態だけを変え、状態は replan が自分の値で書く欄なので、外の行を丸ごと書く形でも通る）。

`rebase_replan_transition` と `race_tests.rs`（`needed_before_hold_race_adoption_hold` を含む）の本文・期待値は変えていない
（`git diff $CELERIS_WU_BASE..HEAD -- crates/task-ops/src/tree_plan.rs crates/task-ops/src/execution/race_tests.rs` が空）。

### 直す前の失敗の出力

試験だけの commit（「unify-store: needed_before_hold_race_replan_stale（…直す前に落ちる）」）の上で
`cargo nextest run -p task-ops --no-fail-fast -E 'test(/::needed_before_hold_race_replan_stale$/)'` → exit 100（build は通り、試験が落ちる）。

```
thread 'execution::replan_stale_tests::needed_before_hold_race_replan_stale' panicked at crates/task-ops/src/execution/replan_stale_tests.rs:307:5:
assertion `left == right` failed: p keeps the child re-created between plan_replan's read and its write
  left: Some("01M9JGSG72RQ2HPCEY4BR0X4WB")
 right: Some("01M9JGSG74WJ5TRFPYDW4JH657")
Summary [   0.278s] 1 test run: 0 passed, 1 failed, 681 skipped
FAIL [   0.274s] (1/1) task-ops execution::replan_stale_tests::needed_before_hold_race_replan_stale
```

`left` は hook の前の子 c1（replan が外で読んだ行から書き戻した値）、`right` は hook が作り直した子 c2。最初に落ちる assert は子の
結び付き。lease と `head_commit` の assert はその後ろにあり、直す前の形（外の行を丸ごと書く）では T1 と `None` が書かれる。

### 直した後の通過の出力（提出時の HEAD で実行）

`cargo nextest run -p task-ops -p task-core --no-fail-fast --status-level pass -E 'test(/::needed_before_hold_race_replan_stale$/) | test(/race_tests::/) | test(/replan/)'`
→ exit 0、`51 tests run: 51 passed, 2187 skipped`。

```
PASS [   0.421s] (34/51) task-ops execution::replan_stale_tests::needed_before_hold_race_replan_stale
PASS [   0.427s] (35/51) task-ops execution::race_tests::needed_before_hold_race_adoption_hold
```

## 検査（提出時の HEAD で実行）

基準は `$CELERIS_WU_BASE`。commit は「unify-store: needed_before_hold_race_replan_stale（…直す前に落ちる）」「unify-store: replan が書き換える
既存の行を transaction の中で読み直した行に計画の欄・状態・明示の操作だけを当てて組む」「unify-store: replan の行の指示（ReplanUpdate・
ReplanOps）を execution_plan に置き、store の本体の行を増やさない」「unify-store: ReplanUpdate・ReplanOps の宣言を execution_plan.rs から
scheduling の子 module に移す（範囲の check）」とこの file の commit。

- `bash scripts/dev/test-affected.sh` → exit 0。冒頭の check-health は pass（new 0・worsened 0・existing 742）。cargo は
  `9106 tests run: 9106 passed (15 slow), 35 skipped`（対象 crate は celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・
  task-api・task-core・task-dispatch・task-ops・task-worker）。web（task-core・task-ops の変更が理由）は typecheck と unit 試験（vitest
  108 files・777 tests passed）が通り、test-ts-verify も通った。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh` → exit 0（`verdict=pass`、new 0・worsened 0・existing 742）。
- 計画の範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"` の path を範囲の正規表現で絞る command）→ exit 0。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → ADR-0079、`execution_plan/scheduling.rs`・`execution_plan/scheduling/replan_update.rs`・`store/execution/judged.rs`・
  `store/execution/repair.rs`・`store/tests.rs`・`task-ops/src/execution.rs`・`execution/replan_stale_tests.rs` とこの file。

- 前回の run の範囲 check の不合格: 型の module の宣言を `crates/task-core/src/execution_plan.rs` に置いたため、計画の範囲 check が
  `out of scope: crates/task-core/src/execution_plan.rs` で exit 1 になった。宣言を範囲の中の `execution_plan/scheduling.rs` に移し
  （file は `execution_plan/scheduling/replan_update.rs`）、`execution_plan.rs` を base と同じにした。公開の path は変わらない。

## 未解決・引き継ぎ

- 計画の欄は外で組んだ値を書く（目的の指定どおり）。統合の repair（`Dispatcher::add_integration_repair`）が replan の読みと書きの間に
  統合 WU の `depends_on` に repair の key を足すと、replan はその依存を外の行から組んだ値で書き、統合 WU が repair を待たなくなる
  （ADR-0079 付記（2026-12-10）11. の「残る隙間」。試験では未確認）。

## 提案

- 上の隙間は、統合 WU の依存のうち daemon が足した分（計画の key に無いもの）を、書き込みの transaction の中で読み直した行から持ち越す
  形で直せる見込み（未確認）。store に計画の意味を持たせないよう、持ち越しの判定は task-ops の口（`PlanHolds::judge` と同じ形）に置く
  設計が要る。直すなら、`AFTER_REPLAN_READ` の中で統合の repair を足す再現の試験を先に置く別の unit にする。
