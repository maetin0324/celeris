//! ADR 2026-12-16-objective-decision-loop D4・付記 A1・A9（unit authz-split、WU gate-adopt）: `instructed_by` の無い CoS の
//! root の起票（`parent` の無い `task.create`）・下書きの開始（`task.accept`）・`adopt` 由来の root の `task.retry` は、
//! `goal_guard::check` が (1) `basis` が同じ案件の `adopt` の判断を指すこと、(2) `project_budget::self_improvement_within` が
//! `Within` であること、を要る。`adopt` を指す起票は同じ transaction で `bind_adopted_root_tx` が結び付きの行を書く。
//! 試験の接頭辞は `decision_loop_authz_`。LLM を呼ばない（fake の CoS run の credential）。
//!
//! 守る不変条件: 採否（`adopt` の判断と累計の上限）と実行認可（authority ledger の `launch_root` の許可）は別の軸で、
//! どちらが欠けても CoS の root は起きない。累計は root を `task.retry` で替えても、別の `adopt` で新しい root を起こしても
//! 戻らない。拒否は認証済み token の主体で決まり、人の token の起票と retry は同じ案件で通る。
//! 既存の試験では検出できない理由: `decision_loop_authz_target` は `launch_root` の許可だけで CoS の root が通ることを
//! 確かめ、`decision_loop_budget_*`（task-ops）は述語だけを確かめる。API の門が述語と判断の記録を呼ぶこと、結び付きの行が
//! 起票と一緒にできることを見る試験は無い。

mod common;

use common::*;
use serde_json::{Value, json};
use task_core::objective_decisions::{
    self as od, ObjectiveDecisionKind, ObjectiveEntry, ObjectiveError,
};
use task_core::{Status, TaskKind};
use task_ops::project_budget::BudgetLimits;
use time::{Duration, OffsetDateTime};

const WEB_TOKEN: &str = "web-token-value-authz-adopt";
const OPERATOR_TOKEN: &str = "operator-token-value-authz-adopt";
const OPS: &str = "/api/v1/cos/operations";
const POLICY: &str = "11";
/// `basis` が同じ案件の `adopt` の判断を指さない（`goal_guard::ROOT_LAUNCH_NEEDS_ADOPT`）。
const NEEDS_ADOPT: &str = "root_launch_needs_adopt";
/// 累計の上限の外（`goal_guard::SELF_IMPROVEMENT_BUDGET_EXCEEDED`）。
const EXCEEDED: &str = "self_improvement_budget_exceeded";
const ROOT_TITLE: &str = "adopt から起こす root";

struct Cos {
    env: TestEnv,
    app: axum::Router,
    project: String,
    bearer: String,
}

fn within(attempts: u32) -> BudgetLimits {
    BudgetLimits {
        self_improvement_max_usd_total_micros: Some(1_000_000_000),
        self_improvement_max_attempts: Some(attempts),
        self_improvement_max_concurrent: Some(5),
        ..BudgetLimits::default()
    }
}

async fn post_human(app: &axum::Router, path: &str, body: &Value) -> Resp {
    let auth = format!("Bearer {WEB_TOKEN}");
    send(app, post_json_with(path, body, &[("authorization", &auth)])).await
}

/// 案件の thread の CoS run（人の発言 1 件を取った run）と、`[project_controller.budget]` に `limits` を置いた API。
/// 案件には試験用の `launch_root` の許可を置く（許可の軸は満たし、採否の軸だけを見る）。
async fn cos(limits: BudgetLimits) -> Cos {
    let env = web_operator_env(WEB_TOKEN, OPERATOR_TOKEN);
    let app = task_api::router(env.state.clone().with_project_controller_budget(limits));
    let thread = project_cos_thread(&env.store, "pilot:authz-adopt");
    let project = thread.project_id.clone().expect("project");
    let resp = post_human(
        &app,
        &format!("/api/v1/chat/threads/{}/messages", thread.id),
        &json!({"client_message_id": "h-1", "text": "自己改善を続けて", "attachment_ids": [],
                "reply_to_id": null, "mode": "queue", "resume_queue": false}),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 202, "{}", resp.text());
    let run = "run-authz-adopt";
    env.store
        .chat_run_claim_next(&thread.id, run, &json!({}), OffsetDateTime::now_utc())
        .expect("claim")
        .expect("run");
    let bearer = task_api::cos::issue_run_bearer(&env.store, &thread.id, run, Duration::hours(1))
        .expect("issue");
    env.store
        .chat_run_record_policy(run, POLICY, "test")
        .expect("policy");
    grant_test_authority(&env.store, &project, &["launch_root"]);
    Cos {
        env,
        app,
        project,
        bearer: format!("Bearer {bearer}"),
    }
}

fn basis(decision: &str) -> Value {
    json!({"category": "task_scope", "refs": [{"kind": "decision", "id": decision}]})
}

