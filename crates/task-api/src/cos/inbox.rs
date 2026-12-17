//! `GET /api/v1/cos/inbox` and `POST /api/v1/cos/inbox/{i}/resolve` (ADR 2026-10-05 D3).
//!
//! A CoS run settles one triage item with `outcome=answer|observe|escalate`. The API decides only
//! structure, credential, the current revision and explicit `human_required`; the judgment itself
//! is the worker's. `answer` turns the existing [`InboxAnswerBody`] into the source's domain request
//! and runs it through [`super::operations::dispatch`], the same operation layer as
//! `/cos/operations`, so the domain validation is never bypassed. The item outcome, the
//! `cos_operations` row, its audit envelope event and its chat card are one transaction.
//! `escalate` validates the escalation packet and claims the durable outbox row; the notifier sends.

use crate::chat::chat_problem;
use axum::Extension;
use axum::body::Body;
use axum::extract::{RawQuery, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use task_core::TaskId;
use task_core::chat::{AuditContext, ChatActor, ChatError};
use task_core::cos_inbox::{CosInboxItem, cos_inbox_item, cos_inbox_items, cos_inbox_superseded};
use task_core::store::SqliteStore;
use task_ops::human_inbox::{InboxItem, InboxKind};
use time::OffsetDateTime;
use ulid::Ulid;

use super::basis::{self, BasisTarget, DelegatedBasis};
use super::operations::{
    DispatchEnv, ItemMark, Matched, OperationAudit, OperationView, bind_run_policy, dispatch,
    request_hash,
};
use super::{CosCaller, cos_only, reject_identity_claims, triage_view};
use crate::http_io::{ApiResult, Params, json_response};
use crate::inbox_notifications::{InboxAnswerBody, delegated_request, human_feed};
use crate::problem::{ApiProblem, store_problem};
use crate::query::QueryParams;
use crate::state::ApiState;

/// Item states of `cos_inbox_items` accepted by `GET /cos/inbox?state=`.
const STATES: &[&str] = &[
    "pending",
    "running",
    "answered",
    "observed",
    "escalated",
    "fallback",
    "resolved",
];
const DEFAULT_LIMIT: usize = 100;
const MAX_LIMIT: usize = 500;
/// Option key of a free-text question: the human answers in the web screen.
pub const REPLY_OPTION: &str = "reply";
/// Task labels a person sets to keep every wait of the task with the human.
const HUMAN_REQUIRED_LABELS: &[&str] = &["human_required", "human-required"];
const MAX_SUMMARY_CHARS: usize = 600;
/// ADR 2026-10-28-cos-inbox-chat-summary D3: bound of one option's text.
const MAX_OPTION_DETAIL_CHARS: usize = 600;

mod human_packet;
mod reserved_options;

pub use human_packet::OnNoAnswer;
use task_core::notify::Urgency;

pub(crate) fn routes() -> axum::Router<ApiState> {
    axum::Router::new()
        .route("/api/v1/cos/inbox", get(list))
        .route("/api/v1/cos/inbox/{i}/resolve", post(resolve))
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct CosInboxList {
    pub items: Vec<CosInboxItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ResolveOutcome {
    Answer,
    Observe,
    Escalate,
}

#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EscalationOption {
    pub key: String,
    pub label: String,
    /// What choosing it means, in full sentences (ADR 2026-10-28-cos-inbox-chat-summary D3). The
    /// chat shows it under the label; a label alone (「今回だけ認める」) does not say what is allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// ADR 2026-12-16-objective-decision-loop D5・付記 A12-4: what changes once this option is chosen
    /// (`detail` says what it means). Required for `to = human`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consequence: Option<String>,
}

/// ADR 2026-11-12-cos-triage-scope D2: who an escalated item is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Addressee {
    /// The person: the outbox notification (Discord) and the card in the general CoS window.
    Human,
    /// The external operator (an operation outside Celeris: a policy-only branch to main, a
    /// promote or rollback, a host operation). The route only; nothing is sent to Discord.
    Operator,
}

/// D3 escalation packet. `recommended` is one of `options[].key` or null (then the reason says why).
#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EscalationPacket {
    /// ADR 2026-11-12-cos-triage-scope D2: `human` or `operator`.
    pub to: Addressee,
    pub summary: String,
    /// ADR 2026-10-30-cos-review-open-waits D3: which request and task the item comes from and why
    /// the decision is needed now, with task-internal words paraphrased. Required for `to = human`
    /// (ADR 2026-12-16-objective-decision-loop D5・付記 A12-4, like every field down to `urgency`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// D3: what happens once the person answers (which task resumes, what it does next).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_answer: Option<String>,
    /// A12-4: the objective the question serves (`outcome:` | `incident:` | `goal:` + id, D2). A
    /// question about an objective the ledger closed, rejected or holds before its reevaluation is 422.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objective_key: Option<String>,
    /// D5: why the person decides this now (and, for `urgency = immediate`, why it cannot wait).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decide_now_reason: Option<String>,
    /// D5: the deadline of the answer (RFC 3339, later than now).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_at: Option<String>,
    /// D5: what happens without an answer by `deadline_at` (`recommended` needs `recommended`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_no_answer: Option<OnNoAnswer>,
    /// A12-1・A12-3・A12-10: must equal `task_core::notify::required_urgency`: `immediate` exactly for a
    /// listed failure or a deadline within 24 hours (else 422 `cos_escalation_urgency_required`), `daily`
    /// (waits for the digest) otherwise (else 422 `cos_escalation_urgency_not_allowed`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub urgency: Option<Urgency>,
    pub options: Vec<EscalationOption>,
    pub recommended: Option<String>,
    pub recommendation_reason: String,
    /// ADR 2026-11-12-discord-person-or-operator D2: the `options[].key` only the person may choose
    /// (the D1 list of ADR 2026-11-12-cos-triage-scope). Required for `to = human` unless the person
    /// keeps the whole item; a `recommended` outside it is answered by CoS first (`inbox/reserved_options.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reserved_options: Vec<String>,
    pub web_path: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResolveBody {
    pub idempotency_key: String,
    /// The `source_revision` of the item the worker judged.
    pub expected_revision: String,
    pub outcome: ResolveOutcome,
    pub reason: String,
    pub policy_version: String,
    /// The worker's own estimate in 0..=1 that a person would choose the same (cos-inbox-triage §4).
    /// Optional so older bodies keep working; kept in the operation payload/result, not in `reason`.
    #[serde(default)]
    pub confidence: Option<f64>,
    #[serde(default)]
    pub answer: Option<InboxAnswerBody>,
    #[serde(default)]
    pub escalation: Option<EscalationPacket>,
    /// ADR 2026-10-28-cos-routine-delegated-answers D2: required for outcome=answer (which routine
    /// judgment this is and its evidence); must be null otherwise.
    #[serde(default)]
    pub basis: Option<DelegatedBasis>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ResolveResponse {
    pub item: Option<CosInboxItem>,
    pub operation: OperationView,
    /// The outbox notification of `escalate` (null when the item was already routed).
    pub notification_id: Option<String>,
}

fn unprocessable(code: &'static str, detail: impl Into<String>) -> ApiProblem {
    ApiProblem::new(StatusCode::UNPROCESSABLE_ENTITY, code, detail)
}

pub(super) fn revision_conflict(detail: impl Into<String>) -> ApiProblem {
    ApiProblem::new(StatusCode::CONFLICT, "cos_inbox_revision_conflict", detail)
}

pub(crate) fn human_required_problem(why: &str) -> ApiProblem {
    ApiProblem::new(
        StatusCode::FORBIDDEN,
        "cos_human_required",
        format!("this wait is explicitly human_required ({why}); escalate it instead"),
    )
}

async fn list(State(state): State<ApiState>, RawQuery(raw): RawQuery) -> ApiResult {
    let q = QueryParams::parse(raw.as_deref(), &["state", "limit"])?;
    let filter = q.single("state")?.map(str::to_owned);
    if let Some(s) = filter.as_deref().filter(|s| !STATES.contains(s)) {
        return Err(ApiProblem::bad_request(format!("unknown item state: {s}")));
    }
    let limit = match q.single("limit")? {
        None => DEFAULT_LIMIT,
        Some(raw) => raw
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=MAX_LIMIT).contains(n))
            .ok_or_else(|| ApiProblem::bad_request(format!("limit must be 1..={MAX_LIMIT}")))?,
    };
    let items = state
        .blocking(move |store| {
            cos_inbox_items(store, filter.as_deref(), limit).map_err(chat_problem)
        })
        .await?;
    Ok(json_response(StatusCode::OK, &CosInboxList { items }))
}

