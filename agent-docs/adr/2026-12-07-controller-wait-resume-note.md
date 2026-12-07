---
tasks: [01M986524ETY7WJGNZVBB27CE8]
---
# ADR 2026-12-07: controller の待ちの再開の条件の文を task-core に置き、`GET …/controller` の `summary.waiting.resume_note` で返す

- 日付: 2026-12-07
- 状態: Accepted
- 関係: goal-loop の ui-path（task 01M985CY4Z8ZDXJVP7RJZXHNBE）の監査表
  （[2026-12-07-goal-loop-ui-path](../progress/2026-12-07-goal-loop-ui-path.md)）の欠け G3（行 6 (a)「blocked の理由と再開条件」）の API 側。
  gap-fill（task 01M986524ETY7WJGNZVBB27CE8）の WU wait-resume-api。
- 既存の契約: [ADR 2026-11-04-project-controller](2026-11-04-project-controller.md)（D8・A3 の問いの通知）、
  [ADR 2026-11-05-phase3-p2j](2026-11-05-phase3-p2j.md)（`summary` は画面の写しで判定の入力にしない）、
  [ADR 2026-11-05-phase3-p1g](2026-11-05-phase3-p1g.md)（止まった原因ごとの再開の条件）。

## 背景

- 再開の条件の文（「人が問いに答える（許可・却下）か controller の mode を置き直すまで判断しません。」など）は
  `task-dispatch` の `dispatcher/project_resume.rs` の `resume_note(category)`（`pub(crate)`）にだけあり、問いの通知の本文
  （`dispatcher/project_wake.rs` の `open_escalation`）だけが使っていた。
- `GET …/controller` の `summary.waiting`（task-core の `ControllerWaitReason`、組み立ては task-ops の `project_controller_view.rs`）は
  この文を返さない。task-ops は task-dispatch に依存できない（task-dispatch が task-ops に依存する）ので、view からは呼べない。
- 画面（controller panel）は受信箱の通知を開かないと再開の条件を読めなかった（監査表の行 6 (a)）。

## 決定

- D1 文の正本は task-core の `project_wake::resume_note(category)` の 1 つにする（`ControllerWaitReason` の隣）。文面は変えない。
  task-dispatch の `open_escalation` の通知の本文はこの関数を呼ぶ。task-dispatch の旧い関数は消した（委譲の写しも置かない）。
- D2 `ControllerWaitReason` に `resume_note: Option<String>` を足す。task-ops の `wait_resume_note` が、最後の判断の `effect_json` が
  `open_escalation` のときだけその `category` から D1 の文を入れる。`category` が空、文が空（`guard_budget`。期限は通知の要約が書く）、
  他の効果（TS の `wait` など）は `None`。
- D3 文は画面の写しで、判定の入力にしない。画面は `resume_note` を出すだけで、再開できるかを判定しない
  （ADR 2026-11-04-project-controller D8 の権限の表で判定は daemon が持つ。ADR 2026-11-05-phase3-p2j の「要約は画面の写し」）。
  再開の判定は今までどおり dispatcher の `project_resume.rs`（`classify` と原因ごとの解消の規則）が行う。

## 理由

- task-core は task-dispatch（通知）と task-ops（view）の両方が依存する層で、`ControllerWaitReason` もここにある。同じ文を 2 か所に
  書く（task-ops に写す）と、通知と画面の文がずれうる（規約 2・4）。task-ops を task-dispatch に依存させる案は依存の向きが逆で循環になる。
- 新しい endpoint・集約 API は作らない（ui-path の目的の禁止事項）。既存の `GET …/controller` の `summary.waiting` に 1 欄を足すだけにした。

## 結果

- 試験: task-ops の `project_controller_view::tests::waiting_resume_note_open_escalation_is_the_task_core_text`（問いの判断で
  task-core の関数と同じ文）と `waiting_resume_note_is_none_for_wait_guard_budget_and_empty_category`（`wait`・`guard_budget`・空の
  category・pause は `None`）。task-api の `project_controller.rs` の summary の試験は `guard_budget` の GET で `resume_note` が `null` を見る。
- 文書: `docs/api/v1/api.md` §3.48b の `waiting` の欄。`ProjectControllerView` は `docs/api/v1/api-v1.schema.json` に無いので、schema と
  `web/api/generated` の生成物は変わらない（再生成して差 0）。web の panel の手書きの型と表示は WU controller-panel が足す。
