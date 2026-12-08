//! 案件の戦略の系列（文書を作った task と strategy_id）ごとの承認済みの最新の版と回答待ちの版の導出
//! （ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08 unit strategy-root (1)）。
//!
//! 導出はこの 1 か所だけにある: 案件の概要（`project_overview` の O2〜O6・O10・O11）と controller の snapshot の欄
//! `strategy`（[`attach_strategy`]）が同じ [`strategy_series`] を呼ぶ。決定の読み・成果物の読み・承認の照合
//! （`strategy::human_approval`）・stale の判定（`strategy::validate_document` の `Stale`・`ContentHash` と承認の
//! sha256）を呼び出し側に写さない（規約 2・4）。
//!
//! `project_snapshot` の子 module に置くのは、成果物の bytes の読み（[`artifact_bytes`]）を共有しつつ、
//! `project_snapshot` との間に module の循環（repo health の `deps.cycle`）を作らないため。

use std::collections::BTreeMap;

use task_core::decision::{DecisionRecord, DecisionRow, DecisionStatus};
use task_core::local_machine::WorkspaceRoots;
use task_core::model::{ArtifactRef, Event, Task, TaskId};
use task_core::project_proposal::{ProjectSnapshot, SnapshotSelectedCandidate, SnapshotStrategy};
use task_core::store::{ListFilter, ListOrder, SqliteStore};
use task_core::strategy::{
    self, ArtifactFacts, CandidateState, CheckContext, Intent, Rule, StrategyDocument,
};
use task_core::{ProjectId, strategy_ref};

use super::{artifact_bytes, parse_task_id};
use crate::OpsError;

/// 案件の task を読む上限（`GET /projects/{id}` の一覧と同じ照会）。
const TASKS_MAX: usize = 10_000;

/// 戦略の 1 系列（文書を作った task と strategy_id）の版。
pub(crate) struct Series {
    pub(crate) task_id: String,
    pub(crate) strategy_id: String,
    /// 承認済みの最新の版: (版, 決定の id, 承認した人, 回答の時刻, 問いの sha256)。
    pub(crate) approved: Option<(u32, String, String, String, String)>,
    /// 回答待ちの版: (版, 決定の id)。
    pub(crate) pending: Vec<(u32, String)>,
    /// 承認済みの最新の版（無ければ回答待ちの最大の版）の文書・成果物の name・承認済みの版か。
    pub(crate) doc: Option<(StrategyDocument, String, bool)>,
    /// 文書の stale・content hash の違反の path、承認の sha256 の不一致（`approval.sha256`）、成果物が無い（`artifact`）。
    pub(crate) stale: Vec<String>,
}

/// 案件の task（scope。決定と文書の task はこの集合の中だけを読む）。
pub(crate) fn project_tasks(
    store: &SqliteStore,
    project_id: ProjectId,
) -> Result<BTreeMap<String, Task>, OpsError> {
    let filter = ListFilter {
        project_id: Some(project_id),
        ..ListFilter::default()
    };
    Ok(store
        .list_page(&filter, ListOrder::CreatedDesc, None, TASKS_MAX)?
        .items
        .into_iter()
        .map(|t| (t.id.to_string(), t))
        .collect())
}

/// scope の task の決定。
pub(crate) fn project_decisions(
    store: &SqliteStore,
    tasks: &BTreeMap<String, Task>,
) -> Result<Vec<DecisionRow>, OpsError> {
    Ok(store
        .decisions_list(None)?
        .into_iter()
        .filter(|d| tasks.contains_key(&d.task_id.to_string()))
        .collect())
}

/// task の event のうち、name の最後の `ArtifactProduced`。
pub(crate) fn last_artifact(events: &[Event], name: &str) -> Option<ArtifactRef> {
    events.iter().rev().find_map(|e| match e {
        Event::ArtifactProduced { artifact, .. } if artifact.name == name => Some(artifact.clone()),
        _ => None,
    })
}

/// task の name の最後の `ArtifactProduced` を引く関数（呼び出し側の event の cache を使える）。
pub(crate) type ArtifactLookup<'a> =
    dyn FnMut(TaskId, &str) -> Result<Option<ArtifactRef>, OpsError> + 'a;

