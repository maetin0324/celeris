//! ADR 2026-10-05 D1/D2: chat store operations (threads, messages, runs, events).
//! Every clock is injected; no sleeps.

use std::sync::{Arc, Barrier};

use rusqlite::params;
use serde_json::json;
use time::{Duration, OffsetDateTime};

use super::*;
use crate::store::SqliteStore;

fn at(secs: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_791_158_400 + secs).expect("valid ts")
}

fn store() -> SqliteStore {
    SqliteStore::open_in_memory().expect("store")
}

#[test]
fn cos_chat_run_control_system_review_card_is_idempotent() {
    let s = store();
    let t = create(&s, "review-card", "Review", 0);
    let card = ChatCard {
        kind: ChatCardKind::Operation,
        id: "run-1".into(),
        title: "Check operation".into(),
        state: "pending".into(),
        href: "/chat/threads/review-card/runs/run-1".into(),
        actor: ChatActor::System,
        reason: Some("outcome unknown".into()),
        operation_id: None,
    };
    let first = s
        .chat_system_message_add_once(
            &t.id,
            "cos-review:run-1",
            "Review",
            std::slice::from_ref(&card),
            at(1),
        )
        .expect("first review card");
    let second = s
        .chat_system_message_add_once(&t.id, "cos-review:run-1", "Review", &[card], at(2))
        .expect("same review card");
    assert_eq!(first.id, second.id);
    assert_eq!(
        status(
            s.chat_system_message_add_once(&t.id, "cos-review:run-1", "different", &[], at(3))
                .expect_err("key cannot be reused")
        ),
        409
    );
}

fn create(s: &SqliteStore, key: &str, _title: &str, now: i64) -> ChatThread {
    crate::chat::test_project_thread(s, key, at(now))
}

fn req(key: &str, text: &str) -> ChatPostMessageRequest {
    ChatPostMessageRequest {
        client_message_id: key.into(),
        text: text.into(),
        attachment_ids: vec![],
        reply_to_id: None,
        mode: ChatSendMode::Queue,
        resume_queue: false,
        discussion_mode: None,
    }
}

fn post(s: &SqliteStore, t: &str, key: &str, text: &str, now: i64) -> ChatMessage {
    s.chat_message_post(t, &req(key, text), at(now))
        .expect("post")
        .response
        .message
}

fn add_attachment(s: &SqliteStore, id: &str, thread: &str) {
    let conn = s.lock().expect("lock");
    conn.execute(
        "INSERT INTO chat_attachments(id,thread_id,original_name,media_type,size_bytes,sha256,\
         relative_path,state,created_at) VALUES(?1,?2,'a.png','image/png',1,'00','x','ready',\
         '2026-10-05T00:00:00.000Z')",
        params![id, thread],
    )
    .expect("attachment");
}

fn claim(s: &SqliteStore, t: &str, run: &str, now: i64) -> Option<ChatRun> {
    s.chat_run_claim_next(t, run, &json!({"harness":"claude-code"}), at(now))
        .expect("claim")
}

fn status(e: ChatError) -> u16 {
    e.http_status()
}

/// Legacy threads (kept by migration 0092) are the only archivable ones.
fn make_legacy(s: &SqliteStore, id: &str) {
    s.lock()
        .expect("lock")
        .execute("UPDATE chat_threads SET kind='legacy' WHERE id=?1", [id])
        .expect("legacy");
}

/// ADR 2026-10-22-cos-fixed-threads D1/D2: one general thread and one thread per project;
/// opening again returns the same thread.
#[test]
fn cos_thread_open_is_fixed_per_scope() {
    let s = store();
    let first = s
        .cos_thread_open(&ChatOpenThreadRequest { project_id: None }, at(0))
        .expect("create");
    assert!(first.created);
    assert_eq!(first.thread.kind, ChatThreadKind::General);
    assert_eq!(first.thread.title, "統括 CoS");
    assert_eq!(first.thread.revision, 1);
    let again = s
        .cos_thread_open(&ChatOpenThreadRequest { project_id: None }, at(5))
        .expect("replay");
    assert!(!again.created);
    assert_eq!(again.thread.id, first.thread.id);
    let project = crate::chat::test_project_thread(&s, "P1", at(6));
    assert_eq!(project.kind, ChatThreadKind::Project);
    assert_eq!(project.project_id.as_deref(), Some("P1"));
    assert_eq!(project.title, "CoS: P1");
    let project_again = s
        .cos_thread_open(
            &ChatOpenThreadRequest {
                project_id: Some("P1".into()),
            },
            at(7),
        )
        .expect("project replay");
    assert!(!project_again.created);
    assert_eq!(project_again.thread.id, project.id);
    let missing_project = s
        .cos_thread_open(
            &ChatOpenThreadRequest {
                project_id: Some("nope".into()),
            },
            at(8),
        )
        .expect_err("project reference");
    assert_eq!(status(missing_project), 422);
    let all = s
        .chat_thread_list(&ChatThreadQuery::default())
        .expect("list");
    assert_eq!(all.items.len(), 2);
}

/// D5: unread counts assistant/system messages after the read watermark; reading never lowers it.
#[test]
fn cos_thread_read_watermark_counts_unread() {
    let s = store();
    let t = s
        .cos_thread_open(&ChatOpenThreadRequest { project_id: None }, at(0))
        .expect("general")
        .thread;
    post(&s, &t.id, "u", "hi", 1);
    s.chat_system_message_add(&t.id, "知らせ 1", &[], at(2))
        .expect("system");
    s.chat_system_message_add(&t.id, "知らせ 2", &[], at(3))
        .expect("system");
    let t = s.chat_thread_get(&t.id).expect("get").expect("thread");
    assert_eq!(t.unread_count, 2);
    let read = s
        .chat_thread_mark_read(&t.id, &ChatReadThreadRequest { through_seq: 2 }, at(4))
        .expect("read");
    assert_eq!((read.read_through_seq, read.unread_count), (2, 1));
    let lower = s
        .chat_thread_mark_read(&t.id, &ChatReadThreadRequest { through_seq: 1 }, at(5))
        .expect("read lower");
    assert_eq!(lower.read_through_seq, 2);
    let capped = s
        .chat_thread_mark_read(&t.id, &ChatReadThreadRequest { through_seq: 99 }, at(6))
        .expect("read all");
    assert_eq!((capped.read_through_seq, capped.unread_count), (3, 0));
}

#[test]
fn chat_store_thread_list_pages_by_updated_desc_and_status() {
    let s = store();
    let a = create(&s, "a", "A", 0);
    let b = create(&s, "b", "B", 10);
    let c = create(&s, "c", "C", 20);
    post(&s, &a.id, "m", "touch a", 30); // a becomes newest
    make_legacy(&s, &b.id);
    let page = s
        .chat_thread_list(&ChatThreadQuery {
            limit: Some(2),
            ..Default::default()
        })
        .expect("page 1");
    let ids: Vec<_> = page.items.iter().map(|t| t.id.clone()).collect();
    assert_eq!(ids, vec![a.id.clone(), c.id.clone()]);
    assert_eq!(page.items[0].queued_count, 1);
    let next = s
        .chat_thread_list(&ChatThreadQuery {
            limit: Some(2),
            before: page.next_cursor.clone(),
            ..Default::default()
        })
        .expect("page 2");
    assert_eq!(next.items.len(), 1);
    assert_eq!(next.items[0].id, b.id);
    assert_eq!(next.next_cursor, None);
    s.chat_thread_patch(
        &b.id,
        &ChatPatchThreadRequest {
            title: None,
            status: Some(ChatThreadStatus::Archived),
            expected_revision: 1,
        },
        at(40),
    )
    .expect("archive");
    let open = s
        .chat_thread_list(&ChatThreadQuery {
            status: Some(ChatThreadStatus::Open),
            ..Default::default()
        })
        .expect("open");
    assert!(open.items.iter().all(|t| t.id != b.id));
    assert_eq!(open.items.len(), 2);
    for bad in [Some(0), Some(101)] {
        let e = s
            .chat_thread_list(&ChatThreadQuery {
                limit: bad,
                ..Default::default()
            })
            .expect_err("limit");
        assert_eq!(status(e), 400);
    }
    let e = s
        .chat_thread_list(&ChatThreadQuery {
            before: Some("garbage".into()),
            ..Default::default()
        })
        .expect_err("cursor");
    assert_eq!(status(e), 400);
    assert_eq!(
        s.chat_thread_list(&ChatThreadQuery {
            limit: Some(100),
            ..Default::default()
        })
        .expect("max")
        .items
        .len(),
        3
    );
}

