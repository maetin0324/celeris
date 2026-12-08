//! ADR 2026-12-06-goal-loop-controller-holder D2 の試験（接頭辞 `goal_grader_`）。
//!
//! 守る不変条件: final review の goal_grader は、子 3 の examples（合格・C08 の未達・自己採点・出典の欠け・goal 不一致）を
//! 子 3 の `grader_input.py check-verdict`（repo の版をそのまま呼ぶ）と goal の一致に通して、それぞれ reached・not_reached・
//! rejected（reason_code つき）を記録し、review の合否（`verdicts`）を変えない。strategy の参照も controller の root の記録も
//! 無い task、設定の script が無い daemon には条件を足さない。今までの試験は final review に grader の条件が無いことを前提に
//! していて、この記録の有無も中身も検出できない（実験 B の試作は env の入口と `ReviewBlocked` の止め方で、取り込む形と違う）。
//!
//! ADR 2026-12-07-goal-loop-real-llm-loop D1 から、束と判定はこの review の reviewer run が書く。上の試験は examples の束の
//! `bundle_id` を reviewer run の形（`review:<run id>:<outcome id>`）に置き直し（[`bound`]）、`judge` に同じ reviewer run id を
//! 渡す。結び付けの試験は接頭辞 `goal_grader_reviewer_`（下の `mod reviewer`）。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{Value, json};
use task_core::project_proposal::Outcome;
use task_core::{Check, Criterion, Event};
use task_worker::protocol::RunRequest;
use task_worker::{
    AdapterError, AdapterSetting, AdapterSettings, Configured, EventSink, LocalWorkspace,
    RunLimits, RunOutcome, Terminal, WorkerAdapter,
};

use super::{GoalGrader, GraderResult, RESULT_FILE, reason};
use crate::review::{REVIEW_FILE_NAME, ReviewExtras, ReviewerRunRecord, review_task};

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
        implementers: Vec::new(),
        timeout: super::CHECK_TIMEOUT,
    }
}

/// 上の試験の reviewer run id（`judge_one` が `judge` に渡す）。
const REVIEWER_RUN: &str = "rev-1";

/// D1 の結び付け: 束の `bundle_id` を `review:<run_id>:<outcome_id>` に置き直し、判定の `bundle_sha256` を置き直した束の
/// byte の sha256 にする（ほかの欄は変えない）。
fn bound(bundle: &[u8], verdict: &[u8], run_id: &str, outcome_id: &str) -> (Vec<u8>, Vec<u8>) {
    let mut b: Value = serde_json::from_slice(bundle).unwrap_or_else(|e| panic!("bundle: {e}"));
    b["bundle_id"] = Value::String(super::reviewer_bundle_id(run_id, outcome_id));
    let bundle = serde_json::to_vec_pretty(&b).unwrap_or_else(|e| panic!("{e}"));
    let mut v: Value = serde_json::from_slice(verdict).unwrap_or_else(|e| panic!("verdict: {e}"));
    v["bundle_sha256"] = Value::String(super::sha256_hex(&bundle));
    let verdict = serde_json::to_vec_pretty(&v).unwrap_or_else(|e| panic!("{e}"));
    (bundle, verdict)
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
    judge_as(g, ws, Some(REVIEWER_RUN)).await
}

/// この review の reviewer run（結果のある run）の記録。
fn ran(run_id: &str) -> ReviewerRunRecord {
    ReviewerRunRecord {
        run_id: run_id.into(),
        outcome: "done: reviewed".into(),
        usage: None,
    }
}

