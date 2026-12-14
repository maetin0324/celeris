//! Real daemon regressions for ADR 2026-12-13-tick-git-nfs-stall D7.
//! Only child processes receive the shim PATH. No production seam is needed.
use super::*;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Command, Stdio};
use task_core::{Project, ProjectId, ProjectRepo, ProjectStatus, RepoId, RepoKind};

const OBSERVE: Duration = Duration::from_secs(3);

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
    git_gate: File,
    worker_gate: File,
}
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = writeln!(self.git_gate, "open");
        let _ = self.worker_gate.write_all(b"open\nopen\nopen\nopen\n");
        // Give the real daemon its normal shutdown path to reap its workers.
        // SAFETY: this is the live child PID owned by this guard.
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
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
    let old = gate.spawn(&env, "old");
    // Startup waits for the entry event; observation while blocked totals
    // at most 9s, strictly below delivery's 20s git read timeout.
    assert!(
        wait_until(Duration::from_secs(15), || gate
            .dir
            .join("entered")
            .exists())
        .await,
        "fake git did not reach the requested subcommand; inspect {}",
        fs::read_to_string(env.root.join("old.log")).unwrap()
    );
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
