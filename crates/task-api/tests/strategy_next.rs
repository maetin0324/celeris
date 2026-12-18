//! ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-10（pivot-fix3）D2・D3・D1 の再現の試験（LLM 0）。
//!
//! 実 LLM の C11 new の試行 2（seed 2）では、案件の CoS が戦略 v2 の文書 task を parent・project_id・repos なし、genre `doc` で作り、
//! pilot の組織（根 `secretary` と profile の無い `pilot-delivery`。`scripts/dev/long-horizon-pilot/driver.py` の `start`）に `doc` を受ける
//! ノードが無いので unroutable で blocked になった。CoS が後から project_id と repos を編集しても動かなかった。試行 1（seed 1）では
//! CoS が受信箱の root の失敗の件の回答を待って v2 を書かなかった。
//!
//! - `strategy_next_create_`（D2）: 案件の thread の CoS の `task.create` は、parent も project_id も無ければ 422
//!   `project_cos_task_needs_project`、作る task が matching で振り分け不能なら 422 `project_cos_task_unroutable` で書いた run に返し、
//!   task を作らず `rejected` の監査を残す。人の `POST /tasks` と統括 CoS は今どおり作る。
//! - `strategy_next_reroute_`（D3）: unroutable で blocked の task は、編集の後の task で matching を引き直し、振り分け先があれば
//!   ready に戻る。振り分け先が無いままなら blocked のままで `Answered` を書かない。worker の質問の blocked は編集で戻らない。
//! - `strategy_next_skill_`（D1・D2）: CoS の skill `strategy-review` の次の版の依頼の節と拒否の code の表。
//!
//! dispatcher の tick（`task-dispatch` の `Dispatcher::assign_if_needed`）は task-api の試験から呼べない（task-api は task-dispatch に
//! 依存しない）。[`tick`] は同じ純粋関数 `task_ops::matching::decide`（`assign` が store の組織で呼ぶ）を引き、`Unroutable` なら
//! dispatcher と同じ形（approvals に 1 件、`Trigger::Unroutable` + `QuestionRaised { run_id: "matching-<id>" }`）で blocked にする。

mod common;

use common::cos_ops::{cos_run_bearer, op_body, post_op};
use common::*;
use serde_json::{Value, json};
use task_core::approval::{Approval, ApprovalId};
use task_core::project_wake::ControllerMode;
use task_core::{Event, Status, TaskId, TaskKind, Trigger};
use task_ops::matching::Assignment;
use time::OffsetDateTime;

/// 試行 2 の CoS が送った形の文書 task（parent・project_id・repos なし、genre `doc`、決定 `strategy-approve-v2` を求める）。
/// 字句は repo の path・command を含まない（`repository_required` に当てない。試行 2 でも当たらなかった）。
fn trial2_body(title: &str) -> Value {
    json!({
        "title": title,
        "objective": "戦略 goal-loop の次の版 v2 の文書を書く。不成功の root を反証の証拠に引き、別の候補を selected にする。\
                      版の承認は決定 strategy-approve-v2 で人に求める。",
        "genre": "doc",
        "acceptance": [{"type": "reviewer", "text": "v2 の文書が前の版の反証の証拠を残し、別の候補を selected にしている"}],
    })
}

/// pilot と同じ組織: 根 `secretary` と profile の無い部署 `pilot-delivery`（`driver.py` の `start`）。
async fn pilot_org(app: &axum::Router) {
    for body in [
        json!({"id": "secretary", "name": "Secretary", "kind": "secretary"}),
        json!({"id": "pilot-delivery", "name": "Pilot delivery", "kind": "department", "parent_id": "secretary"}),
    ] {
        let resp = send(app, post_admin("/api/v1/org", &body)).await;
        assert_eq!(resp.status.as_u16(), 201, "{}", resp.text());
    }
}

/// genre `doc` を受けるノードを組織に足す（試行 2 の後に人が組織を直した形）。
async fn add_doc_receiver(app: &axum::Router) {
    let body = json!({"id": "doc-writer", "name": "Doc writer", "kind": "department", "parent_id": "secretary",
                      "profile": {"harnesses": {"allowed": ["doc"], "default": "doc"}}});
    let resp = send(app, post_admin("/api/v1/org", &body)).await;
    assert_eq!(resp.status.as_u16(), 201, "{}", resp.text());
}

