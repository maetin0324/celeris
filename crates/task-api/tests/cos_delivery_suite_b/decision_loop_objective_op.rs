//! ADR 2026-12-16-objective-decision-loop D2・付記 A1・A2: CoS の操作 `objective.decide`
//! （`/cos/operations` → `objective_decisions` の追記と監査）、API の冪等キーの接頭辞 `objective:` の拒否、
//! API の `task.retry` の後継が自己改善の累計に数わること。LLM を呼ばない（fake の CoS run の credential）。
use crate::common;
use common::cos_ops::{audit_events, cos_run_bearer, db, issue_bearer, op_body, post_op};
use common::*;
use serde_json::{Value, json};
use task_core::chat::{
    ChatDiscussionMode, ChatOpenThreadRequest, ChatPostMessageRequest, ChatSendMode,
};
use task_core::objective_decisions as od;
use task_core::pricing::BudgetRates;
use task_core::{ProjectId, Status, Task, TaskId, TaskKind};
use task_ops::project_budget::{
    self as pb, BudgetLimits, SelfImprovementBudget, SelfImprovementCap,
};
use time::OffsetDateTime;

const DECIDE: &str = "/api/v1/objectives/decide";
const KEY: &str = "incident:nfs-git-stall";

/// 案件 CoS（か統括 CoS）の生きた run。
struct Cos {
    thread: String,
    run: String,
    bearer: String,
}

fn env() -> (TestEnv, axum::Router) {
    let env = admin_env();
    let app = env.router();
    (env, app)
}

fn cos_on(env: &TestEnv, thread: &str, key: &str) -> Cos {
    Cos {
        thread: thread.to_owned(),
        run: format!("run-{key}"),
        bearer: cos_run_bearer(env, thread, key),
    }
}

/// 案件と、その案件 CoS の run。
fn project_cos(env: &TestEnv, key: &str) -> (ProjectId, Cos) {
    let thread = project_cos_thread(&env.store, key);
    let project: ProjectId = thread.project_id.expect("project").parse().expect("id");
    // 判断の記録の試験。root の起票の門（D4 の authz-split）より後の検査を見る。
    grant_test_authority(&env.store, &project.to_string(), &["launch_root"]);
    (project, cos_on(env, &thread.id, key))
}

fn general_cos(env: &TestEnv, key: &str) -> Cos {
    let thread = env
        .store
        .cos_thread_open(
            &ChatOpenThreadRequest { project_id: None },
            OffsetDateTime::now_utc(),
        )
        .expect("general thread")
        .thread;
    cos_on(env, &thread.id, key)
}

fn decision(project: ProjectId, kind: &str, extra: Value) -> Value {
    let mut body = json!({
        "project_id": project.to_string(), "objective_key": KEY, "kind": kind,
        "reason": "NFS の git の停止が 2 回続いた",
    });
    for (k, v) in extra.as_object().expect("object") {
        body[k] = v.clone();
    }
    body
}

async fn decide(app: &axum::Router, cos: &Cos, key: &str, body: Value) -> Resp {
    post_op(app, &cos.bearer, &op_body(key, "POST", DECIDE, body)).await
}

/// 記録できた判断の id。
async fn decided(app: &axum::Router, cos: &Cos, key: &str, body: Value) -> String {
    let resp = decide(app, cos, key, body).await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let op = resp.json()["operation"].clone();
    assert_eq!(op["state"], "applied", "{op}");
    op["result"]["id"].as_str().expect("decision id").to_owned()
}

fn rows(env: &TestEnv, project: ProjectId) -> Vec<od::ObjectiveDecision> {
    od::list_for_project(&env.store, &project.to_string()).expect("rows")
}

fn all_rows(env: &TestEnv) -> i64 {
    count(env, "SELECT COUNT(*) FROM objective_decisions")
}

/// `objective.decide` の `cos_operations` の行の数（拒否は action が `rejected` になる）。
fn applied_ops(env: &TestEnv) -> i64 {
    count(
        env,
        "SELECT COUNT(*) FROM cos_operations WHERE state = 'applied' AND action = 'objective.decide'",
    )
}

