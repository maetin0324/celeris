//! [`super::settle_task_run`]・[`super::settle_task_run_decisions`]・[`super::phase_step_after_write`] の単体試験。
//!
//! 既存の試験は、atomic task の continuation と段の進み方を `dispatcher/tests` の経路全体（store・worktree・config を
//! 組む）で見る。経路全体の試験は分岐ごとに 1 つの組み合わせしか通さず、子 task 待ちと wait を continuation に数えない
//! こと・進捗なしの質問が固い上限より先なこと・段の状態ごとの trigger の置き換えと質問の扱いの境界を、入力から 1 か所で
//! 固定する試験は無かった。ここでその契約を固定する。

use super::*;
use task_core::{
    BudgetKind, CheckpointSource, WorkUnitBlockedReason, WorkUnitContext, WorkUnitKind,
    WorkUnitSpec, WorkUnitStatus,
};

fn checkpoint(completed: usize) -> Checkpoint {
    Checkpoint {
        schema: task_core::CHECKPOINT_SCHEMA.into(),
        task_id: "t".into(),
        work_unit: None,
        run_id: "r".into(),
        run_seq: 1,
        end: CheckpointEnd::BudgetExhausted,
        source: CheckpointSource::Mechanical,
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
        created_at: "2026-11-13T00:00:00Z".into(),
    }
}

fn saved(seq: u64, cp: &Checkpoint) -> (u64, Event) {
    (
        seq,
        Event::CheckpointSaved {
            run_id: format!("run-{seq}"),
            work_unit_id: None,
            checkpoint: Box::new(cp.clone()),
        },
    )
}

fn input<'a>(
    end: RunEnd,
    events: &'a [(u64, Event)],
    cp: &'a Checkpoint,
    children_pending: bool,
    (continuation_enabled, hard, no_progress): (bool, u32, u32),
) -> TaskRunInput<'a> {
    TaskRunInput {
        end,
        events,
        run_seq: 2,
        checkpoint: cp,
        children_pending,
        continuation_enabled,
        continuation_hard_limit: hard,
        no_progress_limit: no_progress,
        trigger: Trigger::WorkerError { retryable: true },
        outcome: "from settle".into(),
    }
}

/// 不変条件: クラスタ job の wait と子 task 待ちは checkpoint を残し、`[execution] continuation = false` や上限 0 でも
/// continuation・進捗なしの判定に回さない（wait は settle の trigger のまま、子待ちは `Continue{children_wait}`）。
/// 子待ちの checkpoint は `Waiting` で残す（次の run の進捗の基準にしない）。
/// 既存の試験で検出できない理由: 経路全体の試験は continuation が有効な設定で子待ちを 1 通り見るだけで、無効の設定や
/// 上限 0 と子待ちの組み合わせ、checkpoint の終わり方を見ていない。
#[test]
fn settle_task_run_waits_for_children_and_cluster_jobs_without_counting() {
    let cp = checkpoint(0);
    let limits = (false, 0, 0);
    let mut wait = input(RunEnd::Waiting, &[], &cp, false, limits);
    wait.trigger = Trigger::ClusterJobWait;
    let s = settle_task_run(wait);
    assert_eq!(s.trigger, Trigger::ClusterJobWait);
    assert_eq!(s.outcome, "from settle");
    assert!(s.saves_checkpoint);

    let s = settle_task_run(input(RunEnd::Yielded, &[], &cp, true, limits));
    assert_eq!(
        s.trigger,
        Trigger::Continue {
            why: ContinueWhy::ChildrenWait
        }
    );
    assert_eq!(
        s.outcome,
        "continue: 委譲した子の完了を待ちます（yielded の続き）"
    );
    assert!(s.saves_checkpoint);

    assert_eq!(
        task_checkpoint_end(RunEnd::Yielded, true),
        CheckpointEnd::Waiting
    );
    assert_eq!(
        task_checkpoint_end(RunEnd::Waiting, false),
        CheckpointEnd::Waiting
    );
    assert_eq!(
        task_checkpoint_end(
            RunEnd::BudgetExhausted {
                kind: BudgetKind::Turns
            },
            false
        ),
        CheckpointEnd::BudgetExhausted
    );
}

