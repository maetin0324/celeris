//! ADR 2026-12-16-objective-decision-loop D4（unit authz-split、WU gate-class）: CoS の root の起票（`parent` の無い
//! `task.create`）と下書きの開始（`task.accept`）を `goal_guard::action_class_of` が `LaunchRoot` に分類し、門の対象の
//! 案件を thread の種類や controller の mode ではなく操作の対象から決める（ADR 2026-11-04-project-controller I13 の改め）
//! ことの試験（接頭辞 `decision_loop_authz_`）。LLM を呼ばない（fake の CoS run の credential）。
//!
//! 守る不変条件: 拒否は認証済み token の主体で決まる（`api-principal-from-token`）。CoS の主体は、人の発言の引用
//! （`instructed_by`）か authority ledger の生きている `launch_root` の許可が無ければ root を起こせない。人の token は
//! 同じ本文で起こせる。受信箱の答え（推奨の選択を含む）は許可にならず、`instructed_by` にも引けない。
//! 既存の試験では検出できない理由: `project_cos_guard`・`authority_ledger` は controller が `off` でない案件の案件
//! thread だけを門に入れる前提（旧 I13）で書かれ、統括 CoS の thread・状態行の無い案件・`off` の案件の起票を見ていない。

mod common;

use common::*;
use serde_json::{Value, json};
use task_core::chat::ChatOpenThreadRequest;
use task_core::project_wake::ControllerMode;
use task_core::{Status, TaskKind};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

const WEB_TOKEN: &str = "web-token-value-authz-target";
const OPERATOR_TOKEN: &str = "operator-token-value-authz-target";
const OPS: &str = "/api/v1/cos/operations";
const POLICY: &str = "11";
/// `LaunchRoot` の拒否の code（`goal_guard::ROOT_LAUNCH_REQUIRES_HUMAN`）。
const LAUNCH_REFUSED: &str = "root_launch_requires_human";

struct Cos {
    env: TestEnv,
    app: axum::Router,
    thread: String,
    project: String,
    said: String,
    bearer: String,
}

fn human() -> Vec<(&'static str, String)> {
    vec![("authorization", format!("Bearer {WEB_TOKEN}"))]
}

async fn post_human(app: &axum::Router, path: &str, body: &Value) -> Resp {
    let h = human();
    let h: Vec<(&str, &str)> = h.iter().map(|(k, v)| (*k, v.as_str())).collect();
    send(app, post_json_with(path, body, &h)).await
}

/// 案件を 1 つ作り、`general` なら統括 CoS の thread、そうでなければその案件の thread に人が 1 回発言し、CoS の run が
/// それを取る。controller の状態行は作らない（I13 の「状態行が無い案件」）。
async fn cos_in(general: bool) -> Cos {
    let env = web_operator_env(WEB_TOKEN, OPERATOR_TOKEN);
    let app = env.router();
    let project_thread = project_cos_thread(&env.store, "pilot:authz-target");
    let project = project_thread.project_id.clone().expect("project");
    let thread = if general {
        env.store
            .cos_thread_open(
                &ChatOpenThreadRequest { project_id: None },
                OffsetDateTime::now_utc(),
            )
            .expect("general thread")
            .thread
    } else {
        project_thread
    };
    let resp = post_human(
        &app,
        &format!("/api/v1/chat/threads/{}/messages", thread.id),
        &json!({"client_message_id": "h-1", "text": "launch_root を 2 回まで許可する", "attachment_ids": [],
                "reply_to_id": null, "mode": "queue", "resume_queue": false}),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 202, "{}", resp.text());
    let said = resp.json()["message"]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let run = "run-authz-target";
    env.store
        .chat_run_claim_next(&thread.id, run, &json!({}), OffsetDateTime::now_utc())
        .expect("claim")
        .expect("run");
    let bearer = task_api::cos::issue_run_bearer(&env.store, &thread.id, run, Duration::hours(1))
        .expect("issue");
    env.store
        .chat_run_record_policy(run, POLICY, "test")
        .expect("policy");
    Cos {
        env,
        app,
        thread: thread.id,
        project,
        said,
        bearer: format!("Bearer {bearer}"),
    }
}

impl Cos {
    async fn op(
        &self,
        key: &str,
        method: &str,
        path: &str,
        body: Value,
        instructed_by: Option<&str>,
    ) -> Resp {
        let mut op = json!({
            "idempotency_key": key, "expected_revision": null, "reason": "CoS の判断",
            "policy_version": POLICY, "request": {"method": method, "path": path, "body": body},
        });
        if let Some(message) = instructed_by {
            op["instructed_by"] = json!(message);
        }
        send(
            &self.app,
            post_json_with(OPS, &op, &[("authorization", &self.bearer)]),
        )
        .await
    }

    fn root_body(&self) -> Value {
        json!({"title": "CoS が起こす root", "objective": "自己改善の続き", "project_id": self.project,
               "acceptance": [{"type": "reviewer", "text": "続きが終わる"}]})
    }

