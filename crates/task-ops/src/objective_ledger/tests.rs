//! ADR 2026-12-16-objective-decision-loop D2・付記 A3・A5・A6・A7 の試験（接頭辞 `decision_loop_objective_ledger_`）。
//!
//! 守る不変条件: 同じ指紋の再送は前の判断（close・reject・hold）と照合されて新しい件にならず、判断の無いもの・違う指紋は
//! 判断済みにならない。再評価は保留の条件に当たったときだけ来て、同じ鍵の新しい判断で扱い済みになる。既存の試験は
//! 判断の書き込み（`task_core::objective_decisions`）と、判断を読まない `triage_match` だけを見ていて、照合を見ない。

use serde_json::json;
use task_core::ProjectId;
use task_core::decision::{
    CostOfReversal, DecisionKind, DecisionOption, DecisionOrigin, DecisionRaisedBy,
    DecisionRequest, DecisionStatus,
};
use task_core::objective_decisions::{ObjectiveEntry, append_tx};
use task_core::store::IdempotencyClaim;
use task_core::tree::{ParentUnit, TreeInfo};

use super::*;
use crate::project_budget::failure_signature;
use crate::triage_match::{MatchInput, OBJECTIVE_DECIDED, OBJECTIVE_REEVALUATE, match_item};

const KEY: &str = "goal:01MA0AD5A8CJ";
const REASON: &str = "check failed: cargo test exit 101 after 12s";

fn at(secs: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_797_000_000 + secs).unwrap()
}

fn store() -> SqliteStore {
    SqliteStore::open_in_memory().unwrap()
}

fn entry(project: &str, key: &str, kind: Kind, fingerprints: &[&str]) -> ObjectiveEntry {
    ObjectiveEntry {
        project_id: project.into(),
        objective_key: key.into(),
        kind,
        reason: "原因は直した。\n同じ失敗は調べ済み".into(),
        reevaluate_when: (kind == Kind::Hold).then(|| ReevaluateWhen::Deadline(at(1_000_000))),
        refs: vec!["root_done:01MA0AD5A8CJNY7HST91Y91X4N".into()],
        fingerprints: fingerprints.iter().map(|f| (*f).to_owned()).collect(),
        decided_by: "cos:thread-1".into(),
        thread_id: None,
        run_id: None,
    }
}

fn hold(project: &str, fingerprints: &[&str], when: ReevaluateWhen) -> ObjectiveEntry {
    ObjectiveEntry {
        reevaluate_when: Some(when),
        ..entry(project, KEY, Kind::Hold, fingerprints)
    }
}

/// 書いた順の判断の一覧（`secs` の順に並べて渡す）。
fn decided(entries: Vec<(i64, ObjectiveEntry)>) -> Vec<ObjectiveDecision> {
    entries
        .into_iter()
        .enumerate()
        .map(|(i, (secs, entry))| ObjectiveDecision {
            id: format!("d{i}"),
            entry,
            human_epoch: None,
            created_at: at(secs),
        })
        .collect()
}

fn record(s: &SqliteStore, e: &ObjectiveEntry, secs: i64) -> ObjectiveDecision {
    s.write_tx(|tx| append_tx(tx, e, at(secs))).unwrap()
}

