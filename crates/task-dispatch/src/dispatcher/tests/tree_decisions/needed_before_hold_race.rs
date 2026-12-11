//! ADR-0079 付記（2026-12-10）1.〜3.: unit を `ready`・`needs_continuation` に書く writer は、判定に使う決定の行・節点の events・
//! unit の行を自分の書き込みの transaction の中で読む。読みと書きの間に別の thread が決定を commit しても、書き込みはその
//! 決定を見て unit を止める。
//!
//! 守る不変条件: 3. の表の 2（`credential_resume::requeue_work_unit`。credential の thread）で、writer が unit を読んだ後・
//! 書き込みの transaction の前に、その unit を指す他の unit の open の決定が commit されても、再開の commit の直後に unit は
//! `blocked(decision)` で、再開の遷移（`blocked` → `ready`、理由 `credential_resumed`）の後に止めの遷移（`from` は `ready`、
//! 理由 `decision`）が積まれている。答えるとその `from` に戻り、replay は DB と同じ状態を出す。
//!
//! 既存の試験で検出できない理由: `needed_before_hold_writers.rs` の `needed_before_hold_credential_resume` は、決定を
//! `CredentialResumer::process` の前に commit する。writer が決定を transaction の外で読んでから書く形（読みと書きの間に出た
//! 決定を見落とす形）でも、その試験は通る。ここは `requeue_work_unit` の試験専用の hook（`BEFORE_REQUEUE_WRITE`。読みの後・
//! 書き込みの transaction の前に 1 回だけ呼ぶ）の中で決定を commit し、別の thread の決定が読みと書きの間に入る競合を、
//! sleep・壁時計に頼らずに 1 thread で決定的に作る。
//!
//! 同じ不変条件を、解放（3. の表の 6。`plan_answer`・`plan_withdraw` → `apply_plan`）と決定を出す側（表の 15。
//! `Dispatcher::worker_decisions` → `worker_finish.rs` の `work_units_apply`）にも当てる（unit repro-race）:
//! - `needed_before_hold_race_release_answer`: 解放の計画（`plan_answer`）の後・書き込み（`apply_plan`）の前に、z の worker が y を
//!   指す決定 v を実際の入口（run の終わりの `worker_decisions`）で commit する。答えの書き込みの直後に y は `blocked(decision)`。
//! - `needed_before_hold_race_release_withdraw`: 同じ順を取り下げ（`plan_withdraw`）で。取り下げは指された unit とその後続を
//!   `cancelled` にする（規則は変えない）ので、y は `ready` にならない。見るのは、v が止めた後続 q を取り下げが古い行
//!   （`pending`）で書き戻さないこと（取り消しの遷移の `from` が止めの `blocked`）。
//! - `needed_before_hold_race_decision_hold`: `worker_decisions` が節点の unit を読んだ後・決定の書き込みの前（試験専用の hook
//!   `tree_units::AFTER_WORKER_DECISIONS_READ`。`worker_decisions` が返す直前）に、credential の再開が
//!   `blocked(waiting_for_auth)` の y を `ready` にする。決定の書き込みの直後に y は、決定を出した run の止めの遷移
//!   （`from` は `ready`）で `blocked(decision)`。
//!
//! 既存の試験で検出できない理由（3 件に共通）: `needed_before_hold.rs` の解放・取り下げ・決定を出す側の試験は、解放と決定の
//! 書き込みを 1 つずつ順に終える（計画と書き込みの間に別の writer が入らない）。読みを書き込みの transaction の外で行っても
//! 通る。ここは公開の関数の呼び分け（`plan_answer`・`plan_withdraw` と `apply_plan` の間に tick を挟む）と試験専用の hook で、
//! 読みと書きの間に別の writer が入る順を sleep・壁時計に頼らずに作る（tick の間の 20ms の譲りは run の完了を待つだけで、
//! 判定は状態だけ）。
//!
//! 偽のアダプタと一時ディレクトリだけで、実 LLM・外部ネットワークに出ない。

use super::needed_before_hold::{
    NthRunGate, adopt_v1, has_decision, last_seq, parallel_tree, raise_decision_from, tick_until,
    transitions_after, unit_status,
};
use super::*;
use crate::credential_resume::{
    BEFORE_REQUEUE_WRITE, CredentialResumer, CredentialVerifier, FileSecretSource, VerifyOutcome,
};
use crate::dispatcher::CredentialGate;
use crate::dispatcher::tree_units::AFTER_WORKER_DECISIONS_READ;
use task_core::WorkUnitStatus::{Blocked, Pending, Ready};

