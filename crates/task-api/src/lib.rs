//! `task-api`: celeris の HTTP API v1（`docs/api/v1/api.md`、ADR-0013 D2〜D4 / D8 / D11）。
//!
//! - `/api/v1` 配下の 26 エンドポイント。JSON で応答し、エラーは `application/problem+json`、通知は SSE。
//! - ハンドラは協調判断をしない。読み取りはストアのクエリと `task-ops` のビュー、状態変更は `task-ops` 経由だけ。
//!   LLM 呼び出し・ワーカーの起動・`Check::Command` の実行はしない（DESIGN.md 原則 1〜4）。
//! - DB は API 専用の `SqliteStore` 接続を 1 つ持ち、呼び出しは `spawn_blocking` で行う（ADR-0013 D3）。
//! - デーモンの状態は `tokio::sync::watch` の `DaemonSnapshot` から読む（ADR-0013 D4）。

use std::collections::HashMap;
use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use task_core::AccountAdapter;
use task_ops::daemon::DaemonSnapshot;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};

/// ADR 2026-11-19-cos-handlers-remaining-edges D2: account の plan と作用（HTTP の route と CoS の操作が共有する）。
mod account_write;
mod accounts;
mod admin;
mod approvals;
/// ADR-0080 D5: browser の人待ち（登録依頼・承認・手動登録の受付）。
pub mod browser;
mod browser_control;
pub mod browser_credentials;
/// ADR-0101 / H5: Browser Identity の登録・一覧・失効・削除（利用は isolation_required）。
pub mod browser_identity;
mod browser_live;
pub mod browser_readiness;
pub mod browser_site_policies;
pub mod browser_trusted_devices;
/// ADR-0043 D5（Phase 54）: 変更の取り込み（差分・merge・PR・衝突タスク）。
pub mod changes;
pub mod chat;
pub mod conversation;
/// ADR 2026-10-05 D2/D3: CoS run credential の認証と監査付き CoS API。
pub mod cos;
pub mod cron_jobs;
pub mod decisions;
/// ADR-0044 D7（Phase 57）: 案件の文書（git が正本）。ツリー・ページ・編集・昇格。
pub mod docs;
pub mod exchange_wire;
/// ADR-0072（Phase E2）: `POST`/`GET /tasks/{id}/execution-plan`。
pub mod execution;
mod files;
mod handlers;
pub mod harnesses;
/// ADR 2026-11-19-cos-handlers-remaining-edges D1: HTTP の道具（本文の読み取り・JSON の応答・path の値・query の拒否）。
mod http_io;
/// ADR-0044 D6（Phase 55）: 案件・途中目標の中止・一時停止・アーカイブ。
mod human_epoch;
mod inbox_notifications;
mod inbox_route;
mod integrate_task;
mod integrations;
/// ADR-0047（Phase 61）: 知識ベース（`~/.local/share/celeris/knowledge` の Markdown が正本）。ツリー・ページ・`_inbox`。
pub mod knowledge;
pub mod lifecycle;
/// ADR-0053 D4（Phase 65）: `GET /llm/sources`。celeris が `LlmSourcesReader` の実装を渡す。
pub mod llm_sources;
/// ADR-0056 D4（Phase 78）: MCP クライアント / 呼び出しログの観測（`GET /mcp/clients` / `GET /mcp/calls`）。
pub mod mcp_admin;
pub mod memory;
mod middleware;
pub mod milestones;
pub mod model_catalog;
pub mod notify;
/// ADR 2026-11-18-org-write-shared-use-case D1: 組織のノードの書き込みの plan と transaction の中の適用。
mod org_write;
pub mod principal;
mod problem;
pub mod project_plan;
/// ADR 2026-11-23-project-observability-publish D3: publish manifest の状態と署名の前の検査。
mod publish;
mod query;
pub mod releases;
mod reports;
/// ADR-0043 D1（Phase 52）: 案件のリポジトリ（`project_repos`）の CRUD。
pub mod repos;
/// ADR-0069 D5: タスクの routing の監査（`GET /tasks/{id}/routing`）。
pub mod routing;
/// 評価 run の試行の受け口（ADR 2026-10-11-llm-source-model-routing-evaluation 付記 2026-10-12）。
pub mod routing_eval;
/// ADR 2026-10-11-llm-source-model-routing-evaluation D3: 段階・根拠表の読み取りと人の段階変更。
pub mod routing_stage;
mod run_events;
pub mod schema;
/// ADR 2026-11-02-ts-control-layer-boundary 付記 S2-5: TS 制御層の領域ごとの mode の読み出しと切り替え。
pub mod script_behavior_changes;
pub mod script_domains;
pub mod script_exhaustive;
pub mod script_generations;
pub mod secrets;
/// Phase 82（ADR-0056 D3 続き）: skills を GUI から見る・作る・mount する（`GET/PUT/DELETE /skills…`、
/// `POST/DELETE /org/{id}/skills…`）。
pub mod skills;
mod sse;
mod state;
mod stats;
pub mod timeline;
/// ADR-0043 D6（Phase 52）: タスクの作業ツリーの閲覧（読み取り）。
pub mod tree;
pub mod types;

