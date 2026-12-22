//! ADR 2026-12-16-objective-decision-loop D3・付記 A2・A4 の試験（接頭辞 `decision_loop_budget_`）。
//!
//! 守る不変条件: 自己改善の累計（費用・試行数・同時実行枠）は日でも root の交代でも戻らない、費用不明は止める
//! （`budget-unknown-cost-stops`）、述語は何も書かない、同じ失敗は root の event から数え始めの時刻の後だけを数える。
//! 既存の `project_budget_tests.rs` は 1 日の予算だけを見ていて、日をまたぐ累計も root の交代も見ていない。

use std::collections::BTreeMap;

use task_core::execution_plan::{RunIndexRole, RunIndexStatus, RunRow};
use task_core::objective_decisions::{
    AdoptedRootBinding, ObjectiveDecisionKind, ObjectiveEntry, ObjectiveError, append_tx,
    bind_adopted_root_tx,
};
use task_core::project_wake::ControllerMode;
use task_core::{Event, ProjectId, Status, Task, Usage};

use super::*;
use SelfImprovementBudget::{Exceeded, Within};
use SelfImprovementCap as Cap;

/// claude-sonnet-5 の input 1,000,000 token = 2 USD。
const PRICED: &str = "claude-sonnet-5";
const USD_PER_RUN: u64 = 2_000_000;

struct Db {
    dir: tempfile::TempDir,
    store: SqliteStore,
}

fn at(value: &str) -> OffsetDateTime {
    OffsetDateTime::parse(value, &Rfc3339).unwrap()
}

impl Db {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(&dir.path().join("budget.db")).unwrap();
        Self { dir, store }
    }

    fn conn(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("budget.db")).unwrap()
    }

    /// 案件の root（木なし）を保存する。
    fn root(&self, project: ProjectId, status: Status) -> Task {
        let spec = serde_json::from_value(serde_json::json!({
            "title": "t", "objective": "o", "acceptance": [{"type": "command", "cmd": "true"}]
        }))
        .unwrap();
        let mut t = crate::add::build_task_with_roles(
            &self.store,
            spec,
            &[],
            &[],
            at("2026-12-16T00:00:00Z"),
        )
        .unwrap();
        t.project_id = Some(project);
        t.status = status;
        self.store.create_task(&t, vec![]).unwrap();
        t
    }

    /// `adopt` の判断 1 件と、それに結んだ root 1 件。
    fn adopted(&self, project: ProjectId, status: Status) -> Task {
        let root = self.root(project, status);
        let now = at("2026-12-16T00:00:00Z");
        let entry = ObjectiveEntry {
            project_id: project.to_string(),
            objective_key: "goal:01MA0AD5A8CJ".into(),
            kind: ObjectiveDecisionKind::Adopt,
            reason: "同じ失敗が 3 回続いた".into(),
            reevaluate_when: None,
            refs: vec![],
            fingerprints: vec![],
            decided_by: "cos:run-1".into(),
            thread_id: None,
            run_id: None,
        };
        let bound = self
            .store
            .write_tx::<_, ObjectiveError, _>(|tx| {
                let d = append_tx(tx, &entry, now)?;
                bind_adopted_root_tx(tx, &d.id, &root, "h", now)
            })
            .unwrap();
        assert_eq!(bound, AdoptedRootBinding::Bound);
        root
    }

    /// 終わった run 1 件（`tokens` は input。`None` は usage の記録なし）。
    fn run(&self, task: &Task, id: &str, day: &str, model: &str, tokens: Option<u64>) {
        self.store
            .run_index_start(RunRow {
                run_id: id.into(),
                task_id: task.id.to_string(),
                work_unit_id: None,
                role: RunIndexRole::Worker,
                seq: 1,
                status: RunIndexStatus::Completed,
                adapter: Some("claude_code".into()),
                model: Some(model.into()),
                account: None,
                session_id: None,
                checkpoint: None,
                usage: tokens.map(|n| Usage {
                    input_tokens: Some(n),
                    ..Usage::default()
                }),
                metrics: None,
                started_at: format!("{day}T01:00:00Z"),
                finished_at: Some(format!("{day}T02:00:00Z")),
            })
            .unwrap();
    }

    /// 2 USD の run 1 件。
    fn paid(&self, task: &Task, id: &str, day: &str) {
        self.run(task, id, day, PRICED, Some(1_000_000));
    }

    fn set_status(&self, task: &Task, status: Status) {
        let s = serde_json::to_value(status).unwrap();
        self.conn()
            .execute(
                "UPDATE tasks SET status = ?1, json = json_set(json, '$.status', ?1) WHERE id = ?2",
                rusqlite::params![s.as_str().unwrap(), task.id.to_string()],
            )
            .unwrap();
    }

    fn within(
        &self,
        project: ProjectId,
        limits: &BudgetLimits,
        now: &str,
    ) -> SelfImprovementBudget {
        self_improvement_within(
            &self.store,
            limits,
            &project.to_string(),
            at(now),
            &BudgetRates::default(),
        )
        .unwrap()
    }

    /// 全部の表の行数。
    fn rows(&self) -> BTreeMap<String, i64> {
        let conn = self.conn();
        let mut st = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
            .unwrap();
        let names: Vec<String> = st
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        names
            .into_iter()
            .map(|n| {
                let count = conn
                    .query_row(&format!("SELECT COUNT(*) FROM \"{n}\""), [], |r| r.get(0))
                    .unwrap();
                (n, count)
            })
            .collect()
    }

    /// root の失敗の event を `ts` の時刻で書く。
    fn fail(&self, task: &Task, reason: &str, ts: &str) {
        self.transition(task, Status::Failed, reason, ts);
    }

    fn transition(&self, task: &Task, to: Status, reason: &str, ts: &str) {
        self.store
            .write_tx::<_, StoreError, _>(|tx| {
                SqliteStore::append_event_tx_at(
                    tx,
                    task.id,
                    &Event::Transitioned {
                        from: Status::Running,
                        to,
                        reason: reason.into(),
                    },
                    at(ts),
                )
            })
            .unwrap();
    }
}

