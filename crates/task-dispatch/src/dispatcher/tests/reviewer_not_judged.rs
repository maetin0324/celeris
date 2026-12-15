//! ADR 2026-12-15-reviewer-not-judged-failure: reviewer が判定できずに（`reviewer infra failure ×N`）failed になった task は infra に分け
//! （D1）、受信箱の failed の件で `rereview`（worker run を起こさず判定だけやり直す）を推す。rereview の後も判定できなければ推奨を付け
//! ない（D2）。reviewer が判定した不合格の件は今までどおり work・推奨なし・選択肢も同じ。
//! 付記 A1〜A4: reviewer の供給側の上限（`requeue limit (N) reached`）で failed になった件も infra・推奨 rereview（1 回目だけ）にし、
//! 推奨が rereview の件の CoS の照合（`cos_context::with_triage_match`）は review_rework でなく task_scope の候補を出す。
//!
//! 守る不変条件: reviewer が成果物を判定していない failed は work と出ない。推す rereview は同じ worker の出力につき 1 回（CoS が推奨を
//! answer しても rereview と reviewer infra failure ×N を繰り返さない）。既存の試験（`review.rs` の
//! `reviewer_infra_failure_retry_limit_fails_reviewer_criteria`、`reviewer_resume_rejected.rs`）は上限・verdict の頭・題の拒否の本数だけを
//! 見て、分類・推奨・選択肢を見ないので検出できない。偽の adapter は実時間の sleep を使わない。
use super::reviewer_resume_rejected::failed_inbox_item;
use super::*;
use task_ops::derive::FailureClass;

/// reviewer run は判定の不合格（review.json）を書いて終わる。worker run はすぐ done。
struct JudgingFailReviewAdapter;

#[async_trait]
impl WorkerAdapter for JudgingFailReviewAdapter {
    fn id(&self) -> &str {
        "instant"
    }
    async fn run(
        &self,
        req: RunRequest,
        _run_id: &str,
        _limits: RunLimits,
        _sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        std::fs::create_dir_all(&req.artifacts_dir).unwrap();
        if req.context.review.is_some() {
            std::fs::write(
                req.artifacts_dir.join("review.json"),
                r#"{"verdicts":[{"criterion":0,"pass":false,"reason":"テストが足りない"}]}"#,
            )
            .unwrap();
        }
        Ok(done_outcome())
    }
}

/// daemon が CoS run に渡す、この受信箱の件の照合の 1 行（`cos_context::with_triage_match`。thread は無いので案件も無い）。
fn triage_line(store: &SqliteStore, item: &task_ops::human_inbox::InboxItem) -> Option<String> {
    let context_item = task_worker::protocol::CosChatInboxItem {
        item_id: "cos-item".into(),
        source_kind: item.kind.as_str().into(),
        source_key: item.id.clone(),
        summary: item.title.clone(),
        detail: item.detail.clone().unwrap_or_default(),
        thread_id: Some("no-such-thread".into()),
        ..Default::default()
    };
    crate::cos_context::with_triage_match(store, vec![context_item], OffsetDateTime::now_utc())
        .unwrap()
        .remove(0)
        .triage_match
}

fn option_keys(item: &task_ops::human_inbox::InboxItem) -> Vec<&str> {
    item.options.iter().map(|o| o.key.as_str()).collect()
}

/// worker run（reviewer でない run）の数。
fn worker_runs(events: &[(u64, Event)]) -> usize {
    events
        .iter()
        .filter(|(_, e)| matches!(e, Event::WorkerStarted { role: None, .. }))
        .count()
}

/// D1・D2: reviewer infra failure ×2（上限 2）で failed になった件は infra・選択肢の先頭に rereview・推奨 rereview。推奨どおり rereview
/// すると worker run を起こさず reviewer run だけをやり直し、また判定できなければ推奨なしで、本文の頭がそれを言う。
#[tokio::test]
async fn reviewer_not_judged_failed_item_recommends_one_rereview() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(dir.path(), Check::Reviewer, 0);
    store.insert(&task).unwrap();
    let adapter = Arc::new(AlwaysInfraFailingReviewAdapter {
        calls: AtomicUsize::new(0),
    });
    let mut d = dispatcher(store.clone(), adapter.clone(), 2);
    d.config.max_reviewer_retries = 2;
    assert!(run_until_idle(&mut d, 500).await.idle);
    let t = store.get(task.id).unwrap().unwrap();
    assert_eq!((t.status, t.attempts), (Status::Failed, 1));
    assert_eq!(adapter.calls.load(Ordering::SeqCst), 3);
    let events = store.events_for(task.id).unwrap();
    assert_eq!(
        task_ops::derive::classify_task_failure(&events).0,
        FailureClass::Infra
    );
    assert_eq!(
        task_ops::tree::child_failure(store.as_ref(), &t)
            .unwrap()
            .class,
        FailureClass::Infra,
        "木の子の作り直し（ADR-0079 D9）の入口も infra を見る"
    );
    let item = failed_inbox_item(&store, task.id);
    assert_eq!(item.title, "失敗: t（infra）");
    assert_eq!(
        option_keys(&item),
        ["rereview", "retry", "reopen", "cancel"]
    );
    assert_eq!(item.recommended.as_deref(), Some("rereview"));

    task_ops::comment::rereview(store.as_ref(), task.id, Some(Status::Failed)).unwrap();
    assert!(run_until_idle(&mut d, 500).await.idle);
    let t = store.get(task.id).unwrap().unwrap();
    assert_eq!((t.status, t.attempts), (Status::Failed, 1));
    assert_eq!(adapter.calls.load(Ordering::SeqCst), 6);
    let events = store.events_for(task.id).unwrap();
    assert_eq!(
        worker_runs(&events),
        1,
        "rereview は worker run を起こさない"
    );
    let item = failed_inbox_item(&store, task.id);
    assert_eq!(item.title, "失敗: t（infra）");
    assert_eq!(
        option_keys(&item),
        ["rereview", "retry", "reopen", "cancel"]
    );
    assert_eq!(
        item.recommended, None,
        "rereview は同じ出力につき 1 回だけ推す"
    );
    let detail = item.detail.expect("本文");
    assert!(
        detail.starts_with(
            "rereview の後も reviewer が判定できなかった（2 回続いた）。同じ原因が続いているので推奨を付けない。"
        ),
        "{detail}"
    );
}

