use super::*;

/// ADR-0090 D2: wait で終わった unit の run は `blocked(cluster_jobs)`（continuation・retry に数えない）で、
/// task は `advance`。
#[test]
fn a_waiting_run_blocks_the_unit_on_cluster_jobs() {
    let wu = row("a", WorkUnitStatus::Running, &[]);
    let d = decide(
        RunEnd::Waiting,
        "run-1",
        &wu,
        std::slice::from_ref(&wu),
        ContinuationInputs::default(),
        WuLimits {
            continuation_hard_limit: 1,
            no_progress_limit: 1,
            max_retries: 0,
        },
    );
    assert_eq!(d.reason, "cluster_jobs");
    assert_eq!(d.updated.status, WorkUnitStatus::Blocked);
    assert_eq!(
        d.updated.blocked_reason,
        Some(WorkUnitBlockedReason::ClusterJobs)
    );
    assert_eq!(d.updated.continuations, 0);
    assert_eq!(d.updated.retries, 0);
    assert_eq!(
        d.trigger,
        Trigger::Continue {
            why: ContinueWhy::Advance
        }
    );
    // 同じ段階の兄弟は止めない（settle は advance）。
    let sibling = row("b", WorkUnitStatus::Ready, &[]);
    assert_eq!(
        settle_phase(&[d.updated.clone(), sibling]),
        PhaseSettle::Advance
    );
}
use task_core::{WorkUnitContext, WorkUnitKind, WorkUnitSpec};

fn row(key: &str, status: WorkUnitStatus, depends_on: &[&str]) -> WorkUnitRow {
    let spec = WorkUnitSpec {
        key: key.to_string(),
        kind: WorkUnitKind::Implement,
        title: key.to_string(),
        objective: format!("objective {key}"),
        depends_on: depends_on.iter().map(|s| s.to_string()).collect(),
        done_when: vec![],
        checks: vec![],
        context: WorkUnitContext::default(),
        harness: None,
        features: None,
        budget: None,
        outputs: vec![],
        phase: None,
    };
    WorkUnitRow::new(
        format!("id-{key}"),
        "task".into(),
        "plan".into(),
        0,
        spec,
        status,
        "2026-09-24T00:00:00Z".into(),
    )
}

fn prow(
    key: &str,
    seq: u32,
    phase: &str,
    status: WorkUnitStatus,
    depends_on: &[&str],
) -> WorkUnitRow {
    let mut r = row(key, status, depends_on);
    r.seq = seq;
    r.phase = Some(phase.to_string());
    r.spec.phase = Some(phase.to_string());
    r
}

fn integ(phase: &str, seq: u32, status: WorkUnitStatus, deps: &[&str]) -> WorkUnitRow {
    let mut r = prow(&format!("integrate-{phase}"), seq, phase, status, deps);
    r.kind = task_core::WorkUnitKind::Integrate;
    r.spec.kind = task_core::WorkUnitKind::Integrate;
    r
}

/// ADR-0079 付記「R7-9」D3（本番 01M3PAX6RVE7AX8Z6118KADME3 の形）: 段階 `phase-4` の統合 WU は done（依存は
/// p4a だけ）で、統合の後の replan が同じ段階に `land2` を足し、`land2` も done。生きた行はすべて done だが、
/// `land2` は統合されていないので計画の完了（`AllDone`）にしない（gate に任せる `Advance`）。
#[test]
fn settle_is_not_all_done_while_an_integrated_stage_has_an_unmerged_unit() {
    use WorkUnitStatus::*;
    let units = vec![
        prow("p4a", 0, "phase-4", Done, &[]),
        prow("land2", 0, "phase-4", Done, &[]),
        integ("phase-4", 1, Done, &["p4a"]),
    ];
    assert_eq!(settle_phase(&units), PhaseSettle::Advance);
    // 統合 WU の依存に入っていれば（統合済み）完了。
    let mut units = vec![
        prow("p4a", 0, "phase-4", Done, &[]),
        prow("land2", 0, "phase-4", Done, &[]),
        integ("phase-4", 1, Done, &["p4a", "land2"]),
    ];
    assert_eq!(settle_phase(&units), PhaseSettle::AllDone);
    // 段階を持たない行（最終レビューの repair WU）・退役した行は段階の統合に関係しない。
    units.push(row("repair-1", Done, &[]));
    units.push(prow("land", 0, "phase-4", Superseded, &[]));
    assert_eq!(settle_phase(&units), PhaseSettle::AllDone);
}

