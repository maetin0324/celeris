//! ADR 2026-12-13-tick-git-nfs-stall §16: `run` は名目の上限で SIGKILL を送った後、`KILL_GRACE` を超えて子を待たない。
//! SIGKILL が効かない子（NFS の D state の git）と、子の終了の後も pipe を握り続ける孫は切り離し、pid と command を warn に出す。
//!
//! 守る不変条件: 「`run` は `timeout + KILL_GRACE` を超えて呼び出し元を止めない」と「切り離した子は、終わったときに回収される
//! （zombie を残さない）」。既存の `run_wait_tests` と delivery の試験は、SIGKILL で終わる子（FIFO の `read` で止まる sh・fake git）
//! しか使わないので、SIGKILL の後の待ち（終了待ち・pipe の読み切り）が返らない場合を検出できない。
//!
//! 「SIGKILL が効かない」は `PATH` の先頭に置いた何もしない `kill`（`kill_group`・`kill_pid` が起こす `kill(1)`）で作る。子は
//! FIFO の `read` で止まり（CPU を使わない）、試験が gate を開けるまで終わらない。名目の上限は子が決して先に終わらない場面にだけ
//! 当てるので、成否は時刻に依らない。`LIMIT` は「返らない」を失敗として報告するための上限で、成否を経過時間で決めない。
//! nextest は試験ごとに process を分けるので、`PATH` の差し替えは他の試験に届かない。
use super::*;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Condvar};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

/// 「返らない」を失敗として報告するまでの上限（診断用）。直した後の `run` は名目の上限 + `KILL_GRACE` で返る。
const LIMIT: Duration = Duration::from_secs(30);
/// 名目の上限。子は gate が開くまで終わらないので、必ずこの上限で打ち切りになる。
const TIMEOUT: Duration = Duration::from_millis(300);

/// 全 level の event を 1 行ずつ溜める subscriber。行が増えるたびに待っている試験を起こす。
#[derive(Clone, Default)]
struct Capture(Arc<(Mutex<Vec<String>>, Condvar)>);

struct Fields<'a>(&'a mut String);

impl Visit for Fields<'_> {
    fn record_debug(&mut self, f: &Field, v: &dyn std::fmt::Debug) {
        let _ = write!(self.0, " {}={v:?}", f.name());
    }
}

impl Subscriber for Capture {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, e: &Event<'_>) {
        let mut line = format!("{}:", e.metadata().level());
        e.record(&mut Fields(&mut line));
        let (lines, changed) = &*self.0;
        lines.lock().unwrap().push(line);
        changed.notify_all();
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

impl Capture {
    fn lines(&self) -> Vec<String> {
        self.0.0.lock().unwrap().clone()
    }

    /// `pred` に合う行が出るまで待つ（出来事待ち。`limit` は失敗のときだけの上限）。
    fn wait_for(&self, limit: Duration, pred: impl Fn(&str) -> bool) -> Option<String> {
        let (lines, changed) = &*self.0;
        let guard = lines.lock().unwrap();
        let (guard, _) = changed
            .wait_timeout_while(guard, limit, |l| !l.iter().any(|x| pred(x)))
            .unwrap();
        guard.iter().find(|x| pred(x)).cloned()
    }
}

/// 試験の一時 dir: 子が止まる FIFO の gate、子が自分の pid を書く file、何もしない `kill`。
struct Fixture {
    dir: tempfile::TempDir,
    gate: std::fs::File,
    saved_path: std::ffi::OsString,
}

impl Fixture {
    /// `PATH` の先頭に何もしない `kill` を置く（SIGKILL が効かない子を模す）。
    fn without_kill() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("gate");
        assert!(
            Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        // O_RDWR で開いておくと、子の `read _ < gate` の open は止まらず、`read` が gate の 1 行を待つ。
        let gate = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&fifo)
            .unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let kill = bin.join("kill");
        fs::write(&kill, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&kill, fs::Permissions::from_mode(0o755)).unwrap();
        let saved_path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![bin];
        paths.extend(std::env::split_paths(&saved_path));
        // SAFETY: nextest は試験ごとに process を分ける。`run` の thread を起こす前と、drop（全て join した後）だけで変える。
        unsafe { std::env::set_var("PATH", std::env::join_paths(paths).unwrap()) };
        Fixture {
            dir,
            gate,
            saved_path,
        }
    }

    fn path(&self, name: &str) -> String {
        self.dir.path().join(name).display().to_string()
    }

    /// gate を開けて、止まっている `read` を `n` 本終わらせる。
    fn release(&self, n: usize) {
        for _ in 0..n {
            let _ = (&self.gate).write_all(b"open\n");
        }
    }

    /// 子が書いた自分の pid（子は gate で止まる前に書く。書くまで待つ）。
    fn pid(&self) -> u32 {
        let file = self.dir.path().join("pid");
        let started = Instant::now();
        loop {
            if let Some(pid) = fs::read_to_string(&file)
                .ok()
                .and_then(|s| s.trim().parse().ok())
            {
                return pid;
            }
            assert!(started.elapsed() < LIMIT, "the child never wrote its pid");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.release(4);
        // SAFETY: without_kill と同じ。
        unsafe { std::env::set_var("PATH", &self.saved_path) };
    }
}

/// `run` を別 thread で起こし、`LIMIT` までに返ったかと、そのときの `alive` の観測を返す。返らなければ gate を開けて
/// 子を終わらせ、thread を join してから `false` を返す（失敗の試験が thread を置き去りにしない）。
fn run_observed(
    fx: &Fixture,
    script: &str,
    capture: &Capture,
    observe: impl FnOnce() -> bool,
) -> (bool, bool, CmdOutput) {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", script]);
    let sink = capture.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let out = tracing::subscriber::with_default(sink, || run(cmd, TIMEOUT, None, None));
        let _ = tx.send(());
        out
    });
    let returned = rx.recv_timeout(LIMIT).is_ok();
    let seen = returned && observe();
    if !returned {
        fx.release(4);
    }
    let out = worker
        .join()
        .expect("run thread")
        .expect("spawn sh with a fake kill");
    (returned, seen, out)
}

