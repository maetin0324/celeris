//! `celerisctl replay` — DESIGN.md §4.3 / §5.9, ADR-0002「結果」節, ADR-0004 D6。
//! ADR-0072 D5/D15（Phase E2b）: `--check`/`--apply` で `work_units`/`runs` の再構築も行う。
//! ADR-0072 D17（Phase E4b 項目5）: `execution_plans`（replan で複数版になった版の履歴）も同様。
//! ADR-0072 付記（2026-12-12）: `--apply` が events から作れない行を持つ task（`decisions` は表）を書き直さなかったときは、
//! その単位と行を `APPLY_HELD` の行に出す。
//!
//! 出力整形と exit code だけをここで持つ。再構築ロジックは `task_ops::replay`（ADR-0013 D7）
//! に移した。

use std::process::ExitCode;

use clap::Args;

use task_ops::replay::{
    ReplayApplyHeld, check_and_apply_decisions, check_and_apply_execution, replay,
};

use task_core::SqliteStore;

use crate::error::CliError;
use crate::outln;

#[derive(Args, Debug, Default)]
pub struct ReplayArgs {
    /// events から `work_units`/`runs` を再構築し、現在の索引と突き合わせて差分を表示する
    /// （`task_id`/`status`/`attempts` の突き合わせは既定で常に行う）。
    #[arg(long)]
    pub check: bool,
    /// `--check` の差分があれば、`work_units`/`runs` の索引を再構築した結果で上書きする
    /// （ADR-0072 D15: events が勝つ。`events` そのものは変えない。`--check` を暗黙に含む）。
    /// events から作れない行（再構築に無く DB にある行）を持つ task は書き直さず、`APPLY_HELD` の行と差を出す。
    #[arg(long)]
    pub apply: bool,
}

pub fn run(store: &SqliteStore, args: ReplayArgs) -> Result<ExitCode, CliError> {
    let report = replay(store)?;

    for m in &report.mismatches {
        outln!(
            "MISMATCH task={} field={} replayed={} stored={}",
            m.task_id,
            m.field,
            m.replayed,
            m.stored
        );
    }

    let mut total_mismatches = report.mismatches.len();
    if args.check || args.apply {
        let (wu_mismatches, run_mismatches, plan_mismatches, applied) =
            check_and_apply_execution(store, args.apply)?;
        for m in &wu_mismatches {
            outln!(
                "WORK_UNIT_MISMATCH task={} key={} field={} replayed={} stored={}",
                m.task_id,
                m.key,
                m.field,
                m.replayed,
                m.stored
            );
        }
        for m in &run_mismatches {
            outln!(
                "RUN_MISMATCH task={} run_id={} field={} replayed={} stored={}",
                m.task_id,
                m.run_id,
                m.field,
                m.replayed,
                m.stored
            );
        }
        // ADR-0072 D5/D17（Phase E4b 項目5）: `execution_plans`（版の履歴）の食い違い。
        for m in &plan_mismatches {
            outln!(
                "EXECUTION_PLAN_MISMATCH task={} version={} field={} replayed={} stored={}",
                m.task_id,
                m.version,
                m.field,
                m.replayed,
                m.stored
            );
        }
        total_mismatches += wu_mismatches.len() + run_mismatches.len() + plan_mismatches.len();
        for held in &applied.held {
            outln!("{}", held_line(held));
        }
        // ADR-0079 D15（Phase R1a）: 決定の要求の表（`decisions`）も events から作り直せる。
        let (decision_mismatches, decisions_applied) =
            check_and_apply_decisions(store, args.apply)?;
        for m in &decision_mismatches {
            outln!(
                "DECISION_MISMATCH id={} field={} replayed={} stored={}",
                m.id,
                m.field,
                m.replayed,
                m.stored
            );
        }
        total_mismatches += decision_mismatches.len();
        for held in &decisions_applied.held {
            outln!("{}", held_line(held));
        }
        if decisions_applied.rewritten > 0 {
            outln!("replay: rebuilt the decisions table from events");
        }
        if args.apply {
            outln!(
                "replay: applied execution index fixes for {} task(s)",
                applied.rewritten
            );
        }
    }

    outln!(
        "replay: {} mismatches across {} tasks",
        total_mismatches,
        report.tasks
    );

    if total_mismatches == 0 {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::FAILURE)
    }
}