/// ADR-0079 付記「R7-9」D3: 統合済みの段階に後から足された unit の run が done で終わっても、計画の完了
/// （`plan_complete` / `WorkerDone`）にしない（本番では `land2` の done でそのまま最終レビューに出た）。
#[test]
fn completing_a_unit_added_to_an_integrated_stage_does_not_complete_the_plan() {
    use WorkUnitStatus::*;
    let land2 = prow("land2", 0, "phase-4", Running, &[]);
    let units = vec![
        prow("p4a", 0, "phase-4", Done, &[]),
        land2.clone(),
        integ("phase-4", 1, Done, &["p4a"]),
    ];
    let d = decide(
        RunEnd::Completed,
        "run-1",
        &land2,
        &units,
        ContinuationInputs::default(),
        WuLimits {
            continuation_hard_limit: 1,
            no_progress_limit: 1,
            max_retries: 0,
        },
    );
    assert_eq!(d.updated.status, Done);
    assert!(!d.plan_complete);
    assert_eq!(
        d.trigger,
        Trigger::Continue {
            why: ContinueWhy::Advance
        }
    );
}

#[test]
fn settle_waits_while_a_sibling_is_running_then_reports_the_question() {
    use WorkUnitStatus::*;
    let mut q = prow("a", 0, "build", Blocked, &[]);
    q.blocked_reason = Some(WorkUnitBlockedReason::Question);
    let units = vec![
        q.clone(),
        prow("b", 1, "build", Running, &[]),
        integ("build", 2, Pending, &["a", "b"]),
    ];
    assert_eq!(settle_phase(&units), PhaseSettle::Wait);
    let units = vec![
        q,
        prow("b", 1, "build", Done, &[]),
        integ("build", 2, Pending, &["a", "b"]),
    ];
    assert_eq!(settle_phase(&units), PhaseSettle::Question("id-a".into()));
}

/// ADR-0134 D2: 失敗は同じ段の進められる葉（`c`）が尽きてから。
#[test]
fn settle_reports_a_failure_after_in_flight_reaches_zero() {
    use WorkUnitStatus::*;
    let units = vec![
        prow("a", 0, "build", Failed, &[]),
        prow("b", 1, "build", Done, &[]),
        prow("c", 2, "build", Ready, &[]),
        integ("build", 3, Pending, &["a", "b", "c"]),
    ];
    assert_eq!(settle_phase(&units), PhaseSettle::Advance);
    assert_eq!(runnable_in_phase(&units, 0, 2), vec!["id-c".to_string()]);
    let units = vec![
        prow("a", 0, "build", Failed, &[]),
        prow("b", 1, "build", Done, &[]),
        prow("c", 2, "build", Done, &[]),
        integ("build", 3, Pending, &["a", "b", "c"]),
    ];
    assert_eq!(settle_phase(&units), PhaseSettle::Failure("id-a".into()));
}

fn blocked(key: &str, seq: u32, phase: &str, reason: WorkUnitBlockedReason) -> WorkUnitRow {
    let mut r = prow(key, seq, phase, WorkUnitStatus::Blocked, &[]);
    r.blocked_reason = Some(reason);
    r
}

