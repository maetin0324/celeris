//! ADR-0079 付記（2026-12-10）1.・3. の表の 13（子の done の写し）・14（run の終わり）: run の終わりと子の done の写しは、止めの
//! 判定（`task_ops::decision::hold::write_run_end`・`write_run_end_dependents`・`write_child_mirror`）を書き込みの transaction の中で読み、副作用（WU の commit、統合の repair
//! の打ち切りと git の巻き戻し、依存の昇格）をその判定に従わせる。読みと書きの間に別の thread（API）が決定を commit しても、
//! 書き込みはその決定を見て unit を止め、止めた unit の副作用を起こさない。
//!
//! 守る不変条件: run の終わり（`worker_finish.rs` の `finish_worker_result_with`）が run の終わりの止めの判定を読んだ後・書く前に、
//! unit を `needed_before` で指す open の決定が commit されても、run の終わりの書き込みの直後に
//! - `needs_continuation` で終わった unit は `blocked(decision)` で、最後の止めの遷移の `from` は `needs_continuation`（(1)）。
//! - 依存の昇格（`pending` → `ready`）で上げる unit は `blocked(decision)` で、決定の書き込みが積んだ止めの後に、古い行
//!   （`pending`）からの遷移を書き戻さない（(2)）。
//! - `done` で終わった v2 の WU は `blocked(decision)` で、WU の作業ツリーを commit しない（`head_commit`・branch の HEAD は
//!   run の前のまま、`WorkUnitCommitted` が無く、変更は未 commit で残る）（(3)。競合の無い形 (4) と同じ結果）。
//! - 信用できない結果で終わった統合の repair の WU は `blocked(decision)` で、`IntegrationRepairExhausted` を書かず、task の
//!   worktree を巻き戻さない（(6)）。
//!
//! 子の done の写し（`tree_units.rs` の `reconcile_tree_units`）が止めの判定を読んだ後・書く前に kind task の unit を指す決定が
//! commit されても、写しの直後に unit は `done` でなく `blocked(decision)` で、`WorkUnitCommitted` が無い（(5)。付記 2026-12-09 6.）。
//! 答えるとそれぞれ止めの前の状態に戻り、replay（`task_ops::replay`）は DB と同じ状態を出す。
//!
//! 既存の試験で検出できない理由: `needed_before_hold.rs` の `_running_unit`・`_needs_continuation`・`_dependency_ready`・
//! `_child_unit` と `target_sync.rs` の `integration_repair_exhausted_*` は、決定を run の終わり・子の done の写しが読む前に
//! commit する（決定が無いか、読みの時点で既にある）。判定を書き込みの transaction の外で読んでから書く形（読みと書きの間の
//! 決定を見落とす形）でも通る。ここは試験専用の hook（`worker_finish.rs` の `AFTER_RUN_END_HOLD_READ`、`tree_units.rs` の
//! `AFTER_CHILD_DONE_HOLD_READ`。止めの判定 `is_held` を読んだ直後に、置いた key の unit なら 1 回だけ呼ぶ）の中で決定を
//! commit し、別の thread の決定が読みと書きの間に入る競合を、sleep・壁時計に頼らずに 1 thread で決定的に作る。
//! (4) は競合の無い形（決定を run の終わりの前に commit する）で、(3) と同じ assert が直す前も後も通ることを確かめる。
//!
//! 決定の commit は `commit_decision`（`task_ops::decision::hold::write_raised` に leaf でない raiser を渡す。決定の行と、それが指す
//! `pending`・`ready`・`needs_continuation` の unit の止めを 1 つの transaction で書く。付記 3. の表の 15 の口で、API の採用・
//! replan〈表の 16〉が決定と同じ transaction で指した unit を止める効果を、計画の版と行の置き換えを伴わずに作る）。指す unit の行の
//! うち、走っている unit（(1)(3)(5)(6)）には触れず、`pending` の unit（(2)）は決定と同じ書き込みで止める。dispatcher の入口は
//! hook の中で呼べない（dispatcher を借りている間に呼ばれる）。
//!
//! 「直後」を見るため、(1) は x の run を起こした後に新しい run を受け付けない（`set_accepting_new_work(false)`）。run の終わりが
//! x を止めずに `needs_continuation` と記録したとき、次の dispatch が x の continuation を起こすと、run の終わりの書き込みの直後の
//! 状態が見えなくなるため。done で終わる (2)〜(4) は WU の checks を待つので受け付けを止めない（次の dispatch は `done` の unit と、
//! 決定の書き込みが既に止めた unit を起こさない）。
//!
//! 偽のアダプタと一時ディレクトリ・git の repo だけで、実 LLM・外部ネットワークに出ない。

