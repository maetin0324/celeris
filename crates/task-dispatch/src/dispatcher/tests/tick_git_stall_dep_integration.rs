//! ADR 2026-12-13-tick-git-nfs-stall §21: 依存先の取り込みの読み（`task_ops::dep_integration` の `merge-base --is-ancestor`）が
//! 返らない間も `Dispatcher::tick` が返る（tick loop の次の `Supervisor::step` が heartbeat を打てる）ことを、FIFO で止める偽の git で
//! 決定的に確かめる。
//!
//! 守る不変条件: tick の thread は依存先の取り込みの git を待たない。答えが無い間、依存元は起きず（root の `depends_on` は
//! `depends_on_integration` の `reading`、unit の `task:` 依存は pending のまま）、答えが揃った後の tick が今までと同じ判定
//! （未取り込みなら待つ・取り込まれていれば起こす）で進める。既存の `dep_integration.rs`・`unit_task_deps.rs` の試験は速い local の
//! git を使い、git を止めないので検出できない。
use super::tick_git_stall_cleanup::{GitGate, tick_waited_for_git};
use super::*;

fn settle_repo_facts(d: &mut Dispatcher) {
    for task in d.store.list(None).unwrap() {
        wait_for_repo_facts(&d.repo_facts, || d.try_task_workspaces_for(&task));
    }
}

/// root 同士の `depends_on`（`dispatch_ready` の `integration_wait`）: 依存先の `merge-base --is-ancestor` が返らない間も tick は
/// 返り、依存元は `reading` の理由で待つ。git が返ると `unmerged`、main に入ると起きる。
#[tokio::test]
async fn tick_git_stall_dep_integration_tick_returns_while_merge_base_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let (store, repo, pred, dependent, branch) = super::dep_integration::setup(dir.path(), None);
    let mut d = dispatcher(store.clone(), super::dep_integration::slow(), 4);
    d.test_hooks.git_off_tick = true;
    let rx = super::dep_integration::publish(&mut d);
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
    match super::dep_integration::wait_of(&rx, dependent.id) {
        Some(TaskWait::DependsOnIntegration {
            task_id,
            cause: IntegrationWaitCause::Reading,
            ..
        }) => assert_eq!(task_id, pred.id),
        other => panic!("unexpected wait: {other:?}"),
    }
    assert!(d.coord.dep_reads().is_running(pred.id));
    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "読みの worker が走っている間の tick も返る"
    );
    assert!(matches!(
        super::dep_integration::wait_of(&rx, dependent.id),
        Some(TaskWait::DependsOnIntegration {
            cause: IntegrationWaitCause::Reading,
            ..
        })
    ));

    gate.release(1);
    d.coord.dep_reads().join(pred.id);
    assert!(!d.coord.dep_reads().is_running(pred.id));
    drop(gate);
    assert_eq!(d.tick().unwrap().dispatched, 0);
    match super::dep_integration::wait_of(&rx, dependent.id) {
        Some(TaskWait::DependsOnIntegration {
            task_id,
            cause: IntegrationWaitCause::Unmerged,
            detail,
        }) => {
            assert_eq!(task_id, pred.id);
            assert!(detail.contains(&branch), "{detail}");
        }
        other => panic!("unexpected wait: {other:?}"),
    }

    super::dep_integration::git(&repo, &["merge", "--no-ff", "-m", "merge", &branch]);
    // 前の tick で読んだ答えは次の tick で読み直す（worker）。読み直しの答えが揃った後の tick が起こす。
    assert_eq!(
        d.tick().unwrap().dispatched,
        0,
        "最後に読めた答えのまま待つ"
    );
    d.coord.dep_reads().join(pred.id);
    let running = run_until_state(&mut d, || {
        store.get(dependent.id).unwrap().unwrap().status == Status::Running
    })
    .await;
    assert!(running, "{:?}", store.get(dependent.id).unwrap());
    assert_eq!(super::dep_integration::wait_of(&rx, dependent.id), None);
    assert!(d.coord.dep_reads().integrated().contains(&pred.id));
}