/// ADR-0134 D2（本番 01M3YF3NS2EGTZD2BBWNPG1K28 の形）: 段 `core` に daemon の repair WU `repair-core-2` が
/// `blocked(plan_issue)` で残り、replan が同じ内容の葉 `e2e-cancel` を足した。葉が先に走り（`Advance`、起こす
/// unit は `e2e-cancel`）、葉が done になって止まった unit だけが残れば `Failure`。
#[test]
fn settle_ready_before_blocked_plan_issue_runs_the_new_leaf_first() {
    use WorkUnitStatus::*;
    for reason in [
        WorkUnitBlockedReason::PlanIssue,
        WorkUnitBlockedReason::Limit,
        WorkUnitBlockedReason::DependencyFailed,
    ] {
        let units = vec![
            prow("impl", 0, "core", Done, &[]),
            blocked("repair-core-2", 1, "core", reason),
            prow("e2e-cancel", 2, "core", Ready, &[]),
            integ("core", 3, Pending, &["impl", "e2e-cancel"]),
            prow("repro", 4, "verify", Pending, &[]),
        ];
        assert_eq!(settle_phase(&units), PhaseSettle::Advance, "{reason:?}");
        assert_eq!(
            runnable_in_phase(&units, 0, 2),
            vec!["id-e2e-cancel".to_string()],
            "{reason:?}"
        );
        let units = vec![
            prow("impl", 0, "core", Done, &[]),
            blocked("repair-core-2", 1, "core", reason),
            prow("e2e-cancel", 2, "core", Done, &[]),
            integ("core", 3, Pending, &["impl", "e2e-cancel"]),
            prow("repro", 4, "verify", Pending, &[]),
        ];
        assert_eq!(
            settle_phase(&units),
            PhaseSettle::Failure("id-repair-core-2".into()),
            "{reason:?}"
        );
        assert!(runnable_in_phase(&units, 0, 2).is_empty());
    }
}

/// ADR-0134 D2: `needs_continuation` の葉も止まった unit より先（failed があっても）。
#[test]
fn settle_ready_before_blocked_continues_a_unit_beside_a_failure() {
    use WorkUnitStatus::*;
    let units = vec![
        prow("a", 0, "core", Failed, &[]),
        prow("b", 1, "core", NeedsContinuation, &[]),
        prow("c", 2, "core", Ready, &[]),
        integ("core", 3, Pending, &["a", "b", "c"]),
    ];
    assert_eq!(settle_phase(&units), PhaseSettle::Advance);
    assert_eq!(
        runnable_in_phase(&units, 0, 3),
        vec!["id-b".to_string(), "id-c".to_string()]
    );
    // 走っている分だけ枠を減らす。
    assert_eq!(runnable_in_phase(&units, 1, 2), vec!["id-b".to_string()]);
    assert!(runnable_in_phase(&units, 2, 2).is_empty());
}

/// ADR-0134 D2: question は今のまま最優先（同じ段に ready の葉があっても `Question`。新しい葉は起こさず、
/// continuation だけを続ける）。
#[test]
fn settle_ready_before_blocked_keeps_the_question_first() {
    use WorkUnitStatus::*;
    let units = vec![
        blocked("repair-core-2", 0, "core", WorkUnitBlockedReason::PlanIssue),
        blocked("ask", 1, "core", WorkUnitBlockedReason::Question),
        prow("cont", 2, "core", NeedsContinuation, &[]),
        prow("e2e-cancel", 3, "core", Ready, &[]),
        integ("core", 4, Pending, &["ask", "cont", "e2e-cancel"]),
    ];
    assert_eq!(settle_phase(&units), PhaseSettle::Question("id-ask".into()));
    assert_eq!(runnable_in_phase(&units, 0, 3), vec!["id-cont".to_string()]);
}

/// ADR-0134 D2: 失敗した unit に依存する葉（pending / blocked(dependency_failed)）は進められる葉に数えない。
/// 次の段の ready の unit も起こさない（段の内側だけ）。
#[test]
fn settle_ready_before_blocked_does_not_skip_past_a_failure() {
    use WorkUnitStatus::*;
    let units = vec![
        prow("a", 0, "core", Failed, &[]),
        prow("b", 1, "core", Pending, &["a"]),
        integ("core", 2, Pending, &["a", "b"]),
        prow("v", 3, "verify", Ready, &[]),
    ];
    assert_eq!(settle_phase(&units), PhaseSettle::Failure("id-a".into()));
    assert!(runnable_in_phase(&units, 0, 3).is_empty());
}

