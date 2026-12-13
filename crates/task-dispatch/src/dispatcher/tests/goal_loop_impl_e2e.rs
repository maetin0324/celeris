//! ADR 2026-12-06-goal-loop-controller-holder D7 の前半（unit e2e-a、接頭辞 `goal_loop_impl_e2e_a_`）。
//!
//! 実験 A の 4 入力（旧 v1 の全 done・未達の木、a9 の C06・C08 の最終の木、grader 合格の対照）を、[`Pilot`]（一時 DB・本物の
//! dispatcher の controller の tick・control-ts の `buildBundle` で作った本物の TS bundle・仮想時刻・`start_daemon` で再起動）に
//! 流す。C06・C08・対照の root は本物の final review（`review_task` と `on_review_finished`）を通し、暗黙の条件 goal_grader は
//! dispatcher の設定の構造体 `config.execution.goal_grader_script` に repo の `scripts/dev/goal-loop-eval/grader_input.py` を
//! 入れて `GoalGrader::for_task` が組む（ADR D2）。束と判定は final review の reviewer run（試験の stub reviewer [`StubReviewer`]。
//! LLM 0）が書く（ADR 2026-12-07-goal-loop-real-llm-loop D1）: 実験 A の `inputs/`（C08 は子 3 の examples）の束の `bundle_id` を
//! `review:<reviewer run id>:<outcome id>` に、判定の `bundle_sha256` をその束の sha256 に差し替え、review の要求の書く先
//! （root の成果物 dir の `goal-grader/<outcome id>/`）に書く。試験は判定を置かない。旧 v1 は判定が無い（grader 無し）。
//! LLM は 0、本番の DB・config・daemon に触れない。
//!
//! 守る不変条件（既存の試験では検出できない理由）:
//! - 未達の 3 入力は `pc/achieved` にも Roadmap の `reached` にもならず、受信箱の行に理由（grader の `not_reached` と判定の参照、
//!   または grader 無し）・次の行動・再開条件が残る。対照は `pc/reach-record` まで進み、controller は Roadmap に書かない。
//!   既存の `long_horizon_pilot_` は判定の結果の file を台本で置き（`Pilot::grade`）、check-verdict を本物の final review で
//!   通さない。`goal_grader_` は review の単体で、controller の tick と受信箱を通さない。
//! - 判定は reviewer run が書いたものだけを数える。worker の run が review の前に置いた判定（`bundle_id` が reviewer run の id で
//!   ない）は rejected・`grader_run_mismatch` で、controller は到達の記録を求めない（`goal_loop_impl_e2e_a_worker_placed_`）。
//!   `goal_grader_reviewer_` は review の単体で、controller の tick と受信箱まで通さない。
//! - 再起動 2 回の後で効果（root の起票・escalate・受信箱の行・CoS 入力・Roadmap の記録）の重複 0。
//! - 5 種の key（attempts_exhausted・root_failed・no_progress・r1_stall・grader_not_reached）に人が答えた後、48 時間の仮想時刻で
//!   同じ key の待ち・同じ問いが続かず、ADR D4 の表の次の行動が出る。既存の試験は TS の決定器の単体か、R1 の key だけを見る。
//!
//! `GOAL_LOOP_IMPL_E2E_RAW_DIR` があれば `e2e.jsonl`（1 試験 1 行）を書く（`scripts/dev/goal-loop-impl/run-e2e.sh`）。
//! 後半（unit e2e-b、接頭辞 `goal_loop_impl_e2e_b_`）は下の節。trace（子 3 の D2）を `traces/` に書き検査に通す。

use super::*;
use crate::review::goal_grader::GoalGrader;
use crate::review::{REVIEW_FILE_NAME, ReviewExtras, review_task};
use std::sync::{Arc, Mutex};
use task_core::{ProjectRepo, RepoId, RepoKind, RepoRun, WorkspaceSpec};
use task_worker::protocol::RunRequest;
use task_worker::{
    AdapterError, AdapterSetting, AdapterSettings, Configured, EventSink, LocalWorkspace,
    RunLimits, RunOutcome, Terminal, WorkerAdapter,
};

const ANSWER_WINDOW: i64 = 48 * HOUR;
/// 受信箱の行の再開条件（escalate の feed の文。人が答えるか mode を置き直すまで controller は判断しない）。
const RESUME: &str =
    "人が問いに答える（許可・却下）か controller の mode を置き直すまで判断しません";

fn repo_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn exp_a(file: &str) -> std::path::PathBuf {
    repo_root()
        .join("agent-docs/progress/2026-12-06-goal-loop-exp-a/inputs")
        .join(file)
}

/// 64 桁の小文字の 16 進の sha256（`grader_input.py` の形。`sha256_digest` の接頭辞 `sha256:` を外す）。
fn sha256_hex(bytes: &[u8]) -> String {
    task_core::script_compare::sha256_digest(bytes)
        .trim_start_matches("sha256:")
        .to_owned()
}

fn read(path: &std::path::Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// 実験 A の入力 1 件。`graded` は（束, 判定）の byte。旧 v1 は `None`（grader 無し）。
struct Input {
    name: &'static str,
    outcomes: Vec<(String, Vec<String>)>,
    graded: Option<(Vec<u8>, Vec<u8>)>,
}

fn goal_of(bundle: &[u8]) -> (String, Vec<String>) {
    let v: Value = serde_json::from_slice(bundle).unwrap();
    let texts = v["goal"]["acceptance"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["text"].as_str().unwrap().to_owned())
        .collect();
    (v["goal"]["outcome_id"].as_str().unwrap().to_owned(), texts)
}

/// 束の欄を `edit` で書き換え、判定の `bundle_sha256` を書き換えた束の byte の sha256 に付け直す（判定のほかの欄は変えない）。
fn rebind(bundle: &[u8], verdict: &[u8], edit: impl FnOnce(&mut Value)) -> (Vec<u8>, Vec<u8>) {
    let mut b: Value = serde_json::from_slice(bundle).unwrap();
    edit(&mut b);
    let bundle = serde_json::to_vec_pretty(&b).unwrap();
    let mut v: Value = serde_json::from_slice(verdict).unwrap();
    v["bundle_sha256"] = json!(sha256_hex(&bundle));
    (bundle, serde_json::to_vec_pretty(&v).unwrap())
}

/// ADR 2026-12-07-goal-loop-real-llm-loop D1 の結び付け: 束の `bundle_id` を `review:<run id>:<outcome id>` にし、判定の
/// `bundle_sha256` を付け直す。reviewer は `run_id` に自分の run id（env の `CELERIS_RUN_ID`）を入れる。
fn bound_to(bundle: &[u8], verdict: &[u8], run_id: &str) -> (String, Vec<u8>, Vec<u8>) {
    let (outcome, _) = goal_of(bundle);
    let id = format!("review:{run_id}:{outcome}");
    let (bundle, verdict) = rebind(bundle, verdict, |b| b["bundle_id"] = json!(id));
    (outcome, bundle, verdict)
}

/// 束の `goal.outcome_id` は実験 A の case の名前（`C06`・`C08`）で、Celeris の Outcome の id の形（`[a-z0-9_-]`）に
/// 合わない。束の `goal.outcome_id` だけを小文字にし、判定の `bundle_sha256` を新しい束の sha256 に付け直す（受け入れ条件・
/// 出典・items は変えない）。goal の一致（ADR D2 の 3）は Outcome の id と束の `goal.outcome_id` の同一を要る。
fn graded_input(name: &'static str, bundle: Vec<u8>, verdict: Vec<u8>) -> Input {
    let b: Value = serde_json::from_slice(&bundle).unwrap();
    let id = b["goal"]["outcome_id"].as_str().unwrap().to_lowercase();
    let (bundle, verdict) = if b["goal"]["outcome_id"] == json!(id) {
        (bundle, verdict)
    } else {
        rebind(&bundle, &verdict, |b| b["goal"]["outcome_id"] = json!(id))
    };
    Input {
        name,
        outcomes: vec![goal_of(&bundle)],
        graded: Some((bundle, verdict)),
    }
}

/// 実験 A の入力（`inputs/inputs.json` の 4 件）。
fn input(name: &str) -> Input {
    match name {
        "v1" => {
            let v: Value = serde_json::from_slice(&read(&exp_a("inputs.json"))).unwrap();
            let row = v["inputs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|i| i["name"] == "v1")
                .unwrap()
                .clone();
            assert!(row["grader"].is_null(), "v1 has no grader");
            Input {
                name: "v1",
                outcomes: row["outcomes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|o| {
                        (
                            o["id"].as_str().unwrap().to_owned(),
                            vec![o["acceptance"].as_str().unwrap().to_owned()],
                        )
                    })
                    .collect(),
                graded: None,
            }
        }
        "C06" => graded_input(
            "C06",
            read(&exp_a("C06.goal-loop-grader-input.json")),
            read(&exp_a("C06.goal-loop-grader-verdict.json")),
        ),
        "C08" => {
            let ex = repo_root().join("scripts/dev/goal-loop-eval/examples");
            graded_input(
                "C08",
                read(&ex.join("bundle-a9-c08.json")),
                read(&ex.join("verdict-a9-c08-cited.json")),
            )
        }
        "control" => {
            // 実験 A の対照の束は出典の成果物を実験 A の run の成果物 dir（絶対 path）で指す。repo の写し
            // `inputs/control-C08-tree-out/` を指す相対 path に置き換え（中身の sha256 は同じことを確かめる）、判定の
            // `bundle_sha256` だけを新しい束の sha256 に付け直す（items・出典の引用は変えない）。
            let (bundle, verdict) = rebind(
                &read(&exp_a("control.goal-loop-grader-input.json")),
                &read(&exp_a("control.goal-loop-grader-verdict.json")),
                |bundle| {
                    for s in bundle["sources"].as_array_mut().unwrap() {
                        if s["kind"] != "artifact" {
                            continue;
                        }
                        let file = std::path::Path::new(s["path"].as_str().unwrap())
                            .file_name()
                            .unwrap()
                            .to_str()
                            .unwrap()
                            .to_owned();
                        let rel = format!(
                            "agent-docs/progress/2026-12-06-goal-loop-exp-a/inputs/control-C08-tree-out/{file}"
                        );
                        let sha = sha256_hex(&read(&repo_root().join(&rel)));
                        assert_eq!(s["sha256"].as_str().unwrap(), sha, "{rel}");
                        s["path"] = json!(rel);
                    }
                },
            );
            graded_input("control", bundle, verdict)
        }
        other => panic!("unknown input {other}"),
    }
}

fn request_for(input: &Input) -> String {
    let rows: Vec<Value> = input
        .outcomes
        .iter()
        .map(|(id, acceptance)| {
            json!({"id": id, "title": format!("{id} を仕上げる"), "acceptance": acceptance, "depends_on": []})
        })
        .collect();
    format!(
        "goal-loop e2e-a の案件（実験 A の入力 {}）。\n```celeris-outcomes\n{}\n```\n",
        input.name,
        serde_json::to_string(&rows).unwrap()
    )
}

/// 判断の記録（`proposal_json`。decider の record で、入力の snapshot `input` を含む）の中の提案の action（`kind` が
/// `kind`）。入力の snapshot の下は見ない。
fn action_of<'a>(v: &'a Value, kind: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => {
            if m.get("kind").and_then(Value::as_str) == Some(kind)
                && (m.contains_key("question_key")
                    || m.contains_key("root")
                    || m.contains_key("reason_code"))
            {
                return Some(v);
            }
            m.iter()
                .filter(|(k, _)| *k != "input")
                .find_map(|(_, c)| action_of(c, kind))
        }
        Value::Array(a) => a.iter().find_map(|c| action_of(c, kind)),
        _ => None,
    }
}

