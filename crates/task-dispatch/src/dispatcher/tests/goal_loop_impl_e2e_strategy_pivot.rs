//! ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08（unit strategy-root）(5)(6) の pivot の経路の E2E（unit pivot-e2e、
//! 接頭辞 `goal_loop_strategy_root_pivot_`）。付記 2026-12-09（unit pivot-rule）の規則 9a の cp の枝の次の版の起票に合わせ、
//! unit pivot-rule/e2e-grader が 6〜9 を正の形に直した（下の「直した理由」）。unit pivot-rule/e2e-review が規則 9b
//! （review 不合格の root）の経路の試験を足した（下の「規則 9b の経路」）。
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
//! 8. 評価の最終の記録の wake（`evaluation_recorded`、ADR 2026-12-10-evaluation-record-wake）の tick で規則 1d が評価を
//!    `pc/checkpoint/act`（replan、reason_code `checkpoint_pivot`、参照に最終の記録）に写し、act の判断の timer（0 秒、同 ADR D7）
//!    の次の tick で規則 9a の cp の枝が `pc/grader-not-reached/strategy-next` で試行 2 の root を起票する: key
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
//! 入らなかった。当時は評価の記録の `ArtifactProduced` が wake を作らず、cron の wake が無いと評価の後の判断が起きなかった。
//! 今は評価の最終の記録が wake `evaluation_recorded` を作り、act の判断が 0 秒の timer を持つ（ADR 2026-12-10-evaluation-record-wake）
//! ので、cron の wake なしでも進む（`goal_loop_eval_wake_review_failed_pivot_without_cron_launches_attempt_2`）。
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
//!
//! 規則 9b の経路（unit pivot-rule/e2e-review、接頭辞 `goal_loop_strategy_root_pivot_review_failed_`）: 依頼の Outcome に決定的
//! check（`checks`。Rust の `launch_root_spec` が root に `Check::Command` として足す）を付けた案件で、上の 1・2 の後に
//! 1. root の本物の review で決定的 check が落ち、repair を使い切って failed になる（snapshot の `failure_class` は
//!    `review_failed`、`classifyFailure` は `worker_bug`。`goal_loop_impl_e2e_b_root_failed_keeps_outcome_open` と同じ
//!    `Pilot::fail_by_review`）。
//! 2. 規則 9b は同じ版で直ちに再試行せず（`pc/review-failed/retry` が出ない）、`pc/review-failed/strategy-replan` で CoS 入力を
//!    1 件置き（key `strategy_next:<root>`、`context_refs` は root と v1 の参照）、その後は理由と再開の条件を note に持つ
//!    `pc/review-failed/strategy-replan/waiting`。待ちの時間（24 時間）を越える 48 時間と再起動 1 回でも起票 0。
//! 3. 台本の CoS が v2（A を failed の root の参照の `refute` で却下、B を selected）を root の子に起票し、人の承認と Critic の
//!    合格。規則 6b が v2 の反証の trigger で failed の root を評価し（`pc/checkpoint/evaluate`）、評価の実行中の 9b は
//!    `pc/review-failed/strategy-next/evaluating`。評価の side run を本物の起動口で通し、評価の最終の記録の wake で規則 1d の
//!    `pc/checkpoint/act`、その timer の次の tick で 9b が `pc/review-failed/strategy-next` で試行 2 の root（key `outcome:<o>:2`、
//!    refs v2、objective に B と retry の理由）を 1 件起票する。
//! 4. 試行 1 の root が failed で進捗（`progress_epoch`）が進まないので、効果つきの判断 5 件が規則 1b の上限
//!    （`max_no_progress_decisions` 既定 5）に達し、試行 2 の起票の後の判断で `pc/no-progress` が人に 1 回聞く（起票は済み、
//!    3 本目は起きない）。再起動 2 回の後も root は 2 本で、新しい判断は無い。
//!
//! この経路で守る不変条件（既存の試験では検出できない理由）:
//! - 付記 2026-12-09 (3): 戦略を持つ root が review_failed・worker_bug で終わると、同じ版で直ちに再試行せず、CoS に次の版を
//!   1 回頼み、理由と再開の条件を持つ待ちに入る。承認済みの次の版（selected が別の候補）が出るまで、待ちの時間と再起動を
//!   越えても起票しない。既存の `goal_loop_impl_e2e_b_root_failed_keeps_outcome_open` は戦略の無い root で、worker_bug の
//!   決定的 check も持たず（分類 spec_gap）、`pc/review-failed` → `pc/review-failed/retry` を確かめる。control-ts の
//!   `goal_loop_strategy_root_pivot_review_failed_waits_then_launches_next_version` は snapshot を手で組み、Rust の
//!   `failure_class`・決定的 check の判定・checkpoint の起票時の版の欄を通らない。
//! - 付記 2026-12-09 (3)(5): failed の root でも v2 の反証の trigger で評価の side run が起き、その実行中は起票せず、評価と
//!   act の後に 9b が v2 の B で試行 2 の root を起票する。上の grader 未達の試験は done の root の 9a の cp の枝だけを通る。
//! - 付記 2026-12-09 (7): 再起動 2 回の後も試行 2 の root は 1 本、9b の replan・評価・CoS 入力は重ならない。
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

