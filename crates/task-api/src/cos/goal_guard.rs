//! ADR 2026-11-04-project-controller D5・D8（A3）: 人が与えた目的・受け入れ条件と、controller の起票を
//! CoS が独断で変えないための拒否。`/cos/operations` で `instructed_by`（人の発言の引用）が無い要求だけに当てる。
//!
//! - `project.update` で `request`（人の依頼文。正本）を変える → 422 `project_request_human_only`。
//! - `task.update` で draft でない task の `objective`・`acceptance` を変える → 422 `task_goal_human_only`。
//! - controller が `enabled` の案件に root（`parent` なし）を `task.create` で起こす → 422
//!   `project_controller_owns_launch`（続きの root は controller が起票する）。
//! - 案件の root の起票（`parent` なし、`project_id` あり）・案件の task の `task.accept`・`adopt` 由来の root
//!   （`adopted_lineage` の root）の `task.retry` は、
//!   `basis` が対象の案件の `adopt` の判断をちょうど 1 つ指し（422 `root_launch_needs_adopt`）、
//!   `task_ops::project_budget::self_improvement_within` が `Within`（422 `self_improvement_budget_exceeded`）であることを要る
//!   （ADR 2026-12-16-objective-decision-loop D4・付記 A9）。累計を数えるのは述語だけで、ここは呼ぶだけ。日ごとの予算では代えない。
//!   通った起票は判断の id を返し、`task.create` が起票と同じ transaction で `bind_adopted_root_tx` を呼ぶ（付記 A1）。
//!   採否（この 2 条件）と実行認可（[`authority_gate`] の `launch_root` の許可）は別の軸で、どちらも要る。
//!
//! - [`action_class_of`] が分類する操作（本番の変更・外部公開・不可逆な操作・API の認可・結果を確かめられない外部の効果、
//!   root の起票（`parent` の無い `task.create`）と下書きの開始（`task.accept`）の `launch_root`）を CoS が行う（A3・A7 の
//!   [`authority_gate`]）→ 人の発言の引用か、authority ledger の有効な許可が無ければ 422（`production_requires_human`・
//!   `root_launch_requires_human` など）。許可の予算は 1 回消費し、監査（suggestion・observed outcome・actual actor・
//!   human decision）を `authority_audit` に残す。分類の正本は [`action_class_of`] の 1 か所。
//! - 門の対象の案件は [`target_project`] が操作の対象から決める（ADR 2026-12-16-objective-decision-loop D4 の I13 の改め）:
//!   `task.create` は本文の `project_id`、task の操作は task の案件、案件の操作は path の id、どれも無ければ thread の案件。
//!   thread の種類（統括・案件）と controller の mode（状態行なし・`off` を含む）は読まない。対象の案件が決まらない操作
//!   （案件を持たない thread からの path に案件の無い操作）のうち、本番設定・昇格・権限の拡張・外部公開・人の決定の記録は
//!   global の台帳（[`GLOBAL_LEDGER`]）で判定する。global の台帳は定型の代答の分類しか持てないので、人の発言の引用だけが通す
//!   （WU human-table の付記）。組織の操作・外部の効果・案件の無い root の起票と、S5-1・S5-4 が CoS に許す script の操作は門の外
//!   （[`gated_without_project`]）。
//! - `standing_rule.create`（人の「今後ずっと」の決定の記録）は `human_required` に分類し、許可では通らない
//!   （人の発言の引用だけ。422 `human_decision_required`）。
//!
//! - 案件の thread の CoS の `task.create`（`instructed_by` の有無によらない。ADR 2026-12-07-goal-loop-real-llm-loop 付記 pivot-fix3 D2）:
//!   body に `parent` も `project_id` も無い → 422 `project_cos_task_needs_project`（[`project_cos_needs_project`]）、
//!   組み立てた task が matching で振り分け不能 → 422 `project_cos_task_unroutable`（[`project_cos_unroutable`]）。
//!   入口は [`project_cos_create`]、呼び出し側は `handlers::tasks::create_task_adopted_op` の CoS の検査の並び。
//!
//! 断った要求は呼び出し側が `audit.reject` で `rejected` の監査を残す。secret の書き込み（`PUT /secrets/…`）は
//! registry の EXCLUDED が、routing の段の変更は human_only が断る（試験 `project_cos_refuses_production`）。