fn rejected_ops(env: &TestEnv) -> i64 {
    count(
        env,
        "SELECT COUNT(*) FROM cos_operations WHERE state = 'rejected'",
    )
}

fn root(env: &TestEnv, project: ProjectId, status: Status) -> Task {
    let mut t = new_task(TaskKind::Execute, status);
    t.project_id = Some(project);
    env.seed(&t);
    t
}

#[tokio::test]
async fn decision_loop_objective_op_records_the_five_kinds() {
    let (env, app) = env();
    let (project, cos) = project_cos(&env, "five");
    let mine = root(&env, project, Status::Running);
    let cases = [
        ("integrate", json!({"refs": [mine.id.to_string()]})),
        ("adopt", json!({"fingerprints": ["root_failed:abc"]})),
        (
            "hold",
            json!({"reevaluate_when": {"kind": "evidence", "value": project.to_string()}}),
        ),
        (
            "reject",
            json!({"reevaluate_when": {"kind": "fingerprint", "value": "proposal:01M9YC2H3QCA:p2"}}),
        ),
        (
            "close",
            json!({"refs": [format!("root_done:{}", mine.id), "受け入れ条件 1: cargo test exit 0"],
                   "reevaluate_when": {"kind": "deadline", "value": "2026-12-20T00:00:00Z"}}),
        ),
    ];
    let mut ids = Vec::new();
    for (kind, extra) in &cases {
        let resp = decide(&app, &cos, kind, decision(project, kind, extra.clone())).await;
        assert_eq!(resp.status.as_u16(), 200, "{kind}: {}", resp.text());
        let op = resp.json()["operation"].clone();
        assert_eq!(op["action"], "objective.decide");
        assert_eq!(op["target_kind"], "project");
        assert_eq!(op["target_id"], project.to_string());
        assert_eq!(op["state"], "applied");
        assert_eq!(op["result"]["kind"], *kind);
        ids.push(op["result"]["id"].as_str().expect("id").to_owned());
        assert_eq!(audit_events(&env, op["id"].as_str().expect("op")).len(), 1);
    }
    let rows = rows(&env, project);
    assert_eq!(rows.iter().map(|d| d.id.clone()).collect::<Vec<_>>(), ids);
    for (row, (kind, extra)) in rows.iter().zip(&cases) {
        let e = &row.entry;
        assert_eq!(e.kind.as_str(), *kind);
        assert_eq!(e.objective_key, KEY);
        assert_eq!(e.reason, "NFS の git の停止が 2 回続いた");
        // 誰が決めたかは token の主体（本文では渡せない）。
        assert_eq!(e.decided_by, format!("cos:{}", cos.thread));
        assert_eq!(e.thread_id.as_deref(), Some(cos.thread.as_str()));
        assert_eq!(e.run_id.as_deref(), Some(cos.run.as_str()));
        let sent = |name: &str| extra.get(name).cloned().unwrap_or_else(|| json!([]));
        assert_eq!(json!(e.refs), sent("refs"));
        assert_eq!(json!(e.fingerprints), sent("fingerprints"));
        assert_eq!(
            json!(e.reevaluate_when),
            extra.get("reevaluate_when").cloned().unwrap_or(Value::Null)
        );
        // controller の状態行が無い案件でも記録できる（写す値が無い）。
        assert_eq!(row.human_epoch, None);
    }
}

