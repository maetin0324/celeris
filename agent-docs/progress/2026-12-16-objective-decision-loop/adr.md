---
title: objective-decision-loop adr — 提案ゼロを正常とし、目的ごとに CoS が判断し、採否と実行認可を分ける ADR
tasks: [01M9YC2H3QCA38P82CNKFFED7C]
status: done
updated: 2026-12-16
---
# adr: ADR 2026-12-16-objective-decision-loop を書く

完了日: 2026-12-16。設計だけで、`crates/`・`web/`・`config/` は変えていない。足したのは
`agent-docs/adr/2026-12-16-objective-decision-loop.md` とこの文書。

## 結論（ADR の決定の要点）

- D1（proposal-path）: 提案は CoS の判断の材料。完了のまとめの facts に受け入れ条件ごとの条件の文・合否・証拠と未達点を出し、
  `COS_INSTRUCTION` の (4)「人が次にやること」を消す。`followups.json` は人が頼んだときだけ下書きにする。書式 guide の `## 未解決` を
  `## 未解決事項` に直す。ADR-0038 の「次の提案」の残骸を消す。付記（ADR-0128 D3・root-done-cos-summary・ADR-0009・ADR-0038）は同じ unit。
- D2（objective-ledger）: 目的の鍵 `outcome:|incident:|goal:`。判断は `integrate|adopt|hold|reject|close` と理由・再評価条件。保存先は
  新しい追記専用の表 `objective_decisions`（`project_controller_decisions` と共有しない。共有すると `project_budget::usage_on_day`・
  runaway guard・controller view に「CoS の行を除く」分岐が要るため）。wake の種類も `ProjectAction` も足さない。指紋は既存の鍵。
- D3（objective-ledger）: 述語の owner は `task_ops::project_budget::self_improvement_within`。上限の正本は config の
  `[project_controller.budget]` の 3 欄。未設定は `CapUnset` で止まる。値は人が決める（案 (a)(b)(c)）。
- D4（authz-split）: 門は `goal_guard` の 1 か所（`check` が `basis` の `adopt` と D3 の述語を呼ぶだけ）。延ばす人限定の判定は
  `authority_gate` だけ（`task.create`・`task.accept` → `LaunchRoot`）。I13 は「対象の案件が決まる操作は mode によらず門を通る」に改める。
- D5（question-digest）: `EscalationPacket` の必須欄（`background`・`on_answer`・`objective_key`・`decide_now_reason`・`consequence`・
  `deadline_at`・`on_no_answer`・`urgency`）。集約の時刻は cron の `cos_digest`、未送信は outbox。1 件 1 経路は `cos_notification_routes`
  の UNIQUE。撤去は `select_routes_batch` と root 完了ごとの即時送信。inbox API に `route` を出し、外部の台本は手順で変える。
- D6（skills-v15）: `cos-inbox-triage` 15、policy_version 15、`cos-operator` 14（10〜13 は 01M985CY47M9 が使用）。C の文は消さない。
  C は本番に入っているので切替は 1 回にまとめられず、15 への reload が要る。
- D7: goal-loop 01M9297Q5X48 の Outcome・戦略・controller は読むだけ。衝突は `goal_guard.rs`・migration の番号。
- D8: 運用者の作業（外部の台本・health の確認）と人の作業（config の上限・policy 15・grant は変えない）を分けた。切り戻しは release の
  rollback と config の欄の削除。

## advisory 5 件への答え

ADR の「advisory への答え」の節に書いた（D4 の延ばす場所と I13、D2 の wake と指紋、D5 の集約の状態と fallback、D3 の正本と grant の
関係、D1 の付記の担当と ADR-0038）。

## 検査（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- `sh scripts/dev/check-adr-numbers.sh`: exit 0（`check-adr-numbers: ok (504 files)`）
- `sh scripts/dev/check-doc-links.sh agent-docs/adr/2026-12-16-objective-decision-loop.md`: exit 0（`check-doc-links: ok`）
- ADR 内の Markdown link の対象 19 file の実在: 欠けなし
- `sh "$CELERIS_WU_SCOPE_PATHS"`: exit 0。変えた path は ADR とこの file だけ
- `sh scripts/dev/progress-index.sh --check`: exit 0（`progress-index --check: ok`）
- 実行していないもの: `test-affected.sh`・`cargo clippy`・`cargo fmt`（差分は Markdown 2 file だけ）

## 未解決事項

- 本番の controller の mode・生きている grant・webhook の登録・外部の台本の稼働は未確認のまま（path-table と同じ。token が要る）。
  D4 の門は mode を読まない設計にしたので、mode が分からなくても決定は変わらない。
- D3 の上限の値は人の決定。unit report が本番判断の 1 か所にまとめる。
- migration の番号は実装の unit が main の最後の番号の次を取る（01M985CY47M9 の branch と番号がずれうる）。

## 提案

なし
