//! ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08（unit strategy-root）(5)(6) の pivot の経路の E2E（unit pivot-e2e、
//! 接頭辞 `goal_loop_strategy_root_pivot_`）。付記 2026-12-09（unit pivot-rule）の規則 9a の cp の枝の次の版の起票に合わせ、
//! unit pivot-rule/e2e-grader が 6〜9 を正の形に直した（下の「直した理由」）。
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
//! 6. controller の判断の入力の snapshot の `strategy` は v2（selected B）になる。v2 の反証の証拠（root の subtree の新しい版の
//!    `refute`）で done の root に親の途中評価の trigger `refute:<id>:v2:<証拠>` が due になり、規則 6b が
//!    `pc/checkpoint/evaluate` を出す。評価の記録が出るまで次の root は起きない（判断は evaluate か `…/strategy-next/evaluating`）。
//! 7. 評価の side run を本物の起動口で 1 回通す（[`Pilot::run_evaluation`]: controller の tick の段の
//!    `review::parent_evaluation::launch` → `start_side_review`、stub reviewer が `review.json` の `parent_evaluation` に
//!    A の反証（root と v2 の文書の参照）・`off_track`・`pivot` を書き、`drain_completions` → `settle` → `check_evaluation` が
//!    違反 0 の `checked` の最終の記録を root に書く）。
//! 8. cron の wake で規則 1d が評価を `pc/checkpoint/act`（replan、reason_code `checkpoint_pivot`、参照に最終の記録）に写し、
//!    その後の tick で規則 9a の cp の枝が `pc/grader-not-reached/strategy-next` で試行 2 の root を起票する: key
//!    `outcome:<o>:2`、`refs` は v2 の参照、objective に v2 の段落（selected B・B の `stop_when`）と retry の理由（試行 1 の root・
//!    v1・A・grader の not_reached・v2・B）、起票の記録に v2 と B。act の CoS 入力は、台本の CoS が 1 件目の入力を chat で読まない
//!    （CoS の run は 0）ので、案件ごとの開いた入力の上限で Busy の延期（効果 `pending`）のまま（付記 2026-12-09 (5) のとおり
//!    v3 を待たずに起票は進む）。
//! 9. 再起動 2 回（48 時間、cron の wake は 6 時間ごと）: 判断は `pc/root-in-flight` だけで、root は 2 本、`launch_root` は 2 件、
//!    replan（grader 1・act 1）・評価 1・CoS 入力 1・act の効果 `pending` は変わらない。
//!
//! 直した理由（付記 2026-12-09（unit pivot-rule）(4)(5)(8)）: 前の形の 7 は、付記 2026-12-08 の (5) の結論「既存の規則では
//! 承認済みの v2 の次の root は起きない」を負の形で確かめていた（48 時間で新しい root 0 件・`launch_root` 1 件）。付記 2026-12-09 が
//! 規則 9a の cp の枝に「承認済みの次の版（同じ strategy_id・版が大きい・selected が別の候補）があれば試行の上限の内で次の試行を
//! 起票する」を足し、(8) がその結論を置き換えたので、負の assert は規則 (i) と矛盾する。また前の形は評価の side run を通さず
//! （Pilot の dispatcher は並列度 0 で `start_side_review` が run を起こさない）、評価の後に root が起きないことを確かめていなかった。
//! 今の形は評価の side run と act を越えて、v2 の root が B を実行することを確かめる。合わせて `approve_strategy` の仮想時刻の
//! 前進を 60 秒から 5 分（`STEP_SECS`）にした: 60 秒では `run_until` の cron の wake（開始から 6 時間の倍数の時刻）が二度と
//! 入らず、評価の記録（`ArtifactProduced` は wake を作らない）の後の判断が起きなかった。
//!
//! 守る不変条件（既存の試験では検出できない理由）:
//! - 承認済みの戦略を持つ案件の controller の root は、objective・`refs`・起票の記録に同じ版（v1）と selected の候補 A を持つ。
//!   grader の不到達で CoS に渡す replan の `context_refs` もその版を指す。既存の
//!   `goal_loop_impl_e2e_b_unmet_strategy_root_replans_via_tick` は `cos_operations` の行で strategy root を作る（承認済みの
//!   戦略の無い案件）ので、objective・`refs` を見ない。`goal_loop_strategy_root_` の単体の試験（TS の `launch_root`・Rust の
//!   snapshot・root-link）は tick・final review・grader を通さない。
//! - 反証（v2 の A の `rejected_by` と判定の参照）、v2 の承認（人の approve）、Critic の合格が DB と成果物に残り、controller の
//!   snapshot の `strategy` が v2（B）に変わる。既存の試験は replan までで、v2 の文書・承認・Critic を通していない（付記 (6) の表）。
//! - 付記 2026-12-09 (4)(5): review に合格し grader が未達の root（規則 9a の cp の枝）の後、承認済みの次の版が出ると、評価の
//!   side run（`pc/checkpoint/evaluate`）と act（`pc/checkpoint/act`）を越えてから、試行 2 の root が v2 の selected の候補 B を
//!   実行する（評価の実行中は起票しない、act の CoS 入力を待たない）。control-ts の decide の試験は snapshot を手で組むので、
//!   Rust の snapshot の導出の欄（`SnapshotCheckpoint` の起票時の版と候補）・評価の起動口と決着（`start_side_review`・`settle`）・
//!   判断の効果（`launch_root_claim`・`LaunchRootMeta`）を通らない。前の形のこの試験は評価の side run を通さず、負の形だった。
//! - 付記 2026-12-09 (7): 再起動 2 回の後も試行 2 の root は 1 本（key `outcome:<o>:2`）で、新しい root の起票時の版が snapshot の
//!   版と同じなので 3 本目は起きない。replan・評価・CoS 入力も重ならない。既存の再起動の試験は戦略の版を持つ root の続きを
//!   起票しない。
//!
//! `GOAL_LOOP_IMPL_E2E_RAW_DIR` があれば `e2e.jsonl` に 1 行を書く（`scripts/dev/goal-loop-impl/run-e2e.sh`）。

