//! 配送の CAS と event/付随書き込みの原子性を守る。既存の配送試験には閉じる操作も CAS 競合も無い。
use super::*;
use crate::op_writes::{OpWrites, WritesAlso};
use std::path::PathBuf;
use task_core::*;
use time::OffsetDateTime;
fn new_task(kind: TaskKind, status: Status) -> Task {
    let id = TaskId::new();
    let now = OffsetDateTime::now_utc();
    Task {
        harness_id: None,
        requirements: Default::default(),
        tree: None,
        paused_at: None,
        routing: None,
        mode: Default::default(),
        skills: Vec::new(),
        repos: Vec::new(),
        id,
        parent_id: None,
        kind,
        title: format!("{kind:?} task"),
        objective: "make it work".into(),
        acceptance: vec![Criterion {
            text: "a human is happy".into(),
            check: Check::Human,
        }],
        inputs: vec![],
        depends_on: vec![],
        status,
        priority: 0,
        worker_hint: WorkerHint {
            tier: Tier::Standard,
        },
        workspace: WorkspaceSpec::Local {
            path: PathBuf::from(id.to_string()),
            mode: None,
        },
        budget: Budget {
            max_turns: 10,
            max_wall_secs: 600,
            max_retries: 2,
            max_tokens: None,
        },
        attempts: 0,
        lease: None,
        created_at: now,
        updated_at: now,
        role: None,
        genre: None,
        aggregate: false,
        project_id: None,
        milestone_id: None,
        assignee: None,
        conversation: None,
        labels: Vec::new(),
        category: Default::default(),
    }
}
fn delivery(task: &Task) -> Delivery {
    serde_json::from_value(serde_json::json!({
        "task_id": task.id, "project_id": task.project_id.unwrap_or_default(), "repo_id": RepoId::new(),
        "repo":"example", "branch":"feature", "base":"base", "head":"head",
        "default_branch":"main", "department":"engineering", "review_run":"review-1", "worker_run":"worker-1",
        "criterion_idx":0, "decision":true, "state":"blocked", "detail":"gate failed", "release":"failed-release",
        "prepare_pid":null, "notification":null,
        "prepare_failure": {"head":"head", "release":"failed-release", "at":"2026-12-12T00:00:00Z"}
    })).unwrap()
}

