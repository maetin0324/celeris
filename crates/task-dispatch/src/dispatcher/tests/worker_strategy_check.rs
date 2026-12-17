//! ADR 2026-12-07-goal-loop-real-llm-loop 付記 pivot-fix8 D1: local の host の worker の run（task の run と WU の run）は
//! daemon の exe の dir を PATH の先頭に受け取り、run の中の `celerisctl strategy check` は継いだ PATH に別の build の
//! celerisctl があっても daemon と同じ build の celerisctl に解決する。Remote・コンテナの run には PATH を足さない
//! （daemon の exe の dir はその host・file system に無い）。
//!
//! 既存の試験で検出できない理由: PATH を見る試験は CoS の run の env だけ（`cos_chat/launch/tests.rs` の
//! `cos_chat_run_launch_sets_api_url_env_and_path` は `cos_run_env` を直に呼ぶ）で、worker の run の env を見る試験
//! （`run_tmpdir.rs`・`build_cache.rs`）は `TMPDIR`・`CARGO_TARGET_DIR` の key しか見ない。worker の run の env に PATH が
//! 無くてもすべて通るので、C11 new の 8 回目の (a)（書き手の `celerisctl strategy check` が継いだ PATH の本番 release の
//! celerisctl に当たり `unrecognized subcommand`、exit 2）を検出できなかった。

use super::*;

/// probe の run が見たもの: WU の key（task の run は `None`）、adapter に重なった env、その env で流した shell の結果。
#[derive(Debug, Clone)]
struct Seen {
    work_unit: Option<String>,
    env: Vec<(String, String)>,
    shell: Option<std::process::Output>,
}

/// `configure` で env を受け、`shell` があれば harness の tool と同じく process の env に run の env を重ねて `sh -c` で流す。
#[derive(Clone)]
struct PathProbeAdapter {
    env: Vec<(String, String)>,
    shell: Option<String>,
    seen: Arc<StdMutex<Vec<Seen>>>,
}

#[async_trait]
impl WorkerAdapter for PathProbeAdapter {
    fn id(&self) -> &str {
        "instant"
    }
    fn configure(&self, settings: &task_worker::AdapterSettings) -> task_worker::Configured {
        settings.configured(&[task_worker::AdapterSetting::Env], || {
            let mut next = self.clone();
            settings.apply_env(&mut next.env);
            Arc::new(next)
        })
    }
    async fn run(
        &self,
        req: RunRequest,
        _run_id: &str,
        _limits: RunLimits,
        _sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        let shell = self.shell.as_ref().map(|cmd| {
            std::process::Command::new("sh")
                .arg("-c")
                .arg(cmd)
                .current_dir(&req.workspace)
                .envs(self.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                .output()
                .unwrap()
        });
        self.seen.lock().unwrap().push(Seen {
            work_unit: req.context.work_unit.as_ref().map(|w| w.key.clone()),
            env: self.env.clone(),
            shell,
        });
        Ok(RunOutcome {
            terminal: Terminal::Done {
                summary: "ok".into(),
                evidence: vec![],
                usage: None,
            },
            exit_code: Some(0),
        })
    }
}

fn probe(shell: Option<&str>) -> (Arc<PathProbeAdapter>, Arc<StdMutex<Vec<Seen>>>) {
    probe_with_env(shell, Vec::new())
}

/// `env` は adapter 自身の env（`[harness.<id>] env` の代わり）。run の設定はその後に重なる。
fn probe_with_env(
    shell: Option<&str>,
    env: Vec<(String, String)>,
) -> (Arc<PathProbeAdapter>, Arc<StdMutex<Vec<Seen>>>) {
    let seen = Arc::new(StdMutex::new(Vec::new()));
    let adapter = Arc::new(PathProbeAdapter {
        env,
        shell: shell.map(str::to_string),
        seen: seen.clone(),
    });
    (adapter, seen)
}

fn daemon_exe_dir() -> PathBuf {
    std::env::current_exe()
        .expect("exe")
        .parent()
        .expect("exe dir")
        .to_path_buf()
}

/// run の env の PATH（後の値が勝つので最後のもの）の要素。
fn path_entries(env: &[(String, String)]) -> Option<Vec<PathBuf>> {
    env.iter()
        .rev()
        .find(|(k, _)| k == "PATH")
        .map(|(_, v)| std::env::split_paths(v).collect())
}

/// PATH の先頭が daemon の exe の dir で、1 回だけ現れ、継いだ PATH の要素は後ろに残る。
fn assert_daemon_exe_dir_first(seen: &Seen) {
    let exe_dir = daemon_exe_dir();
    let entries =
        path_entries(&seen.env).unwrap_or_else(|| panic!("the run env has no PATH: {seen:?}"));
    assert_eq!(entries.first(), Some(&exe_dir), "{seen:?}");
    assert_eq!(
        entries.iter().filter(|p| **p == exe_dir).count(),
        1,
        "{seen:?}"
    );
    if let Some(inherited) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&inherited).filter(|p| *p != exe_dir) {
            assert!(entries.contains(&dir), "{dir:?} dropped: {seen:?}");
        }
    }
}

