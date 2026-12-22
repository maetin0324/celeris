// Generated from docs/api/v1/api-v1.schema.json by web/scripts/gen-types.mjs. Do not edit.
// CoS run credential routes: POST /cos/operations, GET /cos/operations/{o}, POST /cos/threads/{t}/checkpoint.
export type AccountCheckResponse = {
  "checked_at": string;
  "detail"?: string | null;
  "result": AccountCheckResult;
  "usage"?: AccountUsageView | null;
};

export type AccountCheckResult = "ok" | "auth_failed" | "throttled" | "spawn_failed";

export type AccountCheckView = {
  "at": string;
  "detail"?: string | null;
  "result": string;
};

export type AccountCooldownLive = {
  "reason": string;
  "until": number;
};

export type AccountCooldownView = {
  "reason": string;
  "until": string;
};

export type AccountList = {
  "items": Array<AccountView>;
  "max_runs_per_account": number;
  "roots"?: {
  [key: string]: string | null;
};
};

export type AccountLive = {
  "adapter"?: string;
  "cooldown"?: AccountCooldownLive | null;
  "excluded_reason"?: string | null;
  "id": string;
  "in_use": number;
  "last_check"?: AccountCheckView | null;
  "logged_in": boolean;
  "login_pending"?: boolean;
  "score"?: number | null;
  "usage"?: AccountUsageLive | null;
};

export type AccountLoginResult = {
  "detail"?: string | null;
  "result": string;
};

export type AccountLoginStart = {
  "expires_at": string;
  "kind"?: string;
  "url": string;
  "user_code"?: string | null;
};

export type AccountNowView = {
  "cooldown_until"?: number | null;
  "id": string;
  "remaining_long"?: number | null;
  "remaining_short"?: number | null;
  "source": string;
};

export type AccountStats = {
  "done": number;
  "error": number;
  "input_tokens": number;
  "output_tokens": number;
  "runs": number;
};

export type AccountUsageLive = {
  "five_hour"?: RateWindow | null;
  "observed_at": number;
  "one_month"?: RateWindow | null;
  "seven_day"?: RateWindow | null;
  "source": string;
  "status"?: string | null;
};

export type AccountUsageView = {
  "five_hour"?: RateWindowView | null;
  "observed_at": string;
  "one_month"?: RateWindowView | null;
  "seven_day"?: RateWindowView | null;
  "source": string;
  "status"?: string | null;
};

export type AccountView = {
  "account_id": string;
  "cooldown"?: AccountCooldownView | null;
  "dir"?: string | null;
  "effective_max_runs": number;
  "excluded_reason"?: string | null;
  "implicit": boolean;
  "in_use": number;
  "last_check"?: AccountCheckView | null;
  "logged_in": boolean;
  "login_pending": boolean;
  "max_runs"?: number | null;
  "max_runs_source": string;
  "models"?: Array<string>;
  "score"?: number | null;
  "source_id": string;
  "stats": AccountStats;
  "usage"?: AccountUsageView | null;
};

export type Action = "approve" | "reject" | "answer" | "cancel" | "retry" | "edit" | "reopen" | "rereview" | "phase_gate" | "plan_gate";

export type ActualWriteSetView = {
  "base_sha"?: string | null;
  "head_sha"?: string | null;
  "owner_id": string;
  "paths": Array<string>;
  "reason"?: string | null;
  "recorded_at": string;
  "repo_id": string;
  "status": string;
};

export type Addressee = "human" | "operator";

export type AdoptRequest = {
  "stage": string;
  "task_id": TaskId;
  "unit_key": string;
};

export type AdoptionOutcome = {
  "adopted": boolean;
  "detail": string;
  "plan_id": string;
  "stage": string;
  "task_id": TaskId;
  "task_status": Status;
  "unit_key": string;
  "unit_status": WorkUnitStatus;
};

export type AnswerBody = {
  "answer": string;
  "expected_status"?: Status | null;
  "intent"?: AnswerIntent;
};

export type AnswerIntent = "resume" | "replan";

export type AnswerNote = {
  "answer": string;
  "question": string;
};

export type ApiConfigView = {
  "allowed_hosts": Array<string>;
  "auth_required": boolean;
  "bind": string;
};

export type Approval = {
  "answer"?: string | null;
  "created_at": string;
  "decided_at"?: string | null;
  "decision"?: Decision | null;
  "id": ApprovalId;
  "node_id": string;
  "project_id"?: ProjectId | null;
  "question": string;
  "task_id"?: TaskId | null;
};

export type ApprovalArtifact = {
  "declared"?: boolean;
  "idx": number;
  "kind": string;
  "name": string;
  "path": string;
  "sha256": string;
};

export type ApprovalDecideBody = {
  "answer": string;
  "decision": Decision;
  "scope"?: string | null;
};

export type ApprovalDecideResult = {
  "approval": Approval;
  "note"?: string | null;
  "standing_rule"?: StandingRule | null;
  "transition"?: TransitionResult | null;
};

export type ApprovalDecisionView = {
  "approved": boolean;
  "by": string;
  "note"?: string | null;
  "ts": string;
};

export type ApprovalId = string;

export type ApprovalItem = {
  "approval": TaskRef;
  "artifacts": Array<ApprovalArtifact>;
  "attempt"?: number | null;
  "criterion_idx"?: number | null;
  "criterion_text": string;
  "evidence": Array<EvidenceView>;
  "knowledge_pages": Array<KnowledgePageRef>;
  "last_run"?: RunSummary | null;
  "other_verdicts": Array<VerdictView>;
  "parent"?: TaskRef | null;
  "previous_decisions": Array<ApprovalDecisionView>;
  "requested_at": string;
};

export type ApprovalLink = {
  "approval": TaskRef;
  "attempt"?: number | null;
  "criterion_idx"?: number | null;
  "decided"?: ApprovalDecisionView | null;
};

export type ApprovalList = {
  "items": Array<Approval>;
};

export type ArtifactList = {
  "items": Array<ArtifactView>;
};

export type ArtifactPromoteBody = {
  "name": string;
  "overwrite"?: boolean;
  "path": string;
  "title"?: string | null;
};

export type ArtifactRef = {
  "declared"?: boolean;
  "kind": string;
  "name": string;
  "path": string;
  "sha256": string;
};

export type ArtifactView = {
  "artifact": ArtifactRef;
  "exists": boolean;
  "forbidden": boolean;
  "idx": number;
  "run_id": string;
  "sha256_current"?: string | null;
  "sha256_matches"?: boolean | null;
  "size"?: number | null;
  "ts": string;
};

export type AttentionItem = {
  "at": string;
  "class": FailureClass;
  "delivered_release"?: string | null;
  "integration_repair"?: IntegrationRepairView | null;
  "reason": string;
  "task": TaskRef;
  "type": "failed";
} | {
  "at": string;
  "count": number;
  "max": number;
  "task": TaskRef;
  "type": "requeue_limit_near";
} | {
  "at": string;
  "hint": WorkerHint;
  "task": TaskRef;
  "type": "unroutable";
} | {
  "at": string;
  "code": BrowserPrerequisiteCode;
  "message": string;
  "task": TaskRef;
  "type": "browser_prerequisite";
} | {
  "at": string;
  "cluster": string;
  "host": string;
  "tasks": number;
  "type": "cluster_unavailable";
} | {
  "at": string;
  "next_phase"?: string | null;
  "phase": string;
  "phase_title": string;
  "phases_done": number;
  "phases_total": number;
  "report_idx"?: number | null;
  "task": TaskRef;
  "type": "phase_checkpoint";
} | {
  "at": string;
  "decision_ids": Array<string>;
  "plan_id": string;
  "plan_version": number;
  "reasons": Array<string>;
  "stages": Array<PlanApprovalStage>;
  "summary": string;
  "task": TaskRef;
  "type": "plan_approval";
} | {
  "at": string;
  "department": string;
  "detail": string;
  "head": string;
  "release": string;
  "task": TaskRef;
  "type": "delivery_prepare_failed";
} | {
  "at": string;
  "detail": string;
  "head"?: string | null;
  "reason": DeliverySkipReason;
  "summary": string;
  "task": TaskRef;
  "type": "delivery_skipped";
} | {
  "at": string;
  "detail": string;
  "reason": string;
  "since": string;
  "task": TaskRef;
  "type": "stalled";
} | {
  "at": string;
  "repo_id": RepoId;
  "resyncs": number;
  "reviewed_sha": string;
  "target_sha": string;
  "task": TaskRef;
  "type": "review_resync_halted";
} | {
  "at": string;
  "fingerprints": Array<string>;
  "set_sha256": string;
  "sources": Array<HealthRepeatSource>;
  "task": TaskRef;
  "type": "health_repeat";
} | {
  "at": string;
  "kept": Array<KeptDependent>;
  "pending": Array<PendingDependent>;
  "seq": number;
  "task": TaskRef;
  "type": "dependents_reopened";
} | {
  "at": string;
  "integrate_task_escalated"?: string | null;
  "integrate_task_offered": boolean;
  "request": IntegrationRequest;
  "request_id": string;
  "task": TaskRef;
  "type": "integration_request";
} | {
  "at": string;
  "branch": string;
  "head_sha": string;
  "operation_path": string;
  "reason"?: string | null;
  "repo": string;
  "repo_id": RepoId;
  "state": TaskRepoIntegrationStatus;
  "task": TaskRef;
  "type": "unintegrated";
};

export type AttestationClaims = {
  "actor_id": string;
  "decision": string;
  "expires_at": number;
  "nonce": string;
  "owner_session_hash": string;
  "policy_hash": string;
  "task_id": string;
  "version": number;
  "wait_id": string;
};

export type AutoReplanSource = "integration" | "work_unit";

export type BackoffCause = "retry" | "infra" | "reviewer_infra";

export type BasisCategory = "within_approved_frame" | "raise_once" | "task_scope" | "review_rework" | "plan_conforms" | "job_wait_extend";

export type BasisFailures = {
  "current": string;
  "previous": string;
};

export type BasisFrame = {
  "id": string;
  "kind": FrameKind;
  "limit": number;
  "requested": number;
  "unit": string;
  "used": number;
};

export type BasisPlan = {
  "guarded_stages"?: Array<GuardedStage>;
  "plan_id": string;
};

export type BasisRef = {
  "id": string;
  "kind": BasisRefKind;
};

export type BasisRefKind = "standing_rule" | "decision" | "approval" | "usage" | "ledger" | "commit" | "artifact" | "progress" | "adr" | "doc" | "message" | "review" | "authority_grant" | "task";

export type BehaviorChangeEvent = {
  "action": BehaviorChangeState;
  "actor": string;
  "change_id": string;
  "id": number;
  "reason": string;
  "spec_sha256": string;
  "ts": string;
  "version": number;
};

export type BehaviorChangeRow = {
  "approved_at": string;
  "approved_by": string;
  "domain": ScriptDomain;
  "id": string;
  "spec": BehaviorChangeSpec;
  "spec_sha256": string;
  "state": BehaviorChangeState;
  "updated_at": string;
  "updated_by": string;
  "version": number;
};

export type BehaviorChangeSpec = {
  "cases_sha256": string;
  "domain": ScriptDomain;
  "edits": Array<OutputEdit>;
  "id": string;
  "schema": string;
  "summary": string;
  "supersedes"?: string | null;
  "version": number;
  "when": Array<InputCondition>;
};

export type BehaviorChangeState = "approved" | "revoked" | "superseded";

export type BehindTarget = {
  "behind_target_age_seconds"?: number | null;
  "behind_target_commits"?: number | null;
  "behind_target_observed_at"?: string | null;
  "repos"?: Array<BehindTargetRepo>;
};

export type BehindTargetRepo = {
  "behind_target_age_seconds"?: number | null;
  "behind_target_commits"?: number | null;
  "behind_target_observed_at": string;
  "head_sha"?: string | null;
  "repo_id": string;
  "target_ref": string;
  "target_sha"?: string | null;
};

export type BrowserAction = "navigate" | "click" | "snapshot" | "extract" | "screenshot" | "download" | "scroll" | "credential_use";

export type BrowserCapability = {
  "allowed_actions"?: Array<BrowserAction> | null;
  "allowed_domains": Array<string>;
  "approval_actions"?: Array<BrowserAction>;
  "credential_identity_ids"?: {
  [key: string]: string;
};
  "credential_policy_ids"?: Array<string>;
  "live_view_url"?: string | null;
};

export type BrowserCredentialBody = {
  "attestation": HumanAttestation;
  "expected_version": number;
  "password": string;
  "username": string;
};

export type BrowserDecision = "approve_once" | "deny" | "revoke";

export type BrowserDecisionBody = {
  "attestation": HumanAttestation;
  "decision": BrowserDecision;
  "expected_version": number;
  "idempotency_key": string;
};

export type BrowserPendingList = {
  "items": Array<BrowserWaitItem>;
};

export type BrowserPolicyBinding = {
  "hash": string;
  "policy_id": string;
  "revision": number;
};

export type BrowserPrerequisiteCode = "ok" | "missing" | "invalid" | "stale_release" | "stale_agent_browser" | "agent_browser_missing" | "no_conformant_backend" | "ledger_lacks_credential" | "browser_policy_missing";

export type BrowserRegisteredBody = {
  "attestation": HumanAttestation;
  "expected_version": number;
  "receipt": CredentialRecord;
};

export type BrowserRequestResult = {
  "created": boolean;
  "wait": BrowserWait;
};

export type BrowserRequirements = {
  "allowed_domains": Array<string>;
};

export type BrowserRevokeBody = {
  "attestation": HumanAttestation;
  "expected_version": number;
  "idempotency_key": string;
};

export type BrowserRun = {
  "live_view_url"?: string | null;
  "policy"?: BrowserPolicyBinding | null;
  "run_id": string;
  "session_id": string;
  "state": BrowserRunState;
  "task_id": TaskId;
};

export type BrowserRunState = "RUNNING" | "WAITING_FOR_AUTH" | "WAITING_FOR_APPROVAL" | "WAITING_FOR_HUMAN" | "COMPLETED" | "FAILED";

export type BrowserSettingsPatch = {
  "allowed_domains"?: Array<string> | null;
  "approval_actions"?: Array<BrowserAction> | null;
  "budget"?: BudgetPrefs | null;
  "credential_identity_ids"?: {
  [key: string]: string;
} | null;
  "credential_policy_ids"?: Array<string> | null;
  "credential_use"?: boolean | null;
  "harnesses"?: HarnessPrefs | null;
};

export type BrowserSitePolicyRecord = {
  "consent"?: ConsentPolicy | null;
  "created_at": string;
  "exact_origin": string;
  "login_url": string;
  "password_selector": string;
  "policy_id": string;
  "post_login"?: PostLogin | null;
  "source": BrowserSitePolicySource;
  "submit_selector"?: string | null;
  "updated_at": string;
  "username_selector"?: string | null;
};

export type BrowserSitePolicySource = "api" | "config";

export type BrowserWait = {
  "approval_id"?: string | null;
  "created_at": string;
  "credential"?: CredentialRef | null;
  "credential_policy_id"?: string | null;
  "deadline": string;
  "operation"?: OperationIntent | null;
  "origin": string;
  "owner_id"?: string | null;
  "policy_hash": string;
  "policy_revision": number;
  "purpose": string;
  "reason": BrowserWaitReason;
  "resolution_code"?: string | null;
  "resolved_at"?: string | null;
  "resume_key": string;
  "run_id": string;
  "session_id": string;
  "state": BrowserWaitState;
  "task_id": TaskId;
  "trusted_login"?: TrustedLogin | null;
  "version": number;
  "wait_id": string;
  "work_unit_id"?: string | null;
};

export type BrowserWaitItem = {
  "run_state": BrowserRunState;
  "task": TaskRef;
  "wait": BrowserWait;
};

export type BrowserWaitList = {
  "items": Array<BrowserWait>;
};

export type BrowserWaitReason = "waiting_for_auth" | "waiting_for_approval";

export type BrowserWaitResult = {
  "replayed": boolean;
  "task_status": Status;
  "wait": BrowserWait;
};

export type BrowserWaitState = "pending" | "denied" | "expired" | "cancelled" | "revoked" | "invalidated" | "registered" | "approved" | "resumed";

export type Budget = {
  "max_retries": number;
  "max_tokens"?: number | null;
  "max_turns": number;
  "max_wall_secs": number;
};

export type BudgetKind = "turns" | "wall_clock" | "context" | "tokens";

export type BudgetPrefs = {
  "max_attempts"?: number | null;
  "max_lane"?: Tier | null;
};

export type CampaignIdentity = {
  "arm"?: string | null;
  "campaign_id": string;
  "case_id"?: string | null;
  "manifest_hash"?: string | null;
  "repetition"?: number | null;
  "routing_setting"?: string | null;
  "variant"?: CampaignVariantRef | null;
  "variant_org"?: CampaignOrgPin | null;
};

export type CampaignOrgPin = {
  "coding_node": string;
  "effective_profile_sha256": string;
  "nodes": Array<string>;
};

export type CampaignVariantRef = {
  "comparison_id": string;
  "content_sha256": string;
  "id": string;
  "selection_sha256": string;
};

export type CancelBody = {
  "expected_status"?: Status | null;
};

export type CandidateKey = {
  "model": string;
  "source": string;
};

export type CapacityScope = "global" | "cos" | "account" | "source";

export type CatalogDelta = {
  "added": Array<string>;
  "removed": Array<string>;
  "restored": Array<string>;
  "source": string;
};

export type ChangeDiffView = {
  "diff": string;
  "path": string;
  "repo": string;
  "truncated": boolean;
};

export type ChangedFile = {
  "additions": number;
  "binary"?: boolean;
  "deletions": number;
  "path": string;
  "status": string;
};

export type ChangesView = {
  "delivery"?: Delivery | null;
  "gh": boolean;
  "merge_method": string;
  "repos": Array<RepoChangesView>;
  "task_id": string;
};

export type ChatActor = "human" | "cos" | "system";

export type ChatAttachment = {
  "download_url": string;
  "expires_at"?: string | null;
  "id": string;
  "media_type": string;
  "name": string;
  "preview_url"?: string | null;
  "sha256": string;
  "size_bytes": number;
  "state": ChatAttachmentState;
  "thread_id": string;
};

export type ChatAttachmentResponse = {
  "attachment": ChatAttachment;
};

export type ChatAttachmentState = "ready" | "deleted";

export type ChatCard = {
  "actor": ChatActor;
  "href": string;
  "id": string;
  "kind": ChatCardKind;
  "operation_id"?: string | null;
  "reason"?: string | null;
  "state": string;
  "title": string;
};

export type ChatCardData = {
  "card": ChatCard;
};

export type ChatCardKind = "task" | "decision" | "question" | "approval" | "plan_gate" | "notice" | "operation";

export type ChatCheckpointReset = {
  "previous_summary": string;
  "previous_through_seq": number;
};

export type ChatCheckpointSaved = {
  "summary_through_seq": number;
  "thread_id": string;
};

export type ChatCitation = {
  "message_id": string;
  "revision": number;
  "sha256": string;
  "thread_id": string;
};

export type ChatCitationState = "current" | "edited" | "retracted" | "missing";

export type ChatCitationView = {
  "citation": ChatCitation;
  "path": string;
  "state": ChatCitationState;
};

export type ChatCosProposal = {
  "expires_at": string;
  "from_thread_id": string;
  "operation_id": string;
  "proposed_by": string;
  "run_id": string;
  "task_ids": Array<string>;
};

export type ChatCostState = "known" | "unknown" | "not_launched";

export type ChatDiscussionMode = "discuss" | "propose" | "execute";

export type ChatEscalationRef = {
  "item_id": string;
  "open": boolean;
  "project_id"?: string | null;
  "source_key": string;
  "source_kind": string;
  "source_thread_id": string;
  "state": string;
  "task_id"?: string | null;
};

export type ChatEvent = {
  "at": string;
  "data": ChatEventData;
  "id": string;
  "message_id"?: string | null;
  "run_id"?: string | null;
  "thread_id": string;
  "type": ChatEventType;
};

export type ChatEventData = ChatMessageData | ChatTextDeltaData | ChatStatusData | ChatToolData | ChatRunData | ChatQueueData | ChatCardData | ChatThreadData | ChatMessageRevisedData;

export type ChatEventListResponse = {
  "items": Array<ChatEvent>;
  "next_cursor"?: string | null;
};

export type ChatEventType = "message" | "text_delta" | "status" | "tool" | "run" | "queue" | "card" | "thread" | "message_revised";

export type ChatExchangeImportFormat = "json" | "markdown";

export type ChatExchangeImportRequest = {
  "client_message_id": string;
  "content"?: string | null;
  "envelope"?: unknown;
  "format": ChatExchangeImportFormat;
};

export type ChatExchangeImportResponse = {
  "content_hash": string;
  "duplicate": boolean;
  "message": ChatMessage;
  "project_id": string;
};

export type ChatExchangeShareRequest = {
  "expires_at": string;
  "include_confidential"?: boolean;
  "message_ids": Array<string>;
  "scope": ChatExchangeShareScope;
};

export type ChatExchangeShareResponse = {
  "revoked": boolean;
  "share_id": number;
};

export type ChatExchangeShareScope = "selected_excerpt" | "summary";

export type ChatForwardRequest = {
  "client_message_id": string;
  "expires_at"?: string | null;
  "grant_id"?: string | null;
  "message_id": string;
  "task_ids"?: Array<string>;
};

export type ChatMessage = {
  "attachment_ids": Array<string>;
  "author"?: string | null;
  "cards": Array<ChatCard>;
  "citations"?: Array<ChatCitationView>;
  "client_message_id"?: string | null;
  "cos_proposal"?: ChatCosProposal | null;
  "created_at": string;
  "discussion_mode"?: ChatDiscussionMode | null;
  "edited"?: ChatMessageChange | null;
  "escalation"?: ChatEscalationRef | null;
  "external"?: ChatMessageExternal | null;
  "id": string;
  "proposal"?: ChatMessageProposal | null;
  "provenance"?: ChatProvenance | null;
  "relay"?: ChatRelay | null;
  "reply_to_id"?: string | null;
  "retracted"?: ChatMessageChange | null;
  "revision"?: number;
  "role": ChatMessageRole;
  "run_id"?: string | null;
  "seq": number;
  "state": ChatMessageState;
  "text": string;
  "thread_id": string;
  "updated_at": string;
  "workspace_files"?: Array<ChatWorkspaceFile>;
};

export type ChatMessageChange = {
  "at": string;
  "by": string;
  "reason"?: string | null;
};

export type ChatMessageData = {
  "message": ChatMessage;
};

export type ChatMessageEditRequest = {
  "expected_revision": number;
  "text": string;
};

export type ChatMessageExternal = {
  "source_kind": string;
  "source_label": string;
  "untrusted": boolean;
};

export type ChatMessageListResponse = {
  "items": Array<ChatMessage>;
  "next_after_seq"?: number | null;
  "next_before_seq"?: number | null;
  "snapshot_event_id": string;
};

