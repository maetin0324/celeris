//! ADR 2026-12-06-review-children-wait-from-events: review が全 pass で、委譲した子が未終端の親（ADR-0016 M5）の子待ちは
//! SQLite の events から導く。
//!
//! 守る不変条件: daemon を作り直しても（同じ DB の file を開き直す）子待ちの親に reviewer run を起こし直さない。子が終端に
//! なったら reviewer run を足さずに親を進める（`done`、Plan kind なら `plan.json` を読み直して計画の子を作る）。
//! 既存の試験で検出できなかった理由: 子待ちの試験（`review.rs` の `non_aggregate_parent_stays_reviewing_…` など）は dispatcher を
//! 作り直さず、メモリの map（旧 `ExecutionCoordination::awaiting_children`）が残ったまま判定していた。識別実験 B で
//! 「親の reviewer run が再起動ごとに 1 件増える」が観察された。
//!
//! 待ちは出来事待ち（tick ごとに store の状態を見る。上限の tick 数で打ち切る）。時刻に依る判定は使わない。

use super::*;

const PASS_REVIEW: &str = r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"ok"}]}"#;

fn pass_reviewer(plan_json: &str) -> Arc<dyn WorkerAdapter> {
    Arc::new(FileAdapter {
        plan_json: plan_json.into(),
        review_json: PASS_REVIEW.into(),
        delay: Duration::ZERO,
    })
}

/// 親の reviewer run の数（`WorkerStarted{role: reviewer}`）。
fn reviewer_runs(store: &SqliteStore, id: TaskId) -> usize {
    store
        .events_for(id)
        .unwrap()
        .iter()
        .filter(|(_, e)| {
            matches!(
                e,
                Event::WorkerStarted {
                    role: Some(RunRole::Reviewer),
                    ..
                }
            )
        })
        .count()
}

