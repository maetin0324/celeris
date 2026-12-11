//! ADR-0079 付記（2026-12-10）1. の原則: writer は、判定にも書く行の元にも、自分の書き込みの IMMEDIATE transaction の外で読んだ
//! unit の行を使わない。`update_work_unit_tx` は id だけで行全体を書くので、外で読んだ行を書くと、読みと書きの間に別の writer が
//! 書いた状態（API の replan の `superseded`・持ち越しなど）を古い行で上書きする（契機の「古い行の書き戻し」）。
//!
//! 守る不変条件: 外で組んだ行を書く writer（(a) `credential_resume::requeue_work_unit`、(b) dispatch gate の
//! `promote_newly_ready`、(c) 回答の再開、(d) `finish_phase_integration` の昇格、(e) `add_integration_repair`）が unit を読んだ
//! 後・書き込みの transaction の前に、API の経路（人の replan。`PUT /tasks/{id}/execution-plan` と同じ
//! `task_ops::execution::replan`、origin human）がその unit の行を変えても、writer の書き込みの後もその変更が残り、writer の
//! 遷移は書かれず、replay（`task_ops::replay`）は DB と同じ状態を出す。(f) `task_ops::external_deps::settle_external` の同じ
//! 試験は、試験専用の hook が crate の中でしか見えないので `crates/task-ops/src/external_deps_tests.rs` に置く。
//!
//! 既存の試験で検出できない理由: `needed_before_hold_race.rs`・`needed_before_hold_tick_race.rs` の hook の試験は、読みと書きの
//! 間に決定の行（`DecisionRequested`）だけを足し、unit の行には触れない（その doc のとおり、replan を入れると古い行の書き戻しが
//! 混ざるので外した）。`needed_before_hold_writers.rs`・`needed_before_hold.rs` の writer の試験は、writer の読みから書き込みまでの
//! 間に他の writer を入れない。外で読んだ行をそのまま書く形（今の形）でも、それらは全て通る。ここは writer の試験専用の hook
//! （読みの後・書き込みの transaction の前に 1 回だけ呼ぶ。(a)〜(c) は既存の `BEFORE_REQUEUE_WRITE`・`BEFORE_PROMOTE_WRITE`・
//! `BEFORE_ANSWER_RESUME_WRITE`、(d)・(e) は `phase_integration.rs` の `BEFORE_INTEGRATION_PROMOTE_WRITE`・
//! `BEFORE_INTEGRATION_REPAIR_WRITE`）の中で replan を commit し、別の thread（API）の書き込みが読みと書きの間に入る順を、
//! sleep・壁時計に頼らずに 1 thread で決定的に作る。
//!
//! 偽のアダプタと一時ディレクトリだけで、実 LLM・外部ネットワークに出ない（run の完了を待つ `run_until_quiet` の 20ms の
//! 譲りは判定に使わない）。

use super::needed_before_hold::{adopt_v1, last_seq, transitions_after, unit_status};
use super::*;
use crate::credential_resume::{
    BEFORE_REQUEUE_WRITE, CredentialResumer, CredentialVerifier, FileSecretSource, VerifyOutcome,
};
use crate::dispatcher::CredentialGate;
use crate::dispatcher::phase_integration::{
    BEFORE_INTEGRATION_PROMOTE_WRITE, BEFORE_INTEGRATION_REPAIR_WRITE,
};
use crate::dispatcher::work_units::{BEFORE_ANSWER_RESUME_WRITE, BEFORE_PROMOTE_WRITE};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use task_core::WorkUnitStatus::{Blocked, Done, Pending, Running, Superseded};

type WriteHook = std::thread::LocalKey<RefCell<Option<Box<dyn FnOnce()>>>>;

/// 遷移の形（`from`・`to`・理由）。
type Move = (task_core::WorkUnitStatus, task_core::WorkUnitStatus, String);

