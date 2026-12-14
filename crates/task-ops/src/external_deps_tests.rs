//! ADR-0079 付記（2026-12-10）1. の原則（transaction の外で読んだ unit の行を書く行の元にしない）を [`settle_external`] に当てる
//! 試験。試験専用の hook（[`BEFORE_SETTLE_WRITE`]）は `#[cfg(test)]` で crate の中にしか見えないので、task-dispatch の
//! `needed_before_hold_stale.rs` ではなくここに置く。偽の store（メモリの SQLite）だけで、実 LLM・外部ネットワーク・sleep・
//! 壁時計の比較に頼らない。

use super::*;
use crate::execution::{adopt_plan, replan};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use task_core::{
    Budget, Check, Criterion, ExecutionLimits, ExecutionPlanSpec, PlanOrigin, Status, Task,
    TaskKind, Tier, WorkUnitContext, WorkUnitKind, WorkUnitSpec, WorkerHint, WorkspaceSpec,
};
use time::OffsetDateTime;

/// 試験の task（計画を持つ節点。作業場所は読まない）。
fn node_task() -> Task {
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
        title: "node".to_string(),
        objective: "settle the child dependency".to_string(),
        acceptance: vec![Criterion {
            text: "x".to_string(),
            check: Check::Human,
        }],
        inputs: Vec::new(),
        depends_on: vec![],
        status: Status::Ready,
        priority: 0,
        worker_hint: WorkerHint {
            tier: Tier::Standard,
        },
        workspace: WorkspaceSpec::Local {
            path: std::path::PathBuf::from("unused-workspace"),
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

fn unit_spec(key: &str, depends_on: &[&str]) -> WorkUnitSpec {
    WorkUnitSpec {
        key: key.to_string(),
        kind: WorkUnitKind::Implement,
        title: format!("title {key}"),
        objective: format!("objective for the {key} step, spelled out plainly"),
        depends_on: depends_on.iter().map(|s| s.to_string()).collect(),
        done_when: vec![],
        checks: vec![],
        context: WorkUnitContext::default(),
        harness: None,
        features: None,
        budget: None,
        outputs: vec![],
        phase: Some("build".to_string()),
    }
}

/// v2 の計画: 工程 build の unit `keys`（`a` だけが子 `lit` に依存する）。`with_child` なら子 `lit` を宣言する。
fn plan(keys: &[&str], with_child: bool) -> ExecutionPlanSpec {
    ExecutionPlanSpec {
        stages: Vec::new(),
        units: Vec::new(),
        decisions: Vec::new(),
        schema: task_core::EXECUTION_PLAN_SCHEMA_V2.to_string(),
        rationale: "a waits for the child lit; b does not".to_string(),
        work_units: keys
            .iter()
            .map(|k| match *k {
                "a" => unit_spec("a", &["child:lit"]),
                k => unit_spec(k, &[]),
            })
            .collect(),
        phases: vec![task_core::PhaseSpec {
            key: "build".to_string(),
            kind: WorkUnitKind::Implement,
            title: "build".to_string(),
        }],
        children: if with_child {
            vec![task_core::ExecutionChildSpec {
                requirements: Default::default(),
                key: "lit".to_string(),
                title: "survey".to_string(),
                objective: "a separate deliverable".to_string(),
                acceptance: vec![Criterion {
                    text: "ok".to_string(),
                    check: Check::Command {
                        cmd: "true".to_string(),
                        expect_exit: 0,
                    },
                }],
                genre: None,
                skills: vec![],
                features: None,
                depends_on: vec![],
            }]
        } else {
            Vec::new()
        },
        design_brief: None,
    }
}

/// unit `key` の遷移（`from`・`to`・理由。`seq` が `after` より後）。
fn moves_after(
    store: &SqliteStore,
    task_id: TaskId,
    key: &str,
    after: u64,
) -> Vec<(WorkUnitStatus, WorkUnitStatus, String)> {
    store
        .events_for(task_id)
        .unwrap()
        .into_iter()
        .filter(|(seq, _)| *seq > after)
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

fn last_seq(store: &SqliteStore, task_id: TaskId) -> u64 {
    store
        .events_for(task_id)
        .unwrap()
        .last()
        .map_or(0, |(seq, _)| *seq)
}

fn unit_status(store: &SqliteStore, task_id: TaskId, key: &str) -> Option<WorkUnitStatus> {
    store
        .work_units_for(task_id)
        .unwrap()
        .into_iter()
        .find(|u| u.key == key)
        .map(|u| u.status)
}

/// task・計画・unit・決定の replay が DB の行と一致する（task-dispatch の `assert_replay_is_clean` と同じ検査）。
fn assert_replay_is_clean(store: &SqliteStore) {
    let report = crate::replay::replay(store).unwrap();
    assert!(report.mismatches.is_empty(), "{:?}", report.mismatches);
    let (wu, runs, plans, _) = crate::replay::check_and_apply_execution(store, false).unwrap();
    assert!(wu.is_empty(), "{wu:?}");
    assert!(runs.is_empty(), "{runs:?}");
    assert!(plans.is_empty(), "{plans:?}");
    let (decisions, _) = crate::replay::check_and_apply_decisions(store, false).unwrap();
    assert!(decisions.is_empty(), "{decisions:?}");
}

/// ADR-0079 付記（2026-12-10）1.（transaction の外で読んだ unit の行を書く行の元にしない）の、[`settle_external`]（3. の表の
/// 10）の古い行の書き戻し: 節点の v2 の計画で unit a が子 lit（`child:lit`）に依存し、子が done になる。dispatcher の
/// `resolve_child_dependencies` が渡す unit の行（transaction の外で読んだ `pending` の a）から `settle_external` が昇格の行を組んだ
/// 後・書き込みの transaction の前（hook の中）に、人の replan（`PUT /tasks/{id}/execution-plan` と同じ
/// `task_ops::execution::replan`、origin human）が a を計画から外して `superseded` にする。
///
/// 守る不変条件: writer の書き込みの後も a は `superseded` のまま（replan の書き込みが残る）で、replan の遷移の後に writer の
/// 遷移（`pending` → `ready`、理由 `child_done`）が書かれず、replay（`task_ops::replay`）は DB と同じ状態を出す。
///
/// 既存の試験で検出できない理由: task-dispatch の `needed_before_hold_settle_external` と `unit_task_deps.rs`・`task_waits.rs` の
/// 試験は、unit の行を読んでから `settle_external` の書き込みまでの間に他の writer を入れない（読んだ行が書く時点でも最新）。
/// 外で読んだ行をそのまま判定つきの書き込みに渡して id だけで行全体を書く形（直す前の形）でも通る。ここは試験専用の
/// hook（[`BEFORE_SETTLE_WRITE`]。読みの後・書き込みの transaction の前に 1 回だけ呼ぶ）の中で replan を commit し、別の
/// thread（API）の書き込みが読みと書きの間に入る順を 1 thread で決定的に作る。
#[test]
fn needed_before_hold_race_settle_external_stale() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = node_task();
    let task_id = task.id;
    store.create_task(&task, vec![]).unwrap();
    adopt_plan(
        &store,
        task_id,
        plan(&["a", "b"], true),
        PlanOrigin::Fixture,
        None,
        ExecutionLimits::default(),
        OffsetDateTime::now_utc(),
    )
    .unwrap_or_else(|e| panic!("adopt v1: {e}"));
    let mut child = node_task();
    child.parent_id = Some(task_id);
    child.status = Status::Done;
    child.labels = vec!["child-lit".to_string()];
    store.create_task(&child, vec![]).unwrap();
    // dispatcher の `resolve_child_dependencies` が渡す、transaction の外で読んだ節点の unit の行。
    let units = store.work_units_for(task_id).unwrap();
    assert_eq!(
        unit_status(&store, task_id, "a"),
        Some(WorkUnitStatus::Pending)
    );
    assert_replay_is_clean(&store);

    // settle_external が昇格の行を組んだ後・書き込みの transaction の前に、別の thread（API）が人の replan を commit した形を作る。
    let replanned = Arc::new(AtomicBool::new(false));
    {
        let (store, flag) = (store.clone(), replanned.clone());
        BEFORE_SETTLE_WRITE.with(|h| {
            *h.borrow_mut() = Some(Box::new(move || {
                assert_eq!(
                    unit_status(&store, task_id, "a"),
                    Some(WorkUnitStatus::Pending),
                    "the hook runs after the writer's read and before its write"
                );
                let (_, diff) = replan(
                    &store,
                    task_id,
                    plan(&["b"], false),
                    "drop a (human PUT)".to_string(),
                    PlanOrigin::Human,
                    None,
                    ExecutionLimits::default(),
                    OffsetDateTime::now_utc(),
                    None,
                )
                .unwrap_or_else(|e| panic!("human replan in the hook: {e}"));
                assert_eq!(diff.removed, vec!["a".to_string()]);
                flag.store(true, Ordering::SeqCst);
            }));
        });
    }
    let before = last_seq(&store, task_id);
    let settled = settle_external(
        &store,
        task_id,
        &units,
        crate::dep_integration::DepReader::inline(&Default::default()),
    )
    .unwrap();
    assert!(
        replanned.load(Ordering::SeqCst),
        "the hook between settle_external's read and its write replanned a away: {settled:?}"
    );

    let moves = moves_after(&store, task_id, "a", before);
    assert_eq!(
        unit_status(&store, task_id, "a"),
        Some(WorkUnitStatus::Superseded),
        "a stays superseded by the replan committed between settle_external's read and its write: {moves:?}"
    );
    assert_eq!(
        moves,
        vec![(
            WorkUnitStatus::Pending,
            WorkUnitStatus::Superseded,
            "replan v2".to_string()
        )],
        "settle_external writes no transition for a over the replan"
    );
    assert_replay_is_clean(&store);
}

/// 節点 `task_id` に、unit `target` を `needed_before` に持つ open の決定の要求だけを記録する（unit の行は変えない）。
fn raise_open_decision(store: &SqliteStore, task_id: TaskId, target: &str) {
    use task_core::decision::{
        CostOfReversal, DecisionKind, DecisionOption, DecisionOrigin, DecisionRaisedBy,
        DecisionRequest, DecisionStatus,
    };
    let node = store.get(task_id).unwrap().unwrap();
    let opt = |k: &str| DecisionOption {
        key: k.to_string(),
        label: k.to_string(),
        consequence: None,
    };
    let request = DecisionRequest {
        id: "01DECSETTLE".to_string(),
        key: "w".to_string(),
        kind: DecisionKind::Choice,
        question: "q".to_string(),
        options: vec![opt("x"), opt("y")],
        recommended: "x".to_string(),
        cost_of_reversal: CostOfReversal::Low,
        cost_note: None,
        needed_before: vec![target.to_string()],
        path: crate::tree::decision_path(store, &node).unwrap(),
        raised_by: DecisionRaisedBy {
            task_id,
            run_id: None,
            origin: DecisionOrigin::Planner,
        },
        status: DecisionStatus::Open,
        answer: None,
        withdrawn_reason: None,
    };
    let event = Event::DecisionRequested {
        decision: Box::new(request),
    };
    store.append_event(task_id, &event).unwrap();
}

/// 守る不変条件: 失敗した子（`child:lit`）を待つ `pending` の unit a は、open の決定に指されていても `settle_external` が
/// `blocked(dependency_failed)`（遷移は `pending` → `blocked`、理由 `dependency_failed`）で書き、決定の止め
/// （`blocked(decision)`）に替えない（判定の口 [`judge_settle`] は昇格の行だけを `judge_promotion` に通す）。
///
/// 既存の試験で検出できない理由: `dependency_failed` を書く既存の試験（task-dispatch の木の試験）は決定の無い節点だけを使う。
/// 直す前の `settle_external` は `dependency_failed` を口に通さずに書いていたので、口に通す形にして初めて、`pending` からの
/// 遷移を昇格とみなす `judge_promotion` に失敗の行を渡すと止めに替わる誤りが起こりうる。
#[test]
fn needed_before_hold_settle_external_dependency_failed_not_held() {
    let store = SqliteStore::open_in_memory().unwrap();
    let task = node_task();
    let task_id = task.id;
    store.create_task(&task, vec![]).unwrap();
    adopt_plan(
        &store,
        task_id,
        plan(&["a", "b"], true),
        PlanOrigin::Fixture,
        None,
        ExecutionLimits::default(),
        OffsetDateTime::now_utc(),
    )
    .unwrap_or_else(|e| panic!("adopt v1: {e}"));
    let mut child = node_task();
    child.parent_id = Some(task_id);
    child.status = Status::Failed;
    child.labels = vec!["child-lit".to_string()];
    store.create_task(&child, vec![]).unwrap();
    raise_open_decision(&store, task_id, "a");
    let units = store.work_units_for(task_id).unwrap();
    assert_eq!(
        unit_status(&store, task_id, "a"),
        Some(WorkUnitStatus::Pending)
    );

    let before = last_seq(&store, task_id);
    let settled = settle_external(
        &store,
        task_id,
        &units,
        crate::dep_integration::DepReader::inline(&Default::default()),
    )
    .unwrap();
    assert!(settled.changed, "{settled:?}");
    let a = store
        .work_units_for(task_id)
        .unwrap()
        .into_iter()
        .find(|u| u.key == "a")
        .unwrap();
    assert_eq!(
        (a.status, a.blocked_reason),
        (
            WorkUnitStatus::Blocked,
            Some(WorkUnitBlockedReason::DependencyFailed)
        )
    );
    assert_eq!(
        moves_after(&store, task_id, "a", before),
        vec![(
            WorkUnitStatus::Pending,
            WorkUnitStatus::Blocked,
            "dependency_failed".to_string()
        )]
    );
    assert_replay_is_clean(&store);
}
