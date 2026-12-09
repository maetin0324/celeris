//! ADR-0072 D14（Phase E2）/ D17（Phase E4/E4b）/ D19（Phase E5）: `POST`/`GET
//! /tasks/{id}/execution-plan`、`GET /tasks/{id}/execution`、`GET /metrics/execution`。
//!
//! 見るもの: 正常系（採用され、WorkUnit が pending/ready に分かれる）、管理系であること
//! （トークン必須）、404（タスクが無い）、422（D14 の検証エラー: 循環・重複・件数・key）、
//! 409（既に active な計画がある）、replan 後の `versions`（Phase E4b 項目4。E4 では
//! `task_ops::execution::replan` と `execution_plan_list` の単体テストでしか確認していなかった
//! HTTP 経路）、`GET /tasks/{id}/execution` の gate・plan・metrics（Phase E5）、
//! `GET /metrics/execution` の集計・フィルタ（Phase E5）。

mod common;

use common::*;
use serde_json::{Value, json};
use task_core::{Event, Status, TaskKind};

fn plan_body() -> Value {
    json!({
        "schema": "celeris.execution-plan/1",
        "rationale": "3 段階の直列計画",
        "work_units": [
            {"key": "a", "kind": "implement", "title": "A", "objective": "do A thoroughly and well"},
            {"key": "b", "kind": "implement", "title": "B", "objective": "do B thoroughly and well", "depends_on": ["a"]},
            {"key": "c", "kind": "implement", "title": "C", "objective": "do C thoroughly and well", "depends_on": ["b"]}
        ]
    })
}

#[tokio::test]
async fn adopting_a_plan_creates_ready_and_pending_work_units() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Draft);
    env.seed(&task);

    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution-plan", task.id),
            &plan_body(),
        ),
    )
    .await;
    assert_eq!(resp.status, 201, "{}", resp.text());
    let body = resp.json();
    assert_eq!(body["version"], 1);
    assert_eq!(body["origin"], "human");
    assert_eq!(body["status"], "active");
    let work_units = body["work_units"].as_array().expect("work_units");
    assert_eq!(work_units.len(), 3);
    assert_eq!(work_units[0]["key"], "a");
    assert_eq!(work_units[0]["status"], "ready");
    assert_eq!(work_units[1]["key"], "b");
    assert_eq!(work_units[1]["status"], "pending");

    let got = send(
        &app,
        get_admin(&format!("/api/v1/tasks/{}/execution-plan", task.id)),
    )
    .await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(got.json()["id"], body["id"]);
}

#[tokio::test]
async fn posting_without_a_token_is_unauthorized() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Draft);
    env.seed(&task);

    let req = post_json_with(
        &format!("/api/v1/tasks/{}/execution-plan", task.id),
        &plan_body(),
        &[],
    );
    let resp = send(&app, req).await;
    assert_eq!(resp.status, 401, "{}", resp.text());
}

#[tokio::test]
async fn posting_to_an_unknown_task_is_not_found() {
    let env = admin_env();
    let app = env.router();
    let missing = task_core::TaskId::new();
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{missing}/execution-plan"),
            &plan_body(),
        ),
    )
    .await;
    assert_eq!(resp.status, 404, "{}", resp.text());
}

#[tokio::test]
async fn getting_a_task_without_a_plan_is_not_found() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Draft);
    env.seed(&task);
    let resp = send(
        &app,
        get_admin(&format!("/api/v1/tasks/{}/execution-plan", task.id)),
    )
    .await;
    assert_eq!(resp.status, 404, "{}", resp.text());
}

#[tokio::test]
async fn a_cyclic_plan_is_rejected_with_422() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Draft);
    env.seed(&task);
    let cyclic = json!({
        "schema": "celeris.execution-plan/1",
        "rationale": "bad",
        "work_units": [
            {"key": "a", "kind": "implement", "title": "A", "objective": "do A", "depends_on": ["b"]},
            {"key": "b", "kind": "implement", "title": "B", "objective": "do B", "depends_on": ["a"]}
        ]
    });
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution-plan", task.id),
            &cyclic,
        ),
    )
    .await;
    assert_eq!(resp.status, 422, "{}", resp.text());
}