/// The derived human-inbox item a triage source points at. Inbox sources use the derived item id as
/// `source_key` (or `<kind>-<key>`); notices have no inbox item.
fn source_item<'a>(items: &'a [InboxItem], item: &CosInboxItem) -> Option<&'a InboxItem> {
    if item.source_kind == "notice" {
        return None;
    }
    let prefixed = format!("{}-{}", item.source_kind, item.source_key);
    items
        .iter()
        .find(|x| x.id == item.source_key || x.id == prefixed)
}

/// The same-app path the escalation link must point at, derived from the target only.
pub(crate) fn derived_web_path(item: &CosInboxItem, source: Option<&InboxItem>) -> String {
    match source {
        Some(found) => match &found.task {
            Some(task) => format!("/tasks/{}", task.id),
            None => "/inbox".to_string(),
        },
        None if item.source_kind == "notice" => "/notifications".to_string(),
        None => "/inbox".to_string(),
    }
}

/// Explicit `human_required` (D3「人に回す基準」): a human check (acceptance with `Check::Human`
/// waiting for its verdict), or any wait — decision, approval, plan/phase gate — of a task the person
/// marked with a `human_required` label. Policy skills and config cannot lift it. Shared by resolve
/// and `/cos/operations`.
pub(crate) fn human_required_reason(
    store: &SqliteStore,
    kind: Option<InboxKind>,
    task_id: Option<TaskId>,
) -> Result<Option<String>, ApiProblem> {
    if kind == Some(InboxKind::AcceptanceCheck) {
        return Ok(Some("human check".into()));
    }
    let Some(task_id) = task_id else {
        return Ok(None);
    };
    let Some(task) = store.get(task_id).map_err(store_problem)? else {
        return Ok(None);
    };
    if task
        .labels
        .iter()
        .any(|l| HUMAN_REQUIRED_LABELS.contains(&l.as_str()))
    {
        return Ok(Some("the task is labeled human_required".into()));
    }
    // ADR 2026-10-28-cos-integrate-task D4: the integrate task failed; the person decides the request.
    if kind == Some(InboxKind::IntegrationRequest) {
        return task_ops::integrate_task::escalated_reason(store, task_id).map_err(store_problem);
    }
    Ok(None)
}

