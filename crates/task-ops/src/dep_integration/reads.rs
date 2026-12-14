//! ADR 2026-12-13-tick-git-nfs-stall §21: 依存先の取り込み（`celeris/<id>` が repo の既定 branch に入ったか）の git を tick の外で
//! 読む worker と、その答えの持ち場。dispatcher の 3 つの読み手（root の `depends_on` の `integration_wait`、計画の unit の
//! `task:` 依存の `settle_external`、木の生存確認の `node_liveness_facts`）が同じ答えを使う。
//!
//! - 依存先ごとに worker（std の thread）は高々 1 本。答えが無い間は `None`（読み手は「読んでいる」として待つ）。
//! - 「取り込み済み」の答えは残す（既定 branch は前にしか進まない。ADR 2026-10-17 D2 の `integrated` と同じ）。
//! - それ以外の答えは「最後に読めた答え」として残し、別の tick の読み手が読んだら次の読みを起こす（読みの回数は今までと同じ
//!   tick ごとに 1 回で、tick の thread は待たない）。使われない答えは [`ANSWER_TTL`] で捨てる。
//! - `wait_here`（試験と API の読み手）は worker を起こさず、その場で git を読む（今までと同じ同期の読み）。

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use task_core::{RepoId, TaskId};

/// 走っている worker の log を warn に上げるまでの時間（§17・§18・§20 と同じ閾値）。
const WARN_AFTER: Duration = Duration::from_secs(600);

/// 読まれなくなった答えを捨てるまでの時間（依存元が終わった・依存を外した後に worker を起こし続けない）。
const ANSWER_TTL: Duration = Duration::from_secs(600);

/// 依存先の Local repo 1 件（`task_ops::dep_integration::local_repos`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalRepo {
    pub repo_id: RepoId,
    pub path: PathBuf,
    /// 登録 repo の既定 branch の名前（無ければ `changes::resolve_default_branch` が git で決める）。
    pub default_branch: Option<String>,
}

/// 依存先の branch が既定 branch に入ったかの git の読み。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DepGitState {
    /// 全ての repo で入っている（または branch が無く、取り込む物が無い）。
    Integrated,
    /// `head`（依存先の branch の HEAD）が `default_branch` に入っていない repo がある（最初の 1 件）。
    Unmerged {
        head: String,
        default_branch: String,
    },
    /// 既定 branch の名前を決められなかった。
    DefaultBranchFailed { repo_id: RepoId, error: String },
}

/// git で読む（worker の thread か、`wait_here` の読み手の thread で走る）。rev-parse・symbolic-ref・merge-base だけ（書き込みなし）。
pub fn read_git(dep_id: TaskId, repos: &[LocalRepo]) -> DepGitState {
    let branch = format!("celeris/{dep_id}");
    for repo in repos {
        let Some(head) = git_out(
            &repo.path,
            &[
                "rev-parse",
                "--verify",
                "-q",
                &format!("refs/heads/{branch}"),
            ],
        ) else {
            continue;
        };
        let default_branch = match crate::changes::resolve_default_branch(
            &repo.path,
            repo.default_branch.as_deref(),
        ) {
            Ok(b) => b,
            Err(e) => {
                return DepGitState::DefaultBranchFailed {
                    repo_id: repo.repo_id,
                    error: e.to_string(),
                };
            }
        };
        if !crate::stranded::ancestor(&repo.path, &head, &default_branch) {
            return DepGitState::Unmerged {
                head,
                default_branch,
            };
        }
    }
    DepGitState::Integrated
}

fn git_out(repo: &Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
}

#[derive(Debug)]
struct Flight {
    repos: Vec<LocalRepo>,
    started: Instant,
    worker: Option<JoinHandle<DepGitState>>,
    /// 最後に読めた答え。
    answer: Option<DepGitState>,
    /// 答えを最後に読んだ tick と時刻。別の tick の読み手が読んだら次の読みを起こす。
    last_read: Option<(u64, Instant)>,
    /// 終わったが未回収の worker を [`DepIntegrationReads::pending`] が 1 回見た。
    seen_done: bool,
}

