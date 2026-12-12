//! ADR-0072（Phase E2）: ExecutionPlan の採用（`POST /tasks/{id}/execution-plan`、
//! `celerisctl execution plan set|show`）。
//!
//! 判断（D14 の検証・D15 の scheduler）はすべて `task_core::execution_plan` の純粋関数にあり、
//! ここは I/O（store 呼び出し）と id・時刻の発行だけを行う（ADR-0001 D2）。

use std::collections::{BTreeMap, BTreeSet};

use task_core::execution_plan::{
    PlanContext, PlanValidationError, ReplanOps, ReplanUpdate, validate_with,
};
use task_core::{
    Event, ExecutionLimits, ExecutionPlanRow, ExecutionPlanSpec, PlanOrigin, PlanStatus,
    SqliteStore, TaskId, WorkUnitBlockedReason, WorkUnitRow, WorkUnitStatus, new_id,
};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::error::OpsError;

/// ADR-0134 D1: a blocked daemon repair cannot be carried into a new plan.
pub(crate) fn is_blocked_daemon_repair(row: &WorkUnitRow, daemon_added: bool) -> bool {
    row.kind == task_core::WorkUnitKind::Repair
        && row.status == WorkUnitStatus::Blocked
        && matches!(
            row.blocked_reason,
            Some(WorkUnitBlockedReason::PlanIssue) | Some(WorkUnitBlockedReason::Limit)
        )
        && daemon_added
}

fn format_rfc3339(t: OffsetDateTime) -> Result<String, OpsError> {
    t.format(&Rfc3339)
        .map_err(|e| OpsError::Validation(format!("time formatting error: {e}")))
}

/// ADR-0074 D2.1（Phase F3 途中確認）: 採用・replan と同じ transaction で `Task.routing.pause_after` を
/// 計画 `spec` の工程の key の集合へ解決する event。v1（`phases` が空）は常に空集合（無害）。
fn pause_points_resolved(task: &task_core::Task, plan_id: &str, spec: &ExecutionPlanSpec) -> Event {
    let routing = task.routing.as_ref();
    Event::PausePointsResolved {
        plan_id: plan_id.to_owned(),
        phases: task_core::resolve_plan_pause_points(
            &routing.map(|r| r.pause_after.clone()).unwrap_or_default(),
            spec,
        ),
        source: routing.map(|r| r.pause_after_source).unwrap_or_default(),
    }
}

/// D14 の検証エラーを 1 行の文言にする（`OpsError::Validation`。API は 422、`celerisctl` はそのまま表示）。
pub fn describe_validation_errors(errors: &[PlanValidationError]) -> String {
    errors
        .iter()
        .map(|e| e.to_string())
        .collect::<Vec<_>>()
        .join("; ")
}

/// D14 の検証（`validate_with`）と、/3 の unit の `task:<id>` 依存の検証（ADR 2026-11-11-unit-task-dependencies D4。
/// 存在・自分の木の外・同じ案件・循環なし）。人・CoS の採用と replan が通る。planner の計画は dispatcher が同じ
/// `unit_task_deps::plan_errors` で見る。
fn validate_for_task(
    store: &SqliteStore,
    task: &task_core::Task,
    spec: &ExecutionPlanSpec,
    limits: ExecutionLimits,
    done_work_units: &[(String, task_core::WorkUnitSpec)],
    ctx: PlanContext,
) -> Result<task_core::ValidatedPlan, OpsError> {
    let validated = validate_with(spec, limits, done_work_units, ctx)
        .map_err(|errors| OpsError::Validation(describe_validation_errors(&errors)))?;
    describe_task_dependency_errors(&crate::unit_task_deps::plan_errors(
        store,
        task,
        &validated.spec,
    )?)
    .map_or(Ok(validated), |m| Err(OpsError::Validation(m)))
}

/// ADR 2026-11-11-unit-task-dependencies D4: 拒んだ `task:` 依存の理由（無ければ `None`）。dispatcher の planner の検査も使う。
pub fn describe_task_dependency_errors(
    errors: &[task_core::TaskDependencyError],
) -> Option<String> {
    (!errors.is_empty()).then(|| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    })
}

/// D14/D5: 計画を検証し、新規に採用する（`execution_plans` / `work_units` の行と
/// `Event::ExecutionPlanned` を同じトランザクションで書く）。
///
/// - タスクが無ければ `OpsError::NotFound`。
/// - `spec` が D14 の検証に落ちれば `OpsError::Validation`。
/// - タスクに既に `active` な計画があれば `OpsError::Store(StoreError::InUse)`（E2 は新規のみ。
///   replan は Phase E4）。
pub fn adopt_plan(
    store: &SqliteStore,
    task_id: TaskId,
    spec: ExecutionPlanSpec,
    origin: PlanOrigin,
    planner_run_id: Option<String>,
    limits: ExecutionLimits,
    now: OffsetDateTime,
) -> Result<ExecutionPlanRow, OpsError> {
    adopt_plan_with_children(
        store,
        task_id,
        spec,
        origin,
        planner_run_id,
        limits,
        now,
        Vec::new(),
        None,
    )
}

