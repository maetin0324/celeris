//! ADR 2026-12-13-tick-git-nfs-stall §23: 評価 run の起動の worktree（`git worktree add --detach`）を tick の外の worker で
//! 用意する（trace (d) の #15）。
//!
//! 評価 run の入口（`Dispatcher::start_eval_trial`。tick の段 `tick_eval_trials`）は、試行ごとの答えが無ければ worker を起こして
//! 試行を `queued` に戻し（起動の見送り）、答えが揃った後の tick が今までと同じ admission・route の判断で評価 run を起こす。
//! worker と答えは `crate::offtick_answers`（process の中だけ。`HostMaintenance` の欄）。この module は `dispatcher` を使わない。
//!
//! §26: worker は試行の dir に用意の印（[`owner_mark`]）を置き、別の用意（live handoff の旧い daemon の worker と、その後も残る
//! git の子）が生きている間はその場所に触らずに「待つ」（[`Prepared::Waiting`]）と答える。

mod owner_mark;

use std::path::PathBuf;

use task_core::routing_eval_trial::{EvalTrial, EvalUnstartedUpdate};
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

/// 用意の答え（`OffTickAnswers::take_or_start`）を起動の判断に畳む。答えが無い（worker が走っている）か別の instance の用意が
/// 生きている（§26 の [`Prepared::Waiting`]）なら、行に場所（`trial.worktree_path`）を書いて試行を `queued` に戻し `Ok(false)`
/// （attempts を消費しない。後の tick がやり直す）。用意できたら `Ok(true)`、用意の失敗は `Err`（呼び出し元が試行を `error` にする）。
pub(crate) fn settle(
    store: &SqliteStore,
    trial: &EvalTrial,
    answer: Option<Result<Result<Prepared, String>, String>>,
) -> Result<bool, String> {
    let why = match answer {
        None => "being prepared off the tick".to_string(),
        Some(Ok(Ok(Prepared::Waiting(why)))) => why,
        Some(Ok(Ok(Prepared::Ready))) => return Ok(true),
        Some(Err(e) | Ok(Err(e))) => return Err(e),
    };
    tracing::debug!(trial_id = %trial.trial_id, %why, "eval trial: waiting for its work tree");
    requeue(store, &trial.trial_id, trial.worktree_path.as_deref());
    Ok(false)
}

/// 1 つの試行の worktree の用意の仕事。仕事が変われば（実効の root が変わったなど）答えを捨ててやり直す。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EvalWorktreeJob {
    pub(crate) repo: PathBuf,
    pub(crate) base_commit: String,
    pub(crate) worktree: PathBuf,
    pub(crate) artifacts: PathBuf,
    /// 用意する daemon の instance id（用意の印に書く。§26）。
    pub(crate) instance_id: String,
}

/// 用意の答え（`Err` は用意の失敗で、試行は `error` になる）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Prepared {
    /// 作業ツリーができた。
    Ready,
    /// 別の用意（印の持ち主）が生きている。場所に触っていない。試行は `queued` に戻し、後の tick がやり直す。文は理由。
    Waiting(String),
}

impl OffTickJob for EvalWorktreeJob {
    const WHAT: &'static str = "eval-worktree";
    type Answer = Result<Prepared, String>;

    /// 成果物の dir を作り、試行の dir の用意の印を取ってから（§26。取れなければ `Waiting`、待ちの上限を過ぎたら `Err`）、
    /// `git worktree add --detach <worktree> <base_commit>` を上限つき（`GIT_WRITE_TIMEOUT`）で起こす。
    /// 試行は `queued` のまま（まだ評価 run を起こしていない）なので、前の用意（daemon の入れ替え・捨てた答え）が残した
    /// worktree は消して作り直す（`worktree prune` で登録も掃く）。印には起こした git の pid を書き、git が全て返ったら消す。
    fn run(&self) -> Result<Prepared, String> {
        std::fs::create_dir_all(&self.artifacts).map_err(|e| format!("artifacts dir: {e}"))?;
        let dir = self
            .worktree
            .parent()
            .ok_or_else(|| format!("eval worktree {} has no parent", self.worktree.display()))?;
        let mut mark =
            match owner_mark::Held::take(dir, &self.instance_id, &owner_mark::os_liveness()) {
                Ok(mark) => mark,
                Err(owner_mark::Busy::Wait(why)) => return Ok(Prepared::Waiting(why)),
                Err(owner_mark::Busy::Expired(why)) => return Err(why),
            };
        let (result, cut_off) = self.add_worktree(&mut mark);
        mark.release(cut_off);
        result.map(|()| Prepared::Ready)
    }
}

impl EvalWorktreeJob {
    /// 印を取った後の用意（前の作業ツリーの削除と `worktree prune`、`worktree add`）。起こした git の pid は印に書く。2 つ目の値は
    /// 打ち切った git があったか（切り離した git が残りうるので、印を消さない）。
    fn add_worktree(&self, mark: &mut owner_mark::Held) -> (Result<(), String>, bool) {
        let mut record = |pid: u32| mark.record_git(pid);
        let mut cut_off = false;
        if self.worktree.exists() {
            if let Err(e) = std::fs::remove_dir_all(&self.worktree) {
                let why = format!("stale eval worktree {}: {e}", self.worktree.display());
                return (Err(why), cut_off);
            }
            let prune = changes::git_reporting_pid(
                &self.repo,
                &["worktree", "prune"],
                changes::GIT_WRITE_TIMEOUT,
                &mut record,
            );
            cut_off = prune.is_some_and(|o| o.timed_out);
        }
        let worktree = self.worktree.to_string_lossy();
        let args = ["worktree", "add", "--detach", &worktree, &self.base_commit];
        let Some(out) =
            changes::git_reporting_pid(&self.repo, &args, changes::GIT_WRITE_TIMEOUT, &mut record)
        else {
            return (Err("git worktree add: cannot run git".into()), cut_off);
        };
        if out.timed_out {
            let why = format!(
                "git worktree add timed out after {} s (ADR 2026-12-13-tick-git-nfs-stall §23)",
                changes::GIT_WRITE_TIMEOUT.as_secs()
            );
            return (Err(why), true);
        }
        if !out.ok {
            let why = format!(
                "git worktree add failed (exit {:?}): {}",
                out.code,
                out.stderr.trim()
            );
            return (Err(why), cut_off);
        }
        (Ok(()), cut_off)
    }
}