export type ChatMessageProposal = {
  "kind": ProposalKind;
  "review_message_id"?: string | null;
  "review_state": ProposalReviewState;
  "reviewed_at"?: string | null;
  "reviewed_by"?: string | null;
};

export type ChatMessageResponse = {
  "message": ChatMessage;
};

export type ChatMessageRetractRequest = {
  "expected_revision": number;
  "reason": string;
};

export type ChatMessageRevisedData = {
  "by": string;
  "checkpoint_reset"?: ChatCheckpointReset | null;
  "kind": ChatMessageRevisionKind;
  "message_id": string;
  "previous_revision": number;
  "previous_sha256": string;
  "previous_text": string;
  "reason"?: string | null;
  "revision": number;
};

export type ChatMessageRevisionKind = "edit" | "retract";

export type ChatMessageRole = "user" | "assistant" | "system";

export type ChatMessageState = "queued" | "running" | "completed" | "cancelled" | "interrupted" | "failed";

export type ChatOpenThreadRequest = {
  "project_id"?: string | null;
};

export type ChatPatchThreadRequest = {
  "expected_revision": number;
  "status"?: ChatThreadStatus | null;
  "title"?: string | null;
};

export type ChatPostMessageRequest = {
  "attachment_ids": Array<string>;
  "client_message_id": string;
  "discussion_mode"?: ChatDiscussionMode | null;
  "mode": ChatSendMode;
  "reply_to_id"?: string | null;
  "resume_queue": boolean;
  "text": string;
};

export type ChatPostMessageResponse = {
  "message": ChatMessage;
  "queue_position": number;
  "run_id"?: string | null;
};

export type ChatPrelaunchReason = "route_unavailable" | "skills_unavailable" | "wall_expired_before_launch" | "slot_wait_expired" | "daemon_restart_before_launch" | "stopped_before_launch";

export type ChatProvenance = {
  "kind": ChatProvenanceKind;
  "review_message_id": string;
  "review_thread_id": string;
  "run_id"?: string | null;
};

export type ChatProvenanceKind = "cos_review_report";

export type ChatQueueData = {
  "message_ids": Array<string>;
  "paused": boolean;
};

export type ChatReadThreadRequest = {
  "through_seq": number;
};

export type ChatReferenceOwnerKind = "task" | "knowledge_inbox";

export type ChatReferenceRequest = {
  "idempotency_key": string;
  "owner_id": string;
  "owner_kind": ChatReferenceOwnerKind;
};

export type ChatReferenceResponse = {
  "attachment_id": string;
  "owner_id": string;
  "owner_kind": ChatReferenceOwnerKind;
};

export type ChatRelay = {
  "grant_id"?: string | null;
  "relayed_by": string;
  "said_at": string;
  "scope": ChatRelayScope;
  "source"?: ChatRelaySource | null;
};

export type ChatRelayRequest = {
  "client_message_id": string;
  "discussion_mode"?: ChatDiscussionMode | null;
  "expires_at"?: string | null;
  "said_at": string;
  "task_ids"?: Array<string>;
  "text": string;
};

export type ChatRelayScope = {
  "expires_at"?: string | null;
  "project_id"?: string | null;
  "task_ids"?: Array<string>;
};

export type ChatRelaySource = {
  "author"?: string | null;
  "message_id": string;
  "thread_id": string;
};

export type ChatResumeQueueRequest = {
  "expected_revision": number;
};

export type ChatRun = {
  "account_id"?: string | null;
  "cost_state"?: ChatCostState;
  "finished_at"?: string | null;
  "first_output_at"?: string | null;
  "harness"?: string | null;
  "id": string;
  "input_message_id": string;
  "latency_ms"?: number | null;
  "launched_at"?: string | null;
  "llm_source"?: string | null;
  "model"?: string | null;
  "output_message_id"?: string | null;
  "prelaunch_reason"?: ChatPrelaunchReason | null;
  "provider"?: string | null;
  "reason"?: string | null;
  "session_mode"?: ChatSessionMode | null;
  "skill_reads"?: number | null;
  "started_at"?: string | null;
  "state": ChatRunState;
  "thread_id": string;
  "tier"?: string | null;
  "time_to_first_output_ms"?: number | null;
  "usage"?: Usage | null;
};

export type ChatRunData = {
  "run": ChatRun;
};

export type ChatRunListResponse = {
  "items": Array<ChatRun>;
  "next_before"?: string | null;
};

export type ChatRunResponse = {
  "run": ChatRun;
};

export type ChatRunState = "queued" | "running" | "stopping" | "completed" | "stopped" | "failed" | "interrupted";

export type ChatSendMode = "queue" | "interrupt";

export type ChatSessionMode = "new" | "resumed" | "fresh";

export type ChatStatusData = {
  "phase": ChatStatusPhase;
  "summary": string;
};

export type ChatStatusPhase = "queued" | "starting" | "thinking" | "working" | "waiting";

export type ChatStopRequest = {
  "run_id": string;
};

export type ChatStopResponse = {
  "queue_paused": boolean;
  "run": ChatRun;
};

export type ChatTextDeltaData = {
  "offset": number;
  "text": string;
};

export type ChatThread = {
  "active_run_id"?: string | null;
  "attention_count": number;
  "created_at": string;
  "id": string;
  "kind": ChatThreadKind;
  "project_id"?: string | null;
  "queue_paused": boolean;
  "queued_count": number;
  "read_through_seq": number;
  "revision": number;
  "status": ChatThreadStatus;
  "title": string;
  "unread_count": number;
  "updated_at": string;
};

export type ChatThreadData = {
  "thread": ChatThread;
};

export type ChatThreadDetailResponse = {
  "active_run"?: ChatRun | null;
  "last_event_id": string;
  "thread": ChatThread;
};

export type ChatThreadKind = "general" | "project" | "legacy" | "review";

export type ChatThreadListResponse = {
  "items": Array<ChatThread>;
  "next_cursor"?: string | null;
};

export type ChatThreadResponse = {
  "thread": ChatThread;
};

export type ChatThreadStatus = "open" | "archived";

export type ChatToolData = {
  "call_id": string;
  "detail"?: string | null;
  "error": boolean;
  "name": string;
  "state": ChatToolState;
  "summary": string;
  "truncated": boolean;
};

export type ChatToolState = "running" | "completed" | "failed";

export type ChatWorkspaceFile = {
  "attachment_id": string;
  "path": string;
};

export type Check = {
  "cmd": string;
  "expect_exit": number;
  "type": "command";
} | {
  "name": string;
  "type": "artifact_exists";
} | {
  "path": string;
  "type": "knowledge_page";
} | {
  "type": "reviewer";
} | {
  "type": "human";
};

export type CheckerId = {
  "sha256": string;
  "source": CheckerSource;
};

export type CheckerSource = "base" | "bundled";

export type Checkpoint = {
  "artifact_refs"?: Array<CheckpointArtifactRef>;
  "completed"?: Array<string>;
  "created_at": string;
  "decisions"?: Array<CheckpointDecision>;
  "end": CheckpointEnd;
  "files_changed"?: Array<CheckpointFileChange>;
  "known_failures"?: Array<CheckpointKnownFailure>;
  "next_action": string;
  "open_questions"?: Array<string>;
  "plan_issue"?: string | null;
  "recent_activity"?: Array<string>;
  "remaining"?: Array<string>;
  "repo_state"?: RepoState | null;
  "run_id": string;
  "run_seq": number;
  "schema": string;
  "source": CheckpointSource;
  "task_id": string;
  "tests_run"?: Array<CheckpointTestRun>;
  "work_unit"?: string | null;
};

export type CheckpointArtifactRef = {
  "kind"?: string | null;
  "path": string;
};

export type CheckpointDecision = {
  "what": string;
  "why": string;
};

export type CheckpointEnd = "completed" | "yielded" | "budget_exhausted" | "waiting";

export type CheckpointFileChange = {
  "change": string;
  "note"?: string | null;
  "path": string;
};

export type CheckpointKnownFailure = {
  "detail"?: string | null;
  "what": string;
};

export type CheckpointRequest = {
  "expected_summary_through_seq": number;
  "run_id": string;
  "summary": string;
  "through_seq": number;
};

export type CheckpointResponse = {
  "summary_through_seq": number;
  "thread_id": string;
};

export type CheckpointSource = "worker" | "yield" | "mechanical" | "merged";

export type CheckpointTestRun = {
  "command": string;
  "exit"?: number | null;
  "summary"?: string | null;
};

export type ClassifierStatus = {
  "status": "jev_ok";
} | {
  "reason": string;
  "status": "fell_back_to_fixed";
} | {
  "status": "not_attempted";
};

export type ClosePrepareFailureBody = {
  "note"?: string | null;
  "reason": CloseReason;
};

export type CloseReason = "wait_release" | "dismissed";

export type ClusterConfigView = {
  "auth"?: string;
  "concurrency": number;
  "delete_on_push": boolean;
  "env_keys": Array<string>;
  "forwards"?: Array<ClusterForwardView>;
  "has_setup": boolean;
  "host": string;
  "id": string;
  "rsync_excludes": Array<string>;
  "sync": string;
  "work_dir"?: string | null;
};

export type ClusterConnectResult = {
  "detail"?: string | null;
  "ok": boolean;
};

export type ClusterConnectStart = {
  "expires_at"?: string | null;
  "kind": string;
  "prompt"?: string | null;
};

export type ClusterConnectionStats = {
  "connects_borrowed"?: number;
  "connects_publickey"?: number;
  "connects_totp"?: number;
  "key_auth_attempts"?: number;
  "last_lost_at"?: string | null;
  "last_lost_cause"?: string | null;
  "losses"?: number;
  "losses_by_cause"?: {
  [key: string]: number;
};
};

export type ClusterForwardView = {
  "last_error"?: string | null;
  "listen": string;
  "listener"?: boolean | null;
  "target": string;
  "target_healthy"?: boolean | null;
  "up"?: boolean | null;
};

export type ClusterJobPollFailure = {
  "error": string;
  "since": string;
};

export type ClusterJobState = "queued" | "held" | "running" | "exiting" | "finished" | "gone" | "unknown";

export type ClusterJobStatus = {
  "exit_status"?: number | null;
  "job_id": string;
  "poll_failure"?: ClusterJobPollFailure | null;
  "queue_notified"?: boolean;
  "queued_since"?: string | null;
  "raw_state"?: string | null;
  "scheduling"?: Array<string>;
  "state": ClusterJobState;
};

export type ClusterJobWait = {
  "checkpoint"?: unknown;
  "cluster": string;
  "created_at": string;
  "deadline": string;
  "finished_at"?: string | null;
  "jobs": Array<string>;
  "last_polled_at"?: string | null;
  "last_status"?: Array<ClusterJobStatus>;
  "poll_secs": number;
  "run_id": string;
  "scheduler": ClusterScheduler;
  "state": ClusterJobWaitState;
  "summary"?: string;
  "task_id": TaskId;
  "timeout_secs": number;
  "wait_id": string;
  "work_unit_id"?: string | null;
};

export type ClusterJobWaitState = "waiting" | "satisfied" | "timed_out" | "cancelled";

export type ClusterJobWaitView = {
  "cluster": string;
  "created_at": string;
  "deadline": string;
  "jobs": Array<ClusterJobStatus>;
  "last_polled_at"?: string | null;
  "next_poll_at"?: string | null;
  "poll_secs": number;
  "run_id": string;
  "scheduler": ClusterScheduler;
  "status_line": string;
  "summary"?: string;
  "wait_id": string;
  "work_unit_id"?: string | null;
};

export type ClusterLive = {
  "auth"?: string;
  "concurrency": number;
  "connect_pending"?: boolean;
  "connected": boolean;
  "connection_stats"?: ClusterConnectionStats;
  "cooldown_until"?: string | null;
  "host": string;
  "id": string;
  "in_use": number;
  "tunnel_forwards"?: Array<TunnelForwardLive>;
  "tunnel_login_needed"?: boolean;
};

export type ClusterScheduler = "pbs" | "slurm" | "nqsv";

export type ClusterSettingsPutBody = {
  "work_dir"?: string | null;
};

export type ClusterSettingsView = {
  "cluster_id": string;
  "updated_at": string;
  "work_dir"?: string | null;
};

export type ClusterStatsView = {
  "last_24h": ClusterConnectionStats;
  "since_start"?: ClusterConnectionStats | null;
};

export type ClusterView = {
  "auth"?: string;
  "concurrency": number;
  "connect_pending"?: boolean;
  "connected"?: boolean | null;
  "cooldown_remaining_secs"?: number | null;
  "cooldown_until"?: string | null;
  "delete_on_push": boolean;
  "env_keys": Array<string>;
  "has_setup": boolean;
  "host": string;
  "id": string;
  "in_use"?: number | null;
  "rsync_excludes": Array<string>;
  "stats"?: ClusterStatsView;
  "sync": string;
  "tunnel_forwards"?: Array<ClusterForwardView>;
  "tunnel_login_needed"?: boolean;
  "work_dir"?: string | null;
  "work_dir_source"?: string | null;
};

export type Clusters = {
  "items": Array<ClusterView>;
  "local": LocalMachineView;
};

export type CommentAuthorKind = "human" | "node" | "system" | "cos" | "mcp" | "operator";

export type CommentBody = {
  "body": string;
};

export type CommentEffect = "stored" | "interrupted" | "answered" | "terminal";

export type CommentId = string;

export type CommentList = {
  "items": Array<TaskComment>;
};

export type CommentResult = {
  "can_reopen": boolean;
  "comment": TaskComment;
  "effect": CommentEffect;
  "transition"?: TransitionResult | null;
};

export type CommitIntent = {
  "sha": string;
  "subject": string;
};

export type CompareError = {
  "kind": string;
  "message": string;
};

export type CompareOutcome = "match" | "mismatch" | "ts_error" | "invalid_output" | "unavailable" | "explained" | "proposal_only";

export type ConditionOp = "equals" | "min_chars" | "max_chars";

export type Confidence = "high" | "medium" | "low";

export type ConfigChangeView = {
  "after"?: unknown;
  "apply_unit": string;
  "before"?: unknown;
  "class": string;
  "key": string;
};

export type ConfigEvent = {
  "actor": string;
  "after"?: unknown;
  "apply_unit": string;
  "before"?: unknown;
  "class": string;
  "id": number;
  "key": string;
  "ts": string;
};

export type ConfigEventList = {
  "items": Array<ConfigEvent>;
};

export type ConfigFieldView = {
  "apply_unit": string;
  "class": string;
  "key": string;
  "pending_restart": boolean;
  "reason": string;
  "running"?: unknown;
  "secret": boolean;
  "value"?: unknown;
};

export type ConfigFieldsView = {
  "config_path"?: string | null;
  "fields": Array<ConfigFieldView>;
  "rules": Array<ConfigRuleView>;
};

export type ConfigPatchBody = {
  "changes": Array<ConfigPatchChange>;
};

export type ConfigPatchChange = {
  "key": string;
  "value": unknown;
};

export type ConfigPatchResult = {
  "changes": Array<ConfigChangeView>;
};

export type ConfigRuleView = {
  "apply_unit": string;
  "class": string;
  "key": string;
  "reason": string;
};

export type ConfigView = {
  "api": ApiConfigView;
  "clusters"?: Array<ClusterConfigView>;
  "config_path": string;
  "db": string;
  "delegation"?: DelegationLimits;
  "error_cooldown_secs": number;
  "genres"?: Array<GenreConfigView>;
  "identity": DaemonIdentityView;
  "idle_timeout_secs": number;
  "kill_grace_secs": number;
  "lease_grace_secs": number;
  "max_concurrency": number;
  "max_requeues": number;
  "plan_auto_accept": boolean;
  "retry_backoff_base_secs": number;
  "retry_backoff_max_secs": number;
  "review_timeout_secs": number;
  "reviewer": ReviewerConfigView;
  "roles"?: Array<RoleConfigView>;
  "tick_ms": number;
  "workspace_root": string;
};

export type ConflictKind = "Record" | "Migration" | "Adr" | "Generated" | "Code";

export type ConsentPolicy = {
  "choice_selector"?: string | null;
  "selector": string;
};

export type ContainerProbeView = {
  "detail": string;
  "runtime": string;
};

export type ContainersLive = {
  "build_dir": string;
  "image_default": string;
  "preference": string;
  "probes"?: Array<ContainerProbeView>;
  "runtime"?: string | null;
};

export type ContinuationMetrics = {
  "fresh"?: ContinuationRunTotals;
  "fresh_fallback_by_reason"?: {
  [key: string]: number;
};
  "resumed"?: ContinuationRunTotals;
  "unknown"?: ContinuationRunTotals;
};

export type ContinuationRunTotals = {
  "duplicate_reads": number;
  "input_tokens": number;
  "runs": number;
  "wall_ms": number;
};

export type CooldownView = {
  "account_id": string;
  "reason": string;
  "source": string;
  "until": string;
};

export type CosDigestAppliedBy = "rust" | "ts";

export type CosDigestFallback = {
  "code": string;
  "message": string;
};

export type CosInboxItem = {
  "addressee"?: string | null;
  "created_at": string;
  "id": string;
  "message_id": string;
  "operation_id"?: string | null;
  "policy_version": string;
  "reason"?: string | null;
  "run_id"?: string | null;
  "source_event_id"?: number | null;
  "source_key": string;
  "source_kind": string;
  "source_revision": string;
  "state": string;
  "thread_id": string;
  "updated_at": string;
};

export type CosInboxList = {
  "items": Array<CosInboxItem>;
};

export type CosOperation = {
  "action": string;
  "event_id"?: number | null;
  "expected_revision"?: string | null;
  "id": string;
  "idempotency_key": string;
  "payload": unknown;
  "policy_version": string;
  "reason": string;
  "request_hash": string;
  "result"?: unknown;
  "run_id": string;
  "state": string;
  "target_id": string;
  "target_kind": string;
  "thread_id": string;
};

export type CostOfReversal = "low" | "medium" | "high";

export type CreatedOrigin = "plan_unit" | {
  "worker_run": {
  "run_id": string;
  "task_id": TaskId;
};
};

export type CredentialRecord = {
  "credential_id": string;
  "credential_revision": number;
  "origin": string;
  "policy_id": string;
  "provider": string;
  "receipt_id": string;
};

export type CredentialRef = {
  "credential_id": string;
  "policy_id": string;
  "provider": string;
};

export type Criterion = {
  "check": Check;
  "text": string;
};

export type CriterionSpec = {
  "text": string;
  "type": "human";
} | {
  "cmd": string;
  "expect_exit"?: number;
  "type": "command";
} | {
  "name": string;
  "type": "artifact_exists";
} | {
  "path": string;
  "type": "knowledge_page";
} | {
  "text": string;
  "type": "reviewer";
};

export type CriterionView = {
  "approval"?: ApprovalLink | null;
  "check": Check;
  "idx": number;
  "latest_verdict"?: VerdictView | null;
  "text": string;
};

export type CronCatchUp = "latest" | "skip";

export type CronJobCreateBody = {
  "catch_up"?: CronCatchUp;
  "enabled"?: boolean;
  "name": string;
  "overlap"?: CronOverlap;
  "schedule": string;
  "template": CronTaskTemplate;
  "timezone": string;
};

export type CronJobId = string;

export type CronJobList = {
  "items": Array<CronJobView>;
};

export type CronJobPatchBody = {
  "catch_up"?: CronCatchUp | null;
  "name"?: string | null;
  "overlap"?: CronOverlap | null;
  "schedule"?: string | null;
  "template"?: CronTaskTemplate | null;
  "timezone"?: string | null;
};

export type CronJobRun = {
  "detail"?: string | null;
  "id": CronJobRunId;
  "job_id": CronJobId;
  "outcome": CronRunOutcome;
  "recorded_at": string;
  "scheduled_for": string;
  "task_id"?: TaskId | null;
  "trigger": CronTrigger;
};

export type CronJobRunId = string;

export type CronJobRunList = {
  "items": Array<CronJobRun>;
  "job_id": CronJobId;
};

export type CronJobView = {
  "catch_up": CronCatchUp;
  "created_at": string;
  "enabled": boolean;
  "id": CronJobId;
  "last_run"?: CronJobRun | null;
  "name": string;
  "next_fire_at"?: string | null;
  "overlap": CronOverlap;
  "review_thread_id"?: string | null;
  "schedule": string;
  "template": CronTaskTemplate;
  "timezone": string;
  "updated_at": string;
};

export type CronOverlap = "skip" | "queue";

export type CronRunOutcome = "created" | "queued" | "skipped_overlap" | "skipped_missed" | "error";

export type CronRunResult = {
  "job_id": CronJobId;
  "job_name": string;
  "runs": Array<CronJobRun>;
  "task_id"?: TaskId | null;
};

export type CronTaskTemplate = {
  "acceptance"?: Array<unknown>;
  "assignee"?: string | null;
  "harness"?: string | null;
  "lane"?: Tier | null;
  "objective"?: string;
  "priority"?: unknown;
  "project"?: string | null;
  "repos"?: Array<string>;
  "title": string;
};

export type CronTrigger = "schedule" | "catch_up" | "manual";

export type DaemonIdentityView = {
  "config_sha256"?: string | null;
  "effective": EffectiveConfigView;
  "instance_id": string;
  "overrides": Array<string>;
  "pid": number;
  "release": string;
  "started_at": string;
};

export type DaemonInstance = {
  "drained_at"?: string | null;
  "handoff_requested_at"?: string | null;
  "heartbeat_at": string;
  "instance_id": string;
  "pid": number;
  "release": string;
  "role": InstanceRole;
  "started_at": string;
};

export type DaemonSnapshot = {
  "accounts"?: Array<AccountLive>;
  "accounts_root"?: string | null;
  "accounts_roots"?: {
  [key: string]: string;
};
  "approvals_pending"?: number;
  "clusters"?: Array<ClusterLive>;
  "containers"?: ContainersLive | null;
  "cooldowns": Array<CooldownView>;
  "decisions_open"?: number;
  "hostname": string;
  "implicit_accounts"?: Array<ImplicitAccountLive>;
  "in_flight": Array<InFlight>;
  "instance_id": string;
  "last_tick_at": string;
  "max_runs_per_account"?: number | null;
  "pid": number;
  "reports"?: ReportsLive | null;
  "review_resync_halted"?: Array<SnapshotReviewResyncHalted>;
  "scratch"?: ScratchStatus | null;
  "script_tick_wait"?: ScriptTickWaitLive | null;
  "stagnation"?: Array<StagnationFinding>;
  "stagnation_policy"?: StagnationPolicy | null;
  "stalled_tasks"?: Array<SnapshotStalledTask>;
  "started_at": string;
  "task_waits"?: Array<SnapshotTaskWait>;
  "tick_ms": number;
  "ticks": number;
};

export type DaemonView = {
  "now": string;
  "snapshot"?: DaemonSnapshot | null;
};

export type DbInfo = {
  "busy_timeout_ms": number;
  "device"?: string | null;
  "filesystem"?: string | null;
  "journal_mode": string;
};

export type Decision = "once" | "standing" | "denied" | "withdrawn";

export type DecisionAnswer = {
  "by": string;
  "note"?: string | null;
  "option": string;
};