/// ADR-0074 D3.7（Phase F4b (f)）: `adopt_plan` と同じ。`children`（`delegate::plan_children` を
/// 通った子 Task）が空でなければ、採用と同じトランザクションで子を作り `Event::Delegated{run_id:
/// <planner run>}` を残す（`SqliteStore::execution_plan_adopt_tree_tx` の後に `delegate_plan_children_tx` を同じ `write_tx` で）。
/// ADR-0079 付記（2026-12-09）9.・付記（2026-12-10）: `tree_plan`（planner の /3 の計画の unit の gate の結果）があれば、採用の
/// 決定の要求（`tree_plan::adoption_holds` → `plan_hold_writes`: `leaf_too_large` → `limit` → 計画の決定）を版の event の後に同じ
/// トランザクションで積み、止めの行と遷移は `execution_plan_adopt_tree_tx` が書き込みの transaction の中で口
/// （`tree_plan::PlanHolds::judge`）に通して組む（人の初回の採用〈[`prepare_human_plan_adoption`]〉と同じ形）。
#[allow(clippy::too_many_arguments)]
pub fn adopt_plan_with_children(
    store: &SqliteStore,
    task_id: TaskId,
    spec: ExecutionPlanSpec,
    origin: PlanOrigin,
    planner_run_id: Option<String>,
    limits: ExecutionLimits,
    now: OffsetDateTime,
    children: Vec<task_core::Task>,
    tree_plan: Option<crate::tree_plan::TreePlanOutcome>,
) -> Result<ExecutionPlanRow, OpsError> {
    let Some(task) = store.get(task_id)? else {
        return Err(OpsError::NotFound(task_id));
    };
    // ADR-0079（Phase R1a）: /3 の `adopt` は origin human だけ、kind task の unit は木の深さで決まる。
    let ctx = PlanContext {
        origin,
        depth: task_core::tree::depth_of(&task),
    };
    let validated = validate_for_task(store, &task, &spec, limits, &[], ctx)?;

    let plan_id = new_id();
    let created_at = format_rfc3339(now)?;

    // ADR-0074 D1.4（Phase F2b）: v2 は工程ごとに統合 WU（`integrate-<phase>`）を足し、工程の障壁
    // つきで ready を決める。v1 は従来どおり（依存が無ければ ready）。
    let work_units: Vec<WorkUnitRow> = task_core::materialize_work_units(
        &task_id.to_string(),
        &plan_id,
        &validated.spec,
        &validated.topological_order,
        &created_at,
        &mut |_| new_id(),
    );

    // ADR 2026-10-23-stage-order-and-plan-stall D3: 新規の採用でも同じ規則（検証を通った計画では起きないが、規則を 1 つにする）。
    let dangling =
        task_core::execution_plan::dependency_without_row_errors(&work_units, &work_units);
    if !dangling.is_empty() {
        return Err(OpsError::Validation(describe_validation_errors(&dangling)));
    }

    // ADR-0074 D2.1（Phase F3 途中確認）: 採用と同じトランザクションで `Task.routing.pause_after`
    // を工程の key の集合へ解決する。v1（`phases` が空）は常に空集合（無害）。
    let pause_points_event = pause_points_resolved(&task, &plan_id, &validated.spec);

    let plan = ExecutionPlanRow {
        id: plan_id.clone(),
        task_id: task_id.to_string(),
        version: 1,
        origin,
        planner_run_id,
        status: PlanStatus::Active,
        spec: validated.spec.clone(),
        created_at: created_at.clone(),
        superseded_at: None,
    };
    let event = Event::ExecutionPlanned {
        plan_id: plan_id.clone(),
        version: 1,
        origin,
        supersedes: None,
        reason: None,
        plan: Box::new(validated.spec),
    };
    let holds = match tree_plan {
        Some(outcome) => {
            crate::tree_plan::adoption_holds(store, &task, &plan, &work_units, outcome, now)?
        }
        None => crate::tree_plan::PlanHoldWrites::default(),
    };
    let run_id = plan.planner_run_id.as_deref().unwrap_or("planner");
    #[cfg(test)]
    run_hook(&BEFORE_ADOPT_WRITE);
    store.write_tx(|tx| {
        // 既存の task の採用（`adoptions`）は渡さないので、`false`（採用する task の競合）にはならない。
        SqliteStore::execution_plan_adopt_tree_tx(
            tx,
            task_id,
            plan.clone(),
            work_units,
            vec![pause_points_event],
            event,
            holds.events,
            Vec::new(),
            &|ctx, row, events| holds.holds.judge(ctx, row, events),
        )?;
        SqliteStore::delegate_plan_children_tx(tx, task_id, run_id, children)
    })?;
    Ok(plan)
}

/// ADR-0079 D2 / D8 / D15（Phase R5b-prep）: 人の計画（origin human）の採用の結果。
#[derive(Debug)]
pub struct HumanPlanAdopted {
    pub plan: ExecutionPlanRow,
    /// 計画の unit の `adopt` の結果（/3 で `adopt` を持つ unit ごと）。
    pub adoptions: Vec<crate::tree_adopt::AdoptionOutcome>,
    /// 計画の決定として出した決定の要求（`DecisionRequested`、origin human）の数。
    pub decisions_raised: usize,
    /// root の /3 の計画について計算した承認の要否（人の計画は承認を挟まない。報告に理由を残すため）。
    pub approval: Option<task_core::PlanApproval>,
}

/// Caller-transaction payload for adopting a human-authored plan.
#[derive(Debug)]
pub struct PreparedHumanPlanAdoption {
    pub result: HumanPlanAdopted,
    pub work_units: Vec<WorkUnitRow>,
    pub extra_events: Vec<Event>,
    pub event: Event,
    pub after_events: Vec<Event>,
    pub adoptions: Vec<task_core::TreeAdoption>,
    /// 止めの口の材料（ADR-0079 付記 2026-12-10。`execution_plan_adopt_tree_tx` の transaction の中で行を通す）。
    pub holds: crate::tree_plan::PlanHolds,
}

/// ADR-0079 D2 / D8 / D15（Phase R5b-prep）: 人が書いた計画を採用する（`PUT/POST /tasks/{id}/execution-plan`、
/// `celerisctl execution plan set`）。`limits` は **daemon の実効の上限**（`[execution.tree]` を含む）。
///
/// - /1・/2、または木が無効: 従来の [`adopt_plan`]（/3 は `TreeDisabled` で 422）。1 バイトも変えない。
/// - /3（木が有効）: planner の計画と**同じ経路**を通す: 検証（origin human なので `adopt` を書ける）→ unit の gate
///   （`tree_plan::unit_gate_plan`、上げる・下げる・`UnitGateOverridden`）→ kind task の unit の repos の検査 →
///   採用の直後の止め（`tree_plan::plan_hold_writes`: 木の上限・`leaf_too_large`・計画の決定の要求〈origin human〉・
///   答えの無い決定を待つ leaf の `blocked(decision)`）。unit の `adopt` は同じトランザクションで結ぶ
///   （`tree_adopt::apply_plan_adoptions`）。計画・止め・採用は 1 トランザクション（`execution_plan_adopt_tree`。
///   PUT の直後に dispatcher が止める前の unit を拾わない）。
/// - root の計画の承認（D8 の `PlanGate`）は挟まない（書いた人が承認したものとみなす）。代わりに報告の流れに
///   1 件残す（承認が要る形なら理由も）。部をまたぐ子の認可の質問（ADR-0074 F4b）も人の計画には出さない
///   （書いた人が認可の主体。SPEC §3.1）。
pub fn adopt_human_plan(
    store: &SqliteStore,
    task_id: TaskId,
    spec: ExecutionPlanSpec,
    limits: ExecutionLimits,
    by: &str,
    now: OffsetDateTime,
) -> Result<HumanPlanAdopted, OpsError> {
    let prepared = prepare_human_plan_adoption(store, task_id, spec, limits, by, now)?;
    let holds = prepared.holds;
    if !store.execution_plan_adopt_tree(
        task_id,
        prepared.result.plan.clone(),
        prepared.work_units,
        prepared.extra_events,
        prepared.event,
        prepared.after_events,
        prepared.adoptions,
        &|ctx, row, events| holds.judge(ctx, row, events),
    )? {
        return Err(OpsError::TreeAdopt {
            conflict: true,
            code: "adopt_conflict",
            detail: "an adopted task changed concurrently; read it again and retry".to_string(),
        });
    }
    record_human_plan_notice(store, &prepared.result, by, now);
    Ok(prepared.result)
}

/// Preserve the human-plan informational notice as a best-effort post-commit write.
pub fn record_human_plan_notice(
    store: &SqliteStore,
    adopted: &HumanPlanAdopted,
    by: &str,
    now: OffsetDateTime,
) {
    let Some(approval) = adopted.approval.as_ref() else {
        return;
    };
    let Ok(task_id) = adopted.plan.task_id.parse::<TaskId>() else {
        return;
    };
    let Ok(Some(task)) = store.get(task_id) else {
        return;
    };
    let reasons = if approval.required {
        approval.reasons.clone()
    } else {
        Vec::new()
    };
    let (headline, body) = crate::plan_gate::human_plan_notice(&adopted.plan.spec, by, &reasons);
    let _ = crate::plan_gate::record_plan_notice(store, &task, &headline, &body, now);
}

