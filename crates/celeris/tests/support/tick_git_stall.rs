//! Real daemon regressions for ADR 2026-12-13-tick-git-nfs-stall D7.
//! Only child processes receive the shim PATH. No production seam is needed.
use super::*;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Command, Stdio};
use task_core::{Project, ProjectId, ProjectRepo, ProjectStatus, RepoId, RepoKind};

const OBSERVE: Duration = Duration::from_secs(3);
/// 偽の git に届くまでの待ちの上限。daemon の起動の出来事（[`DaemonState::Ticking`]）を見た時から数える
/// （起動そのものの待ちは [`STATE_WAIT`]。[`await_fake_git`]）。
const FAKE_GIT_WAIT: Duration = Duration::from_secs(15);

/// 起こした daemon の起動の様子（[`Daemon::state`]）。
#[derive(Debug, Clone, PartialEq)]
enum DaemonState {
    /// instance の行が無いか、heartbeat が登録の時刻（`started_at`）のまま。起動の処理（dispatcher・API・
    /// script layer の用意）は登録の後・tick の loop の前にある。
    Starting,
    /// 行の heartbeat が `started_at` より進んだ。tick の loop の最初の `supervise_role` が打つので、
    /// 偽の git を読む tick の処理（dispatch・delivery の pass）はこの後に始まる。
    Ticking,
    /// tick の loop に入る前に process が終わった（config の誤りなど）。
    Exited(std::process::ExitStatus),
}

/// [`await_fake_git`] が落ちた所。「daemon が起動しなかった」と「起動したが偽の git に届かなかった」を分ける。
#[derive(Debug, PartialEq)]
enum NotReached {
    DaemonNotStarted(DaemonState),
    FakeGitNotReached { started_after: Duration },
}

impl std::fmt::Display for NotReached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DaemonNotStarted(DaemonState::Exited(status)) => {
                write!(
                    f,
                    "daemon did not start: it exited before its first tick ({status})"
                )
            }
            Self::DaemonNotStarted(_) => write!(
                f,
                "daemon did not start: its instance row got no tick heartbeat within {STATE_WAIT:?} of spawning"
            ),
            Self::FakeGitNotReached { started_after } => write!(
                f,
                "daemon started (first tick {started_after:?} after spawning), but the fake git did not reach \
                 the requested subcommand within {FAKE_GIT_WAIT:?} of that tick"
            ),
        }
    }
}

/// daemon の起動の出来事を待ってから（上限 [`STATE_WAIT`]）、偽の git に届くのを待つ（上限 [`FAKE_GIT_WAIT`]、
/// 起動を見た時から数える）。host の負荷で起動が遅れても、偽の git の待ちを使い切らない。
async fn await_fake_git(
    mut daemon: impl FnMut() -> DaemonState,
    entered: impl FnMut() -> bool,
) -> Result<(), NotReached> {
    let spawned = tokio::time::Instant::now();
    let mut state = DaemonState::Starting;
    wait_until(STATE_WAIT, || {
        state = daemon();
        state != DaemonState::Starting
    })
    .await;
    if state != DaemonState::Ticking {
        return Err(NotReached::DaemonNotStarted(state));
    }
    let started_after = spawned.elapsed();
    match wait_until(FAKE_GIT_WAIT, entered).await {
        true => Ok(()),
        false => Err(NotReached::FakeGitNotReached { started_after }),
    }
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().into()
}

fn repository(env: &Env, name: &str) -> (ProjectRepo, String, String) {
    let path = env.root.join(name);
    fs::create_dir(&path).unwrap();
    git(&path, &["init", "-b", "main"]);
    git(&path, &["config", "user.email", "test@example.invalid"]);
    git(&path, &["config", "user.name", "stall test"]);
    git(&path, &["commit", "--allow-empty", "-m", "base"]);
    let base = git(&path, &["rev-parse", "HEAD"]);
    git(&path, &["checkout", "-b", "feature"]);
    git(&path, &["commit", "--allow-empty", "-m", "feature"]);
    let head = git(&path, &["rev-parse", "HEAD"]);
    git(&path, &["checkout", "main"]);
    let now = OffsetDateTime::now_utc();
    let project = Project {
        id: ProjectId::new(),
        title: name.into(),
        request: "stall regression".into(),
        slug: None,
        status: ProjectStatus::Active,
        workspace: None,
        archived_at: None,
        paused_from: None,
        created_at: now,
        updated_at: now,
        auto_advance: false,
    };
    let store = env.store();
    store.project_create(&project).unwrap();
    let repo = ProjectRepo {
        id: RepoId::new(),
        project_id: project.id,
        name: name.into(),
        kind: RepoKind::Git,
        location: WorkspaceSpec::local(path),
        default_branch: Some("main".into()),
        sync: None,
        run: Default::default(),
        is_primary: true,
        auto_integrate: true,
        created_at: now,
    };
    store.repo_create(&repo).unwrap();
    (repo, base, head)
}