/// ADR-0079 D2（Phase R1a）: `[execution.tree] enabled = false`（既定）では、人が書いた
/// `celeris.execution-plan/3` も 422 で拒否され、理由（有効にする設定）が本文に出る。計画は作られない。
#[tokio::test]
async fn a_v3_plan_is_rejected_with_422_while_the_tree_is_disabled() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Draft);
    env.seed(&task);
    let v3: Value = serde_json::from_str(include_str!(
        "../../task-core/testdata/execution-plan/v3-browser.json"
    ))
    .unwrap_or_default();
    let resp = send(
        &app,
        post_admin(&format!("/api/v1/tasks/{}/execution-plan", task.id), &v3),
    )
    .await;
    assert_eq!(resp.status, 422, "{}", resp.text());
    assert!(
        resp.text().contains("[execution.tree] enabled = true"),
        "{}",
        resp.text()
    );
    let resp = send(
        &app,
        get_admin(&format!("/api/v1/tasks/{}/execution-plan", task.id)),
    )
    .await;
    assert_eq!(resp.status, 404, "{}", resp.text());
}

#[tokio::test]
async fn a_plan_with_an_unknown_harness_field_is_rejected_and_duplicate_keys_are_rejected() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Draft);
    env.seed(&task);
    let duplicate_keys = json!({
        "schema": "celeris.execution-plan/1",
        "rationale": "bad",
        "work_units": [
            {"key": "a", "kind": "implement", "title": "A", "objective": "do A"},
            {"key": "a", "kind": "implement", "title": "A2", "objective": "do A again"}
        ]
    });
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution-plan", task.id),
            &duplicate_keys,
        ),
    )
    .await;
    assert_eq!(resp.status, 422, "{}", resp.text());

    // `assignee`/`tier`/`model` の欄は `deny_unknown_fields` で JSON の時点で拒否される（400。
    // D14 が要求するのは「schema 違反になる」ことで、拒否そのものは JSON parse の 400 でも
    // 満たされる。ドメインの検証エラー（循環・重複・件数）は 422。
    let mut with_assignee = plan_body();
    with_assignee["work_units"][0]["assignee"] = json!("someone");
    let resp2 = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution-plan", task.id),
            &with_assignee,
        ),
    )
    .await;
    assert_eq!(resp2.status, 400, "{}", resp2.text());
}

#[tokio::test]
async fn a_second_plan_for_the_same_task_is_rejected_with_409() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Draft);
    env.seed(&task);
    let first = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution-plan", task.id),
            &plan_body(),
        ),
    )
    .await;
    assert_eq!(first.status, 201, "{}", first.text());
    let second = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution-plan", task.id),
            &plan_body(),
        ),
    )
    .await;
    assert_eq!(second.status, 409, "{}", second.text());
}

/// ADR-0072 D17（Phase E4b 項目4）: replan（`POST` は新規採用専用で 409 を返すので、
/// `task_ops::execution::replan` を dispatcher の `on_planner_finished` と同じ経路で直接呼ぶ）の後、
/// `GET /tasks/{id}/execution-plan` の本体は最新の `active` な版を返し、`versions` に v1
/// （`superseded`）と v2（`active`）が並ぶ。`Event::ExecutionPlanned.supersedes` で v1 の
/// plan_id を指していることも events から確認する（D17「版の履歴が監査できる」）。
#[tokio::test]
async fn getting_a_replanned_task_returns_the_active_version_with_both_versions_listed() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Draft);
    env.seed(&task);

    let v1_resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution-plan", task.id),
            &plan_body(),
        ),
    )
    .await;
    assert_eq!(v1_resp.status, 201, "{}", v1_resp.text());
    let v1 = v1_resp.json();
    let v1_id = v1["id"].as_str().expect("v1 id").to_string();
    assert_eq!(v1["versions"].as_array().expect("versions").len(), 1);

    // v2: `a` は変えず（done ではないのでここでは変えてもよいが、変えない方が現実の replan に近い）、
    // `d` を足す（D17 が挙げる例と同じ形の「追加」）。
    let mut v2_spec = plan_body();
    v2_spec["work_units"].as_array_mut().unwrap().push(json!({
        "key": "d", "kind": "test", "title": "D", "objective": "verify everything end to end",
        "depends_on": ["c"]
    }));
    let spec: task_core::ExecutionPlanSpec =
        serde_json::from_value(v2_spec).expect("valid plan spec");
    let (v2, _diff) = task_ops::execution::replan(
        &env.store,
        task.id,
        spec,
        "replan test".to_string(),
        task_core::PlanOrigin::Planner,
        None,
        task_core::ExecutionLimits::default(),
        time::OffsetDateTime::now_utc(),
        None,
    )
    .expect("replan");
    assert_eq!(v2.version, 2);

    let got = send(
        &app,
        get_admin(&format!("/api/v1/tasks/{}/execution-plan", task.id)),
    )
    .await;
    assert_eq!(got.status, 200, "{}", got.text());
    let body = got.json();
    // 本体は最新の active（v2）。
    assert_eq!(body["id"], v2.id);
    assert_eq!(body["version"], 2);
    assert_eq!(body["status"], "active");
    assert_eq!(body["origin"], "planner");
    let work_unit_keys: Vec<&str> = body["work_units"]
        .as_array()
        .expect("work_units")
        .iter()
        .map(|w| w["key"].as_str().unwrap())
        .collect();
    assert!(
        work_unit_keys.contains(&"d"),
        "v2 で足した work unit が本体の work_units にも出る: {work_unit_keys:?}"
    );

    let versions = body["versions"].as_array().expect("versions");
    assert_eq!(versions.len(), 2, "{versions:?}");
    let ver1 = versions
        .iter()
        .find(|v| v["version"] == 1)
        .expect("v1 present");
    assert_eq!(ver1["id"], v1_id);
    assert_eq!(ver1["status"], "superseded");
    assert_eq!(ver1["origin"], "human");
    assert!(
        ver1["superseded_at"].is_string(),
        "superseded_at is set: {ver1:?}"
    );
    let ver2 = versions
        .iter()
        .find(|v| v["version"] == 2)
        .expect("v2 present");
    assert_eq!(ver2["id"], v2.id);
    assert_eq!(ver2["status"], "active");
    assert_eq!(ver2["origin"], "planner");
    assert!(
        ver2["superseded_at"].is_null(),
        "the active version has no superseded_at: {ver2:?}"
    );

    // events: `ExecutionPlanned{version: 2, supersedes: Some(v1_id), ..}` で監査できる。
    let events = env.store.events_for(task.id).expect("events");
    let supersedes_v1 = events.iter().any(|(_, e)| {
        matches!(
            e,
            Event::ExecutionPlanned {
                version: 2,
                supersedes: Some(s),
                ..
            } if s == &v1_id
        )
    });
    assert!(supersedes_v1, "{events:?}");
}

