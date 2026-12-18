//! task-api の結合テストの共通部品: tempfile の SQLite、`ApiState`、oneshot の要求、SSE の読み取り。
//! ネットワークは loopback だけ（多くは TCP を使わず `tower::ServiceExt::oneshot`）。

#![allow(dead_code)]

pub mod adopt_fixture;
pub mod browser;
pub mod cos_ops;
pub mod plan_conforms;

use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, BodyDataStream};
use axum::http::{HeaderMap, Request, StatusCode};
use futures_util::StreamExt;
use serde_json::Value;
use task_api::{
    AdminRequest, ApiConfigView, ApiSettings, ApiState, ClusterConfigView, ConfigView,
    GenreConfigView, ReviewerConfigView, RoleConfigView,
};
use task_core::{
    Budget, Check, Criterion, Event, SqliteStore, Status, Task, TaskId, TaskKind, Tier, WorkerHint,
    WorkspaceSpec,
};
use task_ops::daemon::{ClusterLive, CooldownView, DaemonSnapshot, InFlight, InFlightKind};
use task_ops::view::ViewContext;
use time::OffsetDateTime;
use tokio::sync::{mpsc, watch};
use tower::ServiceExt;

pub const HOST: &str = "127.0.0.1:7710";
pub const TOKEN: &str = "s3cret-token-value";
/// `TOKEN` の主体（`by` に `human:test` と残る）。
pub static TEST_PRINCIPAL: std::sync::LazyLock<task_api::Principal> =
    std::sync::LazyLock::new(|| task_api::Principal::Human {
        name: "test".into(),
    });
/// `TEST_PRINCIPAL.actor()`。
pub const TEST_ACTOR: &str = "human:test";

/// 来るはずのフレーム・状態を待つ保険の上限（ADR-0125）。主判定は出来事の到着で、
/// 負荷で遅れても落ちないよう長く取る。来ないことを確かめる短い待ちには使わない。
pub const EVENT_WAIT: Duration = Duration::from_secs(60);

pub struct EnvOptions {
    /// `human:test` の token（ADR 2026-10-27-api-principals）。
    pub token: Option<String>,
    /// 追加の名前付き token（主体の区別を見る試験）。
    pub extra_tokens: Vec<task_api::ApiToken>,
    /// daemon が MCP の代行に渡す token。
    pub mcp_token: Option<String>,
    pub allowed_hosts: Vec<String>,
    /// ADR-0016 D1: `POST /tasks` の省略値を埋める `[[roles]]`。
    pub roles: Vec<task_core::RoleSpec>,
    /// ADR-0027 D1: `POST /tasks` の `genre` の検証・既定解決に使う `[[genres]]`。
    pub genres: Vec<task_core::GenreSpec>,
    /// Phase 30（ADR-0033 D4 追記）: 対話は常にこの分野で走る。既定は `Default` impl で
    /// `task_core::CONVERSATION_GENRE`。
    pub conversation_genre: String,
    /// ADR-0017 M2: `reload`/`check` を受け取るチャネルの送信側。`None` なら使えない。
    pub admin_tx: Option<mpsc::Sender<AdminRequest>>,
    /// ADR-0024 D1: `[accounts] claude_dir`。`None` なら claude-code のプールは無し。
    pub accounts_root: Option<PathBuf>,
    /// ADR-0025 D1: `[accounts] codex_dir`。`None` なら codex のプールは無し。
    pub codex_accounts_root: Option<PathBuf>,
    pub opencode_accounts_root: Option<PathBuf>,
    pub max_runs_per_account: usize,
    /// ADR-0030 D1: `[secrets] dir`。`None` なら秘密の管理系は 409 `secrets_unavailable`。
    pub secrets_dir: Option<PathBuf>,
    /// ADR-0030 D3: 秘密 id → `used_by`（`GET /secrets` の `used_by`）。
    pub secret_usage: std::collections::HashMap<String, Vec<task_api::SecretUse>>,
    /// ADR-0033 D6（GUI 監査対応 Phase 29）: `[memory] dir`。`None` なら `GET /org/{id}/memory` は 409。
    pub memory_dir: Option<PathBuf>,
    /// ADR-0037 D2（Phase 39）: `[notify] discord_webhook_secret`。
    pub notify_secret_id: String,
    /// ADR-0037 D3: `[notify] web_base_url`。
    pub notify_web_base_url: Option<String>,
    /// ADR-0040 D6（Phase 48）: `GET /releases` / `POST /releases/{sha12}/promote` が読む係。
    pub releases: Option<task_api::SharedReleaseSource>,
    pub integration_releases_dir: Option<PathBuf>,
    /// ADR-0040 D4（Phase 47）: `GET /health` の `release` / `mode` と、管理系の 503 に使う役割。
    pub release: String,
    pub mode: task_core::DaemonMode,
    pub role: task_core::SharedRole,
    /// ADR-0043 D5（Phase 54）: `[github]`（既定は `gh` / `merge`）。
    pub github: task_api::GithubSettings,
    /// ADR-0053 D4（Phase 65）: `GET /llm/sources` が読む係。`None` なら 409 `llm_proxy_unavailable`。
    pub llm_sources: Option<task_api::SharedLlmSourcesReader>,
    pub harnesses: Option<task_api::SharedHarnessesReader>,
    pub model_discovery: Option<task_api::SharedModelDiscoveryHook>,
    /// ADR-0079 R4a: `[execution.tree]`（既定は無効）。
    pub tree_limits: task_core::TreeLimits,
    /// ADR 2026-11-06-budget-usd-caps D2: `[budget_rates]`（既定は空）。
    pub budget_rates: task_core::pricing::BudgetRates,
    /// ADR 2026-10-14-local-machine-settings: `None` なら `$HOME` = `<tempdir>/home`、保護 path は
    /// tempdir の DB から組む（実 `$HOME` には触らない）。
    pub local_machine: Option<task_api::LocalMachineSettings>,
}

