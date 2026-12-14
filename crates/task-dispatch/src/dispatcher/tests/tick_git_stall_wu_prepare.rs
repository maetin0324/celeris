//! ADR 2026-12-13-tick-git-nfs-stall §20: WU の起動の用意（WU の worktree の `git worktree add` と、範囲の基点の snapshot の git）が
//! 返らない間も `Dispatcher::tick` が返る（tick loop の次の `Supervisor::step` が heartbeat を打てる）ことを、FIFO で止める偽の git で
//! 決定的に確かめる。
//!
//! 守る不変条件: tick の thread は WU の起動の用意の git を待たない。用意が揃うまで WU の run は起きず、揃った後の tick が
//! 今までと同じ worktree・範囲の基点で WU の run を起こす。既存の並列 WU の試験（`work_units.rs`）は速い local の git を使い、
//! git を止めないので検出できない。
use super::tick_git_stall_cleanup::{GitGate, tick_waited_for_git};
use super::*;

/// phase のある WU の worktree と範囲の基点の git が返らない間も tick は返り、WU の run は用意が揃った後に起きる。
#[tokio::test]
async fn tick_git_stall_wu_prepare_tick_returns_while_worktree_add_and_scope_block() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = parallel_task(repo.path(), "test -f a.txt");
    store.insert(&task).unwrap();
    adopt_v2_plan(&store, task.id, &["build"], vec![v2_wu("a", "build", &[])]);
    let adapter =
        Arc::new(ParallelWuAdapter::new(Duration::from_millis(20)).with_file("a", "a.txt", "a"));
    let mut d = parallel_dispatcher(store.clone(), adapter, root.path(), 2, 2, 2);
    d.test_hooks.git_off_tick = true;
    wait_for_repo_facts(&d.repo_facts, || d.try_task_workspaces_for(&task));
    // WU の worktree を切る `git worktree add -b celeris-wu/<task>/a …` と、範囲の基点の snapshot の
    // `git ls-files --others --exclude-standard` を止める（Task の worktree の add と他の git は通す）。
    let gate = GitGate::install(&format!(
        "-b celeris-wu/{}/a \"*|*\" ls-files --others --exclude-standard",
        task.id
    ));
    let runs_of_a = || {
        let units = store.work_units_for(task.id).unwrap();
        units.iter().find(|u| u.key == "a").expect("unit a").runs
    };
    gate.arm();

    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "tick は WU の worktree の `git worktree add` の終わりを待たない"
    );
    assert_eq!(runs_of_a(), 0, "worktree が揃うまで WU の run は起きない");
    let wu_id = store
        .work_units_for(task.id)
        .unwrap()
        .into_iter()
        .find(|u| u.key == "a")
        .expect("unit a")
        .id;
    assert!(d.coord.wu_prepare_runs().is_running(&wu_id));
    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "用意の worker が走っている間の tick も返る"
    );
    assert_eq!(runs_of_a(), 0);
    let wu_tree = root
        .path()
        .join(task.id.to_string())
        .join("wu")
        .join("a")
        .join("repos");
    assert!(!wu_tree.exists(), "git が返るまで WU の worktree は無い");

    gate.release(1);
    d.coord.wu_prepare_runs().join(&wu_id);
    assert!(wu_tree.is_dir(), "git が返った後に WU の worktree がある");
    assert!(
        !tick_waited_for_git(&mut d, &gate),
        "tick は範囲の基点の snapshot の git の終わりを待たない"
    );
    assert_eq!(runs_of_a(), 0, "範囲の基点が揃うまで WU の run は起きない");
    assert!(d.coord.wu_prepare_runs().is_running(&wu_id));
    let base_ref = format!("refs/celeris/wu-base/{wu_id}");
    assert!(!git_ok(repo.path(), &["rev-parse", "--verify", &base_ref]));

    gate.release(1);
    d.coord.wu_prepare_runs().join(&wu_id);
    assert!(
        git_ok(repo.path(), &["rev-parse", "--verify", &base_ref]),
        "git が返った後に範囲の基点がある"
    );
    drop(gate);
    let done = run_until_state(&mut d, || {
        store.get(task.id).unwrap().unwrap().status == Status::Done
    })
    .await;
    assert!(done, "{:?}", store.get(task.id).unwrap());
    assert_eq!(
        runs_of_a(),
        1,
        "用意が揃った後の tick が WU の run を 1 回起こす"
    );
    let branch = format!("celeris-wu/{}/a", task.id);
    let log = git_out(repo.path(), &["log", "-1", "--format=%an|%s", &branch]);
    assert_eq!(
        log, "celeris|wu/a: Work on a",
        "WU の run は用意した worktree で commit した"
    );
}
