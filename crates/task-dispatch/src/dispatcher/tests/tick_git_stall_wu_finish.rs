//! ADR 2026-12-13-tick-git-nfs-stall §30: WU の run の完了処理の git（WU の作業ツリーの commit、古い結果の commit の取り消し、WU の検査の
//! 前の範囲の基点の読み、run と WU の write-set の読み）が返らない間も `Dispatcher::tick` が返る（tick loop の次の `Supervisor::step` が
//! heartbeat を打てる）ことを、FIFO で止める偽の git（[`GitGate`]）で決定的に確かめる。止まった git の印（`GitGate::blocked`）で待ち、
//! 実時間の sleep に成否を頼らない（間の sleep は worker の thread に順番を回すだけ）。
//!
//! 守る不変条件: tick の thread はこれらの git の終わりを待たない。git が返った後の tick が今までと同じ記録（`WorkUnitCommitted`・
//! `head_commit`・write-set の行）と遷移（WU の done・task の done）を書く。commit の後・記録の前の daemon の入れ替えでは成果を失わず
//! 二重に commit せず、入れ替えの後に止めた run では前の daemon の commit を取り消す（控えの基点まで戻す）。待つ間の取り消しでは作った
//! commit を残さない（待つ間の決定の止めは `tree_decisions/needed_before_hold_settle_race.rs`）。どの経路でも commit の前の HEAD の控えは
//! run の終わりの扱いが決まった後に消える。既存の WU の試験（`work_units.rs`・`write_set_record.rs`）は速い local の git を使い、git を止めず、
//! daemon を入れ替えないので検出できない。
use super::tick_git_stall_cleanup::{GitGate, tick_waited_for_git};
use super::tree_decisions::needed_before_hold_settle_race::commit_decision;
use super::*;
use crate::repair_finish::Stage;

/// daemon の固定の作者で起こす git（`integration` の git）の引数の頭。
const AUTHOR: &str = "-c core.quotePath=false -c user.name=celeris -c user.email=celeris@localhost -c commit.gpgsign=false -c core.hooksPath=/dev/null";

/// 出来事待ちの回数の上限（間の 10 ms と合わせて数分。nextest が止める前に状態を添えて落とすための保険）。
const ROUNDS: usize = 12_000;

/// tick を回し（各 tick が git を待てば落とす）、止まった git が `n` 本になったら返す。
async fn tick_until_blocked(d: &mut Dispatcher, gate: &GitGate, n: usize) {
    for round in 0..ROUNDS {
        assert!(
            !tick_waited_for_git(d, gate),
            "round {round}: the tick waited for a blocked git: {:?}",
            gate.blocked_args()
        );
        if gate.blocked() >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("git never blocked {n} times: {:?}", gate.blocked_args());
}

/// tick を回し、止まった git は「止まったまま 1 回 tick が返った」後に通す。`done` が真になったら返す。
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

/// WU a（段 build、a.txt を書く）1 つの v2 の計画の task と、git を tick の外で待つ dispatcher。
fn wu_finish_fixture(
    checks: Vec<task_core::WorkUnitCheck>,
    delay: Duration,
    project: bool,
) -> (
    tempfile::TempDir,
    tempfile::TempDir,
    Arc<SqliteStore>,
    Task,
    Arc<ParallelWuAdapter>,
    Dispatcher,
) {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut task = parallel_task(repo.path(), "test -f a.txt");
    if project {
        // 案件の Git repo を選んだ task（run の開始 HEAD を固定し、write-set を git から読む。`write_set_record.rs` と同じ形）。
        let (project, repos) = project_with_repos(&store, &[("code", repo.path(), RepoKind::Git)]);
        task.project_id = Some(project);
        task.repos = repos.iter().map(RepoRef::of).collect();
    }
    store.insert(&task).unwrap();
    let mut a = v2_wu("a", "build", &[]);
    a.checks = checks;
    adopt_v2_plan(&store, task.id, &["build"], vec![a]);
    let adapter = Arc::new(ParallelWuAdapter::new(delay).with_file("a", "a.txt", "a"));
    let mut d = parallel_dispatcher(store.clone(), adapter.clone(), root.path(), 2, 2, 2);
    d.test_hooks.git_off_tick = true;
    wait_for_repo_facts(&d.repo_facts, || d.try_task_workspaces_for(&task));
    (repo, root, store, task, adapter, d)
}

fn unit_a(store: &SqliteStore, task: &Task) -> task_core::WorkUnitRow {
    let units = store.work_units_for(task.id).unwrap();
    units.into_iter().find(|u| u.key == "a").expect("unit a")
}

fn committed_events(store: &SqliteStore, task: &Task) -> Vec<String> {
    store
        .events_for(task.id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkUnitCommitted { key, commit, .. } if key == "a" => Some(commit),
            _ => None,
        })
        .collect()
}

