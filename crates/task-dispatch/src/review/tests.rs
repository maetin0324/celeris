use super::*;
use async_trait::async_trait;
use std::path::PathBuf;
use std::sync::Mutex;
use task_core::*;
use task_worker::{AdapterError, ExecResult, LocalWorkspace, RunOutcome, WorkspaceError};

pub(crate) fn task_with(checks: Vec<Check>, dir: &Path) -> Task {
    let now = time::OffsetDateTime::now_utc();
    Task {
        harness_id: None,
        requirements: Default::default(),
        tree: None,
        paused_at: None,
        routing: None,
        mode: Default::default(),
        skills: Vec::new(),
        repos: Vec::new(),
        id: TaskId::new(),
        parent_id: None,
        kind: TaskKind::Execute,
        title: "t".into(),
        objective: "o".into(),
        acceptance: checks
            .into_iter()
            .map(|check| Criterion {
                text: "c".into(),
                check,
            })
            .collect(),
        inputs: vec![],
        depends_on: vec![],
        status: Status::Reviewing,
        priority: 0,
        worker_hint: WorkerHint {
            tier: Tier::Standard,
        },
        workspace: WorkspaceSpec::Local {
            path: PathBuf::from(dir),
            mode: None,
        },
        budget: Budget {
            max_turns: 1,
            max_wall_secs: 10,
            max_retries: 0,
            max_tokens: None,
        },
        attempts: 0,
        lease: None,
        created_at: now,
        updated_at: now,
        role: None,
        genre: None,
        aggregate: false,
        project_id: None,
        milestone_id: None,
        assignee: None,
        conversation: None,
        labels: Vec::new(),
        category: Default::default(),
    }
}

/// ADR-0033 D2（監査 D-3）: 合成 `Review` タスクは親の `project_id` / `milestone_id` / `assignee` を継ぐ。
#[test]
fn synthetic_review_task_inherits_the_subjects_project_milestone_and_assignee() {
    let dir = tempfile::tempdir().unwrap();
    let mut subject = task_with(vec![Check::Reviewer], dir.path());
    subject.project_id = Some(ProjectId::new());
    subject.milestone_id = Some(MilestoneId::new());
    subject.assignee = Some("research-survey".into());
    let hint = WorkerHint {
        tier: Tier::Standard,
    };
    let review = synthetic_review_task(&subject, "run-1", &hint);
    assert_eq!(review.project_id, subject.project_id);
    assert_eq!(review.milestone_id, subject.milestone_id);
    assert_eq!(review.assignee, subject.assignee);
}

async fn plain_review(
    task: &Task,
    ws: &dyn Workspace,
    dir: &Path,
    produced: &[ArtifactRef],
    t: Duration,
) -> Vec<Verdict> {
    review_task(
        task,
        ws,
        dir,
        &dir.join("artifacts"),
        produced,
        t,
        ReviewExtras::default(),
    )
    .await
    .verdicts
}

/// ADR-0125 §3: 検査は workspace の中で再実行される（作業ディレクトリ・順序・期待 exit・欠落ファイルの不合格）。
/// pass/fail の判定は短い timeout に晒さない（高負荷で sh の起動が遅れても誤って timed out にならない長さ）。
/// timeout の枝（`timed out` の判定と 3s→6s の 1 回の再試行）は、timeout を明示的に返す `ScriptedWorkspace` と、
/// 実 process の `sleep 30` に対する別の呼び出しで確かめる（どちらも負荷で遅れるほど timeout 側に倒れるだけ）。
#[tokio::test]
async fn command_checks_are_re_executed_in_workspace() {
    let checks = || {
        vec![
            Check::Command {
                cmd: "test -f present.txt".into(),
                expect_exit: 0,
            },
            Check::Command {
                cmd: "test -f absent.txt".into(),
                expect_exit: 0,
            },
            Check::Command {
                cmd: "exit 7".into(),
                expect_exit: 7,
            },
            Check::Command {
                cmd: "sleep 30".into(),
                expect_exit: 0,
            },
        ]
    };

    // (1) 実 `LocalWorkspace` で、timeout しない 3 件の pass/fail（timeout は壊れたときの保険の長さ）。
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("present.txt"), "x").unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let mut task = task_with(checks(), dir.path());
    task.acceptance.truncate(3);
    let v = plain_review(&task, &ws, dir.path(), &[], Duration::from_secs(120)).await;
    assert_eq!(
        v.iter().map(|x| x.pass).collect::<Vec<_>>(),
        vec![true, false, true]
    );
    assert!(v[1].reason.contains("absent.txt"), "{}", v[1].reason);
    assert!(!v.iter().any(|x| x.reason.contains("timed out")), "{v:?}");
    assert_eq!(v[1].criterion_idx, 1);

    // (2) 同じ 4 件を、`sleep 30` だけ timeout を返す workspace で: 判定は timed out、再試行は 2 倍の 1 回だけ。
    let scripted = ScriptedWorkspace::default();
    scripted.push("test -f present.txt", exec_ok(0));
    scripted.push("test -f absent.txt", exec_ok(1));
    scripted.push("exit 7", exec_ok(7));
    scripted.push("sleep 30", exec_timeout());
    scripted.push("sleep 30", exec_timeout());
    let task = task_with(checks(), dir.path());
    let v = plain_review(&task, &scripted, dir.path(), &[], Duration::from_secs(3)).await;
    assert_eq!(
        v.iter().map(|x| x.pass).collect::<Vec<_>>(),
        vec![true, false, true, false]
    );
    assert!(
        v[3].reason.contains("timed out after 6s"),
        "{}",
        v[3].reason
    );
    assert_eq!(v[1].criterion_idx, 1);
    let calls = scripted.calls.lock().unwrap().clone();
    assert_eq!(
        calls
            .iter()
            .filter(|(c, _)| c == "sleep 30")
            .map(|(_, t)| *t)
            .collect::<Vec<_>>(),
        vec![Duration::from_secs(3), Duration::from_secs(6)],
        "{calls:?}"
    );

    // (3) 実 process: workspace の中の `sleep 30` は短い timeout（1s→再試行 2s）で打ち切られ timed out になる。
    let mut task = task_with(checks(), dir.path());
    task.acceptance.drain(..3);
    let v = plain_review(&task, &ws, dir.path(), &[], Duration::from_secs(1)).await;
    assert_eq!(v.len(), 1);
    assert!(!v[0].pass);
    assert!(
        v[0].reason.contains("timed out after 2s"),
        "{}",
        v[0].reason
    );
}

// ADR-0072 D14/D6・E4 (g): WU の決定的な checks の実行（review.rs の Command 実行を再利用）。
#[tokio::test]
async fn work_unit_checks_pass_and_fail_like_command_criteria() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("present.txt"), "x").unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let checks = vec![
        task_core::WorkUnitCheck {
            cmd: "test -f present.txt".into(),
            expect_exit: 0,
            scope: false,
        },
        task_core::WorkUnitCheck {
            cmd: "test -f absent.txt".into(),
            expect_exit: 0,
            scope: false,
        },
        task_core::WorkUnitCheck {
            cmd: "exit 7".into(),
            expect_exit: 7,
            scope: false,
        },
    ];
    let mut results = Vec::new();
    for c in &checks {
        let o = exec_check_outcome(&ws, &c.cmd, c.expect_exit, Duration::from_secs(5), "").await;
        results.push((o.pass, o.reason));
    }
    assert_eq!(
        results.iter().map(|(pass, _)| *pass).collect::<Vec<_>>(),
        vec![true, false, true]
    );
    assert!(results[1].1.contains("absent.txt"));
}

#[tokio::test]
async fn work_unit_checks_time_out() {
    let dir = tempfile::tempdir().unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let checks = [task_core::WorkUnitCheck {
        cmd: "sleep 30".into(),
        expect_exit: 0,
        scope: false,
    }];
    let o = exec_check_outcome(&ws, &checks[0].cmd, 0, Duration::from_millis(300), "").await;
    assert!(!o.pass);
    assert!(o.reason.contains("timed out"));
}

// ---- ADR-0074 §6 F1 (g)(h): 決定的な検査の技術的な不合格を daemon がその場で直す ----

/// `cmd` ごとに決め打ちの結果を順番に返す偽の `Workspace`（呼ばれた `cmd`/`timeout` の記録も取る）。
#[derive(Default)]
struct ScriptedWorkspace {
    responses: Mutex<HashMap<String, std::collections::VecDeque<Result<ExecResult, String>>>>,
    calls: Mutex<Vec<(String, Duration)>>,
}

impl ScriptedWorkspace {
    fn push(&self, cmd: &str, result: Result<ExecResult, String>) {
        self.responses
            .lock()
            .unwrap()
            .entry(cmd.to_string())
            .or_default()
            .push_back(result);
    }
}

