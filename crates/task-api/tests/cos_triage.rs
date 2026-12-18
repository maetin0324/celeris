//! ADR 2026-10-05 D3: `GET /api/v1/cos/inbox` and `POST /api/v1/cos/inbox/{i}/resolve`.
//! answer runs through the shared CoS operation layer, a stale revision is 409, explicit
//! human_required is refused on resolve and on `/cos/operations` alike, observe of a wait that needs
//! a judgment is 422, the escalation packet and its web_path are validated, and escalate claims one
//! durable outbox row. Item times come from an injected clock; nothing sleeps.
mod common;

use common::cos_ops::{cos_bearer, db, decision_answered_by, raise_decision};
use common::*;
use serde_json::{Value, json};
use task_core::chat::triage::CosTriageSource;
use task_core::chat::{ChatPostMessageRequest, ChatSendMode};
use task_core::{Event, Status, TaskKind};
use time::{Duration, OffsetDateTime};

const OPS: &str = "/api/v1/cos/operations";

/// The injected clock of the ingest side: `T0 + secs`.
fn at(secs: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_790_000_000 + secs).expect("time")
}

/// A task with one open decision; returns `(task, derived inbox item id)`.
fn decision_wait(env: &TestEnv, decision_id: &str, labels: &[&str]) -> (task_core::Task, String) {
    let mut task = new_task(TaskKind::Execute, Status::Ready);
    task.labels = labels.iter().map(|l| l.to_string()).collect();
    env.seed(&task);
    raise_decision(env, &task, decision_id);
    (task, format!("decision-{decision_id}"))
}

/// Ingest one triage item and return its row id.
fn ingest(env: &TestEnv, kind: &str, key: &str, revision: &str, secs: i64) -> String {
    let source = CosTriageSource {
        source_kind: kind.into(),
        source_key: key.into(),
        source_revision: revision.into(),
        source_event_id: None,
        operation_id: None,
        summary: format!("{kind} {key}"),
        detail: String::new(),
        policy_version: "1".into(),
        task_id: None,
    };
    env.store
        .cos_triage_ingest_batch(kind, &format!("{secs}"), &[source], at(secs))
        .expect("ingest");
    db(env)
        .query_row(
            "SELECT id FROM cos_inbox_items WHERE source_kind=?1 AND source_key=?2 AND source_revision=?3",
            [kind, key, revision],
            |r| r.get(0),
        )
        .expect("ingested row")
}

fn resolve_path(item: &str) -> String {
    format!("/api/v1/cos/inbox/{item}/resolve")
}

fn resolve_body(key: &str, revision: &str, outcome: &str, extra: Value) -> Value {
    let mut body = json!({
        "idempotency_key": key,
        "expected_revision": revision,
        "outcome": outcome,
        "reason": "既存の指示の範囲内の定型選択",
        "policy_version": "1",
    });
    if let (Some(object), Some(more)) = (body.as_object_mut(), extra.as_object()) {
        for (k, v) in more {
            object.insert(k.clone(), v.clone());
        }
    }
    // ADR 2026-10-28-cos-routine-delegated-answers D2: an answer carries its routine basis.
    if outcome == "answer" && body.get("basis").is_none() {
        body["basis"] = common::cos_ops::task_scope_basis();
    }
    body
}

/// ADR 2026-11-12-discord-person-or-operator D2: these escalations leave every option to the person.
fn packet(options: Value, recommended: Value, web_path: &str) -> Value {
    let reserved: Vec<Value> = options
        .as_array()
        .map(|xs| xs.iter().map(|o| o["key"].clone()).collect())
        .unwrap_or_default();
    common::cos_ops::for_human(json!({
        "to": "human",
        "reserved_options": reserved,
        "summary": "公開前の確認",
        "options": options,
        "recommended": recommended,
        "recommendation_reason": "公開先が未確認",
        "web_path": web_path,
    }))
}

fn item_state(env: &TestEnv, item: &str) -> String {
    db(env)
        .query_row(
            "SELECT state FROM cos_inbox_items WHERE id=?1",
            [item],
            |r| r.get(0),
        )
        .expect("item")
}

fn audit_events(env: &TestEnv, operation_id: &str) -> Vec<Value> {
    let conn = db(env);
    let mut stmt = conn
        .prepare("SELECT json FROM events ORDER BY seq")
        .expect("prepare");
    stmt.query_map([], |row| row.get::<_, String>(0))
        .expect("query")
        .map(|raw| serde_json::from_str::<Value>(&raw.expect("row")).expect("json"))
        .filter(|e| e["type"] == "cos_operation" && e["operation_id"] == operation_id)
        .collect()
}

