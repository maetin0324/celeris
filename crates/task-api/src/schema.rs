//! API v1 の JSON Schema（`docs/api/v1/api.md` §7、ADR-0013 D8）。ルートは `ApiV1Schema`（1 フィールド = 1 公開型）。
//! 生成物は `docs/api/v1/api-v1.schema.json` にコミットし、`committed_schema_matches_generated` で一致を確かめる
//! （`UPDATE_SCHEMA=1 cargo test -p task-api` で再生成）。

use schemars::JsonSchema;
use task_core::chat::{
    ChatAttachmentResponse, ChatCheckpointSaved, ChatEventListResponse, ChatMessageEditRequest,
    ChatMessageListResponse, ChatMessageResponse, ChatMessageRetractRequest, ChatOpenThreadRequest,
    ChatPatchThreadRequest, ChatPostMessageRequest, ChatPostMessageResponse, ChatReadThreadRequest,
    ChatReferenceRequest, ChatReferenceResponse, ChatResumeQueueRequest, ChatRunResponse,
    ChatStopRequest, ChatStopResponse, ChatThreadDetailResponse, ChatThreadListResponse,
    ChatThreadResponse, CosOperation,
};
use task_core::{EventRow, Task};
use task_ops::daemon::DaemonSnapshot;
use task_ops::gate::TransitionResult;
use task_ops::graph::Graph;
use task_ops::inbox::Inbox;
use task_ops::plan::NewPlanSpec;
use task_ops::replay::ReplayReport;
use task_ops::retry::RetryResult;
use task_ops::view::{TaskDetail, TaskList};

use crate::approvals::{
    ApprovalDecideBody, ApprovalDecideResult, ApprovalList, StandingRuleCreateBody,
    StandingRuleList,
};
use crate::conversation::{MessageAccepted, MessageList, MessagePostBody};
use crate::memory::MemoryView;
use crate::milestones::{MilestoneDecideBody, MilestoneDecided};
use crate::project_plan::{
    ProjectPlanAccepted, ProjectPlanBody, ProjectPlanDecideBody, ProjectPlanDecided,
};
use crate::types::{
    AccountCheckResponse, AccountList, AccountLoginResult, AccountLoginStart, AccountView,
    AnswerBody, ArtifactList, CancelBody, ClusterConnectResult, ClusterConnectStart,
    ClusterSettingsPutBody, ClusterSettingsView, Clusters, CommentBody, CommentList,
    ConfigEventList, ConfigFieldsView, ConfigPatchBody, ConfigPatchResult, ConfigView, DaemonView,
    DecisionBody, EventsPage, Health, LocalSettingsPutBody, MilestoneCreateBody,
    MilestonePatchBody, OrgCreateBody, OrgList, OrgPatchBody, Problem, ProjectCreateBody,
    ProjectDetail, ProjectList, ProjectPatchBody, ReleasePromoteAccepted, Releases, ReloadResult,
    ReopenBody, RetryBody, RunList, SecretList, SecretPutResult, StreamHeartbeat, StreamHello,
    StreamReset, Timeline,
};

/// コミット済みのスキーマ（`GET /schema` の本体）。
pub const API_V1_SCHEMA_JSON: &str = include_str!("../../../docs/api/v1/api-v1.schema.json");

