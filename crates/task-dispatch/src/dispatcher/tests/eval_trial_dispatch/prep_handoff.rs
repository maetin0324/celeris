//! ADR 2026-12-13-tick-git-nfs-stall §26: 別の instance（live handoff の旧い daemon）の評価 run の用意（`git worktree add`）が
//! 生きている間の、新しい instance の用意の待ち。
//!
//! 守る不変条件: 試行の dir の用意の印の持ち主（daemon か git の process group）が生きている間は、新しい instance は作業ツリーを
//! 消さず、`git worktree add` を重ねず、試行を `error` にせずに `queued` で待つ。持ち主が居なくなった後の tick で用意し直し、
//! 評価 run は 1 回だけ起きる。待ちは印の時刻から上限で終わり、試行は `error` になる。
//! 既存の試験（親 module・`prep_terminal`）は 1 つの dispatcher の中の worker だけを見るので、process の外に残る git を検出できない。
//! 旧い daemon の git は [`GitGate`] の FIFO で止めた本物の git（の shim）で、実時間の sleep に頼らない。
use super::super::tick_git_stall_cleanup::GitGate;
use super::*;
use std::os::unix::process::CommandExt as _;

const OLD_INSTANCE: &str = "01OLDDAEMON000000000000000";

fn scripted(seen: &Arc<StdMutex<Vec<(RunRequest, std::path::PathBuf)>>>) -> ScriptedEvalWorker {
    ScriptedEvalWorker {
        fail_with: None,
        seen: seen.clone(),
        env: Vec::new(),
    }
}

/// 試行の dir（`<root>/eval/<trial_id>/`）。
fn trial_dir(temp: &std::path::Path, trial_id: &str) -> std::path::PathBuf {
    temp.join("data").join("eval").join(trial_id)
}

fn starttime(pid: u32) -> u64 {
    task_worker::browser_runtime::process_starttime(i32::try_from(pid).unwrap()).expect("starttime")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// 旧い daemon の印を書く。daemon は居ない（pid は再利用された: starttime が違う）、git は `git_pid`。
fn write_old_mark(dir: &std::path::Path, git_pid: Option<u32>, started_at: u64) {
    let me = std::process::id();
    let git = git_pid.map(|pid| serde_json::json!({"pid": pid, "starttime": starttime(pid)}));
    let mark = serde_json::json!({
        "instance_id": OLD_INSTANCE,
        "daemon": {"pid": me, "starttime": starttime(me) + 1},
        "git": git,
        "started_at": started_at,
    });
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("prepare-owner.json"), mark.to_string()).unwrap();
}

/// 旧い daemon が残した `git worktree add`（自分の process group の長）を起こし、gate で止まるまで待つ（出来事待ち）。
/// 以後の git は止めない。
fn orphan_worktree_add(
    gate: &GitGate,
    repo: &std::path::Path,
    worktree: &std::path::Path,
    base: &str,
) -> std::process::Child {
    gate.arm();
    let child = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["worktree", "add", "--detach"])
        .arg(worktree)
        .arg(base)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + STATE_WAIT_GUARD;
    while gate.blocked() == 0 {
        assert!(
            Instant::now() < deadline,
            "orphan git did not reach the gate"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    gate.disarm();
    child
}

/// 旧い daemon が終わり、その `git worktree add` の子だけが残る（§16 の切り離し）。新しい instance はその git が生きている間、
/// 途中まで作られた作業ツリー（sentinel）を消さず、git を起こさず、試行を `queued` のまま待つ。git が終わった後の tick で
/// 用意し直し、評価 run は 1 回だけ起きる。直す前は新しい instance の用意が作業ツリーを消して `worktree add` をやり直し、
/// 評価 run を起こした。
#[tokio::test]
async fn eval_trial_waits_for_the_worktree_add_the_old_daemon_left() {
    use task_core::routing_eval_trial::EvalTrialStatus as S;
    let gate = GitGate::install("worktree add");
    let (temp, store, _sqlite, batch_id, repo) = eval_fixture("true");
    let trial = only_trial(&store, &batch_id);
    let dir = trial_dir(temp.path(), &trial.trial_id);
    let worktree = dir.join("repo");
    std::fs::create_dir_all(&worktree).unwrap();
    std::fs::write(worktree.join("sentinel"), b"written by the old git").unwrap();
    let mut orphan = orphan_worktree_add(&gate, &repo, &worktree, &trial.base_commit);
    write_old_mark(&dir, Some(orphan.id()), now_secs());

    let seen = Arc::new(StdMutex::new(Vec::new()));
    let mut d = eval_dispatcher(&store, scripted(&seen), temp.path());
    let spawned = task_ops::changes::git_spawns_in(&repo);
    for _ in 0..2 {
        assert_eq!(
            d.tick_eval_trials(),
            0,
            "旧い git が生きている間は起こさない"
        );
        let trial = only_trial(&store, &batch_id);
        assert_eq!(trial.status, S::Queued, "error: {:?}", trial.error);
        assert!(
            worktree.join("sentinel").exists(),
            "旧い git が作っている作業ツリーを消さない"
        );
        assert_eq!(
            task_ops::changes::git_spawns_in(&repo),
            spawned,
            "用意の git を重ねない"
        );
        assert!(seen.lock().unwrap().is_empty(), "評価 run は起きない");
    }
    assert_eq!(
        only_trial(&store, &batch_id).worktree_path.as_deref(),
        Some(worktree.to_string_lossy().as_ref()),
        "待っている場所が行にある（待ちの間に終端になっても片付けられる）"
    );

    // 旧い git を通す。途中まで作られた場所に `worktree add` は失敗して終わる。終わりを待って回収する（出来事待ち）。
    gate.release(1);
    orphan.wait().unwrap();
    assert!(run_until_state(&mut d, || trial_settled(&store, &batch_id)).await);
    let trial = only_trial(&store, &batch_id);
    assert_eq!(trial.status, S::Passed, "error: {:?}", trial.error);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "評価 run は 1 回だけ起きる");
    assert_eq!(seen[0].0.cwd(), worktree.as_path());
    assert!(
        !dir.join("prepare-owner.json").exists(),
        "用意を終えた worker は自分の印を消す"
    );
}

