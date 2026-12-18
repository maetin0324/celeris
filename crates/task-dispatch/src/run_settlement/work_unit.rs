//! ADR 2026-11-11 dispatcher-state-ownership D3: WU の run の終わりの判断（[`super::settle`] の後の WU の段）。
//!
//! WU の遷移（状態・カウンタ・依存の伝播・完了）の正本は `execution_scheduler` の遷移の関数で、ここはそれを呼び、
//! 結果から task の `Trigger`・outcome の文・auto-leaf の上限・merge の repair の退き方・integration repair の扱い・
//! WU の失敗の replan か質問（[`super::replan_or_ask`]）・worker の決定の要求による保留を決める。
//!
//! git の状態・checkpoint・永続化の行・auto-leaf の決定の要求・replan の上限の入力（[`super::ReplanLimits`]）は
//! worker 完了の経路が読んで入力に入れる。判断の結果で読むものが変わる所（replan の上限・worker の決定の要求）と
//! 副作用（integration repair の打ち切り・replan を使い切った後の決定の要求）は、提案の欄を見て worker 完了の経路が
//! 今と同じ順で行い、その結果をもう一度この module の関数に渡す。

use task_core::{
    ContinueWhy, DecisionRequest, Event, IntegrationRepairExhaustReason, RunEnd, Trigger,
    WorkUnitBlockedReason, WorkUnitKind, WorkUnitRow, WorkUnitStatus,
};

use super::{AskReason, ReplanLimits, ReplanOrAsk, describe_run_end, replan_or_ask};
use crate::execution_scheduler::{ContinuationInputs, WuDecision, WuLimits};

/// ADR 2026-10-29-phase-integration-auto-repair D2: 失敗した merge の repair WU を退かせたときの
/// `WorkUnitTransitioned.reason`。
const MERGE_REPAIR_FAILED_REASON: &str = "merge_repair_failed";

/// auto-leaf の測った回数が上限を超えた leaf を止めたときの `WorkUnitTransitioned.reason`（replay は continuation を
/// 数え、`blocked(decision)` にする）。
const AUTO_LEAF_BUDGET_REASON: &str = "auto_leaf_budget";

/// ADR-0072 D6 の表: 分類できない供給側・インフラの失敗（`end` が無い）は harness_error 相当として WU を ready に
/// 戻すだけにする。
pub(crate) fn work_unit_run_end(run_end: Option<RunEnd>) -> RunEnd {
    run_end.unwrap_or(RunEnd::HarnessError {
        class: task_core::HarnessErrorClass::Infra,
    })
}

/// WU の run の checkpoint を組み立てるか。continuation に回る終わり方で `[execution] continuation` が有効か
/// auto-leaf の上限を超えた run と、クラスタ job の wait（ADR-0090 D1。`continuation` に依らない）。
pub(crate) fn work_unit_saves_checkpoint(
    end: RunEnd,
    continuation: bool,
    auto_leaf_exceeded: bool,
) -> bool {
    (end.is_continuable() && (continuation || auto_leaf_exceeded)) || end == RunEnd::Waiting
}

/// [`settle_work_unit`] の入力。worker 完了の経路が [`super::settle`] の提案と、読んだ値を詰める。
pub(crate) struct WorkUnitRunInput<'a> {
    /// [`work_unit_run_end`] の終わり方。
    pub end: RunEnd,
    pub run_id: &'a str,
    /// いま `running` の WU の行。
    pub wu: &'a WorkUnitRow,
    /// この task の全 WU（`wu` を含む）。
    pub units: &'a [WorkUnitRow],
    /// 組み立てた checkpoint と、events から数えた進捗なし・continuation の回数。
    pub continuation: ContinuationInputs<'a>,
    /// `[execution] continuation`。
    pub continuation_enabled: bool,
    /// `[execution] continuation_hard_limit`。
    pub continuation_hard_limit: u32,
    /// `[execution] no_progress_limit`。
    pub no_progress_limit: u32,
    /// task の `max_retries`。
    pub max_retries: u32,
    /// auto-leaf で回数を測っている leaf か。測っている leaf は continuation と進捗なしの上限を外す
    /// （測った回数の上限が代わりに効く）。
    pub auto_leaf_measured: bool,
    /// 測った回数が上限を超えた leaf の決定の要求（超えていなければ `None`）。
    pub auto_leaf_request: Option<DecisionRequest>,
    /// integration repair の WU なら、その結果を信頼できるか（worktree の git の状態）。他の WU は `None`。
    pub integration_repair_trusted: Option<bool>,
    /// [`super::settle`] の提案の trigger と outcome の文。
    pub trigger: Trigger,
    pub outcome: String,
    /// outcome の文に足す check の不合格の要約（無ければ空）。
    pub check_failure_suffix: &'a str,
    /// check の不合格の失敗の署名（不合格でなければ `None`。outcome の文から作る）。
    pub check_failure_signature: Option<String>,
    /// worker が `result.json` を置き違えた run（WU の失敗から自動 replan を起こさない）。
    pub misplaced: bool,
}

