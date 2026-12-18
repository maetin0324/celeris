//! pivot-fix6 の再現。計画の承認と戦略文書の承認を混同せず、文書を名指せない要求は開かない。
//! 既存試験は worker の文書検査だけで、planner / human の計画による同じ key の先取りを通さない。
use super::*;
use crate::dispatcher::tests::tree::{approve_root_plan, leaf, stage, v3_plan};

fn plan_with_free_question() -> String {
    let mut plan: Value = serde_json::from_str(&v3_plan(
        vec![stage("s1", false)],
        vec![leaf("doc", "s1", &[]), leaf("after", "s1", &["doc"])],
    ))
    .unwrap();
    plan["decisions"] = json!([{
        "key": "strategy-approve-v2", "question": "次の戦略で進めてよいですか。",
        "options": [{"key": "approve", "label": "進める"}, {"key": "reject", "label": "戻す"}],
        "recommended": "approve", "cost_of_reversal": "high", "needed_before": ["after"]
    }]);
    plan.to_string()
}

fn assert_no_unbound_approval(setup: &Setup) {
    let rows = rows_with_key(setup, "strategy-approve-v2");
    for row in rows {
        assert!(
            strategy::approval_subject(&row.request.question).is_some(),
            "unbound approval: origin={:?} run={:?} question={:?}",
            row.request.raised_by.origin,
            row.request.raised_by.run_id,
            row.request.question
        );
    }
}

/// (a) planner が自由な問いの /3 計画を出しても、文書無しの戦略承認は開かない。
#[tokio::test]
async fn v2_question_planner_plan_must_not_open_unbound_approval() {
    let setup = setup_with(compound_task);
    let (setup, written, mut d) =
        run_v2_writers_in(setup, Some(plan_with_free_question()), &[]).await;
    d.abort_all_runs();
    assert!(written.is_empty());
    assert!(
        !setup
            .store
            .events_for(setup.v2_task.id)
            .unwrap()
            .iter()
            .any(
                |(_, e)| matches!(e, Event::ArtifactProduced { artifact, .. }
            if artifact.name == strategy::artifact_name(SID, 2))
            )
    );
    if setup
        .store
        .execution_plan_active(setup.v2_task.id)
        .unwrap()
        .is_none()
    {
        assert!(
            setup
                .store
                .events_for(setup.v2_task.id)
                .unwrap()
                .iter()
                .any(|(_, e)| matches!(e, Event::DecisionRequested { decision }
                if decision.kind == DecisionKind::PlanInvalid))
        );
    }
    assert_no_unbound_approval(&setup);
}

/// (a) 人の計画の採用も同じ契約。拒否なら決定は無く、採用なら文書を名指す。
#[test]
fn v2_question_human_plan_must_not_open_unbound_approval() {
    let setup = setup_with(compound_task);
    let d = tree_dispatcher(
        &setup.store,
        Arc::new(V2Writer {
            plan: None,
            templates: vec![],
            written: StdMutex::new(vec![]),
        }),
    );
    let adopted = task_ops::execution::adopt_human_plan(
        &setup.store,
        setup.v2_task.id,
        serde_json::from_str(&plan_with_free_question()).unwrap(),
        d.config.execution.limits,
        "human:test",
        OffsetDateTime::now_utc(),
    );
    if let Err(error) = &adopted {
        assert!(error.to_string().contains("strategy-approve-v2"), "{error}");
    }
    eprintln!("human plan adopted={}", adopted.is_ok());
    assert_no_unbound_approval(&setup);
}

/// (b) 計画の先取りの後でも、記録済みの文書を指す worker の要求を key の衝突で失わない。
/// 計画を拒む修正なら先取り自体が起きない。採用する修正なら worker の正規の承認が成立する必要がある。
#[tokio::test]
async fn v2_question_plan_key_must_not_shadow_valid_worker_request() {
    let setup = setup_with(compound_task);
    let (setup, _, mut d) =
        run_v2_writers_in(setup, Some(plan_with_free_question()), &[RejectedBy::List]).await;
    if setup
        .store
        .execution_plan_active(setup.v2_task.id)
        .unwrap()
        .is_none()
    {
        d.abort_all_runs();
        assert!(rows_with_key(&setup, "strategy-approve-v2").is_empty());
        assert!(
            setup
                .store
                .events_for(setup.v2_task.id)
                .unwrap()
                .iter()
                .any(|(_, e)| matches!(e, Event::DecisionRequested { decision }
                if decision.kind == DecisionKind::PlanInvalid))
        );
        return;
    }
    approve_root_plan(&setup.store, setup.v2_task.id);
    run_until_quiet(&mut d, &setup.store).await;
    d.abort_all_runs();
    let events = setup.store.events_for(setup.v2_task.id).unwrap();
    let artifacts: Vec<_> = events
        .iter()
        .filter_map(|(_, e)| match e {
            Event::ArtifactProduced { artifact, .. }
                if artifact.name == strategy::artifact_name(SID, 2) =>
            {
                Some(artifact)
            }
            _ => None,
        })
        .collect();
    assert_eq!(artifacts.len(), 1, "the worker recorded valid v2");
    let expected = strategy::approval_question(SID, 2, &artifacts[0].sha256);
    let rows = setup.store.decisions_list(Some(setup.v2_task.id)).unwrap();
    eprintln!("decisions={rows:?}");
    assert!(
        rows.iter().any(|r| r.key == "strategy-approve-v2"
            && r.request.question == expected
            && strategy::approval_request(&task_core::decision::DecisionRecord::from_row(r))
                .is_some()),
        "valid worker approval was lost after the plan occupied its key"
    );
    assert_no_unbound_approval(&setup);
}

/// (c) 文書未記録の worker 要求は returned になり、戦略承認も rejected の決定も開かない。
/// `work_unit_checkpoint_site` は worktree の計画で repo facts の probe を blocking pool に起こすので、tokio の runtime の中で呼ぶ。
#[tokio::test]
async fn v2_question_worker_without_recorded_document_is_returned() {
    let setup = setup();
    let d = tree_dispatcher(
        &setup.store,
        Arc::new(V2Writer {
            plan: None,
            templates: vec![],
            written: StdMutex::new(vec![]),
        }),
    );
    let dir = d.work_unit_checkpoint_site(&setup.v2_task, None).0.unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let mut spec =
        serde_json::from_str::<Value>(&plan_with_free_question()).unwrap()["decisions"][0].clone();
    spec["question"] = json!(strategy::approval_question(SID, 2, &"a".repeat(64)));
    spec["needed_before"] = json!(["self"]);
    std::fs::write(
        dir.join("result.json"),
        json!({"decisions": [spec]}).to_string(),
    )
    .unwrap();
    let batch = d
        .worker_decisions(&setup.v2_task, None, "missing-doc-run")
        .unwrap()
        .unwrap();
    assert_eq!(batch.returned.len(), 1, "{:?}", batch.returned);
    assert!(
        batch.returned[0].contains("ArtifactProduced"),
        "{:?}",
        batch.returned
    );
    assert!(
        !batch
            .events
            .iter()
            .any(|e| matches!(e, Event::DecisionRequested { .. }))
    );
    assert_eq!(batch.count, 0);
    assert!(rows_with_key(&setup, "strategy-approve-v2").is_empty());
}
