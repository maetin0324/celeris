//! ADR-0079 D3 / D4 (3) / D7（Phase R2a〜R3a、R5b-prep で dispatcher から切り出し）: /3 の計画を採用するときの
//! unit の gate（上げる・下げる）と、採用の直後の止め（`UnitGateOverridden`・`leaf_too_large` / `limit` の決定の
//! 要求・計画の決定の要求・答えの無い決定を待つ leaf の `blocked(decision)`）。止めの行は、store の writer が書き込みの
//! transaction の中で口（[`PlanHolds::judge`]）に通して組む（ADR-0079 付記 2026-12-10）。
//!
//! planner の計画（dispatcher）と人の計画（`PUT /tasks/{id}/execution-plan`、`celerisctl execution plan set`）が
//! **同じ関数**を通る（R5b-prep）。判断は `task_core::tree` の純粋関数、ここは store の読み取りと書く行・event の
//! 組み立てだけ（LLM なし）。

use std::collections::BTreeSet;

use task_core::execution_plan::{PlanContext, PlanValidationError, ValidatedPlan, validate_with};
use task_core::store::JudgeContext;
use task_core::{
    DecisionOrigin, DecisionRaisedBy, Event, ExecutionLimits, ExecutionPlanRow, PlanOrigin,
    SqliteStore, Task, WorkUnitKind, WorkUnitRow, WorkUnitSpec, WorkUnitStatus,
};
use time::OffsetDateTime;

use crate::error::OpsError;

/// ADR-0079 D3（Phase R2a）: 計画の上限（段階の数・段階あたりの unit・子 task・`max_depth`）だけの違反か。
pub fn is_tree_plan_limit_error(e: &PlanValidationError) -> bool {
    use PlanValidationError as E;
    matches!(
        e,
        // Accounting accompanies errors but must not turn a soft tree limit into a hard rejection.
        E::PlanLimitAccounting { .. }
            | E::TooManyStages { .. }
            | E::TooManyUnitsInStage { .. }
            | E::TooManyChildTasks { .. }
            | E::ChildTaskTooDeep { .. }
    )
}

/// ADR-0079 D3（Phase R2a）: 計画の上限（[`is_tree_plan_limit_error`] の 4 つ）だけを外した上限。採用に
/// 使い、超えた分は `task_core::tree::plan_limit_holds` が元の上限で選んで止める。
pub fn relaxed_tree_plan_limits(limits: ExecutionLimits) -> ExecutionLimits {
    let mut relaxed = limits;
    relaxed.tree.max_stages = usize::MAX;
    relaxed.tree.max_units_per_stage = usize::MAX;
    relaxed.tree.max_child_tasks_per_plan = usize::MAX;
    relaxed.tree.max_depth = u32::MAX;
    relaxed
}

/// ADR-0079 D4 (3) / D3（Phase R2a）: 採用する /3 の計画の unit の gate の結果と、採用の直後に止める
/// unit の束（[`plan_hold_writes`] が行と event にする）。
#[derive(Debug, Clone)]
pub struct TreePlanOutcome {
    pub report: task_core::UnitGateReport,
    pub holds: Vec<task_core::LimitHold>,
}

