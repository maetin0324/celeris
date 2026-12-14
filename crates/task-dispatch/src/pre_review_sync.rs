//! ADR 2026-12-13-tick-git-nfs-stall §18: review の起動の前の target 同期（ADR-0118・ADR-0130 D4・ADR-0120 付記・
//! ADR-0079 D6 の木の子の commit）の git を tick の外の blocking worker で走らせる。
//!
//! tick（`Dispatcher::spawn_review`）は store と marker から同期する repo（[`ReviewSyncJob`]）を決め、git をこの worker に
//! 渡して `Ok(false)`（review は見送り。task は reviewing のまま、次の tick の `recover_reviews` がまた入口を呼ぶ）で返る。
//! worker は task の review の錠を git が終わるまで持つので、走っている間の入口は錠で見送る。終わった後の入口が読み
//! （[`RepoSyncReading`]）を受け取り、今までと同じ判断（events・delivery・review の起動）をする。
//!
//! 状態はプロセス内だけ（[`ReviewSyncRuns`]）。daemon が途中で終わると読みは失われ、次の daemon の入口が同期をやり直す。
//! この module は `dispatcher` を使わない（`dispatcher` → ここ の一方向。deps.cycle を広げない）。

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use task_core::{Event, RepoId, SqliteStore, StoreError, Task, TaskId};
use task_ops::behind_target::{BehindMeasure, measure_behind_target, record_behind_measure};
use task_ops::changes::SyncOutcome;
use task_worker::TaskWorkspaces;
use time::OffsetDateTime;

/// 走っている worker の log を debug から warn に上げる経過時間（片付けの worker と同じ 600 s。ADR §17）。
const REVIEW_SYNC_WARN_AFTER: Duration = Duration::from_secs(600);

/// Review sync target ref of one repo: the parent task branch for a tree child (`parent`), otherwise
/// the repo's default branch. `None` when the default branch cannot be resolved
/// (ADR 2026-10-11-stranded-done-branches F1): the repo is left out of the review sync.
/// Reads Git only when `parent` and `configured_default` are both `None`.
pub(crate) fn review_target(
    parent: Option<String>,
    configured_default: Option<&str>,
    source: &Path,
) -> Option<String> {
    let target = match parent {
        Some(parent) => parent,
        None => match task_ops::changes::resolve_default_branch(source, configured_default) {
            Ok(branch) => branch,
            Err(error) => {
                tracing::warn!(source = %source.display(), %error, "review sync target skipped");
                return None;
            }
        },
    };
    Some(format!("refs/heads/{target}"))
}

/// The inputs of `review_target` without Git (ADR-0118): the parent branch of a tree child, otherwise the repo's
/// configured default branch.
pub(crate) fn target_spec(
    store: &SqliteStore,
    branch_prefix: &str,
    task: &Task,
    repo_id: RepoId,
) -> Result<(Option<String>, Option<String>), StoreError> {
    let parent = task_core::tree::parent_branch(task, branch_prefix);
    let configured = match parent {
        Some(_) => None,
        None => store.repo_get(repo_id)?.and_then(|r| r.default_branch),
    };
    Ok((parent, configured))
}

/// ADR-0120 付記（fallback の解除）: `repo_id` の最新の IntegrationRepair 記録が
/// `IntegrationRepairExhausted{fallback:true}` なら、そのとき review した未同期 HEAD
/// （rollback したならその SHA、しなければ `before_sha`）。新しい `IntegrationRepairScheduled` が
/// 後にあれば `None`。
fn fallback_head(events: &[(u64, Event)], repo_id: RepoId) -> Option<&str> {
    events.iter().rev().find_map(|(_, e)| match e {
        Event::IntegrationRepairExhausted {
            repo_id: exhausted_repo,
            fallback,
            before_sha,
            rollback_to_sha,
            ..
        } if *exhausted_repo == repo_id => {
            Some(fallback.then(|| rollback_to_sha.as_deref().unwrap_or(before_sha.as_str())))
        }
        Event::IntegrationRepairScheduled {
            repo_id: scheduled_repo,
            ..
        } if *scheduled_repo == repo_id => Some(None),
        _ => None,
    })?
}

