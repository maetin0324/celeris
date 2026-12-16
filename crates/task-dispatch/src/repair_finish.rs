//! ADR 2026-12-13-tick-git-nfs-stall §22: 統合の repair の WU（`integration-repair-N`）の run の完了処理が読む作業ツリーの事実
//! （`rev-parse`・`symbolic-ref`・`status`・`merge-base --is-ancestor`）を tick の外の worker（std の thread）で読む。`dispatcher` を
//! 使わない（`dispatcher` → ここ の一方向）。
//!
//! 完了処理は 2 段に分かれる。(1) 完了（run の終わり・WU の検査の後）を受けた入口が store から仕事（[`RepairJob`]）を決めてここに
//! 渡し、答えが無ければ何も書かずに返る（run は手元に残る）。worker は事実を読み終えて答えを置いた後に、同じ完了を送り直す。
//! (2) 送り直された完了の入口が答え（[`RepairFacts`]）を使い、今までと同じ判定（結果の信頼・打ち切りの fallback）で run の終わりを
//! 確定する。打ち切りの巻き戻し（[`rollback_integration_repair`]）は確定の段に残る（§22 の「残したもの」）。
//!
//! §25: ここの git は全て上限つきの起動（`task_ops::changes::git`。§16・§19 の切り離し）を通り、上限は [`RepairJob::limits`]
//! （本番は [`GIT_LIMITS`]）。上限に達した git は失敗として扱う: 読みは「作業ツリーが読めない」答え、巻き戻しは失敗（`false`）。
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use task_core::TaskId;
use task_ops::changes;

/// 走っている worker の log を warn に上げるまでの時間（§17・§18・§20 と同じ閾値）。
const REPAIR_FINISH_WARN_AFTER: Duration = Duration::from_secs(600);

/// 完了処理の git の待ち時間の上限（ADR §25）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GitLimits {
    /// 読み（`symbolic-ref`・`rev-parse`・`status`・`reflog`・`merge-base --is-ancestor`）。worker の読みと巻き戻しの前後の確かめ。
    pub(crate) read: Duration,
    /// 巻き戻しの書き込み（`rebase --abort`・`reset --hard`）。
    pub(crate) write: Duration,
}

/// 本番の上限: §19 の値（読みは `changes::GIT_TIMEOUT` 30 s、書き込みは `changes::GIT_WRITE_TIMEOUT` 300 s）。試験だけが
/// `TestHooks::repair_git_limits` で短い値を渡す（dispatcher の `clock::repair_git_limits`）。
pub(crate) const GIT_LIMITS: GitLimits = GitLimits {
    read: changes::GIT_TIMEOUT,
    write: changes::GIT_WRITE_TIMEOUT,
};

/// git が上限までに答えなかった（打ち切って SIGKILL を送り、返らなければ切り離した）か、起動できなかった。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NoAnswer;

/// `git -C dir args` を上限 `limit` で起こす。答えた git の標準出力（成功したときだけ `Some`。失敗の exit は `None`）か、答えが無い
/// （[`NoAnswer`]）。
fn repair_git(dir: &Path, args: &[&str], limit: Duration) -> Result<Option<String>, NoAnswer> {
    match changes::git(dir, args, limit) {
        Some(out) if !out.timed_out => Ok(out.ok.then(|| out.stdout.trim().to_string())),
        out => {
            tracing::warn!(dir = %dir.display(), command = %args.join(" "), limit_secs = limit.as_secs_f64(), started = out.is_some(), "integration repair git gave no answer within its limit; treated as a failure");
            Err(NoAnswer)
        }
    }
}