fn caps(usd: u64, attempts: u32, concurrent: u32) -> BudgetLimits {
    BudgetLimits {
        self_improvement_max_usd_total_micros: Some(usd * 1_000_000),
        self_improvement_max_attempts: Some(attempts),
        self_improvement_max_concurrent: Some(concurrent),
        ..BudgetLimits::default()
    }
}

const D17: &str = "2026-12-17T12:00:00Z";

// ---- 自己改善の累計 ----

#[test]
fn decision_loop_budget_is_within_only_below_all_three_caps() {
    let db = Db::new();
    let p = ProjectId::new();
    let done = db.adopted(p, Status::Done);
    let open = db.adopted(p, Status::Running);
    db.paid(&done, "r1", "2026-12-16");
    db.paid(&open, "r2", "2026-12-17");
    // 4 USD・2 試行・終端でない root 1 つ。上限ちょうどは内ではない（次の 1 件が上限を超える）。
    assert_eq!(db.within(p, &caps(5, 3, 2), D17), Within);
    assert_eq!(db.within(p, &caps(4, 3, 2), D17), Exceeded(Cap::Usd));
    assert_eq!(db.within(p, &caps(5, 2, 2), D17), Exceeded(Cap::Attempts));
    assert_eq!(db.within(p, &caps(5, 3, 1), D17), Exceeded(Cap::Concurrent));
    // 枠は root が終わると空くが、費用と試行数は残る。
    db.set_status(&open, Status::Done);
    assert_eq!(db.within(p, &caps(5, 3, 1), D17), Within);
    assert_eq!(db.within(p, &caps(4, 3, 1), D17), Exceeded(Cap::Usd));
    assert_eq!(db.within(p, &caps(5, 2, 1), D17), Exceeded(Cap::Attempts));
}

#[test]
fn decision_loop_budget_total_survives_day_changes_and_new_roots() {
    let db = Db::new();
    let p = ProjectId::new();
    for (i, day) in ["2026-12-13", "2026-12-14", "2026-12-15"]
        .iter()
        .enumerate()
    {
        let t = db.adopted(p, Status::Done);
        db.paid(&t, &format!("r{i}"), day);
    }
    let far = "2027-03-01T00:00:00Z";
    // 1 日の予算はその日の分だけを数えるので、翌日には 0 に戻る。累計は戻らない。
    let daily = usage(&db.store, &p.to_string(), at(far), &BudgetRates::default()).unwrap();
    assert_eq!(daily.usd_micros, 0);
    for now in ["2026-12-15T23:59:59Z", "2026-12-16T00:00:00Z", far] {
        assert_eq!(db.within(p, &caps(6, 9, 9), now), Exceeded(Cap::Usd));
        assert_eq!(db.within(p, &caps(7, 3, 9), now), Exceeded(Cap::Attempts));
        assert_eq!(db.within(p, &caps(7, 4, 9), now), Within);
    }
}