/// スキーマ生成のルート。
#[derive(JsonSchema)]
pub struct ApiV1Schema {
    pub health: Health,
    pub problem: Problem,
    pub inbox: Inbox,
    /// ADR-0133 D5: human decisions and informational notices.
    pub inbox_items: crate::inbox_notifications::HumanInboxView,
    pub inbox_item: crate::inbox_route::InboxItemView,
    pub inbox_answer: crate::inbox_notifications::InboxAnswerBody,
    pub inbox_answer_result: crate::inbox_notifications::InboxAnswerResult,
    pub integration_list: crate::integrations::IntegrationList,
    pub integration_reason: crate::integrations::ReasonBody,
    pub integration_action_result: crate::integrations::IntegrationActionResult,
    pub notifications: crate::inbox_notifications::NotificationsView,
    pub notifications_unread_count: crate::inbox_notifications::UnreadCountView,
    pub notification_read: crate::inbox_notifications::NoticeReadResult,
    pub notifications_read_all: crate::inbox_notifications::NoticeReadAllResult,
    pub notifications_read_all_body: crate::inbox_notifications::ReadAllBody,
    pub task_list: TaskList,
    pub task_status_counts: task_ops::view::TaskStatusCounts,
    pub task: Task,
    pub task_detail: TaskDetail,
    pub events_page: EventsPage,
    pub run_list: RunList,
    /// 2026-10-04 統合の検査の進み具合 D3: `GET /tasks/{id}/work-units/{wu_id}/check-log`。
    pub work_unit_check_log: crate::types::WorkUnitCheckLog,
    pub artifact_list: ArtifactList,
    pub graph: Graph,
    pub new_task: crate::handlers::tasks::NewTaskBody,
    pub new_plan: NewPlanSpec,
    pub decision: DecisionBody,
    pub answer: AnswerBody,
    pub cancel: CancelBody,
    pub transition_result: TransitionResult,
    /// Phase 31（実機の事故、2026-09-18）: `POST /tasks/{id}/retry` の要求本文と応答。
    pub retry: RetryBody,
    pub retry_result: RetryResult,
    /// ADR-0072「Phase F6 実装時の決定」: `POST /tasks/{id}/execution/decompose` の要求本文と応答。
    pub execution_decompose: task_ops::regate::DecomposeRequest,
    pub execution_decompose_result: task_ops::regate::DecomposeResult,
    pub replay_report: ReplayReport,
    pub reload: ReloadResult,
    pub clusters: Clusters,
    /// ADR-0032 D5: `POST /clusters/{id}/connect` と `POST /clusters/{id}/connect/code` の応答。
    pub cluster_connect_start: ClusterConnectStart,
    pub cluster_connect_result: ClusterConnectResult,
    /// ADR-0059 D6: `PUT /clusters/{id}/settings` の要求本文と応答。
    pub cluster_settings_put: ClusterSettingsPutBody,
    pub cluster_settings: ClusterSettingsView,
    /// ADR 2026-10-14-local-machine-settings D4: `PUT /clusters/local/settings` の要求本文（応答は `LocalMachineView`）。
    pub local_settings_put: LocalSettingsPutBody,
    /// ADR 2026-10-22-dynamic-config: `GET/PATCH /config/fields` と `GET /config/events`。
    pub config_fields: ConfigFieldsView,
    pub config_patch: ConfigPatchBody,
    pub config_patch_result: ConfigPatchResult,
    pub config_events: ConfigEventList,
    /// Phase 20（ADR-0030）: GUI から預かる秘密（API キー等）。`GET /secrets` と `PUT /secrets/{id}` の応答。
    pub secrets: SecretList,
    pub secret_put: SecretPutResult,
    /// Phase 13（ADR-0024）: Claude アカウントのプール。
    pub account_list: AccountList,
    pub account: AccountView,
    pub account_check: AccountCheckResponse,
    pub account_login_start: AccountLoginStart,
    pub account_login_result: AccountLoginResult,
    /// Phase 23（ADR-0033 D1）: 組織（一つ、役割の木）。
    pub org_list: OrgList,
    pub org_create: OrgCreateBody,
    pub org_patch: OrgPatchBody,
    pub browser_settings_patch: crate::org_write::BrowserSettingsPatch,
    /// Phase 23（ADR-0033 D2）: 案件と途中目標。
    pub project_list: ProjectList,
    pub project_create: ProjectCreateBody,
    pub project_patch: ProjectPatchBody,
    pub project_detail: ProjectDetail,
    /// ADR 2026-10-27-project-brief: `PUT /projects/{id}/status` の本文と応答。
    pub project_brief_put: task_core::ProjectBriefInput,
    pub project_brief: task_core::ProjectBrief,
    pub milestone_create: MilestoneCreateBody,
    pub milestone_patch: MilestonePatchBody,
    /// Phase 41（ADR-0038 D2）: 途中目標の判定（`POST /milestones/{id}/decide`）。
    pub milestone_decide: MilestoneDecideBody,
    pub milestone_decided: MilestoneDecided,
    /// Phase 55（ADR-0044 D6）: 案件・途中目標の中止・一時停止・アーカイブの応答。
    pub project_lifecycle: task_ops::lifecycle::ProjectLifecycle,
    pub milestone_lifecycle: crate::lifecycle::MilestoneLifecycle,
    /// ADR-0079 D13（Phase R5a）: `POST /tasks/{id}/pause|resume` の応答（task の subtree の一時停止）。
    pub task_pause: task_ops::lifecycle::TaskPauseResult,
    /// GUI 監査対応 Phase 29（ADR-0033 D4 追記）: 分解を起こす（`POST /projects/{id}/plan`）。
    pub project_plan: ProjectPlanBody,
    pub project_plan_accepted: ProjectPlanAccepted,
    /// ADR-0074 D3.3（Phase F4a (c)）: `POST /projects/{id}/project-plan/{version}/decide`。
    pub project_plan_decide: ProjectPlanDecideBody,
    pub project_plan_decided: ProjectPlanDecided,
    /// GUI 監査対応 Phase 29 / H3（ADR-0033 D6）: 記憶を読む（`GET /org/{id}/memory`）。
    pub memory: MemoryView,
    /// Phase 25（ADR-0033 D3）: 報告（生成は決定的、圧縮は別 run）。
    pub report_list: crate::reports::ReportList,
    pub report_detail: crate::reports::ReportDetail,
    /// Phase 24（ADR-0033 D4）: 対話（`POST /org/{id}/messages` と `GET /org/{id}/messages`）。
    pub message_post: MessagePostBody,
    pub message_accepted: MessageAccepted,
    pub message_list: MessageList,
    /// Phase 26（ADR-0033 D5）: 認可（`GET /approvals` と `POST /approvals/{id}/decide`）。
    pub approval_list: ApprovalList,
    pub approval_decide: ApprovalDecideBody,
    pub approval_decide_result: ApprovalDecideResult,
    /// Phase 26（ADR-0033 D5）: 永続の認可（`GET /standing-rules` と `POST /standing-rules`）。
    pub standing_rule_list: StandingRuleList,
    pub standing_rule_create: StandingRuleCreateBody,
    /// Phase 39（ADR-0037 D4）: 通知（Discord）。`GET /notify` と `POST /notify/test` の応答。
    pub notify: crate::notify::NotifyView,
    pub notify_test: crate::notify::NotifyTestResult,
    /// Phase 48（ADR-0040 D6）: リリース。`GET /releases` と `POST /releases/{sha12}/promote` の応答。
    pub releases: Releases,
    pub release_promote: ReleasePromoteAccepted,
    /// ADR 2026-10-04-release-notes: `GET /releases/{sha12}/promotion-preview` と `GET /deliveries`。
    pub release_promotion_preview: crate::types::ReleasePromotionPreview,
    #[serde(flatten)]
    pub delivery: DeliverySchema,
    /// Phase 52（ADR-0043 D1 / D6）: 案件のリポジトリと、タスクの作業ツリーの閲覧。
    pub repo_list: crate::types::RepoList,
    pub repo_create: crate::types::RepoCreateBody,
    pub repo_patch: crate::types::RepoPatchBody,
    pub tree: crate::types::TreeView,
    pub tree_file: crate::types::TreeFileView,
    // ---- ADR-0044 B1（Phase 53）: 編集・コメント・再開・タイムライン ----
    /// ADR-0044 D1: `PATCH /tasks/{id}` の本文と応答。
    pub task_edit: crate::handlers::task_actions::TaskPatchBody,
    pub task_edit_result: task_ops::edit::EditResult,
    /// ADR-0044 D2: コメント（`GET`/`POST /tasks/{id}/comments`）と再開（`POST /tasks/{id}/reopen`）。
    pub comment: CommentBody,
    pub comment_list: CommentList,
    pub comment_result: task_ops::comment::CommentResult,
    pub reopen: ReopenBody,
    /// ADR-0044 D5: `GET /tasks/{id}/timeline`。
    pub timeline: Timeline,
    /// ADR-0069 D5: `GET /tasks/{id}/routing`。
    pub task_routing: crate::types::TaskRoutingView,
    /// Phase 54（ADR-0043 D5）: 変更の取り込み（差分・merge・PR・衝突タスク）。
    pub changes: crate::types::ChangesView,
    pub change_diff: crate::types::ChangeDiffView,
    pub integrate: crate::types::IntegrateBody,
    pub integrate_result: crate::types::IntegrateResult,
    pub project_integrations: crate::types::ProjectIntegrations,
    /// Phase 57（ADR-0044 D7）: 文書（git が正本）。ツリー・ページ・編集・用意・昇格。
    pub docs_tree: crate::docs::DocsTree,
    pub doc_page: crate::docs::DocPage,
    pub doc_page_put: crate::docs::DocPagePutBody,
    pub doc_page_result: crate::docs::DocPageResult,
    pub docs_init: crate::docs::DocsInitResult,
    pub artifact_promote: crate::docs::ArtifactPromoteBody,
    /// Phase 61（ADR-0047 D3 / D5）: 知識ベース。ツリー・ページ・編集・`_inbox`。
    pub knowledge_tree: crate::knowledge::KnowledgeTree,
    pub knowledge_page: crate::knowledge::KnowledgePage,
    pub knowledge_page_put: crate::knowledge::KnowledgePagePutBody,
    pub knowledge_page_result: crate::knowledge::KnowledgePageResult,
    pub knowledge_inbox: crate::knowledge::KnowledgeInbox,
    // ADR 2026-10-05 cos-chat-home D4: `GET /knowledge/inbox/{id}`（pin された添付の provenance つき）。
    pub knowledge_candidate: crate::knowledge::KnowledgeCandidate,
    pub knowledge_accept: crate::knowledge::KnowledgeAcceptBody,
    pub knowledge_reject_result: crate::knowledge::KnowledgeRejectResult,
    // ADR 2026-10-07 cos-live-fixes D2: `POST /knowledge/inbox`（候補の作成。CoS は `knowledge.record`）。
    pub knowledge_record: crate::knowledge::KnowledgeRecordBody,
    pub knowledge_record_result: crate::knowledge::KnowledgeRecordResult,
    pub daemon: DaemonView,
    pub config: ConfigView,
    pub stream_hello: StreamHello,
    pub stream_event: EventRow,
    pub stream_daemon: DaemonSnapshot,
    pub stream_heartbeat: StreamHeartbeat,
    pub stream_reset: StreamReset,
    /// Phase 65（ADR-0053 D4）: `GET /llm/sources`（API と型のみ。GUI 表示は Phase 66）。
    pub llm_sources: crate::types::LlmSourcesView,
    pub harnesses: Vec<crate::types::HarnessView>,
    // `HarnessRuleView` is not listed: it stays in `$defs` through `HarnessView` (the root's field count is repo
    // health `size.responsibility-growth`; ADR 2026-11-23-project-observability-publish D2 adds `chat_proposal_review`).
    pub harness_candidate: crate::types::HarnessCandidateView,
    /// ADR 2026-10-11-llm-source-model-routing-evaluation D3: `GET`/`POST /routing/stages` と `GET /routing/evidence`。
    pub routing_stages: task_ops::routing_stage::RoutingStageList,
    pub routing_stage: task_ops::routing_stage::RoutingStageView,
    pub routing_stage_change: crate::routing_stage::RoutingStageChangeBody,
    pub routing_evidence: task_ops::routing_stage::RoutingEvidenceList,
    /// ADR 2026-11-02-ts-control-layer-boundary 付記 S2-5: `GET /script/domains` と `PUT /script/domains/{domain}/mode`。
    pub script_domains: crate::script_domains::ScriptDomainList,
    pub script_domain_mode_body: crate::script_domains::ScriptDomainModeBody,
    pub script_domain_mode_result: crate::script_domains::ScriptDomainModeResult,
    /// 付記 S5-1・S5-4: generation の一覧・登録・退役と、script-guard の停止の解除。
    // `ScriptGenerationView` is not listed: it stays in `$defs` through `ScriptGenerationList.generations` (the root's
    // field count is repo health `size.responsibility-growth`; ADR 2026-11-23-project-observability-publish D1 adds `project_overview`).
    pub script_generations: crate::script_generations::ScriptGenerationList,
    pub script_generation_register_body: crate::script_generations::ScriptGenerationRegisterBody,
    pub script_generation_retire_body: crate::script_generations::ScriptGenerationRetireBody,
    pub script_guard_clear_body: crate::script_domains::ScriptGuardClearBody,
    pub script_guard_clear_result: crate::script_domains::ScriptGuardClearResult,
    /// ADR 2026-11-04-lane-rules-exhaustive-evidence D7: lane_rules 網羅の起動と証拠の一覧。
    pub script_exhaustive_run_body: crate::script_exhaustive::ScriptExhaustiveRunBody,
    pub script_exhaustive_run: task_core::script_exhaustive::ScriptExhaustiveRun,
    pub script_exhaustive_run_list: crate::script_exhaustive::ScriptExhaustiveRunList,
    /// ADR 2026-11-03-ts-intended-behavior-change D4: 方針改善の仕様の一覧・承認・取り消し。
    pub script_behavior_changes: crate::script_behavior_changes::ScriptBehaviorChangeList,
    pub script_behavior_change_approve_body:
        crate::script_behavior_changes::ScriptBehaviorChangeApproveBody,
    pub script_behavior_change_approve_result:
        crate::script_behavior_changes::ScriptBehaviorChangeApproveResult,
    pub script_behavior_change_revoke_body:
        crate::script_behavior_changes::ScriptBehaviorChangeRevokeBody,
    pub script_behavior_change_revoke_result:
        crate::script_behavior_changes::ScriptBehaviorChangeRevokeResult,
    /// Phase 78（ADR-0056 D4）: `GET /mcp/clients` と `GET /mcp/calls?client=`。
    pub mcp_clients: crate::mcp_admin::McpClientsView,
    pub mcp_calls: crate::mcp_admin::McpCallsView,
    /// Phase 82（ADR-0056 D3 続き）: skills を GUI から見る・作る・mount する。
    pub skill_list: crate::skills::SkillList,
    pub skill_detail: crate::skills::SkillDetailView,
    pub skill_put: crate::skills::SkillPutBody,
    pub skill_put_result: crate::skills::SkillPutResult,
    pub org_skill_mount: crate::skills::OrgSkillMountBody,
    /// ADR-0072 D14（Phase E2）: `POST`/`GET /tasks/{id}/execution-plan`。
    pub execution_plan: crate::types::ExecutionPlanView,
    pub execution_plan_create: task_core::ExecutionPlanSpec,
    /// ADR-0072 D19（Phase E5）: `GET /tasks/{id}/execution` と `GET /metrics/execution`。
    pub task_execution: crate::types::TaskExecutionView,
    /// 計画と unit への人の操作。
    #[serde(flatten)]
    pub plan_operations: PlanOperationsSchema,
    pub execution_metrics: crate::types::ExecutionMetricsSummary,
    /// ADR-0075 D6（Phase G1）: `GET /metrics/scratch`（`celerisctl scratch status --json` と同じ `celeris.scratch-status/1`）。
    pub metrics_scratch: task_ops::daemon::ScratchStatus,
    // ---- ADR-0080 D5: browser の人待ち（登録依頼・承認）。秘密は応答に現れない ----
    /// `POST /tasks/{id}/browser/requests` の本文と応答。
    pub browser_request: task_core::browser_wait::NewBrowserWait,
    pub browser_request_result: crate::browser::BrowserRequestResult,
    /// `GET /tasks/{id}/browser/waits` と `GET /browser/waits`。
    pub browser_wait_list: crate::browser::BrowserWaitList,
    pub browser_pending_list: crate::browser::BrowserPendingList,
    /// `POST .../credential`（秘密は broker にだけ渡す）・`.../registered`・`.../decision`・`.../revoke`。
    pub browser_credential: crate::browser::BrowserCredentialBody,
    pub browser_registered: crate::browser::BrowserRegisteredBody,
    pub browser_decision: crate::browser::BrowserDecisionBody,
    pub browser_revoke: crate::browser::BrowserRevokeBody,
    pub browser_wait_result: crate::browser::BrowserWaitResult,
    /// human attestation の `payload`（署名対象の JSON）。
    pub browser_attestation_claims: crate::browser::AttestationClaims,
    /// ADR 2026-10-07-browser-trusted-devices: `/browser/trusted-devices` の本文・応答と assertion の claims。
    pub trusted_device_register: crate::browser_trusted_devices::TrustedDeviceRegisterBody,
    pub trusted_device_verify: crate::browser_trusted_devices::TrustedDeviceVerifyBody,
    pub trusted_device_result: crate::browser_trusted_devices::TrustedDeviceResult,
    pub trusted_device_list: crate::browser_trusted_devices::TrustedDeviceList,
    pub trusted_device_revoke_result: crate::browser_trusted_devices::TrustedDeviceRevokeResult,
    pub trusted_device_claims: crate::browser_trusted_devices::DeviceClaims,
    /// ADR 2026-10-08-browser-prod-enablement D3: `/browser/site-policies` の本文・応答。
    pub site_policy_put: crate::browser_site_policies::SitePolicyPutBody,
    pub site_policy_put_result: crate::browser_site_policies::SitePolicyPutResult,
    pub saved_credential_list: crate::browser_credentials::SavedCredentialList,
    pub site_policy_list: crate::browser_site_policies::SitePolicyList,
    /// ADR-0079 D7（Phase R3a）: `GET /decisions`・`GET /tasks/{id}/decisions` の応答、
    /// `POST /decisions/{id}/answer`・`revise` の本文、`withdraw` の本文、3 つの操作の応答。
    pub decision_list: task_ops::decision::DecisionList,
    pub decision_answer: task_ops::decision::DecisionAnswerBody,
    pub decision_withdraw: task_ops::decision::DecisionWithdrawBody,
    pub decision_outcome: task_ops::decision::DecisionOutcome,
    /// ADR 2026-11-23-project-observability-publish D3: `GET /tasks/{id}/publish/{manifest_id}`。
    pub publish_manifest: crate::publish::ManifestView,
    /// D1: `GET /projects/{id}/overview`（`celeris.project-overview/1`、読み取り専用）。
    pub project_overview: task_ops::project_overview::ProjectOverview,
    /// ADR-0079 D11（Phase R4a）: `GET /tasks/{id}/task-tree`（木と roll-up）。
    pub task_tree: task_ops::tree_view::TaskTreeView,
    /// ADR-0131 D5: 定期実行（cron job）。作成・更新の本文、job（一覧・詳細）、履歴、手動実行の応答。
    pub cron_job_create: crate::cron_jobs::CronJobCreateBody,
    pub cron_job_patch: crate::cron_jobs::CronJobPatchBody,
    pub cron_job: crate::cron_jobs::CronJobView,
    pub cron_job_list: crate::cron_jobs::CronJobList,
    pub cron_job_run_list: crate::cron_jobs::CronJobRunList,
    pub cron_run_result: crate::cron_jobs::CronRunResult,
    /// ADR 2026-10-11-llm-source-model-routing-evaluation 付記 2026-10-12（eval-dispatch 契約 2）:
    /// 評価 run の試行（`POST`/`GET /routing-eval/trials`、`POST /routing-eval/trials/{id}/cancel`）。
    /// `check_cmd` と `objective` は応答の型に無い（採点専用・worker 専用）。
    pub eval_trials_create: crate::routing_eval::EvalTrialsCreateBody,
    pub eval_trials_created: crate::routing_eval::EvalTrialsCreated,
    // `EvalTrialView` is not listed: it stays in `$defs` through `EvalTrialList.trials` (the root's field count
    // is repo health `size.responsibility-growth`; ADR 2026-11-23-project-observability-publish adds `publish_manifest`).
    pub eval_trial_list: crate::routing_eval::EvalTrialList,
    // ---- ADR 2026-10-05-cos-chat-home D2: CoS チャット（スレッド・メッセージ・run・添付・SSE） ----
    // `ChatThread`・`ChatMessage`・`ChatAttachment`・`ChatEvent` are not listed: they stay in `$defs` through
    // `ChatThreadResponse.thread`・`ChatMessageResponse.message`・`ChatAttachmentResponse.attachment`・
    // `ChatEventListResponse.items` (the root's field count is repo health `size.responsibility-growth`).
    /// ADR 2026-11-21-chat-discussion-mode D5.1: `PATCH …/messages/{m}` and `…/retract` bodies
    /// (`GET …/revisions` answers `ChatEventListResponse`). `ChatRun` and `ChatCard` are not
    /// listed here: they stay in `$defs` through `ChatRunResponse.run` and `ChatMessage.cards`.
    pub chat_message_edit: ChatMessageEditRequest,
    pub chat_message_retract: ChatMessageRetractRequest,
    /// ADR 2026-11-23-project-observability-publish D2.1: `POST …/messages/{m}/review` (answers `ChatPostMessageResponse`).
    pub chat_proposal_review: task_core::proposal_review::ProposalReviewRequest,
    /// ADR 2026-11-22-external-llm-discussion-exchange D4.1: `POST …/exchange/shares` (and `…/revoke`) and
    /// `POST …/exchange/imports`. `GET …/exchange/export` answers the `celeris.discussion-snapshot/1` document of
    /// the ADR's D1.4 (JSON or Markdown), not listed here.
    pub chat_exchange_share: crate::exchange_wire::ChatExchangeShareRequest,
    pub chat_exchange_share_response: crate::exchange_wire::ChatExchangeShareResponse,
    pub chat_exchange_import: crate::exchange_wire::ChatExchangeImportRequest,
    pub chat_exchange_import_response: crate::exchange_wire::ChatExchangeImportResponse,
    pub chat_thread_open: ChatOpenThreadRequest,
    pub chat_thread_read: ChatReadThreadRequest,
    pub chat_thread_patch: ChatPatchThreadRequest,
    pub chat_post_message: ChatPostMessageRequest,
    pub chat_relay: task_core::chat::ChatRelayRequest,
    pub chat_forward: task_core::chat::ChatForwardRequest,
    pub chat_stop: ChatStopRequest,
    pub chat_resume_queue: ChatResumeQueueRequest,
    pub chat_reference: ChatReferenceRequest,
    pub chat_thread_list: ChatThreadListResponse,
    pub chat_thread_response: ChatThreadResponse,
    pub chat_thread_detail: ChatThreadDetailResponse,
    pub chat_message_list: ChatMessageListResponse,
    pub chat_message_response: ChatMessageResponse,
    pub chat_post_message_response: ChatPostMessageResponse,
    pub chat_run_response: ChatRunResponse,
    pub chat_run_list_response: task_core::chat::ChatRunListResponse,
    pub chat_stop_response: ChatStopResponse,
    pub chat_event_list: ChatEventListResponse,
    pub chat_attachment_response: ChatAttachmentResponse,
    pub chat_reference_response: ChatReferenceResponse,
    /// ADR 2026-10-05 D2/D3: `POST /cos/operations`, `GET /cos/operations/{o}`,
    /// and run-scoped `POST /cos/threads/{t}/checkpoint` wire types.
    pub cos_operation: CosOperation,
    pub cos_checkpoint_saved: ChatCheckpointSaved,
    /// Request for `POST /cos/operations`; credential fixes actor/thread/run.
    pub cos_operation_request: crate::cos::operations::OperationBody,
    /// Response for `POST /cos/operations` and `GET /cos/operations/{o}`.
    pub cos_operation_response: crate::cos::operations::OperationView,
    /// Request for `POST /cos/threads/{t}/checkpoint`.
    pub cos_checkpoint_request: crate::cos::CheckpointRequest,
    /// Response for `POST /cos/threads/{t}/checkpoint`.
    pub cos_checkpoint_response: crate::cos::CheckpointResponse,
    /// ADR 2026-10-28-cos-review-back-thread D4': `request.body` of `chat.review_report`
    /// (`POST /cos/review-report` through `POST /cos/operations`).
    pub cos_review_report_request: crate::cos::review::ReviewReportBody,
    /// `operation.result` of `chat.review_report`.
    pub cos_review_report_result: crate::cos::review::ReviewReportResult,
    // ---- ADR 2026-10-06-cos-inbox-triage: 受信箱の一次対応（resolve・override） ----
    /// `GET /cos/inbox` の 1 件（`cos_inbox_items` 行）。
    pub cos_inbox_item: task_core::cos_inbox::CosInboxItem,
    /// `GET /cos/inbox` の応答。
    pub cos_inbox_list: crate::cos::inbox::CosInboxList,
    /// `POST /cos/inbox/{i}/resolve` の本文（answer / observe / escalate）。
    pub cos_resolve_request: crate::cos::inbox::ResolveBody,
    /// `POST /cos/inbox/{i}/resolve` の応答。
    pub cos_resolve_response: crate::cos::inbox::ResolveResponse,
    /// escalate の escalation packet（`summary` / `options` / `recommended` / `web_path`）。
    pub cos_escalation_packet: crate::cos::inbox::EscalationPacket,
    /// `POST /cos/operations/{o}/override` の本文（revoke / return）。
    pub cos_override_request: crate::cos::override_op::OverrideBody,
    /// `POST /cos/operations/{o}/override` の応答。
    pub cos_override_response: crate::cos::override_op::OverrideResponse,
    /// ADR 2026-10-06 D5: モデル catalog。`GET /llm/models`、上書きの本文（応答は 1 項目）、発見の本文と応答。
    pub model_catalog: crate::model_catalog::ModelCatalogView,
    pub model_catalog_item: crate::model_catalog::ModelCatalogItem,
    pub model_catalog_override: crate::model_catalog::ModelCatalogOverrideView,
    pub model_discover: crate::model_catalog::DiscoverBody,
    pub model_discover_result: crate::model_catalog::DiscoverResponse,
}

