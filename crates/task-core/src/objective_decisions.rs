//! ADR 2026-12-16-objective-decision-loop D2・付記 A1・A2・A6・A8: 目的ごとの CoS の判断の記録
//! （`objective_decisions`、migration 0129、追記専用）、`adopt` の判断と root の結び付き、`adopt` 由来の集合。
//!
//! 判断は controller の判断（`project_controller_decisions`）とは別の表で、`human_epoch` を増やさない。結び付きの
//! 正本は `task_idempotency_keys` の operation [`ADOPT_OPERATION`] の行だけで、書くのは [`bind_adopted_root_tx`]
//! だけ。集合を導くのは [`adopted_lineage`] だけで、`cos_operations` の JSON は読まない。

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::model::{Status, Task, TaskId};
use crate::org::is_root_task;
use crate::store::{
    IdempotencyClaim, IdempotencyLookup, ProjectRunUsage, SqliteStore, StoreError, format_rfc3339,
    parse_rfc3339,
};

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

impl ObjectiveDecisionKind {
    pub const ALL: [ObjectiveDecisionKind; 5] = [
        ObjectiveDecisionKind::Integrate,
        ObjectiveDecisionKind::Adopt,
        ObjectiveDecisionKind::Hold,
        ObjectiveDecisionKind::Reject,
        ObjectiveDecisionKind::Close,
    ];

