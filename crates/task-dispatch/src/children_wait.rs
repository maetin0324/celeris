//! ADR-0016 M5・ADR 2026-12-06-review-children-wait-from-events: 委譲した子の終端を待つ親（全 pass の判定を記録したまま
//! 完了を保留している `reviewing` の task）を、SQLite の events と `pending_children` から導く。dispatcher のメモリには
//! 持たない（再起動で消えて reviewer run を起こし直す不具合の owner）。`settle_awaiting_children`・`recover_reviews`・
//! `is_idle`・snapshot の `task_waits` がここを読む。

use task_core::{Event, SqliteStore, Status, Task};
use task_ops::OpsError;

/// D1: 全 pass の判定を記録したまま完了を保留している review の `run_id`（review した worker run）。events を後ろから見て、
/// `Transitioned` か `WorkerStarted`（役割を問わない）に当たるまでの `ReviewVerdict` を集め、1 件以上あって全て pass なら
/// 最後の判定の `run_id`。判定の後に遷移か新しい run（reviewer run を含む）があれば `None`。全 pass の後に遷移を書かないのは
/// 委譲した子を待つ親だけなので、`reviewing` の task ではこれが子待ちの正本になる。
pub fn review_passed_pending_completion(events: &[(u64, Event)]) -> Option<String> {
    let mut latest: Option<&str> = None;
    for (_, ev) in events.iter().rev() {
        match ev {
            Event::Transitioned { .. } | Event::WorkerStarted { .. } => break,
            Event::ReviewVerdict { pass: false, .. } => return None,
            Event::ReviewVerdict { run_id, .. } => {
                latest.get_or_insert(run_id);
            }
            _ => {}
        }
    }
    latest.map(str::to_string)
}

/// D2: `reviewing` の task に D1 を当てた、review した run の id。reviewing でなければ `None`。
/// dispatcher の `settle_awaiting_children` が読む。
pub fn review_children_wait(store: &SqliteStore, task: &Task) -> Result<Option<String>, OpsError> {
    if task.status != Status::Reviewing {
        return Ok(None);
    }
    Ok(review_passed_pending_completion(
        &store.events_for(task.id)?,
    ))
}

/// D2: 子待ちの親か。判定が全 pass で記録済みで、委譲した子に終端でないものがある。dispatcher の `recover_reviews`・
/// `is_idle`・snapshot の `task_waits`（M7）が読む。子が全て終端なら子待ちではない（`settle_awaiting_children` が進めるか、
/// 進めなければ `recover_reviews` が review し直す）。
pub fn awaits_children_after_review(store: &SqliteStore, task: &Task) -> Result<bool, OpsError> {
    Ok(review_children_wait(store, task)?.is_some()
        && task_ops::delegate::pending_children(store, task.id)? > 0)
}

#[cfg(test)]
mod tests {
    use super::review_passed_pending_completion;
    use task_core::{Event, RunRole, Status};

    fn verdict(run_id: &str, criterion_idx: usize, pass: bool, reason: &str) -> Event {
        Event::ReviewVerdict {
            run_id: run_id.to_string(),
            criterion_idx,
            pass,
            reason: reason.to_string(),
        }
    }

    fn transitioned(reason: &str) -> Event {
        Event::Transitioned {
            from: Status::Running,
            to: Status::Ready,
            reason: reason.to_string(),
        }
    }

    fn started(run_id: &str, role: Option<RunRole>) -> Event {
        Event::WorkerStarted {
            run_id: run_id.into(),
            adapter: "fake".into(),
            model: "m".into(),
            provider: None,
            account: None,
            role,
            task_role: None,
        }
    }

    fn seq(evs: Vec<Event>) -> Vec<(u64, Event)> {
        evs.into_iter()
            .enumerate()
            .map(|(i, e)| (i as u64, e))
            .collect()
    }

    /// ADR 2026-12-06-review-children-wait-from-events D1: 子待ちは「最後の全 pass の判定の後に遷移も新しい run も無い」。
    /// 守る不変条件: 再起動でメモリが空でも子待ちを events だけから導け、遷移・新しい run・不合格の判定の後は子待ちにしない。
    /// 既存の試験で検出できない理由: 子待ちはメモリの map だけにあり、events から導く関数が無かった。
    #[test]
    fn review_passed_pending_completion_is_the_last_all_pass_verdicts_without_a_later_run() {
        let waiting = vec![
            started("run-1", None),
            transitioned("worker_done"),
            started("rev-1", Some(RunRole::Reviewer)),
            verdict("run-1", 0, true, "ok"),
            verdict("run-1", 1, true, "ok"),
            Event::worker_progress(
                "run-1",
                "waiting for 1 delegated child task(s) before completing",
            ),
        ];
        assert_eq!(
            review_passed_pending_completion(&seq(waiting.clone())).as_deref(),
            Some("run-1")
        );
        // 判定の後に reviewer run が始まった（再 review）・遷移した・不合格が混ざる・判定が無いときは子待ちでない。
        for tail in [
            started("rev-2", Some(RunRole::Reviewer)),
            transitioned("review_pass"),
        ] {
            let mut evs = waiting.clone();
            evs.push(tail);
            assert_eq!(review_passed_pending_completion(&seq(evs)), None);
        }
        let mut failed = waiting.clone();
        failed.insert(4, verdict("run-1", 2, false, "missing"));
        assert_eq!(review_passed_pending_completion(&seq(failed)), None);
        assert_eq!(
            review_passed_pending_completion(&seq(waiting[..3].to_vec())),
            None
        );
    }
}
