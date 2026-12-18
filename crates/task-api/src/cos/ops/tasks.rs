//! tasks registry and shared-operation dispatch (ADR 2026-10-09 D3).

use super::super::operations::{DispatchEnv, Matched, OperationAudit};
use super::super::operations::{audited, decode_optional, decode_problem, path_param};
use crate::human_epoch::HumanEpoch;
use crate::problem::ApiProblem;
use crate::query::parse_task_id;
use serde_json::Value;
use task_core::chat::CosOperation;
use task_core::store::SqliteStore;

/// Registered `(method, path, action)` operations.
pub(crate) const ALLOWED: &[(&str, &str, &str)] = &[
    ("POST", "/api/v1/tasks", "task.create"),
    (
        "POST",
        crate::handlers::delivery::PATTERN,
        "delivery.prepare_failure_close",
    ),
    (
        "POST",
        "/api/v1/tasks/{id}/changes/{repo}/integrate",
        "task.integrate",
    ),
    (
        "POST",
        "/api/v1/tasks/{id}/changes/{repo}/pr/merge",
        "task.pr_merge",
    ),
    ("POST", "/api/v1/tasks/{id}/comments", "comment.create"),
    (
        "POST",
        "/api/v1/tasks/{id}/execution/phase-gate",
        "execution.phase_gate",
    ),
    ("POST", "/api/v1/tasks/{id}/answer", "question.answer"),
    (
        "POST",
        "/api/v1/tasks/{id}/execution/plan-gate",
        "execution.plan_gate",
    ),
    (
        "POST",
        "/api/v1/tasks/{id}/execution-plan",
        "execution.plan_adopt",
    ),
    ("PATCH", "/api/v1/tasks/{id}", "task.update"),
    ("POST", "/api/v1/tasks/{id}/reopen", "task.reopen"),
    ("POST", "/api/v1/tasks/{id}/retry", "task.retry"),
    ("POST", "/api/v1/tasks/{id}/accept", "task.accept"),
    ("POST", "/api/v1/tasks/{id}/approve", "task.approve"),
    ("POST", "/api/v1/tasks/{id}/reject", "task.reject"),
    ("POST", "/api/v1/tasks/{id}/cancel", "task.cancel"),
    ("POST", "/api/v1/tasks/{id}/rereview", "task.rereview"),
    (
        "POST",
        "/api/v1/tasks/{id}/integration-requests/{request}/integrate-task",
        "integration.integrate_task",
    ),
    (
        "POST",
        "/api/v1/tasks/{id}/execution/decompose",
        "execution.decompose",
    ),
    ("POST", "/api/v1/tasks/{id}/pause", "task.pause"),
    ("POST", "/api/v1/tasks/{id}/resume", "task.resume"),
    (
        "PUT",
        "/api/v1/tasks/{id}/execution-plan",
        "execution.put_plan",
    ),
    ("POST", "/api/v1/tasks/{id}/tree/adopt", "tree.adopt"),
];

/// ADR D2 exclusions: `(method, path, reason code and detail)`.
pub(crate) const EXCLUDED: &[(&str, &str, &str)] = &[
    (
        "POST",
        "/api/v1/plans",
        "removed_by_adr_0079: ADR-0079 D13/R5a で撤去済み。人にも変更できない 410 の互換入口を復活させない。",
    ),
    (
        "POST",
        "/api/v1/tasks/{id}/integrations/{repo}/merge",
        "integration_human_decision: merge is a human-only filesystem git operation and cannot run as an agent CoS operation",
    ),
    (
        "POST",
        "/api/v1/tasks/{id}/integrations/{repo}/discard",
        "integration_human_decision: discard is an explicit human disposition and requires the admin credential",
    ),
    (
        "POST",
        "/api/v1/tasks/{id}/integrations/{repo}/hold",
        "integration_human_decision: hold is an explicit human disposition and requires the admin credential",
    ),
    (
        "POST",
        "/api/v1/tasks/{id}/integrations/{repo}/reopen",
        "integration_human_decision: reopen is an explicit human disposition and requires the admin credential",
    ),
    (
        "POST",
        "/api/v1/tasks/{id}/work-units/{wu_id}/retry",
        "human_only: ADR 2026-12-16-blocked-infra-unit-retry D1。基盤の失敗で止まった unit のやり直しは画面・API の管理 token の主体だけ。CoS は子の rereview・reopen を使う（unit は子を追う）。",
    ),
];

