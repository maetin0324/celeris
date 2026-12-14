//! ADR-0040 D4（Phase 47）: 1 つの SQLite に対して 2 つの celeris を**同じプロセスの中で**起こし、
//! ライブ引き継ぎ（新 standby → 旧 draining → 新 active）が実際に起きることを見る。
//!
//! 見るもの（ADR-0040 §4 の受け入れ条件）:
//! - (a) 新しいリリースは `standby` で起き、旧が `draining` になり、新が `active` になる。
//! - (b) `draining` の手元の run は**旧が最後まで面倒を見**、新は二重に dispatch しない
//!   （`WorkerStarted` はそのタスクに 1 回だけ）。旧は run が 0 になったら `drained_at` を書いて exit 0。
//! - (c) `--mode verify` は ready なタスクを dispatch せず、`daemon_instances` にも書かない。
//! - (d) 同じ `release` の二重起動は exit 3（バイナリごと確かめる）。
//! - (e) `active` の heartbeat が止まれば `standby` が `active` になる。
//! - (g) `SO_REUSEPORT`: 同じポートに 2 つの listener が bind できる。
//!
//! 外部ネットワークには出ない（ワーカーは `sh` の偽アダプタ、API は loopback）。

#[path = "support/wait.rs"]
mod wait;

use std::path::{Path, PathBuf};
use std::time::Duration;

// Instance startup and handoff can exceed 10 seconds on a busy host; keep
// state waits generous while allowing the condition to end each wait early.
// main（ADR-0125）の長い保険 120 秒に揃える。
const STATE_WAIT: Duration = Duration::from_secs(120);

use celeris::{Config, Exit, RunOptions};
use task_core::{
    Budget, Check, Criterion, Event, InstanceRole, SqliteStore, Status, Task, TaskId, TaskKind,
    Tier, WorkerHint, WorkspaceSpec,
};
use time::OffsetDateTime;
use wait::wait_until;

/// 偽のワーカー: 2 秒眠ってから `done` を 1 行返す（引き継ぎの間ずっと走っている run を作るため）。
/// TOML には**リテラル文字列**（`'...'`）として書くので、ここの `\"` はそのまま `sh` に渡る。
const SLOW_FAKE: &str = r#"cat >/dev/null; sleep 2; printf "{\"type\":\"done\",\"summary\":\"fake\",\"evidence\":[]}\n""#;

struct Env {
    _dir: tempfile::TempDir,
    root: PathBuf,
    config_path: PathBuf,
    db: PathBuf,
}

/// ADR 2026-10-11 llm-source-harness-selection: 偽の source・harness と、どのタスクもそれを選ぶ規則。
const FAKE_ROUTE: &str = r#"
[llm_sources.local]
kind = "fake"
accounts = ["a1"]
models = ["fake"]

[harnesses.fake]
kind = "fake"
api_formats = ["fake"]
source_kinds = ["fake"]

[route_defaults.fake]
candidates = [{ source = "local", model = "fake" }]

[harness_selection]
execution_class_defaults = {}
rules = [{ harness = "fake", required_capabilities = [] }]
"#;

/// 既定の `lease_grace_secs`（heartbeat の新しさの窓は `3 × tick + lease_grace` = 4.3 秒）。
const DEFAULT_LEASE_GRACE_SECS: u64 = 4;
/// 種として手で置いた `active` 行（heartbeat を打たない）を、新しいインスタンスの起動中ずっと
/// 「新しい」とみなすための `lease_grace_secs`。既定の 4 秒だと `cargo test --workspace` の負荷下で
/// celeris の起動（コンテナ runtime 検出など）が 10 秒を超えることがあり、種の行が「死んだ」と
/// 判定されて二重起動検出（exit 3）や standby の経路を通らなかった。早く進めば早く抜けるので
/// 通常の所要時間は変わらない（(e) だけは種の行が古くなるまでこの秒数を待つ）。
const SEEDED_LEASE_GRACE_SECS: u64 = 60;

impl Env {
    fn new() -> Self {
        Self::with_extra("")
    }

    fn with_extra(extra: &str) -> Self {
        Self::with_body(&Self::fake_body(extra))
    }