// ---- ADR-0072 D19（Phase E5）: GET /tasks/{id}/execution, GET /metrics/execution ----

fn plan_spec() -> task_core::ExecutionPlanSpec {
    serde_json::from_value(plan_body()).expect("plan spec")
}

fn gate_decision(mode: task_core::ExecutionMode) -> task_core::ExecutionGateDecision {
    task_core::ExecutionGateDecision {
        mode,
        source: task_core::GateSource::Policy,
        score: if mode == task_core::ExecutionMode::Compound {
            6
        } else {
            1
        },
        threshold: 5,
        rule_id: "test/score".to_string(),
        signals: vec![],
        policy_version: task_core::EXECUTION_GATE_POLICY_VERSION.to_string(),
        shadow: false,
        depth: None,
    }
}

#[tokio::test]
async fn task_execution_for_an_unknown_task_is_not_found() {
    let env = admin_env();
    let app = env.router();
    let missing = task_core::TaskId::new();
    let resp = send(
        &app,
        get_admin(&format!("/api/v1/tasks/{missing}/execution")),
    )
    .await;
    assert_eq!(resp.status, 404, "{}", resp.text());
}

/// 計画も gate の判定も無いタスクでも 200（metrics は既定値。D20 の「直接実行」に対応）。
#[tokio::test]
async fn task_execution_with_no_activity_returns_zeroed_metrics_and_no_plan() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Done);
    env.seed(&task);

    let resp = send(
        &app,
        get_admin(&format!("/api/v1/tasks/{}/execution", task.id)),
    )
    .await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    let body = resp.json();
    assert!(body["plan"].is_null(), "{body}");
    assert!(body["gate"].is_null(), "{body}");
    assert_eq!(body["metrics"]["work_units_total"], 0);
    assert_eq!(body["runs"].as_array().expect("runs").len(), 0);
}

/// gate と計画のあるタスク: `plan.work_units`・`versions`・`phase` が出る。
#[tokio::test]
async fn task_execution_reports_gate_plan_and_phase() {
    let env = admin_env();
    let app = env.router();
    let mut task = new_task(TaskKind::Execute, Status::Running);
    task.routing = Some(task_core::TaskRouting {
        execution: Some(gate_decision(task_core::ExecutionMode::Compound)),
        ..task_core::TaskRouting::default()
    });
    env.seed_with(
        &task,
        vec![task_core::Event::ExecutionGated {
            decision: Box::new(task.routing.as_ref().unwrap().execution.clone().unwrap()),
        }],
    );
    task_ops::execution::adopt_plan(
        &env.store,
        task.id,
        plan_spec(),
        task_core::PlanOrigin::Fixture,
        None,
        task_core::ExecutionLimits::default(),
        time::OffsetDateTime::now_utc(),
    )
    .expect("adopt_plan");

    let resp = send(
        &app,
        get_admin(&format!("/api/v1/tasks/{}/execution", task.id)),
    )
    .await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    let body = resp.json();
    assert_eq!(body["gate"]["mode"], "compound");
    let plan = &body["plan"];
    assert_eq!(plan["version"], 1);
    let work_units = plan["work_units"].as_array().expect("work_units");
    assert_eq!(work_units.len(), 3);
    let versions = plan["versions"].as_array().expect("versions");
    assert_eq!(versions.len(), 1);
    assert_eq!(body["metrics"]["work_units_total"], 3);
    assert_eq!(body["metrics"]["gate_mode"], "compound");
}

