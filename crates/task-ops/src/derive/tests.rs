use super::*;

/// ADR-0014 D1: Reviewer run の `WorkerStarted` / `WorkerFinished` は、ワーカー run を前提にする派生値から除く。
#[test]
fn last_run_id_and_latest_question_ignore_reviewer_runs() {
    let started = |run_id: &str, role| Event::WorkerStarted {
        run_id: run_id.into(),
        adapter: "fake".into(),
        model: "m".into(),
        provider: None,
        account: None,
        role,
        task_role: None,
    };
    let finished = |run_id: &str, outcome: &str, role| Event::WorkerFinished {
        run_id: run_id.into(),
        outcome: outcome.into(),
        usage: None,
        role,
        metrics: None,
        end: None,
    };
    let events: Vec<(u64, Event)> = vec![
        started("run-1", None),
        finished("run-1", "question: which version?", None),
        started("rev-1", Some(RunRole::Reviewer)),
        finished(
            "rev-1",
            "question: reviewer asked instead of judging",
            Some(RunRole::Reviewer),
        ),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, e)| (i as u64, e))
    .collect();
    assert_eq!(last_run_id(&events).as_deref(), Some("run-1"));
    assert_eq!(latest_question(&events), "which version?");
}

fn verdict(run_id: &str, criterion_idx: usize, pass: bool, reason: &str) -> Event {
    Event::ReviewVerdict {
        run_id: run_id.to_string(),
        criterion_idx,
        pass,
        reason: reason.to_string(),
    }
}

#[test]
fn prior_review_from_events_uses_only_the_last_run_and_sorts_by_criterion() {
    let events: Vec<(u64, Event)> = vec![
        (0, verdict("run-1", 1, true, "old")),
        (1, verdict("run-1", 0, false, "old-0")),
        (2, verdict("run-2", 1, true, "new-1")),
        (3, verdict("run-2", 0, false, "new-0")),
    ];
    let prior = prior_review_from_events(&events);
    assert_eq!(prior.len(), 2);
    assert_eq!(prior[0].criterion, 0);
    assert_eq!(prior[0].reason, "new-0");
    assert!(!prior[0].pass);
    assert_eq!(prior[1].criterion, 1);
    assert_eq!(prior[1].reason, "new-1");
}

#[test]
fn prior_review_from_events_empty_when_no_verdicts() {
    assert!(prior_review_from_events(&[]).is_empty());
}

/// `ReviewTargetAdvanced`（対象が進んで適用しなかった判定）。`discarded` は条件 1 の `(合否, 理由)`。
fn discarded(review_run: &str, findings: &[(bool, &str)]) -> Event {
    Event::ReviewTargetAdvanced {
        review_run: review_run.into(),
        repo_id: task_core::RepoId::new(),
        reviewed_sha: "c".repeat(40),
        target_sha: "t".repeat(40),
        attempt: 1,
        discarded: findings
            .iter()
            .map(|(pass, reason)| DiscardedVerdict {
                criterion_idx: 1,
                pass: *pass,
                reason: (*reason).into(),
            })
            .collect(),
    }
}

fn numbered(events: Vec<Event>) -> Vec<(u64, Event)> {
    events
        .into_iter()
        .enumerate()
        .map(|(i, e)| (i as u64, e))
        .collect()
}

/// 不変条件（ADR 2026-12-15-stale-review-findings-carried D2）: 手直しの worker の `prior_review` は、最後に適用した
/// review の判定（従来どおり criterion の順）の後ろに、その review の前と後に対象が進んで適用しなかった判定の指摘を
/// 印付きで持つ。1 つ前の適用した review より前の指摘は、その review と worker に渡り済みなので持たない。
/// 既存の試験で検出できない理由: 既存の試験は `ReviewVerdict` だけの列で、`ReviewTargetAdvanced` を見ない。
#[test]
fn prior_review_from_events_appends_findings_of_discarded_verdicts() {
    let events = numbered(vec![
        discarded("rev-0", &[(false, "older finding")]),
        verdict("rev-1", 1, false, "applied 1"),
        discarded(
            "rev-2",
            &[
                (false, "first finding"),
                (true, "health:x (advisory): note"),
            ],
        ),
        verdict("rev-3", 1, false, "applied 3"),
        verdict("rev-3", 0, true, "applied 3-0"),
        discarded("rev-4", &[(false, "after the last review")]),
    ]);
    let prior = prior_review_from_events(&events);
    let reasons: Vec<&str> = prior.iter().map(|p| p.reason.as_str()).collect();
    assert_eq!(reasons[..2], ["applied 3-0", "applied 3"]);
    assert_eq!(prior.len(), 5, "{reasons:?}");
    for (note, (pass, tail)) in prior[2..].iter().zip([
        (false, "] first finding"),
        (true, "] health:x (advisory): note"),
        (false, "] after the last review"),
    ]) {
        assert_eq!((note.criterion, note.pass), (1, pass));
        assert!(
            note.reason.starts_with(DISCARDED_REVIEW_NOTE_PREFIX),
            "{}",
            note.reason
        );
        assert!(note.reason.ends_with(tail), "{}", note.reason);
        assert!(note.reason.contains(&"c".repeat(12)), "{}", note.reason);
    }
    assert!(!reasons.iter().any(|r| r.contains("older finding")));
}

