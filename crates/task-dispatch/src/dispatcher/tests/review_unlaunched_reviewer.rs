//! ADR 2026-12-09-unlaunched-reviewer-run-usage: `spawn_review` が用意したが起動しなかった reviewer run（決定的な check が
//! 落ちた review）だけを、費用 0 の既知の usage で閉じる。案件の日次予算（`task_ops::project_budget::usage_on_day`）はその run を
//! 費用不明に数えない。起動した後に usage が欠けた reviewer run、lease を失った run、起動した後に止めた reviewer run は従来どおり
//! `usage: None` で閉じ、費用不明に数える（不変条件 `budget-unknown-cost-stops`）。LLM は使わない（fake の adapter）。

use super::orphan_takeover::slow_adapter;
use super::*;
use task_core::pricing::{BudgetRate, BudgetRates};

const PASS_REVIEW: &str = r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"ok"}]}"#;

/// reviewer の呼び出しを数える adapter。Review の run は起動を知らせ、`block_review` なら返らず、そうでなければ合格の
/// `review.json` を書いて usage 無しで終わる（usage を返さない reviewer）。worker の run は返らない（review の不合格の後に
/// 起こる worker run を終わらせず、予算の数えに入れない。走っている行は `project_run_usage_between` が数えない）。
struct ReviewProbe {
    review_calls: AtomicUsize,
    review_started: tokio::sync::Notify,
    block_review: bool,
}

impl ReviewProbe {
    fn new(block_review: bool) -> Arc<Self> {
        Arc::new(ReviewProbe {
            review_calls: AtomicUsize::new(0),
            review_started: tokio::sync::Notify::new(),
            block_review,
        })
    }