#[test]
fn chat_store_search_takes_fts_syntax_literally_and_dedups_threads() {
    let s = store();
    let a = create(&s, "a", "alpha report", 0);
    let b = create(&s, "b", "other", 1);
    post(&s, &a.id, "a1", "alpha beta", 2);
    post(&s, &a.id, "a2", "alpha again", 3);
    post(&s, &b.id, "b1", "gamma", 4);
    post(&s, &b.id, "b2", "say \"quoted\" text:gamma", 5);
    let search = |q: &str| -> Vec<String> {
        s.chat_thread_list(&ChatThreadQuery {
            q: Some(q.into()),
            ..Default::default()
        })
        .expect("search must not raise FTS syntax errors")
        .items
        .into_iter()
        .map(|t| t.id)
        .collect()
    };
    // Title and two messages hit thread a: one row.
    assert_eq!(search("alpha"), vec![a.id.clone()]);
    // FTS operators are words: no OR, no column filter, no NEAR, no prefix, no negation.
    assert!(search("alpha OR gamma").is_empty());
    assert!(search("title:alpha").is_empty());
    assert_eq!(
        search("text:gamma"),
        vec![b.id.clone()],
        "phrase 'text gamma' is in b2"
    );
    assert!(search("NEAR(alpha beta)").is_empty());
    assert!(search("alph*").is_empty());
    assert!(search("-alpha").len() <= 1);
    assert_eq!(search("\"quoted\""), vec![b.id.clone()]);
    assert!(search("\"").is_empty());
    assert!(search("(").is_empty());
    assert!(search("^gamma").len() <= 1);
    assert_eq!(
        chat_fts_literal("a OR \"b"),
        Some("\"a\" \"OR\" \"\"\"b\"".into())
    );
    // Blank q is the plain list.
    assert_eq!(search("   ").len(), 2);
}

/// ADR 2026-10-22-cos-fixed-threads D1: a legacy thread is read-only. Human and CoS writes are
/// refused with 409; the thread stays readable and its messages are unchanged.
#[test]
fn chat_store_legacy_thread_is_read_only() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    post(&s, &t.id, "before", "移行前の本文", 1);
    make_legacy(&s, &t.id);
    let e = s
        .chat_message_post(&t.id, &req("after", "旧スレッドへ"), at(2))
        .expect_err("legacy is read-only");
    assert_eq!(status(e), 409);
    let e = s
        .chat_message_post(&t.id, &req("after", "旧スレッドへ"), at(2))
        .expect_err("legacy is read-only");
    assert!(e.to_string().contains("legacy"));
    let listed = s
        .chat_message_list(&t.id, &ChatMessageQuery::default())
        .expect("list");
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].text, "移行前の本文");
    // The same input is accepted by the fixed general CoS thread.
    let general = s
        .cos_thread_open(&ChatOpenThreadRequest { project_id: None }, at(3))
        .expect("general");
    post(&s, &general.thread.id, "after", "旧スレッドへ", 3);
}

#[test]
fn chat_store_thread_patch_revision_and_archive_rules() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    let cos = create(&s, "cos", "CoS", 0);
    // Queued before the thread became legacy (legacy threads refuse new input).
    let m = post(&s, &t.id, "m", "hi", 0);
    make_legacy(&s, &t.id);
    let e = s
        .chat_thread_patch(
            &t.id,
            &ChatPatchThreadRequest {
                title: Some("B".into()),
                status: None,
                expected_revision: 9,
            },
            at(1),
        )
        .expect_err("stale revision");
    assert_eq!(status(e), 409);
    let renamed = s
        .chat_thread_patch(
            &t.id,
            &ChatPatchThreadRequest {
                title: Some("B".into()),
                status: None,
                expected_revision: 1,
            },
            at(2),
        )
        .expect("rename");
    assert_eq!((renamed.title.as_str(), renamed.revision), ("B", 2));
    let archive = ChatPatchThreadRequest {
        title: None,
        status: Some(ChatThreadStatus::Archived),
        expected_revision: 2,
    };
    assert_eq!(
        status(
            s.chat_thread_patch(&t.id, &archive, at(4))
                .expect_err("queued")
        ),
        409
    );
    claim(&s, &t.id, "r1", 5).expect("claimed");
    assert_eq!(
        status(
            s.chat_thread_patch(&t.id, &archive, at(6))
                .expect_err("run")
        ),
        409
    );
    s.chat_run_finish("r1", ChatRunState::Completed, Some("ok"), None, at(7))
        .expect("finish");
    let archived = s
        .chat_thread_patch(&t.id, &archive, at(8))
        .expect("archive");
    assert_eq!(archived.status, ChatThreadStatus::Archived);
    let e = s
        .chat_message_post(&t.id, &req("m2", "x"), at(9))
        .expect_err("archived");
    assert_eq!(status(e), 409);
    // The original message replays even after archive.
    assert_eq!(
        s.chat_message_post(&t.id, &req("m", "hi"), at(10))
            .expect("replay")
            .response
            .message
            .id,
        m.id
    );
    let empty = ChatPatchThreadRequest {
        title: None,
        status: None,
        expected_revision: 3,
    };
    assert_eq!(
        status(
            s.chat_thread_patch(&t.id, &empty, at(11))
                .expect_err("empty")
        ),
        422
    );
    let e = s
        .chat_thread_patch(
            &cos.id,
            &ChatPatchThreadRequest {
                title: None,
                status: Some(ChatThreadStatus::Archived),
                expected_revision: 1,
            },
            at(12),
        )
        .expect_err("CoS thread archive");
    assert_eq!(status(e), 409);
    assert_eq!(
        status(
            s.chat_thread_patch("missing", &empty, at(13))
                .expect_err("404")
        ),
        422,
        "an empty patch is rejected before the lookup"
    );
    let e = s
        .chat_thread_patch(
            "missing",
            &ChatPatchThreadRequest {
                title: Some("x".into()),
                status: None,
                expected_revision: 1,
            },
            at(13),
        )
        .expect_err("404");
    assert_eq!(status(e), 404);
}

#[test]
fn chat_store_message_limits() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    let other = create(&s, "b", "B", 0);
    let max = "あ".repeat(CHAT_MESSAGE_TEXT_MAX_BYTES / 3) + "x";
    assert_eq!(max.len(), CHAT_MESSAGE_TEXT_MAX_BYTES);
    post(&s, &t.id, "max", &max, 1);
    let e = s
        .chat_message_post(&t.id, &req("over", &format!("{max}y")), at(2))
        .expect_err("over");
    assert_eq!(status(e), 413);
    let e = s
        .chat_message_post(&t.id, &req("blank", " \n\t"), at(3))
        .expect_err("blank");
    assert_eq!(status(e), 422);
    add_attachment(&s, "a1", &t.id);
    add_attachment(&s, "ax", &other.id);
    let mut with = req("blank-att", "  ");
    with.attachment_ids = vec!["a1".into()];
    let m = s
        .chat_message_post(&t.id, &with, at(4))
        .expect("blank with attachment");
    assert_eq!(m.response.message.attachment_ids, vec!["a1".to_string()]);
    let mut foreign = req("foreign", "x");
    foreign.attachment_ids = vec!["ax".into()];
    assert_eq!(
        status(
            s.chat_message_post(&t.id, &foreign, at(5))
                .expect_err("scope")
        ),
        422
    );
    let mut many = req("many", "x");
    many.attachment_ids = (0..11).map(|i| format!("z{i}")).collect();
    assert_eq!(
        status(s.chat_message_post(&t.id, &many, at(6)).expect_err("count")),
        413
    );
    let mut dup = req("dup", "x");
    dup.attachment_ids = vec!["a1".into(), "a1".into()];
    assert_eq!(
        status(s.chat_message_post(&t.id, &dup, at(6)).expect_err("dup")),
        422
    );
    let mut reply = req("reply", "x");
    reply.reply_to_id = Some("nope".into());
    assert_eq!(
        status(
            s.chat_message_post(&t.id, &reply, at(6))
                .expect_err("reply")
        ),
        422
    );
    assert_eq!(
        status(
            s.chat_message_post("missing", &req("k", "x"), at(6))
                .expect_err("thread")
        ),
        404
    );
    // Queue limit: 100 waiting messages (2 already queued).
    for i in 0..(CHAT_QUEUE_MAX - 2) {
        post(&s, &t.id, &format!("q{i}"), "q", 10);
    }
    let e = s
        .chat_message_post(&t.id, &req("q-over", "q"), at(11))
        .expect_err("queue full");
    assert_eq!(status(e), 429);
    let thread = s.chat_thread_get(&t.id).expect("get").expect("thread");
    assert_eq!(thread.queued_count as usize, CHAT_QUEUE_MAX);
}

#[test]
fn chat_store_message_replay_returns_same_message_and_conflicts_on_change() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    add_attachment(&s, "a1", &t.id);
    let mut r = req("c1", "直して");
    r.attachment_ids = vec!["a1".into()];
    let first = s.chat_message_post(&t.id, &r, at(1)).expect("post");
    assert!(first.created);
    assert_eq!(first.response.queue_position, 1);
    assert_eq!(first.response.run_id, None);
    assert_eq!(first.response.message.seq, 1);
    let again = s.chat_message_post(&t.id, &r, at(2)).expect("replay");
    assert!(!again.created);
    assert_eq!(again.response, first.response);
    let mut text = r.clone();
    text.text = "別".into();
    let mut att = r.clone();
    att.attachment_ids = vec![];
    let mut mode = r.clone();
    mode.mode = ChatSendMode::Interrupt;
    for changed in [text, att, mode] {
        assert_eq!(
            status(
                s.chat_message_post(&t.id, &changed, at(3))
                    .expect_err("conflict")
            ),
            409
        );
    }
    let next = post(&s, &t.id, "c2", "次", 4);
    assert_eq!(next.seq, 2, "a replay does not consume seq");
    let events = s
        .chat_events_page(&t.id, &ChatEventQuery::default())
        .expect("events");
    let message_events = events
        .items
        .iter()
        .filter(|e| e.event_type == ChatEventType::Message)
        .count();
    assert_eq!(message_events, 2);
}

