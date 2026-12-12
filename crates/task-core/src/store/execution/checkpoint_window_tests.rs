//! ADR 2026-12-09-wu-continuation-checkpoint D1/D2/D5 の試験（名前は `last_checkpoint_run_` で始める）。
//!
//! 守る不変条件: 「unit の現在の窓の run のうち checkpoint を持つ最も新しい run」を `runs` の行から 1 つの導出で
//! 求め、work_units を読む SELECT と `recover_work_unit` が同じ値を使う。replan（ADR-0072 D17）の前の run は窓の外。
//! 既存の試験は、列 `last_checkpoint_run_id` が常に NULL であること（writer が無い）を前提にし、
//! `recover_work_unit` の「どれかの run に checkpoint」の判定（replan の前も数える）を区別する試験も無いので、
//! 窓の規則・SELECT の値・列の削除をここで確かめる。

use std::time::Duration as StdDuration;

use rusqlite::{Connection, params};

use crate::execution::Checkpoint;
use crate::execution_plan::{
    CheckpointWindowRun, RunIndexRole, RunIndexStatus, RunRow, WorkUnitRow, WorkUnitStatus,
    checkpoint_window, checkpoint_window_start, last_checkpoint_run_id,
};
use crate::model::{Event, TaskId};
use crate::store::SqliteStore;
use crate::store::tests::adopt_sample_plan_with_running_task;

fn row(run_id: &str, seq: u32, has_checkpoint: bool) -> CheckpointWindowRun {
    CheckpointWindowRun {
        run_id: run_id.to_string(),
        seq,
        has_checkpoint,
    }
}

// ---- 純粋な部分（D2 の窓） ----

#[test]
fn last_checkpoint_run_picks_the_newest_checkpoint_in_the_window() {
    let rows = [
        row("r1", 1, true),
        row("r2", 2, false),
        row("r3", 3, true),
        row("r4", 4, false),
    ];
    assert_eq!(checkpoint_window_start(&rows, 4, Some("r4")), 0);
    assert_eq!(last_checkpoint_run_id(&rows, 4, Some("r4")), Some("r3"));
    // 最後の run が checkpoint を持つ通常の continuation はその run。
    let rows = [row("r1", 1, false), row("r2", 2, true)];
    assert_eq!(last_checkpoint_run_id(&rows, 2, Some("r2")), Some("r2"));
}

#[test]
fn last_checkpoint_run_is_none_without_a_checkpoint_in_the_window() {
    assert_eq!(last_checkpoint_run_id(&[], 0, None), None);
    let rows = [row("r1", 1, false), row("r2", 2, false)];
    assert_eq!(last_checkpoint_run_id(&rows, 2, Some("r2")), None);
}

#[test]
fn last_checkpoint_run_excludes_runs_before_the_replan() {
    // replan の直後（`runs = 0`、`last_run_id` を落とす）の窓は空。
    let before = [row("p1", 1, true), row("p2", 2, true)];
    assert_eq!(checkpoint_window_start(&before, 0, None), before.len());
    assert_eq!(last_checkpoint_run_id(&before, 0, None), None);
    // replan の後の試行 1 は seq 1 から数え直す。replan の前の行（seq 2 ≥ 1）は窓に入らない。
    let after = [row("p1", 1, true), row("p2", 2, true), row("n1", 1, false)];
    assert_eq!(checkpoint_window_start(&after, 1, Some("n1")), 2);
    assert_eq!(last_checkpoint_run_id(&after, 1, Some("n1")), None);
    // replan の前の最後の行が seq 1 でも、窓の最初の行（seq 1）より小さくないので入らない。
    let after = [row("p1", 1, true), row("n1", 1, false), row("n2", 2, false)];
    assert_eq!(last_checkpoint_run_id(&after, 2, Some("n2")), None);
    // replan の後の run の checkpoint は読む。
    let after = [row("p1", 1, true), row("n1", 1, true), row("n2", 2, false)];
    assert_eq!(last_checkpoint_run_id(&after, 2, Some("n2")), Some("n1"));
}