#[test]
fn decision_loop_budget_counts_only_the_adopted_lineage() {
    let db = Db::new();
    let (p, other) = (ProjectId::new(), ProjectId::new());
    // adopt に結ばれていない root（過去の起票・人の起票）の費用・費用不明・件数は数えない。
    let past = db.root(p, Status::Running);
    db.paid(&past, "past", "2026-12-13");
    db.run(&past, "past-unknown", "2026-12-13", PRICED, None);
    let theirs = db.adopted(other, Status::Running);
    db.run(
        &theirs,
        "theirs",
        "2026-12-16",
        "qwen3.8-flash-next",
        Some(9),
    );
    assert_eq!(db.within(p, &caps(1, 1, 1), D17), Within);
    // 結んだ root だけが数えられる。
    let mine = db.adopted(p, Status::Done);
    db.paid(&mine, "mine", "2026-12-16");
    assert_eq!(db.within(p, &caps(3, 2, 1), D17), Within);
    assert_eq!(db.within(p, &caps(2, 2, 1), D17), Exceeded(Cap::Usd));
    assert_eq!(
        db.within(other, &caps(9, 9, 9), D17),
        Exceeded(Cap::UsdUnknown)
    );
}

#[test]
fn decision_loop_budget_unknown_cost_stops_before_any_other_cap() {
    let db = Db::new();
    let p = ProjectId::new();
    let t = db.adopted(p, Status::Running);
    db.paid(&t, "known", "2026-12-16");
    assert_eq!(db.within(p, &caps(99, 9, 9), D17), Within);
    // usage の記録が無い run が 1 件でもあれば、ほかの量が上限の内でも上限に達していても費用不明で止める。
    db.run(&t, "no-usage", "2026-12-16", PRICED, None);
    for l in [caps(99, 9, 9), caps(1, 1, 1)] {
        assert_eq!(db.within(p, &l, D17), Exceeded(Cap::UsdUnknown));
    }

    // 単価表に無い model は費用不明で、`[budget_rates]` に単価があれば 1 日の予算と同じ換算で数える。
    let q = ProjectId::new();
    let local = db.adopted(q, Status::Done);
    db.run(
        &local,
        "local",
        "2026-12-16",
        "qwen3.8-flash-next",
        Some(1_000_000),
    );
    assert_eq!(
        db.within(q, &caps(99, 9, 9), D17),
        Exceeded(Cap::UsdUnknown)
    );
    let rates = BudgetRates::new([(
        "qwen3.8".to_owned(),
        task_core::pricing::BudgetRate {
            input_per_million: 2.0,
            output_per_million: 0.0,
            cache_read_per_million: 0.0,
            cache_write_per_million: 0.0,
        },
    )])
    .unwrap();
    let priced = |usd| {
        self_improvement_within(&db.store, &caps(usd, 9, 9), &q.to_string(), at(D17), &rates)
            .unwrap()
    };
    assert_eq!(priced(3), Within);
    assert_eq!(priced(2), Exceeded(Cap::Usd));
}

#[test]
fn decision_loop_budget_unset_cap_stops() {
    let db = Db::new();
    let p = ProjectId::new();
    let set = caps(99, 9, 9);
    assert_eq!(
        db.within(p, &set, D17),
        Within,
        "結び付きの無い案件の累計は 0"
    );
    for l in [
        BudgetLimits::default(),
        BudgetLimits {
            self_improvement_max_usd_total_micros: None,
            ..set.clone()
        },
        BudgetLimits {
            self_improvement_max_attempts: None,
            ..set.clone()
        },
        BudgetLimits {
            self_improvement_max_concurrent: None,
            ..set
        },
    ] {
        assert_eq!(db.within(p, &l, D17), Exceeded(Cap::CapUnset), "{l:?}");
    }
}

/// 空き枠があっても、述語は task・event・wake・通知・提案・CoS run を作らない。
#[test]
fn decision_loop_budget_within_creates_no_work() {
    let db = Db::new();
    let p = ProjectId::new();
    let t = db.adopted(p, Status::Done);
    db.paid(&t, "r1", "2026-12-16");
    // wake を受け付ける案件（controller が有効）でも増えない。
    db.store
        .project_controller_set_mode(
            &p.to_string(),
            ControllerMode::Enabled,
            None,
            "human:t",
            at(D17),
        )
        .unwrap();
    let before = db.rows();
    for table in [
        "tasks",
        "events",
        "project_wakes",
        "notifications",
        "chat_runs",
    ] {
        assert!(before.contains_key(table), "{table}");
    }
    assert_eq!(db.within(p, &caps(99, 9, 9), D17), Within);
    assert_eq!(db.within(p, &caps(1, 9, 9), D17), Exceeded(Cap::Usd));
    assert_eq!(db.rows(), before);
}