/// 不変条件（同 D3）: 次の reviewer の入力は、最後に適用した review の後に適用しなかった判定の指摘だけ（stale が続けば
/// 全部）。適用した review があれば空に戻る。
#[test]
fn stale_review_findings_are_those_after_the_last_applied_review() {
    let events = numbered(vec![
        discarded("rev-0", &[(false, "older finding")]),
        verdict("rev-1", 1, false, "applied 1"),
        discarded("rev-2", &[(false, "first finding")]),
        discarded("rev-3", &[]),
        discarded("rev-4", &[(false, "second finding")]),
    ]);
    let findings = stale_review_findings(&events);
    assert_eq!(findings.len(), 2, "{findings:?}");
    assert!(findings[0].reason.ends_with("] first finding"));
    assert!(findings[1].reason.ends_with("] second finding"));
    let mut applied = events.clone();
    applied.push((5, verdict("rev-5", 1, true, "applied 5")));
    assert!(stale_review_findings(&applied).is_empty());
}

#[test]
fn answers_from_events_collects_in_order() {
    let events: Vec<(u64, Event)> = vec![
        (
            0,
            Event::Answered {
                by: None,
                question: "q1".into(),
                answer: "a1".into(),
            },
        ),
        (1, Event::worker_progress("r", "noise")),
        (
            2,
            Event::Answered {
                by: None,
                question: "q2".into(),
                answer: "a2".into(),
            },
        ),
    ];
    let answers = answers_from_events(&events);
    assert_eq!(
        answers,
        vec![
            AnswerNote {
                question: "q1".into(),
                answer: "a1".into()
            },
            AnswerNote {
                question: "q2".into(),
                answer: "a2".into()
            },
        ]
    );
}

fn transitioned(reason: &str) -> Event {
    Event::Transitioned {
        from: task_core::Status::Running,
        to: task_core::Status::Ready,
        reason: reason.to_string(),
    }
}

#[test]
fn consecutive_requeues_counts_trailing_requeues_and_skips_dispatch() {
    let events: Vec<(u64, Event)> = vec![
        (0, transitioned("worker_error")),
        (1, transitioned("dispatch")),
        (2, transitioned("requeue")),
        (3, transitioned("dispatch")),
        (4, transitioned("requeue")),
    ];
    assert_eq!(consecutive_requeues(&events), 2);
}

#[test]
fn consecutive_requeues_stops_at_non_requeue_non_dispatch_reason() {
    let events: Vec<(u64, Event)> = vec![(0, transitioned("requeue")), (1, transitioned("accept"))];
    // 新しい順に見るので末尾の "accept" で即座に止まり、0を返す。
    assert_eq!(consecutive_requeues(&events), 0);
}

#[test]
fn consecutive_requeues_is_zero_with_no_events() {
    assert_eq!(consecutive_requeues(&[]), 0);
}

#[test]
fn consecutive_reviewer_requeues_counts_since_last_transitioned() {
    let events: Vec<(u64, Event)> = vec![
        (0, transitioned("worker_done")),
        (
            1,
            Event::worker_progress("r", format!("{REVIEWER_REQUEUED_PREFIX}throttled")),
        ),
        (
            2,
            Event::worker_progress("r", format!("{REVIEWER_REQUEUED_PREFIX}auth failed")),
        ),
    ];
    assert_eq!(consecutive_reviewer_requeues(&events), 2);
}

#[test]
fn consecutive_reviewer_requeues_ignores_unrelated_progress() {
    let events: Vec<(u64, Event)> = vec![
        (0, transitioned("worker_done")),
        (1, Event::worker_progress("r", "unrelated")),
    ];
    assert_eq!(consecutive_reviewer_requeues(&events), 0);
}

fn worker_finished(outcome: &str) -> Event {
    Event::WorkerFinished {
        run_id: "run-1".into(),
        outcome: outcome.into(),
        usage: None,
        role: None,
        metrics: None,
        end: None,
    }
}

#[test]
fn consecutive_infra_requeues_counts_since_last_non_requeue_transition() {
    let events: Vec<(u64, Event)> = vec![
        (0, transitioned("worker_error")),
        (1, transitioned("dispatch")),
        (2, transitioned("infra_requeue")),
        (3, transitioned("dispatch")),
        (4, transitioned("infra_requeue")),
    ];
    assert_eq!(consecutive_infra_requeues(&events), 2);
    // 供給側失敗の `requeue` は別カウンタ（混ざらない）。
    let mixed: Vec<(u64, Event)> = vec![
        (0, transitioned("infra_requeue")),
        (1, transitioned("requeue")),
    ];
    assert_eq!(consecutive_infra_requeues(&mixed), 0);
    assert_eq!(consecutive_requeues(&mixed), 1);
}