/// 計画の unit の `task:` 依存（`settle_and_tree_units` の `settle_external` と木の生存確認の `node_liveness_facts`）: 依存先の
/// `merge-base --is-ancestor` が返らない間も tick は返り、unit は pending のまま（停滞ではない）。git が返り main に入ると起きる。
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
    assert!(d.coord.dep_reads().is_running(fx.dep.id));
    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "読みの worker が走っている間の tick も返る"
    );
    assert_eq!(status(), task_core::WorkUnitStatus::Pending);

    gate.release(1);
    d.coord.dep_reads().join(fx.dep.id);
    drop(gate);
    assert_eq!(d.tick().unwrap().dispatched, 0, "unmerged のまま待つ");
    assert_eq!(status(), task_core::WorkUnitStatus::Pending);

    super::unit_task_deps::git(
        &fx.dep_repo,
        &["merge", "--no-ff", "-m", "merge", &fx.branch],
    );
    assert_eq!(
        d.tick().unwrap().dispatched,
        0,
        "最後に読めた答えのまま待つ"
    );
    d.coord.dep_reads().join(fx.dep.id);
    let running = run_until_state(&mut d, || status() == task_core::WorkUnitStatus::Running).await;
    assert!(
        running,
        "{:?}",
        fx.store.work_units_for(fx.owner.id).unwrap()
    );
    let met = fx.store.events_for(fx.owner.id).unwrap().into_iter().any(|(_, e)| {
        matches!(e, Event::WorkUnitTransitioned { key, reason, .. } if key == "final" && reason == "task_dependency_met")
    });
    assert!(met, "promoted by the task dependency");
    let stalled = fx
        .store
        .events_for(fx.owner.id)
        .unwrap()
        .into_iter()
        .any(|(_, e)| matches!(e, Event::StallDetected { .. }));
    assert!(!stalled, "読みの待ちは名指しの待ちで、停滞ではない");
}

/// 停滞の判定（tick の段 `check_liveness_and_stagnation` の `check_stagnation` → `task_ops::stagnation::gather` →
/// `task_ops::wait::task_waits`）: `task:` 依存の unit を待つ ready の task が `task_unscheduled_secs` を過ぎても、依存先の
/// `merge-base --is-ancestor` が返らない間 tick は返り、答えの無い読み（`reading`）は待ちの理由に数えて `task_unscheduled` に
/// しない。既存の 2 件は停滞の判定を有効にしない（試験の既定の時計では閾値に届かない）ので、この経路を検出できない。
#[tokio::test]
async fn tick_git_stall_stagnation_unit_task_dependency_tick_returns_while_merge_base_blocks() {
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
    d.set_stagnation(
        task_ops::stagnation::StagnationPolicy {
            project_idle_secs: 0,
            human_wait_secs: 0,
            release_unpromoted_secs: 0,
            task_unscheduled_secs: 1800,
        },
        60,
    );
    // 事実の時刻（events.ts・task の作成）は壁時計なので、偽の時計は閾値（1800 s）より先に置く。
    let clock = Arc::new(StdMutex::new(
        OffsetDateTime::now_utc() + time::Duration::hours(1),
    ));
    d.test_hooks.now = Some(clock.clone());
    let advance = |secs: i64| {
        let mut now = clock.lock().unwrap();
        *now += time::Duration::seconds(secs);
    };
    let head = git_out(
        &fx.dep_repo,
        &["rev-parse", &format!("refs/heads/{}", fx.branch)],
    );
    let gate = GitGate::install(&format!("merge-base --is-ancestor {head}"));
    gate.arm();
    let unscheduled = |d: &Dispatcher| {
        d.orchestration.stagnation_findings().iter().any(|f| {
            f.kind == task_ops::stagnation::StagnationKind::TaskUnscheduled
                && f.task_id == Some(fx.owner.id)
        })
    };

    // 1 回目の tick: 停滞の判定は `dispatch_ready` が 1 回終わるまで走らない（ADR 2026-11-09-unscheduled-restart-hold D1）。
    // `settle_external` が読みの worker を起こす。
    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "tick は unit の `task:` 依存先の取り込みの git の終わりを待たない"
    );
    assert!(!d.stagnation_known());
    assert!(d.coord.dep_reads().is_running(fx.dep.id));

    // 2 回目の tick: 停滞の判定が走り、ready の task の待ちの理由を読む（依存先の読みの worker はまだ止まっている）。
    advance(120);
    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "停滞の判定は依存先の取り込みの git（merge-base --is-ancestor）の終わりを待たない"
    );
    assert!(d.stagnation_known(), "停滞の判定がこの tick で走った");
    assert!(!unscheduled(&d), "読みの答えが無い間は待ち（reading）");
    assert_eq!(
        fx.store.get(fx.owner.id).unwrap().unwrap().status,
        Status::Ready
    );
    assert!(d.coord.dep_reads().is_running(fx.dep.id));

    gate.release(1);
    d.coord.dep_reads().join(fx.dep.id);
    drop(gate);
    advance(120);
    assert_eq!(d.tick().unwrap().dispatched, 0, "unmerged のまま待つ");
    assert!(d.stagnation_known());
    assert!(
        !unscheduled(&d),
        "未取り込みの依存先を待つ task も停滞ではない"
    );
    assert_eq!(
        super::unit_task_deps::unit_status(&fx.store, fx.owner.id, "final"),
        task_core::WorkUnitStatus::Pending
    );
}