/// 対照（受け入れ 4）: reviewer が成果物を判定して不合格にした件は、今までどおり work・推奨なし・選択肢は retry・reopen・cancel。
#[tokio::test]
async fn reviewer_not_judged_judged_rejection_keeps_work_and_no_recommendation() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(dir.path(), Check::Reviewer, 0);
    store.insert(&task).unwrap();
    let mut d = dispatcher(store.clone(), Arc::new(JudgingFailReviewAdapter), 2);
    assert!(run_until_idle(&mut d, 500).await.idle);
    let t = store.get(task.id).unwrap().unwrap();
    assert_eq!((t.status, t.attempts), (Status::Failed, 1));
    let events = store.events_for(task.id).unwrap();
    let (class, reason) = task_ops::derive::classify_task_failure(&events);
    assert_eq!(class, FailureClass::Work);
    assert!(
        reason.starts_with("reviewer(") && reason.ends_with("): テストが足りない"),
        "{reason}"
    );
    let item = failed_inbox_item(&store, task.id);
    assert_eq!(item.title, "失敗: t（work）");
    assert_eq!(option_keys(&item), ["retry", "reopen", "cancel"]);
    assert_eq!(item.recommended, None);
    assert_eq!(
        triage_line(&store, &item).as_deref(),
        Some("review_rework の候補"),
        "付記 A4（受け入れ (c)）: reviewer が判定した不合格は今までどおり差し戻しの候補"
    );
}

/// 付記 A4（受け入れ (b)）: 推奨が rereview の件（reviewer infra failure ×N。本文に `reviewer(<run>)` を含む）の照合は、review_rework
/// （basis が 422 で断る）でなく task_scope の候補。直す前は本文だけを見て review_rework の候補を出したので、この試験は落ちる。
#[tokio::test]
async fn reviewer_not_judged_rereview_item_matches_task_scope_not_review_rework() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(dir.path(), Check::Reviewer, 0);
    store.insert(&task).unwrap();
    let adapter = Arc::new(AlwaysInfraFailingReviewAdapter {
        calls: AtomicUsize::new(0),
    });
    let mut d = dispatcher(store.clone(), adapter, 2);
    d.config.max_reviewer_retries = 2;
    assert!(run_until_idle(&mut d, 500).await.idle);
    let item = failed_inbox_item(&store, task.id);
    assert_eq!(item.recommended.as_deref(), Some("rereview"));
    assert!(
        item.detail
            .as_deref()
            .is_some_and(|d| d.contains("reviewer(")),
        "{item:?}"
    );
    assert_eq!(
        triage_line(&store, &item).as_deref(),
        Some("task_scope の候補")
    );
}

