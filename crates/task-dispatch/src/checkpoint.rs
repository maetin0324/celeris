//! ADR-0072 D8（Phase E1）: daemon が決定的に集める「事実」（mechanical checkpoint）。
//!
//! ここは git の読み取りと `<artifacts_dir>/checkpoint.json` の読み込みだけを行う I/O 層で、
//! 合成そのもの（[`task_core::merge_checkpoint`]）は task-core の純粋関数に任せる（ADR-0001 D2）。

use std::path::Path;

use task_core::{CheckpointFileChange, CheckpointTestRun, MechanicalCheckpoint, RepoState};

/// D8: `tests_run` の上限（この run の tool_use から拾う件数）。
pub const MAX_MECHANICAL_TESTS: usize = 10;
/// D8: `recent_activity` の上限（直近の tool_use 行数）。
pub const MAX_RECENT_ACTIVITY: usize = 20;

/// worker が書いた `<artifacts_dir>/checkpoint.json` を読む（無い・読めない・schema 違反は `None`。
/// D8: 「schema 違反のときは mechanical だけで作る」）。
pub fn read_worker_checkpoint(artifacts_dir: &Path) -> Option<task_core::WorkerCheckpointInput> {
    let text = std::fs::read_to_string(artifacts_dir.join("checkpoint.json")).ok()?;
    task_core::parse_worker_checkpoint(&text)
}

/// D8: `repo_state` / `files_changed`（git の読み取り。既存の `task_ops::changes` を再利用する）。
/// `cwd` が無い・git リポジトリでない（U9: remote の worktree は対象外）ときは空。
pub fn gather_repo_facts(
    cwd: Option<&Path>,
    branch: &str,
) -> (Option<RepoState>, Vec<CheckpointFileChange>) {
    gather_repo_facts_from(cwd, branch, None)
}

/// ADR 2026-12-13-tick-git-nfs-stall §26 付記 review-repair: 最終 review の不合格の修復の objective に載せる diff_stat を
/// 読む作業ツリーと branch。tick（`spawn_review`）が DB と path から決め（git なし）、review の非同期 task が
/// [`RepairFactsSite::read`] で読む（判定の適用の tick は git を起こさない）。
#[derive(Debug, Clone, Default)]
pub struct RepairFactsSite {
    cwd: Option<std::path::PathBuf>,
    branch: String,
}

impl RepairFactsSite {
    /// 以前の `try_review_repair` と同じ選び方（先頭の repo の作業ツリーと branch。無ければ空で、読みは `None`）。
    pub fn of(workspaces: Option<&task_worker::TaskWorkspaces>) -> Self {
        RepairFactsSite {
            cwd: workspaces.and_then(|w| w.cwd()).map(Path::to_path_buf),
            branch: (workspaces.and_then(|w| w.repos.first()))
                .and_then(|r| r.branch())
                .unwrap_or_default()
                .to_string(),
        }
    }

    /// 段の統合の検査の修復の材料（ADR 2026-12-13-tick-git-nfs-stall §26 付記 phase-health）。以前の
    /// `schedule_integration_check_repair` と同じ選び方（先頭の git の repo の作業ツリーと branch。無ければ空で、読みは `None`）。
    /// 統合の開始の tick が決め、統合の非同期 task が [`RepairFactsSite::read`] で読む。
    pub fn of_first_git_repo(workspaces: &task_worker::TaskWorkspaces) -> Self {
        let repo = workspaces.repos.iter().find(|r| r.is_git());
        RepairFactsSite {
            cwd: repo.map(|r| r.dir.clone()),
            branch: repo
                .and_then(|r| r.branch())
                .unwrap_or_default()
                .to_string(),
        }
    }

    /// 判定の適用が修復を試みうる review（`needed`。修復できる種類の task で、不合格の判定があるか reviewer が判定
    /// できなかった）だけ [`gather_repo_facts`] を読み、diff_stat を返す。git は `task_ops::changes` の上限つき起動で、
    /// 読めない・打ち切りは `None`（以前と同じく objective に diff_stat を載せない）。読みは blocking の thread で行う。
    pub async fn read(self, needed: bool) -> Option<String> {
        if !needed {
            return None;
        }
        tokio::task::spawn_blocking(move || {
            gather_repo_facts(self.cwd.as_deref(), &self.branch)
                .0
                .map(|r| r.diff_stat)
        })
        .await
        .ok()
        .flatten()
    }
}