#[tokio::test]
async fn execution_metrics_rejects_an_unknown_group_by() {
    let env = admin_env();
    let app = env.router();
    let resp = send(&app, get_admin("/api/v1/metrics/execution?group_by=bogus")).await;
    assert_eq!(resp.status, 400, "{}", resp.text());
}

#[tokio::test]
async fn execution_metrics_rejects_a_malformed_since() {
    let env = admin_env();
    let app = env.router();
    let resp = send(
        &app,
        get_admin("/api/v1/metrics/execution?since=not-a-date"),
    )
    .await;
    assert_eq!(resp.status, 400, "{}", resp.text());
}

/// gate の判定分布（既定の `group_by = gate_mode`）: atomic 1 件・compound 1 件が別グループになる。
#[tokio::test]
async fn execution_metrics_groups_by_gate_mode_by_default() {
    let env = admin_env();
    let app = env.router();

    let mut atomic_task = new_task(TaskKind::Execute, Status::Done);
    atomic_task.routing = Some(task_core::TaskRouting {
        execution: Some(gate_decision(task_core::ExecutionMode::Atomic)),
        ..task_core::TaskRouting::default()
    });
    env.seed(&atomic_task);

    let mut compound_task = new_task(TaskKind::Execute, Status::Failed);
    compound_task.routing = Some(task_core::TaskRouting {
        execution: Some(gate_decision(task_core::ExecutionMode::Compound)),
        ..task_core::TaskRouting::default()
    });
    env.seed(&compound_task);

    let resp = send(&app, get_admin("/api/v1/metrics/execution")).await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    let body = resp.json();
    assert_eq!(body["group_by"], "gate_mode");
    assert_eq!(body["total_tasks"], 2);
    let groups = body["groups"].as_array().expect("groups");
    let atomic = groups
        .iter()
        .find(|g| g["key"] == "atomic")
        .expect("atomic group");
    assert_eq!(atomic["tasks"], 1);
    assert_eq!(atomic["done"], 1);
    let compound = groups
        .iter()
        .find(|g| g["key"] == "compound")
        .expect("compound group");
    assert_eq!(compound["tasks"], 1);
    assert_eq!(compound["failed"], 1);
}

/// `since` は `updated_at` で絞る（未来の `since` なら何も残らない）。
#[tokio::test]
async fn execution_metrics_since_filters_out_tasks_updated_before_it() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Done);
    env.seed(&task);

    let future = (time::OffsetDateTime::now_utc() + time::Duration::days(1))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let resp = send(
        &app,
        get_admin(&format!("/api/v1/metrics/execution?since={future}")),
    )
    .await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    assert_eq!(resp.json()["total_tasks"], 0);
}

// ---- ADR-0074 D2.4（Phase F3 途中確認）: `POST /tasks/{id}/execution/phase-gate` ----

/// 工程 `design` の後で止まった（`blocked(awaiting_human)`）Task を作る。
fn paused_task(env: &TestEnv) -> task_core::Task {
    let task = new_task(TaskKind::Execute, Status::Ready);
    env.seed(&task);
    env.store
        .apply_transition(task.id, task_core::Trigger::Dispatch, None)
        .expect("dispatch");
    env.store
        .apply_transition_with_events(
            task.id,
            task_core::Trigger::PhaseGate {
                phase: "design".into(),
            },
            vec![Event::PhaseReported {
                phase: "design".into(),
                report: Box::new(task_core::PhaseReport {
                    phase: "design".into(),
                    phase_title: "設計".into(),
                    next_phase: Some("build".into()),
                    ..Default::default()
                }),
            }],
        )
        .expect("phase gate");
    task
}