impl Default for EnvOptions {
    fn default() -> Self {
        Self {
            token: None,
            extra_tokens: Vec::new(),
            mcp_token: None,
            allowed_hosts: Vec::new(),
            roles: Vec::new(),
            genres: Vec::new(),
            // Phase 30: 既定の対話用分野は他の既定値と同じく `task_core::CONVERSATION_GENRE`。
            conversation_genre: task_core::CONVERSATION_GENRE.to_string(),
            admin_tx: None,
            accounts_root: None,
            codex_accounts_root: None,
            opencode_accounts_root: None,
            max_runs_per_account: 0,
            secrets_dir: None,
            secret_usage: std::collections::HashMap::new(),
            memory_dir: None,
            notify_secret_id: task_core::DEFAULT_WEBHOOK_SECRET_ID.to_string(),
            notify_web_base_url: None,
            releases: None,
            integration_releases_dir: None,
            release: "dev".to_string(),
            mode: task_core::DaemonMode::Normal,
            role: task_core::SharedRole::new(task_core::InstanceRole::Active),
            github: task_api::GithubSettings::default(),
            llm_sources: None,
            harnesses: None,
            model_discovery: None,
            tree_limits: task_core::TreeLimits::default(),
            budget_rates: task_core::pricing::BudgetRates::default(),
            local_machine: None,
        }
    }
}

pub struct TestEnv {
    pub dir: tempfile::TempDir,
    pub db_path: PathBuf,
    pub workspace_root: PathBuf,
    /// ADR-0044 D7（Phase 57）: 既定の文書リポジトリを作る場所（`~/workspace` の代わり）。
    pub docs_repo_root: PathBuf,
    /// ADR-0047（Phase 61）: 知識ベースの根（`~/knowledge` の代わり。**tempdir の中**）。
    pub knowledge_root: PathBuf,
    /// テストが書き込みに使う別接続（celerisctl / ディスパッチャ相当）。
    pub store: SqliteStore,
    pub state: ApiState,
    pub daemon_tx: watch::Sender<Option<DaemonSnapshot>>,
}

impl TestEnv {
    pub fn new() -> Self {
        Self::with(EnvOptions::default())
    }

