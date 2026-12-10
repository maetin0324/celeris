---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: repro-race
status: done
completed: 2026-12-10
---
# WU repro-race: 解放・決定を出す側・採用の競合の再現の試験（直す前に落ちる）

task 01M9E8CT4T25MBRKH0XPH7MZWT の段 race の再現の unit。ADR-0079 付記（2026-12-10）3. の表の 6（解放）・15（決定を出す側）・
16（採用・replan）・11（後からの採用 `tree_adopt`）の読みと書き込みの間の競合について、直す前に落ちる決定的な試験を 5 つ置いた
（実 LLM・sleep・壁時計なし。順は公開の関数の呼び分けか `#[cfg(test)]` の hook で決める）。production の差分は `#[cfg(test)]` の
hook だけ。基準は `$CELERIS_WU_BASE`。

## 試験

| 試験 | 競合（付記の表の行） | 順を決める手段 | 直す前に落ちる点 |
|---|---|---|---|
| `needed_before_hold_race_release_answer`（task-dispatch `src/dispatcher/tests/tree_decisions/needed_before_hold_race.rs`） | 6 解放（`plan_answer` → `apply_plan`）× 15 | 公開の関数の呼び分け: `plan_answer(w)` と `apply_plan` の間に、z の run の終わり（`worker_decisions`）が y を指す決定 v を commit するまで tick する | `apply_plan` の直後の y が `ready`（v を見ずに w の答えだけで戻す） |
| `needed_before_hold_race_release_withdraw`（同じ file） | 6 取り下げ（`plan_withdraw` → `apply_plan`）× 15 | 同上（`plan_withdraw(w)` の後に、z の決定 v が後続 q〈`pending`〉を止める） | q の取り消しの遷移の `from` が `pending`（v の止めの後の行でなく、計画を組んだ時点の古い行で書き戻す） |
| `needed_before_hold_race_decision_hold`（同じ file） | 15 決定を出す側 × 2 credential の再開 | hook `AFTER_WORKER_DECISIONS_READ`（`tree_units.rs`。`worker_decisions` が unit を読み、決定と止めの行を組んで返す直前。`worker_finish.rs` の `work_units_apply` の前）の中で `CredentialResumer::process` が `blocked(waiting_for_auth)` の y を `ready` にする | 決定の書き込みに y の止めが無い。y の止めは後の dispatch の止め直し（`rehold_ready`、run の無い遷移）が書く |
| `needed_before_hold_race_adoption_hold`（task-ops `src/execution/race_tests.rs`。`execution.rs` に `#[cfg(test)] mod race_tests`） | 16 replan（`plan_replan` → `execution_plan_replan_tx`。CoS の `put_plan_audited` も同じ `plan_replan`）× 2 | hook `AFTER_REPLAN_READ`（`plan_replan` が読み終えた後・返す前。読みの後に 1 回だけ呼ぶ `replan_reason` の先頭）の中で、`blocked(waiting_for_auth)` の u を `ready` に書く（`credential_resumed`） | replan の書き込みが読んだ時点の `blocked` の行を元に `replan v2` の遷移（`from` は `blocked`）を積み、hook の再開（`blocked` → `ready`）と遷移の列が切れる |
| `needed_before_hold_race_tree_adopt`（同じ file） | 11 `tree_adopt::adopt`（task-api の `tree_adopt_op` も同じ `prepare_adopt`）× 15 | hook `AFTER_ADOPT_READ`（`tree_adopt.rs` の `prepare_adopt` の返す直前）の中で、x の決定 v（`needed_before: ["w"]`）と `pending` の w の止めを 1 回の書き込みで commit する | 採用の直後の w が `ready`（昇格を古い行で書き、v の止めを上書きする） |

各試験は、直した後に通る形（答え・取り下げの後の状態）まで書き、`assert_replay_is_clean`（task-dispatch）・`assert_replay`
（task-ops。`replay`・`check_and_apply_execution`・`check_and_apply_decisions` の不一致 0）で終わる。

### 守る不変条件