    /// 偽のアダプタ 1 つの土台に、`lease_grace_secs` だけ既定より広い値を入れた環境。
    fn with_lease_grace(lease_grace_secs: u64) -> Self {
        Self::with_body_and_grace(&Self::fake_body(""), lease_grace_secs)
    }

    fn fake_body(extra: &str) -> String {
        format!(
            r#"
[adapters.fake]
command = ["sh", "-c", '{SLOW_FAKE}']

{FAKE_ROUTE}
{extra}
"#
        )
    }

    /// 共通の土台（`db` / `workspace_root` / tick など）に `body` を足した設定で環境を作る。
    /// `body` にプロバイダを書かなければ「偽のアダプタが 1 つも無い設定」になる（ADR-0041 D5 のテスト用）。
    fn with_body(body: &str) -> Self {
        Self::with_body_and_grace(body, DEFAULT_LEASE_GRACE_SECS)
    }

    fn with_body_and_grace(body: &str, lease_grace_secs: u64) -> Self {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e}"));
        let root = dir.path().to_path_buf();
        std::fs::create_dir_all(root.join("ws")).unwrap_or_else(|e| panic!("ws: {e}"));
        let config_path = root.join("config.toml");
        std::fs::write(
            &config_path,
            format!(
                r#"
db = {{ path = "celeris.sqlite3", worker_read_only = false }}
workspace_root = "ws"
tick_ms = 100
max_concurrency = 2
lease_grace_secs = {lease_grace_secs}
idle_timeout_secs = 30
kill_grace_secs = 1

[handoff]
drain_timeout_secs = 60

# host の disk の空きを見ない（guard の既定 min_free_disk_pct = 10 は host の `/`・workspace root・build cache を、
# disk_watch の既定は `/`・`/local`・`/tmp` を 80% / 95% で測る）。guard が空き不足と答えると run が dispatch されず、
# disk_watch の critical は genre の無い task を止める。dispatch の回数と verify の cos_inbox_items 0 行を確かめる
# この試験が host の空きで落ちる（agent-docs/progress/2026-12-13-inbox-tests-host-disk-config.md）。
[dispatch]
min_free_disk_pct = 0.0

[maintenance]
disk_watch = []
{body}
"#
            ),
        )
        .unwrap_or_else(|e| panic!("config: {e}"));
        let db = root.join("celeris.sqlite3");
        Self {
            _dir: dir,
            root,
            config_path,
            db,
        }
    }

    fn config(&self) -> Config {
        Config::load(&self.config_path).unwrap_or_else(|e| panic!("load: {e}"))
    }

    fn store(&self) -> SqliteStore {
        SqliteStore::open(&self.db).unwrap_or_else(|e| panic!("open: {e}"))
    }

    /// ready なタスクを 1 件置く（受け入れ条件はコマンドなので、レビューに LLM は要らない）。
    fn ready_task(&self, title: &str) -> TaskId {
        self.ready_task_with(title, None, None)
    }

    /// ADR-0041 D5: 検証の煙試験と同じ形のタスク（`genre = "smoke"`、harness は `smoke`）。
    /// `verify.sh` の検査 6 が `POST /tasks {genre: "smoke", role: "smoke"}` で作るものと同じ
    /// （組み込みの `smoke` 役割が `harness = "smoke"` を入れる）。
    fn smoke_task(&self, title: &str) -> TaskId {
        self.ready_task_with(title, Some("smoke"), Some("smoke"))
    }

    fn ready_task_with(&self, title: &str, genre: Option<&str>, harness: Option<&str>) -> TaskId {
        let task = self.task_spec_with(title, genre, harness);
        self.store().insert(&task).expect("insert task");
        task.id
    }

    fn task_spec_with(&self, title: &str, genre: Option<&str>, harness: Option<&str>) -> Task {
        let ws = self.root.join("ws").join(title);
        std::fs::create_dir_all(&ws).unwrap_or_else(|e| panic!("ws: {e}"));
        let now = OffsetDateTime::now_utc();
        Task {
            harness_id: harness.map(task_core::llm_route::HarnessId::from),
            requirements: Default::default(),
            tree: None,
            paused_at: None,
            routing: None,
            mode: Default::default(),
            skills: Vec::new(),
            repos: Vec::new(),
            id: TaskId::new(),
            parent_id: None,
            kind: TaskKind::Execute,
            title: title.into(),
            objective: "phase 47 handoff".into(),
            acceptance: vec![Criterion {
                text: "true".into(),
                check: Check::Command {
                    cmd: "true".into(),
                    expect_exit: 0,
                },
            }],
            inputs: vec![],
            depends_on: vec![],
            status: Status::Ready,
            priority: 0,
            worker_hint: WorkerHint {
                tier: Tier::Standard,
            },
            workspace: WorkspaceSpec::Local {
                path: ws,
                mode: None,
            },
            budget: Budget {
                max_turns: 4,
                max_wall_secs: 60,
                max_retries: 0,
                max_tokens: None,
            },
            attempts: 0,
            lease: None,
            created_at: now,
            updated_at: now,
            role: None,
            genre: genre.map(str::to_string),
            aggregate: false,
            project_id: None,
            milestone_id: None,
            assignee: None,
            conversation: None,
            labels: Vec::new(),
            category: Default::default(),
        }
    }
}