/// [`settle_work_unit`] の提案。worker 完了の経路は欄を見て副作用と追加の読み出しをし、最後に trigger・outcome の文・
/// WU の行（`decision`）を同じ transaction の書き込みに渡す。
#[derive(Debug, Clone)]
pub(crate) struct WorkUnitSettlement {
    pub trigger: Trigger,
    pub outcome: String,
    /// WU の遷移。
    pub decision: Option<WuDecision>,
    /// WU の状態だけを戻す run（harness_error・cancelled）。task の trigger と outcome の文は settle のまま。
    pub reset_only: bool,
    /// auto-leaf の上限で leaf を止めたときの決定の要求（記録して、この leaf を `blocked(decision)` にする）。
    pub auto_leaf_request: Option<DecisionRequest>,
    /// integration repair を打ち切る理由。worker 完了の経路が打ち切りを行い、結果を
    /// [`integration_repair_exhausted`] に渡す。
    pub integration_repair_exhaust: Option<IntegrationRepairExhaustReason>,
    /// 自動 replan か人に聞くかを決める WU の失敗。worker 完了の経路が replan の上限を読み、
    /// [`settle_work_unit_failure`] に渡す。
    pub failure: Option<WorkUnitFailure>,
    /// 自動 replan の記録（ADR 2026-10-22-stalled-auto-replan D1）。
    pub auto_replan: Option<Event>,
}

impl WorkUnitSettlement {
    /// settlement で worker の `result.json` の `decisions` を読み、その場で leaf を止める run か（ADR-0079 D7、
    /// ADR 2026-11-21-worker-decisions-fail-closed D1・付記 2026-11-21）。状態だけを戻す run（harness_error・取り消し。
    /// 次の run が要求を出し直す）と、WU のクラスタ job の wait（待ちの正本は `blocked(cluster_jobs)` で、再開はその行から
    /// だけ動く。要求は [`Self::parks_on_cluster_jobs`] の経路が記録する）を除く全ての遷移で読む。遷移の理由は列挙しない。
    pub(crate) fn reads_worker_decisions(&self) -> bool {
        !self.reset_only && self.decision.is_some() && !self.parks_on_cluster_jobs()
    }

    /// worker 完了の経路が `decisions` を記録する run か: settlement で読んで止める run（[`Self::reads_worker_decisions`]）と、
    /// WU をクラスタ job の wait にする run（[`Self::parks_on_cluster_jobs`]。止めは job の終了による再開が持つ。
    /// ADR 2026-11-21-cluster-job-wait-worker-decisions D1・D2）。
    pub(crate) fn records_worker_decisions(&self) -> bool {
        self.reads_worker_decisions() || self.parks_on_cluster_jobs()
    }

    /// WU をクラスタ job の wait（`blocked(cluster_jobs)`）にする run か。
    pub(crate) fn parks_on_cluster_jobs(&self) -> bool {
        self.decision
            .as_ref()
            .is_some_and(|d| d.reason == "cluster_jobs")
    }
}

/// [`settle_work_unit_failure`] に渡す WU の失敗。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkUnitFailure {
    pub key: String,
    /// `failed`・`limit`・`plan_issue` のどれか。
    pub reason: &'static str,
    /// 失敗の署名（`task_ops::plan_gate::failure_signature` か check の不合格の署名）。
    pub failure: String,
    /// worker が申告した計画の問題の文（`plan_issue` でなければ空）。
    pub plan_issue: String,
    pub check_failure_suffix: String,
}