#[tokio::test]
async fn cos_chat_triage_resolve_answer_runs_the_shared_operation() {
    let env = admin_env();
    let app = env.router();
    let (task, inbox_id) = decision_wait(&env, "dec-a", &[]);
    let item = ingest(&env, "inbox", &inbox_id, "r1", 0);
    let (thread, run, bearer) = cos_bearer(&env, "answer");
    let headers = [("authorization", bearer.as_str())];

    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&item),
            &resolve_body(
                "k-answer",
                "r1",
                "answer",
                json!({"answer": {"option": "vault", "note": "既定どおり"}}),
            ),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let out = resp.json();
    let op = &out["operation"];
    assert_eq!(op["state"], "applied", "{op}");
    assert_eq!(op["action"], "decision.answer");
    assert_eq!(op["actor"], "cos");
    assert_eq!(op["thread_id"], thread.as_str());
    assert_eq!(op["run_id"], run.as_str());
    assert!(
        op["event_id"].is_string(),
        "the chat card was written: {op}"
    );
    assert_eq!(out["item"]["state"], "answered");
    assert_eq!(out["item"]["operation_id"], op["id"]);
    assert_eq!(item_state(&env, &item), "answered");
    assert!(
        decision_answered_by(&env, &task)
            .iter()
            .all(|by| task_core::is_cos_actor(by))
    );
    assert_eq!(decision_answered_by(&env, &task).len(), 1);

    // Criterion 1: actor=cos and the reason are in the audit envelope event.
    let op_id = op["id"].as_str().expect("op id");
    let audits = audit_events(&env, op_id);
    assert_eq!(audits.len(), 1, "{audits:?}");
    let envelope = serde_json::to_string(&audits[0]).expect("json");
    assert!(envelope.contains("\"cos\""), "{envelope}");
    assert!(
        envelope.contains("既存の指示の範囲内の定型選択"),
        "{envelope}"
    );

    // A replay of the same idempotency key returns the same operation, no second answer.
    let again = send(
        &app,
        post_json_with(
            &resolve_path(&item),
            &resolve_body(
                "k-answer",
                "r1",
                "answer",
                json!({"answer": {"option": "vault", "note": "既定どおり"}}),
            ),
            &headers,
        ),
    )
    .await;
    assert_eq!(again.status.as_u16(), 200, "{}", again.text());
    assert_eq!(again.json()["operation"]["id"], op["id"]);
    assert_eq!(decision_answered_by(&env, &task).len(), 1);

    // GET /cos/inbox shows the item with its state.
    let list = send(&app, get_admin("/api/v1/cos/inbox?state=answered")).await;
    assert_eq!(list.status.as_u16(), 200, "{}", list.text());
    let items = list.json()["items"].as_array().expect("items").clone();
    assert!(items.iter().any(|i| i["id"] == item.as_str()), "{items:?}");
}

#[tokio::test]
async fn cos_chat_triage_resolve_rejects_human_credential() {
    let env = admin_env();
    let app = env.router();
    let (_task, inbox_id) = decision_wait(&env, "dec-h", &[]);
    let item = ingest(&env, "inbox", &inbox_id, "r1", 0);
    let body = resolve_body(
        "k-human",
        "r1",
        "answer",
        json!({"answer": {"option": "vault"}}),
    );
    let resp = send(&app, post_admin(&resolve_path(&item), &body)).await;
    assert_problem(&resp, 403, "cos_credential_required");
    assert_eq!(item_state(&env, &item), "pending");

    // The body cannot claim the actor either.
    let (_t, _r, bearer) = cos_bearer(&env, "claim");
    let mut claimed = body.clone();
    claimed["actor"] = json!("human");
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&item),
            &claimed,
            &[("authorization", bearer.as_str())],
        ),
    )
    .await;
    assert_problem(&resp, 422, "cos_identity_claim");
}

#[tokio::test]
async fn cos_chat_triage_resolve_conflicts_on_stale_revision() {
    let env = admin_env();
    let app = env.router();
    let (task, inbox_id) = decision_wait(&env, "dec-r", &[]);
    let item = ingest(&env, "inbox", &inbox_id, "r1", 0);
    let (_t, _r, bearer) = cos_bearer(&env, "stale");
    let headers = [("authorization", bearer.as_str())];
    let answer = json!({"answer": {"option": "vault"}});

    // Wrong expected revision.
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&item),
            &resolve_body("k-1", "r0", "answer", answer.clone()),
            &headers,
        ),
    )
    .await;
    assert_problem(&resp, 409, "cos_inbox_revision_conflict");

    // A newer revision of the same source was ingested: the old row is stale.
    let newer = ingest(&env, "inbox", &inbox_id, "r2", 10);
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&item),
            &resolve_body("k-2", "r1", "answer", answer.clone()),
            &headers,
        ),
    )
    .await;
    assert_problem(&resp, 409, "cos_inbox_revision_conflict");

    // The human answers first through the normal inbox: CoS does not overwrite it.
    let human = send(
        &app,
        post_admin(
            &format!("/api/v1/inbox/items/{inbox_id}/answer"),
            &json!({"option": "manual"}),
        ),
    )
    .await;
    assert_eq!(human.status.as_u16(), 200, "{}", human.text());
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&newer),
            &resolve_body("k-3", "r2", "answer", answer),
            &headers,
        ),
    )
    .await;
    assert_problem(&resp, 409, "cos_inbox_revision_conflict");
    assert_eq!(
        decision_answered_by(&env, &task),
        vec!["human:test".to_string()]
    );
    assert_eq!(item_state(&env, &newer), "pending");
}

#[tokio::test]
async fn cos_chat_triage_human_required_refused_on_resolve_and_operations() {
    let env = admin_env();
    let app = env.router();
    let (task, inbox_id) = decision_wait(&env, "dec-x", &["human_required"]);
    let item = ingest(&env, "inbox", &inbox_id, "r1", 0);
    let (thread, _r, bearer) = cos_bearer(&env, "human-required");
    let headers = [("authorization", bearer.as_str())];

    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&item),
            &resolve_body(
                "k-hr",
                "r1",
                "answer",
                json!({"answer": {"option": "vault"}}),
            ),
            &headers,
        ),
    )
    .await;
    assert_problem(&resp, 403, "cos_human_required");
    assert_eq!(item_state(&env, &item), "pending");

    // The same answer through the general operation layer is refused the same way.
    let resp = send(
        &app,
        post_json_with(
            OPS,
            &json!({
                "idempotency_key": "k-hr-op",
                "expected_revision": null,
                "reason": "定型",
                "policy_version": "1",
                "request": {"method": "POST", "path": "/api/v1/decisions/dec-x/answer", "body": {"option": "vault"}},
            }),
            &headers,
        ),
    )
    .await;
    assert_problem(&resp, 403, "cos_human_required");
    assert!(decision_answered_by(&env, &task).is_empty());

    // Both refusals are recorded as rejected operations with their reason.
    let conn = db(&env);
    let rejected: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cos_operations WHERE thread_id=?1 AND state='rejected' AND reason LIKE '%human_required%'",
            [&thread],
            |row| row.get(0),
        )
        .expect("count");
    assert_eq!(rejected, 2);

    // Escalating it is allowed.
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&item),
            &resolve_body(
                "k-hr-esc",
                "r1",
                "escalate",
                json!({"escalation": packet(
                    json!([{"key": "vault", "label": "vault"}, {"key": "manual", "label": "manual"}]),
                    json!("vault"),
                    &format!("/tasks/{}", task.id),
                )}),
            ),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
}

