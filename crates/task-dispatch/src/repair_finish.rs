//! ADR 2026-12-13-tick-git-nfs-stall §22: 統合の repair の WU（`integration-repair-N`）の run の完了処理が読む作業ツリーの事実
//! （`rev-parse`・`symbolic-ref`・`status`・`merge-base --is-ancestor`）を tick の外の worker（std の thread）で読む。`dispatcher` を
//! 使わない（`dispatcher` → ここ の一方向）。
//!
//! 完了処理は 2 段に分かれる。(1) 完了（run の終わり・WU の検査の後）を受けた入口が store から仕事（[`RepairJob`]）を決めてここに
//! 渡し、答えが無ければ何も書かずに返る（run は手元に残る）。worker は事実を読み終えて答えを置いた後に、同じ完了を送り直す。
//! (2) 送り直された完了の入口が答え（[`RepairFacts`]）を使い、今までと同じ判定（結果の信頼・打ち切りの fallback）で run の終わりを
//! 確定する。
//!
//! §25: ここの git は全て上限つきの起動（`task_ops::changes::git`。§16・§19 の切り離し）を通り、上限は [`RepairJob::limits`]
//! （本番は [`GIT_LIMITS`]）。上限に達した git は失敗として扱う: 読みは「作業ツリーが読めない」答え、巻き戻しは失敗（`false`）。
//!
//! §27: 打ち切りの巻き戻し（[`rollback_integration_repair`]）も tick の外の worker で走る。確定の段は打ち切りが決まり作業ツリーが
//! 動いていれば、巻き戻し待ちの印（`Event::IntegrationRepairRollbackPending`、[`rollback_marker`]）を run の終わりの書き込みの
//! transaction（他の unit の決定の止めの判定）で残し、WU・task を遷移させずに返る。worker は巻き戻しの答え（[`Stage::Rollback`]）を
//! 置いて [`Resume`] を送り直し、確定の段が同じ判定でもう一度確定する（印があるので止めの判定はしない）。印は DB にあるので、daemon が
//! 入れ替わったら孤児の回収（`result.json` からの確定）が印を見て、作業ツリーを読まずに巻き戻しからやり直す（[`pending_rollback`]）。
//! 作業ツリーに書く巻き戻しは作業ツリーの lock を持つ 1 本だけで、持った後に DB の待ちを読み直す（前の daemon の worker と次の daemon の
//! worker が重ならない。[`rollback_integration_repair`]）。
//!
//! §28 付記 design-policy: planner の run の完了処理（採用前の判定）が使う repo ごとの review 方針の読みも、同じ表と送り直しで
//! 待つ（[`FinishJob::Policies`]）。読み方（target の解決と `--print-review-policy`）は呼び元の dispatcher が閉包で渡し、この
//! module は `health_review` を使わない。
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use task_core::design_review::ReviewPolicyState;
use task_core::{Event, IntegrationRepairExhaustReason, StoreError, TaskId};
use task_ops::changes;
use task_ops::decision::hold::RunEndForms;

use crate::run_settlement::FinishedRun;
use crate::wu_finish_git::{CommitAnswer, CommitJob};
use task_worker::adapter::{AdapterError, RunOutcome, Terminal};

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
///
/// §27「巻き戻しの持ち主」: 作業ツリーに書くのは作業ツリーの lock（[`RepairJob::lock`] の `flock`）を持つ 1 本だけ。lock を待ち
/// （tick の外の worker の中。前の持ち主の git は上限つきなので必ず手放す）、持った後に `waiting`（DB の正本: WU が `running` で
/// `last_run_id` がこの run）を読み、待ちが既に終わっていれば（別の daemon が巻き戻して確定した）git を起こさず `false`。lock を
/// 取れなければ書かずに `false`（人の確認）。
pub(crate) fn rollback_integration_repair(job: &RepairJob, waiting: &dyn Fn() -> bool) -> bool {
    let Some(_held) = hold_worktree(&job.lock) else {
        return false;
    };
    if !waiting() {
        tracing::info!(dir = %job.dir.display(), "integration repair rollback skipped: its wait was settled while it waited for the worktree lock");
        return false;
    }
    roll_back(job) == Ok(true)
}

