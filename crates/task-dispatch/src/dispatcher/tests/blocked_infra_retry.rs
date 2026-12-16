//! ADR 2026-12-16-blocked-infra-unit-retry: 木の子の基盤の失敗で `blocked(infra)` になった unit の、その後。
//!
//! 守る不変条件: 子が直接 rereview・reopen されたら unit は子を追う（`running` に戻り、子の done で done になって親が進む。D4）。人の
//! やり直し（`task_ops::unit_retry`）は、判定されなかった子なら同じ子の判定だけを、それ以外は新しい子 1 つで行い（D2）、重ねても子は増え
//! ない。止まった後の子の基盤の失敗は自動でやり直さず、止まるたびに障害通知を 1 件出す（D5）。
//! 既存の試験（`reviewer_not_judged_rerun.rs`・`tree_replan.rs` の `child_infra_failure_is_not_a_question`）は unit が `blocked(infra)` に
//! なった時点で終わるので、そこから戻れないことを検出できない。偽の adapter は実時間の sleep を使わない（tick の間の待ちは
//! `start_paused` の仮想の時計）。
use super::reviewer_not_judged_rerun::{
    children_titled, reviewed_task_unit, run_until_quiet, tree_infra_notes, tree_root, worker_runs,
};
use super::tree::{
    assert_replay_is_clean, stage, task_unit, tree_dispatcher, unit, unit_reasons, v3_plan,
};
use super::*;
use std::sync::atomic::AtomicBool;
use task_core::{WorkUnitBlockedReason, WorkUnitStatus};
use task_ops::OpsError;
use task_ops::unit_retry::{
    UnitRetryAction, UnitRetryRequest, UnitRetryResult, retry_blocked_unit,
};

/// planner run には計画を 1 回書く。`worker_down` の間、worker run（planner・reviewer でない run）は分類できない失敗（基盤の失敗）、
/// `reviewer_down` の間、木の子の reviewer run は reviewer の infra failure で終わる。どちらも立っていなければ全部通る。
struct FoundationAdapter {
    plan: StdMutex<Option<String>>,
    worker_down: AtomicBool,
    reviewer_down: AtomicBool,
}

impl FoundationAdapter {
    fn new(plan: String, worker_down: bool, reviewer_down: bool) -> Arc<Self> {
        Arc::new(FoundationAdapter {
            plan: StdMutex::new(Some(plan)),
            worker_down: AtomicBool::new(worker_down),
            reviewer_down: AtomicBool::new(reviewer_down),
        })
    }

    /// 基盤が直った。
    fn repaired(&self) {
        self.worker_down.store(false, Ordering::SeqCst);
        self.reviewer_down.store(false, Ordering::SeqCst);
    }
}