/// `dir` の dir workspace の task を 1 本 dispatcher で走らせ（local の host の task の run）、done まで tick する。
async fn run_task_run(dir: &Path, shell: Option<&str>) -> Vec<Seen> {
    run_task_run_with(dir, probe(shell)).await
}

async fn run_task_run_with(
    dir: &Path,
    (adapter, seen): (Arc<PathProbeAdapter>, Arc<StdMutex<Vec<Seen>>>),
) -> Vec<Seen> {
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = new_task(
        dir,
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        0,
    );
    store.insert(&task).unwrap();
    let mut d = dispatcher(store.clone(), adapter, 1);
    run_until_task_terminal(&mut d, &store, task.id).await;
    let runs = seen.lock().unwrap().clone();
    assert_eq!(runs.len(), 1, "{runs:?}");
    runs
}

/// (1) local の host の task の run の env の PATH の先頭が daemon の exe の dir。
#[tokio::test]
async fn worker_strategy_check_task_run_path_starts_with_daemon_exe_dir() {
    let dir = tempfile::tempdir().unwrap();
    let runs = run_task_run(dir.path(), None).await;
    assert_eq!(runs[0].work_unit, None, "{runs:?}");
    assert_daemon_exe_dir_first(&runs[0]);
}

/// (1) adapter 自身の env が `PATH` を持つ（harness の env が道具の dir を足す）とき、run の `PATH` はその `PATH` の先頭に
/// daemon の exe の dir を置いたもので、adapter の道具の dir を落とさない。run の設定の `PATH` を daemon の process の
/// `PATH` から組んで重ねると adapter の `PATH` を上書きする（`celeris` の `cap_probe_real_daemon` の
/// `probe_runs_under_each_real_harness_adapter_env` が実 daemon で検出した回帰。この試験は同じ不変条件を dispatcher の
/// run で確かめる）。
#[tokio::test]
async fn worker_strategy_check_task_run_keeps_the_adapter_env_path() {
    let dir = tempfile::tempdir().unwrap();
    let tools = dir.path().join("adapter-tools");
    let adapter_path = format!("{}:/usr/bin:/bin", tools.display());
    let runs = run_task_run_with(
        dir.path(),
        probe_with_env(None, vec![("PATH".into(), adapter_path)]),
    )
    .await;
    let entries = path_entries(&runs[0].env).expect("the run env has a PATH");
    assert_eq!(
        entries,
        [
            daemon_exe_dir(),
            tools,
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin")
        ],
        "{runs:?}"
    );
}