/// 検証を常に通す（秘密の値は見ない）。
struct AlwaysValid;

impl CredentialVerifier for AlwaysValid {
    fn verify(&self, _secret_id: &str, _value: &str) -> VerifyOutcome {
        VerifyOutcome::Valid
    }
}

/// unit `key` の遷移（`from`・`to`・理由。`after` より後）。
fn moves_after(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
    after: u64,
) -> Vec<(task_core::WorkUnitStatus, task_core::WorkUnitStatus, String)> {
    transitions_after(store, root_id, key, after)
        .into_iter()
        .map(|(_, from, to, reason)| (from, to, reason))
        .collect()
}

/// 付記（2026-12-10）3. の表の 2（`credential_resume::requeue_work_unit`）の競合: y が credential の登録を待つ
/// （`blocked(waiting_for_auth)`。dispatcher の `enter_credential_wait`）。秘密が保存され、`CredentialResumer::process`（credential の
/// thread の入口）が検証して y を再開する。`requeue_work_unit` が y を読んだ後・書き込みの transaction の前（hook の中）に、
/// x の決定 w（`needed_before: ["y"]`、origin worker）が commit される。再開の直後に y は `blocked(decision)` で、再開の遷移
/// （`blocked` → `ready`。checkpoint が無い）の後に止めの遷移（`from` は `ready`）が積まれている。w に答えると y は `ready` に
/// 戻り、replay は DB と同じ状態を出す。
#[tokio::test]
async fn needed_before_hold_race_credential_resume() {
    const SECRET: &str = "jev_api_key";
    let dir = tempfile::tempdir().unwrap();
    let v1 = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("x", "s1", &[]), leaf("y", "s1", &[])],
    );
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    adopt_v1(&store, root_id, v1);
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
    assert!(!has_decision(&store, root_id, "w"), "w is not raised yet");

    // requeue_work_unit の読みの後・書き込みの transaction の前に、別の thread が w を commit した形を作る。
    let raised = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let (store, raised) = (store.clone(), raised.clone());
        BEFORE_REQUEUE_WRITE.with(|h| {
            *h.borrow_mut() = Some(Box::new(move || {
                raise_decision_from(
                    &store,
                    root_id,
                    "w",
                    &["y"],
                    task_core::DecisionOrigin::Worker,
                );
                raised.store(true, std::sync::atomic::Ordering::SeqCst);
            }));
        });
    }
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
    assert!(
        raised.load(std::sync::atomic::Ordering::SeqCst),
        "the hook between requeue_work_unit's read and its write raised w"
    );
    assert!(has_decision(&store, root_id, "w"));

    let moves = moves_after(&store, root_id, "y", before);
    assert_eq!(
        moves,
        vec![
            (Blocked, Ready, "credential_resumed".to_string()),
            (Ready, Blocked, "decision".to_string()),
        ],
        "y: the decision committed between the requeue's read and its write holds y in the same write: {moves:?}"
    );
    let units = store.work_units_for(root_id).unwrap();
    assert!(
        blocked_by_decision(&units, "y"),
        "y is held right after the credential resume: {:?}",
        unit(&units, "y")
    );

    let w = decision(&store, root_id, "w");
    let released_at = last_seq(&store, root_id);
    let outcome = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["y".to_string()]);
    assert_eq!(
        moves_after(&store, root_id, "y", released_at),
        vec![(
            Blocked,
            Ready,
            task_ops::decision::RESUME_REASON.to_string()
        )],
    );
    assert_replay_is_clean(&store);
}

/// 解放の競合の前置き: 段 s1 の leaf x・z（並列）と x に依存する leaf y、`extra` の leaf。x の worker が決定 w
/// （`needed_before: ["y"]`）を出し、まだ `pending` の y は `blocked(decision)`。z の最初の run は試験が gate を開くまで始まらず、
/// 開くと z の worker が決定 v（`needed_before: v_targets`）を出す。z は `running` で返す。
async fn release_race(
    extra: Vec<serde_json::Value>,
    v_targets: &[&str],
) -> (
    [tempfile::TempDir; 2],
    Arc<NthRunGate>,
    Arc<SqliteStore>,
    TaskId,
    Dispatcher,
) {
    let (repo, ws) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut leaves = vec![
        leaf("x", "s1", &[]),
        leaf("y", "s1", &["x"]),
        leaf("z", "s1", &[]),
    ];
    leaves.extend(extra);
    let v1 = v3_plan(vec![stage("s1", false)], leaves);
    let inner = Arc::new(
        DecisionAdapter::new(vec![v1])
            .declaring("x", serde_json::json!([decision_spec("w", &["y"])]))
            .declaring("z", serde_json::json!([decision_spec("v", v_targets)])),
    );
    let gate = Arc::new(NthRunGate::new(inner, &[("z", 1)]));
    let (store, root_id, mut d) = parallel_tree(repo.path(), ws.path(), gate.clone());
    tick_until(&mut d, &store, "x's decision w holds y", |s| {
        has_decision(s, root_id, "w")
            && blocked_by_decision(&s.work_units_for(root_id).unwrap(), "y")
    })
    .await;
    tick_until(&mut d, &store, "z running", |s| {
        unit_status(s, root_id, "z") == Some(task_core::WorkUnitStatus::Running)
    })
    .await;
    assert!(!has_decision(&store, root_id, "v"), "v is not raised yet");
    ([repo, ws], gate, store, root_id, d)
}