fn moves_after(store: &Arc<SqliteStore>, root_id: TaskId, key: &str, after: u64) -> Vec<Move> {
    transitions_after(store, root_id, key, after)
        .into_iter()
        .map(|(_, from, to, reason)| (from, to, reason))
        .collect()
}

/// 人の replan（`PUT /tasks/{id}/execution-plan` の本体と同じ関数、origin human）。外した key を返す。
fn human_replan(store: &Arc<SqliteStore>, root_id: TaskId, plan: String) -> Vec<String> {
    let spec: task_core::ExecutionPlanSpec = serde_json::from_str(&plan).unwrap();
    let (_, diff) = task_ops::execution::replan(
        store.as_ref(),
        root_id,
        spec,
        "replan (human PUT)".to_string(),
        task_core::PlanOrigin::Human,
        None,
        super::super::tree::tree_limits(),
        OffsetDateTime::now_utc(),
        None,
    )
    .unwrap_or_else(|e| panic!("human replan in the hook: {e}"));
    diff.removed
}

/// `hook` に、unit `key` の状態が `expect`（writer がまだ書いていない）であることを確かめてから、人の replan（計画 `plan`）を
/// commit する処理を入れる。replan が外した key を確かめる（`removed`）。hook が走ったかを返す旗を返す。
fn replan_in(
    hook: &'static WriteHook,
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    (key, expect): (&'static str, task_core::WorkUnitStatus),
    plan: String,
    removed: &'static [&'static str],
) -> Arc<AtomicBool> {
    let replanned = Arc::new(AtomicBool::new(false));
    let (store, flag) = (store.clone(), replanned.clone());
    hook.with(|h| {
        *h.borrow_mut() = Some(Box::new(move || {
            assert_eq!(
                unit_status(&store, root_id, key),
                Some(expect),
                "the hook runs after the writer's read and before its write"
            );
            let dropped = human_replan(&store, root_id, plan);
            assert_eq!(dropped, removed, "the replan in the hook drops {removed:?}");
            flag.store(true, AtomicOrdering::SeqCst);
        }));
    });
    replanned
}

/// writer の書き込みの後: unit `key` は replan が書いた `superseded` のまま（writer の古い行で上書きされない）で、`after` より後の
/// `key` の遷移は replan の遷移（`from` → `superseded`、理由 `replan v2`）だけ（writer の遷移が無い）。replay は DB と同じ状態を
/// 出す。
fn assert_replan_survives_writer(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
    after: u64,
    from: task_core::WorkUnitStatus,
) {
    let moves = moves_after(store, root_id, key, after);
    assert_eq!(
        unit_status(store, root_id, key),
        Some(Superseded),
        "{key} stays superseded by the replan committed between the writer's read and its write: {moves:?}"
    );
    assert_eq!(
        moves,
        vec![(from, Superseded, "replan v2".to_string())],
        "the writer writes no transition for {key} over the replan"
    );
    assert_replay_is_clean(store);
}

/// 検証を常に通す（秘密の値は見ない）。
struct AlwaysValid;

impl CredentialVerifier for AlwaysValid {
    fn verify(&self, _secret_id: &str, _value: &str) -> VerifyOutcome {
        VerifyOutcome::Valid
    }
}