impl Flight {
    fn is_running(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }

    /// 終わった worker を回収する（`wait` なら終わりを待つ）。panic は答え無し（次の読み手がやり直す）。
    fn collect(&mut self, dep_id: TaskId, wait: bool) {
        let Some(worker) = self.worker.take_if(|w| wait || w.is_finished()) else {
            return;
        };
        match worker.join() {
            Ok(answer) => self.answer = Some(answer),
            Err(_) => {
                tracing::warn!(%dep_id, "dependency integration read worker panicked");
            }
        }
    }
}

#[derive(Debug, Default)]
struct Inner {
    /// 既定 branch の祖先と分かった依存先（再起動で忘れてよい）。
    integrated: BTreeSet<TaskId>,
    flights: HashMap<TaskId, Flight>,
}

/// 依存先ごとの取り込みの読みの worker と答え（`ExecutionCoordination` の欄。プロセス内だけ）。読み手は [`DepReader`] で読む。
#[derive(Debug, Default)]
pub struct DepIntegrationReads {
    inner: Mutex<Inner>,
}

impl DepIntegrationReads {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 既定 branch の祖先と分かった依存先。
    pub fn integrated(&self) -> BTreeSet<TaskId> {
        self.lock().integrated.clone()
    }

    fn is_integrated(&self, dep_id: TaskId) -> bool {
        self.lock().integrated.contains(&dep_id)
    }

    /// その場で読む（`wait_here`）。取り込み済みは覚える。
    fn read_now(&self, dep_id: TaskId, repos: &[LocalRepo]) -> DepGitState {
        let state = read_git(dep_id, repos);
        if state == DepGitState::Integrated {
            self.lock().integrated.insert(dep_id);
        }
        state
    }

    /// tick の外の読み。答えが無ければ worker を起こして `None`。
    fn read_off_tick(&self, dep_id: TaskId, repos: &[LocalRepo], tick: u64) -> Option<DepGitState> {
        let mut inner = self.lock();
        if inner.integrated.contains(&dep_id) {
            return Some(DepGitState::Integrated);
        }
        inner.flights.retain(|_, f| {
            f.is_running() || f.last_read.is_none_or(|(_, at)| at.elapsed() < ANSWER_TTL)
        });
        if inner.flights.get(&dep_id).is_some_and(|f| f.repos != repos) {
            tracing::debug!(%dep_id, "dependency integration read: the repos changed; reading again");
            inner.flights.remove(&dep_id);
        }
        let flight = match inner.flights.entry(dep_id) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                if let Some(flight) = start(dep_id, repos.to_vec()) {
                    slot.insert(flight);
                }
                return None;
            }
            std::collections::hash_map::Entry::Occupied(slot) => slot.into_mut(),
        };
        flight.collect(dep_id, false);
        if flight.answer == Some(DepGitState::Integrated) {
            inner.flights.remove(&dep_id);
            inner.integrated.insert(dep_id);
            return Some(DepGitState::Integrated);
        }
        if flight.is_running() {
            let running = flight.started.elapsed();
            let running_secs = running.as_secs();
            if running >= WARN_AFTER {
                tracing::warn!(%dep_id, running_secs, "dependency integration read still running");
            } else {
                tracing::debug!(%dep_id, running_secs, "dependency integration read still running");
            }
        } else if flight.answer.is_none() {
            // panic で答えが無い: 読み直す。
            if let Some(next) = start(dep_id, repos.to_vec()) {
                *flight = next;
            }
            return None;
        } else if flight.last_read.is_some_and(|(t, _)| t < tick) {
            // 別の tick の読み手が前の答えを読んだ: 次の読みを起こす（最後に読めた答えはそのまま返す）。
            if let Some(worker) = spawn(dep_id, repos.to_vec()) {
                flight.worker = Some(worker);
                flight.started = Instant::now();
                flight.seen_done = false;
            }
        }
        if flight.answer.is_some() {
            flight.last_read = Some((tick, Instant::now()));
        }
        flight.answer.clone()
    }

    /// 次の tick の読み手が読む答えを待っているか（`TickReport::offtick_pending`）: 答えの無い worker が走っている、または終わったが
    /// 未回収で、それをまだ 1 回も報告していない（読み手が居なくなった依存先の答えをずっと pending にしない）。
    pub fn pending(&self) -> bool {
        let mut pending = false;
        for flight in self.lock().flights.values_mut() {
            if flight.answer.is_some() {
                continue;
            }
            if flight.is_running() {
                pending = true;
            } else if flight.worker.is_some() && !flight.seen_done {
                flight.seen_done = true;
                pending = true;
            }
        }
        pending
    }

    /// 試験用: `dep_id` の worker の終わりを待って回収する（出来事待ち）。
    pub fn join(&self, dep_id: TaskId) {
        if let Some(flight) = self.lock().flights.get_mut(&dep_id) {
            flight.collect(dep_id, true);
        }
    }

    /// 試験用: `dep_id` の worker が走っているか。
    pub fn is_running(&self, dep_id: TaskId) -> bool {
        self.lock()
            .flights
            .get(&dep_id)
            .is_some_and(Flight::is_running)
    }
}

