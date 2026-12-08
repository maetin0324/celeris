//! 人の操作の E2E（`goal_loop_human_ops_e2e.rs`、ADR 2026-12-07-goal-loop-human-ops-e2e-harness）と A2 の E2E
//! （`project_controller_e2e.rs`）の共通部分。
//!
//! - [`project_row`]・[`approve_roadmap`]・[`reached_grader`] は両方の試験が使う（写しを置かない）。
//! - [`HumanOpsWorld`]: 一時 dir の DB、本番の組み立て（`celeris::api_settings`・`task_api::router`）の API を人の token
//!   （`human:web`。Web の button と同じ）と CoS の run の bearer で in-process に呼び（`oneshot`）、本番の
//!   `build_dispatcher` に control-ts の bundle の `TsProjectDecider` を入れて controller の tick を仮想時刻で回す。
//!   再起動は dispatcher を捨て、`SqliteStore::open` と `build_dispatcher` で作り直す。LLM を呼ばない（CoS の run は
//!   起こさず、bearer だけを発行する。worker の run は [`WORKER_STUB`] の sh が受ける）。本番の DB・config・daemon に
//!   触れない。計画の実行を見る試験は [`HumanOpsWorld::start_with`] で config に節を足し、[`HumanOpsWorld::dispatch`]
//!   で本物の `Dispatcher::tick` を回す。
//!
//! 時刻（WU harness の記録 §時刻）: API の handler は実時計（`OffsetDateTime::now_utc`）で書き、dispatcher は仮想時刻
//! （`test_hooks::e2e::set_wall_clock`）で読む。仮想時刻は実時計より 1 日前から始め、人・CoS の API を呼ぶたびに直後に
//! 実時計の値まで進める（[`HumanOpsWorld::sync_clock`]。戻さない）。tick は API の書いた行より後の時刻で判定し、
//! 「wake・human_epoch の時刻が今より未来」という逆転が起きない。tick は毎回 5 分進めてから回す（[`HumanOpsWorld::tick`]）。

// 試験 file ごとに使う helper が違う。
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::Request;
use celeris::{ClusterMasters, Config, build_dispatcher};
use serde_json::{Value, json};
use task_core::chat::{ChatOpenThreadRequest, ChatPostMessageRequest, ChatSendMode};
use task_core::project_proposal as pp;
use task_core::project_wake::ProjectControllerDecision;
use task_core::roadmap::{RoadmapOutcomeSpec, RoadmapProposalInput};
use task_core::store::{RoadmapWriteError, SqliteStore};
use task_core::{DaemonMode, InstanceRole, Project, ProjectId, ProjectStatus, SharedRole, TaskId};
use task_dispatch::Dispatcher;
use task_dispatch::dispatcher::test_hooks::e2e;
use task_dispatch::project_decider_ts::TsProjectDecider;
use task_dispatch::script_policy::PolicyScript;
use time::OffsetDateTime;
use tower::ServiceExt;

use super::script_compare::{dist_bundle, start_policy};

/// 人の token の主体（`human:web`。Web の画面が使う token と同じ種類）。
pub const HUMAN_ACTOR: &str = "human:web";
const HUMAN_TOKEN: &str = "human-ops-web-token";
/// `Host` の検査に使う listen の値（`oneshot` なので bind しない）。
const LISTEN: &str = "127.0.0.1:7799";
/// tick ごとに進める仮想時刻（`Pilot` の 5 分刻みと同じ）。
pub const TICK_STEP_SECS: i64 = 300;
/// 停滞の判定を止める時刻（`Pilot::start_daemon` と同じ。controller の判定だけを回す）。
const NO_STAGNATION: &str = "2100-01-01T00:00:00Z";

/// 案件の行（一時 DB に `project_create` で入れる）。
pub fn project_row(request: &str, title: &str) -> Project {
    let now = OffsetDateTime::now_utc();
    Project {
        auto_advance: false,
        slug: None,
        archived_at: None,
        paused_from: None,
        id: ProjectId::new(),
        title: title.into(),
        request: request.into(),
        status: ProjectStatus::Active,
        workspace: None,
        created_at: now,
        updated_at: now,
    }
}

/// Roadmap の Outcome の行（`title` は id と同じ、優先度 0、check 無し）。
pub fn outcome(id: &str, acceptance: &[&str], depends_on: &[&str]) -> RoadmapOutcomeSpec {
    RoadmapOutcomeSpec {
        id: id.into(),
        title: id.into(),
        acceptance: acceptance.iter().map(|a| (*a).to_owned()).collect(),
        priority: 0,
        depends_on: depends_on.iter().map(|d| (*d).to_owned()).collect(),
        dropped: false,
        checks: Vec::new(),
    }
}