/// (a) 3. の表の 2（`credential_resume::requeue_work_unit`。credential の thread）: y が credential の登録を待つ
/// （`blocked(waiting_for_auth)`）。秘密が保存され、`CredentialResumer::process`（credential の thread の入口）が y を再開する。
/// `requeue_work_unit` が y を transaction の外で読んで戻す行（`ready`）を組んだ後・書き込みの transaction の前（hook の中）に、
/// 人の replan が y を計画から外して `superseded` にする。再開の書き込みの後も y は `superseded` のままで、再開の遷移
/// （`blocked` → `ready`、理由 `credential_resumed`）は書かれない。
#[tokio::test]
async fn needed_before_hold_race_credential_resume_stale() {
    const SECRET: &str = "jev_api_key";
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    adopt_v1(
        &store,
        root_id,
        v3_plan(
            vec![stage("s1", false)],
            vec![leaf("x", "s1", &[]), leaf("y", "s1", &[])],
        ),
    );
    let mut d = tree_dispatcher(&store, Arc::new(DecisionAdapter::new(Vec::new())));
    let task = store.get(root_id).unwrap().unwrap();
    let units = store.work_units_for(root_id).unwrap();
    d.enter_credential_wait(
        &task,
        Some(unit(&units, "y")),
        &CredentialGate {
            secret_id: SECRET.into(),
            provider: "jev".into(),
            purpose: "Jev で依頼を分類する".into(),
        },
    )
    .unwrap();
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(
        (unit(&units, "y").status, unit(&units, "y").blocked_reason),
        (
            Blocked,
            Some(task_core::WorkUnitBlockedReason::WaitingForAuth)
        )
    );
    assert_replay_is_clean(&store);

    // requeue_work_unit の読みの後・書き込みの transaction の前に、別の thread（API）が人の replan を commit した形を作る。
    let v2 = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("x", "s1", &[]), leaf("z", "s1", &[])],
    );
    let replanned = replan_in(
        &BEFORE_REQUEUE_WRITE,
        &store,
        root_id,
        ("y", Blocked),
        v2,
        &["y"],
    );
    std::fs::write(dir.path().join(SECRET), "sk-test\n").unwrap();
    let resumer = CredentialResumer::new(
        store.clone(),
        Arc::new(FileSecretSource {
            dir: dir.path().to_path_buf(),
        }),
        Arc::new(OffsetDateTime::now_utc),
    )
    .with_verifier("jev", Arc::new(AlwaysValid));
    let before = last_seq(&store, root_id);
    let report = resumer.process().unwrap();
    assert!(
        replanned.load(AtomicOrdering::SeqCst),
        "the hook between requeue_work_unit's read and its write replanned y away: {report:?}"
    );
    assert_replan_survives_writer(&store, root_id, "y", before, Blocked);
}

/// (b) 3. の表の 7（dispatch gate の `promote_newly_ready`）: 段 s1（人の途中確認）の leaf x が done で、段 s2 の leaf y は
/// `pending` のまま人の continue を待つ。人が continue した後の最初の dispatch gate（`Dispatcher::wu_dispatch_gate`）が y を
/// 上げる。`promote_newly_ready` が昇格の行（`hold::promotions`）を transaction の外で読んで組んだ後・書く前（hook の中）に、
/// 人の replan が y を計画から外して `superseded` にする。昇格の書き込みの後も y は `superseded` のままで、昇格の遷移
/// （`pending` → `ready`、理由 `dependency_ready`）は書かれない。
#[tokio::test]
async fn needed_before_hold_race_promote_stale() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    adopt_v1(
        &store,
        root_id,
        v3_plan(
            vec![stage("s1", true), stage("s2", false)],
            vec![leaf("x", "s1", &[]), leaf("y", "s2", &[])],
        ),
    );
    let mut d = tree_dispatcher(&store, Arc::new(DecisionAdapter::new(Vec::new())));
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "x").status, Done);
    assert_eq!(unit(&units, "y").status, Pending, "{units:?}");
    task_ops::phase_gate::phase_gate(
        store.as_ref(),
        root_id,
        task_ops::phase_gate::PhaseGateAction::Continue,
        None,
        "human:test",
    )
    .unwrap();
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(Pending),
        "the continue itself does not promote y; the dispatch gate does"
    );
    assert_replay_is_clean(&store);

    // promote_newly_ready の読みの後・書く前に、別の thread（API）が人の replan を commit した形を作る。
    let v2 = v3_plan(
        vec![stage("s1", true), stage("s2", false)],
        vec![leaf("x", "s1", &[]), leaf("z", "s2", &[])],
    );
    let replanned = replan_in(
        &BEFORE_PROMOTE_WRITE,
        &store,
        root_id,
        ("y", Pending),
        v2,
        &["y"],
    );
    let before = last_seq(&store, root_id);
    let gate = d.wu_dispatch_gate(root_id).unwrap();
    assert!(
        replanned.load(AtomicOrdering::SeqCst),
        "the hook between promote_newly_ready's read and its write replanned y away"
    );
    assert_replan_survives_writer(&store, root_id, "y", before, Pending);
    assert!(
        !matches!(&gate, WuDispatchGate::RunWorkUnit(u) if u.key == "y"),
        "the dispatch gate does not hand the superseded y to a run"
    );
}

