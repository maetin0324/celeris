//! ADR-0074 付記（2026-12-12）: daemon が計画の版の外で足した repair WU の行（review の repair・段の統合の repair）を、
//! `task_ops::replay` が events（`RepairScheduled.unit`）から作り直す。
//!
//! 守る不変条件: 計画を持つ task で daemon が repair WU を足し、その repair の run が走って task が done になった後、replay
//! （task・work unit・計画・決定）は DB と一致する。repair の行は key・kind・状態・依存・`plan_id`・`seq`・spec・`runs`・
//! `last_run_id` まで DB と同じで、`last_run_id` の run の行は replay にもある。run の行も逐次の計画（v1）・並列の WU（v2）の
//! どちらでも DB と一致し、repair の run は replay でも repair の行に属する（`work_unit_id`。v2 は ADR-0072 付記〈2026-12-12、
//! 並列 WU の run〉）。
//!
//! 既存の試験で検出できない理由: review・統合の repair の e2e の試験（`review.rs` の
//! `final_review_repair_includes_all_unit_paths_and_task_diff_checks`、`work_units.rs` の
//! `integration_check_failure_is_repaired_when_classified`）は repair の行の objective と task の done を見るが replay を見ない。
//! 共有の `tree::assert_replay_is_clean` を使う試験は repair を走らせないか、`needed_before_hold_writers.rs` の review・統合の
//! repair の試験のように repair の行の `presence` の差を例外として許していた（この変更で例外を消した）。repair の run を走らせた後の
//! replay を突き合わせる試験は無かった。
//!
//! 偽のアダプタ・一時ディレクトリ・一時の git repo だけで、実 LLM・外部ネットワーク・壁時計の比較に頼らない。

use super::*;

/// replay の差（task・work unit・計画・決定）を決定的な文字列で返す（空なら DB と一致）。run の行の差は [`run_diffs`]。
fn replay_diffs(store: &Arc<SqliteStore>) -> Vec<String> {
    let report = task_ops::replay::replay(store.as_ref()).unwrap();
    let (wu, _runs, plans, _) =
        task_ops::replay::check_and_apply_execution(store.as_ref(), false).unwrap();
    let (decisions, _) =
        task_ops::replay::check_and_apply_decisions(store.as_ref(), false).unwrap();
    report
        .mismatches
        .iter()
        .map(|m| format!("{m:?}"))
        .chain(wu.iter().map(|m| format!("{m:?}")))
        .chain(plans.iter().map(|m| format!("{m:?}")))
        .chain(decisions.iter().map(|m| format!("{m:?}")))
        .collect()
}

/// replay の run の行の差。
fn run_diffs(store: &Arc<SqliteStore>) -> Vec<String> {
    let (_, runs, _, _) =
        task_ops::replay::check_and_apply_execution(store.as_ref(), false).unwrap();
    runs.iter().map(|m| format!("{m:?}")).collect()
}

/// replay が作った repair の行 `key`（DB と同じ id・kind repair・done・run 1 本・`last_run_id` の run の行が replay にある）と、
/// replay の差（task・work unit・計画・決定）が無いこと。replay が作った repair の行と run の行を返す。
fn assert_replay_rebuilds_repair(
    store: &Arc<SqliteStore>,
    task_id: TaskId,
    key: &str,
) -> (task_core::WorkUnitRow, task_core::RunRow) {
    let events = store.event_rows_for(task_id, None, usize::MAX).unwrap();
    let (units, runs) = task_ops::replay::rebuild_work_units_and_runs(task_id, &events);
    let stored = store.work_units_for(task_id).unwrap();
    let stored_repair = stored
        .iter()
        .find(|u| u.key == key)
        .unwrap_or_else(|| panic!("the daemon added {key}: {stored:?}"));
    let repair = units
        .iter()
        .find(|u| u.key == key)
        .unwrap_or_else(|| panic!("replay builds the repair row {key}: {units:?}"));
    assert_eq!(
        (repair.id.as_str(), repair.kind, repair.status, repair.runs),
        (
            stored_repair.id.as_str(),
            task_core::WorkUnitKind::Repair,
            task_core::WorkUnitStatus::Done,
            1
        ),
        "{repair:?}"
    );
    let run = runs
        .iter()
        .find(|r| Some(r.run_id.as_str()) == repair.last_run_id.as_deref())
        .unwrap_or_else(|| {
            panic!("the repair's last run is in the replayed runs: {repair:?} {runs:?}")
        })
        .clone();
    let diffs = replay_diffs(store);
    assert!(diffs.is_empty(), "replay matches the DB: {diffs:?}");
    (repair.clone(), run)
}