/// Actions of `/cos/operations` that answer a human wait (decision・approval・gate・question).
pub(crate) fn answers_wait(action: &str) -> bool {
    matches!(
        action,
        "decision.answer"
            | "approval.decide"
            | "execution.phase_gate"
            | "execution.plan_gate"
            | "question.answer"
            | "task.reopen"
    )
}

/// The wait a `/cos/operations` request answers: its explicit `human_required` and what a routine
/// basis is checked against (ADR 2026-10-28-cos-routine-delegated-answers D2). `None` when the
/// action answers no wait.
#[derive(Default)]
pub(crate) struct OperationWait {
    pub human_required: Option<String>,
    pub target: BasisTarget,
    /// ADR 2026-11-12-cos-triage-scope D1/D4: what a person keeps of the open wait.
    pub reserved: Option<task_ops::triage_match::Reserved>,
}

/// `human_required` and the basis target of a `/cos/operations` request that answers a wait.
/// `body` gives the chosen `option` and `note` of the direct domain route.
pub(crate) async fn wait_for_operation(
    state: &ApiState,
    matched: &Matched,
    path: &str,
    body: &Value,
) -> Result<Option<OperationWait>, ApiProblem> {
    if !answers_wait(matched.action) {
        return Ok(None);
    }
    let feed = human_feed(state).await?;
    // ADR 2026-10-29-cos-review-rework-reopen D3: reopening a task whose failure waits in the inbox
    // answers that wait (its native route is `retry`, so it is found by the task).
    let reopen = matched.action == "task.reopen";
    let found = feed.items.iter().find(|x| {
        if reopen {
            x.kind == InboxKind::Failed && x.task.as_ref().map(|t| t.id.to_string()) == matched.id
        } else {
            x.answer
                .native
                .as_ref()
                .is_some_and(|native| native.path == path)
        }
    });
    let task_scoped = match matched.action {
        "execution.phase_gate" => Some(InboxKind::PhaseGate),
        "execution.plan_gate" => Some(InboxKind::PlanGate),
        "question.answer" => Some(InboxKind::Question),
        _ => None,
    };
    let kind = found.map(|x| x.kind).or(task_scoped);
    let task_id = found
        .and_then(|x| x.task.as_ref().map(|t| t.id))
        .or_else(|| {
            task_scoped
                .and(matched.id.as_deref())
                .and_then(|id| id.parse().ok())
        });
    let override_source = match matched.action {
        "decision.answer" => matched.id.as_ref().map(|id| ("decision", id.clone())),
        "approval.decide" => matched.id.as_ref().map(|id| ("authorization", id.clone())),
        _ => None,
    };
    let text = |name: &str| {
        body.get(name)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    // Only an open wait (found in the derived inbox) needs a basis; a closed one is the domain's
    // own refusal (409 and the like).
    let target = BasisTarget {
        kind: found.map(|x| x.kind),
        recommended: found.and_then(|x| x.recommended.clone()),
        task_id,
        // The chosen key: `option` (decision・inbox), `action` (gates) or `decision` (approval).
        option: if reopen {
            Some(basis::REOPEN_OPTION.to_owned())
        } else {
            text("option")
                .or_else(|| text("action"))
                .or_else(|| text("decision"))
        },
        // `approval.decide` carries the free text in `answer`.
        note: text("note").or_else(|| {
            (matched.action == "approval.decide")
                .then(|| text("answer"))
                .flatten()
        }),
        approval_id: (matched.action == "approval.decide")
            .then(|| matched.id.clone())
            .flatten(),
    };
    let open = found.cloned();
    let (human_required, reserved) = state
        .blocking(move |store| {
            let reserved = match open.as_ref() {
                Some(wait) => reserved(store, wait.kind.as_str(), Some(wait))?,
                None => None,
            };
            if let Some((source_kind, id)) = override_source
                && store
                    .cos_override_wait_requires_human(source_kind, &id)
                    .map_err(chat_problem)?
            {
                return Ok((Some("human override wait".into()), reserved));
            }
            Ok((human_required_reason(store, kind, task_id)?, reserved))
        })
        .await?;
    Ok(Some(OperationWait {
        human_required,
        target,
        reserved,
    }))
}

fn validate_packet(
    store: &SqliteStore,
    packet: &EscalationPacket,
    item: &CosInboxItem,
    source: Option<&InboxItem>,
) -> Result<(), ApiProblem> {
    let invalid = |detail: String| unprocessable("cos_escalation_invalid", detail);
    let summary = packet.summary.trim();
    if summary.is_empty() || summary.chars().count() > MAX_SUMMARY_CHARS {
        return Err(invalid(format!(
            "escalation.summary must be 1..={MAX_SUMMARY_CHARS} characters"
        )));
    }
    if packet.options.is_empty() {
        return Err(invalid(
            "escalation.options must list the current question's options (free text: key=reply)"
                .into(),
        ));
    }
    let free_text = source.is_none_or(|s| {
        s.kind == InboxKind::Question
            || s.options.is_empty()
            || s.options.iter().any(|o| o.needs_note)
    });
    let mut seen = std::collections::HashSet::new();
    for option in &packet.options {
        if option.label.trim().is_empty() {
            return Err(invalid(format!("option {} has an empty label", option.key)));
        }
        if option
            .detail
            .as_deref()
            .is_some_and(|d| d.trim().is_empty() || d.chars().count() > MAX_OPTION_DETAIL_CHARS)
        {
            return Err(invalid(format!(
                "option {} detail must be 1..={MAX_OPTION_DETAIL_CHARS} characters when present",
                option.key
            )));
        }
        if !seen.insert(option.key.as_str()) {
            return Err(invalid(format!("option key {} is repeated", option.key)));
        }
        let offered = source.is_some_and(|s| s.options.iter().any(|o| o.key == option.key));
        if !offered && !(option.key == REPLY_OPTION && free_text) {
            return Err(invalid(format!(
                "option key {} is not an option of the current question",
                option.key
            )));
        }
    }
    if let Some(recommended) = &packet.recommended
        && !packet.options.iter().any(|o| &o.key == recommended)
    {
        return Err(invalid(format!(
            "escalation.recommended {recommended} is not one of escalation.options"
        )));
    }
    if packet.recommendation_reason.trim().is_empty() {
        return Err(invalid(
            "escalation.recommendation_reason must say why (also when recommended is null)".into(),
        ));
    }
    let web_path = packet.web_path.as_str();
    if !web_path.starts_with('/') || web_path.starts_with("//") || web_path.contains("://") {
        return Err(invalid(
            "escalation.web_path must be a path inside the Celeris web app, not a URL".into(),
        ));
    }
    let expected = derived_web_path(item, source);
    if web_path != expected {
        return Err(invalid(format!(
            "escalation.web_path must be {expected} (derived from the target)"
        )));
    }
    // ADR 2026-12-16-objective-decision-loop D5・付記 A12-4 (the operator route takes the route only).
    if packet.to == Addressee::Human {
        human_packet::check(store, packet, item, source, OffsetDateTime::now_utc())?;
    }
    // ADR 2026-11-12-discord-person-or-operator D2.
    reserved_options::check(store, packet, item, source)
}

fn body_problem(error: serde_json::Error) -> ApiProblem {
    let detail = error.to_string();
    if detail.starts_with("unknown field") {
        ApiProblem::bad_request(detail)
    } else {
        unprocessable("validation", detail)
    }
}

async fn resolve(
    State(state): State<ApiState>,
    caller: Option<Extension<CosCaller>>,
    Params(i): Params<String>,
    RawQuery(raw): RawQuery,
    body: Body,
) -> ApiResult {
    crate::http_io::no_query(&raw)?;
    let Some(Extension(caller)) = caller else {
        return Err(cos_only(
            "/api/v1/cos/inbox/{i}/resolve accepts only a CoS run credential; people answer in /api/v1/inbox",
        ));
    };
    let value: Value = crate::http_io::read_json(body, false).await?;
    reject_identity_claims(&value)?;
    let req: ResolveBody = serde_json::from_value(value.clone()).map_err(body_problem)?;
    for (name, field) in [
        ("reason", &req.reason),
        ("policy_version", &req.policy_version),
        ("idempotency_key", &req.idempotency_key),
        ("expected_revision", &req.expected_revision),
    ] {
        if field.trim().is_empty() {
            return Err(unprocessable(
                "validation",
                format!("{name} must not be empty"),
            ));
        }
    }
    if let Some(c) = req.confidence
        && !(c.is_finite() && (0.0..=1.0).contains(&c))
    {
        return Err(unprocessable(
            "validation",
            "confidence must be a number in 0..=1",
        ));
    }
    let confidence = req.confidence;
    let path = format!("/api/v1/cos/inbox/{i}/resolve");
    let action = match req.outcome {
        ResolveOutcome::Answer => "inbox.answer",
        ResolveOutcome::Observe => "inbox.observe",
        ResolveOutcome::Escalate => "inbox.escalate",
    };
    let mut audit = OperationAudit {
        ctx: AuditContext {
            actor: ChatActor::Cos,
            thread_id: caller.thread_id.clone(),
            run_id: caller.run_id.clone(),
            operation_id: Ulid::new().to_string(),
            reason: req.reason.clone(),
            policy_version: req.policy_version.clone(),
        },
        idempotency_key: req.idempotency_key.clone(),
        request_hash: request_hash("POST", &path, &value),
        expected_revision: Some(req.expected_revision.clone()),
        payload: value,
        item: None,
    };
    // The derived inbox is built before the blocking section; the store re-checks the item state.
    let feed = human_feed(&state).await?;
    let env = DispatchEnv::of(&state);
    let item_key = i.clone();
    let lookup = i.clone();
    let (operation, notification_id) = state
        .blocking(move |store| {
            if let Some(existing) = store
                .cos_operation_find(&audit.ctx.thread_id, &audit.idempotency_key)
                .map_err(chat_problem)?
            {
                if existing.request_hash != audit.request_hash {
                    return Err(ApiProblem::new(
                        StatusCode::CONFLICT,
                        "chat_conflict",
                        "idempotency_key was used with a different request",
                    ));
                }
                return Ok((existing, None));
            }
            bind_run_policy(store, &mut audit, "cos_inbox_item", &item_key, Some(action))?;
            let rejecter = audit.clone();
            let reject =
                |problem: ApiProblem| rejecter.reject(store, "cos_inbox_item", &item_key, problem);
            // Reads stay outside `audit.apply` / `dispatch` (ADR 2026-11-19-chat-attachment-store-
            // connection §3): without a read pool they take the write connection's mutex.
            let Some(item) = cos_inbox_item(store, &i).map_err(chat_problem)? else {
                return Err(reject(chat_problem(ChatError::NotFound {
                    kind: "triage item",
                    id: i.clone(),
                })));
            };
            if let Some(problem) = triage_view::terminal_conflict(store, &item).map_err(chat_problem)? {
                return Err(reject(problem));
            }
            if item.source_revision != req.expected_revision {
                return Err(reject(revision_conflict(format!(
                    "triage item {i} is revision {}, expected {}",
                    item.source_revision, req.expected_revision
                ))));
            }
            if cos_inbox_superseded(store, &item.id).map_err(chat_problem)? {
                return Err(reject(revision_conflict(format!(
                    "a newer revision of {}:{} was ingested; judge that one",
                    item.source_kind, item.source_key
                ))));
            }
            let source = source_item(&feed.items, &item);
            let inbox_source = item.source_kind != "notice";
            match req.outcome {
                ResolveOutcome::Answer => {
                    if req.escalation.is_some() {
                        return Err(reject(unprocessable(
                            "validation",
                            "escalation must be null for outcome=answer",
                        )));
                    }
                    let Some(input) = req.answer.as_ref() else {
                        return Err(reject(unprocessable(
                            "validation",
                            "answer is required for outcome=answer",
                        )));
                    };
                    let Some(found) = source else {
                        return Err(reject(if inbox_source {
                            revision_conflict(format!(
                                "the source wait of {i} is no longer open (answered or changed)"
                            ))
                        } else {
                            unprocessable("validation", "a notice has nothing to answer")
                        }));
                    };
                    if let Some(kept) = kept_by_person(store, &item, Some(found))? {
                        return Err(reject(kept.refuse_answer()));
                    }
                    crate::inbox_notifications::validate_answer(found, input)
                        .map_err(|e| reject(unprocessable("validation", e.detail())))?;
                    let Some(routine) = req.basis.as_ref() else {
                        return Err(reject(basis::missing()));
                    };
                    let target = answer_target(found, input);
                    basis::validate(store, routine, &target).map_err(&reject)?;
                    audit.ctx.reason =
                        format!("{}: {}", basis::reason_prefix(routine), audit.ctx.reason);
                    let (method, domain_path, domain_body) =
                        delegated_request(found, input).map_err(&reject)?;
                    audit.item = Some(ItemMark::new(&item.id, "answered"));
                    let op = dispatch(
                        store,
                        &env,
                        &audit,
                        method.as_str(),
                        &domain_path,
                        domain_body,
                    )?;
                    // ADR 2026-11-11-cos-standing-context D4: audit the use of a standing grant.
                    basis::grant_used(store, routine, &target, &audit, &op);
                    Ok((op, None))
                }
                ResolveOutcome::Observe => {
                    if req.escalation.is_some() || req.answer.is_some() || req.basis.is_some() {
                        return Err(reject(unprocessable(
                            "validation",
                            "answer, escalation and basis must be null for outcome=observe",
                        )));
                    }
                    if source.is_some_and(|s| !s.kind.observable_while_open()) {
                        return Err(reject(unprocessable(
                            "cos_observe_needs_judgment",
                            "the source is an unresolved wait that needs a judgment; answer or escalate it",
                        )));
                    }
                    audit.item = Some(ItemMark::new(&item.id, "observed"));
                    let op = audit.apply(store, "cos_inbox_item", &item.id, action, |_| {
                        Ok(serde_json::json!({"item_id": item.id, "outcome": "observed", "confidence": confidence}))
                    })?;
                    Ok((op, None))
                }
                ResolveOutcome::Escalate => {
                    if req.answer.is_some() || req.basis.is_some() {
                        return Err(reject(unprocessable(
                            "validation",
                            "answer and basis must be null for outcome=escalate",
                        )));
                    }
                    let Some(packet) = req.escalation.as_ref() else {
                        return Err(reject(unprocessable(
                            "cos_escalation_invalid",
                            "escalation is required for outcome=escalate",
                        )));
                    };
                    if inbox_source && source.is_none() {
                        return Err(reject(revision_conflict(format!(
                            "the source wait of {i} is no longer open (answered or changed)"
                        ))));
                    }
                    validate_packet(store, packet, &item, source).map_err(&reject)?;
                    if packet.to == Addressee::Operator {
                        let op = escalate_to_operator(store, &mut audit, &item, source, action)
                            .map_err(&reject)?;
                        return Ok((op, None));
                    }
                    let outbox = outbox_body(&item, packet, source, &audit.ctx.operation_id);
                    // Claim first: a crash after the claim leaves the outbox, and a retried resolve
                    // finds the route taken and still records the outcome.
                    let notification_id = store
                        .cos_triage_outbox_claim(
                            &item.id,
                            "escalation",
                            &outbox.to_string(),
                            OffsetDateTime::now_utc(),
                        )
                        .map_err(chat_problem)?;
                    audit.item = Some(ItemMark::new(&item.id, "escalated"));
                    let result = serde_json::json!({
                        "item_id": item.id,
                        "outcome": "escalated",
                        "addressee": "human",
                        "notification_id": notification_id,
                        "already_routed": notification_id.is_none(),
                        "confidence": confidence,
                    });
                    let op = audit.apply(store, "cos_inbox_item", &item.id, action, |_| {
                        Ok(result)
                    })?;
                    Ok((op, notification_id))
                }
            }
        })
        .await?;
    state.chat.events.notify_waiters();
    let item = state
        .blocking(move |store| cos_inbox_item(store, &lookup).map_err(chat_problem))
        .await?;
    Ok(json_response(
        StatusCode::OK,
        &ResolveResponse {
            item,
            operation: OperationView::from(operation),
            notification_id,
        },
    ))
}

/// ADR 2026-11-12-cos-triage-scope D1/D3: the basis of a CoS answer to `wait` without a human
/// instruction: not a matter a person keeps, present, and passing its category's checks.
pub(crate) fn own_judgment<'a>(
    store: &SqliteStore,
    wait: &OperationWait,
    routine: Option<&'a DelegatedBasis>,
) -> Result<&'a DelegatedBasis, ApiProblem> {
    if let Some(reserved) = wait.reserved {
        return Err(basis::reserved_for_human(reserved));
    }
    let routine = routine.ok_or_else(basis::missing)?;
    basis::validate(store, routine, &wait.target)?;
    Ok(routine)
}

