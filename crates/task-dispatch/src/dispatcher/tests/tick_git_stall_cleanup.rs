//! ADR 2026-12-13-tick-git-nfs-stall §17: 中止・終端の作業場所の片付けの git が返らない間も `Dispatcher::tick` が返る
//! （tick loop の次の `Supervisor::step` が heartbeat を打てる）ことを、FIFO で止める偽の git で決定的に確かめる。
//!
//! 守る不変条件: tick の thread は片付けの git（`worktree remove`・`branch -D`・`status --porcelain`）の終わりを待たない。
//! 既存の片付けの試験（`git_workspace.rs`）は速い local の git を使い、git を止めないので検出できない。
//! 評価 run の片付け（`eval_trial_dispatch.rs` の `tick_git_stall_eval_cleanup_*`）も、ここの [`GitGate`] を使う。
use super::*;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::sync::mpsc::{RecvTimeoutError, channel};

/// 失敗を検出するための観測の上限。git は gate を開けるまで返らないので、成否は時間に依らない（上限は保険）。
const OBSERVE: Duration = Duration::from_secs(5);

/// `PATH` の先頭に置く偽の git。`arm` の後、引数に `pattern` を含む呼び出しだけ FIFO から 1 行読むまで止め、
/// それ以外（と `arm` の前の全て）は本物の git に委ねる。止める前に印の file（`blocked.<pid>`）を置く（[`GitGate::blocked`]）。
pub(super) struct GitGate {
    dir: tempfile::TempDir,
    pipe: std::fs::File,
    saved_path: std::ffi::OsString,
}

impl GitGate {
    pub(super) fn install(pattern: &str) -> Self {
        let saved_path = std::env::var_os("PATH").expect("PATH");
        let real = std::env::split_paths(&saved_path)
            .map(|dir| dir.join("git"))
            .find(|path| path.is_file())
            .expect("git on PATH");
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("gate");
        nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).unwrap();
        let script = format!(
            "#!/bin/sh\ncase \" $* \" in *\" {pattern} \"*) if [ -e '{armed}' ]; then echo \"$*\" > '{marks}/blocked.'$$; read _line < '{fifo}'; fi ;; esac\nexec '{real}' \"$@\"\n",
            armed = dir.path().join("armed").display(),
            marks = dir.path().display(),
            fifo = fifo.display(),
            real = real.display(),
        );
        let shim = dir.path().join("git");
        std::fs::write(&shim, script).unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
        // 読み書きで開くと読み手が居なくても開ける（Linux）。書いた 1 行が止まった git を 1 本通す。
        let pipe = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&fifo)
            .unwrap();
        let path = std::env::join_paths(
            std::iter::once(dir.path().to_path_buf()).chain(std::env::split_paths(&saved_path)),
        )
        .unwrap();
        // SAFETY: nextest は試験ごとに process を分ける。PATH を読むのはこの試験が起こす git の子だけ。
        unsafe { std::env::set_var("PATH", path) };
        Self {
            dir,
            pipe,
            saved_path,
        }
    }

    pub(super) fn arm(&self) {
        std::fs::write(self.dir.path().join("armed"), b"").unwrap();
    }

    /// 以後の git を止めない（止まっている git はそのまま）。
    pub(super) fn disarm(&self) {
        std::fs::remove_file(self.dir.path().join("armed")).unwrap();
    }

    /// `arm` の後に止まった（止まっている）git の数（出来事待ちに使う）。
    pub(super) fn blocked(&self) -> usize {
        std::fs::read_dir(self.dir.path())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .is_ok_and(|e| e.file_name().to_string_lossy().starts_with("blocked."))
            })
            .count()
    }

    /// `arm` の後に止まった（止まっている）git の引数（印の file に残した `$*`。どの git が止まったかを確かめる）。
    pub(super) fn blocked_args(&self) -> Vec<String> {
        std::fs::read_dir(self.dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("blocked."))
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .map(|s| s.trim().to_string())
            .collect()
    }

    /// `kill(1)` を何もしない物に差し替える。上限つきの起動（`task_ops::changes::run`）の SIGKILL が届かず、止まった git は NFS の
    /// D state の git と同じく `KILL_GRACE` の後に切り離される（§16）。
    pub(super) fn ignore_kill(&self) {
        let kill = self.dir.path().join("kill");
        std::fs::write(&kill, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&kill, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// 止まっている（これから止まる）git を `n` 本通す。
    pub(super) fn release(&self, n: usize) {
        let mut pipe = self.pipe.try_clone().unwrap();
        for _ in 0..n {
            writeln!(pipe, "open").unwrap();
        }
    }
}

impl Drop for GitGate {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.dir.path().join("armed"));
        let _ = self.pipe.write_all(b"open\nopen\nopen\nopen\n");
        // SAFETY: 上と同じ（試験の process の中だけ）。
        unsafe { std::env::set_var("PATH", &self.saved_path) };
    }
}