/// Build the complete write set for a human plan adoption without mutating the store.
pub fn prepare_human_plan_adoption(
    store: &SqliteStore,
    task_id: TaskId,
    spec: ExecutionPlanSpec,
    limits: ExecutionLimits,
    by: &str,
    now: OffsetDateTime,
) -> Result<PreparedHumanPlanAdoption, OpsError> {
    let Some(task) = store.get(task_id)? else {
        return Err(OpsError::NotFound(task_id));
    };
    if spec.schema != task_core::EXECUTION_PLAN_SCHEMA_V3 || !limits.tree.enabled {
        // The legacy plan path also needs a prepared write set; use the common validation and
        // materialization path below, with tree behavior disabled.
        let plan = validate_with(
            &spec,
            limits,
            &[],
            PlanContext {
                origin: PlanOrigin::Human,
                depth: task_core::tree::depth_of(&task),
            },
        )
        .map_err(|errors| OpsError::Validation(describe_validation_errors(&errors)))?;
        let plan_id = new_id();
        let created_at = format_rfc3339(now)?;
        let rows = task_core::materialize_work_units(
            &task_id.to_string(),
            &plan_id,
            &plan.spec,
            &plan.topological_order,
            &created_at,
            &mut |_| new_id(),
        );
        let row = ExecutionPlanRow {
            id: plan_id.clone(),
            task_id: task_id.to_string(),
            version: 1,
            origin: PlanOrigin::Human,
            planner_run_id: None,
            status: PlanStatus::Active,
            spec: plan.spec.clone(),
            created_at,
            superseded_at: None,
        };
        let planned = Event::ExecutionPlanned {
            plan_id,
            version: 1,
            origin: PlanOrigin::Human,
            supersedes: None,
            reason: None,
            plan: Box::new(plan.spec),
        };
        let pause = pause_points_resolved(&task, &row.id, &row.spec);
        return Ok(PreparedHumanPlanAdoption {
            result: HumanPlanAdopted {
                plan: row,
                adoptions: Vec::new(),
                decisions_raised: 0,
                approval: None,
            },
            work_units: rows,
            extra_events: vec![pause],
            event: planned,
            after_events: Vec::new(),
            adoptions: Vec::new(),
            holds: crate::tree_plan::PlanHolds::default(),
        });
    }
    let ctx = PlanContext {
        origin: PlanOrigin::Human,
        depth: task_core::tree::depth_of(&task),
    };
    let validated = validate_for_task(store, &task, &spec, limits, &[], ctx)?;
    let mut adopt_limits = limits;
    let (validated, outcome) = crate::tree_plan::unit_gate_plan(
        store,
        &task,
        validated,
        &[],
        limits,
        &mut adopt_limits,
        PlanOrigin::Human,
    );
    crate::tree::check_task_unit_repos(store, &task, &validated.spec)
        .map_err(OpsError::Validation)?;

    let plan_id = new_id();
    let created_at = format_rfc3339(now)?;
    let mut rows: Vec<WorkUnitRow> = task_core::materialize_work_units(
        &task_id.to_string(),
        &plan_id,
        &validated.spec,
        &validated.topological_order,
        &created_at,
        &mut |_| new_id(),
    );
    let pause_points_event = pause_points_resolved(&task, &plan_id, &validated.spec);
    let plan = ExecutionPlanRow {
        id: plan_id.clone(),
        task_id: task_id.to_string(),
        version: 1,
        origin: PlanOrigin::Human,
        planner_run_id: None,
        status: PlanStatus::Active,
        spec: validated.spec.clone(),
        created_at: created_at.clone(),
        superseded_at: None,
    };
    let planned = Event::ExecutionPlanned {
        plan_id: plan_id.clone(),
        version: 1,
        origin: PlanOrigin::Human,
        supersedes: None,
        reason: None,
        plan: Box::new(validated.spec),
    };
    let adoptions =
        crate::tree_adopt::apply_plan_adoptions(store, &task, &plan, &mut rows, by, now)?;
    let mut after = adoptions.events;
    let holds = match outcome {
        Some(outcome) => {
            crate::tree_plan::adoption_holds(store, &task, &plan, &rows, outcome, now)?
        }
        None => crate::tree_plan::PlanHoldWrites::default(),
    };
    after.extend(holds.events);
    let approval = if task_core::tree::is_tree_child(&task) {
        None
    } else {
        let facts = crate::plan_gate::approval_facts(store, &task, &plan)?;
        let root_id = task_core::tree::root_id_of(&task);
        let allowances = crate::decision::limit_allowances(store, root_id, None)?;
        let tree = task_core::tree::limits_with_allowances(&limits.tree, &allowances);
        Some(task_core::tree::plan_approval(&facts, &tree))
    };
    #[cfg(test)]
    run_hook(&AFTER_HUMAN_ADOPTION_READ);
    Ok(PreparedHumanPlanAdoption {
        result: HumanPlanAdopted {
            plan,
            adoptions: adoptions.outcomes,
            decisions_raised: holds.raised,
            approval,
        },
        work_units: rows,
        extra_events: vec![pause_points_event],
        event: planned,
        after_events: after,
        adoptions: adoptions.adoptions,
        holds: holds.holds,
    })
}

/// ADR-0072 D17（Phase E4）: [`replan`] が計算した差分（監査・GUI 用。版の履歴の「差分の件数」）。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct ReplanDiff {
    /// 新しい key（新規の WorkUnit）。
    pub added: Vec<String>,
    /// 既存（未完了）の WorkUnit で spec または依存が変わったもの。
    pub changed: Vec<String>,
    /// 新しい版に無くなった未完了の WorkUnit（`superseded` にする）。
    pub removed: Vec<String>,
    /// ADR-0079 R5b-fix1: 人の replan が spec を上書きした done の WorkUnit（状態は `done` のまま。
    /// `Event::WorkUnitSpecOverridden`）。planner の replan では常に空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overridden_done: Vec<String>,
    /// ADR-0079 R6-4: 別の段階（工程）へ移した未完了の WorkUnit（`<key>(<前の段階>→<新しい段階>)`）。行の
    /// `work_units.phase` も新しい段階に書き換える。`ExecutionPlanned.reason` にも `phase: …` として残す。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<String>,
    /// ADR-0079 付記「R7-9」D2: 統合済み（done）だった段階のうち、この版で unit が増えたので統合 WU を `pending` に
    /// 戻した段階の key。`ExecutionPlanned.reason` にも `stage_reopened: …` として残す。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reopened_stages: Vec<String>,
}

