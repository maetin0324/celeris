//! ADR 2026-12-13-tick-git-nfs-stall §22: 統合の repair の WU の run の完了処理が読む作業ツリーの git（結果の信頼の
//! `merge-base --is-ancestor` など）が返らない間も `Dispatcher::tick` が返る（tick loop の次の `Supervisor::step` が heartbeat を
//! 打てる）ことを、FIFO で止める偽の git（[`GitGate`]）で決定的に確かめる。
//!
//! 守る不変条件: tick の thread は repair の完了処理の読みの git の終わりを待たない。読みが揃うまで run の終わりは確定せず
//! （WU は running、`IntegrationRepairExhausted`・`WorkerFinished` は無い）、揃った後の tick が今までと同じ判定で確定する。
//! 既存の打ち切りの試験（`target_sync.rs` の `integration_repair_exhausted_*`）は速い local の git を使い、git を止めないので
//! 検出できない。
use super::super::ownerless_runs::holds_run_or_check;
use super::target_sync::exhausted_fixture;
use super::tick_git_stall_cleanup::{GitGate, tick_waited_longer_than};
use super::*;

/// §25: 完了処理の git の上限と、上限に達した git の失敗の扱い。
mod limits;
/// §27: 打ち切りの巻き戻しを tick の外で待ち、待ちを DB に置く。
mod rollback;

fn repair_unit(store: &Arc<SqliteStore>, task: &Task) -> task_core::WorkUnitRow {
    store
        .work_units_for(task.id)
        .unwrap()
        .into_iter()
        .find(|u| u.key == "integration-repair-1")
        .expect("integration-repair-1")
}

/// 記録された打ち切り（fallback・巻き戻した commit）。
fn exhaustions(store: &Arc<SqliteStore>, task: &Task) -> Vec<(bool, Option<String>)> {
    store
        .events_for(task.id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::IntegrationRepairExhausted {
                fallback,
                rollback_to_sha,
                ..
            } => Some((fallback, rollback_to_sha)),
            _ => None,
        })
        .collect()
}

fn finished_runs(store: &Arc<SqliteStore>, task: &Task, run_id: &str) -> usize {
    store
        .events_for(task.id)
        .unwrap()
        .into_iter()
        .filter(|(_, e)| matches!(e, Event::WorkerFinished { run_id: r, .. } if r == run_id))
        .count()
}

/// 出来事待ちの回数の上限（間の 10 ms と合わせて約 5 分。nextest が 600 s で止める前に、状態を添えて落とすための保険）。
const ROUNDS: usize = 24_000;

/// 「tick が返らない」を失敗として報告するまでの観測の上限。偽の git は gate を開けるまで返らないので、成否はこの長さに依らない。
/// tick は止めない本物の git（WU の起動・巻き戻し）も走らせるので、host の I/O の停滞で遅れただけの tick を「git を待った」と
/// 読まないだけの長さを取る。
const OUTLAST: Duration = Duration::from_secs(120);

/// 待ちが切れたときに添える状態（task・repair の WU・最後の events）。
fn state(store: &Arc<SqliteStore>, task: &Task) -> String {
    let units = store.work_units_for(task.id).unwrap();
    let unit = units.iter().find(|u| u.key == "integration-repair-1");
    let events = store.events_for(task.id).unwrap();
    let tail: Vec<_> = events.iter().rev().take(8).rev().map(|e| &e.1).collect();
    format!(
        "task={:?} repair unit={:?} last events={tail:#?}",
        store.get(task.id).unwrap().map(|t| t.status),
        unit.map(|u| (u.status, &u.last_run_id)),
    )
}

/// tick を回し、偽の git の `n` 本目が止まるまで待つ（出来事待ち。各 tick が git を待てば落とす）。止まる前に打ち切りが記録されたら、
/// 待つ git はもう起きないので、その場で落とす。間の sleep は adapter の run と worker の thread に順番を回すためで、成否は
/// それに依らない。
async fn tick_until_blocked(
    d: &mut Dispatcher,
    gate: &GitGate,
    store: &Arc<SqliteStore>,
    task: &Task,
    n: usize,
) {
    tick_until(d, gate, store, task, || {
        let blocked = gate.blocked() >= n;
        assert!(
            blocked || exhaustions(store, task).is_empty(),
            "the integration repair was settled before its finish read reached the stalled git: {}",
            state(store, task)
        );
        blocked
    })
    .await;
}

