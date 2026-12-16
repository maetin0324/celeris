//! ADR 2026-12-13-tick-git-nfs-stall §25: 用意の印の判定と生死。
//!
//! 守る不変条件: 印の持ち主（daemon と git の process group）のどれかが生きている・生死が分からない間は用意しない（待つ）。
//! 持ち主が全て居ない印は用意してよい。待ちは印の時刻から [`WAIT_LIMIT`] で終わる。読めない印も同じ上限で終わる。
//! 既存の試験は印を持たない（§23 までの用意は同じ process の worker の生死しか見ない）ので、どれも検出できない。

use super::*;

const SELF: &str = "01SELF";
const OLD: &str = "01OLD";
const NOW: u64 = 1_000_000;

fn pid(pid: u32) -> ProcessId {
    ProcessId { pid, starttime: 7 }
}

fn mark(instance_id: &str, git: Option<u32>, started_at: u64) -> MarkRead {
    MarkRead::Mark(Mark {
        instance_id: instance_id.into(),
        daemon: pid(100),
        git: git.map(pid),
        started_at,
    })
}

fn probe<'a>(
    daemon: &'a dyn Fn(ProcessId) -> Liveness,
    git: &'a dyn Fn(ProcessId) -> Liveness,
) -> Probe<'a> {
    Probe { daemon, git }
}

fn alive(_: ProcessId) -> Liveness {
    Liveness::Alive
}

fn gone(_: ProcessId) -> Liveness {
    Liveness::Gone
}

fn unknown(_: ProcessId) -> Liveness {
    Liveness::Unknown("EPERM".into())
}

fn is_wait(v: &Option<Busy>) -> bool {
    matches!(v, Some(Busy::Wait(_)))
}

fn is_expired(v: &Option<Busy>) -> bool {
    matches!(v, Some(Busy::Expired(_)))
}

/// 旧い daemon が終わり git の子だけが残る: daemon が居なくても git の group が生きていれば待つ。
#[test]
fn waits_while_the_git_outlives_its_daemon() {
    let v = judge(
        &mark(OLD, Some(200), NOW - 10),
        SELF,
        NOW,
        &probe(&gone, &alive),
    );
    assert!(is_wait(&v), "{v:?}");
    let Some(Busy::Wait(why)) = v else { return };
    assert!(
        why.contains("git pid 200 alive") && why.contains(OLD),
        "{why}"
    );
}

/// git を起こす前の段（前の作業ツリーの削除）: 別の instance の daemon が生きていれば待つ。
#[test]
fn waits_while_another_daemon_prepares_before_its_git() {
    let v = judge(&mark(OLD, None, NOW - 10), SELF, NOW, &probe(&alive, &gone));
    assert!(is_wait(&v), "{v:?}");
}

/// 持ち主が死んで印だけが残る: daemon も git も居なければ用意してよい。
#[test]
fn free_when_every_owner_is_gone() {
    assert_eq!(
        judge(
            &mark(OLD, Some(200), NOW - 10),
            SELF,
            NOW,
            &probe(&gone, &gone)
        ),
        None
    );
    assert_eq!(
        judge(&mark(OLD, None, NOW - 10), SELF, NOW, &probe(&gone, &gone)),
        None
    );
    assert_eq!(
        judge(&MarkRead::Absent, SELF, NOW, &probe(&alive, &alive)),
        None
    );
}

/// 自分の印（前の worker が残した）は daemon（自分）を見ず、git だけを見る。
#[test]
fn own_mark_looks_only_at_the_git() {
    assert_eq!(
        judge(
            &mark(SELF, None, NOW - 10),
            SELF,
            NOW,
            &probe(&alive, &gone)
        ),
        None
    );
    let v = judge(
        &mark(SELF, Some(200), NOW - 10),
        SELF,
        NOW,
        &probe(&alive, &alive),
    );
    assert!(is_wait(&v), "打ち切りで切り離した自分の git が残る: {v:?}");
}

/// 生死が分からない（signal 0 が ESRCH 以外で失敗した）ときは生きている側に倒して待つ。
#[test]
fn unknown_liveness_waits() {
    let v = judge(
        &mark(OLD, Some(200), NOW - 10),
        SELF,
        NOW,
        &probe(&gone, &unknown),
    );
    assert!(is_wait(&v), "{v:?}");
}

/// 待ちの上限: 印の時刻から `WAIT_LIMIT` を過ぎても持ち主が生きていれば、待つのをやめる。
#[test]
fn gives_up_after_the_wait_limit() {
    let limit = WAIT_LIMIT.as_secs();
    let v = judge(
        &mark(OLD, Some(200), NOW - limit + 1),
        SELF,
        NOW,
        &probe(&gone, &alive),
    );
    assert!(is_wait(&v), "{v:?}");
    let v = judge(
        &mark(OLD, Some(200), NOW - limit),
        SELF,
        NOW,
        &probe(&gone, &alive),
    );
    assert!(is_expired(&v), "{v:?}");
    let Some(Busy::Expired(why)) = v else { return };
    assert!(why.contains("gave up after 900 s"), "{why}");
}

/// 読めない・壊れた印は持ち主が分からないので待ち、file の mtime から同じ上限で待つのをやめる。mtime も読めなければ待たない。
#[test]
fn broken_mark_waits_until_the_limit_from_its_mtime() {
    let at = |secs: u64| Some(UNIX_EPOCH + Duration::from_secs(secs));
    let broken = |modified| MarkRead::Broken {
        why: "expected value".into(),
        modified,
    };
    let v = judge(&broken(at(NOW - 10)), SELF, NOW, &probe(&gone, &gone));
    assert!(is_wait(&v), "{v:?}");
    let v = judge(
        &broken(at(NOW - WAIT_LIMIT.as_secs())),
        SELF,
        NOW,
        &probe(&gone, &gone),
    );
    assert!(is_expired(&v), "{v:?}");
    let v = judge(&broken(None), SELF, NOW, &probe(&gone, &gone));
    assert!(is_expired(&v), "{v:?}");
}