fn start(dep_id: TaskId, repos: Vec<LocalRepo>) -> Option<Flight> {
    let worker = spawn(dep_id, repos.clone())?;
    tracing::debug!(%dep_id, "dep_integration_pending; started off the tick");
    Some(Flight {
        repos,
        started: Instant::now(),
        worker: Some(worker),
        answer: None,
        last_read: None,
        seen_done: false,
    })
}

/// blocking worker（std の thread）で読む。
fn spawn(dep_id: TaskId, repos: Vec<LocalRepo>) -> Option<JoinHandle<DepGitState>> {
    std::thread::Builder::new()
        .name(format!("dep-integration-{dep_id}"))
        .spawn(move || read_git(dep_id, &repos))
        .inspect_err(|e| {
            tracing::warn!(%dep_id, error = %e, "could not start the dependency integration read worker");
        })
        .ok()
}

/// 読み手の手元（`Copy`）。`wait_here` は試験と API の読み手だけが `true` にする（その場で git を読む。tick の thread は常に `false`）。
#[derive(Debug, Clone, Copy)]
pub struct DepReader<'a> {
    reads: &'a DepIntegrationReads,
    /// 読み手の tick（別の tick の読み手が前の答えを読んだら次の読みを起こす）。
    tick: u64,
    wait_here: bool,
}

impl<'a> DepReader<'a> {
    pub fn new(reads: &'a DepIntegrationReads, tick: u64, wait_here: bool) -> Self {
        DepReader {
            reads,
            tick,
            wait_here,
        }
    }

    /// その場で読む読み手（API の一覧・詳細、task-ops の試験）。
    pub fn inline(reads: &'a DepIntegrationReads) -> Self {
        DepReader::new(reads, 0, true)
    }

    /// 既定 branch の祖先と分かっている依存先か（store も読まずに済ませる）。
    pub fn is_integrated(&self, dep_id: TaskId) -> bool {
        self.reads.is_integrated(dep_id)
    }

    /// 依存先 `dep_id` の読み。`None` = 答えがまだ無い（tick の外の worker が読んでいる）。
    pub fn state(&self, dep_id: TaskId, repos: &[LocalRepo]) -> Option<DepGitState> {
        if self.wait_here {
            Some(self.reads.read_now(dep_id, repos))
        } else {
            self.reads.read_off_tick(dep_id, repos, self.tick)
        }
    }
}
