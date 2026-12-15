//! `celerisctl replay` の再構築ロジック — DESIGN.md §4.3 / §5.9, ADR-0002「結果」節, ADR-0004 D6
//! （ADR-0013 D7）。`events` から `tasks` を再構築し、実際の `tasks` テーブルと突き合わせる。
//! `celerisctl` は出力整形と exit code だけを持つ。
//!
//! ADR-0072 D5/D15（Phase E2b）: `work_units`/`runs`（`execution_plans`/`work_units`/`runs` のうち
//! この 2 表。`execution_plans` は E2 の範囲では replan が無く事実上 1 タスク 1 行なので対象外）も、
//! `events`（`ExecutionPlanned`/`WorkUnitTransitioned`/`WorkerStarted`/`WorkerFinished`/
//! `CheckpointSaved`）だけから再構築できる（D5「events が正本、3 つの表は派生の索引」）。

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::Serialize;
use task_core::{
    Event, EventRow, ExecutionLimits, ExecutionPlanRow, ExecutionPlanSpec, PlanStatus,
    RunIndexRole, RunIndexStatus, RunRole, RunRow, SqliteStore, Status, Task, TaskId,
    WorkUnitBlockedReason, WorkUnitRow, WorkUnitStatus,
};

use crate::error::OpsError;
use crate::execution::is_blocked_daemon_repair;

/// `replay` が検出した 1 件の食い違い。
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ReplayMismatch {
    pub task_id: TaskId,
    /// `"status"` または `"attempts"`。
    pub field: String,
    /// `events` から再構築した値。
    pub replayed: String,
    /// `tasks` テーブルに保存されている値。
    pub stored: String,
}

/// `replay` の結果。
#[derive(Debug, Clone, PartialEq, Default, Serialize, JsonSchema)]
pub struct ReplayReport {
    pub tasks: usize,
    pub mismatches: Vec<ReplayMismatch>,
}

/// `Event` 列を畳み込んで `(status, attempts)` を再構築する（ADR-0004 D6）。
/// `Created` が初期値を与え、以降の `Transitioned` が上書きしていく。
fn replay_status_and_attempts(events: &[(u64, Event)]) -> Option<(Status, u32)> {
    let mut state: Option<(Status, u32)> = None;
    for (_, event) in events {
        match event {
            Event::Created { task, .. } => {
                state = Some((task.status, task.attempts));
            }
            Event::Transitioned { from, to, reason } => {
                let (_, attempts) = state.unwrap_or((*to, 0));
                // ADR-0044 D2（Phase 53）: `reopen` は attempts を **0 に戻す**唯一のトリガ
                // （`Trigger::Reopen`）。ここに書かないと、再開したタスクは毎回
                // `attempts: replayed=N stored=0` の不一致として報告され続ける。
                if reason == "reopen" {
                    state = Some((*to, 0));
                    continue;
                }
                // ADR-0054 Phase 113 D3: failed からの `rereview` は、その failed を作った review の 1 を戻す（状態機械と同じ。
                // ADR 2026-12-15-reviewer-not-judged-no-worker-rerun D2）。
                if reason == "rereview" && *from == Status::Failed {
                    state = Some((*to, attempts.saturating_sub(1)));
                    continue;
                }
                let bump = matches!(reason.as_str(), "worker_error" | "lease_expired" | "review_fail")
                    // ADR-0021 D1: `child_failed` は「やり直し」のときだけ attempts を使う
                    // （人の判断待ち = blocked に落ちるときは据え置き）。
                    || (reason == "child_failed" && *to == Status::Ready);
                state = Some((*to, if bump { attempts + 1 } else { attempts }));
            }
            _ => {}
        }
    }
    state
}

fn diff_task(task: &Task, events: &[(u64, Event)]) -> Vec<ReplayMismatch> {
    let mut mismatches = Vec::new();
    match replay_status_and_attempts(events) {
        Some((status, attempts)) => {
            if status != task.status {
                mismatches.push(ReplayMismatch {
                    task_id: task.id,
                    field: "status".to_string(),
                    replayed: format!("{status:?}"),
                    stored: format!("{:?}", task.status),
                });
            }
            if attempts != task.attempts {
                mismatches.push(ReplayMismatch {
                    task_id: task.id,
                    field: "attempts".to_string(),
                    replayed: attempts.to_string(),
                    stored: task.attempts.to_string(),
                });
            }
        }
        None => mismatches.push(ReplayMismatch {
            task_id: task.id,
            field: "status".to_string(),
            replayed: "<no Created event>".to_string(),
            stored: format!("{:?}", task.status),
        }),
    }
    mismatches
}

/// `store` の全タスクについて `events` から再構築した状態と `tasks` テーブルを突き合わせる。
pub fn replay(store: &SqliteStore) -> Result<ReplayReport, OpsError> {
    // tasks と events は同じスナップショットで読む（daemon 稼働中でも偽の不一致を出さない）。
    let tasks = store.tasks_with_events()?;
    let mut all_mismatches = Vec::new();
    for (task, events) in &tasks {
        all_mismatches.extend(diff_task(task, events));
    }
    Ok(ReplayReport {
        tasks: tasks.len(),
        mismatches: all_mismatches,
    })
}

// ---------------------------------------------------------------------------
// ADR-0072 D5/D15（Phase E2b）: `work_units`/`runs` の再構築（events が正本、索引は派生。§(g) 後半）
// ---------------------------------------------------------------------------

/// presence の差で、片方に行が無いことを表す値（`diff_execution`・`diff_execution_plans`・`diff_decisions`）。
const MISSING: &str = "<missing>";

/// ADR-0072 付記（2026-12-12）: 差が events から作れない行（再構築に無く DB にある行）か。
fn not_in_events(field: &str, replayed: &str) -> bool {
    field == "presence" && replayed == MISSING
}

/// `replay` が検出した 1 件の `work_units` の食い違い。
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct WorkUnitMismatch {
    pub task_id: TaskId,
    pub key: String,
    /// 比較した欄の名前（`presence`/`status`/`runs`/… 下の `wu_field_pairs` 参照）。
    pub field: String,
    /// `events` から再構築した値。
    pub replayed: String,
    /// `work_units` テーブルに保存されている値。
    pub stored: String,
}

/// `replay` が検出した 1 件の `runs` の食い違い。
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct RunMismatch {
    pub task_id: TaskId,
    pub run_id: String,
    pub field: String,
    pub replayed: String,
    pub stored: String,
}

/// ADR-0072 D5/D17（Phase E4b 項目5）: `replay` が検出した 1 件の `execution_plans`（版の履歴）の
/// 食い違い。`version` で突き合わせる（`id` はフィールドの 1 つとして比較する。下記 `plan_field_pairs`
/// 参照。`Event::ExecutionPlanned.plan_id` が DB の `id` そのものなので、`work_units.id` と違って
/// events から確実に復元できる）。
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ExecutionPlanMismatch {
    pub task_id: TaskId,
    pub version: u32,
    /// 比較した欄の名前（`presence`/`id`/`origin`/`status`/`spec_json`。下の `plan_field_pairs` 参照）。
    pub field: String,
    /// `events` から再構築した値。
    pub replayed: String,
    /// `execution_plans` テーブルに保存されている値。
    pub stored: String,
}

/// トポロジカル順（`work_units.seq`）だけを復元するために `validate` を「上限なし」で呼ぶ。計画は
/// 既に採用済み（＝一度 D14 の検証を通っている）ものを対象にするので、通常は必ず `Ok`。events が
/// 壊れている等で万一失敗しても、パニックせず元の並び順にフォールバックする。
fn topological_order(spec: &ExecutionPlanSpec) -> Vec<usize> {
    // ADR-0079（Phase R1a）: /3 の形の検査も上限なし（`[execution.tree]` の有無・深さ・`adopt` の出どころに
    // よらず、採用済みの計画の並びを復元する。`topological_order` は `units` の index）。
    let permissive = ExecutionLimits::permissive();
    let ctx = task_core::PlanContext {
        origin: task_core::PlanOrigin::Human,
        depth: 1,
    };
    match task_core::validate_with(spec, permissive, &[], ctx) {
        Ok(v) => v.topological_order,
        Err(_) => (0..task_core::internal_view(spec).work_units.len()).collect(),
    }
}

