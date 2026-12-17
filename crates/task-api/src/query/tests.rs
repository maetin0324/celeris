use super::*;
use task_core::{Status, TaskKind};

#[test]
fn unknown_and_repeated_keys_are_rejected() {
    assert!(QueryParams::parse(Some("limit=1&bogus=2"), &["limit"]).is_err());
    let q =
        QueryParams::parse(Some("limit=1&limit=2"), &["limit"]).unwrap_or_else(|_| panic!("parse"));
    assert!(q.single("limit").is_err());
}

#[test]
fn lists_accept_repeated_and_comma_separated_values() {
    let q = QueryParams::parse(Some("status=ready,running&status=done"), &["status"])
        .unwrap_or_else(|_| panic!("parse"));
    assert_eq!(q.list("status"), vec!["ready", "running", "done"]);
    let statuses: Vec<Status> = q
        .list("status")
        .into_iter()
        .map(|s| parse_snake("status", s).unwrap_or_else(|_| panic!("status")))
        .collect();
    assert_eq!(statuses, vec![Status::Ready, Status::Running, Status::Done]);
    assert!(parse_snake::<TaskKind>("kind", "bogus").is_err());
}

#[test]
fn limit_defaults_rejects_zero_and_clamps() {
    let parse =
        |raw: &str| QueryParams::parse(Some(raw), &["limit"]).unwrap_or_else(|_| panic!("parse"));
    assert_eq!(parse("").limit("limit", 100, 500).ok(), Some(100));
    assert!(parse("limit=0").limit("limit", 100, 500).is_err());
    assert!(parse("limit=-1").limit("limit", 100, 500).is_err());
    assert_eq!(parse("limit=9999").limit("limit", 100, 500).ok(), Some(500));
}

#[test]
fn event_types_are_validated_against_the_event_vocabulary() {
    let q = QueryParams::parse(Some("types=transitioned,worker_finished"), &["types"])
        .unwrap_or_else(|_| panic!("parse"));
    let set = q.event_types().ok().flatten().unwrap_or_default();
    assert!(set.contains("transitioned") && set.contains("worker_finished") && set.len() == 2);
    let f5 = QueryParams::parse(
        Some(
            "types=project_plan_proposed,project_plan_decided,phase_reported,pause_points_resolved",
        ),
        &["types"],
    )
    .unwrap_or_else(|_| panic!("parse"));
    let f5_types = f5.event_types().ok().flatten().unwrap_or_default();
    assert_eq!(f5_types.len(), 4);
    for event_type in [
        "project_plan_proposed",
        "project_plan_decided",
        "phase_reported",
        "pause_points_resolved",
    ] {
        assert!(f5_types.contains(event_type), "{event_type}");
    }
    let bad =
        QueryParams::parse(Some("types=nope"), &["types"]).unwrap_or_else(|_| panic!("parse"));
    assert!(bad.event_types().is_err());
}

/// ADR-0079（Phase R1a）: 木の Event の `type` 名が serde の名前・`event_type_name`・`EVENT_TYPES` で一致する。
#[test]
fn tree_event_types_match_their_serde_names() {
    let child = TaskId::new();
    let events = vec![
        Event::ChildTaskCreated {
            plan_id: "p".into(),
            unit_key: "u".into(),
            child_task_id: child,
            depth: 2,
        },
        Event::ChildAdopted {
            plan_id: "p".into(),
            unit_key: "u".into(),
            stage: "s".into(),
            child_task_id: child,
        },
        Event::UnitGateOverridden {
            plan_id: "p".into(),
            unit_key: "u".into(),
            declared: task_core::UnitDeclared::Leaf,
            gate: task_core::ExecutionMode::Compound,
            action: task_core::UnitGateAction::Promoted,
            depth: 2,
            threshold: 7,
            score: 8,
            reason: "compound/score".into(),
        },
        Event::DecisionAnswered {
            id: "d".into(),
            option: "a".into(),
            note: None,
            by: "human".into(),
        },
        Event::DecisionWithdrawn {
            id: "d".into(),
            reason: "r".into(),
        },
        Event::PlanApprovalRequested {
            plan_id: "p".into(),
            reasons: vec!["has_decisions".into()],
        },
        Event::WorkUnitSpecOverridden {
            work_unit_id: "w".into(),
            key: "baseline".into(),
            plan_id: "p".into(),
            plan_version: 2,
            changed_fields: vec!["checks".into()],
        },
        Event::WorkUnitChecksFailed {
            run_id: "r".into(),
            work_unit_id: "w".into(),
            key: "verify".into(),
            cwd: "/ws/t".into(),
            failed: vec![task_core::FailedWorkUnitCheck {
                cmd: "false".into(),
                expect_exit: 0,
                detail: "cmd=\"false\" exit=Some(1) expected=0".into(),
            }],
        },
        Event::IntegrationCheckStarted {
            work_unit_id: "w".into(),
            key: "integrate-p1".into(),
            index: 0,
            total: 2,
            cmd: "cargo test".into(),
            log_path: "/ws/t/integration-checks/integrate-p1/1-0.log".into(),
            started_at: "2026-10-04T00:00:00Z".into(),
        },
        Event::IntegrationCheckFinished {
            work_unit_id: "w".into(),
            key: "integrate-p1".into(),
            index: 0,
            total: 2,
            cmd: "cargo test".into(),
            pass: true,
            exit: Some(0),
            timed_out: false,
            duration_ms: 12,
            health: None,
        },
        Event::StallDetected {
            task_id: child,
            detail: "x".into(),
            reason: String::new(),
            since: String::new(),
            path: Vec::new(),
        },
    ];
    for e in &events {
        let v = serde_json::to_value(e).unwrap_or_default();
        let serde_name = v.get("type").and_then(|t| t.as_str()).unwrap_or_default();
        assert_eq!(serde_name, event_type_name(e));
        assert!(EVENT_TYPES.contains(&serde_name), "{serde_name}");
    }
    assert!(EVENT_TYPES.contains(&"decision_requested"));
}