/// tick を回し、`reached` が真になるまで待つ（出来事待ち）。`max_ticks` で打ち切り、着いたかを返す。
async fn tick_until(
    d: &mut Dispatcher,
    max_ticks: usize,
    mut reached: impl FnMut() -> bool,
) -> bool {
    for _ in 0..max_ticks {
        d.tick().unwrap();
        if reached() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

/// 未終端の委譲した子 C（人の答えを待つ `blocked`。dispatch されない）。
fn blocked_child(dir: &std::path::Path, parent: TaskId) -> Task {
    let mut child = new_task(
        dir,
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        0,
    );
    child.parent_id = Some(parent);
    child.status = Status::Blocked;
    child
}

/// 親 P が全 pass の判定を記録して子を待つところまで、1 つめの daemon で進める。
async fn first_daemon_reaches_children_wait(
    db: &std::path::Path,
    parent: TaskId,
    adapter: Arc<dyn WorkerAdapter>,
) {
    let store = Arc::new(SqliteStore::open(db).unwrap());
    let mut d = dispatcher(store.clone(), adapter, 2);
    let waiting = tick_until(&mut d, 500, || {
        let p = store.get(parent).unwrap().unwrap();
        p.status == Status::Reviewing
            && crate::children_wait::review_passed_pending_completion(
                &store.events_for(parent).unwrap(),
            )
            .is_some()
    })
    .await;
    assert!(
        waiting,
        "P should record an all-pass review and wait for its child"
    );
    assert_eq!(reviewer_runs(&store, parent), 1);
    assert!(
        crate::children_wait::awaits_children_after_review(
            &store,
            &store.get(parent).unwrap().unwrap()
        )
        .unwrap()
    );
    // 子待ちの親と blocked の子だけなら idle（子待ちは idle の待ち対象から外す。ADR-0016 M5）。
    assert!(run_until_idle(&mut d, 50).await.idle);
    assert_eq!(reviewer_runs(&store, parent), 1);
}

/// 同じ DB の file で daemon を作り直す（メモリは空）。子待ちが events から導かれ、reviewer run を起こし直さない。
async fn restarted_daemon_keeps_waiting(
    db: &std::path::Path,
    parent: TaskId,
    child: TaskId,
    adapter: Arc<dyn WorkerAdapter>,
) {
    let store = Arc::new(SqliteStore::open(db).unwrap());
    let mut d = dispatcher(store.clone(), adapter, 2);
    let report = run_until_idle(&mut d, 50).await;
    assert!(report.idle, "{report:?}");
    assert_eq!(
        reviewer_runs(&store, parent),
        1,
        "a restarted daemon must not start another reviewer run for a parent waiting for its children"
    );
    assert_eq!(
        store.get(parent).unwrap().unwrap().status,
        Status::Reviewing
    );
    // snapshot の `task_waits`（M7）も再起動の直後から子待ちを出す。
    let wait = d
        .snapshot_task_waits()
        .into_iter()
        .find(|w| w.task_id == parent)
        .map(|w| w.wait);
    assert_eq!(
        wait,
        Some(task_core::TaskWait::DelegatedChildren {
            task_ids: vec![child]
        })
    );
}

#[tokio::test]
async fn parent_review_wait_survives_two_restarts_without_another_reviewer_run() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("celeris.sqlite3");
    let parent = new_task(dir.path(), Check::Reviewer, 0);
    let child = blocked_child(dir.path(), parent.id);
    {
        let store = SqliteStore::open(&db).unwrap();
        store.insert(&parent).unwrap();
        store.insert(&child).unwrap();
    }
    first_daemon_reaches_children_wait(&db, parent.id, pass_reviewer("")).await;
    for _ in 0..2 {
        restarted_daemon_keeps_waiting(&db, parent.id, child.id, pass_reviewer("")).await;
    }

    // 3 つめの daemon で C を done にする（人が答えて C が走る）。P は reviewer run を足さずに done。
    let store = Arc::new(SqliteStore::open(&db).unwrap());
    let mut d = dispatcher(store.clone(), pass_reviewer(""), 2);
    store
        .apply_transition(child.id, Trigger::Answer, None)
        .unwrap();
    let done = tick_until(&mut d, 500, || {
        store.get(parent.id).unwrap().unwrap().status.is_terminal()
    })
    .await;
    assert!(done, "P should complete once C is done");
    assert_eq!(store.get(child.id).unwrap().unwrap().status, Status::Done);
    assert_eq!(store.get(parent.id).unwrap().unwrap().status, Status::Done);
    assert_eq!(reviewer_runs(&store, parent.id), 1);
    assert_eq!(
        transition_reasons(&store, parent.id),
        vec!["dispatch", "worker_done", "review_pass"]
    );
}

/// Plan kind の親: 検証済みの計画をメモリに持たず、子が終わったら `plan.json` を review と同じ検証で読み直して計画の子を作る。
#[tokio::test]
async fn parent_review_wait_plan_reads_the_plan_again_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("celeris.sqlite3");
    let mut parent = plan_task(dir.path(), 0);
    parent.acceptance = vec![Criterion {
        text: "the plan looks good".into(),
        check: Check::Reviewer,
    }];
    let child = blocked_child(dir.path(), parent.id);
    {
        let store = SqliteStore::open(&db).unwrap();
        store.insert(&parent).unwrap();
        store.insert(&child).unwrap();
    }
    first_daemon_reaches_children_wait(&db, parent.id, pass_reviewer(VALID_PLAN)).await;
    restarted_daemon_keeps_waiting(&db, parent.id, child.id, pass_reviewer(VALID_PLAN)).await;

    let store = Arc::new(SqliteStore::open(&db).unwrap());
    let mut d = dispatcher(store.clone(), pass_reviewer(VALID_PLAN), 2);
    store
        .apply_transition(child.id, Trigger::Answer, None)
        .unwrap();
    let planned = tick_until(&mut d, 500, || {
        store.get(parent.id).unwrap().unwrap().status != Status::Reviewing
    })
    .await;
    assert!(planned, "P should leave reviewing once C is done");
    let mut titles: Vec<String> = store
        .children(parent.id)
        .unwrap()
        .into_iter()
        .filter(|c| c.id != child.id)
        .map(|c| c.title)
        .collect();
    titles.sort();
    assert_eq!(titles, vec!["a", "b", "c"]);
    assert_eq!(reviewer_runs(&store, parent.id), 1);
    assert!(
        !transition_reasons(&store, parent.id).contains(&"review_fail".to_string()),
        "{:?}",
        transition_reasons(&store, parent.id)
    );
}