pub use admin::{
    AccountAdminError, AccountCheckOutcome, AccountLoginCodeOutcome, AccountLoginStartOutcome,
    AdminRequest, ClusterAdminError, ClusterConnectCodeOutcome, ClusterConnectStartOutcome,
    ConfigAdminError, NotifyAdminError, NotifyTestOutcome,
};
pub use approvals::{
    ApprovalDecideBody, ApprovalDecideResult, ApprovalList, StandingRuleCreateBody,
    StandingRuleList,
};
pub use conversation::{MessageAccepted, MessageList, MessagePostBody};
pub use cron_jobs::{
    CronJobCreateBody, CronJobList, CronJobPatchBody, CronJobRunList, CronJobView, CronRunResult,
};
pub use harnesses::{HarnessesReader, SharedHarnessesReader};
pub use llm_sources::{LlmSourcesReader, SharedLlmSourcesReader};
pub use memory::MemoryView;
pub use milestones::{MilestoneDecideBody, MilestoneDecided};
pub use model_catalog::{DiscoverySummaryView, ModelDiscoveryHook, SharedModelDiscoveryHook};
pub use notify::{NotifyRecent, NotifyTestResult, NotifyView};
pub use principal::{ApiToken, Caller, Principal};
pub use project_plan::{ProjectPlanAccepted, ProjectPlanBody};
pub use releases::{
    BRANCH_COMMITS_LIMIT, ReleasePromoteError, ReleaseSource, ReleasesFs, SharedReleaseSource,
};
pub use reports::{ReportDetail, ReportList};
pub use schema::{API_V1_SCHEMA_JSON, ApiV1Schema, api_v1_schema_json, api_v1_schema_value};
pub use state::{ApiClock, ApiState, StreamTuning};
pub use stats::classify_outcome;
pub use tree::MAX_TEXT_BYTES;
pub use types::{
    AnswerBody, ApiConfigView, ArtifactList, ArtifactView, CancelBody, ClusterConfigView,
    ClusterConnectCodeBody, ClusterConnectResult, ClusterConnectStart, ClusterForwardView,
    ClusterSettingsPutBody, ClusterSettingsView, ClusterView, Clusters, ConfigView,
    DaemonIdentityView, DaemonView, DbInfo, DecisionBody, DeliveryHead, DeliveryList,
    EffectiveConfigView, EventsPage, GenreConfigView, Health, Problem,
    RELEASE_NOTES_FIRST_PARENT_LIMIT, ReleaseChanges, ReleaseCommit, ReleaseItem, ReleaseNoteChild,
    ReleaseNoteCommit, ReleaseNoteConfig, ReleaseNoteFile, ReleaseNoteGateSkip, ReleaseNoteSchema,
    ReleaseNoteTask, ReleaseNotes, ReleasePromoteAccepted, ReleasePromotionPreview,
    ReleasePromotionRelease, ReleaseRunning, ReleaseVerify, Releases, RetryBody,
    ReviewerConfigView, RoleConfigView, RunList, SecretList, SecretPutBody, SecretPutResult,
    SecretUse, SecretView, StreamHeartbeat, StreamHello, StreamReset, ValidationError,
};
pub use types::{
    ConfigChangeView, ConfigEvent, ConfigEventList, ConfigFieldView, ConfigFieldsView,
    ConfigPatchBody, ConfigPatchChange, ConfigPatchResult, ConfigRuleView,
};
pub use types::{HarnessCandidateView, HarnessRuleView, HarnessView};
// ---- ADR-0043（Phase 52）: 案件のリポジトリとファイル閲覧 ----
pub use types::{
    RepoCreateBody, RepoList, RepoPatchBody, TreeEntry, TreeFileView, TreeRepoView, TreeView,
};
// ---- ADR-0044 D7（Phase 57）: 文書 ----
pub use docs::{
    ArtifactPromoteBody, DocItem, DocPage, DocPagePutBody, DocPageResult, DocsInitResult, DocsTree,
    MAX_TREE_PAGES,
};
// ---- ADR-0053 D4（Phase 65）: LLM source のローカルプロキシの観測 ----
pub use types::{
    LlmCelerisTierView, LlmSourceAccountView, LlmSourceBilledCostView, LlmSourceCostView,
    LlmSourceFreshnessView, LlmSourceOpportunityCostView, LlmSourceStateView, LlmSourceView,
    LlmSourcesView,
};
// ---- ADR-0043 D5（Phase 54）: 変更の取り込み ----
pub use types::{
    ChangeDiffView, ChangesView, IntegrateBody, IntegrateResult, ProjectIntegrationItem,
    ProjectIntegrations, RepoChangesView,
};

