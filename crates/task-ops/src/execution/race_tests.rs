//! ADR-0079 付記（2026-12-10）1.・3. の表の 11・16: 採用・replan・後からの採用（`tree_adopt`）は、止めの判定に使う決定の行・
//! 節点の events・unit の行を、自分の書き込みの IMMEDIATE transaction の中で読む。読みと書きの間に別の thread（API・
//! credential・tick）が unit を書く・決定を出すと、外で読んだ判定は古い状態に基づく。
//!
//! 守る不変条件: replan・`tree_adopt::adopt` の commit の直後に、他の open の決定に指された leaf は `ready` として記録されず
//! `blocked(decision)` で、答えるとその前の状態に戻る。書き込みの遷移の `from` は書いた時点の unit の状態（読みの後に別の
//! writer が書いた行を古い行で上書きしない）。replay は DB と同じ状態を出す。
//!
//! 既存の試験で検出できない理由: `execution/tests.rs`・task-dispatch の `needed_before_hold_*` の採用・replan・`tree_adopt` の
//! 試験は、決定と unit の状態を書き込みの関数を呼ぶ前に揃える。判定を transaction の外で読んでから書く形（読みと書きの間の
//! 書き込みを見落とす形）でも通る。ここは試験専用の hook（`execution::AFTER_REPLAN_READ`・`tree_adopt::AFTER_ADOPT_READ`。
//! 読みの後・書き込みの前に 1 回だけ呼ぶ）の中で別の writer の書き込み（replan には credential の再開、`tree_adopt` には決定を
//! 出す側の決定と止め）を commit し、別の thread がその間に入る競合を 1 thread で sleep・壁時計に頼らずに作る。
//!
//! 初回の採用（`adopt_plan_with_children`・`prepare_human_plan_adoption`）にも hook（`BEFORE_ADOPT_WRITE`・
//! `AFTER_HUMAN_ADOPTION_READ`）を置いたが、試験は置かない（理由は進捗の WU file
//! `agent-docs/progress/2026-12-10-needed-before-hold-writers/repro-race.md`）。

use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::tree_adopt::AFTER_ADOPT_READ;
use task_core::{
    Budget, Check, Criterion, DecisionOrigin, DecisionRaisedBy, Task, TaskKind, Tier, WorkerHint,
    WorkspaceSpec,
};

/// 計画を採用できる最小の task（`execution/tests.rs` の `sample_task` と同じ欄。入力の成果物は持たない）。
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

fn leaf(key: &str, deps: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "key": key,
        "stage": "s1",
        "kind": "implement",
        "title": format!("leaf {key}"),
        "objective": format!("objective of leaf {key} that is distinct"),
        "depends_on": deps,
        "checks": [{"cmd": "true", "expect_exit": 0}],
    })
}

fn decision_spec(key: &str, needed_before: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "key": key,
        "question": format!("question {key}"),
        "options": [{"key": "org-vault", "label": "org vault"}, {"key": "manual", "label": "manual entry"}],
        "recommended": "org-vault",
        "cost_of_reversal": "medium",
        "needed_before": needed_before,
    })
}

