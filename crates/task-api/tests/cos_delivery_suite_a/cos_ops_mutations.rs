//! ADR 2026-10-09-cos-operations-all-mutations D3/D6: the required representatives. Each operation is
//! refused when called directly with the CoS credential (422 + rejected audit row) and applied through
//! `/cos/operations` with its row, audit envelope event and chat card; the domain write carries `cos`.
use crate::common;

use common::cos_ops::{OPS, audit_events, cos_bearer, op_body, run_domain};
use common::*;
use serde_json::json;
use task_core::decision::{
    CostOfReversal, DecisionKind, DecisionOption, DecisionOrigin, DecisionPathEntry,
    DecisionRaisedBy, DecisionRequest, DecisionStatus,
};
use task_core::feed::{NoticeEvent, NoticeKind};
use task_core::{Check, Criterion, Event, Status, TaskId, TaskKind, TaskRouting};

fn raise_decision(env: &TestEnv, task: TaskId, id: &str) {
    let opt = |key: &str| DecisionOption {
        key: key.into(),
        label: key.into(),
        consequence: None,
    };
    env.store
        .append_event(
            task,
            &Event::DecisionRequested {
                decision: Box::new(DecisionRequest {
                    id: id.into(),
                    key: format!("k-{id}"),
                    kind: DecisionKind::Choice,
                    question: "which?".into(),
                    options: vec![opt("vault"), opt("manual")],
                    recommended: "vault".into(),
                    cost_of_reversal: CostOfReversal::Low,
                    cost_note: None,
                    needed_before: vec!["c".into()],
                    path: vec![DecisionPathEntry {
                        task_id: task,
                        title: "root".into(),
                        stage: Some("s1".into()),
                        unit: None,
                    }],
                    raised_by: DecisionRaisedBy {
                        task_id: task,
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

fn plan_body(last: &str) -> serde_json::Value {
    json!({
        "schema": "celeris.execution-plan/1",
        "rationale": "直列計画",
        "work_units": [
            {"key": "a", "kind": "implement", "title": "A", "objective": "do A thoroughly and well"},
            {"key": last, "kind": "implement", "title": "B", "objective": "do B thoroughly and well", "depends_on": ["a"]}
        ]
    })
}

#[tokio::test]
async fn cos_ops_mutations_decision_revise_and_withdraw() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Ready);
    env.seed(&task);

    // revise: an answered choice gets a new answer from cos.
    raise_decision(&env, task.id, "dec-revise");
    let human = send(
        &app,
        post_admin(
            "/api/v1/decisions/dec-revise/answer",
            &json!({"option": "vault"}),
        ),
    )
    .await;
    assert_eq!(human.status.as_u16(), 200, "{}", human.text());
    let op = run_domain(
        &env,
        "decision-revise",
        "POST",
        "/api/v1/decisions/dec-revise/revise",
        json!({"option": "manual"}),
        "decision.revise",
    )
    .await;
    assert_eq!(op["target_kind"], "decision");
    let events = env.store.events_for(task.id).expect("events");
    assert!(events.iter().any(|(_, e)| matches!(
        e,
        Event::DecisionAnswered { id, by, option, .. }
            if id == "dec-revise" && task_core::is_cos_actor(by) && option == "manual"
    )));

    // withdraw: an open decision is withdrawn by cos (the body may be omitted).
    raise_decision(&env, task.id, "dec-withdraw");
    run_domain(
        &env,
        "decision-withdraw",
        "POST",
        "/api/v1/decisions/dec-withdraw/withdraw",
        json!({"reason": "不要になった"}),
        "decision.withdraw",
    )
    .await;
    let events = env.store.events_for(task.id).expect("events");
    assert!(events.iter().any(|(_, e)| matches!(
        e,
        Event::DecisionWithdrawn { id, reason } if id == "dec-withdraw" && reason.starts_with("cos:")
    )));
    // A second withdraw is a domain conflict: 409, recorded as rejected, no new event.
    let (thread, _, bearer) = cos_bearer(&env, "decision-withdraw-again");
    let again = send(
        &app,
        post_json_with(
            OPS,
            &op_body(
                "again",
                "POST",
                "/api/v1/decisions/dec-withdraw/withdraw",
                json!(null),
            ),
            &[("authorization", &bearer)],
        ),
    )
    .await;
    assert_eq!(again.status.as_u16(), 409, "{}", again.text());
    let row = env
        .store
        .cos_operation_find(&thread, "again")
        .expect("lookup")
        .expect("row");
    assert_eq!(row.state, "rejected");
    assert_eq!(audit_events(&env, &row.id).len(), 1);
}

#[tokio::test]
async fn cos_ops_mutations_task_gate_actions() {
    let env = admin_env();
    for (key, kind, status, suffix, body, action, expected) in [
        (
            "task-accept",
            TaskKind::Execute,
            Status::Draft,
            "accept",
            json!({}),
            "task.accept",
            Status::Ready,
        ),
        (
            "task-approve",
            TaskKind::Execute,
            Status::Draft,
            "approve",
            json!({}),
            "task.approve",
            Status::Ready,
        ),
        (
            "task-reject",
            TaskKind::Approval,
            Status::Ready,
            "reject",
            json!({"note":"no"}),
            "task.reject",
            Status::Failed,
        ),
        (
            "task-cancel",
            TaskKind::Execute,
            Status::Ready,
            "cancel",
            json!({}),
            "task.cancel",
            Status::Cancelled,
        ),
    ] {
        let task = new_task(kind, status);
        env.seed(&task);
        let path = format!("/api/v1/tasks/{}/{suffix}", task.id);
        let operation = run_domain(&env, key, "POST", &path, body, action).await;
        assert_eq!(operation["state"], "applied", "{key}: {operation}");
        assert_eq!(
            env.store
                .get(task.id)
                .expect("task lookup")
                .expect("task")
                .status,
            expected
        );
    }
}

#[tokio::test]
async fn cos_ops_mutations_task_rereview() {
    let env = admin_env();
    let mut task = new_task(TaskKind::Execute, Status::Done);
    task.acceptance = vec![Criterion {
        text: "review result".into(),
        check: Check::Reviewer,
    }];
    env.seed(&task);
    let path = format!("/api/v1/tasks/{}/rereview", task.id);
    let operation = run_domain(
        &env,
        "task-rereview",
        "POST",
        &path,
        json!({"expected_status":"done"}),
        "task.rereview",
    )
    .await;
    assert_eq!(operation["state"], "applied");
    assert_eq!(
        env.store.get(task.id).expect("task").expect("row").status,
        Status::Reviewing
    );
}

/// 同 ADR D4 付記: reviewer 条件の無い（決定的 check だけの）task も、reviewing で再同期が止まっていれば
/// 人の `POST /tasks/{id}/rereview` で再開できる（2xx、遷移なし）。task 詳細の操作にも `rereview` が出る。
#[tokio::test]
async fn task_rereview_resumes_a_halted_review_without_a_reviewer_criterion() {
    let env = admin_env();
    let app = env.router();
    let mut task = new_task(TaskKind::Execute, Status::Reviewing);
    task.acceptance = vec![Criterion {
        text: "tests pass".into(),
        check: Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
    }];
    env.seed(&task);
    env.store
        .append_event(
            task.id,
            &Event::ReviewResyncHalted {
                review_run: "review-1".into(),
                repo_id: task_core::RepoId::new(),
                reviewed_sha: "a".repeat(40),
                target_sha: "b".repeat(40),
                resyncs: 3,
            },
        )
        .expect("halt");
    let detail = send(&app, get_admin(&format!("/api/v1/tasks/{}", task.id))).await;
    assert_eq!(detail.status.as_u16(), 200, "{}", detail.text());
    assert!(
        detail.json()["actions"]
            .as_array()
            .expect("actions")
            .iter()
            .any(|a| a == "rereview"),
        "{}",
        detail.text()
    );
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/rereview", task.id),
            &json!({"expected_status":"reviewing"}),
        ),
    )
    .await;
    assert!(resp.status.is_success(), "{} {}", resp.status, resp.text());
    assert_eq!(resp.json()["reason"], "review_resync_resumed");
    assert_eq!(
        env.store.get(task.id).expect("task").expect("row").status,
        Status::Reviewing
    );
    let events: Vec<Event> = env
        .store
        .events_for(task.id)
        .expect("events")
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    assert!(events.iter().any(|e| matches!(
        e,
        Event::ReviewResyncResumed { reason, .. } if reason == "human"
    )));
}

/// ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse D4: reviewing で再同期が上限で止まっている task の
/// `rereview` は遷移せず `ReviewResyncResumed{human}` を残す（受信箱の `review_resync_halted` が委ねる操作）。
#[tokio::test]
async fn cos_ops_mutations_task_rereview_resumes_halted_review() {
    let env = admin_env();
    let mut task = new_task(TaskKind::Execute, Status::Reviewing);
    task.acceptance = vec![Criterion {
        text: "review result".into(),
        check: Check::Reviewer,
    }];
    env.seed(&task);
    let repo_id = task_core::RepoId::new();
    env.store
        .append_event(
            task.id,
            &Event::ReviewResyncHalted {
                review_run: "review-1".into(),
                repo_id,
                reviewed_sha: "a".repeat(40),
                target_sha: "b".repeat(40),
                resyncs: 3,
            },
        )
        .expect("halt");
    let path = format!("/api/v1/tasks/{}/rereview", task.id);
    let operation = run_domain(
        &env,
        "task-rereview-resume",
        "POST",
        &path,
        json!({"expected_status":"reviewing"}),
        "task.rereview",
    )
    .await;
    assert_eq!(operation["state"], "applied");
    assert_eq!(
        env.store.get(task.id).expect("task").expect("row").status,
        Status::Reviewing
    );
    let events: Vec<Event> = env
        .store
        .events_for(task.id)
        .expect("events")
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    assert!(events.iter().any(|e| matches!(
        e,
        Event::ReviewResyncResumed { review_run, repo_id: r, reason }
            if review_run == "review-1" && *r == repo_id && reason == "human"
    )));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::Transitioned { .. }))
    );
    assert!(task_ops::delivery::review_resync_halted(&events).is_none());
}