/// D3: WU の run の終わり方から、WU の遷移と task の trigger・outcome の文を決める。
pub(crate) fn settle_work_unit(input: WorkUnitRunInput<'_>) -> WorkUnitSettlement {
    let end = input.end;
    let wu = input.wu;
    let reset_only = matches!(end, RunEnd::HarnessError { .. } | RunEnd::Cancelled);
    let mut s = WorkUnitSettlement {
        trigger: input.trigger,
        outcome: input.outcome,
        decision: None,
        reset_only,
        auto_leaf_request: None,
        integration_repair_exhaust: None,
        failure: None,
        auto_replan: None,
    };
    // ADR-0072 §6 (f)・ADR 2026-11-15-research-adapter-deadline D3: continuation を使えない run（`[execution]
    // continuation = false`、または run の性質で続けられない）の予算切れ・yield は、checkpoint を残さない retryable な
    // 失敗として WU の retry（`max_retries` を使い切れば失敗）に回す。以前は WU の行を変えずに返したので、WU が
    // `running` のまま task だけが `ready` に戻り、次の WU を選べずに止まった。
    let end =
        if end.is_continuable() && !input.continuation_enabled && input.auto_leaf_request.is_none()
        {
            s.outcome = format!(
                "error(retryable=true): {} (continuation disabled)",
                describe_run_end(end)
            );
            RunEnd::Failed { retryable: true }
        } else {
            end
        };
    // auto-leaf で測っている leaf は、測った回数の上限が continuation と進捗なしの上限の代わりになる。失敗と
    // plan_issue の扱いは変えない。
    let limits = WuLimits {
        continuation_hard_limit: if input.auto_leaf_measured {
            u32::MAX
        } else {
            input.continuation_hard_limit
        },
        no_progress_limit: if input.auto_leaf_measured {
            u32::MAX
        } else {
            input.no_progress_limit
        },
        max_retries: input.max_retries,
    };
    let mut decision = crate::execution_scheduler::decide(
        end,
        input.run_id,
        wu,
        input.units,
        input.continuation,
        limits,
    );
    if decision.reason == "continue"
        && let Some(request) = input.auto_leaf_request
    {
        s.outcome = format!("decision: {}", request.question);
        hold_for_auto_leaf(&mut decision);
        s.auto_leaf_request = Some(request);
    }
    retire_failed_merge_repair(wu, &mut decision);
    if !reset_only {
        s.trigger = decision.trigger.clone();
        let plan_issue = input
            .continuation
            .checkpoint
            .and_then(|cp| cp.plan_issue.clone())
            .unwrap_or_default();
        work_unit_outcome(
            &mut s,
            &decision,
            wu,
            end,
            limits.max_retries,
            input.check_failure_suffix,
            &plan_issue,
        );
        let route = FailureRoute {
            integration_repair_trusted: input.integration_repair_trusted,
            misplaced: input.misplaced,
            check_failure_signature: input.check_failure_signature,
            check_failure_suffix: input.check_failure_suffix,
            plan_issue,
        };
        route_failure(&mut s, &decision, wu, end, route);
    }
    s.decision = Some(decision);
    s
}

/// [`route_failure`] の入力（[`WorkUnitRunInput`] の欄の写し）。
struct FailureRoute<'a> {
    integration_repair_trusted: Option<bool>,
    misplaced: bool,
    check_failure_signature: Option<String>,
    check_failure_suffix: &'a str,
    plan_issue: String,
}

/// ADR-0072 D17（Phase E4）/ D17 3.（Phase E4b 項目2）: WU が failed、進捗なし/continuation の上限（"limit"）、`plan_issue` の
/// 申告なら、replan の余地があれば task を failed/blocked にする代わりに replan の planner run を起こす（[`WorkUnitFailure`] を
/// 立てる）。integration repair の WU は replan せず打ち切る。[`settle_work_unit`] と [`return_to_writer`] が共に呼ぶ。
fn route_failure(
    s: &mut WorkUnitSettlement,
    decision: &WuDecision,
    wu: &WorkUnitRow,
    end: RunEnd,
    route: FailureRoute<'_>,
) {
    let failed = matches!(decision.reason, "failed" | "limit" | "plan_issue");
    if let Some(trusted) = route.integration_repair_trusted
        && (failed || (decision.reason == "completed" && !trusted))
    {
        s.integration_repair_exhaust = Some(match decision.reason {
            "plan_issue" => IntegrationRepairExhaustReason::PlanIssue,
            "failed" => IntegrationRepairExhaustReason::WorkUnitFailed,
            "completed" => IntegrationRepairExhaustReason::ResultUntrusted,
            _ if matches!(end, RunEnd::BudgetExhausted { .. }) => {
                IntegrationRepairExhaustReason::BudgetExhausted
            }
            _ => IntegrationRepairExhaustReason::WorkUnitFailed,
        });
    } else if !route.misplaced && failed {
        let failure = route.check_failure_signature.unwrap_or_else(|| {
            task_ops::plan_gate::failure_signature(&[decision.reason], &s.outcome)
        });
        s.failure = Some(WorkUnitFailure {
            key: wu.key.clone(),
            reason: decision.reason,
            failure,
            plan_issue: route.plan_issue,
            check_failure_suffix: route.check_failure_suffix.to_string(),
        });
    }
}

/// ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D7: leaf（WU）の run が、文書の検査だけで受け付けられ
/// なかった承認の要求（`returned`。決定の行にしない）を出し、`needed_before: self` の止め（[`hold_for_worker_decisions`]）も
/// auto-leaf の上限の止めも無い（止めがあれば今どおり止めが勝つ）。WU の check の後の決着のうち WU を done にする決着
/// （`completed`。`plan_complete` を含む）は、`execution_scheduler::failed` の retry（`RunEnd::Failed{retryable: true}` と同じ
/// 数え。`retries` を 1 進めて `ready`、`max_retries` を使い切れば `failed` と既存の失敗の扱い）に置き換える。`running` を離れる
/// 行は WU の lease を外す。依存先を ready にせず、task は最終レビューに進まない（completion-not-self-reported）。他の決着
/// （continue・retry・failed・limit・plan_issue・cluster_jobs ほか）は変えず、outcome の文の末尾に返した理由を足す。
/// 決定の行・`blocked(decision)`・usage と予算の数えは作らない・変えない。`returned` が空なら何もしない。
pub(crate) fn return_to_writer(
    s: &mut WorkUnitSettlement,
    wu: &WorkUnitRow,
    units: &[WorkUnitRow],
    max_retries: u32,
    returned: &[String],
) {
    let Some(why) = task_core::decision::returned_outcome(returned) else {
        return;
    };
    if s.auto_leaf_request.is_some() {
        return;
    }
    if s.decision.as_ref().is_none_or(|d| d.reason != "completed") {
        s.outcome = format!("{}。{why}", s.outcome);
        return;
    }
    let end = RunEnd::Failed { retryable: true };
    let decision = crate::execution_scheduler::failed(wu, units, true, max_retries);
    s.trigger = decision.trigger.clone();
    s.outcome = why.clone();
    work_unit_outcome(s, &decision, wu, end, max_retries, &format!("。{why}"), "");
    // `completed` の信頼の打ち切り（ResultUntrusted）は retry では起こさない。integration repair の WU が retry を使い切った
    // ときは settle_work_unit と同じく打ち切る（信頼の値は `completed` にだけ効く）。
    s.integration_repair_exhaust = None;
    let route = FailureRoute {
        integration_repair_trusted: task_core::is_integration_repair_unit(wu.kind, &wu.spec.title)
            .then_some(true),
        misplaced: false,
        check_failure_signature: None,
        check_failure_suffix: "",
        plan_issue: String::new(),
    };
    route_failure(s, &decision, wu, end, route);
    s.decision = Some(decision);
}

/// WU の遷移の理由ごとの outcome の文（と v1 の task のクラスタ job の wait の trigger）。`retry_suffix` は retry の文の末尾に
/// 足す文（check の不合格の要約、付記 2026-12-11（pivot-fix4）D7 の返した理由）。
fn work_unit_outcome(
    s: &mut WorkUnitSettlement,
    decision: &WuDecision,
    wu: &WorkUnitRow,
    end: RunEnd,
    max_retries: u32,
    retry_suffix: &str,
    plan_issue: &str,
) {
    match decision.reason {
        "failed" => {
            let msg = s
                .outcome
                .strip_prefix("error(retryable=false): ")
                .or_else(|| s.outcome.strip_prefix("error(retryable=true): "))
                .unwrap_or(s.outcome.as_str());
            s.outcome = format!("error(retryable=false): work unit {} failed: {msg}", wu.key);
        }
        "limit" | "continuation_cap" | MERGE_REPAIR_FAILED_REASON => {
            if let Some(question) = &decision.outcome_override {
                s.outcome = question.clone();
            }
        }
        "continue" => {
            s.outcome = format!(
                "continue: {} の続き（WorkUnit {}, Run #{}）",
                describe_run_end(end),
                wu.key,
                wu.runs + 1
            );
        }
        "retry" => {
            s.outcome = format!(
                "work_unit_retry: WorkUnit {} を最初からやり直します（{}/{}）{retry_suffix}",
                wu.key, decision.updated.retries, max_retries
            );
        }
        // ADR-0090 D2: unit はクラスタ job を待つ（`blocked(cluster_jobs)`）。v2 の task は兄弟を止めず `advance` で
        // 進み、段階の unit を順に並べる v1 の task は task ごと待つ。
        "cluster_jobs" => {
            s.outcome = format!("{}（WorkUnit {}）", s.outcome, wu.key);
            if wu.phase.is_none() {
                s.trigger = Trigger::ClusterJobWait;
            }
        }
        // ADR-0072 D17 3.（Phase E4b 項目2）: worker の checkpoint/result.json が `plan_issue` を書いた。
        "plan_issue" => {
            s.outcome = format!(
                "question: WorkUnit {} が計画の問題を申告しました: {plan_issue}",
                wu.key
            );
        }
        _ => {}
    }
}