/// file の読み: 無い・形の壊れた・pid 0 の印。
#[test]
fn read_tells_absent_broken_and_valid_marks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(MARK_FILE);
    assert_eq!(read(&path), MarkRead::Absent);
    std::fs::write(&path, b"{\"instance_id\":").unwrap();
    assert!(matches!(
        read(&path),
        MarkRead::Broken {
            modified: Some(_),
            ..
        }
    ));
    let zero = r#"{"instance_id":"x","daemon":{"pid":0,"starttime":1},"git":null,"started_at":1}"#;
    std::fs::write(&path, zero).unwrap();
    assert!(matches!(read(&path), MarkRead::Broken { .. }));
    let ok = r#"{"instance_id":"x","daemon":{"pid":5,"starttime":1},"git":{"pid":6,"starttime":2},"started_at":1}"#;
    std::fs::write(&path, ok).unwrap();
    assert_eq!(read(&path), mark_of("x", 5, Some(6)));
}

fn mark_of(instance_id: &str, daemon: u32, git: Option<u32>) -> MarkRead {
    MarkRead::Mark(Mark {
        instance_id: instance_id.into(),
        daemon: ProcessId {
            pid: daemon,
            starttime: 1,
        },
        git: git.map(|pid| ProcessId { pid, starttime: 2 }),
        started_at: 1,
    })
}

/// 印を取る・git を書く・消す。生きている別の instance の印は取らず、持ち主の居ない印は退けて取る。
#[test]
fn take_record_and_release() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(MARK_FILE);
    let mut held = Held::take(dir.path(), SELF, &probe(&gone, &gone)).expect("no mark");
    let MarkRead::Mark(m) = read(&path) else {
        panic!("mark written")
    };
    assert_eq!(m.instance_id, SELF);
    assert_eq!(m.daemon.pid, std::process::id());
    assert_eq!(m.git, None);

    let child = std::process::Command::new("true").spawn().unwrap();
    let git_pid = child.id();
    held.record_git(git_pid);
    let MarkRead::Mark(m) = read(&path) else {
        panic!("mark rewritten")
    };
    assert_eq!(m.git.map(|g| g.pid), Some(git_pid));
    let mut child = child;
    child.wait().unwrap();

    let other = Held::take(dir.path(), OLD, &probe(&alive, &gone));
    assert!(
        matches!(other, Err(Busy::Wait(_))),
        "生きている持ち主の印は取らない"
    );
    let other =
        Held::take(dir.path(), OLD, &probe(&gone, &gone)).expect("持ち主の居ない印は退けて取る");
    let MarkRead::Mark(m) = read(&path) else {
        panic!("mark replaced")
    };
    assert_eq!(m.instance_id, OLD);
    other.release(true);
    assert!(path.exists(), "打ち切った git が残りうるときは消さない");
    let again = Held::take(dir.path(), SELF, &probe(&gone, &gone)).expect("take");
    again.release(false);
    assert_eq!(read(&path), MarkRead::Absent);
    drop(held);
}

/// OS の問い合わせ: 生きている process の group は生きている、回収した子の group と starttime の違う pid（再利用）は死んでいる。
/// 長が終わっても group の member（`git` が起こした子）が残れば生きている。member は FIFO の読みで止め、実時間に依らない。
#[test]
fn group_liveness_follows_the_members_and_detects_pid_reuse() {
    use std::os::unix::process::CommandExt as _;
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("gate");
    nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).unwrap();
    // 長（sh）は member（subshell。job control の無い sh では同じ group）を背景に起こしてから終わる。member は FIFO で止まる。
    let script = format!("( read _l < '{fifo}' ) & exit 0", fifo = fifo.display());
    let mut leader = std::process::Command::new("sh")
        .args(["-c", &script])
        .process_group(0)
        .spawn()
        .unwrap();
    let id = ProcessId::of(leader.id()).expect("leader starttime");
    assert_eq!(group_liveness(id), Liveness::Alive);
    // 長を回収した（/proc に無い）。member は長が終わる前に起こされている。
    leader.wait().unwrap();
    assert_eq!(
        group_liveness(id),
        Liveness::Alive,
        "member が残る間は生きている"
    );
    assert_eq!(
        daemon_liveness(id),
        Liveness::Gone,
        "daemon の判定は長だけを見る"
    );
    // 書き手の open は member が読みに開くまで待つ（出来事待ち）。1 行で member を終わらせる。
    let mut opener = std::fs::OpenOptions::new().write(true).open(&fifo).unwrap();
    use std::io::Write as _;
    writeln!(opener, "open").unwrap();

    let mut done = std::process::Command::new("true").spawn().unwrap();
    let done_id = ProcessId::of(done.id()).expect("starttime");
    done.wait().unwrap();
    assert_eq!(group_liveness(done_id), Liveness::Gone);
    let me = ProcessId::of(std::process::id()).unwrap();
    let reused = ProcessId {
        pid: me.pid,
        starttime: me.starttime + 1,
    };
    assert_eq!(group_liveness(reused), Liveness::Gone, "pid の再利用");
    assert_eq!(daemon_liveness(reused), Liveness::Gone);
    assert_eq!(daemon_liveness(me), Liveness::Alive);
}