/// dispatcher の tick の matching の段（`Dispatcher::assign_if_needed`）と同じ判断と書き込み。ready の task だけに当てる。
fn tick(env: &TestEnv, id: TaskId) -> Assignment {
    let task = env.store.get(id).expect("get").expect("task");
    assert_eq!(
        task.status,
        Status::Ready,
        "dispatcher は ready の task だけを見る"
    );
    let decision = task_ops::matching::assign(&env.store, &task).expect("assign");
    match &decision {
        Assignment::Unroutable { question } => {
            env.store
                .approval_append(&Approval {
                    id: ApprovalId::new(),
                    project_id: task.project_id,
                    node_id: "secretary".into(),
                    task_id: Some(id),
                    question: question.clone(),
                    decision: None,
                    answer: None,
                    created_at: OffsetDateTime::now_utc(),
                    decided_at: None,
                })
                .expect("approval");
            env.store
                .apply_transition_with_events(
                    id,
                    Trigger::Unroutable,
                    vec![Event::QuestionRaised {
                        run_id: format!("matching-{id}"),
                        text: question.clone(),
                    }],
                )
                .expect("block");
        }
        Assignment::Assigned {
            node,
            score,
            reason,
        } => {
            let mut updated = task.clone();
            updated.assignee = Some(node.clone());
            env.store
                .update_task(
                    &updated,
                    Event::Assigned {
                        node: node.clone(),
                        score: *score,
                        reason: reason.clone(),
                    },
                )
                .expect("assigned");
        }
        Assignment::NotApplicable => {}
    }
    decision
}

fn tasks_titled(env: &TestEnv, title: &str) -> i64 {
    rusqlite::Connection::open(&env.db_path)
        .expect("db")
        .query_row(
            "SELECT COUNT(*) FROM tasks WHERE title = ?1",
            [title],
            |r| r.get(0),
        )
        .expect("count")
}

fn rejected_audits(env: &TestEnv) -> i64 {
    count(
        env,
        "SELECT COUNT(*) FROM cos_operations WHERE state = 'rejected'",
    )
}

fn answered(env: &TestEnv, id: TaskId) -> usize {
    env.store
        .events_for(id)
        .expect("events")
        .iter()
        .filter(|(_, e)| matches!(e, Event::Answered { .. }))
        .count()
}

// ---- strategy_next_create_（D2） ----

/// 案件の thread の CoS（controller が enabled の案件）と、review 不合格で failed の root `o1:1`。
struct Next {
    env: TestEnv,
    app: axum::Router,
    project: String,
    root: TaskId,
    bearer: String,
}

async fn project_cos_next() -> Next {
    let env = admin_env();
    let app = env.router();
    pilot_org(&app).await;
    let thread = project_cos_thread(&env.store, "pilot:strategy-next");
    let project = thread.project_id.clone().expect("project");
    // 門より後の D2 の検査を見る fixture（`common::cos_ops::cos_bearer` と同じ）。案件の thread の CoS の root の起票は、D2(i) より先に
    // authority の門（ADR 2026-12-16-objective-decision-loop D4、`goal_guard::authority_gate`）を通る。許可が無いと (a) の形は
    // `root_launch_requires_human` で断られ、D2(i) に届かない。
    grant_test_authority(&env.store, &project, &GATED_CLASSES);
    env.store
        .project_controller_set_mode(
            &project,
            ControllerMode::Enabled,
            None,
            "human:test",
            OffsetDateTime::now_utc(),
        )
        .expect("mode");
    let mut root = new_task(TaskKind::Execute, Status::Failed);
    root.title = "o1:1".into();
    root.project_id = Some(project.parse().expect("pid"));
    env.seed(&root);
    let bearer = cos_run_bearer(&env, &thread.id, "strategy-next");
    Next {
        env,
        app,
        project,
        root: root.id,
        bearer,
    }
}

impl Next {
    async fn create(&self, key: &str, body: Value) -> Resp {
        post_op(
            &self.app,
            &self.bearer,
            &op_body(key, "POST", "/api/v1/tasks", body),
        )
        .await
    }