/// 作業ツリーの lock（排他の `flock`。持てるまで待つ）。lock は process が終われば外れる。その process の git の子は同じ unit の
/// control group にあり、process と一緒に止められる（`celeris@.service` の既定の `KillMode=control-group`。ADR-0070）。
fn hold_worktree(lock: &Path) -> Option<nix::fcntl::Flock<std::fs::File>> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock);
    let held = file.map_err(|e| e.to_string()).and_then(|f| {
        nix::fcntl::Flock::lock(f, nix::fcntl::FlockArg::LockExclusive)
            .map_err(|(_, errno)| errno.to_string())
    });
    held.inspect_err(|error| tracing::warn!(lock = %lock.display(), %error, "could not hold the integration repair worktree lock; the rollback is not run (manual check)")).ok()
}

/// §27: `run_id` の巻き戻しの待ちが今も立っているかを読む閉包（巻き戻しの worker が作業ツリーの lock を持った後に呼ぶ）。
pub(crate) fn wait_reader(
    store: Arc<task_core::SqliteStore>,
    task_id: TaskId,
    run_id: String,
) -> impl Fn() -> bool + Send + 'static {
    move || wait_stands(store.work_units_for(task_id), &run_id)
}

/// 巻き戻しの待ちが今も立っているか（DB の正本: `run_id` の WU が `running`）。読めなければ立っているとみなす（今までの
/// 巻き戻しと同じに進む。作業ツリーの検査は `roll_back` が持つ）。
fn wait_stands(units: Result<Vec<task_core::WorkUnitRow>, StoreError>, run_id: &str) -> bool {
    match units {
        Ok(units) => task_core::WorkUnitRow::running(units, run_id).is_some(),
        Err(error) => {
            tracing::warn!(run_id, %error, "could not read the work units before the integration repair rollback; rolling back");
            true
        }
    }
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
    /// §27: 作業ツリーの lock の file（作業ツリーの外。巻き戻しの持ち主を決める）。
    pub(crate) lock: PathBuf,
}

impl RepairJob {
    /// task の作業場所 `ws` の `repo` の手元の worktree の仕事（作業場所・repo・worktree が無ければ `None`）。git は使わない。
    pub(crate) fn in_workspace(
        ws: Option<task_worker::TaskWorkspaces>,
        repo: &str,
        shas: (String, String),
        limits: GitLimits,
    ) -> Option<Self> {
        let ws = ws?;
        let wt = ws.repos.into_iter().find(|r| r.name == repo)?.worktree?;
        Some(RepairJob::new(
            &ws.task_dir,
            (wt.dir, wt.branch),
            shas,
            limits,
        ))
    }

    /// 作業ツリーの lock は `task_dir` の下の `.repair-rollback-<作業ツリーの dir の名>.lock`（作業ツリーの外。`status` を汚さない）。
    pub(crate) fn new(
        task_dir: &Path,
        (dir, branch): (PathBuf, String),
        (before, target): (String, String),
        limits: GitLimits,
    ) -> Self {
        let name = dir.file_name().unwrap_or_default().to_string_lossy();
        let lock = task_dir.join(format!(".repair-rollback-{name}.lock"));
        RepairJob {
            dir,
            branch,
            before,
            target,
            limits,
            lock,
        }
    }
}

