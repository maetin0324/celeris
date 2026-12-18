//! ADR-0079 D7（Phase R1a）: 人への決定の要求の型と検証（純粋）。
//!
//! - [`DecisionSpec`]: 計画（`celeris.execution-plan/3` の `decisions`、unit の `decisions`）に書く形。
//! - [`DecisionRequest`]: daemon が id と path を付けた完全な形（`Event::DecisionRequested`、
//!   `decisions.json`、`docs/protocol/decision.schema.json`）。
//! - [`DecisionRow`]: 派生の表 `decisions`（migration 0031）の 1 行と、events からの畳み込み
//!   （[`DecisionRow::from_request`] / [`DecisionRow::apply_answer`] / [`DecisionRow::apply_withdrawal`]）。
//!   store の書き込み（`Event` と同じトランザクション）と replay の再構築がこの同じ関数を通る。
//! - [`DecisionRecord`]: 照合（戦略の承認・publish の署名）に使う行の key・問い・状態と最後の回答。
//!
//! 回答の流れ（API・MCP・受信箱・通知）は R3a。ここは型と形の検証だけ。

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::TaskId;

/// D7: `needed_before` で段階を指す接頭辞（`stage:<key>`）。
pub const NEEDED_BEFORE_STAGE_PREFIX: &str = "stage:";
/// D7: worker が自分の unit を止める決定の `needed_before`（worker が出すときだけ。R3a）。
pub const NEEDED_BEFORE_SELF: &str = "self";
/// D7: 選択肢の数の下限・上限。
pub const MIN_OPTIONS: usize = 2;
pub const MAX_OPTIONS: usize = 5;

/// D7: 後戻りの大きさ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CostOfReversal {
    Low,
    Medium,
    High,
}

/// D7: 選択肢 1 つ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionOption {
    /// `[a-z0-9-]{1,32}`。決定の中で一意。
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consequence: Option<String>,
}

/// D2 / D7: 計画に書く決定の形（`id` / `path` / `raised_by` / `status` は daemon が付ける）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionSpec {
    /// `[a-z0-9-]{1,32}`。計画の中で一意。
    pub key: String,
    pub question: String,
    /// 2..=5 件。
    pub options: Vec<DecisionOption>,
    /// `options` のどれかの key。
    pub recommended: String,
    pub cost_of_reversal: CostOfReversal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_note: Option<String>,
    /// 止める unit の key か `stage:<key>`。計画の `decisions` では 1 件以上（何を止めるかを書かせる）。
    /// unit に書いた `decisions` では省略でき、その unit が補われる（D2 の糖衣）。
    #[serde(default)]
    pub needed_before: Vec<String>,
}

/// D7: 決定の要求の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DecisionKind {
    /// 計画・worker が出す選択。
    Choice,
    /// daemon: compound な leaf を子 task にできない深さ（D4 (3)。R2a）。
    LeafTooLarge,
    /// daemon: 木の上限の超過（D3。R2a）。
    Limit,
    /// daemon: plan/3 の計画が 2 回不正（D9。R2b）。
    PlanInvalid,
}

impl DecisionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DecisionKind::Choice => "choice",
            DecisionKind::LeafTooLarge => "leaf_too_large",
            DecisionKind::Limit => "limit",
            DecisionKind::PlanInvalid => "plan_invalid",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "choice" => Some(DecisionKind::Choice),
            "leaf_too_large" => Some(DecisionKind::LeafTooLarge),
            "limit" => Some(DecisionKind::Limit),
            "plan_invalid" => Some(DecisionKind::PlanInvalid),
            _ => None,
        }
    }
}

/// D7: 決定の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DecisionStatus {
    Open,
    Answered,
    Withdrawn,
}

impl DecisionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            DecisionStatus::Open => "open",
            DecisionStatus::Answered => "answered",
            DecisionStatus::Withdrawn => "withdrawn",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "open" => Some(DecisionStatus::Open),
            "answered" => Some(DecisionStatus::Answered),
            "withdrawn" => Some(DecisionStatus::Withdrawn),
            _ => None,
        }
    }
}

/// D7: 決定を出した者の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DecisionOrigin {
    Planner,
    Worker,
    Daemon,
    /// 人が書いた計画（`PUT /tasks/{id}/execution-plan`、origin human）の `decisions`。
    Human,
}

/// D7: 木の中の位置の 1 段（root から出した節点まで）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionPathEntry {
    pub task_id: TaskId,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

/// D7: 決定を出した節点と run。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionRaisedBy {
    pub task_id: TaskId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    pub origin: DecisionOrigin,
}

/// D7: 回答（`Event::DecisionAnswered` の写し。R1a の明確化: 表の `json` に回答を残すため
/// `DecisionRequest.answer` に持つ）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionAnswer {
    pub option: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub by: String,
}

/// D7: 決定の要求（`docs/protocol/decision.schema.json`）。`id` と `path` は daemon が付ける
/// （LLM に書かせない）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionRequest {
    /// daemon が振る ULID（木の中で一意）。
    pub id: String,
    /// 出した者が付けた key（計画・run の中で一意）。
    pub key: String,
    pub kind: DecisionKind,
    pub question: String,
    pub options: Vec<DecisionOption>,
    pub recommended: String,
    pub cost_of_reversal: CostOfReversal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_note: Option<String>,
    /// `<unit key>` | `stage:<key>` | `self`。
    pub needed_before: Vec<String>,
    /// root から出した節点まで。
    pub path: Vec<DecisionPathEntry>,
    pub raised_by: DecisionRaisedBy,
    pub status: DecisionStatus,
    /// 回答（`status = answered` のときだけ）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<DecisionAnswer>,
    /// 取り下げの理由（`status = withdrawn` のときだけ）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawn_reason: Option<String>,
}

impl DecisionRequest {
    /// 木の root（`path` の先頭。空なら出した節点）。
    pub fn root_id(&self) -> TaskId {
        self.path
            .first()
            .map(|p| p.task_id)
            .unwrap_or(self.raised_by.task_id)
    }
}

