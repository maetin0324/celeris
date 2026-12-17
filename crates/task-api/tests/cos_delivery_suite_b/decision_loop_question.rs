//! ADR 2026-12-16-objective-decision-loop D5・付記 A12-4: a question CoS sends to the person
//! (`outcome=escalate`, `to = human`) must carry the objective, the background, why the person decides
//! now, what each option changes, the deadline and what happens without an answer; `urgency =
//! immediate` only under the A12-3 condition; a question about an objective the ledger has closed,
//! rejected or put on hold (before its reevaluation) is refused. `to = operator` stays the route only.
//! Existing tests cannot see these: before A12-4 the packet had no such fields and every one of these
//! packets was accepted (or refused as an unknown field). LLM を呼ばない（fake の CoS run の credential）。
use crate::common;
use common::cos_ops::{cos_run_bearer, db, raise_decision};
use common::*;
use serde_json::{Value, json};
use task_core::chat::triage::CosTriageSource;
use task_core::objective_decisions::{
    ObjectiveDecisionKind, ObjectiveEntry, ReevaluateWhen, append_tx,
};
use task_core::{ProjectId, Status, TaskKind};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

/// The A12-4 fields of `to = human`, in the order the API checks them.
const HUMAN_FIELDS: [&str; 7] = [
    "background",
    "on_answer",
    "objective_key",
    "decide_now_reason",
    "deadline_at",
    "on_no_answer",
    "urgency",
];

/// The fields typed as enums (`OnNoAnswer`・`Urgency`): an unknown value is a body error.
const ENUM_FIELDS: [&str; 2] = ["on_no_answer", "urgency"];

struct Fixture {
    env: TestEnv,
    app: axum::Router,
    project: ProjectId,
    bearer: String,
}

fn fixture() -> Fixture {
    let env = admin_env();
    let app = env.router();
    let project = ProjectId::new();
    let thread = project_cos_thread(&env.store, &project.to_string());
    grant_test_authority(&env.store, &project.to_string(), &GATED_CLASSES);
    let bearer = cos_run_bearer(&env, &thread.id, "question");
    Fixture {
        env,
        app,
        project,
        bearer,
    }
}

fn rfc3339(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).expect("rfc3339")
}

impl Fixture {
    /// A task of the project with one open decision `id`, ingested as a triage item: `(item, web_path)`.
    fn decision_item(&self, id: &str) -> (String, String) {
        let mut task = new_task(TaskKind::Execute, Status::Ready);
        task.project_id = Some(self.project);
        self.env.seed(&task);
        raise_decision(&self.env, &task, id);
        let key = format!("decision-{id}");
        let source = CosTriageSource {
            source_kind: "inbox".into(),
            source_key: key.clone(),
            source_revision: "r1".into(),
            source_event_id: None,
            operation_id: None,
            summary: format!("decision {id}"),
            detail: String::new(),
            policy_version: "1".into(),
            task_id: None,
        };
        self.env
            .store
            .cos_triage_ingest_batch("inbox", id, &[source], OffsetDateTime::now_utc())
            .expect("ingest");
        let item = db(&self.env)
            .query_row(
                "SELECT id FROM cos_inbox_items WHERE source_kind='inbox' AND source_key=?1",
                [&key],
                |r| r.get(0),
            )
            .expect("ingested row");
        (item, format!("/tasks/{}", task.id))
    }

    fn decide(
        &self,
        objective_key: &str,
        kind: ObjectiveDecisionKind,
        when: Option<ReevaluateWhen>,
    ) {
        let entry = ObjectiveEntry {
            project_id: self.project.to_string(),
            objective_key: objective_key.into(),
            kind,
            reason: "判断の理由".into(),
            reevaluate_when: when,
            refs: vec!["evidence:question-test".into()],
            fingerprints: vec![],
            decided_by: "cos:thread-1".into(),
            thread_id: None,
            run_id: None,
        };
        self.env
            .store
            .write_tx(|tx| append_tx(tx, &entry, OffsetDateTime::now_utc() - Duration::hours(1)))
            .expect("decision");
    }