/// auto-leaf の測った回数が上限を超えた leaf を、continuation の代わりに `blocked(decision)` で止める
/// （task は `Continue{advance}`。この leaf を待つ unit は ready にしない）。
fn hold_for_auto_leaf(decision: &mut WuDecision) {
    decision.updated.status = WorkUnitStatus::Blocked;
    decision.updated.blocked_reason = Some(WorkUnitBlockedReason::Decision);
    decision.reason = AUTO_LEAF_BUDGET_REASON;
    decision.trigger = Trigger::Continue {
        why: ContinueWhy::Advance,
    };
    decision.plan_complete = false;
    decision.newly_ready.clear();
    decision.newly_blocked.clear();
}

/// merge の repair WU か（統合後の検査の repair `repair-<phase>-*` とは別）。
fn is_merge_repair(wu: &WorkUnitRow) -> bool {
    wu.kind == WorkUnitKind::Repair && wu.phase.is_some() && wu.key.starts_with("merge-")
}

/// ADR 2026-10-29-phase-integration-auto-repair D2: merge の repair WU が失敗した（再試行を使い切った・進まない・
/// 計画の問題を申告した）ら、replan せずにその WU を `cancelled` にして退かせ、統合 WU を `pending` に戻す（task は
/// `Continue{advance}`）。やり直した統合は同じ衝突でもう一度 repair WU を作り、上限（`MAX_MERGE_REPAIRS_PER_UNIT`）を
/// 超えたら理由を付けて統合の依頼にする（人の受信箱）。merge の repair WU でない・失敗でない決定は変えない。
fn retire_failed_merge_repair(wu: &WorkUnitRow, decision: &mut WuDecision) {
    if !is_merge_repair(wu) || !matches!(decision.reason, "failed" | "limit" | "plan_issue") {
        return;
    }
    let previous = decision.reason;
    decision.updated.status = WorkUnitStatus::Cancelled;
    decision.updated.blocked_reason = None;
    decision.reason = MERGE_REPAIR_FAILED_REASON;
    decision.trigger = Trigger::Continue {
        why: ContinueWhy::Advance,
    };
    decision.plan_complete = false;
    for row in decision
        .newly_blocked
        .iter_mut()
        .filter(|row| row.kind == WorkUnitKind::Integrate)
    {
        row.status = WorkUnitStatus::Pending;
        row.blocked_reason = None::<WorkUnitBlockedReason>;
        row.depends_on.retain(|d| d != &wu.key);
        row.spec.depends_on.retain(|d| d != &wu.key);
    }
    decision.outcome_override = Some(format!(
        "merge の repair WU {} が衝突を解けなかった（{previous}）。段の統合をやり直す（上限を超えたら統合の依頼として人に回す）",
        wu.key
    ));
}

/// integration repair を打ち切った後の task の trigger と outcome の文。`fallback` は打ち切りで task の branch を
/// repair の前の HEAD に戻せた（か、既にそこにある）か。戻せたら reviewer に同期していない HEAD を見せ、戻せなければ
/// 人に調べてもらう。
pub(crate) fn integration_repair_exhausted(key: &str, fallback: bool) -> (Trigger, String) {
    if fallback {
        (
            Trigger::WorkerDone,
            format!("integration repair {key} exhausted; review unsynced HEAD"),
        )
    } else {
        (
            Trigger::WorkerQuestion,
            format!("question: integration repair {key} needs manual inspection"),
        )
    }
}