/// review の repair（`Dispatcher::try_review_repair` → `apply_review_repair` → `review_repair_apply`）: 計画 v1（unit a）を持つ
/// task の最終 review で fmt 相当の検査だけが落ち、daemon が repair-1 を計画の版の外に足す。repair-1 の run が `.repair-done` を
/// 作り、再 review が通って done になる。replay は repair-1 の行と run を DB と同じに作る。
#[tokio::test]
async fn replay_rebuilds_the_review_repair_row_and_its_run() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(
        dir.path(),
        Check::Command {
            cmd: "echo 'cargo fmt --check' >/dev/null; test -f .repair-done".into(),
            expect_exit: 0,
        },
        2,
    );
    store.insert(&task).unwrap();
    task_ops::execution::adopt_plan(
        store.as_ref(),
        task.id,
        task_core::ExecutionPlanSpec::v1("one unit".into(), vec![wu_spec("a", &[])]),
        task_core::PlanOrigin::Fixture,
        None,
        task_core::ExecutionLimits::default(),
        OffsetDateTime::now_utc(),
    )
    .unwrap();
    let adapter = Arc::new(RepairFsAdapter(WuScriptAdapter::new(HashMap::new())));
    let mut d = dispatcher(store.clone(), adapter, 1);
    assert!(run_until_idle(&mut d, 400).await.idle);
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    let plan = store.execution_plan_active(task.id).unwrap().unwrap();
    assert_eq!(
        (plan.version, plan.origin),
        (1, task_core::PlanOrigin::Fixture),
        "the review repair does not add a plan version"
    );
    assert!(events_of(&store, task.id).iter().any(|e| matches!(
        e,
        Event::RepairScheduled { key, origin, .. }
            if key == "repair-1" && *origin == task_core::execution::RepairOrigin::Review
    )));
    let (repair, run) = assert_replay_rebuilds_repair(&store, task.id, "repair-1");
    // 逐次の計画では run の行も一致し、repair の run は replay でも repair の行に属する。
    assert_eq!(run.work_unit_id.as_deref(), Some(repair.id.as_str()));
    let runs = run_diffs(&store);
    assert!(runs.is_empty(), "replayed runs match the DB: {runs:?}");
}

/// 段の統合の repair（`Dispatcher::on_integration_finished` → `schedule_integration_check_repair` → `add_integration_repair`）:
/// v2 の段 build（a・b）の統合後の検査（b の `rustfmt --check` 相当）が落ち、daemon が repair-build-1 を足して統合 WU を
/// それに依存させる。repair の run が直し、統合が済んで done になる。replay は repair-build-1 の行（段・依存を含む）と run を
/// DB と同じに作り、統合 WU の依存にも repair の key を足す。
#[tokio::test]
async fn replay_rebuilds_the_integration_repair_row_and_its_run() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = parallel_task(repo.path(), "true");
    store.insert(&task).unwrap();
    let a = v2_wu("a", "build", &[]);
    let mut b = v2_wu("b", "build", &[]);
    // WU b の検査は b の worktree では通るが、統合後（a の fmt-bad.txt が入る）に落ちる。
    b.checks = vec![task_core::WorkUnitCheck {
        cmd: "test ! -f fmt-bad.txt # rustfmt --check".into(),
        expect_exit: 0,
        scope: false,
    }];
    adopt_v2_plan(&store, task.id, &["build"], vec![a, b]);
    let adapter = Arc::new(
        ParallelWuAdapter::new(Duration::from_millis(20))
            .with_file("a", "fmt-bad.txt", "x")
            .with_file("b", "b.txt", "b")
            .with_action("repair-build-1", |cwd| {
                std::fs::remove_file(cwd.join("fmt-bad.txt")).unwrap();
            }),
    );
    let mut d = parallel_dispatcher(store.clone(), adapter, root.path(), 3, 3, 3);
    run_until_idle(&mut d, 800).await;
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    let units = store.work_units_for(task.id).unwrap();
    let integ = units
        .iter()
        .find(|u| u.key == "integrate-build")
        .expect("integration unit");
    assert!(
        integ.depends_on.contains(&"repair-build-1".to_string()),
        "{integ:?}"
    );
    assert!(events_of(&store, task.id).iter().any(|e| matches!(
        e,
        Event::RepairScheduled { key, origin, .. }
            if key == "repair-build-1"
                && *origin == task_core::execution::RepairOrigin::Integration
    )));
    let (repair, run) = assert_replay_rebuilds_repair(&store, task.id, "repair-build-1");
    // 並列の WU（v2）でも run の行は一致する（WU の lease の `dispatch` の遷移が `WorkerStarted` より先に積まれても、replay は
    // run をその WU に結ぶ。ADR-0072 付記〈2026-12-12、並列 WU の run〉）。repair の run は replay でも repair の行に属する。
    assert_eq!(run.work_unit_id.as_deref(), Some(repair.id.as_str()));
    let runs = run_diffs(&store);
    assert!(runs.is_empty(), "replayed runs match the DB: {runs:?}");
}