async fn judge_as(
    g: &GoalGrader,
    ws: &Path,
    reviewer_run: Option<&str>,
) -> super::GoalGraderRecord {
    let run = reviewer_run.map(ran);
    let records = g.judge(7, ws, &ws.join("artifacts"), run.as_ref()).await;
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

/// examples の陽性対照（Outcome o1、stub の判定）の束と判定（`bundle_id` は examples のまま）。
fn positive_raw() -> (Vec<u8>, Vec<u8>) {
    let dir = eval_dir().join("examples/positive");
    (
        read(&dir.join("bundle.json")),
        read(&dir.join("verdict.json")),
    )
}

/// [`positive_raw`] を [`REVIEWER_RUN`] に結び付けたもの。
fn positive() -> (Vec<u8>, Vec<u8>) {
    let (bundle, verdict) = positive_raw();
    bound(&bundle, &verdict, REVIEWER_RUN, "o1")
}

/// examples の C08（script の判定）を `run_id` に結び付けたもの。
fn c08_for(verdict: &str, run_id: &str) -> (Vec<u8>, Vec<u8>) {
    let dir = eval_dir().join("examples");
    let (bundle, verdict) = (
        read(&dir.join("bundle-a9-c08.json")),
        read(&dir.join(verdict)),
    );
    bound(&bundle, &verdict, run_id, "C08")
}

/// examples の C08 を [`REVIEWER_RUN`] に結び付けたもの。
fn c08(verdict: &str) -> (Vec<u8>, Vec<u8>) {
    c08_for(verdict, REVIEWER_RUN)
}

/// 陽性対照の判定を real_llm の reviewer の形（ADR 2026-12-07 D1）にし、`grader.run_id` を `verdict_run` にして、束を
/// `bundle_run` に結び付けたもの。
fn positive_real_llm(bundle_run: &str, verdict_run: &str) -> (Vec<u8>, Vec<u8>) {
    let (bundle, verdict) = positive_raw();
    let mut v: Value = serde_json::from_slice(&verdict).unwrap_or_default();
    v["grader"] = json!({"kind": "real_llm", "model": "claude-test", "run_id": verdict_run, "usd": 0,
        "wall_secs": null, "actor": format!("reviewer:{verdict_run}")});
    v["note"] = json!(
        "usd は grader の自己申告でない。費用は reviewer run の WorkerFinished.usage.cost_usd"
    );
    let verdict = serde_json::to_vec(&v).unwrap_or_default();
    bound(&bundle, &verdict, bundle_run, "o1")
}

/// stub reviewer が書く束と判定（Outcome の id、束、判定）を、env の `CELERIS_RUN_ID` から作る。
type WriteFiles = fn(&str) -> Vec<(&'static str, Vec<u8>, Vec<u8>)>;

/// 試験の stub reviewer（LLM 0）。`configure` で受けた env を持ち（後勝ち）、run の中で env の `CELERIS_RUN_ID` を読んで
/// `write` の束と判定を `goal-grader/<outcome id>/` に書き、受け取った criterion を全部合格にした `review.json` を書く。
/// `fail` なら書いた後に retryable の失敗（provider の失敗）で終わる。`seen` は run ごとの（要求、env）。
struct GraderReviewer {
    env: Vec<(String, String)>,
    write: Option<WriteFiles>,
    fail: bool,
    seen: Arc<Mutex<Vec<(RunRequest, Vec<(String, String)>)>>>,
}

type Seen = Arc<Mutex<Vec<(RunRequest, Vec<(String, String)>)>>>;

fn grader_reviewer(write: Option<WriteFiles>, fail: bool) -> (crate::review::ReviewerRun, Seen) {
    let seen: Seen = Arc::default();
    let adapter = Arc::new(GraderReviewer {
        env: Vec::new(),
        write,
        fail,
        seen: Arc::clone(&seen),
    });
    (crate::review::tests::reviewer_run(adapter), seen)
}

fn env_value<'a>(env: &'a [(String, String)], key: &str) -> Option<&'a str> {
    env.iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

#[async_trait]
impl WorkerAdapter for GraderReviewer {
    fn id(&self) -> &str {
        "stub-grader-reviewer"
    }
    fn configure(&self, settings: &AdapterSettings) -> Configured {
        let mut env = self.env.clone();
        settings.apply_env(&mut env);
        let (write, fail, seen) = (self.write, self.fail, Arc::clone(&self.seen));
        settings.configured(&[AdapterSetting::Env], move || {
            Arc::new(GraderReviewer {
                env,
                write,
                fail,
                seen,
            })
        })
    }
    async fn run(
        &self,
        req: RunRequest,
        _run_id: &str,
        _limits: RunLimits,
        _sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        let artifacts = req.artifacts_dir.clone();
        std::fs::create_dir_all(&artifacts).unwrap_or_else(|e| panic!("{e}"));
        let run_env = env_value(&self.env, task_ops::followup::ENV_RUN_ID);
        for (id, bundle, verdict) in self.write.zip(run_env).map_or(Vec::new(), |(w, r)| w(r)) {
            place(&artifacts, id, Some(&bundle), Some(&verdict));
        }
        let criteria = req.context.review.as_ref().map_or(&[][..], |r| &r.criteria);
        let verdicts: Vec<Value> = criteria
            .iter()
            .map(|c| json!({"criterion": c, "pass": true, "reason": "ok"}))
            .collect();
        std::fs::write(
            artifacts.join(REVIEW_FILE_NAME),
            json!({"verdicts": verdicts}).to_string(),
        )
        .unwrap_or_else(|e| panic!("review.json: {e}"));
        let lock = self.seen.lock();
        lock.unwrap_or_else(|e| panic!("{e}"))
            .push((req, self.env.clone()));
        let terminal = if self.fail {
            Terminal::Error {
                message: "provider overloaded".into(),
                retryable: true,
                usage: None,
            }
        } else {
            Terminal::Done {
                summary: "reviewed".into(),
                evidence: vec![],
                usage: None,
            }
        };
        Ok(RunOutcome {
            terminal,
            exit_code: Some(0),
        })
    }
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
    // 束の goal は o1。別の Outcome o2 の置き場に置いた束（`bundle_id` は o2 に結び付ける）、条件の文が違う o1 は、
    // どちらも一致しない。
    let (b2, v2) = bound(&bundle, &verdict, REVIEWER_RUN, "o2");
    place(&artifacts, "o2", Some(&b2), Some(&v2));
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
    // 束も判定も無い Outcome は行を作らない（D5 の「grader が無い」）。reviewer run が無くても同じ。
    assert!(
        g.judge(0, tmp.path(), &artifacts, Some(&ran(REVIEWER_RUN)))
            .await
            .is_empty()
    );
    assert!(g.judge(0, tmp.path(), &artifacts, None).await.is_empty());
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
    let (bundle, _) = c08("verdict-a9-c08-cited.json");
    let artifacts = tmp.path().join("artifacts");
    // 束と判定はこの review の reviewer run（stub）が自分の run id に結び付けて書く（ADR 2026-12-07 D1）。
    let (reviewer, _) = grader_reviewer(
        Some(|run| {
            let (b, v) = c08_for("verdict-a9-c08-cited.json", run);
            vec![("C08", b, v)]
        }),
        false,
    );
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
            reviewer: Some(reviewer),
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

    fn run_row(
        task: &Task,
        run_id: &str,
        role: task_core::RunIndexRole,
        at: &str,
    ) -> task_core::RunRow {
        task_core::RunRow {
            run_id: run_id.into(),
            task_id: task.id.to_string(),
            work_unit_id: None,
            role,
            seq: 1,
            status: task_core::RunIndexStatus::Running,
            adapter: None,
            model: None,
            account: None,
            session_id: None,
            checkpoint: None,
            usage: None,
            metrics: None,
            started_at: at.into(),
            finished_at: None,
        }
    }

    /// 不変条件（ADR 2026-12-07-goal-loop-real-llm-loop D1）: reviewer run への入力の implementers は対象 task の worker の run
    /// だけ（開始順。reviewer run を入れない）で、書く先は `goal-grader/<outcome id>/`。候補の Outcome が 0 件の root には
    /// goal_grader を付けない（その review の reviewer run の要否・持ち越しは従来どおり）。既存の試験は implementers も
    /// 0 件の候補の扱いも見ない。
    #[test]
    fn goal_grader_reviewer_request_lists_worker_runs_and_needs_a_candidate_outcome() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let store = SqliteStore::open_in_memory().unwrap_or_else(|e| panic!("{e}"));
        let task = root(&store, tmp.path(), &["A1"]);
        mark_strategy_root(&store, &task);
        use task_core::RunIndexRole::{Reviewer, Worker};
        for (id, role, at) in [
            ("run-w1", Worker, "2026-12-07T00:00:00Z"),
            ("run-r1", Reviewer, "2026-12-07T00:01:00Z"),
            ("run-w2", Worker, "2026-12-07T00:02:00Z"),
        ] {
            let row = run_row(&task, id, role, at);
            store.run_index_start(row).unwrap_or_else(|e| panic!("{e}"));
        }
        let g = GoalGrader::for_task(&store, &task, Some(&script()), Some(tmp.path()))
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|| panic!("a strategy root gets goal_grader"));
        assert_eq!(g.implementers, ["run-w1", "run-w2"]);
        let request = g.request();
        let dirs: Vec<(&str, &str)> = (request.outcomes.iter())
            .map(|o| (o.outcome_id.as_str(), o.dir.as_str()))
            .collect();
        assert_eq!(dirs, [("o1", "goal-grader/o1/")]);
        assert_eq!(request.implementers, ["run-w1", "run-w2"]);
        // acceptance が どの Outcome も覆わない strategy root は候補が 0 件で、goal_grader を付けない。
        let other = root(&store, tmp.path(), &["Z9"]);
        mark_strategy_root(&store, &other);
        let none = GoalGrader::for_task(&store, &other, Some(&script()), Some(tmp.path()));
        assert!(none.unwrap_or_else(|e| panic!("{e}")).is_none());
    }
}

