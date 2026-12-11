//! ADR-0079 付記（2026-12-10）1.〜3.・7.: unit を `ready`・`needs_continuation` に書く writer は、他の unit の open の決定
//! （`needed_before` がその unit の key か `stage:<段>`）に指された unit を、自分の書き込みの transaction の中で
//! `blocked(decision)` にする（付記 2026-12-10 7.。dispatch の前に止め直す経路は無い）。
//!
//! 守る不変条件: 3. の表の 1〜5 の writer（`recover_work_unit`・credential の再開・review の repair・統合の repair）の commit の
//! 直後に、待ちのある unit は `ready`・`needs_continuation` として記録されず、writer の遷移の後に同じ書き込みで止めの遷移
//! （`from` は writer が書いた状態、理由 `decision`）が積まれている。答えるとその `from` に戻り、replay は DB と同じ状態を出す。
//!
//! commit の直後を見る理由: writer の書き込みの後に unit を止める経路は無く、writer が `ready`・`needs_continuation` と記録した
//! unit は次の dispatch で起こされる。止めが writer の commit に含まれることは、commit の直後に `blocked(decision)` と止めの遷移が
//! 記録されていることでしか確かめられない。
//!
//! 既存の試験で検出できない理由: 直す前の `needed_before_hold_reclaimed_run`（付記 2026-12-09 10.）は、回収の後に tick を回した
//! 後の状態だけを見ていた（回収と止めが別の書き込みでも通る）。credential の再開・review の
//! repair・統合の repair には、決定に指された unit を書く試験が無かった（`credential_resume_tests.rs`・
//! `credential_e2e.rs` は決定の無い task、review・統合の repair の試験は決定を持たない計画で走る）。ここの試験は、
//! writer の呼び出し元の入口（`Dispatcher` の method、`CredentialResumer::process`）を呼んだ直後に tick を挟まずに
//! store を読む。store の writer を直接呼ばないので、writer の本文を直しても試験の本文は変わらない。
//!
//! 偽のアダプタと一時ディレクトリだけで、実 LLM・外部ネットワーク・壁時計の比較・sleep に頼らない（run の完了を待つ
//! `tick_until`・`run_until_quiet` の 20ms の譲りは判定に使わない）。

use super::needed_before_hold::{
    NthRunGate, adapter_runs, adopt_v1, has_decision, last_seq, parallel_tree, raise_decision_from,
    tick_until, transitions_after, unit_status,
};
use super::*;
use crate::credential_resume::{
    CredentialResumer, CredentialVerifier, FileSecretSource, VerifyOutcome,
};
use crate::dispatcher::CredentialGate;
use task_core::WorkUnitStatus::{Blocked, NeedsContinuation, Pending, Ready, Running};

/// 遷移の形（`from`・`to`・理由）。
type Move = (task_core::WorkUnitStatus, task_core::WorkUnitStatus, String);

fn moves_after(store: &Arc<SqliteStore>, root_id: TaskId, key: &str, after: u64) -> Vec<Move> {
    transitions_after(store, root_id, key, after)
        .into_iter()
        .map(|(_, from, to, reason)| (from, to, reason))
        .collect()
}

fn mv(from: task_core::WorkUnitStatus, to: task_core::WorkUnitStatus, reason: &str) -> Move {
    (from, to, reason.to_string())
}

/// writer の呼び出しの直後（tick を挟まない）: unit `key` は `blocked(decision)` で、`after` より後の遷移は
/// writer の遷移 `written`（`to` が writer の書く状態）と、それに続く止めの遷移（`from` は writer の書いた状態、理由
/// `decision`）の 2 つだけ（同じ書き込みで積まれ、間に他の遷移が無い）。
fn assert_held_by_the_writer(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
    after: u64,
    written: Move,
) {
    let wrote = written.1;
    let moves = moves_after(store, root_id, key, after);
    assert_eq!(
        moves,
        vec![written, mv(wrote, Blocked, "decision")],
        "{key}: the writer's transition is followed by the hold in the same write \
         (no tick in between): {moves:?}"
    );
    let units = store.work_units_for(root_id).unwrap();
    assert!(
        blocked_by_decision(&units, key),
        "{key} is held right after the writer: {:?}",
        unit(&units, key)
    );
}

