//! ADR-0079 付記（2026-12-10）11.（replan の競合、表の 16）の「残る隙間」の再現: replan の読みと書きの間に daemon が段の統合の
//! repair WU を足す形。
//!
//! 守る不変条件: daemon が統合 WU の `depends_on`・`spec.depends_on` に足した repair の key（計画の key に無いもの）は、replan の
//! 後も統合 WU に残る。統合 WU は repair が done になるまで統合を始めない（依存の昇格が repair を待つ）。統合が done になった
//! 後、段の生きた非統合の行はすべて統合 WU の依存にあり、`task_core::stale_stage_integrations` は段を開き直さない（空を返す）。
//! replay（`task_ops::replay`）は DB と一致する。ただし計画の版の外で daemon が足した repair の行は replay が作らない既知の差
//! （ADR-0079 R7-12。`(repair の key, "presence", "<missing>", "present")`）なので、work unit の差はその 1 件だけを許す
//! （task-dispatch の `needed_before_hold_writers.rs` の `assert_replay_is_clean_but_repair` と同じ検査）。
//!
//! 既存の試験で検出できない理由: `replan_stale_tests.rs` の `needed_before_hold_race_replan_stale` は replan の読みと書きの間に
//! 計画の欄の外（子・lease・commit）だけを書き、`depends_on`（replan が計画の値で書く欄）を変えない。`race_tests.rs` は同じ間に
//! unit の状態だけを変える（`tree_plan::rebase_replan_transition` と止めを見る）。`execution/tests.rs` の repair の依存の持ち越しの
//! 試験は repair を replan の読みの前に足すので、replan は外で読んだ行に repair の key を見つけて持ち越す。replan の読みの後に
//! repair を足す試験は無い。ここは試験専用の hook（`execution::AFTER_REPLAN_READ`）の中で、`Dispatcher::add_integration_repair`
//! と同じ組み立て関数（`integration_repair::integration_repair_build`）を同じ書き込みの口（`work_units_judge_node_tx` +
//! `judge_hold`）に渡して commit し、別の thread が間に入る競合を 1 thread で sleep・壁時計に頼らずに作る。

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use task_core::{
    Budget, Check, Criterion, StoreError, Task, TaskKind, Tier, WorkUnitContext, WorkUnitKind,
    WorkUnitSpec, WorkerHint, WorkspaceSpec,
};

/// 計画を採用できる最小の task（`replan_stale_tests.rs`・`race_tests.rs` の `sample_task` と同じ欄）。
fn sample_task() -> Task {
    let now = OffsetDateTime::now_utc();
    Task {
        harness_id: None,
        requirements: Default::default(),
        tree: None,
        paused_at: None,
        routing: None,
        mode: Default::default(),
        skills: Vec::new(),
        repos: Vec::new(),
        id: TaskId::new(),
        parent_id: None,
        kind: TaskKind::Execute,
        title: "t".to_string(),
        objective: "o".to_string(),
        acceptance: vec![Criterion {
            text: "x".to_string(),
            check: Check::Human,
        }],
        inputs: vec![],
        depends_on: vec![],
        status: task_core::Status::Draft,
        priority: 0,
        worker_hint: WorkerHint {
            tier: Tier::Standard,
        },
        workspace: WorkspaceSpec::Local {
            path: PathBuf::from("/tmp/ws"),
            mode: None,
        },
        budget: Budget {
            max_turns: 10,
            max_wall_secs: 600,
            max_retries: 2,
            max_tokens: None,
        },
        attempts: 0,
        lease: None,
        created_at: now,
        updated_at: now,
        role: None,
        genre: None,
        aggregate: false,
        project_id: None,
        milestone_id: None,
        assignee: None,
        conversation: None,
        labels: Vec::new(),
        category: Default::default(),
    }
}

fn tree_limits() -> ExecutionLimits {
    let mut limits = ExecutionLimits::default();
    limits.tree.enabled = true;
    limits
}

/// 2 段の /3 の計画: 段 s1 の leaf x、段 s2 の leaf y（どちらも依存なし）。`version` は y の objective に入れる（x は版で変えない。
/// done の x の spec を変えない replan）。
fn plan(version: &str) -> ExecutionPlanSpec {
    serde_json::from_value(serde_json::json!({
        "schema": task_core::EXECUTION_PLAN_SCHEMA_V3,
        "rationale": "two stages",
        "stages": [
            {"key": "s1", "kind": "implement", "title": "Stage s1"},
            {"key": "s2", "kind": "implement", "title": "Stage s2"},
        ],
        "units": [
            {
                "key": "x",
                "stage": "s1",
                "kind": "implement",
                "title": "leaf x",
                "objective": "objective of leaf x that stays the same",
                "depends_on": [],
                "checks": [{"cmd": "true", "expect_exit": 0}],
            },
            {
                "key": "y",
                "stage": "s2",
                "kind": "implement",
                "title": "leaf y",
                "objective": format!("objective of leaf y that is distinct ({version})"),
                "depends_on": [],
                "checks": [{"cmd": "true", "expect_exit": 0}],
            },
        ],
    }))
    .unwrap()
}

