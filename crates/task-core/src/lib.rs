//! task-core: ドメインモデル、状態機械、イベント、SQLiteストア。
//! DESIGN.md §4-§5.1 のスコープ。LLM呼び出し・サブプロセス起動は行わない（ADR-0001 D2）。

pub mod cos_fallback;
pub mod cos_inbox;
pub mod cos_revision;
pub mod delivery;
mod sqlite_process;
pub use delivery::{
    Delivery, DeliverySkipReason, DeliveryState, PrepareFailure, PrepareFailureCloseReason,
    PrepareFailureClosed,
};
pub mod accounts;
pub mod approval;
pub mod browser;
/// ADR-0102 P4-C: backend の適合・routing・fallback。
pub mod browser_backend;
/// ADR-0099 D3: browser の制御 lease（pause / takeover / resume / stop）の状態機械。
pub mod browser_control;
pub mod browser_control_ops;
/// ADR-0101 D2: Browser Identity（P3-A）の束縛・期限・失効・混入拒否の規則。
pub mod browser_identity;
/// ADR-0102 P4-A: isolated runtime・egress・orphan 回収。
pub mod browser_isolation;
/// ADR-0100 D2: browser の live proxy（P3-B）の ACL と記録の規則。
pub mod browser_live;
/// ADR 2026-10-10-browser-launcher-live-view-frames 付記 2026-10-10b: 揮発 frame と容量 1 の slot。
pub mod browser_live_frame;
/// ADR 2026-10-08-browser-prod-enablement D2: browser 実行の前提（適合台帳）の code と人向けの文。
pub mod browser_prerequisite;
pub mod browser_store;
/// ADR-0080 D4/D5: browser の人待ち（登録依頼・承認）の耐久記録。
pub mod browser_wait;
/// ADR-0090: クラスタ job（PBS / Slurm）の durable wait（`cluster_job_waits`・poll の出力の parser）。
pub mod cluster_job;
pub use browser::{
    AgentBrowserActionPolicy, AllowedOrigin, BrowserAction, BrowserCapability, BrowserDomainMode,
    BrowserPolicyBinding, BrowserPolicyError, BrowserRun, BrowserRunState, BrowserTaskPolicy,
    EffectiveBrowserPolicy,
};
pub mod artifacts;
/// ADR-0130 D4: task branch の target からの behind commits / age（snapshot と純粋規則）。
pub mod behind_target;
pub mod chat;
/// ADR 2026-11-21-chat-discussion-mode D6: chat の引用の型と検査・失効の導出（純粋関数、葉）。
pub mod chat_citation;
pub mod chat_retention;
pub mod chat_revision;
pub mod chat_revision_wire;
/// ADR 2026-10-08 D1・ADR 2026-11-21-chat-discussion-mode D6: CoS の返事に workspace file と引用を付ける。
pub mod chat_workspace_files;
/// ADR-0044 D2（Phase 53）: タスク単位のコメント。
pub mod comment;
pub mod console_action;
// ADR-0131 D1〜D3: 定期実行（cron job）の型と発火時刻の純関数。
pub mod cron;
/// ADR-0079 D7（Phase R1a）: 人への決定の要求の型と検証（純粋）。
pub mod decision;
pub mod delegate;
/// ADR 2026-11-07-health-review-integration D2.4: repo 固有の review 方針（profile `[review]`）の型。
pub mod design_review;
/// ADR-0124: atomic coding task の決定的な直行経路判定。
pub mod direct_route;
/// ADR 2026-11-21-chat-discussion-mode D6: 引いた chat の message の今の事実を読む。
pub mod discussion_citation;
pub mod discussion_exchange;
pub mod discussion_mode;
/// ADR 2026-10-07-build-tmp-hygiene D4.4: ディスク使用率の監視の状態。
pub mod disk_watch;
/// ADR-0072（Phase E1）: Run lifecycle / checkpoint / continuation の純粋な型と関数。
pub mod execution;
/// ADR-0072 D13（Phase E3）: Complexity Gate（atomic/compound の決定的な判定）の純粋な型と関数。
pub mod execution_gate;
/// ADR-0072 D19（Phase E5）: Task 単位の実行メトリクス（純粋関数）。
pub mod execution_metrics;
/// ADR-0072（Phase E2）: ExecutionPlan / WorkUnit のデータモデルと決定的な scheduler の純粋な型と関数。
pub mod execution_plan;
/// ADR-0133 D3: 通知（アプリ内の知らせ。既読と束ね）。`notify`（外部への送り出し）とは別。
pub mod feed;
/// ADR-0046 D3（Phase 59）: ハーネス = 実行契約（`[[harnesses]]`。旧 `[[genres]]` + `[[roles]]`）。
pub mod harness;
pub mod health_inventory;
/// ADR-0040 D4（Phase 47）: celeris のインスタンスの役割（`daemon_instances`）。
pub mod instance;
/// 統合の依頼とその表示用の情報（ADR parallel integration D4）。
pub mod integration_request;
/// ADR-0043 D5（Phase 54）: 変更の取り込みの記録（`task_integrations`）。
pub mod integrations;
pub use integrations::{TaskRepoIntegrationState, TaskRepoIntegrationStatus};
pub mod authority;
/// 根拠表 `routing_evidence` の行（評価 runner が書き、選択器が読む）。
pub mod completion_outcome;
/// ADR-0047（Phase 61）: 知識ベース（front matter・索引・検索・マウント。純粋関数だけ）。
pub mod knowledge;
/// ADR-0047 D4（Phase 62）: 知識整理 run の追跡（`knowledge_runs`）。
pub mod knowledge_run;
/// ADR 2026-10-11: harness 選択と source/model routing の純粋な境界。
pub mod llm_route;
pub mod local_machine;
/// ADR-0046 D5: matching の候補の条件（作成時の作業場所の判定と共用）。
pub mod matching_candidates;
/// ADR-0056 D1 / D4（Phase 78）: MCP サーバーの認証（`mcp_clients`）とログ（`mcp_calls`）。
pub mod mcp;
pub mod message;
mod migration_registry;
pub mod model;
/// ADR-0064 D1（Phase 110a）: `/proc/self/mountinfo` からマウント点のファイルシステム種別・ソースを
/// 引く純関数（DB がネットワーク越し／loop デバイス上にあることを警告するため）。
pub mod mountinfo;
/// ADR-0054 D1（Phase 67）: ノードごとの継続セッション（`node_sessions`）。
pub mod node_session;
pub mod notify;
/// ADR 2026-12-16-objective-decision-loop D2: 目的ごとの CoS の判断の記録と、`adopt` 由来の集合。
pub mod objective_decisions;
pub mod org;
/// ADR 2026-11-22-parent-checkpoint-evaluator D1・D4・D5.2: 親の途中評価の発火・評価の検査・行動の表（純関数、葉）。
pub mod parent_checkpoint;
/// ADR-0074 D2（Phase F3 途中確認）: `PausePolicy` の解決の純粋な型と関数。
pub mod pause;
pub mod plan;
/// ADR-0046 D1（Phase 59）: 組織 = Agent Profile の継承木。
pub mod profile;
/// ADR-0074 D3.3（Phase F4a）: 案件レベルの計画（マイルストーン Task の DAG）の schema と検証。
pub mod project_plan;
pub mod project_retention;
pub mod project_wake;
pub mod provider_source;
pub mod quota;
pub mod report;
/// ADR-0043 D1 / D2（Phase 52）: 案件のリポジトリ（`project_repos`）とタスクの `repos`。
pub mod repos;
pub mod required_checks;
pub mod route_extract;
/// ADR 2026-10-11 task-routing-features D1-D4: deterministic feature and option records.
pub mod route_record;
/// ADR 2026-10-11 D2/D3: pure evidence-based source/model selector and guardrails.
pub mod route_select;
/// 評価 run の試行（付記 2026-10-12 eval-dispatch）。
pub mod routing_eval_trial;
pub mod routing_evidence;
pub mod routing_shadow_history;
/// ADR 2026-11-02-ts-control-layer-boundary 付記 S2: TS 制御層の領域・mode・compare の記録と比較入力の機密除去。
pub mod script_behavior_change;
pub mod script_compare;
/// ADR 2026-11-04-lane-rules-exhaustive-evidence D4: lane_rules 網羅の証拠の型と合否判定（純粋関数）。
pub mod script_exhaustive;
/// ADR 2026-11-02-ts-control-layer-boundary 付記 S5-7: 停止基準の計数と判定（純粋関数）。
pub mod script_guard;
pub mod script_inbox;
pub mod store;
pub mod transition;
/// ADR-0079（Phase R1a）: 再帰的な task 分解の木（`Task.tree`・`[execution.tree]` の上限・深さ）。
pub mod tree;
/// ADR-0079 D11（Phase R4a）: 木の roll-up（純粋関数）。
pub mod tree_metrics;
/// ADR 2026-10-27-unblocks-reopen-on-promotion: 修正 task と待っている task の結び。
pub mod unblocks;
// ADR 2026-10-11-task-wait-reasons: task の待ちの理由（dispatcher と画面が同じ関数を使う）。
pub mod wait;
/// ADR-0043 D4（Phase 52）: リポジトリの中の設定 `.config/celeris/workspace.toml`。
pub mod workspace_config;
pub mod write_set;