fn exec_ok(exit: i32) -> Result<ExecResult, String> {
    Ok(ExecResult {
        exit: Some(exit),
        stdout_tail: String::new(),
        stderr_tail: String::new(),
        timed_out: false,
    })
}

fn exec_timeout() -> Result<ExecResult, String> {
    Ok(ExecResult {
        exit: None,
        stdout_tail: String::new(),
        stderr_tail: String::new(),
        timed_out: true,
    })
}

#[async_trait]
impl Workspace for ScriptedWorkspace {
    async fn prepare(&self, _task: &Task) -> Result<PathBuf, WorkspaceError> {
        Ok(PathBuf::new())
    }
    async fn exec(&self, cmd: &str, timeout: Duration) -> Result<ExecResult, WorkspaceError> {
        self.calls.lock().unwrap().push((cmd.to_string(), timeout));
        let mut map = self.responses.lock().unwrap();
        let queue = map
            .get_mut(cmd)
            .unwrap_or_else(|| panic!("no scripted response for {cmd:?}"));
        match queue
            .pop_front()
            .unwrap_or_else(|| panic!("scripted responses for {cmd:?} exhausted"))
        {
            Ok(r) => Ok(r),
            Err(e) => Err(WorkspaceError::Io(std::io::Error::other(e))),
        }
    }
    async fn collect(&self, _task: &Task) -> Result<Vec<ArtifactRef>, WorkspaceError> {
        Ok(vec![])
    }
}

/// (g): 1 回目が timeout でも、2 倍の timeout で再実行して通れば判定が差し替わる（attempts は
/// 変えない。呼び出し側の話なのでここでは検査しない）。
#[tokio::test]
async fn review_timeout_reruns_once_with_double_timeout_before_repair() {
    let ws = ScriptedWorkspace::default();
    ws.push("cargo test", exec_timeout());
    ws.push("cargo test", exec_ok(0));
    let CheckOutcome { pass, reason, .. } =
        exec_check_outcome(&ws, "cargo test", 0, Duration::from_secs(60), "").await;
    assert!(pass, "{reason}");
    let calls = ws.calls.lock().unwrap();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(
        calls[0],
        ("cargo test".to_string(), Duration::from_secs(60))
    );
    assert_eq!(
        calls[1],
        ("cargo test".to_string(), Duration::from_secs(120))
    );
}

/// (g): 2 倍の timeout でもなお timeout なら、`review_timeout` の repair に倒せるよう、
/// 理由の文言に `command timed out after` が残る（`execution::classify_review_failure` が読む）。
#[tokio::test]
async fn review_timeout_still_times_out_after_the_retry_keeps_the_timeout_reason() {
    let ws = ScriptedWorkspace::default();
    ws.push("cargo test", exec_timeout());
    ws.push("cargo test", exec_timeout());
    let CheckOutcome { pass, reason, .. } =
        exec_check_outcome(&ws, "cargo test", 0, Duration::from_secs(60), "").await;
    assert!(!pass);
    assert!(
        reason.starts_with("command timed out after 120s"),
        "{reason:?}"
    );
    assert_eq!(ws.calls.lock().unwrap().len(), 2);
    assert_eq!(
        task_core::execution::classify_review_failure(&[task_core::execution::FailedCheck {
            check: task_core::Check::Command {
                cmd: "cargo test".to_string(),
                expect_exit: 0,
            },
            reason,
            repair_hint: None,
        }]),
        task_core::execution::RepairDecision::Repairable(
            task_core::execution::RepairClass::ReviewTimeout
        )
    );
}

/// (g): timeout の上限（1,800 秒）を超えて 2 倍にはしない（すでに 1,800 秒以上なら再実行しない）。
#[tokio::test]
async fn review_timeout_retry_is_capped_at_1800_seconds() {
    let ws = ScriptedWorkspace::default();
    ws.push("slow", exec_timeout());
    let CheckOutcome {
        pass,
        reason: _reason,
        ..
    } = exec_check_outcome(&ws, "slow", 0, Duration::from_secs(1800), "").await;
    assert!(!pass);
    assert_eq!(
        ws.calls.lock().unwrap().len(),
        1,
        "no retry once already at the cap"
    );
}

/// ADR-0079 D6（Phase R1c）: 子の検査の `merge-base --is-ancestor main` は親のブランチに置き換わる
/// （他の ref・他の部分は変えない）。
#[test]
fn merge_base_ref_is_rebased_on_the_parent_branch() {
    let p = "celeris/01PARENT";
    assert_eq!(
        rebase_merge_base_ref("git merge-base --is-ancestor main HEAD", p).as_deref(),
        Some("git merge-base --is-ancestor celeris/01PARENT HEAD")
    );
    assert_eq!(
        rebase_merge_base_ref(
            "git fetch -q && git merge-base  --is-ancestor \"origin/main\" HEAD && echo ok",
            p
        )
        .as_deref(),
        Some("git fetch -q && git merge-base  --is-ancestor celeris/01PARENT HEAD && echo ok")
    );
    assert_eq!(
        rebase_merge_base_ref(
            "git merge-base --is-ancestor master HEAD && git merge-base --is-ancestor main HEAD",
            p
        )
        .as_deref(),
        Some(
            "git merge-base --is-ancestor celeris/01PARENT HEAD && git merge-base --is-ancestor celeris/01PARENT HEAD"
        )
    );
    assert_eq!(
        rebase_merge_base_ref("git merge-base --is-ancestor feature HEAD", p),
        None
    );
    assert_eq!(rebase_merge_base_ref("cargo test", p), None);
}

/// ADR-0079 D6: 木の子だけが置き換わる（root は 1 バイトも変わらない）。
#[test]
fn only_tree_children_get_the_parent_branch_review_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = task_with(
        vec![Check::Command {
            cmd: "git merge-base --is-ancestor main HEAD".into(),
            expect_exit: 0,
        }],
        dir.path(),
    );
    let same = review_view(root.clone(), "celeris/", None);
    assert_eq!(same, root);
    let parent_id = TaskId::new();
    root.tree = Some(task_core::TreeInfo {
        root_id: parent_id,
        depth: 2,
        parent_unit: Some(task_core::ParentUnit {
            task_id: parent_id,
            plan_id: "plan".into(),
            unit_key: "c".into(),
            stage: "s1".into(),
            attempt: 1,
        }),
        base_commit: Some("0123456789abcdef0123456789abcdef01234567".into()),
    });
    let view = review_view(root.clone(), "celeris/", None);
    assert_eq!(view.acceptance.len(), root.acceptance.len());
    assert_eq!(
        view.acceptance[0].check,
        Check::Command {
            cmd: format!("git merge-base --is-ancestor celeris/{parent_id} HEAD"),
            expect_exit: 0,
        }
    );
    assert!(view.objective.starts_with(&root.objective));
    assert!(view.objective.contains(TREE_CHILD_REVIEW_HEADING));
    assert!(
        view.objective.contains("`0123456789ab`"),
        "{}",
        view.objective
    );
    assert!(!view.objective.contains("配送"));
}

/// ADR-0079 R5b-fix2: remote workspace の木の子の reviewer の前置きは、親のブランチの行を出さず
/// 「ブランチ統合なし」の注記と `.celeris/remote-exec` の指示を持つ（本番 2026-09-29: reviewer が手元の
/// 写しで `git status` して `not a git repository` になった）。
#[test]
fn remote_tree_child_review_view_has_remote_exec_and_no_parent_branch_line() {
    let dir = tempfile::tempdir().unwrap();
    let merge_check = "git merge-base --is-ancestor main HEAD";
    let mut child = task_with(
        vec![Check::Command {
            cmd: merge_check.into(),
            expect_exit: 0,
        }],
        dir.path(),
    );
    child.workspace = task_core::WorkspaceSpec::Remote {
        cluster: "sirius".into(),
        path: "/work/NBB/rmaeda/workspace/rust/benchfs".into(),
        mode: None,
    };
    let parent_id = TaskId::new();
    child.tree = Some(task_core::TreeInfo {
        root_id: parent_id,
        depth: 2,
        parent_unit: Some(task_core::ParentUnit {
            task_id: parent_id,
            plan_id: "plan".into(),
            unit_key: "c".into(),
            stage: "s1".into(),
            attempt: 1,
        }),
        base_commit: None,
    });
    let mut settings = task_worker::SshSettings::new(
        "sirius",
        "sirius",
        "/work/NBB/rmaeda/workspace/rust/benchfs",
    );
    settings.sync = task_worker::SyncMode::Worktree;
    settings.task_id = child.id.to_string();
    let view = review_view(child.clone(), "celeris/", Some(&settings));
    assert!(view.objective.starts_with(&child.objective));
    assert!(view.objective.contains(TREE_CHILD_REVIEW_HEADING));
    assert!(
        view.objective.contains(TREE_CHILD_REMOTE_NOTE),
        "{}",
        view.objective
    );
    assert!(
        view.objective.contains(".celeris/remote-exec"),
        "{}",
        view.objective
    );
    assert!(
        view.objective
            .contains(&task_worker::remote_exec_reviewer_instructions(&settings)),
        "{}",
        view.objective
    );
    assert!(
        !view.objective.contains("成果は親のブランチ"),
        "{}",
        view.objective
    );
    assert!(
        !view.objective.contains(&format!("celeris/{parent_id}")),
        "{}",
        view.objective
    );
    assert!(!view.objective.contains("差分の基点"), "{}", view.objective);
    // クラスタ側に親のブランチは無いので、merge-base の相手も書き換えない。
    assert_eq!(
        view.acceptance[0].check,
        Check::Command {
            cmd: merge_check.into(),
            expect_exit: 0,
        }
    );

    // 木の子でない remote task も reviewer 向けの remote-exec の指示を持つ（取り込み先の節は無い）。
    let mut root = child.clone();
    root.tree = None;
    let view = review_view(root.clone(), "celeris/", Some(&settings));
    assert!(!view.objective.contains(TREE_CHILD_REVIEW_HEADING));
    assert!(view.objective.contains(".celeris/remote-exec"));
    // local の root は 1 バイトも変わらない。
    let local = task_with(Vec::new(), dir.path());
    assert_eq!(review_view(local.clone(), "celeris/", None), local);
}