#[async_trait]
impl WorkerAdapter for FoundationAdapter {
    fn id(&self) -> &str {
        "instant"
    }
    async fn run(
        &self,
        req: RunRequest,
        _run_id: &str,
        _limits: RunLimits,
        _sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        std::fs::create_dir_all(&req.artifacts_dir).unwrap();
        if req.context.execution_planner.is_some() {
            if let Some(json) = self.plan.lock().unwrap().take() {
                std::fs::write(req.artifacts_dir.join("execution-plan.json"), json).unwrap();
            }
            return Ok(done_outcome());
        }
        if req.task.kind == TaskKind::Review {
            if self.reviewer_down.load(Ordering::SeqCst) && req.task.title == "Review: Child c" {
                return Ok(RunOutcome {
                    terminal: Terminal::Error {
                        message: "claude result: error_during_execution".into(),
                        retryable: true,
                        usage: None,
                    },
                    exit_code: Some(1),
                });
            }
            let verdicts: Vec<String> = (0..req.task.acceptance.len().max(4))
                .map(|i| format!(r#"{{"criterion":{i},"pass":true,"reason":"ok"}}"#))
                .collect();
            std::fs::write(
                req.artifacts_dir.join("review.json"),
                format!(r#"{{"verdicts":[{}]}}"#, verdicts.join(",")),
            )
            .unwrap();
            return Ok(done_outcome());
        }
        if self.worker_down.load(Ordering::SeqCst) {
            return Err(AdapterError::Other("simulated harness crash".into()));
        }
        Ok(done_outcome())
    }
}

/// `c` だけの木を、unit が `blocked(infra)` になるまで走らせた形。
struct Blocked {
    _dir: tempfile::TempDir,
    store: Arc<SqliteStore>,
    adapter: Arc<FoundationAdapter>,
    d: Dispatcher,
    root: TaskId,
}

impl Blocked {
    /// 子 `c` の unit は、`reviewed` なら reviewer が判定できずに（作り直しなし・rereview 1 回）、そうでなければ worker の基盤の失敗で
    /// （作り直し 1 回）止まる。
    async fn after_infra_failures(reviewed: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
        let root = tree_root(dir.path(), 0);
        store.create_task(&root, vec![]).unwrap();
        let c = match reviewed {
            true => reviewed_task_unit("c", "s1"),
            false => task_unit("c", "s1", &[], "true"),
        };
        let plan = v3_plan(vec![stage("s1", false)], vec![c]);
        let adapter = FoundationAdapter::new(plan, !reviewed, reviewed);
        let mut d = tree_dispatcher(&store, adapter.clone());
        d.config.max_infra_retries = 0;
        d.config.max_reviewer_retries = 0;
        run_until_quiet(&mut d, &store, 1500).await;
        let blocked = Blocked {
            _dir: dir,
            store,
            adapter,
            d,
            root: root.id,
        };
        blocked.assert_blocked(1);
        blocked
    }

    fn unit(&self) -> task_core::WorkUnitRow {
        unit(&self.store.work_units_for(self.root).unwrap(), "c").clone()
    }

    fn children(&self) -> Vec<Task> {
        children_titled(&self.store, self.root, "c")
    }

    fn last_child(&self) -> Task {
        self.children().pop().unwrap()
    }

    fn reasons(&self) -> Vec<String> {
        unit_reasons(&self.store.events_for(self.root).unwrap(), "c")
    }

    /// unit は最後の子を持つ `blocked(infra)`、その子は failed、障害通知は `notes` 件、親は ready。
    fn assert_blocked(&self, notes: usize) {
        let c = self.unit();
        assert_eq!(
            (c.status, c.blocked_reason),
            (WorkUnitStatus::Blocked, Some(WorkUnitBlockedReason::Infra)),
            "{:?}",
            self.reasons()
        );
        let child = self.last_child();
        assert_eq!(c.child_task_id, Some(child.id.to_string()));
        assert_eq!(child.status, Status::Failed);
        assert_eq!(tree_infra_notes(&self.store).len(), notes);
        let root = self.store.get(self.root).unwrap().unwrap();
        assert_eq!(root.status, Status::Ready);
    }

    /// 画面の「この unit をやり直す」と同じ要求（`expected` は画面で見た子）。
    fn retry(&self, expected: TaskId) -> Result<UnitRetryResult, OpsError> {
        let unit = self.unit();
        retry_blocked_unit(
            &self.store,
            &self.d.config.roles,
            &self.d.config.genres,
            &UnitRetryRequest {
                task_id: self.root,
                work_unit_id: &unit.id,
                expected_child_task_id: Some(expected),
                by: "human:test",
            },
            OffsetDateTime::now_utc(),
            |_| Ok(()),
        )
    }

    fn assert_refused(&self, expected: TaskId) {
        let err = self.retry(expected).expect_err("断る");
        assert!(
            matches!(err, OpsError::WorkUnitNotRetryable { .. }),
            "{err}"
        );
    }

    /// 木が終わった: 子・unit・親が done。
    fn assert_done(&self) {
        assert_eq!(self.last_child().status, Status::Done);
        assert_eq!(
            self.unit().status,
            WorkUnitStatus::Done,
            "{:?}",
            self.reasons()
        );
        let root = self.store.get(self.root).unwrap().unwrap();
        assert_eq!(root.status, Status::Done, "親が進む");
        assert_replay_is_clean(&self.store);
    }
}

/// D4: reviewer に判定されずに止まった子を人が直接 rereview すると、unit は子を追って `running` になり（worker run は増えない）、合格で
/// unit も done、親が進む。
#[tokio::test(start_paused = true)]
async fn blocked_infra_unit_follows_a_direct_rereview_of_the_child() {
    let mut b = Blocked::after_infra_failures(true).await;
    let child = b.last_child().id;
    b.adapter.repaired();
    task_ops::comment::rereview(&b.store, child, Some(Status::Failed)).unwrap();
    b.d.tick().unwrap();
    assert_eq!(b.unit().status, WorkUnitStatus::Running, "子を追う");
    assert_eq!(b.unit().blocked_reason, None);

    run_until_quiet(&mut b.d, &b.store, 1500).await;
    b.assert_done();
    assert_eq!(b.children().len(), 1);
    assert_eq!(worker_runs(&b.store, child), 1, "判定だけをやり直す");
    assert_eq!(
        b.reasons(),
        [
            "child_created",
            "child_infra_failed",
            "child_resumed",
            "child_done"
        ]
    );
}

/// D4: worker の基盤の失敗で止まった子を人が直接 reopen すると、unit は子を追って `running` になり、done で unit も done、親が進む。
#[tokio::test(start_paused = true)]
async fn blocked_infra_unit_follows_a_direct_reopen_of_the_child() {
    let mut b = Blocked::after_infra_failures(false).await;
    let child = b.last_child().id;
    b.adapter.repaired();
    task_ops::comment::reopen(&b.store, child, Some(Status::Failed)).unwrap();

    run_until_quiet(&mut b.d, &b.store, 1500).await;
    b.assert_done();
    assert_eq!(b.last_child().id, child);
    assert_eq!(b.children().len(), 2, "新しい子は作らない");
    assert_eq!(
        b.reasons(),
        [
            "child_created",
            "child_infra_retry",
            "child_infra_failed",
            "child_resumed",
            "child_done"
        ]
    );
}

/// D2・D5: reviewer に判定されなかった子のやり直しは同じ子の判定だけ（子は reviewing、worker run は 1 のまま、子は増えない）。基盤が
/// 直っていなければ、自動で続けずに `blocked(infra)` に戻り、同じ子でも障害通知がもう 1 件出る。直ってからのやり直しで木が終わる。
#[tokio::test(start_paused = true)]
async fn blocked_infra_retry_rereviews_the_child_the_reviewer_could_not_judge() {
    let mut b = Blocked::after_infra_failures(true).await;
    let child = b.last_child().id;
    let reviews = |b: &Blocked| {
        let events = b.store.events_for(child).unwrap();
        let reviewed =
            |e: &Event| matches!(e, Event::Transitioned { reason, .. } if reason == "review_fail");
        events.iter().filter(|(_, e)| reviewed(e)).count()
    };
    assert_eq!(reviews(&b), 2, "最初の review と自動の rereview 1 回");

    let result = b.retry(child).unwrap();
    assert_eq!(result.action, UnitRetryAction::Rereview);
    assert_eq!(
        (result.child_task_id, result.previous_child_task_id),
        (child, child)
    );
    assert_eq!(b.unit().status, WorkUnitStatus::Running);
    assert_eq!(b.last_child().status, Status::Reviewing);
    b.assert_refused(child);
    run_until_quiet(&mut b.d, &b.store, 1500).await;
    b.assert_blocked(2);
    assert_eq!(reviews(&b), 3, "人のやり直しの後は自動で rereview しない");
    assert_replay_is_clean(&b.store);

    b.adapter.repaired();
    b.retry(child).unwrap();
    run_until_quiet(&mut b.d, &b.store, 1500).await;
    b.assert_done();
    assert_eq!(b.children().len(), 1);
    assert_eq!(worker_runs(&b.store, child), 1, "worker run は起きない");
    assert_eq!(
        b.reasons(),
        [
            "child_created",
            "child_infra_failed",
            "child_infra_manual_retry",
            "child_infra_failed",
            "child_infra_manual_retry",
            "child_done"
        ]
    );
}

/// D2・D5: worker の基盤の失敗で止まった子のやり直しは、同じ unit から新しい子を 1 つだけ作る（attempt + 1・同じ基点）。二重の要求と、
/// 前の子を見たままの要求は断り、子は増えない。新しい子がまた基盤の失敗なら自動で作り直さない。
#[tokio::test(start_paused = true)]
async fn blocked_infra_retry_recreates_one_child_from_the_same_unit() {
    let mut b = Blocked::after_infra_failures(false).await;
    let failed = b.last_child();
    let result = b.retry(failed.id).unwrap();
    assert_eq!(result.action, UnitRetryAction::Recreate);
    assert_eq!(result.previous_child_task_id, failed.id);
    b.assert_refused(failed.id);
    b.assert_refused(result.child_task_id);
    let next = b.store.get(result.child_task_id).unwrap().unwrap();
    assert_eq!(next.status, Status::Ready);
    let (old, new) = (failed.tree.unwrap(), next.tree.unwrap());
    assert_eq!(new.base_commit, old.base_commit);
    assert_eq!(new.parent_unit.unwrap().attempt, 3);
    assert_eq!(b.unit().status, WorkUnitStatus::Running);
    assert_eq!(b.unit().child_task_id, Some(next.id.to_string()));
    assert_eq!(b.children().len(), 3);

    run_until_quiet(&mut b.d, &b.store, 1500).await;
    b.assert_blocked(2);
    assert_eq!(
        b.children().len(),
        3,
        "人のやり直しの後は自動で作り直さない"
    );
    b.assert_refused(failed.id);
    assert_replay_is_clean(&b.store);

    b.adapter.repaired();
    b.retry(next.id).unwrap();
    run_until_quiet(&mut b.d, &b.store, 1500).await;
    b.assert_done();
    assert_eq!(b.children().len(), 4);
}

/// D5: 人のやり直しで作った子が、今度は reviewer に初めて判定されずに終わった（自動なら 1 回 rereview する形）ときも、自動で続けずに止まる。
/// 次の人のやり直しはその子の判定だけをやり直す。
#[tokio::test(start_paused = true)]
async fn blocked_infra_retry_does_not_chain_into_an_automatic_rereview() {
    let mut b = Blocked::after_infra_failures(true).await;
    let first = b.last_child().id;
    // 最初の子は人が reopen し、worker からやり直す。review の列は新しい worker の出力で数え直しになる。
    task_ops::comment::reopen(&b.store, first, Some(Status::Failed)).unwrap();
    run_until_quiet(&mut b.d, &b.store, 1500).await;
    let events = b.store.events_for(first).unwrap();
    assert_eq!(
        task_ops::derive::reviewer_not_judged_reviews(&events),
        1,
        "新しい worker の出力では初めて"
    );
    b.assert_blocked(2);
    assert_eq!(worker_runs(&b.store, first), 2);

    b.adapter.repaired();
    let result = b.retry(first).unwrap();
    assert_eq!(result.action, UnitRetryAction::Rereview);
    run_until_quiet(&mut b.d, &b.store, 1500).await;
    b.assert_done();
    assert_eq!(b.children().len(), 1);
    assert_eq!(worker_runs(&b.store, first), 2);
}
