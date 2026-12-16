//! ADR 2026-11-21-strategy-evidence-contract D3・D4: CoS の `task.create` が任意の欄 `strategy`（戦略の文書の
//! 成果物の参照 `{task_id, name, sha256}`）を持つときだけ、文書を読み、照合の文脈を store から集めて
//! [`task_core::strategy::validate_document`] を実行の意図（[`Intent::Execute`]）で呼ぶ。違反があれば task を
//! 作らずに 422 を返す（code は最初の違反の規則の code、`rules`・`codes`・`violations` に全件）。
//!
//! 文脈の正本は既存のものだけを読む（書かない）: 文書は作った task の `ArtifactProduced` と workspace の file、
//! 今の `Project.request` の sha256、承認済み Roadmap の版、作る task の案件（`request.body.project_id`）、
//! `chat` の参照が引いた発言の今の revision・本文の sha256・撤回（`SqliteStore::chat_cited_message`）、
//! 承認は `decisions` の行と最後の `DecisionAnswered{option, by}`（人は `human:<名前>` だけ。D2.2）。
//! 欄の無い `task.create` はここを通らない（呼び出し側の `operations::create_operation` が欄のあるときだけ呼ぶ）。
//! 参照 1 件の引き方・成果物の参照の読み・鎖と参照の並べ方・task の案件は task-ops の
//! [`task_ops::project_snapshot::RefReader`]（worker の承認の要求の照合・publish manifest と共通の 1 か所）を使う。
//!
//! ADR 2026-11-22-strategy-review-critic D2・D3.7・D4・D5: 文書の検査に続けて、実行の入口の事実（文書を作った task の
//! status、`task_core::strategy_critic::critic_subjects` による Critic の対象、`cos_operations` から `task_core::strategy_reads::strategy_task_creates` で導く鎖の版ごとの
//! 実験 task の集合 X(v) とその終端、起票の `execution`・`max_wall_secs`・`strategy.candidate`）を集めて
//! [`task_core::strategy::check_execution`] に渡す。規則はそこにあり、ここには書かない。違反は文書の違反と同じ 422 に並ぶ。

use serde_json::Value;
use sha2::{Digest, Sha256};
use task_core::decision::{DecisionRecord, DecisionRow};
use task_core::local_machine::WorkspaceRoots;
use task_core::model::{Status, Task, TaskId};
use task_core::project_proposal::sha256_hex;
use task_core::store::SqliteStore;
use task_core::strategy::{
    self, ArtifactFacts, CheckContext, ExecutionFacts, ExperimentTask, Intent, PreviousVersion,
    Rule, StrategyDocument, Violation,
};
use task_core::strategy_critic::critic_subjects;
use task_core::strategy_reads;
use task_core::{ExecutionMode, ProjectId};
use task_ops::project_snapshot::RefReader;

use super::operations::{DispatchEnv, Matched, unprocessable};
use crate::problem::{ApiProblem, store_problem};

/// `strategy` を `task.create` 以外の操作に付けた（D4）。
pub(crate) const STRATEGY_NOT_APPLICABLE: &str = "strategy_not_applicable";

/// `/cos/operations` の欄 `strategy` の型（ADR 2026-11-22-parent-checkpoint-evaluator D1.1。定義は task-core の 1 つ）。
pub(crate) use task_core::strategy_ref::StrategyRef;

/// 欄 `strategy` のある要求の検査。通れば `Ok(())`、違反があれば 422。
pub(crate) fn check(
    store: &SqliteStore,
    env: &DispatchEnv,
    matched: &Matched,
    body: &Value,
    strategy: &StrategyRef,
) -> Result<(), ApiProblem> {
    if matched.action != "task.create" {
        return Err(unprocessable(
            STRATEGY_NOT_APPLICABLE,
            format!(
                "strategy is accepted only with task.create, not {}",
                matched.action
            ),
        ));
    }
    let violations = violations(store, env, body, strategy)?;
    refusal(&violations).map_or(Ok(()), Err)
}

fn refusal(violations: &[Violation]) -> Option<ApiProblem> {
    let first = violations.first()?;
    let mut rules: Vec<Rule> = violations.iter().map(|v| v.rule).collect();
    rules.sort();
    rules.dedup();
    let mut codes: Vec<&str> = rules.iter().map(|r| r.code()).collect();
    codes.sort_unstable();
    codes.dedup();
    let detail = violations
        .iter()
        .take(8)
        .map(|v| format!("{}: {}", v.path, v.detail))
        .collect::<Vec<_>>()
        .join("; ");
    Some(
        unprocessable(
            first.rule.code(),
            format!("the strategy cannot be executed: {detail}"),
        )
        .with_extra("rules", &rules)
        .with_extra("codes", &codes)
        .with_extra("violations", violations),
    )
}

