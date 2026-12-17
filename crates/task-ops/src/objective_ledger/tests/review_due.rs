//! 付記 A5 (3)・A6: 定期の見直しの節「再評価の来た保留」の行（接頭辞 `decision_loop_objective_review_`）。
//!
//! 守る不変条件: root が完了しない間も、期限の来た保留と、範囲の中の違う指紋の失敗が来た保留は行に出続け、それ以外は
//! 出ない。既存の試験は `due_reevaluations` に渡す材料を手で組んでいて、store の event から材料を読む経路を見ない。

use task_core::{Project, ProjectStatus};

use super::*;

fn project(s: &SqliteStore, title: &str, archived: bool) -> Project {
    let p = Project {
        id: ProjectId::new(),
        title: title.into(),
        request: "依頼".into(),
        status: ProjectStatus::Active,
        workspace: None,
        archived_at: archived.then(|| at(0)),
        paused_from: None,
        auto_advance: false,
        slug: None,
        created_at: at(0),
        updated_at: at(0),
    };
    s.project_create(&p).unwrap();
    p
}

fn held(s: &SqliteStore, p: &Project, key: &str, fingerprints: &[&str], when: ReevaluateWhen) {
    let e = ObjectiveEntry {
        objective_key: key.into(),
        ..hold(&p.id.to_string(), fingerprints, when)
    };
    record(s, &e, 10);
}

fn evidence(scope: impl ToString) -> ReevaluateWhen {
    ReevaluateWhen::Evidence(scope.to_string())
}

fn lines(s: &SqliteStore, now: i64) -> Vec<String> {
    review_due_lines(s, at(now)).unwrap()
}

/// `root` の木の子。
fn child_of(p: &Project, root: &Task) -> Task {
    let mut t = new_task(p.id, Status::Failed, "子");
    t.parent_id = Some(root.id);
    t.tree = Some(TreeInfo::child_of(
        root,
        ParentUnit {
            task_id: root.id,
            plan_id: "p1".into(),
            unit_key: "u".into(),
            stage: "s".into(),
            attempt: 1,
        },
        None,
    ));
    t
}

#[test]
fn decision_loop_objective_review_lists_the_due_deadline_and_the_new_failure() {
    let s = store();
    let (a, b) = (project(&s, "案件A", false), project(&s, "案件B", false));
    held(
        &s,
        &a,
        "goal:A1",
        &["sig"],
        ReevaluateWhen::Deadline(at(30)),
    );
    let old = signature(REASON);
    held(&s, &b, "incident:B1", &[&old], evidence(b.id));
    failed(&s, new_task(b.id, Status::Failed, "t"), "build failed", 20);
    let mut found = lines(&s, 30);
    found.sort();
    let mut expected = vec![
        format!(
            "- 案件A ({}) 再評価: goal:A1 期限 {} の到来。保留の理由: 原因は直した。 同じ失敗は調べ済み",
            a.id,
            at(30).format(&Rfc3339).unwrap()
        ),
        format!(
            "- 案件B ({b}) 再評価: incident:B1 新しい証拠 {}（範囲 {b}、{}）。保留の理由: 原因は直した。 同じ失敗は調べ済み",
            signature("build failed"),
            at(20).format(&Rfc3339).unwrap(),
            b = b.id,
        ),
    ];
    expected.sort();
    assert_eq!(found, expected);
    // 同じ store・同じ時刻なら同じ行（並びも同じ）。
    assert_eq!(lines(&s, 30), lines(&s, 30));
}

