//! ADR-0074 付記（2026-12-12）: daemon が計画の版の外で足した repair WU の行（review の repair・段の統合の repair）を、
//! `task_ops::replay` が events（`RepairScheduled.unit`）から作り直す。
//!
//! 守る不変条件: 計画を持つ task で daemon が repair WU を足し、その repair の run が走って task が done になった後、replay
//! （task・work unit・計画・決定）は DB と一致する。repair の行は key・kind・状態・依存・`plan_id`・`seq`・spec・`runs`・
//! `last_run_id` まで DB と同じで、`last_run_id` の run の行は replay にもある。逐次の計画（v1）では run の行も DB と一致し、
//! repair の run は replay でも repair の行に属する（`work_unit_id`）。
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
    // 並列の WU（v2）の run の行の `work_unit_id` は、repair に限らず replay では空のまま（WU の lease の `dispatch` の遷移が
    // `WorkerStarted` より先に積まれる。基準からの差。進捗の「未解決」）なので、ここでは run の行を突き合わせない。
    assert_replay_rebuilds_repair(&store, task.id, "repair-build-1");
}