use serde_json::Value;

use task_core::authority::{
    ActionClass, AuthorityVerdict, GLOBAL_LEDGER, GrantScope, NewAuthorityAudit, ScopeKind,
};
use task_core::chat::CosOperation;
use task_core::objective_decisions::{self, ObjectiveDecisionKind};
use task_core::project_wake::ControllerMode;
use task_core::store::SqliteStore;
use task_ops::project_budget::{SelfImprovementBudget, self_improvement_within};

use super::basis::BasisRefKind;
use super::operations::{DispatchEnv, Matched, OperationAudit, OperationBody, unprocessable};
use crate::problem::ApiProblem;

pub(crate) const PROJECT_REQUEST_HUMAN_ONLY: &str = "project_request_human_only";
pub(crate) const TASK_GOAL_HUMAN_ONLY: &str = "task_goal_human_only";
pub(crate) const PROJECT_CONTROLLER_OWNS_LAUNCH: &str = "project_controller_owns_launch";
pub(crate) const PRODUCTION_REQUIRES_HUMAN: &str = "production_requires_human";
pub(crate) const EXTERNAL_PUBLICATION_REQUIRES_HUMAN: &str = "external_publication_requires_human";
pub(crate) const IRREVERSIBLE_REQUIRES_HUMAN: &str = "irreversible_requires_human";

/// pivot-fix3 D2(i): 案件の thread の CoS が parent も project_id も無い task を起票しようとした。
pub(crate) const PROJECT_COS_TASK_NEEDS_PROJECT: &str = "project_cos_task_needs_project";
/// pivot-fix3 D2(ii): 案件の thread の CoS が起票しようとした task を組織の誰も受けられない（matching が Unroutable）。
pub(crate) const PROJECT_COS_TASK_UNROUTABLE: &str = "project_cos_task_unroutable";

pub(crate) const API_AUTHORIZATION_REQUIRES_HUMAN: &str = "api_authorization_requires_human";
pub(crate) const OPAQUE_EFFECT_REQUIRES_HUMAN: &str = "opaque_effect_requires_human";
/// `launch_root`（CoS の root の起票・下書きの開始）の拒否。取り消せる操作なので不可逆の code を使わない。
pub(crate) const ROOT_LAUNCH_REQUIRES_HUMAN: &str = "root_launch_requires_human";
/// D4（採否）: CoS の root の起票・下書きの開始・`adopt` 由来の root の retry の `basis` が、案件の `adopt` の判断を指さない。
pub(crate) const ROOT_LAUNCH_NEEDS_ADOPT: &str = "root_launch_needs_adopt";
/// D3・D4・付記 A9: 案件の自己改善の累計（費用・試行数・同時実行枠。`project_budget::self_improvement_within`）が上限の外。
pub(crate) const SELF_IMPROVEMENT_BUDGET_EXCEEDED: &str = "self_improvement_budget_exceeded";
/// `human_required`（standing rule の追加）の拒否。許可では通らず、人の発言の引用だけが通す。
pub(crate) const HUMAN_DECISION_REQUIRED: &str = "human_decision_required";

