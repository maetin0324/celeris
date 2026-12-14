//! Derived repository facts, read on blocking workers with one flight per source path.
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, PoisonError},
    time::{Duration, Instant},
};
use task_core::{Task, WorkspaceSpec};
use task_worker::BaseRef;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Query {
    pub releases_dir: Option<PathBuf>,
    pub parent: Option<String>,
    pub child: Option<String>,
}

#[derive(Default)]
struct Entry {
    generation: u64,
    running: bool,
    started_tick: Option<u64>,
    answers: HashMap<Query, Option<Observation>>,
    requested: HashSet<Query>,
}

impl Entry {
    /// A flight is reading a query that has no observation yet, so the dispatcher defers on it. A running
    /// refresh of queries that already have an observation does not count, nor does a query queued while
    /// no flight runs (the next `get` starts that read).
    fn awaiting(&self) -> bool {
        self.running && self.answers.values().any(Option::is_none)
    }
}

struct Observation {
    base: Result<Option<BaseRef>, String>,
    observed_at: Instant,
}

/// Process-local cache derived from git; the workspace marker becomes authoritative after creation.
#[derive(Default)]
pub struct RepoFacts {
    entries: Mutex<HashMap<PathBuf, Entry>>,
    // A completion sequence, not an answer: consumers must recheck their query/generation.
    pub(crate) completed: (Mutex<u64>, Condvar),
}

impl RepoFacts {
    pub(crate) fn get(
        self: &Arc<Self>,
        repo: &Path,
        query: Query,
        tick: u64,
    ) -> Option<Option<BaseRef>> {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = entries.entry(repo.to_path_buf()).or_default();
        entry.requested.insert(query.clone());
        let answer = entry
            .answers
            .entry(query)
            .or_default()
            .as_ref()
            .and_then(|observed| {
                tracing::debug!(repo = %repo.display(), age_secs = observed.observed_at.elapsed().as_secs(), "repo facts observed");
                observed.base.as_ref().ok().cloned()
            });
        let wants_flight = !entry.running
            && (entry.started_tick != Some(tick)
                || entry
                    .requested
                    .iter()
                    .any(|q| entry.answers.get(q).is_none_or(Option::is_none)));
        // ADR 2026-12-13-tick-git-nfs-stall §19: a git cut off and detached after SIGKILL (§16) still runs in this
        // repo, so a new probe would add another one; wait until it is reaped (the §10 slot property).
        let detached = if wants_flight {
            task_ops::changes::detached_in(repo)
        } else {
            0
        };
        if detached > 0 {
            tracing::debug!(repo = %repo.display(), detached, "repo facts probe held: a detached git still runs in the repo");
        }
        if wants_flight && detached == 0 {
            entry.running = true;
            entry.started_tick = Some(tick);
            let generation = entry.generation;
            let queries = std::mem::take(&mut entry.requested);
            let cache = Arc::clone(self);
            let repo = repo.to_path_buf();
            tokio::task::spawn_blocking(move || {
                let flight = Flight {
                    cache: Arc::clone(&cache),
                    repo: repo.clone(),
                    generation,
                };
                let results: Vec<_> = queries
                    .into_iter()
                    .map(|q| {
                        let current = q
                            .releases_dir
                            .as_deref()
                            .and_then(task_worker::current_release_sha);
                        let result = task_worker::local_worktree::probe_base(
                            &repo,
                            current.as_deref(),
                            q.parent.as_deref(),
                            q.child.as_deref(),
                        );
                        (q, result)
                    })
                    .collect();
                flight.publish(results);
            });
        }
        answer
    }

    /// Read-only snapshot (starts no flight, changes no entry) of whether a flight reads a query without
    /// an observation (ADR 2026-12-13-tick-git-nfs-stall 付記「dagbench の drive と repo facts の読み」).
    /// The completion sequence is read before the entries, so a completion between this check and
    /// [`PendingReads::wait`] wakes the wait instead of being lost.
    pub fn pending_reads(self: &Arc<Self>) -> PendingReads {
        let seen = *self
            .completed
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        PendingReads {
            facts: Arc::clone(self),
            seen,
            pending: entries.values().any(Entry::awaiting),
        }
    }

    /// A local merge invalidates even the results of an older probe still running.
    pub fn invalidate(&self, repo: &Path) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = entries.get_mut(repo) {
            entry.generation += 1;
            entry.answers.values_mut().for_each(|answer| *answer = None);
            entry.started_tick = None;
        }
    }
}