/// worker の答え: 読んだ作業ツリーの事実か、巻き戻しの結果（§27）。判定（[`RepairFacts::trusted`]・[`RepairFacts::exhaustion`]）は
/// git を使わない。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RepairFacts {
    job: RepairJob,
    reading: Reading,
    /// §27: 巻き戻しを待った確定の段が組んだ checkpoint（送り直した確定は作業ツリーから組み直さずにこれを使う。巻き戻した後の作業
    /// ツリーから組むと、進捗の判定と記録が変わる）。daemon の入れ替えの後のやり直しでは `None`。
    checkpoint: Option<task_core::Checkpoint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Reading {
    /// 作業ツリーが無い、または読みの git が上限までに答えなかった（§25）なら `None`。
    Tree(Option<TreeFacts>),
    /// §27: 巻き戻しが成功したか（[`rollback_integration_repair`]）。
    RolledBack(bool),
    /// §27: 巻き戻し待ちの印が DB にある（daemon の入れ替えの後。作業ツリーは読まない。打ち切りの理由は印のもの）。
    Pending(IntegrationRepairExhaustReason),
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

impl TreeFacts {
    /// 作業ツリーが repair の前の commit のまま（clean・task の branch・rebase の途中でない）か。
    fn unmoved(&self, before: &str) -> bool {
        self.head.as_deref() == Some(before) && self.on_task_branch && !self.in_rebase && self.clean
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
        let reading = Reading::Tree(tree);
        RepairFacts {
            job,
            reading,
            checkpoint: None,
        }
    }

    /// §27: 打ち切りの巻き戻しを走らせた答え（worker の中で呼ぶ。上限つき、§25。作業ツリーの lock を持ってから `waiting` を読む）。
    fn roll_back(
        job: RepairJob,
        checkpoint: Option<task_core::Checkpoint>,
        waiting: &dyn Fn() -> bool,
    ) -> Self {
        let reading = Reading::RolledBack(rollback_integration_repair(&job, waiting));
        RepairFacts {
            job,
            reading,
            checkpoint,
        }
    }

    /// repair の結果を信じてよいか（作業ツリーが clean で task の branch にあり、rebase の途中でなく、repair の前の commit か取り込む
    /// 先を含む）。読めなかった作業ツリーと、打ち切りが決まって巻き戻した答え（§27）は信じない。
    pub(crate) fn trusted(&self) -> bool {
        matches!(&self.reading, Reading::Tree(Some(t)) if t.clean
            && t.on_task_branch
            && !t.in_rebase
            && (t.preserves_before || t.rebased_onto_target))
    }

    /// §27: 打ち切るなら巻き戻しが要るか（作業ツリーを読めて repair の前の commit から動いている、または印が DB にある）。確定の段は
    /// 巻き戻し待ちにする。
    pub(crate) fn rollback_needed(&self) -> bool {
        match &self.reading {
            Reading::Tree(Some(t)) => !t.unmoved(&self.job.before),
            Reading::Pending(_) => true,
            Reading::Tree(None) | Reading::RolledBack(_) => false,
        }
    }

    /// 読んだ（巻き戻す）作業場所。
    pub(crate) fn job(&self) -> &RepairJob {
        &self.job
    }

    /// repair を打ち切るときの fallback と巻き戻した commit。git は使わない。作業ツリーが repair の前の commit のままなら fallback、
    /// 巻き戻しの答え（§27）が成功なら fallback と `before`。作業ツリーが無い・読めなかった（§25）・巻き戻しに失敗したら人の確認。
    /// 作業ツリーが動いた読みの答えは確定の段が巻き戻し待ちにするのでここに来ない（来ても tick で git を起こさず人の確認）。
    pub(crate) fn exhaustion(&self) -> (bool, Option<String>) {
        let before = self.job.before.as_str();
        match &self.reading {
            Reading::Tree(Some(t)) if t.unmoved(before) => (true, None),
            Reading::RolledBack(true) => (true, Some(before.to_string())),
            Reading::Tree(_) | Reading::RolledBack(false) | Reading::Pending(_) => (false, None),
        }
    }
}

/// §27: 打ち切りの巻き戻し待ちの印（run の終わりの書き込みの止めない形に積む）。
pub(crate) fn rollback_marker(
    work_unit_id: &str,
    run_id: &str,
    reason: IntegrationRepairExhaustReason,
) -> Event {
    Event::IntegrationRepairRollbackPending {
        work_unit_id: work_unit_id.to_string(),
        run_id: run_id.to_string(),
        reason,
    }
}

/// §27: `run_id` の巻き戻し待ちの印の打ち切りの理由（印が無ければ `None`）。呼び元は WU が `running` で `last_run_id` が `run_id`
/// であること（印を残した確定の後に WU が遷移していないこと）を確かめてから呼ぶ。
pub(crate) fn pending_rollback<T>(
    events: &[(T, Event)],
    work_unit_id: &str,
    run_id: &str,
) -> Option<IntegrationRepairExhaustReason> {
    events.iter().rev().find_map(|(_, e)| match e {
        Event::IntegrationRepairRollbackPending {
            work_unit_id: w,
            run_id: r,
            reason,
        } if w == work_unit_id && r == run_id => Some(*reason),
        _ => None,
    })
}

/// `work_unit_id` の repair の予定（`IntegrationRepairScheduled`）の `(repo, target, before, attempt)`。
pub(crate) fn scheduled<T>(
    events: &[(T, Event)],
    work_unit_id: &str,
) -> Option<(task_core::RepoId, String, String, u32)> {
    events.iter().rev().find_map(|(_, e)| match e {
        Event::IntegrationRepairScheduled {
            work_unit_id: w,
            repo_id,
            target_sha,
            before_sha,
            attempt,
            ..
        } if w == work_unit_id => {
            Some((*repo_id, target_sha.clone(), before_sha.clone(), *attempt))
        }
        _ => None,
    })
}

/// 打ち切りの fallback と記録（`IntegrationRepairExhausted`）。同じ WU の記録が既にあればその fallback を返し、記録は足さない。
/// 作業ツリーの事実は worker の答え（§22。巻き戻しは §27 の worker の答え）。予定の記録が無ければ store の不整合。
pub(crate) fn exhaustion_record<T>(
    events: &[(T, Event)],
    work_unit_id: &str,
    reason: IntegrationRepairExhaustReason,
    facts: Option<&RepairFacts>,
) -> Result<(bool, Option<Event>), StoreError> {
    if let Some(fallback) = events.iter().rev().find_map(|(_, e)| match e {
        Event::IntegrationRepairExhausted {
            work_unit_id: Some(id),
            fallback,
            ..
        } if id == work_unit_id => Some(*fallback),
        _ => None,
    }) {
        return Ok((fallback, None));
    }
    let Some((repo_id, target_sha, before_sha, attempt)) = scheduled(events, work_unit_id) else {
        return Err(StoreError::Invalid(
            "integration repair has no scheduled event".into(),
        ));
    };
    let (fallback, rollback_to_sha) = facts.map_or((false, None), RepairFacts::exhaustion);
    Ok((
        fallback,
        Some(Event::IntegrationRepairExhausted {
            work_unit_id: Some(work_unit_id.to_string()),
            repo_id,
            target_sha,
            before_sha,
            attempt,
            reason,
            rollback_to_sha,
            fallback,
        }),
    ))
}

/// §27: daemon の入れ替えの後に印からやり直す run の結果（`result.json` から読んだもの）。WU の検査の後の不合格で決まった打ち切り
/// （印の理由が `work_unit_failed` で、`result.json` は done）は、検査をやり直さない（作業ツリーは巻き戻したかもしれない）ので、
/// 検査の不合格と同じ形（`Terminal::Error{retryable: true}`、`on_work_unit_checks_finished`）にすり替える。それ以外はそのまま。
fn restarted_result(
    result: Result<RunOutcome, AdapterError>,
    reason: IntegrationRepairExhaustReason,
) -> Result<RunOutcome, AdapterError> {
    match result {
        Ok(RunOutcome {
            terminal: Terminal::Done { .. },
            exit_code,
        }) if reason == IntegrationRepairExhaustReason::WorkUnitFailed => Ok(RunOutcome {
            terminal: Terminal::Error {
                message: "work unit checks failed before the daemon was replaced (not re-run on the rolled-back tree)".into(),
                retryable: true,
                usage: None,
            },
            exit_code,
        }),
        other => other,
    }
}

/// §27・§30: 巻き戻し・commit を待つなら送り直す run の結果（WU の run の `Ok` だけ。打ち切りは `Ok` の統合の repair の run にだけ、
/// commit は done の run にだけ起こる: adapter の失敗〈`Err`〉の run の終わりは状態を戻すだけ〈`reset_only`〉）。
pub(crate) fn rerun(
    wu: Option<&task_core::WorkUnitRow>,
    result: &Result<RunOutcome, AdapterError>,
) -> Option<RunOutcome> {
    wu?;
    result.as_ref().ok().cloned()
}

/// §27: 巻き戻しを待った確定は、待つ前に組んだ checkpoint を使う（巻き戻した作業ツリーから組み直すと、進捗の判定と記録が変わる）。
pub(crate) fn saved_checkpoint_or(
    facts: Option<&RepairFacts>,
    built: task_core::Checkpoint,
) -> task_core::Checkpoint {
    facts.and_then(|f| f.checkpoint.clone()).unwrap_or(built)
}

/// §27: run の終わりの書き込みの 2 つの形（`forms`）と、巻き戻しを待つなら送り直す run の結果。打ち切りが決まり（`exhaust`）、
/// 巻き戻しが要る（[`RepairFacts::rollback_needed`]）なら、止めない形を「WU を遷移させず巻き戻し待ちの印だけ」に替える（止めの判定は
/// 同じ transaction）。印が既に DB にある（daemon の入れ替えの後）なら何も書かない。巻き戻しの答えの後の確定は止める形を外す
/// （止めの判定は印の transaction で済んだ。決定が後から来ても、run の終わりを先に書いたときと同じ扱い）。
pub(crate) fn rollback_forms(
    forms: Option<RunEndForms>,
    (wu, run_id): (&task_core::WorkUnitRow, &str),
    exhaust: Option<IntegrationRepairExhaustReason>,
    rerun: Option<RunOutcome>,
    facts: Option<&RepairFacts>,
) -> (Option<RunEndForms>, Option<RunOutcome>) {
    let needed = forms.is_some() && facts.is_some_and(RepairFacts::rollback_needed);
    let rollback = exhaust.zip(rerun).filter(|_| needed);
    let forms = match (&rollback, facts.map(|f| &f.reading)) {
        (Some(_), Some(Reading::Pending(_))) => None,
        (Some((reason, _)), _) => forms.map(|f| RunEndForms {
            free: (wu.clone(), vec![rollback_marker(&wu.id, run_id, *reason)]),
            ..f
        }),
        (None, reading) => forms.map(|f| RunEndForms {
            held: f
                .held
                .filter(|_| !matches!(reading, Some(Reading::RolledBack(_)))),
            ..f
        }),
    };
    (forms, rollback.map(|(_, outcome)| outcome))
}

/// planner の計画の採用前の判定が使う repo ごとの review 方針（§28 付記 design-policy）。
pub(crate) type PlanPolicies = Vec<(String, ReviewPolicyState)>;

/// 完了処理の読みの仕事。
pub(crate) enum FinishJob {
    /// 統合の repair の WU の run の作業ツリー（§22）。
    Repair(RepairJob),
    /// planner の run の完了処理が使う review 方針（§28 付記 design-policy）。読み（blocking。git は上限つき）は呼び元が組んだ閉包。
    Policies(Box<dyn FnOnce() -> PlanPolicies + Send>),
}

impl From<RepairJob> for FinishJob {
    fn from(job: RepairJob) -> Self {
        FinishJob::Repair(job)
    }
}

impl FinishJob {
    /// log に出す仕事の種類。
    fn kind(&self) -> &'static str {
        match self {
            FinishJob::Repair(_) => "integration-repair",
            FinishJob::Policies(_) => "planner-policy",
        }
    }

    fn read(self) -> FinishFacts {
        match self {
            FinishJob::Repair(job) => RepairFacts::read(job).into(),
            FinishJob::Policies(read) => FinishFacts::Policies(read()),
        }
    }
}

