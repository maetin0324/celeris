//! ADR 2026-12-16-objective-decision-loop D2・付記 A1・A2・A6・A8: 目的ごとの CoS の判断の記録
//! （`objective_decisions`、migration 0129、追記専用）、`adopt` の判断と root の結び付き、`adopt` 由来の集合。
//!
//! 判断は controller の判断（`project_controller_decisions`）とは別の表で、`human_epoch` を増やさない。結び付きの
//! 正本は `task_idempotency_keys` の operation [`ADOPT_OPERATION`] の行だけで、書くのは [`bind_adopted_root_tx`]
//! だけ。集合を導くのは [`adopted_lineage`] だけで、`cos_operations` の JSON は読まない。

use std::collections::BTreeSet;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::model::{Status, Task, TaskId};
use crate::store::{IdempotencyLookup, ProjectRunUsage, SqliteStore, StoreError};

/// 結び付きの行の `task_idempotency_keys.operation`。
pub const ADOPT_OPERATION: &str = "objective_adopt";

/// 結び付きの行の鍵の接頭辞。API の冪等キーはこの接頭辞を名乗れない（付記 A1）。
pub const ADOPTED_ROOT_KEY_PREFIX: &str = "objective:";

/// 判断の種類（D2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ObjectiveDecisionKind {
    /// 既存の task に統合する。
    Integrate,
    /// 起票を認める。
    Adopt,
    /// 条件付きで保留する。
    Hold,
    /// 棄却する。
    Reject,
    /// 目的の達成で終了する。
    Close,
}

/// 再評価の条件（D2）。JSON は `{"kind": "fingerprint"|"evidence"|"deadline", "value": …}`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(
    rename_all = "snake_case",
    tag = "kind",
    content = "value",
    deny_unknown_fields
)]
pub enum ReevaluateWhen {
    /// 同じ指紋の新しい出来事。
    Fingerprint(String),
    /// 新しい証拠。値は見る範囲で、同じ案件の root の task id か、判断の `project_id`（付記 A6）。
    Evidence(String),
    /// 期限の到来。
    Deadline(
        #[serde(with = "time::serde::rfc3339")]
        #[schemars(with = "String")]
        OffsetDateTime,
    ),
}

/// 記録する判断の中身（書き込みの入力）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ObjectiveEntry {
    pub project_id: String,
    /// `^(outcome|incident|goal):[A-Za-z0-9-]{1,64}$`
    pub objective_key: String,
    pub kind: ObjectiveDecisionKind,
    pub reason: String,
    pub reevaluate_when: Option<ReevaluateWhen>,
    /// 根拠の参照（task id・提案の指紋・`root_done:<task id>`）。
    pub refs: Vec<String>,
    /// この判断が答えた同一事象の指紋。
    pub fingerprints: Vec<String>,
    /// 認証済みの主体。
    pub decided_by: String,
    pub thread_id: Option<String>,
    pub run_id: Option<String>,
}

/// 記録した判断。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ObjectiveDecision {
    pub id: String,
    #[serde(flatten)]
    pub entry: ObjectiveEntry,
    /// 記録したときの `project_controller_state.human_epoch` の写し。状態の行が無い案件は `None`。
    pub human_epoch: Option<i64>,
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub created_at: OffsetDateTime,
}

/// 記録・結び付きを断る理由（API は 422）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ObjectiveRefusal {
    #[error("objective_key must match ^(outcome|incident|goal):[A-Za-z0-9-]{{1,64}}$: {0:?}")]
    ObjectiveKey(String),
    #[error("{0} must not be blank")]
    Blank(&'static str),
    #[error("hold requires reevaluate_when")]
    HoldWithoutReevaluate,
    #[error("integrate requires the id of an existing task in refs")]
    IntegrateWithoutTask,
    #[error("close requires refs to the met conditions and their evidence")]
    CloseWithoutRefs,
    #[error(
        "reevaluate_when evidence must be the project_id of the decision or a root task id in that project: {0:?}"
    )]
    EvidenceScope(String),
    #[error("objective decision not found: {0}")]
    DecisionNotFound(String),
    #[error("objective decision {id} is {kind:?}, not adopt")]
    NotAdopt {
        id: String,
        kind: ObjectiveDecisionKind,
    },
    #[error("objective decision {0} belongs to another project")]
    OtherProject(String),
    #[error("task {0} is not a stored root task of a project")]
    NotRoot(TaskId),
}

