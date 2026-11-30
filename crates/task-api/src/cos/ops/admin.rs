//! admin registry and shared-operation dispatch (ADR 2026-10-09 D3).

use super::super::operations::{DispatchEnv, Matched, OperationAudit};
use super::super::operations::{
    audited, decode_optional, decode_problem, path_param, unprocessable,
};
use crate::account_write;
use crate::org_write::{self, OrgWritten};
use crate::problem::ApiProblem;
use crate::skills::{self, OrgSkillMountBody, plan_skill_mount};
use serde_json::Value;
use task_core::chat::CosOperation;
use task_core::store::SqliteStore;

/// Registered `(method, path, action)` operations.
pub(crate) const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "PUT",
        "/api/v1/llm/models/{source}/{model_id}/override",
        "model_override.put",
    ),
    (
        "DELETE",
        "/api/v1/llm/models/{source}/{model_id}/override",
        "model_override.delete",
    ),
    ("POST", "/api/v1/org", "org.create"),
    ("PATCH", "/api/v1/org/{id}", "org.update"),
    ("DELETE", "/api/v1/org/{id}", "org.delete"),
    (
        "PATCH",
        "/api/v1/org/{id}/browser-settings",
        "org.browser_settings",
    ),
    ("POST", "/api/v1/org/{id}/skills", "org.skill_mount"),
    (
        "DELETE",
        "/api/v1/org/{id}/skills/{skill}",
        "org.skill_unmount",
    ),
    ("PUT", "/api/v1/skills/{name}", "skill.put"),
    ("DELETE", "/api/v1/skills/{name}", "skill.delete"),
    ("POST", "/api/v1/projects/{id}/repos", "repo.create"),
    ("PATCH", "/api/v1/repos/{id}", "repo.update"),
    ("DELETE", "/api/v1/repos/{id}", "repo.delete"),
    // ADR 2026-10-14-local-machine-settings D4: 先に一致させる（`{id}` の行より前）。
    (
        "PUT",
        "/api/v1/clusters/local/settings",
        "local.settings_put",
    ),
    (
        "PUT",
        "/api/v1/clusters/{id}/settings",
        "cluster.settings_put",
    ),
    (
        "POST",
        "/api/v1/llm/sources/{source_id}/accounts",
        "account.create",
    ),
    (
        "DELETE",
        "/api/v1/llm/sources/{source_id}/accounts/{account_id}",
        "account.delete",
    ),
    (
        "POST",
        "/api/v1/llm/sources/{source_id}/accounts/{account_id}/check",
        "account.check",
    ),
    (
        "PATCH",
        "/api/v1/llm/sources/{source_id}/accounts/{account_id}",
        "account.limit_set",
    ),
    (
        "POST",
        "/api/v1/llm/models/discover",
        "model_catalog.discover",
    ),
    ("POST", "/api/v1/notify/test", "notify.test"),
    ("POST", "/api/v1/reload", "daemon.reload"),
    ("POST", "/api/v1/replay", "daemon.replay"),
    (
        "POST",
        "/api/v1/releases/{sha12}/promote",
        "release.promote",
    ),
    ("POST", "/api/v1/cron-jobs", "cron_job.create"),
    ("PATCH", "/api/v1/cron-jobs/{id}", "cron_job.update"),
    ("DELETE", "/api/v1/cron-jobs/{id}", "cron_job.delete"),
    ("POST", "/api/v1/cron-jobs/{id}/pause", "cron_job.pause"),
    ("POST", "/api/v1/cron-jobs/{id}/resume", "cron_job.resume"),
    ("POST", "/api/v1/cron-jobs/{id}/run", "cron_job.run"),
    // ADR 2026-11-02-ts-control-layer-boundary (d)・付記 S2-5・S5-4: rust→compare と戻し（canary・ts→compare、→rust）は
    // CoS に許可する。`to_mode = canary`・`ts` は TS の command を apply させる変更なので人の主体だけが行える。CoS の
    // 操作では effect の前に 403 `script_mode_requires_human`（human_only）で拒み、rejected として記録する。
    (
        "PUT",
        "/api/v1/script/domains/{domain}/mode",
        "script_domain.mode_set",
    ),
    // 付記 S5-1: generation の登録と退役は挙動を変えない（mode の行が指さない限り使われない）ので CoS に許可する。
    (
        "POST",
        "/api/v1/script/generations",
        "script_generation.register",
    ),
    (
        "POST",
        "/api/v1/script/generations/{id}/retire",
        "script_generation.retire",
    ),
];

