//! `ApiState`: ハンドラが共有するもの一式（API 専用のストア接続、設定の写し、デーモンの `watch`、SSE と replay の状態、
//! プロバイダ集計）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use task_core::{AccountAdapter, SqliteStore, StoreOptions};
use task_ops::daemon::DaemonSnapshot;
use task_ops::view::ViewContext;
use tokio::sync::watch;

use crate::middleware::{allowed_host_list, token_digest};
use crate::problem::ApiProblem;
use crate::stats::StatsState;
use crate::types::ConfigView;
use crate::{
    ApiError, ApiSettings, MAX_STREAMS, STREAM_HEARTBEAT_INTERVAL, STREAM_POLL_INTERVAL,
    STREAM_RESET_THRESHOLD,
};

/// SSE の上限と間隔。既定は api.md §4 の定数。テストでは短くしてよい。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamTuning {
    pub max_streams: usize,
    pub poll_interval: Duration,
    pub heartbeat_interval: Duration,
    pub reset_threshold: u64,
}

impl Default for StreamTuning {
    fn default() -> Self {
        Self {
            max_streams: MAX_STREAMS,
            poll_interval: STREAM_POLL_INTERVAL,
            heartbeat_interval: STREAM_HEARTBEAT_INTERVAL,
            reset_threshold: STREAM_RESET_THRESHOLD,
        }
    }
}

/// API のハンドラが共有する状態（`Clone` は `Arc` の複製）。
#[derive(Clone)]
pub struct ApiState {
    pub(crate) inner: Arc<Inner>,
    pub(crate) tuning: StreamTuning,
    /// ADR-0080 D5: browser の人の操作に要る鍵と broker。
    pub(crate) browser: Arc<crate::browser::BrowserApiConfig>,
    pub(crate) browser_readiness: Option<crate::browser_readiness::ReadinessProbe>,
    /// ADR-0101（P3-A）: identity の封緘。`None` なら identity API は 503 `identity_unavailable`。
    pub(crate) identity_sealer: Option<Arc<celeris_credentiald::identity_seal::IdentitySealer>>,
    pub(crate) live_grants: Arc<Mutex<HashMap<String, crate::browser_live::LiveGrantRecord>>>,
    /// ADR-0108 D5: 稼働中 session の registry（daemon が supervisor と共有する）。`None` なら
    /// restore は常に `isolation_required`。
    pub(crate) live_sessions: Option<Arc<dyn task_core::browser_isolation::LiveSessionRegistry>>,
    /// ADR 2026-11-02-ts-control-layer-boundary 付記 S5-1: daemon の generation の登録簿。`None` なら
    /// `POST /script/generations`・`…/retire` は 503 `script_runtime_unavailable`。
    pub(crate) script_generations: Option<crate::script_generations::SharedScriptGenerationControl>,
    /// Chat attachment configuration and live event wakeups, shared with SSE/upload routes.
    pub(crate) chat: Arc<crate::chat::ChatState>,
    /// ADR 2026-11-04-project-controller A1: `[project_controller]` の API 側の設定（許可リスト）。
    pub(crate) project_controller: Arc<crate::handlers::project_controller::ControllerApiConfig>,
    /// ADR 2026-10-07-browser-trusted-devices: 端末の期限・assertion の期限に使う時計（UNIX 秒）。
    /// 本番は壁時計。試験は `with_clock` で偽の時計に差し替える。
    pub(crate) clock: ApiClock,
}

/// 注入できる時計（UNIX 秒を返す）。
pub type ApiClock = Arc<dyn Fn() -> i64 + Send + Sync>;

fn system_clock() -> ApiClock {
    Arc::new(|| time::OffsetDateTime::now_utc().unix_timestamp())
}

impl Inner {
    /// 管理 API の token が 1 本でもあるか（無ければ loopback だけの無認証の構成）。
    pub(crate) fn auth_enabled(&self) -> bool {
        !self.token_digests.is_empty()
    }
}