/// 生成したスキーマ（`docs/protocol/decision.schema.json`。`UPDATE_SCHEMA=1` で再生成）。
pub fn schema_value() -> serde_json::Value {
    let schema = schemars::schema_for!(DecisionRequest);
    serde_json::to_value(schema).unwrap_or(serde_json::Value::Null)
}

/// D7: 決定の形の検査の失敗。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecisionShapeError {
    InvalidKey { key: String },
    EmptyQuestion { key: String },
    OptionCount { key: String, count: usize },
    InvalidOptionKey { key: String, option: String },
    DuplicateOptionKey { key: String, option: String },
    UnknownRecommended { key: String, recommended: String },
    NoNeededBefore { key: String },
}

impl std::fmt::Display for DecisionShapeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecisionShapeError::InvalidKey { key } => {
                write!(
                    f,
                    "invalid decision key: {key:?} (must match [a-z0-9-]{{1,32}})"
                )
            }
            DecisionShapeError::EmptyQuestion { key } => {
                write!(f, "decision {key}: question must not be empty")
            }
            DecisionShapeError::OptionCount { key, count } => write!(
                f,
                "decision {key}: options must have {MIN_OPTIONS}..={MAX_OPTIONS} entries, found {count}"
            ),
            DecisionShapeError::InvalidOptionKey { key, option } => write!(
                f,
                "decision {key}: invalid option key {option:?} (must match [a-z0-9-]{{1,32}})"
            ),
            DecisionShapeError::DuplicateOptionKey { key, option } => {
                write!(f, "decision {key}: duplicate option key {option}")
            }
            DecisionShapeError::UnknownRecommended { key, recommended } => write!(
                f,
                "decision {key}: recommended {recommended:?} is not one of the options"
            ),
            DecisionShapeError::NoNeededBefore { key } => write!(
                f,
                "decision {key}: needed_before must not be empty (name the unit or stage:<key> it blocks)"
            ),
        }
    }
}

/// `[a-z0-9-]{1,32}`（計画の key と同じ規則）。
pub fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 32
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// D7: 決定の形の検査（key・問い・選択肢 2..=5・選択肢の key・推奨・`needed_before` が空でない）。
/// `needed_before` の指す先が計画にあるかは呼び出し側（計画の検証）が見る。
pub fn validate_shape(spec: &DecisionSpec) -> Vec<DecisionShapeError> {
    let mut errors = Vec::new();
    let key = spec.key.clone();
    if !valid_key(&spec.key) {
        errors.push(DecisionShapeError::InvalidKey { key: key.clone() });
    }
    if spec.question.trim().is_empty() {
        errors.push(DecisionShapeError::EmptyQuestion { key: key.clone() });
    }
    if !(MIN_OPTIONS..=MAX_OPTIONS).contains(&spec.options.len()) {
        errors.push(DecisionShapeError::OptionCount {
            key: key.clone(),
            count: spec.options.len(),
        });
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for o in &spec.options {
        if !valid_key(&o.key) {
            errors.push(DecisionShapeError::InvalidOptionKey {
                key: key.clone(),
                option: o.key.clone(),
            });
        } else if !seen.insert(o.key.as_str()) {
            errors.push(DecisionShapeError::DuplicateOptionKey {
                key: key.clone(),
                option: o.key.clone(),
            });
        }
    }
    if !spec.options.iter().any(|o| o.key == spec.recommended) {
        errors.push(DecisionShapeError::UnknownRecommended {
            key: key.clone(),
            recommended: spec.recommended.clone(),
        });
    }
    if spec.needed_before.is_empty() {
        errors.push(DecisionShapeError::NoNeededBefore { key });
    }
    errors
}

/// D15: 派生の表 `decisions` の 1 行（`json` は [`DecisionRequest`] 全体）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionRow {
    pub id: String,
    pub root_id: TaskId,
    /// 決定を出した節点（`Event::DecisionRequested` を積んだ task）。
    pub task_id: TaskId,
    pub key: String,
    pub kind: DecisionKind,
    pub status: DecisionStatus,
    pub needed_before: Vec<String>,
    pub request: DecisionRequest,
    /// `DecisionRequested` の event の ts。
    pub created_at: String,
    /// `DecisionAnswered` の event の ts（最後の回答。revise〈R3a〉は上書き）。
    pub answered_at: Option<String>,
}

impl DecisionRow {
    /// `Event::DecisionRequested` から行を作る（`task_id` = その event を積んだ task、`ts` = event の ts）。
    pub fn from_request(task_id: TaskId, request: &DecisionRequest, ts: &str) -> Self {
        DecisionRow {
            id: request.id.clone(),
            root_id: request.root_id(),
            task_id,
            key: request.key.clone(),
            kind: request.kind,
            status: request.status,
            needed_before: request.needed_before.clone(),
            request: request.clone(),
            created_at: ts.to_string(),
            answered_at: None,
        }
    }

    /// 最後の `DecisionAnswered` の `(option, by)`。[`DecisionRow::apply_answer`] が event と同じトランザクションで
    /// 行に写した回答を読む（revise の回答は上書き。取り下げの後も残る）。最後の回答を引く唯一の照会。
    pub fn last_answer(&self) -> Option<(String, String)> {
        self.request
            .answer
            .as_ref()
            .map(|a| (a.option.clone(), a.by.clone()))
    }

    /// `Event::DecisionAnswered` を当てる。
    pub fn apply_answer(&mut self, option: &str, note: Option<&str>, by: &str, ts: &str) {
        self.status = DecisionStatus::Answered;
        self.request.status = DecisionStatus::Answered;
        self.request.answer = Some(DecisionAnswer {
            option: option.to_string(),
            note: note.map(str::to_string),
            by: by.to_string(),
        });
        self.request.withdrawn_reason = None;
        self.answered_at = Some(ts.to_string());
    }