    fn sql(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(&self.env.db_path).expect("db")
    }

    fn tasks_titled(&self, title: &str) -> i64 {
        self.sql()
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE project_id = ?1 AND title = ?2",
                rusqlite::params![self.project, title],
                |r| r.get(0),
            )
            .expect("count")
    }

    fn rejected(&self) -> i64 {
        self.sql()
            .query_row(
                "SELECT COUNT(*) FROM cos_operations WHERE state = 'rejected'",
                [],
                |r| r.get(0),
            )
            .expect("count")
    }

    fn task_in_project(&self, status: Status) -> task_core::Task {
        let mut t = new_task(TaskKind::Execute, status);
        t.project_id = Some(self.project.parse().expect("pid"));
        self.env.seed(&t);
        t
    }

    fn grants(&self) -> Vec<task_core::authority::AuthorityGrant> {
        self.env
            .store
            .authority_grants(&self.project)
            .expect("grants")
    }
}

/// 統括 CoS の thread からの root の起票と下書きの開始は、対象の案件（本文の `project_id`・task の案件）の門を通る。
/// 許可も `instructed_by` も無ければ 422 で、task は作られず始まらない。
#[tokio::test]
async fn decision_loop_authz_general_thread_root_launch_is_gated() {
    let c = cos_in(true).await;
    let before = c.rejected();
    let resp = c
        .op("g-root", "POST", "/api/v1/tasks", c.root_body(), None)
        .await;
    assert_problem(&resp, 422, LAUNCH_REFUSED);
    assert_eq!(c.tasks_titled("CoS が起こす root"), 0, "no task created");
    assert_eq!(c.rejected(), before + 1, "a rejected audit row");
    let draft = c.task_in_project(Status::Draft);
    let accept = c
        .op(
            "g-accept",
            "POST",
            &format!("/api/v1/tasks/{}/accept", draft.id),
            json!({}),
            None,
        )
        .await;
    assert_problem(&accept, 422, LAUNCH_REFUSED);
    let after = c.env.store.get(draft.id).expect("get").expect("task");
    assert_eq!(after.status, Status::Draft, "the draft did not start");
    assert!(c.grants().is_empty(), "no grant was created");
}

/// 状態行の無い案件と `off` の案件の案件 CoS も、mode によらず同じ門を通る。子の起票（`parent` あり）は root ではない。
#[tokio::test]
async fn decision_loop_authz_project_without_state_or_off_is_gated() {
    let c = cos_in(false).await;
    assert!(
        c.env
            .store
            .project_controller_state(&c.project)
            .expect("state")
            .is_none(),
        "no controller state row"
    );
    let resp = c
        .op("p-none", "POST", "/api/v1/tasks", c.root_body(), None)
        .await;
    assert_problem(&resp, 422, LAUNCH_REFUSED);
    c.env
        .store
        .project_controller_set_mode(
            &c.project,
            ControllerMode::Off,
            None,
            "human:web",
            OffsetDateTime::now_utc(),
        )
        .expect("mode");
    let resp = c
        .op("p-off", "POST", "/api/v1/tasks", c.root_body(), None)
        .await;
    assert_problem(&resp, 422, LAUNCH_REFUSED);
    assert_eq!(c.tasks_titled("CoS が起こす root"), 0, "no task created");
    let parent = c.task_in_project(Status::Running);
    let mut child = c.root_body();
    child["parent"] = json!(parent.id.to_string());
    child["title"] = json!("子の task");
    let resp = c.op("p-child", "POST", "/api/v1/tasks", child, None).await;
    assert_ne!(
        resp.json()["code"].as_str(),
        Some(LAUNCH_REFUSED),
        "a child is not a root launch: {}",
        resp.text()
    );
}

/// 案件の `launch_root` の許可があれば CoS の root の起票は通り、許可の予算を 1 消費し、監査が `applied` で残る。
/// 許可は増えない。
#[tokio::test]
async fn decision_loop_authz_launch_grant_passes_and_is_consumed() {
    let c = cos_in(false).await;
    let expires = (OffsetDateTime::now_utc() + Duration::days(7))
        .format(&Rfc3339)
        .expect("format");
    let granted = post_human(
        &c.app,
        &format!("/api/v1/projects/{}/authority/grants", c.project),
        &json!({"scope": {"kind": "project", "ref": c.project}, "action_class": "launch_root",
                "source": {"kind": "human_message", "ref": c.said},
                "expires_at": expires, "budget": 2, "note": "人の発言のとおり許可する"}),
    )
    .await;
    assert_eq!(granted.status.as_u16(), 201, "{}", granted.text());
    let grant = granted.json()["id"].as_str().expect("id").to_owned();
    let resp = c
        .op("grant-root", "POST", "/api/v1/tasks", c.root_body(), None)
        .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    assert_eq!(
        resp.json()["operation"]["state"],
        "applied",
        "{}",
        resp.text()
    );
    assert_eq!(c.tasks_titled("CoS が起こす root"), 1);
    let g = c
        .env
        .store
        .authority_grant(&grant)
        .expect("get")
        .expect("grant");
    assert_eq!(g.consumed, 1, "one use of the grant");
    assert_eq!(c.grants().len(), 1, "no new grant");
    let audit = c.env.store.authority_audit(&c.project, 10).expect("audit");
    let used = audit
        .iter()
        .find(|row| row.grant_id.as_deref() == Some(grant.as_str()))
        .expect("an audit row of the grant");
    assert_eq!(used.action_class, "launch_root");
    assert!(used.allow);
    assert_eq!(used.actual_actor, format!("cos:{}", c.thread));
    assert_eq!(used.outcome_state, "applied");
}

