//! ADR 2026-12-16-objective-decision-loop D2・D3・付記 A4・A5 の試験（接頭辞 `decision_loop_objective_facts_`）。
//!
//! 守る不変条件: root の完了のまとめの facts が、提案ゼロでも未達・障害なら判断（adopt か hold）を求め、達成なら close を求め、
//! 同じ指紋の再送（reopen 後の再完了）は前の判断（close・reject・hold）で「判断済み」になり何も求めない。保留は違う指紋の
//! 失敗と期限の到来でだけ「再評価」になる。待ちと同じ署名の失敗の回数が出る。既存の root_done の試験は判断の表を読まず、
//! 「要判断」「達成」「判断済み」を出すことも出さないことも確かめていない。

use serde_json::json;
use task_core::objective_decisions::{
    AdoptedRootBinding, ObjectiveDecision, ObjectiveDecisionKind as Kind, ObjectiveEntry,
    ReevaluateWhen, append_tx, bind_adopted_root_tx,
};
use task_core::store::SqliteStore;
use task_core::{Criterion, Event, ProjectId, Status, Task, TaskId};
use time::OffsetDateTime;

use super::read_objectives;
use crate::root_done::{RootDoneInputs, collect, facts_block};

const REASON: &str = "check failed: cargo test exit 101 after 12s";

fn at(secs: i64) -> OffsetDateTime {
    OffsetDateTime::now_utc() + time::Duration::seconds(secs)
}

/// 案件の root（受け入れ条件は reviewer の 1 件）。`status` で保存する。
fn root(store: &SqliteStore, project: ProjectId, status: Status) -> Task {
    root_after(store, project, status, vec![])
}

fn root_after(
    store: &SqliteStore,
    project: ProjectId,
    status: Status,
    depends_on: Vec<TaskId>,
) -> Task {
    let spec = serde_json::from_value(json!({
        "title": "root", "objective": "o", "acceptance": [{"type": "command", "cmd": "true"}]
    }))
    .unwrap();
    let mut t = crate::add::build_task_with_roles(store, spec, &[], &[], at(0)).unwrap();
    t.project_id = Some(project);
    t.status = status;
    t.depends_on = depends_on;
    t.acceptance = vec![Criterion {
        text: "文書がある".into(),
        check: task_core::Check::Reviewer,
    }];
    store.create_task(&t, vec![]).unwrap();
    t
}

fn verdict(store: &SqliteStore, t: &Task, pass: bool) {
    store
        .append_event(
            t.id,
            &Event::ReviewVerdict {
                run_id: "rv".into(),
                criterion_idx: 0,
                pass,
                reason: "判定".into(),
            },
        )
        .unwrap();
}

fn transition(store: &SqliteStore, t: &Task, from: Status, to: Status, reason: &str) {
    store
        .append_event(
            t.id,
            &Event::Transitioned {
                from,
                to,
                reason: reason.into(),
            },
        )
        .unwrap();
}

fn decide(
    store: &SqliteStore,
    t: &Task,
    key: &str,
    kind: Kind,
    fps: &[String],
) -> ObjectiveDecision {
    decide_with(store, t, key, kind, fps, None)
}

fn decide_with(
    store: &SqliteStore,
    t: &Task,
    key: &str,
    kind: Kind,
    fps: &[String],
    when: Option<ReevaluateWhen>,
) -> ObjectiveDecision {
    let entry = ObjectiveEntry {
        project_id: t.project_id.unwrap().to_string(),
        objective_key: key.into(),
        kind,
        reason: format!("{} の理由", kind.as_str()),
        reevaluate_when: when,
        refs: vec![format!("root_done:{}", t.id)],
        fingerprints: fps.to_vec(),
        decided_by: "cos:thread".into(),
        thread_id: None,
        run_id: None,
    };
    store
        .write_tx(|tx| append_tx(tx, &entry, OffsetDateTime::now_utc()))
        .unwrap()
}