use super::needed_before_hold::{
    NthRunGate, child_running, has_decision, last_seq, parallel_tree, tick_until,
    transitions_after, unit_status,
};
use super::*;
use crate::dispatcher::tree_units::AFTER_CHILD_DONE_HOLD_READ;
use crate::dispatcher::worker_finish::{AFTER_RUN_END_HOLD_READ, KeyedHook};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use task_core::WorkUnitStatus::{Blocked, Done, NeedsContinuation, Pending, Running};

/// `commit_decision` の止めの遷移に記す run（API の thread の書き込みを表す。run の表には無い）。
const API_RUN: &str = "api-thread";

/// `commit_decision` が `write_raised` に渡す raiser。どの unit の key とも一致しない（空の key）ので、決定が指す unit を
/// 1 つも除かない。`None` は atomic の run の決定とみなされ、unit を止めない（`hold::raised_holds`）ので使わない。
const API_RAISER: Option<&str> = Some("");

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

/// 節点 `node_id` に人の決定 `key`（`needed_before: targets`）を、指す unit の止めと同じ transaction で commit する
/// （`hold::write_raised`。raiser は [`API_RAISER`]）。API の採用・replan（付記 3. の表の 16）は、決定の行と、それが指す
/// `pending`・`ready`・`needs_continuation` の unit の止めを同じ transaction で書く。その効果を、計画の版と行の置き換え
/// （`superseded`・持ち越し）を伴わずに作る。走っている unit（(1)(3)(5)(6)）には触れない。
pub(in crate::dispatcher::tests) fn commit_decision(
    store: &Arc<SqliteStore>,
    node_id: TaskId,
    key: &str,
    targets: &[&str],
) {
    let node = store.get(node_id).unwrap().unwrap();
    let spec: task_core::decision::DecisionSpec =
        serde_json::from_value(decision_spec(key, targets)).unwrap();
    let request = task_core::decision::request_from_spec(
        &spec,
        task_ops::tree::decision_path(store.as_ref(), &node).unwrap(),
        task_core::DecisionRaisedBy {
            task_id: node_id,
            run_id: None,
            origin: task_core::DecisionOrigin::Human,
        },
    );
    task_ops::decision::hold::write_raised(
        store.as_ref(),
        node_id,
        vec![Event::DecisionRequested {
            decision: Box::new(request),
        }],
        API_RAISER,
        API_RUN,
    )
    .unwrap();
}

/// `hook` に、unit `key` の止めの判定を読んだ直後に 1 回だけ走る処理 `f` を置く。走ったかを返す旗を返す。
fn arm(
    hook: &'static std::thread::LocalKey<KeyedHook>,
    key: &str,
    f: impl FnOnce() + 'static,
) -> Arc<AtomicBool> {
    let ran = Arc::new(AtomicBool::new(false));
    let flag = ran.clone();
    hook.with(|h| {
        *h.borrow_mut() = Some((
            key.to_string(),
            Box::new(move || {
                f();
                flag.store(true, AtomicOrdering::SeqCst);
            }),
        ));
    });
    ran
}

/// `hook` の処理: unit `key` が `running` であること（読みの後・書く前）を確かめてから、決定 w（`needed_before: targets`）を
/// commit する。
fn arm_decision(
    hook: &'static std::thread::LocalKey<KeyedHook>,
    store: &Arc<SqliteStore>,
    node_id: TaskId,
    key: &str,
    targets: &'static [&'static str],
) -> Arc<AtomicBool> {
    let (store, owned) = (store.clone(), key.to_string());
    arm(hook, key, move || {
        assert_eq!(
            unit_status(&store, node_id, &owned),
            Some(Running),
            "the hook runs after the hold read and before the write"
        );
        commit_decision(&store, node_id, "w", targets);
    })
}

