---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: repro-stale
status: done
completed: 2026-12-11
---
# WU repro-stale: 外で読んだ unit の行を書き戻す 6 つの writer の再現の試験（直す前に落ちる）

task 01M9E8CT4T25MBRKH0XPH7MZWT の段 unify の再現の unit。ADR-0079 付記（2026-12-10）1. の原則（transaction の外で読んだ unit の行を
書く行の元にしない）に反する 6 つの writer について、直す前に落ちる決定的な試験を置いた（実 LLM・sleep・壁時計なし）。production の
差分は試験の build だけの hook（`#[cfg(test)]`）だけ。基準は `$CELERIS_WU_BASE`。6 つとも入口が見つかったので、`plan_issue` は出していない。

## 試験

形は 6 つで同じ: writer が unit を transaction の外で読んで書く行を組んだ後・書き込みの transaction の前の hook の中で、人の replan
（`PUT /tasks/{id}/execution-plan` と同じ `task_ops::execution::replan`、origin human）がその unit の行を変える。writer の書き込みの後も
replan の変更が残り、replan の遷移の後に writer の遷移が書かれず、replay が一致する（`assert_replay_is_clean`）ことを assert する。
各試験は hook が走ったこと（hook の中で unit がまだ writer に書かれていない状態であることも）と、競合の前の replay が一致することを
先に確かめる。

| w | 試験 | 置き場所 | writer の入口 | hook | hook の中の replan | 見る形 |
|---|---|---|---|---|---|---|
| (a) credential_resume | `needed_before_hold_race_credential_resume_stale` | `needed_before_hold_stale.rs` | `CredentialResumer::process` → `requeue_work_unit` | 既存 `BEFORE_REQUEUE_WRITE` | `blocked(waiting_for_auth)` の y を外す | y は `superseded`。`credential_resumed` の遷移なし |
| (b) promote | `needed_before_hold_race_promote_stale` | 同上 | 人の continue の後の `Dispatcher::wu_dispatch_gate` → `promote_newly_ready` | 既存 `BEFORE_PROMOTE_WRITE` | 段 s2 の `pending` の y を外す | y は `superseded`。`dependency_ready` なし。gate は y を run に渡さない |
| (c) answer_resume | `needed_before_hold_race_answer_resume_stale` | 同上 | 質問の回答の後の `wu_dispatch_gate` の回答の再開 | 既存 `BEFORE_ANSWER_RESUME_WRITE` | `blocked(question)` の y を外す | y は `superseded`。`answer` の遷移なし。gate は y を run に渡さない |
| (d) integration_promote | `needed_before_hold_race_integration_promote_stale` | 同上 | `Dispatcher::on_integration_finished`（合格）→ `finish_phase_integration` | 新 `BEFORE_INTEGRATION_PROMOTE_WRITE` | 段 s2 の `pending` の y を外す | y は `superseded`。`dependency_ready` なし |
| (e) integration_repair | `needed_before_hold_race_integration_repair_stale` | 同上 | `on_integration_finished`（`cargo fmt` の不合格）→ `schedule_integration_check_repair` → `add_integration_repair` | 新 `BEFORE_INTEGRATION_REPAIR_WRITE` | 段 s1 に z を足す（統合 WU を v2 に持ち越して `pending`、依存に z） | 統合 WU は replan の行のまま（`pending`・v2 の `plan_id`・依存に z）。`integration_check_failed` の遷移も repair の行もない |
| (f) settle_external | `needed_before_hold_race_settle_external_stale` | `crates/task-ops/src/external_deps_tests.rs` | `task_ops::external_deps::settle_external`（子 lit が done の `child:lit` の依存） | 新 `BEFORE_SETTLE_WRITE` | `pending` の a を外す | a は `superseded`。`child_done` の遷移なし |