#[test]
fn decision_loop_objective_review_leaves_out_what_is_not_due() {
    let s = store();
    let p = project(&s, "案件A", false);
    let root = saved(&s, new_task(p.id, Status::Running, "見る root"));
    let old = signature(REASON);
    held(&s, &p, "goal:FUTURE", &[], ReevaluateWhen::Deadline(at(31)));
    held(&s, &p, "goal:SAME", &[&old], evidence(p.id));
    held(&s, &p, "goal:ROOT", &[], evidence(root.id));
    // 保留が答えた失敗の再発（案件の範囲）と、見る root の外の失敗（root の範囲）。
    failed(&s, new_task(p.id, Status::Failed, "同じ失敗"), REASON, 20);
    assert_eq!(lines(&s, 30), Vec::<String>::new());

    // 保留より前の失敗、ほかの案件の失敗は、違う指紋でも材料にならない。
    let other = project(&s, "案件B", false);
    failed(&s, new_task(p.id, Status::Failed, "前"), "before", 5);
    failed(&s, new_task(other.id, Status::Failed, "他"), "other", 20);
    assert_eq!(lines(&s, 30), Vec::<String>::new());

    // 期限と違う指紋の失敗が来れば、当たった保留だけが出る（close 済みの目的は期限を過ぎても出ない）。
    let project_id = p.id.to_string();
    held(&s, &p, "goal:CLOSED", &[], ReevaluateWhen::Deadline(at(15)));
    record(&s, &entry(&project_id, "goal:CLOSED", Kind::Close, &[]), 16);
    failed(&s, new_task(p.id, Status::Failed, "新しい"), "new", 25);
    let keys: Vec<bool> = ["goal:FUTURE", "goal:SAME", "goal:ROOT", "goal:CLOSED"]
        .iter()
        .map(|k| lines(&s, 31).iter().any(|l| l.contains(k)))
        .collect();
    assert_eq!(keys, [true, true, false, false], "{:?}", lines(&s, 31));

    // アーカイブした案件は、ほかの節と同じく出さない。
    let archived = project(&s, "しまった案件", true);
    held(
        &s,
        &archived,
        "goal:OLD",
        &[],
        ReevaluateWhen::Deadline(at(15)),
    );
    assert!(!lines(&s, 31).iter().any(|l| l.contains("goal:OLD")));
}

/// root の範囲は木の子と retry の後継を含み、失敗の後にやり直して今は失敗でない task の失敗も材料になる。
#[test]
fn decision_loop_objective_review_reads_the_failures_of_the_tree_and_the_retries() {
    let s = store();
    let p = project(&s, "案件A", false);
    let of_child = saved(&s, new_task(p.id, Status::Running, "木の root"));
    let of_retry = saved(&s, new_task(p.id, Status::Failed, "やり直す root"));
    let reopened = saved(&s, new_task(p.id, Status::Running, "再開した root"));
    for root in [&of_child, &of_retry, &reopened] {
        let key = format!("goal:{}", task_prefix(root.id));
        let key = format!("{key}-{}", &root.id.to_string()[20..]);
        held(&s, &p, &key, &[], evidence(root.id));
    }
    assert_eq!(lines(&s, 30), Vec::<String>::new());

    failed(&s, child_of(&p, &of_child), "child failed", 20);
    let next = new_task(p.id, Status::Running, "後継");
    s.retry_task(of_retry.id, &next, "cos:run-2").unwrap();
    fail(&s, &next, "retry failed", 21);
    fail(&s, &reopened, "reopened after this", 22);
    let found = lines(&s, 30);
    assert_eq!(found.len(), 3, "{found:?}");
    for (root, reason) in [
        (&of_child, "child failed"),
        (&of_retry, "retry failed"),
        (&reopened, "reopened after this"),
    ] {
        let hit = format!("新しい証拠 {}（範囲 {}、", signature(reason), root.id);
        assert!(found.iter().any(|l| l.contains(&hit)), "{hit}: {found:?}");
    }
}

/// 失敗の指紋を待つ保留も、同じ材料で当たる。
#[test]
fn decision_loop_objective_review_lists_a_hold_waiting_for_the_same_failure() {
    let s = store();
    let p = project(&s, "案件A", false);
    let sig = signature(REASON);
    held(
        &s,
        &p,
        KEY,
        &[&sig],
        ReevaluateWhen::Fingerprint(sig.clone()),
    );
    failed(&s, new_task(p.id, Status::Failed, "別"), "build failed", 20);
    assert_eq!(lines(&s, 30), Vec::<String>::new());
    failed(&s, new_task(p.id, Status::Failed, "再発"), REASON, 21);
    let found = lines(&s, 30);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains(&format!("同じ指紋 {sig} の新しい出来事")),
        "{found:?}"
    );
}
