//! ADR 2026-12-13-tick-git-nfs-stall §18: review の起動の前の target 同期（`sync_onto_target` の `git rebase`）が返らない間も
//! `Dispatcher::tick` が返る（tick loop の次の `Supervisor::step` が heartbeat を打てる）ことを、FIFO で止める偽の git
//! （[`GitGate`]）で決定的に確かめる。
//!
//! 守る不変条件: tick の thread は review の同期の git の終わりを待たない。git が返った後の入口は今までと同じ snapshot
//! （`ReviewTargetSynced`）で review を起こす。既存の同期の試験（`target_sync.rs`）は速い local の git を使い、git を
//! 止めないので検出できない。
use super::target_sync::{commit_file, reviewing_task};
use super::tick_git_stall_cleanup::{GitGate, tick_waited_for_git};
use super::*;

fn synced_snapshots(store: &Arc<SqliteStore>, task: &Task) -> Vec<(String, String, String)> {
    store
        .events_for(task.id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::ReviewTargetSynced {
                target_sha,
                before_sha,
                reviewed_sha,
                ..
            } => Some((target_sha, before_sha, reviewed_sha)),
            _ => None,
        })
        .collect()
}

/// reviewing の task と、target（main）より遅れた worktree を用意する（戻り値は dispatcher・task・worktree・main の sha）。
fn behind_reviewing_task(
    repo: &std::path::Path,
    ws: &std::path::Path,
    store: &Arc<SqliteStore>,
) -> (Dispatcher, Task, std::path::PathBuf, String, String) {
    init_test_repo(repo);
    let task = reviewing_task(repo, store);
    store.insert(&task).unwrap();
    let adapter = Arc::new(InstantAdapter {
        terminal: Terminal::Done {
            summary: "ok".into(),
            evidence: vec![],
            usage: None,
        },
        delay: Duration::ZERO,
    });
    let d = worktree_dispatcher(store.clone(), adapter, ws, None);
    let wt = d.local_worktree_for(&task).unwrap();
    wt.ensure_blocking().unwrap();
    let before = commit_file(&wt.dir, "task.txt", "task\n");
    let target = commit_file(repo, "main.txt", "main\n");
    (d, task, wt.dir, before, target)
}

/// review の同期の `git rebase` が返らない間も tick は返り、git が返った後の入口が rebase 後の sha で review を起こす。
#[tokio::test]
async fn tick_git_stall_review_sync_tick_returns_while_rebase_blocks() {
    let gate = GitGate::install("rebase");
    let repo = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (mut d, task, tree, before, target) = behind_reviewing_task(repo.path(), ws.path(), &store);
    d.test_hooks.review_sync_off_tick = true;

    gate.arm();
    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "tick は review の同期の git（rebase）の終わりを待たない"
    );
    assert!(d.coord.review_sync_runs().is_running(task.id));
    assert!(d.in_flight() >= 1, "走っている同期は in_flight に数える");
    // worker が走っている間の tick も返り、2 本目を起こさず、review を起こさない。
    assert!(!tick_waited_for_git(&mut d, &gate));
    assert!(d.coord.review_sync_runs().is_running(task.id));
    assert!(!d.supervisor.is_reviewing(task.id));
    assert_eq!(
        store.get(task.id).unwrap().unwrap().status,
        Status::Reviewing
    );
    assert!(synced_snapshots(&store, &task).is_empty());
    assert_eq!(git_out(&tree, &["rev-parse", "HEAD"]), before);

    gate.release(1);
    d.coord.review_sync_runs().join(task.id);
    assert!(!tick_waited_for_git(&mut d, &gate));
    let reviewed = git_out(&tree, &["rev-parse", "HEAD"]);
    assert_ne!(reviewed, before);
    assert_eq!(
        synced_snapshots(&store, &task),
        vec![(target.clone(), before, reviewed)],
        "git が返った後の入口が worker の読みで snapshot を残す"
    );
    assert!(run_until_idle(&mut d, 100).await.idle);
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
}

/// 同期の途中で daemon が入れ替わる（読みは process 内だけで失われる）と、次の dispatcher の入口は前の worker が錠を
/// 手放すまで見送り、その後に同期をやり直して（rebase 済みなので UpToDate）review を起こす。
#[tokio::test]
async fn tick_git_stall_review_sync_restart_resyncs_after_the_old_worker() {
    let gate = GitGate::install("rebase");
    let repo = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (mut d, task, tree, before, target) = behind_reviewing_task(repo.path(), ws.path(), &store);
    d.test_hooks.review_sync_off_tick = true;
    gate.arm();
    assert!(!tick_waited_for_git(&mut d, &gate));
    assert!(d.coord.review_sync_runs().is_running(task.id));
    drop(d);

    let adapter = Arc::new(InstantAdapter {
        terminal: Terminal::Done {
            summary: "ok".into(),
            evidence: vec![],
            usage: None,
        },
        delay: Duration::ZERO,
    });
    let mut next = worktree_dispatcher(store.clone(), adapter, ws.path(), None);
    next.test_hooks.review_sync_off_tick = true;
    // 新しい dispatcher の repo facts（D5）が揃うまで待つ（揃う前の入口は作業場所を読めず同期を省く。進捗の「未解決」）。
    assert!(next.local_worktree_for(&task).is_some());
    assert!(!tick_waited_for_git(&mut next, &gate));
    assert!(
        !next.coord.review_sync_runs().is_running(task.id),
        "前の worker が錠を持つ間は同期を始めない"
    );
    assert!(synced_snapshots(&store, &task).is_empty());

    // 前の worker の git を通し、錠が手放されるのを錠そのもので待つ（出来事待ち）。
    gate.release(1);
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(
            ws.path()
                .join(task.id.to_string())
                .join("runs")
                .join(format!(".review-{}.lock", task.id)),
        )
        .unwrap();
    lock.lock().unwrap();
    drop(lock);
    let rebased = git_out(&tree, &["rev-parse", "HEAD"]);
    assert_ne!(rebased, before);

    assert!(!tick_waited_for_git(&mut next, &gate));
    next.coord.review_sync_runs().join(task.id);
    assert!(!tick_waited_for_git(&mut next, &gate));
    assert_eq!(
        synced_snapshots(&store, &task),
        vec![(target, rebased.clone(), rebased)],
        "やり直した同期は UpToDate（rebase 済み）"
    );
    assert!(run_until_idle(&mut next, 100).await.idle);
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
}
