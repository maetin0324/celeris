//! #18・#9a: git が止まっている間は tick が戻り、run を始めない。既存の文脈・write-set 試験は git を止めない。
//!
//! #16 policy（run の起動）: `default_branch` が未設定の repo の既定 branch の git は、#18 の worker（文書一覧）と run の
//! 非同期部分（review 方針の base）だけが起こす。既存の `health_review_policy.rs` は方針が届くことを見るが git を止めないので、
//! lease の後の tick が git を待っても通る。`run_prepare_repo_docs_*` が止めるのは ls-tree だけで、既定 branch の git を止めない。
use super::health_enforce::commit_base_checker;
use super::health_review_policy::{expected, policy_json};
use super::tick_git_stall_cleanup::{GitGate, tick_waited_for_git};
use super::*;
use task_core::required_checks::health::CHECKER_SCRIPT;

/// worker に届いた文脈（run ごとに文書索引の path と review 方針）。
type Seen = Vec<(Vec<String>, Option<task_core::design_review::ReviewPolicy>)>;

struct Capture(Arc<StdMutex<Seen>>);

#[async_trait]
impl WorkerAdapter for Capture {
    fn id(&self) -> &str {
        "instant"
    }
    async fn run(
        &self,
        req: RunRequest,
        _: &str,
        _: RunLimits,
        _: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        let docs = req
            .context
            .knowledge
            .as_ref()
            .map(|k| k.index.iter().map(|i| i.path.clone()).collect())
            .unwrap_or_default();
        let policy = req.context.review_policy().cloned();
        self.0.lock().unwrap().push((docs, policy));
        Ok(RunOutcome {
            terminal: Terminal::Done {
                summary: "ok".into(),
                evidence: vec![],
                usage: None,
            },
            exit_code: Some(0),
        })
    }
}

/// repo の文書の mount を持つ task 1 件。repo の行の `default_branch` は未設定。
fn run_with_docs(
    repo: &Path,
    root: &Path,
) -> (Dispatcher, Arc<SqliteStore>, Task, Arc<StdMutex<Seen>>) {
    std::fs::create_dir_all(repo.join("docs")).unwrap();
    std::fs::write(repo.join("docs/README.md"), "# A\n").unwrap();
    git_out(repo, &["add", "."]);
    git_out(repo, &["commit", "-qm", "docs"]);
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (project, repos) = project_with_repos(&store, &[("code", repo, RepoKind::Git)]);
    assert_eq!(repos[0].default_branch, None);
    let mut task = parallel_task(repo, "true");
    task.project_id = Some(project);
    task.repos = repos.iter().map(RepoRef::of).collect();
    store.insert(&task).unwrap();
    let seen = Arc::new(StdMutex::new(Vec::new()));
    let mut d = parallel_dispatcher(
        store.clone(),
        Arc::new(Capture(seen.clone())),
        root,
        1,
        1,
        1,
    );
    d.config.knowledge.default_mounts = vec![task_core::KnowledgeMount::repo("code", None)];
    d.test_hooks.git_off_tick = true;
    (d, store, task, seen)
}

async fn stopped_run_input(docs: bool) {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let root = tempfile::tempdir().unwrap();
    let (mut d, store, task, seen) = run_with_docs(repo.path(), root.path());
    let wt = d.local_worktree_for(&task).unwrap();
    let pattern = if docs {
        "ls-tree".to_string()
    } else {
        format!(
            "rev-parse --verify --quiet refs/heads/{}^{{commit}}",
            wt.branch
        )
    };
    let gate = GitGate::install(&pattern);
    gate.arm();
    for _ in 0..6000 {
        assert!(!tick_waited_for_git(&mut d, &gate));
        if gate.blocked() > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(gate.blocked(), 1);
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Ready);
    assert!(store.runs_for_task(task.id).unwrap().is_empty());
    assert!(seen.lock().unwrap().is_empty());
    assert!(!tick_waited_for_git(&mut d, &gate));
    // 止まった git が返った後も、worker は次の git（開始 HEAD の fallback の rev-parse）を起こす。偽の git の dir を消すと、sh が
    // shim を開けずに exit 2 になり開始 HEAD が `None` になるので、gate は run が終わるまで残す。
    gate.disarm();
    gate.release(1);
    let report = run_until_idle(&mut d, 600).await;
    assert!(report.idle, "{report:?}");
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    let docs = seen.lock().unwrap()[0].0.clone();
    assert!(docs.contains(&"docs/README.md".to_string()), "{docs:?}");
    let runs = store.runs_for_task(task.id).unwrap();
    assert_eq!(runs.len(), 1);
    let records = store.run_write_sets(&runs[0].run_id).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].base_sha.as_deref(),
        Some(git_out(repo.path(), &["rev-parse", "main"]).as_str())
    );
}

