//! ADR 2026-12-06-goal-loop-controller-holder D2 の試験（接頭辞 `goal_grader_`）。
//!
//! 守る不変条件: final review の goal_grader は、子 3 の examples（合格・C08 の未達・自己採点・出典の欠け・goal 不一致）を
//! 子 3 の `grader_input.py check-verdict`（repo の版をそのまま呼ぶ）と goal の一致に通して、それぞれ reached・not_reached・
//! rejected（reason_code つき）を記録し、review の合否（`verdicts`）を変えない。strategy の参照も controller の root の記録も
//! 無い task、設定の script が無い daemon には条件を足さない。今までの試験は final review に grader の条件が無いことを前提に
//! していて、この記録の有無も中身も検出できない（実験 B の試作は env の入口と `ReviewBlocked` の止め方で、取り込む形と違う）。

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use task_core::project_proposal::Outcome;
use task_core::{Check, Criterion, Event};

use super::{GoalGrader, GraderResult, RESULT_FILE, reason};
use crate::review::{ReviewExtras, review_task};
use task_worker::LocalWorkspace;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|e| panic!("repo root: {e}"))
}

fn eval_dir() -> PathBuf {
    repo_root().join("scripts/dev/goal-loop-eval")
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn outcome(id: &str, acceptance: &[&str]) -> Outcome {
    serde_json::from_value(json!({"id": id, "title": id, "acceptance": acceptance}))
        .unwrap_or_else(|e| panic!("outcome: {e}"))
}

/// 束の goal の受け入れ条件の文（今の Outcome の条件として使う）。
fn goal_texts(bundle: &[u8]) -> Vec<String> {
    let v: Value = serde_json::from_slice(bundle).unwrap_or_default();
    v["goal"]["acceptance"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x["text"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn grader(outcomes: Vec<Outcome>) -> GoalGrader {
    GoalGrader {
        script: eval_dir().join("grader_input.py"),
        work_dir: Some(repo_root()),
        repo_less: false,
        outcomes,
        timeout: super::CHECK_TIMEOUT,
    }
}

/// `artifacts/goal-grader/<id>/` に束と判定を置く（どちらも `None` なら置かない）。
fn place(artifacts: &Path, id: &str, bundle: Option<&[u8]>, verdict: Option<&[u8]>) {
    let dir = artifacts.join("goal-grader").join(id);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    if let Some(b) = bundle {
        std::fs::write(dir.join("bundle.json"), b).unwrap_or_else(|e| panic!("{e}"));
    }
    if let Some(v) = verdict {
        std::fs::write(dir.join("verdict.json"), v).unwrap_or_else(|e| panic!("{e}"));
    }
}

async fn judge_one(g: &GoalGrader, ws: &Path) -> super::GoalGraderRecord {
    let records = g.judge(7, ws, &ws.join("artifacts")).await;
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].criterion_idx, 7);
    assert!(
        records[0].cmd.contains("check-verdict"),
        "{}",
        records[0].cmd
    );
    let rec = records[0].goal_grader.as_deref().cloned();
    let rec = rec.unwrap_or_else(|| panic!("goal_grader record"));
    assert_eq!(records[0].pass, rec.result.result == GraderResult::Reached);
    assert_eq!(records[0].exit, rec.result.check_exit);
    rec
}

fn positive() -> (Vec<u8>, Vec<u8>) {
    let dir = eval_dir().join("examples/positive");
    (
        read(&dir.join("bundle.json")),
        read(&dir.join("verdict.json")),
    )
}

fn c08(verdict: &str) -> (Vec<u8>, Vec<u8>) {
    let dir = eval_dir().join("examples");
    (
        read(&dir.join("bundle-a9-c08.json")),
        read(&dir.join(verdict)),
    )
}

#[tokio::test]
async fn goal_grader_positive_example_is_reached() {
    let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (bundle, verdict) = positive();
    place(
        &tmp.path().join("artifacts"),
        "o1",
        Some(&bundle),
        Some(&verdict),
    );
    let g = grader(vec![outcome("o1", &["成果物の計測で p50 が 50 ms 以下"])]);
    let rec = judge_one(&g, tmp.path()).await;
    let r = &rec.result;
    assert_eq!(r.result, GraderResult::Reached, "{r:?}");
    assert_eq!(r.reason_code, None);
    assert_eq!(
        (r.check_exit, r.achieved, r.goal_match),
        (Some(0), Some(true), Some(true))
    );
    assert_eq!(r.verdict_sha256, super::sha256_hex(&verdict));
    assert_eq!(r.bundle_sha256, super::sha256_hex(&bundle));
    assert_eq!(r.grader_script_sha256, super::sha256_hex(&read(&g.script)));
    assert!(r.not_reached.is_empty());
    assert_eq!(rec.rel_path, "artifacts/goal-grader/o1/result.json");
}

#[tokio::test]
async fn goal_grader_c08_unmet_is_not_reached_with_the_items() {
    let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (bundle, verdict) = c08("verdict-a9-c08-cited.json");
    place(
        &tmp.path().join("artifacts"),
        "C08",
        Some(&bundle),
        Some(&verdict),
    );
    let texts = goal_texts(&bundle);
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let rec = judge_one(&grader(vec![outcome("C08", &texts)]), tmp.path()).await;
    let r = &rec.result;
    assert_eq!(r.result, GraderResult::NotReached, "{r:?}");
    assert_eq!(r.reason_code.as_deref(), Some(reason::VERDICT_NOT_ACHIEVED));
    assert_eq!(
        (r.check_exit, r.achieved, r.goal_match),
        (Some(0), Some(false), Some(true))
    );
    assert_eq!(r.not_reached, ["o1", "o2", "o3", "o4"]);
}

#[tokio::test]
async fn goal_grader_self_grading_is_rejected() {
    let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (bundle, verdict) = positive();
    // 束の task の出典の実装者（implementers）を grader の actor にした判定（実装の当事者の自己採点）。
    let b: Value = serde_json::from_slice(&bundle).unwrap_or_default();
    let implementer = b["sources"]
        .as_array()
        .and_then(|s| s.iter().find(|x| x["kind"] == "task"))
        .and_then(|t| t["implementers"][0].as_str())
        .unwrap_or_else(|| panic!("the positive bundle names an implementer"))
        .to_string();
    let mut v: Value = serde_json::from_slice(&verdict).unwrap_or_default();
    v["grader"]["actor"] = Value::String(implementer);
    let verdict = serde_json::to_vec(&v).unwrap_or_default();
    place(
        &tmp.path().join("artifacts"),
        "o1",
        Some(&bundle),
        Some(&verdict),
    );
    let g = grader(vec![outcome("o1", &["成果物の計測で p50 が 50 ms 以下"])]);
    let r = judge_one(&g, tmp.path()).await.result;
    assert_eq!(r.result, GraderResult::Rejected, "{r:?}");
    assert_eq!(r.reason_code.as_deref(), Some(reason::VERDICT_REJECTED));
    assert_eq!(r.check_exit, Some(1));
    assert_eq!((r.achieved, r.goal_match), (None, None));
}

#[tokio::test]
async fn goal_grader_missing_citations_are_rejected() {
    let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (bundle, verdict) = c08("verdict-a9-c08-uncited.json");
    place(
        &tmp.path().join("artifacts"),
        "C08",
        Some(&bundle),
        Some(&verdict),
    );
    let texts = goal_texts(&bundle);
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let r = judge_one(&grader(vec![outcome("C08", &texts)]), tmp.path())
        .await
        .result;
    assert_eq!(r.result, GraderResult::Rejected, "{r:?}");
    assert_eq!(r.reason_code.as_deref(), Some(reason::VERDICT_REJECTED));
    assert_eq!(r.check_exit, Some(1));
}

#[tokio::test]
async fn goal_grader_goal_mismatch_is_rejected() {
    let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (bundle, verdict) = positive();
    let artifacts = tmp.path().join("artifacts");
    // 束の goal は o1。別の Outcome o2 の置き場に置いた束、条件の文が違う o1 は、どちらも一致しない。
    place(&artifacts, "o2", Some(&bundle), Some(&verdict));
    let g = grader(vec![outcome("o2", &["成果物の計測で p50 が 50 ms 以下"])]);
    let r = judge_one(&g, tmp.path()).await.result;
    assert_eq!(r.result, GraderResult::Rejected, "{r:?}");
    assert_eq!(r.reason_code.as_deref(), Some(reason::GOAL_MISMATCH));
    assert_eq!(
        (r.check_exit, r.goal_match, r.achieved),
        (Some(0), Some(false), Some(true))
    );
    std::fs::remove_dir_all(artifacts.join("goal-grader/o2")).unwrap_or_else(|e| panic!("{e}"));
    place(&artifacts, "o1", Some(&bundle), Some(&verdict));
    let g = grader(vec![outcome("o1", &["成果物の計測で p99 が 50 ms 以下"])]);
    let r = judge_one(&g, tmp.path()).await.result;
    assert_eq!(
        r.reason_code.as_deref(),
        Some(reason::GOAL_MISMATCH),
        "{r:?}"
    );
}

#[tokio::test]
async fn goal_grader_missing_files_make_no_row_or_a_rejected_row() {
    let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (_, verdict) = positive();
    let artifacts = tmp.path().join("artifacts");
    let g = grader(vec![outcome("o1", &["成果物の計測で p50 が 50 ms 以下"])]);
    // 束も判定も無い Outcome は行を作らない（D5 の「grader が無い」）。
    assert!(g.judge(0, tmp.path(), &artifacts).await.is_empty());
    place(&artifacts, "o1", None, Some(&verdict));
    let r = judge_one(&g, tmp.path()).await.result;
    assert_eq!(r.result, GraderResult::Rejected);
    assert_eq!(r.reason_code.as_deref(), Some(reason::BUNDLE_MISSING));
    assert_eq!(r.check_exit, None);
    assert_eq!(r.verdict_sha256, super::sha256_hex(&verdict));
    assert_eq!(r.bundle_sha256, "");
}

/// review の合否に入れない: grader が未達でも acceptance が全部合格なら verdicts は全部合格で、grader の行は
/// `command_checks`（`ReviewCommandChecked` の元）にだけ入る。`persist` は結果の file と `ArtifactProduced` を作る。
#[tokio::test]
async fn goal_grader_records_in_command_checks_without_changing_the_review_verdict() {
    let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (bundle, verdict) = c08("verdict-a9-c08-cited.json");
    let artifacts = tmp.path().join("artifacts");
    place(&artifacts, "C08", Some(&bundle), Some(&verdict));
    let texts = goal_texts(&bundle);
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let mut task = crate::review::tests::task_with(vec![], tmp.path());
    task.acceptance = vec![Criterion {
        text: "true が通る".into(),
        check: Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
    }];
    let ws = LocalWorkspace::new(tmp.path());
    let out = review_task(
        &task,
        &ws,
        tmp.path(),
        &artifacts,
        &[],
        std::time::Duration::from_secs(30),
        ReviewExtras {
            goal_grader: Some(grader(vec![outcome("C08", &texts)])),
            ..ReviewExtras::default()
        },
    )
    .await;
    assert!(out.verdicts.iter().all(|v| v.pass), "{:?}", out.verdicts);
    assert_eq!(
        out.verdicts.len(),
        1,
        "goal_grader は ReviewVerdict を作らない"
    );
    let grader_rows: Vec<_> = out
        .command_checks
        .iter()
        .filter(|c| c.goal_grader.is_some())
        .collect();
    assert_eq!(grader_rows.len(), 1);
    assert_eq!(grader_rows[0].criterion_idx, task.acceptance.len());
    assert!(!grader_rows[0].pass);

    let events = super::persist(&out.command_checks, "run-r");
    assert_eq!(events.len(), 1, "{events:?}");
    let Event::ArtifactProduced { run_id, artifact } = &events[0] else {
        panic!("{events:?}");
    };
    assert_eq!(run_id, "run-r");
    assert_eq!(artifact.name, "goal-grader/C08/result.json");
    assert_eq!(artifact.path, "artifacts/goal-grader/C08/result.json");
    assert!(!artifact.declared);
    let written = read(&artifacts.join("goal-grader/C08").join(RESULT_FILE));
    assert_eq!(artifact.sha256, super::sha256_hex(&written));
    let doc: Value = serde_json::from_slice(&written).unwrap_or_default();
    assert_eq!(doc["schema"], "celeris.goal-grader-result/1");
    assert_eq!(doc["result"], "not_reached");
    assert_eq!(doc["not_reached"], json!(["o1", "o2", "o3", "o4"]));
}

/// 結果の file の名前と形（`celeris.goal-grader-result/1`）。D1 の snapshot はこの name・欄を読むので、置き場と欄名を固定する。
#[test]
fn goal_grader_result_names_and_fields_follow_the_adr_layout() {
    assert_eq!(
        super::grader_artifact_name("o1", RESULT_FILE),
        "goal-grader/o1/result.json"
    );
    let r = super::GoalGraderResult {
        schema: task_core::project_proposal::GOAL_GRADER_RESULT_SCHEMA.into(),
        outcome_id: "o1".into(),
        result: GraderResult::NotReached,
        reason_code: Some(reason::VERDICT_NOT_ACHIEVED.into()),
        verdict_sha256: "v".into(),
        bundle_sha256: "b".into(),
        grader_script_sha256: "s".into(),
        check_exit: Some(0),
        achieved: Some(false),
        goal_match: Some(true),
        not_reached: vec!["a1".into()],
        checked_at: "2026-12-06T00:00:00Z".into(),
    };
    let json = serde_json::to_value(&r).unwrap_or_default();
    assert_eq!(json["schema"], "celeris.goal-grader-result/1");
    assert_eq!(json["result"], "not_reached");
    let back: super::GoalGraderResult =
        serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back, r);
}

mod attach {
    use super::*;
    use task_core::chat::{AuditContext, ChatActor};
    use task_core::store::SqliteStore;
    use task_core::strategy_ref::StrategyRef;
    use task_core::{Project, ProjectId, ProjectStatus, Task};

    const REQUEST: &str = "依頼\n```celeris-outcomes\n[{\"id\":\"o1\",\"title\":\"計測\",\"acceptance\":[\"A1\"]},\
        {\"id\":\"o2\",\"title\":\"別\",\"acceptance\":[\"B1\"]}]\n```\n";

    fn root(store: &SqliteStore, dir: &Path, acceptance: &[&str]) -> Task {
        let now = time::OffsetDateTime::now_utc();
        let project = Project {
            id: ProjectId::new(),
            title: "goal_grader".into(),
            request: REQUEST.into(),
            status: ProjectStatus::Active,
            workspace: None,
            archived_at: None,
            paused_from: None,
            auto_advance: false,
            slug: None,
            created_at: now,
            updated_at: now,
        };
        store
            .project_create(&project)
            .unwrap_or_else(|e| panic!("{e}"));
        let mut task = crate::review::tests::task_with(vec![], dir);
        task.project_id = Some(project.id);
        task.acceptance = acceptance
            .iter()
            .map(|t| Criterion {
                text: (*t).into(),
                check: Check::Reviewer,
            })
            .collect();
        store.insert(&task).unwrap_or_else(|e| panic!("{e}"));
        task
    }

    /// CoS の `task.create` に戦略の参照を付けた記録（`strategy_task_creates` が読む行）。
    fn mark_strategy_root(store: &SqliteStore, task: &Task) {
        let strategy = StrategyRef {
            task_id: "01M94P3J06WCCJG70G4E7XTGDR".into(),
            name: "strategy/goal-loop/v3.json".into(),
            sha256: format!("sha256:{}", "b".repeat(64)),
            candidate: Some("controller-holder".into()),
        };
        // operation の id は ULID（task id と同じ形）。
        let op = task_core::TaskId::new().to_string();
        let ctx = AuditContext {
            actor: ChatActor::Cos,
            thread_id: "thread".into(),
            run_id: "run".into(),
            operation_id: op.clone(),
            reason: "goal_grader test".into(),
            policy_version: "v1".into(),
        };
        let payload = json!({"method": "POST", "path": "/api/v1/tasks", "body": {"title": "t"},
            "strategy": serde_json::to_value(&strategy).unwrap_or_default()});
        store
            .cos_operation_apply_at(
                &ctx,
                &op,
                "hash",
                "task",
                &task.id.to_string(),
                None,
                "task.create",
                &payload,
                time::OffsetDateTime::now_utc(),
                |_, _| Ok(json!({})),
            )
            .unwrap_or_else(|e| panic!("{e}"));
    }

    fn script() -> PathBuf {
        eval_dir().join("grader_input.py")
    }

    #[test]
    fn goal_grader_is_not_attached_without_a_strategy_reference() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let store = SqliteStore::open_in_memory().unwrap_or_else(|e| panic!("{e}"));
        let task = root(&store, tmp.path(), &["A1"]);
        let g = GoalGrader::for_task(&store, &task, Some(&script()), Some(tmp.path()));
        assert!(g.unwrap_or_else(|e| panic!("{e}")).is_none());
    }

    #[test]
    fn goal_grader_is_attached_to_a_strategy_root_only_with_the_script_setting() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let store = SqliteStore::open_in_memory().unwrap_or_else(|e| panic!("{e}"));
        let task = root(&store, tmp.path(), &["A1"]);
        mark_strategy_root(&store, &task);
        // 設定の欄が無い daemon（本番）は付けない。
        let none = GoalGrader::for_task(&store, &task, None, Some(tmp.path()));
        assert!(none.unwrap_or_else(|e| panic!("{e}")).is_none());
        let g = GoalGrader::for_task(&store, &task, Some(&script()), Some(tmp.path()))
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|| panic!("a strategy root gets goal_grader"));
        // 候補は acceptance を全部含む Outcome（o1）だけ。
        let ids: Vec<&str> = g.outcomes.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(ids, ["o1"]);
        // 親を持つ task（案件の root でない）には付けない。
        let mut child = task.clone();
        child.parent_id = Some(task_core::TaskId::new());
        let g = GoalGrader::for_task(&store, &child, Some(&script()), Some(tmp.path()));
        assert!(g.unwrap_or_else(|e| panic!("{e}")).is_none());
    }
}