/// ADR-0090 D3: クラスタ job の wait の Event の `type` 名が serde の名前・`event_type_name`・`EVENT_TYPES` で一致し、
/// `EVENT_TYPES` は重複なく 92 語。
#[test]
fn cluster_job_wait_event_types_match_their_serde_names() {
    use task_core::cluster_job::{
        ClusterJobState, ClusterJobStatus, ClusterJobWait, ClusterJobWaitState, ClusterScheduler,
    };
    let task_id = TaskId::new();
    let status = ClusterJobStatus {
        job_id: "42634".into(),
        state: ClusterJobState::Running,
        exit_status: None,
        raw_state: Some("R".into()),
        scheduling: Vec::new(),
        queued_since: None,
        queue_notified: false,
        poll_failure: None,
    };
    let events = vec![
        Event::ClusterJobWaitStarted {
            wait: Box::new(ClusterJobWait {
                wait_id: "w".into(),
                task_id,
                work_unit_id: None,
                run_id: "r".into(),
                cluster: "sirius".into(),
                scheduler: ClusterScheduler::Pbs,
                jobs: vec!["42634".into()],
                poll_secs: 300,
                timeout_secs: 3600,
                summary: String::new(),
                checkpoint: None,
                created_at: "2026-09-30T00:00:00Z".into(),
                deadline: "2026-09-30T01:00:00Z".into(),
                last_polled_at: None,
                finished_at: None,
                state: ClusterJobWaitState::Waiting,
                last_status: Vec::new(),
            }),
        },
        Event::ClusterJobWaitPolled {
            wait_id: "w".into(),
            jobs: vec![status.clone()],
        },
        Event::ClusterJobWaitFinished {
            wait_id: "w".into(),
            state: ClusterJobWaitState::Satisfied,
            jobs: vec![status],
            detail: String::new(),
        },
    ];
    for e in &events {
        let v = serde_json::to_value(e).unwrap_or_default();
        let serde_name = v.get("type").and_then(|t| t.as_str()).unwrap_or_default();
        assert_eq!(serde_name, event_type_name(e));
        assert!(EVENT_TYPES.contains(&serde_name), "{serde_name}");
    }
    let unique: std::collections::BTreeSet<&str> = EVENT_TYPES.iter().copied().collect();
    assert_eq!(unique.len(), EVENT_TYPES.len());
    assert_eq!(EVENT_TYPES.len(), 93);
}

#[test]
fn review_target_event_types_match_their_serde_names() {
    let repo_id = task_core::RepoId::new();
    let events = [
        Event::ReviewTargetSynced {
            review_run: "review-1".into(),
            repo_id,
            target_ref: "refs/heads/main".into(),
            target_sha: "target".into(),
            before_sha: "before".into(),
            reviewed_sha: "reviewed".into(),
            merge_candidate_sha: "reviewed".into(),
            attempt: 1,
        },
        Event::ReviewTargetAdvanced {
            review_run: "review-1".into(),
            repo_id,
            reviewed_sha: "reviewed".into(),
            target_sha: "advanced".into(),
            attempt: 1,
            discarded: Vec::new(),
        },
    ];
    for event in events {
        let value = serde_json::to_value(&event).unwrap();
        let serde_name = value["type"].as_str().unwrap();
        assert_eq!(serde_name, event_type_name(&event));
        assert!(EVENT_TYPES.contains(&serde_name));
    }
}

