use super::triage::CosTriageSource;

use crate::store::SqliteStore;
use rusqlite::params;
use time::OffsetDateTime;

fn at(n: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_791_158_400 + n).expect("time")
}
fn item(key: &str, revision: &str) -> CosTriageSource {
    CosTriageSource {
        source_kind: "decision".into(),
        source_key: key.into(),
        source_revision: revision.into(),
        source_event_id: Some(7),
        operation_id: None,
        summary: "approve?".into(),
        detail: String::new(),
        policy_version: "v1".into(),
        task_id: None,
    }
}
fn general(s: &SqliteStore) -> String {
    s.cos_thread_open(
        &crate::chat::ChatOpenThreadRequest { project_id: None },
        at(0),
    )
    .expect("general")
    .thread
    .id
}
fn count(s: &SqliteStore, table: &str) -> i64 {
    s.lock()
        .expect("lock")
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .expect("count")
}

#[test]
fn cos_chat_triage_store_ingest_is_atomic_idempotent_and_skips_cos_operations() {
    let s = SqliteStore::open_in_memory().expect("store");
    assert_eq!(
        s.cos_triage_ingest_batch("decisions", "7", &[item("a", "1")], at(0))
            .expect("ingest"),
        1
    );
    let original: (String, String) = s
        .lock()
        .expect("lock")
        .query_row("SELECT id,updated_at FROM cos_inbox_items", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .expect("row");
    assert_eq!(
        s.cos_triage_ingest_batch("decisions", "8", &[item("a", "1")], at(10))
            .expect("replay"),
        0
    );
    assert_eq!(
        s.lock()
            .expect("lock")
            .query_row("SELECT id,updated_at FROM cos_inbox_items", [], |r| Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?
            )))
            .expect("row"),
        original
    );
    let mut cos = item("b", "1");
    cos.operation_id = Some("op".into());
    assert_eq!(
        s.cos_triage_ingest_batch("decisions", "9", &[cos], at(11))
            .expect("skip"),
        0
    );
    let bad = item("", "2");
    assert!(
        s.cos_triage_ingest_batch("decisions", "10", &[item("c", "1"), bad], at(12))
            .is_err()
    );
    assert_eq!(count(&s, "cos_inbox_items"), 1);
    let cursor: String = s
        .lock()
        .expect("lock")
        .query_row(
            "SELECT value FROM feed_cursor WHERE name='cos_triage:decisions'",
            [],
            |r| r.get(0),
        )
        .expect("cursor");
    assert_eq!(cursor, "9");
}

#[test]
fn cos_chat_triage_store_reconcile_claim_and_resolve() {
    let s = SqliteStore::open_in_memory().expect("store");
    let items: Vec<_> = (0..22).map(|i| item(&format!("d{i}"), "1")).collect();
    assert_eq!(
        s.cos_triage_reconcile("decision", &items, at(0))
            .expect("reconcile"),
        22
    );
    let claim = s
        .cos_triage_claim(&general(&s), "run-1", at(1))
        .expect("claim")
        .expect("items");
    assert_eq!(claim.item_ids.len(), 20);
    assert!(
        s.cos_triage_claim(&general(&s), "run-2", at(1))
            .expect("active run")
            .is_none()
    );
    let (input,text): (String,String) = s.lock().expect("lock").query_row("SELECT r.input_message_id,m.text FROM chat_runs r JOIN chat_messages m ON m.id=r.input_message_id WHERE r.run_id='run-1'", [], |r| Ok((r.get(0)?,r.get(1)?))).expect("run message");
    assert_eq!(input, claim.message_id);
    for id in &claim.item_ids {
        assert!(text.contains(id));
    }
    assert!(
        s.cos_triage_resolve(
            &claim.item_ids[0],
            "answered",
            Some("op"),
            Some("safe"),
            at(2)
        )
        .expect("resolve")
    );
    assert!(
        !s.cos_triage_resolve(&claim.item_ids[0], "answered", None, None, at(3))
            .expect("terminal")
    );
    assert_eq!(
        s.cos_triage_reconcile("decision", &[], at(4))
            .expect("empty"),
        0
    );
    assert_eq!(count(&s, "cos_inbox_items"), 22);
}