/// `/cos/operations` の操作の許可の分類（正本はこの 1 か所）。無い操作はこの門を通らない（既存の gate のまま）。
/// `body` は要求の本文で、`task.create` が root（`parent` なし）かを決める（ADR 2026-12-16-objective-decision-loop D4）。
pub(crate) fn action_class_of(action: &str, body: &Value) -> Option<ActionClass> {
    Some(match action {
        "task.create" if !present(body, "parent") => ActionClass::LaunchRoot,
        "task.accept" => ActionClass::LaunchRoot,
        "release.promote"
        | "daemon.reload"
        | "daemon.replay"
        | "script_domain.mode_set"
        | "script_generation.register"
        | "script_generation.retire"
        | "local.settings_put"
        | "cluster.settings_put" => ActionClass::Production,
        "task.pr_merge" => ActionClass::ExternalPublish,
        "repo.delete"
        | "account.delete"
        | "org.delete"
        | "skill.delete"
        | "project.cancel"
        | "docs.page_delete"
        | "cron_job.delete"
        | "standing_rule.delete" => ActionClass::Destructive,
        "account.create"
        | "account.limit_set"
        | "browser.auth_section"
        | "browser.site_policy_put"
        | "browser.site_policy_delete"
        | "browser.task_policy_put" => ActionClass::ApiAuthorization,
        "notify.test" | "browser.request_open" | "browser.control" | "browser.agent_begin" => {
            ActionClass::OpaqueExternalEffect
        }
        "standing_rule.create" => ActionClass::HumanRequired,
        _ => return None,
    })
}

/// 分類ごとの拒否の code と文。
fn class_refusal(class: ActionClass) -> (&'static str, &'static str) {
    match class {
        ActionClass::Production => (
            PRODUCTION_REQUIRES_HUMAN,
            "a project CoS does not change production on its own judgment",
        ),
        ActionClass::ExternalPublish => (
            EXTERNAL_PUBLICATION_REQUIRES_HUMAN,
            "this publishes the change outside Celeris",
        ),
        ActionClass::ApiAuthorization => (
            API_AUTHORIZATION_REQUIRES_HUMAN,
            "this changes what Celeris is authorized to do on an external API",
        ),
        ActionClass::OpaqueExternalEffect => (
            OPAQUE_EFFECT_REQUIRES_HUMAN,
            "Celeris cannot observe the outcome of this external effect",
        ),
        ActionClass::LaunchRoot => (
            ROOT_LAUNCH_REQUIRES_HUMAN,
            "a CoS does not launch a root or start a draft without the person's authority",
        ),
        ActionClass::Destructive => (
            IRREVERSIBLE_REQUIRES_HUMAN,
            "this operation cannot be undone",
        ),
        ActionClass::HumanRequired => (
            HUMAN_DECISION_REQUIRED,
            "this records the person's own standing decision; a grant does not cover it",
        ),
        // No operation is classified as a routine answer (`job_wait_extend` grants are checked by the
        // basis of the inbox answer, ADR 2026-11-11-cos-standing-context D4); keep the safe refusal.
        ActionClass::JobWaitExtend => (
            IRREVERSIBLE_REQUIRES_HUMAN,
            "a routine-answer grant does not cover this operation",
        ),
    }
}

/// 案件の thread（kind `project`）なら、その案件 id。統括 CoS の thread は `None`。
pub(crate) fn project_of_thread(
    store: &SqliteStore,
    thread_id: &str,
) -> Result<Option<String>, ApiProblem> {
    Ok(store
        .chat_thread_get(thread_id)
        .map_err(crate::chat::chat_problem)?
        .filter(|thread| thread.kind == task_core::chat::ChatThreadKind::Project)
        .and_then(|thread| thread.project_id))
}

/// 門の対象の案件（ADR 2026-12-16-objective-decision-loop D4、ADR 2026-11-04-project-controller I13 の付記）:
/// `task.create` は本文の `project_id`、task の操作（`/api/v1/tasks/{id}/…`）は task の案件、案件の操作
/// （`/api/v1/projects/{id}/…`）は path の id、どれも無ければ thread の案件。controller の mode と thread の種類は読まない。
/// 決まらなければ `None`（[`authority_gate`] は global の台帳で判定する）。
fn target_project(
    store: &SqliteStore,
    thread_id: &str,
    m: &Matched,
    path: &str,
    body: &Value,
) -> Option<String> {
    let id = m.id.as_deref();
    let of_target = if m.action == "task.create" {
        body.get("project_id")
            .and_then(Value::as_str)
            .map(str::to_owned)
    } else if path.starts_with("/api/v1/tasks/") {
        id.and_then(|id| id.parse::<task_core::TaskId>().ok())
            .and_then(|id| store.get(id).ok().flatten())
            .and_then(|task| task.project_id)
            .map(|project| project.to_string())
    } else if path.starts_with("/api/v1/projects/") {
        id.map(str::to_owned)
    } else {
        None
    };
    of_target.or_else(|| store.chat_thread_get(thread_id).ok()??.project_id)
}