export type DecisionAnswerBody = {
  "note"?: string | null;
  "option"?: string | null;
};

export type DecisionBody = {
  "expected_status"?: Status | null;
  "note"?: string | null;
};

export type DecisionEffect = "resume" | "raise_once" | "replan" | "atomic" | "withdraw";

export type DecisionInboxItem = {
  "age_secs": number;
  "cost_note"?: string | null;
  "cost_of_reversal": CostOfReversal;
  "created_at": string;
  "id": string;
  "key": string;
  "kind": DecisionKind;
  "needed_before": Array<string>;
  "options": Array<DecisionOption>;
  "origin": DecisionOrigin;
  "path": Array<DecisionPathEntry>;
  "question": string;
  "recommended": string;
  "root_id": TaskId;
  "task_id": TaskId;
};

export type DecisionKind = "choice" | "leaf_too_large" | "limit" | "plan_invalid";

export type DecisionList = {
  "items": Array<DecisionView>;
};

export type DecisionOption = {
  "consequence"?: string | null;
  "key": string;
  "label": string;
};

export type DecisionOrigin = "planner" | "worker" | "daemon" | "human";

export type DecisionOutcome = {
  "cancelled": Array<string>;
  "cancelled_task"?: TaskId | null;
  "decision": DecisionView;
  "effect": DecisionEffect;
  "notified_children"?: Array<TaskId>;
  "replan_requested": boolean;
  "resumed": Array<string>;
};

export type DecisionPathEntry = {
  "stage"?: string | null;
  "task_id": TaskId;
  "title": string;
  "unit"?: string | null;
};

export type DecisionRaisedBy = {
  "origin": DecisionOrigin;
  "run_id"?: string | null;
  "task_id": TaskId;
};

export type DecisionRequest = {
  "answer"?: DecisionAnswer | null;
  "cost_note"?: string | null;
  "cost_of_reversal": CostOfReversal;
  "id": string;
  "key": string;
  "kind": DecisionKind;
  "needed_before": Array<string>;
  "options": Array<DecisionOption>;
  "path": Array<DecisionPathEntry>;
  "question": string;
  "raised_by": DecisionRaisedBy;
  "recommended": string;
  "status": DecisionStatus;
  "withdrawn_reason"?: string | null;
};

export type DecisionSpec = {
  "cost_note"?: string | null;
  "cost_of_reversal": CostOfReversal;
  "key": string;
  "needed_before"?: Array<string>;
  "options": Array<DecisionOption>;
  "question": string;
  "recommended": string;
};

export type DecisionStatus = "open" | "answered" | "withdrawn";

export type DecisionView = {
  "answered_at"?: string | null;
  "created_at": string;
  "decision": DecisionRequest;
  "effect"?: DecisionEffect | null;
  "root_id": TaskId;
  "task_id": TaskId;
};

export type DecisionWithdrawBody = {
  "reason"?: string | null;
};

export type DecomposeRequest = {
  "mode": ExecutionMode;
  "note"?: string | null;
};

export type DecomposeResult = {
  "mode": ExecutionMode;
  "previous_decision"?: ExecutionGateDecision | null;
  "replan": boolean;
  "task": Task;
};

export type DelegatedBasis = {
  "category": BasisCategory;
  "failures"?: BasisFailures | null;
  "frame"?: BasisFrame | null;
  "plan"?: BasisPlan | null;
  "refs": Array<BasisRef>;
};

export type DelegatedView = {
  "run_id": string;
  "tasks": Array<TaskRef>;
  "ts": string;
};

export type DelegationLimits = {
  "max_delegate_per_run": number;
  "max_tree_depth": number;
  "max_tree_runs": number;
  "on_child_failure": OnChildFailure;
};

export type Delivery = {
  "base": string;
  "branch": string;
  "criterion_idx": number;
  "decision"?: boolean | null;
  "default_branch": string;
  "department": string;
  "detail": string;
  "head": string;
  "merge_candidate_sha"?: string | null;
  "notification"?: MessageId | null;
  "prepare_failure"?: PrepareFailure | null;
  "prepare_pid"?: number | null;
  "project_id": ProjectId;
  "push_error"?: string | null;
  "pushed_at"?: string | null;
  "release"?: string | null;
  "repo": string;
  "repo_id": RepoId;
  "review_run": string;
  "reviewed_sha"?: string | null;
  "state": DeliveryState;
  "target_sha"?: string | null;
  "task_id": TaskId;
  "worker_run": string;
};

export type DeliveryHead = {
  "base"?: string | null;
  "branch": string;
  "head": string;
  "merge_candidate_sha"?: string | null;
  "release"?: string | null;
  "repo": string;
  "reviewed_sha"?: string | null;
  "state": string;
  "task_id": string;
};

export type DeliveryList = {
  "items": Array<DeliveryHead>;
};

export type DeliverySkipReason = "no_project" | "support_task" | "tree_child" | "multiple_repos" | "no_marker" | "marker_repo_mismatch" | "repo_row_missing" | "repo_not_local" | "repo_path_mismatch" | "not_git" | "no_branch" | "branch_name_mismatch" | "refs_unresolvable" | "department_unresolved" | "repo_not_enabled" | "no_commits";

export type DeliveryState = "reviewing" | "merge_queued" | "merging" | "preparing" | "ready" | "blocked";

export type DesignBrief = {
  "invariants"?: Array<string>;
  "new_branch"?: Array<string>;
  "new_fallback"?: Array<string>;
  "new_port"?: Array<string>;
  "new_state"?: Array<string>;
  "options": Array<DesignOption>;
  "owner": string;
  "removals"?: Array<string>;
  "reuse"?: Array<string>;
  "root_cause": string;
};

export type DesignOption = {
  "chosen": boolean;
  "name": string;
  "reason": string;
};

export type DeviceClaims = {
  "actor_id": string;
  "device_id"?: string | null;
  "expires_at": number;
  "name"?: string | null;
  "next_hash"?: string | null;
  "owner_session": boolean;
  "owner_session_id": string;
  "presented_hash"?: string | null;
  "purpose": DevicePurpose;
  "readonly"?: boolean;
};

export type DevicePurpose = "device_register" | "device_resume" | "device_list" | "device_revoke";

export type DiffStat = {
  "additions": number;
  "deletions": number;
  "files": number;
};

export type DiscardedVerdict = {
  "criterion_idx": number;
  "pass": boolean;
  "reason": string;
};

export type DiscoverBody = {
  "source"?: string | null;
};

export type DiscoverResponse = {
  "results": Array<DiscoverySummaryView>;
  "unavailable": boolean;
};

export type DiscoveryRecordView = {
  "at": string;
  "count": number;
  "error"?: string | null;
  "ok": boolean;
  "source": string;
};

export type DiscoverySummaryView = {
  "count": number;
  "delta": CatalogDelta;
  "error"?: string | null;
  "ok": boolean;
  "source": string;
};

export type DocCommit = {
  "at": string;
  "author": string;
  "sha": string;
  "subject": string;
};

export type DocItem = {
  "last_commit"?: DocCommit | null;
  "path": string;
  "title": string;
  "updated_at"?: string | null;
};

export type DocPage = {
  "default_branch": string;
  "etag"?: string | null;
  "history": Array<DocCommit>;
  "html": string;
  "path": string;
  "project_id": ProjectId;
  "raw": string;
  "repo": string;
  "root": string;
  "tags"?: Array<string>;
  "tasks"?: Array<string>;
  "title": string;
  "too_large": boolean;
};

export type DocPagePutBody = {
  "body": string;
  "etag"?: string | null;
  "message"?: string | null;
  "path": string;
};

export type DocPageResult = {
  "deleted": boolean;
  "etag"?: string | null;
  "path": string;
  "project_id": ProjectId;
  "repo": string;
  "sha": string;
  "unchanged": boolean;
};

export type DocsInitResult = {
  "created": boolean;
  "default_branch": string;
  "path": string;
  "project_id": ProjectId;
  "repo": string;
  "root": string;
};

export type DocsTree = {
  "default_branch": string;
  "items": Array<DocItem>;
  "project_id": ProjectId;
  "q"?: string | null;
  "repo": string;
  "root": string;
  "truncated": boolean;
};

export type DraftGroup = {
  "drafts": Array<TaskSummary>;
  "parent"?: TaskRef | null;
  "plan_summary"?: string | null;
  "project_plan"?: ProjectPlanRef | null;
};

export type EditResult = {
  "fields": Array<string>;
  "task": Task;
};

export type EffectiveConfigView = {
  "api_listen": string;
  "cron_seed_count": number;
  "db": string;
  "knowledge_default_mounts": Array<string>;
  "knowledge_gc_enabled": boolean;
  "knowledge_root": string;
  "langmem_enabled": boolean;
  "llm_proxy_listen"?: string | null;
  "memory_dir"?: string | null;
  "selfdeploy_push": boolean;
  "selfdeploy_releases_dir": string;
  "selfdeploy_repo": string;
  "workspace_root": string;
};

export type EffectiveProfile = {
  "allowed_tiers"?: Array<Tier>;
  "approvals"?: Array<string>;
  "browser"?: BrowserCapability | null;
  "chain"?: Array<string>;
  "deny_tools"?: Array<string>;
  "harness_default"?: string | null;
  "harnesses_allowed"?: Array<string>;
  "knowledge"?: Array<KnowledgeMount>;
  "max_attempts"?: number | null;
  "max_lane"?: Tier | null;
  "node_id": string;
  "policy"?: Array<string>;
  "review_escalate_on_fail"?: boolean | null;
  "review_harness"?: string | null;
  "review_tier"?: Tier | null;
  "run"?: ProfileRun | null;
  "skills"?: Array<string>;
  "skills_mounts"?: Array<string>;
  "tier"?: Tier | null;
  "tools"?: Array<string>;
};

export type EscalationAudit = {
  "counted_failures": number;
  "interval_id": string;
  "previous_lane"?: Tier | null;
  "reason": string;
  "requested_lane": Tier;
  "selected_lane": Tier;
};

export type EscalationOption = {
  "consequence"?: string | null;
  "detail"?: string | null;
  "key": string;
  "label": string;
};

export type EscalationPacket = {
  "background"?: string | null;
  "deadline_at"?: string | null;
  "decide_now_reason"?: string | null;
  "objective_key"?: string | null;
  "on_answer"?: string | null;
  "on_no_answer"?: OnNoAnswer | null;
  "options": Array<EscalationOption>;
  "recommendation_reason": string;
  "recommended"?: string | null;
  "reserved_options"?: Array<string>;
  "summary": string;
  "to": Addressee;
  "urgency"?: Urgency | null;
  "web_path": string;
};

export type EvalTrialCheckBody = {
  "cmd": string;
  "timeout_secs"?: number;
};

export type EvalTrialCreateItem = {
  "base_commit": string;
  "check": EvalTrialCheckBody;
  "harness_id": string;
  "model_id": string;
  "objective": string;
  "problem_id": string;
  "repo": string;
  "source_id": string;
  "trial_no": number;
};

export type EvalTrialList = {
  "trials": Array<EvalTrialView>;
};

export type EvalTrialSummary = {
  "problem_id": string;
  "status": string;
  "trial_id": string;
  "trial_no": number;
};

export type EvalTrialView = {
  "base_commit": string;
  "batch_id": string;
  "check_exit"?: number | null;
  "check_timeout_secs": number;
  "created_at": string;
  "decision_id"?: string | null;
  "error"?: string | null;
  "finished_at"?: string | null;
  "harness_id": string;
  "harness_version"?: string | null;
  "manifest_sha": string;
  "model_id": string;
  "problem_id": string;
  "repo": string;
  "run_id"?: string | null;
  "source_id": string;
  "started_at"?: string | null;
  "status": string;
  "timed_out": boolean;
  "trial_id": string;
  "trial_no": number;
  "worktree_path"?: string | null;
};

export type EvalTrialsCreateBody = {
  "manifest_sha": string;
  "trials": Array<EvalTrialCreateItem>;
};

export type EvalTrialsCreated = {
  "batch_id": string;
  "trials": Array<EvalTrialSummary>;
};

export type Event = {
  "actor": string;
  "branch": string;
  "head_sha": string;
  "reason"?: string | null;
  "repo_id": RepoId;
  "type": "integration_detected";
} | {
  "actor": string;
  "branch": string;
  "head_sha": string;
  "repo_id": RepoId;
  "type": "integration_merged";
} | {
  "actor": string;
  "branch": string;
  "head_sha": string;
  "reason": string;
  "repo_id": RepoId;
  "type": "integration_discarded";
} | {
  "actor": string;
  "branch": string;
  "head_sha": string;
  "reason": string;
  "repo_id": RepoId;
  "type": "integration_held";
} | {
  "actor": string;
  "branch": string;
  "head_sha": string;
  "reason"?: string | null;
  "repo_id": RepoId;
  "type": "integration_reopened";
} | {
  "actor": string;
  "branch": string;
  "head_sha": string;
  "reason": string;
  "repo_id": RepoId;
  "type": "integration_not_applicable";
} | {
  "harness_id": string;
  "type": "harness_selected";
} | {
  "account_id": string;
  "metadata": unknown;
  "model_id": string;
  "source_id": string;
  "type": "llm_route_selected";
} | {
  "original_value": string;
  "task_id": string;
  "type": "harness_migration_unresolved";
} | {
  "actor": string;
  "operation_id": string;
  "policy_version": string;
  "reason": string;
  "run_id": string;
  "state": string;
  "target_id": string;
  "target_kind": string;
  "thread_id": string;
  "type": "cos_operation";
} | {
  "attempt": number;
  "before_sha": string;
  "merge_candidate_sha": string;
  "repo_id": RepoId;
  "review_run": string;
  "reviewed_sha": string;
  "target_ref": string;
  "target_sha": string;
  "type": "review_target_synced";
} | {
  "definition_sha256": string;
  "repo_id": RepoId;
  "results": Array<PhaseCheckResult>;
  "review_run": string;
  "reviewed_sha": string;
  "target_sha": string;
  "type": "required_checks_evaluated";
} | {
  "attempt": number;
  "discarded"?: Array<DiscardedVerdict>;
  "repo_id": RepoId;
  "review_run": string;
  "reviewed_sha": string;
  "target_sha": string;
  "type": "review_target_advanced";
} | {
  "criteria": Array<number>;
  "repo_id": RepoId;
  "review_run": string;
  "reviewed_sha": string;
  "target_sha": string;
  "type": "reviewer_passed";
} | {
  "from_reviewed_sha": string;
  "from_target_sha": string;
  "repo_id": RepoId;
  "review_run": string;
  "reviewed_sha": string;
  "target_files": Array<string>;
  "target_sha": string;
  "type": "reviewer_pass_reused";
} | {
  "repo_id": RepoId;
  "resyncs": number;
  "review_run": string;
  "reviewed_sha": string;
  "target_sha": string;
  "type": "review_resync_halted";
} | {
  "reason": string;
  "repo_id": RepoId;
  "review_run": string;
  "type": "review_resync_resumed";
} | {
  "fingerprints": Array<string>;
  "set_sha256": string;
  "site": HealthRepeatSite;
  "source_task": TaskId;
  "type": "health_findings_repeated";
} | {
  "kept": Array<KeptDependent>;
  "restored": Array<RestoredDependent>;
  "type": "dependents_reopened";
} | {
  "attempt": number;
  "class": string;
  "head_sha": string;
  "repo_id": RepoId;
  "target_sha": string;
  "type": "done_reintegration_started";
} | {
  "head_sha": string;
  "reason": string;
  "repo_id": RepoId;
  "target_sha": string;
  "type": "done_reintegration_deferred";
} | {
  "attempt": number;
  "before_sha": string;
  "conflict_files": Array<string>;
  "key": string;
  "repo_id": RepoId;
  "target_ref": string;
  "target_sha": string;
  "type": "integration_repair_scheduled";
  "work_unit_id": string;
} | {
  "attempt": number;
  "repo_id": RepoId;
  "reviewed_sha": string;
  "target_sha": string;
  "type": "integration_repair_resolved";
  "work_unit_id": string;
} | {
  "attempt": number;
  "before_sha": string;
  "fallback": boolean;
  "reason": IntegrationRepairExhaustReason;
  "repo_id": RepoId;
  "rollback_to_sha"?: string | null;
  "target_sha": string;
  "type": "integration_repair_exhausted";
  "work_unit_id"?: string | null;
} | {
  "reason": IntegrationRepairExhaustReason;
  "run_id": string;
  "type": "integration_repair_rollback_pending";
  "work_unit_id": string;
} | {
  "browser": BrowserRun;
  "type": "browser_updated";
} | {
  "type": "browser_wait_opened";
  "wait": BrowserWait;
} | {
  "actor_id"?: string | null;
  "approval_id"?: string | null;
  "code": string;
  "credential_id"?: string | null;
  "reason": BrowserWaitReason;
  "state": BrowserWaitState;
  "type": "browser_wait_resolved";
  "version": number;
  "wait_id": string;
} | {
  "code": BrowserPrerequisiteCode;
  "message": string;
  "type": "browser_prerequisite_blocked";
} | {
  "code": BrowserPrerequisiteCode;
  "type": "browser_prerequisite_resumed";
} | {
  "type": "cluster_job_wait_started";
  "wait": ClusterJobWait;
} | {
  "jobs": Array<ClusterJobStatus>;
  "type": "cluster_job_wait_polled";
  "wait_id": string;
} | {
  "detail"?: string;
  "jobs"?: Array<ClusterJobStatus>;
  "state": ClusterJobWaitState;
  "type": "cluster_job_wait_finished";
  "wait_id": string;
} | {
  "created_by"?: string | null;
  "origin"?: CreatedOrigin | null;
  "task": Task;
  "type": "created";
} | {
  "from": Status;
  "reason": string;
  "to": Status;
  "type": "transitioned";
} | {
  "account"?: string | null;
  "adapter": string;
  "model": string;
  "provider"?: string | null;
  "role"?: RunRole | null;
  "run_id": string;
  "task_role"?: string | null;
  "type": "worker_started";
} | {
  "detail"?: string | null;
  "error"?: boolean;
  "kind"?: ProgressKind | null;
  "msg": string;
  "run_id": string;
  "summary"?: string | null;
  "tool"?: string | null;
  "truncated"?: boolean;
  "type": "worker_progress";
} | {
  "command": string;
  "kind": ToolPolicyKind;
  "matched": string;
  "run_id": string;
  "tool": string;
  "type": "worker_policy_violation";
} | {
  "artifact": ArtifactRef;
  "run_id": string;
  "type": "artifact_produced";
} | {
  "end"?: RunEnd | null;
  "metrics"?: RunMetrics | null;
  "outcome": string;
  "role"?: RunRole | null;
  "run_id": string;
  "type": "worker_finished";
  "usage"?: Usage | null;
} | {
  "criterion_idx": number;
  "pass": boolean;
  "reason": string;
  "run_id": string;
  "type": "review_verdict";
} | {
  "cmd": string;
  "criterion_idx": number;
  "exit"?: number | null;
  "expect_exit": number;
  "pass": boolean;
  "run_id": string;
  "timed_out": boolean;
  "type": "review_command_checked";
} | {
  "plan": ExecutionPlanSpec;
  "plan_sha256": string;
  "policy_sha256"?: string | null;
  "risk": RiskAssessment;
  "type": "design_review_requested";
} | {
  "findings"?: Array<unknown>;
  "pass": boolean;
  "plan_sha256": string;
  "review_run": string;
  "type": "design_reviewed";
} | {
  "definition_sha256": string;
  "input": unknown;
  "repo_id": string;
  "review_run": string;
  "reviewed_sha": string;
  "target_sha": string;
  "type": "health_review_input_built";
} | {
  "policy"?: unknown;
  "reason": string;
  "repo_id": string;
  "review_run": string;
  "reviewed_sha"?: string;
  "target_sha"?: string;
  "type": "health_review_input_skipped";
} | {
  "type": "approval_requested";
} | {
  "approved": boolean;
  "by": string;
  "note"?: string | null;
  "type": "approval_decided";
} | {
  "approval_ids": Array<ApprovalId>;
  "reason": string;
  "task_status": Status;
  "type": "approvals_withdrawn";
} | {
  "answer": string;
  "by"?: string | null;
  "question": string;
  "type": "answered";
} | {
  "run_id": string;
  "text": string;
  "type": "question_raised";
} | {
  "run_id": string;
  "task_ids": Array<TaskId>;
  "type": "delegated";
} | {
  "cluster": string;
  "host"?: string;
  "reason": string;
  "type": "cluster_unavailable";
} | {
  "cluster": string;
  "exit_code"?: number | null;
  "stderr_tail"?: string;
  "type": "cluster_master_exited";
} | {
  "provider": string;
  "reason"?: string | null;
  "type": "provider_throttled";
  "until": string;
} | {
  "by"?: string | null;
  "from": TaskId;
  "type": "retried";
} | {
  "action": string;
  "by": string;
  "note"?: string | null;
  "plan_id": string;
  "type": "plan_gate_decided";
} | {
  "by": string;
  "fields": Array<string>;
  "type": "edited";
} | {
  "node": string;
  "reason": string;
  "score": number;
  "type": "assigned";
} | {
  "cluster": string;
  "path": string;
  "reason": string;
  "type": "workspace_mode_downgraded";
} | {
  "removed": Array<string>;
  "type": "workspace_pruned";
} | {
  "duration_ms": number;
  "mode": TargetSweepMode;
  "over_cap_unresolved": boolean;
  "roots": Array<TargetSweepRootReport>;
  "skipped": Array<TargetSweepSkip>;
  "skipped_total": number;
  "type": "target_sweep_ran";
} | {
  "record": RoutingRecord;
  "run_id": string;
  "type": "routing_decided";
} | {
  "actor": string;
  "from"?: string | null;
  "genre": string;
  "harness_id": string;
  "reason": string;
  "to": string;
  "type": "routing_stage_changed";
  "window": unknown;
} | {
  "context_version": string;
  "decision_id": string;
  "features"?: unknown;
  "missing_fields"?: Array<string>;
  "provenance"?: {
  [key: string]: string;
};
  "request_id"?: string | null;
  "run_id"?: string | null;
  "stage"?: FeatureStage | null;
  "type": "routing_features_recorded";
} | {
  "attempts"?: Array<RequestSourceAttempt>;
  "decision_id": string;
  "fallback_reason"?: string | null;
  "parent_decision_id"?: string | null;
  "request_id": string;
  "run_id"?: string | null;
  "type": "routing_request_decided";
} | {
  "acceptance_passed"?: boolean | null;
  "cash_usd"?: number | null;
  "decision_id": string;
  "evaluation_version": string;
  "failed_criterion_ids"?: Array<string>;
  "failure_class"?: string | null;
  "outcome_id": string;
  "request_id"?: string | null;
  "retries"?: number | null;
  "review_passed"?: boolean | null;
  "reward"?: number | null;
  "run_id"?: string | null;
  "supersedes"?: string | null;
  "tokens"?: number | null;
  "type": "routing_outcome_recorded";
  "wall_ms"?: number | null;
} | {
  "routing_override": RoutingOverride;
  "type": "routing_override_pinned";
} | {
  "candidate_model"?: string | null;
  "candidate_source"?: string | null;
  "cash_usd"?: number | null;
  "detail"?: string | null;
  "effective_usd"?: number | null;
  "input_tokens"?: number | null;
  "kind": ShadowKind;
  "latency_ms"?: number | null;
  "output_sha256"?: string | null;
  "output_tokens"?: number | null;
  "policy_version": string;
  "primary_decision_id": string;
  "reason"?: ShadowReason | null;
  "request_id"?: string | null;
  "reservation_id"?: string | null;
  "run_id"?: string | null;
  "shadow_id": string;
  "status": ShadowStatus;
  "type": "routing_shadow_recorded";
} | {
  "checkpoint": Checkpoint;
  "run_id": string;
  "type": "checkpoint_saved";
  "work_unit_id"?: string | null;
} | {
  "origin": PlanOrigin;
  "plan": ExecutionPlanSpec;
  "plan_id": string;
  "reason"?: string | null;
  "supersedes"?: string | null;
  "type": "execution_planned";
  "version": number;
} | {
  "from": WorkUnitStatus;
  "key": string;
  "reason": string;
  "run_id"?: string | null;
  "to": WorkUnitStatus;
  "type": "work_unit_transitioned";
  "work_unit_id": string;
} | {
  "cwd": string;
  "failed": Array<FailedWorkUnitCheck>;
  "key": string;
  "run_id": string;
  "type": "work_unit_checks_failed";
  "work_unit_id": string;
} | {
  "changed_fields"?: Array<string>;
  "key": string;
  "plan_id": string;
  "plan_version": number;
  "type": "work_unit_spec_overridden";
  "work_unit_id": string;
} | {
  "decision": ExecutionGateDecision;
  "type": "execution_gated";
} | {
  "decision": RouteDecision;
  "type": "execution_routed";
} | {
  "mode": ExecutionMode;
  "note"?: string | null;
  "previous"?: ExecutionHintSpec | null;
  "previous_decision"?: ExecutionGateDecision | null;
  "replan"?: boolean;
  "source": string;
  "type": "execution_hint_set";
} | {
  "class": string;
  "key": string;
  "origin": RepairOrigin;
  "type": "repair_scheduled";
  "unit"?: RepairUnit | null;
  "work_unit_id": string;
} | {
  "account"?: string | null;
  "calibration"?: QuotaCalibration | null;
  "list_price_usd"?: number | null;
  "method": QuotaMethod;
  "run_id": string;
  "source": string;
  "type": "quota_estimated";
  "weighted_tokens": number;
  "weights_version": string;
  "windows": Array<QuotaWindowUse>;
  "work_unit_id"?: string | null;
} | {
  "base"?: string | null;
  "branch": string;
  "commit": string;
  "key": string;
  "type": "work_unit_committed";
  "work_unit_id": string;
} | {
  "checks"?: Array<PhaseCheckResult>;
  "head": string;
  "merged": Array<PhaseMerged>;
  "phase": string;
  "type": "phase_integrated";
  "work_unit_id": string;
} | {
  "cmd": string;
  "index": number;
  "key": string;
  "log_path": string;
  "started_at": string;
  "total": number;
  "type": "integration_check_started";
  "work_unit_id": string;
} | {
  "cmd": string;
  "duration_ms": number;
  "exit"?: number | null;
  "health"?: HealthEvidence | null;
  "index": number;
  "key": string;
  "pass": boolean;
  "timed_out"?: boolean;
  "total": number;
  "type": "integration_check_finished";
  "work_unit_id": string;
} | {
  "cmd": string;
  "index": number;
  "key": string;
  "log_path": string;
  "run_id": string;
  "started_at": string;
  "total": number;
  "type": "work_unit_check_started";
  "work_unit_id": string;
} | {
  "cmd": string;
  "duration_ms": number;
  "exit"?: number | null;
  "health"?: HealthEvidence | null;
  "index": number;
  "key": string;
  "pass": boolean;
  "run_id": string;
  "timed_out"?: boolean;
  "total": number;
  "type": "work_unit_check_finished";
  "work_unit_id": string;
} | {
  "key": string;
  "run_id": string;
  "type": "work_unit_checks_handed_off";
  "work_unit_id": string;
} | {
  "branch": string;
  "child_task": TaskId;
  "head_sha": string;
  "key": string;
  "merge_candidate_sha": string;
  "phase": string;
  "repo_id": RepoId;
  "target_sha": string;
  "type": "merge_candidate_stale";
  "work_unit_id": string;
} | {
  "failure": string;
  "key": string;
  "source": AutoReplanSource;
  "type": "auto_replan_requested";
} | {
  "plan_id": string;
  "reason": string;
  "type": "work_units_serialized";
} | {
  "phases"?: Array<string>;
  "plan_id": string;
  "source": PauseSource;
  "type": "pause_points_resolved";
} | {
  "phase": string;
  "report": PhaseReport;
  "type": "phase_reported";
} | {
  "delta"?: ProjectPlanDelta | null;
  "milestones": Array<ProposedMilestone>;
  "plan": ProjectPlanSpec;
  "project_id": ProjectId;
  "supersedes"?: number | null;
  "type": "project_plan_proposed";
  "version": number;
} | {
  "approved": boolean;
  "by"?: string | null;
  "note"?: string | null;
  "project_id": ProjectId;
  "type": "project_plan_decided";
  "version": number;
} | {
  "child_task_id": TaskId;
  "depth": number;
  "plan_id": string;
  "type": "child_task_created";
  "unit_key": string;
} | {
  "child_task_id": TaskId;
  "plan_id": string;
  "stage": string;
  "type": "child_adopted";
  "unit_key": string;
} | {
  "action": UnitGateAction;
  "declared": UnitDeclared;
  "depth": number;
  "gate": ExecutionMode;
  "plan_id": string;
  "reason"?: string;
  "score"?: number;
  "threshold": number;
  "type": "unit_gate_overridden";
  "unit_key": string;
} | {
  "decision": DecisionRequest;
  "type": "decision_requested";
} | {
  "by": string;
  "id": string;
  "note"?: string | null;
  "option": string;
  "type": "decision_answered";
} | {
  "id": string;
  "reason": string;
  "type": "decision_withdrawn";
} | {
  "plan_id": string;
  "reasons": Array<string>;
  "type": "plan_approval_requested";
} | {
  "detail": string;
  "head": string;
  "release": string;
  "type": "delivery_prepare_failed";
} | {
  "by": string;
  "head": string;
  "note"?: string | null;
  "reason": PrepareFailureCloseReason;
  "release"?: string | null;
  "type": "delivery_prepare_failure_closed";
} | {
  "detail": string;
  "head"?: string | null;
  "reason": DeliverySkipReason;
  "type": "delivery_skipped";
} | {
  "commit_error"?: string | null;
  "commit_sha"?: string | null;
  "date": string;
  "deleted": number;
  "fixed": number;
  "merged": number;
  "new": number;
  "push": string;
  "push_detail"?: string | null;
  "type": "knowledge_curation_applied";
} | {
  "origin": string;
  "request": IntegrationRequest;
  "type": "integration_requested";
} | {
  "answer": string;
  "by"?: string | null;
  "note"?: string | null;
  "request_id": string;
  "type": "integration_answered";
} | {
  "by": string;
  "integrate_task_id": TaskId;
  "request_id": string;
  "type": "integrate_task_requested";
} | {
  "detail": string;
  "integrate_task_id": TaskId;
  "outcome": string;
  "request_id": string;
  "type": "integrate_task_settled";
} | {
  "added"?: Array<string>;
  "removed"?: Array<string>;
  "restored"?: Array<string>;
  "source": string;
  "type": "model_catalog_changed";
} | {
  "actor": string;
  "model_id"?: string | null;
  "previous"?: string | null;
  "source": string;
  "tier": Tier;
  "type": "model_role_assignment_changed";
} | {
  "absolute_expires_at"?: number | null;
  "actor": string;
  "device_id": string;
  "expires_at": number;
  "method": TrustedDeviceMethod;
  "name": string;
  "type": "trusted_device_registered";
} | {
  "actor": string;
  "device_id": string;
  "expires_at": number;
  "type": "trusted_device_used";
} | {
  "actor": string;
  "device_id": string;
  "reason": TrustedDeviceRevokeReason;
  "type": "trusted_device_revoked";
} | {
  "actor": string;
  "device_id"?: string | null;
  "reason": TrustedDeviceRejectReason;
  "type": "trusted_device_rejected";
} | {
  "detail": string;
  "path"?: Array<DecisionPathEntry>;
  "reason"?: string;
  "since"?: string;
  "task_id": TaskId;
  "type": "stall_detected";
} | {
  "applied_by"?: CosDigestAppliedBy | null;
  "bundle_sha256": string;
  "call_site": string;
  "canary_bps"?: number | null;
  "canary_selected"?: boolean;
  "domain": ScriptDomain;
  "elapsed_us": number;
  "error"?: CompareError | null;
  "fallback"?: CosDigestFallback | null;
  "generation": string;
  "host_api": string;
  "input"?: unknown;
  "input_digest": string;
  "input_truncated": boolean;
  "isolate_epoch": number;
  "normalized": Array<string>;
  "outcome": CompareOutcome;
  "run_id"?: string | null;
  "rust": unknown;
  "safety_violations": Array<string>;
  "ts"?: unknown;
  "type": "script_compare_recorded";
} | {
  "actor": string;
  "domain": ScriptDomain;
  "from_generation"?: string | null;
  "from_mode": ScriptMode;
  "reason": string;
  "to_generation"?: string | null;
  "to_mode": ScriptMode;
  "type": "script_domain_mode_changed";
  "version": number;
};

