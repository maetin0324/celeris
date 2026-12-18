//! dispatcher に渡す設定: `[reviewer]`・`[review]`・`[dispatch]`・`[plan]`・`[sessions]` と `Config::dispatch_config`。

use std::time::Duration;

use serde::Deserialize;
use task_core::{Tier, WorkerHint};
use task_dispatch::{AccountsRuntimeConfig, DispatchConfig};

use super::{Config, ConfigError};

/// `[sessions]`（ADR-0054 D1。Phase 67）: CoS の対話・部門長のレビュー run の継続セッション
/// （`node_sessions`）の逼迫判定。`approx_tokens`（run の usage の累計）がこれを超えたら、次の run は
/// 新しいセッションから始める（要約を前置きに。`preamble::session_diff_section`）。
///
/// CoS chat の `rollover_tokens` は **context 占有**の閾値: 最後に観測した 1 API 呼び出しの
/// `input+cache_read+cache_creation`（置き換えで保存。累積しない）と比べる。占有を報告しない harness と
/// 既存行は従来どおり `approx_tokens`（`input+output` の累積）と比べる（ADR 2026-10-05-cos-chat-home 付記）。
/// WU・review の継続セッションは従来どおり `approx_tokens` の累計。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionsConfig {
    #[serde(default = "default_rollover_tokens")]
    pub rollover_tokens: u64,
    /// ADR-0140 D1 #4: WU の execute continuation（予算切れ・yield の続き）を同じ Claude Code session で
    /// resume するか（既定 `true`）。`false` なら毎回 checkpoint 前置きの新しい session（導入前の挙動）。
    #[serde(default = "default_continuation_resume")]
    pub continuation_resume: bool,
}

impl Default for SessionsConfig {
    fn default() -> Self {
        Self {
            rollover_tokens: default_rollover_tokens(),
            continuation_resume: default_continuation_resume(),
        }
    }
}

fn default_rollover_tokens() -> u64 {
    400_000
}

fn default_continuation_resume() -> bool {
    true
}

/// `[reviewer]`（ADR-0010 D9, P-30）: `Check::Reviewer` の判定 run に使う adapter / tier。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewerConfig {
    /// 省略時は tier だけで選ぶ（設定表の優先順）。
    #[serde(default)]
    pub adapter: Option<String>,
    /// ADR-0069 Phase 118 D4: 明示すればそれが勝つ（部署の `[profile] review.tier` を除く）。省略時
    /// （既定 `None`）は、worker run の lane と同じにして組織の天井で丸める
    /// （`Dispatcher::pick_reviewer` が決める。`reviewer_hint.tier` の後方互換の既定値には
    /// 引き続き `default_reviewer_tier()` を使う）。
    #[serde(default)]
    pub tier: Option<Tier>,
}

fn default_reviewer_tier() -> Tier {
    Tier::Standard
}

/// `[review]`（ADR-0054 D2, Phase 113）: `[reviewer]`（判定 run の adapter/tier）とは別。
/// Reviewer run 自身のインフラ都合の失敗（is_error の結果・プロセス失敗・resume 拒否・分類できない
/// レート制限文言）で判定を保留し、reviewing のままやり直す回数の上限。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewConfig {
    #[serde(default = "default_max_reviewer_retries")]
    pub max_reviewer_retries: u32,
    /// ADR 2026-12-16-reviewer-infra-backoff D1: その延期の後、次の review を始めるまでの待ち `min(base × 2^(n-1), max)` の base（1 以上）。
    #[serde(default = "default_reviewer_backoff_base_secs")]
    pub reviewer_backoff_base_secs: u64,
    /// 同じ待ちの max（base 以上）。
    #[serde(default = "default_reviewer_backoff_max_secs")]
    pub reviewer_backoff_max_secs: u64,
    /// ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse D4: 再同期の上限で止めた review を、取り込み先の
    /// 先頭 commit がこの秒数以上古ければ自動で再開する。
    #[serde(default = "default_resync_quiet_secs")]
    pub resync_quiet_secs: u64,
    /// ADR 2026-12-06-goal-loop-controller-holder D2: strategy root・controller の root の final review で判定を検査する
    /// `grader_input.py` の絶対 path。無ければ goal_grader を付けない（本番には書かない）。task の branch の script は読まない。
    #[serde(default)]
    pub goal_grader_script: Option<std::path::PathBuf>,
}

