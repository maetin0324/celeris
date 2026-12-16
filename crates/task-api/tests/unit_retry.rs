//! ADR 2026-12-16-blocked-infra-unit-retry D1〜D3: `POST /tasks/{id}/work-units/{wu_id}/retry`。
//!
//! 守る不変条件: 基盤の失敗で止まった unit（`blocked(infra)`）だけが `running` に戻り、判定されずに終わった子は同じ子の判定だけ、
//! それ以外は新しい子 1 つになる。二重の要求・見た後に変わった状態・人の gate・計画の作り直し・答えの無い決定では 409 で断り、
//! 何も書かない（子も event も `human_epoch` も増えない）。既存の試験は `blocked(infra)` の unit を HTTP で触らないので、どれも検出
//! できない。store と HTTP だけ（やり直した子が走って親が進むことは task-dispatch の `blocked_infra_` の試験）。
mod common;

use common::cos_ops::{cos_bearer, op_body, post_op};
use common::*;
use serde_json::{Value, json};
use task_core::{
    Event, ProjectId, Status, Task, TaskId, TaskKind, Trigger, WorkUnitBlockedReason, WorkUnitRow,
    WorkUnitStatus,
};
use task_ops::unit_retry::{UnitRetryAction, UnitRetryResult};
use time::OffsetDateTime;

const OPERATOR_TOKEN: &str = "operator-token";
const NOT_JUDGED: &str = "reviewer infra failure ×0: claude result: error_during_execution";
const REJECTED: &str = "受け入れ条件を満たしていません";

/// 段階 s1 の kind task の unit `c`（`d` の答えを待つ）と `other` を持つ親。`c` は子が失敗して `blocked(infra)`、`other` は pending。
struct Fixture {
    env: TestEnv,
    app: axum::Router,
    project: ProjectId,
    root: TaskId,
}

impl Fixture {
    /// 子は review の不合格（理由 `verdict`）で `failed` になっている。
    async fn blocked(verdict: &str) -> Self {
        let fixture = Self::planned(json!([])).await;
        fixture.block_unit("c", verdict);
        fixture
    }

    async fn planned(decisions: Value) -> Self {
        let env = TestEnv::with(EnvOptions {
            token: Some(TOKEN.into()),
            extra_tokens: vec![task_api::ApiToken::new(
                task_api::Principal::Operator {
                    name: "test-op".into(),
                },
                OPERATOR_TOKEN,
            )],
            tree_limits: task_core::TreeLimits {
                enabled: true,
                ..task_core::TreeLimits::default()
            },
            ..EnvOptions::default()
        });
        let thread = project_cos_thread(&env.store, "unit-retry");
        let project: ProjectId = thread.project_id.expect("project").parse().expect("id");
        let mode = task_core::project_wake::ControllerMode::Shadow;
        env.store
            .project_controller_set_mode(
                &project.to_string(),
                mode,
                None,
                TEST_ACTOR,
                OffsetDateTime::now_utc(),
            )
            .expect("controller");
        let mut root = new_task(TaskKind::Execute, Status::Ready);
        root.project_id = Some(project);
        env.seed(&root);
        let app = env.router();
        let unit = |key: &str| {
            json!({
                "key": key, "stage": "s1", "kind": "task", "title": format!("Child {key}"),
                "objective": format!("deliver {key} as its own reviewed task"),
                "acceptance": [{"text": "reviewer が受け入れ条件を確認する", "check": {"type": "reviewer"}}],
            })
        };
        let plan = json!({
            "schema": "celeris.execution-plan/3", "rationale": "2 つの子に分ける",
            "stages": [{"key": "s1", "kind": "implement", "title": "Stage s1"}],
            "units": [unit("c"), unit("other")], "decisions": decisions,
        });
        let path = format!("/api/v1/tasks/{}/execution-plan", root.id);
        let resp = send(&app, put_admin(&path, &plan)).await;
        assert_eq!(resp.status, 201, "{}", resp.text());
        Fixture {
            env,
            app,
            project,
            root: root.id,
        }
    }