#[tokio::test]
async fn phase_gate_requires_a_token_and_awaiting_human() {
    let env = admin_env();
    let app = env.router();
    let task = paused_task(&env);
    let path = format!("/api/v1/tasks/{}/execution/phase-gate", task.id);

    let resp = send(
        &app,
        post_json_with(&path, &json!({"action": "continue"}), &[]),
    )
    .await;
    assert_eq!(resp.status, 401, "{}", resp.text());

    // 質問で止まった Task は途中確認ではない → 409。
    let asked = new_task(TaskKind::Execute, Status::Blocked);
    env.seed(&asked);
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution/phase-gate", asked.id),
            &json!({"action": "continue"}),
        ),
    )
    .await;
    assert_problem(&resp, 409, "invalid_transition");

    // `Answer` は awaiting_human の Task には 409。
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/answer", task.id),
            &json!({"answer": "go"}),
        ),
    )
    .await;
    assert_problem(&resp, 409, "invalid_transition");

    // 知らない action は 400/422（本文の検証）。
    let resp = send(&app, post_admin(&path, &json!({"action": "skip"}))).await;
    assert!(
        resp.status == 400 || resp.status == 422,
        "{} {}",
        resp.status,
        resp.text()
    );
    assert_eq!(env.status_of(task.id), Status::Blocked);
}

#[tokio::test]
async fn phase_gate_replan_without_a_note_is_422_and_continue_resumes() {
    let env = admin_env();
    let app = env.router();
    let task = paused_task(&env);
    let path = format!("/api/v1/tasks/{}/execution/phase-gate", task.id);

    let resp = send(
        &app,
        post_admin(&path, &json!({"action": "replan", "note": "  "})),
    )
    .await;
    let problem = assert_problem(&resp, 422, "validation");
    assert_eq!(problem["errors"][0]["field"], "note", "{problem}");
    assert_eq!(env.status_of(task.id), Status::Blocked);

    // 受信箱: questions ではなく attention の phase_checkpoint。
    let inbox = send(&app, get_admin("/api/v1/inbox")).await;
    assert_eq!(inbox.status, 200, "{}", inbox.text());
    let inbox = inbox.json();
    assert_eq!(inbox["questions"].as_array().map(Vec::len), Some(0));
    let item = inbox["attention"]
        .as_array()
        .and_then(|a| a.iter().find(|i| i["type"] == "phase_checkpoint"))
        .cloned()
        .expect("phase_checkpoint in attention");
    assert_eq!(item["phase"], "design");
    assert_eq!(item["next_phase"], "build");

    // Execution 節: phase = awaiting_human、途中報告つき。
    let exec = send(
        &app,
        get_admin(&format!("/api/v1/tasks/{}/execution", task.id)),
    )
    .await;
    assert_eq!(exec.status, 200, "{}", exec.text());
    let exec = exec.json();
    assert_eq!(exec["phase"], "awaiting_human", "{exec}");
    assert_eq!(exec["phase_checkpoint"]["report"]["phase_title"], "設計");

    let resp = send(
        &app,
        post_admin(&path, &json!({"action": "continue", "note": "ok"})),
    )
    .await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    let body = resp.json();
    assert_eq!(body["to"], "ready");
    assert_eq!(body["reason"], "phase_continue");
    assert_eq!(env.status_of(task.id), Status::Ready);

    // もう awaiting_human ではない → 409。
    let resp = send(&app, post_admin(&path, &json!({"action": "withdraw"}))).await;
    assert_problem(&resp, 409, "invalid_transition");
}

#[tokio::test]
async fn phase_gate_withdraw_cancels_the_task() {
    let env = admin_env();
    let app = env.router();
    let task = paused_task(&env);
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution/phase-gate", task.id),
            &json!({"action": "withdraw"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    assert_eq!(resp.json()["to"], "cancelled");
    assert_eq!(env.status_of(task.id), Status::Cancelled);
}

// ---- ADR-0079 D8（Phase R3b）: `POST /tasks/{id}/execution/plan-gate` ----

/// root の計画の承認を待つ（`blocked(awaiting_plan_approval)`）Task を作る。
fn awaiting_plan_task(env: &TestEnv) -> task_core::Task {
    let task = new_task(TaskKind::Execute, Status::Ready);
    env.seed(&task);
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
                reasons: vec!["decisions:h1".into(), "review_human:phase-2".into()],
            }],
        )
        .expect("plan gate");
    task
}

