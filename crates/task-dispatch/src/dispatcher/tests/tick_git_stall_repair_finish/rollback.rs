//! ADR 2026-12-13-tick-git-nfs-stall §27: 統合の repair の打ち切りの巻き戻し（`rollback_integration_repair`）を tick の外の worker で
//! 走らせ、巻き戻し待ちを DB（`Event::IntegrationRepairRollbackPending`）に置く。
//!
//! 守る不変条件:
//! - 打ち切りが決まった run の確定の tick は巻き戻しの git を起こさない（返らなくても tick は進む）。打ち切りの記録
//!   （`IntegrationRepairExhausted`）・`WorkerFinished`・WU と task の遷移は巻き戻しの答えの後に書く。待つ間 WU は `running`、run は
//!   手元にある。
//! - 巻き戻し待ちは DB に残り、daemon が入れ替わっても（巻き戻しの前・巻き戻した後で答えを書く前）、次の daemon の孤児の回収
//!   （`finalise_from_result_json`）が印を見て巻き戻しからやり直す。巻き戻した作業ツリーを読まない（読めば repair の前の commit の
//!   clean な tree を「信じてよい結果」と判定し、打ち切りが消える）。
//!
//! §22・§25 の試験は確定の tick が巻き戻しを走らせる前提（巻き戻しの git を止めると tick が止まる、またはその tick が記録する）で、
//! `target_sync.rs` の `integration_repair_exhausted_*` は試験の既定（その場で待つ）の経路しか通らないので、どれも検出できない。
//! - 作業ツリーに書く巻き戻しは作業ツリーの lock を持つ 1 本だけ（入れ替えの前の daemon の worker と次の daemon の worker が重ならない）。
//!
//! 偽の git（`GitGate`）は gate が開くまで返らないので、成否は時刻に依らない。
use super::*;
use crate::repair_finish::Stage;

/// 記録された巻き戻し待ちの印（run id と理由）。
fn rollback_marks(
    store: &Arc<SqliteStore>,
    task: &Task,
) -> Vec<(String, task_core::IntegrationRepairExhaustReason)> {
    store
        .events_for(task.id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::IntegrationRepairRollbackPending { run_id, reason, .. } => {
                Some((run_id, reason))
            }
            _ => None,
        })
        .collect()
}

fn exhaust_reasons(
    store: &Arc<SqliteStore>,
    task: &Task,
) -> Vec<task_core::IntegrationRepairExhaustReason> {
    store
        .events_for(task.id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::IntegrationRepairExhausted { reason, .. } => Some(reason),
            _ => None,
        })
        .collect()
}

/// 結果を信じられない repair の run（作業ツリーが repair の前の commit を含まない）を、巻き戻しの `reset --hard` が止まるまで進める。
/// 戻り値は `(repo, ws, store, task, dispatcher, worktree, before, run_id, gate)`。
async fn untrusted_run_waiting_for_rollback() -> (
    tempfile::TempDir,
    tempfile::TempDir,
    Arc<SqliteStore>,
    Task,
    Dispatcher,
    std::path::PathBuf,
    String,
    String,
    GitGate,
) {
    let (repo, ws, store, task, mut d, wt, before, _) = exhausted_fixture(done_adapter());
    git_out(&wt, &["reset", "--hard", "HEAD~1"]);
    d.test_hooks.git_off_tick = true;
    let gate = GitGate::install(&format!("reset --hard {before}"));
    gate.arm();
    tick_until_blocked(&mut d, &gate, &store, &task, 1).await;
    let run_id = repair_unit(&store, &task)
        .last_run_id
        .expect("the repair run started");
    (repo, ws, store, task, d, wt, before, run_id, gate)
}

/// 孤児の回収が `result.json` から確定するための、run の終わりの `result.json`（done）。
fn write_done_result(d: &Dispatcher, task: &Task, run_id: &str) {
    let run_dir = d
        .task_dir(task)
        .expect("task dir")
        .join("runs")
        .join(run_id);
    std::fs::create_dir_all(&run_dir).unwrap();
    std::fs::write(
        run_dir.join("result.json"),
        r#"{"type":"done","summary":"ok","evidence":[]}"#,
    )
    .unwrap();
}

/// 入れ替わった daemon（同じ store と作業場所の新しい dispatcher。手元の worker・答え・run の表は持たない）。
fn replacement(store: &Arc<SqliteStore>, ws: &tempfile::TempDir) -> Dispatcher {
    let mut d = worktree_dispatcher(store.clone(), done_adapter(), ws.path(), None);
    d.test_hooks.repair_git_limits = Some(crate::dispatcher::test_hooks::REPAIR_GIT_NEVER_CUT);
    d.test_hooks.git_off_tick = true;
    d
}

