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

/// review の同期の `git rebase` が返らない間も tick は返る（repro: 直す前の code では tick が rebase の終わりを待つ）。
#[tokio::test]
async fn tick_git_stall_review_sync_tick_returns_while_rebase_blocks() {
    let gate = GitGate::install("rebase");
    let repo = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (mut d, task, tree, before, _target) =
        behind_reviewing_task(repo.path(), ws.path(), &store);

    gate.arm();
    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "tick は review の同期の git（rebase）の終わりを待たない"
    );
    assert_eq!(
        store.get(task.id).unwrap().unwrap().status,
        Status::Reviewing
    );
    assert_eq!(git_out(&tree, &["rev-parse", "HEAD"]), before);
}