/// 決定 `key` に答え、`unit_key` が止めの遷移の `from`（`back`）に戻ることを確かめる。
fn answer_and_assert_back(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
    unit_key: &str,
    back: task_core::WorkUnitStatus,
) {
    let w = decision(store, root_id, key);
    let released_at = last_seq(store, root_id);
    let outcome = answer(store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec![unit_key.to_string()]);
    assert_eq!(
        moves_after(store, root_id, unit_key, released_at),
        vec![mv(Blocked, back, task_ops::decision::RESUME_REASON)],
    );
    assert_eq!(unit_status(store, root_id, unit_key), Some(back));
}

/// 人の計画 v1（`plan`）を採用した木の root（作業場所は `dir`、git の repo ではない）。
fn adopted_root(
    dir: &std::path::Path,
    plan: String,
    edit: impl FnOnce(&mut Task),
) -> (Arc<SqliteStore>, TaskId) {
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut root = root_task(dir);
    edit(&mut root);
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    adopt_v1(&store, root_id, plan);
    (store, root_id)
}

/// unit `key` を run 無しで `done` にする（dispatch → done の遷移を記録する。replay は同じ行を作る）。
fn finish_unit(store: &Arc<SqliteStore>, root_id: TaskId, key: &str) {
    let units = store.work_units_for(root_id).unwrap();
    let u = unit(&units, key).clone();
    let mut row = u.clone();
    row.status = task_core::WorkUnitStatus::Done;
    row.runs = 1;
    let ev = |from, to, reason: &str| Event::WorkUnitTransitioned {
        work_unit_id: u.id.clone(),
        key: u.key.clone(),
        from,
        to,
        reason: reason.to_string(),
        run_id: None,
    };
    store
        .work_units_apply(
            root_id,
            Vec::new(),
            vec![row],
            vec![
                ev(u.status, Running, "dispatch"),
                ev(Running, task_core::WorkUnitStatus::Done, "done"),
            ],
        )
        .unwrap();
}

/// [`assert_replay_is_clean`] と同じ検査で、work unit の不一致は daemon が計画の版の外で足した repair の行 `repair` の
/// `presence` だけであること。replay（`task_ops::replay` の `rebuild_work_units_and_runs`）は計画の版に無い repair の行を作らず、
/// その行の `WorkUnitTransitioned` を飛ばす（基準の commit からの差で、待ちの規則とは関係しない。repair の行の止めと解放は
/// replay では確かめられないので、各試験が DB の行と event で確かめる）。task・計画・決定の replay と他の unit の行は一致する。
fn assert_replay_is_clean_but_repair(store: &Arc<SqliteStore>, repair: &str) {
    let report = task_ops::replay::replay(store.as_ref()).unwrap();
    assert!(report.mismatches.is_empty(), "{:?}", report.mismatches);
    let (wu, _runs, plans, _) =
        task_ops::replay::check_and_apply_execution(store.as_ref(), false).unwrap();
    let wu: Vec<(String, String, String, String)> = wu
        .iter()
        .map(|m| {
            (
                m.key.clone(),
                m.field.clone(),
                m.replayed.clone(),
                m.stored.clone(),
            )
        })
        .collect();
    assert_eq!(
        wu,
        vec![(
            repair.to_string(),
            "presence".to_string(),
            "<missing>".to_string(),
            "present".to_string()
        )]
    );
    assert!(plans.is_empty(), "{plans:?}");
    let (decisions, _) =
        task_ops::replay::check_and_apply_decisions(store.as_ref(), false).unwrap();
    assert!(decisions.is_empty(), "{decisions:?}");
}

