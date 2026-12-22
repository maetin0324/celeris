use super::*;
use task_core::{
    Budget, NoticeQuery, SqliteStore, Task, TaskId, TaskKind, Tier, WorkerHint, WorkspaceSpec,
};

fn task(status: Status) -> Task {
    let now = OffsetDateTime::now_utc();
    Task {
        harness_id: None,
        requirements: Default::default(),
        tree: None,
        paused_at: None,
        routing: None,
        mode: Default::default(),
        skills: vec![],
        repos: vec![],
        id: TaskId::new(),
        parent_id: None,
        kind: TaskKind::Execute,
        title: "仕事".into(),
        objective: "確認".into(),
        acceptance: vec![],
        inputs: vec![],
        depends_on: vec![],
        status,
        priority: 0,
        worker_hint: WorkerHint {
            tier: Tier::Standard,
        },
        workspace: WorkspaceSpec::Local {
            path: "workspace".into(),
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
        labels: vec![],
        category: Default::default(),
    }
}
fn notices(store: &SqliteStore) -> Vec<task_core::Notice> {
    store.notice_list(&NoticeQuery::default()).unwrap().items
}

#[test]
fn notify_feed_same_event_twice_syncs_once_and_bundles_roots() {
    let store = SqliteStore::open_in_memory().unwrap();
    let first = task(Status::Done);
    store.insert(&first).unwrap();
    store
        .append_event(
            first.id,
            &Event::Transitioned {
                from: Status::Running,
                to: Status::Done,
                reason: "done".into(),
            },
        )
        .unwrap();
    let now = OffsetDateTime::now_utc() + time::Duration::seconds(1);
    assert_eq!(sync_notifications(&store, now).unwrap(), 1);
    assert_eq!(sync_notifications(&store, now).unwrap(), 0);
    assert_eq!(notices(&store).len(), 1);
    assert_eq!(notices(&store)[0].count, 1);
    let second = task(Status::Done);
    store.insert(&second).unwrap();
    store
        .append_event(
            second.id,
            &Event::Transitioned {
                from: Status::Running,
                to: Status::Done,
                reason: "done".into(),
            },
        )
        .unwrap();
    assert_eq!(sync_notifications(&store, now).unwrap(), 1);
    assert_eq!(notices(&store)[0].count, 2);
}

#[test]
fn notify_feed_inbox_events_and_child_completion_do_not_notify() {
    let store = SqliteStore::open_in_memory().unwrap();
    let parent = task(Status::Running);
    store.insert(&parent).unwrap();
    let mut child = task(Status::Done);
    child.parent_id = Some(parent.id);
    store.insert(&child).unwrap();
    for (id, event) in [
        (parent.id, Event::ApprovalRequested),
        (
            parent.id,
            Event::QuestionRaised {
                run_id: "r".into(),
                text: "判断は？".into(),
            },
        ),
        (
            parent.id,
            Event::Transitioned {
                from: Status::Running,
                to: Status::Failed,
                reason: "failed".into(),
            },
        ),
        (
            child.id,
            Event::Transitioned {
                from: Status::Running,
                to: Status::Done,
                reason: "done".into(),
            },
        ),
    ] {
        store.append_event(id, &event).unwrap();
    }
    assert_eq!(
        sync_notifications(
            &store,
            OffsetDateTime::now_utc() + time::Duration::seconds(1)
        )
        .unwrap(),
        0
    );
    assert!(notices(&store).is_empty());
}

#[test]
fn notify_feed_reports_route_only_level_zero_progress_result_bad_news() {
    use task_core::{OrgKind, OrgNode, Report, ReportId, ReportKind};
    let store = SqliteStore::open_in_memory().unwrap();
    let now = OffsetDateTime::now_utc();
    store
        .org_upsert(&OrgNode {
            profile: Default::default(),
            id: "secretary".into(),
            parent_id: None,
            name: "秘書".into(),
            kind: OrgKind::Secretary,
            genre: None,
            brief: String::new(),
            position: 0,
            created_at: now,
            updated_at: now,
        })
        .unwrap();
    for (kind, level) in [
        (ReportKind::Progress, 0),
        (ReportKind::Result, 0),
        (ReportKind::BadNews, 0),
        (ReportKind::Question, 0),
        (ReportKind::Proposal, 0),
        (ReportKind::BadNews, 1),
    ] {
        store
            .report_append(&Report {
                id: ReportId::new(),
                project_id: None,
                node_id: "secretary".into(),
                task_id: None,
                kind,
                level,
                headline: format!("{kind:?}"),
                body: String::new(),
                sources: vec![],
                read_at: None,
                created_at: now,
            })
            .unwrap();
    }
    assert_eq!(sync_notifications(&store, now).unwrap(), 3);
    assert_eq!(sync_notifications(&store, now).unwrap(), 0);
    let kinds: std::collections::HashSet<_> = notices(&store).iter().map(|n| n.kind).collect();
    assert!(kinds.contains(&NoticeKind::Report));
    assert!(kinds.contains(&NoticeKind::BadNews));
    assert_eq!(notices(&store).iter().map(|n| n.count).sum::<u32>(), 3);
}

#[test]
fn notify_feed_secretary_reply_only_for_node_messages() {
    use task_core::{Message, MessageId, MessageRole};
    let store = SqliteStore::open_in_memory().unwrap();
    let now = OffsetDateTime::now_utc();
    for role in [MessageRole::User, MessageRole::Node] {
        store
            .message_append(&Message {
                id: MessageId::new(),
                node_id: "secretary".into(),
                project_id: None,
                role,
                text: "返事".into(),
                run_id: None,
                task_id: None,
                metadata: None,
                created_at: now,
            })
            .unwrap();
    }
    assert_eq!(sync_notifications(&store, now).unwrap(), 1);
    assert_eq!(notices(&store)[0].kind, NoticeKind::SecretaryReply);
}

#[test]
fn notify_feed_delivery_ready_and_release_creation() {
    use task_core::{Delivery, DeliveryState, ProjectId, RepoId};
    let store = SqliteStore::open_in_memory().unwrap();
    let task = task(Status::Done);
    store.insert(&task).unwrap();
    let delivery = Delivery {
        task_id: task.id,
        project_id: ProjectId::new(),
        repo_id: RepoId::new(),
        repo: "repo".into(),
        branch: "branch".into(),
        base: "base".into(),
        head: "head".into(),
        target_sha: None,
        reviewed_sha: None,
        merge_candidate_sha: None,
        default_branch: "main".into(),
        department: "engineering".into(),
        review_run: "review".into(),
        worker_run: "worker".into(),
        criterion_idx: 0,
        decision: Some(true),
        state: DeliveryState::Ready,
        detail: String::new(),
        release: Some("abc123".into()),
        prepare_failure: None,
        prepare_pid: None,
        notification: None,
        pushed_at: None,
        push_error: None,
    };
    assert!(store.delivery_save(None, &delivery).unwrap());
    let now = OffsetDateTime::now_utc() + time::Duration::seconds(1);
    assert_eq!(sync_notifications(&store, now).unwrap(), 2);
    assert_eq!(sync_notifications(&store, now).unwrap(), 0);
    let found: std::collections::HashSet<_> = notices(&store).iter().map(|n| n.kind).collect();
    assert!(found.contains(&NoticeKind::Delivery));
    assert!(found.contains(&NoticeKind::Release));
}

/// ADR-0133 付記: 同期は前回の位置より後だけを読み、新しい出来事が無ければ書き込み接続を取らない。
/// 時計ではなく読んだ行（`FeedSyncStats`）と接続を取った回数（`lock_counts`）で固定する。
#[test]
fn notify_feed_sync_reads_only_new_sources_and_writes_nothing_when_idle() {
    use task_core::{
        Message, MessageId, MessageRole, OrgKind, OrgNode, Report, ReportId, ReportKind,
    };
    let store = SqliteStore::open_in_memory().unwrap();
    let now = OffsetDateTime::now_utc();
    store
        .org_upsert(&OrgNode {
            profile: Default::default(),
            id: "secretary".into(),
            parent_id: None,
            name: "秘書".into(),
            kind: OrgKind::Secretary,
            genre: None,
            brief: String::new(),
            position: 0,
            created_at: now,
            updated_at: now,
        })
        .unwrap();
    let report = |i: i64| Report {
        id: ReportId::new(),
        project_id: None,
        node_id: "secretary".into(),
        task_id: None,
        kind: ReportKind::Progress,
        level: 0,
        headline: format!("報告 {i}"),
        body: String::new(),
        sources: vec![],
        read_at: None,
        created_at: now - time::Duration::seconds(10_000 - i),
    };
    let message = |i: i64| Message {
        id: MessageId::new(),
        node_id: "secretary".into(),
        project_id: None,
        role: MessageRole::Node,
        text: "返事".into(),
        run_id: None,
        task_id: None,
        metadata: None,
        created_at: now - time::Duration::seconds(10_000 - i),
    };
    for i in 0..600 {
        store.report_append(&report(i)).unwrap();
    }
    for i in 0..300 {
        store.message_append(&message(i)).unwrap();
    }
    // 根の完了 100 件（events は 1 件あたり 40 行の履歴 + 完了）。
    for _ in 0..100 {
        let mut history: Vec<Event> = (0..40)
            .map(|_| Event::Transitioned {
                from: Status::Ready,
                to: Status::Ready,
                reason: "history".into(),
            })
            .collect();
        history.push(Event::Transitioned {
            from: Status::Running,
            to: Status::Done,
            reason: "done".into(),
        });
        store.create_task(&task(Status::Done), history).unwrap();
    }

    // events の時刻は書き込んだ時点なので、その後の時刻で同期する。
    let sync_at = OffsetDateTime::now_utc() + time::Duration::seconds(1);
    let mut recorded = 0;
    let mut rounds = 0;
    let idle = loop {
        rounds += 1;
        assert!(rounds < 50, "sync never settled");
        let before = store.lock_counts();
        let stats = sync_notifications_counted(&store, sync_at).unwrap();
        let locks = store.lock_counts().since(before);
        assert!(stats.events_scanned <= EVENT_BUDGET as u64, "{stats:?}");
        assert!(stats.reports_scanned <= SOURCE_PAGE as u64, "{stats:?}");
        assert!(stats.messages_scanned <= SOURCE_PAGE as u64, "{stats:?}");
        // 書き込みは記録と位置の更新をまとめた高々 1 回の transaction だけ。
        assert!(locks.writer <= 1, "{stats:?} {locks:?}");
        assert_eq!(
            locks.writer, stats.write_transactions,
            "{stats:?} {locks:?}"
        );
        recorded += stats.recorded;
        if stats.submitted == 0 && stats.events_scanned == 0 {
            break (stats, locks);
        }
    };
    // 取りこぼし無く全て数えた（報告 600・返事 300・根の完了 100）。
    assert_eq!(recorded, 1000);
    // 新しい出来事が無い同期は書き込み接続を一度も取らず、読むのは位置の行（閉区間の 1 件）だけ。
    let (stats, locks) = idle;
    assert_eq!(locks.writer, 0, "{stats:?} {locks:?}");
    assert!(
        stats.reports_scanned <= 1 && stats.messages_scanned <= 1,
        "{stats:?}"
    );
    assert!(locks.reader <= 10, "{locks:?}");

    // 1 件ずつ足すと、その分だけ読んで記録する。
    store.report_append(&report(9_000)).unwrap();
    store.message_append(&message(9_000)).unwrap();
    let stats = sync_notifications_counted(&store, sync_at).unwrap();
    assert_eq!(stats.submitted, 2, "{stats:?}");
    assert_eq!(stats.write_transactions, 1, "{stats:?}");
    assert_eq!(stats.recorded, 2, "{stats:?}");
    assert!(
        stats.reports_scanned <= 2 && stats.messages_scanned <= 2,
        "{stats:?}"
    );
}

/// ADR-0133 の 2026-12-22 付記 M1: `model_catalog_changed` の 1 行から source ごとに 1 件の通知
/// （`model_catalog:<source>`）を作り、本文に追加・消失・復活の model ID を書く。同じ event を 2 回同期しても
/// 増えない。既存の試験は `Transitioned → done` と報告・発言・delivery しか通知にしないことを見ていて、
/// catalog の変化が誰にも届かない（2026-12-22 の要望）ことを検出できなかった。
#[test]
fn notify_feed_model_catalog_change_one_notice_per_source_with_names() {
    use task_core::model_catalog::{CatalogSource, DiscoveredModel};
    let store = SqliteStore::open_in_memory().unwrap();
    let models = |ids: &[&str]| -> Vec<DiscoveredModel> {
        ids.iter().map(|id| DiscoveredModel::new(*id)).collect()
    };
    let claude = CatalogSource::new(CatalogSource::CLAUDE_OAUTH);
    let qwen = CatalogSource::openai_compatible("qwen");
    // 1 回目の発見: source ごとに 1 行の event（全モデルが追加）。
    store
        .model_catalog_apply(&claude, &models(&["claude-opus-5", "claude-sonnet-5"]), 100)
        .unwrap();
    store
        .model_catalog_apply(&qwen, &models(&["qwen3"]), 100)
        .unwrap();
    // 2 回目: claude は 1 件追加・1 件消失。
    store
        .model_catalog_apply(&claude, &models(&["claude-opus-5", "claude-opus-6"]), 200)
        .unwrap();
    // 3 回目: 消えたモデルが戻る（復活）。
    store
        .model_catalog_apply(
            &claude,
            &models(&["claude-opus-5", "claude-opus-6", "claude-sonnet-5"]),
            300,
        )
        .unwrap();
    let now = OffsetDateTime::now_utc() + time::Duration::seconds(1);
    assert_eq!(sync_notifications(&store, now).unwrap(), 4);
    // 同じ event を 2 回同期しても、走査位置を戻して読み直しても増えない。
    assert_eq!(sync_notifications(&store, now).unwrap(), 0);
    store.feed_cursor_set("events", "0").unwrap();
    assert_eq!(sync_notifications(&store, now).unwrap(), 0);

    let catalog: Vec<_> = notices(&store)
        .into_iter()
        .filter(|n| n.kind == NoticeKind::ModelCatalog)
        .collect();
    assert_eq!(catalog.len(), 2, "{catalog:?}");
    let qwen_notice = catalog
        .iter()
        .find(|n| n.group_key == "model_catalog:openai-compatible:qwen")
        .expect("qwen notice");
    assert_eq!(qwen_notice.count, 1);
    assert_eq!(
        qwen_notice.title,
        "モデル一覧が変わりました: openai-compatible:qwen（追加 1・消失 0・復活 0）"
    );
    assert_eq!(qwen_notice.summary, "追加: qwen3");
    assert_eq!(qwen_notice.task_id, None);
    assert_eq!(
        qwen_notice.target,
        Some(NoticeTarget {
            kind: "model_catalog".into(),
            id: "openai-compatible:qwen".into(),
        })
    );
    assert_eq!(qwen_notice.links[0].href, "/sources");
    // claude の 3 回の変化は未読の 1 束に入り、題名・本文は最新の回（復活）になる。
    let claude_notice = catalog
        .iter()
        .find(|n| n.group_key == "model_catalog:claude-oauth")
        .expect("claude notice");
    assert_eq!(claude_notice.count, 3);
    assert_eq!(
        claude_notice.title,
        "モデル一覧が変わりました: claude-oauth（追加 0・消失 0・復活 1）"
    );
    assert_eq!(claude_notice.summary, "復活: claude-sonnet-5（ほか 2 件）");
    // 既読にした後の変化は新しい束になり、追加と消失の名前が本文に並ぶ。
    store.notice_mark_read(claude_notice.id, now).unwrap();
    store
        .model_catalog_apply(
            &claude,
            &models(&["claude-opus-6", "claude-sonnet-5", "claude-haiku-6"]),
            400,
        )
        .unwrap();
    let later = OffsetDateTime::now_utc() + time::Duration::seconds(1);
    assert_eq!(sync_notifications(&store, later).unwrap(), 1);
    let fresh = notices(&store)
        .into_iter()
        .find(|n| n.group_key == "model_catalog:claude-oauth" && n.read_at.is_none())
        .expect("new bundle");
    assert_eq!(fresh.count, 1);
    assert_eq!(fresh.summary, "追加: claude-haiku-6／消失: claude-opus-5");
}

/// 同 M1: 本文の model ID は種類ごとに `CATALOG_NAMES_MAX` 件までで、残りは件数で書く（新しい source の
/// 初回の発見が数十件を一度に足しても本文が際限なく伸びない）。
#[test]
fn notify_feed_model_catalog_names_are_capped_per_kind() {
    let ids: Vec<String> = (0..CATALOG_NAMES_MAX + 3)
        .map(|i| format!("m{i}"))
        .collect();
    let text = model_names(&ids);
    assert!(text.starts_with("m0, m1, "), "{text}");
    assert!(
        text.ends_with(&format!("m{} ほか 3 件", CATALOG_NAMES_MAX - 1)),
        "{text}"
    );
    assert_eq!(model_names(&ids[..2]), "m0, m1");
}

/// 同 M2: 発見の最後の記録が失敗で、最後の成功から 24 時間以上たっていれば `bad_news` を 1 件。同じ続きは
/// 何度同期しても増えず、成功を挟んだ次の続きは別の 1 件。一度も成功していない source は出さない。
/// 失敗は event を書かず最後の 1 行に上書きされるだけなので、既存の試験はこの経路を持たない。
#[test]
fn notify_feed_discovery_failing_for_a_day_is_bad_news_once_per_streak() {
    use task_core::model_catalog::{CatalogSource, DiscoveredModel};
    let store = SqliteStore::open_in_memory().unwrap();
    let qwen = CatalogSource::openai_compatible("qwen");
    let never = CatalogSource::openai_compatible("never");
    let t0: i64 = 1_790_000_000;
    store
        .model_catalog_apply(&qwen, &[DiscoveredModel::new("qwen3")], t0)
        .unwrap();
    let now = OffsetDateTime::now_utc() + time::Duration::seconds(1);
    // 初回の追加の通知を先に流しておく。
    sync_notifications(&store, now).unwrap();
    let failing = |store: &SqliteStore| -> Vec<task_core::Notice> {
        notices(store)
            .into_iter()
            .filter(|n| n.group_key.starts_with("model_discovery_failing:"))
            .collect()
    };
    // 23 時間の失敗はまだ出さない（一時の失敗）。一度も成功していない source も出さない。
    store
        .model_catalog_record_failure(&qwen, "request failed: connection failed", t0 + 23 * 3600)
        .unwrap();
    store
        .model_catalog_record_failure(&never, "request failed: connection failed", t0 + 48 * 3600)
        .unwrap();
    assert_eq!(sync_notifications(&store, now).unwrap(), 0);
    assert!(failing(&store).is_empty());
    // 24 時間で 1 件。
    store
        .model_catalog_record_failure(&qwen, "request failed: connection failed", t0 + 24 * 3600)
        .unwrap();
    assert_eq!(sync_notifications(&store, now).unwrap(), 1);
    let streak = failing(&store);
    assert_eq!(streak.len(), 1);
    assert_eq!(streak[0].kind, NoticeKind::BadNews);
    assert_eq!(
        streak[0].group_key,
        "model_discovery_failing:openai-compatible:qwen"
    );
    assert_eq!(
        streak[0].title,
        "openai-compatible:qwen のモデルの発見が 24 時間以上失敗しています"
    );
    assert!(
        streak[0].summary.contains("最後の成功 2026-09-21T")
            && streak[0]
                .summary
                .ends_with(": request failed: connection failed"),
        "{}",
        streak[0].summary
    );
    // 同じ続きの失敗が重なっても増えない。
    store
        .model_catalog_record_failure(&qwen, "request failed: connection failed", t0 + 30 * 3600)
        .unwrap();
    assert_eq!(sync_notifications(&store, now).unwrap(), 0);
    assert_eq!(failing(&store)[0].count, 1);
    // 成功を挟むと続きは終わり、次の 24 時間の失敗は別の 1 件（未読の束に入る）。
    store
        .model_catalog_apply(&qwen, &[DiscoveredModel::new("qwen3")], t0 + 31 * 3600)
        .unwrap();
    store
        .model_catalog_record_failure(&qwen, "request failed: timeout", t0 + 56 * 3600)
        .unwrap();
    assert_eq!(sync_notifications(&store, now).unwrap(), 1);
    let streak = failing(&store);
    assert_eq!(streak.len(), 1);
    assert_eq!(streak[0].count, 2);
    assert!(
        streak[0].summary.contains("request failed: timeout"),
        "{}",
        streak[0].summary
    );
}