    fn review_calls(&self) -> usize {
        self.review_calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl WorkerAdapter for ReviewProbe {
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
        if req.task.kind != TaskKind::Review {
            return std::future::pending().await;
        }
        self.review_calls.fetch_add(1, Ordering::SeqCst);
        self.review_started.notify_one();
        if self.block_review {
            return std::future::pending().await;
        }
        std::fs::create_dir_all(&req.artifacts_dir).unwrap();
        std::fs::write(req.artifacts_dir.join("review.json"), PASS_REVIEW).unwrap();
        Ok(RunOutcome {
            terminal: Terminal::Done {
                summary: "reviewed".into(),
                evidence: vec![],
                usage: None,
            },
            exit_code: Some(0),
        })
    }
}

/// 試験の route の model `m` の単価（単価の引ける model。費用 0 の usage が `Known(0)` になる条件）。
fn rates() -> BudgetRates {
    BudgetRates::new([(
        "m".into(),
        BudgetRate {
            input_per_million: 3.0,
            output_per_million: 15.0,
            cache_read_per_million: 0.3,
            cache_write_per_million: 3.75,
        },
    )])
    .unwrap()
}

/// 起動しなかった reviewer run の usage（ADR 2026-12-09-unlaunched-reviewer-run-usage D1 と付記 2026-12-10。token・cache の
/// 4 欄が 0、`cost_usd` 0.0）。
fn zero_usage() -> Usage {
    Usage {
        input_tokens: Some(0),
        output_tokens: Some(0),
        cache_read_tokens: Some(0),
        cache_creation_tokens: Some(0),
        cost_usd: Some(0.0),
        ..Usage::default()
    }
}

/// 案件の行と、その案件の task（`status`・`checks` の受け入れ条件）を入れる。案件の id を返す。
fn project_task(
    store: &Arc<SqliteStore>,
    dir: &std::path::Path,
    checks: Vec<Check>,
    status: Status,
) -> (String, Task) {
    let project = titled_project("p");
    store.project_create(&project).unwrap();
    let mut task = new_task(dir, Check::Reviewer, 2);
    task.acceptance = checks
        .into_iter()
        .map(|check| Criterion {
            text: "c".into(),
            check,
        })
        .collect();
    task.project_id = Some(project.id);
    task.status = status;
    store.insert(&task).unwrap();
    store
        .append_event(
            task.id,
            &Event::Created {
                created_by: None,
                task: Box::new(task.clone()),
                origin: None,
            },
        )
        .unwrap();
    (project.id.to_string(), task)
}

/// `run_id` の `WorkerFinished`（outcome, usage, end）。
fn finished_of(
    store: &Arc<SqliteStore>,
    task_id: TaskId,
    run_id: &str,
) -> Vec<(String, Option<Usage>, Option<RunEnd>)> {
    events_of(store, task_id)
        .into_iter()
        .filter_map(|e| match e {
            Event::WorkerFinished {
                run_id: r,
                outcome,
                usage,
                end,
                ..
            } if r == run_id => Some((outcome, usage, end)),
            _ => None,
        })
        .collect()
}

fn runs_row(store: &Arc<SqliteStore>, run_id: &str) -> task_core::RunRow {
    store.run_index_get(run_id).unwrap().expect("runs row")
}

/// `run_id` の始まった日（UTC）の案件の使った量（本番の guard と同じ `usage_on_day`）。
fn budget_on_run_day(
    store: &Arc<SqliteStore>,
    project_id: &str,
    run_id: &str,
) -> task_ops::project_budget::BudgetUsage {
    let started_at = runs_row(store, run_id).started_at;
    task_ops::project_budget::usage_on_day(
        store.as_ref(),
        project_id,
        &started_at[..10],
        OffsetDateTime::now_utc(),
        &rates(),
    )
    .unwrap()
}

/// reviewing の task の review を 1 回始め、用意した reviewer run の id を返す。
fn start_review(d: &mut Dispatcher, task_id: TaskId) -> String {
    d.tick().unwrap();
    d.supervisor
        .reviews()
        .get(&task_id)
        .and_then(|e| e.review_run_id.clone())
        .expect("a reviewer run was provisioned")
}

/// review の非同期 task の終わりを待ち、判定を適用する tick を 1 回回す。
async fn finish_review(d: &mut Dispatcher, task_id: TaskId) {
    (&mut d
        .supervisor
        .reviews_mut_for_test()
        .get_mut(&task_id)
        .expect("review was spawned")
        .handle)
        .await
        .expect("review task panicked");
    assert_eq!(d.tick().unwrap().reviewed, 1);
}

/// 不変条件（ADR 2026-12-09-unlaunched-reviewer-run-usage D1・D2）: 決定的な check（`false`）が落ちて reviewer を起動しなかった
/// review の後、用意した reviewer run は費用 0 の既知の usage（token・cache 0・0 USD）で閉じる。`WorkerFinished`・`runs` の行・replay の
/// 再構成の usage は同じ値で、その日の `usage_on_day` は `usd_unknown_runs` 0・`usd_micros` 0（行は数えに入り、`Known(0)`）。
///
/// 既存の試験で検出できない理由: `ownerless_runs.rs` の `a_reviewer_run_not_launched_because_a_check_failed_is_closed` は行が
/// `cancelled` で閉じることと `end` だけを見て usage を見ない。案件の予算（`usage_on_day`）とこの経路を組にした試験は無く、
/// 起動しなかった reviewer run が `usd_unknown_runs` に数えられて controller が `pc/guard/budget` で止まる不具合
/// （WU standin-e2e の `test-strategy-pivot-stub.sh`）を検出できなかった。
#[tokio::test]
async fn review_unlaunched_reviewer_deterministic_failure_is_known_zero_cost() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (project_id, task) = project_task(
        &store,
        dir.path(),
        vec![
            Check::Command {
                cmd: "false".into(),
                expect_exit: 0,
            },
            Check::Reviewer,
        ],
        Status::Reviewing,
    );
    let probe = ReviewProbe::new(false);
    let mut d = dispatcher(store.clone(), probe.clone(), 1);
    let review_run = start_review(&mut d, task.id);
    finish_review(&mut d, task.id).await;