/// z の gate を開き、z の run の終わり（`worker_decisions`）が決定 v を commit するまで tick する。
async fn raise_v_from_z(
    gate: &NthRunGate,
    d: &mut Dispatcher,
    store: &Arc<SqliteStore>,
    root_id: TaskId,
) {
    gate.open("z", 1);
    tick_until(d, store, "z's decision v", |s| {
        has_decision(s, root_id, "v")
    })
    .await;
}

/// 付記（2026-12-10）3. の表の 6（解放 `plan_answer` → `apply_plan`）× 表の 15（決定を出す側）: 人が w に答える計画を組んだ
/// 後・書く前に、z の worker の決定 v（`needed_before: ["y"]`）が commit される。答えの書き込みの直後に y は v を待って
/// `blocked(decision)`（w の答えだけを見て `ready`・`pending` に戻さない）。v にも答えると y は走り、root は done。
#[tokio::test]
async fn needed_before_hold_race_release_answer() {
    let (_dirs, gate, store, root_id, mut d) = release_race(Vec::new(), &["y"]).await;
    let w = decision(&store, root_id, "w");
    let plan = task_ops::decision::plan_answer(
        store.as_ref(),
        &w.id,
        Some("manual"),
        None,
        "human",
        OffsetDateTime::now_utc(),
    )
    .unwrap();
    raise_v_from_z(&gate, &mut d, &store, root_id).await;
    let units = store.work_units_for(root_id).unwrap();
    assert!(
        blocked_by_decision(&units, "y"),
        "y is still held by w before the answer is written: {:?}",
        unit(&units, "y")
    );

    task_ops::decision::apply_plan(store.as_ref(), &plan).unwrap();
    let units = store.work_units_for(root_id).unwrap();
    assert!(
        blocked_by_decision(&units, "y"),
        "y: z's decision v committed between plan_answer and apply_plan holds y right after the answer: {:?}",
        unit(&units, "y")
    );

    let v = decision(&store, root_id, "v");
    let outcome = answer(&store, &v.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["y".to_string()]);
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "y").status, task_core::WorkUnitStatus::Done);
    assert_replay_is_clean(&store);
}

/// 表の 6 の取り下げ（`plan_withdraw` → `apply_plan`）× 表の 15: 人が w を取り下げる計画（y と後続 q を `cancelled`）を組んだ
/// 後・書く前に、z の worker の決定 v（`needed_before: ["q"]`）が `pending` の q を止める（`pending` → `blocked(decision)`）。
/// 取り下げの書き込みは止めた後の q を元にし、取り消しの遷移の `from` は `blocked`（計画を組んだ時点の `pending` で書き戻さない）。
/// 取り下げの効き目（y・q の `cancelled`）は変わらない。
#[tokio::test]
async fn needed_before_hold_race_release_withdraw() {
    let (_dirs, gate, store, root_id, mut d) =
        release_race(vec![leaf("q", "s1", &["y"])], &["q"]).await;
    assert_eq!(
        unit_status(&store, root_id, "q"),
        Some(task_core::WorkUnitStatus::Pending)
    );
    let w = decision(&store, root_id, "w");
    let plan = task_ops::decision::plan_withdraw(
        store.as_ref(),
        &w.id,
        Some("not needed any more"),
        "human",
        OffsetDateTime::now_utc(),
    )
    .unwrap();
    let before = last_seq(&store, root_id);
    raise_v_from_z(&gate, &mut d, &store, root_id).await;
    let units = store.work_units_for(root_id).unwrap();
    assert!(
        blocked_by_decision(&units, "q"),
        "z's decision v holds q: {:?}",
        unit(&units, "q")
    );

    task_ops::decision::apply_plan(store.as_ref(), &plan).unwrap();
    let units = store.work_units_for(root_id).unwrap();
    for key in ["y", "q"] {
        assert_eq!(
            unit(&units, key).status,
            task_core::WorkUnitStatus::Cancelled,
            "{key}"
        );
    }
    let moves = moves_after(&store, root_id, "q", before);
    assert_eq!(
        moves,
        vec![
            (Pending, Blocked, "decision".to_string()),
            (
                Blocked,
                task_core::WorkUnitStatus::Cancelled,
                task_ops::decision::WITHDRAW_REASON.to_string()
            ),
        ],
        "q: the withdrawal written after v's hold starts from the held row, not the row read before it: {moves:?}"
    );
    assert_replay_is_clean(&store);
}