#[test]
fn chat_store_message_pages_with_snapshot_event_id() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    for i in 1..=5 {
        post(&s, &t.id, &format!("m{i}"), &format!("text {i}"), i);
    }
    let seqs = |r: &ChatMessageListResponse| r.items.iter().map(|m| m.seq).collect::<Vec<_>>();
    let latest = s
        .chat_message_list(
            &t.id,
            &ChatMessageQuery {
                limit: Some(2),
                ..Default::default()
            },
        )
        .expect("latest");
    assert_eq!(seqs(&latest), vec![4, 5]);
    assert_eq!(latest.next_before_seq, Some(4));
    let detail = s.chat_thread_detail(&t.id).expect("detail");
    assert_eq!(latest.snapshot_event_id, detail.last_event_id);
    let older = s
        .chat_message_list(
            &t.id,
            &ChatMessageQuery {
                before_seq: Some(4),
                limit: Some(2),
                ..Default::default()
            },
        )
        .expect("older");
    assert_eq!(seqs(&older), vec![2, 3]);
    assert_eq!(older.next_before_seq, Some(2));
    let first = s
        .chat_message_list(
            &t.id,
            &ChatMessageQuery {
                before_seq: Some(2),
                limit: Some(2),
                ..Default::default()
            },
        )
        .expect("first");
    assert_eq!((seqs(&first), first.next_before_seq), (vec![1], None));
    let after = s
        .chat_message_list(
            &t.id,
            &ChatMessageQuery {
                after_seq: Some(1),
                limit: Some(3),
                ..Default::default()
            },
        )
        .expect("after");
    assert_eq!(
        (seqs(&after), after.next_after_seq),
        (vec![2, 3, 4], Some(4))
    );
    let e = s
        .chat_message_list(
            &t.id,
            &ChatMessageQuery {
                before_seq: Some(3),
                after_seq: Some(1),
                limit: None,
            },
        )
        .expect_err("exclusive");
    assert_eq!(status(e), 400);
    let e = s
        .chat_message_list(
            &t.id,
            &ChatMessageQuery {
                limit: Some(201),
                ..Default::default()
            },
        )
        .expect_err("limit");
    assert_eq!(status(e), 400);
    // Events after the snapshot are exactly those written after the read.
    post(&s, &t.id, "m6", "six", 6);
    let tail = s
        .chat_events_page(
            &t.id,
            &ChatEventQuery {
                after: Some(latest.snapshot_event_id.clone()),
                ..Default::default()
            },
        )
        .expect("tail");
    assert_eq!(tail.items.len(), 2, "message + queue for m6");
    match &tail.items[0].data {
        ChatEventData::Message(m) => assert_eq!(m.message.seq, 6),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn chat_store_cancel_only_queued_user_input() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    let m1 = post(&s, &t.id, "m1", "one", 1);
    let m2 = post(&s, &t.id, "m2", "two", 2);
    let run = claim(&s, &t.id, "r1", 3).expect("claim m1");
    assert_eq!(
        status(
            s.chat_message_cancel(&t.id, &m1.id, at(4))
                .expect_err("started")
        ),
        409
    );
    let output = run.output_message_id.clone().expect("output");
    assert_eq!(
        status(
            s.chat_message_cancel(&t.id, &output, at(4))
                .expect_err("assistant")
        ),
        409
    );
    let cancelled = s.chat_message_cancel(&t.id, &m2.id, at(5)).expect("cancel");
    assert_eq!(cancelled.state, ChatMessageState::Cancelled);
    let again = s
        .chat_message_cancel(&t.id, &m2.id, at(6))
        .expect("idempotent");
    assert_eq!(again, cancelled);
    assert_eq!(
        status(
            s.chat_message_cancel(&t.id, "missing", at(6))
                .expect_err("404")
        ),
        404
    );
    s.chat_run_finish("r1", ChatRunState::Completed, None, None, at(7))
        .expect("finish");
    assert!(
        claim(&s, &t.id, "r2", 8).is_none(),
        "cancelled input is not claimed"
    );
}

/// ADR 2026-10-28-cos-inbox-chat-summary D4: a daemon request (`role=system`, queued) is in the
/// queue event, waits behind a person's later message, and a person can cancel it.
#[test]
fn chat_store_system_request_queues_after_people_and_can_be_cancelled() {
    let s = store();
    let t = create(&s, "sys", "Sys", 0);
    let request = s
        .chat_system_queue_once(&t.id, "cos-fallback-summary:i1", "要約の依頼", at(1))
        .expect("queue");
    assert_eq!(request.state, ChatMessageState::Queued);
    let again = s
        .chat_system_queue_once(&t.id, "cos-fallback-summary:i1", "要約の依頼", at(2))
        .expect("idempotent");
    assert_eq!(again.id, request.id);
    let person = post(&s, &t.id, "m1", "人の発言", 3);
    let snapshot = s.chat_thread_get(&t.id).expect("thread").expect("exists");
    assert_eq!(snapshot.queued_count, 2);
    let run = claim(&s, &t.id, "r1", 4).expect("claim");
    assert_eq!(
        run.input_message_id, person.id,
        "a person's message goes first"
    );
    s.chat_run_finish("r1", ChatRunState::Completed, None, None, at(5))
        .expect("finish");
    let cancelled = s
        .chat_message_cancel(&t.id, &request.id, at(6))
        .expect("cancel the daemon request");
    assert_eq!(cancelled.state, ChatMessageState::Cancelled);
    assert!(
        claim(&s, &t.id, "r2", 7).is_none(),
        "cancelled request is not claimed"
    );
    let retried = s
        .chat_system_queue_retry_failed(&t.id, "cos-fallback-summary:", 3, at(8))
        .expect("retry");
    assert!(retried.is_empty(), "a cancelled request is not retried");
}

/// D4: a failed request is queued again as `<key>#2`, `<key>#3`, then no more.
#[test]
fn chat_store_system_request_failed_run_is_queued_again_up_to_the_limit() {
    let s = store();
    let t = create(&s, "sys-retry", "Sys", 0);
    let first = s
        .chat_system_queue_once(&t.id, "cos-fallback-summary:i1", "要約の依頼", at(1))
        .expect("queue");
    let mut keys = vec![first.client_message_id.clone()];
    for n in 0..4_i64 {
        let run_id = format!("r{n}");
        if claim(&s, &t.id, &run_id, 10 * n + 2).is_none() {
            break;
        }
        s.chat_run_finish(
            &run_id,
            ChatRunState::Failed,
            None,
            Some("boom"),
            at(10 * n + 3),
        )
        .expect("fail");
        let retried = s
            .chat_system_queue_retry_failed(&t.id, "cos-fallback-summary:", 3, at(10 * n + 4))
            .expect("retry");
        let again = s
            .chat_system_queue_retry_failed(&t.id, "cos-fallback-summary:", 3, at(10 * n + 5))
            .expect("retry is idempotent");
        assert!(again.is_empty());
        for m in retried {
            assert_eq!(m.role, ChatMessageRole::System);
            assert_eq!(m.text, "要約の依頼");
            keys.push(m.client_message_id.clone());
        }
    }
    assert_eq!(
        keys,
        vec![
            Some("cos-fallback-summary:i1".to_owned()),
            Some("cos-fallback-summary:i1#2".to_owned()),
            Some("cos-fallback-summary:i1#3".to_owned()),
        ]
    );
}

#[test]
fn chat_store_claim_is_fifo_with_one_live_run() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    let m1 = post(&s, &t.id, "m1", "one", 1);
    let m2 = post(&s, &t.id, "m2", "two", 2);
    let r1 = claim(&s, &t.id, "r1", 3).expect("first");
    assert_eq!(r1.input_message_id, m1.id);
    assert_eq!(r1.state, ChatRunState::Running);
    assert_eq!(r1.harness.as_deref(), Some("claude-code"));
    assert!(
        claim(&s, &t.id, "r2", 4).is_none(),
        "one live run per thread"
    );
    let thread = s.chat_thread_get(&t.id).expect("get").expect("thread");
    assert_eq!(thread.active_run_id.as_deref(), Some("r1"));
    assert_eq!(thread.queued_count, 1);
    s.chat_run_finish("r1", ChatRunState::Completed, Some("done"), None, at(5))
        .expect("finish");
    let r2 = claim(&s, &t.id, "r2", 6).expect("second");
    assert_eq!(r2.input_message_id, m2.id);
}