#[tokio::test]
async fn decision_loop_objective_op_refuses_missing_and_bad_fields() {
    let (env, app) = env();
    let (project, cos) = project_cos(&env, "fields");
    let absent = |name: &str| {
        let mut body = decision(project, "reject", json!({}));
        body.as_object_mut().expect("object").remove(name);
        body
    };
    let cases = [
        ("project_id", absent("project_id")),
        ("objective_key", absent("objective_key")),
        ("kind", absent("kind")),
        ("reason", absent("reason")),
        (
            "reason",
            decision(project, "reject", json!({"reason": "  "})),
        ),
        ("variant", decision(project, "launch", json!({}))),
        (
            "objective_key",
            decision(project, "reject", json!({"objective_key": "task:x"})),
        ),
        ("reevaluate_when", decision(project, "hold", json!({}))),
        (
            "evidence",
            decision(
                project,
                "hold",
                json!({"reevaluate_when": {"kind": "evidence", "value": TaskId::new().to_string()}}),
            ),
        ),
        ("refs", decision(project, "close", json!({}))),
        ("refs", decision(project, "integrate", json!({}))),
        (
            "refs",
            decision(
                project,
                "integrate",
                json!({"refs": [TaskId::new().to_string()]}),
            ),
        ),
        // 主体・写す値は本文では渡せない。
        (
            "decided_by",
            decision(project, "reject", json!({"decided_by": "human:web"})),
        ),
        (
            "human_epoch",
            decision(project, "reject", json!({"human_epoch": 9})),
        ),
    ];
    for (i, (names, body)) in cases.iter().enumerate() {
        let resp = decide(&app, &cos, &format!("bad-{i}"), body.clone()).await;
        let problem = assert_problem(&resp, 422, "validation");
        let detail = problem["detail"].as_str().expect("detail");
        assert!(detail.contains(names), "{i}: {detail}");
        assert_eq!(rejected_ops(&env), i as i64 + 1, "断った監査が残る");
    }
    assert_eq!(all_rows(&env), 0);
    assert_eq!(applied_ops(&env), 0);
}

#[tokio::test]
async fn decision_loop_objective_op_appends_a_second_decision_of_the_same_key() {
    let (env, app) = env();
    let (project, cos) = project_cos(&env, "append");
    let hold = decision(
        project,
        "hold",
        json!({"reevaluate_when": {"kind": "deadline", "value": "2026-12-20T00:00:00Z"}}),
    );
    let first = decided(&app, &cos, "k1", hold.clone()).await;
    let before = rows(&env, project);
    let second = decided(&app, &cos, "k2", decision(project, "adopt", json!({}))).await;
    let after = rows(&env, project);
    assert_eq!(after.len(), 2);
    assert_eq!(after[0], before[0], "前の判断は書き換わらない");
    assert_eq!((&after[0].id, &after[1].id), (&first, &second));
    let latest = task_ops::objective_ledger::latest_by_key(&after);
    assert_eq!(latest[KEY].id, second);
    // 操作の冪等キーの再送は 1 行のまま（判断の行も監査も増えない）。
    assert_eq!(decided(&app, &cos, "k1", hold).await, first);
    assert_eq!((all_rows(&env), applied_ops(&env)), (2, 2));
}

#[tokio::test]
async fn decision_loop_objective_op_leaves_the_controller_and_its_budget_untouched() {
    let (env, app) = env();
    let (project, cos) = project_cos(&env, "controller");
    let p = project.to_string();
    let now = OffsetDateTime::now_utc();
    let at = now
        .format(&time::format_description::well_known::Rfc3339)
        .expect("rfc3339");
    let conn = db(&env);
    conn.execute(
        "INSERT INTO project_controller_state (project_id, mode, revision, human_epoch, updated_at, updated_by) \
         VALUES (?1, 'enabled', 3, 7, ?2, 'human:test')",
        [&p, &at],
    )
    .expect("state");
    conn.execute(
        "INSERT INTO project_controller_decisions (id, project_id, based_on_revision, human_epoch, \
         snapshot_sha256, request_sha256, mode, proposal_json, validation, effect_json, effect_state, \
         created_at, applied_at) VALUES ('d1', ?1, 2, 7, 's', 'r', 'enabled', '{}', 'ok', \
         '{\"kind\":\"create_root\"}', 'applied', ?2, ?2)",
        [&p, &at],
    )
    .expect("decision");
    let usage = || {
        let day = pb::day_of(now);
        pb::usage_on_day(&env.store, &p, &day, now, &BudgetRates::default()).expect("usage")
    };
    let seen = || {
        (
            env.store.project_controller_state(&p).expect("state"),
            env.store
                .project_controller_decisions(&p, None, 50)
                .expect("decisions")
                .len(),
            env.store.project_wakes_pending(&p).expect("wakes").len(),
            count(&env, "SELECT COUNT(*) FROM tasks"),
        )
    };
    let (before, used) = (seen(), usage());
    assert_eq!(
        (before.1, used.roots),
        (1, 1),
        "数える材料が 1 件ある: {used:?}"
    );
    decided(&app, &cos, "adopt", decision(project, "adopt", json!({}))).await;
    decided(
        &app,
        &cos,
        "hold",
        decision(
            project,
            "hold",
            json!({"reevaluate_when": {"kind": "evidence", "value": p}}),
        ),
    )
    .await;
    // controller の状態の行（human_epoch・revision）・判断・wake・task も、1 日の使った量も変わらない。
    assert_eq!(seen(), before);
    assert_eq!(usage(), used);
    let copied: Vec<_> = rows(&env, project).iter().map(|d| d.human_epoch).collect();
    assert_eq!(copied, [Some(7), Some(7)], "読んだ値の写し");
}