/// 付記（2026-12-10）3. の表の 15（決定を出す側 `worker_decisions`）× 表の 2（credential の再開）: y が credential の登録を待つ
/// （`blocked(waiting_for_auth)`）。x の run が決定 w（`needed_before: ["y"]`）を出して終わる。`worker_decisions` が節点の unit を
/// 読んだ後・決定の書き込みの前（hook の中）に、credential の thread（`CredentialResumer::process`）が y を再開する（w はまだ
/// 無いので止めない）。決定の書き込みの直後に y は、x の run の止めの遷移（`from` は `ready`、理由 `decision`、run は x の run）で
/// `blocked(decision)`。w に答えると `ready` に戻り、replay は DB と同じ状態を出す。
#[tokio::test]
async fn needed_before_hold_race_decision_hold() {
    const SECRET: &str = "jev_api_key";
    let dir = tempfile::tempdir().unwrap();
    let v1 = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("x", "s1", &[]), leaf("y", "s1", &[])],
    );
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    adopt_v1(&store, root_id, v1);
    let adapter = Arc::new(
        DecisionAdapter::new(Vec::new())
            .declaring("x", serde_json::json!([decision_spec("w", &["y"])])),
    );
    let mut d = tree_dispatcher(&store, adapter);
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

    // worker_decisions の読みの後・決定の書き込みの前に、credential の thread が y を再開した形を作る。
    let resumed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    {
        let (store, resumed, secret_dir) =
            (store.clone(), resumed.clone(), dir.path().to_path_buf());
        AFTER_WORKER_DECISIONS_READ.with(|h| {
            *h.borrow_mut() = Some(Box::new(move || {
                assert!(!has_decision(&store, root_id, "w"), "w is not written yet");
                std::fs::write(secret_dir.join(SECRET), "sk-test\n").unwrap();
                let report = CredentialResumer::new(
                    store.clone(),
                    Arc::new(FileSecretSource { dir: secret_dir }),
                    Arc::new(OffsetDateTime::now_utc),
                )
                .with_verifier("jev", Arc::new(AlwaysValid))
                .process()
                .unwrap();
                resumed.store(report.resumed, std::sync::atomic::Ordering::SeqCst);
            }));
        });
    }
    let before = last_seq(&store, root_id);
    tick_until(&mut d, &store, "x's decision w", |s| {
        has_decision(s, root_id, "w")
    })
    .await;
    assert_eq!(
        resumed.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "the hook between worker_decisions' read and its write resumed y"
    );

    let w = decision(&store, root_id, "w");
    let x_run = w.request.raised_by.run_id.clone();
    assert!(x_run.is_some(), "w comes from x's run");
    let moves: Vec<_> = store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .filter(|(seq, _)| *seq > before)
        .filter_map(|(_, e)| match e {
            Event::WorkUnitTransitioned {
                key,
                from,
                to,
                reason,
                run_id,
                ..
            } if key == "y" => Some((from, to, reason, run_id)),
            _ => None,
        })
        .collect();
    assert_eq!(
        moves,
        vec![
            (Blocked, Ready, "credential_resumed".to_string(), None),
            (Ready, Blocked, "decision".to_string(), x_run),
        ],
        "y: the decision write holds y resumed between worker_decisions' read and its write (the hold is x's run's, from ready): {moves:?}"
    );
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "y"), "{:?}", unit(&units, "y"));

    let released_at = last_seq(&store, root_id);
    let outcome = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["y".to_string()]);
    assert_eq!(
        moves_after(&store, root_id, "y", released_at),
        vec![(
            Blocked,
            Ready,
            task_ops::decision::RESUME_REASON.to_string()
        )],
    );
    assert_replay_is_clean(&store);
}