/// WU a のブランチの daemon の commit（`wu/a: …`）の数と、ブランチの HEAD。
fn daemon_commits(repo: &std::path::Path, task: &Task) -> (usize, String) {
    let branch = format!("celeris-wu/{}/a", task.id);
    let n = git_out(repo, &["log", "--format=%an|%s", &branch])
        .lines()
        .filter(|l| l.starts_with("celeris|wu/a: "))
        .count();
    (n, git_out(repo, &["rev-parse", &branch]))
}

/// WU a の作業ツリー（`<task_dir>/wu/a/repos/<repo>`）。
fn wu_tree_a(d: &Dispatcher, task: &Task) -> std::path::PathBuf {
    let trees = d
        .task_dir(task)
        .expect("task dir")
        .join("wu")
        .join("a")
        .join("repos");
    let first = std::fs::read_dir(&trees)
        .unwrap()
        .next()
        .expect("a's repo tree");
    first.unwrap().path()
}

/// 止めた `add -A`（1 本目）を通し、a の commit の答えが置かれるまで待ってから（送り直した確定は処理しない）、`result.json` を置いて
/// dispatcher を捨てる（commit の後・記録の前の daemon の入れ替え）。`(run id, 控え, a の作業ツリー, commit の前の HEAD)` を返す。
async fn commit_then_replace(
    mut d: Dispatcher,
    gate: &GitGate,
    store: &SqliteStore,
    task: &Task,
) -> (String, std::path::PathBuf, std::path::PathBuf, String) {
    let run_id = unit_a(store, task).last_run_id.expect("a's run");
    let task_dir = d.task_dir(task).expect("task dir");
    let record = crate::wu_finish_git::record_path(&task_dir, &run_id);
    let tree = wu_tree_a(&d, task);
    let before = git_out(&tree, &["rev-parse", "HEAD"]);
    gate.release(1);
    let ready = |d: &mut Dispatcher| {
        let finish = d.coord.processes_mut().repair_finish();
        finish.ready(&run_id, Stage::Commit)
    };
    for _ in 0..ROUNDS {
        if ready(&mut d) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(ready(&mut d), "the commit answer never arrived");
    assert_eq!(daemon_commits(&tree, task).0, 1);
    assert!(
        record.is_file(),
        "commit の前の HEAD の控えは入れ替えの後も残る"
    );
    let run_dir = task_dir.join("runs").join(&run_id);
    std::fs::create_dir_all(&run_dir).unwrap();
    let done = r#"{"type":"done","summary":"ok","evidence":[]}"#;
    std::fs::write(run_dir.join("result.json"), done).unwrap();
    drop(d);
    (run_id, record, tree, before)
}

/// 次の daemon（同じ store・作業場所の新しい dispatcher。git は tick の外で待つ）。
fn next_daemon(
    store: &Arc<SqliteStore>,
    adapter: Arc<ParallelWuAdapter>,
    root: &std::path::Path,
    task: &Task,
) -> Dispatcher {
    let mut d = parallel_dispatcher(store.clone(), adapter, root, 2, 2, 2);
    d.test_hooks.git_off_tick = true;
    wait_for_repo_facts(&d.repo_facts, || d.try_task_workspaces_for(task));
    d
}

/// WU の作業ツリーの commit（`add -A`）と write-set の読み（`diff --name-only`）が返らない間も tick は返る。commit を待つ間は何も
/// 書かず（WU は `running`、`WorkUnitCommitted` は無い）、run は手元にある（孤児の回収・lease の照合が拾わない、drain が待つ）。
/// commit の答えの後の確定が今までと同じ `WorkUnitCommitted`・`head_commit` で WU を done にし、write-set の行は記録の後の worker の
/// git が返ってから今までと同じ中身（a.txt、`complete`）で残る。直す前の code では確定の tick が `add -A` と `diff` を待ち、見張りが
/// gate を開けて「tick は git を待たない」の assert で落ちる。
#[tokio::test]
async fn tick_git_stall_wu_finish_commit_and_write_set_run_off_the_tick() {
    let (repo, _root, store, task, _adapter, mut d) =
        wu_finish_fixture(Vec::new(), Duration::from_millis(20), true);
    let gate = GitGate::install(&format!(
        "{AUTHOR} add -A \"*|*\" diff --name-only -z --no-renames"
    ));
    gate.arm();

    tick_until_blocked(&mut d, &gate, 1).await;
    assert!(
        gate.blocked_args()[0].contains("add -A"),
        "the first blocked git is the work unit commit: {:?}",
        gate.blocked_args()
    );
    let run_id = unit_a(&store, &task).last_run_id.expect("a's run");
    for _ in 0..3 {
        assert!(!tick_waited_for_git(&mut d, &gate));
        let a = unit_a(&store, &task);
        assert_eq!(a.status, task_core::WorkUnitStatus::Running);
        assert!(committed_events(&store, &task).is_empty());
        assert!(
            crate::dispatcher::ownerless_runs::holds_run_or_check(&d.supervisor, &d.coord, &run_id)
                && d.holds_task_in_hand(task.id)
                && d.in_flight() > 0,
            "commit を待つ間も run は手元にある"
        );
    }

    gate.release(1);
    tick_until_blocked(&mut d, &gate, 2).await;
    let a = unit_a(&store, &task);
    let (n, head) = daemon_commits(repo.path(), &task);
    assert_eq!(a.status, task_core::WorkUnitStatus::Done, "{a:?}");
    assert_eq!(n, 1);
    assert_eq!(committed_events(&store, &task), vec![head.clone()]);
    assert_eq!(a.head_commit.as_deref(), Some(head.as_str()));
    assert!(
        store.run_write_sets(&run_id).unwrap().is_empty(),
        "write-set の git が返るまで行は無い"
    );
    assert!(d.in_flight() > 0, "記録の後の worker も drain が待つ");

    // 残りの write-set の git（WU の最終 snapshot の読み）は止めずに通す（disarm の後は新しく止まらない）。
    gate.disarm();
    gate.release(4);
    d.coord.processes_mut().wu_finish_git().settle();
    let runs = store.run_write_sets(&run_id).unwrap();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0].paths, vec!["a.txt".to_string()]);
    assert_eq!(
        runs[0].status,
        task_core::write_set::WriteSetStatus::Complete
    );
    let units = store.work_unit_write_sets(&a.id).unwrap();
    assert_eq!(units.len(), 1, "WU の最終 snapshot の行も残る: {units:?}");

    let done = run_until_state(&mut d, || {
        store.get(task.id).unwrap().unwrap().status == Status::Done
    })
    .await;
    assert!(done, "{:?}", store.get(task.id).unwrap());
    assert_eq!(daemon_commits(repo.path(), &task).0, 1, "commit は 1 つ");
}