    /// dispatcher と同じ書き方で子を作り、worker の完了の後の review で落とし、unit を `blocked(infra)` に写す。
    fn block_unit(&self, key: &str, verdict: &str) {
        let store = &self.env.store;
        let (root, now) = (self.task(self.root), OffsetDateTime::now_utc());
        let plan = store
            .execution_plan_active(root.id)
            .expect("plan")
            .expect("active");
        let spec = plan.spec.units.iter().find(|u| u.key == key).expect("spec");
        let (mut child, _) =
            task_ops::tree::build_child_task(store, &root, &plan.id, spec, &[], &[], &[], now)
                .expect("child");
        child.budget.max_retries = 0;
        let mut row = self.unit(key);
        let (from, to) = (row.status, WorkUnitStatus::Running);
        let moved = |from, to, reason: &str| Event::WorkUnitTransitioned {
            work_unit_id: row.id.clone(),
            key: key.to_string(),
            from,
            to,
            reason: reason.to_string(),
            run_id: None,
        };
        let events = vec![
            moved(from, to, "child_created"),
            Event::ChildTaskCreated {
                plan_id: plan.id.clone(),
                unit_key: key.to_string(),
                child_task_id: child.id,
                depth: 2,
            },
        ];
        let blocked = moved(to, WorkUnitStatus::Blocked, "child_infra_failed");
        row.status = to;
        row.child_task_id = Some(child.id.to_string());
        let created = store.tree_child_create(root.id, &child, row.clone(), events, None);
        assert!(created.expect("create"));
        for trigger in [Trigger::Dispatch, Trigger::WorkerDone] {
            store
                .apply_transition(child.id, trigger, None)
                .expect("child");
        }
        self.fail_review(child.id, verdict);
        row.status = WorkUnitStatus::Blocked;
        row.blocked_reason = Some(WorkUnitBlockedReason::Infra);
        store
            .work_units_apply(root.id, Vec::new(), vec![row], vec![blocked])
            .expect("block");
    }

    fn fail_review(&self, child: TaskId, verdict: &str) {
        let verdict = Event::ReviewVerdict {
            run_id: "review-run".into(),
            criterion_idx: 0,
            pass: false,
            reason: verdict.into(),
        };
        let out = (self.env.store).apply_transition(child, Trigger::ReviewNotJudged, Some(verdict));
        assert_eq!(out.expect("review").next, Status::Failed);
    }

    fn task(&self, id: TaskId) -> Task {
        self.env.store.get(id).expect("get").expect("task")
    }

    fn unit(&self, key: &str) -> WorkUnitRow {
        let units = self.env.store.work_units_for(self.root).expect("units");
        units.into_iter().find(|u| u.key == key).expect("unit")
    }

    fn child(&self) -> TaskId {
        let id = self.unit("c").child_task_id.expect("child");
        id.parse().expect("id")
    }

    fn path(&self, key: &str) -> String {
        let unit = self.unit(key).id;
        format!("/api/v1/tasks/{}/work-units/{unit}/retry", self.root)
    }

    async fn retry(&self, token: &str, body: &Value) -> Resp {
        let auth = format!("Bearer {token}");
        let request = post_json_with(&self.path("c"), body, &[("authorization", &auth)]);
        send(&self.app, request).await
    }

    async fn retried(&self) -> UnitRetryResult {
        let body = json!({"expected_child_task_id": self.child()});
        let resp = self.retry(TOKEN, &body).await;
        assert_eq!(resp.status, 200, "{}", resp.text());
        serde_json::from_value(resp.json()).expect("result")
    }

    fn epoch(&self) -> i64 {
        let state = self
            .env
            .store
            .project_controller_state(&self.project.to_string());
        state.expect("state").expect("controller").human_epoch
    }

    /// 断られた要求が変えてはいけないもの: task の数・event の数・unit の行・`human_epoch`。
    fn written(&self) -> (i64, i64, Vec<WorkUnitRow>, i64) {
        (
            count(&self.env, "SELECT COUNT(*) FROM tasks"),
            count(&self.env, "SELECT COUNT(*) FROM events"),
            self.env.store.work_units_for(self.root).expect("units"),
            self.epoch(),
        )
    }

    /// 409 `invalid_transition` で断られ、何も書かれない。`detail` は先にすることを言う。
    async fn refused(&self, body: &Value, detail: &str) {
        let before = self.written();
        let resp = self.retry(TOKEN, body).await;
        let problem = assert_problem(&resp, 409, "invalid_transition");
        let said = problem["detail"].as_str().expect("detail");
        assert!(said.contains(detail), "{said}");
        assert_eq!(problem["trigger"], "work_unit_retry");
        assert_eq!(self.written(), before, "{detail}");
    }

    fn assert_replay_is_clean(&self) {
        let store = &self.env.store;
        let report = task_ops::replay::replay(store).expect("replay");
        assert!(report.mismatches.is_empty(), "{:?}", report.mismatches);
        let (units, runs, plans, _) =
            task_ops::replay::check_and_apply_execution(store, false).expect("execution");
        assert!(units.is_empty(), "{units:?}");
        assert!(runs.is_empty() && plans.is_empty(), "{runs:?} {plans:?}");
    }
}

