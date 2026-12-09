use std::time::Duration as StdDuration;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use time::OffsetDateTime;

use crate::execution_plan::{
    WorkUnitBlockedReason, WorkUnitKind, WorkUnitRow, WorkUnitSpec, WorkUnitStatus,
};
use crate::model::{Event, Status, Task, TaskId};

use crate::store::query::usize_to_i64;
use crate::store::{SqliteStore, StoreError, format_rfc3339};

impl SqliteStore {
    pub(in crate::store) fn insert_work_unit_tx(
        tx: &Connection,
        wu: &WorkUnitRow,
    ) -> Result<(), StoreError> {
        tx.execute(
            "INSERT INTO work_units (id, task_id, plan_id, key, seq, kind, status, \
             blocked_reason, depends_on_json, runs, continuations, retries, last_run_id, \
             json, created_at, updated_at, phase, lease_run_id, \
             lease_expires_at, branch, base_commit, head_commit, integrated_commit, \
             child_task_id, needs_decisions_json, rebase_pending) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,\
             ?21,?22,?23,?24,?25,?26)",
            params![
                wu.id,
                wu.task_id,
                wu.plan_id,
                wu.key,
                wu.seq,
                wu.kind.as_str(),
                wu.status.as_str(),
                wu.blocked_reason.map(|r| r.as_str()),
                serde_json::to_string(&wu.depends_on)?,
                wu.runs,
                wu.continuations,
                wu.retries,
                wu.last_run_id,
                serde_json::to_string(&wu.spec)?,
                wu.created_at,
                wu.updated_at,
                wu.phase,
                wu.lease_run_id,
                wu.lease_expires_at,
                wu.branch,
                wu.base_commit,
                wu.head_commit,
                wu.integrated_commit,
                wu.child_task_id,
                serde_json::to_string(&wu.needs_decisions)?,
                wu.rebase_pending,
            ],
        )?;
        Ok(())
    }

    pub(in crate::store) fn update_work_unit_tx(
        tx: &Connection,
        wu: &WorkUnitRow,
    ) -> Result<(), StoreError> {
        tx.execute(
            "UPDATE work_units SET plan_id = ?1, status = ?2, blocked_reason = ?3, \
             depends_on_json = ?4, runs = ?5, continuations = ?6, retries = ?7, \
             last_run_id = ?8, json = ?9, updated_at = ?10, \
             phase = ?12, lease_run_id = ?13, lease_expires_at = ?14, branch = ?15, \
             base_commit = ?16, head_commit = ?17, integrated_commit = ?18, \
             child_task_id = ?19, needs_decisions_json = ?20, seq = ?21, rebase_pending = ?22, \
             kind = json_extract(?9, '$.kind') \
             WHERE id = ?11",
            params![
                wu.plan_id,
                wu.status.as_str(),
                wu.blocked_reason.map(|r| r.as_str()),
                serde_json::to_string(&wu.depends_on)?,
                wu.runs,
                wu.continuations,
                wu.retries,
                wu.last_run_id,
                serde_json::to_string(&wu.spec)?,
                wu.updated_at,
                wu.id,
                wu.phase,
                wu.lease_run_id,
                wu.lease_expires_at,
                wu.branch,
                wu.base_commit,
                wu.head_commit,
                wu.integrated_commit,
                wu.child_task_id,
                serde_json::to_string(&wu.needs_decisions)?,
                // ADR-0079 R6-4: replan は未完了の行の並び（`seq`）を新しい版の並びに直す（工程の障壁と
                // scheduler の「今の工程 = seq 最小の行の工程」が読む）。他の書き手は読んだ行の値のまま渡す。
                wu.seq,
                // ADR 2026-11-11-replan-unit-kind-change D1: `kind` の列は書き込む spec（?9）の kind から導く（正本は spec。
                // replan は未完の行の spec と kind を新しい版の unit に直す。子 task の生成・WU の run は行の kind で選ぶ）。
                wu.rebase_pending,
            ],
        )?;
        Ok(())
    }

