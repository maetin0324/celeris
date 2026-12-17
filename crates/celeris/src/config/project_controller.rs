//! `[project_controller]`（ADR 2026-11-04-project-controller D11・A1）: 案件の durable wake と controller。
//!
//! 節が無い・`enabled = false`（既定）なら tick の段は何もしない。`allowed_project_ids` に無い案件は
//! `shadow` 以上へ上げられない（API が 403 `project_controller_not_allowed`）。値の誤りは設定エラー。

use serde::Deserialize;

use super::ConfigError;

/// ```toml
/// [project_controller]
/// enabled = true
/// allowed_project_ids = ["01…"]
/// ```
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectControllerConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub allowed_project_ids: Vec<String>,
    #[serde(default = "d_coalesce")]
    pub coalesce_secs: u64,
    #[serde(default = "d_lease")]
    pub lease_secs: u64,
    #[serde(default = "d_max_eval")]
    pub max_evaluations_per_tick: usize,
    #[serde(default = "d_retry_base")]
    pub retry_base_secs: u64,
    #[serde(default = "d_retry_max")]
    pub retry_max_secs: u64,
    #[serde(default = "d_max_retries")]
    pub max_retries: u32,
    #[serde(default = "d_max_inputs")]
    pub max_cos_inputs_open_per_project: u32,
    /// A6: `[project_controller.budget]`。
    #[serde(default)]
    pub budget: ProjectBudgetConfig,
    /// P4-D: `[project_controller.retention]`（節が無い・`enabled = false` なら GC しない）。
    #[serde(default)]
    pub retention: ProjectRetentionConfig,
    /// `[project_controller.checkpoint]`（ADR 2026-11-22-parent-checkpoint-evaluator D1.2）。節が無ければ既定値。
    #[serde(default)]
    pub checkpoint: ProjectCheckpointConfig,
}

/// ```toml
/// [project_controller.checkpoint]
/// children_per_checkpoint = 2      # 1〜8。root の子の終端が N 件ごとに評価
/// budget_thresholds_pct = [50, 80] # 1〜99 の狭義の昇順・4 件まで。root の max_tokens に対する割合
/// max_evaluation_attempts = 2      # 1〜3。1 回の評価の reviewer run の試行の上限
/// ```
/// strategy root（CoS が `strategy` 付きで起票した root）だけが対象。止めるのは案件の controller の mode `off`
/// （この節に flag は無い）。値の誤りは設定エラー（`task_core::parent_checkpoint::CheckpointSettings::new` が判定する）。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectCheckpointConfig {
    #[serde(default = "d_children_per_checkpoint")]
    pub children_per_checkpoint: u32,
    #[serde(default = "d_budget_thresholds_pct")]
    pub budget_thresholds_pct: Vec<u8>,
    #[serde(default = "d_max_evaluation_attempts")]
    pub max_evaluation_attempts: u32,
}

impl Default for ProjectCheckpointConfig {
    fn default() -> Self {
        Self {
            children_per_checkpoint: d_children_per_checkpoint(),
            budget_thresholds_pct: d_budget_thresholds_pct(),
            max_evaluation_attempts: d_max_evaluation_attempts(),
        }
    }
}

fn d_children_per_checkpoint() -> u32 {
    defaults().checkpoint.children_per_checkpoint()
}
fn d_budget_thresholds_pct() -> Vec<u8> {
    defaults().checkpoint.budget_thresholds_pct().to_vec()
}
fn d_max_evaluation_attempts() -> u32 {
    defaults().checkpoint.max_evaluation_attempts()
}

impl ProjectCheckpointConfig {
    fn settings(
        &self,
    ) -> Result<
        task_core::parent_checkpoint::CheckpointSettings,
        task_core::parent_checkpoint::SettingsError,
    > {
        task_core::parent_checkpoint::CheckpointSettings::new(
            self.children_per_checkpoint,
            self.budget_thresholds_pct.clone(),
            self.max_evaluation_attempts,
        )
    }
}