use super::*;
use task_core::decision::{
    CostOfReversal, DecisionKind, DecisionOption, DecisionOrigin, DecisionPathEntry,
    DecisionRaisedBy, DecisionRequest, DecisionStatus,
};
use task_core::parent_checkpoint as pc;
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
        // 5 分刻みを保つ（`run_until` の cron の wake は開始から 6 時間の倍数の時刻だけに入る）。
        self.env.advance(STEP_SECS);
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
            sections: Some(json!({ "critic": critic })),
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

    /// 判断の行のうち古い順で `skip` 件目より後の (id, rule, proposal)。
    fn decisions_after(&self, skip: usize) -> Vec<(String, String, Value)> {
        let mut decisions = self.decisions();
        decisions.reverse();
        decisions
            .into_iter()
            .zip(self.rules())
            .skip(skip)
            .map(|(d, rule)| {
                let proposal = serde_json::from_str(&d.proposal_json).unwrap_or(Value::Null);
                (d.id, rule, proposal)
            })
            .collect()
    }

    /// 実行中の `pc/checkpoint/evaluate` の判断 `decision_id` の評価の side run を、本物の起動口で 1 回通す（LLM 0）。
    /// Pilot の dispatcher は run を起こさない（並列度 0・`false` の adapter）ので、この間だけ並列度 1 と、`review.json` に
    /// `evaluation` を `parent_evaluation` として書く [`StubReviewer`] の route を入れる。controller の tick の段
    /// （`review::parent_evaluation::launch` → `start_side_review`）が run と試行の記録を起こし、`drain_completions`
    /// （`on_side_review_finished` → `parent_evaluation::settle` → `check_evaluation`）が最終の記録を書く。終わったら並列度 0 と
    /// `false` の adapter に戻す。root の reviewer run が 1 本増え、試行の記録が 1 件あることを確かめ、最終の記録を返す。
    async fn run_evaluation(&mut self, root: &Task, decision_id: &str, evaluation: Value) -> Value {
        let reviewer_runs = |p: &Pilot| {
            p.store
                .events_for(root.id)
                .unwrap()
                .iter()
                .filter(|(_, e)| {
                    matches!(
                        e,
                        Event::WorkerStarted {
                            role: Some(RunRole::Reviewer),
                            ..
                        }
                    )
                })
                .count()
        };
        let before = reviewer_runs(self);
        let adapter = Arc::new(StubReviewer {
            env: Vec::new(),
            graded: None,
            seen_run_id: Arc::new(Mutex::new(None)),
            sections: Some(json!({ "parent_evaluation": evaluation })),
        });
        let d = self.d.as_mut().unwrap();
        install_test_routes(d, adapter, &[("p1", "test")], 1);
        d.coord.set_max_concurrency(1);
        self.tick_once();
        let d = self.d.as_mut().unwrap();
        assert!(
            d.supervisor.has_task_run(root.id),
            "the evaluation run started"
        );
        for _ in 0..500 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            d.drain_completions().unwrap();
            if !d.supervisor.has_task_run(root.id) {
                break;
            }
        }
        assert!(
            !d.supervisor.has_task_run(root.id),
            "the evaluation run finished"
        );
        d.coord.set_max_concurrency(0);
        install_test_routes(
            d,
            Arc::new(FakeAdapter::new(vec!["false".into()])),
            &[("p1", "test")],
            0,
        );
        assert_eq!(reviewer_runs(self), before + 1, "one evaluation run");
        let names: Vec<String> = self
            .store
            .events_for(root.id)
            .unwrap()
            .into_iter()
            .filter_map(|(_, e)| match e {
                Event::ArtifactProduced { artifact, .. } => Some(artifact.name),
                _ => None,
            })
            .collect();
        assert!(
            names.contains(&pc::attempt_artifact_name(decision_id, 1)),
            "{names:?}"
        );
        let name = pc::evaluation_artifact_name(decision_id);
        assert!(names.contains(&name), "the final record: {names:?}");
        let ws =
            task_ops::workspace::local_dir(&self.store, &self.workspace_roots(), root).unwrap();
        serde_json::from_slice(&read(&ws.join("artifacts").join(&name))).unwrap()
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