pub(crate) struct Inner {
    pub(crate) store: Arc<SqliteStore>,
    /// `[[api.tokens]]` の SHA-256 と主体（ADR 2026-10-27-api-principals）。空なら認証しない。
    pub(crate) token_digests: Vec<([u8; 32], crate::principal::Principal)>,
    /// MCP 専用 token の SHA-256。
    pub(crate) mcp_token_digest: Option<[u8; 32]>,
    pub(crate) allowed_hosts: Vec<String>,
    pub(crate) journal_mode: String,
    pub(crate) busy_timeout_ms: u64,
    /// ADR-0064 D1: `/proc/self/mountinfo` から引けた範囲の DB のファイルシステムとマウントソース
    /// （`GET /health` の `db.filesystem` / `db.device`）。判定できない環境（`/proc` が無い等）では
    /// `None`。DB の絶対パス自体は `/health` に出さない（無認証のため。認証済みの `/config` が既に
    /// 返している）。
    pub(crate) db_mount: Option<task_core::mountinfo::MountInfo>,
    /// store を開いた DB の path。読み取り専用の view（`task_ops::routing_stage`）が別接続で開き、chat 添付の
    /// `ChatAttachmentStore::open` にも渡す（ADR 2026-11-19-chat-attachment-store-connection D1）。
    pub(crate) db_path: std::path::PathBuf,
    pub(crate) view: ViewContext,
    pub(crate) config_view: ConfigView,
    /// ADR-0016 M3: `POST /tasks` の省略値を埋める `[[roles]]`。
    pub(crate) roles: Vec<task_core::RoleSpec>,
    /// ADR-0027 D1: `POST /tasks` の `genre` の検証・既定解決に使う `[[genres]]`。
    pub(crate) genres: Vec<task_core::GenreSpec>,
    /// Phase 30（ADR-0033 D4 追記）: 対話は常にこの分野で走る（ノードの `genre` は使わない）。
    pub(crate) conversation_genre: String,
    pub(crate) celeris_version: String,
    pub(crate) admin_tx: Option<tokio::sync::mpsc::Sender<crate::admin::AdminRequest>>,
    pub(crate) accounts_roots: HashMap<AccountAdapter, std::path::PathBuf>,
    pub(crate) max_runs_per_account: usize,
    /// ADR-0030 D1: `[secrets] dir`。`None` なら管理系は 409 `secrets_unavailable`。
    pub(crate) secrets_dir: Option<std::path::PathBuf>,
    /// ADR-0030 D3: 秘密 id → `used_by`（celeris が設定から渡す）。
    pub(crate) secret_usage: HashMap<String, Vec<crate::types::SecretUse>>,
    /// ADR-0033 D6（GUI 監査対応 Phase 29）: `[memory] dir`。`None` なら `GET /org/{id}/memory` は 409。
    pub(crate) memory_dir: Option<std::path::PathBuf>,
    /// `[notify]`（`crate::NotifySettings` の集約の時刻を読んだもの）。
    pub(crate) notify: NotifyState,
    /// ADR-0040 D6（Phase 48）: `[selfdeploy] releases_dir` を読む係（celeris が渡す）。`None` なら
    /// `GET /releases` は空、`POST /releases/{sha12}/promote` は 409。
    pub(crate) releases: Option<crate::releases::SharedReleaseSource>,
    pub(crate) integration_releases_dir: Option<std::path::PathBuf>,
    /// ADR-0040 D4（Phase 47）: `GET /health` の `release` / `mode` と、管理 API の 503 に使う役割。
    pub(crate) release: String,
    pub(crate) cos_policy_version: Option<String>,
    pub(crate) mode: task_core::DaemonMode,
    pub(crate) role: task_core::SharedRole,
    /// ADR-0043 D5（Phase 54）: `[github]`（`gh` の場所と merge の方法）。
    pub(crate) github: crate::GithubSettings,
    /// ADR-0044 D7（Phase 57）: 既定の文書リポジトリを作る場所の根（`~/workspace`）。
    pub(crate) docs_repo_root: Option<std::path::PathBuf>,
    pub(crate) documentation_state_dir: std::path::PathBuf,
    /// ADR-0047 D1（Phase 61）: `[knowledge] root`。`None` なら `/knowledge/*` は 409。
    pub(crate) knowledge_root: Option<std::path::PathBuf>,
    /// ADR-0053 D4（Phase 65）: `GET /llm/sources`。`None` なら 409 `llm_proxy_unavailable`。
    pub(crate) llm_sources: Option<crate::llm_sources::SharedLlmSourcesReader>,
    pub(crate) harnesses: Option<crate::harnesses::SharedHarnessesReader>,
    pub(crate) model_discovery: Option<crate::model_catalog::SharedModelDiscoveryHook>,
    /// `account_write` の一覧が `spawn_blocking` の中で使うので `Arc` で持つ。
    pub(crate) account_stats: Arc<Mutex<crate::stats::AccountStatsState>>,
    /// ADR-0079 D3 / D11（Phase R4a）: `[execution.tree]`（木の view の上限の使用率）。
    pub(crate) tree_limits: task_core::TreeLimits,
    /// ADR 2026-11-06-budget-usd-caps D2: `[budget_rates]`。
    pub(crate) budget_rates: task_core::pricing::BudgetRates,
    /// ADR 2026-10-14-local-machine-settings: ローカルマシンの行の表示値と path 検証の保護 path。
    pub(crate) local_machine: crate::LocalMachineSettings,
    pub(crate) instance_id: String,
    pub(crate) started_at: String,
    pub(crate) daemon: watch::Receiver<Option<DaemonSnapshot>>,
    pub(crate) shutdown: watch::Sender<bool>,
    pub(crate) streams: AtomicUsize,
    pub(crate) stream_polls: AtomicU64,
    pub(crate) replay_running: AtomicBool,
    /// `account_write` の一覧が `spawn_blocking` の中で使うので `Arc` で持つ。
    pub(crate) stats: Arc<Mutex<StatsState>>,
}

