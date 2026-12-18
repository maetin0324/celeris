use rusqlite::{Connection, params};

use crate::execution_plan::{ExecutionPlanRow, WorkUnitKind, WorkUnitRow, WorkUnitStatus};
use crate::model::{Event, Task, TaskId};

use super::checkpoint_window::select_work_unit;
use super::judged::{Judge, work_units_apply_judged_tx, work_units_judge_node_tx};
use crate::store::{SqliteStore, StoreError, TreeAdoption};

impl SqliteStore {
    /// ADR-0079 D15（Phase R5b-prep）: 採用する task が今も `expect_status` で、木に属していない（`tree` が無い）か。
    pub(in crate::store) fn tree_adoption_ok_tx(
        tx: &Connection,
        a: &TreeAdoption,
    ) -> Result<bool, StoreError> {
        Ok(Self::get_locked(tx, a.task.id)?
            .is_some_and(|current| current.status == a.expect_status && current.tree.is_none()))
    }

    /// ADR-0079 D15: 採用する task の `json` と絞り込みの列（`root_id`・`parent_id`）を書き、その task に event を積む。
    /// 状態・attempts・lease は読み直した値のまま（状態機械は通らない）。
    pub(in crate::store) fn apply_tree_adoption_tx(
        tx: &Connection,
        a: &TreeAdoption,
    ) -> Result<(), StoreError> {
        let current = Self::get_locked(tx, a.task.id)?
            .ok_or_else(|| StoreError::Invalid(format!("task not found: {}", a.task.id)))?;
        let merged = Task {
            harness_id: None,
            status: current.status,
            attempts: current.attempts,
            lease: current.lease.clone(),
            ..a.task.clone()
        };
        Self::update_task_tx(tx, &merged)?;
        Self::append_event_tx(tx, a.task.id, &a.event)?;
        Ok(())
    }

