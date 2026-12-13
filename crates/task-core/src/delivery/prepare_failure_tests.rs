use super::*;
use crate::Event;

fn legacy() -> serde_json::Value {
    serde_json::json!({
        "task_id": TaskId::new(), "project_id": ProjectId::new(), "repo_id": RepoId::new(),
        "repo": "repo", "branch": "branch", "base": "base", "head": "head",
        "default_branch": "main", "department": "operations",
        "review_run": "review", "worker_run": "worker", "criterion_idx": 0,
        "decision": true, "state": "blocked", "detail": "failed",
        "release": "release", "prepare_pid": null, "notification": null
    })
}

#[test]
fn prepare_failure_inbox_legacy_json_row_is_readable() {
    let store = SqliteStore::open_in_memory().unwrap();
    let json = legacy();
    let task_id: TaskId = serde_json::from_value(json["task_id"].clone()).unwrap();
    store.write_tx::<_, StoreError, _>(|conn| {
        conn.execute(
            "INSERT INTO tasks (id,status,kind,priority,created_at,json) VALUES (?1,'done','execute',0,'2026-12-12T00:00:00Z','{}')",
            [task_id.to_string()],
        )?;
        conn.execute("INSERT INTO deliveries (task_id,json) VALUES (?1,?2)", rusqlite::params![task_id.to_string(), json.to_string()])?;
        Ok(())
    }).unwrap();
    let row = store.delivery_get(task_id).unwrap().unwrap();
    assert_eq!(row.prepare_failure, None);
    assert!(row.open_prepare_failure().is_none());
    assert!(
        serde_json::to_value(row)
            .unwrap()
            .get("prepare_failure")
            .is_none()
    );
}

fn failure() -> PrepareFailure {
    PrepareFailure {
        head: "head".into(),
        release: "release".into(),
        at: OffsetDateTime::UNIX_EPOCH,
        closed: None,
    }
}

#[test]
fn prepare_failure_inbox_fields_round_trip_and_open_condition() {
    let mut row: Delivery = serde_json::from_value(legacy()).unwrap();
    row.prepare_failure = Some(failure());
    assert!(row.open_prepare_failure().is_some());
    assert_eq!(
        serde_json::from_str::<Delivery>(&serde_json::to_string(&row).unwrap()).unwrap(),
        row
    );
    row.state = DeliveryState::Ready;
    assert!(row.open_prepare_failure().is_none());
    row.state = DeliveryState::Blocked;
    row.head = "other".into();
    assert!(row.open_prepare_failure().is_none());
    row.head = "head".into();
    for reason in [
        PrepareFailureCloseReason::Promoted,
        PrepareFailureCloseReason::WaitRelease,
        PrepareFailureCloseReason::Dismissed,
    ] {
        row.prepare_failure.as_mut().unwrap().closed = Some(PrepareFailureClosed {
            at: OffsetDateTime::UNIX_EPOCH,
            reason,
            by: "daemon".into(),
            release: Some("later".into()),
            note: Some("handled".into()),
        });
        assert!(row.open_prepare_failure().is_none());
        assert_eq!(
            serde_json::from_str::<Delivery>(&serde_json::to_string(&row).unwrap()).unwrap(),
            row
        );
    }
}

#[test]
fn prepare_failure_inbox_cas_appends_events_only_for_winner() {
    let store = SqliteStore::open_in_memory().unwrap();
    let old: Delivery = serde_json::from_value(legacy()).unwrap();
    store.write_tx::<_, StoreError, _>(|conn| {
        conn.execute(
            "INSERT INTO tasks (id,status,kind,priority,created_at,json) VALUES (?1,'done','execute',0,'2026-12-12T00:00:00Z','{}')",
            [old.task_id.to_string()],
        )?;
        Ok(())
    }).unwrap();
    assert!(store.delivery_save(None, &old).unwrap());
    let mut next = old.clone();
    next.prepare_failure = Some(failure());
    let event = Event::DeliveryPrepareFailed {
        head: old.head.clone(),
        release: "release".into(),
        detail: "failed".into(),
    };
    let mut stale = old.clone();
    stale.detail = "stale".into();
    assert!(
        !store
            .delivery_save_with_events(Some(&stale), &next, std::slice::from_ref(&event))
            .unwrap()
    );
    assert!(store.events_for(old.task_id).unwrap().is_empty());
    assert!(
        store
            .delivery_save_with_events(Some(&old), &next, std::slice::from_ref(&event))
            .unwrap()
    );
    assert_eq!(store.events_for(old.task_id).unwrap().len(), 1);
    assert!(
        !store
            .delivery_save_with_events(Some(&old), &next, &[event])
            .unwrap()
    );
    assert_eq!(store.events_for(old.task_id).unwrap().len(), 1);
    assert_eq!(store.delivery_get(old.task_id).unwrap(), Some(next));
}