fn repo_task(env: &Env, repo: &ProjectRepo, name: &str, done: bool) -> TaskId {
    let mut task = env.task_spec_with(name, None, None);
    task.status = if done { Status::Done } else { Status::Ready };
    task.project_id = Some(repo.project_id);
    task.repos = vec![task_core::repos::RepoRef::of(repo)];
    env.store().insert(&task).unwrap();
    task.id
}

struct Daemon {
    child: Child,
    release: String,
    git_gate: File,
    worker_gate: File,
}
impl Daemon {
    /// 起動の出来事（[`DaemonState`]）。process の終わりを先に見る（終わった daemon を待ち続けない）。
    fn state(&mut self, store: &SqliteStore) -> DaemonState {
        if let Some(status) = self.child.try_wait().unwrap() {
            return DaemonState::Exited(status);
        }
        let ticking = store
            .instance_list()
            .unwrap()
            .iter()
            .any(|i| i.release == self.release && i.heartbeat_at > i.started_at);
        match ticking {
            true => DaemonState::Ticking,
            false => DaemonState::Starting,
        }
    }
}
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = writeln!(self.git_gate, "open");
        let _ = self.worker_gate.write_all(b"open\nopen\nopen\nopen\n");
        // Give the real daemon its normal shutdown path to reap its workers.
        // A child already reaped by `state` is not signalled (its PID may be reused).
        if matches!(self.child.try_wait(), Ok(None)) {
            // SAFETY: `try_wait` found the child running, so the PID is still the one owned by this guard.
            unsafe {
                libc::kill(self.child.id() as i32, libc::SIGTERM);
            }
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while matches!(self.child.try_wait(), Ok(None)) {
            if std::time::Instant::now() >= deadline {
                let _ = self.child.kill();
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = self.child.wait();
    }
}

struct Gate {
    pipe: File,
    worker_pipe: File,
    dir: PathBuf,
}
impl Gate {
    fn new(env: &Env, repo: &Path, subcommand: &str) -> Self {
        let dir = env.root.join("shim");
        fs::create_dir(&dir).unwrap();
        let fifo = dir.join("gate");
        assert!(
            Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        // O_RDWR keeps open/release nonblocking even if setup or an assertion fails.
        let pipe = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&fifo)
            .unwrap();
        let worker_fifo = dir.join("worker-gate");
        assert!(
            Command::new("mkfifo")
                .arg(&worker_fifo)
                .status()
                .unwrap()
                .success()
        );
        let worker_pipe = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&worker_fifo)
            .unwrap();
        let config = fs::read_to_string(&env.config_path).unwrap();
        fs::write(
            &env.config_path,
            config.replace(
                "sleep 2",
                &format!("read -r token < {}", worker_fifo.display()),
            ),
        )
        .unwrap();
        let real = Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap();
        let real = String::from_utf8(real.stdout).unwrap();
        let script = format!(
            r#"#!/bin/sh
if [ "$1" = -C ] && [ "$2" = '{repo}' ]; then
    case " $* " in
      *" {subcommand} "*)
        case "$*" in *refs/heads/main*|*--is-ancestor*)
        if mkdir '{dir}/claimed' 2>/dev/null; then
            printf '%s\n' "$*" > '{dir}/entered'
            read -r token < '{dir}/gate'
            '{real}' "$@"
            code=$?
            : > '{dir}/finished'
            exit "$code"
        fi ;;
        esac ;;
    esac
fi
exec '{real}' "$@"
"#,
            repo = repo.display(),
            dir = dir.display(),
            real = real.trim()
        );
        fs::write(dir.join("git"), script).unwrap();
        fs::set_permissions(dir.join("git"), fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            pipe,
            worker_pipe,
            dir,
        }
    }
    fn spawn(&self, env: &Env, release: &str) -> Daemon {
        let log = File::create(env.root.join(format!("{release}.log"))).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_celeris"))
            .args([
                "--config",
                env.config_path.to_str().unwrap(),
                "--release",
                release,
            ])
            .env(
                "PATH",
                format!("{}:{}", self.dir.display(), std::env::var("PATH").unwrap()),
            )
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap();
        Daemon {
            child,
            release: release.into(),
            git_gate: self.pipe.try_clone().unwrap(),
            worker_gate: self.worker_pipe.try_clone().unwrap(),
        }
    }
    fn release(&mut self) {
        writeln!(self.pipe, "open").unwrap();
    }
}
impl Gate {
    fn release_workers(&mut self) {
        let _ = self.worker_pipe.write_all(b"open\nopen\nopen\nopen\n");
    }
}
impl Drop for Gate {
    fn drop(&mut self) {
        let _ = writeln!(self.pipe, "open");
        self.release_workers();
    }
}