const NONE_LEFT: &str =
    "---\ntasks: [ID]\n---\n# 進捗\n\n## 未解決事項\n\nなし\n\n## 提案\n\nなし\n";
const UNRESOLVED: &str =
    "---\ntasks: [ID]\n---\n# 進捗\n\n## 未解決事項\n\n- flaky が残る\n\n## 提案\n\nなし\n";

/// dispatcher と同じ読み（`read_objectives` → `collect` → `facts_block`）。
fn block_at(store: &SqliteStore, t: &Task, progress: Option<&str>, now: OffsetDateTime) -> String {
    let task = store.get(t.id).unwrap().unwrap();
    let events = store.events_for(t.id).unwrap();
    let inputs = read_objectives(store, &task, &events, now).unwrap();
    let progress = progress.map(|p| p.replace("ID", &t.id.to_string()));
    let facts = collect(RootDoneInputs {
        task: &task,
        events: &events,
        delivery: None,
        children: &[],
        progress_markdown: progress.as_deref(),
        objectives: inputs.as_ref(),
    });
    facts_block(&facts, None)
}

fn block(store: &SqliteStore, t: &Task, progress: Option<&str>) -> String {
    block_at(store, t, progress, OffsetDateTime::now_utc())
}

fn done_fp(t: &Task) -> String {
    format!("root_done:{}", t.id)
}

fn sig(reason: &str) -> String {
    crate::project_budget::failure_event_signature(&Event::Transitioned {
        from: Status::Running,
        to: Status::Failed,
        reason: reason.into(),
    })
    .unwrap()
}

/// 提案ゼロでも、不合格の条件・未解決事項は「要判断（adopt か hold）」、障害（root の失敗）は署名ごとの「要判断」。
/// どちらも達成（close）を求めない。
#[test]
fn decision_loop_objective_facts_zero_proposals_with_unmet_or_incident_asks_for_a_judgment() {
    let store = SqliteStore::open_in_memory().unwrap();
    let p = ProjectId::new();
    let t = root(&store, p, Status::Done);
    verdict(&store, &t, false);
    transition(&store, &t, Status::Reviewing, Status::Done, "review_pass");
    let b = block(&store, &t, Some(UNRESOLVED));
    assert!(b.contains("提案: なし"), "{b}");
    assert!(
        b.contains(&format!(
            "- 要判断（adopt か hold）: 不合格の条件 0、未解決事項 1 行。鍵 goal:{}、指紋 {}",
            &t.id.to_string()[..12],
            done_fp(&t)
        )),
        "{b}"
    );
    assert!(!b.contains("達成（close を記録）"), "{b}");
    assert!(
        b.contains(&format!("  - {}（完了）: 判断なし", done_fp(&t))),
        "{b}"
    );

    // 障害: 失敗した root を reopen して全条件が合格で完了した。目的は達成、障害は別の判断を求める。
    let u = root(&store, p, Status::Done);
    transition(&store, &u, Status::Running, Status::Failed, REASON);
    transition(&store, &u, Status::Failed, Status::Ready, "reopen");
    verdict(&store, &u, true);
    transition(&store, &u, Status::Reviewing, Status::Done, "review_pass");
    let b = block(&store, &u, Some(NONE_LEFT));
    let s = sig(REASON);
    assert!(
        b.contains(&format!(
            "- 要判断（adopt か hold）: 障害（この root の失敗 1 回）。鍵 incident:{s}、指紋 {s}"
        )),
        "{b}"
    );
    assert!(b.contains(&format!("  - {s}（失敗）: 判断なし")), "{b}");
    assert!(b.contains("- 達成（close を記録）"), "{b}");
}