impl Default for ReviewConfig {
    fn default() -> Self {
        Self {
            max_reviewer_retries: default_max_reviewer_retries(),
            reviewer_backoff_base_secs: default_reviewer_backoff_base_secs(),
            reviewer_backoff_max_secs: default_reviewer_backoff_max_secs(),
            resync_quiet_secs: default_resync_quiet_secs(),
            goal_grader_script: None,
        }
    }
}

fn default_max_reviewer_retries() -> u32 {
    3
}

fn default_reviewer_backoff_base_secs() -> u64 {
    60
}

fn default_reviewer_backoff_max_secs() -> u64 {
    600
}

fn default_resync_quiet_secs() -> u64 {
    900
}

/// `[dispatch]`（ADR-0070 D3, Phase 116）: ワーカー run 自身のインフラ都合の失敗を、attempts を
/// 消費せず再試行できる連続回数の上限。`[review]`（reviewer run 自身のインフラ失敗）とは別のテーブル
/// （対象がワーカー run か reviewer run かで役割が違うため）。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DispatchTomlConfig {
    #[serde(default = "default_max_infra_retries")]
    pub max_infra_retries: u32,
    /// ADR 2026-11-11-disk-aware-dispatch D2: 空きの下限（filesystem の容量に対する %。既定 10、0 で無効、範囲 [0, 100)）。
    /// 旧い `min_free_disk_mb`（固定 MiB）は置き換えた（書けば `deny_unknown_fields` で読み込みエラー）。
    #[serde(default = "default_min_free_disk_pct")]
    pub min_free_disk_pct: f64,
}

impl Default for DispatchTomlConfig {
    fn default() -> Self {
        Self {
            max_infra_retries: default_max_infra_retries(),
            min_free_disk_pct: default_min_free_disk_pct(),
        }
    }
}

fn default_max_infra_retries() -> u32 {
    5
}

/// 使用率 90% で新しい run を止める（disk_watch の critical 95% より手前）。
fn default_min_free_disk_pct() -> f64 {
    10.0
}

/// `[plan]`（DESIGN §4.2, ADR-0007 D7）。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanConfig {
    /// Plan の子を親 `done` と同時に `ready` にする（true）か、人間の `celerisctl approve` を待つ（false、既定）か。
    #[serde(default)]
    pub auto_accept: bool,
}

