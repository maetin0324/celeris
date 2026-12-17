//! projects registry and shared-operation dispatch (ADR 2026-10-09 D3).

use super::super::operations::{DispatchEnv, Matched, OperationAudit};
use super::super::operations::{audited, decode_optional, decode_problem};
use crate::problem::{ApiProblem, ops_problem};
use serde_json::Value;
use task_core::chat::CosOperation;
use task_core::store::SqliteStore;

/// Registered `(method, path, action)` operations.
pub(crate) const ALLOWED: &[(&str, &str, &str)] = &[
    ("POST", "/api/v1/projects", "project.create"),
    ("PATCH", "/api/v1/projects/{id}", "project.update"),
    ("POST", "/api/v1/projects/{id}/cancel", "project.cancel"),
    ("POST", "/api/v1/projects/{id}/pause", "project.pause"),
    ("POST", "/api/v1/projects/{id}/resume", "project.resume"),
    ("POST", "/api/v1/projects/{id}/archive", "project.archive"),
    (
        "POST",
        "/api/v1/projects/{id}/unarchive",
        "project.unarchive",
    ),
    ("PUT", "/api/v1/projects/{id}/status", "project.status_put"),
    (
        "PUT",
        "/api/v1/projects/{id}/controller",
        "project.controller_put",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/controller/wake",
        "project.controller_wake",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/roadmap/proposals",
        "project.roadmap_propose",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/authority/grants/{g}/revoke",
        "authority.grant_revoke",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/authority/check",
        "authority.check",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/authority/proposals",
        "authority.grant_propose",
    ),
    ("POST", "/api/v1/objectives/decide", "objective.decide"),
    ("POST", "/api/v1/standing-rules", "standing_rule.create"),
    (
        "DELETE",
        "/api/v1/standing-rules/{id}",
        "standing_rule.delete",
    ),
    ("POST", "/api/v1/projects/{id}/docs/init", "docs.init"),
    ("PUT", "/api/v1/projects/{id}/docs/page", "docs.page_put"),
    (
        "DELETE",
        "/api/v1/projects/{id}/docs/page",
        "docs.page_delete",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/docs/maintenance",
        "docs.maintenance",
    ),
];

