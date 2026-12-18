//! クエリ文字列と path の値の解析。未知のキー・重複・型誤り・ULID でない id は 400 `bad_request`（api.md §1.5）。

use std::collections::HashSet;

use serde::de::DeserializeOwned;
use task_core::{Event, TaskId};

use crate::problem::ApiProblem;

pub(crate) struct QueryParams {
    pairs: Vec<(String, String)>,
}

impl QueryParams {
    /// `allowed` 以外のキーがあれば 400。
    pub(crate) fn parse(raw: Option<&str>, allowed: &[&str]) -> Result<Self, ApiProblem> {
        let pairs: Vec<(String, String)> =
            form_urlencoded::parse(raw.unwrap_or_default().as_bytes())
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
        if let Some((key, _)) = pairs.iter().find(|(k, _)| !allowed.contains(&k.as_str())) {
            return Err(ApiProblem::bad_request(format!(
                "unknown query parameter `{key}`"
            )));
        }
        Ok(Self { pairs })
    }

    /// 1 回だけ現れるべきキーの値（重複は 400）。
    pub(crate) fn single(&self, key: &str) -> Result<Option<&str>, ApiProblem> {
        let mut values = self
            .pairs
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_str());
        let first = values.next();
        if values.next().is_some() {
            return Err(ApiProblem::bad_request(format!(
                "query parameter `{key}` must not be repeated"
            )));
        }
        Ok(first)
    }

    /// 複数可のキー（`?k=a&k=b` と `?k=a,b` の両方）。空要素は捨てる。
    pub(crate) fn list(&self, key: &str) -> Vec<&str> {
        self.pairs
            .iter()
            .filter(|(k, _)| k == key)
            .flat_map(|(_, v)| v.split(','))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect()
    }

    pub(crate) fn u64(&self, key: &str) -> Result<Option<u64>, ApiProblem> {
        self.single(key)?
            .map(|v| {
                v.trim().parse::<u64>().map_err(|_| {
                    ApiProblem::bad_request(format!(
                        "query parameter `{key}` must be a non-negative integer"
                    ))
                })
            })
            .transpose()
    }

    pub(crate) fn i64(&self, key: &str) -> Result<Option<i64>, ApiProblem> {
        self.single(key)?
            .map(|v| {
                v.trim().parse::<i64>().map_err(|_| {
                    ApiProblem::bad_request(format!("query parameter `{key}` must be an integer"))
                })
            })
            .transpose()
    }

    pub(crate) fn bool(&self, key: &str) -> Result<Option<bool>, ApiProblem> {
        match self.single(key)? {
            None => Ok(None),
            Some("true" | "1") => Ok(Some(true)),
            Some("false" | "0") => Ok(Some(false)),
            Some(_) => Err(ApiProblem::bad_request(format!(
                "query parameter `{key}` must be true, false, 1 or 0"
            ))),
        }
    }

    pub(crate) fn task_id(&self, key: &str) -> Result<Option<TaskId>, ApiProblem> {
        self.single(key)?.map(parse_task_id).transpose()
    }

    /// `limit`: 省略時 `default`、0 は 400、`max` 超は `max` に丸める。
    pub(crate) fn limit(&self, key: &str, default: usize, max: usize) -> Result<usize, ApiProblem> {
        match self.u64(key)? {
            None => Ok(default),
            Some(0) => Err(ApiProblem::bad_request(format!(
                "query parameter `{key}` must be at least 1"
            ))),
            Some(n) => Ok(usize::try_from(n).unwrap_or(usize::MAX).min(max)),
        }
    }

    /// `types`: `Event` の `type` 名のカンマ区切り。未知の名前は 400。省略（または空）は `None` = 全て。
    pub(crate) fn event_types(&self) -> Result<Option<HashSet<&'static str>>, ApiProblem> {
        let names = self.list("types");
        if names.is_empty() {
            return Ok(None);
        }
        let mut set = HashSet::new();
        for name in names {
            match EVENT_TYPES.iter().find(|known| **known == name) {
                Some(known) => {
                    set.insert(*known);
                }
                None => {
                    return Err(ApiProblem::bad_request(format!(
                        "unknown event type `{name}`"
                    )));
                }
            }
        }
        Ok(Some(set))
    }
}