#[tokio::test]
async fn decision_loop_objective_op_and_its_audit_are_one_transaction() {
    let (env, app) = env();
    let (project, cos) = project_cos(&env, "tx");
    let conn = db(&env);
    let adopt = || decision(project, "adopt", json!({}));
    // 判断の行が書けなければ、適用した操作の監査（行・event）も残らない。断った記録だけが残る。
    conn.execute_batch(
        "CREATE TRIGGER stop_decision BEFORE INSERT ON objective_decisions \
         BEGIN SELECT RAISE(ABORT, 'decision write stopped'); END;",
    )
    .expect("trigger");
    let resp = decide(&app, &cos, "no-row", adopt()).await;
    assert_eq!(resp.status.as_u16(), 500, "{}", resp.text());
    assert_eq!((all_rows(&env), applied_ops(&env)), (0, 0));
    assert_eq!(rejected_ops(&env), 1);
    // 監査の行が書けなければ、判断の行も残らない。
    conn.execute_batch(
        "DROP TRIGGER stop_decision; \
         CREATE TRIGGER stop_audit BEFORE INSERT ON cos_operations WHEN NEW.state = 'applied' \
         BEGIN SELECT RAISE(ABORT, 'audit write stopped'); END;",
    )
    .expect("trigger");
    let resp = decide(&app, &cos, "no-audit", adopt()).await;
    assert_ne!(resp.status.as_u16(), 200, "{}", resp.text());
    assert_eq!((all_rows(&env), applied_ops(&env)), (0, 0));
    conn.execute_batch("DROP TRIGGER stop_audit;")
        .expect("drop");
    decided(&app, &cos, "both", adopt()).await;
    assert_eq!((all_rows(&env), applied_ops(&env)), (1, 1));
}

#[tokio::test]
async fn decision_loop_objective_op_general_cos_names_the_project_in_the_body() {
    let (env, app) = env();
    let (a, _) = project_cos(&env, "general-a");
    let (b, _) = project_cos(&env, "general-b");
    let general = general_cos(&env, "general");
    for (key, project) in [("a", a), ("b", b)] {
        decided(
            &app,
            &general,
            key,
            decision(project, "reject", json!({"fingerprints": [key]})),
        )
        .await;
        let rows = rows(&env, project);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].entry.fingerprints, [key]);
        assert_eq!(rows[0].entry.decided_by, format!("cos:{}", general.thread));
        assert_eq!(rows[0].entry.run_id.as_deref(), Some(general.run.as_str()));
    }
    // 無い案件には書けない。
    for (i, id) in [ProjectId::new().to_string(), "general".into()]
        .into_iter()
        .enumerate()
    {
        let mut body = decision(a, "reject", json!({}));
        body["project_id"] = json!(id);
        let resp = decide(&app, &general, &format!("none-{i}"), body).await;
        let problem = assert_problem(&resp, 422, "validation");
        assert!(
            problem["detail"]
                .as_str()
                .expect("detail")
                .contains("project_id")
        );
    }
    assert_eq!(all_rows(&env), 2);
}