impl ApiState {
    /// API 専用の `SqliteStore` を開き（`open_with`）、`journal_mode` を実測して状態を作る。
    pub fn new(
        settings: ApiSettings,
        daemon: watch::Receiver<Option<DaemonSnapshot>>,
    ) -> Result<Self, ApiError> {
        let notify = NotifyState::new(settings.notify.clone())?;
        let store = SqliteStore::open_with(
            &settings.db_path,
            StoreOptions {
                busy_timeout: settings.busy_timeout,
                background_checkpoint: settings.background_checkpoint,
                ..StoreOptions::default()
            },
        )?;
        let journal_mode = measure_journal_mode(&settings)?;
        let db_mount = detect_db_mount(&settings.db_path);
        let (shutdown, _) = watch::channel(false);
        let browser = Arc::new(settings.browser.clone());
        let inner = Inner {
            store: Arc::new(store),
            token_digests: settings
                .tokens
                .iter()
                .map(|t| (token_digest(&t.token), t.principal.clone()))
                .collect(),
            mcp_token_digest: settings.mcp_token.as_deref().map(token_digest),
            allowed_hosts: allowed_host_list(settings.listen, &settings.allowed_hosts),
            journal_mode,
            busy_timeout_ms: u64::try_from(settings.busy_timeout.as_millis()).unwrap_or(u64::MAX),
            db_mount,
            db_path: settings.db_path.clone(),
            view: settings.view,
            config_view: settings.config_view,
            roles: settings.roles,
            genres: settings.genres,
            conversation_genre: settings.conversation_genre,
            celeris_version: settings.celeris_version,
            admin_tx: settings.admin_tx,
            accounts_roots: settings.accounts_roots,
            max_runs_per_account: settings.max_runs_per_account,
            secrets_dir: settings.secrets_dir,
            secret_usage: settings.secret_usage,
            memory_dir: settings.memory_dir,
            notify,
            releases: settings.releases,
            integration_releases_dir: settings.integration_releases_dir,
            release: settings.release,
            cos_policy_version: settings.cos_policy_version,
            mode: settings.mode,
            role: settings.role,
            github: settings.github,
            docs_repo_root: settings.docs_repo_root,
            documentation_state_dir: settings
                .documentation_state_dir
                .unwrap_or_else(task_ops::docs_maintenance::state_root),
            knowledge_root: settings.knowledge_root,
            llm_sources: settings.llm_sources,
            harnesses: settings.harnesses,
            model_discovery: settings.model_discovery,
            tree_limits: settings.tree_limits,
            budget_rates: settings.budget_rates,
            local_machine: settings.local_machine,
            account_stats: Arc::new(Mutex::new(crate::stats::AccountStatsState::default())),
            instance_id: settings.instance_id,
            started_at: settings.started_at,
            daemon,
            shutdown,
            streams: AtomicUsize::new(0),
            stream_polls: AtomicU64::new(0),
            replay_running: AtomicBool::new(false),
            stats: Arc::new(Mutex::new(StatsState::default())),
        };
        Ok(Self {
            inner: Arc::new(inner),
            tuning: StreamTuning::default(),
            browser,
            browser_readiness: None,
            identity_sealer: None,
            live_sessions: None,
            script_generations: None,
            project_controller: Arc::default(),
            chat: Arc::new(crate::chat::ChatState::default()),
            live_grants: Arc::new(Mutex::new(HashMap::new())),
            clock: system_clock(),
        })
    }