/// ADR-0120 D5: IntegrationRepair の Event の `type` 名が serde の名前・`event_type_name`・`EVENT_TYPES` で一致する。
#[test]
fn integration_repair_event_types_match_their_serde_names() {
    let repo_id = task_core::RepoId::new();
    let events = [
        Event::IntegrationRepairScheduled {
            work_unit_id: "wu-1".into(),
            key: "integration-repair-1".into(),
            repo_id,
            target_ref: "refs/heads/main".into(),
            target_sha: "target".into(),
            before_sha: "before".into(),
            conflict_files: vec!["src/a.rs".into()],
            attempt: 1,
        },
        Event::IntegrationRepairResolved {
            work_unit_id: "wu-1".into(),
            repo_id,
            target_sha: "target2".into(),
            reviewed_sha: "reviewed".into(),
            attempt: 1,
        },
        Event::IntegrationRepairExhausted {
            work_unit_id: None,
            repo_id,
            target_sha: "target".into(),
            before_sha: "before".into(),
            attempt: 3,
            reason: task_core::IntegrationRepairExhaustReason::LimitReached,
            rollback_to_sha: None,
            fallback: true,
        },
    ];
    for event in events {
        let value = serde_json::to_value(&event).unwrap();
        let serde_name = value["type"].as_str().unwrap();
        assert_eq!(serde_name, event_type_name(&event));
        assert!(EVENT_TYPES.contains(&serde_name));
    }
}

/// ADR 2026-10-11 stranded branches: task の取り込み状態の Event の `type` 名が serde の名前・`event_type_name`・`EVENT_TYPES` で一致する。
#[test]
fn integration_state_event_types_match_their_serde_names() {
    let repo_id = task_core::RepoId::new();
    let events = [
        Event::IntegrationDetected {
            repo_id,
            branch: "celeris/t1".into(),
            head_sha: "head".into(),
            reason: None,
            actor: "daemon".into(),
        },
        Event::IntegrationMerged {
            repo_id,
            branch: "celeris/t1".into(),
            head_sha: "head".into(),
            actor: "human".into(),
        },
        Event::IntegrationDiscarded {
            repo_id,
            branch: "celeris/t1".into(),
            head_sha: "head".into(),
            reason: "superseded".into(),
            actor: "human".into(),
        },
        Event::IntegrationHeld {
            repo_id,
            branch: "celeris/t1".into(),
            head_sha: "head".into(),
            reason: "wait".into(),
            actor: "human".into(),
        },
        Event::IntegrationReopened {
            repo_id,
            branch: "celeris/t1".into(),
            head_sha: "head".into(),
            reason: None,
            actor: "human".into(),
        },
        Event::IntegrationNotApplicable {
            repo_id,
            branch: "celeris/t1".into(),
            head_sha: "head".into(),
            reason: "remote repository: not checked by the sweep".into(),
            actor: "sweep".into(),
        },
    ];
    for event in events {
        let value = serde_json::to_value(&event).unwrap();
        let serde_name = value["type"].as_str().unwrap();
        assert_eq!(serde_name, event_type_name(&event));
        assert!(EVENT_TYPES.contains(&serde_name), "{serde_name}");
    }
}

#[test]
fn stranded_integration_status_serializes_for_api_clients() {
    let value = serde_json::to_value(task_core::TaskRepoIntegrationStatus::Unintegrated)
        .expect("serialize stranded integration status");
    assert_eq!(value, "unintegrated");
    assert_eq!(
        serde_json::to_value(task_core::TaskRepoIntegrationStatus::NotApplicable).unwrap(),
        "not_applicable"
    );
    assert_eq!(
        task_core::TaskRepoIntegrationStatus::parse("not_applicable"),
        Some(task_core::TaskRepoIntegrationStatus::NotApplicable)
    );
}