/// `adopt` の root が失敗し、CoS か人が `task.retry` で替えても、累計は戻らない。
#[test]
fn decision_loop_budget_retry_keeps_cost_attempts_and_slots() {
    for by in ["cos:run-2", "human:maeda"] {
        let db = Db::new();
        let p = ProjectId::new();
        let first = db.adopted(p, Status::Running);
        db.paid(&first, "r1", "2026-12-16");
        assert_eq!(db.within(p, &caps(5, 2, 1), D17), Exceeded(Cap::Concurrent));
        db.set_status(&first, Status::Failed);
        assert_eq!(db.within(p, &caps(5, 2, 1), D17), Within, "{by}");

        let next = retry(&db, &first, by);
        // 試行数: 後継 1 つが 1 試行。費用: 元の root の 2 USD が残る。枠: 走る前の後継も占める。
        assert_eq!(
            db.within(p, &caps(5, 2, 2), D17),
            Exceeded(Cap::Attempts),
            "{by}"
        );
        assert_eq!(db.within(p, &caps(5, 3, 2), D17), Within, "{by}");
        assert_eq!(
            db.within(p, &caps(2, 3, 2), D17),
            Exceeded(Cap::Usd),
            "{by}"
        );
        assert_eq!(
            db.within(p, &caps(5, 3, 1), D17),
            Exceeded(Cap::Concurrent),
            "{by}"
        );
        db.set_status(&next, Status::Running);
        assert_eq!(
            db.within(p, &caps(5, 3, 1), D17),
            Exceeded(Cap::Concurrent),
            "{by}"
        );

        // 後継の run の費用で累計の上限に達する（2 + 2 USD）。
        assert_eq!(db.within(p, &caps(4, 3, 2), D17), Within, "{by}");
        db.paid(&next, "r2", "2026-12-17");
        assert_eq!(
            db.within(p, &caps(4, 3, 2), D17),
            Exceeded(Cap::Usd),
            "{by}"
        );
    }
}

/// 失敗と retry を繰り返しても、3 つの量は増えるか保たれるだけ。後継の費用不明も止める。
#[test]
fn decision_loop_budget_retry_chain_never_restores_the_budget() {
    let db = Db::new();
    let p = ProjectId::new();
    let mut current = db.adopted(p, Status::Running);
    for n in 1..=3u64 {
        db.paid(
            &current,
            &format!("r{n}"),
            &format!("2026-12-{:02}", 15 + n),
        );
        db.set_status(&current, Status::Failed);
        let spent = n * USD_PER_RUN / 1_000_000;
        let now = format!("2027-01-{n:02}T00:00:00Z");
        assert_eq!(db.within(p, &caps(spent, 99, 1), &now), Exceeded(Cap::Usd));
        assert_eq!(
            db.within(p, &caps(spent + 1, n as u32, 1), &now),
            Exceeded(Cap::Attempts)
        );
        assert_eq!(
            db.within(p, &caps(spent + 1, n as u32 + 1, 1), &now),
            Within
        );
        current = retry(
            &db,
            &current,
            if n % 2 == 0 {
                "human:maeda"
            } else {
                "cos:run-2"
            },
        );
        db.set_status(&current, Status::Running);
    }
    db.run(&current, "unknown", "2026-12-19", PRICED, None);
    assert_eq!(
        db.within(p, &caps(99, 99, 99), D17),
        Exceeded(Cap::UsdUnknown)
    );
}

/// 失敗した root を、API と同じ組み立て（`plan_retry`）で `SqliteStore::retry_task` に渡す。
fn retry(db: &Db, original: &Task, by: &str) -> Task {
    let next =
        crate::retry::plan_retry(&db.store, original.id, true, None, false, at(D17)).unwrap();
    db.store.retry_task(original.id, &next, by).unwrap();
    assert_ne!(next.id, original.id);
    next
}

// ---- 同じ失敗の回数 ----

const REASON: &str = "check failed: exit 101 after 12s";

fn failures(
    db: &Db,
    project: ProjectId,
    kind: &str,
    reason: &str,
    since: Option<&str>,
) -> SameFailures {
    let sig = failure_signature(kind, reason);
    let mut f = same_failure_count(&db.store, &project.to_string(), &sig, since).unwrap();
    f.failed_roots.sort();
    f
}

