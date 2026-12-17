//! `strategy_rewrite_detail_cli_*`: `celerisctl strategy check` の試験（ADR 2026-12-07-goal-loop-real-llm-loop
//! 付記 2026-12-11（pivot-fix4）D1・D2）。
//!
//! 守る不変条件: 書き手は出す前に文書の file を dispatcher の承認の要求の検査と同じ関数で検査でき、exit code の契約
//! （0 違反なし・1 違反あり・2 使い方の誤り）が固定される。`rejected_by` を文字列で書いた文書は exit 1 で、違反の行に欄の
//! path・期待する型・正しい例が出る。その行は、同じ file を成果物として記録した後に dispatcher の検査
//! （`strategy_approval_check`）が返す拒否の理由にそのまま含まれる（2 つ目の検査ではない）。
//! 既存の試験で検出できない理由: この command は新しい。dispatcher の検査の試験（task-ops・task-dispatch）は記録済みの
//! 成果物だけを通し、出す前の file を検査する経路と exit code を見ない。
//!
//! LLM・外部の通信は使わない。DB は一時 dir の file。

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use task_core::decision::{CostOfReversal, DecisionOption, DecisionSpec, RequestCheck};
use task_core::model::{ArtifactRef, Event, Task};
use task_core::{Project, ProjectId, ProjectStatus, SqliteStore, strategy};
use task_ops::add::{NewTaskSpec, create_task};
use task_ops::project_snapshot::strategy_approval_check;
use time::OffsetDateTime;

use super::*;

const BASELINE: &str = include_str!("../../../task-core/src/strategy/fixtures/baseline-v1.json");
const SID: &str = "arch-v4-cycle";
const RUN: &str = "01M9RUN0000000000000000001";
const REFUTE: &str = "ev-root-write-size-refute";