fn violation(rule: Rule, path: &str, detail: &str) -> Violation {
    Violation {
        rule,
        path: path.into(),
        detail: detail.into(),
    }
}

fn bare(sha: &str) -> &str {
    sha.strip_prefix("sha256:").unwrap_or(sha)
}

/// 照合の文脈を集めて検査する。参照の文書が読めない段階の違反はそこで返す（検査する文書が無い）。
fn violations(
    store: &SqliteStore,
    env: &DispatchEnv,
    body: &Value,
    strategy: &StrategyRef,
) -> Result<Vec<Violation>, ApiProblem> {
    let project = match body
        .get("project_id")
        .and_then(Value::as_str)
        .and_then(|raw| raw.parse::<ProjectId>().ok())
    {
        Some(id) => store.project_get(id).map_err(store_problem)?,
        None => None,
    };
    let Some(project) = project else {
        return Ok(vec![violation(
            Rule::OtherProject,
            "request.body.project_id",
            "作る task に案件が無い（戦略の文書の案件と一致しない）",
        )]);
    };
    let target = project.id.to_string();
    let roots = &env.api.inner.view.workspace_roots;
    let mut reader = RefReader::new(store, roots, env.kb_root.as_deref().ok());
    let mut out = Vec::new();
    let source = match strategy.task_id.parse::<TaskId>() {
        Ok(id) => store.get(id).map_err(store_problem)?,
        Err(_) => None,
    };
    let Some(source) = source else {
        return Ok(vec![violation(
            Rule::SourceMissing,
            "strategy.task_id",
            "文書を作った task が無い",
        )]);
    };
    if source.project_id.map(|p| p.to_string()) != Some(target.clone()) {
        out.push(violation(
            Rule::OtherProject,
            "strategy.task_id",
            "文書を作った task が作る task と別の案件",
        ));
    }
    let produced = reader
        .produced(source.id, &strategy.name)
        .map_err(store_problem)?;
    let Some((run_id, artifact)) = produced
        .iter()
        .find(|(_, a)| bare(&a.sha256) == bare(&strategy.sha256))
    else {
        out.push(violation(
            Rule::SourceMissing,
            "strategy",
            "文書を作った task にこの name・sha256 の成果物が無い",
        ));
        return Ok(out);
    };
    let Some(bytes) = crate::files::artifact_bytes(store, roots, &source, &artifact.path) else {
        out.push(violation(
            Rule::SourceMissing,
            "strategy",
            "成果物の file が workspace に無い",
        ));
        return Ok(out);
    };
    if format!("{:x}", Sha256::digest(&bytes)) != bare(&artifact.sha256) {
        out.push(violation(
            Rule::ContentHash,
            "strategy",
            "成果物の file が記録の後に書き換えられた",
        ));
        return Ok(out);
    }
    let doc: Option<StrategyDocument> = serde_json::from_slice(&bytes).ok();
    let rows = store.decisions_list(None).map_err(store_problem)?;
    let mut ctx = CheckContext {
        intent: Intent::Execute,
        project_id: target.clone(),
        request_sha256: sha256_hex(&project.request),
        roadmap_version: store
            .roadmap_approved(&target)
            .map_err(store_problem)?
            .map(|v| v.version),
        artifact: ArtifactFacts {
            name: artifact.name.clone(),
            sha256: artifact.sha256.clone(),
            run_id: run_id.clone(),
        },
        // 付記 2026-12-11（pivot-fix4）D3: 型に合わない記録と書き換わった記録は key を占めない（承認の要求の検査と同じ判定）。
        key_sha256s: strategy::record_sha256s(produced.iter().map(|(_, a)| a), |a| {
            crate::files::artifact_bytes(store, roots, &source, &a.path)
        }),
        chain: Vec::new(),
        approval: None,
        latest_approved_version: None,
        references: Vec::new(),
    };
    // 付記 2026-12-16（pivot-fix8）D2: 文脈は検査が意味の検査に使う文書（型の誤りの欄を例に置き換えた文書）から組む
    // （承認の要求の検査と同じ）。実行の事実（`check_execution`）は型にそのまま合う文書だけで見る。
    if let Some(doc) = &strategy::document_as_checked(&bytes) {
        reader
            .fill_context(&project, doc, &mut ctx)
            .map_err(store_problem)?;
        ctx.approval = approval(&rows, source.id, doc, &strategy.sha256);
        for subject in human_approvals(&mut reader, &rows, &target, &doc.strategy_id)? {
            ctx.latest_approved_version = ctx.latest_approved_version.max(Some(subject.version));
            if subject.version == doc.version {
                ctx.key_sha256s.push(subject.sha256);
            }
        }
    }
    out.extend(strategy::validate_document(&bytes, &ctx));
    if let Some(doc) = &doc {
        let facts = execution_facts(store, roots, &source, doc, &ctx.chain, body, strategy)?;
        out.extend(strategy::check_execution(doc, &facts));
    }
    Ok(out)
}

