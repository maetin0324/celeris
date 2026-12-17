//! ADR 2026-12-13-tick-git-nfs-stall §20: WU の起動の用意（Task と WU の worktree、範囲の基点の snapshot）の git を tick の外で
//! 走らせる worker。`dispatcher` を使わない（`dispatcher` → ここ の一方向）。
//!
//! dispatch の入口（`Dispatcher::dispatch_one` の `WorkUnitFact::Workspace`・`ScopeEnv`）は store から仕事（[`WorkspaceJob`]・
//! [`ScopeJob`]）を決めてここに渡し、答えが無ければその WU をこの tick は見送る。答えが揃った後の入口が、今までと同じ判断
//! （用意の失敗は backoff、成功は起動）で進める。
mod scope;

pub(crate) use scope::scope_env;

/// ADR 2026-12-13-tick-git-nfs-stall §30: WU の検査の環境 `env` に範囲の基点（WU の snapshot。作らずに読む）を足す。検査の task の
/// blocking の thread が呼ぶ（tick の thread では呼ばない）。`(作業ツリー, Task の作業場所, WU id)` の作業ツリーが無ければ Task の
/// 作業場所で読む。snapshot があれば `CELERIS_WU_BASE` を snapshot の基点に置き換える（今までの tick の読みと同じ）。
pub(crate) fn check_scope_env(
    mut env: task_worker::scratch::CargoEnv,
    (work_dir, task_dir, wu_id): (Option<std::path::PathBuf>, std::path::PathBuf, String),
) -> std::io::Result<task_worker::scratch::CargoEnv> {
    let scope = scope_env(work_dir.as_deref().unwrap_or(&task_dir), &wu_id, false)?;
    if !scope.is_empty() {
        env.set
            .retain(|(k, _)| k != task_core::execution_plan::WU_BASE_ENV);
        env.set.extend(scope);
    }
    Ok(env)
}

use std::collections::HashMap;
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use task_core::WorkUnitRow;
use task_worker::{TaskRepo, TaskWorkspaces};

/// 走っている worker の log を warn に上げるまでの時間（§17・§18 と同じ閾値）。
const WU_PREPARE_WARN_AFTER: Duration = Duration::from_secs(600);

/// 使われなかった答えを捨てるまでの時間。捨てた答えは次の入口が作り直す（用意は冪等）。disk の待ちなどで WU の起動が
/// 延びている間に、作業場所が変わった古い答えを使い続けない。
const ANSWER_TTL: Duration = Duration::from_secs(600);

/// ADR-0074 D1.2: WU の run のために用意した作業場所。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct WorkUnitWorkspace {
    pub(crate) workspaces: TaskWorkspaces,
    pub(crate) branch: String,
    pub(crate) base: String,
    pub(crate) artifacts_dir: PathBuf,
}

/// ADR-0074「Phase F5-fix7 実装時の明確化」: WU の worktree を用意できなかった理由。
/// `permanent` は時間では直らないもの（依存先の成果が解決できない・Task ブランチが無い）で、1 回目で
/// WU を blocked にする。それ以外（git の錠・EBUSY・DB の一時的な失敗など）は
/// `MAX_WU_PREPARE_ATTEMPTS` 回までバックオフしてやり直し、使い切ったら blocked にする。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WuPrepareError {
    pub(crate) message: String,
    pub(crate) permanent: bool,
}

impl WuPrepareError {
    pub(crate) fn permanent(message: String) -> Self {
        WuPrepareError {
            message,
            permanent: true,
        }
    }

    pub(crate) fn transient(message: String) -> Self {
        WuPrepareError {
            message,
            permanent: false,
        }
    }
}

impl std::fmt::Display for WuPrepareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// WU の worktree を切る仕事（`Dispatcher::prepare_work_unit_workspace` が store から決めた入力。git は使わずに決まる）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct WorkspaceJob {
    pub(crate) task_id: String,
    pub(crate) wu_key: String,
    pub(crate) wu_base_commit: Option<String>,
    pub(crate) rebase_pending: bool,
    /// 同じ工程の依存先の WU（積み上げの基点）。
    pub(crate) intra_dep: Option<WorkUnitRow>,
    pub(crate) task_ws: TaskWorkspaces,
    pub(crate) branch_prefix: String,
}

/// 範囲の基点（`scope_env` の snapshot）を取る仕事。`workspaces` は WU の作業場所（無ければ Task の作業場所）、`dir` は
/// 作業場所が無いときの dir。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ScopeJob {
    pub(crate) wu_id: String,
    pub(crate) workspaces: Option<TaskWorkspaces>,
    pub(crate) dir: PathBuf,
}