fn setup() -> (SqliteStore, Task, Delivery) {
    let store = SqliteStore::open_in_memory().unwrap();
    let task = new_task(TaskKind::Execute, Status::Done);
    store.insert(&task).unwrap();
    let row = delivery(&task);
    assert!(store.delivery_save(None, &row).unwrap());
    (store, task, row)
}
#[test]
fn prepare_failure_inbox_close_checks_open_release_and_note() {
    let (store, task, row) = setup();
    let now = OffsetDateTime::now_utc();
    assert!(matches!(
        close_prepare_failure(
            &store,
            task.id,
            "other",
            PrepareFailureClose::WaitRelease,
            "human:t",
            now
        ),
        Err(crate::OpsError::InvalidState { .. })
    ));
    assert!(matches!(
        close_prepare_failure(
            &store,
            task.id,
            "failed-release",
            PrepareFailureClose::Dismissed { note: " ".into() },
            "human:t",
            now
        ),
        Err(crate::OpsError::Validation(_))
    ));
    assert_eq!(store.delivery_get(task.id).unwrap(), Some(row));
    assert!(store.events_for(task.id).unwrap().is_empty());
    let next = close_prepare_failure(
        &store,
        task.id,
        "failed-release",
        PrepareFailureClose::WaitRelease,
        "human:t",
        now,
    )
    .unwrap();
    assert_eq!(next.prepare_failure.unwrap().closed.unwrap().by, "human:t");
    assert_eq!(store.events_for(task.id).unwrap().len(), 1);
    assert!(matches!(
        close_prepare_failure(
            &store,
            task.id,
            "failed-release",
            PrepareFailureClose::WaitRelease,
            "human:t",
            now
        ),
        Err(crate::OpsError::InvalidState { .. })
    ));
    assert_eq!(store.events_for(task.id).unwrap().len(), 1);
}
#[test]
fn prepare_failure_inbox_close_requires_done() {
    let store = SqliteStore::open_in_memory().unwrap();
    let task = new_task(TaskKind::Execute, Status::Ready);
    store.insert(&task).unwrap();
    store.delivery_save(None, &delivery(&task)).unwrap();
    assert!(matches!(
        close_prepare_failure(
            &store,
            task.id,
            "failed-release",
            PrepareFailureClose::WaitRelease,
            "human:t",
            OffsetDateTime::now_utc()
        ),
        Err(crate::OpsError::InvalidState { .. })
    ));
    assert!(store.events_for(task.id).unwrap().is_empty());
}
struct Race<'a>(&'a SqliteStore);
impl OpWrites for Race<'_> {
    fn delivery_save(
        &self,
        previous: Option<&Delivery>,
        next: &Delivery,
        events: &[Event],
    ) -> Result<bool, StoreError> {
        let mut changed = previous.unwrap().clone();
        changed.detail = "concurrent write".into();
        assert!(self.0.delivery_save(previous, &changed)?);
        WritesAlso {
            store: self.0,
            also: |_: &rusqlite::Connection, _: TaskId| panic!("CAS loser must not call also"),
        }
        .delivery_save(previous, next, events)
    }
    fn transition(
        &self,
        _: TaskId,
        _: Trigger,
        _: Vec<Event>,
    ) -> Result<task_core::transition::Outcome, StoreError> {
        unreachable!()
    }
    fn append_event(&self, _: TaskId, _: &Event) -> Result<(), StoreError> {
        unreachable!()
    }
    fn integration_upsert(&self, _: &TaskRepoIntegrationState) -> Result<(), StoreError> {
        unreachable!()
    }
}
#[test]
fn prepare_failure_inbox_close_cas_loser_writes_no_event_or_also() {
    let (store, task, _) = setup();
    assert!(matches!(
        close_prepare_failure_via(
            &store,
            &Race(&store),
            task.id,
            "failed-release",
            PrepareFailureClose::WaitRelease,
            "human:t",
            OffsetDateTime::now_utc()
        ),
        Err(crate::OpsError::InvalidState { .. })
    ));
    let row = store.delivery_get(task.id).unwrap().unwrap();
    assert_eq!(row.detail, "concurrent write");
    assert!(row.open_prepare_failure().is_some());
    assert!(store.events_for(task.id).unwrap().is_empty());
}
#[test]
fn prepare_failure_inbox_close_also_failure_rolls_back() {
    let (store, task, row) = setup();
    let writes = WritesAlso {
        store: &store,
        also: |_: &rusqlite::Connection, _: TaskId| Err(StoreError::Invalid("injected".into())),
    };
    assert!(
        close_prepare_failure_via(
            &store,
            &writes,
            task.id,
            "failed-release",
            PrepareFailureClose::WaitRelease,
            "human:t",
            OffsetDateTime::now_utc()
        )
        .is_err()
    );
    assert_eq!(store.delivery_get(task.id).unwrap(), Some(row));
    assert!(store.events_for(task.id).unwrap().is_empty());
}

#[test]
fn prepare_failure_inbox_close_rejects_missing_or_stale_item() {
    for kind in ["missing", "ready", "head"] {
        let (store, task, previous) = setup();
        let mut row = previous.clone();
        match kind {
            "missing" => row.prepare_failure = None,
            "ready" => row.state = DeliveryState::Ready,
            _ => row.head = "new-head".into(),
        }
        assert!(store.delivery_save(Some(&previous), &row).unwrap());
        assert!(matches!(
            close_prepare_failure(
                &store,
                task.id,
                "failed-release",
                PrepareFailureClose::WaitRelease,
                "human:t",
                OffsetDateTime::now_utc()
            ),
            Err(crate::OpsError::InvalidState { .. })
        ));
        assert_eq!(store.delivery_get(task.id).unwrap(), Some(row));
        assert!(store.events_for(task.id).unwrap().is_empty());
    }
}

#[test]
fn prepare_failure_inbox_close_promoted_records_release_and_clock() {
    let (store, task, _) = setup();
    let now = OffsetDateTime::from_unix_timestamp(100).unwrap();
    let row = close_prepare_failure(
        &store,
        task.id,
        "failed-release",
        PrepareFailureClose::Promoted {
            release: "later-release".into(),
        },
        "daemon",
        now,
    )
    .unwrap();
    let closed = row.prepare_failure.unwrap().closed.unwrap();
    assert_eq!(closed.at, now);
    assert_eq!(closed.reason, PrepareFailureCloseReason::Promoted);
    assert_eq!(closed.release.as_deref(), Some("later-release"));
    assert_eq!(closed.by, "daemon");
    let events = store.events_for(task.id).unwrap();
    assert_eq!(events.len(), 1);
    assert!(
        matches!(&events[0].1, Event::DeliveryPrepareFailureClosed { reason: PrepareFailureCloseReason::Promoted, release: Some(release), .. } if release == "later-release")
    );
}