fn unit(store: &SqliteStore, task_id: TaskId, key: &str) -> WorkUnitRow {
    store
        .work_units_for(task_id)
        .unwrap()
        .into_iter()
        .find(|u| u.key == key)
        .unwrap_or_else(|| panic!("no unit {key}"))
}

fn moved(u: &WorkUnitRow, from: WorkUnitStatus, to: WorkUnitStatus, reason: &str) -> Event {
    Event::WorkUnitTransitioned {
        work_unit_id: u.id.clone(),
        key: u.key.clone(),
        from,
        to,
        reason: reason.to_string(),
        run_id: None,
    }
}

/// unit `key` を今の状態から `running`（`start`）を経て `done`（`done`）にする（dispatch・統合の開始と完了の遷移）。
fn run_to_done(store: &SqliteStore, task_id: TaskId, key: &str, start: &str, done: &str) {
    let u = unit(store, task_id, key);
    let mut row = u.clone();
    row.status = WorkUnitStatus::Done;
    // replay は葉の dispatch の遷移を run に数える（`acquire_work_unit_lease` が `runs` を足すのと同じ）。
    if start == "dispatch" {
        row.runs += 1;
    }
    store
        .work_units_apply(
            task_id,
            Vec::new(),
            vec![row],
            vec![
                moved(&u, u.status, WorkUnitStatus::Running, start),
                moved(&u, WorkUnitStatus::Running, WorkUnitStatus::Done, done),
            ],
        )
        .unwrap();
}

/// 段 s1 の統合の repair WU の spec（`Dispatcher::schedule_integration_check_repair` が組む形。key は `repair-s1-1`）。
fn repair_spec() -> WorkUnitSpec {
    WorkUnitSpec {
        key: "repair-s1-1".to_string(),
        kind: WorkUnitKind::Repair,
        title: "repair (fmt): 工程 s1 の統合後の検査".to_string(),
        objective: "fix the formatting after integrating stage s1".to_string(),
        depends_on: vec![],
        done_when: vec![],
        checks: vec![],
        context: WorkUnitContext::default(),
        harness: None,
        features: None,
        budget: None,
        outputs: vec![],
        phase: Some("s1".to_string()),
    }
}

/// replay の差（task・work unit・計画・決定）を決定的な形で返す。work unit の差は `(key, field, replayed, stored)`。
type ReplayDiffs = (
    Vec<String>,
    Vec<(String, String, String, String)>,
    Vec<String>,
    Vec<String>,
);

fn replay_diffs(store: &SqliteStore) -> ReplayDiffs {
    let report = crate::replay::replay(store).unwrap();
    let (wu, _runs, plans, _) = crate::replay::check_and_apply_execution(store, false).unwrap();
    let (decisions, _) = crate::replay::check_and_apply_decisions(store, false).unwrap();
    (
        report.mismatches.iter().map(|m| format!("{m:?}")).collect(),
        wu.iter()
            .map(|m| {
                (
                    m.key.clone(),
                    m.field.clone(),
                    m.replayed.clone(),
                    m.stored.clone(),
                )
            })
            .collect(),
        plans.iter().map(|m| format!("{m:?}")).collect(),
        decisions.iter().map(|m| format!("{m:?}")).collect(),
    )
}