    pub fn with(options: EnvOptions) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("celeris.db");
        let workspace_root = dir.path().join("workspaces");
        std::fs::create_dir_all(&workspace_root).expect("workspace root");
        let store = SqliteStore::open(&db_path).expect("open store");
        let (daemon_tx, daemon_rx) = watch::channel(None);
        // ADR-0044 D7（Phase 57）: 既定の文書リポジトリも tempdir の中に作る。
        let docs_repo_root = dir.path().join("workspace");
        // ADR-0047（Phase 61）: 知識ベースも tempdir の中（実ホームの `~/knowledge` には絶対に触らない）。
        let knowledge_root = dir.path().join("knowledge");
        let settings = settings(
            &db_path,
            &workspace_root,
            &docs_repo_root,
            &knowledge_root,
            options,
        );
        let state = ApiState::new(settings, daemon_rx).expect("api state");
        Self {
            docs_repo_root,
            knowledge_root,
            dir,
            db_path,
            workspace_root,
            store,
            state,
            daemon_tx,
        }
    }

    /// 既定の API。採否の門（ADR 2026-12-16-objective-decision-loop D4）より後の検査を見る fixture のため、累計の上限に
    /// [`within_test_budget`] を置き、[`adopt_fixture::cite_test_adopt`] の層を挟む。門そのものの試験
    /// （`decision_loop_authz_adopt`）は `task_api::router` を直に使い、この層を通らない。
    pub fn router(&self) -> Router {
        let state = self
            .state
            .clone()
            .with_project_controller_budget(within_test_budget());
        adopt_fixture::layer(task_api::router(state), &self.db_path)
    }

    pub fn view_context(&self) -> ViewContext {
        view_context(&self.workspace_root)
    }

    /// `task` を `create_task`（`Created` 付き）で挿入し、ワークスペースのディレクトリを作る。
    pub fn seed(&self, task: &Task) {
        self.seed_with(task, vec![]);
    }

    pub fn seed_with(&self, task: &Task, extra: Vec<Event>) {
        self.store.create_task(task, extra).expect("create task");
        std::fs::create_dir_all(self.workspace(task)).expect("workspace dir");
    }

    pub fn workspace(&self, task: &Task) -> PathBuf {
        self.workspace_root.join(task.id.to_string())
    }

    pub fn status_of(&self, id: TaskId) -> Status {
        self.store
            .get(id)
            .expect("get")
            .expect("task exists")
            .status
    }
}

pub fn view_context(workspace_root: &std::path::Path) -> ViewContext {
    ViewContext {
        workspace_roots: task_core::local_machine::WorkspaceRoots::new(
            workspace_root.to_path_buf(),
            None,
        ),
        retry_backoff_base: Duration::from_secs(30),
        retry_backoff_max: Duration::from_secs(600),
        max_requeues: 5,
        clusters: Default::default(),
    }
}

pub fn config_view() -> ConfigView {
    ConfigView {
        config_path: "/etc/celeris/config.toml".into(),
        db: "/var/lib/celeris/celeris.db".into(),
        workspace_root: "/var/lib/celeris/workspaces".into(),
        tick_ms: 2000,
        max_concurrency: 4,
        lease_grace_secs: 60,
        idle_timeout_secs: 300,
        kill_grace_secs: 5,
        review_timeout_secs: 600,
        error_cooldown_secs: 60,
        retry_backoff_base_secs: 30,
        retry_backoff_max_secs: 600,
        max_requeues: 5,
        plan_auto_accept: false,
        reviewer: ReviewerConfigView {
            adapter: Some("claude-code".into()),
            tier: Some(Tier::Standard),
        },
        clusters: vec![ClusterConfigView {
            id: "pegasus".into(),
            host: "pegasus".into(),
            work_dir: None,
            concurrency: 2,
            sync: "rsync".into(),
            delete_on_push: false,
            has_setup: true,
            env_keys: vec!["OMP_NUM_THREADS".into()],
            rsync_excludes: vec![".git/".into()],
            auth: "manual".into(),
            forwards: vec![],
        }],
        roles: vec![RoleConfigView {
            id: "lead".into(),
            tier: Some(Tier::Frontier),
            harness: None,
            max_turns: Some(40),
            max_wall_secs: None,
            has_instructions: true,
        }],
        genres: vec![GenreConfigView {
            id: "coding".into(),
            description: "write and fix code".into(),
            capabilities: vec![],
            input_artifacts: vec![],
            output_artifacts: vec![],
            default_role: Some("lead".into()),
            roles: vec!["lead".into()],
        }],
        delegation: task_core::DelegationLimits::default(),
        api: ApiConfigView {
            bind: HOST.into(),
            auth_required: false,
            allowed_hosts: vec![],
        },
        identity: task_api::types::DaemonIdentityView {
            instance_id: "01J00000000000000000000000".into(),
            release: "dev".into(),
            pid: 1,
            started_at: "2026-09-14T00:00:00Z".into(),
            config_sha256: None,
            overrides: vec![],
            effective: task_api::types::EffectiveConfigView {
                db: String::new(),
                workspace_root: String::new(),
                knowledge_root: String::new(),
                knowledge_default_mounts: vec![],
                memory_dir: None,
                langmem_enabled: false,
                knowledge_gc_enabled: false,
                cron_seed_count: 0,
                selfdeploy_releases_dir: String::new(),
                selfdeploy_repo: String::new(),
                selfdeploy_push: false,
                api_listen: "127.0.0.1:7710".into(),
                llm_proxy_listen: None,
            },
        },
    }
}