    /// `Event::DecisionWithdrawn` を当てる。
    pub fn apply_withdrawal(&mut self, reason: &str) {
        self.status = DecisionStatus::Withdrawn;
        self.request.status = DecisionStatus::Withdrawn;
        self.request.withdrawn_reason = Some(reason.to_string());
    }
}

/// 照合に使う決定（決定の行の key・問い・状態と、最後の回答）。戦略の承認（`strategy-approve-v<n>`、
/// `task_core::strategy`）と publish の署名（`publish-signoff-v<n>`、`task_core::publish`）が同じ型を使う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionRecord {
    pub key: String,
    pub question: String,
    pub status: DecisionStatus,
    /// 最後の回答の `(option, by)`（[`DecisionRow::last_answer`]）。
    pub last_answer: Option<(String, String)>,
}

impl DecisionRecord {
    pub fn from_row(row: &DecisionRow) -> Self {
        DecisionRecord {
            key: row.key.clone(),
            question: row.request.question.clone(),
            status: row.status,
            last_answer: row.last_answer(),
        }
    }
}

// ---------------------------------------------------------------------------
// ADR-0079 D7（Phase R3a）: 回答の検証・回答の効き目（選択肢 → 効き目の表）・注入の固定の書式・
// worker が出す決定の検証と束ね。すべて純粋関数（LLM なし）。
// ---------------------------------------------------------------------------

/// D7: 回答を入力に入れる節の見出し（子 task の `objective` の末尾と leaf の前置きで同じ）。
pub const DECISIONS_HEADING: &str = "## 人の決定（ADR-0079 D7）";

/// ADR 2026-12-09-worker-decision-reask D3: WorkUnit が答えを待っている決定を leaf の前置きに出す節の見出し。
pub const PENDING_DECISIONS_HEADING: &str = "## 答えを待っている決定（ADR 2026-12-09）";

/// R3a: 自由記述の回答（`choice` の決定で `option` を省いたとき）の `DecisionAnswer.option`。
pub const FREE_TEXT_OPTION: &str = "other";
/// R3a: 回答の `note` の上限（文字数。`task_ops::regate::NOTE_MAX_CHARS` と同じ）。
pub const ANSWER_NOTE_MAX_CHARS: usize = 2000;
/// R3a: worker の決定を束ねた決定の key（衝突すれば `bundle-2`, `bundle-3`, …）。
pub const BUNDLE_KEY: &str = "bundle";
/// R3a: 束ねた決定の選択肢。
pub const BUNDLE_OPTION_RECOMMENDED: &str = "all-recommended";
pub const BUNDLE_OPTION_NOTE: &str = "see-note";
/// ADR 2026-11-18-rejected-worker-decisions-reach-human D1: 受け付けられなかった worker の決定の要求をまとめた決定の
/// key（衝突すれば `rejected-2`, `rejected-3`, …）。選択肢は束ねと同じ key（[`BUNDLE_OPTION_RECOMMENDED`] /
/// [`BUNDLE_OPTION_NOTE`]）。
pub const REJECTED_KEY: &str = "rejected";

/// R3a: 回答（または人の取り下げ）が daemon に対して持つ効き目。**決定の種類と選択肢の key だけから決まる**
/// （[`answer_effect`]。ADR-0079 付記「R3a 実装時の逸脱・明確化」の表）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DecisionEffect {
    /// 待っていた unit（`needs_decisions` / `needed_before`）を再評価して進める。`self` の決定なら節点の
    /// 止めが外れる。
    Resume,
    /// 止めた unit を進める。run 時の木の上限（`needed_before: [self]` の `limit:*`）なら、その上限に
    /// 1 回分の余裕を足す（`task_core::tree::limit_allowance_step`）。
    RaiseOnce,
    /// 決定を出した節点の replan を依頼する（止めた unit は replan が置き換えるまで止めたまま）。
    /// `plan_invalid` では planner をもう一度起こし、人の note を planner に渡す。
    Replan,
    /// `plan_invalid`: 分けずに 1 run（atomic）で試す。
    Atomic,
    /// 止めた unit を取り下げる（`cancelled`）。`needed_before: [self]` なら決定を出した節点を中止する。
    Withdraw,
}

impl DecisionEffect {
    pub fn as_str(self) -> &'static str {
        match self {
            DecisionEffect::Resume => "resume",
            DecisionEffect::RaiseOnce => "raise_once",
            DecisionEffect::Replan => "replan",
            DecisionEffect::Atomic => "atomic",
            DecisionEffect::Withdraw => "withdraw",
        }
    }
}

/// R3a: 選択肢 → 効き目の表（決定的）。`choice`（計画・worker・束ね）はどの選択肢でも `Resume`
/// （答えが何であれ、待っていた unit に答えを渡して進める）。daemon の決定は選択肢の key で決まる:
///
/// | kind | option | effect |
/// |---|---|---|
/// | choice | （すべて・自由記述） | Resume |
/// | leaf_too_large | run-as-leaf | Resume |
/// | leaf_too_large / limit | replan | Replan |
/// | leaf_too_large / limit | withdraw | Withdraw |
/// | limit | raise-once | RaiseOnce |
/// | plan_invalid | replan（R2b の human-plan も同じ） | Replan |
/// | plan_invalid | atomic | Atomic |
/// | plan_invalid | cancel（withdraw も同じ） | Withdraw |
pub fn answer_effect(kind: DecisionKind, option: &str) -> DecisionEffect {
    match (kind, option) {
        (DecisionKind::Choice, _) => DecisionEffect::Resume,
        (DecisionKind::Limit, "raise-once") => DecisionEffect::RaiseOnce,
        (
            DecisionKind::LeafTooLarge | DecisionKind::Limit | DecisionKind::PlanInvalid,
            "replan",
        )
        | (DecisionKind::PlanInvalid, "human-plan") => DecisionEffect::Replan,
        (DecisionKind::PlanInvalid, "atomic") => DecisionEffect::Atomic,
        (
            DecisionKind::LeafTooLarge | DecisionKind::Limit | DecisionKind::PlanInvalid,
            "withdraw" | "cancel",
        ) => DecisionEffect::Withdraw,
        // run-as-leaf と、表に無い key（検証で入らない）は待っていたものを進めるだけ。
        _ => DecisionEffect::Resume,
    }
}

