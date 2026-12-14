//! celeris: デーモン本体（DESIGN §3, §5.2, ADR-0005 D7）。設定読込、ログ初期化、tick ループ。
//! 判断ロジックは `task-dispatch` にあり、ここはループと配線だけ。このファイルは入口（`mod` 宣言・
//! エラーと終了条件の型・再公開）で、配線の本体は `daemon` の下にある（module map は `daemon.rs`）。

mod accounts_admin;
pub mod browser_doctor;
pub mod chat_gc;
mod cluster_admin;
pub mod config;
pub mod control_path;
mod daemon;
/// ADR-0064 D3 / D5（Phase 110a）: 背景チェックポイントと定期バックアップ。
pub mod db_maintenance;
pub mod delivery;
pub mod delivery_writes;
pub mod doc_gardener;
/// ADR-0040 D4（Phase 47）: インスタンスの役割（active / standby / draining / verify）とライブ引き継ぎ。
pub mod instance;
/// ADR-0047 D4（Phase 62）: 知識の自動メンテナンス（決定的なトリガと適用。LLM は `langmem` アダプタの中）。
pub mod knowledge_curation;
pub mod knowledge_gc;
pub mod knowledge_maint;
/// ADR 2026-10-06 D4: 利用可能モデルの発見（HTTP・コマンド実行。解析と保存は task-core）。
pub mod model_discovery;
/// ADR-0037（Phase 39）: 人の判断が要るときだけ Discord に知らせる（判定は決定的、送信は spawn）。
pub mod notify;
/// ADR-0040 D6（Phase 48）: `[selfdeploy] releases_dir` を読む／`promote.sh` を起こす。
pub mod release_notes;
pub mod releases;
/// ADR-0033 D3（Phase 25）: 報告の圧縮（まとめの run を起こす決定的な判断）。
pub mod reports;
mod single_flight;

use std::path::Path;
use std::sync::Arc;
use task_api::ApiError;

use task_core::{DaemonMode, SharedRole, SqliteStore, StoreError};
use task_dispatch::DispatchError;
use time::OffsetDateTime;

pub use config::{Config, ConfigError, Overrides};
pub use daemon::adapters::{build_harness_adapters, secret_usage};
pub use daemon::admin::{local_settings_changed, reload_providers};
pub use daemon::api::{api_settings, bind_reuseport, config_view};
pub use daemon::bootstrap::{
    build_daemon_dispatcher, build_dispatcher, seed_cron_if_empty, seed_org_if_empty,
};
pub use daemon::clusters::{ClusterMasters, wire_cluster_liveness_hooks};
pub use daemon::run::{DaemonTestHooks, run, run_with_test_hooks};
pub use daemon::script_exhaustive::{
    EXHAUSTIVE_CALL_GAP, EXHAUSTIVE_CONSECUTIVE_ERRORS, EXHAUSTIVE_PROGRESS_EVERY,
    EXHAUSTIVE_TIMEOUT_BACKOFF, EXHAUSTIVE_WALL_LIMIT, ExhaustiveOutcome, ExhaustiveTuning,
    TargetProbe as ExhaustiveTargetProbe, TargetState as ExhaustiveTargetState,
    drive as exhaustive_drive,
};
pub use daemon::script_layer::{
    RECONCILE_INTERVAL as SCRIPT_RECONCILE_INTERVAL, STARTUP_ACTOR as SCRIPT_STARTUP_ACTOR,
    ScriptGenerations, restore_reason as script_restore_reason,
};
pub use daemon::script_policy::ScriptPolicy;
pub use instance::InstanceIdentity;

/// ADR 2026-10-11 D6: one pass of the daemon's stranded-branch sweep (the same records the periodic
/// job builds from the store and the project repositories). Returns the number of changed rows.
pub fn sweep_stranded_branches(store: &SqliteStore, now: OffsetDateTime) -> Result<usize, String> {
    daemon::stranded_sweep::run(store, now)
}

pub(crate) use daemon::secrets::resolve_secret;

#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    #[error("browser runtime recovery: {0}")]
    BrowserRuntimeRecovery(#[from] std::io::Error),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("store: {0}")]
    Store(#[from] StoreError),
    #[error("dispatch: {0}")]
    Dispatch(#[from] DispatchError),
    #[error("api: {0}")]
    Api(#[from] ApiError),
    /// ADR-0095 D5: worker の run から DB を読み取り専用にできない（起動しない）。
    #[error("worker db guard: {0}")]
    DbGuard(String),
    #[error("CoS external operation recovery: {0}")]
    CosOperationRecovery(String),
}

/// Register this daemon instance, then recover only runtimes owned by dead or stale instances.
/// This is the startup path used by `run`, before the dispatcher's first tick.
pub fn start_instance(
    store: Arc<SqliteStore>,
    identity: InstanceIdentity,
    role: SharedRole,
    config: &Config,
) -> Result<instance::Started, DaemonError> {
    let freshness = instance::freshness_window(config.tick(), config.lease_grace_secs);
    let now = OffsetDateTime::now_utc();
    let started = instance::Supervisor::start(
        store.clone(),
        identity.clone(),
        role,
        freshness,
        config.drain_timeout(),
        config.handoff.drain_force_abort,
        now,
    )?;
    if matches!(started, instance::Started::Running(_)) {
        let root = config
            .db
            .path
            .parent()
            .unwrap_or(Path::new("."))
            .join("browser-runtime");
        for row in store.instance_list()? {
            if row.instance_id == identity.instance_id
                || (row.is_fresh(now, freshness) && instance::pid_alive(row.pid))
            {
                continue;
            }
            let dir = root.join(&row.instance_id);
            if dir.is_dir() {
                let killed = task_worker::browser_runtime::reap_recorded(&dir)?;
                tracing::info!(instance_id = %row.instance_id, count = killed.len(), pids = ?killed,
                    "reaped recorded browser runtimes on daemon startup");
                std::fs::remove_dir(&dir)?;
            }
        }
    }
    Ok(started)
}

/// ループの終了条件。
#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    /// idle な tick で exit する（テスト・バッチ用）。
    pub until_idle: bool,
    /// tick 数の上限（0 = 無制限）。
    pub max_ticks: u64,
    /// ADR-0040 D3（Phase 47）: `--mode`。`verify` は本番のデータのコピーに対する検証専用
    /// （dispatch しない、ワーカーを起こさない、tick の裏方を動かさない、`daemon_instances` に書かない）。
    pub mode: DaemonMode,
    /// ADR-0040 D4: `--release <sha12>`。無ければ環境変数 `CELERIS_RELEASE`、それも無ければ `"dev"`。
    pub release: Option<String>,
}

/// ループ終了の理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Idle,
    MaxTicks,
    Signal,
    /// ADR-0040 D4: 引き継ぎのために `draining` になり、手元の run が 0 になった（または
    /// `[handoff] drain_timeout_secs` を超えて残りを abort した）。プロセスは exit 0 で終わる
    /// （systemd の `Restart=on-failure` では再起動されない）。
    Drained,
    /// ADR-0040 D4: 同じ `release` の `active` が既に動いていた。何もせず exit 3。
    DuplicateRelease,
    /// ADR-0040 付記（2026-10-02）: `release` が昇格されていない（`current` と一致せず、新しい
    /// `promoting.json` も無い）。DB を開かず（migration も handoff 要求もせず）exit 4。
    NotPromoted,
}

#[cfg(test)]
mod test_support;
#[cfg(test)]
#[path = "lib/tests.rs"]
mod tests;
