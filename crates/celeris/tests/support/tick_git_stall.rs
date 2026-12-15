//! Real daemon regressions for ADR 2026-12-13-tick-git-nfs-stall D7.
//! Only child processes receive the shim PATH. No production seam is needed.
use super::*;
use std::cell::Cell;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Command, Stdio};
use task_core::{Project, ProjectId, ProjectRepo, ProjectStatus, RepoId, RepoKind};
use tokio::time::Instant;

const OBSERVE: Duration = Duration::from_secs(3);
/// 偽の git に届くまでの待ちの上限。old の起動の出来事（[`DaemonState::Ticking`]）を見た時から数える
/// （起動そのものの待ちは [`STATE_WAIT`]。[`await_fake_git`]）。
const FAKE_GIT_WAIT: Duration = Duration::from_secs(15);
/// delivery の pass が Merging の取得の前の git の読みを打ち切る時間（`crates/celeris/src/delivery.rs` の
/// `PASS_LIMITS.read`。private なのでここに写す）。本番の値を [`HOLD_LIMIT`] 以下に縮めると、delivery の試験は
/// 「released git did not finish」で落ちる（打ち切られた偽の git は `finished` を書かない）。
const DELIVERY_GIT_READ: Duration = Duration::from_secs(20);
/// 偽の git を止めておく時間の上限（止めた印を見た時から gate を開けるまで）。daemon は返らない git を、delivery の
/// 読みなら [`DELIVERY_GIT_READ`]（20 s）、worktree の base と dispatch の probe の読みなら
/// [`task_ops::changes::GIT_TIMEOUT`]（30 s）で打ち切る（SIGKILL）。打ち切られた git は gate を開けても `finished` を
/// 書かず、その後の観測は「git が止まっている間」の証拠にならない。止めている間の観測（dispatch・heartbeat・引き継ぎの
/// [`OBSERVE`] 3 回）と new の起動の待ち（[`await_handoff`]）は、すべてこの上限の中に収める。打ち切りとの差 3 s は、
/// git の起動から印を見るまでの遅れと、gate を開けた後に本物の git が終わるまでの分。
const HOLD_LIMIT: Duration = Duration::from_secs(17);
const _: () = assert!(HOLD_LIMIT.as_millis() + 3_000 <= DELIVERY_GIT_READ.as_millis());
const _: () = assert!(DELIVERY_GIT_READ.as_millis() <= task_ops::changes::GIT_TIMEOUT.as_millis());
// dispatch と heartbeat の観測が窓を使い切っても、new の起動には OBSERVE より長い時間（17 − 3 × 3 = 8 s）が残る。
const _: () = assert!(HOLD_LIMIT.as_millis() > 4 * OBSERVE.as_millis());

/// 起こした daemon の起動の様子（[`Daemon::state`]）。
#[derive(Debug, Clone, PartialEq)]
enum DaemonState {
    /// instance の行が無いか、heartbeat が登録の時刻（`started_at`）のまま。起動の処理（dispatcher・API・
    /// script layer の用意）は登録の前後・tick の loop の前にある。
    Starting,
    /// 行の heartbeat が `started_at` より進んだ。tick の loop の最初の `supervise_role` が打つので、
    /// 偽の git を読む tick の処理（dispatch・delivery の pass）と standby の昇格はこの後に始まる。
    Ticking,
    /// tick の loop に入る前に process が終わった（config の誤りなど）。
    Exited(std::process::ExitStatus),
}

/// 起こした daemon の起動を待ってから見る出来事（[`Watch::after_start`]）。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Watch {
    /// 失敗の message に出す daemon の名前（release）。
    daemon: &'static str,
    /// 起動した後、[`Watch::window`] の中で出来事が見えなかったときの文。
    missed: &'static str,
    /// 出来事の待ちの上限。起動の出来事を見た時から数える。
    window: Duration,
}

/// old の起動から、偽の git に届くまで。
const FAKE_GIT: Watch = Watch {
    daemon: "old",
    missed: "the fake git did not reach the requested subcommand",
    window: FAKE_GIT_WAIT,
};
/// new の起動から、引き継ぎ（old が draining、new が active）まで。
const HANDOFF: Watch = Watch {
    daemon: "new",
    missed: "the handoff (old draining, new active) was not seen",
    window: OBSERVE,
};

