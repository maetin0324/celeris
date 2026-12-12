//! ADR-0072 D6/D11/D12/D15（Phase E2）: WorkUnit の状態遷移の決定。
//!
//! 純粋関数（I/O は無い。ADR-0001 D2）。`dispatcher.rs` が「この run がどう終わったか」（[`RunEnd`]・
//! checkpoint・進捗）を渡すと、ここが「この WorkUnit と Task はどうなるか」（[`WuDecision`]）を返す。
//! 実際に store へ書き込む（`work_unit_transition` の呼び出し・トランザクション）のは `dispatcher.rs`
//! の責務のまま。

use task_core::execution::RunEnd;
use task_core::{
    Checkpoint, ContinueWhy, Trigger, WorkUnitBlockedReason, WorkUnitRow, WorkUnitStatus,
    checkpoint_shows_progress, dependents_to_block, newly_ready,
};

/// D18 の上限（呼び出し側が `[execution]` の設定または既定値から組み立てる）。
#[derive(Debug, Clone, Copy)]
pub struct WuLimits {
    /// `[execution] continuation_hard_limit`（暴走止め。最後の人の回答以降の continuation 回数）。
    pub continuation_hard_limit: u32,
    pub no_progress_limit: u32,
    pub max_retries: u32,
}

/// [`decide`] の結果。`dispatcher.rs` はこれを見て `work_unit_transition`（更新された WU の行 +
/// `WorkUnitTransitioned`）と、Task レベルの `Trigger` を適用する。
#[derive(Debug, Clone, PartialEq)]
pub struct WuDecision {
    /// この WU の新しい行（`status`・カウンタを更新済み）。
    pub updated: WorkUnitRow,
    /// `WorkUnitTransitioned.reason`（決定的な静的文字列）。
    pub reason: &'static str,
    /// Task レベルの trigger。
    pub trigger: Trigger,
    /// `WorkerFinished.outcome` に付け足す接頭辞・文言（D12 の `"work unit <key> failed: "` 等。
    /// 無ければ `None` で、呼び出し側は通常どおりの `outcome_str` を使う）。
    pub outcome_override: Option<String>,
    /// D15: 失敗の伝播で `blocked(dependency_failed)` にする、他の WU の新しい行。
    pub newly_blocked: Vec<WorkUnitRow>,
    /// D15: この WU が `done` になったことで `pending → ready` に上がる、他の WU の新しい行。
    pub newly_ready: Vec<WorkUnitRow>,
    /// 計画の中で、この決定の後に非終端（有効）の WU がもう無い（＝ Task を完了させてよい）。
    pub plan_complete: bool,
}

/// D9/D18: continuation（予算切れ・yield）の判定に要る、checkpoint 周りの入力をまとめたもの。
#[derive(Debug, Clone, Copy, Default)]
pub struct ContinuationInputs<'a> {
    /// D8 で合成した確定値（`end.is_continuable()` のときだけ `Some`）。
    pub checkpoint: Option<&'a Checkpoint>,
    /// この WU の直前の checkpoint（進捗判定用。無ければ `None`）。
    pub prev_checkpoint: Option<&'a Checkpoint>,
    pub no_progress_before: u32,
    /// 最後の `answer` 以降のこの WU の continuation 回数（固い上限の判定用）。
    pub continuations_since_answer: u32,
    /// 最後の `answer` 以降で進捗ありだった checkpoint の数（固い上限の質問文用）。
    pub progress_checkpoints: u32,
}

/// 固い上限の質問文に示す進捗（2026-10-20-continuation-limit-by-progress D3）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContinuationFacts {
    /// 最後の回答以降の continuation 回数。
    pub continuations: u32,
    /// そのうち進捗ありだった checkpoint の数。
    pub progress_checkpoints: u32,
    /// `(commit 数, base 7 文字, head 7 文字)`。`repo_state` が無ければ `None`。
    pub commits: Option<(u64, String, String)>,
    /// 今回の checkpoint の変更 file 数。
    pub files_changed: usize,
}

