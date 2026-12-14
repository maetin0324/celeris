//! ADR 2026-12-13-tick-git-nfs-stall D3・D7: 配送の pass の git が答えを返さない（打ち切り・起動失敗・exit 128）とき、
//! 行も events も書かず、Merging の行を残さない。exit 0・1 の答えでは今までどおり差し戻す・blocked にする。
//!
//! 守る不変条件: 「答えの無い git の読みは配送の行を変えない（Merging にも Blocked にもしない）」と「0・1 の答えによる
//! 再 review・`[merge-base]` の Blocked は変わらない」。既存の delivery の試験はどれも速い本物の git を使い、git が
//! 返らない・128 で終わる場面を作らないので、打ち切りを不成立と同じ `[merge-base]` の Blocked にしていた旧い挙動を検出できない。
//!
//! 返らない git は試験専用の `git` の台本を `PATH` の先頭に置いて作る（`dagbench_process.rs` と同じ方法）。台本はこの試験の
//! repo への指定の副命令だけを止める（FIFO を開いて待つ。CPU を使わない）か偽の exit で返し、それ以外は本物の git に委ねる。
//! 打ち切りは `tick_with` に渡す短い待ち時間で起こし、実時間の sleep には頼らない（nextest は試験ごとに process を分けるので
//! `PATH` の差し替えは他の試験に届かない。台本は repo の dir 名でも絞る）。
use super::tests::{
    cfg_for, merge_queued_with, record_evidence, register_repo, set_repo_auto_integrate,
};
use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;

/// 台本が止める副命令の振る舞い。
enum Act {
    /// FIFO を開いて待つ（書き手が来ないので返らない。打ち切りの SIGKILL で終わる）。
    Hang,
    /// Wait once for an explicit release; later reads use real git.
    GateOnce,
    /// `fatal: …` を出して指定の exit で返る。
    Exit(i32),
    /// FIFO を開いて待ち、SIGKILL を受けても終わらない（NFS の D state の git を模す。ADR §16）。`PATH` の先頭に何もしない
    /// `kill` も置くので、`changes::run` の SIGKILL は効かない。gate を開けると real git に委ねず exit 137 で終わる
    /// （切り離された早送りが後で既定ブランチを動かさない）。
    SurvivesKill,
}

/// `PATH` の先頭に置く試験専用の git。drop で `PATH` を戻す。
struct FakeGit {
    _dir: tempfile::TempDir,
    /// 台本が対象の副命令を受けたら作る印。
    hit: PathBuf,
    saved_path: std::ffi::OsString,
    pipe: std::fs::File,
    /// 台本が対象の副命令を受けるたびに 1 行書く FIFO（試験が O_RDWR で開いておくので書き手は止まらない）。
    /// [`FakeGit::wait_hit`] が sleep の poll ではなくこの出来事を待つ。
    hits: std::fs::File,
}

