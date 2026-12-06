//! ADR 2026-12-06-goal-loop-controller-holder D3・D4・D6 の Rust 側（unit effects。接頭辞 `goal_loop_effects_`）。
//!
//! - D3・D4: TS が key ごとに 1 回だけ出す replan の signal `key` を、判断の行の `root_key` に写す（TS の `replanOf(key)` が数える）。
//!   今までの写し（context_refs の先頭の root の controller key）では、grader 未達・答えの後の replan の key が載らず、TS が同じ
//!   replan を tick ごとに出し直す。既存の試験は replan の root_key を controller の root でしか見ていなかった。
//! - D4: Rust の `runaway_guard` の問いの key は `no_progress:<epoch>:<k>` で、連続は人の答えの行より後から数える（TS の規則 1b と
//!   同じ）。今までの key（`no_progress:<epoch>`）では、人が答えても同じ epoch の間は Rust が同じ問いで止め直す。
//! - D6: 撤去した `mark_milestone` の過去の判断の行は、snapshot の判断の履歴に載らず（proposal として読めない）、読み込みで落ちない。

use super::*;
use crate::project_decider_ts::{replan_key, runaway_guard, snapshot_decision};
use task_core::project_proposal::{ProjectAction, ProjectProposal, SnapshotDecision};

fn row(kind: &str, root_key: Option<&str>, epoch: u64) -> SnapshotDecision {
    SnapshotDecision {
        id: format!("d-{kind}"),
        kind: kind.into(),
        rule_id: "r".into(),
        effect_state: "applied".into(),
        root_key: root_key.map(str::to_owned),
        reason_code: None,
        outcome_id: None,
        request_sha256: String::new(),
        progress_epoch: epoch,
        at: "2026-12-06T00:00:00Z".into(),
    }
}

fn replan_proposal(s: &ProjectSnapshot, signals: &[(&str, &str)]) -> ProjectProposal {
    serde_json::from_value(proposal(
        s,
        json!({"kind": "replan", "reason_code": "grader_not_reached", "question": "q", "context_refs": [format!("project:{}", s.project.id)]}),
        "pc/grader-not-reached/replan",
        signals,
    ))
    .unwrap()
}

/// D3・D4: replan の signal `key` が判断の行の `root_key` になる（本物の tick を通す）。signal の無い replan は `None`。
#[test]
fn goal_loop_effects_replan_signal_key_is_root_key() {
    const KEY: &str = "grader_not_reached:R1:0123456789abcdef";
    let mut c = case(Some(ControllerMode::Enabled), |s| {
        proposal(
            s,
            json!({"kind": "replan", "reason_code": "grader_not_reached", "question": "q", "context_refs": [format!("project:{}", s.project.id)]}),
            "pc/grader-not-reached/replan",
            &[("key", KEY), ("root", "R1")],
        )
    });
    c.set_request(&["o1"]);
    c.wake();
    let last = c.last();
    let rec: Value = serde_json::from_str(&last.proposal_json).unwrap();
    assert_eq!(rec["replan_root_key"], KEY, "{rec}");
    let d = snapshot_decision(&last).expect("history row");
    assert_eq!(d.kind, "replan");
    assert_eq!(d.root_key.as_deref(), Some(KEY));
    let s = c.snapshot();
    assert_eq!(replan_key(&replan_proposal(&s, &[])), None);
}

/// D4: 進捗なしの連続が上限に達したら `no_progress:<epoch>:0` で聞く。人が答えた後は答えの行より後から数え直し、
/// 次に上限に達したら `no_progress:<epoch>:1`（同じ問いで止め直さない）。
#[test]
fn goal_loop_effects_no_progress_key_counts_answers() {
    let c = lying_case(&["o1"]);
    let mut s = c.snapshot();
    s.limits.max_no_progress_decisions = 2;
    let epoch = s.controller.progress_epoch;
    let key = |p: ProjectProposal| match p.action {
        ProjectAction::Escalate { question_key, .. } => Some(question_key),
        _ => None,
    };
    s.decisions = vec![row("launch_root", None, epoch), row("replan", None, epoch)];
    let (p, guard) = runaway_guard(&s, replan_proposal(&s, &[]));
    assert_eq!(guard.as_deref(), Some("no_progress"));
    let first = key(p).expect("escalate");
    assert_eq!(first, format!("no_progress:{epoch}:0"));
    // 人が答えた（再開の行 kind `resume`・root_key = 答えた key）直後は連続が 0 から。
    s.decisions.insert(0, row("resume", Some(&first), epoch));
    let (p, guard) = runaway_guard(&s, replan_proposal(&s, &[]));
    assert_eq!(guard, None);
    assert!(key(p).is_none());
    // 答えの後に上限まで続いたら次の k で 1 回聞く。
    s.decisions.insert(0, row("launch_root", None, epoch));
    s.decisions.insert(0, row("replan", None, epoch));
    let (p, _) = runaway_guard(&s, replan_proposal(&s, &[]));
    assert_eq!(key(p), Some(format!("no_progress:{epoch}:1")));
}

/// D6（no-data-loss）: 撤去した `mark_milestone` の過去の判断の行は消さず、snapshot の履歴には載らない（読み込みで落ちない）。
/// 今の TS が同じ kind を出しても検証で落ちる（`invalid_output`）。
#[test]
fn goal_loop_effects_past_mark_milestone_row_is_skipped() {
    let mut c = lying_case(&["o1"]);
    c.wake();
    let mut past = c.last();
    let mut rec: Value = serde_json::from_str(&past.proposal_json).unwrap();
    rec["proposal"]["action"] =
        json!({"kind": "mark_milestone", "outcome_id": "o1", "evidence_refs": ["task:R"]});
    past.proposal_json = rec.to_string();
    past.effect_json =
        json!({"kind": "record_outcome", "outcome_id": "o1", "evidence_refs": ["task:R"]})
            .to_string();
    assert!(snapshot_decision(&past).is_none());
    assert!(
        serde_json::from_str::<crate::project_controller::ProjectEffect>(&past.effect_json)
            .is_err()
    );
    let s = c.snapshot();
    let raw = json!({"action": {"kind": "mark_milestone", "outcome_id": "o1", "evidence_refs": []},
        "gap": {"reached": [], "open": ["o1"], "unknown": [], "progress_epoch": 0},
        "explanation": {"rule_id": "pc/milestone-reached", "signals": []},
        "based_on": {"revision": 0, "human_epoch": 0, "request_sha256": s.project.request_sha256}});
    let codes: Vec<String> = task_core::project_proposal::parse_and_validate(&s, &raw)
        .unwrap_err()
        .into_iter()
        .map(|v| v.code)
        .collect();
    assert_eq!(codes, vec!["invalid_output".to_owned()]);
}
