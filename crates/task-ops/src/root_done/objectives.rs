//! ADR 2026-12-16-objective-decision-loop D2・D3・付記 A4・A5: root の完了のまとめの facts に載せる、目的ごとの判断の材料。
//!
//! - 読み（[`read_objectives`]）: 案件の判断の一覧（`task_core::objective_decisions`）、この root の完了と失敗の時刻、
//!   同じ署名の失敗の回数（`project_budget::same_failure_count`。数え始めはその指紋の最後の判断）、案件の待ち。
//!   dispatcher は呼んで `RootDoneInputs` に渡すだけで、自分では読まない。
//! - 判定（[`judge`]）: 純粋関数。指紋ごとの答えは `objective_ledger` の照合（`last_answer`・`settled_answer`・
//!   `due_reevaluations`）だけで決め、ここで別の規則を作らない。LLM を呼ばず、何も書かない。

use std::collections::BTreeSet;

use task_core::objective_decisions::ObjectiveDecision;
use task_core::store::{SqliteStore, StoreError};
use task_core::{Event, Task, TaskId};
use time::OffsetDateTime;

use super::RootDoneFacts;
use crate::objective_ledger::DueReevaluation;
use crate::project_budget::SameFailures;

/// この root の失敗の署名 1 つ（同じ署名の失敗はまとめる）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureInput {
    pub signature: String,
    /// この root でこの署名の失敗が起きた時刻（古い順）。
    pub at: Vec<OffsetDateTime>,
    /// 新しい証拠として数える範囲（付記 A6。`objective_ledger::evidence_scopes`）。
    pub evidence_scopes: BTreeSet<String>,
    /// 数え始め（この指紋に答えた最後の判断の時刻。判断が無ければ `None` = 全部）。
    pub since: Option<OffsetDateTime>,
    /// 案件の root の同じ署名の失敗（`project_budget::same_failure_count`）。
    pub same: SameFailures,
}

/// 案件の待ちの root 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StalledRoot {
    pub id: TaskId,
    /// `blocked`（人の答え・判断の待ち）か `waiting`（DB の待ち: 依存先・一時停止・案件の停止。`wait::db_waits`）。
    pub state: &'static str,
}

/// [`read_objectives`] が読む材料。案件の無い root には無い。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectiveInputs {
    /// この root の目的の鍵の既定（adopt の判断から作った root はその判断の鍵、ほかは `goal:<root id の先頭 12 字>`）。
    pub goal_key: String,
    /// 案件の判断（書いた順）。
    pub decisions: Vec<ObjectiveDecision>,
    /// 最後の完了の時刻（指紋の出来事の時刻）。
    pub done_at: OffsetDateTime,
    pub failures: Vec<FailureInput>,
    pub stalled: Vec<StalledRoot>,
    pub now: OffsetDateTime,
}

/// 指紋 1 つへの答え。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FingerprintAnswer {
    /// 答えた判断が無い。
    Undecided,
    /// 最後の答えが `close`・`reject`・`hold`（再評価の来ていないもの）: 再起票も再質問もしない（D2）。
    Decided(ObjectiveDecision),
    /// 最後の答えが `adopt`・`integrate`: 仕事は採用・統合済みで、目的はまだ開いている。
    InProgress(ObjectiveDecision),
    /// 最後の答えの `hold` の再評価条件に当たった（付記 A5）。
    Reevaluate(DueReevaluation),
}

/// この root の指紋 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FingerprintFact {
    /// 何の指紋か（「完了」「提案 1」「followups.json 1」「失敗」）。
    pub label: String,
    pub fingerprint: String,
    pub answer: FingerprintAnswer,
}

/// CoS に求める判断。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectiveAsk {
    /// 「要判断（adopt か hold）」: 不合格の条件・未解決事項・障害がある（提案ゼロでも）。
    Judge {
        key: String,
        fingerprint: String,
        reasons: Vec<String>,
    },
    /// 「達成（close を記録）」: 全条件が合格で未解決事項なし。
    Close { key: String, fingerprint: String },
    /// 「未確認」: 判定の記録が無い条件・進捗ファイルが無く、達成とも未達とも決められない。
    Unconfirmed {
        key: String,
        fingerprint: String,
        reasons: Vec<String>,
    },
}

/// 目的ごとの判断の facts。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectiveFacts {
    pub goal_key: String,
    /// 案件の開いている目的（今の判断が `close`・`reject` でない鍵）。
    pub open: Vec<ObjectiveDecision>,
    pub fingerprints: Vec<FingerprintFact>,
    /// 再評価の来た保留のうち、この root の指紋の答えでないもの（期限の到来・この root の新しい証拠）。
    pub other_due: Vec<DueReevaluation>,
    pub asks: Vec<ObjectiveAsk>,
    pub failures: Vec<FailureInput>,
    pub stalled: Vec<StalledRoot>,
}

/// stub: 材料を読まない。
pub fn read_objectives(
    _store: &SqliteStore,
    _task: &Task,
    _events: &[(u64, Event)],
    _now: OffsetDateTime,
) -> Result<Option<ObjectiveInputs>, StoreError> {
    Ok(None)
}

/// stub: 何も判定しない。
pub fn judge(m: &ObjectiveInputs, _facts: &RootDoneFacts) -> ObjectiveFacts {
    ObjectiveFacts {
        goal_key: m.goal_key.clone(),
        open: Vec::new(),
        fingerprints: Vec::new(),
        other_due: Vec::new(),
        asks: Vec::new(),
        failures: Vec::new(),
        stalled: Vec::new(),
    }
}

/// stub: 何も書かない。
pub(super) fn objective_lines(_out: &mut String, _facts: Option<&ObjectiveFacts>) {}

#[cfg(test)]
mod tests;