/// worker が置いた答え（[`FinishJob`] の種類ごと）。
#[derive(Debug)]
enum FinishFacts {
    Repair(Box<RepairFacts>),
    Policies(PlanPolicies),
    /// §30: WU の完了の commit の答えと、commit を待つ前に確定の段が取り出した repair の読みの答え（送り直しの確定に返す）。
    Commit(Box<(CommitAnswer, Option<RepairFacts>)>),
}

impl From<RepairFacts> for FinishFacts {
    fn from(facts: RepairFacts) -> Self {
        FinishFacts::Repair(Box::new(facts))
    }
}

/// どの完了の答えか。WU の検査の後の確定は、検査が作業ツリーに残したものも見るため読み直す（今までと同じ）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// run の終わり（`Completion::Worker`）。
    RunEnd,
    /// WU の検査の後（`Completion::WorkUnitChecks`）。
    AfterChecks,
    /// §27: 打ち切りの巻き戻し（答えの後に `Resume` を送り直す）。
    Rollback,
    /// §30: WU の完了の commit（答えの後に `Resume` を送り直す）。
    Commit,
}

type Resend = Box<dyn FnOnce() + Send>;

type Answer = Arc<Mutex<Option<FinishFacts>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug)]
struct Flight {
    task_id: TaskId,
    stage: Stage,
    /// [`FinishJob::kind`]。
    kind: &'static str,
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
    /// §27: `pending`（この run の巻き戻し待ちの印の理由。[`pending_rollback`]）があれば、読まずに印の答えを置いて
    /// （[`RepairFinishRuns::mark_pending`]）`None`。
    pub(crate) fn needs_wait(
        &mut self,
        run_id: &str,
        task_id: TaskId,
        stage: Stage,
        job: RepairJob,
        (wait_here, pending): (bool, Option<IntegrationRepairExhaustReason>),
    ) -> Option<FinishJob> {
        if let Some(reason) = pending {
            self.mark_pending((run_id, task_id), job, reason);
            return None;
        }
        self.needs_read(run_id, task_id, stage, job.into(), wait_here)
    }

