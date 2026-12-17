//! ADR 2026-12-16-objective-decision-loop D2・付記 A3・A5・A6・A7: 目的ごとの CoS の判断（`task_core::objective_decisions`）の
//! 読み取り。鍵ごとの今の判断、開いている目的、同一事象の指紋、同じ指紋の再送の照合、再評価の来た保留。
//!
//! - 判定は純粋関数で、判断の一覧（1 案件の分を書いた順に）・出来事・`now` を引数で受ける。LLM を呼ばず、何も書かない。
//! - 保留が扱い済みかは、同じ鍵の新しい判断があるかだけで決める（前回の見直しの時刻などの外の時刻を持たない。付記 A5）。
//! - 指紋を組み立てるのは [`fingerprint_of`] だけ。鍵は既存のもの（D2）で、ここで新しい識別子を作らない。
//! - store を読むのは [`item_fingerprints`] と [`item_objectives`]（受信箱の件の照合。`triage_match` が呼ぶ）だけ。

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};
use task_core::objective_decisions::{
    ObjectiveDecision, ObjectiveDecisionKind as Kind, ReevaluateWhen, list_for_project,
};
use task_core::project_wake::ProjectWakeKind;
use task_core::store::{SqliteStore, StoreError};
use task_core::{CreatedOrigin, Event, Status, Task, TaskId};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::health_debt::DEBT_KEY_PREFIX;
use crate::human_inbox::{InboxKind, item_task_id};
use crate::project_budget::failure_signature;

/// 指紋に入れる task id の先頭の字数（`proposal:`・`followup:`）。
const TASK_PREFIX_CHARS: usize = 12;
/// 1 行に出す理由の字数の上限。
const REASON_CHARS: usize = 200;

/// 同一事象の指紋の元（D2・付記 A7）。
#[derive(Debug, Clone, Copy)]
pub enum FingerprintSource<'a> {
    /// task の冪等キー（ADR 2026-10-27-task-idempotency-keys）。
    IdempotencyKey(&'a str),
    /// 失敗への遷移の event。種類と署名の規則は付記 A4（理由が `review_fail` なら `review_failed`、ほかは `root_failed`）。
    Failure(&'a Event),
    /// repo health の finding の fingerprint（`health_debt`）。
    HealthDebt(&'a str),
    /// root の完了（再完了も同じ。遷移の seq を含めない）。
    RootDone(TaskId),
    /// 進捗の提案の番号。
    Proposal { root: TaskId, number: usize },
    /// 人の依頼の無い `followups.json` の件の件名（付記 A7）。
    Followup { root: TaskId, title: &'a str },
}

/// 同一事象の指紋。失敗への遷移でない event は `None`。
pub fn fingerprint_of(source: FingerprintSource<'_>) -> Option<String> {
    let _ = source;
    None
}

/// 鍵ごとの今の（最後の）判断。
pub fn latest_by_key(decisions: &[ObjectiveDecision]) -> BTreeMap<&str, &ObjectiveDecision> {
    let _ = decisions;
    BTreeMap::new()
}

/// 開いている目的: 今の判断が `close`・`reject` でない鍵（鍵の順）。
pub fn open_objectives(decisions: &[ObjectiveDecision]) -> Vec<&ObjectiveDecision> {
    let _ = decisions;
    Vec::new()
}

/// `fingerprints` のどれかに答えた最後の判断。
pub fn last_answer<'a>(
    decisions: &'a [ObjectiveDecision],
    fingerprints: &[String],
) -> Option<&'a ObjectiveDecision> {
    let _ = (decisions, fingerprints);
    None
}

/// 同じ指紋の再送が判断済みか（D2）: 指紋に答えた最後の判断が `close`・`reject`・`hold` なら、その判断。
/// 再評価の来た `hold` かどうかは見ない（[`due_reevaluations`]）。
pub fn settled_answer<'a>(
    decisions: &'a [ObjectiveDecision],
    fingerprints: &[String],
) -> Option<&'a ObjectiveDecision> {
    let _ = (decisions, fingerprints);
    None
}

/// 再評価の材料になる出来事 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    pub at: OffsetDateTime,
    /// この出来事の同一事象の指紋（[`fingerprint_of`]）。
    pub fingerprints: Vec<String>,
    /// 新しい証拠（失敗・障害）として数える範囲: 案件の id と、付記 A6 の閉包にこの出来事の task を含む root の id。
    /// 証拠でない出来事（完了・提案・下書き・決定）は空。
    pub evidence_scopes: BTreeSet<String>,
}

/// 保留の再評価の条件に当たったもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReevaluationHit {
    Fingerprint {
        fingerprint: String,
        at: OffsetDateTime,
    },
    Evidence {
        scope: String,
        fingerprint: String,
        at: OffsetDateTime,
    },
    Deadline(OffsetDateTime),
}

/// 再評価の来た保留。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueReevaluation {
    pub hold: ObjectiveDecision,
    pub hit: ReevaluationHit,
}

