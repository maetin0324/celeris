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
| 統合の昇格 | `phase_integration.rs` `finish_phase_integration`（組み立ては `hold::transitions_build`。`write_transitions` と共有） | 統合 WU は読んだ行が `running` のときだけ done にし（`integrated_commit` も当てる）、昇格は統合 WU を done にした読んだ unit の集合から `dependency_promotions` で組む（`promote_at`）。Task の遷移と同じ transaction のまま。外で読んだ `hold::promotions` の ready の止め直しはここでは使わない（dispatch gate が拾う。remove-rehold が消す） |
| dispatch gate の昇格・回答の再開 | `task_ops::decision::hold::write_transitions`（旧 `write_judged`。組み立ては `transitions_build`） | 外で組んだ遷移は unit の特定と行き先にだけ使う。読んだ unit の状態が遷移の `from` と違えば行も遷移も書かない。`dependency_ready` は読んだ集合でまだ `newly_ready` のものだけ。行は `carry_transition` で読んだ行に行き先を当てる（`write_run_end_dependents` と共有。`done` への遷移は `integrated_commit` も当てる） |

`work_units_apply_judged_tx` の語は `credential_resume.rs`・`phase_integration.rs`・`hold.rs` から消した（doc も）。`work_units_apply_judged_tx`
自体と `external_deps.rs`・store の中の呼び出しは unify-ops の範囲で、未変更。

## attempt 2: repo-health の不合格の直し

attempt 1 は WU の check `celeris:repo-health/1`（基準は `$CELERIS_WU_BASE`）で落ちた。

- `size.responsibility-growth`: `crates/task-dispatch/src/dispatcher/work_units.rs` の本体の行が 2038 → 2040（閾値 2000）、
  module `crates/task-dispatch/src/dispatcher` の本体の行の合計が 32101 → 32146（閾値 8000）。どちらも base で超えている既存負債で、増えたので worsened。
- `source-size`: 同じ `work_units.rs` の production_size が 2039 → 2041（allowed 2039）。
- 原因: attempt 1 は統合の完了の組み立てを dispatcher の中の `integration_finished_writes` に置き、`write_transitions` の組み立てと
  同じ意味（外で組んだ遷移を読んだ行に当て、昇格を読んだ集合から組む）を 2 つ持っていた。回答の再開の呼び出しも rustfmt で 5 行になっていた。
  attempt 1 の進捗の「repo-health は verdict=pass」は main との merge-base を基準に流した結果で、WU の基準では流していなかった。

直し方: `integration_finished_writes` を消し、`task_ops::decision::hold::transitions_build(writes, promote_at)` を
`write_transitions` と `finish_phase_integration` の共通の組み立て関数にした（`promote_at` が `Some(now)` なら、当てた遷移がある
ときだけ、それを当てた後の読んだ集合で `dependency_promotions` を足す）。`carry_transition` は `done` への遷移で `integrated_commit`
も当てる（done に遷移する writer は統合の完了だけ）。回答の再開の呼び出しは 2 行に戻した。待ちの規則・止めの形・hook の位置は変えていない。

## 通過の出力

- 直す前（repro-stale の進捗に記録）は 5 つの `_stale` が exit 100。
- attempt 2（提出時の HEAD）: `cargo nextest run -p task-dispatch -E 'test(/needed_before_hold_race_(credential_resume|promote|answer_resume|integration_promote|integration_repair)_stale/)'`
  → 5 tests run: 5 passed。`cargo nextest run -p task-dispatch -p task-ops --no-fail-fast -E 'test(/needed_before_hold|credential|integration|dispatch_gate|promot|stale|replay/)'`
  → 298 run、297 passed、1 failed（`settle_external_stale`。unify-ops の範囲）。
- attempt 1: `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(/needed_before_hold|credential|integration|dispatch_gate|promot/)'` → 203 passed。
  途中で `integration_promote_stale` が replay の `plan_id` 不一致で落ちた（done の行を外の行のまま書いていた）。統合 WU も読んだ行から組む形に直して通った。

## 検査（提出時の HEAD で実行）

- `python3 scripts/dev/repo-health/repo_health.py --repo . --base $CELERIS_WU_BASE --head HEAD --policy-version 1 --profile celeris`
  → verdict=pass exit=0、fail_grade=0、new=0、worsened=0。`size.responsibility-growth` は dispatcher の module 32101（base と同じ）、
  `work_units.rs` は閾値の finding なし。`source-size` pass。
- `bash scripts/dev/test-affected.sh` → exit 100。7301 件中 7300 passed、1 failed（task-ops の
  `external_deps::tests::needed_before_hold_race_settle_external_stale`。repo-stale が置いた直す前に落ちる試験で、`settle_external` は
  unify-ops の範囲）。web は tsc -b が通り、vitest 108 files・777 tests passed、node --test 110 pass・0 fail。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。

## 未解決・提案

- `settle_external` の試験は unify-ops で直る見込み。
- `hold::promotions` の ready の部分（`ready_holds`）は残している（remove-rehold の範囲）。
- WU の check の repo-health は `$CELERIS_WU_BASE` を基準に流す。進捗に書く health の結果は同じ基準で流したものにする。