/// 不変条件: `[execution] continuation = false` の run は `WorkerError{retryable:true}` に戻し、checkpoint を残さない
/// （ADR-0072 §6 (f)）。
/// 既存の試験で検出できない理由: 経路全体の試験は文の接頭辞だけを見て、checkpoint を残さないことを入力の組で固定していない。
#[test]
fn settle_task_run_disabled_continuation_retries_without_a_checkpoint() {
    let cp = checkpoint(1);
    let s = settle_task_run(input(
        RunEnd::BudgetExhausted {
            kind: BudgetKind::WallClock,
        },
        &[],
        &cp,
        false,
        (false, 10, 10),
    ));
    assert_eq!(
        s,
        TaskRunSettlement {
            trigger: Trigger::WorkerError { retryable: true },
            outcome: "error(retryable=true): budget_exhausted(wall_clock) (continuation disabled)"
                .into(),
            saves_checkpoint: false,
        }
    );
}

/// 不変条件: 進捗がある間は回数で聞かず `Continue{continue}` で次の run（Run #run_seq+1）に進む。聞くのは進捗なしの連続
/// （`no_progress_limit` ちょうど）と固い上限（`continuation_hard_limit` ちょうど）で、両方に当たれば進捗なしの質問を出す。
/// 質問の文は `execution_scheduler` の質問の関数と同じ（2026-10-20-continuation-limit-by-progress D2・D3）。
/// 既存の試験で検出できない理由: 経路全体の試験は上限の片方ずつを多めの回数で見るだけで、ちょうどの境界と両方に当たる
/// ときの優先を見ていない。
#[test]
fn settle_task_run_asks_on_no_progress_before_the_hard_limit() {
    let cp = checkpoint(1);
    let s = settle_task_run(input(RunEnd::Yielded, &[], &cp, false, (true, 5, 5)));
    assert_eq!(
        s.trigger,
        Trigger::Continue {
            why: ContinueWhy::Continue
        }
    );
    assert_eq!(s.outcome, "continue: yielded の続き（Run #3）");
    assert!(s.saves_checkpoint);

    // 直前の checkpoint と同じ（進捗なし）: 1 回目で no_progress = 1。
    let events = vec![saved(1, &cp)];
    let s = settle_task_run(input(RunEnd::Yielded, &events, &cp, false, (true, 5, 1)));
    assert_eq!(s.trigger, Trigger::WorkerQuestion);
    assert_eq!(
        s.outcome,
        crate::execution_scheduler::no_progress_question(None, 1, 0)
    );
    let s = settle_task_run(input(RunEnd::Yielded, &events, &cp, false, (true, 5, 2)));
    assert!(matches!(s.trigger, Trigger::Continue { .. }));

    // 進捗あり・固い上限ちょうど（continuation 0 回で上限 0）。
    let s = settle_task_run(input(RunEnd::Yielded, &[], &cp, false, (true, 0, 5)));
    assert_eq!(s.trigger, Trigger::WorkerQuestion);
    assert_eq!(
        s.outcome,
        crate::execution_scheduler::continuation_cap_question(
            None,
            0,
            &ContinuationFacts::new(0, 0, &cp)
        )
    );

    // 両方に当たれば進捗なしの質問。
    let s = settle_task_run(input(RunEnd::Yielded, &events, &cp, false, (true, 0, 1)));
    assert_eq!(
        s.outcome,
        crate::execution_scheduler::no_progress_question(None, 1, 0)
    );
}

