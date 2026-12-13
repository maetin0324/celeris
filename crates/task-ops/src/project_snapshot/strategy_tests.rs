//! 付記 2026-12-08 unit strategy-root (1) の snapshot の欄 `strategy` の試験（接頭辞 `goal_loop_strategy_root_`）。
//!
//! 守る不変条件: `snapshot.strategy` は、案件の task の決定 `strategy-approve-v<n>` のうち人が `approve` で答えた最新の版で、
//! その成果物が読めて stale でなく（request・Roadmap の版・content hash・承認の sha256 が合う）、`selected` が真で
//! `rejected` でない候補がちょうど 1 件のときだけ出る。承認の無い・回答待ち・人でない承認・却下・文書の欠落・stale・
//! `selected` の無い版・案件の外の文書では出さず、直列化にも欄が無い（承認済みの戦略の無い案件の snapshot は base と同じ形）。
//! 新しい版が承認されていればそれを出し、その版が壊れていても古い版に戻らない。
//!
//! 既存の試験で検出できない理由: `reach_tests`・`stall_tests` は `cos_operations` の strategy root だけを作り、
//! `snapshot.strategy` を読まない。案件の概要の試験（`task-api/tests/project_overview.rs`）は O2 の項目を見て
//! snapshot を見ず、`selected` の候補の 1 件の選び方（規則 3・5）は概要に無い。
//!
//! 付記 2026-12-09 unit pivot-rule (1)(2) の試験（接頭辞 `goal_loop_strategy_root_pivot_`）が守る不変条件: v1 で起票した
//! controller の root の checkpoint は起票時の版（v1）と候補を持ち続け、次の版 v2 が回答待ち・却下・人でない承認・
//! stale の間は `snapshot.strategy` が v2 を出さない（回答待ち・却下・人でない承認では v1、承認済みの v2 が stale なら
//! `None`）。よって「承認済みの版が起票時の版より新しい」は、人が承認した stale でない版でだけ成り立つ。
//! 既存の試験で検出できない理由: 上の `goal_loop_strategy_root_` の試験は `snapshot.strategy` だけを見て、root の
//! checkpoint の起票時の版と並べない。stale な v2 を承認した場合も無かった（壊れた v2 は `selected` の無い版だけ）。

use serde_json::{Value, json};
use task_core::decision::{
    CostOfReversal, DecisionKind, DecisionOption, DecisionOrigin, DecisionPathEntry,
    DecisionRaisedBy, DecisionRequest, DecisionStatus,
};
use task_core::{Project, ProjectStatus, strategy};
use time::OffsetDateTime;

use super::checkpoint_tests::{roots, snapshot_with};
use super::root_link_tests::{checkpoints_for, launch_controller_root};
use super::*;
use crate::add::{NewTaskSpec, create_task};

const BASELINE: &str = include_str!("../../../task-core/src/strategy/fixtures/baseline-v1.json");
pub(super) const SID: &str = "arch-v4-cycle";

pub(super) struct World {
    pub(super) dir: tempfile::TempDir,
    pub(super) store: SqliteStore,
    pub(super) project: Project,
}

impl World {
    pub(super) fn new() -> Self {
        let store = SqliteStore::open_in_memory().expect("store");
        let project = project(&store, "依頼の原文");
        Self {
            dir: tempfile::tempdir().expect("dir"),
            store,
            project,
        }
    }

    pub(super) fn task(&self, project_id: ProjectId) -> Task {
        let spec: NewTaskSpec = serde_json::from_value(json!({
            "title": "strategy", "objective": "o", "project_id": project_id,
            "acceptance": [{"type": "reviewer", "text": "a"}]
        }))
        .expect("spec");
        create_task(&self.store, spec, OffsetDateTime::now_utc()).expect("task")
    }

    /// baseline の文書を案件の前提に合わせ、`edit` で変えた bytes。
    pub(super) fn doc(&self, version: u32, edit: impl FnOnce(&mut Value)) -> Vec<u8> {
        let mut doc: Value = serde_json::from_str(BASELINE).expect("fixture");
        doc["project_id"] = json!(self.project.id.to_string());
        doc["version"] = json!(version);
        doc["source_revision"]["request_sha256"] = json!(pp::sha256_hex(&self.project.request));
        doc["source_revision"]["roadmap_version"] = Value::Null;
        edit(&mut doc);
        doc.to_string().into_bytes()
    }