/// (1) local の host の WU の run（v2 の計画の WU、自分の worktree）の env の PATH の先頭が daemon の exe の dir。
#[tokio::test]
async fn worker_strategy_check_work_unit_run_path_starts_with_daemon_exe_dir() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = parallel_task(repo.path(), "true");
    store.insert(&task).unwrap();
    adopt_v2_plan(&store, task.id, &["build"], vec![v2_wu("a", "build", &[])]);
    let (adapter, seen) = probe(None);
    let mut d = parallel_dispatcher(store.clone(), adapter, root.path(), 2, 2, 2);
    let s = store.clone();
    let id = task.id;
    assert!(
        run_until_state(&mut d, || s
            .get(id)
            .ok()
            .flatten()
            .is_some_and(|t| t.status == Status::Done))
        .await,
        "{:?}",
        events_of(&store, task.id)
    );
    let runs = seen.lock().unwrap().clone();
    let unit_runs: Vec<&Seen> = runs
        .iter()
        .filter(|s| s.work_unit.as_deref() == Some("a"))
        .collect();
    assert!(!unit_runs.is_empty(), "no WU run: {runs:?}");
    for run in unit_runs {
        assert_daemon_exe_dir_first(run);
    }
}

/// 外の試験が内の試験の process に渡す dir（`release/` に daemon〈試験の binary の hard link〉と同じ build の
/// celerisctl、`stale/` に strategy を知らない celerisctl）。
const INNER_ENV: &str = "CELERIS_WORKER_STRATEGY_CHECK_INNER";

fn write_script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// (2) 継いだ PATH の先頭に strategy の sub-command を持たない偽の celerisctl（本番 release の celerisctl の代わり）を
/// 置いても、worker の run の env で流す `celerisctl strategy check` は daemon の exe の dir の celerisctl に解決する。
/// daemon の exe の dir に celerisctl を置くため、試験の binary を同じ file system の `release/celeris` に hard link し、
/// その process（PATH は `stale/` が先頭）で内の試験 `worker_strategy_check_inner_run_in_release_dir` を流す。
#[test]
fn worker_strategy_check_resolves_daemon_build_celerisctl_over_inherited_one() {
    let exe = std::env::current_exe().unwrap();
    let base = tempfile::Builder::new()
        .prefix(".worker-strategy-check-")
        .tempdir_in(exe.parent().expect("exe dir"))
        .unwrap();
    let release = base.path().join("release");
    let stale = base.path().join("stale");
    std::fs::create_dir_all(&release).unwrap();
    std::fs::create_dir_all(&stale).unwrap();
    let daemon = release.join("celeris");
    std::fs::hard_link(&exe, &daemon).unwrap();
    write_script(
        &release.join("celerisctl"),
        "#!/bin/sh\nif [ \"$1 $2\" = \"strategy check\" ]; then echo \"daemon-build strategy check $3\"; exit 0; fi\nexit 64\n",
    );
    write_script(
        &stale.join("celerisctl"),
        "#!/bin/sh\necho \"error: unrecognized subcommand '$1'\" >&2\nexit 2\n",
    );
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(
        std::iter::once(stale.clone()).chain(std::env::split_paths(&inherited)),
    )
    .unwrap();
    let out = std::process::Command::new(&daemon)
        .args([
            "--exact",
            "dispatcher::tests::worker_strategy_check::worker_strategy_check_inner_run_in_release_dir",
            "--nocapture",
        ])
        .env(INNER_ENV, base.path())
        .env("PATH", &path)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// (2) の内の試験。`INNER_ENV` が無い（通常の試験の run）ときは何もしない。
#[tokio::test]
async fn worker_strategy_check_inner_run_in_release_dir() {
    let Some(base) = std::env::var_os(INNER_ENV).map(PathBuf::from) else {
        return;
    };
    let release = base.join("release");
    assert_eq!(daemon_exe_dir(), release, "not the hard-linked daemon");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("v1.json"), "{}").unwrap();
    let runs = run_task_run(
        dir.path(),
        Some("command -v celerisctl && celerisctl strategy check v1.json"),
    )
    .await;
    let shell = runs[0].shell.as_ref().expect("the probe ran the shell");
    let stdout = String::from_utf8_lossy(&shell.stdout);
    let stderr = String::from_utf8_lossy(&shell.stderr);
    assert!(
        shell.status.success(),
        "exit {:?}\nstdout: {stdout}\nstderr: {stderr}\nenv: {:?}",
        shell.status.code(),
        runs[0].env
    );
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.first().map(Path::new),
        Some(release.join("celerisctl").as_path()),
        "{stdout}"
    );
    assert_eq!(
        lines.get(1).copied(),
        Some("daemon-build strategy check v1.json"),
        "{stdout}"
    );
}