/// `race` なら [`arm_decision`]（run の終わりの止めの判定を読んだ直後に commit）、そうでなければ今 commit する。hook が走ったか
/// （今 commit したなら真）を返す。
fn race_or_now(
    race: bool,
    store: &Arc<SqliteStore>,
    node_id: TaskId,
    key: &str,
    targets: &'static [&'static str],
) -> Arc<AtomicBool> {
    if race {
        return arm_decision(&AFTER_RUN_END_HOLD_READ, store, node_id, key, targets);
    }
    commit_decision(store, node_id, "w", targets);
    Arc::new(AtomicBool::new(true))
}

/// 決定 w に答え、`key` が答えで戻ることを確かめる。
fn answer_w(store: &Arc<SqliteStore>, node_id: TaskId, key: &str) {
    let w = decision(store, node_id, "w");
    let outcome = answer(store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec![key.to_string()]);
}

/// 段 s1 の木（`units`）を `inner` で走らせ、`gated` の最初の run が `running` になるまで回す。`drain` なら、そこで新しい run の
/// 受け付けを止める（run の終わりの後に次の dispatch が run を起こさない。done の run は WU の checks を待つので止めない）。
async fn gated_tree(
    units: Vec<serde_json::Value>,
    inner: DecisionAdapter,
    gated: &str,
    drain: bool,
) -> (
    [tempfile::TempDir; 2],
    Arc<NthRunGate>,
    Arc<SqliteStore>,
    TaskId,
    Dispatcher,
) {
    let (repo, ws) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let v1 = v3_plan(vec![stage("s1", false)], units);
    let inner = Arc::new(DecisionAdapter {
        plans: StdMutex::new([v1].into_iter().collect()),
        ..inner
    });
    let gate = Arc::new(NthRunGate::new(inner, &[(gated, 1)]));
    let (store, root_id, mut d) = parallel_tree(repo.path(), ws.path(), gate.clone());
    tick_until(&mut d, &store, "the gated unit running", |s| {
        unit_status(s, root_id, gated) == Some(Running)
    })
    .await;
    d.set_accepting_new_work(!drain);
    ([repo, ws], gate, store, root_id, d)
}

/// `gate` を開き、unit `key` の run の終わりが書かれる（`running` でなくなる）まで tick する。
async fn finish_run(
    gate: &NthRunGate,
    d: &mut Dispatcher,
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
) {
    gate.open(key, 1);
    tick_until(d, store, "the run end written", |s| {
        unit_status(s, root_id, key) != Some(Running)
    })
    .await;
}

/// (1) 表の 14 × API の決定: unit x の run が yield（`needs_continuation`）で終わる。run の終わりが x の止めの判定を読んだ後に、
/// x を指す決定 w が commit される。run の終わりの書き込みの直後に x は `blocked(decision)` で、`running` → `needs_continuation`
/// の後の最後の止めの遷移の `from` は `needs_continuation`。答えると `needs_continuation` に戻る。
#[tokio::test]
async fn needed_before_hold_race_run_end_continuation() {
    run_end_continuation(true).await;
}