/// `tick` を 1 回呼ぶ。`OBSERVE` を過ぎても返らなければ、tick が返るまで `OBSERVE` ごとに gate を 1 本開けて tick を返させ
/// （同じ tick が止まる git を 2 本以上待っても試験が終わる）、`true`（tick が git を待った）を返す。
pub(super) fn tick_waited_for_git(d: &mut Dispatcher, gate: &GitGate) -> bool {
    tick_waited_longer_than(d, gate, OBSERVE)
}

/// [`tick_waited_for_git`] の観測の上限を `observe` にした形（上限つきの git を tick が待つ所は、その上限より長く観測する）。
pub(super) fn tick_waited_longer_than(
    d: &mut Dispatcher,
    gate: &GitGate,
    observe: Duration,
) -> bool {
    let mut opener = gate.pipe.try_clone().unwrap();
    let (done, finished) = channel::<()>();
    let watchdog = std::thread::spawn(move || {
        let mut waited = false;
        while let Err(RecvTimeoutError::Timeout) = finished.recv_timeout(observe) {
            let _ = writeln!(opener, "open");
            waited = true;
        }
        waited
    });
    d.tick().unwrap();
    let _ = done.send(());
    watchdog.join().unwrap()
}

/// 中止した task の `worktree remove` が返らない間も tick は返り、git が返った後に worktree とブランチが消える。
#[tokio::test]
async fn tick_git_stall_cancel_cleanup_tick_returns_while_worktree_remove_blocks() {
    let gate = GitGate::install("worktree remove");
    let repo_dir = tempfile::tempdir().unwrap();
    init_test_repo(repo_dir.path());
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = git_task(
        repo_dir.path(),
        None,
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
    );
    store.insert(&task).unwrap();
    // 質問で止まる run（`blocked`）にして、終端になる前に中止できるようにする。
    let adapter = Arc::new(InstantAdapter {
        terminal: Terminal::Question {
            usage: None,
            text: "どちらで進めますか".into(),
        },
        delay: Duration::ZERO,
    });
    let mut d = worktree_dispatcher(store.clone(), adapter, root.path(), None);
    run_until_idle(&mut d, 60).await;
    let tree = root.path().join(task.id.to_string()).join("tree");
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Blocked);
    assert!(tree.is_dir());
    store
        .apply_transition(task.id, task_core::Trigger::Cancel, None)
        .unwrap();

    gate.arm();
    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "tick は片付けの git（worktree remove）の終わりを待たない"
    );
    assert!(tree.is_dir(), "git が返るまで worktree は残る");
    assert!(d.maint.workspace_cleanup_running());
    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "片付けの worker が走っている間の tick も返る"
    );
    assert!(
        d.maint.workspace_cleanup_running(),
        "走っている間は 2 本目を起こさない（同じ worker が git を待っている）"
    );

    gate.release(1);
    d.maint.join_workspace_cleanup();
    assert!(!tree.exists(), "git が返った後に worktree が消える");
    assert!(
        !git_ok(
            repo_dir.path(),
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("refs/heads/celeris/{}", task.id)
            ]
        ),
        "ブランチも消える"
    );
}
