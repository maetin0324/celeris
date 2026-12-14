//! ADR 2026-12-13-tick-git-nfs-stall §22: 統合の repair の WU（`integration-repair-N`）の run の完了処理が読む作業ツリーの事実
//! （`rev-parse`・`symbolic-ref`・`status`・`merge-base --is-ancestor`）を tick の外の worker（std の thread）で読む。`dispatcher` を
//! 使わない（`dispatcher` → ここ の一方向）。
//!
//! 完了処理は 2 段に分かれる。(1) 完了（run の終わり・WU の検査の後）を受けた入口が store から仕事（[`RepairJob`]）を決めてここに
//! 渡し、答えが無ければ何も書かずに返る（run は手元に残る）。worker は事実を読み終えて答えを置いた後に、同じ完了を送り直す。
//! (2) 送り直された完了の入口が答え（[`RepairFacts`]）を使い、今までと同じ判定（結果の信頼・打ち切りの fallback）で run の終わりを
//! 確定する。打ち切りの巻き戻し（[`rollback_integration_repair`]）は確定の段に残る（§22 の「残したもの」）。
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use task_core::TaskId;

/// 走っている worker の log を warn に上げるまでの時間（§17・§18・§20 と同じ閾値）。
const REPAIR_FINISH_WARN_AFTER: Duration = Duration::from_secs(600);

/// 使われなかった答えを捨てるまでの時間（送り直した完了が古い結果として捨てられた run の答えを残さない）。
const ANSWER_TTL: Duration = Duration::from_secs(600);

/// `git -C dir args` の標準出力（成功したときだけ）。上限なし: tick の外の worker と、確定の段に残した巻き戻しだけが使う。
pub(crate) fn repair_git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn in_rebase(dir: &Path) -> bool {
    ["rebase-merge", "rebase-apply"].iter().any(|part| {
        repair_git(dir, &["rev-parse", "--git-path", part]).is_some_and(|p| Path::new(&p).exists())
    })
}

/// Only move a repair branch when its original commit is in that branch's reflog and
/// there is no uncommitted work to discard. A failed abort/reset is a manual stop.
pub(crate) fn rollback_integration_repair(dir: &Path, branch: &str, before: &str) -> bool {
    let Some(current_branch) = repair_git(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"])
    else {
        return false;
    };
    if current_branch != branch
        || repair_git(dir, &["status", "--porcelain"]).as_deref() != Some("")
    {
        return false;
    }
    let Some(log) = repair_git(dir, &["reflog", "show", "--format=%H", branch]) else {
        return false;
    };
    if !log.lines().any(|sha| sha == before) {
        return false;
    }
    if in_rebase(dir) && repair_git(dir, &["rebase", "--abort"]).is_none() {
        return false;
    }
    repair_git(dir, &["reset", "--hard", before]).is_some()
        && repair_git(dir, &["rev-parse", "HEAD"]).as_deref() == Some(before)
        && repair_git(dir, &["status", "--porcelain"]).as_deref() == Some("")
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
}

/// worker が読んだ作業ツリーの事実。判定（[`RepairFacts::trusted`]・[`RepairFacts::exhaustion`]）は git を使わない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RepairFacts {
    job: RepairJob,
    present: bool,
    head: Option<String>,
    on_task_branch: bool,
    in_rebase: bool,
    clean: bool,
    preserves_before: bool,
    rebased_onto_target: bool,
}

