//! tick の外で終わった仕事の完了（worker・reviewer・WU の検査・工程の統合・評価 run・side review・統合の repair の巻き戻し）。
//! 送る側は `ExecutionCoordination::completion_sender`、受ける側は `Dispatcher::drain_completions`。

use super::*;

pub(super) enum Completion {
    Worker {
        task_id: TaskId,
        run_id: String,
        provider: ProviderId,
        result: Result<RunOutcome, AdapterError>,
    },
    Review {
        task_id: TaskId,
        run_id: String,
        outcome: ReviewOutcome,
    },
    /// ADR-0072 D14/D6・E4 (g): WU の決定的な `checks`（`Command`）の実行が終わった。`on_worker_finished`
    /// が「run は `Terminal::Done` で終わったが、この WU にはまだ確かめていない `checks` がある」と
    /// 判定したときだけ起きる（`checks` が無ければ従来どおり `Completion::Worker` の経路をそのまま通る）。
    WorkUnitChecks {
        task_id: TaskId,
        run_id: String,
        account: Option<String>,
        account_adapter: Option<AccountAdapter>,
        run_since: Option<OffsetDateTime>,
        provider: ProviderId,
        result: Box<Result<RunOutcome, AdapterError>>,
        /// `(pass, reason)` の 1 件ずつ（`review::exec_check_outcome` の判定）。検査の前の範囲の基点を読めなければ `Err`（§30）。
        check_results: std::io::Result<Vec<(bool, String)>>,
        /// ADR-0079 付記 R7-5 D1: 走らせた checks（`check_results` と同じ順）と、走らせた所。
        checks: Vec<task_core::WorkUnitCheck>,
        check_cwd: PathBuf,
    },
    /// ADR-0074 D1.4（Phase F2b）: 工程の統合（葉の merge と検査の再実行）が終わった。
    Integration {
        task_id: TaskId,
        work_unit_id: String,
        result: Box<Result<IntegrationRun, String>>,
    },
    /// ADR 2026-10-11-llm-source-model-routing-evaluation 付記 2026-10-12（eval-dispatch）D4/D5: 評価 run（`eval_trials`）の
    /// adapter が終わった。tasks 行を持たないので `task_id` は持たない（run id から `eval_trials` の行を引く）。採点（hidden check）は次の段が行う。
    EvalWorker {
        run_id: String,
        result: Result<RunOutcome, AdapterError>,
    },
    /// ADR 2026-11-22-parent-checkpoint-evaluator D2.3: side review（設計 review）の run が終わった（判定は種類で振り分け、final review には流さない）。
    SideReview(Box<design_gate::SideReviewEnd>),
    /// ADR 2026-12-13-tick-git-nfs-stall §27・§30: 統合の repair の打ち切りの巻き戻し、または WU の完了の commit の答えが揃った（確定の段へ
    /// 送り直した run の終わり）。
    Resume(Box<crate::run_settlement::FinishedRun<WorkUnitCheckFailure>>),
}