/// review の入口の git の仕事（木の子の commit と、同期する repo）を store・events・marker の読みから作る（git は読まない）。
/// `target_spec` は [`target_spec`]。
pub(crate) fn job<E>(
    task: &Task,
    run_id: &str,
    remote_workspace: bool,
    workspaces: Option<TaskWorkspaces>,
    events: &[(u64, Event)],
    mut target_spec: impl FnMut(RepoId) -> Result<(Option<String>, Option<String>), E>,
) -> Result<ReviewSyncJob, E> {
    let child_commit = workspaces
        .as_ref()
        .filter(|_| task_core::tree::is_tree_child(task))
        .map(|ws| ChildCommit {
            child: task.id,
            title: task.title.clone(),
            worktrees: ws
                .repos
                .iter()
                .filter_map(|r| {
                    r.worktree
                        .as_ref()
                        .map(|wt| (r.name.clone(), wt.dir.clone()))
                })
                .collect(),
        })
        .filter(|c| !c.worktrees.is_empty());
    let mut sites = Vec::new();
    // Projectless worktrees (no registered repo) have no RepoId for the durable candidate event;
    // they keep their review/integration semantics without a sync until they are registered.
    if let Some(ws) = workspaces.filter(|_| !remote_workspace && !task.repos.is_empty()) {
        for repo in ws.repos {
            let Some(worktree) = repo.worktree else {
                continue;
            };
            let Some(reference) = task.repos.iter().find(|r| r.name == repo.name) else {
                continue;
            };
            let (parent, configured_default) = target_spec(reference.repo_id)?;
            sites.push(ReviewSyncSite {
                repo_id: reference.repo_id,
                name: repo.name,
                dir: worktree.dir,
                branch: worktree.branch,
                source: repo.source,
                parent,
                configured_default,
                fallback_head: fallback_head(events, reference.repo_id).map(str::to_owned),
            });
        }
    }
    Ok(ReviewSyncJob {
        run_id: run_id.to_string(),
        child_commit,
        sites,
    })
}

/// ADR-0130 D4: record the behind measurements the worker took before and after the sync (at the entry's `now`).
/// Never fails the caller.
pub(crate) fn record_behind(
    store: &SqliteStore,
    task_id: TaskId,
    repo_id: RepoId,
    target_ref: &str,
    measures: [BehindMeasure; 2],
    now: OffsetDateTime,
) {
    for measure in measures {
        if let Err(error) = record_behind_measure(store, task_id, repo_id, target_ref, measure, now)
        {
            tracing::warn!(%task_id, %target_ref, %error, "behind target observation failed");
        }
    }
}

/// 失敗した同期のうち、`rebase --abort`（`merge --abort`）が効かず作業ツリーが元に戻っていないもの
/// （ADR-0120。review を止め、`IntegrationRepairExhausted{AbortFailed}` を残す）。
pub(crate) fn abort_failed(detail: &str) -> bool {
    detail.contains("rebase --abort") || detail.contains("元の HEAD")
}

/// 同期する 1 repo（tick が store と marker から決める。git は読まない）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReviewSyncSite {
    pub repo_id: RepoId,
    pub name: String,
    /// task の worktree。
    pub dir: PathBuf,
    /// worktree の branch の名前（`refs/heads/` を付けない）。
    pub branch: String,
    /// 登録 repo（既定 branch を読む場所）。
    pub source: PathBuf,
    /// 木の子の親 branch（あれば target はこれで、既定 branch を読まない）。
    pub parent: Option<String>,
    /// repo に設定された既定 branch の名前。
    pub configured_default: Option<String>,
    /// ADR-0120 付記: 統合の修理を使い切って未同期で review した HEAD（events から）。
    pub fallback_head: Option<String>,
}

