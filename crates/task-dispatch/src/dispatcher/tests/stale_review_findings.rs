//! ADR 2026-12-15-stale-review-findings-carried: review の途中で対象（target）が進み、daemon が判定を適用せずに捨てた
//! とき（ADR-0118 D4 付記の stale）、その判定の指摘（不合格の criterion と reason）を次の reviewer と worker に引き継ぐ。
//!
//! 規約（`cex_review_authority.rs` と同じ）: 試験は Dispatcher の private field に触らず、store の行と event と adapter が
//! 受け取った `RunRequest` だけを見る。待ちは [`run_until_state`]（出来事待ち・壁時計の保険）で、reviewer run の終わりは
//! fake adapter の gate（semaphore）で試験が決める。target の前進は試験が一時 Git repo の `main` に commit して作る。
use std::collections::VecDeque;

use super::cex_review_authority::{
    claim_all, deliverable, git_review_task, lines, reviewer_finishes, transitions,
};
use super::target_sync::commit_file;
use super::*;
use task_core::DiscardedVerdict;

/// 1 本目の reviewer（対象が進んで判定を捨てられる方）の不合格の理由。(e) 01M9TKRZ7966 の条件 5 の指摘に倣う。
const FIRST_FINDING: &str =
    "reviewer 1: the progress names a table celeris_instances that does not exist";
/// 2 本目の reviewer の不合格の理由。
const SECOND_FINDING: &str = "reviewer 2: the operator steps are still missing";

/// worker run は作業ツリーの 1 行目を run ごとに変えて commit し、成功を申告して終わる。reviewer run は試験が gate を
/// 開けるまで止まってから `verdicts` の先頭の `(合否, 理由)`（尽きたら合格）を `review.json` に書く。どちらの run も
/// 受け取った `context.prior_review` を記録する。
struct FindingsAdapter {
    claims: Vec<Evidence>,
    verdicts: StdMutex<VecDeque<(bool, &'static str)>>,
    gate: tokio::sync::Semaphore,
    /// run ごとの `(run_id, reviewer run か, context.prior_review)`（起動の順）。
    runs: StdMutex<Vec<(String, bool, Vec<PriorReview>)>>,
}

impl FindingsAdapter {
    fn new(claims: Vec<Evidence>, verdicts: &[(bool, &'static str)]) -> Arc<Self> {
        Arc::new(FindingsAdapter {
            claims,
            verdicts: StdMutex::new(verdicts.iter().copied().collect()),
            gate: tokio::sync::Semaphore::new(0),
            runs: StdMutex::new(Vec::new()),
        })
    }

    /// reviewer run（`reviewer = true`）か worker run の、起動の順の `(run_id, prior_review)`。
    fn runs_of(&self, reviewer: bool) -> Vec<(String, Vec<PriorReview>)> {
        self.runs
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, r, _)| *r == reviewer)
            .map(|(id, _, prior)| (id.clone(), prior.clone()))
            .collect()
    }

