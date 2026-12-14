//! 回収（`SqliteStore::recover_work_unit`）と credential の再開（`credential_resume::requeue_work_unit`）で
//! `needs_continuation` を選ぶ条件と、continuation の run の前置き（`RunContext.continuation`）を組む
//! `Dispatcher::work_unit_continuation_context` が読む checkpoint の一致を確かめる。
//!
//! 守る不変条件（ADR 2026-12-09-wu-continuation-checkpoint）: unit の現在の窓（ADR-0072 D17: replan の後）の run が
//! checkpoint を残した unit の continuation の run には、窓の中で checkpoint を持つ最後の run の checkpoint が前置きに
//! 入る。窓に checkpoint を残した run の無い unit（replan の前の run だけが checkpoint を持つ unit を含む）は `ready` に
//! 戻り、前置きは無い。
//!
//! 既存の試験が検出できない理由: `orphan_work_units::restart_with_checkpoint_preserves_continuation_and_counters` は
//! unit の状態と計数だけを見て、再 dispatch した run の `RunContext.continuation` を見ない。
//! `work_units::a_work_unit_yield_continues_with_a_checkpoint_scoped_to_that_work_unit` は最後の run が checkpoint を
//! 持つ通常の continuation だけを通る。`needed_before_hold_reclaimed_run` は直す前、前置きが空になることを「範囲外」と
//! 書いて確かめなかった。credential の試験（`credential_e2e`・`credential_resume`）は checkpoint の無い unit しか
//! 待たせない。replan の前の run の checkpoint を回収・credential の再開で新しい版に渡さないこと（D17）を確かめる試験は
//! 無かった（`wu_cp_keep_replan_`）。
//!
//! DB は一時 file、worker は `RunContext` を記録して終わらない probe、時刻は注入時計（credential）か固定の
//! RFC3339。実 LLM・sleep・壁時計の待ちは使わない（`tokio::time::timeout` は worker の起動の待ちの上限だけ）。
use super::credential_e2e::{DUMMY, E2e, Scripted};
use super::credential_gate::jev_pick;
use super::orphan_takeover::new_active;
use super::*;
use crate::credential_resume::VerifyOutcome;

/// 渡された `RunContext` を記録し、起動を知らせて終わらない worker。
struct Probe {
    seen: Arc<StdMutex<Vec<task_worker::RunContext>>>,
    started: Arc<tokio::sync::Notify>,
}

#[async_trait]
impl WorkerAdapter for Probe {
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
        self.seen.lock().unwrap().push(req.context.clone());
        self.started.notify_one();
        std::future::pending().await
    }
}

/// v2 の計画（段 `build`、unit `a`）の task と、unit `a` の run の履歴を store に直接組む。
struct Fixture {
    _dir: Option<tempfile::TempDir>,
    store: Arc<SqliteStore>,
    task: TaskId,
    seen: Arc<StdMutex<Vec<task_worker::RunContext>>>,
    started: Arc<tokio::sync::Notify>,
}