/// What a person keeps of an open item (D3「人に回す基準」and ADR 2026-11-12-cos-triage-scope
/// D1/D2): CoS may neither answer it nor route it to the operator.
enum Kept {
    /// A human override wait or an explicit `human_required` (label, human check).
    HumanRequired(String),
    /// A matter the deterministic match reserves for a person.
    Reserved(task_ops::triage_match::Reserved),
}

impl Kept {
    /// The refusal of a CoS answer: 403 for an explicit `human_required`, 422 for a reserved matter.
    fn refuse_answer(self) -> ApiProblem {
        match self {
            Kept::HumanRequired(why) => human_required_problem(&why),
            Kept::Reserved(reserved) => basis::reserved_for_human(reserved),
        }
    }

    /// The refusal of an escalation to the operator (D2): 422, escalate it with to=human.
    fn refuse_operator(self) -> ApiProblem {
        match self {
            Kept::HumanRequired(why) => basis::kept_for_human(&why),
            Kept::Reserved(reserved) => basis::reserved_for_human(reserved),
        }
    }
}

/// What a person keeps of this item, or `None` when CoS may answer it or route it to the operator:
/// a human override wait, an explicit `human_required` of its source wait, or a matter the
/// deterministic match reserves for a person.
fn kept_by_person(
    store: &SqliteStore,
    item: &CosInboxItem,
    source: Option<&InboxItem>,
) -> Result<Option<Kept>, ApiProblem> {
    let override_wait = store
        .cos_override_wait_requires_human(&item.source_kind, &item.source_key)
        .map_err(chat_problem)?;
    if override_wait {
        return Ok(Some(Kept::HumanRequired("human override wait".into())));
    }
    let task = source.and_then(|s| s.task.as_ref()).map(|t| t.id);
    if let Some(why) = human_required_reason(store, source.map(|s| s.kind), task)? {
        return Ok(Some(Kept::HumanRequired(why)));
    }
    Ok(reserved(store, &item.source_kind, source)?.map(Kept::Reserved))
}