/// (c) 3. の表の 9（質問への回答の再開。dispatch gate の `resume_after_answer` → `hold::write_transitions`）: 段 s1 の leaf y（x の
/// 後）の run が質問で終わり、y は `blocked(question)`、root は `blocked`。人が質問に答えた（`task_ops::gate::answer`）後の
/// dispatch gate が y を再開する。再開の行を transaction の外で読んだ y から組んだ後・書き込みの transaction の前（hook の中）に、
/// 人の replan が y を計画から外して `superseded` にする。再開の書き込みの後も y は `superseded` のままで、回答の遷移
/// （`blocked` → `ready`、理由 `answer`）は書かれない。
#[tokio::test]
async fn needed_before_hold_race_answer_resume_stale() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    adopt_v1(
        &store,
        root_id,
        v3_plan(
            vec![stage("s1", false)],
            vec![leaf("x", "s1", &[]), leaf("y", "s1", &["x"])],
        ),
    );
    let adapter =
        Arc::new(DecisionAdapter::new(Vec::new()).asking("y", "Which dataset should y use?"));
    let mut d = tree_dispatcher(&store, adapter);
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "x").status, Done);
    assert_eq!(
        (unit(&units, "y").status, unit(&units, "y").blocked_reason),
        (Blocked, Some(task_core::WorkUnitBlockedReason::Question)),
        "{units:?}"
    );
    task_ops::gate::answer(
        store.as_ref(),
        root_id,
        "use dataset A".to_string(),
        "human",
        Some(Status::Blocked),
    )
    .unwrap_or_else(|e| panic!("answer the question: {e}"));
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Ready);
    assert_replay_is_clean(&store);

    // 回答の再開の読みの後・書く前に、別の thread（API）が人の replan を commit した形を作る。
    let v2 = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("x", "s1", &[]), leaf("z", "s1", &["x"])],
    );
    let replanned = replan_in(
        &BEFORE_ANSWER_RESUME_WRITE,
        &store,
        root_id,
        ("y", Blocked),
        v2,
        &["y"],
    );
    let before = last_seq(&store, root_id);
    let gate = d.wu_dispatch_gate(root_id).unwrap();
    assert!(
        replanned.load(AtomicOrdering::SeqCst),
        "the hook between the answer resume's read and its write replanned y away"
    );
    assert_replan_survives_writer(&store, root_id, "y", before, Blocked);
    assert!(
        !matches!(&gate, WuDispatchGate::RunWorkUnit(u) if u.key == "y"),
        "the dispatch gate does not hand the superseded y to a run"
    );
}