    /// 成果物の file と `ArtifactProduced`。sha256 を返す。
    pub(super) fn produce(&self, task: &Task, version: u32, bytes: &[u8]) -> String {
        let name = task_core::strategy_ref::artifact_name(SID, version);
        let path = format!("artifacts/{name}");
        let ws = crate::workspace::local_dir(&self.store, &roots(self.dir.path()), task)
            .expect("workspace");
        std::fs::create_dir_all(ws.join(&path).parent().expect("parent")).expect("dir");
        std::fs::write(ws.join(&path), bytes).expect("write");
        let sha256 = pp::sha256_hex(std::str::from_utf8(bytes).expect("utf8"));
        self.store
            .append_event(
                task.id,
                &Event::ArtifactProduced {
                    run_id: "r".into(),
                    artifact: task_core::ArtifactRef {
                        name,
                        path,
                        sha256: sha256.clone(),
                        kind: "file".into(),
                        declared: true,
                    },
                },
            )
            .expect("artifact");
        sha256
    }

    /// 承認の決定 `id`（`strategy-approve-v<version>`、問いは `sha256` の文書）を出す。
    pub(super) fn raise(&self, task: &Task, id: &str, version: u32, sha256: &str) {
        let opt = |key: &str| DecisionOption {
            key: key.into(),
            label: key.into(),
            consequence: None,
        };
        self.store
            .append_event(
                task.id,
                &Event::DecisionRequested {
                    decision: Box::new(DecisionRequest {
                        id: id.into(),
                        key: strategy::approval_decision_key(version),
                        kind: DecisionKind::Choice,
                        question: strategy::approval_question(SID, version, sha256),
                        options: vec![opt(strategy::APPROVE_OPTION), opt(strategy::REJECT_OPTION)],
                        recommended: strategy::APPROVE_OPTION.into(),
                        cost_of_reversal: CostOfReversal::High,
                        cost_note: None,
                        needed_before: vec!["self".into()],
                        path: vec![DecisionPathEntry {
                            task_id: task.id,
                            title: "strategy".into(),
                            stage: None,
                            unit: None,
                        }],
                        raised_by: DecisionRaisedBy {
                            task_id: task.id,
                            run_id: Some("r".into()),
                            origin: DecisionOrigin::Planner,
                        },
                        status: DecisionStatus::Open,
                        answer: None,
                        withdrawn_reason: None,
                    }),
                },
            )
            .expect("decision");
    }

    pub(super) fn answer(&self, id: &str, option: &str, by: &str) {
        crate::decision::answer(
            &self.store,
            id,
            Some(option),
            None,
            by,
            OffsetDateTime::now_utc(),
        )
        .expect("answer");
    }

    /// 文書の版を作り、人が承認する。
    pub(super) fn approved(
        &self,
        task: &Task,
        id: &str,
        version: u32,
        edit: impl FnOnce(&mut Value),
    ) {
        let bytes = self.doc(version, edit);
        let sha = self.produce(task, version, &bytes);
        self.raise(task, id, version, &sha);
        self.answer(id, strategy::APPROVE_OPTION, "human:rmaeda");
    }

    fn strategy(&self) -> Option<pp::SnapshotStrategy> {
        let mut s = snapshot_with(vec![]);
        s.project.id = self.project.id.to_string();
        s.project.request_sha256 = pp::sha256_hex(&self.project.request);
        attach_strategy(&self.store, &roots(self.dir.path()), &mut s).expect("attach");
        let json = serde_json::to_value(&s).expect("json");
        assert_eq!(
            json.get("strategy").is_some(),
            s.strategy.is_some(),
            "the field is serialized only when derived"
        );
        s.strategy
    }
}

fn project(store: &SqliteStore, request: &str) -> Project {
    let now = OffsetDateTime::now_utc();
    let project = Project {
        auto_advance: false,
        slug: None,
        archived_at: None,
        paused_from: None,
        id: ProjectId::new(),
        title: "p".into(),
        request: request.into(),
        status: ProjectStatus::Active,
        workspace: None,
        created_at: now,
        updated_at: now,
    };
    store.project_create(&project).expect("project");
    project
}

/// 候補 `id` だけを `selected` にする。
fn select(id: &'static str) -> impl FnOnce(&mut Value) {
    move |doc| {
        for c in doc["candidates"].as_array_mut().expect("candidates") {
            c["selected"] = json!(c["id"] == id);
        }
    }
}