- 解放・決定を出す側・採用・replan・後からの採用の書き込みは、判定に使う決定の行・節点の events・unit の行を、自分の書き込みの
  transaction の中で読む。読みと書きの間に別の writer（API・credential・tick）が決定を commit しても、書き込みはその決定を見て
  unit を `blocked(decision)` にする（`ready` として記録しない）。
- 書き込みの遷移の `from` は、書いた時点の unit の状態（別の writer が読みの後に書いた行を古い行で上書きしない）。解放は最後の止めの
  遷移の `from` で戻り先を決める（付記 2026-12-09 5.）ので、`from` が古いと戻り先が変わる。
- 答えると unit は止めの前の状態に戻り、replay は DB と同じ状態を出す。

### 既存の試験で検出できない理由

`needed_before_hold.rs`・`needed_before_hold_writers.rs`・`execution/tests.rs` の解放・取り下げ・決定を出す側・採用・replan・
`tree_adopt` の試験は、決定と unit の状態を書き込みの関数を呼ぶ前に揃え、書き込みを 1 つずつ順に終える。判定を transaction の外で
読んでから書く形（読みと書きの間の書き込みを見落とす形）でも通る。ここは公開の関数の呼び分けと試験専用の hook で、別の thread の
書き込みが読みと書きの間に入る順を 1 thread で作る（tick の間の 20ms の譲りは run の完了を待つだけで、判定は状態だけ）。

### 取り下げの試験の見る点

取り下げは、指された unit とその後続を `cancelled` にする（`withdraw_rows`。他の open の決定を見ない）。この規則は変えない
（task の「変えないもの」）。このため取り下げの競合で y・q が `ready` になることは無く、`blocked(decision)` も残らない。
直す前と後で違うのは、取り消しの遷移の `from`（計画を組んだ時点の `pending` か、v が止めた後の `blocked` か）だけなので、
試験はそこを見る。

### replan の試験の見る点

基準の commit でも、replan の直後の u は `blocked(decision)` になる（replan は持ち越した u を読んだ時点の `blocked` の行から
`replan v2` で `pending` に戻し、計画の決定 d の止めを積む）。直す前に違うのは、replan の書き込みが hook の再開（`blocked` → `ready`）
を見ずに古い行で書くことで、遷移の列が切れる（`(Blocked, Ready, credential_resumed)` の次が `(Blocked, Pending, replan v2)`）。
試験は u の遷移が切れ目なく続くこと（`assert_moves_chain`）と、直後の `blocked(decision)`・答えの後の `ready` を見る。

### 初回の採用（試験を置かない理由）

`adopt_plan_with_children`（planner の初回の採用。`write_tx` の前に hook `BEFORE_ADOPT_WRITE`）と
`prepare_human_plan_adoption`（人・CoS の初回の採用。返す直前に hook `AFTER_HUMAN_ADOPTION_READ`）にも hook を置いたが、試験は置かない。

- 初回の採用の前に節点の unit の行は無く、行は採用の書き込みが作る。読みと書きの間に別の writer がその unit を書くことはできない。
- unit の key を `needed_before` で指す決定は、計画の決定（採用の書き込み自身が同じ transaction で積む）か、unit の run の
  `worker_decisions`（節点の unit が走っている必要がある）から出る。初回の採用の前にはどちらも出ない。
- 採用の前に節点に出うる決定は、planner の流れの `plan_invalid`（`planner_flow.rs`。`self`、tick の thread）と task-dispatch の
  `dispatcher.rs` の決定だけで、unit の key を指さない。planner の初回の採用は同じ tick の thread で直列になる。人・CoS の初回の
  採用（API）と `plan_invalid` が交わったときの扱いは、待ちの規則（unit の止め）に関わらないので、この unit では確かめていない
  （未確認）。
- hook は fix-adopt が「読みの後・書き込みの前」の位置を確かめるために残す。使わない hook は `#[cfg(test)]` で production に入らない。

## hook（production の差分）

全て `#[cfg(test)]` で、production の build には入らない。各 hook は thread local の `Option<Box<dyn FnOnce()>>` で、置かれていれば
1 回だけ呼ぶ（store の lock を持たずに呼ぶので、hook の中で store に書いてよい。`credential_resume.rs` の `BEFORE_REQUEUE_WRITE` と同じ形）。

