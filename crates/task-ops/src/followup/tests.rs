//! ADR-0098（Phase R7-10）: run が宣言した後続は元の task の案件とリポジトリを継ぐ。

use super::*;
use serde_json::json;
use task_core::{
    Project, ProjectId, ProjectRepo, ProjectStatus, RepoId, RepoKind, RepoRun, SqliteStore,
    WorkspaceSpec,
};

struct Fixture {
    store: SqliteStore,
    project: ProjectId,
    code: ProjectRepo,
    paper: ProjectRepo,
    dir: tempfile::TempDir,
}

fn project(store: &SqliteStore, title: &str) -> ProjectId {
    let now = OffsetDateTime::now_utc();
    let project = Project {
        auto_advance: false,
        slug: None,
        archived_at: None,
        paused_from: None,
        id: ProjectId::new(),
        title: title.into(),
        request: "r".into(),
        status: ProjectStatus::Active,
        workspace: None,
        created_at: now,
        updated_at: now,
    };
    store.project_create(&project).expect("project");
    project.id
}

fn repo(store: &SqliteStore, project: ProjectId, name: &str, primary: bool) -> ProjectRepo {
    let repo = ProjectRepo {
        auto_integrate: false,
        id: RepoId::new(),
        project_id: project,
        name: name.into(),
        kind: RepoKind::Git,
        location: WorkspaceSpec::local(format!("/srv/{name}")),
        default_branch: None,
        sync: None,
        run: RepoRun::Auto,
        is_primary: primary,
        created_at: OffsetDateTime::now_utc(),
    };
    store.repo_create(&repo).expect("repo");
    repo
}

fn fixture() -> Fixture {
    let store = SqliteStore::open_in_memory().expect("store");
    let project = project(&store, "agent-platform");
    let code = repo(&store, project, "agent-platform", true);
    let paper = repo(&store, project, "paper", false);
    Fixture {
        store,
        project,
        code,
        paper,
        dir: tempfile::tempdir().expect("tempdir"),
    }
}

fn spec(value: serde_json::Value) -> NewTaskSpec {
    serde_json::from_value(value).expect("spec")
}

fn minimal(title: &str) -> serde_json::Value {
    json!({"title": title, "objective": "o", "acceptance": [{"type": "command", "cmd": "true"}]})
}

/// 元の task（案件 `project` の `repos`）。人が comment で後続の起票を頼んでいる。
fn origin(store: &SqliteStore, project: Option<ProjectId>, repos: &[&str]) -> Task {
    let task = unasked_origin(store, project, repos);
    comment(
        store,
        &task,
        task_core::CommentAuthorKind::Human,
        Some("human:owner"),
        "残りは後続を起票して",
    );
    task
}

/// 元の task。後続の起票を頼む人の文はどこにも無い。
fn unasked_origin(store: &SqliteStore, project: Option<ProjectId>, repos: &[&str]) -> Task {
    let mut body = minimal("origin");
    body["status"] = json!("ready");
    if let Some(p) = project {
        body["project_id"] = json!(p.to_string());
        body["repos"] = json!(repos);
    }
    crate::add::create_task(store, spec(body), OffsetDateTime::now_utc()).expect("origin")
}

fn write_followups(dir: &Path, tasks: serde_json::Value) {
    std::fs::write(
        dir.join(FOLLOWUPS_FILE_NAME),
        serde_json::to_string(&json!({"tasks": tasks})).expect("json"),
    )
    .expect("write");
}

fn absorb(f: &Fixture, origin: &Task, run_id: &str) -> Option<AbsorbOutcome> {
    let root = origin
        .parent_id
        .map(|id| f.store.get(id).expect("get").expect("root"));
    let lineage: Vec<Task> = [Some(origin.clone()), root].into_iter().flatten().collect();
    absorb_followups_file(
        &f.store,
        &lineage,
        run_id,
        f.dir.path(),
        &[],
        &[],
        OffsetDateTime::now_utc(),
    )
    .expect("absorb")
}

fn created_origin(store: &SqliteStore, id: TaskId) -> Option<CreatedOrigin> {
    store
        .events_for(id)
        .expect("events")
        .into_iter()
        .find_map(|(_, e)| match e {
            Event::Created { origin, .. } => Some(origin),
            _ => None,
        })
        .flatten()
}