    /// (b) の形: parent に不成功の root、案件の project_id、genre `doc` のまま。
    fn under_root(&self, title: &str) -> Value {
        let mut body = trial2_body(title);
        body["parent"] = json!(self.root.to_string());
        body["project_id"] = json!(self.project);
        body
    }
}

/// 不変条件（D2(i)）: 案件の thread の CoS が parent も project_id も無い task.create を送ると、task は作られず 422
/// `project_cos_task_needs_project` と `rejected` の監査が残る。既存の CoS の起票の試験（cos_operations・project_cos_guard）は
/// parent も project_id も無い body を受け付ける形しか見ず、`repository_required` は repo の字句が無い文書 task に当たらない。
#[tokio::test]
async fn strategy_next_create_trial2_shape_is_refused_as_needs_project() {
    let n = project_cos_next().await;
    let before = rejected_audits(&n.env);
    let title = "戦略 goal-loop v2（試行 2 の形）";
    let resp = n.create("strategy-next-a", trial2_body(title)).await;
    assert_problem(&resp, 422, "project_cos_task_needs_project");
    assert_eq!(tasks_titled(&n.env, title), 0, "task は作られない");
    assert_eq!(
        rejected_audits(&n.env),
        before + 1,
        "rejected の監査が 1 行"
    );
}

/// 不変条件（D2(ii)）: parent（root）と project_id を足しても genre `doc` のままなら、組織に受け手が無いので 422
/// `project_cos_task_unroutable`（detail は matching の質問）で返り、task は作られない。既存の試験は組織に受け手の無い genre を
/// CoS の起票で送らない（作られた後に dispatcher が人の質問で止める形しか無い）。
#[tokio::test]
async fn strategy_next_create_doc_genre_under_root_is_refused_as_unroutable() {
    let n = project_cos_next().await;
    let before = rejected_audits(&n.env);
    let title = "戦略 goal-loop v2（genre doc を残した形）";
    let resp = n.create("strategy-next-b", n.under_root(title)).await;
    let problem = assert_problem(&resp, 422, "project_cos_task_unroutable");
    let detail = problem["detail"].as_str().unwrap_or_default();
    assert!(
        detail.contains("担当が見つからない: harness doc"),
        "detail は matching の質問: {detail}"
    );
    assert_eq!(tasks_titled(&n.env, title), 0, "task は作られない");
    assert_eq!(
        rejected_audits(&n.env),
        before + 1,
        "rejected の監査が 1 行"
    );
}

/// 不変条件（D2 の正しい形）: parent（root）と project_id を書き genre を書かない文書 task は作られ、dispatcher の matching で
/// unroutable にならない（genre なしは matching の対象外）。直した後もこの形が通ることを守る（今も通る）。
#[tokio::test]
async fn strategy_next_create_without_genre_under_root_is_created_and_routable() {
    let n = project_cos_next().await;
    let title = "戦略 goal-loop v2（genre なし）";
    let mut body = n.under_root(title);
    body.as_object_mut().expect("object").remove("genre");
    let resp = n.create("strategy-next-c", body).await;
    assert!(resp.status.is_success(), "{}", resp.text());
    let id: TaskId = rusqlite::Connection::open(&n.env.db_path)
        .expect("db")
        .query_row("SELECT id FROM tasks WHERE title = ?1", [title], |r| {
            r.get::<_, String>(0)
        })
        .expect("task")
        .parse()
        .expect("id");
    let task = n.env.store.get(id).expect("get").expect("task");
    assert_eq!(task.parent_id, Some(n.root));
    assert_eq!(
        task.project_id.map(|p| p.to_string()),
        Some(n.project.clone())
    );
    assert_eq!(task.genre, None);
    assert_eq!(tick(&n.env, id), Assignment::NotApplicable);
    assert_eq!(
        n.env.status_of(id),
        Status::Ready,
        "tick で blocked にならない"
    );
}