/// ADR-0074 付記（2026-12-12、暗黙の main）: 計画を持たない task の repair（`repair_unit_rows`）は暗黙の WorkUnit を unit main（`done`）として
/// 実体化した版 v1（出どころ `repair`）を作る。replay も main を `done` で作り、task・work unit・run・計画・決定のすべてで DB と一致する。
///
/// 守る不変条件: DB の main は `done`・run 0 本・`last_run_id` 無し（task の run は main に属さない）で、replay の main も同じ値。版の行の
/// `seq` は writer と同じ（main が 0）。replay の差（task・work unit・計画・決定）は例外なしに空。run の行は、repair の前の atomic の worker
/// run（DB の `work_unit_id` が無い）の `seq` が DB で 1 大きい既知の差（`dispatch_run` の `run_index_start` は `WorkerStarted` を積んだ後の
/// `current_run_seq` に 1 を足す。`review.rs` の
/// `reviewer_run_usage_is_recorded_in_the_runs_index_and_survives_replay_check` の注記と同じ。暗黙の main と関係しない）だけで、他の欄・他の run は
/// DB と一致する。
///
/// 既存の試験で検出できない理由: 計画を持たない task の review・統合の repair の試験（`review.rs` の
/// `a_format_only_review_failure_is_repaired_without_consuming_attempts`、`target_sync.rs` の
/// `integration_repair_schedules_atomic_and_preserves_results`・`integration_repair_resumes_without_target_advance_once`）は DB の行と
/// events を見るが replay を見ない。上の 2 件は計画を持つ task で走る。
fn assert_replay_rebuilds_implicit_main(store: &Arc<SqliteStore>, task_id: TaskId) {
    let plan = store.execution_plan_active(task_id).unwrap().unwrap();
    assert_eq!(
        (plan.version, plan.origin),
        (1, task_core::PlanOrigin::Repair),
        "the repair materializes the implicit unit in a plan v1 of origin repair"
    );
    let stored = store.work_units_for(task_id).unwrap();
    let main = stored
        .iter()
        .find(|u| u.key == "main")
        .unwrap_or_else(|| panic!("the repair writes the implicit main: {stored:?}"));
    assert_eq!(
        (main.status, main.runs, main.last_run_id.as_deref()),
        (task_core::WorkUnitStatus::Done, 0, None),
        "{main:?}"
    );
    let events = store.event_rows_for(task_id, None, usize::MAX).unwrap();
    let (units, _) = task_ops::replay::rebuild_work_units_and_runs(task_id, &events);
    let replayed = units
        .iter()
        .find(|u| u.key == "main")
        .unwrap_or_else(|| panic!("replay builds the implicit main: {units:?}"));
    assert_eq!(
        replayed.status,
        task_core::WorkUnitStatus::Done,
        "{replayed:?}"
    );
    assert_eq!(replayed.seq, 0, "{replayed:?}");
    let diffs = replay_diffs(store);
    assert!(diffs.is_empty(), "replay matches the DB: {diffs:?}");
    let stored_runs = store.runs_for_task(task_id).unwrap();
    assert!(
        stored_runs
            .iter()
            .all(|r| r.work_unit_id.as_deref() != Some(main.id.as_str())),
        "no run belongs to the implicit main: {stored_runs:?}"
    );
    let (_, runs, _, _) =
        task_ops::replay::check_and_apply_execution(store.as_ref(), false).unwrap();
    let runs: Vec<(String, String, String, String)> = runs
        .into_iter()
        .map(|m| (m.run_id, m.field, m.replayed, m.stored))
        .collect();
    let atomic_seq_off_by_one: Vec<(String, String, String, String)> = stored_runs
        .iter()
        .filter(|r| r.work_unit_id.is_none() && r.role == task_core::RunIndexRole::Worker)
        .map(|r| {
            let seq = (r.seq - 1).to_string();
            (r.run_id.clone(), "seq".into(), seq, r.seq.to_string())
        })
        .collect();
    assert_eq!(runs, atomic_seq_off_by_one, "replayed runs match the DB");
}

