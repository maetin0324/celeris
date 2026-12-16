//! ADR 2026-12-13-tick-git-nfs-stall §28 付記 phase-health（表の #16 check_item・checkpoint / integration）: 段の統合の
//! health の入力（merge の前の HEAD・review target の解決）と、統合後の検査の不合格の修復の材料（`checkpoint::gather_repo_facts`
//! の diff_stat）は、統合の非同期 task が読む。統合の開始の tick と統合の完了の tick は git を待たない。
//!
//! 守る不変条件: (1) 統合の開始で review target の解決の git が返らない間も tick は返り、統合の結果は届かない（統合 WU は
//! running のまま、`PhaseIntegrated` も repair も作らない）。git が返った後は今までと同じ health の証跡（base = 段の基点、
//! head = 統合の HEAD、Pass）で統合を終える。(2) 統合後の検査の不合格の修復の材料の git が返らない間も tick は返り、repair
//! WU を作らない。git が返った後は今までと同じ repair WU（同じ diff_stat を載せた objective）を作る。(3) 材料を待つ間に統合の
//! HEAD が進んだら、検査の時点の古い diff_stat ではなく、読んだ時点の HEAD の diff_stat を objective に載せる。(4) 段の基点が
//! 無い統合で、merge の前の HEAD の読みが返らない間も tick は返り、検査を始めない。返った後は基点がある統合と同じ base になる。
//! 既存の試験で検出できない理由: 段の統合の health の試験（`health_enforce.rs`・`health_limits_integration.rs`）と
//! `target_base_tests.rs` は git を止めないので、tick が git を待っても通る。`integration_check_failure_is_repaired_when_classified`
//! も材料の git を止めない。
use super::health_enforce::{commit_base_checker, health_items, unit};
use super::tick_git_stall_cleanup::{GitGate, tick_waited_for_git};
use super::*;
use task_core::required_checks::health::{HEALTH_CHECK_ID, HealthVerdict};

/// 統合の開始の直前（`before_integration_start`）に入れる gate。nextest は試験ごとに process を分けるので、試験ごとに 1 つ。
static GATE: std::sync::OnceLock<GitGate> = std::sync::OnceLock::new();

fn gate() -> &'static GitGate {
    GATE.get().expect("gate installed")
}

/// 統合の開始の hook: ここから後の型に当たる git を止める（葉の WU の用意・run・完了の git は止めない）。
fn arm_at_integration_start(_: &mut Dispatcher, _: TaskId) {
    gate().arm();
}

/// 葉の WU 2 件（a.txt・b.txt を足す）を 1 段で統合する。`with_repo_ref` は案件の repo の参照を付け（review target は repo の
/// 既定 branch。行に設定が無いので解決は git を読む）、`checker_exit` は base に commit する stub の検査器の exit
/// （`None` は同梱の合格の stub）。repair-build-1 は FIXED を足して health を直す。
fn scenario(
    repo: &Path,
    store: &Arc<SqliteStore>,
    with_repo_ref: bool,
    checker_exit: Option<i32>,
) -> (Task, Arc<ParallelWuAdapter>) {
    init_test_repo(repo);
    if let Some(exit) = checker_exit {
        commit_base_checker(repo, exit);
    }
    let mut task = parallel_task(repo, "true");
    if with_repo_ref {
        let (project, repos) =
            project_with_repos_integrating(store, &[("code", repo, RepoKind::Git)], false);
        task.project_id = Some(project);
        task.repos = repos.iter().map(RepoRef::of).collect();
    }
    store.insert(&task).unwrap();
    adopt_v2_plan(
        store,
        task.id,
        &["build"],
        vec![v2_wu("a", "build", &[]), v2_wu("b", "build", &[])],
    );
    let adapter = Arc::new(
        ParallelWuAdapter::new(Duration::from_millis(5))
            .with_file("a", "a.txt", "a\n")
            .with_file("b", "b.txt", "b\n")
            .with_file("repair-build-1", "FIXED", "fixed\n"),
    );
    (task, adapter)
}