impl ContinuationFacts {
    pub fn new(continuations: u32, progress_checkpoints: u32, checkpoint: &Checkpoint) -> Self {
        let short = |s: &str| s.chars().take(7).collect::<String>();
        Self {
            continuations,
            progress_checkpoints,
            commits: checkpoint
                .repo_state
                .as_ref()
                .map(|r| (r.ahead, short(&r.base), short(&r.head))),
            files_changed: checkpoint.files_changed.len(),
        }
    }
}

/// 固い上限に達したときの質問文（task は `key = None`、WU は `Some(key)`）。上限に達した事実と進捗を数で示す。
pub fn continuation_cap_question(
    key: Option<&str>,
    limit: u32,
    facts: &ContinuationFacts,
) -> String {
    let subject = match key {
        Some(k) => format!("WorkUnit {k} の"),
        None => String::new(),
    };
    let commits = match &facts.commits {
        Some((n, base, head)) => format!("commit {n} 件（{base}..{head}）"),
        None => "commit 不明".to_string(),
    };
    format!(
        "question: {subject}continuation の上限（continuation_hard_limit = {limit} 回）に達しました。進捗は続いています: 前回の回答以降 continuation {} 回、うち進捗あり {} 回、{commits}、変更 file {} 件。続ける（上限まで再び数える）／分割し直す（replan）／中止のいずれかを選んでください。",
        facts.continuations, facts.progress_checkpoints, facts.files_changed
    )
}

/// 進捗なしが `no_progress_limit` 回続いたときの質問文（task は `key = None`、WU は `Some(key)`）。
pub fn no_progress_question(key: Option<&str>, no_progress: u32, continuations: u32) -> String {
    let subject = match key {
        Some(k) => format!("WorkUnit {k} が"),
        None => "実行が".to_string(),
    };
    format!(
        "question: {subject}進みません（進捗なしが {no_progress} 回続きました。continuation {continuations} 回）。予算を増やして続ける／分割し直す（replan）／中止のいずれかを選んでください。"
    )
}

/// ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D8: atomic task の run が戦略の文書の検査で承認の
/// 要求を返され、task の retry（`max_retries`）を使い切ったときの質問文。`attempts` は task の retry の回数（返しの run は
/// それぞれ 1 つ使う。他の retryable の失敗も同じ数えに入る）、`returned` は返した理由。
pub fn returned_cap_question(attempts: u32, max_retries: u32, returned: &[String]) -> String {
    format!(
        "question: 戦略の文書の検査で承認の要求が受け付けられず、書き手に返した run が task の retry の上限（max_retries = {max_retries} 回）を使い切りました（retry {attempts} 回）。返した理由: {}。書き手は出す前に `celerisctl strategy check <file>` を exit 0 まで通してください。書き直しを続ける（答えると次の run が同じ版を書き直し、また返されれば再び聞きます）／分割し直す（replan）／中止のいずれかを選んでください。",
        returned.join("; ")
    )
}

