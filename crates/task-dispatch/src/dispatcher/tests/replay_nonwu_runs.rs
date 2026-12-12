//! WU に属さない run の行（planner run、計画を持たない task の worker run）を `task_ops::replay` が DB と同じに作ること、と WU の run の行の
//! `seq` を writer が WU の lease が書いた run 番号から書くこと（ADR-0072 付記〈2026-12-12、WU に属さない run と lease の run 番号〉）。
//!
//! 守る不変条件:
//! - planner run の行は replay でも role `planner`・`seq` はその task の planner run の通し番号（DB は planner の行の件数 + 1）。
//! - 計画を持たない task の worker run の行の `seq` は replay と DB で同じ（`dispatch_run` は `WorkerStarted` を積んだ後の
//!   `current_run_seq + 1` を書く。replay もその値を作る）。
//! - WU の run の行の `seq` は、その run の lease が WU の行に書いた `runs`（その WU の中の run 番号）と同じ。dispatch gate が読んだ WU の行
//!   （lease の前の写し）の `runs` が lease の前に変わっていても（人の replan が数を 0 に戻した後など）、写しの `runs + 1` を書かない。
//! - dispatch gate の `pending` → `ready` の昇格を古い写しから組んでも、既に lease を取って running の unit の行（状態・`runs`）を書き換えない
//!   （書き込みの transaction の中で読んだ行の状態が遷移の `from` と違えば書かない。ADR-0079 付記〈2026-12-10〉1.）。
//!
//! 既存の試験で検出できない理由: 共有の `tree::wu_run_replay_mismatches` は WU に属さない run の差を比べず、`replay_parallel_wu_runs.rs`
//! は WU の run だけを比べる。WU の run の行の `seq` の試験（`replay_parallel_wu_runs.rs`）は gate の写しと lease の間に WU の行が変わらない
//! 並びだけを走らせていた。
//!
//! 偽のアダプタ・一時ディレクトリ・in-memory の store だけで、実 LLM・外部ネットワーク・壁時計の比較に頼らない。

use super::*;

/// replay の run の差のうち task `task_id` の分を `"<run_id>: field=<f> replayed=<r> stored=<s>"` で返す（全欄。空なら DB と一致）。
fn run_diffs(store: &Arc<SqliteStore>, task_id: TaskId) -> Vec<String> {
    let (_, runs, _, _) =
        task_ops::replay::check_and_apply_execution(store.as_ref(), false).unwrap();
    runs.iter()
        .filter(|m| m.task_id == task_id)
        .map(|m| {
            format!(
                "{}: field={} replayed={} stored={}",
                m.run_id, m.field, m.replayed, m.stored
            )
        })
        .collect()
}

/// 計画を持たない task の worker run 1 本（atomic）。DB の行と replay の行は全欄で一致する。
#[tokio::test]
async fn nonwu_run_rows_match_the_db_for_an_unplanned_worker_run() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(
        dir.path(),
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        0,
    );
    store.insert(&task).unwrap();
    let adapter = Arc::new(InstantAdapter {
        terminal: Terminal::Done {
            summary: "done".into(),
            evidence: vec![],
            usage: None,
        },
        delay: Duration::from_millis(1),
    });
    let mut d = dispatcher(store.clone(), adapter, 1);
    let report = run_until_idle(&mut d, 200).await;
    assert!(report.idle, "{report:?}");
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    let runs = store.runs_for_task(task.id).unwrap();
    assert!(
        runs.iter()
            .any(|r| r.work_unit_id.is_none() && r.role == task_core::RunIndexRole::Worker),
        "the task has an unplanned worker run: {runs:?}"
    );
    let diffs = run_diffs(&store, task.id);
    assert!(diffs.is_empty(), "replayed runs match the DB: {diffs:?}");
}

