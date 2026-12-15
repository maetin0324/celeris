//! タスク状態機械の純粋関数。DESIGN.md / ADR-0002 D2,D3,D8 で定義された
//! 遷移規則をそのまま実装する。I/O・時計・乱数は一切使わない（ADR-0001 D2）。

use crate::model::{Event, KeptDependent, KeptReason, RestoredDependent, Status, TaskId, TaskKind};

/// `transition` の入力となる現在状態のスナップショット。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateView {
    pub kind: TaskKind,
    pub status: Status,
    pub attempts: u32,
    pub max_retries: u32,
}

/// タスクの状態遷移を駆動するトリガー。
///
/// ADR-0074 D2.2（Phase F3 途中確認）: `PhaseGate` が `String` を持つため `Copy` は外した
/// （導入前は全 variant が `Copy` だった。呼び出し側は値渡しのままなので影響は無い）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trigger {
    Accept,
    Dispatch,
    WorkerDone,
    WorkerQuestion,
    WorkerError {
        retryable: bool,
    },
    LeaseExpired,
    ReviewPass,
    ReviewFail,
    /// ADR 2026-12-15-reviewer-not-judged-no-worker-rerun D1: 最終 review の不合格が reviewer の判定できなかった
    /// （`reviewer infra failure ×N`）だけで、task を rereview できる。attempts が残っていても `Reviewing → Failed`
    /// （worker run を起こさない）、attempts + 1（`ReviewFail` で failed になる値と同じ。rereview が 1 戻す）。
    /// `Outcome::reason` は `"review_fail"`（`name()` は `"review_not_judged"`）。
    ReviewNotJudged,
    Answer,
    Approve,
    Reject,
    Cancel,
    /// 供給側失敗（レート制限・認証失敗・枯渇・起動失敗）: `running → ready`、attempts 据え置き（ADR-0010 D1, P-21）。
    Requeue,
    /// 先行タスクが `failed`/`cancelled` になった後続: 非終端 → `cancelled`（ADR-0010 D1, P-9）。
    DependencyFailed,
    /// ADR 2026-11-08-health-enforcement-loop D7（P-9）: `DependencyFailed` で cancel された後続を、依存先の
    /// reopen（終端から終端でない状態への遷移）で戻す。`cancelled → ready`、cancel の前が `draft`
    /// （人がまだ受け入れていない）なら `cancelled → draft`。attempts 据え置き、`reason = "dependency_reopened"`。
    /// 対象の判定は `dependency_reopen_trigger`（呼ぶのは `SqliteStore::cascade_after_transition_tx` だけ）。
    DependencyReopened {
        draft: bool,
    },
    /// 委譲した子が全て終端になり、集約 run を行う親: `reviewing → ready`、attempts 据え置き（ADR-0016 D3 / M1）。
    Aggregate,
    /// 委譲した子が失敗した親（ADR-0021 D1）: やり直せるなら `reviewing → ready`（attempts 消費）、
    /// やり直せないなら `reviewing → blocked`（人間の判断待ち）。**`failed` にはしない**。
    ChildFailed,
    /// ADR-0044 D2（Phase 53）: 人のコメントによる割り込み。`running`/`reviewing → ready`、
    /// attempts は据え置き（人が口を出しただけで試行を 1 回使わせない）。`Outcome::reason` は
    /// **`"comment"`**（`name()` の `"interrupt"` とは別。ADR-0044 D2 の表がそう書いている）。
    Interrupt,
    /// ADR-0044 D2（Phase 53）: 終端のタスクの再開（`POST /tasks/{id}/reopen`）。
    /// `done`/`failed → ready`、attempts は 0 に戻す。`cancelled` は再開しない（worktree が無い）。
    Reopen,
    /// ADR-0051: 完了成果の再レビュー（実装runを再実行しない）。
    Rereview,
    /// ADR-0044 D6（Phase 55）: 案件の中止による連鎖。遷移は `Cancel` と同じ（非終端 → `cancelled`、
    /// attempts 据え置き）で、`Event::Transitioned.reason` だけが `"project_cancelled"` になる
    /// （タイムラインで「自分が止めたのか、案件ごと止まったのか」が読めるように）。
    ProjectCancelled,
    /// ADR-0044 D6（Phase 55）: 途中目標の中止による連鎖。理由は `"milestone_cancelled"`。
    MilestoneCancelled,
    /// ADR-0079 D4 / §7 R1b: 木の親 task が中止（または失敗）で終わったことによる、子 task（とその
    /// subtree）の連鎖の中止。遷移は `Cancel` と同じで、理由は `"parent_cancelled"`。
    ParentCancelled,
    /// ADR-0046 D5（Phase 59）: 担当が決まらない（matching の候補が 1 つも無い）タスク:
    /// `ready → blocked`、attempts 据え置き。人が組織を直すか担当を指定したら `Answer` で再開する
    /// （ADR-0021 の質問経路と同じ出口）。
    Unroutable,
    /// ADR-0070 D3（Phase 116）: インフラ都合の失敗（lease 失効・切替中断・result.json 不在・
    /// セッション再開拒否・レート制限・DB busy）: `running → ready`、attempts 据え置き
    /// （`Requeue` と同じ形だが、`consecutive_infra_requeues` という別のカウンタで数える。
    /// `[dispatch] max_infra_retries` に達したら `WorkerError{retryable:false}` で打ち切る）。
    InfraRequeue,
    /// ADR-0072 D6/D11（Phase E1）: `running → ready`、attempts 据え置き。`why` は E1 では常に
    /// `Continue`（予算切れ・yield の続き）。`why` ごとに `reason` の文字列が変わる（`ContinueWhy::name`）。
    /// `advance`/`work_unit_retry`/`planned`/`replan` は E2 以降の配線先。
    Continue {
        why: crate::execution::ContinueWhy,
    },
    /// ADR-0072 D16（Phase E4）: 最終レビューの修復できる不合格（D16 の分類表、repair の上限内）。
    /// `Reviewing → Ready`、attempts は据え置き（同じ `Event::Transitioned{reason:"review_repair"}`
    /// のトランザクションで、呼び出し側〈`task_ops::execution`〉が repair の WorkUnit を作る）。
    ReviewRepair,
    /// ADR 2026-11-08-health-enforcement-loop D3.4・D4.3・D4.4: 最終レビューの不合格を repair にも `ReviewFail` にも
    /// せず人に聞く（health の Error・Unavailable、同じ指摘の往復、health の修復の上限の使い切り）。`Reviewing → Blocked`、
    /// attempts は据え置き（`retry_or_fail` を通さない。再実行・replan・review_rework に進めない）、
    /// `reason = "review_blocked"`。再開は既存の `Answer`（comment・answer）。
    ReviewBlocked,
    /// ADR 2026-11-14-review-verdict-after-plan-reopen D3: 最終 review の間に replan・repair が計画を開き直した（有効な計画に
    /// 走らせる unit が残る）ので、旧い判定を捨てて新しい版の unit を走らせる。`Reviewing → Ready`、attempts は据え置き
    /// （review の不合格ではないので `retry_policy` の試行に数えない）、`reason = "review_plan_reopened"`。
    ReviewPlanReopened,
    /// ADR-0074 D2.2（Phase F3 途中確認）: 停止点の工程の統合の後。`Running → Blocked`、
    /// `reason = "awaiting_human"`、attempts 不変。`phase` はどの工程の後かを運ぶだけ
    /// （遷移そのものの判定には使わない）。
    PhaseGate {
        phase: String,
    },
    /// ADR-0074 D2.2/D2.4: 人の「続ける」/「replan」。`Blocked → Ready`、
    /// `reason = "phase_continue"` / `"phase_replan"`、attempts 不変。
    PhaseResume {
        mode: crate::pause::PhaseResumeMode,
    },
    /// ADR-0080 D4: browser の人待ち（登録・承認）を保存した。`Running → Blocked`、attempts 不変。
    /// `reason` は `"waiting_for_auth"` / `"waiting_for_approval"`（`approval` で分ける）。
    BrowserWait {
        approval: bool,
    },
    /// ADR-0080 D4: 専用の browser 操作（登録完了・承認）で wait を一度だけ解決した。
    /// `Blocked → Ready`、attempts 不変、`reason = "browser_resume"`。
    BrowserResume,
    /// ADR-0080 D4: 拒否・wait の期限切れ。`Blocked → Failed`（自動 retry なし）、attempts 不変。
    /// `reason` は固定の `"browser_wait_expired"` / `"approval_denied"`。
    BrowserFail {
        expired: bool,
    },
    /// ADR-0079 D8（Phase R3b）: root の /3 の計画が人の承認を要する（決定を含む / `review: human` の段階 /
    /// 上限に近い）。計画の採用の直後に `Running → Blocked`、`reason = "awaiting_plan_approval"`、attempts 不変
    /// （`PhaseGate` と同じ形）。再開は `PhaseResume{PlanApprove | PlanReplan}`、取り下げは `Cancel`。
    PlanGate {
        plan_id: String,
    },
    /// ADR-0074「F5-fix8 実装時の明確化」: 計画の unit がすべて終わっている（unit が 1 つも無い場合を含む）
    /// のに `ready` のままの Task を、run を起こさずに最終レビューへ進める。採用した計画（replan で何も
    /// 足さなかった版を含む）がまだ最終レビューを受けていないときだけ dispatcher が使う。
    /// `Ready → Reviewing`（Execute kind のみ）、`reason = "plan_complete"`、attempts 不変。
    PlanComplete,
    /// ADR-0090 D2: worker の run が `result.json` の `wait`（クラスタ job の終了待ち）で終わった
    /// （または v2 の工程に起こせる unit が無く、job を待つ unit だけが残った）。`Running → Blocked`、
    /// attempts 不変、`reason = "waiting_for_cluster_jobs"`。lease を解放する（provider の枠・account を持たない）。
    ClusterJobWait,
    /// ADR-0090 D2: 待っていた job がすべて終わった（daemon の poll）。`Blocked → Ready`、attempts 不変、
    /// `reason = "cluster_job_resume"`。次の run は continuation（前置きに job の最終状態と終了コード）。
    ClusterJobResume,
    /// ADR 2026-10-08-browser-prod-enablement D2: browser の前提（適合台帳・task policy）が無いので
    /// dispatch の前に止めた（`Ready → Blocked`）、または worker が台帳由来の失敗を返した
    /// （`Running → Blocked`）。attempts 不変、`reason = "browser_prerequisite"`。infra 再試行に回さない。
    BrowserPrereqBlock,
    /// ADR 2026-10-08-browser-prod-enablement D2: 前提が揃った（dispatcher の tick の再評価）。
    /// `Blocked → Ready`、attempts 不変、`reason = "browser_prerequisite_resolved"`。
    BrowserPrereqResume,
    /// ADR 2026-10-20-mlsys-main2-fixes D1-4: task 木の消費が `Budget.max_tokens` に達したので、continuation・
    /// retry・reviewer を起こさずに終える。`Ready | Running | Reviewing → Failed`、attempts 不変、
    /// `reason = "token_budget_exhausted"`（人に聞かない。campaign の試行は人の判断を待てない）。
    TokenBudgetExhausted,
}