/// D6: この WU の run が `end` で終わったとき、WU と Task がどうなるかを決める。
///
/// - `wu` は「いま `running` の WU」の現在の行（呼び出し側が `status = Running` であることを保証する）。
/// - `all_units` はこの Task の全 WU（`wu` 自身を含む。伝播・完了判定に使う）。
/// - `continuation` は D8/D18 の checkpoint 周りの入力（[`ContinuationInputs`]）。
/// - `limits` は D18 の上限。
pub fn decide(
    end: RunEnd,
    run_id: &str,
    wu: &WorkUnitRow,
    all_units: &[WorkUnitRow],
    continuation_inputs: ContinuationInputs<'_>,
    limits: WuLimits,
) -> WuDecision {
    // ADR-0072 D17 3.（Phase E4b 項目2）: `end` の種類に関わらず、合成した checkpoint が
    // `plan_issue` を持っていれば最優先する（continuation の判定より前）。checkpoint はいまのところ
    // `end.is_continuable()`（Yielded/BudgetExhausted）のときだけ合成される（D8/E2b の制約）ので、
    // 実際にこの分岐に入るのはその 2 つの終わり方だけ。
    if continuation_inputs
        .checkpoint
        .is_some_and(|cp| cp.plan_issue.is_some())
    {
        return blocked(wu, WorkUnitBlockedReason::PlanIssue);
    }
    match end {
        RunEnd::Completed => complete(wu, run_id, all_units),
        RunEnd::Yielded | RunEnd::BudgetExhausted { .. } => {
            continuation(wu, continuation_inputs, limits)
        }
        RunEnd::Question => blocked(wu, WorkUnitBlockedReason::Question),
        RunEnd::Failed { retryable } => failed(wu, all_units, retryable, limits.max_retries),
        // ADR-0072 D6 表: harness_error は「ready、checkpoint があれば needs_continuation」。
        // checkpoint はこの分類では合成していない（`end.is_continuable()` が false のため）ので、
        // E2 では単純に ready へ戻す（`retries` は数えない。既存の Requeue/InfraRequeue の
        // カウンタが別に効く）。
        RunEnd::HarnessError { .. } | RunEnd::Cancelled => reset_to_ready(wu),
        // ADR-0090 D2: クラスタ job の終了待ち。unit は `blocked(cluster_jobs)`（continuation・retry に数えない）で、
        // task は `advance`（v2 は兄弟を止めない。v1 は呼び出し側が `ClusterJobWait` に差し替える）。
        RunEnd::Waiting => cluster_jobs_wait(wu),
    }
}

fn cluster_jobs_wait(wu: &WorkUnitRow) -> WuDecision {
    let mut updated = now_wu(wu.clone(), WorkUnitStatus::Blocked);
    updated.blocked_reason = Some(WorkUnitBlockedReason::ClusterJobs);
    WuDecision {
        updated,
        reason: "cluster_jobs",
        trigger: Trigger::Continue {
            why: ContinueWhy::Advance,
        },
        outcome_override: None,
        newly_blocked: Vec::new(),
        newly_ready: Vec::new(),
        plan_complete: false,
    }
}

fn now_wu(mut wu: WorkUnitRow, status: WorkUnitStatus) -> WorkUnitRow {
    wu.status = status;
    // ADR-0074 D1.5（Phase F2）: `running` を離れたら WU の lease を外す（v1 では常に空のまま）。
    if status != WorkUnitStatus::Running {
        wu.clear_lease();
    }
    if status != WorkUnitStatus::Blocked {
        wu.blocked_reason = None;
    }
    wu
}

fn complete(wu: &WorkUnitRow, run_id: &str, all_units: &[WorkUnitRow]) -> WuDecision {
    let mut updated = now_wu(wu.clone(), WorkUnitStatus::Done);
    updated.last_run_id = Some(run_id.to_string());

    // D15: この WU が done になったので、`all_units` を仮に更新した上で依存の解決と完了判定を行う。
    let mut projected: Vec<WorkUnitRow> = all_units
        .iter()
        .map(|u| {
            if u.id == wu.id {
                updated.clone()
            } else {
                u.clone()
            }
        })
        .collect();
    let ready_ids = newly_ready(&projected);
    let mut ready_rows = Vec::new();
    for u in projected.iter_mut() {
        if ready_ids.contains(&u.id) {
            u.status = WorkUnitStatus::Ready;
            ready_rows.push(u.clone());
        }
    }

    // ADR-0079 付記「R7-9」D3: 統合済みの段階に統合されていない unit が残っていれば完了にしない（`Continue{advance}`。
    // 次の dispatch の gate がその段階の統合 WU を `pending` に戻して統合を走らせる）。
    let plan_complete = projected
        .iter()
        .filter(|u| u.status.is_active())
        .all(|u| u.status == WorkUnitStatus::Done)
        && task_core::stale_stage_integrations(&projected).is_empty();

    WuDecision {
        updated,
        reason: "completed",
        trigger: if plan_complete {
            Trigger::WorkerDone
        } else {
            Trigger::Continue {
                why: ContinueWhy::Advance,
            }
        },
        outcome_override: None,
        newly_blocked: Vec::new(),
        newly_ready: ready_rows,
        plan_complete,
    }
}

