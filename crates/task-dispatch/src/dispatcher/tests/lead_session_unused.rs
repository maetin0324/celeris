//! ADR 2026-12-15-node-session-open-at-launch: 部署の Lead の継続セッション（`node_sessions`、`kind = lead`）の行は、reviewer の
//! process を実際に起こすときに書く。reviewer を選んだ（`pick_reviewer`）後に review を見送っても（target 同期の読みが未完・
//! 決定的な条件の不合格で reviewer を起こさない）、行は残らず、次の reviewer run は新しい session（`resume = false`）か、
//! 前の run が実際に使った session の resume で起動する。
//!
//! 守る不変条件: reviewer run が `resume = true` で頼む session は、前の run が実際に起動した session だけ。既存の Lead
//! セッションの試験（`review.rs` の `department_reviewer_runs_*`・`a_rejected_lead_session_resume_*`）は見送りを挟まず、
//! pick の直後に必ず reviewer を起こすので、作っただけで使わない行を検出できない（2026-12-14 の本番の reviewer
//! run 12 本が `No conversation found with session ID` で起動直後に落ちた件）。
use super::target_sync::{commit_file, reviewing_task};
use super::*;
use std::collections::HashSet;

/// 実機の Claude Code CLI と同じく、自分が起動した会話（`--session-id`）だけを resume できる偽の `claude-code`。
/// 知らない id の resume は `session_resume_failed` を報告して `error_during_execution` 相当で落ちる。reviewer run
/// （`context.review` がある run）が受け取った session を順に残す。
struct ConversationLedgerAdapter {
    started: StdMutex<HashSet<String>>,
    reviewer_sessions: StdMutex<Vec<(String, bool)>>,
}

impl ConversationLedgerAdapter {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            started: StdMutex::new(HashSet::new()),
            reviewer_sessions: StdMutex::new(Vec::new()),
        })
    }

    fn reviewer_sessions(&self) -> Vec<(String, bool)> {
        self.reviewer_sessions.lock().unwrap().clone()
    }
}

#[async_trait]
impl WorkerAdapter for ConversationLedgerAdapter {
    fn id(&self) -> &str {
        "claude-code"
    }

    async fn run(
        &self,
        req: RunRequest,
        _run_id: &str,
        _limits: RunLimits,
        sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        std::fs::create_dir_all(&req.artifacts_dir).unwrap();
        if let Some(s) = &req.context.session {
            if req.context.review.is_some() {
                self.reviewer_sessions
                    .lock()
                    .unwrap()
                    .push((s.session_id.clone(), s.resume));
            }
            let known = self.started.lock().unwrap().contains(&s.session_id);
            if s.resume && !known {
                let message = format!("No conversation found with session ID: {}", s.session_id);
                sink.session_resume_failed(&message);
                return Ok(RunOutcome {
                    terminal: Terminal::Error {
                        message: "claude result: error_during_execution".into(),
                        retryable: true,
                        usage: None,
                    },
                    exit_code: Some(1),
                });
            }
            self.started.lock().unwrap().insert(s.session_id.clone());
        }
        if req.context.review.is_some() {
            std::fs::write(
                req.artifacts_dir.join("review.json"),
                r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"ok"}],"health":{"findings":[]}}"#,
            )
            .unwrap();
        }
        Ok(RunOutcome {
            terminal: Terminal::Done {
                summary: "ok".into(),
                evidence: vec![],
                usage: None,
            },
            exit_code: Some(0),
        })
    }
}

fn lead_session(store: &SqliteStore) -> Option<task_core::NodeSession> {
    store
        .node_session_active("coding", SessionKind::Lead, None)
        .unwrap()
}

fn reviewer_criterion() -> Criterion {
    Criterion {
        text: "reviewer".into(),
        check: Check::Reviewer,
    }
}

/// target 同期の読みが未完で review を見送った（ADR 2026-12-13-tick-git-nfs-stall §18）次の tick の reviewer run は、
/// 見送った pick の session を resume せず、新しい session で起動して判定まで進む。
#[tokio::test]
async fn lead_session_unused_review_sync_deferral_does_not_resume_an_unused_session() {
    let repo = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    seed_conversation_org(store.as_ref());
    init_test_repo(repo.path());
    let mut task = reviewing_task(repo.path(), &store);
    task.acceptance = vec![reviewer_criterion()];
    task.assignee = Some("coding-poc".into());
    store.insert(&task).unwrap();
    use_passing_stub_checker();
    let adapter = ConversationLedgerAdapter::new();
    let mut d = worktree_dispatcher(store.clone(), adapter.clone(), ws.path(), None);
    let wt = d.local_worktree_for(&task).unwrap();
    wt.ensure_blocking().unwrap();
    commit_file(&wt.dir, "task.txt", "task\n");
    d.test_hooks.git_off_tick = true;

    // 1 回目の入口: reviewer を選んだ後、target 同期を tick の外で始めて見送る。
    tick_after_repo_facts(&mut d).unwrap();
    assert!(
        adapter.reviewer_sessions().is_empty(),
        "見送った回は reviewer を起こさない"
    );
    assert_eq!(
        store.get(task.id).unwrap().unwrap().status,
        Status::Reviewing
    );
    let after_deferral = lead_session(&store);
    d.coord.review_sync_runs().join(task.id);

    // 2 回目以降の入口: 同期の読みで reviewer を起こす。
    assert!(run_until_idle(&mut d, 200).await.idle);
    let seen = adapter.reviewer_sessions();
    let (first_id, first_resume) = seen.first().cloned().expect("reviewer run が起動する");
    assert!(
        !first_resume,
        "見送りを挟んだ次の reviewer run は、見送った pick の session（{first_id}）を resume=true で起動しない: {seen:?}"
    );
    assert_eq!(seen.len(), 1, "resume の失敗によるやり直しが無い: {seen:?}");
    let events = store.events_for(task.id).unwrap();
    assert_eq!(
        store.get(task.id).unwrap().unwrap().status,
        Status::Done,
        "{events:#?}"
    );
    assert_eq!(
        after_deferral, None,
        "見送った pick は node_sessions に行を残さない"
    );
    let active = lead_session(&store).expect("起動した reviewer run の session が現役になる");
    assert_eq!(active.session_id, first_id);
    assert_eq!(active.turns, 1, "判定を書いた run が 1 回使った");
}

