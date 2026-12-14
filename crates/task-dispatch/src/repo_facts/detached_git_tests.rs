//! ADR 2026-12-13-tick-git-nfs-stall §19: a repo whose git was cut off and detached after SIGKILL gets no new probe
//! until that git is reaped (the §10 property kept by `RepoFacts` while the shared launcher detaches, §16).
use super::*;

/// A fake `git` first on `PATH` that blocks on a FIFO for the argument `hang` and runs the real git
/// otherwise, next to a `kill` that does nothing (`task_ops::changes::run` sends SIGKILL with `kill(1)`),
/// so the blocked git survives SIGKILL like a git in NFS D state.
struct UnkillableGit {
    dir: tempfile::TempDir,
    gate: std::fs::File,
    saved_path: std::ffi::OsString,
}

impl UnkillableGit {
    fn install() -> Self {
        use std::os::unix::fs::PermissionsExt;
        let saved_path = std::env::var_os("PATH").expect("PATH");
        let real = std::env::split_paths(&saved_path)
            .map(|dir| dir.join("git"))
            .find(|path| path.is_file())
            .expect("git on PATH");
        let dir = tempfile::tempdir().expect("tempdir");
        let fifo = dir.path().join("gate");
        nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).expect("mkfifo");
        // Opened read-write, the gate never blocks the open; each written line lets one `read` go.
        let gate = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&fifo)
            .expect("gate");
        let git = format!(
            "#!/bin/sh\ncase \" $* \" in *\" hang \"*) read _ < '{}'; exit 0 ;; esac\nexec '{}' \"$@\"\n",
            fifo.display(),
            real.display()
        );
        for (name, body) in [("git", git.as_str()), ("kill", "#!/bin/sh\nexit 0\n")] {
            let path = dir.path().join(name);
            std::fs::write(&path, body).expect("write");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        let path = std::env::join_paths(
            std::iter::once(dir.path().to_path_buf()).chain(std::env::split_paths(&saved_path)),
        )
        .expect("PATH");
        // SAFETY: nextest runs each test in its own process; only this test's children read PATH.
        unsafe { std::env::set_var("PATH", path) };
        Self {
            dir,
            gate,
            saved_path,
        }
    }

    fn release(&self, n: usize) {
        use std::io::Write as _;
        for _ in 0..n {
            let _ = (&self.gate).write_all(b"open\n");
        }
    }
}

impl Drop for UnkillableGit {
    fn drop(&mut self) {
        self.release(4);
        // SAFETY: as in install.
        unsafe { std::env::set_var("PATH", &self.saved_path) };
    }
}

// ADR 2026-12-13-tick-git-nfs-stall §19: the shared launcher detaches a git that survives SIGKILL (§16),
// so the probe slot is no longer held by the blocked read (§10). The other tests build flights by hand
// or let git answer at once, so none sees a probe added to a repo whose detached git still runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tick_git_stall_repo_detached_git_holds_new_probes_until_reaped() {
    const LIMIT: Duration = Duration::from_secs(30);
    let fake = UnkillableGit::install();
    let repo = fake.dir.path().join("repo");
    std::fs::create_dir(&repo).expect("mkdir");
    for args in [
        &["init", "-q", "-b", "main"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "first",
        ],
    ] {
        let out = task_ops::changes::git(&repo, args, LIMIT).expect("git");
        assert!(out.ok, "git {args:?}: {}", out.why());
    }
    let main = task_ops::changes::git(&repo, &["rev-parse", "main"], LIMIT)
        .expect("git")
        .stdout
        .trim()
        .to_string();

    // A git in the repo is cut off and detached: the call returns while the git still runs.
    let cut = {
        let repo = repo.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(task_ops::changes::git(
                &repo,
                &["hang"],
                Duration::from_millis(200),
            ));
        });
        rx.recv_timeout(LIMIT)
            .expect("the launcher returns within the timeout and the kill grace")
            .expect("the fake git started")
    };
    assert!(cut.timed_out);
    assert_eq!(task_ops::changes::detached_in(&repo), 1);

    let cache = Arc::new(RepoFacts::default());
    let spawned = task_ops::changes::git_spawns_in(&repo);
    for tick in 0..3 {
        assert!(cache.get(&repo, Query::default(), tick).is_none());
    }
    assert!(
        !cache.entries.lock().unwrap()[&repo].running,
        "no probe starts while the detached git runs in the repo"
    );
    assert!(!cache.pending_reads().is_pending());
    assert_eq!(
        task_ops::changes::git_spawns_in(&repo),
        spawned,
        "no new git in the repo"
    );

    // The detached git ends; its waiter reaps it and the repo is free again.
    fake.release(1);
    let started = Instant::now();
    while task_ops::changes::detached_in(&repo) != 0 {
        assert!(
            started.elapsed() < LIMIT,
            "the detached git was never reaped"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    let seen = *cache.completed.0.lock().unwrap();
    assert!(cache.get(&repo, Query::default(), 3).is_none());
    assert!(cache.entries.lock().unwrap()[&repo].running);
    {
        let (sequence, changed) = &cache.completed;
        let guard = sequence.lock().unwrap();
        let (guard, _) = changed
            .wait_timeout_while(guard, LIMIT, |current| *current == seen)
            .unwrap();
        assert_ne!(*guard, seen, "the probe finished");
    }
    let base = cache
        .get(&repo, Query::default(), 3)
        .expect("observed")
        .expect("a git repository");
    assert_eq!(base.kind, task_worker::BaseKind::Main);
    assert_eq!(base.sha, main);
}