/// 定期の見直しの run は統括 CoS の裏 thread（kind `review`）で走り、再評価の来た保留に答える（付記 A5 (3)）。
#[tokio::test]
async fn decision_loop_objective_op_review_run_decides_like_the_general_cos() {
    let (env, app) = env();
    let (project, _) = project_cos(&env, "review-project");
    let now = OffsetDateTime::now_utc();
    let input = env
        .store
        .cos_review_input_post("cron-cos-review:job:1", "定期見直し", now)
        .expect("review input");
    let thread = input.response.message.thread_id.clone();
    env.store
        .chat_run_claim_next(&thread, "run-review", &json!({}), now)
        .expect("claim")
        .expect("run");
    let review = Cos {
        bearer: issue_bearer(&env, &thread, "run-review", "1"),
        run: "run-review".into(),
        thread,
    };
    decided(&app, &review, "r", decision(project, "reject", json!({}))).await;
    let rows = rows(&env, project);
    assert_eq!(rows[0].entry.decided_by, format!("cos:{}", review.thread));
    assert_eq!(rows[0].entry.run_id.as_deref(), Some(review.run.as_str()));
}

#[tokio::test]
async fn decision_loop_objective_op_project_cos_decides_only_its_own_project() {
    let (env, app) = env();
    let (mine, cos) = project_cos(&env, "own");
    let (other, _) = project_cos(&env, "other");
    let resp = decide(&app, &cos, "other", decision(other, "adopt", json!({}))).await;
    assert_problem(&resp, 403, "objective_decision_forbidden");
    assert_eq!((all_rows(&env), rejected_ops(&env)), (0, 1));
    decided(&app, &cos, "mine", decision(mine, "adopt", json!({}))).await;
    assert_eq!((rows(&env, mine).len(), rows(&env, other).len()), (1, 0));
}

#[tokio::test]
async fn decision_loop_objective_op_integrate_refuses_a_task_of_another_project() {
    let (env, app) = env();
    let (project, cos) = project_cos(&env, "integrate");
    let (other, _) = project_cos(&env, "integrate-other");
    let mine = root(&env, project, Status::Running).id.to_string();
    let foreign = root(&env, other, Status::Running).id.to_string();
    let loose = new_task(TaskKind::Execute, Status::Ready);
    env.seed(&loose);
    for (i, (refs, bad)) in [
        (json!([foreign]), &foreign),
        // 自分の案件の task が混ざっていても、他の案件の task は統合先にできない。
        (json!([mine, foreign]), &foreign),
        (json!([loose.id.to_string()]), &loose.id.to_string()),
    ]
    .into_iter()
    .enumerate()
    {
        let body = decision(project, "integrate", json!({ "refs": refs }));
        let resp = decide(&app, &cos, &format!("foreign-{i}"), body).await;
        let problem = assert_problem(&resp, 422, "validation");
        let detail = problem["detail"].as_str().expect("detail");
        assert!(detail.contains(bad), "{detail}");
    }
    assert_eq!(all_rows(&env), 0);
    // 統合先の案件が同じなら、task でない参照は付けてよい。
    let body = decision(
        project,
        "integrate",
        json!({"refs": [mine, "proposal:01M9YC2H3QCA:p2"]}),
    );
    decided(&app, &cos, "own", body).await;
}

#[tokio::test]
async fn decision_loop_objective_op_runs_only_inside_the_audited_envelope() {
    let (env, app) = env();
    let (project, cos) = project_cos(&env, "direct");
    let body = decision(project, "adopt", json!({}));
    let resp = send(&app, post_admin(DECIDE, &body)).await;
    assert_problem(&resp, 403, "cos_credential_required");
    let resp = send(
        &app,
        post_json_with(DECIDE, &body, &[("authorization", &cos.bearer)]),
    )
    .await;
    assert_problem(&resp, 422, "cos_audit_context_required");
    // 書き換え・削除の操作は無い。
    let id = decided(&app, &cos, "row", body.clone()).await;
    for (i, method) in ["PUT", "PATCH", "DELETE"].into_iter().enumerate() {
        for (j, path) in [DECIDE.to_owned(), format!("/api/v1/objectives/{id}")]
            .into_iter()
            .enumerate()
        {
            let op = op_body(&format!("no-{i}-{j}"), method, &path, body.clone());
            let resp = post_op(&app, &cos.bearer, &op).await;
            assert_problem(&resp, 422, "cos_operation_not_allowed");
        }
    }
    assert_eq!(all_rows(&env), 1);
}

