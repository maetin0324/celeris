//! ADR 2026-11-21-strategy-evidence-contract D5.3 の task 単位の扱い（同 ADR の付記 2026-12-05、ADR 2026-11-14
//! dispatch-admission-order の付記 2026-12-05）の試験（prefix `dispatch_project_row_missing_`）。案件を持つのに案件の行が
//! store に無い task は、その task だけを ready のまま見送り（run・lease・`WorkerStarted`・runs の行を作らない）、同じ tick の
//! 他の task は dispatch する。案件の行を読む store の失敗は今までどおり tick の `Err` にする。偽のアダプタと一時
//! ディレクトリだけで、外部ネットワークに出ない。
//!
//! `tasks.project_id` に外部キーは無く（migration 0006 の `ALTER TABLE tasks ADD COLUMN project_id TEXT`）、store は
//! `foreign_keys` を変えない。行の無い案件を指す task は `insert` でそのまま置ける。

use super::*;

/// run を tick の後も走らせたままにする（起こしたかを `WorkerStarted`・runs の行で見るため）。
fn slow_adapter() -> Arc<InstantAdapter> {
    Arc::new(InstantAdapter {
        terminal: Terminal::Done {
            summary: "ok".into(),
            evidence: vec![],
            usage: None,
        },
        delay: Duration::from_secs(30),
    })
}

/// `dir` の下の自分の作業場所を持つ ready の task（2 つの task が同じ作業場所を取り合わないように分ける）。
fn ready_task(dir: &std::path::Path, name: &str) -> Task {
    let workspace = dir.join(name);
    std::fs::create_dir_all(&workspace).unwrap();
    let mut task = new_task(
        &workspace,
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        0,
    );
    task.title = name.into();
    task
}

fn worker_started(store: &SqliteStore, id: TaskId) -> usize {
    (store.events_for(id).unwrap().iter())
        .filter(|(_, e)| matches!(e, Event::WorkerStarted { .. }))
        .count()
}

/// 不変条件（ADR 2026-11-21-strategy-evidence-contract D5.3 と付記 2026-12-05）: 案件の行が無い task は run を起こさず状態も
/// 変えない（ready のまま、lease・`WorkerStarted`・runs の行が無い）。その task 1 件で tick を `Err` にせず、同じ tick の他の
/// task は dispatch する。
/// 既存の試験で検出できない理由: `prompt_project_request_*` は案件の行がある task だけを置く。案件の行が無い task を
/// dispatcher の tick に通す試験は無いので、tick 全体が `Err` になり他の task も走らないこと（goal-loop の親の objective の
/// 「継承する未達」）を検出できない。
#[tokio::test]
async fn dispatch_project_row_missing_skips_only_that_task() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut orphan = ready_task(dir.path(), "orphan");
    let missing = ProjectId::new();
    orphan.project_id = Some(missing);
    store.insert(&orphan).unwrap();
    let plain = ready_task(dir.path(), "plain");
    store.insert(&plain).unwrap();
    assert!(store.project_get(missing).unwrap().is_none());
    let mut d = dispatcher(store.clone(), slow_adapter(), 4);

    let report = tick_after_repo_facts(&mut d);

    let report = report.expect("one task with a missing project row must not fail the tick");
    assert_eq!(report.dispatched, 1, "only the plain task is dispatched");
    assert_eq!(worker_started(&store, plain.id), 1, "the plain task runs");
    let after = store.get(orphan.id).unwrap().unwrap();
    assert_eq!(after.status, Status::Ready, "the orphan task stays ready");
    assert!(after.lease.is_none(), "no lease on the orphan task");
    assert_eq!(worker_started(&store, orphan.id), 0, "no WorkerStarted");
    assert!(
        store.runs_for_task(orphan.id).unwrap().is_empty(),
        "no runs row"
    );
}