#[tokio::test]
async fn cos_chat_triage_observe_needs_no_judgment() {
    let env = admin_env();
    let app = env.router();
    let (_task, inbox_id) = decision_wait(&env, "dec-o", &[]);
    let open = ingest(&env, "inbox", &inbox_id, "r1", 0);
    let notice = ingest(&env, "notice", "notice-1", "v1", 1);
    let (_t, _r, bearer) = cos_bearer(&env, "observe");
    let headers = [("authorization", bearer.as_str())];

    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&open),
            &resolve_body("k-o1", "r1", "observe", json!({})),
            &headers,
        ),
    )
    .await;
    assert_problem(&resp, 422, "cos_observe_needs_judgment");
    assert_eq!(item_state(&env, &open), "pending");

    // observe with an escalation packet is 422.
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&notice),
            &resolve_body(
                "k-o2",
                "v1",
                "observe",
                json!({"escalation": packet(json!([{"key": "reply", "label": "web で回答"}]), json!(null), "/notifications")}),
            ),
            &headers,
        ),
    )
    .await;
    assert_problem(&resp, 422, "validation");

    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&notice),
            &resolve_body("k-o3", "v1", "observe", json!({})),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    assert_eq!(resp.json()["operation"]["action"], "inbox.observe");
    assert_eq!(item_state(&env, &notice), "observed");
    let outbox: i64 = db(&env)
        .query_row(
            "SELECT COUNT(*) FROM notifications WHERE kind IN ('cos_escalation','cos_fallback')",
            [],
            |row| row.get(0),
        )
        .expect("count");
    assert_eq!(outbox, 0, "observe sends nothing");
}

/// ADR 2026-11-10-taskstore-consumer-ports D5: the inbox mark (task-core `cos_triage_resolve_tx`)
/// and the applied audit row commit in one `cos_operation_apply` transaction, so neither stays
/// without the other. Every other resolve test either succeeds (both written) or is refused before that
/// transaction opens, so a mark moved to its own transaction or connection would still pass them;
/// here a trigger makes one of the two writes fail inside the transaction.
#[tokio::test]
async fn cos_chat_triage_mark_and_audit_commit_together() {
    let env = admin_env();
    let app = env.router();
    let notice = ingest(&env, "notice", "notice-atomic", "v1", 1);
    let (_t, _r, bearer) = cos_bearer(&env, "atomic");
    let headers = [("authorization", bearer.as_str())];
    let sql = |sql: &str| db(&env).execute_batch(sql).expect("sql");
    let operation = |key: &str| -> (String, String) {
        db(&env)
            .query_row(
                "SELECT id,state FROM cos_operations WHERE idempotency_key=?1",
                [key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("operation row")
    };
    let applied = || -> i64 {
        db(&env)
            .query_row(
                "SELECT COUNT(*) FROM cos_operations WHERE state='applied'",
                [],
                |r| r.get(0),
            )
            .expect("count")
    };
    let marked_by = || -> Option<String> {
        db(&env)
            .query_row(
                "SELECT operation_id FROM cos_inbox_items WHERE id=?1",
                [&notice],
                |r| r.get(0),
            )
            .expect("item")
    };

    // The mark fails: the audit row of the operation is not applied either.
    sql(
        "CREATE TRIGGER refuse_mark BEFORE UPDATE ON cos_inbox_items \
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    );
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&notice),
            &resolve_body("k-atomic-1", "v1", "observe", json!({})),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 500, "{}", resp.text());
    assert_eq!(operation("k-atomic-1").1, "rejected");
    assert_eq!(applied(), 0);
    assert_eq!(item_state(&env, &notice), "pending");
    assert_eq!(marked_by(), None);
    sql("DROP TRIGGER refuse_mark");

    // The applied audit row fails: the mark written before it in the transaction is rolled back.
    sql(
        "CREATE TRIGGER refuse_applied BEFORE INSERT ON cos_operations WHEN NEW.state='applied' \
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    );
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&notice),
            &resolve_body("k-atomic-2", "v1", "observe", json!({})),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 500, "{}", resp.text());
    assert_eq!(operation("k-atomic-2").1, "rejected");
    assert_eq!(applied(), 0);
    assert_eq!(item_state(&env, &notice), "pending");
    assert_eq!(marked_by(), None);
    sql("DROP TRIGGER refuse_applied");

    // Both writes allowed: the mark names the applied operation and its audit event exists.
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&notice),
            &resolve_body("k-atomic-3", "v1", "observe", json!({})),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let (op_id, state) = operation("k-atomic-3");
    assert_eq!(state, "applied");
    assert_eq!(applied(), 1);
    assert_eq!(item_state(&env, &notice), "observed");
    assert_eq!(marked_by().as_deref(), Some(op_id.as_str()));
    assert_eq!(audit_events(&env, &op_id).len(), 1);
}