impl Cos {
    async fn op(
        &self,
        key: &str,
        method: &str,
        path: &str,
        body: Value,
        basis: Option<Value>,
    ) -> Resp {
        let mut op = json!({
            "idempotency_key": key, "expected_revision": null, "reason": "adopt の判断を実行する",
            "policy_version": POLICY, "request": {"method": method, "path": path, "body": body},
        });
        if let Some(basis) = basis {
            op["basis"] = basis;
        }
        send(
            &self.app,
            post_json_with(OPS, &op, &[("authorization", &self.bearer)]),
        )
        .await
    }

    fn root_body(&self) -> Value {
        json!({"title": ROOT_TITLE, "objective": "同じ失敗を止める", "project_id": self.project,
               "acceptance": [{"type": "reviewer", "text": "失敗が止まる"}]})
    }

    async fn launch(&self, key: &str, decision: Option<&str>) -> Resp {
        self.op(
            key,
            "POST",
            "/api/v1/tasks",
            self.root_body(),
            decision.map(basis),
        )
        .await
    }

    /// 案件 `project` に判断を 1 行書く。
    fn decide(&self, project: &str, kind: ObjectiveDecisionKind) -> String {
        let entry = ObjectiveEntry {
            project_id: project.to_owned(),
            objective_key: "incident:nfs-git-stall".into(),
            kind,
            reason: "同じ失敗が 3 回続いた".into(),
            reevaluate_when: (kind == ObjectiveDecisionKind::Hold)
                .then(|| od::ReevaluateWhen::Fingerprint("fp-1".into())),
            refs: vec![],
            fingerprints: vec![],
            decided_by: "cos:test".into(),
            thread_id: None,
            run_id: None,
        };
        self.env
            .store
            .write_tx::<_, ObjectiveError, _>(|tx| {
                od::append_tx(tx, &entry, OffsetDateTime::now_utc())
            })
            .expect("decision")
            .id
    }

    fn adopt(&self) -> String {
        self.decide(&self.project, ObjectiveDecisionKind::Adopt)
    }

    /// `adopt` に結んだ、終わった（`failed`）root。retry で替えられる。
    fn bound_failed_root(&self) -> task_core::Task {
        let mut t = new_task(TaskKind::Execute, Status::Failed);
        t.project_id = Some(self.project.parse().expect("pid"));
        self.env.seed(&t);
        let decision = self.adopt();
        let bound = self
            .env
            .store
            .write_tx::<_, ObjectiveError, _>(|tx| {
                od::bind_adopted_root_tx(tx, &decision, &t, "h", OffsetDateTime::now_utc())
            })
            .expect("bind");
        assert_eq!(bound, od::AdoptedRootBinding::Bound);
        t
    }

    fn sql(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(&self.env.db_path).expect("db")
    }

    fn roots_titled(&self) -> i64 {
        self.sql()
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE project_id = ?1 AND title = ?2",
                rusqlite::params![self.project, ROOT_TITLE],
                |r| r.get(0),
            )
            .expect("count")
    }

    /// 結び付きの行の task（鍵 `objective:<project>:<decision>`）。
    fn bound_task(&self, decision: &str) -> Option<String> {
        self.sql()
            .query_row(
                "SELECT task_id FROM task_idempotency_keys WHERE idempotency_key = ?1 AND operation = ?2",
                rusqlite::params![od::adopted_root_key(&self.project, decision), od::ADOPT_OPERATION],
                |r| r.get(0),
            )
            .ok()
    }

    fn lineage_roots(&self) -> u32 {
        od::adopted_lineage(&self.sql(), &self.project)
            .expect("lineage")
            .root_count()
    }
}

/// `basis` の無い CoS の root の起票と下書きの開始は、`launch_root` の許可があっても 422。人の token の同じ起票は通る。
#[tokio::test]
async fn decision_loop_authz_adopt_basis_missing_is_refused() {
    let c = cos(within(5)).await;
    let refused = c.launch("no-basis", None).await;
    assert_problem(&refused, 422, NEEDS_ADOPT);
    let mut draft = new_task(TaskKind::Execute, Status::Draft);
    draft.project_id = Some(c.project.parse().expect("pid"));
    c.env.seed(&draft);
    let accept = c
        .op(
            "accept-no-basis",
            "POST",
            &format!("/api/v1/tasks/{}/accept", draft.id),
            json!({}),
            None,
        )
        .await;
    assert_problem(&accept, 422, NEEDS_ADOPT);
    assert_eq!(
        c.env.status_of(draft.id),
        Status::Draft,
        "the draft did not start"
    );
    assert_eq!(c.roots_titled(), 0, "nothing was created");
    let human = post_human(&c.app, "/api/v1/tasks", &c.root_body()).await;
    assert_eq!(human.status.as_u16(), 201, "{}", human.text());
    assert_eq!(c.roots_titled(), 1);
}