fn continuation(wu: &WorkUnitRow, inputs: ContinuationInputs<'_>, limits: WuLimits) -> WuDecision {
    let checkpoint = inputs.checkpoint.expect(
        "continuation() is only called when RunEnd::is_continuable(); a checkpoint was merged",
    );
    let progressed = checkpoint_shows_progress(inputs.prev_checkpoint, checkpoint);
    let no_progress = if progressed {
        0
    } else {
        inputs.no_progress_before + 1
    };

    // 2026-10-20-continuation-limit-by-progress D2: 進捗なしの連続（先に見る）と固い上限だけで人に聞く。
    if no_progress >= limits.no_progress_limit {
        let mut updated = now_wu(wu.clone(), WorkUnitStatus::Blocked);
        updated.blocked_reason = Some(WorkUnitBlockedReason::Limit);
        return WuDecision {
            updated,
            reason: "limit",
            trigger: Trigger::WorkerQuestion,
            outcome_override: Some(no_progress_question(
                Some(&wu.key),
                no_progress,
                inputs.continuations_since_answer,
            )),
            newly_blocked: Vec::new(),
            newly_ready: Vec::new(),
            plan_complete: false,
        };
    }
    if inputs.continuations_since_answer >= limits.continuation_hard_limit {
        let mut updated = now_wu(wu.clone(), WorkUnitStatus::Blocked);
        updated.blocked_reason = Some(WorkUnitBlockedReason::ContinuationCap);
        let facts = ContinuationFacts::new(
            inputs.continuations_since_answer,
            inputs.progress_checkpoints,
            checkpoint,
        );
        return WuDecision {
            updated,
            reason: "continuation_cap",
            trigger: Trigger::WorkerQuestion,
            outcome_override: Some(continuation_cap_question(
                Some(&wu.key),
                limits.continuation_hard_limit,
                &facts,
            )),
            newly_blocked: Vec::new(),
            newly_ready: Vec::new(),
            plan_complete: false,
        };
    }

    let mut updated = now_wu(wu.clone(), WorkUnitStatus::NeedsContinuation);
    updated.continuations += 1;
    WuDecision {
        updated,
        reason: "continue",
        trigger: Trigger::Continue {
            why: ContinueWhy::Continue,
        },
        outcome_override: None,
        newly_blocked: Vec::new(),
        newly_ready: Vec::new(),
        plan_complete: false,
    }
}

fn blocked(wu: &WorkUnitRow, reason: WorkUnitBlockedReason) -> WuDecision {
    let mut updated = now_wu(wu.clone(), WorkUnitStatus::Blocked);
    updated.blocked_reason = Some(reason);
    WuDecision {
        updated,
        reason: reason.as_str(),
        trigger: Trigger::WorkerQuestion,
        outcome_override: None,
        newly_blocked: Vec::new(),
        newly_ready: Vec::new(),
        plan_complete: false,
    }
}

fn reset_to_ready(wu: &WorkUnitRow) -> WuDecision {
    let updated = now_wu(wu.clone(), WorkUnitStatus::Ready);
    WuDecision {
        updated,
        reason: "harness_error",
        // Task レベルの trigger は呼び出し側（dispatcher.rs）が Requeue/InfraRequeue/WorkerError の
        // 既存の分類のまま使う。ここでは WU の状態だけを決める（`trigger` はダミーで上書きされる）。
        trigger: Trigger::Requeue,
        outcome_override: None,
        newly_blocked: Vec::new(),
        newly_ready: Vec::new(),
        plan_complete: false,
    }
}