impl FakeGit {
    /// `repo` に対する git で、引数に `trigger` を含む呼び出しだけを `act` にする。
    fn install(repo: &Path, trigger: &str, act: Act) -> Self {
        let saved_path = std::env::var_os("PATH").unwrap_or_default();
        let real = std::env::split_paths(&saved_path)
            .map(|d| d.join("git"))
            .find(|p| p.is_file())
            .expect("real git on PATH");
        let dir = tempfile::tempdir().unwrap();
        let hit = dir.path().join("hit");
        let gate = dir.path().join("gate");
        let status = Command::new("mkfifo").arg(&gate).status().unwrap();
        assert!(status.success());
        let pipe = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&gate)
            .expect("open gate");
        let hits_fifo = dir.path().join("hits");
        let status = Command::new("mkfifo").arg(&hits_fifo).status().unwrap();
        assert!(status.success());
        let hits = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&hits_fifo)
            .expect("open hits");
        if matches!(act, Act::SurvivesKill) {
            let kill = dir.path().join("kill");
            fs::write(&kill, "#!/bin/sh\nexit 0\n").unwrap();
            fs::set_permissions(&kill, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let action = match act {
            Act::GateOnce => format!(
                "if mkdir '{}/claimed' 2>/dev/null; then read _ < '{}'; fi",
                dir.path().display(),
                gate.display()
            ),
            Act::Hang => format!("read _ < '{}'", gate.display()),
            Act::SurvivesKill => format!("read _ < '{}'; exit 137", gate.display()),
            Act::Exit(code) => {
                format!("echo 'fatal: unable to read (fake git)' >&2; exit {code}")
            }
        };
        let name = repo.file_name().unwrap().to_string_lossy().to_string();
        let script = format!(
            "#!/bin/sh\n\
             case \"$2\" in *'{name}'*)\n\
             for a in \"$@\"; do\n\
             if [ \"$a\" = '{trigger}' ]; then : > '{hit}'; echo hit > '{hits}'; {action}; fi\n\
             done;;\n\
             esac\n\
             exec '{real}' \"$@\"\n",
            hit = hit.display(),
            hits = hits_fifo.display(),
            real = real.display(),
        );
        let path = dir.path().join("git");
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let mut paths = vec![dir.path().to_path_buf()];
        paths.extend(std::env::split_paths(&saved_path));
        let joined = std::env::join_paths(paths).unwrap();
        // SAFETY: nextest は試験ごとに process を分ける。PATH の変更は pass の thread を起こす前と join の後だけに行う。
        unsafe { std::env::set_var("PATH", joined) };
        FakeGit {
            _dir: dir,
            hit,
            saved_path,
            pipe,
            hits,
        }
    }

    fn release(&self) {
        use std::io::Write;
        let _ = (&self.pipe).write_all(b"open\n");
    }

    /// 台本が対象の副命令を受けたか。
    fn was_hit(&self) -> bool {
        self.hit.exists()
    }

    /// 台本が対象の副命令を受けるまで待つ（FIFO の 1 行を読む出来事待ち）。`limit` は失敗のときだけの上限で、
    /// 成否を経過時間で決めない。上限に達したら自分で 1 行書いて読み手の thread を起こし、`false` を返す。
    fn wait_hit(&self, limit: Duration) -> bool {
        use std::io::{BufRead, Write};
        let reader = self.hits.try_clone().expect("clone hits");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let read = std::io::BufReader::new(reader).read_line(&mut line);
            let _ = tx.send(read.is_ok() && line.trim() == "hit");
        });
        match rx.recv_timeout(limit) {
            Ok(hit) => hit,
            Err(_) => {
                let _ = (&self.hits).write_all(b"timeout\n");
                false
            }
        }
    }
}

impl Drop for FakeGit {
    fn drop(&mut self) {
        self.release();
        // SAFETY: install と同じ。
        unsafe { std::env::set_var("PATH", &self.saved_path) };
    }
}

/// 打ち切りを作る短い待ち時間。止めない読み（本物の git に委ねる `rev-parse` ほか）は十分間に合い、
/// 止めた読みだけがこの時間で打ち切られる。
const SHORT: GitLimits = GitLimits {
    read: Duration::from_secs(5),
    merge: Duration::from_secs(5),
};

/// 取り込み先を案件の repo 行（自己 repo ではない。release 準備に進まない）にした MergeQueued の配送。
/// `candidate` なら review 前の同期が候補を記録し必須検査の証跡も束縛した行、無しなら同期を諦めた行。
struct Queued {
    store: SqliteStore,
    dir: tempfile::TempDir,
    d: Delivery,
    cfg: Config,
    _self_repo: tempfile::TempDir,
}

fn queued(candidate: bool) -> Queued {
    let (store, dir, mut d) = merge_queued_with(task_core::TaskMode::Production, true);
    register_repo(&store, &d, dir.path());
    set_repo_auto_integrate(&store, &d, true);
    if candidate {
        record_evidence(&store, dir.path(), &d, &[]);
    } else {
        let mut unsynced = d.clone();
        unsynced.target_sha = None;
        unsynced.reviewed_sha = None;
        unsynced.merge_candidate_sha = None;
        assert!(store.delivery_save(Some(&d), &unsynced).unwrap());
        d = unsynced;
    }
    let self_repo = tempfile::tempdir().unwrap();
    let cfg = cfg_for(self_repo.path(), &self_repo.path().join("releases"));
    Queued {
        store,
        dir,
        d,
        cfg,
        _self_repo: self_repo,
    }
}

