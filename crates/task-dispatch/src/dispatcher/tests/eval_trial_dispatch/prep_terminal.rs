//! ADR 2026-12-13-tick-git-nfs-stall §23 の付記（attempt 3）: 評価 run の作業ツリーの用意（`git worktree add`）が走っている
//! 間に試行が終端になる・場所が変わる窓。
//!
//! 守る不変条件: 終端の試行の作業ツリーと `.git/worktrees` の登録を残さない（ADR 2026-10-14-eval-verify-isolation D2）。
//! 用意の worker がまだ作るかもしれない場所は、その worker が終わるまで片付けず、行の場所も消さない。
//! 既存の試験（親 module の `eval_trial_*_after_its_worktree_was_prepared_is_cleaned_up`）は用意が終わった後の終端だけを
//! 見るので、git が走っている間の終端を検出できない。git は [`GitGate`] の FIFO で止め、実時間の sleep に頼らない。
use super::super::tick_git_stall_cleanup::GitGate;
use super::*;

/// 用意の worker を tick の外で起こし、その `git worktree add` が gate で止まるまで待つ（出来事待ち）。試行は `queued` で、
/// 行に用意中の場所がある。その場所を返す。
fn prep_blocked_in_worktree_add(
    d: &mut Dispatcher,
    store: &Arc<SqliteStore>,
    batch_id: &str,
    gate: &GitGate,
) -> std::path::PathBuf {
    use task_core::routing_eval_trial::EvalTrialStatus as S;
    d.maint.eval_worktrees().set_wait_here(false);
    gate.arm();
    assert_eq!(d.tick_eval_trials(), 0, "用意の間は起こさない");
    let deadline = Instant::now() + STATE_WAIT_GUARD;
    while gate.blocked() == 0 {
        assert!(
            Instant::now() < deadline,
            "git worktree add did not reach the gate"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let trial = only_trial(store, batch_id);
    assert_eq!(trial.status, S::Queued);
    std::path::PathBuf::from(
        trial
            .worktree_path
            .as_deref()
            .expect("用意中の作業ツリーの場所が行にある"),
    )
}

fn scripted(seen: &Arc<StdMutex<Vec<(RunRequest, std::path::PathBuf)>>>) -> ScriptedEvalWorker {
    ScriptedEvalWorker {
        fail_with: None,
        seen: seen.clone(),
        env: Vec::new(),
    }
}

/// 用意の `git worktree add` が走っている間に取り消された試行の作業ツリーと登録は、git が返った後の回復の走査が片付ける。
/// 直す前は、取り消しの直後の走査がまだ無い場所を空振りで片付けて行の場所を消し、後で git が作った作業ツリーが残った。
#[tokio::test]
async fn eval_trial_cancelled_while_its_worktree_add_runs_is_cleaned_up() {
    use task_core::routing_eval_trial::EvalTrialStatus as S;
    let gate = GitGate::install("worktree add");
    let (temp, store, _sqlite, batch_id, repo) = eval_fixture("true");
    let seen = Arc::new(StdMutex::new(Vec::new()));
    let mut d = eval_dispatcher(&store, scripted(&seen), temp.path());
    let worktree = prep_blocked_in_worktree_add(&mut d, &store, &batch_id, &gate);

    let trial_id = only_trial(&store, &batch_id).trial_id;
    store.eval_trial_cancel(&trial_id).unwrap();
    assert_eq!(d.tick_eval_trials(), 0);
    assert_eq!(d.tick_eval_trials(), 0);
    d.settle_workspace_cleanup();

    gate.release(1);
    d.maint.eval_worktrees().join_all();
    assert!(
        worktree.join(".git").exists(),
        "git が返ると用意の worker が作業ツリーを作る"
    );
    assert_eq!(d.tick_eval_trials(), 0);
    d.settle_workspace_cleanup();
    let trial = only_trial(&store, &batch_id);
    assert_eq!(trial.status, S::Cancelled);
    assert!(!worktree.exists(), "取り消した試行の作業ツリーは消える");
    assert!(
        !worktree_registered(&repo, &worktree),
        "`.git/worktrees` の登録も消える"
    );
    assert_eq!(trial.worktree_path, None, "片付けた印に場所を消す");
    assert!(seen.lock().unwrap().is_empty(), "評価 run は起きない");
}

/// 用意の `git worktree add` が走っている間に、後の tick の起動の失敗（ここでは scratch が無効になった）で `error` になった
/// 試行の作業ツリーと登録も、git が返った後に片付ける。予約枠を 2 にして、用意の間の tick が同じ試行をもう一度 claim する
/// （枠が 1 なら用意の worker が枠を埋め、claim しない）。直す前は `fail_eval_trial` の片付けが空振りして場所を消した。
#[tokio::test]
async fn eval_trial_failing_to_start_while_its_worktree_add_runs_is_cleaned_up() {
    use task_core::routing_eval_trial::EvalTrialStatus as S;
    let gate = GitGate::install("worktree add");
    let (temp, store, _sqlite, batch_id, repo) = eval_fixture("true");
    let seen = Arc::new(StdMutex::new(Vec::new()));
    let mut d = eval_dispatcher(&store, scripted(&seen), temp.path());
    d.config.eval.reserved_runs = 2;
    let worktree = prep_blocked_in_worktree_add(&mut d, &store, &batch_id, &gate);

    d.config.scratch = task_worker::scratch::ScratchSettings::disabled();
    assert_eq!(d.tick_eval_trials(), 0);
    let trial = only_trial(&store, &batch_id);
    assert_eq!(trial.status, S::Error, "error: {:?}", trial.error);
    d.settle_workspace_cleanup();

    gate.release(1);
    d.maint.eval_worktrees().join_all();
    assert!(
        worktree.join(".git").exists(),
        "git が返ると用意の worker が作業ツリーを作る"
    );
    assert_eq!(d.tick_eval_trials(), 0);
    d.settle_workspace_cleanup();
    let trial = only_trial(&store, &batch_id);
    assert_eq!(trial.status, S::Error);
    assert!(!worktree.exists(), "起動に失敗した試行の作業ツリーは消える");
    assert!(!worktree_registered(&repo, &worktree));
    assert_eq!(trial.worktree_path, None);
    assert!(seen.lock().unwrap().is_empty(), "評価 run は起きない");
}

/// 用意の `git worktree add` が走っている間に実効の root が変わった試行は、走っている worker が終わるまで新しい場所の用意を
/// 起こさず、終わった後に前の場所を片付けてから新しい場所に用意し直す。予約枠は上と同じ理由で 2。直す前は走っている worker を
/// 捨てて（thread は git を待ち続ける）前の場所をすぐ片付けたので、後で git が作った前の場所の作業ツリーと登録が残った。
#[tokio::test]
async fn eval_trial_root_changed_while_its_worktree_add_runs_cleans_the_old_place() {
    use task_core::routing_eval_trial::EvalTrialStatus as S;
    let gate = GitGate::install("worktree add");
    let (temp, store, _sqlite, batch_id, repo) = eval_fixture("true");
    let seen = Arc::new(StdMutex::new(Vec::new()));
    let mut d = eval_dispatcher(&store, scripted(&seen), temp.path());
    d.config.eval.reserved_runs = 2;
    let old = prep_blocked_in_worktree_add(&mut d, &store, &batch_id, &gate);

    let new_root = temp.path().join("data2");
    store
        .local_settings_set(
            &task_core::LocalSettingsOverrides {
                workspace_root: Some(new_root.to_string_lossy().into_owned()),
                max_concurrency: None,
            },
            "admin",
            OffsetDateTime::now_utc(),
        )
        .unwrap();
    assert_eq!(d.tick_eval_trials(), 0);
    d.settle_workspace_cleanup();

    // 止まっている前の場所の git と、（起こされていれば）新しい場所の git を通す。
    gate.release(2);
    d.maint.eval_worktrees().join_all();
    let deadline = Instant::now() + STATE_WAIT_GUARD;
    while !old.join(".git").exists() {
        assert!(
            Instant::now() < deadline,
            "前の場所の git worktree add が返らない"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(run_until_state(&mut d, || trial_settled(&store, &batch_id)).await);
    d.settle_workspace_cleanup();
    let trial = only_trial(&store, &batch_id);
    assert_eq!(trial.status, S::Passed, "error: {:?}", trial.error);
    assert!(!old.exists(), "前の場所の作業ツリーは消える");
    assert!(
        !worktree_registered(&repo, &old),
        "前の場所の `.git/worktrees` の登録も消える"
    );
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "評価 run は 1 回だけ起きる");
    assert!(
        seen[0].0.cwd().starts_with(&new_root),
        "評価 run は新しい root の場所で起きる: {}",
        seen[0].0.cwd().display()
    );
}
