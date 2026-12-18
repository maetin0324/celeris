//! ADR 2026-12-13-tick-git-nfs-stall §29: 段の統合の開始（Task の worktree の用意）・完了（統合が済んだ worktree の片付け）・修理（衝突の
//! 差分の要約）と、木の子の基点（`tree.base_commit`）・done の子の commit の git が返らない間も `Dispatcher::tick` が返る（tick loop の
//! 次の `Supervisor::step` が heartbeat を打てる）ことを、FIFO で止める偽の git（[`GitGate`]）で決定的に確かめる。
//!
//! 守る不変条件: tick の thread はこれらの git の終わりを待たない。git が返った後の tick が今までと同じ結果（統合の HEAD・
//! `PhaseIntegrated.merged`・unit の行・修理の WU の objective・子の基点）を書く。待つ間の取り消し・答えの喪失（daemon の入れ替え）
//! では古い答えで書かず、二重の commit も成果の喪失も起きない。既存の木と統合の試験（`tree_branches.rs`・`work_units.rs`）は速い
//! local の git を使い、git を止めないので検出できない。
use super::tick_git_stall_cleanup::{GitGate, tick_waited_for_git};
use super::tree_branches::{
    GitTreeAdapter, branch_head, child_of, git_root, git_tree_dispatcher, leaf, merged_of, stage,
    task_unit, unit, v3_plan,
};
use super::*;

/// 出来事待ちの回数の上限（間の 10 ms と合わせて数分。nextest が止める前に状態を添えて落とすための保険）。
const ROUNDS: usize = 12_000;