/// 全条件が合格で未解決事項なしは「達成（close を記録）」。close の後の再送（reopen 後の再完了）は「判断済み」で、
/// 達成も要判断も求めない。判定の記録が無い・進捗ファイルが無い完了は達成と扱わない（未確認）。
#[test]
fn decision_loop_objective_facts_achieved_asks_close_and_a_resend_after_close_is_decided() {
    let store = SqliteStore::open_in_memory().unwrap();
    let p = ProjectId::new();
    let t = root(&store, p, Status::Done);
    verdict(&store, &t, true);
    transition(&store, &t, Status::Reviewing, Status::Done, "review_pass");
    let b = block(&store, &t, Some(NONE_LEFT));
    let key = format!("goal:{}", &t.id.to_string()[..12]);
    assert!(
        b.contains(&format!(
            "- 達成（close を記録）: 全条件が合格で未解決事項なし。鍵 {key}、指紋 {}",
            done_fp(&t)
        )),
        "{b}"
    );
    assert!(!b.contains("要判断"), "{b}");

    decide(&store, &t, &key, Kind::Close, &[done_fp(&t)]);
    transition(&store, &t, Status::Done, Status::Ready, "reopen");
    transition(&store, &t, Status::Reviewing, Status::Done, "review_pass");
    let b = block(&store, &t, Some(NONE_LEFT));
    assert!(
        b.contains(&format!(
            "  - {}（完了）: 判断済み: {key} close close の理由",
            done_fp(&t)
        )),
        "{b}"
    );
    for word in ["達成（close を記録）", "要判断", "未確認（"] {
        assert!(!b.contains(word), "{word}: {b}");
    }
    assert!(b.contains("- 開いている目的: なし"), "{b}");

    // 進捗ファイルが無い・判定の記録が無い完了は達成と扱わない。
    let u = root(&store, p, Status::Done);
    transition(&store, &u, Status::Reviewing, Status::Done, "review_pass");
    let b = block(&store, &u, None);
    assert!(
        b.contains("- 未確認（達成とも未達とも決められない）: 進捗ファイルなし（未解決事項は不明）、判定の記録が無い条件 0"),
        "{b}"
    );
    assert!(!b.contains("達成（close を記録）"), "{b}");
}

/// hold の後の同じ指紋は「判断済み」（要判断を求めない）。hold の再評価条件に当たる違う署名の失敗（新しい証拠）と
/// 期限の到来は「再評価」になり、判断を求め直す。採用（adopt）の答えは「対応中」で、要判断を求めない。
#[test]
fn decision_loop_objective_facts_hold_settles_a_resend_and_reevaluates_on_evidence_and_deadline() {
    let store = SqliteStore::open_in_memory().unwrap();
    let p = ProjectId::new();
    let t = root(&store, p, Status::Done);
    verdict(&store, &t, false);
    transition(&store, &t, Status::Reviewing, Status::Done, "review_pass");
    let key = format!("goal:{}", &t.id.to_string()[..12]);
    decide_with(
        &store,
        &t,
        &key,
        Kind::Hold,
        &[done_fp(&t)],
        Some(ReevaluateWhen::Evidence(p.to_string())),
    );
    // 同じ指紋の再送（同じ未達のまま再完了）。
    transition(&store, &t, Status::Done, Status::Ready, "reopen");
    transition(&store, &t, Status::Reviewing, Status::Done, "review_pass");
    let b = block(&store, &t, Some(UNRESOLVED));
    assert!(
        b.contains(&format!(
            "  - {}（完了）: 判断済み: {key} hold hold の理由",
            done_fp(&t)
        )),
        "{b}"
    );
    assert!(!b.contains("要判断"), "{b}");
    assert!(b.contains(&format!("  - {key} hold hold の理由")), "{b}");

    // 違う署名の失敗（新しい証拠）: 保留の再評価と、新しい障害の判断を求める。
    transition(&store, &t, Status::Done, Status::Ready, "reopen");
    transition(&store, &t, Status::Running, Status::Failed, "disk full");
    transition(&store, &t, Status::Failed, Status::Ready, "reopen");
    transition(&store, &t, Status::Reviewing, Status::Done, "review_pass");
    let b = block(&store, &t, Some(UNRESOLVED));
    let s = sig("disk full");
    assert!(
        b.contains(&format!(
            "  - {}（完了）: 再評価: {key} 新しい証拠 {s}",
            done_fp(&t)
        )),
        "{b}"
    );
    assert!(
        b.contains(&format!(
            "- 要判断（adopt か hold）: 不合格の条件 0、未解決事項 1 行。鍵 {key}"
        )),
        "{b}"
    );
    assert!(b.contains(&format!("鍵 incident:{s}、指紋 {s}")), "{b}");

    // 期限の到来: 別の目的の hold の期限が来た（この root の指紋には答えていない）。
    let u = root(&store, p, Status::Done);
    verdict(&store, &u, true);
    transition(&store, &u, Status::Reviewing, Status::Done, "review_pass");
    let deadline = at(3600);
    decide_with(
        &store,
        &u,
        "goal:OTHER",
        Kind::Hold,
        &["proposal:OTHER:p1".into()],
        Some(ReevaluateWhen::Deadline(deadline)),
    );
    assert!(!block(&store, &u, Some(NONE_LEFT)).contains("再評価: goal:OTHER"));
    let b = block_at(&store, &u, Some(NONE_LEFT), at(7200));
    assert!(b.contains("- 再評価: goal:OTHER 期限 "), "{b}");

    // adopt の答えは対応中: 未達の再送でも要判断を求めない。
    decide(&store, &u, "goal:ADOPTED", Kind::Adopt, &[done_fp(&u)]);
    let b = block(&store, &u, Some(UNRESOLVED));
    assert!(
        b.contains(&format!(
            "  - {}（完了）: 対応中: goal:ADOPTED adopt adopt の理由",
            done_fp(&u)
        )),
        "{b}"
    );
    assert!(!b.contains("- 要判断"), "{b}");
}