/// 付記 A1・A2・A4（受け入れ (a)）: reviewer run が供給側の失敗（Throttled）で `max_requeues` を使い切って failed になった件は infra・題
/// `（infra・reviewer の供給側の上限）`・選択肢の先頭に「cooldown が明けてから判定だけやり直す」・推奨 rereview で、CoS の照合は task_scope
/// の候補。推奨どおり rereview すると worker run を起こさず reviewer run だけをやり直し、また上限に達すれば推奨なしで、本文の頭がそれを
/// 言う（照合は推奨が無いので今までどおり本文から review_rework）。直す前は分類が work・推奨なしで落ちた。
#[tokio::test]
async fn reviewer_not_judged_supply_limit_recommends_one_rereview() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(dir.path(), Check::Reviewer, 0);
    store.insert(&task).unwrap();
    let adapter = Arc::new(AlwaysThrottledAdapter {
        calls: AtomicUsize::new(0),
        review_only: true,
    });
    let mut d = dispatcher(store.clone(), adapter.clone(), 2);
    d.config.max_requeues = 2;
    assert!(run_until_idle(&mut d, 500).await.idle);
    let t = store.get(task.id).unwrap().unwrap();
    assert_eq!((t.status, t.attempts), (Status::Failed, 1));
    assert_eq!(adapter.calls.load(Ordering::SeqCst), 3);
    let events = store.events_for(task.id).unwrap();
    let (class, reason) = task_ops::derive::classify_task_failure(&events);
    assert_eq!(class, FailureClass::Infra, "{reason}");
    assert!(
        reason.starts_with("requeue limit (2) reached: reviewer("),
        "{reason}"
    );
    let item = failed_inbox_item(&store, task.id);
    assert_eq!(item.title, "失敗: t（infra・reviewer の供給側の上限）");
    assert_eq!(
        option_keys(&item),
        ["rereview", "retry", "reopen", "cancel"]
    );
    assert_eq!(
        item.options[0].label,
        "cooldown が明けてから判定だけやり直す（実装 run を起こさない）"
    );
    assert_eq!(item.recommended.as_deref(), Some("rereview"));
    let detail = item.detail.clone().expect("本文");
    assert!(
        detail.starts_with(
            "reviewer run が供給側の失敗（rate limit・枠切れ・起動の失敗）で続けて延期され、上限（max_requeues）に達して判定できなかった（成果物の不合格ではない）。rereview すると、"
        ),
        "{detail}"
    );
    assert_eq!(
        triage_line(&store, &item).as_deref(),
        Some("task_scope の候補")
    );

    task_ops::comment::rereview(store.as_ref(), task.id, Some(Status::Failed)).unwrap();
    assert!(run_until_idle(&mut d, 500).await.idle);
    let t = store.get(task.id).unwrap().unwrap();
    assert_eq!((t.status, t.attempts), (Status::Failed, 1));
    assert_eq!(adapter.calls.load(Ordering::SeqCst), 6);
    let events = store.events_for(task.id).unwrap();
    assert_eq!(
        worker_runs(&events),
        1,
        "rereview は worker run を起こさない"
    );
    let item = failed_inbox_item(&store, task.id);
    assert_eq!(item.title, "失敗: t（infra・reviewer の供給側の上限）");
    assert_eq!(
        item.recommended, None,
        "rereview は同じ出力につき 1 回だけ推す"
    );
    let detail = item.detail.clone().expect("本文");
    assert!(
        detail.starts_with(
            "rereview の後も reviewer が判定できなかった（2 回続いた）。同じ原因が続いているので推奨を付けない。\nreviewer run が供給側の失敗"
        ),
        "{detail}"
    );
    assert_eq!(
        triage_line(&store, &item).as_deref(),
        Some("review_rework の候補")
    );
}

/// ADR 2026-12-15-reviewer-not-judged-no-worker-rerun D1: `review_fail_trigger` の表。不合格がすべて reviewer の判定できなかった印で rereview できる task なら `ReviewNotJudged`、
/// reviewer の判定した不合格が混ざる・印が無い・rereview できない task（reviewer の条件が無い・execute でない）なら `ReviewFail`。
#[test]
fn reviewer_not_judged_review_fail_trigger_table() {
    use crate::review::Verdict;
    let dir = tempfile::tempdir().unwrap();
    let verdict = |idx: usize, pass: bool, reason: &str| Verdict {
        criterion_idx: idx,
        pass,
        reason: reason.to_string(),
        repair_hint: None,
    };
    let infra = "reviewer infra failure ×3: claude result: error_during_execution";
    let reviewed = new_task(dir.path(), Check::Reviewer, 2);
    let mut plan_kind = reviewed.clone();
    plan_kind.kind = TaskKind::Plan;
    let command_only = new_task(
        dir.path(),
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        2,
    );
    let cases: Vec<(&str, &Task, Vec<Verdict>, Trigger)> = vec![
        (
            "判定できなかっただけ",
            &reviewed,
            vec![verdict(0, false, infra)],
            Trigger::ReviewNotJudged,
        ),
        (
            "合格と判定できなかった印",
            &reviewed,
            vec![verdict(0, true, "ok"), verdict(1, false, infra)],
            Trigger::ReviewNotJudged,
        ),
        (
            "判定した不合格が混ざる",
            &reviewed,
            vec![
                verdict(0, false, infra),
                verdict(1, false, "テストが足りない"),
            ],
            Trigger::ReviewFail,
        ),
        (
            "判定した不合格",
            &reviewed,
            vec![verdict(0, false, "テストが足りない")],
            Trigger::ReviewFail,
        ),
        (
            "execute でない task",
            &plan_kind,
            vec![verdict(0, false, infra)],
            Trigger::ReviewFail,
        ),
        (
            "reviewer の条件が無い task",
            &command_only,
            vec![verdict(0, false, infra)],
            Trigger::ReviewFail,
        ),
    ];
    for (name, task, verdicts, want) in cases {
        assert_eq!(
            crate::review_decision::review_fail_trigger(task, &verdicts),
            want,
            "{name}"
        );
    }
}
