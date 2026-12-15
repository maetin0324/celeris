//! ADR 2026-12-13-tick-git-nfs-stall §23: 評価 run の起動の worktree（`git worktree add --detach`）を tick の外の worker で
//! 用意する（trace (d) の #15）。
//!
//! 評価 run の入口（`Dispatcher::start_eval_trial`。tick の段 `tick_eval_trials`）は、試行ごとの答えが無ければ worker を起こして
//! 試行を `queued` に戻し（起動の見送り）、答えが揃った後の tick が今までと同じ admission・route の判断で評価 run を起こす。
//! worker と答えは `crate::offtick_answers`（process の中だけ。`HostMaintenance` の欄）。この module は `dispatcher` を使わない。

use std::path::PathBuf;

use task_core::routing_eval_trial::EvalUnstartedUpdate;
use task_core::store::SqliteStore;
use task_ops::changes;

use crate::offtick_answers::{OffTickAnswers, OffTickJob};

/// 試行（trial id）ごとの worktree の用意の worker と答え。
pub(crate) type EvalWorktreePreps = OffTickAnswers<String, EvalWorktreeJob>;

/// claim した試行を起こさずに `queued` に戻す（起動の見送り）。`prepared_worktree` は tick の外で用意している作業ツリーの場所で、
/// 同じ更新で行に書く（`None` は行の場所を変えない）。用意の間に試行が終端になっても、回復の走査が行の場所から片付ける。
pub(crate) fn requeue(store: &SqliteStore, trial_id: &str, prepared_worktree: Option<&str>) {
    let update = EvalUnstartedUpdate::Requeue { prepared_worktree };
    if let Err(e) = store.eval_trial_update_unstarted(trial_id, update) {
        tracing::warn!(%trial_id, error = %e, "eval trials: unclaim failed");
    }
}

/// 1 つの試行の worktree の用意の仕事。仕事が変われば（実効の root が変わったなど）答えを捨ててやり直す。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EvalWorktreeJob {
    pub(crate) repo: PathBuf,
    pub(crate) base_commit: String,
    pub(crate) worktree: PathBuf,
    pub(crate) artifacts: PathBuf,
}

impl OffTickJob for EvalWorktreeJob {
    const WHAT: &'static str = "eval-worktree";
    type Answer = Result<(), String>;

    /// 成果物の dir を作り、`git worktree add --detach <worktree> <base_commit>` を上限つき（`GIT_WRITE_TIMEOUT`）で起こす。
    /// 試行は `queued` のまま（まだ評価 run を起こしていない）なので、前の用意（daemon の入れ替え・捨てた答え）が残した
    /// worktree は消して作り直す（`worktree prune` で登録も掃く）。
    fn run(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.artifacts).map_err(|e| format!("artifacts dir: {e}"))?;
        if self.worktree.exists() {
            std::fs::remove_dir_all(&self.worktree)
                .map_err(|e| format!("stale eval worktree {}: {e}", self.worktree.display()))?;
            let _ = changes::git(
                &self.repo,
                &["worktree", "prune"],
                changes::GIT_WRITE_TIMEOUT,
            );
        }
        let worktree = self.worktree.to_string_lossy();
        let args = ["worktree", "add", "--detach", &worktree, &self.base_commit];
        let out = changes::git(&self.repo, &args, changes::GIT_WRITE_TIMEOUT)
            .ok_or("git worktree add: cannot run git")?;
        if out.timed_out {
            return Err(format!(
                "git worktree add timed out after {} s (ADR 2026-12-13-tick-git-nfs-stall §23)",
                changes::GIT_WRITE_TIMEOUT.as_secs()
            ));
        }
        if !out.ok {
            return Err(format!(
                "git worktree add failed (exit {:?}): {}",
                out.code,
                out.stderr.trim()
            ));
        }
        Ok(())
    }
}
