//! ADR 2026-10-05 D6「導入順と受け入れ条件」の通し試験（API 側）: 一次対応 A（人不要の代答）、
//! B（人に回す）、代答の修正（resolve の代答を人が取り消す）。CoS worker の役は試験が CoS run の
//! credential で resolve を呼ぶ偽 harness が務める（外部 LLM・外部ネットワーク無し）。待ちの取り込みは
//! dispatcher と同じ導出（`task_ops::human_inbox` の kind・id・created_at）で store に入れる。
//! 時刻は注入した値で、sleep しない。
use crate::common;

use common::cos_ops::db;
use common::*;
use serde_json::{Value, json};
use task_core::approval::{Approval, ApprovalId, StandingRule, StandingRuleId};
use task_core::chat::triage::CosTriageSource;
use task_core::chat::{ChatOpenThreadRequest, ChatPostMessageRequest, ChatSendMode};
use task_core::decision::{
    CostOfReversal, DecisionKind, DecisionOption, DecisionOrigin, DecisionPathEntry,
    DecisionRaisedBy, DecisionRequest, DecisionStatus,
};
use task_core::{Event, Status, TaskKind};
use time::{Duration, OffsetDateTime};

fn at(secs: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_790_000_000 + secs).expect("time")
}

/// A live CoS run of the inbox thread: the fake harness's credential.
fn cos_bearer(env: &TestEnv, key: &str) -> String {
    let store = &env.store;
    let now = OffsetDateTime::now_utc();
    let thread = store
        .cos_thread_open(&ChatOpenThreadRequest { project_id: None }, now)
        .expect("thread")
        .thread;
    store
        .chat_message_post(
            &thread.id,
            &ChatPostMessageRequest {
                client_message_id: format!("message-{key}"),
                text: "item_ids=…".into(),
                attachment_ids: vec![],
                reply_to_id: None,
                mode: ChatSendMode::Queue,
                resume_queue: false,
                discussion_mode: None,
            },
            now,
        )
        .expect("message");
    let run = format!("run-{key}");
    store
        .chat_run_claim_next(&thread.id, &run, &json!({}), now)
        .expect("claim")
        .expect("run");
    let bearer = task_api::cos::issue_run_bearer(store, &thread.id, &run, Duration::hours(1))
        .expect("issue");
    store
        .chat_run_record_policy(&run, "1", "test")
        .expect("policy");
    format!("Bearer {bearer}")
}

fn raise_decision(env: &TestEnv, task: &task_core::Task, id: &str) {
    raise_question(env, task, id, "which?");
}

fn raise_question(env: &TestEnv, task: &task_core::Task, id: &str, question: &str) {
    let opt = |key: &str| DecisionOption {
        key: key.into(),
        label: key.into(),
        consequence: None,
    };
    env.store
        .append_event(
            task.id,
            &Event::DecisionRequested {
                decision: Box::new(DecisionRequest {
                    id: id.into(),
                    key: format!("h-{id}"),
                    kind: DecisionKind::Choice,
                    question: question.into(),
                    options: vec![opt("vault"), opt("manual")],
                    recommended: "vault".into(),
                    cost_of_reversal: CostOfReversal::Low,
                    cost_note: None,
                    needed_before: vec!["c".into()],
                    path: vec![DecisionPathEntry {
                        task_id: task.id,
                        title: "root".into(),
                        stage: Some("s1".into()),
                        unit: None,
                    }],
                    raised_by: DecisionRaisedBy {
                        task_id: task.id,
                        run_id: None,
                        origin: DecisionOrigin::Planner,
                    },
                    status: DecisionStatus::Open,
                    answer: None,
                    withdrawn_reason: None,
                }),
            },
        )
        .expect("raise");
}

fn decision_task(env: &TestEnv, id: &str, labels: &[&str]) -> task_core::Task {
    let mut task = new_task(TaskKind::Execute, Status::Ready);
    task.labels = labels.iter().map(|l| l.to_string()).collect();
    env.seed(&task);
    raise_decision(env, &task, id);
    task
}

fn question_task(env: &TestEnv, labels: &[&str]) -> task_core::Task {
    let mut task = new_task(TaskKind::Execute, Status::Blocked);
    task.labels = labels.iter().map(|l| l.to_string()).collect();
    env.seed_with(
        &task,
        vec![Event::QuestionRaised {
            run_id: "r0".into(),
            text: "どの branch に入れますか?".into(),
        }],
    );
    task
}

/// A task blocked on a question with a pending approval row: one `authorization` item.
fn approval(env: &TestEnv) -> Approval {
    let task = question_task(env, &[]);
    let approval = Approval {
        id: ApprovalId::new(),
        project_id: None,
        node_id: "engineering".into(),
        task_id: Some(task.id),
        question: "既定の queue を使いますか".into(),
        decision: None,
        answer: None,
        created_at: OffsetDateTime::now_utc(),
        decided_at: None,
    };
    env.store.approval_append(&approval).expect("append");
    approval
}

/// A root task waiting for its plan approval (`blocked(awaiting_plan_approval)`).
fn plan_gate_task(env: &TestEnv) -> task_core::Task {
    plan_gate_task_with(env, &["review_human:phase-2"])
}

/// [`plan_gate_task`] whose approval request carries `reasons`.
fn plan_gate_task_with(env: &TestEnv, reasons: &[&str]) -> task_core::Task {
    let mut task = new_task(TaskKind::Execute, Status::Ready);
    // A human check sends the plan to a person (ADR 2026-10-30-plan-conforms-human-guards G2 (1)).
    task.acceptance[0].check = task_core::Check::Reviewer;
    env.seed(&task);
    let plan = task_core::ExecutionPlanRow {
        id: "plan-1".into(),
        task_id: task.id.to_string(),
        version: 1,
        origin: task_core::PlanOrigin::Planner,
        planner_run_id: None,
        status: task_core::PlanStatus::Active,
        spec: serde_json::from_value(json!({
            "schema": task_core::EXECUTION_PLAN_SCHEMA_V3, "rationale": "",
            "stages": [{"key": "phase-1", "kind": "implement", "title": "実装"},
                       {"key": "phase-2", "kind": "test", "title": "確認", "review": "human"}],
        }))
        .expect("spec"),
        created_at: OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .expect("time"),
        superseded_at: None,
    };
    env.store
        .execution_plans_replace(task.id, vec![plan])
        .expect("plan");
    env.store
        .apply_transition(task.id, task_core::Trigger::Dispatch, None)
        .expect("dispatch");
    env.store
        .apply_transition_with_events(
            task.id,
            task_core::Trigger::PlanGate {
                plan_id: "plan-1".into(),
            },
            vec![Event::PlanApprovalRequested {
                plan_id: "plan-1".into(),
                reasons: reasons.iter().map(|r| r.to_string()).collect(),
            }],
        )
        .expect("plan gate");
    task
}