    assert_eq!(probe.review_calls(), 0, "the reviewer must not be launched");
    assert!(
        events_of(&store, task.id).iter().any(
            |e| matches!(e, Event::ReviewVerdict { pass: false, reason, .. }
                if reason == crate::review::REVIEWER_NOT_EVALUATED_REASON)
        ),
        "the reviewer criterion is not evaluated because the check failed"
    );
    let closed = finished_of(&store, task.id, &review_run);
    assert_eq!(closed.len(), 1, "{closed:?}");
    assert!(
        closed[0].0.contains("reviewer run not started"),
        "{closed:?}"
    );
    assert_eq!(closed[0].1, Some(zero_usage()));
    assert_eq!(closed[0].2, Some(RunEnd::Cancelled));
    let row = runs_row(&store, &review_run);
    assert_eq!(row.status, task_core::RunIndexStatus::Cancelled);
    assert_eq!(row.usage, Some(zero_usage()), "runs row = event");
    assert_eq!(row.model.as_deref(), Some("m"));

    // `replay --check` と同じ突き合わせ: events だけから再構築した reviewer run の行が store の行と食い違わない。
    let event_rows = store.event_rows_for(task.id, None, usize::MAX).unwrap();
    let (_, replayed) = task_ops::replay::rebuild_work_units_and_runs(task.id, &event_rows);
    let reviewer_only = |runs: &[task_core::RunRow]| -> Vec<task_core::RunRow> {
        runs.iter()
            .filter(|r| r.run_id == review_run)
            .cloned()
            .collect()
    };
    let replayed_row = reviewer_only(&replayed);
    assert_eq!(replayed_row.len(), 1, "{replayed:?}");
    assert_eq!(replayed_row[0].usage, Some(zero_usage()));
    let stored_units = store.work_units_for(task.id).unwrap();
    let (wu_mismatches, run_mismatches) = task_ops::replay::diff_execution(
        task.id,
        &stored_units,
        &stored_units,
        &replayed_row,
        &[row],
    );
    assert!(wu_mismatches.is_empty(), "{wu_mismatches:?}");
    assert!(run_mismatches.is_empty(), "{run_mismatches:?}");

    // 予算: 行は数えに入る（adapter・model がある）が、費用は既知の 0。
    let counted = store
        .project_run_usage_between(&project_id, "0000", "9999")
        .unwrap();
    assert_eq!(counted.len(), 1, "{counted:?}");
    assert_eq!(counted[0].model.as_deref(), Some("m"));
    assert_eq!(counted[0].usage, Some(zero_usage()));
    let budget = budget_on_run_day(&store, &project_id, &review_run);
    assert_eq!(budget.usd_unknown_runs, 0, "{budget:?}");
    assert_eq!(budget.usd_micros, 0, "{budget:?}");
    d.abort_all_runs();
}

/// 不変条件（ADR 2026-12-09-unlaunched-reviewer-run-usage D1・`budget-unknown-cost-stops`）: reviewer を起動して、その run が usage を
/// 返さなかった review は従来どおり usage 無しで閉じ、`usd_unknown_runs` 1（費用 0 にしない）。
///
/// 既存の試験で検出できない理由: 起動した reviewer run の usage が欠けたときの案件の予算の数えを見る試験は無い。
/// `on_review_finished` の「起動しなかった」枝の条件（`outcome.reviewer_run` が用意した run を指さない）を緩めて、起動した
/// reviewer run まで費用 0 にしても、既存の試験は落ちない。
#[tokio::test]
async fn review_unlaunched_reviewer_launched_without_usage_stays_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (project_id, task) =
        project_task(&store, dir.path(), vec![Check::Reviewer], Status::Reviewing);
    let probe = ReviewProbe::new(false);
    let mut d = dispatcher(store.clone(), probe.clone(), 1);
    let review_run = start_review(&mut d, task.id);
    finish_review(&mut d, task.id).await;

    assert_eq!(probe.review_calls(), 1, "the reviewer was launched");
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    let closed = finished_of(&store, task.id, &review_run);
    assert_eq!(closed.len(), 1, "{closed:?}");
    assert!(closed[0].0.starts_with("done"), "{closed:?}");
    assert_eq!(
        closed[0].1, None,
        "a launched run's missing usage is unknown"
    );
    let row = runs_row(&store, &review_run);
    assert_eq!(row.status, task_core::RunIndexStatus::Completed);
    assert_eq!(row.usage, None);
    let budget = budget_on_run_day(&store, &project_id, &review_run);
    assert_eq!(budget.usd_unknown_runs, 1, "{budget:?}");
    assert_eq!(budget.usd_micros, 0, "{budget:?}");
}

