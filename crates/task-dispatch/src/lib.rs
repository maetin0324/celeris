//! task-dispatch: 決定的ディスパッチャ、リース管理、リトライ、並列度制御（DESIGN §5.2）、
//! Reviewer（§5.7。`Command`/`ArtifactExists`/`Plan` 検証は決定的、`Reviewer` はアダプタ経由の別 run）。
//! **LLM 呼び出しはここに書かない。**

pub mod accounts;
/// ADR-0033 D5（Phase 26）: `Question` 終端から `approvals` に 1 件作る。
pub(crate) mod approvals;
/// ADR 2026-10-02-parallel-integration-auto-resolve: 並列取り込み時の決定的な分類と統合依頼。
pub mod auto_resolve;
/// ADR-0089（Phase R6-5）: CoS の対話 run を `max_concurrency` とプールの `concurrency` から外す規則。
pub mod capacity;
/// ADR-0072 D8（Phase E1）: daemon が決定的に集める mechanical checkpoint（git の読み取りだけ）。
pub mod checkpoint;
/// ADR 2026-12-06-review-children-wait-from-events: 委譲した子を待つ親（全 pass の判定の後に遷移も新しい run も無い `reviewing` の task）を events から導く。
pub mod children_wait;
/// ADR 2026-11-11 dispatcher-state-ownership D1: クラスタの接続・tunnel・job の poll の状態の owner。
pub mod cluster_runtime;
pub mod cos_context;
/// ADR 2026-11-11-cos-skill-sync D3: CoS の run の claim の前に KB の skill を config と照らす門。
pub(crate) mod cos_skill_gate;
pub mod credential_resume;
/// ADR 2026-10-07-build-tmp-hygiene D4: ディスク使用率の監視（`DiskProbe`・判定の純関数・tick の段）。
pub mod disk_admission;
pub mod disk_watch;
/// ADR 2026-11-14 dispatch-admission-order: run を起こすかの順序と組み合わせの純粋関数（`admit`）。
pub(crate) mod dispatch_admission;
pub mod dispatcher;
/// ADR 2026-12-13-tick-git-nfs-stall §23: 評価 run の起動の worktree を tick の外の worker で用意する。
pub(crate) mod eval_prepare;
/// ADR 2026-11-11 dispatcher-state-ownership D1: task・WU の実行の調整の状態（write set・review の同期・依存・資格の待ち）の owner。
pub(crate) mod execution_coordination;
/// ADR-0072 D6/D11/D12/D15（Phase E2）: WorkUnit の状態遷移の決定（純粋関数）。
pub mod execution_scheduler;
/// ADR 2026-11-07-health-review-integration: 健全性の review（review 方針の読み込み・設計 review・health 文脈・verdict）。
pub mod health_review;
/// ADR 2026-11-11 dispatcher-state-ownership D1: disk・scratch・build cache・repo target の掃除の状態の owner。
pub(crate) mod host_maintenance;
/// ADR-0074 D1.2 / D1.4（Phase F2）: WU の worktree と工程の統合（daemon 側の git 操作だけ。LLM なし）。
pub mod integration;
/// ADR 2026-11-12-knowledge-usage-per-run D2: run ごとの KB の操作の台帳（run の前の用意と run の後の合計）。
pub(crate) mod knowledge_usage;
pub(crate) use knowledge_usage::read_site as kb_use;
/// ADR 2026-12-13-tick-git-nfs-stall §23: 結果を使う単位ごとの tick の外の worker と答え。
pub(crate) mod offtick_answers;
/// Phase F5-fix6: 居なくなったデーモンの run（孤児）を lease 失効を待たずに回収する判定。
pub mod orphan;
mod phase_timing;
pub mod policy;
/// ADR 2026-12-13-tick-git-nfs-stall §18: review の起動の前の target 同期の git を tick の外で走らせる worker。
pub(crate) mod pre_review_sync;
/// ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-16（pivot-fix8）D2: 直前の run の終わりを次の run に渡す文脈。
pub(crate) mod previous_run;
/// ADR 2026-11-11 dispatcher-state-ownership D1: 本番の既定を持つ注入 port（壁時計・knowledge の到達性・eval の harness の版）。
pub(crate) mod probe_ports;
pub mod project_controller;
/// ADR 2026-11-04-project-controller A3: A1 の判定の口と A2 の TS の接続。
#[path = "dispatcher/project_decider_ts.rs"]
pub mod project_decider_ts;
/// ADR 2026-11-11 dispatcher-state-ownership D1: 案件の停滞の見張りと CoS chat の起動の待ちの owner。
pub(crate) mod project_orchestration;
/// ADR 2026-11-21-ancestor-objective-in-prompts D1: run の文脈に載せる祖先の objective と受入条件を store から組む。
pub(crate) mod prompt_ancestors;
/// ADR 2026-12-13-tick-git-nfs-stall §22: 統合の repair の WU の run の完了処理が読む git を tick の外で読む worker。
pub(crate) mod repair_finish;
pub mod repo_facts;
/// ADR-0033 D3（Phase 25）: run の終端から決定的に作る報告。
pub(crate) mod reports;
pub mod review;
/// ADR 2026-11-11 dispatcher-state-ownership D3・D4: review の判定と起動の判断の純粋関数（D4 review-result の `failed_checks`）。
pub(crate) mod review_decision;
/// ADR 2026-12-16-reviewer-infra-backoff: reviewer の基盤の失敗で延期した review を次に始めるまでの待ち。
pub mod reviewer_backoff;
/// ADR 2026-11-07-root-done-tick-phase-timing: root_done_tick の段別計測と事実の収集。
pub(crate) mod root_done_probe;
pub mod routing_runtime;
pub(crate) mod run_prepare;
/// ADR 2026-11-11 dispatcher-state-ownership D3・D4: run の終わりの判断の純粋関数（D4 wu-failure の `replan_or_ask`）。
pub(crate) mod run_settlement;
pub(crate) mod run_supervisor;
/// ADR-0075 D2 / D6（Phase G1）: scratch pool の走査・GC の実行・削除と測定のスレッド・状態の組み立て。
pub mod scratch_gc;
/// ADR 2026-11-02-ts-control-layer-boundary 付記 S2: TS 制御層の判定を呼ぶ口（`PolicyScript`）と compare の判定。
pub mod script_policy;
/// ADR-0054 D1（Phase 67）: ノードごとの継続セッションの決定的な判断（純粋関数）。
pub mod sessions;
/// ADR 2026-10-07-build-tmp-hygiene D1.3: 共有 cargo target の掃除の I/O 層（走査・`.cargo-lock` の flock・rename・削除）。
pub mod target_sweep;
#[cfg(test)]
mod test_support;
/// ADR 2026-12-13-tick-git-nfs-stall §29: 木の子の git（子の作業場所の基点と done の子の commit）を tick の外で走らせる worker。
pub(crate) mod tree_child_git;
/// ADR-0079 D9・ADR 2026-12-15-reviewer-not-judged-no-worker-rerun D4: 木の子の基盤の失敗の決着（同じ子の rereview・作り直し・
/// `blocked(infra)`）。`dispatcher` を使わない。
pub(crate) mod tree_child_infra;
/// ADR-0067 D3: 未申告の成果物（`artifacts/` の外に書かれた `*.md`）を拾う走査。
pub mod undeclared_artifacts;
/// ADR 2026-12-13-tick-git-nfs-stall §30: WU の run の完了処理の git（commit・取り消し・write-set）を tick の外で走らせる worker。
pub(crate) mod wu_finish_git;
/// ADR 2026-12-13-tick-git-nfs-stall §20: WU の起動の用意（worktree と範囲の基点）の git を tick の外で走らせる worker。
pub(crate) mod wu_prepare;