/// The derived inbox items, keyed the way the dispatcher's intake keys them.
fn derived(env: &TestEnv) -> Vec<task_ops::human_inbox::InboxItem> {
    task_ops::human_inbox::human_inbox(
        &env.store,
        None,
        &env.view_context(),
        OffsetDateTime::now_utc(),
        &|_, _| Vec::new(),
    )
    .expect("human inbox")
    .items
}

/// Ingest every derived wait (as the dispatcher does) and return `(inbox id, item row id, revision)`.
fn ingest_all(env: &TestEnv, cursor: i64) -> Vec<(String, String, String)> {
    let sources: Vec<CosTriageSource> = derived(env)
        .iter()
        .map(|item| CosTriageSource {
            source_kind: item.kind.as_str().to_owned(),
            source_key: item.id.clone(),
            source_revision: item.created_at.clone(),
            source_event_id: None,
            operation_id: None,
            summary: item.title.clone(),
            detail: String::new(),
            policy_version: "1".into(),
            task_id: None,
        })
        .collect();
    env.store
        .cos_triage_ingest_batch("events", &cursor.to_string(), &sources, at(cursor))
        .expect("ingest");
    sources
        .iter()
        .map(|s| {
            let id: String = db(env)
                .query_row(
                    "SELECT id FROM cos_inbox_items WHERE source_kind=?1 AND source_key=?2 AND source_revision=?3",
                    [&s.source_kind, &s.source_key, &s.source_revision],
                    |r| r.get(0),
                )
                .expect("ingested row");
            (s.source_key.clone(), id, s.source_revision.clone())
        })
        .collect()
}

fn find<'a>(rows: &'a [(String, String, String)], prefix: &str) -> &'a (String, String, String) {
    rows.iter()
        .find(|(key, _, _)| key.starts_with(prefix))
        .unwrap_or_else(|| panic!("no derived item {prefix} in {rows:?}"))
}

fn resolve_path(item: &str) -> String {
    format!("/api/v1/cos/inbox/{item}/resolve")
}

fn body(key: &str, revision: &str, outcome: &str, reason: &str, extra: Value) -> Value {
    let mut body = json!({
        "idempotency_key": key,
        "expected_revision": revision,
        "outcome": outcome,
        "reason": reason,
        "policy_version": "1",
    });
    if let (Some(object), Some(more)) = (body.as_object_mut(), extra.as_object()) {
        for (k, v) in more {
            object.insert(k.clone(), v.clone());
        }
    }
    body
}

fn cos_audits(env: &TestEnv) -> Vec<Value> {
    let conn = db(env);
    let mut stmt = conn
        .prepare("SELECT json FROM events ORDER BY seq")
        .expect("prepare");
    stmt.query_map([], |row| row.get::<_, String>(0))
        .expect("query")
        .map(|raw| serde_json::from_str::<Value>(&raw.expect("row")).expect("json"))
        .filter(|e| e["type"] == "cos_operation")
        .collect()
}