#[test]
fn infra_backoff_delay_escalates_then_caps() {
    assert_eq!(infra_backoff_delay(0), Duration::ZERO);
    assert_eq!(infra_backoff_delay(1), Duration::from_secs(30));
    assert_eq!(infra_backoff_delay(2), Duration::from_secs(120));
    assert_eq!(infra_backoff_delay(3), Duration::from_secs(300));
    assert_eq!(infra_backoff_delay(10), Duration::from_secs(300));
}

#[test]
fn classify_task_failure_marks_infra_exhaustion_as_infra() {
    let events: Vec<(u64, Event)> = vec![
        (
            0,
            worker_finished("infra_requeue: lease expired (run_id=run-1)"),
        ),
        (1, transitioned("infra_requeue")),
        (
            2,
            worker_finished("infra failure ×5: adapter: session resume rejected"),
        ),
        (
            3,
            Event::Transitioned {
                from: task_core::Status::Running,
                to: task_core::Status::Failed,
                reason: "worker_error".into(),
            },
        ),
    ];
    let (class, reason) = classify_task_failure(&events);
    assert_eq!(class, FailureClass::Infra);
    assert_eq!(reason, "infra failure ×5: adapter: session resume rejected");
}

/// ADR-0070 D1 追記（Phase 116。本番: 2026-09-24 09:21Z、`/home` が満杯で run が 2 回失敗）:
/// ディスク不足のエラーは（work 経路で拾われても）`infra` に強制され、「ディスク不足」の文言が
/// 理由の先頭に付く。
#[test]
fn classify_task_failure_forces_disk_full_errors_to_infra() {
    let events: Vec<(u64, Event)> = vec![(
        0,
        worker_finished(
            "error(retryable=false): adapter: io error: No space left on device (os error 28)",
        ),
    )];
    let (class, reason) = classify_task_failure(&events);
    assert_eq!(class, FailureClass::Infra);
    assert!(reason.starts_with("ディスク不足: "), "{reason}");
    assert!(reason.contains("No space left on device"), "{reason}");
}

#[test]
fn classify_task_failure_marks_requeue_limit_reached_as_infra() {
    let events: Vec<(u64, Event)> = vec![(
        0,
        worker_finished("error(retryable=true): requeue limit (3) reached: adapter: 429"),
    )];
    let (class, _) = classify_task_failure(&events);
    assert_eq!(class, FailureClass::Infra);
}

#[test]
fn classify_task_failure_marks_review_fail_and_worker_error_as_work() {
    let review_fail: Vec<(u64, Event)> = vec![
        (
            0,
            Event::ReviewVerdict {
                run_id: "rev-1".into(),
                criterion_idx: 0,
                pass: false,
                reason: "テストが落ちている\n詳細は省略".into(),
            },
        ),
        (
            1,
            Event::Transitioned {
                from: task_core::Status::Reviewing,
                to: task_core::Status::Failed,
                reason: "review_fail".into(),
            },
        ),
    ];
    let (class, reason) = classify_task_failure(&review_fail);
    assert_eq!(class, FailureClass::Work);
    assert_eq!(reason, "テストが落ちている");

    let worker_error: Vec<(u64, Event)> = vec![(
        0,
        worker_finished("error(retryable=false): max_turns exceeded"),
    )];
    let (class, reason) = classify_task_failure(&worker_error);
    assert_eq!(class, FailureClass::Work);
    assert_eq!(reason, "error(retryable=false): max_turns exceeded");
}

/// ADR 2026-12-15-reviewer-not-judged-failure D1: reviewer が判定できずに `[review] max_reviewer_retries` を使い切った review（最後の
/// review の不合格の verdict がすべて `reviewer infra failure ×`）の failed は infra。reviewer が判定した不合格・command check の不合格と
/// 混ざれば今までどおり work。既存の `classify_task_failure_marks_review_fail_and_worker_error_as_work` は reviewer が判定した不合格しか
/// 見ないので、reviewer infra failure ×N の分類を検出できない。
#[test]
fn classify_task_failure_marks_a_review_the_reviewer_could_not_judge_as_infra() {
    let limit = reviewer_infra_limit_message(
        &[],
        3,
        "reviewer(rev-4): reviewer run failed: claude result: error_during_execution",
    );
    // `apply_transition_with_events` は遷移の後に同じ transaction で verdict を書く。
    let review = |verdicts: Vec<Event>| -> Vec<(u64, Event)> {
        let review_fail = Event::Transitioned {
            from: task_core::Status::Reviewing,
            to: task_core::Status::Failed,
            reason: "review_fail".into(),
        };
        [transitioned("finish"), review_fail]
            .into_iter()
            .chain(verdicts)
            .enumerate()
            .map(|(i, e)| (i as u64, e))
            .collect()
    };
    let (class, reason) = classify_task_failure(&review(vec![
        verdict("run-1", 0, true, "`true` exit 0"),
        verdict("run-1", 1, false, &limit),
    ]));
    assert_eq!(
        (class, reason.as_str()),
        (FailureClass::Infra, limit.as_str())
    );
    let (class, _) = classify_task_failure(&review(vec![
        verdict("run-1", 0, false, "`cargo test` exit 101"),
        verdict("run-1", 1, false, &limit),
    ]));
    assert_eq!(class, FailureClass::Work, "決定的な不合格と混ざれば work");
    let (class, _) = classify_task_failure(&review(vec![verdict(
        "run-1",
        1,
        false,
        "reviewer(rev-1): テストが足りない",
    )]));
    assert_eq!(
        class,
        FailureClass::Work,
        "reviewer が判定した不合格は work"
    );
}

