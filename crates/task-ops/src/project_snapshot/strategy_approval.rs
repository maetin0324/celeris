//! ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-10（unit pivot-fix2）: worker の `result.json` の承認の要求
//! `strategy-approve-v<n>` は、問いが指す戦略の文書（`strategy::approval_subject` の name・sha256 の、その task の成果物）を
//! `strategy::validate_document`（`Intent::Record`。文脈は [`strategy_series`](super::strategy_series) と同じ
//! `strategy::record_context`、鎖と参照は store で引く）に通してから決定にする。違反があるか文書が読めなければ、要求は
//! 受け付けなかった要求の既存の経路（`task_core::decision::prepare_worker_decisions_verified` の `verify`、
//! ADR 2026-11-18-rejected-worker-decisions-reach-human）に入る。呼び出し側は dispatcher の `worker_decisions`。
//! ここは読むだけで、書き込み・新しい検査の規則・状態・event の種類を持たない。成果物の file は [`artifact_bytes`] で読む。

use std::collections::BTreeMap;
use std::path::{Component, Path};

use task_core::Project;
use task_core::StoreError;
use task_core::decision::{DecisionRecord, DecisionSpec};
use task_core::local_machine::WorkspaceRoots;
use task_core::model::{ArtifactRef, Event, Task, TaskId};
use task_core::project_proposal::sha256_hex;
use task_core::store::SqliteStore;
use task_core::strategy::{
    self, ArtifactFacts, ArtifactPointer, RefStatus, Reference, Rule, StrategyDocument, Violation,
};

use super::artifact_bytes;

/// 文書の承認の要求の key の接頭辞（`strategy::approval_decision_key` の版の前まで）。
const APPROVAL_KEY_PREFIX: &str = "strategy-approve-v";

/// `task` の worker の決定の要求の検証（`prepare_worker_decisions_verified` の `verify`）。承認の要求なら問いが指す文書を
/// 照らし、違反が無ければ `Ok`、あれば違反ごとの rule の code・path・detail を並べた理由。承認の要求でない key は照らさない。
pub fn strategy_approval_check<'a>(
    store: &'a SqliteStore,
    roots: &'a WorkspaceRoots,
    knowledge_root: &'a Path,
    task: &'a Task,
) -> impl FnMut(&DecisionSpec) -> Result<(), String> + 'a {
    let mut reader = Reader::new(store, roots, knowledge_root);
    move |spec| reader.verify(task, spec)
}

fn violation(rule: Rule, path: &str, detail: impl Into<String>) -> Violation {
    Violation {
        rule,
        path: path.into(),
        detail: detail.into(),
    }
}

fn bare(sha: &str) -> &str {
    sha.strip_prefix("sha256:").unwrap_or(sha)
}

/// store と workspace を読むだけの照会（task の案件は 1 回だけ引く）。
struct Reader<'a> {
    store: &'a SqliteStore,
    roots: &'a WorkspaceRoots,
    knowledge_root: &'a Path,
    projects: BTreeMap<TaskId, Option<String>>,
}

impl<'a> Reader<'a> {
    fn new(store: &'a SqliteStore, roots: &'a WorkspaceRoots, knowledge_root: &'a Path) -> Self {
        Self {
            store,
            roots,
            knowledge_root,
            projects: BTreeMap::new(),
        }
    }

    fn verify(&mut self, task: &Task, spec: &DecisionSpec) -> Result<(), String> {
        if !spec.key.starts_with(APPROVAL_KEY_PREFIX) {
            return Ok(());
        }
        let violations = self.violations(task, spec).unwrap_or_else(|e| {
            vec![violation(
                Rule::SourceMissing,
                "",
                format!("文書を読めない: {e}"),
            )]
        });
        if violations.is_empty() {
            return Ok(());
        }
        let list = violations
            .iter()
            .map(|v| format!("{} {}: {}", v.rule.code(), v.path, v.detail))
            .collect::<Vec<_>>()
            .join("; ");
        Err(format!(
            "the strategy document fails celeris.strategy/1 (validate_document, Intent::Record; {} violation(s)): {list}",
            violations.len()
        ))
    }

