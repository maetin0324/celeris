//! ADR 2026-12-12-delivery-prepare-failure-inbox §10。
//! 初回の Reopen、再失敗の項目の一意性、head を含む release の昇格による閉鎖を守る。
//! 既存試験は部署の message だけを検査し、受信箱と昇格後の閉鎖を検査しない。
use super::tests::{advance_bundled, cfg_for, register_repo, repository, stored_delivery};
use super::*;
use std::fs;
use task_core::{SqliteStore, Trigger};

fn failed_prepare() -> (
    SqliteStore,
    tempfile::TempDir,
    tempfile::TempDir,
    Config,
    Delivery,
) {
    let (store, mut d) = stored_delivery();
    let (repo, commits) = repository();
    let releases = tempfile::tempdir().unwrap();
    let cfg = cfg_for(repo.path(), releases.path());
    d.head = commits.head;
    d.base = commits.base;
    git_text(repo.path(), &["merge", "--ff-only", "feature"]).unwrap();
    register_repo(&store, &d, repo.path());
    d.state = State::Blocked;
    d.detail = "リリース準備に失敗しました。ログ: prepare.log".into();
    d.release = Some(d.head[..12].to_string());
    let dir = releases.path().join(d.release.as_ref().unwrap());
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("gate.json"),
        r#"{"ok":false,"failed_step":"cargo-test"}"#,
    )
    .unwrap();
    store.delivery_save(None, &d).unwrap();
    (store, repo, releases, cfg, d)
}

fn item_count(store: &SqliteStore, cfg: &Config, d: &Delivery) -> usize {
    let ctx = task_ops::view::ViewContext {
        workspace_roots: cfg.workspace_roots(),
        retry_backoff_base: Duration::from_secs(1),
        retry_backoff_max: Duration::from_secs(60),
        max_requeues: 3,
        clusters: Default::default(),
    };
    task_ops::human_inbox::human_inbox_touching(
        store,
        None,
        &ctx,
        OffsetDateTime::now_utc(),
        &|_, _| Vec::new(),
        &[d.task_id].into_iter().collect(),
    )
    .unwrap()
    .items
    .len()
}

fn exhaust_repair(store: &SqliteStore, cfg: &Config, d: &Delivery) {
    advance_bundled(store, cfg, d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(store.get(d.task_id).unwrap().unwrap().status, Status::Ready);
    for trigger in [Trigger::Dispatch, Trigger::WorkerDone, Trigger::ReviewPass] {
        store.apply_transition(d.task_id, trigger, None).unwrap();
    }
    assert_eq!(store.get(d.task_id).unwrap().unwrap().status, Status::Done);
}

#[test]
fn prepare_failure_inbox_first_failure_reopens_without_an_item() {
    let (store, _repo, _releases, cfg, d) = failed_prepare();
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(store.get(d.task_id).unwrap().unwrap().status, Status::Ready);
    let comments = store.comments_for(d.task_id).unwrap();
    assert_eq!(
        comments
            .iter()
            .filter(|c| c.author_kind == task_core::CommentAuthorKind::System
                && c.body.starts_with("[delivery-repair]"))
            .count(),
        1
    );
    assert_eq!(item_count(&store, &cfg, &d), 0);
}

#[test]
fn prepare_failure_inbox_second_failure_opens_one_item_per_head() {
    let (store, _repo, _releases, cfg, d) = failed_prepare();
    exhaust_repair(&store, &cfg, &d);
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(
        store
            .message_list("engineering", Some(d.project_id), 20)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        item_count(&store, &cfg, &d),
        1,
        "second prepare failure must open one inbox item"
    );
    let notified = store.delivery_get(d.task_id).unwrap().unwrap();
    assert!(notified.notification.is_some());
    for _ in 0..3 {
        advance_bundled(&store, &cfg, &notified, OffsetDateTime::now_utc()).unwrap();
        assert_eq!(item_count(&store, &cfg, &d), 1);
    }
    // daemon のメモリを使わず、永続行を読み直して再起動を模す。
    let restarted = store.delivery_get(d.task_id).unwrap().unwrap();
    advance_bundled(&store, &cfg, &restarted, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(item_count(&store, &cfg, &d), 1);
    assert_eq!(
        store
            .events_for(d.task_id)
            .unwrap()
            .iter()
            .filter(|(_, event)| { matches!(event, Event::DeliveryPrepareFailed { .. }) })
            .count(),
        1,
        "repeated ticks must persist the failure only once"
    );
    assert_eq!(
        store
            .message_list("engineering", Some(d.project_id), 20)
            .unwrap()
            .len(),
        1
    );
}

fn promoted(root: &Path, commit: &str) {
    let sha12 = &commit[..12];
    let dir = root.join(sha12);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("manifest.json"), serde_json::to_vec(&serde_json::json!({
        "sha": commit, "sha12": sha12, "ref": "main", "built_at": "2026-12-12T00:00:00Z", "schema_version": 1
    })).unwrap()).unwrap();
    fs::write(
        dir.join("promoted.json"),
        r#"{"promoted_at":"2026-12-12T01:00:00Z","mode":"normal","from":null}"#,
    )
    .unwrap();
    assert!(
        crate::releases::scan(root, None)
            .items
            .iter()
            .any(|r| r.sha12 == sha12 && r.promoted_at.is_some())
    );
}

#[test]
fn prepare_failure_inbox_later_promoted_release_containing_the_head_closes_it() {
    let (store, repo, releases, cfg, d) = failed_prepare();
    exhaust_repair(&store, &cfg, &d);
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(
        item_count(&store, &cfg, &d),
        1,
        "promotion scenario requires an open second-failure inbox item"
    );
    // base は head を含まない。一方、main の次の commit は head の子孫。
    promoted(releases.path(), &d.base);
    let saved = store.delivery_get(d.task_id).unwrap().unwrap();
    advance_bundled(&store, &cfg, &saved, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(
        item_count(&store, &cfg, &d),
        1,
        "unrelated promoted release must not close the item"
    );
    git_text(
        repo.path(),
        &["commit", "--allow-empty", "-m", "later release"],
    )
    .unwrap();
    let later = sha(repo.path(), "HEAD").unwrap();
    promoted(releases.path(), &later);
    let saved = store.delivery_get(d.task_id).unwrap().unwrap();
    assert!(
        saved.notification.is_some(),
        "closure must run before notification's early return"
    );
    advance_bundled(&store, &cfg, &saved, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(
        item_count(&store, &cfg, &d),
        0,
        "promoted descendant must close the item"
    );
    let closed = store
        .delivery_get(d.task_id)
        .unwrap()
        .unwrap()
        .prepare_failure
        .unwrap()
        .closed
        .unwrap();
    assert_eq!(
        closed.reason,
        task_core::PrepareFailureCloseReason::Promoted
    );
    assert_eq!(closed.release.as_deref(), Some(&later[..12]));
    assert_eq!(closed.by, "daemon");
}