/// Unfinished repo facts reads observed by [`RepoFacts::pending_reads`].
pub struct PendingReads {
    facts: Arc<RepoFacts>,
    seen: u64,
    pending: bool,
}

impl PendingReads {
    /// Whether a flight was reading a query without an observation at the snapshot.
    pub fn is_pending(&self) -> bool {
        self.pending
    }

    /// Waits until a flight finishes after the snapshot, at most `timeout`, and returns whether one did.
    /// With nothing pending there is no completion to wait for, so it only sleeps `timeout` on the runtime
    /// timer. A completion is not an answer: take a new snapshot with [`RepoFacts::pending_reads`].
    pub async fn wait(&self, timeout: Duration) -> bool {
        if !self.pending {
            tokio::time::sleep(timeout).await;
            return false;
        }
        let (facts, seen) = (Arc::clone(&self.facts), self.seen);
        let waited = tokio::task::spawn_blocking(move || {
            let (sequence, changed) = &facts.completed;
            let guard = sequence.lock().unwrap_or_else(PoisonError::into_inner);
            let (current, _) = changed
                .wait_timeout_while(guard, timeout, |current| *current == seen)
                .unwrap_or_else(PoisonError::into_inner);
            *current != seen
        })
        .await;
        match waited {
            Ok(finished) => finished,
            Err(e) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
            // Cancelled by a runtime shutdown: no completion was seen, and the caller stops as well.
            Err(_) => false,
        }
    }
}

struct Flight {
    cache: Arc<RepoFacts>,
    repo: PathBuf,
    generation: u64,
}
impl Flight {
    fn publish(&self, results: Vec<(Query, Result<Option<BaseRef>, String>)>) {
        let mut entries = self
            .cache
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(entry) = entries.get_mut(&self.repo) else {
            return;
        };
        if entry.generation != self.generation {
            return;
        }
        for (query, result) in results {
            if let Err(error) = &result {
                tracing::warn!(repo = %self.repo.display(), %error, "repo facts probe gave no answer");
            }
            entry.answers.insert(
                query,
                Some(Observation {
                    base: result,
                    observed_at: Instant::now(),
                }),
            );
        }
    }
}
impl Drop for Flight {
    fn drop(&mut self) {
        let mut entries = self
            .cache
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = entries.get_mut(&self.repo) {
            entry.running = false;
        }
        // Release the facts lock before notifying: a waiter may be reading those facts.
        drop(entries);
        let (sequence, changed) = &self.cache.completed;
        let mut sequence = sequence
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *sequence = sequence.wrapping_add(1);
        changed.notify_all();
    }
}

/// The marker is authoritative only for the configured source and checkout path.
pub(crate) fn marker_worktree(
    task_dir: &Path,
    source: &Path,
    dir: &Path,
) -> Option<task_worker::LocalWorktree> {
    let marker = task_ops::workspace::read_marker(task_dir)?;
    let r = if marker.repos.is_empty() {
        // Single-repository markers also carry these authoritative fields at the top level.
        if Path::new(&marker.repo) != source || Path::new(&marker.dir) != dir {
            return None;
        }
        task_ops::workspace::WorktreeMarkerRepo {
            name: String::new(),
            kind: "git".into(),
            source: marker.repo,
            dir: marker.dir,
            branch: Some(marker.branch),
            base: Some(marker.base),
            base_kind: Some(marker.base_kind),
        }
    } else {
        marker
            .repos
            .into_iter()
            .find(|r| Path::new(&r.source) == source && Path::new(&r.dir) == dir)?
    };
    let kind = match r.base_kind.as_deref()? {
        "main" => task_worker::BaseKind::Main,
        "current" => task_worker::BaseKind::Current,
        "head" => task_worker::BaseKind::Head,
        "parent" => task_worker::BaseKind::Parent,
        _ => return None,
    };
    Some(task_worker::LocalWorktree {
        repo: source.to_path_buf(),
        dir: dir.to_path_buf(),
        task_dir: task_dir.to_path_buf(),
        branch: r.branch?,
        base: task_worker::BaseRef { kind, sha: r.base? },
    })
}