    fn violations(
        &mut self,
        task: &Task,
        spec: &DecisionSpec,
    ) -> Result<Vec<Violation>, StoreError> {
        let Some(subject) = strategy::approval_subject(&spec.question)
            .filter(|s| strategy::approval_decision_key(s.version) == spec.key)
        else {
            return Ok(vec![violation(
                Rule::SourceMissing,
                "question",
                "問いがこの版の文書の name（strategy/<id>/v<n>.json）と sha256 を 1 回ずつ書いていない（strategy::approval_question の形）",
            )]);
        };
        let project = match task.project_id {
            Some(id) => self.store.project_get(id)?,
            None => None,
        };
        let Some(project) = project else {
            return Ok(vec![violation(
                Rule::OtherProject,
                "task.project_id",
                "文書を作った task に案件が無い",
            )]);
        };
        let name = strategy::artifact_name(&subject.strategy_id, subject.version);
        let produced = self.produced(task.id, &name)?;
        let Some((run_id, artifact)) = produced
            .iter()
            .rev()
            .find(|(_, a)| bare(&a.sha256) == subject.sha256)
        else {
            return Ok(vec![violation(
                Rule::SourceMissing,
                "question",
                "この task に問いの name・sha256 の成果物（ArtifactProduced）が無い",
            )]);
        };
        let Some(bytes) = artifact_bytes(self.store, self.roots, task, artifact) else {
            return Ok(vec![violation(
                Rule::SourceMissing,
                "question",
                "成果物の file が workspace に無い",
            )]);
        };
        let project_id = project.id.to_string();
        let mut key_sha256s: Vec<String> = produced.iter().map(|(_, a)| a.sha256.clone()).collect();
        let mut latest_approved = None;
        for row in self.store.decisions_list(None)? {
            let Ok((s, _)) = strategy::human_approval(&DecisionRecord::from_row(&row)) else {
                continue;
            };
            if s.strategy_id != subject.strategy_id
                || self.task_project(row.task_id)?.flatten().as_deref() != Some(&project_id)
            {
                continue;
            }
            latest_approved = latest_approved.max(Some(s.version));
            if s.version == subject.version {
                key_sha256s.push(s.sha256);
            }
        }
        let mut ctx = strategy::record_context(
            &project_id,
            &sha256_hex(&project.request),
            self.store.roadmap_approved(&project_id)?.map(|v| v.version),
            ArtifactFacts {
                name,
                sha256: artifact.sha256.clone(),
                run_id: run_id.clone(),
            },
            key_sha256s,
            latest_approved,
        );
        if let Ok(doc) = serde_json::from_slice::<StrategyDocument>(&bytes) {
            ctx.chain = strategy::previous_versions(&doc, &mut |p| self.pointer(p));
            ctx.references = strategy::lookup_references(&doc, &mut |r| self.lookup(&project, r));
        }
        Ok(strategy::validate_document(&bytes, &ctx))
    }

    /// task の name の `ArtifactProduced`（run と成果物。記録の順）。
    fn produced(&self, task: TaskId, name: &str) -> Result<Vec<(String, ArtifactRef)>, StoreError> {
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

    /// task の案件（task が無ければ `None`、案件の無い task は `Some(None)`）。
    fn task_project(&mut self, id: TaskId) -> Result<Option<Option<String>>, StoreError> {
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

    /// 成果物の参照（name・sha256 が一致し、file の今の byte 列もその sha256）の（作った task の案件、byte 列）。
    fn pointer(&self, pointer: &ArtifactPointer) -> Option<(Option<String>, Vec<u8>)> {
        let task = self.store.get(pointer.task_id.parse().ok()?).ok()??;
        let produced = self.produced(task.id, &pointer.name).ok()?;
        let (_, artifact) = produced
            .iter()
            .rev()
            .find(|(_, a)| bare(&a.sha256) == bare(&pointer.sha256))?;
        let bytes = artifact_bytes(self.store, self.roots, &task, artifact)?;
        let current = task_core::script_compare::sha256_digest(&bytes);
        (bare(&current) == bare(&pointer.sha256))
            .then(|| (task.project_id.map(|p| p.to_string()), bytes))
    }

    /// 参照 1 件を引く（ADR 2026-11-21-strategy-evidence-contract D3.4 の表の引き口）。引けなければ `Missing`。
    fn lookup(&mut self, project: &Project, r: &Reference) -> RefStatus {
        let found = |project_id: Option<String>| RefStatus::Found { project_id };
        match r {
            Reference::Url { .. } => found(None),
            Reference::Commit { repo, .. } => match self.store.repo_list(project.id) {
                Ok(repos) if repos.iter().any(|row| &row.name == repo) => {
                    found(Some(project.id.to_string()))
                }
                _ => RefStatus::Missing,
            },
            Reference::Task { task_id } => match task_id.parse::<TaskId>() {
                Ok(id) => match self.task_project(id) {
                    Ok(Some(p)) => found(p),
                    _ => RefStatus::Missing,
                },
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
                self.pointer(&pointer)
                    .map_or(RefStatus::Missing, |(p, _)| found(p))
            }
            Reference::Chat(c) => {
                match self.store.chat_cited_message(&c.thread_id, &c.message_id) {
                    Ok(Some(m)) => RefStatus::Cited(m),
                    Ok(None) | Err(_) => RefStatus::Missing,
                }
            }
            Reference::Knowledge { path, .. } => self.knowledge(project, path),
        }
    }

    /// page があり、front matter の scope が `project:<slug または id>` ならその案件、それ以外の scope は案件なし。
    fn knowledge(&self, project: &Project, path: &str) -> RefStatus {
        let relative = Path::new(path);
        if relative.is_absolute()
            || relative
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return RefStatus::Missing;
        }
        let Some(raw) = crate::knowledge::read_page(self.knowledge_root, path) else {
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
}