/// 案件の待ち（blocked と DB の待ちのある root の数と id。ほかの案件・子 task・待ちの無い root は数えない）と、
/// 同じ署名の失敗の回数（`project_budget::same_failure_count`。数え始めはその指紋の最後の判断）。案件の無い root は
/// 記録先が無いと出る。
#[test]
fn decision_loop_objective_facts_waiting_roots_and_same_failure_counts() {
    let store = SqliteStore::open_in_memory().unwrap();
    let p = ProjectId::new();
    let blocked = root(&store, p, Status::Blocked);
    let running = root(&store, p, Status::Running);
    let dependent = root_after(&store, p, Status::Ready, vec![running.id]);
    let _other = root(&store, ProjectId::new(), Status::Blocked);
    let earlier = root(&store, p, Status::Failed);
    transition(&store, &earlier, Status::Running, Status::Failed, REASON);
    let t = root(&store, p, Status::Done);
    transition(&store, &t, Status::Running, Status::Failed, REASON);
    transition(&store, &t, Status::Failed, Status::Ready, "reopen");
    verdict(&store, &t, true);
    transition(&store, &t, Status::Reviewing, Status::Done, "review_pass");
    let b = block(&store, &t, Some(NONE_LEFT));
    let s = sig(REASON);
    assert!(
        b.contains(&format!("- 同じ署名の失敗の回数: {s} 2 回（全期間。root: ")),
        "{b}"
    );
    assert!(b.contains(&earlier.id.to_string()), "{b}");
    let waits = b
        .lines()
        .find(|l| l.starts_with("- 案件の待ち: "))
        .unwrap_or_default()
        .to_owned();
    assert!(
        waits.contains(&format!("{} blocked", blocked.id)),
        "{waits}"
    );
    assert!(waits.contains("2 件（blocked 1、waiting 1）"), "{waits}");
    assert!(
        waits.contains(&format!("{} waiting", dependent.id)),
        "{waits}"
    );
    assert!(!waits.contains(&running.id.to_string()), "{waits}");

    // 判断の後は数え直す: 前の 2 回は数えない。
    decide(
        &store,
        &t,
        &format!("incident:{s}"),
        Kind::Reject,
        std::slice::from_ref(&s),
    );
    let b = block(&store, &t, Some(NONE_LEFT));
    assert!(
        b.contains(&format!("- 同じ署名の失敗の回数: {s} 0 回（")),
        "{b}"
    );
    assert!(b.contains("の判断の後。root: なし）"), "{b}");

    // 案件の無い root。
    let mut lone = root(&store, p, Status::Done);
    lone.project_id = None;
    let facts = collect(RootDoneInputs {
        task: &lone,
        events: &[],
        delivery: None,
        children: &[],
        progress_markdown: None,
        objectives: read_objectives(&store, &lone, &[], at(0)).unwrap().as_ref(),
    });
    assert!(facts_block(&facts, None).contains("目的ごとの判断: 記録先なし（案件の無い root）"));
}