impl Trigger {
    /// snake_case の trigger 名。成功時の `Outcome::reason` および失敗時の
    /// `InvalidTransition` のメッセージに使う。
    pub fn name(&self) -> &'static str {
        match self {
            Trigger::Accept => "accept",
            Trigger::Dispatch => "dispatch",
            Trigger::WorkerDone => "worker_done",
            Trigger::WorkerQuestion => "worker_question",
            Trigger::WorkerError { .. } => "worker_error",
            Trigger::LeaseExpired => "lease_expired",
            Trigger::ReviewPass => "review_pass",
            Trigger::ReviewFail => "review_fail",
            Trigger::ReviewNotJudged => "review_not_judged",
            Trigger::Answer => "answer",
            Trigger::Approve => "approve",
            Trigger::Reject => "reject",
            Trigger::Cancel => "cancel",
            Trigger::Requeue => "requeue",
            Trigger::DependencyFailed => "dependency_failed",
            Trigger::DependencyReopened { .. } => "dependency_reopened",
            Trigger::Aggregate => "aggregate",
            Trigger::ChildFailed => "child_failed",
            Trigger::Interrupt => "interrupt",
            Trigger::Reopen => "reopen",
            Trigger::Rereview => "rereview",
            Trigger::ProjectCancelled => "project_cancelled",
            Trigger::MilestoneCancelled => "milestone_cancelled",
            Trigger::ParentCancelled => "parent_cancelled",
            Trigger::Unroutable => "unroutable",
            Trigger::InfraRequeue => "infra_requeue",
            Trigger::Continue { why } => why.name(),
            Trigger::ReviewRepair => "review_repair",
            Trigger::ReviewBlocked => "review_blocked",
            Trigger::ReviewPlanReopened => "review_plan_reopened",
            Trigger::PhaseGate { .. } => "awaiting_human",
            Trigger::PhaseResume { mode } => mode.name(),
            Trigger::BrowserWait { approval: false } => "waiting_for_auth",
            Trigger::BrowserWait { approval: true } => "waiting_for_approval",
            Trigger::BrowserResume => "browser_resume",
            Trigger::BrowserFail { expired: true } => "browser_wait_expired",
            Trigger::BrowserFail { expired: false } => "approval_denied",
            Trigger::PlanGate { .. } => "awaiting_plan_approval",
            Trigger::PlanComplete => "plan_complete",
            Trigger::ClusterJobWait => crate::cluster_job::REASON_WAITING,
            Trigger::ClusterJobResume => crate::cluster_job::REASON_RESUME,
            Trigger::BrowserPrereqBlock => crate::browser_prerequisite::REASON_BLOCKED,
            Trigger::BrowserPrereqResume => crate::browser_prerequisite::REASON_RESOLVED,
            Trigger::TokenBudgetExhausted => "token_budget_exhausted",
        }
    }

    /// `Outcome::reason`（`Event::Transitioned.reason` に入る文字列）。ふつうは `name()` と同じだが、
    /// `Interrupt` だけは ADR-0044 D2 の表のとおり `"comment"`（「なぜ ready に戻ったか」を人が読む）。
    pub fn reason(&self) -> &'static str {
        match self {
            Trigger::Interrupt => "comment",
            Trigger::ReviewNotJudged => "review_fail",
            other => other.name(),
        }
    }
}