#[tokio::test]
async fn plan_gate_status_codes_and_inbox() {
    let env = admin_env();
    let app = env.router();
    let task = awaiting_plan_task(&env);
    let path = format!("/api/v1/tasks/{}/execution/plan-gate", task.id);

    // 401: トークン無し。
    let resp = send(
        &app,
        post_json_with(&path, &json!({"action": "approve"}), &[]),
    )
    .await;
    assert_eq!(resp.status, 401, "{}", resp.text());
    // 404: 無い task。
    let resp = send(
        &app,
        post_admin(
            &format!(
                "/api/v1/tasks/{}/execution/plan-gate",
                task_core::TaskId::new()
            ),
            &json!({"action": "approve"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 404, "{}", resp.text());
    // 409: 質問で止まった Task は計画の承認待ちではない。
    let asked = new_task(TaskKind::Execute, Status::Blocked);
    env.seed(&asked);
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution/plan-gate", asked.id),
            &json!({"action": "approve"}),
        ),
    )
    .await;
    assert_problem(&resp, 409, "invalid_transition");
    // 409: 承認待ちの Task に `Answer` は効かない（plan-gate を使う）。
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/answer", task.id),
            &json!({"answer": "go"}),
        ),
    )
    .await;
    assert_problem(&resp, 409, "invalid_transition");
    // 422: replan に note が無い。
    let resp = send(
        &app,
        post_admin(&path, &json!({"action": "replan", "note": " "})),
    )
    .await;
    let problem = assert_problem(&resp, 422, "validation");
    assert_eq!(problem["errors"][0]["field"], "note", "{problem}");
    // 400/422: 知らない action。
    let resp = send(&app, post_admin(&path, &json!({"action": "continue"}))).await;
    assert!(
        resp.status == 400 || resp.status == 422,
        "{} {}",
        resp.status,
        resp.text()
    );
    assert_eq!(env.status_of(task.id), Status::Blocked);

    // 受信箱: questions ではなく attention の plan_approval。
    let inbox = send(&app, get_admin("/api/v1/inbox")).await;
    assert_eq!(inbox.status, 200, "{}", inbox.text());
    let inbox = inbox.json();
    let questions: Vec<&Value> = inbox["questions"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|q| q["task"]["id"] == json!(task.id.to_string()))
                .collect()
        })
        .unwrap_or_default();
    assert!(questions.is_empty(), "{inbox}");
    let item = inbox["attention"]
        .as_array()
        .and_then(|a| a.iter().find(|i| i["type"] == "plan_approval"))
        .cloned()
        .expect("plan_approval in attention");
    assert_eq!(item["plan_id"], "plan-1");
    assert_eq!(
        item["reasons"],
        json!(["decisions:h1", "review_human:phase-2"])
    );
    assert!(
        item["task"]["actions"]
            .as_array()
            .is_some_and(|a| a.contains(&json!("plan_gate")) && !a.contains(&json!("answer"))),
        "{item}"
    );

    // Execution 節: phase = awaiting_plan_approval、理由つき。
    let exec = send(
        &app,
        get_admin(&format!("/api/v1/tasks/{}/execution", task.id)),
    )
    .await;
    assert_eq!(exec.status, 200, "{}", exec.text());
    let exec = exec.json();
    assert_eq!(exec["phase"], "awaiting_plan_approval", "{exec}");
    assert_eq!(exec["plan_approval"]["plan_id"], "plan-1");

    // 200: approve（`decision` は `action` の別名）。
    let resp = send(
        &app,
        post_admin(&path, &json!({"decision": "approve", "note": "進めて"})),
    )
    .await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    let body = resp.json();
    assert_eq!(body["to"], "ready");
    assert_eq!(body["reason"], "plan_approved");
    assert_eq!(env.status_of(task.id), Status::Ready);
    let events = env.store.events_for(task.id).expect("events");
    assert!(events.iter().any(|(_, e)| matches!(
        e,
        Event::Answered { question, answer, by }
            if question == task_ops::plan_gate::PLAN_APPROVAL_QUESTION
                && answer == "進めて"
                && by.as_deref() == Some("human:test")
    )));
    // 判断は構造化した event（自由文の worker_progress に主体を埋めない）。
    assert!(events.iter().any(|(_, e)| matches!(
        e,
        Event::PlanGateDecided { plan_id, action, by, note }
            if plan_id == "plan-1" && action == "approve" && by == "human:test"
                && note.as_deref() == Some("進めて")
    )));
    assert!(!events.iter().any(|(_, e)| matches!(
        e,
        Event::WorkerProgress { msg, .. } if msg.contains(task_ops::plan_gate::PLAN_APPROVAL_QUESTION)
    )));
    // もう承認待ちではない → 409。
    let resp = send(&app, post_admin(&path, &json!({"action": "withdraw"}))).await;
    assert_problem(&resp, 409, "invalid_transition");
}

