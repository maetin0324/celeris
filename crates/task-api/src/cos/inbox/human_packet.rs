//! ADR 2026-12-16-objective-decision-loop D5・付記 A12-3・A12-4: what a question to the person
//! (`to = human`) must carry, when it may go out at once, and which objectives are no longer asked.
//!
//! The fields extend the existing [`EscalationPacket`] (`background`・`on_answer` of ADR
//! 2026-10-30-cos-review-open-waits D3); no second packet type. `to = operator` is never checked here
//! (D5: the operator route takes the route row only).
//!
//! Temporary copies (A12-1・A12-3・A12-4 place them in `task_core`, outside this WorkUnit's paths):
//! [`Urgency`] and [`immediate_allowed`] are `task_core::notify::{Urgency, immediate_allowed}` of the
//! digest-core WorkUnit, and [`is_objective_key`] is `task_core::objective_decisions::is_objective_key`
//! (private there). Removal: the inbox-route WorkUnit of the same task (it depends on packet and
//! digest-core and owns `crates/task-api`) replaces them with the `task_core` items and deletes these.

use serde::{Deserialize, Serialize};
use task_core::cos_inbox::CosInboxItem;
use task_core::store::SqliteStore;
use task_ops::human_inbox::InboxItem;
use task_ops::objective_ledger::{SettledObjective, question_settled};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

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

/// A12-1: `daily` waits for the digest; `immediate` is sent at once (only under A12-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Urgency {
    Daily,
    Immediate,
}

/// A12-3: `InboxKind::as_str` of the failures whose neglect stops other tasks.
pub(crate) const IMMEDIATE_SOURCE_KINDS: &[&str] = &[
    "disk_full",
    "unroutable",
    "stalled",
    "project_stalled",
    "review_resync_halted",
    "cluster_login",
];

/// A12-3: how close a deadline makes a question imminent.
const IMMEDIATE_WINDOW: Duration = Duration::hours(24);

/// A12-3: `immediate` is allowed for a listed failure or a deadline within 24 hours.
pub(crate) fn immediate_allowed(
    source_kind: &str,
    deadline: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> bool {
    deadline.is_some_and(|d| d - now <= IMMEDIATE_WINDOW)
        || IMMEDIATE_SOURCE_KINDS.contains(&source_kind)
}

/// Present and not only blanks.
fn text(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// D2: `^(outcome|incident|goal):[A-Za-z0-9-]{1,64}$`.
fn is_objective_key(key: &str) -> bool {
    let Some((prefix, rest)) = key.split_once(':') else {
        return false;
    };
    matches!(prefix, "outcome" | "incident" | "goal")
        && (1..=64).contains(&rest.len())
        && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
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
    if packet.urgency == Some(Urgency::Immediate)
        && !immediate_allowed(source_kind, Some(deadline), now)
    {
        return Err(unprocessable(
            "cos_escalation_urgency_not_allowed",
            format!(
                "urgency = immediate needs a deadline within 24 hours or a listed failure \
                 (deadline_at {raw_deadline}, source_kind {source_kind}); use daily"
            ),
        ));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hours: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_790_000_000).expect("time") + Duration::hours(hours)
    }

    /// A12-3: the listed failures go out at once without a deadline; other kinds need one within 24 h.
    #[test]
    fn decision_loop_question_immediate_allowed_by_kind_or_deadline() {
        for kind in IMMEDIATE_SOURCE_KINDS {
            assert!(immediate_allowed(kind, None, at(0)), "{kind}");
        }
        for kind in [
            "decision",
            "question",
            "failed",
            "draft_accept",
            "release_unpromoted",
        ] {
            assert!(!immediate_allowed(kind, None, at(0)), "{kind}");
            assert!(!immediate_allowed(kind, Some(at(25)), at(0)), "{kind}");
            assert!(immediate_allowed(kind, Some(at(24)), at(0)), "{kind}");
            assert!(immediate_allowed(kind, Some(at(1)), at(0)), "{kind}");
        }
    }

    #[test]
    fn decision_loop_question_objective_key_shape() {
        for ok in ["goal:a", "incident:nfs-git-stall", "outcome:01MA0AD5A8CJ"] {
            assert!(is_objective_key(ok), "{ok}");
        }
        let long = format!("goal:{}", "a".repeat(65));
        for bad in ["goal:", "task:01ABC", "goal:a b", "goal", long.as_str()] {
            assert!(!is_objective_key(bad), "{bad}");
        }
    }
}
