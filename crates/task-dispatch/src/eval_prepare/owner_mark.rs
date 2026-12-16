//! ADR 2026-12-13-tick-git-nfs-stall §25: 評価 run の用意の印（試行の dir の `prepare-owner.json`）。
//!
//! 用意の worker（`EvalWorktreeJob::run`。tick の外の thread）だけが読み書きする。印は「この試行の作業ツリーを今作っている者」を
//! 表し、生死は印に書いた process（用意を始めた daemon と、worker が最後に起こした git の process group）を OS に問い合わせて
//! 決める。git の子は daemon が終わった後も残りうる（§16 の切り離し）ので、daemon の pid だけでは決めない。
//! pid の再利用は `/proc/<pid>/stat` の starttime（field 22）を合わせて見分ける。

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nix::errno::Errno;
use nix::sys::signal::killpg;
use nix::unistd::Pid;
use serde::{Deserialize, Serialize};
use task_worker::browser_runtime::{process_starttime, same_process_alive};

/// 試行の dir（`<root>/eval/<trial_id>/`）の中の印の file の名前。
pub(crate) const MARK_FILE: &str = "prepare-owner.json";

/// 生きている（か生死の分からない）印を待つ上限。起点は印の `started_at`（読めない印は file の mtime）。持ち主の worker は git を
/// 高々 2 本（前の作業ツリーの `worktree prune` と `worktree add`）、それぞれ `GIT_WRITE_TIMEOUT`（300 s）と打ち切りの grace で
/// 起こすので、持ち主が生きていれば用意は約 610 s で終わる。その 1.5 倍の 900 s を過ぎても生きている印は、返らない git
/// （NFS の D state）か持ち主の居ない git とみなし、待つのをやめる（呼び出し元は試行を `error` にする）。
pub(crate) const WAIT_LIMIT: Duration = Duration::from_secs(900);

/// 印に書く 1 つの process（pid と starttime）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ProcessId {
    pub(crate) pid: u32,
    /// `/proc/<pid>/stat` の field 22（boot からの clock tick）。pid の再利用を見分ける。
    pub(crate) starttime: u64,
}

impl ProcessId {
    /// `pid` の process の今の starttime を読む（読めなければ `None`）。
    pub(crate) fn of(pid: u32) -> Option<Self> {
        let starttime = process_starttime(i32::try_from(pid).ok()?)?;
        Some(Self { pid, starttime })
    }
}

/// 印の中身。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Mark {
    /// 用意を始めた daemon の instance id。自分の印（前の worker が残した）を見分けるのと log に使う。
    pub(crate) instance_id: String,
    /// 用意を始めた daemon の process（worker の thread を持つ）。git を起こす前の段（前の作業ツリーの削除）を守る。
    pub(crate) daemon: ProcessId,
    /// worker が最後に起こした git（process group の長。group の番号でもある）。起こす前は無い。
    pub(crate) git: Option<ProcessId>,
    /// 用意を始めた時刻（UNIX 秒）。待ちの上限の起点。
    pub(crate) started_at: u64,
}

/// 印を読んだ結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MarkRead {
    Absent,
    Mark(Mark),
    /// 有るが読めない・形が壊れている。`modified` は file の mtime（読めれば）。
    Broken {
        why: String,
        modified: Option<SystemTime>,
    },
}

/// 1 つの process の生死。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Liveness {
    Alive,
    Gone,
    Unknown(String),
}

/// 印に持ち主が居る（か分からない）ときの判定。印が無い・持ち主がもう居ないときは判定が `None`（用意してよい）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Busy {
    /// 別の用意が生きている（か生死が分からない）。場所に触らずに待つ。文は log と見送りの理由。
    Wait(String),
    /// 待ちの上限を過ぎた・印の時刻が分からない・印を作れない。文は試行の `error`。
    Expired(String),
}

/// 印の生死を問い合わせる口（本番は [`os_liveness`]。単体の試験は差し替える）。
pub(crate) struct Probe<'a> {
    /// daemon の process が生きているか（pid と starttime。zombie は死んでいる）。
    pub(crate) daemon: &'a dyn Fn(ProcessId) -> Liveness,
    /// git の process group に生きた member がいるか。
    pub(crate) git: &'a dyn Fn(ProcessId) -> Liveness,
}