/// 付記（2026-12-10）3. の表の 1（`SqliteStore::recover_work_unit`）: y の continuation の run が走っている間に x の決定 w
/// （`needed_before: ["y"]`）が出る。割り込み（`Trigger::Interrupt`。人のコメントの割り込みと同じ遷移）で task の lease が
/// 外れ、`Dispatcher::abort_stale_runs`（tick の中の入口。`close_aborted_run` → `reconcile_running_work_unit` →
/// `recover_work_unit`）が y の run を止めて回収する。その直後（tick を挟まない）に y は `blocked(decision)` で、回収の遷移
/// （`running` → `needs_continuation`。y の最初の run の checkpoint がある）の後に止めの遷移（`from` は `needs_continuation`）が
/// 積まれている。w に答えると y は `needs_continuation` に戻り、continuation の run の前置きに答えと y の最初の run の
/// checkpoint が入る。
#[tokio::test]
async fn needed_before_hold_reclaimed_run() {
    let (repo, ws) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let v1 = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("x", "s1", &[]), leaf("y", "s1", &[])],
    );
    let inner = Arc::new(
        DecisionAdapter::new(vec![v1])
            .declaring("x", serde_json::json!([decision_spec("w", &["y"])]))
            .scripting(
                "y",
                vec![ScriptedRun {
                    yielded: Some(yielded_checkpoint(1)),
                    decisions: None,
                }],
            ),
    );
    // y の 2 本目（continuation）は開かない（割り込みで止める）。
    let gate = Arc::new(NthRunGate::new(inner.clone(), &[("x", 1), ("y", 2)]));
    let (store, root_id, mut d) = parallel_tree(repo.path(), ws.path(), gate.clone());
    tick_until(
        &mut d,
        &store,
        "y's continuation running while x waits",
        |s| {
            let units = s.work_units_for(root_id).unwrap();
            units
                .iter()
                .any(|u| u.key == "y" && u.status == Running && u.continuations == 1)
                && unit_status(s, root_id, "x") == Some(Running)
        },
    )
    .await;
    gate.open("x", 1);
    tick_until(&mut d, &store, "x done with its decision w", |s| {
        has_decision(s, root_id, "w")
            && unit_status(s, root_id, "x") == Some(task_core::WorkUnitStatus::Done)
    })
    .await;
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(Running),
        "y's continuation runs when x raises w"
    );
    let interrupted_at = last_seq(&store, root_id);
    store
        .apply_transition(root_id, Trigger::Interrupt, None)
        .unwrap();
    d.abort_stale_runs().unwrap();
    assert_held_by_the_writer(
        &store,
        root_id,
        "y",
        interrupted_at,
        mv(Running, NeedsContinuation, "aborted"),
    );
    assert_eq!(adapter_runs(&inner, "y"), 1, "no continuation run before w");

    answer_and_assert_back(&store, root_id, "w", "y", NeedsContinuation);
    let released_at = last_seq(&store, root_id);
    run_until_quiet(&mut d, &store, 1500).await;
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::Done)
    );
    // 答えの後の run は `needs_continuation` から起きる（continuation の run）。前置きの checkpoint は、窓の中で
    // checkpoint を持つ最後の run（y の最初の run。割り込みで止めた 2 本目は checkpoint を持たない）から組む
    // （ADR 2026-12-09-wu-continuation-checkpoint D4）。
    assert_eq!(
        moves_after(&store, root_id, "y", released_at).first(),
        Some(&mv(NeedsContinuation, Running, "dispatch")),
    );
    let runs: Vec<task_worker::RunContext> = inner
        .contexts()
        .into_iter()
        .filter(|c| c.work_unit.as_ref().is_some_and(|w| w.key == "y"))
        .collect();
    assert_eq!(
        runs.len(),
        2,
        "the first run and the continuation after the answer"
    );
    assert_eq!(
        runs[1]
            .continuation
            .as_ref()
            .map(|c| c.checkpoint["completed"].clone()),
        Some(serde_json::json!(["step 0"])),
    );
    assert_eq!(
        runs[1]
            .work_unit
            .as_ref()
            .map(|w| w.human_decisions.clone()),
        Some(vec![
            "- w question w: manual entry（推奨と異なる）".to_string()
        ])
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    drop((repo, ws));
    assert_replay_is_clean(&store);
}

