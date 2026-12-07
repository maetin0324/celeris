//! 第 3 フェーズ P2-J: `GET /projects/{id}/controller` の `summary`（未達・達成・待機の理由・許可の範囲・次の wake・
//! guard の上限・最後の判断の追跡）を store から組み立てる。
//!
//! - 到達は判定と同じ規則で数える（[`recorded_outcomes`] と `project_proposal::unverified_outcomes`。I1）。snapshot は
//!   [`crate::project_snapshot::build`] で作る（dispatcher の判定が読むのと同じ root・Outcome・Roadmap）。
//! - 待機の理由は最後の判断の規則（判断の行の `validation`）と、記録の中の TS の `wait`・`escalate`・guard から読む。
//!   判定の根拠には使わない（画面の写し）。
//! - 許可の範囲は `authority_section` と同じ生きている許可（`grant_denial` が `None`）。

use std::collections::BTreeSet;

use serde_json::Value;
use task_core::ProjectId;
use task_core::authority::{ActionClass, GrantScope, ScopeKind, grant_denial};
use task_core::project_proposal::{
    self as pp, ProjectSnapshot, SnapshotController, SnapshotLimits,
};
use task_core::project_wake::{
    ControllerAuthority, ControllerBudgetLimits, ControllerGrant, ControllerNextWake,
    ControllerOutcomeStatus, ControllerPhase, ControllerTrace, ControllerWaitReason,
    ProjectControllerDecision, ProjectControllerState, ProjectControllerSummary, ProjectWake,
    ProjectWakeKind,
};
use task_core::store::SqliteStore;
use time::OffsetDateTime;

use crate::OpsError;
use crate::project_budget::BudgetLimits;
use crate::project_snapshot::{self as ps, SnapshotContext};

/// 到達を記録済みの Outcome の id（snapshot の `recorded_outcome_ids`。読むのは
/// [`ps::recorded_outcome_times`] の 1 か所で、[`ps::build`] が写す。ADR 2026-12-06-goal-loop-controller-holder D1）。
pub fn recorded_outcomes(snapshot: &ProjectSnapshot) -> BTreeSet<String> {
    snapshot.recorded_outcome_ids.iter().cloned().collect()
}

/// R1 の入力（[`ps::OutcomeReachTimes`]）: 今の Outcome の数と、D6 で到達した Outcome（記録があり
/// `pp::unverified_outcomes` に入らない）ごとの到達の時刻（[`ps::recorded_outcome_times`]）。
pub fn outcome_reach_times(
    store: &SqliteStore,
    snapshot: &ProjectSnapshot,
) -> Result<ps::OutcomeReachTimes, String> {
    let times = ps::recorded_outcome_times(store, snapshot)?;
    let recorded: BTreeSet<String> = times.keys().cloned().collect();
    let unverified: BTreeSet<String> = pp::unverified_outcomes(snapshot, &recorded)
        .into_iter()
        .collect();
    Ok(ps::OutcomeReachTimes {
        required: snapshot.outcomes.len(),
        reached_at: snapshot
            .outcomes
            .iter()
            .filter(|o| !unverified.contains(&o.id))
            .filter_map(|o| times.get(&o.id).cloned())
            .collect(),
    })
}

