//! ADR 2026-11-11 dispatcher-state-ownership D3: task の段の判断（[`super::settle`] の後の atomic task の段と、WU の
//! 書き込みの後の段の進み方）。
//!
//! atomic task の run（WU を持たない run）は [`settle_task_run`] が continuation・子 task 待ち・進捗なしの連続・
//! continuation の固い上限の質問を決める。質問の文は `execution_scheduler` の質問の関数を呼び、写さない。
//! checkpoint の組み立て（git・`checkpoint.json`）・委譲した子の読み出し・events の読み出しは worker 完了の経路が行い、
//! 結果を入力に入れる。
//!
//! v2 の WU の run は、WU の行を書いた後に [`phase_step_after_write`] で task の段の進み方を決める（`execution_scheduler`
//! の段の関数を呼ぶ）。WU の行の読み直しと、兄弟が走っている間に止まった unit の trigger（events の追記を伴う）は
//! worker 完了の経路が提案を見て行う。

use task_core::{Checkpoint, CheckpointEnd, ContinueWhy, Event, RunEnd, Trigger, WorkUnitRow};

use super::describe_run_end;
use crate::execution_scheduler::{ContinuationFacts, PhaseSettle};

/// atomic task の run の checkpoint の終わり方。委譲した子を待つ run（ADR 2026-10-18-parent-waits-for-children）は
/// `Waiting` にし、continuation と進捗なしに数えない。
pub(crate) fn task_checkpoint_end(end: RunEnd, children_pending: bool) -> CheckpointEnd {
    if children_pending {
        CheckpointEnd::Waiting
    } else {
        end.as_checkpoint_end()
            .unwrap_or(CheckpointEnd::BudgetExhausted)
    }
}

/// [`settle_task_run`] の入力。worker 完了の経路が checkpoint を組み立て、events と委譲した子を読んで詰める。
/// 呼ぶのは `end.saves_checkpoint()` の run だけ。
pub(crate) struct TaskRunInput<'a> {
    pub end: RunEnd,
    /// この task の events（continuation の回数・直前の checkpoint・進捗なしの連続を数える）。
    pub events: &'a [(u64, Event)],
    /// この run の番号（`task_ops::derive::current_run_seq`）。
    pub run_seq: u32,
    /// この run の checkpoint（[`task_checkpoint_end`] の終わり方で組み立てたもの）。
    pub checkpoint: &'a Checkpoint,
    /// 委譲した子が未完了か、失敗した子に「再実行を待て」の印がある（`Waiting` の run では読まず `false`）。
    pub children_pending: bool,
    /// `[execution] continuation`。
    pub continuation_enabled: bool,
    /// `[execution] continuation_hard_limit`。
    pub continuation_hard_limit: u32,
    /// `[execution] no_progress_limit`。
    pub no_progress_limit: u32,
    /// [`super::settle`] の提案の trigger と outcome の文。
    pub trigger: Trigger,
    pub outcome: String,
}

/// [`settle_task_run`] の提案。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TaskRunSettlement {
    pub trigger: Trigger,
    pub outcome: String,
    /// checkpoint を `CheckpointSaved` と runs 索引に残すか（`[execution] continuation = false` の run は残さない）。
    pub saves_checkpoint: bool,
}