    async fn resolve(&self, item: &str, key: &str, escalation: Value) -> Resp {
        let body = json!({
            "idempotency_key": key,
            "expected_revision": "r1",
            "outcome": "escalate",
            "reason": "人が決める件",
            "policy_version": "1",
            "escalation": escalation,
        });
        send(
            &self.app,
            post_json_with(
                &format!("/api/v1/cos/inbox/{item}/resolve"),
                &body,
                &[("authorization", self.bearer.as_str())],
            ),
        )
        .await
    }
}

/// A complete `to = human` packet: every option is the person's, every A12-4 field is present.
fn human_packet(web_path: &str) -> Value {
    json!({
        "to": "human",
        "summary": "公開前の確認",
        "background": "依頼 X の task Y が公開先の確認で止まっている",
        "on_answer": "task Y が選ばれた方法で再開する",
        "objective_key": "goal:question-test",
        "decide_now_reason": "公開先は人だけが決められ、決めないと task Y が進まない",
        "deadline_at": rfc3339(OffsetDateTime::now_utc() + Duration::days(3)),
        "on_no_answer": "hold",
        "urgency": "daily",
        "options": [
            {"key": "vault", "label": "vault", "consequence": "vault に置いて再開する"},
            {"key": "manual", "label": "manual", "consequence": "人が手で置くまで止まる"},
        ],
        "reserved_options": ["vault", "manual"],
        "recommended": "vault",
        "recommendation_reason": "既定の置き場所",
        "web_path": web_path,
    })
}

