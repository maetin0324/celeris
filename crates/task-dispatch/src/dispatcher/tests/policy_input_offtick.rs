//! ADR 2026-12-13-tick-git-nfs-stall §28 付記 design-policy（表の #16 policy の tick の 2 行）: planner の完了（採用前の判定）が
//! 使う review 方針は完了の送り直しの worker が、設計 review の起動が reviewer に渡す方針と owner 地図の行は side review の run
//! の非同期部分が読み、tick は git を待たない。
//!
//! 守る不変条件: (1) 方針の git が返らない間も tick は返り、planner の完了を確定しない（`WorkerFinished`・計画の採用・
//! `DesignReviewRequested`・planner の再試行を書かず、run は手元に残る）。git が返った後の tick は今までと同じ判定（risk・理由・
//! `policy_sha256`）をする。(2) 設計 review の起動の owner 地図の git が返らない間も tick は返り、reviewer の adapter に文脈を
//! 渡さない（`DesignReviewed` も書かない）。返った後の reviewer は今までと同じ方針と owner 地図の行を受け取る。(3) 待つ間に base
//! の target（`main`）が進んだら、待つ前の方針を使わない: planner の判定は進んだ target の方針で決まり、設計 review の起動は
//! 方針の sha（`DesignReviewRequested.policy_sha256`）が合わなければ方針を渡さない。
//! 既存の試験で検出できない理由: 設計 review の試験（`health_review_design_gate.rs`・`health_review_design_verdict.rs`）は速い local
//! の git を使い、git を止めない。task の repo の参照を持たない作業場所なので、target は worktree の base の commit に固定され、
//! `main` が進む場合を通らない。
use super::health_review_design_gate::{
    DIGEST, OWNER_ROW, STORE_PATH, checker_repo, stub, v3_plan_with,
};
use super::target_sync::commit_file;
use super::tick_git_stall_cleanup::{GitGate, tick_waited_for_git};
use super::*;
use task_core::required_checks::health::CHECKER_SCRIPT;

/// 方針の読み（`policy::with_base_checker` の target の解決）。task の repo の target は `refs/heads/main`。
const POLICY_READ: &str = "rev-parse --verify --quiet refs/heads/main^{commit}";
/// 設計 review の起動だけが読む owner 地図（`input::requested_policy` の `show_at`）。
const OWNER_MAP_READ: &str = "show refs/heads/main:OWNERS.md";
/// `main` を進めた後の方針の sha（[`DIGEST`] と違う）。
const DIGEST2: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

/// planner の run が終わった後に gate を構える adapter（planner の run の起動の非同期部分の方針の読みは止めない）。
struct ArmAfterPlan {
    inner: PlannerScriptAdapter,
    gate: Arc<GitGate>,
    arm_after_plan: bool,
}

#[async_trait]
impl WorkerAdapter for ArmAfterPlan {
    fn id(&self) -> &str {
        "instant"
    }
    async fn run(
        &self,
        req: RunRequest,
        run_id: &str,
        limits: RunLimits,
        sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        let planner = req.context.execution_planner.is_some();
        let out = self.inner.run(req, run_id, limits, sink).await;
        if planner && self.arm_after_plan {
            self.gate.arm();
        }
        out
    }
}

struct Fixture {
    repo: tempfile::TempDir,
    _root: tempfile::TempDir,
    store: Arc<SqliteStore>,
    id: TaskId,
    adapter: Arc<ArmAfterPlan>,
    gate: Arc<GitGate>,
    d: Dispatcher,
}

/// 検査器の stub（方針 `base`、高 risk の class `store`）を commit した repo を task の repo（`code`）に持つ compound task。
/// planner は高 risk の path（brief あり）を書く /3 の計画を出す。`pattern` の git を止める gate を置き、`arm_after_plan` なら
/// planner の run の後に、そうでなければすぐ構える。tick の外の git は worker で待つ（`git_off_tick`）。
fn fixture(pattern: &str, arm_after_plan: bool) -> Fixture {
    let gate = Arc::new(GitGate::install(pattern));
    let repo = checker_repo(&stub("base"));
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (project, repos) = project_with_repos_integrating(
        &store,
        &[("code", repo.path(), task_core::RepoKind::Git)],
        false,
    );
    let mut task = compound_task(repo.path());
    task.workspace = WorkspaceSpec::Local {
        path: repo.path().to_path_buf(),
        mode: None,
    };
    task.project_id = Some(project);
    task.repos = repos.iter().map(RepoRef::of).collect();
    let id = task.id;
    store.insert(&task).unwrap();
    let plans = vec![Some(v3_plan_with(STORE_PATH, true))];
    let adapter = Arc::new(ArmAfterPlan {
        inner: PlannerScriptAdapter::new(plans, HashMap::new()),
        gate: gate.clone(),
        arm_after_plan,
    });
    if !arm_after_plan {
        gate.arm();
    }
    let mut d = worktree_dispatcher(store.clone(), adapter.clone(), root.path(), None);
    d.config.execution.gate = task_core::GateMode::On;
    d.config.execution.limits = super::tree::tree_limits();
    d.test_hooks.git_off_tick = true;
    Fixture {
        repo,
        _root: root,
        store,
        id,
        adapter,
        gate,
        d,
    }
}

