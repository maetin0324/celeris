//! #18・#9a: git が止まっている間は tick が戻り、run を始めない。既存の文脈・write-set 試験は git を止めない。
use super::tick_git_stall_cleanup::{GitGate, tick_waited_for_git};
use super::*;

struct Capture(Arc<StdMutex<Vec<String>>>);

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
        *self.0.lock().unwrap() = req
            .context
            .knowledge
            .as_ref()
            .map(|k| k.index.iter().map(|i| i.path.clone()).collect())
            .unwrap_or_default();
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

async fn stopped_run_input(docs: bool) {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    std::fs::create_dir_all(repo.path().join("docs")).unwrap();
    std::fs::write(repo.path().join("docs/README.md"), "# A\n").unwrap();
    git_out(repo.path(), &["add", "."]);
    git_out(repo.path(), &["commit", "-qm", "docs"]);
    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (project, repos) = project_with_repos(&store, &[("code", repo.path(), RepoKind::Git)]);
    let mut task = parallel_task(repo.path(), "true");
    task.project_id = Some(project);
    task.repos = repos.iter().map(RepoRef::of).collect();
    store.insert(&task).unwrap();
    let seen = Arc::new(StdMutex::new(Vec::new()));
    let mut d = parallel_dispatcher(
        store.clone(),
        Arc::new(Capture(seen.clone())),
        root.path(),
        1,
        1,
        1,
    );
    d.config.knowledge.default_mounts = vec![task_core::KnowledgeMount::repo("code", None)];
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
    d.test_hooks.git_off_tick = true;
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
    gate.release(1);
    drop(gate);
    let report = run_until_idle(&mut d, 600).await;
    assert!(report.idle, "{report:?}");
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    assert!(seen.lock().unwrap().contains(&"docs/README.md".to_string()));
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