#[test]
fn last_checkpoint_run_treats_a_missing_latest_attempt_as_a_gap() {
    // 最新の試行（`last_run_id`）が行を書く前に落ちた: 上限は `runs - 1`。
    let rows = [row("r1", 1, true)];
    assert_eq!(last_checkpoint_run_id(&rows, 2, Some("r2")), Some("r1"));
    // replan の後の最初の試行が行を書く前に落ちた: 上限 0 で、replan の前の行は窓に入らない。
    let rows = [row("p1", 1, true), row("p2", 2, true)];
    assert_eq!(checkpoint_window_start(&rows, 1, Some("n1")), rows.len());
    assert_eq!(last_checkpoint_run_id(&rows, 1, Some("n1")), None);
}

#[test]
fn last_checkpoint_run_skips_a_missing_older_attempt() {
    // 窓の中の古い試行（seq 2）の行が無い: 飛ばして残りの行を窓に入れる。
    let rows = [row("r1", 1, true), row("r3", 3, false)];
    assert_eq!(checkpoint_window_start(&rows, 3, Some("r3")), 0);
    assert_eq!(last_checkpoint_run_id(&rows, 3, Some("r3")), Some("r1"));
    // 窓の最初の試行（seq 1）の行があれば、replan の前の行は入らない。
    let rows = [row("p1", 1, true), row("n1", 1, false), row("n3", 3, false)];
    assert_eq!(checkpoint_window_start(&rows, 3, Some("n3")), 1);
    assert_eq!(last_checkpoint_run_id(&rows, 3, Some("n3")), None);
}

#[test]
fn last_checkpoint_run_accepts_the_documented_residual_gap() {
    // ADR D2「残る隙間（受け入れる）」: replan の後の試行 1 の行が無く、試行 2 の行（seq 2）が replan の前の
    // 最も新しい行（seq 1）より大きいと、replan の前の行が窓に入る。閉じるには新しい状態が要るので受け入れる。
    let rows = [row("p1", 1, true), row("n2", 2, false)];
    assert_eq!(last_checkpoint_run_id(&rows, 2, Some("n2")), Some("p1"));
}

// ---- store（SELECT・recover_work_unit・migration） ----

fn checkpoint(task_id: TaskId, run_id: &str, seq: u32) -> Checkpoint {
    serde_json::from_value(serde_json::json!({
        "schema": "checkpoint/1",
        "task_id": task_id.to_string(),
        "work_unit": "wu-a",
        "run_id": run_id,
        "run_seq": seq,
        "end": "yielded",
        "source": "worker",
        "next_action": format!("{run_id} の続き"),
        "created_at": "2026-12-09T00:00:00Z",
    }))
    .unwrap()
}

/// unit `wu-a` の run を始める（lease を取って `runs + 1`・`last_run_id`、続けて run の行）。`row_at` が `None` なら
/// 行を書かない（`run_index_start` の前に落ちた隙間）。
fn start_run(store: &SqliteStore, task_id: TaskId, run_id: &str, row_at: Option<&str>) {
    assert!(
        store
            .acquire_work_unit_lease(
                task_id,
                "wu-a",
                run_id,
                StdDuration::from_secs(600),
                None,
                None
            )
            .unwrap()
            .is_some()
    );
    let Some(started_at) = row_at else {
        return;
    };
    let wu = store.work_unit_get("wu-a").unwrap().unwrap();
    store
        .run_index_start(RunRow {
            run_id: run_id.to_string(),
            task_id: task_id.to_string(),
            work_unit_id: Some("wu-a".to_string()),
            role: RunIndexRole::Worker,
            seq: wu.runs,
            status: RunIndexStatus::Running,
            adapter: None,
            model: None,
            account: None,
            session_id: None,
            checkpoint: None,
            usage: None,
            metrics: None,
            started_at: started_at.to_string(),
            finished_at: None,
        })
        .unwrap();
}

fn finish_run(store: &SqliteStore, task_id: TaskId, run_id: &str, with_checkpoint: bool) {
    let seq = store.run_index_get(run_id).unwrap().unwrap().seq;
    assert!(
        store
            .run_index_finish(
                run_id,
                if with_checkpoint {
                    RunIndexStatus::Yielded
                } else {
                    RunIndexStatus::Cancelled
                },
                with_checkpoint.then(|| checkpoint(task_id, run_id, seq)),
                None,
                None,
                time::OffsetDateTime::now_utc(),
            )
            .unwrap()
    );
}

