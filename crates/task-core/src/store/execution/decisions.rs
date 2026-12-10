use rusqlite::{Connection, TransactionBehavior, params_from_iter};

use super::checkpoint_window::select_work_units;
use crate::execution_plan::WorkUnitRow;
use crate::model::{Event, TaskId};

use crate::store::events::events_tx;
use crate::store::{JudgeContext, SqliteStore, StoreError};

/// 解放の判定の口（[`SqliteStore::decision_resolve_apply_tx_at`]）: 書き込みの transaction の中で読んだ節点の決定の行・events と
/// unit の行を受け、書き換える unit の行と積む event を返す。
type Resolve<'a> = &'a dyn Fn(&JudgeContext, Vec<WorkUnitRow>) -> (Vec<WorkUnitRow>, Vec<Event>);

impl SqliteStore {
    /// ADR-0079 D7（Phase R1a / migration 0031）: 決定の要求の行（`created_at` 昇順、同順位は id）。
    /// `root_id` を渡せばその木だけ。行は `Event::DecisionRequested` / `DecisionAnswered` /
    /// `DecisionWithdrawn` の追記と同じトランザクションで store が書く（派生）。
    pub fn decisions_list(
        &self,
        root_id: Option<TaskId>,
    ) -> Result<Vec<crate::decision::DecisionRow>, StoreError> {
        self.with_read_conn(|conn| decisions_tx(conn, root_id))
    }

    /// ADR-0079 D7: 1 件（無ければ `None`）。
    pub fn decision_get(
        &self,
        id: &str,
    ) -> Result<Option<crate::decision::DecisionRow>, StoreError> {
        self.with_read_conn(|conn| Self::decision_get_tx(conn, id))
    }

    /// ADR-0079 D15: `decisions` の全行を渡した集合でまるごと置き換える（`events` は変えない）。
    /// replay の再構築（`task_ops::replay::rebuild_decisions`）を書き戻すのに使う。
    pub fn decisions_replace(
        &self,
        rows: Vec<crate::decision::DecisionRow>,
    ) -> Result<(), StoreError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM decisions", [])?;
        for row in &rows {
            Self::insert_decision_tx(&tx, row)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// ADR-0079 D7（Phase R3a）・付記（2026-12-10）: 決定への回答・取り下げ・revise を、呼び出し側の IMMEDIATE transaction `tx`
    /// の中で書く。`decisions` の行 `decision_id` の状態が今も `expect` で、決定を出した節点が `task_id` であることを確かめ
    /// （違えば何も書かず `Ok(None)` = API の 409）、節点の決定の行・events（この書き込みの前の分）と unit の行を同じ `tx` で
    /// 読んで判定の口 `resolve` に渡す。口が返した unit の行を書き換え、event（`DecisionAnswered` / `DecisionWithdrawn`・
    /// `WorkUnitTransitioned` など）を `now` の時刻で積み、書き換えた行を返す。store は決定を解釈しない（戻す unit と戻り先の
    /// 規則は呼び出し側の `task_ops::decision`）。口は省けないので、transaction の外で組んだ unit の行を書く経路は無い。
    pub fn decision_resolve_apply_tx_at(
        tx: &Connection,
        task_id: TaskId,
        decision_id: &str,
        expect: crate::decision::DecisionStatus,
        resolve: Resolve<'_>,
        now: time::OffsetDateTime,
    ) -> Result<Option<Vec<WorkUnitRow>>, StoreError> {
        let root = match Self::decision_get_tx(tx, decision_id)? {
            Some(row) if row.status == expect && row.task_id == task_id => row.root_id,
            _ => return Ok(None),
        };
        let mut decisions = decisions_tx(tx, Some(root))?;
        decisions.retain(|d| d.task_id == task_id);
        let ctx = JudgeContext {
            decisions,
            events: events_tx(tx, task_id)?,
        };
        let units = select_work_units(
            tx,
            "WHERE task_id = ?1 ORDER BY seq ASC",
            [task_id.to_string()],
        )?;
        let (updated, events) = resolve(&ctx, units);
        for wu in &updated {
            Self::update_work_unit_tx(tx, wu)?;
        }
        for ev in &events {
            Self::append_event_tx_at(tx, task_id, ev, now)?;
        }
        Ok(Some(updated))
    }
}

/// [`SqliteStore::decisions_list`] の読み取りを `conn` で行う（`root` が `None` なら全部）。writer の transaction の中の判定
/// （`super::judged`）も同じ読み方を使う。
pub(in crate::store) fn decisions_tx(
    conn: &Connection,
    root: Option<TaskId>,
) -> Result<Vec<crate::decision::DecisionRow>, StoreError> {
    let filter = if root.is_some() {
        "WHERE root_id = ?1 "
    } else {
        ""
    };
    let sql = format!(
        "SELECT {} FROM decisions {filter}ORDER BY created_at, id",
        SqliteStore::DECISION_COLUMNS
    );
    let mut stmt = conn.prepare(&sql)?;
    let args = root.map(|r| r.to_string());
    let rows = stmt.query_map(params_from_iter(args), SqliteStore::row_to_decision)?;
    rows.map(|row| row?).collect()
}