/// 本番の問い合わせ。
pub(crate) fn os_liveness() -> Probe<'static> {
    Probe {
        daemon: &daemon_liveness,
        git: &group_liveness,
    }
}

/// 印を見て、用意してよいか（`None`）・待つか・待つのをやめるかを決める（純粋。`now` は UNIX 秒）。
///
/// 自分の instance の印は daemon を見ない（自分は生きている。同じ process の中の worker の生死は `OffTickAnswers` が知り、
/// worker が走っていればこの判定まで来ない）。git は誰の印でも見る（打ち切りで切り離した git が残りうる）。
pub(crate) fn judge(
    read: &MarkRead,
    self_instance: &str,
    now: u64,
    probe: &Probe<'_>,
) -> Option<Busy> {
    let (busy, since) = match read {
        MarkRead::Absent => return None,
        MarkRead::Broken { why, modified } => {
            let Some(since) = modified.and_then(unix_secs) else {
                return Some(Busy::Expired(format!(
                    "preparation mark unreadable and its age unknown: {why}"
                )));
            };
            (format!("preparation mark unreadable: {why}"), since)
        }
        MarkRead::Mark(mark) => {
            let mut holders: Vec<(&str, ProcessId, Liveness)> = Vec::new();
            if mark.instance_id != self_instance {
                holders.push(("daemon", mark.daemon, (probe.daemon)(mark.daemon)));
            }
            if let Some(git) = mark.git {
                holders.push(("git", git, (probe.git)(git)));
            }
            let live: Vec<String> = holders
                .iter()
                .filter_map(|(what, p, l)| match l {
                    Liveness::Alive => Some(format!("{what} pid {} alive", p.pid)),
                    Liveness::Unknown(e) => Some(format!("{what} pid {} unknown ({e})", p.pid)),
                    Liveness::Gone => None,
                })
                .collect();
            if live.is_empty() {
                return None;
            }
            (
                format!(
                    "preparation by instance {} still running: {}",
                    mark.instance_id,
                    live.join(", ")
                ),
                mark.started_at,
            )
        }
    };
    let waited = now.saturating_sub(since);
    Some(if waited >= WAIT_LIMIT.as_secs() {
        Busy::Expired(format!(
            "{busy}; gave up after {waited} s (limit {} s, ADR 2026-12-13-tick-git-nfs-stall §25)",
            WAIT_LIMIT.as_secs()
        ))
    } else {
        Busy::Wait(busy)
    })
}

/// 印の file を読む。
pub(crate) fn read(path: &Path) -> MarkRead {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return MarkRead::Absent,
        Err(e) => return broken(path, e.to_string()),
    };
    match serde_json::from_slice::<Mark>(&bytes) {
        Ok(mark) if mark.daemon.pid > 1 && mark.git.is_none_or(|g| g.pid > 1) => {
            MarkRead::Mark(mark)
        }
        Ok(_) => broken(path, "pid 0 or 1 in the mark".into()),
        Err(e) => broken(path, e.to_string()),
    }
}

fn broken(path: &Path, why: String) -> MarkRead {
    let modified = std::fs::symlink_metadata(path)
        .and_then(|m| m.modified())
        .ok();
    MarkRead::Broken { why, modified }
}

/// worker が持つ自分の印（書いた file の場所と中身）。
pub(crate) struct Held {
    path: PathBuf,
    mark: Mark,
}