#[tokio::test]
async fn cos_chat_triage_escalation_packet_is_validated() {
    let env = admin_env();
    let app = env.router();
    let (task, inbox_id) = decision_wait(&env, "dec-p", &[]);
    let item = ingest(&env, "inbox", &inbox_id, "r1", 0);
    let (_t, _r, bearer) = cos_bearer(&env, "packet");
    let headers = [("authorization", bearer.as_str())];
    let web = format!("/tasks/{}", task.id);
    let both = json!([{"key": "vault", "label": "vault"}, {"key": "manual", "label": "manual"}]);
    let cases = [
        ("missing", json!({}), "cos_escalation_invalid"),
        (
            "recommended-not-an-option",
            json!({"escalation": packet(both.clone(), json!("other"), &web)}),
            "cos_escalation_invalid",
        ),
        (
            "unknown-option",
            json!({"escalation": packet(json!([{"key": "delete", "label": "消す"}]), json!(null), &web)}),
            "cos_escalation_invalid",
        ),
        (
            "reply-on-a-choice",
            json!({"escalation": packet(json!([{"key": "reply", "label": "web で回答"}]), json!(null), &web)}),
            "cos_escalation_invalid",
        ),
        (
            "no-options",
            json!({"escalation": packet(json!([]), json!(null), &web)}),
            "cos_escalation_invalid",
        ),
        (
            "answer-and-escalation",
            json!({"answer": {"option": "vault"}, "escalation": packet(both.clone(), json!("vault"), &web)}),
            "validation",
        ),
    ];
    for (key, extra, code) in cases {
        let resp = send(
            &app,
            post_json_with(
                &resolve_path(&item),
                &resolve_body(&format!("k-{key}"), "r1", "escalate", extra),
                &headers,
            ),
        )
        .await;
        assert_problem(&resp, 422, code);
    }
    // escalation must be null for answer as well.
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&item),
            &resolve_body(
                "k-answer-esc",
                "r1",
                "answer",
                json!({"answer": {"option": "vault"}, "escalation": packet(both.clone(), json!("vault"), &web)}),
            ),
            &headers,
        ),
    )
    .await;
    assert_problem(&resp, 422, "validation");
    // Empty recommendation reason, even with recommended=null.
    let mut no_reason = packet(both, json!(null), &web);
    no_reason["recommendation_reason"] = json!(" ");
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&item),
            &resolve_body(
                "k-no-reason",
                "r1",
                "escalate",
                json!({"escalation": no_reason}),
            ),
            &headers,
        ),
    )
    .await;
    assert_problem(&resp, 422, "cos_escalation_invalid");
    assert_eq!(item_state(&env, &item), "pending");
}

#[tokio::test]
async fn cos_chat_triage_web_path_must_match_the_target() {
    let env = admin_env();
    let app = env.router();
    let (_task, inbox_id) = decision_wait(&env, "dec-w", &[]);
    let item = ingest(&env, "inbox", &inbox_id, "r1", 0);
    let (_t, _r, bearer) = cos_bearer(&env, "web-path");
    let headers = [("authorization", bearer.as_str())];
    let opts = json!([{"key": "vault", "label": "vault"}]);
    let other = new_task(TaskKind::Execute, Status::Ready);
    for (key, path) in [
        ("external", "https://evil.example/tasks/x".to_string()),
        ("scheme-relative", "//evil.example/tasks".to_string()),
        ("other-task", format!("/tasks/{}", other.id)),
        ("relative", "tasks/x".to_string()),
    ] {
        let resp = send(
            &app,
            post_json_with(
                &resolve_path(&item),
                &resolve_body(
                    &format!("k-{key}"),
                    "r1",
                    "escalate",
                    json!({"escalation": packet(opts.clone(), json!("vault"), &path)}),
                ),
                &headers,
            ),
        )
        .await;
        assert_problem(&resp, 422, "cos_escalation_invalid");
    }
    let outbox: i64 = db(&env)
        .query_row(
            "SELECT COUNT(*) FROM notifications WHERE kind='cos_escalation'",
            [],
            |row| row.get(0),
        )
        .expect("count");
    assert_eq!(outbox, 0);
}

#[tokio::test]
async fn cos_chat_triage_escalate_claims_one_outbox_row() {
    let env = admin_env();
    let app = env.router();
    let (task, inbox_id) = decision_wait(&env, "dec-e", &[]);
    let item = ingest(&env, "inbox", &inbox_id, "r1", 0);
    let (_t, _r, bearer) = cos_bearer(&env, "escalate");
    let headers = [("authorization", bearer.as_str())];
    let body = resolve_body(
        "k-esc",
        "r1",
        "escalate",
        json!({"escalation": packet(
            json!([{"key": "vault", "label": "vault を使う"}, {"key": "manual", "label": "手で入れる"}]),
            json!("vault"),
            &format!("/tasks/{}", task.id),
        )}),
    );
    let resp = send(&app, post_json_with(&resolve_path(&item), &body, &headers)).await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let out = resp.json();
    assert_eq!(out["operation"]["action"], "inbox.escalate");
    assert_eq!(out["item"]["state"], "escalated");
    let notification = out["notification_id"]
        .as_str()
        .expect("outbox id")
        .to_string();

    let conn = db(&env);
    let (kind, key, raw): (String, String, String) = conn
        .query_row(
            "SELECT kind,key,body FROM notifications WHERE kind='cos_escalation'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("one outbox row");
    assert_eq!(kind, "cos_escalation");
    assert_eq!(key, item);
    let sent: Value = serde_json::from_str(&raw).expect("outbox body");
    assert_eq!(sent["summary"], "公開前の確認");
    assert_eq!(sent["recommended"], "vault");
    assert_eq!(sent["recommendation_reason"], "公開先が未確認");
    assert_eq!(sent["web_path"], format!("/tasks/{}", task.id));
    assert_eq!(sent["options"].as_array().expect("options").len(), 2);
    let routes: (i64, String) = conn
        .query_row(
            "SELECT COUNT(*),MAX(notification_id) FROM cos_notification_routes WHERE item_id=?1",
            [&item],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("routes");
    assert_eq!(routes, (1, notification));
    // The source wait stays open for the human.
    assert!(decision_answered_by(&env, &task).is_empty());

    // Same key: same operation. New key on the escalated item: 409, still one outbox row.
    let replay = send(&app, post_json_with(&resolve_path(&item), &body, &headers)).await;
    assert_eq!(replay.status.as_u16(), 200, "{}", replay.text());
    assert_eq!(replay.json()["operation"]["id"], out["operation"]["id"]);
    let mut second = body.clone();
    second["idempotency_key"] = json!("k-esc-2");
    let again = send(
        &app,
        post_json_with(&resolve_path(&item), &second, &headers),
    )
    .await;
    assert_problem(&again, 409, "cos_inbox_revision_conflict");
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM notifications WHERE kind='cos_escalation'",
            [],
            |row| row.get(0),
        )
        .expect("count");
    assert_eq!(count, 1);
}

#[tokio::test]
async fn cos_live_fix_d3_confidence_is_recorded_in_the_operation() {
    let env = admin_env();
    let app = env.router();
    let notice = ingest(&env, "notice", "notice-d3a", "v1", 0);
    let (_t, _r, bearer) = cos_bearer(&env, "d3a");
    let headers = [("authorization", bearer.as_str())];
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&notice),
            &resolve_body("k-d3a", "v1", "observe", json!({"confidence": 0.9})),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let op = &resp.json()["operation"];
    assert_eq!(op["payload"]["confidence"], 0.9);
    assert_eq!(op["result"]["confidence"], 0.9);
    assert_eq!(op["reason"], "既存の指示の範囲内の定型選択");
}