fn in_rebase(dir: &Path, limit: Duration) -> Result<bool, NoAnswer> {
    for part in ["rebase-merge", "rebase-apply"] {
        let path = repair_git(dir, &["rev-parse", "--git-path", part], limit)?;
        if path.is_some_and(|p| Path::new(&p).exists()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Only move a repair branch when its original commit is in that branch's reflog and
/// there is no uncommitted work to discard. A failed abort/reset is a manual stop, and so is
/// any git that gave no answer within `job.limits` (§25).
pub(crate) fn rollback_integration_repair(job: &RepairJob) -> bool {
    roll_back(job) == Ok(true)
}

fn roll_back(job: &RepairJob) -> Result<bool, NoAnswer> {
    let (dir, before, GitLimits { read, write }) =
        (job.dir.as_path(), job.before.as_str(), job.limits);
    let clean = || Ok(repair_git(dir, &["status", "--porcelain"], read)?.as_deref() == Some(""));
    let current_branch = repair_git(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"], read)?;
    if current_branch.as_deref() != Some(job.branch.as_str()) || !clean()? {
        return Ok(false);
    }
    let log = repair_git(dir, &["reflog", "show", "--format=%H", &job.branch], read)?;
    if !log.is_some_and(|log| log.lines().any(|sha| sha == before)) {
        return Ok(false);
    }
    if in_rebase(dir, read)? && repair_git(dir, &["rebase", "--abort"], write)?.is_none() {
        return Ok(false);
    }
    Ok(
        repair_git(dir, &["reset", "--hard", before], write)?.is_some()
            && repair_git(dir, &["rev-parse", "HEAD"], read)?.as_deref() == Some(before)
            && clean()?,
    )
}

/// 統合の repair の WU の run の完了処理が読む作業場所（`Dispatcher::repair_job` が store と作業場所から決める。git は使わない）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RepairJob {
    pub(crate) dir: PathBuf,
    pub(crate) branch: String,
    /// repair を始める前の task の branch の commit（`IntegrationRepairScheduled.before_sha`）。
    pub(crate) before: String,
    /// 取り込む先の commit（`IntegrationRepairScheduled.target_sha`）。
    pub(crate) target: String,
    /// 読みと巻き戻しの git の上限（§25。本番は [`GIT_LIMITS`]）。
    pub(crate) limits: GitLimits,
}

impl RepairJob {
    pub(crate) fn new(
        dir: PathBuf,
        branch: String,
        before: String,
        target: String,
        limits: GitLimits,
    ) -> Self {
        RepairJob {
            dir,
            branch,
            before,
            target,
            limits,
        }
    }
}

/// worker が読んだ作業ツリーの事実。判定（[`RepairFacts::trusted`]・[`RepairFacts::exhaustion`]）は巻き戻しの他に git を使わない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RepairFacts {
    job: RepairJob,
    /// 作業ツリーが無い、または読みの git が上限までに答えなかった（§25）なら `None`。
    tree: Option<TreeFacts>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TreeFacts {
    head: Option<String>,
    on_task_branch: bool,
    in_rebase: bool,
    clean: bool,
    preserves_before: bool,
    rebased_onto_target: bool,
}

impl TreeFacts {
    /// 作業ツリーを読む。どれか 1 本の git が上限までに答えなければ、残りの git を起こさずに [`NoAnswer`]。
    fn read(job: &RepairJob) -> Result<Self, NoAnswer> {
        let (dir, limit) = (job.dir.as_path(), job.limits.read);
        let is_ancestor = |sha: &str| {
            Ok(repair_git(dir, &["merge-base", "--is-ancestor", sha, "HEAD"], limit)?.is_some())
        };
        let symbolic = repair_git(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"], limit)?;
        Ok(TreeFacts {
            head: repair_git(dir, &["rev-parse", "HEAD"], limit)?,
            on_task_branch: symbolic.as_deref() == Some(job.branch.as_str()),
            in_rebase: in_rebase(dir, limit)?,
            clean: repair_git(dir, &["status", "--porcelain"], limit)?.as_deref() == Some(""),
            preserves_before: is_ancestor(&job.before)?,
            rebased_onto_target: is_ancestor(&job.target)?,
        })
    }
}

impl RepairFacts {
    /// 作業ツリーを読む（worker の中で呼ぶ）。読みの git が上限までに答えなければ、作業ツリーが無いのと同じ答え（§25）。
    pub(crate) fn read(job: RepairJob) -> Self {
        let tree = job
            .dir
            .is_dir()
            .then(|| TreeFacts::read(&job).ok())
            .flatten();
        RepairFacts { job, tree }
    }

    /// repair の結果を信じてよいか（作業ツリーが clean で task の branch にあり、rebase の途中でなく、repair の前の commit か取り込む
    /// 先を含む）。読めなかった作業ツリーは信じない。
    pub(crate) fn trusted(&self) -> bool {
        self.tree.as_ref().is_some_and(|t| {
            t.clean
                && t.on_task_branch
                && !t.in_rebase
                && (t.preserves_before || t.rebased_onto_target)
        })
    }

    /// repair を打ち切るときの fallback と巻き戻した commit。作業ツリーが repair の前の commit のまま（clean・task の branch・rebase の
    /// 途中でない）なら git を使わずに fallback。そうでなければ確定の段で巻き戻す（[`rollback_integration_repair`]。上限つき、§25）。
    /// 作業ツリーが無い・読めなかった（§25）なら git を起こさずに人の確認に回す。
    pub(crate) fn exhaustion(&self) -> (bool, Option<String>) {
        let Some(tree) = &self.tree else {
            return (false, None);
        };
        let before = self.job.before.as_str();
        if tree.head.as_deref() == Some(before)
            && tree.on_task_branch
            && !tree.in_rebase
            && tree.clean
        {
            return (true, None);
        }
        if rollback_integration_repair(&self.job) {
            (true, Some(before.to_string()))
        } else {
            (false, None)
        }
    }
}

/// どの完了の答えか。WU の検査の後の確定は、検査が作業ツリーに残したものも見るため読み直す（今までと同じ）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// run の終わり（`Completion::Worker`）。
    RunEnd,
    /// WU の検査の後（`Completion::WorkUnitChecks`）。
    AfterChecks,
}

type Answer = Arc<Mutex<Option<RepairFacts>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug)]
struct Flight {
    task_id: TaskId,
    stage: Stage,
    started: Instant,
    worker: Option<JoinHandle<()>>,
    answer: Answer,
    /// 終わった worker を [`RepairFinishRuns::pending`] が 1 回見た（送り直した完了は次の tick の `drain_completions` までに処理される）。
    seen_done: bool,
}

impl Flight {
    fn is_running(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }

    fn answered(&self) -> bool {
        lock(&self.answer).is_some()
    }
}

/// run ごとの完了処理の読みの worker と答え（`ExecutionCoordination` の欄。プロセス内だけ）。run と段ごとに高々 1 本。
#[derive(Debug, Default)]
pub(crate) struct RepairFinishRuns {
    flights: HashMap<String, Flight>,
}

impl RepairFinishRuns {
    /// `run_id` の `stage` の答えが揃っているか（揃っていれば入口は確定へ進む）。
    pub(crate) fn ready(&self, run_id: &str, stage: Stage) -> bool {
        self.flights
            .get(run_id)
            .is_some_and(|f| f.stage == stage && f.answered())
    }

    /// 入口の判断: `run_id` の `stage` の答えが揃っていれば `None`（確定へ進む）。`wait_here`（試験の既定。本番は常に `false`。
    /// §24: dispatcher の `git_wait_here` が `TestHooks::git_off_tick` から読んで渡す）はその場で読んで `None`。
    /// それ以外は `Some(job)` を返し、呼び元が送り直す完了を添えて [`RepairFinishRuns::start`] を呼び、何も書かずに返る。
    pub(crate) fn needs_wait(
        &mut self,
        run_id: &str,
        task_id: TaskId,
        stage: Stage,
        job: RepairJob,
        wait_here: bool,
    ) -> Option<RepairJob> {
        if self.ready(run_id, stage) {
            return None;
        }
        if wait_here {
            self.start(run_id, task_id, stage, job, None);
            return None;
        }
        Some(job)
    }

    /// 揃った答えで repair の結果を信じてよいか（答えが無ければ `false`。作業場所が無い run と同じ）。
    pub(crate) fn trusted(&self, run_id: &str) -> bool {
        self.flights
            .get(run_id)
            .is_some_and(|f| lock(&f.answer).as_ref().is_some_and(RepairFacts::trusted))
    }

    /// 確定の段が答えを取り出す（作業場所が無い run は `None`）。
    pub(crate) fn take(&mut self, run_id: &str) -> Option<RepairFacts> {
        let flight = self.flights.remove(run_id)?;
        let mut answer = lock(&flight.answer);
        answer.take()
    }

    /// `job` を読む worker を起こす。`resend` は答えを置いた後に worker が呼ぶ（同じ完了を送り直す）。`None` は試験だけ
    /// （[`RepairFinishRuns::needs_wait`] の `wait_here`）: その場で読む。同じ run と段の worker が走っていれば起こさない。
    pub(crate) fn start(
        &mut self,
        run_id: &str,
        task_id: TaskId,
        stage: Stage,
        job: RepairJob,
        resend: Option<Box<dyn FnOnce() + Send>>,
    ) {
        if let Some(f) = self.flights.get(run_id).filter(|f| f.is_running()) {
            tracing::debug!(%task_id, run_id, stage = ?f.stage, "integration repair finish read already running");
            return;
        }
        let answer: Answer = Arc::new(Mutex::new(None));
        let worker = match resend {
            None => {
                *lock(&answer) = Some(RepairFacts::read(job));
                None
            }
            Some(resend) => {
                let slot = Arc::clone(&answer);
                let spawned = std::thread::Builder::new()
                    .name(format!("repair-finish-{task_id}"))
                    .spawn(move || {
                        let facts = RepairFacts::read(job);
                        *lock(&slot) = Some(facts);
                        resend();
                    });
                match spawned {
                    Ok(worker) => Some(worker),
                    Err(e) => {
                        tracing::warn!(%task_id, run_id, error = %e, "could not start the integration repair finish read; the run stays in hand until its lease expires");
                        return;
                    }
                }
            }
        };
        tracing::debug!(%task_id, run_id, ?stage, "integration repair finish read started off the tick");
        self.flights.insert(
            run_id.to_string(),
            Flight {
                task_id,
                stage,
                started: Instant::now(),
                worker,
                answer,
                seen_done: false,
            },
        );
    }

    /// `task_id` の完了処理の読みを手元に持っているか（`ExecutionCoordination::holds_task`。孤児の回収の定義の 1.）。
    pub(crate) fn holds_task(&self, task_id: TaskId) -> bool {
        self.flights.values().any(|f| f.task_id == task_id)
    }

    /// `run_id` の完了処理の読み（走っている worker、または送り直した完了がまだ処理されていない答え）を手元に持っているか
    /// （`ProcessTable::holds_run`。lease の照合・手渡しの検査の引き継ぎ・result.json からの確定が同じ run を二重に確定しない）。
    pub(crate) fn holds_run(&self, run_id: &str) -> bool {
        self.flights.contains_key(run_id)
    }

    /// 完了処理の読みを手元に持つ run の数（[`RepairFinishRuns::holds_run`] が真の run。`ProcessTable::in_flight`）。
    pub(crate) fn in_flight(&self) -> usize {
        self.flights.len()
    }

    /// 送り直す完了を待っているか（`TickReport::offtick_pending`。tick ごとに `drain_completions` の後で呼ばれる）: worker が走って
    /// いる、または終わったのを初めて見た tick。走っている worker は tick ごとに `integration repair finish read still running` を出す
    /// （600 s 未満は debug、以上は warn）。確定が取り出さなかった答え（古い結果として捨てた run・検査へ進んだ run の `RunEnd` の答え・
    /// その場の読みの残り）は、送り直した完了を処理した後のここで外す（終わったのを見た次の tick。その場の読みはその tick）。
    pub(crate) fn pending(&mut self) -> bool {
        let mut pending = false;
        self.flights.retain(|run_id, flight| {
            if flight.is_running() {
                let running = flight.started.elapsed();
                if running >= REPAIR_FINISH_WARN_AFTER {
                    tracing::warn!(task_id = %flight.task_id, run_id, running_secs = running.as_secs(), "integration repair finish read still running");
                } else {
                    tracing::debug!(task_id = %flight.task_id, run_id, running_secs = running.as_secs(), "integration repair finish read still running");
                }
                pending = true;
                return true;
            }
            if flight.worker.is_some() && !flight.seen_done {
                flight.seen_done = true;
                pending = true;
                return true;
            }
            false
        });
        pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 確定が取り出さなかった答え（送り直した完了が古い結果として捨てられた run など）は、worker が終わったのを見た次の
    /// `pending`（送り直した完了を drain した後）で外れ、task と run を手元に持ち続けない（`holds_task` が孤児の回収を、
    /// `holds_run` が lease の照合を止め続けない）。`tick_git_stall_repair_finish_*` は答えを確定が取り出す経路だけを通るので
    /// 検出できない。
    #[test]
    fn untaken_answer_is_dropped_after_the_resend_was_drained() {
        let mut runs = RepairFinishRuns::default();
        let task_id = TaskId::new();
        let job = RepairJob {
            dir: PathBuf::from("/nonexistent/repair-finish-test"),
            branch: "b".into(),
            before: "a".into(),
            target: "c".into(),
            limits: GIT_LIMITS,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let resend: Box<dyn FnOnce() + Send> = Box::new(move || {
            let _ = tx.send(());
        });
        runs.start("run-1", task_id, Stage::RunEnd, job, Some(resend));
        rx.recv().expect("the worker resends the completion");
        // 送り直しの後に worker の閉包が返る（出来事待ち。1 ms ずつ、上限 5 s）。
        for _ in 0..5000 {
            if !runs.flights.get("run-1").is_some_and(Flight::is_running) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(runs.ready("run-1", Stage::RunEnd));
        assert!(runs.holds_run("run-1") && runs.holds_task(task_id));
        assert!(
            runs.pending(),
            "the tick that first sees the finished worker still waits for the resend"
        );
        assert!(runs.holds_run("run-1") && runs.holds_task(task_id));
        assert_eq!(runs.in_flight(), 1);
        assert!(!runs.pending());
        assert!(!runs.holds_run("run-1") && !runs.holds_task(task_id));
        assert_eq!(runs.in_flight(), 0);
    }
}