    /// serde・DB・API の表現（snake_case）。
    pub fn as_str(self) -> &'static str {
        match self {
            ObjectiveDecisionKind::Integrate => "integrate",
            ObjectiveDecisionKind::Adopt => "adopt",
            ObjectiveDecisionKind::Hold => "hold",
            ObjectiveDecisionKind::Reject => "reject",
            ObjectiveDecisionKind::Close => "close",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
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
    /// 集合の task のうち案件の root（`is_root_task`）と、その状態。
    roots: BTreeMap<TaskId, Status>,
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

/// `^(outcome|incident|goal):[A-Za-z0-9-]{1,64}$`。台帳の行の検証と、人への質問の packet の `objective_key` の検査
/// （`task_api::cos::inbox::human_packet`、ADR 付記 A12-4）が共に使う。
pub fn is_objective_key(key: &str) -> bool {
    let Some((prefix, rest)) = key.split_once(':') else {
        return false;
    };
    matches!(prefix, "outcome" | "incident" | "goal")
        && (1..=64).contains(&rest.len())
        && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

impl ObjectiveEntry {
    /// DB を読まずに決まる検証。DB を読む検証（`integrate` の task・`evidence` の範囲）は [`append_tx`] が足す。
    fn validate(&self) -> Result<(), ObjectiveRefusal> {
        use ObjectiveDecisionKind as K;
        if !is_objective_key(&self.objective_key) {
            return Err(ObjectiveRefusal::ObjectiveKey(self.objective_key.clone()));
        }
        let blank = |s: &String| s.trim().is_empty();
        for (name, is_blank) in [
            ("project_id", blank(&self.project_id)),
            ("reason", blank(&self.reason)),
            ("decided_by", blank(&self.decided_by)),
            ("refs", self.refs.iter().any(blank)),
            ("fingerprints", self.fingerprints.iter().any(blank)),
            (
                "reevaluate_when",
                matches!(&self.reevaluate_when, Some(ReevaluateWhen::Fingerprint(v)) if blank(v)),
            ),
        ] {
            if is_blank {
                return Err(ObjectiveRefusal::Blank(name));
            }
        }
        match self.kind {
            K::Hold if self.reevaluate_when.is_none() => {
                Err(ObjectiveRefusal::HoldWithoutReevaluate)
            }
            K::Close if self.refs.is_empty() => Err(ObjectiveRefusal::CloseWithoutRefs),
            _ => Ok(()),
        }
    }
}

/// `id` が task id の形で、その task が保存されていれば返す。
fn stored_task(conn: &Connection, id: &str) -> Result<Option<Task>, StoreError> {
    match id.parse::<TaskId>() {
        Ok(id) => SqliteStore::get_locked(conn, id),
        Err(_) => Ok(None),
    }
}

/// 判断を 1 行追記する。呼び出し側の transaction の中で書く（監査と同じ transaction にするため）。`human_epoch` は
/// controller の状態の行から写すだけで、増やさない。0112 の表には何も書かない。
pub fn append_tx(
    conn: &Connection,
    entry: &ObjectiveEntry,
    now: OffsetDateTime,
) -> Result<ObjectiveDecision, ObjectiveError> {
    entry.validate()?;
    if entry.kind == ObjectiveDecisionKind::Integrate {
        let mut found = false;
        for r in &entry.refs {
            found = found || stored_task(conn, r)?.is_some();
        }
        if !found {
            return Err(ObjectiveRefusal::IntegrateWithoutTask.into());
        }
    }
    if let Some(ReevaluateWhen::Evidence(scope)) = &entry.reevaluate_when
        && *scope != entry.project_id
        && !stored_task(conn, scope)?.is_some_and(|t| is_root_in(&t, &entry.project_id))
    {
        return Err(ObjectiveRefusal::EvidenceScope(scope.clone()).into());
    }
    let human_epoch: Option<i64> = conn
        .query_row(
            "SELECT human_epoch FROM project_controller_state WHERE project_id = ?1",
            [&entry.project_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    let decision = ObjectiveDecision {
        id: ulid::Ulid::new().to_string(),
        entry: entry.clone(),
        human_epoch,
        created_at: now,
    };
    insert(conn, &decision)?;
    Ok(decision)
}

fn is_root_in(task: &Task, project_id: &str) -> bool {
    is_root_task(task) && task.project_id.is_some_and(|p| p.to_string() == project_id)
}

const COLS: &str = "id, project_id, objective_key, kind, reason, reevaluate_when, refs, \
    fingerprints, decided_by, thread_id, run_id, human_epoch, created_at";

fn insert(conn: &Connection, d: &ObjectiveDecision) -> Result<(), StoreError> {
    let e = &d.entry;
    let reevaluate_when = e
        .reevaluate_when
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    conn.execute(
        &format!(
            "INSERT INTO objective_decisions ({COLS}) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"
        ),
        params![
            d.id,
            e.project_id,
            e.objective_key,
            e.kind.as_str(),
            e.reason,
            reevaluate_when,
            serde_json::to_string(&e.refs)?,
            serde_json::to_string(&e.fingerprints)?,
            e.decided_by,
            e.thread_id,
            e.run_id,
            d.human_epoch,
            format_rfc3339(d.created_at)?,
        ],
    )?;
    Ok(())
}

/// `filter` に当たる判断を書いた順に返す。順は `rowid`（追記専用なので挿入の順。同じ時刻の行も並びが決まる）。
fn select(
    conn: &Connection,
    filter: &str,
    args: &[&dyn rusqlite::ToSql],
) -> Result<Vec<ObjectiveDecision>, StoreError> {
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM objective_decisions WHERE {filter} ORDER BY rowid"
    ))?;
    let mut rows = st.query(args)?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let kind: String = r.get(3)?;
        out.push(ObjectiveDecision {
            entry: ObjectiveEntry {
                project_id: r.get(1)?,
                objective_key: r.get(2)?,
                kind: ObjectiveDecisionKind::parse(&kind).ok_or_else(|| {
                    StoreError::Invalid(format!("objective decision {id}: kind {kind:?}"))
                })?,
                reason: r.get(4)?,
                reevaluate_when: r
                    .get::<_, Option<String>>(5)?
                    .map(|s| serde_json::from_str(&s))
                    .transpose()?,
                refs: serde_json::from_str(&r.get::<_, String>(6)?)?,
                fingerprints: serde_json::from_str(&r.get::<_, String>(7)?)?,
                decided_by: r.get(8)?,
                thread_id: r.get(9)?,
                run_id: r.get(10)?,
            },
            human_epoch: r.get(11)?,
            created_at: parse_rfc3339(&r.get::<_, String>(12)?)?,
            id,
        });
    }
    Ok(out)
}

/// 案件の判断の全部（書いた順）。
pub fn list_for_project(
    store: &SqliteStore,
    project_id: &str,
) -> Result<Vec<ObjectiveDecision>, StoreError> {
    store.with_read_conn(|c| select(c, "project_id = ?1", &[&project_id]))
}

/// 案件の 1 つの目的の判断（書いた順。最後が今の判断）。
pub fn list_for_key(
    store: &SqliteStore,
    project_id: &str,
    objective_key: &str,
) -> Result<Vec<ObjectiveDecision>, StoreError> {
    store.with_read_conn(|c| {
        select(
            c,
            "project_id = ?1 AND objective_key = ?2",
            &[&project_id, &objective_key],
        )
    })
}

/// `adopt` の判断から作った root を結ぶ（付記 A1）。root を作ったのと同じ transaction で、root を保存した後に呼ぶ。
/// 結び付きの行を書くのはこの関数だけ。`request_hash` は起票の本文の hash。
pub fn bind_adopted_root_tx(
    conn: &Connection,
    decision_id: &str,
    root: &Task,
    request_hash: &str,
    now: OffsetDateTime,
) -> Result<AdoptedRootBinding, ObjectiveError> {
    let decision = select(conn, "id = ?1", &[&decision_id])?
        .pop()
        .ok_or_else(|| ObjectiveRefusal::DecisionNotFound(decision_id.into()))?;
    let entry = &decision.entry;
    if entry.kind != ObjectiveDecisionKind::Adopt {
        return Err(ObjectiveRefusal::NotAdopt {
            id: decision.id,
            kind: entry.kind,
        }
        .into());
    }
    if root.project_id.map(|p| p.to_string()).as_deref() != Some(entry.project_id.as_str()) {
        return Err(ObjectiveRefusal::OtherProject(decision.id).into());
    }
    // root でない task に結ぶと、費用だけが数えられ試行数と枠に入らない。
    if !is_root_task(root) || SqliteStore::get_locked(conn, root.id)?.is_none() {
        return Err(ObjectiveRefusal::NotRoot(root.id).into());
    }
    let claim = IdempotencyClaim {
        key: adopted_root_key(&entry.project_id, decision_id),
        operation: ADOPT_OPERATION.into(),
        request_hash: request_hash.into(),
    };
    match SqliteStore::idempotency_lookup_tx(conn, &claim)? {
        IdempotencyLookup::New => {}
        taken => return Ok(AdoptedRootBinding::Taken(taken)),
    }
    let at = format_rfc3339(now).map_err(ObjectiveError::from)?;
    SqliteStore::idempotency_record_tx(conn, &claim, &root.id.to_string(), None, &at)?;
    Ok(AdoptedRootBinding::Bound)
}

/// 付記 A2 の不動点。始点は結び付きの行の root（`?1` は鍵の接頭辞 `objective:<project id>:`、`?2` は
/// [`ADOPT_OPERATION`]）。`UNION` が重複を落とすので、増えなくなったら止まる。`CROSS JOIN` は集合の 1 件ごとに索引を
/// 引く順に固定する（統計の無い planner は tasks・events の側から走査する）。`retried` の式は migration 0129 の部分
/// index と同じにすること（`+` は `id` の TEXT affinity を外す。付いたままだと SQLite が式の index を引かない）。
const LINEAGE_SQL: &str = "WITH RECURSIVE lineage(id) AS ( \
       SELECT k.task_id FROM task_idempotency_keys k \
        WHERE k.operation = ?2 AND k.idempotency_key >= ?1 \
          AND substr(k.idempotency_key, 1, length(?1)) = ?1 \
       UNION \
       SELECT t.id FROM lineage l CROSS JOIN tasks t ON t.root_id = l.id \
       UNION \
       SELECT e.task_id FROM lineage l CROSS JOIN events e ON json_extract(e.json,'$.from') = +l.id \
        WHERE json_extract(e.json,'$.type')='retried' \
     ) SELECT t.json FROM lineage l CROSS JOIN tasks t ON t.id = l.id";

/// 案件の `adopt` 由来の集合（付記 A2）を導く。結び付いた root から、木（`tasks.root_id`）と retry の後継
/// （`Event::Retried { from }`）を増えなくなるまで足す。結び付きの無い案件は空。
pub fn adopted_lineage(conn: &Connection, project_id: &str) -> Result<AdoptedLineage, StoreError> {
    let mut st = conn.prepare(LINEAGE_SQL)?;
    let mut rows = st.query(params![adopted_root_key(project_id, ""), ADOPT_OPERATION])?;
    let mut lineage = AdoptedLineage::default();
    while let Some(r) = rows.next()? {
        let task: Task = serde_json::from_str(&r.get::<_, String>(0)?)?;
        if is_root_task(&task) {
            lineage.roots.insert(task.id, task.status);
        }
        lineage.tasks.insert(task.id);
    }
    Ok(lineage)
}

impl AdoptedLineage {
    pub fn contains(&self, id: TaskId) -> bool {
        self.tasks.contains(&id)
    }

    /// 試行数。結び付いた root と、retry の後継の root（後継 1 つが 1 試行）。
    pub fn root_count(&self) -> u32 {
        self.roots.len() as u32
    }

    /// 同時実行枠。終端でない root の数。
    pub fn open_root_count(&self) -> u32 {
        self.roots.values().filter(|s| !s.is_terminal()).count() as u32
    }

    /// 集合の task の、予算に数える終わった run の usage（条件と写し方は
    /// `SqliteStore::project_run_usage_between` と同じ。日で切らない）。
    pub fn run_usage(&self, conn: &Connection) -> Result<Vec<ProjectRunUsage>, StoreError> {
        let mut st = conn.prepare(&format!(
            "SELECT r.model, r.usage_json, 0 FROM runs r \
             WHERE r.task_id IN (SELECT value FROM json_each(?1)) AND {} \
             ORDER BY r.started_at, r.run_id",
            ProjectRunUsage::COUNTED_TASK_RUN_SQL
        ))?;
        let rows = st.query_map(
            [serde_json::to_string(&self.tasks)?],
            ProjectRunUsage::from_row,
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

/// 案件の `adopt` 由来の集合の 3 つの数え上げ。1 つの読みの transaction で、同じ時点の集合と run を読む。
pub fn adopted_totals(store: &SqliteStore, project_id: &str) -> Result<AdoptedTotals, StoreError> {
    store.with_read_conn(|c| {
        let tx = c.unchecked_transaction()?;
        let lineage = adopted_lineage(&tx, project_id)?;
        Ok(AdoptedTotals {
            roots: lineage.root_count(),
            open_roots: lineage.open_root_count(),
            runs: lineage.run_usage(&tx)?,
        })
    })
}

#[cfg(test)]
#[path = "objective_decisions/tests.rs"]
mod tests;
