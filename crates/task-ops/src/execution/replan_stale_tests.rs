//! ADR-0079 付記（2026-12-10）1. の原則（transaction の外で読んだ unit の行を書く行の元にしない）を replan に当てた形の試験。
//! replan（`plan_replan` → `execution_plan_replan_tx`。CoS の `put_plan_audited` も同じ組み立てを同じ `_tx` に渡す）は節点の
//! unit を transaction の外で読んで書く行を組み、書き込みの transaction で既存の行を書き換える。
//!
//! 守る不変条件: replan が書き換える既存の行のうち、replan の値になるのは計画の欄（`plan_id`・`seq`・`kind`・`depends_on`・
//! `phase`・`spec`・`needs_decisions`）・状態（`status`・`blocked_reason`・`updated_at`）・明示の操作の欄（窓の作り直し・依存の
//! 変わった葉の作り直し・子の結び付きの解除）だけ。他の欄（`child_task_id`・`head_commit`・`lease_run_id`・`lease_expires_at`・
//! `branch` など）は、書き込みの transaction の中で id で読み直した値のまま残る（読みと書きの間に別の writer が書いた値を、
//! 外で読んだ古い行で書き戻さない）。replay（`task_ops::replay`）は DB と同じ状態を出す。
//!
//! 既存の試験で検出できない理由: `race_tests.rs` の `needed_before_hold_race_adoption_hold` は hook の中で unit の状態
//! （`blocked` → `ready`）だけを変え、replan の遷移の `from` の付け替え（`tree_plan::rebase_replan_transition`）と止めを見る。
//! 状態は replan が自分の値で書く欄なので、外で読んだ行を丸ごと書く形でも通る。状態を変えずに他の欄を変える書き込み
//! （子の作り直し・lease の延長・commit）を replan の読みと書きの間に入れる試験は無く、`execution/tests.rs` と store の replan の
//! 試験（`store/tests.rs`）は読みから書き込みまでの間に他の writer を入れない。ここは試験専用の hook
//! （`execution::AFTER_REPLAN_READ`）の中でその書き込みを commit し、別の thread が間に入る競合を 1 thread で sleep・壁時計に
//! 頼らずに作る。

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use task_core::{Budget, Check, Criterion, Task, TaskKind, Tier, WorkerHint, WorkspaceSpec};

/// 計画を採用できる最小の task（`race_tests.rs` の `sample_task` と同じ欄）。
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