/// [`settle_work_unit_failure`] が worker 完了の経路に返す、残りの仕事。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum WorkUnitFailureStep {
    /// trigger と outcome の文を決め終えた（自動 replan・plan_issue の hint・何も足さない）。
    Settled,
    /// 同じ失敗の自動 replan が進展なしに続いたので人に聞く（`stalled` は続いた回数。記録の log に使う）。
    Stalled { stalled: u32 },
    /// replan を使い切った後の WU の失敗（ADR-0079 付記「R6-1」D3）。worker 完了の経路が、木の節点なら
    /// `limit:max_replans` の決定の要求、木でない task なら人への質問にする（`why` は失敗の文、`used` は数えた replan）。
    AskExhausted { why: String, used: u32 },
}

/// D4 wu-failure: WU の失敗から自動 replan を起こすか、人に聞くか（[`replan_or_ask`]）。`limits` は worker 完了の
/// 経路が [`WorkUnitSettlement::failure`] の unit の key と失敗の署名で読んだ値。
pub(crate) fn settle_work_unit_failure(
    s: &mut WorkUnitSettlement,
    limits: ReplanLimits,
) -> WorkUnitFailureStep {
    let Some(f) = s.failure.clone() else {
        return WorkUnitFailureStep::Settled;
    };
    let why = s
        .outcome
        .strip_prefix("error(retryable=false): ")
        .unwrap_or(s.outcome.as_str())
        .to_string();
    match replan_or_ask(limits) {
        // ADR 2026-10-22-stalled-auto-replan D1 / D4: 同じ WU・同じ失敗の自動 replan が進展なしに続いたら、
        // `max_replans` に余りがあっても止めて人に聞く。
        ReplanOrAsk::Ask(AskReason::Stalled) => {
            s.trigger = Trigger::WorkerQuestion;
            s.outcome = format!(
                "question: {}",
                task_ops::plan_gate::replan_stalled_question(&f.key, limits.stalled, &why)
            );
            WorkUnitFailureStep::Stalled {
                stalled: limits.stalled,
            }
        }
        ReplanOrAsk::Replan => {
            let text = match f.reason {
                "failed" => format!("work unit {} failed{}", f.key, f.check_failure_suffix),
                "limit" => format!("work unit {} made no progress", f.key),
                _ => format!(
                    "work unit {} reported a plan issue: {}",
                    f.key, f.plan_issue
                ),
            };
            s.auto_replan = Some(Event::AutoReplanRequested {
                key: f.key,
                failure: f.failure,
                source: task_core::AutoReplanSource::WorkUnit,
            });
            s.trigger = Trigger::Continue {
                why: ContinueWhy::Replan,
            };
            s.outcome = format!("replan: {text}");
            WorkUnitFailureStep::Settled
        }
        // ADR-0079 付記「R6-1」D3: replan を使い切った後の WU の失敗で task を黙って `failed` にしない。
        ReplanOrAsk::Ask(_) if f.reason == "failed" => WorkUnitFailureStep::AskExhausted {
            why,
            used: limits.replans,
        },
        // ADR 2026-10-22-plan-issue-answer-replans D6: 同じ check での再開は同じ申告を繰り返し得るので、計画を
        // 直す答え方を質問に添える。
        ReplanOrAsk::Ask(_) if f.reason == "plan_issue" => {
            s.outcome.push_str(task_ops::gate::PLAN_ISSUE_REPLAN_HINT);
            WorkUnitFailureStep::Settled
        }
        ReplanOrAsk::Ask(_) => WorkUnitFailureStep::Settled,
    }
}

/// ADR 2026-11-21-cluster-job-wait-worker-decisions D1: クラスタ job の wait で終わった leaf の run が
/// `needed_before: self` の決定の要求を出した。WU の遷移（`blocked(cluster_jobs)`）と task の trigger は変えず、outcome の
/// 文の末尾に決定を待つことを足す（止めは job の終了による再開が持つ）。
fn note_cluster_wait_decisions(s: &mut WorkUnitSettlement, count: usize) {
    s.outcome = format!("{}。{}", s.outcome, super::waits_for_decisions(count));
}