/// `GET /health` の `api_version`。互換性を壊す変更は `/api/v2` で行う（ADR-0013 D8）。
pub const API_VERSION: &str = "1";
/// 全エンドポイントのベースパス。
pub const BASE_PATH: &str = "/api/v1";
/// SSE の同時接続数の上限（api.md §1.1 / §4。設定キーにしない）。
pub const MAX_STREAMS: usize = 16;
/// SSE の `events_since` ポーリング間隔（api.md §4）。
pub const STREAM_POLL_INTERVAL: Duration = Duration::from_millis(250);
/// SSE の `heartbeat` 間隔（api.md §4）。
pub const STREAM_HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);
/// 再開位置から最新までがこの件数を超えたら `reset` を送る（api.md §4）。
pub const STREAM_RESET_THRESHOLD: u64 = 10_000;
/// SSE の 1 回のポーリングで読む最大件数（api.md §4）。
pub const STREAM_BATCH: usize = 1_000;
/// 変更系の要求本文の上限（api.md §1.2）。
pub const MAX_BODY_BYTES: usize = 1024 * 1024;
/// `X-Celeris-Sha256-Current` / `sha256_current` を計算する最大ファイルサイズ（api.md §3.8）。
pub const SHA256_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// celeris が API を起動するときに渡す設定（`[api]` と、ビュー・`GET /config` に必要な値）。
#[derive(Clone)]
pub struct ApiSettings {
    pub listen: SocketAddr,
    /// `[[api.tokens]]`（ADR 2026-10-27-api-principals）: 名前付きの token と主体。空なら認証しない
    /// （loopback のみの構成）。
    pub tokens: Vec<ApiToken>,
    /// daemon が起動ごとに作る MCP 専用 token（`api_get` の代行だけが使う。GET だけを通す）。
    pub mcp_token: Option<String>,
    /// `[api] allowed_hosts`（`localhost` / `127.0.0.1` / `[::1]` / `listen` のホストは常に許可）。
    pub allowed_hosts: Vec<String>,
    /// API 専用の `SqliteStore` を `open_with` で開く DB のパス。
    pub db_path: PathBuf,
    pub busy_timeout: Duration,
    /// ADR-0064 D5: `true` なら `wal_autocheckpoint=0` にする（デーモンの背景チェックポイント tick が
    /// 別に `PRAGMA wal_checkpoint(PASSIVE)` を打つ前提。celeris の本番経路だけ `true` を渡す）。
    pub background_checkpoint: bool,
    pub view: task_ops::view::ViewContext,
    pub config_view: ConfigView,
    /// ADR-0016 D1 / M3: `[[roles]]`。`POST /tasks` で省略された `tier` / `adapter` / 予算の既定に使う。
    pub roles: Vec<task_core::RoleSpec>,
    /// ADR-0027 D1: `[[genres]]`。`POST /tasks` の `genre` の検証と役割の既定の解決に使う。API は常に
    /// 完全な設定を持つので、ここが空でなければ知らない `genre` / `genre` と `role` の不整合は常に 422。
    pub genres: Vec<task_core::GenreSpec>,
    /// Phase 30（ADR-0033 D4 追記）: 対話は常にこの分野で走る（ノードの `genre` は使わない）。
    /// `[conversation] genre`（既定 `task_core::CONVERSATION_GENRE = "secretary"`）。
    pub conversation_genre: String,
    pub celeris_version: String,
    /// ディスパッチャのスナップショットと同じ値。
    pub instance_id: String,
    /// RFC 3339。
    pub started_at: String,
    /// Daemon administration requests are delegated to celeris.
    pub admin_tx: Option<mpsc::Sender<AdminRequest>>,
    /// ADR-0024 D1 / ADR-0025 D1/D6: アダプタごとの `[accounts]` の根ディレクトリの絶対パス（設定されている
    /// アダプタだけキーを持つ）。`[accounts]` が無ければ空（そのときは `GET /api/v1/llm/accounts` が
    /// `{roots: {}, items: []}`、管理系は 409 `accounts_unavailable`）。
    pub accounts_roots: HashMap<AccountAdapter, PathBuf>,
    /// ADR-0024 D1: `[accounts] max_runs_per_account`。
    pub max_runs_per_account: usize,
    /// ADR-0030 D1: `[secrets] dir` の絶対パス。`None` なら秘密の管理系は 409 `secrets_unavailable`。
    pub secrets_dir: Option<PathBuf>,
    /// ADR-0030 D3: 秘密 id → それを使っている adapter/provider の `env_from_secrets`（`GET /secrets` の
    /// `used_by`）。celeris が設定から導いて渡す（task-api は再計算しない）。
    pub secret_usage: HashMap<String, Vec<types::SecretUse>>,
    /// ADR-0033 D6（GUI 監査対応 Phase 29）: `[memory] dir` の絶対パス。`None` なら `GET /org/{id}/memory`
    /// は 409 `memory_unavailable`。
    pub memory_dir: Option<PathBuf>,
    /// `[notify]` の API が読む欄（ADR-0037 D2・D3、ADR 2026-12-16-objective-decision-loop 付記 A12-6）。
    pub notify: NotifySettings,
    /// ADR-0040 D6（Phase 48）: `[selfdeploy] releases_dir` を読む係（celeris が渡す。task-api は
    /// リリースのファイル規約を知らない）。`None` なら `GET /releases` は空、昇格は 409。
    pub releases: Option<SharedReleaseSource>,
    /// `[selfdeploy] releases_dir` used by task integration promotion views.
    pub integration_releases_dir: Option<PathBuf>,
    /// ADR-0040 D4（Phase 47）: このプロセスのリリース（`--release <sha12>` / `CELERIS_RELEASE` / `"dev"`）。
    /// `GET /health` の `release`。
    pub release: String,
    /// ADR-0040 D3: `--mode`（`normal` / `verify`）。`GET /health` の `mode`。
    pub mode: task_core::DaemonMode,
    /// ADR 2026-10-27-trial-observed-versions D4: `GET /health` の `cos_policy_version`（CoS が無効なら `None`）。
    pub cos_policy_version: Option<String>,
    /// ADR-0040 D4: いまの役割。**tick ループだけが書き、API は読むだけ**。`standby` / `draining` の間は
    /// ディスパッチャの状態を要する管理 API（`reload` / `check` / クラスタ接続 / アカウントのログイン中継 /
    /// `notify/test`）が 503 `standby` になる。
    pub role: task_core::SharedRole,
    /// ADR-0043 D5（Phase 54）: `[github]`（`gh` の場所と「Celeris で merge」の方法）。
    pub github: GithubSettings,
    /// ADR-0044 D7（Phase 57）: 既定の文書リポジトリを作る場所の根（SPEC §5 の `~/workspace`）。
    /// celeris が `$HOME` を展開して渡す。`None` なら文書リポジトリを作れない（409 `docs_unavailable`）。
    pub docs_repo_root: Option<PathBuf>,
    /// Repository documentation overlay state; defaults to CELERIS_STATE_DIR.
    pub documentation_state_dir: Option<PathBuf>,
    // ---- ADR-0047（Phase 61）: 知識ベース。ここから ----
    /// ADR-0047 D1: `[knowledge] root` の絶対パス（既定 `~/.local/share/celeris/knowledge`）。`None` ならこの機能は無効
    /// （`/knowledge/*` は 409 `knowledge_unavailable`）。
    pub knowledge_root: Option<PathBuf>,
    // ---- ADR-0047（Phase 61）: ここまで ----
    // ---- ADR-0053 D4（Phase 65）: LLM source のローカルプロキシの観測 ----
    /// `[llm_proxy]` が有効なときだけ `Some`（celeris が渡す）。`None` なら `GET /llm/sources` は 409
    /// `llm_proxy_unavailable`。
    pub llm_sources: Option<llm_sources::SharedLlmSourcesReader>,
    pub harnesses: Option<harnesses::SharedHarnessesReader>,
    /// ADR 2026-10-06 D5: `POST /llm/models/discover` が呼ぶ発見の実行（daemon が渡す）。`None` なら
    /// 202 で `results: []`・`unavailable: true`。
    pub model_discovery: Option<model_catalog::SharedModelDiscoveryHook>,
    // ---- ADR-0053（Phase 65）: ここまで ----
    /// ADR-0080 D5: human attestation の公開鍵と credential broker の control IPC。既定（どちらも無し）では
    /// 人の登録・決定は 503 `browser_unavailable`。
    pub browser: browser::BrowserApiConfig,
    /// ADR-0079 D3 / D11（Phase R4a）: `[execution.tree]` の上限（`GET /tasks/{id}/task-tree` の
    /// `tree_enabled` と上限の使用率に使う。挙動は変えない）。
    pub tree_limits: task_core::TreeLimits,
    /// ADR 2026-11-06-budget-usd-caps D2: `[budget_rates]`（単価表に無い model の換算単価。案件の日次上限・木の
    /// 上限・`GET …/controller`・`task-tree` の換算費用に使う）。
    pub budget_rates: task_core::pricing::BudgetRates,
    /// ADR 2026-10-14-local-machine-settings D4/D5: ローカルマシンの行と `PUT /clusters/local/settings` の検証に
    /// 使う host の値（celeris が設定から渡す）。
    pub local_machine: LocalMachineSettings,
}