#[test]
fn chat_store_concurrent_claim_has_one_winner() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("chat.db");
    let first = Arc::new(SqliteStore::open(&path).expect("open"));
    let t = create(&first, "a", "A", 0);
    for i in 0..3 {
        post(&first, &t.id, &format!("m{i}"), "x", 1);
    }
    // Two connections (two stores) and four threads race for the same thread.
    let second = Arc::new(SqliteStore::open(&path).expect("open second"));
    let barrier = Arc::new(Barrier::new(4));
    let handles: Vec<_> = (0..4)
        .map(|i| {
            let s = if i % 2 == 0 {
                first.clone()
            } else {
                second.clone()
            };
            let b = barrier.clone();
            let thread_id = t.id.clone();
            std::thread::spawn(move || {
                b.wait();
                s.chat_run_claim_next(&thread_id, &format!("r{i}"), &json!({}), at(2))
            })
        })
        .collect();
    let mut winners = 0;
    for h in handles {
        match h.join().expect("join") {
            Ok(Some(_)) => winners += 1,
            Ok(None) => {}
            Err(e) => panic!("claim failed: {e}"),
        }
    }
    assert_eq!(winners, 1);
    let live: i64 = first
        .lock()
        .expect("lock")
        .query_row(
            "SELECT COUNT(*) FROM chat_runs WHERE thread_id=?1 AND state IN ('running','stopping')",
            params![t.id],
            |row| row.get(0),
        )
        .expect("count");
    assert_eq!(live, 1);
}

#[test]
fn chat_store_run_progress_events_and_finish() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    let input = post(&s, &t.id, "m1", "one", 1);
    let run = claim(&s, &t.id, "r1", 2).expect("claim");
    let output = run.output_message_id.clone().expect("output");
    s.chat_run_status("r1", ChatStatusPhase::Thinking, "確認中", at(3))
        .expect("status");
    s.chat_run_append_text("r1", "確認", at(4))
        .expect("delta 1");
    s.chat_run_append_text("r1", "します", at(5))
        .expect("delta 2");
    let long = "é".repeat(3000); // 6000 bytes
    s.chat_run_tool(
        "r1",
        &ChatToolData {
            call_id: "c1".into(),
            name: "Bash".into(),
            state: ChatToolState::Completed,
            summary: "ls".into(),
            detail: Some(long),
            error: false,
            truncated: false,
        },
        at(6),
    )
    .expect("tool");
    let page = s
        .chat_events_page(
            &t.id,
            &ChatEventQuery {
                run_id: Some("r1".into()),
                ..Default::default()
            },
        )
        .expect("run events");
    let deltas: Vec<_> = page
        .items
        .iter()
        .filter_map(|e| match &e.data {
            ChatEventData::TextDelta(d) => Some((d.offset, d.text.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        deltas,
        vec![(0, "確認".to_string()), (6, "します".to_string())]
    );
    let tool = page
        .items
        .iter()
        .find_map(|e| match &e.data {
            ChatEventData::Tool(d) => Some(d.clone()),
            _ => None,
        })
        .expect("tool event");
    assert!(tool.truncated);
    assert!(tool.detail.as_deref().map(str::len).unwrap_or(0) <= CHAT_TOOL_DETAIL_MAX_BYTES);
    assert!(page.items.iter().all(|e| e.run_id.as_deref() == Some("r1")));
    let done = s
        .chat_run_finish(
            "r1",
            ChatRunState::Completed,
            Some("確認しました"),
            None,
            at(7),
        )
        .expect("finish");
    assert_eq!(done.state, ChatRunState::Completed);
    assert!(done.finished_at.is_some());
    let again = s
        .chat_run_finish("r1", ChatRunState::Completed, None, None, at(8))
        .expect("idempotent");
    assert_eq!(again, done);
    assert_eq!(
        status(
            s.chat_run_finish("r1", ChatRunState::Failed, None, None, at(8))
                .expect_err("other terminal")
        ),
        409
    );
    assert_eq!(
        status(
            s.chat_run_append_text("r1", "late", at(9))
                .expect_err("finished")
        ),
        409
    );
    assert_eq!(
        status(
            s.chat_run_finish("r1", ChatRunState::Running, None, None, at(9))
                .expect_err("not terminal")
        ),
        422
    );
    let list = s
        .chat_message_list(&t.id, &ChatMessageQuery::default())
        .expect("messages");
    let by_id = |id: &str| {
        list.items
            .iter()
            .find(|m| m.id == id)
            .cloned()
            .expect("msg")
    };
    assert_eq!(by_id(&input.id).state, ChatMessageState::Completed);
    let out = by_id(&output);
    assert_eq!(
        (out.text.as_str(), out.state),
        ("確認しました", ChatMessageState::Completed)
    );
    assert_eq!(out.reply_to_id.as_deref(), Some(input.id.as_str()));
    assert_eq!(s.chat_run_get(&t.id, "r1").expect("get"), done);
    assert_eq!(status(s.chat_run_get(&t.id, "zz").expect_err("404")), 404);
}

#[test]
fn chat_store_stop_pauses_queue_and_late_stop_is_noop() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    post(&s, &t.id, "m1", "one", 1);
    post(&s, &t.id, "m2", "two", 2);
    post(&s, &t.id, "m3", "three", 3);
    claim(&s, &t.id, "r1", 4).expect("r1");
    let stop = s.chat_run_stop(&t.id, "r1", at(5)).expect("stop");
    assert!(stop.accepted);
    assert_eq!(stop.response.run.state, ChatRunState::Stopping);
    assert!(stop.response.queue_paused);
    let again = s.chat_run_stop(&t.id, "r1", at(6)).expect("stopping again");
    assert!(again.accepted);
    let stopped = s
        .chat_run_finish("r1", ChatRunState::Stopped, None, None, at(7))
        .expect("stopped");
    assert_eq!(stopped.state, ChatRunState::Stopped);
    // Paused: the next queued message does not start.
    assert!(claim(&s, &t.id, "r2", 8).is_none());
    // Terminal replay: 200, nothing changes.
    let replay = s
        .chat_run_stop(&t.id, "r1", at(9))
        .expect("terminal replay");
    assert!(!replay.accepted);
    assert_eq!(replay.response.run.state, ChatRunState::Stopped);
    let thread = s.chat_thread_get(&t.id).expect("get").expect("thread");
    let resumed = s
        .chat_thread_resume_queue(&t.id, thread.revision, at(10))
        .expect("resume");
    assert!(!resumed.queue_paused);
    assert_eq!(
        status(
            s.chat_thread_resume_queue(&t.id, thread.revision, at(10))
                .expect_err("stale revision")
        ),
        409
    );
    let r2 = claim(&s, &t.id, "r2", 11).expect("r2 after resume");
    // A late stop for the old run must not stop or pause the new run.
    let late = s.chat_run_stop(&t.id, "r1", at(12)).expect("late stop");
    assert!(!late.accepted);
    assert!(!late.response.queue_paused);
    assert_eq!(
        s.chat_run_get(&t.id, &r2.id).expect("r2").state,
        ChatRunState::Running
    );
    assert_eq!(
        status(s.chat_run_stop(&t.id, "nope", at(13)).expect_err("404")),
        404
    );
    let other = create(&s, "b", "B", 14);
    assert_eq!(
        status(
            s.chat_run_stop(&other.id, &r2.id, at(15))
                .expect_err("wrong thread")
        ),
        404
    );
    // The paused input of the stopped run is interrupted, not re-queued.
    let msgs = s
        .chat_message_list(&t.id, &ChatMessageQuery::default())
        .expect("msgs");
    assert_eq!(msgs.items[0].state, ChatMessageState::Interrupted);
}

#[test]
fn chat_store_send_with_resume_queue_unpauses() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    post(&s, &t.id, "m1", "one", 1);
    claim(&s, &t.id, "r1", 2).expect("r1");
    s.chat_run_stop(&t.id, "r1", at(3)).expect("stop");
    s.chat_run_finish("r1", ChatRunState::Stopped, None, None, at(4))
        .expect("stopped");
    post(&s, &t.id, "m2", "no resume", 5);
    assert!(
        claim(&s, &t.id, "r2", 6).is_none(),
        "send without resume_queue keeps pause"
    );
    let mut r = req("m3", "resume");
    r.resume_queue = true;
    let posted = s.chat_message_post(&t.id, &r, at(7)).expect("post");
    assert_eq!(posted.response.queue_position, 2);
    let thread = s.chat_thread_get(&t.id).expect("get").expect("thread");
    assert!(!thread.queue_paused);
    let r2 = claim(&s, &t.id, "r2", 8).expect("fifo resumes");
    let m2 = s
        .chat_message_list(&t.id, &ChatMessageQuery::default())
        .expect("msgs")
        .items
        .into_iter()
        .find(|m| m.client_message_id.as_deref() == Some("m2"))
        .expect("m2");
    assert_eq!(r2.input_message_id, m2.id);
}

