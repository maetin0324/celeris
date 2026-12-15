//! ADR-0079 D9（Phase R2b）と ADR 2026-12-15-reviewer-not-judged-no-worker-rerun D4: kind task の unit の子が基盤の分類
//! （`classify_task_failure` の infra）で `failed` になったときの決着。人への質問にはしない。
//!
//! - reviewer が判定できなかった子（子の events の `derive::reviewer_not_judged_reviews` が 1 以上で、子を rereview できる）は、
//!   worker から作り直さない。同じ worker の出力で初めてなら同じ子を `Trigger::Rereview` で判定だけやり直し、rereview の後も
//!   判定できなければ unit を `blocked(infra)` にして障害通知を出す（rereview は `MAX_CHILD_INFRA_RETRIES` に数えない）。
//! - それ以外は D9 のまま: この版で作り直した回数が `MAX_CHILD_INFRA_RETRIES`（1）未満なら同じ unit から新しい子を作り、使い切って
//!   いれば unit を `blocked(infra)` にして障害通知（`TaskFailed`）を出す。
//!
//! store だけを使う（`dispatcher` を使わない。`dispatcher` → ここ の一方向）。`Dispatcher::handle_child_infra_failure` が呼ぶ。

use task_core::{
    Event, ExecutionPlanRow, GenreSpec, NotificationKind, RoleSpec, SqliteStore, StoreError, Task,
    Trigger, WorkUnitBlockedReason, WorkUnitRow, WorkUnitStatus,
};
use task_ops::OpsError;
use task_ops::tree::ChildFailure;
use time::OffsetDateTime;

/// 基盤の分類で failed になった子と、その unit・親・計画。
pub(crate) struct ChildInfraFailure<'a> {
    pub(crate) parent: &'a Task,
    pub(crate) plan: &'a ExecutionPlanRow,
    pub(crate) unit: &'a WorkUnitRow,
    pub(crate) child: &'a Task,
    pub(crate) failure: &'a ChildFailure,
    pub(crate) now: OffsetDateTime,
    /// `now` の RFC 3339（unit の行の `updated_at`）。
    pub(crate) at: String,
}

/// 子の基盤の失敗を決着させる（上の module の注釈の規則）。`roles`・`genres` は作り直す子の組み立てに使う組織の設定。
pub(crate) fn settle(
    store: &SqliteStore,
    roles: &[RoleSpec],
    genres: &[GenreSpec],
    f: ChildInfraFailure<'_>,
) -> Result<(), OpsError> {
    let child_events = store.events_for(f.child.id)?;
    let not_judged = task_ops::derive::reviewer_not_judged_reviews(&child_events);
    if not_judged > 0 && task_ops::comment::can_rereview(f.child, &child_events) {
        if not_judged == 1 {
            return rereview_child(store, &f);
        }
        let what = format!(
            "reviewer に判定されずに終わりました（rereview の後も {not_judged} 回続いた。worker から作り直さない）"
        );
        return block(store, &f, &what, f.failure.reason.clone());
    }
    recreate_or_block(store, roles, genres, &f)
}