#[test]
fn goal_loop_strategy_root_snapshot_carries_the_approved_selected_candidate() {
    let w = World::new();
    let task = w.task(w.project.id);
    let bytes = w.doc(1, select("cut-min-edges"));
    let sha = w.produce(&task, 1, &bytes);
    w.raise(&task, "D1", 1, &sha);
    w.answer("D1", strategy::APPROVE_OPTION, "human:rmaeda");

    let got = w.strategy().expect("approved strategy");
    let name = format!("strategy/{SID}/v1.json");
    assert_eq!(got.strategy_ref, format!("artifact:{}/{name}", task.id));
    assert_eq!(got.task_id, task.id.to_string());
    assert_eq!(got.name, name);
    assert_eq!(got.sha256, sha);
    assert_eq!(got.strategy_id, SID);
    assert_eq!(got.version, 1);
    let doc: Value = serde_json::from_slice(&bytes).expect("doc");
    let c = &doc["candidates"][0];
    assert_eq!(got.selected.id, "cut-min-edges");
    assert_eq!(got.selected.title, c["title"].as_str().expect("title"));
    assert_eq!(
        serde_json::to_value(&got.selected.stop_when).expect("json"),
        c["stop_when"]
    );
    assert_eq!(
        serde_json::to_value(&got.selected.reevaluate_when).expect("json"),
        c["reevaluate_when"]
    );
    // `StrategyRef` の 3 欄と同じ値（root-link が `LaunchRootMeta.strategy` にそのまま写せる）。
    let sref = task_core::strategy_ref::StrategyRef {
        task_id: got.task_id.clone(),
        name: got.name.clone(),
        sha256: got.sha256.clone(),
        candidate: Some(got.selected.id.clone()),
    };
    assert_eq!(
        task_core::strategy_ref::strategy_artifact(&sref.name),
        Some((SID.to_string(), 1))
    );
}

