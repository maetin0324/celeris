//! ADR 2026-12-13-tick-git-nfs-stall §19: `local_worktree` の上限つきの git 起動は `task_ops::changes::run` を通り、SIGKILL でも
//! 終わらない git は `KILL_GRACE` の後に切り離して打ち切りで返る（§16 の扱い）。
//!
//! 守る不変条件: 「`git_within` は名目の上限 + `KILL_GRACE` を超えて呼び出し元を止めない」と「呼び出し元は打ち切り（`timed_out`）と
//! git の失敗（exit code と stderr）を区別できる」。既存の `local_worktree` の試験は本物の git がすぐ返る場面しか使わないので、
//! SIGKILL の後に子が返らない場合（直す前の `git_within` は `rx.recv()` で上限なく待った）を検出できない。
//!
//! 偽の git は `PATH` の先頭の台本で、引数 `hang` のときは孫を `setsid` で別の session に置いて stdout・stderr を握らせ、本人も
//! FIFO の `read` で止まる（CPU を使わない）。`PATH` の先頭の何もしない `kill` で、`kill(1)` で送る SIGKILL を効かなくする。
//! 直す前の code は `nix` の `killpg` で本人を殺すが、別の session の孫が pipe を握るので `wait_with_output` が返らない。
//! 名目の上限は git が決して先に終わらない場面にだけ当てるので、成否は時刻に依らない。`LIMIT` は「返らない」を失敗として
//! 報告するための上限で、成否を経過時間で決めない。nextest は試験ごとに process を分けるので、`PATH` の差し替えは他の試験に届かない。
use super::*;
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;

/// 「返らない」を失敗として報告するまでの上限（診断用）。直した後の起動は名目の上限 + `KILL_GRACE`（5 s）で返る。
const LIMIT: Duration = Duration::from_secs(30);
/// 名目の上限。偽の git は gate が開くまで終わらないので、必ずこの上限で打ち切りになる。
const TIMEOUT: Duration = Duration::from_millis(300);

/// `PATH` の先頭の偽の git と何もしない `kill`、git を止める FIFO の gate。
struct FakeGit {
    dir: tempfile::TempDir,
    gate: std::fs::File,
    saved_path: std::ffi::OsString,
}

impl FakeGit {
    fn install() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let fifo = dir.path().join("gate");
        nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).expect("mkfifo");
        // O_RDWR で開くと、子の `read _ < gate` の open は止まらず、`read` が gate の 1 行を待つ。
        let gate = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&fifo)
            .expect("open the gate");
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).expect("mkdir bin");
        let script = format!(
            "#!/bin/sh\n\
             case \" $* \" in\n\
             *\" hang \"*|*\"/hang \"*) setsid sh -c \"read _ < '{fifo}'\" & read _ < '{fifo}'; exit 0 ;;\n\
             *\" fail \"*) echo 'fatal: unable to read the object' >&2; exit 128 ;;\n\
             esac\n\
             exit 2\n",
            fifo = fifo.display(),
        );
        for (name, body) in [("git", script.as_str()), ("kill", "#!/bin/sh\nexit 0\n")] {
            let path = bin.join(name);
            std::fs::write(&path, body).expect("write the fake tool");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .expect("chmod the fake tool");
        }
        let saved_path = std::env::var_os("PATH").unwrap_or_default();
        let path =
            std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&saved_path)))
                .expect("PATH");
        // SAFETY: nextest は試験ごとに process を分ける。git の thread を起こす前と、drop だけで変える。
        unsafe { std::env::set_var("PATH", path) };
        FakeGit {
            dir,
            gate,
            saved_path,
        }
    }

    /// 止まっている `read` を `n` 本終わらせる。
    fn release(&self, n: usize) {
        for _ in 0..n {
            let _ = (&self.gate).write_all(b"open\n");
        }
    }
}

impl Drop for FakeGit {
    fn drop(&mut self) {
        self.release(4);
        // SAFETY: install と同じ。
        unsafe { std::env::set_var("PATH", &self.saved_path) };
    }
}

/// SIGKILL でも終わらず、別の session の孫が pipe を握る git → `git_within` は上限と grace の後に打ち切り（`timed_out`）で返る。
/// 直す前の `git_within` は SIGKILL の後の `rx.recv()` で上限なく待つので、`LIMIT` までに返らずに落ちる。
#[test]
fn git_within_returns_after_the_grace_when_git_survives_sigkill() {
    let fake = FakeGit::install();
    let repo = fake.dir.path().to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let out = git_within(&repo, &["hang"], TIMEOUT);
        let _ = tx.send(());
        out
    });
    let returned = rx.recv_timeout(LIMIT).is_ok();
    // 偽の git 本人と孫の 2 本の `read` を終わらせる（返らなかったときも thread を置き去りにしない）。
    fake.release(2);
    let out = worker.join().expect("git thread");
    assert!(
        returned,
        "git_within must return within the timeout and the kill grace although SIGKILL did not end git"
    );
    let out = out.expect("the fake git started");
    assert!(out.timed_out, "a git that never answered is a timeout");
    assert!(!out.ok);
    assert_eq!(out.code, None, "no exit status was seen before the cut");
}