/// run の終わり方と、その run が残した checkpoint（`completed` の 1 行で見分ける）。
struct PastRun {
    status: RunIndexStatus,
    completed: Option<&'static str>,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store: Arc<SqliteStore> =
            Arc::new(SqliteStore::open(&dir.path().join("test.db")).unwrap());
        let root = dir.path().to_path_buf();
        Self::on(store, &root, Some(dir))
    }

    fn on(store: Arc<SqliteStore>, root: &std::path::Path, dir: Option<tempfile::TempDir>) -> Self {
        let task = new_task(root, Check::Reviewer, 2);
        store.insert(&task).unwrap();
        adopt_v2_plan(&store, task.id, &["build"], vec![v2_wu("a", "build", &[])]);
        Self {
            _dir: dir,
            store,
            task: task.id,
            seen: Arc::new(StdMutex::new(Vec::new())),
            started: Arc::new(tokio::sync::Notify::new()),
        }
    }

    fn probe(&self) -> Arc<Probe> {
        Arc::new(Probe {
            seen: self.seen.clone(),
            started: self.started.clone(),
        })
    }

    fn unit(&self) -> WorkUnitRow {
        self.store
            .work_units_for(self.task)
            .unwrap()
            .into_iter()
            .find(|u| u.key == "a")
            .unwrap()
    }

    fn checkpoint(&self, run: &str, seq: u32, completed: &str) -> Checkpoint {
        serde_json::from_value(serde_json::json!({
            "schema": "celeris.checkpoint/1", "task_id": self.task.to_string(),
            "work_unit": self.unit().id, "run_id": run, "run_seq": seq,
            "end": "yielded", "source": "worker", "completed": [completed],
            "next_action": "continue", "created_at": "2026-12-09T00:00:00Z"
        }))
        .unwrap()
    }

    /// unit `a` の run を 1 本足す（`runs` の行と `WorkerStarted`）。`finish` があれば閉じる。
    fn add_run(&self, seq: u32, finish: Option<PastRun>) -> String {
        self.add_run_at(seq, "2026-12-09T00:00:00Z", finish)
    }

    /// [`Self::add_run`] の `started_at` を指定する版（replan をまたぐ行は違う `started_at` を持つ。
    /// ADR 2026-12-09-wu-continuation-checkpoint D2 の並びの同値）。
    fn add_run_at(&self, seq: u32, started_at: &str, finish: Option<PastRun>) -> String {
        let run = ulid::Ulid::new().to_string();
        self.store
            .append_event(
                self.task,
                &Event::WorkerStarted {
                    run_id: run.clone(),
                    adapter: "instant".into(),
                    model: "m".into(),
                    provider: Some("p1".into()),
                    account: None,
                    role: None,
                    task_role: None,
                },
            )
            .unwrap();
        self.store
            .run_index_start(RunRow {
                run_id: run.clone(),
                task_id: self.task.to_string(),
                work_unit_id: Some(self.unit().id),
                role: RunIndexRole::Worker,
                seq,
                status: RunIndexStatus::Running,
                adapter: Some("instant".into()),
                model: Some("m".into()),
                account: None,
                session_id: None,
                checkpoint: None,
                usage: None,
                metrics: None,
                started_at: started_at.into(),
                finished_at: None,
            })
            .unwrap();
        if let Some(past) = finish {
            self.finish(&run, seq, past);
        }
        run
    }

    fn finish(&self, run: &str, seq: u32, past: PastRun) {
        let checkpoint = past.completed.map(|c| self.checkpoint(run, seq, c));
        self.store
            .run_index_finish(
                run,
                past.status,
                checkpoint,
                None,
                None,
                OffsetDateTime::now_utc(),
            )
            .unwrap();
    }

    /// unit `a` の行を書き換える（`runs`・`continuations`・`last_run_id`・状態）。
    fn set_unit(&self, status: WorkUnitStatus, runs: u32, continuations: u32, last_run: &str) {
        let mut wu = self.unit();
        wu.status = status;
        wu.runs = runs;
        wu.continuations = continuations;
        wu.last_run_id = Some(last_run.to_string());
        if status == WorkUnitStatus::Running {
            wu.lease_run_id = Some(last_run.to_string());
            wu.lease_expires_at = Some(rfc3339(
                OffsetDateTime::now_utc() + Duration::from_secs(3600),
            ));
        }
        self.store
            .work_units_apply(self.task, vec![], vec![wu], vec![])
            .unwrap();
    }

    /// ADR-0072 D17: unit `a` の objective を変えた版を task_ops の replan（`task_ops::execution::replan`、本物の経路）で
    /// 採用する。持ち越した `a` は `ready` になり、`runs`・`continuations` を 0 に戻し `last_run_id` を落とす（run の行は残る）。
    fn replan(&self) {
        let mut spec = self
            .store
            .execution_plan_active(self.task)
            .unwrap()
            .unwrap()
            .spec;
        let a = spec.work_units.iter_mut().find(|w| w.key == "a").unwrap();
        a.objective = "replan の後の a".into();
        task_ops::execution::replan(
            self.store.as_ref(),
            self.task,
            spec,
            "D17".to_string(),
            task_core::PlanOrigin::Fixture,
            None,
            task_core::ExecutionLimits::default(),
            OffsetDateTime::now_utc(),
            None,
        )
        .unwrap();
        let a = self.unit();
        assert_eq!(
            (
                a.status,
                a.runs,
                a.continuations,
                a.last_run_id.clone(),
                a.last_checkpoint_run_id.clone()
            ),
            (WorkUnitStatus::Ready, 0, 0, None, None),
            "the replan carries a over with a fresh window: {a:?}"
        );
    }

    /// 走っている run（`running` の unit と run の行、task の lease）を、割り込みで lease を外した状態にする。
    fn running_then_interrupted(&self, runs: u32, continuations: u32) -> String {
        assert!(
            self.store
                .acquire_lease(self.task, "phase:test:build", Duration::from_secs(3600))
                .unwrap()
        );
        let run = self.add_run(runs, None);
        self.set_unit(WorkUnitStatus::Running, runs, continuations, &run);
        self.store
            .apply_transition(self.task, Trigger::Interrupt, None)
            .unwrap();
        assert!(self.store.get(self.task).unwrap().unwrap().lease.is_none());
        run
    }

    /// 持ち主の無い running の unit を回収し（`restart_reconcile`。`recover_work_unit` を通る）、回収の後の unit を返す。
    fn reclaim(&self, d: &mut Dispatcher) -> WorkUnitRow {
        d.reconcile_ownerless_runs();
        let unit = self.unit();
        let reasons: Vec<String> = self
            .store
            .events_for(self.task)
            .unwrap()
            .into_iter()
            .filter_map(|(_, e)| match e {
                Event::WorkUnitTransitioned {
                    work_unit_id,
                    from: WorkUnitStatus::Running,
                    reason,
                    ..
                } if work_unit_id == unit.id => Some(reason),
                _ => None,
            })
            .collect();
        assert_eq!(reasons, vec!["restart_reconcile".to_string()]);
        unit
    }

    /// repo probe の完了後に unit `a` の run を起こし、その run に渡った `RunContext.continuation` の checkpoint の
    /// `completed` を返す（前置きが無ければ `None`）。
    async fn dispatch_continuation(&self, d: &mut Dispatcher) -> Option<serde_json::Value> {
        let task = self.store.get(self.task).unwrap().unwrap();
        wait_for_repo_facts(&d.repo_facts, || d.try_task_workspaces_for(&task));
        d.tick().unwrap();
        tokio::time::timeout(Duration::from_secs(10), self.started.notified())
            .await
            .expect("worker started");
        d.crash_for_test();
        let seen = self.seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "one run dispatched");
        seen[0]
            .continuation
            .as_ref()
            .map(|c| c.checkpoint["completed"].clone())
    }
}