    /// ADR-0079 D3（Phase R2a）: 木の節点（`root_id` の task 自身と、`tasks.root_id = root_id` の子孫）。
    /// `created_at` 昇順（同順位は rowid）。木の上限の数え上げ（`task_ops::tree::tree_counters`）に使う。
    /// root 自身は `tree` を持たない（`root_id` 列は NULL。R1b 付記 6.）ので id で拾う。
    pub fn tree_tasks(&self, root_id: TaskId) -> Result<Vec<Task>, StoreError> {
        self.with_read_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT json FROM tasks WHERE id = ?1 OR root_id = ?1 ORDER BY created_at ASC, rowid ASC",
            )?;
            let rows = stmt.query_map(params![root_id.to_string()], |row| {
                row.get::<_, String>(0)
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(Self::row_to_task(row?)?);
            }
            Ok(out)
        })
    }

    /// ADR-0079 §7 R1b: 終わっていない kind task の unit（`pending` / `ready` / `running` /
    /// `needs_continuation` / `blocked`）を持つ task の id（重複なし、昇順）。dispatcher の tick が
    /// 子 task の生成と状態の写しの照合に使う（木が無ければ空で、何もしない）。
    pub fn tasks_with_open_task_units(&self) -> Result<Vec<TaskId>, StoreError> {
        self.with_read_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT DISTINCT task_id FROM work_units WHERE kind = 'task' AND status IN \
                 ('pending', 'ready', 'running', 'needs_continuation', 'blocked') ORDER BY task_id",
            )?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            let ids: Vec<String> = rows.collect::<Result<_, _>>()?;
            ids.iter().map(|s| Self::parse_id(s)).collect()
        })
    }

    /// ADR-0079 D4 (4)（Phase R1b）: kind task の unit から子 task を作る 1 トランザクション。
    /// 親が終端でなく、unit の行（`unit.id`）が今も `ready` で `child_task_id` を持たないことを確かめ、
    /// 子を挿入して `Event::Created{origin: plan_unit}` を積み、unit の行を `unit`（呼び出し側が
    /// `running`・`child_task_id` を書いたもの）に差し替え、親の events に `parent_events`
    /// （`WorkUnitTransitioned` と `ChildTaskCreated`）を積む。条件に合わなければ何も書かず `Ok(false)`。
    ///
    /// ADR-0079 D9（Phase R2b）: `replaces = Some(prev)` は基盤の失敗の作り直し（同じ unit から新しい子）。
    /// unit の行が `running` で `child_task_id = prev` であることを確かめる（`ready`・子なしの代わりに）。
    pub fn tree_child_create(
        &self,
        parent_id: TaskId,
        child: &Task,
        unit: WorkUnitRow,
        parent_events: Vec<Event>,
        replaces: Option<&str>,
    ) -> Result<bool, StoreError> {
        self.write_tx(|tx| {
            let by = crate::DAEMON_ACTOR;
            tree_child_create_tx(tx, parent_id, child, &unit, &parent_events, replaces, by)
        })
    }

    /// ADR-0079 D15（Phase R5b-prep）: 人の計画（origin human）の採用と、その計画の unit の `adopt` による既存の
    /// task の採用を 1 トランザクションで書く。`execution_plan_adopt` と同じことをした後に `after_events`
    /// （`WorkUnitTransitioned`・`ChildAdopted`・`UnitGateOverridden`・`DecisionRequested` など。`work_units` の行は
    /// 呼び出し側がこれらを当てた後の値で渡す）を積み、`adoptions` の各 task を書き換える。採用する task が今も
    /// `expect_status` で木に属していない（`tree` が無い）ことを確かめ、違えば何も書かずに `Ok(false)`。
    /// ADR-0079 付記（2026-12-10）: `work_units` の行と `after_events` は、版を積んだ後に同じ IMMEDIATE transaction で判定の口
    /// `judge`（`task_ops::tree_plan::PlanHolds::judge`）に通して書く。口は transaction の中で読んだ節点の決定の行に、
    /// `after_events` の取り下げを当てて判定する。止めの遷移は `after_events` の後ろに積まれる。
    #[allow(clippy::too_many_arguments)]
    pub fn execution_plan_adopt_tree(
        &self,
        task_id: TaskId,
        plan: ExecutionPlanRow,
        work_units: Vec<WorkUnitRow>,
        extra_events: Vec<Event>,
        event: Event,
        after_events: Vec<Event>,
        adoptions: Vec<TreeAdoption>,
        judge: Judge<'_>,
    ) -> Result<bool, StoreError> {
        self.write_tx(|tx| {
            Self::execution_plan_adopt_tree_tx(
                tx,
                task_id,
                plan,
                work_units,
                extra_events,
                event,
                after_events,
                adoptions,
                judge,
            )
        })
    }

    /// Apply plan adoption within a caller-owned transaction (including CoS audit writes). The rows go through
    /// `judge` inside the same transaction (ADR-0079 付記 2026-12-10).
    /// 受けた行を書いてよい理由（付記 12.）: 採用は新しい版の新しい行だけを足す（核の `inserted`。既存の行は書き換えない）ので、
    /// transaction の外で読んだ行を書き戻す経路が無い。
    #[allow(clippy::too_many_arguments)]
    pub fn execution_plan_adopt_tree_tx(
        tx: &Connection,
        task_id: TaskId,
        plan: ExecutionPlanRow,
        work_units: Vec<WorkUnitRow>,
        extra_events: Vec<Event>,
        event: Event,
        after_events: Vec<Event>,
        adoptions: Vec<TreeAdoption>,
        judge: Judge<'_>,
    ) -> Result<bool, StoreError> {
        for a in &adoptions {
            if !Self::tree_adoption_ok_tx(tx, a)? {
                return Ok(false);
            }
        }
        Self::adopt_plan_tx(tx, task_id, plan, Vec::new(), extra_events, event)?;
        work_units_apply_judged_tx(tx, task_id, work_units, Vec::new(), after_events, judge)?;
        for a in &adoptions {
            Self::apply_tree_adoption_tx(tx, a)?;
        }
        Ok(true)
    }

    /// ADR-0079 D15（Phase R5b-prep）: 採用済みの計画の kind task の unit（`unit_id`）に既存の task を後から採用する
    /// 1 トランザクション（`POST /tasks/{id}/tree/adopt`）。計画を持つ task が終端でなく、unit の行が今も
    /// `expect_unit_status` の kind task で `child_task_id` を持たず、採用する task が `expect_status` で `tree` を
    /// 持たないことを確かめる。`updated` の行を書き換え、計画を持つ task に `events` を積み、採用する task を書き換える。
    /// 条件に合わなければ何も書かず `Ok(false)`。
    /// ADR-0079 付記（2026-12-10）3. の表の 11: `updated` のうち `unit_id` 以外の行（依存の昇格の候補）は、呼び出し側が外で読んだ
    /// 行でなく、この IMMEDIATE transaction の中で読んだ今の行を判定の口 `judge`（`task_ops::tree_adopt::Promotions::judge`）に
    /// 通して書く（`expect_unit_status` の CAS は結ぶ unit しか見ないので、昇格する他の unit と決定の競合はここで判定する）。
    #[allow(clippy::too_many_arguments)]
    pub fn tree_adopt_apply(
        &self,
        owner_id: TaskId,
        unit_id: &str,
        expect_unit_status: WorkUnitStatus,
        updated: Vec<WorkUnitRow>,
        events: Vec<Event>,
        adoption: TreeAdoption,
        judge: Judge<'_>,
    ) -> Result<bool, StoreError> {
        self.write_tx(|tx| {
            Self::tree_adopt_apply_tx(
                tx,
                owner_id,
                unit_id,
                expect_unit_status,
                updated,
                events,
                adoption,
                judge,
            )
        })
    }

    /// Apply a late tree adoption within a caller-owned transaction. Rows other than `unit_id` are re-read in
    /// the transaction (`work_units_judge_node_tx`) and go through `judge` (ADR-0079 付記 2026-12-10).
    /// 受けた行を書いてよい理由（付記 12.）: 結ぶ unit `unit_id` の行は、この transaction の CAS（`expect_unit_status`・子が無い・
    /// kind task）で確かめた行だけを書き、他の行（昇格の候補）は読み直した今の行を書く（消えていれば書かない）。
    #[allow(clippy::too_many_arguments)]
    pub fn tree_adopt_apply_tx(
        tx: &Connection,
        owner_id: TaskId,
        unit_id: &str,
        expect_unit_status: WorkUnitStatus,
        updated: Vec<WorkUnitRow>,
        events: Vec<Event>,
        adoption: TreeAdoption,
        judge: Judge<'_>,
    ) -> Result<bool, StoreError> {
        let Some(owner) = Self::get_locked(tx, owner_id)? else {
            return Ok(false);
        };
        if owner.status.is_terminal() {
            return Ok(false);
        }
        let Some(current) = select_work_unit(tx, unit_id, owner_id)? else {
            return Ok(false);
        };
        if current.status != expect_unit_status
            || current.child_task_id.is_some()
            || current.kind != WorkUnitKind::Task
        {
            return Ok(false);
        }
        if !Self::tree_adoption_ok_tx(tx, &adoption)? {
            return Ok(false);
        }
        // 結ぶ unit の行は CAS で確かめた writer の行、他の行（昇格の候補）は transaction の中で読んだ今の行（消えていれば書かない）。
        let build = |units: &[WorkUnitRow]| {
            let now = |w: &WorkUnitRow| units.iter().find(|u| u.id == w.id && w.id != unit_id);
            let keep = |w: &WorkUnitRow| now(w).or((w.id == unit_id).then_some(w)).cloned();
            let rows: Vec<_> = updated.iter().filter_map(keep).collect();
            (Vec::new(), rows, events.clone())
        };
        work_units_judge_node_tx(tx, owner_id, &build, judge)?;
        Self::apply_tree_adoption_tx(tx, &adoption)?;
        Ok(true)
    }
}

