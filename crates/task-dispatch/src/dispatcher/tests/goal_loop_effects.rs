//! ADR 2026-12-06-goal-loop-controller-holder D3・D4・D6 の Rust 側（unit effects。接頭辞 `goal_loop_effects_`）。
//!
//! - D3・D4: TS が key ごとに 1 回だけ出す replan の signal `key` を、判断の行の `root_key` に写す（TS の `replanOf(key)` が数える）。
//!   今までの写し（context_refs の先頭の root の controller key）では、grader 未達・答えの後の replan の key が載らず、TS が同じ
//!   replan を tick ごとに出し直す。既存の試験は replan の root_key を controller の root でしか見ていなかった。
//! - D4: Rust の `runaway_guard` の問いの key は `no_progress:<epoch>:<k>` で、連続は人の答えの行より後から数える（TS の規則 1b と
//!   同じ）。今までの key（`no_progress:<epoch>`）では、人が答えても同じ epoch の間は Rust が同じ問いで止め直す。
//! - D6: 撤去した `mark_milestone` の過去の判断の行は、snapshot の判断の履歴に載らず（proposal として読めない）、読み込みで落ちない。
//! - 付記「決定器の契約の修復」R1: worker の失敗で failed の root（理由が `review_fail` でない）は snapshot で `failure_class`
//!   `infra` になり、決定器の `root_failed:<root>` の escalate は受信箱の行 1 件になり、同じ key の 2 回目では 2 件目を作らず、
//!   人の答えが snapshot の履歴（kind `resume`）に載って次の試行の root を起票できる。TS の単体は決定器だけ、e2e は本物の
//!   bundle を通すので、この Rust の効果だけを決定器と切り離して確かめる試験は無かった。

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

/// 付記 R1 の試験の決定器（TS の代わり）: root が無ければ 1 本目、進行中の root があれば待つ。failed の root があれば
/// 人の答え（kind `resume`・root_key = 問いの key）が履歴に載るまで `root_failed:<root>` を毎回出し、載れば 2 本目を起票する。
fn root_failed_decider(s: &ProjectSnapshot) -> Value {
    let attempt = |n: u32| {
        proposal(
            s,
            json!({"kind": "launch_root", "root": {
                "key": format!("outcome:o1:{n}"), "title": "土台", "objective": "途中目標 o1 を達成する",
                "acceptance": [{"text": "計測 script が同じ値を 3 回出す", "check": {"type": "reviewer"}}],
                "stages_hint": [], "continues_root_ids": [], "outcome_ids": ["o1"]}}),
            if n == 1 {
                "pc/outcome-open"
            } else {
                "pc/root-ended/answered"
            },
            &[("outcome", "o1")],
        )
    };
    if s.roots.is_empty() {
        return attempt(1);
    }
    if let Some(r) = s
        .roots
        .iter()
        .find(|r| !matches!(r.status.as_str(), "failed" | "cancelled" | "done"))
    {
        return proposal(
            s,
            json!({"kind": "wait", "waiting_on": [{"kind": "task", "target": r.id, "note": "root の終端を待つ"}],
                   "next_wake_after_secs": 3600, "phase": "waiting"}),
            "pc/root-in-flight",
            &[],
        );
    }
    let r = s
        .roots
        .iter()
        .find(|r| r.status == "failed")
        .expect("a failed root");
    let key = format!("root_failed:{}", r.id);
    if s.decisions
        .iter()
        .any(|d| d.kind == "resume" && d.root_key.as_deref() == Some(key.as_str()))
    {
        return attempt(2);
    }
    let cls = r.failure_class.clone().unwrap_or_default();
    proposal(
        s,
        json!({"kind": "escalate", "category": "explicit_human", "question_key": key,
               "summary": format!("途中目標 o1 の root {} が failed で終わった（分類 {cls}）", r.id),
               "options": [], "evidence_refs": [format!("task:{}", r.id)]}),
        "pc/root-ended",
        &[("classification", cls.as_str())],
    )
}

