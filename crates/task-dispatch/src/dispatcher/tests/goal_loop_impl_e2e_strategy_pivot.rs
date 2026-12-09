//! ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08（unit strategy-root）(5)(6) の pivot の経路の E2E（unit pivot-e2e、
//! 接頭辞 `goal_loop_strategy_root_pivot_`）。
//!
//! [`Pilot`]（一時 DB・本物の dispatcher の controller の tick・control-ts の `buildBundle` で作った本物の TS bundle・仮想時刻・
//! 再起動）に、承認済みの戦略 v1（selected の候補 A、`stop_when` あり）を持つ案件を作り、次の流れを台本で通す。LLM は 0
//! （worker・CoS・人は台本、final review の reviewer と Critic は stub reviewer）。本番の DB・config・daemon に触れない。
//! 1. v1 の文書 task（案件の task。C11 の setup の文書 task と同じ形）が成果物 `strategy/<id>/v1.json` を書き、人が
//!    `strategy-approve-v1` を approve し、final review の Critic が合格して done になる。
//! 2. controller が Outcome の root を起票する。root の objective に付記 (3) の段落（v1 の参照・A・反証の条件）、判断の行の
//!    `root.refs` に v1 の参照、起票の記録（`LaunchRootMeta.strategy`）に v1 と A が入る。
//! 3. 本物の final review（stub reviewer・本物の goal_grader の check-verdict）で root は done、grader は `not_reached`。
//! 4. 既存の規則 `pc/grader-not-reached/replan` が CoS 入力を 1 件置き、`context_refs` に v1 の参照を渡す。
//! 5. 台本の CoS 操作（`cos_operations` の `task.create`、`parent` = root）が v2 の文書 task を起票する。v2 は A を反証する
//!    （A の `state` が `rejected`、`rejected_by` の証拠が root の判定 `goal-grader/<o>/verdict.json` を参照する `refute`）。
//!    B を selected にする。文書は `strategy::validate_document`（CoS の gate と同じ照合、`Intent::Record`）に通る。
//!    人が `strategy-approve-v2` を approve し、final review の Critic（stub reviewer）が合格して done になる。
//! 6. controller の判断の入力の snapshot の `strategy` は v2（selected B）になる。
//! 7. 付記 (5) の結論どおり、既存の規則では v2 の次の root は起きない。48 時間（再起動 2 回）流しても新しい root は 0 件、
//!    `launch_root` は 1 件、replan・CoS 入力は 1 件のまま。v2 の承認の後の判断は `pc/checkpoint/evaluate`（v2 の反証の証拠が
//!    done の root の subtree に置かれ、trigger `refute:…:v2:<証拠>` が due になる）か、同じ判定の待ち
//!    `pc/grader-not-reached/replan/waiting` だけ。この harness は controller の tick だけを回し、評価の side run の完了と
//!    その後の `pc/checkpoint/act` は通さない（その後に root が起きないことは確かめていない）。
//!
//! 守る不変条件（既存の試験では検出できない理由）:
//! - 承認済みの戦略を持つ案件の controller の root は、objective・`refs`・起票の記録に同じ版（v1）と selected の候補 A を持つ。
//!   grader の不到達で CoS に渡す replan の `context_refs` もその版を指す。既存の
//!   `goal_loop_impl_e2e_b_unmet_strategy_root_replans_via_tick` は `cos_operations` の行で strategy root を作る（承認済みの
//!   戦略の無い案件）ので、objective・`refs` を見ない。`goal_loop_strategy_root_` の単体の試験（TS の `launch_root`・Rust の
//!   snapshot・root-link）は tick・final review・grader を通さない。
//! - 反証（v2 の A の `rejected_by` と判定の参照）、v2 の承認（人の approve）、Critic の合格が DB と成果物に残り、controller の
//!   snapshot の `strategy` が v2（B）に変わる。既存の試験は replan までで、v2 の文書・承認・Critic を通していない（付記 (6) の表）。
//! - 付記 (5): v2 の承認の後も controller は新しい root を起こさず（`launch_root` 0 件）、問い・CoS 入力を重ねない。
//!   規則が足されて (5) の結論が変われば、この試験が落ちる（その変更で「v2 の root が B を実行する」正の形に書き直す）。
//!
//! `GOAL_LOOP_IMPL_E2E_RAW_DIR` があれば `e2e.jsonl` に 1 行を書く（`scripts/dev/goal-loop-impl/run-e2e.sh`）。