/// 付記（2026-12-10）11. の残る隙間（表の 16 の replan と表の 5 の `add_integration_repair` の競合）: 段 s1 の leaf x が done で、
/// s1 の統合 WU が `running`。人の replan（v2。段 s1 を残し、s2 の y の objective だけを変える）の `plan_replan` が節点の unit を
/// 読み終えた後・返す前（hook `AFTER_REPLAN_READ` の中）に、daemon が統合後の検査の不合格で段 s1 の repair WU repair-s1-1 を足し、
/// 統合 WU を `pending` に戻して repair-s1-1 に依存させる（`add_integration_repair` と同じ組み立て関数と口）。
///
/// assert: (a) replan の後も統合 WU の `depends_on` と `spec.depends_on` に repair-s1-1 がある。(b) repair-s1-1 と統合 WU を
/// done にした後、`stale_stage_integrations` が空（段を開き直さない）。(c) replay の差は repair の行の presence だけ。
/// 失敗の出力に全部の観測が出るよう、観測を先に集めてから assert する。
#[test]
fn needed_before_hold_race_replan_integration_repair() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = sample_task();
    store.create_task(&task, vec![]).unwrap();
    let now = OffsetDateTime::now_utc();
    adopt_human_plan(&store, task.id, plan("v1"), tree_limits(), "human", now)
        .unwrap_or_else(|e| panic!("adopt v1: {e}"));

    let integ_key = task_core::integrate_key("s1");
    run_to_done(&store, task.id, "x", "dispatch", "done");
    // 段 s1 の統合を始める（`start_integration` と同じ遷移）。
    let integ = unit(&store, task.id, &integ_key);
    assert_eq!(integ.depends_on, vec!["x".to_string()]);
    let mut row = integ.clone();
    row.status = WorkUnitStatus::Running;
    store
        .work_units_apply(
            task.id,
            Vec::new(),
            vec![row],
            vec![moved(
                &integ,
                integ.status,
                WorkUnitStatus::Running,
                "integrate",
            )],
        )
        .unwrap();
    let clean = replay_diffs(&store);
    assert_eq!(
        clean,
        (vec![], vec![], vec![], vec![]),
        "replay is clean before the race"
    );

    // plan_replan の読みの後・書き込みの前に、daemon が段 s1 の統合の repair を足した形を作る。
    let repair = repair_spec();
    let raced = Arc::new(AtomicBool::new(false));
    {
        let (store, raced, id, integ_id, spec) = (
            store.clone(),
            raced.clone(),
            task.id,
            integ.id.clone(),
            repair.clone(),
        );
        AFTER_REPLAN_READ.with(|h| {
            *h.borrow_mut() = Some(Box::new(move || {
                assert_eq!(unit(&store, id, &integ_key).status, WorkUnitStatus::Running);
                let at = format_rfc3339(OffsetDateTime::now_utc()).unwrap();
                let build = integration_repair::integration_repair_build(
                    id,
                    &integ_id,
                    &spec,
                    "fmt",
                    "integration_check_failed",
                    &at,
                );
                store
                    .write_tx(|tx| {
                        task_core::store::work_units_judge_node_tx(
                            tx,
                            id,
                            &build,
                            &crate::decision::hold::judge_hold,
                        )
                    })
                    .unwrap_or_else(|e: StoreError| panic!("add the integration repair: {e}"));
                let integ = unit(&store, id, &integ_key);
                assert_eq!(integ.status, WorkUnitStatus::Pending);
                assert!(integ.depends_on.contains(&spec.key), "{integ:?}");
                assert_eq!(unit(&store, id, &spec.key).status, WorkUnitStatus::Ready);
                raced.store(true, Ordering::SeqCst);
            }));
        });
    }
    replan(
        &store,
        task.id,
        plan("v2"),
        "rewrite leaf y".to_string(),
        PlanOrigin::Human,
        None,
        tree_limits(),
        now,
        None,
    )
    .unwrap_or_else(|e| panic!("replan v2: {e}"));
    assert!(
        raced.load(Ordering::SeqCst),
        "the hook between plan_replan's read and its write added the integration repair"
    );

    // 観測を集める: replan の後の統合 WU と repair の行。
    let integ_after = unit(&store, task.id, &integ.key);
    let repair_after = unit(&store, task.id, &repair.key);
    // repair が終わり、統合が終わった（`finish_phase_integration` の done）後の段の開き直しの判定と replay。
    run_to_done(&store, task.id, &repair.key, "dispatch", "done");
    run_to_done(&store, task.id, &integ.key, "integrate", "integrated");
    let rows = store.work_units_for(task.id).unwrap();
    let stale = task_core::stale_stage_integrations(&rows);
    let diffs = replay_diffs(&store);
    let observed = format!(
        "integration after replan: status={:?} depends_on={:?} spec.depends_on={:?}; repair after replan: status={:?}; \
         stale_stage_integrations after both done={stale:?}; replay mismatches={:?}; replay work unit diffs={:?}; \
         replay plan diffs={:?}; replay decision diffs={:?}",
        integ_after.status,
        integ_after.depends_on,
        integ_after.spec.depends_on,
        repair_after.status,
        diffs.0,
        diffs.1,
        diffs.2,
        diffs.3,
    );

    // (a) daemon が足した repair の依存は replan の後も残る。
    assert!(
        integ_after.depends_on.contains(&repair.key),
        "(a) the integration unit keeps the repair dependency added between plan_replan's read and its write: {observed}"
    );
    assert!(
        integ_after.spec.depends_on.contains(&repair.key),
        "(a) spec.depends_on keeps the repair dependency: {observed}"
    );
    // (b) 統合は repair を含めて済み、段を開き直さない。
    assert!(
        stale.is_empty(),
        "(b) no stage integration is reopened after the repair and the integration are done: {observed}"
    );
    // (c) replay は repair の行の presence（replay が作らない既知の差。ADR-0079 R7-12）だけが違う。
    assert!(diffs.0.is_empty(), "(c) replay mismatches: {observed}");
    assert_eq!(
        diffs.1,
        vec![(
            repair.key.clone(),
            "presence".to_string(),
            "<missing>".to_string(),
            "present".to_string()
        )],
        "(c) replay work unit diffs: {observed}"
    );
    assert!(diffs.2.is_empty(), "(c) replay plan diffs: {observed}");
    assert!(diffs.3.is_empty(), "(c) replay decision diffs: {observed}");
}
