//! 閉じる操作で token の主体・epoch・監査と配送/event の原子性を守る。
//! 既存の API 試験はこの配送の操作を呼ばず、拒否や監査失敗時の部分書き込みを検出できない。
mod common;
use common::cos_ops::*;
use common::*;
use serde_json::json;
use task_core::{Delivery, Event, ProjectId, RepoId, Status, Task, TaskKind};
use time::OffsetDateTime;
fn delivery(task: &Task) -> Delivery {
    serde_json::from_value(serde_json::json!({
        "task_id": task.id, "project_id": task.project_id.unwrap_or_default(), "repo_id": RepoId::new(),
        "repo":"example", "branch":"feature", "base":"base", "head":"head",
        "default_branch":"main", "department":"engineering", "review_run":"review-1", "worker_run":"worker-1",
        "criterion_idx":0, "decision":true, "state":"blocked", "detail":"gate failed", "release":"failed-release",
        "prepare_pid":null, "notification":null,
        "prepare_failure": {"head":"head", "release":"failed-release", "at":"2026-12-12T00:00:00Z"}
    })).unwrap()
}

fn setup() -> (TestEnv, axum::Router, Task, String) {
    let env = TestEnv::with(EnvOptions {
        token: Some(TOKEN.into()),
        extra_tokens: vec![task_api::ApiToken::new(
            task_api::Principal::Operator {
                name: "test-op".into(),
            },
            "op-token",
        )],
        ..Default::default()
    });
    let thread = project_cos_thread(&env.store, "prepare-failure");
    let project: ProjectId = thread.project_id.as_ref().unwrap().parse().unwrap();
    env.store
        .project_controller_set_mode(
            &project.to_string(),
            task_core::project_wake::ControllerMode::Shadow,
            None,
            TEST_ACTOR,
            OffsetDateTime::now_utc(),
        )
        .unwrap();
    let mut task = new_task(TaskKind::Execute, Status::Done);
    task.project_id = Some(project);
    env.store.insert(&task).unwrap();
    env.store.delivery_save(None, &delivery(&task)).unwrap();
    let app = task_api::router(env.state.clone());
    (env, app, task, thread.id)
}
fn path(task: &Task) -> String {
    format!(
        "/api/v1/tasks/{}/delivery/prepare-failure/failed-release/close",
        task.id
    )
}
fn epoch(env: &TestEnv, task: &Task) -> i64 {
    env.store
        .project_controller_state(&task.project_id.unwrap().to_string())
        .unwrap()
        .unwrap()
        .human_epoch
}
fn closed_events(env: &TestEnv, task: &Task) -> Vec<Event> {
    env.store
        .events_for(task.id)
        .unwrap()
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| matches!(e, Event::DeliveryPrepareFailureClosed { .. }))
        .collect()
}
#[tokio::test]
async fn prepare_failure_inbox_route_checks_400_409_and_token_epoch() {
    for (token, by, bump) in [
        (TOKEN, "human:test", 1),
        ("op-token", "operator:test-op", 0),
    ] {
        let (env, app, task, _) = setup();
        let post = |body: &serde_json::Value| {
            post_json_with(
                &path(&task),
                body,
                &[("authorization", &format!("Bearer {token}"))],
            )
        };
        let bad = send(&app, post(&json!({"reason":"dismissed", "note":"  "}))).await;
        assert_eq!(bad.status.as_u16(), 400, "{}", bad.text());
        let wrong = send(
            &app,
            post_json_with(
                &path(&task).replace("failed-release", "different"),
                &json!({"reason":"wait_release"}),
                &[("authorization", &format!("Bearer {token}"))],
            ),
        )
        .await;
        assert_eq!(wrong.status.as_u16(), 409, "{}", wrong.text());
        assert!(closed_events(&env, &task).is_empty());
        assert_eq!(epoch(&env, &task), 0);
        let ok = send(
            &app,
            post(&json!({"reason":"dismissed", "note":"手動で処理済み"})),
        )
        .await;
        assert_eq!(ok.status.as_u16(), 200, "{}", ok.text());
        assert_eq!(epoch(&env, &task), bump);
        let events = closed_events(&env, &task);
        assert_eq!(events.len(), 1);
        assert!(
            matches!(&events[0],Event::DeliveryPrepareFailureClosed {by: actor, note:Some(note), ..} if actor == by && note == "手動で処理済み")
        );
        let again = send(&app, post(&json!({"reason":"wait_release"}))).await;
        assert_eq!(again.status.as_u16(), 409, "{}", again.text());
        assert_eq!(epoch(&env, &task), bump);
        assert_eq!(closed_events(&env, &task).len(), 1);
    }
}
#[tokio::test]
async fn prepare_failure_inbox_cos_dispatch_is_audited_without_epoch() {
    let (env, app, task, thread) = setup();
    let bearer = cos_run_bearer(&env, &thread, "close");
    let operation =
        |key, body| with_basis(op_body(key, "POST", &path(&task), body), task_scope_basis());
    let bad = post_op(
        &app,
        &bearer,
        &operation("bad", json!({"reason":"dismissed","note":""})),
    )
    .await;
    assert_eq!(bad.status.as_u16(), 400, "{}", bad.text());
    assert!(
        env.store
            .delivery_get(task.id)
            .unwrap()
            .unwrap()
            .open_prepare_failure()
            .is_some()
    );
    assert!(closed_events(&env, &task).is_empty());
    let ok = post_op(
        &app,
        &bearer,
        &operation("ok", json!({"reason":"wait_release"})),
    )
    .await;
    assert_eq!(ok.status.as_u16(), 200, "{}", ok.text());
    assert_eq!(epoch(&env, &task), 0);
    let events = closed_events(&env, &task);
    assert_eq!(events.len(), 1);
    assert!(
        matches!(&events[0],Event::DeliveryPrepareFailureClosed {by,..} if by == &format!("cos:{thread}"))
    );
    assert!(
        env.store
            .delivery_get(task.id)
            .unwrap()
            .unwrap()
            .open_prepare_failure()
            .is_none()
    );
    let conn = db(&env);
    let count: i64 = conn
        .query_row(
            "SELECT count(*) FROM cos_operations WHERE target_id=?1 AND state='applied'",
            [task.id.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}
#[tokio::test]
async fn prepare_failure_inbox_cos_audit_failure_rolls_back_delivery_and_event() {
    let (env, app, task, thread) = setup();
    let bearer = cos_run_bearer(&env, &thread, "rollback");
    db(&env).execute_batch("CREATE TRIGGER fail_close_audit BEFORE INSERT ON cos_operations WHEN NEW.state='applied' BEGIN SELECT RAISE(ABORT,'injected audit failure'); END;").unwrap();
    let body = with_basis(
        op_body(
            "rollback",
            "POST",
            &path(&task),
            json!({"reason":"wait_release"}),
        ),
        task_scope_basis(),
    );
    let result = post_op(&app, &bearer, &body).await;
    assert_eq!(result.status.as_u16(), 500, "{}", result.text());
    assert!(
        env.store
            .delivery_get(task.id)
            .unwrap()
            .unwrap()
            .open_prepare_failure()
            .is_some()
    );
    assert!(closed_events(&env, &task).is_empty());
    assert_eq!(epoch(&env, &task), 0);
}

/// 受信箱の回答は native の route を通り、主体を保持する。
/// 既存の直呼び試験だけでは delegated_request の写しの誤りを検出できない。
#[tokio::test]
async fn prepare_failure_inbox_human_answers_delegate_to_close_route() {
    for (option, reason, note) in [
        (
            "wait_release",
            task_core::delivery::PrepareFailureCloseReason::WaitRelease,
            None,
        ),
        (
            "close",
            task_core::delivery::PrepareFailureCloseReason::Dismissed,
            Some("手で処理した"),
        ),
    ] {
        let (env, app, task, _) = setup();
        let id = format!("delivery_prepare_failed-{}-failed-release", task.id);
        let path = format!("/api/v1/inbox/items/{id}/answer");
        let bad = send(&app, post_admin(&path, &json!({"option":"close"}))).await;
        assert_eq!(bad.status.as_u16(), 400, "{}", bad.text());
        assert!(closed_events(&env, &task).is_empty());
        let ok = send(
            &app,
            post_admin(&path, &json!({"option":option,"note":note})),
        )
        .await;
        assert_eq!(ok.status.as_u16(), 200, "{}", ok.text());
        assert_eq!(epoch(&env, &task), 1);
        let events = closed_events(&env, &task);
        assert_eq!(events.len(), 1);
        assert!(
            matches!(&events[0], Event::DeliveryPrepareFailureClosed {by, reason: actual, note: actual_note,..} if by == "human:test" && *actual == reason && actual_note.as_deref() == note)
        );
        assert!(
            env.store
                .delivery_get(task.id)
                .unwrap()
                .unwrap()
                .open_prepare_failure()
                .is_none()
        );
    }
}

/// CoS resolve も共通の写しから登録済みの close 操作に入る。未回答の observe は許可しない。
#[tokio::test]
async fn prepare_failure_inbox_cos_resolve_answers_and_refuses_observe() {
    let (env, app, task, thread) = setup();
    let id = format!("delivery_prepare_failed-{}-failed-release", task.id);
    let now = OffsetDateTime::now_utc();
    let source = task_core::chat::triage::CosTriageSource {
        source_kind: "delivery_prepare_failed".into(),
        source_key: id,
        source_revision: "r1".into(),
        source_event_id: None,
        operation_id: None,
        summary: "準備の再失敗".into(),
        detail: String::new(),
        policy_version: "5".into(),
        task_id: Some(task.id.to_string()),
    };
    env.store
        .cos_triage_ingest_batch("delivery_prepare_failed", "w1", &[source], now)
        .unwrap();
    let claim = env
        .store
        .cos_triage_claim(&thread, "triage-prepare", now)
        .unwrap()
        .unwrap();
    let bearer = task_api::cos::issue_run_bearer(
        &env.store,
        &thread,
        "triage-prepare",
        time::Duration::hours(1),
    )
    .unwrap();
    env.store
        .chat_run_record_policy("triage-prepare", "5", "test")
        .unwrap();
    let token = format!("Bearer {bearer}");
    let path = format!("/api/v1/cos/inbox/{}/resolve", claim.item_ids[0]);
    let observe = send(&app, post_json_with(&path, &json!({"idempotency_key":"observe", "expected_revision":"r1", "outcome":"observe", "reason":"確認", "policy_version":"5"}), &[("authorization",token.as_str())])).await;
    assert_eq!(observe.status.as_u16(), 422, "{}", observe.text());
    assert!(closed_events(&env, &task).is_empty());
    let answer = send(&app, post_json_with(&path, &json!({"idempotency_key":"answer", "expected_revision":"r1", "outcome":"answer", "reason":"後の release に任せる", "policy_version":"5", "confidence":0.95, "answer":{"option":"wait_release"}, "basis":task_scope_basis()}), &[("authorization",token.as_str())])).await;
    assert_eq!(answer.status.as_u16(), 200, "{}", answer.text());
    assert_eq!(
        answer.json()["operation"]["action"],
        "delivery.prepare_failure_close",
        "{}",
        answer.text()
    );
    assert_eq!(answer.json()["item"]["state"], "answered");
    assert_eq!(epoch(&env, &task), 0);
    let events = closed_events(&env, &task);
    assert_eq!(events.len(), 1);
    assert!(
        matches!(&events[0], Event::DeliveryPrepareFailureClosed {by,..} if by == &format!("cos:{thread}"))
    );
    assert!(
        env.store
            .delivery_get(task.id)
            .unwrap()
            .unwrap()
            .open_prepare_failure()
            .is_none()
    );
}