/// (1) の本体。`race` でなければ決定 w を run を開く前に commit する（直した後の形の確認用）。
async fn run_end_continuation(race: bool) {
    let inner = DecisionAdapter::new(Vec::new()).scripting(
        "x",
        vec![ScriptedRun {
            yielded: Some(yielded_checkpoint(1)),
            decisions: None,
        }],
    );
    let (_dirs, gate, store, root_id, mut d) =
        gated_tree(vec![leaf("x", "s1", &[])], inner, "x", true).await;
    let before = last_seq(&store, root_id);
    let raised = race_or_now(race, &store, root_id, "x", &["x"]);
    finish_run(&gate, &mut d, &store, root_id, "x").await;
    assert!(
        raised.load(AtomicOrdering::SeqCst),
        "the hook after the run end's hold read raised w"
    );
    assert!(has_decision(&store, root_id, "w"));

    let units = store.work_units_for(root_id).unwrap();
    let moves = moves_after(&store, root_id, "x", before);
    assert!(
        blocked_by_decision(&units, "x"),
        "x: the decision committed between the run end's hold read and its write holds x in the run end's write: {:?} {moves:?}",
        unit(&units, "x")
    );
    let shape: Vec<_> = moves.iter().map(|(f, t, _)| (*f, *t)).collect();
    assert_eq!(
        shape,
        vec![(Running, NeedsContinuation), (NeedsContinuation, Blocked)],
        "{moves:?}"
    );
    assert_eq!(moves[1].2, "decision", "{moves:?}");

    answer_w(&store, root_id, "x");
    assert_eq!(unit_status(&store, root_id, "x"), Some(NeedsContinuation));
    assert_replay_is_clean(&store);
}

/// (2) 表の 14（依存の昇格 `write_run_end_dependents`）× API の決定: unit a の run が done で終わり、a に依存する b を `pending` → `ready` に
/// 上げる（run の終わりの `decision.newly_ready`。a の行を読んだ時点の節点の行から組む）。run の終わりが a の止めの判定を読んだ
/// 後に、b を指す決定 w が commit される（決定の書き込みが `pending` の b を同じ transaction で止める）。run の終わりの書き込みの
/// 直後に b は `blocked(decision)` で、b の遷移は決定の書き込みの止め 1 つだけ（run の終わりが読んだ時点の古い行 `pending` から
/// 昇格・止めを書き戻さない）。答えると b は `pending` に戻り、走って done。
///
/// 基準の commit で落ちる形: run の終わりは、hook の前に読んだ b の行（`pending`）を `held_rows` に通し（`held_rows` の決定の読みは
/// hook の後なので w を見て止める）、既に `blocked(decision)` の b に `pending` → `blocked` の遷移をもう 1 つ書く（`from` が DB の
/// 状態と違う、外で読んだ行の書き戻し）。決定の書き込みが b を止めない形（`raise_decision_from`）では、`held_rows` が w を
/// 見て 1 回だけ止めるので落ちない。
#[tokio::test]
async fn needed_before_hold_race_run_end_promotion() {
    run_end_promotion(true).await;
}

/// (2) の本体。`race` でなければ決定 w を run を開く前に commit する（直した後の形の確認用）。
async fn run_end_promotion(race: bool) {
    let (_dirs, gate, store, root_id, mut d) = gated_tree(
        vec![leaf("a", "s1", &[]), leaf("b", "s1", &["a"])],
        DecisionAdapter::new(Vec::new()),
        "a",
        false,
    )
    .await;
    assert_eq!(unit_status(&store, root_id, "b"), Some(Pending));
    let before = last_seq(&store, root_id);
    let raised = {
        let store2 = store.clone();
        let raise = move || {
            assert_eq!(unit_status(&store2, root_id, "b"), Some(Pending));
            commit_decision(&store2, root_id, "w", &["b"]);
        };
        if race {
            arm(&AFTER_RUN_END_HOLD_READ, "a", raise)
        } else {
            raise();
            Arc::new(AtomicBool::new(true))
        }
    };
    finish_run(&gate, &mut d, &store, root_id, "a").await;
    assert!(raised.load(AtomicOrdering::SeqCst));
    assert_eq!(unit_status(&store, root_id, "a"), Some(Done));

    let units = store.work_units_for(root_id).unwrap();
    assert!(
        blocked_by_decision(&units, "b"),
        "b is held right after a's run end: {:?}",
        unit(&units, "b")
    );
    let moves = moves_after(&store, root_id, "b", before);
    assert_eq!(
        moves,
        vec![(Pending, Blocked, "decision".to_string())],
        "b: a's run end, written after w held b, does not write b again from the row it read before w (pending): {moves:?}"
    );

    answer_w(&store, root_id, "b");
    d.set_accepting_new_work(true);
    run_until_quiet(&mut d, &store, 1500).await;
    assert_eq!(unit_status(&store, root_id, "b"), Some(Done));
    assert_replay_is_clean(&store);
}