/// この root の指紋には進捗の提案（番号ごと）と `followups.json` の件名も並び、答えた判断のあるものだけが「判断済み」になる。
/// 提案が判断なしでも要判断にはしない（提案は材料で、未達ではない）。`adopt` の判断から作った root（付記 A1 の結び付き）と、
/// それを retry した後継の目的の鍵は、その判断の鍵になる（達成の close が、採用した目的を閉じる）。
#[test]
fn decision_loop_objective_facts_names_proposals_followups_and_the_adopted_key() {
    let store = SqliteStore::open_in_memory().unwrap();
    let p = ProjectId::new();
    let t = root(&store, p, Status::Done);
    verdict(&store, &t, true);
    let kept =
        "follow-up kept as a proposal (no person asked to file follow-ups; ADR-0098): W を足す";
    store
        .append_event(
            t.id,
            &serde_json::from_value(json!({
                "type": "worker_progress", "run_id": "w", "msg": kept
            }))
            .unwrap(),
        )
        .unwrap();
    transition(&store, &t, Status::Reviewing, Status::Done, "review_pass");
    let short = t.id.to_string()[..12].to_owned();
    let proposals = NONE_LEFT.replace("## 提案\n\nなし", "## 提案\n\n1. X を足す\n2. Y を消す");
    let first = format!("proposal:{short}:p1");
    decide(
        &store,
        &t,
        "goal:OLD",
        Kind::Reject,
        std::slice::from_ref(&first),
    );
    let b = block(&store, &t, Some(&proposals));
    for line in [
        format!("  - {first}（提案 1）: 判断済み: goal:OLD reject reject の理由"),
        format!("  - proposal:{short}:p2（提案 2）: 判断なし"),
        format!("  - followup:{short}:"),
        "（followups.json 1）: 判断なし".to_owned(),
        format!("- 達成（close を記録）: 全条件が合格で未解決事項なし。鍵 goal:{short}、"),
    ] {
        assert!(b.contains(&line), "{line}: {b}");
    }
    assert!(!b.contains("要判断"), "{b}");

    let adopt = decide(&store, &t, "incident:nfs-stall", Kind::Adopt, &[]);
    let adopted = root(&store, p, Status::Done);
    let bound = store
        .write_tx(|tx| bind_adopted_root_tx(tx, &adopt.id, &adopted, "h", at(0)))
        .unwrap();
    assert_eq!(bound, AdoptedRootBinding::Bound);
    let successor = root(&store, p, Status::Done);
    store
        .append_event(
            successor.id,
            &serde_json::from_value(json!({ "type": "retried", "from": adopted.id })).unwrap(),
        )
        .unwrap();
    for done in [&adopted, &successor] {
        verdict(&store, done, true);
        transition(&store, done, Status::Reviewing, Status::Done, "review_pass");
        let b = block(&store, done, Some(NONE_LEFT));
        assert!(
            b.contains(&format!(
                "- 達成（close を記録）: 全条件が合格で未解決事項なし。鍵 incident:nfs-stall、指紋 {}",
                done_fp(done)
            )),
            "{b}"
        );
    }
}
