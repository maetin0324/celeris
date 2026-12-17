//! 再現（task 01M9HW5CJNFFKVQNSQNE0C1HJB、unit repro-doc）: ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）
//! D4 の試験（接頭辞 `strategy_rewrite_approve_`）。
//!
//! 実 LLM の C11 new の再試行（2026-12-11 05:37Z〜05:52Z、raw `real-llm-pivot-stopped-20261211T0537Z`）で、文書 task の worker の
//! run が型に合わない v2 で `strategy-approve-v2` を出すと、受け付けなかった要求はまとめの決定 `rejected`（`needed_before: self`）
//! になって文書 task を止めた。書き直しの run は誰かがその決定を閉じたときだけ起き、driver の人の代役は答えない。
//!
//! ここでは [`strategy_doc_type`](super::strategy_doc_type) の作り（木を有効にした dispatcher、承認済みの v1、v2 を書く文書の
//! task）をそのまま使い、1 本目の run が `rejected_by` を文字列で書いた v2、2 本目の run が並びで書いた v2 を同じ成果物
//! `strategy/c11-pilot/v2.json`（同じ task の artifacts の同じ path。書き直しで上書きされる）に書き、どちらも `result.json` で
//! `strategy-approve-v2` を出す。試験はどの決定にも答えない。LLM・外部の通信は使わない。

use super::strategy_doc_type::{
    NOT_A_SEQUENCE, RejectedBy, SID, Setup, doc_sha256, rows_with_key, run_until_quiet,
    run_v2_writers, run_v2_writers_in, setup_with,
};
use super::*;
use serde_json::{Value, json};
use task_core::strategy;

/// v2 の文書の task の決定の行（key・状態・問いの先頭）。失敗の文に出す。
fn decision_rows(setup: &Setup) -> Vec<(String, task_core::DecisionStatus, String)> {
    setup
        .store
        .decisions_list(None)
        .unwrap()
        .into_iter()
        .filter(|r| r.task_id == setup.v2_task.id)
        .map(|r| {
            let head: String = r.request.question.chars().take(160).collect();
            (r.key, r.status, head)
        })
        .collect()
}