/// ADR D2 exclusions: `(method, path, reason code and detail)`.
pub(crate) const EXCLUDED: &[(&str, &str, &str)] = &[
    (
        "POST",
        "/api/v1/script/behavior-changes",
        "human_only: ADR 2026-11-03-ts-intended-behavior-change D4。TS の方針改善の仕様の承認は人の API token の主体だけ。",
    ),
    (
        "POST",
        "/api/v1/script/behavior-changes/{spec_sha256}/revoke",
        "script_api_only: ADR 2026-11-03-ts-intended-behavior-change D4。承認の取り消しは API で人・外部 operator が行う（CoS の操作には足さない）。",
    ),
    (
        "POST",
        "/api/v1/script/domains/{domain}/exhaustive-runs",
        "script_api_only: ADR 2026-11-04-lane-rules-exhaustive-evidence D7。網羅は昇格の前提（件数）を 1000 から 100 に下げ、結果によって rust への戻しと generation の invalid を起こす。人と外部 operator が API で起こし、CoS の操作には足さない。",
    ),
    (
        "POST",
        "/api/v1/script/guard/clear",
        "human_only: ADR 2026-11-02-ts-control-layer-boundary 付記 S5-4。script-guard の全体の停止を解くのは人の API token の主体だけ。",
    ),
    (
        "POST",
        "/api/v1/terminals",
        "human_only: ADR 2026-10-27-web-terminal D3。端末は web に login し step-up した人だけが開く（主体 human:web 以外は 403）。",
    ),
    (
        "POST",
        "/api/v1/terminals/{id}/close",
        "human_only: ADR 2026-10-27-web-terminal D3。端末は web に login し step-up した人だけが開く（主体 human:web 以外は 403）。",
    ),
    (
        "PATCH",
        "/api/v1/config/fields",
        "human_only: ADR 2026-10-22-dynamic-config D5。config.toml の欄の変更（書き戻しと稼働中の差し替え）は人が設定画面で行う。",
    ),
    (
        "POST",
        "/api/v1/routing/stages",
        "human_only: ADR 2026-10-11-llm-source-model-routing-evaluation D3。enforce へ進めるのは人の承認だけ（戻すのは daemon）。",
    ),
    (
        "DELETE",
        "/api/v1/llm/sources/{source_id}/accounts/{account_id}/login",
        "secret_operations: 人の決定 secrets=exclude。秘密値を扱う系列を全て除外（取消・削除も含む）。",
    ),
    (
        "POST",
        "/api/v1/llm/sources/{source_id}/accounts/{account_id}/login",
        "secret_operations: 人の決定 secrets=exclude。秘密値を扱う系列を全て除外（取消・削除も含む）。",
    ),
    (
        "POST",
        "/api/v1/llm/sources/{source_id}/accounts/{account_id}/login/code",
        "secret_operations: 人の決定 secrets=exclude。秘密値を扱う系列を全て除外（取消・削除も含む）。",
    ),
    (
        "DELETE",
        "/api/v1/clusters/{id}/connect",
        "secret_operations: 人の決定 secrets=exclude。秘密値を扱う系列を全て除外（取消・削除も含む）。",
    ),
    (
        "POST",
        "/api/v1/clusters/{id}/connect",
        "secret_operations: 人の決定 secrets=exclude。秘密値を扱う系列を全て除外（取消・削除も含む）。",
    ),
    (
        "POST",
        "/api/v1/clusters/{id}/connect/code",
        "secret_operations: 人の決定 secrets=exclude。秘密値を扱う系列を全て除外（取消・削除も含む）。",
    ),
    (
        "POST",
        "/api/v1/clusters/{id}/connect/host-key",
        "secret_operations: 人の決定 secrets=exclude。秘密値を扱う系列を全て除外（取消・削除も含む）。",
    ),
    (
        "DELETE",
        "/api/v1/secrets/{id}",
        "secret_operations: 人の決定 secrets=exclude。秘密値を扱う系列を全て除外（取消・削除も含む）。",
    ),
    (
        "PUT",
        "/api/v1/secrets/{id}",
        "secret_operations: 人の決定 secrets=exclude。秘密値を扱う系列を全て除外（取消・削除も含む）。",
    ),
];

