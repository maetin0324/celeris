//! ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-10（unit pivot-fix2）: worker の `result.json` の承認の要求
//! `strategy-approve-v<n>` は、問いが指す戦略の文書（`strategy::approval_subject` の name・sha256 の、その task の成果物）を
//! `strategy::validate_document`（`Intent::Record`。文脈は [`strategy_series`](super::strategy_series) と同じ
//! `strategy::record_context`、鎖と参照は store で引く）に通してから決定にする。違反があるか文書が読めなければ、要求は
//! 受け付けなかった要求の既存の経路（`task_core::decision::prepare_worker_decisions_verified` の `verify`、
//! ADR 2026-11-18-rejected-worker-decisions-reach-human）に入る。呼び出し側は dispatcher の `worker_decisions`。
//! ここは読むだけで、書き込み・新しい検査の規則・状態・event の種類を持たない。成果物の file は [`artifact_bytes`] で読み、
//! 鎖・参照・task の案件は CoS の gate と同じ [`RefReader`] で引く（store の誤りは読めない文書として扱う）。

use std::path::Path;

use task_core::StoreError;
use task_core::decision::{DecisionRecord, DecisionSpec};
use task_core::local_machine::WorkspaceRoots;
use task_core::model::Task;
use task_core::project_proposal::sha256_hex;
use task_core::store::SqliteStore;
use task_core::strategy::{self, ArtifactFacts, Rule, StrategyDocument, Violation};

use super::artifact_bytes;
use super::strategy_refs::{RefReader, bare};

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
    let mut reader = RefReader::new(store, roots, Some(knowledge_root));
    move |spec| verify(store, roots, &mut reader, task, spec)
}

fn violation(rule: Rule, path: &str, detail: impl Into<String>) -> Violation {
    Violation {
        rule,
        path: path.into(),
        detail: detail.into(),
    }
}

fn verify(
    store: &SqliteStore,
    roots: &WorkspaceRoots,
    reader: &mut RefReader<'_>,
    task: &Task,
    spec: &DecisionSpec,
) -> Result<(), String> {
    if !spec.key.starts_with(APPROVAL_KEY_PREFIX) {
        return Ok(());
    }
    let violations = violations(store, roots, reader, task, spec).unwrap_or_else(|e| {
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
    store: &SqliteStore,
    roots: &WorkspaceRoots,
    reader: &mut RefReader<'_>,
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
        Some(id) => store.project_get(id)?,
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
    let produced = reader.produced(task.id, &name)?;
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
    let Some(bytes) = artifact_bytes(store, roots, task, artifact) else {
        return Ok(vec![violation(
            Rule::SourceMissing,
            "question",
            "成果物の file が workspace に無い",
        )]);
    };
    let project_id = project.id.to_string();
    let mut key_sha256s: Vec<String> = produced.iter().map(|(_, a)| a.sha256.clone()).collect();
    let mut latest_approved = None;
    for row in store.decisions_list(None)? {
        let Ok((s, _)) = strategy::human_approval(&DecisionRecord::from_row(&row)) else {
            continue;
        };
        if s.strategy_id != subject.strategy_id
            || reader.task_project(row.task_id)?.flatten().as_deref() != Some(&project_id)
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
        store.roadmap_approved(&project_id)?.map(|v| v.version),
        ArtifactFacts {
            name,
            sha256: artifact.sha256.clone(),
            run_id: run_id.clone(),
        },
        key_sha256s,
        latest_approved,
    );
    if let Ok(doc) = serde_json::from_slice::<StrategyDocument>(&bytes) {
        reader.fill_context(&project, &doc, &mut ctx)?;
    }
    Ok(strategy::validate_document(&bytes, &ctx))
}
