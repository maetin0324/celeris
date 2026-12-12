//! 再現（task 01M9HW5CJNFFKVQNSQNE0C1HJB、unit fix-leaf）: ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）
//! D7 の試験（接頭辞 `strategy_rewrite_approve_leaf_`）。
//!
//! 付記 D4 は文書の検査（`strategy_approval_check`）で落ちた `strategy-approve-v<n>` を決定にせず `returned` に入れた。atomic の
//! run の経路だけが `returned` を読み、leaf（WU）の run の経路は捨てたので、型に合わない v2 を出した leaf は決定にも書き手への
//! 返しにもならず、WU の check が通れば done になって木は最終レビューに進んだ（final review の設計の判定 worker-finish の指摘）。
//!
//! ここでは [`strategy_doc_type`](super::strategy_doc_type) の作り（承認済みの v1、v2 を書く文書の task）で、文書の task を木の
//! root（人の明示の compound）にし、planner の計画を leaf 1 つ（check `true`）の /3 の計画にする。leaf の 1 本目の run は
//! `rejected_by` を文字列で書いた v2、2 本目の run は並びで書いた v2 を同じ成果物 `strategy/c11-pilot/v2.json` に書き、どちらも
//! `result.json` で `strategy-approve-v2` を出す。試験はどの決定にも答えない。LLM・外部の通信は使わない。

use super::strategy_doc_type::{
    RejectedBy, SID, doc_sha256, rows_with_key, run_v2_writers_in, setup_with,
};
use super::tree::{leaf, stage, unit, unit_reasons, v3_plan};
use super::*;
use task_core::strategy;

/// 計画の leaf の key。
const LEAF: &str = "doc";

/// `run_id` の run の `WorkerFinished.outcome`。
fn finished_outcome(events: &[(u64, Event)], run_id: &str) -> String {
    events
        .iter()
        .find_map(|(_, e)| match e {
            Event::WorkerFinished {
                run_id: r, outcome, ..
            } if r == run_id => Some(outcome.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no WorkerFinished for {run_id}"))
}

/// 付記 D7: checks のある leaf の run が型に合わない v2（`rejected_by` が文字列）で `strategy-approve-v2` を出すと、check が通っても
/// leaf は done にならず、WU の retry（`retries` 1、`max_retries` 1）で `ready` に戻る。決定の行は作らず、木は統合にも最終レビューにも
/// 進まない。同じ leaf の次の run が 1 本だけ起き、その run の正しい v2 で決定 `strategy-approve-v2`（open、`needed_before` は leaf の
/// key、出した run は 2 本目）が開き、leaf は `blocked(decision)` で止まる。開いた `rejected` は無く、誰も答えない。
///
/// 守る不変条件: 文書の検査で返した承認の要求は leaf（WU）の run でも捨てない。返した run は WU を done にせず
/// （completion-not-self-reported）、WU の lease を外して既存の retry の数え（`max_retries`）に乗せる（lease-single-holder・
/// budget-unknown-cost-stops）。
/// 既存の試験で検出できない理由: `strategy_doc_type`・`strategy_rewrite_approve` の試験は文書の task を計画の無い atomic の task に
/// して atomic の経路（`run_settlement::settle_task_run_decisions`）だけを通す。`tree_decisions` の leaf の試験は形の誤りの `rejected`（人に出す決定）だけを
/// 見て、文書の検査で返した要求（決定の行を作らない）を leaf に出させない。
#[tokio::test]
async fn strategy_rewrite_approve_leaf_returned_request_retries_the_unit_then_valid_v2_holds_it() {
    let setup = setup_with(compound_task);
    let root_id = setup.v2_task.id;
    let plan = v3_plan(vec![stage("s1", false)], vec![leaf(LEAF, "s1", &[])]);
    let shapes = [RejectedBy::String, RejectedBy::List];
    let (setup, written, mut d) = run_v2_writers_in(setup, Some(plan), &shapes).await;

    let units = setup.store.work_units_for(root_id).unwrap();
    let events = setup.store.events_for(root_id).unwrap();
    let rows = setup.store.decisions_list(Some(root_id)).unwrap();
    let doc = unit(&units, LEAF);
    let reasons = unit_reasons(&events, LEAF);
    let keys: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
    assert!(!written.is_empty(), "the leaf wrote the invalid v2");
    let (bad_run, _) = &written[0];
    let first = finished_outcome(&events, bad_run);

    // 1 本目: 返した要求は WU を done にせず retry にする（check `true` は通る）。決定の行は作らない。
    assert_ne!(
        reasons.get(1).map(String::as_str),
        Some("completed"),
        "the returned request must not complete the leaf; reasons={reasons:?} outcome={first:?} units={units:?}"
    );
    assert_eq!(
        reasons.get(..2),
        Some(&["dispatch".to_string(), "retry".to_string()][..]),
        "{reasons:?}"
    );
    assert!(
        first.starts_with(&format!(
            "work_unit_retry: WorkUnit {LEAF} を最初からやり直します（1/1）。{}。理由: ",
            task_core::decision::RETURNED_PREFIX
        )),
        "{first}"
    );
    assert!(first.contains("strategy-approve-v2"), "{first}");
    assert!(
        events.iter().any(|(_, e)| matches!(
            e,
            Event::WorkUnitCheckFinished { run_id, pass: true, .. } if run_id == bad_run
        )),
        "the check of the first run ran and passed"
    );

    // 2 本目: 同じ leaf の次の run が正しい v2 を書き、決定 `strategy-approve-v2` が開いて leaf を止める。
    assert_eq!(written.len(), 2, "keys={keys:?} reasons={reasons:?}");
    let (good_run, good_bytes) = &written[1];
    let key = strategy::approval_decision_key(2);
    assert_eq!(keys, vec![key.as_str()], "no rejected row, only {key}");
    let row = &rows_with_key(&setup, &key)[0];
    assert_eq!(row.status, task_core::DecisionStatus::Open);
    assert_eq!(row.needed_before, vec![LEAF.to_string()]);
    assert_eq!(
        row.request.question,
        strategy::approval_question(SID, 2, &doc_sha256(good_bytes))
    );
    assert_eq!(
        row.request.raised_by.run_id.as_deref(),
        Some(good_run.as_str())
    );
    assert_eq!(reasons, vec!["dispatch", "retry", "dispatch", "decision"]);
    assert_eq!(doc.status, task_core::WorkUnitStatus::Blocked);
    assert_eq!(
        doc.blocked_reason,
        Some(task_core::WorkUnitBlockedReason::Decision)
    );
    assert_eq!((doc.runs, doc.retries), (2, 1));
    assert!(doc.lease_run_id.is_none(), "{doc:?}");

    // 木は統合にも最終レビューにも進まない。答えるまで run は起きない。
    assert_ne!(
        unit(&units, "integrate-s1").status,
        task_core::WorkUnitStatus::Done
    );
    assert!(
        !events.iter().any(|(_, e)| matches!(
            e,
            Event::Transitioned {
                to: Status::Reviewing | Status::Done,
                ..
            }
        )),
        "the root never went to the final review"
    );
    assert_eq!(
        setup.store.get(root_id).unwrap().unwrap().status,
        Status::Ready
    );
    for _ in 0..20 {
        d.tick().unwrap();
    }
    d.abort_all_runs();
    let units = setup.store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, LEAF).runs, 2, "no third run before the answer");
    assert_eq!(
        setup.store.runs_for_task(root_id).unwrap().len(),
        3,
        "planner + 2 leaf runs"
    );
}