/// ```toml
/// [project_controller.retention]
/// enabled = true
/// archive_dir = "/local/celeris/state/retention-archive"
/// interval_secs = 3600
/// wake_keep_secs = 604800
/// decision_keep_secs = 2592000
/// decision_keep_latest = 256
/// compare_keep_secs = 2592000
/// batch_rows = 2000
/// max_rows_per_pass = 5000
/// ```
/// P4-D（ADR 2026-11-05-phase4-p4d-retention）。`enabled = true` なら `archive_dir` は必須（消す行を先に書く）。
/// 0 は設定の誤り。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectRetentionConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub archive_dir: Option<std::path::PathBuf>,
    #[serde(default = "r_interval")]
    pub interval_secs: u64,
    #[serde(default = "r_wake")]
    pub wake_keep_secs: u64,
    #[serde(default = "r_decision")]
    pub decision_keep_secs: u64,
    #[serde(default = "r_latest")]
    pub decision_keep_latest: usize,
    #[serde(default = "r_compare")]
    pub compare_keep_secs: u64,
    #[serde(default = "r_batch")]
    pub batch_rows: usize,
    #[serde(default = "r_max")]
    pub max_rows_per_pass: usize,
}

fn r() -> task_core::project_retention::RetentionPolicy {
    task_core::project_retention::RetentionPolicy::default()
}
fn r_interval() -> u64 {
    3600
}
fn r_wake() -> u64 {
    r().wake_keep_secs
}
fn r_decision() -> u64 {
    r().decision_keep_secs
}
fn r_latest() -> usize {
    r().decision_keep_latest
}
fn r_compare() -> u64 {
    r().compare_keep_secs
}
fn r_batch() -> usize {
    r().batch_rows
}
fn r_max() -> usize {
    r().max_rows_per_pass
}

impl Default for ProjectRetentionConfig {
    fn default() -> Self {
        let p = r();
        Self {
            enabled: false,
            archive_dir: None,
            interval_secs: r_interval(),
            wake_keep_secs: p.wake_keep_secs,
            decision_keep_secs: p.decision_keep_secs,
            decision_keep_latest: p.decision_keep_latest,
            compare_keep_secs: p.compare_keep_secs,
            batch_rows: p.batch_rows,
            max_rows_per_pass: p.max_rows_per_pass,
        }
    }
}

impl ProjectRetentionConfig {
    fn policy(&self) -> task_core::project_retention::RetentionPolicy {
        task_core::project_retention::RetentionPolicy {
            wake_keep_secs: self.wake_keep_secs,
            decision_keep_secs: self.decision_keep_secs,
            decision_keep_latest: self.decision_keep_latest,
            compare_keep_secs: self.compare_keep_secs,
            batch_rows: self.batch_rows,
            max_rows_per_pass: self.max_rows_per_pass,
        }
    }

    fn validate(&self) -> Result<(), ConfigError> {
        self.policy()
            .validate()
            .map_err(|e| ConfigError::Invalid(format!("[project_controller.retention] {e}")))?;
        if self.interval_secs == 0 {
            return Err(ConfigError::Invalid(
                "[project_controller.retention] interval_secs must be greater than 0".into(),
            ));
        }
        if self.enabled
            && self
                .archive_dir
                .as_ref()
                .is_none_or(|d| d.as_os_str().is_empty() || !d.is_absolute())
        {
            return Err(ConfigError::Invalid(
                "[project_controller.retention] archive_dir (absolute path) is required when enabled = true"
                    .into(),
            ));
        }
        Ok(())
    }

    fn settings(&self) -> Option<task_dispatch::project_controller::ProjectRetentionSettings> {
        if !self.enabled {
            return None;
        }
        Some(
            task_dispatch::project_controller::ProjectRetentionSettings {
                policy: self.policy(),
                archive_dir: self.archive_dir.clone()?,
                interval_secs: self.interval_secs,
            },
        )
    }
}

/// ADR 2026-11-06-budget-usd-caps D2: `[budget_rates."<model の接頭辞>"]`。単価表に無い model の換算単価
/// （100 万 token あたりの USD。4 欄すべて必須）。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetRateConfig {
    pub input_per_million: f64,
    pub output_per_million: f64,
    pub cache_read_per_million: f64,
    pub cache_write_per_million: f64,
}