fn progress(store: &SqliteStore, id: TaskId) -> Vec<String> {
    store
        .events_for(id)
        .expect("events")
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkerProgress { msg, .. } => Some(msg),
            _ => None,
        })
        .collect()
}

/// D3-1/2・D5: 案件を省略した後続は X の案件と X の repos を継ぎ、出自が `worker_run` で残る。
#[test]
fn followup_inherits_the_origin_project_and_repos_and_records_provenance() {
    let f = fixture();
    let x = origin(&f.store, Some(f.project), &["paper"]);
    write_followups(f.dir.path(), json!([minimal("next step")]));

    let outcome = absorb(&f, &x, "run-1").expect("file present");
    assert_eq!(outcome.created.len(), 1, "{:?}", outcome.notes);
    let t = f.store.get(outcome.created[0]).expect("get").expect("task");
    assert_eq!(t.project_id, Some(f.project));
    assert_eq!(
        t.repos.iter().map(|r| r.repo_id).collect::<Vec<_>>(),
        vec![f.paper.id],
        "X の repos（primary ではない）"
    );
    assert_eq!(t.status, Status::Draft);
    assert_eq!(t.parent_id, None, "後続は X の子ではない");
    assert_eq!(
        created_origin(&f.store, t.id),
        Some(CreatedOrigin::WorkerRun {
            task_id: x.id,
            run_id: "run-1".into()
        })
    );
    assert!(
        progress(&f.store, x.id)
            .iter()
            .any(|m| m.starts_with("follow-up created: ") && m.contains(&t.id.to_string())),
        "X の timeline から辿れる"
    );
    // 適用済みの記録に改名され、二度目は何もしない。
    assert!(!f.dir.path().join(FOLLOWUPS_FILE_NAME).exists());
    assert!(f.dir.path().join(applied_file_name("run-1")).exists());
    assert_eq!(absorb(&f, &x, "run-1"), None);
}

/// D3-2: X が repos を持たなければ案件の primary。
#[test]
fn followup_of_an_origin_without_repos_gets_the_project_primary() {
    let f = fixture();
    let mut x = origin(&f.store, Some(f.project), &[]);
    x.repos.clear();
    f.store
        .update_task(
            &x,
            Event::Edited {
                fields: vec!["repos".into()],
                by: "human".into(),
            },
        )
        .expect("clear repos");
    let x = f.store.get(x.id).expect("get").expect("x");
    assert!(x.repos.is_empty());
    let (result, _) = create_followup(
        &f.store,
        &x,
        "run-1",
        spec(minimal("a")),
        &[],
        &[],
        OffsetDateTime::now_utc(),
    )
    .expect("create");
    let FollowupResult::Created(t) = result else {
        panic!("created")
    };
    assert_eq!(t.project_id, Some(f.project));
    assert_eq!(
        t.repos.iter().map(|r| r.repo_id).collect::<Vec<_>>(),
        vec![f.code.id]
    );
}

/// D3-2: 明示の repos は案件の中で解決し、知らない名前は拒否する。
#[test]
fn explicit_repos_resolve_inside_the_origin_project() {
    let f = fixture();
    let x = origin(&f.store, Some(f.project), &["agent-platform"]);
    let mut body = minimal("paper work");
    body["repos"] = json!(["paper"]);
    let (result, _) = create_followup(
        &f.store,
        &x,
        "r",
        spec(body),
        &[],
        &[],
        OffsetDateTime::now_utc(),
    )
    .expect("create");
    let FollowupResult::Created(t) = result else {
        panic!("created")
    };
    assert_eq!(t.repos[0].repo_id, f.paper.id);

    let mut body = minimal("elsewhere");
    body["repos"] = json!(["not-a-repo"]);
    assert!(matches!(
        create_followup(
            &f.store,
            &x,
            "r",
            spec(body),
            &[],
            &[],
            OffsetDateTime::now_utc()
        ),
        Err(OpsError::Validation(_))
    ));
}