/// pivot-fix3 D2 の入口: 案件の thread の CoS の `task.create`（`instructed_by` の有無によらない）なら `true`。
/// 人の起票（`audit` なし）・統括 CoS の thread・`task.create` でない起票（integrate など）は `false`。
/// 案件の thread の CoS の起票で `parent` も `project_id` も無ければ D2(i) の 422（[`project_cos_needs_project`]）。
/// 呼び出し側（`handlers::tasks::create_task_adopted_op`）は、repo だけの `repository_required` より先にこれを呼び、
/// `true` なら組み立てた task に [`project_cos_unroutable`]（D2(ii)）を当てる。
pub(crate) fn project_cos_create(
    store: &SqliteStore,
    audit: Option<&OperationAudit>,
    action: &str,
    task: &task_ops::add::NewTaskSpec,
) -> Result<bool, ApiProblem> {
    let Some(audit) = audit.filter(|_| action == "task.create") else {
        return Ok(false);
    };
    let Some(project) = project_of_thread(store, &audit.ctx.thread_id)? else {
        return Ok(false);
    };
    // D2(i): parent も project_id も無い task は案件にも案件の木にも入らない。
    if task.parent.is_none() && task.project_id.is_none() {
        return Err(project_cos_needs_project(&project));
    }
    Ok(true)
}

/// pivot-fix3 D2(i): 案件 `project` の thread の CoS が `parent` も `project_id` も無い task を起票しようとした。
/// その task は案件にも案件の木にも入らない（作成は親から project_id を継がないので、両方を書かせる）。
pub(crate) fn project_cos_needs_project(project: &str) -> ApiProblem {
    unprocessable(
        PROJECT_COS_TASK_NEEDS_PROJECT,
        format!(
            "a task created by the project CoS must belong to this project: write \
             \"parent\":\"<root of this project>\" and \"project_id\":\"{project}\", then resend \
             the operation with a new idempotency_key"
        ),
    )
}

/// pivot-fix3 D2(ii): 案件の thread の CoS が起票しようとした task（`build_task_with_roles` の結果）を、dispatcher と同じ
/// matching（`task_ops::matching::assign`）に掛ける。`Unroutable` なら 422 で、detail は matching の質問の文そのものと
/// genre を外す指示。`Assigned`・`NotApplicable` なら `None`（担当は書かない。書くのは dispatcher だけ）。
pub(crate) fn project_cos_unroutable(
    store: &SqliteStore,
    built: &task_core::Task,
) -> Result<Option<ApiProblem>, task_ops::OpsError> {
    Ok(match task_ops::matching::assign(store, built)? {
        task_ops::matching::Assignment::Unroutable { question } => Some(unprocessable(
            PROJECT_COS_TASK_UNROUTABLE,
            format!(
                "{question} The project CoS does not create a task nobody can take: resend it \
                 without \"genre\" (and without a \"role\" that implies one; a task without a genre \
                 is not matched by harness) with a new idempotency_key"
            ),
        )),
        task_ops::matching::Assignment::Assigned { .. }
        | task_ops::matching::Assignment::NotApplicable => None,
    })
}

/// 許可の門を通った操作（実行の後に結果を記録する）。
pub(crate) struct AuthorityPass {
    project: String,
    audit_id: String,
}