#[tokio::test]
async fn cos_ops_mutations_execution_decompose() {
    let env = admin_env();
    let mut task = new_task(TaskKind::Execute, Status::Ready);
    task.routing = Some(TaskRouting::default());
    env.seed(&task);
    let path = format!("/api/v1/tasks/{}/execution/decompose", task.id);
    let operation = run_domain(
        &env,
        "execution-decompose",
        "POST",
        &path,
        json!({"mode":"compound", "note":"split this work"}),
        "execution.decompose",
    )
    .await;
    assert_eq!(operation["state"], "applied");
    let updated = env.store.get(task.id).expect("task").expect("row");
    assert_eq!(
        updated
            .routing
            .expect("routing")
            .execution_hint
            .expect("hint")
            .mode,
        task_core::ExecutionMode::Compound
    );
    assert!(env
        .store
        .events_for(task.id)
        .expect("events")
        .iter()
        .any(|(_, event)| matches!(event, Event::ExecutionHintSet { source, mode: task_core::ExecutionMode::Compound, .. } if task_core::is_cos_actor(source))));
}

#[tokio::test]
async fn cos_ops_mutations_execution_plan_post_adopts_atomically() {
    let env = admin_env();
    let task = new_task(TaskKind::Execute, Status::Ready);
    env.seed(&task);
    let path = format!("/api/v1/tasks/{}/execution-plan", task.id);
    let operation = run_domain(
        &env,
        "execution-plan-post",
        "POST",
        &path,
        plan_body("b"),
        "execution.plan_adopt",
    )
    .await;
    assert_eq!(operation["state"], "applied");
    assert!(
        env.store
            .execution_plan_active(task.id)
            .expect("plan")
            .is_some()
    );
    assert_eq!(env.store.work_units_for(task.id).expect("units").len(), 2);
}