/// `adopt` の `basis` と `Within` と `launch_root` の許可が揃えば通り、起票と同じ transaction で結び付きの行ができる。
/// 下書きの開始も同じ条件で通る。
#[tokio::test]
async fn decision_loop_authz_adopt_within_and_grant_passes_and_binds() {
    let c = cos(within(5)).await;
    let decision = c.adopt();
    let created = c.launch("adopt-root", Some(&decision)).await;
    assert_eq!(created.status.as_u16(), 200, "{}", created.text());
    let body = created.json();
    assert_eq!(body["operation"]["state"], "applied", "{body}");
    let task = body["operation"]["result"]["task_id"]
        .as_str()
        .expect("task id")
        .to_owned();
    assert_eq!(
        c.bound_task(&decision).as_deref(),
        Some(task.as_str()),
        "the root is bound to the adopt"
    );
    assert_eq!(c.lineage_roots(), 1, "the bound root is counted");

    let mut draft = new_task(TaskKind::Execute, Status::Draft);
    draft.project_id = Some(c.project.parse().expect("pid"));
    c.env.seed(&draft);
    let accepted = c
        .op(
            "accept-adopt",
            "POST",
            &format!("/api/v1/tasks/{}/accept", draft.id),
            json!({}),
            Some(basis(&c.adopt())),
        )
        .await;
    assert_eq!(accepted.status.as_u16(), 200, "{}", accepted.text());
    assert_ne!(
        c.env.status_of(draft.id),
        Status::Draft,
        "the draft started"
    );
}

/// 上限の欄が未設定（`CapUnset`）なら、`adopt` と許可があっても 422。何も結ばない。
#[tokio::test]
async fn decision_loop_authz_adopt_cap_unset_is_refused() {
    let c = cos(BudgetLimits::default()).await;
    let decision = c.adopt();
    let refused = c.launch("cap-unset", Some(&decision)).await;
    let problem = assert_problem(&refused, 422, EXCEEDED);
    assert!(
        problem["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("cap_unset"),
        "{problem}"
    );
    assert_eq!(c.roots_titled(), 0);
    assert_eq!(c.bound_task(&decision), None, "nothing was bound");
}

/// 試行数の上限に達した後は、別の `adopt` で新しい root を起こしても、`adopt` 由来の root を CoS が retry で替えても 422
/// （root を替えても上限は戻らない）。人の token の retry は通り、その後継も数えられて、CoS の起票は 422 のまま。
#[tokio::test]
async fn decision_loop_authz_adopt_attempts_exceeded_survives_root_swap() {
    let c = cos(within(2)).await;
    let first = c.launch("first", Some(&c.adopt())).await;
    assert_eq!(first.status.as_u16(), 200, "{}", first.text());
    let old = c.bound_failed_root();
    assert_eq!(c.lineage_roots(), 2, "two attempts");

    let again = c.launch("second-adopt", Some(&c.adopt())).await;
    let problem = assert_problem(&again, 422, EXCEEDED);
    assert!(
        problem["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("attempts"),
        "{problem}"
    );
    let retry = c
        .op(
            "cos-retry",
            "POST",
            &format!("/api/v1/tasks/{}/retry", old.id),
            json!({}),
            Some(basis(&c.adopt())),
        )
        .await;
    assert_problem(&retry, 422, EXCEEDED);
    assert_eq!(c.lineage_roots(), 2, "the CoS retry made no successor");

    let human = post_human(
        &c.app,
        &format!("/api/v1/tasks/{}/retry", old.id),
        &json!({}),
    )
    .await;
    assert!(human.status.is_success(), "{}", human.text());
    assert_eq!(c.lineage_roots(), 3, "the human successor is counted");
    let after = c.launch("after-human-retry", Some(&c.adopt())).await;
    assert_problem(&after, 422, EXCEEDED);
}

/// 他の案件の `adopt`・同じ案件の `adopt` でない判断（`hold`）を `basis` にした起票は 422。
#[tokio::test]
async fn decision_loop_authz_adopt_other_project_or_not_adopt_is_refused() {
    let c = cos(within(5)).await;
    let other = project_cos_thread(&c.env.store, "pilot:authz-adopt-other")
        .project_id
        .expect("other project");
    let foreign = c.decide(&other, ObjectiveDecisionKind::Adopt);
    let refused = c.launch("foreign", Some(&foreign)).await;
    assert_problem(&refused, 422, NEEDS_ADOPT);
    let hold = c.decide(&c.project, ObjectiveDecisionKind::Hold);
    let refused = c.launch("hold", Some(&hold)).await;
    assert_problem(&refused, 422, NEEDS_ADOPT);
    assert_eq!(c.roots_titled(), 0);
    assert_eq!(c.bound_task(&foreign), None);
    assert_eq!(c.bound_task(&hold), None);
}