/// The outbox (Discord) body of an escalation addressed to the person.
fn outbox_body(
    item: &CosInboxItem,
    packet: &EscalationPacket,
    source: Option<&InboxItem>,
    operation_id: &str,
) -> Value {
    serde_json::json!({
        "item_id": item.id,
        "source_kind": item.source_kind,
        "source_key": item.source_key,
        "source_revision": item.source_revision,
        "operation_id": operation_id,
        "summary": packet.summary,
        "background": packet.background,
        "on_answer": packet.on_answer,
        // ADR 2026-12-16-objective-decision-loop 付記 A12-1・A12-4: the digest and the inbox read these.
        "objective_key": packet.objective_key,
        "decide_now_reason": packet.decide_now_reason,
        "deadline_at": packet.deadline_at,
        "on_no_answer": packet.on_no_answer,
        "urgency": packet.urgency,
        "options": packet.options,
        "recommended": packet.recommended,
        "recommendation_reason": packet.recommendation_reason,
        "blocking": source.map(|s| s.blocking.summary.clone()),
        "web_path": packet.web_path,
        // ADR 2026-10-28-single-human-window-general-cos D2: the general card names the task.
        "task_id": source.and_then(|s| s.task.as_ref()).map(|t| t.id.to_string()),
    })
}

/// ADR 2026-11-12-cos-triage-scope D2: route an escalated item to the external operator. A matter
/// a person keeps (D1, `human_required` included) is refused; the route is taken in the audit's
/// transaction and nothing is sent (no notification row, no card in the person's window).
fn escalate_to_operator(
    store: &SqliteStore,
    audit: &mut OperationAudit,
    item: &CosInboxItem,
    source: Option<&InboxItem>,
    action: &str,
) -> Result<task_core::chat::CosOperation, ApiProblem> {
    if let Some(kept) = kept_by_person(store, item, source)? {
        return Err(kept.refuse_operator());
    }
    audit.item = Some(ItemMark::new(&item.id, "escalated"));
    let confidence = audit
        .payload
        .get("confidence")
        .cloned()
        .unwrap_or(Value::Null);
    let at = OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|e| unprocessable("validation", e.to_string()))?;
    audit.apply(store, "cos_inbox_item", &item.id, action, |tx| {
        let routed = task_core::cos_fallback::take_operator_route(tx, &item.id, &at)?;
        Ok(serde_json::json!({
            "item_id": item.id,
            "outcome": "escalated",
            "addressee": "operator",
            "notification_id": null,
            "already_routed": !routed,
            "confidence": confidence,
        }))
    })
}