/// ADR-0079 D7（Phase R3a）・ADR 2026-11-21-worker-decisions-fail-closed 付記 2026-11-21: leaf の worker が
/// `needed_before: self` の決定の要求を出した。worker 完了の経路は失敗の処理より先にこれを呼ぶ。どの遷移でも leaf を
/// `blocked(decision)` にし（それを待つ unit は ready にせず、失敗を伝播しない）、task を `Continue{advance}` にして、
/// WU の失敗（自動 replan・質問・replan の使い切りの決定）と integration repair の打ち切りを起こさない（1 つの leaf を
/// 止めるのは決定だけ）。行は `running` の行 `wu` を `blocked(decision)` にしたもので、この run の遷移の数え
/// （`continue` の continuation・`retry` の再試行）は動かさない（replay は `decision` の遷移で数えを動かさない。
/// 答えの後の run で同じ条件なら、そこで数えと上限が効く）。auto-leaf の上限の遷移（`auto_leaf_budget`）は理由と
/// continuation の数えを残す。質問で終わる提案（trigger が `WorkerQuestion`）なら質問の文を outcome に畳む（「止めた
/// 質問」。畳むのは self の止めだけで、他の unit の決定に指された unit の質問は畳まない。ADR-0079 付記 2026-12-09 1.）。
/// クラスタ job の wait の run（`cluster_jobs`）は [`note_cluster_wait_decisions`] だけ。
/// `count` は記録する worker の決定の要求の数（settlement に auto-leaf の上限の決定の要求があれば 1 件足して示す）。
pub(crate) fn hold_for_worker_decisions(
    s: &mut WorkUnitSettlement,
    wu: &WorkUnitRow,
    count: usize,
) {
    if s.parks_on_cluster_jobs() {
        note_cluster_wait_decisions(s, count);
        return;
    }
    let count = count + usize::from(s.auto_leaf_request.is_some());
    if let Some(decision) = s.decision.as_mut() {
        if decision.reason != AUTO_LEAF_BUDGET_REASON {
            let mut held = wu.clone();
            held.clear_lease();
            decision.updated = held;
            decision.reason = "decision";
        }
        decision.updated.status = WorkUnitStatus::Blocked;
        decision.updated.blocked_reason = Some(WorkUnitBlockedReason::Decision);
        decision.plan_complete = false;
        decision.newly_blocked.clear();
        decision.newly_ready.clear();
    }
    let question = matches!(s.trigger, Trigger::WorkerQuestion).then(|| {
        s.outcome
            .strip_prefix("question: ")
            .unwrap_or(s.outcome.as_str())
            .to_string()
    });
    s.trigger = Trigger::Continue {
        why: ContinueWhy::Advance,
    };
    s.failure = None;
    s.integration_repair_exhaust = None;
    s.auto_replan = None;
    s.outcome = format!(
        "decision: WorkUnit {} は人の決定を待ちます（決定の要求 {count} 件。ADR-0079 D7）",
        wu.key
    );
    if let Some(question) = question {
        s.outcome.push_str(&format!("。止めた質問: {question}"));
    }
}

impl WorkUnitSettlement {
    /// run の終わりの行き先が、他の unit の決定の待ち（ADR-0079 付記 2026-12-09 2.）で止める行き先（`ready`・`pending`・
    /// `done`・`needs_continuation`）か。`blocked(*)`・`failed`・`cancelled` は理由を保つ（戻る時点で規則を当てる）。
    pub(crate) fn may_hold_at_end(&self) -> bool {
        self.decision.as_ref().is_some_and(|d| {
            matches!(
                d.updated.status,
                WorkUnitStatus::Ready
                    | WorkUnitStatus::Pending
                    | WorkUnitStatus::Done
                    | WorkUnitStatus::NeedsContinuation
            )
        })
    }
}

/// ADR-0079 付記 2026-12-09 2.: 他の unit の open の決定に指された unit（判定は run の終わりの書き込みの transaction の中の
/// `task_ops::decision::hold::write_run_end`。付記 2026-12-10 3. の表の 14）の run の終わり。run は止めず（lease は run が終わってから外れる）、[`WorkUnitSettlement::may_hold_at_end`] の行き先を止める。
/// - `needs_continuation`: 遷移（`running` → `needs_continuation`、checkpoint の記録）はそのまま。`true` を返し、worker 完了の
///   経路が止めの遷移（`needs_continuation` → `blocked(decision)`）を同じ書き込みに積む（解放は `needs_continuation` に戻る）。
/// - `ready`・`pending`・`done`: self の止め（[`hold_for_worker_decisions`]）と同じ形で `running` の行 `wu` を `blocked(decision)`
///   にする（`done` は記録せず、昇格と依存の止めを書かず、`plan_complete` を偽に戻す）。解放は従来どおり `ready`・`pending`。
///
/// 状態だけを戻す run（harness_error・取り消し）は WU の行だけを止め、task の trigger と outcome の文は変えない。どの run でも
/// 止めに依る副作用の欄（統合の repair の打ち切り・WU の失敗・自動 replan）は消す（付記 2026-12-10 の副作用の順 (a)）。
/// self の止めの後に呼ぶ（self で止めた行は `blocked` なので変えない）。run の終わりは [`held_form`] で写しに当て、書き込みの
/// transaction の中の判定（`task_ops::decision::hold::write_run_end`）がどちらの形を書くかを選ぶ。
pub(crate) fn hold_for_other_decisions(s: &mut WorkUnitSettlement, wu: &WorkUnitRow) -> bool {
    if !s.may_hold_at_end() {
        return false;
    }
    let continuation = s
        .decision
        .as_ref()
        .is_some_and(|d| d.updated.status == WorkUnitStatus::NeedsContinuation);
    if let Some(decision) = s.decision.as_mut().filter(|_| !continuation) {
        let mut held = wu.clone();
        held.clear_lease();
        held.status = WorkUnitStatus::Blocked;
        held.blocked_reason = Some(WorkUnitBlockedReason::Decision);
        decision.updated = held;
        decision.reason = "decision";
        decision.plan_complete = false;
        decision.newly_blocked.clear();
        decision.newly_ready.clear();
    }
    (s.failure, s.integration_repair_exhaust, s.auto_replan) = (None, None, None);
    if !s.reset_only {
        s.trigger = Trigger::Continue {
            why: ContinueWhy::Advance,
        };
        s.outcome = format!(
            "decision: WorkUnit {} は他の unit の決定を待ちます（ADR-0079 付記 2026-12-09）",
            wu.key
        );
    }
    continuation
}

