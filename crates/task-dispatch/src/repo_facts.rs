//! Derived repository facts, read on blocking workers with one flight per source path.
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::Instant,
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
        if !entry.running
            && (entry.started_tick != Some(tick)
                || entry
                    .requested
                    .iter()
                    .any(|q| entry.answers.get(q).is_none_or(Option::is_none)))
        {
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
}