/// `run_worker` を直に呼ぶ（Remote・コンテナの判定は `run_worker` の中にある）。
async fn run_worker_directly(
    store: Arc<SqliteStore>,
    adapter: Arc<dyn WorkerAdapter>,
    task_id: TaskId,
    dir: PathBuf,
    remote: Option<SshSettings>,
    container: ContainerDecision,
) {
    let outcome = run_worker(
        store,
        adapter,
        Vec::new(),
        task_id,
        Tier::Standard,
        dir,
        "run1",
        RunLimits {
            wall_clock: Duration::from_secs(30),
            idle_timeout: Duration::from_secs(5),
            kill_grace: Duration::from_millis(100),
        },
        LeaseRenewal {
            ttl: Duration::from_secs(60),
            every: Duration::from_secs(30),
        },
        remote,
        None,
        RunExtras::default(),
        Vec::new(),
        Vec::new(),
        DelegationLimits::default(),
        None,
        None,
        container,
        CargoTargetPlan::None,
    )
    .await;
    assert!(outcome.is_ok(), "{:?}", outcome.err());
}

/// (3) Remote の run の env には PATH を足さない（daemon の exe の dir はクラスタに無い）。
#[tokio::test]
async fn worker_strategy_check_remote_run_gets_no_path() {
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let stub = write_stub_ssh(tmp.path(), 0);
    let task = remote_task(tmp.path(), Some(WorkspaceMode::Shared), Vec::new());
    store.insert(&task).unwrap();
    let mut settings = SshSettings::new("pegasus", "pegasus", PathBuf::from("/work/proj"));
    settings.sync = SyncMode::None;
    settings.task_id = task.id.to_string();
    settings.ssh_command = vec![stub.to_string_lossy().into_owned()];
    let (adapter, seen) = probe(None);
    run_worker_directly(
        store,
        adapter,
        task.id,
        tmp.path().join("mirror"),
        Some(settings),
        ContainerDecision::Host,
    )
    .await;
    let runs = seen.lock().unwrap().clone();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(path_entries(&runs[0].env), None, "{runs:?}");
}

/// (3) コンテナの run の env には PATH を足さない（daemon の exe の dir はコンテナの file system に無い）。
#[tokio::test]
async fn worker_strategy_check_container_run_gets_no_path() {
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let task = new_task(
        tmp.path(),
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        0,
    );
    store.insert(&task).unwrap();
    let plan = task_worker::ContainerPlan {
        runtime: task_worker::Runtime::Docker,
        program: "/nonexistent/docker".into(),
        image: String::new(),
        task_dir: tmp.path().to_path_buf(),
        dir_repos: Vec::new(),
        creds: Vec::new(),
        extra_mounts: Vec::new(),
        knowledge_root: None,
        env: Vec::new(),
        task_id: task.id.to_string(),
        uid: 0,
        gid: 0,
    };
    let container = ContainerDecision::Container(Box::new(ContainerRun {
        plan,
        image: task_worker::ImageSource::Named("celeris-test:latest".into()),
        image_default: String::new(),
        build_root: tmp.path().join("build"),
        build_timeout: Duration::from_secs(1),
        repo: "r".into(),
    }));
    let (adapter, seen) = probe(None);
    run_worker_directly(
        store,
        adapter,
        task.id,
        tmp.path().to_path_buf(),
        None,
        container,
    )
    .await;
    let runs = seen.lock().unwrap().clone();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(path_entries(&runs[0].env), None, "{runs:?}");
}