/// R3a: 回答の検証の失敗（API は 422）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerError {
    UnknownOption {
        option: String,
        allowed: Vec<String>,
    },
    OptionRequired {
        allowed: Vec<String>,
    },
    NoteTooLong {
        max: usize,
    },
}

impl std::fmt::Display for AnswerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AnswerError::UnknownOption { option, allowed } => write!(
                f,
                "option: {option:?} is not one of the decision's options ({})",
                allowed.join(", ")
            ),
            AnswerError::OptionRequired { allowed } => write!(
                f,
                "option: required (one of {}); a free-text answer (note only) is accepted for kind=choice only",
                allowed.join(", ")
            ),
            AnswerError::NoteTooLong { max } => {
                write!(f, "note: must be at most {max} characters")
            }
        }
    }
}

/// R3a: 回答を検証し、記録する `option` を返す。`option` は決定の `options` のどれか。省いたときは
/// **`kind = choice` で `note` が空でないときだけ**自由記述の回答（[`FREE_TEXT_OPTION`]）として受け付ける
/// （daemon の決定は効き目が選択肢で決まるので省けない）。`note` は 2,000 文字まで。
pub fn validate_answer(
    request: &DecisionRequest,
    option: Option<&str>,
    note: Option<&str>,
) -> Result<String, AnswerError> {
    let allowed: Vec<String> = request.options.iter().map(|o| o.key.clone()).collect();
    if let Some(n) = note
        && n.trim().chars().count() > ANSWER_NOTE_MAX_CHARS
    {
        return Err(AnswerError::NoteTooLong {
            max: ANSWER_NOTE_MAX_CHARS,
        });
    }
    match option.map(str::trim).filter(|o| !o.is_empty()) {
        Some(o) => {
            if allowed.iter().any(|a| a == o) {
                Ok(o.to_string())
            } else {
                Err(AnswerError::UnknownOption {
                    option: o.to_string(),
                    allowed,
                })
            }
        }
        None => {
            let has_note = note.is_some_and(|n| !n.trim().is_empty());
            if request.kind == DecisionKind::Choice && has_note {
                Ok(FREE_TEXT_OPTION.to_string())
            } else {
                Err(AnswerError::OptionRequired { allowed })
            }
        }
    }
}

/// R3a: 回答を依存する仕事の入力に入れる固定の書式（D7）。子 task の `objective` の末尾と leaf の前置きの
/// 「人の決定」節の両方がこの 1 行を使う: `- <key> <question>: <label>（推奨どおり | 推奨と異なる） — <note>`。
/// 回答が無ければ `None`。
pub fn answer_line(request: &DecisionRequest) -> Option<String> {
    let answer = request.answer.as_ref()?;
    let label = if answer.option == FREE_TEXT_OPTION
        && !request.options.iter().any(|o| o.key == FREE_TEXT_OPTION)
    {
        "自由記述".to_string()
    } else {
        request
            .options
            .iter()
            .find(|o| o.key == answer.option)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| answer.option.clone())
    };
    let agreement = if answer.option == request.recommended {
        "推奨どおり"
    } else {
        "推奨と異なる"
    };
    let mut out = format!(
        "- {} {}: {label}（{agreement}）",
        request.key, request.question
    );
    if let Some(note) = answer.note.as_deref().filter(|n| !n.trim().is_empty()) {
        out.push_str(&format!(" — {}", note.trim()));
    }
    Some(out)
}

/// R3a: worker（`result.json` の `decisions`）が出した決定を検証した結果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkerDecisionBatch {
    /// 記録する決定（`needed_before` の `self` は、leaf の run なら leaf の key に書き換え済み）。上限を
    /// 超えた分は最後の 1 件（key [`BUNDLE_KEY`]）に束ねてある。
    pub accepted: Vec<DecisionSpec>,
    /// 捨てた要素と理由（人に見える進行の 1 行にする）。
    pub rejected: Vec<String>,
    /// 束ねた決定の元の key（束ねなければ空）。
    pub bundled: Vec<String>,
    /// ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D4: 指す物の検査（`verify`。戦略の承認の
    /// 要求の文書の検査）だけで受け付けなかった要求の理由。決定にせず（`escalated` に入れない）、要求を出した書き手の
    /// 次の run に返す（task-dispatch の `run_settlement` が retry にし、上限を使い切れば人に聞く。D7・D8）。形・指す先・key の
    /// 誤りは今どおり `rejected` と `escalated`。
    pub returned: Vec<String>,
    /// 付記 2026-12-15（pivot-fix7）D1: 検査が返した正規の問い（[`RequestCheck::question`]）に替えて受け付けた要求の
    /// key と worker の元の問いの全文（進行の 1 行に残す。決定の問いは替えた後の文）。
    pub rewritten: Vec<(String, String)>,
    /// ADR 2026-11-18-rejected-worker-decisions-reach-human D1: 受け付けられなかった要求を 1 件にまとめた決定
    /// （key [`REJECTED_KEY`]、`needed_before` は `self`〈leaf の run なら leaf の key〉）。人に出すものが無ければ `None`
    /// （拒否が無い・key の重複が同じ問いの読み直しだけ・同じ問いのまとめが記録済み。D3）。上限 `cap` は数えない。
    pub escalated: Option<DecisionSpec>,
    /// ADR 2026-12-09-worker-decision-reask D4: run の unit が答えを待っている決定（`waiting`）を key と問いを変えずに
    /// 書いた要求の key。新しい決定にはせず、要求を出した仕事をその答えまで止める（`rejected` には入れない）。
    pub waits: Vec<String>,
}

impl WorkerDecisionBatch {
    /// 記録する決定: 受け付けた決定（束ねを含む）と、受け付けなかった要求のまとめ（D1）。
    pub fn recorded(&self) -> impl Iterator<Item = &DecisionSpec> {
        self.accepted.iter().chain(self.escalated.iter())
    }