/// ADR D2 exclusions: `(method, path, reason code and detail)`.
pub(crate) const EXCLUDED: &[(&str, &str, &str)] = &[
    (
        "POST",
        "/api/v1/projects/{id}/roadmap/proposals/{version}/decide",
        "human_only: ADR 2026-11-04-project-controller D8・付記 A5。Roadmap の版を進める（承認・却下）のは人の API token の主体だけ。CoS は提案まで。",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/roadmap/outcomes/{oid}/status",
        "human_only: ADR 2026-11-04-project-controller 付記 A5・ADR 2026-12-06-goal-loop-controller-holder D6。Outcome の状態は人だけが記録する（Rust が evidence を確かめる。controller は記録を人に求めるだけ）。CoS の自己申告では進めない。",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/authority/grants",
        "human_only: ADR 2026-11-04-project-controller D8。許可を作るのは人だけ。CoS は人の発言を引いた提案（authority.grant_propose）まで。",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/authority/proposals/{p}/dismiss",
        "human_only: ADR 2026-11-04-project-controller A7。提案を断るのは人だけ。",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/authority/audit/{a}/outcome",
        "human_only: ADR 2026-11-04-project-controller A7。状態不明の結果を確かめて閉じるのは人だけ。",
    ),
    (
        "PATCH",
        "/api/v1/milestones/{id}",
        "removed_by_adr_0079: ADR-0079 D13/R5a で撤去済み。人にも変更できない 410 の互換入口を復活させない。",
    ),
    (
        "POST",
        "/api/v1/milestones/{id}/cancel",
        "removed_by_adr_0079: ADR-0079 D13/R5a で撤去済み。人にも変更できない 410 の互換入口を復活させない。",
    ),
    (
        "POST",
        "/api/v1/milestones/{id}/decide",
        "removed_by_adr_0079: ADR-0079 D13/R5a で撤去済み。人にも変更できない 410 の互換入口を復活させない。",
    ),
    (
        "POST",
        "/api/v1/milestones/{id}/pause",
        "removed_by_adr_0079: ADR-0079 D13/R5a で撤去済み。人にも変更できない 410 の互換入口を復活させない。",
    ),
    (
        "POST",
        "/api/v1/milestones/{id}/resume",
        "removed_by_adr_0079: ADR-0079 D13/R5a で撤去済み。人にも変更できない 410 の互換入口を復活させない。",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/milestones",
        "removed_by_adr_0079: ADR-0079 D13/R5a で撤去済み。人にも変更できない 410 の互換入口を復活させない。",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/plan",
        "removed_by_adr_0079: ADR-0079 D13/R5a で撤去済み。人にも変更できない 410 の互換入口を復活させない。",
    ),
    (
        "POST",
        "/api/v1/projects/{id}/project-plan/{version}/decide",
        "removed_by_adr_0079: ADR-0079 D13/R5a で撤去済み。人にも変更できない 410 の互換入口を復活させない。",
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
        "project.create" => {
            let input = serde_json::from_value(body).map_err(decode)?;
            audited(crate::handlers::projects::create_project_op(
                store,
                &env.api,
                input,
                Some(audit),
            )?)
        }
        "project.update" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = crate::handlers::parse_project_id(&raw_id)
                .map_err(|problem| audit.reject(store, "project", &raw_id, problem))?;
            let input = serde_json::from_value(body).map_err(decode)?;
            audited(crate::handlers::projects::cos_patch_project(
                store, id, input, audit,
            )?)
        }
        "project.status_put" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = crate::handlers::parse_project_id(&raw_id)
                .map_err(|problem| audit.reject(store, "project", &raw_id, problem))?;
            let input = serde_json::from_value(body).map_err(decode)?;
            audited(crate::handlers::projects::put_project_brief_op(
                store,
                id,
                input,
                &audit.by(),
                Some(audit),
            )?)
        }
        "project.controller_put" | "project.controller_wake" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = crate::handlers::parse_project_id(&raw_id)
                .map_err(|problem| audit.reject(store, "project", &raw_id, problem))?;
            if matched.action == "project.controller_put" {
                let input = serde_json::from_value(body).map_err(decode)?;
                crate::handlers::project_controller::cos_controller_put(store, id, input, audit)
            } else {
                let input = serde_json::from_value(body).map_err(decode)?;
                crate::handlers::project_controller::cos_controller_wake(store, id, input, audit)
            }
        }
        "project.roadmap_propose" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = crate::handlers::parse_project_id(&raw_id)
                .map_err(|problem| audit.reject(store, "project", &raw_id, problem))?;
            let input = serde_json::from_value(body).map_err(decode)?;
            crate::handlers::roadmap::cos_roadmap_propose(store, id, input, audit)
        }
        "authority.grant_revoke" | "authority.check" | "authority.grant_propose" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = crate::handlers::authority::Ledger::parse(&raw_id)
                .map_err(|problem| audit.reject(store, "project", &raw_id, problem))?;
            match matched.action {
                "authority.grant_revoke" => {
                    let grant = path.split('/').nth(7).unwrap_or_default();
                    let _: crate::handlers::authority::GrantRevoke =
                        decode_optional(body).map_err(decode)?;
                    crate::handlers::authority::cos_revoke(store, id, grant, audit)
                }
                "authority.check" => {
                    let input = serde_json::from_value(body).map_err(decode)?;
                    crate::handlers::authority::cos_check(store, id, input, audit)
                }
                _ => {
                    let input = serde_json::from_value(body).map_err(decode)?;
                    crate::handlers::authority::cos_propose(store, id, input, audit)
                }
            }
        }
        "objective.decide" => {
            let input = serde_json::from_value(body).map_err(decode)?;
            super::objectives::decide(store, input, audit)
        }
        "project.cancel" | "project.pause" | "project.resume" | "project.archive"
        | "project.unarchive" => {
            use task_ops::lifecycle::ProjectAction;
            let action = match matched.action {
                "project.cancel" => ProjectAction::Cancel,
                "project.pause" => ProjectAction::Pause,
                "project.resume" => ProjectAction::Resume,
                "project.archive" => ProjectAction::Archive,
                _ => ProjectAction::Unarchive,
            };
            let raw_id = matched.id.unwrap_or_default();
            let id = crate::handlers::parse_project_id(&raw_id)
                .map_err(|problem| audit.reject(store, "project", &raw_id, problem))?;
            let crate::lifecycle::EmptyBody {} = decode_optional(body).map_err(decode)?;
            // The audit transaction holds the change and the cascade; CoS does not bump the human epoch.
            let target_id = id.to_string();
            let trigger = Some(crate::lifecycle::project_trigger(action));
            let now = time::OffsetDateTime::now_utc();
            let change = task_ops::lifecycle::plan_project_action(store, id, action, now)
                .map_err(|e| ops_problem(store, e, trigger))
                .map_err(|problem| audit.reject(store, "project", &target_id, problem))?;
            audit.apply(store, "project", &target_id, matched.action, |tx| {
                let cancelled = task_ops::lifecycle::apply_project_change_tx(tx, id, &change)?;
                Ok(serde_json::json!({
                    "project_id": target_id,
                    "cancelled_tasks": cancelled.iter().map(ToString::to_string).collect::<Vec<_>>(),
                }))
            })
        }
        "standing_rule.create" => {
            let input = serde_json::from_value(body).map_err(decode)?;
            audited(crate::approvals::create_standing_rule_op(
                store,
                input,
                Some(audit),
            )?)
        }
        "standing_rule.delete" => {
            let crate::lifecycle::EmptyBody {} = decode_optional(body).map_err(decode)?;
            audited(crate::approvals::delete_standing_rule_op(
                store,
                &matched.id.unwrap_or_default(),
                Some(audit),
            )?)
        }
        "docs.init" | "docs.page_put" | "docs.page_delete" | "docs.maintenance" => {
            let raw_id = matched.id.unwrap_or_default();
            let id = crate::handlers::parse_project_id(&raw_id)
                .map_err(|problem| audit.reject(store, "docs", &raw_id, problem))?;
            match matched.action {
                "docs.init" => {
                    let crate::lifecycle::EmptyBody {} = decode_optional(body).map_err(decode)?;
                    audited(crate::docs::docs_init_op(
                        store,
                        &crate::docs::DocsEnv::of(&env.api),
                        id,
                        Some(audit),
                    )?)
                }
                "docs.page_put" => {
                    let input = serde_json::from_value(body).map_err(decode)?;
                    audited(crate::docs::put_page_op(
                        store,
                        &crate::docs::DocsEnv::of(&env.api),
                        id,
                        input,
                        Some(audit),
                    )?)
                }
                "docs.page_delete" => {
                    let input = serde_json::from_value(body).map_err(decode)?;
                    audited(crate::docs::delete_page_op(
                        store,
                        &crate::docs::DocsEnv::of(&env.api),
                        id,
                        input,
                        Some(audit),
                    )?)
                }
                _ => {
                    let input = serde_json::from_value(body).map_err(decode)?;
                    audited(crate::docs::maintenance_op(
                        store,
                        &crate::docs::MaintenanceEnv::of(&env.api),
                        id,
                        input,
                        Some(audit),
                    )?)
                }
            }
        }
        other => Err(ApiProblem::internal(format!(
            "registered CoS operation {other} has no implementation in projects"
        ))),
    }
}