/// v2 が A を却下する反証の証拠の中身: v1 の root の終わり方（文の述部）・出典の label・参照。
struct Refute<'a> {
    ended: &'a str,
    label: &'a str,
    references: Value,
}

/// 承認済みの v1（案件の文書の task・版・文書の JSON・人の承認の決定の id・Critic の理由）。
struct ApprovedV1 {
    doc: Task,
    v1: DocVersion,
    json: Value,
    approve: String,
    critic: String,
}

/// 承認済みの v2（台本の CoS が root の子に起票した文書の task・版・CoS 操作の id・人の承認の決定の id・Critic の理由）。
struct ApprovedV2 {
    doc: Task,
    v2: DocVersion,
    cos_op: String,
    approve: String,
    critic: String,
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

    /// v1 から作る v2: A を root の終わり方（`refute`）を参照する反証で却下し、B を selected にする（v1 の証拠は消さない）。
    fn strategy_v2(
        &self,
        v1: &DocVersion,
        run_id: &str,
        root: &Task,
        refute: &Refute<'_>,
    ) -> Value {
        let mut doc = v1.json();
        doc["version"] = json!(2);
        doc["idempotency_key"] = json!(strategy::idempotency_key(SID, 2));
        doc["actor"]["id"] = json!(run_id);
        doc["timestamp"] = json!("2026-11-22T00:00:00Z");
        doc["supersedes"] =
            json!({"task_id": v1.task.id.to_string(), "name": v1.name, "sha256": v1.sha256});
        doc["change_reason"] = json!(format!(
            "v1 の root {} は{}。A（{A}）の仮説を反証 {REFUTE} で却下し、B（{B}）を選ぶ",
            root.id, refute.ended
        ));
        doc["evidence"].as_array_mut().unwrap().push(json!({
            "id": REFUTE, "stance": "refute", "hypothesis": "h-cycle-edges",
            "statement": format!("A を実行した root {} は{}", root.id, refute.ended),
            "observed_at": "2026-11-21T20:00:00Z",
            "source": {"kind": "celeris_task_run", "label": refute.label},
            "references": refute.references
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
        let subjects = task_core::strategy_critic::critic_subjects(
            &self.store.events_for(task.id).unwrap(),
            |a| std::fs::read(ws.join(&a.path)).ok(),
        );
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

    /// 手順 1: 承認済みの戦略 v1（selected A）。文書の task は案件の task（C11 の setup と同じく controller の root より先）。
    /// 成果物を書き、人が `strategy-approve-v1` を approve し、final review の Critic が合格して done になる。snapshot の
    /// `strategy` が v1 と A になることを確かめる。
    async fn approved_v1(&mut self) -> ApprovedV1 {
        let doc = self.strategy_doc_task("戦略 v1 の文書", None);
        self.store.create_task(&doc, vec![]).unwrap();
        let run = "doc-v1-run";
        let json = self.strategy_v1(&doc, run);
        let v1 = self.produce_strategy(&doc, 1, &json, run, None);
        let approve = self.approve_strategy(&v1, 1, run);
        let critic = self.critic_review(&v1, "doc-v1-review").await;
        assert_eq!(json["candidates"][0]["id"], A);
        let s = self.snapshot_strategy();
        assert_eq!(s["strategy_ref"], json!(v1.strategy_ref()), "{s}");
        assert_eq!(s["selected"]["id"], A);
        ApprovedV1 {
            doc,
            v1,
            json,
            approve,
            critic,
        }
    }

    /// 台本の CoS（`rule` の CoS 入力を受けた）が v2 の文書 task を root の子として起票する。v2 は A を `refute` で反証し、
    /// B を選ぶ。人が `strategy-approve-v2` を approve し、final review の Critic（stub reviewer）が合格して done になる。
    async fn approved_v2(
        &mut self,
        root: &Task,
        v1: &DocVersion,
        rule: &str,
        refute: &Refute<'_>,
    ) -> ApprovedV2 {
        let doc = self.strategy_doc_task("戦略 v2 の文書", Some(root.id));
        let cos_op = self.cos_create_child(root, &doc, rule);
        let doc = self.store.get(doc.id).unwrap().unwrap();
        assert_eq!(doc.parent_id, Some(root.id));
        let run = "doc-v2-run";
        let json = self.strategy_v2(v1, run, root, refute);
        let v2 = self.produce_strategy(&doc, 2, &json, run, Some(v1));
        let approve = self.approve_strategy(&v2, 2, run);
        let critic = self.critic_review(&v2, "doc-v2-review").await;
        ApprovedV2 {
            doc,
            v2,
            cos_op,
            approve,
            critic,
        }
    }

    /// 反証と v2 の承認の記録（DB と成果物）: v2 で A は rejected（`rejected_by` は [`REFUTE`]）、B は selected、反証の証拠の
    /// stance は `refute`、v2 の file は残り、v1・v2 の承認は人の approve の Answered の行、CoS の `task.create` は監査の行 1 件、
    /// v2 の文書 task は done。v2 の反証の証拠と、v1・v2 の承認の（key・by・answered_at）を返す。
    fn assert_v2_recorded(&self, v1: &ApprovedV1, v2: &ApprovedV2) -> (Value, Value, Value) {
        let v2_json = v2.v2.json();
        let cand = |id: &str| {
            v2_json["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["id"] == id)
                .unwrap()
                .clone()
        };
        let (a, b) = (cand(A), cand(B));
        assert_eq!(
            (a["state"].clone(), a["selected"].clone()),
            (json!("rejected"), json!(false))
        );
        assert_eq!(a["rejected_by"], json!([REFUTE]));
        assert_eq!(b["selected"], json!(true));
        let refute = v2_json["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == REFUTE)
            .unwrap()
            .clone();
        assert_eq!(refute["stance"], "refute");
        let ws =
            task_ops::workspace::local_dir(&self.store, &self.workspace_roots(), &v2.doc).unwrap();
        assert_eq!(
            read(&ws.join("artifacts").join(&v2.v2.name)),
            v2.v2.bytes,
            "the v2 file is kept"
        );
        let decisions = self.store.decisions_list(None).unwrap();
        let approved = |id: &str, task: TaskId, version: u32| {
            let d = decisions.iter().find(|d| d.id == id).expect("decision row");
            assert_eq!(d.task_id, task);
            assert_eq!(d.status, DecisionStatus::Answered);
            let record = task_core::decision::DecisionRecord::from_row(d);
            let (subject, by) = strategy::human_approval(&record).expect("human approval");
            assert_eq!(
                (d.key.as_str(), subject.version, by),
                (
                    strategy::approval_decision_key(version).as_str(),
                    version,
                    "human:pilot"
                )
            );
            json!({"decision": id, "key": d.key, "by": by, "answered_at": d.answered_at})
        };
        let a1 = approved(&v1.approve, v1.doc.id, 1);
        let a2 = approved(&v2.approve, v2.doc.id, 2);
        let cos_rows = self.count(&format!(
            "SELECT COUNT(*) FROM cos_operations WHERE action = 'task.create' AND target_id = '{}'",
            v2.doc.id
        ));
        assert_eq!(cos_rows, 1, "the CoS task.create is audited");
        assert_eq!(
            self.store.get(v2.doc.id).unwrap().unwrap().status,
            Status::Done
        );
        (refute, a1, a2)
    }

    /// 手順 9: 再起動 2 回（48 時間、cron の wake は 6 時間ごと）の後も `counts` は変わらない（付記 2026-12-09 (7)）。Outcome は
    /// 残り、効果の重複 0。再起動の後の判断の列を返す（判断の種類と escalate は呼び出し側が確かめる）。
    fn restart_twice_holding(&mut self, counts: &dyn Fn(&Pilot) -> Value) -> Vec<String> {
        let before = counts(self);
        let from = self.decisions().len();
        self.restart("pilot-2");
        self.run_until(self.secs() + 12 * HOUR);
        self.restart("pilot-3");
        self.run_until(self.secs() + 36 * HOUR);
        assert_eq!(
            counts(self),
            before,
            "after two restarts: {:?}",
            self.rules()
        );
        let after: Vec<String> = self
            .decisions_after(from)
            .into_iter()
            .map(|(_, r, _)| r)
            .collect();
        assert_outcome_held(self);
        after
    }

    /// 台本の CoS 操作: `cos_operations` の `task.create`（`parent` = root）で文書の task を作る（API の `task.create` と同じく
    /// task と監査の行を同じ tx で書く）。`rule` は CoS 入力を出した controller の規則（監査の理由）。
    fn cos_create_child(&self, root: &Task, task: &Task, rule: &str) -> String {
        use task_core::chat::{AuditContext, ChatActor};
        let op = ulid::Ulid::new().to_string();
        let ctx = AuditContext {
            actor: ChatActor::Cos,
            thread_id: "thread".into(),
            run_id: "cos-run-v2".into(),
            operation_id: op.clone(),
            reason: format!("{rule}: 戦略の次の版"),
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

    /// 決定器に渡るのと同じ組み立て（`project_snapshot::build` と `attach_strategy`）の snapshot（`checkpoints` は空）。
    fn snapshot(&self) -> task_core::project_proposal::ProjectSnapshot {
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
        s
    }

    /// [`Pilot::snapshot`] の `strategy`。
    fn snapshot_strategy(&self) -> Value {
        serde_json::to_value(self.snapshot().strategy).unwrap()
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

    // 1. 承認済みの戦略 v1（selected A）。
    let s1 = p.approved_v1().await;
    let (doc1, v1, v1_doc) = (s1.doc.clone(), &s1.v1, &s1.json);
    let a_title = v1_doc["candidates"][0]["title"]
        .as_str()
        .unwrap()
        .to_owned();
    let a_stop: Vec<String> =
        serde_json::from_value(v1_doc["candidates"][0]["stop_when"].clone()).unwrap();
    assert!(!a_stop.is_empty(), "A has stop_when");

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
    let verdict_bytes = {
        let ws = task_ops::workspace::local_dir(&p.store, &p.workspace_roots(), &root).unwrap();
        read(&ws.join("artifacts").join(&verdict_name))
    };
    let verdict_sha = sha256_hex(&verdict_bytes);
    let refute_in = Refute {
        ended: "の独立 grader の判定が not_reached だった",
        label: "v1 の root の final review の goal_grader",
        references: json!([
            {"kind": "artifact", "task_id": root.id.to_string(), "name": verdict_name, "sha256": verdict_sha},
            {"kind": "task", "task_id": root.id.to_string()}
        ]),
    };
    let s2 = p
        .approved_v2(&root, v1, "pc/grader-not-reached/replan", &refute_in)
        .await;
    let (doc2, v2) = (s2.doc.clone(), &s2.v2);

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
    let after_restarts = p.restart_twice_holding(&counts);
    assert!(
        !after_restarts.is_empty() && after_restarts.iter().all(|r| r == "pc/root-in-flight"),
        "attempt 2 is watched, not relaunched: {after_restarts:?}"
    );
    assert!(p.escalate_keys().is_empty(), "{:?}", p.escalate_keys());

    // 反証と v2 の承認の記録（DB と成果物）。反証は root の grader の判定を引く。
    let (refute, a1, a2v) = p.assert_v2_recorded(&s1, &s2);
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
    p.assert_no_duplicates("after the v2 approval and two restarts");

    p.record(
        test,
        json!({
            "unit": "pivot-rule/e2e-grader",
            "input": "exp-b unmet-a9-c08",
            "strategy_v1": {"ref": v1.strategy_ref(), "sha256": v1.sha256, "selected": A,
                            "approval": a1, "critic": s1.critic},
            "root": {"id": root.id.to_string(), "objective_paragraph": paragraph,
                     "refs": launches[0]["root"]["refs"].clone(), "launch_meta_candidate": meta.candidate},
            "grader": result,
            "replan_context_refs": context_refs,
            "strategy_v2": {"ref": v2.strategy_ref(), "sha256": v2.sha256, "selected": B,
                            "rejected": {"id": A, "rejected_by": [REFUTE], "evidence": refute},
                            "cos_operation": s2.cos_op, "parent": root.id.to_string(),
                            "approval": a2v, "critic": s2.critic},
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

/// root の決定的 check（依頼の Outcome の `checks`。`launch_root_spec` が root に `Check::Command` として足す。TS は作らない）。
/// root の作業場所（一時 dir の下）に成果の file を置かないので必ず落ちる。
const REVIEW_CHECK: &str = "test -s out/pivot-review.txt";

impl Pilot {
    /// [`Pilot::e2e`] の形で、依頼の Outcome に決定的 check [`REVIEW_CHECK`] を付けた案件。review の不合格で終える試験なので
    /// grader の入力（案件の repo）は置かない（check は repo の作業ツリーでなく、一時 dir の下の root の作業場所で走る）。
    fn e2e_checked(test: &str, input: &Input) -> Option<Self> {
        let rows: Vec<Value> = input
            .outcomes
            .iter()
            .map(|(id, acceptance)| {
                json!({"id": id, "title": format!("{id} を仕上げる"), "acceptance": acceptance,
                       "depends_on": [], "checks": [{"cmd": REVIEW_CHECK}]})
            })
            .collect();
        let request = format!(
            "goal-loop pivot-rule e2e-review の案件（実験 B の入力 {}、決定的 check つき）。\n```celeris-outcomes\n{}\n```\n",
            input.name,
            serde_json::to_string(&rows).unwrap()
        );
        let mut p = Pilot::new(test, &request, |_| {})?;
        p.set_grader_script();
        p.approve_roadmap(&[]);
        Some(p)
    }
}

/// 付記 2026-12-09 (3)(5)(7): v1 の root が決定的 check の不合格で review に落ちて failed（`review_failed`、分類 `worker_bug`）→
/// 同じ版で直ちに再試行せず CoS に次の版を 1 回頼み、理由と再開の条件を持つ待ち → 反証つきの v2 → Critic → 人の承認 →
/// v2 の selected の候補 B の試行 2 の root。再起動 2 回の後も root は 2 本。
#[tokio::test]
async fn goal_loop_strategy_root_pivot_review_failed_v1_root_then_v2_root_runs_the_other_candidate()
{
    let test =
        "goal_loop_strategy_root_pivot_review_failed_v1_root_then_v2_root_runs_the_other_candidate";
    let input = exp_b_group("unmet-a9-c08");
    let outcome = input.outcomes[0].0.clone();
    let Some(mut p) = Pilot::e2e_checked(test, &input) else {
        return;
    };

    // 1. 承認済みの戦略 v1（selected A）。
    let s1 = p.approved_v1().await;
    let (doc1, v1) = (s1.doc.clone(), &s1.v1);

    // 2. controller が試行 1 の root を起票する（refs v1、起票の記録に v1 と A、受け入れ条件に決定的 check）。
    p.run_until(p.secs() + HOUR);
    let roots = p.controller_roots(doc1.id);
    assert_eq!(roots.len(), 1, "{:?}", p.rules());
    let root = roots[0].clone();
    assert!(
        root.acceptance.iter().any(|c| c.check
            == Check::Command {
                cmd: REVIEW_CHECK.into(),
                expect_exit: 0
            }),
        "{:?}",
        root.acceptance
    );
    let launches = p.launch_actions();
    assert_eq!(launches.len(), 1, "{:?}", p.rules());
    assert_eq!(
        launches[0]["root"]["key"],
        json!(format!("outcome:{outcome}:1"))
    );
    assert_eq!(launches[0]["root"]["refs"], json!([v1.strategy_ref()]));
    let meta = task_ops::project_snapshot::root_strategy_ref(&p.store, &root)
        .unwrap()
        .expect("the controller root records the strategy");
    assert_eq!(
        (meta.name.as_str(), meta.candidate.as_deref()),
        (v1.name.as_str(), Some(A))
    );

    // 3. 本物の review: 決定的 check が落ち、repair を使い切って failed。
    p.fail_by_review(&root).await;
    let checks: Vec<(String, bool)> = p
        .store
        .events_for(root.id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::ReviewCommandChecked { cmd, pass, .. } => Some((cmd, pass)),
            _ => None,
        })
        .collect();
    assert!(
        !checks.is_empty() && checks.iter().all(|(c, pass)| c == REVIEW_CHECK && !pass),
        "{checks:?}"
    );
    p.external(&format!("failed-{}", root.id));

    // 4. 決定器の入力の snapshot で root は failed・`review_failed`。同じ版で直ちに再試行せず（`pc/review-failed/retry` が
    //    出ない）、`pc/review-failed/strategy-replan` が CoS 入力を 1 件置く（key `strategy_next:<root>`、分類 worker_bug、
    //    context_refs は root と v1 の参照）。その後は理由と再開の条件を持つ待ち。
    let seen = p
        .snapshot()
        .roots
        .into_iter()
        .find(|r| r.id == root.id.to_string())
        .unwrap();
    assert_eq!(
        (seen.status.as_str(), seen.failure_class.as_deref()),
        ("failed", Some("review_failed")),
        "{seen:?}"
    );
    assert!(
        seen.acceptance
            .iter()
            .any(|c| c.kind == "command" && c.result == "fail"),
        "the deterministic check failed (worker_bug): {seen:?}"
    );
    let before_failure = p.decisions().len();
    p.run_until(p.secs() + 6 * HOUR);
    let after_failure = p.decisions_after(before_failure);
    let rules_after_failure: Vec<String> =
        after_failure.iter().map(|(_, r, _)| r.clone()).collect();
    let replans: Vec<&(String, String, Value)> = after_failure
        .iter()
        .filter(|(_, r, _)| r == "pc/review-failed/strategy-replan")
        .collect();
    assert_eq!(replans.len(), 1, "{rules_after_failure:?}");
    let replan_record = replans[0].2.clone();
    assert_eq!(
        replan_record["classification"], "worker_bug",
        "{replan_record}"
    );
    assert_eq!(
        replan_record["replan_root_key"],
        json!(format!("strategy_next:{}", root.id))
    );
    let replan = action_of(&replan_record, "replan").unwrap().clone();
    assert_eq!(replan["reason_code"], "review_failed");
    assert_eq!(
        replan["context_refs"],
        json!([format!("task:{}", root.id), v1.strategy_ref()])
    );
    let question = replan["question"].as_str().unwrap().to_owned();
    for part in [
        root.id.to_string(),
        format!("戦略 {SID} v1 の候補 {A}"),
        "分類 worker_bug".into(),
        "戦略の次の版".into(),
    ] {
        assert!(question.contains(&part), "{part}: {question}");
    }
    let cos_inputs = p.cos_input_texts();
    assert_eq!(cos_inputs.len(), 1, "{:?}", p.cos_inputs());
    assert!(
        cos_inputs[0].contains(&v1.strategy_ref()) && cos_inputs[0].contains(&question),
        "the CoS input names v1 and the question: {}",
        cos_inputs[0]
    );
    // 付記 2026-12-10（pivot-fix3）D1: 受信箱の root の失敗の件の回答を待たないことと、承認の決定の key を書く。
    let wait_note = format!(
        "root {} は review で不合格（分類 worker_bug）。受信箱の root の失敗の件の回答を待たずに次の版を待つ。再開の条件: 人が決定 strategy-approve-v2 で戦略 {SID} の v1 より新しい版を承認し、selected が {A} と別の候補になる",
        root.id
    );
    let waits_of = |rows: &[(String, String, Value)]| -> Vec<Value> {
        rows.iter()
            .filter(|(_, r, _)| r == "pc/review-failed/strategy-replan/waiting")
            .map(|(_, _, v)| {
                let a = v["proposal"]["action"].clone();
                assert_eq!(a["kind"], "wait", "{v}");
                a
            })
            .collect()
    };
    let waits = waits_of(&after_failure);
    assert!(!waits.is_empty(), "{rules_after_failure:?}");
    for w in &waits {
        assert_eq!(
            w["waiting_on"],
            json!([{"kind": "human", "target": root.id.to_string(), "note": wait_note}]),
            "{w}"
        );
    }
    let pos = |r: &str| rules_after_failure.iter().position(|x| x == r).unwrap();
    assert!(
        pos("pc/review-failed/strategy-replan") < pos("pc/review-failed/strategy-replan/waiting"),
        "{rules_after_failure:?}"
    );

    // 4b. v2 の前: 待ちの時間（24 時間）を越える 48 時間と再起動 1 回でも、同じ版では起票しない（root 1 本・launch_root 1 件・
    //     replan 1・CoS 入力 1）。判断は待ちだけ。
    p.restart("pilot-wait");
    p.run_until(p.secs() + 48 * HOUR);
    let before_v2 = p.decisions_after(before_failure);
    let rules_before_v2: Vec<String> = before_v2.iter().map(|(_, r, _)| r.clone()).collect();
    assert_eq!(p.controller_roots(doc1.id).len(), 1, "{rules_before_v2:?}");
    assert_eq!(p.launch_actions().len(), 1, "{rules_before_v2:?}");
    assert_eq!(p.cos_inputs().len(), 1, "{:?}", p.cos_inputs());
    for r in &rules_before_v2[1..] {
        assert_eq!(
            r, "pc/review-failed/strategy-replan/waiting",
            "{rules_before_v2:?}"
        );
    }
    for w in waits_of(&before_v2) {
        assert_eq!(w["waiting_on"][0]["note"], json!(wait_note), "{w}");
    }

    // 5. 台本の CoS: v2 の文書 task を root の子として起票。v2 は A を root の review の不合格で反証し、B を選ぶ。人の承認 →
    //    Critic の合格。
    let ended = format!("の決定的 check（{REVIEW_CHECK}）が落ちて review で不合格になった");
    let refute_in = Refute {
        ended: &ended,
        label: "v1 の root の final review の決定的 check",
        references: json!([{"kind": "task", "task_id": root.id.to_string()}]),
    };
    let s2 = p
        .approved_v2(&root, v1, "pc/review-failed/strategy-replan", &refute_in)
        .await;
    let (doc2, v2) = (s2.doc.clone(), &s2.v2);

    // 6. v2 の承認と Critic の合格の後: snapshot の strategy は v2（B）。v2 の反証の証拠で failed の root に途中評価の trigger
    //    `refute:…:v2:<証拠>` が due になり、規則 6b が `pc/checkpoint/evaluate` を出す。評価の実行中は 9b が
    //    `pc/review-failed/strategy-next/evaluating`（評価の判断を待つ external の待ち）で、root は 1 本のまま。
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
    let after_v2 = p.decisions_after(decisions_before);
    let rules_after_v2: Vec<String> = after_v2.iter().map(|(_, r, _)| r.clone()).collect();
    let (evaluate_id, _, evaluate_record) = after_v2
        .iter()
        .find(|(_, rule, _)| rule == "pc/checkpoint/evaluate")
        .cloned()
        .unwrap_or_else(|| panic!("規則 6b evaluates the failed root: {rules_after_v2:?}"));
    let action = &evaluate_record["proposal"]["action"];
    assert_eq!(action["root_id"], json!(root.id.to_string()), "{action}");
    let refute_trigger = format!("refute:{SID}:v2:{REFUTE}");
    assert_eq!(action["triggers"], json!([refute_trigger]), "{action}");
    let evaluating_note = format!("root {} の途中評価 {evaluate_id} の終わりを待つ", root.id);
    for (_, rule, v) in &after_v2 {
        if rule == "pc/checkpoint/evaluate" {
            continue;
        }
        assert_eq!(
            rule, "pc/review-failed/strategy-next/evaluating",
            "{rules_after_v2:?}"
        );
        assert_eq!(
            v["proposal"]["action"]["waiting_on"],
            json!([{"kind": "external", "target": evaluate_id, "note": evaluating_note}]),
            "{v}"
        );
    }
    assert_eq!(p.controller_roots(doc1.id).len(), 1, "{rules_after_v2:?}");

    // 7. 評価の side run を本物の起動口で通す（stub reviewer が A の反証を参照つきで書く）。
    let evaluation = json!({
        "schema": pc::EVALUATION_SCHEMA,
        "verdict": "off_track", "next": "pivot",
        "axes": {"execution": "partial", "epistemic": "advanced", "goal": "not_met"},
        "measured": [], "learned": [],
        "refuted": [{
            "hypothesis": "h-cycle-edges",
            "statement": format!("A（{A}）を実行した root は決定的 check が落ちて review で不合格になり、v2 が反証 {REFUTE} で A を却下した"),
            "references": [
                {"kind": "task", "task_id": root.id.to_string()},
                {"kind": "artifact", "task_id": doc2.id.to_string(), "name": v2.name, "sha256": v2.sha256}
            ]
        }],
        "uncertainty": [],
        "reason": "v1 の root は決定的 check の不合格で review に落ちた。A の仮説は反証され、v2 が B を選んだ",
    });
    let record = p.run_evaluation(&root, &evaluate_id, evaluation).await;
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

    // 8. 規則 1d の `pc/checkpoint/act`（replan、`checkpoint_pivot`）の後の tick で、規則 9b が承認済みの次の版 v2（selected B）
    //    で試行 2 の root を起票する（`pc/review-failed/strategy-next`、付記 2026-12-09 (3) の 2）。
    let evaluated = p.decisions().len();
    p.run_until(p.secs() + 12 * HOUR);
    let after_eval = p.decisions_after(evaluated);
    let after_eval_rules: Vec<String> = after_eval.iter().map(|(_, r, _)| r.clone()).collect();
    let rule_of = |kind: &str| {
        after_eval
            .iter()
            .find(|(_, _, v)| action_of(v, kind).is_some())
            .map(|(id, r, v)| (id.clone(), r.clone(), action_of(v, kind).unwrap().clone()))
    };
    let (act_id, act_rule, act) = rule_of("replan")
        .unwrap_or_else(|| panic!("規則 1d maps the evaluation to a replan: {after_eval_rules:?}"));
    assert_eq!(act_rule, "pc/checkpoint/act");
    assert_eq!(act["reason_code"], pc::REASON_PIVOT, "{act}");
    let (_, launch_rule, launch2) = rule_of("launch_root")
        .unwrap_or_else(|| panic!("the controller launches attempt 2: {after_eval_rules:?}"));
    assert_eq!(launch_rule, "pc/review-failed/strategy-next");
    let pos = |r: &str| after_eval_rules.iter().position(|x| x == r).unwrap();
    assert!(
        pos("pc/checkpoint/act") < pos("pc/review-failed/strategy-next"),
        "act before the launch: {after_eval_rules:?}"
    );
    let launch_record = &after_eval
        .iter()
        .find(|(_, r, _)| r == "pc/review-failed/strategy-next")
        .unwrap()
        .2;
    assert_eq!(
        launch_record["classification"], "worker_bug",
        "{launch_record}"
    );
    let roots = p.controller_roots(doc1.id);
    assert_eq!(roots.len(), 2, "{after_eval_rules:?}");
    let root2 = roots[1].clone();
    let launch2 = launch2["root"].clone();
    assert_eq!(launch2["key"], json!(format!("outcome:{outcome}:2")));
    assert_eq!(launch2["refs"], json!([v2.strategy_ref()]));
    assert_eq!(launch2["continues_root_ids"], json!([root.id.to_string()]));
    let b = v2.json()["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == B)
        .unwrap()
        .clone();
    let paragraph2 = format!(
        "承認済みの戦略 {SID} v2（{}、sha256 {}）。selected の候補 {B}「{}」を実行する。反証の条件に当たったら、選ばれていない手に移らず、計測の証拠を書いて終える。",
        v2.strategy_ref(),
        &v2.sha256[..16],
        b["title"].as_str().unwrap()
    );
    let why = format!(
        "直前の試行 root {}（戦略 {SID} v1 の候補 {A}）は review で不合格になった（分類 worker_bug）。承認済みの次の版 v2 の候補 {B} で続ける。",
        root.id
    );
    for part in [paragraph2.as_str(), why.as_str()] {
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
    assert_eq!(
        root2.acceptance, root.acceptance,
        "the same deterministic check"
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

    // 9. 再起動 2 回（48 時間）: root 2 本・launch_root 2 件・9b の replan 1・act 1・評価 1・CoS 入力 1 は変わらない。
    //    act の CoS 入力は 1 件目（review_failed）を台本の CoS が chat で読まないので Busy の延期（効果 `pending`）のまま。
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
            "strategy_replan": n("pc/review-failed/strategy-replan"),
            "old_review_failed": n("pc/review-failed") + n("pc/review-failed/retry"),
            "checkpoint_act": n("pc/checkpoint/act"),
            "evaluate": n("pc/checkpoint/evaluate"),
            "cos_inputs": p.cos_inputs().len(),
        })
    };
    let launched = counts(&p);
    assert_eq!(
        launched,
        json!({"act_effect": "pending", "roots": 2, "launch_root": 2, "strategy_replan": 1, "old_review_failed": 0,
               "checkpoint_act": 1, "evaluate": 1, "cos_inputs": 1}),
        "{:?}",
        p.rules()
    );
    // 試行 1 の root は failed で進捗（`progress_epoch`）が進まないので、効果つきの判断 5 件（launch_root 2・9b の replan 1・
    // evaluate 1・act 1）が規則 1b の上限 `max_no_progress_decisions`（既定 5）に達し、試行 2 の起票の後の判断で人に 1 回聞く
    // （`pc/no-progress`、key `no_progress:<epoch>:0`）。act の 0 秒の timer で起票が評価の記録の直後に進むので、この問いも
    // 手順 8 の 12 時間の内に出る（ADR 2026-12-10-evaluation-record-wake）。起票は済んでいて、試行 2 の root は進行中のまま、
    // 3 本目は起きない（上の counts）。grader 未達の root（reviewer の合格で done）の経路では進捗が進むので聞かない（上の試験）。
    let epoch = launch_record["proposal"]["gap"]["progress_epoch"].clone();
    assert_eq!(
        replan_record["proposal"]["gap"]["progress_epoch"], epoch,
        "the failed root does not advance the progress epoch"
    );
    assert_eq!(
        after_eval_rules.last().map(String::as_str),
        Some("pc/no-progress"),
        "the no-progress question follows the launch: {after_eval_rules:?}"
    );
    assert!(
        pos("pc/review-failed/strategy-next") < pos("pc/no-progress"),
        "{after_eval_rules:?}"
    );
    let after_restarts = p.restart_twice_holding(&counts);
    assert_eq!(after_restarts, Vec::<String>::new(), "{:?}", p.rules());
    let np_key = format!("no_progress:{epoch}:0");
    assert_eq!(p.escalate_keys(), vec![np_key.clone()], "{:?}", p.rules());
    let inbox = p.inbox();
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    assert!(
        inbox[0].summary.contains("進捗なしの判断を 5 回続けた"),
        "{inbox:?}"
    );
    let root2_status = p.store.get(root2.id).unwrap().unwrap().status;
    assert!(
        !root2_status.is_terminal(),
        "attempt 2 keeps running: {root2_status:?}"
    );

    // 反証と v2 の承認の記録。反証は failed の root を引く。
    let (refute, a1, a2v) = p.assert_v2_recorded(&s1, &s2);
    assert_eq!(
        refute["references"],
        json!([{"kind": "task", "task_id": root.id.to_string()}]),
        "{refute}"
    );
    p.assert_no_duplicates("after the v2 approval and two restarts");

    p.record(
        test,
        json!({
            "unit": "pivot-rule/e2e-review",
            "input": "exp-b unmet-a9-c08 + outcome check",
            "strategy_v1": {"ref": v1.strategy_ref(), "sha256": v1.sha256, "selected": A,
                            "approval": a1, "critic": s1.critic},
            "root": {"id": root.id.to_string(), "refs": launches[0]["root"]["refs"].clone(),
                     "launch_meta_candidate": meta.candidate, "status": seen.status,
                     "failure_class": seen.failure_class, "classification": replan_record["classification"].clone(),
                     "review_checks": checks.len()},
            "rules_after_failure": rules_after_failure,
            "strategy_replan": replan,
            "wait_note": wait_note,
            "rules_before_v2": rules_before_v2,
            "strategy_v2": {"ref": v2.strategy_ref(), "sha256": v2.sha256, "selected": B,
                            "rejected": {"id": A, "rejected_by": [REFUTE], "evidence": refute},
                            "cos_operation": s2.cos_op, "parent": root.id.to_string(),
                            "approval": a2v, "critic": s2.critic},
            "snapshot_strategy_after_v2": strategy_now,
            "rules_after_v2": rules_after_v2,
            "evaluation": {"decision": evaluate_id, "trigger": refute_trigger, "record": record},
            "checkpoint_act": act,
            "rules_after_evaluation": after_eval_rules,
            "root_2": {"id": root2.id.to_string(), "key": launch2["key"].clone(), "refs": launch2["refs"].clone(),
                       "objective_paragraph": paragraph2, "why": why, "launch_rule": launch_rule,
                       "launch_meta_candidate": meta2.candidate},
            "counts_after_launch": launched,
            "rules_after_restarts": after_restarts,
            "no_progress_after_launch": {"key": np_key, "inbox": inbox[0].summary, "root_2_status": root2_status.as_str()},
        }),
    );
}

/// ADR 2026-12-10-evaluation-record-wake の試験（接頭辞 `goal_loop_eval_wake_`）。この module の台本を使う。
#[path = "goal_loop_eval_wake.rs"]
mod eval_wake;

/// 付記 2026-12-10（pivot-fix3）D1 の再現（接頭辞 `strategy_next_replan_`）。この module の台本（`Pilot` の helper）を使う。
#[path = "strategy_next.rs"]
mod strategy_next;