| hook | 置き場所（読みの後・書き込みの前） |
|---|---|
| `execution::AFTER_REPLAN_READ` | `crates/task-ops/src/execution.rs` の `replan_reason` の先頭。`plan_replan` は読み（止めを組む `tree_plan::replan_holds` を含む）を終えた後にここを 1 回だけ呼び、`ReplanWrite` を組んで返す（書き込み `execution_plan_replan(_tx)` の前） |
| `execution::BEFORE_ADOPT_WRITE` | 同じ file の `adopt_plan_with_children` の止めを組んだ後・`write_tx` の前 |
| `execution::AFTER_HUMAN_ADOPTION_READ` | 同じ file の `prepare_human_plan_adoption` が `PreparedHumanPlanAdoption` を返す直前 |
| `tree_adopt::AFTER_ADOPT_READ` | `crates/task-ops/src/tree_adopt.rs` の `prepare_adopt` が `PreparedAdoption` を返す直前（`tree_adopt_apply_tx` の前） |
| `tree_units::AFTER_WORKER_DECISIONS_READ` | `crates/task-dispatch/src/dispatcher/tree_units.rs` の `Dispatcher::worker_decisions` が決定の要求と止めの行を組み終えて返す直前（`worker_finish.rs` の `work_units_apply` の前）。決定を記録する run だけが通る |

hook を呼ぶ関数 `execution::run_hook`・`tree_units::run_after_worker_decisions_read` と型 `execution::TestHook` も `#[cfg(test)]`。

`plan_replan`（528 行）と `Dispatcher::finish_worker_result_with`（765 行）は repo health の `size.responsibility-growth` の関数の行の
閾値 200 を超えている。最初の提出は hook をこの 2 つの関数の中に置き、run の後の check `celeris:repo-health/1` が悪化（worsened）2 件で
不合格になった。2 回目の提出で hook を、この 2 つの関数が読みの後・書き込みの前に呼ぶ小さな関数（`replan_reason`・
`Dispatcher::worker_decisions`）へ移した。`worker_finish.rs` の差分は 0 行。試験の順（読みの後・書き込みの前）と失敗の点は変わらない。

## 直す前の失敗の出力（提出時の HEAD で実行）

各試験を単独で流した。5 つとも exit 100（試験の失敗）。

```
$ cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_race_release_answer$/)'   # exit 100
panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_race.rs:259:5:
y: z's decision v committed between plan_answer and apply_plan holds y right after the answer: WorkUnitRow { … key: "y", … status: Ready, blocked_reason: None, depends_on: ["x"], … }
Summary 1 test run: 0 passed, 1 failed

$ cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_race_release_withdraw$/)'   # exit 100
panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_race.rs:314:5:
assertion `left == right` failed: q: the withdrawal written after v's hold starts from the held row, not the row read before it: [(Pending, Blocked, "decision"), (Pending, Cancelled, "decision_withdrawn")]
  left: [(Pending, Blocked, "decision"), (Pending, Cancelled, "decision_withdrawn")]
 right: [(Pending, Blocked, "decision"), (Blocked, Cancelled, "decision_withdrawn")]

$ cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_race_decision_hold$/)'   # exit 100
panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_race.rs:425:5:
assertion `left == right` failed: y: the decision write holds y resumed between worker_decisions' read and its write (the hold is x's run's, from ready): [(Blocked, Ready, "credential_resumed", None), (Ready, Blocked, "decision", None)]
  left: [(Blocked, Ready, "credential_resumed", None), (Ready, Blocked, "decision", None)]
 right: [(Blocked, Ready, "credential_resumed", None), (Ready, Blocked, "decision", Some("<x の run の id>"))]

$ cargo nextest run -p task-ops --lib -E 'test(/needed_before_hold_race_adoption_hold$/)'   # exit 100
panicked at crates/task-ops/src/execution/race_tests.rs:240:9:
assertion `left == right` failed: u: the transition (Blocked, Pending, "replan v2") starts from a state the previous transition (Blocked, Ready, "credential_resumed") did not leave: [(Ready, Blocked, "waiting_for_auth"), (Blocked, Ready, "credential_resumed"), (Blocked, Pending, "replan v2"), (Pending, Blocked, "decision")]

$ cargo nextest run -p task-ops --lib -E 'test(/needed_before_hold_race_tree_adopt$/)'   # exit 100
panicked at crates/task-ops/src/execution/race_tests.rs:463:5:
w: x's decision v committed between prepare_adopt's read and its write holds w after the adoption: Ready None
```