/// tick が git を待たないことを毎回確かめながら、gate の型の git が止まるまで tick を回す（出来事待ち）。
async fn tick_until_blocked(d: &mut Dispatcher, what: &str) {
    let deadline = Instant::now() + STATE_WAIT_GUARD;
    while gate().blocked() == 0 {
        assert!(
            !tick_waited_for_git(d, gate()),
            "the tick waited for {what}"
        );
        assert!(Instant::now() < deadline, "{what} never ran");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(gate().blocked(), 1);
}

/// 止まっている間: tick は返り、統合の結果は届かない（統合 WU は running、`PhaseIntegrated`・repair・遷移を作らない）。
fn assert_nothing_happens(d: &mut Dispatcher, store: &Arc<SqliteStore>, id: TaskId, what: &str) {
    for _ in 0..2 {
        assert!(
            !tick_waited_for_git(d, gate()),
            "the tick waited for {what}"
        );
    }
    assert_eq!(gate().blocked(), 1, "{what} is still blocked");
    assert_eq!(
        unit(store, id, "integrate-build").status,
        task_core::WorkUnitStatus::Running
    );
    assert_eq!(store.get(id).unwrap().unwrap().status, Status::Running);
    let events = events_of(store, id);
    assert!(
        !events.iter().any(|e| matches!(
            e,
            Event::PhaseIntegrated { .. } | Event::RepairScheduled { .. }
        )),
        "the integration result was applied while {what} was blocked"
    );
    assert!(
        !store
            .work_units_for(id)
            .unwrap()
            .iter()
            .any(|u| u.kind == task_core::WorkUnitKind::Repair),
        "a repair unit was added while {what} was blocked"
    );
}

/// 統合の修復の objective（repair-build-1）。
fn repair_objective(store: &Arc<SqliteStore>, id: TaskId) -> String {
    unit(store, id, "repair-build-1").spec.objective
}

/// (1) 統合の開始: review target の解決（repo の既定 branch。`symbolic-ref … refs/remotes/origin/HEAD`）が返らない間も tick は
/// 返り、統合を進めない。返った後は今までと同じ health の証跡で統合を終える。
#[tokio::test]
async fn phase_input_offtick_integration_start_tick_returns_while_target_read_blocks() {
    let repo = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (task, adapter) = scenario(repo.path(), &store, true, None);
    let mut d = parallel_dispatcher(store.clone(), adapter, root.path(), 3, 3, 3);
    GATE.get_or_init(|| GitGate::install("symbolic-ref --quiet --short refs/remotes/origin/HEAD"));
    d.test_hooks.before_integration_start = Some(arm_at_integration_start);

    tick_until_blocked(&mut d, "the review target read of the integration").await;
    assert_nothing_happens(&mut d, &store, task.id, "the review target read");

    gate().release(8);
    run_until_idle(&mut d, 800).await;
    let events = events_of(&store, task.id);
    let head = events
        .iter()
        .find_map(|e| match e {
            Event::PhaseIntegrated { head, checks, .. } => {
                assert!(
                    checks.iter().any(|c| c.cmd == HEALTH_CHECK_ID && c.pass),
                    "{checks:?}"
                );
                Some(head.clone())
            }
            _ => None,
        })
        .expect("PhaseIntegrated after the git returned");
    let integ = unit(&store, task.id, "integrate-build");
    let first = unit(&store, task.id, "a");
    let items = health_items(&events);
    let (_, pass, evidence) = items
        .iter()
        .find(|(id, ..)| *id == integ.id)
        .unwrap_or_else(|| panic!("no health item for the integration: {items:?}"));
    assert!(pass, "{evidence:?}");
    assert_eq!(evidence.verdict, HealthVerdict::Pass);
    assert_eq!(evidence.head_sha, head);
    assert_eq!(Some(&evidence.base_sha), first.base_commit.as_ref());
}

/// どの unit も段の基点（`base_commit`）を持たない形に行を書き戻す（統合の開始は hook より前に unit を読むので、葉の run の間に消す）。
fn clear_unit_bases(store: &Arc<SqliteStore>, id: TaskId) {
    for mut row in store.work_units_for(id).unwrap() {
        if row.base_commit.take().is_none() {
            continue;
        }
        let ev = Event::WorkUnitTransitioned {
            work_unit_id: row.id.clone(),
            key: row.key.clone(),
            from: row.status,
            to: row.status,
            reason: "fixture: no phase base".into(),
            run_id: None,
        };
        store.work_unit_transition(id, row, ev).unwrap();
    }
}

/// (4) 段の基点が無い統合: health の base になる merge の前の HEAD の読み（`head_commit`）が返らない間も tick は返り、統合の
/// 検査も修復も始めない。返った後は、基点がある統合（(1)）と同じ base（段の始まり = main の commit）と統合の HEAD で評価する。
#[tokio::test]
async fn phase_input_offtick_merge_start_head_tick_returns_while_head_read_blocks() {
    let repo = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (task, adapter) = scenario(repo.path(), &store, false, None);
    let start = git_out(repo.path(), &["rev-parse", "main"]);
    let mut d = parallel_dispatcher(store.clone(), adapter, root.path(), 3, 3, 3);
    GATE.get_or_init(|| GitGate::install("rev-parse --verify HEAD^{commit}"));
    d.test_hooks.before_integration_start = Some(arm_at_integration_start);

    let what = "the head read before the merge";
    let deadline = Instant::now() + STATE_WAIT_GUARD;
    while gate().blocked() == 0 {
        assert!(
            !tick_waited_for_git(&mut d, gate()),
            "the tick waited for {what}"
        );
        clear_unit_bases(&store, task.id);
        assert!(Instant::now() < deadline, "{what} never ran");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_nothing_happens(&mut d, &store, task.id, what);
    let started = |e: &Event| matches!(e, Event::IntegrationCheckStarted { .. });
    assert!(!events_of(&store, task.id).iter().any(started));

    gate().release(8);
    run_until_idle(&mut d, 800).await;
    let events = events_of(&store, task.id);
    let head = events.iter().find_map(|e| match e {
        Event::PhaseIntegrated { head, .. } => Some(head.clone()),
        _ => None,
    });
    let integ = unit(&store, task.id, "integrate-build");
    let items = health_items(&events);
    let (_, pass, evidence) = items
        .iter()
        .find(|(id, ..)| *id == integ.id)
        .unwrap_or_else(|| panic!("no health item for the integration: {items:?}"));
    assert!(pass, "{evidence:?}");
    assert_eq!(evidence.verdict, HealthVerdict::Pass);
    assert_eq!(evidence.base_sha, start);
    assert_eq!(Some(&evidence.head_sha), head.as_ref());
    assert_ne!(evidence.head_sha, start);
}

/// 修復の材料の読み（`task_ops::changes` の `diff --numstat --no-renames <分岐点>`）を止める gate を入れる。
fn install_facts_gate(repo: &Path) {
    let base = git_out(repo, &["rev-parse", "main"]).trim().to_string();
    GATE.get_or_init(|| GitGate::install(&format!("diff --numstat --no-renames {base}")));
}

/// (2) 統合の修復: 統合後の health の不合格の修復の材料の git が返らない間も tick は返り、repair WU を作らない。返った後は
/// 今までと同じ repair WU（統合の HEAD の diff_stat を載せた objective）を作り、修復の後に統合を終える。
#[tokio::test]
async fn phase_input_offtick_check_repair_tick_returns_while_facts_read_blocks() {
    let repo = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (task, adapter) = scenario(repo.path(), &store, false, Some(1));
    let mut d = parallel_dispatcher(store.clone(), adapter, root.path(), 3, 3, 3);
    install_facts_gate(repo.path());
    d.test_hooks.before_integration_start = Some(arm_at_integration_start);

    tick_until_blocked(&mut d, "the integration repair facts").await;
    assert_nothing_happens(&mut d, &store, task.id, "the integration repair facts read");

    gate().release(8);
    run_until_idle(&mut d, 800).await;
    let objective = repair_objective(&store, task.id);
    assert!(
        objective
            .contains("\n## git diff --stat\n2 files changed, 2 insertions(+), 0 deletions(-)\n"),
        "{objective}"
    );
    let events = events_of(&store, task.id);
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, Event::RepairScheduled { class, .. } if class == "health:deps.violation"))
            .count(),
        1
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::PhaseIntegrated { .. })),
        "the integration finished after the repair"
    );
}