/// D17: 計画を版更新する（旧 `active` な計画を `superseded` にし、新しい版を採用する）。
///
/// - `done` の WorkUnit は**保持する**（行に触れない。`validate` が key/spec 不変を検証済み）。
///   ADR-0079 R5b-fix1: 人の replan（`origin == Human`）だけは done の WU の spec を上書きできる。その行は
///   `done` のまま `spec` / `updated_at` だけを新しい版の spec に置き換え（`plan_id` / `seq` / 依存は元のまま）、
///   `Event::WorkUnitSpecOverridden` と `ReplanDiff.overridden_done` に残す。
/// - 未完了で新しい版にも残る key は、その場で spec・依存・状態（`ready`/`pending`。依存がすべて
///   `done` なら `ready`）を更新する。
/// - 未完了で新しい版に無い key は `superseded`（`WorkUnitTransitioned{reason: "replan v<n>"}`）。
/// - 新しい key は新規の行として追加する。
/// - ADR-0079 付記（2026-12-09）9.・付記（2026-12-10）: /3 の木では、決め直した行の止め（`tree_plan` の `leaf_too_large`・`limit`、
///   計画の決定、決定の待ち）を、`execution_plan_replan_tx` が書き込みの transaction の中で口（`tree_plan::PlanHolds::judge`。
///   材料は `tree_plan::replan_holds`）に通して組み、版の event の後に積む（`tree_plan` は planner の unit の gate の結果。
///   人・CoS・celerisctl は `None`）。待ちのある unit を `ready` と記録しない。replan の遷移の `from` は書く時点の状態にする。
///
/// - タスクが無ければ `OpsError::NotFound`。
/// - `active` な計画が無ければ `OpsError::Validation`（replan は既存の計画の上でだけ行う）。
/// - `spec` が D14 の検証（done 不変を含む）に落ちれば `OpsError::Validation`。
/// - 新しい key が、過去に（superseded 含め）使われた key と衝突すれば `OpsError::Validation`
///   （`work_units` の `UNIQUE(task_id, key)` を先に検査する）。
/// - 旧版が並行に置き換わっていれば `OpsError::Store(StoreError::InUse)`。
#[allow(clippy::too_many_arguments)]
pub fn replan(
    store: &SqliteStore,
    task_id: TaskId,
    spec: ExecutionPlanSpec,
    reason: String,
    origin: PlanOrigin,
    planner_run_id: Option<String>,
    limits: ExecutionLimits,
    now: OffsetDateTime,
    tree_plan: Option<crate::tree_plan::TreePlanOutcome>,
) -> Result<(ExecutionPlanRow, ReplanDiff), OpsError> {
    let (write, diff) = plan_replan(
        store,
        task_id,
        spec,
        reason,
        origin,
        planner_run_id,
        limits,
        now,
        tree_plan,
    )?;
    let new_plan = write.new_plan.clone();
    let holds = write.holds;
    let carry = write.carry;
    store.write_tx(|tx| {
        SqliteStore::execution_plan_replan_tx(
            tx,
            write.task_id,
            write.old_plan_id,
            write.new_plan,
            write.updated_work_units,
            write.new_work_units,
            write.extra_events,
            write.plan_event,
            write.after_events,
            &|ctx, row, events| holds.judge(ctx, row, events),
            &|current, row| carry.carry(current, row),
        )
    })?;
    Ok((new_plan, diff))
}

/// ADR 2026-10-22-stalled-auto-replan D7: 新しい版 `new` が前の版 `old` から done の unit の `checks` しか変えていないか
/// （done の unit の checks を前の版のものに戻すと、unit の集合・各 spec・段階が前の版と同じ）。
fn only_done_checks_changed(
    old: &task_core::ExecutionPlanSpec,
    new: &task_core::ExecutionPlanSpec,
    done_work_units: &[(String, task_core::WorkUnitSpec)],
) -> bool {
    if old.phases != new.phases {
        return false;
    }
    let old_units: BTreeMap<&str, &task_core::WorkUnitSpec> =
        old.work_units.iter().map(|w| (w.key.as_str(), w)).collect();
    if old_units.len() != new.work_units.len() {
        return false;
    }
    new.work_units.iter().all(|w| {
        let Some(prev) = old_units.get(w.key.as_str()) else {
            return false;
        };
        if done_work_units.iter().any(|(k, _)| k == &w.key) {
            let mut restored = w.clone();
            restored.checks = prev.checks.clone();
            &restored == *prev
        } else {
            w == *prev
        }
    })
}

/// ADR-0079 D9（Phase R2b）・付記（2026-12-09）6.（選択肢 I）: replan が kind task の unit の行を `running` で持ち越し、子の
/// 結び付き（`child_task_id`・`head_commit`・`base_commit`）を保つか。子がまだ走っている（unit `running`）か、子の done の時点で
/// 決定の待ちで止めた（`blocked(decision)`。子は done で答えを待つ）unit。持ち越しの遷移の行き先は `running` で、replay
/// （`task_ops::replay`）はその遷移を版の event の前に当てて同じ行を作る。次の照合（task-dispatch の `reconcile_tree_units`）が
/// 子の終わりの写しか止めをやり直す。子が failed / cancelled だった unit（`failed`）は持ち越さず、結び付きを外して同じ unit
/// から新しい子を作らせる（attempt + 1。元の子の task とブランチは残る）。
fn carries_child(u: &WorkUnitRow) -> bool {
    u.kind == task_core::WorkUnitKind::Task
        && u.child_task_id.is_some()
        && match u.status {
            WorkUnitStatus::Running => true,
            WorkUnitStatus::Blocked => u.blocked_reason == Some(WorkUnitBlockedReason::Decision),
            _ => false,
        }
}