/// root の repo の上の WU `key` の worktree（`git worktree list` で WU の branch を持つもの）。
fn wu_tree(repo: &std::path::Path, root_id: TaskId, key: &str) -> std::path::PathBuf {
    let branch = format!(
        "branch refs/heads/{}",
        crate::integration::wu_branch(&root_id.to_string(), key)
    );
    let list = git_out(repo, &["worktree", "list", "--porcelain"]);
    list.split("\n\n")
        .find(|entry| entry.lines().any(|l| l == branch))
        .and_then(|entry| entry.lines().find_map(|l| l.strip_prefix("worktree ")))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| panic!("no worktree of {key}: {list}"))
}

/// (3)・(4) の共通: v2 の WU x（段 s1 の leaf。WU の作業ツリーを持つ）の run が done で終わる。x が走っている間に作業ツリーに
/// 未 commit の変更を置く。`race` なら決定 w（`needed_before: ["x"]`）を run の終わりが止めの判定を読んだ直後（hook）に、
/// そうでなければ run を開く前に commit する。run の終わりの直後に x は `blocked(decision)` で、`head_commit`・WU の branch の
/// HEAD は run の前のまま、`WorkUnitCommitted` が無く、変更は未 commit で残る。答えると x が走り直して done になり、その時点で
/// commit される。
async fn run_end_done(race: bool) {
    let (dirs, gate, store, root_id, mut d) = gated_tree(
        vec![leaf("x", "s1", &[])],
        DecisionAdapter::new(Vec::new()),
        "x",
        false,
    )
    .await;
    let tree = wu_tree(dirs[0].path(), root_id, "x");
    let head_before = git_out(&tree, &["rev-parse", "HEAD"]);
    let commit_before = unit(&store.work_units_for(root_id).unwrap(), "x")
        .head_commit
        .clone();
    std::fs::write(tree.join("draft.txt"), "draft\n").unwrap();
    let raised = race_or_now(race, &store, root_id, "x", &["x"]);
    finish_run(&gate, &mut d, &store, root_id, "x").await;
    assert!(raised.load(AtomicOrdering::SeqCst));

    let units = store.work_units_for(root_id).unwrap();
    let committed: Vec<_> = store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .filter(|(_, e)| matches!(e, Event::WorkUnitCommitted { key, .. } if key == "x"))
        .collect();
    assert!(
        blocked_by_decision(&units, "x"),
        "x is held right after its run end: {:?} committed {committed:?}",
        unit(&units, "x")
    );
    assert_eq!(unit(&units, "x").head_commit, commit_before);
    assert!(committed.is_empty(), "{committed:?}");
    assert_eq!(git_out(&tree, &["rev-parse", "HEAD"]), head_before);
    assert_eq!(
        git_out(&tree, &["status", "--porcelain"]),
        "?? draft.txt",
        "the change stays uncommitted in x's work tree"
    );

    answer_w(&store, root_id, "x");
    d.set_accepting_new_work(true);
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "x").status, Done);
    assert!(
        store
            .events_for(root_id)
            .unwrap()
            .iter()
            .any(|(_, e)| matches!(e, Event::WorkUnitCommitted { key, .. } if key == "x"))
    );
    assert_replay_is_clean(&store);
}

/// (3) 表の 14（`commit_work_unit`）× API の決定: 決定 w が run の終わりの止めの判定の読みと書きの間に commit される。
#[tokio::test]
async fn needed_before_hold_race_run_end_done() {
    run_end_done(true).await;
}

/// (4) 競合なし: (3) と同じ unit で、決定 w を run の終わりの前に commit しておく（直す前も後も通る）。
#[tokio::test]
async fn needed_before_hold_run_end_done_held() {
    run_end_done(false).await;
}

/// (5) 表の 13（子の done の写し）× API の決定: kind task の unit t の子が done で終わる。`reconcile_tree_units` が t の止めの
/// 判定を読んだ後・写しの書き込みの前に、t を指す決定 w が commit される。写しの直後に t は `done` でなく `blocked(decision)` で
/// （付記 2026-12-09 6.）、`WorkUnitCommitted` が無く、t に依存する z は `pending` のまま。答えると t は `running` に戻り、次の
/// 照合が同じ子の done を写す。
#[tokio::test]
async fn needed_before_hold_race_child_done() {
    child_done(true).await;
}