/// ADR-0072 D5/D15（Phase E2b）: `events` だけから `work_units`/`runs` の派生索引を作り直す（純粋関数、
/// I/O なし）。`ExecutionPlanned` が無いタスクは `work_units` を空にし、`runs` は Reviewer を含む
/// 全 run について作る（暗黙の WorkUnit。ADR-0072 D5「E2 以降、全タスクの run について書く」）。
///
/// 実装上の判断（`agent-docs/adr/0072-task-execution-decomposition.md`「Phase E2b 実装時の逸脱・明確化」参照）:
/// - `work_units.id` は本来 `execution_plan_adopt` が発行する ULID だが、`Event::ExecutionPlanned` の
///   `plan.work_units` は `key` しか運ばない。最初にその WU が遷移した `WorkUnitTransitioned.work_unit_id`
///   から復元し、一度も遷移していない WU（実際にはほぼ起きない）だけ `rebuilt-<task_id>-<key>` を仮の
///   id にする。
/// - `work_units` の各カウンタ（`runs`/`continuations`/`retries`）は event 自体に差分が無いので、
///   `WorkUnitTransitioned.reason` の静的な文字列（`dispatch`/`continue`/`retry`/`completed`/…。
///   `task-dispatch::execution_scheduler` の decision と 1:1 対応する）から復元する。
/// - `created_at`/`updated_at`/`started_at`/`finished_at` は対応する `EventRow::ts` から作る。
///   scheduler が書く値は別の `OffsetDateTime::now_utc()` 呼び出し（event の追記とは別トランザクション。
///   `run_index_start`/`work_unit_transition` のコメント参照）なので厳密には一致しない。`diff_execution`
///   はこの 4 欄を比較対象にしない（下記）。
/// - `runs.session_id` は、現行の scheduler も常に `None` のまま書いている（未配線。ADR-0072 D9(a) の
///   wrap-up run は未着手）ので、ここも常に `None` にする。
/// - daemon が計画の版の外で足した repair WU の行（review・配送・段の統合の repair）は `RepairScheduled.unit` から作る
///   （ADR-0074 付記 2026-12-12）。その欄を持たない旧い event の repair の行は作らない（spec を復元できない。同付記 4.）。
/// - 計画を持たない task の repair が作る版 v1・出どころ `repair` の行は writer と同じ spec の順の `seq` にし、暗黙の unit main は遷移の
///   event が無くても `done` で作る（writer が `done` の行として書く。ADR-0074 付記〈2026-12-12、暗黙の main〉、
///   `task_core::execution_plan::is_implicit_main_plan`）。main の id は遷移が無いので `rebuilt-<task_id>-main` の仮の id のまま（id は比べない）。
/// - `WorkUnitRow.last_checkpoint_run_id` は列を持たない導出値（ADR 2026-12-09-wu-continuation-checkpoint
///   D1/D5。store が `runs` の行と `runs`・`last_run_id` から読み出しのたびに導く）なので、ここでは書かない
///   （`WorkUnitRow::new` の `None` のまま。`runs_replace` が戻す `runs` の行から store が同じ値を導く）。
/// - `runs` の行の `work_unit_id`・`seq` は [`RunSeqs`] が決める。`dispatch` の遷移が run を WU に結び、遷移が `WorkerStarted` の
///   前（v2 の lease）でも後（v1）でも同じ行にする（ADR-0072 付記〈2026-12-12、並列 WU の run〉）。
pub fn rebuild_work_units_and_runs(
    task_id: TaskId,
    events: &[EventRow],
) -> (Vec<WorkUnitRow>, Vec<RunRow>) {
    let mut wu_rows: BTreeMap<String, WorkUnitRow> = BTreeMap::new();

    // ADR-0079 R4a（/3 の replan の gap）: 計画の版を**すべて**畳み込む。行はその key が初めて現れた版の
    // 形で作り（`phase` / `seq` は replan で持ち越した未完了の行だけ新しい版の値に書き換わる。R6-4）、
    // 2 版目以降の `ExecutionPlanned` で replan と同じ規則（[`apply_replan_step`]）を当てる。最後の版だけ
    // から作ると、replan で計画から消えた unit・統合 WU（superseded の行）が無く、同じ key で書き直した
    // unit の `runs` / `seq` / `phase` も食い違っていた（ADR-0079 R3a 付記 14.・R3b 付記 12.）。
    let plans: Vec<(String, String, ExecutionPlanSpec)> = events
        .iter()
        .filter_map(|er| match &er.event {
            Event::ExecutionPlanned { plan_id, plan, .. } => {
                Some((er.ts.clone(), plan_id.clone(), (**plan).clone()))
            }
            _ => None,
        })
        .collect();
    // ADR-0079 R5b-fix1: 人の replan が spec を上書きした done の行（`(新しい版の plan_id, 行の id)`）。
    let overridden: BTreeSet<(String, String)> = events
        .iter()
        .filter_map(|er| match &er.event {
            Event::WorkUnitSpecOverridden {
                work_unit_id,
                plan_id,
                ..
            } => Some((plan_id.clone(), work_unit_id.clone())),
            _ => None,
        })
        .collect();
    let daemon_repairs = DaemonRepairs::of(events);
    // 行の id → その行を作った版（`plans` の index）。
    let mut introduced: BTreeMap<String, usize> = BTreeMap::new();
    if !plans.is_empty() {
        let mut key_to_id: BTreeMap<String, String> = BTreeMap::new();
        for er in events {
            if let Event::WorkUnitTransitioned {
                work_unit_id, key, ..
            } = &er.event
            {
                key_to_id
                    .entry(key.clone())
                    .or_insert_with(|| work_unit_id.clone());
            }
        }
        // ADR-0074 D1.4（Phase F2b）: v2 は採用時と同じ規則（`materialize_work_units`）で統合 WU を
        // 足し、工程の障壁つきで初期状態を決める（v1 は従来と同じ結果）。
        for (k, (plan_ts, plan_id, spec)) in plans.iter().enumerate() {
            let order = topological_order(spec);
            let rows = task_core::materialize_work_units(
                &task_id.to_string(),
                plan_id,
                spec,
                &order,
                plan_ts,
                &mut |w| {
                    key_to_id
                        .get(&w.key)
                        .cloned()
                        .unwrap_or_else(|| format!("rebuilt-{task_id}-{}", w.key))
                },
            );
            for row in rows {
                // `work_units.key` は task の生涯で一意（replan は superseded の key の再利用を拒む）ので、
                // 既にある key の行は最初の版の形のまま（後の版の書き換えは `apply_replan_step`）。
                if wu_rows.values().any(|w| w.key == row.key) {
                    continue;
                }
                introduced.insert(row.id.clone(), k);
                wu_rows.insert(row.id.clone(), row);
            }
        }
    }
    let mut plan_step = 0usize;
    // Replan transition events precede ExecutionPlanned, so remember which
    // blocked repair rows they retired before their status/reason is cleared.
    let mut transitioned_blocked_repairs = BTreeSet::new();
    // ADR-0074 D1.4: 統合の repair（`RepairScheduled{origin: integration}`）の直前に統合 WU が
    // pending に戻った（`merge_conflict` / `integration_check_failed`）なら、その統合 WU は repair に依存する。
    let mut pending_integration: Option<String> = None;

    let mut run_order: Vec<String> = Vec::new();
    let mut runs: BTreeMap<String, RunRow> = BTreeMap::new();
    let mut run_seqs = RunSeqs::default();

    for er in events {
        daemon_repairs.apply(er, task_id, plan_step, &mut wu_rows, &mut introduced);
        match &er.event {
            Event::WorkUnitTransitioned {
                work_unit_id,
                to,
                reason,
                run_id,
                ..
            } => {
                // ADR-0079 付記「R7-9」D4: dispatcher が統合済みの段階を開き直した（`stage_reopened`）。その時点で生きている
                // 行（既に畳み込んだ版の行）に live と同じ規則を当て、統合 WU の依存に足りない key を足す。
                let reopen_missing: Option<Vec<String>> =
                    if reason == task_core::STAGE_REOPENED_REASON {
                        let live: Vec<WorkUnitRow> = wu_rows
                            .values()
                            .filter(|w| introduced.get(&w.id).is_some_and(|k| *k < plan_step))
                            .cloned()
                            .collect();
                        task_core::stale_stage_integrations(&live)
                            .into_iter()
                            .find(|(id, _)| id == work_unit_id)
                            .map(|(_, missing)| missing)
                    } else {
                        None
                    };
                let Some(wu) = wu_rows.get_mut(work_unit_id) else {
                    continue;
                };
                if *to == WorkUnitStatus::Superseded
                    && reason.starts_with("replan v")
                    && plan_step > 0
                    && let Some((_, _, prev)) = plans.get(plan_step - 1)
                {
                    let prev_view = task_core::internal_view(prev);
                    let prev_keys: BTreeSet<&str> = prev_view
                        .work_units
                        .iter()
                        .map(|w| w.key.as_str())
                        .collect();
                    let daemon_added = task_core::is_daemon_added_work_unit(prev, wu)
                        || (task_core::is_phased_schema(&prev.schema)
                            && wu.phase.is_some()
                            && !prev_keys.contains(wu.key.as_str()));
                    if is_blocked_daemon_repair(wu, daemon_added) {
                        transitioned_blocked_repairs.insert(wu.key.clone());
                    }
                }
                if let Some(missing) = reopen_missing {
                    let reopened = task_core::reopened_integration(wu, &missing);
                    wu.depends_on = reopened.depends_on;
                    wu.spec.depends_on = reopened.spec.depends_on;
                }
                if matches!(
                    reason.as_str(),
                    "merge_conflict" | "integration_check_failed"
                ) {
                    pending_integration = Some(work_unit_id.clone());
                }
                let blocked_reason = if *to == WorkUnitStatus::Blocked {
                    match reason.as_str() {
                        // F5-fix7: WU の worktree を用意できずに止めた WU も、人の回答で再開する質問。
                        "question" | "integration_failed" | "prepare_failed" => {
                            Some(WorkUnitBlockedReason::Question)
                        }
                        "plan_issue" => Some(WorkUnitBlockedReason::PlanIssue),
                        "dependency_failed" => Some(WorkUnitBlockedReason::DependencyFailed),
                        "limit" => Some(WorkUnitBlockedReason::Limit),
                        "continuation_cap" => Some(WorkUnitBlockedReason::ContinuationCap),
                        // ADR-0079 Phase R2a: 木の上限・子 task にできない leaf の決定の要求を待つ。
                        "decision" | "auto_leaf_budget" => Some(WorkUnitBlockedReason::Decision),
                        // ADR-0079 Phase R2b: 子の基盤の失敗が自動の作り直しでも続いた（障害通知済み）。
                        "child_infra_failed" => Some(WorkUnitBlockedReason::Infra),
                        // ADR-0090 D2: unit の run がクラスタ job を待つ（v1 の上限切れは人への質問）。
                        "cluster_jobs" => Some(WorkUnitBlockedReason::ClusterJobs),
                        "waiting_for_auth" => Some(WorkUnitBlockedReason::WaitingForAuth),
                        "cluster_jobs_timed_out" => Some(WorkUnitBlockedReason::Question),
                        _ => wu.blocked_reason,
                    }
                } else {
                    None
                };
                wu.status = *to;
                wu.blocked_reason = blocked_reason;
                // ADR-0079 Phase R2b: replan が失敗した子の kind task の unit を新しい版に残したら、子の
                // 結び付きを外す（次の照合が同じ unit から新しい子を作る。`task_ops::execution::replan` と同じ）。
                if wu.kind == task_core::WorkUnitKind::Task
                    && reason.starts_with("replan v")
                    && matches!(to, WorkUnitStatus::Ready | WorkUnitStatus::Pending)
                {
                    wu.child_task_id = None;
                    wu.head_commit = None;
                    wu.base_commit = None;
                }
                match reason.as_str() {
                    "dispatch" => {
                        wu.runs += 1;
                        // ADR 2026-10-20-replan-dep-change-wu-rebase D3（store の dispatch と同じ）。
                        wu.rebase_pending = false;
                        wu.updated_at = er.ts.clone();
                        if let Some(rid) = run_id {
                            wu.last_run_id = Some(rid.clone());
                            run_seqs.dispatch(&mut runs, rid, work_unit_id, wu.runs);
                        }
                    }
                    "continue" | "auto_leaf_budget" => wu.continuations += 1,
                    "retry" => wu.retries += 1,
                    "completed" => {
                        if let Some(rid) = run_id {
                            wu.last_run_id = Some(rid.clone());
                        }
                    }
                    // "question" / "limit" / "failed" / "harness_error" / "dependency_failed" /
                    // "dependency_ready" / "restart_reconcile" / "answer": カウンタは動かさない
                    // （ADR-0072 D6 の表どおり。`crate::execution_scheduler` の decision と対応）。
                    _ => {}
                }
            }
            Event::WorkerStarted {
                run_id,
                adapter,
                model,
                account,
                role,
                ..
            } => {
                let (work_unit_id, seq, role) = run_seqs.start(run_id, *role);
                let row = RunRow {
                    run_id: run_id.clone(),
                    task_id: task_id.to_string(),
                    work_unit_id,
                    role,
                    seq,
                    status: RunIndexStatus::Running,
                    adapter: Some(adapter.clone()),
                    model: Some(model.clone()),
                    account: account.clone(),
                    session_id: None,
                    checkpoint: None,
                    usage: None,
                    metrics: None,
                    started_at: er.ts.clone(),
                    finished_at: None,
                };
                run_order.push(run_id.clone());
                runs.insert(run_id.clone(), row);
            }
            Event::CheckpointSaved {
                run_id, checkpoint, ..
            } => {
                if let Some(r) = runs.get_mut(run_id) {
                    r.checkpoint = Some((**checkpoint).clone());
                }
            }
            // ADR-0074 D1.2（Phase F2b）: WU の commit（WU のブランチ・基点・HEAD の正本）。
            Event::WorkUnitCommitted {
                work_unit_id,
                branch,
                base,
                commit,
                ..
            } => {
                if let Some(wu) = wu_rows.get_mut(work_unit_id) {
                    if branch.starts_with("celeris-wu/") {
                        wu.branch = Some(branch.clone());
                        wu.base_commit = base.clone();
                    } else if wu.kind == task_core::WorkUnitKind::Task {
                        // ADR-0079 D6（Phase R1c）: kind task の unit の子の done（子のブランチの HEAD と
                        // 子の基点。`branch` は行に書かない = WU の worktree を持たない印のまま）。
                        wu.base_commit = base.clone();
                    }
                    wu.head_commit = Some(commit.clone());
                }
            }
            // ADR-0074 D1.4: 統合後の Task ブランチの HEAD。
            Event::PhaseIntegrated {
                work_unit_id, head, ..
            } => {
                if let Some(wu) = wu_rows.get_mut(work_unit_id)
                    && !head.is_empty()
                {
                    wu.integrated_commit = Some(head.clone());
                }
            }
            // ADR-0079 Phase R2b / R4a（replan の版）: 2 版目以降の `ExecutionPlanned` で `task_ops::execution::replan`
            // と同じ書き換えを行に当てる（done の行には触れない。状態の遷移は同じトランザクションで先に積まれた
            // `WorkUnitTransitioned` が運ぶ）。1 版だけの task では何もしない（materialize と同じ値）。
            Event::ExecutionPlanned { plan_id, plan, .. } => {
                let k = plan_step;
                plan_step += 1;
                if k > 0
                    && let Some((_, _, prev)) = plans.get(k - 1)
                {
                    apply_replan_step(
                        &mut wu_rows,
                        &introduced,
                        &overridden,
                        &transitioned_blocked_repairs,
                        k,
                        prev,
                        plan_id,
                        plan,
                    );
                    transitioned_blocked_repairs.clear();
                }
            }
            // ADR-0079 D4 (4) / D15（Phase R1a）: kind task の unit の子 task（store が同じトランザクションで
            // `work_units.child_task_id` に書く値と同じ）。
            Event::ChildTaskCreated {
                unit_key,
                child_task_id,
                ..
            }
            | Event::ChildAdopted {
                unit_key,
                child_task_id,
                ..
            } => {
                if let Some(wu) = wu_rows.values_mut().find(|w| &w.key == unit_key) {
                    wu.child_task_id = Some(child_task_id.to_string());
                }
            }
            Event::RepairScheduled {
                key,
                origin: task_core::execution::RepairOrigin::Integration,
                ..
            } => depend_on_repair(&mut wu_rows, pending_integration.take(), key),
            Event::WorkerFinished {
                run_id,
                usage,
                metrics,
                end,
                ..
            } => {
                if let Some(r) = runs.get_mut(run_id) {
                    let end: Option<task_core::RunEnd> = *end;
                    r.status = end
                        .map(RunIndexStatus::from_run_end)
                        .unwrap_or(RunIndexStatus::HarnessError);
                    r.usage = *usage;
                    r.metrics = *metrics;
                    r.finished_at = Some(er.ts.clone());
                }
            }
            _ => {}
        }
    }

    let mut wu_out: Vec<WorkUnitRow> = wu_rows.into_values().collect();
    wu_out.sort_by_key(|w| w.seq);
    let run_out: Vec<RunRow> = run_order
        .into_iter()
        .filter_map(|id| runs.remove(&id))
        .collect();
    (wu_out, run_out)
}