/// 不変条件（ADR 2026-11-21-worker-decisions-fail-closed D1・付記「atomic の規則」。I1・I2）: atomic task の run は、
/// 終わり方が分かり（`Some`）状態だけを戻す run（harness_error・取り消し）とクラスタ job の wait（`Waiting`）でなければ
/// worker の `decisions` を読む（done・yield・予算切れ・質問・失敗。trigger は見ない）。`needed_before: self` の要求なら
/// done・質問・失敗の trigger を `Continue{advance}` にして最終レビュー・質問・再試行・失敗に進めず、質問の文は outcome に
/// 残す。continuation と子 task 待ちの trigger は残し、outcome の文の末尾に決定を待つことを足す。
/// 既存の試験で検出できない理由: 置き換えた `worker_decisions_hold_an_atomic_run_only_when_done` は「done の run だけで
/// 読む」旧い契約を確かめていた。経路全体の試験（`tree_decisions.rs`）は atomic の節点を done の run でしか通さないので、
/// yield・予算切れ・質問・失敗で読まないこと、止めた trigger が質問・失敗・continuation のどれになるかを検出できない。
#[test]
fn decision_fail_closed_task_reads_every_end_but_reset_and_waiting() {
    for end in [
        RunEnd::Completed,
        RunEnd::Yielded,
        RunEnd::BudgetExhausted {
            kind: BudgetKind::Turns,
        },
        RunEnd::BudgetExhausted {
            kind: BudgetKind::WallClock,
        },
        RunEnd::Question,
        RunEnd::Failed { retryable: true },
        RunEnd::Failed { retryable: false },
    ] {
        assert!(task_reads_worker_decisions(Some(end)), "reads {end:?}");
    }
    for end in [
        Some(RunEnd::HarnessError {
            class: task_core::HarnessErrorClass::Infra,
        }),
        Some(RunEnd::HarnessError {
            class: task_core::HarnessErrorClass::LeaseExpired,
        }),
        Some(RunEnd::Cancelled),
        Some(RunEnd::Waiting),
        None,
    ] {
        assert!(!task_reads_worker_decisions(end), "does not read {end:?}");
    }

    let advance = Trigger::Continue {
        why: ContinueWhy::Advance,
    };
    let waits = "人の決定を待ちます（決定の要求 2 件。ADR-0079 D7）";
    for (trigger, outcome) in [
        (Trigger::WorkerDone, "done: ok"),
        (
            Trigger::WorkerError { retryable: true },
            "error(retryable=true): boom",
        ),
        (
            Trigger::WorkerError { retryable: false },
            "error(retryable=false): boom",
        ),
    ] {
        assert_eq!(
            hold_task_for_worker_decisions(trigger.clone(), outcome, 2),
            (advance.clone(), format!("decision: {waits}")),
            "{trigger:?}"
        );
    }
    // worker の質問と進捗なしの質問（どちらも `question: ` の接頭辞の後が質問の文）。質問の文を残す。
    let no_progress = crate::execution_scheduler::no_progress_question(None, 3, 2);
    for (outcome, question) in [
        ("question: which vault?", "which vault?"),
        (
            no_progress.as_str(),
            no_progress.trim_start_matches("question: "),
        ),
    ] {
        assert_eq!(
            hold_task_for_worker_decisions(Trigger::WorkerQuestion, outcome, 2),
            (
                advance.clone(),
                format!("decision: {waits}。止めた質問: {question}")
            )
        );
    }
    // continuation と子 task 待ちは trigger を残す（次の run は `decision_self_hold` が答えまで起こさない）。
    for (why, outcome) in [
        (ContinueWhy::Continue, "continue: yielded の続き（Run #3）"),
        (
            ContinueWhy::ChildrenWait,
            "continue: 委譲した子の完了を待ちます（yielded の続き）",
        ),
    ] {
        let kept = Trigger::Continue { why };
        assert_eq!(
            hold_task_for_worker_decisions(kept.clone(), outcome, 2),
            (kept, format!("{outcome}。{waits}"))
        );
    }
}

/// [`settle_task_run_decisions`] の入力（返した理由 `returned`、self の止め `held`、task の `attempts` / `max_retries`）。
fn decided(
    held: Option<usize>,
    returned: &[String],
    (attempts, max_retries): (u32, u32),
    trigger: Trigger,
    outcome: &str,
) -> (Trigger, String) {
    settle_task_run_decisions(TaskRunDecisions {
        held,
        returned,
        attempts,
        max_retries,
        trigger,
        outcome: outcome.to_string(),
    })
}

/// ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D8: 文書の検査で承認の要求を返した atomic の run の
/// `WorkerDone` は、task の retry に余地がある間（`attempts < max_retries`）は `WorkerError{retryable: true}`、使い切れば
/// `WorkerQuestion`（問いは `returned_cap_question`）になる。`returned` が空なら何も変えず、self の止めは返しより先に勝ち、
/// 質問で終わった run は質問のまま理由を足すだけ。
///
/// 守る不変条件: 返しの run の数は task の `max_retries` で止まり、使い切れば人に聞く（budget-unknown-cost-stops）。返した
/// `WorkerDone` は `reviewing` に進む trigger にならない（completion-not-self-reported）。置き換えの条件は transition の
/// `WorkerError` の判定（`attempts + 1 <= max_retries` なら `ready`）と同じなので、retry にした run が `failed` に落ちない。
/// 既存の試験で検出できない理由: D4 の経路全体の試験（`strategy_rewrite_approve_valid_rewrite_reaches_human_without_answering_rejected`）
/// は 2 本目の run で正しい v2 を書くので、返しの回数と上限を通らない。消した D4 の置き換え（`Continue{advance}`）は
/// `attempts` を増やさず、上限を数える試験は無かった。
#[test]
fn strategy_rewrite_approve_atomic_settlement_retries_then_asks() {
    let returned = vec!["candidates[0].rejected_by: expected a sequence".to_string()];
    let why = task_core::decision::returned_outcome(&returned).unwrap();
    let retry = Trigger::WorkerError { retryable: true };
    // 残りあり: attempts + 1 <= max_retries の間は retry（transition が attempts +1 で ready にする）。
    for (attempts, max_retries) in [(0, 1), (0, 2), (1, 2), (2, 3)] {
        assert_eq!(
            decided(
                None,
                &returned,
                (attempts, max_retries),
                Trigger::WorkerDone,
                "done: v2"
            ),
            (retry.clone(), format!("error(retryable=true): {why}")),
            "attempts {attempts} / max_retries {max_retries}"
        );
    }
    // 使い切り: 人に聞く（質問の文は `question: ` で始まり、上限・回数・理由・出す前の検査を書く）。
    for (attempts, max_retries) in [(0, 0), (1, 1), (2, 2), (3, 2)] {
        let question =
            crate::execution_scheduler::returned_cap_question(attempts, max_retries, &returned);
        assert!(question.starts_with("question: "), "{question}");
        assert!(
            question.contains(&format!("max_retries = {max_retries}")),
            "{question}"
        );
        assert!(
            question.contains(&format!("retry {attempts} 回")),
            "{question}"
        );
        assert!(question.contains(&returned[0]), "{question}");
        assert!(question.contains("celerisctl strategy check"), "{question}");
        assert_eq!(
            decided(
                None,
                &returned,
                (attempts, max_retries),
                Trigger::WorkerDone,
                "done: v2"
            ),
            (Trigger::WorkerQuestion, question),
            "attempts {attempts} / max_retries {max_retries}"
        );
    }
    // 空の returned: 何も変えない（done の run は reviewing に進む）。
    assert_eq!(
        decided(None, &[], (0, 2), Trigger::WorkerDone, "done: v2"),
        (Trigger::WorkerDone, "done: v2".to_string())
    );
    // self の止めが返しより先に勝つ（retry の余地の有無に依らない）。
    let advance = Trigger::Continue {
        why: ContinueWhy::Advance,
    };
    let held = "decision: 人の決定を待ちます（決定の要求 1 件。ADR-0079 D7）".to_string();
    for (attempts, max_retries) in [(0, 2), (2, 2)] {
        assert_eq!(
            decided(
                Some(1),
                &returned,
                (attempts, max_retries),
                Trigger::WorkerDone,
                "done: v2"
            ),
            (advance.clone(), held.clone())
        );
    }
    // 質問で終わった run は質問のまま、理由を足すだけ（使い切りでも同じ）。continuation も残す。
    for (attempts, max_retries) in [(0, 2), (2, 2)] {
        assert_eq!(
            decided(
                None,
                &returned,
                (attempts, max_retries),
                Trigger::WorkerQuestion,
                "question: which vault?"
            ),
            (
                Trigger::WorkerQuestion,
                format!("question: which vault?。{why}")
            )
        );
    }
    let kept = Trigger::Continue {
        why: ContinueWhy::Continue,
    };
    assert_eq!(
        decided(
            None,
            &returned,
            (2, 2),
            kept.clone(),
            "continue: yielded の続き（Run #3）"
        ),
        (kept, format!("continue: yielded の続き（Run #3）。{why}"))
    );
}

/// D8: 文書の検査で承認の要求を返した run が `WorkerError` で終わったときは、`retryable` の真偽とも置き換えず、outcome の文に
/// 返した理由を足すだけ。`retryable: false` は transition のとおり `failed`、`retryable: true` は transition のとおり
/// `max_retries` で数える。
///
/// 守る不変条件: 返しは失敗を retry や続きに変えない（`retryable: false` の失敗が `max_retries` を数えずに再 dispatch
/// されない。budget-unknown-cost-stops）。
/// 既存の試験で検出できない理由: 消した D4 の置き換えは `WorkerError{..}` も `Continue{advance}` にしていたが、
/// `WorkerError` で終わる返しの run を通す試験は無かった。
#[test]
fn strategy_rewrite_approve_atomic_worker_error_not_replaced() {
    let returned = vec!["candidates[0].rejected_by: expected a sequence".to_string()];
    let why = task_core::decision::returned_outcome(&returned).unwrap();
    for retryable in [true, false] {
        let outcome = format!("error(retryable={retryable}): boom");
        for (attempts, max_retries) in [(0, 2), (2, 2)] {
            assert_eq!(
                decided(
                    None,
                    &returned,
                    (attempts, max_retries),
                    Trigger::WorkerError { retryable },
                    &outcome
                ),
                (
                    Trigger::WorkerError { retryable },
                    format!("{outcome}。{why}")
                ),
                "retryable {retryable}, attempts {attempts} / max_retries {max_retries}"
            );
        }
    }
}