/// D3-1: 別の案件を書いた 1 件は拒否し、他の件は作る。拒否の理由は X の進行に残る。
#[test]
fn a_different_project_is_rejected_without_blocking_the_others() {
    let f = fixture();
    let other = project(&f.store, "other");
    let x = origin(&f.store, Some(f.project), &["agent-platform"]);
    let mut foreign = minimal("foreign");
    foreign["project_id"] = json!(other.to_string());
    let mut same = minimal("same project");
    same["project_id"] = json!(f.project.to_string());
    write_followups(f.dir.path(), json!([foreign, same]));

    let outcome = absorb(&f, &x, "run-2").expect("file");
    assert_eq!(outcome.created.len(), 1);
    let t = f.store.get(outcome.created[0]).expect("get").expect("task");
    assert_eq!(t.title, "same project");
    assert_eq!(t.project_id, Some(f.project));
    let notes = progress(&f.store, x.id);
    assert!(
        notes
            .iter()
            .any(|m| m.contains("\"foreign\" rejected") && m.contains("its own project")),
        "{notes:?}"
    );
    assert!(
        f.store
            .list(None)
            .expect("list")
            .iter()
            .all(|t| t.project_id != Some(other)),
        "別の案件には何も作らない"
    );
}

/// D3-1: 案件の無い task の worker は案件を選べない。案件を書かなければ従来どおり案件無しで作る。
#[test]
fn an_origin_without_project_cannot_pick_one_and_creates_project_less_followups() {
    let f = fixture();
    let x = origin(&f.store, None, &[]);
    let mut picks = minimal("picks a project");
    picks["project_id"] = json!(f.project.to_string());
    write_followups(f.dir.path(), json!([picks, minimal("plain")]));
    let outcome = absorb(&f, &x, "run-3").expect("file");
    assert_eq!(outcome.created.len(), 1, "{:?}", outcome.notes);
    let t = f.store.get(outcome.created[0]).expect("get").expect("task");
    assert_eq!(t.title, "plain");
    assert_eq!(t.project_id, None);
    assert!(t.repos.is_empty());
    assert!(
        outcome
            .notes
            .iter()
            .any(|m| m.contains("belongs to no project"))
    );
}

/// D3-4/5: parent・assignee・harness・workspace・cluster は使わず、status は常に draft。理由は進行に残す。
#[test]
fn worker_only_fields_are_dropped_and_status_is_always_draft() {
    let f = fixture();
    let x = origin(&f.store, Some(f.project), &["agent-platform"]);
    let mut body = minimal("over-specified");
    body["parent"] = json!(x.id.to_string());
    body["assignee"] = json!("dev");
    body["harness"] = json!("codex");
    body["workspace"] = json!("/etc");
    body["status"] = json!("ready");
    let (result, notes) = create_followup(
        &f.store,
        &x,
        "r",
        spec(body),
        &[],
        &[],
        OffsetDateTime::now_utc(),
    )
    .expect("create");
    let FollowupResult::Created(t) = result else {
        panic!("created")
    };
    assert_eq!(t.parent_id, None);
    assert_eq!(t.assignee, None);
    assert_eq!(t.harness_id, None);
    assert_eq!(t.status, Status::Draft);
    assert!(
        matches!(&t.workspace, WorkspaceSpec::Local { path, .. } if path == &PathBuf::from(t.id.to_string()))
    );
    assert_eq!(t.project_id, Some(f.project));
    for needle in ["parent", "assignee", "harness", "workspace", "status"] {
        assert!(
            notes.iter().any(|n| n.starts_with(needle)),
            "{needle}: {notes:?}"
        );
    }
}

/// D4: 同じ案件に終端でない同じ題名の task があれば作らない（retry の再宣言）。
#[test]
fn a_redeclared_followup_with_the_same_title_is_not_duplicated() {
    let f = fixture();
    let x = origin(&f.store, Some(f.project), &["agent-platform"]);
    write_followups(f.dir.path(), json!([minimal("same")]));
    assert_eq!(absorb(&f, &x, "attempt-1").expect("file").created.len(), 1);
    write_followups(f.dir.path(), json!([minimal("  same ")]));
    let second = absorb(&f, &x, "attempt-2").expect("file");
    assert!(second.created.is_empty());
    assert!(second.notes.iter().any(|m| m.contains("same title")));
}

/// 壊れた要素は他を止めない。ファイルそのものが読めなければ 1 行残して何も作らない。
#[test]
fn malformed_entries_and_files_leave_a_note() {
    let f = fixture();
    let x = origin(&f.store, Some(f.project), &["agent-platform"]);
    write_followups(
        f.dir.path(),
        json!([{"title": "t", "bogus": 1}, minimal("good")]),
    );
    let outcome = absorb(&f, &x, "r1").expect("file");
    assert_eq!(outcome.created.len(), 1);
    assert!(outcome.notes.iter().any(|m| m.contains("not a task spec")));

    std::fs::write(f.dir.path().join(FOLLOWUPS_FILE_NAME), "not json").expect("write");
    let outcome = absorb(&f, &x, "r2").expect("file");
    assert!(outcome.created.is_empty());
    assert!(outcome.notes.iter().any(|m| m.contains("ignored")));
}

