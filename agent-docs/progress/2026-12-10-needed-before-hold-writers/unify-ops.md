---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: unify-ops
status: done
completed: 2026-12-11
---
# WU unify-ops: settle_external と store の中の書き込みを替え、work_units_apply_judged_tx の公開を消す

ADR-0079 付記（2026-12-10）1. の原則（外で読んだ unit の行を書く行の元にしない）を `task_ops::external_deps::settle_external` に当て、
外で組んだ任意の行を受ける公開の口 `work_units_apply_judged_tx` を store の中の核にした。基準は `$CELERIS_WU_BASE`。ADR は変えていない
（呼び出し元の一覧は unify-read の範囲）。

## 実装前 brief

1. 根本原因: `settle_external` は dispatcher が transaction の外で読んだ unit の行（`units`）から昇格の行を組み、公開の
   `work_units_apply_judged_tx` に渡して id で行全体を書いていた。読みと書きの間に人の replan が unit を `superseded` にすると、
   古い `pending` の行から組んだ `ready` で書き戻す（`needed_before_hold_race_settle_external_stale` が落ちる）。`dependency_failed` は
   口を通さない `work_unit_transition` で書いていた。公開の口が残る限り、store の外の writer が外で組んだ行を書ける。
2. 責務 owner: 書く行の組み立ては `task_ops::external_deps::settle_external`、判定つきの書き込みの口は
   `task_core::store::execution::judged`。
3. 既存の再利用先: `task_core::store::work_units_judge_node_tx`（transaction の中で節点の unit を読み、組み立て関数が行を組む）、
   `task_core::newly_ready_with`、`task_core::resolve_children`、`crate::decision::hold::judge_promotion`（止めの形は未変更）。
4. 選択肢: (a) 外で組んだ行を transaction の中で読み直して比べる（`transitions_build` の形）。(b) 子・木の外の task の事実（`done`・
   `failed` の依存の集合）だけを外で解き、行は組み立て関数が transaction の中で読んだ unit から作る。(b) を採用した。依存の事実は
   unit の行に依らず、昇格・失敗の判定（`newly_ready_with`・`pending` の確認）を読んだ行にそのまま当てられるので、外の行を比べる
   手順が要らない。
5. 新しい状態・分岐・fallback・port: 新しい状態・fallback・port は無し。`settle_external` の中の組み立て関数 `settle_build` と判定の口
   `judge_settle`（昇格の行は `judge_promotion`、`blocked(dependency_failed)` の行はそのまま）を足した。`judge_promotion` は `pending`
   からの遷移を昇格とみなすので、失敗の行を通すと決定の止めに替えてしまう。そのための分岐。
6. 撤去対象: `work_units_apply_judged_tx` の `pub` と `store/mod.rs` の `pub use`、`external_deps.rs` の `use` と doc の語、
   `settle_external` の外の行からの組み立てと `work_unit_transition` による `dependency_failed` の書き込み。
7. 不変条件と試験: 読みの後に replan が書いた `superseded` を書き戻さない（`needed_before_hold_race_settle_external_stale`、本文は
   未変更）。決定の待ちのある昇格は同じ transaction で `blocked(decision)`（task-dispatch の `needed_before_hold_settle_external`）。
   `dependency_failed` は決定に指されていても `blocked(dependency_failed)`（新しい試験）。replay が DB と一致（各試験の
   `assert_replay_is_clean`）。

## 直し方と理由

| 場所 | 直し方 |
|---|---|
| `crates/task-ops/src/external_deps.rs` `settle_external` | 依存の事実（`resolve_children` の `done`・`failed`、`resolve_pending_units` の `met`）は外で解く。外の `units` は先読み（書く行があるか）にだけ使い、書く行は `store.write_tx` の中の `work_units_judge_node_tx` に渡す `settle_build` が transaction の中で読んだ unit から組む。`failed` を待つ `pending` があれば `blocked(dependency_failed)` だけ、無ければ `newly_ready_with` の昇格（理由 `child_done`・`task_dependency_met`）。試験の hook（`BEFORE_SETTLE_WRITE`）の位置は先読みの後・書き込みの transaction の前のまま。`changed` は書き込みの transaction を開いたとき true（呼び出し側は読み直す） |
| 同 `judge_settle` | 昇格の行（`ready`）だけ `judge_promotion` に通す。`dependency_failed` は口を通る形になったが、止めの形は直す前と同じ（止めない） |
| `crates/task-core/src/store/execution/judged.rs` | `work_units_apply_judged_tx` を `pub(in crate::store)` の核にした。名前は変えていない（並行の unify-store が `execution_plan_replan_tx` の呼び出しを書き換えるので、名前を変えると統合で壊れる）。module doc に核の呼び出し元を書いた |
| `crates/task-core/src/store/mod.rs` | `pub use` から `work_units_apply_judged_tx` を消した（`Judge`・`JudgeContext` は残す） |
| `recover_work_unit`・`repair_apply` | 変更なし。もとから核を通る（recover は CAS の後に transaction の中で `select_work_unit` で読んだ行、repair は新しく足す行）。CAS と lease の扱いは未変更 |