    /// [`RepairFinishRuns::needs_wait`] の、巻き戻し待ちの印が無い仕事の判断（planner の review 方針の読みはここを直に呼ぶ）。
    pub(crate) fn needs_read(
        &mut self,
        run_id: &str,
        task_id: TaskId,
        stage: Stage,
        job: FinishJob,
        wait_here: bool,
    ) -> Option<FinishJob> {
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
            .is_some_and(|f| matches!(lock(&f.answer).as_ref(), Some(FinishFacts::Repair(facts)) if facts.trusted()))
    }

    /// 確定の段が答えを取り出す（作業場所が無い run は `None`）。§30: commit の答えの flight からは、commit を待つ前に取り出した
    /// repair の答えだけを返し、commit の答えは [`RepairFinishRuns::take_commit`] まで残す。
    pub(crate) fn take(&mut self, run_id: &str) -> Option<RepairFacts> {
        if let Some(f) = self.flights.get(run_id)
            && let Some(FinishFacts::Commit(answer)) = lock(&f.answer).as_mut()
        {
            return answer.1.take();
        }
        match self.take_answer(run_id)? {
            FinishFacts::Repair(facts) => Some(*facts),
            FinishFacts::Policies(_) | FinishFacts::Commit(_) => None,
        }
    }

    /// §30: 確定の段が WU の完了の commit の答えを取り出す（無ければ `None`。他の答えは残す）。
    pub(crate) fn take_commit(&mut self, run_id: &str) -> Option<CommitAnswer> {
        let f = self.flights.get(run_id)?;
        if !matches!(lock(&f.answer).as_ref(), Some(FinishFacts::Commit(_))) {
            return None;
        }
        self.forget(run_id)
    }