/// ADR-0072 D5/E1 の `runs` の行の `work_unit_id`・`seq`・role（付記〈2026-12-12、並列 WU の run〉・付記〈2026-12-12、WU に属さない run と
/// lease の run 番号〉）。writer（task-dispatch `dispatch_run`）と同じ数え方:
/// - planner run（`WorkerStarted{role: Planner}`）は role `planner`、`seq` は task の planner run の通し番号（writer は planner の行の件数 + 1）。
/// - 計画を持たない task の worker run の `seq` は、その run を含めて始まった reviewer 以外の run（planner・WU の run を含む）の数 + 1（writer は
///   `WorkerStarted` を積んだ後の `current_run_seq` に 1 を足す。2026-09-25 の導入からこの値で、本番の行もこの値）。
/// - reviewer run の `seq` は reviewer の通し番号（`crate::derive::current_run_seq` が reviewer を数えないのと対称）。
/// - `dispatch` の `WorkUnitTransitioned` が run をその WU に結ぶ。`seq` はその遷移の後の WU の `runs`（WU の中の run 番号。writer は lease・
///   遷移が WU の行に書いた `runs`）。遷移が `WorkerStarted` の前に来ても（v2 の `acquire_work_unit_lease`）後に来ても（v1 の
///   `start_work_unit_run`）同じ行になる。前に来たときは結び付きを覚え、`WorkerStarted` が行を作るときに当てる。
#[derive(Default)]
struct RunSeqs {
    /// reviewer 以外の run（planner・WU の run を含む）の数。
    worker: u32,
    planner: u32,
    reviewer: u32,
    /// 行がまだ無い run の `dispatch` の結び付き（run_id → (WU の行の id, その WU の run 番号)）。
    unit_of: BTreeMap<String, (String, u32)>,
}