#[test]
fn settle_advances_integrates_and_finishes() {
    use WorkUnitStatus::*;
    let units = vec![
        prow("a", 0, "build", Done, &[]),
        prow("b", 1, "build", Ready, &[]),
        integ("build", 2, Pending, &["a", "b"]),
        prow("c", 3, "verify", Pending, &["a"]),
        integ("verify", 4, Pending, &["c"]),
    ];
    assert_eq!(settle_phase(&units), PhaseSettle::Advance);
    let units = vec![
        prow("a", 0, "build", Done, &[]),
        prow("b", 1, "build", Done, &[]),
        integ("build", 2, Pending, &["a", "b"]),
        prow("c", 3, "verify", Pending, &["a"]),
        integ("verify", 4, Pending, &["c"]),
    ];
    assert_eq!(
        settle_phase(&units),
        PhaseSettle::Integrate("id-integrate-build".into())
    );
    let units = vec![
        prow("a", 0, "build", Done, &[]),
        integ("build", 1, Done, &["a"]),
    ];
    assert_eq!(settle_phase(&units), PhaseSettle::AllDone);
}

/// ADR-0079 付記（2026-12-10）11.（replan と統合の repair の競合）: 統合の開始は `settle_phase` が段の非統合の行の状態で決め、
/// 統合 WU の `depends_on` を見ない。段 s1 に daemon が足した repair WU（kind repair、統合 WU と同じ `seq`）が `ready` の間は、
/// 統合 WU がその repair に依存していても、依存していなくても（replan が依存を消した形）`Integrate` を返さず `Advance`
/// （repair を走らせる）。repair が done になると `Integrate(統合の id)`。
///
/// 守る不変条件: 段の統合は、その段の生きた非統合の行（daemon の repair を含む）がすべて done になるまで始まらない。
/// 既存の試験で検出できない理由: `settle_*` の試験は段に repair の行を置かず、統合 WU の依存が段の行を欠く形も試さない。
#[test]
fn settle_phase_waits_for_stage_integration_repair() {
    use WorkUnitStatus::*;
    let mut repair = prow("repair-s1-1", 1, "s1", Ready, &[]);
    repair.kind = WorkUnitKind::Repair;
    repair.spec.kind = WorkUnitKind::Repair;
    for deps in [&["x", "repair-s1-1"][..], &["x"][..]] {
        let units = vec![
            prow("x", 0, "s1", Done, &[]),
            repair.clone(),
            integ("s1", 1, Pending, deps),
            prow("y", 2, "s2", Pending, &[]),
            integ("s2", 3, Pending, &["y"]),
        ];
        assert_eq!(
            settle_phase(&units),
            PhaseSettle::Advance,
            "the ready repair runs before the integration (integration depends_on {deps:?})"
        );
        let mut done = units.clone();
        done[1].status = Done;
        assert_eq!(
            settle_phase(&done),
            PhaseSettle::Integrate("id-integrate-s1".into()),
            "the integration starts once the repair is done (integration depends_on {deps:?})"
        );
    }
}

fn limits() -> WuLimits {
    WuLimits {
        continuation_hard_limit: 3,
        no_progress_limit: 2,
        max_retries: 2,
    }
}

fn no_ci() -> ContinuationInputs<'static> {
    ContinuationInputs::default()
}

#[test]
fn completing_the_last_work_unit_marks_the_plan_complete_and_triggers_worker_done() {
    let a = row("a", WorkUnitStatus::Running, &[]);
    let units = vec![a.clone()];
    let d = decide(RunEnd::Completed, "r1", &a, &units, no_ci(), limits());
    assert_eq!(d.updated.status, WorkUnitStatus::Done);
    assert_eq!(d.trigger, Trigger::WorkerDone);
    assert!(d.plan_complete);
}