fn options(release: &str, max_ticks: u64, until_idle: bool) -> RunOptions {
    RunOptions {
        until_idle,
        max_ticks,
        mode: task_core::DaemonMode::Normal,
        release: Some(release.to_string()),
    }
}

fn worker_starts(store: &SqliteStore, task_id: TaskId) -> usize {
    store
        .events_for(task_id)
        .unwrap_or_else(|e| panic!("events: {e}"))
        .iter()
        .filter(|(_, e)| matches!(e, Event::WorkerStarted { role: None, .. }))
        .count()
}

fn role_of(store: &SqliteStore, release: &str) -> Option<InstanceRole> {
    store
        .instance_list()
        .unwrap_or_else(|e| panic!("instances: {e}"))
        .into_iter()
        .find(|i| i.release == release)
        .map(|i| i.role)
}

/// (a) 新しいリリースが standby で起き、旧が draining になり、新が active になる。
/// (b) draining の手元の run は旧が完了させ、新は二重に dispatch しない。旧は exit 0（`Exit::Drained`）。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_newer_release_takes_over_while_the_old_one_finishes_its_run() {
    // 旧の run は「新が active になったのを試験が見る」まで終わらない（ゲートのファイルを待つ）。
    // 固定の `sleep 2` だと、負荷下で新の起動（`build_dispatcher`）が 2 秒を超えたとき、新が active になる前に
    // run が終わって新が idle で即座に抜け（`until_idle`）、行が消えて「新が active にならない」で落ちた
    // （R7-6 の調査: 新の build_dispatcher 2.8 秒の回で、ADR-0095 のガードの有無に関係なく再現）。
    let gate_dir = tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e}"));
    let gate = gate_dir.path().join("release-the-run");
    let gated_fake = format!(
        r#"cat >/dev/null; timeout 300 sh -c "until test -e {gate}; do sleep 0.05; done" || exit 1; printf "{{\"type\":\"done\",\"summary\":\"fake\",\"evidence\":[]}}\n""#,
        gate = gate.display()
    );
    let env = Env::with_body(&format!(
        r#"
[adapters.fake]
command = ["sh", "-c", '{gated_fake}']

{FAKE_ROUTE}
"#
    ));
    let task_id = env.ready_task("handoff");
    let store = env.store();

    // 旧（release = "old"）を起こす。ready なタスクを 1 件 dispatch する。
    let old = tokio::spawn(celeris::run(env.config(), options("old", 4000, false)));
    assert!(
        wait_until(STATE_WAIT, || {
            store.get(task_id).ok().flatten().map(|t| t.status) == Some(Status::Running)
        })
        .await,
        "旧インスタンスがタスクを dispatch しない"
    );
    assert_eq!(role_of(&store, "old"), Some(InstanceRole::Active));
    let lease_before = store
        .get(task_id)
        .unwrap_or_else(|e| panic!("get: {e}"))
        .and_then(|t| t.lease)
        .unwrap_or_else(|| panic!("running task must hold a lease"));

    // 新（release = "new"）を起こす。idle になったら自分で止まる。
    let new = tokio::spawn(celeris::run(env.config(), options("new", 4000, true)));

    // (a) 新は standby → 旧が draining → 新が active。
    assert!(
        wait_until(STATE_WAIT, || role_of(&store, "old")
            == Some(InstanceRole::Draining))
        .await,
        "旧が draining にならない"
    );
    assert!(
        wait_until(STATE_WAIT, || role_of(&store, "new")
            == Some(InstanceRole::Active))
        .await,
        "新が active にならない"
    );
    // 新が active になったのを見たので、旧の run を終わらせる。
    std::fs::write(&gate, "").unwrap_or_else(|e| panic!("gate: {e}"));

    // (b) 旧は手元の run を最後まで面倒を見て、drained_at を書いて exit 0 する。
    let old_exit = tokio::time::timeout(STATE_WAIT, old)
        .await
        .unwrap_or_else(|_| panic!("旧インスタンスが drain で終わらない"))
        .unwrap_or_else(|e| panic!("join: {e}"))
        .unwrap_or_else(|e| panic!("run: {e}"));
    assert_eq!(old_exit, Exit::Drained);

    let new_exit = tokio::time::timeout(STATE_WAIT, new)
        .await
        .unwrap_or_else(|_| panic!("新インスタンスが idle で終わらない"))
        .unwrap_or_else(|e| panic!("join: {e}"))
        .unwrap_or_else(|e| panic!("run: {e}"));
    assert_eq!(new_exit, Exit::Idle);

    // run を起こしたのは 1 回だけ（新 active はリースが生きている running を二重に dispatch しない）。
    assert_eq!(worker_starts(&store, task_id), 1, "run が二重に起きた");
    let finished = store
        .events_for(task_id)
        .unwrap_or_else(|e| panic!("events: {e}"))
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkerFinished {
                run_id,
                outcome,
                role: None,
                ..
            } => Some((run_id, outcome)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(finished.len(), 1, "{finished:?}");
    assert_eq!(
        finished[0].0, lease_before.worker_run_id,
        "旧が起こした run が旧の手で終わっている"
    );
    assert!(finished[0].1.starts_with("done"), "{finished:?}");
    let status = store
        .get(task_id)
        .unwrap_or_else(|e| panic!("get: {e}"))
        .map(|t| t.status);
    assert_eq!(status, Some(Status::Done));
}