/// D4: 同じ子を判定だけやり直す（子の events に遷移と理由、親の events に理由）。unit は `running` のまま、子も同じ。
fn rereview_child(store: &SqliteStore, f: &ChildInfraFailure<'_>) -> Result<(), OpsError> {
    let (parent, u, child) = (f.parent, f.unit, f.child);
    let note = format!(
        "子 task「{}」（{}）は reviewer が判定できずに終わりました（{}）。worker から作り直さず、同じ子の判定だけをやり直します（unit {}。ADR 2026-12-15-reviewer-not-judged-no-worker-rerun D4）。",
        child.title, child.id, f.failure.reason, u.key
    );
    let progress = vec![Event::worker_progress(String::new(), note.clone())];
    match store.apply_transition_with_events(child.id, Trigger::Rereview, progress) {
        Ok(_) => {}
        // 読みの後に人・CoS が同じ子を rereview・reopen した。次の照合が子の今の状態を写す。
        Err(StoreError::InvalidTransition(e)) => {
            tracing::warn!(task_id = %parent.id, work_unit = %u.key, child_id = %child.id, error = %e, "could not send the child back to review; it changed after it was read");
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    }
    store.append_event(parent.id, &Event::worker_progress(String::new(), note))?;
    tracing::warn!(task_id = %parent.id, work_unit = %u.key, child_id = %child.id, "the reviewer could not judge the child task; re-reviewing the same child instead of recreating it (ADR 2026-12-15-reviewer-not-judged-no-worker-rerun D4)");
    Ok(())
}

/// D9: 作り直しの回数が残れば同じ unit から新しい子（attempt + 1、同じ基点）を作る。unit は `running` のまま
/// （`WorkUnitTransitioned{child_infra_retry}` と `ChildTaskCreated`）。使い切っていれば・作れなければ [`block`]。
fn recreate_or_block(
    store: &SqliteStore,
    roles: &[RoleSpec],
    genres: &[GenreSpec],
    f: &ChildInfraFailure<'_>,
) -> Result<(), OpsError> {
    let (parent, plan, u, child, now) = (f.parent, f.plan, f.unit, f.child, f.now);
    let task_id = parent.id;
    let events = store.events_for(task_id)?;
    let retries = task_ops::tree::child_infra_retries(&events, &u.id);
    let child_id = child.id.to_string();
    let mut block_reason = f.failure.reason.clone();
    if retries < task_core::tree::MAX_CHILD_INFRA_RETRIES {
        let decisions = task_ops::tree::answered_decisions(store, task_id, &u.needs_decisions)?
            .unwrap_or_default();
        let built = match plan.spec.units.iter().find(|s| s.key == u.key) {
            None => Err(format!("unit {} is not in the active plan", u.key)),
            Some(unit_spec) => task_ops::tree::build_child_task(
                store, parent, &plan.id, unit_spec, &decisions, roles, genres, now,
            ),
        };
        match built {
            Ok((mut next, _downgrades)) => {
                let attempt = task_ops::tree::child_attempts(&events, &u.key) + 1;
                if let Some(tree) = next.tree.as_mut() {
                    // 基点は同じ（親のブランチは段階の途中では動かない。ADR-0079 D6）。
                    tree.base_commit =
                        task_core::tree::child_base_commit(child).map(str::to_string);
                    if let Some(pu) = tree.parent_unit.as_mut() {
                        pu.attempt = attempt;
                    }
                }
                let depth = task_core::tree::depth_of(&next);
                let mut row = u.clone();
                row.child_task_id = Some(next.id.to_string());
                row.updated_at = f.at.clone();
                let parent_events = vec![
                    Event::WorkUnitTransitioned {
                        work_unit_id: u.id.clone(),
                        key: u.key.clone(),
                        from: WorkUnitStatus::Running,
                        to: WorkUnitStatus::Running,
                        reason: task_ops::tree::CHILD_INFRA_RETRY_REASON.to_string(),
                        run_id: None,
                    },
                    Event::ChildTaskCreated {
                        plan_id: plan.id.clone(),
                        unit_key: u.key.clone(),
                        child_task_id: next.id,
                        depth,
                    },
                    Event::worker_progress(
                        String::new(),
                        format!(
                            "子 task「{}」（{}）が基盤の失敗で終わりました（{}）。質問にはせず、同じ unit {} から子を作り直します（attempt {attempt}。ADR-0079 D9）。",
                            child.title, child.id, f.failure.reason, u.key
                        ),
                    ),
                ];
                if store.tree_child_create(task_id, &next, row, parent_events, Some(&child_id))? {
                    tracing::warn!(%task_id, work_unit = %u.key, failed_child = %child.id, child_id = %next.id, attempt, "the child task failed for an infrastructure reason; recreated it from the same unit (ADR-0079 D9)");
                }
                return Ok(());
            }
            Err(reason) => {
                block_reason = format!("{block_reason}（作り直せませんでした: {reason}）");
            }
        }
    }
    let attempts = retries + 1;
    let what =
        format!("基盤の失敗で終わりました（自動の作り直し {retries} 回の後。計 {attempts} 回）");
    block(store, f, &what, block_reason)
}

/// unit を `blocked(infra)`（reason `child_infra_failed`）にし、障害通知（`TaskFailed`、key `tree-infra:<unit id>:<子 id>`）を
/// 1 件出す。段階は完了しない（親は `ready` のまま待つ）。同じ段階の他の unit・兄弟の子は止めない。`what` は子の終わり方の句。
fn block(
    store: &SqliteStore,
    f: &ChildInfraFailure<'_>,
    what: &str,
    reason: String,
) -> Result<(), OpsError> {
    let (parent, u, child, now) = (f.parent, f.unit, f.child, f.now);
    let task_id = parent.id;
    let mut row = u.clone();
    row.status = WorkUnitStatus::Blocked;
    row.blocked_reason = Some(WorkUnitBlockedReason::Infra);
    row.clear_lease();
    row.updated_at = f.at.clone();
    let body = format!(
        "障害（infra）: 子 task「{}」が{what}: {reason}。unit {} は blocked(infra)、親「{}」の段階 {} は止まり、兄弟は続きます。再試行は人の操作で（ADR-0079 D9）。",
        child.title,
        u.key,
        parent.title,
        u.phase.as_deref().unwrap_or("-")
    );
    store.work_units_apply(
        task_id,
        Vec::new(),
        vec![row],
        vec![
            Event::WorkUnitTransitioned {
                work_unit_id: u.id.clone(),
                key: u.key.clone(),
                from: u.status,
                to: WorkUnitStatus::Blocked,
                reason: task_ops::tree::CHILD_INFRA_FAILED_REASON.to_string(),
                run_id: None,
            },
            Event::worker_progress(String::new(), body.clone()),
        ],
    )?;
    let child_id = child.id;
    tracing::error!(%task_id, work_unit = %u.key, %child_id, "the child task failed again for an infrastructure reason; the unit is blocked(infra) and a failure notification is raised (ADR-0079 D9)");
    if let Err(e) = store.notification_upsert_pending(
        NotificationKind::TaskFailed,
        &format!("tree-infra:{}:{child_id}", u.id),
        &body,
        parent.project_id,
        now,
    ) {
        tracing::error!(%task_id, error = %e, "failed to record the infra failure notification");
    }
    Ok(())
}