#[tokio::test]
async fn cos_ops_mutations_tree_adopt_is_audited_atomically() {
    let env = TestEnv::with(EnvOptions {
        token: Some(TOKEN.into()),
        tree_limits: task_core::TreeLimits {
            enabled: true,
            ..Default::default()
        },
        ..EnvOptions::default()
    });
    let now = time::OffsetDateTime::now_utc();
    let project = task_core::Project {
        auto_advance: false,
        slug: None,
        id: task_core::ProjectId::new(),
        title: "tree adoption".into(),
        request: "request".into(),
        status: task_core::ProjectStatus::Active,
        workspace: None,
        archived_at: None,
        paused_from: None,
        created_at: now,
        updated_at: now,
    };
    env.store.project_create(&project).expect("project");
    let mut owner = new_task(TaskKind::Execute, Status::Ready);
    owner.project_id = Some(project.id);
    env.seed(&owner);
    let mut child = new_task(TaskKind::Execute, Status::Reviewing);
    child.project_id = Some(project.id);
    env.seed(&child);
    let app = env.router();
    let spec = json!({
        "schema":"celeris.execution-plan/3", "rationale":"adopt a child",
        "stages":[{"key":"s1","kind":"implement","title":"Stage 1"}],
        "units":[{"key":"u1","stage":"s1","kind":"task","title":"Child task",
            "objective":"adopt the completed task", "acceptance":[{"text":"reviewed","check":{"type":"reviewer"}}],
            "adopt":child.id.to_string()}], "decisions":[]
    });
    let created = send(
        &app,
        post_admin(&format!("/api/v1/tasks/{}/execution-plan", owner.id), &spec),
    )
    .await;
    assert_eq!(created.status.as_u16(), 201, "{}", created.text());
    env.store
        .apply_transition(child.id, task_core::Trigger::ReviewPass, None)
        .expect("review");
    let path = format!("/api/v1/tasks/{}/tree/adopt", owner.id);
    let operation = run_domain(
        &env,
        "tree-adopt",
        "POST",
        &path,
        json!({"task_id":child.id.to_string(),"stage":"s1","unit_key":"u1"}),
        "tree.adopt",
    )
    .await;
    assert_eq!(operation["state"], "applied");
    assert_eq!(
        env.store.work_units_for(owner.id).expect("units")[0].status,
        task_core::WorkUnitStatus::Done
    );
    assert!(
        env.store
            .get(child.id)
            .expect("child")
            .expect("row")
            .tree
            .is_some()
    );
}