#[test]
fn completing_a_work_unit_with_more_pending_advances_and_promotes_dependents() {
    let a = row("a", WorkUnitStatus::Running, &[]);
    let b = row("b", WorkUnitStatus::Pending, &["a"]);
    let units = vec![a.clone(), b.clone()];
    let d = decide(RunEnd::Completed, "r1", &a, &units, no_ci(), limits());
    assert_eq!(
        d.trigger,
        Trigger::Continue {
            why: ContinueWhy::Advance
        }
    );
    assert!(!d.plan_complete);
    assert_eq!(d.newly_ready.len(), 1);
    assert_eq!(d.newly_ready[0].key, "b");
    assert_eq!(d.newly_ready[0].status, WorkUnitStatus::Ready);
}

#[test]
fn a_retryable_failure_within_the_limit_retries_the_same_work_unit() {
    let a = row("a", WorkUnitStatus::Running, &[]);
    let units = vec![a.clone()];
    let d = decide(
        RunEnd::Failed { retryable: true },
        "r1",
        &a,
        &units,
        no_ci(),
        limits(),
    );
    assert_eq!(d.updated.status, WorkUnitStatus::Ready);
    assert_eq!(d.updated.retries, 1);
    assert_eq!(
        d.trigger,
        Trigger::Continue {
            why: ContinueWhy::WorkUnitRetry
        }
    );
}

#[test]
fn a_failure_at_the_retry_limit_fails_the_work_unit_and_blocks_dependents() {
    let mut a = row("a", WorkUnitStatus::Running, &[]);
    a.retries = 2; // already at max_retries
    let b = row("b", WorkUnitStatus::Pending, &["a"]);
    let c = row("c", WorkUnitStatus::Pending, &["b"]);
    let units = vec![a.clone(), b, c];
    let d = decide(
        RunEnd::Failed { retryable: true },
        "r1",
        &a,
        &units,
        no_ci(),
        limits(),
    );
    assert_eq!(d.updated.status, WorkUnitStatus::Failed);
    assert_eq!(d.trigger, Trigger::WorkerError { retryable: false });
    assert_eq!(d.outcome_override.as_deref(), Some("work unit a failed"));
    let mut blocked_keys: Vec<&str> = d.newly_blocked.iter().map(|u| u.key.as_str()).collect();
    blocked_keys.sort();
    assert_eq!(blocked_keys, vec!["b", "c"]);
    assert!(
        d.newly_blocked
            .iter()
            .all(|u| u.blocked_reason == Some(WorkUnitBlockedReason::DependencyFailed))
    );
}

#[test]
fn a_non_retryable_failure_fails_immediately_regardless_of_retries_so_far() {
    let a = row("a", WorkUnitStatus::Running, &[]);
    let units = vec![a.clone()];
    let d = decide(
        RunEnd::Failed { retryable: false },
        "r1",
        &a,
        &units,
        no_ci(),
        limits(),
    );
    assert_eq!(d.updated.status, WorkUnitStatus::Failed);
}

#[test]
fn a_question_blocks_the_work_unit_and_the_task() {
    let a = row("a", WorkUnitStatus::Running, &[]);
    let units = vec![a.clone()];
    let d = decide(RunEnd::Question, "r1", &a, &units, no_ci(), limits());
    assert_eq!(d.updated.status, WorkUnitStatus::Blocked);
    assert_eq!(
        d.updated.blocked_reason,
        Some(WorkUnitBlockedReason::Question)
    );
    assert_eq!(d.trigger, Trigger::WorkerQuestion);
}

fn checkpoint(completed: usize) -> Checkpoint {
    Checkpoint {
        schema: task_core::CHECKPOINT_SCHEMA.into(),
        task_id: "t".into(),
        work_unit: Some("a".into()),
        run_id: "r".into(),
        run_seq: 1,
        end: task_core::CheckpointEnd::BudgetExhausted,
        source: task_core::CheckpointSource::Mechanical,
        completed: (0..completed).map(|i| format!("c{i}")).collect(),
        remaining: vec![],
        decisions: vec![],
        files_changed: vec![],
        tests_run: vec![],
        known_failures: vec![],
        artifact_refs: vec![],
        next_action: "next".into(),
        open_questions: vec![],
        plan_issue: None,
        repo_state: None,
        recent_activity: vec![],
        created_at: "2026-09-24T00:00:00Z".into(),
    }
}