/// (c) `--mode verify` は `genre = "smoke"` 以外の ready なタスクを dispatch せず、`daemon_instances`
/// にも書かない（マイグレーションは適用される）。
///
/// ADR-0041 D5（Phase 51）でここに足したもの:
/// - (a) `smoke` のタスクは dispatch され、`done` まで行く（偽のアダプタ）。
/// - (b) 同時に置いた非 `smoke` の ready は最後まで `ready` のまま（ワーカーも起きない）。
/// - (c) それでも `daemon_instances` は空のまま。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn verify_mode_never_dispatches_and_never_touches_daemon_instances() {
    let env = Env::with_extra("[cos]\nenabled = true\n");
    let task_id = env.ready_task("verify");
    let smoke_id = env.smoke_task("smoke");
    let store = env.store();

    let exit = celeris::run(
        env.config(),
        RunOptions {
            until_idle: true,
            max_ticks: 300,
            mode: task_core::DaemonMode::Verify,
            release: Some("verify-release".into()),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("run: {e}"));
    assert!(matches!(exit, Exit::Idle | Exit::MaxTicks), "{exit:?}");

    // (b) 煙試験ではないタスクは 1 ミリも動かない。
    assert_eq!(
        store
            .get(task_id)
            .unwrap_or_else(|e| panic!("get: {e}"))
            .map(|t| t.status),
        Some(Status::Ready),
        "verify は `smoke` 以外の ready なタスクに触れない"
    );
    assert_eq!(
        worker_starts(&store, task_id),
        0,
        "verify は `smoke` 以外のワーカーを起こさない"
    );

    // (a) 煙試験は dispatch → ワーカー → レビュー → 終端まで通る。
    assert_eq!(
        store
            .get(smoke_id)
            .unwrap_or_else(|e| panic!("get: {e}"))
            .map(|t| t.status),
        Some(Status::Done),
        "verify は `smoke` のタスクを done まで流す（ADR-0041 D5）"
    );
    assert_eq!(
        worker_starts(&store, smoke_id),
        1,
        "煙試験のワーカーは 1 回だけ起きる"
    );
    let finished: Vec<String> = store
        .events_for(smoke_id)
        .unwrap_or_else(|e| panic!("events: {e}"))
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkerFinished {
                outcome,
                role: None,
                ..
            } => Some(outcome),
            _ => None,
        })
        .collect();
    assert_eq!(finished.len(), 1, "{finished:?}");
    assert!(finished[0].starts_with("done"), "{finished:?}");

    // (c) それでも `daemon_instances` には 1 行も書かない。
    assert!(
        store
            .instance_list()
            .unwrap_or_else(|e| panic!("instances: {e}"))
            .is_empty(),
        "verify は daemon_instances に行を書かない"
    );
    // CoS intake runs even when cos.enabled=false in normal operation. Verify
    // must omit that pipeline entirely, including its reconciliation cursors.
    let conn = rusqlite::Connection::open(&env.db).unwrap();
    for table in ["cos_inbox_items", "chat_runs"] {
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0, "verify must not write {table}");
    }
    let cursors: Vec<String> = conn
        .prepare("SELECT name FROM feed_cursor WHERE name LIKE 'cos_triage:%' OR name='root_done_summary'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(
        cursors.is_empty(),
        "verify must not reconcile CoS: {cursors:?}"
    );
    // マイグレーションは適用されている（`SCHEMA_VERSION` まで上がっている）。
    assert_eq!(
        store
            .schema_version()
            .unwrap_or_else(|e| panic!("schema: {e}")),
        task_core::SCHEMA_VERSION
    );
}