    /// D5: daemon 自身の設定・環境で行う読み取り専用点検を結線する。
    pub fn with_browser_readiness(
        mut self,
        probe: crate::browser_readiness::ReadinessProbe,
    ) -> Self {
        self.browser_readiness = Some(probe);
        self
    }

    /// ADR-0080 D5: browser の鍵・broker を差し替える（テストと、起動後に broker を結線する経路）。
    pub fn with_browser(mut self, browser: crate::browser::BrowserApiConfig) -> Self {
        self.browser = Arc::new(browser);
        self
    }

    /// Attachments are unavailable until daemon wiring provides a data directory.
    pub fn with_chat_attachments(
        mut self,
        data_dir: std::path::PathBuf,
        limits: task_core::chat::attachments::ChatAttachmentLimits,
    ) -> Self {
        let mut chat = (*self.chat).clone();
        chat.attachment_data_dir = Some(data_dir);
        chat.attachment_limits = limits;
        self.chat = Arc::new(chat);
        self
    }

    /// ADR 2026-11-04-project-controller A1: 案件の controller を有効にできる案件（`allowed_project_ids`）。
    pub fn with_project_controller(
        mut self,
        enabled: bool,
        allowed_project_ids: Vec<String>,
    ) -> Self {
        self.project_controller =
            Arc::new(crate::handlers::project_controller::ControllerApiConfig {
                enabled,
                allowed_project_ids,
                budget: self.project_controller.budget.clone(),
            });
        self
    }

    /// 第 3 フェーズ P2-J: `[project_controller.budget]` の実効値（`GET …/controller` の `summary.budget_limits`）。
    pub fn with_project_controller_budget(
        mut self,
        budget: task_ops::project_budget::BudgetLimits,
    ) -> Self {
        let mut pc = (*self.project_controller).clone();
        pc.budget = budget;
        self.project_controller = Arc::new(pc);
        self
    }

    /// cos-run may disable new chat input from its `[cos]` setting at this one API gate.
    pub fn with_cos_enabled(mut self, enabled: bool) -> Self {
        let mut chat = (*self.chat).clone();
        chat.enabled = enabled;
        self.chat = Arc::new(chat);
        self
    }