pub fn settings(
    db_path: &std::path::Path,
    workspace_root: &std::path::Path,
    docs_repo_root: &std::path::Path,
    knowledge_root: &std::path::Path,
    options: EnvOptions,
) -> ApiSettings {
    ApiSettings {
        listen: HOST.parse().expect("listen"),
        tokens: options
            .token
            .map(|t| task_api::ApiToken::new(TEST_PRINCIPAL.clone(), t))
            .into_iter()
            .chain(options.extra_tokens)
            .collect(),
        mcp_token: options.mcp_token,
        allowed_hosts: options.allowed_hosts,
        db_path: db_path.to_path_buf(),
        busy_timeout: Duration::from_millis(5000),
        background_checkpoint: false,
        view: view_context(workspace_root),
        config_view: config_view(),
        roles: options.roles,
        genres: options.genres,
        conversation_genre: options.conversation_genre,
        celeris_version: "0.9.0-test".into(),
        instance_id: "01J9ZX5T3K8Q7W6V5R4P3N2M1H".into(),
        started_at: "2026-09-14T00:00:00Z".into(),
        admin_tx: options.admin_tx,
        accounts_roots: {
            let mut roots = std::collections::HashMap::new();
            if let Some(dir) = options.accounts_root {
                roots.insert(task_core::AccountAdapter::ClaudeCode, dir);
            }
            if let Some(dir) = options.opencode_accounts_root {
                roots.insert(task_core::AccountAdapter::OpencodeGo, dir);
            }
            if let Some(dir) = options.codex_accounts_root {
                roots.insert(task_core::AccountAdapter::Codex, dir);
            }
            roots
        },
        max_runs_per_account: options.max_runs_per_account,
        secrets_dir: options.secrets_dir,
        secret_usage: options.secret_usage,
        memory_dir: options.memory_dir,
        notify: task_api::NotifySettings {
            secret_id: options.notify_secret_id,
            web_base_url: options.notify_web_base_url,
            digest_schedule: "0 0 * * *".into(),
        },
        releases: options.releases,
        integration_releases_dir: options.integration_releases_dir,
        release: options.release,
        cos_policy_version: None,
        mode: options.mode,
        role: options.role,
        github: options.github,
        // ADR-0044 D7（Phase 57）: テストは **tempdir の中**に文書リポジトリを作る（`$HOME` は触らない）。
        docs_repo_root: Some(docs_repo_root.to_path_buf()),
        documentation_state_dir: Some(knowledge_root.join("docs-state")),
        // ADR-0047（Phase 61）: 知識ベースも tempdir の中。
        knowledge_root: Some(knowledge_root.to_path_buf()),
        llm_sources: options.llm_sources,
        harnesses: options.harnesses,
        model_discovery: options.model_discovery,
        browser: Default::default(),
        tree_limits: options.tree_limits,
        budget_rates: options.budget_rates,
        local_machine: options.local_machine.unwrap_or_else(|| {
            let home = db_path
                .parent()
                .map(|dir| dir.join("home"))
                .unwrap_or_else(|| PathBuf::from("/nonexistent-home"));
            task_api::LocalMachineSettings {
                scratch_root: None,
                protected: task_core::local_machine::ProtectedPaths::for_daemon(
                    Some(&home),
                    db_path,
                    None,
                    None,
                ),
                home: Some(home),
            }
        }),
    }
}

pub fn new_task(kind: TaskKind, status: Status) -> Task {
    let id = TaskId::new();
    let now = OffsetDateTime::now_utc();
    Task {
        harness_id: None,
        requirements: Default::default(),
        tree: None,
        paused_at: None,
        routing: None,
        mode: Default::default(),
        skills: Vec::new(),
        repos: Vec::new(),
        id,
        parent_id: None,
        kind,
        title: format!("{kind:?} task"),
        objective: "make it work".into(),
        acceptance: vec![Criterion {
            text: "a human is happy".into(),
            check: Check::Human,
        }],
        inputs: vec![],
        depends_on: vec![],
        status,
        priority: 0,
        worker_hint: WorkerHint {
            tier: Tier::Standard,
        },
        workspace: WorkspaceSpec::Local {
            path: PathBuf::from(id.to_string()),
            mode: None,
        },
        budget: Budget {
            max_turns: 10,
            max_wall_secs: 600,
            max_retries: 2,
            max_tokens: None,
        },
        attempts: 0,
        lease: None,
        created_at: now,
        updated_at: now,
        role: None,
        genre: None,
        aggregate: false,
        project_id: None,
        milestone_id: None,
        assignee: None,
        conversation: None,
        labels: Vec::new(),
        category: Default::default(),
    }
}