fn occurrence(secs: i64, fingerprint: &str, scopes: &[&str]) -> Occurrence {
    Occurrence {
        at: at(secs),
        fingerprints: vec![fingerprint.into()],
        evidence_scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn new_task(project: ProjectId, status: Status, title: &str) -> Task {
    let spec = serde_json::from_value(json!({
        "title": title, "objective": "o", "acceptance": [{"type": "command", "cmd": "true"}]
    }))
    .unwrap();
    let mut t =
        crate::add::build_task_with_roles(&store(), spec, &[], &[], at(0)).expect("a valid task");
    t.project_id = Some(project);
    t.status = status;
    t
}

fn saved(s: &SqliteStore, t: Task) -> Task {
    s.create_task(&t, vec![]).unwrap();
    t
}

fn failure(reason: &str) -> Event {
    Event::Transitioned {
        from: Status::Running,
        to: Status::Failed,
        reason: reason.into(),
    }
}

fn fail(s: &SqliteStore, t: &Task, reason: &str, secs: i64) {
    s.write_tx::<_, StoreError, _>(|tx| {
        SqliteStore::append_event_tx_at(tx, t.id, &failure(reason), at(secs))
    })
    .unwrap();
}

/// `secs` に `reason` で失敗した task と、その受信箱の件の id。
fn failed(s: &SqliteStore, t: Task, reason: &str, secs: i64) -> (Task, String) {
    let t = saved(s, t);
    fail(s, &t, reason, secs);
    let key = format!("failed-{}-20261216000000", t.id);
    (t, key)
}

fn signature(reason: &str) -> String {
    fingerprint_of(FingerprintSource::Failure(&failure(reason))).unwrap()
}

fn bind_key(s: &SqliteStore, key: &str, task: &Task) {
    let claim = IdempotencyClaim {
        key: key.into(),
        operation: "task.create".into(),
        request_hash: "h".into(),
    };
    s.idempotency_bind_existing(&claim, &task.id.to_string(), "2026-12-16T00:00:00Z")
        .unwrap();
}

/// 木の root（または子）`task` が出した決定。受信箱の件の id を返す。
fn ask(s: &SqliteStore, task: &Task, question: &str) -> String {
    let id = TaskId::new().to_string();
    let option = |key: &str| DecisionOption {
        key: key.into(),
        label: key.into(),
        consequence: None,
    };
    let request = DecisionRequest {
        id: id.clone(),
        key: "file-proposal".into(),
        kind: DecisionKind::Choice,
        question: question.into(),
        options: vec![option("file"), option("hold")],
        recommended: "file".into(),
        cost_of_reversal: CostOfReversal::Low,
        cost_note: None,
        needed_before: vec!["self".into()],
        path: vec![],
        raised_by: DecisionRaisedBy {
            task_id: task.id,
            run_id: None,
            origin: DecisionOrigin::Worker,
        },
        status: DecisionStatus::Open,
        answer: None,
        withdrawn_reason: None,
    };
    s.append_event(
        task.id,
        &Event::DecisionRequested {
            decision: Box::new(request),
        },
    )
    .unwrap();
    format!("decision-{id}")
}

fn fingerprints(s: &SqliteStore, kind: &str, key: &str) -> Vec<Vec<String>> {
    item_fingerprints(s, kind, key)
        .unwrap()
        .into_iter()
        .map(|o| o.occurrence.fingerprints)
        .collect()
}

/// `triage_match` の objective の候補（種類と、記録の 1 行）。
fn candidates(s: &SqliteStore, kind: &str, key: &str, now: i64) -> Vec<(String, String)> {
    let input = MatchInput {
        source_kind: kind,
        source_key: key,
        title: "件",
        body: "",
        project_id: None,
        recommended: None,
    };
    match_item(s, input, at(now))
        .unwrap()
        .candidates
        .into_iter()
        .filter_map(|c| Some((c.category, c.decision?)))
        .collect()
}

// ---- 純粋な読み取り ----

#[test]
fn decision_loop_objective_ledger_reads_the_last_decision_of_each_key() {
    let ds = decided(vec![
        (0, entry("p", "goal:A", Kind::Adopt, &[])),
        (1, entry("p", "incident:B", Kind::Reject, &[])),
        (2, entry("p", "goal:C", Kind::Hold, &[])),
        (3, entry("p", "goal:A", Kind::Close, &[])),
        (4, entry("p", "incident:B", Kind::Integrate, &[])),
        // 同じ時刻の 2 件は書いた順。
        (4, entry("p", "outcome:D", Kind::Close, &[])),
        (4, entry("p", "outcome:D", Kind::Adopt, &[])),
    ]);
    let latest: Vec<(&str, Kind)> = latest_by_key(&ds)
        .into_iter()
        .map(|(k, d)| (k, d.entry.kind))
        .collect();
    assert_eq!(
        latest,
        [
            ("goal:A", Kind::Close),
            ("goal:C", Kind::Hold),
            ("incident:B", Kind::Integrate),
            ("outcome:D", Kind::Adopt),
        ]
    );
    let open: Vec<&str> = open_objectives(&ds)
        .into_iter()
        .map(|d| d.entry.objective_key.as_str())
        .collect();
    assert_eq!(open, ["goal:C", "incident:B", "outcome:D"]);
    assert!(open_objectives(&[]).is_empty());
}

#[test]
fn decision_loop_objective_ledger_fingerprints_use_the_existing_keys() {
    let root: TaskId = "01M9R6N4KZH4GBNCC9F5RAY3WN".parse().unwrap();
    let of = |s: FingerprintSource<'_>| fingerprint_of(s);
    assert_eq!(
        of(FingerprintSource::IdempotencyKey("cos:file-1")).as_deref(),
        Some("cos:file-1")
    );
    // 失敗の署名は controller の guard（`project_budget`）と同じ種類・同じ関数。
    assert_eq!(
        of(FingerprintSource::Failure(&failure(REASON))),
        Some(failure_signature("root_failed", REASON))
    );
    assert_eq!(
        of(FingerprintSource::Failure(&failure("review_fail"))),
        Some(failure_signature("review_failed", "review_fail"))
    );
    let retried = Event::Transitioned {
        from: Status::Running,
        to: Status::Ready,
        reason: REASON.into(),
    };
    assert_eq!(of(FingerprintSource::Failure(&retried)), None);
    assert_eq!(
        of(FingerprintSource::HealthDebt("size:src/a.rs")).as_deref(),
        Some("size:src/a.rs")
    );
    assert_eq!(
        of(FingerprintSource::RootDone(root)).as_deref(),
        Some("root_done:01M9R6N4KZH4GBNCC9F5RAY3WN")
    );
    // timeline の fixture と同じ形。
    assert_eq!(
        of(FingerprintSource::Proposal { root, number: 3 }).as_deref(),
        Some("proposal:01M9R6N4KZH4:p3")
    );
    let followup = of(FingerprintSource::Followup {
        root,
        title: " 後続の件名 ",
    })
    .unwrap();
    assert_eq!(
        of(FingerprintSource::Followup {
            root,
            title: "後続の件名"
        })
        .as_ref(),
        Some(&followup)
    );
    let hash = followup.strip_prefix("followup:01M9R6N4KZH4:").unwrap();
    assert!(hash.len() == 12 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
}

#[test]
fn decision_loop_objective_ledger_settles_a_resend_only_by_close_reject_hold() {
    let f = vec!["sig".to_owned()];
    for (kind, settled) in [
        (Kind::Close, true),
        (Kind::Reject, true),
        (Kind::Hold, true),
        (Kind::Adopt, false),
        (Kind::Integrate, false),
    ] {
        let ds = decided(vec![(0, entry("p", KEY, kind, &["sig"]))]);
        assert_eq!(settled_answer(&ds, &f).is_some(), settled, "{kind:?}");
        assert!(settled_answer(&ds, &["other".into()]).is_none());
        assert!(settled_answer(&ds, &[]).is_none());
    }
    // 指紋に答えた最後の判断が決める。同じ鍵のほかの指紋への判断では変わらない。
    let mut entries = vec![
        (0, entry("p", KEY, Kind::Reject, &["sig"])),
        (1, entry("p", KEY, Kind::Adopt, &["other"])),
    ];
    let ds = decided(entries.clone());
    assert_eq!(settled_answer(&ds, &f).unwrap().id, "d0");
    entries.push((2, entry("p", "goal:E", Kind::Adopt, &["sig"])));
    let ds = decided(entries);
    assert!(settled_answer(&ds, &f).is_none());
    assert_eq!(last_answer(&ds, &f).unwrap().id, "d2");
}

#[test]
fn decision_loop_objective_ledger_reevaluates_a_hold_only_on_its_condition() {
    let due = |when: ReevaluateWhen, occurrences: &[Occurrence], now: i64| {
        let ds = decided(vec![(10, hold("p", &["sig"], when))]);
        due_reevaluations(&ds, occurrences, at(now))
            .into_iter()
            .map(|d| d.hit)
            .next()
    };
    let fingerprint = || ReevaluateWhen::Fingerprint("sig".into());
    let evidence = || ReevaluateWhen::Evidence("p".into());

    // fingerprint: 保留より後の同じ指紋だけ。
    assert_eq!(
        due(fingerprint(), &[occurrence(11, "sig", &[])], 20),
        Some(ReevaluationHit::Fingerprint {
            fingerprint: "sig".into(),
            at: at(11)
        })
    );
    assert_eq!(due(fingerprint(), &[occurrence(9, "sig", &[])], 20), None);
    assert_eq!(due(fingerprint(), &[occurrence(10, "sig", &[])], 20), None);
    assert_eq!(
        due(fingerprint(), &[occurrence(11, "new", &["p"])], 20),
        None
    );

    // evidence: 範囲の中の、保留が答えていない指紋の証拠だけ。材料の順に依らず最初の当たり。
    assert_eq!(
        due(
            evidence(),
            &[
                occurrence(13, "later", &["p"]),
                occurrence(12, "new", &["p", "r"])
            ],
            20
        ),
        Some(ReevaluationHit::Evidence {
            scope: "p".into(),
            fingerprint: "new".into(),
            at: at(12)
        })
    );
    for miss in [
        occurrence(12, "sig", &["p"]),
        occurrence(9, "new", &["p"]),
        occurrence(12, "new", &["other"]),
        occurrence(12, "new", &[]),
    ] {
        assert_eq!(due(evidence(), std::slice::from_ref(&miss), 20), None);
    }

    // deadline: 期限が now 以前。出来事は要らない。
    let deadline = || ReevaluateWhen::Deadline(at(30));
    assert_eq!(due(deadline(), &[], 29), None);
    assert_eq!(
        due(deadline(), &[], 30),
        Some(ReevaluationHit::Deadline(at(30)))
    );
}

#[test]
fn decision_loop_objective_ledger_a_newer_decision_handles_the_hit() {
    let hit = [occurrence(20, "new", &["p"])];
    let held = (
        10,
        hold("p", &["sig"], ReevaluateWhen::Evidence("p".into())),
    );
    // 記録しない間は、`now` が進んでも同じ当たりが出続ける。
    let ds = decided(vec![held.clone()]);
    for now in [20, 30, 1_000] {
        assert_eq!(due_reevaluations(&ds, &hit, at(now)).len(), 1, "{now}");
    }
    // ほかの鍵の判断では扱い済みにならない。
    let ds = decided(vec![
        held.clone(),
        (30, entry("p", "goal:E", Kind::Reject, &["new"])),
    ]);
    assert_eq!(due_reevaluations(&ds, &hit, at(40)).len(), 1);
    for kind in [Kind::Adopt, Kind::Reject, Kind::Close, Kind::Integrate] {
        let ds = decided(vec![held.clone(), (30, entry("p", KEY, kind, &[]))]);
        assert!(due_reevaluations(&ds, &hit, at(40)).is_empty(), "{kind:?}");
    }
    // 新しい保留は前の当たりを扱い済みにし、その後の当たりをまた数える。
    let ds = decided(vec![
        held,
        (
            30,
            hold("p", &["sig"], ReevaluateWhen::Evidence("p".into())),
        ),
    ]);
    assert!(due_reevaluations(&ds, &hit, at(40)).is_empty());
    let again = [hit[0].clone(), occurrence(35, "new", &["p"])];
    let due = due_reevaluations(&ds, &again, at(40));
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].hold.id, "d1");
}

/// まとめて出る件の 1 件が保留の再評価に当たれば、その保留を理由に同じ件を判断済みとは言わない。
#[test]
fn decision_loop_objective_ledger_a_due_hold_is_not_also_decided() {
    let item = |o: Occurrence| ItemOccurrence {
        project_id: "p".into(),
        occurrence: o,
    };
    let held = item(occurrence(5, "sig", &["p"]));
    let new = item(occurrence(20, "new", &["p"]));
    let decisions = BTreeMap::from([(
        "p".to_owned(),
        decided(vec![
            (
                10,
                hold("p", &["sig"], ReevaluateWhen::Evidence("p".into())),
            ),
            (11, entry("p", "goal:E", Kind::Reject, &["new"])),
        ]),
    )]);
    let ids = |found: ItemObjectives| -> (Vec<String>, Vec<String>) {
        (
            found.decided.into_iter().map(|d| d.id).collect(),
            found.due.into_iter().map(|d| d.hold.id).collect(),
        )
    };
    let own = |items: &[ItemOccurrence]| ids(match_occurrences(items, &decisions, at(30)));
    let (d0, d1) = ("d0".to_owned(), "d1".to_owned());
    assert_eq!(own(std::slice::from_ref(&held)), (vec![d0.clone()], vec![]));
    assert_eq!(
        own(std::slice::from_ref(&new)),
        (vec![d1], vec![d0.clone()])
    );
    for items in [[held.clone(), new.clone()], [new, held]] {
        assert_eq!(own(&items), (vec![], vec![d0.clone()]));
    }
}

// ---- 受信箱の件の指紋 ----

#[test]
fn decision_loop_objective_ledger_failed_item_is_the_last_failure() {
    let s = store();
    let p = ProjectId::new();
    let (t, key) = failed(&s, new_task(p, Status::Failed, "t"), "build failed", 1);
    fail(&s, &t, REASON, 2);
    let found = item_fingerprints(&s, "failed", &key).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].project_id, p.to_string());
    assert_eq!(found[0].occurrence.at, at(2));
    assert_eq!(found[0].occurrence.fingerprints, [signature(REASON)]);
    assert_eq!(
        found[0].occurrence.evidence_scopes,
        BTreeSet::from([p.to_string(), t.id.to_string()])
    );
    // もう failed でない task の件、ほかの種類、知らない件は指紋を持たない。
    let (_, gone) = failed(&s, new_task(p, Status::Ready, "t"), REASON, 1);
    for (kind, key) in [
        ("failed", gone.as_str()),
        ("failed", "failed-unknown"),
        ("question", key.as_str()),
        ("notice", ""),
        ("draft_accept", "draft_accept-unknown"),
        ("decision", "decision-unknown"),
    ] {
        assert!(fingerprints(&s, kind, key).is_empty(), "{kind} {key}");
    }
}