/// [`SqliteStore::tree_child_create`] の本体（呼び出し側の IMMEDIATE transaction `tx` の中）。人の `blocked(infra)` の unit の
/// やり直し（`task_ops::unit_retry`）は、unit を `running` に戻した後に同じ transaction で呼ぶ。`SqliteStore` の method にしない理由は
/// `judged.rs` の module doc と同じ（method の数）。`created_by` は子の `Created.created_by`（作った主体。daemon の tick は
/// [`crate::DAEMON_ACTOR`]）。
pub fn tree_child_create_tx(
    tx: &Connection,
    parent_id: TaskId,
    child: &Task,
    unit: &WorkUnitRow,
    parent_events: &[Event],
    replaces: Option<&str>,
    created_by: &str,
) -> Result<bool, StoreError> {
    let parent = SqliteStore::get_locked(tx, parent_id)?.filter(|p| !p.status.is_terminal());
    let current =
        select_work_unit(tx, &unit.id, parent_id)?.filter(|u| u.kind == WorkUnitKind::Task);
    let expected = current.is_some_and(|u| match replaces {
        None => u.status == WorkUnitStatus::Ready && u.child_task_id.is_none(),
        prev => u.status == WorkUnitStatus::Running && u.child_task_id.as_deref() == prev,
    });
    if parent.is_none() || !expected || child.parent_id != Some(parent_id) {
        return Ok(false);
    }
    SqliteStore::insert_tx(tx, child)?;
    let created = Event::Created {
        task: Box::new(child.clone()),
        origin: Some(crate::model::CreatedOrigin::PlanUnit),
        created_by: Some(created_by.to_string()),
    };
    SqliteStore::append_event_tx(tx, child.id, &created)?;
    SqliteStore::update_work_unit_tx(tx, unit)?;
    for ev in parent_events {
        SqliteStore::append_event_tx(tx, parent_id, ev)?;
    }
    Ok(true)
}