/// [`Watch::after_start`] が落ちた所。「daemon が起動しなかった」と「起動したが出来事が見えなかった」を分ける。
#[derive(Debug, PartialEq)]
enum NotObserved {
    /// 起動の待ちの上限 `limit` の中で tick の loop に入らなかった（`Starting` のまま）か、その前に終わった（`Exited`）。
    NotStarted {
        watch: Watch,
        state: DaemonState,
        limit: Duration,
    },
    /// 起動した（spawn から `started_after`）が、起動から `watch.window` の中で出来事が見えなかった。
    Missed {
        watch: Watch,
        started_after: Duration,
    },
}

impl std::fmt::Display for NotObserved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotStarted {
                watch,
                state: DaemonState::Exited(status),
                ..
            } => write!(
                f,
                "{} daemon did not start: it exited before its first tick ({status})",
                watch.daemon
            ),
            Self::NotStarted { watch, limit, .. } => write!(
                f,
                "{} daemon did not start: its instance row got no tick heartbeat within {limit:?} of spawning",
                watch.daemon
            ),
            Self::Missed {
                watch,
                started_after,
            } => write!(
                f,
                "{} daemon started (first tick {started_after:?} after spawning), but {} within {:?} of that tick",
                watch.daemon, watch.missed, watch.window
            ),
        }
    }
}

impl Watch {
    /// daemon の起動の出来事を待ってから（上限 `start_limit`）、`event` を待つ（上限 [`Watch::window`]、起動を見た時から
    /// 数える）。起動の待ちは出来事の窓の外にあるので、host の負荷で起動が遅れても窓を使い切らない。`event` は起動を
    /// 見るまで読まない。
    async fn after_start(
        self,
        start_limit: Duration,
        mut daemon: impl FnMut() -> DaemonState,
        event: impl FnMut() -> bool,
    ) -> Result<(), NotObserved> {
        let spawned = Instant::now();
        let mut state = DaemonState::Starting;
        wait_until(start_limit, || {
            state = daemon();
            state != DaemonState::Starting
        })
        .await;
        if state != DaemonState::Ticking {
            return Err(NotObserved::NotStarted {
                watch: self,
                state,
                limit: start_limit,
            });
        }
        let started_after = spawned.elapsed();
        match wait_until(self.window, event).await {
            true => Ok(()),
            false => Err(NotObserved::Missed {
                watch: self,
                started_after,
            }),
        }
    }
}

/// old の起動を上限 [`STATE_WAIT`] で待ってから、偽の git に届くのを上限 [`FAKE_GIT_WAIT`] で待つ。
/// 偽の git を止める前なので、old の起動の待ちは [`HOLD_LIMIT`] に縛られない。
async fn await_fake_git(
    old: impl FnMut() -> DaemonState,
    entered: impl FnMut() -> bool,
) -> Result<(), NotObserved> {
    FAKE_GIT.after_start(STATE_WAIT, old, entered).await
}