#[test]
fn decision_loop_objective_ledger_draft_item_names_its_keys_findings_and_followups() {
    let s = store();
    let p = ProjectId::new();
    let root = saved(&s, new_task(p, Status::Done, "root"));
    let mut child = new_task(p, Status::Done, "child");
    child.parent_id = Some(root.id);
    let child = saved(&s, child);

    let health = saved(&s, new_task(p, Status::Draft, "[health debt]"));
    let key = crate::health_debt::debt_key("01REPO", "size:module:src/a.rs", "abc123");
    bind_key(&s, &key, &health);
    let followup = new_task(p, Status::Draft, "後続の件名");
    s.create_task_with_origin(
        &followup,
        Some(CreatedOrigin::WorkerRun {
            task_id: child.id,
            run_id: "run-1".into(),
        }),
        vec![],
    )
    .unwrap();
    let mut nested = new_task(p, Status::Draft, "委譲の子");
    nested.parent_id = Some(root.id);
    let nested = saved(&s, nested);
    bind_key(&s, "cos:file-1", &nested);

    let mut direct = fingerprints(&s, "draft_accept", "draft_accept-root");
    direct.sort();
    let followup_of_root = fingerprint_of(FingerprintSource::Followup {
        root: root.id,
        title: "後続の件名",
    })
    .unwrap();
    let mut expected = vec![
        vec![key, "size:module:src/a.rs".to_owned()],
        vec![followup_of_root],
    ];
    expected.sort();
    assert_eq!(direct, expected);
    assert_eq!(
        fingerprints(&s, "draft_accept", &format!("draft_accept-{}", root.id)),
        [["cos:file-1"]]
    );
    // 証拠になるのは health の指摘だけ。
    let scopes: Vec<bool> = item_fingerprints(&s, "draft_accept", "draft_accept-root")
        .unwrap()
        .iter()
        .map(|o| o.occurrence.evidence_scopes.contains(&p.to_string()))
        .collect();
    assert_eq!(scopes.iter().filter(|e| **e).count(), 1);
}