/// ADR-0079 付記（2026-12-10）3. の表の 14: run の終わりの止める形（`s` の写しに [`hold_for_other_decisions`] を当てた settlement と、
/// continuation を止めるか）を、書き込みの前に副作用なしで組む。行き先が止めうる状態でなければ `None`。
pub(crate) fn held_form(
    s: &WorkUnitSettlement,
    wu: &WorkUnitRow,
) -> Option<(WorkUnitSettlement, bool)> {
    let mut held = s.clone();
    let continuation = hold_for_other_decisions(&mut held, wu);
    s.may_hold_at_end().then_some((held, continuation))
}

/// ADR-0079 付記（2026-12-10）3. の表の 14: 止めない形 `free` と止める形 `held`（[`held_form`]）の WU の行と遷移（[`work_unit_transition`]）を、
/// 書き込みの 2 つの形（`task_ops::decision::hold::RunEndForms`）にする。`extra` は止めない形だけに積む event（`ClusterJobWaitStarted`・
/// `WorkUnitCommitted`。止めたら書かない）。WU の遷移が無ければ `None`。
pub(crate) fn run_end_forms(
    free: &WorkUnitSettlement,
    held: Option<&(WorkUnitSettlement, bool)>,
    from: WorkUnitStatus,
    run_id: &str,
    extra: Vec<Event>,
) -> Option<task_ops::decision::hold::RunEndForms> {
    let form = |s: &WorkUnitSettlement, continuation: bool| {
        let d = s.decision.as_ref()?;
        Some(work_unit_transition(
            d.updated.clone(),
            Some(from),
            d.reason,
            run_id,
            continuation,
        ))
    };
    let (row, mut events) = form(free, false)?;
    events.extend(extra);
    Some(task_ops::decision::hold::RunEndForms {
        free: (row, events),
        held: held.and_then(|(h, continuation)| form(h, *continuation)),
    })
}

/// WU の run の終わりの遷移の event（`from` → 行の状態、`reason`。`from` が無ければ行の状態）。`continuation_held`
/// （止める形で [`hold_for_other_decisions`] が `true` を返した。[`run_end_forms`]）なら、止めの遷移（`needs_continuation` → `blocked(decision)`）を同じ
/// 書き込みに積み、止めた行を返す（ADR-0079 付記 2026-12-09 2.。解放は止めの遷移の `from` の `needs_continuation` に戻る）。
pub(crate) fn work_unit_transition(
    row: WorkUnitRow,
    from: Option<WorkUnitStatus>,
    reason: &str,
    run_id: &str,
    continuation_held: bool,
) -> (WorkUnitRow, Vec<Event>) {
    let mut events = vec![Event::WorkUnitTransitioned {
        work_unit_id: row.id.clone(),
        key: row.key.clone(),
        from: from.unwrap_or(row.status),
        to: row.status,
        reason: reason.to_string(),
        run_id: Some(run_id.to_string()),
    }];
    if !continuation_held {
        return (row, events);
    }
    let (held, event) = task_ops::decision::hold::hold_row_by_run(&row, &row.updated_at, run_id);
    events.push(event);
    (held, events)
}

#[cfg(test)]
mod tests;