/// 段 s1 だけの /3 の計画。
fn plan(units: Vec<serde_json::Value>, decisions: Vec<serde_json::Value>) -> ExecutionPlanSpec {
    serde_json::from_value(serde_json::json!({
        "schema": task_core::EXECUTION_PLAN_SCHEMA_V3,
        "rationale": "one stage",
        "stages": [{"key": "s1", "kind": "implement", "title": "Stage s1"}],
        "units": units,
        "decisions": decisions,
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

fn held(u: &WorkUnitRow) -> bool {
    u.status == WorkUnitStatus::Blocked && u.blocked_reason == Some(WorkUnitBlockedReason::Decision)
}

fn moved(u: &WorkUnitRow, to: WorkUnitStatus, reason: &str) -> Event {
    Event::WorkUnitTransitioned {
        work_unit_id: u.id.clone(),
        key: u.key.clone(),
        from: u.status,
        to,
        reason: reason.to_string(),
        run_id: None,
    }
}

fn decision_id(store: &SqliteStore, root: TaskId, key: &str) -> String {
    store
        .decisions_list(Some(root))
        .unwrap()
        .into_iter()
        .rfind(|r| r.key == key)
        .unwrap_or_else(|| panic!("no decision {key}"))
        .id
}

fn answer(store: &SqliteStore, id: &str) -> crate::decision::DecisionOutcome {
    crate::decision::answer(
        store,
        id,
        Some("manual"),
        None,
        "human",
        OffsetDateTime::now_utc(),
    )
    .unwrap_or_else(|e| panic!("answer {id}: {e}"))
}

/// 節点 `node_id` の leaf の run `run` が worker の決定 `key`（`needed_before: [target]`）を出した形: 決定の要求と、`pending`・
/// `ready` の `target` の止め（`hold_row_by_run`）を 1 回の書き込みで記録する（基準の commit の `Dispatcher::worker_decisions` →
/// `worker_finish.rs` の `work_units_apply` と同じ形）。
fn raise_worker_decision(store: &SqliteStore, node_id: TaskId, key: &str, target: &str, run: &str) {
    let node = store.get(node_id).unwrap().unwrap();
    let spec: task_core::decision::DecisionSpec =
        serde_json::from_value(decision_spec(key, &[target])).unwrap();
    let request = task_core::decision::request_from_spec(
        &spec,
        crate::tree::decision_path(store, &node).unwrap(),
        DecisionRaisedBy {
            task_id: node_id,
            run_id: Some(run.to_string()),
            origin: DecisionOrigin::Worker,
        },
    );
    let u = unit(store, node_id, target);
    assert!(matches!(
        u.status,
        WorkUnitStatus::Pending | WorkUnitStatus::Ready
    ));
    let (row, hold) = crate::decision::hold::hold_row_by_run(
        &u,
        &crate::decision::rfc3339(OffsetDateTime::now_utc()),
        run,
    );
    store
        .work_units_apply(
            node_id,
            Vec::new(),
            vec![row],
            vec![
                Event::DecisionRequested {
                    decision: Box::new(request),
                },
                hold,
            ],
        )
        .unwrap();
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

/// unit `key` の遷移が切れ目なく続く（各遷移の `from` が 1 つ前の遷移の `to`）。書き込みが読みの後に別の writer が書いた
/// 行を古い行で上書きすると、その書き込みの遷移の `from` は古い状態になり、ここで切れる（解放は最後の止めの遷移の
/// `from` で戻り先を決めるので、`from` は書いた時点の状態でなければならない。付記 2026-12-09 5.）。
fn assert_moves_chain(store: &SqliteStore, task_id: TaskId, key: &str) {
    let moves = moves(store, task_id, key);
    for pair in moves.windows(2) {
        assert_eq!(
            pair[1].0, pair[0].1,
            "{key}: the transition {:?} starts from a state the previous transition {:?} did not leave: {moves:?}",
            pair[1], pair[0]
        );
    }
}

/// replay（task・計画・決定・unit・run の行の全件）が DB と一致する（task-dispatch の `assert_replay_is_clean` と同じ検査）。
/// `replan_stale_tests.rs` も使う。
pub(super) fn assert_replay(store: &SqliteStore) {
    let report = crate::replay::replay(store).unwrap();
    assert!(report.mismatches.is_empty(), "{:?}", report.mismatches);
    let (wu, runs, plans, _) = crate::replay::check_and_apply_execution(store, false).unwrap();
    assert!(wu.is_empty(), "{wu:?}");
    assert!(runs.is_empty(), "{runs:?}");
    assert!(plans.is_empty(), "{plans:?}");
    let (decisions, _) = crate::replay::check_and_apply_decisions(store, false).unwrap();
    assert!(decisions.is_empty(), "{decisions:?}");
}

/// 付記（2026-12-10）3. の表の 16（replan の止め。`plan_replan` → `execution_plan_replan_tx`。CoS の `put_plan_audited` も同じ
/// `plan_replan`）と表の 2（credential の再開）の競合: u が credential の登録を待つ（`blocked(waiting_for_auth)`）。人の replan
/// （v2）が u を指す計画の決定 d（`needed_before: ["u"]`）を足す。`plan_replan` が節点の unit・決定を読み終えた後・返す前（hook
/// `AFTER_REPLAN_READ` の中。`replan_reason` の先頭）に、credential の thread が u を再開する（`blocked` → `ready`、理由 `credential_resumed`。d はまだ無いので止めない）。
/// replan の直後に u は `blocked(decision)`。d に答えると `ready` に戻る。
#[test]
fn needed_before_hold_race_adoption_hold() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = sample_task();
    store.create_task(&task, vec![]).unwrap();
    let now = OffsetDateTime::now_utc();
    adopt_human_plan(
        &store,
        task.id,
        plan(vec![leaf("a", &[]), leaf("u", &[])], vec![]),
        tree_limits(),
        "human",
        now,
    )
    .unwrap_or_else(|e| panic!("adopt v1: {e}"));
    // dispatcher の `enter_credential_wait` と同じ形（`ready` → `blocked(waiting_for_auth)`）。
    let u = unit(&store, task.id, "u");
    assert_eq!(u.status, WorkUnitStatus::Ready);
    let mut waiting = u.clone();
    waiting.status = WorkUnitStatus::Blocked;
    waiting.blocked_reason = Some(WorkUnitBlockedReason::WaitingForAuth);
    store
        .work_unit_transition(
            task.id,
            waiting,
            moved(&u, WorkUnitStatus::Blocked, "waiting_for_auth"),
        )
        .unwrap();

    // plan_replan の読みの後・書き込みの前に、credential の thread が u を再開した形を作る（`credential_resume::
    // requeue_work_unit` の書き込み。d はまだ記録されていないので、判定つきの再開も u を止めない）。
    let resumed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let (store, resumed, id) = (store.clone(), resumed.clone(), task.id);
        AFTER_REPLAN_READ.with(|h| {
            *h.borrow_mut() = Some(Box::new(move || {
                let u = unit(&store, id, "u");
                assert_eq!(
                    u.blocked_reason,
                    Some(WorkUnitBlockedReason::WaitingForAuth)
                );
                let mut row = u.clone();
                row.status = WorkUnitStatus::Ready;
                row.blocked_reason = None;
                store
                    .work_unit_transition(
                        id,
                        row,
                        moved(&u, WorkUnitStatus::Ready, "credential_resumed"),
                    )
                    .unwrap();
                resumed.store(true, std::sync::atomic::Ordering::SeqCst);
            }));
        });
    }
    replan(
        &store,
        task.id,
        plan(
            vec![leaf("a", &[]), leaf("u", &[])],
            vec![decision_spec("d", &["u"])],
        ),
        "ask d before u".to_string(),
        PlanOrigin::Human,
        None,
        tree_limits(),
        now,
        None,
    )
    .unwrap_or_else(|e| panic!("replan v2: {e}"));
    assert!(
        resumed.load(std::sync::atomic::Ordering::SeqCst),
        "the hook between plan_replan's read and its write resumed u"
    );

    let u = unit(&store, task.id, "u");
    assert!(
        held(&u),
        "u: the replan's decision d holds u resumed between plan_replan's read and its write: {:?} {:?}",
        u.status,
        u.blocked_reason
    );
    // replan の書き込みは、hook の中の再開（`blocked` → `ready`）の後の u を元にする（読んだ時点の `blocked(waiting_for_auth)`
    // の行で書かない）。
    assert_moves_chain(&store, task.id, "u");

    let outcome = answer(&store, &decision_id(&store, task.id, "d"));
    assert_eq!(outcome.resumed, vec!["u".to_string()]);
    assert_eq!(unit(&store, task.id, "u").status, WorkUnitStatus::Ready);
    assert_replay(&store);
}

/// 付記（2026-12-10）3. の表の 11（後からの採用 `tree_adopt::adopt`。task-api の `tree_adopt_op` も同じ `prepare_adopt`）と表の 15
/// （決定を出す側）の競合: 人の計画（段 s1 に kind task の unit p1〈`adopt: <target>`〉、p1 に依存する leaf w、leaf x）を採用した
/// 時点では target はまだ終端でなく、p1 は採用を待つ。target が done になり、人が p1 に target を結ぶ。`prepare_adopt` が w の
/// 昇格（`pending` → `ready`）を組み終えて返す直前（hook の中）に、x の worker の決定 v（`needed_before: ["w"]`）と、まだ
/// `pending` の w の止めが 1 回の書き込みで commit する（`Dispatcher::worker_decisions` の書き込みと同じ形）。採用の直後に w は
/// `blocked(decision)`。v に答えると `ready` に戻る。
#[test]
fn needed_before_hold_race_tree_adopt() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let now = OffsetDateTime::now_utc();
    let project = task_core::Project {
        auto_advance: false,
        slug: None,
        id: task_core::ProjectId::new(),
        title: "adopt".to_string(),
        request: "do it".into(),
        status: task_core::ProjectStatus::Active,
        workspace: None,
        archived_at: None,
        paused_from: None,
        created_at: now,
        updated_at: now,
    };
    store.project_create(&project).unwrap();
    let mut target = sample_task();
    target.title = "already delivered".into();
    target.status = task_core::Status::Reviewing;
    target.project_id = Some(project.id);
    store.create_task(&target, vec![]).unwrap();
    let mut owner = sample_task();
    owner.project_id = Some(project.id);
    store.create_task(&owner, vec![]).unwrap();
    let p1 = serde_json::json!({
        "key": "p1",
        "stage": "s1",
        "kind": "task",
        "skills": ["tree-fixture"],
        "gate": "atomic",
        "title": "Child p1",
        "objective": "Deliver the p1 part as its own reviewed task",
        "depends_on": [],
        "acceptance": [serde_json::to_value(task_core::Criterion {
            text: "true passes".to_string(),
            check: task_core::Check::Command {
                cmd: "true".to_string(),
                expect_exit: 0,
            },
        })
        .unwrap()],
        "adopt": target.id.to_string(),
    });
    let adopted = adopt_human_plan(
        &store,
        owner.id,
        plan(vec![p1, leaf("w", &["p1"]), leaf("x", &[])], vec![]),
        tree_limits(),
        "human",
        now,
    )
    .unwrap_or_else(|e| panic!("adopt the human plan: {e}"));
    assert_eq!(
        adopted
            .adoptions
            .iter()
            .map(|a| a.adopted)
            .collect::<Vec<_>>(),
        vec![false],
        "p1 waits for the target to finish"
    );
    assert_eq!(unit(&store, owner.id, "w").status, WorkUnitStatus::Pending);
    store
        .apply_transition(target.id, task_core::Trigger::ReviewPass, None)
        .unwrap();

    // prepare_adopt の読みの後・書き込みの前に、tick の thread が x の決定 v を記録した形を作る。
    let raised = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let (store, raised, owner_id) = (store.clone(), raised.clone(), owner.id);
        AFTER_ADOPT_READ.with(|h| {
            *h.borrow_mut() = Some(Box::new(move || {
                assert_eq!(unit(&store, owner_id, "w").status, WorkUnitStatus::Pending);
                raise_worker_decision(&store, owner_id, "v", "w", "run-x");
                raised.store(true, std::sync::atomic::Ordering::SeqCst);
            }));
        });
    }
    let outcome = crate::tree_adopt::adopt(
        &store,
        owner.id,
        &crate::tree_adopt::AdoptRequest {
            task_id: target.id,
            stage: "s1".to_string(),
            unit_key: "p1".to_string(),
        },
        &tree_limits().tree,
        "human",
        now,
    )
    .unwrap_or_else(|e| panic!("adopt p1: {e}"));
    assert!(outcome.adopted);
    assert!(
        raised.load(std::sync::atomic::Ordering::SeqCst),
        "the hook between prepare_adopt's read and its write raised v"
    );

    assert_eq!(unit(&store, owner.id, "p1").status, WorkUnitStatus::Done);
    let w = unit(&store, owner.id, "w");
    assert!(
        held(&w),
        "w: x's decision v committed between prepare_adopt's read and its write holds w after the adoption: {:?} {:?}",
        w.status,
        w.blocked_reason
    );

    let answered = answer(&store, &decision_id(&store, owner.id, "v"));
    assert_eq!(answered.resumed, vec!["w".to_string()]);
    assert_eq!(unit(&store, owner.id, "w").status, WorkUnitStatus::Ready);
    assert_replay(&store);
}