/// 人が `outcomes` の Roadmap を今の approved の版の上に提案し、同じ tx で承認する（store の直書き。試験の前提を置く）。
/// 返り値は承認した版の番号。
pub fn approve_roadmap(
    store: &SqliteStore,
    project: ProjectId,
    outcomes: Vec<RoadmapOutcomeSpec>,
    by: &str,
    now: OffsetDateTime,
) -> i64 {
    let pid = project.to_string();
    let base_version = store
        .roadmap_approved(&pid)
        .expect("roadmap_approved")
        .map(|v| v.version);
    let input = RoadmapProposalInput {
        base_version,
        change_reason: "e2e".into(),
        outcomes,
    };
    store
        .write_tx::<_, RoadmapWriteError, _>(|tx| {
            let v = SqliteStore::roadmap_propose_tx(tx, &pid, &input, "sha", by, now)?;
            SqliteStore::roadmap_decide_tx(tx, &pid, v.version, true, None, by, now)?;
            Ok(v.version)
        })
        .expect("roadmap")
}

/// root の Outcome `outcome` について、check-verdict を通った grader の判定（`reached`）の snapshot の行。
pub fn reached_grader(root: TaskId, outcome: &str) -> pp::SnapshotGrader {
    pp::SnapshotGrader {
        outcome_id: outcome.into(),
        result: pp::GRADER_REACHED.into(),
        reason_code: None,
        verdict_sha256: pp::sha256_hex(&format!("{root}:{outcome}")),
        verdict_ref: format!("artifact:{root}/goal-grader/{outcome}/verdict.json"),
        not_reached: Vec::new(),
    }
}

/// HTTP の応答（status と JSON の本文。本文が JSON でなければ文字列）。
#[derive(Debug, Clone)]
pub struct Resp {
    pub status: u16,
    pub body: Value,
}

/// 人の操作の E2E の世界: 一時 DB・API の router・本物の dispatcher の controller・仮想時刻。
pub struct HumanOpsWorld {
    dir: tempfile::TempDir,
    pub config: Config,
    /// 試験が読む store（dispatcher と API はそれぞれ自分の接続を開く）。
    pub store: Arc<SqliteStore>,
    pub project: ProjectId,
    app: axum::Router,
    clock: Arc<Mutex<OffsetDateTime>>,
    d: Option<Dispatcher>,
    script: Arc<dyn PolicyScript>,
    _runtime: celeris_script::ScriptRuntimeHandle,
    _daemon_tx: tokio::sync::watch::Sender<Option<task_ops::daemon::DaemonSnapshot>>,
    /// 案件の CoS thread の run の bearer と、その run の入力の人の発言の id（最初の [`HumanOpsWorld::cos_op`] か
    /// [`HumanOpsWorld::cos_instruction`] で立てて使い回す）。
    cos_run: Option<(String, String)>,
    cos_ops: u32,
    starts: u32,
}

impl HumanOpsWorld {
    /// 世界を作る。bundle が無ければ `None`（`CELERIS_SCRIPT_REQUIRE_BUNDLE=1` では `dist_bundle` が失敗する）。
    /// 案件は `request` の依頼文で作り、`before_enable` で前提（Roadmap の版など）を置いてから、人の token の
    /// `PUT …/controller`（mode `enabled`）で controller を上げる。dispatcher はまだ tick しない。
    pub async fn start(
        test: &str,
        request: &str,
        before_enable: impl FnOnce(&SqliteStore, ProjectId),
    ) -> Option<Self> {
        Self::start_with(test, request, "", before_enable).await
    }