impl RepairFacts {
    /// 作業ツリーを読む（worker の中で呼ぶ）。
    pub(crate) fn read(job: RepairJob) -> Self {
        let dir = job.dir.as_path();
        if !dir.is_dir() {
            return RepairFacts {
                job,
                present: false,
                head: None,
                on_task_branch: false,
                in_rebase: false,
                clean: false,
                preserves_before: false,
                rebased_onto_target: false,
            };
        }
        let symbolic = repair_git(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"]);
        RepairFacts {
            present: true,
            head: repair_git(dir, &["rev-parse", "HEAD"]),
            on_task_branch: symbolic.as_deref() == Some(job.branch.as_str()),
            in_rebase: in_rebase(dir),
            clean: repair_git(dir, &["status", "--porcelain"]).as_deref() == Some(""),
            preserves_before: repair_git(
                dir,
                &["merge-base", "--is-ancestor", &job.before, "HEAD"],
            )
            .is_some(),
            rebased_onto_target: repair_git(
                dir,
                &["merge-base", "--is-ancestor", &job.target, "HEAD"],
            )
            .is_some(),
            job,
        }
    }

    /// repair の結果を信じてよいか（作業ツリーが clean で task の branch にあり、rebase の途中でなく、repair の前の commit か取り込む
    /// 先を含む）。
    pub(crate) fn trusted(&self) -> bool {
        self.clean
            && self.on_task_branch
            && !self.in_rebase
            && (self.preserves_before || self.rebased_onto_target)
    }

    /// repair を打ち切るときの fallback と巻き戻した commit。作業ツリーが repair の前の commit のまま（clean・task の branch・rebase の
    /// 途中でない）なら git を使わずに fallback。そうでなければ確定の段で巻き戻す（[`rollback_integration_repair`]。上限なし）。
    /// 作業ツリーが無ければ人の確認に回す。
    pub(crate) fn exhaustion(&self) -> (bool, Option<String>) {
        if !self.present {
            return (false, None);
        }
        let before = self.job.before.as_str();
        if self.head.as_deref() == Some(before)
            && self.on_task_branch
            && !self.in_rebase
            && self.clean
        {
            return (true, None);
        }
        if rollback_integration_repair(&self.job.dir, &self.job.branch, before) {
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

type Answer = Arc<Mutex<Option<(RepairFacts, Instant)>>>;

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
    /// 終わったが未回収の worker を [`RepairFinishRuns::pending`] が 1 回見た。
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
#[derive(Debug)]
pub(crate) struct RepairFinishRuns {
    flights: HashMap<String, Flight>,
    /// 試験の既定（`TestHooks::git_off_tick` が `false`）: その場で読み、完了を送り直さない。本番は常に `false`。
    wait_here: bool,
}

impl Default for RepairFinishRuns {
    fn default() -> Self {
        RepairFinishRuns {
            flights: HashMap::new(),
            wait_here: cfg!(test),
        }
    }
}

impl RepairFinishRuns {
    /// `run_id` の `stage` の答えが揃っているか（揃っていれば入口は確定へ進む）。
    pub(crate) fn ready(&self, run_id: &str, stage: Stage) -> bool {
        self.flights
            .get(run_id)
            .is_some_and(|f| f.stage == stage && f.answered())
    }

    /// 入口の判断: `run_id` の `stage` の答えが揃っていれば `None`（確定へ進む）。試験の既定（`wait_here`）はその場で読んで `None`。
    /// それ以外は `Some(job)` を返し、呼び元が送り直す完了を添えて [`RepairFinishRuns::start`] を呼び、何も書かずに返る。
    pub(crate) fn needs_wait(
        &mut self,
        run_id: &str,
        task_id: TaskId,
        stage: Stage,
        job: RepairJob,
    ) -> Option<RepairJob> {
        if self.ready(run_id, stage) {
            return None;
        }
        if self.wait_here {
            self.start(run_id, task_id, stage, job, None);
            return None;
        }
        Some(job)
    }

    /// 試験用: `TestHooks::git_off_tick` の写し（`ExecutionCoordination::set_git_wait_here`）。
    #[cfg(test)]
    pub(crate) fn set_wait_here(&mut self, wait_here: bool) {
        self.wait_here = wait_here;
    }

    /// 揃った答えで repair の結果を信じてよいか（答えが無ければ `false`。作業場所が無い run と同じ）。
    pub(crate) fn trusted(&self, run_id: &str) -> bool {
        self.flights
            .get(run_id)
            .is_some_and(|f| lock(&f.answer).as_ref().is_some_and(|(a, _)| a.trusted()))
    }

    /// 確定の段が答えを取り出す（作業場所が無い run は `None`）。
    pub(crate) fn take(&mut self, run_id: &str) -> Option<RepairFacts> {
        let flight = self.flights.remove(run_id)?;
        let mut answer = lock(&flight.answer);
        answer.take().map(|(facts, _)| facts)
    }

    /// `job` を読む worker を起こす。`resend` は答えを置いた後に worker が呼ぶ（同じ完了を送り直す）。`None` は試験だけ
    /// （`TestHooks::git_off_tick` が `false`）: その場で読む。同じ run と段の worker が走っていれば起こさない。
    pub(crate) fn start(
        &mut self,
        run_id: &str,
        task_id: TaskId,
        stage: Stage,
        job: RepairJob,
        resend: Option<Box<dyn FnOnce() + Send>>,
    ) {
        self.flights.retain(|_, f| {
            f.is_running()
                || lock(&f.answer)
                    .as_ref()
                    .is_none_or(|(_, at)| at.elapsed() < ANSWER_TTL)
        });
        if let Some(f) = self.flights.get(run_id).filter(|f| f.is_running()) {
            tracing::debug!(%task_id, run_id, stage = ?f.stage, "integration repair finish read already running");
            return;
        }
        let answer: Answer = Arc::new(Mutex::new(None));
        let worker = match resend {
            None => {
                *lock(&answer) = Some((RepairFacts::read(job), Instant::now()));
                None
            }
            Some(resend) => {
                let slot = Arc::clone(&answer);
                let spawned = std::thread::Builder::new()
                    .name(format!("repair-finish-{task_id}"))
                    .spawn(move || {
                        let facts = RepairFacts::read(job);
                        *lock(&slot) = Some((facts, Instant::now()));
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

    /// 送り直す完了を待っているか（`TickReport::offtick_pending`）: worker が走っている、または終わったのを初めて見た tick。
    /// 走っている worker は tick ごとに `integration repair finish read still running` を出す（600 s 未満は debug、以上は warn）。
    pub(crate) fn pending(&mut self) -> bool {
        let mut pending = false;
        for (run_id, flight) in &mut self.flights {
            if flight.is_running() {
                let running = flight.started.elapsed();
                if running >= REPAIR_FINISH_WARN_AFTER {
                    tracing::warn!(task_id = %flight.task_id, run_id, running_secs = running.as_secs(), "integration repair finish read still running");
                } else {
                    tracing::debug!(task_id = %flight.task_id, run_id, running_secs = running.as_secs(), "integration repair finish read still running");
                }
                pending = true;
            } else if flight.worker.is_some() && !flight.seen_done {
                flight.seen_done = true;
                pending = true;
            }
        }
        pending
    }
}