    /// 要求を出した仕事（leaf の run なら `self_key`、atomic の run なら節点）を答えまで止めるか: 記録する決定の
    /// `needed_before` にそれがある（`self`）か、答えを待っている決定の出し直し（`waits`。ADR 2026-12-09-worker-decision-reask
    /// D4）がある。
    pub fn holds_self(&self, self_key: Option<&str>) -> bool {
        let target = self_key.unwrap_or(NEEDED_BEFORE_SELF);
        !self.waits.is_empty()
            || self
                .recorded()
                .any(|d| d.needed_before.iter().any(|n| n == target))
    }

    /// ADR 2026-12-09-worker-decision-reask D5: 出し直しを受け取った旨の進行の 1 行（`waits` の key ごと）。
    pub fn wait_notes(&self, self_key: Option<&str>) -> Vec<String> {
        let unit = self_key.unwrap_or(NEEDED_BEFORE_SELF);
        self.waits
            .iter()
            .map(|key| {
                format!(
                    "worker が答えを待っている決定 {key} を出し直したので、新しい決定は記録せず、WorkUnit {unit} をその答えまで止めます（ADR 2026-12-09-worker-decision-reask）"
                )
            })
            .collect()
    }

    /// run の進行の 1 行（人に見える）: 受け付けなかった要求・書き手に返した要求（付記 2026-12-11（pivot-fix4）D4）・
    /// 問いを替えて受け付けた要求と元の問い（付記 2026-12-15（pivot-fix7）D1）・上限 `cap` を超えて束ねた旨。
    pub fn progress_lines(&self, cap: usize) -> Vec<String> {
        let rejected = (self.rejected.iter())
            .map(|r| format!("worker の決定の要求を記録できませんでした（ADR-0079 D7）: {r}"));
        let returned = (self.returned.iter()).map(|r| returned_text(r));
        let rewritten = (self.rewritten.iter()).map(|(key, original)| {
            format!("{REWRITTEN_PREFIX}: {key}。worker の元の問い: {original}")
        });
        let bundled = (!self.bundled.is_empty()).then(|| {
            format!(
                "未回答の決定の上限（残り {cap} 件）を超えたので、worker の決定 {} を 1 件にまとめました（ADR-0079 D7）",
                self.bundled.join(", ")
            )
        });
        rejected
            .chain(returned)
            .chain(rewritten)
            .chain(bundled)
            .collect()
    }
}

/// 付記 2026-12-15（pivot-fix7）D1: 問いを替えて受け付けた要求の進行の 1 行の頭（後に「: <key>。worker の元の問い: …」）。
pub const REWRITTEN_PREFIX: &str = "worker の決定の要求の問いを、検査した文書から Celeris が組み立てた問いに替えて開きました（付記 2026-12-15（pivot-fix7）D1）";

/// 付記 2026-12-15（pivot-fix7）D1: worker の要求の指す物の検査（[`prepare_worker_decisions_verified`] の `check`）。
/// 呼び出し側（task-ops の `strategy_approval_check`）が実装する。
pub trait RequestCheck {
    /// 要求を開く問い: 指す物から一意に決まる正規の文があればそれ、無ければ `None`（worker の問いのまま）。問いの文だけから
    /// 決め、file を読まない（同じ `result.json` の読み直しの照合もこの文で比べる）。[`RequestCheck::verify`] を通った要求だけに使う。
    fn question(&self, spec: &DecisionSpec) -> Option<String>;
    /// 要求の指す物を照らす。`Err(理由)` の要求は決定にせず書き手に返す（付記 2026-12-11（pivot-fix4）D4）。
    fn verify(&mut self, spec: &DecisionSpec) -> Result<(), String>;
}

/// 付記 2026-12-11（pivot-fix4）D4: 書き手に返した承認の要求の進行の 1 行と outcome の文の頭（後に「。理由: …」が続く）。
pub const RETURNED_PREFIX: &str = "戦略の文書の検査で承認の要求を受け付けず、決定にせず書き手の次の run に返しました（付記 2026-12-11（pivot-fix4）D4。出す前に `celerisctl strategy check <file>` で直す）";

/// 返した文の書式（[`RETURNED_PREFIX`] と理由）。書く側と読み戻し（[`returned_reasons`]）がこの 1 つを使う。
fn returned_text(reasons: &str) -> String {
    format!("{RETURNED_PREFIX}。理由: {reasons}")
}

/// 付記 2026-12-11（pivot-fix4）D4・D7: 書き手に返した承認の要求（`WorkerDecisionBatch::returned`）を run の outcome に足す文
/// （[`RETURNED_PREFIX`] と理由）。atomic の run（task-dispatch の `run_settlement::settle_task_run_decisions`、D8）と leaf の
/// run（task-dispatch の `run_settlement::return_to_writer`、D7）が同じ文を使う。返した要求が無ければ `None`。
pub fn returned_outcome(returned: &[String]) -> Option<String> {
    (!returned.is_empty()).then(|| returned_text(&returned.join("; ")))
}

/// 付記 2026-12-16（pivot-fix8）D2: [`returned_outcome`] の逆。run の outcome の文（前に retry の文が付いてもよい）から、書き手に
/// 返した理由（複数なら `; ` 区切りのまま全部）を返す。返した文が無ければ `None`。返した文を解く関数はこの 1 つだけにする。
pub fn returned_reasons(outcome: &str) -> Option<&str> {
    let (_, reasons) = outcome.split_once(&returned_text(""))?;
    Some(reasons)
}

/// ADR 2026-11-18-rejected-worker-decisions-reach-human D1: 受け付けなかった要求 1 件（まとめの問いの 1 行の材料）。
struct RejectedRequest {
    /// 元の要求の 1 行（読めた要求は [`spec_summary`]、読めなかった要素は位置 `#n`、配列でない欄は `#field`）。
    summary: String,
    reason: String,
    /// 読めた要求の後戻りの大きさ（読めなければ `None` = 分からない）。
    cost: Option<CostOfReversal>,
}