/// 木の子の残りの変更の commit（ADR-0079 D6。同期の前に、worktree のある全 repo で）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChildCommit {
    pub child: TaskId,
    pub title: String,
    /// `(repo の名前, worktree)`。
    pub worktrees: Vec<(String, PathBuf)>,
}

/// 1 回の review の入口が worker に渡す仕事。入口ごとに作り直し、走らせた時の仕事と違えば（run・repo・fallback の変化）
/// 読みを捨てて同期をやり直す。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReviewSyncJob {
    pub run_id: String,
    pub child_commit: Option<ChildCommit>,
    pub sites: Vec<ReviewSyncSite>,
}

impl ReviewSyncJob {
    /// git を伴う仕事が無い（同期する repo も木の子の commit も無い）。
    fn is_empty(&self) -> bool {
        self.child_commit.is_none() && self.sites.is_empty()
    }
}

/// 1 repo の読み（[`ReviewSyncSite`] と同じ順）。
#[derive(Debug)]
pub(crate) enum RepoSyncReading {
    /// worktree が無い・target を決められない。同期から外す（今までの `continue`）。
    Skipped,
    /// ADR-0120 付記: fallback の HEAD のままで target を含まない。同期しない。
    FallbackKept,
    /// 同期した（結果は成功とは限らない）。
    Synced(Box<SyncedRepo>),
}

/// 同期した repo の git の読み。入口はこれだけを使い、git を読み直さない。
#[derive(Debug)]
pub(crate) struct SyncedRepo {
    pub target_ref: String,
    /// fallback を解いて同期へ戻った理由（fallback の HEAD があった時だけ）。
    pub fallback_released: Option<String>,
    /// ADR-0130 D4: 同期の前と後の behind。
    pub behind_before: BehindMeasure,
    pub behind_after: BehindMeasure,
    /// 同期の前の HEAD。
    pub pre_sync_head: Option<String>,
    pub outcome: SyncOutcome,
    /// 同期の後の HEAD（衝突で abort した後の HEAD）。
    pub head_after: Option<String>,
    /// 同期の後の target（同期の間に進んだかの判定と、abort の失敗の記録に使う）。
    pub target_after: Option<String>,
}

impl SyncedRepo {
    /// 入口がこの repo で review を止めうる（後の repo を同期しない。今までの入口が `return` しうる場所と同じ）:
    /// 衝突（統合の修理を起こす）・abort の失敗・同期の間の target の進み。
    fn halts(&self) -> bool {
        match &self.outcome {
            SyncOutcome::Conflict { .. } => true,
            SyncOutcome::Failed { detail } => abort_failed(detail),
            SyncOutcome::UpToDate { target_sha, .. } | SyncOutcome::Rebased { target_sha, .. } => {
                self.target_after.as_deref() != Some(target_sha.as_str())
            }
            SyncOutcome::Dirty => false,
        }
    }
}

/// worker の本体: 木の子の commit、repo ごとの fallback の判定・behind・同期・後の読み。入口が review を止めうる repo で止める。
pub(crate) fn run_review_sync(job: &ReviewSyncJob) -> Vec<RepoSyncReading> {
    if let Some(commit) = &job.child_commit {
        for (repo, dir) in &commit.worktrees {
            if dir.is_dir() {
                let _ = crate::integration::commit_child_worktree(
                    dir,
                    commit.child,
                    &commit.title,
                    repo,
                );
            }
        }
    }
    let mut readings = Vec::with_capacity(job.sites.len());
    for site in &job.sites {
        let reading = read_site(site);
        let halts = matches!(&reading, RepoSyncReading::Synced(s) if s.halts());
        readings.push(reading);
        if halts {
            break;
        }
    }
    readings
}

