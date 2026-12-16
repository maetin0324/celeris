//! ADR-0079 D9（Phase R2b）と ADR 2026-12-15-reviewer-not-judged-no-worker-rerun D4: kind task の unit の子が基盤の分類
//! （`classify_task_failure` の infra）で `failed` になったときの決着。人への質問にはしない。
//!
//! - reviewer が判定できなかった子（子の events の `derive::reviewer_not_judged_reviews` が 1 以上で、子を rereview できる）は、
//!   worker から作り直さない。同じ worker の出力で初めてなら同じ子を `Trigger::Rereview` で判定だけやり直し、rereview の後も
//!   判定できなければ unit を `blocked(infra)` にして障害通知を出す（rereview は `MAX_CHILD_INFRA_RETRIES` に数えない）。
//! - それ以外は D9 のまま: この版で作り直した回数が `MAX_CHILD_INFRA_RETRIES`（1）未満なら同じ unit から新しい子を作り、使い切って
//!   いれば unit を `blocked(infra)` にして障害通知（`TaskFailed`）を出す。
//! - この版で 1 回でも `blocked(infra)` になった unit の子は、上の 2 つのどちらも自動ではやり直さず、すぐ `blocked(infra)` に戻す
//!   （ADR 2026-12-16-blocked-infra-unit-retry D5。やり直すのは人: `task_ops::unit_retry`）。
//!
//! [`following_units`] は、子が直接 rereview・reopen された `blocked(infra)` の unit を子に追わせる（同 ADR D4）。
//!
//! store だけを使う（`dispatcher` を使わない。`dispatcher` → ここ の一方向）。`Dispatcher::handle_child_infra_failure` と
//! `Dispatcher::reconcile_tree_units` が呼ぶ。

use task_core::{
    Event, ExecutionPlanRow, GenreSpec, NotificationKind, RoleSpec, SqliteStore, Status,
    StoreError, Task, TaskId, Trigger, WorkUnitBlockedReason, WorkUnitRow, WorkUnitStatus,
};
use task_ops::OpsError;
use task_ops::tree::ChildFailure;
use task_ops::unit_retry::{is_blocked_infra, recreated_child, resume_unit_tx};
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

/// 節点 `node_id` の unit の行（`seq` 昇順）。`blocked(infra)` で、子が `failed` でなくなった（人・CoS が直接 rereview・reopen した）
/// unit は `running` に戻してから返す（`child_resumed`）。子がもう終端なら、呼び出し側の照合が `running` の unit として写す。
pub(crate) fn following_units(
    store: &SqliteStore,
    node_id: TaskId,
) -> Result<Vec<WorkUnitRow>, StoreError> {
    let units = store.work_units_for(node_id)?;
    let mut resumed = false;
    for u in units.iter().filter(|u| is_blocked_infra(u)) {
        let Some(child_id) = (u.child_task_id.as_deref()).and_then(|s| s.parse::<TaskId>().ok())
        else {
            continue;
        };
        let Some(child) = store.get(child_id)?.filter(|c| c.status != Status::Failed) else {
            continue;
        };
        let note = format!(
            "子 task「{}」（{child_id}）が直接やり直されたので、unit {} は blocked(infra) から戻り、その子の結果を待ちます（ADR 2026-12-16-blocked-infra-unit-retry D4）。",
            child.title, u.key
        );
        let (reason, now) = (
            task_ops::tree::CHILD_RESUMED_REASON,
            OffsetDateTime::now_utc(),
        );
        resumed |= store.write_tx(|tx| resume_unit_tx(tx, node_id, u, reason, &note, now))?;
        tracing::info!(task_id = %node_id, work_unit = %u.key, %child_id, child_status = ?child.status, "the child of a blocked(infra) unit was resumed directly; the unit follows it (ADR 2026-12-16-blocked-infra-unit-retry D4)");
    }
    match resumed {
        true => store.work_units_for(node_id),
        false => Ok(units),
    }
}