#[tokio::test]
async fn cos_live_fix_d3_confidence_omitted_keeps_working() {
    let env = admin_env();
    let app = env.router();
    let notice = ingest(&env, "notice", "notice-d3b", "v1", 0);
    let (_t, _r, bearer) = cos_bearer(&env, "d3b");
    let headers = [("authorization", bearer.as_str())];
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&notice),
            &resolve_body("k-d3b", "v1", "observe", json!({})),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let op = &resp.json()["operation"];
    assert!(op["payload"].get("confidence").is_none());
    assert!(op["result"]["confidence"].is_null());
}

#[tokio::test]
async fn cos_live_fix_d3_confidence_out_of_range_is_422() {
    let env = admin_env();
    let app = env.router();
    let notice = ingest(&env, "notice", "notice-d3c", "v1", 0);
    let (_t, _r, bearer) = cos_bearer(&env, "d3c");
    let headers = [("authorization", bearer.as_str())];
    for (n, c) in [json!(1.5), json!(-0.1)].into_iter().enumerate() {
        let resp = send(
            &app,
            post_json_with(
                &resolve_path(&notice),
                &resolve_body(
                    &format!("k-d3c{n}"),
                    "v1",
                    "observe",
                    json!({"confidence": c}),
                ),
                &headers,
            ),
        )
        .await;
        assert_problem(&resp, 422, "validation");
    }
    assert_eq!(item_state(&env, &notice), "pending");
}

fn inbox_thread_id(env: &TestEnv) -> String {
    db(env)
        .query_row(
            "SELECT id FROM chat_threads WHERE kind='general'",
            [],
            |r| r.get(0),
        )
        .expect("inbox thread")
}

/// Posts `text` as the human into the inbox thread (queued) and returns the message id.
fn inbox_human_post(env: &TestEnv, key: &str, text: &str) -> String {
    let thread = inbox_thread_id(env);
    env.store
        .chat_message_post(
            &thread,
            &ChatPostMessageRequest {
                client_message_id: format!("message-{key}"),
                text: text.into(),
                attachment_ids: vec![],
                reply_to_id: None,
                mode: ChatSendMode::Queue,
                resume_queue: false,
                discussion_mode: None,
            },
            OffsetDateTime::now_utc(),
        )
        .expect("post")
        .response
        .message
        .id
}

/// Claims the next queued human message of the inbox thread as `run-{key}` and returns
/// `(run id, input message id, bearer)`.
fn inbox_human_run(env: &TestEnv, key: &str) -> (String, String, String) {
    let thread = inbox_thread_id(env);
    let run = format!("run-{key}");
    let claimed = env
        .store
        .chat_run_claim_next(&thread, &run, &json!({}), OffsetDateTime::now_utc())
        .expect("claim")
        .expect("run");
    let bearer = task_api::cos::issue_run_bearer(&env.store, &thread, &run, Duration::hours(1))
        .expect("issue");
    env.store
        .chat_run_record_policy(&run, "1", "test")
        .expect("policy");
    (run, claimed.input_message_id, format!("Bearer {bearer}"))
}

/// Claims the pending triage items as `run-{key}` (a system input message) and returns
/// `(run id, system message id, bearer)`.
fn inbox_triage_run(env: &TestEnv, key: &str) -> (String, String, String) {
    let run = format!("run-{key}");
    let claim = env
        .store
        .cos_triage_claim(
            &env.store
                .cos_thread_open(
                    &task_core::chat::ChatOpenThreadRequest { project_id: None },
                    OffsetDateTime::now_utc(),
                )
                .expect("general")
                .thread
                .id,
            &run,
            OffsetDateTime::now_utc(),
        )
        .expect("claim")
        .expect("triage run");
    let bearer =
        task_api::cos::issue_run_bearer(&env.store, &claim.thread_id, &run, Duration::hours(1))
            .expect("issue");
    env.store
        .chat_run_record_policy(&run, "1", "test")
        .expect("policy");
    (run, claim.message_id, format!("Bearer {bearer}"))
}

fn finish_run(env: &TestEnv, run: &str) {
    env.store
        .chat_run_finish(
            run,
            task_core::chat::ChatRunState::Completed,
            None,
            None,
            OffsetDateTime::now_utc(),
        )
        .expect("finish");
}

fn relay_body(key: &str, inbox_id: &str, instructed_by: Value) -> Value {
    json!({
        "idempotency_key": key,
        "expected_revision": null,
        "reason": "(b) にして、ただし host 1 台だけで",
        "policy_version": "1",
        "instructed_by": instructed_by,
        "request": {"method": "POST", "path": format!("/api/v1/inbox/items/{inbox_id}/answer"),
                    "body": {"option": "manual", "note": "host 1 台だけ"}},
    })
}