/// [`replan`] の検証と書き込みの組み立て（読むだけ）。
#[allow(clippy::too_many_arguments)]
pub fn plan_replan(
    store: &SqliteStore,
    task_id: TaskId,
    spec: ExecutionPlanSpec,
    reason: String,
    origin: PlanOrigin,
    planner_run_id: Option<String>,
    limits: ExecutionLimits,
    now: OffsetDateTime,
    tree_plan: Option<crate::tree_plan::TreePlanOutcome>,
) -> Result<(ReplanWrite, ReplanDiff), OpsError> {
    let Some(task) = store.get(task_id)? else {
        return Err(OpsError::NotFound(task_id));
    };
    let Some(active) = store.execution_plan_active(task_id)? else {
        return Err(OpsError::Validation(
            "task has no active execution plan to replan".to_string(),
        ));
    };
    let all_units = store.work_units_for(task_id)?;
    let current: Vec<WorkUnitRow> = all_units
        .iter()
        .filter(|u| u.status.is_active())
        .cloned()
        .collect();
    // ADR-0074 D1.4（Phase F2b）: daemon が足した WU（統合 WU、統合の repair WU）は計画の spec に
    // 無いので、done の不変条件（`validate`）の対象にしない（行はそのまま持ち越す）。
    // ADR-0079 D9（Phase R2b）: /3 は段階を工程として /2 と同じ行に写す（`internal_view`）。統合 WU・工程の
    // 障壁・daemon が足した WU の扱いは /2 と同じ。
    let active_internal = task_core::internal_view(&active.spec);
    let plan_keys: BTreeSet<String> = active_internal
        .work_units
        .iter()
        .map(|w| w.key.clone())
        .collect();
    let v2 = task_core::is_phased_schema(&spec.schema);
    let v3 = spec.schema == task_core::EXECUTION_PLAN_SCHEMA_V3;
    let new_phases: BTreeSet<String> = task_core::internal_view(&spec)
        .phases
        .iter()
        .map(|p| p.key.clone())
        .collect();
    // ADR-0074 F5-fix: dispatcher（planner run の検証）と同じ規則を task-core の関数で共有する。
    let daemon_added = |u: &WorkUnitRow| -> bool {
        task_core::is_daemon_added_work_unit(&active.spec, u)
            || (v2 && u.phase.is_some() && !plan_keys.contains(u.key.as_str()))
    };
    // ADR-0134 D1: replan の新しい版で superseded にする、止まった daemon の repair WU。
    let blocked_daemon_repair = |u: &WorkUnitRow| is_blocked_daemon_repair(u, daemon_added(u));
    let superseded_repair_keys: BTreeSet<String> = current
        .iter()
        .filter(|u| blocked_daemon_repair(u))
        .map(|u| u.key.clone())
        .collect();
    let done_work_units: Vec<(String, task_core::WorkUnitSpec)> = current
        .iter()
        .filter(|u| u.status == WorkUnitStatus::Done && !daemon_added(u))
        .map(|u| (u.key.clone(), u.spec.clone()))
        .collect();
    let ctx = PlanContext {
        origin,
        depth: task_core::tree::depth_of(&task),
    };
    let validated = validate_for_task(store, &task, &spec, limits, &done_work_units, ctx)?;

    let internal = task_core::internal_view(&validated.spec).into_owned();
    // ADR 2026-10-22-stalled-auto-replan D7: 統合の失敗からの自動 replan に、done の unit の `checks` しか変えない
    // planner の計画は進展なしとして拒む（同じ統合が同じ失敗を繰り返すだけ。本番 2026-10-22 moshi-brewed）。
    if origin == PlanOrigin::Planner
        && let Some(failed_key) =
            crate::plan_gate::pending_integration_auto_replan(&store.events_for(task_id)?)
        && only_done_checks_changed(&active_internal, &internal, &done_work_units)
    {
        return Err(OpsError::Validation(format!(
            "no progress: the replan after the failed integration {failed_key} only changes the checks of done \
             units; add a new unit (a fix or repair leaf) that changes the code or the environment, or raise a decision"
        )));
    }
    let new_keys: BTreeSet<&str> = internal.work_units.iter().map(|w| w.key.as_str()).collect();
    // `work_units.key` は `UNIQUE(task_id, key)`。過去（superseded を含む）に使われた key を「新しい」key として再利用する計画
    // （D5・ADR-0079 付記「R7-3」D3）、daemon の足した WU の key を書いた計画（R7-12 D3）、始まった行の kind を task と leaf の
    // 間で変える計画（ADR 2026-11-11-replan-unit-kind-change D2）を拒む（`task_core::execution_plan::replan_row_errors`）。
    let retired =
        task_core::execution_plan::replan_row_errors(&active.spec, &validated.spec, &all_units);
    if !retired.is_empty() {
        return Err(OpsError::Validation(describe_validation_errors(&retired)));
    }

    let new_plan_id = new_id();
    let created_at = format_rfc3339(now)?;
    let new_version = active.version + 1;
    let done_keys: BTreeSet<&str> = done_work_units.iter().map(|(k, _)| k.as_str()).collect();

    let mut diff = ReplanDiff::default();
    let (mut updated_work_units, mut ops) = (Vec::new(), BTreeMap::new());
    let mut extra_events = Vec::new();

    // ADR-0079 R5b-fix1: 人の replan が spec を上書きした done の WU（検証が planner の計画には許さない）。
    for (key, new_spec, changed_fields) in
        task_core::done_work_unit_overrides(&validated.spec, &done_work_units)
    {
        let Some(existing) = current.iter().find(|u| u.key == key) else {
            continue;
        };
        let mut row = existing.clone();
        row.spec = new_spec;
        row.updated_at = created_at.clone();
        extra_events.push(Event::WorkUnitSpecOverridden {
            work_unit_id: row.id.clone(),
            key: row.key.clone(),
            plan_id: new_plan_id.clone(),
            plan_version: new_version,
            changed_fields,
        });
        diff.overridden_done.push(key);
        updated_work_units.push(row);
    }

    // 削除: 現在アクティブだが新しい版に無い（done では起き得ない。validate が検証済み）。
    // 統合 WU は下で工程ごとにまとめて扱う。
    for u in &current {
        // ADR-0074 F5-fix: daemon が足した WU（統合 WU・統合の repair WU）は planner の視野に無い
        // ので、新しい版に書かれていなくても superseded にしない（base のまま持ち越す）。統合 WU は
        // 下で工程ごとにまとめて扱う。統合の repair WU は、その工程が新しい版から消えたときだけ
        // superseded にする（統合 WU と一緒に消える）。
        if u.kind == task_core::WorkUnitKind::Integrate {
            continue;
        }
        // ADR-0134 D1: 止まった（blocked(plan_issue|limit)）daemon の repair WU は、段が新しい版に残っても
        // 持ち越さない（そのままでは進めないという daemon 自身の判定。直す内容は planner が新しい葉で書く）。
        if daemon_added(u)
            && u.phase.as_deref().is_some_and(|p| new_phases.contains(p))
            && !blocked_daemon_repair(u)
        {
            continue;
        }
        if u.status != WorkUnitStatus::Done && !new_keys.contains(u.key.as_str()) {
            let mut row = u.clone();
            let from = row.status;
            row.status = WorkUnitStatus::Superseded;
            row.blocked_reason = None;
            row.updated_at = created_at.clone();
            extra_events.push(Event::WorkUnitTransitioned {
                work_unit_id: row.id.clone(),
                key: row.key.clone(),
                from,
                to: WorkUnitStatus::Superseded,
                reason: format!("replan v{new_version}"),
                run_id: None,
            });
            diff.removed.push(u.key.clone());
            updated_work_units.push(row);
        }
    }

    let mut new_work_units = Vec::new();
    for (seq, &idx) in validated.topological_order.iter().enumerate() {
        let wu_spec = internal.work_units[idx].clone();
        if done_keys.contains(wu_spec.key.as_str()) {
            // done は不変。行には触れない（`plan_id`/`seq` も元のまま）。
            continue;
        }
        let all_deps_done = wu_spec
            .depends_on
            .iter()
            .all(|d| done_keys.contains(d.as_str()));
        let status = if all_deps_done {
            WorkUnitStatus::Ready
        } else {
            WorkUnitStatus::Pending
        };
        let needs_decisions = if v3 {
            task_core::effective_needs_decisions(&validated.spec, &wu_spec.key)
        } else {
            Vec::new()
        };
        match current.iter().find(|u| u.key == wu_spec.key) {
            Some(existing) => {
                // ADR-0079 D9（Phase R2b）・付記（2026-12-09）6.: 子を持ち越す kind task の unit（[`carries_child`]）は
                // `running` のまま残し、他の kind task の unit は子の結び付きを外して新しい子を作らせる。
                let child_alive = carries_child(existing);
                let status = if child_alive {
                    WorkUnitStatus::Running
                } else {
                    status
                };
                let from = existing.status;
                let spec_changed = existing.spec != wu_spec;
                if spec_changed || from != status {
                    diff.changed.push(wu_spec.key.clone());
                }
                let mut row = existing.clone();
                row.plan_id = new_plan_id.clone();
                row.seq = seq as u32;
                // ADR 2026-11-11-replan-unit-kind-change D1: 行の kind は新しい版の unit の kind（始まった行は上で拒んだ）。
                row.kind = wu_spec.kind;
                // ADR 2026-10-20-replan-dep-change-wu-rebase D1/D2: 同じ段の依存先が変わった葉は、次の
                // prepare が旧 WU ブランチを退避して新しい起点から作り直す（branch / base / head を消す）。
                let rebase = row.kind != task_core::WorkUnitKind::Task
                    && task_core::same_phase_dependencies_changed(
                        &existing.depends_on,
                        existing.phase.as_deref(),
                        &|k| {
                            current
                                .iter()
                                .find(|u| u.key == k)
                                .and_then(|u| u.phase.clone())
                        },
                        &wu_spec.depends_on,
                        wu_spec.phase.as_deref(),
                        &|k| {
                            internal
                                .work_units
                                .iter()
                                .find(|w| w.key == k)
                                .and_then(|w| w.phase.clone())
                        },
                    );
                row.depends_on = wu_spec.depends_on.clone();
                // ADR-0079 R6-4: 段階（工程）を移した未完了の unit は `work_units.phase` も新しい版の段階に
                // 書き換える（R4a から既知の食い違い。工程の障壁・統合 WU の依存・GUI の段階の束は行の `phase` を
                // 読む。書き換えないと、元の段階に pending の unit が残ったまま統合 WU が走れず、移した unit は
                // 後の段階を待つ → 何も走れない。本番 01M3QGRC542ZC23996DNCTHZF5 の `stall_detected`）。
                if existing.phase != wu_spec.phase {
                    let label = |p: &Option<String>| p.clone().unwrap_or_else(|| "-".to_string());
                    diff.moved.push(format!(
                        "{}({}→{})",
                        wu_spec.key,
                        label(&existing.phase),
                        label(&wu_spec.phase)
                    ));
                }
                row.phase = wu_spec.phase.clone();
                row.spec = wu_spec;
                row.status = status;
                row.blocked_reason = None;
                row.updated_at = created_at.clone();
                if v3 {
                    row.needs_decisions = needs_decisions;
                }
                // D17: 未完了で持ち越した WU は replan のたびに窓を作り直す（D18「回答の時点から
                // 数え直す」と同じ考え方。新しい版の spec の下で最初から試す）。依存の変わった葉の作り直しと、子を持ち越さない
                // kind task の unit の結び付きの解除も、明示の操作として store に渡す（付記 2026-12-10 1.。[`ReplanOps`]）。
                let unlink_child = row.kind == task_core::WorkUnitKind::Task && !child_alive;
                let unit_ops = ReplanOps {
                    reset_window: true,
                    rebase,
                    unlink_child,
                };
                unit_ops.apply(&mut row);
                ops.insert(row.id.clone(), unit_ops);
                if from != status {
                    extra_events.push(Event::WorkUnitTransitioned {
                        work_unit_id: row.id.clone(),
                        key: row.key.clone(),
                        from,
                        to: status,
                        reason: format!("replan v{new_version}"),
                        run_id: None,
                    });
                }
                updated_work_units.push(row);
            }
            None => {
                diff.added.push(wu_spec.key.clone());
                let is_repair = wu_spec.kind == task_core::WorkUnitKind::Repair;
                let mut row = WorkUnitRow::new(
                    new_id(),
                    task_id.to_string(),
                    new_plan_id.clone(),
                    seq as u32,
                    wu_spec,
                    status,
                    created_at.clone(),
                );
                row.needs_decisions = needs_decisions;
                // ADR-0074 D6.2（Phase F1）: replan（LLM/人）が自ら `kind = repair` の WU を書いたら、
                // class を `"planner"` として残す（`execution_metrics` の `unknown` を無くす）。
                // daemon の決定的な repair（`try_review_repair`）はこの経路を通らない
                // （`store.review_repair_apply` を直接使う）ので二重に記録しない。
                if is_repair {
                    extra_events.push(Event::RepairScheduled {
                        work_unit_id: row.id.clone(),
                        key: row.key.clone(),
                        class: "planner".to_string(),
                        origin: task_core::execution::RepairOrigin::Planner,
                        // 行は計画の版の unit（replay は版から作る）。
                        unit: None,
                    });
                }
                new_work_units.push(row);
            }
        }
    }

    // ADR-0074 D1.4/D1.6（Phase F2b）: v2 の統合 WU。統合済み（done）の工程はそのまま持ち越し、
    // 未統合の工程は新しい版の工程の WU に依存し直して pending に戻す。無くなった工程の統合 WU は
    // superseded、新しい工程には新しい統合 WU を足す。最後に、工程の障壁つきで ready を決め直す。
    if v2 {
        let base_seq = validated.topological_order.len() as u32;
        for (i, integ) in task_core::integration_work_unit_specs(&validated.spec)
            .into_iter()
            .enumerate()
        {
            // ADR-0079 付記「R7-9」D2: 統合済み（done）の段階に、統合 WU の依存に無い unit（この版で足した unit、
            // 前の版で足されて統合されていない unit）が入ったら、その統合 WU を未統合のものと同じく持ち越して
            // `pending` に戻す（段階の統合をやり直す）。以前は done の統合 WU をそのまま持ち越し、足した unit の
            // ブランチは task のブランチに入らないまま計画が完了した（本番 01M3PAX6RVE7AX8Z6118KADME3）。
            let reopened = current
                .iter()
                .find(|u| u.key == integ.key)
                .is_some_and(|e| {
                    e.status == WorkUnitStatus::Done
                        && integ.depends_on.iter().any(|d| !e.depends_on.contains(d))
                });
            match current.iter().find(|u| u.key == integ.key) {
                Some(existing) if existing.status == WorkUnitStatus::Done && !reopened => {}
                Some(existing) => {
                    let mut row = existing.clone();
                    // 統合の repair WU（daemon が足したもの）への依存は持ち越す（付記 2026-12-12）。
                    let deps = crate::tree_plan::carried_integration_deps(
                        &integ.depends_on,
                        &existing.depends_on,
                        &plan_keys,
                        &superseded_repair_keys,
                    );
                    row.plan_id = new_plan_id.clone();
                    row.depends_on = deps.clone();
                    row.spec = integ;
                    row.spec.depends_on = deps;
                    row.status = WorkUnitStatus::Pending;
                    row.blocked_reason = None;
                    row.updated_at = created_at.clone();
                    if existing.status != WorkUnitStatus::Pending {
                        let reason = if reopened {
                            format!(
                                "replan v{new_version}: {}",
                                task_core::STAGE_REOPENED_REASON
                            )
                        } else {
                            format!("replan v{new_version}")
                        };
                        extra_events.push(Event::WorkUnitTransitioned {
                            work_unit_id: row.id.clone(),
                            key: row.key.clone(),
                            from: existing.status,
                            to: WorkUnitStatus::Pending,
                            reason,
                            run_id: None,
                        });
                    }
                    if reopened {
                        diff.reopened_stages
                            .push(row.phase.clone().unwrap_or_default());
                    }
                    updated_work_units.push(row);
                }
                None => {
                    new_work_units.push(WorkUnitRow::new(
                        new_id(),
                        task_id.to_string(),
                        new_plan_id.clone(),
                        base_seq + i as u32,
                        integ,
                        WorkUnitStatus::Pending,
                        created_at.clone(),
                    ));
                }
            }
        }
        let new_phase_keys: BTreeSet<String> = internal
            .phases
            .iter()
            .map(|p| task_core::integrate_key(&p.key))
            .collect();
        for u in &current {
            if u.kind == task_core::WorkUnitKind::Integrate
                && u.status != WorkUnitStatus::Done
                && !new_phase_keys.contains(&u.key)
            {
                let mut row = u.clone();
                row.status = WorkUnitStatus::Superseded;
                row.updated_at = created_at.clone();
                extra_events.push(Event::WorkUnitTransitioned {
                    work_unit_id: row.id.clone(),
                    key: row.key.clone(),
                    from: u.status,
                    to: WorkUnitStatus::Superseded,
                    reason: format!("replan v{new_version}"),
                    run_id: None,
                });
                updated_work_units.push(row);
            }
        }
        // ADR 2026-10-23-stage-order-and-plan-stall D2: 未完の行の `seq` を先に新しい版の並びに書き換えてから
        // ready を決める（以前は書き換える前の並びで決め、統合 WU の古い `seq` で段の順を取り違えた）。
        let order: std::collections::BTreeMap<String, u32> =
            task_core::materialized_order(&validated.spec, &validated.topological_order)
                .into_iter()
                .enumerate()
                .map(|(i, w)| (w.key, i as u32))
                .collect();
        for rows in [&mut updated_work_units, &mut new_work_units] {
            for row in rows.iter_mut() {
                // done の行（人の replan が spec を上書きしたもの）の `seq` は元のまま（R5b-fix1）。
                if row.status != WorkUnitStatus::Done
                    && let Some(seq) = order.get(&row.key)
                {
                    row.seq = *seq;
                }
            }
        }
        // 工程の障壁つきで ready を決め直す（依存が done でも前の工程の統合が済んでいなければ pending）。
        let written = [updated_work_units.as_slice(), new_work_units.as_slice()].concat();
        let mut projected = projected_units(&all_units, &written);
        for u in projected.iter_mut() {
            if u.status == WorkUnitStatus::Ready {
                u.status = WorkUnitStatus::Pending;
            }
        }
        let ready = task_core::newly_ready(&projected);
        for rows in [&mut updated_work_units, &mut new_work_units] {
            for row in rows.iter_mut() {
                if row.status == WorkUnitStatus::Ready || row.status == WorkUnitStatus::Pending {
                    let status = if ready.contains(&row.id) {
                        WorkUnitStatus::Ready
                    } else {
                        WorkUnitStatus::Pending
                    };
                    if status != row.status {
                        row.status = status;
                        // 先に積んだ遷移の event の `to` を合わせる（同じなら落とす）。
                        let from = all_units.iter().find(|u| u.id == row.id).map(|u| u.status);
                        extra_events.retain(|e| {
                            !matches!(e, Event::WorkUnitTransitioned { work_unit_id, .. } if *work_unit_id == row.id)
                        });
                        if let Some(from) = from
                            && from != status
                        {
                            extra_events.push(Event::WorkUnitTransitioned {
                                work_unit_id: row.id.clone(),
                                key: row.key.clone(),
                                from,
                                to: status,
                                reason: format!("replan v{new_version}"),
                                run_id: None,
                            });
                        }
                    }
                }
            }
        }
    }

    // ADR 2026-10-23-stage-order-and-plan-stall D3: 書く未完の行の依存は、採用後の有効な行（前の版で done の繰り越し行を
    // 含む）に解決できなければならない。解決できない依存は待っても満たされないので採用しない。
    let written = [updated_work_units.as_slice(), new_work_units.as_slice()].concat();
    let projected = projected_units(&all_units, &written);
    let dangling = task_core::execution_plan::dependency_without_row_errors(&written, &projected);
    if !dangling.is_empty() {
        return Err(OpsError::Validation(describe_validation_errors(&dangling)));
    }

    let new_plan = ExecutionPlanRow {
        id: new_plan_id.clone(),
        task_id: task_id.to_string(),
        version: new_version,
        origin,
        planner_run_id,
        status: PlanStatus::Active,
        spec: validated.spec.clone(),
        created_at: created_at.clone(),
        superseded_at: None,
    };
    // ADR-0079 付記（2026-12-09）9.・付記（2026-12-10）: 止めの決定の要求は決め直した行で組み、版の event の後に積む。止めの行は
    // 書き込みの transaction の中で口が組む（すべての origin）。
    let holds = crate::tree_plan::replan_holds(
        store,
        &task,
        &new_plan,
        limits.tree.enabled,
        &projected,
        tree_plan,
        now,
    )?;
    // ADR-0074 D2.1（Phase F3 途中確認）: replan のたびに `Task.routing.pause_after` を新しい版の
    // 工程の key の集合へ解決し直す（済んだ工程の分もそのまま新しい集合に含めてよい。D2.2 の
    // `PhaseGate` はまだ来ていない工程の統合の後にしか発火しないため、既に統合済みの工程を挙げても
    // 無害）。
    extra_events.push(pause_points_resolved(&task, &new_plan_id, &validated.spec));
    let reason_with_diff = replan_reason(&reason, &diff);
    let plan_event = Event::ExecutionPlanned {
        plan_id: new_plan_id,
        version: new_version,
        origin,
        supersedes: Some(active.id.clone()),
        reason: Some(reason_with_diff),
        plan: Box::new(validated.spec),
    };
    Ok((
        ReplanWrite {
            task_id,
            old_plan_id: active.id,
            new_plan,
            updated_work_units: replan_updates(updated_work_units, &ops),
            new_work_units,
            extra_events,
            plan_event,
            after_events: holds.events,
            holds: holds.holds,
            carry: crate::tree_plan::IntegrationCarry {
                prev_keys: plan_keys,
                superseded_repair_keys,
            },
        },
        diff,
    ))
}