/// new の起動を待ってから、引き継ぎを上限 [`OBSERVE`] で待つ。new は登録の時に引き継ぎを要求するので、spawn は
/// 偽の git を止めた後にしかできず、new の起動の待ちも止めている時間に入る。そこで起動の待ちの上限を、偽の git を
/// 止めた時（`held_since`）から [`HOLD_LIMIT`] − [`OBSERVE`] までの残りにする。どの結果でも `held_since` から
/// [`HOLD_LIMIT`]（と最後の眠り 25 ms）の内に返り、止めている時間は daemon の git の打ち切りに届かない。
async fn await_handoff(
    held_since: Instant,
    new: impl FnMut() -> DaemonState,
    handed_off: impl FnMut() -> bool,
) -> Result<(), NotObserved> {
    let start_limit = (HOLD_LIMIT - OBSERVE).saturating_sub(held_since.elapsed());
    HANDOFF.after_start(start_limit, new, handed_off).await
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
    // old の起動の待ちは偽の git を止める前（上限 STATE_WAIT）。止めた後の観測と new の起動の待ちは HOLD_LIMIT の中
    // （delivery の git の読みの打ち切り 20 s より短い）。
    if let Err(not_reached) =
        await_fake_git(|| old.state(&store), || gate.dir.join("entered").exists()).await
    {
        panic!(
            "{not_reached} (git {subcommand}, delivery={delivery}); inspect {}",
            fs::read_to_string(env.root.join("old.log")).unwrap()
        );
    }
    let held_since = Instant::now();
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
    let mut new = gate.spawn(&env, "new");
    // new の登録（引き継ぎの要求）と old の draining は new の起動の待ちの間にも起きるので、両方の待ちで拾う。
    let requested = Cell::new(false);
    let saw_draining = Cell::new(false);
    let note = || {
        let instances = store.instance_list().unwrap();
        let old_row = instances.iter().find(|i| i.release == "old");
        requested.set(requested.get() || old_row.is_some_and(|i| i.handoff_requested_at.is_some()));
        saw_draining
            .set(saw_draining.get() || old_row.is_some_and(|i| i.role == InstanceRole::Draining));
        instances
    };
    let handed_off = await_handoff(
        held_since,
        || {
            note();
            new.state(&store)
        },
        || {
            let instances = note();
            saw_draining.get()
                && instances
                    .iter()
                    .any(|i| i.release == "new" && i.role == InstanceRole::Active)
        },
    )
    .await;
    // Always open and observe the git child finishing before assertions or
    // terminating the daemons. Thus the expected red test leaves no blocked git.
    let held = !gate.dir.join("finished").exists();
    let held_for = held_since.elapsed();
    gate.release();
    let finished = wait_until(Duration::from_secs(15), || {
        gate.dir.join("finished").exists()
    })
    .await;
    gate.release_workers();
    drop(new);
    drop(old);
    let log = |release: &str| fs::read_to_string(env.root.join(format!("{release}.log"))).unwrap();
    assert!(
        finished,
        "released git did not finish (held {held_for:?}; a daemon kills a blocked git after {DELIVERY_GIT_READ:?} \
         (delivery read) or {:?} (probe read))",
        task_ops::changes::GIT_TIMEOUT
    );
    assert!(held, "git returned before the observation ended");
    if let Err(not_started @ NotObserved::NotStarted { .. }) = &handed_off {
        panic!(
            "{not_started} (git {subcommand} blocked, delivery={delivery}; new is spawned while the fake git is held, \
             and the hold is capped at {HOLD_LIMIT:?}, below the daemons' git timeouts)\n{}",
            log("new")
        );
    }
    assert!(
        requested.get(),
        "standby did not persist handoff_requested_at"
    );
    let handoff = match &handed_off {
        Ok(()) => "seen".to_string(),
        Err(missed) => missed.to_string(),
    };
    assert!(
        heartbeat && handed_off.is_ok() && dispatched,
        "git {subcommand} blocked (delivery={delivery}): heartbeat advanced={heartbeat}, other repo WorkerStarted={dispatched}, handoff: {handoff}\n{}",
        log("old")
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

/// 時計を止めた試験の道具: `base` から `d` が過ぎたか（wait_until の眠りが進めた仮想の時刻）。
fn after(base: Instant, d: Duration) -> impl Fn() -> bool {
    move || base.elapsed() >= d
}

/// 時計を止めた試験の道具: `base` から `d` で tick の loop に入る daemon（[`Daemon::state`] の代わり）。
fn ticking_after(base: Instant, d: Duration) -> impl FnMut() -> DaemonState {
    let started = after(base, d);
    move || match started() {
        true => DaemonState::Ticking,
        false => DaemonState::Starting,
    }
}

/// 守る不変条件: 偽の git の待ち（[`FAKE_GIT_WAIT`]）は daemon の起動の出来事（[`DaemonState::Ticking`]）を見た後から
/// 数える。起動に [`FAKE_GIT_WAIT`] より長くかかっても、起動の後 [`FAKE_GIT_WAIT`] 以内に届けば通る。起動しない・
/// 起動前に終わる・起動後に届かないは、別の失敗（[`NotObserved`]）と別の message になる。
/// daemon を起こす上の 3 件は、起動が速い host ではこの順を区別できない（起動が 15 s を超えたときだけ差が出る）ので、
/// 時計を止めて（`start_paused`）起動と偽の git の時刻を決めて確かめる。実時間も負荷も使わない。
#[tokio::test(start_paused = true)]
async fn tick_git_stall_harness_counts_the_fake_git_wait_from_the_daemon_start() {
    use std::os::unix::process::ExitStatusExt;
    let secs = Duration::from_secs;

    // 起動に 40 s（FAKE_GIT_WAIT より長い）、起動から 10 s 後に偽の git に届く → 通る。
    // 偽の git の印は起動を見るまで読まない（読んだら起動の前から数えていることになる）。
    let t0 = Instant::now();
    let looked_before_start = Cell::new(false);
    let started = after(t0, secs(40));
    let reached = after(t0, secs(50));
    let entered = || {
        looked_before_start.set(looked_before_start.get() || !started());
        reached()
    };
    assert_eq!(
        await_fake_git(ticking_after(t0, secs(40)), entered).await,
        Ok(())
    );
    assert!(
        !looked_before_start.get(),
        "the fake git was polled before the daemon started"
    );

    // 起動に 1 s、偽の git に届かない → 起動から FAKE_GIT_WAIT 後に「届かなかった」で落ちる。
    let t1 = Instant::now();
    let fake_git = await_fake_git(ticking_after(t1, secs(1)), || false).await;
    let waited = t1.elapsed();
    let Err(NotObserved::Missed {
        watch,
        started_after,
    }) = &fake_git
    else {
        panic!("expected Missed, got {fake_git:?}");
    };
    assert_eq!(*watch, FAKE_GIT);
    assert!(*started_after >= secs(1) && *started_after < secs(2));
    assert!(waited >= secs(16) && waited < secs(17));

    // 起動しない → STATE_WAIT 後に「起動しなかった」で落ちる（偽の git の印は読まない）。
    let t2 = Instant::now();
    let never = await_fake_git(
        || DaemonState::Starting,
        || panic!("polled the fake git before the daemon started"),
    )
    .await;
    assert_eq!(
        never,
        Err(NotObserved::NotStarted {
            watch: FAKE_GIT,
            state: DaemonState::Starting,
            limit: STATE_WAIT,
        })
    );
    let waited = t2.elapsed();
    assert!(waited >= STATE_WAIT && waited < STATE_WAIT + secs(1));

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
        Err(NotObserved::NotStarted {
            watch: FAKE_GIT,
            state: DaemonState::Exited(status),
            limit: STATE_WAIT,
        })
    );
    assert_eq!(t3.elapsed(), Duration::ZERO);

    // message で 3 つを区別できる。
    let messages = [&fake_git, &never, &exited].map(|r| r.as_ref().unwrap_err().to_string());
    assert!(
        messages[0].contains("old daemon started")
            && messages[0].contains("fake git did not reach")
    );
    assert!(
        messages[1].contains("old daemon did not start")
            && messages[1].contains("no tick heartbeat")
    );
    assert!(messages[2].contains("old daemon did not start") && messages[2].contains("exited"));
}

/// 守る不変条件: 引き継ぎの観測（[`OBSERVE`]）は new の起動の出来事（[`DaemonState::Ticking`]）を見た後から数え、
/// new の起動の待ちはその窓の外にある。new の起動の待ちは偽の git を止めた時から [`HOLD_LIMIT`] − [`OBSERVE`] までの
/// 残りで切れるので、どの結果でも止めている時間は [`HOLD_LIMIT`]（daemon の git の打ち切り 20 s・30 s より短い）に
/// 収まる。new が起動しない・起動前に終わる・起動後に引き継ぎが見えないは、別の失敗（[`NotObserved`]）と別の
/// message になる。
/// daemon を起こす上の 3 件は、new の起動が 3 s を超える host でしか直す前との差が出ない（直す前は new の spawn から
/// [`OBSERVE`] 3 s の中で起動と引き継ぎの両方を待っていた）ので、時計を止めて起動と引き継ぎの時刻を決めて確かめる。
#[tokio::test(start_paused = true)]
async fn tick_git_stall_harness_counts_the_handoff_window_from_the_new_daemon_start() {
    use std::os::unix::process::ExitStatusExt;
    let secs = Duration::from_secs;
    // wait_until の 25 ms の眠りの最後の 1 回の分。
    let slack = Duration::from_millis(25);
    // dispatch と heartbeat の観測が窓を使い切ったときに new の起動に残る時間（8 s）。
    let least_start_wait = HOLD_LIMIT - 3 * OBSERVE;

    // 止めてから 1 s（dispatch と heartbeat の観測）、new の起動に 8 s（OBSERVE より長い）、起動から 1 s 後に引き継ぎ
    // → 通る。引き継ぎは new の起動を見るまで読まない。
    let held = Instant::now();
    tokio::time::sleep(secs(1)).await;
    let spawned = Instant::now();
    let looked_before_start = Cell::new(false);
    let started = after(spawned, secs(8));
    let taken_over = after(spawned, secs(9));
    let handed_off = await_handoff(held, ticking_after(spawned, secs(8)), || {
        looked_before_start.set(looked_before_start.get() || !started());
        taken_over()
    })
    .await;
    assert_eq!(handed_off, Ok(()));
    assert!(
        !looked_before_start.get(),
        "the handoff was polled before new started"
    );
    assert!(held.elapsed() <= HOLD_LIMIT);

    // dispatch と heartbeat が窓を使い切った（2 × OBSERVE）後、new が起動しない → 起動の待ちは残りの 8 s で切れ、
    // 「new が起動しなかった」で落ちる。引き継ぎは読まない。
    let held = Instant::now();
    tokio::time::sleep(2 * OBSERVE).await;
    let never = await_handoff(
        held,
        || DaemonState::Starting,
        || panic!("polled the handoff before new started"),
    )
    .await;
    assert_eq!(
        never,
        Err(NotObserved::NotStarted {
            watch: HANDOFF,
            state: DaemonState::Starting,
            limit: least_start_wait,
        })
    );
    let waited = held.elapsed();
    assert!(waited >= HOLD_LIMIT - OBSERVE && waited <= HOLD_LIMIT - OBSERVE + slack);

    // 同じ残りの端（8 s の 0.1 s 前）で new が起動し、引き継ぎが見えない → 起動から OBSERVE 後に「起動したが引き継ぎが
    // 見えない」で落ちる。止めている時間は HOLD_LIMIT を超えない。
    let held = Instant::now();
    tokio::time::sleep(2 * OBSERVE).await;
    let spawned = Instant::now();
    let late_start = least_start_wait - Duration::from_millis(100);
    let missed = await_handoff(held, ticking_after(spawned, late_start), || false).await;
    let Err(NotObserved::Missed {
        watch,
        started_after,
    }) = &missed
    else {
        panic!("expected Missed, got {missed:?}");
    };
    assert_eq!(*watch, HANDOFF);
    assert!(*started_after >= late_start && *started_after <= late_start + slack);
    assert!(held.elapsed() <= HOLD_LIMIT);

    // new が起動の前に終わる → 待たずに「起動しなかった」（終わり方つき）で落ちる。
    let held = Instant::now();
    let status = std::process::ExitStatus::from_raw(3 << 8);
    let exited = await_handoff(
        held,
        || DaemonState::Exited(status),
        || panic!("polled the handoff after new exited"),
    )
    .await;
    assert_eq!(
        exited,
        Err(NotObserved::NotStarted {
            watch: HANDOFF,
            state: DaemonState::Exited(status),
            limit: HOLD_LIMIT - OBSERVE,
        })
    );
    assert_eq!(held.elapsed(), Duration::ZERO);

    // message で「new が起動しなかった」と「起動した後に引き継ぎが見えない」を区別できる。
    let messages = [&never, &missed, &exited].map(|r| r.as_ref().unwrap_err().to_string());
    assert!(
        messages[0].contains("new daemon did not start")
            && messages[0].contains("no tick heartbeat")
    );
    assert!(
        messages[1].contains("new daemon started")
            && messages[1].contains("the handoff (old draining, new active) was not seen")
    );
    assert!(messages[2].contains("new daemon did not start") && messages[2].contains("exited"));
}
