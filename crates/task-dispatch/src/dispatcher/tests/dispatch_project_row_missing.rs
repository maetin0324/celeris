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

    let report = d.tick();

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
    let report = d.tick().expect("no task reads the project row yet");
    assert_eq!(report.dispatched, 1, "the plain task is dispatched");

    let mut with_project = ready_task(dir.path(), "with-project");
    with_project.project_id = Some(ProjectId::new());
    store.insert(&with_project).unwrap();
    let err = d
        .tick()
        .expect_err("a store failure while reading the project row fails the tick");

    let text = err.to_string();
    assert!(text.contains("no such column: p.request"), "{text}");
    let after = store.get(with_project.id).unwrap().unwrap();
    assert_eq!(after.status, Status::Ready);
    assert_eq!(worker_started(&store, with_project.id), 0);
}
