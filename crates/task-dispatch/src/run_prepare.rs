//! Run 起動前の読み取り。ADR tick-git-nfs-stall §25。状態の正本は DB、答えは一度だけ使う。
use crate::offtick_answers::{OffTickAnswers, OffTickJob};
use std::path::PathBuf;
use task_core::{KnowledgeMount, TaskId};
use task_worker::protocol::KnowledgeContext;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DocRepo {
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    pub(crate) branch: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KnowledgeInput {
    pub(crate) mounts: Vec<KnowledgeMount>,
    pub(crate) repos: Vec<DocRepo>,
    pub(crate) kb_index: Vec<task_core::KnowledgeItem>,
    pub(crate) memory_dir: Option<PathBuf>,
    pub(crate) node_id: Option<String>,
}

impl KnowledgeInput {
    pub(crate) fn read(&self) -> Option<KnowledgeContext> {
        let mounts = self.mounts.clone();
        if mounts.is_empty() {
            return None;
        }
        let index = &self.kb_index;
        let mut items: Vec<task_core::KnowledgeItem> = Vec::new();
        for mount in &mounts {
            match mount.kind {
                task_core::MountKind::Kb => {
                    items.extend(
                        index
                            .iter()
                            .filter(|i| task_core::knowledge::mount_matches(mount, i))
                            .cloned(),
                    );
                }
                // `repo` は案件のリポジトリの文書の根のページ（ADR-0043 / ADR-0044 D7）。
                task_core::MountKind::Repo => {
                    if let Some(name) = mount.name.as_deref() {
                        items.extend(self.repo_doc_items(name, mount));
                    }
                }
                // `dir` は任意のローカルディレクトリの `*.md`（読み取り）。
                task_core::MountKind::Dir => {
                    if let Some(dir) = mount.path.as_deref() {
                        let label = mount.label();
                        items.extend(
                            task_ops::knowledge::list_pages(dir)
                                .into_iter()
                                .take(200)
                                .map(|rel| task_core::KnowledgeItem {
                                    title: rel.rsplit('/').next().unwrap_or(&rel).to_string(),
                                    path: dir.join(&rel).display().to_string(),
                                    scope: Some(label.clone()),
                                    ..task_core::KnowledgeItem::default()
                                }),
                        );
                    }
                }
                // `memory` はそのノードの手帳（ADR-0033 D3。中身は「覚えていること」の節に既に出ている）。
                task_core::MountKind::Memory => {
                    let node = mount.name.as_deref().or(self.node_id.as_deref());
                    if let (Some(dir), Some(node)) = (&self.memory_dir, node) {
                        let notes = dir.join(node).join("notes.md");
                        if notes.exists() {
                            items.push(task_core::KnowledgeItem {
                                path: notes.display().to_string(),
                                title: "あなたの手帳（案件をまたぐ記憶）".to_string(),
                                scope: Some(format!("memory:{node}")),
                                ..task_core::KnowledgeItem::default()
                            });
                        }
                    }
                }
            }
        }
        Some(task_worker::protocol::KnowledgeContext {
            mounts,
            index: items,
        })
    }

    fn repo_doc_items(&self, name: &str, mount: &KnowledgeMount) -> Vec<task_core::KnowledgeItem> {
        let Some(repo) = self.repos.iter().find(|r| r.name == name) else {
            return Vec::new();
        };
        let path = &repo.path;
        let (config, _) = task_core::workspace_config::load_or_default(path);
        let docs_root = mount.docs.clone().unwrap_or(config.outputs.docs);
        let Ok(branch) = task_ops::changes::resolve_default_branch(path, repo.branch.as_deref())
        else {
            return Vec::new();
        };
        let label = mount.label();
        task_ops::docs::list(path, &branch, &docs_root)
            .into_iter()
            .take(200)
            .map(|rel| task_core::KnowledgeItem {
                title: rel.rsplit('/').next().unwrap_or(&rel).to_string(),
                path: rel,
                scope: Some(label.clone()),
                ..task_core::KnowledgeItem::default()
            })
            .collect()
    }
}

use task_core::{RepoId, Task};
use task_worker::{LocalWorktree, TaskWorkspaces};
/// run 1 本・repo 1 つ分の actual write-set の採取場所と開始 HEAD（ADR-0130 D2。プロセス内メモリのみ）。
#[derive(Debug, Clone)]
pub(crate) struct RunWriteBase {
    pub(crate) repo_id: task_core::RepoId,
    pub(crate) dir: PathBuf,
    /// `None` は開始 HEAD を読めなかった（終了時に `unavailable`）。
    pub(crate) start_sha: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitSite {
    pub(crate) repo_id: RepoId,
    pub(crate) name: String,
    pub(crate) dir: PathBuf,
    pub(crate) worktree: LocalWorktree,
}

/// `workspaces` の Git worktree を、task の `repos`（名前 → RepoId）に対応づける。
/// 案件の repo を選んでいない旧来の 1 worktree は RepoId が無いので数えない。
pub(crate) fn git_sites(task: &Task, workspaces: &TaskWorkspaces) -> Vec<GitSite> {
    workspaces
        .repos
        .iter()
        .filter_map(|r| {
            let wt = r.worktree.as_ref()?;
            let id = task.repos.iter().find(|rr| rr.name == r.name)?.repo_id;
            Some(GitSite {
                repo_id: id,
                name: r.name.clone(),
                dir: r.dir.clone(),
                worktree: wt.clone(),
            })
        })
        .collect()
}

/// dispatch の直前（worker を起こす前）に固定する、この run が書く worktree の開始 HEAD。
/// 作業場所が無い（planner run・手元に作業場所の無い task）なら空。
pub(crate) fn run_write_bases(sites: &[GitSite]) -> Vec<RunWriteBase> {
    sites
        .iter()
        .cloned()
        .map(|site| RunWriteBase {
            start_sha: task_ops::changes::run_start_head(
                &site.dir,
                &site.worktree.repo,
                &site.worktree.branch,
                &site.worktree.base.sha,
            ),
            repo_id: site.repo_id,
            dir: site.dir,
        })
        .collect()
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct RunInput {
    pub(crate) updated_at: time::OffsetDateTime,
    pub(crate) knowledge: KnowledgeInput,
    pub(crate) sites: Vec<GitSite>,
}

pub(crate) struct PreparedRun {
    pub(crate) knowledge: Option<KnowledgeContext>,
    pub(crate) bases: Vec<RunWriteBase>,
}

pub(crate) type RunPreparations = OffTickAnswers<(TaskId, Option<String>), RunInput>;

impl OffTickJob for RunInput {
    const WHAT: &'static str = "run-input";
    type Answer = PreparedRun;
    fn run(&self) -> PreparedRun {
        PreparedRun {
            knowledge: self.knowledge.read(),
            bases: run_write_bases(&self.sites),
        }
    }
}