#[test]
fn cos_chat_triage_store_outbox_unique_and_withdraws_before_send() {
    let s = SqliteStore::open_in_memory().expect("store");
    s.cos_triage_ingest_batch("decision", "1", &[item("a", "1")], at(0))
        .expect("ingest");
    let id: String = s
        .lock()
        .expect("lock")
        .query_row("SELECT id FROM cos_inbox_items", [], |r| r.get(0))
        .expect("id");
    let notification = s
        .cos_triage_outbox_claim(&id, "fallback", "body", at(1))
        .expect("fallback")
        .expect("claim");
    assert!(
        s.cos_triage_outbox_claim(&id, "escalation", "other", at(2))
            .expect("race")
            .is_none()
    );
    assert_eq!(count(&s, "notifications"), 1);
    assert_eq!(s.notification_pending().expect("outbox reader").len(), 1);
    assert!(
        s.cos_triage_outbox_sendable(&notification, true, at(3))
            .expect("sendable")
    );
    assert!(
        !s.cos_triage_outbox_sendable(&notification, false, at(4))
            .expect("withdraw")
    );
    let (ok, error): (i64, String) = s
        .lock()
        .expect("lock")
        .query_row(
            "SELECT ok,error FROM notifications WHERE id=?1",
            [notification],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("notification");
    assert_eq!((ok, error), (0, "superseded".into()));
}

#[test]
fn cos_chat_triage_store_cutover_supersedes_only_old_pending_once() {
    let s = SqliteStore::open_in_memory().expect("store");
    let pending = ulid::Ulid::new().to_string();
    let sent = ulid::Ulid::new().to_string();
    {
        let conn = s.lock().expect("lock");
        conn.execute(
            "INSERT INTO notifications(id,kind,key,created_at) VALUES(?1,'inbox_new','a','now')",
            params![pending],
        )
        .expect("pending");
        conn.execute("INSERT INTO notifications(id,kind,key,created_at,sent_at,ok) VALUES(?1,'inbox_new','b','now','now',1)",params![sent]).expect("sent");
    }
    let links = vec![
        (pending.clone(), "decision".into(), "a".into(), "1".into()),
        (sent.clone(), "decision".into(), "b".into(), "1".into()),
    ];
    assert!(
        s.cos_triage_cutover(
            "decision",
            "10",
            &[item("a", "1"), item("b", "1")],
            &links,
            at(0)
        )
        .expect("cutover")
    );
    assert!(
        !s.cos_triage_cutover("decision", "11", &[], &[], at(1))
            .expect("replay")
    );
    let conn = s.lock().expect("lock");
    assert_eq!(
        conn.query_row("SELECT ok FROM notifications WHERE id=?1", [pending], |r| r
            .get::<_, i64>(0))
            .expect("old pending"),
        0
    );
    assert_eq!(
        conn.query_row("SELECT ok FROM notifications WHERE id=?1", [sent], |r| r
            .get::<_, i64>(0))
            .expect("sent"),
        1
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM cos_legacy_notification_links",
            [],
            |r| r.get::<_, i64>(0)
        )
        .expect("links"),
        2
    );
    assert_eq!(
        conn.query_row(
            "SELECT value FROM feed_cursor WHERE name='cos_triage:decision'",
            [],
            |r| r.get::<_, String>(0)
        )
        .expect("cursor"),
        "10"
    );
}

#[test]
fn cos_chat_triage_store_report_open_items_and_digest_bookkeeping() {
    use super::triage::{COS_TRIAGE_DIGEST_KEY_PREFIX, decision_from_outbox};
    use crate::chat::{ChatActor, ChatCard, ChatCardKind, ChatRunState};
    let s = SqliteStore::open_in_memory().expect("store");
    let mut b = item("b", "1");
    b.summary = "second".into();
    s.cos_triage_ingest_batch("decisions", "7", &[item("a", "1"), b], at(0))
        .expect("ingest");
    let claim = s
        .cos_triage_claim(&general(&s), "run-1", at(1))
        .expect("claim")
        .expect("items");
    assert_eq!(claim.item_ids.len(), 2);
    // Both items share `created_at`, so their claim order (ULID within one millisecond) is not
    // deterministic: find them by source key instead of by index.
    let by_key = |key: &str| -> String {
        s.lock()
            .expect("lock")
            .query_row(
                "SELECT id FROM cos_inbox_items WHERE source_key=?1",
                [key],
                |r| r.get(0),
            )
            .expect("item id")
    };
    let (a, b) = (&by_key("a"), &by_key("b"));
    assert!(claim.item_ids.contains(a) && claim.item_ids.contains(b));
    let report = s.cos_triage_run_report("run-1").expect("report");
    assert_eq!(report.len(), 2);
    let ra = report.iter().find(|r| &r.item_id == a).expect("a");
    let rb = report.iter().find(|r| &r.item_id == b).expect("b");
    assert_eq!(ra.summary, "approve?");
    assert_eq!(rb.title(), "second");
    assert_eq!(ra.state, "running");
    assert!(ra.decision.is_none());

    let body = serde_json::json!({"summary":"公開前の確認","options":[{"key":"go","label":"公開する"},{"key":"hold","label":"保留"}],"recommended":"hold","recommendation_reason":"未確認","web_path":"/tasks/t1"});
    s.cos_triage_outbox_claim(a, "escalation", &body.to_string(), at(2))
        .expect("claim")
        .expect("routed");
    assert!(
        s.cos_triage_resolve(a, "escalated", Some("op-1"), Some("人の判断"), at(2))
            .expect("resolve")
    );
    let report = s.cos_triage_run_report("run-1").expect("report");
    let ra = report.iter().find(|r| &r.item_id == a).expect("a");
    let d = ra.decision.as_ref().expect("packet");
    assert_eq!(d.summary, "公開前の確認");
    assert_eq!(d.options.len(), 2);
    assert_eq!(d.options[1].label, "保留");
    assert_eq!(d.recommended.as_deref(), Some("hold"));
    assert_eq!(d.web_path, "/tasks/t1");
    assert_eq!(ra.route.as_deref(), Some("escalation"));
    assert_eq!(ra.reason.as_deref(), Some("人の判断"));
    let fb = decision_from_outbox(
        r#"{"summary":"x","options":["公開する","保留"],"recommended":"保留","recommendation_text":"CoS の推奨なし","web_path":"/inbox"}"#,
    )
    .expect("fallback packet");
    assert_eq!(fb.options[0].key, "公開する");
    assert_eq!(fb.recommendation_reason.as_deref(), Some("CoS の推奨なし"));

    let open = s.cos_triage_open_items(None, 10).expect("open");
    assert_eq!(open.len(), 2);
    assert!(
        open.iter()
            .any(|i| &i.item_id == a && i.state == "escalated")
    );
    assert!(open.iter().any(|i| &i.item_id == b && i.state == "running"));
    assert_eq!(
        s.cos_triage_item_report(a)
            .expect("one")
            .expect("row")
            .item_id,
        *a
    );

    assert!(
        s.cos_triage_runs_without_digest(10)
            .expect("scan")
            .is_empty()
    );
    s.chat_run_finish("run-1", ChatRunState::Completed, None, None, at(3))
        .expect("finish");
    assert_eq!(
        s.cos_triage_runs_without_digest(10).expect("scan"),
        vec![(general(&s), "run-1".to_string(), "completed".to_string())]
    );
    let card = ChatCard {
        kind: ChatCardKind::Decision,
        id: "a".into(),
        title: "approve?".into(),
        state: "escalated".into(),
        href: "/tasks/t1".into(),
        actor: ChatActor::Cos,
        reason: None,
        operation_id: Some("op-1".into()),
    };
    let key = format!("{COS_TRIAGE_DIGEST_KEY_PREFIX}run-1");
    let m = s
        .chat_assistant_message_add_once(
            &claim.thread_id,
            &key,
            "digest",
            std::slice::from_ref(&card),
            Some("run-1"),
            at(4),
        )
        .expect("digest");
    assert_eq!(m.role, crate::chat::ChatMessageRole::Assistant);
    assert_eq!(m.run_id.as_deref(), Some("run-1"));
    assert_eq!(m.cards, vec![card.clone()]);
    let again = s
        .chat_assistant_message_add_once(
            &claim.thread_id,
            &key,
            "digest",
            &[card],
            Some("run-1"),
            at(5),
        )
        .expect("idempotent");
    assert_eq!(again.id, m.id);
    assert!(
        s.cos_triage_runs_without_digest(10)
            .expect("scan")
            .is_empty()
    );
    assert_eq!(
        s.chat_message_get(&claim.thread_id, &m.id)
            .expect("get")
            .text,
        "digest"
    );
}