#[test]
fn goal_loop_strategy_root_snapshot_omits_unapproved_stale_or_unselected() {
    type EditCase = (&'static str, Box<dyn FnOnce(&mut Value)>);

    // 承認済みの版が無い案件（決定も文書も無い）。
    let w = World::new();
    assert_eq!(w.strategy(), None);

    // 回答待ち・却下・人でない承認。
    for answer in [
        None,
        Some((strategy::REJECT_OPTION, "human:rmaeda")),
        Some((strategy::APPROVE_OPTION, "operator:ops")),
    ] {
        let w = World::new();
        let task = w.task(w.project.id);
        let sha = w.produce(&task, 1, &w.doc(1, select("cut-min-edges")));
        w.raise(&task, "D1", 1, &sha);
        if let Some((option, by)) = answer {
            w.answer("D1", option, by);
        }
        assert_eq!(w.strategy(), None, "{answer:?}");
    }

    // 承認した版の文書が壊れている・実験段階・selected が却下済み・selected が 2 件。
    let cases: [EditCase; 5] = [
        ("no selected", Box::new(|_: &mut Value| {})),
        (
            "rejected selected",
            Box::new(|doc: &mut Value| {
                select("cut-min-edges")(doc);
                doc["candidates"][0]["state"] = json!("rejected");
            }),
        ),
        (
            "two selected",
            Box::new(|doc: &mut Value| {
                for c in doc["candidates"].as_array_mut().expect("candidates") {
                    c["selected"] = json!(true);
                }
            }),
        ),
        (
            "stale request",
            Box::new(|doc: &mut Value| {
                select("cut-min-edges")(doc);
                doc["source_revision"]["request_sha256"] = json!("0".repeat(64));
            }),
        ),
        (
            "unreadable document",
            Box::new(|doc: &mut Value| {
                select("cut-min-edges")(doc);
                doc["unknown_field"] = json!(1);
            }),
        ),
    ];
    for (what, edit) in cases {
        let w = World::new();
        let task = w.task(w.project.id);
        w.approved(&task, "D1", 1, edit);
        assert_eq!(w.strategy(), None, "{what}");
    }

    // 文書の欠落: 成果物の記録が無い・file が消えた・承認の sha256 が成果物と違う。
    let w = World::new();
    let task = w.task(w.project.id);
    w.raise(&task, "D1", 1, &"a".repeat(64));
    w.answer("D1", strategy::APPROVE_OPTION, "human:rmaeda");
    assert_eq!(w.strategy(), None, "no artifact");

    let w = World::new();
    let task = w.task(w.project.id);
    w.approved(&task, "D1", 1, select("cut-min-edges"));
    assert!(w.strategy().is_some());
    let ws = crate::workspace::local_dir(&w.store, &roots(w.dir.path()), &task).expect("ws");
    std::fs::remove_file(ws.join(format!("artifacts/strategy/{SID}/v1.json"))).expect("rm");
    assert_eq!(w.strategy(), None, "file removed");

    let w = World::new();
    let task = w.task(w.project.id);
    w.produce(&task, 1, &w.doc(1, select("cut-min-edges")));
    w.raise(&task, "D1", 1, &"b".repeat(64));
    w.answer("D1", strategy::APPROVE_OPTION, "human:rmaeda");
    assert_eq!(w.strategy(), None, "approval sha256 differs");

    // 文書の task が案件の外。
    let w = World::new();
    let other = project(&w.store, "別の案件");
    let task = w.task(other.id);
    w.approved(&task, "D1", 1, select("cut-min-edges"));
    assert_eq!(w.strategy(), None, "document outside the project");
}

#[test]
fn goal_loop_strategy_root_snapshot_takes_the_latest_approved_version() {
    let w = World::new();
    let task = w.task(w.project.id);
    w.approved(&task, "D1", 1, select("cut-min-edges"));
    // 回答待ちの v2 は v1 を上書きしない。
    let sha2 = w.produce(&task, 2, &w.doc(2, select("continue-pilots")));
    w.raise(&task, "D2", 2, &sha2);
    let got = w.strategy().expect("v1");
    assert_eq!(
        (got.version, got.selected.id.as_str()),
        (1, "cut-min-edges")
    );
    // 人が v2 を承認すると v2 の selected になる。
    w.answer("D2", strategy::APPROVE_OPTION, "human:rmaeda");
    let got = w.strategy().expect("v2");
    assert_eq!(
        (got.version, got.selected.id.as_str(), got.sha256.as_str()),
        (2, "continue-pilots", sha2.as_str())
    );
    assert!(
        got.strategy_ref
            .ends_with(&format!("strategy/{SID}/v2.json"))
    );

    // 承認済みの最新の版が壊れていれば、古い承認済みの版に戻らない。
    let w = World::new();
    let task = w.task(w.project.id);
    w.approved(&task, "D1", 1, select("cut-min-edges"));
    w.approved(&task, "D2", 2, |_| {});
    assert_eq!(w.strategy(), None);

    // 系列が 2 つ: 承認の回答が後の方（同じ時刻なら決定の id の大きい方）。
    let w = World::new();
    let first = w.task(w.project.id);
    let second = w.task(w.project.id);
    w.approved(&first, "D1", 1, select("cut-min-edges"));
    w.approved(&second, "D2", 1, select("continue-pilots"));
    let got = w.strategy().expect("latest series");
    assert_eq!(got.task_id, second.id.to_string());
    assert_eq!(got.selected.id, "continue-pilots");
}

/// pivot-rule (1)(2): v1 で起票した root の checkpoint は v1 のまま。次の版 v2（selected が別の候補）が回答待ち・
/// stale のまま回答待ち・却下・人でない承認なら `snapshot.strategy` は v1、承認済みの v3 が stale なら `None`。
/// どの場合も snapshot に起票時の版より新しい版は出ない。人が承認した stale でない版だけが出る。
#[test]
fn goal_loop_strategy_root_pivot_unapproved_or_stale_next_version_is_not_exposed() {
    let w = World::new();
    let doc_task = w.task(w.project.id);
    w.approved(&doc_task, "D1", 1, select("cut-min-edges"));
    let v1 = w.strategy().expect("v1");
    let (root, _) = launch_controller_root(&w.store, w.project.id, "outcome:o1:1", Some(&v1), None);
    let launch = |w: &World| {
        let cps = checkpoints_for(&w.store, w.dir.path(), &[&root]);
        assert_eq!(cps.len(), 1);
        (
            cps[0].strategy_id.clone(),
            cps[0].strategy_version,
            cps[0].strategy_candidate.clone(),
        )
    };
    let at_launch = (
        Some(SID.to_string()),
        Some(1),
        Some("cut-min-edges".to_string()),
    );
    assert_eq!(launch(&w), at_launch);
    let version = |w: &World| w.strategy().map(|s| (s.version, s.selected.id));

    // 回答待ちの v2（selected が別の候補で、文書が stale）。
    let stale_v2 = w.doc(2, |doc| {
        select("continue-pilots")(doc);
        doc["source_revision"]["request_sha256"] = json!("0".repeat(64));
    });
    let sha2 = w.produce(&doc_task, 2, &stale_v2);
    w.raise(&doc_task, "D2", 2, &sha2);
    assert_eq!(version(&w), Some((1, "cut-min-edges".into())), "open v2");
    // 人が却下した v2。
    w.answer("D2", strategy::REJECT_OPTION, "human:rmaeda");
    assert_eq!(
        version(&w),
        Some((1, "cut-min-edges".into())),
        "rejected v2"
    );
    // 人でない承認の v3（stale でない）。
    let sha3 = w.produce(&doc_task, 3, &w.doc(3, select("continue-pilots")));
    w.raise(&doc_task, "D3", 3, &sha3);
    w.answer("D3", strategy::APPROVE_OPTION, "operator:ops");
    assert_eq!(
        version(&w),
        Some((1, "cut-min-edges".into())),
        "non-human v3"
    );
    // 人が承認した stale な v4: 出さず、v1 にも戻らない。
    w.approved(&doc_task, "D4", 4, |doc| {
        select("continue-pilots")(doc);
        doc["source_revision"]["request_sha256"] = json!("0".repeat(64));
    });
    assert_eq!(version(&w), None, "approved stale v4");
    // 起票時の版は root の参照のまま。
    assert_eq!(launch(&w), at_launch);
}
