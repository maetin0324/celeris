//! ADR 2026-12-16-objective-decision-loop D2・付記 A1・A2・A6・A8 の試験（接頭辞 `decision_loop_objective_store_`）。
//!
//! 守る不変条件: 判断の記録は追記だけ（UPDATE・DELETE は trigger が拒む）、1 つの `adopt` に root は 1 つ、root を
//! retry で替えても `adopt` 由来の集合の費用・試行数・枠は減らない。表も集合も新しく、既存の試験は見ていない。

use rusqlite::{Connection, params};
use serde_json::json;
use time::OffsetDateTime;

use super::*;
use crate::execution_plan::{RunIndexRole, RunIndexStatus, RunRow};
use crate::model::Usage;
use crate::org::ProjectId;
use crate::store::IdempotencyClaim;
use crate::store::tests::sample_task;
use crate::tree::{ParentUnit, TreeInfo};

const KEY: &str = "goal:01MA0AD5A8CJ";

fn at(secs: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_797_000_000 + secs).unwrap()
}

fn store() -> SqliteStore {
    SqliteStore::open_in_memory().unwrap()
}

fn entry(project: ProjectId, kind: ObjectiveDecisionKind) -> ObjectiveEntry {
    ObjectiveEntry {
        project_id: project.to_string(),
        objective_key: KEY.into(),
        kind,
        reason: "同じ失敗が 3 回続いた".into(),
        reevaluate_when: None,
        refs: vec![],
        fingerprints: vec![],
        decided_by: "cos:run-1".into(),
        thread_id: Some("thread-1".into()),
        run_id: Some("run-1".into()),
    }
}

fn append(
    s: &SqliteStore,
    e: &ObjectiveEntry,
    secs: i64,
) -> Result<ObjectiveDecision, ObjectiveError> {
    s.write_tx(|tx| append_tx(tx, e, at(secs)))
}

