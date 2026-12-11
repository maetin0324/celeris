//! ADR-0079 D7（Phase R3a）: 人への決定の要求（`docs/api/v1/api.md` の「決定の要求」）。
//!
//! - `GET /decisions?open=&root_id=` — 一覧（読み取り、通常の認証）。`open=true` は未回答だけ、`false` は
//!   回答済み・取り下げ済みだけ、省略は全件。`root_id` で 1 つの木に絞る。
//! - `GET /tasks/{id}/decisions?open=` — その task の subtree（その task か子孫が出した決定）。
//! - `POST /decisions/{id}/answer` `{option?, note?}` — 回答（**管理系**）。`option` は決定の選択肢の key。
//!   `choice` の決定だけ `option` を省いて `note` に自由記述で答えられる。404（無い id）/ 409（`open` でない・
//!   決定を出した節点が終端）/ 422（選択肢の外・daemon の決定で `option` 無し・note が長すぎる）。
//! - `POST /decisions/{id}/withdraw` `{reason?}` — 人の取り下げ（**管理系**。止めていた unit を取り下げ、
//!   `needed_before: [self]` なら節点を中止）。
//! - `POST /decisions/{id}/revise` `{option?, note?}` — 回答済みの `choice` の答えを変える（**管理系**）。
//!
//! - `GET /tasks/{id}/publish/{manifest_id}` — publish manifest の状態（ADR 2026-11-23-project-observability-publish D3。
//!   実装は `crate::publish`）。署名の決定（`publish-signoff-v<n>`）に人が `sign` で答える・改める前に、manifest を検査する
//!   （422 `publish_manifest_invalid`・409 `publish_manifest_stale`）。人でない主体は `task_ops::decision` が 403
//!   `publication_requires_human` にする（CoS の operation・MCP も同じ owner を通る）。
//!
//! ハンドラは HTTP への写像だけで、判断と効き目は `task_ops::decision`（決定的、LLM なし）。
//! `[execution.tree] enabled = false`（既定）では決定は作られないので、一覧は空、回答は 404 になる。

use axum::body::Body;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use task_ops::decision::{DecisionAnswerBody, DecisionFilter, DecisionWithdrawBody};
use time::OffsetDateTime;

use crate::cos::operations::{Applied, OperationAudit};
use crate::http_io::{ApiResult, Params, json_response, no_query, read_json};
use crate::human_epoch::HumanEpoch;
use crate::middleware::require_admin;
use crate::problem::{ApiProblem, ops_problem};
use crate::query::{QueryParams, parse_task_id};
use crate::state::ApiState;

pub(crate) fn routes() -> axum::Router<ApiState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/v1/decisions", get(list_decisions))
        .route("/api/v1/decisions/{id}/answer", post(answer))
        .route("/api/v1/decisions/{id}/withdraw", post(withdraw))
        .route("/api/v1/decisions/{id}/revise", post(revise))
        .route("/api/v1/tasks/{id}/decisions", get(task_decisions))
        .route(
            "/api/v1/tasks/{id}/publish/{manifest_id}",
            get(get_manifest),
        )
}

/// `GET /tasks/{id}/publish/{manifest_id}?version=`（`version` を省けば最新の版。ADR 2026-11-23-project-observability-publish
/// D3）。状態の導出は `crate::publish::manifest_status`。
async fn get_manifest(
    State(state): State<ApiState>,
    Params((id, manifest_id)): Params<(String, String)>,
    RawQuery(raw): RawQuery,
) -> ApiResult {
    let query = QueryParams::parse(raw.as_deref(), &["version"])?;
    let version = match query.single("version")? {
        Some(raw) => Some(raw.parse::<u32>().map_err(|_| {
            ApiProblem::bad_request("query parameter `version` must be a positive integer")
        })?),
        None => None,
    };
    let task_id = parse_task_id(&id)?;
    let env = crate::cos::operations::DispatchEnv::of(&state);
    let view = state
        .blocking(move |store| {
            crate::publish::manifest_status(
                store,
                &env.api.inner.view.workspace_roots,
                task_id,
                &manifest_id,
                version,
                &mut |project, r| reference_status(store, &env, project, r),
            )
        })
        .await?;
    Ok(json_response(StatusCode::OK, &view))
}

/// manifest の参照を戦略の文書と同じ解決の関数（`cos::strategy_gate::Reader::lookup`）で引く。
fn reference_status(
    store: &task_core::store::SqliteStore,
    env: &crate::cos::operations::DispatchEnv,
    project: &task_core::Project,
    r: &task_core::strategy::Reference,
) -> Result<task_core::strategy::RefStatus, ApiProblem> {
    crate::cos::strategy_gate::Reader::new(store, env, project.id.to_string()).lookup(project, r)
}