export type EventRow = {
  "event": Event;
  "id": number;
  "seq": number;
  "task_id": TaskId;
  "ts": string;
};

export type EventsPage = {
  "has_more": boolean;
  "items": Array<EventRow>;
};

export type EvidenceMode = "none" | "pinned" | "latest";

export type EvidenceSnapshot = {
  "evidence_version": string;
  "n": number;
  "pass": number;
  "pass_lower": number;
  "pass_upper": number;
  "quota_cost_per_pass"?: number | null;
  "quota_per_run": {
  [key: string]: number;
};
  "timeout_rate": number;
  "usd_per_pass"?: number | null;
  "wall_p90_s"?: number | null;
};

export type EvidenceView = {
  "command"?: string | null;
  "criterion": number;
  "exit"?: number | null;
  "stdout_tail"?: string | null;
};

export type ExclusionReason = "UnknownSource" | "ModelNotDeclared" | "ModelHintMismatch" | "NoCompatibleRoute" | "AccountUnavailable" | "SourceQuota" | "AccountQuota" | "Cooldown" | "SourceConcurrency" | "AccountConcurrency" | "NoDeclaredDefault" | "AuthFailed" | "CosReservation" | "CosRunLimit";

export type ExecutionChildSpec = {
  "acceptance": Array<Criterion>;
  "depends_on"?: Array<string>;
  "features"?: TaskFeatureHints | null;
  "genre"?: string | null;
  "key": string;
  "objective": string;
  "requirements"?: TaskRequirements;
  "skills"?: Array<string>;
  "title": string;
};

export type ExecutionGateDecision = {
  "depth"?: number | null;
  "mode": ExecutionMode;
  "policy_version": string;
  "rule_id": string;
  "score": number;
  "shadow": boolean;
  "signals"?: Array<GateSignal>;
  "source": GateSource;
  "threshold": number;
};

export type ExecutionHintSpec = {
  "explicit": boolean;
  "mode": ExecutionMode;
};

export type ExecutionMetrics = {
  "behind_target_age_seconds"?: number | null;
  "behind_target_commits"?: number | null;
  "behind_target_observed_at"?: string | null;
  "budget_exhausted_by_kind"?: {
  [key: string]: number;
};
  "continuation"?: ContinuationMetrics;
  "continuations": number;
  "cost_usd"?: number | null;
  "cost_usd_complete"?: boolean;
  "final_status": Status;
  "gate_mode"?: ExecutionMode | null;
  "gate_shadow"?: boolean;
  "has_plan"?: boolean;
  "max_turn_failures": number;
  "peak_context_tokens"?: number | null;
  "quota"?: Array<QuotaUse>;
  "quota_unknown_runs"?: number;
  "repairs_by_class"?: {
  [key: string]: number;
};
  "repairs_total": number;
  "replans": number;
  "retries": number;
  "runs_by_role"?: {
  [key: string]: number;
};
  "total_cache_read_tokens"?: number | null;
  "total_input_tokens"?: number | null;
  "total_output_tokens"?: number | null;
  "wall_ms"?: number | null;
  "work_units_done": number;
  "work_units_total": number;
};

export type ExecutionMetricsGroup = {
  "completion_rate"?: number | null;
  "continuation"?: ContinuationMetrics;
  "continuation_by_work_unit"?: {
  [key: string]: ContinuationMetrics;
};
  "continuations": number;
  "cost_usd_complete"?: boolean;
  "done": number;
  "failed": number;
  "key": string;
  "max_turn_failures": number;
  "other": number;
  "quota"?: Array<QuotaUse>;
  "repairs": number;
  "replans": number;
  "rollup"?: RollupMetrics | null;
  "tasks": number;
};

export type ExecutionMetricsSummary = {
  "accounts_now"?: Array<AccountNowView>;
  "continuation"?: ContinuationMetrics;
  "continuation_by_work_unit"?: {
  [key: string]: ContinuationMetrics;
};
  "group_by": string;
  "groups": Array<ExecutionMetricsGroup>;
  "since"?: string | null;
  "total_tasks": number;
};

export type ExecutionMode = "atomic" | "compound";

export type ExecutionPhase = "planning" | "executing" | "repairing" | "verifying" | "awaiting_human" | "awaiting_plan_approval";

export type ExecutionPlanOverview = {
  "id": string;
  "origin": PlanOrigin;
  "phases"?: Array<PhaseSpec>;
  "rationale": string;
  "serialized_reason"?: string | null;
  "version": number;
  "versions": Array<ExecutionPlanVersionSummary>;
  "work_units": Array<ExecutionWorkUnitView>;
};

export type ExecutionPlanSpec = {
  "children"?: Array<ExecutionChildSpec>;
  "decisions"?: Array<DecisionSpec>;
  "design_brief"?: DesignBrief | null;
  "phases"?: Array<PhaseSpec>;
  "rationale": string;
  "schema": string;
  "stages"?: Array<StageSpec>;
  "units"?: Array<PlanUnitSpec>;
  "work_units"?: Array<WorkUnitSpec>;
};

export type ExecutionPlanVersionSummary = {
  "created_at": string;
  "id": string;
  "origin": PlanOrigin;
  "reason"?: string | null;
  "status": PlanStatus;
  "superseded_at"?: string | null;
  "version": number;
};

export type ExecutionPlanVersionView = {
  "created_at": string;
  "id": string;
  "origin": PlanOrigin;
  "planner_run_id"?: string | null;
  "status": PlanStatus;
  "superseded_at"?: string | null;
  "version": number;
};

export type ExecutionPlanView = {
  "adoptions"?: Array<AdoptionOutcome>;
  "created_at": string;
  "decisions_raised"?: number;
  "id": string;
  "origin": PlanOrigin;
  "plan": ExecutionPlanSpec;
  "planner_run_id"?: string | null;
  "replan"?: ReplanDiff | null;
  "serialized_reason"?: string | null;
  "status": PlanStatus;
  "superseded_at"?: string | null;
  "task_id": string;
  "version": number;
  "versions"?: Array<ExecutionPlanVersionView>;
  "work_units": Array<WorkUnitView>;
};

export type ExecutionView = {
  "gate"?: ExecutionGateDecision | null;
  "metrics": ExecutionMetrics;
  "phase"?: ExecutionPhase | null;
  "phase_checkpoint"?: PhaseCheckpointView | null;
  "plan"?: ExecutionPlanOverview | null;
  "plan_approval"?: PlanApprovalView | null;
  "route"?: RouteDecision | null;
};

export type ExecutionWorkUnitView = {
  "assignee"?: string | null;
  "blocked_reason"?: WorkUnitBlockedReason | null;
  "branch"?: string | null;
  "check_progress"?: IntegrationCheckProgress | null;
  "child_task_id"?: string | null;
  "continuations": number;
  "created_at": string;
  "depends_on": Array<string>;
  "expected_write_paths"?: Array<string> | null;
  "harness"?: string | null;
  "head_commit"?: string | null;
  "id": string;
  "integrated_commit"?: string | null;
  "key": string;
  "kind": WorkUnitKind;
  "lane"?: Tier | null;
  "last_checkpoint"?: Checkpoint | null;
  "last_reason"?: string | null;
  "model"?: string | null;
  "phase"?: string | null;
  "retries": number;
  "running_run_id"?: string | null;
  "runs": number;
  "seq": number;
  "status": WorkUnitStatus;
  "title": string;
  "updated_at": string;
};

export type FailedWorkUnitCheck = {
  "cmd": string;
  "detail": string;
  "expect_exit": number;
};

export type FailureClass = "infra" | "work";

export type FailureSummary = {
  "class": FailureClass;
  "delivered_release"?: string | null;
  "reason": string;
};

export type FeatureStage = "dispatch" | "proxy";

export type FileDiffStat = {
  "added": number;
  "deleted": number;
};

export type FileIntent = {
  "path": string;
  "source": SideIntent;
  "target": SideIntent;
};

export type FrameKind = "standing_rule" | "decision" | "approval";

export type GateSignal = {
  "detail": string;
  "name": string;
  "weight": number;
};

export type GateSource = "policy" | "human" | "hint";

export type GenreConfigView = {
  "capabilities"?: Array<string>;
  "default_role"?: string | null;
  "description": string;
  "id": string;
  "input_artifacts"?: Array<string>;
  "output_artifacts"?: Array<string>;
  "roles": Array<string>;
};

export type Graph = {
  "edges": Array<GraphEdge>;
  "nodes": Array<GraphNode>;
};

export type GraphEdge = {
  "from": TaskId;
  "kind": string;
  "to": TaskId;
};

export type GraphNode = {
  "id": TaskId;
  "kind": TaskKind;
  "parent_id"?: TaskId | null;
  "role"?: string | null;
  "status": Status;
  "title": string;
};

export type GuardedStage = {
  "guard": StageGuardKind;
  "id": string;
  "kind": StageRiskKind;
  "stage": string;
};

export type HaltState = "paused" | "cancelled" | "archived";

export type HarnessCandidateView = {
  "model_id": string;
  "source_id": string;
};

export type HarnessErrorClass = "supply" | "infra" | "lease_expired" | "idle_timeout";

export type HarnessOrderRecord = {
  "declared": Array<string>;
  "enabled": boolean;
  "execution_class": string;
  "ordered": Array<string>;
  "scores": {
  [key: string]: number;
};
  "switched": boolean;
  "tolerance": number;
  "tripped": boolean;
};

export type HarnessPrefs = {
  "allowed"?: Array<string>;
  "default"?: string | null;
};

export type HarnessRuleView = {
  "execution_class"?: string | null;
  "genre"?: string | null;
  "required_capabilities": Array<string>;
  "requires_repo"?: boolean | null;
  "role"?: string | null;
};

export type HarnessView = {
  "api_formats": Array<string>;
  "capabilities": Array<string>;
  "execution_class_defaults": Array<string>;
  "id": string;
  "kind": string;
  "route_defaults": Array<HarnessCandidateView>;
  "rules": Array<HarnessRuleView>;
  "source_kinds": Array<string>;
};

export type Health = {
  "api_version": string;
  "celeris_version": string;
  "cos_policy_version"?: string | null;
  "db": DbInfo;
  "instance_id": string;
  "mode": string;
  "now": string;
  "pricing_version": string;
  "release": string;
  "role": string;
  "schema_version": number;
  "started_at": string;
};

export type HealthEvidence = {
  "base_sha": string;
  "blocking"?: Array<string>;
  "checker"?: CheckerId | null;
  "head_sha": string;
  "head_tree": string;
  "policy_sha256": string;
  "reason"?: string | null;
  "repo_id": RepoId;
  "report_sha256": string;
  "reused_from"?: string | null;
  "reviewable": boolean;
  "tool_version": string;
  "verdict": HealthVerdict;
};

export type HealthRepeatSite = {
  "key": string;
  "kind": "work_unit";
} | {
  "key": string;
  "kind": "phase";
} | {
  "kind": "review";
};

export type HealthRepeatSource = {
  "at": string;
  "site": HealthRepeatSite;
  "task": TaskRef;
};

export type HealthVerdict = "pass" | "fail" | "error" | "policy_only" | "not_applicable";

export type HumanAttestation = {
  "payload": string;
  "signature": string;
};

export type HumanGateKind = "plan_approval" | "stage_review" | "phase_checkpoint";

export type HumanInboxCounts = {
  "by_kind": {
  [key: string]: number;
};
  "total": number;
};

export type HumanInboxView = {
  "counts": HumanInboxCounts;
  "items": Array<InboxItem>;
  "suppressed": {
  [key: string]: number;
};
};

export type ImplicitAccountLive = {
  "in_use": number;
  "models"?: Array<string>;
  "source": string;
};

export type InFlight = {
  "kind": InFlightKind;
  "provider": string;
  "run_id": string;
  "since": string;
  "task_id": TaskId;
};

export type InFlightKind = "worker" | "reviewer";

export type Inbox = {
  "approvals": Array<ApprovalItem>;
  "attention": Array<AttentionItem>;
  "browser_waits": Array<BrowserWaitItem>;
  "counts": InboxCounts;
  "decisions": Array<DecisionInboxItem>;
  "drafts": Array<DraftGroup>;
  "questions": Array<QuestionItem>;
  "suppressed": {
  [key: string]: number;
};
};

export type InboxAnswer = {
  "body_schema": {
  [key: string]: string;
};
  "method": string;
  "native"?: InboxNativeOp | null;
  "path": string;
};

export type InboxAnswerBody = {
  "note"?: string | null;
  "option"?: string;
  "payload"?: unknown;
};

export type InboxAnswerResult = {
  "item_id": string;
  "removed": boolean;
  "result": unknown;
};

export type InboxBlocking = {
  "root"?: TaskRef | null;
  "summary": string;
  "tasks": Array<TaskRef>;
  "units": Array<string>;
};

export type InboxCounts = {
  "approvals": number;
  "attention": number;
  "browser_waits": number;
  "by_status": {
  [key: string]: number;
};
  "decisions": number;
  "drafts": number;
  "questions": number;
};

export type InboxItem = {
  "age_secs": number;
  "answer": InboxAnswer;
  "blocked_by": Array<string>;
  "blocking": InboxBlocking;
  "created_at": string;
  "detail"?: string | null;
  "digest_at"?: string | null;
  "due_at"?: string | null;
  "id": string;
  "kind": InboxKind;
  "links": Array<InboxLink>;
  "options": Array<InboxOption>;
  "project_id"?: string | null;
  "recommended"?: string | null;
  "route"?: string | null;
  "task"?: TaskRef | null;
  "title": string;
  "urgency"?: Urgency | null;
};

