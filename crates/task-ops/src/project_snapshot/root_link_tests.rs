//! 付記 2026-12-08 unit strategy-root (4) の試験（接頭辞 `goal_loop_strategy_root_`）: 戦略つきで起票した controller の
//! root を strategy root として checkpoints に載せる。
//!
//! 守る不変条件:
//! - controller の root の冪等キーの行の `LaunchRootMeta.strategy` は起票を決めた snapshot の `strategy`
//!   （`task_id`・`name`・`sha256` と `candidate = selected.id`）で、[`root_strategy_ref`] はそれを返し、[`checkpoints`] は
//!   その root の `SnapshotCheckpoint` を `strategy_ref` = 起票時の版で出す（後の root が新しい版で起票されても書き換わらない）。
//! - 戦略なしで起票した root（承認済みの戦略の無い案件）の行には欄が無く（直列化が base と同じ形）、checkpoint は出ない。
//! - 欄の無い古い行（base の形の `result_json`）は戦略なしとして読み、checkpoint は出ない。
//! - CoS が `strategy` 付きで起票した root（`cos_operations`）は今までどおり strategy root。
//!
//! 既存の試験で検出できない理由: `checkpoint_tests`・`stall_tests`・`reach_tests` は `cos_operations` の行で strategy root を
//! 作り、冪等キーの行だけを持つ controller の root は今まで checkpoint を持たなかった（`parent_checkpoint_regression_` も
//! その前提）。`launch_root_spec_tests` は `outcome_ids`・`outcome_specs` だけを見る。

use serde_json::json;
use task_core::project_proposal::RootCriterion;
use task_core::{Project, ProjectStatus};
use time::OffsetDateTime;

use super::checkpoint_tests::{roots, strategy_root};
use super::*;
use crate::add::{NewTaskSpec, build_task_with_roles, create_task};

struct World {
    dir: tempfile::TempDir,
    store: SqliteStore,
    project: ProjectId,
    /// 戦略の文書の task（成果物は置かない。参照の先として在るだけ）。
    doc_task: Task,
}

impl World {
    fn new() -> Self {
        let store = SqliteStore::open_in_memory().expect("store");
        let now = OffsetDateTime::now_utc();
        let project = Project {
            auto_advance: false,
            slug: None,
            archived_at: None,
            paused_from: None,
            id: ProjectId::new(),
            title: "p".into(),
            request: "依頼".into(),
            status: ProjectStatus::Active,
            workspace: None,
            created_at: now,
            updated_at: now,
        };
        store.project_create(&project).expect("project");
        let spec: NewTaskSpec = serde_json::from_value(json!({
            "title": "strategy", "objective": "o", "project_id": project.id,
            "acceptance": [{"type": "reviewer", "text": "a"}]
        }))
        .expect("spec");
        let doc_task = create_task(&store, spec, now).expect("doc task");
        Self {
            dir: tempfile::tempdir().expect("dir"),
            store,
            project: project.id,
            doc_task,
        }
    }

    /// 承認済みの戦略の版 `version`（selected の候補 `candidate`）。
    fn strategy(&self, version: u32, candidate: &str) -> pp::SnapshotStrategy {
        let name = task_core::strategy_ref::artifact_name("c11-write", version);
        pp::SnapshotStrategy {
            strategy_ref: format!("artifact:{}/{name}", self.doc_task.id),
            task_id: self.doc_task.id.to_string(),
            name,
            sha256: format!("{version}").repeat(64),
            strategy_id: "c11-write".into(),
            version,
            selected: pp::SnapshotSelectedCandidate {
                id: candidate.into(),
                title: format!("{candidate} の手"),
                stop_when: vec!["計測で閾値を超える".into()],
                reevaluate_when: vec![],
            },
        }
    }

    fn root_spec(&self, key: &str) -> RootSpec {
        RootSpec {
            key: key.into(),
            title: "Outcome o1".into(),
            objective: "o".into(),
            acceptance: vec![RootCriterion {
                text: "A".into(),
                check: RootCheck::Reviewer,
            }],
            stages_hint: vec![],
            continues_root_ids: vec![],
            outcome_ids: vec!["o1".into()],
            refs: vec![],
        }
    }

    /// controller の起票と同じ形（task の作成と冪等キーの行を 1 つの tx）。`meta` が `None` なら
    /// [`launch_root_claim`] の記録（`strategy` を渡す）、`Some` ならその JSON を行にそのまま置く（古い行）。
    fn launch(
        &self,
        key: &str,
        strategy: Option<&pp::SnapshotStrategy>,
        meta: Option<&str>,
    ) -> (Task, String) {
        let mut root = self.root_spec(key);
        root.refs = strategy
            .map(|s| s.strategy_ref.clone())
            .into_iter()
            .collect();
        let spec = launch_root_spec(self.project, &root, &[]).expect("spec");
        let now = OffsetDateTime::now_utc();
        let task = build_task_with_roles(&self.store, spec, &[], &[], now).expect("task");
        let (claim, recorded) =
            launch_root_claim(self.project, &root, &[], strategy).expect("claim");
        let json = meta.map_or(recorded, str::to_owned);
        self.store
            .create_task_with(&task, "daemon", vec![], |tx| {
                SqliteStore::idempotency_record_tx(
                    tx,
                    &claim,
                    &task.id.to_string(),
                    Some(&json),
                    &now.to_string(),
                )
            })
            .expect("create root");
        (task, json)
    }