/// `strategy-approve-v<n>` の決定から系列ごとの承認済みの最新の版と回答待ちの版を導き、文書を 1 件読む。
/// `decisions` は scope（`tasks`）の task の決定、`artifact` は task の name の最後の `ArtifactProduced`（呼び出し側の
/// event の cache を使える）。
pub(crate) fn strategy_series(
    store: &SqliteStore,
    roots: &WorkspaceRoots,
    decisions: &[DecisionRow],
    tasks: &BTreeMap<String, Task>,
    artifact: &mut ArtifactLookup<'_>,
    request_sha256: &str,
    roadmap_version: Option<i64>,
) -> Result<Vec<Series>, OpsError> {
    let mut by: BTreeMap<(String, String), Series> = BTreeMap::new();
    for d in decisions
        .iter()
        .filter(|d| d.key.starts_with("strategy-approve-v"))
    {
        let Some(subject) = strategy::approval_subject(&d.request.question) else {
            continue;
        };
        if strategy::approval_decision_key(subject.version) != d.key {
            continue;
        }
        let tid = d.task_id.to_string();
        let s = by
            .entry((tid.clone(), subject.strategy_id.clone()))
            .or_insert_with(|| Series {
                task_id: tid,
                strategy_id: subject.strategy_id.clone(),
                approved: None,
                pending: Vec::new(),
                doc: None,
                stale: Vec::new(),
            });
        match d.status {
            DecisionStatus::Open => s.pending.push((subject.version, d.id.clone())),
            DecisionStatus::Answered => {
                // 子 2 D2.2 の承認の照合（key・answered・人の approve）をそのまま使う（規約 2）。
                let record = DecisionRecord::from_row(d);
                if let Ok((_, by)) = strategy::human_approval(&record)
                    && s.approved.as_ref().is_none_or(|a| a.0 < subject.version)
                {
                    s.approved = Some((
                        subject.version,
                        d.id.clone(),
                        by.to_string(),
                        d.answered_at.clone().unwrap_or_default(),
                        subject.sha256.clone(),
                    ));
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for mut s in by.into_values() {
        let latest_approved = s.approved.as_ref().map(|a| a.0);
        let shown = latest_approved.or_else(|| s.pending.iter().map(|p| p.0).max());
        if let (Some(version), Some(tid)) = (shown, parse_task_id(&s.task_id))
            && let Some(task) = tasks.get(&s.task_id)
        {
            let name = strategy_ref::artifact_name(&s.strategy_id, version);
            if let Some(artifact) = artifact(tid, &name)?
                && let Some(bytes) = artifact_bytes(store, roots, task, &artifact)
            {
                // 子 2 D3.3 の照合の関数（`validate_document`）の stale と content hash だけを使う（規約 2）。
                let ctx = CheckContext {
                    intent: Intent::Record,
                    project_id: s.task_id.clone(),
                    request_sha256: request_sha256.to_string(),
                    roadmap_version,
                    artifact: ArtifactFacts {
                        name: name.clone(),
                        sha256: artifact.sha256.clone(),
                        run_id: String::new(),
                    },
                    key_sha256s: vec![artifact.sha256.clone()],
                    chain: Vec::new(),
                    approval: None,
                    latest_approved_version: latest_approved,
                    references: Vec::new(),
                };
                let mut stale: Vec<String> = strategy::validate_document(&bytes, &ctx)
                    .into_iter()
                    .filter(|v| matches!(v.rule, Rule::Stale | Rule::ContentHash))
                    .map(|v| v.path)
                    .collect();
                if let Some(a) = &s.approved
                    && a.4.strip_prefix("sha256:").unwrap_or(&a.4) != artifact.sha256
                {
                    stale.push("approval.sha256".into());
                }
                stale.sort();
                stale.dedup();
                s.stale = stale;
                if let Ok(doc) = serde_json::from_slice::<StrategyDocument>(&bytes) {
                    s.doc = Some((doc, name, latest_approved.is_some()));
                }
            } else {
                s.stale = vec!["artifact".into()];
            }
        }
        out.push(s);
    }
    Ok(out)
}

/// 系列から、root に渡す承認済みの戦略の版を 1 件選ぶ（付記 (1) の規則 2〜5）。承認済みの版の文書が読めて stale でなく、
/// `selected` が真で `rejected` でない候補がちょうど 1 件の系列だけを候補にし、承認の回答の時刻（同じなら決定の id）が
/// 最新の 1 件。どの系列も満たさなければ `None`（矛盾する・実験段階の版は root に渡さない）。
pub(crate) fn approved_selected(series: &[Series]) -> Option<SnapshotStrategy> {
    series
        .iter()
        .filter_map(|s| {
            let a = s.approved.as_ref()?;
            let (doc, name, approved) = s.doc.as_ref()?;
            if !approved || !s.stale.is_empty() {
                return None;
            }
            let mut selected = doc
                .candidates
                .iter()
                .filter(|c| c.selected && c.state != CandidateState::Rejected);
            let (Some(c), None) = (selected.next(), selected.next()) else {
                return None;
            };
            let strategy = SnapshotStrategy {
                strategy_ref: format!("artifact:{}/{name}", s.task_id),
                task_id: s.task_id.clone(),
                name: name.clone(),
                sha256: a.4.strip_prefix("sha256:").unwrap_or(&a.4).to_string(),
                strategy_id: s.strategy_id.clone(),
                version: a.0,
                selected: SnapshotSelectedCandidate {
                    id: c.id.clone(),
                    title: c.title.clone(),
                    stop_when: c.stop_when.clone(),
                    reevaluate_when: c.reevaluate_when.clone(),
                },
            };
            Some(((a.3.clone(), a.1.clone()), strategy))
        })
        .max_by(|x, y| x.0.cmp(&y.0))
        .map(|(_, s)| s)
}

/// snapshot の `strategy` を [`strategy_series`] の導出から入れる（保存しない）。[`super::build`] は `WorkspaceRoots`
/// を持たず文書の bytes を読めないので、`super::attach_graders` と同じく足回りを解ける呼び出し側（TS の決定器）が呼ぶ。
/// 呼ばない読み口の snapshot は `strategy` が `None`（承認済みの戦略の無い案件と同じ形）。
pub fn attach_strategy(
    store: &SqliteStore,
    workspace_roots: &WorkspaceRoots,
    snapshot: &mut ProjectSnapshot,
) -> Result<(), OpsError> {
    snapshot.strategy = None;
    let Ok(project_id) = snapshot.project.id.parse::<ProjectId>() else {
        return Ok(());
    };
    let tasks = project_tasks(store, project_id)?;
    let decisions = project_decisions(store, &tasks)?;
    let roadmap_version = store
        .roadmap_approved(&snapshot.project.id)?
        .map(|r| r.version);
    let series = strategy_series(
        store,
        workspace_roots,
        &decisions,
        &tasks,
        &mut |id, name| {
            let events: Vec<Event> = store.events_for(id)?.into_iter().map(|(_, e)| e).collect();
            Ok(last_artifact(&events, name))
        },
        &snapshot.project.request_sha256,
        roadmap_version,
    )?;
    snapshot.strategy = approved_selected(&series);
    Ok(())
}
