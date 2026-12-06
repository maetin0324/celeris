//! ADR 2026-12-06-goal-loop-controller-holder D1・D5 の試験（prefix `goal_loop_reach_`）: snapshot の `graders` を root の
//! 最後の final review が書いた goal_grader の結果（events と成果物の file）から読み、`root_satisfies` は検証済みの判定が
//! reached のときだけ真になる。
//!
//! 守る不変条件: done・合格・取り込み済み（`root_delivers`）の root でも、grader 無し・検証不合格・未達・goal 不一致の
//! Outcome は到達にならない。base の試験は `root_satisfies` を done・合格・取り込みだけで真にする形で、grader の判定を
//! 入力に持たないため、この食い違いを検出できない。

use time::OffsetDateTime;

use super::checkpoint_tests::{roots, snapshot_with};
use super::*;
use crate::add::{NewTaskSpec, create_task};

const OUTCOME: &str = "o1";
const REVIEW_RUN: &str = "review-run";

/// done の root 1 件。acceptance は Outcome `o1` の文 `A` を含む（`root_delivers` が真になる形）。
fn done_root(store: &SqliteStore) -> Task {
    let spec: NewTaskSpec = serde_json::from_value(serde_json::json!({
        "title": "t", "objective": "o",
        "acceptance": [{"text": "A", "type": "reviewer"}]
    }))
    .expect("spec");
    let mut task = create_task(store, spec, OffsetDateTime::now_utc()).expect("task");
    task.status = Status::Done;
    task
}

fn outcome() -> Outcome {
    Outcome {
        id: OUTCOME.into(),
        title: "t".into(),
        acceptance: vec!["A".into()],
        depends_on: vec![],
        priority: 0,
        source: "roadmap".into(),
        checks: vec![],
    }
}

/// goal_grader の結果の本文（dispatcher が書く `celeris.goal-grader-result/1` の形）。
fn result_json(result: &str, reason: Option<&str>, not_reached: &[&str]) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "schema": pp::GOAL_GRADER_RESULT_SCHEMA,
        "outcome_id": OUTCOME,
        "result": result,
        "reason_code": reason,
        "verdict_sha256": "b".repeat(64),
        "bundle_sha256": "c".repeat(64),
        "grader_script_sha256": "d".repeat(64),
        "check_exit": 0,
        "achieved": result == pp::GRADER_REACHED,
        "goal_match": reason != Some("goal_mismatch"),
        "not_reached": not_reached,
        "checked_at": "2026-12-06T00:00:00Z",
    }))
    .expect("json")
}

/// root の足回りに `body` を置き、`run` の `ArtifactProduced` を積む。`sha256` は event に書く値（`None` なら本文の値）。
fn put_result(
    store: &SqliteStore,
    dir: &std::path::Path,
    task: &Task,
    run: &str,
    body: &[u8],
    sha256: Option<String>,
) {
    let ws = crate::workspace::local_dir(store, &roots(dir), task).expect("workspace");
    let name = format!("{}/{OUTCOME}/result.json", pp::GOAL_GRADER_DIR);
    let rel = format!("artifacts/{name}");
    std::fs::create_dir_all(ws.join(&rel).parent().expect("parent")).expect("dir");
    std::fs::write(ws.join(&rel), body).expect("write");
    store
        .append_event(
            task.id,
            &Event::ArtifactProduced {
                run_id: run.into(),
                artifact: task_core::ArtifactRef {
                    name,
                    path: rel,
                    sha256: sha256
                        .unwrap_or_else(|| task_core::script_compare::sha256_digest(body)),
                    kind: "file".into(),
                    declared: false,
                },
            },
        )
        .expect("artifact");
}