/// D11 の retry の上限: WU `wu` にまだ retry の余地があるか（`retries` が `max_retries` 未満）。[`failed`] と、WU の check の
/// health だけの不合格を上限の使い切りで止める `health_review::check_item`（ADR 2026-11-08-health-enforcement-loop D4.4）が
/// 共に呼ぶ（上限の判定はここだけに置く）。`max_retries` は呼び出し側が [`WuLimits::max_retries`] に渡す値
/// （`task.budget.max_retries`）。
pub(crate) fn retries_remain(wu: &WorkUnitRow, max_retries: u32) -> bool {
    wu.retries < max_retries
}

/// D12 の 3 / D11 の retry: WU が失敗したとき、retry の余地があれば `ready` に戻し（retries+1）、
/// 無ければ `failed` にして依存先を `blocked(dependency_failed)` にする（E2 に planner は無いので
/// replan できず、Task は `WorkerError{retryable:false}` で `failed` にする。D12）。`max_retries` は [`WuLimits::max_retries`]。
/// ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D7 の leaf の返し（`run_settlement::return_to_writer`）も
/// `retryable = true` で同じ数えに乗る。
pub(crate) fn failed(
    wu: &WorkUnitRow,
    all_units: &[WorkUnitRow],
    retryable: bool,
    max_retries: u32,
) -> WuDecision {
    if retryable && retries_remain(wu, max_retries) {
        let mut updated = now_wu(wu.clone(), WorkUnitStatus::Ready);
        updated.retries += 1;
        return WuDecision {
            updated,
            reason: "retry",
            trigger: Trigger::Continue {
                why: ContinueWhy::WorkUnitRetry,
            },
            outcome_override: None,
            newly_blocked: Vec::new(),
            newly_ready: Vec::new(),
            plan_complete: false,
        };
    }

    let updated = now_wu(wu.clone(), WorkUnitStatus::Failed);
    let mut projected: Vec<WorkUnitRow> = all_units
        .iter()
        .map(|u| {
            if u.id == wu.id {
                updated.clone()
            } else {
                u.clone()
            }
        })
        .collect();
    let blocked_ids = dependents_to_block(&projected, &wu.key);
    let mut blocked_rows = Vec::new();
    for u in projected.iter_mut() {
        if blocked_ids.contains(&u.id) {
            u.status = WorkUnitStatus::Blocked;
            u.blocked_reason = Some(WorkUnitBlockedReason::DependencyFailed);
            blocked_rows.push(u.clone());
        }
    }
    WuDecision {
        updated,
        reason: "failed",
        trigger: Trigger::WorkerError { retryable: false },
        outcome_override: Some(format!("work unit {} failed", wu.key)),
        newly_blocked: blocked_rows,
        newly_ready: Vec::new(),
        plan_complete: false,
    }
}

/// ADR-0074 D1.6（Phase F2b）: v2 の WU の run が終わって WU の行を書いた後（`units` はその後の
/// 全行）、Task をどうするか。純粋関数（`dispatcher.rs` がこれを見て遷移・統合を行う）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhaseSettle {
    /// 同じ Task の他の WU の run（または統合）が走っている。Task は遷移しない（兄弟は止めない）。
    Wait,
    /// 現在の工程に起こせる WU がある（走っているものは無い）。`Continue{advance}`（今と同じ）。
    Advance,
    /// 現在の工程の WU がすべて done。この統合 WU（id）を走らせる（Task は遷移しない）。
    Integrate(String),
    /// 現在の工程に `blocked(question)` の WU（id）がある。`WorkerQuestion`。
    Question(String),
    /// 現在の工程に failed / `blocked(limit|plan_issue|dependency_failed)` の WU（id）がある。
    /// replan できれば `Continue{replan}`、できなければ D12。
    Failure(String),
    /// 有効な WU がすべて done（最後の工程の統合まで済んだ）。`WorkerDone`。
    AllDone,
}