async fn list_decisions(State(state): State<ApiState>, RawQuery(raw): RawQuery) -> ApiResult {
    let query = QueryParams::parse(raw.as_deref(), &["open", "root_id"])?;
    let open = query.bool("open")?;
    let root_id = match query.single("root_id")? {
        Some(raw) => Some(parse_task_id(raw).map_err(|_| {
            ApiProblem::bad_request("query parameter `root_id` must be a task id (ULID)")
        })?),
        None => None,
    };
    let list = state
        .blocking(move |store| {
            task_ops::decision::list(store, &DecisionFilter { open, root_id })
                .map_err(|e| ops_problem(store, e, Some("decision_list")))
        })
        .await?;
    Ok(json_response(StatusCode::OK, &list))
}

async fn task_decisions(
    State(state): State<ApiState>,
    Params(id): Params<String>,
    RawQuery(raw): RawQuery,
) -> ApiResult {
    let query = QueryParams::parse(raw.as_deref(), &["open"])?;
    let open = query.bool("open")?;
    let task_id = parse_task_id(&id)?;
    let list = state
        .blocking(move |store| {
            task_ops::decision::for_subtree(store, task_id, open)
                .map_err(|e| ops_problem(store, e, Some("decision_list")))
        })
        .await?;
    Ok(json_response(StatusCode::OK, &list))
}

async fn answer(
    State(state): State<ApiState>,
    caller: crate::principal::Caller,
    headers: HeaderMap,
    Params(id): Params<String>,
    RawQuery(raw): RawQuery,
    body: Body,
) -> ApiResult {
    no_query(&raw)?;
    require_admin(&state, &headers)?;
    let payload: DecisionAnswerBody = read_json(body, false).await?;
    let decision_id = id.clone();
    let by = caller.actor();
    let human = HumanEpoch::of(&caller);
    let env = crate::cos::operations::DispatchEnv::of(&state);
    let outcome = state
        .blocking(move |store| {
            crate::publish::check_before_sign(
                store,
                &env.api.inner.view.workspace_roots,
                &decision_id,
                payload.option.as_deref(),
                &by,
                &mut |project, r| reference_status(store, &env, project, r),
            )?;
            answer_op(store, &decision_id, payload, &by, human, None)?.direct()
        })
        .await?;
    tracing::info!(who = "admin", op = "decision_answer", decision_id = %id, effect = outcome.effect.as_str(), resumed = outcome.resumed.len(), cancelled = outcome.cancelled.len(), "admin: decision answered");
    Ok(json_response(StatusCode::OK, &outcome))
}

/// `POST /decisions/{id}/answer` の本体。handler（`audit = None`、`by = human`）と CoS の
/// `/cos/operations`（ADR 2026-10-05 D3。`by = cos`、回答・unit 更新・監査を同じ transaction で書く）が
/// 共有する。
pub(crate) fn answer_op(
    store: &task_core::store::SqliteStore,
    decision_id: &str,
    payload: DecisionAnswerBody,
    by: &str,
    human: HumanEpoch,
    audit: Option<&OperationAudit>,
) -> Result<Applied<task_ops::decision::DecisionOutcome>, ApiProblem> {
    let now = OffsetDateTime::now_utc();
    resolve_op(
        store,
        decision_id,
        by,
        human,
        audit,
        "decision.answer",
        "decision_answer",
        |by| {
            task_ops::decision::plan_answer(
                store,
                decision_id,
                payload.option.as_deref(),
                payload.note.as_deref(),
                by,
                now,
            )
        },
        now,
    )
}

/// `POST /decisions/{id}/withdraw` の本体（ADR 2026-10-09 D3。handler と CoS が共有）。
pub(crate) fn withdraw_op(
    store: &task_core::store::SqliteStore,
    decision_id: &str,
    payload: DecisionWithdrawBody,
    by: &str,
    human: HumanEpoch,
    audit: Option<&OperationAudit>,
) -> Result<Applied<task_ops::decision::DecisionOutcome>, ApiProblem> {
    let now = OffsetDateTime::now_utc();
    resolve_op(
        store,
        decision_id,
        by,
        human,
        audit,
        "decision.withdraw",
        "decision_withdraw",
        |by| {
            task_ops::decision::plan_withdraw(
                store,
                decision_id,
                payload.reason.as_deref(),
                by,
                now,
            )
        },
        now,
    )
}

/// `POST /decisions/{id}/revise` の本体（ADR 2026-10-09 D3。handler と CoS が共有）。
pub(crate) fn revise_op(
    store: &task_core::store::SqliteStore,
    decision_id: &str,
    payload: DecisionAnswerBody,
    by: &str,
    human: HumanEpoch,
    audit: Option<&OperationAudit>,
) -> Result<Applied<task_ops::decision::DecisionOutcome>, ApiProblem> {
    let now = OffsetDateTime::now_utc();
    resolve_op(
        store,
        decision_id,
        by,
        human,
        audit,
        "decision.revise",
        "decision_revise",
        |by| {
            task_ops::decision::plan_revise(
                store,
                decision_id,
                payload.option.as_deref(),
                payload.note.as_deref(),
                by,
                now,
            )
        },
        now,
    )
}

