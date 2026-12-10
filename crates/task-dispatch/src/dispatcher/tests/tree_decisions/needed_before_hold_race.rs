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
//! 偽のアダプタと一時ディレクトリだけで、実 LLM・外部ネットワークに出ない。

use super::needed_before_hold::{
    adopt_v1, has_decision, last_seq, raise_decision_from, transitions_after,
};
use super::*;
use crate::credential_resume::{
    BEFORE_REQUEUE_WRITE, CredentialResumer, CredentialVerifier, FileSecretSource, VerifyOutcome,
};
use crate::dispatcher::CredentialGate;
use task_core::WorkUnitStatus::{Blocked, Ready};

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
