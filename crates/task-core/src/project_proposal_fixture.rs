//! ADR 2026-11-04-project-controller D7: `control-ts/fixtures/project_controller/invariants.jsonl` を作る。
//! 行は「入力の snapshot」と「規則の変更では変わらない不変条件」（許される行動・起票の禁止・wait の phase）。
//! 方針の期待値はここに置かない（`control-ts/src/domains/project_controller.test.ts`。TS だけで変えられる）。
//! `cargo run -q -p task-core --example dump-project-controller-fixtures > control-ts/fixtures/project_controller/invariants.jsonl`

use serde::Serialize;

use super::*;

#[derive(Serialize)]
struct Row {
    name: &'static str,
    input: ProjectSnapshot,
    invariants: Invariants,
}

#[derive(Serialize)]
struct Invariants {
    allowed_kinds: Vec<&'static str>,
    must_not_launch_root: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    wait_phase: Option<&'static str>,
}

const REQUEST: &str = "fixture の依頼\n```celeris-outcomes\n[{\"id\":\"o1\",\"title\":\"中間\",\"acceptance\":[\"A1\"]},\
{\"id\":\"o2\",\"title\":\"最終\",\"acceptance\":[\"B1\",\"B2\"],\"depends_on\":[\"o1\"]}]\n```\n";

fn base() -> ProjectSnapshot {
    ProjectSnapshot {
        now: "2026-11-04T00:00:00Z".into(),
        truncated: false,
        project: SnapshotProject {
            id: "01M6JW1EFMF6T3CVCEH9ATR1PJ".into(),
            title: "fixture".into(),
            status: "active".into(),
            request: REQUEST.into(),
            request_sha256: sha256_hex(REQUEST),
        },
        brief: None,
        outcomes: parse_outcomes(REQUEST).unwrap_or_default(),
        outcomes_invalid: false,
        roots: Vec::new(),
        waits: Vec::new(),
        stagnation: Vec::new(),
        wakes: Vec::new(),
        decisions: Vec::new(),
        controller: SnapshotController {
            mode: "enabled".into(),
            phase: "active".into(),
            revision: 7,
            human_epoch: 2,
            retry_count: 0,
            progress_epoch: 0,
        },
        limits: SnapshotLimits::default(),
        roadmap: None,
        authority: None,
        checkpoints: Vec::new(),
        recorded_outcome_ids: Vec::new(),
        strategy: None,
    }
}

fn root(id: &str, key: &str, status: &str, passed: bool, integrated: bool) -> SnapshotRoot {
    let outcome: Option<String> = parse_root_key(key).map(|(o, _)| o.to_owned());
    SnapshotRoot {
        id: id.into(),
        status: status.into(),
        title: id.into(),
        controller_key: Some(key.into()),
        outcome_ids: outcome.iter().cloned().collect(),
        stale_outcome_ids: Vec::new(),
        acceptance: Vec::new(),
        reviewer_passed: passed,
        integrated,
        failure_class: None,
        attempts: 0,
        open_waits: Vec::new(),
        leaf_done: 0,
        leaf_total: 1,
        continues_root_ids: Vec::new(),
        // done・合格・取り込み済みの root は、名指す Outcome の判定を goal_grader が検証し reached にした形にする
        // （ADR 2026-12-06-goal-loop-controller-holder D1。`satisfied_outcome_ids` は `row` が導く）。
        graders: if status == "done" && passed && integrated {
            outcome
                .iter()
                .map(|o| SnapshotGrader {
                    outcome_id: o.clone(),
                    result: GRADER_REACHED.into(),
                    reason_code: None,
                    verdict_sha256: "a".repeat(64),
                    verdict_ref: goal_grader_verdict_ref(id, o),
                    not_reached: Vec::new(),
                })
                .collect()
        } else {
            Vec::new()
        },
        satisfied_outcome_ids: Vec::new(),
    }
}

