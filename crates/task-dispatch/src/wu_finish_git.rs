//! ADR 2026-12-13-tick-git-nfs-stall §30: WU の run の完了処理の git（WU の作業ツリーの commit、run の終わりを止めた・使わなかった・
//! 古い結果として捨てた run の commit の取り消し、run と WU の write-set の読み）を tick の外の worker で走らせる。
//!
//! - commit は run の終わりの書き込みの前に要る（`head_commit`・`WorkUnitCommitted` に sha を書く）。worker は `crate::repair_finish` の表の
//!   段 `Stage::Commit` として起き（run は手元にあり、`holds_run`・`in_flight` に数える）、答えを置いた後に同じ run の終わりを送り直す。
//!   commit の前の HEAD は task dir の run ごとの控え（[`record_path`]）に置き、daemon が入れ替わった後の再確定は控えの HEAD を基点に
//!   する（`commit_all` は既に commit 済みの変更に commit を作らないので二重にならず、止めたときに前の daemon の commit も取り消せる）。
//!   控えは「この run の commit を作ったかもしれず、run の終わりの扱いがまだ決まっていない」印で、run の終わりを記録した・捨てた後に消す。
//! - 取り消し・write-set の読みと書き込み・控えの削除は run の終わりの書き込み（または古い結果として捨てた）後の worker
//!   （[`AfterRecordJob`]）が行う。commit を採らない run は控えがあれば控えの基点まで戻す（前の daemon の commit も採らない）。
//!
//! `dispatcher` を使わない（`dispatcher` → ここ の一方向）。

pub(crate) mod write_set;

use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use task_core::{Event, SqliteStore, TaskId, WorkUnitRow};

use crate::integration::{self, MadeCommits};

/// 走っている worker を warn で出し始める時間（§17〜§29 と同じ）。
const WARN_AFTER: Duration = Duration::from_secs(600);

/// run `run_id` の commit の前の HEAD の控え（`task_dir` の下。作業ツリーの外なので `status` を汚さない）。
pub(crate) fn record_path(task_dir: &Path, run_id: &str) -> PathBuf {
    task_dir.join(format!(".wu-commit-{run_id}.json"))
}

fn read_record(path: &Path) -> Option<MadeCommits> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// 控えを rename で置く（途中で切れた控えを読まない）。置けなければ warn だけ（入れ替えの後の取り消しが前の daemon の commit を
/// 基点にするだけで、commit と記録は変わらない）。
fn write_record(path: &Path, before: &MadeCommits) {
    let tmp = path.with_extension("json.tmp");
    let written = serde_json::to_vec(before)
        .map_err(std::io::Error::other)
        .and_then(|bytes| std::fs::write(&tmp, bytes))
        .and_then(|()| std::fs::rename(&tmp, path));
    if let Err(e) = written {
        tracing::warn!(path = %path.display(), error = %e, "could not record the HEAD before the work unit commit");
    }
}

/// WU の run が done になったときの commit の仕事（ADR-0074 D1.2。作業ツリーごとに `integration::commit_all`、作者は celeris の固定値、
/// 変更が無ければ commit しない）。
#[derive(Debug, Clone)]
pub(crate) struct CommitJob {
    /// `(作業ツリー, ブランチ)`（`Dispatcher::work_unit_trees`）。
    pub(crate) trees: Vec<(PathBuf, String)>,
    pub(crate) message: String,
    /// commit の前の HEAD の控え（[`record_path`]）。
    pub(crate) record: PathBuf,
}

/// [`CommitJob`] の答え。
#[derive(Debug, Clone, Default)]
pub(crate) struct CommitAnswer {
    /// 最初の作業ツリーの `(HEAD, ブランチ)`（どれも commit できなければ `None`）。
    first: Option<(String, String)>,
    /// commit の前の各作業ツリーの HEAD（止めたら `integration::uncommit_since` で戻す基点）。
    pub(crate) before: MadeCommits,
}

impl CommitJob {
    /// worker の本体: 控えがあれば（同じ run を daemon の入れ替えの後に確定し直す）その HEAD を、無ければ今の HEAD を基点に控えてから
    /// commit する。
    pub(crate) fn run(self) -> CommitAnswer {
        let trees: Vec<_> = self.trees.into_iter().filter(|(d, _)| d.is_dir()).collect();
        let before = match read_record(&self.record) {
            Some(recorded) => recorded,
            None => {
                let heads: MadeCommits = trees
                    .iter()
                    .filter_map(|(dir, _)| {
                        Some((dir.clone(), integration::rev_parse(dir, "HEAD")?))
                    })
                    .collect();
                write_record(&self.record, &heads);
                heads
            }
        };
        let mut first = None;
        for (dir, branch) in trees {
            match integration::commit_all(&dir, &self.message) {
                Ok((head, _)) => {
                    first.get_or_insert((head, branch));
                }
                Err(e) => {
                    tracing::warn!(dir = %dir.display(), error = %e, "could not commit the work unit's changes");
                }
            }
        }
        CommitAnswer { first, before }
    }
}