/// (5) の本体。`race` でなければ決定 w を子の run を開く前に commit する（直した後の形の確認用）。
async fn child_done(race: bool) {
    let (_dirs, _adapter, gated, store, root_id, mut d) = child_running(None).await;
    let before = last_seq(&store, root_id);
    let raised = if race {
        arm_decision(&AFTER_CHILD_DONE_HOLD_READ, &store, root_id, "t", &["t"])
    } else {
        commit_decision(&store, root_id, "w", &["t"]);
        Arc::new(AtomicBool::new(true))
    };
    gated.open("t", 1);
    tick_until(&mut d, &store, "t's child done read", |s| {
        unit_status(s, root_id, "t") != Some(Running)
    })
    .await;
    assert!(
        raised.load(AtomicOrdering::SeqCst),
        "the hook after the child done's hold read raised w"
    );

    let units = store.work_units_for(root_id).unwrap();
    let moves = moves_after(&store, root_id, "t", before);
    assert!(
        blocked_by_decision(&units, "t"),
        "t: the decision committed between the child done's hold read and its write holds t instead of mirroring done: {:?} {moves:?}",
        unit(&units, "t")
    );
    assert_eq!(moves, vec![(Running, Blocked, "decision".to_string())]);
    assert!(
        !store
            .events_for(root_id)
            .unwrap()
            .iter()
            .any(|(_, e)| matches!(e, Event::WorkUnitCommitted { key, .. } if key == "t"))
    );
    assert_eq!(unit_status(&store, root_id, "z"), Some(Pending));

    answer_w(&store, root_id, "t");
    run_until_quiet(&mut d, &store, 1500).await;
    assert_eq!(unit_status(&store, root_id, "t"), Some(Done));
    assert_replay_is_clean(&store);
}

/// (6) 表の 14（`integration_repair_exhaustion`）× API の決定: task の統合の repair の WU integration-repair-1 の run が、信用
/// できない結果（task の branch が repair の前の commit を含まない。`integration_repair_result_trusted` が偽）で done で終わる。
/// run の終わりがその WU の止めの判定を読んだ後に、WU を指す決定 w が commit される。run の終わりの直後に WU は
/// `blocked(decision)` で、`IntegrationRepairExhausted` が無く、task の worktree の HEAD と作業ツリーは run の前のまま
/// （repair の前の commit への巻き戻しが起きない）。
#[tokio::test]
async fn needed_before_hold_race_run_end_repair_untrusted() {
    const REPAIR: &str = "integration-repair-1";
    let (_repo, _ws, store, task, mut d, wt, before, _target) =
        super::super::target_sync::exhausted_fixture(super::super::done_adapter());
    git_out(&wt, &["reset", "--hard", "HEAD~1"]);
    let head = git_out(&wt, &["rev-parse", "HEAD"]);
    assert_ne!(head, before);
    let status = git_out(&wt, &["status", "--porcelain"]);
    let raised = arm_decision(&AFTER_RUN_END_HOLD_READ, &store, task.id, REPAIR, &[REPAIR]);
    run_until_idle(&mut d, 100).await;
    assert!(
        raised.load(AtomicOrdering::SeqCst),
        "the hook after the repair run end's hold read raised w"
    );

    let units = store.work_units_for(task.id).unwrap();
    let exhausted: Vec<_> = store
        .events_for(task.id)
        .unwrap()
        .into_iter()
        .filter(|(_, e)| matches!(e, Event::IntegrationRepairExhausted { .. }))
        .collect();
    assert!(
        blocked_by_decision(&units, REPAIR),
        "the repair is held right after its run end: {:?} exhausted {exhausted:?}",
        unit(&units, REPAIR)
    );
    assert!(exhausted.is_empty(), "{exhausted:?}");
    assert_eq!(
        git_out(&wt, &["rev-parse", "HEAD"]),
        head,
        "no rollback to the commit before the repair"
    );
    assert_eq!(git_out(&wt, &["status", "--porcelain"]), status);
    // replay（task・work unit・計画・run の行・決定）は DB と一致する（repair の行の止めと解放も replay と同じ）。
    assert_replay_is_clean(&store);
}