/// 人の token（`POST /api/v1/tasks`）は、CoS の主体が断られた同じ本文で起票できる（主体で決まる）。
#[tokio::test]
async fn decision_loop_authz_human_token_passes_the_same_body() {
    let c = cos_in(true).await;
    let body = c.root_body();
    let refused = c
        .op("h-root", "POST", "/api/v1/tasks", body.clone(), None)
        .await;
    assert_problem(&refused, 422, LAUNCH_REFUSED);
    let created = post_human(&c.app, "/api/v1/tasks", &body).await;
    assert_eq!(created.status.as_u16(), 201, "{}", created.text());
    assert_eq!(c.tasks_titled("CoS が起こす root"), 1);
    assert!(c.grants().is_empty(), "the human launch made no grant");
}

/// 受信箱で人が推奨の選択肢を答えても許可は増えず、その答えを `instructed_by` に引いた起票も、引かない起票も 422。
#[tokio::test]
async fn decision_loop_authz_recommended_answer_is_not_delegation() {
    use task_core::decision::{
        CostOfReversal, DecisionKind, DecisionOption, DecisionOrigin, DecisionPathEntry,
        DecisionRaisedBy, DecisionRequest, DecisionStatus,
    };
    let c = cos_in(false).await;
    let task = c.task_in_project(Status::Ready);
    let option = |key: &str, label: &str| DecisionOption {
        key: key.into(),
        label: label.into(),
        consequence: None,
    };
    let request = DecisionRequest {
        id: "dec-launch".into(),
        key: "launch-next".into(),
        kind: DecisionKind::Choice,
        question: "続きの root を起票しますか".into(),
        options: vec![option("launch", "起票する"), option("hold", "保留する")],
        recommended: "launch".into(),
        cost_of_reversal: CostOfReversal::Low,
        cost_note: None,
        needed_before: vec!["self".into()],
        path: vec![DecisionPathEntry {
            task_id: task.id,
            title: "root".into(),
            stage: None,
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
    };
    c.env
        .store
        .append_event(
            task.id,
            &task_core::Event::DecisionRequested {
                decision: Box::new(request),
            },
        )
        .expect("raise");
    let answered = post_human(
        &c.app,
        "/api/v1/decisions/dec-launch/answer",
        &json!({"option": "launch"}),
    )
    .await;
    assert_eq!(answered.status.as_u16(), 200, "{}", answered.text());
    assert!(
        c.grants().is_empty(),
        "the recommended answer is not a grant"
    );
    let cited = c
        .op(
            "rec-cited",
            "POST",
            "/api/v1/tasks",
            c.root_body(),
            Some("dec-launch"),
        )
        .await;
    assert_problem(&cited, 422, "cos_instruction_invalid");
    let plain = c
        .op("rec-plain", "POST", "/api/v1/tasks", c.root_body(), None)
        .await;
    assert_problem(&plain, 422, LAUNCH_REFUSED);
    assert_eq!(c.tasks_titled("CoS が起こす root"), 0, "no task created");
    assert!(c.grants().is_empty(), "still no grant");
}

/// 対象の案件が決まらない操作（案件を持たない統括 CoS の thread からの、案件の無い対象の操作）は global の台帳
/// （`*`。定型の代答の分類しか持てない）で判定され、許可でなく人の発言の引用だけが通す（WU human-table の付記。
/// 表の試験は `decision_loop_authz_table.rs`）。案件の台帳には何も書かない。
#[tokio::test]
async fn decision_loop_authz_general_thread_without_target_uses_global_ledger() {
    let c = cos_in(true).await;
    let resp = c
        .op(
            "g-outside",
            "DELETE",
            "/api/v1/repos/r-missing",
            json!(null),
            None,
        )
        .await;
    assert_problem(&resp, 422, "irreversible_requires_human");
    let audit = c.env.store.authority_audit(&c.project, 10).expect("audit");
    assert!(audit.is_empty(), "nothing on the project's ledger");
    let global = c
        .env
        .store
        .authority_audit(task_core::authority::GLOBAL_LEDGER, 10)
        .expect("global audit");
    assert!(
        global
            .iter()
            .any(|a| a.action_class == "destructive" && !a.allow),
        "the refusal is audited on the global ledger: {global:?}"
    );
}