/// 遷移が成功した場合の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub next: Status,
    pub attempts: u32,
    pub reason: &'static str,
}

/// 遷移が許可されていない場合のエラー。失敗した `(status, kind, trigger)` を
/// 保持し、メッセージから追跡できるようにする。
#[derive(Debug, thiserror::Error)]
#[error("invalid transition: status={status:?} kind={kind:?} trigger={trigger}")]
pub struct InvalidTransition {
    pub status: Status,
    pub kind: TaskKind,
    pub trigger: &'static str,
}

fn invalid(s: &StateView, t: &Trigger) -> InvalidTransition {
    InvalidTransition {
        status: s.status,
        kind: s.kind,
        trigger: t.name(),
    }
}

/// リトライ判定込みの `attempts` 更新: `attempts + 1` が `max_retries` を
/// 超えたら `Failed`、超えなければ `Ready` を返す。
fn retry_or_fail(s: &StateView, reason: &'static str) -> Outcome {
    let attempts = s.attempts + 1;
    let next = if attempts > s.max_retries {
        Status::Failed
    } else {
        Status::Ready
    };
    Outcome {
        next,
        attempts,
        reason,
    }
}

/// 不合格の review（`Reviewing` からだけ）。`ReviewFail` は attempts が残れば ready、使い切れば failed。`ReviewNotJudged`
/// （ADR 2026-12-15-reviewer-not-judged-no-worker-rerun D1・D2）は reviewer が判定できなかっただけなので、attempts が残っていても
/// failed（判定だけのやり直し〈`Rereview`〉を待つ）。attempts はどちらも + 1。
fn review_failed(s: &StateView, t: &Trigger) -> Result<Outcome, InvalidTransition> {
    if s.status != Status::Reviewing {
        return Err(invalid(s, t));
    }
    Ok(match t {
        Trigger::ReviewNotJudged => Outcome {
            next: Status::Failed,
            attempts: s.attempts + 1,
            reason: t.reason(),
        },
        _ => retry_or_fail(s, t.name()),
    })
}

