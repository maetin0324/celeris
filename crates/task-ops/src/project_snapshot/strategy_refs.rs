//! 戦略の文書と publish manifest の参照の読み手（ADR 2026-11-21-strategy-evidence-contract D1.2・D3.4 の表の引き口）。
//!
//! 参照 1 件の引き方 [`RefReader::lookup`]（task・artifact・commit・chat・knowledge）、成果物の参照の読み
//! [`RefReader::pointer`]（name・sha256・file の今の byte 列の照合）、`supersedes` の鎖と文書の参照を照合の文脈に入れる
//! [`RefReader::fill_context`]（鎖と参照の並べ方は `strategy::previous_versions`・`strategy::lookup_references`）は
//! ここ 1 か所だけにある（規約 2。経緯は `agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix2/dedupe-gate.md`）。
//! 使う側は CoS の `task.create` の gate（task-api の `cos::strategy_gate`）、publish manifest の検査（task-api の
//! `publish`）、worker の承認の要求の文書の照合（[`strategy_approval`](super::strategy_approval)）。
//!
//! store の誤りは `StoreError` で返し、扱いは呼び出し側が決める（gate と publish は `ApiProblem`、承認の照合は読めない
//! 文書）。chat の発言の照会の誤りだけは、gate の今までの振る舞いのまま引けない参照（`Missing`）にする。
//! store と workspace を読むだけで書かない。成果物の file は [`artifact_bytes`](super::artifact_bytes) で読む。

use std::collections::BTreeMap;
use std::path::{Component, Path};

use task_core::Project;
use task_core::local_machine::WorkspaceRoots;
use task_core::model::{ArtifactRef, Event, TaskId};
use task_core::store::{SqliteStore, StoreError};
use task_core::strategy::{
    self, ArtifactPointer, CheckContext, RefStatus, Reference, StrategyDocument,
};

use super::artifact_bytes;

/// `sha256:` の接頭辞を除いた hex。
pub(super) fn bare(sha: &str) -> &str {
    sha.strip_prefix("sha256:").unwrap_or(sha)
}

/// 成果物の参照が指す（作った task の案件、file の今の byte 列）。
pub type PointedArtifact = (Option<String>, Vec<u8>);

/// store・workspace・知識の根を読むだけの照会（task の案件は reader の中で 1 回だけ引く）。
pub struct RefReader<'a> {
    store: &'a SqliteStore,
    roots: &'a WorkspaceRoots,
    /// 知識の根（無ければ knowledge の参照は引けない）。
    knowledge_root: Option<&'a Path>,
    projects: BTreeMap<TaskId, Option<String>>,
}

impl<'a> RefReader<'a> {
    pub fn new(
        store: &'a SqliteStore,
        roots: &'a WorkspaceRoots,
        knowledge_root: Option<&'a Path>,
    ) -> Self {
        Self {
            store,
            roots,
            knowledge_root,
            projects: BTreeMap::new(),
        }
    }

    /// task の案件（task が無ければ `None`、案件の無い task は `Some(None)`）。
    pub fn task_project(&mut self, id: TaskId) -> Result<Option<Option<String>>, StoreError> {
        if let Some(p) = self.projects.get(&id) {
            return Ok(Some(p.clone()));
        }
        let Some(task) = self.store.get(id)? else {
            return Ok(None);
        };
        let project = task.project_id.map(|p| p.to_string());
        self.projects.insert(id, project.clone());
        Ok(Some(project))
    }

    /// task の name の `ArtifactProduced`（run と成果物。記録の順）。
    pub fn produced(
        &self,
        task: TaskId,
        name: &str,
    ) -> Result<Vec<(String, ArtifactRef)>, StoreError> {
        Ok(self
            .store
            .events_for(task)?
            .into_iter()
            .filter_map(|(_, e)| match e {
                Event::ArtifactProduced { run_id, artifact } if artifact.name == name => {
                    Some((run_id, artifact))
                }
                _ => None,
            })
            .collect())
    }