/// 人の計画 v1（段 s1 の leaf x と、`s2` の unit `s2_units`）を採用し、x を run 無しで done にし、段 s1 の統合 WU を `running`
/// にして統合の保持者の lease を取る（task は `running`）。`(store, root_id, 統合 WU の行)` を返す。
fn integrating_s1(
    dir: &std::path::Path,
    s2_units: Vec<serde_json::Value>,
) -> (Arc<SqliteStore>, TaskId, task_core::WorkUnitRow) {
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir);
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let mut units = vec![leaf("x", "s1", &[])];
    units.extend(s2_units);
    adopt_v1(
        &store,
        root_id,
        v3_plan(vec![stage("s1", false), stage("s2", false)], units),
    );
    let ev = |u: &task_core::WorkUnitRow, from, to, reason: &str| Event::WorkUnitTransitioned {
        work_unit_id: u.id.clone(),
        key: u.key.clone(),
        from,
        to,
        reason: reason.to_string(),
        run_id: None,
    };
    let units = store.work_units_for(root_id).unwrap();
    let x = unit(&units, "x").clone();
    let mut done = x.clone();
    done.status = Done;
    done.runs = 1;
    store
        .work_units_apply(
            root_id,
            Vec::new(),
            vec![done],
            vec![
                ev(&x, x.status, Running, "dispatch"),
                ev(&x, Running, Done, "done"),
            ],
        )
        .unwrap();
    let integ = store
        .work_units_for(root_id)
        .unwrap()
        .into_iter()
        .find(|u| u.kind == task_core::WorkUnitKind::Integrate && u.phase.as_deref() == Some("s1"))
        .unwrap_or_else(|| panic!("no integration unit of s1"));
    let mut running = integ.clone();
    running.status = Running;
    store
        .work_units_apply(
            root_id,
            Vec::new(),
            vec![running.clone()],
            vec![ev(&integ, integ.status, Running, "integrate")],
        )
        .unwrap();
    assert!(
        store
            .acquire_lease(
                root_id,
                &format!("phase:{}:s1:test", integ.plan_id),
                Duration::from_secs(600)
            )
            .unwrap()
    );
    (store, root_id, running)
}

/// (d) 3. の表の 8（`finish_phase_integration` の昇格）: 段 s1 の leaf x が done で、s1 の統合 WU が走っている。統合が衝突なし・
/// 検査の合格で終わり、`Dispatcher::on_integration_finished`（統合の結果の取り込みの入口）→ `finish_phase_integration` が統合 WU の
/// done と、段の障壁が外れた s2 の leaf y の昇格（`hold::promotions`）を transaction の外で読んだ行から組む。その後・書き込みの
/// transaction の前（hook の中）に、人の replan が y を計画から外して `superseded` にする。統合の書き込みの後も y は
/// `superseded` のままで、昇格の遷移（`pending` → `ready`、理由 `dependency_ready`）は書かれない。
#[tokio::test]
async fn needed_before_hold_race_integration_promote_stale() {
    let dir = tempfile::tempdir().unwrap();
    let (store, root_id, integ) = integrating_s1(dir.path(), vec![leaf("y", "s2", &[])]);
    assert_eq!(unit_status(&store, root_id, "y"), Some(Pending));
    assert_replay_is_clean(&store);
    let mut d = tree_dispatcher(&store, Arc::new(DecisionAdapter::new(Vec::new())));

    // finish_phase_integration の読みの後・書き込みの transaction の前に、別の thread（API）が人の replan を commit した形を作る。
    let v2 = v3_plan(
        vec![stage("s1", false), stage("s2", false)],
        vec![leaf("x", "s1", &[]), leaf("z", "s2", &[])],
    );
    let replanned = replan_in(
        &BEFORE_INTEGRATION_PROMOTE_WRITE,
        &store,
        root_id,
        ("y", Pending),
        v2,
        &["y"],
    );
    let before = last_seq(&store, root_id);
    d.on_integration_finished(root_id, &integ.id, Ok(IntegrationRun::default()))
        .unwrap();
    assert!(
        replanned.load(AtomicOrdering::SeqCst),
        "the hook between finish_phase_integration's read and its write replanned y away"
    );
    assert_replan_survives_writer(&store, root_id, "y", before, Pending);
}