/// 配送の公開型。root に flatten し、既存の JSON の欄名を保つ。
#[derive(JsonSchema)]
pub struct DeliverySchema {
    pub delivery_list: crate::types::DeliveryList,
    pub close_prepare_failure: crate::handlers::delivery::ClosePrepareFailureBody,
}

/// 計画と unit への人の操作の公開型。root に flatten し、既存の JSON の欄名を保つ。
#[derive(JsonSchema)]
pub struct PlanOperationsSchema {
    /// ADR-0074 D2.4（Phase F3 途中確認）: `POST /tasks/{id}/execution/phase-gate` の本文（応答は
    /// `transition_result`）。
    pub phase_gate: task_ops::phase_gate::PhaseGateRequest,
    /// ADR-0079 D8（Phase R3b）: `POST /tasks/{id}/execution/plan-gate` の本文（応答は `transition_result`）。
    pub plan_gate: task_ops::plan_gate::PlanGateRequest,
    /// ADR-0079 D15（Phase R5b-prep）: `POST /tasks/{id}/tree/adopt` の本文と応答。
    pub tree_adopt: task_ops::tree_adopt::AdoptRequest,
    pub tree_adopt_result: task_ops::tree_adopt::AdoptionOutcome,
    /// ADR 2026-12-16-blocked-infra-unit-retry D1: `POST /tasks/{id}/work-units/{wu_id}/retry` の本文と応答。
    pub unit_retry: task_ops::unit_retry::UnitRetryBody,
    pub unit_retry_result: task_ops::unit_retry::UnitRetryResult,
}

