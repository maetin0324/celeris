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
    NOT_A_SEQUENCE, RejectedBy, SID, Setup, doc_sha256, rows_with_key, run_v2_writers,
};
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