/// (h): `merge-base --is-ancestor` が不成立でも、衝突なく merge できれば daemon が決定的に
/// 直し、同じ検査を再実行して合格に差し替える。
#[tokio::test]
async fn merge_base_failure_merges_base_deterministically() {
    let ws = ScriptedWorkspace::default();
    let check_cmd = "git merge-base --is-ancestor main HEAD";
    ws.push(check_cmd, exec_ok(1)); // 不成立（main が先行している）
    ws.push("git merge --no-edit main", exec_ok(0)); // 衝突なく merge できた
    ws.push(check_cmd, exec_ok(0)); // 再実行したら成立
    let CheckOutcome { pass, reason, .. } =
        exec_check_outcome(&ws, check_cmd, 0, Duration::from_secs(60), "").await;
    assert!(pass, "{reason}");
    let calls = ws.calls.lock().unwrap();
    assert_eq!(
        calls.iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>(),
        vec![check_cmd, "git merge --no-edit main", check_cmd]
    );
}

/// (h): 衝突があれば merge を中断し、元の不合格のまま返す（`merge_base` の repair WU に倒れる）。
#[tokio::test]
async fn merge_base_conflict_aborts_the_merge_and_keeps_the_failure() {
    let ws = ScriptedWorkspace::default();
    let check_cmd = "git merge-base --is-ancestor main HEAD";
    ws.push(check_cmd, exec_ok(1));
    ws.push("git merge --no-edit main", exec_ok(1)); // 衝突
    ws.push("git merge --abort", exec_ok(0));
    let CheckOutcome { pass, reason, .. } =
        exec_check_outcome(&ws, check_cmd, 0, Duration::from_secs(60), "").await;
    assert!(!pass);
    assert_eq!(
        task_core::execution::classify_review_failure(&[task_core::execution::FailedCheck {
            check: task_core::Check::Command {
                cmd: check_cmd.to_string(),
                expect_exit: 0,
            },
            reason,
            repair_hint: None,
        }]),
        task_core::execution::RepairDecision::Repairable(
            task_core::execution::RepairClass::MergeBase
        )
    );
    let calls = ws.calls.lock().unwrap();
    assert_eq!(
        calls.iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>(),
        vec![check_cmd, "git merge --no-edit main", "git merge --abort"]
    );
}

#[tokio::test]
async fn artifact_exists_uses_produced_path_then_fallback_and_unsupported_kinds_fail() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("artifacts/sub")).unwrap();
    std::fs::write(dir.path().join("artifacts/sub/bench.json"), "{}").unwrap();
    std::fs::write(dir.path().join("artifacts/report.md"), "# r").unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let produced = vec![ArtifactRef {
        name: "bench".into(),
        path: "artifacts/sub/bench.json".into(),
        sha256: String::new(),
        kind: "json".into(),
        declared: true,
    }];
    let task = task_with(
        vec![
            Check::ArtifactExists {
                name: "bench".into(),
            },
            Check::ArtifactExists {
                name: "report.md".into(),
            },
            Check::ArtifactExists {
                name: "missing".into(),
            },
            Check::Reviewer,
            Check::Human,
        ],
        dir.path(),
    );
    let v = plain_review(&task, &ws, dir.path(), &produced, Duration::from_secs(5)).await;
    assert_eq!(
        v.iter().map(|x| x.criterion_idx).collect::<Vec<_>>(),
        vec![0, 1, 2, 3, 4]
    );
    assert_eq!(
        v.iter().map(|x| x.pass).collect::<Vec<_>>(),
        vec![true, true, false, false, false]
    );
    assert!(
        v[0].reason
            .contains("sha256=44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a")
    );
    assert!(v[1].reason.contains("artifacts/report.md"));
    // 決定的条件に fail があるので Reviewer 条件は評価されない。
    assert!(v[3].reason.contains("not evaluated"), "{}", v[3].reason);
    // extras.human が空なので防御的フォールバックになる（ADR-0008 D2: 通常呼び出し元が先に解決する）。
    assert!(
        v[4].reason.contains("human approval state missing"),
        "{}",
        v[4].reason
    );
}

/// ADR 2026-10-18-artifact-exists-directory: 中身のあるディレクトリは合格（件数・並べた path・合成
/// ハッシュを reason に出す）。空のディレクトリ（空の子ディレクトリだけのものを含む）と存在しない名前は不合格。
#[tokio::test]
async fn artifact_exists_directory_passes_with_files_and_fails_when_empty() {
    let dir = tempfile::tempdir().unwrap();
    let shots = dir.path().join("artifacts/screenshots");
    std::fs::create_dir_all(shots.join("after")).unwrap();
    std::fs::write(shots.join("before.png"), "b").unwrap();
    std::fs::write(shots.join("after/a.png"), "a").unwrap();
    std::fs::create_dir_all(dir.path().join("artifacts/empty/sub")).unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let task = task_with(
        vec![
            Check::ArtifactExists {
                name: "screenshots".into(),
            },
            Check::ArtifactExists {
                name: "screenshots/".into(),
            },
            Check::ArtifactExists {
                name: "empty".into(),
            },
            Check::ArtifactExists {
                name: "nothing".into(),
            },
        ],
        dir.path(),
    );
    let v = plain_review(&task, &ws, dir.path(), &[], Duration::from_secs(5)).await;
    assert_eq!(
        v.iter().map(|x| x.pass).collect::<Vec<_>>(),
        vec![true, true, false, false],
        "{v:?}"
    );
    assert!(v[0].reason.contains("files=2"), "{}", v[0].reason);
    assert!(
        v[0].reason.contains("[after/a.png, before.png]"),
        "{}",
        v[0].reason
    );
    let sha = |s: &str| s.split("sha256=").nth(1).unwrap()[..64].to_string();
    assert_eq!(sha(&v[0].reason), sha(&v[1].reason));
    assert!(v[2].reason.contains("empty directory"), "{}", v[2].reason);
    assert!(v[3].reason.contains("not found"), "{}", v[3].reason);
    // 中身が変われば合成ハッシュも変わる。
    std::fs::write(shots.join("before.png"), "B").unwrap();
    let v2 = plain_review(&task, &ws, dir.path(), &[], Duration::from_secs(5)).await;
    assert_ne!(sha(&v[0].reason), sha(&v2[0].reason));
}

/// ADR-0008 D2: `extras.human` に解決済みの `(pass, reason)` があれば、その内容がそのまま検証結果になる。
#[tokio::test]
async fn human_check_uses_resolved_verdict_from_extras() {
    let dir = tempfile::tempdir().unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let task = task_with(vec![Check::Human, Check::Human], dir.path());
    let mut human = HashMap::new();
    human.insert(0, (true, "approved by human".to_string()));
    human.insert(1, (false, "rejected by human: needs more work".to_string()));
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            human,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        out.verdicts.iter().map(|v| v.pass).collect::<Vec<_>>(),
        vec![true, false]
    );
    assert!(out.verdicts[0].reason.contains("approved by human"));
    assert!(out.verdicts[1].reason.contains("rejected by human"));
}

/// 同プロセスで `artifacts/review.json` を書く（または書かない）テスト用アダプタ。
struct StubReviewer {
    review_json: Option<String>,
    terminal: Terminal,
    seen: Mutex<Vec<RunRequest>>,
}