/// worktree の用意の答え。
pub(crate) type WorkspaceAnswer = Result<Option<WorkUnitWorkspace>, WuPrepareError>;
/// 範囲の基点の答え（worker に渡す環境変数）。
pub(crate) type ScopeAnswer = Result<Vec<(String, String)>, WuPrepareError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Workspace,
    Scope,
}

#[derive(Debug, Clone, PartialEq)]
enum Job {
    Workspace(Box<WorkspaceJob>),
    Scope(ScopeJob),
}

#[derive(Debug, Clone)]
enum Answer {
    Workspace(WorkspaceAnswer),
    Scope(ScopeAnswer),
}

impl Answer {
    fn is_err(&self) -> bool {
        match self {
            Answer::Workspace(a) => a.is_err(),
            Answer::Scope(a) => a.is_err(),
        }
    }
}

#[derive(Debug)]
struct Flight {
    job: Job,
    started: Instant,
    worker: Option<JoinHandle<Answer>>,
    /// 回収した答えと回収した時刻。
    answer: Option<(Answer, Instant)>,
    /// 終わったが未回収の worker を [`WuPrepareRuns::pending`] が 1 回見た。
    seen_done: bool,
}

impl Flight {
    fn is_running(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }

    /// 終わった worker を回収する（panic は transient の失敗にする）。
    fn collect(&mut self, wu_id: &str, wait: bool) {
        let Some(worker) = self.worker.take_if(|w| wait || w.is_finished()) else {
            return;
        };
        let answer = worker.join().unwrap_or_else(|_| {
            tracing::warn!(work_unit_id = wu_id, "work unit prepare worker panicked");
            let failed = WuPrepareError::transient("the work unit prepare worker panicked".into());
            match self.job {
                Job::Workspace(_) => Answer::Workspace(Err(failed)),
                Job::Scope(_) => Answer::Scope(Err(failed)),
            }
        });
        self.answer = Some((answer, Instant::now()));
    }
}

/// WU ごとの起動の用意の worker（`ExecutionCoordination` の欄。プロセス内だけ）。WU と仕事の種類（worktree・範囲の基点）ごとに
/// 高々 1 本。
#[derive(Debug, Default)]
pub(crate) struct WuPrepareRuns {
    flights: HashMap<(String, Kind), Flight>,
}

impl WuPrepareRuns {
    /// WU の worktree の答え。揃っていれば返し（成功の答えは範囲の基点を使うまで残す。入口は tick ごとに worktree の fact から
    /// 集め直すため）、無ければ worker を起こして `None`（入口はこの WU を見送る）。`wait_here` は試験だけが `true` にする
    /// （`TestHooks::git_off_tick` が `false` のとき。起こした worker の終わりをその場で待つ）。本番は常に `false`。
    pub(crate) fn workspace(
        &mut self,
        wu_id: &str,
        job: WorkspaceJob,
        wait_here: bool,
    ) -> Option<WorkspaceAnswer> {
        match self.answer(wu_id, Job::Workspace(Box::new(job)), wait_here)? {
            Answer::Workspace(answer) => Some(answer),
            Answer::Scope(_) => None,
        }
    }

    /// 範囲の基点の答え。揃っていれば取り出し、同じ WU の worktree の答えも捨てる（用意を使い終えた。次に入口が来るときは
    /// 用意をやり直す）。無ければ worker を起こして `None`。
    pub(crate) fn scope(
        &mut self,
        wu_id: &str,
        job: ScopeJob,
        wait_here: bool,
    ) -> Option<ScopeAnswer> {
        let answer = match self.answer(wu_id, Job::Scope(job), wait_here)? {
            Answer::Scope(answer) => answer,
            Answer::Workspace(_) => return None,
        };
        self.flights.remove(&(wu_id.to_string(), Kind::Workspace));
        self.flights.remove(&(wu_id.to_string(), Kind::Scope));
        Some(answer)
    }