    fn release_one(&self) {
        self.gate.add_permits(1);
    }
}

#[async_trait::async_trait]
impl WorkerAdapter for FindingsAdapter {
    fn id(&self) -> &str {
        "instant"
    }
    async fn run(
        &self,
        req: RunRequest,
        run_id: &str,
        _limits: RunLimits,
        _sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        std::fs::create_dir_all(&req.artifacts_dir).unwrap();
        let reviewer = req.task.kind == TaskKind::Review;
        let worker_runs = {
            let mut runs = self.runs.lock().unwrap();
            runs.push((
                run_id.to_string(),
                reviewer,
                req.context.prior_review.clone(),
            ));
            runs.iter().filter(|(_, r, _)| !*r).count()
        };
        if reviewer {
            if let Ok(permit) = self.gate.acquire().await {
                permit.forget();
            }
            let (pass, reason) = self
                .verdicts
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or((true, "reviewer: looks complete"));
            let verdicts: Vec<serde_json::Value> = (0..8)
                .map(|criterion| serde_json::json!({"criterion": criterion, "pass": pass, "reason": reason}))
                .collect();
            std::fs::write(
                req.artifacts_dir.join("review.json"),
                serde_json::json!({ "verdicts": verdicts, "health": { "findings": [] } })
                    .to_string(),
            )
            .unwrap();
            return Ok(done_outcome());
        }
        let cwd = req.cwd().to_path_buf();
        std::fs::write(
            cwd.join("shared.txt"),
            lines(&format!("task{worker_runs}"), "line30"),
        )
        .unwrap();
        git_out(&cwd, &["add", "shared.txt"]);
        git_out(&cwd, &["commit", "-q", "-m", "task change"]);
        std::fs::write(
            req.artifacts_dir.join("result.json"),
            serde_json::json!({"summary": "all criteria verified", "evidence": self.claims})
                .to_string(),
        )
        .unwrap();
        Ok(RunOutcome {
            terminal: Terminal::Done {
                summary: "all criteria verified".into(),
                evidence: self.claims.clone(),
                usage: None,
            },
            exit_code: Some(0),
        })
    }
}

fn attempts_of(store: &Arc<SqliteStore>, id: TaskId) -> u32 {
    store.get(id).unwrap().unwrap().attempts
}

fn status_of(store: &Arc<SqliteStore>, id: TaskId) -> Status {
    store.get(id).unwrap().unwrap().status
}

/// `prior` に、条件 1（task の reviewer 条件）の不合格で理由に `needle` を含む行があるか。
fn carries(prior: &[PriorReview], needle: &str) -> bool {
    prior
        .iter()
        .any(|p| p.criterion == 1 && !p.pass && p.reason.contains(needle))
}

/// 再現（(e) 01M9TKRZ7966 の場面）: reviewer 1 が不合格の判定を書いている間に target が進むと、daemon は判定を
/// 適用せず（stale。attempts を使わず reviewing のまま）reviewer 2 を起こす。reviewer 2 の入力に reviewer 1 の指摘
/// （条件 1 の不合格と理由）があり、reviewer 2 も不合格なら、手直しの worker run の `prior_review` に reviewer 2 と
/// reviewer 1 の両方の指摘がある。
/// 既存の試験で検出できない理由: stale の試験（`cex_review_authority.rs`・`target_sync.rs`）は捨てた判定が合格か、
/// 判定の中身を見ず、次の reviewer・worker の `RunRequest.context.prior_review` を誰も見ない。
#[tokio::test]
async fn stale_failing_review_findings_reach_the_next_reviewer_and_the_worker() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    commit_file(repo.path(), "shared.txt", &lines("line1", "line30"));
    let ws = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut task = git_review_task(
        repo.path(),
        &store,
        "git merge-base --is-ancestor main HEAD".into(),
    );
    task.budget.max_retries = 1;
    deliverable(&store, &mut task);
    let id = task.id;
    store.insert(&task).unwrap();
    let adapter = FindingsAdapter::new(
        claim_all(&task),
        &[(false, FIRST_FINDING), (false, SECOND_FINDING)],
    );
    let mut d = worktree_dispatcher(store.clone(), adapter.clone(), ws.path(), None);
    let (s, a) = (store.clone(), adapter.clone());
    assert!(
        run_until_state(&mut d, || a.runs_of(true).len() == 1
            || status_of(&s, id).is_terminal())
        .await
    );
    let (run_1, prior_1) = adapter.runs_of(true)[0].clone();
    assert!(prior_1.is_empty(), "{prior_1:?}");
    let attempts = attempts_of(&store, id);

    // reviewer 1 が判定を書いている間に target が進む（30 行目だけ。task の 1 行目とは衝突しない）。
    commit_file(repo.path(), "shared.txt", &lines("line1", "changed"));
    adapter.release_one();
    let (s, a) = (store.clone(), adapter.clone());
    assert!(
        run_until_state(&mut d, || a.runs_of(true).len() == 2
            || status_of(&s, id).is_terminal())
        .await,
        "{:?}",
        events_of(&store, id)
    );
    // stale の扱いは変わらない: 判定を適用せず reviewer run を Cancelled で閉じ、attempts を使わず reviewing のまま。
    assert_eq!(
        reviewer_finishes(&store, id, &run_1),
        vec![Some(RunEnd::Cancelled)]
    );
    assert_eq!(status_of(&store, id), Status::Reviewing);
    assert_eq!(attempts_of(&store, id), attempts);
    assert!(
        !transitions(&store, id)
            .iter()
            .any(|(_, reason)| reason == "review_fail"),
        "{:?}",
        transitions(&store, id)
    );
    // 捨てた判定の指摘は `ReviewTargetAdvanced.discarded` に残る（運用者が events で確かめる所）。
    let discarded: Vec<(String, Vec<DiscardedVerdict>)> = events_of(&store, id)
        .into_iter()
        .filter_map(|e| match e {
            Event::ReviewTargetAdvanced {
                review_run,
                discarded,
                ..
            } => Some((review_run, discarded)),
            _ => None,
        })
        .collect();
    assert_eq!(discarded.len(), 1, "{discarded:?}");
    assert_eq!(discarded[0].0, run_1);
    assert!(
        discarded[0]
            .1
            .iter()
            .any(|v| v.criterion_idx == 1 && !v.pass && v.reason.contains(FIRST_FINDING)),
        "{discarded:?}"
    );
    // reviewer 2 は reviewer 1 の指摘を受け取る。
    let (_, prior_2) = adapter.runs_of(true)[1].clone();
    assert!(carries(&prior_2, FIRST_FINDING), "{prior_2:?}");