    pub(in crate::store) fn row_to_work_unit(
        row: &rusqlite::Row<'_>,
    ) -> rusqlite::Result<Result<WorkUnitRow, StoreError>> {
        let id: String = row.get(0)?;
        let task_id: String = row.get(1)?;
        let plan_id: String = row.get(2)?;
        let key: String = row.get(3)?;
        let seq: u32 = row.get(4)?;
        let kind_s: String = row.get(5)?;
        let status_s: String = row.get(6)?;
        let blocked_reason_s: Option<String> = row.get(7)?;
        let depends_on_json: String = row.get(8)?;
        let runs: u32 = row.get(9)?;
        let continuations: u32 = row.get(10)?;
        let retries: u32 = row.get(11)?;
        let last_run_id: Option<String> = row.get(12)?;
        let json: String = row.get(13)?;
        let created_at: String = row.get(14)?;
        let updated_at: String = row.get(15)?;
        let phase: Option<String> = row.get(16)?;
        let lease_run_id: Option<String> = row.get(17)?;
        let lease_expires_at: Option<String> = row.get(18)?;
        let branch: Option<String> = row.get(19)?;
        let base_commit: Option<String> = row.get(20)?;
        let head_commit: Option<String> = row.get(21)?;
        let integrated_commit: Option<String> = row.get(22)?;
        // ADR-0079（migration 0031）。
        let child_task_id: Option<String> = row.get(23)?;
        let needs_decisions_json: String = row.get(24)?;
        // ADR 2026-10-20-replan-dep-change-wu-rebase（migration 0089）。
        let rebase_pending: bool = row.get(25)?;
        Ok((|| -> Result<WorkUnitRow, StoreError> {
            let Some(kind) = WorkUnitKind::parse(&kind_s) else {
                return Err(StoreError::Invalid(format!(
                    "invalid work_units.kind: {kind_s}"
                )));
            };
            let Some(status) = WorkUnitStatus::parse(&status_s) else {
                return Err(StoreError::Invalid(format!(
                    "invalid work_units.status: {status_s}"
                )));
            };
            let blocked_reason = blocked_reason_s
                .map(|s| {
                    WorkUnitBlockedReason::parse(&s).ok_or_else(|| {
                        StoreError::Invalid(format!("invalid work_units.blocked_reason: {s}"))
                    })
                })
                .transpose()?;
            let depends_on: Vec<String> = serde_json::from_str(&depends_on_json)?;
            let spec: WorkUnitSpec = serde_json::from_str(&json)?;
            let needs_decisions: Vec<String> = serde_json::from_str(&needs_decisions_json)?;
            Ok(WorkUnitRow {
                id,
                task_id,
                plan_id,
                key,
                seq,
                kind,
                status,
                blocked_reason,
                depends_on,
                runs,
                continuations,
                retries,
                last_run_id,
                // ADR 2026-12-09-wu-continuation-checkpoint D1: 導出値。行を読んだ接続で
                // `fill_last_checkpoint_run_id_tx` が入れる（列は migration 0128 で消した）。
                last_checkpoint_run_id: None,
                spec,
                created_at,
                updated_at,
                phase,
                lease_run_id,
                lease_expires_at,
                branch,
                base_commit,
                head_commit,
                integrated_commit,
                child_task_id,
                needs_decisions,
                rebase_pending,
            })
        })())
    }