核を呼ぶのは `work_units_judge_node_tx`・`execution_plan_adopt_tree_tx`・`execution_plan_replan_tx`・`recover_work_unit`・`repair_apply`
だけ（`git grep -n work_units_apply_judged_tx -- crates/task-core/src/store`）。`tree_adopt_apply_tx` は `work_units_judge_node_tx` を通る。
`git grep -n work_units_apply_judged_tx -- crates ':!crates/task-core/src/store'` は 0 件（コメントも）。

試験:

- `judged_write_update_applies_the_judge_to_the_row_and_events`: 書き込みを `work_units_judge_node_tx` に替えた。外で組んだ行は unit の
  特定と行き先にだけ使い、組み立て関数が transaction の中で読んだ行に行き先を当てる（`hold::transitions_build` と同じ形）。assert は
  そのまま（wu-b が `blocked`、b の遷移が `needs_continuation` → `blocked` の順）。
- 新しい `needed_before_hold_settle_external_dependency_failed_not_held`（task-ops）: 失敗した子を待つ `pending` の a が open の決定に
  指されていても、`blocked(dependency_failed)`（遷移は `pending` → `blocked`、理由 `dependency_failed`）で書かれ、replay が一致する。
  既存の `dependency_failed` の試験は決定の無い節点だけを使うので、口を通す形にした後の誤り（失敗の行を `judge_promotion` に通す）を
  検出できない。`judge_settle` を一時的に全行 `judge_promotion` に通す形に変えると、この試験は
  `left: (Blocked, Some(Decision))` / `right: (Blocked, Some(DependencyFailed))` で落ちることを確かめた（変更は戻した）。

## 直す前の失敗と通過の出力

- 直す前（unify-dispatch の後の HEAD のコードに戻して実行）:
  `cargo nextest run -p task-ops -E 'test(/needed_before_hold_race_settle_external_stale/)'` → 1 test run: 0 passed, 1 failed。
  `assertion left == right failed: a stays superseded by the replan committed between settle_external's read and its write:
  [(Pending, Superseded, "replan v2"), (Pending, Ready, "child_done")]`、`left: Some(Ready)`、`right: Some(Superseded)`。
- 直した後: `cargo nextest run -p task-ops -p task-core -E 'test(/needed_before_hold_race_settle_external_stale|judged_write_/)'`
  → 7 tests run: 7 passed（`needed_before_hold_race_settle_external_stale` と `judged_write_` の 6 件）。試験の本文は変えていない
  （doc の「今の形」を「直す前の形」に替え、語 `work_units_apply_judged_tx` を消しただけ）。
- `cargo nextest run -p task-dispatch -E 'test(/needed_before_hold|unit_task_deps|task_waits|child_dep|settle|recover|repair|tree_branches|stale/)'`
  → 253 tests run: 253 passed。

## 検査（提出時の HEAD で実行）

コードの最後の commit（「unify-ops: settle_external の dependency_failed が決定の止めに替わらない試験」）で実行した。その後の commit は
この進捗 file だけ。

- `bash scripts/dev/test-affected.sh` → exit 0。cargo nextest 9105 tests run: 9105 passed、35 skipped。doc test は失敗 0。web は tsc -b が
  通り、vitest 108 files・777 tests passed、node --test 110 pass・0 fail。test-ts-verify 20 passed・0 failed。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base $CELERIS_WU_BASE --head HEAD --policy-version 1 --profile celeris --out <dir>`
  → verdict=pass exit=0、fail_grade=0、new=0、worsened=0。

## 未解決・提案

- 核の名前 `work_units_apply_judged_tx` は残した。名前を変えるなら、unify-store の `execution_plan_replan_tx` の書き換えと統合した後に行う。
- 核の呼び出し元の一覧を ADR-0079 に書くのは unify-read の範囲。