/// ADR-0041 D5 (d): 設定ファイルに `smoke` という名前の llm source・harness・役割・分野があっても、verify モードの
/// 組み込みが**上書きする**（本物のアダプタが煙試験に紛れ込まない）。
#[test]
fn the_builtin_smoke_role_and_genre_override_a_config_entry_of_the_same_id() {
    let env = Env::with_extra(
        r#"
[llm_sources.smoke]
kind = "claude_oauth"
models = ["opus"]

[harnesses.smoke]
kind = "claude_code"
api_formats = ["claude_oauth"]
source_kinds = ["claude_oauth"]

[route_defaults.smoke]
candidates = [{ source = "smoke", model = "opus" }]

[[roles]]
id = "smoke"
tier = "frontier"
max_turns = 99

[[genres]]
id = "smoke"
description = "設定ファイルの方の smoke"
default_role = "smoke"
roles = ["smoke"]
"#,
    );

    // 通常運転では設定ファイルのとおり（組み込みは足さない）。
    let plain = env.config();
    let role = plain
        .role_specs()
        .into_iter()
        .find(|r| r.id == "smoke")
        .unwrap_or_else(|| panic!("role"));
    assert_eq!(role.harness, None);
    assert_eq!(role.tier, Some(Tier::Frontier));
    assert_eq!(role.max_turns, Some(99));
    let genre = plain
        .genre_specs()
        .into_iter()
        .find(|g| g.id == "smoke")
        .unwrap_or_else(|| panic!("genre"));
    assert_eq!(genre.description, "設定ファイルの方の smoke");

    // verify モードでは組み込みが勝つ。
    let mut verify = env.config();
    verify.apply_verify_smoke();

    let roles: Vec<_> = verify
        .role_specs()
        .into_iter()
        .filter(|r| r.id == "smoke")
        .collect();
    assert_eq!(roles.len(), 1, "`smoke` の役割は 1 つだけ");
    assert_eq!(roles[0].harness.as_deref(), Some("smoke"));
    assert_eq!(roles[0].tier, Some(Tier::Standard));
    assert_eq!(roles[0].max_turns, Some(1));

    let genres: Vec<_> = verify
        .genre_specs()
        .into_iter()
        .filter(|g| g.id == "smoke")
        .collect();
    assert_eq!(genres.len(), 1, "`smoke` の分野は 1 つだけ");
    assert_eq!(genres[0].description, "検証の煙試験");
    assert_eq!(genres[0].default_role.as_deref(), Some("smoke"));
    assert_eq!(genres[0].roles, vec!["smoke".to_string()]);

    // 経路は偽の source・harness だけ（本物の LLM を呼ぶ宣言は上書きされる。ADR-0041 §3）。
    assert_eq!(verify.llm_sources["smoke"].kind, "fake");
    assert_eq!(verify.llm_sources["smoke"].models, vec!["fake".to_string()]);
    assert_eq!(verify.harness_declarations["smoke"].kind, "fake");
    let registry = verify
        .llm_route_registry()
        .unwrap_or_else(|e| panic!("registry: {e}"));
    assert_eq!(
        registry.route_defaults[&"smoke".into()],
        vec![task_core::llm_route::CandidateKey {
            source: "smoke".into(),
            model: "fake".into(),
        }]
    );
    // worker run も reviewer run も `smoke` の分野なら偽の harness を選ぶ。
    for role in [Some("smoke"), Some("reviewer"), None] {
        let request = task_core::llm_route::HarnessRequest {
            genre: Some("smoke".into()),
            role: role.map(str::to_string),
            ..Default::default()
        };
        assert_eq!(
            task_core::llm_route::select_harness(&request, &registry),
            Ok("smoke".into()),
            "{role:?}"
        );
    }
}