    /// そのタスクの WorkUnit（`seq` 昇順）。`last_checkpoint_run_id` は同じ読み取りの snapshot で導く
    /// （ADR 2026-12-09-wu-continuation-checkpoint D1）。
    pub fn work_units_for(&self, task_id: TaskId) -> Result<Vec<WorkUnitRow>, StoreError> {
        self.with_read_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            let mut stmt = tx.prepare(
                "SELECT id, task_id, plan_id, key, seq, kind, status, blocked_reason, \
                 depends_on_json, runs, continuations, retries, last_run_id, json, created_at, \
                 updated_at, phase, lease_run_id, lease_expires_at, branch, base_commit, head_commit, \
                 integrated_commit, child_task_id, needs_decisions_json, rebase_pending FROM work_units \
                 WHERE task_id = ?1 ORDER BY seq ASC",
            )?;
            let rows = stmt.query_map(params![task_id.to_string()], Self::row_to_work_unit)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(Self::fill_last_checkpoint_run_id_tx(&tx, row??)?);
            }
            Ok(out)
        })
    }

    /// 1 件。無ければ `None`。`last_checkpoint_run_id` は `work_units_for` と同じく導く。
    pub fn work_unit_get(&self, id: &str) -> Result<Option<WorkUnitRow>, StoreError> {
        self.with_read_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            tx.query_row(
                "SELECT id, task_id, plan_id, key, seq, kind, status, blocked_reason, \
                 depends_on_json, runs, continuations, retries, last_run_id, json, created_at, \
                 updated_at, phase, lease_run_id, lease_expires_at, branch, base_commit, head_commit, \
                 integrated_commit, child_task_id, needs_decisions_json, rebase_pending FROM work_units WHERE id = ?1",
                params![id],
                Self::row_to_work_unit,
            )
            .optional()?
            .transpose()?
            .map(|wu| Self::fill_last_checkpoint_run_id_tx(&tx, wu))
            .transpose()
        })
    }

    /// ADR-0070/0074 付記（2026-10-06）: 持ち主の無い Running WU を checkpoint の有無で
    /// Ready / NeedsContinuation に戻す。生死は呼び出し側が確認する。writer transaction 内で
    /// expected の status・plan・run・更新時刻と非終端 task を再確認し、古い回収で新 run を戻さない。
    /// checkpoint の有無は SELECT と同じ導出（ADR 2026-12-09-wu-continuation-checkpoint D1/D3）を同じ transaction で
    /// 当てる（`expected` の `runs`・`last_run_id` を使い、UPDATE の WHERE がその行の不変を確かめる）。
    pub fn recover_work_unit(
        &self,
        task_id: TaskId,
        expected: &WorkUnitRow,
        reason: &str,
    ) -> Result<bool, StoreError> {
        if expected.task_id != task_id.to_string()
            || expected.status != WorkUnitStatus::Running
            || matches!(expected.kind, WorkUnitKind::Task | WorkUnitKind::Integrate)
        {
            return Ok(false);
        }
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let derived = Self::fill_last_checkpoint_run_id_tx(&tx, expected.clone())?;
        let status = if derived.last_checkpoint_run_id.is_some() {
            WorkUnitStatus::NeedsContinuation
        } else {
            WorkUnitStatus::Ready
        };
        let changed = tx.execute(
            "UPDATE work_units SET status = ?1, lease_run_id = NULL, lease_expires_at = NULL, updated_at = ?2 \
             WHERE id = ?3 AND task_id = ?4 AND status = 'running' AND plan_id = ?5 AND kind = ?6 \
             AND last_run_id IS ?7 AND lease_run_id IS ?8 AND updated_at = ?9 \
             AND EXISTS (SELECT 1 FROM tasks WHERE id = ?4 AND status NOT IN ('done', 'failed', 'cancelled'))",
            params![
                status.as_str(), format_rfc3339(OffsetDateTime::now_utc())?, expected.id,
                task_id.to_string(), expected.plan_id, expected.kind.as_str(), expected.last_run_id,
                expected.lease_run_id, expected.updated_at,
            ],
        )?;
        if changed == 0 {
            return Ok(false);
        }
        Self::append_event_tx(
            &tx,
            task_id,
            &Event::WorkUnitTransitioned {
                work_unit_id: expected.id.clone(),
                key: expected.key.clone(),
                from: WorkUnitStatus::Running,
                to: status,
                reason: reason.to_string(),
                run_id: expected.last_run_id.clone(),
            },
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// ADR-0074 付記（2026-10-05）: Task が Running で、統合 WU が読み取ったままの
    /// Pending / Ready なら、同じ transaction で WU を Running にして reason=integrate を残す。
    /// Task の ready 戻し・WU の更新が先行したら何も書かず false。spawn は true のときだけ行う。
    pub fn try_start_work_unit_integration(
        &self,
        task_id: TaskId,
        expected: &WorkUnitRow,
    ) -> Result<bool, StoreError> {
        if expected.task_id != task_id.to_string()
            || expected.kind != WorkUnitKind::Integrate
            || expected.phase.is_none()
            || !matches!(
                expected.status,
                WorkUnitStatus::Pending | WorkUnitStatus::Ready
            )
        {
            return Ok(false);
        }
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Continue{advance} もこの writer transaction 内で統合 WU を検査する。
        // どちらが先でも Ready + Running の統合 WU という組を作らない。
        let can_start: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM tasks t JOIN work_units w ON w.task_id = t.id \
             WHERE t.id = ?1 AND t.status = 'running' AND w.id = ?2 \
             AND w.kind = 'integrate' AND w.status = ?3 AND w.updated_at = ?4)",
            params![
                task_id.to_string(),
                expected.id,
                expected.status.as_str(),
                expected.updated_at
            ],
            |row| row.get(0),
        )?;
        if !can_start {
            return Ok(false);
        }
        let mut running = expected.clone();
        running.status = WorkUnitStatus::Running;
        running.blocked_reason = None;
        running.updated_at = format_rfc3339(OffsetDateTime::now_utc())?;
        Self::update_work_unit_tx(&tx, &running)?;
        Self::append_event_tx(
            &tx,
            task_id,
            &Event::WorkUnitTransitioned {
                work_unit_id: expected.id.clone(),
                key: expected.key.clone(),
                from: expected.status,
                to: WorkUnitStatus::Running,
                reason: "integrate".to_string(),
                run_id: None,
            },
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// ADR-0074 D1.5（Phase F2）: WU の lease を取る。1 トランザクションで「Task が `Running`」
    /// 「WU が `ready` / `needs_continuation`」を確かめ、WU を `running` にし（`runs + 1`、
    /// `last_run_id = run_id`、lease 列）、`WorkUnitTransitioned{to: running, reason: "dispatch"}` を
    /// 追記し、**Task の lease の期限を WU の lease の期限まで延ばす**（短くはしない）。
    /// `branch` / `base_commit` が `Some` なら WU の行にも書く（WU の worktree を切ったとき）。
    /// 条件に合わなければ `Ok(false)`（何も書かない）。
    #[allow(clippy::too_many_arguments)]
    pub fn acquire_work_unit_lease(
        &self,
        task_id: TaskId,
        work_unit_id: &str,
        run_id: &str,
        ttl: StdDuration,
        branch: Option<String>,
        base_commit: Option<String>,
    ) -> Result<bool, StoreError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(mut task) = Self::get_locked(&tx, task_id)? else {
            return Ok(false);
        };
        if task.status != Status::Running {
            return Ok(false);
        }
        let Some(current) = tx
            .query_row(
                "SELECT id, task_id, plan_id, key, seq, kind, status, blocked_reason, \
                 depends_on_json, runs, continuations, retries, last_run_id, json, created_at, \
                 updated_at, phase, lease_run_id, lease_expires_at, branch, base_commit, head_commit, \
                 integrated_commit, child_task_id, needs_decisions_json, rebase_pending \
                 FROM work_units WHERE id = ?1 AND task_id = ?2",
                params![work_unit_id, task_id.to_string()],
                Self::row_to_work_unit,
            )
            .optional()?
            .transpose()?
            .map(|wu| Self::fill_last_checkpoint_run_id_tx(&tx, wu))
            .transpose()?
        else {
            return Ok(false);
        };
        if !matches!(
            current.status,
            WorkUnitStatus::Ready | WorkUnitStatus::NeedsContinuation
        ) {
            return Ok(false);
        }
        let now = OffsetDateTime::now_utc();
        let expires_at = now + time::Duration::new(ttl.as_secs() as i64, ttl.subsec_nanos() as i32);
        let mut updated = current.clone();
        updated.status = WorkUnitStatus::Running;
        updated.blocked_reason = None;
        updated.runs += 1;
        updated.last_run_id = Some(run_id.to_string());
        updated.updated_at = format_rfc3339(now)?;
        updated.lease_run_id = Some(run_id.to_string());
        updated.lease_expires_at = Some(format_rfc3339(expires_at)?);
        if branch.is_some() {
            updated.branch = branch;
        }
        if base_commit.is_some() {
            updated.base_commit = base_commit;
        }
        // ADR 2026-10-20-replan-dep-change-wu-rebase D3: prepare が新しい起点で作り直した後の dispatch で下ろす。
        updated.rebase_pending = false;
        Self::update_work_unit_tx(&tx, &updated)?;
        Self::append_event_tx(
            &tx,
            task_id,
            &Event::WorkUnitTransitioned {
                work_unit_id: current.id.clone(),
                key: current.key.clone(),
                from: current.status,
                to: WorkUnitStatus::Running,
                reason: "dispatch".to_string(),
                run_id: Some(run_id.to_string()),
            },
        )?;
        // Task の lease の期限を延ばす（保持者はそのまま。短くはしない）。
        if let Some(lease) = task.lease.as_mut()
            && lease.expires_at < expires_at
        {
            lease.expires_at = expires_at;
            tx.execute(
                "UPDATE tasks SET lease_expires_at = ?1, json = ?2 WHERE id = ?3",
                params![
                    format_rfc3339(expires_at)?,
                    serde_json::to_string(&task)?,
                    task_id.to_string(),
                ],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// ADR-0074 D1.4（Phase F2b）: WU の行の追加（`inserted`）と書き換え（`updated`）と `events` を
    /// 1 トランザクションで書く（統合の repair WU を足し、統合 WU の依存を付け足す、など）。
    /// Task の状態は変えない。
    pub fn work_units_apply(
        &self,
        task_id: TaskId,
        inserted: Vec<WorkUnitRow>,
        updated: Vec<WorkUnitRow>,
        events: Vec<Event>,
    ) -> Result<(), StoreError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for wu in &inserted {
            Self::insert_work_unit_tx(&tx, wu)?;
        }
        for wu in &updated {
            Self::update_work_unit_tx(&tx, wu)?;
        }
        for ev in &events {
            Self::append_event_tx(&tx, task_id, ev)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// ADR-0074 D1.3 3.（Phase F2）: `Running` で、`phase` のある（v2 の）WU に `ready` /
    /// `needs_continuation` のものを持つ Task（`created_at` 昇順、最大 `limit` 件）。
    /// 公平性: `dispatch_ready` はこの Task たちの 2 本目以降を、Ready の Task の 1 本目の後に回す。
    pub fn running_tasks_with_runnable_work_units(
        &self,
        limit: usize,
    ) -> Result<Vec<Task>, StoreError> {
        self.with_read_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT t.json FROM tasks t WHERE t.status = ?1 AND EXISTS ( \
                 SELECT 1 FROM work_units w WHERE w.task_id = t.id AND w.phase IS NOT NULL \
                 AND w.kind NOT IN ('integrate', 'task') AND w.status IN ('ready', 'needs_continuation')) \
                 ORDER BY t.created_at ASC LIMIT ?2",
            )?;
            let rows = stmt.query_map(
                params![Status::Running.as_str(), usize_to_i64(limit)],
                |row| row.get::<_, String>(0),
            )?;
            let mut out = Vec::new();
            for row in rows {
                out.push(Self::row_to_task(row?)?);
            }
            Ok(out)
        })
    }

    /// ADR-0072 D5/D15（Phase E2b）: `task_id` の `work_units` 行を、渡した集合でまるごと置き換える
    /// （既存行を全て削除してから挿入。1 トランザクション）。`events` は変えない。
    /// `celerisctl replay --apply`（`task_ops::replay::check_and_apply_execution`）が
    /// `rebuild_work_units_and_runs` の再構築結果を書き戻すのに使う（events が正本、索引は派生。D5）。
    pub fn work_units_replace(
        &self,
        task_id: TaskId,
        rows: Vec<WorkUnitRow>,
    ) -> Result<(), StoreError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM work_units WHERE task_id = ?1",
            params![task_id.to_string()],
        )?;
        for wu in &rows {
            Self::insert_work_unit_tx(&tx, wu)?;
        }
        tx.commit()?;
        Ok(())
    }
}