/// D4: worker が型に合わない v2 で `strategy-approve-v2` を出して受け付けられなかった後、同じ節点（同じ文書 task）の次の run が
/// 正しい v2 で `strategy-approve-v2` を出すと、受け付けなかった要求のまとめの決定（`rejected`）に誰も答えなくても、決定
/// `strategy-approve-v2`（open、問いは正しい v2 の sha256、出した run は 2 本目）が記録され人に出る。
///
/// 守る不変条件: 戦略の文書の検査だけで受け付けなかった承認の要求は書き手に返り、書き手の次の run が同じ版を書き直して
/// 承認の要求に進める。人（driver の代役を含む）が開いた `rejected` に答えることを、正しい v2 の承認の前提にしない
/// （代役の答える範囲は広げない）。正しい v2 の決定を作るには、先の型に合わない v2 が idempotency の key を占めないこと
/// （D3）も要る。
/// 既存の試験で検出できない理由: `strategy_doc_type` の試験は run を 1 本だけ走らせ、型に合わない文書の要求が決定に
/// ならないことと、型の合う文書の要求が決定になることを別々の task で見る。同じ task で書き直す 2 本目の run は無く、
/// まとめの決定 `rejected` の `needed_before: self` が次の run を止めることを検出しない。`nontree_decisions`・`tree_decisions`
/// はまとめの決定が人に出ること（ADR 2026-11-18-rejected-worker-decisions-reach-human）だけを見る。
#[tokio::test]
async fn strategy_rewrite_approve_valid_rewrite_reaches_human_without_answering_rejected() {
    let (setup, written) = run_v2_writers(&[RejectedBy::String, RejectedBy::List]).await;

    // 前提: 1 本目の run は型に合わない v2（`rejected_by` が文字列）を書き、その承認の要求は決定にならなかった。
    assert!(!written.is_empty(), "the first run wrote the invalid v2");
    let (bad_run, bad_bytes) = &written[0];
    let bad: Value = serde_json::from_slice(bad_bytes).unwrap();
    assert!(
        bad["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["rejected_by"].is_string()),
        "the first v2 writes rejected_by as a string"
    );
    let key = strategy::approval_decision_key(2);
    let bad_question = strategy::approval_question(SID, 2, &doc_sha256(bad_bytes));
    assert!(
        rows_with_key(&setup, &key)
            .iter()
            .all(|r| r.request.question != bad_question),
        "the invalid v2 never becomes {key}"
    );
    assert!(
        setup
            .store
            .events_for(setup.v2_task.id)
            .unwrap()
            .into_iter()
            .map(|(_, e)| serde_json::to_string(&e).unwrap())
            .any(|s| s.contains(bad_run.as_str()) && s.contains(NOT_A_SEQUENCE)),
        "the first run's events carry the type violation ({NOT_A_SEQUENCE})"
    );
    // 試験はどの決定にも答えていない。
    let rows = decision_rows(&setup);
    assert!(
        rows.iter()
            .all(|(_, status, _)| *status != task_core::DecisionStatus::Answered),
        "nobody answered: {rows:?}"
    );

    // 同じ文書 task の次の run が、開いた決定に答えなくても起き、正しい v2 を書く。
    assert_eq!(
        written.len(),
        2,
        "the next run of the same task rewrites v2 without anyone answering the rejected decision; \
         decision rows of the v2 task: {rows:?}"
    );
    let (good_run, good_bytes) = &written[1];
    let good: Value = serde_json::from_slice(good_bytes).unwrap();
    assert!(
        good["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| !c["rejected_by"].is_string()),
        "the second v2 writes rejected_by as a list"
    );
    assert_eq!(good["idempotency_key"], bad["idempotency_key"]);
    assert_eq!(
        good["idempotency_key"],
        json!(strategy::idempotency_key(SID, 2))
    );

    // 正しい v2 の承認の要求が決定 `strategy-approve-v2` になり、人に出る（open）。
    let approve = rows_with_key(&setup, &key);
    assert_eq!(approve.len(), 1, "{rows:?}");
    let row = &approve[0];
    assert_eq!(row.status, task_core::DecisionStatus::Open, "{rows:?}");
    assert_eq!(
        row.request.question,
        strategy::approval_question(SID, 2, &doc_sha256(good_bytes))
    );
    assert_eq!(
        row.request.raised_by.run_id.as_deref(),
        Some(good_run.as_str())
    );

    // D4（fix-key）: 文書の検査だけで受け付けなかった要求はまとめの決定 `rejected` にならず（人の受信箱に出さない）、
    // 理由は 1 本目の run の進行の 1 行に残る。
    assert!(
        rows.iter().all(|(key, _, _)| !key.starts_with("rejected")),
        "a strategy document check failure is returned to the writer, not escalated: {rows:?}"
    );
    let returned = setup
        .store
        .events_for(setup.v2_task.id)
        .unwrap()
        .into_iter()
        .map(|(_, e)| serde_json::to_string(&e).unwrap())
        .filter(|s| s.contains(bad_run.as_str()) && s.contains("pivot-fix4"))
        .count();
    assert!(
        returned >= 1,
        "the returned reason is a progress line of the first run"
    );
}

/// v2 の文書の task の `Transitioned` の (to, reason) の並び。
fn transitions(setup: &Setup) -> Vec<(Status, String)> {
    (setup
        .store
        .events_for(setup.v2_task.id)
        .unwrap()
        .into_iter())
    .filter_map(|(_, e)| match e {
        Event::Transitioned { to, reason, .. } => Some((to, reason)),
        _ => None,
    })
    .collect()
}

/// D8（leaf fix-atomic）: 木の節点でない計画の無い Execute の非対話の task（top-level の atomic の文書 task）の worker が、毎回
/// 型に合わない v2（`rejected_by` が文字列）で `strategy-approve-v2` を出すと、返しの run は task の `max_retries` まで retry
/// になり、`max_retries + 1` 本目の run で `WorkerQuestion` にして人に聞き、task は `blocked` で止まる。決定の行は作らず、
/// task は `reviewing`・`done` にならず、それ以上 run は起きない。
///
/// 守る不変条件: 返しの run の数は木の節点か否かに依らず task の `max_retries` で止まり、使い切れば人に聞く
/// （budget-unknown-cost-stops）。返した done の run は最終レビューに進まない（completion-not-self-reported）。
/// 既存の試験で検出できない理由: D4 の試験（上の `strategy_rewrite_approve_valid_rewrite_reaches_human_without_answering_rejected`）は
/// 2 本目の run で正しい v2 を書くので上限に届かない。消した D4 の置き換え（`Continue{advance}`）は `attempts` を増やさず、
/// 木の節点でない task には `tree_limit_hold_for` も掛からないので、型に合わない v2 を出し続ける書き手の run は止まらなかった
/// （直す前の code では、台本の 6 本の型に合わない v2 をすべて書いた後、台本の尽きた 7 本目の run が `WorkerDone` で
/// `reviewing` から `done` に進み、この試験は run の数の assert で落ちる）。
#[tokio::test]
async fn strategy_rewrite_approve_top_level_atomic_return_stops_at_max_retries() {
    const MAX_RETRIES: u32 = 2;
    let setup = setup_with(|dir| {
        let check = Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        };
        new_task(dir, check, MAX_RETRIES)
    });
    // 前提: 文書の task は木の節点でない（木の子 task でも /3 の計画を持つ root でもない）。
    assert!(setup.v2_task.tree.is_none());
    assert!(
        setup
            .store
            .execution_plan_active(setup.v2_task.id)
            .unwrap()
            .is_none()
    );
    // 台本は型に合わない v2 を上限より多く（6 本）用意する。上限で止まらなければ書き手は台本を書き尽くす。
    let shapes = [RejectedBy::String; 6];
    let (setup, written, mut d) = run_v2_writers_in(setup, None, &shapes).await;
    let task = setup.store.get(setup.v2_task.id).unwrap().unwrap();
    let moves = transitions(&setup);
    let runs = setup.store.runs_for_task(setup.v2_task.id).unwrap();

    assert_eq!(
        written.len(),
        MAX_RETRIES as usize + 1,
        "the returned runs stop at max_retries + 1; status {:?}, attempts {}, transitions {moves:?}",
        task.status,
        task.attempts
    );
    assert_eq!(runs.len(), MAX_RETRIES as usize + 1, "{moves:?}");
    assert_eq!(task.status, Status::Blocked, "{moves:?}");
    assert_eq!(task.attempts, MAX_RETRIES, "{moves:?}");
    let reasons: Vec<&str> = moves.iter().map(|(_, r)| r.as_str()).collect();
    assert_eq!(
        reasons.iter().filter(|r| **r == "worker_error").count(),
        MAX_RETRIES as usize,
        "{moves:?}"
    );
    assert_eq!(
        moves.last().map(|(to, r)| (*to, r.as_str())),
        Some((Status::Blocked, "worker_question")),
        "{moves:?}"
    );
    assert!(
        moves
            .iter()
            .all(|(to, _)| !matches!(to, Status::Reviewing | Status::Done | Status::Failed)),
        "the returned runs never reach review, done or failed: {moves:?}"
    );
    // 人に出る問いは上限と返した理由と出す前の検査を書く。
    let last_outcome = (setup
        .store
        .events_for(setup.v2_task.id)
        .unwrap()
        .into_iter()
        .rev())
    .find_map(|(_, e)| match e {
        Event::WorkerFinished {
            role: None,
            outcome,
            ..
        } => Some(outcome),
        _ => None,
    })
    .expect("a finished run");
    assert!(last_outcome.starts_with("question: "), "{last_outcome}");
    assert!(
        last_outcome.contains(&format!("max_retries = {MAX_RETRIES}"))
            && last_outcome.contains(NOT_A_SEQUENCE)
            && last_outcome.contains("celerisctl strategy check"),
        "{last_outcome}"
    );
    // 決定の行は 0（返した要求は決定にならず、まとめの `rejected` も開かない）。
    let rows = decision_rows(&setup);
    assert!(rows.is_empty(), "{rows:?}");

    // さらに回しても run は起きない（質問の答えまで止まる）。
    for _ in 0..40 {
        d.tick().unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    run_until_quiet(&mut d, &setup.store).await;
    d.abort_all_runs();
    assert_eq!(
        setup.store.runs_for_task(setup.v2_task.id).unwrap().len(),
        MAX_RETRIES as usize + 1
    );
    assert_eq!(
        setup.store.get(setup.v2_task.id).unwrap().unwrap().status,
        Status::Blocked
    );
}
