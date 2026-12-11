//! ADR-0079 付記（2026-12-10）1.・3.: tick の writer（dispatch gate の `pending` → `ready` の昇格と、質問等への回答の再開）は、
//! 判定に使う決定の行・節点の events・unit の行を自分の書き込みの transaction の中で読む。読みと書きの間に別の thread（API）が
//! 決定を commit しても、書き込みはその決定を見て unit を止める。
//!
//! 守る不変条件: 3. の表の 7（`Dispatcher::promote_newly_ready`）と 9（`resume_after_answer` → `hold::write_transitions`）で、writer が
//! 判定を読んだ後・書く前に、その unit を `needed_before` で指す open の決定が commit されても、writer の commit の直後に unit は
//! `blocked(decision)` で、writer の遷移（昇格 `pending` → `ready`、理由 `dependency_ready`。回答の再開 `blocked` → `ready`、
//! 理由 `answer`）の後に止めの遷移（`from` は `ready`、理由 `decision`）が積まれている。決定に答えると unit はその `from`
//! （`ready`）に戻り、replay（`task_ops::replay`）は DB と同じ状態を出す。
//!
//! 既存の試験で検出できない理由: `needed_before_hold.rs` の `needed_before_hold_stage_continue`・`_dependency_ready`（昇格）と
//! `_question_answer`・`_limit_answer`（回答の再開）は、決定を writer の読みの前に commit する（x の worker が y を指す決定を
//! 出してから、段の continue・依存の解決・質問への回答が起きる）。writer が決定を transaction の外で読んでから書く形
//! （読みと書きの間に出た決定を見落とす形）でも、それらの試験は通る。ここは `work_units.rs` の試験専用の hook
//! （`BEFORE_PROMOTE_WRITE`・`BEFORE_ANSWER_RESUME_WRITE`。読みの後・書く前に 1 回だけ呼ぶ）の中で決定を commit し、
//! 別の thread の決定が読みと書きの間に入る競合を、sleep・壁時計に頼らずに 1 thread で決定的に作る。
//!
//! 使った入口と理由:
//! - writer の入口は `Dispatcher::wu_dispatch_gate`（tick が `ready` の task ごとに呼ぶ dispatch gate。`dispatch_run.rs`）。
//!   昇格と回答の再開を本番と同じ順で通り、run を起こす前に返るので、writer の commit の直後の状態を、run・時刻を挟まずに見られる。
//! - 決定の commit は `raise_decision_from`（節点の `Event::DecisionRequested` を 1 回の `append_event` で書く。
//!   `needed_before_hold_race.rs` の credential の競合と同じ入口）。y の行には触れない。
//!   - 表の 7・9 と交わるのは API の経路（(P) の採用・replan など）だけで、tick の (W)（`Dispatcher::worker_decisions`）は tick の
//!     writer と同じ thread で順に走るので、読みと書きの間に入らない。hook は dispatcher を借りている間に呼ばれるので、
//!     dispatcher の入口はそもそも呼べない。
//!   - (P) の採用・replan を hook の中で呼ぶと、版の event と unit の行の置き換え（`superseded`・持ち越し）も入り、writer が
//!     決定を見落とすかどうか以外の差（古い行の書き戻し）が混ざる。決定を出す側が指した unit を自分の transaction で止める
//!     判定は unit repro-race の範囲なので、ここでは「y の行に触れずに、y を指す open の決定が読みと書きの間に増える」形だけを作る。
//!
//! 偽のアダプタと一時ディレクトリだけで、実 LLM・外部ネットワークに出ない。

use super::needed_before_hold::{
    adopt_v1, has_decision, last_seq, raise_decision_from, transitions_after, unit_status,
};
use super::*;
use crate::dispatcher::work_units::{BEFORE_ANSWER_RESUME_WRITE, BEFORE_PROMOTE_WRITE};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use task_core::WorkUnitStatus::{Blocked, Pending, Ready};

type WriteHook = std::thread::LocalKey<RefCell<Option<Box<dyn FnOnce()>>>>;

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

/// `hook` に、y の状態が `expect`（writer がまだ書いていない）であることを確かめてから、y を指す決定 w（origin worker）を
/// commit する処理を入れる。hook が走ったかを返す旗を返す。
fn raise_w_in(
    hook: &'static WriteHook,
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    expect: task_core::WorkUnitStatus,
) -> Arc<AtomicBool> {
    let raised = Arc::new(AtomicBool::new(false));
    let (store, flag) = (store.clone(), raised.clone());
    hook.with(|h| {
        *h.borrow_mut() = Some(Box::new(move || {
            assert_eq!(
                unit_status(&store, root_id, "y"),
                Some(expect),
                "the hook runs after the writer's read and before its write"
            );
            raise_decision_from(
                &store,
                root_id,
                "w",
                &["y"],
                task_core::DecisionOrigin::Worker,
            );
            flag.store(true, AtomicOrdering::SeqCst);
        }));
    });
    raised
}

/// writer の後の y の遷移が `writer`（writer の遷移）と止めの遷移（`ready` → `blocked`、理由 `decision`）で、y が
/// `blocked(decision)` にあり、gate が y の run を返していない。
fn assert_held_after_writer(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    before: u64,
    writer: (task_core::WorkUnitStatus, &str),
    gate: &WuDispatchGate,
) {
    let moves = moves_after(store, root_id, "y", before);
    assert_eq!(
        moves,
        vec![
            (writer.0, Ready, writer.1.to_string()),
            (Ready, Blocked, "decision".to_string()),
        ],
        "y: the decision committed between the writer's read and its write holds y in the same write: {moves:?}"
    );
    let units = store.work_units_for(root_id).unwrap();
    assert!(
        blocked_by_decision(&units, "y"),
        "y is held right after the writer: {:?}",
        unit(&units, "y")
    );
    assert!(
        !matches!(gate, WuDispatchGate::RunWorkUnit(u) if u.key == "y"),
        "the dispatch gate does not hand y to a run"
    );
}

