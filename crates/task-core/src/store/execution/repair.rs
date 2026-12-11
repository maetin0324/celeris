use rusqlite::params;
use time::OffsetDateTime;

use crate::execution_plan::{ExecutionPlanRow, WorkUnitRow};
use crate::model::{Event, TaskId};
use crate::transition::{Outcome, Trigger};

use super::checkpoint_window::select_work_unit;
use super::judged::{Judge, work_units_apply_judged_tx};
use crate::store::{SqliteStore, StoreError, format_rfc3339};

/// ADR-0079 付記（2026-12-10）1.・付記（2026-12-11）: replan が既存の行に当てる明示の操作。外で読んだ行の欄（`None` など）から
/// 推さず、replan（`task_ops::execution::plan_replan`）が決めた指示として渡す。[`ReplanOps::apply`] は replan が組む行（止めと
/// 依存の検査が読む採用後の行）と、書き込みの transaction の中で読み直した行の両方に同じ形で当てる。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReplanOps {
    /// 窓の作り直し（ADR-0072 D17）: `runs`・`continuations`・`retries` を 0、`last_run_id` を `None`。
    pub reset_window: bool,
    /// 依存の変わった葉の作り直し（ADR 2026-10-20-replan-dep-change-wu-rebase D1/D2）: `branch`・`base_commit`・
    /// `head_commit` を消し、`rebase_pending` を立てる。
    pub rebase: bool,
    /// 子の結び付きの解除（ADR-0079 D9・付記 2026-12-09 6.）: `child_task_id`・`head_commit`・`base_commit` を消す。
    pub unlink_child: bool,
}

impl ReplanOps {
    /// 行 `row` に明示の操作を当てる。
    pub fn apply(self, row: &mut WorkUnitRow) {
        if self.reset_window {
            row.runs = 0;
            row.continuations = 0;
            row.retries = 0;
            row.last_run_id = None;
        }
        if self.rebase {
            row.branch = None;
            row.base_commit = None;
            row.head_commit = None;
            row.rebase_pending = true;
        }
        if self.unlink_child {
            row.child_task_id = None;
            row.head_commit = None;
            row.base_commit = None;
        }
    }
}

/// replan が書き換える既存の行（[`SqliteStore::execution_plan_replan_tx`] の `updated_work_units`）。`row` は外で組んだ行で、
/// 使うのは id と、計画の欄（`plan_id`・`seq`・`kind`・`depends_on`・`phase`・`spec`・`needs_decisions`）・状態（`status`・
/// `blocked_reason`・`updated_at`）だけ。`ops` は明示の操作。他の欄は書き込みの transaction の中で id で読み直した行の値を書く。
#[derive(Debug, Clone)]
pub struct ReplanUpdate {
    pub row: WorkUnitRow,
    pub ops: ReplanOps,
}

impl ReplanUpdate {
    /// `current`（書き込みの transaction の中で id で読み直した行）に、`row` の計画の欄・状態と `ops` を当てた行。
    fn onto(&self, mut current: WorkUnitRow) -> WorkUnitRow {
        let row = &self.row;
        current.plan_id = row.plan_id.clone();
        current.seq = row.seq;
        current.kind = row.kind;
        current.depends_on = row.depends_on.clone();
        current.phase = row.phase.clone();
        current.spec = row.spec.clone();
        current.needs_decisions = row.needs_decisions.clone();
        current.status = row.status;
        current.blocked_reason = row.blocked_reason;
        current.updated_at = row.updated_at.clone();
        self.ops.apply(&mut current);
        current
    }
}

