//! The gate-only tests do not execute a delivery pass across an actual handoff.
//! Hold real git at the read/write boundary and use injected Supervisor timestamps.
//! Waiting for the fake git is an event (a FIFO line), never a sleep poll.
use super::*;
use crate::instance::{InstanceIdentity, Started, Step, Supervisor};
use std::sync::Arc;
use task_core::{InstanceRole, SharedRole};

fn supervisor(store: &Arc<SqliteStore>, name: &str, now: OffsetDateTime) -> Supervisor {
    let Started::Running(supervisor) = Supervisor::start(
        Arc::clone(store),
        InstanceIdentity {
            instance_id: name.into(),
            release: name.into(),
            pid: std::process::id(),
        },
        SharedRole::new(InstanceRole::Standby),
        Duration::from_secs(30),
        Duration::from_secs(60),
        false,
        now,
    )
    .expect("start supervisor") else {
        panic!("running supervisor")
    };
    supervisor
}

fn handoff_during_git(trigger: &str, writing: bool) {
    let Queued {
        store,
        dir,
        d,
        cfg,
        _self_repo,
    } = queued(true);
    let store = Arc::new(store);
    let before = events(&store, &d);
    let now = OffsetDateTime::now_utc();
    let mut old = supervisor(&store, "old", now);
    let writes = crate::delivery_writes::DeliveryWrites::default();
    let fake = FakeGit::install(dir.path(), trigger, Act::GateOnce);
    std::thread::scope(|scope| {
        let pass = scope.spawn(|| {
            advance_guarded(
                &store,
                &cfg,
                &d,
                now,
                Some(&health::CheckerId {
                    source: health::CheckerSource::Bundled,
                    sha256: "b".repeat(64),
                }),
                Pass {
                    limits: GitLimits {
                        read: Duration::from_secs(30),
                        merge: Duration::from_secs(30),
                    },
                    writes: &writes,
                    repo_facts: None,
                },
            )
        });
        let hit = fake.wait_hit(Duration::from_secs(10));
        let mut new = supervisor(&store, "new", now + time::Duration::seconds(1));
        let step = old
            .step(now + time::Duration::seconds(2), 0, &writes)
            .expect("handoff step");
        let row = store
            .instance_list()
            .expect("instances")
            .into_iter()
            .find(|r| r.instance_id == "old")
            .expect("old");
        let during = store
            .delivery_get(d.task_id)
            .expect("delivery")
            .expect("row");
        let second = old
            .step(now + time::Duration::seconds(3), 0, &writes)
            .expect("heartbeat step");
        let heartbeat = store
            .instance_list()
            .expect("instances")
            .into_iter()
            .find(|r| r.instance_id == "old")
            .expect("old")
            .heartbeat_at;
        // Release before assertions so a failed observation cannot strand the scoped worker.
        fake.release();
        pass.join().expect("pass thread").expect("pass result");
        assert!(hit, "git must reach the gate");
        assert_eq!(row.heartbeat_at, now + time::Duration::seconds(2));
        assert_eq!(heartbeat, now + time::Duration::seconds(3));
        if writing {
            assert_eq!(step, Step::Stay);
            assert_eq!(second, Step::Stay);
            assert_eq!(row.role, InstanceRole::Active);
            assert_eq!(during.state, State::Merging);
            assert_eq!(
                store
                    .delivery_get(d.task_id)
                    .expect("delivery")
                    .expect("row")
                    .state,
                State::Ready
            );
            assert_eq!(
                old.step(now + time::Duration::seconds(4), 0, &writes)
                    .expect("drain"),
                Step::Draining
            );
        } else {
            assert_eq!(step, Step::Draining);
            assert_eq!(row.role, InstanceRole::Draining);
            assert_eq!(during, d);
            assert_untouched(&store, dir.path(), &d, before);
        }
        assert_eq!(
            new.step(
                now + time::Duration::seconds(5),
                0,
                &crate::delivery_writes::DeliveryWrites::default()
            )
            .expect("promote"),
            Step::Promoted
        );
        assert!(
            writes.try_enter().is_none(),
            "old process must remain fenced"
        );
    });
}

#[test]
fn tick_git_stall_handoff_waits_for_the_write_stage_then_drains() {
    handoff_during_git("--ff-only", true);
}

#[test]
fn tick_git_stall_handoff_reading_pass_cannot_write_after_draining() {
    handoff_during_git("merge-base", false);
}

/// ADR 2026-12-13-tick-git-nfs-stall D2: the tick loop's entry point (`spawn_pass`) admits one pass per
/// `SingleFlight`; while a pass is blocked in git a second call starts nothing, and the slot is free once the
/// pass returns. The other delivery tests call `advance_guarded`/`tick_with` directly and never go through
/// `spawn_pass`, so none of them would notice a second concurrent pass or a slot that is never released.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tick_git_stall_spawn_pass_admits_one_pass_per_flight_while_git_blocks() {
    let Queued {
        store,
        dir,
        d,
        cfg,
        _self_repo,
    } = queued(false);
    let store = Arc::new(store);
    let flight = Arc::new(crate::single_flight::SingleFlight::default());
    let writes = Arc::new(crate::delivery_writes::DeliveryWrites::default());
    let facts = Arc::new(task_dispatch::repo_facts::RepoFacts::default());
    let spawn = || {
        spawn_pass(
            Arc::clone(&store),
            cfg.clone(),
            &flight,
            Arc::clone(&writes),
            Arc::clone(&facts),
        )
    };
    let fake = FakeGit::install(dir.path(), "merge-base", Act::GateOnce);
    let first = spawn().expect("the first pass takes the free slot");
    let hit = fake.wait_hit(Duration::from_secs(10));
    let second = spawn();
    let during = store.delivery_get(d.task_id).expect("delivery");
    // Release before assertions so a failed observation cannot strand the blocking pass.
    fake.release();
    first.await.expect("first pass");
    assert!(hit, "the first pass must reach the blocked merge-base");
    assert!(
        second.is_none(),
        "a second pass must not start while the first holds the flight"
    );
    assert_eq!(during.as_ref(), Some(&d), "the read stage writes nothing");
    // After the answer the pass decides as before: a production row without a checked candidate goes back to
    // review (no ff). `spawn_pass` reads the process's bundled checker, which this unit test does not configure.
    let decided = store
        .delivery_get(d.task_id)
        .expect("delivery")
        .expect("row");
    assert_eq!(decided.state, State::Reviewing, "{}", decided.detail);
    assert!(
        decided.detail.contains("merge candidate"),
        "{}",
        decided.detail
    );
    assert_eq!(sha(dir.path(), "refs/heads/main").expect("main"), d.base);
    let third = spawn().expect("the slot is released when the pass returns");
    third.await.expect("third pass");
}