/// 2 つの instance（live handoff の旧い active と新しい active）: 旧い instance の用意の worker が書いた印（instance id と、
/// gate で止まった git の pid）を新しい instance が読み、旧い用意が生きている間は待つ。旧い git が返り旧い worker が印を消した後に、
/// 新しい instance が用意し直して評価 run を 1 回だけ起こす。直す前は新しい instance が同じ場所に `worktree add` を重ねた。
#[tokio::test]
async fn eval_trial_waits_for_another_instance_preparing_the_same_trial() {
    use task_core::routing_eval_trial::EvalTrialStatus as S;
    let gate = GitGate::install("worktree add");
    let (temp, store, _sqlite, batch_id, _repo) = eval_fixture("true");
    let old_seen = Arc::new(StdMutex::new(Vec::new()));
    let mut old = eval_dispatcher(&store, scripted(&old_seen), temp.path());
    own_instance(&mut old, OLD_INSTANCE);
    old.test_hooks.git_off_tick = true;
    gate.arm();
    assert_eq!(old.tick_eval_trials(), 0);
    let deadline = Instant::now() + STATE_WAIT_GUARD;
    while gate.blocked() == 0 {
        assert!(
            Instant::now() < deadline,
            "git worktree add did not reach the gate"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    gate.disarm();
    let trial = only_trial(&store, &batch_id);
    let dir = trial_dir(temp.path(), &trial.trial_id);
    let mark: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("prepare-owner.json")).unwrap()).unwrap();
    assert_eq!(mark["instance_id"], OLD_INSTANCE);
    assert_eq!(mark["daemon"]["pid"], std::process::id());
    let git_pid = u32::try_from(mark["git"]["pid"].as_u64().expect("git pid in the mark")).unwrap();
    assert_eq!(
        mark["git"]["starttime"].as_u64(),
        Some(starttime(git_pid)),
        "印の git は止まっている worktree add"
    );

    let seen = Arc::new(StdMutex::new(Vec::new()));
    let mut new = eval_dispatcher(&store, scripted(&seen), temp.path());
    for _ in 0..2 {
        assert_eq!(new.tick_eval_trials(), 0);
        let trial = only_trial(&store, &batch_id);
        assert_eq!(trial.status, S::Queued, "error: {:?}", trial.error);
        assert!(
            !dir.join("repo").exists(),
            "旧い用意の場所に git を重ねない"
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    gate.release(1);
    old.maint.eval_worktrees().join_all();
    assert!(
        !dir.join("prepare-owner.json").exists(),
        "旧い worker は git が返った後に印を消す"
    );
    assert!(run_until_state(&mut new, || trial_settled(&store, &batch_id)).await);
    let trial = only_trial(&store, &batch_id);
    assert_eq!(trial.status, S::Passed, "error: {:?}", trial.error);
    assert_eq!(seen.lock().unwrap().len(), 1, "評価 run は 1 回だけ起きる");
    assert!(
        old_seen.lock().unwrap().is_empty(),
        "旧い instance は評価 run を起こさない"
    );
}

/// 持ち主（daemon も git も）が死んで印だけが残る: 新しい instance はすぐ用意し、印を自分のものに取り替えてから消す。
#[tokio::test]
async fn eval_trial_prepares_at_once_when_the_mark_owner_is_gone() {
    use task_core::routing_eval_trial::EvalTrialStatus as S;
    let (temp, store, _sqlite, batch_id, _repo) = eval_fixture("true");
    let trial = only_trial(&store, &batch_id);
    let dir = trial_dir(temp.path(), &trial.trial_id);
    let mut done = Command::new("true").spawn().unwrap();
    let pid = done.id();
    write_old_mark(&dir, Some(pid), now_secs());
    done.wait().unwrap();
    std::fs::create_dir_all(dir.join("repo")).unwrap();
    std::fs::write(dir.join("repo").join("sentinel"), b"left behind").unwrap();

    let seen = Arc::new(StdMutex::new(Vec::new()));
    let mut d = eval_dispatcher(&store, scripted(&seen), temp.path());
    assert_eq!(d.tick_eval_trials(), 1, "持ち主の居ない印では待たない");
    assert!(run_until_state(&mut d, || trial_settled(&store, &batch_id)).await);
    let trial = only_trial(&store, &batch_id);
    assert_eq!(trial.status, S::Passed, "error: {:?}", trial.error);
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(!dir.join("prepare-owner.json").exists());
}

/// 待ちの上限: 印の時刻から上限を過ぎても旧い git が生きていれば、試行は `error`（`worktree: …`）になる。読めない印は待ち、
/// file の mtime から同じ上限で `error` になる。
#[tokio::test]
async fn eval_trial_gives_up_on_a_live_or_unreadable_mark_after_the_limit() {
    use task_core::routing_eval_trial::EvalTrialStatus as S;
    let limit = 900;
    let gate = GitGate::install("worktree add");
    let (temp, store, _sqlite, batch_id, repo) = eval_fixture("true");
    let trial = only_trial(&store, &batch_id);
    let dir = trial_dir(temp.path(), &trial.trial_id);
    let mut orphan = orphan_worktree_add(&gate, &repo, &dir.join("repo"), &trial.base_commit);
    write_old_mark(&dir, Some(orphan.id()), now_secs() - limit);
    let seen = Arc::new(StdMutex::new(Vec::new()));
    let mut d = eval_dispatcher(&store, scripted(&seen), temp.path());
    assert_eq!(d.tick_eval_trials(), 0);
    let trial = only_trial(&store, &batch_id);
    assert_eq!(trial.status, S::Error);
    let error = trial.error.unwrap_or_default();
    assert!(
        error.starts_with("worktree: preparation by instance 01OLDDAEMON")
            && error.contains("gave up after"),
        "{error}"
    );
    gate.release(1);
    orphan.wait().unwrap();

    // 読めない印（壊れた JSON）: 新しい間は待ち、mtime が上限を過ぎたら `error`。
    let (temp, store, _sqlite, batch_id, _repo) = eval_fixture("true");
    let trial = only_trial(&store, &batch_id);
    let dir = trial_dir(temp.path(), &trial.trial_id);
    std::fs::create_dir_all(&dir).unwrap();
    let mark = dir.join("prepare-owner.json");
    std::fs::write(&mark, b"{\"instance_id\":").unwrap();
    let mut d = eval_dispatcher(&store, scripted(&seen), temp.path());
    assert_eq!(d.tick_eval_trials(), 0);
    assert_eq!(
        only_trial(&store, &batch_id).status,
        S::Queued,
        "読めない印は待つ"
    );
    let old = std::time::SystemTime::now() - Duration::from_secs(limit);
    std::fs::File::options()
        .write(true)
        .open(&mark)
        .unwrap()
        .set_modified(old)
        .unwrap();
    assert_eq!(d.tick_eval_trials(), 0);
    let trial = only_trial(&store, &batch_id);
    assert_eq!(trial.status, S::Error);
    assert!(
        trial.error.as_deref().is_some_and(
            |e| e.contains("preparation mark unreadable") && e.contains("gave up after")
        ),
        "{:?}",
        trial.error
    );
    assert!(seen.lock().unwrap().is_empty(), "評価 run は起きない");
}
