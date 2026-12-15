//! ADR 2026-12-15-reviewer-resume-rejected-visible: reviewer run が部署の Lead session（`node_sessions`、`kind = lead`）の resume を
//! 拒否されたら、その印を task の events に残し（D1）、その reviewer run の infra failure の延期にも付け（D2）、拒否だけが
//! `[review] max_reviewer_retries` を使い切ったら verdict と受信箱の failed の件で「resume の拒否が続いた」と分かるようにする（D3・D4）。
//!
//! 守る不変条件: resume の拒否は task の events から読める（run の dir を開かなくてよい）。延期の数え方（`REVIEWER_INFRA_FAILURE_PREFIX`）・
//! 上限・verdict の頭（`reviewer infra failure ×N`）は他の infra failure と同じ。既存の試験（`review.rs` の
//! `a_rejected_lead_session_resume_*`・`a_resume_rejection_that_still_produced_a_result_*`・`reviewer_infra_failure_retry_limit_*`）は
//! 行の retire・延期・上限だけを見て、events の印と受信箱の文面を見ないので検出できない（2026-12-15 の task 01M9TKRZ53Q5 の
//! reviewer run 12 本は failed になってから run の dir を読んで初めて resume の拒否と分かった）。
use super::*;

/// 実機の claude-code の resume の拒否（stderr `No conversation found with session ID: …`、`error_during_execution`）を模す偽の
/// adapter。reviewer run が `resume = true` で起動したら落ちる。`reject` なら落ちる前に `session_resume_failed` を報告し（sink が行を
/// retire する）、同じ部署の使用済みの行（turns 1）を作り直す（次の reviewer run も resume で起動し、拒否が続く）。`reject = false` は
/// resume の拒否を報告せずに同じ形で落ちる（process の失敗・is_error の結果など、他の reviewer infra failure）。session を新しく始めた
/// reviewer run（1 本目の review）は合格の review.json を書いて終わる。
struct LeadResumeAdapter {
    store: Arc<SqliteStore>,
    reject: bool,
    /// reviewer run ごとの `resume`（起動した順）。
    reviewer_resumes: StdMutex<Vec<bool>>,
}

impl LeadResumeAdapter {
    fn new(store: Arc<SqliteStore>, reject: bool) -> Arc<Self> {
        Arc::new(Self {
            store,
            reject,
            reviewer_resumes: StdMutex::new(Vec::new()),
        })
    }

    fn reviewer_resumes(&self) -> Vec<bool> {
        self.reviewer_resumes.lock().unwrap().clone()
    }
}

#[async_trait]
impl WorkerAdapter for LeadResumeAdapter {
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
        if req.context.review.is_none() {
            return Ok(done_outcome());
        }
        let resume = req.context.session.as_ref().is_some_and(|s| s.resume);
        self.reviewer_resumes.lock().unwrap().push(resume);
        if !resume {
            std::fs::write(
                req.artifacts_dir.join("review.json"),
                r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"ok"}]}"#,
            )
            .unwrap();
            return Ok(done_outcome());
        }
        if self.reject {
            let row = self
                .store
                .node_session_active("coding", SessionKind::Lead, None)
                .unwrap()
                .expect("resume は現役の行から起動する");
            sink.session_resume_failed(&format!(
                "No conversation found with session ID: {}\nsecond line",
                row.session_id
            ));
            let mut used = task_core::NodeSession::new(
                row.node_id,
                row.kind,
                row.project_id,
                row.adapter,
                row.account_id,
                crate::sessions::new_session_id("claude-code"),
                OffsetDateTime::now_utc(),
            );
            used.turns = 1;
            self.store.node_session_create(&used).unwrap();
        }
        Ok(RunOutcome {
            terminal: Terminal::Error {
                message: "claude result: error_during_execution".into(),
                retryable: true,
                usage: None,
            },
            exit_code: Some(1),
        })
    }
}

/// 同じ部署（coding）の 1 本目の review を通して使用済みの Lead session を作り、2 本目の task を入れて止まるまで回す。
async fn second_review_of_the_department(
    store: &Arc<SqliteStore>,
    d: &mut Dispatcher,
    dir: &std::path::Path,
) -> TaskId {
    let mut first = new_task(dir, Check::Reviewer, 0);
    first.assignee = Some("coding-poc".into());
    store.insert(&first).unwrap();
    assert!(run_until_idle(d, 200).await.idle);
    assert_eq!(store.get(first.id).unwrap().unwrap().status, Status::Done);
    let mut second = new_task(dir, Check::Reviewer, 0);
    second.assignee = Some("coding-poc".into());
    store.insert(&second).unwrap();
    assert!(run_until_idle(d, 500).await.idle);
    second.id
}