impl RunSeqs {
    /// `WorkerStarted`（役割 `role`）が作る行の `(work_unit_id, seq, role)`。
    fn start(
        &mut self,
        run_id: &str,
        role: Option<RunRole>,
    ) -> (Option<String>, u32, RunIndexRole) {
        if matches!(role, Some(RunRole::Reviewer)) {
            self.reviewer += 1;
            return (None, self.reviewer, RunIndexRole::Reviewer);
        }
        self.worker += 1;
        if matches!(role, Some(RunRole::Planner)) {
            self.planner += 1;
            return (None, self.planner, RunIndexRole::Planner);
        }
        match self.unit_of.remove(run_id) {
            Some((work_unit_id, seq)) => (Some(work_unit_id), seq, RunIndexRole::Worker),
            None => (None, self.worker + 1, RunIndexRole::Worker),
        }
    }

    /// `dispatch` の遷移: run の行が既にあれば（`WorkerStarted` の後の遷移）その行に当て、無ければ覚える。
    fn dispatch(
        &mut self,
        runs: &mut BTreeMap<String, RunRow>,
        run_id: &str,
        work_unit_id: &str,
        seq: u32,
    ) {
        match runs.get_mut(run_id) {
            Some(r) => {
                r.work_unit_id = Some(work_unit_id.to_owned());
                r.seq = seq;
            }
            None => {
                self.unit_of
                    .insert(run_id.to_owned(), (work_unit_id.to_owned(), seq));
            }
        }
    }
}

/// ADR-0074 付記（2026-12-12）: daemon の repair が書き、計画の版の採用の規則（`materialize_work_units`）からは作れない行。版の外で
/// 足した repair WU の行（`RepairScheduled.unit`。行の id → 行の値）と、計画を持たない task の repair の版 v1・出どころ `repair` の行
/// （spec の順の `seq` と、`done` の暗黙の unit main。同付記〈2026-12-12、暗黙の main〉、`task_core::execution_plan::is_implicit_main_plan`）。
struct DaemonRepairs<'a>(BTreeMap<&'a str, &'a task_core::execution_plan::RepairUnit>);

impl<'a> DaemonRepairs<'a> {
    fn of(events: &'a [EventRow]) -> Self {
        let units = events.iter().filter_map(|er| match &er.event {
            Event::RepairScheduled {
                work_unit_id,
                unit: Some(unit),
                ..
            } => Some((work_unit_id.as_str(), &**unit)),
            _ => None,
        });
        DaemonRepairs(units.collect())
    }

    /// event `er` で daemon の repair が書いた行を当てる。`ExecutionPlanned` が計画を持たない task の repair の版
    /// （[`task_core::execution_plan::is_implicit_main_plan`]。版の採用と同時に畳み込んだ行）なら、その版の行を writer と同じ spec の順の
    /// `seq` にし、暗黙の unit main を `done` にする（writer は遷移の event 無しで `done` の行を書く。カウンタ・`last_run_id` は採用の規則の
    /// まま 0・無しで writer と同じ）。他の event では [`Self::add`] で版の外の repair の行を作る。
    fn apply(
        &self,
        er: &EventRow,
        task_id: TaskId,
        plan_step: usize,
        rows: &mut BTreeMap<String, WorkUnitRow>,
        introduced: &mut BTreeMap<String, usize>,
    ) {
        let Event::ExecutionPlanned {
            plan_id,
            version,
            origin,
            plan,
            ..
        } = &er.event
        else {
            return self.add(er, task_id, plan_step, rows, introduced);
        };
        if !task_core::execution_plan::is_implicit_main_plan(*origin, *version) {
            return;
        }
        let units = &task_core::internal_view(plan).work_units;
        for w in rows.values_mut().filter(|w| w.plan_id == *plan_id) {
            if let Some(seq) = units.iter().position(|u| u.key == w.key) {
                w.seq = seq as u32;
            }
            if w.key == task_core::execution_plan::IMPLICIT_MAIN_KEY {
                w.status = WorkUnitStatus::Done;
            }
        }
    }

    /// repair の行は、その id が初めて出る event `er`（writer が積む `pending → ready` の遷移。無ければ `RepairScheduled`）の時点で
    /// `pending` の行として作り、以降の遷移を既存の規則で当てる。行はその時点で最後に畳み込んだ版（`plan_step` 本目）で現れた行として
    /// 扱う（replan・段の開き直しの判定が live と同じ行の集合を見る）。同じ key の行が既にある（計画を持たない task では repair の行は
    /// 版 v1 にある）なら作らない。
    fn add(
        &self,
        er: &EventRow,
        task_id: TaskId,
        plan_step: usize,
        rows: &mut BTreeMap<String, WorkUnitRow>,
        introduced: &mut BTreeMap<String, usize>,
    ) {
        let (Event::WorkUnitTransitioned { work_unit_id, .. }
        | Event::RepairScheduled { work_unit_id, .. }) = &er.event
        else {
            return;
        };
        let Some(unit) = self.0.get(work_unit_id.as_str()) else {
            return;
        };
        if rows.contains_key(work_unit_id) || rows.values().any(|w| w.key == unit.spec.key) {
            return;
        }
        introduced.insert(work_unit_id.clone(), plan_step.saturating_sub(1));
        let row = WorkUnitRow::new(
            work_unit_id.clone(),
            task_id.to_string(),
            unit.plan_id.clone(),
            unit.seq,
            unit.spec.clone(),
            WorkUnitStatus::Pending,
            er.ts.clone(),
        );
        rows.insert(work_unit_id.clone(), row);
    }
}

/// ADR-0074 D1.4: 統合の repair（`RepairScheduled{origin: integration}`）の直前に `pending` に戻った（`merge_conflict` /
/// `integration_check_failed`）統合 WU `integ_id` は、その repair `key` に依存する（`depends_on`・`spec.depends_on` に足す。既にあれば
/// 足さない）。
fn depend_on_repair(rows: &mut BTreeMap<String, WorkUnitRow>, integ_id: Option<String>, key: &str) {
    if let Some(integ_id) = integ_id
        && let Some(integ) = rows.get_mut(&integ_id)
        && !integ.depends_on.iter().any(|d| d == key)
    {
        integ.depends_on.push(key.to_string());
        integ.spec.depends_on.push(key.to_string());
    }
}