    /// 古い結果として捨てた run の答えを外す（§30: commit の答えがあれば返す。呼び元が取り消す）。
    pub(crate) fn forget(&mut self, run_id: &str) -> Option<CommitAnswer> {
        match self.take_answer(run_id)? {
            FinishFacts::Commit(answer) => Some(answer.0),
            _ => None,
        }
    }

    /// planner の完了処理が方針の答えを取り出す（§28 付記 design-policy。答えが無ければ `None`）。
    pub(crate) fn take_policies(&mut self, run_id: &str) -> Option<PlanPolicies> {
        match self.take_answer(run_id)? {
            FinishFacts::Policies(states) => Some(states),
            FinishFacts::Repair(_) | FinishFacts::Commit(_) => None,
        }
    }

    fn take_answer(&mut self, run_id: &str) -> Option<FinishFacts> {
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
        job: impl Into<FinishJob>,
        resend: Option<Resend>,
    ) {
        let (job, here) = (job.into(), resend.is_none());
        let work = (job.kind(), move || job.read());
        self.launch(run_id, task_id, stage, work, resend, here);
    }

    /// §27: 打ち切りの巻き戻しの worker を起こす（段 [`Stage::Rollback`]）。巻き戻しは作業ツリーの lock を持ってから `waiting`
    /// （待ちが DB で今も立っているか、[`wait_reader`]）を読む（[`rollback_integration_repair`]）。答え（巻き戻しの結果と
    /// `checkpoint`）を置いた後に `send(resume)`（確定の段への送り直し）を呼ぶ。`wait_here`（試験の既定。本番は常に `false`、§24）はその場で巻き戻して送り直す。
    pub(crate) fn start_rollback<F: Send + 'static>(
        &mut self,
        (job, checkpoint): (RepairJob, Option<task_core::Checkpoint>),
        (resume, waiting): (FinishedRun<F>, impl Fn() -> bool + Send + 'static),
        send: impl FnOnce(Box<FinishedRun<F>>) + Send + 'static,
        wait_here: bool,
    ) {
        let (run_id, task_id) = (resume.run_id.clone(), resume.task_id);
        let work = move || RepairFacts::roll_back(job, checkpoint, &waiting).into();
        let resend: Resend = Box::new(move || send(Box::new(resume)));
        self.launch(
            &run_id,
            task_id,
            Stage::Rollback,
            ("integration-repair-rollback", work),
            Some(resend),
            wait_here,
        );
    }

