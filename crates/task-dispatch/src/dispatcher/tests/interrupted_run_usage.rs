//! ADR 2026-11-06-budget-usd-caps 付記 2026-12-22 A1〜A3: daemon の停止（SIGTERM の shutdown）と次の daemon の
//! orphan_takeover（SIGKILL の後）で中断した run の usage。
//!
//! 守る不変条件: 中断までに harness が報告した usage（runs 索引の途中の値）は `WorkerFinished` と runs の行に残り、案件の
//! 1 日の予算（`usd_unknown_runs` 0）と自己改善の累計（`Within`）に既知の費用として入る。daemon が何も知らない run は
//! usage 無しで閉じ、`usd_unknown_runs` 1・`UsdUnknown` で止まる（`budget-unknown-cost-stops`）。既存の
//! `orphan_takeover.rs` は中断の outcome と end だけを見ていて、event の usage と予算への入り方を見ていない。

use super::orphan_takeover::{new_active, running_orphan_with, slow_adapter};
use super::*;
use task_core::ProjectId;
use task_core::objective_decisions::{
    AdoptedRootBinding, ObjectiveDecisionKind, ObjectiveEntry, ObjectiveError, append_tx,
    bind_adopted_root_tx,
};
use task_core::pricing::{BudgetRate, BudgetRates};
use task_ops::project_budget::{
    BudgetLimits, SelfImprovementBudget, SelfImprovementCap, self_improvement_within,
};

/// harness が中断までに報告した累積（input 1,000・output 100・cache read 10,000）。下の単価で 2,500 micro-USD。
fn reported() -> task_core::Usage {
    task_core::Usage {
        input_tokens: Some(1_000),
        output_tokens: Some(100),
        cache_read_tokens: Some(10_000),
        ..task_core::Usage::default()
    }
}
const REPORTED_MICROS: u64 = 2_500;

/// `root` を案件 `project` の `adopt` の判断に結ぶ（自己改善の集合に入れる）。
fn adopt(store: &SqliteStore, root: TaskId, project: ProjectId) {
    let task = store.get(root).unwrap().unwrap();
    let now = OffsetDateTime::now_utc();
    let entry = ObjectiveEntry {
        project_id: project.to_string(),
        objective_key: "goal:interrupted-usage".into(),
        kind: ObjectiveDecisionKind::Adopt,
        reason: "soak の提案 (i)".into(),
        reevaluate_when: None,
        refs: vec![],
        fingerprints: vec![],
        decided_by: "cos:run-1".into(),
        thread_id: None,
        run_id: None,
    };
    let bound = store
        .write_tx::<_, ObjectiveError, _>(|tx| {
            let d = append_tx(tx, &entry, now)?;
            bind_adopted_root_tx(tx, &d.id, &task, "h", now)
        })
        .unwrap();
    assert_eq!(bound, AdoptedRootBinding::Bound);
}

/// 中断した run の `WorkerFinished.usage` と runs の行の usage。
fn recorded(
    store: &SqliteStore,
    task: TaskId,
    run: &str,
) -> (Vec<Option<task_core::Usage>>, Option<task_core::Usage>) {
    let finished = store
        .events_for(task)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkerFinished { run_id, usage, .. } if run_id == run => Some(usage),
            _ => None,
        })
        .collect();
    let row = store.run_index_get(run).unwrap().unwrap();
    (finished, row.usage)
}

/// 案件の今日の `usd_unknown_runs`・`usd_micros` と自己改善の累計の判定。単価は run の model に `[budget_rates]` で付ける。
fn budget(store: &SqliteStore, project: ProjectId, run: &str) -> (u32, u64, SelfImprovementBudget) {
    let model = store
        .run_index_get(run)
        .unwrap()
        .unwrap()
        .model
        .expect("model");
    let rates = BudgetRates::new([(
        model,
        BudgetRate {
            input_per_million: 1.0,
            output_per_million: 5.0,
            cache_read_per_million: 0.1,
            cache_write_per_million: 1.25,
        },
    )])
    .unwrap();
    let now = OffsetDateTime::now_utc();
    let project = project.to_string();
    let u = task_ops::project_budget::usage(store, &project, now, &rates).unwrap();
    let limits = BudgetLimits {
        self_improvement_max_usd_total_micros: Some(100_000_000),
        self_improvement_max_attempts: Some(10),
        self_improvement_max_concurrent: Some(10),
        ..BudgetLimits::default()
    };
    let within = self_improvement_within(store, &limits, &project, now, &rates).unwrap();
    (u.usd_unknown_runs, u.usd_micros, within)
}

