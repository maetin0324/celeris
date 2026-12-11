---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: unify-dispatch
status: done
completed: 2026-12-11
---
# WU unify-dispatch: credential の再開・統合の repair と昇格・tick を、transaction の中で読んだ行から書く

ADR-0079 付記（2026-12-10）1. の原則（外で読んだ unit の行を書く行の元にしない）に、task-dispatch の writer と tick を寄せた。
基準は `$CELERIS_WU_BASE`。

## 直し方と理由

書き込みは全て `SqliteStore::write_tx` の中で `task_core::store::work_units_judge_node_tx`（transaction の中で節点の unit を読み、
組み立て関数が行を組み、`judge_hold` が待ちを判定する）に通す。口の形は足りたので広げていない。外で読んだ行は id の特定と
先読み（書く必要があるか）にだけ使い、書く行の欄は transaction の中で読んだ行から取る。hook の位置（読みの後・書き込みの前）、
待ちの規則、止めの形は変えていない。

| writer | 場所 | 直し方 |
|---|---|---|
| credential の再開 | `credential_resume.rs` `requeue_work_unit` | transaction の中で読んだ unit が `blocked` のときだけ戻す。行き先（`ready`／`needs_continuation`）は読んだ行の `last_checkpoint_run_id` で決める。claim・秘密の値・失敗時の claim の返却は未変更 |
| 統合の repair | `phase_integration.rs` `add_integration_repair` | 統合 WU は transaction の中で読んだ行が `running` のときだけ `pending` に戻し（依存に repair の key を足す）、repair の行はその行の `plan_id`・`seq` で作る |
| 統合の昇格 | `phase_integration.rs` `finish_phase_integration`（組み立ては `integration_finished_writes`） | 統合 WU は読んだ行が `running` のときだけ done にし、昇格は統合 WU を done にした読んだ unit の集合から `dependency_promotions` で組む。Task の遷移と同じ transaction のまま。外で読んだ `hold::promotions` の ready の止め直しはここでは使わない（dispatch gate が拾う。remove-rehold が消す） |
| dispatch gate の昇格・回答の再開 | `task_ops::decision::hold::write_transitions`（旧 `write_judged`） | 外で組んだ遷移は unit の特定と行き先にだけ使う。読んだ unit の状態が遷移の `from` と違えば行も遷移も書かない。`dependency_ready` は読んだ集合でまだ `newly_ready` のものだけ。行は `carry_transition` で読んだ行に行き先を当てる（`write_run_end_dependents` と共有） |

`work_units_apply_judged_tx` の語は `credential_resume.rs`・`phase_integration.rs`・`hold.rs` から消した（doc も）。`work_units_apply_judged_tx`
自体と `external_deps.rs`・store の中の呼び出しは unify-ops の範囲で、未変更。

## 通過の出力

- 直す前（repro-stale の進捗に記録）は 5 つの `_stale` が exit 100。
- `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(/needed_before_hold|credential|integration|dispatch_gate|promot/)'` → 203 passed。
  5 つの `needed_before_hold_race_{credential_resume,promote,answer_resume,integration_promote,integration_repair}_stale` は本文を変えずに通る。
- 途中で `integration_promote_stale` が replay の `plan_id` 不一致で落ちた（done の行を外の行のまま書いていた）。統合 WU も読んだ行から組む形に直して通った。

## 検査（提出時の HEAD で実行）

- `bash scripts/dev/test-affected.sh` → 7301 件中 7300 passed、1 failed。落ちたのは task-ops の
  `external_deps::tests::needed_before_hold_race_settle_external_stale` だけで、unify-ops の範囲（`settle_external`。repro-stale が置いた直す前に落ちる試験）。
  repo-health は verdict=pass（途中で `size.responsibility-growth` が `finish_phase_integration` の 208 行で落ちたため、組み立てを `integration_finished_writes` に出した）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。

## 未解決・提案

- `settle_external` の試験は unify-ops で直る見込み。
- `hold::promotions` の ready の部分（`ready_holds`）は残している（remove-rehold の範囲）。