/// commit の後・記録の前に daemon が入れ替わる（commit の worker は答えを置いたが、送り直した確定は処理されない）。次の daemon の
/// 孤児の回収（`result.json` からの確定）は commit をやり直すが、前の daemon の commit の前の HEAD の控えを基点にし、`commit_all` は
/// 既に commit 済みの変更に commit を作らない。記録は前の daemon の commit を `head_commit`・`WorkUnitCommitted` に 1 回書き（成果を
/// 失わない）、ブランチの daemon の commit は 1 つ（二重にならない）。控えは記録の後に消える。
#[tokio::test]
async fn tick_git_stall_wu_finish_commit_survives_a_replacement_before_the_record() {
    let (repo, root, store, task, adapter, mut d) =
        wu_finish_fixture(Vec::new(), Duration::from_millis(20), false);
    let gate = GitGate::install(&format!("{AUTHOR} add -A"));
    gate.arm();
    tick_until_blocked(&mut d, &gate, 1).await;
    let (run_id, record, _tree, before) = commit_then_replace(d, &gate, &store, &task).await;

    let mut d2 = next_daemon(&store, adapter, root.path(), &task);
    let task_now = store.get(task.id).unwrap().unwrap();
    assert!(d2.finalise_from_result_json(&task_now, &run_id));
    let mut released = 1;
    let s = store.clone();
    drive_releasing(&mut d2, &gate, &mut released, || {
        unit_a(&s, &task).status == task_core::WorkUnitStatus::Done
    })
    .await;
    gate.disarm();
    gate.release(gate.blocked() - released + 4);
    d2.coord.processes_mut().wu_finish_git().settle();
    let (n, head) = daemon_commits(repo.path(), &task);
    assert_eq!(n, 1, "前の daemon の commit を二重にしない");
    assert_ne!(head, before);
    assert_eq!(committed_events(&store, &task), vec![head.clone()]);
    assert_eq!(
        unit_a(&store, &task).head_commit.as_deref(),
        Some(head.as_str())
    );
    assert!(!record.exists(), "記録の後に控えを消す");
}