/// 受信箱の controller の問いの行（source_key, 要約）。
fn escalate_rows(c: &Case) -> Vec<(String, String)> {
    let conn = rusqlite::Connection::open(c.env.db()).unwrap();
    let mut st = conn
        .prepare(
            "SELECT s.source_key, n.summary FROM feed_sources s JOIN feed_notices n ON n.id = s.notice_id \
             WHERE s.source_key LIKE 'project_controller:escalate:%'",
        )
        .unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// 1 本目の root を起票させ、本物の遷移（`acquire_lease` の `Dispatch` と `WorkerError{retryable:false}`）で failed にして
/// 評価させる。snapshot の `failure_class` が `infra`、受信箱の行が 1 件（root・終わり方・分類・key・再開条件）、phase が
/// blocked であることを確かめ、（Case, 問いの key, 受信箱の行）を返す。
fn failed_root_asked() -> (Case, String, Vec<(String, String)>) {
    let mut c = case(Some(ControllerMode::Enabled), root_failed_decider);
    c.wake();
    assert_eq!(c.roots(), 1, "{:?}", c.decisions());
    let root = c
        .store
        .list(None)
        .unwrap()
        .into_iter()
        .find(|t| t.project_id == Some(c.p.id))
        .unwrap();
    assert!(
        c.store
            .acquire_lease(root.id, "run-1", Duration::from_secs(600))
            .unwrap()
    );
    let out = c
        .store
        .apply_transition(root.id, Trigger::WorkerError { retryable: false }, None)
        .unwrap();
    assert_eq!(out.next, Status::Failed);
    c.wake();
    let s = c.seen.lock().unwrap().last().cloned().unwrap();
    let r = s
        .roots
        .iter()
        .find(|r| r.id == root.id.to_string())
        .unwrap();
    assert_eq!(r.failure_class.as_deref(), Some("infra"), "{r:?}");
    let key = format!("root_failed:{}", root.id);
    let rows = escalate_rows(&c);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        rows[0].0,
        format!("project_controller:escalate:{}:{key}", c.pid())
    );
    for want in [
        root.id.to_string(),
        "failed".into(),
        "infra".into(),
        key.clone(),
        "人が問いに答える（許可・却下）か controller の mode を置き直すまで判断しません".into(),
    ] {
        assert!(rows[0].1.contains(&want), "{want}: {}", rows[0].1);
    }
    assert_eq!(c.phase(), ControllerPhase::Blocked);
    (c, key, rows)
}

/// 付記 R1（Rust の効果。本物の TS bundle を使わない）: worker の失敗で failed の root の `root_failed:<root>` は受信箱の行
/// 1 件で phase を blocked にし、答える前の wake では決定器を呼ばず 2 件目を作らない。人が答えると再開の段が答えを
/// kind `resume` で履歴に載せ、次の試行の root（`outcome:o1:2`）が 1 本だけ起票される。
#[test]
fn goal_loop_effects_root_failed_question_opens_one_row_then_next_attempt() {
    use super::super::authority_ledger::{human_grant, project_scope};
    let (mut c, key, first) = failed_root_asked();
    let before = c.decisions().len();
    c.wake();
    c.wake();
    assert_eq!(
        c.decisions().len(),
        before,
        "blocked: the decider is not asked again"
    );
    assert_eq!(escalate_rows(&c), first);
    assert_eq!(c.roots(), 1);
    human_grant(&c, project_scope(&c), 5, 30, Some(&key));
    c.wake();
    c.wake();
    let s = c.seen.lock().unwrap().last().cloned().unwrap();
    assert!(
        s.decisions
            .iter()
            .any(|d| d.kind == "resume" && d.root_key.as_deref() == Some(key.as_str())),
        "{:?}",
        s.decisions
    );
    assert_eq!(c.roots(), 2, "{:?}", c.decisions());
    let rules: Vec<String> = c.decisions().iter().map(|d| d.validation.clone()).collect();
    assert_eq!(
        rules[..2],
        [
            "pc/root-in-flight".to_owned(),
            "pc/root-ended/answered".to_owned()
        ],
        "{rules:?}"
    );
    assert_eq!(escalate_rows(&c), first, "no second row after the answer");
}

/// 付記 R1: 人が答えずに mode を置き直す（unblock）と、決定器は同じ `root_failed:<root>` をもう一度出す。効果は記録済みの
/// 問いを見て `applied` にし、受信箱の 2 件目も root も作らない（effect_in_place の冪等）。
#[test]
fn goal_loop_effects_root_failed_same_key_again_adds_no_row() {
    let (mut c, _key, first) = failed_root_asked();
    let before = c.decisions().len();
    c.set_mode(ControllerMode::Enabled);
    c.wake();
    let again = c.decisions();
    let again = &again[..again.len() - before];
    assert_eq!(again.len(), 1, "{again:?}");
    assert_eq!(again[0].validation, "pc/root-ended");
    assert_eq!(again[0].effect_state, EffectState::Applied);
    assert_eq!(escalate_rows(&c), first);
    assert_eq!(c.roots(), 1);
}