/// 話し合いの run（ADR 2026-11-21-chat-discussion-mode D2）は判断も記録できない。
#[tokio::test]
async fn decision_loop_objective_op_is_refused_in_a_discussion_run() {
    let (env, app) = env();
    let thread = project_cos_thread(&env.store, "discuss");
    let project: ProjectId = thread.project_id.expect("project").parse().expect("id");
    let now = OffsetDateTime::now_utc();
    env.store
        .chat_message_post(
            &thread.id,
            &ChatPostMessageRequest {
                client_message_id: "m-discuss".into(),
                text: "どう思う".into(),
                attachment_ids: vec![],
                reply_to_id: None,
                mode: ChatSendMode::Queue,
                resume_queue: false,
                discussion_mode: Some(ChatDiscussionMode::Discuss),
            },
            now,
        )
        .expect("message");
    env.store
        .chat_run_claim_next(&thread.id, "run-discuss", &json!({}), now)
        .expect("claim")
        .expect("run");
    let cos = Cos {
        bearer: issue_bearer(&env, &thread.id, "run-discuss", "1"),
        run: "run-discuss".into(),
        thread: thread.id,
    };
    let resp = decide(&app, &cos, "d", decision(project, "adopt", json!({}))).await;
    let problem = assert_problem(&resp, 403, "discussion_mode_forbidden");
    assert!(
        problem["detail"]
            .as_str()
            .expect("detail")
            .contains("objective.decide"),
        "{problem}"
    );
    assert_eq!(all_rows(&env), 0);
}

/// 付記 A1: `adopt` と root の結び付きの行は `bind_adopted_root_tx` だけが書く。API の冪等キーは接頭辞 `objective:` を名乗れない。
#[tokio::test]
async fn decision_loop_objective_op_idempotency_keys_cannot_claim_a_binding() {
    let (env, app) = env();
    let (project, cos) = project_cos(&env, "keys");
    let id = decided(&app, &cos, "adopt", decision(project, "adopt", json!({}))).await;
    let failed = root(&env, project, Status::Failed);
    let retry = format!("/api/v1/tasks/{}/retry", failed.id);
    let create = |key: &str| {
        json!({"title": "t", "objective": "o", "project_id": project.to_string(),
               "acceptance": [{"type": "artifact_exists", "name": "result.md"}],
               "idempotency_key": key})
    };
    let keys = || count(&env, "SELECT COUNT(*) FROM task_idempotency_keys");
    let tasks = count(&env, "SELECT COUNT(*) FROM tasks");
    for key in [
        od::adopted_root_key(&project.to_string(), &id),
        "objective:".to_owned(),
    ] {
        for (path, body) in [
            ("/api/v1/tasks", create(&key)),
            (retry.as_str(), json!({ "idempotency_key": key })),
        ] {
            let resp = send(&app, post_admin(path, &body)).await;
            let problem = assert_problem(&resp, 400, "bad_request");
            let detail = problem["detail"].as_str().expect("detail");
            assert!(detail.contains("objective:"), "{path}: {detail}");
            // CoS の task.create・task.retry は本文の冪等キーを受けない（今までどおり 400）。
            let op = op_body(&format!("{path}-{key}"), "POST", path, body);
            let resp = post_op(&app, &cos.bearer, &op).await;
            assert_problem(&resp, 400, "bad_request");
        }
    }
    assert_eq!(keys(), 0);
    assert_eq!(count(&env, "SELECT COUNT(*) FROM tasks"), tasks);
    // 接頭辞でなければ今までどおり使える。
    let resp = send(&app, post_admin("/api/v1/tasks", &create("objective-1"))).await;
    assert_eq!(resp.status.as_u16(), 201, "{}", resp.text());
    assert_eq!(keys(), 1);
}