/// ADR-0072 付記（2026-12-12）: `--apply` が書き直さなかった単位（task か `decisions` の表）と理由の 1 行。
fn held_line(held: &ReplayApplyHeld) -> String {
    let scope = match held.task_id {
        Some(task_id) => format!("task={task_id}"),
        None => "table=decisions".to_string(),
    };
    format!(
        "APPLY_HELD {scope} reason=rows_not_in_events rows={}",
        held.rows_not_in_events.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use task_core::{Event, SqliteStore, Status};

    #[test]
    fn run_reports_success_when_no_tasks() {
        let store = SqliteStore::open_in_memory().expect("open");
        let result = run(&store, ReplayArgs::default()).expect("run replay");
        assert_eq!(result, ExitCode::SUCCESS);
    }

    fn draft_task() -> task_core::Task {
        let now = time::OffsetDateTime::now_utc();
        task_core::Task {
            harness_id: None,
            requirements: Default::default(),
            tree: None,
            paused_at: None,
            routing: None,
            mode: Default::default(),
            skills: Vec::new(),
            repos: Vec::new(),
            id: task_core::TaskId::new(),
            parent_id: None,
            kind: task_core::TaskKind::Execute,
            title: "t".to_string(),
            objective: "o".to_string(),
            acceptance: vec![],
            inputs: vec![],
            depends_on: vec![],
            status: Status::Draft,
            priority: 0,
            worker_hint: task_core::WorkerHint {
                tier: task_core::Tier::Standard,
            },
            workspace: task_core::WorkspaceSpec::Local {
                path: "/tmp/ws".into(),
                mode: None,
            },
            budget: task_core::Budget {
                max_turns: 1,
                max_wall_secs: 1,
                max_retries: 1,
                max_tokens: None,
            },
            attempts: 0,
            lease: None,
            created_at: now,
            updated_at: now,
            role: None,
            genre: None,
            aggregate: false,
            project_id: None,
            milestone_id: None,
            assignee: None,
            conversation: None,
            labels: Vec::new(),
            category: Default::default(),
        }
    }

    /// `Created` の event を積んだ Draft の task（`replay` の状態の突き合わせは一致する）。
    fn created_task(store: &SqliteStore) -> task_core::Task {
        let task = draft_task();
        store.insert(&task).expect("insert");
        store
            .append_event(
                task.id,
                &Event::Created {
                    created_by: None,
                    task: Box::new(task.clone()),
                    origin: None,
                },
            )
            .expect("append created");
        task
    }

    #[test]
    fn run_reports_failure_exit_code_on_drift() {
        let store = SqliteStore::open_in_memory().expect("open");
        let task = created_task(&store);
        store
            .append_event(
                task.id,
                &Event::Transitioned {
                    from: Status::Draft,
                    to: Status::Ready,
                    reason: "accept".to_string(),
                },
            )
            .expect("append transitioned");

        let result = run(&store, ReplayArgs::default()).expect("run replay");
        assert_eq!(result, ExitCode::FAILURE);
    }

    /// ADR-0072 付記（2026-12-12）: 書き直さなかった単位と理由（events から作れない行）を 1 行で出す。
    #[test]
    fn held_line_names_the_task_or_the_decisions_table_and_the_rows() {
        let task_id = task_core::TaskId::new();
        let task = ReplayApplyHeld {
            task_id: Some(task_id),
            rows_not_in_events: vec!["work_units:repair-1".into(), "runs:r9".into()],
        };
        assert_eq!(
            held_line(&task),
            format!(
                "APPLY_HELD task={task_id} reason=rows_not_in_events rows=work_units:repair-1,runs:r9"
            )
        );
        let decisions = ReplayApplyHeld {
            task_id: None,
            rows_not_in_events: vec!["decisions:d1".into()],
        };
        assert_eq!(
            held_line(&decisions),
            "APPLY_HELD table=decisions reason=rows_not_in_events rows=decisions:d1"
        );
    }

    /// `--apply` は events から作れない行（`WorkerStarted` の無い run の行）を持つ task を書き直さず、差が残るので exit 1。
    #[test]
    fn run_apply_keeps_a_task_with_a_row_not_in_events_and_fails() {
        let store = SqliteStore::open_in_memory().expect("open");
        let task = created_task(&store);
        store
            .run_index_start(task_core::RunRow {
                run_id: "r-orphan".into(),
                task_id: task.id.to_string(),
                work_unit_id: None,
                role: task_core::RunIndexRole::Worker,
                seq: 1,
                status: task_core::RunIndexStatus::Running,
                adapter: None,
                model: None,
                account: None,
                session_id: None,
                checkpoint: None,
                usage: None,
                metrics: None,
                started_at: "2026-12-12T00:00:00Z".into(),
                finished_at: None,
            })
            .expect("run row without WorkerStarted");
        let args = ReplayArgs {
            check: false,
            apply: true,
        };
        assert_eq!(run(&store, args).expect("run replay"), ExitCode::FAILURE);
        assert!(store.run_index_get("r-orphan").expect("get").is_some());
    }
}