impl CommitAnswer {
    /// 答えを run の終わりの止めない形に当てる: `wu.head_commit` を書き換え、`WorkUnitCommitted` を返す（どの作業ツリーも commit
    /// できなければ何も返さない）。2 つ目は止めたときに取り消す基点。
    pub(crate) fn apply(self, wu: &mut WorkUnitRow) -> (Vec<Event>, MadeCommits) {
        let Some((head, branch)) = self.first else {
            return (Vec::new(), self.before);
        };
        wu.head_commit = Some(head.clone());
        let commit = Event::WorkUnitCommitted {
            work_unit_id: wu.id.clone(),
            key: wu.key.clone(),
            branch,
            base: wu.base_commit.clone(),
            commit: head,
        };
        (vec![commit], self.before)
    }
}

/// run の終わりの記録（または子の done の写し、古い結果として捨てた run）の後に tick の外で行う git と書き込み。
#[derive(Debug, Default)]
pub(crate) struct AfterRecordJob {
    pub(crate) task_id: TaskId,
    pub(crate) run_id: String,
    /// 取り消す commit の基点（`integration::uncommit_since`。止めた・使わなかった・古い結果として捨てた run、写しを止めた子）。
    /// `keep` でなく控え（`record`）が読めれば、控えの基点を使う（daemon の入れ替えの前に作った commit も戻す）。
    pub(crate) undo: MadeCommits,
    /// run の commit を採った（WU を done と記録した）。控えを消すだけで、何も取り消さない。
    pub(crate) keep: bool,
    /// 取り消しの後に読んで書く write-set（ADR-0130 D2）。
    pub(crate) write_sets: Option<write_set::WriteSetJob>,
    /// この run の commit の前の HEAD の控え（[`record_path`]）。取り消しの基点に使い、最後に消す。
    pub(crate) record: Option<PathBuf>,
}

impl AfterRecordJob {
    /// 取り消す基点: 採った run は無し、採らない run は控え（あれば）か答えの基点。
    fn undo_base(&self) -> MadeCommits {
        match (self.keep, self.record.as_deref().and_then(read_record)) {
            (true, _) => Vec::new(),
            (false, Some(recorded)) => recorded,
            (false, None) => self.undo.clone(),
        }
    }

    fn run(self, store: &SqliteStore) {
        let (task_id, run_id) = (self.task_id, self.run_id.as_str());
        if let Err(e) = integration::uncommit_since(&self.undo_base()) {
            tracing::error!(%task_id, %run_id, error = %e, "could not undo the commit of a work unit whose run end was not recorded done");
        }
        if let Some(job) = self.write_sets {
            record_write_sets(store, job, run_id);
        }
        if let Some(record) = self.record.filter(|r| r.exists()) {
            let _ = std::fs::remove_file(record);
        }
    }
}

/// ADR-0130 D2: write-set の記録を組んで store に書く。失敗は warn だけ（run の遷移は変えない）。
fn record_write_sets(store: &SqliteStore, job: write_set::WriteSetJob, run_id: &str) {
    let task_id = job.task.id;
    let (runs, units) = job.records(run_id);
    for record in &runs {
        if let Err(e) = store.record_run_write_set(record) {
            tracing::warn!(%task_id, %run_id, repo = %record.repo_id, error = %e, "failed to record the run's write-set");
        }
    }
    for record in &units {
        if let Err(e) = store.record_work_unit_write_set(record) {
            tracing::warn!(%task_id, work_unit = ?record.work_unit_id, repo = %record.repo_id, error = %e, "failed to record the work unit's write-set");
        }
    }
}

#[derive(Debug)]
struct Flight {
    task_id: TaskId,
    run_id: String,
    started: Instant,
    worker: JoinHandle<()>,
    seen_done: bool,
}

/// 記録の後の worker（`ExecutionCoordination` の下位 owner `ProcessTable` の欄。プロセス内だけ）。
#[derive(Debug, Default)]
pub(crate) struct AfterRecordRuns {
    flights: Vec<Flight>,
}