    fn checkpoints_of(&self, tasks: &[&Task]) -> Vec<pp::SnapshotCheckpoint> {
        let now = OffsetDateTime::now_utc();
        let rows: Vec<pp::SnapshotRoot> = tasks
            .iter()
            .map(|t| root_row(&self.store, t, None, now, &mut Vec::new()).expect("row"))
            .collect();
        checkpoints(
            &self.store,
            &roots(self.dir.path()),
            &rows,
            &[],
            &pc::CheckpointSettings::default(),
            &OutcomeReachTimes::default(),
            &mut |_| Ok(0),
        )
        .expect("checkpoints")
    }
}

/// 戦略つきで起票した controller の root は strategy root で、checkpoint の `strategy_ref` は起票時の版。後の root が v2 で
/// 起票されても、先の root の記録と checkpoint は v1 のまま。
#[test]
fn goal_loop_strategy_root_controller_root_with_meta_is_a_strategy_root() {
    let w = World::new();
    let v1 = w.strategy(1, "raise-write-size");
    let (first, _) = w.launch("outcome:o1:1", Some(&v1), None);
    assert_eq!(
        root_strategy_ref(&w.store, &first).expect("read"),
        Some(StrategyRef {
            task_id: w.doc_task.id.to_string(),
            name: "strategy/c11-write/v1.json".into(),
            sha256: v1.sha256.clone(),
            candidate: Some("raise-write-size".into()),
        })
    );
    let cps = w.checkpoints_of(&[&first]);
    assert_eq!(cps.len(), 1);
    assert_eq!(cps[0].root_id, first.id.to_string());
    assert_eq!(cps[0].strategy_ref, v1.strategy_ref);

    let v2 = w.strategy(2, "merge-small-writes");
    let (second, _) = w.launch("outcome:o1:2", Some(&v2), None);
    let cps = w.checkpoints_of(&[&first, &second]);
    let refs: Vec<(&str, &str)> = cps
        .iter()
        .map(|c| (c.root_id.as_str(), c.strategy_ref.as_str()))
        .collect();
    let (a, b) = (first.id.to_string(), second.id.to_string());
    assert_eq!(
        refs,
        vec![
            (a.as_str(), v1.strategy_ref.as_str()),
            (b.as_str(), v2.strategy_ref.as_str())
        ]
    );
    assert_eq!(
        root_strategy_ref(&w.store, &first)
            .expect("read")
            .and_then(|s| s.candidate),
        Some("raise-write-size".into())
    );
}

/// 承認済みの戦略の無い案件の root（`strategy` なしで起票）は strategy root でなく、checkpoint は出ない。行の JSON に
/// 欄 `strategy` は無い（base と同じ形）。
#[test]
fn goal_loop_strategy_root_controller_root_without_strategy_has_no_checkpoint() {
    let w = World::new();
    let (root, json) = w.launch("outcome:o1:1", None, None);
    let value: serde_json::Value = serde_json::from_str(&json).expect("meta json");
    assert!(value.get("strategy").is_none(), "{json}");
    assert_eq!(root_strategy_ref(&w.store, &root).expect("read"), None);
    assert!(w.checkpoints_of(&[&root]).is_empty());
}

/// 欄 `strategy` の無い古い行（base の `LaunchRootMeta` の形）は戦略なしとして読む（行は今までどおり読め、checkpoint は
/// 出ない）。読めない行も戦略なし。
#[test]
fn goal_loop_strategy_root_old_meta_row_without_field_reads_as_no_strategy() {
    let w = World::new();
    let old = r#"{"root_key":"outcome:o1:1","outcome_ids":["o1"],"continues_root_ids":[],"outcome_specs":{}}"#;
    let meta: LaunchRootMeta = serde_json::from_str(old).expect("old row still reads");
    assert_eq!(meta.strategy, None);
    assert_eq!(meta.outcome_ids, vec!["o1".to_string()]);
    let (root, _) = w.launch("outcome:o1:1", None, Some(old));
    assert_eq!(root_strategy_ref(&w.store, &root).expect("read"), None);
    assert!(w.checkpoints_of(&[&root]).is_empty());

    let (broken, _) = w.launch("outcome:o1:2", None, Some("{not json"));
    assert_eq!(root_strategy_ref(&w.store, &broken).expect("read"), None);
    assert!(w.checkpoints_of(&[&broken]).is_empty());
}

/// CoS が `strategy` 付きで起票した root（`cos_operations` の行。D1.1）は今までどおり strategy root（冪等キーの行は無い）。
#[test]
fn goal_loop_strategy_root_cos_root_still_reads_cos_operations() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (store, row) = strategy_root(dir.path());
    let task = store
        .get(row.id.parse().expect("id"))
        .expect("get")
        .expect("task");
    let sref = root_strategy_ref(&store, &task)
        .expect("read")
        .expect("cos strategy root");
    assert_eq!(
        (sref.task_id.as_str(), sref.name.as_str()),
        ("S", "strategy/s1/v1.json")
    );
    let cps = checkpoints(
        &store,
        &roots(dir.path()),
        std::slice::from_ref(&row),
        &[],
        &pc::CheckpointSettings::default(),
        &OutcomeReachTimes::default(),
        &mut |_| Ok(0),
    )
    .expect("checkpoints");
    assert_eq!(cps.len(), 1);
    assert_eq!(cps[0].strategy_ref, "artifact:S/strategy/s1/v1.json");
}
