//! ADR 2026-11-21-ancestor-objective-in-prompts D1: run の `RunContext.lineage.ancestors`（祖先の task の objective と受入
//! 条件の全文）を store から組む。worker・planner・WU の run（`Dispatcher::run_extras`）、final review の run
//! （`Dispatcher::review_human_inputs`）、設計 review の run（`health_review::design_gate`）が同じこの関数を使う。store を
//! 読むだけで、LLM を呼ばない。ADR 2026-11-21-strategy-evidence-contract D5（U3）: 同じ列から案件の `Project.request`
//! （`RunContext.lineage.project`）も組む。

use task_core::{ProjectId, SqliteStore, StoreError, Task, TaskId};
use task_worker::protocol::{AncestorContext, ProjectRequestContext, TaskLineageContext};

/// 対象 task から root への列の長さの上限（循環・深すぎる木に備える。ADR-0117 D1 の人の決定・回答の収集と同じ値）。
const MAX_CHAIN: usize = 32;

/// `task` から root へ辿った列（対象 task 自身が先頭、root が末尾）。上は木の親（`tree_parent`）、無ければ `parent_id`。
/// store に無い祖先・循環・上限で止める（辿れた所まで）。ADR-0117 D1 の人の決定・回答の収集と祖先の節が同じ列を使う。
pub(crate) fn chain_to_root(store: &SqliteStore, task: &Task) -> Result<Vec<Task>, StoreError> {
    let mut chain = vec![task.clone()];
    let mut cursor = task_core::tree::tree_parent(task).or(task.parent_id);
    while let Some(id) = cursor {
        if chain.iter().any(|t| t.id == id) || chain.len() >= MAX_CHAIN {
            break;
        }
        let Some(up) = store.get(id)? else {
            break;
        };
        cursor = task_core::tree::tree_parent(&up).or(up.parent_id);
        chain.push(up);
    }
    Ok(chain)
}

/// `chain_to_root` の列の祖先（対象 task 自身を除く）を root が先頭、親が末尾の順に。親の無い task では空。
pub(crate) fn ancestor_contexts(chain: &[Task]) -> Vec<AncestorContext> {
    chain
        .iter()
        .skip(1)
        .rev()
        .map(AncestorContext::from)
        .collect()
}

/// ADR 2026-11-21-strategy-evidence-contract D5.2: `chain_to_root` の列（対象 task が先頭）で最初に `project_id` を持つ
/// task とその案件。案件に属さない列では `None`。
pub(crate) fn chain_project(chain: &[Task]) -> Option<(TaskId, ProjectId)> {
    chain
        .iter()
        .find_map(|t| t.project_id.map(|project| (t.id, project)))
}

/// `chain_to_root` の列の `RunContext.lineage`（祖先と、[`chain_project`] の案件の `Project.request` の全文と sha256。子の
/// 要約は空）。案件に属さない列では `project` が `None`。ADR 2026-11-21-strategy-evidence-contract D5.3 と付記
/// 2026-12-05: 案件を持つのに案件の行が store に無いときは `Ok(None)` で、呼び出し側はその task の run を起こさない（人の
/// 元の目的の無い prompt で走らせない）。dispatch の admit は `AdmissionFact::ProjectRow` でこれを集め、その task だけを
/// ready のまま見送る。案件の行を読む store の失敗は `Err`。worker・planner・WU の run（`Dispatcher::run_extras`）は子の
/// 要約を足し、final review の reviewer の run（`Dispatcher::review_human_inputs`）と設計 review の run はそのまま使う。
pub(crate) fn chain_lineage(
    store: &SqliteStore,
    chain: &[Task],
) -> Result<Option<TaskLineageContext>, StoreError> {
    let project = match chain_project(chain) {
        None => None,
        Some((_, project_id)) => match store.project_get(project_id)? {
            Some(project) => Some(ProjectRequestContext::from(&project)),
            None => return Ok(None),
        },
    };
    Ok(Some(TaskLineageContext {
        ancestors: ancestor_contexts(chain),
        children: Vec::new(),
        project,
    }))
}

/// dispatch の admit の `AdmissionFact::ProjectRow` の fact（ADR 2026-11-21-strategy-evidence-contract 付記 2026-12-05）。
/// `task` の列の [`chain_lineage`] を `lineage` に入れ、案件を持たないか案件の行があるかを返す。行が無ければ task id と
/// 案件 id を warn する（admit はそのとき `AdmissionStop::ProjectRowMissing` で止め、dispatch_one はその task を ready の
/// まま見送る）。案件の行を読む store の失敗は `Err`。
pub(crate) fn lineage_fact(
    store: &SqliteStore,
    task: &Task,
    lineage: &mut Option<TaskLineageContext>,
) -> Result<bool, StoreError> {
    let chain = chain_to_root(store, task)?;
    *lineage = chain_lineage(store, &chain)?;
    if lineage.is_none()
        && let Some((owner, project_id)) = chain_project(&chain)
    {
        tracing::warn!(task_id = %task.id, %project_id, project_task_id = %owner, "the task's project row is not in the store; no run without the Project.request, task left ready");
    }
    Ok(lineage.is_some())
}

/// final review と設計 review の起動口の lineage。[`chain_lineage`] の `None`（案件の行が無い）を今までと同じ `Err` に写す
/// （ADR 2026-11-21-strategy-evidence-contract 付記 2026-12-05。この 2 つの起動口を見送りに替えるまで使う）。
pub(crate) fn review_lineage(
    store: &SqliteStore,
    chain: &[Task],
) -> Result<TaskLineageContext, StoreError> {
    chain_lineage(store, chain)?.ok_or_else(|| {
        let detail = match chain_project(chain) {
            Some((task, project_id)) => format!("project {project_id} of task {task}"),
            None => "the task's project".to_string(),
        };
        StoreError::Invalid(format!(
            "{detail} is not in the store; the run's Project.request cannot be read"
        ))
    })
}