/// final review の記録（判定と goal_grader の `ReviewCommandChecked`、同じ run）。
fn review(store: &SqliteStore, task: &Task, run: &str) {
    for e in [
        Event::ReviewVerdict {
            run_id: run.into(),
            criterion_idx: 0,
            pass: true,
            reason: "ok".into(),
        },
        Event::ReviewCommandChecked {
            run_id: run.into(),
            criterion_idx: 1,
            cmd: "python3 -I grader_input.py check-verdict".into(),
            expect_exit: 0,
            exit: Some(0),
            timed_out: false,
            pass: true,
        },
    ] {
        store.append_event(task.id, &e).expect("review");
    }
}

/// `root_row` の行（合格・取り込み済みの形にそろえる。D1 の条件だけを比べる）。
fn delivered_row(store: &SqliteStore, task: &Task) -> pp::SnapshotRoot {
    let mut r = root_row(
        store,
        task,
        None,
        OffsetDateTime::now_utc(),
        &mut Vec::new(),
    )
    .expect("row");
    r.reviewer_passed = true;
    r.integrated = true;
    r
}

/// Outcome `o1`（acceptance `A`）の snapshot に root 1 件を置き、足回りの基準を渡して [`attach_graders`] で読んだ行。
fn row(store: &SqliteStore, dir: &std::path::Path, task: &Task) -> pp::SnapshotRoot {
    let mut snapshot = snapshot_with(Vec::new());
    snapshot.roots = vec![delivered_row(store, task)];
    attach_graders(store, &roots(dir), &mut snapshot).expect("graders");
    snapshot.roots.remove(0)
}

/// 1 通りの入力（結果の本文。`None` は grader 無し）の root の行。
fn case(body: Option<Vec<u8>>) -> pp::SnapshotRoot {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = SqliteStore::open_in_memory().expect("store");
    let task = done_root(&store);
    review(&store, &task, REVIEW_RUN);
    if let Some(body) = body {
        put_result(&store, dir.path(), &task, REVIEW_RUN, &body, None);
    }
    row(&store, dir.path(), &task)
}

fn assert_not_reached(r: &pp::SnapshotRoot, what: &str) {
    let o = outcome();
    assert!(pp::root_delivers(r, &o), "{what}: done・合格・取り込み済み");
    assert!(!pp::root_satisfies(r, &o), "{what}: 到達にしない");
    assert!(r.satisfied_outcome_ids.is_empty(), "{what}");
}

#[test]
fn goal_loop_reach_no_grader_is_not_reached() {
    let r = case(None);
    assert!(r.graders.is_empty(), "結果の無い Outcome は行を作らない");
    assert_not_reached(&r, "grader 無し");
}

#[test]
fn goal_loop_reach_rejected_verdict_is_not_reached() {
    let r = case(Some(result_json(
        pp::GRADER_REJECTED,
        Some("verdict_rejected"),
        &[],
    )));
    assert_eq!(r.graders.len(), 1);
    assert_eq!(r.graders[0].result, pp::GRADER_REJECTED);
    assert_eq!(
        r.graders[0].reason_code.as_deref(),
        Some("verdict_rejected")
    );
    assert_not_reached(&r, "検証不合格");
}

#[test]
fn goal_loop_reach_not_reached_verdict_is_not_reached() {
    let r = case(Some(result_json(
        pp::GRADER_NOT_REACHED,
        None,
        &["c2", "c3"],
    )));
    assert_eq!(r.graders[0].result, pp::GRADER_NOT_REACHED);
    assert_eq!(r.graders[0].not_reached, vec!["c2", "c3"]);
    assert_eq!(r.graders[0].verdict_sha256, "b".repeat(64));
    assert_not_reached(&r, "未達");
}

#[test]
fn goal_loop_reach_goal_mismatch_is_not_reached() {
    let r = case(Some(result_json(
        pp::GRADER_REJECTED,
        Some("goal_mismatch"),
        &[],
    )));
    assert_eq!(r.graders[0].reason_code.as_deref(), Some("goal_mismatch"));
    assert_not_reached(&r, "goal 不一致");
}