/// 一時 dir の DB（案件 1 つと文書を書く task 1 つ）、足回りの root、知識の根。
struct World {
    dir: tempfile::TempDir,
    db: PathBuf,
    store: SqliteStore,
    project: Project,
    task: Task,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("dir");
        let db = dir.path().join("celeris.sqlite3");
        let store = SqliteStore::open(&db).expect("store");
        let now = OffsetDateTime::now_utc();
        let project = Project {
            auto_advance: false,
            slug: None,
            archived_at: None,
            paused_from: None,
            id: ProjectId::new(),
            title: "p".into(),
            request: "依頼の原文".into(),
            status: ProjectStatus::Active,
            workspace: None,
            created_at: now,
            updated_at: now,
        };
        store.project_create(&project).expect("project");
        let spec: NewTaskSpec = serde_json::from_value(json!({
            "title": "strategy v1", "objective": "o", "project_id": project.id,
            "acceptance": [{"type": "reviewer", "text": "a"}]
        }))
        .expect("spec");
        let task = create_task(&store, spec, now).expect("task");
        Self {
            dir,
            db,
            store,
            project,
            task,
        }
    }

    fn roots(&self) -> WorkspaceRoots {
        WorkspaceRoots::new(self.dir.path().join("ws"), None)
    }

    /// baseline の v1 を案件・task・run に合わせた文書（参照は store で引ける task）。`rejected_by` は候補 A の書き方。
    fn doc(&self, rejected_by: Value) -> Vec<u8> {
        let mut doc: Value = serde_json::from_str(BASELINE).expect("fixture");
        let refs = json!([{"kind": "task", "task_id": self.task.id.to_string()}]);
        doc["project_id"] = json!(self.project.id.to_string());
        doc["source_revision"]["request_sha256"] = json!(task_core::project_proposal::sha256_hex(
            &self.project.request
        ));
        doc["source_revision"]["roadmap_version"] = Value::Null;
        doc["actor"]["id"] = json!(RUN);
        doc["research_question"]["references"] = refs.clone();
        doc["evidence"] = json!([{
            "id": "ev-v1-baseline", "stance": "support", "hypothesis": "h-cycle-edges",
            "statement": "開始時の計測では SCC の単位が 55 だった",
            "observed_at": "2026-12-11T05:00:00Z",
            "source": {"kind": "celeris_task_run", "label": "開始時の計測"},
            "references": refs
        }]);
        doc["hypotheses"][0]["evidence"] = json!(["ev-v1-baseline"]);
        doc["hypotheses"][1]["confidence"] = json!("estimated");
        doc["hypotheses"][1]["evidence"] = json!([]);
        for (i, c) in doc["candidates"]
            .as_array_mut()
            .expect("candidates")
            .iter_mut()
            .enumerate()
        {
            c["selected"] = json!(i == 0);
            c["state"] = json!("open");
        }
        doc["candidates"][0]["rejected_by"] = rejected_by;
        serde_json::to_vec_pretty(&doc).expect("doc")
    }

    /// 文書を task の足回りの `artifacts/strategy/<SID>/v1.json` に書く（まだ記録しない）。file の path を返す。
    fn write(&self, bytes: &[u8]) -> PathBuf {
        let ws = task_ops::workspace::local_dir(&self.store, &self.roots(), &self.task)
            .expect("workspace");
        let path = ws.join("artifacts").join(strategy::artifact_name(SID, 1));
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(&path, bytes).expect("write");
        path
    }

    fn args(&self, path: &Path) -> CheckArgs {
        CheckArgs {
            path: path.to_path_buf(),
            task: Some(self.task.id.to_string()),
            run: Some(RUN.into()),
            workspace_root: Some(self.dir.path().join("ws")),
            kb: RootArgs {
                root: Some(self.dir.path().join("kb")),
                config: Some(self.dir.path().join("no-config.toml")),
            },
            json: false,
        }
    }

    fn check(&self, path: &Path) -> Outcome {
        check(&self.db, &self.args(path), &RunEnv::default())
    }

    /// 同じ file を run `RUN` の成果物として記録し、worker の `strategy-approve-v1` を dispatcher と同じ
    /// `strategy_approval_check` に掛ける。
    fn dispatcher_verdict(&self, bytes: &[u8]) -> Result<(), String> {
        let name = strategy::artifact_name(SID, 1);
        let digest = task_core::script_compare::sha256_digest(bytes);
        let sha256 = digest.trim_start_matches("sha256:").to_string();
        self.store
            .append_event(
                self.task.id,
                &Event::ArtifactProduced {
                    run_id: RUN.into(),
                    artifact: ArtifactRef {
                        path: format!("artifacts/{name}"),
                        name,
                        sha256: sha256.clone(),
                        kind: "file".into(),
                        declared: true,
                    },
                },
            )
            .expect("artifact");
        let opt = |key: &str| DecisionOption {
            key: key.into(),
            label: key.into(),
            consequence: None,
        };
        let spec = DecisionSpec {
            key: strategy::approval_decision_key(1),
            question: strategy::approval_question(SID, 1, &sha256),
            options: vec![opt(strategy::APPROVE_OPTION), opt(strategy::REJECT_OPTION)],
            recommended: strategy::APPROVE_OPTION.into(),
            cost_of_reversal: CostOfReversal::High,
            cost_note: None,
            needed_before: vec!["self".into()],
        };
        let roots = self.roots();
        let kb = self.dir.path().join("kb");
        strategy_approval_check(&self.store, &roots, &kb, &self.task).verify(&spec)
    }
}