    /// ADR-0101（P3-A）: credentiald の identity 封緘を結線する。
    pub fn with_identity_sealer(
        mut self,
        sealer: Arc<celeris_credentiald::identity_seal::IdentitySealer>,
    ) -> Self {
        self.identity_sealer = Some(sealer);
        self
    }

    /// ADR-0108 D5: 稼働中 session の registry を結線する。
    pub fn with_live_sessions(
        mut self,
        registry: Arc<dyn task_core::browser_isolation::LiveSessionRegistry>,
    ) -> Self {
        self.live_sessions = Some(registry);
        self
    }

    /// 付記 S5-1: generation の登録簿を結線する（daemon が `[script]` のあるときに渡す）。
    pub fn with_script_generations(
        mut self,
        control: crate::script_generations::SharedScriptGenerationControl,
    ) -> Self {
        self.script_generations = Some(control);
        self
    }

    /// 時計を差し替える（試験用。本番は壁時計のまま）。信頼端末の期限と、その端点の assertion の期限に効く。
    pub fn with_clock(mut self, clock: ApiClock) -> Self {
        self.clock = clock;
        self
    }

    /// 時計の現在時刻（UNIX 秒）。
    pub(crate) fn now_secs(&self) -> i64 {
        (self.clock)()
    }

    /// SSE の上限と間隔を差し替える（テスト用。本番は既定値のまま）。
    pub fn with_stream_tuning(mut self, tuning: StreamTuning) -> Self {
        self.tuning = tuning;
        self
    }

    /// SSE の購読ループが `events_since` を呼んだ累計回数（購読解除でポーリングが止まることの確認用）。
    pub fn stream_poll_count(&self) -> u64 {
        self.inner.stream_polls.load(Ordering::SeqCst)
    }

    /// ADR-0133 付記: API の store が書き込み接続・読み取り接続を取った累計（回帰試験が
    /// 「GET が書き込み接続を何回取るか」を処理件数で固定する）。
    pub fn store_lock_counts(&self) -> task_core::LockCounts {
        self.inner.store.lock_counts()
    }

    /// 現在開いている SSE 接続の数。
    pub fn active_streams(&self) -> usize {
        self.inner.streams.load(Ordering::SeqCst)
    }

    /// 全 SSE 接続を閉じる（celeris の停止時。`serve` は shutdown で呼ぶ）。以後の購読もすぐ閉じる。
    pub fn close_streams(&self) {
        self.inner.shutdown.send_replace(true);
    }

    /// 設定された cluster の id の一覧（blocking の区間の前に写す。例: CoS の dispatch）。
    pub(crate) fn cluster_ids(&self) -> Vec<String> {
        self.inner
            .config_view
            .clusters
            .iter()
            .map(|c| c.id.clone())
            .collect()
    }

    pub(crate) fn snapshot(&self) -> Option<DaemonSnapshot> {
        self.inner.daemon.borrow().clone()
    }