/// ADR-0041 D5 (e): 通常運転は `smoke` を組み込まない。`smoke` を選ぶ harness が**無い**設定では、
/// `genre = "smoke"` のタスクは normal モードでは行き先が無くて `ready` のまま残り、verify モードでは
/// 組み込みの source・harness で `done` まで行く。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn normal_mode_does_not_inject_the_smoke_builtins() {
    // 偽の source・harness も `smoke` を選ぶ規則も書かない設定（本番の `config.toml` と同じ形）。
    let env = Env::with_body(
        r#"

[llm_sources.main]
kind = "openai_compatible"
accounts = ["a1"]
models = ["m1"]

[harnesses.opencode]
kind = "acp"
api_formats = ["openai_compatible"]
source_kinds = ["openai_compatible"]

[route_defaults.opencode]
candidates = [{ source = "main", model = "m1" }]

[harness_selection]
execution_class_defaults = {}
rules = [{ genre = "coding", harness = "opencode", required_capabilities = [] }]
"#,
    );
    let plain = env.config();
    assert!(
        plain.role_specs().iter().all(|r| r.id != "smoke"),
        "normal は `smoke` の役割を足さない"
    );
    assert!(
        plain.genre_specs().iter().all(|g| g.id != "smoke"),
        "normal は `smoke` の分野を足さない"
    );
    assert!(
        !plain.llm_sources.contains_key("smoke")
            && !plain.harness_declarations.contains_key("smoke"),
        "normal は `smoke` の source・harness を足さない"
    );

    let smoke_id = env.smoke_task("smoke");
    let store = env.store();

    let exit = celeris::run(
        env.config(),
        RunOptions {
            until_idle: false,
            max_ticks: 20,
            mode: task_core::DaemonMode::Normal,
            release: Some("normal-release".into()),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("run: {e}"));
    assert_eq!(exit, Exit::MaxTicks);
    assert_eq!(
        store
            .get(smoke_id)
            .unwrap_or_else(|e| panic!("get: {e}"))
            .map(|t| t.status),
        Some(Status::Ready),
        "normal モードには `smoke` を選ぶ harness が無いので `smoke` は行き先が無い"
    );
    assert_eq!(worker_starts(&store, smoke_id), 0);

    // 同じ設定・同じ DB を verify モードで起こすと、組み込みのプロバイダで動く。
    let exit = celeris::run(
        env.config(),
        RunOptions {
            until_idle: true,
            max_ticks: 300,
            mode: task_core::DaemonMode::Verify,
            release: Some("verify-release".into()),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("run: {e}"));
    assert!(matches!(exit, Exit::Idle | Exit::MaxTicks), "{exit:?}");
    assert_eq!(
        store
            .get(smoke_id)
            .unwrap_or_else(|e| panic!("get: {e}"))
            .map(|t| t.status),
        Some(Status::Done),
        "verify は組み込みの `smoke` の source・harness（偽のアダプタ）で煙試験を流す"
    );
    assert!(
        store
            .instance_list()
            .unwrap_or_else(|e| panic!("instances: {e}"))
            .is_empty(),
        "verify は daemon_instances に行を書かない"
    );
}

/// (e) ADR-0040 D4 付記 2026-10-05: heartbeat が止まっても、プロセスが生きている `active` は手放すまで
/// 置き換えない（standby のまま、引き継ぎを要求し続ける）。プロセスが消えた（SIGKILL して reap した）
/// とき初めて `standby` が `active` になり、死んだ行は消える。生死は子プロセス（`sleep`）で作る。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stale_heartbeat_does_not_replace_a_live_active_until_its_process_is_gone() {
    let env = Env::with_lease_grace(SEEDED_LEASE_GRACE_SECS);
    let store = env.store();
    // 「heartbeat が止まった active」を手で置く。pid は生きている子プロセス（`sleep`）。
    let mut ghost_process = std::process::Command::new("sleep")
        .arg("600")
        .spawn()
        .unwrap_or_else(|e| panic!("spawn sleep: {e}"));
    let long_ago = OffsetDateTime::now_utc() - time::Duration::hours(1);
    store
        .instance_register(&task_core::DaemonInstance {
            instance_id: "ghost".into(),
            release: "ghost-release".into(),
            pid: ghost_process.id(),
            role: InstanceRole::Active,
            started_at: long_ago,
            heartbeat_at: long_ago,
            handoff_requested_at: None,
            drained_at: None,
        })
        .unwrap_or_else(|e| panic!("register: {e}"));

    let new = tokio::spawn(celeris::run(env.config(), options("fresh", 4000, false)));
    // heartbeat は古いが、プロセスは生きている。新は standby のまま。
    assert!(
        wait_until(Duration::from_secs(SEEDED_LEASE_GRACE_SECS), || role_of(
            &store, "fresh"
        ) == Some(
            InstanceRole::Standby
        ))
        .await,
        "新しいインスタンスが standby にならない"
    );
    // `Supervisor::start` は standby の行を書いてから、別の文で active に引き継ぎを要求する（行が先）。
    // standby を見た直後はまだ要求が無いことがあるので、要求も出来事として待つ。
    assert!(
        wait_until(Duration::from_secs(SEEDED_LEASE_GRACE_SECS), || {
            store
                .instance_list()
                .unwrap_or_else(|e| panic!("instances: {e}"))
                .iter()
                .find(|i| i.instance_id == "ghost")
                .and_then(|i| i.handoff_requested_at)
                .is_some()
        })
        .await,
        "standby は生きている active に引き継ぎを要求する"
    );
    assert_eq!(
        role_of(&store, "fresh"),
        Some(InstanceRole::Standby),
        "生きている旧が手放すまで active にならない（二重 active の防止）"
    );
    // プロセスを SIGKILL して reap する（/proc から消えるまで待つ）。次の tick で standby が active になる。
    ghost_process
        .kill()
        .unwrap_or_else(|e| panic!("kill sleep: {e}"));
    ghost_process
        .wait()
        .unwrap_or_else(|e| panic!("reap sleep: {e}"));
    assert!(
        wait_until(
            Duration::from_secs(SEEDED_LEASE_GRACE_SECS + 60),
            || role_of(&store, "fresh") == Some(InstanceRole::Active)
        )
        .await,
        "プロセスが消えた active を引き継げない"
    );
    // active への切替（tick の手順 1・2）と死んだ行の削除（手順 3）は別の文なので、切替を見た直後は
    // まだ行が残っていることがある。削除も出来事として待つ。
    assert!(
        wait_until(Duration::from_secs(10), || {
            store
                .instance_list()
                .unwrap_or_else(|e| panic!("instances: {e}"))
                .iter()
                .all(|i| i.instance_id != "ghost")
        })
        .await,
        "死んだ行は消える"
    );
    new.abort();
}