/// R3a: worker の決定を検証する（形・`needed_before` の指す先・key の重複）。`field` は `result.json` の `decisions` の
/// 欄の値（[`worker_decisions_from_json`]）: 配列なら要素を読み、`null` なら何もしない。配列でない値（object・文字列・
/// 数・真偽値）は、決定 1 件の形の object でも受け付けず、受け付けなかった要求 1 件（位置 `#field`）にする
/// （ADR 2026-11-21-worker-decisions-fail-closed D2）。`self_key` は leaf（WU）の run
/// ならその key（`self` をこれに書き換える）、atomic の run なら `None`（`self` のまま = 節点を止める）。
/// `units` / `stages` は計画の unit と段階の key（atomic なら空: `self` 以外は指せない）。`taken` は
/// この節点で既に使われている決定の key とその問い。`cap` は新しく開ける決定の数（D3 の `max_open_decisions`
/// の残り）: 超えれば先頭 `cap − 1` 件を残し、残りを 1 件の決定に束ねる（`cap = 0` でも 1 件には束ねる）。
/// 受け付けなかった要求は `rejected`（進行の 1 行の理由）に入れ、人に出すものを 1 件の決定 `escalated` にまとめる
/// （ADR 2026-11-18-rejected-worker-decisions-reach-human）。`waiting` は run の unit が答えを待っている決定の key
/// （`task_ops::decision::hold::waiting_decisions`。atomic の run は空）: その key を `taken` と同じ問いで書いた要求は
/// `waits` に入れる（ADR 2026-12-09-worker-decision-reask D4）。`verify` は形・指す先・key の検査を通った要求ごとに呼び出し側が
/// 要求の指す物を照らす（ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-10（unit pivot-fix2）: 戦略の承認の要求の
/// 文書の検査）。`Err(理由)` の要求は決定にせず `returned` に入れる（付記 2026-12-11（pivot-fix4）D4: 書き手に返す）。
/// 通った要求は `check` の正規の問いがあればその文で開き、元の問いを `rewritten` に残す（付記 2026-12-15（pivot-fix7）D1）。
#[allow(clippy::too_many_arguments)]
pub fn prepare_worker_decisions_verified(
    field: &serde_json::Value,
    self_key: Option<&str>,
    units: &BTreeSet<String>,
    stages: &BTreeSet<String>,
    taken: &BTreeMap<String, String>,
    waiting: &BTreeSet<String>,
    cap: usize,
    mut check: impl RequestCheck,
) -> WorkerDecisionBatch {
    let mut out = WorkerDecisionBatch::default();
    // key → 問い（記録済みと、この run で受け付けたもの）。
    let mut used: BTreeMap<String, String> = taken.clone();
    let mut lost: Vec<RejectedRequest> = Vec::new();
    let raw: &[serde_json::Value] = match field {
        serde_json::Value::Array(items) => items,
        serde_json::Value::Null => &[],
        other => {
            let reason = format!(
                "decisions must be an array of decision objects (got {})",
                json_type(other)
            );
            lost.push(RejectedRequest {
                summary: raw_summary("#field", other),
                reason: reason.clone(),
                cost: None,
            });
            out.rejected.push(reason);
            &[]
        }
    };
    for (i, item) in raw.iter().enumerate() {
        let mut spec: DecisionSpec = match serde_json::from_value(item.clone()) {
            Ok(s) => s,
            Err(e) => {
                let reason = format!("decision #{}: {e}", i + 1);
                lost.push(RejectedRequest {
                    summary: raw_summary(&format!("#{}", i + 1), item),
                    reason: reason.clone(),
                    cost: None,
                });
                out.rejected.push(reason);
                continue;
            }
        };
        let errors = validate_shape(&spec);
        if !errors.is_empty() {
            let reason = errors
                .iter()
                .map(|e| e.to_string())
                .collect::<Vec<_>>()
                .join("; ");
            lost.push(RejectedRequest {
                summary: spec_summary(&spec),
                reason: reason.clone(),
                cost: Some(spec.cost_of_reversal),
            });
            out.rejected.push(reason);
            continue;
        }
        let asked = check.question(&spec);
        if let Some(question) = used.get(&spec.key) {
            // ADR 2026-12-09-worker-decision-reask D4: 答えを待っている決定の出し直し（key と問いが同じ）は、その答えを待つ。
            // 付記 2026-12-15（pivot-fix7）D1: 記録済みの問いは正規の文なので、正規の文で比べる。
            if *question == *asked.as_ref().unwrap_or(&spec.question) && waiting.contains(&spec.key)
            {
                if !out.waits.contains(&spec.key) {
                    out.waits.push(spec.key.clone());
                }
                continue;
            }
            let reason = format!(
                "decision {}: the key is already used on this node",
                spec.key
            );
            // D3: 同じ key・同じ問いは同じ要求の読み直し（記録済み）。問いが違えば別の要求なので人に出す。
            // 付記 2026-12-15（pivot-fix7）D1: 記録済みの問いは正規の文なので、正規の文で比べる。
            if *question != *asked.as_ref().unwrap_or(&spec.question) {
                lost.push(RejectedRequest {
                    summary: spec_summary(&spec),
                    reason: reason.clone(),
                    cost: Some(spec.cost_of_reversal),
                });
            }
            out.rejected.push(reason);
            continue;
        }
        let mut targets: Vec<String> = Vec::new();
        let mut bad: Option<String> = None;
        for n in &spec.needed_before {
            let resolved = if n == NEEDED_BEFORE_SELF {
                self_key.unwrap_or(NEEDED_BEFORE_SELF).to_string()
            } else if let Some(stage) = n.strip_prefix(NEEDED_BEFORE_STAGE_PREFIX) {
                if !stages.contains(stage) {
                    bad = Some(format!("unknown stage {stage:?}"));
                    break;
                }
                n.clone()
            } else {
                if !units.contains(n) {
                    bad = Some(format!("unknown unit {n:?}"));
                    break;
                }
                n.clone()
            };
            if !targets.contains(&resolved) {
                targets.push(resolved);
            }
        }
        if let Some(why) = bad {
            let reason = format!(
                "decision {}: needed_before names an {why} (use self, a unit key of the plan or stage:<key>)",
                spec.key
            );
            lost.push(RejectedRequest {
                summary: spec_summary(&spec),
                reason: reason.clone(),
                cost: Some(spec.cost_of_reversal),
            });
            out.rejected.push(reason);
            continue;
        }
        if let Err(why) = check.verify(&spec) {
            out.returned.push(format!("decision {}: {why}", spec.key));
            continue;
        }
        if let Some(question) = asked.filter(|q| *q != spec.question) {
            let original = std::mem::replace(&mut spec.question, question);
            out.rewritten.push((spec.key.clone(), original));
        }
        spec.needed_before = targets;
        used.insert(spec.key.clone(), spec.question.clone());
        out.accepted.push(spec);
    }
    if out.accepted.len() > cap {
        let keep = cap.saturating_sub(1);
        let rest: Vec<DecisionSpec> = out.accepted.split_off(keep);
        if rest.len() == 1 {
            out.accepted.extend(rest);
        } else {
            let key = free_key(BUNDLE_KEY, &used);
            out.bundled = rest.iter().map(|d| d.key.clone()).collect();
            let bundle = bundle_decisions(&key, &rest, cap);
            used.insert(bundle.key.clone(), bundle.question.clone());
            out.accepted.push(bundle);
        }
    }
    if !lost.is_empty() {
        let key = free_key(REJECTED_KEY, &used);
        let target = self_key.unwrap_or(NEEDED_BEFORE_SELF);
        let escalated = rejected_decision(&key, &lost, target);
        // D3: 同じ問いのまとめがこの節点に記録済みなら（古い `result.json` の読み直し）出し直さない。
        if !taken.values().any(|q| *q == escalated.question) {
            out.escalated = Some(escalated);
        }
    }
    out
}