    /// 成果物の参照: 指す task の、name と sha256 が一致する最後の `ArtifactProduced` の file の今の byte 列もその
    /// sha256 なら（作った task の案件、byte 列）。task・成果物・file が無いか byte 列が違えば `None`。
    pub fn pointer(
        &self,
        pointer: &ArtifactPointer,
    ) -> Result<Option<PointedArtifact>, StoreError> {
        let Ok(id) = pointer.task_id.parse::<TaskId>() else {
            return Ok(None);
        };
        let Some(task) = self.store.get(id)? else {
            return Ok(None);
        };
        let produced = self.produced(task.id, &pointer.name)?;
        let Some((_, artifact)) = produced
            .iter()
            .rev()
            .find(|(_, a)| bare(&a.sha256) == bare(&pointer.sha256))
        else {
            return Ok(None);
        };
        let Some(bytes) = artifact_bytes(self.store, self.roots, &task, artifact) else {
            return Ok(None);
        };
        let current = task_core::script_compare::sha256_digest(&bytes);
        Ok((bare(&current) == bare(&pointer.sha256))
            .then(|| (task.project_id.map(|p| p.to_string()), bytes)))
    }

    /// 参照 1 件を引く（D3.4 の表の引き口）。引けなければ `Missing`。`project` は文書の照合の相手の案件。
    pub fn lookup(&mut self, project: &Project, r: &Reference) -> Result<RefStatus, StoreError> {
        let found = |project_id: Option<String>| RefStatus::Found { project_id };
        Ok(match r {
            Reference::Url { .. } => found(None),
            Reference::Commit { repo, .. } => {
                if self
                    .store
                    .repo_list(project.id)?
                    .iter()
                    .any(|row| &row.name == repo)
                {
                    found(Some(project.id.to_string()))
                } else {
                    RefStatus::Missing
                }
            }
            Reference::Task { task_id } => match task_id.parse::<TaskId>() {
                Ok(id) => self.task_project(id)?.map_or(RefStatus::Missing, found),
                Err(_) => RefStatus::Missing,
            },
            Reference::Artifact {
                task_id,
                name,
                sha256,
            } => {
                let pointer = ArtifactPointer {
                    task_id: task_id.clone(),
                    name: name.clone(),
                    sha256: sha256.clone(),
                };
                self.pointer(&pointer)?
                    .map_or(RefStatus::Missing, |(p, _)| found(p))
            }
            // ADR 2026-11-21-chat-discussion-mode D6: 引いた発言の今の事実。状態（edited・retracted・missing）は
            // task_core::strategy が要約の引用と同じ関数で導く。
            Reference::Chat(c) => {
                match self.store.chat_cited_message(&c.thread_id, &c.message_id) {
                    Ok(Some(m)) => RefStatus::Cited(m),
                    Ok(None) | Err(_) => RefStatus::Missing,
                }
            }
            Reference::Knowledge { path, .. } => self.knowledge(project, path),
        })
    }

    /// page があり、front matter の scope が `project:<slug または id>` ならその案件、それ以外の scope は案件なし。
    fn knowledge(&self, project: &Project, path: &str) -> RefStatus {
        let Some(root) = self.knowledge_root else {
            return RefStatus::Missing;
        };
        let relative = Path::new(path);
        if relative.is_absolute()
            || relative
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return RefStatus::Missing;
        }
        let Some(raw) = crate::knowledge::read_page(root, path) else {
            return RefStatus::Missing;
        };
        let (front, _) = task_core::knowledge::front_matter(&raw);
        let project_id = front
            .scope
            .as_deref()
            .and_then(|scope| scope.trim().strip_prefix("project:"))
            .map(|x| {
                if x == project.kb_slug() || x == project.id.to_string() {
                    project.id.to_string()
                } else {
                    format!("project:{x}")
                }
            });
        RefStatus::Found { project_id }
    }

    /// 照合の文脈の `chain`（`supersedes` を辿った前の版）と `references`（文書の参照を引いた結果）を埋める。
    /// 並べ方は `strategy::previous_versions`・`strategy::lookup_references`。store の誤りは最初の 1 件を返す。
    pub fn fill_context(
        &mut self,
        project: &Project,
        doc: &StrategyDocument,
        ctx: &mut CheckContext,
    ) -> Result<(), StoreError> {
        let mut failed: Option<StoreError> = None;
        ctx.chain = strategy::previous_versions(doc, &mut |p| {
            self.pointer(p).unwrap_or_else(|e| {
                failed.get_or_insert(e);
                None
            })
        });
        if let Some(e) = failed.take() {
            return Err(e);
        }
        ctx.references = strategy::lookup_references(doc, &mut |r| {
            self.lookup(project, r).unwrap_or_else(|e| {
                failed.get_or_insert(e);
                RefStatus::Missing
            })
        });
        failed.map_or(Ok(()), Err)
    }
}