/// ADR 2026-12-13-tick-git-nfs-stall §30: (4) の WU の commit を tick の外の worker が作る形で、commit の git（`add -A`）が返らない間に
/// x を指す決定 w が commit される（待つ間の決定の止め）。git が返った後の確定は x を `blocked(decision)` にし、`WorkUnitCommitted` と
/// `head_commit` を書かず、記録の後の worker が作った commit を取り消す（その `reset --mixed` が返らない間も tick は返る）。取り消した後は
/// (4) と同じ（HEAD は run の前、変更は未 commit）で、取り消すはずの commit を採らない。答えると x が走り直して done になる。直す前の
/// code では確定の tick が `add -A` と `reset --mixed` を待ち、見張りが gate を開けて落ちる。
#[tokio::test]
async fn needed_before_hold_off_tick_commit_is_undone_after_a_decision_during_the_wait() {
    use super::super::tick_git_stall_cleanup::{GitGate, tick_waited_for_git};
    const AUTHOR: &str = "-c core.quotePath=false -c user.name=celeris -c user.email=celeris@localhost -c commit.gpgsign=false -c core.hooksPath=/dev/null";
    let (dirs, run_gate, store, root_id, mut d) = gated_tree(
        vec![leaf("x", "s1", &[])],
        DecisionAdapter::new(Vec::new()),
        "x",
        false,
    )
    .await;
    d.test_hooks.git_off_tick = true;
    let tree = wu_tree(dirs[0].path(), root_id, "x");
    let head_before = git_out(&tree, &["rev-parse", "HEAD"]);
    let commit_before = unit(&store.work_units_for(root_id).unwrap(), "x")
        .head_commit
        .clone();
    std::fs::write(tree.join("draft.txt"), "draft\n").unwrap();
    let git = GitGate::install(&format!(
        "{AUTHOR} add -A \"*|*\" {AUTHOR} reset --mixed -q"
    ));
    git.arm();
    run_gate.open("x", 1);
    let until_blocked = async |d: &mut Dispatcher, n: usize| {
        for round in 0..12_000 {
            assert!(
                !tick_waited_for_git(d, &git),
                "round {round}: the tick waited for git"
            );
            if git.blocked() >= n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("git never blocked {n} times: {:?}", git.blocked_args());
    };
    until_blocked(&mut d, 1).await;
    assert_eq!(
        unit_status(&store, root_id, "x"),
        Some(Running),
        "commit の答えまで run の終わりを書かない"
    );
    commit_decision(&store, root_id, "w", &["x"]);
    git.release(1);
    until_blocked(&mut d, 2).await;
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "x"), "{:?}", unit(&units, "x"));
    assert_eq!(unit(&units, "x").head_commit, commit_before);
    let committed = |store: &Arc<SqliteStore>| {
        store
            .events_for(root_id)
            .unwrap()
            .iter()
            .any(|(_, e)| matches!(e, Event::WorkUnitCommitted { key, .. } if key == "x"))
    };
    assert!(!committed(&store));
    assert_ne!(
        git_out(&tree, &["rev-parse", "HEAD"]),
        head_before,
        "取り消しの git が返るまで commit は残る"
    );
    git.release(1);
    d.coord.processes_mut().wu_finish_git().settle();
    assert_eq!(git_out(&tree, &["rev-parse", "HEAD"]), head_before);
    assert_eq!(git_out(&tree, &["status", "--porcelain"]), "?? draft.txt");
    git.disarm();
    drop(git);

    answer_w(&store, root_id, "x");
    d.test_hooks.git_off_tick = false;
    d.set_accepting_new_work(true);
    run_until_quiet(&mut d, &store, 1500).await;
    assert_eq!(
        unit(&store.work_units_for(root_id).unwrap(), "x").status,
        Done
    );
    assert!(committed(&store));
    assert_replay_is_clean(&store);
}
