//! The gate-only tests do not execute a delivery pass across an actual handoff.
//! Hold real git at the read/write boundary and use injected Supervisor timestamps.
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
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !fake.was_hit() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        let hit = fake.was_hit();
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