fn completed(s: &str) -> Option<serde_json::Value> {
    Some(serde_json::json!([s]))
}

/// (1) run 1 が checkpoint を残して yield（`needs_continuation`、`continuations = 1`）→ run 2（continuation）が
/// checkpoint を残さずに止まり、持ち主の無い running の unit として回収（`restart_reconcile`）される。
/// unit は run 1 の checkpoint で `needs_continuation` に戻る。次の continuation の run の前置きに run 1 の
/// checkpoint が入る。
#[tokio::test]
async fn wu_cp_repro_reclaimed_continuation_gets_the_earlier_checkpoint() {
    let f = Fixture::new();
    f.add_run(
        1,
        Some(PastRun {
            status: RunIndexStatus::Yielded,
            completed: Some("run 1 の成果"),
        }),
    );
    let run2 = f.running_then_interrupted(2, 1);
    f.finish(
        &run2,
        2,
        PastRun {
            status: RunIndexStatus::Cancelled,
            completed: None,
        },
    );
    let mut d = new_active(&f.store, f.probe());
    let after = f.reclaim(&mut d);
    assert_eq!(
        (after.status, after.runs, after.continuations),
        (WorkUnitStatus::NeedsContinuation, 2, 1),
        "{after:?}"
    );
    assert_eq!(
        f.dispatch_continuation(&mut d).await,
        completed("run 1 の成果"),
        "the continuation after the reclaim carries run 1's checkpoint"
    );
}

/// (2) `restart_with_checkpoint` の形: 最初の run が checkpoint を残して止まり（`continuations = 0` のまま）、
/// 回収で `needs_continuation` に戻る。continuation の run の前置きにその checkpoint が入る。
#[tokio::test]
async fn wu_cp_repro_reclaimed_with_zero_continuations_gets_the_checkpoint() {
    let f = Fixture::new();
    let run1 = f.running_then_interrupted(1, 0);
    f.finish(
        &run1,
        1,
        PastRun {
            status: RunIndexStatus::Cancelled,
            completed: Some("run 1 の成果"),
        },
    );
    let mut d = new_active(&f.store, f.probe());
    let after = f.reclaim(&mut d);
    assert_eq!(
        (after.status, after.runs, after.continuations),
        (WorkUnitStatus::NeedsContinuation, 1, 0),
        "{after:?}"
    );
    assert_eq!(
        f.dispatch_continuation(&mut d).await,
        completed("run 1 の成果"),
        "the continuation after the reclaim carries the checkpoint"
    );
}