fn squeeze(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// `rejected_by` を文字列で書いた文書: exit 1、違反の行に path・期待する型・正しい例。dispatcher の拒否の理由が同じ行を含む。
#[test]
fn strategy_rewrite_detail_cli_string_rejected_by_exits_1_with_path_type_and_example() {
    let w = World::new();
    let bytes = w.doc(json!(REFUTE));
    let path = w.write(&bytes);

    let out = w.check(&path);
    assert_eq!(out.code, EXIT_VIOLATIONS, "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    assert_eq!(
        out.stdout.len(),
        2,
        "one violation line and the summary: {out:?}"
    );
    let line = &out.stdout[0];
    assert!(
        line.starts_with("strategy_invalid candidates[0].rejected_by: "),
        "{line}"
    );
    assert!(line.contains("期待: 証拠 id の文字列の並び"), "{line}");
    assert!(squeeze(line).contains(r#""rejected_by":[""#), "{line}");

    let mut args = w.args(&path);
    args.json = true;
    let json_out = check(&w.db, &args, &RunEnv::default());
    assert_eq!(json_out.code, EXIT_VIOLATIONS);
    let v: Value = serde_json::from_str(&json_out.stdout[0]).expect("json");
    assert_eq!(v["ok"], json!(false));
    assert_eq!(v["violations"][0]["code"], json!("strategy_invalid"));
    assert_eq!(v["violations"][0]["rule"], json!("shape"));
    assert_eq!(
        v["violations"][0]["path"],
        json!("candidates[0].rejected_by")
    );

    let reason = w
        .dispatcher_verdict(&bytes)
        .expect_err("the dispatcher rejects the same document");
    assert!(
        reason.contains(line.as_str()),
        "the dispatcher's reason carries the CLI line: {reason}"
    );
}

/// `returned_reason_next_run_all_violations_*`（付記 2026-12-16（pivot-fix8）D2）: s2 と同じ形の文書（証拠 0 に型に無い欄
/// `kind`、欠けた `observed_at`、記録する run と違う `actor.id`）は exit 1 で、3 件の違反を 1 行ずつ出す。dispatcher の
/// 拒否の理由も同じ 3 行を含む（同じ関数を通る）。既存の試験は違反 1 件の文書しか見ないので、serde の最初の誤りで止まる
/// 検査（s2 の 3 回の返し）を検出できない。
#[test]
fn returned_reason_next_run_all_violations_cli_prints_each_line_and_exits_1() {
    let w = World::new();
    let mut doc: Value = serde_json::from_slice(&w.doc(json!([]))).expect("doc");
    let ev = doc["evidence"][0].as_object_mut().expect("evidence");
    ev.insert("kind".into(), json!("measurement"));
    ev.remove("observed_at");
    doc["actor"]["id"] = json!("01M9RUN0000000000000000009");
    let bytes = serde_json::to_vec_pretty(&doc).expect("bytes");
    let path = w.write(&bytes);

    let out = w.check(&path);
    assert_eq!(out.code, EXIT_VIOLATIONS, "{out:?}");
    assert_eq!(
        out.stdout.len(),
        4,
        "three violation lines and the summary: {out:?}"
    );
    assert!(
        out.stdout[0].starts_with("strategy_invalid evidence[0].kind: "),
        "{out:?}"
    );
    assert!(
        out.stdout[1].starts_with("strategy_invalid evidence[0].observed_at: "),
        "{out:?}"
    );
    assert!(out.stdout[1].contains("期待: RFC 3339 の文字列"), "{out:?}");
    assert!(
        out.stdout[2].starts_with("strategy_invalid actor.id: "),
        "{out:?}"
    );
    assert!(out.stdout[3].starts_with("3 件の違反"), "{out:?}");

    let reason = w
        .dispatcher_verdict(&bytes)
        .expect_err("the dispatcher rejects the same document");
    for line in &out.stdout[..3] {
        assert!(
            reason.contains(line.as_str()),
            "the dispatcher's reason carries every CLI line: {reason}"
        );
    }
    assert!(reason.contains("3 violation(s)"), "{reason}");
}

/// 正しい文書: exit 0。同じ file を記録した後の dispatcher の検査も通る。
#[test]
fn strategy_rewrite_detail_cli_valid_document_exits_0() {
    let w = World::new();
    let bytes = w.doc(json!([]));
    let path = w.write(&bytes);

    let out = w.check(&path);
    assert_eq!(out.code, 0, "{out:?}");
    assert!(
        out.stdout[0].starts_with("ok: strategy/arch-v4-cycle/v1.json"),
        "{out:?}"
    );
    assert_eq!(w.dispatcher_verdict(&bytes), Ok(()));
}

/// task・run は run の環境変数から決まる。決められない・file・name・DB・task の誤りは exit 2（違反の 1 と分ける）。
#[test]
fn strategy_rewrite_detail_cli_usage_errors_exit_2() {
    let w = World::new();
    let path = w.write(&w.doc(json!([])));

    let mut args = w.args(&path);
    args.task = None;
    args.run = None;
    let env = RunEnv {
        task: Some(w.task.id.to_string()),
        run: Some(RUN.into()),
    };
    assert_eq!(
        check(&w.db, &args, &env).code,
        0,
        "task and run from the env"
    );

    let usage = |args: &CheckArgs, env: &RunEnv, db: &Path, what: &str| {
        let out = check(db, args, env);
        assert_eq!(out.code, EXIT_USAGE, "{what}: {out:?}");
        assert!(out.stdout.is_empty(), "{what}: {out:?}");
        assert!(out.stderr[0].starts_with("error: "), "{what}: {out:?}");
    };
    let none = RunEnv::default();
    usage(&args, &none, &w.db, "no task");
    usage(
        &CheckArgs {
            run: None,
            ..w.args(&path)
        },
        &none,
        &w.db,
        "no run",
    );
    usage(
        &CheckArgs {
            task: Some("not-a-task".into()),
            ..w.args(&path)
        },
        &none,
        &w.db,
        "bad task id",
    );
    usage(
        &CheckArgs {
            task: Some(task_core::model::TaskId::new().to_string()),
            ..w.args(&path)
        },
        &none,
        &w.db,
        "task not in the db",
    );
    let elsewhere = w.dir.path().join("v1.json");
    std::fs::write(&elsewhere, w.doc(json!([]))).expect("write");
    usage(
        &w.args(&elsewhere),
        &none,
        &w.db,
        "path is not strategy/<id>/v<n>.json",
    );
    let gone = w.dir.path().join("x/strategy/arch-v4-cycle/v1.json");
    usage(&w.args(&gone), &none, &w.db, "missing file");
    usage(
        &w.args(&path),
        &none,
        &w.dir.path().join("no.sqlite3"),
        "missing db",
    );
}

#[test]
fn strategy_rewrite_detail_cli_artifact_name_is_the_path_tail() {
    assert_eq!(
        artifact_name_of(Path::new("/w/t/artifacts/strategy/goal-loop/v2.json")).as_deref(),
        Some("strategy/goal-loop/v2.json")
    );
    assert_eq!(
        artifact_name_of(Path::new("strategy/goal-loop/v2.json")).as_deref(),
        Some("strategy/goal-loop/v2.json")
    );
    for bad in [
        "v2.json",
        "goal-loop/v2.json",
        "/a/strategy/goal-loop/v2.txt",
        "/a/other/goal-loop/v2.json",
    ] {
        assert_eq!(artifact_name_of(Path::new(bad)), None, "{bad}");
    }
}

/// `strategy check` は読むだけなので CoS の run credential の下でも拒まれない（書き込みの subcommand は今どおり拒まれる）。
#[test]
fn strategy_rewrite_detail_cli_check_is_read_only_under_cos() {
    use clap::Parser;
    let parse = |args: &[&str]| {
        crate::Cli::try_parse_from(std::iter::once("celerisctl").chain(args.iter().copied()))
            .expect("parse")
            .command
    };
    let check = parse(&["strategy", "check", "artifacts/strategy/g/v2.json"]);
    assert!(crate::cos_read_only(&check));
    let id = task_core::model::TaskId::new().to_string();
    assert!(!crate::cos_read_only(&parse(&["cancel", &id])));
}