/// 検証を常に通す（秘密の値は見ない）。
struct AlwaysValid;

impl CredentialVerifier for AlwaysValid {
    fn verify(&self, _secret_id: &str, _value: &str) -> VerifyOutcome {
        VerifyOutcome::Valid
    }
}

/// 付記（2026-12-10）3. の表の 2（`credential_resume::requeue_work_unit`）: y が credential の登録を待つ
/// （`blocked(waiting_for_auth)`。dispatcher の `enter_credential_wait`）間に x の決定 w（`needed_before: ["y"]`、origin worker）が
/// 出る（決定を出した時点の止めは `blocked` の unit に積まない）。秘密が保存され、`CredentialResumer::process`（credential の
/// thread の入口）が検証して y を再開する。その直後に y は `blocked(decision)` で、再開の遷移（`blocked` → `ready`。checkpoint
/// が無い）の後に止めの遷移（`from` は `ready`）が積まれている。w に答えると y は `ready` に戻る。
#[tokio::test]
async fn needed_before_hold_credential_resume() {
    const SECRET: &str = "jev_api_key";
    let dir = tempfile::tempdir().unwrap();
    let v1 = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("x", "s1", &[]), leaf("y", "s1", &[])],
    );
    let (store, root_id) = adopted_root(dir.path(), v1, |_| {});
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
    raise_decision_from(
        &store,
        root_id,
        "w",
        &["y"],
        task_core::DecisionOrigin::Worker,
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
    assert_eq!(report.resumed, 1, "{report:?}");
    assert_held_by_the_writer(
        &store,
        root_id,
        "y",
        before,
        mv(Blocked, Ready, "credential_resumed"),
    );

    answer_and_assert_back(&store, root_id, "w", "y", Ready);
    assert_replay_is_clean(&store);
}

/// 付記（2026-12-10）3. の表の 3（`review_repair_apply`）: 計画の unit x が done で、root は最終 review の中
/// （`reviewing`）。決定 w（`needed_before: ["repair-1"]`、origin worker）が open のとき、決定的な検査の不合格
/// （`cargo fmt` の差分）で `Dispatcher::try_review_repair`（review の結果の取り込みの入口）が repair WU repair-1 を足す。
/// その直後に repair-1 は `blocked(decision)` で、足した遷移（`pending` → `ready`）の後に止めの遷移（`from` は `ready`）が
/// 積まれている。w に答えると repair-1 は `ready` に戻る。
#[tokio::test]
async fn needed_before_hold_review_repair() {
    const FMT: &str = "cargo fmt --all -- --check";
    let dir = tempfile::tempdir().unwrap();
    let v1 = v3_plan(vec![stage("s1", false)], vec![leaf("x", "s1", &[])]);
    let (store, root_id) = adopted_root(dir.path(), v1, |root| {
        root.acceptance[0].check = Check::Command {
            cmd: FMT.into(),
            expect_exit: 0,
        };
    });
    finish_unit(&store, root_id, "x");
    store
        .apply_transition(root_id, Trigger::PlanComplete, None)
        .unwrap();
    raise_decision_from(
        &store,
        root_id,
        "w",
        &["repair-1"],
        task_core::DecisionOrigin::Worker,
    );
    let d = tree_dispatcher(&store, Arc::new(DecisionAdapter::new(Vec::new())));
    let task = store.get(root_id).unwrap().unwrap();
    assert_eq!(task.status, Status::Reviewing);
    let before = last_seq(&store, root_id);
    let verdicts = vec![crate::review::Verdict {
        criterion_idx: 0,
        pass: false,
        reason: format!("{FMT}: exit 1 (expected 0): Diff in src/lib.rs"),
        repair_hint: None,
    }];
    let outcome = d
        .try_review_repair(&task, &verdicts, &mut Vec::new())
        .unwrap();
    assert!(outcome.is_some(), "a review repair is scheduled");
    assert_eq!(
        store.get(root_id).unwrap().unwrap().status,
        Status::Ready,
        "review_repair moves the task back to ready"
    );
    assert_held_by_the_writer(
        &store,
        root_id,
        "repair-1",
        before,
        mv(Pending, Ready, "review_repair"),
    );

    answer_and_assert_back(&store, root_id, "w", "repair-1", Ready);
    assert_replay_is_clean_but_repair(&store, "repair-1");
}