fn state_of(s: &SqliteStore, key: &str) -> String {
    s.lock()
        .expect("lock")
        .query_row(
            "SELECT state FROM cos_inbox_items WHERE source_key=?1",
            [key],
            |r| r.get(0),
        )
        .expect("state")
}

#[test]
fn cos_chat_triage_reconcile_resolves_escalated_when_source_closed() {
    let s = SqliteStore::open_in_memory().expect("store");
    s.cos_triage_reconcile("decision", &[item("open", "1"), item("closed", "1")], at(0))
        .expect("reconcile");
    for k in ["open", "closed"] {
        s.lock()
            .expect("lock")
            .execute(
                "UPDATE cos_inbox_items SET state='escalated' WHERE source_key=?1",
                [k],
            )
            .expect("escalate");
    }
    s.cos_triage_reconcile("decision", &[item("open", "1")], at(1))
        .expect("reconcile");
    assert_eq!(state_of(&s, "closed"), "resolved");
    // 元の待ちが開いたままなら escalated のまま。
    assert_eq!(state_of(&s, "open"), "escalated");
}

#[test]
fn cos_chat_triage_resolve_stale_does_not_insert() {
    let s = SqliteStore::open_in_memory().expect("store");
    let src = item("cw", "1");
    s.cos_triage_direct_escalate(&src, "body", at(0))
        .expect("direct");
    assert_eq!(
        s.cos_triage_resolve_stale("decision", &[], at(1))
            .expect("stale"),
        1
    );
    assert_eq!(state_of(&s, "cw"), "resolved");
    assert_eq!(
        s.cos_triage_resolve_stale("decision", &[item("new", "1")], at(2))
            .expect("stale"),
        0
    );
    assert_eq!(count(&s, "cos_inbox_items"), 1);
}