/// git が答えて失敗した（exit 128 と stderr）ときは打ち切りではない。呼び出し元は `timed_out` と exit code で 2 つを区別でき、
/// probe はそれぞれを「答え無し」と「git の答え（stderr）」に分ける（`probe_answer`）。
#[test]
fn git_within_tells_a_timeout_from_a_git_failure() {
    let fake = FakeGit::install();
    let repo = fake.dir.path().to_path_buf();
    let failed = git_within(&repo, &["fail"], LIMIT).expect("the fake git started");
    assert!(!failed.timed_out);
    assert!(!failed.ok);
    assert_eq!(failed.code, Some(128));
    assert!(failed.stderr.contains("fatal: unable to read the object"));
    let answered = probe_answer(&["fail"], Some(failed)).expect("git answered");
    assert_eq!(answered.code, Some(128), "the caller reads the git failure");

    let (tx, rx) = std::sync::mpsc::channel();
    let worker = {
        let repo = repo.clone();
        std::thread::spawn(move || {
            let out = git_within(&repo, &["hang"], TIMEOUT);
            let _ = tx.send(());
            out
        })
    };
    let returned = rx.recv_timeout(LIMIT).is_ok();
    fake.release(2);
    let hung = worker.join().expect("git thread");
    assert!(
        returned,
        "the cut must come within the timeout and the kill grace"
    );
    let error = probe_answer(&["hang"], hung).expect_err("a timeout is no answer");
    assert!(error.contains("timed out"), "{error}");
}

/// `<fake.dir>/hang`（偽の git は `-C …/hang` の呼び出しを止める）。`git_admin_dirs` は dir が無ければ git を起こさないので作る。
fn hanging_dir(fake: &FakeGit) -> std::path::PathBuf {
    let dir = fake.dir.path().join("hang");
    std::fs::create_dir_all(&dir).expect("mkdir hang");
    dir
}

/// `f` を別の thread で呼び、`LIMIT` までに返ったかと結果を返す（返らなかったときも gate を開けて thread を置き去りにしない）。
fn returns_within_limit<T: Send + 'static>(
    fake: &FakeGit,
    f: impl FnOnce() -> T + Send + 'static,
) -> (bool, T) {
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let out = f();
        let _ = tx.send(());
        out
    });
    let returned = rx.recv_timeout(LIMIT).is_ok();
    fake.release(2);
    (returned, worker.join().expect("git thread"))
}

/// ADR 2026-12-13-tick-git-nfs-stall §23（人の決定 2026-12-15、git-launch-unify の提案 1）: `git_admin_dirs` の git は上限つきの
/// 起動（`changes::git_with_env`）を通り、git が返らなければ上限と grace の後に打ち切って空（何も足さない）を返す。
/// 守る不変条件: codex の run の用意（`git_writable_roots`）は返らない git で止まらない。直す前の `git_admin_dirs` は上限の無い
/// `Command::output()` で、既存の試験（`codex/tests.rs` の `f5_fix4_*`）は速い本物の git しか使わないので検出できない。
#[test]
fn git_admin_dirs_is_cut_off_when_git_does_not_return() {
    let fake = FakeGit::install();
    let dir = hanging_dir(&fake);
    let (returned, dirs) =
        returns_within_limit(&fake, move || git_admin_dirs_within(&dir, TIMEOUT));
    assert!(
        returned,
        "git_admin_dirs must return within the timeout and the kill grace"
    );
    assert!(dirs.is_empty(), "no answer adds no git dirs: {dirs:?}");
}

/// 上限つきの起動は呼び出し元の process の `GIT_DIR` などを引き継がない（`-C <dir>` の repo を読む）。`git_admin_dirs` が
/// 自前で消していた環境の扱いを `changes::git_with_env` に移したことを、`GIT_DIR` を別の repo に向けた process で確かめる。
#[test]
fn git_admin_dirs_ignores_the_callers_git_dir() {
    let other = tempfile::tempdir().expect("tempdir");
    let repo = tempfile::tempdir().expect("tempdir");
    for dir in [other.path(), repo.path()] {
        let out = std::process::Command::new("git")
            .args(["init", "-q"])
            .arg(dir)
            .env_remove("GIT_DIR")
            .output()
            .expect("git init");
        assert!(out.status.success());
    }
    // SAFETY: nextest は試験ごとに process を分ける。git の子を起こす前に置き、この試験の中だけで使う。
    unsafe { std::env::set_var("GIT_DIR", other.path().join(".git")) };
    let dirs = git_admin_dirs(repo.path());
    unsafe { std::env::remove_var("GIT_DIR") };
    let own = std::fs::canonicalize(repo.path().join(".git")).expect("own .git");
    assert_eq!(
        dirs,
        vec![own],
        "the repo at -C <dir>, not the inherited GIT_DIR"
    );
}

/// 人の決定 2026-12-15（git-launch-unify の提案 2）: `branch_exists` は git の打ち切りを「無い」（`false`）に畳まず不明（`None`）
/// にする。0・1 以外の exit（偽の git の exit 2）も不明。守る不変条件: 呼び出し元（worktree の作成・中止の片付け）は不明を
/// 「無い」と取り違えない（`-b` で作り直さない・ブランチを残したまま片付いたと言わない）。直す前は `bool` で区別できなかった。
#[test]
fn branch_exists_is_unknown_when_git_is_cut_off_or_gives_no_answer() {
    let fake = FakeGit::install();
    let dir = hanging_dir(&fake);
    let (returned, answer) = returns_within_limit(&fake, move || {
        branch_exists_within(&dir, "celeris/task", TIMEOUT)
    });
    assert!(
        returned,
        "branch_exists must return within the timeout and the kill grace"
    );
    assert_eq!(
        answer, None,
        "a cut-off git is unknown, not a missing branch"
    );
    let other = fake.dir.path().to_path_buf();
    assert_eq!(
        branch_exists_within(&other, "celeris/task", LIMIT),
        None,
        "an exit other than 0 and 1 is unknown"
    );
}