/// D6: `celerisctl add` の追記は既存の宣言を保ち、壊れたファイルは上書きしない。
#[test]
fn append_to_file_keeps_earlier_declarations() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("artifacts").join(FOLLOWUPS_FILE_NAME);
    assert_eq!(append_to_file(&path, &spec(minimal("a"))).expect("1"), 1);
    assert_eq!(append_to_file(&path, &spec(minimal("b"))).expect("2"), 2);
    let file: FollowupsFile =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("parse");
    let titles: Vec<String> = file.tasks.into_iter().map(|v| spec(v).title).collect();
    assert_eq!(titles, vec!["a", "b"]);

    std::fs::write(&path, "garbage").expect("write");
    assert!(append_to_file(&path, &spec(minimal("c"))).is_err());
    assert_eq!(std::fs::read_to_string(&path).expect("read"), "garbage");
}

// ADR 2026-12-16-objective-decision-loop D1: 人が後続の起票を頼んだ run の宣言だけが下書きになる。

/// `author_kind`・`author` の comment（GUI・CoS・worker の comment と同じ `task_comments` の行）。
fn comment(
    store: &SqliteStore,
    task: &Task,
    kind: task_core::CommentAuthorKind,
    author: Option<&str>,
    body: &str,
) {
    let comment = task_core::TaskComment::new(
        task.id,
        kind,
        author.map(str::to_string),
        body.into(),
        None,
        OffsetDateTime::now_utc(),
    );
    store.comment_add(&comment, None).expect("comment");
}

/// CoS の `/cos/operations` が書くのと同じ監査つきの comment。`instructed` なら人の発言の引用を持つ。
fn cos_comment(store: &SqliteStore, task: &Task, body: &str, instructed: bool) {
    let comment = task_core::TaskComment::new(
        task.id,
        task_core::CommentAuthorKind::Cos,
        Some("cos:t".into()),
        body.into(),
        None,
        OffsetDateTime::now_utc(),
    );
    let comment_id = comment.id.to_string();
    cos_operation(store, task, "comment.create", instructed, |tx| {
        SqliteStore::comment_add_tx(tx, &comment, None)?;
        Ok(json!({"task_id": task.id.to_string(), "comment_id": comment_id}))
    });
}

fn cos_operation(
    store: &SqliteStore,
    task: &Task,
    action: &str,
    instructed: bool,
    apply: impl FnOnce(&rusqlite::Connection) -> Result<serde_json::Value, task_core::chat::ChatError>,
) {
    let payload = if instructed {
        json!({"instructed_by": {"message_id": "m1", "seq": 3}})
    } else {
        json!({"basis": {"category": "task_scope"}})
    };
    let operation_id = TaskId::new().to_string();
    store
        .cos_operation_apply(
            &task_core::chat::AuditContext {
                actor: task_core::chat::ChatActor::Cos,
                thread_id: "t".into(),
                run_id: "cos-run".into(),
                operation_id: operation_id.clone(),
                reason: "r".into(),
                policy_version: "14".into(),
            },
            &operation_id,
            "hash",
            "task",
            &task.id.to_string(),
            None,
            action,
            &payload,
            |tx, _| apply(tx),
        )
        .expect("operation");
}

/// `parent` の計画の unit から daemon が作った木の子。
fn tree_child(store: &SqliteStore, parent: &Task, objective: &str) -> Task {
    let mut child = parent.clone();
    child.id = TaskId::new();
    child.parent_id = Some(parent.id);
    child.objective = objective.into();
    child.tree = Some(task_core::TreeInfo::child_of(
        parent,
        task_core::ParentUnit {
            task_id: parent.id,
            plan_id: "p".into(),
            unit_key: "u".into(),
            stage: "s".into(),
            attempt: 1,
        },
        None,
    ));
    store.create_task(&child, vec![]).expect("child");
    child
}