impl SqliteStore {
    /// repair の行の書き込み（review・配送）。ADR-0079 付記（2026-12-10）3. の表の 3・4: 計画の版・task の遷移と repair の行の
    /// 通常の遷移（`extra_events`。repair の WU を `ready` にする遷移か、atomic な task の `ExecutionPlanned`）を書いた後に、
    /// 同じ IMMEDIATE transaction で repair の行（`work_units`）を判定の口 `judge` に通して書く。待ちのある repair の WU は、
    /// 通常の遷移の後ろに止めの遷移（`from` は `ready`）が積まれて `blocked(decision)` で commit される。口が読む events は、
    /// この writer が書いた版・遷移を含む（commit の後に解放が読む状態と同じ）。
    pub(in crate::store) fn repair_apply(
        &self,
        task_id: TaskId,
        trigger: Trigger,
        extra_events: Vec<Event>,
        new_plan: Option<ExecutionPlanRow>,
        work_units: Vec<WorkUnitRow>,
        judge: Judge<'_>,
    ) -> Result<Outcome, StoreError> {
        self.write_tx(|tx| {
            if let Some(plan) = &new_plan {
                super::plans::insert_execution_plan_tx(tx, plan)?;
            }
            let outcome = Self::apply_transition_tx(tx, task_id, trigger, extra_events)?;
            work_units_apply_judged_tx(tx, task_id, work_units, Vec::new(), Vec::new(), judge)?;
            Ok(outcome)
        })
    }

    /// ADR-0072 D16（Phase E4）: reviewer repair の採用。`Trigger::ReviewRepair`
    /// （`Reviewing → Ready`、attempts 据え置き）と、`new_plan`（`Some` のときだけ挿入。atomic な
    /// Task で暗黙の WorkUnit を初めて実体化するときの `execution_plans` 行、D5）・`work_units`
    /// （repair WU。atomic なら `main`（done）も含む）・`extra_events`（`WorkerFinished{role:
    /// reviewer}` / `ReviewVerdict` / repair WU の `WorkUnitTransitioned` 等）を同じトランザクションで
    /// 書く。呼び出し側（`dispatcher.rs`）が D16 の上限（`max_repairs`/`max_repairs_per_class`）を
    /// 検査済みであることが前提（ここでは検査しない）。repair WU の待ちは `judge`（`task_ops::decision::hold::judge_hold`）で
    /// 同じ transaction の中で止める（`repair_apply`）。
    pub fn review_repair_apply(
        &self,
        task_id: TaskId,
        extra_events: Vec<Event>,
        new_plan: Option<ExecutionPlanRow>,
        work_units: Vec<WorkUnitRow>,
        judge: Judge<'_>,
    ) -> Result<Outcome, StoreError> {
        let trigger = Trigger::ReviewRepair;
        self.repair_apply(task_id, trigger, extra_events, new_plan, work_units, judge)
    }

    /// 配送の局所修復。Reopen と repair WU（待ちは `judge` で止める。`repair_apply`）を同一トランザクションで保存する。
    pub fn delivery_repair_apply(
        &self,
        task_id: TaskId,
        extra_events: Vec<Event>,
        new_plan: Option<ExecutionPlanRow>,
        work_units: Vec<WorkUnitRow>,
        judge: Judge<'_>,
    ) -> Result<Outcome, StoreError> {
        let trigger = Trigger::Reopen;
        self.repair_apply(task_id, trigger, extra_events, new_plan, work_units, judge)
    }