/// ADR-0079 D4 (3) / D3（Phase R2a）: 採用する /3 の計画に unit の gate をかけ（上げる・下げるを spec に
/// 当てる）、採用の直後に止める unit（子 task にできない compound な leaf、上限を超える unit）を決める。
/// /3 でない・木が無効なら何もしない（`None`）。上げる・下げるで計画の上限を超えうるので、spec を変えた
/// ときは `adopt_limits` を計画の上限を外したものにする（超えた分は `holds` が止める）。変えた spec が
/// 他の理由で検証に落ちれば（通常起きない）、元の spec のまま採用し、上げる・下げるは当てない（警告）。
/// `limits` は daemon の実効の上限（`[execution.tree]` を含む）、`origin` は再検証の `PlanContext`。
pub fn unit_gate_plan(
    store: &SqliteStore,
    task: &Task,
    validated: ValidatedPlan,
    done_work_units: &[(String, WorkUnitSpec)],
    limits: ExecutionLimits,
    adopt_limits: &mut ExecutionLimits,
    origin: PlanOrigin,
) -> (ValidatedPlan, Option<TreePlanOutcome>) {
    let tree = limits.tree;
    if validated.spec.schema != task_core::EXECUTION_PLAN_SCHEMA_V3 || !tree.enabled {
        return (validated, None);
    }
    let names = crate::tree::parent_repo_names(store, task).unwrap_or_default();
    let depth = task_core::tree::depth_of(task);
    let ctx = task_core::UnitGateContext {
        parent: task,
        parent_depth: depth,
        parent_repo_names: &names,
        limits: &tree,
        work_unit_max_turns: limits.work_unit_max_turns,
        work_unit_max_wall_secs: limits.work_unit_max_wall_secs,
    };
    // replan で持ち越す done の unit は gate をかけ直さない（spec を変えない。D17 の不変条件）。
    let done_keys: BTreeSet<String> = done_work_units.iter().map(|(k, _)| k.clone()).collect();
    let mut report = task_core::tree::apply_unit_gates(&ctx, &validated.spec, &done_keys);
    let changed = report.gates.iter().any(|g| {
        matches!(
            g.action,
            Some(task_core::UnitGateAction::Promoted | task_core::UnitGateAction::Demoted)
        )
    });
    let validated = if changed {
        let relaxed = relaxed_tree_plan_limits(*adopt_limits);
        match validate_with(
            &report.spec,
            relaxed,
            done_work_units,
            PlanContext { origin, depth },
        ) {
            Ok(v) => {
                *adopt_limits = relaxed;
                v
            }
            Err(_) => {
                // 上げる・下げるを当てた spec が上限以外の理由で検証に落ちた（通常起きない）: 宣言どおりに採用する。
                for g in &mut report.gates {
                    if matches!(
                        g.action,
                        Some(
                            task_core::UnitGateAction::Promoted
                                | task_core::UnitGateAction::Demoted
                        )
                    ) {
                        g.action = None;
                    }
                }
                report.spec = validated.spec.clone();
                validated
            }
        }
    } else {
        validated
    };
    let tree_leaves = // 葉の数だけを読む（費用は使わない）ので換算単価は要らない。
    crate::tree::tree_counters(
        store,
        task_core::tree::root_id_of(task),
        &task_core::pricing::BudgetRates::default(),
    )
        .map(|c| c.leaves)
        .unwrap_or(0);
    let existing_keys: BTreeSet<String> = store
        .work_units_for(task.id)
        .map(|rows| rows.into_iter().map(|r| r.key).collect())
        .unwrap_or_default();
    let extra_held: BTreeSet<String> = report.leaf_too_large.iter().cloned().collect();
    let holds = task_core::tree::plan_limit_holds(
        &validated.spec,
        &tree,
        depth,
        tree_leaves,
        &existing_keys,
        &extra_held,
        &done_keys,
    );
    (validated, Some(TreePlanOutcome { report, holds }))
}

/// [`plan_hold_writes`] の結果: 計画を持つ task に版の event の後に積む event（gate の不一致・決定の要求・取り下げ）と、
/// 書き込みの transaction の中で止めを組む口の材料（[`PlanHolds`]）。止めの行は組まない（ADR-0079 付記 2026-12-10 1.）。
#[derive(Debug, Clone, Default)]
pub struct PlanHoldWrites {
    pub events: Vec<Event>,
    /// 新しく出した計画の決定（`DecisionRequested`）の数。
    pub raised: usize,
    pub holds: PlanHolds,
}

/// ADR-0079 付記（2026-12-10）1.・2.: 採用・replan の止めの口（`task_core::store::Judge`）の中身。store の writer
/// （`execution_plan_adopt_tree_tx`・`execution_plan_replan_tx`）が書き込みの IMMEDIATE transaction の中で書く行を 1 行ずつ
/// [`PlanHolds::judge`] に通す。外の読みで決めるのは、gate（`leaf_too_large`・`limit`）で止める key（決定の行を読まない。
/// 同じ版が決定の要求を出す）だけ。決定の待ちは transaction の中で読んだ節点の決定の行で判定する。
#[derive(Debug, Clone, Default)]
pub struct PlanHolds {
    /// /3 の計画で木が有効なときだけ止める（`false` は遷移の `from` の付け替えだけ）。
    pub enabled: bool,
    /// gate が止める unit の key（`leaf_too_large`・`limit`。その決定の要求は版の後の event にある）。
    pub gate_held: BTreeSet<String>,
    /// 止めの行の `updated_at`。
    pub now: String,
}