/// R3a: 節点 `task` の worker の要求で新しく開ける決定の数（[`prepare_worker_decisions_verified`] の `cap`）。`rows` は
/// 木の決定の行で、節点の未回答の残り（`per_plan` から節点の未回答を引く）と木の未回答の残り（`per_tree` から木の
/// 未回答を引く）の小さい方（ADR-0079 D7。dispatcher の `worker_decisions` から移した同じ計算）。
pub fn open_decision_room(
    rows: &[DecisionRow],
    task: TaskId,
    per_plan: usize,
    per_tree: usize,
) -> usize {
    let open = rows.iter().filter(|r| r.status == DecisionStatus::Open);
    let open_node = open.clone().filter(|r| r.task_id == task).count();
    per_plan
        .saturating_sub(open_node)
        .min(per_tree.saturating_sub(open.count()))
}

/// 照らす物の無い検査（全て通し、問いを替えない）。
#[cfg(test)]
struct Unchecked;

#[cfg(test)]
impl RequestCheck for Unchecked {
    fn question(&self, _: &DecisionSpec) -> Option<String> {
        None
    }
    fn verify(&mut self, _: &DecisionSpec) -> Result<(), String> {
        Ok(())
    }
}

/// 照らす物の無い要求の検証（`check` が全て通す [`prepare_worker_decisions_verified`]）。形・指す先・key・上限の
/// 規則の単体試験の入口。
#[cfg(test)]
fn prepare_worker_decisions(
    field: &serde_json::Value,
    self_key: Option<&str>,
    units: &BTreeSet<String>,
    stages: &BTreeSet<String>,
    taken: &BTreeMap<String, String>,
    waiting: &BTreeSet<String>,
    cap: usize,
) -> WorkerDecisionBatch {
    prepare_worker_decisions_verified(
        field, self_key, units, stages, taken, waiting, cap, Unchecked,
    )
}

/// `base`、衝突すれば `base-2`, `base-3`, … のうち `used` に無い最初の key。
fn free_key(base: &str, used: &BTreeMap<String, String>) -> String {
    let mut key = base.to_string();
    let mut n = 2;
    while used.contains_key(&key) {
        key = format!("{base}-{n}");
        n += 1;
    }
    key
}

/// 決定 1 件の 1 行の要約（`<key> <問い>（選択肢: <key>=<label> / …。推奨: <label>）`）。束ねと拒否のまとめの問いが使う。
fn spec_summary(d: &DecisionSpec) -> String {
    summary_line(&d.key, &d.question, &d.options, &d.recommended)
}

/// ADR 2026-12-09-worker-decision-reask D3: WorkUnit が答えを待っている決定の前置きの 1 行
/// （`- <key> <問い>（選択肢: <key>=<label> / …。推奨: <label>）`。束ね・拒否のまとめと同じ要約）。
pub fn pending_line(request: &DecisionRequest) -> String {
    format!(
        "- {}",
        summary_line(
            &request.key,
            &request.question,
            &request.options,
            &request.recommended
        )
    )
}

/// 決定の key・問い・選択肢・推奨の 1 行の要約（[`spec_summary`] と [`pending_line`] が共有する書式）。
fn summary_line(
    key: &str,
    question: &str,
    options: &[DecisionOption],
    recommended: &str,
) -> String {
    let recommended = options
        .iter()
        .find(|o| o.key == recommended)
        .map(|o| o.label.as_str())
        .unwrap_or(recommended);
    let options = options
        .iter()
        .map(|o| format!("{}={}", o.key, o.label))
        .collect::<Vec<_>>()
        .join(" / ");
    format!("{key} {question}（選択肢: {options}。推奨: {recommended}）")
}

/// 読めなかった要求の 1 行の要約（位置〈要素は `#n`、配列でない欄は `#field`〉と、読めれば文字列の `key` と `question`）。
fn raw_summary(position: &str, item: &serde_json::Value) -> String {
    let mut out = position.to_string();
    for field in ["key", "question"] {
        if let Some(v) = item.get(field).and_then(|v| v.as_str()) {
            out.push(' ');
            out.push_str(v);
        }
    }
    out
}