/// ADR-0079 R4a: replan の版（`plans[k]`、`k >= 1`）の採用を、再構築中の行に当てる（純粋関数）。
/// `task_ops::execution::replan` の書き換えをそのまま写す:
///
/// - 前の版にあり新しい版にも残る未完了の行（統合 WU・daemon が足した行を除く）: `plan_id` /
///   `depends_on` / spec / `needs_decisions`（/3）を新しい版に、`runs` / `continuations` / `retries` /
///   `last_run_id` を 0 / 無しに戻す（replan のたびに窓を作り直す。ADR-0072 D17）。kind task の unit は子が
///   走っていなければ子の結び付き・commit を外す。`phase` は新しい版の段階に、`seq` は新しい版の並びに
///   書き換える（R6-4。store の `update_work_unit_tx` は R6-4 から `seq` も書く）。`kind` も新しい版の unit の kind に
///   書き換える（ADR 2026-11-11-replan-unit-kind-change D1。store は `kind` の列も書く。それより前の replan で kind を
///   変えた行は、DB の旧い kind と食い違って出る〈D3〉）。（R6-4 より前: store は `seq` の列を書かず、R2b の replay は
///   `seq` を新しい版の並びにしていたが、行の実際の値は最初に作った版の並びのまま）。
/// - 未完了の統合 WU（/2・/3）: 新しい版の統合 WU の依存に、前の版の計画に無い依存（統合の repair）を
///   足したもの。カウンタは戻さない。
/// - この版で初めて現れた行: replan と同じ初期状態（/1: 依存がすべて done なら ready、/2・/3: 工程の障壁
///   つきの `newly_ready`）。`seq` は新しい版の並び（行を作った時点で materialize 済み）。
/// - 人の replan が spec を上書きした done の行（`Event::WorkUnitSpecOverridden`、ADR-0079 R5b-fix1）: spec だけを
///   新しい版の spec に（`replan` と同じ）。
/// - 既存の行の状態の遷移（superseded・ready / pending への戻し）は `ExecutionPlanned` の前に積まれた
///   `WorkUnitTransitioned` が既に運んでいるので、ここでは既存の行の状態を変えない。
#[allow(clippy::too_many_arguments)]
fn apply_replan_step(
    wu_rows: &mut BTreeMap<String, WorkUnitRow>,
    introduced: &BTreeMap<String, usize>,
    overridden: &BTreeSet<(String, String)>,
    transitioned_blocked_repairs: &BTreeSet<String>,
    k: usize,
    prev: &ExecutionPlanSpec,
    new_plan_id: &str,
    spec: &ExecutionPlanSpec,
) {
    let prev_keys: BTreeSet<String> = task_core::internal_view(prev)
        .work_units
        .iter()
        .map(|w| w.key.clone())
        .collect();
    let prev_phased = task_core::is_phased_schema(&prev.schema);
    let v2 = task_core::is_phased_schema(&spec.schema);
    let v3 = spec.schema == task_core::EXECUTION_PLAN_SCHEMA_V3;
    let order = topological_order(spec);
    let materialized = task_core::materialized_order(spec, &order);
    // ADR-0079 R6-4: 未完了で持ち越す行の `seq` は新しい版の並び（`replan` と同じ。store も `seq` を書く）。
    let seq_of: BTreeMap<String, u32> = materialized
        .iter()
        .enumerate()
        .map(|(i, w)| (w.key.clone(), i as u32))
        .collect();
    let spec_of: BTreeMap<String, task_core::WorkUnitSpec> = materialized
        .into_iter()
        .map(|w| (w.key.clone(), w))
        .collect();
    // `replan` の `daemon_added`（前の版から見て daemon が足した行: 統合 WU と、工程を持つが前の版の計画に無い行）。
    let daemon_added = |u: &WorkUnitRow| -> bool {
        task_core::is_daemon_added_work_unit(prev, u)
            || (prev_phased && u.phase.is_some() && !prev_keys.contains(&u.key))
    };
    let mut superseded_repair_keys = transitioned_blocked_repairs.clone();
    superseded_repair_keys.extend(
        wu_rows
            .values()
            .filter(|u| is_blocked_daemon_repair(u, daemon_added(u)))
            .map(|u| u.key.clone()),
    );
    let introduced_before = |id: &str| introduced.get(id).is_some_and(|v| *v < k);
    let done_keys: BTreeSet<String> = wu_rows
        .values()
        .filter(|u| introduced_before(&u.id))
        .filter(|u| u.status == WorkUnitStatus::Done && !daemon_added(u))
        .map(|u| u.key.clone())
        .collect();

    // ADR 2026-10-20-replan-dep-change-wu-rebase D1: 旧い版の段の対応（行を書き換える前に写す）。
    let old_phase_of: BTreeMap<String, Option<String>> = wu_rows
        .values()
        .filter(|u| introduced_before(&u.id) && u.status != WorkUnitStatus::Superseded)
        .map(|u| (u.key.clone(), u.phase.clone()))
        .collect();
    let mut new_ids: Vec<String> = Vec::new();
    for (id, row) in wu_rows.iter_mut() {
        let Some(&at) = introduced.get(id) else {
            continue;
        };
        if at > k {
            continue;
        }
        // ADR-0134 D1: daemon repair rows are absent from the new plan's spec.
        // Retire them before the spec lookup skips those rows. The transition event
        // already supplies the status; live replan preserves their original plan_id.
        if superseded_repair_keys.contains(&row.key) {
            row.status = WorkUnitStatus::Superseded;
            row.blocked_reason = None;
            continue;
        }
        let Some(new_spec) = spec_of.get(&row.key) else {
            continue;
        };
        if at == k {
            new_ids.push(id.clone());
            continue;
        }
        // ADR-0079 R5b-fix1: 人の replan が上書きした done の行は spec だけを新しい版に（状態・依存・`plan_id` は元のまま）。
        if row.status == WorkUnitStatus::Done
            && overridden.contains(&(new_plan_id.to_string(), id.clone()))
        {
            row.spec = new_spec.clone();
            continue;
        }
        if row.status == WorkUnitStatus::Done || !row.status.is_active() {
            continue;
        }
        if row.kind == task_core::WorkUnitKind::Integrate {
            let deps = crate::tree_plan::carried_integration_deps(
                &new_spec.depends_on,
                &row.depends_on,
                &prev_keys,
                &superseded_repair_keys,
            );
            row.plan_id = new_plan_id.to_string();
            row.depends_on = deps.clone();
            row.spec = new_spec.clone();
            row.spec.depends_on = deps;
            row.blocked_reason = None;
            if v2 && let Some(seq) = seq_of.get(&row.key) {
                row.seq = *seq;
            }
            continue;
        }
        if daemon_added(row) {
            continue;
        }
        let child_alive = row.kind == task_core::WorkUnitKind::Task
            && row.status == WorkUnitStatus::Running
            && row.child_task_id.is_some();
        row.plan_id = new_plan_id.to_string();
        // ADR 2026-11-11-replan-unit-kind-change D1（`execution::replan` と同じ）: 行の kind は新しい版の unit の kind。
        row.kind = new_spec.kind;
        // ADR 2026-10-20-replan-dep-change-wu-rebase D1/D2（`execution::replan` と同じ判定）。
        if row.kind != task_core::WorkUnitKind::Task
            && task_core::same_phase_dependencies_changed(
                &row.depends_on,
                row.phase.as_deref(),
                &|k| old_phase_of.get(k).cloned().flatten(),
                &new_spec.depends_on,
                new_spec.phase.as_deref(),
                &|k| spec_of.get(k).and_then(|w| w.phase.clone()),
            )
        {
            row.branch = None;
            row.base_commit = None;
            row.head_commit = None;
            row.rebase_pending = true;
        }
        row.depends_on = new_spec.depends_on.clone();
        // ADR-0079 R6-4: replan は段階を移した未完了の行の `phase` を新しい版の段階に、`seq` を新しい版の
        // 並びに書き換える（store の `update_work_unit_tx` が `seq` も書く）。
        row.phase = new_spec.phase.clone();
        if let Some(seq) = seq_of.get(&row.key) {
            row.seq = *seq;
        }
        row.spec = new_spec.clone();
        row.blocked_reason = None;
        row.runs = 0;
        row.continuations = 0;
        row.retries = 0;
        row.last_run_id = None;
        if v3 {
            row.needs_decisions = task_core::effective_needs_decisions(spec, &row.key);
        }
        if row.kind == task_core::WorkUnitKind::Task && !child_alive {
            row.child_task_id = None;
            row.head_commit = None;
            row.base_commit = None;
        }
    }
    // この版で現れた行の初期状態（`replan` の新しい行と、/2・/3 の工程の障壁つきの決め直しと同じ）。
    for id in &new_ids {
        if let Some(row) = wu_rows.get_mut(id) {
            let all_deps_done = row.depends_on.iter().all(|d| done_keys.contains(d));
            row.status = if v2 && row.kind == task_core::WorkUnitKind::Integrate {
                WorkUnitStatus::Pending
            } else if all_deps_done {
                WorkUnitStatus::Ready
            } else {
                WorkUnitStatus::Pending
            };
            row.blocked_reason = None;
        }
    }
    if v2 {
        let projected: Vec<WorkUnitRow> = wu_rows
            .values()
            .filter(|u| introduced.get(&u.id).is_some_and(|v| *v <= k))
            .map(|u| {
                let mut u = u.clone();
                if u.status == WorkUnitStatus::Ready {
                    u.status = WorkUnitStatus::Pending;
                }
                u
            })
            .collect();
        let ready: BTreeSet<String> = task_core::newly_ready(&projected).into_iter().collect();
        for id in &new_ids {
            if let Some(row) = wu_rows.get_mut(id)
                && matches!(row.status, WorkUnitStatus::Ready | WorkUnitStatus::Pending)
            {
                row.status = if ready.contains(id) {
                    WorkUnitStatus::Ready
                } else {
                    WorkUnitStatus::Pending
                };
            }
        }
    }
}