/// 2026-10-04 多目的 routing ADR §6（Phase 3）: feature・request・outcome の Event の `type` 名が serde の名前・
/// `event_type_name`・`EVENT_TYPES` で一致する（`EVENT_TYPES` は 92 語）。
#[test]
fn routing_feedback_event_types_match_their_serde_names() {
    use task_core::model_router::feedback::{
        RoutingFeaturesRecord, RoutingOutcome, RoutingRequestRecord,
    };
    let events = [
        Event::RoutingFeaturesRecorded {
            record: Box::new(RoutingFeaturesRecord {
                decision_id: "d1".into(),
                context_version: "routing-context/1".into(),
                features: serde_json::json!({}),
                provenance: Default::default(),
                missing_fields: vec![],
                run_id: None,
                request_id: None,
                stage: None,
            }),
        },
        Event::RoutingRequestDecided {
            record: Box::new(RoutingRequestRecord {
                request_id: "req-1".into(),
                decision_id: "d2".into(),
                parent_decision_id: Some("d1".into()),
                run_id: None,
                attempts: vec![],
                fallback_reason: None,
            }),
        },
        Event::RoutingOutcomeRecorded {
            outcome: Box::new(RoutingOutcome {
                outcome_id: "o1".into(),
                decision_id: "d1".into(),
                run_id: Some("r1".into()),
                request_id: None,
                evaluation_version: "routing-outcome/1".into(),
                supersedes: None,
                acceptance_passed: None,
                review_passed: None,
                failed_criterion_ids: vec![],
                failure_class: None,
                cash_usd: None,
                tokens: None,
                wall_ms: None,
                retries: None,
                reward: None,
            }),
        },
        Event::RoutingOverridePinned {
            routing_override: task_core::route_select::RoutingOverride {
                mode: task_core::route_select::RoutingMode::Fixed,
                lower_policy: None,
                evidence_mode: task_core::route_select::EvidenceMode::Latest,
                evidence_table_id: None,
                online_update: false,
            },
        },
    ];
    for event in events {
        let value = serde_json::to_value(&event).unwrap();
        let serde_name = value["type"].as_str().unwrap();
        assert_eq!(serde_name, event_type_name(&event));
        assert!(EVENT_TYPES.contains(&serde_name), "{serde_name}");
    }
    assert_eq!(EVENT_TYPES.len(), 93);
}

/// ADR 2026-10-07-worker-no-subagents-no-llm-cli D5: `WorkerPolicyViolation` の `type` 名が serde の名前・
/// `event_type_name`・`EVENT_TYPES` で一致し、`kind` は snake_case で出る。
#[test]
fn worker_policy_violation_event_type_matches_its_serde_name() {
    for kind in [
        task_core::ToolPolicyKind::SubagentTool,
        task_core::ToolPolicyKind::LlmCli,
        task_core::ToolPolicyKind::LlmApi,
    ] {
        let event = Event::WorkerPolicyViolation {
            run_id: "r".into(),
            kind,
            tool: "Bash".into(),
            matched: "claude".into(),
            command: "claude -p x".into(),
        };
        let value = serde_json::to_value(&event).unwrap();
        let serde_name = value["type"].as_str().unwrap();
        assert_eq!(serde_name, "worker_policy_violation");
        assert_eq!(serde_name, event_type_name(&event));
        assert!(EVENT_TYPES.contains(&serde_name));
        assert_eq!(value["kind"].as_str().unwrap(), kind.as_str());
    }
}

/// ADR 2026-10-07-browser-trusted-devices D5: 信頼端末の Event の `type` 名が serde の名前・
/// `event_type_name`・`EVENT_TYPES` で一致する。
#[test]
fn trusted_device_event_types_match_their_serde_names() {
    use task_core::trusted_device::{
        TrustedDeviceMethod, TrustedDeviceRejectReason, TrustedDeviceRevokeReason,
    };
    let events = [
        Event::TrustedDeviceRegistered {
            device_id: "d".into(),
            name: "laptop".into(),
            method: TrustedDeviceMethod::Cookie,
            actor: "owner".into(),
            expires_at: 1,
            absolute_expires_at: None,
        },
        Event::TrustedDeviceUsed {
            device_id: "d".into(),
            actor: "owner".into(),
            expires_at: 2,
        },
        Event::TrustedDeviceRevoked {
            device_id: "d".into(),
            actor: "owner".into(),
            reason: TrustedDeviceRevokeReason::Reuse,
        },
        Event::TrustedDeviceRejected {
            device_id: None,
            actor: "owner".into(),
            reason: TrustedDeviceRejectReason::Limit,
        },
    ];
    for event in events {
        let value = serde_json::to_value(&event).unwrap();
        let serde_name = value["type"].as_str().unwrap();
        assert!(serde_name.starts_with("trusted_device_"), "{serde_name}");
        assert_eq!(serde_name, event_type_name(&event));
        assert!(EVENT_TYPES.contains(&serde_name), "{serde_name}");
    }
}