/// 案件に属し `adopt` に結んだ task を dispatch して走らせ、`report` なら途中の usage を sink と同じ口で記録してから、
/// SIGTERM の shutdown で止める。
fn shutdown_case(report: bool) -> (Arc<SqliteStore>, ProjectId, TaskId, String) {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let now = OffsetDateTime::now_utc();
    let project = ProjectId::new();
    store
        .project_create(&task_core::Project {
            auto_advance: false,
            slug: None,
            archived_at: None,
            paused_from: None,
            id: project,
            title: "p".into(),
            request: "r".into(),
            status: task_core::ProjectStatus::Active,
            workspace: None,
            created_at: now,
            updated_at: now,
        })
        .unwrap();
    let mut task = new_task(
        dir.path(),
        Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
        2,
    );
    task.project_id = Some(project);
    let task_id = task.id;
    store.insert(&task).unwrap();
    adopt(&store, task_id, project);
    let mut d = new_active(&store, slow_adapter());
    tick_after_repo_facts(&mut d).unwrap();
    let run_id = d
        .supervisor
        .runs()
        .values()
        .next()
        .expect("dispatched")
        .run_id
        .clone();
    if report {
        // `TaskSink::usage_progress` と同じ書き込み（ADR 2026-10-20-mlsys-main2-fixes D1-3）。
        assert!(
            store
                .run_index_progress_usage(&run_id, &reported())
                .unwrap()
        );
    }
    assert_eq!(d.interrupt_runs_on_shutdown(), 1);
    (store, project, task_id, run_id)
}

/// 停止で中断した run: 報告された usage が event と行に残り、費用不明に数えない（付記 A1・A2）。
#[tokio::test]
async fn shutdown_interrupt_records_the_reported_usage_and_counts_it_as_known_cost() {
    let (store, project, task_id, run_id) = shutdown_case(true);
    let (finished, row) = recorded(&store, task_id, &run_id);
    assert_eq!(finished, vec![Some(reported())]);
    assert_eq!(row, Some(reported()));
    let (unknown, micros, within) = budget(&store, project, &run_id);
    assert_eq!((unknown, micros), (0, REPORTED_MICROS));
    assert_eq!(within, SelfImprovementBudget::Within);
}

/// 停止で中断した run で daemon が usage を何も知らない: 今までどおり費用不明で止める（付記 A3、fail-closed）。
#[tokio::test]
async fn shutdown_interrupt_without_reported_usage_stays_unknown_and_stops() {
    let (store, project, task_id, run_id) = shutdown_case(false);
    let (finished, row) = recorded(&store, task_id, &run_id);
    assert_eq!(finished, vec![None]);
    assert_eq!(row, None);
    let (unknown, micros, within) = budget(&store, project, &run_id);
    assert_eq!((unknown, micros), (1, 0));
    assert_eq!(
        within,
        SelfImprovementBudget::Exceeded(SelfImprovementCap::UsdUnknown)
    );
}

/// SIGKILL で居なくなった daemon の run（孤児）を次の daemon の orphan_takeover が回収する。`report` なら旧 daemon が
/// 途中の usage を runs 索引に書いていた。
fn orphan_case(report: bool) -> (Arc<SqliteStore>, ProjectId, TaskId, String) {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let project = ProjectId::new();
    let (task_id, run_id) = running_orphan_with(&store, dir.path(), None, false, |t| {
        t.project_id = Some(project);
    });
    adopt(&store, task_id, project);
    if report {
        assert!(
            store
                .run_index_progress_usage(&run_id, &reported())
                .unwrap()
        );
    }
    let mut d = new_active(&store, slow_adapter());
    tick_after_repo_facts(&mut d).unwrap();
    let outcomes: Vec<String> = store
        .events_for(task_id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkerFinished {
                run_id: r, outcome, ..
            } if r == run_id => Some(outcome),
            _ => None,
        })
        .collect();
    assert!(
        outcomes.len() == 1 && outcomes[0].starts_with("interrupted: orphan_takeover"),
        "{outcomes:?}"
    );
    (store, project, task_id, run_id)
}

/// orphan_takeover が回収した run: 旧 daemon が受け取った usage が event と行に残り、費用不明に数えない。
#[tokio::test]
async fn orphan_takeover_records_the_reported_usage_and_counts_it_as_known_cost() {
    let (store, project, task_id, run_id) = orphan_case(true);
    let (finished, row) = recorded(&store, task_id, &run_id);
    assert_eq!(finished, vec![Some(reported())]);
    assert_eq!(row, Some(reported()));
    let (unknown, micros, within) = budget(&store, project, &run_id);
    assert_eq!((unknown, micros), (0, REPORTED_MICROS));
    assert_eq!(within, SelfImprovementBudget::Within);
}

/// orphan_takeover が回収した run で旧 daemon が usage を何も受け取っていない: 費用不明で止める。
#[tokio::test]
async fn orphan_takeover_without_reported_usage_stays_unknown_and_stops() {
    let (store, project, task_id, run_id) = orphan_case(false);
    let (finished, row) = recorded(&store, task_id, &run_id);
    assert_eq!(finished, vec![None]);
    assert_eq!(row, None);
    let (unknown, _, within) = budget(&store, project, &run_id);
    assert_eq!(unknown, 1);
    assert_eq!(
        within,
        SelfImprovementBudget::Exceeded(SelfImprovementCap::UsdUnknown)
    );
}