export type InboxKind = "decision" | "plan_gate" | "phase_gate" | "authorization" | "browser_wait" | "question" | "acceptance_check" | "draft_accept" | "project_plan" | "failed" | "unroutable" | "cluster_login" | "credential_wait" | "disk_full" | "delivery_skipped" | "delivery_prepare_failed" | "integration_request" | "unintegrated" | "stalled" | "project_stalled" | "human_wait_aging" | "release_unpromoted" | "task_unscheduled" | "review_resync_halted" | "health_repeat" | "dependents_reopened" | "script_control";

export type InboxLink = {
  "href": string;
  "label": string;
};

export type InboxNativeOp = {
  "method": string;
  "path": string;
};

export type InboxOption = {
  "effect": string;
  "key": string;
  "label": string;
  "needs_note": boolean;
};

export type InputCondition = {
  "op": ConditionOp;
  "path": string;
  "value": unknown;
};

export type InstanceRole = "active" | "standby" | "draining" | "verify";

export type IntegrateBody = {
  "confirm"?: boolean;
  "method": IntegrationMethod;
  "note"?: string | null;
};

export type IntegrateResult = {
  "child_task_id"?: string | null;
  "integration": TaskIntegration;
};

export type IntegrationActionResult = {
  "integrated": boolean;
  "reason"?: string | null;
  "state": TaskRepoIntegrationState;
};

export type IntegrationCheckDone = {
  "cmd": string;
  "duration_ms": number;
  "exit"?: number | null;
  "index": number;
  "pass": boolean;
  "timed_out": boolean;
};

export type IntegrationCheckProgress = {
  "current"?: IntegrationCheckRunning | null;
  "finished": Array<IntegrationCheckDone>;
  "total": number;
};

export type IntegrationCheckRunning = {
  "cmd": string;
  "index": number;
  "started_at": string;
};

export type IntegrationId = string;

export type IntegrationList = {
  "items": Array<TaskRepoIntegrationState>;
};

export type IntegrationMethod = "merge" | "pr" | "discard";

export type IntegrationRepairExhaustReason = "limit_reached" | "plan_issue" | "work_unit_failed" | "budget_exhausted" | "result_untrusted" | "abort_failed" | "worktree_unavailable";

export type IntegrationRepairState = "scheduled" | "resolved" | "exhausted";

export type IntegrationRepairView = {
  "attempt": number;
  "before_sha"?: string | null;
  "conflict_files"?: Array<string>;
  "fallback"?: boolean | null;
  "max_attempts": number;
  "reason"?: IntegrationRepairExhaustReason | null;
  "rollback_to_sha"?: string | null;
  "state": IntegrationRepairState;
  "target_ref"?: string | null;
  "target_sha": string;
  "work_unit_id"?: string | null;
};

export type IntegrationRequest = {
  "actions": Array<ResolutionAction>;
  "candidate_sha"?: string | null;
  "conflict_files": Array<string>;
  "intent": Array<FileIntent>;
  "merge_base"?: string | null;
  "reason": string;
  "recommendation": string;
  "source_branch": string;
  "source_sha": string;
  "target_branch": string;
  "target_sha": string;
};

export type IntegrationState = "done" | "open" | "merged" | "closed" | "conflict" | "failed";

export type IntegrationView = {
  "actor": string;
  "branch": string;
  "checked_at": string;
  "head": string;
  "reason"?: string | null;
  "repo": string;
  "repo_id": RepoId;
  "state": TaskRepoIntegrationStatus;
};

export type IntegrationWaitCause = "unmerged" | "delivery_skipped" | "held" | "discarded" | "reading";

export type KeptDependent = {
  "task_id": TaskId;
  "why": KeptReason;
};

export type KeptReason = {
  "reason": "retried";
  "successor": TaskId;
} | {
  "reason": "other_dependency";
  "unresolved": Array<TaskId>;
};

export type KnowledgeAcceptBody = {
  "overwrite"?: boolean;
  "path"?: string | null;
};

export type KnowledgeCandidate = {
  "body": string;
  "confidence"?: Confidence | null;
  "created"?: string | null;
  "html": string;
  "id": string;
  "op"?: string | null;
  "path": string;
  "provenance"?: Array<KnowledgeCandidateProvenance>;
  "scope"?: string | null;
  "sources"?: Array<string>;
  "tags"?: Array<string>;
  "target": string;
  "target_exists": boolean;
  "title": string;
};

export type KnowledgeCandidateProvenance = {
  "attachment_id": string;
  "media_type": string;
  "message_id"?: string | null;
  "name": string;
  "pinned_at": string;
  "request_text"?: string | null;
  "sha256": string;
  "size_bytes": number;
  "thread_id": string;
};

export type KnowledgeInbox = {
  "initialized": boolean;
  "items": Array<KnowledgeCandidate>;
  "root": string;
};

export type KnowledgeItem = {
  "confidence"?: Confidence | null;
  "path": string;
  "scope"?: string | null;
  "sources"?: Array<string>;
  "tags"?: Array<string>;
  "title": string;
  "updated"?: string | null;
};

export type KnowledgeMount = {
  "docs"?: string | null;
  "kind": MountKind;
  "name"?: string | null;
  "path"?: string | null;
  "scope"?: string | null;
};

export type KnowledgePage = {
  "confidence"?: Confidence | null;
  "etag"?: string | null;
  "history": Array<DocCommit>;
  "html": string;
  "path": string;
  "raw": string;
  "root": string;
  "scope"?: string | null;
  "sources"?: Array<string>;
  "tags"?: Array<string>;
  "title": string;
  "too_large": boolean;
  "updated"?: string | null;
};

export type KnowledgePagePutBody = {
  "body": string;
  "etag"?: string | null;
  "message"?: string | null;
  "path": string;
};

export type KnowledgePageRef = {
  "criterion_idx": number;
  "path": string;
};

export type KnowledgePageResult = {
  "etag"?: string | null;
  "path": string;
  "sha": string;
  "unchanged": boolean;
};

export type KnowledgeRecordBody = {
  "attachment_ids"?: Array<string>;
  "body": string;
  "confidence"?: Confidence | null;
  "path"?: string | null;
  "scope": string;
  "sources"?: Array<string>;
  "tags"?: Array<string>;
  "title": string;
};

export type KnowledgeRecordResult = {
  "attachment_ids": Array<string>;
  "id": string;
  "op"?: string | null;
  "path": string;
  "scope"?: string | null;
  "sha": string;
  "target": string;
};

export type KnowledgeRejectResult = {
  "id": string;
  "sha": string;
};

export type KnowledgeTree = {
  "generated_at"?: string | null;
  "inbox_count": number;
  "initialized": boolean;
  "items": Array<KnowledgeItem>;
  "q"?: string | null;
  "root": string;
  "scope"?: string | null;
  "scopes"?: Array<string>;
  "truncated": boolean;
};

export type KnowledgeUse = {
  "failed"?: number;
  "get": number;
  "record": number;
  "search": number;
};

export type LaneAssistRecord = {
  "base_lane": string;
  "basis": string;
  "call_id"?: string | null;
  "classifier_status": ClassifierStatus;
  "final_lane": string;
  "fixed_lane"?: string | null;
  "jev_confidence"?: number | null;
  "jev_confidence_missing"?: boolean;
  "jev_lane"?: string | null;
  "jev_specificity"?: string | null;
  "mode": string;
  "observed_snapshot"?: string | null;
  "overridden_by"?: string | null;
  "proposed_lane"?: string | null;
  "real_api_verified": boolean;
  "response_model"?: string | null;
};

export type LaneDecision = {
  "clamped_by"?: string | null;
  "escalation"?: string | null;
  "features": TaskFeatures;
  "hint"?: Tier | null;
  "lane": Tier;
  "policy_version": string;
  "proposed": Tier;
  "reasons"?: Array<string>;
  "rule_id": string;
  "source": TierSource;
};

export type Lease = {
  "expires_at": string;
  "worker_run_id": string;
};

export type Level = "low" | "medium" | "high";

export type LlmCelerisTierView = {
  "resolves_to"?: string | null;
  "tier": string;
};

export type LlmSourceAccountView = {
  "cooldown_reason"?: string | null;
  "cooldown_until"?: number | null;
  "id": string;
  "logged_in": boolean;
  "remaining"?: number | null;
  "remaining_long"?: number | null;
  "remaining_short"?: number | null;
};

export type LlmSourceBilledCostView = {
  "cash_usd"?: number | null;
};

export type LlmSourceCostView = {
  "assumptions"?: Array<string>;
  "billed": LlmSourceBilledCostView;
  "effective_usd"?: number | null;
  "opportunity": LlmSourceOpportunityCostView;
};

export type LlmSourceFreshnessView = {
  "age_secs"?: number | null;
  "expires_at"?: string | null;
  "observed_at"?: string | null;
  "stale": boolean;
};

export type LlmSourceOpportunityCostView = {
  "resource_usd"?: number | null;
  "shadow_usd"?: number | null;
};

export type LlmSourceStateView = {
  "cost"?: LlmSourceCostView | null;
  "deployment_id": string;
  "freshness": LlmSourceFreshnessView;
  "latency_ms"?: number | null;
  "pressure"?: number | null;
  "quota_remaining"?: number | null;
  "quota_reset_at"?: string | null;
  "reachability": string;
  "unknown"?: Array<string>;
};

export type LlmSourceView = {
  "accounts": Array<LlmSourceAccountView>;
  "deployments"?: Array<LlmSourceStateView>;
  "enabled": boolean;
  "id": string;
  "kind": string;
  "last_hour_completion_tokens": number;
  "last_hour_prompt_tokens": number;
  "last_hour_requests": number;
  "reachable"?: boolean | null;
  "unreachable_reason"?: string | null;
};

export type LlmSourcesView = {
  "celeris_tiers"?: Array<LlmCelerisTierView>;
  "sources": Array<LlmSourceView>;
};

export type LocalMachineView = {
  "hostname"?: string | null;
  "id": string;
  "in_use"?: number | null;
  "max_concurrency": LocalSetting2;
  "scratch_root"?: string | null;
  "updated_at"?: string | null;
  "workspace_root": LocalSetting;
};

export type LocalSetting = {
  "apply": LocalSettingApply;
  "config_value": string;
  "source": SettingSource;
  "value": string;
};

export type LocalSetting2 = {
  "apply": LocalSettingApply;
  "config_value": number;
  "source": SettingSource;
  "value": number;
};

export type LocalSettingApply = "new_tasks" | "next_tick";

export type LocalSettingsPutBody = {
  "max_concurrency"?: number | null;
  "workspace_root"?: string | null;
};

export type ManifestRule = "shape" | "unsupported_claim" | "unresolved_reference" | "contradicted" | "hidden_uncertainty" | "refute_removed" | "secret" | "other_project" | "idempotency" | "id_conflict";

export type ManifestSignoffView = {
  "answered_at"?: string | null;
  "answered_by"?: string | null;
  "decision_id"?: string | null;
  "decision_status"?: DecisionStatus | null;
  "key": string;
  "state": SignoffState;
};

export type ManifestView = {
  "claims": Array<unknown>;
  "current_sha256"?: string | null;
  "evidence": Array<unknown>;
  "file_matches_record": boolean;
  "limitations": Array<unknown>;
  "manifest_id": string;
  "name": string;
  "open_questions": Array<unknown>;
  "project_id"?: string | null;
  "recorded_sha256": string;
  "reproduction": Array<unknown>;
  "signoff": ManifestSignoffView;
  "strong_warnings": Array<string>;
  "target"?: unknown;
  "task_id": string;
  "unsupported_claims": Array<string>;
  "version": number;
  "versions": Array<number>;
  "violations": Array<ManifestViolation>;
};

export type ManifestViolation = {
  "code": string;
  "detail": string;
  "path": string;
  "rule": ManifestRule;
};

export type McpCall = {
  "at": string;
  "client_id": string;
  "error_kind"?: string | null;
  "id": string;
  "latency_ms": number;
  "ok": boolean;
  "request"?: string | null;
  "tool": string;
};

export type McpCallsView = {
  "items": Array<McpCall>;
};

export type McpClient = {
  "created_at": string;
  "id": string;
  "last_used_at"?: string | null;
  "name": string;
  "revoked_at"?: string | null;
  "scopes"?: Array<McpScope>;
  "token_hash"?: string | null;
};

export type McpClientsView = {
  "items": Array<McpClient>;
};

export type McpScope = "knowledge:read" | "knowledge:propose" | "tasks:read" | "tasks:interact" | "tasks:control" | "tasks:decide" | "console:instruct" | "org:read" | "org:write" | "skills:read" | "skills:write" | "db:read" | "api:read" | "discussion:read" | "discussion:propose";

export type MemoryView = {
  "notes": string;
  "notes_path": string;
  "project"?: string | null;
  "project_path"?: string | null;
};

export type Message = {
  "created_at": string;
  "id": MessageId;
  "metadata"?: MessageMetadata | null;
  "node_id": string;
  "project_id"?: ProjectId | null;
  "role": MessageRole;
  "run_id"?: string | null;
  "task_id"?: TaskId | null;
  "text": string;
};

export type MessageAccepted = {
  "message_id": string;
  "task_id": TaskId;
};

export type MessageActionFailure = {
  "kind": string;
  "reason": string;
};

export type MessageActionResult = {
  "kind": string;
  "milestone_id"?: MilestoneId | null;
  "project_id"?: ProjectId | null;
  "summary": string;
  "task_id"?: TaskId | null;
};

export type MessageId = string;

export type MessageList = {
  "items": Array<Message>;
};

export type MessageMetadata = {
  "actions_executed"?: Array<MessageActionResult>;
  "actions_failed"?: Array<MessageActionFailure>;
  "author"?: string | null;
};

export type MessagePostBody = {
  "project_id"?: ProjectId | null;
  "text": string;
};

export type MessageRole = "user" | "node";

export type Milestone = {
  "created_at": string;
  "description"?: string;
  "id": MilestoneId;
  "paused_from"?: MilestoneStatus | null;
  "plan_key"?: string | null;
  "project_id": ProjectId;
  "seq": number;
  "status": MilestoneStatus;
  "title": string;
  "updated_at": string;
};

export type MilestoneCreateBody = {
  "description"?: string | null;
  "status"?: MilestoneStatus | null;
  "title": string;
};

export type MilestoneDecideBody = {
  "decision": MilestoneDecision;
  "note"?: string | null;
};

export type MilestoneDecided = {
  "conversation_task_id"?: TaskId | null;
  "decision": MilestoneDecision;
  "message_id"?: string | null;
  "milestone": Milestone;
  "next_milestone"?: Milestone | null;
  "plan_task_id"?: TaskId | null;
};

export type MilestoneDecision = "ok" | "discuss" | "ng";

export type MilestoneId = string;

export type MilestoneLifecycle = {
  "cancelled_tasks"?: Array<TaskRef>;
  "milestone": Milestone;
};

export type MilestoneModify = {
  "acceptance"?: Array<Criterion> | null;
  "depends_on"?: Array<string> | null;
  "execution"?: ExecutionMode | null;
  "features"?: TaskFeatureHints | null;
  "genre"?: string | null;
  "key": string;
  "objective"?: string | null;
  "pause_after"?: PausePolicy | null;
  "reach_criteria"?: string | null;
  "repos"?: Array<string> | null;
  "skills"?: Array<string> | null;
  "title"?: string | null;
};

export type MilestonePatchBody = {
  "status": MilestoneStatus;
};

export type MilestoneReviewView = {
  "at": string;
  "message_id": string;
  "text": string;
};

export type MilestoneSpec = {
  "acceptance"?: Array<Criterion>;
  "depends_on"?: Array<string>;
  "execution"?: ExecutionMode | null;
  "features"?: TaskFeatureHints | null;
  "genre"?: string | null;
  "key": string;
  "objective": string;
  "pause_after"?: PausePolicy | null;
  "reach_criteria": string;
  "repos"?: Array<string>;
  "skills"?: Array<string>;
  "title": string;
};

export type MilestoneStatus = "proposed" | "approved" | "in_progress" | "reached" | "redesigned" | "paused" | "cancelled";

export type MilestoneView = {
  "created_at": string;
  "description"?: string;
  "id": MilestoneId;
  "paused_from"?: MilestoneStatus | null;
  "plan_key"?: string | null;
  "project_id": ProjectId;
  "proposal"?: Milestone | null;
  "review"?: MilestoneReviewView | null;
  "seq": number;
  "status": MilestoneStatus;
  "title": string;
  "updated_at": string;
};

export type ModeSource = "task" | "config";

export type ModelCatalogItem = {
  "available": boolean;
  "capabilities": unknown;
  "display_name"?: string | null;
  "first_seen": string;
  "last_seen": string;
  "model_id": string;
  "override"?: ModelCatalogOverrideView | null;
  "source": string;
};

export type ModelCatalogOverrideView = {
  "alias"?: string | null;
  "disabled"?: boolean;
  "note"?: string | null;
  "tier"?: Tier | null;
};

export type ModelCatalogView = {
  "items": Array<ModelCatalogItem>;
  "last_discovery": Array<DiscoveryRecordView>;
};

export type ModelPrefs = {
  "allowed_tiers"?: Array<Tier>;
  "tier"?: Tier | null;
};

export type MountKind = "kb" | "repo" | "dir" | "memory";

export type NewBrowserWait = {
  "credential"?: CredentialRef | null;
  "credential_policy_id"?: string | null;
  "operation"?: OperationIntent | null;
  "origin": string;
  "owner_id"?: string | null;
  "policy_hash": string;
  "policy_revision": number;
  "purpose": string;
  "reason": BrowserWaitReason;
  "resume_key": string;
  "run_id": string;
  "session_id": string;
  "trusted_login"?: TrustedLogin | null;
  "ttl_secs"?: number | null;
  "work_unit_id"?: string | null;
};

export type NewPlanSpec = {
  "goal": string;
  "max_retries"?: number;
  "max_turns"?: number;
  "max_wall_secs"?: number;
  "priority"?: number;
  "tier"?: Tier;
  "workspace"?: string | null;
};

export type NewTaskBody = {
  "acceptance": Array<CriterionSpec>;
  "aggregate"?: boolean;
  "assignee"?: string | null;
  "attachment_ids"?: Array<string>;
  "campaign"?: CampaignIdentity | null;
  "category"?: TaskCategory | null;
  "cluster"?: string | null;
  "depends_on"?: Array<TaskId>;
  "execution"?: ExecutionMode | null;
  "expected_write_paths"?: Array<string> | null;
  "features"?: TaskFeatureHints | null;
  "genre"?: string | null;
  "harness"?: string | null;
  "idempotency_key"?: string | null;
  "kind"?: TaskKind;
  "labels"?: Array<string>;
  "max_retries"?: number;
  "max_tokens"?: number | null;
  "max_turns"?: number | null;
  "max_wall_secs"?: number | null;
  "milestone_id"?: MilestoneId | null;
  "mode"?: TaskMode | null;
  "objective": string;
  "parent"?: TaskId | null;
  "pause_after"?: PausePolicy | null;
  "priority"?: PriorityInput | null;
  "project_id"?: ProjectId | null;
  "repos"?: Array<string>;
  "requirements"?: TaskRequirements;
  "role"?: string | null;
  "routing_override"?: RoutingOverride | null;
  "skills"?: Array<string>;
  "stages_hint"?: Array<StageHint>;
  "status"?: Status | null;
  "tier"?: Tier | null;
  "title": string;
  "unblocks"?: Array<TaskId>;
  "workspace"?: string | null;
  "workspace_mode"?: WorkspaceMode | null;
};

export type NodeSessionSummary = {
  "approx_tokens": number;
  "last_used_at": string;
  "node_id": string;
  "turns": number;
};

export type Notice = {
  "count": number;
  "first_at": string;
  "group_key": string;
  "id": NoticeId;
  "kind": NoticeKind;
  "last_at": string;
  "links"?: Array<NoticeLink>;
  "project_id"?: string | null;
  "read_at"?: string | null;
  "summary": string;
  "target"?: NoticeTarget | null;
  "task_id"?: string | null;
  "title": string;
};

export type NoticeId = string;

export type NoticeKind = "task_done" | "report" | "bad_news" | "secretary_reply" | "delivery" | "release" | "cron_run" | "auto_recovered" | "requeue_limit_near" | "disk" | "model_catalog";

export type NoticeLink = {
  "href": string;
  "label": string;
};

export type NoticeReadAllResult = {
  "marked": number;
};

export type NoticeReadResult = {
  "id": string;
  "read_at": string;
};

export type NoticeTarget = {
  "id": string;
  "kind": string;
};

export type NotificationKind = "cos_escalation" | "cos_fallback" | "inbox_new" | "digest" | "milestone_ready" | "approval_pending" | "question_blocked" | "bad_news" | "secretary_reply" | "cluster_login_needed" | "task_failed" | "phase_checkpoint" | "decision_requested" | "plan_approval" | "root_done_summary";

export type NotificationsView = {
  "items": Array<Notice>;
  "next_before"?: string | null;
  "unread": number;
};

export type NotifyRecent = {
  "attempts": number;
  "created_at": string;
  "error"?: string | null;
  "key": string;
  "kind": NotificationKind;
  "ok"?: boolean | null;
  "project_id"?: ProjectId | null;
  "sent_at"?: string | null;
};

export type NotifyTestResult = {
  "detail"?: string | null;
  "ok": boolean;
};

export type NotifyView = {
  "configured": boolean;
  "digest_last_sent_at"?: string | null;
  "fingerprint"?: string | null;
  "inbox_new_last_sent_at"?: string | null;
  "recent": Array<NotifyRecent>;
  "secret_id": string;
  "web_base_url"?: string | null;
};

export type OnChildFailure = "retry_then_ask" | "ignore";

export type OnNoAnswer = "hold" | "recommended" | "close";

export type OperationBody = {
  "basis"?: DelegatedBasis | null;
  "expected_revision"?: string | null;
  "idempotency_key": string;
  "instructed_by"?: string | null;
  "policy_version": string;
  "reason": string;
  "request": OperationRequest;
  "strategy"?: StrategyRef | null;
};

export type OperationIntent = {
  "action": string;
  "args_digest"?: string | null;
  "intent_id": string;
};

export type OperationRequest = {
  "body"?: unknown;
  "method": string;
  "path": string;
};

export type OperationView = {
  "action": string;
  "actor": string;
  "event_id"?: string | null;
  "expected_revision"?: string | null;
  "id": string;
  "idempotency_key": string;
  "payload": unknown;
  "policy_version": string;
  "reason": string;
  "request_hash": string;
  "result"?: unknown;
  "run_id": string;
  "state": string;
  "target_id": string;
  "target_kind": string;
  "thread_id": string;
};

export type OrgCreateBody = {
  "brief"?: string | null;
  "genre"?: string | null;
  "id": string;
  "kind": OrgKind;
  "name": string;
  "parent_id"?: string | null;
  "position"?: number | null;
  "profile"?: Profile | null;
};

export type OrgKind = "secretary" | "department" | "section";

export type OrgList = {
  "effective_profiles"?: Array<EffectiveProfile>;
  "items": Array<OrgNode>;
  "lead_sessions"?: Array<NodeSessionSummary>;
};