/// 確定の tick は巻き戻しの git を起こさずに巻き戻し待ちの印だけを残して返る。待つ間は WU が `running`・task が `running` で、
/// 打ち切りの記録・`WorkerFinished` は無い。巻き戻しの答えの後の確定が、今までと同じ記録（巻き戻した `before` で fallback、理由は
/// `result_untrusted`）と遷移を 1 回書く。直す前の code では確定の tick が `reset --hard` を待ち、見張りが gate を開けて
/// 「tick は git を待たない」の assert で落ちる。
#[tokio::test]
async fn tick_git_stall_repair_finish_rollback_runs_off_the_tick_and_records_after_the_answer() {
    let (_repo, _ws, store, task, mut d, wt, before, run_id, gate) =
        untrusted_run_waiting_for_rollback().await;
    assert_eq!(
        rollback_marks(&store, &task),
        vec![(
            run_id.clone(),
            task_core::IntegrationRepairExhaustReason::ResultUntrusted
        )],
        "巻き戻し待ちは DB に残る"
    );
    assert!(exhaustions(&store, &task).is_empty());
    assert_eq!(finished_runs(&store, &task, &run_id), 0);
    assert_eq!(
        repair_unit(&store, &task).status,
        task_core::WorkUnitStatus::Running
    );
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Running);
    assert!(holds_run_or_check(&d.supervisor, &d.coord, &run_id));
    assert!(d.holds_task_in_hand(task.id));
    assert!(d.in_flight() > 0, "巻き戻しの間は in_flight に数える");
    assert!(!tick_waited_longer_than(&mut d, &gate, OUTLAST));
    assert!(exhaustions(&store, &task).is_empty());

    gate.release(1);
    tick_until(&mut d, &gate, &store, &task, || {
        !exhaustions(&store, &task).is_empty()
    })
    .await;
    assert_eq!(
        exhaustions(&store, &task),
        vec![(true, Some(before.clone()))]
    );
    assert_eq!(
        exhaust_reasons(&store, &task),
        vec![task_core::IntegrationRepairExhaustReason::ResultUntrusted]
    );
    assert_eq!(finished_runs(&store, &task, &run_id), 1);
    assert_eq!(git_out(&wt, &["rev-parse", "HEAD"]), before);
    assert_ne!(
        repair_unit(&store, &task).status,
        task_core::WorkUnitStatus::Running
    );
    assert_ne!(store.get(task.id).unwrap().unwrap().status, Status::Running);
    assert_eq!(rollback_marks(&store, &task).len(), 1);
    assert!(!holds_run_or_check(&d.supervisor, &d.coord, &run_id));
    assert_eq!(store.get(task.id).unwrap().unwrap().attempts, task.attempts);
}

/// 作業ツリー `wt` の lock（巻き戻しの持ち主。`<task_dir>/.repair-rollback-<作業ツリーの dir の名>.lock`）を誰かが持っているか。
fn worktree_lock_held(d: &Dispatcher, task: &Task, wt: &std::path::Path) -> bool {
    let name = wt.file_name().expect("worktree name").to_string_lossy();
    let lock = d
        .task_dir(task)
        .expect("task dir")
        .join(format!(".repair-rollback-{name}.lock"));
    std::fs::File::open(&lock).is_ok_and(|file| {
        nix::fcntl::Flock::lock(file, nix::fcntl::FlockArg::LockExclusiveNonblock).is_err()
    })
}

/// 前の daemon の巻き戻しの worker が作業ツリーの lock を持つ間に、次の daemon の巻き戻しが git を起こさないことを見る tick の数。
const HOLD_ROUNDS: usize = 20;