/// (3) 材料を待つ間に統合の HEAD が進んだ（作業ツリーに commit が足された）: objective の diff_stat は検査の時点（2 files）
/// ではなく、読んだ時点の HEAD（3 files）の値になる。
#[tokio::test]
async fn phase_input_offtick_head_advance_while_facts_read_blocks_uses_the_new_head() {
    let repo = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (task, adapter) = scenario(repo.path(), &store, false, Some(1));
    let mut d = parallel_dispatcher(store.clone(), adapter, root.path(), 3, 3, 3);
    install_facts_gate(repo.path());
    d.test_hooks.before_integration_start = Some(arm_at_integration_start);

    tick_until_blocked(&mut d, "the integration repair facts").await;
    let stored = store.get(task.id).unwrap().unwrap();
    let worktree = d
        .task_workspaces_for(&stored)
        .and_then(|ws| ws.repos.into_iter().find(|r| r.is_git()))
        .expect("task worktree")
        .dir;
    std::fs::write(worktree.join("c.txt"), "c\n").unwrap();
    git_out(&worktree, &["add", "c.txt"]);
    git_out(
        &worktree,
        &["commit", "-q", "-m", "advance the integration head"],
    );
    assert_nothing_happens(&mut d, &store, task.id, "the integration repair facts read");

    gate().release(8);
    run_until_idle(&mut d, 800).await;
    let objective = repair_objective(&store, task.id);
    assert!(
        objective
            .contains("\n## git diff --stat\n3 files changed, 3 insertions(+), 0 deletions(-)\n"),
        "{objective}"
    );
    assert!(
        !objective.contains("2 files changed"),
        "the diff_stat of the HEAD before the wait was used: {objective}"
    );
}
