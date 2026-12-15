use super::*;
#[test]
fn disabled_and_interval_boundaries() {
    let store = task_core::SqliteStore::open_in_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    assert!(
        tick(
            &store,
            &GardenerConfig::default(),
            &WorkspaceRoots::new(tmp.path().to_path_buf(), None),
            &[],
            &[],
            OffsetDateTime::now_utc()
        )
        .unwrap()
        .is_empty()
    );
    assert!(!due(100, 3699, 1));
    assert!(due(100, 3700, 1));
    assert!(!due(100, 0, 1));
}
#[test]
fn managed_scan_schedules_bounded_review_and_survives_state_loss() {
    use task_core::{Project, ProjectId, ProjectRepo, ProjectStatus, RepoId, RepoKind, RepoRun};
    let store = task_core::SqliteStore::open_in_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let repo_dir = tmp.path().join("repo");
    std::fs::create_dir_all(repo_dir.join("docs")).unwrap();
    let git = |args: &[&str]| {
        assert!(
            std::process::Command::new("git")
                .args(args)
                .current_dir(&repo_dir)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    git(&["init", "-b", "main"]);
    git(&["config", "user.email", "test@example.com"]);
    git(&["config", "user.name", "test"]);
    std::fs::write(repo_dir.join("docs/a.md"), "# Same\n[broken](missing.md)\n").unwrap();
    std::fs::write(repo_dir.join("docs/b.md"), "# Same\ntext\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-m", "fixture"]);
    let now = OffsetDateTime::now_utc();
    let project = Project {
        auto_advance: false,
        slug: None,
        id: ProjectId::new(),
        title: "fixture".into(),
        request: "".into(),
        status: ProjectStatus::Active,
        workspace: None,
        archived_at: None,
        paused_from: None,
        created_at: now,
        updated_at: now,
    };
    store.project_create(&project).unwrap();
    let repo = ProjectRepo {
        id: RepoId::new(),
        project_id: project.id,
        name: "repo".into(),
        kind: RepoKind::Git,
        location: WorkspaceSpec::Local {
            path: repo_dir.clone(),
            mode: None,
        },
        default_branch: Some("main".into()),
        sync: None,
        run: RepoRun::Auto,
        auto_integrate: false,
        is_primary: true,
        created_at: now,
    };
    store.repo_create(&repo).unwrap();
    let policy = docs::Policy {
        mode: docs::Mode::Managed,
        ..Default::default()
    };
    let config = GardenerConfig {
        enabled: true,
        batch_pages: 1,
        max_context_chars: 80,
        ..Default::default()
    };
    let state = tmp.path().join("state");
    let ws = tmp.path().join("workspaces");
    let roots = WorkspaceRoots::new(ws.clone(), None);
    let id = schedule_repo(
        &store,
        &config,
        &roots,
        &[],
        &[],
        now,
        &state,
        "fixture",
        &repo,
        &repo_dir,
        &policy,
    )
    .unwrap()
    .unwrap();
    let task = store.get(id).unwrap().unwrap();
    assert_eq!(task.role.as_deref(), Some("doc-gardener"));
    assert_eq!(task_core::report::support_kind(&task), Some("doc_gardener"));
    assert!(task.repos.is_empty());
    assert_eq!(
        task.workspace,
        WorkspaceSpec::Local {
            path: task.id.to_string().into(),
            mode: None
        }
    );
    assert!(
        ws.join(id.to_string())
            .join("artifacts/docs-audit.json")
            .is_file()
    );
    // 足回りを用意したときに root を固定する（ADR 2026-10-14-local-machine-settings D5）。
    assert_eq!(
        store.task_workspace_root_get(&id).unwrap().as_deref(),
        ws.to_str()
    );
    assert!(task.objective.contains("Do not edit repository files"));
    assert!(
        schedule_repo(
            &store,
            &config,
            &roots,
            &[],
            &[],
            now,
            &state,
            "fixture",
            &repo,
            &repo_dir,
            &policy
        )
        .unwrap()
        .is_none()
    );
    std::fs::remove_dir_all(&state).unwrap();
    assert!(
        schedule_repo(
            &store,
            &config,
            &roots,
            &[],
            &[],
            now + time::Duration::days(30),
            &state,
            "fixture",
            &repo,
            &repo_dir,
            &policy
        )
        .unwrap()
        .is_none()
    );
    assert_eq!(store.list(None).unwrap().len(), 1);
}

/// ADR 2026-12-13-tick-git-nfs-stall §23: `PATH` の先頭に置く偽の git。`arm` の後、引数に `pattern` を含む呼び出しだけ
/// FIFO から 1 行読むまで止め、それ以外（と `arm` の前の全て）は本物の git に委ねる（task-dispatch の `GitGate` と同じ形）。
struct GitGate {
    dir: tempfile::TempDir,
    pipe: std::fs::File,
    saved_path: std::ffi::OsString,
}

impl GitGate {
    fn install(pattern: &str) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let saved_path = std::env::var_os("PATH").expect("PATH");
        let real = std::env::split_paths(&saved_path)
            .map(|dir| dir.join("git"))
            .find(|path| path.is_file())
            .expect("git on PATH");
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("gate");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success());
        let script = format!(
            "#!/bin/sh\ncase \" $* \" in *\" {pattern} \"*) if [ -e '{armed}' ]; then read _line < '{fifo}'; fi ;; esac\nexec '{real}' \"$@\"\n",
            armed = dir.path().join("armed").display(),
            fifo = fifo.display(),
            real = real.display(),
        );
        let shim = dir.path().join("git");
        std::fs::write(&shim, script).unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
        let pipe = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&fifo)
            .unwrap();
        let path = std::env::join_paths(
            std::iter::once(dir.path().to_path_buf()).chain(std::env::split_paths(&saved_path)),
        )
        .unwrap();
        // SAFETY: nextest は試験ごとに process を分ける。PATH を読むのはこの試験が起こす git の子だけ。
        unsafe { std::env::set_var("PATH", path) };
        Self {
            dir,
            pipe,
            saved_path,
        }
    }

    fn arm(&self) {
        std::fs::write(self.dir.path().join("armed"), b"").unwrap();
    }

    fn release(&self, n: usize) {
        use std::io::Write;
        let mut pipe = self.pipe.try_clone().unwrap();
        for _ in 0..n {
            writeln!(pipe, "open").unwrap();
        }
    }
}