/// ADR 2026-12-15-reviewer-not-judged-failure D1・D2: 判定できなかった review は `rereview` でつながる間だけ数え、reviewer が判定した
/// review・`rereview` 以外で始まった review（worker の新しい出力）で止まる。受信箱はこの数が 1 のときだけ rereview を推す。
#[test]
fn reviewer_not_judged_reviews_counts_rereviews_of_the_same_output() {
    let limit = reviewer_infra_limit_message(&[], 2, "reviewer(rev): reviewer run failed: x");
    let to = |from, to, reason: &str| Event::Transitioned {
        from,
        to,
        reason: reason.into(),
    };
    use task_core::Status::{Failed, Ready, Reviewing, Running};
    let mut events: Vec<(u64, Event)> = Vec::new();
    let push = |events: &mut Vec<(u64, Event)>, e: Event| events.push((events.len() as u64, e));
    push(&mut events, to(Running, Reviewing, "worker_done"));
    push(&mut events, to(Reviewing, Ready, "review_fail"));
    push(
        &mut events,
        verdict("run-1", 0, false, "reviewer(rev-1): 足りない"),
    );
    assert_eq!(reviewer_not_judged_reviews(&events), 0, "判定した review");
    push(&mut events, to(Ready, Running, "dispatch"));
    push(&mut events, to(Running, Reviewing, "worker_done"));
    push(&mut events, to(Reviewing, Failed, "review_fail"));
    push(&mut events, verdict("run-2", 0, false, &limit));
    assert_eq!(reviewer_not_judged_reviews(&events), 1);
    push(&mut events, to(Failed, Reviewing, "rereview"));
    assert_eq!(reviewer_not_judged_reviews(&events), 0, "review の途中");
    push(&mut events, to(Reviewing, Failed, "review_fail"));
    push(&mut events, verdict("run-2", 0, false, &limit));
    assert_eq!(reviewer_not_judged_reviews(&events), 2);
    push(&mut events, to(Failed, Reviewing, "rereview"));
    push(&mut events, to(Reviewing, Failed, "review_fail"));
    push(
        &mut events,
        verdict("run-2", 0, false, "reviewer(rev-9): 直っていない"),
    );
    assert_eq!(reviewer_not_judged_reviews(&events), 0, "最後は判定した");
    push(&mut events, to(Failed, Reviewing, "rereview"));
    push(&mut events, to(Reviewing, Failed, "review_fail"));
    push(&mut events, verdict("run-2", 0, false, &limit));
    assert_eq!(
        reviewer_not_judged_reviews(&events),
        1,
        "前の review は判定したので数え直す"
    );
}

/// ADR 2026-12-15-reviewer-not-judged-failure 付記 A1: reviewer の供給側の上限（`review_decision::reviewer_failure` の verdict
/// `requeue limit (N) reached: …`）だけで不合格になった review は、reviewer が判定していないので infra（理由は verdict の 1 行目）。
/// 決定的な不合格と混ざれば work、reviewer が判定した不合格は work のまま。直す前は 1 つ目の確かめで落ちた（`Work`）。
#[test]
fn classify_task_failure_marks_a_review_the_reviewer_supply_limit_stopped_as_infra() {
    let limit = "requeue limit (3) reached: reviewer(rev-4): provider throttled (retry after 60s)";
    let review = |verdicts: Vec<Event>| -> Vec<(u64, Event)> {
        let review_fail = Event::Transitioned {
            from: task_core::Status::Reviewing,
            to: task_core::Status::Failed,
            reason: "review_fail".into(),
        };
        [transitioned("finish"), review_fail]
            .into_iter()
            .chain(verdicts)
            .enumerate()
            .map(|(i, e)| (i as u64, e))
            .collect()
    };
    let (class, reason) = classify_task_failure(&review(vec![
        verdict("run-1", 0, true, "`true` exit 0"),
        verdict("run-1", 1, false, limit),
    ]));
    assert_eq!((class, reason.as_str()), (FailureClass::Infra, limit));
    let (class, _) = classify_task_failure(&review(vec![
        verdict("run-1", 0, false, "`cargo test` exit 101"),
        verdict("run-1", 1, false, limit),
    ]));
    assert_eq!(class, FailureClass::Work, "決定的な不合格と混ざれば work");
    let (class, _) = classify_task_failure(&review(vec![verdict(
        "run-1",
        1,
        false,
        "reviewer(rev-1): テストが足りない",
    )]));
    assert_eq!(
        class,
        FailureClass::Work,
        "reviewer が判定した不合格は work"
    );
}