/// 生成したスキーマ（`serde_json::Value`）。
pub fn api_v1_schema_value() -> serde_json::Value {
    let schema = schemars::schema_for!(ApiV1Schema);
    serde_json::to_value(schema).unwrap_or(serde_json::Value::Null)
}

/// コミットするファイルの内容（`to_string_pretty` + 末尾改行 1 つ）。
pub fn api_v1_schema_json() -> String {
    let mut text = serde_json::to_string_pretty(&api_v1_schema_value()).unwrap_or_default();
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn committed_schema_matches_generated() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/api/v1/api-v1.schema.json"
        );
        let generated = api_v1_schema_json();
        if std::env::var_os("UPDATE_SCHEMA").is_some() {
            std::fs::write(path, &generated).unwrap_or_else(|e| panic!("write {path}: {e}"));
        }
        let committed = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("read {path}: {e} (run with UPDATE_SCHEMA=1 to generate)"));
        assert_eq!(
            committed, generated,
            "schema drift: run `UPDATE_SCHEMA=1 cargo test -p task-api`"
        );
    }

    #[test]
    fn schema_uses_defs_once_for_shared_types() {
        let value = api_v1_schema_value();
        let defs = value
            .get("$defs")
            .and_then(|d| d.as_object())
            .cloned()
            .unwrap_or_default();
        for name in ["Task", "Event", "EventRow", "DaemonSnapshot", "Status"] {
            assert!(defs.contains_key(name), "missing $defs/{name}");
        }
        assert!(!value.to_string().contains("$dynamicRef"));
    }
}