/// ADR 2026-10-07-cos-inbox-thread-conversation D3: a human instruction written in the inbox
/// thread is relayed through `/cos/operations` with `instructed_by`; the operation records the
/// instruction, the explicit human_required refusal is waived, and the domain path is the one a
/// human answer would take. Without `instructed_by` the same relay is refused like a direct call.
#[tokio::test]
async fn cos_chat_inbox_thread_instructed_by_relays_the_human_answer() {
    let env = admin_env();
    let app = env.router();
    let (task, inbox_id) = decision_wait(&env, "dec-h", &["human_required"]);
    let item = ingest(&env, "inbox", &inbox_id, "r1", 0);
    let human_message = inbox_human_post(&env, "relay", "(b) にして、ただし host 1 台だけで");
    let (_run, input, bearer) = inbox_human_run(&env, "relay");
    assert_eq!(input, human_message);
    let headers = [("authorization", bearer.as_str())];
    let human_seq: i64 = db(&env)
        .query_row(
            "SELECT seq FROM chat_messages WHERE id=?1",
            [&human_message],
            |r| r.get(0),
        )
        .expect("human message");
    let relay = |key: &str, instructed_by: Value| relay_body(key, &inbox_id, instructed_by);

    // Without an instruction the human_required wait is refused (same as a direct call).
    let resp = send(
        &app,
        post_json_with(OPS, &relay("k-no-instruction", Value::Null), &headers),
    )
    .await;
    assert_problem(&resp, 403, "cos_human_required");
    assert!(decision_answered_by(&env, &task).is_empty());

    // An instruction must be a message of this thread.
    let resp = send(
        &app,
        post_json_with(OPS, &relay("k-bad", json!("not-a-message")), &headers),
    )
    .await;
    assert_problem(&resp, 422, "cos_instruction_invalid");
    assert!(decision_answered_by(&env, &task).is_empty());

    // With the human's message the relay applies through the decision's own domain path.
    let resp = send(
        &app,
        post_json_with(OPS, &relay("k-relay", json!(human_message)), &headers),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let op: Value = resp.json()["operation"].clone();
    assert_eq!(op["state"], "applied");
    assert_eq!(op["action"], "decision.answer");
    assert_eq!(
        op["payload"]["instructed_by"]["message_id"],
        json!(human_message)
    );
    assert_eq!(op["payload"]["instructed_by"]["seq"], json!(human_seq));
    let reason = op["reason"].as_str().expect("reason");
    assert!(
        reason.starts_with(&format!("人の指示（seq {human_seq}）: ")),
        "{reason}"
    );
    assert_eq!(decision_answered_by(&env, &task).len(), 1);
    let audit = audit_events(&env, op["id"].as_str().expect("id"));
    assert!(
        audit.iter().any(|e| e["state"] == "applied"
            && e["actor"] == "cos"
            && e["reason"]
                .as_str()
                .is_some_and(|r| r.contains("人の指示（seq"))),
        "{audit:?}"
    );
    assert_eq!(
        item_state(&env, &item),
        "pending",
        "the triage item is not CoS's outcome"
    );

    // A closed wait is a conflict, recorded as rejected.
    let resp = send(
        &app,
        post_json_with(OPS, &relay("k-again", json!(human_message)), &headers),
    )
    .await;
    assert_problem(&resp, 409, "cos_revision_conflict");
}

/// D3 (review of attempt 1): `instructed_by` only waives human_required when it is the human
/// message the caller's own run answers. A triage run (system input) citing an earlier human
/// message or its own system message, a human run citing an earlier unrelated message, and a
/// message of another thread are all refused with 422 and recorded as rejected; the wait stays
/// unanswered.
#[tokio::test]
async fn cos_chat_inbox_thread_instructed_by_refuses_messages_the_run_does_not_answer() {
    let env = admin_env();
    let app = env.router();
    let (task, inbox_id) = decision_wait(&env, "dec-h", &["human_required"]);
    let item = ingest(&env, "inbox", &inbox_id, "r1", 0);
    let relay = |key: &str, instructed_by: Value| relay_body(key, &inbox_id, instructed_by);
    let refused = |resp: &Resp, op_key: &str| {
        assert_problem(resp, 422, "cos_instruction_invalid");
        assert!(decision_answered_by(&env, &task).is_empty(), "{op_key}");
        let rejected: i64 = db(&env)
            .query_row(
                "SELECT COUNT(*) FROM cos_operations WHERE idempotency_key=?1 AND state='rejected'",
                [op_key],
                |r| r.get(0),
            )
            .expect("count");
        assert_eq!(rejected, 1, "{op_key} is recorded as rejected");
    };

    // (a) An unrelated earlier human message ("こんにちは") answered by a finished run.
    let hello = inbox_human_post(&env, "hello", "こんにちは");
    let (hello_run, _, hello_bearer) = inbox_human_run(&env, "hello");
    finish_run(&env, &hello_run);

    // (b) A triage run cannot cite the earlier human message nor its own system input.
    let (triage_run, system_message, triage_bearer) = inbox_triage_run(&env, "triage");
    let headers = [("authorization", triage_bearer.as_str())];
    let resp = send(
        &app,
        post_json_with(OPS, &relay("k-triage-hello", json!(hello)), &headers),
    )
    .await;
    refused(&resp, "k-triage-hello");
    let resp = send(
        &app,
        post_json_with(
            OPS,
            &relay("k-triage-system", json!(system_message)),
            &headers,
        ),
    )
    .await;
    refused(&resp, "k-triage-system");
    finish_run(&env, &triage_run);
    assert_eq!(
        item_state(&env, &item),
        "running",
        "the triage item is untouched"
    );

    // (c) A later human run cannot cite the earlier unrelated message either, only its own input.
    let instruction = inbox_human_post(&env, "instruction", "(b) にして、ただし host 1 台だけで");
    let (_run, input, bearer) = inbox_human_run(&env, "instruction");
    assert_eq!(input, instruction);
    let headers = [("authorization", bearer.as_str())];
    let resp = send(
        &app,
        post_json_with(OPS, &relay("k-earlier", json!(hello)), &headers),
    )
    .await;
    refused(&resp, "k-earlier");

    // (d) A message of another thread, and a legacy thread's own input, are refused too
    // (ADR 2026-10-22-cos-fixed-threads D7: general/project CoS threads relay, legacy ones do not).
    let (other_thread, _other_run, other_bearer) = cos_bearer(&env, "other");
    db(&env)
        .execute(
            "UPDATE chat_threads SET kind='legacy' WHERE id=?1",
            [&other_thread],
        )
        .expect("legacy");
    let other_message: String = db(&env)
        .query_row(
            "SELECT id FROM chat_messages WHERE thread_id=?1 AND role='user'",
            [&other_thread],
            |r| r.get(0),
        )
        .expect("other message");
    let resp = send(
        &app,
        post_json_with(OPS, &relay("k-foreign", json!(other_message)), &headers),
    )
    .await;
    refused(&resp, "k-foreign");
    let other_headers = [("authorization", other_bearer.as_str())];
    let resp = send(
        &app,
        post_json_with(
            OPS,
            &relay("k-human-thread", json!(other_message)),
            &other_headers,
        ),
    )
    .await;
    refused(&resp, "k-human-thread");

    // The stale bearer of the finished "hello" run is refused by the credential check, not here.
    let hello_headers = [("authorization", hello_bearer.as_str())];
    let resp = send(
        &app,
        post_json_with(OPS, &relay("k-stale", json!(hello)), &hello_headers),
    )
    .await;
    assert_ne!(resp.status.as_u16(), 200, "{}", resp.text());
    assert!(decision_answered_by(&env, &task).is_empty());

    // The run's own input still relays.
    let resp = send(
        &app,
        post_json_with(OPS, &relay("k-relay", json!(instruction)), &headers),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    assert_eq!(resp.json()["operation"]["state"], "applied");
    assert_eq!(decision_answered_by(&env, &task).len(), 1);
}

#[tokio::test]
async fn cos_free_text_question_resumes_through_resolve_and_relay() {
    for relay in [false, true] {
        let env = admin_env();
        let app = env.router();
        let task = new_task(TaskKind::Execute, Status::Blocked);
        env.seed_with(
            &task,
            vec![Event::QuestionRaised {
                run_id: "worker".into(),
                text: "どの branch に入れますか?".into(),
            }],
        );
        let inbox_id = format!("question-{}", task.id);
        let item = ingest(&env, "inbox", &inbox_id, "r1", 0);
        let (_, _, bearer) = cos_bearer(&env, "free-text");
        let headers = [("authorization", bearer.as_str())];
        let path = if relay {
            OPS.to_string()
        } else {
            resolve_path(&item)
        };
        let request = |key: &str, answer: Value| {
            if relay {
                common::cos_ops::with_basis(
                    common::cos_ops::op_body(
                        key,
                        "POST",
                        &format!("/api/v1/inbox/items/{inbox_id}/answer"),
                        answer,
                    ),
                    common::cos_ops::task_scope_basis(),
                )
            } else {
                resolve_body(key, "r1", "answer", json!({"answer": answer}))
            }
        };
        for (key, answer) in [
            ("blank", json!({"note":"  "})),
            ("unknown", json!({"option":"reply","note":"main"})),
        ] {
            let resp = send(&app, post_json_with(&path, &request(key, answer), &headers)).await;
            assert!(resp.status.is_client_error(), "{}", resp.text());
            assert_eq!(
                env.store.get(task.id).unwrap().unwrap().status,
                Status::Blocked
            );
        }
        let body = request("valid", json!({"note":"既存の指示どおり main に入れる"}));
        let resp = send(&app, post_json_with(&path, &body, &headers)).await;
        assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
        assert_eq!(resp.json()["operation"]["state"], "applied");
        assert_eq!(resp.json()["operation"]["action"], "question.answer");
        assert_eq!(
            env.store.get(task.id).unwrap().unwrap().status,
            Status::Ready
        );
        if !relay {
            assert_eq!(item_state(&env, &item), "answered");
        }
        let repeat = send(&app, post_json_with(&path, &body, &headers)).await;
        assert_eq!(repeat.status.as_u16(), 200, "{}", repeat.text());
        let events = env.store.events_for(task.id).unwrap();
        assert_eq!(events.iter().filter(|(_, e)| matches!(e, Event::Answered { answer, .. } if answer == "既存の指示どおり main に入れる")).count(), 1);
    }
}

#[tokio::test]
async fn cos_choice_still_requires_an_offered_option() {
    let env = admin_env();
    let app = env.router();
    let (task, inbox_id) = decision_wait(&env, "strict-choice", &[]);
    let item = ingest(&env, "inbox", &inbox_id, "r1", 0);
    let (_, _, bearer) = cos_bearer(&env, "strict-choice");
    for (i, answer) in [
        json!({"note":"main"}),
        json!({"option":"reply","note":"main"}),
        json!({"option":"unknown"}),
    ]
    .into_iter()
    .enumerate()
    {
        let resp = send(
            &app,
            post_json_with(
                &resolve_path(&item),
                &resolve_body(
                    &format!("invalid-{i}"),
                    "r1",
                    "answer",
                    json!({"answer":answer.clone()}),
                ),
                &[("authorization", bearer.as_str())],
            ),
        )
        .await;
        assert_problem(&resp, 422, "validation");
        let relay = common::cos_ops::op_body(
            &format!("relay-invalid-{i}"),
            "POST",
            &format!("/api/v1/inbox/items/{inbox_id}/answer"),
            answer,
        );
        let resp = send(
            &app,
            post_json_with(OPS, &relay, &[("authorization", bearer.as_str())]),
        )
        .await;
        assert_problem(&resp, 400, "bad_request");
    }
    assert!(decision_answered_by(&env, &task).is_empty());
    assert_eq!(item_state(&env, &item), "pending");
}

/// ADR 2026-10-28-cos-session-policy-key D2: the resolve accepts only the policy version the daemon
/// recorded on the caller's run. A stale version (a resumed session that read an old skill) or a
/// run without a record is 422 and nothing is applied; the rejection is audited under the daemon's
/// version. The accepted operation records the daemon's version.
#[tokio::test]
async fn cos_chat_triage_resolve_policy_version_must_match_the_run() {
    let env = admin_env();
    let app = env.router();
    let notice = ingest(&env, "notice", "notice-pv", "v1", 1);
    let (_t, run, bearer) = cos_bearer(&env, "policy");
    let headers = [("authorization", bearer.as_str())];

    let mut stale = resolve_body("k-pv1", "v1", "observe", json!({}));
    stale["policy_version"] = json!("2");
    let resp = send(
        &app,
        post_json_with(&resolve_path(&notice), &stale, &headers),
    )
    .await;
    assert_problem(&resp, 422, "cos_policy_version_mismatch");
    assert!(resp.text().contains("(1)"), "{}", resp.text());
    assert_eq!(item_state(&env, &notice), "pending");
    let (state, version): (String, String) = db(&env)
        .query_row(
            "SELECT state,policy_version FROM cos_operations WHERE idempotency_key='k-pv1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("rejected row");
    assert_eq!((state.as_str(), version.as_str()), ("rejected", "1"));

    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&notice),
            &resolve_body("k-pv2", "v1", "observe", json!({})),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    assert_eq!(resp.json()["operation"]["policy_version"], "1");
    assert_eq!(item_state(&env, &notice), "observed");

    // A run the daemon recorded no version for is refused whatever it sends.
    let other = ingest(&env, "notice", "notice-pv2", "v1", 2);
    let (_t, run2, bearer2) = cos_bearer(&env, "policy-none");
    db(&env)
        .execute(
            "UPDATE chat_runs SET resolved_config_json='{}' WHERE run_id=?1",
            [&run2],
        )
        .expect("drop record");
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&other),
            &resolve_body("k-pv3", "v1", "observe", json!({})),
            &[("authorization", bearer2.as_str())],
        ),
    )
    .await;
    assert_problem(&resp, 422, "cos_policy_version_mismatch");
    assert_eq!(item_state(&env, &other), "pending");
    assert_ne!(run, run2);
}