/// ADR-0072 D5/D17（Phase E4b 項目5、E2b からの持ち越し）: `execution_plans`（版の履歴）を
/// `Event::ExecutionPlanned` だけから再構築する（純粋関数）。E2b は「E2 の範囲では replan が無く
/// 事実上 1 タスク 1 行」として対象外にしていたが、E4 で replan が入り複数版になりうる。
///
/// - `id`/`version`/`origin`/`spec` はそのままイベントの値（`plan_id` は `adopt_plan`/`replan` が
///   `new_id()` で発行し、行と event の両方に同じ値を書くので、`work_units.id`（`key` しか運ばれない）
///   と違って events から確実に復元できる）。
/// - `status`/`superseded_at`: 版を時系列に畳み込み、後続の `ExecutionPlanned.supersedes` に
///   名指しされた版を `superseded`（そのイベントの `EventRow::ts` を `superseded_at` に）にする。
///   最後まで supersede されなかった版が `active`。`execution_plan_adopt`/`execution_plan_replan`
///   は常にこの 2 状態しか書かない（`PlanStatus::Completed`/`Abandoned` は現行の実装では未使用）ので、
///   これで実際の scheduler の書き方と一致する。
/// - `created_at`: 自分の `EventRow::ts`。
/// - `planner_run_id`: `Event::ExecutionPlanned` 自体はこれを運ばない（D5 の event 表を参照。
///   `plan_id`/`version`/`origin`/`supersedes`/`reason`/`plan` の 6 欄のみ）ので、events だけからは
///   確実に復元できない。常に `None` にし、[`diff_execution_plans`] の比較対象からも外す
///   （`work_units`/`runs` の `created_at`/`updated_at` と同じ「タイムスタンプ級で厳密には復元できない欄は
///   比較しない」という規則の延長。`rebuild_work_units_and_runs` のドキュメント参照）。
pub fn rebuild_execution_plans(task_id: TaskId, events: &[EventRow]) -> Vec<ExecutionPlanRow> {
    let mut rows: Vec<ExecutionPlanRow> = Vec::new();
    for er in events {
        let Event::ExecutionPlanned {
            plan_id,
            version,
            origin,
            supersedes,
            plan,
            ..
        } = &er.event
        else {
            continue;
        };
        if let Some(superseded_id) = supersedes
            && let Some(prev) = rows.iter_mut().find(|p| &p.id == superseded_id)
        {
            prev.status = PlanStatus::Superseded;
            prev.superseded_at = Some(er.ts.clone());
        }
        rows.push(ExecutionPlanRow {
            id: plan_id.clone(),
            task_id: task_id.to_string(),
            version: *version,
            origin: *origin,
            planner_run_id: None,
            status: PlanStatus::Active,
            spec: (**plan).clone(),
            created_at: er.ts.clone(),
            superseded_at: None,
        });
    }
    rows
}

/// 比較対象の欄と文字列表現（id そのもの、および `created_at`/`updated_at` と導出値の
/// `last_checkpoint_run_id` は除く。理由は [`rebuild_work_units_and_runs`] のドキュメント参照）。
fn wu_field_pairs(w: &WorkUnitRow) -> Vec<(&'static str, String)> {
    vec![
        ("plan_id", w.plan_id.clone()),
        ("seq", w.seq.to_string()),
        ("kind", w.kind.as_str().to_string()),
        ("status", w.status.as_str().to_string()),
        (
            "blocked_reason",
            w.blocked_reason
                .map(|r| r.as_str().to_string())
                .unwrap_or_else(|| "none".to_string()),
        ),
        ("depends_on", w.depends_on.join(",")),
        ("runs", w.runs.to_string()),
        ("continuations", w.continuations.to_string()),
        ("retries", w.retries.to_string()),
        (
            "last_run_id",
            w.last_run_id.clone().unwrap_or_else(|| "none".to_string()),
        ),
        (
            "spec_json",
            serde_json::to_string(&w.spec).unwrap_or_default(),
        ),
        // ADR-0074 D1（Phase F2b）: events から復元できる v2 の列（lease は揮発なので比べない。
        // `branch`/`base_commit` は WU の worktree を切った時点で行に入り、events には commit の
        // ときに初めて出るので比べない）。
        (
            "phase",
            w.phase.clone().unwrap_or_else(|| "none".to_string()),
        ),
        (
            "head_commit",
            w.head_commit.clone().unwrap_or_else(|| "none".to_string()),
        ),
        (
            "integrated_commit",
            w.integrated_commit
                .clone()
                .unwrap_or_else(|| "none".to_string()),
        ),
        // ADR-0079（Phase R1a / migration 0031）: 子 task の結び付きと、回答を待つ決定。
        (
            "child_task_id",
            w.child_task_id
                .clone()
                .unwrap_or_else(|| "none".to_string()),
        ),
        ("needs_decisions", w.needs_decisions.join(",")),
    ]
}

/// 比較対象の欄（id・`session_id`・`started_at`/`finished_at` は除く）。
fn run_field_pairs(r: &RunRow) -> Vec<(&'static str, String)> {
    vec![
        (
            "work_unit_id",
            r.work_unit_id.clone().unwrap_or_else(|| "none".to_string()),
        ),
        ("role", r.role.as_str().to_string()),
        ("seq", r.seq.to_string()),
        ("status", r.status.as_str().to_string()),
        (
            "adapter",
            r.adapter.clone().unwrap_or_else(|| "none".to_string()),
        ),
        (
            "model",
            r.model.clone().unwrap_or_else(|| "none".to_string()),
        ),
        (
            "account",
            r.account.clone().unwrap_or_else(|| "none".to_string()),
        ),
        (
            "checkpoint_json",
            r.checkpoint
                .as_ref()
                .map(|c| serde_json::to_string(c).unwrap_or_default())
                .unwrap_or_else(|| "none".to_string()),
        ),
        (
            "usage_json",
            r.usage
                .as_ref()
                .map(|u| serde_json::to_string(u).unwrap_or_default())
                .unwrap_or_else(|| "none".to_string()),
        ),
        (
            "metrics_json",
            r.metrics
                .as_ref()
                .map(|m| serde_json::to_string(m).unwrap_or_default())
                .unwrap_or_else(|| "none".to_string()),
        ),
    ]
}