#[test]
fn chat_store_interrupt_runs_first_then_queue_keeps_pause_state() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    post(&s, &t.id, "m1", "one", 1);
    let m2 = post(&s, &t.id, "m2", "two", 2);
    claim(&s, &t.id, "r1", 3).expect("r1");
    let mut i = req("int", "割り込み");
    i.mode = ChatSendMode::Interrupt;
    let posted = s.chat_message_post(&t.id, &i, at(4)).expect("interrupt");
    assert_eq!(
        posted.response.queue_position, 1,
        "interrupt goes ahead of m2"
    );
    let r1 = s.chat_run_get(&t.id, "r1").expect("r1");
    assert_eq!(r1.state, ChatRunState::Stopping);
    let thread = s.chat_thread_get(&t.id).expect("get").expect("thread");
    assert!(!thread.queue_paused, "interrupt does not pause the queue");
    // Nothing starts until the old run ends.
    assert!(claim(&s, &t.id, "r2", 5).is_none());
    s.chat_run_finish("r1", ChatRunState::Interrupted, None, None, at(6))
        .expect("old run ends");
    let r2 = claim(&s, &t.id, "r2", 7).expect("interrupt runs");
    assert_eq!(r2.input_message_id, posted.response.message.id);
    s.chat_run_finish("r2", ChatRunState::Completed, None, None, at(8))
        .expect("r2 done");
    let r3 = claim(&s, &t.id, "r3", 9).expect("queue continues (not paused)");
    assert_eq!(r3.input_message_id, m2.id);

    // When the queue is paused, only the interrupt message runs.
    let p = create(&s, "b", "B", 10);
    post(&s, &p.id, "p1", "one", 11);
    let p2 = post(&s, &p.id, "p2", "two", 12);
    claim(&s, &p.id, "p-r1", 13).expect("p-r1");
    s.chat_run_stop(&p.id, "p-r1", at(14)).expect("stop pauses");
    let mut pi = req("p-int", "割り込み");
    pi.mode = ChatSendMode::Interrupt;
    let pint = s.chat_message_post(&p.id, &pi, at(15)).expect("interrupt");
    s.chat_run_finish("p-r1", ChatRunState::Stopped, None, None, at(16))
        .expect("stopped");
    let pr2 = claim(&s, &p.id, "p-r2", 17).expect("interrupt ignores pause");
    assert_eq!(pr2.input_message_id, pint.response.message.id);
    s.chat_run_finish("p-r2", ChatRunState::Completed, None, None, at(18))
        .expect("done");
    assert!(claim(&s, &p.id, "p-r3", 19).is_none(), "rest stays paused");
    let thread = s.chat_thread_get(&p.id).expect("get").expect("thread");
    s.chat_thread_resume_queue(&p.id, thread.revision, at(20))
        .expect("resume");
    assert_eq!(
        claim(&s, &p.id, "p-r3", 21)
            .expect("resumed")
            .input_message_id,
        p2.id
    );
}

#[test]
fn chat_store_event_retention_and_cursor_expiry_use_injected_clock() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    let keep_thread = create(&s, "b", "B", 0);
    post(&s, &t.id, "m1", "one", 1);
    claim(&s, &t.id, "r1", 2).expect("r1");
    let first_delta = s.chat_run_append_text("r1", "abc", at(3)).expect("delta");
    let last_delta = s.chat_run_append_text("r1", "def", at(4)).expect("delta");
    s.chat_run_finish("r1", ChatRunState::Completed, None, None, at(5))
        .expect("finish");
    // A live run's deltas are never removed.
    post(&s, &t.id, "m2", "two", 6);
    claim(&s, &t.id, "r2", 7).expect("r2");
    let live_delta = s.chat_run_append_text("r2", "live", at(8)).expect("delta");
    post(&s, &keep_thread.id, "k1", "k", 9);

    let retention = Duration::days(CHAT_EVENT_RETENTION_DAYS);
    // 1 second before the boundary: nothing is removed.
    let removed = s
        .chat_events_retention(at(5) + retention - Duration::seconds(1), retention)
        .expect("retention early")
        .removed;
    assert_eq!(removed, 0);
    let early = (first_delta - 1).to_string();
    s.chat_event_cursor_check(&t.id, &early)
        .expect("not yet expired");

    let removed = s
        .chat_events_retention(at(5) + retention, retention)
        .expect("retention at boundary")
        .removed;
    assert_eq!(removed, 2);
    let expired = s
        .chat_event_cursor_check(&t.id, &early)
        .expect_err("expired");
    assert_eq!(status(expired), 410);
    let e = s
        .chat_events_page(
            &t.id,
            &ChatEventQuery {
                after: Some(first_delta.to_string()),
                ..Default::default()
            },
        )
        .expect_err("page with expired cursor");
    assert_eq!(status(e), 410);
    // At or after the removed range the cursor is valid; 0 replays what remains.
    s.chat_event_cursor_check(&t.id, &last_delta.to_string())
        .expect("cursor at watermark");
    let all = s
        .chat_events_page(
            &t.id,
            &ChatEventQuery {
                after: Some("0".into()),
                limit: Some(500),
                ..Default::default()
            },
        )
        .expect("from 0");
    let ids: Vec<i64> = all
        .items
        .iter()
        .map(|e| e.id.parse().expect("id"))
        .collect();
    assert!(!ids.contains(&first_delta) && !ids.contains(&last_delta));
    assert!(ids.contains(&live_delta));
    assert!(
        all.items.iter().any(|e| e.event_type == ChatEventType::Run),
        "run/message events stay"
    );
    // The other thread has no watermark.
    s.chat_event_cursor_check(&keep_thread.id, "1")
        .expect("other thread");
    // Messages keep the full text.
    let msgs = s
        .chat_message_list(&t.id, &ChatMessageQuery::default())
        .expect("msgs");
    assert!(msgs.items.iter().any(|m| m.text == "abcdef"));
    // Re-running retention is a no-op.
    assert_eq!(
        s.chat_events_retention(at(5) + retention * 2, retention)
            .expect("again")
            .removed,
        0
    );
}

#[test]
fn chat_store_future_and_malformed_cursors_are_bad_requests() {
    let s = store();
    let t = create(&s, "a", "A", 0);
    let last: i64 = s
        .chat_thread_detail(&t.id)
        .expect("detail")
        .last_event_id
        .parse()
        .expect("id");
    s.chat_event_cursor_check(&t.id, &last.to_string())
        .expect("current");
    for bad in [(last + 1).to_string(), "-1".into(), "abc".into(), "".into()] {
        let e = s
            .chat_event_cursor_check(&t.id, &bad)
            .expect_err("bad cursor");
        assert_eq!(status(e), 400, "{bad:?}");
    }
    assert_eq!(
        status(s.chat_event_cursor_check("missing", "0").expect_err("404")),
        404
    );
    let e = s
        .chat_events_page(
            &t.id,
            &ChatEventQuery {
                limit: Some(501),
                ..Default::default()
            },
        )
        .expect_err("limit");
    assert_eq!(status(e), 400);
}

/// ADR 2026-10-08-cos-workspace-files-in-chat D1/D2: workspace files pinned to a CoS reply appear
/// in `attachment_ids` and `workspace_files`; only assistant replies and same-thread blobs.
#[test]
fn cos_workspace_files_attach_to_assistant_reply() {
    let s = store();
    let t = create(&s, "ws-files", "Workspace", 0);
    let other = create(&s, "ws-other", "Other", 0);
    let input = post(&s, &t.id, "c1", "手順を書いて", 1);
    let run = claim(&s, &t.id, "run-ws", 2).expect("claimed");
    let output = run.output_message_id.clone().expect("output message");
    let md = "01M4CDNAZF1CDBZVHFDZ1JZJA1";
    let foreign = "01M4CDNAZF1CDBZVHFDZ1JZJA2";
    add_attachment(&s, md, &t.id);
    add_attachment(&s, foreign, &other.id);
    let files = vec![ChatWorkspaceFile {
        path: "artifacts/setup.md".into(),
        attachment_id: md.into(),
    }];

    assert_eq!(
        status(
            s.chat_message_attach_workspace_files(&t.id, &input.id, &files, &[], at(3))
                .expect_err("user message")
        ),
        422
    );
    let wrong = vec![ChatWorkspaceFile {
        path: "x.md".into(),
        attachment_id: foreign.into(),
    }];
    assert_eq!(
        status(
            s.chat_message_attach_workspace_files(&t.id, &output, &wrong, &[], at(3))
                .expect_err("other thread")
        ),
        409
    );

    let message = s
        .chat_message_attach_workspace_files(&t.id, &output, &files, &[], at(3))
        .expect("attach");
    assert_eq!(message.attachment_ids, vec![md.to_string()]);
    assert_eq!(message.workspace_files, files);
    // Idempotent, and the run's terminal message event carries the files.
    s.chat_message_attach_workspace_files(&t.id, &output, &files, &[], at(4))
        .expect("repeat");
    s.chat_run_finish(
        "run-ws",
        ChatRunState::Completed,
        Some("`artifacts/setup.md` を見て"),
        None,
        at(5),
    )
    .expect("finish");
    let listed = s
        .chat_message_list(&t.id, &ChatMessageQuery::default())
        .expect("list")
        .items
        .into_iter()
        .find(|m| m.id == output)
        .expect("reply");
    assert_eq!(listed.attachment_ids, vec![md.to_string()]);
    assert_eq!(listed.workspace_files, files);
    let json = serde_json::to_value(&listed).expect("json");
    assert_eq!(json["workspace_files"][0]["path"], "artifacts/setup.md");
    let expires: Option<String> = s
        .lock()
        .expect("lock")
        .query_row(
            "SELECT expires_at FROM chat_attachments WHERE id=?1",
            [md],
            |r| r.get(0),
        )
        .expect("row");
    assert_eq!(expires, None, "a pinned blob is not an orphan");
}