/// ADR 2026-11-12-cos-triage-scope D1/D4: what a person keeps of this item, by the same
/// deterministic match the daemon shows CoS before it judges.
pub(crate) fn reserved(
    store: &SqliteStore,
    source_kind: &str,
    source: Option<&InboxItem>,
) -> Result<Option<task_ops::triage_match::Reserved>, ApiProblem> {
    let body = source
        .and_then(|s| s.detail_full.as_deref().or(s.detail.as_deref()))
        .unwrap_or("");
    let input = task_ops::triage_match::MatchInput {
        source_kind,
        source_key: source.map_or("", |s| s.id.as_str()),
        title: source.map_or("", |s| s.title.as_str()),
        body,
        project_id: source.and_then(|s| s.project_id.as_deref()),
        recommended: source.and_then(|s| s.recommended.as_deref()),
    };
    task_ops::triage_match::match_item(store, input, OffsetDateTime::now_utc())
        .map(|m| m.reserved)
        .map_err(store_problem)
}

/// What a routine-answer basis is checked against: the derived wait and the chosen answer.
pub(crate) fn answer_target(found: &InboxItem, input: &InboxAnswerBody) -> BasisTarget {
    BasisTarget {
        kind: Some(found.kind),
        recommended: found.recommended.clone(),
        task_id: found.task.as_ref().map(|t| t.id),
        option: (!input.option.is_empty()).then(|| input.option.clone()),
        note: input.note.clone(),
        approval_id: (found.kind == InboxKind::Authorization)
            .then(|| found.id.strip_prefix("authorization-").map(str::to_owned))
            .flatten(),
    }
}