/// D6 一次対応 A: 承認済み範囲の decision・question・approval・plan gate を偽 CoS が answer する。
/// 元の待ちが解消し、監査は actor=cos と理由・カードつき、webhook の outbox は 0 通、同じ待ちの
/// 再配送では item も再回答も増えない。
#[tokio::test]
async fn cos_chat_triage_a_answers_each_wait_kind_without_webhook() {
    let env = admin_env();
    let app = env.router();
    let decision = decision_task(&env, "dec-a", &[]);
    let question = question_task(&env, &[]);
    let approval = approval(&env);
    let plan = plan_gate_task(&env);
    let rows = ingest_all(&env, 1);
    assert_eq!(rows.len(), 4, "{rows:?}");
    let bearer = cos_bearer(&env, "a");
    let headers = [("authorization", bearer.as_str())];
    // ADR 2026-10-28-cos-routine-delegated-answers: each answer names its routine basis; the
    // queue approval sits inside a node-hour frame a person granted as a standing rule.
    let frame_rule = StandingRule {
        id: StandingRuleId::new(),
        node_id: None,
        rule: "既定の queue は月 100 node-h まで使ってよい".into(),
        created_at: OffsetDateTime::now_utc(),
    };
    env.store.standing_rule_append(&frame_rule).expect("rule");
    let cases = [
        (
            "decision-",
            json!({"option": "vault", "note": "既定どおり"}),
            common::cos_ops::task_scope_basis(),
        ),
        (
            "question-",
            json!({"option": "answer", "note": "main に入れる"}),
            common::cos_ops::task_scope_basis(),
        ),
        (
            "authorization-",
            json!({"option": "once", "note": "既定の queue"}),
            json!({"category": "within_approved_frame",
                   "refs": [{"kind": "usage", "id": "GET /api/v1/usage 2026-10-28"}],
                   "frame": {"kind": "standing_rule", "id": frame_rule.id.to_string(),
                             "unit": "node_hours", "limit": 100.0, "used": 40.0, "requested": 8.0}}),
        ),
        (
            "plan_gate-",
            json!({"option": "approve", "note": "既承認計画の具体化"}),
            json!({"category": "plan_conforms",
                   "refs": [{"kind": "message", "id": "GET /api/v1/tasks/x/tree"}],
                   "plan": {"plan_id": "plan-1"}}),
        ),
    ];
    let mut ops = Vec::new();
    for (prefix, answer, basis) in cases {
        let (_, item, revision) = find(&rows, prefix);
        let resp = send(
            &app,
            post_json_with(
                &resolve_path(item),
                &body(
                    &format!("k-{prefix}"),
                    revision,
                    "answer",
                    &format!("{prefix} は既存の指示の範囲内"),
                    json!({"answer": answer, "basis": basis}),
                ),
                &headers,
            ),
        )
        .await;
        assert_eq!(resp.status.as_u16(), 200, "{prefix}: {}", resp.text());
        let out = resp.json();
        assert_eq!(out["operation"]["state"], "applied", "{prefix}: {out}");
        assert_eq!(out["operation"]["actor"], "cos");
        assert!(out["operation"]["event_id"].is_string(), "card: {out}");
        assert_eq!(out["item"]["state"], "answered");
        ops.push(out["operation"]["id"].as_str().expect("op").to_string());
    }
    // The source waits are gone: decision answered by cos, question/plan resumed, approval decided.
    assert!(derived(&env).is_empty(), "{:?}", derived(&env));
    assert!(
        env.store
            .events_for(decision.id)
            .expect("events")
            .iter()
            .any(|(_, e)| matches!(e, Event::DecisionAnswered { by, .. } if task_core::is_cos_actor(by)))
    );
    assert_eq!(env.status_of(question.id), Status::Ready);
    assert_ne!(env.status_of(plan.id), Status::Blocked);
    let decided = env
        .store
        .approval_get(approval.id)
        .expect("get")
        .expect("approval");
    assert!(decided.decision.is_some());
    // actor=cos and the reason are audited for each operation.
    let audits = cos_audits(&env);
    for op in &ops {
        let found = audits
            .iter()
            .find(|e| e["operation_id"] == op.as_str())
            .unwrap_or_else(|| panic!("no audit for {op}: {audits:?}"));
        let text = found.to_string();
        assert!(text.contains("\"cos\""), "{text}");
        assert!(text.contains("は既存の指示の範囲内"), "{text}");
    }
    // No Discord outbox at all on row A.
    assert_eq!(count(&env, "SELECT COUNT(*) FROM notifications"), 0);
    // Redelivery of the same waits: no new item, no second answer.
    let again = ingest_all(&env, 2);
    assert!(again.is_empty(), "resolved waits are not re-offered");
    assert_eq!(count(&env, "SELECT COUNT(*) FROM cos_inbox_items"), 4);
    let (_, item, revision) = find(&rows, "decision-");
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(item),
            &body(
                "k-replay-new-key",
                revision,
                "answer",
                "再配送",
                json!({"answer": {"option": "manual"}}),
            ),
            &headers,
        ),
    )
    .await;
    assert_problem(&resp, 409, "cos_inbox_revision_conflict");
    let answered = env
        .store
        .events_for(decision.id)
        .expect("events")
        .into_iter()
        .filter(|(_, e)| matches!(e, Event::DecisionAnswered { .. }))
        .count();
    assert_eq!(answered, 1);
}

/// D6 一次対応 B: 外部 push・設計変更・明示 human・低確信の各 1 件を escalate する。outbox に
/// 要点・選択肢・推奨・理由・web path が入り、元の待ちは残る。明示 human は answer が 403 で
/// escalate だけが通る。人が web で答えると item は待ちから外れ、CoS は答えられない（409）。
#[tokio::test]
async fn cos_chat_triage_b_escalates_human_matters_and_keeps_the_wait() {
    let env = admin_env();
    let app = env.router();
    let push = decision_task(&env, "dec-push", &[]);
    let design = decision_task(&env, "dec-design", &[]);
    let explicit = decision_task(&env, "dec-human", &["human_required"]);
    let low = question_task(&env, &[]);
    let rows = ingest_all(&env, 1);
    assert_eq!(rows.len(), 4, "{rows:?}");
    let bearer = cos_bearer(&env, "b");
    let headers = [("authorization", bearer.as_str())];

    // Explicit human_required: answer is refused deterministically.
    let (_, explicit_item, explicit_rev) = find(&rows, "decision-dec-human");
    let refused = send(
        &app,
        post_json_with(
            &resolve_path(explicit_item),
            &body(
                "k-try",
                explicit_rev,
                "answer",
                "定型",
                json!({"answer": {"option": "vault"}, "basis": common::cos_ops::task_scope_basis()}),
            ),
            &headers,
        ),
    )
    .await;
    assert_problem(&refused, 403, "cos_human_required");

    let decision_options = json!([
        {"key": "vault", "label": "vault を使う"},
        {"key": "manual", "label": "手で入れる"}
    ]);
    let cases = [
        (
            "decision-dec-push",
            push.id,
            "外部 repo への push",
            decision_options.clone(),
            json!("manual"),
            "push 先が未認可",
        ),
        (
            "decision-dec-design",
            design.id,
            "設計の根本変更",
            decision_options.clone(),
            json!(null),
            "受け入れ条件が変わる",
        ),
        (
            "decision-dec-human",
            explicit.id,
            "人の判断指定",
            decision_options.clone(),
            json!("vault"),
            "human_required の待ち",
        ),
        (
            "question-",
            low.id,
            "低確信の質問",
            json!([{"key": "reply", "label": "web で回答"}]),
            json!(null),
            "confidence 0.4 < 0.85",
        ),
    ];
    for (prefix, task_id, summary, options, recommended, why) in cases {
        let (_, item, revision) = find(&rows, prefix);
        let resp = send(
            &app,
            post_json_with(
                &resolve_path(item),
                &body(
                    &format!("k-{prefix}"),
                    revision,
                    "escalate",
                    why,
                    json!({"escalation": common::cos_ops::for_human(json!({
                        "to": "human", "summary": summary,
                        "reserved_options": options.as_array().map(|xs| xs.iter()
                            .map(|o| o["key"].clone()).collect::<Vec<_>>()).unwrap_or_default(),
                        "options": options,
                        "recommended": recommended,
                        "recommendation_reason": why,
                        "web_path": format!("/tasks/{task_id}"),
                    }))}),
                ),
                &headers,
            ),
        )
        .await;
        assert_eq!(resp.status.as_u16(), 200, "{prefix}: {}", resp.text());
        assert_eq!(resp.json()["item"]["state"], "escalated");
        let raw: String = db(&env)
            .query_row(
                "SELECT body FROM notifications WHERE kind='cos_escalation' AND key=?1",
                [item],
                |r| r.get(0),
            )
            .expect("one outbox row per escalation");
        let sent: Value = serde_json::from_str(&raw).expect("outbox body");
        assert_eq!(sent["summary"], summary);
        // The options as sent, with the consequence `for_human` gave each (A12-4).
        let filled = common::cos_ops::for_human(json!({"to": "human", "options": options}));
        assert_eq!(sent["options"], filled["options"]);
        assert_eq!(sent["recommended"], recommended);
        assert_eq!(sent["recommendation_reason"], why);
        assert_eq!(sent["web_path"], format!("/tasks/{task_id}"));
    }
    assert_eq!(
        count(
            &env,
            "SELECT COUNT(*) FROM notifications WHERE kind='cos_escalation'"
        ),
        4
    );
    // The waits stay open for the human.
    assert_eq!(derived(&env).len(), 4);
    assert_eq!(env.status_of(low.id), Status::Blocked);

    // The human answers on the web; CoS cannot answer the stale wait afterwards.
    let human = send(
        &app,
        post_admin(
            "/api/v1/inbox/items/decision-dec-push/answer",
            &json!({"option": "manual"}),
        ),
    )
    .await;
    assert_eq!(human.status.as_u16(), 200, "{}", human.text());
    assert_eq!(derived(&env).len(), 3);
    let (_, push_item, push_rev) = find(&rows, "decision-dec-push");
    let late = send(
        &app,
        post_json_with(
            &resolve_path(push_item),
            &body(
                "k-late",
                push_rev,
                "answer",
                "遅れた代答",
                json!({"answer": {"option": "vault"}}),
            ),
            &headers,
        ),
    )
    .await;
    assert_problem(&late, 409, "cos_inbox_revision_conflict");
}