/// tick を回し、止まった git は「止まったまま 1 回 tick が返った」後に通す。各 tick が git を待てば落とす。`done` が真になったら
/// 返す。間の sleep は adapter の run と worker の thread に順番を回すためで、成否はそれに依らない。
async fn drive_releasing(
    d: &mut Dispatcher,
    gate: &GitGate,
    released: &mut usize,
    mut done: impl FnMut() -> bool,
) {
    for round in 0..ROUNDS {
        let blocked = gate.blocked();
        assert!(
            !tick_waited_for_git(d, gate),
            "round {round}: the tick waited for a blocked git: {:?}",
            gate.blocked_args()
        );
        if blocked > *released {
            gate.release(blocked - *released);
            *released = blocked;
        }
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never settled; blocked git: {:?}", gate.blocked_args());
}

/// 段の統合の開始の前に親の Task の worktree を消す（`ensure_blocking` に `worktree add` を走らせる。採用した task だけの段と同じ形）。
fn remove_task_worktree(d: &mut Dispatcher, task_id: TaskId) {
    let task = d.store.get(task_id).unwrap().unwrap();
    let ws = d.task_workspaces_for(&task).expect("task workspaces");
    for wt in ws.repos.iter().filter_map(|r| r.worktree.as_ref()) {
        std::fs::remove_dir_all(&wt.dir).unwrap();
    }
}

/// 子の branch の daemon の commit（`task/<child>: …`）の数。
fn child_commits(repo: &std::path::Path, branch: &str, child: TaskId) -> usize {
    git_out(repo, &["log", "--format=%s", branch])
        .lines()
        .filter(|l| l.starts_with(&format!("task/{child}: ")))
        .count()
}

/// 段階 s1 = leaf a、段階 s2 = leaf b + 子 c（`tree_branches.rs` の `integration_merges_child_task_branch` と同じ木）で、
/// 段の統合の開始の `worktree add`・子の基点の `rev-parse`・子の commit の仕事の最初の git・統合の後の `worktree remove` を止める。どの tick も返り、
/// git が返った後の tick が止めない場合と同じ結果（子の基点 = s1 の統合の HEAD、s2 の merged = b・c、子の commit は 1 つ、worktree は
/// 消える）になる。直す前の code では開始・基点・commit の git を tick が待ち、観測の上限（5 s）で見張りが gate を開けて落ちる。
#[tokio::test]
async fn tick_git_stall_phase_integration_tree_git_runs_off_the_tick() {
    let repo = tempfile::tempdir().unwrap();
    let main_sha = init_test_repo(repo.path());
    let ws = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = git_root(repo.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let plan = v3_plan(
        vec![stage("s1"), stage("s2")],
        vec![
            leaf("a", "s1", &[]),
            leaf("b", "s2", &[]),
            task_unit("c", "s2", &[], "test -f a.txt && test -f c.txt"),
        ],
    );
    let adapter = Arc::new(GitTreeAdapter::new(vec![plan]));
    let mut d = git_tree_dispatcher(&store, adapter.clone(), ws.path());
    d.test_hooks.git_off_tick = true;
    d.test_hooks.before_integration_start = Some(remove_task_worktree);
    let root_tree = ws.path().join(root_id.to_string()).join("tree");
    // 止める git: 段の統合の開始の `worktree add`、子の基点の `rev-parse`、done の子の commit の仕事の最初の git（commit の前の
    // HEAD の読み。子の作業ツリー `<ws>/<child>/tree` で daemon の固定の作者で読む）、統合の後の `worktree remove`。
    let gate = GitGate::install(&format!(
        "add {tree} celeris/{root_id} \"*|*\" rev-parse --verify --quiet refs/heads/celeris/{root_id} \"*|*\" -C {ws}/\"*\"/tree {author} rev-parse --verify --quiet HEAD \"*|*\" worktree remove --force",
        tree = root_tree.display(),
        ws = ws.path().display(),
        author = "-c core.quotePath=false -c user.name=celeris -c user.email=celeris@localhost -c commit.gpgsign=false -c core.hooksPath=/dev/null",
    ));
    gate.arm();
    let mut released = 0;
    let s = store.clone();
    drive_releasing(&mut d, &gate, &mut released, || {
        s.get(root_id).unwrap().unwrap().status == Status::Done
    })
    .await;
    // 完了の後の片付けの worker（§17）が止まった `worktree remove` を待っていれば通して終わりを待つ。
    // 止める判定を済ませて印を書く前の git にも行が届くよう、余分に通す（disarm の後は新しく止まらない）。
    gate.disarm();
    gate.release(gate.blocked() - released + 4);
    d.settle_workspace_cleanup();

    let blocked = gate.blocked_args();
    let child = child_of(&store, root_id, "c");
    let child_tree = ws.path().join(child.id.to_string()).join("tree");
    for (what, needle) in [
        (
            "the integration start",
            format!("add {}", root_tree.display()),
        ),
        ("the child base", format!("refs/heads/celeris/{root_id}")),
        ("the child commit", format!("-C {} ", child_tree.display())),
        (
            "the cleanup after the integration",
            "worktree remove --force".to_string(),
        ),
    ] {
        assert!(
            blocked.iter().any(|a| a.contains(&needle)),
            "{what}'s git was never blocked: {blocked:?}"
        );
    }
    let units = store.work_units_for(root_id).unwrap();
    let s1_head = unit(&units, "integrate-s1")
        .integrated_commit
        .clone()
        .expect("s1 integrated");
    assert_eq!(
        child.tree.as_ref().and_then(|t| t.base_commit.as_deref()),
        Some(s1_head.as_str()),
        "the child is cut from the stage base (the parent's branch after s1)"
    );
    let child_branch = format!("celeris/{}", child.id);
    let child_head = branch_head(repo.path(), &child_branch);
    assert_eq!(
        unit(&units, "c").head_commit.as_deref(),
        Some(child_head.as_str())
    );
    assert_eq!(
        child_commits(repo.path(), &child_branch, child.id),
        1,
        "the daemon commits the child's changes once"
    );
    let merged = merged_of(&store, root_id, "s2");
    assert_eq!(
        merged
            .iter()
            .map(|(k, _, skipped)| (k.as_str(), *skipped))
            .collect::<Vec<_>>(),
        vec![("b", false), ("c", false)],
        "{merged:?}"
    );
    assert_eq!(merged[1].1, child_head);
    assert_eq!(
        unit(&units, "integrate-s2").integrated_commit.as_deref(),
        Some(branch_head(repo.path(), &format!("celeris/{root_id}")).as_str()),
    );
    assert!(
        !adapter.cwd_of("c").exists(),
        "the child's worktree is removed"
    );
    assert!(
        !ws.path()
            .join(root_id.to_string())
            .join("wu")
            .join("a")
            .join("repos")
            .exists(),
        "the leaf's worktree is removed"
    );
    assert_eq!(branch_head(repo.path(), "main"), main_sha);
    drop(gate);
}

/// 衝突した統合の修理の WU の objective に入る `git diff --stat HEAD...<branch>` が返らない間も tick は返り、git が返った後の tick が
/// 同じ objective（差分の要約を含む）で merge の repair WU を作り、統合が最後まで進む。直す前の code では `schedule_merge_repair` の
/// tick が `diff --stat` を待って落ちる。
#[tokio::test]
async fn tick_git_stall_phase_integration_merge_repair_diff_stat_runs_off_the_tick() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = parallel_task(repo.path(), "grep -q A README.md && grep -q B README.md");
    store.insert(&task).unwrap();
    adopt_v2_plan(
        &store,
        task.id,
        &["build"],
        vec![v2_wu("a", "build", &[]), v2_wu("b", "build", &[])],
    );
    let adapter = Arc::new(
        ParallelWuAdapter::new(Duration::from_millis(20))
            .with_file("a", "README.md", "A\n")
            .with_file("b", "README.md", "B\n")
            .with_action("merge-build-b", |cwd| {
                let refs = git_out(
                    cwd,
                    &[
                        "for-each-ref",
                        "--format=%(refname:short)",
                        "refs/heads/celeris-wu/",
                    ],
                );
                let branch = refs
                    .lines()
                    .find(|l| l.ends_with("/b"))
                    .expect("b branch")
                    .to_string();
                let _ = git_ok(cwd, &["merge", "--no-ff", "--no-edit", &branch]);
                std::fs::write(cwd.join("README.md"), "A\nB\n").unwrap();
                git_out(cwd, &["add", "-A"]);
                git_out(cwd, &["commit", "-q", "--no-edit"]);
            }),
    );
    let mut d = parallel_dispatcher(store.clone(), adapter, root.path(), 3, 3, 3);
    d.test_hooks.git_off_tick = true;
    let branch_b = format!("celeris-wu/{}/b", task.id);
    let gate = GitGate::install(&format!("diff --stat HEAD...{branch_b}"));
    gate.arm();
    let mut released = 0;
    let s = store.clone();
    let id = task.id;
    drive_releasing(&mut d, &gate, &mut released, || {
        s.get(id).unwrap().unwrap().status == Status::Done
    })
    .await;
    assert_eq!(
        gate.blocked_args()
            .iter()
            .filter(|a| a.contains(&format!("diff --stat HEAD...{branch_b}")))
            .count(),
        1,
        "the conflict's diff summary is read once: {:?}",
        gate.blocked_args()
    );
    let units = store.work_units_for(task.id).unwrap();
    let repair = units
        .iter()
        .find(|u| u.key == "merge-build-b")
        .expect("merge repair work unit");
    assert_eq!(repair.status, task_core::WorkUnitStatus::Done);
    assert!(
        repair.spec.objective.contains(&format!(
            "`git diff --stat HEAD...{branch_b}`:\nREADME.md | 2 +-"
        )),
        "the repair's objective carries the diff summary read off the tick: {}",
        repair.spec.objective
    );
    let integ = units.iter().find(|u| u.key == "integrate-build").unwrap();
    assert_eq!(integ.status, task_core::WorkUnitStatus::Done);
    drop(gate);
}

/// 段 build の x が `plan_issue` で止まり、差分の replan が x を外して（superseded）y を足す。task が done になった後の片付けの worker
/// （§29 の `RemoveIntegrated`）は、統合した a・y の worktree と同じく、外れた x の worktree も消す（base の `finish_phase_integration`
/// は段の branch を持つ WU の worktree を status を見ずに消していた）。消さずに残すのは、同じ key の終わっていない（終端でない）WU が
/// 同じ path を使うときだけ。守る不変条件: 段の統合の後の片付けの結果は、tick の外へ移した後も base と同じ。既存の試験は superseded の
/// WU を含む段の片付けを見ないので、「done でなければ使用中」と判定する退行を検出できない。
#[tokio::test]
async fn tick_git_stall_phase_integration_cleanup_removes_a_superseded_unit_worktree() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = parallel_task(repo.path(), "test -f a.txt && test -f y.txt");
    store.insert(&task).unwrap();
    adopt_v2_plan(
        &store,
        task.id,
        &["build"],
        vec![v2_wu("a", "build", &[]), v2_wu("x", "build", &[])],
    );
    let delta = serde_json::json!({
        "schema": task_core::execution_plan::EXECUTION_PLAN_DELTA_SCHEMA,
        "base_version": 1,
        "rationale": "x cannot be done in this scope; replace it with y",
        "remove": ["x"],
        "add": [serde_json::to_value(v2_wu("y", "build", &[])).unwrap()]
    })
    .to_string();
    let adapter = Arc::new(
        ParallelWuAdapter::new(Duration::from_millis(5))
            .with_file("a", "a.txt", "a")
            .with_file("y", "y.txt", "y")
            .with_script(
                "x",
                vec![Terminal::Yielded {
                    checkpoint: serde_json::json!({
                        "plan_issue": "x is outside this plan's scope",
                        "next_action": "replace x"
                    }),
                    usage: None,
                }],
            )
            .with_planner_output(delta),
    );
    let mut d = parallel_dispatcher(store.clone(), adapter.clone(), root.path(), 3, 3, 3);
    d.test_hooks.git_off_tick = true;
    let id = task.id;
    let wu_repos = |key: &str| {
        root.path()
            .join(id.to_string())
            .join("wu")
            .join(key)
            .join("repos")
    };
    assert!(
        run_until(&mut d, 700, || {
            store.work_units_for(id).unwrap().iter().any(|u| {
                u.key == "x"
                    && u.status == task_core::WorkUnitStatus::Blocked
                    && u.blocked_reason == Some(task_core::WorkUnitBlockedReason::PlanIssue)
            })
        })
        .await,
        "x must first stop with plan_issue"
    );
    assert!(wu_repos("x").exists(), "x ran in its own worktree");
    let report = run_until_idle(&mut d, 1000).await;
    assert!(report.idle, "{report:?}");
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Done);
    d.settle_workspace_cleanup();

    let units = store.work_units_for(id).unwrap();
    let x = units.iter().find(|u| u.key == "x").unwrap();
    assert_eq!(x.status, task_core::WorkUnitStatus::Superseded);
    assert!(x.branch.is_some(), "x had a stage branch: {x:?}");
    let merged: Vec<String> = events_of(&store, id)
        .into_iter()
        .filter_map(|e| match e {
            Event::PhaseIntegrated { merged, .. } => {
                Some(merged.into_iter().map(|m| m.key).collect::<Vec<_>>())
            }
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(merged, vec!["a".to_string(), "y".to_string()], "{merged:?}");
    for key in ["a", "y", "x"] {
        assert!(
            !wu_repos(key).exists(),
            "{key}'s worktree is removed after the stage integration"
        );
    }
}

/// 片付けの worker が走る前に replan が同じ key の WU を作り直していれば（終端でない WU が同じ path の worktree を使う）、その
/// worktree は残す。同じ key の WU が無ければ消す。守る不変条件: 段の統合の後の片付けを遅らせても、次の WU の作業ツリーを消さない。
/// 片付けを統合の完了と同じ tick で走らせていた base には遅れが無く、既存の試験はこの窓を作らない。
#[tokio::test]
async fn tick_git_stall_phase_integration_cleanup_keeps_a_worktree_a_live_unit_uses() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = parallel_task(repo.path(), "true");
    store.insert(&task).unwrap();
    adopt_v2_plan(&store, task.id, &["build"], vec![v2_wu("x", "build", &[])]);
    let adapter = Arc::new(ParallelWuAdapter::new(Duration::from_millis(5)));
    let mut d = parallel_dispatcher(store.clone(), adapter, root.path(), 3, 3, 3);
    let task_dir = root.path().join(task.id.to_string());
    let worktree = |key: &str| {
        crate::integration::wu_worktree(
            &task_dir,
            &task.id.to_string(),
            key,
            "repo",
            repo.path(),
            "",
        )
    };
    for key in ["x", "gone"] {
        std::fs::create_dir_all(&worktree(key).dir).unwrap();
    }
    d.maint.queue_integrated_worktree_removal(
        task.id,
        ["x", "gone"]
            .into_iter()
            .map(|key| crate::host_maintenance::IntegratedWorktree {
                unit_key: key.to_string(),
                child_id: None,
                worktree: worktree(key),
            })
            .collect(),
    );
    d.settle_workspace_cleanup();
    assert_eq!(
        unit(&store.work_units_for(task.id).unwrap(), "x").status,
        task_core::WorkUnitStatus::Ready
    );
    assert!(
        worktree("x").dir.exists(),
        "the worktree of a unit that is not terminal stays"
    );
    assert!(
        !worktree("gone").dir.exists(),
        "the worktree with no live unit of its key is removed"
    );
}