impl Drop for GitGate {
    fn drop(&mut self) {
        use std::io::Write;
        let _ = std::fs::remove_file(self.dir.path().join("armed"));
        let _ = self.pipe.write_all(b"open\nopen\nopen\nopen\n");
        // SAFETY: 上と同じ（試験の process の中だけ）。
        unsafe { std::env::set_var("PATH", &self.saved_path) };
    }
}

/// `f` を呼ぶ。5 s を過ぎても返らなければ 5 s ごとに gate を 1 本開けて返させ、`true`（呼び出しが git を待った）を返す。
/// git は gate を開けるまで返らないので、成否は時間に依らない（上限は失敗を報告するための保険）。
fn waited_for_git<T>(gate: &GitGate, f: impl FnOnce() -> T) -> (T, bool) {
    use std::io::Write;
    use std::sync::mpsc::{RecvTimeoutError, channel};
    let mut opener = gate.pipe.try_clone().unwrap();
    let (done, finished) = channel::<()>();
    let watchdog = std::thread::spawn(move || {
        let mut waited = false;
        while let Err(RecvTimeoutError::Timeout) =
            finished.recv_timeout(std::time::Duration::from_secs(5))
        {
            let _ = writeln!(opener, "open");
            waited = true;
        }
        waited
    });
    let out = f();
    let _ = done.send(());
    (out, watchdog.join().unwrap())
}