/// ADR-0074 D1.6: [`PhaseSettle`] を決める。
///
/// - 走っている WU（`running`。統合 WU を含む）があれば `Wait`（in-flight が 0 になってから決める）。
/// - 現在の工程（有効で終端でない行のうち `seq` 最小の行の工程。`runnable_work_units` と同じ）で、
///   question → 起こせる WU → 失敗（failed を先に、次に limit / plan_issue / dependency_failed）→
///   統合の順に見る。人の入力（question）を先にするのは、replan で質問を捨てないため。
/// - ADR-0134 D2: 同じ段に `Ready`/`NeedsContinuation` の非統合 WU があれば、止まった unit より先に
///   `Advance` で走らせる（replan が足した葉が、daemon の止まった repair WU より先に走る）。それが尽きても
///   失敗・止まった unit が残れば `Failure`。
pub fn settle_phase(units: &[WorkUnitRow]) -> PhaseSettle {
    let active: Vec<&WorkUnitRow> = units.iter().filter(|u| u.status.is_active()).collect();
    // ADR-0079 D5（Phase R1b）: kind task の unit の `running` は子 task が走っていることの写しで、この
    // Task の run ではない（親は lease を持たずに待つ）。in-flight には数えない。
    if active
        .iter()
        .any(|u| u.status == WorkUnitStatus::Running && u.kind != task_core::WorkUnitKind::Task)
    {
        return PhaseSettle::Wait;
    }
    let in_play: Vec<&WorkUnitRow> = active
        .iter()
        .copied()
        .filter(|u| !u.status.is_terminal())
        .collect();
    let Some(current) = in_play.iter().min_by_key(|u| u.seq) else {
        // ADR-0079 付記「R7-9」D3: 統合済みの段階に統合 WU の依存に無い unit（統合の後に足された unit）が残って
        // いれば完了ではない。gate（`wu_dispatch_gate`）がその統合 WU を開き直すので、通常の経路に戻す。
        if !task_core::stale_stage_integrations(units).is_empty() {
            return PhaseSettle::Advance;
        }
        return PhaseSettle::AllDone;
    };
    let phase = current.phase.clone();
    let mut in_phase: Vec<&WorkUnitRow> = in_play
        .iter()
        .copied()
        .filter(|u| u.phase == phase)
        .collect();
    in_phase.sort_by_key(|u| u.seq);
    if let Some(q) = in_phase.iter().find(|u| {
        u.status == WorkUnitStatus::Blocked
            && matches!(
                u.blocked_reason,
                Some(WorkUnitBlockedReason::Question)
                    | Some(WorkUnitBlockedReason::ContinuationCap)
            )
    }) {
        return PhaseSettle::Question(q.id.clone());
    }
    // ADR-0134 D2: 進められる葉が先（失敗した unit に依存する葉は pending / blocked(dependency_failed)
    // なのでここに当たらず、失敗を飛ばして下流を走らせることは無い）。
    if in_phase.iter().any(|u| {
        u.kind != task_core::WorkUnitKind::Integrate
            && matches!(
                u.status,
                WorkUnitStatus::Ready | WorkUnitStatus::NeedsContinuation
            )
    }) {
        return PhaseSettle::Advance;
    }
    if let Some(f) = in_phase
        .iter()
        .find(|u| u.status == WorkUnitStatus::Failed)
        .or_else(|| {
            in_phase.iter().find(|u| {
                u.status == WorkUnitStatus::Blocked
                    && matches!(
                        u.blocked_reason,
                        Some(WorkUnitBlockedReason::Limit)
                            | Some(WorkUnitBlockedReason::PlanIssue)
                            | Some(WorkUnitBlockedReason::DependencyFailed)
                    )
            })
        })
    {
        return PhaseSettle::Failure(f.id.clone());
    }
    let phase_done = active
        .iter()
        .filter(|u| u.phase == phase && u.kind != task_core::WorkUnitKind::Integrate)
        .all(|u| u.status == WorkUnitStatus::Done);
    if phase_done
        && let Some(integ) = in_phase.iter().find(|u| {
            u.kind == task_core::WorkUnitKind::Integrate
                && matches!(u.status, WorkUnitStatus::Pending | WorkUnitStatus::Ready)
        })
    {
        return PhaseSettle::Integrate(integ.id.clone());
    }
    // ここに来るのは「pending だけが残り、依存も統合も進められない」一瞬の不整合だけ（通常の
    // 経路に戻して gate に任せる）。
    PhaseSettle::Advance
}