/// ADR 2026-12-07-goal-loop-real-llm-loop D1 の試験（接頭辞 `goal_grader_reviewer_`）。reviewer は stub の adapter で LLM 0。
mod reviewer {
    use super::*;
    use crate::review::{
        ReviewOutcome, ReviewerRun, fresh_reviewer_run_required, reviewer_run_required,
    };
    use task_core::project_proposal::GoalGraderResult;

    const ACCEPTANCE: &str = "成果物の計測で p50 が 50 ms 以下";

    fn o1_grader() -> GoalGrader {
        let mut g = grader(vec![outcome("o1", &[ACCEPTANCE])]);
        g.implementers = vec!["run-worker-1".into()];
        g
    }

    /// reviewer の条件が 0 件の root の final review（acceptance は `extra` だけ）。
    async fn review_root(
        tmp: &Path,
        extra: Vec<Criterion>,
        reviewer: Option<ReviewerRun>,
        goal_grader: Option<GoalGrader>,
    ) -> ReviewOutcome {
        let mut task = crate::review::tests::task_with(vec![], tmp);
        task.acceptance = extra;
        let ws = LocalWorkspace::new(tmp);
        review_task(
            &task,
            &ws,
            tmp,
            &tmp.join("artifacts"),
            &[],
            std::time::Duration::from_secs(30),
            ReviewExtras {
                reviewer,
                goal_grader,
                ..ReviewExtras::default()
            },
        )
        .await
    }