#[tokio::test]
async fn run_prepare_repo_docs_wait_off_tick() {
    stopped_run_input(true).await;
}

#[tokio::test]
async fn run_prepare_start_head_wait_off_tick() {
    stopped_run_input(false).await;
}

/// gate の型の git の `n` 回目の止まりまで tick を回す（出来事待ち）。どの tick も git を待たない。
async fn tick_until_blocked(d: &mut Dispatcher, gate: &GitGate, n: usize, what: &str) {
    let deadline = Instant::now() + STATE_WAIT_GUARD;
    while gate.blocked() < n {
        assert!(!tick_waited_for_git(d, gate), "the tick waited for {what}");
        assert!(Instant::now() < deadline, "{what} never ran");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(gate.blocked(), n, "{what}");
}

/// #16 policy（run の起動）: `default_branch` が未設定で木の子でない repo の run の起動は、既定 branch の git
/// （`symbolic-ref`）を 2 か所で読む。文書一覧の worker が止まっている間は run を始めず、review 方針を読む run の非同期部分が
/// 止まっている間は adapter を起こさない。どちらの間も tick は返り、git が返った後は今までと同じ文書索引と方針が worker に届く。
#[tokio::test]
async fn run_prepare_default_branch_waits_off_tick_at_both_reads() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    // base の検査器: report の mode は合格、方針の mode は `[review]` のある方針を出す（docs と一緒に commit する）。
    commit_base_checker(repo.path(), 0);
    let script = repo.path().join(CHECKER_SCRIPT);
    let (report, policy) = (
        std::fs::read_to_string(&script).unwrap(),
        policy_json("base", "base-class"),
    );
    let body = format!(
        "import sys\nif '--print-review-policy' in sys.argv:\n    sys.stdout.write({policy:?})\n    sys.exit(0)\n{report}"
    );
    std::fs::write(&script, body).unwrap();
    let root = tempfile::tempdir().unwrap();
    let (mut d, store, task, seen) = run_with_docs(repo.path(), root.path());
    wait_for_repo_facts(&d.repo_facts, || d.try_task_workspaces_for(&task));
    let gate = GitGate::install("symbolic-ref --quiet --short refs/remotes/origin/HEAD");
    gate.arm();

    let what = "the default branch read of the document list";
    tick_until_blocked(&mut d, &gate, 1, what).await;
    assert!(!tick_waited_for_git(&mut d, &gate), "{what}");
    assert_eq!(gate.blocked(), 1, "{what} is still blocked");
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Ready);
    assert!(store.runs_for_task(task.id).unwrap().is_empty());
    assert!(seen.lock().unwrap().is_empty());

    gate.release(1);
    let what = "the default branch read of the review policy";
    tick_until_blocked(&mut d, &gate, 2, what).await;
    assert!(!tick_waited_for_git(&mut d, &gate), "{what}");
    assert_eq!(gate.blocked(), 2, "{what} is still blocked");
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Running);
    assert_eq!(store.runs_for_task(task.id).unwrap().len(), 1);
    assert!(seen.lock().unwrap().is_empty(), "the adapter did not start");

    gate.disarm();
    gate.release(1);
    let report = run_until_idle(&mut d, 600).await;
    assert!(report.idle, "{report:?}");
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    assert_eq!(store.runs_for_task(task.id).unwrap().len(), 1);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let (docs, policy) = &seen[0];
    assert!(docs.contains(&"docs/README.md".to_string()), "{docs:?}");
    assert_eq!(policy.as_ref(), Some(&expected("base-class")));
}