/// D6 の到達の読み口: 今の store の snapshot（判断・wake は空。Outcome・root・Roadmap は判定と同じ）と、到達を記録済みの
/// Outcome の id（[`recorded_outcomes`]）。Outcome ごとの到達は、記録があり `root_delivers` を満たす root があること
/// （`pp::unverified_outcomes` に入らないこと）。[`summary`] と親の途中評価の入力（`task_dispatch::review::parent_evaluation`
/// の `request`・`facts`）が同じ値を読む。
pub fn reach(
    store: &SqliteStore,
    project_id: ProjectId,
    state: &ProjectControllerState,
    now: OffsetDateTime,
) -> Result<(ProjectSnapshot, BTreeSet<String>), OpsError> {
    let snapshot = ps::build(
        store,
        project_id,
        SnapshotContext {
            controller: SnapshotController {
                mode: state.mode.as_str().to_owned(),
                phase: state.phase.as_str().to_owned(),
                revision: u64::try_from(state.revision).unwrap_or(0),
                human_epoch: u64::try_from(state.human_epoch).unwrap_or(0),
                retry_count: state.retry_count,
                progress_epoch: u64::try_from(state.progress_epoch).unwrap_or(0),
            },
            decisions: Vec::new(),
            wakes: Vec::new(),
            limits: SnapshotLimits::default(),
            now,
        },
    )?;
    let recorded = recorded_outcomes(&snapshot);
    Ok((snapshot, recorded))
}

impl From<&BudgetLimits> for ControllerBudgetLimits {
    fn from(l: &BudgetLimits) -> Self {
        Self {
            max_cos_inputs_per_day: l.max_cos_inputs_per_day,
            max_roots_per_day: l.max_roots_per_day,
            max_no_progress_decisions: l.max_no_progress_decisions,
            max_same_failure_repeats: l.max_same_failure_repeats,
            max_invalid_decisions: l.max_invalid_decisions,
            max_usd_per_day: l.max_usd_per_day_micros as f64 / 1_000_000.0,
            ttl_secs: l.ttl_secs,
        }
    }
}

fn json_kind(text: &str, pointer: &str) -> Option<String> {
    let v: Value = serde_json::from_str(text).ok()?;
    Some(v.pointer(pointer)?.as_str()?.to_owned())
}

/// 最後の判断から待機の種類を決める（`ControllerWaitReason.kind`）。規則の id を先に見て、どれでもなければ
/// 効果か TS の案が問い（`open_escalation`・`escalate`）なら `escalation`、他は `wait`。
pub fn wait_kind(phase: ControllerPhase, last: Option<&ProjectControllerDecision>) -> &'static str {
    match phase {
        ControllerPhase::Paused => return "paused",
        ControllerPhase::Cancelled => return "cancelled",
        _ => {}
    }
    let Some(d) = last else {
        return "other";
    };
    let rule = d.validation.as_str();
    if rule.starts_with("pc/guard/") {
        "guard"
    } else if rule == task_core::store::AUTHORITY_REQUIRED_RULE {
        "authority"
    } else if rule.starts_with("pc/achieved-unverified") {
        "achievement_unverified"
    } else if rule == "pc/script-unavailable" {
        "script_unavailable"
    } else if rule.starts_with("pc/invalid") {
        "invalid_proposal"
    } else if json_kind(&d.effect_json, "/kind").as_deref() == Some("open_escalation")
        || json_kind(&d.proposal_json, "/proposal/action/kind").as_deref() == Some("escalate")
    {
        "escalation"
    } else {
        "wait"
    }
}