/// [`ReplanWrite::updated_work_units`]: [`plan_replan`] が書き換える既存の行と、その行に決めた明示の操作（無ければ操作なし）。
fn replan_updates(rows: Vec<WorkUnitRow>, ops: &BTreeMap<String, ReplanOps>) -> Vec<ReplanUpdate> {
    rows.into_iter()
        .map(|row| ReplanUpdate {
            ops: ops.get(&row.id).copied().unwrap_or_default(),
            row,
        })
        .collect()
}

/// 採用後の節点の行: `all_units` のうち `written`（この版で書く行）に無い行と `written`（依存の検査と止めが読む）。
fn projected_units(all_units: &[WorkUnitRow], written: &[WorkUnitRow]) -> Vec<WorkUnitRow> {
    let mut projected: Vec<WorkUnitRow> = all_units
        .iter()
        .filter(|u| !written.iter().any(|w| w.id == u.id))
        .cloned()
        .collect();
    projected.extend(written.iter().cloned());
    projected
}

/// [`plan_replan`] の `ExecutionPlanned.reason`（`reason` の後ろに版の差分の件数と、あるときだけ上書き・段階の移動・
/// 統合のやり直しを決定的な形で足す）。
fn replan_reason(reason: &str, diff: &ReplanDiff) -> String {
    // 試験専用の hook（[`AFTER_REPLAN_READ`]）。[`plan_replan`] は読み（止めの材料を組む `replan_holds` を含む）を終えた後に
    // ここを 1 回だけ呼び、書き込みを組んで返す。
    #[cfg(test)]
    run_hook(&AFTER_REPLAN_READ);
    // ADR-0074 D5.3（Phase F1）: 版の差分の件数を `reason` の後ろに決定的な形で足す（E5 の未実装
    // 「版の差分の件数」の解消）。
    let mut reason_with_diff = format!(
        "{reason} (added={}, changed={}, removed={})",
        diff.added.len(),
        diff.changed.len(),
        diff.removed.len()
    );
    // ADR-0079 R5b-fix1: 上書きした done の WU があるときだけ足す（従来の形を変えない）。
    if !diff.overridden_done.is_empty() {
        reason_with_diff = format!(
            "{} (overridden_done={})",
            reason_with_diff,
            diff.overridden_done.join(",")
        );
    }
    // ADR-0079 R6-4: 段階を移した unit があるときだけ足す（タイムラインで「replan v<n>: phase A→B」が見える）。
    if !diff.moved.is_empty() {
        reason_with_diff = format!("{} (phase: {})", reason_with_diff, diff.moved.join(","));
    }
    // ADR-0079 付記「R7-9」D2: 統合をやり直す段階があるときだけ足す。
    if !diff.reopened_stages.is_empty() {
        reason_with_diff = format!(
            "{} (stage_reopened: {})",
            reason_with_diff,
            diff.reopened_stages.join(",")
        );
    }
    reason_with_diff
}

