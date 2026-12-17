//! ADR 2026-12-16-objective-decision-loop D5・付記 A12-3・A12-4: what a question to the person
//! (`to = human`) must carry, when it may go out at once, and which objectives are no longer asked.
//!
//! The fields extend the existing [`EscalationPacket`] (`background`・`on_answer` of ADR
//! 2026-10-30-cos-review-open-waits D3); no second packet type. `to = operator` is never checked here
//! (D5: the operator route takes the route row only).
//!
//! The urgency is decided by `task_core::notify::required_urgency` (A12-1・A12-3・A12-10; the packet's value must
//! equal it) and
//! the objective key's shape is `task_core::objective_decisions::is_objective_key` (A12-4); this module
//! only applies them to the packet.

use serde::{Deserialize, Serialize};
use task_core::cos_inbox::CosInboxItem;
use task_core::notify::{Urgency, required_urgency};
use task_core::objective_decisions::is_objective_key;
use task_core::store::SqliteStore;
use task_ops::human_inbox::InboxItem;
use task_ops::objective_ledger::{SettledObjective, question_settled};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::{EscalationPacket, unprocessable};
use crate::problem::{ApiProblem, store_problem};

/// D5: what happens when the person has not answered by `deadline_at`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OnNoAnswer {
    /// The waiting work stays stopped.
    Hold,
    /// The `recommended` option is taken.
    Recommended,
    /// The matter is closed without the work.
    Close,
}

/// Present and not only blanks.
fn text(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// A12-4: the `to = human` checks, after the shared ones of `validate_packet`. `source` gives the
/// item's kind (A12-3) and project (the objective ledger); a notice has neither.
pub(super) fn check(
    store: &SqliteStore,
    packet: &EscalationPacket,
    item: &CosInboxItem,
    source: Option<&InboxItem>,
    now: OffsetDateTime,
) -> Result<(), ApiProblem> {
    let invalid = |detail: String| unprocessable("cos_escalation_invalid", detail);
    let required = [
        ("background", text(&packet.background).is_some()),
        ("on_answer", text(&packet.on_answer).is_some()),
        ("objective_key", text(&packet.objective_key).is_some()),
        (
            "decide_now_reason",
            text(&packet.decide_now_reason).is_some(),
        ),
        ("deadline_at", text(&packet.deadline_at).is_some()),
        ("on_no_answer", packet.on_no_answer.is_some()),
        ("urgency", packet.urgency.is_some()),
    ];
    if let Some((field, _)) = required.iter().find(|(_, present)| !present) {
        return Err(invalid(format!(
            "escalation.{field} is required for to = human"
        )));
    }
    if let Some(option) = packet
        .options
        .iter()
        .find(|o| text(&o.consequence).is_none())
    {
        return Err(invalid(format!(
            "escalation.options[{}].consequence is required for to = human",
            option.key
        )));
    }
    let objective_key = packet.objective_key.as_deref().unwrap_or_default().trim();
    if !is_objective_key(objective_key) {
        return Err(invalid(format!(
            "escalation.objective_key must match ^(outcome|incident|goal):[A-Za-z0-9-]{{1,64}}$: {objective_key:?}"
        )));
    }
    let raw_deadline = packet.deadline_at.as_deref().unwrap_or_default().trim();
    let deadline = OffsetDateTime::parse(raw_deadline, &Rfc3339).map_err(|_| {
        invalid(format!(
            "escalation.deadline_at must be an RFC 3339 time: {raw_deadline:?}"
        ))
    })?;
    if deadline <= now {
        return Err(invalid(format!(
            "escalation.deadline_at must be later than now: {raw_deadline}"
        )));
    }
    if packet.on_no_answer == Some(OnNoAnswer::Recommended) && packet.recommended.is_none() {
        return Err(invalid(
            "escalation.on_no_answer = recommended needs escalation.recommended".into(),
        ));
    }
    let source_kind = source.map_or(item.source_kind.as_str(), |s| s.kind.as_str());
    // A12-10: Rust decides the urgency; the packet must carry the same value. A deadline within 24 hours or a
    // listed failure cannot wait for the digest, and an ordinary question cannot go out at once.
    match (
        packet.urgency,
        required_urgency(source_kind, Some(deadline), now),
    ) {
        (Some(Urgency::Immediate), Urgency::Daily) => {
            return Err(unprocessable(
                "cos_escalation_urgency_not_allowed",
                format!(
                    "urgency = immediate needs a deadline within 24 hours or a listed failure \
                     (deadline_at {raw_deadline}, source_kind {source_kind}); use daily"
                ),
            ));
        }
        (Some(Urgency::Daily), Urgency::Immediate) => {
            return Err(unprocessable(
                "cos_escalation_urgency_required",
                format!(
                    "urgency = daily would hold the question until the digest, but the deadline is within \
                     24 hours or the item is a listed failure (deadline_at {raw_deadline}, source_kind \
                     {source_kind}); use immediate"
                ),
            ));
        }
        _ => {}
    }
    let Some((project_id, found)) = source.and_then(|s| Some((s.project_id.as_deref()?, s))) else {
        // The general CoS's matters have no project and no objective ledger.
        return Ok(());
    };
    let settled = question_settled(
        store,
        project_id,
        objective_key,
        found.kind.as_str(),
        &found.id,
        now,
    )
    .map_err(store_problem)?;
    let settled_problem =
        |detail: String| unprocessable("cos_escalation_objective_settled", detail);
    match settled {
        None => Ok(()),
        Some(SettledObjective::Decided(d)) => Err(settled_problem(format!(
            "objective {objective_key} is decided {}: {}",
            d.entry.kind.as_str(),
            d.entry.reason
        ))),
        Some(SettledObjective::Held(d)) => Err(settled_problem(format!(
            "objective {objective_key} is on hold until reevaluation (reevaluate_when {}): {}",
            serde_json::to_string(&d.entry.reevaluate_when).unwrap_or_default(),
            d.entry.reason
        ))),
    }
}
