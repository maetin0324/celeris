//! ADR-0079 付記（2026-12-08）: open の決定の `needed_before` に挙がった unit は、決定の出どころを問わず、状態を
//! 書き直す経路（人・CoS の replan、段の途中確認の continue、依存の解決）の後も `ready`・`running` にならない。
//! 本番（task 01M985CY47M9DDTT43VJNZPJYG、2026-12-08）では、worker が出した決定の待ちを人・CoS の PUT の replan が
//! `blocked(decision)` → `pending` に戻し、段の continue の後の昇格（`dependency_ready`）が決定を見ずに `ready` にして
//! dispatch した。既存の試験（`worker_declared_decisions` など）は replan を挟まないので、これを検出できない。
//! 人の replan は `PUT /tasks/{id}/execution-plan` と同じ `task_ops::execution::replan`（origin human）を呼ぶ（CoS の
//! PUT も同じ `plan_replan` を通り、同じ行と event を書く）。偽のアダプタと一時ディレクトリだけで、実 LLM・外部ネットワークに出ない。
//! 判定は落ち着いた後の行と event だけを見る（時刻を比べない）。

use super::*;

/// 人の replan（`PUT` の本体と同じ関数、origin human）。
fn human_replan(store: &Arc<SqliteStore>, root_id: TaskId, plan: String) {
    let spec: task_core::ExecutionPlanSpec = serde_json::from_str(&plan).unwrap();
    task_ops::execution::replan(
        store.as_ref(),
        root_id,
        spec,
        "replan (human PUT)".to_string(),
        task_core::PlanOrigin::Human,
        None,
        super::super::tree::tree_limits(),
        OffsetDateTime::now_utc(),
    )
    .unwrap_or_else(|e| panic!("human replan: {e}"));
}

/// unit `key` が決定で止まったままで、worker の run が `runs` 本しか起きていない（replan は行の `runs` を 0 に
/// 戻すので、アダプタが受けた run の文脈で数える）。`ready`・`running` への遷移が replan の後に無いことも見る。
fn assert_still_held(
    adapter: &DecisionAdapter,
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
    runs: usize,
    replanned_at: u64,
) {
    let units = store.work_units_for(root_id).unwrap();
    assert!(
        blocked_by_decision(&units, key),
        "{key}: {:?}",
        unit(&units, key)
    );
    assert_eq!(adapter.work_unit_contexts(key).len(), runs, "{key} runs");
    let id = unit(&units, key).id.clone();
    let woke: Vec<String> = store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .filter(|(seq, _)| *seq > replanned_at)
        .filter_map(|(_, e)| match e {
            Event::WorkUnitTransitioned {
                work_unit_id,
                to,
                reason,
                ..
            } if work_unit_id == id
                && matches!(
                    to,
                    task_core::WorkUnitStatus::Ready | task_core::WorkUnitStatus::Running
                ) =>
            {
                Some(format!("{to:?}:{reason}"))
            }
            _ => None,
        })
        .collect();
    assert!(woke.is_empty(), "{key} woke up after the replan: {woke:?}");
}

fn last_seq(store: &Arc<SqliteStore>, root_id: TaskId) -> u64 {
    store
        .events_for(root_id)
        .unwrap()
        .last()
        .map(|(s, _)| *s)
        .unwrap_or(0)
}

/// (a) 段 s1（`review: human`）の leaf x の worker が決定 w（`needed_before: ["y"]`、y は段 s2 の leaf）を出す。途中確認
/// の待ちの間に人が replan（leaf z を足す。w は計画に載せない）し、continue と答える。y は止まったまま走らず、関係の
/// 無い z は走って done になる。
#[tokio::test]
async fn needed_before_hold_stage_continue() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let stages = || vec![stage("s1", true), stage("s2", false)];
    let v1 = v3_plan(stages(), vec![leaf("x", "s1", &[]), leaf("y", "s2", &[])]);
    let adapter = Arc::new(
        DecisionAdapter::new(vec![v1])
            .declaring("x", serde_json::json!([decision_spec("w", &["y"])])),
    );
    let mut d = tree_dispatcher(&store, adapter.clone());
    quiet_then_approve(&mut d, &store, root_id, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "x").status, task_core::WorkUnitStatus::Done);
    assert!(blocked_by_decision(&units, "y"), "{units:?}");
    let stored = store.get(root_id).unwrap().unwrap();
    let events = store.events_for(root_id).unwrap();
    assert!(
        task_ops::phase_gate::is_awaiting_human(&stored, &events),
        "{events:?}"
    );

    let v2 = v3_plan(
        stages(),
        vec![
            leaf("x", "s1", &[]),
            leaf("y", "s2", &[]),
            leaf("z", "s2", &[]),
        ],
    );
    human_replan(&store, root_id, v2);
    let replanned_at = last_seq(&store, root_id);
    task_ops::phase_gate::phase_gate(
        store.as_ref(),
        root_id,
        task_ops::phase_gate::PhaseGateAction::Continue,
        None,
        "human:test",
    )
    .unwrap();
    run_until_quiet(&mut d, &store, 1500).await;

    assert_still_held(&adapter, &store, root_id, "y", 0, replanned_at);
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "z").status, task_core::WorkUnitStatus::Done);
    assert_eq!(
        decision(&store, root_id, "w").status,
        task_core::DecisionStatus::Open
    );
    assert_replay_is_clean(&store);
}