/// (d) 同じ `release` の二重起動は exit 3（バイナリで確かめる）。違う `release` なら standby として上がる。
#[test]
fn starting_the_same_release_twice_exits_three() {
    // 種の `active` 行は heartbeat を打たないので、バイナリの起動が終わるまで新しいままにする。
    let env = Env::with_lease_grace(SEEDED_LEASE_GRACE_SECS);
    let store = env.store();
    let now = OffsetDateTime::now_utc();
    store
        .instance_register(&task_core::DaemonInstance {
            instance_id: "already".into(),
            release: "sha12sha12ab".into(),
            pid: std::process::id(),
            role: InstanceRole::Active,
            started_at: now,
            heartbeat_at: now,
            handoff_requested_at: None,
            drained_at: None,
        })
        .unwrap_or_else(|e| panic!("register: {e}"));

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_celeris"))
        .args([
            "--config",
            env.config_path.to_str().unwrap_or_default(),
            "--release",
            "sha12sha12ab",
            "--max-ticks",
            "1",
            "--log-format",
            "text",
        ])
        .output()
        .unwrap_or_else(|e| panic!("spawn: {e}"));
    assert_eq!(
        out.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        store
            .instance_list()
            .unwrap_or_else(|e| panic!("instances: {e}"))
            .len(),
        1,
        "二重起動は行を増やさない"
    );
}