#[test]
fn cos_chat_mcp_metadata_and_atomic_validation() {
    let s = store();
    let input = s
        .chat_mcp_instruct("chatgpt-rdc", None, None, "依頼", None, None, at(0))
        .unwrap()
        .response
        .message;
    store::read_tx(&s, |conn| {
        let (author, legacy): (String, Option<String>) = conn.query_row(
            "SELECT json_extract(metadata_json,'$.author'),legacy_message_id FROM chat_messages WHERE id=?1",
            [&input.id], |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        assert_eq!(author, "mcp:chatgpt-rdc");
        assert_eq!(legacy, None);
        Ok(())
    }).unwrap();
    assert!(
        s.chat_mcp_instruct("chatgpt", None, None, "", None, None, at(1))
            .is_err()
    );
    assert!(
        s.chat_mcp_instruct("chatgpt", None, Some("missing"), "依頼", None, None, at(1))
            .is_err()
    );
    let threads = s.chat_thread_list(&ChatThreadQuery::default()).unwrap();
    assert_eq!(threads.items.len(), 1);
}

#[test]
fn cos_chat_mcp_input_goes_to_the_general_cos_without_a_new_thread() {
    let s = store();
    let text = format!("{}\nsecond line", "調".repeat(80));
    let input = s
        .chat_mcp_instruct("chatgpt", None, None, &text, None, None, at(0))
        .unwrap()
        .response
        .message;
    assert_eq!(input.text, text);
    let thread = s.chat_thread_get(&input.thread_id).unwrap().unwrap();
    assert_eq!(thread.kind, ChatThreadKind::General);
    let again = s
        .chat_mcp_instruct("chatgpt", None, None, "next", None, None, at(1))
        .unwrap()
        .response
        .message;
    assert_eq!(again.thread_id, input.thread_id);
}

/// ADR 2026-10-27-relayed-instructions D1/D2: a relayed instruction is a queued `role=user`
/// message carrying the author, the person's time, the thread's project and the task scope.
/// The same `client_message_id` with a different relay is a conflict; a person's own post
/// records only the author.
#[test]
fn cos_chat_relay_post_records_author_time_and_scope() {
    use crate::store::tests::sample_task;
    let s = store();
    let project = crate::ProjectId::new();
    let thread = crate::chat::test_project_thread(&s, &project.to_string(), at(0));
    let mut task = sample_task(crate::Status::Ready);
    task.project_id = Some(project);
    s.create_task(&task, vec![]).expect("task");
    let req = ChatRelayRequest {
        client_message_id: "relay-1".into(),
        text: "何台落としてもいいので続けて".into(),
        said_at: "2026-10-04T03:50:00Z".into(),
        task_ids: vec![task.id.to_string()],
        expires_at: Some("2026-10-06T00:00:00Z".into()),
        discussion_mode: None,
    };
    let now = OffsetDateTime::parse(
        "2026-10-04T04:01:00Z",
        &time::format_description::well_known::Rfc3339,
    )
    .expect("now");
    let posted = s
        .chat_relay_post(&thread.id, &req, "operator:claude-code", now)
        .expect("relay");
    assert!(posted.created);
    let message = posted.response.message;
    assert_eq!(message.role, ChatMessageRole::User);
    assert_eq!(message.state, ChatMessageState::Queued);
    assert_eq!(message.text, req.text);
    assert_eq!(message.author.as_deref(), Some("operator:claude-code"));
    let relay = message.relay.clone().expect("relay record");
    assert_eq!(relay.relayed_by, "operator:claude-code");
    assert_eq!(relay.said_at, "2026-10-04T03:50:00.000Z");
    assert_eq!(
        relay.scope.project_id.as_deref(),
        Some(project.to_string().as_str())
    );
    assert_eq!(relay.scope.task_ids, vec![task.id.to_string()]);
    assert_eq!(
        relay.scope.expires_at.as_deref(),
        Some("2026-10-06T00:00:00.000Z")
    );
    // Read back through the list and the single-message getter.
    let got = s.chat_message_get(&thread.id, &message.id).expect("get");
    assert_eq!(got.relay, Some(relay.clone()));
    assert_eq!(got.author, message.author);
    // Same key, same content: the same message. Same key, different scope: conflict.
    let again = s
        .chat_relay_post(&thread.id, &req, "operator:claude-code", now)
        .expect("replay");
    assert!(!again.created);
    assert_eq!(again.response.message.id, message.id);
    let mut other = req.clone();
    other.expires_at = None;
    assert!(matches!(
        s.chat_relay_post(&thread.id, &other, "operator:claude-code", now),
        Err(ChatError::Conflict(_))
    ));
    // A person's own post records the author and no relay.
    let own = s
        .chat_message_post_as(
            &thread.id,
            &req_plain("own-1", "自分の発言"),
            "human:web",
            now,
        )
        .expect("own")
        .response
        .message;
    assert_eq!(own.author.as_deref(), Some("human:web"));
    assert_eq!(own.relay, None);
    // The listing of live relays has the relay only (newest first) and drops it once expired.
    let live = s.chat_relayed_instructions(&thread.id, now).expect("live");
    assert_eq!(
        live.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        [message.id.as_str()]
    );
    let later = now + Duration::days(2);
    assert!(
        s.chat_relayed_instructions(&thread.id, later)
            .expect("expired")
            .is_empty()
    );
    assert!(relay_expired(&relay, later));
    assert!(!relay_expired(&relay, now));
}

fn req_plain(key: &str, text: &str) -> ChatPostMessageRequest {
    req(key, text)
}

/// D2: relay validation happens in the write transaction: a future `said_at`, an expiry not
/// after `said_at`, an unknown task, a duplicate task and more than the task limit are refused.
#[test]
fn cos_chat_relay_post_validates_times_and_tasks() {
    let s = store();
    let thread = create(&s, "p-validate", "t", 0);
    let now = at(100);
    let base = ChatRelayRequest {
        client_message_id: "relay-v".into(),
        text: "続けて".into(),
        said_at: "2026-10-04T00:00:00Z".into(),
        task_ids: vec![],
        expires_at: None,
        discussion_mode: None,
    };
    let invalid = |req: ChatRelayRequest| {
        let err = s
            .chat_relay_post(&thread.id, &req, "operator:x", now)
            .expect_err("refused");
        match err {
            ChatError::Invalid(detail) | ChatError::TooLarge(detail) => detail,
            other => panic!("unexpected {other:?}"),
        }
    };
    let future = ChatRelayRequest {
        said_at: crate::chat::store::chat_ts(now + Duration::minutes(1)),
        ..base.clone()
    };
    assert!(invalid(future).contains("said_at"));
    let garbage = ChatRelayRequest {
        said_at: "yesterday".into(),
        ..base.clone()
    };
    assert!(invalid(garbage).contains("RFC 3339"));
    let reversed = ChatRelayRequest {
        expires_at: Some("2026-10-03T00:00:00Z".into()),
        ..base.clone()
    };
    assert!(invalid(reversed).contains("expires_at"));
    let unknown = ChatRelayRequest {
        task_ids: vec![crate::TaskId::new().to_string()],
        ..base.clone()
    };
    assert!(invalid(unknown).contains("not found"));
    let too_many = ChatRelayRequest {
        task_ids: (0..=CHAT_RELAY_TASKS_MAX)
            .map(|_| crate::TaskId::new().to_string())
            .collect(),
        ..base.clone()
    };
    assert!(invalid(too_many).contains("task_ids"));
    // Nothing was written.
    assert!(
        s.chat_relayed_instructions(&thread.id, now)
            .expect("list")
            .is_empty()
    );
    // A valid relay without tasks or expiry is accepted in the general thread with no project.
    let general = s
        .cos_thread_open(&ChatOpenThreadRequest { project_id: None }, now)
        .expect("general")
        .thread;
    let posted = s
        .chat_relay_post(&general.id, &base, "operator:x", now)
        .expect("relay")
        .response
        .message;
    let relay = posted.relay.expect("relay");
    assert_eq!(relay.scope.project_id, None);
    assert!(relay.scope.task_ids.is_empty());
    assert_eq!(relay.scope.expires_at, None);
}

/// D2: `console_instruct` with a relay records `mcp:<client_id>` as the relayer and keeps the
/// receipt that `chat_mcp_reply` resolves.
#[test]
fn cos_chat_mcp_instruct_relay_is_recorded_with_the_client_as_relayer() {
    let s = store();
    let relay = ChatRelayRequest {
        client_message_id: String::new(),
        text: "sonnet で".into(),
        said_at: "2026-10-04T10:00:00Z".into(),
        task_ids: vec![],
        expires_at: None,
        discussion_mode: None,
    };
    let message = s
        .chat_mcp_instruct(
            "chatgpt",
            None,
            None,
            "sonnet で",
            Some(&relay),
            None,
            at(0),
        )
        .expect("instruct")
        .response
        .message;
    assert_eq!(message.author.as_deref(), Some("mcp:chatgpt"));
    let record = message.relay.expect("relay");
    assert_eq!(record.relayed_by, "mcp:chatgpt");
    assert_eq!(record.said_at, "2026-10-04T10:00:00.000Z");
    let receipt = s.chat_mcp_reply(Some(&message.id), None).expect("reply");
    assert!(receipt.is_some(), "the receipt still resolves");
    let plain = s
        .chat_mcp_instruct("chatgpt", None, None, "plain", None, None, at(1))
        .expect("plain")
        .response
        .message;
    assert_eq!(plain.author.as_deref(), Some("mcp:chatgpt"));
    assert_eq!(plain.relay, None);
}

/// ADR 2026-10-28-cos-review-back-thread D1: the review thread is one thread, opened
/// idempotently, and is left out of the person's list, search and unread counts.
#[test]
fn cos_review_thread_is_one_and_hidden_from_lists_search_and_counts() {
    let s = store();
    let general = s
        .cos_thread_open(&ChatOpenThreadRequest { project_id: None }, at(0))
        .expect("general")
        .thread;
    assert!(s.cos_review_thread_get().expect("get").is_none());
    let first = s.cos_review_thread_open(at(1)).expect("open review");
    assert!(first.created);
    assert_eq!(first.thread.kind, ChatThreadKind::Review);
    assert_eq!(first.thread.title, COS_REVIEW_THREAD_TITLE);
    assert_eq!(first.thread.project_id, None);
    let again = s.cos_review_thread_open(at(2)).expect("open again");
    assert!(!again.created);
    assert_eq!(again.thread.id, first.thread.id);
    assert_eq!(
        s.cos_review_thread_get().expect("get").map(|t| t.id),
        Some(first.thread.id.clone())
    );
    // The partial UNIQUE index allows one review thread only.
    let dup = s.lock().expect("lock").execute(
        "INSERT INTO chat_threads(id,kind,title,status,created_at,updated_at) \
         VALUES('r2','review','x','open','2026-10-28T00:00:00.000Z','2026-10-28T00:00:00.000Z')",
        [],
    );
    assert!(dup.is_err(), "a second review thread is refused");
    // A completed reply in the review thread would be unread there; it is not counted anywhere
    // the person looks.
    let review = first.thread.id.clone();
    s.cos_review_input_post("cron-cos-review:job:1", "定期見直し 独自語彙", at(3))
        .expect("review input");
    s.chat_system_message_add(&review, "変化なし", &[], at(4))
        .expect("review reply");
    let shown = s
        .chat_thread_get(&review)
        .expect("get")
        .expect("review thread");
    assert_eq!(shown.unread_count, 1);
    let plain = s
        .chat_thread_list(&ChatThreadQuery::default())
        .expect("list");
    assert_eq!(
        plain
            .items
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        vec![general.id.as_str()]
    );
    let unread_total: u32 = plain.items.iter().map(|t| t.unread_count).sum();
    assert_eq!(unread_total, 0);
    for q in ["独自語彙", "定期見直し"] {
        let found = s
            .chat_thread_list(&ChatThreadQuery {
                q: Some(q.into()),
                ..ChatThreadQuery::default()
            })
            .expect("search");
        assert!(found.items.is_empty(), "{q}: {:?}", found.items);
    }
    // The dispatcher's queue claim and run control still see it.
    let all = s
        .chat_thread_list(&ChatThreadQuery {
            include_review: true,
            ..ChatThreadQuery::default()
        })
        .expect("list with review");
    assert!(all.items.iter().any(|t| t.id == review));
    assert_eq!(cos_thread_label(&shown), None);
}

/// D1: nobody posts to the review thread (403 chat_thread_read_only); only the cron's review
/// input goes in, idempotently per key, and the review run claims it as usual.
#[test]
fn cos_review_thread_refuses_every_input_but_the_review_input() {
    let s = store();
    let review = s.cos_review_thread_open(at(0)).expect("review").thread.id;
    let e = s
        .chat_message_post(&review, &req("h", "人の発言"), at(1))
        .expect_err("post");
    assert!(matches!(e, ChatError::ReadOnly(_)), "{e}");
    assert_eq!(status(e), 403);
    let e = s
        .chat_message_post_as(&review, &req("h", "人の発言"), "human:me", at(1))
        .expect_err("post as");
    assert_eq!(status(e), 403);
    let relay = ChatRelayRequest {
        client_message_id: "relay".into(),
        text: "続けて".into(),
        said_at: super::store::chat_ts(at(0)),
        task_ids: vec![],
        expires_at: None,
        discussion_mode: None,
    };
    let e = s
        .chat_relay_post(&review, &relay, "operator:claude-code", at(1))
        .expect_err("relay");
    assert_eq!(status(e), 403);
    let e = s
        .chat_mcp_instruct("c", Some(&review), None, "続けて", None, None, at(1))
        .expect_err("mcp");
    assert_eq!(status(e), 403);
    let rev = s
        .chat_thread_get(&review)
        .expect("get")
        .expect("t")
        .revision;
    let e = s
        .chat_thread_patch(
            &review,
            &ChatPatchThreadRequest {
                expected_revision: rev,
                title: Some("改名".into()),
                status: None,
            },
            at(1),
        )
        .expect_err("patch");
    assert_eq!(status(e), 403);
    let e = s
        .chat_thread_resume_queue(&review, rev, at(1))
        .expect_err("resume");
    assert_eq!(status(e), 403);
    {
        let mut conn = s.lock().expect("lock");
        let tx = conn.transaction().expect("tx");
        let e = chat_message_post_cos_tx(&tx, &review, &req("cos", "CoS の投稿"), "op-1", at(1))
            .expect_err("cos post");
        assert_eq!(status(e), 403);
    }
    // The review input key is fixed by the cron (ADR 2026-10-27-cron-cos-review D3).
    let e = s
        .cos_review_input_post("other:1", "定期見直し", at(1))
        .expect_err("key prefix");
    assert_eq!(status(e), 422);
    let first = s
        .cos_review_input_post("cron-cos-review:job:60", "定期見直し", at(2))
        .expect("input");
    assert!(first.created);
    let m = &first.response.message;
    assert_eq!(
        (m.role, m.state),
        (ChatMessageRole::User, ChatMessageState::Queued)
    );
    let replay = s
        .cos_review_input_post("cron-cos-review:job:60", "定期見直し", at(3))
        .expect("replay");
    assert!(!replay.created);
    assert_eq!(replay.response.message.id, m.id);
    let listed = s
        .chat_message_list(&review, &ChatMessageQuery::default())
        .expect("messages");
    assert_eq!(listed.items.len(), 1);
    let run = claim(&s, &review, "review-run", 4).expect("claimed");
    assert_eq!(run.input_message_id, m.id);
}

/// D4': a report is one assistant message of the general thread per review input, with its
/// provenance; a resend returns the same message, and no general CoS run starts.
#[test]
fn cos_review_report_writes_one_message_per_review_input() {
    let s = store();
    let general = s
        .cos_thread_open(&ChatOpenThreadRequest { project_id: None }, at(0))
        .expect("general")
        .thread
        .id;
    let report = |id: &str, text: &str, now: i64| {
        let mut conn = s.lock().expect("lock");
        let tx = conn.transaction().expect("tx");
        let out = cos_review_report_tx(&tx, id, text, Some("review-run"), "op-1", at(now));
        tx.commit().expect("commit");
        out
    };
    // No review thread yet: nothing to report on.
    assert_eq!(status(report("x", "報告", 1).expect_err("no review")), 422);
    let input = s
        .cos_review_input_post("cron-cos-review:job:60", "定期見直し", at(2))
        .expect("input")
        .response
        .message;
    let review = input.thread_id.clone();
    let first = report(&input.id, "案件 A の task T が 2 日止まっています。", 3).expect("report");
    assert!(first.created);
    let m = &first.message;
    assert_eq!(m.thread_id, general);
    assert_eq!(
        (m.role, m.state),
        (ChatMessageRole::Assistant, ChatMessageState::Completed)
    );
    assert_eq!(
        m.client_message_id.as_deref(),
        Some(format!("cos-review-report:{}", input.id).as_str())
    );
    assert_eq!(m.run_id, None);
    assert_eq!(
        m.provenance,
        Some(ChatProvenance {
            kind: ChatProvenanceKind::CosReviewReport,
            review_thread_id: review.clone(),
            review_message_id: input.id.clone(),
            run_id: Some("review-run".into()),
        })
    );
    // A resend (even with other text) returns the first report and writes nothing.
    let again = report(&input.id, "別の文面", 4).expect("resend");
    assert!(!again.created);
    assert_eq!(again.message.id, m.id);
    assert_eq!(again.message.text, m.text);
    let listed = s
        .chat_message_list(&general, &ChatMessageQuery::default())
        .expect("general messages");
    assert_eq!(listed.items.len(), 1);
    // The person sees it as unread; it is not a queued input, so no general run starts.
    let shown = s.chat_thread_get(&general).expect("get").expect("general");
    assert_eq!((shown.unread_count, shown.queued_count), (1, 0));
    assert!(claim(&s, &general, "general-run", 5).is_none());
    // Wrong targets and text.
    assert_eq!(
        status(report("missing", "報告", 6).expect_err("unknown")),
        422
    );
    let person = post(&s, &general, "h", "人の発言", 7);
    assert_eq!(
        status(report(&person.id, "報告", 8).expect_err("general msg")),
        422
    );
    let reply = s
        .chat_system_message_add(&review, "変化なし", &[], at(9))
        .expect("review reply");
    assert_eq!(
        status(report(&reply.id, "報告", 10).expect_err("not input")),
        422
    );
    let second = s
        .cos_review_input_post("cron-cos-review:job:120", "定期見直し", at(11))
        .expect("input 2")
        .response
        .message;
    assert_eq!(
        status(report(&second.id, "  ", 12).expect_err("blank")),
        422
    );
    let long = "あ".repeat(COS_REVIEW_REPORT_TEXT_MAX_CHARS + 1);
    assert_eq!(
        status(report(&second.id, &long, 13).expect_err("long")),
        422
    );
    let max = "あ".repeat(COS_REVIEW_REPORT_TEXT_MAX_CHARS);
    assert!(report(&second.id, &max, 14).expect("max length").created);
}

/// ADR 2026-11-06-cos-chat-launch-scaling: queued 入力・実行中 run の thread の列挙は、
/// 全体の thread・message 数に依らず部分 index だけを引く（行数を増やしても読む行が増えない）。
#[test]
fn thread_ids_with_queued_or_open_run_uses_partial_indexes_and_ignores_idle_rows() {
    let s = store();
    for i in 0..300 {
        let t = create(&s, &format!("idle-{i}"), "idle", i);
        post(&s, &t.id, "m", "hello", i);
        s.with_read_conn(|conn| {
            conn.execute(
                "UPDATE chat_messages SET state='completed' WHERE thread_id=?1",
                params![t.id],
            )?;
            Ok(())
        })
        .unwrap();
    }
    let busy = create(&s, "busy", "busy", 1000);
    post(&s, &busy.id, "q", "queued", 1000);
    let ids = s.chat_thread_ids_with_queued_or_open_run().unwrap();
    assert!(ids.contains(&busy.id));
    assert!(
        ids.len() <= 301,
        "idle thread count must not leak: {}",
        ids.len()
    );
    let plan: Vec<String> = s
        .with_read_conn(|conn| {
            let mut stmt = conn.prepare(
                "EXPLAIN QUERY PLAN SELECT thread_id FROM chat_messages WHERE state='queued' AND role IN ('user','system') \
                 UNION SELECT thread_id FROM chat_runs WHERE state IN ('running','stopping')",
            )?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(3))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .unwrap();
    let joined = plan.join("\n");
    assert!(joined.contains("idx_chat_messages_queued"), "{joined}");
    assert!(joined.contains("idx_chat_runs_open"), "{joined}");
}

/// SQLite の VM 命令数（`sqlite3_stmt_status(VM_STEP)`）。時計に依らず、読む行数に比例する決定的な尺度。
fn vm_steps(conn: &rusqlite::Connection, sql: &str) -> i64 {
    let mut stmt = conn.prepare(sql).expect("prepare");
    let mut rows = stmt.query([]).expect("query");
    while rows.next().expect("step").is_some() {}
    drop(rows);
    i64::from(stmt.get_status(rusqlite::StatementStatus::VmStep))
}

/// ADR 2026-11-06-cos-chat-launch-scaling: 行数（idle thread N・1 thread あたり message 3 件）を
/// 100 → 400 → 1600 に増やし、旧い全 thread 走査（THREAD_SELECT）の VM 命令数は行数に比例して増え、
/// 新しい列挙（部分 index）は一定のままであることを固定する。時計も負荷も使わない。
#[test]
fn queued_thread_enumeration_cost_is_flat_while_full_scan_grows_with_rows() {
    let s = store();
    let busy = create(&s, "busy", "busy", 100_000);
    post(&s, &busy.id, "q", "queued", 100_000);
    let new_sql = "SELECT thread_id FROM chat_messages WHERE state='queued' AND role IN ('user','system') \
                   UNION SELECT thread_id FROM chat_runs WHERE state IN ('running','stopping')";
    let mut made = 0;
    let mut samples: Vec<(i64, i64, i64)> = Vec::new();
    for target in [100, 400, 1600] {
        while made < target {
            let t = create(&s, &format!("idle-{made}"), "idle", made);
            for k in 0..3 {
                post(&s, &t.id, &format!("m{made}-{k}"), "hello", made);
            }
            made += 1;
        }
        s.with_read_conn(|conn| {
            conn.execute(
                "UPDATE chat_messages SET state='completed' WHERE state='queued' AND thread_id<>?1",
                params![busy.id],
            )?;
            let old = vm_steps(conn, super::store::THREAD_SELECT);
            let new = vm_steps(conn, new_sql);
            samples.push((target, old, new));
            Ok(())
        })
        .unwrap();
    }
    eprintln!("(threads, old_vm_steps, new_vm_steps) = {samples:?}");
    let (_, old_small, new_small) = samples[0];
    let (_, old_big, new_big) = samples[2];
    assert!(
        old_big >= old_small * 8,
        "full scan must grow with rows: {samples:?}"
    );
    assert!(
        new_big <= new_small + 20,
        "queued enumeration must stay flat: {samples:?}"
    );
    assert!(new_big * 20 < old_big, "{samples:?}");
}

/// ADR 2026-11-06-cos-chat-launch-scaling D3-c: 取り次ぎの候補 SQL は部分 index `idx_chat_messages_relay` を
/// 引き、escalated 項目 20 件の thread に取り次ぎでない message を 100 → 400 → 1600 件足しても VM 命令数が
/// 一定である。同じ行で index を外すと（修正前の経路）命令数は message 数に比例して増える。時計も負荷も使わない。
#[test]
fn relay_candidate_cost_is_flat_in_thread_messages_with_the_relay_index() {
    let s = store();
    let t = create(&s, "inbox", "inbox", 0);
    let judged = post(&s, &t.id, "judged", "claim", 0);
    s.with_read_conn(|conn| {
        conn.execute(
            "UPDATE chat_messages SET role='system',state='completed' WHERE id=?1",
            params![judged.id],
        )?;
        for i in 0..20 {
            conn.execute(
                "INSERT INTO cos_inbox_items(id,source_kind,source_key,source_revision,thread_id,\
                 message_id,state,policy_version,created_at,updated_at) \
                 VALUES(?1,'question',?1,'r','' || ?2,?3,'escalated','p','2000-01-01T00:00:00Z','2000-01-01T00:00:00Z')",
                params![format!("item-{i}"), t.id, judged.id],
            )?;
        }
        Ok(())
    })
    .unwrap();
    let sql = super::relay_rejudge::RELAY_CANDIDATE_SQL;
    let mut made = 0;
    let mut samples: Vec<(i64, i64, i64)> = Vec::new();
    for target in [100, 400, 1600] {
        while made < target {
            let m = post(&s, &t.id, &format!("m{made}"), "hello", made + 1);
            s.with_read_conn(|conn| {
                conn.execute(
                    "UPDATE chat_messages SET state='completed' WHERE id=?1",
                    params![m.id],
                )?;
                Ok(())
            })
            .unwrap();
            made += 1;
        }
        s.with_read_conn(|conn| {
            let plan: Vec<String> = conn
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?
                .query_map([], |r| r.get::<_, String>(3))?
                .collect::<Result<_, _>>()?;
            assert!(
                plan.join("\n").contains("idx_chat_messages_relay"),
                "{plan:?}"
            );
            let new = vm_steps(conn, sql);
            conn.execute_batch("SAVEPOINT noidx; DROP INDEX idx_chat_messages_relay;")?;
            let old = vm_steps(conn, sql);
            conn.execute_batch("ROLLBACK TO noidx; RELEASE noidx;")?;
            samples.push((target, old, new));
            Ok(())
        })
        .unwrap();
    }
    eprintln!("(messages, no_index_vm_steps, relay_index_vm_steps) = {samples:?}");
    let (_, old_small, new_small) = samples[0];
    let (_, old_big, new_big) = samples[2];
    assert!(
        old_big >= old_small * 8,
        "without the index the cost grows: {samples:?}"
    );
    assert!(
        new_big <= new_small + 20,
        "with the index the cost stays flat: {samples:?}"
    );
    assert!(new_big * 20 < old_big, "{samples:?}");
}
