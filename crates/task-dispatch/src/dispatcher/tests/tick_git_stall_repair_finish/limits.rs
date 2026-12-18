//! ADR 2026-12-13-tick-git-nfs-stall §25: 統合の repair の WU の run の完了処理の git（確定の段の巻き戻しと、worker の上の読み）は
//! 上限つきの起動（`task_ops::changes::git`）を通り、上限に達したら失敗として扱う。
//!
//! 守る不変条件: 返らない git は、確定の tick も読みの worker も上限 + `KILL_GRACE` を超えて止めない。上限に達した巻き戻しは
//! `rollback_integration_repair` の失敗（`fallback = false`、人の確認）、上限に達した読みは「作業ツリーが読めない」（信じない・
//! 巻き戻さない・人の確認）になる。親 module の試験は試験が gate を開けて git を返させ、`target_sync.rs` の
//! `integration_repair_exhausted_*` は速い local の git を使うので、git が最後まで返らない場合を検出できない。
//!
//! 偽の git は gate が開くまで返らないので、上限に達することと結果は時刻に依らない。`OUTLAST` は「返らない」を失敗として報告する
//! ための観測の上限で、成否を経過時間で決めない。短い上限は確かめる段だけに当て、他の段は試験の中で切れない上限
//! （`REPAIR_GIT_NEVER_CUT`）で走らせる。止める git より前の本物の git が host の停滞で先に打ち切られ、止める git が起きないことを避ける。
use super::super::target_sync::commit_file;
use super::*;
use crate::dispatcher::test_hooks::REPAIR_GIT_NEVER_CUT;
use crate::repair_finish::{GitLimits, RepairFacts, RepairJob, rollback_integration_repair};

/// tick の試験で上限に達させる git の上限（偽の git は gate が開くまで返らないので、必ずこの上限で打ち切られる）。短い上限を当てる
/// 段（読み・書き込み）では、止める git をその段の最初の git にする。
const CUT: Duration = Duration::from_millis(500);
/// 表の試験の上限（表の各行だけに当てる。止める git の前の本物の git が先に打ち切られても結果は同じ失敗）。
const TABLE_CUT: GitLimits = GitLimits {
    read: Duration::from_millis(300),
    write: Duration::from_millis(300),
};

/// 結果を信じられない repair の run（作業ツリーが repair の前の commit を含まない）の確定: 巻き戻しの `reset --hard` が SIGKILL でも
/// 終わらず返らないとき、巻き戻しの worker（§27: 確定の tick は巻き戻しを待たない）は上限の内に失敗の答えを返し、次の確定が巻き戻しの
/// 失敗（`fallback = false`・`rollback_to_sha` なし）を記録して task を人の確認に回す。後の tick は巻き戻しをやり直さない。
#[tokio::test]
async fn tick_git_stall_repair_finish_rollback_that_never_returns_is_cut_off_as_a_failure() {
    let (_repo, _ws, store, task, mut d, wt, before, _) = exhausted_fixture(done_adapter());
    git_out(&wt, &["reset", "--hard", "HEAD~1"]);
    let moved = git_out(&wt, &["rev-parse", "HEAD"]);
    d.test_hooks.git_off_tick = true;
    d.test_hooks.repair_git_limits = Some(GitLimits {
        write: CUT,
        ..REPAIR_GIT_NEVER_CUT
    });
    let gate = GitGate::install(&format!("reset --hard {before}"));
    gate.ignore_kill();
    gate.arm();

    // 止まった git の印が出た後、上限で打ち切った巻き戻しの答えで確定する。
    tick_until(&mut d, &gate, &store, &task, || gate.blocked() > 0).await;
    tick_until(&mut d, &gate, &store, &task, || {
        !exhaustions(&store, &task).is_empty()
    })
    .await;
    assert_eq!(
        exhaustions(&store, &task),
        vec![(false, None)],
        "上限に達した巻き戻しは失敗として記録する"
    );
    let run_id = repair_unit(&store, &task)
        .last_run_id
        .expect("the repair run started");
    assert_eq!(finished_runs(&store, &task, &run_id), 1);
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Blocked);
    assert_eq!(store.get(task.id).unwrap().unwrap().attempts, task.attempts);
    assert_eq!(git_out(&wt, &["rev-parse", "HEAD"]), moved);

    tick_until(&mut d, &gate, &store, &task, || true).await;
    assert_eq!(gate.blocked(), 1, "巻き戻しをやり直さない");
    assert_eq!(exhaustions(&store, &task), vec![(false, None)]);
    gate.release(1);
}