async fn stalled_git(subcommand: &str, delivery: bool) {
    // host の disk を見ない設定（[dispatch] min_free_disk_pct = 0.0、[maintenance] disk_watch = []）は
    // instance_handoff.rs の Env::with_body_and_grace の土台が入れる。ここで同じ表を書くと TOML の
    // duplicate key で daemon が起動しないので、extra には [selfdeploy] だけを書く。
    let env = Env::with_extra(
        r#"
[selfdeploy]
repo = "not-self"
releases_dir = "releases"
push = false
"#,
    );
    let (repo, base, head) = repository(&env, "blocked");
    let (other, _, _) = repository(&env, "other");
    fs::create_dir(env.root.join("current")).unwrap();
    fs::write(
        env.root.join("current/manifest.json"),
        serde_json::json!({"sha": head}).to_string(),
    )
    .unwrap();
    let store = env.store();
    if delivery {
        let id = repo_task(&env, &repo, "delivery", true);
        let d: task_core::Delivery = serde_json::from_value(serde_json::json!({
            "task_id": id, "project_id": repo.project_id, "repo_id": repo.id, "repo": "blocked",
            "branch": "feature", "base": base, "head": head, "default_branch": "main",
            "department": "engineering", "review_run": "review", "worker_run": "worker",
            "criterion_idx": 0, "decision": true, "state": "merge_queued", "detail": "",
            "release": null, "prepare_pid": null, "notification": null
        }))
        .unwrap();
        assert!(store.delivery_save(None, &d).unwrap());
    } else {
        repo_task(&env, &repo, "blocked-task", false);
    }
    let path = match &repo.location {
        WorkspaceSpec::Local { path, .. } => path,
        _ => unreachable!(),
    };
    let mut gate = Gate::new(&env, path, subcommand);
    let mut old = gate.spawn(&env, "old");
    // Startup waits for the daemon's first tick, then for the entry event; observation while blocked
    // totals at most 9s, strictly below delivery's 20s git read timeout.
    if let Err(not_reached) =
        await_fake_git(|| old.state(&store), || gate.dir.join("entered").exists()).await
    {
        panic!(
            "{not_reached} (git {subcommand}, delivery={delivery}); inspect {}",
            fs::read_to_string(env.root.join("old.log")).unwrap()
        );
    }
    let initial = store
        .instance_list()
        .unwrap()
        .into_iter()
        .find(|i| i.release == "old")
        .unwrap();
    let other_task = repo_task(&env, &other, "other-task", false);
    let dispatched = wait_until(OBSERVE, || worker_starts(&store, other_task) > 0).await;
    let heartbeat = wait_until(OBSERVE, || {
        store
            .instance_list()
            .unwrap()
            .iter()
            .any(|i| i.release == "old" && i.heartbeat_at > initial.heartbeat_at)
    })
    .await;
    let new = gate.spawn(&env, "new");
    let mut saw_draining = false;
    let mut requested = false;
    let handed_off = wait_until(OBSERVE, || {
        let instances = store.instance_list().unwrap();
        requested |= instances
            .iter()
            .any(|i| i.release == "old" && i.handoff_requested_at.is_some());
        saw_draining |= instances
            .iter()
            .any(|i| i.release == "old" && i.role == InstanceRole::Draining);
        saw_draining
            && instances
                .iter()
                .any(|i| i.release == "new" && i.role == InstanceRole::Active)
    })
    .await;
    // Always open and observe the git child finishing before assertions or
    // terminating the daemons. Thus the expected red test leaves no blocked git.
    let held = !gate.dir.join("finished").exists();
    gate.release();
    let finished = wait_until(Duration::from_secs(15), || {
        gate.dir.join("finished").exists()
    })
    .await;
    gate.release_workers();
    drop(new);
    drop(old);
    assert!(finished, "released git did not finish");
    assert!(held, "git returned before the observation ended");
    assert!(requested, "standby did not persist handoff_requested_at");
    let log = fs::read_to_string(env.root.join("old.log")).unwrap();
    assert!(
        heartbeat && handed_off && dispatched,
        "git {subcommand} blocked (delivery={delivery}): heartbeat advanced={heartbeat}, handoff draining+active={handed_off}, other repo WorkerStarted={dispatched}\n{log}"
    );
}