/// 不変条件（`task-state-in-sqlite`・`events-append-only`・`cos-audit-same-tx`、ADR
/// 2026-11-19-chat-attachment-store-connection D2・§5）: `GET /api/v1/cos/inbox` は API の store の読み取りの
/// 接続（`with_read_conn`）で読み、`events` と `cos_operations` の行を増やさない。resolve の `audit.apply` が
/// mark の後に失敗した（`applied` の監査行を trigger が拒む）とき、同じ読み取りは item を `pending` のまま返し、
/// 増える行は拒否の記録（`rejected` の 1 行とその監査 event 1 件）だけで、`applied` の行と event は無い。
/// 既存の `cos_chat_triage_mark_and_audit_commit_together` は試験自身の接続で状態を読み、受信箱の API の読み取りが
/// rollback した行を見せないこと、読み取りが行を足さないことを確かめていなかった。
#[tokio::test]
async fn triage_conn_http_reads_show_committed_rows_and_append_nothing() {
    let env = admin_env();
    let app = env.router();
    let notice = ingest(&env, "notice", "notice-conn", "v1", 1);
    let (_t, _r, bearer) = cos_bearer(&env, "conn");
    let headers = [("authorization", bearer.as_str())];
    let rows = |state: Option<&str>| -> (i64, i64) {
        let conn = db(&env);
        let events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM events WHERE ?1 IS NULL \
                 OR (json_extract(json,'$.type')='cos_operation' AND json_extract(json,'$.state')=?1)",
                [state],
                |r| r.get(0),
            )
            .expect("events");
        let operations: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cos_operations WHERE ?1 IS NULL OR state=?1",
                [state],
                |r| r.get(0),
            )
            .expect("operations");
        (events, operations)
    };
    let listed = |query: &'static str| {
        let app = app.clone();
        async move {
            let resp = send(&app, get_admin(&format!("/api/v1/cos/inbox{query}"))).await;
            assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
            resp.json()["items"].as_array().expect("items").clone()
        }
    };

    // Reads: the item is listed through the store's read connection, nothing is written.
    let before = rows(None);
    let readers = env.state.store_lock_counts().reader;
    let pending = listed("?state=pending").await;
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert_eq!(pending[0]["id"], notice.as_str());
    assert_eq!(listed("").await.len(), 1);
    assert!(env.state.store_lock_counts().reader >= readers + 2);
    assert_eq!(rows(None), before, "GET /cos/inbox appended nothing");

    // The applied audit row is refused after the mark: the reads still show the committed state.
    db(&env)
        .execute_batch(
            "CREATE TRIGGER refuse_applied BEFORE INSERT ON cos_operations WHEN NEW.state='applied' \
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .expect("trigger");
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(&notice),
            &resolve_body("k-conn", "v1", "observe", json!({})),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 500, "{}", resp.text());
    let pending = listed("?state=pending").await;
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert_eq!(pending[0]["state"], "pending");
    assert!(pending[0]["operation_id"].is_null(), "{pending:?}");
    assert!(listed("?state=observed").await.is_empty());
    assert_eq!(rows(Some("applied")), (0, 0), "no applied row or event");
    assert_eq!(rows(Some("rejected")), (1, 1), "only the rejection record");
    assert_eq!(rows(None), (before.0 + 1, before.1 + 1));
}