impl AfterRecordRuns {
    /// `job` を worker で走らせる。`wait_here`（試験の既定。本番は常に `false`、§24）はその場で走らせる。
    pub(crate) fn start(
        &mut self,
        job: AfterRecordJob,
        store: std::sync::Arc<SqliteStore>,
        wait_here: bool,
    ) {
        if wait_here {
            job.run(&store);
            return;
        }
        let (task_id, run_id) = (job.task_id, job.run_id.clone());
        let spawned = std::thread::Builder::new()
            .name(format!("wu-after-record-{task_id}"))
            .spawn(move || job.run(&store));
        match spawned {
            Ok(worker) => {
                tracing::debug!(%task_id, %run_id, "work unit after-record git started off the tick");
                self.flights.push(Flight {
                    task_id,
                    run_id,
                    started: Instant::now(),
                    worker,
                    seen_done: false,
                });
            }
            Err(e) => {
                tracing::warn!(%task_id, %run_id, error = %e, "could not start the work unit after-record git");
            }
        }
    }

    /// 走っている worker の数（`ProcessTable::in_flight`。draining の daemon は取り消しと write-set の書き込みを待ってから exit する）。
    pub(crate) fn in_flight(&self) -> usize {
        self.flights
            .iter()
            .filter(|f| !f.worker.is_finished())
            .count()
    }

    /// `TickReport::offtick_pending`: worker が走っている、または終わったのを初めて見た tick。走っている worker は tick ごとに
    /// `work unit after-record git still running`（600 s 未満は debug、以上は warn）を出す。終わった worker は次の tick で外す。
    pub(crate) fn pending(&mut self) -> bool {
        let mut pending = false;
        self.flights.retain_mut(|f| {
            if !f.worker.is_finished() {
                let secs = f.started.elapsed();
                if secs >= WARN_AFTER {
                    tracing::warn!(task_id = %f.task_id, run_id = %f.run_id, running_secs = secs.as_secs(), "work unit after-record git still running");
                } else {
                    tracing::debug!(task_id = %f.task_id, run_id = %f.run_id, running_secs = secs.as_secs(), "work unit after-record git still running");
                }
                pending = true;
                return true;
            }
            let first = !f.seen_done;
            f.seen_done = true;
            pending |= first;
            first
        });
        pending
    }

    /// 試験用: 走っている worker の終わりを待って外す。
    #[cfg(test)]
    pub(crate) fn settle(&mut self) {
        for f in self.flights.drain(..) {
            let _ = f.worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .current_dir(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    /// 作業ツリー `dir` に `name` を書いて `commit_all` し、その前の HEAD の控えを `record` に置く。`(前の HEAD, 今の HEAD)`。
    fn commit_with_record(dir: &Path, name: &str, record: &Path) -> (String, String) {
        let before = git(dir, &["rev-parse", "HEAD"]);
        write_record(record, &vec![(dir.to_path_buf(), before.clone())]);
        std::fs::write(dir.join(name), name).unwrap();
        let (head, committed) = integration::commit_all(dir, "wu/a: t").unwrap();
        assert!(committed);
        (before, head)
    }

    /// ADR 2026-12-13-tick-git-nfs-stall §30 の控えの不変条件: commit を採らない run（`keep = false`）の記録の後の worker は、控えがあれば
    /// 答えの基点（ここでは前の daemon の commit = 今の HEAD。控えを読まずに控え直した形の基点）でなく控えの基点まで戻し、変更は未 commit で
    /// 残す。採った run（`keep = true`）は何も戻さない。どちらも控えを消す。dispatcher の試験は経路ごとに控えが消えることを見るが、答えの
    /// 基点と控えが食い違う形と、採った run の控えの削除はここで直接確かめる。
    #[test]
    fn after_record_undoes_to_the_record_unless_kept_and_removes_it() {
        let (repo, tasks) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let dir = repo.path();
        git(dir, &["init", "-q", "-b", "main"]);
        git(dir, &["commit", "-q", "--allow-empty", "-m", "initial"]);
        let store = SqliteStore::open_in_memory().unwrap();
        let record = record_path(tasks.path(), "run-1");
        let (before, head) = commit_with_record(dir, "a.txt", &record);
        AfterRecordJob {
            run_id: "run-1".into(),
            undo: vec![(dir.to_path_buf(), head)],
            record: Some(record.clone()),
            ..Default::default()
        }
        .run(&store);
        assert_eq!(
            git(dir, &["rev-parse", "HEAD"]),
            before,
            "控えの基点まで戻す"
        );
        assert_eq!(git(dir, &["status", "--porcelain"]), "?? a.txt");
        assert!(!record.exists());

        let record = record_path(tasks.path(), "run-2");
        let (_, head) = commit_with_record(dir, "b.txt", &record);
        AfterRecordJob {
            run_id: "run-2".into(),
            keep: true,
            record: Some(record.clone()),
            ..Default::default()
        }
        .run(&store);
        assert_eq!(
            git(dir, &["rev-parse", "HEAD"]),
            head,
            "採った commit は戻さない"
        );
        assert!(!record.exists());
    }
}