impl PlanHolds {
    /// 口の中身: writer が書く行 `row` と、writer がこの transaction で積む event の列 `events`（版の event とその前後を
    /// 含む）を受け、書く行と event を返す。
    /// - replan の遷移（理由 `replan v<n>`）の `from` を、transaction の中で読んだ節点の events の最後の遷移の行き先（書く時点の
    ///   unit の状態）に付け替える（読みの後に別の writer が書いた状態を古い行で上書きしない。付記 2026-12-09 5. の解放は
    ///   止めの遷移の `from` で戻り先を決める）。行き先と同じになれば遷移を落とし、遷移が無く状態が違えば版の event の前に足す。
    /// - `pending`・`ready` の行が gate の key か決定の待ち（`hold::held_at_plan_adoption`。この版の取り下げを当てた節点の
    ///   決定の行。この採用が次の計画なので `replan` と答えた行は止めない）に当たれば、`blocked(decision)` にして止めの遷移
    ///   （`hold::hold_row`）を最後に積む。止める行の「replan v<n>」の遷移は行き先を `pending` にする（`ready` を記録しない）。
    ///   kind task・integrate の unit は決定の待ちでは止めない（子の作成が同じ規則を見る）。
    pub fn judge(
        &self,
        ctx: &JudgeContext,
        row: WorkUnitRow,
        mut events: Vec<Event>,
    ) -> (WorkUnitRow, Vec<Event>) {
        rebase_replan_transition(ctx, &row, &mut events);
        if !self.enabled
            || !matches!(row.status, WorkUnitStatus::Pending | WorkUnitStatus::Ready)
            || !(self.gate_held.contains(&row.key) || held_by_plan_decisions(ctx, &row, &events))
        {
            return (row, events);
        }
        let mut from = row.status;
        events.retain_mut(|e| match e {
            Event::WorkUnitTransitioned {
                work_unit_id,
                from: f,
                to,
                reason,
                ..
            } if *work_unit_id == row.id
                && *to == WorkUnitStatus::Ready
                && reason.starts_with(REPLAN_REASON) =>
            {
                *to = WorkUnitStatus::Pending;
                from = WorkUnitStatus::Pending;
                *f != WorkUnitStatus::Pending
            }
            _ => true,
        });
        let mut before = row;
        before.status = from;
        let (held, hold) = crate::decision::hold::hold_row(&before, &self.now);
        events.push(hold);
        (held, events)
    }
}

/// ADR-0079 付記（2026-12-12）: 統合 WU の依存のうち、daemon が足した分（計画の key に無いもの。統合の repair WU）を新しい版の依存へ
/// 持ち越した依存の列を返す。`planned` は新しい版の統合 WU の依存、`existing` は前の版の行の依存（replan は書き込みの transaction の中で
/// 読み直した行、replay は replay した行）、`prev_keys` は前の版の計画の key（これに入る依存は計画の依存なので持ち越さない）、
/// `superseded_repair_keys` はこの版で superseded にした repair WU の key（ADR-0134 D1。待っても done にならないので外す）。
/// replan の外の組み立て・口（[`IntegrationCarry`]）・replay の `apply_replan_step` が同じ関数を呼ぶ。
pub(crate) fn carried_integration_deps(
    planned: &[String],
    existing: &[String],
    prev_keys: &BTreeSet<String>,
    superseded_repair_keys: &BTreeSet<String>,
) -> Vec<String> {
    let mut deps = planned.to_vec();
    for d in existing {
        if !deps.contains(d) && !prev_keys.contains(d) && !superseded_repair_keys.contains(d) {
            deps.push(d.clone());
        }
    }
    deps
}

/// ADR-0079 付記（2026-12-12）: replan の持ち越しの口（`task_core::store::Carry` の中身）。`execution_plan_replan_tx` が transaction の中で
/// 読み直した行と `ReplanUpdate::onto` の結果を [`IntegrationCarry::carry`] に通し、読みの後に daemon が足した統合の repair の依存を
/// 残す。store は計画の key を知らない（key の集合はここが持つ）。
#[derive(Debug, Clone, Default)]
pub struct IntegrationCarry {
    /// 前の版の計画の key（[`carried_integration_deps`] の `prev_keys`）。
    pub prev_keys: BTreeSet<String>,
    /// この版で superseded にする repair WU の key（外の読みで決めたもの）。
    pub superseded_repair_keys: BTreeSet<String>,
}