    /// [`HumanOpsWorld::start`] に、config の末尾へ `extra_toml` の節（`[execution]` など）を足したもの。
    pub async fn start_with(
        test: &str,
        request: &str,
        extra_toml: &str,
        before_enable: impl FnOnce(&SqliteStore, ProjectId),
    ) -> Option<Self> {
        let bundle = dist_bundle(test, "project_controller")?;
        let sha = bundle.manifest.bundle_sha256.clone();
        let (runtime, policy) = start_policy(bundle.source(), sha);
        let dir = tempfile::tempdir().expect("tempdir");
        let home = dir.path();
        std::fs::create_dir_all(home.join("ws")).expect("ws");
        std::fs::write(home.join("human.token"), format!("{HUMAN_TOKEN}\n")).expect("token");
        let store = Arc::new(SqliteStore::open(&home.join("celeris.sqlite3")).expect("open store"));
        let project = project_row(request, "pilot:human-ops");
        store.project_create(&project).expect("project");
        before_enable(&store, project.id);
        std::fs::write(
            home.join("config.toml"),
            format!("{}{extra_toml}", config_text(project.id)),
        )
        .expect("config");
        let config = Config::load(&home.join("config.toml")).expect("config load");
        let settings = celeris::api_settings(
            &config,
            LISTEN.parse().expect("listen"),
            vec![task_api::ApiToken::new(
                task_api::Principal::Human { name: "web".into() },
                HUMAN_TOKEN,
            )],
            "01J00000000000000000000000".into(),
            "2026-12-07T00:00:00Z".into(),
            None,
            "dev".into(),
            DaemonMode::Normal,
            SharedRole::new(InstanceRole::Active),
            None,
        );
        let (daemon_tx, daemon_rx) = tokio::sync::watch::channel(None);
        // daemon の組み立て（`daemon/api.rs`）と同じく、mode を上げられる案件の許可リストと予算の上限を渡す。
        let pc = config
            .project_controller
            .as_ref()
            .expect("[project_controller]");
        let state = task_api::ApiState::new(settings, daemon_rx)
            .expect("api state")
            .with_project_controller(pc.enabled, pc.allowed_project_ids.clone())
            .with_project_controller_budget(pc.budget.limits());
        let clock = Arc::new(Mutex::new(
            OffsetDateTime::now_utc() - time::Duration::days(1),
        ));
        let mut world = Self {
            dir,
            config,
            store,
            project: project.id,
            app: task_api::router(state),
            clock,
            d: None,
            script: policy,
            _runtime: runtime,
            _daemon_tx: daemon_tx,
            cos_run: None,
            cos_ops: 0,
            starts: 0,
        };
        world.start_daemon();
        let r = world
            .human(
                "PUT",
                &world.project_path("/controller"),
                json!({"mode": "enabled", "expected_revision": 0, "reason": "人の操作の E2E"}),
            )
            .await;
        assert_eq!(r.status, 200, "controller put: {:?}", r.body);
        Some(world)
    }

    /// `/api/v1/projects/<案件>{rest}`。
    pub fn project_path(&self, rest: &str) -> String {
        format!("/api/v1/projects/{}{rest}", self.project)
    }

    fn db_path(&self) -> PathBuf {
        self.dir.path().join("celeris.sqlite3")
    }

    /// 本番の `build_dispatcher` で dispatcher を作り、仮想時刻・停滞の判定の停止・TS の controller を入れる。
    fn start_daemon(&mut self) {
        self.starts += 1;
        let mut d = build_dispatcher(&self.config, ClusterMasters::default()).expect("dispatcher");
        e2e::set_wall_clock(&mut d, self.clock.clone());
        e2e::set_stagnation_checked_at(&mut d, at(NO_STAGNATION));
        let pc = self
            .config
            .project_controller
            .as_ref()
            .expect("[project_controller]");
        assert!(
            d.set_project_controller(
                pc.settings(),
                Box::new(TsProjectDecider::with_fixed_script(
                    pc.budget.decider_limits(),
                    self.script.clone(),
                )),
                format!("human-ops-{}", self.starts),
            ),
            "the controller needs the CoS chat pipeline"
        );
        self.d = Some(d);
    }

    /// 再起動: dispatcher と試験の store を捨て、`SqliteStore::open` と `build_dispatcher` で作り直す。
    pub fn restart(&mut self) {
        self.d = None;
        self.store = Arc::new(SqliteStore::open(&self.db_path()).expect("reopen store"));
        self.start_daemon();
    }

    /// 仮想時刻を [`TICK_STEP_SECS`] 進めてから、controller の tick の段だけを 1 回回す（`tick_cron_jobs` が呼ぶ関数と
    /// 同じ）。API の人の操作が入れる wake は 30 秒の coalesce（task-api `human_epoch::COALESCE_SECS`）の後に due になる
    /// ので、操作の直後の tick もこの前進で wake を拾う。
    pub fn tick(&mut self) {
        self.advance(TICK_STEP_SECS);
        e2e::tick_project_controller(self.d.as_mut().expect("dispatcher"));
    }