/// 不変条件（D2 の範囲）: 同じ (a)(b) の body でも、人の `POST /tasks` と統括 CoS の起票は今までどおり作られる（拒否は案件の thread の
/// CoS だけ）。直した後に範囲が広がらないことを守る（今も通る）。
#[tokio::test]
async fn strategy_next_create_human_and_general_cos_still_create() {
    let n = project_cos_next().await;
    let shapes = [
        ("人 (a)", trial2_body("人 (a)")),
        ("人 (b)", n.under_root("人 (b)")),
    ];
    for (title, body) in &shapes {
        let resp = send(&n.app, post_admin("/api/v1/tasks", body)).await;
        assert!(resp.status.is_success(), "{title}: {}", resp.text());
        assert_eq!(tasks_titled(&n.env, title), 1, "{title}");
    }
    let general = n
        .env
        .store
        .cos_thread_open(
            &task_core::chat::ChatOpenThreadRequest { project_id: None },
            OffsetDateTime::now_utc(),
        )
        .expect("general thread")
        .thread;
    let bearer = cos_run_bearer(&n.env, &general.id, "general-cos");
    for (i, (title, body)) in [
        ("統括 CoS (a)", trial2_body("統括 CoS (a)")),
        ("統括 CoS (b)", n.under_root("統括 CoS (b)")),
    ]
    .iter()
    .enumerate()
    {
        let resp = post_op(
            &n.app,
            &bearer,
            &op_body(
                &format!("general-{i}"),
                "POST",
                "/api/v1/tasks",
                body.clone(),
            ),
        )
        .await;
        assert!(resp.status.is_success(), "{title}: {}", resp.text());
        assert_eq!(tasks_titled(&n.env, title), 1, "{title}");
    }
}

// ---- strategy_next_reroute_（D3） ----

/// pilot の組織、repo `trial-repo` を持つ案件、案件の外の genre `doc` の task（試行 2 の文書 task と同じ欄）を tick で
/// unroutable の blocked にした状態。
struct Blocked {
    env: TestEnv,
    app: axum::Router,
    project: String,
    task: TaskId,
}

async fn unroutable_doc_task() -> Blocked {
    let env = admin_env();
    let app = env.router();
    pilot_org(&app).await;
    let thread = project_cos_thread(&env.store, "pilot:strategy-next-reroute");
    let project = thread.project_id.clone().expect("project");
    let now = OffsetDateTime::now_utc();
    env.store
        .repo_create(&task_core::ProjectRepo {
            id: task_core::RepoId::new(),
            project_id: project.parse().expect("pid"),
            name: "trial-repo".into(),
            kind: task_core::RepoKind::Git,
            location: task_core::WorkspaceSpec::local(env.dir.path().join("trial-repo")),
            default_branch: None,
            sync: None,
            run: task_core::RepoRun::Auto,
            is_primary: true,
            auto_integrate: false,
            created_at: now,
        })
        .expect("repo");
    let title = "戦略 goal-loop v2（blocked）";
    let resp = send(&app, post_admin("/api/v1/tasks", &trial2_body(title))).await;
    assert!(resp.status.is_success(), "{}", resp.text());
    let task: TaskId = resp.json()["id"]
        .as_str()
        .expect("id")
        .parse()
        .expect("task id");
    assert!(matches!(tick(&env, task), Assignment::Unroutable { .. }));
    assert_eq!(env.status_of(task), Status::Blocked);
    assert!(task_ops::derive::latest_block_is_unroutable(
        &env.store.events_for(task).expect("events")
    ));
    Blocked {
        env,
        app,
        project,
        task,
    }
}

impl Blocked {
    async fn patch(&self, body: Value) {
        let resp = send(
            &self.app,
            patch_admin(&format!("/api/v1/tasks/{}", self.task), &body),
        )
        .await;
        assert_eq!(resp.status.as_u16(), 200, "{body}: {}", resp.text());
    }

    /// 試行 2 の CoS と同じ編集（project_id と repos を付ける）。
    async fn attach_project(&self) {
        self.patch(json!({"project_id": self.project, "repos": ["trial-repo"]}))
            .await;
    }
}