/// controller の状態の行が無い案件（wake が入らない）でも、root の失敗の event から数える。
#[test]
fn decision_loop_budget_same_failure_counts_root_events_without_a_controller() {
    let db = Db::new();
    let (p, other) = (ProjectId::new(), ProjectId::new());
    let a = db.root(p, Status::Failed);
    let b = db.root(p, Status::Failed);
    db.fail(&a, REASON, "2026-12-14T00:00:00Z");
    db.fail(&b, "check failed: exit 1 after  9s", "2026-12-15T00:00:00Z");
    // 同じ root の 2 回目の失敗（reopen の後）は 2 回に数え、id は 1 つ。
    db.fail(&b, REASON, "2026-12-16T00:00:00Z");
    // 数えない: 違う理由、違う種類（review の不合格）、失敗でない遷移、案件の違う root、root でない task。
    db.fail(&a, "build failed", "2026-12-16T00:00:00Z");
    db.fail(&a, "review_fail", "2026-12-16T00:00:00Z");
    db.transition(&a, Status::Cancelled, REASON, "2026-12-16T00:00:00Z");
    db.fail(
        &db.root(other, Status::Failed),
        REASON,
        "2026-12-16T00:00:00Z",
    );
    let mut child = db.root(p, Status::Failed);
    child.parent_id = Some(a.id);
    child.id = TaskId::new();
    db.store.create_task(&child, vec![]).unwrap();
    db.fail(&child, REASON, "2026-12-16T00:00:00Z");
    assert!(
        db.store
            .project_wakes_all(&p.to_string())
            .unwrap()
            .is_empty()
    );

    let mut roots = vec![a.id, b.id];
    roots.sort();
    assert_eq!(
        failures(&db, p, "root_failed", REASON, None),
        SameFailures {
            count: 3,
            failed_roots: roots
        }
    );
    assert_eq!(
        failures(&db, p, "review_failed", "review_fail", None),
        SameFailures {
            count: 1,
            failed_roots: vec![a.id]
        }
    );
    assert_eq!(
        failures(&db, p, "root_failed", "review_fail", None),
        SameFailures::default(),
        "review の不合格の種類は review_failed"
    );
}

#[test]
fn decision_loop_budget_same_failure_counts_from_since() {
    let db = Db::new();
    let p = ProjectId::new();
    let roots: Vec<Task> = (0..3).map(|_| db.root(p, Status::Failed)).collect();
    db.fail(&roots[0], REASON, "2026-12-14T00:00:00Z");
    db.fail(&roots[1], REASON, "2026-12-15T00:00:00Z");
    db.fail(&roots[2], REASON, "2026-12-15T00:00:00.5Z");
    let count = |since| failures(&db, p, "root_failed", REASON, since).count;
    assert_eq!(count(None), 3);
    assert_eq!(count(Some("2026-12-13T00:00:00Z")), 3);
    // 数え始めちょうどの失敗は数え、前の失敗は数えない。時刻として比べる（小数秒・offset の表記に依らない）。
    assert_eq!(count(Some("2026-12-15T00:00:00Z")), 2);
    assert_eq!(count(Some("2026-12-15T09:00:00+09:00")), 2);
    assert_eq!(count(Some("2026-12-15T00:00:00.25Z")), 1);
    assert_eq!(count(Some("2026-12-16T00:00:00Z")), 0);
    // 読めない数え始めは 0 回にも全部にもしない。
    let sig = failure_signature("root_failed", REASON);
    assert!(same_failure_count(&db.store, &p.to_string(), &sig, Some("yesterday")).is_err());
}

// ADR 2026-11-06-budget-usd-caps 付記 2026-12-22 A1〜A3: コメントの割り込みで止めた run の usage。
// 守る不変条件: 割り込みまでに harness が報告した usage（runs 索引の途中の値）は `WorkerFinished` と行に残り、1 日の予算と
// 自己改善の累計に既知の費用として入る。daemon が何も知らない run は費用不明で止める。既存の試験は終わった行を直接置くだけで、
// 割り込みの経路が usage をどう残すかを見ていない。

const INTERRUPT_DAY: &str = "2026-12-22";