/// ADR 2026-10-14-local-machine-settings: `GET /clusters` の `local` の表示値と、`workspace_root` の検証
/// （D5）に使う保護 path。
#[derive(Debug, Clone, Default)]
pub struct LocalMachineSettings {
    /// `[scratch]` の root（無効なら `None`。表示のみ）。
    pub scratch_root: Option<PathBuf>,
    /// `~` の展開に使う daemon の `$HOME`。
    pub home: Option<PathBuf>,
    /// D5 の 3: 重なりを拒否する保護 path（db_guard と同じ定義。`ProtectedPaths::for_daemon`）。
    pub protected: task_core::local_machine::ProtectedPaths,
}

/// ADR-0043 D5（Phase 54）: `[github]` の写し。celeris が設定から渡す（task-api は TOML を読まない）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubSettings {
    /// `gh` CLI の場所（PATH にあれば `"gh"`）。
    pub gh: String,
    /// `gh pr merge --<method>`（`merge` / `squash` / `rebase`）。
    pub merge_method: String,
}

impl Default for GithubSettings {
    fn default() -> Self {
        Self {
            gh: "gh".to_string(),
            merge_method: "merge".to_string(),
        }
    }
}

/// `[notify]` の API が読む欄。celeris が config から写して渡す。
#[derive(Debug, Clone)]
pub struct NotifySettings {
    /// ADR-0037 D2（Phase 39）: `[notify] discord_webhook_secret`。この id の秘密が `[secrets] dir` に
    /// あれば「設定済み」。**値は API では読まない**（指紋だけ出す）。
    pub secret_id: String,
    /// ADR-0037 D3: `[notify] web_base_url`（文面のリンクの根。無ければリンク無し）。
    pub web_base_url: Option<String>,
    /// ADR 2026-12-16-objective-decision-loop 付記 A12-6: `[notify] digest_schedule`（5 欄の cron 式、UTC）。受信箱の各件の
    /// `digest_at` を `task_core::notify::next_digest_at` で求める。形の検査（毎日発火）は celeris の config の読み込みが済ませ、
    /// `ApiState::new` は式を読むだけ（読めなければ `ApiError::DigestSchedule`）。
    pub digest_schedule: String,
}