/// 不変条件（ADR 2026-11-21-strategy-evidence-contract D5.3 と付記 2026-12-05）: 案件の行を読む store の失敗（ここでは
/// `projects.request` の列が無く、`project_get` の SQL が通らない）は、行が無いこととは違い、今までどおり tick の `Err` に
/// なる。`Err` は案件の行の読み取りから来る: 同じ壊れた store でも案件を持つ task が無ければ tick は `Ok` で、案件を持つ task
/// を足すと列の無いことを述べる `Err` になる（表ごと消すと、毎 tick の `ready_tasks` が止めている案件を `projects` から
/// 引くので、案件を持つ task が無くても tick が `Err` になり、どこから来た `Err` かを区別できない）。
/// 既存の試験で検出できない理由: 行の無いことを見送りにする上の試験は、store の失敗まで見送りに倒しても合格する。
/// store の失敗を tick の `Err` にすることを確かめる試験は他に無い。
#[tokio::test]
async fn dispatch_project_row_missing_store_failure_fails_the_tick() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("celeris.sqlite3");
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open(&db).unwrap());
    let plain = ready_task(dir.path(), "plain");
    store.insert(&plain).unwrap();
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch("ALTER TABLE projects RENAME COLUMN request TO request_gone;")
        .unwrap();
    let mut d = dispatcher(store.clone(), slow_adapter(), 4);
    let report = tick_after_repo_facts(&mut d).expect("no task reads the project row yet");
    assert_eq!(report.dispatched, 1, "the plain task is dispatched");

    let mut with_project = ready_task(dir.path(), "with-project");
    with_project.project_id = Some(ProjectId::new());
    store.insert(&with_project).unwrap();
    let err = tick_after_repo_facts(&mut d)
        .expect_err("a store failure while reading the project row fails the tick");

    let text = err.to_string();
    assert!(text.contains("no such column: p.request"), "{text}");
    let after = store.get(with_project.id).unwrap().unwrap();
    assert_eq!(after.status, Status::Ready);
    assert_eq!(worker_started(&store, with_project.id), 0);
}

fn reviewer_started(store: &SqliteStore, id: TaskId) -> usize {
    (store.events_for(id).unwrap().iter())
        .filter(|(_, e)| {
            matches!(
                e,
                Event::WorkerStarted {
                    role: Some(RunRole::Reviewer),
                    ..
                }
            )
        })
        .count()
}

/// 不変条件（ADR 2026-11-21-strategy-evidence-contract D5.3 と付記 2026-12-05）: reviewer run を要する final review を待つ
/// task の案件の行が無ければ、`spawn_review` は reviewer を選ぶ前・target の同期（rebase・progress の追記）の前に見送る。
/// task は reviewing のまま events も worktree の HEAD も変わらず、reviewer run は起きない。tick は `Err` にならず、同じ tick
/// の他の task は dispatch される。
/// 既存の試験で検出できない理由: 上の `dispatch_project_row_missing_skips_only_that_task` は ready の task の admit だけを
/// 通る。reviewing の task は admit を通らず `recover_reviews` → `spawn_review` → `review_human_inputs` に来るので、その経路の
/// `Err`（と `Err` の前に済んだ target の同期）は検出できない。
#[tokio::test]
async fn dispatch_project_row_missing_final_review_skips_before_target_sync() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let ws = tempfile::tempdir().unwrap();
    let others = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut orphan = super::target_sync::reviewing_task(repo.path(), &store);
    orphan.acceptance = vec![Criterion {
        text: "reviewer".into(),
        check: Check::Reviewer,
    }];
    let missing = ProjectId::new();
    orphan.project_id = Some(missing);
    store.insert(&orphan).unwrap();
    let plain = ready_task(others.path(), "plain");
    store.insert(&plain).unwrap();
    let mut d = worktree_dispatcher(store.clone(), slow_adapter(), ws.path(), None);
    let wt = d.local_worktree_for(&orphan).unwrap();
    wt.ensure_blocking().unwrap();
    let head = super::target_sync::commit_file(&wt.dir, "task.txt", "task\n");
    super::target_sync::commit_file(repo.path(), "main.txt", "main\n");
    let events = store.events_for(orphan.id).unwrap().len();

    let report = tick_after_repo_facts(&mut d);

    let report =
        report.expect("a reviewing task with a missing project row must not fail the tick");
    assert_eq!(report.dispatched, 1, "only the plain task is dispatched");
    assert_eq!(worker_started(&store, plain.id), 1, "the plain task runs");
    let after = store.get(orphan.id).unwrap().unwrap();
    assert_eq!(after.status, Status::Reviewing, "the task stays reviewing");
    assert_eq!(
        store.events_for(orphan.id).unwrap().len(),
        events,
        "no event (no target sync progress, no ReviewTargetSynced, no WorkerStarted)"
    );
    assert_eq!(
        git_out(&wt.dir, &["rev-parse", "HEAD"]),
        head,
        "the worktree was not rebased onto the target"
    );
    assert_eq!(reviewer_started(&store, orphan.id), 0, "no reviewer run");
    assert!(store.runs_for_task(orphan.id).unwrap().is_empty());
}