/// `replayed`/`stored` を `key`（`work_units`）/`run_id`（`runs`）で突き合わせ、業務上意味のある欄の
/// 食い違いを返す（[`rebuild_work_units_and_runs`] のドキュメントに書いた除外欄を除く）。
pub fn diff_execution(
    task_id: TaskId,
    replayed_units: &[WorkUnitRow],
    stored_units: &[WorkUnitRow],
    replayed_runs: &[RunRow],
    stored_runs: &[RunRow],
) -> (Vec<WorkUnitMismatch>, Vec<RunMismatch>) {
    let mut wu_mismatches = Vec::new();
    let stored_wu_by_key: BTreeMap<&str, &WorkUnitRow> =
        stored_units.iter().map(|u| (u.key.as_str(), u)).collect();
    let mut seen_keys: BTreeSet<&str> = BTreeSet::new();
    for r in replayed_units {
        seen_keys.insert(r.key.as_str());
        match stored_wu_by_key.get(r.key.as_str()) {
            None => wu_mismatches.push(WorkUnitMismatch {
                task_id,
                key: r.key.clone(),
                field: "presence".to_string(),
                replayed: "present".to_string(),
                stored: MISSING.to_string(),
            }),
            Some(s) => {
                for ((field, rv), (_, sv)) in wu_field_pairs(r).into_iter().zip(wu_field_pairs(s)) {
                    if rv != sv {
                        wu_mismatches.push(WorkUnitMismatch {
                            task_id,
                            key: r.key.clone(),
                            field: field.to_string(),
                            replayed: rv,
                            stored: sv,
                        });
                    }
                }
            }
        }
    }
    for s in stored_units {
        if !seen_keys.contains(s.key.as_str()) {
            wu_mismatches.push(WorkUnitMismatch {
                task_id,
                key: s.key.clone(),
                field: "presence".to_string(),
                replayed: MISSING.to_string(),
                stored: "present".to_string(),
            });
        }
    }

    let mut run_mismatches = Vec::new();
    let stored_run_by_id: BTreeMap<&str, &RunRow> =
        stored_runs.iter().map(|r| (r.run_id.as_str(), r)).collect();
    let mut seen_runs: BTreeSet<&str> = BTreeSet::new();
    for r in replayed_runs {
        seen_runs.insert(r.run_id.as_str());
        match stored_run_by_id.get(r.run_id.as_str()) {
            None => run_mismatches.push(RunMismatch {
                task_id,
                run_id: r.run_id.clone(),
                field: "presence".to_string(),
                replayed: "present".to_string(),
                stored: MISSING.to_string(),
            }),
            Some(s) => {
                for ((field, rv), (_, sv)) in run_field_pairs(r).into_iter().zip(run_field_pairs(s))
                {
                    if rv != sv {
                        run_mismatches.push(RunMismatch {
                            task_id,
                            run_id: r.run_id.clone(),
                            field: field.to_string(),
                            replayed: rv,
                            stored: sv,
                        });
                    }
                }
            }
        }
    }
    for s in stored_runs {
        if !seen_runs.contains(s.run_id.as_str()) {
            run_mismatches.push(RunMismatch {
                task_id,
                run_id: s.run_id.clone(),
                field: "presence".to_string(),
                replayed: MISSING.to_string(),
                stored: "present".to_string(),
            });
        }
    }

    (wu_mismatches, run_mismatches)
}

/// 比較対象の欄と文字列表現。`created_at`/`superseded_at`/`planner_run_id` は除く（理由は
/// [`rebuild_execution_plans`] のドキュメント参照）。`id` は比較に含める（`work_units.id` と違って
/// events から確実に復元できるため。同ドキュメント参照）。
fn plan_field_pairs(p: &ExecutionPlanRow) -> Vec<(&'static str, String)> {
    vec![
        ("id", p.id.clone()),
        ("origin", p.origin.as_str().to_string()),
        ("status", p.status.as_str().to_string()),
        (
            "spec_json",
            serde_json::to_string(&p.spec).unwrap_or_default(),
        ),
    ]
}

/// ADR-0072 D5/D17（Phase E4b 項目5）: `replayed`/`stored` を `version` で突き合わせ、業務上意味の
/// ある欄の食い違いを返す（[`rebuild_execution_plans`] のドキュメントに書いた除外欄を除く）。
/// [`diff_execution`] と対になる。
pub fn diff_execution_plans(
    task_id: TaskId,
    replayed: &[ExecutionPlanRow],
    stored: &[ExecutionPlanRow],
) -> Vec<ExecutionPlanMismatch> {
    let mut mismatches = Vec::new();
    let stored_by_version: BTreeMap<u32, &ExecutionPlanRow> =
        stored.iter().map(|p| (p.version, p)).collect();
    let mut seen_versions: BTreeSet<u32> = BTreeSet::new();
    for r in replayed {
        seen_versions.insert(r.version);
        match stored_by_version.get(&r.version) {
            None => mismatches.push(ExecutionPlanMismatch {
                task_id,
                version: r.version,
                field: "presence".to_string(),
                replayed: "present".to_string(),
                stored: MISSING.to_string(),
            }),
            Some(s) => {
                for ((field, rv), (_, sv)) in
                    plan_field_pairs(r).into_iter().zip(plan_field_pairs(s))
                {
                    if rv != sv {
                        mismatches.push(ExecutionPlanMismatch {
                            task_id,
                            version: r.version,
                            field: field.to_string(),
                            replayed: rv,
                            stored: sv,
                        });
                    }
                }
            }
        }
    }
    for s in stored {
        if !seen_versions.contains(&s.version) {
            mismatches.push(ExecutionPlanMismatch {
                task_id,
                version: s.version,
                field: "presence".to_string(),
                replayed: MISSING.to_string(),
                stored: "present".to_string(),
            });
        }
    }
    mismatches
}

// ---------------------------------------------------------------------------
// ADR-0079 D7 / D15（Phase R1a）: `decisions` の再構築（events が正本、表は派生）
// ---------------------------------------------------------------------------

/// `replay` が検出した 1 件の `decisions` の食い違い。
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct DecisionMismatch {
    pub id: String,
    /// 比較した欄の名前（`presence`/`root_id`/`task_id`/`key`/`kind`/`status`/`needed_before`/`json`/
    /// `created_at`/`answered_at`）。
    pub field: String,
    pub replayed: String,
    pub stored: String,
}