/// ADR 2026-10-22-cos-fixed-threads D3: an item of a task under a project root lands in that
/// project's CoS thread and its outside notification names that CoS; an item without a task goes
/// to the general CoS. No thread is created per item.
#[test]
fn cos_chat_triage_items_and_escalations_follow_the_root_project() {
    use crate::Status;

    use crate::store::tests::sample_task;
    let s = SqliteStore::open_in_memory().expect("store");
    let project = crate::ProjectId::new();
    let thread = crate::chat::test_project_thread(&s, &project.to_string(), at(0));
    let mut root = sample_task(Status::Running);
    root.project_id = Some(project);
    s.create_task(&root, vec![]).expect("root");
    let mut child = sample_task(Status::Running);
    child.parent_id = Some(root.id);
    s.create_task(&child, vec![]).expect("child");

    let mut under_project = item("p", "1");
    under_project.task_id = Some(child.id.to_string());
    s.cos_triage_direct_escalate(&under_project, r#"{"title":"承認"}"#, at(1))
        .expect("project escalate");
    s.cos_triage_direct_escalate(&item("g", "1"), r#"{"title":"承認"}"#, at(2))
        .expect("general escalate");
    let general = general(&s);
    let thread_of = |key: &str| -> String {
        s.lock()
            .expect("lock")
            .query_row(
                "SELECT thread_id FROM cos_inbox_items WHERE source_key=?1",
                [key],
                |r| r.get(0),
            )
            .expect("item")
    };
    assert_eq!(thread_of("p"), thread.id);
    assert_eq!(thread_of("g"), general);
    assert_eq!(count(&s, "chat_threads"), 2, "no thread per item");
    let label_of = |key: &str| -> String {
        let body: String = s
            .lock()
            .expect("lock")
            .query_row(
                "SELECT n.body FROM notifications n JOIN cos_inbox_items i ON i.id=n.key \
                 WHERE i.source_key=?1",
                [key],
                |r| r.get(0),
            )
            .expect("notification");
        let v: serde_json::Value = serde_json::from_str(&body).expect("json");
        v["cos"].as_str().expect("cos label").to_owned()
    };
    assert_eq!(label_of("p"), format!("[CoS: {project}]"));
    assert_eq!(label_of("g"), "[統括 CoS]");
}

/// ADR 2026-10-18-parent-waits-for-children 付記: 子の失敗の item が人に渡って未解決（escalated）の間だけ真。
/// 別の task の key（id の前方一致）・`fallback`・解決済みは数えない。
#[test]
fn cos_triage_failure_escalated_matches_only_the_open_item_of_that_task() {
    let s = SqliteStore::open_in_memory().expect("store");
    let failed = |key: &str| CosTriageSource {
        source_kind: "failed".into(),
        ..item(key, "1")
    };
    s.cos_triage_direct_escalate(&failed("failed-01ABC-20261027T000000Z"), "body", at(0))
        .expect("direct");
    assert!(s.cos_triage_failure_escalated("01ABC").expect("query"));
    assert!(!s.cos_triage_failure_escalated("01AB").expect("query"));
    assert!(!s.cos_triage_failure_escalated("01XYZ").expect("query"));
    // CoS が使えず機械的に人へ回した `fallback` は数えない。
    s.cos_triage_direct_escalate(&failed("failed-01DEF-20261027T000000Z"), "body", at(0))
        .expect("direct");
    s.lock()
        .expect("lock")
        .execute(
            "UPDATE cos_inbox_items SET state='fallback' WHERE source_key LIKE 'failed-01DEF-%'",
            [],
        )
        .expect("fallback");
    assert!(!s.cos_triage_failure_escalated("01DEF").expect("query"));
    s.cos_triage_resolve_stale("failed", &[], at(1))
        .expect("stale");
    assert!(!s.cos_triage_failure_escalated("01ABC").expect("query"));
}

#[test]
fn cos_triage_closed_since_lists_answered_waits_apart_from_open_ones() {
    // ADR 2026-10-30-cos-review-open-waits D1: 人が答えた決定は閉じた側にだけ出る。
    let s = SqliteStore::open_in_memory().expect("store");
    s.cos_triage_reconcile(
        "decision",
        &[item("answered", "1"), item("open", "1")],
        at(0),
    )
    .expect("reconcile");
    s.lock()
        .expect("lock")
        .execute("UPDATE cos_inbox_items SET state='escalated'", [])
        .expect("escalate");
    s.cos_triage_reconcile("decision", &[item("open", "1")], at(10))
        .expect("reconcile");
    let keys = |v: Vec<super::triage::CosTriageItemReport>| -> Vec<String> {
        v.into_iter().map(|i| i.source_key).collect()
    };
    assert_eq!(
        keys(s.cos_triage_open_items(None, 10).expect("open")),
        vec!["open".to_string()]
    );
    assert_eq!(
        keys(s.cos_triage_closed_since(at(5), 10).expect("closed")),
        vec!["answered".to_string()]
    );
    assert!(
        s.cos_triage_closed_since(at(10), 10)
            .expect("closed")
            .is_empty()
    );
}

/// ADR 2026-11-11-cos-fallback-timing D2 (受け入れ条件 3(d)): CoS's judgment after the fallback was
/// claimed but before the notifier sent it withdraws the fallback. observe: nothing goes out;
/// escalate: CoS's text takes the route and goes out once. A sent fallback stays with the person.
/// The older tests only covered a judgment racing the claim (`outbox_unique_and_withdraws_before_send`),
/// where the item was still pending, not one arriving while the claimed fallback waits for the notifier.
#[test]
fn cos_triage_judgment_before_the_send_withdraws_the_fallback() {
    let s = SqliteStore::open_in_memory().expect("store");
    s.cos_triage_ingest_batch(
        "decision",
        "1",
        &[item("a", "1"), item("b", "1"), item("c", "1")],
        at(0),
    )
    .expect("ingest");
    let id_of = |key: &str| -> String {
        s.lock()
            .expect("lock")
            .query_row(
                "SELECT id FROM cos_inbox_items WHERE source_key=?1",
                [key],
                |r| r.get(0),
            )
            .expect("id")
    };
    let (a, b, c) = (id_of("a"), id_of("b"), id_of("c"));
    let mut fallback = Vec::new();
    for id in [&a, &b, &c] {
        fallback.push(
            s.cos_triage_outbox_claim(id, "fallback", "fixed text", at(1))
                .expect("claim")
                .expect("fallback"),
        );
        assert!(
            s.cos_triage_resolve(id, "fallback", None, Some("safety net"), at(1))
                .expect("mark")
        );
    }
    let state = |id: &str| -> String {
        s.lock()
            .expect("lock")
            .query_row("SELECT state FROM cos_inbox_items WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .expect("state")
    };
    let notification = |id: &str| -> (Option<i64>, Option<String>, Option<String>) {
        s.lock()
            .expect("lock")
            .query_row(
                "SELECT ok,error,sent_at FROM notifications WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("notification")
    };
    let withdrawn = (
        Some(0),
        Some(crate::cos_fallback::WITHDRAWN.to_owned()),
        None,
    );

    // observe before the send: the fallback is withdrawn, the item is CoS's.
    assert!(
        s.cos_triage_resolve(&a, "observed", Some("op-a"), Some("a notice only"), at(2))
            .expect("observe")
    );
    assert_eq!(state(&a), "observed");
    assert_eq!(notification(&fallback[0]), withdrawn);
    assert!(
        !s.cos_triage_outbox_sendable(&fallback[0], true, at(2))
            .expect("not sendable")
    );

    // escalate before the send: CoS's text replaces the fallback on the same route.
    let escalation = s
        .cos_triage_outbox_claim(&b, "escalation", "CoS text", at(2))
        .expect("claim")
        .expect("CoS text replaces the unsent fallback");
    assert!(
        s.cos_triage_resolve(
            &b,
            "escalated",
            Some("op-b"),
            Some("needs the person"),
            at(2)
        )
        .expect("escalate")
    );
    assert_eq!(state(&b), "escalated");
    assert_eq!(notification(&fallback[1]), withdrawn);
    let route: (String, String) = s
        .lock()
        .expect("lock")
        .query_row(
            "SELECT route,notification_id FROM cos_notification_routes WHERE item_id=?1",
            [&b],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("route");
    assert_eq!(route, ("escalation".to_owned(), escalation.clone()));
    assert!(
        s.cos_triage_outbox_sendable(&escalation, true, at(3))
            .expect("CoS text is sendable")
    );
    // A retried escalate finds the route taken: no second message.
    assert!(
        s.cos_triage_outbox_claim(&b, "escalation", "CoS text", at(3))
            .expect("retry")
            .is_none()
    );

    // Sent: the person has it; a later judgment changes nothing and sends nothing.
    s.lock()
        .expect("lock")
        .execute(
            "UPDATE notifications SET ok=1,sent_at='2026-11-11T00:00:00Z' WHERE id=?1",
            [&fallback[2]],
        )
        .expect("sent");
    assert!(
        !s.cos_triage_resolve(&c, "observed", Some("op-c"), Some("late"), at(4))
            .expect("late observe")
    );
    assert!(
        s.cos_triage_outbox_claim(&c, "escalation", "late", at(4))
            .expect("late escalate")
            .is_none()
    );
    assert_eq!(state(&c), "fallback");
    let pending: Vec<String> = {
        let conn = s.lock().expect("lock");
        let mut stmt = conn
            .prepare("SELECT kind||':'||key FROM notifications WHERE ok IS NULL ORDER BY kind,key")
            .expect("prepare");
        stmt.query_map([], |r| r.get(0))
            .expect("query")
            .collect::<Result<_, _>>()
            .expect("rows")
    };
    assert_eq!(pending, [format!("cos_escalation:{b}")]);
}

fn item_state(s: &SqliteStore, id: &str) -> String {
    s.lock()
        .expect("lock")
        .query_row("SELECT state FROM cos_inbox_items WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .expect("state")
}

fn item_of(s: &SqliteStore, key: &str, revision: &str) -> String {
    s.lock()
        .expect("lock")
        .query_row(
            "SELECT id FROM cos_inbox_items WHERE source_key=?1 AND source_revision=?2",
            params![key, revision],
            |r| r.get(0),
        )
        .expect("item")
}

/// 不変条件（ADR 2026-11-12-discord-person-or-operator D1、事例 2）: 同じ元の待ちの新しい revision を
/// CoS が判定すると、CoS を待つ古い revision（pending・running）と未送信の退避が付いた古い revision は
/// `resolved` になり、退避の通知は取り下げられる（Discord に行かない）。前は古い revision が running の
/// まま残り、run の終了後の退避の対象になった。既存の試験は新しい revision ごとに outbox が 1 つできる
/// ことだけを見ていて、古い revision の行方を見ていない。
#[test]
fn cos_triage_judging_a_newer_revision_closes_the_older_ones() {
    let s = SqliteStore::open_in_memory().expect("store");
    s.cos_triage_ingest_batch("notices", "1", &[item("n", "2")], at(0))
        .expect("rev 2");
    s.cos_triage_ingest_batch("notices", "2", &[item("n", "3")], at(1))
        .expect("rev 3");
    let claim = s
        .cos_triage_claim(&general(&s), "run-1", at(2))
        .expect("claim")
        .expect("items");
    assert_eq!(claim.item_ids.len(), 2, "one run holds both revisions");
    let (old, new) = (item_of(&s, "n", "2"), item_of(&s, "n", "3"));
    assert!(
        s.cos_triage_resolve(&new, "observed", Some("op"), Some("一時的"), at(3))
            .expect("observe")
    );
    assert_eq!(
        item_state(&s, &old),
        "resolved",
        "the older revision closes"
    );

    // An older revision already handed to the person by an unsent fallback closes too.
    s.cos_triage_ingest_batch("notices", "3", &[item("f", "1")], at(4))
        .expect("f1");
    let f1 = item_of(&s, "f", "1");
    let notification = s
        .cos_triage_outbox_claim(&f1, "fallback", "{}", at(5))
        .expect("claim")
        .expect("route");
    assert!(
        s.cos_triage_resolve(
            &f1,
            "fallback",
            None,
            Some("CoS run は終了したがこの項目は未処理"),
            at(5)
        )
        .expect("fallback")
    );
    s.cos_triage_ingest_batch("notices", "4", &[item("f", "2")], at(6))
        .expect("f2");
    let f2 = item_of(&s, "f", "2");
    assert!(
        s.cos_triage_resolve(&f2, "observed", Some("op2"), Some("判断不要"), at(7))
            .expect("observe f2")
    );
    assert_eq!(item_state(&s, &f1), "resolved");
    let (ok, error): (Option<i64>, Option<String>) = s
        .lock()
        .expect("lock")
        .query_row(
            "SELECT ok,error FROM notifications WHERE id=?1",
            [&notification],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("row");
    assert_eq!((ok, error.as_deref()), (Some(0), Some("superseded")));
}

/// 不変条件（D1）: 新しい revision がある古い revision には、退避も人宛ての escalate も経路を取れず
/// （通知の行ができない）、古い revision は閉じる。前は古い revision の退避の行が積まれ、送る直前の
/// 再確認で取り下げられた後も item は `fallback` のまま人の待ちに見えた。
#[test]
fn cos_triage_outbox_claim_refuses_an_older_revision() {
    let s = SqliteStore::open_in_memory().expect("store");
    s.cos_triage_ingest_batch("notices", "1", &[item("c", "2")], at(0))
        .expect("rev 2");
    s.cos_triage_ingest_batch("notices", "2", &[item("c", "3")], at(1))
        .expect("rev 3");
    let old = item_of(&s, "c", "2");
    for route in ["fallback", "escalation"] {
        assert_eq!(
            s.cos_triage_outbox_claim(&old, route, "{}", at(2))
                .expect("claim"),
            None,
            "{route}"
        );
    }
    assert_eq!(count(&s, "notifications"), 0);
    assert_eq!(item_state(&s, &old), "resolved");
}

/// 不変条件（D1）: 送る直前の再確認で元の待ちが閉じていた退避は、通知を取り下げ、item も閉じる。前は
/// pending・running だけを閉じ、`fallback` の item は人の待ちとして残った（本番の事例 2 の rev 2）。
#[test]
fn cos_triage_withdrawn_fallback_closes_its_item() {
    let s = SqliteStore::open_in_memory().expect("store");
    s.cos_triage_ingest_batch("notices", "1", &[item("w", "1")], at(0))
        .expect("ingest");
    let id = item_of(&s, "w", "1");
    let notification = s
        .cos_triage_outbox_claim(&id, "fallback", "{}", at(1))
        .expect("claim")
        .expect("route");
    assert!(
        s.cos_triage_resolve(&id, "fallback", None, Some("未処理"), at(1))
            .expect("fallback")
    );
    assert!(
        !s.cos_triage_outbox_sendable(&notification, false, at(2))
            .expect("recheck")
    );
    assert_eq!(item_state(&s, &id), "resolved");
}

// ---- ADR 2026-11-19-chat-attachment-store-connection §5: `triage_conn_` (the CoS inbox API reads
// the triage table through `with_read_conn` instead of its own connection). ----

use super::triage::cos_triage_resolve_tx;
use crate::cos_inbox::{
    cos_inbox_fallback_unsent, cos_inbox_item, cos_inbox_items, cos_inbox_superseded,
};

fn triage_conn_store(dir: &tempfile::TempDir, read_pool_size: usize) -> SqliteStore {
    SqliteStore::open_with(
        &dir.path().join("celeris.db"),
        crate::StoreOptions {
            read_pool_size,
            ..crate::StoreOptions::default()
        },
    )
    .expect("store")
}

fn triage_conn_ctx(thread: &str) -> crate::chat::AuditContext {
    crate::chat::AuditContext {
        actor: crate::chat::ChatActor::Cos,
        thread_id: thread.to_owned(),
        run_id: "run-triage-conn".into(),
        operation_id: ulid::Ulid::new().to_string(),
        reason: "triage_conn".into(),
        policy_version: "v1".into(),
    }
}

fn operation_states(s: &SqliteStore) -> Vec<String> {
    let conn = s.lock().expect("lock");
    let mut stmt = conn
        .prepare("SELECT state FROM cos_operations ORDER BY created_at,id")
        .expect("prepare");
    stmt.query_map([], |r| r.get(0))
        .expect("query")
        .collect::<Result<_, _>>()
        .expect("rows")
}

/// 不変条件（`task-state-in-sqlite`、ADR 2026-11-19-chat-attachment-store-connection §1.7・D2）: CoS の
/// 受信箱の読み取り（`cos_inbox_item`・`cos_inbox_items`）は store の読み取りの接続（file DB では read pool）で
/// commit 済みの行だけを返す。`cos_operation_apply` の closure が `cos_triage_resolve_tx` で item を
/// `observed` にした後に失敗すると、読み取りは `pending` と元の一覧を返し、操作の記録は拒否の 1 行だけになる。
/// 既存の試験（`cos_chat_triage_mark_and_audit_commit_together` など）は rollback の後の状態を試験自身の
/// 接続で読み、API が使う store の読み取りの関数が rollback した行を見せないことを確かめていなかった。
#[test]
fn triage_conn_rollback_keeps_item_state() {
    let dir = tempfile::tempdir().expect("dir");
    let s = triage_conn_store(&dir, 2);
    let thread = general(&s);
    s.cos_triage_ingest_batch("decision", "1", &[item("a", "1")], at(0))
        .expect("ingest");
    let id = item_of(&s, "a", "1");
    let listed = cos_inbox_items(&s, None, 10).expect("list");
    assert_eq!(listed.len(), 1);
    let readers = s.lock_counts().reader;

    let ctx = triage_conn_ctx(&thread);
    let error = s
        .cos_operation_apply(
            &ctx,
            "k-rollback",
            "hash",
            "cos_inbox_item",
            &id,
            Some("1"),
            "inbox.observe",
            &serde_json::json!({}),
            |tx, ctx| {
                assert!(cos_triage_resolve_tx(
                    tx,
                    &id,
                    "observed",
                    Some(&ctx.operation_id),
                    Some("rolled back"),
                    at(1),
                )?);
                Err(crate::chat::ChatError::Conflict(
                    "refused after the mark".into(),
                ))
            },
        )
        .expect_err("failed apply");
    assert_eq!(error.http_status(), 409);

    let after = cos_inbox_item(&s, &id).expect("read").expect("row");
    assert_eq!(after.state, "pending");
    assert_eq!(after.operation_id, None);
    assert_eq!(after.reason, None);
    assert!(!after.is_terminal());
    assert_eq!(cos_inbox_items(&s, None, 10).expect("list"), listed);
    assert!(
        cos_inbox_items(&s, Some("observed"), 10)
            .expect("observed")
            .is_empty()
    );
    // The three reads went through `with_read_conn` (the read pool of the file DB).
    assert_eq!(s.lock_counts().reader, readers + 3);
    // The failure is kept only as the rejection record (the existing audit contract); no
    // `applied` row exists for the rolled-back mark.
    assert_eq!(operation_states(&s), ["rejected"]);
}

/// 不変条件（`events-append-only`・`cos-audit-same-tx`、ADR 2026-11-19-chat-attachment-store-connection
/// §1.7）: 失敗した書き込みの transaction（`write_tx` の中で item の mark・`events` の追記・`cos_operations`
/// の行を書いてから `Err`）は `events` と `cos_operations` の行を増やさず、その後の 4 つの読み取りの関数
/// （`cos_inbox_item`・`cos_inbox_items`・`cos_inbox_fallback_unsent`・`cos_inbox_superseded`）も行を増やさない。
/// 既存の試験は読み取りの経路を移したときに書き込みが混ざらないことを行の数で見ていなかった。
#[test]
fn triage_conn_failed_write_and_reads_append_no_event() {
    let dir = tempfile::tempdir().expect("dir");
    let s = triage_conn_store(&dir, 2);
    let thread = general(&s);
    s.cos_triage_ingest_batch("decision", "1", &[item("a", "1")], at(0))
        .expect("ingest");
    let id = item_of(&s, "a", "1");
    let rows = || (count(&s, "events"), count(&s, "cos_operations"));
    let before = rows();
    let operation_id = ulid::Ulid::new().to_string();
    let stream: crate::TaskId = operation_id.parse().expect("task id");

    let failed: Result<(), crate::chat::ChatError> = s.write_tx(|tx| {
        assert!(cos_triage_resolve_tx(
            tx,
            &id,
            "answered",
            Some(&operation_id),
            Some("rolled back"),
            at(1),
        )?);
        SqliteStore::append_event_tx_at(
            tx,
            stream,
            &crate::Event::CosOperation {
                actor: "cos".into(),
                thread_id: thread.clone(),
                run_id: "run-triage-conn".into(),
                operation_id: operation_id.clone(),
                reason: "rolled back".into(),
                policy_version: "v1".into(),
                state: "applied".into(),
                target_kind: "cos_inbox_item".into(),
                target_id: id.clone(),
            },
            at(1),
        )?;
        tx.execute(
            "INSERT INTO cos_operations(id,thread_id,run_id,idempotency_key,request_hash,\
             target_kind,target_id,action,payload_json,reason,policy_version,state,created_at,updated_at) \
             VALUES(?1,?2,'run-triage-conn','k-failed','hash','cos_inbox_item',?3,'inbox.answer','{}',\
             'rolled back','v1','applied','t','t')",
            params![operation_id, thread, id],
        )?;
        Err(crate::chat::ChatError::Conflict("refused".into()))
    });
    assert!(failed.is_err());
    assert_eq!(rows(), before, "the failed transaction left no row");

    let item = cos_inbox_item(&s, &id).expect("read").expect("row");
    assert_eq!(item.state, "pending");
    assert_eq!(cos_inbox_items(&s, None, 10).expect("list"), [item]);
    assert!(!cos_inbox_fallback_unsent(&s, &id).expect("fallback"));
    assert!(!cos_inbox_superseded(&s, &id).expect("superseded"));
    assert_eq!(rows(), before, "the reads appended nothing");
}

/// The answer path of `POST /cos/inbox/{i}/resolve` in the order `cos/inbox.rs` makes its store calls:
/// the reads (`item`, `terminal_conflict`'s fallback check, `superseded`) before `audit.apply`, the
/// mark inside it, and the response's read after it. Returns the final state and how many reads
/// went through `with_read_conn`.
fn triage_conn_answer_path(s: &SqliteStore) -> (String, u64) {
    let thread = general(s);
    s.cos_triage_ingest_batch("decision", "1", &[item("a", "1")], at(0))
        .expect("ingest");
    let id = item_of(s, "a", "1");
    let readers = s.lock_counts().reader;
    let item = cos_inbox_item(s, &id).expect("read").expect("row");
    assert!(!item.is_terminal());
    assert!(!cos_inbox_fallback_unsent(s, &id).expect("fallback"));
    assert!(!cos_inbox_superseded(s, &id).expect("superseded"));
    let ctx = triage_conn_ctx(&thread);
    let op = s
        .cos_operation_apply(
            &ctx,
            "k-answer",
            "hash",
            "cos_inbox_item",
            &id,
            Some("1"),
            "inbox.answer",
            &serde_json::json!({}),
            |tx, ctx| {
                assert!(cos_triage_resolve_tx(
                    tx,
                    &id,
                    "answered",
                    Some(&ctx.operation_id),
                    Some("answer"),
                    at(1),
                )?);
                Ok(serde_json::json!({"item_id": id}))
            },
        )
        .expect("apply");
    assert_eq!(op.state, "applied");
    let after = cos_inbox_item(s, &id).expect("read").expect("row");
    assert_eq!(after.operation_id.as_deref(), Some(op.id.as_str()));
    assert_eq!(
        cos_inbox_items(s, Some("answered"), 10).expect("list"),
        std::slice::from_ref(&after)
    );
    (after.state, s.lock_counts().reader - readers)
}

/// 不変条件（ADR 2026-11-19-chat-attachment-store-connection §3）: read pool の無い store（in-memory と
/// `read_pool_size = 0`）では `with_read_conn` が書き込みの接続の Mutex を取る。受信箱の 4 つの読み取りの
/// 関数は Mutex を返してから戻り、answer の経路（読み取り → `cos_operation_apply` の中の mark → 応答の読み取り）は
/// deadlock せず終わる。別 thread で走らせ、channel の受信を待つ（60 秒は止まったときに試験を落とすための上限で、
/// 合否は経路が返るかだけで決まる）。API の store（`ApiState::new` の file DB）は常に read pool を持つので、
/// 既存の HTTP の試験は書き込みの接続へ切り替える経路を通らず、この deadlock を検出できなかった。
#[test]
fn triage_conn_no_read_pool_store_answer_path_does_not_deadlock() {
    let dir = tempfile::tempdir().expect("dir");
    let stores = [
        ("in-memory", SqliteStore::open_in_memory().expect("store")),
        ("read_pool_size=0", triage_conn_store(&dir, 0)),
    ];
    for (name, s) in stores {
        let (done, wait) = std::sync::mpsc::channel();
        let path = std::thread::spawn(move || {
            let _ = done.send(triage_conn_answer_path(&s));
        });
        let (state, reads) = match wait.recv_timeout(std::time::Duration::from_secs(60)) {
            Ok(result) => result,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => match path.join() {
                Err(panic) => std::panic::resume_unwind(panic),
                Ok(()) => panic!("{name}: the answer path ended without a result"),
            },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                panic!(
                    "{name}: the answer path did not return (waits on the write connection mutex)"
                )
            }
        };
        assert_eq!(state, "answered", "{name}");
        assert_eq!(reads, 5, "{name}: every read went through with_read_conn");
    }
}