    /// ADR 2026-10-11-task-wait-reasons D4: 最後の tick の dispatcher のメモリの見送り理由（古い snapshot は空）。
    pub(crate) fn memory_waits(&self) -> task_ops::wait::MemoryWaits<'static> {
        task_ops::wait::MemoryWaits::from_snapshot(
            self.inner.daemon.borrow().as_ref(),
            time::OffsetDateTime::now_utc(),
        )
        // ADR 2026-11-24-paused-children-free-child-slots D3: daemon と同じ実効の上限で枠の待ちを出す。
        .with_child_slot_limit(self.inner.tree_limits.max_parallel_child_tasks)
    }

    /// DB を使う同期処理を `spawn_blocking` で実行する。
    pub(crate) async fn blocking<T, F>(&self, f: F) -> Result<T, ApiProblem>
    where
        T: Send + 'static,
        F: FnOnce(&SqliteStore) -> Result<T, ApiProblem> + Send + 'static,
    {
        crate::problem::blocking(Arc::clone(&self.inner.store), f).await
    }

    /// account の plan と作用（`account_write`）が読む欄を写す（ADR 2026-11-19-cos-handlers-remaining-edges D2）。
    pub(crate) fn account_env(&self) -> crate::account_write::AccountEnv<'_> {
        crate::account_write::AccountEnv {
            accounts_roots: &self.inner.accounts_roots,
            admin_tx: self.inner.admin_tx.as_ref(),
            max_runs_per_account: self.inner.max_runs_per_account,
            store: &self.inner.store,
            daemon: &self.inner.daemon,
            account_stats: &self.inner.account_stats,
            stats: &self.inner.stats,
        }
    }

    /// `POST /replay` の同時実行を 1 つに制限する。実行中なら `None`。
    pub(crate) fn try_begin_replay(&self) -> Option<ReplayGuard> {
        self.inner
            .replay_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| ReplayGuard {
                inner: Arc::clone(&self.inner),
            })
    }

    /// SSE の接続枠を 1 つ取る。上限なら `None`。
    pub(crate) fn try_open_stream(&self) -> Option<StreamSlot> {
        let max = self.tuning.max_streams;
        self.inner
            .streams
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                (n < max).then_some(n + 1)
            })
            .ok()
            .map(|_| StreamSlot {
                inner: Arc::clone(&self.inner),
            })
    }
}

pub(crate) struct ReplayGuard {
    inner: Arc<Inner>,
}

impl Drop for ReplayGuard {
    fn drop(&mut self) {
        self.inner.replay_running.store(false, Ordering::SeqCst);
    }
}

pub(crate) struct StreamSlot {
    inner: Arc<Inner>,
}

impl Drop for StreamSlot {
    fn drop(&mut self) {
        self.inner.streams.fetch_sub(1, Ordering::SeqCst);
    }
}

/// `PRAGMA journal_mode` の実測値(WAL はファイルに持続する設定なので、別接続で読んでも同じ値になる)。
fn measure_journal_mode(settings: &ApiSettings) -> Result<String, ApiError> {
    let conn = rusqlite::Connection::open(&settings.db_path)?;
    conn.busy_timeout(settings.busy_timeout)?;
    let mode: String = conn.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    Ok(mode.to_ascii_lowercase())
}

/// ADR-0064 D1: `db_path` の親ディレクトリを含むマウント点のファイルシステム・ソースを
/// `/proc/self/mountinfo` から引く。読めない・一致しない環境では `None`（`GET /health` の
/// `db.filesystem` / `db.device` はそのとき `null`）。
fn detect_db_mount(db_path: &std::path::Path) -> Option<task_core::mountinfo::MountInfo> {
    let dir = db_path.parent().unwrap_or(std::path::Path::new("."));
    let target = dir.canonicalize().ok()?;
    let mountinfo = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    task_core::mountinfo::mount_info_for(&mountinfo, &target)
}

/// `[notify]` の API が読む欄（`crate::NotifySettings` の `digest_schedule` を読んだもの）。
#[derive(Debug, Clone)]
pub(crate) struct NotifyState {
    /// ADR-0037 D2（Phase 39）: `[notify] discord_webhook_secret`。
    pub(crate) secret_id: String,
    /// ADR-0037 D3: `[notify] web_base_url`。
    pub(crate) web_base_url: Option<String>,
    /// ADR 2026-12-16-objective-decision-loop 付記 A12-6: `[notify] digest_schedule`（受信箱の `digest_at`）。
    pub(crate) digest_schedule: task_core::cron::CronSchedule,
}

impl NotifyState {
    fn new(settings: crate::NotifySettings) -> Result<Self, ApiError> {
        let digest_schedule = settings
            .digest_schedule
            .parse::<task_core::cron::CronSchedule>()
            .map_err(|e| {
                ApiError::DigestSchedule(format!("{:?}: {e}", settings.digest_schedule))
            })?;
        Ok(Self {
            secret_id: settings.secret_id,
            web_base_url: settings.web_base_url,
            digest_schedule,
        })
    }
}