fn read_site(site: &ReviewSyncSite) -> RepoSyncReading {
    if !site.dir.is_dir() {
        return RepoSyncReading::Skipped;
    }
    let Some(target_ref) = review_target(
        site.parent.clone(),
        site.configured_default.as_deref(),
        &site.source,
    ) else {
        return RepoSyncReading::Skipped;
    };
    let dir = &site.dir;
    let mut fallback_released = None;
    if let Some(fallback_head) = &site.fallback_head {
        let head = crate::integration::rev_parse(dir, "HEAD");
        let target_contained = crate::integration::rev_parse(dir, &target_ref)
            .is_some_and(|t| crate::integration::is_ancestor(dir, &t, "HEAD"));
        if head.as_deref() == Some(fallback_head.as_str()) && !target_contained {
            return RepoSyncReading::FallbackKept;
        }
        fallback_released = Some(if target_contained {
            format!("{target_ref} is an ancestor of HEAD")
        } else {
            format!(
                "HEAD moved from {fallback_head} to {}",
                head.as_deref().unwrap_or("?")
            )
        });
    }
    let behind_before = measure_behind_target(dir, "HEAD", &target_ref);
    let pre_sync_head = crate::integration::rev_parse(dir, "HEAD");
    let outcome = task_ops::changes::sync_onto_target(dir, &target_ref);
    let behind_after = measure_behind_target(dir, "HEAD", &target_ref);
    let head_after = crate::integration::rev_parse(dir, "HEAD");
    let target_after = crate::integration::rev_parse(dir, &target_ref);
    RepoSyncReading::Synced(Box::new(SyncedRepo {
        target_ref,
        fallback_released,
        behind_before,
        behind_after,
        pre_sync_head,
        outcome,
        head_after,
        target_after,
    }))
}

/// 1 task の同期の worker（走っている間は `worker`、終わって回収したら `readings`）。
#[derive(Debug)]
struct Flight {
    job: ReviewSyncJob,
    started: Instant,
    worker: Option<JoinHandle<Vec<RepoSyncReading>>>,
    readings: Option<Vec<RepoSyncReading>>,
}

impl Flight {
    fn is_running(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }

    /// 終わった worker を回収する（panic なら読みを空にして warn。入口は読みの足りない repo を同期し直す）。
    fn collect(&mut self, task_id: TaskId) {
        if let Some(worker) = self.worker.take_if(|w| w.is_finished()) {
            self.readings = Some(worker.join().unwrap_or_else(|_| {
                tracing::warn!(%task_id, "review target sync worker panicked");
                Vec::new()
            }));
        }
    }
}

/// 入口が見る worker の状態。
#[derive(Debug)]
enum ReviewSyncPoll {
    /// 同じ仕事の読みが揃った（取り出した）。
    Ready(Vec<RepoSyncReading>),
    /// 同じ仕事の worker が走っている。
    Running,
    /// worker も読みも無い（仕事が変わった読みは捨てた）。
    Absent,
}

/// task ごとの review の同期の worker（`ExecutionCoordination` の欄。プロセス内だけ）。task ごとに高々 1 本。
#[derive(Debug, Default)]
pub(crate) struct ReviewSyncRuns {
    flights: HashMap<TaskId, Flight>,
}

impl ReviewSyncRuns {
    /// `task_id` の `job` の読み。走っていれば経過秒数を log に出して `Running`。
    fn poll(&mut self, task_id: TaskId, job: &ReviewSyncJob) -> ReviewSyncPoll {
        let Some(flight) = self.flights.get_mut(&task_id) else {
            return ReviewSyncPoll::Absent;
        };
        if flight.job != *job {
            tracing::debug!(%task_id, "review target sync: the job changed; syncing again");
            self.flights.remove(&task_id);
            return ReviewSyncPoll::Absent;
        }
        flight.collect(task_id);
        if self.report_running(task_id) {
            return ReviewSyncPoll::Running;
        }
        match self.flights.remove(&task_id).and_then(|f| f.readings) {
            Some(readings) => ReviewSyncPoll::Ready(readings),
            None => ReviewSyncPoll::Absent,
        }
    }

