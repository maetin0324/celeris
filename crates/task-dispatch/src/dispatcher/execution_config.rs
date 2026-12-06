//! ADR-0072 D18: `[execution]` の実行時設定（`celeris::config` の `dispatch_config` が組み立てる）。
//! `DispatchConfig` と同じ `dispatcher.rs` にあったものを、欄を足すときに子 module に移した（中身は同じ）。

/// ADR-0072 D18（Phase E1）: `[execution]`。continuation（予算切れ・yield の続き）の可否と上限。
/// `[sessions] continuation_resume`・`[review] goal_grader_script` のように、実行の層が読む他の節の欄も持つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionConfig {
    /// `[execution] continuation`（既定 `true`）。`false` なら E1 の continuation を無効にし、
    /// 予算切れ・yield を従来どおり `WorkerError{retryable:true}` として扱う（ADR-0072 §6 (f)）。
    pub continuation: bool,
    /// `[execution] continuation_hard_limit`（既定 12）。最後の人の回答以降の continuation 回数がこれに
    /// 達したら、進捗があっても人に聞く（暴走止め。2026-10-20-continuation-limit-by-progress D2）。
    pub continuation_hard_limit: u32,
    /// `[execution] no_progress_limit`（既定 2）。進捗なしの continuation が連続この回数で
    /// `blocked` にする。
    pub no_progress_limit: u32,
    /// ADR-0072 D13（Phase E3）: `[execution] gate`。既定 `shadow`。
    pub gate: task_core::GateMode,
    /// ADR-0072 D14（Phase E3）: `[execution.planner]`。
    pub planner: task_core::PlannerConfig,
    /// ADR-0072 D16/D18（Phase E4）: Task ごとの repair の上限（既定 3）。
    pub max_repairs: u32,
    /// ADR-0072 D16/D18（Phase E4）: 同じ `RepairClass::bucket()` の repair の上限（既定 2）。
    pub max_repairs_per_class: u32,
    /// ADR-0072 D17/D18（Phase E4）: Task ごとの replan（計画の版の更新）の上限（既定 3）。
    pub max_replans: u32,
    /// ADR-0074 D5.2（Phase F1）: `[execution] work_unit_lane_cap`。既定 `task`。
    pub work_unit_lane_cap: task_core::WorkUnitLaneCap,
    /// ADR-0074 D1.1/§4（Phase F2b）: `[execution] parallel`。`true` で planner に v2
    /// （`celeris.execution-plan/2`）を出させる。既定 `false`（v1 のまま）。
    pub parallel: bool,
    /// ADR-0074 D1.3/§4（Phase F2b）: `[execution] max_parallel_work_units`。Task ごとの同時 WU 数の
    /// 上限（既定 3、上限 6）。
    pub max_parallel_work_units: usize,
    /// Phase F5-fix3: planner の計画の検証・採用に使う上限（ADR-0072 D18 / ADR-0074 §4）。planner の
    /// プロンプトにもこの値をそのまま出す（検証と文面の出どころを 1 つにする）。config.toml の欄は無く、
    /// 常に `ExecutionLimits::default()`（テストが既定と違う値を挿す）。
    pub limits: task_core::ExecutionLimits,
    /// ADR-0089（Phase R6-5）: `[execution] max_cos_runs`（既定 2）。`max_concurrency` とプールの
    /// `concurrency` から外す CoS の対話 run の同時数の絶対上限。`0` で例外を無効にする。
    pub max_cos_runs: usize,
    /// ADR-0140 D1 #4: `[sessions] continuation_resume`（既定 `true`）。`false` なら WU の continuation を
    /// 同じ Claude Code session で resume せず、常に checkpoint 前置きの fresh にする（`fresh_requested`）。
    pub continuation_session_resume: bool,
    /// ADR 2026-12-06-goal-loop-controller-holder D2: `[review] goal_grader_script`（`grader_input.py` の絶対 path）。
    /// `Some` なら strategy root・controller の root の final review に暗黙の条件 `goal_grader` を足す。`None`（既定・本番）は足さない。
    pub goal_grader_script: Option<std::path::PathBuf>,
}

/// ADR-0074 §4: `max_parallel_work_units` の上限。
pub const MAX_PARALLEL_WORK_UNITS_CAP: usize = 6;

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self {
            continuation: true,
            continuation_hard_limit: 12,
            no_progress_limit: 2,
            gate: task_core::GateMode::default(),
            planner: task_core::PlannerConfig::default(),
            max_repairs: 3,
            max_repairs_per_class: 2,
            max_replans: 3,
            work_unit_lane_cap: task_core::WorkUnitLaneCap::default(),
            parallel: false,
            max_parallel_work_units: 3,
            limits: task_core::ExecutionLimits::default(),
            max_cos_runs: crate::capacity::DEFAULT_MAX_COS_RUNS,
            continuation_session_resume: true,
            goal_grader_script: None,
        }
    }
}