pub fn snapshot(ticks: u64) -> DaemonSnapshot {
    DaemonSnapshot {
        instance_id: "01J9ZX5T3K8Q7W6V5R4P3N2M1H".into(),
        pid: 1234,
        hostname: "lab-01".into(),
        started_at: "2026-09-14T00:00:00Z".into(),
        last_tick_at: "2026-09-14T00:00:02Z".into(),
        ticks,
        tick_ms: 2000,
        in_flight: vec![InFlight {
            task_id: TaskId::new(),
            run_id: "01J9ZX5T3K8Q7W6V5R4P3N2M1J".into(),
            provider: "claude-a".into(),
            kind: InFlightKind::Worker,
            since: "2026-09-14T00:00:01Z".into(),
        }],
        cooldowns: vec![CooldownView {
            source: "claude-code".into(),
            account_id: "acct-1".into(),
            until: "2026-09-14T00:05:00Z".into(),
            reason: "throttled".into(),
        }],
        task_waits: vec![],
        stalled_tasks: vec![],
        stagnation: vec![],
        stagnation_policy: None,
        review_resync_halted: vec![],
        reports: None,
        approvals_pending: 0,
        decisions_open: 0,
        accounts_root: None,
        max_runs_per_account: None,
        accounts_roots: std::collections::HashMap::new(),
        accounts: vec![],
        implicit_accounts: vec![],
        containers: None,
        scratch: None,
        script_tick_wait: None,
        clusters: vec![ClusterLive {
            id: "pegasus".into(),
            host: "pegasus".into(),
            concurrency: 2,
            in_use: 1,
            connected: false,
            cooldown_until: Some("2099-01-01T00:00:00Z".into()),
            auth: "manual".into(),
            connect_pending: false,
            tunnel_login_needed: false,
            connection_stats: Default::default(),
            tunnel_forwards: vec![],
        }],
    }
}

// ---- 要求と応答 ----

pub fn get(path: &str) -> Request<Body> {
    Request::get(path)
        .header("host", HOST)
        .body(Body::empty())
        .expect("request")
}

/// `get` にヘッダを足す（同名のヘッダは置き換える。`host` を渡すと既定の Host を差し替える）。
pub fn get_with(path: &str, headers: &[(&str, &str)]) -> Request<Body> {
    let mut request = get(path);
    for (name, value) in headers {
        request.headers_mut().insert(
            axum::http::HeaderName::from_bytes(name.as_bytes()).expect("header name"),
            axum::http::HeaderValue::from_str(value).expect("header value"),
        );
    }
    request
}

/// ADR-0044 §5 Phase 53 追記（Phase 55）: **変更を伴う API はすべて管理系（bearer 必須）**。
/// 変更系を呼ぶテストはこの env（`token_file` 相当あり）を使い、要求に `admin_headers()` を付ける。
/// `token` を設定すると読み取りにも bearer が要る（api.md §1.3）ので、`get_admin` / `post_admin` を使う。
pub fn admin_env() -> TestEnv {
    TestEnv::with(EnvOptions {
        token: Some(TOKEN.to_string()),
        ..EnvOptions::default()
    })
}

/// `admin_env` に chat 添付の置き場所（env の一時 dir）と既定の上限を足した env。
pub fn env_with_attachments() -> TestEnv {
    let mut env = admin_env();
    env.state = env.state.clone().with_chat_attachments(
        env.dir.path().to_path_buf(),
        task_core::chat::attachments::ChatAttachmentLimits::default(),
    );
    env
}

/// env の DB を開き、`sql` が返す 1 値（`COUNT(*)` など）を読む。
pub fn count(env: &TestEnv, sql: &str) -> i64 {
    let conn = rusqlite::Connection::open(&env.db_path).expect("db");
    conn.query_row(sql, [], |r| r.get(0)).expect("count")
}

/// `TOKEN` を持たず、名前付きの token 2 本（web の人 `human:web` と外部 operator
/// `operator:claude-code`）だけを持つ env（ADR 2026-10-27-api-principals）。token の値は呼び出し元の file が決める。
pub fn web_operator_env(web_token: &str, operator_token: &str) -> TestEnv {
    TestEnv::with(EnvOptions {
        extra_tokens: vec![
            task_api::ApiToken::new(task_api::Principal::Human { name: "web".into() }, web_token),
            task_api::ApiToken::new(
                task_api::Principal::Operator {
                    name: "claude-code".into(),
                },
                operator_token,
            ),
        ],
        ..EnvOptions::default()
    })
}

/// `admin_env()` に対する `Authorization: Bearer`。
pub fn admin_headers() -> [(&'static str, &'static str); 1] {
    [("authorization", "Bearer s3cret-token-value")]
}

pub fn get_admin(path: &str) -> Request<Body> {
    get_with(path, &admin_headers())
}

pub fn post_admin(path: &str, body: &Value) -> Request<Body> {
    post_json_with(path, body, &admin_headers())
}

