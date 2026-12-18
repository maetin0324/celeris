//! ADR 2026-11-11-cos-skill-sync 付記 A2–A5: while the KB's CoS skills do not fit, every hold that
//! lasts 300 s is noticed once — also when an earlier hold with the same version and missing files
//! was noticed (2026-12-15: the same pair as 2026-12-09, so nothing was recorded for 1 h 44 min) —
//! and the notice goes to the person without a CoS run. The clock is the dispatcher's test clock;
//! nothing sleeps. A restart is the launch pipeline installed again over the same database.
//!
//! Not covered elsewhere: `cos_launch_wire::skill_drift_holds_the_claim` only pins the hold itself,
//! and the fallback tests (`cos_chat_triage_fallback*`) only pin the 1200 s safety net.

use super::cos_launch_wire::{Fixture, fake_fixture, launch_config};
use super::*;
use task_core::feed::{NoticeEvent, NoticeKind, NoticeQuery};
use task_core::notify::NotificationKind;

const HOLD_GROUP: &str = "bad_news:cos:skill_drift";
const RESOLVED_GROUP: &str = "auto_recovered:cos:skill_drift";

fn advance(f: &Fixture, secs: i64) {
    let clock = f.d.test_hooks.now.as_ref().expect("test clock");
    *clock.lock().expect("clock") += time::Duration::seconds(secs);
}

fn skills(f: &Fixture) -> PathBuf {
    f.d.config.knowledge.root.join("skills")
}

/// The drift of 2026-12-09 and 2026-12-15: cos-operator's files are gone, the version fits.
fn break_skills(f: &Fixture) {
    for file in ["SKILL.md", "consult.md", "deploy.md", "operations.md"] {
        std::fs::remove_file(skills(f).join("cos-operator").join(file)).expect("rm");
    }
}

fn fix_skills(f: &Fixture) {
    task_ops::cos_skill_gate::write_fixture(&skills(f), "cos-inbox-triage", "1").expect("fix");
}

/// Events counted in the notices of `group` (a bundle counts each event).
fn noticed(f: &Fixture, group: &str) -> usize {
    f.store
        .notice_list(&NoticeQuery {
            limit: 100,
            ..NoticeQuery::default()
        })
        .expect("notices")
        .items
        .iter()
        .filter(|n| n.group_key == group)
        .map(|n| n.count as usize)
        .sum()
}

/// A hold that lasts `secs` (seen at its start and at its end).
fn hold_for(f: &mut Fixture, secs: i64) {
    break_skills(f);
    f.tick();
    advance(f, secs);
    f.tick();
    f.tick();
}

fn restart(f: &mut Fixture) {
    let config = launch_config("fake", f.dir.path(), &f.db_path);
    f.d.set_cos_chat_launch(f.store.clone(), config);
}

#[tokio::test]
async fn a_later_hold_of_an_already_noticed_pair_is_noticed_again() {
    let mut f = fake_fixture();
    hold_for(&mut f, 301);
    assert_eq!(
        noticed(&f, HOLD_GROUP),
        1,
        "the first 300 s hold is noticed"
    );
    fix_skills(&f);
    f.tick();
    hold_for(&mut f, 301);
    assert_eq!(
        noticed(&f, HOLD_GROUP),
        2,
        "a later hold with the same version and the same missing files is noticed again"
    );
    fix_skills(&f);
    f.tick();
    assert_eq!(
        noticed(&f, RESOLVED_GROUP),
        2,
        "each noticed hold is resolved"
    );
}

#[tokio::test]
async fn a_hold_shorter_than_300_s_is_not_noticed() {
    let mut f = fake_fixture();
    let t = f.thread("hold-short");
    f.post(&t, "one");
    hold_for(&mut f, 290);
    assert!(f.run_ids(&t).is_empty(), "D3 still holds the run");
    assert_eq!(
        noticed(&f, HOLD_GROUP),
        0,
        "a promotion-length hold is not noticed"
    );
    fix_skills(&f);
    f.tick();
    assert_eq!(f.run_ids(&t).len(), 1, "the gate opens once the skills fit");
    assert_eq!(noticed(&f, HOLD_GROUP), 0);
    assert_eq!(
        noticed(&f, RESOLVED_GROUP),
        0,
        "an unnoticed hold has no resolution"
    );
}

#[tokio::test]
async fn ticks_and_restarts_notice_one_hold_once() {
    let mut f = fake_fixture();
    hold_for(&mut f, 301);
    for _ in 0..5 {
        f.tick();
    }
    assert_eq!(noticed(&f, HOLD_GROUP), 1);
    // The daemon is replaced during the same hold: the new process counts its own 300 s and
    // finds the hold already noticed.
    restart(&mut f);
    f.tick();
    advance(&f, 301);
    for _ in 0..3 {
        f.tick();
    }
    assert_eq!(noticed(&f, HOLD_GROUP), 1, "the same hold after a restart");
    // A second process that knows nothing resolves the hold the first one noticed, once.
    restart(&mut f);
    fix_skills(&f);
    for _ in 0..3 {
        f.tick();
    }
    restart(&mut f);
    f.tick();
    assert_eq!(
        noticed(&f, RESOLVED_GROUP),
        1,
        "one resolution for one hold"
    );
    assert_eq!(noticed(&f, HOLD_GROUP), 1);
}

#[tokio::test]
async fn the_hold_notice_reaches_the_person_without_a_cos_run() {
    let mut f = fake_fixture();
    // The first tick starts the triage cursors; then another bad news arrives with the hold.
    f.tick();
    f.store
        .notice_record(&NoticeEvent {
            source_key: "other-bad-news".into(),
            kind: NoticeKind::BadNews,
            group_key: "bad_news:other".into(),
            title: "another bad news".into(),
            summary: "s".into(),
            project_id: None,
            task_id: None,
            target: None,
            links: Vec::new(),
            at: f.d.now_utc(),
        })
        .expect("notice");
    hold_for(&mut f, 301);
    f.tick();
    let routed: Vec<String> = f
        .store
        .notification_pending()
        .expect("pending")
        .into_iter()
        .filter(|n| n.kind == NotificationKind::CosFallback)
        .map(|n| n.body)
        .collect();
    assert_eq!(
        routed.len(),
        1,
        "only the hold notice goes straight to the person: {routed:?}"
    );
    assert!(
        routed[0].contains("CoS の skill"),
        "the routed item is the hold notice: {}",
        routed[0]
    );
    let conn = rusqlite::Connection::open(&f.db_path).expect("db");
    let runs: i64 = conn
        .query_row("SELECT COUNT(*) FROM chat_runs", [], |r| r.get(0))
        .expect("runs");
    assert_eq!(runs, 0, "no CoS run was needed");
}