/// (b) 段 s1 の leaf x の worker が決定 w（`needed_before: ["y"]`）を出し、段 s2 の y は止まる。人が replan で
/// 段 s2 に leaf y0 を足して y を y0 に依存させ、w を計画の `decisions` に載せる（y の `needs_decisions` に w が入る）。
/// y0 が done になった後（依存の解決）も y は走らない。
#[tokio::test]
async fn needed_before_hold_dependency_ready() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let stages = || vec![stage("s1", false), stage("s2", false)];
    let v1 = v3_plan(stages(), vec![leaf("x", "s1", &[]), leaf("y", "s2", &[])]);
    let adapter = Arc::new(
        DecisionAdapter::new(vec![v1])
            .declaring("x", serde_json::json!([decision_spec("w", &["y"])])),
    );
    let mut d = tree_dispatcher(&store, adapter.clone());
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "x").status, task_core::WorkUnitStatus::Done);
    assert!(blocked_by_decision(&units, "y"), "{units:?}");

    let v2 = with_decisions(
        v3_plan(
            stages(),
            vec![
                leaf("x", "s1", &[]),
                leaf("y0", "s2", &[]),
                leaf("y", "s2", &["y0"]),
            ],
        ),
        vec![decision_spec("w", &["y"])],
    );
    human_replan(&store, root_id, v2);
    let replanned_at = last_seq(&store, root_id);
    run_until_quiet(&mut d, &store, 1500).await;

    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "y0").status, task_core::WorkUnitStatus::Done);
    assert_eq!(unit(&units, "y").needs_decisions, vec!["w".to_string()]);
    assert_still_held(&adapter, &store, root_id, "y", 0, replanned_at);
    assert_eq!(
        store.decisions_list(Some(root_id)).unwrap().len(),
        1,
        "the plan does not raise w again"
    );
    assert_replay_is_clean(&store);
}

/// 本番の形: 段 s1 の leaf y の worker が自分の key を `needed_before` に書いた決定 w を出して止まる（self）。人が
/// replan（leaf z を足し、w を計画の `decisions` に載せる）する。replan は y を止めたまま残す。
async fn self_decision_then_human_replan() -> (
    tempfile::TempDir,
    Arc<DecisionAdapter>,
    Arc<SqliteStore>,
    TaskId,
    Dispatcher,
    u64,
) {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let v1 = v3_plan(vec![stage("s1", false)], vec![leaf("y", "s1", &[])]);
    let adapter = Arc::new(
        DecisionAdapter::new(vec![v1])
            .declaring("y", serde_json::json!([decision_spec("w", &["y"])])),
    );
    let mut d = tree_dispatcher(&store, adapter.clone());
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "y"), "{units:?}");
    assert_eq!(adapter.work_unit_contexts("y").len(), 1);
    let w = decision(&store, root_id, "w");
    assert_eq!(
        w.request.raised_by.origin,
        task_core::DecisionOrigin::Worker
    );

    let v2 = with_decisions(
        v3_plan(
            vec![stage("s1", false)],
            vec![leaf("y", "s1", &[]), leaf("z", "s1", &[])],
        ),
        vec![decision_spec("w", &["y"])],
    );
    human_replan(&store, root_id, v2);
    let replanned_at = last_seq(&store, root_id);
    run_until_quiet(&mut d, &store, 1500).await;
    (dir, adapter, store, root_id, d, replanned_at)
}

/// (c) 本番の形（決定の `needed_before` が出した unit 自身、人の replan が `blocked` → `pending` に戻した）を再現する。
/// replan の後も y は走らず、関係の無い z は done になる。
#[tokio::test]
async fn needed_before_hold_after_human_replan() {
    let (_dir, adapter, store, root_id, _d, replanned_at) = self_decision_then_human_replan().await;
    assert_still_held(&adapter, &store, root_id, "y", 1, replanned_at);
    // 人の replan は版の event の前に y を `ready` に戻し（止めは版の event の後にしか積めない）、dispatch の前の止め直し
    // （`decision::hold::ready_holds`）が `blocked(decision)` に戻す。
    let reasons = unit_reasons(&store.events_for(root_id).unwrap(), "y");
    assert_eq!(
        reasons.iter().rev().take(2).cloned().collect::<Vec<_>>(),
        vec!["decision".to_string(), "replan v2".to_string()],
        "{reasons:?}"
    );
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "z").status, task_core::WorkUnitStatus::Done);
    assert_eq!(
        decision(&store, root_id, "w").status,
        task_core::DecisionStatus::Open
    );
    assert_replay_is_clean(&store);
}

/// (d) (c) の後に w に答えると、y が `ready` になって dispatch され、答えが run の前置き（「人の決定」節）に入る。
#[tokio::test]
async fn needed_before_hold_answer_releases() {
    let (_dir, adapter, store, root_id, mut d, _) = self_decision_then_human_replan().await;
    let w = decision(&store, root_id, "w");
    let outcome = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["y".to_string()]);
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "y").status, task_core::WorkUnitStatus::Done);
    let contexts = adapter.work_unit_contexts("y");
    assert_eq!(
        contexts.len(),
        2,
        "the first run and the run after the answer"
    );
    assert_eq!(
        contexts[1].human_decisions,
        vec!["- w question w: manual entry（推奨と異なる）".to_string()]
    );
    let events = store.events_for(root_id).unwrap();
    assert!(
        unit_reasons(&events, "y").contains(&"decision_answered".to_string()),
        "{:?}",
        unit_reasons(&events, "y")
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    assert_replay_is_clean(&store);
}