export type OrgNode = {
  "brief"?: string;
  "created_at": string;
  "genre"?: string | null;
  "id": string;
  "kind": OrgKind;
  "name": string;
  "parent_id"?: string | null;
  "position"?: number;
  "profile"?: Profile;
  "updated_at": string;
};

export type OrgPatchBody = {
  "brief"?: string | null;
  "genre"?: string | null;
  "kind"?: OrgKind | null;
  "name"?: string | null;
  "parent_id"?: string | null;
  "position"?: number | null;
  "profile"?: Profile | null;
};

export type OrgSkillMountBody = {
  "skill": string;
};

export type OutputEdit = {
  "find": Array<TextPart>;
  "path": string;
  "replace": Array<TextPart>;
};

export type OverrideBody = {
  "action": OverrideMode;
  "reason": string;
};

export type OverrideMode = "revoke" | "return";

export type OverrideResponse = {
  "action": string;
  "new_revision"?: string | null;
  "new_wait_id"?: string | null;
  "operation_id": string;
  "paused_task_ids": Array<string>;
  "remediation_task_id"?: string | null;
  "state": string;
};

export type ParentUnit = {
  "attempt"?: number;
  "plan_id": string;
  "stage": string;
  "task_id": TaskId;
  "unit_key": string;
};

export type PausePolicy = {
  "mode": "none";
} | {
  "mode": "each_phase";
} | {
  "mode": "after";
  "phases"?: Array<string>;
};

export type PauseSource = "human" | "agent";

export type PendingDependent = {
  "depends_on": Array<TaskId>;
  "task": TaskRef;
};

export type Permissions = {
  "approvals"?: Array<string>;
};

export type PhaseCheckResult = {
  "cmd": string;
  "health"?: HealthEvidence | null;
  "pass": boolean;
  "summary": string;
};

export type PhaseCheckpointView = {
  "report": PhaseReport;
  "report_idx"?: number | null;
};

export type PhaseGateAction = "continue" | "replan" | "withdraw";

export type PhaseGateRequest = {
  "action": PhaseGateAction;
  "note"?: string | null;
};

export type PhaseMerged = {
  "commit": string;
  "key": string;
  "parent_head"?: string | null;
  "skipped"?: boolean;
  "target_sha"?: string | null;
};

export type PhaseReport = {
  "artifact_paths"?: Array<string>;
  "child_units"?: Array<string>;
  "diff_stat"?: Array<string>;
  "integration"?: Array<string>;
  "next_phase"?: string | null;
  "next_phase_work_units"?: Array<string>;
  "phase": string;
  "phase_title": string;
  "phases_done"?: Array<string>;
  "quota_summary": string;
  "work_units"?: Array<string>;
};

export type PhaseSpec = {
  "key": string;
  "kind": WorkUnitKind;
  "title": string;
};

export type PlanApprovalStage = {
  "key": string;
  "review_human": boolean;
  "title": string;
  "units": Array<string>;
};

export type PlanApprovalView = {
  "plan_id": string;
  "reasons": Array<string>;
  "summary": string;
};

export type PlanDagNode = {
  "change"?: PlanNodeChange | null;
  "children_done": number;
  "children_total": number;
  "depends_on": Array<string>;
  "key": string;
  "milestone_id": MilestoneId;
  "milestone_status"?: MilestoneStatus | null;
  "quota"?: Array<QuotaUse>;
  "stop_reason"?: PlanStopReason | null;
  "task_id": TaskId;
  "task_status"?: Status | null;
  "title": string;
  "work_units_done": number;
  "work_units_total": number;
};

export type PlanDagProposal = {
  "nodes": Array<PlanDagNode>;
  "rationale": string;
  "supersedes"?: number | null;
  "version": number;
};

export type PlanGateAction = "approve" | "replan" | "withdraw";

export type PlanGateRequest = {
  "action": PlanGateAction;
  "note"?: string | null;
};

export type PlanNodeChange = "add" | "modify" | "remove" | "cancel";

export type PlanOrigin = "planner" | "human" | "repair" | "fixture";

export type PlanStatus = "active" | "superseded" | "completed" | "abandoned";

export type PlanStopReason = "failed" | "awaiting_human" | "question" | "awaiting_go" | "paused";

export type PlanUnitSpec = {
  "acceptance"?: Array<Criterion>;
  "adopt"?: TaskId | null;
  "budget"?: WorkUnitBudget | null;
  "checks"?: Array<WorkUnitCheck>;
  "context"?: UnitContext;
  "decisions"?: Array<DecisionSpec>;
  "depends_on"?: Array<string>;
  "done_when"?: Array<string>;
  "expected_write_paths"?: Array<string> | null;
  "features"?: unknown;
  "gate"?: ExecutionMode | null;
  "genre"?: string | null;
  "harness"?: string | null;
  "key": string;
  "kind": WorkUnitKind;
  "needs_decisions"?: Array<string>;
  "objective": string;
  "outputs"?: Array<string>;
  "repos"?: Array<string>;
  "requirements"?: TaskRequirements;
  "skills"?: Array<string>;
  "stage": string;
  "title": string;
};

export type PostLogin = {
  "actions": Array<PostLoginAction>;
  "read_origins": Array<string>;
};

export type PostLoginAction = "snapshot" | "extract" | "screenshot" | "download" | "click";

export type PrepareFailure = {
  "at": string;
  "closed"?: PrepareFailureClosed | null;
  "head": string;
  "release": string;
};

export type PrepareFailureCloseReason = "promoted" | "wait_release" | "dismissed";

export type PrepareFailureClosed = {
  "at": string;
  "by": string;
  "note"?: string | null;
  "reason": PrepareFailureCloseReason;
  "release"?: string | null;
};

export type PriorityInput = PriorityLabel | number;

export type PriorityLabel = "P0" | "P1" | "P2" | "P3";

export type Problem = {
  "code": string;
  "detail": string;
  "instance": string;
  "status": number;
  "title": string;
  "type": string;
};

export type Profile = {
  "browser"?: BrowserCapability | null;
  "budget"?: BudgetPrefs;
  "deny_tools"?: Array<string>;
  "harnesses"?: HarnessPrefs;
  "knowledge"?: Array<KnowledgeMount>;
  "model"?: ModelPrefs;
  "permissions"?: Permissions;
  "policy"?: Array<string>;
  "review"?: ReviewPrefs;
  "run"?: ProfileRun | null;
  "skills"?: Array<string>;
  "skills_mounts"?: Array<string>;
  "tools"?: Array<string>;
};

export type ProfileRun = "host" | "container";

export type ProgressKind = "tool_use" | "tool_result" | "text" | "thinking" | "status";

export type Project = {
  "archived_at"?: string | null;
  "auto_advance"?: boolean;
  "created_at": string;
  "id": ProjectId;
  "paused_from"?: ProjectStatus | null;
  "request": string;
  "slug"?: string | null;
  "status": ProjectStatus;
  "title": string;
  "updated_at": string;
  "workspace"?: WorkspaceSpec | null;
};

export type ProjectBrief = {
  "evidence_refs": Array<string>;
  "next_actions": Array<string>;
  "objective": string;
  "open_issues": Array<string>;
  "project_id": ProjectId;
  "state": string;
  "updated_at": string;
  "updated_by": string;
  "waiting_on": Array<WaitingOn>;
};

export type ProjectBriefInput = {
  "evidence_refs"?: Array<string>;
  "next_actions"?: Array<string>;
  "objective": string;
  "open_issues"?: Array<string>;
  "state": string;
  "waiting_on"?: Array<WaitingOn>;
};

export type ProjectCreateBody = {
  "request": string;
  "title": string;
  "workspace"?: WorkspaceSpec | null;
};

export type ProjectDetail = {
  "brief"?: ProjectBrief | null;
  "milestones": Array<MilestoneView>;
  "milestones_frozen"?: number;
  "milestones_frozen_open"?: number;
  "project": Project;
  "project_plan"?: ProjectPlanDagView | null;
  "repos"?: Array<ProjectRepo>;
  "root_totals"?: ProjectRootTotals | null;
  "tasks": Array<ProjectTaskView>;
};

export type ProjectId = string;

export type ProjectIntegrationItem = {
  "integration": TaskIntegration;
  "task_status": Status;
  "task_title": string;
};

export type ProjectIntegrations = {
  "items": Array<ProjectIntegrationItem>;
};

export type ProjectLifecycle = {
  "cancelled_milestones"?: Array<MilestoneId>;
  "cancelled_tasks"?: Array<TaskRef>;
  "project": Project;
};

export type ProjectList = {
  "items": Array<ProjectListItem>;
};

export type ProjectListItem = {
  "archived_at"?: string | null;
  "auto_advance"?: boolean;
  "brief"?: ProjectBrief | null;
  "created_at": string;
  "human_waits"?: number;
  "id": ProjectId;
  "last_activity_at": string;
  "oldest_human_wait_at"?: string | null;
  "paused_from"?: ProjectStatus | null;
  "request": string;
  "slug"?: string | null;
  "status": ProjectStatus;
  "task_counts"?: {
  [key: string]: number;
};
  "title": string;
  "updated_at": string;
  "workspace"?: WorkspaceSpec | null;
};

export type ProjectOverview = {
  "generated_at": string;
  "items": Array<ProjectOverviewItem>;
  "project_id": string;
  "request_sha256": string;
  "schema": string;
  "truncated": Array<string>;
  "warnings": Array<ProjectOverviewWarning>;
};

export type ProjectOverviewEntry = {
  "detail": unknown;
  "id": string;
  "links": Array<ProjectOverviewLink>;
  "mark": ProjectOverviewMark;
};

export type ProjectOverviewItem = {
  "entries": Array<ProjectOverviewEntry>;
  "key": string;
  "mark"?: ProjectOverviewMark | null;
  "recorded": boolean;
};

export type ProjectOverviewLink = {
  "kind": "task";
  "task_id": string;
} | {
  "kind": "artifact";
  "name": string;
  "sha256": string;
  "task_id": string;
} | {
  "kind": "notebook";
  "name": string;
  "task_id": string;
} | {
  "kind": "log";
  "run_id": string;
  "task_id": string;
} | {
  "kind": "git";
  "repo": string;
  "sha": string;
  "task_id"?: string | null;
} | {
  "kind": "literature";
  "path"?: string | null;
  "sha256"?: string | null;
  "url"?: string | null;
} | {
  "kind": "chat";
  "message_id": string;
  "revision": number;
  "sha256": string;
  "state"?: ChatCitationState | null;
  "thread_id": string;
};

export type ProjectOverviewMark = "confirmed" | "estimated" | "needs_decision" | "contradicted";

export type ProjectOverviewWarning = {
  "code": string;
  "entry"?: string | null;
  "item": string;
  "links": Array<ProjectOverviewLink>;
  "strong": boolean;
};

export type ProjectPatchBody = {
  "auto_advance"?: boolean | null;
  "request"?: string | null;
  "slug"?: string | null;
  "status"?: ProjectStatus | null;
  "title"?: string | null;
  "workspace"?: WorkspaceSpec | null;
};

export type ProjectPlanAccepted = {
  "task_id": TaskId;
};

export type ProjectPlanBody = {
  "milestone_id"?: MilestoneId | null;
  "mode"?: ProjectPlanMode;
  "note"?: string | null;
};

export type ProjectPlanDagView = {
  "current_version"?: number | null;
  "nodes": Array<PlanDagNode>;
  "pending"?: PlanDagProposal | null;
};

export type ProjectPlanDecideBody = {
  "decision": ProjectPlanDecisionInput;
  "note"?: string | null;
};

export type ProjectPlanDecided = {
  "decision": ProjectPlanDecisionInput;
  "milestones": Array<MilestoneId>;
  "plan_task_id": TaskId;
  "tasks": Array<TaskId>;
};

export type ProjectPlanDecisionInput = "approve" | "reject";

export type ProjectPlanDelta = {
  "add"?: Array<MilestoneSpec>;
  "base_version": number;
  "cancel"?: Array<string>;
  "modify"?: Array<MilestoneModify>;
  "rationale": string;
  "remove"?: Array<string>;
  "schema": string;
};

export type ProjectPlanMode = "decompose" | "milestones";

export type ProjectPlanRef = {
  "project_id": ProjectId;
  "supersedes"?: number | null;
  "version": number;
};

export type ProjectPlanSpec = {
  "milestones": Array<MilestoneSpec>;
  "rationale": string;
  "schema": string;
};

export type ProjectRepo = {
  "auto_integrate"?: boolean;
  "created_at": string;
  "default_branch"?: string | null;
  "id": RepoId;
  "is_primary"?: boolean;
  "kind": RepoKind;
  "location": WorkspaceSpec;
  "name": string;
  "project_id": ProjectId;
  "run"?: RepoRun;
  "sync"?: RepoSync | null;
};

export type ProjectRootTotals = {
  "by_status"?: {
  [key: string]: number;
};
  "root_tasks": number;
  "totals": RollupMetrics;
};

export type ProjectStatus = "active" | "done" | "proposed" | "paused" | "cancelled";

export type ProjectTaskView = {
  "assignee"?: string | null;
  "conversation": boolean;
  "depends_on": Array<TaskId>;
  "id": TaskId;
  "is_root_task"?: boolean;
  "milestone_id"?: MilestoneId | null;
  "parent_id"?: TaskId | null;
  "status": Status;
  "support"?: string | null;
  "title": string;
};

export type PromotionStatus = "not_applicable" | "promotion_pending" | "promoted";

export type PromotionView = {
  "release_sha"?: string | null;
  "status": PromotionStatus;
};

export type ProposalKind = "external_llm" | "human_import" | "cos_strategy";

export type ProposalReviewRequest = {
  "attachment"?: string | null;
  "client_message_id"?: string | null;
  "expected_revision": number;
  "note"?: string | null;
  "sha256": string;
  "verdict": ProposalVerdict;
};

export type ProposalReviewState = "rejected" | "pending" | "adopted" | "commented" | "stale";

export type ProposalVerdict = "adopt" | "reject" | "comment";

export type ProposedMilestone = {
  "key": string;
  "milestone_id": MilestoneId;
  "task_id": TaskId;
};

export type QuestionItem = {
  "approval_id"?: ApprovalId | null;
  "asked_at"?: string | null;
  "plan_issue_units"?: Array<string>;
  "previous": Array<AnswerNote>;
  "question": string;
  "run_id"?: string | null;
  "task": TaskRef;
};

export type QuotaCalibration = {
  "k": number;
  "samples": number;
};

export type QuotaMethod = "measured" | "apportioned" | "estimated" | "unknown" | "free";

export type QuotaUse = {
  "account"?: string | null;
  "method_counts": {
  [key: string]: number;
};
  "runs": number;
  "runs_by_role"?: {
  [key: string]: number;
};
  "source": string;
  "used_pct"?: number | null;
  "window": QuotaWindow;
};

export type QuotaWindow = "five_hour" | "seven_day" | "one_month";

export type QuotaWindowUse = {
  "after"?: number | null;
  "before"?: number | null;
  "method": QuotaMethod;
  "resets_at"?: number | null;
  "used_pct"?: number | null;
  "window": QuotaWindow;
};

export type RateWindow = {
  "resets_at": number;
  "utilization": number;
};

export type RateWindowView = {
  "resets_at": string;
  "utilization": number;
};

export type ReadAllBody = {
  "before"?: string | null;
  "kind"?: NoticeKind | null;
  "project"?: string | null;
};

export type ReasonBody = {
  "reason": string;
};

export type ReleaseChanges = {
  "base"?: string | null;
  "commit_count": number;
  "commits": Array<ReleaseCommit>;
  "file_count": number;
  "sensitive": Array<string>;
  "stale": boolean;
};

export type ReleaseCommit = {
  "sha": string;
  "subject": string;
};

export type ReleaseGate = {
  "failed_step"?: string | null;
  "ok": boolean;
  "steps"?: Array<ReleaseGateStep>;
};

export type ReleaseGateStep = {
  "exit": number;
  "secs": number;
  "step": string;
};

export type ReleaseItem = {
  "built_at"?: string | null;
  "changes"?: ReleaseChanges | null;
  "deployment_audit"?: Array<unknown>;
  "gate"?: ReleaseGate | null;
  "gate_ok": boolean;
  "is_current": boolean;
  "is_previous": boolean;
  "notes"?: ReleaseNotes | null;
  "on_main"?: boolean | null;
  "problem"?: string | null;
  "promote_failed"?: ReleasePromoteFailure | null;
  "promote_last_line"?: string | null;
  "promote_stale"?: boolean;
  "promoted_at"?: string | null;
  "promoting": boolean;
  "promotion"?: ReleasePromotionPreview | null;
  "ref"?: string | null;
  "schema_version"?: number | null;
  "sha12": string;
  "verify"?: ReleaseVerify | null;
};

export type ReleaseNoteChild = {
  "task_id": string;
  "title"?: string | null;
};

export type ReleaseNoteCommit = {
  "sha": string;
  "subject": string;
};

export type ReleaseNoteConfig = {
  "added_lines"?: Array<string>;
  "added_sections"?: Array<string>;
  "commit"?: string | null;
  "needs_review": boolean;
  "path": string;
  "status": string;
};

export type ReleaseNoteFile = {
  "commit"?: string | null;
  "path": string;
  "status": string;
  "title"?: string | null;
};

export type ReleaseNoteGateSkip = {
  "reason": string;
  "step": string;
};

export type ReleaseNoteSchema = {
  "changed"?: boolean | null;
  "from"?: number | null;
  "to"?: number | null;
};

export type ReleaseNoteTask = {
  "children"?: Array<ReleaseNoteChild>;
  "commits"?: Array<ReleaseNoteCommit>;
  "source": string;
  "status"?: string | null;
  "summary"?: string | null;
  "task_id": string;
  "title"?: string | null;
};

export type ReleaseNotes = {
  "adrs"?: Array<ReleaseNoteFile>;
  "base"?: string | null;
  "config_example"?: ReleaseNoteConfig | null;
  "deliveries_known"?: boolean;
  "direct_commits"?: Array<ReleaseNoteCommit>;
  "first_parent"?: Array<string>;
  "gate_skips"?: Array<ReleaseNoteGateSkip>;
  "generated_at": string;
  "migrations"?: Array<ReleaseNoteFile>;
  "schema": ReleaseNoteSchema;
  "sha": string;
  "sha12": string;
  "tasks"?: Array<ReleaseNoteTask>;
  "truncated"?: boolean;
  "version": number;
};

export type ReleasePromoteAccepted = {
  "log": string;
  "script_from": string;
  "sha12": string;
  "started_at": string;
};

export type ReleasePromoteFailure = {
  "error": string;
  "failed_at": string;
};

export type ReleasePromotionPreview = {
  "adrs": Array<ReleaseNoteFile>;
  "complete": boolean;
  "config_examples": Array<ReleaseNoteConfig>;
  "direct_commits": Array<ReleaseNoteCommit>;
  "from"?: string | null;
  "gate_skips": Array<ReleaseNoteGateSkip>;
  "migrations": Array<ReleaseNoteFile>;
  "mode"?: string | null;
  "problem"?: string | null;
  "releases": Array<ReleasePromotionRelease>;
  "schema": ReleaseNoteSchema;
  "tasks": Array<ReleaseNoteTask>;
  "to": string;
};

export type ReleasePromotionRelease = {
  "built_at"?: string | null;
  "sha12": string;
  "task_count": number;
};

export type ReleaseRunning = {
  "instance_id": string;
  "release": string;
  "role": string;
};

export type ReleaseVerify = {
  "at"?: string | null;
  "checks"?: Array<ReleaseVerifyCheck>;
  "live_ok": boolean;
  "ok": boolean;
};

export type ReleaseVerifyCheck = {
  "detail": string;
  "elapsed_s"?: number | null;
  "id": string;
  "name": string;
  "ok": boolean;
};

export type Releases = {
  "current"?: string | null;
  "instances": Array<DaemonInstance>;
  "items": Array<ReleaseItem>;
  "previous"?: string | null;
  "running": ReleaseRunning;
};

export type ReloadResult = {
  "reloaded": boolean;
};

export type ReopenBody = {
  "expected_status"?: Status | null;
};

export type RepairOrigin = "review" | "integration" | "delivery" | "planner";

export type RepairUnit = {
  "plan_id": string;
  "seq": number;
  "spec": WorkUnitSpec;
};

export type ReplanDiff = {
  "added": Array<string>;
  "changed": Array<string>;
  "moved"?: Array<string>;
  "overridden_done"?: Array<string>;
  "removed": Array<string>;
  "reopened_stages"?: Array<string>;
};

export type ReplayMismatch = {
  "field": string;
  "replayed": string;
  "stored": string;
  "task_id": TaskId;
};

export type ReplayReport = {
  "mismatches": Array<ReplayMismatch>;
  "tasks": number;
};

export type RepoChangesView = {
  "ahead": number;
  "base": string;
  "branch": string;
  "default_branch": string;
  "dirty": boolean;
  "files": Array<ChangedFile>;
  "head": string;
  "integration"?: TaskIntegration | null;
  "missing": boolean;
  "origin": boolean;
  "repo": string;
  "stat": DiffStat;
};

export type RepoCreateBody = {
  "auto_integrate"?: boolean;
  "default_branch"?: string | null;
  "is_primary"?: boolean;
  "kind"?: RepoKind | null;
  "location": WorkspaceSpec;
  "name"?: string | null;
  "run"?: RepoRun | null;
  "sync"?: RepoSync | null;
};

export type RepoId = string;

export type RepoKind = "git" | "dir";

export type RepoList = {
  "items": Array<ProjectRepo>;
};

export type RepoPatchBody = {
  "auto_integrate"?: boolean | null;
  "default_branch"?: string | null;
  "is_primary"?: boolean | null;
  "kind"?: RepoKind | null;
  "location"?: WorkspaceSpec | null;
  "name"?: string | null;
  "run"?: RepoRun | null;
  "sync"?: RepoSync | null;
};

export type RepoRef = {
  "name": string;
  "repo_id": RepoId;
};

export type RepoRun = "auto" | "host" | "container";

export type RepoSelector = string | Array<string>;

export type RepoState = {
  "ahead"?: number;
  "base": string;
  "branch": string;
  "diff_stat": string;
  "head": string;
  "uncommitted": boolean;
};

export type RepoSync = "worktree" | "rsync" | "none";

export type Report = {
  "body"?: string;
  "created_at": string;
  "headline": string;
  "id": ReportId;
  "kind": ReportKind;
  "level": number;
  "node_id": string;
  "project_id"?: ProjectId | null;
  "read_at"?: string | null;
  "sources"?: Array<ReportId>;
  "task_id"?: TaskId | null;
};

export type ReportDetail = {
  "report": Report;
  "sources_expanded": Array<Report>;
};

export type ReportId = string;

export type ReportKind = "progress" | "result" | "bad_news" | "proposal" | "question";

export type ReportList = {
  "items": Array<Report>;
};

export type ReportsLive = {
  "unread_bad_news": number;
  "unread_secretary": number;
};

