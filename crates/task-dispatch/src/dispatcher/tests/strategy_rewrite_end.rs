//! 付記 2026-12-11（pivot-fix4）D5（unit repair-2）: driver は試行の end の直後に案件を pause する。end の時点で走っていた
//! worker の run が drain の間に `WorkerDone` で終わっても、`spawn_review`（worker 完了の経路と次 tick の `recover_reviews`）は
//! reviewer の run を起こさず、task は reviewing のまま残る。案件を再開すると同じ review を起こす。
//!
//! 守る不変条件: 案件の停止の間は、ready の task（`ready_tasks`）だけでなく review の run も起きない（end の後の新しい run 0）。
//! 既存の試験で検出できない理由: 停止の試験（`task_waits.rs`・`project_recovery.rs`）は ready の task の dispatch と controller の
//! 評価だけを見て、停止の前に走り始め停止の後に終わる run の review を通さない。偽のアダプタと一時ディレクトリだけで、外部ネットワークに出ない。

use super::*;

fn project(store: &SqliteStore) -> task_core::Project {
    let now = OffsetDateTime::now_utc();
    let p = task_core::Project {
        id: task_core::ProjectId::new(),
        title: "pivot".into(),
        request: "pivot".into(),
        status: task_core::ProjectStatus::Active,
        workspace: None,
        archived_at: None,
        paused_from: None,
        auto_advance: false,
        slug: None,
        created_at: now,
        updated_at: now,
    };
    store.project_create(&p).unwrap();
    p
}

fn set_status(store: &SqliteStore, p: &task_core::Project, status: task_core::ProjectStatus) {
    assert!(
        store
            .write_tx(|tx| SqliteStore::project_set_status_tx(tx, p.id, status))
            .unwrap()
    );
}

#[tokio::test]
async fn strategy_rewrite_end_paused_project_spawns_no_review_until_resumed() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let p = project(&store);
    let mut task = new_task(
        dir.path(),
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        0,
    );
    task.project_id = Some(p.id);
    store.insert(&task).unwrap();
    store
        .apply_transition(task.id, Trigger::Dispatch, None)
        .unwrap();
    // 試行の end: worker の run が走っている間に driver が案件を pause する。
    set_status(&store, &p, task_core::ProjectStatus::Paused);
    store
        .apply_transition(task.id, Trigger::WorkerDone, None)
        .unwrap();
    let mut d = dispatcher(store.clone(), done_adapter(), 1);
    let subject = ReviewSubject {
        summary: "ok".into(),
        evidence: vec![],
    };
    assert!(
        !d.spawn_review(task.id, "run-at-end".into(), &subject)
            .unwrap(),
        "the paused project spawns no review after the worker run ends"
    );
    d.recover_reviews().unwrap();
    assert!(!d.supervisor.is_reviewing(task.id));
    assert_eq!(
        store.get(task.id).unwrap().unwrap().status,
        Status::Reviewing
    );
    // 再開の後は同じ review を起こす（止めた review を失わない）。
    set_status(&store, &p, task_core::ProjectStatus::Active);
    assert!(
        d.spawn_review(task.id, "run-at-end".into(), &subject)
            .unwrap()
    );
}