/// commit の後・記録の前に daemon が入れ替わり、その間に a を指す決定 w が commit される（入れ替えの後に止める）。次の daemon の孤児の
/// 回収（`result.json` からの確定）は commit をやり直すが、`commit_all` は新しい commit を作らず、控え（前の daemon の commit の前の HEAD）を
/// 基点にする。確定は a を `blocked(decision)` にして `WorkUnitCommitted`・`head_commit` を書かず、記録の後の worker が前の daemon の commit を
/// 取り消す（取り消すはずの commit を採らない）。変更は作業ツリーに未 commit で残り（成果を失わない）、控えは消える。答えると a は走り直して
/// done になり、commit は 1 つ。控えを読まない形（次の daemon が今の HEAD〈前の daemon の commit〉を基点に控え直す）では、前の daemon の
/// commit が WU のブランチに残って落ちる。既存の入れ替えの試験（上）は done になる経路だけで、控えの有無で結果が変わらない。
#[tokio::test]
async fn tick_git_stall_wu_finish_hold_after_a_replacement_undoes_the_earlier_commit() {
    let (repo, root, store, task, adapter, mut d) =
        wu_finish_fixture(Vec::new(), Duration::from_millis(20), false);
    let head_commit_before = unit_a(&store, &task).head_commit;
    let gate = GitGate::install(&format!("{AUTHOR} add -A"));
    gate.arm();
    tick_until_blocked(&mut d, &gate, 1).await;
    let (run_id, record, tree, before) = commit_then_replace(d, &gate, &store, &task).await;
    assert_ne!(git_out(&tree, &["rev-parse", "HEAD"]), before);
    commit_decision(&store, task.id, "w", &["a"]);

    let mut d2 = next_daemon(&store, adapter, root.path(), &task);
    let task_now = store.get(task.id).unwrap().unwrap();
    assert!(d2.finalise_from_result_json(&task_now, &run_id));
    let mut released = 1;
    let s = store.clone();
    drive_releasing(&mut d2, &gate, &mut released, || {
        let a = unit_a(&s, &task);
        a.status == task_core::WorkUnitStatus::Blocked
            && a.blocked_reason == Some(task_core::WorkUnitBlockedReason::Decision)
    })
    .await;
    gate.disarm();
    gate.release(gate.blocked() - released + 4);
    d2.coord.processes_mut().wu_finish_git().settle();
    assert_eq!(
        git_out(&tree, &["rev-parse", "HEAD"]),
        before,
        "前の daemon の commit を取り消す"
    );
    assert_eq!(daemon_commits(repo.path(), &task).0, 0);
    assert_eq!(
        git_out(&tree, &["status", "--porcelain"]),
        "?? a.txt",
        "変更は作業ツリーに未 commit で残る"
    );
    assert!(committed_events(&store, &task).is_empty());
    assert_eq!(unit_a(&store, &task).head_commit, head_commit_before);
    assert!(!record.exists(), "止めた run の控えも消す");

    let w = store
        .decisions_list(Some(task.id))
        .unwrap()
        .into_iter()
        .rfind(|r| r.key == "w")
        .expect("decision w");
    let now = OffsetDateTime::now_utc();
    task_ops::decision::answer(store.as_ref(), &w.id, Some("manual"), None, "human", now).unwrap();
    let done = run_until_state(&mut d2, || {
        store.get(task.id).unwrap().unwrap().status == Status::Done
    })
    .await;
    assert!(done, "{:?}", store.get(task.id).unwrap());
    d2.coord.processes_mut().wu_finish_git().settle();
    let (n, head) = daemon_commits(repo.path(), &task);
    assert_eq!(n, 1, "答えの後の run の commit は 1 つ");
    assert_eq!(committed_events(&store, &task), vec![head]);
}