export type RequestRoutingAudit = {
  "decision_id": string;
  "request_id"?: string | null;
};

export type RequestSourceAttempt = {
  "account_id"?: string | null;
  "fallback_reason"?: string | null;
  "model"?: string | null;
  "source_id": string;
};

export type ResolutionAction = {
  "detail": string;
  "kind": ConflictKind;
  "path": string;
};

export type ResolveBody = {
  "answer"?: InboxAnswerBody | null;
  "basis"?: DelegatedBasis | null;
  "confidence"?: number | null;
  "escalation"?: EscalationPacket | null;
  "expected_revision": string;
  "idempotency_key": string;
  "outcome": ResolveOutcome;
  "policy_version": string;
  "reason": string;
};

export type ResolveOutcome = "answer" | "observe" | "escalate";

export type ResolveResponse = {
  "item"?: CosInboxItem | null;
  "notification_id"?: string | null;
  "operation": OperationView;
};

export type ResolvedRouting = {
  "evidence_mode": EvidenceMode;
  "evidence_table_id"?: string | null;
  "lower_policy": string;
  "mode": RoutingMode;
  "online_update": boolean;
  "source": ModeSource;
};

export type RestoredDependent = {
  "depends_on": Array<TaskId>;
  "task_id": TaskId;
};

export type RetryBody = {
  "accept"?: boolean;
  "execution"?: ExecutionMode | null;
  "idempotency_key"?: string | null;
  "workspace"?: WorkspaceSpec | null;
};

export type RetryResult = {
  "rewired"?: Array<TaskId>;
  "task_id": TaskId;
};

export type ReviewNote = {
  "criterion": number;
  "pass": boolean;
  "reason": string;
};

export type ReviewPrefs = {
  "escalate_on_fail"?: boolean | null;
  "harness"?: string | null;
  "tier"?: Tier | null;
};

export type ReviewReportBody = {
  "review_message_id": string;
  "text": string;
};

export type ReviewReportResult = {
  "created": boolean;
  "message": ChatMessage;
};

export type ReviewResult = {
  "failed_criteria"?: Array<number>;
  "passed": boolean;
};

export type ReviewerConfigView = {
  "adapter"?: string | null;
  "tier"?: Tier | null;
};

export type RiskAssessment = {
  "level": RiskLevel;
  "reasons"?: Array<string>;
};

export type RiskLevel = "low" | "high" | "none" | "unknown";

export type RoleConfigView = {
  "harness"?: string | null;
  "has_instructions": boolean;
  "id": string;
  "max_turns"?: number | null;
  "max_wall_secs"?: number | null;
  "tier"?: Tier | null;
};

export type RollupMetrics = {
  "busy_ms": number;
  "child_tasks_done": number;
  "child_tasks_total": number;
  "cost_usd": number;
  "cost_usd_complete": boolean;
  "first_run_started_at"?: string | null;
  "input_tokens": number;
  "last_run_finished_at"?: string | null;
  "leaves_done": number;
  "leaves_total": number;
  "open_decisions": number;
  "output_tokens": number;
  "quota"?: Array<QuotaUse>;
  "reviewer_cost_usd": number;
  "reviewer_runs": number;
  "runs": number;
  "runs_by_role"?: {
  [key: string]: number;
};
  "runs_in_flight": number;
  "tasks": number;
  "tokens": number;
  "wall_ms"?: number | null;
};

export type Route = "direct" | "planned";

export type RouteAction = "shadow" | "enforce" | "explicit";

export type RouteCandidate = {
  "evidence"?: EvidenceSnapshot | null;
  "excluded"?: ExclusionReason | null;
  "harness_id": string;
  "label": string;
  "model_id": string;
  "route_default_rank"?: number | null;
  "source_id": string;
};

export type RouteDecision = {
  "gate_rule_id": string;
  "overrode_gate": boolean;
  "policy_version": string;
  "reasons": Array<RouteReason>;
  "route": Route;
  "shadow": boolean;
};

export type RouteDecision2 = {
  "action": RouteAction;
  "candidates": Array<RouteCandidate>;
  "decision_id": string;
  "equivalent": Array<CandidateKey>;
  "evidence_version"?: string | null;
  "exclusions": Array<RouteExclusion>;
  "features_hash"?: string | null;
  "features_schema"?: string | null;
  "features_template"?: string | null;
  "genre": string;
  "harness_id": string;
  "harness_order"?: HarnessOrderRecord | null;
  "harness_version": string;
  "judge": RouteJudge;
  "lane"?: string | null;
  "lane_assist"?: LaneAssistRecord | null;
  "model_pin"?: string | null;
  "options_hash"?: string | null;
  "propensity": number;
  "quota_remaining": {
  [key: string]: number;
};
  "routing_resolved"?: ResolvedRouting | null;
  "rule": RouteRule;
  "run_id"?: string | null;
  "schema": string;
  "scores": Array<RouteScore>;
  "selected"?: CandidateKey | null;
  "stage": RoutingStage;
  "subject_id": string;
  "subject_kind": string;
};

export type RouteExclusion = {
  "candidate": CandidateKey;
  "reason": ExclusionReason;
};

export type RouteFeaturesRef = {
  "decision"?: RouteDecision2 | null;
  "hash": string;
  "schema": string;
  "template": string;
};

export type RouteJudge = {
  "deterministic": boolean;
  "id": string;
  "kind": string;
  "version": string;
};

export type RouteReason = {
  "detail": string;
  "ok": boolean;
  "rule_id": string;
};

export type RouteRule = "evidence" | "explore" | "route_defaults" | "model_pin";

export type RouteScore = {
  "expected_cost_usd"?: number | null;
  "option_id": string;
  "p_success": number;
  "rank": number;
};

export type RoutingEvidenceGroup = {
  "evidence_version"?: string | null;
  "genre": string;
  "harness_id": string;
  "rows": Array<RoutingEvidenceRowView>;
};

export type RoutingEvidenceList = {
  "groups": Array<RoutingEvidenceGroup>;
};

export type RoutingEvidenceRowView = {
  "harness_version": string;
  "model_id": string;
  "n": number;
  "pass": number;
  "pass_lower": number;
  "pass_upper": number;
  "qualifies": boolean;
  "quota_per_run": Array<Array<unknown>>;
  "source_id": string;
  "timeout_rate": number;
  "usd_per_pass"?: number | null;
  "wall_p90_s"?: number | null;
};

export type RoutingFeaturesRecord = {
  "context_version": string;
  "decision_id": string;
  "features"?: unknown;
  "missing_fields"?: Array<string>;
  "provenance"?: {
  [key: string]: string;
};
  "request_id"?: string | null;
  "run_id"?: string | null;
  "stage"?: FeatureStage | null;
};

export type RoutingMode = "fixed" | "decision_assisted";

export type RoutingOutcome = {
  "acceptance_passed"?: boolean | null;
  "cash_usd"?: number | null;
  "decision_id": string;
  "evaluation_version": string;
  "failed_criterion_ids"?: Array<string>;
  "failure_class"?: string | null;
  "outcome_id": string;
  "request_id"?: string | null;
  "retries"?: number | null;
  "review_passed"?: boolean | null;
  "reward"?: number | null;
  "run_id"?: string | null;
  "supersedes"?: string | null;
  "tokens"?: number | null;
  "wall_ms"?: number | null;
};

export type RoutingOutcomeState = "not_recorded" | "unreviewed" | "judged";

export type RoutingOverride = {
  "evidence_mode"?: EvidenceMode;
  "evidence_table_id"?: string | null;
  "lower_policy"?: string | null;
  "mode": RoutingMode;
  "online_update"?: boolean;
};

export type RoutingRecord = {
  "decision": LaneDecision;
  "escalation"?: EscalationAudit | null;
  "features"?: RouteFeaturesRef | null;
  "harness"?: string | null;
  "org_node"?: string | null;
  "quota_reason"?: string | null;
  "work_unit_id"?: string | null;
};

export type RoutingShadowAudit = {
  "candidate_model"?: string | null;
  "candidate_source"?: string | null;
  "differs_from_primary"?: boolean | null;
  "input_tokens"?: number | null;
  "kind": ShadowKind;
  "output_tokens"?: number | null;
  "primary_decision_id": string;
  "reason"?: ShadowReason | null;
  "shadow_id": string;
  "status": ShadowStatus;
};

export type RoutingStage = "shadow" | "enforce";

export type RoutingStageChangeBody = {
  "genre": string;
  "harness_id": string;
  "reason": string;
  "stage": StageName;
  "task_id": TaskId;
};

export type RoutingStageChangeView = {
  "actor": string;
  "from"?: string | null;
  "reason": string;
  "task_id": string;
  "to": string;
  "ts": string;
  "window": unknown;
};

export type RoutingStageList = {
  "stages": Array<RoutingStageView>;
};

export type RoutingStageView = {
  "evidence_version"?: string | null;
  "genre": string;
  "harness_id": string;
  "last_change"?: RoutingStageChangeView | null;
  "latest_evidence_version"?: string | null;
  "since"?: string | null;
  "stage": string;
};

export type RunEnd = {
  "type": "completed";
} | {
  "type": "yielded";
} | {
  "kind": BudgetKind;
  "type": "budget_exhausted";
} | {
  "type": "question";
} | {
  "retryable": boolean;
  "type": "failed";
} | {
  "class": HarnessErrorClass;
  "type": "harness_error";
} | {
  "type": "cancelled";
} | {
  "type": "waiting";
};

export type RunFiles = {
  "prompt"?: boolean;
  "request"?: boolean;
  "result": boolean;
  "stderr": boolean;
  "stdout": boolean;
};

export type RunList = {
  "runs": Array<RunSummary>;
};

export type RunMetrics = {
  "knowledge"?: KnowledgeUse | null;
  "peak_context_tokens"?: number | null;
  "retries": number;
  "turns"?: number | null;
  "wall_ms": number;
};

export type RunOutcomeKind = "done" | "question" | "error" | "requeue" | "lease_expired" | "interrupted" | "continued";

export type RunRole = "worker" | "reviewer" | "planner";

export type RunRoutingAudit = {
  "account"?: string | null;
  "adapter"?: string | null;
  "cost_usd"?: number | null;
  "decision_id"?: string | null;
  "escalation"?: string | null;
  "escalation_audit"?: EscalationAudit | null;
  "features"?: TaskFeatures | null;
  "harness"?: string | null;
  "input_tokens"?: number | null;
  "lane"?: Tier | null;
  "model"?: string | null;
  "org_node"?: string | null;
  "outcome"?: string | null;
  "outcome_state"?: RoutingOutcomeState | null;
  "output_tokens"?: number | null;
  "policy_version"?: string | null;
  "provider"?: string | null;
  "reasoning_effort"?: string | null;
  "reasons"?: Array<string>;
  "retries"?: number | null;
  "review"?: ReviewResult | null;
  "routing_features"?: RoutingFeaturesRecord | null;
  "routing_outcome"?: RoutingOutcome | null;
  "routing_shadow"?: Array<RoutingShadowAudit> | null;
  "rule_id"?: string | null;
  "run_id": string;
  "task_id": TaskId;
  "wall_ms"?: number | null;
};

export type RunSelectionView = {
  "account_id": string;
  "basis": unknown;
  "harness_id": string;
  "model_id": string;
  "source_id": string;
  "status": "selected";
} | {
  "status": "legacy_unresolved";
};

export type RunSummary = {
  "account"?: string | null;
  "adapter": string;
  "artifacts": number;
  "end"?: RunEnd | null;
  "files"?: RunFiles | null;
  "finished_at"?: string | null;
  "model": string;
  "outcome"?: RunOutcomeKind | null;
  "outcome_text"?: string | null;
  "progress": number;
  "provider"?: string | null;
  "reviewer_deferrals": number;
  "role": RunRole;
  "run_id": string;
  "selection": RunSelectionView;
  "started_at": string;
  "usage"?: Usage | null;
  "verdicts": number;
  "work_unit"?: string | null;
};

export type SavedCredentialItem = {
  "created_at": number;
  "credential_id": string;
  "expires_at": number;
  "policy_id": string;
};

export type SavedCredentialList = {
  "items": Array<SavedCredentialItem>;
};

export type ScratchAdmissionView = {
  "expected_by_repo": {
  [key: string]: number;
};
  "free_bytes"?: number | null;
  "held"?: Array<ScratchHeldRunView> | null;
  "owners": Array<ScratchOwnerForecastView>;
  "ratio": number;
  "reserve_bytes": number;
  "running_growth_bytes": number;
};

export type ScratchCacheView = {
  "endpoint": string;
  "reason"?: string | null;
  "sccache_mode"?: string | null;
  "state": string;
};

export type ScratchGcRemovedView = {
  "class": string;
  "estimated_bytes": number;
  "id": string;
  "why": string;
};

export type ScratchGcView = {
  "at": string;
  "emergency": boolean;
  "pressure": string;
  "reclaimed_bytes": number;
  "removed": Array<ScratchGcRemovedView>;
};

export type ScratchHeldRunView = {
  "need_bytes": number;
  "owner": string;
  "reason": string;
  "repo_key": string;
  "since": string;
  "task_id": string;
  "work_unit_id"?: string | null;
};

export type ScratchLegacyView = {
  "class": string;
  "last_write"?: string | null;
  "path": string;
  "size_bytes"?: number | null;
};

export type ScratchOwnerForecastView = {
  "expected_bytes": number;
  "grows": boolean;
  "growth_bytes": number;
  "owner": string;
  "repo_key": string;
  "size_bytes"?: number | null;
};

export type ScratchOwnerView = {
  "adopted_from"?: string | null;
  "base_commit"?: string | null;
  "class": string;
  "estimated_bytes": number;
  "has_target": boolean;
  "kind": string;
  "lease_mtime"?: string | null;
  "measured_at"?: string | null;
  "owner": string;
  "reason": string;
  "repo_key"?: string | null;
  "size_bytes"?: number | null;
  "work_unit_key"?: string | null;
};

export type ScratchSccacheStats = {
  "cache_size_bytes"?: number | null;
  "compile_requests": number;
  "hits": number;
  "misses": number;
  "rust_hits": number;
  "rust_misses": number;
};

export type ScratchSccacheView = {
  "binary": string;
  "dir": string;
  "max_bytes": number;
  "port": number;
  "reason"?: string | null;
  "state": string;
  "stats"?: ScratchSccacheStats | null;
};

export type ScratchStatus = {
  "admission": ScratchAdmissionView;
  "cache"?: ScratchCacheView | null;
  "dir": string;
  "disabled_reason"?: string | null;
  "effective_max_bytes": number;
  "enabled": boolean;
  "fs_free_bytes"?: number | null;
  "fs_total_bytes"?: number | null;
  "high_watermark": number;
  "last_gc"?: ScratchGcView | null;
  "legacy": Array<ScratchLegacyView>;
  "low_watermark": number;
  "observed_at": string;
  "owners": Array<ScratchOwnerView>;
  "pinned_bytes": number;
  "pressure": string;
  "sccache"?: ScratchSccacheView | null;
  "schema": string;
  "targets_bytes": number;
  "targets_max_bytes": number;
  "total_max_bytes": number;
};

export type ScriptBehaviorChangeApproveBody = {
  "reason": string;
  "spec": BehaviorChangeSpec;
  "spec_sha256": string;
};

export type ScriptBehaviorChangeApproveResult = {
  "change": BehaviorChangeRow;
  "changed": boolean;
  "superseded"?: string | null;
};

export type ScriptBehaviorChangeList = {
  "changes": Array<BehaviorChangeRow>;
  "events": Array<BehaviorChangeEvent>;
};

export type ScriptBehaviorChangeRevokeBody = {
  "reason": string;
};

export type ScriptBehaviorChangeRevokeResult = {
  "revoked": boolean;
};

export type ScriptDomain = "lane_rules" | "route_priority" | "cos_digest" | "execution_gate" | "project_controller";

export type ScriptDomainList = {
  "domains": Array<ScriptDomainView>;
  "guard_halted"?: string | null;
};

export type ScriptDomainModeBody = {
  "canary_bps"?: number | null;
  "expected_version": number;
  "generation"?: string | null;
  "mode": ScriptMode;
  "reason"?: string | null;
};

export type ScriptDomainModeResult = {
  "changed": boolean;
  "domain": ScriptDomainView;
  "event_id"?: number | null;
};

export type ScriptDomainView = {
  "bundle_sha256"?: string | null;
  "canary_bps"?: number | null;
  "domain": ScriptDomain;
  "generation_id"?: string | null;
  "generation_state"?: ScriptGenerationState | null;
  "mode": ScriptMode;
  "updated_at": string;
  "updated_by": string;
  "version": number;
};

export type ScriptExhaustiveCounts = {
  "calls": number;
  "failures": number;
  "latency_max_us": number;
  "latency_p50_us": number;
  "latency_p95_us": number;
  "matches": number;
  "mismatches": number;
  "safety_violations": number;
  "timeouts": number;
  "uncovered_inputs": number;
};

export type ScriptExhaustiveRun = {
  "bundle_sha256": string;
  "counts": ScriptExhaustiveCounts;
  "daemon_instance_id": string;
  "domain": ScriptDomain;
  "finished_at"?: string | null;
  "first_problem_json"?: string | null;
  "generation_id": string;
  "id": string;
  "mode_at_start": string;
  "reason": string;
  "reference_sha256": string;
  "requested_by": string;
  "started_at": string;
  "state": ScriptExhaustiveState;
  "stop_code"?: ScriptExhaustiveStopCode | null;
};

export type ScriptExhaustiveRunBody = {
  "generation": string;
  "reason": string;
};

export type ScriptExhaustiveRunList = {
  "domain": ScriptDomain;
  "generation"?: string | null;
  "reference_sha256": string;
  "runs": Array<ScriptExhaustiveRun>;
  "standing": ScriptExhaustiveStanding;
};

export type ScriptExhaustiveStanding = "passed" | "failed" | "not_applicable" | "missing";

export type ScriptExhaustiveState = "running" | "passed" | "failed" | "aborted";

export type ScriptExhaustiveStopCode = "mismatch" | "safety_violation" | "consecutive_errors" | "rate_exceeded" | "generation_gone" | "wall_limit" | "daemon_stopped" | "daemon_restarted";

export type ScriptGenerationList = {
  "generations": Array<ScriptGenerationView>;
};

export type ScriptGenerationRegisterBody = {
  "bundle_sha256": string;
};

export type ScriptGenerationRetireBody = {
  "reason"?: string | null;
};

export type ScriptGenerationState = "loaded" | "active" | "draining" | "retired" | "invalid";

export type ScriptGenerationView = {
  "bundle_sha256": string;
  "checkpoint_versions": Array<number>;
  "created_at": string;
  "domains": Array<string>;
  "host_api": string;
  "id": string;
  "schema_sha256": string;
  "state": ScriptGenerationState;
  "updated_at": string;
};

export type ScriptGuardClearBody = {
  "reason": string;
};

export type ScriptGuardClearResult = {
  "cleared": boolean;
};

export type ScriptMode = "rust" | "compare" | "canary" | "ts";

export type ScriptTickWaitLive = {
  "budget_us": number;
  "max_us": number;
  "p50_us": number;
  "p95_us": number;
  "tick_budget": number;
  "ticks": number;
};

export type SecretList = {
  "dir"?: string | null;
  "items": Array<SecretView>;
};

export type SecretPutResult = {
  "fingerprint": string;
  "id": string;
  "updated_at": string;
};

export type SecretUse = {
  "env": string;
  "name": string;
  "scope": string;
};

export type SecretView = {
  "fingerprint"?: string | null;
  "id": string;
  "updated_at"?: string | null;
  "used_by": Array<SecretUse>;
};

export type SettingSource = "cli" | "settings" | "config";

export type ShadowKind = "decision" | "execution" | "estimator";

export type ShadowReason = "off" | "not_allowlisted" | "sampled_out" | "queue_full" | "concurrency_limit" | "cap_exceeded" | "unknown_cost" | "timeout" | "privacy" | "resource_group_shared" | "primary_pressure" | "upstream_error";

export type ShadowStatus = "completed" | "failed" | "dropped";

export type SideIntent = {
  "branch": string;
  "commits": Array<CommitIntent>;
  "diffstat"?: FileDiffStat | null;
  "path": string;
  "unavailable"?: string | null;
};

export type SignoffState = "unsigned" | "signed" | "rejected" | "stale" | "superseded";

export type SitePolicyList = {
  "items": Array<BrowserSitePolicyRecord>;
};

export type SitePolicyPutBody = {
  "consent"?: ConsentPolicy | null;
  "exact_origin": string;
  "login_url": string;
  "password_selector": string;
  "post_login"?: PostLogin | null;
  "submit_selector"?: string | null;
  "username_selector"?: string | null;
};

export type SitePolicyPutResult = {
  "created": boolean;
  "policy": BrowserSitePolicyRecord;
};

export type SkillDetailView = {
  "files"?: Array<string>;
  "mounted_by"?: Array<string>;
  "name": string;
  "skill_md": string;
  "updated"?: string | null;
};

export type SkillFileBody = {
  "content": string;
  "path": string;
};

export type SkillList = {
  "initialized": boolean;
  "items": Array<SkillSummaryView>;
  "root": string;
};

export type SkillPutBody = {
  "files"?: Array<SkillFileBody>;
  "skill_md": string;
};

export type SkillPutResult = {
  "path": string;
};

export type SkillSummaryView = {
  "description": string;
  "mounted_by"?: Array<string>;
  "name": string;
  "updated"?: string | null;
};

export type SnapshotReviewResyncHalted = {
  "at": string;
  "repo_id": RepoId;
  "resyncs": number;
  "reviewed_sha": string;
  "target_sha": string;
  "task_id": TaskId;
};

export type SnapshotStalledTask = {
  "at": string;
  "detail": string;
  "reason": string;
  "since": string;
  "task_id": TaskId;
};

export type SnapshotTaskWait = {
  "task_id": TaskId;
  "wait": TaskWait;
};

export type StageGuardKind = "review_human" | "standing_rule" | "decision" | "approval";

export type StageHint = {
  "scope"?: string;
  "title": string;
};

export type StageName = "shadow" | "enforce";

export type StageReview = "none" | "human";

export type StageRiskKind = "billing" | "node_hours" | "production" | "external_publish" | "destructive" | "secrets_permissions";

export type StageSpec = {
  "key": string;
  "kind": WorkUnitKind;
  "review"?: StageReview;
  "title": string;
};

export type StageState = "done" | "current" | "pending";

export type StagnationFinding = {
  "detail": string;
  "key": string;
  "kind": StagnationKind;
  "project_id"?: ProjectId | null;
  "since": string;
  "subject": string;
  "task_id"?: TaskId | null;
};

export type StagnationKind = "project_stalled" | "release_unpromoted" | "task_unscheduled";

export type StagnationPolicy = {
  "human_wait_secs": number;
  "project_idle_secs": number;
  "release_unpromoted_secs": number;
  "task_unscheduled_secs": number;
};

export type StandingRule = {
  "created_at": string;
  "id": StandingRuleId;
  "node_id"?: string | null;
  "rule": string;
};