    /// 本物の `Dispatcher::tick` を 1 回回す（run の起動・照合・WU の進行・cron の段。仮想時刻は進めない）。
    pub fn dispatch(&mut self) -> task_dispatch::TickReport {
        self.d
            .as_mut()
            .expect("dispatcher")
            .tick()
            .expect("dispatcher tick")
    }

    /// 仮想時刻を `secs` 秒進める。
    pub fn advance(&self, secs: i64) {
        let mut c = self.clock.lock().expect("clock");
        *c += time::Duration::seconds(secs);
    }

    pub fn now(&self) -> OffsetDateTime {
        *self.clock.lock().expect("clock")
    }

    /// 仮想時刻を実時計の今まで進める（戻さない）。API を呼んだ直後に使う。
    pub fn sync_clock(&self) {
        let real = OffsetDateTime::now_utc();
        let mut c = self.clock.lock().expect("clock");
        if *c < real {
            *c = real;
        }
    }

    async fn send(&self, method: &str, path: &str, bearer: &str, body: Option<Value>) -> Resp {
        let mut req = Request::builder()
            .method(method)
            .uri(path)
            .header("host", LISTEN)
            .header("authorization", bearer);
        let body = match body {
            Some(v) => {
                req = req.header("content-type", "application/json");
                Body::from(v.to_string())
            }
            None => Body::empty(),
        };
        let response = self
            .app
            .clone()
            .oneshot(req.body(body).expect("request"))
            .await
            .expect("infallible");
        let status = response.status().as_u16();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        let body = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
        Resp { status, body }
    }

    /// 人の token（`human:web`）で API を呼び、直後に仮想時刻を実時計に合わせる。
    pub async fn human(&self, method: &str, path: &str, body: Value) -> Resp {
        let r = self
            .send(method, path, &format!("Bearer {HUMAN_TOKEN}"), Some(body))
            .await;
        self.sync_clock();
        r
    }

    /// 人の token で GET する。
    pub async fn get(&self, path: &str) -> Resp {
        self.send("GET", path, &format!("Bearer {HUMAN_TOKEN}"), None)
            .await
    }

    /// 案件の CoS の run の bearer で `POST /cos/operations` に `method path body` を包んで送る（[`HumanOpsWorld::cos_op`] の
    /// envelope の追加の欄なし）。
    pub async fn cos(&mut self, method: &str, path: &str, body: Value) -> Resp {
        self.cos_op(method, path, body, json!({})).await
    }

    /// CoS の run の入力の人の発言の id（envelope の `instructed_by` に引ける発言。run が無ければ立てる）。
    pub fn cos_instruction(&mut self) -> String {
        self.cos_run().1
    }

    fn cos_run(&mut self) -> (String, String) {
        if self.cos_run.is_none() {
            self.cos_run = Some(self.open_cos_run());
        }
        self.cos_run.clone().expect("cos run")
    }

    /// 案件の CoS thread に run を立て（最初の呼び出しだけ。message の queue と claim。LLM は起こさない）、その run の
    /// bearer で `POST /cos/operations` に `method path body` を包んで送る。`extra` の欄（`strategy`・`instructed_by`
    /// など）は envelope にそのまま足す。操作ごとに idempotency key を変える。直後に仮想時刻を実時計に合わせる。
    pub async fn cos_op(&mut self, method: &str, path: &str, body: Value, extra: Value) -> Resp {
        let (bearer, _) = self.cos_run();
        self.cos_ops += 1;
        let mut envelope = json!({
            "idempotency_key": format!("human-ops-{}", self.cos_ops),
            "expected_revision": null,
            "reason": "人が依頼した",
            "policy_version": "1",
            "request": {"method": method, "path": path, "body": body},
        });
        if let (Value::Object(envelope), Value::Object(extra)) = (&mut envelope, extra) {
            envelope.extend(extra);
        }
        let r = self
            .send(
                "POST",
                "/api/v1/cos/operations",
                &format!("Bearer {bearer}"),
                Some(envelope),
            )
            .await;
        self.sync_clock();
        r
    }