#[tokio::test]
async fn plan_gate_replan_requests_a_planner_and_withdraw_cancels() {
    let env = admin_env();
    let app = env.router();
    let task = awaiting_plan_task(&env);
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution/plan-gate", task.id),
            &json!({"action": "replan", "note": "phase-2 を 2 つに分けて"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    assert_eq!(resp.json()["reason"], "plan_replan");
    let events = env.store.events_for(task.id).expect("events");
    assert_eq!(
        task_ops::regate::pending_replan_request(&events).as_deref(),
        Some("計画の承認で replan: phase-2 を 2 つに分けて")
    );
    assert!(events.iter().any(|(_, e)| matches!(
        e,
        Event::ExecutionHintSet { source, replan: true, .. } if source == "human:test (plan-gate)"
    )));
    assert!(events.iter().any(|(_, e)| matches!(
        e,
        Event::PlanGateDecided { action, by, .. } if action == "replan" && by == "human:test"
    )));

    let other = awaiting_plan_task(&env);
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution/plan-gate", other.id),
            &json!({"action": "withdraw"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    assert_eq!(resp.json()["to"], "cancelled");
    assert_eq!(env.status_of(other.id), Status::Cancelled);
    assert!(env.store.events_for(other.id).expect("events").iter().any(|(_, e)| matches!(
        e,
        Event::PlanGateDecided { action, by, .. } if action == "withdraw" && by == "human:test"
    )));
}

// ---- ADR-0072「Phase F6 実装時の決定」: POST /tasks/{id}/execution/decompose と retry の execution ----

fn routed_task(status: Status) -> task_core::Task {
    let mut task = new_task(TaskKind::Execute, status);
    task.routing = Some(task_core::TaskRouting {
        execution: Some(task_core::ExecutionGateDecision {
            mode: task_core::ExecutionMode::Atomic,
            source: task_core::GateSource::Hint,
            score: 3,
            threshold: 5,
            rule_id: "atomic/score".to_string(),
            signals: Vec::new(),
            policy_version: "exec-gate/1".to_string(),
            shadow: true,
            depth: None,
        }),
        execution_hint: Some(task_core::ExecutionHintSpec {
            mode: task_core::ExecutionMode::Compound,
            explicit: false,
        }),
        ..Default::default()
    });
    task
}

#[tokio::test]
async fn decompose_sets_an_explicit_compound_hint_and_clears_the_gate_decision() {
    let env = admin_env();
    let app = env.router();
    let task = routed_task(Status::Ready);
    env.seed(&task);

    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution/decompose", task.id),
            &json!({"mode": "compound", "note": "計画を作って"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    let body = resp.json();
    assert_eq!(body["mode"], "compound");
    assert_eq!(body["replan"], false);
    assert_eq!(body["previous_decision"]["rule_id"], "atomic/score");
    assert_eq!(
        body["task"]["routing"]["execution_hint"],
        json!({"mode": "compound", "explicit": true})
    );
    assert!(body["task"]["routing"].get("execution").is_none(), "{body}");

    let events = env.store.events_for(task.id).expect("events");
    assert!(events.iter().any(|(_, e)| matches!(
        e,
        Event::ExecutionHintSet { source, note, .. }
            if source == "human:test" && note.as_deref() == Some("計画を作って")
    )));

    // atomic に戻すこともできる（計画はまだ無い）。
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution/decompose", task.id),
            &json!({"mode": "atomic"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    assert_eq!(
        resp.json()["task"]["routing"]["execution_hint"],
        json!({"mode": "atomic", "explicit": true})
    );
}

#[tokio::test]
async fn decompose_refuses_running_terminal_and_out_of_scope_tasks() {
    let env = admin_env();
    let app = env.router();
    let running = routed_task(Status::Running);
    env.seed(&running);
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution/decompose", running.id),
            &json!({"mode": "compound"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 409, "{}", resp.text());

    let failed = routed_task(Status::Failed);
    env.seed(&failed);
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution/decompose", failed.id),
            &json!({"mode": "compound"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 409, "{}", resp.text());
    assert!(resp.text().contains("retry"), "{}", resp.text());

    // routing の無い旧タスクは gate の対象外（422）。
    let legacy = new_task(TaskKind::Execute, Status::Ready);
    env.seed(&legacy);
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution/decompose", legacy.id),
            &json!({"mode": "compound"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 422, "{}", resp.text());

    // 知らない mode は 400（本文の JSON が型に合わない）、トークン無しは 401、無いタスクは 404。
    let ready = routed_task(Status::Ready);
    env.seed(&ready);
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/execution/decompose", ready.id),
            &json!({"mode": "split"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 400, "{}", resp.text());
    let resp = send(
        &app,
        post_json_with(
            &format!("/api/v1/tasks/{}/execution/decompose", ready.id),
            &json!({"mode": "compound"}),
            &[],
        ),
    )
    .await;
    assert_eq!(resp.status, 401, "{}", resp.text());
    let resp = send(
        &app,
        post_admin(
            &format!(
                "/api/v1/tasks/{}/execution/decompose",
                task_core::TaskId::new()
            ),
            &json!({"mode": "compound"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 404, "{}", resp.text());
}

#[tokio::test]
async fn retry_with_execution_marks_the_copy_and_drops_the_copied_gate_decision() {
    let env = admin_env();
    let app = env.router();
    let failed = routed_task(Status::Failed);
    env.seed(&failed);
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/retry", failed.id),
            &json!({"execution": "compound"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 201, "{}", resp.text());
    let new_id: task_core::TaskId = resp.json()["task_id"]
        .as_str()
        .expect("task_id")
        .parse()
        .expect("id");
    let copy = env.store.get(new_id).expect("get").expect("some");
    assert_eq!(copy.status, Status::Ready);
    let routing = copy.routing.expect("routing");
    assert_eq!(
        routing.execution_hint,
        Some(task_core::ExecutionHintSpec {
            mode: task_core::ExecutionMode::Compound,
            explicit: true
        })
    );
    assert!(routing.execution.is_none());

    // routing の無い旧タスクに execution を書くと 422（複製もしない）。
    let legacy = new_task(TaskKind::Execute, Status::Failed);
    env.seed(&legacy);
    let before = env.store.list(None).expect("list").len();
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/retry", legacy.id),
            &json!({"execution": "compound"}),
        ),
    )
    .await;
    assert_eq!(resp.status, 422, "{}", resp.text());
    assert_eq!(env.store.list(None).expect("list").len(), before);
}

/// ADR-0079 付記「R5b-fix1」: 有効な計画がある task への `PUT` は人の replan（200、`replan` の差分付き）。done の WU の
/// spec（check）は上書きでき（`done` のまま、`work_unit_spec_overridden`）、消すのは 422。`POST` は従来どおり 409。
#[tokio::test]
async fn put_with_an_active_plan_is_a_human_replan_that_may_override_a_done_spec() {
    let env = admin_env();
    let app = env.router();
    let task = new_task(TaskKind::Execute, Status::Draft);
    env.seed(&task);
    let path = format!("/api/v1/tasks/{}/execution-plan", task.id);
    let auth = format!("Bearer {TOKEN}");
    let put = |body: &Value| put_json_with(&path, body, &[("authorization", auth.as_str())]);

    let mut v1 = plan_body();
    v1["work_units"][0]["checks"] = json!([{"cmd": "git diff --quiet 06e9a03cffe8 -- web"}]);
    let created = send(&app, put(&v1)).await;
    assert_eq!(created.status, 201, "{}", created.text());
    assert!(created.json().get("replan").is_none());

    // `a` を done にする（scheduler と同じ書き込み）。
    let a = env
        .store
        .work_units_for(task.id)
        .expect("units")
        .into_iter()
        .find(|u| u.key == "a")
        .expect("a");
    let mut done = a.clone();
    done.status = task_core::WorkUnitStatus::Done;
    env.store
        .work_unit_transition(
            task.id,
            done,
            Event::WorkUnitTransitioned {
                work_unit_id: a.id.clone(),
                key: "a".into(),
                from: a.status,
                to: task_core::WorkUnitStatus::Done,
                reason: "completed".into(),
                run_id: None,
            },
        )
        .expect("mark a done");

    // done の `a` を消す人の replan は 422（何も書かない）。
    let mut removed = v1.clone();
    removed["work_units"]
        .as_array_mut()
        .expect("array")
        .remove(0);
    removed["work_units"][0]["depends_on"] = json!([]);
    let resp = send(&app, put(&removed)).await;
    assert_eq!(resp.status, 422, "{}", resp.text());
    assert!(resp.text().contains("done work unit a"), "{}", resp.text());

    // done の `a` の check を直す人の replan は 200。
    let fixed = r#"git diff --quiet 06e9a03cffe8 -- web ":!docs/frontend/DESIGN.md""#;
    let mut v2 = v1.clone();
    v2["work_units"][0]["checks"][0]["cmd"] = json!(fixed);
    let resp = send(&app, put(&v2)).await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    let body = resp.json();
    assert_eq!(body["version"], 2);
    assert_eq!(body["origin"], "human");
    assert_eq!(body["replan"]["overridden_done"], json!(["a"]));
    let a_row = env
        .store
        .work_units_for(task.id)
        .expect("units")
        .into_iter()
        .find(|u| u.key == "a")
        .expect("a");
    assert_eq!(a_row.status, task_core::WorkUnitStatus::Done);
    assert_eq!(a_row.spec.checks[0].cmd, fixed);
    let events = env.store.events_for(task.id).expect("events");
    assert!(
        events.iter().any(|(_, e)| matches!(
            e,
            Event::WorkUnitSpecOverridden { key, plan_version: 2, changed_fields, .. }
                if key == "a" && changed_fields == &vec!["checks".to_string()]
        )),
        "{events:?}"
    );

    // `POST` は新規だけ（409）のまま。
    let second = send(&app, post_admin(&path, &v2)).await;
    assert_eq!(second.status, 409, "{}", second.text());
}