/// gate = on の compound task: planner run 1 本の後に WU a・b を走らせる。planner run の行は replay でも role planner・`seq` 1 で、
/// task の run の行は全欄で DB と一致する。
#[tokio::test]
async fn nonwu_run_rows_match_the_db_for_a_planner_run() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = compound_task(dir.path());
    store.insert(&task).unwrap();
    let valid_plan = plan_json(vec![wu_spec("a", &[]), wu_spec("b", &["a"])]);
    let adapter = Arc::new(PlannerScriptAdapter::new(
        vec![Some(valid_plan)],
        HashMap::new(),
    ));
    let mut d = dispatcher(store.clone(), adapter, 1);
    d.config.execution.gate = task_core::GateMode::On;
    let report = run_until_idle(&mut d, 400).await;
    assert!(report.idle, "{report:?}");
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    let runs = store.runs_for_task(task.id).unwrap();
    let planner: Vec<(&str, u32)> = runs
        .iter()
        .filter(|r| r.role == task_core::RunIndexRole::Planner)
        .map(|r| (r.run_id.as_str(), r.seq))
        .collect();
    assert_eq!(planner.len(), 1, "{runs:?}");
    assert_eq!(planner[0].1, 1, "{runs:?}");
    let diffs = run_diffs(&store, task.id);
    assert!(diffs.is_empty(), "replayed runs match the DB: {diffs:?}");
}

/// v2 の計画の WU a（段 build）を、run 2 本の後（`runs` 2）に dispatch gate が読み、その後で WU の行の数が 0 に戻り（人の replan が
/// 変えた unit の数を戻す。task 01M4FPAYXJWNM4N6R26PK2JM3W の WU p-plan-cur）、それから lease を取る。lease は今の行から `runs` を
/// 1 にする。run の行の `seq` も 1 で、gate の写しの `runs + 1`（3）ではない。
#[tokio::test]
async fn wu_run_row_seq_is_the_run_number_the_lease_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(
        dir.path(),
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        0,
    );
    store.insert(&task).unwrap();
    adopt_v2_plan(&store, task.id, &["build"], vec![v2_wu("a", "build", &[])]);
    let unit = |key: &str| {
        store
            .work_units_for(task.id)
            .unwrap()
            .into_iter()
            .find(|w| w.key == key)
            .unwrap()
    };
    let a = unit("a");
    assert_eq!(a.status, task_core::WorkUnitStatus::Ready, "{a:?}");
    // 2 本の run の後の行（gate が読む写し）。
    let mut after_two_runs = a.clone();
    after_two_runs.runs = 2;
    after_two_runs.retries = 1;
    store
        .work_unit_transition(
            task.id,
            after_two_runs,
            Event::WorkUnitTransitioned {
                work_unit_id: a.id.clone(),
                key: a.key.clone(),
                from: task_core::WorkUnitStatus::Ready,
                to: task_core::WorkUnitStatus::Ready,
                reason: "retry".into(),
                run_id: None,
            },
        )
        .unwrap();
    let gate_snapshot = unit("a");
    assert_eq!(gate_snapshot.runs, 2);
    // gate が読んだ後・lease の前に、replan が unit の数を 0 に戻す。
    let mut reset = gate_snapshot.clone();
    reset.runs = 0;
    reset.retries = 0;
    store
        .work_unit_transition(
            task.id,
            reset,
            Event::WorkUnitTransitioned {
                work_unit_id: a.id.clone(),
                key: a.key.clone(),
                from: task_core::WorkUnitStatus::Ready,
                to: task_core::WorkUnitStatus::Ready,
                reason: "replan v2".into(),
                run_id: None,
            },
        )
        .unwrap();
    let ttl = std::time::Duration::from_secs(60);
    assert!(store.acquire_lease(task.id, "phase:test", ttl).unwrap());
    let leased = store
        .acquire_work_unit_lease(task.id, &a.id, "run-a3", ttl, None, None)
        .unwrap();
    assert_eq!(leased, Some(1), "the lease counts from the current row");
    let adapter = Arc::new(InstantAdapter {
        terminal: Terminal::Done {
            summary: "done".into(),
            evidence: vec![],
            usage: None,
        },
        delay: Duration::from_millis(1),
    });
    let d = dispatcher(store.clone(), adapter, 1);
    let mut extras = RunExtras::default();
    d.start_work_unit_run(
        task.id,
        &gate_snapshot,
        "run-a3",
        "instant",
        "test-model",
        None,
        &mut extras,
        leased,
    )
    .unwrap();
    let row = unit("a");
    let run = store.run_index_get("run-a3").unwrap().unwrap();
    assert_eq!(row.runs, 1, "{row:?}");
    assert_eq!(
        (run.work_unit_id.as_deref(), run.seq),
        (Some(a.id.as_str()), row.runs),
        "the run row carries the run number the lease wrote: {run:?}"
    );
}

