//! `objective.decide` (ADR 2026-12-16-objective-decision-loop D2): a CoS run records its decision on
//! one objective (integrate, adopt, hold, reject, close) with the reason and the reevaluation condition.
//!
//! The decision row (`objective_decisions`, append-only) and the `cos_operations` audit are one
//! transaction. Who decided comes from the verified credential, never from the body. Nothing here
//! reads the project controller or counts a `human_epoch`; a decision is corrected by a newer one.

use axum::extract::RawQuery;
use rusqlite::Connection;
use serde::Deserialize;
use task_core::chat::{ChatThreadKind, CosOperation};
use task_core::objective_decisions::{
    ObjectiveDecisionKind, ObjectiveEntry, ObjectiveError, ReevaluateWhen, append_tx,
};
use task_core::store::SqliteStore;
use task_core::{ProjectId, TaskId};
use time::OffsetDateTime;

use crate::chat::chat_problem;
use crate::cos::operations::{OperationAudit, unprocessable};
use crate::http_io::{ApiResult, no_query};
use crate::problem::{ApiProblem, store_problem};
use crate::state::ApiState;

/// `request.body` of `objective.decide`. A sender of `decided_by`, `run_id` or `human_epoch` is refused.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DecideBody {
    /// The project of the root the objective belongs to (the general CoS names it here).
    project_id: String,
    objective_key: String,
    kind: ObjectiveDecisionKind,
    reason: String,
    #[serde(default)]
    reevaluate_when: Option<ReevaluateWhen>,
    #[serde(default)]
    refs: Vec<String>,
    #[serde(default)]
    fingerprints: Vec<String>,
}

pub(super) fn routes() -> axum::Router<ApiState> {
    axum::Router::new().route(
        "/api/v1/objectives/decide",
        axum::routing::post(decide_direct),
    )
}

/// The record needs the audit context of `POST /api/v1/cos/operations` (a direct call of a CoS run is
/// already refused by `cos::authenticate`).
async fn decide_direct(RawQuery(raw): RawQuery) -> ApiResult {
    no_query(&raw)?;
    Err(crate::cos::cos_only(
        "objective decisions are recorded only by a CoS run through POST /api/v1/cos/operations \
         (objective.decide)",
    ))
}

fn invalid(detail: impl Into<String>) -> ApiProblem {
    unprocessable("validation", detail)
}

pub(super) fn decide(
    store: &SqliteStore,
    body: DecideBody,
    audit: &OperationAudit,
) -> Result<CosOperation, ApiProblem> {
    let project = existing_project(store, &body.project_id)
        .and_then(|project| may_decide(store, audit, project).map(|()| project))
        .map_err(|problem| audit.reject(store, "project", &body.project_id, problem))?;
    let entry = ObjectiveEntry {
        project_id: project.to_string(),
        objective_key: body.objective_key,
        kind: body.kind,
        reason: body.reason,
        reevaluate_when: body.reevaluate_when,
        refs: body.refs,
        fingerprints: body.fingerprints,
        decided_by: audit.by(),
        thread_id: Some(audit.ctx.thread_id.clone()),
        run_id: Some(audit.ctx.run_id.clone()),
    };
    audit.apply_checked(
        store,
        "project",
        &entry.project_id,
        "objective.decide",
        |tx| {
            if entry.kind == ObjectiveDecisionKind::Integrate {
                refs_stay_in_project(tx, &entry.refs, project)?;
            }
            let decision =
                append_tx(tx, &entry, OffsetDateTime::now_utc()).map_err(|e| match e {
                    ObjectiveError::Refused(refusal) => invalid(refusal.to_string()),
                    ObjectiveError::Store(e) => store_problem(e),
                })?;
            serde_json::to_value(decision).map_err(|e| ApiProblem::internal(e.to_string()))
        },
    )
}

fn existing_project(store: &SqliteStore, raw: &str) -> Result<ProjectId, ApiProblem> {
    let unknown = || invalid(format!("project_id {raw:?} is not a project"));
    let id = raw.parse().map_err(|_| unknown())?;
    match store.project_get(id).map_err(store_problem)? {
        Some(_) => Ok(id),
        None => Err(unknown()),
    }
}

/// A project CoS decides on its own project. The general CoS, and the periodic review it runs in its
/// back thread (kind `review`), decide on the project they name.
fn may_decide(
    store: &SqliteStore,
    audit: &OperationAudit,
    project: ProjectId,
) -> Result<(), ApiProblem> {
    let thread = store
        .chat_thread_get(&audit.ctx.thread_id)
        .map_err(chat_problem)?;
    let allowed = thread.is_some_and(|t| match t.kind {
        ChatThreadKind::General | ChatThreadKind::Review => true,
        ChatThreadKind::Project => t.project_id == Some(project.to_string()),
        ChatThreadKind::Legacy => false,
    });
    if allowed {
        return Ok(());
    }
    Err(ApiProblem::new(
        axum::http::StatusCode::FORBIDDEN,
        "objective_decision_forbidden",
        format!(
            "thread {} may not decide on the objectives of project {project}: a project CoS decides \
             only on its own project",
            audit.ctx.thread_id
        ),
    ))
}

/// `integrate` merges the matter into a task of the same project: a task id in `refs` may not name a
/// task of another project (that the refs name a stored task at all is checked by [`append_tx`]).
fn refs_stay_in_project(
    conn: &Connection,
    refs: &[String],
    project: ProjectId,
) -> Result<(), ApiProblem> {
    for id in refs.iter().filter_map(|r| r.parse::<TaskId>().ok()) {
        let of = SqliteStore::task_project_id_tx(conn, id).map_err(store_problem)?;
        if of != Some(project) {
            return Err(invalid(format!(
                "integrate requires refs to tasks of project {project}: {id} is not one"
            )));
        }
    }
    Ok(())
}