pub(crate) fn parse_task_id(value: &str) -> Result<TaskId, ApiProblem> {
    value
        .parse::<TaskId>()
        .map_err(|_| ApiProblem::bad_request(format!("`{value}` is not a task id (ULID)")))
}

/// `snake_case` の列挙（`Status` / `TaskKind`）を serde 表現のまま解析する。
pub(crate) fn parse_snake<T: DeserializeOwned>(what: &str, value: &str) -> Result<T, ApiProblem> {
    serde_json::from_value(serde_json::Value::String(value.to_string()))
        .map_err(|_| ApiProblem::bad_request(format!("unknown {what} `{value}`")))
}

/// `Event` の serde の `type` 名（`types` クエリの語彙）。
pub(crate) const EVENT_TYPES: [&str; 93] = [
    "browser_updated",
    // ADR 2026-10-07-worker-no-subagents-no-llm-cli D5: subagent 道具・別 LLM CLI/API の起動の検出。
    "worker_policy_violation",
    // ADR-0080 D4/D5: browser の人待ち（登録依頼・承認）を開いた・解決した（秘密なし）。
    "browser_wait_opened",
    "browser_wait_resolved",
    // ADR-0090 D3: クラスタ job の durable wait（開いた・状態が変わった・終わった）。
    "cluster_job_wait_started",
    "cluster_job_wait_polled",
    "cluster_job_wait_finished",
    "created",
    "transitioned",
    "worker_started",
    "worker_progress",
    "artifact_produced",
    "worker_finished",
    "review_verdict",
    // ADR 2026-11-07-health-review-integration D3.5・D4.3・D4.4: 設計 review の依頼と判定、final review の health の材料。
    "design_review_requested",
    "design_reviewed",
    "health_review_input_built",
    "health_review_input_skipped",
    "review_target_synced",
    "review_target_advanced",
    // ADR-0120 D5: review 前同期の衝突の IntegrationRepair（起票・解消・打ち切り）。
    "integration_repair_scheduled",
    "integration_repair_resolved",
    "integration_repair_exhausted",
    "integration_repair_rollback_pending",
    "approval_requested",
    "approval_decided",
    // Phase F7: 認可元のタスクが終端になり、未決の認可の要求を celeris が取り下げた。
    "approvals_withdrawn",
    "answered",
    "provider_throttled",
    "cluster_unavailable",
    "delegated",
    "question_raised",
    "retried",
    "edited",
    // ADR-0046 D5（Phase 59）: matching が担当を決めた。
    "assigned",
    // ADR-0059 D3（Phase 99）: worktree が切れず `shared` に格下げした。
    "workspace_mode_downgraded",
    // ADR-0062 A（Phase 107）: celeris が保持していた ssh master が明示的な切断を経ずに終了した。
    "cluster_master_exited",
    // ADR-0066 D2（Phase 110b）: 終端タスクの作業場所からビルド生成物を刈った。
    "workspace_pruned",
    // ADR-0069 D5（Phase 114）: run ごとの routing の監査記録。
    "routing_decided",
    // 2026-10-04 多目的 routing ADR §6（Phase 3）: 特徴 snapshot・proxy 要求の trace・run の outcome。
    "routing_features_recorded",
    "routing_request_decided",
    "routing_outcome_recorded",
    // ADR 2026-10-16-mlsys-measure-task-routing: 作成時の task 欄 routing 固定。
    "routing_override_pinned",
    "routing_shadow_recorded",
    // ADR-0072 D5（Phase E1）: run 終了時に確定させた checkpoint。
    "checkpoint_saved",
    // ADR-0072 D5（Phase E2）: 計画の採用（新規または replan）。
    "execution_planned",
    // ADR-0072 D5（Phase E2）: WorkUnit の状態遷移。
    "work_unit_transitioned",
    // ADR-0079 R5b-fix1: 人の replan が done の WorkUnit の spec を上書きした。
    "work_unit_spec_overridden",
    "work_unit_checks_failed",
    // 2026-10-04 統合の検査の進み具合 D1: 段の統合の検査 1 件の開始・終了。
    "integration_check_started",
    "integration_check_finished",
    // 2026-10-04 WU 検査の引き継ぎ: 葉の WU の受け入れ検査 1 件の開始・終了と、draining の旧 instance の手放し。
    "work_unit_check_started",
    "work_unit_check_finished",
    "work_unit_checks_handed_off",
    // ADR-0072 D5/D13（Phase E3）: Complexity Gate の判定。
    "execution_gated",
    // ADR-0072「Phase F6 実装時の決定」: 起票済みの Task の実行の形を人が後から決めた。
    "execution_hint_set",
    // ADR-0074 D6.2（Phase F1）: repair WU を起こしたこと（class・起こした場所）。
    "repair_scheduled",
    // ADR-0074 D4.3（Phase F3）: run 1 件の quota 消費の推定。
    "quota_estimated",
    // ADR-0074 D2.1（Phase F3 途中確認）: `pause_after` を工程の key の集合へ解決した結果。
    "pause_points_resolved",
    // ADR-0074 D2.3（Phase F3 途中確認）: 停止点の工程の統合の後の決定的な途中報告。
    "phase_reported",
    // ADR-0074 D8.1（Phase F4a）: CoS が案件計画を提案した。
    "project_plan_proposed",
    // ADR-0074 D8.2（Phase F4a）: 人が案件計画の提案を採否決定した。
    "project_plan_decided",
    // ADR-0079（Phase R1a）: 再帰的な task の木（型と replay の読みだけ。発行は R1b 以降）。
    "child_task_created",
    "child_adopted",
    "unit_gate_overridden",
    "decision_requested",
    "decision_answered",
    "decision_withdrawn",
    "plan_approval_requested",
    "stall_detected",
    // ADR-0121 D3: root の取り込みを開始できなかった理由。
    "delivery_skipped",
    "delivery_prepare_failed",
    "delivery_prepare_failure_closed",
    "integration_requested",
    "integration_answered",
    "cos_operation",
    // ADR 2026-10-06 D4: モデル catalog の変化（疑似 task の列）。
    "model_catalog_changed",
    // ADR 2026-10-06 model-role-assignments D1: source × 役割の割り当ての変更。
    "model_role_assignment_changed",
    // ADR 2026-10-07-browser-trusted-devices D5: 信頼端末の登録・使用・失効・拒否（疑似 task の列。秘密・hash なし）。
    "trusted_device_registered",
    "trusted_device_used",
    "trusted_device_revoked",
    "trusted_device_rejected",
    "routing_stage_changed",
    "browser_prerequisite_blocked",
    "browser_prerequisite_resumed",
    // ADR 2026-10-11 stranded branches: task の取り込み状態の変化（検出・merge・discard・hold・reopen）。
    "integration_detected",
    "integration_merged",
    "integration_discarded",
    "integration_held",
    "integration_reopened",
    "integration_not_applicable",
    // ADR 2026-11-02-ts-control-layer-boundary 付記 S2-4: compare の記録と領域の mode の変更
    // （後者は `script_domain_events` に書き、task の events には現れない）。
    "script_compare_recorded",
    "script_domain_mode_changed",
];