/// review の repair（計画を持たない task）: task の run の後の最終 review で fmt 相当の検査だけが落ち、daemon が main（done）と repair-1
/// （ready）の版 v1 を作る。repair-1 の run が `.repair-done` を作り、再 review が通って done になる。
#[tokio::test]
async fn replay_rebuilds_the_implicit_main_of_an_unplanned_review_repair() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(
        dir.path(),
        Check::Command {
            cmd: "echo 'cargo fmt --check' >/dev/null; test -f .repair-done".into(),
            expect_exit: 0,
        },
        2,
    );
    store.insert(&task).unwrap();
    let adapter = Arc::new(RepairFsAdapter(WuScriptAdapter::new(HashMap::new())));
    let mut d = dispatcher(store.clone(), adapter, 1);
    assert!(run_until_idle(&mut d, 400).await.idle);
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    let units = store.work_units_for(task.id).unwrap();
    let repair = units.iter().find(|u| u.key == "repair-1").unwrap();
    assert_eq!(
        (repair.status, repair.runs),
        (task_core::WorkUnitStatus::Done, 1),
        "{repair:?}"
    );
    assert_replay_rebuilds_implicit_main(&store, task.id);
}

/// ADR-0120 の統合の repair（計画を持たない task）: review の前の target の同期が衝突し、daemon が main（done）と
/// integration-repair-1（ready）の版 v1 を作る。足した直後と、衝突を解いて review が通り done になった後のどちらでも replay は DB と一致する。
#[tokio::test]
async fn replay_rebuilds_the_implicit_main_of_an_unplanned_integration_repair() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let ws = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut task = super::target_sync::reviewing_task(repo.path(), &store);
    super::target_sync::set_check(&mut task, "git merge-base --is-ancestor main HEAD".into());
    store.insert(&task).unwrap();
    let mut d = worktree_dispatcher(
        store.clone(),
        super::target_sync::done_adapter(),
        ws.path(),
        None,
    );
    let wt = d.local_worktree_for(&task).unwrap();
    wt.ensure_blocking().unwrap();
    super::target_sync::commit_file(&wt.dir, "README.md", "task\n");
    let target = super::target_sync::commit_file(repo.path(), "README.md", "main\n");
    assert!(
        d.spawn_review(task.id, "worker".into(), &ReviewSubject::default())
            .unwrap()
    );
    let units = store.work_units_for(task.id).unwrap();
    assert_eq!(
        units.iter().map(|u| u.key.as_str()).collect::<Vec<_>>(),
        vec!["main", "integration-repair-1"]
    );
    assert_replay_rebuilds_implicit_main(&store, task.id);

    super::target_sync::resolve_repair_rebase(&wt.dir, &target, "main\ntask\n");
    assert!(run_until_idle(&mut d, 100).await.idle);
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    assert_replay_rebuilds_implicit_main(&store, task.id);
}