impl Config {
    pub fn dispatch_config(&self) -> DispatchConfig {
        DispatchConfig {
            source_error_cooldown: std::time::Duration::from_secs(self.error_cooldown_secs),
            delivery: task_ops::delivery::DeliveryPolicy {
                default_departments: self.selfdeploy.delivery_default_departments.clone(),
            },
            config_max_concurrency: self.max_concurrency,
            lease_grace: Duration::from_secs(self.lease_grace_secs),
            idle_timeout: Duration::from_secs(self.idle_timeout_secs),
            kill_grace: Duration::from_secs(self.kill_grace_secs),
            review_timeout: Duration::from_secs(self.review_timeout_secs),
            // ADR 2026-11-12-host-check-slots D3: 検査の枠の取得元は daemon の env から決める（`CELERIS_CHECK_SLOT` があれば
            // 取り直さない）。dispatcher が持つのは起動時の値で、再読み込み（`apply_dispatch_config`）では入れ替えない。
            check_slots: task_worker::check_slots::SlotSource::from_env(),
            review_resync_quiet: Duration::from_secs(self.review.resync_quiet_secs),
            workspace_roots: self.workspace_roots(),
            plan_auto_accept: self.plan.auto_accept,
            retry_backoff_base: Duration::from_secs(self.retry_backoff_base_secs),
            retry_backoff_max: Duration::from_secs(self.retry_backoff_max_secs),
            max_requeues: self.max_requeues,
            max_reviewer_retries: self.review.max_reviewer_retries,
            reviewer_backoff: task_dispatch::reviewer_backoff::ReviewerBackoff::from_secs(
                self.review.reviewer_backoff_base_secs,
                self.review.reviewer_backoff_max_secs,
            ),
            max_infra_retries: self.dispatch.max_infra_retries,
            min_free_disk_pct: self.dispatch.min_free_disk_pct,
            reviewer_hint: WorkerHint {
                // ADR-0069 Phase 118 D4: 他に何も分からないときの既定値（後方互換）。実際の reviewer
                // run の lane は `Dispatcher::pick_reviewer` が `reviewer_tier_override` /
                // `profile.review_tier` / worker lane から動的に決める。
                tier: self.reviewer.tier.unwrap_or_else(default_reviewer_tier),
            },
            // ADR-0069 Phase 118 D4: `[reviewer] tier` が明示されているときだけ `Some`。
            reviewer_tier_override: self.reviewer.tier,
            clusters: self.cluster_specs(),
            // ADR-0018 D2: 多重接続が無いクラスタは、プロバイダの cooldown と同じ長さだけ外す。
            cluster_cooldown: Duration::from_secs(self.error_cooldown_secs),
            roles: self.role_specs(),
            genres: self.genre_specs(),
            delegation: self.delegation_limits(),
            accounts: self.accounts.as_ref().map(|a| AccountsRuntimeConfig {
                roots: a.roots(),
                max_runs_per_account: a.max_runs_per_account,
                check_model: a.check_model.clone(),
                fallback_cooldown_secs: self.error_cooldown_secs,
            }),
            // ADR-0033 D6: `[memory]` が無ければ記憶を読まないし書かない。
            memory_dir: self.memory.as_ref().map(|m| m.dir.clone()),
            // ADR-0047 D2（Phase 61）: 知識ベースの根と既定のマウント（前置きの索引を組むのに使う）。
            knowledge: task_dispatch::KnowledgeRuntimeConfig {
                root: self.knowledge.root.clone(),
                default_mounts: self.knowledge.mounts().unwrap_or_default(),
                // ADR-0052 D1（Phase 64）: dispatch の直前に `GET <base_url>/models` を当てる先。
                langmem_base_url: self.knowledge.langmem.base_url.clone(),
                // Phase 65b / ADR-0139 D2: probe の `Authorization: Bearer` に使う平文のトークン。
                // `build_harness_adapters` の langmem アダプタと同じ `Config::langmem_api_key`（proxy を指すなら
                // `[api]` のトークン）。**値はここにしか無い**（ログには出さない）。
                langmem_api_key: self.langmem_api_key(),
                // ADR-0052 D2: `knowledge` ハーネスの `fallback`（組み込みの既定は tier `cheap`）。
                fallback_tier: self
                    .harness_registry()
                    .get(task_core::BUILTIN_KNOWLEDGE)
                    .and_then(task_core::HarnessSpec::fallback_tier),
            },
            // ADR-0041 D1 / ADR-0042 D3: ローカルの worktree（既定 `celeris/`）。
            worktree_branch_prefix: self.workspace.worktree_branch_prefix.clone(),
            releases_dir: Some(self.selfdeploy.releases_dir.clone()),
            // ADR-0043 D3（Phase 56）: コンテナ実行。綴りは `validate()` が通してある。
            containers: task_dispatch::ContainersRuntimeConfig {
                preference: task_worker::RuntimePreference::parse(&self.containers.runtime)
                    .unwrap_or_default(),
                image_default: self.containers.image_default.clone(),
                build_dir: self.containers.build_dir.clone(),
                build_timeout: Duration::from_secs(self.containers.build_timeout_secs),
            },
            // ADR-0054 D1（Phase 67）: 継続セッションの逼迫判定。
            session_rollover_tokens: self.sessions.rollover_tokens,
            // ADR-0066 D1 / D2（Phase 110b）。
            shared_build_cache: self.workspace.shared_build_cache,
            build_cache_dir: self.workspace.build_cache_dir.clone(),
            workspace_prune_after_secs: self.workspace.prune_after_secs,
            // ADR-0075（Phase G1）: scratch pool（NFS 上なら無効化した理由つき）。
            scratch: self.scratch_settings(),
            // ADR-0072 D18（Phase E1）/ D13・D14（Phase E3）: continuation・gate・planner。
            execution: task_dispatch::ExecutionConfig {
                continuation: self.execution.continuation,
                continuation_hard_limit: self.execution.continuation_hard_limit,
                no_progress_limit: self.execution.no_progress_limit,
                gate: task_core::GateMode::parse(&self.execution.gate).unwrap_or_default(),
                planner: task_core::PlannerConfig {
                    permission_mode: self.execution.planner.permission_mode.clone(),
                    tier: self.execution.planner.tier,
                    max_turns: self.execution.planner.max_turns,
                    max_wall_secs: self.execution.planner.max_wall_secs,
                },
                max_repairs: self.execution.max_repairs,
                max_repairs_per_class: self.execution.max_repairs_per_class,
                max_replans: self.execution.max_replans,
                work_unit_lane_cap: task_core::WorkUnitLaneCap::parse(
                    &self.execution.work_unit_lane_cap,
                )
                .unwrap_or_default(),
                parallel: self.execution.parallel,
                max_parallel_work_units: self.execution.max_parallel_work_units,
                max_cos_runs: self.execution.max_cos_runs,
                continuation_session_resume: self.sessions.continuation_resume,
                goal_grader_script: self.review.goal_grader_script.clone(),
                // Phase F5-fix3: config.toml に欄は無い（ADR-0072 D18 / ADR-0074 §4 の既定のまま）。
                // ADR-0079 D3（Phase R1a）: `[execution.tree]` は plan/3 の検証だけに効く。
                limits: task_core::ExecutionLimits {
                    tree: self.execution.tree.limits(),
                    ..task_core::ExecutionLimits::default()
                },
            },
            // ADR 2026-10-11-llm-source-model-routing-evaluation 付記（eval-dispatch）: `[routing_eval]`
            // の予約枠。評価 run は本番の `max_concurrency` に数えない。
            eval: task_dispatch::capacity::EvalRuntimeConfig {
                reserved_runs: self.routing_eval.reserved_runs,
            },
        }
    }
}

impl ReviewerConfig {
    /// ADR-0010 D9: Reviewer run を満たせない設定は、Reviewer 条件のタスクが無音で待ち続ける原因になる。
    /// ADR 2026-10-11-llm-source-harness-selection: reviewer run の source×model は route の候補で決まるので、
    /// ここで見るのは `adapter` の指定が宣言された harness（`[harnesses.<id>]` の id か kind）を指すかだけ。
    /// `tier` は lane のラベルで、source×model の適格性には関わらない。
    pub(super) fn validate(
        &self,
        registry: &task_core::llm_route::Registry,
    ) -> Result<(), ConfigError> {
        let Some(adapter) = self.adapter.as_deref() else {
            return Ok(());
        };
        let wanted = adapter.replace('-', "_");
        let declared = registry
            .harnesses
            .iter()
            .any(|(id, h)| id.as_ref() == wanted || h.kind.replace('-', "_") == wanted);
        if !declared {
            return Err(ConfigError::Invalid(format!(
                "[reviewer] adapter {adapter:?} is not a declared harness ([harnesses.<id>] id or kind)"
            )));
        }
        Ok(())
    }
}