/// タスクの状態機械。DESIGN.md / ADR-0002 D2,D3,D8 の遷移表を実装する純粋関数。
pub fn transition(s: &StateView, t: &Trigger) -> Result<Outcome, InvalidTransition> {
    match t {
        // ADR-0131 D7: 人の Cancel に限り failed → cancelled も許す。
        // ADR-0044 D6（Phase 55）: 案件・途中目標の中止による連鎖も同じ遷移（理由だけが違う）。
        Trigger::Cancel
        | Trigger::DependencyFailed
        | Trigger::ProjectCancelled
        | Trigger::MilestoneCancelled
        | Trigger::ParentCancelled => {
            if s.status.is_terminal()
                && !(matches!(t, Trigger::Cancel) && s.status == Status::Failed)
            {
                Err(invalid(s, t))
            } else {
                Ok(Outcome {
                    next: Status::Cancelled,
                    attempts: s.attempts,
                    reason: if s.status == Status::Failed {
                        "cancel_failed"
                    } else {
                        t.name()
                    },
                })
            }
        }

        // ADR 2026-11-08-health-enforcement-loop D7（P-9）: cancelled からだけ（人の Cancel・連鎖の中止と分けるのは
        // event 履歴を見る `dependency_reopen_trigger`）。cancel の前が draft なら draft に戻す。
        Trigger::DependencyReopened { draft } if s.status == Status::Cancelled => Ok(Outcome {
            next: if *draft { Status::Draft } else { Status::Ready },
            attempts: s.attempts,
            reason: t.name(),
        }),
        Trigger::DependencyReopened { .. } => Err(invalid(s, t)),

        // ADR-0010 D1（P-21）: 供給側失敗は attempts を消費せず ready に戻す。
        // ADR-0070 D3（Phase 116）: インフラ都合の失敗も同じ形（別のカウンタで数える。dispatcher 側）。
        // ADR-0072 D6/D11（Phase E1）: 予算切れ・yield の続き（`Continue`）も同じ形。attempts は消費しない
        // （`retry_policy::attempt_history` は `reason` がここで返す静的な名前を試行に数えない）。
        Trigger::Requeue | Trigger::InfraRequeue | Trigger::Continue { .. } => {
            if s.status == Status::Running {
                Ok(Outcome {
                    next: Status::Ready,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        // ADR-0016 M1: 集約 run は attempts を消費せず ready に戻す（reviewing からのみ）。
        Trigger::Aggregate => {
            if s.status == Status::Reviewing {
                Ok(Outcome {
                    next: Status::Ready,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        // ADR-0021 D1: 子の失敗は親が引き継がない。やり直せるなら ready、やり直せないなら人間に投げる（blocked）。
        Trigger::ChildFailed => {
            if s.status == Status::Reviewing {
                let attempts = s.attempts + 1;
                if attempts <= s.max_retries {
                    Ok(Outcome {
                        next: Status::Ready,
                        attempts,
                        reason: t.name(),
                    })
                } else {
                    // attempts は据え置き（人が答えたら、その回答を持って走り直せるようにする）。
                    Ok(Outcome {
                        next: Status::Blocked,
                        attempts: s.attempts,
                        reason: t.name(),
                    })
                }
            } else {
                Err(invalid(s, t))
            }
        }

        // ADR-0044 D2: 人のコメントで走っている run を止める。attempts は据え置き、理由は `comment`。
        Trigger::Interrupt => {
            if matches!(s.status, Status::Running | Status::Reviewing) {
                Ok(Outcome {
                    next: Status::Ready,
                    attempts: s.attempts,
                    reason: t.reason(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        // ADR-0044 D2 / ADR-0054 Phase 113 D3 追記: 終端のタスクの再判定。`done` は無条件。`failed` は
        // 「直前の実装 run 自体は `done` で、review 判定だけが不合格だった」場合に限って許す
        // （`task_ops::comment::rereview` が、その判別（最後の遷移が `review_fail` かどうか）を event
        // 履歴で行ってから呼ぶ。この状態機械は純粋関数で event 履歴を持たないので、ここでは
        // `Status::Failed` からの遷移そのものを許すところまでしか見ない）。attempts は変えない
        // （やり直すのは判定だけなので、人の承認の `Approval` 子タスクの title（`attempts` を含む）も
        // 変わらず、既に承認済みの子がそのまま再利用される。ADR-0054 D2 と同じ「人の承認は保持する」
        // 考え方）。
        Trigger::Rereview => {
            if matches!(s.status, Status::Done | Status::Failed) && s.kind == TaskKind::Execute {
                // `done` からは attempts をそのまま引き継ぐ（`ReviewPass` は attempts を進めないので、
                // レビュー中だったときの値と同じ）。`failed` は、その `failed` にした
                // `Trigger::ReviewFail`（`retry_or_fail`）が attempts を 1 進めた**あと**の値なので、
                // 1 戻す。こうしないと、その直前の review 中に作られた `Human` 条件の
                // `Approval` 子タスクの title（`human_approval_title` が `attempts + 1` を含む）と、
                // 再判定時に探す title がずれて、既に承認済みの子が見つからず人に二度承認させることに
                // なる（ADR-0054 D2 と同じ「人の承認は保持する」を `failed` からの再判定でも保つ。
                // Phase 113 D3）。
                let attempts = if s.status == Status::Failed {
                    s.attempts.saturating_sub(1)
                } else {
                    s.attempts
                };
                Ok(Outcome {
                    next: Status::Reviewing,
                    attempts,
                    reason: t.reason(),
                })
            } else {
                Err(invalid(s, t))
            }
        }
        Trigger::Reopen => {
            if matches!(s.status, Status::Done | Status::Failed) {
                Ok(Outcome {
                    next: Status::Ready,
                    attempts: 0,
                    reason: t.reason(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        Trigger::Accept => {
            if s.status == Status::Draft {
                Ok(Outcome {
                    next: Status::Ready,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        Trigger::Dispatch => {
            if s.status == Status::Ready && s.kind != TaskKind::Approval {
                Ok(Outcome {
                    next: Status::Running,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        Trigger::WorkerDone => {
            if s.status == Status::Running {
                Ok(Outcome {
                    next: Status::Reviewing,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        Trigger::WorkerQuestion => {
            if s.status == Status::Running {
                Ok(Outcome {
                    next: Status::Blocked,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        // ADR-0046 D5（Phase 59）: 担当が見つからないタスクは人に聞く（`ready → blocked`）。
        Trigger::Unroutable => {
            if s.status == Status::Ready {
                Ok(Outcome {
                    next: Status::Blocked,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        Trigger::WorkerError { retryable } => {
            if s.status == Status::Running {
                let attempts = s.attempts + 1;
                let next = if *retryable && attempts <= s.max_retries {
                    Status::Ready
                } else {
                    Status::Failed
                };
                Ok(Outcome {
                    next,
                    attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        Trigger::LeaseExpired => {
            if s.status == Status::Running {
                Ok(retry_or_fail(s, t.name()))
            } else {
                Err(invalid(s, t))
            }
        }

        Trigger::ReviewPass => {
            if s.status == Status::Reviewing {
                Ok(Outcome {
                    next: Status::Done,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        Trigger::ReviewFail | Trigger::ReviewNotJudged => review_failed(s, t),

        // ADR-0072 D16（Phase E4）: repair は attempts を消費しない（`ReviewFail` と違い `retry_or_fail` を通さない）。
        // 計画が開き直された review の判定の破棄も同じ形（ADR 2026-11-14-review-verdict-after-plan-reopen D3）。
        Trigger::ReviewRepair | Trigger::ReviewPlanReopened => {
            if s.status == Status::Reviewing {
                Ok(Outcome {
                    next: Status::Ready,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        // health enforcement loop D3.4・D4.3・D4.4: 人に聞く review の不合格（attempts 不変）。
        Trigger::ReviewBlocked => {
            if s.status == Status::Reviewing {
                Ok(Outcome {
                    next: Status::Blocked,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        // 人の回答、ADR-0074 D2.2/D2.4 の人の「続ける」/「replan」、ADR-0080 D4 の browser の wait の解決、ADR-0090 D2 の
        // クラスタ job の終了、ADR 2026-10-08-browser-prod-enablement D2 の browser の前提の解決。attempts は変えない。
        Trigger::Answer
        | Trigger::PhaseResume { .. }
        | Trigger::BrowserResume
        | Trigger::ClusterJobResume
        | Trigger::BrowserPrereqResume => {
            if s.status == Status::Blocked {
                Ok(Outcome {
                    next: Status::Ready,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        Trigger::Approve => {
            if s.kind == TaskKind::Approval && s.status == Status::Ready {
                Ok(Outcome {
                    next: Status::Done,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        Trigger::Reject => {
            if s.kind == TaskKind::Approval && s.status == Status::Ready {
                Ok(Outcome {
                    next: Status::Failed,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        // ADR-0074 D2.2（Phase F3 途中確認）: 停止点の工程の統合の後。attempts は変えない
        // （replay の attempts 計算に入らない。`retry_or_fail` を通さない）。
        Trigger::PhaseGate { .. } => {
            if s.status == Status::Running {
                Ok(Outcome {
                    next: Status::Blocked,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        // ADR-0079 D8（Phase R3b）: root の計画の承認待ち。`PhaseGate` と同じ形（attempts 不変）。
        // `Ready` からは、承認されないまま ready に戻った task を承認待ちへ戻す dispatcher の修復
        // （ADR 2026-10-22-comment-on-human-gate D2）。
        Trigger::PlanGate { .. } => {
            if matches!(s.status, Status::Running | Status::Ready) {
                Ok(Outcome {
                    next: Status::Blocked,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        // ADR-0074「F5-fix8 実装時の明確化」: 完了済みの計画の最終レビュー（run なし、attempts 不変）。
        Trigger::PlanComplete => {
            if s.status == Status::Ready && s.kind == TaskKind::Execute {
                Ok(Outcome {
                    next: Status::Reviewing,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }

        // ADR-0080 D4: browser の人待ち。Status の variant は増やさず `Blocked` を使う。
        Trigger::BrowserWait { .. } => {
            if s.status == Status::Running {
                Ok(Outcome {
                    next: Status::Blocked,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }
        Trigger::BrowserFail { .. } => {
            if s.status == Status::Blocked {
                Ok(Outcome {
                    next: Status::Failed,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }
        // ADR-0090 D2: クラスタ job の durable wait。Status は増やさず `Blocked` を使う（browser の wait と同じ）。
        Trigger::ClusterJobWait => {
            if s.status == Status::Running {
                Ok(Outcome {
                    next: Status::Blocked,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }
        // ADR 2026-10-08-browser-prod-enablement D2: browser の前提待ち（Status は増やさず `Blocked`）。
        Trigger::BrowserPrereqBlock => {
            if matches!(s.status, Status::Ready | Status::Running) {
                Ok(Outcome {
                    next: Status::Blocked,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }
        Trigger::TokenBudgetExhausted => {
            if matches!(
                s.status,
                Status::Ready | Status::Running | Status::Reviewing
            ) {
                Ok(Outcome {
                    next: Status::Failed,
                    attempts: s.attempts,
                    reason: t.name(),
                })
            } else {
                Err(invalid(s, t))
            }
        }
    }
}

/// ADR 2026-11-08-health-enforcement-loop D7.2・D7.3（P-9）: `cancelled_by_dependency`（`T` = cancel の前の状態）と
/// `dependency_reopen_trigger`（`T` = 適用する遷移）の判定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DependencyCancel<T> {
    /// 依存先の失敗の cancel でない（cancelled でない、人・CoS の cancel、連鎖の中止）。対象外で、kept にも入れない。
    Other,
    /// 依存先の失敗で cancel されたままで、戻せる。
    Restore(T),
    /// 依存先の失敗で cancel されたが、戻さない（理由と、後継または未解決の依存先）。
    Kept(KeptReason),
}

/// ADR 2026-11-08-health-enforcement-loop D7.2（P-9）: 状態 `status`・最後の `Event::Transitioned` の `(from, reason)`
/// が `last`・retry の後継が `successor`（`store::transition::retry_successors_tx` が引く）の task が、依存先の失敗で
/// cancel されたままか。依存先の reopen での復帰（`dependency_reopen_trigger`）と retry の依存の付け替え
/// （`SqliteStore::retry_task_tx`）が同じ入力で共有する述語。
/// - `Restore(cancel の前の状態)`: cancelled で最後の遷移の理由が `dependency_failed`、後継が無い。`cancelled` から出る
///   遷移は retry の付け替えと `DependencyReopened` だけで、どちらも最後の遷移の理由を変えるので、「cancel の後に
///   人・CoS の遷移が無い」もこの判定に含まれる。
/// - `Kept(Retried)`: 同じ cancel だが retry の後継がある（後継が同じ仕事を持つので、戻すと重複する）。
/// - `Other`: 人・CoS の cancel（`cancel`）、連鎖の中止（`parent_cancelled`・`project_cancelled`・
///   `milestone_cancelled`）、cancelled でない task。
pub(crate) fn cancelled_by_dependency(
    status: Status,
    last: Option<&(Status, String)>,
    successor: Option<TaskId>,
) -> DependencyCancel<Status> {
    match (last, successor) {
        (Some((_, reason)), _)
            if status != Status::Cancelled || reason != Trigger::DependencyFailed.name() =>
        {
            DependencyCancel::Other
        }
        (None, _) => DependencyCancel::Other,
        (Some(_), Some(successor)) => DependencyCancel::Kept(KeptReason::Retried { successor }),
        (Some((from, _)), None) => DependencyCancel::Restore(*from),
    }
}

/// ADR 2026-11-08-health-enforcement-loop D7.1（P-9）: 依存先が終端から戻ったとき、その後続に適用する遷移。
/// 後続が `cancelled_by_dependency` で `Restore` になり、ほかの依存先 `others`（id と状態。見つからない task は
/// `None`）に failed・cancelled・`None` が無ければ `Restore(DependencyReopened)`（cancel の前が draft なら draft へ）。
/// ほかの依存先が未解決なら `Kept(OtherDependency { unresolved })`（その依存先が戻ったときに戻る）。
/// `Kept(Retried)` と `Other` は `cancelled_by_dependency` の判定のまま返す。
pub(crate) fn dependency_reopen_trigger(
    status: Status,
    last: Option<&(Status, String)>,
    successor: Option<TaskId>,
    others: &[(TaskId, Option<Status>)],
) -> DependencyCancel<Trigger> {
    let before = match cancelled_by_dependency(status, last, successor) {
        DependencyCancel::Restore(before) => before,
        DependencyCancel::Kept(reason) => return DependencyCancel::Kept(reason),
        DependencyCancel::Other => return DependencyCancel::Other,
    };
    let unresolved: Vec<TaskId> = (others.iter())
        .filter(|(_, s)| matches!(s, None | Some(Status::Failed | Status::Cancelled)))
        .map(|(id, _)| *id)
        .collect();
    if unresolved.is_empty() {
        DependencyCancel::Restore(Trigger::DependencyReopened {
            draft: before == Status::Draft,
        })
    } else {
        DependencyCancel::Kept(KeptReason::OtherDependency { unresolved })
    }
}

/// ADR 2026-11-08-health-enforcement-loop D7.3・決定 p9-scope: 依存先が終端 `from` から戻ったときに依存先の events に
/// 追記する `Event::DependentsReopened`（書かないなら `None`）。`verdicts` は後続ごとの（id、`depends_on`、
/// `dependency_reopen_trigger` の判定）、`previous` は依存先の直前の `DependentsReopened`。
/// - restored は `Restore`（戻した後続）。kept は `Kept`（依存先の失敗で cancel されたが戻さなかった後続）で、`from` が
///   failed・cancelled のときだけ数える（done からの reopen・rereview では、後続の cancel は依存先の失敗と無関係）。
///   `Other`（人・CoS の cancel、連鎖の中止、cancelled でない後続）はどちらにも入れない。
/// - 両方空なら書かない。restored が空で kept が `previous` の kept と同じなら書かない（同じ記録を重ねない）。
/// - 並びは task id 順（後続の読み出しの順に依らず、`previous` と比べられる）。
pub(crate) fn dependents_reopened(
    from: Status,
    mut verdicts: Vec<(TaskId, Vec<TaskId>, DependencyCancel<Trigger>)>,
    previous: Option<&Event>,
) -> Option<Event> {
    verdicts.sort_by_key(|(id, _, _)| *id);
    let (mut restored, mut kept) = (Vec::new(), Vec::new());
    for (task_id, depends_on, verdict) in verdicts {
        match verdict {
            DependencyCancel::Restore(_) => restored.push(RestoredDependent {
                task_id,
                depends_on,
            }),
            DependencyCancel::Kept(why) if matches!(from, Status::Failed | Status::Cancelled) => {
                kept.push(KeptDependent { task_id, why })
            }
            DependencyCancel::Kept(_) | DependencyCancel::Other => {}
        }
    }
    let unchanged =
        matches!(previous, Some(Event::DependentsReopened { kept: prev, .. }) if *prev == kept);
    let skip = restored.is_empty() && (kept.is_empty() || unchanged);
    (!skip).then_some(Event::DependentsReopened { restored, kept })
}

#[cfg(test)]
#[path = "transition/tests.rs"]
mod tests;