/// 子の基盤の失敗を決着させる（上の module の注釈の規則）。`roles`・`genres` は作り直す子の組み立てに使う組織の設定。
pub(crate) fn settle(
    store: &SqliteStore,
    roles: &[RoleSpec],
    genres: &[GenreSpec],
    f: ChildInfraFailure<'_>,
) -> Result<(), OpsError> {
    let parent_events = store.events_for(f.parent.id)?;
    let blocks = task_ops::tree::child_infra_blocks(&parent_events, &f.unit.id);
    if blocks > 0 {
        let what = format!(
            "やり直しの後も基盤の失敗で終わりました（この計画で unit が止まるのは {} 回目。自動では続けない）",
            blocks + 1
        );
        return block(store, &f, &what, f.failure.reason.clone(), blocks);
    }
    let child_events = store.events_for(f.child.id)?;
    let not_judged = task_ops::derive::reviewer_not_judged_reviews(&child_events);
    if not_judged > 0 && task_ops::comment::can_rereview(f.child, &child_events) {
        if not_judged == 1 {
            return rereview_child(store, &f);
        }
        let what = format!(
            "reviewer に判定されずに終わりました（rereview の後も {not_judged} 回続いた。worker から作り直さない）"
        );
        return block(store, &f, &what, f.failure.reason.clone(), blocks);
    }
    recreate_or_block(store, roles, genres, &f, &parent_events)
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
    events: &[(u64, Event)],
) -> Result<(), OpsError> {
    let (parent, plan, u, child, now) = (f.parent, f.plan, f.unit, f.child, f.now);
    let task_id = parent.id;
    let retries = task_ops::tree::child_infra_retries(events, &u.id);
    let mut block_reason = f.failure.reason.clone();
    if retries < task_core::tree::MAX_CHILD_INFRA_RETRIES {
        match recreated_child(store, roles, genres, parent, plan, u, child, events, now)? {
            Ok(next) => {
                let (attempt, next_id) = (next.attempt, next.child.id);
                let parent_events = vec![
                    Event::WorkUnitTransitioned {
                        work_unit_id: u.id.clone(),
                        key: u.key.clone(),
                        from: WorkUnitStatus::Running,
                        to: WorkUnitStatus::Running,
                        reason: task_ops::tree::CHILD_INFRA_RETRY_REASON.to_string(),
                        run_id: None,
                    },
                    next.created,
                    Event::worker_progress(
                        String::new(),
                        format!(
                            "子 task「{}」（{}）が基盤の失敗で終わりました（{}）。質問にはせず、同じ unit {} から子を作り直します（attempt {attempt}。ADR-0079 D9）。",
                            child.title, child.id, f.failure.reason, u.key
                        ),
                    ),
                ];
                let prev = child.id.to_string();
                if store.tree_child_create(
                    task_id,
                    &next.child,
                    next.unit,
                    parent_events,
                    Some(&prev),
                )? {
                    tracing::warn!(%task_id, work_unit = %u.key, failed_child = %child.id, child_id = %next_id, attempt, "the child task failed for an infrastructure reason; recreated it from the same unit (ADR-0079 D9)");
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
    block(store, f, &what, block_reason, 0)
}

/// unit を `blocked(infra)`（reason `child_infra_failed`）にし、障害通知（`TaskFailed`、key `tree-infra:<unit id>:<子 id>`）を
/// 1 件出す。段階は完了しない（親は `ready` のまま待つ）。同じ段階の他の unit・兄弟の子は止めない。`what` は子の終わり方の句、`blocks` は
/// この版でこれまでに `blocked(infra)` になった回数。2 回目からは key の末尾に回数を付ける（通知は同じ key を捨てるので、同じ子の
/// rereview・reopen がまた失敗したときに出なくなる。ADR 2026-12-16-blocked-infra-unit-retry D5）。
fn block(
    store: &SqliteStore,
    f: &ChildInfraFailure<'_>,
    what: &str,
    reason: String,
    blocks: u32,
) -> Result<(), OpsError> {
    let (parent, u, child, now) = (f.parent, f.unit, f.child, f.now);
    let task_id = parent.id;
    let mut row = u.clone();
    row.status = WorkUnitStatus::Blocked;
    row.blocked_reason = Some(WorkUnitBlockedReason::Infra);
    row.clear_lease();
    row.updated_at = f.at.clone();
    let body = format!(
        "障害（infra）: 子 task「{}」が{what}: {reason}。unit {} は blocked(infra)、親「{}」の段階 {} は止まり、兄弟は続きます。原因を直したら、親の task の画面の「この unit をやり直す」で再開してください（子 task を直接 rereview・reopen しても戻ります）。",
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
    let key = match blocks {
        0 => format!("tree-infra:{}:{child_id}", u.id),
        n => format!("tree-infra:{}:{child_id}:{}", u.id, n + 1),
    };
    if let Err(e) = store.notification_upsert_pending(
        NotificationKind::TaskFailed,
        &key,
        &body,
        parent.project_id,
        now,
    ) {
        tracing::error!(%task_id, error = %e, "failed to record the infra failure notification");
    }
    Ok(())
}