fn refusal<T: std::fmt::Debug>(r: Result<T, ObjectiveError>) -> ObjectiveRefusal {
    match r {
        Err(ObjectiveError::Refused(why)) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn count(s: &SqliteStore, sql: &str) -> i64 {
    s.lock().unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
}

/// 案件の root（木なし）を保存する。
fn root(s: &SqliteStore, project: ProjectId, status: Status) -> Task {
    let mut t = sample_task(status);
    t.project_id = Some(project);
    s.create_task(&t, vec![]).unwrap();
    t
}

/// `parent` の木の子を保存する（`root_id` は木の root）。
fn tree_child(s: &SqliteStore, parent: &Task, status: Status) -> Task {
    let mut t = sample_task(status);
    t.project_id = parent.project_id;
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
    s.create_task(&t, vec![]).unwrap();
    t
}

/// 失敗した `original` を `task_ops::retry::plan_retry` と同じ形（`tree` なし・`parent_id` は写し）で retry する。
fn retry(s: &SqliteStore, original: &Task, status: Status) -> Task {
    let mut t = sample_task(status);
    t.project_id = original.project_id;
    t.parent_id = original.parent_id;
    s.retry_task(original.id, &t, "cos:run-2").unwrap();
    t
}

fn adopt(s: &SqliteStore, project: ProjectId) -> ObjectiveDecision {
    append(s, &entry(project, ObjectiveDecisionKind::Adopt), 0).unwrap()
}

fn bind(
    s: &SqliteStore,
    decision: &str,
    root: &Task,
    hash: &str,
) -> Result<AdoptedRootBinding, ObjectiveError> {
    s.write_tx(|tx| bind_adopted_root_tx(tx, decision, root, hash, at(1)))
}

/// `adopt` の判断 1 件と、それに結んだ root 1 件。
fn adopted_root(s: &SqliteStore, project: ProjectId, status: Status) -> Task {
    let t = root(s, project, status);
    let d = adopt(s, project);
    assert_eq!(bind(s, &d.id, &t, "h1").unwrap(), AdoptedRootBinding::Bound);
    t
}

fn run_row(task: &Task, run_id: &str, status: RunIndexStatus, tokens: Option<u64>) -> RunRow {
    RunRow {
        run_id: run_id.into(),
        task_id: task.id.to_string(),
        work_unit_id: None,
        role: RunIndexRole::Worker,
        seq: 1,
        status,
        adapter: Some("claude_code".into()),
        model: Some("m1".into()),
        account: None,
        session_id: None,
        checkpoint: None,
        usage: tokens.map(|n| Usage {
            input_tokens: Some(n),
            ..Usage::default()
        }),
        metrics: None,
        started_at: "2026-12-16T00:00:00Z".into(),
        finished_at: (status != RunIndexStatus::Running).then(|| "2026-12-16T00:01:00Z".into()),
    }
}

fn run(s: &SqliteStore, task: &Task, run_id: &str, tokens: u64) {
    s.run_index_start(run_row(
        task,
        run_id,
        RunIndexStatus::Completed,
        Some(tokens),
    ))
    .unwrap();
}

fn lineage(s: &SqliteStore, project: ProjectId) -> AdoptedLineage {
    s.with_read_conn(|c| adopted_lineage(c, &project.to_string()))
        .unwrap()
}

fn totals(s: &SqliteStore, project: ProjectId) -> AdoptedTotals {
    adopted_totals(s, &project.to_string()).unwrap()
}

/// 費用の行の input token（昇順。不明は `None`）。
fn tokens(t: &AdoptedTotals) -> Vec<Option<u64>> {
    let mut v: Vec<_> = t
        .runs
        .iter()
        .map(|r| r.usage.as_ref().and_then(|u| u.input_tokens))
        .collect();
    v.sort();
    v
}

// ---- 判断の記録 ----

#[test]
fn decision_loop_objective_store_records_the_five_kinds() {
    let s = store();
    let (p, other) = (ProjectId::new(), ProjectId::new());
    let target = root(&s, p, Status::Running);
    let mut written = Vec::new();
    for (i, kind) in [
        ObjectiveDecisionKind::Integrate,
        ObjectiveDecisionKind::Adopt,
        ObjectiveDecisionKind::Hold,
        ObjectiveDecisionKind::Reject,
        ObjectiveDecisionKind::Close,
    ]
    .into_iter()
    .enumerate()
    {
        let mut e = entry(p, kind);
        e.refs = vec![target.id.to_string(), format!("root_done:{}", target.id)];
        e.fingerprints = vec!["proposal:01M9X8KD9G8T:p1".into()];
        e.reevaluate_when =
            (kind == ObjectiveDecisionKind::Hold).then(|| ReevaluateWhen::Deadline(at(86_400)));
        // 時刻は同じでも、一覧は書いた順。
        let d = append(&s, &e, 0).unwrap();
        assert_eq!(d.entry, e, "{i}");
        assert_eq!(d.created_at, at(0));
        assert_eq!(d.human_epoch, None, "controller の状態の行が無い案件");
        written.push(d);
    }
    let mut elsewhere = entry(other, ObjectiveDecisionKind::Reject);
    append(&s, &elsewhere, 1).unwrap();
    elsewhere.project_id = p.to_string();
    elsewhere.objective_key = "outcome:o-1".into();
    let second_key = append(&s, &elsewhere, 2).unwrap();

    assert_eq!(list_for_key(&s, &p.to_string(), KEY).unwrap(), written);
    written.push(second_key);
    assert_eq!(list_for_project(&s, &p.to_string()).unwrap(), written);
}

#[test]
fn decision_loop_objective_store_requires_the_fields_of_each_kind() {
    let s = store();
    let p = ProjectId::new();
    let task = root(&s, p, Status::Ready);
    let of = |kind, f: &dyn Fn(&mut ObjectiveEntry)| {
        let mut e = entry(p, kind);
        f(&mut e);
        refusal(append(&s, &e, 0))
    };
    use ObjectiveDecisionKind as K;
    use ObjectiveRefusal as R;
    for kind in [K::Integrate, K::Adopt, K::Hold, K::Reject, K::Close] {
        assert_eq!(of(kind, &|e| e.reason = " \n".into()), R::Blank("reason"));
    }
    assert_eq!(
        of(K::Reject, &|e| e.decided_by = "".into()),
        R::Blank("decided_by")
    );
    assert_eq!(
        of(K::Reject, &|e| e.refs = vec![" ".into()]),
        R::Blank("refs")
    );
    assert_eq!(
        of(K::Reject, &|e| e.fingerprints = vec!["".into()]),
        R::Blank("fingerprints")
    );
    assert_eq!(of(K::Hold, &|_| ()), R::HoldWithoutReevaluate);
    assert_eq!(of(K::Close, &|_| ()), R::CloseWithoutRefs);
    // integrate: task id が無い・task でない参照だけ・保存されていない task。
    assert_eq!(of(K::Integrate, &|_| ()), R::IntegrateWithoutTask);
    assert_eq!(
        of(K::Integrate, &|e| e.refs =
            vec![format!("root_done:{}", task.id)]),
        R::IntegrateWithoutTask
    );
    assert_eq!(
        of(K::Integrate, &|e| e.refs = vec![TaskId::new().to_string()]),
        R::IntegrateWithoutTask
    );
    assert_eq!(count(&s, "SELECT COUNT(*) FROM objective_decisions"), 0);
}

#[test]
fn decision_loop_objective_store_checks_the_objective_key_shape() {
    let s = store();
    let p = ProjectId::new();
    let put = |key: &str| {
        let mut e = entry(p, ObjectiveDecisionKind::Reject);
        e.objective_key = key.into();
        append(&s, &e, 0)
    };
    let long = format!("incident:{}", "a".repeat(64));
    for ok in ["outcome:o-1", "goal:01MA0AD5A8CJ", "incident:A", &long] {
        put(ok).unwrap();
    }
    let too_long = format!("{long}a");
    for bad in [
        "",
        "goal",
        "goal:",
        "task:01MA",
        "Goal:01MA",
        "goal:a b",
        "goal:a_b",
        "goal:a:b",
        "goal:目的",
        "goal:a\n",
        " goal:a",
        &too_long,
    ] {
        assert_eq!(
            refusal(put(bad)),
            ObjectiveRefusal::ObjectiveKey(bad.into())
        );
    }
}

#[test]
fn decision_loop_objective_store_checks_the_reevaluation_condition() {
    let s = store();
    let (p, other) = (ProjectId::new(), ProjectId::new());
    let mine = root(&s, p, Status::Running);
    let child = tree_child(&s, &mine, Status::Running);
    let theirs = root(&s, other, Status::Running);
    let hold = |when: ReevaluateWhen| {
        let mut e = entry(p, ObjectiveDecisionKind::Hold);
        e.reevaluate_when = Some(when);
        append(&s, &e, 0)
    };
    for ok in [
        ReevaluateWhen::Fingerprint("root_failed:abc".into()),
        ReevaluateWhen::Evidence(p.to_string()),
        ReevaluateWhen::Evidence(mine.id.to_string()),
        ReevaluateWhen::Deadline(at(60)),
    ] {
        assert_eq!(hold(ok.clone()).unwrap().entry.reevaluate_when, Some(ok));
    }
    assert_eq!(
        refusal(hold(ReevaluateWhen::Fingerprint(" ".into()))),
        ObjectiveRefusal::Blank("reevaluate_when")
    );
    for bad in [
        String::new(),
        "新しい証拠".into(),
        other.to_string(),
        theirs.id.to_string(),
        child.id.to_string(),
        TaskId::new().to_string(),
    ] {
        assert_eq!(
            refusal(hold(ReevaluateWhen::Evidence(bad.clone()))),
            ObjectiveRefusal::EvidenceScope(bad)
        );
    }
    // JSON の kind は 3 種だけ。期限は RFC3339。
    let parse = |v: serde_json::Value| serde_json::from_value::<ReevaluateWhen>(v);
    assert_eq!(
        parse(json!({"kind":"deadline","value":"2026-12-20T00:00:00Z"})).unwrap(),
        ReevaluateWhen::Deadline(crate::store::parse_rfc3339("2026-12-20T00:00:00Z").unwrap())
    );
    for bad in [
        json!({"kind":"deadline","value":"来週"}),
        json!({"kind":"someday","value":"x"}),
        json!({"kind":"evidence"}),
        json!({"kind":"evidence","value":"x","note":"y"}),
    ] {
        assert!(parse(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn decision_loop_objective_store_is_append_only_for_raw_sql() {
    let s = store();
    let p = ProjectId::new();
    let d = adopt(&s, p);
    let refused = |sql: &str| {
        let err = s.lock().unwrap().execute(sql, []).unwrap_err();
        assert!(
            err.to_string()
                .contains("objective_decisions is append-only"),
            "{sql}: {err}"
        );
    };
    refused("UPDATE objective_decisions SET reason = 'x'");
    refused("UPDATE objective_decisions SET reason = reason");
    refused("DELETE FROM objective_decisions");
    // project_retention の GC の許可（`project_retention_permit`）があっても消せず、GC はこの表を対象にしない。
    s.lock()
        .unwrap()
        .execute(
            "INSERT INTO project_retention_permit VALUES ('objective_decisions')",
            [],
        )
        .unwrap();
    refused("DELETE FROM objective_decisions");
    assert!(!crate::project_retention::RETENTION_TABLES.contains(&"objective_decisions"));
    let dir = tempfile::tempdir().unwrap();
    s.retention_gc(
        &crate::project_retention::RetentionPolicy::default(),
        at(400 * 86_400),
        dir.path(),
        "system:test",
    )
    .unwrap();
    assert_eq!(list_for_project(&s, &p.to_string()).unwrap(), vec![d]);
}

/// 0112 の行（controller の判断・状態）の全部の列を文字列にする。
fn controller_rows(s: &SqliteStore) -> Vec<String> {
    let conn = s.lock().unwrap();
    let mut out = Vec::new();
    for table in [
        "project_controller_decisions",
        "project_controller_state",
        "project_wakes",
    ] {
        let mut st = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let n = st.column_count();
        let rows = st
            .query_map([], |r| {
                (0..n)
                    .map(|i| {
                        r.get::<_, rusqlite::types::Value>(i)
                            .map(|v| format!("{v:?}"))
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .unwrap();
        out.extend(rows.map(|r| format!("{table}: {}", r.unwrap().join("|"))));
    }
    out
}

fn controller_fixture(conn: &Connection, project: ProjectId) {
    conn.execute(
        "INSERT INTO project_controller_state (project_id, mode, revision, human_epoch, updated_at, updated_by) \
         VALUES (?1, 'enabled', 3, 7, '2026-12-16T00:00:00Z', 'human:test')",
        [project.to_string()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO project_controller_decisions (id, project_id, based_on_revision, human_epoch, \
         snapshot_sha256, request_sha256, mode, proposal_json, validation, effect_json, effect_state, created_at) \
         VALUES ('d1', ?1, 2, 7, 's', 'r', 'enabled', '{}', 'ok', '{\"kind\":\"none\"}', 'none', \
         '2026-12-16T00:00:00Z')",
        [project.to_string()],
    )
    .unwrap();
}

#[test]
fn decision_loop_objective_store_leaves_the_controller_rows_untouched() {
    let s = store();
    let p = ProjectId::new();
    let t = root(&s, p, Status::Ready);
    controller_fixture(&s.lock().unwrap(), p);
    let before = controller_rows(&s);
    assert_eq!(before.len(), 2);
    let d = adopt(&s, p);
    assert_eq!(d.human_epoch, Some(7), "読んだ値の写し");
    bind(&s, &d.id, &t, "h1").unwrap();
    append(&s, &entry(p, ObjectiveDecisionKind::Reject), 1).unwrap();
    // revision・human_epoch・判断の行・wake のどれも変わらない。
    assert_eq!(controller_rows(&s), before);
}

/// 不変条件（no-data-loss）: migration 0129 は追加だけで、128 の DB の行（0112 の判断・冪等キー）を残す。
#[test]
fn decision_loop_objective_store_migration_only_adds() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("celeris.db");
    let p = ProjectId::new();
    let (before, t) = {
        let s = SqliteStore::open(&path).unwrap();
        let t = root(&s, p, Status::Ready);
        controller_fixture(&s.lock().unwrap(), p);
        // 版 128 の DB に戻す。
        s.lock()
            .unwrap()
            .execute_batch(
                "DROP TABLE objective_decisions; DROP INDEX idx_events_retried_from; \
                 DELETE FROM schema_migrations WHERE version = 129;",
            )
            .unwrap();
        (controller_rows(&s), t)
    };
    let s = SqliteStore::open(&path).unwrap();
    assert_eq!(s.schema_version().unwrap(), crate::SCHEMA_VERSION);
    assert_eq!(controller_rows(&s), before);
    assert_eq!(s.get(t.id).unwrap().unwrap(), t);
    let d = adopt(&s, p);
    assert_eq!(list_for_project(&s, &p.to_string()).unwrap(), vec![d]);
}

// ---- adopt と root の結び付き ----

#[test]
fn decision_loop_objective_store_binds_one_root_per_adopt() {
    let s = store();
    let p = ProjectId::new();
    let d = adopt(&s, p);
    let (first, second) = (root(&s, p, Status::Ready), root(&s, p, Status::Ready));
    assert_eq!(
        bind(&s, &d.id, &first, "h1").unwrap(),
        AdoptedRootBinding::Bound
    );
    let row = |s: &SqliteStore| {
        s.lock()
            .unwrap()
            .query_row(
                "SELECT idempotency_key, operation, request_hash, task_id FROM task_idempotency_keys",
                [],
                |r| {
                    Ok([
                        r.get::<_, String>(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                    ])
                },
            )
            .unwrap()
    };
    let expected = [
        format!("objective:{p}:{}", d.id),
        "objective_adopt".to_string(),
        "h1".to_string(),
        first.id.to_string(),
    ];
    assert_eq!(row(&s), expected);
    // 違う中身は衝突、同じ中身の再送は先の root。どちらも 2 つ目の root を結ばない。
    assert_eq!(
        bind(&s, &d.id, &second, "h2").unwrap(),
        AdoptedRootBinding::Taken(IdempotencyLookup::Conflict {
            task_id: first.id.to_string()
        })
    );
    assert_eq!(
        bind(&s, &d.id, &second, "h1").unwrap(),
        AdoptedRootBinding::Taken(IdempotencyLookup::Same {
            task_id: first.id.to_string(),
            result_json: None
        })
    );
    assert_eq!(count(&s, "SELECT COUNT(*) FROM task_idempotency_keys"), 1);
    assert_eq!(row(&s), expected);
    assert_eq!(totals(&s, p).roots, 1);
}

#[test]
fn decision_loop_objective_store_refuses_to_bind_other_decisions() {
    let s = store();
    let (p, other) = (ProjectId::new(), ProjectId::new());
    let t = root(&s, p, Status::Ready);
    for kind in [
        ObjectiveDecisionKind::Integrate,
        ObjectiveDecisionKind::Hold,
        ObjectiveDecisionKind::Reject,
        ObjectiveDecisionKind::Close,
    ] {
        let mut e = entry(p, kind);
        e.refs = vec![t.id.to_string()];
        e.reevaluate_when = Some(ReevaluateWhen::Evidence(p.to_string()));
        let id = append(&s, &e, 0).unwrap().id;
        assert_eq!(
            refusal(bind(&s, &id, &t, "h")),
            ObjectiveRefusal::NotAdopt { id, kind }
        );
    }
    let theirs = adopt(&s, other).id;
    assert_eq!(
        refusal(bind(&s, &theirs, &t, "h")),
        ObjectiveRefusal::OtherProject(theirs.clone())
    );
    assert_eq!(
        refusal(bind(&s, "nope", &t, "h")),
        ObjectiveRefusal::DecisionNotFound("nope".into())
    );
    // root でない task・保存していない task には結べない（集合の root の数に入らない）。
    let mine = adopt(&s, p).id;
    let child = tree_child(&s, &t, Status::Ready);
    let mut unsaved = sample_task(Status::Ready);
    unsaved.project_id = Some(p);
    for bad in [&child, &unsaved] {
        assert_eq!(
            refusal(bind(&s, &mine, bad, "h")),
            ObjectiveRefusal::NotRoot(bad.id)
        );
    }
    assert_eq!(count(&s, "SELECT COUNT(*) FROM task_idempotency_keys"), 0);
    // 断られた `adopt` はまだ使っていない。
    assert_eq!(bind(&s, &mine, &t, "h").unwrap(), AdoptedRootBinding::Bound);
}

// ---- adopt 由来の集合 ----

#[test]
fn decision_loop_objective_store_lineage_ignores_rows_of_other_operations() {
    let s = store();
    let (p, other) = (ProjectId::new(), ProjectId::new());
    let bound = adopted_root(&s, p, Status::Running);
    let theirs = adopted_root(&s, other, Status::Running);
    let rows = [
        (format!("objective:{p}:by-hand"), "task.create"),
        (format!("objective:{p}:by-hand-retry"), "task.retry"),
        (format!("pc:{p}:root"), "project_controller.create_root"),
        ("human-key".to_string(), "task.create"),
        // 案件 id が前方一致するだけの鍵。
        (format!("objective:{p}x:d"), ADOPT_OPERATION),
    ];
    for (i, (key, operation)) in rows.into_iter().enumerate() {
        let t = root(&s, p, Status::Running);
        run(&s, &t, &format!("stray-{i}"), 1);
        s.write_tx::<_, StoreError, _>(|tx| {
            SqliteStore::idempotency_record_tx(
                tx,
                &IdempotencyClaim {
                    key: key.clone(),
                    operation: operation.into(),
                    request_hash: "h".into(),
                },
                &t.id.to_string(),
                None,
                "2026-12-16T00:00:00Z",
            )
        })
        .unwrap();
    }
    run(&s, &bound, "mine", 10);
    let l = lineage(&s, p);
    assert!(l.contains(bound.id) && !l.contains(theirs.id));
    let t = totals(&s, p);
    assert_eq!((t.roots, t.open_roots), (1, 1));
    assert_eq!(tokens(&t), vec![Some(10)]);
}

#[test]
fn decision_loop_objective_store_lineage_is_empty_without_a_binding() {
    let s = store();
    let p = ProjectId::new();
    let t = root(&s, p, Status::Running);
    run(&s, &t, "r1", 10);
    adopt(&s, p);
    // root を作っていない adopt は試行に数えない。付記より前の root も数えない。
    assert_eq!(totals(&s, p), AdoptedTotals::default());
    assert_eq!(lineage(&s, p), AdoptedLineage::default());
    // 結び付くと数え始める。
    adopted_root(&s, p, Status::Running);
    assert_eq!(totals(&s, p).roots, 1);
}

#[test]
fn decision_loop_objective_store_lineage_counts_the_retry_of_a_root() {
    let s = store();
    let p = ProjectId::new();
    let first = adopted_root(&s, p, Status::Failed);
    run(&s, &first, "r1", 10);
    let t = totals(&s, p);
    assert_eq!(
        (t.roots, t.open_roots),
        (1, 0),
        "失敗した root は枠を空ける"
    );

    let next = retry(&s, &first, Status::Running);
    run(&s, &next, "r2", 20);
    s.run_index_start(run_row(&next, "r3", RunIndexStatus::Running, None))
        .unwrap();
    let t = totals(&s, p);
    assert_eq!(t.roots, 2, "後継 1 つが 1 試行");
    assert_eq!(t.open_roots, 1, "走っている後継が枠を使う");
    assert_eq!(
        tokens(&t),
        vec![Some(10), Some(20)],
        "元の root と後継の費用。走っている run は終わってから数える"
    );
}

#[test]
fn decision_loop_objective_store_lineage_follows_a_chain_of_retries() {
    let s = store();
    let p = ProjectId::new();
    let a = adopted_root(&s, p, Status::Failed);
    let b = retry(&s, &a, Status::Cancelled);
    let c = retry(&s, &b, Status::Failed);
    // 1 つの元に後継が 2 つあってもそれぞれ数える。
    let c2 = retry(&s, &b, Status::Draft);
    // 後継の木も入る。
    let leaf = tree_child(&s, &c, Status::Done);
    for (i, t) in [&a, &b, &c, &c2, &leaf].into_iter().enumerate() {
        run(&s, t, &format!("r{i}"), i as u64 + 1);
    }
    let l = lineage(&s, p);
    for t in [&a, &b, &c, &c2, &leaf] {
        assert!(l.contains(t.id), "{}", t.id);
    }
    let t = totals(&s, p);
    assert_eq!((t.roots, t.open_roots), (4, 1));
    assert_eq!(tokens(&t), (1..=5).map(Some).collect::<Vec<_>>());
}

#[test]
fn decision_loop_objective_store_lineage_follows_the_retry_of_a_task_in_the_tree() {
    let s = store();
    let p = ProjectId::new();
    let top = adopted_root(&s, p, Status::Running);
    let child = tree_child(&s, &top, Status::Failed);
    let grandchild = tree_child(&s, &child, Status::Failed);
    assert_eq!(grandchild.tree.as_ref().unwrap().root_id, top.id);
    // retry の後継は `tree` を持たない（`root_id` は NULL）ので、`Event::Retried` だけが集合に結ぶ。
    let successor = retry(&s, &child, Status::Running);
    assert!(successor.tree.is_none());
    let deep = retry(&s, &grandchild, Status::Running);
    // 後継が計画を持つと、その木の `root_id` は後継。
    let under = tree_child(&s, &successor, Status::Running);
    assert_eq!(under.tree.as_ref().unwrap().root_id, successor.id);
    let unrelated = root(&s, p, Status::Running);
    let all = [&top, &child, &grandchild, &successor, &deep, &under];
    for (i, t) in all.into_iter().enumerate() {
        run(&s, t, &format!("r{i}"), i as u64 + 1);
    }
    run(&s, &unrelated, "stray", 99);
    let l = lineage(&s, p);
    for t in all {
        assert!(l.contains(t.id), "{}", t.id);
    }
    assert!(!l.contains(unrelated.id));
    let t = totals(&s, p);
    assert_eq!(
        (t.roots, t.open_roots),
        (1, 1),
        "木の中の後継は試行に数えない"
    );
    assert_eq!(tokens(&t), (1..=6).map(Some).collect::<Vec<_>>());
}

/// 費用の行は `project_run_usage_between` と同じ条件・同じ写し方（費用不明の run は残る、起動前に終わった run は除く）。
#[test]
fn decision_loop_objective_store_lineage_usage_matches_the_project_budget_rows() {
    let s = store();
    let p = ProjectId::new();
    let t = adopted_root(&s, p, Status::Running);
    run(&s, &t, "known", 10);
    s.run_index_start(run_row(&t, "unknown", RunIndexStatus::Failed, None))
        .unwrap();
    let mut no_launch = run_row(&t, "no-launch", RunIndexStatus::HarnessError, None);
    (no_launch.adapter, no_launch.model) = (None, None);
    s.run_index_start(no_launch).unwrap();
    s.run_index_start(run_row(&t, "running", RunIndexStatus::Running, Some(5)))
        .unwrap();
    run(&s, &t, "broken", 1);
    s.lock()
        .unwrap()
        .execute(
            "UPDATE runs SET usage_json = 'not json' WHERE run_id = ?1",
            params!["broken"],
        )
        .unwrap();
    let mine = totals(&s, p);
    assert_eq!(tokens(&mine), vec![None, None, Some(10)]);
    let sorted = |runs: &[ProjectRunUsage]| {
        let mut v: Vec<String> = runs.iter().map(|r| format!("{r:?}")).collect();
        v.sort();
        v
    };
    let project = s
        .project_run_usage_between(
            &p.to_string(),
            "2026-01-01T00:00:00Z",
            "2027-01-01T00:00:00Z",
        )
        .unwrap();
    assert_eq!(sorted(&mine.runs), sorted(&project));
}

/// 集合を導く SQL は索引だけを引く（events・tasks の全件を走査しない）。
#[test]
fn decision_loop_objective_store_lineage_uses_the_indexes() {
    let s = store();
    let conn = s.lock().unwrap();
    let mut st = conn
        .prepare(&format!("EXPLAIN QUERY PLAN {LINEAGE_SQL}"))
        .unwrap();
    let plan: Vec<String> = st
        .query_map(["objective:p:", ADOPT_OPERATION], |r| r.get(3))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for index in ["idx_events_retried_from", "idx_tasks_root_id"] {
        assert!(plan.iter().any(|l| l.contains(index)), "{index}: {plan:#?}");
    }
    for l in &plan {
        assert!(
            !l.starts_with("SCAN") || l == "SCAN l",
            "full scan: {l} in {plan:#?}"
        );
    }
}