impl RepoFacts {
    pub(crate) fn legacy_worktree_for(
        self: &Arc<Self>,
        task: &Task,
        task_dir: &Path,
        root: &Path,
        prefix: &str,
        releases: Option<&Path>,
        tick: u64,
    ) -> Result<Option<task_worker::LocalWorktree>, ()> {
        let WorkspaceSpec::Local { path, .. } = &task.workspace else {
            return Ok(None);
        };
        if task.workspace.local_mode() != task_core::WorkspaceMode::Worktree {
            return Ok(None);
        }
        let repo = if path.is_absolute() {
            path.clone()
        } else {
            root.join(path)
        };
        if let Some(worktree) = marker_worktree(
            task_dir,
            &repo,
            &task_dir.join(task_worker::WORKTREE_DIR_NAME),
        ) {
            return Ok(Some(worktree));
        }
        let Some(base) = self.base_for(task, &repo, prefix, releases, tick)? else {
            return Ok(None);
        };
        Ok(Some(task_worker::LocalWorktree {
            dir: task_dir.join(task_worker::WORKTREE_DIR_NAME),
            task_dir: task_dir.to_path_buf(),
            repo,
            branch: format!("{}{}", prefix, task.id),
            base,
        }))
    }

    pub(crate) fn base_for(
        self: &Arc<Self>,
        task: &Task,
        repo: &Path,
        prefix: &str,
        releases: Option<&Path>,
        tick: u64,
    ) -> Result<Option<BaseRef>, ()> {
        if !repo.is_dir() {
            return Ok(None);
        }
        self.get(
            repo,
            Query {
                releases_dir: releases.map(Path::to_path_buf),
                parent: task_core::tree::parent_branch(task, prefix),
                child: task_core::tree::child_base_commit(task).map(str::to_owned),
            },
            tick,
        )
        .ok_or(())
    }
}

#[cfg(test)]
mod tests {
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
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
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

    // Existing base-selection tests do not overlap a probe with a local merge.
    #[test]
    fn tick_git_stall_repo_invalidation_rejects_an_inflight_answer() {
        let cache = Arc::new(RepoFacts::default());
        let repo = PathBuf::from("repo");
        let query = Query::default();
        let mut entry = Entry {
            running: true,
            ..Entry::default()
        };
        entry.answers.insert(query.clone(), None);
        cache
            .entries
            .lock()
            .expect("cache")
            .insert(repo.clone(), entry);
        let flight = Flight {
            cache: Arc::clone(&cache),
            repo: repo.clone(),
            generation: 0,
        };
        for tick in 0..3 {
            assert!(cache.get(&repo, query.clone(), tick).is_none());
        }
        cache.invalidate(&repo);
        flight.publish(vec![(
            query.clone(),
            Ok(Some(BaseRef {
                kind: task_worker::BaseKind::Main,
                sha: "old".into(),
            })),
        )]);
        {
            let entries = cache.entries.lock().expect("cache");
            assert!(
                entries[&repo].running,
                "invalidation must not release single-flight"
            );
            assert!(entries[&repo].answers[&query].is_none());
        }
        drop(flight);
        assert!(!cache.entries.lock().expect("cache")[&repo].running);
    }

    // Base selection tests do not check that rejected/failed flights still wake pending queries.
    #[test]
    fn tick_git_stall_repo_drop_notifies_after_releasing_the_slot() {
        let cache = Arc::new(RepoFacts::default());
        let repo = PathBuf::from("repo");
        let first = Query::default();
        let second = Query {
            parent: Some("parent".into()),
            ..Query::default()
        };
        let mut entry = Entry {
            running: true,
            ..Entry::default()
        };
        entry.answers.insert(first.clone(), None);
        cache.entries.lock().unwrap().insert(repo.clone(), entry);
        let flight = Flight {
            cache: Arc::clone(&cache),
            repo: repo.clone(),
            generation: 0,
        };
        // A second query arrives after the first flight has captured its query set.
        assert!(cache.get(&repo, second.clone(), 0).is_none());
        cache.invalidate(&repo);
        assert_eq!(*cache.completed.0.lock().unwrap(), 0);
        flight.publish(vec![(first.clone(), Ok(None))]);
        assert!(cache.entries.lock().unwrap()[&repo].answers[&first].is_none());
        assert_eq!(*cache.completed.0.lock().unwrap(), 0);
        drop(flight);
        assert_eq!(*cache.completed.0.lock().unwrap(), 1);
        let entries = cache.entries.lock().unwrap();
        assert!(!entries[&repo].running);
        assert!(entries[&repo].requested.contains(&second));
        assert!(entries[&repo].answers[&second].is_none());
    }