/// ADR 2026-12-13-tick-git-nfs-stall §23（trace (d) の #17）: 既定 branch の名前が設定されていない repo の pass は
/// `symbolic-ref` などの git を読む。tick loop の入口（`spawn_pass`）は git が返らない間も返り（次の tick の heartbeat が
/// 打てる）、pass は `SingleFlight` で同時に 1 本だけ走り、git が返った後に今までと同じ判断で review の task を作る。
///
/// 守る不変条件: tick loop は doc gardener の pass の git の終わりを待たない。既存の試験（上の 2 件）は `tick`・`schedule_repo`
/// を直接呼び、速い local の git しか使わないので、tick loop が git を待つことを検出できない。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tick_git_stall_doc_gardener_spawn_pass_returns_while_default_branch_git_blocks() {
    use task_core::{Project, ProjectId, ProjectRepo, ProjectStatus, RepoId, RepoKind, RepoRun};
    let gate = GitGate::install("symbolic-ref");
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path().join("state");
    // SAFETY: nextest は試験ごとに process を分ける。`docs::state_root` はこの値を読む。
    unsafe { std::env::set_var("CELERIS_STATE_DIR", &state) };
    let repo_dir = tmp.path().join("repo");
    std::fs::create_dir_all(repo_dir.join("docs")).unwrap();
    let git = |args: &[&str]| {
        assert!(
            std::process::Command::new("git")
                .args(["-c", "user.email=t@example.com", "-c", "user.name=t"])
                .args(args)
                .current_dir(&repo_dir)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(repo_dir.join("docs/a.md"), "# Same\n[broken](missing.md)\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "fixture"]);
    let store = std::sync::Arc::new(task_core::SqliteStore::open_in_memory().unwrap());
    let now = OffsetDateTime::now_utc();
    let project = Project {
        auto_advance: false,
        slug: None,
        id: ProjectId::new(),
        title: "fixture".into(),
        request: "".into(),
        status: ProjectStatus::Active,
        workspace: None,
        archived_at: None,
        paused_from: None,
        created_at: now,
        updated_at: now,
    };
    store.project_create(&project).unwrap();
    let repo = ProjectRepo {
        id: RepoId::new(),
        project_id: project.id,
        name: "repo".into(),
        kind: RepoKind::Git,
        location: WorkspaceSpec::Local {
            path: repo_dir.clone(),
            mode: None,
        },
        // 名前が無いので `resolve_default_branch` が git（`symbolic-ref`・`rev-parse`）で解決する。
        default_branch: None,
        sync: None,
        run: RepoRun::Auto,
        auto_integrate: false,
        is_primary: true,
        created_at: now,
    };
    store.repo_create(&repo).unwrap();
    docs::save_policy(
        &state,
        &format!("{}:{}", project.id, repo.name),
        &docs::Policy {
            mode: docs::Mode::Managed,
            ..Default::default()
        },
    )
    .unwrap();
    let config = GardenerConfig {
        enabled: true,
        batch_pages: 1,
        max_context_chars: 80,
        ..Default::default()
    };
    let roots = WorkspaceRoots::new(tmp.path().join("workspaces"), None);
    let flight = std::sync::Arc::new(crate::single_flight::SingleFlight::default());
    let spawn = || {
        spawn_pass(
            std::sync::Arc::clone(&store),
            &config,
            &roots,
            Vec::new(),
            Vec::new(),
            now,
            &flight,
        )
    };

    gate.arm();
    let (first, waited) = waited_for_git(&gate, spawn);
    assert!(
        !waited,
        "tick loop の入口は doc gardener の pass の git（symbolic-ref）の終わりを待たない"
    );
    let first = first.expect("空いた枠で 1 本目の pass が起きる");
    assert!(
        spawn().is_none(),
        "1 本目の pass が git を待つ間は 2 本目を起こさない"
    );
    assert!(
        store.list(None).unwrap().is_empty(),
        "git が返るまで task は作らない"
    );
    gate.release(1);
    first.await.expect("pass");
    let tasks = store.list(None).unwrap();
    assert_eq!(tasks.len(), 1, "git が返った後に review の task を作る");
    assert_eq!(
        task_core::report::support_kind(&tasks[0]),
        Some("doc_gardener")
    );
    let third = spawn().expect("pass が終われば枠は空く");
    third.await.expect("pass");
    assert_eq!(
        store.list(None).unwrap().len(),
        1,
        "済んだ走査は間隔の間は繰り返さない"
    );
}