/// 判断の記録（`proposal_json`）から待ち相手を 1 行ずつ読む。
/// TS の記録は `proposal.action`（`wait` の `waiting_on`・`escalate` の `summary`）、guard の記録は `guard`・`detail`。
pub fn wait_details(decision: &ProjectControllerDecision) -> Vec<String> {
    let Ok(rec) = serde_json::from_str::<Value>(&decision.proposal_json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(name) = rec.get("guard").and_then(Value::as_str) {
        let detail = rec.get("detail").map(Value::to_string).unwrap_or_default();
        out.push(format!("guard {name}: {detail}"));
    }
    if let Some(reason) = rec.get("unavailable").and_then(Value::as_str) {
        out.push(format!("script unavailable: {reason}"));
    }
    if let Some(action) = rec.get("proposal").and_then(|p| p.get("action")) {
        match action.get("kind").and_then(Value::as_str) {
            Some("wait") => {
                for w in action
                    .get("waiting_on")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let kind = w.get("kind").and_then(Value::as_str).unwrap_or("?");
                    let note = w.get("note").and_then(Value::as_str).unwrap_or("");
                    match w.get("target").and_then(Value::as_str) {
                        Some(t) => out.push(format!("{kind}: {note} ({t})")),
                        None => out.push(format!("{kind}: {note}")),
                    }
                }
            }
            Some("escalate") => {
                let summary = action.get("summary").and_then(Value::as_str).unwrap_or("");
                let key = action
                    .get("question_key")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                out.push(format!("escalate {key}: {summary}"));
            }
            _ => {}
        }
    }
    if let Some(ids) = rec.get("achievement").and_then(|a| a.get("unverified"))
        && ids.as_array().is_some_and(|a| !a.is_empty())
    {
        out.push(format!("unverified outcomes: {ids}"));
    }
    if let Ok(effect) = serde_json::from_str::<Value>(&decision.effect_json)
        && effect.get("kind").and_then(Value::as_str) == Some("open_escalation")
    {
        let key = effect
            .get("question_key")
            .and_then(Value::as_str)
            .unwrap_or("");
        let summary = effect.get("summary").and_then(Value::as_str).unwrap_or("");
        let line = format!("escalate {key}: {summary}");
        if !out.contains(&line) {
            out.push(line);
        }
    }
    out
}

/// 最後の判断の効果が `open_escalation` なら、その category の再開の条件の文（task-core の
/// [`task_core::project_wake::resume_note`]。dispatcher の問いの通知と同じ文）。category か文が空なら `None`、
/// 他の効果（TS の `wait` など）も `None`。画面はこの文を出すだけで判定しない（ADR 2026-11-04-project-controller D8）。
pub fn wait_resume_note(decision: &ProjectControllerDecision) -> Option<String> {
    if json_kind(&decision.effect_json, "/kind").as_deref() != Some("open_escalation") {
        return None;
    }
    let category = json_kind(&decision.effect_json, "/category").filter(|c| !c.is_empty())?;
    let note = task_core::project_wake::resume_note(&category);
    (!note.is_empty()).then(|| note.to_owned())
}

fn authority(store: &SqliteStore, project: &str, now: OffsetDateTime) -> ControllerAuthority {
    let verdict = store.authority_check(
        project,
        ActionClass::LaunchRoot.as_str(),
        &GrantScope {
            kind: ScopeKind::Project,
            reference: project.to_owned(),
        },
        now,
    );
    let grants = store
        .authority_grants(project)
        .unwrap_or_default()
        .iter()
        .filter(|g| grant_denial(g, now).is_none())
        .map(|g| ControllerGrant {
            id: g.id.clone(),
            action_class: g.action_class.as_str().to_owned(),
            scope_kind: g.scope.kind.as_str().to_owned(),
            scope_ref: g.scope.reference.clone(),
            expires_at: g.expires_at.clone(),
            budget_remaining: g.budget - g.consumed,
        })
        .collect();
    ControllerAuthority {
        launch_root_allowed: verdict.allow,
        launch_root_reason: verdict.reason,
        grants,
    }
}