pub use accounts::{
    AccountBook, AccountCandidate, AccountCheckRecord, AccountCooldown, AccountCooldownReason,
    AccountDir, AccountEvaluation, AccountState, EXHAUSTED_UTILIZATION, ExcludedReason,
    FIVE_HOUR_SECS, IN_USE_PENALTY, MIN_WEEK_FRACTION, ObservationSource, SEVEN_DAY_SECS,
    account_cooldown_for_failure, cooldown_for_failure, evaluate, scan_accounts, select_account,
    select_account_least_loaded, valid_account_id,
};
/// 通し試験が dispatcher と同じ経路で決定ログへ投影する。
pub use dispatcher::record_task_decision_log;
pub use dispatcher::{
    AccountsRuntimeConfig, ClusterSpec, ContainerDecision, ContainerRun, ContainersRuntimeConfig,
    DEFAULT_MAX_RUNS_PER_ACCOUNT, DispatchConfig, DispatchError, DispatchRoutingSettings,
    Dispatcher, ExecutionConfig, KnowledgeRuntimeConfig, RouteFailure, RouteInput, RoutePick,
    RouteState, RouteTrace, SnapshotPublisher, TaskFilter, TickReport, harness_request_for,
    route_select,
};
/// wire-mode: 分類段（daemon）が書き、dispatcher の lane 層が読む board。
pub use dispatcher::{
    BoardCall, BoardItem, CallProvenance, ClassificationBoard, CredentialGate, lane_facts,
    task_routing_override,
};
/// ADR 2026-10-11 llm-source-harness-selection: launch inputs of an admitted route.
pub use dispatcher::{
    RouteLaunchError, account_adapter_for_source_kind, selected_llm_route, source_account_pool,
};
pub use policy::{AdapterId, ProviderId, ProviderOutcome};
pub use review::{
    PLAN_FILE_NAME, PlanCheck, REVIEW_FILE_NAME, ReviewExtras, ReviewOutcome, ReviewSubject,
    ReviewerProviderFailure, ReviewerRun, Verdict, needs_reviewer_run, review_task, reviewer_hint,
};
pub use sessions::{
    FreshReason, SUPPORTED_ADAPTERS, SessionAction, adapter_supports_sessions, decide, diff_lines,
    summary_lines,
};
pub use task_core::AccountAdapter;