/// D3: atomic task の run（予算切れ・yield・クラスタ job の wait）の続け方を決める。
///
/// - クラスタ job の wait（ADR-0090 D1）と子 task 待ちは checkpoint を残し、continuation の上限・進捗なしに数えない。
///   wait の trigger は [`super::settle`] のまま、子 task 待ちは `Continue{children_wait}` にする。
/// - `[execution] continuation = false` なら `WorkerError{retryable:true}` に戻し、checkpoint を残さない（ADR-0072 §6 (f)）。
/// - 2026-10-20-continuation-limit-by-progress D2: 進捗がある間は回数で聞かない。聞くのは進捗なしの連続と固い上限
///   （暴走止め）だけで、いずれも失敗にせず人に聞く。
pub(crate) fn settle_task_run(input: TaskRunInput<'_>) -> TaskRunSettlement {
    let TaskRunInput {
        end,
        events,
        run_seq,
        checkpoint,
        children_pending,
        ..
    } = input;
    if end == RunEnd::Waiting || children_pending {
        let (trigger, outcome) = if children_pending {
            (
                Trigger::Continue {
                    why: ContinueWhy::ChildrenWait,
                },
                format!(
                    "continue: 委譲した子の完了を待ちます（{} の続き）",
                    describe_run_end(end)
                ),
            )
        } else {
            (input.trigger, input.outcome)
        };
        return TaskRunSettlement {
            trigger,
            outcome,
            saves_checkpoint: true,
        };
    }
    if !input.continuation_enabled {
        return TaskRunSettlement {
            trigger: Trigger::WorkerError { retryable: true },
            outcome: format!(
                "error(retryable=true): {} (continuation disabled)",
                describe_run_end(end)
            ),
            saves_checkpoint: false,
        };
    }
    let continuations = task_ops::derive::consecutive_continuations(events);
    let prev = task_ops::derive::latest_progress_checkpoint(events, None);
    let no_progress = if task_core::checkpoint_shows_progress(prev.as_ref(), checkpoint) {
        0
    } else {
        task_ops::derive::no_progress_streak(events, None) + 1
    };
    let (trigger, outcome) = if no_progress >= input.no_progress_limit {
        (
            Trigger::WorkerQuestion,
            crate::execution_scheduler::no_progress_question(None, no_progress, continuations),
        )
    } else if continuations >= input.continuation_hard_limit {
        let facts = ContinuationFacts::new(
            continuations,
            task_ops::derive::progress_checkpoints_since_answer(events, None),
            checkpoint,
        );
        (
            Trigger::WorkerQuestion,
            crate::execution_scheduler::continuation_cap_question(
                None,
                input.continuation_hard_limit,
                &facts,
            ),
        )
    } else {
        (
            Trigger::Continue {
                why: ContinueWhy::Continue,
            },
            format!(
                "continue: {} の続き（Run #{}）",
                describe_run_end(end),
                run_seq + 1
            ),
        )
    };
    TaskRunSettlement {
        trigger,
        outcome,
        saves_checkpoint: true,
    }
}

/// ADR-0079 D7（Phase R3a）・ADR 2026-11-21-worker-decisions-fail-closed 付記「atomic の規則」: atomic task の run が
/// worker の `result.json` の `decisions` を読むか。終わり方が分かり（`Some`）、状態だけを戻す run（harness_error・
/// 取り消し。run をやり直し、次の run が要求を出し直す）とクラスタ job の wait（`Waiting`。要求は wait を開く側の
/// [`task_records_decisions`] の経路が記録する。ADR 2026-11-21-cluster-job-wait-worker-decisions）でなければ読む。trigger は
/// 見ない（done・yield・予算切れ・質問・失敗のどれで終わった run でも読む）。
pub(crate) fn task_reads_worker_decisions(end: Option<RunEnd>) -> bool {
    end.is_some_and(|end| {
        !matches!(
            end,
            RunEnd::HarnessError { .. } | RunEnd::Cancelled | RunEnd::Waiting
        )
    })
}

/// worker 完了の経路が atomic の run の `decisions` を記録するか: [`task_reads_worker_decisions`] の run と、クラスタ job の
/// wait を開く run（trigger `ClusterJobWait`。止めは job の終了の後の `decision_self_hold`。ADR
/// 2026-11-21-cluster-job-wait-worker-decisions D1・D5）。
pub(crate) fn task_records_decisions(end: Option<RunEnd>, trigger: &Trigger) -> bool {
    task_reads_worker_decisions(end) || matches!(trigger, Trigger::ClusterJobWait)
}

/// 決定の要求を待つことを示す outcome の文（atomic の止めとクラスタ job の wait の run が足す）。
pub(crate) fn waits_for_decisions(count: usize) -> String {
    format!("人の決定を待ちます（決定の要求 {count} 件。ADR-0079 D7）")
}