/// dispatch gate の昇格を古い写し（WU b が `pending` のときに読んだ行）から組んでも、その後で lease を取って running になった b の行
/// （状態・`runs`・`last_run_id`）は書き換えない（task 01M44FP86J0JAAKENF8SGBZ36B の WU post-gates は、2026-10-04 の writer の段の統合の
/// 完了が古い写しの行を丸ごと書いて running の行を `ready`・`runs` 0 に戻し、次の run の `seq` が重複した）。
#[tokio::test]
async fn stale_dependency_promotion_keeps_the_leased_unit_row() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(
        dir.path(),
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        0,
    );
    store.insert(&task).unwrap();
    adopt_v2_plan(
        &store,
        task.id,
        &["build"],
        vec![v2_wu("a", "build", &[]), v2_wu("b", "build", &["a"])],
    );
    let unit = |key: &str| {
        store
            .work_units_for(task.id)
            .unwrap()
            .into_iter()
            .find(|w| w.key == key)
            .unwrap()
    };
    let a = unit("a");
    let mut done = a.clone();
    done.status = task_core::WorkUnitStatus::Done;
    store
        .work_unit_transition(
            task.id,
            done,
            Event::WorkUnitTransitioned {
                work_unit_id: a.id.clone(),
                key: a.key.clone(),
                from: task_core::WorkUnitStatus::Ready,
                to: task_core::WorkUnitStatus::Done,
                reason: "completed".into(),
                run_id: None,
            },
        )
        .unwrap();
    let stale = store.work_units_for(task.id).unwrap();
    assert_eq!(unit("b").status, task_core::WorkUnitStatus::Pending);
    let adapter = Arc::new(InstantAdapter {
        terminal: Terminal::Done {
            summary: "done".into(),
            evidence: vec![],
            usage: None,
        },
        delay: Duration::from_millis(1),
    });
    let d = dispatcher(store.clone(), adapter, 1);
    assert!(d.promote_newly_ready(task.id, &stale).unwrap());
    let b = unit("b");
    assert_eq!(b.status, task_core::WorkUnitStatus::Ready, "{b:?}");
    let ttl = std::time::Duration::from_secs(60);
    assert!(store.acquire_lease(task.id, "phase:test", ttl).unwrap());
    let leased = store
        .acquire_work_unit_lease(task.id, &b.id, "run-b1", ttl, None, None)
        .unwrap();
    assert_eq!(leased, Some(1));
    let promotions_before = dependency_ready_count(&store, task.id, &b.id);
    // 古い写し（b は pending）から昇格を組み直して書く。
    d.promote_newly_ready(task.id, &stale).unwrap();
    let b = unit("b");
    assert_eq!(
        (b.status, b.runs, b.last_run_id.as_deref()),
        (task_core::WorkUnitStatus::Running, 1, Some("run-b1")),
        "{b:?}"
    );
    assert_eq!(
        dependency_ready_count(&store, task.id, &b.id),
        promotions_before,
        "no second dependency_ready for the running unit"
    );
}

fn dependency_ready_count(store: &Arc<SqliteStore>, task_id: TaskId, wu_id: &str) -> usize {
    store
        .events_for(task_id)
        .unwrap()
        .iter()
        .filter(|(_, e)| {
            matches!(e, Event::WorkUnitTransitioned { work_unit_id, reason, .. }
                if work_unit_id == wu_id && reason == "dependency_ready")
        })
        .count()
}