/// 付記 A1: 最後の review が供給側の上限なら、`rereview` でつながる未判定の review（供給側の上限か reviewer infra failure ×N）を数える。
/// 最後が reviewer infra failure ×N なら 0（D1 の数が受け持つ。D1 の数は供給側の上限の review で止まる）。受信箱はこの数が 1 のときだけ
/// rereview を推す（付記 A2）ので、2 種類の未判定が交互に続いても推すのは 1 回で止まる。
#[test]
fn reviewer_supply_limited_reviews_counts_unjudged_rereviews() {
    let supply = "requeue limit (2) reached: reviewer(rev): provider throttled (retry after 60s)";
    let infra = reviewer_infra_limit_message(&[], 2, "reviewer(rev): reviewer run failed: x");
    let to = |from, to, reason: &str| Event::Transitioned {
        from,
        to,
        reason: reason.into(),
    };
    use task_core::Status::{Failed, Reviewing, Running};
    let mut events: Vec<(u64, Event)> = Vec::new();
    let push = |events: &mut Vec<(u64, Event)>, e: Event| events.push((events.len() as u64, e));
    push(&mut events, to(Running, Reviewing, "worker_done"));
    push(&mut events, to(Reviewing, Failed, "review_fail"));
    push(&mut events, verdict("run-1", 0, false, supply));
    assert_eq!(reviewer_supply_limited_reviews(&events), 1);
    assert_eq!(reviewer_not_judged_reviews(&events), 0, "D1 は数えない");
    push(&mut events, to(Failed, Reviewing, "rereview"));
    push(&mut events, to(Reviewing, Failed, "review_fail"));
    push(&mut events, verdict("run-1", 0, false, &infra));
    assert_eq!(reviewer_supply_limited_reviews(&events), 0, "最後は infra");
    assert_eq!(
        reviewer_not_judged_reviews(&events),
        1,
        "D1 の数は供給側の上限の review で止まる（D1 は変えない）"
    );
    push(&mut events, to(Failed, Reviewing, "rereview"));
    push(&mut events, to(Reviewing, Failed, "review_fail"));
    push(&mut events, verdict("run-1", 0, false, supply));
    assert_eq!(reviewer_supply_limited_reviews(&events), 3);
    push(&mut events, to(Failed, Reviewing, "rereview"));
    push(&mut events, to(Reviewing, Failed, "review_fail"));
    push(
        &mut events,
        verdict("run-1", 0, false, "reviewer(rev-9): 直っていない"),
    );
    assert_eq!(
        reviewer_supply_limited_reviews(&events),
        0,
        "最後は判定した"
    );
    push(&mut events, to(Failed, Reviewing, "rereview"));
    push(&mut events, to(Reviewing, Failed, "review_fail"));
    push(&mut events, verdict("run-1", 0, false, supply));
    assert_eq!(
        reviewer_supply_limited_reviews(&events),
        1,
        "前の review は判定したので数え直す"
    );
}

#[test]
fn retry_backoff_exponential_with_cap() {
    let (base, max) = (Duration::from_secs(10), Duration::from_secs(300));
    assert_eq!(retry_backoff(base, max, 0), Duration::ZERO);
    assert_eq!(retry_backoff(base, max, 1), Duration::from_secs(10));
    assert_eq!(retry_backoff(base, max, 3), Duration::from_secs(40));
    assert_eq!(retry_backoff(base, max, 40), max);
}

#[test]
fn retry_backoff_zero_base_is_always_zero() {
    assert_eq!(
        retry_backoff(Duration::ZERO, Duration::from_secs(300), 5),
        Duration::ZERO
    );
}

fn artifact(name: &str) -> ArtifactRef {
    ArtifactRef {
        name: name.to_string(),
        path: format!("artifacts/{name}"),
        sha256: "abc".to_string(),
        kind: "doc".to_string(),
        declared: true,
    }
}

#[test]
fn artifacts_for_run_filters_by_run_id() {
    let events: Vec<(u64, Event)> = vec![
        (
            0,
            Event::ArtifactProduced {
                run_id: "run-1".into(),
                artifact: artifact("a"),
            },
        ),
        (
            1,
            Event::ArtifactProduced {
                run_id: "run-2".into(),
                artifact: artifact("b"),
            },
        ),
        (
            2,
            Event::ArtifactProduced {
                run_id: "run-1".into(),
                artifact: artifact("c"),
            },
        ),
    ];
    let produced = artifacts_for_run(&events, "run-1");
    assert_eq!(produced.len(), 2);
    assert_eq!(produced[0].name, "a");
    assert_eq!(produced[1].name, "c");
}