export type StandingRuleCreateBody = {
  "node_id"?: string | null;
  "rule": string;
};

export type StandingRuleId = string;

export type StandingRuleList = {
  "items": Array<StandingRule>;
};

export type Status = "draft" | "ready" | "running" | "blocked" | "reviewing" | "done" | "failed" | "cancelled";

export type StrategyRef = {
  "candidate"?: string | null;
  "name": string;
  "sha256": string;
  "task_id": string;
};

export type StreamHeartbeat = {
  "now": string;
};

export type StreamHello = {
  "cursor": number;
  "daemon"?: DaemonSnapshot | null;
  "now": string;
};

export type StreamReset = {
  "cursor": number;
  "reason": string;
};

export type TargetSweepByReason = {
  "age": number;
  "cap": number;
  "stale_target": number;
};

export type TargetSweepMode = "apply" | "dry_run";

export type TargetSweepRootReport = {
  "after_bytes": number;
  "before_bytes": number;
  "by_reason": TargetSweepByReason;
  "deleted_bytes": number;
  "deleted_items": number;
  "root": string;
};

export type TargetSweepSkip = {
  "path": string;
  "reason": string;
};

export type Task = {
  "acceptance": Array<Criterion>;
  "aggregate"?: boolean;
  "assignee"?: string | null;
  "attempts": number;
  "budget": Budget;
  "category"?: TaskCategory;
  "conversation"?: MessageId | null;
  "created_at": string;
  "depends_on": Array<TaskId>;
  "genre"?: string | null;
  "harness_id"?: string | null;
  "id": TaskId;
  "inputs": Array<ArtifactRef>;
  "kind": TaskKind;
  "labels"?: Array<string>;
  "lease"?: Lease | null;
  "milestone_id"?: MilestoneId | null;
  "mode"?: TaskMode;
  "objective": string;
  "parent_id"?: TaskId | null;
  "paused_at"?: string | null;
  "priority": number;
  "project_id"?: ProjectId | null;
  "repos"?: Array<RepoRef>;
  "requirements"?: TaskRequirements;
  "role"?: string | null;
  "routing"?: TaskRouting | null;
  "skills"?: Array<string>;
  "status": Status;
  "title": string;
  "tree"?: TreeInfo | null;
  "updated_at": string;
  "worker_hint": WorkerHint;
  "workspace": WorkspaceSpec;
};

export type TaskCategory = "feature" | "bug" | "research" | "ops" | "docs" | "other";

export type TaskComment = {
  "author"?: string | null;
  "author_kind": CommentAuthorKind;
  "body": string;
  "created_at": string;
  "id": CommentId;
  "run_id"?: string | null;
  "task_id": TaskId;
};

export type TaskDependencyCause = "unfinished" | "unmerged" | "delivery_skipped" | "held" | "discarded" | "failed" | "cancelled" | "reading";

export type TaskDetail = {
  "actions": Array<Action>;
  "actual_run_write_sets": Array<ActualWriteSetView>;
  "actual_work_unit_write_sets": Array<ActualWriteSetView>;
  "answers": Array<AnswerNote>;
  "approvals": Array<ApprovalLink>;
  "behind_target": BehindTarget;
  "campaign"?: CampaignIdentity | null;
  "children": Array<TaskRef>;
  "cluster"?: string | null;
  "cluster_job_wait"?: ClusterJobWaitView | null;
  "criteria": Array<CriterionView>;
  "delegated": Array<DelegatedView>;
  "dependencies": Array<TaskRef>;
  "dependents": Array<TaskRef>;
  "execution"?: ExecutionView | null;
  "expected_write_paths"?: Array<string> | null;
  "failure"?: FailureSummary | null;
  "genre"?: string | null;
  "integration_repair"?: IntegrationRepairView | null;
  "integrations"?: Array<IntegrationView> | null;
  "is_root_task"?: boolean;
  "latest_question"?: string | null;
  "paused_by"?: TaskId | null;
  "prior_review": Array<ReviewNote>;
  "priority_label": string;
  "promotion"?: PromotionView | null;
  "role"?: string | null;
  "routing_override"?: RoutingOverride | null;
  "runnable": boolean;
  "runs": Array<RunSummary>;
  "task": Task;
  "timers": Timers;
  "waits": Array<TaskWait>;
  "worker_run_hint"?: string | null;
  "workspace_dir"?: string | null;
  "worktree"?: WorktreeView | null;
};

export type TaskExecutionView = {
  "gate"?: ExecutionGateDecision | null;
  "metrics": ExecutionMetrics;
  "phase"?: ExecutionPhase | null;
  "phase_checkpoint"?: PhaseCheckpointView | null;
  "plan"?: ExecutionPlanView | null;
  "plan_approval"?: PlanApprovalView | null;
  "route"?: RouteDecision | null;
  "runs": Array<RunSummary>;
  "waits"?: Array<TaskWait>;
};

export type TaskFeatureHints = {
  "ambiguity"?: Level | null;
  "consequence"?: Level | null;
  "context_size"?: Level | null;
  "cross_cutting"?: Level | null;
  "expected_length"?: Level | null;
  "judgment"?: Level | null;
  "reversibility"?: Level | null;
  "tool_intensity"?: Level | null;
  "verifiability"?: Level | null;
};

export type TaskFeatures = {
  "ambiguity": Level;
  "consequence": Level;
  "context_size": Level;
  "cross_cutting": Level;
  "expected_length": Level;
  "judgment": Level;
  "reversibility": Level;
  "tool_intensity": Level;
  "verifiability": Level;
};

export type TaskId = string;

export type TaskIntegration = {
  "created_at": string;
  "detail"?: string | null;
  "id": IntegrationId;
  "merged_at"?: string | null;
  "method": IntegrationMethod;
  "pr_number"?: number | null;
  "pr_url"?: string | null;
  "repo": string;
  "repo_id"?: RepoId | null;
  "state": IntegrationState;
  "task_id": TaskId;
  "updated_at": string;
};

export type TaskKind = "plan" | "execute" | "review" | "approval";

export type TaskList = {
  "counts_by_status": {
  [key: string]: number;
};
  "items": Array<TaskSummary>;
  "next_cursor"?: string | null;
  "total": number;
};

export type TaskMode = "prototype" | "production" | "research";

export type TaskPatchBody = {
  "acceptance"?: Array<CriterionSpec> | null;
  "assignee"?: string | null;
  "category"?: TaskCategory | null;
  "depends_on"?: Array<TaskId> | null;
  "expected_status"?: Status | null;
  "expected_write_paths"?: Array<string> | null;
  "harness"?: string | null;
  "labels"?: Array<string> | null;
  "max_retries"?: number | null;
  "max_turns"?: number | null;
  "max_wall_secs"?: number | null;
  "milestone_id"?: MilestoneId | null;
  "mode"?: TaskMode | null;
  "objective"?: string | null;
  "pause_after"?: PausePolicy | null;
  "priority"?: PriorityInput | null;
  "project_id"?: ProjectId | null;
  "repos"?: Array<string> | null;
  "role"?: string | null;
  "skills"?: Array<string> | null;
  "tier"?: Tier | null;
  "title"?: string | null;
  "workspace"?: WorkspaceSpec | null;
};

export type TaskPauseResult = {
  "paused_at"?: string | null;
  "subtree"?: Array<TaskRef>;
  "task": TaskRef;
};

export type TaskRef = {
  "actions": Array<Action>;
  "id": TaskId;
  "kind": TaskKind;
  "status": Status;
  "title": string;
};

export type TaskRepoIntegrationState = {
  "actor": string;
  "branch": string;
  "checked_at": string;
  "head_sha": string;
  "reason"?: string | null;
  "repo_id": RepoId;
  "state": TaskRepoIntegrationStatus;
  "task_id": TaskId;
  "updated_at": string;
};

export type TaskRepoIntegrationStatus = "unintegrated" | "integrated" | "discarded" | "held" | "not_applicable";

export type TaskRequirements = {
  "browser"?: BrowserRequirements | null;
};

export type TaskRouting = {
  "assignee_explicit"?: boolean;
  "dropped_assignee"?: string | null;
  "execution"?: ExecutionGateDecision | null;
  "execution_hint"?: ExecutionHintSpec | null;
  "features"?: TaskFeatureHints | null;
  "pause_after"?: PausePolicy;
  "pause_after_source"?: PauseSource;
  "route"?: RouteDecision | null;
  "stages_hint"?: Array<StageHint>;
  "tier_source"?: TierSource;
  "workspace_downgrade"?: string | null;
};

export type TaskRoutingView = {
  "assignee"?: string | null;
  "routing"?: TaskRouting | null;
  "runs": Array<RunRoutingAudit>;
  "task_id": TaskId;
  "unbound_requests"?: Array<RequestRoutingAudit>;
};

export type TaskStatusCounts = {
  "counts_by_status": {
  [key: string]: number;
};
};

export type TaskSummary = {
  "actions": Array<Action>;
  "assignee"?: string | null;
  "attempts": number;
  "backoff_until"?: string | null;
  "category": TaskCategory;
  "children": number;
  "conversation": boolean;
  "created_at": string;
  "depends_on": Array<TaskId>;
  "genre"?: string | null;
  "harness"?: string | null;
  "id": TaskId;
  "integrations"?: Array<IntegrationView> | null;
  "is_root_task"?: boolean;
  "kind": TaskKind;
  "labels": Array<string>;
  "lease_expires_at"?: string | null;
  "max_retries": number;
  "milestone_id"?: MilestoneId | null;
  "parent_id"?: TaskId | null;
  "paused"?: boolean;
  "priority": number;
  "priority_label": string;
  "project_id"?: ProjectId | null;
  "promotion"?: PromotionView | null;
  "role"?: string | null;
  "runnable": boolean;
  "status": Status;
  "support"?: string | null;
  "tier": Tier;
  "title": string;
  "updated_at": string;
  "waits": Array<TaskWait>;
};

export type TaskTreeNode = {
  "children"?: Array<TaskId>;
  "depth": number;
  "id": TaskId;
  "open_decisions": number;
  "own": RollupMetrics;
  "parent_id"?: TaskId | null;
  "parent_stage"?: string | null;
  "parent_unit_key"?: string | null;
  "phase"?: TreeNodePhase | null;
  "plan_version"?: number | null;
  "stages"?: Array<TreeStageView>;
  "stall"?: TreeNodeStall | null;
  "status": Status;
  "subtree": RollupMetrics;
  "title": string;
  "units"?: Array<TreeUnitView>;
  "waits"?: Array<TaskWait>;
};

export type TaskTreeView = {
  "limits"?: TreeLimitsUsage | null;
  "nodes": Array<TaskTreeNode>;
  "root_id": TaskId;
  "subtree_root": TaskId;
  "totals": RollupMetrics;
  "tree_enabled": boolean;
};

export type TaskWait = {
  "by": TaskId;
  "kind": "paused";
} | {
  "kind": "ancestor_project_halted";
  "project_id": ProjectId;
  "task_id": TaskId;
} | {
  "kind": "project_halted";
  "project_id": ProjectId;
  "state": HaltState;
} | {
  "kind": "milestone_halted";
  "milestone_id": MilestoneId;
  "state": HaltState;
} | {
  "kind": "depends_on";
  "task_ids": Array<TaskId>;
} | {
  "kind": "approval_parent";
  "task_id": TaskId;
} | {
  "kind": "children";
  "task_ids": Array<TaskId>;
  "unit_keys": Array<string>;
} | {
  "kind": "child_slot";
  "limit": number;
  "task_ids": Array<TaskId>;
  "unit_keys": Array<string>;
} | {
  "kind": "work_units";
  "units": Array<UnitWait>;
} | {
  "kind": "stage_halted";
  "stage": string;
  "unit_keys": Array<string>;
} | {
  "detail": string;
  "kind": "plan_stalled";
  "stage"?: string | null;
  "unit_keys": Array<string>;
} | {
  "decision_keys": Array<string>;
  "kind": "human_decision";
} | {
  "gate": HumanGateKind;
  "kind": "human_gate";
  "stage"?: string | null;
} | {
  "kind": "units_blocked";
  "reason": WorkUnitBlockedReason;
  "unit_keys": Array<string>;
} | {
  "id"?: string | null;
  "kind": "capacity";
  "scope": CapacityScope;
} | {
  "detail": string;
  "kind": "unroutable";
} | {
  "cluster_id": string;
  "detail": string;
  "kind": "cluster";
} | {
  "blocking_task_ids": Array<TaskId>;
  "kind": "write_set";
} | {
  "cause": BackoffCause;
  "kind": "backoff";
  "until": string;
} | {
  "kind": "disk_critical";
  "path": string;
} | {
  "detail": string;
  "kind": "disk_forecast";
  "need_bytes": number;
} | {
  "kind": "delegated_children";
  "task_ids": Array<TaskId>;
} | {
  "kind": "review_awaiting_human";
} | {
  "cause": IntegrationWaitCause;
  "detail": string;
  "kind": "depends_on_integration";
  "task_id": TaskId;
} | {
  "cause": TaskDependencyCause;
  "detail": string;
  "kind": "task_dependency";
  "task_id": TaskId;
  "unit_keys": Array<string>;
};

export type TextPart = {
  "lit": string;
} | {
  "input": string;
} | {
  "truncate_chars": {
  "ellipsis": string;
  "input": string;
  "max": number;
};
};

export type Tier = "frontier" | "standard" | "cheap";

export type TierSource = "human" | "system" | "hint" | "default";

export type Timeline = {
  "items": Array<TimelineItem>;
  "task_id": TaskId;
};

export type TimelineItem = {
  "at": string;
  "event": Event;
  "kind": "event";
  "seq": number;
} | {
  "at": string;
  "comment": TaskComment;
  "kind": "comment";
} | {
  "approval": Approval;
  "at": string;
  "kind": "approval";
} | {
  "at": string;
  "kind": "report";
  "report": Report;
} | {
  "at": string;
  "kind": "delegation";
  "run_id": string;
  "tasks": Array<TaskRef>;
} | {
  "at": string;
  "commits": Array<string>;
  "kind": "release";
  "sha12": string;
} | {
  "action": string;
  "at": string;
  "detail": string;
  "kind": "integration";
} | {
  "at": string;
  "kind": "doc";
  "path": string;
  "project_id": ProjectId;
  "title": string;
} | {
  "at": string;
  "discarded"?: number | null;
  "inbox"?: number | null;
  "ingested"?: number | null;
  "kind": "knowledge";
  "run_task_id": TaskId;
  "state": string;
  "via"?: string | null;
};

export type Timers = {
  "backoff_until"?: string | null;
  "consecutive_requeues": number;
  "consecutive_reviewer_requeues": number;
  "lease_expires_at"?: string | null;
  "max_requeues": number;
  "now": string;
};

export type ToolPolicyKind = "subagent_tool" | "llm_cli" | "llm_api" | "pattern_kill";

export type TransitionResult = {
  "cascaded"?: Array<TaskRef>;
  "from": Status;
  "id": TaskId;
  "reason": string;
  "to": Status;
};

export type TreeEntry = {
  "kind": string;
  "name": string;
  "path": string;
  "size"?: number | null;
};

export type TreeFileView = {
  "binary": boolean;
  "path": string;
  "repo": string;
  "size": number;
  "text"?: string | null;
  "too_large": boolean;
};

export type TreeInfo = {
  "base_commit"?: string | null;
  "depth": number;
  "parent_unit"?: ParentUnit | null;
  "root_id": TaskId;
};

export type TreeLimitsUsage = {
  "leaves": number;
  "max_leaves": number;
  "max_open_decisions": number;
  "max_replans": number;
  "max_runs": number;
  "max_usd"?: number | null;
  "open_decisions": number;
  "replans": number;
  "runs": number;
  "tokens": number;
  "usd": number;
  "usd_unknown_runs": number;
};

export type TreeNodePhase = "planning" | "executing" | "repairing" | "verifying" | "awaiting_human" | "awaiting_plan_approval";

export type TreeNodeStall = {
  "detail": string;
  "reason": string;
  "since"?: string | null;
};

export type TreeRepoView = {
  "base"?: string | null;
  "branch"?: string | null;
  "dir": string;
  "kind": string;
  "name": string;
};

export type TreeStageView = {
  "integrate_key": string;
  "key": string;
  "order": number;
  "state": StageState;
};

export type TreeUnitView = {
  "blocked_reason"?: WorkUnitBlockedReason | null;
  "child_task_id"?: TaskId | null;
  "depends_on"?: Array<string>;
  "key": string;
  "kind": WorkUnitKind;
  "seq": number;
  "stage"?: string | null;
  "status": WorkUnitStatus;
  "title": string;
  "waiting_on"?: Array<string>;
  "waiting_stage"?: string | null;
};

export type TreeView = {
  "entries": Array<TreeEntry>;
  "path": string;
  "repo": string;
  "repos": Array<TreeRepoView>;
};

export type TrustedDevice = {
  "absolute_expires_at"?: number | null;
  "actor": string;
  "created_at": number;
  "expires_at": number;
  "id": string;
  "last_used_at"?: number | null;
  "method": TrustedDeviceMethod;
  "name": string;
  "revoked_at"?: number | null;
  "revoked_reason"?: TrustedDeviceRevokeReason | null;
};

export type TrustedDeviceList = {
  "devices": Array<TrustedDevice>;
  "limit": number;
  "now": number;
};

export type TrustedDeviceMethod = "cookie";

export type TrustedDeviceRegisterBody = {
  "assertion": HumanAttestation;
  "name": string;
  "secret_hash": string;
};

export type TrustedDeviceRejectReason = "unknown" | "mismatch" | "revoked" | "expired" | "reuse" | "limit";

export type TrustedDeviceResult = {
  "device": TrustedDevice;
};

export type TrustedDeviceRevokeReason = "owner" | "reuse";

export type TrustedDeviceRevokeResult = {
  "device": TrustedDevice;
  "revoked": boolean;
};

export type TrustedDeviceVerifyBody = {
  "assertion": HumanAttestation;
  "device_id": string;
  "next_hash"?: string | null;
  "presented_hash": string;
  "readonly"?: boolean;
};

export type TrustedLogin = {
  "consent"?: ConsentPolicy | null;
  "login_url": string;
  "password_selector": string;
  "policy_id": string;
  "post_login"?: PostLogin | null;
  "revision": number;
  "submit_selector"?: string | null;
  "username_selector"?: string | null;
};

export type TunnelForwardLive = {
  "last_error"?: string | null;
  "listen": string;
  "listener"?: boolean;
  "target": string;
  "target_healthy"?: boolean;
  "up": boolean;
};

export type UnitContext = {
  "from_work_units"?: Array<string>;
  "knowledge"?: Array<string>;
  "paths"?: Array<string>;
  "repo"?: RepoSelector | null;
};

export type UnitDeclared = "leaf" | "task";

export type UnitGateAction = "promoted" | "auto_leaf" | "decision" | "kept_task" | "demoted";

export type UnitRetryAction = "rereview" | "recreate";

export type UnitRetryBody = {
  "expected_child_task_id"?: TaskId | null;
};

export type UnitRetryResult = {
  "action": UnitRetryAction;
  "child_task_id": TaskId;
  "previous_child_task_id": TaskId;
  "task_id": TaskId;
  "unit_key": string;
  "work_unit_id": string;
};

export type UnitWait = {
  "key": string;
  "stage"?: string | null;
  "waiting_on": Array<string>;
  "waiting_stage"?: string | null;
};

export type UnreadCountView = {
  "by_kind": {
  [key: string]: number;
};
  "events": number;
  "unread": number;
};

export type Urgency = "daily" | "immediate";

export type Usage = {
  "cache_creation_tokens"?: number | null;
  "cache_read_tokens"?: number | null;
  "context_tokens"?: number | null;
  "cost_usd"?: number | null;
  "duplicate_reads"?: number | null;
  "input_tokens"?: number | null;
  "output_tokens"?: number | null;
  "session_resumed"?: boolean | null;
};

export type VerdictView = {
  "criterion_idx": number;
  "pass": boolean;
  "reason": string;
  "run_id": string;
  "ts": string;
};

export type WaitingOn = {
  "kind": WaitingOnKind;
  "note": string;
  "target"?: string | null;
};

export type WaitingOnKind = "human" | "task" | "external";

export type WorkUnitBlockedReason = "question" | "dependency_failed" | "limit" | "plan_issue" | "decision" | "infra" | "cluster_jobs" | "waiting_for_auth" | "continuation_cap";

export type WorkUnitBudget = {
  "max_turns"?: number | null;
  "max_wall_secs"?: number | null;
};

export type WorkUnitCheck = {
  "cmd": string;
  "expect_exit"?: number;
  "scope"?: boolean;
};

export type WorkUnitCheckLog = {
  "cmd": string;
  "duration_ms"?: number | null;
  "exit"?: number | null;
  "index": number;
  "key": string;
  "pass"?: boolean | null;
  "running": boolean;
  "size": number;
  "started_at": string;
  "tail": string;
  "total": number;
  "truncated": boolean;
  "work_unit_id": string;
};

export type WorkUnitContext = {
  "from_work_units"?: Array<string>;
  "knowledge"?: Array<string>;
  "paths"?: Array<string>;
};

export type WorkUnitKind = "investigate" | "design" | "implement" | "test" | "release" | "repair" | "other" | "integrate" | "task";

export type WorkUnitSpec = {
  "budget"?: WorkUnitBudget | null;
  "checks"?: Array<WorkUnitCheck>;
  "context"?: WorkUnitContext;
  "depends_on"?: Array<string>;
  "done_when"?: Array<string>;
  "features"?: unknown;
  "harness"?: string | null;
  "key": string;
  "kind": WorkUnitKind;
  "objective": string;
  "outputs"?: Array<string>;
  "phase"?: string | null;
  "title": string;
};

export type WorkUnitStatus = "pending" | "ready" | "needs_continuation" | "running" | "done" | "failed" | "blocked" | "superseded" | "cancelled";

export type WorkUnitView = {
  "base_commit"?: string | null;
  "blocked_reason"?: WorkUnitBlockedReason | null;
  "branch"?: string | null;
  "child_task_id"?: string | null;
  "continuations": number;
  "created_at": string;
  "depends_on": Array<string>;
  "head_commit"?: string | null;
  "id": string;
  "integrated_commit"?: string | null;
  "key": string;
  "kind": WorkUnitKind;
  "last_checkpoint_run_id"?: string | null;
  "last_run_id"?: string | null;
  "phase"?: string | null;
  "quota"?: Array<QuotaUse>;
  "retries": number;
  "running_run_id"?: string | null;
  "runs": number;
  "seq": number;
  "spec": WorkUnitSpec;
  "status": WorkUnitStatus;
  "updated_at": string;
};

export type WorkerHint = {
  "tier": Tier;
};

export type WorkspaceMode = "worktree" | "shared";

export type WorkspaceSpec = {
  "kind": "local";
  "mode"?: WorkspaceMode | null;
  "path": string;
} | {
  "cluster": string;
  "kind": "remote";
  "mode"?: WorkspaceMode | null;
  "path"?: string;
};

export type WorktreeView = {
  "branch": string;
  "dir": string;
  "project": string;
};