/// 付記 A5: 再評価の来た保留（鍵の順）。鍵の今の判断が `hold` で、その `reevaluate_when` に当たるものがあるもの:
/// `fingerprint` は `hold` より後の同じ指紋の出来事、`evidence` は `hold` より後の範囲の中の証拠で `hold` が答えた指紋の
/// どれでもないもの、`deadline` は `now` 以前の期限。当たりの後に同じ鍵の新しい判断があれば、その判断が今の判断になるので
/// 返らない（扱い済み）。新しい判断が `hold` なら、その後の当たりをまた数える。
pub fn due_reevaluations(
    decisions: &[ObjectiveDecision],
    occurrences: &[Occurrence],
    now: OffsetDateTime,
) -> Vec<DueReevaluation> {
    let _ = (decisions, occurrences, now);
    Vec::new()
}

/// 「判断済み: <鍵> <種類> <理由>」（D2。完了のまとめの facts と triage の候補が同じ文を使う）。
pub fn decided_line(decision: &ObjectiveDecision) -> String {
    let _ = decision;
    String::new()
}

/// 「再評価: <鍵> <当たった条件>」（付記 A5）。
pub fn reevaluation_line(due: &DueReevaluation) -> String {
    let _ = due;
    String::new()
}

/// 受信箱の件の中の出来事 1 件（失敗した task、下書き 1 件、決定が名指す提案 1 件）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemOccurrence {
    /// 判断を引く案件（出来事の task の案件。CoS の thread の案件ではない: 統括 CoS の thread は案件を持たない）。
    pub project_id: String,
    pub occurrence: Occurrence,
}

/// 件と判断の照合の結果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemObjectives {
    /// 件の出来事が全部判断済みのときの、その判断（出来事の順、同じ判断は 1 回）。1 つでも判断の無い出来事があれば空
    /// （まとめて出る下書きの一部だけが判断済みの件を、その理由で閉じさせない）。
    pub decided: Vec<ObjectiveDecision>,
    /// 件の出来事が当たった、または件の出来事に答えていて期限の来た保留。
    pub due: Vec<DueReevaluation>,
}

/// 付記 A3 の純粋な部分: 件の出来事を、案件ごとの判断（書いた順）と照合する。
pub fn match_occurrences(
    occurrences: &[ItemOccurrence],
    decisions: &BTreeMap<String, Vec<ObjectiveDecision>>,
    now: OffsetDateTime,
) -> ItemObjectives {
    let _ = (occurrences, decisions, now);
    ItemObjectives::default()
}

/// 受信箱の件（`cos_inbox_items.source_kind`・`source_key`、または導出した件の種類と id）を、件の案件の判断と照合する。
pub fn item_objectives(
    store: &SqliteStore,
    source_kind: &str,
    source_key: &str,
    now: OffsetDateTime,
) -> Result<ItemObjectives, StoreError> {
    let _ = (store, source_kind, source_key, now);
    Ok(ItemObjectives::default())
}

/// 付記 A3: 受信箱の件の指紋。指紋を持つのは次の 3 種だけで、ほかの件・案件の無い task・読めない件は空（今までどおり
/// 判断済みにも再評価にもならない）。
///
/// - `failed`: task の最後の失敗の署名（証拠になる）。
/// - `draft_accept`: 下書きごとに、冪等キー、repo health の起票ならその finding の fingerprint（証拠になる）、worker の
///   run が宣言した後続なら `followup:`。案件計画の提案の下書きが混ざっても、指紋が無いので判断済みにならない側に倒れる。
/// - `decision`: 決定の問いが名指す提案（[`named_proposals`]）ごとに `proposal:`。
pub fn item_fingerprints(
    store: &SqliteStore,
    source_kind: &str,
    source_key: &str,
) -> Result<Vec<ItemOccurrence>, StoreError> {
    let _ = (store, source_kind, source_key);
    Ok(Vec::new())
}

/// 問いの文が名指す提案の指紋（出た順、重複なし）。決定的な文字列照合で、意味の解釈はしない:
/// 指紋そのもの（`proposal:<12 字>:p<番号>`）と、「提案 6」「提案 6・7」。「提案」の持ち主は直前の task id（先頭 12 字以上。
/// 「01M9XHZM5SNR の提案 6」）、無ければ決定を出した木の root。持ち主や番号を決められない書き方（「提案 4 の提案 1」
/// 「提案 3 件」）が 1 つでもあれば空（別の提案の判断で閉じさせない）。
fn named_proposals(question: &str, root: TaskId) -> Vec<String> {
    let _ = (question, root);
    Vec::new()
}

/// 付記 A6: この task の失敗・障害を新しい証拠として数える範囲。案件の id と、付記 A2 と同じ閉包（木の root と
/// `Event::Retried { from }`）にこの task を含む root。閉包は root から下るのと同じ規則を、task から上って辿る。
pub fn evidence_scopes(store: &SqliteStore, task: &Task) -> Result<BTreeSet<String>, StoreError> {
    let _ = (store, task);
    Ok(BTreeSet::new())
}

#[cfg(test)]
#[path = "objective_ledger/tests.rs"]
mod tests;