pub fn patch_admin(path: &str, body: &Value) -> Request<Body> {
    patch_json_with(path, body, &admin_headers())
}

pub fn put_admin(path: &str, body: &Value) -> Request<Body> {
    put_json_with(path, body, &admin_headers())
}

pub fn delete_admin(path: &str) -> Request<Body> {
    delete_with(path, &admin_headers())
}

pub fn post_json(path: &str, body: &Value) -> Request<Body> {
    Request::post(path)
        .header("host", HOST)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("request")
}

/// `post_json` にヘッダを足す（`authorization` を渡す admin エンドポイントのテスト用）。
pub fn post_json_with(path: &str, body: &Value, headers: &[(&str, &str)]) -> Request<Body> {
    let mut request = post_json(path, body);
    for (name, value) in headers {
        request.headers_mut().insert(
            axum::http::HeaderName::from_bytes(name.as_bytes()).expect("header name"),
            axum::http::HeaderValue::from_str(value).expect("header value"),
        );
    }
    request
}

pub fn patch_json_with(path: &str, body: &Value, headers: &[(&str, &str)]) -> Request<Body> {
    let mut request = Request::patch(path)
        .header("host", HOST)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    for (name, value) in headers {
        request.headers_mut().insert(
            axum::http::HeaderName::from_bytes(name.as_bytes()).expect("header name"),
            axum::http::HeaderValue::from_str(value).expect("header value"),
        );
    }
    request
}

pub fn put_json_with(path: &str, body: &Value, headers: &[(&str, &str)]) -> Request<Body> {
    let mut request = Request::put(path)
        .header("host", HOST)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    for (name, value) in headers {
        request.headers_mut().insert(
            axum::http::HeaderName::from_bytes(name.as_bytes()).expect("header name"),
            axum::http::HeaderValue::from_str(value).expect("header value"),
        );
    }
    request
}

pub fn delete_with(path: &str, headers: &[(&str, &str)]) -> Request<Body> {
    let mut request = Request::delete(path)
        .header("host", HOST)
        .body(Body::empty())
        .expect("request");
    for (name, value) in headers {
        request.headers_mut().insert(
            axum::http::HeaderName::from_bytes(name.as_bytes()).expect("header name"),
            axum::http::HeaderValue::from_str(value).expect("header value"),
        );
    }
    request
}

pub struct Resp {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("not JSON ({e}): {}", self.text()))
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

pub async fn send(app: &Router, request: Request<Body>) -> Resp {
    let response = app.clone().oneshot(request).await.expect("infallible");
    let status = response.status();
    let headers = response.headers().clone();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body")
        .to_vec();
    Resp {
        status,
        headers,
        body,
    }
}

/// problem+json の共通部分（`type` / `code` / `status` / `instance` = `X-Request-Id`）を確かめて本体を返す。
#[track_caller]
pub fn assert_problem(resp: &Resp, status: u16, code: &str) -> Value {
    assert_eq!(
        resp.status.as_u16(),
        status,
        "unexpected status; body: {}",
        resp.text()
    );
    assert_eq!(
        resp.header("content-type"),
        Some("application/problem+json")
    );
    let problem = resp.json();
    assert_eq!(problem["code"], code, "{problem}");
    assert_eq!(problem["status"], status);
    assert_eq!(problem["type"], format!("urn:celeris:problem:{code}"));
    let request_id = resp.header("x-request-id").expect("x-request-id");
    assert_eq!(
        problem["instance"],
        format!("urn:celeris:request:{request_id}")
    );
    assert!(problem["title"].is_string() && problem["detail"].is_string());
    problem
}

// ---- SSE ----

#[derive(Debug, Clone)]
pub struct Frame {
    pub event: String,
    pub id: Option<u64>,
    pub data: Value,
}

pub struct Sse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    stream: BodyDataStream,
    buf: String,
}

pub async fn open_stream(app: &Router, request: Request<Body>) -> Sse {
    let response = app.clone().oneshot(request).await.expect("infallible");
    Sse {
        status: response.status(),
        headers: response.headers().clone(),
        stream: response.into_body().into_data_stream(),
        buf: String::new(),
    }
}

impl Sse {
    /// 次のフレーム。`within` 以内に来なければ、またはストリームが終われば `None`。
    pub async fn next_frame(&mut self, within: Duration) -> Option<Frame> {
        let deadline = tokio::time::Instant::now() + within;
        loop {
            if let Some(pos) = self.buf.find("\n\n") {
                let raw: String = self.buf.drain(..pos + 2).collect();
                return Some(parse_frame(&raw));
            }
            match tokio::time::timeout_at(deadline, self.stream.next()).await {
                Ok(Some(Ok(bytes))) => self
                    .buf
                    .push_str(std::str::from_utf8(&bytes).expect("utf-8 frame")),
                _ => return None,
            }
        }
    }