/// 持ち主の無い running の `wu-a` を回収し、戻った状態を返す。
fn recover(store: &SqliteStore, task_id: TaskId) -> WorkUnitStatus {
    let expected = store.work_unit_get("wu-a").unwrap().unwrap();
    assert_eq!(expected.status, WorkUnitStatus::Running);
    assert!(
        store
            .recover_work_unit(
                task_id,
                &expected,
                "restart_reconcile",
                &|_, row, events| { (row, events) }
            )
            .unwrap()
    );
    store.work_unit_get("wu-a").unwrap().unwrap().status
}

/// ADR-0072 D17 の replan の持ち越しと同じ戻し（`crates/task-ops/src/execution.rs`）。
fn replan_reset(store: &SqliteStore, task_id: TaskId) {
    let mut wu: WorkUnitRow = store.work_unit_get("wu-a").unwrap().unwrap();
    let from = wu.status;
    wu.status = WorkUnitStatus::Ready;
    wu.runs = 0;
    wu.continuations = 0;
    wu.retries = 0;
    wu.last_run_id = None;
    store
        .work_unit_transition(
            task_id,
            wu,
            Event::WorkUnitTransitioned {
                work_unit_id: "wu-a".into(),
                key: "a".into(),
                from,
                to: WorkUnitStatus::Ready,
                reason: "replan v2".into(),
                run_id: None,
            },
        )
        .unwrap();
}

#[test]
fn last_checkpoint_run_select_fills_the_derived_value() {
    let store = SqliteStore::open_in_memory().unwrap();
    let task = adopt_sample_plan_with_running_task(&store);
    assert_eq!(
        store
            .work_unit_get("wu-a")
            .unwrap()
            .unwrap()
            .last_checkpoint_run_id,
        None
    );
    start_run(&store, task.id, "run-1", Some("2026-12-09T00:00:01Z"));
    finish_run(&store, task.id, "run-1", true);
    let got = store.work_unit_get("wu-a").unwrap().unwrap();
    assert_eq!(got.last_checkpoint_run_id.as_deref(), Some("run-1"));
    let listed = store.work_units_for(task.id).unwrap();
    let ids: Vec<(&str, Option<&str>)> = listed
        .iter()
        .map(|w| (w.id.as_str(), w.last_checkpoint_run_id.as_deref()))
        .collect();
    assert_eq!(ids, [("wu-a", Some("run-1")), ("wu-b", None)]);
    // 窓の行の一覧も同じ規則（dispatcher の前置きが読む）。
    let window = checkpoint_window(&got, store.runs_for_work_unit("wu-a").unwrap());
    let window: Vec<&str> = window.iter().map(|r| r.run_id.as_str()).collect();
    assert_eq!(window, ["run-1"]);
}

#[test]
fn last_checkpoint_run_orders_equal_started_at_by_seq() {
    // 同じ `started_at` の行は `seq` の順に並べる（rowid の順に頼らない）。seq 2 の行を先に書く。
    let store = SqliteStore::open_in_memory().unwrap();
    let task = adopt_sample_plan_with_running_task(&store);
    start_run(&store, task.id, "run-1", None);
    assert_eq!(recover(&store, task.id), WorkUnitStatus::Ready);
    start_run(&store, task.id, "run-2", Some("2026-12-09T00:00:05Z"));
    finish_run(&store, task.id, "run-2", true);
    store
        .run_index_start(RunRow {
            run_id: "run-1".into(),
            task_id: task.id.to_string(),
            work_unit_id: Some("wu-a".into()),
            role: RunIndexRole::Worker,
            seq: 1,
            status: RunIndexStatus::Cancelled,
            adapter: None,
            model: None,
            account: None,
            session_id: None,
            checkpoint: None,
            usage: None,
            metrics: None,
            started_at: "2026-12-09T00:00:05Z".into(),
            finished_at: None,
        })
        .unwrap();
    let got = store.work_unit_get("wu-a").unwrap().unwrap();
    assert_eq!(got.last_checkpoint_run_id.as_deref(), Some("run-2"));
    let window = checkpoint_window(&got, store.runs_for_work_unit("wu-a").unwrap());
    let window: Vec<(&str, u32)> = window.iter().map(|r| (r.run_id.as_str(), r.seq)).collect();
    assert_eq!(window, [("run-1", 1), ("run-2", 2)]);
}