pub use accounts::{
    AccountAdapter, AccountCheckResult, AccountPoolSetting, RateLimitObservation, RateWindow,
};
pub use approval::{Approval, ApprovalId, Decision, StandingRule, StandingRuleId};
pub use artifacts::{
    ARTIFACTS_DIR_NAME, SHARED_ARTIFACTS_PREFIX, artifacts_dir_for, artifacts_rel_for,
    owns_workspace, rel_from,
};
pub use comment::{
    CommentAuthorKind, CommentId, MAX_COMMENT_CHARS, PREAMBLE_COMMENTS, TaskComment,
};
pub use console_action::ConsoleAction;
pub use cron::{
    CronCatchUp, CronError, CronJob, CronJobId, CronJobRun, CronJobRunId, CronJobRunUpdate,
    CronOverlap, CronRunOutcome, CronSchedule, CronTaskTemplate, CronTrigger, CronTz, DueFires,
};
pub use delegate::{
    DelegateDep, DelegateError, DelegateTask, DelegationLimits, OnChildFailure, WorkspaceContext,
    downgrade_inherited_remote, materialize_delegated, materialize_delegated_logging,
    validate_each,
};
pub use instance::{DaemonInstance, DaemonMode, InstanceRole, SharedRole};
// ---- ADR-0046 D3（Phase 59）: ハーネスのレジストリ ----
pub use harness::{
    BUILTIN_CONVERSATION, BUILTIN_HARNESSES, BUILTIN_KNOWLEDGE, BUILTIN_PLAN, BUILTIN_REVIEWER,
    BUILTIN_SMOKE, DEFAULT_FALLBACK_TIER, HarnessBudget, HarnessFallback, HarnessFallbackTier,
    HarnessRegistry, HarnessSpec, builtin_harnesses, known_harness_ids,
};
// ---- ADR-0046 D1（Phase 59）: profile の継承木 ----
// `KnowledgeMount` は ADR-0047（Phase 61）の型をそのまま使う（Phase 59 追記）。
pub use profile::resolve as resolve_profile;
pub use profile::{
    BudgetPrefs, CLUSTER_TOOL_PREFIX, COS_ID, COS_NAME, EffectiveProfile, HarnessPrefs, ModelPrefs,
    Permissions, Profile, ProfileError, ProfileRun, ReviewPrefs, TOOL_VOCABULARY, ancestry,
    is_known_tool, is_valid_skill, validate_profile,
};
// ---- ADR-0047（Phase 61）: 知識ベース ----
pub use knowledge::{
    Confidence, Index as KnowledgeIndex, IndexItem as KnowledgeItem, KnowledgeMount, KnowledgeOp,
    KnowledgeUse, KnowledgeUseStore, MountKind, SearchHit as KnowledgeHit, merge_mounts,
};
// ---- ADR-0047 D4（Phase 62）: 知識整理 run の追跡 ----
pub use knowledge_run::{
    KnowledgeRun, KnowledgeRunState, KnowledgeRunSummary, VIA_LANGMEM, via_fallback,
    via_is_fallback,
};
// ---- ADR 2026-11-08-health-enforcement-loop D4.3: health の指摘の往復（event の payload。events.rs の隣） ----
#[path = "model/health_repeat.rs"]
pub mod health_repeat;
pub use health_repeat::HealthRepeatSite;
// ---- ADR-0043 D5（Phase 54）: 変更の取り込み ----
pub use integrations::{IntegrationId, IntegrationMethod, IntegrationState, TaskIntegration};
pub use message::{
    CONVERSATION_GENRE, Message, MessageActionFailure, MessageActionResult, MessageId,
    MessageMetadata, MessageRole, conversation_origin, conversation_title, failure_reply,
    is_conversation, is_milestone_review, milestone_review_of,
};
pub use model::{
    ArtifactRef, AutoReplanSource, BrowserRequirements, Budget, Check, CreatedOrigin, Criterion,
    DEFAULT_PRIORITY, DiscardedVerdict, Event, FailedWorkUnitCheck, GenreSpec, HARNESS_ADAPTERS,
    KeptDependent, KeptReason, Lease, MAX_LABELS, MAX_SKILLS, PRIORITY_LABELS,
    PROGRESS_DETAIL_MAX_BYTES, PhaseCheckResult, PhaseMerged, ProgressFields, ProgressKind,
    ProposedMilestone, RestoredDependent, RoleSpec, RunMetrics, RunRole, Status, Task,
    TaskCategory, TaskId, TaskKind, TaskMode, TaskRequirements, TaskRouting, Tier, TierSource,
    ToolPolicyKind, Usage, WorkerHint, WorkspaceMode, WorkspaceSpec, artifact_entry_description,
    artifact_entry_name, expand_home, home_dir, is_valid_label, normalize_labels, normalize_skills,
    priority_from_label, priority_label, validate_human_checks_have_deliverable,
};
// ---- ADR-0061（Phase 104）: harness routing 基盤（cost 推定・タスク特性ベースの routing）----
pub mod model_catalog;
pub mod model_router;
pub mod pricing;
pub mod routing;
/// ADR 2026-10-07-browser-trusted-devices: ブラウザの信頼できる端末（hash のみ・注入した時計）。
pub mod trusted_device;
pub use pricing::{estimate_cost_usd, output_input_ratio};
pub use provider_source::LlmSourceRef;
pub use routing::{RoutingDecision, RoutingPolicy, RoutingSignals, StaticRoutingPolicy};
// ---- ADR-0043 D1 / D2（Phase 52）: 案件のリポジトリ ----
// ---- ADR-0054 D1（Phase 67）: ノードごとの継続セッション ----
pub use node_session::{NodeSession, SessionKind, WorkUnitSession};
// ---- ADR-0056 D1 / D4（Phase 78）: MCP サーバーの認証とログ ----
pub use disk_watch::{DiskLevel, DiskWatchState};
pub use feed::{
    Notice, NoticeEvent, NoticeId, NoticeKind, NoticeLink, NoticePage, NoticeQuery,
    NoticeRecordOutcome, NoticeTarget, NoticeUnreadCount,
};
pub use mcp::{McpCall, McpClient, McpScope, scopes_from_string, scopes_to_string};
pub use notify::{
    DEFAULT_WEBHOOK_SECRET_ID, MAX_NOTIFY_ATTEMPTS, Notification, NotificationId, NotificationKind,
};
pub use script_inbox::ScriptInboxItem;
pub mod project_brief;
pub mod project_proposal;
pub mod proposal_review;
pub mod proposal_review_wire;
/// ADR 2026-11-23-project-observability-publish D3: publish manifest `celeris.publish-manifest/1` の検査と人だけの署名の状態。
pub mod publish;
pub mod roadmap;
/// ADR 2026-11-21-strategy-evidence-contract: 戦略・仮説・証拠の文書 `celeris.strategy/1` と検証の純関数。
pub mod strategy;
pub mod strategy_critic;
pub mod strategy_reads;
pub mod strategy_ref;
pub use org::{
    Milestone, MilestoneDecision, MilestoneId, MilestoneStatus, OrgError, OrgKind, OrgNode,
    Project, ProjectId, ProjectStatus, assignee_defaults, department_of, is_root_task,
    valid_org_id, validate_upsert,
};
pub use plan::{
    MAX_PLAN_DEPTH, NewTask, NewTaskKind, PlanError, PlanLimits, PlanOutput, fix_harness_artifacts,
    warn_missing_partial_ok,
};
pub use project_brief::{
    ProjectActivity, ProjectBrief, ProjectBriefInput, WaitingOn, WaitingOnKind,
};
// ---- ADR-0074 D3.3（Phase F4a）: 案件レベルの計画（マイルストーン Task の DAG）----
pub use project_plan::{
    MILESTONES_PLAN_LABEL, MILESTONES_REPLAN_LABEL, MilestoneModify, MilestoneSpec,
    PROJECT_PLAN_DELTA_SCHEMA, PROJECT_PLAN_SCHEMA, ProjectPlanDelta, ProjectPlanSpec,
    is_milestones_plan_task, is_milestones_replan_task,
};
pub use report::{
    COMPACTION_ROLE, Report, ReportFilter, ReportId, ReportKind, ReportsLive, support_kind,
};
pub use repos::{
    ProjectRepo, RepoError, RepoId, RepoKind, RepoRef, RepoRun, RepoSync, default_repo_name,
    resolve_task_repos, valid_repo_name,
};
pub use store::{
    BrowserSitePolicy, BrowserSitePolicyDelete, BrowserSitePolicyRecord,
    BrowserSitePolicyReferences, BrowserSitePolicySource, ClientAccess, ClusterConnectionRecord,
    ClusterConnectionStats, ClusterSettings, ConfigEventRow, CredentialVerifyKind, CredentialWait,
    CredentialWaitEnter, CredentialWaitState, CredentialWaitStore, EnterWaitOutcome, EventRow,
    ListFilter, ListOrder, LocalSettings, LocalSettingsEvent, LocalSettingsOverrides, LockCounts,
    NewConfigEvent, OrgDirectory, Page, RootDoneState, RootDoneSummary, SCHEMA_VERSION,
    SqliteStore, StoreError, StoreOptions, TaskQuery, TerminalSessionEvent, TreeAdoption,
    backup_database, event_row_schema_value, integrity_check, is_busy_error, is_readonly_error,
};
pub use transition::{InvalidTransition, Outcome, StateView, Trigger, transition};
// ---- ADR-0072（Phase E1）: Run lifecycle / checkpoint / continuation ----
pub use execution::{
    BudgetKind, CHECKPOINT_MAX_BYTES, CHECKPOINT_MAX_ITEMS, CHECKPOINT_MAX_STRING_CHARS,
    CHECKPOINT_SCHEMA, Checkpoint, CheckpointArtifactRef, CheckpointContext, CheckpointDecision,
    CheckpointEnd, CheckpointFileChange, CheckpointKnownFailure, CheckpointSource,
    CheckpointTestRun, ContinueWhy, FailedCheck, HarnessErrorClass, INTEGRATION_REPAIR_BUCKET,
    INTEGRATION_REPAIR_TITLE, IntegrationRepairExhaustReason, IntegrationRepairSnapshot,
    IntegrationRepairState, IntegrationRepairStatus, MechanicalCheckpoint, RepairClass,
    RepairDecision, RepairScope, RepoState, ReviewRepairHint, ReviewerRepairKind, RunEnd,
    WorkerCheckpointInput, build_integration_repair_objective, build_repair_objective,
    checkpoint_shows_progress, classify_review_failure, count_integration_repairs,
    integration_repair_key, integration_repair_snapshots, integration_repair_status,
    is_integration_repair_unit, looks_like_context_exceeded, merge_checkpoint,
    normalize_conflict_files, parse_worker_checkpoint, truncate_checkpoint,
};
pub use execution_plan::{
    CHILD_DEP_PREFIX, EXECUTION_PLAN_SCHEMA, EXECUTION_PLAN_SCHEMA_V2, ExecutionChildSpec,
    ExecutionLimits, ExecutionPlanRow, ExecutionPlanSpec, INTEGRATE_KEY_PREFIX, NextStep,
    PhaseSpec, PlanOrigin, PlanStatus, PlanValidationError, RunIndexRole, RunIndexStatus, RunRow,
    STAGE_REOPENED_REASON, ValidatedPlan, WorkUnitBlockedReason, WorkUnitBudget, WorkUnitCheck,
    WorkUnitContext, WorkUnitKind, WorkUnitRow, WorkUnitSpec, WorkUnitStatus, child_label,
    dependents_to_block, done_work_unit_overrides, integrate_key, integration_work_unit_specs,
    is_daemon_added_work_unit, materialize_work_units, materialized_order, new_id, newly_ready,
    newly_ready_with, next_work_unit, phase_leaves, phase_ranks, plan_awaits_final_review,
    plan_work_finished, reopened_integration, replan_done_work_units, runnable_work_units,
    same_phase_dependencies_changed, stale_stage_integrations, validate,
};
// ---- ADR-0079（Phase R1a）: plan/3・木・決定の要求 ----
pub use decision::{
    CostOfReversal, DecisionAnswer, DecisionKind, DecisionOption, DecisionOrigin,
    DecisionPathEntry, DecisionRaisedBy, DecisionRequest, DecisionRow, DecisionSpec,
    DecisionStatus,
};
// ---- ADR-0079（Phase R3a）: 決定の回答・効き目・worker の決定 ----
pub use decision::{AnswerError, DecisionEffect, WorkerDecisionBatch, answer_effect};
pub use execution_plan::{
    EXECUTION_PLAN_SCHEMA_V3, PlanContext, PlanUnitSpec, RepoSelector, StageReview, StageSpec,
    UnitContext, effective_needs_decisions, internal_view, is_phased_schema, normalized_decisions,
    validate_with,
};
pub use tree::{
    DepthCounters, LimitHold, LivenessClass, LivenessUnitFacts, NextRun, NodeLiveness,
    NodeLivenessFacts, ParentUnit, PlanApproval, PlanApprovalFacts, RunLimitBreach, StageHint,
    TreeCounters, TreeInfo, TreeLimitKind, TreeLimits, TreeNodeFacts, TreeSnapshot, UnitDeclared,
    UnitGate, UnitGateAction, UnitGateContext, UnitGateReport,
};
pub use tree_metrics::{DepthRollup, RollupMetrics, RollupNodeFacts, SubtreeMetrics};
pub use wait::{
    BackoffCause, CapacityScope, ChildFacts, ChildResolution, HaltState, HaltedSet, HumanGateKind,
    IntegrationWaitCause, PlanStall, TaskWait, UnitWait, WaitFacts, db_waits, dependency_done,
    halt_waits, plan_stall, plan_waits, resolve_children, unit_waits,
};
// ---- ADR 2026-11-11-unit-task-dependencies: unit の `task:<id>` 依存 ----
pub use execution_plan::{
    TASK_DEP_PREFIX, TaskDependencyContext, TaskDependencyError, TaskDependencyRejection,
    is_task_dependency, plan_task_dependencies, task_dependency_errors, task_dependency_id,
    task_dependency_key, unit_task_dependencies,
};
pub use wait::{
    TaskDependencyCause, TaskDependencyFact, TaskDependencyResolution, TaskDependencyWait,
    resolve_task_dependencies,
};
// ---- ADR-0072 D13（Phase E3）: Complexity Gate ----
pub use direct_route::{
    DIRECT_ROUTE_POLICY_VERSION, DirectRouteInputs, Route, RouteDecision, RouteReason,
    evaluate as evaluate_direct_route,
};
pub use execution_gate::{
    EXECUTION_GATE_POLICY_VERSION, EXECUTION_GATE_SCORE_THRESHOLD, ExecutionGateDecision,
    ExecutionGateInputs, ExecutionHintSpec, ExecutionMode, GateMode, GateSignal, GateSource,
    GateThreshold, PlannerConfig, decide as decide_execution_gate,
    decide_at as decide_execution_gate_at, out_of_scope_rule,
};
// ---- ADR-0072 D19（Phase E5）: Task 単位の実行メトリクス ----
pub use execution_metrics::{
    ContinuationMetrics, ContinuationRunTotals, ExecutionMetrics, group_quota_by_work_unit,
    summarize as summarize_execution_metrics, summarize_continuation_runs,
};
// ---- ADR-0074 D4（Phase F3 quota）: quota 消費の推定 ----
pub use quota::{
    QuotaCalibration, QuotaMethod, QuotaRunRecord, QuotaUse, QuotaWindow, QuotaWindowUse,
    WindowSnapshot, aggregate_quota_use, merge_quota_use,
};
// ---- ADR-0074 D2（Phase F3 途中確認）: PausePolicy の解決 ----
pub use pause::{
    PHASE_REPORT_MAX_BYTES, PausePolicy, PauseSource, PhaseReport, PhaseResumeMode, format_wall_ms,
    quota_summary_line, resolve_pause_points, resolve_plan_pause_points, truncate_phase_report,
};