/// ADR-0072 D17 3.（Phase E4b 項目2）: checkpoint に `plan_issue` があれば、まだ continuation の
/// 上限に達していなくても（`continuations = 0`）`blocked(plan_issue)` になる。`limit`/`continue` の
/// 判定より優先される。
#[test]
fn a_plan_issue_in_the_checkpoint_blocks_the_work_unit_even_within_budget() {
    let a = row("a", WorkUnitStatus::Running, &[]);
    let units = vec![a.clone()];
    let mut cp = checkpoint(1);
    cp.plan_issue = Some("migration M is needed before this work unit".into());
    let d = decide(
        RunEnd::BudgetExhausted {
            kind: task_core::BudgetKind::Turns,
        },
        "r1",
        &a,
        &units,
        ContinuationInputs {
            checkpoint: Some(&cp),
            prev_checkpoint: None,
            no_progress_before: 0,
            ..ContinuationInputs::default()
        },
        limits(),
    );
    assert_eq!(d.updated.status, WorkUnitStatus::Blocked);
    assert_eq!(
        d.updated.blocked_reason,
        Some(WorkUnitBlockedReason::PlanIssue)
    );
    assert_eq!(d.reason, "plan_issue");
    assert_eq!(d.trigger, Trigger::WorkerQuestion);
    // continuations は増えない（continuation の判定に入る前に分岐する）。
    assert_eq!(d.updated.continuations, 0);
}

#[test]
fn budget_exhausted_within_limits_moves_to_needs_continuation() {
    let a = row("a", WorkUnitStatus::Running, &[]);
    let units = vec![a.clone()];
    let cp = checkpoint(1);
    let d = decide(
        RunEnd::BudgetExhausted {
            kind: task_core::BudgetKind::Turns,
        },
        "r1",
        &a,
        &units,
        ContinuationInputs {
            checkpoint: Some(&cp),
            prev_checkpoint: None,
            no_progress_before: 0,
            ..ContinuationInputs::default()
        },
        limits(),
    );
    assert_eq!(d.updated.status, WorkUnitStatus::NeedsContinuation);
    assert_eq!(d.updated.continuations, 1);
    assert_eq!(
        d.trigger,
        Trigger::Continue {
            why: ContinueWhy::Continue
        }
    );
}

fn budget_end() -> RunEnd {
    RunEnd::BudgetExhausted {
        kind: task_core::BudgetKind::Turns,
    }
}

/// 2026-10-20-continuation-limit-by-progress D1: 進捗がある間は、旧既定（3 回）を超えても回数で聞かない。
#[test]
fn progress_keeps_continuing_past_the_old_count_limit() {
    let mut a = row("a", WorkUnitStatus::Running, &[]);
    a.continuations = 5;
    let units = vec![a.clone()];
    let cp = checkpoint(1);
    let d = decide(
        budget_end(),
        "r1",
        &a,
        &units,
        ContinuationInputs {
            checkpoint: Some(&cp),
            prev_checkpoint: None,
            continuations_since_answer: 5,
            progress_checkpoints: 5,
            ..ContinuationInputs::default()
        },
        WuLimits {
            continuation_hard_limit: 12,
            ..limits()
        },
    );
    assert_eq!(d.updated.status, WorkUnitStatus::NeedsContinuation);
    assert_eq!(d.updated.continuations, 6);
    assert_eq!(d.reason, "continue");
}