/// tick を回し、`done` が真になるまで待つ（出来事待ち。各 tick が gate の開くのを待てば落とす）。
async fn tick_until(
    d: &mut Dispatcher,
    gate: &GitGate,
    store: &Arc<SqliteStore>,
    task: &Task,
    mut done: impl FnMut() -> bool,
) {
    for _ in 0..ROUNDS {
        assert!(
            !tick_waited_longer_than(d, gate, OUTLAST),
            "tick は統合の repair の完了処理の git の終わりを待たない（上限つきの巻き戻しは上限の内に返る）"
        );
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the condition never held: {}", state(store, task));
}

/// 失敗で終わった repair の run（作業ツリーは repair の前の commit のまま）: 結果の信頼の読みの git が返らない間も tick は返り、
/// run の終わりは確定しない。git が返った後の tick が、巻き戻しなしの fallback で打ち切りを 1 回記録する。
#[tokio::test]
async fn tick_git_stall_repair_finish_tick_returns_while_trust_read_blocks() {
    let adapter = Arc::new(InstantAdapter {
        terminal: Terminal::Error {
            message: "repair failed".into(),
            retryable: false,
            usage: None,
        },
        delay: Duration::ZERO,
    });
    let (_repo, _ws, store, task, mut d, wt, before, _) = exhausted_fixture(adapter);
    d.test_hooks.git_off_tick = true;
    // 結果の信頼の読み（repair の前の commit を含むか）だけを止める。
    let gate = GitGate::install(&format!("merge-base --is-ancestor {before} HEAD"));
    gate.arm();

    tick_until_blocked(&mut d, &gate, &store, &task, 1).await;
    let unit = repair_unit(&store, &task);
    let run_id = unit.last_run_id.clone().expect("the repair run started");
    assert_eq!(unit.status, task_core::WorkUnitStatus::Running);
    // 読みが揃うまで run の終わりは確定しない（何も書かない）。走っている間の tick も返り、2 本目を起こさない。
    tick_until_blocked(&mut d, &gate, &store, &task, 1).await;
    assert_eq!(gate.blocked(), 1);
    assert!(exhaustions(&store, &task).is_empty());
    assert_eq!(finished_runs(&store, &task, &run_id), 0);
    assert_eq!(
        repair_unit(&store, &task).status,
        task_core::WorkUnitStatus::Running
    );
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Running);

    gate.release(1);
    tick_until(&mut d, &gate, &store, &task, || {
        !exhaustions(&store, &task).is_empty()
    })
    .await;
    assert_eq!(exhaustions(&store, &task), vec![(true, None)]);
    assert_eq!(finished_runs(&store, &task, &run_id), 1);
    assert_eq!(git_out(&wt, &["rev-parse", "HEAD"]), before);
    assert_eq!(store.get(task.id).unwrap().unwrap().attempts, task.attempts);
}

/// 結果を信じられない repair の run（作業ツリーが repair の前の commit を含まない）: 信頼の読みが返らない間も tick は返る。
/// git が返った後の tick が今までと同じく repair の前の commit へ巻き戻し、打ち切りを 1 回記録する（巻き戻しの git は確定の
/// 段に残した。§22 の「残したもの」）。
#[tokio::test]
async fn tick_git_stall_repair_finish_untrusted_result_rolls_back_after_the_read() {
    let adapter = Arc::new(InstantAdapter {
        terminal: Terminal::Done {
            summary: "ok".into(),
            evidence: vec![],
            usage: None,
        },
        delay: Duration::ZERO,
    });
    let (_repo, _ws, store, task, mut d, wt, before, _) = exhausted_fixture(adapter);
    git_out(&wt, &["reset", "--hard", "HEAD~1"]);
    d.test_hooks.git_off_tick = true;
    let gate = GitGate::install(&format!("merge-base --is-ancestor {before} HEAD"));
    gate.arm();

    tick_until_blocked(&mut d, &gate, &store, &task, 1).await;
    let run_id = repair_unit(&store, &task)
        .last_run_id
        .expect("the repair run started");
    tick_until_blocked(&mut d, &gate, &store, &task, 1).await;
    assert!(exhaustions(&store, &task).is_empty());
    assert_eq!(finished_runs(&store, &task, &run_id), 0);
    assert_ne!(git_out(&wt, &["rev-parse", "HEAD"]), before);

    gate.release(1);
    tick_until(&mut d, &gate, &store, &task, || {
        !exhaustions(&store, &task).is_empty()
    })
    .await;
    assert_eq!(
        exhaustions(&store, &task),
        vec![(true, Some(before.clone()))]
    );
    assert_eq!(finished_runs(&store, &task, &run_id), 1);
    assert_eq!(git_out(&wt, &["rev-parse", "HEAD"]), before);
}

