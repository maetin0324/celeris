//! 準備の失敗を閉じる共通操作（ADR 2026-12-12）。
use crate::{
    cos::operations::{Applied, OperationAudit},
    http_io::{ApiResult, Params, json_response, no_query, read_json},
    human_epoch::HumanEpoch,
    middleware::require_admin,
    principal::Caller,
    problem::{ApiProblem, ops_problem, store_problem},
    query::parse_task_id,
    state::ApiState,
};
use axum::{
    body::Body,
    extract::{RawQuery, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use serde::Deserialize;
use task_core::{Delivery, SqliteStore, TaskId};
use task_ops::delivery::{
    PrepareFailureClose, close_prepare_failure_via, prepare_close_prepare_failure,
    prepare_failure_conflict,
};

pub(crate) const PATTERN: &str = "/api/v1/tasks/{id}/delivery/prepare-failure/{release}/close";
pub(crate) fn routes() -> axum::Router<ApiState> {
    axum::Router::new().route(PATTERN, post(close))
}

#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    WaitRelease,
    Dismissed,
}
#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClosePrepareFailureBody {
    pub reason: CloseReason,
    #[serde(default)]
    pub note: Option<String>,
}
impl ClosePrepareFailureBody {
    fn close(self) -> PrepareFailureClose {
        match self.reason {
            CloseReason::WaitRelease => PrepareFailureClose::WaitRelease,
            CloseReason::Dismissed => PrepareFailureClose::Dismissed {
                note: self.note.unwrap_or_default(),
            },
        }
    }
}

async fn close(
    State(state): State<ApiState>,
    caller: Caller,
    headers: HeaderMap,
    Params((id, release)): Params<(String, String)>,
    RawQuery(raw): RawQuery,
    body: Body,
) -> ApiResult {
    no_query(&raw)?;
    require_admin(&state, &headers)?;
    let id = parse_task_id(&id)?;
    let input: ClosePrepareFailureBody = read_json(body, true).await?;
    let human = HumanEpoch::of(&caller);
    let by = caller.actor();
    let result = state
        .blocking(move |store| {
            close_prepare_failure_op(store, id, &release, (input, by), human, None)?.direct()
        })
        .await?;
    Ok(json_response(StatusCode::OK, &result))
}

pub(crate) fn close_prepare_failure_op(
    store: &SqliteStore,
    id: TaskId,
    release: &str,
    input: (ClosePrepareFailureBody, String),
    human: HumanEpoch,
    audit: Option<&OperationAudit>,
) -> Result<Applied<Delivery>, ApiProblem> {
    let (input, by) = input;
    let now = time::OffsetDateTime::now_utc();
    let Some(audit) = audit else {
        return close_prepare_failure_via(
            store,
            &human.writes(store),
            id,
            release,
            input.close(),
            &by,
            now,
        )
        .map(Applied::Direct)
        .map_err(|e| close_problem(store, e));
    };
    let target = id.to_string();
    let (previous, next, event) =
        prepare_close_prepare_failure(store, id, release, input.close(), &audit.by(), now)
            .map_err(|e| audit.reject(store, "task", &target, close_problem(store, e)))?;
    let operation = audit.apply_checked(
        store,
        "task",
        &target,
        "delivery.prepare_failure_close",
        |tx| {
            if !SqliteStore::delivery_save_tx(tx, Some(&previous), &next).map_err(store_problem)? {
                return Err(ApiProblem::new(
                    StatusCode::CONFLICT,
                    "prepare_failure_changed",
                    prepare_failure_conflict(id).to_string(),
                ));
            }
            SqliteStore::append_event_tx(tx, id, &event).map_err(store_problem)?;
            serde_json::to_value(&next).map_err(|e| ApiProblem::internal(e.to_string()))
        },
    )?;
    Ok(Applied::Audited(Box::new(operation)))
}

fn close_problem(store: &SqliteStore, error: task_ops::OpsError) -> ApiProblem {
    match error {
        task_ops::OpsError::Validation(detail) => ApiProblem::new(
            StatusCode::BAD_REQUEST,
            "invalid_prepare_failure_close",
            detail,
        ),
        other => ops_problem(store, other, None),
    }
}