use super::*;
use task_core::decision::{
    CostOfReversal, DecisionKind, DecisionOption, DecisionOrigin, DecisionPathEntry,
    DecisionRaisedBy, DecisionRequest, DecisionStatus,
};
use task_core::strategy;

/// 戦略の id（系列）。
const SID: &str = "pivot-e2e";
/// v1 の selected の候補（v2 で反証される）。
const A: &str = "cut-min-edges";
/// v2 の selected の候補。
const B: &str = "continue-pilots";
/// v2 の A の反証の証拠の id。
const REFUTE: &str = "e-a-not-reached";
const BASELINE: &str = "crates/task-core/src/strategy/fixtures/baseline-v1.json";

/// 文書の版 1 件（文書の task・成果物の name・bytes・sha256）。
struct DocVersion {
    task: Task,
    name: String,
    bytes: Vec<u8>,
    sha256: String,
}

impl DocVersion {
    fn strategy_ref(&self) -> String {
        format!("artifact:{}/{}", self.task.id, self.name)
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap()
    }
}

/// 文書の `references`（`research_question` と `evidence[]` の下。`url` を除く）。
fn doc_references(doc: &Value) -> Vec<strategy::Reference> {
    let mut lists = vec![doc["research_question"]["references"].clone()];
    lists.extend(
        doc["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["references"].clone()),
    );
    lists
        .iter()
        .flat_map(|l| l.as_array().cloned().unwrap_or_default())
        .map(|r| serde_json::from_value::<strategy::Reference>(r).unwrap())
        .filter(|r| !matches!(r, strategy::Reference::Url { .. }))
        .collect()
}

impl Pilot {
    /// 戦略の文書の task（案件の task。`parent` は v1 が無し、v2 が root）。作業場所は一時 dir の下の task ごとの dir。
    fn strategy_doc_task(&self, title: &str, parent: Option<TaskId>) -> Task {
        let mut t = new_task(self.env.dir.path(), Check::Reviewer, 0);
        t.workspace = WorkspaceSpec::Local {
            path: self.env.dir.path().join(format!("doc-{}", t.id)),
            mode: None,
        };
        std::fs::create_dir_all(self.env.dir.path().join(format!("doc-{}", t.id))).unwrap();
        t.project_id = Some(self.p.id);
        t.parent_id = parent;
        t.title = title.into();
        t.objective =
            format!("{title}を成果物 strategy/{SID}/v<n>.json（celeris.strategy/1）に書く");
        t.acceptance[0].text = "成果物が celeris.strategy/1 の版で、候補が 2 件以上".into();
        t
    }

    /// baseline の文書を案件の前提（案件・依頼の sha256・承認済み Roadmap の版）に合わせた v1。候補は A（selected）と B の 2 件、
    /// 証拠は store で引ける参照（文書の task）1 件にする（baseline の chat・外部の参照は gate の照合で引けないので外す）。
    fn strategy_v1(&self, doc_task: &Task, run_id: &str) -> Value {
        let mut doc: Value = serde_json::from_slice(&read(&repo_root().join(BASELINE))).unwrap();
        let request = self.store.project_get(self.p.id).unwrap().unwrap().request;
        let roadmap = self
            .store
            .roadmap_approved(&self.id())
            .unwrap()
            .map(|v| v.version);
        doc["project_id"] = json!(self.id());
        doc["strategy_id"] = json!(SID);
        doc["version"] = json!(1);
        doc["idempotency_key"] = json!(strategy::idempotency_key(SID, 1));
        doc["actor"]["id"] = json!(run_id);
        doc["source_revision"] =
            json!({"request_sha256": pp::sha256_hex(&request), "roadmap_version": roadmap});
        doc["research_question"]["references"] =
            json!([{"kind": "task", "task_id": doc_task.id.to_string()}]);
        doc["evidence"] = json!([{
            "id": "e-v1-baseline", "stance": "support", "hypothesis": "h-cycle-edges",
            "statement": "開始時の計測では少数の辺が循環の大半を作っていた",
            "observed_at": "2026-11-21T14:00:00Z",
            "source": {"kind": "celeris_task_run", "label": "開始時の計測"},
            "references": [{"kind": "task", "task_id": doc_task.id.to_string()}]
        }]);
        doc["hypotheses"][0]["evidence"] = json!(["e-v1-baseline"]);
        doc["hypotheses"][1]["confidence"] = json!("estimated");
        doc["hypotheses"][1]["evidence"] = json!([]);
        for c in doc["candidates"].as_array_mut().unwrap() {
            c["selected"] = json!(c["id"] == A);
            c["state"] = json!("open");
        }
        doc
    }

    /// v1 から作る v2: A を root の判定を参照する反証で却下し、B を selected にする（v1 の証拠は消さない）。
    fn strategy_v2(
        &self,
        v1: &DocVersion,
        run_id: &str,
        root: &Task,
        verdict: (&str, &str),
    ) -> Value {
        let (verdict_name, verdict_sha256) = verdict;
        let mut doc = v1.json();
        doc["version"] = json!(2);
        doc["idempotency_key"] = json!(strategy::idempotency_key(SID, 2));
        doc["actor"]["id"] = json!(run_id);
        doc["timestamp"] = json!("2026-11-22T00:00:00Z");
        doc["supersedes"] =
            json!({"task_id": v1.task.id.to_string(), "name": v1.name, "sha256": v1.sha256});
        doc["change_reason"] = json!(format!(
            "v1 の root {} の独立 grader の判定が not_reached だった。A（{A}）の仮説を反証 {REFUTE} で却下し、B（{B}）を選ぶ",
            root.id
        ));
        doc["evidence"].as_array_mut().unwrap().push(json!({
            "id": REFUTE, "stance": "refute", "hypothesis": "h-cycle-edges",
            "statement": format!("A を実行した root {} の独立 grader の判定は not_reached だった", root.id),
            "observed_at": "2026-11-21T20:00:00Z",
            "source": {"kind": "celeris_task_run", "label": "v1 の root の final review の goal_grader"},
            "references": [
                {"kind": "artifact", "task_id": root.id.to_string(), "name": verdict_name, "sha256": verdict_sha256},
                {"kind": "task", "task_id": root.id.to_string()}
            ]
        }));
        doc["hypotheses"][0]["confidence"] = json!("contradicted");
        doc["hypotheses"][0]["evidence"] = json!(["e-v1-baseline", REFUTE]);
        for c in doc["candidates"].as_array_mut().unwrap() {
            if c["id"] == A {
                c["selected"] = json!(false);
                c["state"] = json!("rejected");
                c["rejected_by"] = json!([REFUTE]);
            } else {
                c["selected"] = json!(true);
            }
        }
        doc
    }

    /// 文書の task の run `run_id` が成果物を書く（file と `ArtifactProduced`）。CoS の gate と同じ照合
    /// （`strategy::validate_document`、`Intent::Record`、参照は store で引けたもの）に違反が無いことを確かめる。
    fn produce_strategy(
        &self,
        task: &Task,
        version: u32,
        doc: &Value,
        run_id: &str,
        prev: Option<&DocVersion>,
    ) -> DocVersion {
        let name = task_core::strategy_ref::artifact_name(SID, version);
        let path = format!("artifacts/{name}");
        let bytes = serde_json::to_vec_pretty(doc).unwrap();
        let sha256 = sha256_hex(&bytes);
        let ws =
            task_ops::workspace::local_dir(&self.store, &self.workspace_roots(), task).unwrap();
        std::fs::create_dir_all(ws.join(&path).parent().unwrap()).unwrap();
        std::fs::write(ws.join(&path), &bytes).unwrap();
        self.store
            .append_event(
                task.id,
                &Event::ArtifactProduced {
                    run_id: run_id.into(),
                    artifact: task_core::ArtifactRef {
                        name: name.clone(),
                        path,
                        sha256: sha256.clone(),
                        kind: "file".into(),
                        declared: true,
                    },
                },
            )
            .unwrap();
        let request = self.store.project_get(self.p.id).unwrap().unwrap().request;
        let ctx = strategy::CheckContext {
            intent: strategy::Intent::Record,
            project_id: self.id(),
            request_sha256: pp::sha256_hex(&request),
            roadmap_version: self
                .store
                .roadmap_approved(&self.id())
                .unwrap()
                .map(|v| v.version),
            artifact: strategy::ArtifactFacts {
                name: name.clone(),
                sha256: sha256.clone(),
                run_id: run_id.into(),
            },
            key_sha256s: vec![sha256.clone()],
            chain: prev
                .map(|v| strategy::PreviousVersion {
                    pointer: strategy::ArtifactPointer {
                        task_id: v.task.id.to_string(),
                        name: v.name.clone(),
                        sha256: v.sha256.clone(),
                    },
                    bytes: Some(v.bytes.clone()),
                    task_project_id: Some(self.id()),
                })
                .into_iter()
                .collect(),
            approval: None,
            latest_approved_version: prev.map(|_| version - 1),
            references: doc_references(doc)
                .into_iter()
                .map(|r| {
                    (
                        r,
                        strategy::RefStatus::Found {
                            project_id: Some(self.id()),
                        },
                    )
                })
                .collect(),
        };
        let violations = strategy::validate_document(&bytes, &ctx);
        assert!(
            violations.is_empty(),
            "the v{version} document passes the gate: {violations:?}"
        );
        DocVersion {
            task: task.clone(),
            name,
            bytes,
            sha256,
        }
    }

    /// 文書の task の run が決定 `strategy-approve-v<n>` を出し（問いは文書の sha256）、人が approve で答える。決定の id を返す。
    fn approve_strategy(&mut self, doc: &DocVersion, version: u32, run_id: &str) -> String {
        let id = ulid::Ulid::new().to_string();
        let opt = |key: &str| DecisionOption {
            key: key.into(),
            label: key.into(),
            consequence: None,
        };
        self.store
            .append_event(
                doc.task.id,
                &Event::DecisionRequested {
                    decision: Box::new(DecisionRequest {
                        id: id.clone(),
                        key: strategy::approval_decision_key(version),
                        kind: DecisionKind::Choice,
                        question: strategy::approval_question(SID, version, &doc.sha256),
                        options: vec![opt(strategy::APPROVE_OPTION), opt(strategy::REJECT_OPTION)],
                        recommended: strategy::APPROVE_OPTION.into(),
                        cost_of_reversal: CostOfReversal::High,
                        cost_note: None,
                        needed_before: vec!["self".into()],
                        path: vec![DecisionPathEntry {
                            task_id: doc.task.id,
                            title: doc.task.title.clone(),
                            stage: None,
                            unit: None,
                        }],
                        raised_by: DecisionRaisedBy {
                            task_id: doc.task.id,
                            run_id: Some(run_id.into()),
                            origin: DecisionOrigin::Planner,
                        },
                        status: DecisionStatus::Open,
                        answer: None,
                        withdrawn_reason: None,
                    }),
                },
            )
            .unwrap();
        self.env.advance(60);
        task_ops::decision::answer(
            &self.store,
            &id,
            Some(strategy::APPROVE_OPTION),
            None,
            "human:pilot",
            self.env.now(),
        )
        .unwrap();
        self.external(&format!("strategy-approve-v{version}"));
        id
    }

    /// 文書の task の本物の final review。reviewer run は stub reviewer で、暗黙の条件 `strategy_critic`（対象は
    /// `critic_subjects` が events から導く文書）に全観点の合格を書く。Critic の合格の理由と done を確かめ、Critic の
    /// verdict の reason を返す。
    async fn critic_review(&mut self, doc: &DocVersion, run: &str) -> String {
        let ws = task_ops::workspace::local_dir(&self.store, &self.workspace_roots(), &doc.task)
            .unwrap();
        std::fs::create_dir_all(ws.join("artifacts")).unwrap();
        self.set_status(doc.task.id, Status::Reviewing, "worker_done");
        let task = self.store.get(doc.task.id).unwrap().unwrap();
        let subjects =
            task_core::strategy_critic::critic_subjects(&self.store.events_for(task.id).unwrap());
        assert_eq!(subjects.len(), 1, "the Critic reviews the document");
        assert_eq!(subjects[0].name, doc.name);
        let ok = |what: &str| json!({"ok": true, "reason": format!("stub Critic: {what}")});
        let candidates: Vec<Value> = doc.json()["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| json!({"id": c["id"], "falsification": ok("反証の条件がある"), "experiment": ok("識別実験がある")}))
            .collect();
        let critic = json!({"subjects": [{
            "name": doc.name, "sha256": doc.sha256, "candidates": candidates,
            "comparison": ok("候補を比べた"), "revisit": ok("却下した候補を選び直していない")
        }]});
        let adapter = Arc::new(StubReviewer {
            env: Vec::new(),
            graded: None,
            seen_run_id: Arc::new(Mutex::new(None)),
            critic: Some(critic),
        });
        let mut reviewer = crate::review::tests::reviewer_run(adapter);
        reviewer.run_id = format!("{run}-reviewer");
        let outcome = review_task(
            &task,
            &LocalWorkspace::new(&ws),
            &ws,
            &ws.join("artifacts"),
            &[],
            Duration::from_secs(120),
            ReviewExtras {
                reviewer: Some(reviewer),
                critic_subjects: subjects,
                ..ReviewExtras::default()
            },
        )
        .await;
        let critic_reason = outcome
            .verdicts
            .iter()
            .find(|v| v.reason.contains("strategy_critic"))
            .map(|v| {
                assert!(v.pass, "the Critic passes: {}", v.reason);
                v.reason.clone()
            })
            .expect("the final review has the strategy_critic verdict");
        self.d
            .as_mut()
            .unwrap()
            .on_review_finished(task.id, run.into(), outcome)
            .unwrap();
        assert_eq!(
            self.store.get(task.id).unwrap().unwrap().status,
            Status::Done,
            "the Critic and the reviewer pass the document task"
        );
        self.external(&format!("{run}-done"));
        critic_reason
    }

    /// 台本の CoS 操作: `cos_operations` の `task.create`（`parent` = root）で文書の task を作る（API の `task.create` と同じく
    /// task と監査の行を同じ tx で書く）。
    fn cos_create_child(&self, root: &Task, task: &Task) -> String {
        use task_core::chat::{AuditContext, ChatActor};
        let op = ulid::Ulid::new().to_string();
        let ctx = AuditContext {
            actor: ChatActor::Cos,
            thread_id: "thread".into(),
            run_id: "cos-run-v2".into(),
            operation_id: op.clone(),
            reason: "pc/grader-not-reached/replan: 戦略の次の版".into(),
            policy_version: "v1".into(),
        };
        let payload = json!({
            "method": "POST", "path": "/api/v1/tasks",
            "body": {"title": task.title, "objective": task.objective, "project_id": self.id(),
                     "parent": root.id.to_string()}
        });
        self.store
            .cos_operation_apply_at(
                &ctx,
                &op,
                "hash-v2",
                "task",
                &task.id.to_string(),
                None,
                "task.create",
                &payload,
                self.env.now(),
                |tx, _| {
                    SqliteStore::create_task_tx(tx, task, None, "cos", vec![])?;
                    Ok(json!({"task_id": task.id.to_string()}))
                },
            )
            .unwrap();
        op
    }

    /// controller が起票した root（文書の task を除く、案件の親の無い task）。
    fn controller_roots(&self, except: TaskId) -> Vec<Task> {
        self.roots()
            .into_iter()
            .filter(|t| t.id != except)
            .collect()
    }

    /// 判断の行の `launch_root` の行動（古い順）。
    fn launch_actions(&self) -> Vec<Value> {
        self.rule_rows()
            .iter()
            .filter_map(|(_, v)| action_of(v, "launch_root").cloned())
            .collect()
    }

    /// 決定器に渡るのと同じ組み立て（`project_snapshot::build` と `attach_strategy`）の snapshot の `strategy`。
    fn snapshot_strategy(&self) -> Value {
        use task_core::project_proposal::{SnapshotController, SnapshotLimits};
        let mut s = task_ops::project_snapshot::build(
            &self.store,
            self.p.id,
            task_ops::project_snapshot::SnapshotContext {
                controller: SnapshotController {
                    mode: "enabled".into(),
                    phase: "active".into(),
                    revision: 0,
                    human_epoch: 0,
                    retry_count: 0,
                    progress_epoch: 0,
                },
                decisions: Vec::new(),
                wakes: Vec::new(),
                limits: SnapshotLimits::default(),
                now: self.env.now(),
            },
        )
        .unwrap();
        task_ops::project_snapshot::attach_strategy(&self.store, &self.workspace_roots(), &mut s)
            .unwrap();
        serde_json::to_value(&s.strategy).unwrap()
    }

    fn cos_input_texts(&self) -> Vec<String> {
        let conn = rusqlite::Connection::open(self.env.db()).unwrap();
        let mut st = conn
            .prepare(
                "SELECT text FROM chat_messages WHERE client_message_id LIKE 'pc-input:%' ORDER BY client_message_id",
            )
            .unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
}

/// 付記 (5)(6): v1 の root の不到達 → 反証つきの v2 → Critic → 人の承認。既存の規則では v2 の次の root は起きない（負の形）。
#[tokio::test]
async fn goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate() {
    let test =
        "goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate";
    let input = exp_b_group("unmet-a9-c08");
    let outcome = input.outcomes[0].0.clone();
    let Some(mut p) = Pilot::e2e(test, &input) else {
        return;
    };

    // 1. 承認済みの戦略 v1（selected A）。文書の task は案件の task（C11 の setup と同じく controller の root より先）。
    let doc1 = p.strategy_doc_task("戦略 v1 の文書", None);
    p.store.create_task(&doc1, vec![]).unwrap();
    let run1 = "doc-v1-run";
    let v1_doc = p.strategy_v1(&doc1, run1);
    let v1 = p.produce_strategy(&doc1, 1, &v1_doc, run1, None);
    let approve_v1 = p.approve_strategy(&v1, 1, run1);
    let critic_v1 = p.critic_review(&v1, "doc-v1-review").await;
    let a_title = v1_doc["candidates"][0]["title"]
        .as_str()
        .unwrap()
        .to_owned();
    let a_stop: Vec<String> =
        serde_json::from_value(v1_doc["candidates"][0]["stop_when"].clone()).unwrap();
    assert_eq!(v1_doc["candidates"][0]["id"], A);
    assert!(!a_stop.is_empty(), "A has stop_when");

    let strategy_v1_snapshot = p.snapshot_strategy();
    assert_eq!(
        strategy_v1_snapshot["strategy_ref"],
        json!(v1.strategy_ref()),
        "{strategy_v1_snapshot}"
    );
    assert_eq!(strategy_v1_snapshot["selected"]["id"], A);

    // 2. controller が Outcome の root を起票する。objective・refs・起票の記録に v1 と A。
    p.run_until(p.secs() + HOUR);
    let roots = p.controller_roots(doc1.id);
    assert_eq!(roots.len(), 1, "{:?}", p.rules());
    let root = roots[0].clone();
    let paragraph = format!(
        "承認済みの戦略 {SID} v1（{}、sha256 {}）。selected の候補 {A}「{a_title}」を実行する。反証の条件に当たったら、選ばれていない手に移らず、計測の証拠を書いて終える。",
        v1.strategy_ref(),
        &v1.sha256[..16]
    );
    assert!(
        root.objective.contains(&paragraph),
        "objective: {}",
        root.objective
    );
    let stop_block = std::iter::once("反証の条件（stop_when）:".to_owned())
        .chain(a_stop.iter().map(|s| format!("- {s}")))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        root.objective.contains(&stop_block),
        "objective: {}",
        root.objective
    );
    let launches = p.launch_actions();
    assert_eq!(launches.len(), 1, "{:?}", p.rules());
    assert_eq!(launches[0]["root"]["refs"], json!([v1.strategy_ref()]));
    let meta = task_ops::project_snapshot::root_strategy_ref(&p.store, &root)
        .unwrap()
        .expect("the controller root records the strategy");
    assert_eq!(
        (
            meta.task_id.as_str(),
            meta.name.as_str(),
            meta.sha256.as_str(),
            meta.candidate.as_deref()
        ),
        (
            doc1.id.to_string().as_str(),
            v1.name.as_str(),
            v1.sha256.as_str(),
            Some(A)
        )
    );

    // 3. 本物の final review: reviewer は合格、grader は not_reached。
    let reviewer = p.final_review(&root, &input, "pivot-review-1").await;
    p.assert_bound(&root, &outcome, &reviewer);
    let result = p.grader_result(&root, &outcome).expect("result.json");
    assert_eq!(result["result"], "not_reached", "{result}");

    // 4. 既存の規則 pc/grader-not-reached/replan: CoS 入力 1 件、context_refs に v1 の参照と判定の参照。
    p.run_until(p.secs() + 6 * HOUR);
    let rows = p.rule_rows();
    let replans: Vec<&Value> = rows
        .iter()
        .filter(|(r, _)| r == "pc/grader-not-reached/replan")
        .map(|(_, v)| v)
        .collect();
    assert_eq!(replans.len(), 1, "{:?}", p.rules());
    let mut acts = Vec::new();
    actions_of(replans[0], &mut acts);
    let replan = acts.iter().find(|a| a["kind"] == "replan").unwrap().clone();
    assert_eq!(replan["reason_code"], "grader_not_reached");
    let verdict_name = format!("{}/{outcome}/verdict.json", pp::GOAL_GRADER_DIR);
    let verdict_ref = format!("artifact:{}/{verdict_name}", root.id);
    let context_refs: Vec<String> = serde_json::from_value(replan["context_refs"].clone()).unwrap();
    assert!(
        context_refs.contains(&v1.strategy_ref()),
        "{context_refs:?}"
    );
    assert!(context_refs.contains(&verdict_ref), "{context_refs:?}");
    let cos_inputs = p.cos_input_texts();
    assert_eq!(cos_inputs.len(), 1, "{:?}", p.cos_inputs());
    assert!(
        cos_inputs[0].contains(&v1.strategy_ref()),
        "the CoS input names v1: {}",
        cos_inputs[0]
    );
    // 5. 台本の CoS: v2 の文書 task を root の子として起票。v2 は A を判定の参照で反証し、B を選ぶ。人の承認 → Critic の合格。
    let doc2 = p.strategy_doc_task("戦略 v2 の文書", Some(root.id));
    let cos_op = p.cos_create_child(&root, &doc2);
    let doc2 = p.store.get(doc2.id).unwrap().unwrap();
    assert_eq!(doc2.parent_id, Some(root.id));
    let verdict_bytes = {
        let ws = task_ops::workspace::local_dir(&p.store, &p.workspace_roots(), &root).unwrap();
        read(&ws.join("artifacts").join(&verdict_name))
    };
    let verdict_sha = sha256_hex(&verdict_bytes);
    let run2 = "doc-v2-run";
    let v2_doc = p.strategy_v2(&v1, run2, &root, (&verdict_name, &verdict_sha));
    let v2 = p.produce_strategy(&doc2, 2, &v2_doc, run2, Some(&v1));
    let approve_v2 = p.approve_strategy(&v2, 2, run2);
    let critic_v2 = p.critic_review(&v2, "doc-v2-review").await;

    // 6・7. 48 時間（再起動 2 回）: snapshot の strategy は v2（B）。controller は同じ待ちに留まり、新しい root は 0 件。
    let decisions_before = p.decisions().len();
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-2");
    p.run_until(p.secs() + 6 * HOUR);
    p.restart("pilot-3");
    p.run_until(p.secs() + 36 * HOUR);
    let strategy_now = p.snapshot_strategy();
    assert_eq!(
        strategy_now["strategy_ref"],
        json!(v2.strategy_ref()),
        "{strategy_now}"
    );
    assert_eq!(strategy_now["version"], 2);
    assert_eq!(strategy_now["selected"]["id"], B);
    // v2 の承認の後の判断: v2 の反証の証拠（root の subtree の新しい版の `refute`）で、done の root に親の途中評価の
    // trigger `refute:…` が due になり、規則 6b が `pc/checkpoint/evaluate` を出す（付記 (5)(C) の trigger が (A) の root にも
    // 掛かる）。それ以外は同じ判定の待ちだけで、`launch_root` は出ない。
    let after_rows: Vec<(String, Value)> =
        p.rule_rows().into_iter().skip(decisions_before).collect();
    let after: Vec<String> = after_rows.iter().map(|(r, _)| r.clone()).collect();
    assert!(
        !after.is_empty(),
        "the controller decided after the v2 approval"
    );
    assert!(
        after
            .iter()
            .all(|r| r == "pc/checkpoint/evaluate" || r == "pc/grader-not-reached/replan/waiting"),
        "付記 (5): no launch after the v2 approval: {after:?}"
    );
    let evaluate_triggers: Vec<Value> = after_rows
        .iter()
        .filter(|(r, _)| r == "pc/checkpoint/evaluate")
        .map(|(_, v)| {
            let s = serde_json::to_string(v).unwrap();
            assert!(
                s.contains(&root.id.to_string()) && s.contains("refute:") && s.contains(REFUTE),
                "the evaluate names the root and the v2 refute trigger: {s}"
            );
            json!(s.contains(&format!(":v2:{REFUTE}")))
        })
        .collect();
    assert_eq!(
        p.controller_roots(doc1.id).len(),
        1,
        "付記 (5): no root after the v2 approval: {:?}",
        p.rules()
    );
    assert_eq!(p.launch_actions().len(), 1, "{:?}", p.rules());
    assert_eq!(
        p.rules()
            .iter()
            .filter(|r| *r == "pc/grader-not-reached/replan")
            .count(),
        1,
        "{:?}",
        p.rules()
    );
    assert_eq!(p.cos_inputs().len(), 1, "{:?}", p.cos_inputs());
    assert!(p.escalate_keys().is_empty(), "{:?}", p.escalate_keys());
    assert_outcome_held(&p);

    // 反証と v2 の承認の記録（DB と成果物）。
    let v2_json = v2.json();
    let cand = |id: &str| {
        v2_json["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap()
            .clone()
    };
    let (a2, b2) = (cand(A), cand(B));
    assert_eq!(
        (a2["state"].clone(), a2["selected"].clone()),
        (json!("rejected"), json!(false))
    );
    assert_eq!(a2["rejected_by"], json!([REFUTE]));
    assert_eq!(b2["selected"], json!(true));
    let refute = v2_json["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == REFUTE)
        .unwrap()
        .clone();
    assert_eq!(refute["stance"], "refute");
    assert!(
        refute["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["kind"] == "artifact"
                && r["task_id"] == json!(root.id.to_string())
                && r["name"] == json!(verdict_name)
                && r["sha256"] == json!(verdict_sha)),
        "the refute cites the grader verdict: {refute}"
    );
    let ws2 = task_ops::workspace::local_dir(&p.store, &p.workspace_roots(), &doc2).unwrap();
    assert_eq!(
        read(&ws2.join("artifacts").join(&v2.name)),
        v2.bytes,
        "the v2 file is kept"
    );
    let decisions = p.store.decisions_list(None).unwrap();
    let approved = |id: &str, task: TaskId| {
        let d = decisions.iter().find(|d| d.id == id).expect("decision row");
        assert_eq!(d.task_id, task);
        assert_eq!(d.status, DecisionStatus::Answered);
        let record = task_core::decision::DecisionRecord::from_row(d);
        let (subject, by) = strategy::human_approval(&record).expect("human approval");
        (
            d.key.clone(),
            subject.version,
            by.to_owned(),
            d.answered_at.clone(),
        )
    };
    let a1 = approved(&approve_v1, doc1.id);
    let a2v = approved(&approve_v2, doc2.id);
    assert_eq!(
        (a2v.0.as_str(), a2v.1, a2v.2.as_str()),
        ("strategy-approve-v2", 2, "human:pilot")
    );
    let cos_rows = p.count(&format!(
        "SELECT COUNT(*) FROM cos_operations WHERE action = 'task.create' AND target_id = '{}'",
        doc2.id
    ));
    assert_eq!(cos_rows, 1, "the CoS task.create is audited");
    assert_eq!(p.store.get(doc2.id).unwrap().unwrap().status, Status::Done);
    p.assert_no_duplicates("after the v2 approval and two restarts");

    p.record(
        test,
        json!({
            "unit": "pivot-e2e",
            "input": "exp-b unmet-a9-c08",
            "strategy_v1": {"ref": v1.strategy_ref(), "sha256": v1.sha256, "selected": A,
                            "approval": {"decision": approve_v1, "key": a1.0, "by": a1.2, "answered_at": a1.3},
                            "critic": critic_v1},
            "root": {"id": root.id.to_string(), "objective_paragraph": paragraph,
                     "refs": launches[0]["root"]["refs"].clone(), "launch_meta_candidate": meta.candidate},
            "grader": result,
            "replan_context_refs": context_refs,
            "strategy_v2": {"ref": v2.strategy_ref(), "sha256": v2.sha256, "selected": B,
                            "rejected": {"id": A, "rejected_by": a2["rejected_by"].clone(), "evidence": refute},
                            "cos_operation": cos_op, "parent": root.id.to_string(),
                            "approval": {"decision": approve_v2, "key": a2v.0, "by": a2v.2, "answered_at": a2v.3},
                            "critic": critic_v2},
            "snapshot_strategy_after_v2": strategy_now,
            "rules_after_v2_approval": after,
            "evaluate_refute_v2_trigger": evaluate_triggers,
            "controller_roots": p.controller_roots(doc1.id).len(),
            "launch_root_actions": p.launch_actions().len(),
            "addendum_5_negative": true,
        }),
    );
}
