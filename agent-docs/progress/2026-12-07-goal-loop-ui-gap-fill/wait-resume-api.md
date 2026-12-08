---
title: goal-loop gap-fill wait-resume-api — summary.waiting.resume_note（監査の欠け G3 の API 側）
tasks: [01M986524ETY7WJGNZVBB27CE8]
status: done
updated: 2026-12-07
---
# goal-loop gap-fill wait-resume-api — summary.waiting.resume_note（監査の欠け G3 の API 側）

完了日: 2026-12-07

監査表（[2026-12-07-goal-loop-ui-path](../2026-12-07-goal-loop-ui-path.md)）の行 6 (a)「blocked の理由と再開条件」の欠け G3 のうち、
API 側だけを足した。画面の表示は WU controller-panel が持つ。設計は
[ADR 2026-12-07-controller-wait-resume-note](../../adr/2026-12-07-controller-wait-resume-note.md)。

## 実装前 brief
1. 根本原因: 再開の条件の文が task-dispatch の `dispatcher/project_resume.rs` の `resume_note`（`pub(crate)`）にだけあり、
   task-ops の view（`project_controller_view.rs`）は依存の向きで呼べない。症状は `GET …/controller` の `summary.waiting` に文が無いこと。
2. 責務 owner: 文は task-core の `project_wake.rs`（`ControllerWaitReason` の隣）、`summary.waiting` の組み立ては task-ops の `summary`。
3. 既存の再利用先: 同じ文の関数（文面は変えずに移した）、view の `json_kind`、task-api の `project_controller.rs` の summary の試験。
4. 選択肢: (a) task-core に移す（採用。両方が依存する層）、(b) task-ops に写す（不採用。同じ文が 2 か所）、
   (c) task-ops を task-dispatch に依存させる（不採用。依存が逆向きで循環）。
5. 新しい状態・分岐・fallback・port: DTO の欄 `ControllerWaitReason.resume_note: Option<String>` だけ（state・DB は増やさない）。
6. 撤去対象: task-dispatch の `project_resume::resume_note`（委譲の写しも置かない）。
7. 不変条件: 文の正本は 1 つ、通知の文面は不変、`open_escalation` 以外の判断・空の category・空の文は `None`。
   試験は下の「証拠」の task-ops 2 本と task-api の GET、task-dispatch の goal_loop（通知の文を受信箱の行で読む）。

## 変更
- `goal-loop gap-fill wait-resume-api: resume_note を task-core に移し summary.waiting.resume_note で返す` —
  - `crates/task-core/src/project_wake.rs`: `pub fn resume_note(category) -> &'static str`（旧関数と本文は同一。`diff` で確認）と
    `ControllerWaitReason.resume_note`。
  - `crates/task-dispatch/src/dispatcher/project_resume.rs`: 旧 `resume_note` を消した。`dispatcher/project_wake.rs` の
    `open_escalation` は `task_core::project_wake::resume_note` を呼ぶ。
  - `crates/task-ops/src/project_controller_view.rs`: `wait_resume_note(decision)`（効果が `open_escalation` のときだけ category の文。
    空の category・空の文・他の効果は `None`）を `summary` の `waiting` に入れる。`mod tests` に試験 2 本。
  - `crates/task-api/tests/project_controller.rs`: `guard_budget` の判断の GET で `summary.waiting.resume_note` が `null`。
  - `docs/api/v1/api.md` §3.48b の `waiting` の欄、ADR 2026-12-07-controller-wait-resume-note。
- `ControllerWaitReason` を組む箇所は task-ops の `summary` の 1 か所だけ（`grep -rn "ControllerWaitReason\s*{" crates`）。

### 足した試験（規約 10）
- `project_controller_view::tests::waiting_resume_note_open_escalation_is_the_task_core_text`: 問い（`root_failed`・`objective_change`・
  `guard_ttl`・`guard_same-failure`・`guard_invalid-proposals`）の判断で `summary.waiting.resume_note` が task-core の関数の文と同じ。
- `project_controller_view::tests::waiting_resume_note_is_none_for_wait_guard_budget_and_empty_category`: TS の `wait`・`guard_budget`・
  空の category・pause（最後の判断が `wait`）で `None`。
- 守る不変条件: 画面の文と通知の文が同じ 1 つの関数から出ること、問いでない判断に文が付かないこと。既存の task-api の試験は
  `kind`・`details` しか見ず、task-dispatch の試験は通知の本文しか見ないので、`summary.waiting` の文を検出できなかった。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo nextest run -p task-ops waiting_resume_note` → 2 passed
- `cargo nextest run -p task-api --test project_controller` → 7 passed
- `cargo nextest run -p task-dispatch goal_loop` → 20 passed（2045 skipped）
- `UPDATE_SCHEMA=1 cargo test -p task-api committed_schema_matches_generated` → 1 passed、`git status` で差 0
  （`ProjectControllerView` は api-v1.schema.json に無い）
- `node web/scripts/gen-types.mjs` → `web/api/generated` の差 0
- `cargo fmt --all -- --check` → exit 0
- `cargo clippy --workspace -- -D warnings` → exit 0
- `bash scripts/dev/test-affected.sh` → exit 0（対象 14 crate と web・ts-verify。nextest 9036 passed・36 skipped、doc test 0 failed、web の tsc -b は通り unit は 108 file・777 passed、test-ts-verify は ok、script bundle の SKIP 0 件。終わりに scratch の `.trash-*` の消し残しの `rm: Permission denied` が 3 行出たが exit は 0）

## 未解決
- web の controller panel の手書きの型（`web/features/projects/project-controller-panel.tsx`）は `resume_note` をまだ持たない。表示は
  WU controller-panel（G3 の表示）が足す。

## 提案
- `ControllerWaitReason` を api-v1.schema.json に入れ、panel の手書きの型を生成物に置き換える（今は `ProjectControllerView` が schema に無い）。