/// 不変条件（同上）: 設計 review を待つ task の案件の行が無ければ、side review の共通の起動口 `start_side_review` は先頭で
/// `None` を返し（`Err` にしない。events・runs の行・reviewer run を作らない）、設計 review は待ちのまま残る。案件の行が戻れば
/// 次の tick で設計 review の run が起きる。dispatch の tick では admit の案件の行の gate が `design_review_hold` より前で止める
/// ので、tick は直す前から `Ok`（起動口だけが `Err` だった）。
/// 既存の試験で検出できない理由: `reviewer_side_run_*`・`health_review_*` は案件を持たない task だけを置き、起動口に案件の
/// 行の無い task を渡す試験は無い。
#[tokio::test]
async fn dispatch_project_row_missing_design_gate_waits_and_retries() {
    use super::health_review_design_gate::{DIGEST, STORE_PATH, checker_repo, stub, v3_plan_with};
    let repo = checker_repo(&stub("base"));
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut task = compound_task(repo.path());
    task.workspace = WorkspaceSpec::Local {
        path: repo.path().to_path_buf(),
        mode: None,
    };
    let missing = ProjectId::new();
    task.project_id = Some(missing);
    store.create_task(&task, vec![]).unwrap();
    let spec: task_core::ExecutionPlanSpec =
        serde_json::from_str(&v3_plan_with(STORE_PATH, true)).unwrap();
    store
        .append_event(
            task.id,
            &Event::DesignReviewRequested {
                plan_sha256: task_core::execution_plan::plan_sha256(&spec),
                plan: Box::new(spec),
                risk: task_core::design_review::RiskAssessment {
                    level: task_core::design_review::RiskLevel::High,
                    reasons: vec![format!("path_class:store:{STORE_PATH}")],
                },
                policy_sha256: Some(DIGEST.to_string()),
            },
        )
        .unwrap();
    let mut d = worktree_dispatcher(store.clone(), slow_adapter(), root.path(), None);
    d.config.execution.gate = task_core::GateMode::On;
    d.config.execution.limits = super::tree::tree_limits();
    let events = store.events_for(task.id).unwrap().len();

    tick_after_repo_facts(&mut d).expect("the admit gate stops before the design review hold");
    let started = d.start_side_review(
        &task,
        task_worker::ReviewRequest::default(),
        crate::dispatcher::design_gate::SideReviewKind::Design,
    );

    let started = started.expect("a missing project row must not fail the side review launcher");
    assert_eq!(started, None, "no design review run");
    let after = store.events_for(task.id).unwrap();
    assert_eq!(after.len(), events, "nothing is written");
    assert!(
        crate::health_review::design::pending_design_review(&after).is_some(),
        "the design review is still pending"
    );
    assert_eq!(reviewer_started(&store, task.id), 0);
    assert!(store.runs_for_task(task.id).unwrap().is_empty());
    assert_eq!(
        store.get(task.id).unwrap().unwrap().status,
        Status::Ready,
        "the task stays ready"
    );

    let mut project = titled_project("restored");
    project.id = missing;
    store.project_create(&project).unwrap();
    tick_after_repo_facts(&mut d).expect("tick with the project row back");
    assert_eq!(
        reviewer_started(&store, task.id),
        1,
        "the design review run starts on the next tick"
    );
}

/// 不変条件（同上）: 親の途中評価の root の案件の行が無ければ、共通の起動口は `None` を返す（`Err` にしない）。
/// `review::parent_evaluation::launch_all` は `None` で `continue` し、試行の記録（`ArtifactProduced`）を書かない。reviewer
/// run・runs の行・手元の run も作らない。直す前は `Err` で、`launch` が warn して、その tick の残りの判断・root・案件の評価
/// を起こさなかった（tick 自体は `Ok`）。
/// 既存の試験で検出できない理由: `project_controller_checkpoint_*` は案件の行がある root だけを置く。
#[tokio::test]
async fn dispatch_project_row_missing_parent_evaluation_counts_no_attempt() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut root = ready_task(dir.path(), "root");
    root.project_id = Some(ProjectId::new());
    store.insert(&root).unwrap();
    let mut d = dispatcher(store.clone(), slow_adapter(), 4);
    let kind = crate::dispatcher::design_gate::SideReviewKind::ParentEvaluation(
        crate::review::parent_evaluation::Subject {
            decision_id: "decision-1".into(),
            max_attempts: 3,
        },
    );

    let started = d.start_side_review(&root, task_worker::ReviewRequest::default(), kind);

    let started = started.expect("a missing project row must not fail the side review launcher");
    assert_eq!(
        started, None,
        "no evaluation run, so launch_all writes no attempt"
    );
    assert!(store.events_for(root.id).unwrap().is_empty(), "no event");
    assert!(store.runs_for_task(root.id).unwrap().is_empty());
    assert!(!d.supervisor.has_task_run(root.id), "no local run");
}