    #[test]
    fn tick_git_stall_repo_error_is_unknown_and_drop_notifies() {
        let cache = Arc::new(RepoFacts::default());
        let repo = PathBuf::from("repo");
        cache.entries.lock().unwrap().insert(
            repo.clone(),
            Entry {
                running: true,
                started_tick: Some(0),
                ..Entry::default()
            },
        );
        let flight = Flight {
            cache: Arc::clone(&cache),
            repo: repo.clone(),
            generation: 0,
        };
        flight.publish(vec![(Query::default(), Err("unreadable".into()))]);
        assert!(cache.get(&repo, Query::default(), 0).is_none());
        drop(flight);
        assert_eq!(*cache.completed.0.lock().unwrap(), 1);
        assert!(!cache.entries.lock().unwrap()[&repo].running);
    }

    // The dagbench drive counts quiescence from this; the tests above only check answers and wakeups
    // for the dispatcher's own waiters, never which reads it is still deferring on.
    #[tokio::test(start_paused = true)]
    async fn tick_git_stall_repo_pending_reads_are_unanswered_running_flights() {
        let cache = Arc::new(RepoFacts::default());
        assert!(!cache.pending_reads().is_pending());
        let repo = PathBuf::from("repo");
        let (first, second) = (
            Query::default(),
            Query {
                parent: Some("parent".into()),
                ..Query::default()
            },
        );
        let mut entry = Entry {
            running: true,
            started_tick: Some(0),
            ..Entry::default()
        };
        entry.answers.insert(first.clone(), None);
        cache.entries.lock().unwrap().insert(repo.clone(), entry);
        let flight = Flight {
            cache: Arc::clone(&cache),
            repo: repo.clone(),
            generation: 0,
        };
        let pending = cache.pending_reads();
        assert!(pending.is_pending(), "an unanswered flight is pending");
        {
            // Read-only: no flight started, no slot released, no completion published.
            let entries = cache.entries.lock().unwrap();
            assert!(entries[&repo].running);
            assert!(entries[&repo].requested.is_empty());
            assert!(entries[&repo].answers[&first].is_none());
        }
        assert_eq!(*cache.completed.0.lock().unwrap(), 0);
        assert!(
            !pending.wait(Duration::ZERO).await,
            "nothing has finished yet"
        );
        // The flight finishes after the snapshot; the wait sees it, and nothing is pending any more.
        flight.publish(vec![(first.clone(), Err("unreadable".into()))]);
        drop(flight);
        assert!(pending.wait(Duration::ZERO).await);
        let idle = cache.pending_reads();
        assert!(
            !idle.is_pending(),
            "an unknown observation is still an observation"
        );
        // With nothing pending the wait is the plain timer (paused here), not a completion watch.
        assert!(!idle.wait(Duration::from_secs(30)).await);
        let mut entries = cache.entries.lock().unwrap();
        let entry = entries.get_mut(&repo).unwrap();
        // A refresh of an observed query is not deferring dispatch.
        entry.running = true;
        drop(entries);
        assert!(!cache.pending_reads().is_pending());
        // A query queued while no flight runs waits for the next `get`, not for a read.
        let mut entries = cache.entries.lock().unwrap();
        let entry = entries.get_mut(&repo).unwrap();
        entry.running = false;
        entry.requested.insert(second.clone());
        entry.answers.insert(second, None);
        drop(entries);
        assert!(!cache.pending_reads().is_pending());
    }

    // The drive waits on the completion, not on elapsed time: a waiter with a long bound wakes when
    // another thread finishes the flight.
    #[tokio::test]
    async fn tick_git_stall_repo_pending_reads_wait_wakes_on_completion() {
        let cache = Arc::new(RepoFacts::default());
        let repo = PathBuf::from("repo");
        let mut entry = Entry {
            running: true,
            ..Entry::default()
        };
        entry.answers.insert(Query::default(), None);
        cache.entries.lock().unwrap().insert(repo.clone(), entry);
        let flight = Flight {
            cache: Arc::clone(&cache),
            repo,
            generation: 0,
        };
        let pending = cache.pending_reads();
        assert!(pending.is_pending());
        let waiter = tokio::spawn(async move { pending.wait(Duration::from_secs(30)).await });
        std::thread::spawn(move || {
            flight.publish(vec![(Query::default(), Ok(None))]);
            drop(flight);
        })
        .join()
        .unwrap();
        assert!(waiter.await.unwrap());
        assert!(!cache.pending_reads().is_pending());
    }
}