/// ADR 2026-11-02-ts-control-layer-boundary 付記 S2-4: script の 2 つの Event の `type` 名が serde の名前・
/// `event_type_name`・`EVENT_TYPES` で一致する。
#[test]
fn script_compare_event_types_match_their_serde_names() {
    use task_core::script_compare::{
        CompareOutcome, ScriptCompareRecord, ScriptDomain, ScriptMode,
    };
    let events = [
        Event::ScriptCompareRecorded {
            record: Box::new(ScriptCompareRecord {
                domain: ScriptDomain::LaneRules,
                generation: "G".into(),
                isolate_epoch: 1,
                bundle_sha256: "0".repeat(64),
                host_api: "1.0.0".into(),
                call_site: "dispatch_run.decide_lane".into(),
                run_id: None,
                input_digest: "sha256:00".into(),
                input: None,
                input_truncated: false,
                rust: serde_json::json!({}),
                ts: None,
                outcome: CompareOutcome::Unavailable,
                error: None,
                normalized: vec![],
                safety_violations: vec![],
                elapsed_us: 0,
                applied_by: None,
                fallback: None,
                canary_selected: false,
                canary_bps: None,
            }),
        },
        Event::ScriptDomainModeChanged {
            domain: ScriptDomain::RoutePriority,
            from_mode: ScriptMode::Rust,
            to_mode: ScriptMode::Compare,
            from_generation: None,
            to_generation: Some("G".into()),
            version: 1,
            actor: "human:web".into(),
            reason: String::new(),
        },
    ];
    for event in events {
        let value = serde_json::to_value(&event).unwrap();
        let serde_name = value["type"].as_str().unwrap();
        assert_eq!(serde_name, event_type_name(&event));
        assert!(EVENT_TYPES.contains(&serde_name), "{serde_name}");
    }
}

/// ADR 2026-11-07-health-review-integration D3.5・D4.3・D4.4: 設計 review と health の材料の Event の `type` 名が
/// serde の名前・`event_type_name`・`EVENT_TYPES` で一致する。
#[test]
fn health_review_event_types_match_their_serde_names() {
    let plan = task_core::execution_plan::ExecutionPlanSpec::v1("r".into(), Vec::new());
    let events = vec![
        Event::DesignReviewRequested {
            plan_sha256: task_core::execution_plan::plan_sha256(&plan),
            plan: Box::new(plan),
            risk: task_core::design_review::RiskAssessment {
                level: task_core::design_review::RiskLevel::Unknown,
                reasons: vec!["review_policy_unavailable:x".into()],
            },
            policy_sha256: None,
        },
        Event::DesignReviewed {
            plan_sha256: "p".into(),
            review_run: "r".into(),
            pass: true,
            findings: Vec::new(),
        },
        Event::HealthReviewInputBuilt {
            review_run: "r".into(),
            repo_id: "agent-platform".into(),
            target_sha: "a".into(),
            reviewed_sha: "b".into(),
            definition_sha256: "d".into(),
            input: serde_json::json!({}),
        },
        Event::HealthReviewInputSkipped {
            review_run: "r".into(),
            repo_id: "agent-platform".into(),
            reason: "review_policy_absent".into(),
            target_sha: "a".repeat(40),
            reviewed_sha: "b".repeat(40),
            policy: Some(
                serde_json::json!({"source": "unavailable", "changed": false, "files": []}),
            ),
        },
    ];
    for event in events {
        let value = serde_json::to_value(&event).unwrap();
        let serde_name = value["type"].as_str().unwrap();
        assert_eq!(serde_name, event_type_name(&event));
        assert!(EVENT_TYPES.contains(&serde_name), "{serde_name}");
    }
}

// 既存の名前照合試験は配送の新イベントを生成しないため、2種類を直接照合する。
#[test]
fn prepare_failure_inbox_event_types_match_their_serde_names() {
    let events = [
        Event::DeliveryPrepareFailed {
            head: "head".into(),
            release: "release".into(),
            detail: "failed".into(),
        },
        Event::DeliveryPrepareFailureClosed {
            head: "head".into(),
            reason: task_core::PrepareFailureCloseReason::Promoted,
            by: "daemon".into(),
            release: Some("later".into()),
            note: None,
        },
    ];
    for event in events {
        let value = serde_json::to_value(&event).unwrap();
        let serde_name = value["type"].as_str().unwrap();
        assert_eq!(serde_name, event_type_name(&event));
        assert!(EVENT_TYPES.contains(&serde_name), "{serde_name}");
    }
}