/// ADR-0074 D1.6（Phase F2b）: `base` を明示する版（v2 の WU は WU の `base_commit` を base にする。
/// `None` なら従来どおり既定のブランチとの merge-base）。
pub fn gather_repo_facts_from(
    cwd: Option<&Path>,
    branch: &str,
    base: Option<&str>,
) -> (Option<RepoState>, Vec<CheckpointFileChange>) {
    let Some(dir) = cwd else {
        return (None, Vec::new());
    };
    let default_branch = match base {
        Some(b) => b.to_string(),
        None => match task_ops::changes::resolve_default_branch(dir, None) {
            Ok(branch) => branch,
            Err(_) => return (None, Vec::new()),
        },
    };
    let changes = task_ops::changes::changes(dir, Some(dir), branch, &default_branch, None);
    if changes.missing {
        return (None, Vec::new());
    }
    let files_changed = changes
        .files
        .iter()
        .map(|f| CheckpointFileChange {
            path: f.path.clone(),
            change: map_git_status(&f.status),
            note: None,
        })
        .collect();
    let repo_state = Some(RepoState {
        branch: branch.to_string(),
        base: changes.base.clone(),
        head: changes.head.clone(),
        uncommitted: changes.dirty,
        diff_stat: format!(
            "{} files changed, {} insertions(+), {} deletions(-)",
            changes.stat.files, changes.stat.additions, changes.stat.deletions
        ),
        ahead: changes.ahead,
    });
    (repo_state, files_changed)
}

fn map_git_status(status: &str) -> String {
    match status.chars().next() {
        Some('A') => "added".to_string(),
        Some('D') => "deleted".to_string(),
        // `task_ops::changes` は追跡外のファイルを `"?"` として返す。
        Some('?') => "added".to_string(),
        _ => "modified".to_string(),
    }
}

/// D8 の `tests_run` を判定する字句（決定的）。
fn looks_like_test_command(cmd: &str) -> bool {
    const NEEDLES: [&str; 9] = [
        "cargo test",
        "cargo clippy",
        "pnpm test",
        "npm test",
        "npm run test",
        "yarn test",
        "vitest",
        "pytest",
        "go test",
    ];
    NEEDLES.iter().any(|n| cmd.contains(n))
}

/// この run の `WorkerProgress{kind: tool_use}`（`tool`・`summary`）と、それに続く
/// `tool_result` の `error` フラグの組。呼び出し側（`dispatcher.rs`）が `events_for` から
/// 抽出して渡す（ここは純粋な整形だけ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolActivity {
    Use {
        tool: Option<String>,
        summary: Option<String>,
    },
    Result {
        error: bool,
    },
}

/// D8: `tests_run`（テストのコマンドに当たるもの、最大 [`MAX_MECHANICAL_TESTS`] 件）と
/// `recent_activity`（直近の tool_use、最大 [`MAX_RECENT_ACTIVITY`] 行）。
pub fn tests_and_activity(activity: &[ToolActivity]) -> (Vec<CheckpointTestRun>, Vec<String>) {
    let mut tests_run = Vec::new();
    let mut recent_activity = Vec::new();
    let mut pending_test: Option<String> = None;
    for item in activity {
        match item {
            ToolActivity::Use { tool, summary } => {
                let tool_name = tool.clone().unwrap_or_else(|| "tool".to_string());
                let line = match summary {
                    Some(s) if !s.is_empty() => format!("{tool_name}: {s}"),
                    _ => tool_name.clone(),
                };
                recent_activity.push(line);
                // このコマンドがテストでなければ `None`。次の `tool_result` は対応しない扱いになる。
                pending_test = summary
                    .as_deref()
                    .filter(|s| looks_like_test_command(s))
                    .map(str::to_string);
            }
            ToolActivity::Result { error } => {
                if let Some(command) = pending_test.take()
                    && !tests_run
                        .iter()
                        .any(|t: &CheckpointTestRun| t.command == command)
                {
                    tests_run.push(CheckpointTestRun {
                        command,
                        exit: Some(if *error { 1 } else { 0 }),
                        summary: None,
                    });
                }
            }
        }
    }
    tests_run.truncate(MAX_MECHANICAL_TESTS);
    if recent_activity.len() > MAX_RECENT_ACTIVITY {
        let start = recent_activity.len() - MAX_RECENT_ACTIVITY;
        recent_activity = recent_activity.split_off(start);
    }
    (tests_run, recent_activity)
}

/// [`gather_repo_facts`] と [`tests_and_activity`] をまとめた [`MechanicalCheckpoint`]。
pub fn gather(cwd: Option<&Path>, branch: &str, activity: &[ToolActivity]) -> MechanicalCheckpoint {
    gather_from(cwd, branch, None, activity)
}

/// ADR-0074 D1.6（Phase F2b）: [`gather`] の `base` を明示する版。
pub fn gather_from(
    cwd: Option<&Path>,
    branch: &str,
    base: Option<&str>,
    activity: &[ToolActivity],
) -> MechanicalCheckpoint {
    let (repo_state, files_changed) = gather_repo_facts_from(cwd, branch, base);
    let (tests_run, recent_activity) = tests_and_activity(activity);
    MechanicalCheckpoint {
        repo_state,
        files_changed,
        tests_run,
        recent_activity,
    }
}

#[cfg(test)]
mod tests;