fn unit(key: &str, kind: WorkUnitKind, status: WorkUnitStatus) -> WorkUnitRow {
    let spec = WorkUnitSpec {
        key: key.to_string(),
        kind,
        title: key.to_string(),
        objective: format!("objective {key}"),
        depends_on: vec![],
        done_when: vec![],
        checks: vec![],
        context: WorkUnitContext::default(),
        harness: None,
        features: None,
        budget: None,
        outputs: vec![],
        phase: Some("p1".into()),
    };
    WorkUnitRow::new(
        format!("id-{key}"),
        "task".into(),
        "plan".into(),
        0,
        spec,
        status,
        "2026-11-13T00:00:00Z".into(),
    )
}

fn blocked(key: &str, reason: WorkUnitBlockedReason) -> WorkUnitRow {
    let mut u = unit(key, WorkUnitKind::Implement, WorkUnitStatus::Blocked);
    u.blocked_reason = Some(reason);
    u
}

/// 不変条件: WU の行を書いた後の段の進み方は `execution_scheduler::settle_phase` の結果で決まり、兄弟か統合が走る間は
/// task を遷移させず質問を捨てる。統合を始める段では統合 WU の id を返す。起こせる WU がある段では done の trigger だけを
/// `Continue{advance}` に替え、全部済めば `WorkerDone` にする。止まった別の unit は適用側に読み直させ、この run の unit
/// が止まった段では trigger を替えない。
/// 既存の試験で検出できない理由: `settle_phase` の試験は段の状態だけを見て、task の trigger の置き換えと質問の扱いは
/// 経路全体の試験が段の状態ごとに 1 通りずつ見るだけだった。
#[test]
fn phase_step_after_write_keeps_the_task_running_or_replaces_the_trigger() {
    let done = |k: &str| unit(k, WorkUnitKind::Implement, WorkUnitStatus::Done);
    let running = unit("b", WorkUnitKind::Implement, WorkUnitStatus::Running);
    let step = phase_step_after_write(&[done("a"), running], "id-a", &Trigger::WorkerDone);
    assert!(step.stays_running());
    assert!(step.clear_questions);
    assert_eq!((&step.trigger, step.integration()), (&None, None));

    let integ = unit("i", WorkUnitKind::Integrate, WorkUnitStatus::Pending);
    let step = phase_step_after_write(&[done("a"), integ], "id-a", &Trigger::WorkerDone);
    assert!(step.stays_running());
    assert_eq!(step.integration(), Some("id-i"));

    let ready = unit("b", WorkUnitKind::Implement, WorkUnitStatus::Ready);
    let step = phase_step_after_write(&[done("a"), ready.clone()], "id-a", &Trigger::WorkerDone);
    assert!(!step.stays_running() && !step.clear_questions);
    assert_eq!(
        step.trigger,
        Some(Trigger::Continue {
            why: ContinueWhy::Advance
        })
    );
    let error = Trigger::WorkerError { retryable: true };
    let step = phase_step_after_write(&[done("a"), ready], "id-a", &error);
    assert_eq!(step.trigger, None);

    let step = phase_step_after_write(&[done("a"), done("b")], "id-a", &Trigger::WorkerDone);
    assert_eq!(step.phase, PhaseSettle::AllDone);
    assert_eq!(step.trigger, Some(Trigger::WorkerDone));

    let asked = blocked("b", WorkUnitBlockedReason::Question);
    let step = phase_step_after_write(&[done("a"), asked.clone()], "id-a", &Trigger::WorkerDone);
    assert_eq!(step.deferred_unit.as_deref(), Some("id-b"));
    assert_eq!(step.trigger, None);
    let step = phase_step_after_write(&[asked], "id-b", &Trigger::WorkerQuestion);
    assert_eq!(step.deferred_unit, None);
    let failed = blocked("b", WorkUnitBlockedReason::Limit);
    let step = phase_step_after_write(&[done("a"), failed], "id-a", &Trigger::WorkerDone);
    assert_eq!(step.phase, PhaseSettle::Failure("id-b".into()));
    assert_eq!(step.deferred_unit.as_deref(), Some("id-b"));
}