/// credential の待ちと再開の道具（`credential_e2e::E2e` の一時 DB・secrets_dir・注入時計・mock 検証）。
struct CredentialFlow {
    e: E2e,
    f: Fixture,
}

impl CredentialFlow {
    fn new() -> Self {
        let e = E2e::new();
        let f = Fixture::on(e.store(), e.dir.path(), None);
        Self { e, f }
    }

    /// unit `a` を credential の gate で `blocked(waiting_for_auth)` にし、secret を置いて mock 検証で再開する。
    /// 再開の直前の `last_checkpoint_run_id` と再開の後の unit を返す。
    fn hold_and_resume(&self) -> (Option<String>, WorkUnitRow) {
        let mut gated = self.e.dispatcher();
        let task = self.f.store.get(self.f.task).unwrap().unwrap();
        assert!(
            gated
                .credential_gate_hold(&task, Some(&self.f.unit()), &jev_pick())
                .unwrap()
        );
        let held = self.f.unit();
        assert_eq!(
            (held.status, held.blocked_reason),
            (
                WorkUnitStatus::Blocked,
                Some(WorkUnitBlockedReason::WaitingForAuth)
            )
        );
        self.e.put_secret(DUMMY);
        let v = Scripted::new(&[VerifyOutcome::Valid]);
        let rep = self.e.resumer(&v).process().unwrap();
        assert_eq!((rep.verified_calls, rep.resumed), (1, 1));
        (held.last_checkpoint_run_id, self.f.unit())
    }

    fn dispatcher(&self) -> Dispatcher {
        dispatcher(self.f.store.clone(), self.f.probe(), 1)
    }
}

/// (3) credential の再開: checkpoint を持つ `needs_continuation` の unit（run 1 が checkpoint を残して yield、
/// `continuations = 1`）が credential の gate で `blocked(waiting_for_auth)` になり、検証の後に requeue される。
/// unit は `needs_continuation` に戻り、continuation の run の前置きに run 1 の checkpoint が入る。
/// requeue が読む `WorkUnitRow.last_checkpoint_run_id` は store が `runs` から導いた値で、止めた時点で run 1 を指す
/// ことも同じ試験で確かめる（ADR 2026-12-09-wu-continuation-checkpoint D1・D3。前置きの assert はこの値に依る）。
#[tokio::test]
async fn wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint() {
    let c = CredentialFlow::new();
    let run1 = c.f.add_run(
        1,
        Some(PastRun {
            status: RunIndexStatus::Yielded,
            completed: Some("run 1 の成果"),
        }),
    );
    c.f.set_unit(WorkUnitStatus::NeedsContinuation, 1, 1, &run1);
    let (last_checkpoint_run_id, resumed) = c.hold_and_resume();
    assert_eq!(
        last_checkpoint_run_id,
        Some(run1),
        "the store derives last_checkpoint_run_id from run 1's checkpoint"
    );
    let mut d = c.dispatcher();
    let continuation = c.f.dispatch_continuation(&mut d).await;
    assert_eq!(
        (resumed.status, continuation),
        (WorkUnitStatus::NeedsContinuation, completed("run 1 の成果")),
        "the credential resume returns to needs_continuation and the run carries run 1's checkpoint"
    );
}

/// checkpoint を残した run の無い unit の回収は `ready` に戻り、次の run に前置きは無い。
#[tokio::test]
async fn wu_cp_keep_reclaim_without_checkpoint_is_ready_without_prefix() {
    let f = Fixture::new();
    let run1 = f.running_then_interrupted(1, 0);
    f.finish(
        &run1,
        1,
        PastRun {
            status: RunIndexStatus::Cancelled,
            completed: None,
        },
    );
    let mut d = new_active(&f.store, f.probe());
    let after = f.reclaim(&mut d);
    assert_eq!(
        (after.status, after.runs, after.continuations),
        (WorkUnitStatus::Ready, 1, 0),
        "{after:?}"
    );
    assert_eq!(f.dispatch_continuation(&mut d).await, None);
}