/// reviewer run の id（起動した順）。
fn reviewer_runs(events: &[(u64, Event)]) -> Vec<String> {
    events
        .iter()
        .filter_map(|(_, e)| match e {
            Event::WorkerStarted {
                run_id,
                role: Some(RunRole::Reviewer),
                ..
            } => Some(run_id.clone()),
            _ => None,
        })
        .collect()
}

fn progress_msgs(events: &[(u64, Event)]) -> Vec<String> {
    events
        .iter()
        .filter_map(|(_, e)| match e {
            Event::WorkerProgress { msg, .. } => Some(msg.clone()),
            _ => None,
        })
        .collect()
}

pub(super) fn failed_inbox_item(
    store: &SqliteStore,
    task: TaskId,
) -> task_ops::human_inbox::InboxItem {
    let dir = tempfile::tempdir().unwrap();
    let ctx = task_ops::view::ViewContext {
        workspace_roots: task_core::local_machine::WorkspaceRoots::new(
            dir.path().to_path_buf(),
            None,
        ),
        retry_backoff_base: Duration::ZERO,
        retry_backoff_max: Duration::ZERO,
        max_requeues: 5,
        clusters: Default::default(),
    };
    let now = OffsetDateTime::now_utc();
    task_ops::human_inbox::human_inbox(store, None, &ctx, now, &|_, _| Vec::new())
        .unwrap()
        .items
        .into_iter()
        .find(|i| {
            i.kind == task_ops::human_inbox::InboxKind::Failed
                && i.task.as_ref().is_some_and(|t| t.id == task)
        })
        .expect("failed の task は受信箱に件がある")
}

/// D1・D2: resume を頼んだ reviewer run が拒否されたら、その reviewer run の id を名指しする印が task の events に残り、その run の
/// infra failure の延期にも付く。拒否の後の新しい session の reviewer run には付かない。
#[tokio::test]
async fn reviewer_resume_rejected_leaves_a_mark_on_the_task_events() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    seed_conversation_org(store.as_ref());
    use_passing_stub_checker();
    let adapter = Arc::new(ResumeRejectingThenSucceedingReviewAdapter {
        review_json: r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"ok"}]}"#.into(),
        calls: AtomicUsize::new(0),
    });
    let mut d = dispatcher(store.clone(), adapter.clone(), 2);
    let task = second_review_of_the_department(&store, &mut d, dir.path()).await;
    assert_eq!(store.get(task).unwrap().unwrap().status, Status::Done);
    let events = store.events_for(task).unwrap();
    let runs = reviewer_runs(&events);
    assert_eq!(
        runs.len(),
        2,
        "拒否された run と新しい session の run: {runs:?}"
    );
    let msgs = progress_msgs(&events);
    let mark = format!("reviewer run {}: lead session resume rejected: ", runs[0]);
    let marks: Vec<&String> = msgs.iter().filter(|m| m.starts_with(&mark)).collect();
    assert_eq!(
        marks,
        vec![&format!(
            "{mark}No conversation found with session ID: 01a0d017-e32a-4cad-b10c-0cb63869ae13"
        )],
        "{msgs:#?}"
    );
    assert!(
        !msgs.iter().any(|m| m.starts_with(&format!(
            "reviewer run {}: lead session resume rejected",
            runs[1]
        ))),
        "新しい session の run には印が無い: {msgs:#?}"
    );
    let deferrals: Vec<&String> = msgs
        .iter()
        .filter(|m| m.starts_with(REVIEWER_INFRA_FAILURE_PREFIX))
        .collect();
    assert_eq!(deferrals.len(), 1, "{msgs:#?}");
    assert!(
        deferrals[0].starts_with(&format!(
            "{REVIEWER_INFRA_FAILURE_PREFIX}lead session resume rejected: reviewer({}): ",
            runs[0]
        )),
        "{deferrals:?}"
    );
}