- (a)〜(e) は `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_stale.rs`（`tests/tree_decisions.rs` に mod）。
  (f) の hook は `#[cfg(test)]` で crate の中にしか見えないので、`crates/task-ops/src/external_deps.rs` に `#[cfg(test)] #[path] mod tests`
  を足して `external_deps_tests.rs` に置いた。(f) の計画は v2（`child:<key>` は v2 の計画でしか受けない）で、子 task は
  `parent_id` と印 `child-lit` を持つ done の task として直接作る（git・外部 network なし）。
- (e) は統合 WU を `superseded` にできない（段 s1 には done の x があり、段を消す replan は検証で拒まれる）。そこで replan は段 s1 に
  z を足し、統合 WU を新しい版に持ち越して `pending` に戻し、z に依存させる（ADR-0079 付記「R7-9」）。古い行の書き戻しは、v1 の
  `plan_id` と z を含まない依存で統合 WU を上書きし（段が z を待たずに統合されうる）、古い統合の検査の結果で repair の行を足す。
- 守る不変条件と既存の試験で検出できない理由は各試験の doc と module doc に書いた。要点: `needed_before_hold_race.rs`・
  `needed_before_hold_tick_race.rs` の hook の試験は読みと書きの間に決定の行だけを足して unit の行に触れない（replan を入れると古い行の
  書き戻しが混ざるので外していた）。`needed_before_hold_writers.rs`・`needed_before_hold.rs`・`unit_task_deps.rs`・`task_waits.rs` の
  writer の試験は、読みから書き込みまでの間に他の writer を入れない。外で読んだ行をそのまま書く今の形でも、それらは全て通る。

### hook（production の差分）

- `crates/task-dispatch/src/dispatcher/phase_integration.rs`: `#[cfg(test)] thread_local!` の `pub(crate) static
  BEFORE_INTEGRATION_PROMOTE_WRITE`・`BEFORE_INTEGRATION_REPAIR_WRITE`（`credential_resume.rs` の `BEFORE_REQUEUE_WRITE` と同じ形）。
  `finish_phase_integration` は昇格の行を組んで `unzip` した後・`write_tx` の前、`add_integration_repair` は行を組んだ後・`write_tx` の前に、
  `#[cfg(test)]` の 1 文で取り出して 1 回だけ呼ぶ。
- `crates/task-ops/src/external_deps.rs`: `#[cfg(test)] thread_local!` の `pub(crate) static BEFORE_SETTLE_WRITE` と、昇格の行を `unzip` した
  後・`write_tx` の前の同じ形の 1 文。`#[cfg(test)] #[path = "external_deps_tests.rs"] mod tests;`。
- hook は書き込みの transaction の外で、store の lock を持たずに呼ぶので、中で store に書ける。release build には入らない。
  `work_units.rs`・`credential_resume.rs` の既存の hook はそのまま使い、変えていない。

## 直す前の失敗の出力（提出時の HEAD で実行）

それぞれ単独で実行して exit 100（試験の失敗。build は通る）。(a)〜(e) は `cargo nextest run -p task-dispatch --no-fail-fast -E
'test(/::needed_before_hold_race_<w>_stale$/)'`、(f) は `cargo nextest run -p task-ops --no-fail-fast -E
'test(/::needed_before_hold_race_settle_external_stale$/)'`。

- (a) credential_resume → exit 100。`needed_before_hold_stale.rs:106`: `y stays superseded by the replan committed between the writer's read and its write: [(Blocked, Superseded, "replan v2"), (Blocked, Ready, "credential_resumed")]`、`left: Some(Ready)`・`right: Some(Superseded)`。
- (b) promote → exit 100。同じ行: `[(Pending, Superseded, "replan v2"), (Pending, Ready, "dependency_ready")]`、`left: Some(Ready)`・`right: Some(Superseded)`。
- (c) answer_resume → exit 100。同じ行: `[(Blocked, Superseded, "replan v2"), (Blocked, Ready, "answer")]`、`left: Some(Ready)`・`right: Some(Superseded)`。
- (d) integration_promote → exit 100。同じ行: `[(Pending, Superseded, "replan v2"), (Pending, Ready, "dependency_ready")]`、`left: Some(Ready)`・`right: Some(Superseded)`。
- (e) integration_repair → exit 100。`needed_before_hold_stale.rs:503`: `the integration unit stays as the replan wrote it (pending, carried to v2): [(Running, Pending, "replan v2"), (Running, Pending, "integration_check_failed")]`、`left` は v1 の計画の id、`right` は有効な v2 の計画の id（統合 WU の `plan_id` が古い行で v1 に書き戻された）。
- (f) settle_external → exit 100。`external_deps_tests.rs:265`: `a stays superseded by the replan committed between settle_external's read and its write: [(Pending, Superseded, "replan v2"), (Pending, Ready, "child_done")]`、`left: Some(Ready)`・`right: Some(Superseded)`。