/// 巻き戻しの前に daemon が入れ替わる: 次の daemon の孤児の回収（`result.json` からの確定）は印を見て作業ツリーを読まずに巻き戻しから
/// やり直す。前の daemon の巻き戻しの worker（process の後も残りうる git を待つ）が作業ツリーの lock を持つ間、次の daemon の巻き戻しは
/// git を起こさない（同じ作業ツリーに 2 本の巻き戻しが同時に書かない。重なると片方の `reset --hard` が `index.lock` で落ち、打ち切りが
/// 人の確認 `(false, None)` に変わる）。前の git が返って lock が外れた後に次の daemon が巻き戻し、打ち切りを今までと同じ中身で 1 回記録する。
/// 直す前の code（lock なし）では次の daemon の `reset --hard` が前の git と並んで止まり、`gate.blocked()` が 2 になって落ちる。
#[tokio::test]
async fn tick_git_stall_repair_finish_rollback_wait_survives_a_replacement_before_the_rollback() {
    let (_repo, ws, store, task, d, wt, before, run_id, gate) =
        untrusted_run_waiting_for_rollback().await;
    write_done_result(&d, &task, &run_id);
    drop(d);
    let mut d2 = replacement(&store, &ws);
    let task_now = store.get(task.id).unwrap().unwrap();
    assert!(
        d2.finalise_from_result_json(&task_now, &run_id),
        "印のある run は孤児の回収が result.json から拾う"
    );
    assert!(
        worktree_lock_held(&d2, &task, &wt),
        "前の daemon の巻き戻しが作業ツリーの lock を持つ"
    );
    for _ in 0..HOLD_ROUNDS {
        assert!(!tick_waited_longer_than(&mut d2, &gate, OUTLAST));
        assert_eq!(
            gate.blocked(),
            1,
            "前の巻き戻しが lock を持つ間、次の daemon の巻き戻しは git を起こさない"
        );
        assert!(
            exhaustions(&store, &task).is_empty(),
            "巻き戻しの答えまで記録しない"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(d2.holds_task_in_hand(task.id) && d2.in_flight() > 0);
    gate.release(1);
    tick_until_blocked(&mut d2, &gate, &store, &task, 2).await;
    assert_eq!(
        git_out(&wt, &["rev-parse", "HEAD"]),
        before,
        "次の daemon の巻き戻しは前の巻き戻しが終わってから git を起こす"
    );
    assert!(exhaustions(&store, &task).is_empty());
    gate.release(1);
    tick_until(&mut d2, &gate, &store, &task, || {
        !exhaustions(&store, &task).is_empty()
    })
    .await;
    assert_eq!(
        exhaustions(&store, &task),
        vec![(true, Some(before.clone()))]
    );
    assert_eq!(
        exhaust_reasons(&store, &task),
        vec![task_core::IntegrationRepairExhaustReason::ResultUntrusted]
    );
    assert_eq!(finished_runs(&store, &task, &run_id), 1);
    assert_eq!(git_out(&wt, &["rev-parse", "HEAD"]), before);
    assert_eq!(rollback_marks(&store, &task).len(), 1, "印を足さない");
}

/// 巻き戻した後・答えを書く前に daemon が入れ替わる: 作業ツリーは repair の前の commit の clean な tree（読めば「信じてよい結果」）。
/// 次の daemon の孤児の回収は印を見て作業ツリーを読まず、結果を信じずに巻き戻しからやり直し（同じ commit への巻き戻しは成功する）、
/// 打ち切りを今までと同じ中身で 1 回記録する（打ち切りが消えて review へ進まない）。
#[tokio::test]
async fn tick_git_stall_repair_finish_rollback_wait_survives_a_replacement_after_the_rollback() {
    let (_repo, ws, store, task, mut d, wt, before, run_id, gate) =
        untrusted_run_waiting_for_rollback().await;
    gate.release(1);
    // 前の daemon の巻き戻しの worker が答えを置く（送り直した確定は tick を回さないので処理されない）。出来事待ち。
    for _ in 0..ROUNDS {
        if d.coord
            .processes_mut()
            .repair_finish()
            .ready(&run_id, Stage::Rollback)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        d.coord
            .processes_mut()
            .repair_finish()
            .ready(&run_id, Stage::Rollback)
    );
    assert_eq!(git_out(&wt, &["rev-parse", "HEAD"]), before);
    assert!(exhaustions(&store, &task).is_empty());
    write_done_result(&d, &task, &run_id);
    drop(d);

    let mut d2 = replacement(&store, &ws);
    let task_now = store.get(task.id).unwrap().unwrap();
    assert!(d2.finalise_from_result_json(&task_now, &run_id));
    tick_until_blocked(&mut d2, &gate, &store, &task, 2).await;
    gate.release(1);
    tick_until(&mut d2, &gate, &store, &task, || {
        !exhaustions(&store, &task).is_empty()
    })
    .await;
    assert_eq!(
        exhaustions(&store, &task),
        vec![(true, Some(before.clone()))],
        "巻き戻した tree を信じてよい結果と読まない"
    );
    assert_eq!(
        exhaust_reasons(&store, &task),
        vec![task_core::IntegrationRepairExhaustReason::ResultUntrusted]
    );
    assert_eq!(finished_runs(&store, &task, &run_id), 1);
    assert_eq!(git_out(&wt, &["rev-parse", "HEAD"]), before);
    assert!(
        !store
            .events_for(task.id)
            .unwrap()
            .iter()
            .any(|(_, e)| matches!(e, Event::IntegrationRepairResolved { .. })),
        "巻き戻した tree で repair を解消済みにしない"
    );
}