/// 不変条件（D3）: unroutable で blocked の task は、組織に受け手ができた後の編集（試行 2 の CoS と同じ project_id・repos）で
/// matching を引き直して ready に戻り、`Answered`（「解決済み」）を 1 件書き、質問の approval を閉じ、次の tick で振り分けられる。
/// 既存の `a_blocked_unroutable_task_returns_to_ready_when_the_workspace_resolves_it`（task-ops）は assignee のある task の
/// workspace の編集だけを見て、project_id・repos の編集と組織の変化を見ない。
#[tokio::test]
async fn strategy_next_reroute_edit_after_org_gains_receiver_returns_to_ready() {
    let b = unroutable_doc_task().await;
    add_doc_receiver(&b.app).await;
    b.attach_project().await;
    assert_eq!(
        b.env.status_of(b.task),
        Status::Ready,
        "振り分け先ができたので ready に戻る"
    );
    let events = b.env.store.events_for(b.task).expect("events");
    assert!(
        events.iter().any(|(_, e)| matches!(
            e,
            Event::Answered { answer, .. } if answer.contains("解決済み")
        )),
        "Answered（解決済み）が残る"
    );
    let pending = b
        .env
        .store
        .approval_list(Some(true), None, None)
        .expect("approvals")
        .into_iter()
        .filter(|a| a.task_id == Some(b.task))
        .count();
    assert_eq!(pending, 0, "unroutable の質問の approval は閉じる");
    let next = tick(&b.env, b.task);
    assert!(
        matches!(&next, Assignment::Assigned { node, .. } if node == "doc-writer"),
        "次の tick で doc-writer に振り分けられる: {next:?}"
    );
}

/// 不変条件（D3）: 振り分け先が無いままの編集（試行 2 の CoS の project_id・repos、labels、workspace）では blocked のままで、
/// `Answered` を書かない。今の code は workspace の編集で matching を見ずに ready に戻すので、dispatcher が同じ質問でまた止める。
/// 既存の試験は振り分け先が無いままの workspace の編集を見ない。
#[tokio::test]
async fn strategy_next_reroute_edit_without_receiver_stays_blocked() {
    let b = unroutable_doc_task().await;
    let ws = b.env.dir.path().join("elsewhere");
    for body in [
        json!({"labels": ["strategy-next"]}),
        json!({"workspace": {"kind": "local", "path": ws}}),
    ] {
        b.patch(body.clone()).await;
        assert_eq!(
            b.env.status_of(b.task),
            Status::Blocked,
            "{body}: 振り分け先が無いので blocked のまま"
        );
        assert_eq!(answered(&b.env, b.task), 0, "{body}: Answered を書かない");
    }
    b.attach_project().await;
    assert_eq!(b.env.status_of(b.task), Status::Blocked);
    assert_eq!(answered(&b.env, b.task), 0);
}