/// run の終わりの読み（`RunEnd`）の git が SIGKILL でも終わらず返らないとき、worker は上限の内に失敗の答えを返し、次の確定が結果を
/// 信じずに打ち切りを記録して人の確認に回す。作業ツリーは動かさず（読めないまま巻き戻すと repair の結果を捨てうる）、worker と
/// 答えは手元に残らない。tick はその間も返る。
#[tokio::test]
async fn tick_git_stall_repair_finish_read_that_never_returns_is_cut_off_as_a_failure() {
    let (_repo, _ws, store, task, mut d, wt, _, _) = exhausted_fixture(done_adapter());
    git_out(&wt, &["reset", "--hard", "HEAD~1"]);
    let moved = git_out(&wt, &["rev-parse", "HEAD"]);
    d.test_hooks.git_off_tick = true;
    d.test_hooks.repair_git_limits = Some(GitLimits {
        read: CUT,
        ..REPAIR_GIT_NEVER_CUT
    });
    // 読みの最初の git（作業ツリーの branch）を止める。
    let gate = GitGate::install("symbolic-ref --quiet --short HEAD");
    gate.ignore_kill();
    gate.arm();

    // `kill` を無効にしたので、打ち切られた後も止まった git の印は必ず出る（印が出る前に上限が切れても結果は同じ）。
    tick_until(&mut d, &gate, &store, &task, || {
        gate.blocked() > 0 && !exhaustions(&store, &task).is_empty()
    })
    .await;
    assert_eq!(exhaustions(&store, &task), vec![(false, None)]);
    let run_id = repair_unit(&store, &task)
        .last_run_id
        .expect("the repair run started");
    assert_eq!(finished_runs(&store, &task, &run_id), 1);
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Blocked);
    assert_eq!(git_out(&wt, &["rev-parse", "HEAD"]), moved);
    assert_eq!(
        gate.blocked(),
        1,
        "確定の段は読めない作業ツリーに git を起こさない"
    );
    assert!(!holds_run_or_check(&d.supervisor, &d.coord, &run_id));
    assert!(!d.holds_task_in_hand(task.id));
    // §30: 記録の後の write-set の worker は `in_flight` に数える（draining の daemon が待つ）。終わりを待ってから読みの残りを確かめる。
    d.coord.processes_mut().wu_finish_git().settle();
    assert_eq!(d.in_flight(), 0, "読みの worker と答えは手元に残らない");
    gate.release(1);
}

/// 表の試験の repo: branch の上に `before` と、その後の commit を積む（作業ツリーは clean・branch の上・rebase の途中でない）。
/// 打ち切りが無ければ、巻き戻しは `before` へ戻して成功し、読みは結果を信じる。job の上限は試験の中で切れない値（前提の確かめに
/// 使う）で、表の各行は [`TABLE_CUT`] にした写しを使う。
fn table_job() -> (tempfile::TempDir, RepairJob, String) {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let before = commit_file(repo.path(), "README.md", "before\n");
    let moved = commit_file(repo.path(), "README.md", "repaired\n");
    let branch = git_out(repo.path(), &["symbolic-ref", "--short", "HEAD"]);
    // lock は作業ツリーの外（`.git` の下）に置く。
    let job = RepairJob::new(
        &repo.path().join(".git"),
        (repo.path().to_path_buf(), branch),
        (before, moved.clone()),
        REPAIR_GIT_NEVER_CUT,
    );
    (repo, job, moved)
}

/// 巻き戻しのどの git が返らなくても、`rollback_integration_repair` は上限の内に失敗（`false`）で返り、上限に達した git の後の git
/// （`reset --hard` を含む）を起こさない。`rev-parse --git-path` が答えないときに「rebase の途中でない」と読んで `reset --hard` へ
/// 進まないことも確かめる（答えの無い読みを「無い」に畳まない）。上限が無ければ偽の git の所で返らない。
#[test]
fn rollback_git_that_never_answers_is_a_failure_at_every_step() {
    let (_repo, job, moved) = table_job();
    assert!(
        RepairFacts::read(job.clone()).trusted(),
        "打ち切りが無ければ読みは結果を信じる（表の前提）"
    );
    for pattern in [
        "symbolic-ref --quiet --short HEAD",
        "status --porcelain",
        "reflog show",
        "rev-parse --git-path rebase-merge",
        "rev-parse --git-path rebase-apply",
        &format!("reset --hard {}", job.before),
    ] {
        let gate = GitGate::install(pattern);
        gate.arm();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = {
            let job = RepairJob {
                limits: TABLE_CUT,
                ..job.clone()
            };
            std::thread::spawn(move || {
                let _ = tx.send(rollback_integration_repair(&job, &|| true));
            })
        };
        let rolled_back = rx.recv_timeout(OUTLAST);
        gate.release(1);
        worker.join().unwrap();
        assert_eq!(
            rolled_back,
            Ok(false),
            "{pattern}: 上限に達した git は巻き戻しの失敗"
        );
        assert_eq!(
            git_out(&job.dir, &["rev-parse", "HEAD"]),
            moved,
            "{pattern}: 上限に達した後に reset --hard を起こさない"
        );
    }
    assert!(
        rollback_integration_repair(&job, &|| true),
        "打ち切りが無ければ巻き戻す"
    );
    assert_eq!(git_out(&job.dir, &["rev-parse", "HEAD"]), job.before);
}