#[test]
fn decision_loop_objective_ledger_decision_item_names_the_proposals_it_asks_about() {
    let s = store();
    let p = ProjectId::new();
    let root = saved(&s, new_task(p, Status::Running, "root"));
    let own = |n: usize| {
        fingerprint_of(FingerprintSource::Proposal {
            root: root.id,
            number: n,
        })
        .unwrap()
    };
    let key = ask(&s, &root, "進捗の提案 2・3 を起票するか");
    assert_eq!(
        fingerprints(&s, "decision", &key),
        [[own(2)], [own(3)]],
        "one occurrence per proposal"
    );
    for (question, expected) in [
        ("提案6を起票するか", vec![own(6)]),
        (
            "`01M9XHZM5SNRHHR5EEKJDF533M` の提案 6、7 を後続の task にするか",
            vec![
                "proposal:01M9XHZM5SNR:p6".to_owned(),
                "proposal:01M9XHZM5SNR:p7".to_owned(),
            ],
        ),
        (
            "proposal:01M9R6N4KZH4:p1 を採るか",
            vec!["proposal:01M9R6N4KZH4:p1".to_owned()],
        ),
        // 提案を名指さない問いと、持ち主・番号を決められない書き方は指紋を持たない。
        ("write set を広げるか", vec![]),
        ("提案を起票するか", vec![]),
        ("提案 4 の提案 1 を起票するか", vec![]),
        ("提案 3 件を起票するか", vec![]),
        ("別の案件の提案 1 を起票するか", vec![]),
    ] {
        assert_eq!(named_proposals(question, root.id), expected, "{question}");
    }
}