#[async_trait]
impl WorkerAdapter for StubReviewer {
    fn id(&self) -> &str {
        "stub-reviewer"
    }
    async fn run(
        &self,
        req: RunRequest,
        _run_id: &str,
        _limits: RunLimits,
        sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        sink.progress("judging");
        if let Some(json) = &self.review_json {
            std::fs::create_dir_all(req.workspace.join("artifacts")).unwrap();
            std::fs::write(req.artifacts_dir.join(REVIEW_FILE_NAME), json).unwrap();
        }
        self.seen.lock().unwrap().push(req);
        Ok(RunOutcome {
            terminal: self.terminal.clone(),
            exit_code: Some(0),
        })
    }
}

#[derive(Default)]
struct RecordingSink(Mutex<Vec<String>>);
impl EventSink for RecordingSink {
    fn progress(&self, msg: &str) {
        self.0.lock().unwrap().push(msg.to_string());
    }
    fn artifact(&self, _artifact: &ArtifactRef) {}
}

fn test_llm_route() -> task_worker::protocol::SelectedLlmRoute {
    task_worker::protocol::SelectedLlmRoute {
        harness_id: "h1".into(),
        source_id: "s1".into(),
        model_id: "m".into(),
        account_id: "a1".into(),
        endpoint: None,
        credential: None,
    }
}

pub(crate) fn reviewer_run(adapter: Arc<dyn WorkerAdapter>) -> ReviewerRun {
    ReviewerRun {
        cargo_target_dir: None,
        node: None,
        profile: None,
        skills: Vec::new(),
        adapter,
        llm_route: test_llm_route(),
        run_id: "rev-1".into(),
        limits: RunLimits {
            wall_clock: Duration::from_secs(5),
            idle_timeout: Duration::from_secs(5),
            kill_grace: Duration::from_millis(100),
        },
        sink: Box::new(RecordingSink::default()),
        hint: reviewer_hint(),
        subject_genre: None,
        session: None,
        session_diff: Vec::new(),
        token_budget: None,
        material: Default::default(),
    }
}

#[tokio::test]
async fn reviewer_uses_department_identity_and_profile_in_the_same_run() {
    let dir = tempfile::tempdir().unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let mut task = task_with(vec![Check::Reviewer], dir.path());
    task.assignee = Some("software-engineering".into());
    let adapter = Arc::new(StubReviewer {
        review_json: Some(
            r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"mergeable"}]}"#.into(),
        ),
        terminal: Terminal::Done {
            summary: "reviewed".into(),
            evidence: vec![],
            usage: None,
        },
        seen: Mutex::new(vec![]),
    });
    let mut run = reviewer_run(adapter.clone());
    run.cargo_target_dir = Some(dir.path().join("shared-target"));
    run.node = Some(task_worker::NodeContext {
        id: "engineering".into(),
        name: "Engineering".into(),
        brief: "部署の実装品質とマージ判断を担当".into(),
    });
    run.profile = Some(task_core::EffectiveProfile {
        node_id: "engineering".into(),
        policy: vec!["互換性を検査する".into()],
        ..Default::default()
    });
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            reviewer: Some(run),
            ..Default::default()
        },
    )
    .await;
    assert!(out.all_pass());
    let seen = adapter.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let req = &seen[0];
    assert_eq!(req.cargo_target_dir, Some(dir.path().join("shared-target")));
    assert_eq!(req.task.assignee.as_deref(), Some("engineering"));
    assert_eq!(req.context.node.as_ref().unwrap().id, "engineering");
    assert!(req.context.conversation.is_empty());
    assert!(req.context.organization.is_empty());
    let prompt =
        task_worker::claude_code::build_prompt(&req.task, &req.context, "review", "artifacts");
    assert!(prompt.contains("互換性を検査する"));
    assert!(prompt.contains("Engineering"));
}

/// 常に供給側失敗を返すレビュー用アダプタ。
struct ThrottledReviewer;

#[async_trait]
impl WorkerAdapter for ThrottledReviewer {
    fn id(&self) -> &str {
        "throttled"
    }
    async fn run(
        &self,
        _req: RunRequest,
        _run_id: &str,
        _limits: RunLimits,
        _sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        Err(AdapterError::Throttled {
            retry_after: Duration::from_secs(3),
        })
    }
}

/// ADR-0010 D5（P-29）: Reviewer run の供給側失敗は fail の判定にせず `provider_failure` として返す。
#[tokio::test]
async fn reviewer_provider_failure_is_reported_instead_of_failing_criteria() {
    let dir = tempfile::tempdir().unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let task = task_with(
        vec![
            Check::Command {
                cmd: "true".into(),
                expect_exit: 0,
            },
            Check::Reviewer,
        ],
        dir.path(),
    );
    let run = ReviewerRun {
        cargo_target_dir: None,
        node: None,
        profile: None,
        skills: Vec::new(),
        adapter: Arc::new(ThrottledReviewer),
        llm_route: test_llm_route(),
        run_id: "rev-x".into(),
        limits: RunLimits {
            wall_clock: Duration::from_secs(5),
            idle_timeout: Duration::from_secs(5),
            kill_grace: Duration::from_millis(100),
        },
        sink: Box::new(RecordingSink::default()),
        hint: reviewer_hint(),
        subject_genre: None,
        session: None,
        session_diff: Vec::new(),
        token_budget: None,
        material: Default::default(),
    };
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            reviewer: Some(run),
            ..Default::default()
        },
    )
    .await;
    let pf = out.provider_failure.expect("provider failure");
    assert_eq!(
        pf.outcome,
        Some(ProviderOutcome::Throttled {
            retry_after: Duration::from_secs(3)
        })
    );
    assert!(pf.message.contains("reviewer(rev-x)"), "{}", pf.message);
    // 決定的条件の判定だけが残り、Reviewer 条件の verdict は作らない。
    assert_eq!(
        out.verdicts
            .iter()
            .map(|v| v.criterion_idx)
            .collect::<Vec<_>>(),
        vec![0]
    );
}

#[tokio::test]
async fn reviewer_check_runs_review_task_through_adapter_and_reads_review_json() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("ok.txt"), "x").unwrap();
    // 前回のレビュー結果が残っていても消される。
    std::fs::create_dir_all(dir.path().join("artifacts")).unwrap();
    std::fs::write(
        dir.path().join("artifacts").join(REVIEW_FILE_NAME),
        r#"{"verdicts":[{"criterion":1,"pass":true,"reason":"stale"}]}"#,
    )
    .unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let task = task_with(
        vec![
            Check::Command {
                cmd: "test -f ok.txt".into(),
                expect_exit: 0,
            },
            Check::Reviewer,
            Check::Reviewer,
        ],
        dir.path(),
    );
    let adapter = Arc::new(StubReviewer {
        review_json: Some(
            r#"{"verdicts":[{"criterion":1,"pass":true,"reason":"looks right"},{"criterion":2,"pass":false,"reason":"missing docs"}]}"#
                .into(),
        ),
        terminal: Terminal::Done { summary: "reviewed".into(), evidence: vec![], usage: None },
        seen: Mutex::new(vec![]),
    });
    let produced = vec![ArtifactRef {
        name: "a".into(),
        path: "artifacts/a".into(),
        sha256: "0".into(),
        kind: "file".into(),
        declared: true,
    }];
    let subject = ReviewSubject {
        summary: "did the thing".into(),
        evidence: vec![Evidence {
            criterion: 0,
            command: Some("test -f ok.txt".into()),
            exit: Some(0),
            stdout_tail: None,
        }],
    };
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &produced,
        Duration::from_secs(5),
        ReviewExtras {
            subject: subject.clone(),
            plan: None,
            reviewer: Some(reviewer_run(adapter.clone())),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        out.verdicts
            .iter()
            .map(|v| (v.criterion_idx, v.pass))
            .collect::<Vec<_>>(),
        vec![(0, true), (1, true), (2, false)]
    );
    assert!(
        out.verdicts[1]
            .reason
            .contains("reviewer(rev-1): looks right"),
        "{}",
        out.verdicts[1].reason
    );
    assert!(out.verdicts[2].reason.contains("missing docs"));
    assert!(out.plan.is_none());
    // アダプタには合成 Review タスクと context.review が渡る。
    let seen = adapter.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let req = &seen[0];
    assert_eq!(req.task.kind, TaskKind::Review);
    assert_eq!(req.task.parent_id, Some(task.id));
    assert_eq!(req.task.acceptance.len(), 3);
    assert_eq!(req.task.worker_hint.tier, Tier::Standard);
    let review = req.context.review.as_ref().unwrap();
    assert_eq!(review.criteria, vec![1, 2]);
    assert_eq!(review.summary, "did the thing");
    assert_eq!(review.evidence.len(), 1);
    assert_eq!(req.context.inputs, produced);
}