fn events(store: &SqliteStore, d: &Delivery) -> usize {
    store.events_for(d.task_id).unwrap().len()
}

fn pass(store: &SqliteStore, cfg: &Config, limits: GitLimits) {
    let checker = task_core::required_checks::health::CheckerId {
        source: health::CheckerSource::Bundled,
        sha256: "b".repeat(64),
    };
    tick_with(
        store,
        cfg,
        OffsetDateTime::now_utc(),
        Some(&checker),
        limits,
    )
    .unwrap();
}

/// 行・events・既定ブランチが pass の前と同じで、行が MergeQueued のまま（Merging も Blocked も書かれていない）。
fn assert_untouched(store: &SqliteStore, dir: &Path, d: &Delivery, events_before: usize) {
    let after = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(after.state, State::MergeQueued, "{}", after.detail);
    assert_eq!(&after, d, "the delivery row must not be rewritten");
    assert_eq!(events(store, d), events_before, "no event may be appended");
    assert_eq!(sha(dir, "refs/heads/main").unwrap(), d.base);
}

#[test]
fn delivery_git_unknown_ancestry_splits_exit_0_1_and_the_rest() {
    let out = |code: Option<i32>, timed_out: bool| task_ops::changes::CmdOutput {
        ok: !timed_out && code == Some(0),
        code,
        stdout: String::new(),
        stderr: "fatal: unable to read".into(),
        timed_out,
    };
    let args = ["merge-base", "--is-ancestor", "a", "b"];
    let limit = Duration::from_secs(20);
    assert_eq!(
        ancestry(Some(out(Some(0), false)), &args, limit),
        Ok(Ancestry::Ancestor)
    );
    assert_eq!(
        ancestry(Some(out(Some(1), false)), &args, limit),
        Ok(Ancestry::NotAncestor {
            stderr: "fatal: unable to read".into()
        })
    );
    for (input, why) in [
        (None, "cannot spawn"),
        (Some(out(None, true)), "timed out after 20s"),
        // 打ち切りの後に kill の前の exit 1 が見えても不成立にしない。
        (Some(out(Some(1), true)), "timed out after 20s"),
        (Some(out(Some(128), false)), "exit Some(128)"),
        (Some(out(None, false)), "exit None"),
    ] {
        let Err(Unknown(text)) = ancestry(input, &args, limit) else {
            panic!("must be unknown: {why}");
        };
        assert!(text.contains(why), "{text}");
        assert!(text.contains("merge-base --is-ancestor a b"), "{text}");
    }
}

/// 候補の記録された行で `merge-base`（取得の前の照合）が返らない → 打ち切り → 行も events も変えない。
#[test]
fn delivery_git_unknown_timeout_keeps_merge_queued_and_writes_no_merging_row() {
    let Queued {
        store, dir, d, cfg, ..
    } = queued(true);
    let before = events(&store, &d);
    let fake = FakeGit::install(dir.path(), "merge-base", Act::Hang);
    pass(&store, &cfg, SHORT);
    assert!(fake.was_hit(), "the pass must reach merge-base");
    drop(fake);
    assert_untouched(&store, dir.path(), &d, before);
    // 次の pass で答えが出れば今と同じく取り込む（不明は次の pass に回しただけ）。
    pass(&store, &cfg, PASS_LIMITS);
    let merged = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(merged.state, State::Ready, "{}", merged.detail);
    assert_eq!(sha(dir.path(), "refs/heads/main").unwrap(), d.head);
}

/// git を起動できない（`PATH` に git が無い）→ 行も events も変えない。
#[test]
fn delivery_git_unknown_spawn_failure_keeps_merge_queued() {
    let Queued {
        store, dir, d, cfg, ..
    } = queued(true);
    let before = events(&store, &d);
    let empty = tempfile::tempdir().unwrap();
    let saved = std::env::var_os("PATH").unwrap_or_default();
    // SAFETY: FakeGit::install と同じ。
    unsafe { std::env::set_var("PATH", empty.path()) };
    pass(&store, &cfg, PASS_LIMITS);
    unsafe { std::env::set_var("PATH", &saved) };
    assert_untouched(&store, dir.path(), &d, before);
}