/// reviewer に判定されずに終わった子は、同じ子が `reviewing` に戻る。新しい子は作らない。もう一度押すと断る。
#[tokio::test]
async fn unit_retry_rereviews_the_child_that_was_not_judged() {
    let f = Fixture::blocked(NOT_JUDGED).await;
    let child = f.child();
    let tasks = count(&f.env, "SELECT COUNT(*) FROM tasks");
    let result = f.retried().await;
    assert_eq!(result.action, UnitRetryAction::Rereview);
    assert_eq!(
        (result.child_task_id, result.previous_child_task_id),
        (child, child)
    );
    assert_eq!((result.task_id, result.unit_key.as_str()), (f.root, "c"));
    let unit = f.unit("c");
    assert_eq!(
        (unit.status, unit.blocked_reason),
        (WorkUnitStatus::Running, None)
    );
    assert_eq!(f.child(), child);
    assert_eq!(f.env.status_of(child), Status::Reviewing);
    assert_eq!(count(&f.env, "SELECT COUNT(*) FROM tasks"), tasks);
    f.assert_replay_is_clean();
    f.refused(&json!({}), "ではありません").await;
}

/// それ以外の失敗は、同じ unit から新しい子を 1 つ作る。元の子は残る。画面が古い子を見たままの 2 回目は断り、子は増えない。
#[tokio::test]
async fn unit_retry_recreates_one_child_and_a_second_request_adds_none() {
    let f = Fixture::blocked(REJECTED).await;
    let failed = f.child();
    let tasks = count(&f.env, "SELECT COUNT(*) FROM tasks");
    let result = f.retried().await;
    assert_eq!(result.action, UnitRetryAction::Recreate);
    assert_eq!(result.previous_child_task_id, failed);
    assert_ne!(result.child_task_id, failed);
    assert_eq!(f.child(), result.child_task_id);
    assert_eq!(f.unit("c").status, WorkUnitStatus::Running);
    assert_eq!(f.env.status_of(failed), Status::Failed);
    let child = f.task(result.child_task_id);
    assert_eq!(child.status, Status::Ready);
    let of_unit = child.tree.expect("tree").parent_unit.expect("unit");
    assert_eq!((of_unit.unit_key.as_str(), of_unit.attempt), ("c", 2));
    assert_eq!(count(&f.env, "SELECT COUNT(*) FROM tasks"), tasks + 1);
    f.assert_replay_is_clean();
    f.refused(&json!({"expected_child_task_id": failed}), "ではありません")
        .await;
    f.refused(&json!({}), "ではありません").await;
}

/// 同時に届いた 2 つの要求は、片方だけが子を作る。
#[tokio::test]
async fn unit_retry_concurrent_requests_make_one_child() {
    let f = Fixture::blocked(REJECTED).await;
    let tasks = count(&f.env, "SELECT COUNT(*) FROM tasks");
    let body = json!({});
    let (a, b) = tokio::join!(f.retry(TOKEN, &body), f.retry(TOKEN, &body));
    let mut codes = [a.status.as_u16(), b.status.as_u16()];
    codes.sort_unstable();
    assert_eq!(codes, [200, 409], "{} / {}", a.text(), b.text());
    assert_eq!(count(&f.env, "SELECT COUNT(*) FROM tasks"), tasks + 1);
    f.assert_replay_is_clean();
}

/// 見た後に変わった状態（別の子・直接やり直された子・止まっていない unit・終わった親）では断る。
#[tokio::test]
async fn unit_retry_refuses_a_changed_state() {
    let f = Fixture::blocked(NOT_JUDGED).await;
    let other = json!({"expected_child_task_id": TaskId::new()});
    f.refused(&other, "その間に状態が変わりました").await;
    (f.env.store)
        .apply_transition(f.child(), Trigger::Rereview, None)
        .expect("rereview");
    f.refused(&json!({}), "子 task が直接やり直されています")
        .await;
    f.fail_review(f.child(), NOT_JUDGED);
    (f.env.store)
        .apply_transition(f.root, Trigger::Cancel, None)
        .expect("cancel");
    f.refused(&json!({}), "計画を持つ task が終わっています")
        .await;

    let f = Fixture::blocked(NOT_JUDGED).await;
    let resp = send(&f.app, post_admin(&f.path("other"), &json!({}))).await;
    assert_problem(&resp, 409, "invalid_transition");
}