    /// §30: WU の完了の commit の worker を起こす（段 [`Stage::Commit`]）。`carried` は確定の段が commit を待つ前に取り出した repair の
    /// 読みの答え（送り直しの確定の [`RepairFinishRuns::take`] に返す）。答えを置いた後に `send(resume)` を呼ぶ。
    pub(crate) fn start_commit<F: Send + 'static>(
        &mut self,
        (job, carried): (CommitJob, Option<RepairFacts>),
        resume: FinishedRun<F>,
        send: impl FnOnce(Box<FinishedRun<F>>) + Send + 'static,
    ) {
        let (run_id, task_id) = (resume.run_id.clone(), resume.task_id);
        let work = move || FinishFacts::Commit(Box::new((job.run(), carried)));
        let resend: Resend = Box::new(move || send(Box::new(resume)));
        let work = ("work-unit-commit", work);
        self.launch(&run_id, task_id, Stage::Commit, work, Some(resend), false);
    }

    /// §27: `run_id` の巻き戻し待ちの印が DB にある（daemon の入れ替えの後）。作業ツリーを読まずに答え（[`Reading::Pending`]）を置き、
    /// 確定の段はそこから巻き戻しを待つ。
    pub(crate) fn mark_pending(
        &mut self,
        (run_id, task_id): (&str, TaskId),
        job: RepairJob,
        reason: IntegrationRepairExhaustReason,
    ) {
        let reading = Reading::Pending(reason);
        let facts = RepairFacts {
            job,
            reading,
            checkpoint: None,
        };
        let work = ("integration-repair", move || facts.into());
        self.launch(run_id, task_id, Stage::RunEnd, work, None, true);
    }

    /// §27: 印からやり直す run（[`RepairFinishRuns::mark_pending`]）の結果（[`restarted_result`]）。他の run はそのまま。
    pub(crate) fn restarted(
        &self,
        run_id: &str,
        result: Result<RunOutcome, AdapterError>,
    ) -> Result<RunOutcome, AdapterError> {
        let answer = self.flights.get(run_id).map(|f| lock(&f.answer));
        let reading = match answer.as_ref().and_then(|a| a.as_ref()) {
            Some(FinishFacts::Repair(facts)) => Some(&facts.reading),
            _ => None,
        };
        match reading {
            Some(Reading::Pending(reason)) => restarted_result(result, *reason),
            _ => result,
        }
    }

    /// `work`（仕事の種類と読み・巻き戻し）を worker か、`here` ならその場で走らせて答えを置く。
    fn launch(
        &mut self,
        run_id: &str,
        task_id: TaskId,
        stage: Stage,
        (kind, work): (&'static str, impl FnOnce() -> FinishFacts + Send + 'static),
        resend: Option<Resend>,
        here: bool,
    ) {
        if let Some(f) = self.flights.get(run_id).filter(|f| f.is_running()) {
            tracing::debug!(%task_id, run_id, stage = ?f.stage, kind = f.kind, "integration repair finish read already running");
            return;
        }
        let answer: Answer = Arc::new(Mutex::new(None));
        // その場の答え（`here`）でも、巻き戻しは答えを置いた後に送り直す。
        let (resend, resend_here) = if here { (None, resend) } else { (resend, None) };
        let worker = match resend {
            None => {
                *lock(&answer) = Some(work());
                if let Some(resend) = resend_here {
                    resend();
                }
                None
            }
            Some(resend) => {
                let slot = Arc::clone(&answer);
                let spawned = std::thread::Builder::new()
                    .name(format!("repair-finish-{task_id}"))
                    .spawn(move || {
                        let facts = work();
                        *lock(&slot) = Some(facts);
                        resend();
                    });
                match spawned {
                    Ok(worker) => Some(worker),
                    Err(e) => {
                        tracing::warn!(%task_id, run_id, kind, error = %e, "could not start the integration repair finish read; the run stays in hand until its lease expires");
                        return;
                    }
                }
            }
        };
        tracing::debug!(%task_id, run_id, ?stage, kind, "integration repair finish read started off the tick");
        self.flights.insert(
            run_id.to_string(),
            Flight {
                task_id,
                stage,
                kind,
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
                    tracing::warn!(task_id = %flight.task_id, run_id, kind = flight.kind, running_secs = running.as_secs(), "integration repair finish read still running");
                } else {
                    tracing::debug!(task_id = %flight.task_id, run_id, kind = flight.kind, running_secs = running.as_secs(), "integration repair finish read still running");
                }
                pending = true;
                return true;
            }
            if (flight.worker.is_some() || flight.stage == Stage::Rollback) && !flight.seen_done {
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

    /// §27: daemon の入れ替えの後に印からやり直す run は、検査の後の不合格で決まった打ち切り（印の理由が `work_unit_failed`、
    /// `result.json` は done）を検査の不合格と同じ形（`Terminal::Error{retryable: true}`）で確定し直す（検査は巻き戻したかもしれない
    /// 作業ツリーでやり直さない）。他の理由・done でない結果は変えない。tick の試験は result.json の理由が `result_untrusted` の run
    /// だけを通るので検出できない。
    #[test]
    fn restarted_result_rebuilds_a_check_failure_only_from_its_marker() {
        let done = || -> Result<RunOutcome, AdapterError> {
            Ok(RunOutcome {
                terminal: Terminal::Done {
                    summary: "ok".into(),
                    evidence: vec![],
                    usage: None,
                },
                exit_code: None,
            })
        };
        let failed = restarted_result(done(), IntegrationRepairExhaustReason::WorkUnitFailed);
        assert!(matches!(
            failed,
            Ok(RunOutcome {
                terminal: Terminal::Error {
                    retryable: true,
                    ..
                },
                ..
            })
        ));
        let untrusted = restarted_result(done(), IntegrationRepairExhaustReason::ResultUntrusted);
        assert_eq!(untrusted.ok(), done().ok());
        let error = Ok(RunOutcome {
            terminal: Terminal::Error {
                message: "repair failed".into(),
                retryable: false,
                usage: None,
            },
            exit_code: None,
        });
        let kept = restarted_result(error, IntegrationRepairExhaustReason::WorkUnitFailed);
        assert!(matches!(
            kept,
            Ok(RunOutcome {
                terminal: Terminal::Error {
                    retryable: false,
                    ..
                },
                ..
            })
        ));
    }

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
            lock: PathBuf::from("/nonexistent/repair-finish-test.lock"),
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