#[test]
fn decision_loop_objective_ledger_evidence_scope_follows_the_tree_and_retries() {
    let s = store();
    let p = ProjectId::new();
    let root = saved(&s, new_task(p, Status::Failed, "root"));
    let other = saved(&s, new_task(p, Status::Running, "other"));
    let unit = |parent: &Task| {
        let mut t = new_task(p, Status::Failed, "child");
        t.parent_id = Some(parent.id);
        t.tree = Some(TreeInfo::child_of(
            parent,
            ParentUnit {
                task_id: parent.id,
                plan_id: "p".into(),
                unit_key: "u".into(),
                stage: "s".into(),
                attempt: 1,
            },
            None,
        ));
        t
    };
    // root を retry した後継の、木の子の失敗。
    let successor = new_task(p, Status::Running, "root");
    s.retry_task(root.id, &successor, "cos:run-2").unwrap();
    let (child, key) = failed(&s, unit(&successor), REASON, 20);
    let scopes = evidence_scopes(&s, &child).unwrap();
    assert_eq!(
        scopes,
        [
            p.to_string(),
            root.id.to_string(),
            successor.id.to_string(),
            child.id.to_string()
        ]
        .into_iter()
        .collect()
    );
    // root の id を範囲にした保留は当たり、違う root の保留は当たらない。
    let p = p.to_string();
    let of = |scope: &Task, key: &str| ObjectiveEntry {
        objective_key: key.into(),
        ..hold(&p, &[], ReevaluateWhen::Evidence(scope.id.to_string()))
    };
    record(&s, &of(&root, "goal:ROOT"), 10);
    record(&s, &of(&other, "goal:OTHER"), 10);
    let due = item_objectives(&s, "failed", &key, at(30)).unwrap().due;
    let keys: Vec<&str> = due
        .iter()
        .map(|d| d.hold.entry.objective_key.as_str())
        .collect();
    assert_eq!(keys, ["goal:ROOT"]);
}