impl std::fmt::Debug for ApiSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiSettings")
            .field("listen", &self.listen)
            .field("tokens", &self.tokens)
            .field("mcp_token", &self.mcp_token.as_ref().map(|_| "<redacted>"))
            .field("allowed_hosts", &self.allowed_hosts)
            .field("db_path", &self.db_path)
            .field("busy_timeout", &self.busy_timeout)
            .field("background_checkpoint", &self.background_checkpoint)
            .field("view", &self.view)
            .field("config_view", &self.config_view)
            .field("roles", &self.roles)
            .field("genres", &self.genres)
            .field("conversation_genre", &self.conversation_genre)
            .field("celeris_version", &self.celeris_version)
            .field("instance_id", &self.instance_id)
            .field("started_at", &self.started_at)
            .field("admin_tx", &self.admin_tx.as_ref().map(|_| "<sender>"))
            .field("accounts_roots", &self.accounts_roots)
            .field("max_runs_per_account", &self.max_runs_per_account)
            .field("secrets_dir", &self.secrets_dir)
            .field(
                "secret_usage",
                &self.secret_usage.keys().collect::<Vec<_>>(),
            )
            .field("memory_dir", &self.memory_dir)
            .field("notify", &self.notify)
            .field("releases", &self.releases.as_ref().map(|_| "<source>"))
            .field("release", &self.release)
            .field("mode", &self.mode)
            .field("role", &self.role.get())
            .field(
                "llm_sources",
                &self.llm_sources.as_ref().map(|_| "<reader>"),
            )
            .field(
                "model_discovery",
                &self.model_discovery.as_ref().map(|_| "<hook>"),
            )
            .field("browser", &self.browser)
            .finish()
    }
}