impl Fixture {
    fn events(&self) -> Vec<Event> {
        events_of(&self.store, self.id)
    }

    fn requested(&self) -> Vec<Event> {
        (self.events().into_iter())
            .filter(|e| matches!(e, Event::DesignReviewRequested { .. }))
            .collect()
    }

    fn planner_runs(&self) -> usize {
        let seen = self.adapter.inner.seen.lock().unwrap();
        seen.iter()
            .filter(|c| c.execution_planner.is_some())
            .count()
    }

    fn design_reviews(&self) -> Vec<task_worker::protocol::DesignReviewRequest> {
        let seen = self.adapter.inner.seen.lock().unwrap();
        (seen.iter())
            .filter_map(|c| c.review.as_ref()?.design.as_deref().cloned())
            .collect()
    }

    /// tick が git を待たないことを毎回確かめながら、止まった git が `n` 本になるまで tick を回す（出来事待ち）。
    async fn tick_until_blocked(&mut self, n: usize) {
        let deadline = Instant::now() + STATE_WAIT_GUARD;
        while self.gate.blocked() < n {
            assert!(
                !tick_waited_for_git(&mut self.d, &self.gate),
                "the tick waited for the review policy git"
            );
            assert!(
                Instant::now() < deadline,
                "the gated git never ran: {:?}",
                self.events()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(self.gate.blocked(), n);
    }

    /// planner の完了を確定していない: planner の `WorkerFinished`・計画の採用・`DesignReviewRequested`・brief の不備の再試行が
    /// 無く、planner は 1 回だけ起き、run は手元にある。
    fn assert_planner_not_settled(&self) {
        let events = self.events();
        assert!(
            !events.iter().any(|e| matches!(
                e,
                Event::WorkerFinished {
                    role: Some(RunRole::Planner),
                    ..
                } | Event::ExecutionPlanned { .. }
                    | Event::DesignReviewRequested { .. }
            )),
            "{events:?}"
        );
        assert_eq!(self.planner_runs(), 1);
        assert!(self.d.in_flight() > 0, "the planner run stays in hand");
    }

    /// 今までと同じ判定（`health_review_design_gate_high_risk_plan_requests_a_design_review_before_adoption` と同じ risk・理由・sha）。
    fn assert_requested_as_before(&self) {
        let requested = self.requested();
        assert_eq!(requested.len(), 1, "{:?}", self.events());
        let Event::DesignReviewRequested {
            risk,
            policy_sha256,
            ..
        } = &requested[0]
        else {
            unreachable!()
        };
        assert_eq!(risk.level, task_core::design_review::RiskLevel::High);
        assert_eq!(
            risk.reasons,
            vec![
                format!("path_class:store:{STORE_PATH}"),
                "declared:new_state".into()
            ]
        );
        assert_eq!(policy_sha256.as_deref(), Some(DIGEST));
        assert!(
            !self.events().iter().any(|e| matches!(
                e,
                Event::WorkerProgress { msg, .. } if msg.contains("design_brief is required")
            )),
            "{:?}",
            self.events()
        );
    }

    /// 設計 review の reviewer に文脈を渡していない（adapter が受けた設計 review が無く、`DesignReviewed` も無い）。
    fn assert_design_review_not_started(&self) {
        assert!(self.design_reviews().is_empty());
        assert!(
            !self
                .events()
                .iter()
                .any(|e| matches!(e, Event::DesignReviewed { .. })),
            "{:?}",
            self.events()
        );
    }

    async fn run_until_design_review(&mut self) -> task_worker::protocol::DesignReviewRequest {
        let seen = self.adapter.inner.seen.clone();
        let reviewed = || {
            (seen.lock().unwrap().iter())
                .any(|c| c.review.as_ref().is_some_and(|r| r.design.is_some()))
        };
        assert!(
            run_until_state(&mut self.d, reviewed).await,
            "{:?}",
            self.events()
        );
        let reviews = self.design_reviews();
        assert_eq!(reviews.len(), 1);
        reviews[0].clone()
    }

    /// base の `main` を、`stub_text` の検査器の版へ進める。
    fn advance_main(&self, stub_text: &str) {
        commit_file(self.repo.path(), CHECKER_SCRIPT, stub_text);
    }
}

/// [`DIGEST2`] を出す方針の stub（class と owner 地図は `base` と同じ）。
fn stub_digest2() -> String {
    stub("base").replace(DIGEST, DIGEST2)
}

/// 不変条件 (1): planner の完了の方針の読み（base の target の解決）が止まっている間も tick は返り、完了を確定しない。開けた後の
/// tick は今までと同じ `DesignReviewRequested`（risk high・理由・`policy_sha256`）を書く。直す前の code では完了の tick が
/// `design_brief_gate` で方針を読むので、最初の `tick_waited_for_git` の assert で落ちる。
#[tokio::test]
async fn policy_input_offtick_planner_finish_waits_for_the_policy_read() {
    let mut f = fixture(POLICY_READ, true);
    f.tick_until_blocked(1).await;
    f.assert_planner_not_settled();
    assert!(!tick_waited_for_git(&mut f.d, &f.gate));
    f.assert_planner_not_settled();

    f.gate.release(1);
    let (store, id) = (f.store.clone(), f.id);
    let requested =
        || (events_of(&store, id).iter()).any(|e| matches!(e, Event::DesignReviewRequested { .. }));
    assert!(
        run_until_state(&mut f.d, requested).await,
        "{:?}",
        f.events()
    );
    f.assert_requested_as_before();
    assert_eq!(f.planner_runs(), 1, "the planner attempt is used once");
    assert!(
        (f.events().iter()).any(|e| matches!(
            e,
            Event::WorkerFinished {
                role: Some(RunRole::Planner),
                ..
            }
        )),
        "{:?}",
        f.events()
    );
}

/// 不変条件 (2): 設計 review の起動の owner 地図の読みが止まっている間も tick は返り、reviewer に文脈を渡さない。開けた後の
/// reviewer は今までと同じ方針（[`DIGEST`]）と owner 地図の行を受け取る。直す前の code では起動の tick（`design_review_hold`）が
/// owner 地図を読むので、`tick_until_blocked` の中の `tick_waited_for_git` の assert で落ちる。
#[tokio::test]
async fn policy_input_offtick_design_review_reads_policy_in_the_run() {
    let mut f = fixture(OWNER_MAP_READ, false);
    f.tick_until_blocked(1).await;
    f.assert_requested_as_before();
    f.assert_design_review_not_started();
    assert!(!tick_waited_for_git(&mut f.d, &f.gate));
    f.assert_design_review_not_started();

    f.gate.release(1);
    let review = f.run_until_design_review().await;
    assert_eq!(review.risk.level, task_core::design_review::RiskLevel::High);
    assert_eq!(
        review
            .review_policy
            .as_ref()
            .map(|p| p.definition_sha256.as_str()),
        Some(DIGEST)
    );
    assert!(review.plan_summary.contains(STORE_PATH));
    assert_eq!(
        review.owner_rows,
        vec![task_worker::protocol::OwnerRow {
            path: STORE_PATH.to_string(),
            row: OWNER_ROW.to_string(),
        }]
    );
}

/// 不変条件 (3) planner: 方針の読みが止まっている間に `main` が `[review]` 節の無い版（`source = absent`）へ進むと、planner の
/// 判定は進んだ版の方針で決まる（risk none で設計 review を求めず採用へ進む）。待つ前の版の方針（高 risk）は使わない。
#[tokio::test]
async fn policy_input_offtick_planner_target_advance_uses_the_new_policy() {
    let mut f = fixture(POLICY_READ, true);
    f.tick_until_blocked(1).await;
    f.assert_planner_not_settled();
    f.advance_main(&stub("absent"));

    f.gate.release(1);
    let (store, id) = (f.store.clone(), f.id);
    let settled = || {
        (events_of(&store, id).iter()).any(|e| {
            matches!(
                e,
                Event::WorkerFinished {
                    role: Some(RunRole::Planner),
                    ..
                }
            )
        })
    };
    assert!(run_until_state(&mut f.d, settled).await, "{:?}", f.events());
    assert!(f.requested().is_empty(), "{:?}", f.events());
    assert!(
        (f.events().iter()).any(|e| matches!(
            e,
            Event::ExecutionPlanned { .. } | Event::PlanApprovalRequested { .. }
        )),
        "the plan goes on to adoption under the advanced policy: {:?}",
        f.events()
    );
}

/// 不変条件 (3) 設計 review の起動: 起動の方針の読みが止まっている間に `main` が別の方針（[`DIGEST2`]）の版へ進むと、reviewer
/// には判定に使った方針（[`DIGEST`]）を渡さず、方針は `None`・owner 地図の行は空になる（既存の `policy_sha256` の照合）。
#[tokio::test]
async fn policy_input_offtick_design_review_target_advance_drops_the_old_policy() {
    let mut f = fixture(POLICY_READ, true);
    // planner の完了の読み（1 本目）は進めずに開ける。
    f.tick_until_blocked(1).await;
    f.gate.release(1);
    // 設計 review の起動の読み（2 本目）が止まる。
    f.tick_until_blocked(2).await;
    f.assert_requested_as_before();
    f.assert_design_review_not_started();
    f.advance_main(&stub_digest2());

    f.gate.release(1);
    let review = f.run_until_design_review().await;
    assert!(review.review_policy.is_none(), "{:?}", review.review_policy);
    assert!(review.owner_rows.is_empty(), "{:?}", review.owner_rows);
    assert_eq!(review.risk.level, task_core::design_review::RiskLevel::High);
}