impl Held {
    /// 試行の dir `dir` の印を取る。印が無ければ自分の印を排他に作り（`create_new`）、有れば判定し、持ち主の居ない印は
    /// 退けて（rename で 1 者だけが成功する）作り直す。取れなければ判定を返す。
    pub(crate) fn take(dir: &Path, instance_id: &str, probe: &Probe<'_>) -> Result<Self, Busy> {
        let path = dir.join(MARK_FILE);
        let daemon = ProcessId::of(std::process::id()).ok_or_else(|| {
            Busy::Expired("preparation mark: cannot read this daemon's starttime".into())
        })?;
        let mark = Mark {
            instance_id: instance_id.to_string(),
            daemon,
            git: None,
            started_at: unix_secs(SystemTime::now()).unwrap_or(0),
        };
        // 退けた後に別の者が先に作れば、もう一度読んで判定する（高々数回。印を作る者が交互に退けあうことは無い）。
        for _ in 0..3 {
            match create_new(&path, &mark) {
                Ok(()) => return Ok(Self { path, mark }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => {
                    return Err(Busy::Expired(format!(
                        "preparation mark {}: {e}",
                        path.display()
                    )));
                }
            }
            let now = unix_secs(SystemTime::now()).unwrap_or(0);
            match judge(&read(&path), instance_id, now, probe) {
                None => evict(&path)?,
                Some(busy) => return Err(busy),
            }
        }
        Err(Busy::Wait(format!(
            "preparation mark {} keeps changing",
            path.display()
        )))
    }

    /// worker が起こした git を印に書く（tmp に書いて rename。読み手は前か後の完全な中身を見る）。書けなければ warn だけ
    /// （印には daemon が残るので、別の instance は daemon が生きている間は待つ）。
    pub(crate) fn record_git(&mut self, pid: u32) {
        let Some(git) = ProcessId::of(pid) else {
            tracing::warn!(pid, mark = %self.path.display(), "eval trials: could not read the starttime of the preparation git");
            return;
        };
        self.mark.git = Some(git);
        let tmp = self.path.with_extension("json.tmp");
        let written = serde_json::to_vec(&self.mark)
            .map_err(std::io::Error::other)
            .and_then(|body| std::fs::write(&tmp, body))
            .and_then(|()| std::fs::rename(&tmp, &self.path));
        if let Err(e) = written {
            tracing::warn!(pid, mark = %self.path.display(), error = %e, "eval trials: could not record the preparation git in the mark");
        }
    }

    /// 自分の git が全て返った後に印を消す。打ち切った git が残りうるとき（`keep`）は消さない（後の判定が git の生死を見る）。
    pub(crate) fn release(self, keep: bool) {
        if keep {
            tracing::info!(mark = %self.path.display(), "eval trials: keeping the preparation mark of a git that was cut off");
            return;
        }
        if let Err(e) = std::fs::remove_file(&self.path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(mark = %self.path.display(), error = %e, "eval trials: could not remove the preparation mark");
        }
    }
}

fn create_new(path: &Path, mark: &Mark) -> std::io::Result<()> {
    let body = serde_json::to_vec(mark).map_err(std::io::Error::other)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(&body)
}

/// 持ち主の居ない印を退ける。rename は 1 者だけが成功し、負けた者（`NotFound`）は作り直しから読み直す。
fn evict(path: &Path) -> Result<(), Busy> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let aside = path.with_extension(format!("stale-{}-{nanos}", std::process::id()));
    match std::fs::rename(path, &aside) {
        Ok(()) => {
            tracing::info!(mark = %path.display(), "eval trials: removed a preparation mark whose owner is gone");
            let _ = std::fs::remove_file(&aside);
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Busy::Expired(format!(
            "preparation mark {}: cannot remove a stale mark: {e}",
            path.display()
        ))),
    }
}

fn unix_secs(t: SystemTime) -> Option<u64> {
    t.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

/// daemon の process の生死（pid と starttime が合い、zombie でない）。
pub(crate) fn daemon_liveness(p: ProcessId) -> Liveness {
    match i32::try_from(p.pid) {
        Ok(pid) if same_process_alive(pid, p.starttime) => Liveness::Alive,
        Ok(_) => Liveness::Gone,
        Err(_) => Liveness::Unknown(format!("pid {} out of range", p.pid)),
    }
}

/// git の process group の生死。長（`p`）が生きていれば生きている。長の pid が別の process に再利用されていれば（starttime が
/// 違う）死んでいる（Linux は group の番号を、member が 1 つでも居る間は pid に再利用しない）。長が居ない・zombie なら、
/// group に signal 0 を送って member（`git worktree add` が起こした `git` の子など）が残っているかを見る。
pub(crate) fn group_liveness(p: ProcessId) -> Liveness {
    let Ok(pid) = i32::try_from(p.pid) else {
        return Liveness::Unknown(format!("pid {} out of range", p.pid));
    };
    if same_process_alive(pid, p.starttime) {
        return Liveness::Alive;
    }
    if process_starttime(pid).is_some_and(|st| st != p.starttime) {
        return Liveness::Gone;
    }
    match killpg(Pid::from_raw(pid), None) {
        Ok(()) => Liveness::Alive,
        Err(Errno::ESRCH) => Liveness::Gone,
        Err(e) => Liveness::Unknown(e.to_string()),
    }
}

#[cfg(test)]
mod tests;