#[tokio::test]
async fn reviewer_run_failure_or_missing_verdict_fails_reviewer_criteria() {
    let dir = tempfile::tempdir().unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let task = task_with(vec![Check::Reviewer, Check::Reviewer], dir.path());
    let subject = ReviewSubject::default();

    // done だが review.json が無い。
    let adapter = Arc::new(StubReviewer {
        review_json: None,
        terminal: Terminal::Done {
            summary: "s".into(),
            evidence: vec![],
            usage: None,
        },
        seen: Mutex::new(vec![]),
    });
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            subject: subject.clone(),
            plan: None,
            reviewer: Some(reviewer_run(adapter)),
            ..Default::default()
        },
    )
    .await;
    assert!(out.verdicts.iter().all(|v| !v.pass));
    assert!(
        out.verdicts[0].reason.contains("review.json not found"),
        "{}",
        out.verdicts[0].reason
    );

    // error 終端（`retryable = true`）: ADR-0054 D2（Phase 113）以降は「reviewer run 自身の
    // インフラ都合の失敗」として `fail_all` せず、`provider_failure = Some(.., outcome: None)` を
    // 返して判定を無効にする（ディスパッチャが `max_reviewer_retries` までやり直す。この層は
    // 回数を知らないので、この関数はやり直しの回数に関わらず常にこの形を返す）。
    let adapter = Arc::new(StubReviewer {
        review_json: Some(r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"x"},{"criterion":1,"pass":true,"reason":"y"}]}"#.into()),
        terminal: Terminal::Error { message: "boom".into(), retryable: true, usage: None, },
        seen: Mutex::new(vec![]),
    });
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            subject: subject.clone(),
            plan: None,
            reviewer: Some(reviewer_run(adapter)),
            ..Default::default()
        },
    )
    .await;
    assert!(out.verdicts.is_empty(), "{:?}", out.verdicts);
    let pf = out.provider_failure.expect("provider failure");
    assert_eq!(pf.outcome, None);
    assert!(pf.message.contains("boom"), "{}", pf.message);

    // error 終端（`retryable = false`）: 直り得ないと分かっている失敗は、従来どおりその場で
    // reviewer 条件を不合格にする（やり直しても直らないので待たせない）。
    let adapter = Arc::new(StubReviewer {
        review_json: Some(r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"x"},{"criterion":1,"pass":true,"reason":"y"}]}"#.into()),
        terminal: Terminal::Error { message: "settings not found".into(), retryable: false, usage: None, },
        seen: Mutex::new(vec![]),
    });
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            subject: subject.clone(),
            plan: None,
            reviewer: Some(reviewer_run(adapter)),
            ..Default::default()
        },
    )
    .await;
    assert!(out.provider_failure.is_none());
    assert!(
        out.verdicts
            .iter()
            .all(|v| !v.pass && v.reason.contains("settings not found"))
    );

    // 判定の欠落（criterion 1 が無い）。
    let adapter = Arc::new(StubReviewer {
        review_json: Some(r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"x"}]}"#.into()),
        terminal: Terminal::Done {
            summary: "s".into(),
            evidence: vec![],
            usage: None,
        },
        seen: Mutex::new(vec![]),
    });
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            subject: subject.clone(),
            plan: None,
            reviewer: Some(reviewer_run(adapter)),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        out.verdicts.iter().map(|v| v.pass).collect::<Vec<_>>(),
        vec![true, false]
    );
    assert!(
        out.verdicts[1]
            .reason
            .contains("no verdict for criterion 1")
    );

    // reviewer run が無い（ディスパッチャが供給できなかった）。
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            subject: subject.clone(),
            plan: None,
            reviewer: None,
            ..Default::default()
        },
    )
    .await;
    assert!(
        out.verdicts
            .iter()
            .all(|v| !v.pass && v.reason.contains("no reviewer run"))
    );
}

#[tokio::test]
async fn plan_kind_adds_implicit_plan_file_verdict() {
    let dir = tempfile::tempdir().unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let mut task = task_with(vec![], dir.path());
    task.kind = TaskKind::Plan;
    let check = PlanCheck {
        depth: 1,
        limits: PlanLimits::default(),
        genres: vec![],
        repos: vec![],
    };

    // ファイル無し。
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            plan: Some(check.clone()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(out.verdicts.len(), 1);
    assert_eq!(out.verdicts[0].criterion_idx, 0);
    assert!(!out.verdicts[0].pass);
    assert!(out.verdicts[0].reason.contains("plan.json not found"));
    assert!(out.plan.is_none());

    // 不正（依存が範囲外）。
    std::fs::create_dir_all(dir.path().join("artifacts")).unwrap();
    std::fs::write(
        dir.path().join("artifacts").join(PLAN_FILE_NAME),
        r#"{"tasks":[{"title":"a","objective":"o","acceptance":[{"text":"c","check":{"type":"command","cmd":"true","expect_exit":0}}],"depends_on":[5]}]}"#,
    )
    .unwrap();
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            plan: Some(check.clone()),
            ..Default::default()
        },
    )
    .await;
    assert!(!out.verdicts[0].pass);
    assert!(
        out.verdicts[0].reason.contains("out of range"),
        "{}",
        out.verdicts[0].reason
    );

    // 妥当。acceptance に Command 条件があれば idx 0、plan は idx 1。
    // ADR-0067 D2: `human` チェックには artifacts か知識ベースの参照が要る。
    std::fs::write(
        dir.path().join("artifacts").join(PLAN_FILE_NAME),
        r#"{"tasks":[{"title":"a","objective":"o","acceptance":[{"text":"c","check":{"type":"reviewer"}}]},{"title":"b","objective":"o","acceptance":[{"text":"c","check":{"type":"human"}},{"text":"d","check":{"type":"artifact_exists","name":"result.md"}}],"depends_on":[0]}]}"#,
    )
    .unwrap();
    task.acceptance.push(Criterion {
        text: "c".into(),
        check: Check::Command {
            cmd: "true".into(),
            expect_exit: 0,
        },
    });
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            plan: Some(check.clone()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        out.verdicts
            .iter()
            .map(|v| (v.criterion_idx, v.pass))
            .collect::<Vec<_>>(),
        vec![(0, true), (1, true)]
    );
    assert!(out.verdicts[1].reason.contains("2 tasks"));
    assert_eq!(out.plan.unwrap().tasks.len(), 2);
}

/// ADR-0117 D1/D2: reviewer の `RunRequest` に人の決定・回答と、先に workspace で実行した決定的 check の
/// 結果が入り、review プロンプトの節にも出る。
#[tokio::test]
async fn review_passes_human_decisions_and_check_results_to_reviewer() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("ok.txt"), "x").unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let task = task_with(
        vec![
            Check::Command {
                cmd: "test -f ok.txt".into(),
                expect_exit: 0,
            },
            Check::Reviewer,
        ],
        dir.path(),
    );
    let adapter = Arc::new(StubReviewer {
        review_json: Some(
            r#"{"verdicts":[{"criterion":1,"pass":true,"reason":"scope follows the decision"}]}"#
                .into(),
        ),
        terminal: Terminal::Done {
            summary: "reviewed".into(),
            evidence: vec![],
            usage: None,
        },
        seen: Mutex::new(vec![]),
    });
    let decision = task_worker::protocol::ReviewDecision {
        task_id: task.id,
        key: "adr-place".into(),
        question: "ADR をどこに置くか".into(),
        option: "a".into(),
        option_label: "ADR は docs/adr に置く".into(),
        note: Some("範囲を docs/adr まで広げる".into()),
    };
    let answer = task_worker::Answer {
        question: "PROGRESS も更新するか".into(),
        answer: "する".into(),
    };
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            reviewer: Some(reviewer_run(adapter.clone())),
            human_inputs: ReviewHumanInputs {
                decisions: vec![decision.clone()],
                answers: vec![answer.clone()],
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .await;
    assert!(out.all_pass(), "{:?}", out.verdicts);
    let seen = adapter.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let req = &seen[0];
    // worker run 用の `RunContext.answers` は使わない。
    assert!(req.context.answers.is_empty());
    let review = req.context.review.as_ref().unwrap();
    assert_eq!(review.decisions, vec![decision]);
    assert_eq!(review.answers, vec![answer]);
    assert_eq!(review.checks.len(), 1);
    let check = &review.checks[0];
    assert_eq!(check.criterion, Some(0));
    assert_eq!(check.kind, "command");
    assert_eq!(check.cmd.as_deref(), Some("test -f ok.txt"));
    assert!(check.pass);
    let prompt =
        task_worker::claude_code::build_prompt(&req.task, &req.context, "review", "artifacts");
    assert!(prompt.contains("## Human decisions and answers (authoritative)"));
    assert!(prompt.contains("ADR は docs/adr に置く"));
    assert!(prompt.contains("範囲を docs/adr まで広げる"));
    assert!(prompt.contains("PROGRESS も更新するか"));
    assert!(prompt.contains("## Deterministic checks already executed by celeris"));
    assert!(prompt.contains("test -f ok.txt"));
}