    fn answer(&mut self, wu_id: &str, job: Job, wait_here: bool) -> Option<Answer> {
        self.flights.retain(|_, f| {
            f.is_running()
                || f.answer
                    .as_ref()
                    .is_none_or(|(_, at)| at.elapsed() < ANSWER_TTL)
        });
        let kind = match job {
            Job::Workspace(_) => Kind::Workspace,
            Job::Scope(_) => Kind::Scope,
        };
        let key = (wu_id.to_string(), kind);
        if let Some(flight) = self.flights.get_mut(&key).filter(|f| f.job != job) {
            // 同じ WU の用意は同じ場所に書く（WU の worktree、範囲の基点の一時 index `celeris-wu-bases/<wu>/index`）。走っている
            // worker を表から外して 2 本目を起こすと、2 本が同じ index の `index.lock` を取り合って失敗し、続けば WU は
            // `prepare_failed` で止まる。走っている間は見送り、終わった後の入口が今の仕事でやり直す（ADR tick-git-nfs-stall §25 付記）。
            flight.collect(wu_id, wait_here);
            if flight.is_running() {
                tracing::debug!(
                    work_unit_id = wu_id,
                    ?kind,
                    "work unit prepare: the job changed; waiting for the running worker before preparing again"
                );
                return None;
            }
            tracing::debug!(
                work_unit_id = wu_id,
                ?kind,
                "work unit prepare: the job changed; preparing again"
            );
            self.flights.remove(&key);
        }
        if !self.flights.contains_key(&key) {
            self.start(key.clone(), job);
        }
        let flight = self.flights.get_mut(&key)?;
        flight.collect(wu_id, wait_here);
        if flight.is_running() {
            let running = flight.started.elapsed();
            let running_secs = running.as_secs();
            if running >= WU_PREPARE_WARN_AFTER {
                tracing::warn!(
                    work_unit_id = wu_id,
                    ?kind,
                    running_secs,
                    "work unit prepare still running"
                );
            } else {
                tracing::debug!(
                    work_unit_id = wu_id,
                    ?kind,
                    running_secs,
                    "work unit prepare still running"
                );
            }
            return None;
        }
        let (answer, _) = flight.answer.clone()?;
        if answer.is_err() {
            // 失敗は入口の backoff に渡し、次の試行は仕事をやり直す。
            self.flights.remove(&key);
        }
        Some(answer)
    }

    /// `job` を blocking worker（std の thread）で始める。
    fn start(&mut self, key: (String, Kind), job: Job) {
        let work = job.clone();
        let worker = std::thread::Builder::new()
            .name(format!("wu-prepare-{}", key.0))
            .spawn(move || match &work {
                Job::Workspace(job) => Answer::Workspace(prepare_workspace(job)),
                Job::Scope(job) => Answer::Scope(prepare_scope(job)),
            });
        match worker {
            Ok(worker) => {
                tracing::debug!(work_unit_id = %key.0, kind = ?key.1, "wu_prepare_pending; started off the tick");
                self.flights.insert(
                    key,
                    Flight {
                        job,
                        started: Instant::now(),
                        worker: Some(worker),
                        answer: None,
                        seen_done: false,
                    },
                );
            }
            Err(e) => {
                tracing::warn!(work_unit_id = %key.0, error = %e, "could not start the work unit prepare worker");
            }
        }
    }

    /// 次の tick の入口が読む答えを待っているか（`TickReport::offtick_pending`）: worker が走っている、または終わったが未回収で、
    /// それをまだ 1 回も報告していない。未回収の答えを報告するのは 1 回だけにする（admission がこの fact より前で止まり続ける WU の
    /// 答えは読まれないので、待ちの間ずっと pending にしない）。
    pub(crate) fn pending(&mut self) -> bool {
        let mut pending = false;
        for flight in self.flights.values_mut() {
            if flight.is_running() {
                pending = true;
            } else if flight.worker.is_some() && !flight.seen_done {
                flight.seen_done = true;
                pending = true;
            }
        }
        pending
    }

    /// 試験用: `wu_id` の worker の終わりを待って回収する（出来事待ち）。
    #[cfg(test)]
    pub(crate) fn join(&mut self, wu_id: &str) {
        for (key, flight) in &mut self.flights {
            if key.0 == wu_id {
                flight.collect(wu_id, true);
            }
        }
    }

    /// 試験用: `wu_id` の範囲の基点の worker が用意している仕事（表にあるもの）。
    #[cfg(test)]
    pub(crate) fn scope_job(&self, wu_id: &str) -> Option<&ScopeJob> {
        match &self.flights.get(&(wu_id.to_string(), Kind::Scope))?.job {
            Job::Scope(job) => Some(job),
            Job::Workspace(_) => None,
        }
    }

    /// 試験用: `wu_id` の worker が走っているか。
    #[cfg(test)]
    pub(crate) fn is_running(&self, wu_id: &str) -> bool {
        self.flights
            .iter()
            .any(|(key, f)| key.0 == wu_id && f.is_running())
    }
}