(b)・(c) は、書き戻した `ready` の y を同じ dispatch gate がそのまま run に渡す（最初の版の試験で gate の assert が先に落ちた）。行の
assert を先に置き、gate の assert はその後に置いた。

### 直した後の形の事前確認（commit していない）

試験の後半（遷移が replan の 1 つだけ、replay の一致、(e) の依存と repair の行）が、writer が transaction の中で読んだ行を見て書く形で
通ることを一時的な変更で確かめた。`work_units_apply_judged_tx` の冒頭で、書き換える行ごとに transaction の中の行の状態が writer の
遷移の `from` と違えば何も書かない形にした（藁人形。unify-* の設計ではない）。
`cargo nextest run -p task-dispatch -p task-ops needed_before_hold_race_` → 6 つの `_stale` を含む 17 passed、2 failed。落ちた 2 つ
（task-ops の `needed_before_hold_race_adoption_hold`・`_tree_adopt`）は、同じ unit に 2 つの遷移を積む採用の書き込みを藁人形が飛ばした
ためで、この WU の試験とは関係しない。変更は戻した（`git diff -- crates/task-core` は空）。

## 検査（提出時の HEAD で実行）

基準は `$CELERIS_WU_BASE`。commit は「repro-stale: 外で読んだ unit の行を書き戻す 6 つの writer の needed_before_hold_race_<w>_stale
再現の試験（直す前に落ちる）」とこの file の commit。

- 上の 6 つの単独の実行 → 6 つとも exit 100。
- production の差分（`git diff $CELERIS_WU_BASE -- crates/ ':!*tests*'`）は `phase_integration.rs` と `external_deps.rs` の `#[cfg(test)]` の
  hook と mod の宣言だけ。
- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
- `bash scripts/dev/check-health.sh` → exit 0（`verdict=pass`、new 0・worsened 0・existing 742）。
- `bash scripts/dev/test-affected.sh` → exit 100。冒頭の check-health は pass（new 0・worsened 0）。対象 crate は celeris・
  celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・task-dispatch・task-ops・task-worker で、7301 tests run: 7295 passed、
  6 failed、33 skipped。落ちたのはこの WU の 6 つだけ（直す前に落ちる設計どおり）。web（task-ops の変更が理由）は typecheck（tsc -b）と
  unit 試験（vitest 108 files・777 tests passed、node --test も通過）が通った。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → 変えた path は `phase_integration.rs`・`tests/tree_decisions.rs`・
  `tests/tree_decisions/needed_before_hold_stale.rs`・`crates/task-ops/src/external_deps.rs`・`external_deps_tests.rs` とこの file。

## 未解決・引き継ぎ

- 6 つの試験は unify-dispatch（(a)〜(e)）と unify-ops（(f)）が直すまで落ちる（直す前に落ちる設計どおり）。
- (d) の writer は統合 WU の行（`done`）も外で読んだ行から書く。(d) の試験は y と replay で見ており、統合 WU の `plan_id` の書き戻しは
  replay の不一致として出る（直した後に replay が一致することを求める）。
- 既存の `needed_before_hold_race.rs`・`needed_before_hold_tick_race.rs` の hook の試験は変えていない。