    /// `name` のフレームが来るまで他（heartbeat / daemon 等）を読み飛ばす。
    pub async fn next_named(&mut self, name: &str, within: Duration) -> Option<Frame> {
        let deadline = tokio::time::Instant::now() + within;
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let frame = self.next_frame(remaining).await?;
            if frame.event == name {
                return Some(frame);
            }
        }
    }

    /// エラー応答（503 等）の本体。
    pub async fn into_body_json(mut self) -> Value {
        let mut bytes = Vec::new();
        while let Some(Ok(chunk)) = self.stream.next().await {
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).expect("problem JSON")
    }
}

fn parse_frame(raw: &str) -> Frame {
    let mut event = String::new();
    let mut id = None;
    let mut data = Value::Null;
    for line in raw.lines() {
        if let Some(v) = line.strip_prefix("event: ") {
            event = v.to_string();
        } else if let Some(v) = line.strip_prefix("id: ") {
            id = Some(v.parse().expect("numeric id"));
        } else if let Some(v) = line.strip_prefix("data: ") {
            data = serde_json::from_str(v).expect("JSON data line");
        }
    }
    Frame { event, id, data }
}

/// `cond` が真になるまで待つ（最大 `within`）。
pub async fn eventually(within: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let deadline = tokio::time::Instant::now() + within;
    loop {
        if cond() {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub fn progress(msg: &str) -> Event {
    Event::worker_progress("01J9ZX5T3K8Q7W6V5R4P3N2M1J", msg)
}

// ---- userns probe (ADR-0126 の流儀) ----

/// unprivileged user namespace が使えるか実際に試す（`unshare -Ur true` の成否）。sandbox で
/// userns が作れないときに偽を返す。`CELERIS_USERNS_TESTS=require` のときは偽を失敗として扱う
/// （task-worker の `db_guard_tests::userns_available` と同じ型）。
pub fn userns_available() -> bool {
    let available = std::process::Command::new("unshare")
        .args(["-Ur", "true"])
        .output()
        .is_ok_and(|out| out.status.success());
    if !available {
        assert_ne!(
            std::env::var("CELERIS_USERNS_TESTS").as_deref(),
            Ok("require"),
            "user namespace is required for this test"
        );
        eprintln!("skip: unprivileged user namespace is unavailable");
    }
    available
}

/// The CoS thread of a new project titled `key` (ADR 2026-10-22-cos-fixed-threads D1): tests that
/// need separate threads (one live run each) get one per project.
#[allow(dead_code)]
/// A read-only legacy thread as migration 0092 leaves old conversations (ADR
/// 2026-10-22-cos-fixed-threads D1). Nothing in the daemon creates one, so tests insert the row.
pub fn legacy_thread(env: &TestEnv, title: &str) -> String {
    let id = format!("legacy:{}", task_core::ProjectId::new());
    let now = "2026-10-21T00:00:00Z";
    let conn = rusqlite::Connection::open(&env.db_path).expect("open db");
    conn.execute(
        "INSERT INTO chat_threads(id,kind,title,status,created_at,updated_at) \
         VALUES(?1,'legacy',?2,'open',?3,?3)",
        rusqlite::params![id, title, now],
    )
    .expect("legacy thread");
    id
}

pub fn project_cos_thread(
    store: &task_core::SqliteStore,
    key: &str,
) -> task_core::chat::ChatThread {
    let now = time::OffsetDateTime::now_utc();
    let project = task_core::Project {
        id: task_core::ProjectId::new(),
        title: key.into(),
        request: key.into(),
        status: task_core::ProjectStatus::Active,
        workspace: None,
        archived_at: None,
        paused_from: None,
        auto_advance: false,
        slug: None,
        created_at: now,
        updated_at: now,
    };
    task_core::SqliteStore::project_create(store, &project).expect("project");
    store
        .cos_thread_open(
            &task_core::chat::ChatOpenThreadRequest {
                project_id: Some(project.id.to_string()),
            },
            now,
        )
        .expect("project thread")
        .thread
}

/// The project of a project CoS thread. A `task.create` from that thread's CoS names it (or a
/// parent): ADR 2026-12-07-goal-loop-real-llm-loop 付記 pivot-fix3 D2(i) refuses one with neither.
pub fn thread_project(store: &task_core::SqliteStore, thread_id: &str) -> String {
    store
        .chat_thread_get(thread_id)
        .expect("thread")
        .expect("thread exists")
        .project_id
        .expect("a project thread")
}

/// 秘書の組織 node を API から作る（201 を確かめる）。
pub async fn seed_secretary(app: &Router) {
    let resp = send(
        app,
        post_admin(
            "/api/v1/org",
            &serde_json::json!({"id": "secretary", "name": "秘書", "kind": "secretary", "brief": "案件を受け取る"}),
        ),
    )
    .await;
    assert_eq!(resp.status.as_u16(), 201, "{}", resp.text());
}

/// cron job の作成本文（毎日 04:00 Asia/Tokyo の知識整理）。
pub fn job_body(name: &str) -> Value {
    serde_json::json!({
        "name": name,
        "schedule": "0 4 * * *",
        "timezone": "Asia/Tokyo",
        "template": {
            "title": "知識整理: {date}",
            "objective": "KB と受信箱を整理する",
            "acceptance": [{"type": "reviewer", "text": "整理の記録がある"}],
            "lane": "cheap"
        }
    })
}

/// `git -C <dir> <args...>`（試験の下ごしらえ専用。失敗で止める）。
pub fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("git {args:?}: {e}"));
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// 実 browser の試験が起動する chrome-headless-shell（`CELERIS_TEST_BROWSER`、無ければ playwright の cache の最新）。
pub fn playwright_headless_shell() -> PathBuf {
    if let Ok(p) = std::env::var("CELERIS_TEST_BROWSER") {
        return PathBuf::from(p);
    }
    let home = std::env::var("HOME").expect("HOME");
    let base = Path::new(&home).join(".cache/ms-playwright");
    let mut found: Vec<PathBuf> = std::fs::read_dir(&base)
        .expect("playwright cache (agent-browser's browser) is required")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("chromium_headless_shell-"))
        })
        .map(|p| p.join("chrome-headless-shell-linux64/chrome-headless-shell"))
        .filter(|p| p.exists())
        .collect();
    found.sort();
    found.pop().expect("chrome-headless-shell not installed")
}