/// ADR-0117 D2: 暗黙の条件（`workspace.toml` の check）も kind と cmd 付きで渡り、理由は末尾 1000 文字に切る。
#[test]
fn deterministic_check_results_cover_implicit_checks_and_truncate_reasons() {
    let dir = tempfile::tempdir().unwrap();
    let task = task_with(vec![Check::Reviewer], dir.path());
    let long = format!("{}END", "あ".repeat(2000));
    let verdicts = vec![Verdict {
        criterion_idx: 1,
        pass: true,
        reason: long,
        repair_hint: None,
    }];
    let mut implicit = HashMap::new();
    implicit.insert(1, ("repo_check", Some("cargo test".to_string())));
    let out = deterministic_check_results(&task, &verdicts, &implicit);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].criterion, None);
    assert_eq!(out[0].kind, "repo_check");
    assert_eq!(out[0].cmd.as_deref(), Some("cargo test"));
    assert_eq!(out[0].reason.chars().count(), 1000);
    assert!(out[0].reason.ends_with("END"));
}

/// reviewer の process は run 専用の `TMPDIR` を受け取り、drop で消える。
#[test]
fn reviewer_run_gets_a_run_tmpdir_that_is_removed_on_drop() {
    struct EnvAdapter;
    #[async_trait]
    impl WorkerAdapter for EnvAdapter {
        fn id(&self) -> &str {
            "env-adapter"
        }
        async fn run(
            &self,
            _req: RunRequest,
            _run_id: &str,
            _limits: RunLimits,
            _sink: &dyn EventSink,
        ) -> Result<RunOutcome, AdapterError> {
            Err(AdapterError::Other("unused".into()))
        }
        fn configure(&self, settings: &task_worker::AdapterSettings) -> task_worker::Configured {
            settings.configured(&[task_worker::AdapterSetting::Env], || Arc::new(EnvAdapter))
        }
    }
    let ws = tempfile::tempdir().unwrap();
    let base: Arc<dyn WorkerAdapter> = Arc::new(EnvAdapter);
    let (adapter, tmp) = with_run_tmpdir(&base, ws.path(), "rev1");
    let tmp = tmp.expect("run tmpdir");
    let dir = tmp.path().to_path_buf();
    assert!(dir.is_dir());
    // 包んだ adapter は TMPDIR・TMP・TEMP を持つ（元の adapter とは別物）。
    assert_eq!(adapter.id(), "env-adapter");
    let env = tmp.env();
    for key in ["TMPDIR", "TMP", "TEMP"] {
        assert!(
            env.iter()
                .any(|(k, v)| k == key && v == &dir.display().to_string())
        );
    }
    drop(tmp);
    assert!(!dir.exists());
}

async fn review_with_repo_checks(
    task: &Task,
    ws: &ScriptedWorkspace,
    dir: &Path,
    repo_checks: &[&str],
    reusable: &[&str],
) -> ReviewOutcome {
    review_task(
        task,
        ws,
        dir,
        &dir.join("artifacts"),
        &[],
        Duration::from_secs(60),
        ReviewExtras {
            repo_checks: vec![RequiredRepoChecks {
                binding: None,
                commands: Ok(repo_checks.iter().map(|c| (*c).to_string()).collect()),
                reusable: reusable.iter().map(|c| (*c).to_string()).collect(),
                workspace: None,
                health: None,
            }],
            ..ReviewExtras::default()
        },
    )
    .await
}

/// ADR 2026-10-23-required-checks-bound-to-candidate: acceptance の command は workspace.toml の必須検査を置き換えない。
/// 同じ cmd（exit 0）は重複して走らせず、acceptance の判定を必須検査の結果にする。
#[tokio::test]
async fn acceptance_command_does_not_replace_the_repo_checks() {
    let dir = tempfile::tempdir().unwrap();
    let task = task_with(
        vec![Check::Command {
            cmd: "acc".into(),
            expect_exit: 0,
        }],
        dir.path(),
    );
    let ws = ScriptedWorkspace::default();
    ws.push("acc", exec_ok(0));
    ws.push("repo-a", exec_ok(0));
    let outcome = review_with_repo_checks(&task, &ws, dir.path(), &["repo-a", "acc"], &[]).await;
    assert!(outcome.all_pass());
    let calls: Vec<String> = ws
        .calls
        .lock()
        .unwrap()
        .iter()
        .map(|c| c.0.clone())
        .collect();
    assert_eq!(calls, vec!["repo-a".to_string(), "acc".to_string()]);
    let results: Vec<(&str, bool)> = outcome.required_checks[0]
        .results
        .iter()
        .map(|r| (r.cmd.as_str(), r.pass))
        .collect();
    assert_eq!(results, vec![("repo-a", true), ("acc", true)]);

    // 必須検査が落ちれば、acceptance が全部通っても不合格。
    let ws = ScriptedWorkspace::default();
    ws.push("acc", exec_ok(0));
    ws.push("repo-a", exec_ok(1));
    let outcome = review_with_repo_checks(&task, &ws, dir.path(), &["repo-a"], &[]).await;
    assert!(!outcome.all_pass());
    assert!(
        outcome.required_checks[0]
            .results
            .iter()
            .any(|r| r.cmd == "repo-a" && !r.pass)
    );
}

/// 同じ束縛で合格済みの必須検査は再実行せず再利用する（再利用の印が証跡に残る）。落ちた検査は再利用されない。
#[tokio::test]
async fn bound_passes_are_reused_without_running_the_check_again() {
    let dir = tempfile::tempdir().unwrap();
    let task = task_with(vec![], dir.path());
    let ws = ScriptedWorkspace::default();
    ws.push("repo-b", exec_ok(0));
    let outcome =
        review_with_repo_checks(&task, &ws, dir.path(), &["repo-a", "repo-b"], &["repo-a"]).await;
    assert!(outcome.all_pass());
    let calls: Vec<String> = ws
        .calls
        .lock()
        .unwrap()
        .iter()
        .map(|c| c.0.clone())
        .collect();
    assert_eq!(calls, vec!["repo-b".to_string()]);
    let reused: Vec<(&str, &str)> = outcome.required_checks[0]
        .results
        .iter()
        .map(|r| (r.cmd.as_str(), r.summary.as_str()))
        .collect();
    assert_eq!(reused[0], ("repo-a", "reused"));
    assert!(outcome.required_checks[0].results.iter().all(|r| r.pass));
}

#[tokio::test]
async fn acceptance_and_required_command_execute_once_and_share_bound_reuse() {
    let dir = tempfile::tempdir().unwrap();
    let task = task_with(
        vec![
            Check::Command {
                cmd: "same".into(),
                expect_exit: 0,
            },
            Check::Command {
                cmd: "same".into(),
                expect_exit: 0,
            },
        ],
        dir.path(),
    );
    let ws = ScriptedWorkspace::default();
    ws.push("same", exec_ok(0));
    let outcome = review_with_repo_checks(&task, &ws, dir.path(), &["same"], &[]).await;
    assert!(outcome.all_pass());
    assert_eq!(ws.calls.lock().unwrap().len(), 1);
    let ws = ScriptedWorkspace::default();
    let outcome = review_with_repo_checks(&task, &ws, dir.path(), &["same"], &["same"]).await;
    assert!(outcome.all_pass());
    assert!(ws.calls.lock().unwrap().is_empty());
    assert_eq!(outcome.required_checks[0].results[0].summary, "reused");
}

#[tokio::test]
async fn each_repository_runs_its_own_checks_and_cannot_share_another_repos_pass() {
    let dir = tempfile::tempdir().unwrap();
    let task = task_with(
        vec![Check::Command {
            cmd: "same".into(),
            expect_exit: 0,
        }],
        dir.path(),
    );
    let first = ScriptedWorkspace::default();
    // The second workspace has an independently failing command with the same name.
    let second = ScriptedWorkspace::default();
    second.push("same", exec_ok(1));
    let first_id = RepoId::new();
    let second_id = RepoId::new();
    let binding = |repo_id| {
        Some(RequiredCheckBinding {
            repo_id,
            target_sha: "t".into(),
            reviewed_sha: "c".into(),
        })
    };
    let outcome = review_task(
        &task,
        &first,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(60),
        ReviewExtras {
            repo_checks: vec![
                RequiredRepoChecks {
                    binding: binding(first_id),
                    commands: Ok(vec!["same".into()]),
                    reusable: ["same".into()].into_iter().collect(),
                    workspace: None,
                    health: None,
                },
                RequiredRepoChecks {
                    binding: binding(second_id),
                    commands: Ok(vec!["same".into()]),
                    reusable: Default::default(),
                    workspace: Some(Box::new(second)),
                    health: None,
                },
            ],
            ..Default::default()
        },
    )
    .await;
    assert!(first.calls.lock().unwrap().is_empty());
    assert!(!outcome.all_pass());
    assert_eq!(outcome.required_checks.len(), 2);
    assert_eq!(
        outcome.required_checks[0].binding.as_ref().unwrap().repo_id,
        first_id
    );
    assert_eq!(
        outcome.required_checks[1].binding.as_ref().unwrap().repo_id,
        second_id
    );
    assert!(outcome.required_checks[0].results[0].pass);
    assert!(!outcome.required_checks[1].results[0].pass);
}