fn alive(pid: u32) -> bool {
    // 回収されていない zombie（`Z`）も生きているとは数えない。
    fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|s| {
            s.rsplit_once(") ")
                .and_then(|(_, rest)| rest.chars().next())
        })
        .is_some_and(|state| state != 'Z')
}

/// SIGKILL が効かず、終わらない子（D state の git を模す）→ `run` は上限と grace の後に打ち切りで返り、warn に pid と command を
/// 出す。子は生きたまま切り離され、gate を開けて子が終わると、切り離した終了待ちが回収して info を出す（zombie を残さない）。
#[test]
fn kill_grace_unkillable_child_is_detached_with_pid_and_command() {
    let fx = Fixture::without_kill();
    let capture = Capture::default();
    let script = format!(
        "echo $$ > '{}'; read _ < '{}'",
        fx.path("pid"),
        fx.path("gate")
    );
    let (returned, alive_at_return, out) = run_observed(&fx, &script, &capture, || {
        let pid = fx.pid();
        alive(pid)
    });
    assert!(
        returned,
        "run must return within timeout + KILL_GRACE although SIGKILL did not end the child; logs: {:?}",
        capture.lines()
    );
    let pid = fx.pid();
    assert!(
        alive_at_return,
        "the child must still run (detached, not killed)"
    );
    assert!(out.timed_out);
    assert!(!out.ok);
    assert_eq!(out.code, None);
    let warn = capture
        .lines()
        .into_iter()
        .find(|l| l.starts_with("WARN:") && l.contains("detached"))
        .unwrap_or_else(|| panic!("no detach warn: {:?}", capture.lines()));
    assert!(warn.contains(&format!("pid={pid}")), "{warn}");
    assert!(
        warn.contains("read _ <"),
        "the command must be logged: {warn}"
    );
    assert!(warn.contains("exited=false"), "{warn}");

    fx.release(1);
    let reaped = capture.wait_for(LIMIT, |l| {
        l.starts_with("INFO:") && l.contains("reaped") && l.contains(&format!("pid={pid}"))
    });
    assert!(
        reaped.is_some(),
        "the detached wait must reap the child once it ends: {:?}",
        capture.lines()
    );
    assert!(
        !std::path::Path::new(&format!("/proc/{pid}")).exists(),
        "a reaped child leaves no zombie"
    );
}

/// 子は自分で終わるが、SIGKILL の効かない孫が stdout・stderr を握り続ける → 終了の後の読み切りも上限と grace で打ち切り、
/// 切り離す（`exited=true`）。直す前は子の終了の後の `join` が上限なく待っていた。
#[test]
fn kill_grace_pipe_held_after_the_child_exits_is_detached() {
    let fx = Fixture::without_kill();
    let capture = Capture::default();
    let script = format!(
        "echo $$ > '{}'; sh -c \"read _ < '{}'\" & exit 0",
        fx.path("pid"),
        fx.path("gate")
    );
    let (returned, _, out) = run_observed(&fx, &script, &capture, || true);
    assert!(
        returned,
        "run must return within timeout + KILL_GRACE although a grandchild holds the pipes; logs: {:?}",
        capture.lines()
    );
    let pid = fx.pid();
    assert!(out.timed_out);
    assert!(!out.ok);
    let warn = capture
        .lines()
        .into_iter()
        .find(|l| l.starts_with("WARN:") && l.contains("detached"))
        .unwrap_or_else(|| panic!("no detach warn: {:?}", capture.lines()));
    assert!(warn.contains(&format!("pid={pid}")), "{warn}");
    assert!(warn.contains("exited=true"), "{warn}");
    assert!(
        !std::path::Path::new(&format!("/proc/{pid}")).exists(),
        "the child itself was reaped before the pipes were given up"
    );
}

/// 子は自分で終わり、同じ group の孫が pipe を握る。`kill` は本物 → 上限で group に SIGKILL が届き、孫が死んで pipe が閉じる。
/// 切り離さずに打ち切りで返る（grace を使い切らない。warn は出ない）。
#[test]
fn kill_grace_group_kill_ends_a_grandchild_holding_the_pipes() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("gate");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let gate = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&fifo)
        .unwrap();
    let capture = Capture::default();
    let mut cmd = Command::new("sh");
    cmd.args([
        "-c",
        &format!("sh -c \"read _ < '{}'\" & exit 0", fifo.display()),
    ]);
    let sink = capture.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let out = tracing::subscriber::with_default(sink, || run(cmd, TIMEOUT, None, None));
        let _ = tx.send(());
        out
    });
    let returned = rx.recv_timeout(LIMIT).is_ok();
    if !returned {
        let _ = (&gate).write_all(b"open\n");
    }
    let out = worker.join().expect("run thread").expect("spawn sh");
    assert!(
        returned,
        "the group kill must end the grandchild that holds the pipes"
    );
    assert!(out.timed_out);
    assert!(!out.ok);
    assert!(
        !capture.lines().iter().any(|l| l.contains("detached")),
        "nothing is detached when SIGKILL works: {:?}",
        capture.lines()
    );
}