/// 同期を諦めた行（候補なし）で `merge-base` が exit 128（NFS の I/O error と同じ形）→ 不成立に数えず、行を書かない。
/// 旧い経路はこれを「不成立」として Merging を取り、`[merge-base]` の Blocked（局所修復）にしていた。
#[test]
fn delivery_git_unknown_exit_128_is_unknown_not_not_ancestor() {
    let Queued {
        store, dir, d, cfg, ..
    } = queued(false);
    let before = events(&store, &d);
    let fake = FakeGit::install(dir.path(), "merge-base", Act::Exit(128));
    pass(&store, &cfg, PASS_LIMITS);
    assert!(fake.was_hit());
    drop(fake);
    assert_untouched(&store, dir.path(), &d, before);
}

/// 候補の記録された行で `merge-base` が exit 1 → 今と同じ detail の `[merge-base]` の Blocked（局所修復の対象）。
/// 取得の前で決まるので MergeQueued→Blocked で書き、events は足さない（今の Merging→Blocked と同じ）。
#[test]
fn delivery_git_unknown_exit_1_still_blocks_with_merge_base() {
    for candidate in [true, false] {
        let Queued {
            store, dir, d, cfg, ..
        } = queued(candidate);
        let before = events(&store, &d);
        let fake = FakeGit::install(dir.path(), "merge-base", Act::Exit(1));
        pass(&store, &cfg, PASS_LIMITS);
        assert!(fake.was_hit());
        drop(fake);
        let after = store.delivery_get(d.task_id).unwrap().unwrap();
        assert_eq!(after.state, State::Blocked, "candidate={candidate}");
        assert_eq!(
            after.detail,
            format!(
                "{MERGE_BASE_FAILURE}git merge-base --is-ancestor {} {} failed; stderr: fatal: unable to read (fake git)\n",
                d.base, d.head
            ),
            "candidate={candidate}"
        );
        assert_eq!(
            classify_delivery_failure(after.state, &after.detail, None),
            Some(RepairClass::MergeBase)
        );
        assert_eq!(events(&store, &d), before);
        assert_eq!(sha(dir.path(), "refs/heads/main").unwrap(), d.base);
    }
}

/// 同期を諦めた行で既定ブランチが HEAD の祖先（exit 0）→ 今と同じく再 review へ差し戻す。
#[test]
fn delivery_git_unknown_exit_0_without_candidate_still_requests_rereview() {
    let Queued {
        store, dir, d, cfg, ..
    } = queued(false);
    pass(&store, &cfg, PASS_LIMITS);
    let after = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(after.state, State::Reviewing, "{}", after.detail);
    assert!(
        after
            .detail
            .contains("検査済みの merge candidate が記録されていません"),
        "{}",
        after.detail
    );
    assert!(
        store
            .events_for(d.task_id)
            .unwrap()
            .iter()
            .any(|(_, e)| matches!(e, Event::ReviewTargetAdvanced { .. }))
    );
    assert_eq!(sha(dir.path(), "refs/heads/main").unwrap(), d.base);
}

/// Merging の取得の後の早送り（`merge --ff-only`）が返らない → 打ち切り → `[merge-timeout]` の Blocked。
/// 局所修復には回らない（`classify_delivery_failure` が `None`）。
#[test]
fn delivery_git_unknown_merge_timeout_blocks_without_local_repair() {
    let Queued {
        store, dir, d, cfg, ..
    } = queued(true);
    let fake = FakeGit::install(dir.path(), "--ff-only", Act::Hang);
    pass(
        &store,
        &cfg,
        GitLimits {
            read: PASS_LIMITS.read,
            merge: SHORT.merge,
        },
    );
    assert!(fake.was_hit());
    drop(fake);
    let after = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(after.state, State::Blocked);
    assert!(
        after.detail.starts_with(MERGE_TIMEOUT_FAILURE) && after.detail.contains("timed out"),
        "{}",
        after.detail
    );
    assert_eq!(
        classify_delivery_failure(after.state, &after.detail, None),
        None
    );
    assert_eq!(sha(dir.path(), "refs/heads/main").unwrap(), d.base);
}

#[path = "handoff_pass_tests.rs"]
mod handoff;