const SKILL: &str = "/api/v1/skills/{name}";
const UNMOUNT: &str = "/api/v1/org/{id}/skills/{skill}";
const PROMOTE: &str = "/api/v1/releases/{sha12}/promote";
const OVERRIDE: &str = "/api/v1/llm/models/{source}/{model_id}/override";
const SCRIPT_MODE: &str = "/api/v1/script/domains/{domain}/mode";
const SCRIPT_RETIRE: &str = "/api/v1/script/generations/{id}/retire";

/// The CoS form of a route whose domain request has no body: `null` or `{}` only.
fn require_empty_body(
    store: &SqliteStore,
    audit: &OperationAudit,
    kind: &str,
    path: &str,
    body: &Value,
) -> Result<(), ApiProblem> {
    if body.is_null() || *body == serde_json::json!({}) {
        return Ok(());
    }
    Err(audit.reject(
        store,
        kind,
        path,
        unprocessable("validation", "request.body must be empty"),
    ))
}

/// Run an async route effect from the blocking dispatch thread (`spawn_blocking` keeps the
/// runtime context, and the request task drives the runtime while it waits).
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Handle::current().block_on(future)
}

/// Run a C operation whose effect is a route's [`crate::problem::Effect`].
fn external<T: serde::Serialize>(
    store: &SqliteStore,
    audit: &OperationAudit,
    target: (&str, &str),
    action: &str,
    effect: impl FnOnce() -> crate::problem::Effect<T>,
) -> Result<CosOperation, ApiProblem> {
    audit.external(
        store,
        target.0,
        target.1,
        action,
        time::OffsetDateTime::now_utc(),
        || crate::cos::operations::effect_value(effect()),
    )
}

/// A body the route reads as optional JSON: `null` is `{}`.
fn decode_null(body: Value) -> Value {
    if body.is_null() {
        serde_json::json!({})
    } else {
        body
    }
}

/// ADR 2026-11-14-repo-auto-integrate D6: 既定ブランチへの自動 merge の許可は人の管理操作で、
/// CoS は書けない。欄があれば値によらず 422（理由は操作の記録に残る）。それ以外は本文を `T` に読む。
fn decode_repo_body<T: serde::de::DeserializeOwned>(body: Value) -> Result<T, ApiProblem> {
    if body.get("auto_integrate").is_some() {
        return Err(unprocessable(
            "validation",
            "request.body.auto_integrate: CoS cannot change a repo's auto_integrate; a human sets it with PATCH /api/v1/repos/{id}",
        ));
    }
    serde_json::from_value(body)
        .map_err(|e| unprocessable("validation", format!("request.body: {e}")))
}

fn empty_body(body: &Value) -> Result<(), ApiProblem> {
    if body.is_null() || *body == serde_json::json!({}) {
        Ok(())
    } else {
        Err(unprocessable("validation", "request.body must be empty"))
    }
}