pub(crate) fn event_type_name(event: &Event) -> &'static str {
    match event {
        Event::HarnessSelected { .. } => "harness_selected",
        Event::LlmRouteSelected { .. } => "llm_route_selected",
        Event::HarnessMigrationUnresolved { .. } => "harness_migration_unresolved",
        Event::CosOperation { .. } => "cos_operation",
        Event::Created { .. } => "created",
        Event::BrowserUpdated { .. } => "browser_updated",
        Event::BrowserWaitOpened { .. } => "browser_wait_opened",
        Event::BrowserWaitResolved { .. } => "browser_wait_resolved",
        Event::BrowserPrerequisiteBlocked { .. } => "browser_prerequisite_blocked",
        Event::BrowserPrerequisiteResumed { .. } => "browser_prerequisite_resumed",
        Event::ClusterJobWaitStarted { .. } => "cluster_job_wait_started",
        Event::ClusterJobWaitPolled { .. } => "cluster_job_wait_polled",
        Event::ClusterJobWaitFinished { .. } => "cluster_job_wait_finished",
        Event::Transitioned { .. } => "transitioned",
        Event::WorkerStarted { .. } => "worker_started",
        Event::WorkerProgress { .. } => "worker_progress",
        Event::WorkerPolicyViolation { .. } => "worker_policy_violation",
        Event::ArtifactProduced { .. } => "artifact_produced",
        Event::WorkerFinished { .. } => "worker_finished",
        Event::ReviewVerdict { .. } => "review_verdict",
        Event::ReviewCommandChecked { .. } => "review_command_checked",
        Event::DesignReviewRequested { .. } => "design_review_requested",
        Event::DesignReviewed { .. } => "design_reviewed",
        Event::HealthReviewInputBuilt { .. } => "health_review_input_built",
        Event::HealthReviewInputSkipped { .. } => "health_review_input_skipped",
        Event::ReviewTargetSynced { .. } => "review_target_synced",
        Event::RequiredChecksEvaluated { .. } => "required_checks_evaluated",
        Event::ReviewTargetAdvanced { .. } => "review_target_advanced",
        Event::ReviewerPassed { .. } => "reviewer_passed",
        Event::ReviewerPassReused { .. } => "reviewer_pass_reused",
        Event::ReviewResyncHalted { .. } => "review_resync_halted",
        Event::ReviewResyncResumed { .. } => "review_resync_resumed",
        Event::HealthFindingsRepeated { .. } => "health_findings_repeated",
        Event::DependentsReopened { .. } => "dependents_reopened",
        Event::DoneReintegrationStarted { .. } => "done_reintegration_started",
        Event::DoneReintegrationDeferred { .. } => "done_reintegration_deferred",
        Event::IntegrateTaskRequested { .. } => "integrate_task_requested",
        Event::IntegrateTaskSettled { .. } => "integrate_task_settled",
        Event::IntegrationRepairScheduled { .. } => "integration_repair_scheduled",
        Event::IntegrationRepairResolved { .. } => "integration_repair_resolved",
        Event::IntegrationRepairExhausted { .. } => "integration_repair_exhausted",
        Event::IntegrationRepairRollbackPending { .. } => "integration_repair_rollback_pending",
        Event::IntegrationDetected { .. } => "integration_detected",
        Event::IntegrationMerged { .. } => "integration_merged",
        Event::IntegrationDiscarded { .. } => "integration_discarded",
        Event::IntegrationHeld { .. } => "integration_held",
        Event::IntegrationReopened { .. } => "integration_reopened",
        Event::IntegrationNotApplicable { .. } => "integration_not_applicable",
        Event::ApprovalRequested => "approval_requested",
        Event::ApprovalDecided { .. } => "approval_decided",
        Event::ApprovalsWithdrawn { .. } => "approvals_withdrawn",
        Event::Answered { .. } => "answered",
        Event::ProviderThrottled { .. } => "provider_throttled",
        Event::ClusterUnavailable { .. } => "cluster_unavailable",
        Event::Delegated { .. } => "delegated",
        Event::QuestionRaised { .. } => "question_raised",
        Event::Retried { .. } => "retried",
        Event::Edited { .. } => "edited",
        Event::Assigned { .. } => "assigned",
        Event::WorkspaceModeDowngraded { .. } => "workspace_mode_downgraded",
        Event::ClusterMasterExited { .. } => "cluster_master_exited",
        Event::WorkspacePruned { .. } => "workspace_pruned",
        Event::TargetSweepRan { .. } => "target_sweep_ran",
        Event::RoutingDecided { .. } => "routing_decided",
        Event::RoutingFeaturesRecorded { .. } => "routing_features_recorded",
        Event::RoutingRequestDecided { .. } => "routing_request_decided",
        Event::RoutingOutcomeRecorded { .. } => "routing_outcome_recorded",
        Event::RoutingOverridePinned { .. } => "routing_override_pinned",
        Event::RoutingShadowRecorded { .. } => "routing_shadow_recorded",
        Event::CheckpointSaved { .. } => "checkpoint_saved",
        Event::ExecutionPlanned { .. } => "execution_planned",
        Event::WorkUnitTransitioned { .. } => "work_unit_transitioned",
        Event::WorkUnitSpecOverridden { .. } => "work_unit_spec_overridden",
        Event::WorkUnitChecksFailed { .. } => "work_unit_checks_failed",
        Event::ExecutionGated { .. } => "execution_gated",
        Event::ExecutionRouted { .. } => "execution_routed",
        Event::ExecutionHintSet { .. } => "execution_hint_set",
        Event::RepairScheduled { .. } => "repair_scheduled",
        Event::QuotaEstimated { .. } => "quota_estimated",
        Event::WorkUnitCommitted { .. } => "work_unit_committed",
        Event::PhaseIntegrated { .. } => "phase_integrated",
        Event::MergeCandidateStale { .. } => "merge_candidate_stale",
        Event::IntegrationCheckStarted { .. } => "integration_check_started",
        Event::IntegrationCheckFinished { .. } => "integration_check_finished",
        Event::WorkUnitCheckStarted { .. } => "work_unit_check_started",
        Event::WorkUnitCheckFinished { .. } => "work_unit_check_finished",
        Event::WorkUnitChecksHandedOff { .. } => "work_unit_checks_handed_off",
        Event::WorkUnitsSerialized { .. } => "work_units_serialized",
        Event::AutoReplanRequested { .. } => "auto_replan_requested",
        Event::ProjectPlanProposed { .. } => "project_plan_proposed",
        Event::ProjectPlanDecided { .. } => "project_plan_decided",
        Event::PlanGateDecided { .. } => "plan_gate_decided",
        Event::PausePointsResolved { .. } => "pause_points_resolved",
        Event::PhaseReported { .. } => "phase_reported",
        Event::ChildTaskCreated { .. } => "child_task_created",
        Event::ChildAdopted { .. } => "child_adopted",
        Event::UnitGateOverridden { .. } => "unit_gate_overridden",
        Event::DecisionRequested { .. } => "decision_requested",
        Event::DecisionAnswered { .. } => "decision_answered",
        Event::DecisionWithdrawn { .. } => "decision_withdrawn",
        Event::PlanApprovalRequested { .. } => "plan_approval_requested",
        Event::StallDetected { .. } => "stall_detected",
        Event::ScriptCompareRecorded { .. } => "script_compare_recorded",
        Event::ScriptDomainModeChanged { .. } => "script_domain_mode_changed",
        Event::DeliveryPrepareFailed { .. } => "delivery_prepare_failed",
        Event::DeliveryPrepareFailureClosed { .. } => "delivery_prepare_failure_closed",
        Event::DeliverySkipped { .. } => "delivery_skipped",
        Event::KnowledgeCurationApplied { .. } => "knowledge_curation_applied",
        Event::IntegrationRequested { .. } => "integration_requested",
        Event::IntegrationAnswered { .. } => "integration_answered",
        Event::ModelCatalogChanged { .. } => "model_catalog_changed",
        Event::ModelRoleAssignmentChanged { .. } => "model_role_assignment_changed",
        Event::TrustedDeviceRegistered { .. } => "trusted_device_registered",
        Event::TrustedDeviceUsed { .. } => "trusted_device_used",
        Event::TrustedDeviceRevoked { .. } => "trusted_device_revoked",
        Event::TrustedDeviceRejected { .. } => "trusted_device_rejected",
        Event::RoutingStageChanged { .. } => "routing_stage_changed",
    }
}

#[cfg(test)]
#[path = "query/tests.rs"]
mod tests;