/// ADR-0079 D7・付記「atomic の規則」: `needed_before: self` の決定の要求を出した atomic task の run の trigger と
/// outcome の文。done・質問・失敗（`WorkerDone`・`WorkerQuestion`・`WorkerError`）は `Continue{advance}` に置き換え、
/// 最終レビュー・質問・再試行・失敗に進めず `ready` に戻す。質問で終わる提案（worker の質問・進捗なし・固い上限）を
/// 止めたときは、質問の文を outcome の末尾（`。止めた質問: …`）に残す。それ以外の trigger（continuation の
/// `Continue{continue}`・子 task 待ちの `Continue{children_wait}`・クラスタ job の wait の `ClusterJobWait`〈ADR
/// 2026-11-21-cluster-job-wait-worker-decisions D5〉）は trigger と outcome の文を残し、文の末尾に決定を
/// 待つことを足す（checkpoint・continuation の数え・子の待ちは変えない）。どれでも次の run は `dispatch_admission` の
/// `decision_self_hold` が答えまで起こさない（止めの正本は decisions の行 1 つ）。
pub(crate) fn hold_task_for_worker_decisions(
    trigger: Trigger,
    outcome: &str,
    count: usize,
) -> (Trigger, String) {
    let waits = waits_for_decisions(count);
    match trigger {
        Trigger::WorkerDone | Trigger::WorkerQuestion | Trigger::WorkerError { .. } => {
            let mut text = format!("decision: {waits}");
            if matches!(trigger, Trigger::WorkerQuestion) {
                let question = outcome.strip_prefix("question: ").unwrap_or(outcome);
                text.push_str(&format!("。止めた質問: {question}"));
            }
            (
                Trigger::Continue {
                    why: ContinueWhy::Advance,
                },
                text,
            )
        }
        kept => (kept, format!("{outcome}。{waits}")),
    }
}

/// [`settle_task_run_decisions`] の入力。worker 完了の経路が `Dispatcher::worker_decisions` の結果と task の行から詰める。
pub(crate) struct TaskRunDecisions<'a> {
    /// `needed_before: self` の決定があれば記録した決定の数（[`hold_task_for_worker_decisions`] の `count`）、無ければ `None`。
    pub held: Option<usize>,
    /// 文書の検査だけで受け付けず書き手に返した承認の要求の理由（`WorkerDecisionBatch::returned`）。
    pub returned: &'a [String],
    /// この run を始めた task の `attempts`（lease を持つ run の間は他の経路が変えないので、transition が読む値と同じ）。
    pub attempts: u32,
    /// task の `budget.max_retries`。
    pub max_retries: u32,
    /// ここまでに決まった trigger と outcome の文（[`settle_task_run`] の後の値）。
    pub trigger: Trigger,
    pub outcome: String,
}

/// ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D8: 決定を受け付ける atomic task の run の trigger と
/// outcome の文を、worker の決定の要求の結果で決める（木の節点か否かに依らない）。
///
/// 1. `needed_before: self` の決定があれば [`hold_task_for_worker_decisions`] の止めが勝つ（返しより先）。
/// 2. 文書の検査で返した承認の要求（`returned`）があり trigger が `WorkerDone` なら、task の retry に余地がある間
///    （`attempts < max_retries`。transition の `WorkerError` の判定 `attempts + 1 <= max_retries` と同じ）は
///    `WorkerError{retryable: true}` にする（`attempts` +1 で `ready`。次の run が同じ版を書き直す）。
/// 3. 2 で retry を使い切っていれば `WorkerQuestion` にして人に聞く（問いは `execution_scheduler::returned_cap_question`）。
/// 4. それ以外の trigger（`WorkerError{retryable: true/false}`・`WorkerQuestion`・`Continue{..}`・`ClusterJobWait` ほか）は
///    置き換えず、outcome の文の末尾に返した理由（`task_core::decision::returned_outcome`）を足す。
/// 5. `returned` が空なら trigger と outcome の文を変えない。
///
/// 返した `WorkerDone` は `reviewing` に進まない（completion-not-self-reported）。置き換えは trigger と outcome の文だけで、
/// 遷移と lease は呼び元の transaction が扱う（lease-single-holder）。返しの run の数は `max_retries` と質問で有限になる
/// （budget-unknown-cost-stops。usage・予算の経路には触れない）。
pub(crate) fn settle_task_run_decisions(input: TaskRunDecisions<'_>) -> (Trigger, String) {
    let TaskRunDecisions {
        held,
        returned,
        attempts,
        max_retries,
        trigger,
        outcome,
    } = input;
    if let Some(count) = held {
        return hold_task_for_worker_decisions(trigger, &outcome, count);
    }
    let Some(why) = task_core::decision::returned_outcome(returned) else {
        return (trigger, outcome);
    };
    match trigger {
        Trigger::WorkerDone if attempts < max_retries => (
            Trigger::WorkerError { retryable: true },
            format!("error(retryable=true): {why}"),
        ),
        Trigger::WorkerDone => (
            Trigger::WorkerQuestion,
            crate::execution_scheduler::returned_cap_question(attempts, max_retries, returned),
        ),
        kept => (kept, format!("{outcome}。{why}")),
    }
}

/// [`phase_step_after_write`] の提案。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PhaseStep {
    /// 書き込みの後の段の状態（記録に使う）。
    pub phase: PhaseSettle,
    /// task の trigger の置き換え（`None` なら今の trigger のまま）。
    pub trigger: Option<Trigger>,
    /// 人に見せる質問を捨てる（兄弟が走っている・統合を始める間。質問は in-flight が 0 になってから聞く）。
    pub clear_questions: bool,
    /// 兄弟が走っている間に question か失敗で止まった別の unit の id。worker 完了の経路が WU の行と events を読み直し、
    /// その unit の trigger と質問に置き換える。
    pub deferred_unit: Option<String>,
}

impl PhaseStep {
    /// task を遷移させない（兄弟の run か統合が走っている、または段の統合を始める）。events だけを残す。
    pub(crate) fn stays_running(&self) -> bool {
        matches!(self.phase, PhaseSettle::Wait | PhaseSettle::Integrate(_))
    }

    /// 始める統合 WU の id。
    pub(crate) fn integration(&self) -> Option<&str> {
        match &self.phase {
            PhaseSettle::Integrate(id) => Some(id),
            _ => None,
        }
    }
}

/// ADR-0074 D1.6（Phase F2b）: v2 の WU の run で WU の行を書いた後、task の段をどう進めるか。`units` は書き込みの後の
/// 全行、`unit_id` はこの run の WU、`trigger` はここまでの task の trigger。兄弟の WU（または統合）が走っていれば task は
/// 遷移させない。in-flight が 0 になったら段の状態（question → 失敗 → 起こせる WU → 統合）で決める。
pub(crate) fn phase_step_after_write(
    units: &[WorkUnitRow],
    unit_id: &str,
    trigger: &Trigger,
) -> PhaseStep {
    let phase = crate::execution_scheduler::settle_phase(units);
    let mut step = PhaseStep {
        phase: phase.clone(),
        trigger: None,
        clear_questions: false,
        deferred_unit: None,
    };
    match phase {
        PhaseSettle::Wait | PhaseSettle::Integrate(_) => step.clear_questions = true,
        PhaseSettle::Advance if matches!(trigger, Trigger::WorkerDone) => {
            step.trigger = Some(Trigger::Continue {
                why: ContinueWhy::Advance,
            });
        }
        PhaseSettle::Question(id) | PhaseSettle::Failure(id) if id != unit_id => {
            step.deferred_unit = Some(id);
        }
        PhaseSettle::AllDone => step.trigger = Some(Trigger::WorkerDone),
        _ => {}
    }
    step
}

#[cfg(test)]
mod tests;