/// 対象の案件が決まらない操作のうち、global の台帳で判定するもの（WU human-table の付記）: D4 の人限定の区分（本番設定・昇格・
/// 権限の拡張・外部公開・人の決定の記録）。他は D4 のとおり門の外: 組織の操作（`destructive`）、結果を確かめられない外部の効果、
/// 案件の無い root の起票・accept（`check` の adopt の判断が断る）、ADR 2026-11-02-ts-control-layer-boundary 付記 S5-1・S5-4 が
/// CoS に許す script の generation の登録・退役と mode の `compare`・`rust`（`canary`・`ts` は操作の human_only が 403 で断る）。
fn gated_without_project(class: ActionClass, action: &str) -> bool {
    match class {
        ActionClass::Production => !matches!(
            action,
            "script_domain.mode_set" | "script_generation.register" | "script_generation.retire"
        ),
        ActionClass::ApiAuthorization
        | ActionClass::ExternalPublish
        | ActionClass::HumanRequired => true,
        ActionClass::Destructive
        | ActionClass::OpaqueExternalEffect
        | ActionClass::LaunchRoot
        | ActionClass::JobWaitExtend => false,
    }
}

/// A7: 分類のある操作を対象の案件の中で通してよいか。`instruction` は確かめ済みの人の発言の id。
/// 許可があれば予算を消費し、監査の行を `unknown` で書く（結果は [`settle`] が閉じる。閉じる前に落ちれば `unknown` のままで、
/// 同じ分類の次の判定は `prior_outcome_unknown` で拒否する）。
pub(crate) fn authority_gate(
    store: &SqliteStore,
    audit: &OperationAudit,
    matched: Option<&Matched>,
    path: &str,
    body: &Value,
    instruction: Option<&str>,
) -> Result<Option<AuthorityPass>, ApiProblem> {
    let Some(m) = matched else {
        return Ok(None);
    };
    let Some(class) = action_class_of(m.action, body) else {
        return Ok(None);
    };
    // 対象の案件が決まらなければ、D4 の人限定の区分だけを global の台帳（定型の代答の分類しか持てない）で判定する
    // （[`gated_without_project`]。WU human-table の付記）。
    let project = match target_project(store, &audit.ctx.thread_id, m, path, body) {
        Some(project) => project,
        None if gated_without_project(class, m.action) => GLOBAL_LEDGER.to_owned(),
        None => return Ok(None),
    };
    // task の操作は task の範囲、それ以外は案件の範囲（他の案件の task は範囲不明で拒否される）。
    let scope = match m.id.as_deref() {
        Some(task) if path.starts_with("/api/v1/tasks/") => GrantScope {
            kind: ScopeKind::Task,
            reference: task.to_owned(),
        },
        _ => GrantScope {
            kind: ScopeKind::Project,
            reference: project.clone(),
        },
    };
    let now = time::OffsetDateTime::now_utc();
    let row = NewAuthorityAudit {
        project_id: project.clone(),
        action_class: class.as_str().to_owned(),
        scope,
        verdict: AuthorityVerdict::denied("pending"),
        suggestion: serde_json::json!({
            "by": audit.by(),
            "action": m.action,
            "path": path,
            "reason": audit.ctx.reason,
        }),
        actual_actor: audit.by(),
        human_decision_ref: None,
        decision_id: None,
        dedupe_key: format!("cos:{}:{}", audit.ctx.thread_id, audit.idempotency_key),
        outcome_state: "unknown",
        observed_outcome: None,
    };
    if let Some(message) = instruction {
        // 人が決めた（既存の `instructed_by` の確かめは済んでいる）。予算は消費しない。
        let mut row = row;
        row.verdict.allow = true;
        row.verdict.reason = "human_instruction".into();
        row.human_decision_ref = Some(format!("human_message:{message}"));
        let audit_id = store
            .authority_audit_record(&row, now)
            .map_err(crate::problem::store_problem)?;
        return Ok(Some(AuthorityPass { project, audit_id }));
    }
    let (verdict, audit_id) = store
        .authority_use(&row, now)
        .map_err(crate::problem::store_problem)?;
    if verdict.allow {
        return Ok(Some(AuthorityPass { project, audit_id }));
    }
    let (code, detail) = class_refusal(class);
    Err(unprocessable(
        code,
        format!(
            "{detail}; authority ledger: {} ({}). Relay the person's message (instructed_by), or \
             propose a grant citing it (authority.grant_propose)",
            verdict.reason,
            class.as_str()
        ),
    ))
}