/// `[budget_rates]` を検査して換算単価の集合にする。単価表で 4 種すべての単価がある接頭辞は `Err`。
pub fn budget_rates_from(
    rows: &std::collections::BTreeMap<String, BudgetRateConfig>,
) -> Result<task_core::pricing::BudgetRates, ConfigError> {
    task_core::pricing::BudgetRates::new(rows.iter().map(|(prefix, r)| {
        (
            prefix.clone(),
            task_core::pricing::BudgetRate {
                input_per_million: r.input_per_million,
                output_per_million: r.output_per_million,
                cache_read_per_million: r.cache_read_per_million,
                cache_write_per_million: r.cache_write_per_million,
            },
        )
    }))
    .map_err(|e| ConfigError::Invalid(format!("[budget_rates] {e}")))
}

/// ```toml
/// [project_controller.budget]
/// max_cos_inputs_per_day = 10
/// max_roots_per_day = 5
/// max_no_progress_decisions = 5
/// max_same_failure_repeats = 3
/// max_invalid_decisions = 3
/// max_usd_per_day = 100.0
/// ttl_secs = 259200
/// self_improvement_max_usd_total = <USD>
/// self_improvement_max_attempts = <回>
/// self_improvement_max_concurrent = <件>
/// ```
/// 0 は設定の誤り（上限なしにはしない。I12）。`self_improvement_*` の 3 欄（ADR 2026-12-16-objective-decision-loop D3）は
/// 既定値を持たず、書かなければ未設定（`task_ops::project_budget::self_improvement_within` が `CapUnset` で止める）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectBudgetConfig {
    #[serde(default = "b_cos")]
    pub max_cos_inputs_per_day: u32,
    #[serde(default = "b_roots")]
    pub max_roots_per_day: u32,
    #[serde(default = "b_no_progress")]
    pub max_no_progress_decisions: u32,
    #[serde(default = "b_same")]
    pub max_same_failure_repeats: u32,
    #[serde(default = "b_invalid")]
    pub max_invalid_decisions: u32,
    /// 1 日（UTC）の換算費用の上限（USD 相当。有限で > 0。ADR 2026-11-06-budget-usd-caps D4）。
    #[serde(default = "b_usd")]
    pub max_usd_per_day: f64,
    #[serde(default = "b_ttl")]
    pub ttl_secs: u64,
    /// 自己改善の累計費用の上限（USD 相当。有限で > 0。日で切らない）。
    #[serde(default)]
    pub self_improvement_max_usd_total: Option<f64>,
    /// 自己改善の試行数の上限（`adopt` 由来の集合の root の数。`task.retry` の後継も 1 試行）。
    #[serde(default)]
    pub self_improvement_max_attempts: Option<u32>,
    /// 自己改善の同時実行枠（集合の root のうち終端でないものの数）。
    #[serde(default)]
    pub self_improvement_max_concurrent: Option<u32>,
}

fn b() -> task_ops::project_budget::BudgetLimits {
    task_ops::project_budget::BudgetLimits::default()
}
fn b_cos() -> u32 {
    b().max_cos_inputs_per_day
}
fn b_roots() -> u32 {
    b().max_roots_per_day
}
fn b_no_progress() -> u32 {
    b().max_no_progress_decisions
}
fn b_same() -> u32 {
    b().max_same_failure_repeats
}
fn b_invalid() -> u32 {
    b().max_invalid_decisions
}
fn b_usd() -> f64 {
    b().max_usd_per_day_micros as f64 / MICROS_PER_USD
}

const MICROS_PER_USD: f64 = 1_000_000.0;

/// USD の小数を micro-USD に直す（四捨五入。上限の値に使う）。
pub(super) fn usd_to_micros(usd: f64) -> u64 {
    (usd * MICROS_PER_USD).round() as u64
}
fn b_ttl() -> u64 {
    b().ttl_secs
}