/// D6 代答の修正（通し）: resolve で代答した decision を人が revoke すると、旧回答は superseded・
/// 新しい人待ちが開き、同じ操作の二度目の override は 409、CoS は新しい待ちに代答できない。
#[tokio::test]
async fn cos_chat_triage_override_revokes_a_resolved_answer_end_to_end() {
    let env = admin_env();
    let app = env.router();
    let task = decision_task(&env, "dec-o", &[]);
    let rows = ingest_all(&env, 1);
    let (_, item, revision) = find(&rows, "decision-dec-o");
    let bearer = cos_bearer(&env, "o");
    let headers = [("authorization", bearer.as_str())];
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(item),
            &body(
                "k-o",
                revision,
                "answer",
                "定型",
                json!({"answer": {"option": "vault"}, "basis": common::cos_ops::task_scope_basis()}),
            ),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let op = resp.json()["operation"]["id"]
        .as_str()
        .expect("op")
        .to_string();
    let path = format!("/api/v1/cos/operations/{op}/override");
    let revoke = send(
        &app,
        post_admin(
            &path,
            &json!({"action": "revoke", "reason": "人が選び直す"}),
        ),
    )
    .await;
    assert_eq!(revoke.status.as_u16(), 200, "{}", revoke.text());
    let out = revoke.json();
    assert_eq!(out["state"], "superseded", "{out}");
    let new_wait = out["new_wait_id"].as_str().expect("new wait").to_string();
    assert_ne!(new_wait, "dec-o");
    let twice = send(
        &app,
        post_admin(&path, &json!({"action": "return", "reason": "二度目"})),
    )
    .await;
    assert_eq!(twice.status.as_u16(), 409, "{}", twice.text());
    // CoS cannot answer the reopened wait (the human's revision wins).
    let retry = send(
        &app,
        post_json_with(
            "/api/v1/cos/operations",
            &json!({
                "idempotency_key": "k-o-retry",
                "expected_revision": null,
                "reason": "再代答",
                "policy_version": "1",
                "request": {"method": "POST", "path": format!("/api/v1/decisions/{new_wait}/answer"), "body": {"option": "vault"}},
            }),
            &headers,
        ),
    )
    .await;
    assert_eq!(retry.status.as_u16(), 403, "{}", retry.text());
    // The audit history is append-only: the original answer and the override reason are both there.
    let events: Vec<String> = env
        .store
        .events_for(task.id)
        .expect("events")
        .into_iter()
        .map(|(_, e)| serde_json::to_string(&e).expect("json"))
        .collect();
    assert!(
        events.iter().any(|e| e.contains("人が選び直す")),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| e.contains("DecisionAnswered") || e.contains("decision_answered"))
    );
}

// ---- ADR 2026-11-12-cos-triage-scope: policy 12 の範囲（受け入れ条件 4 の (b)〜(f)。(a) は
// cos_job_wait_extend.rs の standing_job_wait_grant_from_the_general_thread_answers_the_project_wait_limit）。

/// The escalation packet of `item` addressed to `to`, with the derived wait's own options.
fn packet_to(env: &TestEnv, inbox_id: &str, task_id: task_core::TaskId, to: &str) -> Value {
    let found = derived(env)
        .into_iter()
        .find(|x| x.id == inbox_id)
        .expect("derived wait");
    let options: Vec<Value> = if found.options.is_empty() {
        vec![json!({"key": "reply", "label": "web で回答"})]
    } else {
        found
            .options
            .iter()
            .map(|o| json!({"key": o.key, "label": o.label}))
            .collect()
    };
    json!({"escalation": common::cos_ops::for_human(json!({
        "to": to, "summary": "決めてください",
        "options": options, "recommended": null,
        "recommendation_reason": "根拠を示せない",
        "web_path": format!("/tasks/{task_id}"),
    }))})
}