impl IntegrationCarry {
    /// 書く行 `row`（`current` に `onto` を当てた行）が統合 WU なら、`current` の依存のうち持ち越す分を `row` の依存と spec の依存に足す。
    pub fn carry(&self, current: &WorkUnitRow, mut row: WorkUnitRow) -> WorkUnitRow {
        if row.kind != WorkUnitKind::Integrate || row.status == WorkUnitStatus::Superseded {
            return row;
        }
        let deps = carried_integration_deps(
            &row.depends_on,
            &current.depends_on,
            &self.prev_keys,
            &self.superseded_repair_keys,
        );
        row.depends_on = deps.clone();
        row.spec.depends_on = deps;
        row
    }
}

/// replan の遷移の理由の接頭辞（`execution::plan_replan` が `replan v<n>` と書く）。
const REPLAN_REASON: &str = "replan v";

/// 決定の待ちで止める leaf か（[`PlanHolds::judge`]）。節点の決定の行は transaction の中で読んだもので、writer が同じ書き込みで
/// 積む取り下げ（`DecisionWithdrawn`）を当てる。
fn held_by_plan_decisions(ctx: &JudgeContext, row: &WorkUnitRow, events: &[Event]) -> bool {
    if matches!(row.kind, WorkUnitKind::Task | WorkUnitKind::Integrate) {
        return false;
    }
    let withdrawn: BTreeSet<&str> = events
        .iter()
        .filter_map(|e| match e {
            Event::DecisionWithdrawn { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect();
    let rows: Vec<task_core::DecisionRow> = ctx
        .decisions
        .iter()
        .cloned()
        .map(|mut d| {
            if withdrawn.contains(d.id.as_str()) {
                d.status = task_core::DecisionStatus::Withdrawn;
            }
            d
        })
        .collect();
    crate::decision::hold::held_at_plan_adoption(row, &rows)
}

/// [`PlanHolds::judge`] の `from` の付け替え: `row` の書く時点の状態（`ctx.events` の最後の遷移の行き先。遷移が無い行は
/// 採用の時の状態のままなので付け替えない）に、replan の遷移の `from` を合わせる。
fn rebase_replan_transition(ctx: &JudgeContext, row: &WorkUnitRow, events: &mut Vec<Event>) {
    let Some(current) = ctx.events.iter().rev().find_map(|(_, e)| match e {
        Event::WorkUnitTransitioned {
            work_unit_id, to, ..
        } if *work_unit_id == row.id => Some(*to),
        _ => None,
    }) else {
        return;
    };
    let mut found = false;
    events.retain_mut(|e| match e {
        Event::WorkUnitTransitioned {
            work_unit_id,
            from,
            to,
            reason,
            ..
        } if *work_unit_id == row.id && reason.starts_with(REPLAN_REASON) => {
            found = true;
            *from = current;
            *from != *to
        }
        _ => true,
    });
    if found || current == row.status {
        return;
    }
    let Some((pos, version)) = events.iter().enumerate().find_map(|(i, e)| match e {
        Event::ExecutionPlanned {
            version,
            supersedes: Some(_),
            ..
        } => Some((i, *version)),
        _ => None,
    }) else {
        return;
    };
    events.insert(
        pos,
        Event::WorkUnitTransitioned {
            work_unit_id: row.id.clone(),
            key: row.key.clone(),
            from: current,
            to: row.status,
            reason: format!("{REPLAN_REASON}{version}"),
            run_id: None,
        },
    );
}

/// ADR-0079 D4 (3) / D3 / D7（Phase R2a / R3a）・付記（2026-12-10）: 採用した /3 の計画について、unit の gate の不一致
/// （`UnitGateOverridden`）と、決定の要求（`leaf_too_large` / `limit`。D7 の形、path 付き）と、計画の決定
/// （[`plan_decision_writes`]）を組み立て、gate が止める unit の key を [`PlanHolds`] に入れる。止めるのは `units` のうち
/// `pending` / `ready` の行だけ（同じ段階の他の unit・兄弟は止めない）。止めの行と遷移は書き込みの transaction の中で
/// [`PlanHolds::judge`] が組む（決定の待ちのある leaf を含む）。
///
/// `units` は採用する計画の行で、どの経路（初回の planner の採用〈`execution::adopt_plan_with_children`〉・人の初回の採用・
/// replan〈[`replan_holds`]〉）も書き込みの前に組み立てた行を渡す（gate の止めの候補選びにだけ使う）。呼び出し側は `events` を
/// 版の event の後に同じ transaction で積み、`holds` を store の writer の口に渡す。`run_id` は計画を書いた planner run
/// （人の計画は `None`）、`decision_origin` は計画の決定の出どころ（`Planner` / `Human`）。
#[allow(clippy::too_many_arguments)]
pub fn plan_hold_writes(
    store: &SqliteStore,
    task: &Task,
    plan: &ExecutionPlanRow,
    units: &[WorkUnitRow],
    run_id: Option<&str>,
    decision_origin: DecisionOrigin,
    outcome: TreePlanOutcome,
    now: OffsetDateTime,
) -> Result<PlanHoldWrites, OpsError> {
    let TreePlanOutcome { report, holds } = outcome;
    let path = crate::tree::decision_path(store, task)?;
    let raised_by = DecisionRaisedBy {
        task_id: task.id,
        run_id: run_id.map(str::to_string),
        origin: DecisionOrigin::Daemon,
    };
    let mut events: Vec<Event> = Vec::new();
    let mut gate_held: BTreeSet<String> = BTreeSet::new();
    for g in report.overridden() {
        let Some(action) = g.action else { continue };
        events.push(Event::UnitGateOverridden {
            plan_id: plan.id.clone(),
            unit_key: g.unit_key.clone(),
            declared: g.declared,
            gate: g.decision.mode,
            action,
            depth: g.depth,
            threshold: g.threshold,
            score: g.decision.score,
            reason: g.reason.clone(),
        });
    }
    // 止められる行（`pending` / `ready`）だけを選ぶ。
    let holdable = |key: &str| -> Option<WorkUnitRow> {
        units
            .iter()
            .find(|u| {
                u.key == key && matches!(u.status, WorkUnitStatus::Pending | WorkUnitStatus::Ready)
            })
            .cloned()
    };
    for key in &report.leaf_too_large {
        let (Some(g), Some(row)) = (
            report.gates.iter().find(|g| &g.unit_key == key),
            holdable(key),
        ) else {
            continue;
        };
        let request = task_core::tree::leaf_too_large_decision(
            g,
            &row.spec.title,
            path.clone(),
            raised_by.clone(),
        );
        events.push(Event::DecisionRequested {
            decision: Box::new(request),
        });
        gate_held.insert(row.key);
    }
    for h in holds {
        let held: Vec<WorkUnitRow> = h.units.iter().filter_map(|k| holdable(k)).collect();
        if held.is_empty() {
            continue;
        }
        let request = task_core::tree::limit_decision(
            h.limit,
            h.scope.as_deref(),
            h.count,
            h.max,
            held.iter().map(|r| r.key.clone()).collect(),
            path.clone(),
            raised_by.clone(),
        );
        events.push(Event::DecisionRequested {
            decision: Box::new(request),
        });
        gate_held.extend(held.into_iter().map(|r| r.key));
    }
    let (decided, raised) = plan_decision_writes(
        store,
        task,
        &plan.spec,
        plan.version,
        run_id,
        decision_origin,
    )?;
    events.extend(decided);
    Ok(PlanHoldWrites {
        events,
        raised,
        holds: PlanHolds {
            enabled: true,
            gate_held,
            now: crate::decision::rfc3339(now),
        },
    })
}

/// ADR-0079 D7・付記（2026-12-08）3.: 計画の採用の決定の部分。計画の決定（計画の `decisions` と unit の `decisions`。
/// 同じ key の行がこの節点に既にあれば出さない = replan で持ち越した決定は開き直さない）を出し、replan で計画から
/// 消えた planner / human の未回答の決定を取り下げる。決定の待ちがある unit の止めは、書き込みの transaction の中で
/// [`PlanHolds::judge`] が同じ規則（`decision::hold::held_at_plan_adoption`）で組む。返すのは event と新しく出した決定の数。
pub(crate) fn plan_decision_writes(
    store: &SqliteStore,
    task: &Task,
    spec: &task_core::ExecutionPlanSpec,
    plan_version: u32,
    run_id: Option<&str>,
    decision_origin: DecisionOrigin,
) -> Result<(Vec<Event>, usize), OpsError> {
    let path = crate::tree::decision_path(store, task)?;
    let mut events: Vec<Event> = Vec::new();
    let root_id = task_core::tree::root_id_of(task);
    let mut mine: Vec<task_core::DecisionRow> = store
        .decisions_list(Some(root_id))?
        .into_iter()
        .filter(|r| r.task_id == task.id)
        .collect();
    let plan_decisions = task_core::normalized_decisions(spec);
    let plan_keys: BTreeSet<&str> = plan_decisions.iter().map(|d| d.key.as_str()).collect();
    for r in mine.iter_mut().filter(|r| {
        r.status == task_core::DecisionStatus::Open
            && r.kind == task_core::DecisionKind::Choice
            && matches!(
                r.request.raised_by.origin,
                DecisionOrigin::Planner | DecisionOrigin::Human
            )
            && !plan_keys.contains(r.key.as_str())
    }) {
        events.push(Event::DecisionWithdrawn {
            id: r.id.clone(),
            reason: format!("replan v{plan_version}: the plan no longer asks this decision"),
        });
        r.status = task_core::DecisionStatus::Withdrawn;
    }
    let existing: BTreeSet<&str> = mine
        .iter()
        .filter(|r| r.status != task_core::DecisionStatus::Withdrawn)
        .map(|r| r.key.as_str())
        .collect();
    let mut raised = 0usize;
    for d in &plan_decisions {
        if existing.contains(d.key.as_str()) {
            continue;
        }
        let request = task_core::decision::request_from_spec(
            d,
            path.clone(),
            DecisionRaisedBy {
                task_id: task.id,
                run_id: run_id.map(str::to_string),
                origin: decision_origin,
            },
        );
        events.push(Event::DecisionRequested {
            decision: Box::new(request),
        });
        raised += 1;
    }
    Ok((events, raised))
}

/// 計画の決定の出どころ（人の計画は `Human`、他は `Planner`）。初回の採用と replan の止めが使う。
fn decision_origin_of(plan: &ExecutionPlanRow) -> DecisionOrigin {
    match plan.origin {
        PlanOrigin::Human => DecisionOrigin::Human,
        _ => DecisionOrigin::Planner,
    }
}

/// ADR-0079 付記（2026-12-09）9.・付記（2026-12-10）: 初回の採用（planner の `execution::adopt_plan_with_children`・人の
/// `execution::prepare_human_plan_adoption`）の止めの材料。書き込みの前に組み立てた行 `rows` に [`plan_hold_writes`] を当て、
/// 版の event の後に同じ transaction で積む event と、store の writer に渡す口の材料（[`PlanHolds`]）を返す。run と計画の決定の
/// 出どころは採用する版（`plan.planner_run_id`・`plan.origin`）から決める（[`replan_holds`] と同じ）。
pub(crate) fn adoption_holds(
    store: &SqliteStore,
    task: &Task,
    plan: &ExecutionPlanRow,
    rows: &[WorkUnitRow],
    outcome: TreePlanOutcome,
    now: OffsetDateTime,
) -> Result<PlanHoldWrites, OpsError> {
    plan_hold_writes(
        store,
        task,
        plan,
        rows,
        plan.planner_run_id.as_deref(),
        decision_origin_of(plan),
        outcome,
        now,
    )
}

/// ADR-0079 付記（2026-12-09）9.・付記（2026-12-10）: replan（`execution::plan_replan`。planner・人の `PUT`・CoS の `PUT`・
/// celerisctl のすべての経路）の止めの材料。ready / pending を決め直した後の節点の行 `units` を [`plan_hold_writes`] に渡し
/// （`leaf_too_large` → `limit` → 決定 の順。`outcome` の無い人・CoS・celerisctl の replan は前の 2 つを空で通す）、版の event の
/// 後に積む event（gate と計画の決定の要求・計画から消えた planner / human の決定の取り下げ）と口の材料を返す。止めの行と
/// 「replan vN」の遷移の行き先の付け替えは、`execution_plan_replan_tx` の transaction の中で [`PlanHolds::judge`] が行う。
/// /3 でない・木が無効なら止めない（口は遷移の `from` の付け替えだけ）。
pub(crate) fn replan_holds(
    store: &SqliteStore,
    task: &Task,
    plan: &ExecutionPlanRow,
    tree_enabled: bool,
    units: &[WorkUnitRow],
    outcome: Option<TreePlanOutcome>,
    now: OffsetDateTime,
) -> Result<PlanHoldWrites, OpsError> {
    if plan.spec.schema != task_core::EXECUTION_PLAN_SCHEMA_V3 || !tree_enabled {
        return Ok(PlanHoldWrites::default());
    }
    let outcome = outcome.unwrap_or_else(|| TreePlanOutcome {
        report: task_core::UnitGateReport {
            spec: plan.spec.clone(),
            gates: Vec::new(),
            leaf_too_large: Vec::new(),
        },
        holds: Vec::new(),
    });
    adoption_holds(store, task, plan, units, outcome, now)
}