/// CoS `skill.put`・`skill.delete`. The KB write is a git commit: the plan's refusal is audited as
/// rejected, and the effect runs once as an external effect (C, as `knowledge.page_put`).
fn skill_write(
    store: &SqliteStore,
    env: &DispatchEnv,
    audit: &OperationAudit,
    action: &str,
    path: &str,
    body: Value,
) -> Result<CosOperation, ApiProblem> {
    let name = path_param(SKILL, path, "{name}");
    let reject = |p| audit.reject(store, "skill", &name, p);
    let root = env.kb_root.clone().map_err(reject)?;
    if action == "skill.put" {
        let input =
            serde_json::from_value(body).map_err(|e| decode_problem(store, audit, path, e))?;
        skills::plan_skill_put(&root).map_err(reject)?;
        external(store, audit, ("skill", &name), action, || {
            skills::skill_put_effect(&root, &name, input, "cos")
        })
    } else {
        require_empty_body(store, audit, "skill", path, &body)?;
        skills::plan_skill_delete(store, &root, &name).map_err(reject)?;
        external(store, audit, ("skill", &name), action, || {
            skills::skill_delete_effect(&root, &name)
                .map(|deleted| deleted.map(|()| serde_json::json!({"name": name, "deleted": true})))
        })
    }
}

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
        "model_override.put" => {
            let input = decode_optional(body).map_err(decode)?;
            audited(crate::model_catalog::put_override_op(
                store,
                &path_param(OVERRIDE, path, "{source}"),
                &path_param(OVERRIDE, path, "{model_id}"),
                input,
                Some(audit),
            )?)
        }
        "model_override.delete" => {
            require_empty_body(store, audit, "model_override", path, &body)?;
            audited(crate::model_catalog::delete_override_op(
                store,
                &path_param(OVERRIDE, path, "{source}"),
                &path_param(OVERRIDE, path, "{model_id}"),
                Some(audit),
            )?)
        }
        "org.create"
        | "org.update"
        | "org.delete"
        | "org.browser_settings"
        | "org.skill_mount"
        | "org.skill_unmount" => {
            let id = matched.id.clone().unwrap_or_default();
            let planned = match matched.action {
                "org.create" => serde_json::from_value(body)
                    .map_err(|e| unprocessable("validation", format!("request.body: {e}")))
                    .and_then(|input| org_write::plan_create(store, &env.genres, input)),
                "org.update" => org_write::plan_patch(store, &env.genres, &id, decode_null(body)),
                "org.browser_settings" => {
                    org_write::plan_browser_settings(store, &env.genres, &id, decode_null(body))
                }
                "org.skill_mount" => serde_json::from_value::<OrgSkillMountBody>(body)
                    .map_err(|e| unprocessable("validation", format!("request.body: {e}")))
                    .and_then(|input| plan_skill_mount(store, &id, &input.skill, true)),
                "org.skill_unmount" => empty_body(&body).and_then(|()| {
                    plan_skill_mount(store, &id, &path_param(UNMOUNT, path, "{skill}"), false)
                }),
                _ => empty_body(&body).and_then(|()| org_write::plan_delete(store, &id)),
            };
            let write = planned.map_err(|p| audit.reject(store, "org", &id, p))?;
            audit.apply_checked(store, "org", write.target_id(), matched.action, |tx| {
                match org_write::apply(tx, &write, "cos")? {
                    OrgWritten::Node(n) => {
                        serde_json::to_value(n).map_err(|e| ApiProblem::internal(e.to_string()))
                    }
                    OrgWritten::Deleted { id, existed: true } => {
                        Ok(serde_json::json!({"id": id, "deleted": true}))
                    }
                    OrgWritten::Deleted { id, .. } => Err(ApiProblem::org_node_not_found(&id)),
                }
            })
        }
        "skill.put" | "skill.delete" => skill_write(store, env, audit, matched.action, path, body),
        "repo.create" => {
            let id = matched.id.unwrap_or_default();
            let repo = decode_repo_body(body)
                .and_then(|input| crate::repos::plan_create(&env.api, &id, input))
                .map_err(|p| audit.reject(store, "repo", &id, p))?;
            audited(crate::repos::create_repo_op(store, repo, Some(audit))?)
        }
        "repo.update" => {
            let id = matched.id.unwrap_or_default();
            let next = decode_repo_body::<crate::types::RepoPatchBody>(body)
                .and_then(|input| {
                    let repo_id = crate::repos::repo_id_of(&id)?;
                    let location = crate::repos::check_patch(&env.api, &input)?;
                    crate::repos::plan_patch(store, repo_id, input, location)
                })
                .map_err(|p| audit.reject(store, "repo", &id, p))?;
            audited(crate::repos::patch_repo_op(store, next, Some(audit))?)
        }
        "repo.delete" => {
            let id = matched.id.unwrap_or_default();
            let repo_id = empty_body(&body)
                .and_then(|()| crate::repos::repo_id_of(&id))
                .map_err(|p| audit.reject(store, "repo", &id, p))?;
            audited(crate::repos::delete_repo_op(store, repo_id, Some(audit))?)
        }
        "local.settings_put" => {
            let input = serde_json::from_value(body).map_err(decode)?;
            audited(crate::handlers::clusters::put_local_settings_op(
                &env.api,
                store,
                input,
                Some(audit),
            )?)
        }
        "cluster.settings_put" => {
            let id = matched.id.unwrap_or_default();
            let input = serde_json::from_value(body).map_err(decode)?;
            audited(crate::handlers::clusters::put_cluster_settings_op(
                store,
                &env.clusters,
                &id,
                input,
                Some(audit),
            )?)
        }
        "account.create" => {
            let accounts = env.api.account_env();
            let input: crate::types::AccountCreateBody =
                serde_json::from_value(body).map_err(decode)?;
            let id = input.id.clone();
            let source = path_param(
                "/api/v1/llm/sources/{source_id}/accounts",
                path,
                "{source_id}",
            );
            let adapter = account_write::pool_adapter(&source).ok_or_else(|| {
                audit.reject(
                    store,
                    "account",
                    &id,
                    ApiProblem::bad_request("source does not have a managed account pool"),
                )
            })?;
            // ADR 2026-10-08 account-concurrency-limits §(d): a re-created account must not inherit
            // an old stored limit. The clear goes through the daemon (or the store), so it runs after
            // the audit transaction, and only when this request created the directory.
            let created = std::cell::Cell::new(None::<String>);
            let op = audited(crate::cos::operations::file_op(
                store,
                Some(audit),
                "account",
                &id,
                matched.action,
                || {
                    let view = account_write::create_account_op(&accounts, adapter, &input)?;
                    created.set(Some(adapter.as_str().to_string()));
                    Ok(view)
                },
            )?)?;
            if let Some(adapter) = created.take().filter(|_| op.state == "applied") {
                block_on(account_write::clear_stale_limit(&accounts, &adapter, &id));
            }
            Ok(op)
        }
        "account.limit_set" => {
            let accounts = env.api.account_env();
            let source = path_param(
                "/api/v1/llm/sources/{source_id}/accounts/{account_id}",
                path,
                "{source_id}",
            );
            let account = path_param(
                "/api/v1/llm/sources/{source_id}/accounts/{account_id}",
                path,
                "{account_id}",
            );
            let adapter =
                account_write::limit_adapter(&accounts, &source, &account).map_err(|missing| {
                    let problem = ApiProblem::account_not_found(missing);
                    audit.reject(store, "account", missing, problem)
                })?;
            external(store, audit, ("account", &account), matched.action, || {
                crate::middleware::require_active(&env.api).map_or_else(
                    |problem| Ok(Err(problem)),
                    |()| {
                        block_on(account_write::set_account_limit_effect(
                            &accounts, adapter, &account, body,
                        ))
                    },
                )
            })
        }
        "account.delete" | "account.check" => {
            let accounts = env.api.account_env();
            let template = "/api/v1/llm/sources/{source_id}/accounts/{account_id}";
            let source = path_param(template, path, "{source_id}");
            let id = path_param(template, path, "{account_id}");
            let adapter = account_write::resolve_pool_account(
                &accounts,
                &source,
                &id,
                if matched.action == "account.delete" {
                    "deleted"
                } else {
                    "checked"
                },
            )
            .map_err(|p| audit.reject(store, "account", &id, p))?;
            let active = || crate::middleware::require_active(&env.api);
            if matched.action == "account.delete" {
                external(store, audit, ("account", &id), matched.action, || {
                    active().map_or_else(
                        |problem| Ok(Err(problem)),
                        |()| {
                            block_on(account_write::delete_account_effect(&accounts, adapter, &id))
                                .map(|r| r.map(|()| serde_json::json!({"id": id, "adapter": adapter.as_str(), "removed": true})))
                        },
                    )
                })
            } else {
                external(store, audit, ("account", &id), matched.action, || {
                    active().map_or_else(
                        |problem| Ok(Err(problem)),
                        |()| block_on(account_write::check_account_effect(&accounts, adapter, &id)),
                    )
                })
            }
        }
        "model_catalog.discover" => {
            let input: crate::model_catalog::DiscoverBody =
                decode_optional(body).map_err(decode)?;
            let target = input.source.clone().unwrap_or_else(|| "all".into());
            external(
                store,
                audit,
                ("model_catalog", &target),
                matched.action,
                || block_on(crate::model_catalog::discover_effect(&env.api, input)),
            )
        }
        "notify.test" => {
            require_empty_body(store, audit, "notify", path, &body)?;
            external(store, audit, ("notify", "discord"), matched.action, || {
                block_on(crate::notify::test_effect(&env.api))
            })
        }
        "daemon.reload" => {
            require_empty_body(store, audit, "daemon", path, &body)?;
            external(store, audit, ("daemon", "reload"), matched.action, || {
                block_on(crate::handlers::reload::reload_effect(&env.api))
            })
        }
        "daemon.replay" => {
            require_empty_body(store, audit, "daemon", path, &body)?;
            external(store, audit, ("daemon", "replay"), matched.action, || {
                crate::handlers::system::replay_effect(&env.api, store)
            })
        }
        "release.promote" => {
            let sha12 = path_param(PROMOTE, path, "{sha12}");
            require_empty_body(store, audit, "release", path, &body)?;
            let Some(source) = env.api.inner.releases.clone() else {
                return Err(audit.reject(
                    store,
                    "release",
                    &sha12,
                    ApiProblem::release_not_promotable(
                        "the [selfdeploy] section is not configured in config.toml",
                    ),
                ));
            };
            let thread_kind = store
                .chat_thread_get(&audit.ctx.thread_id)
                .ok()
                .flatten()
                .map(|thread| thread.kind);
            let actor = crate::releases::cos_deployment_actor(&audit.ctx.thread_id, thread_kind)
                .map_err(|reason| {
                    audit.reject(
                        store,
                        "release",
                        &sha12,
                        ApiProblem::release_not_promotable(reason),
                    )
                })?;
            external(store, audit, ("release", &sha12), matched.action, || {
                crate::releases::promote_effect(
                    source.as_ref(),
                    &sha12,
                    &crate::releases::DeploymentContext {
                        actor,
                        reason: audit.ctx.reason.clone(),
                        policy_ref: audit.ctx.policy_version.clone(),
                        task_refs: vec![],
                        decision_refs: vec![format!("cos_operation:{}", audit.ctx.operation_id)],
                    },
                )
            })
        }
        "cron_job.create" => {
            let input = serde_json::from_value(body).map_err(decode)?;
            audited(crate::cron_jobs::create_job_op(
                store,
                &env.roles,
                &env.genres,
                input,
                Some(audit),
            )?)
        }
        "cron_job.update" => {
            let input = decode_optional(body).map_err(decode)?;
            audited(crate::cron_jobs::update_job_op(
                store,
                &env.roles,
                &env.genres,
                &matched.id.unwrap_or_default(),
                input,
                Some(audit),
            )?)
        }
        "cron_job.delete" | "cron_job.pause" | "cron_job.resume" | "cron_job.run" => {
            require_empty_body(store, audit, "cron_job", path, &body)?;
            let key = matched.id.unwrap_or_default();
            match matched.action {
                "cron_job.delete" => {
                    audited(crate::cron_jobs::delete_job_op(store, &key, Some(audit))?)
                }
                "cron_job.pause" => {
                    audited(crate::cron_jobs::pause_job_op(store, &key, Some(audit))?)
                }
                "cron_job.resume" => {
                    audited(crate::cron_jobs::resume_job_op(store, &key, Some(audit))?)
                }
                _ => audited(crate::cron_jobs::run_job_op(
                    store,
                    &env.roles,
                    &env.genres,
                    &key,
                    Some(audit),
                    time::OffsetDateTime::now_utc(),
                )?),
            }
        }
        "script_domain.mode_set" => {
            let domain = path_param(SCRIPT_MODE, path, "{domain}");
            let input: crate::script_domains::ScriptDomainModeBody =
                serde_json::from_value(body).map_err(decode)?;
            if matches!(
                input.mode,
                task_core::script_compare::ScriptMode::Canary
                    | task_core::script_compare::ScriptMode::Ts
            ) {
                return Err(audit.reject(
                    store,
                    "script_domain",
                    &domain,
                    ApiProblem::new(
                        axum::http::StatusCode::FORBIDDEN,
                        crate::script_domains::SCRIPT_MODE_REQUIRES_HUMAN,
                        format!(
                            "human_only: ADR 2026-11-02-ts-control-layer-boundary 付記 S5-4。mode `{}` への切り替えは \
                             人の API token の主体だけが行う（CoS は compare・rust への切り替えと戻しだけ）",
                            input.mode.as_str()
                        ),
                    ),
                ));
            }
            let actor = audit.by();
            crate::cos::operations::external_store(
                store,
                audit,
                ("script_domain", &domain),
                matched.action,
                || {
                    crate::script_domains::set_mode_effect(
                        store,
                        &domain,
                        input,
                        &actor,
                        &audit.ctx.reason,
                    )
                },
            )
        }
        "script_generation.register" => {
            let input: crate::script_generations::ScriptGenerationRegisterBody =
                serde_json::from_value(body).map_err(decode)?;
            let control = env.api.script_generations.clone();
            crate::cos::operations::external_store(
                store,
                audit,
                ("script_generation", &input.bundle_sha256),
                matched.action,
                || {
                    crate::script_generations::register_effect(
                        store,
                        control.as_deref(),
                        &input.bundle_sha256,
                    )
                },
            )
        }
        "script_generation.retire" => {
            let id = path_param(SCRIPT_RETIRE, path, "{id}");
            let input: crate::script_generations::ScriptGenerationRetireBody =
                serde_json::from_value(decode_null(body)).map_err(decode)?;
            let control = env.api.script_generations.clone();
            let actor = audit.by();
            crate::cos::operations::external_store(
                store,
                audit,
                ("script_generation", &id),
                matched.action,
                || {
                    crate::script_generations::retire_effect(
                        store,
                        control.as_deref(),
                        &id,
                        input,
                        &actor,
                        &audit.ctx.reason,
                    )
                },
            )
        }
        other => Err(ApiProblem::internal(format!(
            "registered CoS operation {other} has no implementation in admin"
        ))),
    }
}