/// (e) 3. の表の 5（`Dispatcher::add_integration_repair`。統合 WU の書き換えと repair の行）: 段 s1 の leaf x が done で、s1 の
/// 統合 WU が走っている。統合後の検査の不合格（`cargo fmt` の差分）を `Dispatcher::on_integration_finished` が受け、
/// `schedule_integration_check_repair` → `add_integration_repair` が、呼び出し側が transaction の外で読んだ統合 WU の行から
/// `pending` の行（repair に依存する）と repair の行を組む。その後・書き込みの transaction の前（hook の中）に、人の replan が段
/// s1 に leaf z を足す。replan は統合 WU を新しい版に持ち越して `pending` に戻し、z に依存させる（ADR-0079 付記「R7-9」）。
/// repair の書き込みの後も統合 WU は replan が書いた行（`pending`、新しい版の `plan_id`、依存に z）のままで、repair の遷移
/// （統合 WU の `running` → `pending`、理由 `integration_check_failed`）も repair の行も書かれない（古い統合の検査の結果で、
/// z を待たない統合 WU を書き戻さない）。
#[tokio::test]
async fn needed_before_hold_race_integration_repair_stale() {
    const FMT: &str = "cargo fmt --all -- --check";
    let dir = tempfile::tempdir().unwrap();
    let (store, root_id, integ) = integrating_s1(dir.path(), vec![leaf("y", "s2", &[])]);
    assert_replay_is_clean(&store);
    let mut d = tree_dispatcher(&store, Arc::new(DecisionAdapter::new(Vec::new())));

    // add_integration_repair が行を組んだ後・書き込みの transaction の前に、別の thread（API）が人の replan を commit した形を作る。
    let v2 = v3_plan(
        vec![stage("s1", false), stage("s2", false)],
        vec![
            leaf("x", "s1", &[]),
            leaf("z", "s1", &[]),
            leaf("y", "s2", &[]),
        ],
    );
    let replanned = Arc::new(AtomicBool::new(false));
    {
        let (store, flag, key) = (store.clone(), replanned.clone(), integ.key.clone());
        BEFORE_INTEGRATION_REPAIR_WRITE.with(|h| {
            *h.borrow_mut() = Some(Box::new(move || {
                assert_eq!(
                    unit_status(&store, root_id, &key),
                    Some(Running),
                    "the hook runs after the writer's read and before its write"
                );
                let dropped = human_replan(&store, root_id, v2);
                assert!(dropped.is_empty(), "the replan adds z only: {dropped:?}");
                flag.store(true, AtomicOrdering::SeqCst);
            }));
        });
    }
    let before = last_seq(&store, root_id);
    let run = IntegrationRun {
        checks: vec![(
            FMT.to_string(),
            false,
            format!("{FMT}: exit 1 (expected 0): Diff in src/lib.rs"),
        )],
        ..Default::default()
    };
    d.on_integration_finished(root_id, &integ.id, Ok(run))
        .unwrap();
    assert!(
        replanned.load(AtomicOrdering::SeqCst),
        "the hook between add_integration_repair's read and its write replanned s1"
    );

    let units = store.work_units_for(root_id).unwrap();
    let active = store.execution_plan_active(root_id).unwrap().unwrap();
    let after = unit(&units, &integ.key);
    let moves = moves_after(&store, root_id, &integ.key, before);
    assert_eq!(
        (after.status, after.plan_id.as_str()),
        (Pending, active.id.as_str()),
        "the integration unit stays as the replan wrote it (pending, carried to v2): {moves:?}"
    );
    assert!(
        after.depends_on.iter().any(|d| d == "z"),
        "the integration unit still waits for z added by the replan: {:?}",
        after.depends_on
    );
    assert_eq!(
        moves,
        vec![(Running, Pending, "replan v2".to_string())],
        "add_integration_repair writes no transition for the integration unit over the replan"
    );
    let repairs: Vec<&str> = units
        .iter()
        .filter(|u| u.kind == task_core::WorkUnitKind::Repair)
        .map(|u| u.key.as_str())
        .collect();
    assert!(
        repairs.is_empty(),
        "no repair row is written from the stale integration row: {repairs:?}"
    );
    assert_replay_is_clean(&store);
}