/// [`plan_replan`] が組み立てた書き込み（`execution_plan_replan` の引数そのもの）。CoS の監査経路
/// （ADR 2026-10-09 D5）は同じ値を `SqliteStore::execution_plan_replan_tx` に渡す（口は `holds.judge`）。
#[derive(Debug, Clone)]
pub struct ReplanWrite {
    pub task_id: TaskId,
    pub old_plan_id: String,
    pub new_plan: ExecutionPlanRow,
    /// 書き換える既存の行（store は書き込みの transaction の中で id で読み直した行に、計画の欄・状態と明示の操作だけを当てる。
    /// ADR-0079 付記 2026-12-10 1.）。
    pub updated_work_units: Vec<ReplanUpdate>,
    pub new_work_units: Vec<WorkUnitRow>,
    pub extra_events: Vec<Event>,
    pub plan_event: Event,
    /// 版の event の後に積む event（ADR-0079 付記 2026-12-09 9. の決定の要求・取り下げ。`tree_plan::replan_holds`）。
    pub after_events: Vec<Event>,
    /// 止めの口の材料（付記 2026-12-10。`execution_plan_replan_tx` の transaction の中で書く行を通す）。
    pub holds: crate::tree_plan::PlanHolds,
    /// 統合 WU の依存の持ち越しの口（付記 2026-12-12。`execution_plan_replan_tx` が transaction の中で読み直した行に当てる）。
    pub carry: crate::tree_plan::IntegrationCarry,
}