/// D3: 途中確認・計画の作り直し・答えの無い決定を待つ間は断る。判定だけのやり直しになる子でも同じ。
#[tokio::test]
async fn unit_retry_waits_for_gates_replans_and_decisions() {
    let f = Fixture::blocked(NOT_JUDGED).await;
    let store = &f.env.store;
    let report = Event::PhaseReported {
        phase: "s1".into(),
        report: Box::new(task_core::PhaseReport {
            phase: "s1".into(),
            ..Default::default()
        }),
    };
    store
        .apply_transition(f.root, Trigger::Dispatch, None)
        .expect("run");
    let gate = Trigger::PhaseGate { phase: "s1".into() };
    store
        .apply_transition(f.root, gate, Some(report))
        .expect("gate");
    f.refused(&json!({}), "計画の承認か途中確認を待っています")
        .await;
    let gate = format!("/api/v1/tasks/{}/execution/phase-gate", f.root);
    let replan = json!({"action": "replan", "note": "分け方を変える"});
    let resp = send(&f.app, post_admin(&gate, &replan)).await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    f.refused(&json!({}), "計画の作り直しを待っています").await;

    let f = Fixture::planned(json!([{
        "key": "d", "question": "d をどうするか",
        "options": [{"key": "a", "label": "A 案"}, {"key": "b", "label": "B 案"}],
        "recommended": "a", "cost_of_reversal": "medium", "cost_note": "移行が要る", "needed_before": ["c"],
    }]))
    .await;
    f.block_unit("c", REJECTED);
    f.refused(&json!({}), "決定に答えがありません").await;
}

/// 無い task・無い unit・別の task の unit は 404、知らない欄は 400、token が無ければ 401。CoS の操作としては登録していない。
#[tokio::test]
async fn unit_retry_checks_the_path_the_body_and_the_caller() {
    let f = Fixture::blocked(REJECTED).await;
    let before = f.written();
    let (unit, root) = (f.unit("c").id, f.root);
    let call = |task: TaskId, unit: &str| {
        let path = format!("/api/v1/tasks/{task}/work-units/{unit}/retry");
        send(&f.app, post_admin(&path, &json!({})))
    };
    assert_problem(&call(TaskId::new(), &unit).await, 404, "task_not_found");
    assert_problem(
        &call(root, "no-such-unit").await,
        404,
        "work_unit_not_found",
    );
    assert_problem(&call(f.child(), &unit).await, 404, "work_unit_not_found");
    let unknown = f.retry(TOKEN, &json!({"action": "recreate"})).await;
    assert!(unknown.status.is_client_error(), "{}", unknown.text());
    assert_problem(
        &send(&f.app, post_json(&f.path("c"), &json!({}))).await,
        401,
        "unauthorized",
    );
    assert_eq!(f.written(), before);
    let (bearer, _, _) = cos_bearer(&f.env, "unit-retry");
    let path = f.path("c");
    let resp = post_op(&f.app, &bearer, &op_body("k", "POST", &path, json!({}))).await;
    assert!(resp.status.is_client_error(), "{}", resp.text());
    assert_eq!(f.unit("c").status, WorkUnitStatus::Blocked);
}

/// 人の要求だけが `human_epoch` を 1 増やす。`human_epoch` の書き込みが失敗すれば、やり直しも残らない（同じ transaction）。
#[tokio::test]
async fn unit_retry_counts_only_a_human_in_the_same_transaction() {
    for (token, by, bump) in [
        (TOKEN, TEST_ACTOR, 1),
        (OPERATOR_TOKEN, "operator:test-op", 0),
    ] {
        let f = Fixture::blocked(REJECTED).await;
        let before = f.epoch();
        let resp = f.retry(token, &json!({})).await;
        assert_eq!(resp.status, 200, "{}", resp.text());
        assert_eq!(f.epoch(), before + bump, "{by}");
        let created = f.env.store.events_for(f.child()).expect("events");
        assert!(
            matches!(&created[0].1, Event::Created { created_by: Some(who), .. } if who == by),
            "{created:?}"
        );
    }
    let f = Fixture::blocked(REJECTED).await;
    let before = f.written();
    let sql = |sql: &str| {
        let conn = rusqlite::Connection::open(&f.env.db_path).expect("db");
        conn.execute_batch(sql).expect("sql");
    };
    sql("CREATE TRIGGER refuse_wake BEFORE INSERT ON project_wakes \
         BEGIN SELECT RAISE(ABORT, 'refused'); END;");
    let resp = f.retry(TOKEN, &json!({})).await;
    assert!(resp.status.is_server_error(), "{}", resp.text());
    sql("DROP TRIGGER refuse_wake;");
    assert_eq!(f.written(), before);
}
