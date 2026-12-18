//! `task-ops`: `celerisctl` の approve/reject/answer/cancel/add/replay の判断と検証、および
//! イベントからの派生ビュー（質問文・answers・prior_review・連続 requeue・バックオフ・Human check の
//! Approval 子の対応など）を 1 か所にまとめる（ADR-0013 D7）。`task-api`（Phase 9b）からも同じ関数を
//! 呼べるようにするための下ごしらえ。
//!
//! 依存は `task-core` のみ（`task-worker` / `task-dispatch` / `tokio` には依存しない）。
//! ワーカープロトコルの型（`task_worker::{PriorReview, Answer}`）への写像は呼び出し側で行う。

pub mod actions;
pub mod add;
pub mod approval;
/// ADR-0080 D4/D5: browser の人待ち（登録依頼・承認）の inbox と照合。
pub mod behind_target;
pub mod browser;
/// ADR-0043 D5（Phase 54）: 変更の取り込み（差分・merge・PR・衝突タスク）の足回り。
pub mod changes;
pub mod comment;
pub mod conversation;
pub mod cos_first_response;
/// ADR 2026-10-27-cron-cos-review: 定期の見直しの入力の一覧の整形。
pub mod cos_review;
pub mod cos_skill_gate;
pub mod cron_jobs;
pub mod daemon;
pub mod decision;
pub mod delegate;
pub mod delivery;
pub mod dep_integration;
pub mod derive;
/// ADR-0044 D7（Phase 57）: 文書（git が正本）の足回り。
pub mod docs;
pub mod docs_maintenance;
pub mod edit;
pub mod error;
/// ADR-0072（Phase E2）: ExecutionPlan の採用（`POST /tasks/{id}/execution-plan` の業務ロジック）。
pub mod execution;
pub mod external_deps;
pub mod followup;
pub mod gate;
pub mod graph;
/// ADR 2026-11-08-health-enforcement-loop D6.6・D6.7: 棚卸しの評価から debt の draft task を起票する。
pub mod health_debt;
pub mod human_inbox;
pub mod inbox;
pub mod integrate_task;
/// ADR-0047（Phase 61）: 知識ベース（`~/.local/share/celeris/knowledge` の Markdown が正本。git・索引・検索・`_inbox`）。
pub mod knowledge;
/// ADR-0131 D10: 日次の知識整理計画を検証し、差分と反映を決定的に作る。
pub mod knowledge_curation;
/// ADR 2026-11-12-knowledge-usage-per-run D4: KB の使われ方の report。
pub mod knowledge_usage;
/// ADR-0044 D6（Phase 55）: 案件・途中目標の中止・一時停止・アーカイブ。
pub mod lifecycle;
/// ADR-0046 D5（Phase 59）: 担当の決定的な選び方（capability matching）。
pub mod matching;
pub mod memory;
pub mod milestone_review;
pub mod notify_feed;
/// ADR 2026-12-16-objective-decision-loop D2・付記 A3・A5: 目的ごとの CoS の判断の読み取りと、受信箱の件との照合。
pub mod objective_ledger;
pub mod op_writes;
/// ADR-0074 D2（Phase F3 途中確認）: 工程の後の途中確認（`awaiting_human`）の判定と人の操作。
pub mod phase_gate;
/// 撤去済みの `POST /plans`（410）の本文の型 `NewPlanSpec` だけを持つ（`task-api` の schema が参照する）。
pub mod plan;
/// ADR-0079 D8（Phase R3b）: root の計画の承認（`awaiting_plan_approval`）の判定と人の操作。
pub mod plan_gate;
pub mod project_budget;
pub mod project_controller_view;
pub mod project_overview;
pub mod project_plan;
pub mod project_snapshot;
/// ADR-0072「Phase F6 実装時の決定」: 起票済みの Task を後から分解の経路に入れる / atomic に戻す。
pub mod regate;
pub mod replay;
pub mod repo_requirement;
pub mod retry;
/// ADR 2026-10-15-root-done-cos-summary: root 完了まとめの対象判定・事実収集・fallback 短文（決定的）。
pub mod roadmap;
pub mod root_done;
/// ADR-0069 D5（Phase 114）: run ごとの routing の監査（担当・harness・lane・model・メトリクス・レビュー）。
pub mod routing_audit;
/// Deterministic, read-only export of routing decisions as training JSONL.
pub mod routing_export;
pub mod routing_outcome;
/// ADR 2026-10-11-llm-source-model-routing-evaluation D3: 段階・根拠表の読み取りと人の段階変更。
pub mod routing_stage;
/// Deterministic scan of completed task branches against their repository default branch.
pub mod stagnation;
pub mod stranded;
pub mod tree;
pub mod tree_adopt;
pub mod tree_plan;
/// ADR-0079 D11（Phase R4a）: 木の閲覧・roll-up の材料・案件の root の合計・段階の子の要約。
pub mod tree_view;
pub mod triage_match;
pub mod unblocks;
pub mod unit_retry;
pub mod unit_task_deps;
pub mod view;
pub mod wait;
pub mod workspace;

pub use error::OpsError;