`decision_hold` の直す前の止め（`run_id` が `None`）は、決定の書き込みの後の dispatch の止め直し（`hold::rehold_ready`）が書いたもの。
決定を出した run の止め（`hold_row_by_run`）は `run_id` を持つので、試験は止めが決定の書き込みに入ったかを `run_id` で見分ける。
remove-rehold が止め直しを消した後は、直す前の形では y が `ready` のまま残る。

## 検査（提出時の HEAD で実行）

- 計画の check 1（5 つの試験を単独で流し、それぞれ exit 100）→ 5 つとも exit 100（上の出力）。
- 計画の check 2: `cargo nextest run -p task-dispatch --lib -E '(test(/needed_before_hold_/) | test(/reask/)) - test(/needed_before_hold_race_(release_answer|release_withdraw|decision_hold)$/)' && cargo nextest run -p task-ops --lib -E 'not test(/needed_before_hold_race_(adoption_hold|tree_adopt)$/)' && cargo fmt --all -- --check`
  → exit 0（task-dispatch 32 passed、task-ops 671 passed）。
- 既存の `needed_before_hold_`・reask・decision の試験（新しい 5 つを除く）:
  `cargo nextest run -p task-dispatch -p task-ops --lib -E 'test(/needed_before_hold_|reask|decision/) and not test(/needed_before_hold_race_(release_answer|release_withdraw|decision_hold|adoption_hold|tree_adopt)$/)' --no-fail-fast`
  → exit 0、135 passed（`needed_before_hold_race_credential_resume` を含む）。
- repo health: `python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base "$CELERIS_WU_BASE" --head worktree --policy-version 1`
  → exit 0、verdict pass、new 0・worsened 0（`size.responsibility-growth` は pass）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy -p task-ops -p task-dispatch --tests -- -D warnings`（参考。repo の検査ではない）→ exit 101。落ちたのは基準の commit からある
  2 件（`tests/goal_loop_impl_e2e.rs:1117` の deprecated な `time::format_description::parse`、`tests/human_gates.rs:759` の
  collapsible_if）だけで、この unit の file の指摘は 0 件。
- 範囲 check（計画の `scope: true` の command）→ exit 0。
- `bash scripts/dev/test-affected.sh` は流していない。流せば、直す前に落ちる 5 つの試験で exit 100 になる（統合は直す leaf と同じ段で
  取り込む）。

## 未解決・引き継ぎ

- fix-release: `apply_plan(store, &plan)` の書き込みの transaction の中で解放を判定し直すと、`release_answer` が通り、`release_withdraw`
  の取り消しの `from` が `blocked` になる。`plan_answer`・`plan_withdraw`・`apply_plan` の形を変えるなら、2 つの試験の呼び分けも同じ
  変更で直す。
- fix-decide: `decision_hold` は止めの遷移に決定を出した run の id を求める（`hold_row_by_run` の形）。hook は `worker_decisions` の
  返す直前にある。止めの判定を書き込みの transaction に移した後も、hook が unit の読みの後・決定の書き込みの前に残るように置く
  （`finish_worker_result_with` の中には置かない。repo health の関数の行の悪化になる）。
- fix-adopt: `adoption_hold`・`tree_adopt` の hook は `plan_replan` が呼ぶ `replan_reason`・`prepare_adopt` の中にあるので、書き込みの transaction の中で読む
  形に替えた後も、hook が「読みの後・書き込みの前」に残るように置き直す（読みを transaction の中に移すと、hook は transaction の前の
  候補選びの後になる）。