// ---- 付記 A2: API の task.retry の後継が累計に数わる ----

/// `attempts`・`concurrent` の上限での判定（費用の上限には当たらない値）。
fn within(
    env: &TestEnv,
    project: ProjectId,
    attempts: u32,
    concurrent: u32,
) -> SelfImprovementBudget {
    let limits = BudgetLimits {
        self_improvement_max_usd_total_micros: Some(1_000_000_000),
        self_improvement_max_attempts: Some(attempts),
        self_improvement_max_concurrent: Some(concurrent),
        ..BudgetLimits::default()
    };
    pb::self_improvement_within(
        &env.store,
        &limits,
        &project.to_string(),
        OffsetDateTime::now_utc(),
        &BudgetRates::default(),
    )
    .expect("within")
}

/// API で `adopt` を記録し、失敗した root をその判断に結ぶ。
async fn adopted_failed_root(
    env: &TestEnv,
    app: &axum::Router,
    cos: &Cos,
    project: ProjectId,
) -> Task {
    let id = decided(app, cos, "adopt", decision(project, "adopt", json!({}))).await;
    let root = root(env, project, Status::Failed);
    let bound = env
        .store
        .write_tx::<_, od::ObjectiveError, _>(|tx| {
            od::bind_adopted_root_tx(tx, &id, &root, "h", OffsetDateTime::now_utc())
        })
        .expect("bind");
    assert_eq!(bound, od::AdoptedRootBinding::Bound);
    root
}

/// 集合の `(後継を含むか, 試行数, 同時実行枠)`。
fn lineage(env: &TestEnv, project: ProjectId, task: TaskId) -> (bool, u32, u32) {
    let l = od::adopted_lineage(&db(env), &project.to_string()).expect("lineage");
    (l.contains(task), l.root_count(), l.open_root_count())
}

fn assert_successor_counts(env: &TestEnv, project: ProjectId, successor: &str) {
    use SelfImprovementBudget::{Exceeded, Within};
    let successor: TaskId = successor.parse().expect("task id");
    assert_eq!(lineage(env, project, successor), (true, 2, 1));
    assert_eq!(within(env, project, 3, 2), Within);
    assert_eq!(
        within(env, project, 2, 2),
        Exceeded(SelfImprovementCap::Attempts),
        "後継 1 つが 1 試行"
    );
    assert_eq!(
        within(env, project, 3, 1),
        Exceeded(SelfImprovementCap::Concurrent),
        "走る後継が枠を使う"
    );
}

#[tokio::test]
async fn decision_loop_budget_retry_api_counts_the_successor_of_a_cos_retry() {
    let (env, app) = env();
    let (project, cos) = project_cos(&env, "retry-cos");
    let first = adopted_failed_root(&env, &app, &cos, project).await;
    assert_eq!(lineage(&env, project, first.id), (true, 1, 0));
    assert_eq!(within(&env, project, 2, 1), SelfImprovementBudget::Within);
    // CoS の token は `/cos/operations` を通す（直接の POST は監査の文脈が無いので 422）。
    let op = op_body(
        "retry",
        "POST",
        &format!("/api/v1/tasks/{}/retry", first.id),
        json!({"accept": true}),
    );
    let resp = post_op(&app, &cos.bearer, &op).await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    let result = resp.json()["operation"]["result"].clone();
    assert_successor_counts(
        &env,
        project,
        result["new_task_id"].as_str().expect("new task"),
    );
}

#[tokio::test]
async fn decision_loop_budget_retry_api_counts_the_successor_of_a_person_retry() {
    let (env, app) = env();
    let (project, cos) = project_cos(&env, "retry-person");
    let first = adopted_failed_root(&env, &app, &cos, project).await;
    let resp = send(
        &app,
        post_admin(
            &format!("/api/v1/tasks/{}/retry", first.id),
            &json!({"accept": true, "idempotency_key": "person-retry-1"}),
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 201, "{}", resp.text());
    assert_successor_counts(
        &env,
        project,
        resp.json()["task_id"].as_str().expect("new task"),
    );
}