#[tokio::test]
async fn unreadable_second_repository_definition_fails_review_without_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let task = task_with(vec![], dir.path());
    let ws = ScriptedWorkspace::default();
    let outcome = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(60),
        ReviewExtras {
            repo_checks: vec![RequiredRepoChecks {
                binding: Some(RequiredCheckBinding {
                    repo_id: RepoId::new(),
                    target_sha: "t".into(),
                    reviewed_sha: "c".into(),
                }),
                commands: Err("definition unavailable".into()),
                reusable: Default::default(),
                workspace: None,
                health: None,
            }],
            ..Default::default()
        },
    )
    .await;
    assert!(!outcome.all_pass());
    assert!(outcome.required_checks[0].binding.is_none());
}

/// ADR 2026-11-05-phase3-p0e: `Check::Command` の exit・timeout・合否が構造化して返る。落ちたら reviewer は起きない。
#[tokio::test]
async fn command_checks_are_recorded_with_exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("present.txt"), "x").unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let task = task_with(
        vec![
            Check::Command {
                cmd: "test -f present.txt".into(),
                expect_exit: 0,
            },
            Check::Command {
                cmd: "exit 7".into(),
                expect_exit: 0,
            },
            Check::Reviewer,
        ],
        dir.path(),
    );
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(120),
        ReviewExtras::default(),
    )
    .await;
    let record = |idx: usize, cmd: &str, exit: i32, pass: bool| CommandCheckRecord {
        criterion_idx: idx,
        cmd: cmd.into(),
        expect_exit: 0,
        exit: Some(exit),
        timed_out: false,
        pass,
        goal_grader: None,
    };
    assert_eq!(
        out.command_checks,
        vec![
            record(0, "test -f present.txt", 0, true),
            record(1, "exit 7", 7, false),
        ]
    );
    assert!(!out.verdicts[2].pass, "{:?}", out.verdicts[2]);
    assert!(out.reviewer_run.is_none());
}

/// timeout は `exit` が無く `timed_out` が真（`ScriptedWorkspace` は使わず、再試行の後の結果を見る）。
#[tokio::test]
async fn command_check_timeout_is_recorded_without_exit() {
    let dir = tempfile::tempdir().unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let task = task_with(
        vec![Check::Command {
            cmd: "sleep 30".into(),
            expect_exit: 0,
        }],
        dir.path(),
    );
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_millis(100),
        ReviewExtras::default(),
    )
    .await;
    assert_eq!(out.command_checks.len(), 1);
    assert_eq!(out.command_checks[0].exit, None);
    assert!(out.command_checks[0].timed_out);
    assert!(!out.command_checks[0].pass);
}

/// 必須検査の結果を acceptance の同じ command に使うときも記録が残る。再実行した必須検査は exit を写し、
/// 合格を再利用した必須検査は実行していないので `exit` が無い。
#[tokio::test]
async fn acceptance_command_shared_with_a_repo_check_keeps_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let task = task_with(
        vec![
            Check::Command {
                cmd: "exit 4".into(),
                expect_exit: 0,
            },
            Check::Command {
                cmd: "already-passed".into(),
                expect_exit: 0,
            },
        ],
        dir.path(),
    );
    let out = review_task(
        &task,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(120),
        ReviewExtras {
            repo_checks: vec![RequiredRepoChecks {
                binding: None,
                commands: Ok(vec!["exit 4".into(), "already-passed".into()]),
                reusable: ["already-passed".to_string()].into_iter().collect(),
                workspace: None,
                health: None,
            }],
            ..ReviewExtras::default()
        },
    )
    .await;
    assert_eq!(out.command_checks.len(), 2, "{:?}", out.command_checks);
    assert_eq!(out.command_checks[0].exit, Some(4));
    assert!(!out.command_checks[0].pass);
    assert_eq!(out.command_checks[1].exit, None);
    assert!(out.command_checks[1].pass);
}

/// ADR 2026-11-06-misplaced-report-recovery-generalized D3: reviewer が期待 path ではなく cwd からの相対
/// path（repo の中の `artifacts/review.json` 等）に判定を書く adapter。`strays` は workspace 相対。
struct StrayReviewer {
    strays: Vec<&'static str>,
    review_json: &'static str,
}

#[async_trait]
impl WorkerAdapter for StrayReviewer {
    fn id(&self) -> &str {
        "stray-reviewer"
    }
    async fn run(
        &self,
        req: RunRequest,
        _run_id: &str,
        _limits: RunLimits,
        _sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        for rel in &self.strays {
            let path = req.workspace.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, self.review_json).unwrap();
        }
        Ok(RunOutcome {
            terminal: Terminal::Done {
                summary: "reviewed".into(),
                evidence: vec![],
                usage: None,
            },
            exit_code: Some(0),
        })
    }
}

async fn review_with_strays(dir: &Path, strays: Vec<&'static str>) -> Vec<Verdict> {
    let ws = LocalWorkspace::new(dir);
    let task = task_with(vec![Check::Reviewer, Check::Reviewer], dir);
    let adapter = Arc::new(StrayReviewer {
        strays,
        review_json: r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"c0 ok"},{"criterion":1,"pass":false,"reason":"c1 missing"}]}"#,
    });
    review_task(
        &task,
        &ws,
        dir,
        &dir.join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            reviewer: Some(reviewer_run(adapter)),
            ..Default::default()
        },
    )
    .await
    .verdicts
}

/// 01M6QZ031R: reviewer が `cat > artifacts/review.json` を repo の worktree で実行し、判定が
/// `repos/<name>/artifacts/review.json` に落ちた。run 中に書かれた 1 件は期待 path へ回収され、
/// 中身の判定（pass と fail の両方）がそのまま criteria に採られる。誤配置元は残る。
#[tokio::test]
async fn a_review_json_misplaced_in_the_repo_is_recovered_and_judged() {
    let dir = tempfile::tempdir().unwrap();
    let verdicts = review_with_strays(
        dir.path(),
        vec!["repos/agent-platform/artifacts/review.json"],
    )
    .await;
    assert_eq!(
        verdicts.iter().map(|v| v.pass).collect::<Vec<_>>(),
        vec![true, false],
        "{verdicts:?}"
    );
    assert!(
        verdicts[0].reason.contains("c0 ok"),
        "{}",
        verdicts[0].reason
    );
    assert!(
        verdicts[1].reason.contains("c1 missing"),
        "{}",
        verdicts[1].reason
    );
    assert!(
        dir.path()
            .join("artifacts")
            .join(REVIEW_FILE_NAME)
            .is_file()
    );
    assert!(
        dir.path()
            .join("repos/agent-platform/artifacts/review.json")
            .is_file()
    );
}

/// 複数件の誤配置は推測しない: 全 criteria が `review.json misplaced` で不合格、期待 path は空のまま。
#[tokio::test]
async fn several_misplaced_review_jsons_fail_every_criterion() {
    let dir = tempfile::tempdir().unwrap();
    let verdicts = review_with_strays(
        dir.path(),
        vec![
            "repos/agent-platform/artifacts/review.json",
            "repos/other/artifacts/review.json",
        ],
    )
    .await;
    assert_eq!(verdicts.len(), 2);
    for v in &verdicts {
        assert!(!v.pass);
        assert!(v.reason.contains("review.json misplaced:"), "{}", v.reason);
        assert!(
            v.reason.contains("reports were not adopted"),
            "{}",
            v.reason
        );
    }
    assert!(!dir.path().join("artifacts").join(REVIEW_FILE_NAME).exists());
}

/// 0 件と、run 開始より古い 1 件（前の run の残り）は従来どおり `not found or unreadable` で不合格。
#[tokio::test]
async fn zero_or_a_stale_misplaced_review_json_keeps_the_not_found_failure() {
    let dir = tempfile::tempdir().unwrap();
    let verdicts = review_with_strays(dir.path(), vec![]).await;
    assert!(
        verdicts
            .iter()
            .all(|v| !v.pass && v.reason.contains("review.json not found or unreadable")),
        "{verdicts:?}"
    );

    let dir = tempfile::tempdir().unwrap();
    let stale = dir
        .path()
        .join("repos/agent-platform/artifacts/review.json");
    std::fs::create_dir_all(stale.parent().unwrap()).unwrap();
    std::fs::write(
        &stale,
        r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"old"},{"criterion":1,"pass":true,"reason":"old"}]}"#,
    )
    .unwrap();
    std::fs::File::options()
        .write(true)
        .open(&stale)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    let verdicts = review_with_strays(dir.path(), vec![]).await;
    assert!(
        verdicts
            .iter()
            .all(|v| !v.pass && v.reason.contains("review.json not found or unreadable")),
        "{verdicts:?}"
    );
    assert!(!dir.path().join("artifacts").join(REVIEW_FILE_NAME).exists());
}