/// w に答えると y は止めの遷移の `from`（`ready`）に戻り、replay は DB と同じ状態を出す。
fn answer_w_releases_y(store: &Arc<SqliteStore>, root_id: TaskId) {
    let w = decision(store, root_id, "w");
    let released_at = last_seq(store, root_id);
    let outcome = answer(store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["y".to_string()]);
    assert_eq!(
        moves_after(store, root_id, "y", released_at),
        vec![(
            Blocked,
            Ready,
            task_ops::decision::RESUME_REASON.to_string()
        )],
    );
    assert_replay_is_clean(store);
}

/// 付記（2026-12-10）3. の表の 7（dispatch gate の `promote_newly_ready`）の競合: 段 s1（人の途中確認）の leaf x が done に
/// なり、段 s2 の leaf y は `pending` のまま人の continue を待つ。人が continue した後の最初の dispatch gate が y を上げる。
/// `promote_newly_ready` が昇格の行（`hold::dependency_promotions`）を読んだ後・`pending` → `ready` を書く前（hook の中）に、
/// y を指す決定 w が commit される。昇格の直後に y は `blocked(decision)` で、昇格の遷移の後に止めの遷移（`from` は `ready`）が
/// 積まれている。w に答えると y は `ready` に戻る。
#[tokio::test]
async fn needed_before_hold_race_promote() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let v1 = v3_plan(
        vec![stage("s1", true), stage("s2", false)],
        vec![leaf("x", "s1", &[]), leaf("y", "s2", &[])],
    );
    adopt_v1(&store, root_id, v1);
    let mut d = tree_dispatcher(&store, Arc::new(DecisionAdapter::new(Vec::new())));
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "x").status, task_core::WorkUnitStatus::Done);
    assert_eq!(unit(&units, "y").status, Pending, "{units:?}");
    let stored = store.get(root_id).unwrap().unwrap();
    let events = store.events_for(root_id).unwrap();
    assert!(
        task_ops::phase_gate::is_awaiting_human(&stored, &events),
        "s1 waits for the human's continue: {:?}",
        stored.status
    );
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
    assert!(!has_decision(&store, root_id, "w"), "w is not raised yet");

    // promote_newly_ready の読みの後・書く前に、別の thread（API）が w を commit した形を作る。
    let raised = raise_w_in(&BEFORE_PROMOTE_WRITE, &store, root_id, Pending);
    let before = last_seq(&store, root_id);
    let gate = d.wu_dispatch_gate(root_id).unwrap();
    assert!(
        raised.load(AtomicOrdering::SeqCst),
        "the hook between promote_newly_ready's read and its write raised w"
    );
    assert!(has_decision(&store, root_id, "w"));
    assert_held_after_writer(
        &store,
        root_id,
        before,
        (Pending, "dependency_ready"),
        &gate,
    );

    answer_w_releases_y(&store, root_id);
}

/// 付記（2026-12-10）3. の表の 9（回答の再開 `resume_after_answer` → `hold::write_transitions`）の競合: 段 s1 の leaf y（x の後）の
/// run が質問で終わり、y は `blocked(question)`、root は `blocked`。人が質問に答えた（`task_ops::gate::answer`。root は
/// `ready`、直前の遷移の理由 `answer`）後の dispatch gate が y を再開する。回答の再開が戻す行を読んだ後・回答の遷移を
/// 書く前（hook の中）に、y を指す決定 w が commit される。再開の直後に y は `blocked(decision)` で、回答の遷移（`blocked` →
/// `ready`）の後に止めの遷移（`from` は `ready`）が積まれている。w に答えると y は `ready` に戻る。
#[tokio::test]
async fn needed_before_hold_race_after_answer() {
    let question = "Which dataset should y use?";
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let v1 = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("x", "s1", &[]), leaf("y", "s1", &["x"])],
    );
    adopt_v1(&store, root_id, v1);
    let adapter = Arc::new(DecisionAdapter::new(Vec::new()).asking("y", question));
    let mut d = tree_dispatcher(&store, adapter);
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "x").status, task_core::WorkUnitStatus::Done);
    assert_eq!(
        (unit(&units, "y").status, unit(&units, "y").blocked_reason),
        (Blocked, Some(task_core::WorkUnitBlockedReason::Question)),
        "{units:?}"
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Blocked);
    task_ops::gate::answer(
        store.as_ref(),
        root_id,
        "use dataset A".to_string(),
        "human",
        Some(Status::Blocked),
    )
    .unwrap_or_else(|e| panic!("answer the question: {e}"));
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Ready);
    assert!(!has_decision(&store, root_id, "w"), "w is not raised yet");

    // 回答の再開の読みの後・書く前（hold::write_transitions の前）に、別の thread（API）が w を commit した形を作る。
    let raised = raise_w_in(&BEFORE_ANSWER_RESUME_WRITE, &store, root_id, Blocked);
    let before = last_seq(&store, root_id);
    let gate = d.wu_dispatch_gate(root_id).unwrap();
    assert!(
        raised.load(AtomicOrdering::SeqCst),
        "the hook between the answer resume's read and its write raised w"
    );
    assert!(has_decision(&store, root_id, "w"));
    assert_held_after_writer(&store, root_id, before, (Blocked, "answer"), &gate);

    answer_w_releases_y(&store, root_id);
}