/// root の完了の facts（CoS への投稿の材料）。
fn root_facts(store: &SqliteStore, root: &Task, progress: Option<&str>) -> String {
    let events = store.events_for(root.id).expect("events");
    let facts = crate::root_done::collect(crate::root_done::RootDoneInputs {
        task: root,
        events: &events,
        delivery: None,
        children: &[],
        progress_markdown: progress,
        objectives: None,
    });
    crate::root_done::facts_block(&facts, None)
}

/// 受信箱の「下書きの受け入れ」の件が挙げる題名。
fn draft_accepts(store: &SqliteStore) -> Vec<String> {
    let ctx = crate::view::ViewContext {
        workspace_roots: task_core::local_machine::WorkspaceRoots::new(
            PathBuf::from("/tmp/workspaces"),
            None,
        ),
        retry_backoff_base: std::time::Duration::from_secs(10),
        retry_backoff_max: std::time::Duration::from_secs(300),
        max_requeues: 5,
        clusters: Default::default(),
    };
    crate::human_inbox::human_inbox(store, None, &ctx, OffsetDateTime::now_utc(), &|_, _| vec![])
        .expect("inbox")
        .items
        .into_iter()
        .filter(|i| i.kind == crate::human_inbox::InboxKind::DraftAccept)
        .flat_map(|i| i.blocking.tasks.into_iter().map(|t| t.title))
        .collect()
}

/// 人の依頼の無い宣言は task にならず「下書きの受け入れ」も出ない。件名は root の完了の facts の「提案」に
/// 1 回だけ出て（retry の再宣言で増えない）、宣言の本文は適用済みの file に残る。
#[test]
fn decision_loop_root_done_followups_without_a_human_request_become_proposals() {
    let f = fixture();
    let x = unasked_origin(&f.store, Some(f.project), &["agent-platform"]);
    let before = f.store.list(None).expect("list").len();
    write_followups(
        f.dir.path(),
        json!([minimal("next step"), minimal("cleanup")]),
    );
    let outcome = absorb(&f, &x, "run-1").expect("file present");
    assert!(outcome.created.is_empty(), "{:?}", outcome.notes);
    write_followups(f.dir.path(), json!([minimal("next step")]));
    assert!(absorb(&f, &x, "run-2").expect("file").created.is_empty());

    assert_eq!(f.store.list(None).expect("list").len(), before);
    assert_eq!(draft_accepts(&f.store), Vec::<String>::new());
    let applied = std::fs::read_to_string(f.dir.path().join(applied_file_name("run-1")))
        .expect("applied file");
    assert!(applied.contains("next step"), "{applied}");

    let facts = root_facts(&f.store, &x, Some("# t\n\n## 提案\n\n1. 進捗の提案\n"));
    assert!(
        facts.contains(
            "提案:\n- 1. 進捗の提案\n- followups.json 1. next step\n- followups.json 2. cleanup\n"
        ),
        "{facts}"
    );
    assert_eq!(facts.matches("next step").count(), 1, "{facts}");
    // 進捗に提案が無くても、進捗ファイルが読めなくても、件名は落ちない。
    let facts = root_facts(&f.store, &x, Some("# t\n\n## 提案\n\n- なし\n"));
    assert!(
        facts.contains("提案:\n- followups.json 1. next step\n"),
        "{facts}"
    );
    let facts = root_facts(&f.store, &x, None);
    assert!(facts.contains("- followups.json 1. next step\n"), "{facts}");
}

/// 木の子の run の宣言は root の完了の facts に出る。計画から作られた子の objective は planner の文なので、
/// 「後続を起票」と書いてあっても人の依頼に数えない。
#[test]
fn decision_loop_root_done_followups_of_a_tree_child_reach_the_root_facts() {
    let f = fixture();
    let root = unasked_origin(&f.store, Some(f.project), &["agent-platform"]);
    let child = tree_child(&f.store, &root, "残りは後続を起票する");
    write_followups(f.dir.path(), json!([minimal("from the child")]));
    let outcome = absorb(&f, &child, "run-c").expect("file");
    assert!(outcome.created.is_empty(), "{:?}", outcome.notes);
    assert_eq!(draft_accepts(&f.store), Vec::<String>::new());
    let facts = root_facts(&f.store, &root, None);
    assert!(
        facts.contains("- followups.json 1. from the child\n"),
        "{facts}"
    );
    // 子の進行からは、残した先の root と本文の在りかが辿れる。
    let notes = progress(&f.store, child.id);
    assert!(
        notes
            .iter()
            .any(|m| m.contains(&root.id.to_string()) && m.contains(&applied_file_name("run-c"))),
        "{notes:?}"
    );
}