pub(crate) fn dispatch(
    store: &SqliteStore,
    env: &DispatchEnv,
    audit: &OperationAudit,
    matched: Matched,
    path: &str,
    body: Value,
) -> Result<CosOperation, ApiProblem> {
    let decode = |error| decode_problem(store, audit, path, error);
    match matched.action {
        "task.create" => {
            let input = serde_json::from_value(body).map_err(decode)?;
            audited(crate::handlers::tasks::create_task_adopted_op(
                store,
                &env.roles,
                &env.genres,
                input,
                None,
                &audit.by(),
                HumanEpoch::NotCounted,
                Some(audit),
                "task.create",
                None,
                env.adopted.as_deref(),
            )?)
        }
        "task.accept" | "task.approve" | "task.reject" | "task.cancel" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = parse_task_id(&raw_id)
                .map_err(|problem| audit.reject(store, "task", &raw_id, problem))?;
            let (note, expected_status) = match matched.action {
                "task.approve" | "task.reject" => {
                    let input: crate::types::DecisionBody =
                        serde_json::from_value(body).map_err(decode)?;
                    (input.note, input.expected_status)
                }
                "task.cancel" => {
                    let input: crate::types::CancelBody =
                        serde_json::from_value(body).map_err(decode)?;
                    (None, input.expected_status)
                }
                _ => {
                    let input: crate::types::ReopenBody =
                        serde_json::from_value(body).map_err(decode)?;
                    (None, input.expected_status)
                }
            };
            audited(crate::handlers::task_actions::gate_action_op(
                store,
                id,
                matched.action,
                note,
                expected_status,
                audit,
            )?)
        }
        "delivery.prepare_failure_close" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = parse_task_id(&raw_id).map_err(|p| audit.reject(store, "task", &raw_id, p))?;
            let release = path_param(crate::handlers::delivery::PATTERN, path, "{release}");
            let input = serde_json::from_value(body).map_err(decode)?;
            audited(crate::handlers::delivery::close_prepare_failure_op(
                store,
                id,
                &release,
                (input, audit.by()),
                HumanEpoch::NotCounted,
                Some(audit),
            )?)
        }
        "task.rereview" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = parse_task_id(&raw_id)
                .map_err(|problem| audit.reject(store, "task", &raw_id, problem))?;
            let input: crate::types::ReopenBody = serde_json::from_value(body).map_err(decode)?;
            audited(crate::handlers::task_actions::rereview_op(
                store,
                id,
                input.expected_status,
                HumanEpoch::NotCounted,
                Some(audit),
            )?)
        }
        "integration.integrate_task" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = parse_task_id(&raw_id)
                .map_err(|problem| audit.reject(store, "task", &raw_id, problem))?;
            let request = path_param(crate::integrate_task::PATTERN, path, "{request}");
            let input = decode_optional(body).map_err(decode)?;
            audited(crate::integrate_task::integrate_task_op(
                store,
                &env.roles,
                &env.genres,
                id,
                &request,
                input,
                &audit.by(),
                HumanEpoch::NotCounted,
                Some(audit),
            )?)
        }
        "execution.decompose" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = parse_task_id(&raw_id)
                .map_err(|problem| audit.reject(store, "task", &raw_id, problem))?;
            let input: task_ops::regate::DecomposeRequest =
                serde_json::from_value(body).map_err(decode)?;
            audited(crate::execution::decompose_op(
                store,
                id,
                input,
                &audit.by(),
                Some(audit),
            )?)
        }
        "tree.adopt" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = parse_task_id(&raw_id).map_err(|p| audit.reject(store, "task", &raw_id, p))?;
            let req = serde_json::from_value(body).map_err(decode)?;
            audited(crate::execution::tree_adopt_op(
                store,
                id,
                req,
                env.tree_limits,
                &audit.by(),
                Some(audit),
            )?)
        }
        "execution.plan_adopt" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = parse_task_id(&raw_id).map_err(|p| audit.reject(store, "task", &raw_id, p))?;
            let spec = serde_json::from_value(body).map_err(decode)?;
            audited(crate::execution::execution_plan_adopt_op(
                store,
                id,
                spec,
                task_core::ExecutionLimits {
                    tree: env.tree_limits,
                    ..task_core::ExecutionLimits::default()
                },
                &audit.by(),
                Some(audit),
            )?)
        }
        "comment.create" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = parse_task_id(&raw_id)
                .map_err(|problem| audit.reject(store, "task", &raw_id, problem))?;
            let input = serde_json::from_value(body).map_err(decode)?;
            audited(crate::handlers::task_actions::create_comment_op(
                store,
                id,
                input,
                &audit.by(),
                Some(audit),
            )?)
        }
        "execution.phase_gate" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = parse_task_id(&raw_id)
                .map_err(|problem| audit.reject(store, "task", &raw_id, problem))?;
            let input = serde_json::from_value(body).map_err(decode)?;
            audited(crate::execution::phase_gate_op(
                store,
                id,
                input,
                &audit.by(),
                HumanEpoch::NotCounted,
                Some(audit),
            )?)
        }
        "question.answer" | "execution.plan_gate" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = parse_task_id(&raw_id)
                .map_err(|problem| audit.reject(store, "task", &raw_id, problem))?;
            if matched.action == "question.answer" {
                let input = serde_json::from_value(body).map_err(decode)?;
                audited(crate::handlers::task_actions::answer_op(
                    store, id, input, audit,
                )?)
            } else {
                let input = serde_json::from_value(body).map_err(decode)?;
                audited(crate::execution::plan_gate_op(store, id, input, audit)?)
            }
        }
        "task.update" | "task.reopen" | "task.retry" | "task.pause" | "task.resume"
        | "execution.put_plan" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = parse_task_id(&raw_id)
                .map_err(|problem| audit.reject(store, "task", &raw_id, problem))?;
            match matched.action {
                "task.update" => {
                    let input = serde_json::from_value(body).map_err(decode)?;
                    audited(crate::handlers::task_actions::patch_task_op(
                        store,
                        &env.genres,
                        &env.clusters,
                        id,
                        input,
                        &audit.by(),
                        HumanEpoch::NotCounted,
                        Some(audit),
                    )?)
                }
                "task.reopen" => {
                    let input = decode_optional(body).map_err(decode)?;
                    audited(crate::handlers::task_actions::reopen_op(
                        store,
                        id,
                        input,
                        HumanEpoch::NotCounted,
                        Some(audit),
                    )?)
                }
                "task.retry" => {
                    let input = decode_optional(body).map_err(decode)?;
                    audited(crate::handlers::task_actions::retry_op(
                        store,
                        &env.clusters,
                        id,
                        input,
                        None,
                        &audit.by(),
                        HumanEpoch::NotCounted,
                        Some(audit),
                    )?)
                }
                "execution.put_plan" => {
                    let input = serde_json::from_value(body).map_err(decode)?;
                    crate::execution::put_plan_audited(store, id, input, env.tree_limits, audit)
                }
                // task.pause・task.resume: plan の拒否は前段の `reject`、task の行・`Edited` event（`by` は
                // `cos:<thread_id>`）と監査の行は `apply` の 1 つの transaction で書く（cos-audit-same-tx）。
                action => {
                    let _: crate::lifecycle::EmptyBody = decode_optional(body).map_err(decode)?;
                    let target_id = id.to_string();
                    let (next, event) = crate::lifecycle::plan_task_pause(
                        store,
                        id,
                        action == "task.pause",
                        &audit.by(),
                        time::OffsetDateTime::now_utc(),
                    )
                    .map_err(|problem| audit.reject(store, "task", &target_id, problem))?;
                    audit.apply(store, "task", &target_id, action, |tx| {
                        let updated = SqliteStore::edit_task_tx(tx, &next, &event)?;
                        Ok(serde_json::json!({
                            "task_id": target_id,
                            "paused": updated.paused_at.is_some(),
                        }))
                    })
                }
            }
        }
        "task.integrate" | "task.pr_merge" => {
            let raw_id = matched.id.unwrap_or_default();
            let task_id = parse_task_id(&raw_id)
                .map_err(|problem| audit.reject(store, "task", &raw_id, problem))?;
            let pattern = if matched.action == "task.integrate" {
                "/api/v1/tasks/{id}/changes/{repo}/integrate"
            } else {
                "/api/v1/tasks/{id}/changes/{repo}/pr/merge"
            };
            let repo = path_param(pattern, path, "{repo}");
            let changes = crate::changes::ChangesEnv::of(&env.api);
            if matched.action == "task.integrate" {
                let input = serde_json::from_value(body).map_err(decode)?;
                audited(crate::changes::integrate_op(
                    store,
                    &changes,
                    task_id,
                    &repo,
                    input,
                    Some(audit),
                )?)
            } else {
                let crate::lifecycle::EmptyBody {} = decode_optional(body).map_err(decode)?;
                audited(crate::changes::pr_merge_op(
                    store,
                    &changes,
                    task_id,
                    &repo,
                    Some(audit),
                )?)
            }
        }
        other => Err(ApiProblem::internal(format!(
            "registered CoS operation {other} has no implementation in tasks"
        ))),
    }
}