impl Default for ProjectBudgetConfig {
    fn default() -> Self {
        let l = b();
        Self {
            max_cos_inputs_per_day: l.max_cos_inputs_per_day,
            max_roots_per_day: l.max_roots_per_day,
            max_no_progress_decisions: l.max_no_progress_decisions,
            max_same_failure_repeats: l.max_same_failure_repeats,
            max_invalid_decisions: l.max_invalid_decisions,
            max_usd_per_day: l.max_usd_per_day_micros as f64 / MICROS_PER_USD,
            ttl_secs: l.ttl_secs,
            self_improvement_max_usd_total: None,
            self_improvement_max_attempts: None,
            self_improvement_max_concurrent: None,
        }
    }
}

impl ProjectBudgetConfig {
    pub fn limits(&self) -> task_ops::project_budget::BudgetLimits {
        task_ops::project_budget::BudgetLimits {
            max_cos_inputs_per_day: self.max_cos_inputs_per_day,
            max_roots_per_day: self.max_roots_per_day,
            max_no_progress_decisions: self.max_no_progress_decisions,
            max_same_failure_repeats: self.max_same_failure_repeats,
            max_invalid_decisions: self.max_invalid_decisions,
            max_usd_per_day_micros: usd_to_micros(self.max_usd_per_day),
            ttl_secs: self.ttl_secs,
            self_improvement_max_usd_total_micros: self
                .self_improvement_max_usd_total
                .map(usd_to_micros),
            self_improvement_max_attempts: self.self_improvement_max_attempts,
            self_improvement_max_concurrent: self.self_improvement_max_concurrent,
        }
    }

    /// TS の判定に渡す上限（snapshot の今日の残り・進捗なしの上限）。
    pub fn decider_limits(&self) -> task_dispatch::project_decider_ts::DeciderLimits {
        let snapshot = task_core::project_proposal::SnapshotLimits {
            max_no_progress_decisions: self.max_no_progress_decisions,
            ..Default::default()
        };
        task_dispatch::project_decider_ts::DeciderLimits {
            snapshot,
            max_cos_inputs_per_day: self.max_cos_inputs_per_day,
            max_roots_per_day: self.max_roots_per_day,
        }
    }
}

fn defaults() -> task_dispatch::project_controller::ProjectControllerSettings {
    task_dispatch::project_controller::ProjectControllerSettings::default()
}
fn d_coalesce() -> u64 {
    defaults().coalesce_secs
}
fn d_lease() -> u64 {
    defaults().lease_secs
}
fn d_max_eval() -> usize {
    defaults().max_evaluations_per_tick
}
fn d_retry_base() -> u64 {
    defaults().retry_base_secs
}
fn d_retry_max() -> u64 {
    defaults().retry_max_secs
}
fn d_max_retries() -> u32 {
    defaults().max_retries
}
fn d_max_inputs() -> u32 {
    defaults().max_cos_inputs_open_per_project
}

impl ProjectControllerConfig {
    pub(super) fn validate(&self) -> Result<(), ConfigError> {
        let positive = [
            ("lease_secs", self.lease_secs),
            (
                "max_evaluations_per_tick",
                self.max_evaluations_per_tick as u64,
            ),
            ("retry_base_secs", self.retry_base_secs),
            (
                "max_cos_inputs_open_per_project",
                u64::from(self.max_cos_inputs_open_per_project),
            ),
        ];
        let b = &self.budget;
        let budget = [
            (
                "max_cos_inputs_per_day",
                u64::from(b.max_cos_inputs_per_day),
            ),
            ("max_roots_per_day", u64::from(b.max_roots_per_day)),
            (
                "max_no_progress_decisions",
                u64::from(b.max_no_progress_decisions),
            ),
            (
                "max_same_failure_repeats",
                u64::from(b.max_same_failure_repeats),
            ),
            ("max_invalid_decisions", u64::from(b.max_invalid_decisions)),
            ("ttl_secs", b.ttl_secs),
            // 未設定は 0 ではない（述語が止める）。
            (
                "self_improvement_max_attempts",
                b.self_improvement_max_attempts.map_or(1, u64::from),
            ),
            (
                "self_improvement_max_concurrent",
                b.self_improvement_max_concurrent.map_or(1, u64::from),
            ),
        ];
        if let Some((name, _)) = budget.iter().find(|(_, v)| *v == 0) {
            return Err(ConfigError::Invalid(format!(
                "[project_controller.budget] {name} must be greater than 0"
            )));
        }
        for (name, usd) in [
            ("max_usd_per_day", Some(b.max_usd_per_day)),
            (
                "self_improvement_max_usd_total",
                b.self_improvement_max_usd_total,
            ),
        ] {
            if let Some(usd) = usd
                && !(usd.is_finite() && usd > 0.0)
            {
                return Err(ConfigError::Invalid(format!(
                    "[project_controller.budget] {name} must be a finite number greater than 0 (got {usd})"
                )));
            }
        }
        if let Some((name, _)) = positive.iter().find(|(_, v)| *v == 0) {
            return Err(ConfigError::Invalid(format!(
                "[project_controller] {name} must be greater than 0"
            )));
        }
        if self.retry_max_secs < self.retry_base_secs {
            return Err(ConfigError::Invalid(
                "[project_controller] retry_max_secs must be >= retry_base_secs".into(),
            ));
        }
        self.retention.validate()?;
        self.checkpoint
            .settings()
            .map_err(|e| ConfigError::Invalid(e.to_string()))?;
        if self.allowed_project_ids.iter().any(|p| p.trim().is_empty()) {
            return Err(ConfigError::Invalid(
                "[project_controller] allowed_project_ids must not contain blank ids".into(),
            ));
        }
        Ok(())
    }