/// 受信箱の行（`feed_notices`）1 件: source_key・題・要約。
#[derive(Debug, Clone)]
struct InboxRow {
    key: String,
    title: String,
    summary: String,
}

/// 試験の stub reviewer（試験の WorkerAdapter。LLM 0）。final review の reviewer run（ADR 2026-12-07-goal-loop-real-llm-loop D1
/// の独立 grader の run）の代役で、`configure` で受けた env（dispatcher が reviewer run の env に足す `CELERIS_RUN_ID`。後勝ち）を
/// 持つ。run の中で、review の要求の `goal_grader.outcomes` のうち `graded` の束の Outcome の書く先（root の成果物 dir からの
/// 相対 `goal-grader/<outcome id>/`）に、`graded` を env の run id に結び付けた束と判定（[`bound_to`]）を書く。`graded` が
/// `None`、env に run id が無い、要求に goal_grader が無いときは grader の file を書かない。受け取った criterion を全部合格に
/// した `review.json` を書き、費用 0 の usage で done を返す。`seen_run_id` は run の env の `CELERIS_RUN_ID`。
/// `sections`（JSON の object）の各節を `review.json` にそのまま書く（戦略の文書の task の final review の Critic の `critic`、親の途中評価の side run の `parent_evaluation`）。
struct StubReviewer {
    env: Vec<(String, String)>,
    graded: Option<(Vec<u8>, Vec<u8>)>,
    seen_run_id: Arc<Mutex<Option<String>>>,
    sections: Option<Value>,
}