#[tokio::test]
async fn cos_ops_mutations_notification_reads() {
    let env = admin_env();
    let now = time::OffsetDateTime::now_utc();
    let make_notice = |source: &str| {
        env.store
            .notice_record(&NoticeEvent {
                source_key: source.into(),
                kind: NoticeKind::TaskDone,
                group_key: format!("task_done:{source}"),
                title: source.into(),
                summary: source.into(),
                project_id: None,
                task_id: None,
                target: None,
                links: vec![],
                at: now,
            })
            .expect("record notice")
            .notice_id()
    };
    let one = make_notice("cos-read-one");
    run_domain(
        &env,
        "notification-read",
        "POST",
        &format!("/api/v1/notifications/{one}/read"),
        json!({}),
        "notification.read",
    )
    .await;
    assert!(
        env.store
            .notice_get(one)
            .expect("notice")
            .expect("row")
            .read_at
            .is_some()
    );

    let _two = make_notice("cos-read-all");
    let op = run_domain(
        &env,
        "notification-read-all",
        "POST",
        "/api/v1/notifications/read-all",
        json!({"kind":"task_done"}),
        "notification.read_all",
    )
    .await;
    assert_eq!(op["result"]["marked"], 1);
}

#[tokio::test]
async fn cos_ops_mutations_task_edit_pause_resume_reopen_retry() {
    let env = admin_env();
    let ready = new_task(TaskKind::Execute, Status::Ready);
    env.seed(&ready);
    let path = format!("/api/v1/tasks/{}", ready.id);

    let op = run_domain(
        &env,
        "task-edit",
        "PATCH",
        &path,
        json!({"title": "CoS が直した題", "expected_write_paths": ["crates/x"]}),
        "task.update",
    )
    .await;
    assert_eq!(
        op["result"]["fields"],
        json!(["title", "expected_write_paths"])
    );
    let edited = env.store.get(ready.id).expect("get").expect("task");
    assert_eq!(edited.title, "CoS が直した題");
    let events = env.store.events_for(ready.id).expect("events");
    assert!(events.iter().any(|(_, e)| matches!(
        e,
        Event::Edited { fields, by } if task_core::is_cos_actor(by) && fields == &vec!["title".to_string()]
    )));

    run_domain(
        &env,
        "task-pause",
        "POST",
        &format!("{path}/pause"),
        json!({}),
        "task.pause",
    )
    .await;
    assert!(
        env.store
            .get(ready.id)
            .expect("get")
            .expect("task")
            .paused_at
            .is_some()
    );
    run_domain(
        &env,
        "task-resume",
        "POST",
        &format!("{path}/resume"),
        json!(null),
        "task.resume",
    )
    .await;
    assert!(
        env.store
            .get(ready.id)
            .expect("get")
            .expect("task")
            .paused_at
            .is_none()
    );

    let done = new_task(TaskKind::Execute, Status::Done);
    env.seed(&done);
    let op = run_domain(
        &env,
        "task-reopen",
        "POST",
        &format!("/api/v1/tasks/{}/reopen", done.id),
        json!({"expected_status": "done"}),
        "task.reopen",
    )
    .await;
    assert_eq!(op["result"]["to"], "ready");
    assert_eq!(
        env.store.get(done.id).expect("get").expect("task").status,
        Status::Ready
    );

    let failed = new_task(TaskKind::Execute, Status::Failed);
    env.seed(&failed);
    let op = run_domain(
        &env,
        "task-retry",
        "POST",
        &format!("/api/v1/tasks/{}/retry", failed.id),
        json!({"accept": true}),
        "task.retry",
    )
    .await;
    let new_id: TaskId = op["result"]["new_task_id"]
        .as_str()
        .expect("new task")
        .parse()
        .expect("ulid");
    let copy = env.store.get(new_id).expect("get").expect("copy");
    assert_eq!(copy.status, Status::Ready);
    assert_eq!(copy.title, failed.title);
}