// ---- ADR 2026-10-07（coding harness の既定）: model family と coding の既定 adapter ----
pub mod coding_harness;
pub mod model_family;
pub use coding_harness::{
    AdapterChoice, AdapterPolicy, CodingHarness, coding_harness_default_adapter,
};
pub use model_family::{FamilyBasis, FamilyDecision, ModelFamily, derive_family};
// ---- ADR-0069（Phase 114）: routing の 4 層（lane policy・retry/escalation・監査）----
pub mod decision_log;
pub mod decision_log_export;
#[cfg(test)]
#[path = "decision_log_export_tests.rs"]
mod decision_log_export_tests;
pub mod model_policy;
/// ADR 2026-10-27-eval-request-ledger: 論理要求の台帳の出力の形。
pub mod request_ledger;
pub mod retry_policy;
pub mod routing_audit;
pub mod variant_wire;
pub use model_policy::{
    LANE_POLICY_VERSION, LaneCeiling, LaneDecision, Level, ModelPolicy, RouteFeaturesRef,
    RoutingRecord, RuleMatch, TaskFeatureHints, TaskFeatures, WorkUnitLaneCap, decide_for_task,
    decide_for_work_unit, decide_with, match_rule,
};
pub use retry_policy::{
    AttemptOutcome, AttemptRecord, BudgetState, EscalationAudit, EscalationPolicy,
    EscalationThresholds, RetryDecision, attempt_history_with_interval,
};
pub use routing_audit::{ReviewResult, RoutingAudit, routing_audit};