/// ADR-0074 D1.2（Phase F2b）: WU の run の worktree を用意する（冪等。worker の thread で走る）。
/// 基点は、既にブランチがあればそれを使い回し、無ければ同じ工程の依存先の WU ブランチの HEAD（積み上げ）か Task ブランチの
/// HEAD。依存先の WU ブランチが無ければ `integration::dependency_base`（F5-fix7: 依存先の記録した commit か Task ブランチの HEAD）。
fn prepare_workspace(job: &WorkspaceJob) -> WorkspaceAnswer {
    let ws = &job.task_ws;
    // Task の worktree（基点のブランチ）を先に用意する。
    for repo in &ws.repos {
        if let Some(wt) = &repo.worktree {
            wt.ensure_blocking().map_err(|e| {
                WuPrepareError::transient(format!("cannot prepare the task worktree: {e}"))
            })?;
        }
    }
    let task_id = &job.task_id;
    let branch = crate::integration::wu_branch(task_id, &job.wu_key);
    let wu_dir = crate::integration::wu_dir(&ws.task_dir, &job.wu_key);
    let mut repos = Vec::new();
    let mut first_base: Option<String> = None;
    for repo in &ws.repos {
        let Some(task_wt) = &repo.worktree else {
            continue;
        };
        // ADR 2026-10-20-replan-dep-change-wu-rebase D3: replan で同じ段の依存先が変わった WU は、旧い
        // WU ブランチを退避して worktree を外し、新しい起点（依存先の HEAD / Task ブランチの HEAD）から
        // 作り直す。範囲検査の snapshot は worktree の git dir の下にあるので一緒に作り直しになる（D4）。
        if job.rebase_pending {
            let wt_dir = wu_dir
                .join(task_worker::task_repos::REPOS_DIR_NAME)
                .join(&repo.name);
            let archived = crate::integration::archive_wu_branch(&repo.source, &wt_dir, &branch)
                .map_err(WuPrepareError::transient)?;
            if let Some((old_head, archived_branch)) = archived {
                tracing::info!(%task_id, work_unit = %job.wu_key, repo = %repo.name, %old_head, %archived_branch, "dependencies changed by replan; archived the work unit branch and rebuilding from the new base");
            }
        }
        let existing = crate::integration::rev_parse(&repo.source, &format!("refs/heads/{branch}"));
        let base = match (&existing, &job.intra_dep) {
            (Some(_), _) => job
                .wu_base_commit
                .clone()
                .or_else(|| existing.clone())
                .unwrap_or_default(),
            // ADR-0074「Phase F5-fix7 実装時の明確化」: 依存先の WU ブランチが無い（Task の worktree で
            // 走った repair / 統合 WU、ref が消えた）ときは、依存先の記録した commit か Task ブランチの
            // HEAD に倒す（`integration::dependency_base`）。解決できなければ時間では直らない。
            (None, Some(dep_row)) => crate::integration::dependency_base(
                &repo.source,
                task_id,
                dep_row,
                &task_wt.branch,
                &job.branch_prefix,
            )
            .map_err(WuPrepareError::permanent)?,
            (None, None) => crate::integration::rev_parse(
                &repo.source,
                &format!("refs/heads/{}", task_wt.branch),
            )
            .ok_or_else(|| {
                WuPrepareError::permanent(format!("task branch {} does not exist", task_wt.branch))
            })?,
        };
        let lwt = crate::integration::wu_worktree(
            &ws.task_dir,
            task_id,
            &job.wu_key,
            &repo.name,
            &repo.source,
            &base,
        );
        crate::integration::ensure_wu_worktree(&lwt).map_err(WuPrepareError::transient)?;
        first_base.get_or_insert(base);
        repos.push(TaskRepo::git(repo.name.clone(), lwt));
    }
    if repos.is_empty() {
        return Ok(None);
    }
    Ok(Some(WorkUnitWorkspace {
        workspaces: TaskWorkspaces {
            task_dir: wu_dir.clone(),
            repos,
        },
        branch,
        base: job
            .wu_base_commit
            .clone()
            .or(first_base)
            .unwrap_or_default(),
        artifacts_dir: wu_dir.join(task_core::artifacts::ARTIFACTS_DIR_NAME),
    }))
}

/// 作業場所の worktree を確かめ、worker が書く前の範囲の基点を取る（worker の thread で走る）。
fn prepare_scope(job: &ScopeJob) -> ScopeAnswer {
    if let Some(ws) = &job.workspaces {
        for repo in &ws.repos {
            if let Some(wt) = &repo.worktree {
                wt.ensure_blocking()
                    .map_err(|e| WuPrepareError::transient(e.to_string()))?;
            }
        }
    }
    // A shared repository's workspace symlink is installed by the
    // worker later; its source resolves to the same git directory.
    let cwd = job
        .workspaces
        .as_ref()
        .and_then(|ws| ws.repos.first())
        .map(|repo| {
            if repo.worktree.is_some() {
                repo.dir.as_path()
            } else {
                repo.source.as_path()
            }
        })
        .unwrap_or(&job.dir);
    scope_env(cwd, &job.wu_id, true).map_err(|e| WuPrepareError::transient(e.to_string()))
}