fn problem_detail(resp: &Resp) -> String {
    resp.json()["detail"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

#[tokio::test]
async fn decision_loop_question_packet_requires_every_human_field() {
    let f = fixture();
    let (item, web) = f.decision_item("d-fields");
    for (n, field) in HUMAN_FIELDS.iter().enumerate() {
        for (m, value) in [None, Some(json!(" "))].into_iter().enumerate() {
            let mut packet = human_packet(&web);
            match &value {
                None => {
                    packet.as_object_mut().expect("object").remove(*field);
                }
                Some(blank) => packet[*field] = blank.clone(),
            }
            let resp = f.resolve(&item, &format!("k-{n}-{m}"), packet).await;
            if value.is_some() && ENUM_FIELDS.contains(field) {
                // A blank is not one of the values; the body itself is refused.
                assert_problem(&resp, 422, "validation");
                continue;
            }
            assert_problem(&resp, 422, "cos_escalation_invalid");
            assert!(
                problem_detail(&resp).contains(&format!("escalation.{field}")),
                "{field}: {}",
                resp.text()
            );
        }
    }
    let mut no_consequence = human_packet(&web);
    no_consequence["options"][1]
        .as_object_mut()
        .expect("option")
        .remove("consequence");
    let resp = f.resolve(&item, "k-consequence", no_consequence).await;
    assert_problem(&resp, 422, "cos_escalation_invalid");
    assert!(
        problem_detail(&resp).contains("consequence"),
        "{}",
        resp.text()
    );
    // Refused packets leave the item to be judged again; the complete one escalates it.
    let expected = human_packet(&web);
    let resp = f.resolve(&item, "k-complete", expected.clone()).await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let id = resp.json()["notification_id"]
        .as_str()
        .expect("outbox row")
        .to_owned();
    let raw: String = db(&f.env)
        .query_row("SELECT body FROM notifications WHERE id=?1", [&id], |r| {
            r.get(0)
        })
        .expect("outbox");
    let sent: Value = serde_json::from_str(&raw).expect("json body");
    for field in HUMAN_FIELDS {
        assert_eq!(sent[field], expected[field], "{field} reaches the outbox");
    }
    assert_eq!(sent["options"][0]["consequence"], "vault に置いて再開する");
}

#[tokio::test]
async fn decision_loop_question_packet_rejects_malformed_fields() {
    let f = fixture();
    let (item, web) = f.decision_item("d-malformed");
    let past = rfc3339(OffsetDateTime::now_utc() - Duration::minutes(5));
    let cases: [(&str, Value, &str); 5] = [
        ("objective_key", json!("NFS stall"), "objective_key"),
        ("objective_key", json!("task:01ABC"), "objective_key"),
        ("deadline_at", json!("tomorrow"), "deadline_at"),
        ("deadline_at", json!(past), "deadline_at"),
        ("on_no_answer", json!("later"), "unknown variant"),
    ];
    for (n, (field, value, named)) in cases.into_iter().enumerate() {
        let mut packet = human_packet(&web);
        packet[field] = value;
        let resp = f.resolve(&item, &format!("k-bad-{n}"), packet).await;
        assert!(
            resp.status.as_u16() == 422,
            "{field}: {} {}",
            resp.status,
            resp.text()
        );
        assert!(problem_detail(&resp).contains(named), "{}", resp.text());
    }
    // on_no_answer = recommended needs a recommendation to fall back to.
    let mut packet = human_packet(&web);
    packet["on_no_answer"] = json!("recommended");
    packet["recommended"] = Value::Null;
    let resp = f.resolve(&item, "k-no-recommended", packet).await;
    assert_problem(&resp, 422, "cos_escalation_invalid");
    assert!(
        problem_detail(&resp).contains("on_no_answer"),
        "{}",
        resp.text()
    );
}

#[tokio::test]
async fn decision_loop_question_urgency_not_allowed() {
    let f = fixture();
    let (item, web) = f.decision_item("d-urgency");
    // A decision is not a listed failure; a deadline 3 days out is not imminent.
    let mut packet = human_packet(&web);
    packet["urgency"] = json!("immediate");
    let resp = f.resolve(&item, "k-far", packet).await;
    assert_problem(&resp, 422, "cos_escalation_urgency_not_allowed");
    assert!(
        problem_detail(&resp).contains("deadline_at"),
        "{}",
        resp.text()
    );
    // Within 24 hours of the deadline the same question may go out at once.
    let mut packet = human_packet(&web);
    packet["urgency"] = json!("immediate");
    packet["deadline_at"] = json!(rfc3339(OffsetDateTime::now_utc() + Duration::hours(2)));
    let resp = f.resolve(&item, "k-near", packet).await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let id = resp.json()["notification_id"]
        .as_str()
        .expect("outbox row")
        .to_owned();
    let raw: String = db(&f.env)
        .query_row("SELECT body FROM notifications WHERE id=?1", [&id], |r| {
            r.get(0)
        })
        .expect("outbox");
    let sent: Value = serde_json::from_str(&raw).expect("json body");
    assert_eq!(sent["urgency"], "immediate");
}

#[tokio::test]
async fn decision_loop_question_objective_settled() {
    let f = fixture();
    f.decide("goal:closed-one", ObjectiveDecisionKind::Close, None);
    f.decide("goal:rejected-one", ObjectiveDecisionKind::Reject, None);
    let later = OffsetDateTime::now_utc() + Duration::days(7);
    f.decide(
        "goal:held-one",
        ObjectiveDecisionKind::Hold,
        Some(ReevaluateWhen::Deadline(later)),
    );
    let earlier = OffsetDateTime::now_utc() - Duration::minutes(10);
    f.decide(
        "goal:held-due",
        ObjectiveDecisionKind::Hold,
        Some(ReevaluateWhen::Deadline(earlier)),
    );
    f.decide("goal:adopted-one", ObjectiveDecisionKind::Adopt, None);
    for (n, (key, kind)) in [
        ("goal:closed-one", "close"),
        ("goal:rejected-one", "reject"),
        ("goal:held-one", "hold"),
    ]
    .into_iter()
    .enumerate()
    {
        let (item, web) = f.decision_item(&format!("d-settled-{n}"));
        let mut packet = human_packet(&web);
        packet["objective_key"] = json!(key);
        let resp = f.resolve(&item, &format!("k-settled-{n}"), packet).await;
        assert_problem(&resp, 422, "cos_escalation_objective_settled");
        let detail = problem_detail(&resp);
        assert!(detail.contains(kind), "{key}: {detail}");
        if kind == "hold" {
            assert!(detail.contains("reevaluat"), "{detail}");
        }
    }
    // A hold whose reevaluation came, an adopted objective and an unknown key may be asked.
    for (n, key) in ["goal:held-due", "goal:adopted-one", "goal:never-decided"]
        .into_iter()
        .enumerate()
    {
        let (item, web) = f.decision_item(&format!("d-open-{n}"));
        let mut packet = human_packet(&web);
        packet["objective_key"] = json!(key);
        let resp = f.resolve(&item, &format!("k-open-{n}"), packet).await;
        assert_eq!(resp.status.as_u16(), 200, "{key}: {}", resp.text());
    }
}

#[tokio::test]
async fn decision_loop_question_operator_skips_fields() {
    let f = fixture();
    let (item, web) = f.decision_item("d-operator");
    let mut packet = human_packet(&web);
    packet["to"] = json!("operator");
    let object = packet.as_object_mut().expect("object");
    for field in HUMAN_FIELDS {
        object.remove(field);
    }
    object.remove("reserved_options");
    packet["options"] =
        json!([{"key": "vault", "label": "vault"}, {"key": "manual", "label": "manual"}]);
    let resp = f.resolve(&item, "k-operator", packet).await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let out = resp.json();
    assert!(out["notification_id"].is_null(), "{out}");
    let rows: i64 = db(&f.env)
        .query_row("SELECT COUNT(*) FROM notifications", [], |r| r.get(0))
        .expect("count");
    assert_eq!(rows, 0, "operator matters send nothing");
    let route: String = db(&f.env)
        .query_row(
            "SELECT route FROM cos_notification_routes WHERE item_id=?1",
            [&item],
            |r| r.get(0),
        )
        .expect("route");
    assert_eq!(route, "operator");
}

/// ADR 2026-12-16-objective-decision-loop 付記 A12-6: every item of `GET /api/v1/inbox/items` (the
/// successor of `GET /api/v1/inbox`) carries `route` (the `cos_notification_routes` row of its current
/// revision: `escalation` | `fallback` | `operator`, else null), `urgency` (of its outbox row) and
/// `digest_at` (the next digest time of an unsent `daily` row). The external operator's script reads
/// these to skip the items that reach the person (D5: no double forwarding). Before A12-6 the items had
/// none of these keys, so no existing test can see a matter sent both ways.
#[tokio::test]
async fn decision_loop_question_inbox_route_fields() {
    let f = fixture();
    let ids = ["d-route-daily", "d-route-now", "d-route-op", "d-route-none"];
    let mut web = Vec::new();
    for id in ids {
        let mut task = new_task(TaskKind::Execute, Status::Ready);
        task.project_id = Some(f.project);
        f.env.seed(&task);
        raise_decision(&f.env, &task, id);
        web.push(format!("/tasks/{}", task.id));
    }
    let listed = send(&f.app, get_admin("/api/v1/inbox/items")).await.json();
    // The dispatcher's intake keys an item by `(kind, id, created_at)` (`cos_chat::triage::inbox_source`).
    let revision = |key: &str| -> String {
        listed["items"]
            .as_array()
            .expect("items")
            .iter()
            .find(|i| i["id"] == key)
            .and_then(|i| i["created_at"].as_str())
            .expect("listed item")
            .to_owned()
    };
    let mut items = Vec::new();
    for id in ids {
        let key = format!("decision-{id}");
        let source = CosTriageSource {
            source_kind: "decision".into(),
            source_key: key.clone(),
            source_revision: revision(&key),
            source_event_id: None,
            operation_id: None,
            summary: format!("decision {id}"),
            detail: String::new(),
            policy_version: "1".into(),
            task_id: None,
        };
        f.env
            .store
            .cos_triage_ingest_batch("inbox", id, &[source], OffsetDateTime::now_utc())
            .expect("ingest");
        let item: String = db(&f.env)
            .query_row(
                "SELECT id FROM cos_inbox_items WHERE source_key=?1",
                [&key],
                |r| r.get(0),
            )
            .expect("ingested row");
        items.push((item, revision(&key)));
    }
    let resolve = |n: usize, escalation: Value| {
        let (item, rev) = items[n].clone();
        let app = f.app.clone();
        let bearer = f.bearer.clone();
        async move {
            let body = json!({
                "idempotency_key": format!("route-{n}"),
                "expected_revision": rev,
                "outcome": "escalate",
                "reason": "人が決める件",
                "policy_version": "1",
                "escalation": escalation,
            });
            send(
                &app,
                post_json_with(
                    &format!("/api/v1/cos/inbox/{item}/resolve"),
                    &body,
                    &[("authorization", bearer.as_str())],
                ),
            )
            .await
        }
    };
    let daily = human_packet(&web[0]);
    let mut now_packet = human_packet(&web[1]);
    now_packet["urgency"] = json!("immediate");
    now_packet["deadline_at"] = json!(rfc3339(OffsetDateTime::now_utc() + Duration::hours(2)));
    let mut operator = human_packet(&web[2]);
    operator["to"] = json!("operator");
    operator
        .as_object_mut()
        .expect("object")
        .remove("reserved_options");
    for (n, packet) in [(0, daily), (1, now_packet), (2, operator)] {
        let resp = resolve(n, packet).await;
        assert_eq!(resp.status.as_u16(), 200, "{n}: {}", resp.text());
    }
    let listed = send(&f.app, get_admin("/api/v1/inbox/items")).await.json();
    let item = |id: &str| -> Value {
        listed["items"]
            .as_array()
            .expect("items")
            .iter()
            .find(|i| i["id"] == format!("decision-{id}"))
            .cloned()
            .expect("item")
    };
    for id in ids {
        let it = item(id);
        for field in ["route", "urgency", "digest_at"] {
            assert!(it.get(field).is_some(), "{id}: {field} missing in {it}");
        }
    }
    let created: String = db(&f.env)
        .query_row(
            "SELECT n.created_at FROM notifications n JOIN cos_notification_routes r \
             ON r.notification_id=n.id WHERE r.item_id=?1",
            [&items[0].0],
            |r| r.get(0),
        )
        .expect("daily row");
    let created = OffsetDateTime::parse(&created, &Rfc3339).expect("created_at");
    let schedule: task_core::cron::CronSchedule = "0 0 * * *".parse().expect("default schedule");
    let fire = task_core::notify::next_digest_at(&schedule, created)
        .expect("next")
        .expect("fires");
    let daily = item(ids[0]);
    assert_eq!(daily["route"], "escalation", "{daily}");
    assert_eq!(daily["urgency"], "daily", "{daily}");
    assert_eq!(daily["digest_at"], rfc3339(fire), "{daily}");
    let urgent = item(ids[1]);
    assert_eq!(urgent["route"], "escalation", "{urgent}");
    assert_eq!(urgent["urgency"], "immediate", "{urgent}");
    assert!(urgent["digest_at"].is_null(), "{urgent}");
    let op = item(ids[2]);
    assert_eq!(op["route"], "operator", "{op}");
    assert!(op["urgency"].is_null(), "{op}");
    assert!(op["digest_at"].is_null(), "{op}");
    let none = item(ids[3]);
    for field in ["route", "urgency", "digest_at"] {
        assert!(none[field].is_null(), "{field}: {none}");
    }
    let operator_rows: i64 = db(&f.env)
        .query_row(
            "SELECT COUNT(*) FROM cos_notification_routes WHERE item_id=?1 AND notification_id IS NOT NULL",
            [&items[2].0],
            |r| r.get(0),
        )
        .expect("count");
    assert_eq!(operator_rows, 0, "an operator matter has no outbox row");
    // The single item endpoint carries the same fields.
    let one = send(&f.app, get_admin("/api/v1/inbox/items/decision-d-route-op"))
        .await
        .json();
    assert_eq!(one["route"], "operator", "{one}");
}