/// 最後の run が checkpoint を持つ通常の continuation（yield → `needs_continuation`）の前置きにその checkpoint が入る。
#[tokio::test]
async fn wu_cp_keep_yield_continuation_carries_the_last_checkpoint() {
    let f = Fixture::new();
    let run1 = f.add_run(
        1,
        Some(PastRun {
            status: RunIndexStatus::Yielded,
            completed: Some("run 1 の成果"),
        }),
    );
    f.set_unit(WorkUnitStatus::NeedsContinuation, 1, 1, &run1);
    let mut d = new_active(&f.store, f.probe());
    assert_eq!(
        f.dispatch_continuation(&mut d).await,
        completed("run 1 の成果")
    );
    let seen = f.seen.lock().unwrap();
    assert_eq!(
        seen[0].continuation.as_ref().map(|c| c.run_seq),
        Some(2),
        "{:?}",
        seen[0].continuation
    );
}

/// checkpoint の無い unit の credential の再開は `ready` に戻り、次の run に前置きは無い。
#[tokio::test]
async fn wu_cp_keep_credential_resume_without_checkpoint_is_ready() {
    let c = CredentialFlow::new();
    let (last_checkpoint_run_id, resumed) = c.hold_and_resume();
    assert_eq!(last_checkpoint_run_id, None);
    assert_eq!(
        (resumed.status, resumed.blocked_reason),
        (WorkUnitStatus::Ready, None)
    );
    let mut d = c.dispatcher();
    assert_eq!(c.f.dispatch_continuation(&mut d).await, None);
}

/// replan の前の run が checkpoint を残した unit を持ち越す（run 0 が checkpoint を残して yield → replan）。`started_at` は
/// replan の後の run より前にする。
fn checkpoint_before_replan(f: &Fixture) {
    let before = f.add_run_at(
        1,
        "2026-12-08T00:00:00Z",
        Some(PastRun {
            status: RunIndexStatus::Yielded,
            completed: Some("replan の前の成果"),
        }),
    );
    f.set_unit(WorkUnitStatus::NeedsContinuation, 1, 1, &before);
    f.replan();
}

/// ADR-0072 D17: replan の前の run だけが checkpoint を持つ unit の、replan の後の run（checkpoint 無し）が回収される。
/// replan の前の checkpoint は新しい版の窓の外なので、unit は `ready` に戻り、次の run に前置きは無い（直す前の
/// `recover_work_unit` は unit のどの run の checkpoint も数え、`needs_continuation` を選んだ）。
#[tokio::test]
async fn wu_cp_keep_replan_reclaim_ignores_the_checkpoint_before_the_replan() {
    let f = Fixture::new();
    checkpoint_before_replan(&f);
    let run1 = f.running_then_interrupted(1, 0);
    f.finish(
        &run1,
        1,
        PastRun {
            status: RunIndexStatus::Cancelled,
            completed: None,
        },
    );
    let mut d = new_active(&f.store, f.probe());
    let after = f.reclaim(&mut d);
    assert_eq!(
        (
            after.status,
            after.runs,
            after.continuations,
            after.last_checkpoint_run_id.clone()
        ),
        (WorkUnitStatus::Ready, 1, 0, None),
        "{after:?}"
    );
    assert_eq!(f.dispatch_continuation(&mut d).await, None);
}

/// ADR-0072 D17: replan の前の run だけが checkpoint を持つ unit を credential の gate で止めて再開する。導出値は
/// `None`（新しい版の窓は空）なので、unit は `ready` に戻り、次の run に前置きは無い。
#[tokio::test]
async fn wu_cp_keep_replan_credential_resume_ignores_the_checkpoint_before_the_replan() {
    let c = CredentialFlow::new();
    checkpoint_before_replan(&c.f);
    let (last_checkpoint_run_id, resumed) = c.hold_and_resume();
    assert_eq!(last_checkpoint_run_id, None);
    assert_eq!(
        (resumed.status, resumed.blocked_reason),
        (WorkUnitStatus::Ready, None)
    );
    let mut d = c.dispatcher();
    assert_eq!(c.f.dispatch_continuation(&mut d).await, None);
}