/// ADR-0079 D7 / D15: 全 task の events から `decisions` の行を作り直す（純粋関数）。`events` は
/// `(その events を積んだ task, その task の events)` の列。畳み込みは store の書き込みと同じ
/// `task_core::DecisionRow` の関数（`from_request` / `apply_answer` / `apply_withdrawal`）で、`created_at` /
/// `answered_at` は event の ts（store も同じ ts を書く）なので、store の行と 1 対 1 で一致する。
pub fn rebuild_decisions(events: &[(TaskId, Vec<EventRow>)]) -> Vec<task_core::DecisionRow> {
    let mut rows: BTreeMap<String, task_core::DecisionRow> = BTreeMap::new();
    for (task_id, task_events) in events {
        for er in task_events {
            match &er.event {
                Event::DecisionRequested { decision } => {
                    rows.insert(
                        decision.id.clone(),
                        task_core::DecisionRow::from_request(*task_id, decision, &er.ts),
                    );
                }
                Event::DecisionAnswered {
                    id,
                    option,
                    note,
                    by,
                } => {
                    if let Some(row) = rows.get_mut(id) {
                        row.apply_answer(option, note.as_deref(), by, &er.ts);
                    }
                }
                Event::DecisionWithdrawn { id, reason } => {
                    if let Some(row) = rows.get_mut(id) {
                        row.apply_withdrawal(reason);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out: Vec<task_core::DecisionRow> = rows.into_values().collect();
    out.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
    out
}

fn decision_field_pairs(d: &task_core::DecisionRow) -> Vec<(&'static str, String)> {
    vec![
        ("root_id", d.root_id.to_string()),
        ("task_id", d.task_id.to_string()),
        ("key", d.key.clone()),
        ("kind", d.kind.as_str().to_string()),
        ("status", d.status.as_str().to_string()),
        ("needed_before", d.needed_before.join(",")),
        (
            "json",
            serde_json::to_string(&d.request).unwrap_or_default(),
        ),
        ("created_at", d.created_at.clone()),
        (
            "answered_at",
            d.answered_at.clone().unwrap_or_else(|| "none".to_string()),
        ),
    ]
}

/// ADR-0079 D15: 再構築した `decisions` と保存されている行を id で突き合わせる。
pub fn diff_decisions(
    replayed: &[task_core::DecisionRow],
    stored: &[task_core::DecisionRow],
) -> Vec<DecisionMismatch> {
    let mut out = Vec::new();
    let stored_by_id: BTreeMap<&str, &task_core::DecisionRow> =
        stored.iter().map(|d| (d.id.as_str(), d)).collect();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for r in replayed {
        seen.insert(r.id.as_str());
        match stored_by_id.get(r.id.as_str()) {
            None => out.push(DecisionMismatch {
                id: r.id.clone(),
                field: "presence".to_string(),
                replayed: "present".to_string(),
                stored: MISSING.to_string(),
            }),
            Some(s) => {
                for ((field, rv), (_, sv)) in decision_field_pairs(r)
                    .into_iter()
                    .zip(decision_field_pairs(s))
                {
                    if rv != sv {
                        out.push(DecisionMismatch {
                            id: r.id.clone(),
                            field: field.to_string(),
                            replayed: rv,
                            stored: sv,
                        });
                    }
                }
            }
        }
    }
    for s in stored {
        if !seen.contains(s.id.as_str()) {
            out.push(DecisionMismatch {
                id: s.id.clone(),
                field: "presence".to_string(),
                replayed: MISSING.to_string(),
                stored: "present".to_string(),
            });
        }
    }
    out
}

/// ADR-0072 付記（2026-12-12）: `--apply` が書き直さなかった単位と、その理由になった events から作れない行。
#[derive(Debug, Clone, PartialEq)]
pub struct ReplayApplyHeld {
    /// 書き直さなかった task。`decisions`（全 task の決定を 1 つの表として書き直す）は `None`。
    pub task_id: Option<TaskId>,
    /// events から作れない行（再構築に無く DB にある行）。`<表>:<行>` の形（`work_units:<key>`・`runs:<run_id>`・
    /// `execution_plans:v<version>`・`decisions:<id>`）。
    pub rows_not_in_events: Vec<String>,
}

/// `--apply` の結果（`apply` が false なら既定値）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReplayApplyOutcome {
    /// 書き直した単位の数（[`check_and_apply_execution`] は task の数、[`check_and_apply_decisions`] は表を書き直せば 1）。
    pub rewritten: usize,
    /// 書き直さなかった単位。その差は mismatch に残る。
    pub held: Vec<ReplayApplyHeld>,
}

/// ADR-0079 D15: `celerisctl replay --check` / `--apply` の `decisions` の分。食い違いがあり `apply` なら
/// 表を再構築の結果でまるごと置き換える（`events` は変えない）。ただし events から作れない行（`DecisionRequested` の
/// 無い行）が表にあれば、置き換えると消えるので書き直さず、差を返す（ADR-0072 付記（2026-12-12））。
pub fn check_and_apply_decisions(
    store: &SqliteStore,
    apply: bool,
) -> Result<(Vec<DecisionMismatch>, ReplayApplyOutcome), OpsError> {
    let tasks = store.list(None)?;
    let mut all_events: Vec<(TaskId, Vec<EventRow>)> = Vec::with_capacity(tasks.len());
    for task in &tasks {
        all_events.push((task.id, store.event_rows_for(task.id, None, usize::MAX)?));
    }
    let rebuilt = rebuild_decisions(&all_events);
    let stored = store.decisions_list(None)?;
    let mut mismatches = diff_decisions(&rebuilt, &stored);
    let mut outcome = ReplayApplyOutcome::default();
    if apply && !mismatches.is_empty() {
        let rows_not_in_events: Vec<String> = mismatches
            .iter()
            .filter(|m| not_in_events(&m.field, &m.replayed))
            .map(|m| format!("decisions:{}", m.id))
            .collect();
        if rows_not_in_events.is_empty() {
            store.decisions_replace(rebuilt)?;
            outcome.rewritten = 1;
            mismatches.clear();
        } else {
            outcome.held.push(ReplayApplyHeld {
                task_id: None,
                rows_not_in_events,
            });
        }
    }
    Ok((mismatches, outcome))
}

/// ADR-0072 付記（2026-12-12）: 1 つの task の差のうち、events から作れない行（[`ReplayApplyHeld::rows_not_in_events`]）。
fn execution_rows_not_in_events(
    units: &[WorkUnitMismatch],
    runs: &[RunMismatch],
    plans: &[ExecutionPlanMismatch],
) -> Vec<String> {
    let units = units
        .iter()
        .filter(|m| not_in_events(&m.field, &m.replayed))
        .map(|m| format!("work_units:{}", m.key));
    let runs = runs
        .iter()
        .filter(|m| not_in_events(&m.field, &m.replayed))
        .map(|m| format!("runs:{}", m.run_id));
    let plans = plans
        .iter()
        .filter(|m| not_in_events(&m.field, &m.replayed))
        .map(|m| format!("execution_plans:v{}", m.version));
    units.chain(runs).chain(plans).collect()
}

/// [`check_and_apply_execution`] の戻り値: `(work_unit_mismatches, run_mismatches,
/// execution_plan_mismatches, apply_outcome)`。
pub type ExecutionCheckReport = (
    Vec<WorkUnitMismatch>,
    Vec<RunMismatch>,
    Vec<ExecutionPlanMismatch>,
    ReplayApplyOutcome,
);

/// `celerisctl replay --check`/`--apply`（ADR-0072 D15: 索引と events が食い違えば events が勝つ）:
/// 全タスクについて [`rebuild_work_units_and_runs`]/[`rebuild_execution_plans`] と現在の索引を
/// 突き合わせ、`apply` が true なら食い違ったタスクの `execution_plans`/`work_units`/`runs` を
/// 再構築結果で上書きする（`events` は変えない）。`apply` して直したタスクの分は mismatch に
/// 含めない（3 つの表のうちどれか 1 つでも食い違えば、そのタスクの 3 つとも書き直す。
/// `execution_plans`/`work_units`/`runs` は互いに `plan_id`/`work_unit_id` で参照し合うため、
/// 一部だけ書き直すと整合が崩れる）。ただし events から作れない行（再構築に無く DB にある行）を持つ task は、
/// 置き換えるとその行が消えるので 3 つの表とも書き直さず、差を mismatch に残して [`ReplayApplyOutcome::held`] に挙げる
/// （ADR-0072 付記（2026-12-12））。
pub fn check_and_apply_execution(
    store: &SqliteStore,
    apply: bool,
) -> Result<ExecutionCheckReport, OpsError> {
    let tasks = store.list(None)?;
    let mut wu_mismatches = Vec::new();
    let mut run_mismatches = Vec::new();
    let mut plan_mismatches = Vec::new();
    let mut outcome = ReplayApplyOutcome::default();
    for task in &tasks {
        let events = store.event_rows_for(task.id, None, usize::MAX)?;
        let (rebuilt_units, rebuilt_runs) = rebuild_work_units_and_runs(task.id, &events);
        let mut rebuilt_plans = rebuild_execution_plans(task.id, &events);
        let stored_units = store.work_units_for(task.id)?;
        let stored_runs = store.runs_for_task(task.id)?;
        let stored_plans = store.execution_plan_list(task.id)?;
        // `planner_run_id` は events から復元できない（rebuild のドキュメント参照）ので、`--apply`
        // で書き戻すときは既存の行から引き継ぐ（比較はしないが、既にある値を消したくない）。
        let stored_plan_by_id: BTreeMap<&str, &ExecutionPlanRow> =
            stored_plans.iter().map(|p| (p.id.as_str(), p)).collect();
        for p in &mut rebuilt_plans {
            if let Some(s) = stored_plan_by_id.get(p.id.as_str()) {
                p.planner_run_id = s.planner_run_id.clone();
            }
        }
        let (mut u_mm, mut r_mm) = diff_execution(
            task.id,
            &rebuilt_units,
            &stored_units,
            &rebuilt_runs,
            &stored_runs,
        );
        let mut p_mm = diff_execution_plans(task.id, &rebuilt_plans, &stored_plans);
        if apply && (!u_mm.is_empty() || !r_mm.is_empty() || !p_mm.is_empty()) {
            let rows_not_in_events = execution_rows_not_in_events(&u_mm, &r_mm, &p_mm);
            if rows_not_in_events.is_empty() {
                store.execution_plans_replace(task.id, rebuilt_plans)?;
                store.work_units_replace(task.id, rebuilt_units)?;
                store.runs_replace(task.id, rebuilt_runs)?;
                outcome.rewritten += 1;
                u_mm.clear();
                r_mm.clear();
                p_mm.clear();
            } else {
                outcome.held.push(ReplayApplyHeld {
                    task_id: Some(task.id),
                    rows_not_in_events,
                });
            }
        }
        wu_mismatches.append(&mut u_mm);
        run_mismatches.append(&mut r_mm);
        plan_mismatches.append(&mut p_mm);
    }
    Ok((wu_mismatches, run_mismatches, plan_mismatches, outcome))
}

#[cfg(test)]
mod tests;