/// 不変条件（ADR 2026-12-09-unlaunched-reviewer-run-usage D2・`budget-unknown-cost-stops`）: lease を失った worker run は、別の
/// instance の回収（`WorkerFinished{LeaseExpired}`）の後に持ち主の `abort_stale_runs` が `close_aborted_run` で閉じ直しても
/// 費用 0 にならず、usage 無しのまま `usd_unknown_runs` 1。
///
/// 既存の試験で検出できない理由: `cex_lease_restart.rs` の lease の試験は `WorkerFinished` の数と `end` だけを見て、usage と
/// 案件の予算を見ない。閉じる本体（`leases::close_cancelled_run`）に usage の引数を足した後、lease の経路が費用不明のままかを
/// 確かめる試験は無い。
#[tokio::test]
async fn review_unlaunched_reviewer_lease_loss_stays_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (project_id, task) = project_task(
        &store,
        dir.path(),
        vec![Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        }],
        Status::Ready,
    );
    let id = task.id;
    let lease_run = |s: &Arc<SqliteStore>| {
        s.get(id)
            .unwrap()
            .and_then(|t| t.lease.map(|l| l.worker_run_id))
    };
    let mut holder = dispatcher(store.clone(), slow_adapter(), 1);
    let s = store.clone();
    assert!(run_until_state(&mut holder, || lease_run(&s).is_some()).await);
    let run_a = lease_run(&store).unwrap();

    // A の lease が切れ、手元に A を持たない別の dispatcher が回収する。持ち主は次の tick で A を止めて閉じ直す。
    assert!(store.renew_lease(id, &run_a, Duration::ZERO).unwrap());
    let mut reclaimer = dispatcher(store.clone(), slow_adapter(), 1);
    // 回収は repo facts が揃った tick で行う（workspace の回復を repo facts の probe の後に回す。cex_lease_restart.rs と同じ）。
    assert_eq!(tick_after_repo_facts(&mut reclaimer).unwrap().reclaimed, 1);
    holder.abort_stale_runs().unwrap();

    let closed = finished_of(&store, id, &run_a);
    assert_eq!(closed.len(), 1, "closed once: {closed:?}");
    assert_eq!(closed[0].1, None);
    let row = runs_row(&store, &run_a);
    assert_ne!(row.status, task_core::RunIndexStatus::Running);
    assert_eq!(row.usage, None);
    let budget = budget_on_run_day(&store, &project_id, &run_a);
    assert_eq!(budget.usd_unknown_runs, 1, "{budget:?}");
    holder.abort_all_runs();
    reclaimer.abort_all_runs();
}