// ローカル設定の試験は `cargo test -p task-core --lib -- --exact <名前>` で名指しできるよう、
// crate 直下にも同名で置く（本体は各 module の tests）。
#[cfg(test)]
#[test]
fn local_settings_store_roundtrip() {
    store::local_machine::tests::local_settings_store_roundtrip();
}

#[cfg(test)]
#[test]
fn local_settings_audit_event_appended() {
    store::local_machine::tests::local_settings_audit_event_appended();
}

#[cfg(test)]
#[test]
fn task_workspace_root_pin_once() {
    store::local_machine::tests::task_workspace_root_pin_once();
}

#[cfg(test)]
#[test]
fn workspace_root_priority_cli_store_config() {
    local_machine::tests::workspace_root_priority_cli_store_config();
}

/// 生成スキーマ（`value`）とコミット済みの `docs/<rel>` が一致することを見る試験の共通部（ADR-0003 D6）。
/// `UPDATE_SCHEMA=1` で `docs/<rel>` を書き直す。
#[cfg(test)]
pub(crate) fn assert_committed_schema(rel: &str, value: &serde_json::Value) {
    let path = format!("{}/../../docs/{rel}", env!("CARGO_MANIFEST_DIR"));
    let generated = serde_json::to_string_pretty(value).unwrap() + "\n";
    if std::env::var_os("UPDATE_SCHEMA").is_some() {
        std::fs::write(&path, &generated).unwrap();
    }
    let committed = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {path}: {e} (run with UPDATE_SCHEMA=1 to generate)"));
    assert_eq!(
        committed, generated,
        "schema drift: run `UPDATE_SCHEMA=1 cargo test -p task-core`"
    );
}