#[tokio::test]
async fn tick_git_stall_heartbeat_and_handoff_progress_while_worktree_base_git_blocks() {
    stalled_git("merge-base", false).await;
}
#[tokio::test]
async fn tick_git_stall_dispatch_sees_other_repo_while_one_repo_git_blocks() {
    stalled_git("rev-parse", false).await;
}
#[tokio::test]
async fn tick_git_stall_delivery_read_allows_heartbeat_handoff_and_dispatch() {
    stalled_git("merge-base", true).await;
}

/// 守る不変条件: 偽の git の待ち（[`FAKE_GIT_WAIT`]）は daemon の起動の出来事（[`DaemonState::Ticking`]）を見た後から
/// 数える。起動に [`FAKE_GIT_WAIT`] より長くかかっても、起動の後 [`FAKE_GIT_WAIT`] 以内に届けば通る。起動しない・
/// 起動前に終わる・起動後に届かないは、別の失敗（[`NotReached`]）と別の message になる。
/// daemon を起こす上の 3 件は、起動が速い host ではこの順を区別できない（起動が 15 s を超えたときだけ差が出る）ので、
/// 時計を止めて（`start_paused`）起動と偽の git の時刻を決めて確かめる。実時間も負荷も使わない。
#[tokio::test(start_paused = true)]
async fn tick_git_stall_harness_counts_the_fake_git_wait_from_the_daemon_start() {
    use std::os::unix::process::ExitStatusExt;
    use tokio::time::Instant;
    // 時計を止めているので、`base` から `secs` 秒は wait_until の眠りが進めた仮想の時刻。
    let after = |base: Instant, secs: u64| move || base.elapsed() >= Duration::from_secs(secs);
    let ticking_after = |base: Instant, secs: u64| {
        let started = after(base, secs);
        move || match started() {
            true => DaemonState::Ticking,
            false => DaemonState::Starting,
        }
    };

    // 起動に 40 s（FAKE_GIT_WAIT より長い）、起動から 10 s 後に偽の git に届く → 通る。
    // 偽の git の印は起動を見るまで読まない（読んだら起動の前から数えていることになる）。
    let t0 = Instant::now();
    let looked_before_start = std::cell::Cell::new(false);
    let entered = {
        let reached = after(t0, 50);
        let started = after(t0, 40);
        let looked_before_start = &looked_before_start;
        move || {
            if !started() {
                looked_before_start.set(true);
            }
            reached()
        }
    };
    assert_eq!(await_fake_git(ticking_after(t0, 40), entered).await, Ok(()));
    assert!(
        !looked_before_start.get(),
        "the fake git was polled before the daemon started"
    );

    // 起動に 1 s、偽の git に届かない → 起動から FAKE_GIT_WAIT 後に「届かなかった」で落ちる。
    let t1 = Instant::now();
    let fake_git = await_fake_git(ticking_after(t1, 1), || false).await;
    let waited = t1.elapsed();
    let Err(NotReached::FakeGitNotReached { started_after }) = &fake_git else {
        panic!("expected FakeGitNotReached, got {fake_git:?}");
    };
    assert!(started_after >= &Duration::from_secs(1) && started_after < &Duration::from_secs(2));
    assert!(waited >= Duration::from_secs(16) && waited < Duration::from_secs(17));

    // 起動しない → STATE_WAIT 後に「起動しなかった」で落ちる（偽の git の印は読まない）。
    let t2 = Instant::now();
    let never = await_fake_git(
        || DaemonState::Starting,
        || panic!("polled the fake git before the daemon started"),
    )
    .await;
    assert_eq!(
        never,
        Err(NotReached::DaemonNotStarted(DaemonState::Starting))
    );
    let waited = t2.elapsed();
    assert!(waited >= STATE_WAIT && waited < STATE_WAIT + Duration::from_secs(1));

    // 起動の前に process が終わる → 待たずに「起動しなかった」（終わり方つき）で落ちる。
    let t3 = Instant::now();
    let status = std::process::ExitStatus::from_raw(2 << 8);
    let exited = await_fake_git(
        || DaemonState::Exited(status),
        || panic!("polled the fake git after the daemon exited"),
    )
    .await;
    assert_eq!(
        exited,
        Err(NotReached::DaemonNotStarted(DaemonState::Exited(status)))
    );
    assert_eq!(t3.elapsed(), Duration::ZERO);

    // message で 3 つを区別できる。
    let messages = [&fake_git, &never, &exited].map(|r| r.as_ref().unwrap_err().to_string());
    assert!(
        messages[0].contains("daemon started") && messages[0].contains("fake git did not reach")
    );
    assert!(
        messages[1].contains("daemon did not start") && messages[1].contains("no tick heartbeat")
    );
    assert!(messages[2].contains("daemon did not start") && messages[2].contains("exited"));
}
