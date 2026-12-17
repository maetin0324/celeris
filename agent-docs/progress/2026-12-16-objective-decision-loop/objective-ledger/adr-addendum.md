---
title: objective-decision-loop objective-ledger adr-addendum — 結び付き・adopt 由来の集合・件の指紋・同じ失敗の数え方・再評価の経路を ADR の付記に決める
tasks: [01MA0AD5A8CJNY7HST91Y91X4N]
status: done
updated: 2026-12-16
---
# objective-ledger / adr-addendum: ADR の付記 objective-ledger（A1〜A9）

完了日: 2026-12-16。[ADR 2026-12-16-objective-decision-loop](../../../adr/2026-12-16-objective-decision-loop.md) に節
「## 付記 objective-ledger（2026-12-16）」を足した。code は書いていない。変えたのは ADR とこの記録だけ。

## 決めたこと（付記の要点）

| 項 | 決定 | 名前と鍵の形 |
|---|---|---|
| A1 結び付き | adopt から作る root は起票と同じ transaction で `task_idempotency_keys` に 1 行。書き手は 1 関数（authz-split の `task.create` が呼ぶ）。adopt でない判断・他の案件の判断には結べず、主キーで 1 adopt 1 root。API の claim は `objective:` を 400 で断る。数え始めは最初の結び付き | `task_core::objective_decisions::bind_adopted_root_tx`、鍵 `objective:<project id>:<decision id>`、operation `objective_adopt`（前例 `pc:<project id>:<root key>`・`project_controller.create_root`） |
| A2 数える基準 | 始点は operation `objective_adopt` の行の root。(a) `Task.tree.root_id` が集合の task、(b) `Event::Retried { from }` の `from` が集合の task、を不動点まで足す。費用 = 集合の task の runs、試行数 = 集合の root の数、同時実行枠 = 終端でない集合の root。retry の store の経路は変えない | `task_core::objective_decisions::adopted_lineage` |
| A2 D3 の改め | D3 の「試行数は adopt の行数」「basis が adopt を指す root」を上の数え方に改めた（root を retry で替えても戻らないため） | — |
| A3 件の指紋 | `MatchInput` に `source_key` を足し、`match_item` が指紋を組み立てる。作り手は今の 2 か所だけ | `task_ops::objective_ledger::item_fingerprints`、作り手 `cos_context::with_triage_match`・`cos/inbox.rs::reserved`、候補 `objective_decided`・`objective_reevaluate` |
| A4 同じ失敗 | 数える関数は 1 つ。元は案件の root の `Transitioned { to: Failed }`（wake は controller が off の案件に入らないため）。`project_guard` の 2 段目の loop をこの関数に移す | `task_ops::project_budget::same_failure_count`、署名 `failure_signature(review_failed|root_failed, reason)` |
| A5 再評価 | 最後の判断が hold で、その後に当たりがある鍵。扱い済みは当たりの後の同じ鍵の新しい判断で決め、`last_reviewed` は使わない。経路は facts・triage の候補・cos_review の節「再評価の来た保留」。新しい wake の種類は足さない | `task_ops::objective_ledger::due_reevaluations` |
| A6 evidence | `value` は root の task id か project id | — |
| A7 followup の指紋 | 人の依頼の無い `followups.json` の件 | `followup:<root id の先頭 12 字>:<件名の sha256 の先頭 12 hex>`（`fingerprint_of`） |
| A8 module | 表の読み書きは新しい module。store と dispatcher は module の行数の閾値を超えている。migration は高 risk の class `store` なので設計 review を通す | `task_core::objective_decisions`（D2 の `task_core::store::objective_decisions` を改めた） |
| A9 authz-split へ | CoS の `task.retry` で集合の root を替える操作も述語の門を通す | `goal_guard::check` → `project_budget::self_improvement_within` |

付記に書いた名前は、main（WU の base）の次の場所で確かめた: `task_idempotency_keys`（`crates/task-core/migrations/0094_task_idempotency_keys.sql`）、
`project_controller_create_root`（`crates/task-core/src/store/project_wake.rs`）、`ROOT_KEY_PREFIX`（`crates/task-core/src/project_proposal.rs`）、
`Event::Retried { from, by }`（`crates/task-core/src/model/events.rs`）、`Task.tree.root_id`（`crates/task-core/migrations/0031_task_tree.sql`）、
`MatchInput`・`match_item`（`crates/task-ops/src/triage_match.rs`）、作り手 2 か所（`crates/task-dispatch/src/cos_context.rs`・`crates/task-api/src/cos/inbox.rs`）、
`failure_signature`（`crates/task-ops/src/project_budget.rs`）、同じ失敗の loop（`crates/task-dispatch/src/dispatcher/project_guard.rs`）、
`last_reviewed`・`review_text`（`crates/task-dispatch/src/dispatcher/cos_chat/review.rs`）、API の claim（`crates/task-api/src/handlers/idempotency.rs`）。
`objective_decisions`・`objective_ledger`・`same_failure_count`・`adopted_lineage`・`due_reevaluations`・`item_fingerprints` は main に無く、後続の unit
（store・budget・ledger-read・review-due）が作る。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `grep -c 'bind_adopted_root_tx\|adopted_lineage\|Event::Retried\|same_failure_count\|due_reevaluations\|item_fingerprints' agent-docs/adr/2026-12-16-objective-decision-loop.md` → 1 以上（各名前が付記にある）
- `sh scripts/dev/check-doc-links.sh` → exit 0
- `sh scripts/dev/check-adr-numbers.sh` → exit 0
- `sh scripts/dev/progress-index.sh --check` → exit 0
- `sh "$CELERIS_WU_SCOPE_PATHS"` → ADR とこの記録の 2 path だけ

## 未解決事項
- API の冪等キーの claim は、今も接頭辞 `pc:`（controller の起票の鍵）を断っていない。人が `pc:<project>:…` を名乗ると、Roadmap と
  snapshot が controller の root として読む。この付記は `objective:` だけを断ると決め、`pc:` は変えていない。
- A4 で `project_guard` の数える元を wake から event に替えると、人の変更も再開も無い案件では controller が `off` の間の失敗も数える。
  budget の unit は既存の `project_guard` の同じ失敗の試験が変わらず通ることを確かめる。
- A4 は budget の unit が `crates/task-dispatch/src/dispatcher/project_guard.rs` を変えることを前提にする。その unit の範囲の check に
  この path が無ければ、計画の replan が要る（未確認）。

## 提案
なし