#[test]
fn last_run_id_returns_most_recent_worker_started() {
    let events: Vec<(u64, Event)> = vec![
        (
            0,
            Event::WorkerStarted {
                run_id: "run-1".into(),
                adapter: "fake".into(),
                model: "m".into(),
                provider: None,
                account: None,
                role: None,
                task_role: None,
            },
        ),
        (
            1,
            Event::WorkerStarted {
                run_id: "run-2".into(),
                adapter: "fake".into(),
                model: "m".into(),
                provider: None,
                account: None,
                role: None,
                task_role: None,
            },
        ),
    ];
    assert_eq!(last_run_id(&events), Some("run-2".to_string()));
}

#[test]
fn last_run_id_none_without_worker_started() {
    assert_eq!(last_run_id(&[]), None);
}

fn sample_task(title: &str, attempts: u32) -> Task {
    let now = time::OffsetDateTime::now_utc();
    Task {
        harness_id: None,
        requirements: Default::default(),
        tree: None,
        paused_at: None,
        routing: None,
        mode: Default::default(),
        skills: Vec::new(),
        repos: Vec::new(),
        id: task_core::TaskId::new(),
        parent_id: None,
        kind: task_core::TaskKind::Execute,
        title: title.to_string(),
        objective: "o".into(),
        acceptance: vec![],
        inputs: vec![],
        depends_on: vec![],
        status: task_core::Status::Running,
        priority: 0,
        worker_hint: task_core::WorkerHint {
            tier: task_core::Tier::Standard,
        },
        workspace: task_core::WorkspaceSpec::Local {
            path: "/tmp".into(),
            mode: None,
        },
        budget: task_core::Budget {
            max_turns: 1,
            max_wall_secs: 1,
            max_retries: 1,
            max_tokens: None,
        },
        attempts,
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

#[test]
fn human_approval_title_includes_attempt_number() {
    let task = sample_task("do it", 2);
    let title = human_approval_title(&task, 0);
    assert_eq!(title, "Approval needed: do it — criterion 0 (attempt 3)");
}

#[test]
fn approval_decision_note_returns_note_or_empty() {
    let with_note: Vec<(u64, Event)> = vec![(
        0,
        Event::ApprovalDecided {
            by: "human".into(),
            approved: false,
            note: Some("nope".into()),
        },
    )];
    assert_eq!(approval_decision_note(&with_note), ": nope");

    let without_note: Vec<(u64, Event)> = vec![(
        0,
        Event::ApprovalDecided {
            by: "human".into(),
            approved: false,
            note: None,
        },
    )];
    assert_eq!(approval_decision_note(&without_note), "");

    assert_eq!(approval_decision_note(&[]), "");
}

#[test]
fn latest_question_extracts_prefix_from_worker_finished() {
    let events: Vec<(u64, Event)> = vec![(
        0,
        Event::WorkerFinished {
            run_id: "run-1".into(),
            outcome: "question: which version?".into(),
            usage: None,
            role: None,
            metrics: None,
            end: None,
        },
    )];
    assert_eq!(latest_question(&events), "which version?");
}

#[test]
fn latest_question_empty_without_worker_finished() {
    assert_eq!(latest_question(&[]), "");
}

/// ADR-0072 D18（Phase E1）: `consecutive_continuations` は `consecutive_requeues` と対称
/// （新しい順に `continue` を数え、`dispatch` は読み飛ばし、それ以外の reason — `answer` を
/// 含む — で止まる）。
#[test]
fn consecutive_continuations_counts_trailing_continues_and_resets_on_answer() {
    let events: Vec<(u64, Event)> = vec![
        (0, transitioned("worker_done")),
        (1, transitioned("continue")),
        (2, transitioned("dispatch")),
        (3, transitioned("continue")),
    ];
    assert_eq!(consecutive_continuations(&events), 2);

    let with_answer: Vec<(u64, Event)> = vec![
        (0, transitioned("continue")),
        (1, transitioned("continue")),
        (2, transitioned("answer")),
        (3, transitioned("dispatch")),
        (4, transitioned("continue")),
    ];
    assert_eq!(
        consecutive_continuations(&with_answer),
        1,
        "answer 以降だけを数える"
    );
}

/// ADR-0090 D1: クラスタ job の wait とその再開は continuation に数えず、窓も切らない。wait の checkpoint は
/// 進捗なしの窓・進捗の基準から外す。
#[test]
fn cluster_job_waits_do_not_count_as_continuations_or_progress_checkpoints() {
    let events: Vec<(u64, Event)> = vec![
        (0, transitioned("continue")),
        (1, transitioned("dispatch")),
        (2, transitioned(task_core::cluster_job::REASON_WAITING)),
        (3, transitioned(task_core::cluster_job::REASON_RESUME)),
        (4, transitioned("dispatch")),
    ];
    assert_eq!(consecutive_continuations(&events), 1);

    let mut waiting = checkpoint_saved("r2", 1, 1, "h");
    if let Event::CheckpointSaved { checkpoint, .. } = &mut waiting {
        checkpoint.end = task_core::CheckpointEnd::Waiting;
    }
    let events: Vec<(u64, Event)> = vec![(0, checkpoint_saved("r1", 1, 1, "h")), (1, waiting)];
    // 同じ中身の checkpoint が続いても、wait の checkpoint は「進捗なし」に数えない。
    assert_eq!(no_progress_streak(&events, None), 0);
    assert_eq!(
        latest_progress_checkpoint(&events, None).map(|c| c.run_id),
        Some("r1".to_string())
    );
    assert_eq!(
        latest_checkpoint(&events, None).map(|c| c.run_id),
        Some("r2".to_string())
    );
}

fn checkpoint_saved(run_id: &str, completed: usize, remaining: usize, head: &str) -> Event {
    Event::CheckpointSaved {
        run_id: run_id.into(),
        work_unit_id: None,
        checkpoint: Box::new(task_core::Checkpoint {
            schema: task_core::CHECKPOINT_SCHEMA.into(),
            task_id: "t".into(),
            work_unit: None,
            run_id: run_id.into(),
            run_seq: 1,
            end: task_core::CheckpointEnd::BudgetExhausted,
            source: task_core::CheckpointSource::Mechanical,
            completed: (0..completed).map(|i| format!("c{i}")).collect(),
            remaining: (0..remaining).map(|i| format!("r{i}")).collect(),
            decisions: vec![],
            files_changed: vec![],
            tests_run: vec![],
            known_failures: vec![],
            artifact_refs: vec![],
            next_action: "next".into(),
            open_questions: vec![],
            plan_issue: None,
            repo_state: Some(task_core::RepoState {
                branch: "b".into(),
                base: "base".into(),
                head: head.into(),
                uncommitted: true,
                diff_stat: "1 file".into(),
                ahead: 0,
            }),
            recent_activity: vec![],
            created_at: "2026-09-24T00:00:00Z".into(),
        }),
    }
}

/// ADR-0072 D5/D8（Phase E1）: `latest_checkpoint` は最新の（暗黙 WU の）checkpoint を返す。
#[test]
fn latest_checkpoint_returns_the_most_recent_one() {
    let events: Vec<(u64, Event)> = vec![
        (0, checkpoint_saved("r1", 1, 3, "h1")),
        (1, checkpoint_saved("r2", 2, 2, "h2")),
    ];
    let cp = latest_checkpoint(&events, None).expect("some checkpoint");
    assert_eq!(cp.run_id, "r2");
    assert!(latest_checkpoint(&[], None).is_none());
}

/// ADR-0072 D18（Phase E1）: 進捗の無い checkpoint が連続すると streak が伸び、進捗があれば
/// 0 に戻る。`answer` 以降だけを数える（窓は 0 に戻る）。
#[test]
fn no_progress_streak_counts_consecutive_checkpoints_without_progress() {
    let events: Vec<(u64, Event)> = vec![
        (0, checkpoint_saved("r1", 1, 3, "h1")),
        // 進捗なし（completed/remaining/head 同じ）。
        (1, checkpoint_saved("r2", 1, 3, "h1")),
        (2, checkpoint_saved("r3", 1, 3, "h1")),
    ];
    assert_eq!(no_progress_streak(&events, None), 2, "r2, r3 が無進捗");

    let mut progressed = events.clone();
    progressed.push((3, checkpoint_saved("r4", 2, 3, "h1")));
    assert_eq!(
        no_progress_streak(&progressed, None),
        0,
        "completed が増えれば進捗あり"
    );

    let mut answered = events.clone();
    answered.push((3, transitioned("answer")));
    answered.push((4, checkpoint_saved("r4", 1, 3, "h1")));
    assert_eq!(
        no_progress_streak(&answered, None),
        0,
        "answer 直後の最初の checkpoint は窓の外の r3 と比べて進捗なしだが、streak は答え以降だけを数える"
    );
}

/// ADR-0072 D5（Phase E1）: `current_run_seq` は Reviewer run を数えず、暗黙の WU での
/// ワーカー run の連番を返す。
#[test]
fn current_run_seq_counts_worker_runs_only() {
    let started = |run_id: &str, role: Option<RunRole>| Event::WorkerStarted {
        run_id: run_id.into(),
        adapter: "fake".into(),
        model: "m".into(),
        provider: None,
        account: None,
        role,
        task_role: None,
    };
    let events: Vec<(u64, Event)> = vec![
        (0, started("r1", None)),
        (1, started("rev-1", Some(RunRole::Reviewer))),
        (2, started("r2", None)),
    ];
    assert_eq!(current_run_seq(&events), 2);
    assert_eq!(current_run_seq(&[]), 0);
}

/// ADR 2026-12-16-reviewer-infra-backoff D2: 待ちの起点は最後の延期の event で、後から来た他の event では動かない。回数は上限の数え方と
/// 同じで、最後の `Transitioned` より前の延期を数えない。上限の数だけを見る試験は、起点が最初の延期や最後の event になっても通る。
#[test]
fn reviewer_infra_deferrals_start_from_the_last_deferral_after_the_last_transition() {
    let progress = |msg: &str| Event::worker_progress("run-1".to_string(), msg.to_string());
    let deferral = || progress(&format!("{REVIEWER_INFRA_FAILURE_PREFIX}reviewer(R): x"));
    let mut events: Vec<(u64, Event)> = vec![(0, deferral()), (1, transitioned("rereview"))];
    assert_eq!(reviewer_infra_deferrals(&events), None);
    events.push((4, deferral()));
    events.push((5, progress("reviewer run R2: started")));
    events.push((7, deferral()));
    events.push((9, progress("review target advanced")));
    assert_eq!(reviewer_infra_deferrals(&events), Some((2, 7)));
    assert_eq!(consecutive_reviewer_infra_failures(&events), 2);
    events.push((10, transitioned("reopen")));
    assert_eq!(reviewer_infra_deferrals(&events), None);
}

/// ADR 2026-12-15-reviewer-resume-rejected-visible D2・D3: 拒否の印は印のある reviewer run の説明だけに付き、上限の文言が拒否の
/// 本数を書くのは、この run と数えた延期がすべて resume の拒否のときだけ。印の無い延期（process の失敗など）か `Transitioned`
/// で数えるのを止める。延期の数（`consecutive_reviewer_infra_failures`）は印の有無で変わらない。dispatcher の試験
/// （`reviewer_resume_rejected_*`）は全部が拒否の形と全部が拒否でない形だけを通るので、混ざった形はここで見る。
#[test]
fn reviewer_resume_rejection_streak_needs_every_counted_failure_to_be_a_rejection() {
    let progress = |msg: String| Event::worker_progress("run-1".to_string(), msg);
    let rejected = |r: &str| {
        progress(format!(
            "reviewer run {r}: {}",
            reviewer_resume_rejected_note("No conversation found\nmore")
        ))
    };
    let deferral = |events: &[(u64, Event)], r: &str| {
        let message = format!("reviewer({r}): reviewer run failed: x");
        progress(format!(
            "{REVIEWER_INFRA_FAILURE_PREFIX}{}",
            reviewer_infra_failure_message(events, r, &message)
        ))
    };
    let mut events: Vec<(u64, Event)> = vec![(0, transitioned("review"))];
    let push = |events: &mut Vec<(u64, Event)>, e: Event| events.push((events.len() as u64, e));
    // R1 は拒否されない infra failure、R2・R3 は拒否。
    let d1 = deferral(&events, "R1");
    push(&mut events, d1);
    for r in ["R2", "R3"] {
        push(&mut events, rejected(r));
        let d = deferral(&events, r);
        push(&mut events, d);
    }
    assert_eq!(
        reviewer_resume_rejected_note("No conversation found\nmore"),
        "lead session resume rejected: No conversation found"
    );
    assert_eq!(consecutive_reviewer_infra_failures(&events), 3);
    assert_eq!(consecutive_reviewer_resume_rejections(&events), 2);
    push(&mut events, rejected("R4"));
    let r4 = reviewer_infra_failure_message(&events, "R4", "reviewer(R4): reviewer run failed: x");
    assert_eq!(
        r4,
        "lead session resume rejected: reviewer(R4): reviewer run failed: x"
    );
    // 上限 2: 数えた延期 2 回（R2・R3）とこの run（R4）がすべて拒否。
    let all = reviewer_infra_limit_message(&events, 2, &r4);
    assert_eq!(
        all,
        "reviewer infra failure ×2: lead session resume rejected ×3: reviewer(R4): reviewer run failed: x"
    );
    assert_eq!(
        reviewer_resume_rejection_streak(&format!("done: ok; {all}")),
        Some(3)
    );
    // 上限 3: R1 の延期は拒否でないので、拒否の本数は書かない（この run の印は説明に残る）。
    let mixed = reviewer_infra_limit_message(&events, 3, &r4);
    assert_eq!(
        mixed,
        "reviewer infra failure ×3: lead session resume rejected: reviewer(R4): reviewer run failed: x"
    );
    assert_eq!(reviewer_resume_rejection_streak(&mixed), None);
    // この run が拒否でなければ、前の延期がすべて拒否でも本数は書かない。
    let plain = reviewer_infra_limit_message(&events, 2, "reviewer(R5): reviewer run failed: x");
    assert_eq!(
        plain,
        "reviewer infra failure ×2: reviewer(R5): reviewer run failed: x"
    );
    assert_eq!(reviewer_resume_rejection_streak(&plain), None);
    // 別の reviewing（`Transitioned` の後）には数えない。
    push(&mut events, transitioned("review"));
    assert_eq!(consecutive_reviewer_resume_rejections(&events), 0);
    assert_eq!(
        reviewer_resume_rejection_streak("reviewer(R): lead session resume rejected ×3: x"),
        None
    );
}