/// ADR-0134 D2: `settle_phase` が `Advance` を返したときに起こす WU（`task_core::runnable_work_units` の
/// 段の内側の版）。現在の段の非統合・非 task の unit から、`needs_continuation` を先に、次に `ready` を
/// `seq` 順で `limit - in_flight` 件まで返す。同じ段の `failed`・`blocked(limit|plan_issue|dependency_failed)`
/// は待たない（`settle_phase` の D2 と同じ順序。待つと `Advance` なのに何も起こせず止まる）。
/// `blocked(question)` があるときだけ、新しい（`ready` の）unit を起こさない（人の入力が最優先）。
pub fn runnable_in_phase(units: &[WorkUnitRow], in_flight: usize, limit: usize) -> Vec<String> {
    let slots = limit.saturating_sub(in_flight);
    if slots == 0 {
        return Vec::new();
    }
    let in_play: Vec<&WorkUnitRow> = units.iter().filter(|u| !u.status.is_terminal()).collect();
    let Some(current) = in_play.iter().min_by_key(|u| u.seq) else {
        return Vec::new();
    };
    let phase = current.phase.clone();
    let in_phase: Vec<&WorkUnitRow> = in_play
        .into_iter()
        .filter(|u| u.phase == phase)
        .filter(|u| {
            u.kind != task_core::WorkUnitKind::Integrate && u.kind != task_core::WorkUnitKind::Task
        })
        .collect();
    let question = in_phase.iter().any(|u| {
        u.status == WorkUnitStatus::Blocked
            && matches!(
                u.blocked_reason,
                Some(WorkUnitBlockedReason::Question)
                    | Some(WorkUnitBlockedReason::ContinuationCap)
            )
    });
    let mut candidates: Vec<&WorkUnitRow> = in_phase
        .iter()
        .copied()
        .filter(|u| u.status == WorkUnitStatus::NeedsContinuation)
        .collect();
    candidates.sort_by_key(|u| u.seq);
    if !question {
        let mut ready: Vec<&WorkUnitRow> = in_phase
            .iter()
            .copied()
            .filter(|u| u.status == WorkUnitStatus::Ready)
            .collect();
        ready.sort_by_key(|u| u.seq);
        candidates.extend(ready);
    }
    candidates
        .into_iter()
        .take(slots)
        .map(|u| u.id.clone())
        .collect()
}

/// D18: 人の回答（`Trigger::Answer`）で `blocked` の WU を再開する（窓は 0 に戻す。D18「回答の時点
/// から数え直す」）。`blocked_reason = Limit` なら `needs_continuation`（continuation の続き）、
/// `Question` なら `ready`（最初から）に戻す。`DependencyFailed` は人の回答では戻らない（依存先の
/// 計画が直らない限り解消しない。E2 には該当しない: E2 の失敗した Task は即 `failed` になる）。
pub fn resume_after_answer(wu: &WorkUnitRow) -> WorkUnitRow {
    match wu.blocked_reason {
        Some(WorkUnitBlockedReason::Limit) | Some(WorkUnitBlockedReason::ContinuationCap) => {
            now_wu(wu.clone(), WorkUnitStatus::NeedsContinuation)
        }
        _ => now_wu(wu.clone(), WorkUnitStatus::Ready),
    }
}

#[cfg(test)]
mod tests;