/// After an operation: settle the authority pass (A7) and audit the use of a standing grant the
/// routine basis cites (ADR 2026-11-11-cos-standing-context D4).
pub(crate) fn settle_after(
    store: &SqliteStore,
    audit: &OperationAudit,
    pass: &Option<AuthorityPass>,
    routine: &Option<super::basis::DelegatedBasis>,
    wait: &Option<super::inbox::OperationWait>,
    result: &Result<CosOperation, ApiProblem>,
) {
    if let Some(pass) = pass {
        settle(store, audit, pass, result);
    }
    if let (Ok(op), Some(routine), Some(wait)) = (result, routine, wait) {
        super::basis::grant_used(store, routine, &wait.target, audit, op);
    }
}

/// 実行の結果を監査に記録する。`pending` のまま（外部の効果の結果が不明）なら `unknown` を残す（fail closed）。
pub(crate) fn settle(
    store: &SqliteStore,
    audit: &OperationAudit,
    pass: &AuthorityPass,
    result: &Result<CosOperation, ApiProblem>,
) {
    let now = time::OffsetDateTime::now_utc();
    let state = match result {
        Ok(op) => op.state.clone(),
        Err(_) => store
            .cos_operation_find(&audit.ctx.thread_id, &audit.idempotency_key)
            .ok()
            .flatten()
            .map_or_else(|| "rejected".to_owned(), |op| op.state),
    };
    let observed = match result {
        Ok(op) => {
            serde_json::json!({"operation_id": op.id, "state": op.state, "result": op.result})
        }
        Err(problem) => serde_json::json!({"state": state, "error": problem.code()}),
    };
    let settled = match state.as_str() {
        "applied" => Some("applied"),
        "rejected" => Some("failed"),
        _ => None,
    };
    if let Some(settled) = settled {
        // 書けなければ `unknown` のまま（次の判定が拒否する）。
        let _ =
            store.authority_outcome_settle(&pass.project, &pass.audit_id, settled, &observed, now);
    }
}

fn present(body: &Value, field: &str) -> bool {
    body.get(field).is_some_and(|v| !v.is_null())
}

/// 断る理由があれば problem を返す。CoS の root の起票が案件の `adopt` の判断を指して通るときは、その判断の id を返す
/// （起票と同じ transaction で結ぶ。ADR 2026-12-16-objective-decision-loop 付記 A1）。
pub(crate) fn check(
    store: &SqliteStore,
    env: &DispatchEnv,
    matched: Option<&Matched>,
    req: &OperationBody,
) -> Result<Option<String>, ApiProblem> {
    let Some(m) = matched else {
        return Ok(None);
    };
    let body = &req.request.body;
    let basis = req.basis.as_ref();
    match m.action {
        "project.update" if present(body, "request") => Err(unprocessable(
            PROJECT_REQUEST_HUMAN_ONLY,
            "the project request is the person's own text; CoS may change it only when relaying \
             the person's message (instructed_by)",
        )),
        "task.update" if present(body, "objective") || present(body, "acceptance") => {
            match target_task(store, m) {
                Some(task) if task.status != task_core::Status::Draft => Err(unprocessable(
                    TASK_GOAL_HUMAN_ONLY,
                    "the objective and acceptance of a task that is not a draft are the giver's; \
                     CoS may change them only when relaying the person's message (instructed_by)",
                )),
                _ => Ok(None),
            }
        }
        "task.create" if !present(body, "parent") => {
            let project = body.get("project_id").and_then(Value::as_str);
            let enabled = project
                .and_then(|p| store.project_controller_state(p).ok().flatten())
                .is_some_and(|state| state.mode == ControllerMode::Enabled);
            if enabled {
                return Err(unprocessable(
                    PROJECT_CONTROLLER_OWNS_LAUNCH,
                    "the project controller is enabled for this project and launches its next \
                     root; record the reasoning in the brief with project.status_put or relay the \
                     person's message (instructed_by)",
                ));
            }
            match project {
                Some(project) => launch_adopted(store, env, project, basis).map(Some),
                None => Ok(None),
            }
        }
        "task.accept" => match target_task(store, m).and_then(|task| task.project_id) {
            Some(project) => launch_adopted(store, env, &project.to_string(), basis).map(|_| None),
            None => Ok(None),
        },
        // 付記 A9: `adopt` 由来の root を替える retry も同じ 2 条件。集合の外の task の retry はこの門の外。
        "task.retry" => {
            let Some(task) = target_task(store, m) else {
                return Ok(None);
            };
            let Some(project) = task.project_id.map(|p| p.to_string()) else {
                return Ok(None);
            };
            let adopted = task_core::org::is_root_task(&task)
                && task_ops::objective_ledger::adopted_lineage_contains(store, &project, task.id)
                    .map_err(crate::problem::store_problem)?;
            if !adopted {
                return Ok(None);
            }
            launch_adopted(store, env, &project, basis).map(|_| None)
        }
        _ => Ok(None),
    }
}