/// 試験用の authority ledger の許可を案件 `project` に置く（ADR 2026-12-16-objective-decision-loop D4、
/// ADR 2026-11-04-project-controller の I13 の付記）。CoS の操作の許可の門（`goal_guard::authority_gate`）は、対象の案件が
/// 決まれば controller の mode と thread の種類によらず当たる。門そのものを見ない試験（操作の領域の契約・strategy の門・
/// 冪等・discussion など）の CoS の fixture は、その案件に `classes` の許可を持たせて、門より後の検査を今までどおり見る。
/// 門の試験（`decision_loop_authz_`・`project_cos_`・`authority_ledger_`）は使わない。
pub fn grant_test_authority(store: &task_core::SqliteStore, project: &str, classes: &[&str]) {
    use time::format_description::well_known::Rfc3339;
    let now = time::OffsetDateTime::now_utc();
    let at = now.format(&Rfc3339).expect("now");
    let expires = (now + time::Duration::days(7))
        .format(&Rfc3339)
        .expect("expiry");
    store
        .write_tx::<_, task_core::store::StoreError, _>(|tx| {
            for class in classes {
                tx.execute(
                    "INSERT OR IGNORE INTO authority_grants (id, project_id, scope_kind, scope_ref, action_class, \
                     source_kind, source_ref, granted_by, note, expires_at, budget, created_at) \
                     VALUES (?1, ?2, 'project', ?2, ?3, 'human_operation', ?6, 'human:test', \
                     'test fixture', ?4, 100000, ?5)",
                    rusqlite::params![
                        format!("test-grant-{project}-{class}"),
                        project,
                        class,
                        expires,
                        at,
                        // store の根拠の規則: 人の `project.controller_put` の記録として読める形。
                        format!("project.controller_put:{project}:test-fixture"),
                    ],
                )
                .map_err(task_core::store::StoreError::from)?;
            }
            Ok(())
        })
        .expect("test grant");
}

/// [`grant_test_authority`] に渡す、門の全ての分類（`goal_guard::action_class_of` が付ける分類）。
pub const GATED_CLASSES: [&str; 6] = [
    "production",
    "external_publish",
    "destructive",
    "api_authorization",
    "opaque_external_effect",
    "launch_root",
];

/// 試験用の自己改善の累計の上限（D3 の 3 欄。既定の値はそのまま）。採否の門の「予算の内」を満たすだけの大きさ。
pub fn within_test_budget() -> task_ops::project_budget::BudgetLimits {
    task_ops::project_budget::BudgetLimits {
        self_improvement_max_usd_total_micros: Some(1_000_000_000_000),
        self_improvement_max_attempts: Some(10_000),
        self_improvement_max_concurrent: Some(10_000),
        ..task_ops::project_budget::BudgetLimits::default()
    }
}
