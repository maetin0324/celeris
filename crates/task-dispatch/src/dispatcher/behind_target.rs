//! ADR-0118 / ADR-0130 D4: the local Git worktrees the review sync of a task rebases (the target ref
//! of a repo is `crate::pre_review_sync::review_target`, which the review sync worker also uses;
//! ADR 2026-12-13-tick-git-nfs-stall §18). The entries in `review_spawn.rs` read the repo's default
//! branch and the branch prefix and record the behind measurement (ADR 2026-11-18
//! dispatcher-store-access-pilot).

use std::path::PathBuf;

use task_core::{RepoId, Task};
use task_worker::TaskWorkspaces;

/// `(repo, worktree, source)` of every repo of `task` whose local Git worktree exists. Remote /
/// projectless / non-Git workspaces have none (behind stays `null`).
pub(super) fn sync_sites(task: &Task, ws: &TaskWorkspaces) -> Vec<(RepoId, PathBuf, PathBuf)> {
    let mut sites = Vec::new();
    for repo in &ws.repos {
        let Some(worktree) = repo.worktree.as_ref().filter(|w| w.dir.is_dir()) else {
            continue;
        };
        if let Some(reference) = task.repos.iter().find(|r| r.name == repo.name) {
            sites.push((reference.repo_id, worktree.dir.clone(), repo.source.clone()));
        }
    }
    sites
}