/// 宣言した run の task に `setup` をした後の、宣言の行き先（できた task の数, 「下書きの受け入れ」の題名）。
fn declared_after(setup: impl FnOnce(&SqliteStore, &Task)) -> (usize, Vec<String>) {
    let f = fixture();
    let x = unasked_origin(&f.store, Some(f.project), &["agent-platform"]);
    setup(&f.store, &x);
    write_followups(f.dir.path(), json!([minimal("declared")]));
    let outcome = absorb(&f, &x, "run-1").expect("file");
    (outcome.created.len(), draft_accepts(&f.store))
}

/// 人の依頼（人の comment・人の発言の引用を持つ CoS の comment）があれば今までどおり下書きになり、
/// 「下書きの受け入れ」が出る。
#[test]
fn decision_loop_root_done_followups_a_person_asked_for_are_drafted() {
    use task_core::CommentAuthorKind::Human;
    for text in [
        "残りは後続を起票して",
        "直すのはここまで。\n残りは後続 task を起票してください。本番には触らない",
        "見つけた問題は後続のタスクとして起票する",
        "Please file follow-up tasks for the rest.",
    ] {
        let got = declared_after(|s, x| comment(s, x, Human, Some("human:owner"), text));
        assert_eq!(got, (1, vec!["declared".to_string()]), "{text}");
    }
    let got = declared_after(|s, x| cos_comment(s, x, "残りは後続を起票して", true));
    assert_eq!(got, (1, vec!["declared".to_string()]), "instructed CoS");
}

/// 親（root）の objective の「後続を起票」は、人か、人の発言を引いた CoS が作った root のときだけ人の依頼になる。
#[test]
fn decision_loop_root_done_followups_asked_in_the_root_objective() {
    for (by, instructed, asked) in [
        ("human:owner", None, true),
        ("cos:t", Some(true), true),
        ("cos:t", Some(false), false),
        ("operator:claude-code", None, false),
    ] {
        let f = fixture();
        let mut body = minimal("root");
        body["project_id"] = json!(f.project.to_string());
        body["objective"] = json!("直す。範囲の外の問題は後続を起票する。");
        let root = build_task_with_roles(&f.store, spec(body), &[], &[], OffsetDateTime::now_utc())
            .expect("root");
        let create =
            |tx: &rusqlite::Connection| SqliteStore::create_task_tx(tx, &root, None, by, vec![]);
        match instructed {
            Some(instructed) => cos_operation(&f.store, &root, "task.create", instructed, |tx| {
                create(tx)?;
                Ok(json!({"task_id": root.id.to_string()}))
            }),
            None => f.store.create_task_by(&root, by, vec![]).expect("root"),
        }
        let child = tree_child(&f.store, &root, "o");
        write_followups(f.dir.path(), json!([minimal("declared")]));
        let outcome = absorb(&f, &child, "run-1").expect("file");
        assert_eq!(
            outcome.created.len(),
            usize::from(asked),
            "{by} {instructed:?}: {:?}",
            outcome.notes
        );
    }
}

/// 人の依頼でないもの（打ち消し・問い・関係の無い comment、CoS だけの判断、worker・外部 operator・daemon の comment）では
/// 下書きにならない。
#[test]
fn decision_loop_root_done_followups_are_not_drafted_on_other_words() {
    use task_core::CommentAuthorKind::{Human, Node, Operator, System};
    for (kind, author, text) in [
        (Human, "human:owner", "この方針で進めてよい"),
        (Human, "human:owner", "後続を起票しないこと"),
        (Human, "human:owner", "後続の起票は不要"),
        (Human, "human:owner", "後続を起票するかは CoS が決める"),
        (Node, "cluster-hpc", "残りは後続を起票して"),
        (System, "daemon", "残りは後続を起票して"),
        (Operator, "operator:claude-code", "残りは後続を起票して"),
    ] {
        let got = declared_after(|s, x| comment(s, x, kind, Some(author), text));
        assert_eq!(got, (0, vec![]), "{author}: {text}");
    }
    let got = declared_after(|s, x| cos_comment(s, x, "残りは後続を起票して", false));
    assert_eq!(got, (0, vec![]), "CoS on its own");
}