/// `summary` を作る。`state` は controller の行（無ければ既定）、`last` は最後の判断。
pub fn summary(
    store: &SqliteStore,
    project_id: ProjectId,
    state: &ProjectControllerState,
    last: Option<&ProjectControllerDecision>,
    pending: &[ProjectWake],
    limits: &BudgetLimits,
    now: OffsetDateTime,
) -> Result<ProjectControllerSummary, OpsError> {
    let (snapshot, recorded) = reach(store, project_id, state, now)?;
    // 到達は I1 の数え直しと同じ関数（`pp::unverified_outcomes`。根拠は `pp::root_delivers`）で数える。
    let unverified: BTreeSet<String> = pp::unverified_outcomes(&snapshot, &recorded)
        .into_iter()
        .collect();
    let outcomes = snapshot
        .outcomes
        .iter()
        .map(|o| {
            let evidence_root_ids: Vec<String> = snapshot
                .roots
                .iter()
                .filter(|r| pp::root_delivers(r, o))
                .map(|r| r.id.clone())
                .collect();
            ControllerOutcomeStatus {
                id: o.id.clone(),
                title: o.title.clone(),
                source: o.source.clone(),
                recorded: recorded.contains(&o.id),
                reached: !unverified.contains(&o.id),
                evidence_root_ids,
            }
        })
        .collect();
    let waiting = match state.phase {
        ControllerPhase::Waiting
        | ControllerPhase::Blocked
        | ControllerPhase::Paused
        | ControllerPhase::Cancelled => Some(ControllerWaitReason {
            phase: state.phase,
            kind: wait_kind(state.phase, last).to_owned(),
            rule_id: last.map(|d| d.validation.clone()),
            details: last.map(wait_details).unwrap_or_default(),
            decision_id: last.map(|d| d.id.clone()),
            decided_at: last.map(|d| d.created_at.clone()),
            resume_note: last.and_then(wait_resume_note),
        }),
        ControllerPhase::Active | ControllerPhase::Achieved => None,
    };
    let mut kinds: Vec<ProjectWakeKind> = ProjectWakeKind::ALL
        .into_iter()
        .filter(|k| pending.iter().any(|w| w.kind == *k))
        .collect();
    kinds.dedup();
    Ok(ProjectControllerSummary {
        outcomes,
        outcomes_invalid: snapshot.outcomes_invalid,
        waiting,
        authority: authority(store, &snapshot.project.id, now),
        next_wake: ControllerNextWake {
            at: state.next_wake_at.clone(),
            backoff_until: state.backoff_until.clone(),
            pending_kinds: kinds,
        },
        budget_limits: ControllerBudgetLimits::from(limits),
        trace: last.map(|d| ControllerTrace {
            decision_id: d.id.clone(),
            rule_id: d.validation.clone(),
            mode: d.mode,
            effect_state: d.effect_state,
            effect_ref: d.effect_ref.clone(),
            based_on_revision: d.based_on_revision,
            snapshot_sha256: d.snapshot_sha256.clone(),
            generation_id: d.generation_id.clone(),
            decided_at: d.created_at.clone(),
        }),
        retention: store.retention_project_counts(&snapshot.project.id)?,
    })
}

#[cfg(test)]
mod tests {
    //! `summary.waiting.resume_note`（ADR 2026-12-07-controller-wait-resume-note）。再開の条件の文は dispatcher の
    //! 問いの通知の本文にしか無く、`GET …/controller` の試験（task-api の `project_controller.rs`）は `kind`・
    //! `details` しか見ないので、文が task-core の 1 つの関数から写ること・問いでない判断に文が付かないことをここで固定する。
    use super::*;
    use serde_json::json;
    use task_core::project_wake::{ControllerMode, EffectState};
    use task_core::{Project, ProjectStatus};

    fn store_with_project() -> (SqliteStore, ProjectId) {
        let store = SqliteStore::open_in_memory().expect("store");
        let now = OffsetDateTime::now_utc();
        let project = Project {
            auto_advance: false,
            slug: None,
            archived_at: None,
            paused_from: None,
            id: ProjectId::new(),
            title: "p".into(),
            request: "r".into(),
            status: ProjectStatus::Active,
            workspace: None,
            created_at: now,
            updated_at: now,
        };
        store.project_create(&project).expect("project");
        (store, project.id)
    }

    fn decision(
        project: ProjectId,
        rule: &str,
        record: Value,
        effect: Value,
    ) -> ProjectControllerDecision {
        ProjectControllerDecision {
            id: "pcd-1".into(),
            project_id: project.to_string(),
            based_on_revision: 1,
            human_epoch: 0,
            snapshot_sha256: String::new(),
            request_sha256: String::new(),
            generation_id: None,
            mode: ControllerMode::Enabled,
            proposal_json: record.to_string(),
            validation: rule.into(),
            effect_json: effect.to_string(),
            effect_state: EffectState::Applied,
            effect_ref: None,
            progress_epoch: 0,
            created_at: "2026-12-07T00:00:00Z".into(),
            applied_at: None,
        }
    }