/// タスクの `active` な計画と WorkUnit（`GET`/`celerisctl execution plan show` が使う）。
#[derive(Debug, Clone, PartialEq)]
pub struct PlanView {
    pub plan: ExecutionPlanRow,
    pub work_units: Vec<WorkUnitRow>,
}

/// タスクの `active` な計画を読む。無ければ `Ok(None)`（タスク自体が無ければ `OpsError::NotFound`）。
pub fn active_plan(store: &SqliteStore, task_id: TaskId) -> Result<Option<PlanView>, OpsError> {
    if store.get(task_id)?.is_none() {
        return Err(OpsError::NotFound(task_id));
    }
    let Some(plan) = store.execution_plan_active(task_id)? else {
        return Ok(None);
    };
    let work_units = store.work_units_for(task_id)?;
    Ok(Some(PlanView { plan, work_units }))
}

/// 試験専用の hook の型（読みの後・書き込みの前に 1 回だけ呼ぶ。`store/project_retention.rs` の `FAIL_AFTER_ARCHIVE` と同じ形）。
#[cfg(test)]
pub(crate) type TestHook = std::cell::RefCell<Option<Box<dyn FnOnce()>>>;

#[cfg(test)]
thread_local! {
    /// ADR-0079 付記（2026-12-10）3. の表の 16 の競合の再現（`race_tests`）: [`plan_replan`] が節点の unit・決定を読み終えた後・
    /// 書き込みの組み立てを返す前。人・planner・CoS の `put_plan_audited` の replan が通る。呼ぶ場所は `plan_replan` が読みの後に
    /// 1 回だけ呼ぶ [`replan_reason`] の先頭（`plan_replan` は repo health の `size.responsibility-growth` の関数の行の閾値を
    /// 超えていて、行を足すと悪化に数えられるため）。
    pub(crate) static AFTER_REPLAN_READ: TestHook = const { std::cell::RefCell::new(None) };
    /// 同じ表の 16: [`adopt_plan_with_children`]（planner の初回の採用）が止めを組んだ後・`write_tx` の前。
    pub(crate) static BEFORE_ADOPT_WRITE: TestHook = const { std::cell::RefCell::new(None) };
    /// 同じ表の 16: [`prepare_human_plan_adoption`]（人・CoS の初回の採用。/3 の経路）が止めを組んで返す直前。
    pub(crate) static AFTER_HUMAN_ADOPTION_READ: TestHook = const { std::cell::RefCell::new(None) };
}

/// 試験専用の hook を 1 回だけ呼ぶ（置かれていなければ何もしない）。hook の中で store に書いてよい（store の lock を持たずに呼ぶ）。
#[cfg(test)]
pub(crate) fn run_hook(hook: &'static std::thread::LocalKey<TestHook>) {
    if let Some(h) = hook.with(|h| h.borrow_mut().take()) {
        h();
    }
}

pub mod integration_repair;
#[cfg(test)]
mod race_tests;
#[cfg(test)]
mod replan_repair_tests;
#[cfg(test)]
mod replan_stale_tests;
#[cfg(test)]
mod tests;