    /// dispatcher に渡す実効値。
    pub fn settings(&self) -> task_dispatch::project_controller::ProjectControllerSettings {
        task_dispatch::project_controller::ProjectControllerSettings {
            enabled: self.enabled,
            coalesce_secs: self.coalesce_secs,
            lease_secs: self.lease_secs,
            max_evaluations_per_tick: self.max_evaluations_per_tick,
            retry_base_secs: self.retry_base_secs,
            retry_max_secs: self.retry_max_secs,
            max_retries: self.max_retries,
            max_cos_inputs_open_per_project: self.max_cos_inputs_open_per_project,
            budget: self.budget.limits(),
            retention: self.retention.settings(),
            // validate を通った値だけが来る（範囲外は設定エラーで daemon が起きない）。
            checkpoint: self.checkpoint.settings().unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 不変条件（ADR 2026-11-22-parent-checkpoint-evaluator D1.2）: `[project_controller.checkpoint]` は 3 欄だけで、
    /// 節が無ければ既定値、範囲外・未知の欄は設定エラー。base にはこの節が無く、値の誤りを検出する試験も無い。
    #[test]
    fn project_controller_checkpoint_config_section() {
        let c: ProjectControllerConfig = toml::from_str("").unwrap();
        assert_eq!(
            c.settings().checkpoint,
            task_core::parent_checkpoint::CheckpointSettings::default()
        );
        let c: ProjectControllerConfig = toml::from_str(
            "[checkpoint]\nchildren_per_checkpoint = 3\nbudget_thresholds_pct = [60]\nmax_evaluation_attempts = 1",
        )
        .unwrap();
        c.validate().unwrap();
        let s = c.settings().checkpoint;
        assert_eq!(s.children_per_checkpoint(), 3);
        assert_eq!(s.budget_thresholds_pct(), &[60]);
        assert_eq!(s.max_evaluation_attempts(), 1);
        for bad in [
            "[checkpoint]\nchildren_per_checkpoint = 0",
            "[checkpoint]\nchildren_per_checkpoint = 9",
            "[checkpoint]\nbudget_thresholds_pct = [80, 50]",
            "[checkpoint]\nbudget_thresholds_pct = [100]",
            "[checkpoint]\nmax_evaluation_attempts = 4",
        ] {
            let c: ProjectControllerConfig = toml::from_str(bad).unwrap();
            assert!(c.validate().is_err(), "{bad}");
        }
        assert!(
            toml::from_str::<ProjectControllerConfig>("[checkpoint]\nenabled = false").is_err()
        );
    }

    #[test]
    fn project_controller_config_defaults_and_unknown_field() {
        let c: ProjectControllerConfig = toml::from_str("").unwrap();
        assert!(!c.enabled);
        assert_eq!(c.settings(), defaults());
        assert!(toml::from_str::<ProjectControllerConfig>("goal = 1").is_err());
        let bad: ProjectControllerConfig = toml::from_str("lease_secs = 0").unwrap();
        assert!(bad.validate().is_err());
        let b: ProjectControllerConfig =
            toml::from_str("[budget]\nmax_roots_per_day = 1\nttl_secs = 60").unwrap();
        assert!(b.validate().is_ok());
        assert_eq!(b.settings().budget.max_roots_per_day, 1);
        assert_eq!(b.settings().budget.ttl_secs, 60);
        let zero: ProjectControllerConfig = toml::from_str("[budget]\nttl_secs = 0").unwrap();
        assert!(zero.validate().is_err());
        assert!(toml::from_str::<ProjectControllerConfig>("[budget]\nunknown = 1").is_err());
    }

    #[test]
    fn project_controller_retention_config_requires_archive_dir_and_positive_values() {
        let off: ProjectControllerConfig = toml::from_str("").unwrap();
        assert!(off.settings().retention.is_none());
        let no_dir: ProjectControllerConfig =
            toml::from_str("[retention]\nenabled = true").unwrap();
        assert!(no_dir.validate().is_err());
        let rel: ProjectControllerConfig =
            toml::from_str("[retention]\nenabled = true\narchive_dir = \"rel\"").unwrap();
        assert!(rel.validate().is_err());
        let zero: ProjectControllerConfig =
            toml::from_str("[retention]\nenabled = true\narchive_dir = \"/a\"\nbatch_rows = 0")
                .unwrap();
        assert!(zero.validate().is_err());
        let ok: ProjectControllerConfig = toml::from_str(
            "[retention]\nenabled = true\narchive_dir = \"/a\"\ndecision_keep_latest = 10",
        )
        .unwrap();
        assert!(ok.validate().is_ok());
        let s = ok.settings().retention.unwrap();
        assert_eq!(s.policy.decision_keep_latest, 10);
        assert_eq!(s.interval_secs, 3600);
        assert_eq!(s.archive_dir, std::path::PathBuf::from("/a"));
        assert!(toml::from_str::<ProjectControllerConfig>("[retention]\nunknown = 1").is_err());
    }

    /// ADR 2026-11-06-budget-usd-caps D4: 消した旧欄は読み込みエラー（メッセージに旧欄名が出る）。
    #[test]
    fn legacy_token_cap_is_rejected_on_load() {
        // LEGACY_REJECT
        let err =
            toml::from_str::<ProjectControllerConfig>("[budget]\nmax_tokens_per_day = 20000000") // LEGACY_REJECT
                .expect_err("removed field")
                .to_string();
        assert!(err.contains("max_tokens_per_day"), "{err}"); // LEGACY_REJECT
    }

    #[test]
    fn max_usd_per_day_default_is_100_and_must_be_finite_positive() {
        let c: ProjectControllerConfig = toml::from_str("").unwrap();
        assert_eq!(c.budget.max_usd_per_day, 100.0);
        assert_eq!(c.settings().budget.max_usd_per_day_micros, 100_000_000);
        let ok: ProjectControllerConfig =
            toml::from_str("[budget]\nmax_usd_per_day = 12.34").unwrap();
        assert!(ok.validate().is_ok());
        assert_eq!(ok.settings().budget.max_usd_per_day_micros, 12_340_000);
        for bad in ["0", "-1.0", "nan", "inf"] {
            let c: ProjectControllerConfig =
                toml::from_str(&format!("[budget]\nmax_usd_per_day = {bad}")).unwrap();
            let err = c.validate().unwrap_err().to_string();
            assert!(err.contains("max_usd_per_day"), "{bad}: {err}");
        }
    }

    /// ADR 2026-12-16-objective-decision-loop D3: 自己改善の累計の上限 3 欄は `BudgetLimits` に写り、書かなければ未設定の
    /// まま（既定値を持たない）。ほかの欄の値は変えない。3 欄は新しく、既存の試験は見ていない。
    #[test]
    fn decision_loop_budget_config_reads_the_three_caps_and_keeps_them_unset_by_default() {
        let unset: ProjectControllerConfig = toml::from_str("").unwrap();
        unset.validate().unwrap();
        assert_eq!(unset.settings().budget, b());
        let l = unset.settings().budget;
        assert_eq!(
            (
                l.self_improvement_max_usd_total_micros,
                l.self_improvement_max_attempts,
                l.self_improvement_max_concurrent
            ),
            (None, None, None)
        );
        let set: ProjectControllerConfig = toml::from_str(
            "[budget]\nself_improvement_max_usd_total = 12.34\n\
             self_improvement_max_attempts = 7\nself_improvement_max_concurrent = 1",
        )
        .unwrap();
        set.validate().unwrap();
        assert_eq!(
            set.settings().budget,
            task_ops::project_budget::BudgetLimits {
                self_improvement_max_usd_total_micros: Some(12_340_000),
                self_improvement_max_attempts: Some(7),
                self_improvement_max_concurrent: Some(1),
                ..b()
            }
        );
        // 1 欄だけ書いてもよい（残りは未設定で、述語が CapUnset で止める）。
        let one: ProjectControllerConfig =
            toml::from_str("[budget]\nself_improvement_max_attempts = 7").unwrap();
        one.validate().unwrap();
        assert_eq!(
            one.settings().budget.self_improvement_max_usd_total_micros,
            None
        );
    }

    #[test]
    fn decision_loop_budget_config_rejects_zero_and_non_finite_caps() {
        for (name, values) in [
            (
                "self_improvement_max_usd_total",
                &["0", "0.0", "-1.0", "nan", "inf", "-inf"][..],
            ),
            ("self_improvement_max_attempts", &["0"][..]),
            ("self_improvement_max_concurrent", &["0"][..]),
        ] {
            for bad in values {
                let c: ProjectControllerConfig =
                    toml::from_str(&format!("[budget]\n{name} = {bad}"))
                        .unwrap_or_else(|e| panic!("{name} = {bad}: {e}"));
                let err = c.validate().unwrap_err().to_string();
                assert!(err.contains(name), "{name} = {bad}: {err}");
            }
        }
        for name in [
            "self_improvement_max_attempts",
            "self_improvement_max_concurrent",
        ] {
            let err = toml::from_str::<ProjectControllerConfig>(&format!("[budget]\n{name} = -1"))
                .unwrap_err()
                .to_string();
            assert!(!err.contains("unknown field"), "{err}");
        }
    }

    fn rates(toml_src: &str) -> Result<task_core::pricing::BudgetRates, ConfigError> {
        let m: std::collections::BTreeMap<String, BudgetRateConfig> =
            toml::from_str(toml_src).unwrap();
        budget_rates_from(&m)
    }

    #[test]
    fn budget_rates_need_all_four_fields_and_reject_priced_table_rows() {
        let four = "input_per_million = 0.1\noutput_per_million = 0.2\n\
                    cache_read_per_million = 0.01\ncache_write_per_million = 0.1\n";
        // 単価表に無い local model は書ける。
        assert!(rates(&format!("[\"qwen3\"]\n{four}")).is_ok());
        // 4 欄のうち 1 つでも欠ければ読み込みエラー。
        assert!(
            toml::from_str::<std::collections::BTreeMap<String, BudgetRateConfig>>(
                "[\"qwen3\"]\ninput_per_million = 0.1\noutput_per_million = 0.2\n\
                 cache_read_per_million = 0.01\n"
            )
            .is_err()
        );
        // 未知の欄は読み込みエラー。
        assert!(
            toml::from_str::<std::collections::BTreeMap<String, BudgetRateConfig>>(&format!(
                "[\"qwen3\"]\n{four}extra = 1\n"
            ))
            .is_err()
        );
        // 負・NaN は読み込みエラー。
        assert!(rates("[\"qwen3\"]\ninput_per_million = -1.0\noutput_per_million = 0.2\ncache_read_per_million = 0.01\ncache_write_per_million = 0.1\n").is_err());
        // 単価表で 4 種すべての単価がある行に一致する接頭辞は読み込みエラー。
        let err = rates(&format!("[\"claude-sonnet\"]\n{four}"))
            .expect_err("table row must not be overridden")
            .to_string();
        assert!(err.contains("budget_rates"), "{err}");
    }
}