/// 不変条件（ADR 2026-12-09-unlaunched-reviewer-run-usage D2）: 起動した reviewer run を、task が review 中でなくなった（人の
/// コメントの割り込み）ので `abort_stale_runs` が止めて `leases::close_review_run` で閉じたときは、reviewer の run でも usage
/// 無しで閉じ、`usd_unknown_runs` 1（費用 0 は起動しなかった run だけ。`close_review_run` は起動しなかった run と同じ関数）。
///
/// 既存の試験で検出できない理由: review の中断（drain・停止・review 中でなくなった task）の試験は行が `cancelled` で閉じることだけを
/// 見る。`close_review_run` の中で費用 0 を決める（呼び出し元の区別をなくす）形に変えても、既存の試験は落ちない。
#[tokio::test]
async fn review_unlaunched_reviewer_launched_then_interrupted_stays_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (project_id, task) =
        project_task(&store, dir.path(), vec![Check::Reviewer], Status::Reviewing);
    let probe = ReviewProbe::new(true);
    let mut d = dispatcher(store.clone(), probe.clone(), 1);
    d.config.review_timeout = Duration::from_secs(600);
    let review_run = start_review(&mut d, task.id);
    tokio::time::timeout(Duration::from_secs(30), probe.review_started.notified())
        .await
        .expect("the reviewer run started");
    assert_eq!(probe.review_calls(), 1);

    let res = task_ops::comment::post_human_comment_as(
        store.as_ref(),
        task.id,
        Some("human:web".to_string()),
        "止めて".into(),
        OffsetDateTime::now_utc(),
    )
    .unwrap();
    assert_eq!(res.effect, task_ops::comment::CommentEffect::Interrupted);
    d.abort_stale_runs().unwrap();

    let closed = finished_of(&store, task.id, &review_run);
    assert_eq!(closed.len(), 1, "{closed:?}");
    assert!(
        closed[0]
            .0
            .contains("review aborted (task no longer reviewing)"),
        "{closed:?}"
    );
    assert_eq!(closed[0].1, None, "a launched reviewer's cost is unknown");
    assert_eq!(closed[0].2, Some(RunEnd::Cancelled));
    let row = runs_row(&store, &review_run);
    assert_eq!(row.status, task_core::RunIndexStatus::Cancelled);
    assert_eq!(row.usage, None);
    let budget = budget_on_run_day(&store, &project_id, &review_run);
    assert_eq!(budget.usd_unknown_runs, 1, "{budget:?}");
    d.abort_all_runs();
}

/// 不変条件（task「…起動しなかった reviewer の run の usage を欠測に数える不具合を直す」、ADR
/// 2026-12-09-unlaunched-reviewer-run-usage D1 の付記の対象）: 決定的な check が落ちて起動しなかった reviewer run の
/// `runs.usage_json` は、LLM を呼んでいない事実どおり token・cache の 4 欄が 0、`cost_usd` 0.0 の JSON
/// （`{"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_creation_tokens":0,"cost_usd":0.0}`）。cache の欄が
/// 欠けた usage は、実 LLM の pilot の `driver.py` の `collect_usage`・`pilot_gate.py` が cache 欠測に数え、`pilot_budget` が
/// `stopped_by=usd_missing` で試行を止める（2026-12-10 の C11 の pivot の再試行）。
///
/// 既存の試験で検出できない理由: `review_unlaunched_reviewer_deterministic_failure_is_known_zero_cost` は D1 の usage
/// （token 0・`cost_usd` 0.0・他は `None`）と比べ、cache の欄が無いことを正しいとして固定している。Rust の予算
/// （`usage_on_day`）は cache の欠けを 0 として数えるので、Rust の試験は cache の欄の欠けを費用不明として検出しない。
/// `runs` の行の JSON を pilot の script と同じ形で見る試験は無い。
#[tokio::test]
async fn review_unlaunched_reviewer_cache_zero_usage() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("celeris.sqlite3");
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open(&db).unwrap());
    let (_, task) = project_task(
        &store,
        dir.path(),
        vec![
            Check::Command {
                cmd: "false".into(),
                expect_exit: 0,
            },
            Check::Reviewer,
        ],
        Status::Reviewing,
    );
    let probe = ReviewProbe::new(false);
    let mut d = dispatcher(store.clone(), probe.clone(), 1);
    let review_run = start_review(&mut d, task.id);
    finish_review(&mut d, task.id).await;
    assert_eq!(probe.review_calls(), 0, "the reviewer must not be launched");
    assert_eq!(
        runs_row(&store, &review_run).status,
        task_core::RunIndexStatus::Cancelled
    );

    let raw: Option<String> = rusqlite::Connection::open(&db)
        .unwrap()
        .query_row(
            "SELECT usage_json FROM runs WHERE run_id = ?1",
            [&review_run],
            |r| r.get(0),
        )
        .unwrap();
    let raw = raw.expect("the unlaunched reviewer run has a usage_json");
    let usage: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(
        usage,
        serde_json::json!({
            "input_tokens": 0,
            "output_tokens": 0,
            "cache_read_tokens": 0,
            "cache_creation_tokens": 0,
            "cost_usd": 0.0
        }),
        "runs.usage_json of the unlaunched reviewer run: {raw}"
    );
    d.abort_all_runs();
}