/// `adopt` に結んだ root を、run `run` が lease を持って走っている状態で作る。`report` なら途中の usage（2 USD）を記録する。
fn running_adopted(db: &Db, project: ProjectId, run: &str, report: bool) -> Task {
    let root = db.adopted(project, Status::Running);
    let lease = serde_json::json!({
        "worker_run_id": run,
        "expires_at": format!("{INTERRUPT_DAY}T04:00:00Z"),
    });
    db.conn()
        .execute(
            "UPDATE tasks SET json = json_set(json, '$.lease', json(?1)) WHERE id = ?2",
            rusqlite::params![lease.to_string(), root.id.to_string()],
        )
        .unwrap();
    db.store
        .run_index_start(RunRow {
            run_id: run.into(),
            task_id: root.id.to_string(),
            work_unit_id: None,
            role: RunIndexRole::Worker,
            seq: 1,
            status: RunIndexStatus::Running,
            adapter: Some("claude_code".into()),
            model: Some(PRICED.into()),
            account: None,
            session_id: None,
            checkpoint: None,
            usage: None,
            metrics: None,
            started_at: format!("{INTERRUPT_DAY}T01:00:00Z"),
            finished_at: None,
        })
        .unwrap();
    if report {
        // `TaskSink::usage_progress` と同じ書き込み（ADR 2026-10-20-mlsys-main2-fixes D1-3）。
        let usage = Usage {
            input_tokens: Some(1_000_000),
            ..Usage::default()
        };
        assert!(db.store.run_index_progress_usage(run, &usage).unwrap());
    }
    root
}

/// 人のコメントで割り込み、`WorkerFinished.usage` と runs の行の usage を返す。
fn interrupt_by_comment(db: &Db, root: &Task, run: &str) -> (Vec<Option<Usage>>, Option<Usage>) {
    let now = at(&format!("{INTERRUPT_DAY}T02:00:00Z"));
    let r = crate::comment::post_human_comment_as(
        &db.store,
        root.id,
        Some("human:web".into()),
        "止めて".into(),
        now,
    )
    .unwrap();
    assert_eq!(r.effect, crate::comment::CommentEffect::Interrupted);
    let finished = db
        .store
        .events_for(root.id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkerFinished {
                run_id,
                outcome,
                usage,
                ..
            } if run_id == run => {
                assert_eq!(outcome, crate::comment::INTERRUPTED_OUTCOME);
                Some(usage)
            }
            _ => None,
        })
        .collect();
    let row = db.store.run_index_get(run).unwrap().unwrap();
    (finished, row.usage)
}

fn today(db: &Db, project: ProjectId) -> BudgetUsage {
    usage_on_day(
        &db.store,
        &project.to_string(),
        INTERRUPT_DAY,
        at(&format!("{INTERRUPT_DAY}T03:00:00Z")),
        &BudgetRates::default(),
    )
    .unwrap()
}

/// コメントの割り込み: 報告された usage が event と行に残り、費用不明に数えない（付記 A1・A2）。
#[test]
fn decision_loop_budget_comment_interrupt_counts_the_reported_usage() {
    let db = Db::new();
    let project = ProjectId::new();
    let root = running_adopted(&db, project, "r-comment", true);
    let reported = Some(Usage {
        input_tokens: Some(1_000_000),
        ..Usage::default()
    });

    let (finished, row) = interrupt_by_comment(&db, &root, "r-comment");

    assert_eq!(finished, vec![reported]);
    assert_eq!(row, reported);
    let u = today(&db, project);
    assert_eq!((u.usd_unknown_runs, u.usd_micros), (0, USD_PER_RUN));
    assert_eq!(
        db.within(project, &caps(10, 10, 10), "2026-12-22T03:00:00Z"),
        Within
    );
    // 下限の 2 USD は累計に入る（上限 2 USD なら Usd で止まる）。
    assert_eq!(
        db.within(project, &caps(2, 10, 10), "2026-12-22T03:00:00Z"),
        Exceeded(Cap::Usd)
    );
}

/// コメントの割り込みで daemon が usage を何も知らない run: 費用不明で止める（付記 A3、fail-closed）。
#[test]
fn decision_loop_budget_comment_interrupt_without_reported_usage_stops() {
    let db = Db::new();
    let project = ProjectId::new();
    let root = running_adopted(&db, project, "r-comment", false);

    let (finished, row) = interrupt_by_comment(&db, &root, "r-comment");

    assert_eq!(finished, vec![None]);
    assert_eq!(row, None);
    let u = today(&db, project);
    assert_eq!(u.usd_unknown_runs, 1);
    assert_eq!(
        db.within(project, &caps(10, 10, 10), "2026-12-22T03:00:00Z"),
        Exceeded(Cap::UsdUnknown)
    );
}