/// 付記 2026-12-08 (5)(6) と付記 2026-12-09 (4)(5)(7): v1 の root の不到達 → 反証つきの v2 → Critic → 人の承認 → 評価の side run →
/// act → v2 の selected の候補 B の試行 2 の root（正の形）。再起動 2 回の後も root は 2 本。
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

    // 6. v2 の承認と Critic の合格の後: snapshot の strategy は v2（B）。v2 の反証の証拠（root の subtree の新しい版の `refute`）で
    //    done の root に親の途中評価の trigger `refute:…:v2:<証拠>` が due になり、規則 6b が `pc/checkpoint/evaluate` を出す
    //    （付記 2026-12-09 (5)）。評価の記録が出るまで次の root は起きない。
    let decisions_before = p.decisions().len();
    p.run_until(p.secs() + HOUR);
    let strategy_now = p.snapshot_strategy();
    assert_eq!(
        strategy_now["strategy_ref"],
        json!(v2.strategy_ref()),
        "{strategy_now}"
    );
    assert_eq!(strategy_now["version"], 2);
    assert_eq!(strategy_now["selected"]["id"], B);
    let evaluate = p
        .decisions_after(decisions_before)
        .into_iter()
        .find(|(_, rule, _)| rule == "pc/checkpoint/evaluate")
        .expect("規則 6b evaluates the root on the v2 refute trigger");
    let (evaluate_id, _, evaluate_proposal) = evaluate.clone();
    let action = &evaluate_proposal["proposal"]["action"];
    assert_eq!(action["kind"], "evaluate", "{evaluate_proposal}");
    assert_eq!(action["root_id"], json!(root.id.to_string()));
    let refute_trigger = action["triggers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .find(|t| t.starts_with("refute:") && t.ends_with(&format!(":v2:{REFUTE}")))
        .unwrap_or_else(|| panic!("the v2 refute trigger: {action}"))
        .to_owned();
    assert_eq!(p.controller_roots(doc1.id).len(), 1, "{:?}", p.rules());
    for (_, rule, _) in p.decisions_after(decisions_before) {
        assert!(
            rule == "pc/checkpoint/evaluate"
                || rule == "pc/grader-not-reached/strategy-next/evaluating",
            "no launch while the evaluation runs: {rule}"
        );
    }

    // 7. 評価の side run を本物の起動口で通す（stub reviewer が A の反証を参照つきで書く）→ 規則 1d の `pc/checkpoint/act`。
    let refuted = json!({
        "hypothesis": "h-cycle-edges",
        "statement": format!("A（{A}）を実行した root の独立 grader の判定は not_reached で、v2 が反証 {REFUTE} で A を却下した"),
        "references": [
            {"kind": "task", "task_id": root.id.to_string()},
            {"kind": "artifact", "task_id": doc2.id.to_string(), "name": v2.name, "sha256": v2.sha256}
        ]
    });
    let evaluation = json!({
        "schema": pc::EVALUATION_SCHEMA,
        "verdict": "off_track", "next": "pivot",
        "axes": {"execution": "partial", "epistemic": "advanced", "goal": "not_met"},
        "measured": [], "learned": [], "refuted": [refuted], "uncertainty": [],
        "reason": "v1 の root は review に合格したが grader の判定は not_reached。A の仮説は反証され、v2 が B を選んだ",
    });
    let record = p.run_evaluation(&root, &evaluate_id, evaluation).await;
    // 事実（root の子 = v2 の文書 task 1 件、reviewer の合格の記録なし）は execution partial。評価は D4 の規則に違反しない。
    assert_eq!(record["status"], "checked", "{record}");
    assert_eq!(record["violations"], json!([]), "{record}");
    assert_eq!(
        (
            &record["effective"]["verdict"],
            &record["effective"]["next"]
        ),
        (&json!("off_track"), &json!("pivot")),
        "{record}"
    );
    assert_eq!(
        record["effective"]["axes"]["epistemic"], "advanced",
        "{record}"
    );

    // 8. act の後の tick: 規則 9a の cp の枝が承認済みの次の版 v2（selected B）で試行 2 の root を起票する（付記 2026-12-09 (4)）。
    let evaluated = p.decisions().len();
    p.run_until(p.secs() + 12 * HOUR);
    let after_eval = p.decisions_after(evaluated);
    let rule_of = |kind: &str| {
        after_eval
            .iter()
            .find(|(_, _, v)| action_of(v, kind).is_some())
            .map(|(_, r, v)| (r.clone(), action_of(v, kind).unwrap().clone()))
    };
    let after_eval_rules: Vec<String> = after_eval.iter().map(|(_, r, _)| r.clone()).collect();
    let (act_rule, act) = rule_of("replan")
        .unwrap_or_else(|| panic!("規則 1d maps the evaluation to a replan: {after_eval_rules:?}"));
    assert_eq!(act_rule, "pc/checkpoint/act");
    assert_eq!(act["reason_code"], pc::REASON_PIVOT, "{act}");
    let act_refs: Vec<String> = serde_json::from_value(act["context_refs"].clone()).unwrap();
    assert!(
        act_refs.contains(&format!(
            "artifact:{}/{}",
            root.id,
            pc::evaluation_artifact_name(&evaluate_id)
        )),
        "{act_refs:?}"
    );
    let (launch_rule, _) = rule_of("launch_root")
        .unwrap_or_else(|| panic!("the controller launches attempt 2: {after_eval_rules:?}"));
    assert_eq!(launch_rule, "pc/grader-not-reached/strategy-next");
    let pos = |r: &str| after_eval_rules.iter().position(|x| x == r).unwrap();
    assert!(
        pos("pc/checkpoint/act") < pos("pc/grader-not-reached/strategy-next"),
        "act before the launch: {after_eval_rules:?}"
    );
    let roots = p.controller_roots(doc1.id);
    assert_eq!(roots.len(), 2, "{:?}", p.rules());
    let root2 = roots[1].clone();
    let launches = p.launch_actions();
    assert_eq!(launches.len(), 2, "{:?}", p.rules());
    let launch2 = launches[1]["root"].clone();
    assert_eq!(launch2["key"], json!(format!("outcome:{outcome}:2")));
    assert_eq!(launch2["refs"], json!([v2.strategy_ref()]));
    let b = v2.json()["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == B)
        .unwrap()
        .clone();
    let b_stop: Vec<String> = serde_json::from_value(b["stop_when"].clone()).unwrap();
    let paragraph2 = format!(
        "承認済みの戦略 {SID} v2（{}、sha256 {}）。selected の候補 {B}「{}」を実行する。反証の条件に当たったら、選ばれていない手に移らず、計測の証拠を書いて終える。",
        v2.strategy_ref(),
        &v2.sha256[..16],
        b["title"].as_str().unwrap()
    );
    let why = format!(
        "直前の試行 root {}（戦略 {SID} v1 の候補 {A}）は review に合格したが grader の判定が not_reached だった",
        root.id
    );
    let stop_block2 = std::iter::once("反証の条件（stop_when）:".to_owned())
        .chain(b_stop.iter().map(|s| format!("- {s}")))
        .collect::<Vec<_>>()
        .join("\n");
    for part in [
        paragraph2.as_str(),
        stop_block2.as_str(),
        why.as_str(),
        &format!("承認済みの次の版 v2 の候補 {B} で続ける。"),
    ] {
        assert!(
            root2.objective.contains(part),
            "objective: {}",
            root2.objective
        );
    }
    assert!(
        !root2.objective.contains(&format!("selected の候補 {A}")),
        "the attempt 2 does not run A: {}",
        root2.objective
    );
    let meta2 = task_ops::project_snapshot::root_strategy_ref(&p.store, &root2)
        .unwrap()
        .expect("the attempt 2 records the strategy");
    assert_eq!(
        (
            meta2.task_id.as_str(),
            meta2.name.as_str(),
            meta2.sha256.as_str(),
            meta2.candidate.as_deref()
        ),
        (
            doc2.id.to_string().as_str(),
            v2.name.as_str(),
            v2.sha256.as_str(),
            Some(B)
        )
    );

    // 9. 再起動 2 回（48 時間）: root は 2 本、launch_root は 2 件、replan・CoS 入力・評価は増えない（付記 2026-12-09 (7)）。
    // act の replan の CoS 入力（key `…:checkpoint_pivot`）は、台本の CoS が 1 件目の入力（grader_not_reached）を chat で読まない
    // （CoS の run は 0）ので、案件ごとの開いた入力の上限で Busy の延期（効果 `pending`）のまま。適用されず、重ならない。
    let act_id = after_eval
        .iter()
        .find(|(_, r, _)| r == "pc/checkpoint/act")
        .map(|(id, _, _)| id.clone())
        .unwrap();
    let counts = |p: &Pilot| {
        let rules = p.rules();
        let n = |r: &str| rules.iter().filter(|x| *x == r).count();
        let act_effect = p
            .decisions()
            .into_iter()
            .find(|d| d.id == act_id)
            .map(|d| d.effect_state.as_str().to_owned());
        json!({
            "act_effect": act_effect,
            "roots": p.controller_roots(doc1.id).len(),
            "launch_root": p.launch_actions().len(),
            "grader_replan": n("pc/grader-not-reached/replan"),
            "checkpoint_act": n("pc/checkpoint/act"),
            "evaluate": n("pc/checkpoint/evaluate"),
            "cos_inputs": p.cos_inputs().len(),
        })
    };
    let launched = counts(&p);
    assert_eq!(
        launched,
        json!({"act_effect": "pending", "roots": 2, "launch_root": 2, "grader_replan": 1, "checkpoint_act": 1,
               "evaluate": 1, "cos_inputs": 1}),
        "{:?}",
        p.rules()
    );
    let restarted_from = p.decisions().len();
    p.restart("pilot-2");
    p.run_until(p.secs() + 12 * HOUR);
    p.restart("pilot-3");
    p.run_until(p.secs() + 36 * HOUR);
    assert_eq!(counts(&p), launched, "after two restarts: {:?}", p.rules());
    let after_restarts: Vec<String> = p
        .decisions_after(restarted_from)
        .into_iter()
        .map(|(_, r, _)| r)
        .collect();
    assert!(
        !after_restarts.is_empty() && after_restarts.iter().all(|r| r == "pc/root-in-flight"),
        "attempt 2 is watched, not relaunched: {after_restarts:?}"
    );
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
            "unit": "pivot-rule/e2e-grader",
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
            "evaluation": {"decision": evaluate_id, "trigger": refute_trigger, "record": record},
            "checkpoint_act": act,
            "rules_after_evaluation": after_eval_rules,
            "root_2": {"id": root2.id.to_string(), "key": launch2["key"].clone(), "refs": launch2["refs"].clone(),
                       "objective_paragraph": paragraph2, "launch_rule": launch_rule,
                       "launch_meta_candidate": meta2.candidate},
            "counts_after_launch": launched,
            "rules_after_restarts": after_restarts,
            "addendum_2026_12_09_positive": true,
        }),
    );
}