#[test]
fn last_checkpoint_run_recover_work_unit_uses_the_derivation() {
    let store = SqliteStore::open_in_memory().unwrap();
    let task = adopt_sample_plan_with_running_task(&store);
    // checkpoint の無い run の回収は ready。
    start_run(&store, task.id, "run-1", Some("2026-12-09T00:00:01Z"));
    finish_run(&store, task.id, "run-1", false);
    assert_eq!(recover(&store, task.id), WorkUnitStatus::Ready);
    // checkpoint を残した run の回収は needs_continuation。
    start_run(&store, task.id, "run-2", Some("2026-12-09T00:00:02Z"));
    finish_run(&store, task.id, "run-2", true);
    assert_eq!(recover(&store, task.id), WorkUnitStatus::NeedsContinuation);
    // 次の run（最後の run）が checkpoint を持たずに回収されても、窓の中の run-2 を選ぶ。
    start_run(&store, task.id, "run-3", Some("2026-12-09T00:00:03Z"));
    assert_eq!(recover(&store, task.id), WorkUnitStatus::NeedsContinuation);
    let wu = store.work_unit_get("wu-a").unwrap().unwrap();
    assert_eq!(wu.last_checkpoint_run_id.as_deref(), Some("run-2"));
    // 行を書く前に落ちた run の回収も、窓の中の run-2 を選ぶ。
    start_run(&store, task.id, "run-4", None);
    assert_eq!(recover(&store, task.id), WorkUnitStatus::NeedsContinuation);
    let wu = store.work_unit_get("wu-a").unwrap().unwrap();
    assert_eq!(
        (wu.runs, wu.last_checkpoint_run_id.as_deref()),
        (4, Some("run-2"))
    );
}

#[test]
fn last_checkpoint_run_recover_after_replan_ignores_earlier_checkpoints() {
    let store = SqliteStore::open_in_memory().unwrap();
    let task = adopt_sample_plan_with_running_task(&store);
    start_run(&store, task.id, "p1", Some("2026-12-09T00:00:01Z"));
    finish_run(&store, task.id, "p1", true);
    assert_eq!(recover(&store, task.id), WorkUnitStatus::NeedsContinuation);
    replan_reset(&store, task.id);
    assert_eq!(
        store
            .work_unit_get("wu-a")
            .unwrap()
            .unwrap()
            .last_checkpoint_run_id,
        None
    );
    // replan の後の試行 1 が行を書く前に落ちた: replan の前の p1 は窓の外で、ready に戻る。
    start_run(&store, task.id, "n1", None);
    assert_eq!(recover(&store, task.id), WorkUnitStatus::Ready);
    // replan の後に run の行を持つ試行が checkpoint を残さずに回収された: ready に戻る。
    replan_reset(&store, task.id);
    start_run(&store, task.id, "n2", Some("2026-12-09T00:00:02Z"));
    assert_eq!(recover(&store, task.id), WorkUnitStatus::Ready);
    let wu = store.work_unit_get("wu-a").unwrap().unwrap();
    assert_eq!(wu.last_checkpoint_run_id, None);
    assert!(
        checkpoint_window(&wu, store.runs_for_work_unit("wu-a").unwrap())
            .iter()
            .all(|r| r.run_id == "n2"),
        "replan の前の行は窓に入らない"
    );
}

#[test]
fn last_checkpoint_run_column_is_dropped_by_migration_128() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("schema127.sqlite3");
    {
        let mut conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL)",
        )
        .unwrap();
        for (version, _) in crate::migration_registry::MIGRATIONS
            .iter()
            .filter(|(v, _)| *v <= 127)
        {
            SqliteStore::apply_migration_version(&mut conn, *version).unwrap();
        }
        conn.execute(
            "INSERT INTO work_units (id, task_id, plan_id, key, seq, kind, status, depends_on_json, \
             runs, continuations, retries, last_run_id, last_checkpoint_run_id, json, created_at, \
             updated_at) VALUES ('wu-old', 't', 'p', 'a', 0, 'implement', 'ready', '[]', 0, 0, 0, \
             NULL, NULL, '{}', ?1, ?1)",
            params!["2026-12-09T00:00:00Z"],
        )
        .unwrap();
    }
    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), 128);
    drop(store);
    let conn = Connection::open(&path).unwrap();
    let columns: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('work_units')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(columns.iter().any(|c| c == "last_run_id"));
    assert!(
        !columns.iter().any(|c| c == "last_checkpoint_run_id"),
        "{columns:?}"
    );
    let kept: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM work_units WHERE id = 'wu-old'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, 1, "列を消しても行は残る");
}