    fn escalation(category: &str) -> Value {
        json!({"kind": "open_escalation", "question_key": "q1", "category": category, "summary": "s"})
    }

    /// `summary()` が組んだ `waiting`（phase は `phase`、最後の判断は `last`）。
    fn waiting(
        store: &SqliteStore,
        project: ProjectId,
        phase: ControllerPhase,
        last: &ProjectControllerDecision,
    ) -> ControllerWaitReason {
        let mut state = task_core::store::project_controller_default_state(
            &project.to_string(),
            "2026-12-07T00:00:00Z",
        );
        state.phase = phase;
        summary(
            store,
            project,
            &state,
            Some(last),
            &[],
            &BudgetLimits::default(),
            OffsetDateTime::now_utc(),
        )
        .expect("summary")
        .waiting
        .expect("waiting")
    }

    #[test]
    fn waiting_resume_note_open_escalation_is_the_task_core_text() {
        let (store, project) = store_with_project();
        for (rule, category) in [
            ("pc/ts/escalate", "root_failed"),
            ("pc/ts/escalate", "objective_change"),
            ("pc/guard/ttl", "guard_ttl"),
            ("pc/guard/same-failure", "guard_same-failure"),
            ("pc/guard/invalid-proposals", "guard_invalid-proposals"),
        ] {
            let last = decision(project, rule, json!({}), escalation(category));
            let w = waiting(&store, project, ControllerPhase::Blocked, &last);
            let expected = task_core::project_wake::resume_note(category);
            assert!(!expected.is_empty(), "{category}");
            assert_eq!(w.resume_note.as_deref(), Some(expected), "{category}");
        }
        // 人への問いの文は通知の本文と同じ（task-dispatch の goal_loop の試験が同じ文を受信箱の行で読む）。
        let last = decision(
            project,
            "pc/ts/escalate",
            json!({}),
            escalation("root_failed"),
        );
        assert_eq!(
            waiting(&store, project, ControllerPhase::Blocked, &last)
                .resume_note
                .as_deref(),
            Some(
                "人が問いに答える（許可・却下）か controller の mode を置き直すまで判断しません。"
            )
        );
    }

    #[test]
    fn waiting_resume_note_is_none_for_wait_guard_budget_and_empty_category() {
        let (store, project) = store_with_project();
        // TS の `wait`（効果なし）。
        let wait = decision(
            project,
            "pc/ts/wait",
            json!({"proposal": {"action": {"kind": "wait", "waiting_on": [{"kind": "task", "note": "n"}]}}}),
            json!({"kind": "none"}),
        );
        let w = waiting(&store, project, ControllerPhase::Waiting, &wait);
        assert_eq!(w.kind, "wait");
        assert_eq!(w.resume_note, None);
        // 日次予算の guard は問いを開くが、期限は通知の要約が書くので文は空 → `None`。
        let budget = decision(
            project,
            "pc/guard/budget",
            json!({"guard": "budget", "detail": {"kind": "tokens"}}),
            escalation("guard_budget"),
        );
        let w = waiting(&store, project, ControllerPhase::Waiting, &budget);
        assert_eq!(w.kind, "guard");
        assert_eq!(w.resume_note, None);
        // category が空の問いは文を決めない。
        let empty = decision(project, "pc/ts/escalate", json!({}), escalation(""));
        assert_eq!(
            waiting(&store, project, ControllerPhase::Blocked, &empty).resume_note,
            None
        );
        // 人の pause も最後の判断の効果だけで決まる（問いでなければ `None`）。
        let w = waiting(&store, project, ControllerPhase::Paused, &wait);
        assert_eq!(w.kind, "paused");
        assert_eq!(w.resume_note, None);
    }
}