    /// ADR-0072 D17（Phase E4）: replan の採用。旧 `active` な計画を `superseded` にし、新しい版
    /// （`new_plan.version = old.version + 1`）を挿入する。`updated_work_units` は既存行の書き換え
    /// （spec が変わった未完了 WU、または `superseded` にする削除された WU）、`new_work_units` は
    /// 新しい key の追加。`extra_events`（削除された WU の `WorkUnitTransitioned` 等）→
    /// `plan_event`（`Event::ExecutionPlanned{supersedes: Some(old_plan_id), ..}`）→ `after_events`（ADR-0079
    /// 付記 2026-12-09 9.: 版の後に積む止めの遷移・gate の決定の要求など。`work_units` の行は呼び出し側がこれらを
    /// 当てた後の値で渡す。`execution_plan_adopt_tree` の `after_events` と同じ形）の順で同じトランザクションに
    /// 追記する。旧版が `active` でなければ `StoreError::InUse`
    /// （並行 replan の検出）。
    /// ADR-0079 付記（2026-12-10）3. の表の 16: 行（`updated_work_units`・`new_work_units`）は、その順の event の列と一緒に、
    /// 同じ IMMEDIATE transaction で読んだ節点の決定の行・events を材料に判定の口 `judge`（`task_ops::tree_plan::PlanHolds::judge`）に
    /// 通して書く（止めの遷移は列の最後、replan の遷移の `from` は書く時点の状態）。
    /// 付記（2026-12-10）1.・付記（2026-12-11）: 書き換える既存の行（[`ReplanUpdate`]）は、同じ transaction で id で読み直した行に
    /// 計画の欄・状態と明示の操作（[`ReplanOps`]）だけを当てて組む（外で読んだ行の他の欄で、読みと書きの間に別の writer が
    /// 書いた子の結び付き・lease・commit などを書き戻さない）。状態の競合は口の `from` の付け替えで通す（状態の CAS はしない）。
    #[allow(clippy::too_many_arguments)]
    pub fn execution_plan_replan(
        &self,
        task_id: TaskId,
        old_plan_id: String,
        new_plan: ExecutionPlanRow,
        updated_work_units: Vec<ReplanUpdate>,
        new_work_units: Vec<WorkUnitRow>,
        extra_events: Vec<Event>,
        plan_event: Event,
        after_events: Vec<Event>,
        judge: Judge<'_>,
    ) -> Result<(), StoreError> {
        self.write_tx(|tx| {
            Self::execution_plan_replan_tx(
                tx,
                task_id,
                old_plan_id,
                new_plan,
                updated_work_units,
                new_work_units,
                extra_events,
                plan_event,
                after_events,
                judge,
            )
        })
    }

    /// `execution_plan_replan` の本体（呼び出し側の transaction の中で書く。ADR 2026-10-09 D5 の CoS 監査経路）。
    #[allow(clippy::too_many_arguments)]
    pub fn execution_plan_replan_tx(
        tx: &rusqlite::Connection,
        task_id: TaskId,
        old_plan_id: String,
        new_plan: ExecutionPlanRow,
        updated_work_units: Vec<ReplanUpdate>,
        new_work_units: Vec<WorkUnitRow>,
        extra_events: Vec<Event>,
        plan_event: Event,
        after_events: Vec<Event>,
        judge: Judge<'_>,
    ) -> Result<(), StoreError> {
        let superseded_at = format_rfc3339(OffsetDateTime::now_utc())?;
        let n = tx.execute(
            "UPDATE execution_plans SET status = 'superseded', superseded_at = ?1 \
             WHERE id = ?2 AND task_id = ?3 AND status = 'active'",
            params![superseded_at, old_plan_id, task_id.to_string()],
        )?;
        if n == 0 {
            return Err(StoreError::InUse {
                kind: "execution_plan",
                id: old_plan_id,
                detail: "no active execution plan to replan (changed concurrently?)".to_string(),
            });
        }
        super::plans::insert_execution_plan_tx(tx, &new_plan)?;
        let mut updated = Vec::with_capacity(updated_work_units.len());
        for update in &updated_work_units {
            let Some(current) = select_work_unit(tx, &update.row.id, task_id)? else {
                return Err(StoreError::InUse {
                    kind: "work_unit",
                    id: update.row.id.clone(),
                    detail: "the replanned work unit is gone (changed concurrently?)".to_string(),
                });
            };
            updated.push(update.onto(current));
        }
        let events = [extra_events, vec![plan_event], after_events].concat();
        work_units_apply_judged_tx(tx, task_id, new_work_units, updated, events, judge)
    }
}