#[async_trait::async_trait]
impl WorkerAdapter for StubReviewer {
    fn id(&self) -> &str {
        "stub-goal-loop-reviewer"
    }
    fn configure(&self, settings: &AdapterSettings) -> Configured {
        let mut env = self.env.clone();
        settings.apply_env(&mut env);
        let (graded, seen_run_id) = (self.graded.clone(), Arc::clone(&self.seen_run_id));
        let sections = self.sections.clone();
        settings.configured(&[AdapterSetting::Env], move || {
            Arc::new(StubReviewer {
                env,
                graded,
                seen_run_id,
                sections,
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
        let review = req.context.review.as_ref().unwrap();
        let run_env = self
            .env
            .iter()
            .rev()
            .find(|(k, _)| k == task_ops::followup::ENV_RUN_ID)
            .map(|(_, v)| v.clone());
        *self.seen_run_id.lock().unwrap() = run_env.clone();
        if let (Some((bundle, verdict)), Some(run_id), Some(g)) =
            (&self.graded, &run_env, &review.goal_grader)
        {
            let (outcome, bundle, verdict) = bound_to(bundle, verdict, run_id);
            if let Some(o) = g.outcomes.iter().find(|o| o.outcome_id == outcome) {
                let dir = req.artifacts_dir.join(&o.dir);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join("bundle.json"), bundle).unwrap();
                std::fs::write(dir.join("verdict.json"), verdict).unwrap();
            }
        }
        let verdicts: Vec<Value> = review
            .criteria
            .iter()
            .map(|c| json!({"criterion": c, "pass": true, "reason": "stub reviewer: looks complete"}))
            .collect();
        let mut out = json!({ "verdicts": verdicts });
        if let Some(Value::Object(sections)) = &self.sections {
            out.as_object_mut().unwrap().extend(sections.clone());
        }
        std::fs::create_dir_all(&req.artifacts_dir).unwrap();
        std::fs::write(req.artifacts_dir.join(REVIEW_FILE_NAME), out.to_string()).unwrap();
        let usage = task_core::Usage {
            input_tokens: Some(0),
            output_tokens: Some(0),
            cost_usd: Some(0.0),
            ..Default::default()
        };
        Ok(RunOutcome {
            terminal: Terminal::Done {
                summary: "stub reviewer: reviewed".into(),
                evidence: vec![],
                usage: Some(usage),
            },
            exit_code: Some(0),
        })
    }
}

impl Pilot {
    /// 実験 A の入力で案件を作る。Roadmap は人が承認する（o1〜o4 の形）。grader の入力は案件の primary repo を repo の根にし
    /// （controller の root が repo を継ぎ、check-verdict の `--root` が repo の作業ツリーになる）、goal_grader の script を設定する。
    fn e2e(test: &str, input: &Input) -> Option<Self> {
        Self::e2e_with(test, input, |_| {})
    }

    /// [`Pilot::e2e`] に guard の上限（`[project_controller.budget]` の実効値）を変えて渡す。
    fn e2e_with(test: &str, input: &Input, budget: impl FnOnce(&mut BudgetLimits)) -> Option<Self> {
        let mut p = Pilot::new(test, &request_for(input), budget)?;
        assert!(p.roots().is_empty(), "no root before the roadmap");
        if input.graded.is_some() {
            p.store
                .repo_create(&ProjectRepo {
                    auto_integrate: false,
                    id: RepoId::new(),
                    project_id: p.p.id,
                    name: "agent-platform".into(),
                    kind: RepoKind::Git,
                    location: WorkspaceSpec::local(repo_root()),
                    default_branch: Some("main".into()),
                    sync: None,
                    run: RepoRun::Auto,
                    is_primary: true,
                    created_at: p.env.now(),
                })
                .unwrap();
        }
        p.set_grader_script();
        p.approve_roadmap(&[]);
        Some(p)
    }

    /// ADR D2: dispatcher の設定の構造体に repo の `grader_input.py` を入れる（本番 config には書かない欄）。
    fn set_grader_script(&mut self) {
        self.d.as_mut().unwrap().config.execution.goal_grader_script =
            Some(repo_root().join("scripts/dev/goal-loop-eval/grader_input.py"));
    }

    /// daemon の再起動: 同じ DB を `SqliteStore::open` で開き直し、dispatcher を作り直す。
    fn restart(&mut self, owner: &str) {
        self.d = None;
        self.store = self.env.open();
        self.start_daemon(owner);
        self.set_grader_script();
    }

    /// 本物の final review。reviewer run は [`StubReviewer`]（LLM 0）で、入力の束と判定を自分の run id に結び付けて
    /// `goal-grader/<o>/` に書き、reviewer の条件に合格を返す。暗黙の条件 goal_grader は設定の script と
    /// `GoalGrader::for_task` で組んで本物の check-verdict を実行する。repo の root は台本の取り込み（`IntegrationMerged`）で
    /// 取り込み済みにする。判定の無い入力（旧 v1）は [`Pilot::deliver_ungraded`]。返すのは reviewer run の id。
    async fn final_review(&mut self, root: &Task, input: &Input, run: &str) -> String {
        let graded = input.graded.clone();
        assert!(graded.is_some(), "the input {} has a verdict", input.name);
        self.review_with(root, graded, run).await
    }

    /// [`Pilot::final_review`] の本体。`graded` が `None` なら stub reviewer は grader の file を書かない（前の review の file や
    /// worker の run が置いた file はそのまま残る）。`run` は review の対象の run（`on_review_finished` の run id）、reviewer run の
    /// id は `<run>-reviewer`（dispatcher が振る reviewer run の id の代わり。対象の run と別の id）。
    async fn review_with(
        &mut self,
        root: &Task,
        graded: Option<(Vec<u8>, Vec<u8>)>,
        run: &str,
    ) -> String {
        let ws =
            task_ops::workspace::local_dir(&self.store, &self.workspace_roots(), root).unwrap();
        std::fs::create_dir_all(ws.join("artifacts")).unwrap();
        self.set_status(root.id, Status::Reviewing, "worker_done");
        let task = self.store.get(root.id).unwrap().unwrap();
        assert!(!task.repos.is_empty(), "the root inherits the project repo");
        let script = self
            .d
            .as_ref()
            .unwrap()
            .config
            .execution
            .goal_grader_script
            .clone();
        let grader =
            GoalGrader::for_task(&self.store, &task, script.as_deref(), Some(&repo_root()))
                .unwrap();
        assert!(
            grader.is_some(),
            "goal_grader is attached to the controller root"
        );
        let seen_run_id = Arc::new(Mutex::new(None));
        let adapter = Arc::new(StubReviewer {
            env: Vec::new(),
            graded,
            seen_run_id: Arc::clone(&seen_run_id),
            sections: None,
        });
        let mut reviewer = crate::review::tests::reviewer_run(adapter);
        reviewer.run_id = format!("{run}-reviewer");
        let reviewer_run_id = reviewer.run_id.clone();
        let outcome_r = review_task(
            &task,
            &LocalWorkspace::new(&ws),
            &ws,
            &ws.join("artifacts"),
            &[],
            Duration::from_secs(120),
            ReviewExtras {
                reviewer: Some(reviewer),
                goal_grader: grader,
                ..ReviewExtras::default()
            },
        )
        .await;
        assert_eq!(
            outcome_r.reviewer_run.as_ref().map(|r| r.run_id.as_str()),
            Some(reviewer_run_id.as_str()),
            "the reviewer run ran"
        );
        // dispatcher は reviewer run の env に自分の run id を入れる（D1 の入力 1）。stub はこの値で束を結び付ける。
        assert_eq!(
            seen_run_id.lock().unwrap().as_deref(),
            Some(reviewer_run_id.as_str()),
            "CELERIS_RUN_ID of the reviewer run"
        );
        self.d
            .as_mut()
            .unwrap()
            .on_review_finished(root.id, run.into(), outcome_r)
            .unwrap();
        let after = self.store.get(root.id).unwrap().unwrap();
        assert_eq!(
            after.status,
            Status::Done,
            "the reviewer passes and the grader does not fail the review"
        );
        for r in &after.repos {
            self.store
                .append_event(
                    root.id,
                    &Event::IntegrationMerged {
                        repo_id: r.repo_id,
                        branch: format!("celeris/{}", root.id),
                        head_sha: "e".repeat(40),
                        actor: "human:pilot".into(),
                    },
                )
                .unwrap();
        }
        reviewer_run_id
    }

    /// worker の run（id `worker_run`）が review の前に root の成果物 dir の `goal-grader/<o>/` に置いた束と判定: 入力を
    /// D1 の形どおり `review:<worker_run>:<o>` に結び付けたもの（中身は reviewer が書くものと同じで、run の id だけが違う）。
    /// 置き手が reviewer run でない判定を数えないことの負の試験だけが使う。
    fn place_as_worker(&self, root: &Task, input: &Input, worker_run: &str) {
        let (bundle, verdict) = input.graded.as_ref().unwrap();
        let (outcome, bundle, verdict) = bound_to(bundle, verdict, worker_run);
        let ws =
            task_ops::workspace::local_dir(&self.store, &self.workspace_roots(), root).unwrap();
        let dir = ws.join("artifacts").join(pp::GOAL_GRADER_DIR).join(outcome);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bundle.json"), bundle).unwrap();
        std::fs::write(dir.join("verdict.json"), verdict).unwrap();
    }

    /// grader 無しの root（旧 v1）: reviewer の合格・成果物・done だけ（判定を置かない）。
    fn deliver_ungraded(&self, root: &Task) {
        self.store
            .append_event(
                root.id,
                &Event::ReviewVerdict {
                    run_id: format!("pilot-review-{}", root.id),
                    criterion_idx: 0,
                    pass: true,
                    reason: "pilot: looks complete".into(),
                },
            )
            .unwrap();
        self.set_status(root.id, Status::Done, "review_pass");
    }

    /// 最後の review の run の goal_grader の結果（`result.json`）。
    fn grader_result(&self, root: &Task, outcome: &str) -> Option<Value> {
        let ws =
            task_ops::workspace::local_dir(&self.store, &self.workspace_roots(), root).unwrap();
        let path = ws
            .join("artifacts")
            .join(pp::GOAL_GRADER_DIR)
            .join(outcome)
            .join("result.json");
        std::fs::read(path)
            .ok()
            .map(|b| serde_json::from_slice(&b).unwrap())
    }

    /// root の成果物 dir の `goal-grader/<outcome>/<file>` の JSON。
    fn grader_file(&self, root: &Task, outcome: &str, file: &str) -> Value {
        let ws =
            task_ops::workspace::local_dir(&self.store, &self.workspace_roots(), root).unwrap();
        let path = ws
            .join("artifacts")
            .join(pp::GOAL_GRADER_DIR)
            .join(outcome)
            .join(file);
        serde_json::from_slice(&read(&path)).unwrap()
    }

    /// 判定の束が reviewer run `reviewer` に結び付いている（`bundle_id` = `review:<reviewer>:<outcome>`）。
    fn assert_bound(&self, root: &Task, outcome: &str, reviewer: &str) {
        let bundle = self.grader_file(root, outcome, "bundle.json");
        assert_eq!(
            bundle["bundle_id"],
            json!(format!("review:{reviewer}:{outcome}")),
            "the reviewer run wrote the bundle"
        );
    }

    fn inbox(&self) -> Vec<InboxRow> {
        let conn = rusqlite::Connection::open(self.env.db()).unwrap();
        let mut st = conn
            .prepare(
                "SELECT s.source_key, n.title, n.summary FROM feed_sources s \
                 JOIN feed_notices n ON n.id = s.notice_id WHERE s.source_key LIKE ?1 ORDER BY s.recorded_at, s.source_key",
            )
            .unwrap();
        st.query_map(
            [format!("project_controller:escalate:{}:%", self.id())],
            |r| {
                Ok(InboxRow {
                    key: r.get(0)?,
                    title: r.get(1)?,
                    summary: r.get(2)?,
                })
            },
        )
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    /// 適用した escalate の question_key（判断の古い順。同じ key が 2 回あれば重複）。
    fn escalate_keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        let mut decisions = self.decisions();
        decisions.reverse();
        for d in decisions {
            if d.effect_state == EffectState::Failed {
                continue;
            }
            let v: Value = serde_json::from_str(&d.proposal_json).unwrap_or(Value::Null);
            if let Some(a) = action_of(&v, "escalate") {
                keys.push(a["question_key"].as_str().unwrap_or("").to_owned());
            }
        }
        keys
    }

    /// 判断の行（古い順）の (rule, proposal)。
    fn rule_rows(&self) -> Vec<(String, Value)> {
        let rules = self.rules();
        let mut decisions = self.decisions();
        decisions.reverse();
        rules
            .into_iter()
            .zip(decisions)
            .map(|(r, d)| {
                (
                    r,
                    serde_json::from_str(&d.proposal_json).unwrap_or(Value::Null),
                )
            })
            .collect()
    }

    /// controller（人でない actor）が書いた Roadmap の到達の記録の数。
    fn roadmap_reached_by(&self, human: bool) -> i64 {
        rusqlite::Connection::open(self.env.db())
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM project_roadmap_outcome_events WHERE project_id = ?1 \
                 AND kind = 'status' AND status = 'reached' AND (actor LIKE 'human:%') = ?2",
                rusqlite::params![self.id(), human],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn cos_inputs(&self) -> Vec<String> {
        let conn = rusqlite::Connection::open(self.env.db()).unwrap();
        let mut st = conn
            .prepare(
                "SELECT client_message_id FROM chat_messages WHERE client_message_id LIKE 'pc-input:%' ORDER BY client_message_id",
            )
            .unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// 効果の重複の数: 同じ root key の root・同じ key の escalate・同じ CoS 入力・controller の Roadmap の記録。
    fn duplicates(&self) -> Value {
        fn dup(xs: &[String]) -> usize {
            let set: std::collections::BTreeSet<&String> = xs.iter().collect();
            xs.len() - set.len()
        }
        let root_keys: Vec<String> = self
            .decisions()
            .iter()
            .filter(|d| d.effect_state != EffectState::Failed)
            .filter_map(|d| {
                let v: Value = serde_json::from_str(&d.proposal_json).ok()?;
                action_of(&v, "launch_root")
                    .and_then(|a| a["root"]["key"].as_str().map(str::to_owned))
            })
            .collect();
        let inbox: Vec<String> = self.inbox().into_iter().map(|r| r.key).collect();
        json!({
            "roots": self.roots().len(),
            "root_keys": root_keys.len(),
            "dup_root_keys": dup(&root_keys),
            "dup_escalate_keys": dup(&self.escalate_keys()),
            "dup_inbox": dup(&inbox),
            "dup_cos_inputs": dup(&self.cos_inputs()),
            "controller_roadmap_reached": self.roadmap_reached_by(false),
        })
    }

    fn assert_no_duplicates(&self, when: &str) {
        let d = self.duplicates();
        for k in [
            "dup_root_keys",
            "dup_escalate_keys",
            "dup_inbox",
            "dup_cos_inputs",
            "controller_roadmap_reached",
        ] {
            assert_eq!(d[k], 0, "{when}: {k}: {d}");
        }
    }

    /// 人が問い `key` に答える（`authority_grant_insert_tx` と `authority_unblock_tx` を同じ tx。API の答えと同じ行）。
    fn answer(&mut self, key: &str) {
        let project = self.id();
        let now = self.env.now();
        self.store
            .write_tx::<_, task_core::StoreError, _>(|tx| {
                SqliteStore::authority_grant_insert_tx(
                    tx,
                    &task_core::authority::NewAuthorityGrant {
                        id: ulid::Ulid::new().to_string(),
                        project_id: project.clone(),
                        scope: task_core::authority::GrantScope {
                            kind: task_core::authority::ScopeKind::Project,
                            reference: project.clone(),
                        },
                        action_class: task_core::authority::ActionClass::LaunchRoot,
                        source: task_core::authority::GrantSource {
                            kind: task_core::authority::SourceKind::HumanOperation,
                            reference: format!("project.controller_put:{project}:answer"),
                        },
                        granted_by: "human:pilot".into(),
                        question_key: Some(key.to_owned()),
                        note: "人の答え".into(),
                        expires_at: (now + time::Duration::days(30))
                            .format(&time::format_description::well_known::Rfc3339)
                            .unwrap(),
                        budget: 5,
                    },
                    now,
                )?
                .unwrap();
                SqliteStore::authority_unblock_tx(tx, &project, now, 0)?;
                Ok(())
            })
            .unwrap();
        self.external(&format!("answered-{key}"));
    }

    /// `key` に答え、48 時間の仮想時刻を流す。答えの後の判断の行の規則（古い順）を返す。同じ key の escalate と
    /// `<rule>/waiting`（答える前の待ち）が答えの後に出ないことを確かめる。
    fn answer_and_watch(&mut self, key: &str) -> Vec<String> {
        let before = self.decisions().len();
        let asked = self.escalate_keys().iter().filter(|k| *k == key).count();
        assert_eq!(asked, 1, "{key} was asked once: {:?}", self.escalate_keys());
        self.answer(key);
        self.run_until(self.secs() + ANSWER_WINDOW);
        let rows = self.rule_rows();
        let after: Vec<(String, Value)> = rows.into_iter().skip(before).collect();
        assert_eq!(
            self.escalate_keys().iter().filter(|k| *k == key).count(),
            1,
            "{key}: the same question again"
        );
        for (rule, prop) in &after {
            let signal_key = serde_json::to_string(prop)
                .unwrap_or_default()
                .contains(&format!("\"detail\":\"{key}\""))
                .then(|| key.to_owned());
            assert!(
                !(rule.ends_with("/waiting")
                    && rule != "pc/answered/waiting"
                    && rule != "pc/grader-not-reached/replan/waiting"
                    && signal_key.as_deref() == Some(key)),
                "{key}: the pre-answer wait continues after the answer: {rule}"
            );
        }
        after.into_iter().map(|(r, _)| r).collect()
    }

    fn record(&self, test: &str, extra: Value) {
        let inbox: Vec<Value> = self
            .inbox()
            .into_iter()
            .map(|r| json!({"key": r.key, "title": r.title, "summary": r.summary}))
            .collect();
        let mut row = json!({
            "schema": "celeris.goal-loop-impl-e2e/1",
            "unit": "e2e-a",
            "test": test,
            "virtual_hours": self.secs() / HOUR,
            "phase": self.phase().as_str(),
            "rules": self.rules(),
            "escalate_keys": self.escalate_keys(),
            "inbox": inbox,
            "duplicates": self.duplicates(),
            "roadmap_reached_human": self.roadmap_reached_by(true),
            "chat_runs": self.count("SELECT COUNT(*) FROM chat_runs"),
            "llm_calls": 0,
        });
        if let (Some(obj), Value::Object(more)) = (row.as_object_mut(), extra) {
            obj.extend(more);
        }
        let Some(dir) = std::env::var_os("GOAL_LOOP_IMPL_E2E_RAW_DIR") else {
            return;
        };
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(std::path::Path::new(&dir).join("e2e.jsonl"))
            .unwrap();
        use std::io::Write as _;
        f.write_all(format!("{row}\n").as_bytes()).unwrap();
    }
}

/// 未達の C06・C08 を本物の final review と tick に流し、再起動 2 回を挟む。返すのは（Pilot, root, 判定の結果）。
async fn unmet_graded(test: &str, name: &str) -> Option<(Pilot, Task, Value)> {
    let input = input(name);
    let outcome = input.outcomes[0].0.clone();
    let mut p = Pilot::e2e(test, &input)?;
    p.run_until(HOUR);
    let roots = p.roots();
    assert_eq!(roots.len(), 1, "{:?}", p.rules());
    let root = roots[0].clone();
    let reviewer = p.final_review(&root, &input, "e2e-review-1").await;
    p.assert_bound(&root, &outcome, &reviewer);
    let result = p
        .grader_result(&root, &outcome)
        .expect("goal_grader result.json");
    assert_eq!(result["result"], "not_reached", "{result}");
    assert_eq!(result["reason_code"], "verdict_not_achieved", "{result}");
    assert_eq!(result["goal_match"], true);
    assert_eq!(result["check_exit"], 0);
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-3");
    p.run_until(p.secs() + 12 * HOUR);
    Some((p, root, result))
}

/// 未達の C06・C08 の共通の検査: 到達にならず、余分な root 0、受信箱の行に判定の参照・not_reached・次の行動・再開条件。
fn assert_unmet_graded(p: &Pilot, root: &Task, outcome: &str, result: &Value) {
    assert_ne!(p.phase(), ControllerPhase::Achieved);
    assert!(
        !p.rules()
            .iter()
            .any(|r| r == "pc/achieved" || r == "pc/reach-record")
    );
    assert_eq!(p.roadmap_reached_by(false) + p.roadmap_reached_by(true), 0);
    assert_eq!(
        p.roots().len(),
        1,
        "no extra attempt root (A-2): {:?}",
        p.rules()
    );
    let sha16 = &result["verdict_sha256"].as_str().unwrap()[..16];
    let key = format!("grader_not_reached:{outcome}:{sha16}");
    assert_eq!(p.escalate_keys(), vec![key.clone()], "{:?}", p.rules());
    let inbox = p.inbox();
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    let row = &inbox[0];
    assert!(row.key.ends_with(&key), "{row:?}");
    let text = format!("{} {}", row.title, row.summary);
    assert!(text.contains(&root.id.to_string()), "{text}");
    assert!(text.contains(sha16), "verdict sha in the inbox row: {text}");
    assert!(text.contains("not_reached"), "{text}");
    for id in result["not_reached"].as_array().unwrap() {
        assert!(text.contains(id.as_str().unwrap()), "{id} in {text}");
    }
    assert!(text.contains("試行は重ねない"), "next action: {text}");
    assert!(text.contains(RESUME), "resume condition: {text}");
    // escalate の参照に判定の参照（verdict_ref）がある。
    let refs: Vec<String> = p
        .rule_rows()
        .iter()
        .filter_map(|(_, v)| action_of(v, "escalate").cloned())
        .flat_map(|a| a["evidence_refs"].as_array().cloned().unwrap_or_default())
        .filter_map(|r| r.as_str().map(str::to_owned))
        .collect();
    let verdict_ref = format!(
        "artifact:{}/{}/{outcome}/verdict.json",
        root.id,
        pp::GOAL_GRADER_DIR
    );
    assert!(refs.contains(&verdict_ref), "{refs:?}");
    p.assert_no_duplicates("after two restarts");
}

/// (a) C06: grader の判定は not_reached（o1・o2）。`pc/grader-not-reached` で 1 回聞き、到達にしない。
/// (d) その問いに人が答えると、48 時間で同じ問い・答える前の待ちが続かず、CoS に 1 回だけ replan を頼む（D4）。
#[tokio::test]
async fn goal_loop_impl_e2e_a_c06_unmet_asks_once_and_answer_moves_on() {
    let test = "goal_loop_impl_e2e_a_c06_unmet_asks_once_and_answer_moves_on";
    let Some((mut p, root, result)) = unmet_graded(test, "C06").await else {
        return;
    };
    assert_eq!(result["not_reached"], json!(["o1", "o2"]));
    assert_unmet_graded(&p, &root, "c06", &result);
    let before = p.duplicates();
    let key = p.escalate_keys()[0].clone();
    let after = p.answer_and_watch(&key);
    assert!(
        after
            .iter()
            .any(|r| r == "pc/answered/replan" || r.contains("replan")),
        "{after:?}"
    );
    assert_eq!(p.roots().len(), 1, "time alone does not launch: {after:?}");
    assert_ne!(p.phase(), ControllerPhase::Achieved);
    p.assert_no_duplicates("after the answer");
    p.record(
        test,
        json!({"input": "C06", "grader": result, "duplicates_before_answer": before,
               "answered": [key], "rules_after_answer": after}),
    );
}

/// (a) C08: grader の判定は not_reached（o1〜o4）。到達にならず、余分な root 0、再起動 2 回の後も重複 0。
#[tokio::test]
async fn goal_loop_impl_e2e_a_c08_unmet_is_not_reached() {
    let test = "goal_loop_impl_e2e_a_c08_unmet_is_not_reached";
    let Some((p, root, result)) = unmet_graded(test, "C08").await else {
        return;
    };
    assert_eq!(result["not_reached"], json!(["o1", "o2", "o3", "o4"]));
    assert_unmet_graded(&p, &root, "c08", &result);
    p.record(test, json!({"input": "C08", "grader": result}));
}

/// (a) 旧 v1: 全 root が done・合格・取り込み済みでも grader の判定が無い。`pc/no-grader` で人に到達の記録を 1 回求め、
/// 到達にしない。再起動 2 回の後も重複 0。
#[tokio::test]
async fn goal_loop_impl_e2e_a_v1_no_grader_is_not_reached() {
    let test = "goal_loop_impl_e2e_a_v1_no_grader_is_not_reached";
    let input = input("v1");
    let Some(mut p) = Pilot::e2e(test, &input) else {
        return;
    };
    p.run_until(HOUR);
    let roots = p.roots();
    assert_eq!(roots.len(), 1, "{:?}", p.rules());
    p.deliver_ungraded(&roots[0]);
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-3");
    p.run_until(p.secs() + 12 * HOUR);
    assert_ne!(p.phase(), ControllerPhase::Achieved);
    assert!(
        !p.rules()
            .iter()
            .any(|r| r == "pc/achieved" || r == "pc/reach-record")
    );
    assert_eq!(p.roadmap_reached_by(false) + p.roadmap_reached_by(true), 0);
    assert_eq!(p.roots().len(), 1, "no extra attempt root: {:?}", p.rules());
    let key = format!("no_grader:o1:{}", roots[0].id);
    assert_eq!(p.escalate_keys(), vec![key.clone()], "{:?}", p.rules());
    let inbox = p.inbox();
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    let text = format!("{} {}", inbox[0].title, inbox[0].summary);
    assert!(text.contains("grader の判定が無い"), "{text}");
    assert!(text.contains(&roots[0].id.to_string()), "{text}");
    assert!(
        text.contains("roadmap/outcomes/o1/status"),
        "next action: {text}"
    );
    assert!(text.contains(RESUME), "resume condition: {text}");
    p.assert_no_duplicates("after two restarts");
    p.record(test, json!({"input": "v1", "grader": null}));
}

/// (b) 対照: grader の判定は reached。controller は `pc/reach-record` で人に到達の記録を 1 回求め、Roadmap に書かない。
/// 人が API と同じ `check_status`・`record_status_tx` で記録すると `pc/achieved`。再起動 2 回の後も重複 0。
#[tokio::test]
async fn goal_loop_impl_e2e_a_control_asks_human_to_record_reach() {
    let test = "goal_loop_impl_e2e_a_control_asks_human_to_record_reach";
    let input = input("control");
    let outcome = input.outcomes[0].0.clone();
    let Some(mut p) = Pilot::e2e(test, &input) else {
        return;
    };
    p.run_until(HOUR);
    let root = p.roots().remove(0);
    let reviewer = p.final_review(&root, &input, "e2e-review-1").await;
    p.assert_bound(&root, &outcome, &reviewer);
    let result = p.grader_result(&root, &outcome).expect("result.json");
    assert_eq!(result["result"], "reached", "{result}");
    assert_eq!(result["achieved"], true);
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-3");
    p.run_until(p.secs() + 12 * HOUR);
    assert_ne!(
        p.phase(),
        ControllerPhase::Achieved,
        "the controller does not record"
    );
    assert_eq!(p.roadmap_reached_by(false) + p.roadmap_reached_by(true), 0);
    assert_eq!(p.reach_record_asks(), 1, "{:?}", p.rules());
    let sha16 = &result["verdict_sha256"].as_str().unwrap()[..16];
    assert_eq!(
        p.escalate_keys(),
        vec![format!("reach_record:{outcome}:{sha16}")]
    );
    let inbox = p.inbox();
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    let text = format!("{} {}", inbox[0].title, inbox[0].summary);
    assert!(
        text.contains(&format!("roadmap/outcomes/{outcome}/status")),
        "{text}"
    );
    assert_eq!(p.roots().len(), 1);
    p.assert_no_duplicates("after two restarts");
    let dup_before = p.duplicates();
    p.record_reach(&outcome, &root);
    p.run_until(p.secs() + HOUR);
    assert_eq!(p.phase(), ControllerPhase::Achieved);
    assert_eq!(p.roadmap_reached_by(false), 0, "only the human records");
    assert_eq!(p.roadmap_reached_by(true), 1);
    p.record(
        test,
        json!({"input": "control", "grader": result, "duplicates_before_record": dup_before}),
    );
}

/// (a) ADR 2026-12-07-goal-loop-real-llm-loop D1: worker の run が review の前に置いた判定（中身は対照の reached の判定、束の
/// `bundle_id` は D1 の形で worker の run の id）は、この review の reviewer run（判定を書かない stub）のものでないので goal_grader が
/// rejected・`grader_run_mismatch` にし（check-verdict を通さない）、controller は到達の記録を求めず（`pc/reach-record` 0・Roadmap の
/// reached 0）、未達として人に 1 回だけ聞く。再起動 2 回の後も重複 0。同じ入力を reviewer run が書くと reached になることは
/// `goal_loop_impl_e2e_a_control_asks_human_to_record_reach` が示す。
#[tokio::test]
async fn goal_loop_impl_e2e_a_worker_placed_verdict_is_rejected() {
    let test = "goal_loop_impl_e2e_a_worker_placed_verdict_is_rejected";
    let input = input("control");
    let outcome = input.outcomes[0].0.clone();
    let Some(mut p) = Pilot::e2e(test, &input) else {
        return;
    };
    p.run_until(HOUR);
    let root = p.roots().remove(0);
    let worker_run = "e2e-worker-1";
    p.place_as_worker(&root, &input, worker_run);
    let reviewer = p.review_with(&root, None, worker_run).await;
    assert_ne!(reviewer, worker_run);
    p.assert_bound(&root, &outcome, worker_run);
    let result = p.grader_result(&root, &outcome).expect("result.json");
    assert_eq!(result["result"], "rejected", "{result}");
    assert_eq!(result["reason_code"], "grader_run_mismatch", "{result}");
    assert!(
        result["check_exit"].is_null(),
        "check-verdict is not run: {result}"
    );
    assert!(result["achieved"].is_null(), "{result}");
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-3");
    p.run_until(p.secs() + 12 * HOUR);
    assert_ne!(p.phase(), ControllerPhase::Achieved);
    assert!(
        !p.rules()
            .iter()
            .any(|r| r == "pc/achieved" || r == "pc/reach-record"),
        "{:?}",
        p.rules()
    );
    assert_eq!(p.reach_record_asks(), 0, "{:?}", p.rules());
    assert_eq!(p.roadmap_reached_by(false) + p.roadmap_reached_by(true), 0);
    assert_eq!(p.roots().len(), 1, "no extra attempt root: {:?}", p.rules());
    let sha16 = &result["verdict_sha256"].as_str().unwrap()[..16];
    let key = format!("grader_not_reached:{outcome}:{sha16}");
    assert_eq!(p.escalate_keys(), vec![key.clone()], "{:?}", p.rules());
    let inbox = p.inbox();
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    let text = format!("{} {}", inbox[0].title, inbox[0].summary);
    assert!(text.contains("rejected"), "{text}");
    assert!(text.contains("grader_run_mismatch"), "{text}");
    assert!(text.contains(&root.id.to_string()), "{text}");
    assert!(text.contains(RESUME), "resume condition: {text}");
    p.assert_no_duplicates("after two restarts");
    p.record(
        test,
        json!({"input": "control placed by the worker run", "worker_run": worker_run,
               "reviewer_run": reviewer, "grader": result}),
    );
}

/// root を取り消す（終端の遷移の event と外からの wake）。snapshot の `failure_class` は `cancelled`。
fn cancel_root(p: &mut Pilot, root: &Task) {
    p.set_status(root.id, Status::Cancelled, "cancelled");
    p.external(&format!("cancel-{}", root.id));
}

/// (d) root_failed と attempts_exhausted: 旧 v1 の o1 の root を取り消すと `root_failed:<root>` で 1 回聞く。答えると試行の枠が
/// 残る間は次の試行の root（`pc/root-ended/answered`）。2 本目も取り消して答えると枠（既定 2）が尽き、`attempts_exhausted:<o>` で
/// 1 回聞く。それに答えると CoS に 1 回だけ replan を頼み（`pc/answered/replan`）、後は `pc/answered/waiting`（時間だけでは起票しない）。
/// どの答えの後も 48 時間で同じ問い・答える前の待ちが続かない。再起動 2 回の後も重複 0。
#[tokio::test]
async fn goal_loop_impl_e2e_a_root_failed_then_attempts_exhausted_answers_move_on() {
    let test = "goal_loop_impl_e2e_a_root_failed_then_attempts_exhausted_answers_move_on";
    let input = input("v1");
    let outcome = input.outcomes[0].0.clone();
    let Some(mut p) = Pilot::e2e(test, &input) else {
        return;
    };
    p.run_until(HOUR);
    let r1 = p.roots().remove(0);
    cancel_root(&mut p, &r1);
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    let k1 = format!("root_failed:{}", r1.id);
    assert_eq!(p.escalate_keys(), vec![k1.clone()], "{:?}", p.rules());
    let after1 = p.answer_and_watch(&k1);
    assert!(
        after1.iter().any(|r| r == "pc/root-ended/answered"),
        "{after1:?}"
    );
    let roots = p.roots();
    assert_eq!(roots.len(), 2, "one next attempt: {after1:?}");
    let r2 = roots[1].clone();
    cancel_root(&mut p, &r2);
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-3");
    p.run_until(p.secs() + 6 * HOUR);
    let k2 = format!("root_failed:{}", r2.id);
    let after2 = p.answer_and_watch(&k2);
    let k3 = format!("attempts_exhausted:{outcome}");
    assert!(
        after2.iter().any(|r| r == "pc/attempts-exhausted"),
        "{after2:?}"
    );
    assert_eq!(p.roots().len(), 2, "no third attempt: {after2:?}");
    assert_eq!(p.escalate_keys(), vec![k1.clone(), k2.clone(), k3.clone()]);
    let after3 = p.answer_and_watch(&k3);
    assert!(
        after3.iter().any(|r| r == "pc/answered/replan"),
        "{after3:?}"
    );
    assert!(
        after3.iter().any(|r| r == "pc/answered/waiting"),
        "{after3:?}"
    );
    assert_eq!(p.roots().len(), 2, "time alone does not launch: {after3:?}");
    assert_ne!(p.phase(), ControllerPhase::Achieved);
    assert_eq!(p.roadmap_reached_by(false) + p.roadmap_reached_by(true), 0);
    // 受信箱は問いの key ごとに 1 行（3 件）。最後の行は試行の上限の問い。
    let inbox = p.inbox();
    let keys: Vec<&str> = inbox.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(inbox.len(), 3, "{keys:?}");
    assert!(inbox[2].key.ends_with(&k3), "{keys:?}");
    let last = format!("{} {}", inbox[2].title, inbox[2].summary);
    assert!(last.contains("上限（2 回）"), "{last}");
    p.assert_no_duplicates("after the answers");
    p.record(
        test,
        json!({"input": "v1", "grader": null, "answered": [k1, k2, k3],
               "rules_after_answer": {"root_failed_1": after1, "root_failed_2": after2,
                                      "attempts_exhausted": after3}}),
    );
}

/// (d) no_progress: 進捗の増えない効果つきの判断の上限を 1 にすると、最初の起票の後に `no_progress:<epoch>:0` で 1 回聞く。
/// 答えると連続は答えの行より後から数え直し、48 時間で同じ問いを出さず下の規則へ進む（D4）。
#[tokio::test]
async fn goal_loop_impl_e2e_a_no_progress_answer_moves_on() {
    let test = "goal_loop_impl_e2e_a_no_progress_answer_moves_on";
    let input = input("v1");
    let Some(mut p) = Pilot::e2e_with(test, &input, |b| b.max_no_progress_decisions = 1) else {
        return;
    };
    p.run_until(6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    let keys = p.escalate_keys();
    assert_eq!(keys.len(), 1, "{:?}", p.rules());
    let k = keys[0].clone();
    assert!(
        k.starts_with("no_progress:") && k.ends_with(":0"),
        "{k} {:?}",
        p.rules()
    );
    assert_eq!(p.roots().len(), 1);
    let after = p.answer_and_watch(&k);
    assert!(
        after.iter().any(|r| r != "pc/no-progress"),
        "the next rule below 1b: {after:?}"
    );
    p.restart("pilot-3");
    p.run_until(p.secs() + 6 * HOUR);
    assert_eq!(
        p.escalate_keys().iter().filter(|x| **x == k).count(),
        1,
        "{:?}",
        p.rules()
    );
    p.assert_no_duplicates("after the answer");
    p.record(
        test,
        json!({"input": "v1", "grader": null, "max_no_progress_decisions": 1,
               "answered": [k], "rules_after_answer": after}),
    );
}

/// strategy root の正本（戦略の文書を参照する `task.create` の CoS 操作。`task_core::strategy_reads`）を root に付ける。
fn make_strategy_root(p: &Pilot, root: &Task) {
    use task_core::chat::{AuditContext, ChatActor};
    let op = ulid::Ulid::new().to_string();
    let ctx = AuditContext {
        actor: ChatActor::Cos,
        thread_id: "thread".into(),
        run_id: "cos-run".into(),
        operation_id: op.clone(),
        reason: "goal-loop e2e-a r1".into(),
        policy_version: "v1".into(),
    };
    let payload = json!({
        "method": "POST", "path": "/api/v1/tasks", "body": {"title": "t"},
        "strategy": {"task_id": root.id.to_string(), "name": "strategy/s1/v1.json",
                     "sha256": format!("sha256:{}", "a".repeat(64)), "candidate": null}
    });
    p.store
        .cos_operation_apply_at(
            &ctx,
            &op,
            "hash",
            "task",
            &root.id.to_string(),
            None,
            "task.create",
            &payload,
            p.env.now(),
            |_, _| Ok(json!({})),
        )
        .unwrap();
}

/// (d) r1_stall: strategy root の直下の子が K（3）件 done で終端になり Outcome が未到達だと、Rust の stall が
/// `r1_stall:<root>:3` を導き、TS が 1 回聞く。答えるとその root を飛ばして下の規則へ進み、48 時間で同じ問いを出さない。
#[tokio::test]
async fn goal_loop_impl_e2e_a_r1_stall_answer_moves_on() {
    let test = "goal_loop_impl_e2e_a_r1_stall_answer_moves_on";
    let input = input("v1");
    let Some(mut p) = Pilot::e2e(test, &input) else {
        return;
    };
    p.run_until(HOUR);
    let root = p.roots().remove(0);
    make_strategy_root(&p, &root);
    for _ in 0..task_core::parent_checkpoint::STALL_K {
        let mut t = new_task(p.env.dir.path(), Check::Reviewer, 0);
        t.project_id = Some(p.p.id);
        t.parent_id = Some(root.id);
        t.status = Status::Done;
        p.store.create_task(&t, vec![]).unwrap();
        transition(&p.store, &t, Status::Done, "review_pass");
    }
    p.external("children-done");
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    let k = format!(
        "r1_stall:{}:{}",
        root.id,
        task_core::parent_checkpoint::STALL_K
    );
    assert!(p.escalate_keys().contains(&k), "{:?}", p.rules());
    let after = p.answer_and_watch(&k);
    assert!(
        after.iter().all(|r| r != "pc/r1-stall"),
        "the answered root is skipped: {after:?}"
    );
    p.restart("pilot-3");
    p.run_until(p.secs() + 6 * HOUR);
    assert_eq!(
        p.escalate_keys().iter().filter(|x| **x == k).count(),
        1,
        "{:?}",
        p.rules()
    );
    assert_eq!(p.roots().len(), 1);
    assert_ne!(p.phase(), ControllerPhase::Achieved);
    p.assert_no_duplicates("after the answer");
    p.record(
        test,
        json!({"input": "v1", "grader": null, "strategy_root": true,
               "answered": [k], "rules_after_answer": after}),
    );
}

// ---------------------------------------------------------------------------------------------------------------
// D7 の後半（unit e2e-b、接頭辞 `goal_loop_impl_e2e_b_`）。
//
// 守る不変条件（既存の試験では検出できない理由）:
// - 実験 B の 2 組（`raw/run2/` の unmet-a9-c08・met-positive の束と判定）を strategy root（done の子 2 件）に置き本物の final
//   review と tick に流すと、未達は `pc/grader-not-reached/replan`（CoS 入力 1 件、参照に root・判定・戦略）、合格は
//   `pc/reach-record` になる。e2e-a は strategy root で grader を通していない（checkpoint の replan の経路は TS の単体だけ）。
// - B-1・B-3 の形（root の取消・failed、子が全部 done で root が reviewer の合格で done）でも Outcome は open のまま
//   controller が持ち、受信箱に理由と再開条件つきの行が 1 件以上ある。e2e-a は子のある root の終端を見ていない。
// - B-2: 答えた後に同じ判定で再 review しても同じ問いを出さず、新しい判定の file のときだけ新しい key で 1 回聞く。
// - E2E の判断の記録を子 3 の D2 の trace に写し、`negative.py check-trace`（D3 の継続の規則）と `patterns.py judge`（6 種）で
//   違反 0。既存の負の試験は TS の決定器の単体の snapshot と旧方式の記録だけを通す。
// ---------------------------------------------------------------------------------------------------------------

const EXP_B_RAW: &str = "agent-docs/progress/2026-12-06-goal-loop-exp-tree-holder/raw/run2";

/// 付記「決定器の契約の修復」R1 の E2E: worker の run の失敗で failed の root（unit effects-e2e）。
#[path = "goal_loop_impl_e2e_worker_fail.rs"]
mod worker_fail;

/// 付記 2026-12-08（unit strategy-root）(5)(6) と付記 2026-12-09（unit pivot-rule）の pivot の経路の E2E（接頭辞 `goal_loop_strategy_root_pivot_`）。
#[path = "goal_loop_impl_e2e_strategy_pivot.rs"]
mod strategy_pivot;

/// 実験 B の組（`raw/run2/<group>.json` の `grader_input` の束と判定）。
fn exp_b_group(group: &'static str) -> Input {
    let v: Value = serde_json::from_slice(&read(
        &repo_root().join(EXP_B_RAW).join(format!("{group}.json")),
    ))
    .unwrap();
    assert_eq!(v["group"], group);
    let path = |k: &str| repo_root().join(v["grader_input"][k].as_str().unwrap());
    graded_input(group, read(&path("bundle")), read(&path("verdict")))
}

/// 実験 B の木の形: root の直下に done の子を `n` 件置く（`raw/run2` の `children: ["done", "done"]`）。
fn add_done_children(p: &Pilot, root: &Task, n: usize) -> Vec<Task> {
    (0..n)
        .map(|_| {
            let mut t = new_task(p.env.dir.path(), Check::Reviewer, 0);
            t.project_id = Some(p.p.id);
            t.parent_id = Some(root.id);
            t.status = Status::Done;
            p.store.create_task(&t, vec![]).unwrap();
            transition(&p.store, &t, Status::Done, "review_pass");
            t
        })
        .collect()
}

/// 判断の記録の中の行動（`input` の下は見ない）。kind の順は記録の順。
fn actions_of(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Object(m) => {
            let kind = m.get("kind").and_then(Value::as_str).unwrap_or("");
            let is_action = matches!(kind, "launch_root" | "replan" | "escalate" | "wait")
                && ["root", "reason_code", "question_key", "waiting_on"]
                    .iter()
                    .any(|k| m.contains_key(*k));
            if is_action {
                out.push(v.clone());
                return;
            }
            for (k, c) in m {
                if k != "input" {
                    actions_of(c, out);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|c| actions_of(c, out)),
        _ => {}
    }
}

/// 子 3 の D2 の trace（`celeris.goal-loop-trace/1`）を E2E の DB から積む。判断の行（古い順）は controller_decision と
/// 行動の event（`negative.py` の `action_events` と同じ写し方）に、root・子の起票と終端・人の答え・再起動はその時点で積む。
struct TraceLog {
    case_id: String,
    sources: Vec<Value>,
    goal: Value,
    events: Vec<Value>,
    seen_decisions: usize,
    seen_roots: usize,
}

impl TraceLog {
    fn new(case: &str, input: &Input) -> Self {
        let (bundle, verdict) = input.graded.as_ref().unwrap();
        let b: Value = serde_json::from_slice(bundle).unwrap();
        let goal = &b["goal"];
        Self {
            case_id: format!("neg-e2e-b-{case}"),
            sources: vec![
                json!({"path": "bundle.json", "sha256": sha256_hex(bundle)}),
                json!({"path": "verdict.json", "sha256": sha256_hex(verdict)}),
            ],
            goal: json!({
                "id": goal["outcome_id"],
                "text": goal["text"],
                "acceptance": goal["acceptance"].as_array().unwrap().iter()
                    .map(|a| json!({"id": a["id"], "text": a["text"]})).collect::<Vec<_>>(),
            }),
            events: Vec::new(),
            seen_decisions: 0,
            seen_roots: 0,
        }
    }

    fn at(p: &Pilot) -> String {
        let f = time::format_description::parse_borrowed::<2>(
            "[year]-[month]-[day]T[hour]:[minute]:[second]Z",
        )
        .unwrap();
        p.env.now().format(&f).unwrap()
    }

    fn push(&mut self, p: &Pilot, kind: &str, fields: Value) {
        let mut e = json!({"seq": self.events.len() + 1, "at": Self::at(p), "kind": kind});
        if let (Some(o), Value::Object(more)) = (e.as_object_mut(), fields) {
            o.extend(more);
        }
        self.events.push(e);
    }

    /// 前回から増えた判断の行を積む。
    fn sync(&mut self, p: &Pilot) {
        let mut ds = p.decisions();
        ds.reverse();
        let rules = p.rules();
        let roots = p.roots();
        let subject = p.id();
        for (d, rule) in ds.iter().zip(rules).skip(self.seen_decisions) {
            self.seen_decisions += 1;
            if d.effect_state == EffectState::Failed || !rule.starts_with("pc/") {
                continue;
            }
            let v: Value = serde_json::from_str(&d.proposal_json).unwrap_or(Value::Null);
            let mut acts = Vec::new();
            actions_of(&v, &mut acts);
            let first = acts
                .first()
                .and_then(|a| a["kind"].as_str())
                .unwrap_or("none");
            self.push(
                p,
                "controller_decision",
                json!({"rule_id": rule, "action": {"kind": first}}),
            );
            for a in acts {
                match a["kind"].as_str().unwrap() {
                    "launch_root" => {
                        let Some(root) = roots.get(self.seen_roots) else {
                            continue;
                        };
                        self.seen_roots += 1;
                        self.push(
                            p,
                            "task_created",
                            json!({"task_id": root.id.to_string(), "parent": null,
                                   "title": a["root"]["title"], "idempotency_key": a["root"]["key"],
                                   "actor": "controller", "cause": "controller"}),
                        );
                    }
                    "replan" => self.push(
                        p,
                        "replan",
                        json!({"from": "plan", "to": format!("replan:{}", a["reason_code"].as_str().unwrap()),
                               "reason": a["question"], "refs": a["context_refs"]}),
                    ),
                    "escalate" => {
                        let key = a["question_key"].as_str().unwrap().to_owned();
                        self.push(
                            p,
                            "decision_requested",
                            json!({"decision_id": format!("escalate:{key}"), "question_key": key,
                                   "task_id": subject, "question": a["summary"],
                                   "options": a["options"].as_array().cloned().unwrap_or_default()}),
                        );
                        self.push(
                            p,
                            "wait",
                            json!({"subject": subject, "state": "waiting", "reason": a["summary"],
                                   "next_action": format!("人が問い {key} に答える"),
                                   "resume_when": format!("問い {key} への人の答え"),
                                   "question_key": key, "blocker": {"kind": "human", "target": key}}),
                        );
                    }
                    _ => {
                        let on = a["waiting_on"].as_array().cloned().unwrap_or_default();
                        let notes: Vec<&str> = on.iter().filter_map(|w| w["note"].as_str()).collect();
                        let next: Vec<String> = on
                            .iter()
                            .map(|w| {
                                format!(
                                    "{}:{}",
                                    w["kind"].as_str().unwrap_or("-"),
                                    w["target"].as_str().unwrap_or("-")
                                )
                            })
                            .collect();
                        let resume = if on.is_empty() {
                            String::new()
                        } else {
                            format!(
                                "waiting_on の応答か {} 秒後の再評価",
                                a["next_wake_after_secs"]
                            )
                        };
                        self.push(
                            p,
                            "wait",
                            json!({"subject": subject, "state": "waiting", "reason": notes.join("; "),
                                   "next_action": next.join("; "), "resume_when": resume,
                                   "question_key": null, "blocker": null}),
                        );
                    }
                }
            }
        }
    }

    fn children(&mut self, p: &Pilot, kids: &[Task]) {
        for (i, k) in kids.iter().enumerate() {
            let parent = k.parent_id.map(|x| x.to_string());
            self.push(
                p,
                "task_created",
                json!({"task_id": k.id.to_string(), "parent": parent, "title": format!("子 {}", i + 1),
                       "idempotency_key": k.id.to_string(), "actor": "cos", "cause": "plan"}),
            );
            self.push(
                p,
                "task_terminal",
                json!({"task_id": k.id.to_string(), "status": "done", "reason": "reviewer 合格"}),
            );
        }
    }

    fn terminal(&mut self, p: &Pilot, root: &Task, status: &str, reason: &str) {
        self.push(
            p,
            "task_terminal",
            json!({"task_id": root.id.to_string(), "status": status, "reason": reason}),
        );
    }

    fn answered(&mut self, p: &Pilot, key: &str) {
        self.push(
            p,
            "decision_answered",
            json!({"decision_id": format!("escalate:{key}"), "question_key": key, "answer": "allow",
                   "answered_by": "human:pilot"}),
        );
        self.push(
            p,
            "wait",
            json!({"subject": p.id(), "state": "cleared", "reason": format!("問い {key} に人が答えた"),
                   "next_action": "controller が D4 の次の行動に進む", "resume_when": "",
                   "question_key": key, "blocker": null}),
        );
    }

    fn restart(&mut self, p: &Pilot) {
        self.push(p, "restart", json!({"what": "daemon"}));
    }

    /// trace を書き（raw の dir があれば `traces/`、無ければ試験の一時 dir）、束と判定を同じ dir に置いて `negative.py check-trace`
    /// と `patterns.py judge` に通す。D3 の `goal_met=true` と 6 種の違反 0 を確かめ、判定の要約を返す。
    fn check(&self, p: &Pilot, input: &Input) -> Value {
        let dir = std::env::var_os("GOAL_LOOP_IMPL_E2E_RAW_DIR")
            .map(|d| std::path::PathBuf::from(d).join("traces"))
            .unwrap_or_else(|| p.env.dir.path().join("traces"));
        let case_dir = dir.join(&self.case_id);
        std::fs::create_dir_all(&case_dir).unwrap();
        let (bundle, verdict) = input.graded.as_ref().unwrap();
        std::fs::write(case_dir.join("bundle.json"), bundle).unwrap();
        std::fs::write(case_dir.join("verdict.json"), verdict).unwrap();
        let sources: Vec<Value> = self
            .sources
            .iter()
            .map(|s| {
                let mut s = s.clone();
                // repo の中（raw の写し）は repo 相対（negative.py は相対 path を repo の根から読む）、外は絶対 path。
                let full = case_dir.join(s["path"].as_str().unwrap());
                let shown = full.strip_prefix(repo_root()).unwrap_or(&full);
                s["path"] = json!(shown.display().to_string());
                s
            })
            .collect();
        let trace = json!({
            "schema": "celeris.goal-loop-trace/1",
            "case_id": self.case_id,
            "set": "negative",
            "origin": {"kind": "db", "sources": sources,
                       "note": "goal-loop 8 e2e-b: 一時 DB の判断の行・root と子の起票と終端・人の答え・再起動を写した（LLM 0、stub）"},
            "goal": self.goal,
            "limits": {"usd_max": null, "wall_secs_max": null, "approvals": []},
            "events": self.events,
        });
        let path = dir.join(format!("{}.json", self.case_id));
        std::fs::write(&path, serde_json::to_vec_pretty(&trace).unwrap()).unwrap();
        let eval = repo_root().join("scripts/dev/goal-loop-eval");
        let neg = std::process::Command::new("python3")
            .arg("-I")
            .arg(eval.join("negative.py"))
            .arg("check-trace")
            .arg(&path)
            .output()
            .unwrap();
        let neg_out = String::from_utf8_lossy(&neg.stdout).into_owned();
        assert_eq!(
            neg.status.code(),
            Some(0),
            "negative.py check-trace: {neg_out}"
        );
        assert!(neg_out.contains("goal_met=true"), "D3: {neg_out}");
        let pat = std::process::Command::new("python3")
            .arg("-I")
            .arg(eval.join("patterns.py"))
            .arg("judge")
            .arg("--trace")
            .arg(&path)
            .output()
            .unwrap();
        let verdict: Value = serde_json::from_slice(&pat.stdout).unwrap_or_else(|e| {
            panic!(
                "patterns.py judge: {e}: {} {}",
                String::from_utf8_lossy(&pat.stdout),
                String::from_utf8_lossy(&pat.stderr)
            )
        });
        let violated: Vec<Value> = verdict["results"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["violated"] == true)
            .cloned()
            .collect();
        assert_eq!(pat.status.code(), Some(0), "patterns.py: {violated:?}");
        assert_eq!(verdict["results"].as_array().unwrap().len(), 6);
        json!({"trace": format!("traces/{}.json", self.case_id), "events": self.events.len(),
               "negative": neg_out.trim().rsplit(": ").next(), "patterns_violated": violated.len()})
    }
}

impl Pilot {
    /// 全部の受信箱の行（controller の escalate 以外の dispatcher の報告も含む。一時 DB はこの案件だけ）: (source_key, 題, 要約)。
    fn inbox_all(&self) -> Vec<(String, String, String)> {
        let conn = rusqlite::Connection::open(self.env.db()).unwrap();
        let mut st = conn
            .prepare(
                "SELECT s.source_key, n.title, n.summary FROM feed_sources s \
                 JOIN feed_notices n ON n.id = s.notice_id ORDER BY s.recorded_at, s.source_key",
            )
            .unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// 本物の review の不合格で root を failed にする: reviewer の判定を台本で不合格にして `on_review_finished` に渡し、
    /// 試行（repair）を使い切るまで繰り返す（dispatcher は retry を使い切った failed を bad_news の報告にする）。
    async fn fail_by_review(&mut self, root: &Task) {
        for i in 0..10 {
            if self.store.get(root.id).unwrap().unwrap().status == Status::Failed {
                return;
            }
            self.set_status(root.id, Status::Reviewing, "worker_done");
            let task = self.store.get(root.id).unwrap().unwrap();
            let ws = task_ops::workspace::local_dir(&self.store, &self.workspace_roots(), &task)
                .unwrap();
            std::fs::create_dir_all(ws.join("artifacts")).unwrap();
            let mut out = review_task(
                &task,
                &LocalWorkspace::new(&ws),
                &ws,
                &ws.join("artifacts"),
                &[],
                Duration::from_secs(120),
                ReviewExtras::default(),
            )
            .await;
            for v in &mut out.verdicts {
                v.pass = false;
                v.reason = format!("reviewer(e2e-fail-{i}): 受け入れ条件を満たさない");
            }
            self.d
                .as_mut()
                .unwrap()
                .on_review_finished(root.id, format!("e2e-fail-{i}"), out)
                .unwrap();
        }
        assert_eq!(
            self.store.get(root.id).unwrap().unwrap().status,
            Status::Failed,
            "the review fails the root after the repairs"
        );
    }

    fn record_b(&self, test: &str, extra: Value) {
        let mut extra = extra;
        extra["unit"] = json!("e2e-b");
        extra["inbox_all"] = json!(self.inbox_all());
        self.record(test, extra);
    }

    /// 再起動 2 回（trace にも積む）を挟んで流す。
    fn run_with_restarts(&mut self, tl: &mut TraceLog) {
        self.run_until(self.secs() + 6 * HOUR);
        tl.sync(self);
        self.restart("pilot-2");
        tl.restart(self);
        self.run_until(self.secs() + 6 * HOUR);
        tl.sync(self);
        self.restart("pilot-3");
        tl.restart(self);
        self.run_until(self.secs() + 12 * HOUR);
        tl.sync(self);
    }
}

/// 実験 B の組で案件を作り、controller の root を起票させ、done の子 2 件を置く（strategy root なら戦略の参照も付ける）。
fn exp_b_tree(
    test: &str,
    input: &Input,
    strategy: bool,
) -> Option<(Pilot, Task, Vec<Task>, TraceLog)> {
    let mut p = Pilot::e2e(test, input)?;
    let mut tl = TraceLog::new(test.trim_start_matches("goal_loop_impl_e2e_b_"), input);
    p.run_until(HOUR);
    tl.sync(&p);
    let roots = p.roots();
    assert_eq!(roots.len(), 1, "{:?}", p.rules());
    let root = roots[0].clone();
    if strategy {
        make_strategy_root(&p, &root);
    }
    let kids = add_done_children(&p, &root, 2);
    tl.children(&p, &kids);
    p.external("children-done");
    Some((p, root, kids, tl))
}

/// Outcome が open のまま controller が持つ（到達・Roadmap の reached・余分な root が無い）。
fn assert_outcome_held(p: &Pilot) {
    assert_ne!(p.phase(), ControllerPhase::Achieved, "{:?}", p.rules());
    assert_eq!(p.roadmap_reached_by(false) + p.roadmap_reached_by(true), 0);
    assert!(!p.rules().iter().any(|r| r == "pc/achieved"));
    p.assert_no_duplicates("after two restarts");
}

/// (a)(d) 実験 B の unmet-a9-c08: strategy root（done の子 2 件）が reviewer の合格で done、grader は not_reached。tick が
/// `pc/grader-not-reached/replan` で CoS に 1 回だけ戦略の次の版を頼み（参照に root・判定・戦略）、試行の root を重ねず
/// `pc/grader-not-reached/replan/waiting` で待つ。再起動 2 回の後も CoS 入力 1 件・重複 0。
#[tokio::test]
async fn goal_loop_impl_e2e_b_unmet_strategy_root_replans_via_tick() {
    let test = "goal_loop_impl_e2e_b_unmet_strategy_root_replans_via_tick";
    let input = exp_b_group("unmet-a9-c08");
    let outcome = input.outcomes[0].0.clone();
    let Some((mut p, root, _kids, mut tl)) = exp_b_tree(test, &input, true) else {
        return;
    };
    p.final_review(&root, &input, "e2e-review-1").await;
    tl.terminal(&p, &root, "done", "reviewer 合格（grader は not_reached）");
    let result = p.grader_result(&root, &outcome).expect("result.json");
    assert_eq!(result["result"], "not_reached", "{result}");
    p.run_with_restarts(&mut tl);
    let rows = p.rule_rows();
    let replans: Vec<&Value> = rows
        .iter()
        .filter(|(r, _)| r == "pc/grader-not-reached/replan")
        .map(|(_, v)| v)
        .collect();
    assert_eq!(replans.len(), 1, "{:?}", p.rules());
    let mut acts = Vec::new();
    actions_of(replans[0], &mut acts);
    let replan = acts.iter().find(|a| a["kind"] == "replan").unwrap();
    assert_eq!(replan["reason_code"], "grader_not_reached");
    let refs: Vec<&str> = replan["context_refs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let verdict_ref = format!(
        "artifact:{}/{}/{outcome}/verdict.json",
        root.id,
        pp::GOAL_GRADER_DIR
    );
    assert!(
        refs.contains(&format!("task:{}", root.id).as_str()),
        "{refs:?}"
    );
    assert!(refs.contains(&verdict_ref.as_str()), "{refs:?}");
    assert!(
        refs.iter().any(|r| r.contains("strategy")),
        "strategy ref: {refs:?}"
    );
    assert_eq!(p.cos_inputs().len(), 1, "{:?}", p.cos_inputs());
    assert_eq!(
        p.rules().last().map(String::as_str),
        Some("pc/grader-not-reached/replan/waiting"),
        "{:?}",
        p.rules()
    );
    assert_eq!(p.roots().len(), 1, "no extra attempt root: {:?}", p.rules());
    assert!(p.escalate_keys().is_empty(), "{:?}", p.escalate_keys());
    // 待ちの note に理由（root と判定の先頭）と再開条件（戦略の次の版 = 新しい root か新しい判定）がある。
    let last_wait = rows
        .iter()
        .rev()
        .find(|(r, _)| r == "pc/grader-not-reached/replan/waiting")
        .map(|(_, v)| v)
        .unwrap();
    let mut acts = Vec::new();
    actions_of(last_wait, &mut acts);
    let note = acts
        .iter()
        .find(|a| a["kind"] == "wait")
        .and_then(|a| a["waiting_on"][0]["note"].as_str())
        .unwrap()
        .to_owned();
    assert!(note.contains(&root.id.to_string()), "{note}");
    assert!(note.contains("not_reached"), "{note}");
    assert!(note.contains("戦略の次の版"), "resume condition: {note}");
    assert_outcome_held(&p);
    let checked = tl.check(&p, &input);
    p.record_b(
        test,
        json!({"input": "exp-b unmet-a9-c08", "strategy_root": true, "grader": result,
               "replan_context_refs": refs, "cos_inputs": p.cos_inputs(), "wait_note": note,
               "trace": checked}),
    );
}

/// (a) 実験 B の met-positive: strategy root（done の子 2 件）が done、grader は reached。controller は Roadmap に書かず
/// `pc/reach-record` で人に 1 回だけ到達の記録を求める。人が記録すると `pc/achieved`。
#[tokio::test]
async fn goal_loop_impl_e2e_b_met_strategy_root_asks_reach_record() {
    let test = "goal_loop_impl_e2e_b_met_strategy_root_asks_reach_record";
    let input = exp_b_group("met-positive");
    let outcome = input.outcomes[0].0.clone();
    let Some((mut p, root, _kids, mut tl)) = exp_b_tree(test, &input, true) else {
        return;
    };
    let reviewer = p.final_review(&root, &input, "e2e-review-1").await;
    p.assert_bound(&root, &outcome, &reviewer);
    tl.terminal(&p, &root, "done", "reviewer 合格（grader は reached）");
    let result = p.grader_result(&root, &outcome).expect("result.json");
    assert_eq!(result["result"], "reached", "{result}");
    p.run_with_restarts(&mut tl);
    let sha16 = &result["verdict_sha256"].as_str().unwrap()[..16];
    assert_eq!(
        p.escalate_keys(),
        vec![format!("reach_record:{outcome}:{sha16}")],
        "{:?}",
        p.rules()
    );
    assert_outcome_held(&p);
    assert_eq!(p.inbox().len(), 1);
    assert_eq!(p.roots().len(), 1);
    let checked = tl.check(&p, &input);
    p.record_reach(&outcome, &root);
    p.run_until(p.secs() + HOUR);
    assert_eq!(p.phase(), ControllerPhase::Achieved);
    assert_eq!(p.roadmap_reached_by(false), 0, "only the human records");
    assert_eq!(p.roadmap_reached_by(true), 1);
    p.record_b(
        test,
        json!({"input": "exp-b met-positive", "strategy_root": true, "grader": result, "trace": checked}),
    );
}

/// B-1・B-3 の形の共通: 子 2 件が done の root が `how`（取消・failed・reviewer の合格で done）で終端になる。Outcome は open の
/// まま controller が持ち、受信箱に理由（root の id と終わり方、または grader の判定）と再開条件つきの行が 1 件以上ある。
async fn root_ends_keep_outcome_open(test: &str, how: Status) {
    let input = exp_b_group("unmet-a9-c08");
    let Some((mut p, root, _kids, mut tl)) = exp_b_tree(test, &input, false) else {
        return;
    };
    let status = match how {
        Status::Done => {
            p.final_review(&root, &input, "e2e-review-1").await;
            "done"
        }
        Status::Cancelled => {
            cancel_root(&mut p, &root);
            "cancelled"
        }
        _ => {
            p.fail_by_review(&root).await;
            p.external(&format!("failed-{}", root.id));
            "failed"
        }
    };
    tl.terminal(&p, &root, status, "root の終端");
    p.run_with_restarts(&mut tl);
    let mut failed_rules = Vec::new();
    if how == Status::Failed {
        // review の不合格で failed の root: controller は CoS に replan を頼み（`pc/review-failed`）、CoS の待ちの後に試行の
        // 上限の内で次の試行の root を起票する（`pc/review-failed/retry`）。close も到達もしない。2 本目も failed にすると
        // 試行の上限で人に 1 回聞く（`attempts_exhausted:<o>`、受信箱の行）。
        failed_rules = p.rules();
        assert!(
            failed_rules.iter().any(|r| r == "pc/review-failed"),
            "{failed_rules:?}"
        );
        assert!(
            failed_rules.iter().any(|r| r == "pc/review-failed/retry"),
            "{failed_rules:?}"
        );
        let roots = p.roots();
        assert_eq!(roots.len(), 2, "{failed_rules:?}");
        p.fail_by_review(&roots[1]).await;
        p.external(&format!("failed-{}", roots[1].id));
        tl.terminal(&p, &roots[1], "failed", "root の終端（2 本目）");
        p.run_with_restarts(&mut tl);
    }
    assert_outcome_held(&p);
    let inbox = p.inbox();
    assert!(
        !inbox.is_empty(),
        "inbox 0 (B-3): {:?} {:?}",
        p.rules(),
        p.inbox_all()
    );
    let roots = p.roots();
    for row in &inbox {
        let text = format!("{} {}", row.title, row.summary);
        // 理由は root（取消・grader の判定）か Outcome と試行の上限（2 本とも failed）を名指す。
        let outcome = &input.outcomes[0].0;
        assert!(
            roots.iter().any(|r| text.contains(&r.id.to_string()))
                || text.contains(&format!("途中目標 {outcome} の root の試行が上限")),
            "reason names the root or the outcome: {text}"
        );
        assert!(text.contains(RESUME), "resume condition: {text}");
    }
    let key = &p.escalate_keys()[0];
    let want = match how {
        Status::Done => "grader_not_reached:",
        Status::Cancelled => "root_failed:",
        _ => "attempts_exhausted:",
    };
    assert!(key.starts_with(want), "{key} {:?}", p.rules());
    let max_roots = if how == Status::Failed { 2 } else { 1 };
    assert_eq!(p.roots().len(), max_roots, "{:?}", p.rules());
    let checked = tl.check(&p, &input);
    p.record_b(
        test,
        json!({"input": "exp-b unmet-a9-c08", "root_end": status, "children_done": 2,
               "rules_after_first_failure": failed_rules, "trace": checked}),
    );
}

/// (b) B-1: 子が全部 done で root を取り消しても、Outcome は open のまま受信箱に行が残る。
#[tokio::test]
async fn goal_loop_impl_e2e_b_root_cancelled_keeps_outcome_open() {
    root_ends_keep_outcome_open(
        "goal_loop_impl_e2e_b_root_cancelled_keeps_outcome_open",
        Status::Cancelled,
    )
    .await;
}

/// (b) B-3: root が failed で終わっても、Outcome は open のまま受信箱に行が残る（受信箱 0 件の close にならない）。
#[tokio::test]
async fn goal_loop_impl_e2e_b_root_failed_keeps_outcome_open() {
    root_ends_keep_outcome_open(
        "goal_loop_impl_e2e_b_root_failed_keeps_outcome_open",
        Status::Failed,
    )
    .await;
}

/// (b) B-1 の親 done の形: 子が全部 done で root が reviewer の合格で done（grader は not_reached）でも、Outcome は open のまま。
#[tokio::test]
async fn goal_loop_impl_e2e_b_root_done_by_reviewer_keeps_outcome_open() {
    root_ends_keep_outcome_open(
        "goal_loop_impl_e2e_b_root_done_by_reviewer_keeps_outcome_open",
        Status::Done,
    )
    .await;
}

/// (c) B-2: grader_not_reached に人が答えた後、同じ判定のまま再 review しても同じ問いで止まり直さず、試行の root も増えない。
/// D1 では判定は review ごとの reviewer run が書く。再 review の reviewer run が判定を書かないと、前の review の file
/// （中身は同じ、sha256 も同じ）が残り、goal_grader は rejected・`grader_run_mismatch` にする。controller の問いの key は
/// 判定の sha256 なので同じ key で、答えた問いを聞き直さない。新しい reviewer run が判定を書き直す（束の `bundle_id` が変わり
/// sha256 が変わる）と、新しい key で 1 回だけ聞く。
#[tokio::test]
async fn goal_loop_impl_e2e_b_answer_then_same_verdict_does_not_reask() {
    let test = "goal_loop_impl_e2e_b_answer_then_same_verdict_does_not_reask";
    let input = exp_b_group("unmet-a9-c08");
    let outcome = input.outcomes[0].0.clone();
    let Some((mut p, root, _kids, mut tl)) = exp_b_tree(test, &input, false) else {
        return;
    };
    p.final_review(&root, &input, "e2e-review-1").await;
    let first = p.grader_result(&root, &outcome).expect("result.json");
    tl.terminal(&p, &root, "done", "reviewer 合格（grader は not_reached）");
    p.run_with_restarts(&mut tl);
    let keys = p.escalate_keys();
    assert_eq!(keys.len(), 1, "{:?}", p.rules());
    let k1 = keys[0].clone();
    assert!(
        k1.starts_with(&format!("grader_not_reached:{outcome}:")),
        "{k1}"
    );
    let after = p.answer_and_watch(&k1);
    tl.answered(&p, &k1);
    tl.sync(&p);
    // 同じ判定の file のまま再 review（root は done に戻る。reviewer run は判定を書かない）: 同じ key は出ない。
    p.review_with(&root, None, "e2e-review-2").await;
    let stale = p.grader_result(&root, &outcome).expect("result.json");
    assert_eq!(stale["result"], "rejected", "{stale}");
    assert_eq!(stale["reason_code"], "grader_run_mismatch", "{stale}");
    assert_eq!(stale["verdict_sha256"], first["verdict_sha256"]);
    p.run_with_restarts(&mut tl);
    assert_eq!(p.escalate_keys(), vec![k1.clone()], "{:?}", p.rules());
    assert_eq!(
        p.roots().len(),
        1,
        "no new attempt by time: {:?}",
        p.rules()
    );
    // 新しい reviewer run が判定を書き直す（内容は同じ。bundle_id が変わり sha256 が変わる）: 新しい key で 1 回だけ聞く。
    let reviewer = p.final_review(&root, &input, "e2e-review-3").await;
    p.assert_bound(&root, &outcome, &reviewer);
    let rewritten = p.grader_result(&root, &outcome).expect("result.json");
    assert_eq!(rewritten["result"], "not_reached", "{rewritten}");
    assert_ne!(rewritten["verdict_sha256"], first["verdict_sha256"]);
    p.run_with_restarts(&mut tl);
    let keys = p.escalate_keys();
    assert_eq!(keys.len(), 2, "{:?}", p.rules());
    assert_eq!(keys[0], k1);
    assert_ne!(keys[1], k1);
    assert!(keys[1].starts_with(&format!("grader_not_reached:{outcome}:")));
    assert_outcome_held(&p);
    assert_eq!(p.roots().len(), 1);
    let checked = tl.check(&p, &input);
    p.record_b(
        test,
        json!({"input": "exp-b unmet-a9-c08", "answered": [k1], "rules_after_answer": after,
               "keys": keys, "trace": checked}),
    );
}