    /// 入口が使う `job` の読み（git の仕事が無ければ空）。揃っていれば取り出し、無ければ worker を起こして `None`（入口は見送り、task は reviewing の
    /// まま）。tick は worker の git を待たない。`wait_here` は試験だけが `true` にする（`TestHooks::review_sync_off_tick` が
    /// `false` のとき。起こした worker の終わりをその場で待ち、review の起動を同じ入口に揃える）。本番は常に `false`。
    pub(crate) fn readings(
        &mut self,
        task_id: TaskId,
        job: &ReviewSyncJob,
        review_lock: &Arc<File>,
        wait_here: bool,
    ) -> Option<Vec<RepoSyncReading>> {
        if job.is_empty() {
            return Some(Vec::new());
        }
        match self.poll(task_id, job) {
            ReviewSyncPoll::Ready(readings) => return Some(readings),
            ReviewSyncPoll::Running => return None,
            ReviewSyncPoll::Absent => {}
        }
        self.start(task_id, job.clone(), review_lock.clone());
        if wait_here {
            self.join(task_id);
            if let ReviewSyncPoll::Ready(readings) = self.poll(task_id, job) {
                return Some(readings);
            }
        }
        tracing::debug!(%task_id, "review deferred: target sync started off the tick");
        None
    }

    /// `task_id` の worker が走っていれば経過秒数を log に出して `true`（600 s 未満は debug、以上は warn）。入口が錠で
    /// 見送るとき（worker が錠を持つ間）もこれで見せる。
    pub(crate) fn report_running(&self, task_id: TaskId) -> bool {
        let Some(flight) = self.flights.get(&task_id).filter(|f| f.is_running()) else {
            return false;
        };
        let running = flight.started.elapsed();
        if running >= REVIEW_SYNC_WARN_AFTER {
            tracing::warn!(%task_id, running_secs = running.as_secs(), "review target sync still running");
        } else {
            tracing::debug!(%task_id, running_secs = running.as_secs(), "review target sync still running");
        }
        true
    }

    /// `job` を blocking worker（std の thread）で始める。worker は `review_lock` を git が終わるまで持つ。
    fn start(&mut self, task_id: TaskId, job: ReviewSyncJob, review_lock: Arc<File>) {
        let work = job.clone();
        let worker = std::thread::Builder::new()
            .name(format!("review-sync-{task_id}"))
            .spawn(move || {
                let readings = run_review_sync(&work);
                drop(review_lock);
                readings
            });
        match worker {
            Ok(worker) => {
                self.flights.insert(
                    task_id,
                    Flight {
                        job,
                        started: Instant::now(),
                        worker: Some(worker),
                        readings: None,
                    },
                );
            }
            Err(e) => {
                tracing::warn!(%task_id, error = %e, "could not start the review target sync worker");
            }
        }
    }

    /// `keep` に当たらない task（reviewing でなくなった・review の候補から外れた）の worker と読みを捨てる
    /// （走っている worker は切り離す。錠は worker が git の後に手放す）。
    pub(crate) fn retain(&mut self, keep: impl Fn(TaskId) -> bool) {
        self.flights.retain(|id, _| keep(*id));
    }

    /// 走っている worker の数（`Dispatcher::in_flight` の 1 項。draining の instance は同期の終わりを待つ）。
    pub(crate) fn running(&self) -> usize {
        self.flights.values().filter(|f| f.is_running()).count()
    }

    /// `task_id` の worker の終わりを待って回収する（[`Self::readings`] の `wait_here` と試験の出来事待ち）。
    pub(crate) fn join(&mut self, task_id: TaskId) {
        if let Some(flight) = self.flights.get_mut(&task_id)
            && let Some(worker) = flight.worker.take()
        {
            flight.readings = Some(worker.join().unwrap_or_else(|_| {
                tracing::warn!(%task_id, "review target sync worker panicked");
                Vec::new()
            }));
        }
    }

    /// 試験用: `task_id` の worker が走っているか。
    #[cfg(test)]
    pub(crate) fn is_running(&self, task_id: TaskId) -> bool {
        self.flights.get(&task_id).is_some_and(Flight::is_running)
    }
}