/// ADR 2026-11-22-strategy-review-critic D5: 実行の入口の事実（読むだけ。規則は `check_execution`）。
fn execution_facts(
    store: &SqliteStore,
    roots: &WorkspaceRoots,
    source: &Task,
    doc: &StrategyDocument,
    chain: &[PreviousVersion],
    body: &Value,
    strategy: &StrategyRef,
) -> Result<ExecutionFacts, ApiProblem> {
    // D3.7: Critic の対象は文書を作った task の全 run の成果物から導く（衝突した版は対象でない）。記録を数えるかは
    // 付記 2026-12-11（pivot-fix4）D3 の判定で、key_sha256s と同じ読み手で file を読む。
    let events = store.events_for(source.id).map_err(store_problem)?;
    let subjects = critic_subjects(&events, |a| {
        crate::files::artifact_bytes(store, roots, source, &a.path)
    });
    let critiqued = subjects.iter().any(|s| {
        !s.conflict && s.name == strategy.name && bare(&s.sha256) == bare(&strategy.sha256)
    });
    // D2.3: 参照した版と鎖の前の版（`chain[i]` は `version - 1 - i`）の X(v)。
    let mut versions = vec![(
        doc.version,
        strategy.name.as_str(),
        strategy.sha256.as_str(),
    )];
    for (i, prev) in chain.iter().enumerate() {
        let Some(version) = u32::try_from(i + 1)
            .ok()
            .and_then(|back| doc.version.checked_sub(back))
        else {
            break;
        };
        versions.push((version, &prev.pointer.name, &prev.pointer.sha256));
    }
    // D2.3 の X(v) の元（ADR 2026-11-22-parent-checkpoint-evaluator D1.1 の照会の全件。版ごとの選別はここで行う）。
    let operations = strategy_reads::strategy_task_creates(store, None).map_err(store_problem)?;
    let mut experiments = Vec::new();
    for (version, name, sha256) in versions {
        let of_version = operations
            .iter()
            .filter(|(_, op)| op.name == name && bare(&op.sha256) == bare(sha256));
        for (target_id, op) in of_version {
            let task_id = target_id.clone();
            let terminal = match task_id.parse::<TaskId>() {
                Ok(id) => store.get(id).map_err(store_problem)?.is_some_and(|t| {
                    matches!(t.status, Status::Done | Status::Failed | Status::Cancelled)
                }),
                Err(_) => false,
            };
            experiments.push(ExperimentTask {
                version,
                task_id,
                candidate: op.candidate.clone(),
                terminal,
            });
        }
    }
    Ok(ExecutionFacts {
        source_done: source.status == Status::Done,
        critiqued,
        experiments,
        execution: body
            .get("execution")
            .and_then(|v| serde_json::from_value::<ExecutionMode>(v.clone()).ok()),
        candidate: strategy.candidate.clone(),
        max_wall_secs: body.get("max_wall_secs").and_then(Value::as_u64),
    })
}

/// D2.2 の 1・2: 文書を作った task の、この版の key の決定（問いの sha256 が文書と同じものを先に選ぶ）。
fn approval(
    rows: &[DecisionRow],
    source: TaskId,
    doc: &StrategyDocument,
    sha256: &str,
) -> Option<DecisionRecord> {
    let key = strategy::approval_decision_key(doc.version);
    let mut own: Vec<&DecisionRow> = rows
        .iter()
        .filter(|r| r.task_id == source && r.key == key)
        .collect();
    own.sort_by_key(|r| {
        strategy::approval_subject(&r.request.question).is_none_or(|s| s.sha256 != bare(sha256))
    });
    own.first().map(|row| DecisionRecord::from_row(row))
}

/// 作る task の案件（`target`）の、同じ `strategy_id` の決定のうち、D2.2 の 2〜5（[`strategy::human_approval`]）を満たす人の
/// 承認（問いの文書）。
fn human_approvals(
    reader: &mut RefReader<'_>,
    rows: &[DecisionRow],
    target: &str,
    strategy_id: &str,
) -> Result<Vec<strategy::ApprovalSubject>, ApiProblem> {
    let mut out = Vec::new();
    for row in rows {
        let Ok((subject, _)) = strategy::human_approval(&DecisionRecord::from_row(row)) else {
            continue;
        };
        if subject.strategy_id == strategy_id
            && reader
                .task_project(row.task_id)
                .map_err(store_problem)?
                .flatten()
                .as_deref()
                == Some(target)
        {
            out.push(subject);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod tests;