/// JSON の値の型の名前（配列でない `decisions` の欄の拒否の理由）。
fn json_type(value: &serde_json::Value) -> &'static str {
    match value {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "boolean",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}

/// 後戻りの大きさの大きい方。
fn max_cost(a: CostOfReversal, b: CostOfReversal) -> CostOfReversal {
    match (a, b) {
        (_, CostOfReversal::High) | (CostOfReversal::High, _) => CostOfReversal::High,
        (_, CostOfReversal::Medium) | (CostOfReversal::Medium, _) => CostOfReversal::Medium,
        _ => CostOfReversal::Low,
    }
}

/// ADR 2026-11-18-rejected-worker-decisions-reach-human D1: 受け付けなかった要求を 1 件の `choice` にまとめる。問いに
/// 各要求の要約と拒否の理由を列挙し、選択肢は束ねと同じ、`needed_before` は `target`（要求を出した仕事そのもの）、
/// 後戻りは読めた要求の最大（読めない要求があれば `high`）。
fn rejected_decision(key: &str, lost: &[RejectedRequest], target: &str) -> DecisionSpec {
    let mut question = format!(
        "worker が出した決定の要求 {} 件を受け付けられなかったため、この仕事を答えが出るまで止めました。答えは次の run の前置きに入ります。note に各問いへの答えを書くか、推奨どおりに進めてください。",
        lost.len()
    );
    let mut cost = CostOfReversal::Low;
    for (i, r) in lost.iter().enumerate() {
        question.push_str(&format!(
            "\n{}) {}。受け付けなかった理由: {}",
            i + 1,
            r.summary,
            r.reason
        ));
        cost = max_cost(cost, r.cost.unwrap_or(CostOfReversal::High));
    }
    DecisionSpec {
        key: key.to_string(),
        question,
        options: vec![
            DecisionOption {
                key: BUNDLE_OPTION_RECOMMENDED.to_string(),
                label: "推奨どおりに進める（推奨の無い要求は worker に任せる）".to_string(),
                consequence: None,
            },
            DecisionOption {
                key: BUNDLE_OPTION_NOTE.to_string(),
                label: "note に書いた答えで進める".to_string(),
                consequence: None,
            },
        ],
        recommended: BUNDLE_OPTION_RECOMMENDED.to_string(),
        cost_of_reversal: cost,
        cost_note: Some(format!(
            "受け付けなかった決定: {}",
            lost.iter()
                .map(|r| r.summary.split_whitespace().next().unwrap_or(""))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        needed_before: vec![target.to_string()],
    }
}

/// R3a: 上限を超えた worker の決定を 1 件（`choice`）に束ねる。問いに元の問い・選択肢・推奨を列挙し、
/// `needed_before` は元の和（順を保つ）、後戻りの大きさは最大のもの。
fn bundle_decisions(key: &str, rest: &[DecisionSpec], cap: usize) -> DecisionSpec {
    let mut question = format!(
        "worker が出した決定が多すぎるため（未回答の上限の残り {cap} 件）、次の {} 件を 1 件にまとめました。note に各問いへの答えを書くか、推奨どおりに進めてください。",
        rest.len()
    );
    let mut needed_before: Vec<String> = Vec::new();
    let mut cost = CostOfReversal::Low;
    for (i, d) in rest.iter().enumerate() {
        question.push_str(&format!("\n{}) {}", i + 1, spec_summary(d)));
        for n in &d.needed_before {
            if !needed_before.contains(n) {
                needed_before.push(n.clone());
            }
        }
        cost = max_cost(cost, d.cost_of_reversal);
    }
    DecisionSpec {
        key: key.to_string(),
        question,
        options: vec![
            DecisionOption {
                key: BUNDLE_OPTION_RECOMMENDED.to_string(),
                label: "すべて推奨どおりに進める".to_string(),
                consequence: None,
            },
            DecisionOption {
                key: BUNDLE_OPTION_NOTE.to_string(),
                label: "note に書いた答えで進める".to_string(),
                consequence: None,
            },
        ],
        recommended: BUNDLE_OPTION_RECOMMENDED.to_string(),
        cost_of_reversal: cost,
        cost_note: Some(format!(
            "束ねた決定: {}",
            rest.iter()
                .map(|d| d.key.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
        needed_before,
    }
}

/// R3a: worker の `result.json` の本文から `decisions` の欄の値を取り出す。要求が無い（欄が無い・`null`・空の配列・
/// 本文が JSON でない）ときは `None`。配列でない値もそのまま返す: 型の誤りは [`prepare_worker_decisions_verified`] が受け付けなかった
/// 要求 1 件にする（ADR 2026-11-21-worker-decisions-fail-closed D2。空にして要求を消さない）。
pub fn worker_decisions_from_json(text: &str) -> Option<serde_json::Value> {
    let mut value = serde_json::from_str::<serde_json::Value>(text).ok()?;
    let field = value.get_mut("decisions")?.take();
    match &field {
        serde_json::Value::Null => None,
        serde_json::Value::Array(items) if items.is_empty() => None,
        _ => Some(field),
    }
}

/// R3a: 計画・worker の決定の spec から、daemon が id と path を付けた要求を作る。
pub fn request_from_spec(
    spec: &DecisionSpec,
    path: Vec<DecisionPathEntry>,
    raised_by: DecisionRaisedBy,
) -> DecisionRequest {
    DecisionRequest {
        id: ulid::Ulid::new().to_string(),
        key: spec.key.clone(),
        kind: DecisionKind::Choice,
        question: spec.question.clone(),
        options: spec.options.clone(),
        recommended: spec.recommended.clone(),
        cost_of_reversal: spec.cost_of_reversal,
        cost_note: spec.cost_note.clone(),
        needed_before: spec.needed_before.clone(),
        path,
        raised_by,
        status: DecisionStatus::Open,
        answer: None,
        withdrawn_reason: None,
    }
}

#[cfg(test)]
#[path = "decision/tests.rs"]
mod tests;