/// 記録・結び付きの失敗。
#[derive(Debug, thiserror::Error)]
pub enum ObjectiveError {
    #[error(transparent)]
    Refused(#[from] ObjectiveRefusal),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// [`bind_adopted_root_tx`] の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdoptedRootBinding {
    Bound,
    /// この `adopt` には先に結び付いた root がある（何も書いていない。呼び出し側は transaction を捨てる）。
    Taken(IdempotencyLookup),
}

/// `adopt` 由来の集合（付記 A2）。[`adopted_lineage`] が導く。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdoptedLineage {
    tasks: BTreeSet<TaskId>,
    roots: Vec<(TaskId, Status)>,
}

/// 集合から導いた累計（付記 A2）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AdoptedTotals {
    /// 試行数: 集合の root の数。
    pub roots: u32,
    /// 同時実行枠: 終端でない集合の root の数。
    pub open_roots: u32,
    /// 費用: 集合の task の終わった run。費用不明の run は `usage: None`。
    pub runs: Vec<ProjectRunUsage>,
}

/// 結び付きの行の鍵 `objective:<project id>:<decision id>`。
pub fn adopted_root_key(project_id: &str, decision_id: &str) -> String {
    format!("{ADOPTED_ROOT_KEY_PREFIX}{project_id}:{decision_id}")
}

const STUB: &str = "objective_decisions: not implemented";

pub fn append_tx(
    _conn: &Connection,
    _entry: &ObjectiveEntry,
    _now: OffsetDateTime,
) -> Result<ObjectiveDecision, ObjectiveError> {
    Err(StoreError::Invalid(STUB.into()).into())
}

pub fn list_for_project(
    _store: &SqliteStore,
    _project_id: &str,
) -> Result<Vec<ObjectiveDecision>, StoreError> {
    Ok(Vec::new())
}

pub fn list_for_key(
    _store: &SqliteStore,
    _project_id: &str,
    _objective_key: &str,
) -> Result<Vec<ObjectiveDecision>, StoreError> {
    Ok(Vec::new())
}

pub fn bind_adopted_root_tx(
    _conn: &Connection,
    _decision_id: &str,
    _root: &Task,
    _request_hash: &str,
    _now: OffsetDateTime,
) -> Result<AdoptedRootBinding, ObjectiveError> {
    Err(StoreError::Invalid(STUB.into()).into())
}

#[cfg(test)]
const LINEAGE_SQL: &str = "SELECT json FROM tasks WHERE ?1 = ''";

pub fn adopted_lineage(
    _conn: &Connection,
    _project_id: &str,
) -> Result<AdoptedLineage, StoreError> {
    Ok(AdoptedLineage::default())
}

impl AdoptedLineage {
    pub fn contains(&self, id: TaskId) -> bool {
        self.tasks.contains(&id)
    }

    pub fn root_count(&self) -> u32 {
        self.roots.len() as u32
    }

    pub fn open_root_count(&self) -> u32 {
        0
    }

    pub fn run_usage(&self, _conn: &Connection) -> Result<Vec<ProjectRunUsage>, StoreError> {
        Ok(Vec::new())
    }
}

pub fn adopted_totals(
    _store: &SqliteStore,
    _project_id: &str,
) -> Result<AdoptedTotals, StoreError> {
    Ok(AdoptedTotals::default())
}

#[cfg(test)]
#[path = "objective_decisions/tests.rs"]
mod tests;