/// 子の基点の git が返らない間に親の task を取り消すと、git が返った後の tick も子を作らない（古い答えで書かない）。
#[tokio::test]
async fn tick_git_stall_phase_integration_cancel_while_child_base_waits_creates_no_child() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let ws = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = git_root(repo.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let plan = v3_plan(
        vec![stage("s1")],
        vec![task_unit("c", "s1", &[], "test -f c.txt")],
    );
    let adapter = Arc::new(GitTreeAdapter::new(vec![plan]));
    let mut d = git_tree_dispatcher(&store, adapter, ws.path());
    d.test_hooks.git_off_tick = true;
    let gate = GitGate::install(&format!(
        "rev-parse --verify --quiet refs/heads/celeris/{root_id}"
    ));
    gate.arm();
    let unit_c = || {
        store
            .work_units_for(root_id)
            .unwrap()
            .into_iter()
            .find(|u| u.key == "c")
    };
    // 計画の run の作業場所の用意も同じ `rev-parse` を使うので、子の基点の worker が走るまでは止まった git を 1 回の tick の後に通す。
    let mut released = 0;
    for round in 0..ROUNDS {
        let blocked = gate.blocked();
        assert!(!tick_waited_for_git(&mut d, &gate), "round {round}");
        if let Some(c) = unit_c()
            && d.coord
                .processes_mut()
                .tree_child_git()
                .bases
                .is_running(&c.id)
        {
            break;
        }
        if blocked > released {
            gate.release(blocked - released);
            released = blocked;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let c = unit_c().expect("unit c");
    assert!(
        d.coord
            .processes_mut()
            .tree_child_git()
            .bases
            .is_running(&c.id)
    );
    assert_eq!(c.child_task_id, None, "no child while the base is read");
    store
        .apply_transition(root_id, task_core::Trigger::Cancel, None)
        .unwrap();
    gate.disarm();
    gate.release(gate.blocked() - released + 4);
    d.coord.processes_mut().tree_child_git().bases.join_all();
    for _ in 0..5 {
        assert!(!tick_waited_for_git(&mut d, &gate));
    }
    let c = unit_c().expect("unit c");
    assert_eq!(c.child_task_id, None, "the cancelled parent gets no child");
    assert!(
        store
            .events_for(root_id)
            .unwrap()
            .iter()
            .all(|(_, e)| !matches!(e, Event::ChildTaskCreated { .. })),
    );
    assert_eq!(
        store.get(root_id).unwrap().unwrap().status,
        Status::Cancelled
    );
    drop(gate);
}

/// 子の基点の答えが揃った後・使う前に、親のブランチを進める段の統合が記録された（統合 WU の HEAD が変わった）ら、その答えは使わず
/// 読み直す（古い基点で子を作らない）。計画の差し替え（計画の id）も同じ鮮度の欄で読み直す。
#[test]
fn tick_git_stall_phase_integration_child_base_answer_is_dropped_when_the_parent_advances() {
    let repo = tempfile::tempdir().unwrap();
    let first = init_test_repo(repo.path());
    git_out(repo.path(), &["branch", "celeris/parent", &first]);
    // 作業ツリーは既にある（`<dir>/.git`）ので、用意は git を起こさない。
    let worktree = task_worker::local_worktree::LocalWorktree {
        repo: repo.path().to_path_buf(),
        task_dir: repo.path().to_path_buf(),
        dir: repo.path().to_path_buf(),
        branch: "celeris/parent".into(),
        base: task_worker::local_worktree::BaseRef {
            kind: task_worker::local_worktree::BaseKind::Head,
            sha: first.clone(),
        },
    };
    let job = |integrated: Option<&str>, plan: &str| crate::tree_child_git::ChildBaseJob {
        parent_id: TaskId::new(),
        source: repo.path().to_path_buf(),
        task_worktree: worktree.clone(),
        intra_dep: None,
        branch_prefix: "celeris/".into(),
        plan_id: plan.into(),
        integrations: vec![(
            "integ-1".into(),
            task_core::WorkUnitStatus::Done,
            integrated.map(str::to_string),
        )],
    };
    let parent_id = TaskId::new();
    let job = |integrated, plan| crate::tree_child_git::ChildBaseJob {
        parent_id,
        ..job(integrated, plan)
    };
    let mut bases = crate::tree_child_git::ChildBases::default();
    // 1 本目の worker が読み終えた（答えは未使用）。
    assert!(
        bases
            .take_or_start(&"c".to_string(), job(None, "p1"), false)
            .is_none()
    );
    bases.join_all();
    // 答えを使う前に親のブランチが段の統合で進み、統合 WU の HEAD が記録された。
    std::fs::write(repo.path().join("next.txt"), "next").unwrap();
    git_out(repo.path(), &["add", "-A"]);
    git_out(repo.path(), &["commit", "-q", "-m", "next"]);
    let advanced = git_out(repo.path(), &["rev-parse", "HEAD"]);
    git_out(repo.path(), &["branch", "-f", "celeris/parent", &advanced]);
    let answer = bases.take_or_start(&"c".to_string(), job(Some(&advanced), "p1"), true);
    assert!(
        matches!(&answer, Some(Ok(Ok(base))) if *base == advanced),
        "the stale base ({first}) is not used: {answer:?}"
    );
    // 計画が差し替わった後も読み直す（同じ鍵・同じ git でも答えを持ち越さない）。
    assert!(
        bases
            .take_or_start(&"c".to_string(), job(Some(&advanced), "p1"), false)
            .is_none()
    );
    bases.join_all();
    let answer = bases.take_or_start(&"c".to_string(), job(Some(&advanced), "p2"), false);
    assert!(answer.is_none(), "a replaced plan starts a fresh read");
    bases.join_all();
}

/// done の子の commit を worker が作った後・写しを書く前に daemon が入れ替わる（process の中の答えが失われる）と、次の daemon の
/// 入口は同じ子の commit をやり直すが、残った変更は既に commit 済みなので commit を作らずに同じ HEAD を返す（二重の commit も成果の
/// 喪失も無い。写しはその HEAD を `head_commit` に書く）。入れ替わりで失われるのは答えの表だけなので、表を作り直して再現する。
/// 木の中の実際の流れでは子の review の前の同期（§18）が残りを先に commit するので、写しの commit が残りを持つ形をここで作る。
#[test]
fn tick_git_stall_phase_integration_child_commit_survives_a_lost_answer() {
    let repo = tempfile::tempdir().unwrap();
    let base = init_test_repo(repo.path());
    git_out(repo.path(), &["checkout", "-q", "-b", "celeris/child"]);
    std::fs::write(repo.path().join("c.txt"), "c").unwrap();
    let child_id = TaskId::new();
    let workspaces = task_worker::TaskWorkspaces {
        task_dir: repo.path().to_path_buf(),
        repos: vec![task_worker::task_repos::TaskRepo {
            name: "r".into(),
            source: repo.path().to_path_buf(),
            dir: repo.path().to_path_buf(),
            worktree: Some(task_worker::local_worktree::LocalWorktree {
                repo: repo.path().to_path_buf(),
                task_dir: repo.path().to_path_buf(),
                dir: repo.path().to_path_buf(),
                branch: "celeris/child".into(),
                base: task_worker::local_worktree::BaseRef {
                    kind: task_worker::local_worktree::BaseKind::Head,
                    sha: base.clone(),
                },
            }),
        }],
    };
    let job = crate::tree_child_git::ChildCommitJob {
        child_id,
        title: "Child c".into(),
        child_updated_at: time::OffsetDateTime::UNIX_EPOCH,
        workspaces,
    };
    let key = "unit-c".to_string();
    let mut commits = crate::tree_child_git::ChildCommits::default();
    assert!(commits.take_or_start(&key, job.clone(), false).is_none());
    commits.join_all();
    let committed = git_out(repo.path(), &["rev-parse", "HEAD"]);
    assert_ne!(committed, base, "the worker committed the remaining change");
    // daemon の入れ替え: 答えは使われないまま失われる。
    let mut commits = crate::tree_child_git::ChildCommits::default();
    let answer = commits
        .take_or_start(&key, job, true)
        .expect("answer")
        .expect("worker");
    assert_eq!(
        answer.commit,
        Some(("celeris/child".to_string(), committed.clone())),
        "the next daemon records the commit made before the swap"
    );
    assert_eq!(
        answer.before,
        vec![(repo.path().to_path_buf(), committed.clone())],
        "nothing is left to undo beyond the recorded HEAD"
    );
    assert_eq!(
        child_commits(repo.path(), "celeris/child", child_id),
        1,
        "no second commit"
    );
    assert!(branch_has_file(repo.path(), "celeris/child", "c.txt"));
}

fn branch_has_file(repo: &std::path::Path, branch: &str, path: &str) -> bool {
    git_ok(repo, &["cat-file", "-e", &format!("{branch}:{path}")])
}