/// D2/D3/D5: 固い上限に達すると `blocked(continuation_cap)`。文言は上限に達した事実と進捗を示し、「進みません」を含まない。
#[test]
fn hitting_the_hard_limit_blocks_with_a_cap_question_that_shows_progress() {
    let mut a = row("a", WorkUnitStatus::Running, &[]);
    a.continuations = 3;
    let units = vec![a.clone()];
    let mut cp = checkpoint(1);
    cp.repo_state = Some(task_core::RepoState {
        branch: "b".into(),
        base: "1234567890".into(),
        head: "abcdefghij".into(),
        uncommitted: false,
        diff_stat: String::new(),
        ahead: 4,
    });
    let d = decide(
        budget_end(),
        "r1",
        &a,
        &units,
        ContinuationInputs {
            checkpoint: Some(&cp),
            prev_checkpoint: None,
            continuations_since_answer: 3,
            progress_checkpoints: 3,
            ..ContinuationInputs::default()
        },
        limits(),
    );
    assert_eq!(d.updated.status, WorkUnitStatus::Blocked);
    assert_eq!(
        d.updated.blocked_reason,
        Some(WorkUnitBlockedReason::ContinuationCap)
    );
    assert_eq!(d.reason, "continuation_cap");
    assert_eq!(d.trigger, Trigger::WorkerQuestion);
    let q = d.outcome_override.unwrap();
    assert!(!q.contains("進みません"), "{q}");
    for needle in [
        "上限",
        "continuation 3 回",
        "進捗あり 3 回",
        "commit 4 件",
        "1234567..abcdefg",
    ] {
        assert!(q.contains(needle), "{needle} not in {q}");
    }
    // replan に回らない（Failure ではなく Question として人の回答を待つ）。
    assert_eq!(
        settle_phase(std::slice::from_ref(&d.updated)),
        PhaseSettle::Question(a.id.clone())
    );
    // 回答で needs_continuation に戻る。
    assert_eq!(
        resume_after_answer(&d.updated).status,
        WorkUnitStatus::NeedsContinuation
    );
}

/// 進捗なしの判定は固い上限より先で、文言は「進捗なしが N 回続きました」。
#[test]
fn no_progress_at_the_limit_blocks_with_the_limit_reason() {
    let a = row("a", WorkUnitStatus::Running, &[]);
    let units = vec![a.clone()];
    let cp = checkpoint(1);
    let prev = checkpoint(1);
    let d = decide(
        budget_end(),
        "r1",
        &a,
        &units,
        ContinuationInputs {
            checkpoint: Some(&cp),
            prev_checkpoint: Some(&prev),
            no_progress_before: 1,
            continuations_since_answer: 3,
            ..ContinuationInputs::default()
        },
        limits(),
    );
    assert_eq!(d.updated.blocked_reason, Some(WorkUnitBlockedReason::Limit));
    assert_eq!(d.reason, "limit");
    let q = d.outcome_override.unwrap();
    assert!(q.contains("進捗なしが 2 回続きました"), "{q}");
}

#[test]
fn no_progress_at_the_limit_blocks_even_under_the_continuation_cap() {
    let a = row("a", WorkUnitStatus::Running, &[]);
    let units = vec![a.clone()];
    let cp = checkpoint(1);
    let prev = checkpoint(1); // same `completed` count => no progress
    let d = decide(
        RunEnd::BudgetExhausted {
            kind: task_core::BudgetKind::Turns,
        },
        "r1",
        &a,
        &units,
        ContinuationInputs {
            checkpoint: Some(&cp),
            prev_checkpoint: Some(&prev),
            // already 1 consecutive no-progress; this one makes 2 = the limit
            no_progress_before: 1,
            ..ContinuationInputs::default()
        },
        limits(),
    );
    assert_eq!(d.updated.status, WorkUnitStatus::Blocked);
    assert_eq!(d.updated.blocked_reason, Some(WorkUnitBlockedReason::Limit));
}

#[test]
fn resume_after_answer_restores_needs_continuation_for_a_limit_block_and_ready_otherwise() {
    let mut a = row("a", WorkUnitStatus::Blocked, &[]);
    a.blocked_reason = Some(WorkUnitBlockedReason::Limit);
    assert_eq!(
        resume_after_answer(&a).status,
        WorkUnitStatus::NeedsContinuation
    );

    let mut b = row("b", WorkUnitStatus::Blocked, &[]);
    b.blocked_reason = Some(WorkUnitBlockedReason::Question);
    assert_eq!(resume_after_answer(&b).status, WorkUnitStatus::Ready);
}