// ---- triage の候補 ----

#[test]
fn decision_loop_objective_ledger_triage_marks_a_decided_failure() {
    for kind in [Kind::Close, Kind::Reject, Kind::Hold] {
        let s = store();
        let p = ProjectId::new();
        let id = p.to_string();
        let (_, first) = failed(&s, new_task(p, Status::Failed, "t"), REASON, 1);
        assert!(
            candidates(&s, "failed", &first, 2).is_empty(),
            "no decision yet"
        );
        record(&s, &entry(&id, KEY, kind, &[&signature(REASON)]), 10);
        // 同じ失敗の再送（別の task、数字だけ違う理由）も同じ判断で閉じられる。
        let again = "check failed: cargo test exit 101 after 9s";
        let (_, second) = failed(&s, new_task(p, Status::Failed, "t2"), again, 20);
        let expected = (
            OBJECTIVE_DECIDED.to_owned(),
            format!(
                "判断済み: {KEY} {} 原因は直した。 同じ失敗は調べ済み",
                kind.as_str()
            ),
        );
        for key in [&first, &second] {
            assert_eq!(
                candidates(&s, "failed", key, 30),
                std::slice::from_ref(&expected)
            );
        }
        // 違う失敗と、ほかの案件の同じ失敗は判断済みでない。
        let (_, new) = failed(&s, new_task(p, Status::Failed, "t3"), "build failed", 20);
        assert!(candidates(&s, "failed", &new, 30).is_empty());
        let (_, elsewhere) = failed(
            &s,
            new_task(ProjectId::new(), Status::Failed, "t4"),
            REASON,
            20,
        );
        assert!(candidates(&s, "failed", &elsewhere, 30).is_empty());
        // 起票を認めた後は判断済みでない。
        record(&s, &entry(&id, KEY, Kind::Adopt, &[&signature(REASON)]), 40);
        assert!(candidates(&s, "failed", &second, 50).is_empty());
    }
}

