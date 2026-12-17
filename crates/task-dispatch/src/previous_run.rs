//! 直前の run の終わりについて次の run に渡す文脈（`RunContext.previous_run`）を events だけから作る純粋関数
//! （ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-16（pivot-fix8）D2）。
//!
//! 「直前の run」は同じ系列の 1 つ前の worker の run だけを指す: WU の run なら同じ WU の run、atomic の run なら WU に属さない
//! worker の run。それより前の run の理由は渡さない（直した後の run に古い理由を見せない）。planner・reviewer の run は系列に
//! 入らず、planner の run に渡すものは無い（replan の理由は `replan_reason` が運ぶ）。

use task_core::{Event, WorkUnitStatus};
use task_worker::protocol::PreviousRunContext;

/// この run（`run_id`）の文脈。`interrupt` は直前の run を止めた人のコメント（`task_ops::comment::interrupting_comment`）。
/// この run の `WorkerStarted` と、WU の run なら `running` への遷移が `events` にあること（どちらも dispatch が run を起こす前に書く）。
pub(crate) fn context(
    events: &[(u64, Event)],
    run_id: &str,
    interrupt: Option<String>,
) -> PreviousRunContext {
    let previous = previous_run(events, run_id);
    PreviousRunContext {
        interrupt,
        check_failures: previous
            .map(|run| check_failure_lines(events, run))
            .unwrap_or_default(),
        returned: previous.and_then(|run| returned_reasons(events, run)),
    }
}

/// `run_id` と同じ系列の 1 つ前の worker の run。初回の run と、worker の run でない（planner の）run は `None`。
fn previous_run<'a>(events: &'a [(u64, Event)], run_id: &str) -> Option<&'a str> {
    let unit = work_unit_of(events, run_id);
    let mut earlier = (events.iter().rev())
        .filter_map(|(_, event)| match event {
            Event::WorkerStarted {
                run_id, role: None, ..
            } => Some(run_id.as_str()),
            _ => None,
        })
        .skip_while(|run| *run != run_id)
        .skip(1);
    earlier.find(|run| work_unit_of(events, run) == unit)
}

/// run の WU の id（`running` への遷移の `run_id`）。WU に属さない run は `None`。
fn work_unit_of<'a>(events: &'a [(u64, Event)], run: &str) -> Option<&'a str> {
    events.iter().rev().find_map(|(_, event)| match event {
        Event::WorkUnitTransitioned {
            work_unit_id,
            to: WorkUnitStatus::Running,
            run_id: Some(started),
            ..
        } if started == run => Some(work_unit_id.as_str()),
        _ => None,
    })
}

/// ADR-0079 付記 R7-5 D3: run の WU の `checks` の不合格を、プロンプトの行（先頭が `cwd: <所>`、続いて不合格の検査ごとの判定文）に
/// する。checks で落ちていない run は空。
fn check_failure_lines(events: &[(u64, Event)], run: &str) -> Vec<String> {
    let recorded = events.iter().rev().find_map(|(_, event)| match event {
        Event::WorkUnitChecksFailed {
            run_id,
            cwd,
            failed,
            ..
        } if run_id == run => Some((cwd, failed)),
        _ => None,
    });
    let Some((cwd, failed)) = recorded else {
        return Vec::new();
    };
    let checks = failed.iter().map(|f| {
        if f.detail.contains(&f.cmd) {
            f.detail.clone()
        } else {
            format!("cmd={:?} expected={}: {}", f.cmd, f.expect_exit, f.detail)
        }
    });
    std::iter::once(format!("cwd: {cwd}"))
        .chain(checks)
        .collect()
}

/// run の承認の要求が戦略の文書の検査で書き手に返された理由（違反の全部）。正本は run の `WorkerFinished.outcome` の文で、
/// 書式は `task_core::decision` が持つ。
fn returned_reasons(events: &[(u64, Event)], run: &str) -> Option<String> {
    let outcome = events.iter().rev().find_map(|(_, event)| match event {
        Event::WorkerFinished {
            run_id, outcome, ..
        } if run_id == run => Some(outcome),
        _ => None,
    })?;
    task_core::decision::returned_reasons(outcome).map(str::to_string)
}