/// 決定的な条件の不合格で reviewer を起こさなかった review（ADR-0007 D5 2.）も行を残さず、同じ部署の次の review の
/// reviewer run は新しい session で起動する。
#[tokio::test]
async fn lead_session_unused_failed_deterministic_check_leaves_no_session_for_the_next_review() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    seed_conversation_org(store.as_ref());
    use_passing_stub_checker();
    let adapter = ConversationLedgerAdapter::new();
    let mut d = dispatcher(store.clone(), adapter.clone(), 2);

    let mut failing = new_task(
        dir.path(),
        Check::Command {
            cmd: "false".into(),
            expect_exit: 0,
        },
        0,
    );
    failing.acceptance.push(reviewer_criterion());
    failing.assignee = Some("coding-poc".into());
    store.insert(&failing).unwrap();
    assert!(run_until_idle(&mut d, 200).await.idle);
    assert_eq!(
        store.get(failing.id).unwrap().unwrap().status,
        Status::Failed
    );
    assert!(
        adapter.reviewer_sessions().is_empty(),
        "決定的な条件が落ちた review は reviewer を起こさない"
    );
    let after_failed_review = lead_session(&store);

    let mut next = new_task(dir.path(), Check::Reviewer, 0);
    next.assignee = Some("coding-poc".into());
    store.insert(&next).unwrap();
    assert!(run_until_idle(&mut d, 200).await.idle);
    let seen = adapter.reviewer_sessions();
    let (first_id, first_resume) = seen.first().cloned().expect("reviewer run が起動する");
    assert!(
        !first_resume,
        "前の review が起こさなかった reviewer の session（{first_id}）を resume=true で起動しない: {seen:?}"
    );
    assert_eq!(seen.len(), 1, "resume の失敗によるやり直しが無い: {seen:?}");
    assert_eq!(store.get(next.id).unwrap().unwrap().status, Status::Done);
    assert_eq!(
        after_failed_review, None,
        "reviewer を起こさなかった review は node_sessions に行を残さない"
    );
}

/// ADR 2026-12-15-node-session-open-at-launch D2: 旧い版が見送った pick で作り、run を 1 回も終えていない現役の行（本番に残る
/// `turns = 0` の行）は resume せず、新しい session を決める。行の置き換えは run の起動時（`SessionOpen::apply`）。
#[tokio::test]
async fn lead_session_unused_a_leftover_row_without_turns_is_not_resumed() {
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let d = dispatcher(store.clone(), ConversationLedgerAdapter::new(), 1);
    let now = OffsetDateTime::now_utc();
    let account = Some("default".to_string());
    let leftover = task_core::NodeSession::new(
        "coding",
        SessionKind::Lead,
        None,
        "claude-code",
        account.clone(),
        crate::sessions::new_session_id("claude-code"),
        now,
    );
    store.node_session_create(&leftover).unwrap();
    let resolve = || {
        d.resolve_node_session(
            "coding",
            SessionKind::Lead,
            None,
            "claude-code",
            account.as_deref(),
            now,
        )
        .unwrap()
    };

    let choice = resolve();
    let handle = choice.handle.clone().unwrap();
    assert!(!handle.resume, "turns = 0 の行は resume しない");
    assert_ne!(handle.session_id, leftover.session_id);
    assert_eq!(
        lead_session(&store).map(|s| s.session_id),
        Some(leftover.session_id.clone()),
        "決めた時点では行を書かない"
    );
    choice.open.expect("新規の決定は行を伴う").apply().unwrap();
    let active = lead_session(&store).unwrap();
    assert_eq!(active.session_id, handle.session_id);
    assert_eq!(active.turns, 0);

    // run を 1 回終えた（`node_session_touch`）行は resume する。
    store
        .node_session_touch("coding", SessionKind::Lead, None, 10, now)
        .unwrap();
    let resumed = resolve();
    let handle_after = resumed.handle.unwrap();
    assert!(handle_after.resume);
    assert_eq!(handle_after.session_id, handle.session_id);
    assert!(resumed.open.is_none(), "resume は行を書かない");
}