/// 段 s1 の /3 の計画: kind task の unit p と leaf a（どちらも依存なし）。`version` は objective に入れる（版ごとに spec が変わる）。
fn plan(version: &str) -> ExecutionPlanSpec {
    serde_json::from_value(serde_json::json!({
        "schema": task_core::EXECUTION_PLAN_SCHEMA_V3,
        "rationale": "one stage",
        "stages": [{"key": "s1", "kind": "implement", "title": "Stage s1"}],
        "units": [
            {
                "key": "p",
                "stage": "s1",
                "kind": "task",
                "skills": ["tree-fixture"],
                "gate": "atomic",
                "title": "Child p",
                "objective": format!("Deliver the p part as its own reviewed task ({version})"),
                "depends_on": [],
                "acceptance": [serde_json::to_value(Criterion {
                    text: "true passes".to_string(),
                    check: Check::Command {
                        cmd: "true".to_string(),
                        expect_exit: 0,
                    },
                })
                .unwrap()],
            },
            {
                "key": "a",
                "stage": "s1",
                "kind": "implement",
                "title": "leaf a",
                "objective": format!("objective of leaf a that is distinct ({version})"),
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

fn moved(u: &WorkUnitRow, to: WorkUnitStatus, reason: &str, run_id: Option<&str>) -> Event {
    Event::WorkUnitTransitioned {
        work_unit_id: u.id.clone(),
        key: u.key.clone(),
        from: u.status,
        to,
        reason: reason.to_string(),
        run_id: run_id.map(str::to_string),
    }
}

/// unit `key` の遷移（`from` → `to`、理由）を記録の順に返す。
fn moves(
    store: &SqliteStore,
    task_id: TaskId,
    key: &str,
) -> Vec<(WorkUnitStatus, WorkUnitStatus, String)> {
    store
        .events_for(task_id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkUnitTransitioned {
                key: k,
                from,
                to,
                reason,
                ..
            } if k == key => Some((from, to, reason)),
            _ => None,
        })
        .collect()
}

/// replay（task・計画・決定・unit）が DB と一致する（`race_tests.rs` の `assert_replay` と同じ検査）。
fn assert_replay(store: &SqliteStore) {
    let report = crate::replay::replay(store).unwrap();
    assert!(report.mismatches.is_empty(), "{:?}", report.mismatches);
    let (wu, _runs, plans, _) = crate::replay::check_and_apply_execution(store, false).unwrap();
    assert!(wu.is_empty(), "{wu:?}");
    assert!(plans.is_empty(), "{plans:?}");
    let (decisions, _) = crate::replay::check_and_apply_decisions(store, false).unwrap();
    assert!(decisions.is_empty(), "{decisions:?}");
}

const LEASE_T1: &str = "2026-12-11T00:10:00Z";
const LEASE_T2: &str = "2026-12-11T00:40:00Z";

/// 付記（2026-12-10）1. と 3. の表の 16（replan）: kind task の unit p は子 c1 を持って `running`、leaf a は run `run-a1` が lease
/// （期限 T1）を持って `running`。人の replan（v2。p と a の objective を変える）の `plan_replan` が節点の unit を読み終えた後・
/// 返す前（hook `AFTER_REPLAN_READ` の中）に、別の writer が状態を変えずに p の子を c2 に作り直し、a の lease を T2 に延ばし、
/// a の commit を記録する。replan の後も c2・T2・commit が残り、計画の欄は v2 になり、replan が自分で書く欄（a の状態と窓の
/// 作り直し）は replan の値になり、replay が一致する。
#[test]
fn needed_before_hold_race_replan_stale() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = sample_task();
    store.create_task(&task, vec![]).unwrap();
    let now = OffsetDateTime::now_utc();
    adopt_human_plan(&store, task.id, plan("v1"), tree_limits(), "human", now)
        .unwrap_or_else(|e| panic!("adopt v1: {e}"));

    // p の子 c1 を作る（`Dispatcher::reconcile_tree_units` の `tree_child_create` と同じ遷移と event）。
    let p = unit(&store, task.id, "p");
    assert_eq!(p.status, WorkUnitStatus::Ready);
    let c1 = TaskId::new();
    let mut row = p.clone();
    row.status = WorkUnitStatus::Running;
    store
        .work_units_apply(
            task.id,
            Vec::new(),
            vec![row],
            vec![
                moved(&p, WorkUnitStatus::Running, "child_created", None),
                Event::ChildTaskCreated {
                    plan_id: p.plan_id.clone(),
                    unit_key: "p".to_string(),
                    child_task_id: c1,
                    depth: 2,
                },
            ],
        )
        .unwrap();
    // a を run `run-a1` に渡す（`acquire_work_unit_lease` と同じ行と遷移）。
    let a = unit(&store, task.id, "a");
    assert_eq!(a.status, WorkUnitStatus::Ready);
    let mut row = a.clone();
    row.status = WorkUnitStatus::Running;
    row.runs = 1;
    row.last_run_id = Some("run-a1".to_string());
    row.lease_run_id = Some("run-a1".to_string());
    row.lease_expires_at = Some(LEASE_T1.to_string());
    row.branch = Some(format!("celeris-wu/{}/a", task.id));
    row.base_commit = Some("base0".to_string());
    store
        .work_units_apply(
            task.id,
            Vec::new(),
            vec![row],
            vec![moved(
                &a,
                WorkUnitStatus::Running,
                "dispatch",
                Some("run-a1"),
            )],
        )
        .unwrap();
    assert_replay(&store);

    // plan_replan の読みの後・書き込みの前に、別の writer が状態を変えずに p の子を作り直し、a の lease を延ばし、a の commit を
    // 記録した形を作る。
    let c2 = TaskId::new();
    let raced = Arc::new(AtomicBool::new(false));
    {
        let (store, raced, id) = (store.clone(), raced.clone(), task.id);
        AFTER_REPLAN_READ.with(|h| {
            *h.borrow_mut() = Some(Box::new(move || {
                let p = unit(&store, id, "p");
                assert_eq!(p.child_task_id, Some(c1.to_string()));
                assert_eq!(p.status, WorkUnitStatus::Running);
                let a = unit(&store, id, "a");
                assert_eq!(a.lease_expires_at.as_deref(), Some(LEASE_T1));
                assert_eq!(a.status, WorkUnitStatus::Running);
                let mut row = a.clone();
                row.lease_expires_at = Some(LEASE_T2.to_string());
                row.head_commit = Some("c0ffee".to_string());
                store
                    .work_units_apply(
                        id,
                        Vec::new(),
                        vec![row],
                        vec![
                            Event::ChildTaskCreated {
                                plan_id: p.plan_id.clone(),
                                unit_key: "p".to_string(),
                                child_task_id: c2,
                                depth: 2,
                            },
                            Event::WorkUnitCommitted {
                                work_unit_id: a.id.clone(),
                                key: a.key.clone(),
                                branch: a.branch.clone().unwrap_or_default(),
                                base: a.base_commit.clone(),
                                commit: "c0ffee".to_string(),
                            },
                        ],
                    )
                    .unwrap();
                raced.store(true, Ordering::SeqCst);
            }));
        });
    }
    let (v2, _) = replan(
        &store,
        task.id,
        plan("v2"),
        "rewrite the objectives".to_string(),
        PlanOrigin::Human,
        None,
        tree_limits(),
        now,
        None,
    )
    .unwrap_or_else(|e| panic!("replan v2: {e}"));
    assert!(
        raced.load(Ordering::SeqCst),
        "the hook between plan_replan's read and its write ran"
    );

    // 他の writer が読みと書きの間に書いた欄は、transaction の中で読み直した値のまま残る。
    let p = unit(&store, task.id, "p");
    let a = unit(&store, task.id, "a");
    assert_eq!(
        p.child_task_id,
        Some(c2.to_string()),
        "p keeps the child re-created between plan_replan's read and its write"
    );
    assert_eq!(
        a.lease_expires_at.as_deref(),
        Some(LEASE_T2),
        "a keeps the lease extended between plan_replan's read and its write"
    );
    assert_eq!(a.lease_run_id.as_deref(), Some("run-a1"));
    assert_eq!(
        a.head_commit.as_deref(),
        Some("c0ffee"),
        "a keeps the commit recorded between plan_replan's read and its write"
    );
    assert_eq!(a.branch, Some(format!("celeris-wu/{}/a", task.id)));
    assert_eq!(a.base_commit.as_deref(), Some("base0"));

    // 計画の欄は新しい版になる。
    for u in [&p, &a] {
        assert_eq!(u.plan_id, v2.id, "{}: plan_id", u.key);
        assert!(
            u.spec.objective.ends_with("(v2)"),
            "{}: spec of v2: {}",
            u.key,
            u.spec.objective
        );
    }
    // replan が自分で書く欄: p は子を持ち越して `running`、a は `ready` に戻り窓を作り直す。
    assert_eq!(p.status, WorkUnitStatus::Running);
    assert_eq!(a.status, WorkUnitStatus::Ready);
    assert_eq!((a.runs, a.continuations, a.retries), (0, 0, 0));
    assert_eq!(a.last_run_id, None);
    assert!(!a.rebase_pending);
    assert_eq!(
        moves(&store, task.id, "a"),
        vec![
            (
                WorkUnitStatus::Ready,
                WorkUnitStatus::Running,
                "dispatch".to_string()
            ),
            (
                WorkUnitStatus::Running,
                WorkUnitStatus::Ready,
                "replan v2".to_string()
            ),
        ]
    );
    assert_eq!(
        moves(&store, task.id, "p"),
        vec![(
            WorkUnitStatus::Ready,
            WorkUnitStatus::Running,
            "child_created".to_string()
        )]
    );
    assert_replay(&store);
}