#[tokio::test]
async fn cos_ops_mutations_execution_plan_put_replans_an_active_plan() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Draft);
    env.seed(&task);
    let path = format!("/api/v1/tasks/{}/execution-plan", task.id);
    let adopted = send(&app, post_admin(&path, &plan_body("b"))).await;
    assert_eq!(adopted.status.as_u16(), 201, "{}", adopted.text());

    let op = run_domain(
        &env,
        "plan-put",
        "PUT",
        &path,
        plan_body("b2"),
        "execution.put_plan",
    )
    .await;
    assert_eq!(op["result"]["version"], 2);
    let plan = env
        .store
        .execution_plan_active(task.id)
        .expect("plan")
        .expect("active");
    assert_eq!(plan.version, 2);
    let keys: Vec<String> = env
        .store
        .work_units_for(task.id)
        .expect("units")
        .into_iter()
        .filter(|u| u.status != task_core::WorkUnitStatus::Superseded)
        .map(|u| u.key)
        .collect();
    assert!(keys.contains(&"b2".to_string()), "{keys:?}");

    // Without an active plan the PUT would adopt a first plan: refused with a reason, no plan.
    let fresh = new_task(TaskKind::Execute, Status::Draft);
    env.seed(&fresh);
    let (thread, _, bearer) = cos_bearer(&env, "plan-put-first");
    let resp = send(
        &app,
        post_json_with(
            OPS,
            &op_body(
                "first",
                "PUT",
                &format!("/api/v1/tasks/{}/execution-plan", fresh.id),
                plan_body("b"),
            ),
            &[("authorization", &bearer)],
        ),
    )
    .await;
    let problem = assert_problem(&resp, 422, "cos_operation_not_allowed");
    assert!(
        problem["detail"]
            .as_str()
            .expect("detail")
            .contains("execution.adopt_plan")
    );
    assert!(
        env.store
            .execution_plan_active(fresh.id)
            .expect("plan")
            .is_none()
    );
    let row = env
        .store
        .cos_operation_find(&thread, "first")
        .expect("lookup")
        .expect("row");
    assert_eq!(row.state, "rejected");
}

