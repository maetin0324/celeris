//! ADR 2026-12-13-tick-git-nfs-stall §21: 依存先の取り込みの読み（`task_ops::dep_integration` の `merge-base --is-ancestor`）が
//! 返らない間も `Dispatcher::tick` が返る（tick loop の次の `Supervisor::step` が heartbeat を打てる）ことを、FIFO で止める偽の git で
//! 決定的に確かめる。
//!
//! 守る不変条件: tick の thread は依存先の取り込みの git を待たない。答えが無い間、依存元は起きず、答えが揃った後の tick が
//! 今までと同じ判定（未取り込みなら待つ・取り込まれていれば起こす）で進める。既存の `dep_integration.rs`・`unit_task_deps.rs` の
//! 試験は速い local の git を使い、git を止めないので検出できない。
use super::tick_git_stall_cleanup::{GitGate, tick_waited_for_git};
use super::*;

fn settle_repo_facts(d: &mut Dispatcher) {
    for task in d.store.list(None).unwrap() {
        wait_for_repo_facts(&d.repo_facts, || d.try_task_workspaces_for(&task));
    }
}

/// root 同士の `depends_on`（`dispatch_ready` の `integration_wait`）: 依存先の `merge-base --is-ancestor` が返らない間も tick は
/// 返り、依存元は起きない。git が返り main に入ると起きる。
#[tokio::test]
async fn tick_git_stall_dep_integration_tick_returns_while_merge_base_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let (store, repo, _pred, dependent, branch) = super::dep_integration::setup(dir.path(), None);
    let mut d = dispatcher(store.clone(), super::dep_integration::slow(), 4);
    d.test_hooks.git_off_tick = true;
    settle_repo_facts(&mut d);
    let head = git_out(&repo, &["rev-parse", &format!("refs/heads/{branch}")]);
    let gate = GitGate::install(&format!("merge-base --is-ancestor {head}"));
    gate.arm();

    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "tick は依存先の取り込みの git（merge-base --is-ancestor）の終わりを待たない"
    );
    assert_eq!(
        store.get(dependent.id).unwrap().unwrap().status,
        Status::Ready
    );
    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "読みの worker が走っている間の tick も返る"
    );
    gate.release(1);
    drop(gate);
    super::dep_integration::git(&repo, &["merge", "--no-ff", "-m", "merge", &branch]);
    let running = run_until_state(&mut d, || {
        store.get(dependent.id).unwrap().unwrap().status == Status::Running
    })
    .await;
    assert!(running, "{:?}", store.get(dependent.id).unwrap());
}

/// 計画の unit の `task:` 依存（`settle_and_tree_units` の `settle_external` と木の生存確認の `node_liveness_facts`）: 依存先の
/// `merge-base --is-ancestor` が返らない間も tick は返り、unit は pending のまま。git が返り main に入ると起きる。
#[tokio::test]
async fn tick_git_stall_unit_task_dependency_tick_returns_while_merge_base_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let fx = super::unit_task_deps::fixture(dir.path(), Status::Done, &["final"], &["final"]);
    let mut d = parallel_dispatcher(
        fx.store.clone(),
        super::unit_task_deps::holding(&["final"]),
        fx.root.path(),
        2,
        2,
        2,
    );
    d.test_hooks.git_off_tick = true;
    settle_repo_facts(&mut d);
    let head = git_out(
        &fx.dep_repo,
        &["rev-parse", &format!("refs/heads/{}", fx.branch)],
    );
    let gate = GitGate::install(&format!("merge-base --is-ancestor {head}"));
    gate.arm();

    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "tick は unit の `task:` 依存先の取り込みの git の終わりを待たない"
    );
    let status = || super::unit_task_deps::unit_status(&fx.store, fx.owner.id, "final");
    assert_eq!(status(), task_core::WorkUnitStatus::Pending);
    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "読みの worker が走っている間の tick も返る"
    );
    assert_eq!(status(), task_core::WorkUnitStatus::Pending);
    gate.release(1);
    drop(gate);
    super::unit_task_deps::git(
        &fx.dep_repo,
        &["merge", "--no-ff", "-m", "merge", &fx.branch],
    );
    let running = run_until_state(&mut d, || status() == task_core::WorkUnitStatus::Running).await;
    assert!(
        running,
        "{:?}",
        fx.store.work_units_for(fx.owner.id).unwrap()
    );
    let stalled = fx
        .store
        .events_for(fx.owner.id)
        .unwrap()
        .into_iter()
        .any(|(_, e)| matches!(e, Event::StallDetected { .. }));
    assert!(!stalled, "読みの待ちは名指しの待ちで、停滞ではない");
}