/// ADR-0040 D3: CLI の上書き（`--db` / `--listen` / `--workspace-root` / `--token-file`）は設定の後に効き、
/// 相対パスは設定ファイルのディレクトリ基準で解決される。
#[test]
fn the_cli_overrides_replace_the_config_values() {
    let env = Env::new();
    let mut config = env.config();
    assert_eq!(config.db.path, env.root.join("celeris.sqlite3"));
    assert_eq!(config.api.listen, None);
    std::fs::write(env.root.join("api.token"), "s3cret").unwrap_or_else(|e| panic!("token: {e}"));
    config.apply_overrides(&celeris::Overrides {
        db: Some(PathBuf::from("staging.sqlite3")),
        listen: Some("127.0.0.1:7711".parse().unwrap_or_else(|e| panic!("{e}"))),
        workspace_root: Some(PathBuf::from("staging-ws")),
        token_file: Some(PathBuf::from("api.token")),
    });
    assert_eq!(config.db.path, env.root.join("staging.sqlite3"));
    // `workspace_root` は設定ファイルの値のまま、CLI の root は resolver が優先する。
    assert_eq!(config.workspace_root_cli, Some(env.root.join("staging-ws")));
    assert_eq!(
        config.workspace_roots().unpinned_root(),
        env.root.join("staging-ws")
    );
    assert_eq!(
        config.api.listen.map(|a| a.to_string()).as_deref(),
        Some("127.0.0.1:7711")
    );
    assert_eq!(config.api.tokens.len(), 1);
    assert_eq!(
        config.api.tokens[0].principal,
        celeris::config::VERIFY_PRINCIPAL
    );
    assert_eq!(config.api.tokens[0].token_file, env.root.join("api.token"));
    assert_eq!(
        config
            .api
            .client_token()
            .unwrap_or_else(|e| panic!("{e}"))
            .as_deref(),
        Some("s3cret")
    );
    // 絶対パスはそのまま。
    let elsewhere = Path::new("/tmp/celeris-absolute.sqlite3");
    config.apply_overrides(&celeris::Overrides {
        db: Some(elsewhere.to_path_buf()),
        ..Default::default()
    });
    assert_eq!(config.db.path, elsewhere);
    // 既定は `[handoff] drain_timeout_secs = 3600`（この設定では 60 に上書きしてある）。
    assert_eq!(config.drain_timeout(), Duration::from_secs(60));
    assert_eq!(
        celeris::config::HandoffConfig::default().drain_timeout_secs,
        3600
    );
}

/// (g) `SO_REUSEPORT`: 同じポートに 2 つの listener が bind できる（新旧が並ぶ間、カーネルが振り分ける）。
#[tokio::test]
async fn two_listeners_bind_the_same_port_with_so_reuseport() {
    let first = celeris::bind_reuseport("127.0.0.1:0".parse().unwrap_or_else(|e| panic!("{e}")))
        .unwrap_or_else(|e| panic!("first bind: {e}"));
    let addr = first.local_addr().unwrap_or_else(|e| panic!("addr: {e}"));
    let second =
        celeris::bind_reuseport(addr).unwrap_or_else(|e| panic!("second bind on {addr}: {e}"));
    assert_eq!(
        second.local_addr().unwrap_or_else(|e| panic!("addr: {e}")),
        addr
    );
    // 従来の bind は同じポートを取れない（`SO_REUSEPORT` があってこそ並べる）。
    assert!(
        tokio::net::TcpListener::bind(addr).await.is_err(),
        "REUSEPORT 無しの bind は既に使われているポートを取れない"
    );
}

#[cfg(unix)]
#[path = "support/tick_git_stall.rs"]
mod tick_git_stall;