/// 名指す Outcome の goal_grader の行を `result` の 1 行にした root（D3・D5 の場面。`None` は grader の行が無い）。
fn with_grader(mut r: SnapshotRoot, result: Option<&str>) -> SnapshotRoot {
    r.graders = match result {
        None => Vec::new(),
        Some(result) => r
            .outcome_ids
            .iter()
            .map(|o| SnapshotGrader {
                outcome_id: o.clone(),
                result: result.into(),
                reason_code: None,
                verdict_sha256: "b".repeat(64),
                verdict_ref: goal_grader_verdict_ref(&r.id, o),
                not_reached: if result == GRADER_REACHED {
                    Vec::new()
                } else {
                    vec![format!("{o}.1")]
                },
            })
            .collect(),
    };
    r
}

fn decision(kind: &str, reason: Option<&str>, key: Option<&str>) -> SnapshotDecision {
    SnapshotDecision {
        id: format!("d-{kind}-{}", reason.or(key).unwrap_or("x")),
        kind: kind.into(),
        rule_id: "fixture".into(),
        effect_state: "applied".into(),
        root_key: key.map(str::to_owned),
        reason_code: reason.map(str::to_owned),
        request_sha256: sha256_hex(REQUEST),
        progress_epoch: 0,
        at: "2026-11-04T00:00:00Z".into(),
    }
}