#[test]
fn goal_loop_reach_verified_reached_satisfies() {
    let r = case(Some(result_json(pp::GRADER_REACHED, None, &[])));
    let g = &r.graders[0];
    assert_eq!(g.result, pp::GRADER_REACHED);
    assert_eq!(
        g.verdict_ref,
        format!("artifact:{}/goal-grader/{OUTCOME}/verdict.json", r.id)
    );
    assert!(pp::root_satisfies(&r, &outcome()));
    assert_eq!(r.satisfied_outcome_ids, vec![OUTCOME]);
    // done・合格・取り込みのどれかが欠ければ、判定が reached でも満たさない（root_delivers が前提）。
    let mut not_integrated = r.clone();
    not_integrated.integrated = false;
    assert!(!pp::root_satisfies(&not_integrated, &outcome()));
    let mut stale = r;
    stale.stale_outcome_ids = vec![OUTCOME.into()];
    assert!(!pp::root_satisfies(&stale, &outcome()));
}

/// worker の run（`ReviewCommandChecked` を書かない）が同じ name の結果を置いても数えない。最後の review の run の結果
/// だけを読み、reopen の後は前の review の結果を捨てる。sha256 が event と違う結果は `result_unreadable` で到達にしない。
/// [`attach_graders`] を通さない行（`build` だけの読み口）は grader を持たず、到達にしない。
#[test]
fn goal_loop_reach_only_last_review_results_count() {
    let reached = result_json(pp::GRADER_REACHED, None, &[]);
    // worker の run の結果。
    let dir = tempfile::tempdir().expect("tempdir");
    let store = SqliteStore::open_in_memory().expect("store");
    let task = done_root(&store);
    put_result(&store, dir.path(), &task, "worker-run", &reached, None);
    review(&store, &task, REVIEW_RUN);
    let r = row(&store, dir.path(), &task);
    assert!(r.graders.is_empty(), "worker の run の結果は数えない");
    assert!(!pp::root_satisfies(&r, &outcome()));

    // reopen の後の review が結果を書かなければ、前の review の reached は残らない。
    let dir = tempfile::tempdir().expect("tempdir");
    let store = SqliteStore::open_in_memory().expect("store");
    let task = done_root(&store);
    review(&store, &task, REVIEW_RUN);
    put_result(&store, dir.path(), &task, REVIEW_RUN, &reached, None);
    store
        .append_event(
            task.id,
            &Event::Transitioned {
                from: Status::Done,
                to: Status::Ready,
                reason: "reopen".into(),
            },
        )
        .expect("reopen");
    review(&store, &task, "review-run-2");
    let r = row(&store, dir.path(), &task);
    assert!(r.graders.is_empty(), "前の review の結果は捨てる");

    // sha256 が event と違う。
    let dir = tempfile::tempdir().expect("tempdir");
    let store = SqliteStore::open_in_memory().expect("store");
    let task = done_root(&store);
    review(&store, &task, REVIEW_RUN);
    put_result(
        &store,
        dir.path(),
        &task,
        REVIEW_RUN,
        &reached,
        Some("0".repeat(64)),
    );
    let r = row(&store, dir.path(), &task);
    assert_eq!(r.graders[0].result, pp::GRADER_REJECTED);
    assert_eq!(
        r.graders[0].reason_code.as_deref(),
        Some(pp::GRADER_RESULT_UNREADABLE)
    );
    assert!(!pp::root_satisfies(&r, &outcome()));

    // `attach_graders` を通さない行は file を読まない（到達にしない側）。人の記録の根拠（`root_delivers`）は変わらない。
    let r = delivered_row(&store, &task);
    assert!(r.graders.is_empty());
    assert!(r.satisfied_outcome_ids.is_empty());
    assert!(!pp::root_satisfies(&r, &outcome()));
    assert!(pp::root_delivers(&r, &outcome()));
}