/// 付記（2026-12-10）3. の表の 5（`Dispatcher::add_integration_repair`）: 段 s1 の leaf x が done で、s1 の統合 WU が走っている
/// （task は統合の保持者の lease で `running`）。決定 w（`needed_before: ["stage:s1"]`、origin worker）が open のとき、統合後の
/// 検査の不合格（`cargo fmt` の差分）を `Dispatcher::on_integration_finished`（統合の結果の取り込みの入口）が受け、
/// `schedule_integration_check_repair` → `add_integration_repair` が段 s1 の repair WU repair-s1-1 を足す。その直後に
/// repair-s1-1 は `blocked(decision)` で、足した遷移（`pending` → `ready`）の後に止めの遷移（`from` は `ready`）が積まれて
/// いる。統合 WU は `pending` に戻って repair-s1-1 に依存する。w に答えると repair-s1-1 は `ready` に戻る。
#[tokio::test]
async fn needed_before_hold_integration_repair() {
    const FMT: &str = "cargo fmt --all -- --check";
    let dir = tempfile::tempdir().unwrap();
    let v1 = v3_plan(
        vec![stage("s1", false), stage("s2", false)],
        vec![leaf("x", "s1", &[]), leaf("y", "s2", &[])],
    );
    let (store, root_id) = adopted_root(dir.path(), v1, |_| {});
    finish_unit(&store, root_id, "x");
    let units = store.work_units_for(root_id).unwrap();
    let integ = units
        .iter()
        .find(|u| u.kind == task_core::WorkUnitKind::Integrate && u.phase.as_deref() == Some("s1"))
        .unwrap_or_else(|| panic!("no integration unit of s1: {units:?}"))
        .clone();
    let mut running = integ.clone();
    running.status = Running;
    store
        .work_units_apply(
            root_id,
            Vec::new(),
            vec![running],
            vec![Event::WorkUnitTransitioned {
                work_unit_id: integ.id.clone(),
                key: integ.key.clone(),
                from: integ.status,
                to: Running,
                reason: "integrate".to_string(),
                run_id: None,
            }],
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
    raise_decision_from(
        &store,
        root_id,
        "w",
        &["stage:s1"],
        task_core::DecisionOrigin::Worker,
    );
    let mut d = tree_dispatcher(&store, Arc::new(DecisionAdapter::new(Vec::new())));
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
    let units = store.work_units_for(root_id).unwrap();
    let repair = units
        .iter()
        .find(|u| u.kind == task_core::WorkUnitKind::Repair)
        .unwrap_or_else(|| panic!("an integration repair is scheduled: {units:?}"))
        .key
        .clone();
    assert_eq!(repair, "repair-s1-1");
    assert_eq!(unit(&units, &integ.key).status, Pending);
    assert!(unit(&units, &integ.key).depends_on.contains(&repair));
    assert_held_by_the_writer(
        &store,
        root_id,
        &repair,
        before,
        mv(Pending, Ready, "integration_repair"),
    );

    answer_and_assert_back(&store, root_id, "w", &repair, Ready);
    assert_replay_is_clean_but_repair(&store, &repair);
}