/// path の id の task（無い・読めなければ `None`）。
fn target_task(store: &SqliteStore, m: &Matched) -> Option<task_core::Task> {
    let id: task_core::TaskId = m.id.as_deref()?.parse().ok()?;
    store.get(id).ok()?
}

/// D4 の採否の 2 条件: (1) `basis` が案件 `project` の `adopt` の判断をちょうど 1 つ指す（判断の記録を読むだけ）、
/// (2) `project_budget::self_improvement_within` が `Within`（累計を数えるのは述語だけ。ここでは数えない）。
/// 通れば判断の id を返す。案件を持たない root（本文に `project_id` の無い起票・案件の無い task の accept）はどの案件の
/// 累計にも入らないので、この 2 条件の外（[`authority_gate`] の許可の門だけ。記録の未解決事項）。
fn launch_adopted(
    store: &SqliteStore,
    env: &DispatchEnv,
    project: &str,
    basis: Option<&super::basis::DelegatedBasis>,
) -> Result<String, ApiProblem> {
    let needs = |why: String| {
        unprocessable(
            ROOT_LAUNCH_NEEDS_ADOPT,
            format!(
                "{why}; a CoS root launch cites the project's adopt decision (objective.decide) in \
                 basis.refs with kind decision, or relays the person's message (instructed_by)"
            ),
        )
    };
    let cited: Vec<&str> = basis
        .iter()
        .flat_map(|b| &b.refs)
        .filter(|r| r.kind == BasisRefKind::Decision)
        .map(|r| r.id.trim())
        .collect();
    if cited.is_empty() {
        return Err(needs("basis cites no decision".into()));
    }
    let decisions = objective_decisions::list_for_project(store, project)
        .map_err(crate::problem::store_problem)?;
    let adopts: Vec<&str> = decisions
        .iter()
        .filter(|d| d.entry.kind == ObjectiveDecisionKind::Adopt && cited.contains(&d.id.as_str()))
        .map(|d| d.id.as_str())
        .collect();
    let [decision] = adopts.as_slice() else {
        return Err(needs(format!(
            "basis must cite exactly one adopt decision of project {project} (cited {cited:?}, adopt {adopts:?})"
        )));
    };
    let limits = &env.api.project_controller.budget;
    let now = time::OffsetDateTime::now_utc();
    match self_improvement_within(store, limits, project, now, &env.budget_rates)
        .map_err(crate::problem::store_problem)?
    {
        SelfImprovementBudget::Within => Ok((*decision).to_owned()),
        SelfImprovementBudget::Exceeded(cap) => {
            let cap = serde_json::to_value(cap)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_else(|| format!("{cap:?}"));
            Err(unprocessable(
                SELF_IMPROVEMENT_BUDGET_EXCEEDED,
                format!(
                    "the cumulative self-improvement budget of project {project} is exceeded \
                     ({cap}); changing or retrying the root does not reset it. Ask the person \
                     (instructed_by) or record hold/close with objective.decide"
                ),
            ))
        }
    }
}