/// §27 巻き戻しの持ち主: 巻き戻しは作業ツリーの lock を持てるまで git を起こさず、持った後に DB の待ち（`waiting`）を読む。lock を
/// 持つ別の持ち主（入れ替えの前後のもう一方の daemon）が待ちを終わらせた（巻き戻して確定した）なら、lock を待っていた巻き戻しは git を
/// 起こさず作業ツリーを動かさない（確定した後の作業を `reset --hard` で消さない）。待ちが立っていれば巻き戻す。lock の無い巻き戻しは
/// lock を待たずに終わり、待ちを読まずに `before` へ戻すので、どちらの assert でも落ちる。§25 の表の試験は lock を持つ者が居ない
/// 経路だけを通るので検出できない。
#[test]
fn rollback_reads_its_wait_after_holding_the_worktree_lock() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let (_repo, job, moved) = table_job();
    let lock = std::fs::File::create(&job.lock).unwrap();
    let held = nix::fcntl::Flock::lock(lock, nix::fcntl::FlockArg::LockExclusive).unwrap();
    let stands = Arc::new(AtomicBool::new(true));
    let worker = {
        let (job, stands) = (job.clone(), Arc::clone(&stands));
        std::thread::spawn(move || rollback_integration_repair(&job, &|| stands.load(SeqCst)))
    };
    // 巻き戻しが lock の待ちに着くまでの猶予（成否はこれに依らない: lock を持つ間は終われない）。
    std::thread::sleep(Duration::from_millis(50));
    assert!(!worker.is_finished(), "lock を持てるまで巻き戻さない");
    stands.store(false, SeqCst);
    drop(held);
    assert!(
        !worker.join().unwrap(),
        "待ちが終わった後の巻き戻しは書かない"
    );
    assert_eq!(git_out(&job.dir, &["rev-parse", "HEAD"]), moved);
    assert!(rollback_integration_repair(&job, &|| true));
    assert_eq!(git_out(&job.dir, &["rev-parse", "HEAD"]), job.before);
}

/// worker の読みのどの git が返らなくても、`RepairFacts::read` は上限の内に「作業ツリーが読めない」答えを返す: 結果を信じず、
/// 打ち切りは git を起こさずに人の確認（`(false, None)`。巻き戻さない）。答えの無い読みを「rebase の途中でない」「clean」などに
/// 畳まない。
#[test]
fn read_git_that_never_answers_is_an_unreadable_tree_at_every_step() {
    let (_repo, job, moved) = table_job();
    for pattern in [
        "symbolic-ref --quiet --short HEAD",
        "rev-parse HEAD",
        "rev-parse --git-path rebase-merge",
        "rev-parse --git-path rebase-apply",
        "status --porcelain",
        &format!("merge-base --is-ancestor {} HEAD", job.before),
        &format!("merge-base --is-ancestor {moved} HEAD"),
    ] {
        let gate = GitGate::install(pattern);
        gate.arm();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = {
            let job = RepairJob {
                limits: TABLE_CUT,
                ..job.clone()
            };
            std::thread::spawn(move || {
                let _ = tx.send(RepairFacts::read(job));
            })
        };
        let facts = rx.recv_timeout(OUTLAST);
        gate.release(1);
        worker.join().unwrap();
        let facts = facts.unwrap_or_else(|_| panic!("{pattern}: 読みは上限の内に答えを返す"));
        assert!(!facts.trusted(), "{pattern}: 読めない作業ツリーは信じない");
        let gate = GitGate::install("reset --hard");
        gate.arm();
        assert_eq!(
            facts.exhaustion(),
            (false, None),
            "{pattern}: 人の確認に回す"
        );
        assert_eq!(
            gate.blocked(),
            0,
            "{pattern}: 読めない作業ツリーを巻き戻さない"
        );
    }
    let facts = RepairFacts::read(job.clone());
    assert!(
        facts.trusted() && facts.rollback_needed(),
        "打ち切りが無ければ作業ツリーは読めて、打ち切るなら巻き戻しを待つ（§27: 巻き戻しは worker の rollback_integration_repair）"
    );
}