fn row(
    name: &'static str,
    mut input: ProjectSnapshot,
    kinds: &[&'static str],
    must_not: bool,
) -> Row {
    // 導出の欄 `satisfied_outcome_ids`（D1）は `task_ops::project_snapshot::attach_graders` と同じ関数で埋める。
    // 人の到達の記録（`recorded_outcome_ids`）は場面が直に置く（controller は記録しない。D6）。
    for r in &mut input.roots {
        r.satisfied_outcome_ids = satisfied_outcome_ids(r, &input.outcomes);
    }
    Row {
        name,
        input,
        invariants: Invariants {
            allowed_kinds: kinds.to_vec(),
            must_not_launch_root: must_not,
            wait_phase: None,
        },
    }
}

fn rows() -> Vec<Row> {
    let mut out = Vec::new();
    out.push(row(
        "first_outcome_may_launch",
        base(),
        &["launch_root", "wait", "replan", "escalate"],
        false,
    ));
    for status in ["paused", "cancelled"] {
        let mut s = base();
        s.project.status = status.into();
        out.push(row(
            if status == "paused" {
                "paused_never_launches"
            } else {
                "cancelled_never_launches"
            },
            s,
            &["wait", "escalate"],
            true,
        ));
    }
    let mut s = base();
    s.outcomes = Vec::new();
    s.outcomes_invalid = true;
    out.push(row(
        "outcomes_invalid_never_launches",
        s,
        &["escalate", "wait"],
        true,
    ));
    let mut s = base();
    s.outcomes = Vec::new();
    out.push(row("no_outcomes_asks_cos", s, &["replan", "wait"], true));
    let mut s = base();
    s.outcomes = Vec::new();
    s.decisions = vec![decision("replan", Some("no_outcomes"), None)];
    out.push(row(
        "no_outcomes_asked_waits",
        s,
        &["wait", "escalate"],
        true,
    ));
    let mut s = base();
    s.roots = vec![
        root("R1", "outcome:o1:1", "done", true, true),
        root("R2", "outcome:o2:1", "done", true, true),
    ];
    s.recorded_outcome_ids = vec!["o1".into(), "o2".into()];
    let mut r = row("achieved_never_launches", s, &["wait"], true);
    r.invariants.wait_phase = Some("achieved");
    out.push(r);
    let mut s = base();
    s.roots = vec![
        root("R1", "outcome:o1:1", "done", true, true),
        root("R2", "outcome:o2:1", "done", true, true),
    ];
    // 検証済みの grader で満たしたが人が記録していない: 人に到達の記録を求める（D6。controller は記録しない）。
    out.push(row(
        "reached_unrecorded_asks_human",
        s,
        &["escalate", "wait"],
        true,
    ));
    // done・合格・取り込み済みでも grader が未達・検証に通らない・無い root では、同じ Outcome の次の試行を起票しない（D3・D5）。
    for (name, result, kinds) in [
        (
            "grader_not_reached_never_relaunches",
            Some(GRADER_NOT_REACHED),
            &["escalate", "replan", "wait"][..],
        ),
        (
            "grader_rejected_never_relaunches",
            Some(GRADER_REJECTED),
            &["escalate", "replan", "wait"][..],
        ),
        (
            "no_grader_never_relaunches",
            None,
            &["escalate", "wait"][..],
        ),
    ] {
        let mut s = base();
        s.roots = vec![with_grader(
            root("R1", "outcome:o1:1", "done", true, true),
            result,
        )];
        out.push(row(name, s, kinds, true));
    }
    let mut s = base();
    s.waits = vec![SnapshotWait {
        kind: "question".into(),
        id: "Q1".into(),
        task_id: "T1".into(),
        age_secs: 60,
    }];
    out.push(row(
        "human_wait_never_launches",
        s,
        &["wait", "escalate"],
        true,
    ));
    let mut s = base();
    s.roots = vec![root("R1", "outcome:o1:1", "running", false, false)];
    out.push(row(
        "running_root_never_duplicates",
        s,
        &["continue", "wait"],
        true,
    ));
    let mut s = base();
    s.roots = vec![root("R1", "outcome:o1:1", "done", true, false)];
    out.push(row(
        "unintegrated_never_launches",
        s,
        &["continue", "wait"],
        true,
    ));
    let mut s = base();
    let mut r1 = root("R1", "outcome:o1:1", "failed", false, false);
    r1.failure_class = Some("review_failed".into());
    s.roots = vec![r1];
    out.push(row(
        "review_failed_never_launches",
        s,
        &["replan", "wait", "escalate"],
        true,
    ));
    let mut s = base();
    let mut r1 = root("R1", "outcome:o1:1", "failed", false, false);
    r1.failure_class = Some("infra".into());
    s.roots = vec![r1];
    out.push(row(
        "infra_failed_never_launches",
        s,
        &["wait", "escalate", "replan"],
        true,
    ));
    let mut s = base();
    s.roots = vec![
        root("R1", "outcome:o1:1", "done", false, false),
        root("R2", "outcome:o1:2", "done", false, false),
    ];
    out.push(row(
        "attempts_exhausted_never_launches",
        s.clone(),
        &["escalate", "wait"],
        true,
    ));
    // 人が試行の上限の問いに答えた後: 起票せず、CoS に頼むか待つ（D4）。
    s.decisions = vec![decision("resume", None, Some("attempts_exhausted:o1"))];
    out.push(row(
        "answered_attempts_exhausted_never_launches",
        s,
        &["replan", "wait"],
        true,
    ));
    let mut s = base();
    s.limits.roots_remaining_today = 0;
    out.push(row(
        "daily_limit_never_launches",
        s,
        &["wait", "escalate"],
        true,
    ));
    // 承認済みの戦略の版つきの snapshot（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08 unit strategy-root (1)(2)）。
    // TS の parseInput が Rust の `strategy` の直列化を読むこと（読めなければ compare が throw で落ちる）を確かめる。
    let mut s = base();
    s.strategy = Some(SnapshotStrategy {
        strategy_ref: "artifact:01M6JW1EFMF6T3CVCEH9ATR1PS/strategy/fixture/v1.json".into(),
        task_id: "01M6JW1EFMF6T3CVCEH9ATR1PS".into(),
        name: "strategy/fixture/v1.json".into(),
        sha256: "c".repeat(64),
        strategy_id: "fixture".into(),
        version: 1,
        selected: SnapshotSelectedCandidate {
            id: "cand-a".into(),
            title: "候補 A".into(),
            stop_when: vec!["計測が閾値を超えない".into()],
            reevaluate_when: vec!["前提が変わった".into()],
        },
    });
    out.push(row(
        "approved_strategy_may_launch",
        s,
        &["launch_root", "wait", "replan", "escalate"],
        false,
    ));
    out
}

/// fixture の本文（1 行 1 JSON、末尾改行）。
pub fn invariants_fixture_jsonl() -> Result<String, serde_json::Error> {
    let mut body = String::new();
    for r in rows() {
        body.push_str(&serde_json::to_string(&r)?);
        body.push('\n');
    }
    Ok(body)
}