fn op_row(env: &TestEnv, op: &str) -> (String, Value) {
    let (policy, payload): (String, String) = db(env)
        .query_row(
            "SELECT policy_version, payload_json FROM cos_operations WHERE id=?1",
            [op],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("operation row");
    (policy, serde_json::from_str(&payload).expect("payload"))
}

/// (b)(c) D3・D6: 設計 review に通った計画（人の確認の段つき）に未回答の決定が 2 つある。CoS は先に決定に
/// `task_scope` で答え（推奨のある決定、推奨と違うが task の ADR の範囲の write set の決定）、その後に計画を
/// `plan_conforms` で承認する。決定が残っている間の承認は断られる。記録には根拠と方針の版が残る。
#[tokio::test]
async fn cos_triage_scope_b_c_answers_the_decisions_then_approves_the_plan() {
    let env = admin_env();
    let app = env.router();
    let task = plan_gate_task(&env);
    raise_decision(&env, &task, "d-default");
    raise_decision(&env, &task, "d-writeset");
    let rows = ingest_all(&env, 1);
    let bearer = cos_bearer(&env, "scope-bc");
    let headers = [("authorization", bearer.as_str())];
    let resolve = |item: &str, rev: &str, key: &str, extra: Value| {
        post_json_with(
            &resolve_path(item),
            &body(key, rev, "answer", "task の目的と ADR の範囲", extra),
            &headers,
        )
    };
    let plan_basis = json!({"category": "plan_conforms",
        "refs": [{"kind": "task", "id": task.id.to_string()}], "plan": {"plan_id": "plan-1"}});
    let (_, plan_item, plan_rev) = find(&rows, "plan_gate-");

    // 決定が未回答の間は計画を承認できない（API の検査）。
    let early = send(
        &app,
        resolve(plan_item, plan_rev, "k-plan-early",
            json!({"answer": {"option": "approve", "note": "計画どおり"}, "basis": plan_basis.clone()})),
    )
    .await;
    assert_problem(&early, 422, "cos_basis_invalid");

    let ground = json!({"category": "task_scope", "refs": [
        {"kind": "task", "id": task.id.to_string()},
        {"kind": "adr", "id": "agent-docs/adr/2026-11-12-cos-triage-scope.md"}]});
    let (_, d1, d1_rev) = find(&rows, "decision-d-default");
    let first = send(
        &app,
        resolve(
            d1,
            d1_rev,
            "k-d1",
            json!({"answer": {"option": "vault"}, "basis": ground.clone()}),
        ),
    )
    .await;
    assert_eq!(first.status.as_u16(), 200, "{}", first.text());
    assert_eq!(first.json()["item"]["state"], "answered");
    let (_, d2, d2_rev) = find(&rows, "decision-d-writeset");
    let second = send(
        &app,
        resolve(
            d2,
            d2_rev,
            "k-d2",
            json!({"answer": {"option": "manual"}, "basis": ground.clone()}),
        ),
    )
    .await;
    assert_eq!(second.status.as_u16(), 200, "{}", second.text());
    let op = second.json()["operation"]["id"]
        .as_str()
        .expect("op")
        .to_owned();
    let (policy, payload) = op_row(&env, &op);
    assert_eq!(
        policy, "1",
        "the policy version handed to the run is recorded"
    );
    assert_eq!(payload["basis"]["category"], "task_scope", "{payload}");
    assert_eq!(
        payload["basis"]["refs"][0]["id"],
        task.id.to_string(),
        "{payload}"
    );

    let approved = send(
        &app,
        resolve(
            plan_item,
            plan_rev,
            "k-plan",
            json!({"answer": {"option": "approve", "note": "計画どおり"}, "basis": plan_basis}),
        ),
    )
    .await;
    assert_eq!(approved.status.as_u16(), 200, "{}", approved.text());
    assert_eq!(approved.json()["item"]["state"], "answered");
    assert_eq!(
        count(
            &env,
            "SELECT COUNT(*) FROM notifications WHERE kind='cos_escalation'"
        ),
        0,
        "nothing went to the person"
    );
}

/// (d)(e) D1・D2: credential の入力の待ちと、費用の上限（`near_limit:`）を超える計画の承認は人に残す。
/// daemon と API の同じ照合が決定的に判定し、CoS の回答も operator 宛ても 422 `cos_reserved_for_human`。
/// human 宛てなら outbox（Discord）に 1 通ずつ積まれる。
#[tokio::test]
async fn cos_triage_scope_d_e_credential_and_beyond_budget_go_to_the_person() {
    let env = admin_env();
    let app = env.router();
    let waiting = question_task(&env, &[]);
    env.store
        .credential_wait_enter(
            &task_core::CredentialWaitEnter {
                work_unit_id: "wu-cred",
                task_id: waiting.id,
                secret_id: "jev_api_key",
                provider: "jev",
                purpose: "login",
            },
            OffsetDateTime::now_utc(),
        )
        .expect("credential wait");
    let costly = plan_gate_task_with(&env, &["near_limit:max_tokens:950000/1000000"]);
    let rows = ingest_all(&env, 1);
    let bearer = cos_bearer(&env, "scope-de");
    let headers = [("authorization", bearer.as_str())];
    let cases = [
        (
            "credential_wait-",
            waiting.id,
            "credential_input",
            json!({"option": "reply", "note": "入れた"}),
            json!({"category": "task_scope", "refs": [{"kind": "task", "id": waiting.id.to_string()}]}),
        ),
        (
            "plan_gate-",
            costly.id,
            "beyond_approval",
            json!({"option": "approve", "note": "計画どおり"}),
            json!({"category": "plan_conforms", "refs": [{"kind": "task", "id": costly.id.to_string()}],
                "plan": {"plan_id": "plan-1"}}),
        ),
    ];
    for (prefix, task_id, class, answer, basis) in cases {
        let (inbox_id, item, rev) = find(&rows, prefix);
        // The daemon's match shows the same class before CoS judges.
        let found = derived(&env)
            .into_iter()
            .find(|x| &x.id == inbox_id)
            .expect("wait");
        let hint = task_ops::triage_match::match_item(
            &env.store,
            task_ops::triage_match::MatchInput {
                source_kind: found.kind.as_str(),
                source_key: &found.id,
                title: &found.title,
                body: found.detail.as_deref().unwrap_or(""),
                project_id: None,
                recommended: found.recommended.as_deref(),
            },
            OffsetDateTime::now_utc(),
        )
        .expect("match");
        assert_eq!(hint.reserved.map(|r| r.as_str()), Some(class), "{prefix}");
        let answered = send(
            &app,
            post_json_with(
                &resolve_path(item),
                &body(
                    &format!("k-a-{prefix}"),
                    rev,
                    "answer",
                    "答える",
                    json!({"answer": answer, "basis": basis}),
                ),
                &headers,
            ),
        )
        .await;
        let problem = assert_problem(&answered, 422, "cos_reserved_for_human");
        assert!(
            problem["detail"].as_str().unwrap_or("").contains(class),
            "{problem}"
        );
        let to_operator = send(
            &app,
            post_json_with(
                &resolve_path(item),
                &body(
                    &format!("k-o-{prefix}"),
                    rev,
                    "escalate",
                    "operator へ",
                    packet_to(&env, inbox_id, task_id, "operator"),
                ),
                &headers,
            ),
        )
        .await;
        assert_problem(&to_operator, 422, "cos_reserved_for_human");
        let to_human = send(
            &app,
            post_json_with(
                &resolve_path(item),
                &body(
                    &format!("k-h-{prefix}"),
                    rev,
                    "escalate",
                    "人に残す件",
                    packet_to(&env, inbox_id, task_id, "human"),
                ),
                &headers,
            ),
        )
        .await;
        assert_eq!(
            to_human.status.as_u16(),
            200,
            "{prefix}: {}",
            to_human.text()
        );
        assert_eq!(to_human.json()["item"]["addressee"], "human");
        assert!(to_human.json()["notification_id"].is_string());
    }
    assert_eq!(
        count(
            &env,
            "SELECT COUNT(*) FROM notifications WHERE kind='cos_escalation'"
        ),
        2
    );
}

/// (f) D2: policy だけの branch を main に入れる件（Celeris の API に経路が無い操作）は operator 宛て。
/// 経路だけが記録され、通知（Discord）の行も統括 CoS の札も作られず、受信箱の item は addressee=operator。
#[tokio::test]
async fn cos_triage_scope_f_outside_celeris_goes_to_the_operator_without_discord() {
    let env = admin_env();
    let app = env.router();
    let task = decision_task(&env, "d-policy-main", &[]);
    let rows = ingest_all(&env, 1);
    let bearer = cos_bearer(&env, "scope-f");
    let headers = [("authorization", bearer.as_str())];
    let (inbox_id, item, rev) = find(&rows, "decision-d-policy-main");
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(item),
            &body(
                "k-f",
                rev,
                "escalate",
                "policy の file を main に入れるのは operator の操作",
                packet_to(&env, inbox_id, task.id, "operator"),
            ),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let out = resp.json();
    assert_eq!(out["item"]["state"], "escalated");
    assert_eq!(out["item"]["addressee"], "operator");
    assert!(out["notification_id"].is_null(), "{out}");
    assert_eq!(count(&env, "SELECT COUNT(*) FROM notifications"), 0);
    assert_eq!(
        count(
            &env,
            "SELECT COUNT(*) FROM cos_notification_routes WHERE route='operator' AND notification_id IS NULL"
        ),
        1
    );
    assert_eq!(
        count(
            &env,
            "SELECT COUNT(*) FROM chat_messages WHERE client_message_id LIKE 'cos-escalation-card:%'"
        ),
        0,
        "no card in the person's window"
    );
    // A retried escalate finds the route taken and still records the outcome once.
    let again = send(
        &app,
        post_json_with(
            &resolve_path(item),
            &body(
                "k-f",
                rev,
                "escalate",
                "policy の file を main に入れるのは operator の操作",
                packet_to(&env, inbox_id, task.id, "operator"),
            ),
            &headers,
        ),
    )
    .await;
    assert_eq!(again.status.as_u16(), 200, "{}", again.text());
    assert_eq!(count(&env, "SELECT COUNT(*) FROM notifications"), 0);
}

/// (f) D2（付記 2026-11-12）と ADR 2026-11-11-cos-fallback-timing D2: 退避の通知が未送信の件（state=fallback）を
/// CoS が operator 宛てに回すと、退避の経路の行が operator の経路（通知なし）に変わり、退避の通知は取り下げられる。
/// resolve は 200・`already_routed=false`、`GET /api/v1/cos/inbox` の addressee は operator、Discord の通知は増えない。
/// 送信済みの退避の件は今どおり 409。既存の (f) の試験は退避の無い件だけを回し、退避の取り下げの試験
/// （task-core の `cos_triage_judgment_before_the_send_withdraws_the_fallback`）は人宛ての経路だけを見るので、
/// operator 宛てで退避の行が残り件が誰にも渡らない不具合はこの試験でしか見つからない。
#[tokio::test]
async fn cos_triage_scope_g_operator_escalation_takes_over_an_unsent_fallback() {
    let env = admin_env();
    let app = env.router();
    let unsent_task = decision_task(&env, "d-fallback-unsent", &[]);
    let sent_task = decision_task(&env, "d-fallback-sent", &[]);
    let rows = ingest_all(&env, 1);
    let mut fallback = Vec::new();
    for prefix in ["decision-d-fallback-unsent", "decision-d-fallback-sent"] {
        let (_, item, _) = find(&rows, prefix);
        fallback.push(
            env.store
                .cos_triage_outbox_claim(item, "fallback", r#"{"summary":"退避"}"#, at(2))
                .expect("claim")
                .expect("fallback"),
        );
        assert!(
            env.store
                .cos_triage_resolve(item, "fallback", None, Some("safety net"), at(2))
                .expect("mark fallback")
        );
    }
    db(&env)
        .execute(
            "UPDATE notifications SET ok=1,sent_at='2026-11-12T00:00:00Z' WHERE id=?1",
            [&fallback[1]],
        )
        .expect("sent");
    let notifications = count(&env, "SELECT COUNT(*) FROM notifications");
    let bearer = cos_bearer(&env, "scope-g");
    let headers = [("authorization", bearer.as_str())];

    let (inbox_id, item, rev) = find(&rows, "decision-d-fallback-unsent");
    let resp = send(
        &app,
        post_json_with(
            &resolve_path(item),
            &body(
                "k-g",
                rev,
                "escalate",
                "policy の file を main に入れるのは operator の操作",
                packet_to(&env, inbox_id, unsent_task.id, "operator"),
            ),
            &headers,
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let out = resp.json();
    assert_eq!(out["item"]["state"], "escalated");
    assert_eq!(out["item"]["addressee"], "operator");
    assert_eq!(out["operation"]["result"]["already_routed"], false, "{out}");
    assert!(out["notification_id"].is_null(), "{out}");
    let route: (String, Option<String>) = db(&env)
        .query_row(
            "SELECT route,notification_id FROM cos_notification_routes WHERE item_id=?1",
            [item],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("route");
    assert_eq!(route, ("operator".to_owned(), None));
    let withdrawn: (Option<i64>, Option<String>) = db(&env)
        .query_row(
            "SELECT ok,error FROM notifications WHERE id=?1",
            [&fallback[0]],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("fallback row");
    assert_eq!(
        withdrawn,
        (Some(0), Some(task_core::cos_fallback::WITHDRAWN.to_owned()))
    );
    assert_eq!(
        count(&env, "SELECT COUNT(*) FROM notifications"),
        notifications,
        "nothing new goes to Discord"
    );
    assert_eq!(
        count(
            &env,
            "SELECT COUNT(*) FROM notifications WHERE ok IS NULL AND sent_at IS NULL"
        ),
        0
    );
    let list = send(&app, get_admin("/api/v1/cos/inbox?state=escalated")).await;
    assert_eq!(list.status.as_u16(), 200, "{}", list.text());
    let listed = list.json()["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|i| i["id"] == item.as_str())
        .cloned()
        .expect("the escalated item is listed");
    assert_eq!(listed["addressee"], "operator", "{listed}");

    // Sent: the person has it; the operator escalation is refused (409) and the route stays.
    let (inbox_id, item, rev) = find(&rows, "decision-d-fallback-sent");
    let late = send(
        &app,
        post_json_with(
            &resolve_path(item),
            &body(
                "k-g-sent",
                rev,
                "escalate",
                "送信済みの後",
                packet_to(&env, inbox_id, sent_task.id, "operator"),
            ),
            &headers,
        ),
    )
    .await;
    assert_eq!(late.status.as_u16(), 409, "{}", late.text());
    assert_eq!(
        count(
            &env,
            "SELECT COUNT(*) FROM cos_notification_routes WHERE route='fallback'"
        ),
        1
    );
    assert_eq!(
        count(&env, "SELECT COUNT(*) FROM notifications"),
        notifications
    );
}

/// (f) D1・D2（review の差し戻し）: 人が付けた `human_required` の label の決定と human check（受け入れ確認）は
/// operator 宛てにすると 422 `cos_reserved_for_human` で断られ、operator の経路は取られない。人宛てなら通り、
/// Discord に 1 通ずつ積まれる。既存の (d)(e) は照合の分類（reserved）だけを確かめ、(f) は分類の無い件だけを
/// 確かめるので、人の明示の指定を operator に渡す穴はこの試験でしか見つからない。
#[tokio::test]
async fn cos_triage_scope_f_human_required_waits_are_not_routed_to_the_operator() {
    let env = admin_env();
    let app = env.router();
    decision_task(&env, "d-human-label", &["human_required"]);
    env.seed(&new_task(TaskKind::Approval, Status::Ready));
    let rows = ingest_all(&env, 1);
    let bearer = cos_bearer(&env, "scope-f-human");
    let headers = [("authorization", bearer.as_str())];
    let cases = [
        ("decision-d-human-label", "labeled human_required"),
        ("acceptance_check-", "human check"),
    ];
    for (prefix, why) in cases {
        let (inbox_id, item, rev) = find(&rows, prefix);
        let task_id = derived(&env)
            .into_iter()
            .find(|x| &x.id == inbox_id)
            .and_then(|x| x.task.map(|t| t.id))
            .expect("the wait names its task");
        let to_operator = send(
            &app,
            post_json_with(
                &resolve_path(item),
                &body(
                    &format!("k-o-{prefix}"),
                    rev,
                    "escalate",
                    "operator へ",
                    packet_to(&env, inbox_id, task_id, "operator"),
                ),
                &headers,
            ),
        )
        .await;
        let problem = assert_problem(&to_operator, 422, "cos_reserved_for_human");
        assert!(
            problem["detail"].as_str().unwrap_or("").contains(why),
            "{prefix}: {problem}"
        );
        let to_human = send(
            &app,
            post_json_with(
                &resolve_path(item),
                &body(
                    &format!("k-h-{prefix}"),
                    rev,
                    "escalate",
                    "人の明示の指定",
                    packet_to(&env, inbox_id, task_id, "human"),
                ),
                &headers,
            ),
        )
        .await;
        assert_eq!(
            to_human.status.as_u16(),
            200,
            "{prefix}: {}",
            to_human.text()
        );
        assert_eq!(to_human.json()["item"]["addressee"], "human");
        assert!(to_human.json()["notification_id"].is_string());
    }
    assert_eq!(
        count(
            &env,
            "SELECT COUNT(*) FROM cos_notification_routes WHERE route='operator'"
        ),
        0
    );
    assert_eq!(
        count(
            &env,
            "SELECT COUNT(*) FROM notifications WHERE kind='cos_escalation'"
        ),
        2
    );
}

/// D8（task のコメント 1、2026-11-12 本番の dependents_reopened-…-1016）: 依存先が戻って後続を待ちに戻した知らせは、
/// 選択肢が後続の cancel だけで、後続を残すのが普通の答え。CoS は observe で閉じられ（人に回さない）、照合は
/// observe の候補を出す。判断の要る待ち（決定）の observe は従来どおり 422。
#[tokio::test]
async fn cos_triage_scope_dependents_reopened_is_observed_without_the_person() {
    let env = admin_env();
    let app = env.router();
    let upstream = question_task(&env, &[]);
    let mut dependent = new_task(TaskKind::Execute, Status::Ready);
    dependent.depends_on = vec![upstream.id];
    env.seed_with(
        &dependent,
        vec![Event::Transitioned {
            from: Status::Cancelled,
            to: Status::Ready,
            reason: "dependency_reopened".into(),
        }],
    );
    env.store
        .append_event(
            upstream.id,
            &Event::DependentsReopened {
                restored: vec![task_core::RestoredDependent {
                    task_id: dependent.id,
                    depends_on: vec![upstream.id],
                }],
                kept: vec![],
            },
        )
        .expect("reopened");
    decision_task(&env, "d-judge", &[]);
    let rows = ingest_all(&env, 1);
    let bearer = cos_bearer(&env, "scope-dr");
    let headers = [("authorization", bearer.as_str())];
    let (inbox_id, item, rev) = find(&rows, "dependents_reopened-");
    let found = derived(&env)
        .into_iter()
        .find(|x| &x.id == inbox_id)
        .expect("wait");
    let hint = task_ops::triage_match::match_item(
        &env.store,
        task_ops::triage_match::MatchInput {
            source_kind: found.kind.as_str(),
            source_key: &found.id,
            title: &found.title,
            body: found.detail.as_deref().unwrap_or(""),
            project_id: None,
            recommended: found.recommended.as_deref(),
        },
        OffsetDateTime::now_utc(),
    )
    .expect("match");
    assert_eq!(hint.prompt_line().as_deref(), Some("observe の候補"));
    let observed = send(
        &app,
        post_json_with(
            &resolve_path(item),
            &body(
                "k-dr",
                rev,
                "observe",
                "後続は残す（task の目的どおり動く）",
                json!({}),
            ),
            &headers,
        ),
    )
    .await;
    assert_eq!(observed.status.as_u16(), 200, "{}", observed.text());
    assert_eq!(observed.json()["item"]["state"], "observed");
    assert_eq!(
        env.status_of(dependent.id),
        Status::Ready,
        "the dependent is kept"
    );
    let (_, d_item, d_rev) = find(&rows, "decision-d-judge");
    let refused = send(
        &app,
        post_json_with(
            &resolve_path(d_item),
            &body("k-dj", d_rev, "observe", "見届け", json!({})),
            &headers,
        ),
    )
    .await;
    assert_problem(&refused, 422, "cos_observe_needs_judgment");
    assert_eq!(count(&env, "SELECT COUNT(*) FROM notifications"), 0);
}

/// ADR 2026-12-16-objective-decision-loop 付記 A3: the ids the derived inbox gives to failed, draft and
/// decision items are the keys `task_ops::objective_ledger` reads the events behind an item from, so an
/// item whose events CoS already rejected is offered as decided. The unit tests of the ledger build the
/// ids by hand and would not see the inbox change them.
#[tokio::test]
async fn decision_loop_objective_ledger_matches_the_derived_inbox_items() {
    use task_core::objective_decisions::{
        ObjectiveDecisionKind, ObjectiveEntry, append_tx, list_for_project,
    };
    use task_ops::objective_ledger::{FingerprintSource, fingerprint_of};
    let env = admin_env();
    let project = task_core::ProjectId::new();
    let in_project = |status: Status| {
        let mut task = new_task(TaskKind::Execute, status);
        task.project_id = Some(project);
        task
    };
    let failed = in_project(Status::Failed);
    let failure = Event::Transitioned {
        from: Status::Running,
        to: Status::Failed,
        reason: "check failed: cargo test exit 101".into(),
    };
    env.seed_with(&failed, vec![failure.clone()]);
    let draft = in_project(Status::Draft);
    env.seed(&draft);
    let claim = task_core::store::IdempotencyClaim {
        key: "cos:file-1".into(),
        operation: "task.create".into(),
        request_hash: "h".into(),
    };
    env.store
        .idempotency_bind_existing(&claim, &draft.id.to_string(), "2026-12-16T00:00:00Z")
        .expect("key");
    let asking = in_project(Status::Ready);
    env.seed(&asking);
    raise_question(&env, &asking, "d-proposal", "進捗の提案 1 を起票するか");

    let lines = || -> Vec<(String, Option<String>)> {
        let mut out: Vec<_> = derived(&env)
            .iter()
            .map(|found| {
                let hint = task_ops::triage_match::match_item(
                    &env.store,
                    task_ops::triage_match::MatchInput {
                        source_kind: found.kind.as_str(),
                        source_key: &found.id,
                        title: &found.title,
                        body: found.detail.as_deref().unwrap_or(""),
                        project_id: found.project_id.as_deref(),
                        recommended: found.recommended.as_deref(),
                    },
                    OffsetDateTime::now_utc(),
                )
                .expect("match");
                let decided = hint
                    .candidates
                    .into_iter()
                    .find(|c| c.category == task_ops::triage_match::OBJECTIVE_DECIDED)
                    .and_then(|c| c.decision);
                (found.kind.as_str().to_owned(), decided)
            })
            .collect();
        out.sort();
        out
    };
    let kinds = ["decision", "draft_accept", "failed"];
    assert_eq!(
        lines(),
        kinds.map(|k| (k.to_owned(), None)),
        "nothing is decided yet"
    );
    let fingerprints = [
        FingerprintSource::Failure(&failure),
        FingerprintSource::IdempotencyKey("cos:file-1"),
        FingerprintSource::Proposal {
            root: asking.id,
            number: 1,
        },
    ];
    let entry = ObjectiveEntry {
        project_id: project.to_string(),
        objective_key: "goal:01MA0AD5A8CJ".into(),
        kind: ObjectiveDecisionKind::Reject,
        reason: "効果が小さい".into(),
        reevaluate_when: None,
        refs: vec![],
        fingerprints: fingerprints
            .into_iter()
            .filter_map(fingerprint_of)
            .collect(),
        decided_by: "cos:thread-1".into(),
        thread_id: None,
        run_id: None,
    };
    env.store
        .write_tx(|tx| append_tx(tx, &entry, OffsetDateTime::now_utc()))
        .expect("decision");
    let decided = "判断済み: goal:01MA0AD5A8CJ reject 効果が小さい".to_owned();
    assert_eq!(
        lines(),
        kinds.map(|k| (k.to_owned(), Some(decided.clone())))
    );
    // Matching reads only.
    assert_eq!(
        list_for_project(&env.store, &project.to_string())
            .expect("list")
            .len(),
        1
    );
}