/// ADR 2026-11-17-boundary-change-risk-review D3・付記 (i): final review の request は覆われない組の要求を `diff_design`
/// にだけ載せ、`design`（採用前の計画の設計 review の run の欄）は付けない。既存の試験は `diff_design` を常に `None` で
/// 組むので、材料の要求が request に届くこと・`design` に紛れないことを検出できない。
#[test]
fn review_risk_final_review_sets_diff_design_not_design() {
    use task_core::design_review::{RiskAssessment, RiskLevel};
    let asked = Box::new(task_worker::protocol::DesignReviewRequest {
        owner_rows: Vec::new(),
        brief: None,
        plan_summary: "repo r: a..b: 1 file（+1 −1）\n".into(),
        risk: RiskAssessment {
            level: RiskLevel::High,
            reasons: vec!["path_class:authz:crates/task-api/src/middleware.rs".into()],
        },
        review_policy: None,
    });
    let context = ReviewHumanContext {
        inputs: ReviewHumanInputs::default(),
        checks: Vec::new(),
        policy_violations: Vec::new(),
        critic: None,
        goal_grader: None,
    };
    let material = FinalReviewMaterial {
        health: None,
        diff_design: Some(asked.clone()),
    };
    let request = context.into_request(&ReviewSubject::default(), &[0], material);
    assert!(request.design.is_none());
    assert_eq!(request.diff_design, Some(asked));
    assert_eq!(request.criteria, vec![0]);
}

/// `prompt_full_objective_*` の印。3,000 文字の objective の末尾に付ける。
pub(crate) const FULL_OBJECTIVE_TAIL: &str = "END-OF-REVIEW-OBJECTIVE";
/// `prompt_full_objective_*` の印。3,000 文字の受入条件の text の末尾に付ける。
pub(crate) const FULL_ACCEPTANCE_TAIL: &str = "END-OF-REVIEW-ACCEPTANCE";

/// `prompt_full_objective_*` の対象 task: 3,000 文字の objective の末尾に [`FULL_OBJECTIVE_TAIL`]、3 件の受入条件（最後は
/// 3,000 文字の text の末尾に [`FULL_ACCEPTANCE_TAIL`]）。check は全て reviewer（決定的な検査を走らせない）。
pub(crate) fn long_objective_subject(dir: &Path) -> Task {
    let mut task = task_with(vec![Check::Reviewer, Check::Reviewer, Check::Reviewer], dir);
    task.title = "long objective".into();
    task.objective = format!("{}{FULL_OBJECTIVE_TAIL}", "あ".repeat(3000));
    let texts = [
        "ACC-ZERO test-affected と clippy と fmt が通る".to_string(),
        "ACC-ONE 進捗の file が status: done".to_string(),
        format!("{}{FULL_ACCEPTANCE_TAIL}", "い".repeat(3000)),
    ];
    for (criterion, text) in task.acceptance.iter_mut().zip(texts) {
        criterion.text = text;
    }
    task
}

/// reviewer の prompt に対象 task の objective の全文（末尾の印まで）と、全受入条件の text が `{i}. {text}` の行で
/// 「Acceptance criteria of the task under review」の節に載ることを確かめる。失敗の表示は prompt の全文でなく、
/// 印の有無と objective の節の末尾だけにする（3,000 文字を 2 回出さない）。
#[track_caller]
pub(crate) fn assert_review_prompt_keeps_subject(prompt: &str, subject: &Task, label: &str) {
    let objective_tail: String = prompt
        .split_once("## Objective\n")
        .map(|(_, rest)| rest.lines().next().unwrap_or_default())
        .unwrap_or_default()
        .chars()
        .rev()
        .take(40)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    assert!(
        prompt.contains(FULL_OBJECTIVE_TAIL),
        "{label}: the objective tail mark is missing (objective line ends with {objective_tail:?})"
    );
    assert!(
        prompt.contains(&format!("## Objective\n{}\n", subject.objective)),
        "{label}: the objective is not in the prompt in full (ends with {objective_tail:?})"
    );
    let lines: String = subject
        .acceptance
        .iter()
        .enumerate()
        .map(|(i, c)| format!("{i}. {}\n", c.text))
        .collect();
    assert!(
        prompt.contains(&format!(
            "## Acceptance criteria of the task under review\n{lines}\n"
        )),
        "{label}: an acceptance criterion is missing or truncated (tail mark present: {})",
        prompt.contains(FULL_ACCEPTANCE_TAIL)
    );
}

/// 不変条件（ADR 2026-11-19-planner-reviewer-prompt-coverage D2）: final review の reviewer の prompt
/// （`synthetic_review_task` で対象 task の objective と acceptance を写した `Review` task を、design の無い
/// `ReviewRequest` の `RunContext` で `claude_code::build_prompt` に渡したもの）に、3,000 文字の objective の末尾の印と、
/// 全受入条件の text（3,000 文字の text の末尾の印を含む）が切れずに載る。reviewer は依頼の末尾まで読んで判定する。
/// 既存の試験で検出できない理由: `prompt_boundary_worker_and_planner_get_class_rule_invariants_and_dependency_rule`
/// （task-worker）は 3,000 文字の objective の末尾の印を worker の prompt にしか当てず、`synthetic_review_task` を通らない。
/// review の既存の試験（`synthetic_review_task_inherits_the_subjects_project_milestone_and_assignee`・
/// `reviewer_uses_department_identity_and_profile_in_the_same_run` など）は objective が 1 文字の `task_with` の task しか
/// 使わないので、`synthetic_review_task` が objective や受入条件を途中で切っても落ちない。
#[test]
fn prompt_full_objective_final_review_keeps_objective_tail_and_every_criterion() {
    let dir = tempfile::tempdir().unwrap();
    let subject = long_objective_subject(dir.path());
    let review = synthetic_review_task(&subject, "rev-tail", &reviewer_hint());
    let context = RunContext {
        review: Some(ReviewRequest::default()),
        ..RunContext::default()
    };
    let prompt = task_worker::claude_code::build_prompt(&review, &context, "rev-tail", "artifacts");
    assert_review_prompt_keeps_subject(&prompt, &subject, "final review");
}

/// 不変条件（ADR 2026-11-19-planner-reviewer-prompt-coverage D2）: final review の run（`review_task` →
/// `run_reviewer_inner`）が reviewer の adapter に渡す `RunRequest` から組んだ prompt にも、3,000 文字の objective の末尾の
/// 印と全受入条件の text が載る。`run_reviewer_inner` が `synthetic_review_task` の後で task を組み直しても、ここで落ちる。
/// 既存の試験で検出できない理由: `reviewer_uses_department_identity_and_profile_in_the_same_run` などは同じ経路で
/// `RunRequest` を捕まえるが、objective が 1 文字の task なので末尾の欠落を見ない。`prompt_boundary_` は review の
/// 経路を通らない。
#[tokio::test]
async fn prompt_full_objective_final_review_run_passes_the_tail_to_the_reviewer() {
    let dir = tempfile::tempdir().unwrap();
    let ws = LocalWorkspace::new(dir.path());
    let subject = long_objective_subject(dir.path());
    let adapter = Arc::new(StubReviewer {
        review_json: Some(
            r#"{"verdicts":[{"criterion":0,"pass":true,"reason":"ok"},{"criterion":1,"pass":true,"reason":"ok"},{"criterion":2,"pass":true,"reason":"ok"}]}"#.into(),
        ),
        terminal: Terminal::Done {
            summary: "reviewed".into(),
            evidence: vec![],
            usage: None,
        },
        seen: Mutex::new(vec![]),
    });
    let out = review_task(
        &subject,
        &ws,
        dir.path(),
        &dir.path().join("artifacts"),
        &[],
        Duration::from_secs(5),
        ReviewExtras {
            reviewer: Some(reviewer_run(adapter.clone())),
            ..Default::default()
        },
    )
    .await;
    assert!(out.all_pass(), "{:?}", out.verdicts);
    let seen = adapter.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let req = &seen[0];
    assert!(
        req.context
            .review
            .as_ref()
            .is_some_and(|review| review.design.is_none()),
        "the final review request must not carry a plan design review"
    );
    let prompt =
        task_worker::claude_code::build_prompt(&req.task, &req.context, "review", "artifacts");
    assert_review_prompt_keeps_subject(&prompt, &subject, "final review run");
}