/// `by`・`actor` が CoS の書いたものか（ADR 2026-10-27-api-principals: 新しい記録は `cos:<thread_id>`、
/// それ以前の追記済み event は `cos`）。
pub fn is_cos_actor(by: &str) -> bool {
    by == "cos" || by.starts_with("cos:")
}

/// daemon 自身が起こした記録の主体（人・operator・MCP・CoS の入口は `Principal::actor`。
/// ADR 2026-10-27-event-principals D2）。
pub const DAEMON_ACTOR: &str = "daemon";

/// `by`・`actor` が API の要求の主体（`human:` / `operator:` / `mcp:` / `cos:` + 名前）か。
pub fn is_principal_actor(by: &str) -> bool {
    ["human:", "operator:", "mcp:", "cos:"]
        .iter()
        .any(|p| by.strip_prefix(p).is_some_and(|rest| !rest.is_empty()))
}

/// `by` が人の主体（`human:` + 名前）か。`operator:`・`mcp:`・`cos` と、主体の規則より前の接頭辞の無い `human` は
/// 人の承認に数えない（ADR 2026-11-21-strategy-evidence-contract D2.2 の 4）。
pub fn is_human_principal(by: &str) -> bool {
    by.strip_prefix("human:")
        .is_some_and(|rest| !rest.is_empty())
}