    /// goal_grader の行がちょうど 1 件あり、その結果を返す。
    fn only_row(out: &ReviewOutcome) -> GoalGraderResult {
        let rows: Vec<_> = (out.command_checks.iter())
            .filter_map(|c| c.goal_grader.as_deref())
            .collect();
        assert_eq!(rows.len(), 1, "{:?}", out.command_checks);
        rows[0].result.clone()
    }

    fn seen_runs(seen: &Seen) -> Vec<(RunRequest, Vec<(String, String)>)> {
        seen.lock().unwrap_or_else(|e| panic!("{e}")).clone()
    }

    /// 不変条件: goal_grader の root は reviewer の条件が 0 件でも reviewer run を 1 回起こし、その run が env の
    /// `CELERIS_RUN_ID` で結び付けて書いた stub の判定は reached になる。reviewer run には候補の Outcome・書く先・
    /// implementers・固定の指示文の sha256 が `ReviewRequest.goal_grader` で渡る。既存の試験は試験が判定を置き reviewer run を
    /// 起こさない形で、reviewer run が書く経路も 0 件の条件で run が起きることも検出できない。
    #[tokio::test]
    async fn goal_grader_reviewer_stub_verdict_written_by_the_reviewer_run_is_reached() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (reviewer, seen) = grader_reviewer(
            Some(|run| {
                let (b, v) = positive_raw();
                let (b, v) = bound(&b, &v, run, "o1");
                vec![("o1", b, v)]
            }),
            false,
        );
        let out = review_root(tmp.path(), vec![], Some(reviewer), Some(o1_grader())).await;
        let runs = seen_runs(&seen);
        assert_eq!(runs.len(), 1, "reviewer run は 0 件の条件でも起きる");
        assert!(out.verdicts.is_empty(), "{:?}", out.verdicts);
        assert_eq!(
            out.reviewer_run.as_ref().map(|r| r.run_id.as_str()),
            Some("rev-1")
        );
        let r = only_row(&out);
        assert_eq!(r.result, GraderResult::Reached, "{r:?}");
        assert_eq!(r.reason_code, None);
        let review = runs[0].0.context.review.clone();
        let request = review
            .and_then(|r| r.goal_grader)
            .unwrap_or_else(|| panic!("ReviewRequest.goal_grader"));
        assert_eq!(request.outcomes.len(), 1);
        assert_eq!(request.outcomes[0].outcome_id, "o1");
        assert_eq!(request.outcomes[0].acceptance, [ACCEPTANCE]);
        assert_eq!(request.outcomes[0].dir, "goal-grader/o1/");
        assert_eq!(request.implementers, ["run-worker-1"]);
        assert_eq!(
            request.instruction_sha256,
            task_worker::change_rules::review::goal_grader_instruction_sha256()
        );
    }

    /// 不変条件: 実 LLM の reviewer が `grader.run_id` = 自分の run id（env の `CELERIS_RUN_ID`）で書いた real_llm の判定は
    /// check-verdict の real_llm の規則も通り reached になる。既存の試験の判定は stub・script だけで、real_llm の run id の照合を
    /// 通る形を検出できない。
    #[tokio::test]
    async fn goal_grader_reviewer_real_llm_verdict_with_its_run_id_is_reached() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (reviewer, _) = grader_reviewer(
            Some(|run| {
                let (b, v) = positive_real_llm(run, run);
                vec![("o1", b, v)]
            }),
            false,
        );
        let out = review_root(tmp.path(), vec![], Some(reviewer), Some(o1_grader())).await;
        let r = only_row(&out);
        assert_eq!(r.result, GraderResult::Reached, "{r:?}");
        assert_eq!((r.check_exit, r.achieved), (Some(0), Some(true)));
    }

    /// 不変条件: worker の run（や前の review）が review の前に置いた同じ名前の束と判定は、中身が check-verdict を通る形でも
    /// この review の reviewer run に結び付かないので rejected・`grader_run_mismatch` で、check-verdict は走らない。既存の
    /// 試験は置いた file をそのまま check-verdict に通すので、実装の当事者が置いた判定を数えてしまう穴を検出できない。
    #[tokio::test]
    async fn goal_grader_reviewer_worker_placed_verdict_is_rejected_as_run_mismatch() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let artifacts = tmp.path().join("artifacts");
        // worker の run が自分の run id に結び付けて置いた判定。reviewer run（stub）は何も書かない。
        let (b, v) = positive_raw();
        let (b, v) = bound(&b, &v, "run-worker-1", "o1");
        place(&artifacts, "o1", Some(&b), Some(&v));
        let (reviewer, seen) = grader_reviewer(None, false);
        let out = review_root(tmp.path(), vec![], Some(reviewer), Some(o1_grader())).await;
        assert_eq!(seen_runs(&seen).len(), 1);
        let r = only_row(&out);
        assert_eq!(r.result, GraderResult::Rejected, "{r:?}");
        assert_eq!(r.reason_code.as_deref(), Some(reason::GRADER_RUN_MISMATCH));
        assert_eq!((r.check_exit, r.achieved, r.goal_match), (None, None, None));
        assert_eq!(r.verdict_sha256, super::super::sha256_hex(&v));
        // examples の `bundle_id` のままの束、前の review の reviewer run（rev-0）に結び付いた束も同じ。
        let g = o1_grader();
        let (b, v) = positive_raw();
        place(&artifacts, "o1", Some(&b), Some(&v));
        let r = judge_as(&g, tmp.path(), Some(REVIEWER_RUN)).await.result;
        assert_eq!(r.reason_code.as_deref(), Some(reason::GRADER_RUN_MISMATCH));
        let (b, v) = bound(&b, &v, "rev-0", "o1");
        place(&artifacts, "o1", Some(&b), Some(&v));
        let r = judge_as(&g, tmp.path(), Some(REVIEWER_RUN)).await.result;
        assert_eq!(r.reason_code.as_deref(), Some(reason::GRADER_RUN_MISMATCH));
        // 別の Outcome の置き場に結び付いた束（`review:rev-1:o2`）も o1 の判定に数えない。
        let (b, v) = positive_raw();
        let (b, v) = bound(&b, &v, REVIEWER_RUN, "o2");
        place(&artifacts, "o1", Some(&b), Some(&v));
        let r = judge_as(&g, tmp.path(), Some(REVIEWER_RUN)).await.result;
        assert_eq!(r.reason_code.as_deref(), Some(reason::GRADER_RUN_MISMATCH));
    }

    /// 不変条件: real_llm の判定は束が reviewer run に結び付いていても、`grader.run_id` がその reviewer run id でなければ
    /// rejected・`grader_run_mismatch`（check-verdict の前）。既存の試験は real_llm の run id を照合する規則を持たない。
    #[tokio::test]
    async fn goal_grader_reviewer_real_llm_run_id_mismatch_is_rejected() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let artifacts = tmp.path().join("artifacts");
        let g = o1_grader();
        let (b, v) = positive_real_llm(REVIEWER_RUN, "rev-other");
        place(&artifacts, "o1", Some(&b), Some(&v));
        let r = judge_as(&g, tmp.path(), Some(REVIEWER_RUN)).await.result;
        assert_eq!(r.result, GraderResult::Rejected, "{r:?}");
        assert_eq!(r.reason_code.as_deref(), Some(reason::GRADER_RUN_MISMATCH));
        assert_eq!(r.check_exit, None);
        // 同じ判定を reviewer run id に直せば同じ束で reached（照合だけが違いを作る）。
        let (b, v) = positive_real_llm(REVIEWER_RUN, REVIEWER_RUN);
        place(&artifacts, "o1", Some(&b), Some(&v));
        let r = judge_as(&g, tmp.path(), Some(REVIEWER_RUN)).await.result;
        assert_eq!(r.result, GraderResult::Reached, "{r:?}");
    }

    /// 不変条件: この review に reviewer run が無い（決定的な条件の不合格で起こさなかった・dispatcher が run を渡さなかった・
    /// provider の失敗で結果が無い）とき、置いてある束と判定は rejected・`no_reviewer_run`。provider の失敗の run が書いた
    /// file もその run id に結び付いていても数えない。既存の試験は reviewer run の有無を見ないので検出できない。
    #[tokio::test]
    async fn goal_grader_reviewer_review_without_reviewer_run_is_no_reviewer_run() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (b, v) = positive();
        place(&tmp.path().join("artifacts"), "o1", Some(&b), Some(&v));
        // dispatcher が reviewer run を渡さない。
        let out = review_root(tmp.path(), vec![], None, Some(o1_grader())).await;
        assert!(out.reviewer_run.is_none());
        let r = only_row(&out);
        assert_eq!(r.result, GraderResult::Rejected, "{r:?}");
        assert_eq!(r.reason_code.as_deref(), Some(reason::NO_REVIEWER_RUN));
        assert_eq!(r.check_exit, None);
        // 決定的な条件が落ちて reviewer run を起こさない。
        let failing = vec![Criterion {
            text: "false が通る".into(),
            check: Check::Command {
                cmd: "false".into(),
                expect_exit: 0,
            },
        }];
        let (reviewer, seen) = grader_reviewer(None, false);
        let out = review_root(tmp.path(), failing, Some(reviewer), Some(o1_grader())).await;
        assert!(seen_runs(&seen).is_empty());
        assert_eq!(
            only_row(&out).reason_code.as_deref(),
            Some(reason::NO_REVIEWER_RUN)
        );
        // provider の失敗: run は自分の run id に結び付けて書いたが、結果が無いので数えない。
        let (reviewer, seen) = grader_reviewer(
            Some(|run| {
                let (b, v) = positive_raw();
                let (b, v) = bound(&b, &v, run, "o1");
                vec![("o1", b, v)]
            }),
            true,
        );
        let out = review_root(tmp.path(), vec![], Some(reviewer), Some(o1_grader())).await;
        assert_eq!(seen_runs(&seen).len(), 1);
        assert!(out.provider_failure.is_some());
        assert_eq!(
            only_row(&out).reason_code.as_deref(),
            Some(reason::NO_REVIEWER_RUN)
        );
    }

    /// 不変条件: goal_grader の root は reviewer run を必須にし（`reviewer_run_required`）、合格の持ち越し（`reviewer_reuse`）を
    /// しない（`fresh_reviewer_run_required`。dispatcher の `spawn_review` はこの 2 つだけを見る）。goal_grader の無い review の
    /// 要否・持ち越しは変わらない。既存の試験（`strategy_critic_absent_reviewer_run_count_unchanged`）は Critic の分しか見ない。
    #[test]
    fn goal_grader_reviewer_root_requires_a_fresh_reviewer_run() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let plain = crate::review::tests::task_with(vec![], tmp.path());
        let with_reviewer = crate::review::tests::task_with(vec![Check::Reviewer], tmp.path());
        let g = o1_grader();
        assert!(reviewer_run_required(&plain, false, &[], Some(&g)));
        assert!(fresh_reviewer_run_required(&[], Some(&g)));
        // goal_grader の無い review は従来どおり。
        assert!(!reviewer_run_required(&plain, false, &[], None));
        assert!(reviewer_run_required(&with_reviewer, false, &[], None));
        assert!(reviewer_run_required(&plain, true, &[], None));
        assert!(!fresh_reviewer_run_required(&[], None));
    }

    /// 不変条件: goal_grader の review の reviewer run の env に `CELERIS_RUN_ID`（`task_ops::followup::ENV_RUN_ID`）= reviewer
    /// run id が run 専用の `TMPDIR` と並んで入り、goal_grader の無い review の reviewer run には入らない（`request.json` にも
    /// `goal_grader` が出ない）。既存の試験は reviewer run の env を TMPDIR しか見ない。
    #[tokio::test]
    async fn goal_grader_reviewer_run_env_has_celeris_run_id() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (reviewer, seen) = grader_reviewer(None, false);
        review_root(tmp.path(), vec![], Some(reviewer), Some(o1_grader())).await;
        let runs = seen_runs(&seen);
        assert_eq!(runs.len(), 1);
        let env = &runs[0].1;
        assert_eq!(
            env_value(env, task_ops::followup::ENV_RUN_ID),
            Some("rev-1")
        );
        assert!(env_value(env, "TMPDIR").is_some(), "{env:?}");

        let other = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (reviewer, seen) = grader_reviewer(None, false);
        let criterion = Criterion {
            text: "reviewer が見る".into(),
            check: Check::Reviewer,
        };
        let out = review_root(other.path(), vec![criterion], Some(reviewer), None).await;
        assert!(out.all_pass(), "{:?}", out.verdicts);
        let runs = seen_runs(&seen);
        assert_eq!(runs.len(), 1);
        assert_eq!(env_value(&runs[0].1, task_ops::followup::ENV_RUN_ID), None);
        let review = runs[0].0.context.review.clone();
        assert!(review.is_some_and(|r| r.goal_grader.is_none()));
    }
}