    // reviewer 2 も不合格 → review_fail → 手直しの worker run は両方の指摘を受け取る。
    adapter.release_one();
    let (s, a) = (store.clone(), adapter.clone());
    assert!(
        run_until_state(&mut d, || a.runs_of(false).len() == 2
            || status_of(&s, id).is_terminal())
        .await,
        "{:?}",
        transitions(&store, id)
    );
    let (_, worker_prior) = adapter.runs_of(false)[1].clone();
    assert!(carries(&worker_prior, SECOND_FINDING), "{worker_prior:?}");
    assert!(carries(&worker_prior, FIRST_FINDING), "{worker_prior:?}");
}

/// 変えないもの（ADR-0118 D4・ADR 2026-12-15-stale-review-findings-carried D1）: reviewer 1 の合格の判定の途中で target が
/// 進んでも、その合格は承認にならず（reviewing のまま reviewer 2 を起こし、attempts を使わない）、合格は指摘として
/// 引き継がない（`discarded` は空、reviewer 2 の `prior_review` も空）。reviewer 2 の合格で review を通る。
/// 既存の試験で検出できない理由: `cex_review_late_pass_on_the_old_candidate_does_not_pass_the_rebased_candidate` は
/// 古い合格が承認にならないことを見るが、捨てた合格が次の reviewer の入力に入らないことは見ない。
#[tokio::test]
async fn stale_passing_review_is_neither_approved_nor_carried() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    commit_file(repo.path(), "shared.txt", &lines("line1", "line30"));
    let ws = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut task = git_review_task(
        repo.path(),
        &store,
        "git merge-base --is-ancestor main HEAD".into(),
    );
    deliverable(&store, &mut task);
    let id = task.id;
    store.insert(&task).unwrap();
    let adapter = FindingsAdapter::new(
        claim_all(&task),
        &[
            (true, "reviewer 1: looks complete"),
            (true, "reviewer 2: looks complete"),
        ],
    );
    let mut d = worktree_dispatcher(store.clone(), adapter.clone(), ws.path(), None);
    let (s, a) = (store.clone(), adapter.clone());
    assert!(
        run_until_state(&mut d, || a.runs_of(true).len() == 1
            || status_of(&s, id).is_terminal())
        .await
    );
    let attempts = attempts_of(&store, id);
    commit_file(repo.path(), "shared.txt", &lines("line1", "changed"));
    adapter.release_one();
    let (s, a) = (store.clone(), adapter.clone());
    assert!(
        run_until_state(&mut d, || a.runs_of(true).len() == 2
            || status_of(&s, id).is_terminal())
        .await,
        "{:?}",
        events_of(&store, id)
    );
    assert_eq!(status_of(&store, id), Status::Reviewing);
    assert_eq!(attempts_of(&store, id), attempts);
    assert!(
        !transitions(&store, id)
            .iter()
            .any(|(to, reason)| *to == Status::Done || reason == "review_pass"),
        "{:?}",
        transitions(&store, id)
    );
    let advanced: Vec<Vec<DiscardedVerdict>> = events_of(&store, id)
        .into_iter()
        .filter_map(|e| match e {
            Event::ReviewTargetAdvanced { discarded, .. } => Some(discarded),
            _ => None,
        })
        .collect();
    assert_eq!(advanced, vec![Vec::new()]);
    let (_, prior_2) = adapter.runs_of(true)[1].clone();
    assert!(prior_2.is_empty(), "{prior_2:?}");
    adapter.release_one();
    let s = store.clone();
    assert!(
        run_until_state(&mut d, || transitions(&s, id)
            .iter()
            .any(|(_, r)| r == "review_pass"))
        .await
    );
}
