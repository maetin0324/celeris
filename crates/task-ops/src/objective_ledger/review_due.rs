//! ADR 2026-12-16-objective-decision-loop 付記 A5 (3): 定期の見直し（`cos_review` の入力）の節「再評価の来た保留」。
//!
//! - root が完了しない間に期限が来た保留と、範囲（付記 A6）の task が保留の後に違う指紋で失敗した保留を、CoS に届ける。
//!   失敗の指紋を待つ保留も同じ材料で当たる。失敗でない指紋（提案・完了・冪等キー）は、完了のまとめと triage が届ける。
//! - 材料は store の判断の一覧と失敗への遷移の event、判定は [`due_reevaluations`] だけ。扱い済みかは判断の記録から決まるので、
//!   前回の見直しの時刻を引数に持たない。見直しの run が記録せずに終わっても、次の見直しに同じ行が出る。

use task_core::objective_decisions::list_for_project;
use task_core::store::{SqliteStore, StoreError};
use task_core::{ListFilter, ListOrder, Project, ProjectId, TaskId};

use super::*;
use crate::cos_review::cut;
use crate::view::ALL_EVENTS;

/// 節「再評価の来た保留」の行（案件は `project_list` の順、案件の中は鍵の順）。アーカイブした案件は、見直しのほかの節と
/// 同じく出さない。同じ store と `now` なら同じ行を返す。
pub fn review_due_lines(
    store: &SqliteStore,
    now: OffsetDateTime,
) -> Result<Vec<String>, StoreError> {
    let mut lines = Vec::new();
    for project in store.project_list()? {
        if project.archived_at.is_some() {
            continue;
        }
        let decisions = list_for_project(store, &project.id.to_string())?;
        let failures = match oldest_hold_on_an_occurrence(&decisions) {
            Some(since) => failures_after(store, project.id, since)?,
            None => Vec::new(),
        };
        let due = due_reevaluations(&decisions, &failures, now);
        lines.extend(due.iter().map(|d| review_line(&project, d)));
    }
    Ok(lines)
}

/// 出来事（指紋・証拠）を待つ今の保留のうち、最も古いものの時刻。`None` なら失敗の event を読まなくてよい。
fn oldest_hold_on_an_occurrence(decisions: &[ObjectiveDecision]) -> Option<OffsetDateTime> {
    latest_by_key(decisions)
        .into_values()
        .filter(|d| d.entry.kind == Kind::Hold)
        .filter(|d| {
            !matches!(
                d.entry.reevaluate_when,
                None | Some(ReevaluateWhen::Deadline(_))
            )
        })
        .map(|d| d.created_at)
        .min()
}

/// 案件の task の、`since` より後の失敗への遷移。今の状態は見ない（失敗の後に再開した task の失敗も証拠）。
fn failures_after(
    store: &SqliteStore,
    project: ProjectId,
    since: OffsetDateTime,
) -> Result<Vec<Occurrence>, StoreError> {
    let filter = ListFilter {
        project_id: Some(project),
        ..ListFilter::default()
    };
    let tasks = store
        .list_page(&filter, ListOrder::CreatedDesc, None, usize::MAX)?
        .items;
    let ids: Vec<TaskId> = tasks.iter().map(|t| t.id).collect();
    let last_event = store.latest_event_ts(&ids)?;
    let mut out = Vec::new();
    for task in &tasks {
        // `since` の後に event の無い task の event は読まない。
        match last_event.get(&task.id) {
            Some(ts) if OffsetDateTime::parse(ts, &Rfc3339)? > since => {}
            _ => continue,
        }
        let mut failures = Vec::new();
        for row in store.event_rows_for(task.id, None, ALL_EVENTS)? {
            if let Some(f) = fingerprint_of(FingerprintSource::Failure(&row.event)) {
                failures.push((OffsetDateTime::parse(&row.ts, &Rfc3339)?, f));
            }
        }
        failures.retain(|(at, _)| *at > since);
        if failures.is_empty() {
            continue;
        }
        let scopes = evidence_scopes(store, task)?;
        out.extend(failures.into_iter().map(|(at, fingerprint)| Occurrence {
            at,
            fingerprints: vec![fingerprint],
            evidence_scopes: scopes.clone(),
        }));
    }
    Ok(out)
}

/// 1 行: 案件（`objective.decide` に要る id を含む）、保留の鍵と当たった条件、保留の理由。
fn review_line(project: &Project, due: &DueReevaluation) -> String {
    format!(
        "- {} ({}) {}。保留の理由: {}",
        project.title,
        project.id,
        reevaluation_line(due),
        cut(&due.hold.entry.reason, REASON_CHARS)
    )
}