#[test]
fn decision_loop_objective_ledger_triage_reevaluates_a_due_hold() {
    let s = store();
    let p = ProjectId::new();
    let id = p.to_string();
    let sig = signature(REASON);
    let (_, held) = failed(&s, new_task(p, Status::Failed, "t"), REASON, 1);
    record(
        &s,
        &hold(&id, &[&sig], ReevaluateWhen::Evidence(id.clone())),
        10,
    );
    // 保留した失敗そのものと、その再送は判断済みのまま。
    let (_, resent) = failed(&s, new_task(p, Status::Failed, "t2"), REASON, 20);
    for key in [&held, &resent] {
        let c = candidates(&s, "failed", key, 30);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].0, OBJECTIVE_DECIDED);
    }
    // 違う署名の失敗が証拠に当たる。
    let (_, new) = failed(&s, new_task(p, Status::Failed, "t3"), "build failed", 20);
    let c = candidates(&s, "failed", &new, 30);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].0, OBJECTIVE_REEVALUATE);
    assert_eq!(
        c[0].1,
        format!(
            "再評価: {KEY} 新しい証拠 {}（範囲 {id}、2026-12-11T14:40:20Z）",
            signature("build failed")
        )
    );
    // 同じ鍵に判断を記録すると扱い済み。
    record(&s, &entry(&id, KEY, Kind::Reject, &[&sig]), 40);
    assert!(candidates(&s, "failed", &new, 50).is_empty());

    // 期限の来た保留が答えた件は、判断済みでなく再評価。関わりの無い件には付かない。
    record(
        &s,
        &hold(&id, &[&sig], ReevaluateWhen::Deadline(at(100))),
        60,
    );
    assert_eq!(candidates(&s, "failed", &held, 99)[0].0, OBJECTIVE_DECIDED);
    let c = candidates(&s, "failed", &held, 100);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].0, OBJECTIVE_REEVALUATE);
    assert!(
        c[0].1.contains("期限 2026-12-11T14:41:40Z の到来"),
        "{}",
        c[0].1
    );
    assert!(candidates(&s, "failed", &new, 100).is_empty());
}

#[test]
fn decision_loop_objective_ledger_triage_needs_every_draft_and_proposal_decided() {
    let s = store();
    let p = ProjectId::new();
    let id = p.to_string();
    for (n, title) in ["a", "b"].iter().enumerate() {
        let draft = saved(&s, new_task(p, Status::Draft, title));
        bind_key(&s, &format!("cos:file-{n}"), &draft);
    }
    record(&s, &entry(&id, "goal:A", Kind::Reject, &["cos:file-0"]), 1);
    // 下書き 2 件のうち 1 件だけが判断済みのまとまりは、閉じる候補にしない。
    assert!(candidates(&s, "draft_accept", "draft_accept-root", 5).is_empty());
    record(&s, &entry(&id, "goal:B", Kind::Close, &["cos:file-1"]), 2);
    let c = candidates(&s, "draft_accept", "draft_accept-root", 5);
    assert_eq!(c.len(), 2);
    assert!(c.iter().all(|c| c.0 == OBJECTIVE_DECIDED), "{c:?}");

    let root = saved(&s, new_task(p, Status::Running, "root"));
    let key = ask(&s, &root, "進捗の提案 1、2 を起票するか");
    let proposal = |number: usize| {
        fingerprint_of(FingerprintSource::Proposal {
            root: root.id,
            number,
        })
        .unwrap()
    };
    record(&s, &entry(&id, KEY, Kind::Reject, &[&proposal(1)]), 10);
    assert!(candidates(&s, "decision", &key, 20).is_empty());
    let both = [proposal(1), proposal(2)];
    let both: Vec<&str> = both.iter().map(String::as_str).collect();
    record(&s, &entry(&id, KEY, Kind::Reject, &both), 11);
    let c = candidates(&s, "decision", &key, 20);
    assert_eq!(c.len(), 1, "one decision answers both: {c:?}");
    assert_eq!(c[0].0, OBJECTIVE_DECIDED);
    // 案件のほかの CoS の判断は、決定の件の今までの候補を消さない。
    let input = MatchInput {
        source_kind: "decision",
        source_key: &key,
        title: "決定",
        body: "",
        project_id: Some(&id),
        recommended: None,
    };
    let line = match_item(&s, input, at(20))
        .unwrap()
        .prompt_line()
        .unwrap();
    assert!(
        line.starts_with(&format!("objective_decided の候補（判断済み: {KEY} reject"))
            && line.ends_with("）。task_scope の候補"),
        "{line}"
    );
}

// ---- 定期の見直しの節 ----

#[path = "tests/review_due.rs"]
mod review_due;