/// 検査の後の段: 信じられる結果で終わった repair の run は WU の検査（`merge-base --is-ancestor <target> HEAD`・clean）を走らせ、
/// 検査の後の作業ツリーを読み直す。run の終わりの読みと検査の後の読みのどちらが返らない間も tick は返り、検査の後の読みが
/// 揃うまで run の終わりは確定しない（取り込み先を含まないので検査は落ち、打ち切りは巻き戻しなしの fallback）。
///
/// 検査の entry（`checking`）が外れた検査の後の読みの間も、run は手元にある（`holds_run_or_check`）。lease の照合・手渡しの
/// 検査の引き継ぎ（毎 tick）が `result.json` から同じ run をもう一度確定しにいかない（`finalise_from_result_json` は `false`）。
/// 読みの間は `in_flight` にも数え、draining の daemon（`in_flight == 0` で exit する）が読みの途中で抜けて次の daemon に検査を
/// やり直させない。既存の引き継ぎの試験（`work_units.rs` の `draining_dispatcher_hands_off_*`）は repair の WU でなく、読みの間が
/// 無いので検出できない。
#[tokio::test]
async fn tick_git_stall_repair_finish_after_checks_read_blocks_without_stalling_tick() {
    let adapter = Arc::new(InstantAdapter {
        terminal: Terminal::Done {
            summary: "ok".into(),
            evidence: vec![],
            usage: None,
        },
        delay: Duration::ZERO,
    });
    let (_repo, _ws, store, task, mut d, wt, before, _) = exhausted_fixture(adapter);
    d.test_hooks.git_off_tick = true;
    let gate = GitGate::install(&format!("merge-base --is-ancestor {before} HEAD"));
    gate.arm();

    tick_until_blocked(&mut d, &gate, &store, &task, 1).await;
    let run_id = repair_unit(&store, &task)
        .last_run_id
        .expect("the repair run started");
    gate.release(1);
    // run の終わりの読みが揃うと検査が走り、検査の後の読みがまた止まる。
    tick_until_blocked(&mut d, &gate, &store, &task, 2).await;
    tick_until_blocked(&mut d, &gate, &store, &task, 2).await;
    assert_eq!(gate.blocked(), 2);
    assert!(exhaustions(&store, &task).is_empty());
    assert_eq!(finished_runs(&store, &task, &run_id), 0);
    assert_eq!(
        repair_unit(&store, &task).status,
        task_core::WorkUnitStatus::Running
    );
    assert!(
        holds_run_or_check(&d.supervisor, &d.coord, &run_id),
        "検査の後の読みの間も run は手元にある"
    );
    assert!(d.holds_task_in_hand(task.id));
    assert!(
        d.in_flight() > 0,
        "検査の後の読みの間は in_flight に数える（draining の daemon が読みの途中で exit しない）"
    );
    let run_dir = d
        .task_dir(&task)
        .expect("task dir")
        .join("runs")
        .join(&run_id);
    std::fs::create_dir_all(&run_dir).unwrap();
    std::fs::write(
        run_dir.join("result.json"),
        r#"{"type":"done","summary":"ok","evidence":[]}"#,
    )
    .unwrap();
    let task_now = store.get(task.id).unwrap().unwrap();
    assert!(
        !d.finalise_from_result_json(&task_now, &run_id),
        "読みの間の run を result.json からもう一度確定しない"
    );

    gate.release(1);
    tick_until(&mut d, &gate, &store, &task, || {
        !exhaustions(&store, &task).is_empty()
    })
    .await;
    assert_eq!(exhaustions(&store, &task), vec![(true, None)]);
    assert_eq!(finished_runs(&store, &task, &run_id), 1);
    assert_eq!(git_out(&wt, &["rev-parse", "HEAD"]), before);
}