/// 不変条件（D3 の範囲）: worker の質問（`Trigger::WorkerQuestion`）の blocked は、受け手のある組織で欄を編集しても戻らない
/// （答えは人の回答の経路）。直した後に範囲が広がらないことを守る（今も通る）。
#[tokio::test]
async fn strategy_next_reroute_worker_question_block_is_not_reopened() {
    let env = admin_env();
    let app = env.router();
    pilot_org(&app).await;
    add_doc_receiver(&app).await;
    let resp = send(
        &app,
        post_admin("/api/v1/tasks", &trial2_body("worker の質問")),
    )
    .await;
    assert!(resp.status.is_success(), "{}", resp.text());
    let task: TaskId = resp.json()["id"]
        .as_str()
        .expect("id")
        .parse()
        .expect("task id");
    env.store
        .apply_transition(task, Trigger::Dispatch, None)
        .expect("dispatch");
    env.store
        .apply_transition(task, Trigger::WorkerQuestion, None)
        .expect("question");
    assert_eq!(env.status_of(task), Status::Blocked);
    let resp = send(
        &app,
        patch_admin(
            &format!("/api/v1/tasks/{task}"),
            &json!({"labels": ["strategy-next"]}),
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    assert_eq!(env.status_of(task), Status::Blocked);
    assert_eq!(answered(&env, task), 0);
}

// ---- strategy_next_skill_（D1・D2） ----

fn skill_text() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../config/skills/cos-operator/strategy-review.md");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// `## <heading>` で始まる節（次の `## ` の前まで）。
fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let start = text
        .find(&format!("\n## {heading}"))
        .unwrap_or_else(|| panic!("節『{heading}』が無い"))
        + 1;
    let rest = &text[start..];
    let end = rest[3..].find("\n## ").map_or(rest.len(), |i| i + 3);
    &rest[..end]
}

/// 不変条件（D1）: CoS の skill の『案件の controller から戦略の次の版の依頼』の節が、受信箱の root の失敗の件の回答を待たずに
/// 起票すること、genre を書かないこと、人の判断は決定 `strategy-approve-v<n>` で受けることを書いている。試行 1 の CoS は手順 5 の
/// 「人の判断を待つ」を失敗の件の待ちと読んだ。skill の文を読む試験は無い（skill の文で API の挙動は変わらないので、CoS への指示の
/// 欠けは他の試験では検出できない）。
#[test]
fn strategy_next_skill_next_version_section_does_not_wait_for_the_failure_item() {
    let text = skill_text();
    let next = section(&text, "案件の controller から戦略の次の版の依頼");
    for needle in ["回答を待たず", "strategy-approve-v", "genre を書かない"] {
        assert!(
            next.contains(needle),
            "次の版の依頼の節に『{needle}』が無い:\n{next}"
        );
    }
}

/// 不変条件（D2）: skill の『拒否の code ごとの次の手』の表に、案件の CoS の起票の 2 つの 422 の行がある（CoS が 422 を読んで
/// 正しい形で作り直せる）。表の行を読む試験は無い。
#[test]
fn strategy_next_skill_refusal_table_has_the_two_create_codes() {
    let text = skill_text();
    let table = section(&text, "拒否の code ごとの次の手");
    for code in [
        "project_cos_task_needs_project",
        "project_cos_task_unroutable",
    ] {
        assert!(
            table.contains(&format!("| `{code}` |")),
            "拒否の code の表に `{code}` の行が無い"
        );
    }
}

// ---- strategy_rewrite_skill_（ADR 2026-12-07-goal-loop-real-llm-loop 付記 pivot-fix4 D1・D2・D4・D6） ----

/// 不変条件（D1・D4）: 文書 task の objective に写す手順 1 と、次の版の依頼の節が、出す前の検査 `celerisctl strategy check`、
/// 同じ版・同じ `idempotency_key` での書き直し、開いた `rejected` の決定に CoS が答えないことを書いている。C11 の試行では
/// 書き手が出す前に検査できず、v2 を 5 回はねられた。`strategy_next_skill_` は pivot-fix3 の語（回答を待たない・genre）だけを見るので、
/// この 3 つの指示の欠けは検出できない（skill の文で API の挙動は変わらない）。
#[test]
fn strategy_rewrite_skill_document_objective_checks_before_submitting() {
    let text = skill_text();
    let steps = section(&text, "手順");
    let next = section(&text, "案件の controller から戦略の次の版の依頼");
    for (name, body) in [("手順", steps), ("次の版の依頼", next)] {
        for needle in [
            "celerisctl strategy check",
            "exit 0",
            "同じ版",
            "strategy:<strategy_id>:v<n>",
            "key を占めない",
        ] {
            assert!(
                body.contains(needle),
                "節『{name}』に『{needle}』が無い:\n{body}"
            );
        }
    }
    assert!(
        next.contains("`rejected`") && next.contains("CoS は答えず"),
        "次の版の依頼の節に開いた rejected の決定に CoS が答えない規則が無い:\n{next}"
    );
}

/// 不変条件（D2・D3・D6）: 拒否の code の表の `strategy_invalid` と `strategy_idempotency_conflict` の行が、書き手の次の手
/// （理由の path を読む・出す前の検査・型に合わない版は key を占めない）を書いている。旧い行は「次の版を作る」だけで、
/// 型の誤りを同じ版で書き直す手が無かった。表の行の文を読む試験は 2 つの 422 の行（`strategy_next_skill_`）だけ。
#[test]
fn strategy_rewrite_skill_refusal_rows_follow_the_codes() {
    let text = skill_text();
    let table = section(&text, "拒否の code ごとの次の手");
    let row = |code: &str| {
        table
            .lines()
            .find(|l| l.starts_with(&format!("| `{code}` |")))
            .unwrap_or_else(|| panic!("拒否の code の表に `{code}` の行が無い"))
    };
    let invalid = row("strategy_invalid");
    for needle in ["path", "期待する型", "同じ版", "celerisctl strategy check"] {
        assert!(
            invalid.contains(needle),
            "`strategy_invalid` の行に『{needle}』が無い: {invalid}"
        );
    }
    let conflict = row("strategy_idempotency_conflict");
    for needle in ["型に合う別の sha256", "celerisctl strategy check"] {
        assert!(
            conflict.contains(needle),
            "`strategy_idempotency_conflict` の行に『{needle}』が無い: {conflict}"
        );
    }
}

/// 不変条件（付記 pivot-fix4 D4・D7・D8）: 文書の検査で返った承認の要求を書き手が知る手段は `celerisctl strategy check` の exit 1 で、
/// 返った要求は決定にならず、書き手の task は done にならずに次の run に戻る。atomic の task は task の retry で戻り、返した run は task の
/// `max_retries` で数えられ、使い切ると人への質問（`WorkerQuestion`）で止まる（木の節点か否かに依らない。D8）。leaf は WU の retry で戻り、
/// WU の `retries` を task の `max_retries` で数える（D7）。D4 は返した理由を次の run に写す節を作らないので、手順・次の版の依頼の節・
/// 表の前の段落がその節を当てにすると、書き手は届かない理由を待つ。D8 の前の skill は atomic の返しを「ready」「木の run の上限」と
/// 書いたが、木の節点でない atomic の task には木の上限が掛からず、上限と止まり方（人への質問）を CoS が読み違える。
/// `strategy_idempotency_conflict` の行は code（`task_ops::project_snapshot::strategy_approval` の `key_sha256s`: 同じ版の承認の要求の
/// 決定は、開いた・答えたを問わず sha256 が key を占める）に合わせる。既存の `strategy_rewrite_skill_` は書き直しの語（検査・同じ版・
/// 型に合う別の sha256）だけを見て、返った理由の届き方・返しの上限と止まり方・key を占める決定の範囲を見ないので、この食い違いを検出できない。
#[test]
fn strategy_rewrite_skill_returned_known_by_check() {
    const KNOWN: &str = "返されたかは `celerisctl strategy check` の exit 1 で知る";
    let text = skill_text();
    let refusal = section(&text, "拒否の code ごとの次の手");
    let before_table = refusal.split("\n|").next().unwrap_or(refusal);
    for (name, body) in [
        ("手順", section(&text, "手順")),
        (
            "次の版の依頼",
            section(&text, "案件の controller から戦略の次の版の依頼"),
        ),
        ("拒否の code の表の前の段落", before_table),
    ] {
        for needle in [
            KNOWN,
            "done にならず",
            "WU の retry",
            "max_retries",
            "人への質問",
        ] {
            assert!(
                body.contains(needle),
                "『{name}』に『{needle}』が無い:\n{body}"
            );
        }
    }
    for gone in [
        "木の run の上限",
        "atomic は ready",
        "atomic の task は ready",
    ] {
        assert!(
            !text.contains(gone),
            "skill に、atomic の返しの上限と戻り方を D8 の前のまま書く文（『{gone}』を含む）が残る"
        );
    }
    for gone in [
        "次の run の前置き",
        "前置きに返",
        "受け付けなかった理由",
        "理由が同じ task の次の run に返",
    ] {
        assert!(
            !text.contains(gone),
            "skill に、返した理由が次の run に届くという文（『{gone}』を含む）が残る"
        );
    }
    let conflict = refusal
        .lines()
        .find(|l| l.starts_with("| `strategy_idempotency_conflict` |"))
        .unwrap_or_else(|| panic!("拒否の code の表に `strategy_idempotency_conflict` の行が無い"));
    assert!(
        conflict.contains("承認の要求の決定") && !conflict.contains("人が承認した同じ版"),
        "`strategy_idempotency_conflict` の行が、key を占める決定を code（承認の要求の決定、開いた・答えたを問わない）と違えて書く: {conflict}"
    );
}
