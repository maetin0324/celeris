//! ADR 2026-11-06-budget-usd-caps 付記 2026-12-22 A2・A3・A4: run を閉じる `WorkerFinished` の usage の記録（store の 1 か所）。
//!
//! 守る不変条件: usage の無い `WorkerFinished` で `running` の行を閉じるとき、行が持つ途中の usage（daemon が受け取った累積）は
//! event と行の両方に残る（events と runs 索引が食い違わない）。daemon が何も知らない run は usage 無しのまま（fail-closed）。
//! event が usage を持つ閉じ方と、既に閉じた行・既にある event は変わらない。既存の試験（`orphan_takeover.rs` など）は
//! 中断の event の outcome と end だけを見ていて、usage が event に残らないことを検出できない。

use super::SqliteStore;
use super::tests::sample_task;
use crate::execution::RunEnd;
use crate::execution_plan::{RunIndexRole, RunIndexStatus, RunRow};
use crate::{Event, RunRole, Status, TaskId, Usage};

fn store_with_task() -> (SqliteStore, TaskId) {
    let s = SqliteStore::open_in_memory().expect("store");
    let t = sample_task(Status::Running);
    s.insert(&t).expect("insert");
    (s, t.id)
}

fn running_row(s: &SqliteStore, task: TaskId, run: &str) {
    s.run_index_start(RunRow {
        run_id: run.into(),
        task_id: task.to_string(),
        work_unit_id: None,
        role: RunIndexRole::Worker,
        seq: 1,
        status: RunIndexStatus::Running,
        adapter: Some("claude-code".into()),
        model: Some("claude-sonnet-5".into()),
        account: None,
        session_id: None,
        checkpoint: None,
        usage: None,
        metrics: None,
        started_at: "2026-12-22T01:00:00Z".into(),
        finished_at: None,
    })
    .expect("run row");
}

fn progress(input: u64) -> Usage {
    Usage {
        input_tokens: Some(input),
        output_tokens: Some(7),
        cache_read_tokens: Some(1_000),
        ..Usage::default()
    }
}

fn interrupted(run: &str, usage: Option<Usage>) -> Event {
    Event::WorkerFinished {
        run_id: run.into(),
        outcome: "interrupted: daemon shutdown (run_id=r)".into(),
        usage,
        role: None,
        metrics: None,
        end: Some(RunEnd::Cancelled),
    }
}

fn finished_usage(s: &SqliteStore, task: TaskId, run: &str) -> Vec<Option<Usage>> {
    s.events_for(task)
        .expect("events")
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkerFinished {
                run_id, usage: u, ..
            } if run_id == run => Some(u),
            _ => None,
        })
        .collect()
}

/// A2: 途中の usage を持つ `running` の行を usage 無しの event で閉じると、event と行の両方がその値を持つ。
#[test]
fn interrupted_run_records_the_reported_usage_in_the_event() {
    let (s, task) = store_with_task();
    running_row(&s, task, "r1");
    assert!(s.run_index_progress_usage("r1", &progress(10)).expect("p1"));
    assert!(
        s.run_index_progress_usage("r1", &progress(500))
            .expect("p2")
    );

    s.append_event(task, &interrupted("r1", None))
        .expect("append");

    assert_eq!(finished_usage(&s, task, "r1"), vec![Some(progress(500))]);
    let row = s.run_index_get("r1").expect("get").expect("row");
    assert_eq!(row.status, RunIndexStatus::Cancelled);
    assert_eq!(row.usage, Some(progress(500)));
}

/// A3: daemon が何も知らない run（途中の usage が無い）は usage 無しで閉じる（費用不明のまま）。
#[test]
fn interrupted_run_without_reported_usage_stays_unknown() {
    let (s, task) = store_with_task();
    running_row(&s, task, "r1");

    s.append_event(task, &interrupted("r1", None))
        .expect("append");

    assert_eq!(finished_usage(&s, task, "r1"), vec![None]);
    let row = s.run_index_get("r1").expect("get").expect("row");
    assert_eq!(row.usage, None);
}

/// A3: 行の `usage_json` が読めない値なら埋めない（読めない値を usage にしない。予算でも費用不明）。
#[test]
fn unreadable_reported_usage_is_not_copied() {
    let (s, task) = store_with_task();
    running_row(&s, task, "r1");
    s.lock()
        .expect("lock")
        .execute(
            "UPDATE runs SET usage_json = 'not json' WHERE run_id = 'r1'",
            [],
        )
        .expect("garble");

    s.append_event(task, &interrupted("r1", None))
        .expect("append");

    assert_eq!(finished_usage(&s, task, "r1"), vec![None]);
}

/// A2: event が usage を持つ閉じ方（adapter の終端の usage）は、途中の値で上書きしない。role・metrics・end も保つ。
#[test]
fn a_finish_with_its_own_usage_is_kept() {
    let (s, task) = store_with_task();
    running_row(&s, task, "r1");
    s.run_index_progress_usage("r1", &progress(10)).expect("p");
    let own = progress(900);
    s.append_event(
        task,
        &Event::WorkerFinished {
            run_id: "r1".into(),
            outcome: "done: ok".into(),
            usage: Some(own),
            role: Some(RunRole::Reviewer),
            metrics: None,
            end: Some(RunEnd::Completed),
        },
    )
    .expect("append");

    let evs = s.events_for(task).expect("events");
    let (_, last) = evs.last().expect("event");
    assert!(
        matches!(last, Event::WorkerFinished { usage: Some(u), role: Some(RunRole::Reviewer), end: Some(RunEnd::Completed), .. } if *u == own),
        "{last:?}"
    );
}

/// A4: 既に閉じた行への 2 つ目の usage 無しの event は行を読まず（`running` でない）、既にある event も書き換えない。
#[test]
fn closed_rows_and_existing_events_are_not_rewritten() {
    let (s, task) = store_with_task();
    running_row(&s, task, "r1");
    s.append_event(task, &interrupted("r1", None))
        .expect("first close");
    s.lock()
        .expect("lock")
        .execute(
            "UPDATE runs SET usage_json = ?1 WHERE run_id = 'r1'",
            [serde_json::to_string(&progress(42)).expect("json")],
        )
        .expect("set closed row usage");

    s.append_event(task, &interrupted("r1", None))
        .expect("second");

    assert_eq!(finished_usage(&s, task, "r1"), vec![None, None]);
}