/// commit を待つ間に task が取り消される。commit の答えの後の確定は古い結果として捨て、作った commit を記録の後の worker が取り消す
/// （その `reset --mixed` が返らない間も tick は返る）。WU のブランチに daemon の commit は残らず（取り消すはずの commit を採らない）、
/// 変更は作業ツリーに未 commit で残る（成果は失わない）。`WorkUnitCommitted` は書かない。
#[tokio::test]
async fn tick_git_stall_wu_finish_cancel_during_the_commit_wait_keeps_no_commit() {
    let (repo, _root, store, task, _adapter, mut d) =
        wu_finish_fixture(Vec::new(), Duration::from_millis(20), false);
    let gate = GitGate::install(&format!(
        "{AUTHOR} add -A \"*|*\" {AUTHOR} reset --mixed -q"
    ));
    gate.arm();
    tick_until_blocked(&mut d, &gate, 1).await;
    let (n0, head0) = daemon_commits(repo.path(), &task);
    assert_eq!(n0, 0);
    let run_id = unit_a(&store, &task).last_run_id.expect("a's run");
    store
        .apply_transition(task.id, Trigger::Cancel, None)
        .unwrap();
    gate.release(1);
    tick_until_blocked(&mut d, &gate, 2).await;
    assert!(
        gate.blocked_args()
            .iter()
            .any(|a| a.contains("reset --mixed")),
        "{:?}",
        gate.blocked_args()
    );
    assert_eq!(
        daemon_commits(repo.path(), &task).0,
        1,
        "取り消しの git が返るまで commit は残る"
    );
    assert!(!tick_waited_for_git(&mut d, &gate));
    gate.release(1);
    d.coord.processes_mut().wu_finish_git().settle();
    let (n, head) = daemon_commits(repo.path(), &task);
    assert_eq!(n, 0, "取り消した task の commit を残さない");
    assert_eq!(head, head0);
    let record = crate::wu_finish_git::record_path(&d.task_dir(&task).expect("task dir"), &run_id);
    assert!(!record.exists(), "古い結果として捨てた run の控えも消す");
    assert!(committed_events(&store, &task).is_empty());
    assert_ne!(
        unit_a(&store, &task).status,
        task_core::WorkUnitStatus::Done
    );
    let tree = d
        .task_dir(&task)
        .expect("task dir")
        .join("wu")
        .join("a")
        .join("repos");
    let tree = std::fs::read_dir(&tree)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(
        git_out(&tree, &["status", "--porcelain"]),
        "?? a.txt",
        "変更は作業ツリーに未 commit で残る"
    );
}

/// WU の検査の前の範囲の基点の読み（`scope_env` の `rev-parse --is-inside-work-tree` ほか）が返らない間も tick は返る。検査は始まらず
/// （`WorkUnitCheckStarted` は無い）、run は検査の entry として手元にある。git が返った後に検査が走り、WU と task は done になる。直す前の
/// code では run の終わりの tick が範囲の基点の読みを待ち、見張りが gate を開けて落ちる。
#[tokio::test]
async fn tick_git_stall_wu_finish_check_base_read_runs_off_the_tick() {
    let checks = vec![task_core::WorkUnitCheck {
        cmd: "test -f a.txt".into(),
        expect_exit: 0,
        scope: false,
    }];
    let (_repo, _root, store, task, _adapter, mut d) =
        wu_finish_fixture(checks, Duration::from_millis(300), false);
    let gate = GitGate::install("rev-parse --is-inside-work-tree");
    // WU の run が始まるまで（用意の範囲の基点の読みは同じ git を使うので、その後に止め始める）。
    let s = store.clone();
    assert!(
        run_until_state(&mut d, || unit_a(&s, &task).runs == 1
            && unit_a(&s, &task).status == task_core::WorkUnitStatus::Running)
        .await
    );
    gate.arm();
    tick_until_blocked(&mut d, &gate, 1).await;
    let started = |store: &SqliteStore| {
        store
            .events_for(task.id)
            .unwrap()
            .iter()
            .any(|(_, e)| matches!(e, Event::WorkUnitCheckStarted { .. }))
    };
    for _ in 0..3 {
        assert!(!tick_waited_for_git(&mut d, &gate));
        assert!(!started(&store), "範囲の基点が揃うまで検査は始まらない");
        assert_eq!(
            unit_a(&store, &task).status,
            task_core::WorkUnitStatus::Running
        );
        assert!(
            d.coord.processes().has_checks(),
            "run は検査の entry として手元にある"
        );
    }
    gate.disarm();
    gate.release(gate.blocked());
    let done = run_until_state(&mut d, || {
        store.get(task.id).unwrap().unwrap().status == Status::Done
    })
    .await;
    assert!(done, "{:?}", store.get(task.id).unwrap());
    assert!(started(&store));
}