/// D3・D4: resume の拒否が `max_reviewer_retries` を使い切った review は、数え方・上限・verdict の頭を他の infra failure と同じに保ち、
/// verdict に拒否の続いた本数を書き、受信箱の failed の件の題と本文が「resume の拒否が続いた」と言う。
#[tokio::test]
async fn reviewer_resume_rejected_streak_is_named_in_the_failed_inbox_item() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    seed_conversation_org(store.as_ref());
    use_passing_stub_checker();
    let adapter = LeadResumeAdapter::new(store.clone(), true);
    let mut d = dispatcher(store.clone(), adapter.clone(), 2);
    d.config.max_reviewer_retries = 2;
    let task = second_review_of_the_department(&store, &mut d, dir.path()).await;
    let t = store.get(task).unwrap().unwrap();
    assert_eq!((t.status, t.attempts), (Status::Failed, 1));
    assert_eq!(
        adapter.reviewer_resumes(),
        vec![false, true, true, true],
        "1 本目の review の新しい session と、上限 2 の延期 2 回 + 上限の 1 回の resume"
    );
    let events = store.events_for(task).unwrap();
    let last_transition = events
        .iter()
        .rposition(|(_, e)| matches!(e, Event::Transitioned { .. }))
        .unwrap();
    assert_eq!(
        consecutive_reviewer_infra_failures(&events[..last_transition]),
        2
    );
    assert_eq!(consecutive_reviewer_requeues(&events[..last_transition]), 0);
    let runs = reviewer_runs(&events);
    assert_eq!(runs.len(), 3);
    let msgs = progress_msgs(&events);
    for run in &runs {
        let mark =
            format!("reviewer run {run}: lead session resume rejected: No conversation found");
        assert_eq!(
            msgs.iter().filter(|m| m.starts_with(&mark)).count(),
            1,
            "{msgs:#?}"
        );
    }
    let reason = events
        .iter()
        .find_map(|(_, e)| match e {
            Event::ReviewVerdict {
                pass: false,
                reason,
                ..
            } => Some(reason.clone()),
            _ => None,
        })
        .expect("上限の verdict");
    assert!(
        reason.starts_with(&format!(
            "reviewer infra failure ×2: lead session resume rejected ×3: reviewer({}): ",
            runs[2]
        )),
        "{reason}"
    );
    let item = failed_inbox_item(&store, task);
    // ADR 2026-12-15-reviewer-not-judged-failure D1・D2: reviewer が判定できなかった失敗は infra で、rereview を推す（本数は D4 のまま）。
    assert_eq!(
        item.title,
        "失敗: t（infra・reviewer の resume の拒否が 3 回続いた）"
    );
    assert_eq!(item.recommended.as_deref(), Some("rereview"));
    let detail = item.detail.expect("本文");
    assert!(
        detail.starts_with(
            "reviewer run が 3 本続けて部署の Lead session の resume を拒否され、判定できなかった（成果物の不合格ではない）。"
        ),
        "{detail}"
    );
    assert!(detail.contains(&reason), "{detail}");
}

/// D3・D4 の対照: resume の拒否ではない reviewer infra failure（同じ形で落ちるが `session_resume_failed` を報告しない）は、印も
/// 拒否の本数も付かず、verdict と受信箱の件の題は拒否の本数の無い形のまま（分類は ADR 2026-12-15-reviewer-not-judged-failure で infra）。
#[tokio::test]
async fn reviewer_resume_rejected_other_infra_failures_keep_the_plain_form() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    seed_conversation_org(store.as_ref());
    use_passing_stub_checker();
    let adapter = LeadResumeAdapter::new(store.clone(), false);
    let mut d = dispatcher(store.clone(), adapter.clone(), 2);
    d.config.max_reviewer_retries = 2;
    let task = second_review_of_the_department(&store, &mut d, dir.path()).await;
    let t = store.get(task).unwrap().unwrap();
    assert_eq!((t.status, t.attempts), (Status::Failed, 1));
    assert_eq!(adapter.reviewer_resumes(), vec![false, true, true, true]);
    let events = store.events_for(task).unwrap();
    let last_transition = events
        .iter()
        .rposition(|(_, e)| matches!(e, Event::Transitioned { .. }))
        .unwrap();
    assert_eq!(
        consecutive_reviewer_infra_failures(&events[..last_transition]),
        2
    );
    let msgs = progress_msgs(&events);
    assert!(
        !msgs.iter().any(|m| m.contains("resume rejected")),
        "{msgs:#?}"
    );
    let runs = reviewer_runs(&events);
    let reason = events
        .iter()
        .find_map(|(_, e)| match e {
            Event::ReviewVerdict {
                pass: false,
                reason,
                ..
            } => Some(reason.clone()),
            _ => None,
        })
        .expect("上限の verdict");
    assert_eq!(
        reason,
        format!(
            "reviewer infra failure ×2: reviewer({}): reviewer run failed: claude result: error_during_execution",
            runs[2]
        )
    );
    let item = failed_inbox_item(&store, task);
    // ADR 2026-12-15-reviewer-not-judged-failure D3: 拒否でない reviewer infra failure も infra・推奨 rereview（拒否の本数は書かない）。
    assert_eq!(item.title, "失敗: t（infra）");
    assert_eq!(item.recommended.as_deref(), Some("rereview"));
    let detail = item.detail.expect("本文");
    assert!(!detail.contains("resume"), "{detail}");
}