/// API の起動・実行の失敗（HTTP のエラー応答 `Problem` とは別）。
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("cannot open the API database connection: {0}")]
    Store(#[from] task_core::StoreError),
    #[error("cannot inspect the database journal mode: {0}")]
    JournalMode(#[from] rusqlite::Error),
    #[error("cannot bind the API listener on {addr}: {source}")]
    Bind {
        addr: SocketAddr,
        #[source]
        source: std::io::Error,
    },
    #[error("API server failed: {0}")]
    Serve(#[source] std::io::Error),
    #[error("API startup task failed: {0}")]
    Startup(String),
    /// A12-6: `[notify] digest_schedule` が cron 式として読めない。
    #[error("[notify] digest_schedule: {0}")]
    DigestSchedule(String),
}

/// `/api/v1` の全エンドポイントと共通の検査（Host / 認証 / Origin / Content-Type / 本文サイズ）を持つルータ。
pub fn router(state: ApiState) -> axum::Router {
    handlers::router(state)
}

/// `settings.listen` に bind し、`shutdown` が完了したら SSE を閉じて graceful に止める。
pub async fn serve(
    settings: ApiSettings,
    daemon: watch::Receiver<Option<DaemonSnapshot>>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), ApiError> {
    let addr = settings.listen;
    let state = tokio::task::spawn_blocking(move || ApiState::new(settings, daemon))
        .await
        .map_err(|e| ApiError::Startup(e.to_string()))??;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|source| ApiError::Bind { addr, source })?;
    serve_with_listener(listener, state, shutdown).await
}

/// bind 済みの `listener` と作成済みの `state` で API を動かす（`serve` の本体。テストは `127.0.0.1:0` で使う）。
pub async fn serve_with_listener(
    listener: TcpListener,
    state: ApiState,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), ApiError> {
    if let Ok(addr) = listener.local_addr() {
        tracing::info!(%addr, "celeris API listening");
    }
    let app = router(state.clone());
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown.await;
            state.close_streams();
        })
        .await
        .map_err(ApiError::Serve)
}