#[tokio::test]
async fn cos_ops_mutations_knowledge_accept() {
    let env = admin_env();
    task_ops::knowledge::init(&env.knowledge_root).expect("knowledge init");
    let candidate = task_ops::knowledge::record(
        &env.knowledge_root,
        &task_ops::knowledge::RecordRequest {
            title: "fern03 の使い方".into(),
            scope: "environment".into(),
            tags: vec!["server".into()],
            sources: vec!["task:01J1".into()],
            confidence: Some(task_core::Confidence::Medium),
            body: "ssh fern03 で入る。".into(),
            path: Some("environment/servers/fern03.md".into()),
            op: None,
        },
    )
    .expect("record");
    let op = run_domain(
        &env,
        "knowledge-accept",
        "POST",
        &format!("/api/v1/knowledge/inbox/{}/accept", candidate.id),
        json!(null),
        "knowledge.accept",
    )
    .await;
    assert_eq!(op["result"]["path"], "environment/servers/fern03.md");
    assert!(
        env.knowledge_root
            .join("environment/servers/fern03.md")
            .exists()
    );
}

/// ADR-0079 付記（2026-12-09）9.: CoS の `PUT` の replan（`put_plan_audited`）は、待ちのある unit の止めを監査の行・版の
/// event と同じ transaction で書く。worker の決定 w（`needed_before: ["y"]`）に止められた y を持ち越す replan の直後
/// （dispatcher は回らない）に y は `blocked(decision)` で、止めの遷移は版の event の後、操作の `applied` の監査 event の前に
/// ある。以前は replan が y を `ready` と記録し、止めは dispatch の前の止め直しまで遅れた（既存の
/// `cos_ops_mutations_execution_plan_put_replans_an_active_plan` は決定の無い /1 の計画しか通さない）。
#[tokio::test]
async fn needed_before_hold_cos_put() {
    let env = TestEnv::with(EnvOptions {
        token: Some(TOKEN.into()),
        tree_limits: task_core::TreeLimits {
            enabled: true,
            ..Default::default()
        },
        ..EnvOptions::default()
    });
    let task = new_task(TaskKind::Execute, Status::Ready);
    env.seed(&task);
    let leaf = |key: &str| {
        json!({"key": key, "stage": "s1", "kind": "implement", "title": format!("Leaf {key}"),
            "objective": format!("Implement {key} thoroughly and completely"), "depends_on": [],
            "done_when": [format!("{key} is done")], "checks": [{"cmd": "true", "expect_exit": 0}]})
    };
    let plan = |keys: &[&str]| {
        json!({"schema": task_core::EXECUTION_PLAN_SCHEMA_V3, "rationale": "the parts are reviewed on their own",
            "stages": [{"key": "s1", "kind": "implement", "title": "Stage s1"}],
            "units": keys.iter().map(|k| leaf(k)).collect::<Vec<_>>()})
    };
    let limits = task_core::ExecutionLimits {
        tree: task_core::TreeLimits {
            enabled: true,
            ..Default::default()
        },
        ..task_core::ExecutionLimits::default()
    };
    task_ops::execution::adopt_human_plan(
        &env.store,
        task.id,
        serde_json::from_value(plan(&["x", "y"])).expect("plan"),
        limits,
        "human",
        time::OffsetDateTime::now_utc(),
    )
    .expect("adopt v1");
    env.store
        .append_event(
            task.id,
            &Event::DecisionRequested {
                decision: Box::new(DecisionRequest {
                    id: "dec-w".into(),
                    key: "w".into(),
                    kind: DecisionKind::Choice,
                    question: "which?".into(),
                    options: ["vault", "manual"]
                        .map(|k| DecisionOption {
                            key: k.into(),
                            label: k.into(),
                            consequence: None,
                        })
                        .to_vec(),
                    recommended: "vault".into(),
                    cost_of_reversal: CostOfReversal::Low,
                    cost_note: None,
                    needed_before: vec!["y".into()],
                    path: vec![DecisionPathEntry {
                        task_id: task.id,
                        title: "root".into(),
                        stage: Some("s1".into()),
                        unit: Some("x".into()),
                    }],
                    raised_by: DecisionRaisedBy {
                        task_id: task.id,
                        run_id: None,
                        origin: DecisionOrigin::Worker,
                    },
                    status: DecisionStatus::Open,
                    answer: None,
                    withdrawn_reason: None,
                }),
            },
        )
        .expect("raise w");
    task_ops::decision::hold::rehold_ready(&env.store, task.id).expect("hold y");
    let held = |env: &TestEnv| {
        let units = env.store.work_units_for(task.id).expect("units");
        let y = units.iter().find(|u| u.key == "y").expect("y").clone();
        (y.status, y.blocked_reason)
    };
    let blocked = (
        task_core::WorkUnitStatus::Blocked,
        Some(task_core::WorkUnitBlockedReason::Decision),
    );
    assert_eq!(held(&env), blocked);
    let before: i64 = common::cos_ops::db(&env)
        .query_row("SELECT MAX(seq) FROM events", [], |r| r.get(0))
        .expect("seq");

    let path = format!("/api/v1/tasks/{}/execution-plan", task.id);
    let op = run_domain(
        &env,
        "plan-put-held",
        "PUT",
        &path,
        plan(&["x", "y", "z"]),
        "execution.put_plan",
    )
    .await;
    assert_eq!(op["result"]["version"], 2);
    assert_eq!(held(&env), blocked, "y is held by the CoS replan itself");
    let conn = common::cos_ops::db(&env);
    let mut stmt = conn
        .prepare("SELECT seq, json FROM events WHERE seq > ?1 ORDER BY seq")
        .expect("prepare");
    let events: Vec<(i64, serde_json::Value)> = stmt
        .query_map([before], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))
        .expect("query")
        .map(|r| {
            let (seq, raw) = r.expect("row");
            (seq, serde_json::from_str(&raw).expect("event"))
        })
        .collect();
    let seq_of = |what: &dyn Fn(&serde_json::Value) -> bool| {
        events
            .iter()
            .filter(|(_, e)| what(e))
            .map(|(s, _)| *s)
            .collect::<Vec<_>>()
    };
    let planned = seq_of(&|e| e["type"] == "execution_planned");
    let y_moves: Vec<String> = events
        .iter()
        .filter(|(_, e)| e["type"] == "work_unit_transitioned" && e["key"] == "y")
        .map(|(_, e)| format!("{}:{}", e["to"], e["reason"]))
        .collect();
    assert_eq!(
        y_moves,
        vec![
            "\"pending\":\"replan v2\"".to_string(),
            "\"blocked\":\"decision\"".to_string()
        ]
    );
    let hold = seq_of(&|e| {
        e["type"] == "work_unit_transitioned" && e["key"] == "y" && e["reason"] == "decision"
    });
    let applied = seq_of(&|e| e["type"] == "cos_operation" && e["state"] == "applied");
    assert_eq!((planned.len(), hold.len()), (1, 1), "{events:?}");
    assert!(
        planned[0] < hold[0] && applied.iter().any(|a| *a > hold[0]),
        "plan {planned:?} < hold {hold:?} < applied {applied:?}"
    );
}