    /// 案件の CoS thread に message を queue して run を claim し、その run の bearer と入力の発言の id を返す。
    fn open_cos_run(&self) -> (String, String) {
        let now = OffsetDateTime::now_utc();
        let thread = self
            .store
            .cos_thread_open(
                &ChatOpenThreadRequest {
                    project_id: Some(self.project.to_string()),
                },
                now,
            )
            .expect("project thread")
            .thread;
        self.store
            .chat_message_post(
                &thread.id,
                &ChatPostMessageRequest {
                    client_message_id: "message-human-ops-cos".into(),
                    text: "人の依頼".into(),
                    attachment_ids: vec![],
                    reply_to_id: None,
                    mode: ChatSendMode::Queue,
                    resume_queue: false,
                    discussion_mode: None,
                },
                now,
            )
            .expect("message");
        let run = "run-human-ops-cos";
        let input = self
            .store
            .chat_run_claim_next(&thread.id, run, &json!({}), now)
            .expect("claim")
            .expect("run")
            .input_message_id;
        let bearer =
            task_api::cos::issue_run_bearer(&self.store, &thread.id, run, time::Duration::hours(1))
                .expect("issue bearer");
        self.store
            .chat_run_record_policy(run, "1", "test")
            .expect("policy");
        (bearer, input)
    }

    /// controller の判断の記録（古い順）。
    pub fn decisions(&self) -> Vec<ProjectControllerDecision> {
        let mut rows = self
            .store
            .project_controller_decisions(&self.project.to_string(), None, 5000)
            .expect("decisions");
        rows.reverse();
        rows
    }

    /// 判断のうち root の起票（`launch_root`）が提案した Outcome の id の並び（古い順）。
    pub fn launched_outcomes(&self) -> Vec<Vec<String>> {
        self.decisions()
            .iter()
            .filter_map(|d| serde_json::from_str::<Value>(&d.proposal_json).ok())
            .filter(|v| v["proposal"]["action"]["kind"] == "launch_root")
            .map(|v| {
                v["proposal"]["action"]["root"]["outcome_ids"]
                    .as_array()
                    .map(|ids| {
                        ids.iter()
                            .filter_map(|i| i.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .collect()
    }

    /// 案件の root（親の無い task）の id（作られた順）。
    pub fn roots(&self) -> Vec<TaskId> {
        let mut roots: Vec<task_core::Task> = self
            .store
            .list(None)
            .expect("list")
            .into_iter()
            .filter(|t| t.project_id == Some(self.project) && t.parent_id.is_none())
            .collect();
        roots.sort_by_key(|t| t.created_at);
        roots.into_iter().map(|t| t.id).collect()
    }

    /// root の task id → 起票時に写した Roadmap の版（`task_roadmap_specs`）。
    pub fn root_versions(&self) -> BTreeMap<String, i64> {
        self.store
            .task_roadmap_specs(&self.project.to_string())
            .expect("task_roadmap_specs")
    }
}

fn at(s: &str) -> OffsetDateTime {
    OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).expect("rfc3339")
}

/// worker の stub（fake の harness の command。LLM を呼ばない）: run の要求（stdin の JSON）を読み、`done` を返す。
/// planner の run（要求に `execution_planner` がある）では、作業場所（cwd）に試験が置いた `plan.json` があれば
/// `artifacts_dir` の `execution-plan.json` に写す（planner の出力の代役。計画の検証・採用は本物の dispatcher が行う）。
/// それ以外の run は `artifacts_dir` に `result.json`（`summary` だけ）を書く。
const WORKER_STUB: &str = r#"p=$(cat); a=$(printf '%s' "$p" | grep -o '"artifacts_dir":"[^"]*"' | head -n 1 | cut -d '"' -f 4); mkdir -p "$a"; case "$p" in *'"execution_planner":'*) if [ -f plan.json ]; then cp plan.json "$a/execution-plan.json"; fi ;; *) echo '{"summary":"ok","evidence":[]}' > "$a/result.json" ;; esac; echo '{"type":"done","summary":"ok","evidence":[]}'"#;

/// 本番の config の最小形（fake の harness・controller enabled・この案件だけを許す）。
fn config_text(project: ProjectId) -> String {
    format!(
        r#"
db = "celeris.sqlite3"
workspace_root = "ws"
tick_ms = 20
max_concurrency = 2

[api]
listen = "{LISTEN}"

[[api.tokens]]
principal = "{HUMAN_ACTOR}"
token_file = "human.token"

[adapters.fake]
command = ["sh", "-c", '''{WORKER_STUB}''']

[llm_sources.local]
kind = "fake"
accounts = ["a1"]
models = ["model-a"]

[harnesses.fake]
kind = "fake"
api_formats = ["fake"]
source_kinds = ["fake"]

[route_defaults.fake]
candidates = [{{ source = "local", model = "model-a" }}]

[harness_selection]
execution_class_defaults = {{}}
rules = [{{ harness = "fake", required_capabilities = [] }}]

[project_controller]
enabled = true
allowed_project_ids = ["{project}"]
coalesce_secs = 0
"#
    )
}