/// 回答・取り下げ・訂正の共通の形: 計画（読むだけ）→ 書く → commit 後の後始末。監査 context があれば
/// 決定の行・unit・event と cos_operations 行・監査 event を同じ transaction で書く。戻す unit と戻り先は、どちらの経路も
/// 書き込みの transaction の中で決める（`task_ops::decision::apply_plan_tx`。ADR-0079 付記 2026-12-10 1.）。
#[allow(clippy::too_many_arguments)]
fn resolve_op(
    store: &task_core::store::SqliteStore,
    decision_id: &str,
    by: &str,
    human: HumanEpoch,
    audit: Option<&OperationAudit>,
    action: &str,
    op: &str,
    plan: impl FnOnce(&str) -> Result<task_ops::decision::AnswerPlan, task_ops::OpsError>,
    now: OffsetDateTime,
) -> Result<Applied<task_ops::decision::DecisionOutcome>, ApiProblem> {
    let Some(audit) = audit else {
        let plan = plan(by).map_err(|e| ops_problem(store, e, Some(op)))?;
        let node = plan.node_id;
        let released =
            task_ops::decision::apply_plan_also(store, &plan, |tx| human.bump_task_tx(tx, node))
                .map_err(|e| ops_problem(store, e, Some(op)))?;
        return task_ops::decision::finish_answer(store, plan, released, now)
            .map(Applied::Direct)
            .map_err(|e| ops_problem(store, e, Some(op)));
    };
    let plan = plan(by).map_err(|e| {
        audit.reject(
            store,
            "decision",
            decision_id,
            ops_problem(store, e, Some(op)),
        )
    })?;
    let mut released = None;
    let operation = audit.apply(store, "decision", decision_id, action, |tx| {
        released = task_ops::decision::apply_plan_tx(tx, &plan)?;
        if released.is_none() {
            return Err(task_core::chat::ChatError::Conflict(format!(
                "decision {decision_id} could not be {}",
                plan.verb
            )));
        }
        Ok(serde_json::json!({"decision_id": decision_id, "task_id": plan.node_id.to_string()}))
    })?;
    if operation.id == audit.ctx.operation_id
        && let Some(released) = released
        && let Err(error) = task_ops::decision::finish_answer(store, plan, released, now)
    {
        tracing::warn!(operation_id = %operation.id, %error, "cos decision follow-up failed");
    }
    Ok(Applied::Audited(Box::new(operation)))
}

async fn withdraw(
    State(state): State<ApiState>,
    caller: crate::principal::Caller,
    headers: HeaderMap,
    Params(id): Params<String>,
    RawQuery(raw): RawQuery,
    body: Body,
) -> ApiResult {
    no_query(&raw)?;
    require_admin(&state, &headers)?;
    let payload: DecisionWithdrawBody = read_json(body, true).await?;
    let decision_id = id.clone();
    let by = caller.actor();
    let human = HumanEpoch::of(&caller);
    let outcome = state
        .blocking(move |store| {
            withdraw_op(store, &decision_id, payload, &by, human, None)?.direct()
        })
        .await?;
    tracing::info!(who = "admin", op = "decision_withdraw", decision_id = %id, cancelled = outcome.cancelled.len(), "admin: decision withdrawn");
    Ok(json_response(StatusCode::OK, &outcome))
}

async fn revise(
    State(state): State<ApiState>,
    caller: crate::principal::Caller,
    headers: HeaderMap,
    Params(id): Params<String>,
    RawQuery(raw): RawQuery,
    body: Body,
) -> ApiResult {
    no_query(&raw)?;
    require_admin(&state, &headers)?;
    let payload: DecisionAnswerBody = read_json(body, false).await?;
    let decision_id = id.clone();
    let by = caller.actor();
    let human = HumanEpoch::of(&caller);
    let env = crate::cos::operations::DispatchEnv::of(&state);
    let outcome = state
        .blocking(move |store| {
            crate::publish::check_before_sign(
                store,
                &env.api.inner.view.workspace_roots,
                &decision_id,
                payload.option.as_deref(),
                &by,
                &mut |project, r| reference_status(store, &env, project, r),
            )?;
            revise_op(store, &decision_id, payload, &by, human, None)?.direct()
        })
        .await?;
    tracing::info!(who = "admin", op = "decision_revise", decision_id = %id, notified = outcome.notified_children.len(), "admin: decision revised");
    Ok(json_response(StatusCode::OK, &outcome))
}
