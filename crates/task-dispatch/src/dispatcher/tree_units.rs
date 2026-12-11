//! 木の子 task（tree units）の gate・liveness・plan_invalid と一括作成（ADR-0079）。ADR-0082 の L2。

use super::*;
use crate::run_settlement::{self, ReplanLimits, ReplanOrAsk};
use task_ops::project_snapshot::strategy_approval_check;

impl Dispatcher {
    /// ADR-0079 D4 (3) / D3（Phase R2a）: 採用する /3 の計画に unit の gate をかけ（上げる・下げるを spec に
    /// 当てる）、採用の直後に止める unit（子 task にできない compound な leaf、上限を超える unit）を決める。
    /// /3 でない・木が無効なら何もしない（`None`）。上げる・下げるで計画の上限を超えうるので、spec を変えた
    /// ときは `adopt_limits` を計画の上限を外したものにする（超えた分は `holds` が止める）。変えた spec が
    /// 他の理由で検証に落ちれば（通常起きない）、元の spec のまま採用し、上げる・下げるは当てない（警告）。
    pub(super) fn tree_plan_gate(
        &self,
        task: &Task,
        validated: task_core::execution_plan::ValidatedPlan,
        done_work_units: &[(String, task_core::WorkUnitSpec)],
        adopt_limits: &mut task_core::ExecutionLimits,
    ) -> (
        task_core::execution_plan::ValidatedPlan,
        Option<TreePlanOutcome>,
    ) {
        // ADR-0079 R5b-prep: 人の計画（`PUT`）と同じ関数（`task_ops::tree_plan::unit_gate_plan`）。
        task_ops::tree_plan::unit_gate_plan(
            self.store.as_ref(),
            task,
            validated,
            done_work_units,
            self.config.execution.limits,
            adopt_limits,
            task_core::PlanOrigin::Planner,
        )
    }

    /// ADR-0079 D4 (3) / D3（Phase R2a）: 採用した /3 の計画について、unit の gate の不一致
    /// （`UnitGateOverridden`）と、決定の要求（`leaf_too_large` / `limit`。D7 の形、path 付き、`decisions` の行）
    /// と、止める unit の `blocked(decision)` を 1 トランザクションで残す。止めるのは `pending` / `ready` の行
    /// だけ（replan で持ち越した走っている・終わった行は止めない）。同じ段階の他の unit・兄弟は止めない。
    pub(super) fn apply_tree_plan_holds(
        &self,
        task: &Task,
        plan: &task_core::ExecutionPlanRow,
        run_id: &str,
        outcome: TreePlanOutcome,
        now: OffsetDateTime,
    ) -> Result<(), DispatchError> {
        // ADR-0079 R5b-prep: 人の計画（`PUT`）と同じ関数（`task_ops::tree_plan::plan_hold_writes`）。planner の経路は
        // 採用の後の行を store から読み、止めを続きの 1 トランザクションで書く（R2a / R3a のまま）。
        let units = self.store.work_units_for(task.id)?;
        let writes = task_ops::tree_plan::plan_hold_writes(
            self.store.as_ref(),
            task,
            plan,
            &units,
            Some(run_id),
            task_core::DecisionOrigin::Planner,
            outcome,
            now,
        )
        .map_err(ops_to_store)?;
        if !writes.events.is_empty() {
            self.store
                .work_units_apply(task.id, Vec::new(), writes.rows, writes.events)?;
        }
        Ok(())
    }

    /// ADR-0079 D10（Phase R3b）: 木の生存確認。`ready` の木の節点（木の子・/3 の計画を持つ root）を
    /// `task_core::tree::liveness` で分け、「走っている / 走れる / 名指しの待ち」のどれでもない（`Unexplained`）まま
    /// `liveness_timeout_secs` 続いたら、`Event::StallDetected` と障害通知（`TaskFailed`、key
    /// `tree-stall:<task_id>:<StallDetected の seq>`）を 1 回だけ出す。同じ止まり方の間は繰り返さない（節点の最後の
    /// event が `StallDetected` の間は見送る）。`running` / `reviewing`（lease・レビュー）と `blocked`（人の質問・
    /// 途中確認・計画の承認）は常に名指しの状態なので `ready` だけを見る。判定は store の読み取りだけで、LLM なし。
    /// ADR-0074「F5-fix8 実装時の明確化」: 木が無効でも、また木の節点でなくても、有効な計画を持つ `ready` の
    /// Task（/1・/2 の計画）を同じ規則で見る（通知の key は `stall:<task_id>:<seq>`。木の節点は従来どおり
    /// `tree-stall:`）。計画を持たない atomic の Task は対象外。
    pub(super) fn check_tree_liveness(&mut self) -> Result<(), DispatchError> {
        let tree = self.config.execution.limits.tree;
        let now = self.now_utc();
        if !self
            .coord
            .liveness_mut()
            .liveness_due(now, LIVENESS_CHECK_INTERVAL_SECS)
        {
            return Ok(());
        }
        let mut nodes: Vec<Task> = Vec::new();
        let mut tree_nodes: std::collections::HashSet<TaskId> = std::collections::HashSet::new();
        for t in self.store.list(Some(Status::Ready))? {
            if tree.enabled && is_tree_node(&self.store, &t)? {
                tree_nodes.insert(t.id);
                nodes.push(t);
            } else if self.store.execution_plan_active(t.id)?.is_some() {
                nodes.push(t);
            }
        }
        if nodes.is_empty() {
            self.coord.liveness_mut().clear_stall_watch();
            return Ok(());
        }
        let eligible: std::collections::HashSet<TaskId> = self
            .store
            .ready_tasks(100_000)?
            .into_iter()
            .map(|t| t.id)
            .collect();
        let mut facts = Vec::with_capacity(nodes.len());
        for t in &nodes {
            // 節点の replan の余地は D4 wu-failure の `run_settlement::replan_or_ask` と同じ判定（「WU が失敗したら
            // 自動 replan が来るか」）。
            let limits = self.replan_limits(t.id, None, None)?;
            let replans_left = run_settlement::replan_or_ask(limits) == ReplanOrAsk::Replan;
            facts.push(
                task_ops::tree::node_liveness_facts(
                    self.store.as_ref(),
                    t,
                    eligible.contains(&t.id),
                    replans_left,
                    self.config.execution.limits.tree.max_parallel_child_tasks,
                )
                .map_err(ops_to_store)?,
            );
        }
        let verdicts = task_core::tree::liveness(&task_core::TreeSnapshot { nodes: facts });
        let mut watching: std::collections::HashSet<TaskId> = std::collections::HashSet::new();
        let mut stalled: std::collections::BTreeMap<TaskId, task_ops::daemon::SnapshotStalledTask> =
            std::collections::BTreeMap::new();
        for v in verdicts {
            if v.class != task_core::LivenessClass::Unexplained {
                continue;
            }
            let events = self.store.events_for(v.task_id)?;
            let Some((last_seq, last)) = events.last() else {
                continue;
            };
            if let Event::StallDetected {
                reason,
                detail,
                since,
                ..
            } = last
            {
                // 既に知らせた止まり方（何か起きるまで繰り返さない）。受信箱には出し続ける（D5）。
                let at = self
                    .coord
                    .liveness()
                    .stalled_task(v.task_id)
                    .map(|s| s.at.clone())
                    .unwrap_or_else(|| since.clone());
                stalled.insert(
                    v.task_id,
                    task_ops::daemon::SnapshotStalledTask {
                        task_id: v.task_id,
                        reason: reason.clone(),
                        detail: detail.clone(),
                        since: since.clone(),
                        at,
                    },
                );
                continue;
            }
            watching.insert(v.task_id);
            let since = self
                .coord
                .liveness_mut()
                .stall_since(v.task_id, *last_seq, now);
            let elapsed = (now - since).whole_seconds();
            if elapsed < i64::try_from(tree.liveness_timeout_secs).unwrap_or(i64::MAX) {
                continue;
            }
            let Some(task) = nodes.iter().find(|t| t.id == v.task_id) else {
                continue;
            };
            let path =
                task_ops::tree::decision_path(self.store.as_ref(), task).map_err(ops_to_store)?;
            let breadcrumb = path
                .iter()
                .map(|p| p.title.as_str())
                .collect::<Vec<_>>()
                .join(" › ");
            let seq = self.store.append_event(
                v.task_id,
                &Event::StallDetected {
                    task_id: v.task_id,
                    detail: v.detail.clone(),
                    reason: v.reason.clone(),
                    since: rfc3339(since),
                    path,
                },
            )?;
            let is_tree_node = tree_nodes.contains(&v.task_id);
            let body = format!(
                "障害（stall）: 『{}』が理由なく止まっています（{} 秒以上。{}）: {}。位置: {}（{}）",
                task.title,
                elapsed,
                v.reason,
                v.detail,
                breadcrumb,
                if is_tree_node {
                    "ADR-0079 D10"
                } else {
                    "ADR-0074 F5-fix8"
                }
            );
            tracing::error!(task_id = %v.task_id, reason = %v.reason, detail = %v.detail, elapsed, tree = is_tree_node, "a task with an execution plan is stalled without a named wait (ADR-0079 D10 / ADR-0074 F5-fix8)");
            let key_prefix = if is_tree_node { "tree-stall" } else { "stall" };
            if let Err(e) = self.store.notification_upsert_pending(
                NotificationKind::TaskFailed,
                &format!("{key_prefix}:{}:{seq}", v.task_id),
                &body,
                task.project_id,
                now,
            ) {
                tracing::error!(task_id = %v.task_id, error = %e, "failed to record the stall notification");
            }
            stalled.insert(
                v.task_id,
                task_ops::daemon::SnapshotStalledTask {
                    task_id: v.task_id,
                    reason: v.reason.clone(),
                    detail: v.detail.clone(),
                    since: rfc3339(since),
                    at: rfc3339(now),
                },
            );
            self.coord.liveness_mut().forget_stall(v.task_id);
            watching.remove(&v.task_id);
        }
        self.coord
            .liveness_mut()
            .finish_stall_round(&watching, stalled);
        Ok(())
    }

    /// ADR 2026-10-27-project-stagnation-inbox D3・D4: 停滞の閾値と判定の間隔（`[maintenance.stagnation]`）。
    /// 次の判定から効く（間隔の待ちも捨てる）。
    pub fn set_stagnation(
        &mut self,
        policy: task_ops::stagnation::StagnationPolicy,
        scan_interval_secs: u64,
    ) {
        // 番号・メモリの待ちが揃ったという事実・換算単価は owner が保つ（ADR 2026-11-09-unscheduled-restart-hold D1）。
        self.orchestration
            .configure_stagnation(policy, scan_interval_secs);
    }

    /// ADR 2026-10-29-stagnation-triage-notify-wiring D1: 最後の停滞の判定を停滞の欄だけの snapshot にして返す。
    /// 判定が一度も成功していない・最後の判定が失敗した・verify mode なら `None`（停滞は「分からない」）。
    pub fn stagnation_snapshot(&self) -> Option<task_ops::daemon::DaemonSnapshot> {
        if !self.stagnation_known() {
            return None;
        }
        Some(task_ops::daemon::DaemonSnapshot::stagnation_only(
            self.orchestration.stagnation_findings().to_vec(),
            self.orchestration.stagnation_policy(),
        ))
    }

    /// 同 D1: 最後の停滞の判定が今の状態として使えるか（`stagnation_snapshot` が `Some` になるか）。
    pub(crate) fn stagnation_known(&self) -> bool {
        !self.verify_smoke_only() && self.orchestration.stagnation_available()
    }

    /// tick の段: 木の生存確認（ADR-0079 D10）と、続けて案件単位の停滞（ADR 2026-10-27-project-stagnation-inbox D3）。
    /// 停滞は生存確認の `stalled` に載った task を除くので、この順に呼ぶ。失敗は log だけで tick を止めない。
    pub(super) fn check_liveness_and_stagnation(&mut self) {
        // ADR-0041 D5: verify は staging DB の木に `StallDetected`・障害通知を書かない。
        if self.verify_smoke_only() {
            return;
        }
        if let Err(e) = self.check_tree_liveness() {
            tracing::warn!(error = %e, "tree liveness check failed (ADR-0079 D10)");
        }
        if let Err(e) = self.check_stagnation() {
            tracing::warn!(error = %e, "stagnation check failed (ADR 2026-10-27-project-stagnation-inbox)");
        }
    }

    /// ADR 2026-10-27-project-stagnation-inbox D1・D3: `scan_interval_secs` ごとに、store と releases_dir の事実から
    /// `project_stalled`・`release_unpromoted`・`task_unscheduled` を判定して snapshot の `stagnation` を作り直す。
    /// 読み取りだけで、状態は変えず event も書かない（LLM なし）。
    pub(super) fn check_stagnation(&mut self) -> Result<(), DispatchError> {
        let now = self.now_utc();
        // ADR 2026-11-09-unscheduled-restart-hold D1/D2: 起動後に `dispatch_ready` が終わるまで（メモリの待ちが揃うまで）保留。
        // 判定が失敗したら、前の結果は今の状態として使わない（ADR 2026-10-29-stagnation-triage-notify-wiring D2）。
        let Some(policy) = self.orchestration.begin_stagnation_scan(now) else {
            return Ok(());
        };
        let in_flight: std::collections::HashSet<TaskId> = self
            .supervisor
            .runs()
            .keys()
            .map(|k| k.task)
            .chain(self.supervisor.reviews().keys().copied())
            .collect();
        let excluded: std::collections::HashSet<TaskId> = self
            .coord
            .liveness()
            .stalled_tasks()
            .keys()
            .copied()
            .collect();
        let memory = task_ops::wait::MemoryWaits::from_waits(
            self.snapshot_task_waits()
                .into_iter()
                .map(|w| (w.task_id, w.wait)),
        )
        .with_child_slot_limit(self.config.execution.limits.tree.max_parallel_child_tasks);
        let facts = task_ops::stagnation::gather(
            self.store.as_ref(),
            self.config.releases_dir.as_deref(),
            &policy,
            now,
            &in_flight,
            &excluded,
            &memory,
        )
        .map_err(ops_to_store)?;
        self.orchestration
            .record_stagnation(task_ops::stagnation::detect(&facts, &policy, now));
        Ok(())
    }

    /// ADR-0079 D8（Phase R3b）: 採用した計画が root の /3 の計画なら、承認の要否（`task_core::tree::plan_approval`）。
    /// 木が無効・/3 でない・木の子（子の計画は承認を求めない）なら `None`（従来どおり進める。報告も残さない）。
    pub(super) fn root_plan_approval(
        &self,
        task: &Task,
        plan: &task_core::ExecutionPlanRow,
    ) -> Result<Option<task_core::PlanApproval>, DispatchError> {
        if !self.config.execution.limits.tree.enabled
            || plan.spec.schema != task_core::EXECUTION_PLAN_SCHEMA_V3
            || task_core::tree::is_tree_child(task)
        {
            return Ok(None);
        }
        let facts = task_ops::plan_gate::approval_facts(self.store.as_ref(), task, plan)
            .map_err(ops_to_store)?;
        let limits = self.effective_tree_limits(task_core::tree::root_id_of(task))?;
        Ok(Some(task_core::tree::plan_approval(&facts, &limits)))
    }

    /// ADR-0079 D9（Phase R2b）: この task が出した未回答の `kind: plan_invalid` の決定。
    pub(super) fn open_plan_invalid(
        &self,
        task: &Task,
    ) -> Result<Option<task_core::DecisionRow>, DispatchError> {
        let root_id = task_core::tree::root_id_of(task);
        Ok(self
            .store
            .decisions_list(Some(root_id))?
            .into_iter()
            .find(|d| {
                d.task_id == task.id
                    && d.kind == task_core::DecisionKind::PlanInvalid
                    && d.status == task_core::DecisionStatus::Open
            }))
    }

    /// ADR-0079 D7・付記（2026-12-05）: この task の worker の run が `result.json` の `decisions` で決定の要求を出せるか。
    /// 真になるのは木が有効（`[execution.tree] enabled`）で、木の節点（[`is_tree_node`]）か、有効な計画が無い
    /// `TaskKind::Execute` の対話でない task のときだけ。対話の task・`Plan`・`Review`・`Approval` の task・v1/v2 の
    /// 計画を持つ task は偽（付記 2.）。[`Self::worker_decisions`]（読む側）と前置きの節（`RunContext.decision_requests`）
    /// はこの 1 つの判定を使う（書き方を教えずに読む run・教えたのに読まない run を作らない）。
    pub(super) fn accepts_worker_decisions(&self, task: &Task) -> Result<bool, DispatchError> {
        let execute = task.kind == TaskKind::Execute && !task_core::is_conversation(task);
        Ok(self.config.execution.limits.tree.enabled
            && (is_tree_node(&self.store, task)?
                || (execute && self.store.execution_plan_active(task.id)?.is_none())))
    }

    /// ADR-0079 D7（Phase R3a）・付記（2026-12-05）: 決定を受け付ける run（[`Self::accepts_worker_decisions`]。木の節点と、
    /// 計画の無い Execute の非対話の task）の `result.json` の `decisions` を読み、検証して
    /// （`task_core::decision::prepare_worker_decisions`: 形・指す先・key の重複・`max_open_decisions` の残りを超えた分の
    /// 束ね・受け付けなかった要求のまとめ〈ADR 2026-11-18-rejected-worker-decisions-reach-human〉）、記録する event と
    /// 止める unit を組み立てる。書き込みはしない。決定を受け付けない run（木が無効・範囲の外の task）・ファイルが
    /// 無い・`decisions` が無い（`null`・空の配列を含む）なら `None`（従来と 1 バイトも変わらない）。木の節点でない task は
    /// atomic の run と同じ規則（`needed_before` は `self` だけ。`root_id` はその task 自身）。配列でない
    /// `decisions` は受け付けなかった要求 1 件として同じまとめに入れ、要求を出した仕事を止める
    /// （ADR 2026-11-21-worker-decisions-fail-closed D2）。`result.json` は WU の run なら WU の作業場所、atomic の run なら
    /// task の artifacts から読む。クラスタ job の wait を開く run も読む（ADR 2026-11-21-cluster-job-wait-worker-decisions
    /// D1。止めは wait の再開が持つ）。
    pub(super) fn worker_decisions(
        &self,
        task: &Task,
        wu: Option<&task_core::WorkUnitRow>,
        run_id: &str,
    ) -> Result<(Option<WorkerDecisions>, Vec<String>), DispatchError> {
        if !self.accepts_worker_decisions(task)? {
            return Ok((None, Vec::new()));
        }
        let limits = self.config.execution.limits.tree;
        let Some(dir) = self.work_unit_checkpoint_site(task, wu).0 else {
            return Ok((None, Vec::new()));
        };
        let Ok(text) = std::fs::read_to_string(dir.join("result.json")) else {
            return Ok((None, Vec::new()));
        };
        let Some(field) = task_core::decision::worker_decisions_from_json(&text) else {
            return Ok((None, Vec::new()));
        };
        let now = rfc3339(OffsetDateTime::now_utc());
        let units = if wu.is_some() {
            self.store.work_units_for(task.id)?
        } else {
            Vec::new()
        };
        let unit_keys: std::collections::BTreeSet<String> = units
            .iter()
            .filter(|u| u.kind != task_core::WorkUnitKind::Integrate)
            .map(|u| u.key.clone())
            .collect();
        let stages: std::collections::BTreeSet<String> =
            units.iter().filter_map(|u| u.phase.clone()).collect();
        let root_id = task_core::tree::root_id_of(task);
        let rows = self.store.decisions_list(Some(root_id))?;
        let taken: std::collections::BTreeMap<String, String> = rows
            .iter()
            .filter(|r| r.task_id == task.id)
            .map(|r| (r.key.clone(), r.request.question.clone()))
            .collect();
        let cap = task_core::decision::open_decision_room(
            &rows,
            task.id,
            limits.max_open_decisions_per_plan,
            limits.max_open_decisions_per_tree,
        );
        let self_key = wu.map(|w| w.key.as_str());
        // ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-10（unit pivot-fix2）: 承認の要求は指す戦略の文書を照らす。
        let kb = &self.config.knowledge.root;
        let verify = strategy_approval_check(&self.store, &self.config.workspace_roots, kb, task);
        let batch = task_core::decision::prepare_worker_decisions_verified(
            &field, self_key, &unit_keys, &stages, &taken, cap, verify,
        );
        let mut events: Vec<Event> = Vec::new();
        for reason in &batch.rejected {
            events.push(Event::worker_progress(
                run_id,
                format!("worker の決定の要求を記録できませんでした（ADR-0079 D7）: {reason}"),
            ));
        }
        // 付記 2026-12-11（pivot-fix4）D4: 文書の検査だけで受け付けなかった承認の要求は決定にせず書き手に返す
        // （atomic の run は呼び出し側が [`return_to_writer`] で ready に戻す）。理由は進行の 1 行と run の outcome に残る。
        for reason in &batch.returned {
            events.push(Event::worker_progress(
                run_id,
                format!("{RETURNED_PREFIX}{reason}"),
            ));
        }
        if !batch.bundled.is_empty() {
            events.push(Event::worker_progress(
                run_id,
                format!(
                    "未回答の決定の上限（残り {cap} 件）を超えたので、worker の決定 {} を 1 件にまとめました（ADR-0079 D7）",
                    batch.bundled.join(", ")
                ),
            ));
        }
        // ADR 2026-11-18-rejected-worker-decisions-reach-human D1: 受け付けなかった要求は 1 件の決定（`needed_before:
        // self`）にまとめて受け付けた決定と同じく記録する（受信箱・通知に出て、要求を出した仕事を止める）。
        let recorded: Vec<&task_core::DecisionSpec> = batch.recorded().collect();
        if recorded.is_empty() {
            return Ok((
                Some(WorkerDecisions {
                    events,
                    held_rows: Vec::new(),
                    self_hold: false,
                    count: 0,
                }),
                batch.returned,
            ));
        }
        let mut path =
            task_ops::tree::decision_path(self.store.as_ref(), task).map_err(ops_to_store)?;
        if let Some(w) = wu {
            // 決定を出した leaf を path の最後の段に（パンくず「root › … › <段階> › <leaf>」。`stage` は D7 の
            // path と同じく「次の段が属する段階」なので、節点の段に leaf の段階を書く）。
            if let Some(last) = path.last_mut() {
                last.stage = w.phase.clone();
            }
            path.push(task_core::DecisionPathEntry {
                task_id: task.id,
                title: w.spec.title.clone(),
                stage: None,
                unit: Some(w.key.clone()),
            });
        }
        let raised_by = task_core::DecisionRaisedBy {
            task_id: task.id,
            run_id: Some(run_id.to_string()),
            origin: task_core::DecisionOrigin::Worker,
        };
        let self_target = self_key.unwrap_or(task_core::decision::NEEDED_BEFORE_SELF);
        let self_hold = recorded
            .iter()
            .any(|d| d.needed_before.iter().any(|n| n == self_target));
        for spec in &recorded {
            events.push(Event::DecisionRequested {
                decision: Box::new(task_core::decision::request_from_spec(
                    spec,
                    path.clone(),
                    raised_by.clone(),
                )),
            });
        }
        // 他の unit（まだ走っていないもの）を止める。この leaf 自身は呼び出し側が止める。
        let mut held_rows = Vec::new();
        for u in &units {
            if Some(u.key.as_str()) == self_key
                || u.kind == task_core::WorkUnitKind::Integrate
                || !matches!(
                    u.status,
                    task_core::WorkUnitStatus::Pending | task_core::WorkUnitStatus::Ready
                )
            {
                continue;
            }
            let stage_ref = u
                .phase
                .as_deref()
                .map(|p| format!("{}{p}", task_core::decision::NEEDED_BEFORE_STAGE_PREFIX));
            let named = recorded.iter().any(|d| {
                d.needed_before
                    .iter()
                    .any(|n| n == &u.key || stage_ref.as_deref() == Some(n.as_str()))
            });
            if !named {
                continue;
            }
            let mut row = u.clone();
            row.status = task_core::WorkUnitStatus::Blocked;
            row.blocked_reason = Some(task_core::WorkUnitBlockedReason::Decision);
            row.updated_at = now.clone();
            events.push(Event::WorkUnitTransitioned {
                work_unit_id: u.id.clone(),
                key: u.key.clone(),
                from: u.status,
                to: task_core::WorkUnitStatus::Blocked,
                reason: "decision".to_string(),
                run_id: Some(run_id.to_string()),
            });
            held_rows.push(row);
        }
        let count = recorded.len();
        Ok((
            Some(WorkerDecisions {
                events,
                held_rows,
                self_hold,
                count,
            }),
            batch.returned,
        ))
    }

    /// ADR-0079 D7・ADR 2026-11-21-worker-decisions-fail-closed 付記「atomic の規則」: atomic の run の `decisions` を記録する
    /// （[`Self::worker_decisions`]）。`needed_before: self` なら答えまで run を起こさない trigger と outcome の文にする
    /// （`hold_task_for_worker_decisions`。答えは次の run の `answers`）。付記 2026-12-11（pivot-fix4）D4: そうでなく、文書の検査
    /// だけで承認の要求を受け付けなかったなら [`return_to_writer`] で ready に戻し、書き手の次の run に返す（done・review に
    /// 進めない: completion-not-self-reported。run の usage・予算の数え方は変えない: budget-unknown-cost-stops）。leaf の run
    /// （WU）が返した要求は進行の 1 行に残り、leaf の決着は今どおり WU の検査が決める。
    pub(super) fn atomic_worker_decisions(
        &self,
        task: &Task,
        run_id: &str,
        trigger: Trigger,
        outcome: String,
    ) -> Result<(Option<WorkerDecisions>, Trigger, String), DispatchError> {
        let (found, returned) = self.worker_decisions(task, None, run_id)?;
        let (trigger, outcome) = match found.as_ref().filter(|f| f.self_hold) {
            Some(f) => run_settlement::hold_task_for_worker_decisions(trigger, &outcome, f.count),
            None if !returned.is_empty() => return_to_writer(trigger, &outcome, &returned),
            None => (trigger, outcome),
        };
        Ok((found, trigger, outcome))
    }

    /// ADR-0079 D9（Phase R2b）/ D7（Phase R3a）: この節点が出した未回答の決定で `needed_before: [self]` のもの
    /// （`plan_invalid`・atomic の run の worker の `self`）がある task は run を起こさない（`ready` のまま。名指しの
    /// 待ち = その決定）。回答（`task_ops::decision::answer`）で決定が閉じれば次の tick から走る。`kind: limit` の
    /// `self`（run 時の木の上限・節点の replan の上限）はここでは止めない: run を起こすときに `tree_limit_hold_for` /
    /// `replan_gate` が回答の余裕込みで見直す（R2a 付記 9.: 走っている run・判定・統合は止めない）。木が無効なら
    /// 常に `false`（従来と 1 バイトも変わらない）。
    pub(super) fn decision_self_hold(&self, task: &Task) -> Result<bool, DispatchError> {
        if !self.config.execution.limits.tree.enabled {
            return Ok(false);
        }
        let root_id = task_core::tree::root_id_of(task);
        Ok(self.store.decisions_list(Some(root_id))?.iter().any(|d| {
            d.task_id == task.id
                && d.status == task_core::DecisionStatus::Open
                && d.kind != task_core::DecisionKind::Limit
                && d.needed_before
                    .iter()
                    .any(|n| n == task_core::decision::NEEDED_BEFORE_SELF)
        }))
    }

    /// ADR-0079 D9 / D7（Phase R3a）: この節点の最後の `plan_invalid` の決定（回答済みでも）。
    pub(super) fn last_plan_invalid(
        &self,
        task: &Task,
    ) -> Result<Option<task_core::DecisionRow>, DispatchError> {
        let root_id = task_core::tree::root_id_of(task);
        Ok(self
            .store
            .decisions_list(Some(root_id))?
            .into_iter()
            .rfind(|d| d.task_id == task.id && d.kind == task_core::DecisionKind::PlanInvalid))
    }

    /// ADR-0079 D9 / D7（Phase R3a）: `plan_invalid` に「atomic で試す」と答えた節点（計画がまだ無い）の gate の
    /// 判定を atomic に書き換える（ADR-0072 D14 の atomic への倒し方と同じ書き方。規則 id `atomic/decision`）。
    /// 決定的（回答済みの行を読むだけ）。当てなければ `task` をそのまま返す。
    pub(super) fn apply_plan_invalid_atomic(&self, task: Task) -> Result<Task, DispatchError> {
        if !self.config.execution.limits.tree.enabled {
            return Ok(task);
        }
        let Some(row) = self.last_plan_invalid(&task)? else {
            return Ok(task);
        };
        let Some(answer) = row.request.answer.as_ref() else {
            return Ok(task);
        };
        if task_core::answer_effect(row.kind, &answer.option) != task_core::DecisionEffect::Atomic
            || self.store.execution_plan_active(task.id)?.is_some()
        {
            return Ok(task);
        }
        let Some(mut routing) = task.routing.clone() else {
            return Ok(task);
        };
        let Some(mut decision) = routing.execution.clone() else {
            return Ok(task);
        };
        if decision.mode == task_core::ExecutionMode::Atomic {
            return Ok(task);
        }
        decision.mode = task_core::ExecutionMode::Atomic;
        decision.rule_id = "atomic/decision".to_string();
        decision.signals.push(task_core::GateSignal {
            name: "plan_invalid_answered_atomic".to_string(),
            weight: 0,
            detail: format!(
                "a human answered the plan_invalid decision {} with atomic ({})",
                row.id, answer.by
            ),
        });
        routing.execution = Some(decision.clone());
        let mut fresh = task.clone();
        fresh.routing = Some(routing);
        fresh.updated_at = OffsetDateTime::now_utc();
        tracing::info!(task_id = %task.id, decision = %row.id, "plan_invalid answered with atomic; running the node as one run (ADR-0079 D9 / R3a)");
        Ok(self.store.update_task(
            &fresh,
            Event::ExecutionGated {
                decision: Box::new(decision),
            },
        )?)
    }

    /// ADR-0079 D7（Phase R3a）: 回答で足した余裕（`raise-once` / `replan`）を当てた木の上限（run 時の上限だけ）。
    pub(super) fn effective_tree_limits(
        &self,
        root_id: TaskId,
    ) -> Result<task_core::TreeLimits, DispatchError> {
        let tree = self.config.execution.limits.tree;
        let allowances = task_ops::decision::limit_allowances(self.store.as_ref(), root_id, None)
            .map_err(ops_to_store)?;
        Ok(task_core::tree::limits_with_allowances(&tree, &allowances))
    }

    /// ADR-0079 付記「R6-1」D3・ADR 2026-11-11 dispatcher-state-ownership D4 wu-failure: `run_settlement::replan_or_ask`
    /// の入力を読む。`[execution] max_replans` に数える replan の数（人が起こした replan は数えない。
    /// `task_ops::plan_gate::counted_replans`。以前は版の数 − 1）・節点の上限（`effective_max_replans`）・stalled の数
    /// （`failure` が (unit の key, 失敗の署名) のとき。`None` なら 0）。組み立ては `ReplanLimits::from_events`。
    pub(super) fn replan_limits(
        &self,
        task_id: TaskId,
        failure: Option<(&str, &str)>,
        ban: Option<run_settlement::ReplanBan>,
    ) -> Result<ReplanLimits, DispatchError> {
        let max = self.effective_max_replans(task_id)?;
        let events = self.store.events_for(task_id)?;
        Ok(ReplanLimits::from_events(&events, failure, max, ban))
    }

    /// ADR-0079 付記「R6-1」D1 / D2: 人の gate がこの task の unit を止めているなら、その理由。
    /// - 有効な計画の版が PlanGate を通っていない（`PlanGateState::Pending`: 承認待ち、または承認待ちのまま人が
    ///   replan を求め、次の版がまだ採用・承認されていない）。
    /// - task が人の gate で止まっている（段階の `review: human`〈`awaiting_human`〉・計画の承認待ち）。
    ///
    /// どれも `task_ops::wait::human_gate_waits` の結果から決める（API の `waits` と同じ判定）。
    ///
    /// 止めている間は、leaf の run・子 task の生成・段階の統合・次の段階の unit の `ready` への引き上げをしない
    /// （走っている run・子はそのまま走らせる）。
    pub(super) fn human_gate_hold(
        &self,
        task: &Task,
        plan: &task_core::ExecutionPlanRow,
        events: &[(u64, Event)],
    ) -> Option<&'static str> {
        // 判定は API の `waits` と同じ関数（ADR 2026-10-11-task-wait-reasons D12、葉 stage-gate）。
        task_ops::wait::human_gate_waits(task, Some(plan), events)
            .iter()
            .find_map(|w| match w {
                task_core::TaskWait::HumanGate {
                    gate: task_core::HumanGateKind::PlanApproval,
                    ..
                } => Some("plan_gate_pending"),
                task_core::TaskWait::HumanGate {
                    gate: task_core::HumanGateKind::StageReview,
                    ..
                } => Some("stage_review"),
                task_core::TaskWait::HumanGate { .. } => Some("human_gate"),
                _ => None,
            })
    }

    /// ADR-0079 D7（Phase R3a）: 節点の replan の上限（`[execution] max_replans`）に、`limit:max_replans` への
    /// `raise-once` / `replan` の回答の数を足したもの（木が無効・木の節点でなければ設定の値のまま）。
    pub(super) fn effective_max_replans(&self, task_id: TaskId) -> Result<u32, DispatchError> {
        let base = self.config.execution.max_replans;
        if !self.config.execution.limits.tree.enabled {
            return Ok(base);
        }
        let Some(task) = self.store.get(task_id)? else {
            return Ok(base);
        };
        let root_id = task_core::tree::root_id_of(&task);
        let allowances =
            task_ops::decision::limit_allowances(self.store.as_ref(), root_id, Some(task_id))
                .map_err(ops_to_store)?;
        Ok(base.saturating_add(
            allowances
                .get(&task_core::TreeLimitKind::NodeReplans)
                .copied()
                .unwrap_or(0),
        ))
    }

    /// ADR-0079 D9（Phase R2b）: 木の節点の replan が節点の上限（`[execution] max_replans`）に達した。黙って
    /// 止まらず（`Skip` のまま何も起きない、を避ける）`kind: limit`（`limit:max_replans`）の決定の要求を 1 件だけ
    /// 出す（同じ節点で未回答のものがあれば出さない）。木が無効・木の節点でなければ何もしない。
    pub(super) fn raise_node_replan_limit(
        &self,
        task_id: TaskId,
        used: u32,
    ) -> Result<(), DispatchError> {
        if !self.config.execution.limits.tree.enabled {
            return Ok(());
        }
        let Some(task) = self.store.get(task_id)? else {
            return Ok(());
        };
        if !is_tree_node(&self.store, &task)? {
            return Ok(());
        }
        let key = task_core::TreeLimitKind::NodeReplans.decision_key(None);
        let root_id = task_core::tree::root_id_of(&task);
        let already = self
            .store
            .decisions_list(Some(root_id))?
            .into_iter()
            .any(|d| {
                d.task_id == task_id && d.key == key && d.status == task_core::DecisionStatus::Open
            });
        if already {
            return Ok(());
        }
        let path =
            task_ops::tree::decision_path(self.store.as_ref(), &task).map_err(ops_to_store)?;
        let request = task_core::tree::limit_decision(
            task_core::TreeLimitKind::NodeReplans,
            None,
            u64::from(used),
            u64::from(self.effective_max_replans(task_id)?),
            vec![task_core::decision::NEEDED_BEFORE_SELF.to_string()],
            path,
            task_core::DecisionRaisedBy {
                task_id,
                run_id: None,
                origin: task_core::DecisionOrigin::Daemon,
            },
        );
        tracing::warn!(%task_id, used, decision = %request.id, "the node's replans are exhausted; asking a human (ADR-0079 D9)");
        self.store.append_event(
            task_id,
            &Event::DecisionRequested {
                decision: Box::new(request),
            },
        )?;
        Ok(())
    }

    /// ADR-0079 付記「R6-1」D3: replan の上限を使い切った後に WU が失敗した。task を `failed` にせず人に聞く
    /// （`Trigger` と `WorkerFinished.outcome` を返す）:
    /// - 木の節点（木が有効）: `limit:max_replans` の決定の要求（D9。同じ節点の未回答があれば増やさない）を出し、
    ///   `Continue{advance}`（task は `ready` に戻り、`replan_gate` が決定を待つ `Skip` になる）。`raise-once` /
    ///   `replan` の回答で上限が 1 回分上がる（R3a）。取り下げは決定の `withdraw`。
    /// - 木でない task: `WorkerQuestion`（`blocked`、承認の行も作る）。質問は
    ///   `task_ops::plan_gate::REPLAN_EXHAUSTED_QUESTION_PREFIX` で始まり、回答は人の replan の依頼として次の
    ///   dispatch で planner を起こす（`answered_replan_exhausted`。上限に数えない = 1 回だけ上げるのと同じ）。
    ///   やめるなら人が task を取り下げる（cancel）。
    pub(super) fn replan_exhausted_ask(
        &self,
        task: &Task,
        why: &str,
        used: u32,
    ) -> Result<(Trigger, String), DispatchError> {
        let max = self.effective_max_replans(task.id)?;
        if self.config.execution.limits.tree.enabled && is_tree_node(&self.store, task)? {
            self.raise_node_replan_limit(task.id, used)?;
            return Ok((
                Trigger::Continue {
                    why: task_core::ContinueWhy::Advance,
                },
                format!(
                    "replan_limit: {why}; the node's replans are exhausted ({used}/{max}), asking a human (limit:max_replans)"
                ),
            ));
        }
        let text = format!(
            "{}（{used}/{max} 回）: {why}。回答すると、回答を planner への指示として replan します（人の replan は上限に数えません）。やめるなら task を取り下げてください。",
            task_ops::plan_gate::REPLAN_EXHAUSTED_QUESTION_PREFIX
        );
        tracing::warn!(task_id = %task.id, used, max, "replans are exhausted after a work unit failure; asking a human instead of failing (ADR-0079 R6-1)");
        Ok((Trigger::WorkerQuestion, format!("question: {text}")))
    }

    /// ADR-0079 D3（Phase R2a）: 次に起こす run（`next`。`dispatch_one` は [`next_run`] で gate から決める）が木の
    /// 上限（`max_tree_runs` / `max_tree_usd` / replan なら `max_tree_replans`）を超えるなら `true`（呼び出し側は
    /// run を起こさない。Task は今の状態のまま待つ。兄弟の走っている run は続く）。超えたときは `kind: limit` の
    /// 決定の要求を**木に 1 件だけ**出す（同じ key の未回答の決定が木にあれば出さない。tick ごとに増やさない）。
    /// 木が無効・木の節点でなければ常に `false`（従来と 1 バイトも変わらない）。
    /// ADR 2026-11-07-health-review-integration の付記（二度目の final review の差し戻しへの方針）C1: 設計 review の
    /// run（`design_review_hold`）も `NextRun::Worker` でここを通る。その run は runs 索引の Reviewer の行で、木の
    /// 集計では run 数でなく `reviewer_runs` に数え、費用には数える。
    pub(super) fn tree_limit_hold_for(
        &self,
        task: &Task,
        next: task_core::NextRun,
    ) -> Result<bool, DispatchError> {
        if !self.config.execution.limits.tree.enabled || !is_tree_node(&self.store, task)? {
            return Ok(false);
        }
        let root_id = task_core::tree::root_id_of(task);
        let counters = task_ops::tree::tree_counters(
            self.store.as_ref(),
            root_id,
            self.orchestration.budget_rates(),
        )
        .map_err(ops_to_store)?;
        // ADR-0079 D7（Phase R3a）: `raise-once` / `replan` の回答で足した余裕を当てる。
        let tree = self.effective_tree_limits(root_id)?;
        let Some(breach) = task_core::tree::run_limit_breach(&tree, &counters, next) else {
            return Ok(false);
        };
        let key = breach.limit.decision_key(None);
        if task_ops::tree::open_decision(self.store.as_ref(), root_id, &key)
            .map_err(ops_to_store)?
            .is_none()
        {
            let path =
                task_ops::tree::decision_path(self.store.as_ref(), task).map_err(ops_to_store)?;
            // ADR 2026-11-06-budget-usd-caps D2-4: 費用不明の run が理由なら、本文にその数と解除の方法を書く。
            let request = task_core::tree::with_unknown_cost_note(
                task_core::tree::limit_decision(
                    breach.limit,
                    None,
                    breach.count,
                    breach.max,
                    vec![task_core::decision::NEEDED_BEFORE_SELF.to_string()],
                    path,
                    task_core::DecisionRaisedBy {
                        task_id: task.id,
                        run_id: None,
                        origin: task_core::DecisionOrigin::Daemon,
                    },
                ),
                breach.unknown_runs,
            );
            tracing::warn!(task_id = %task.id, %root_id, limit = breach.limit.as_str(), count = breach.count, max = breach.max, decision = %request.id, "a tree limit is exceeded; this node starts no new run until a human decides (ADR-0079 D3)");
            self.store.append_event(
                task.id,
                &Event::DecisionRequested {
                    decision: Box::new(request),
                },
            )?;
        }
        Ok(true)
    }

    /// ADR-0079 D2 / D4 (4)（Phase R1b）: /3 の計画の採用前の検査。kind task の unit の `repos` が親の
    /// repos の部分集合か（外れれば `Err` = 不正な試行）、部をまたぐ子が認可済みか（未認可なら
    /// `NeedsAuthorization`、人が認めなかったなら `Err`）。子はまだ作らない（unit が ready になったとき）。
    pub(super) fn tree_plan_checks(
        &self,
        task: &Task,
        spec: &task_core::ExecutionPlanSpec,
        now: OffsetDateTime,
    ) -> Result<task_ops::delegate::ChildrenPlan, String> {
        task_ops::tree::check_task_unit_repos(self.store.as_ref(), task, spec)?;
        let mut tentative = Vec::new();
        for unit in spec.units.iter().filter(|u| u.is_task()) {
            let (child, _) = task_ops::tree::build_child_task(
                self.store.as_ref(),
                task,
                "",
                unit,
                &[],
                &self.config.roles,
                &self.config.genres,
                now,
            )?;
            tentative.push(child);
        }
        let pending =
            task_ops::delegate::cross_department_questions(self.store.as_ref(), task, &tentative)?;
        if pending.is_empty() {
            Ok(task_ops::delegate::ChildrenPlan::Ready(Vec::new()))
        } else {
            Ok(task_ops::delegate::ChildrenPlan::NeedsAuthorization(
                pending,
            ))
        }
    }

    /// ADR-0079 D4 (4)・(5) / D5（Phase R1b）: 木の照合（tick ごと。決定的、LLM なし）。終わっていない
    /// kind task の unit を持つ Task ごとに:
    /// 1. 子の状態を unit に写す（子 done → unit done、子 failed / cancelled → unit failed。非終端は running の
    ///    まま）。unit が done になったら、それを待っていた unit を ready にする。
    /// 2. ready の kind task の unit（依存は `newly_ready` が満たした、段階は現在の段階）で、`needs_decisions`
    ///    がすべて回答済みで、`max_parallel_child_tasks` に空きがあるものから子 task を 1 トランザクションで作る。
    ///
    /// 親の状態は変えない（子だけを待つ親は `Ready` のまま `WuDispatchGate::Skip`、段階が揃えば次の
    /// dispatch で統合）。親が終端なら何もしない（中止の連鎖は store が子へ伝える）。
    pub(super) fn reconcile_tree_units(&mut self) -> Result<(), DispatchError> {
        // ADR-0041 D5: verify は staging DB の親 task の unit を閉じず、子 task も作らない（smoke は葉）。
        if self.verify_smoke_only() {
            return Ok(());
        }
        let now = OffsetDateTime::now_utc();
        for task_id in self.store.tasks_with_open_task_units()? {
            let Some(parent) = self.store.get(task_id)? else {
                continue;
            };
            if parent.status.is_terminal() {
                // 子だけを待っていた（run の無い）親の中止: 未完了の unit を cancelled にする（子は store の
                // 連鎖で既に中止済み）。done / failed の親の残りの kind task の unit も閉じる（照合の対象から外す）。
                if parent.status == Status::Cancelled {
                    self.cancel_open_work_units(&parent)?;
                } else {
                    self.close_open_task_units(&parent)?;
                }
                continue;
            }
            let Some(plan) = self.store.execution_plan_active(task_id)? else {
                continue;
            };
            if plan.spec.schema != task_core::EXECUTION_PLAN_SCHEMA_V3 {
                continue;
            }
            // ADR-0079 付記「R6-1」D1 / D2: 人の gate（PlanGate を通っていない版・段階の `review: human`・計画の
            // 承認待ち）が止めている間は、子の終端の写しだけを行い、unit を `ready` に上げず子も作らない。
            let hold = {
                let events = self.store.events_for(task_id)?;
                self.human_gate_hold(&parent, &plan, &events)
            };
            // 1. 子の状態の写し。
            let mut units = self.store.work_units_for(task_id)?;
            let mut changed = false;
            for u in units.iter().filter(|u| {
                u.kind == task_core::WorkUnitKind::Task
                    && u.status == task_core::WorkUnitStatus::Running
            }) {
                let Some(child_id) = u
                    .child_task_id
                    .as_deref()
                    .and_then(|s| s.parse::<TaskId>().ok())
                else {
                    continue;
                };
                let Some(child) = self.store.get(child_id)? else {
                    continue;
                };
                let Some((to, reason)) = task_ops::tree::unit_mirror(child.status) else {
                    continue;
                };
                // ADR-0079 D9（Phase R2b）: 子が基盤の分類（infra）で failed なら、親の replan にはしない:
                // 同じ unit から 1 回だけ子を作り直し、それでも失敗したら障害通知と unit `blocked(infra)`。
                if child.status == Status::Failed {
                    let failure = task_ops::tree::child_failure(self.store.as_ref(), &child)
                        .map_err(ops_to_store)?;
                    if failure.class == task_ops::derive::FailureClass::Infra {
                        self.handle_child_infra_failure(&parent, &plan, u, &child, &failure, now)?;
                        changed = true;
                        continue;
                    }
                }
                let mut row = u.clone();
                row.status = to;
                row.blocked_reason = None;
                row.clear_lease();
                row.updated_at = rfc3339(now);
                let mut events = vec![Event::WorkUnitTransitioned {
                    work_unit_id: u.id.clone(),
                    key: u.key.clone(),
                    from: u.status,
                    to,
                    reason: reason.to_string(),
                    run_id: None,
                }];
                // ADR-0079 D6（Phase R1c）: 子の done は「親の段階で取り込まれる準備ができた」。子の worktree に
                // 残った変更を決定的に commit し（WU の完了時の commit と同じ規則）、子のブランチの HEAD を
                // unit の `head_commit`、子の基点を `base_commit` に残す（`WorkUnitCommitted`、同じトランザクション）。
                if to == task_core::WorkUnitStatus::Done
                    && let Some((branch, head)) = self.commit_child_branch(&child)
                {
                    row.head_commit = Some(head.clone());
                    row.base_commit =
                        task_core::tree::child_base_commit(&child).map(str::to_string);
                    events.push(Event::WorkUnitCommitted {
                        work_unit_id: u.id.clone(),
                        key: u.key.clone(),
                        branch,
                        base: row.base_commit.clone(),
                        commit: head,
                    });
                }
                self.store
                    .work_units_apply(task_id, Vec::new(), vec![row], events)?;
                tracing::info!(%task_id, work_unit = %u.key, %child_id, child_status = ?child.status, to = ?to, "task unit mirrors its child task (ADR-0079 D4 (5))");
                changed = true;
            }
            if changed {
                units = self.store.work_units_for(task_id)?;
                // R6-1: 止めている間は引き上げない（解けた後の dispatch の `promote_newly_ready` が上げる）。
                if hold.is_none() {
                    // 子の done で依存が満たされた unit を ready に（段階の障壁は `newly_ready` が見る）。
                    self.promote_newly_ready(task_id, &units)?;
                    units = self.store.work_units_for(task_id)?;
                }
            }
            // 2. 子 task の生成。ADR-0079 D8（Phase R3b）: root の計画が承認を待つ間は子を作らない
            // （承認までは unit を 1 つも起こさない）。ADR-0079 付記「R6-1」D1 / D2: 承認待ちで止まっている間だけで
            // なく、承認待ちの版に人が replan を求めて task が `ready` に戻った後（次の版が承認されるまで）と、
            // 段階の `review: human`（`awaiting_human`）の間も作らない（P-R5b-4 / P-R5b-5）。
            if let Some(why) = hold {
                tracing::debug!(%task_id, hold = why, "a human gate holds the task units; no child is created (ADR-0079 R6-1)");
                continue;
            }
            let limit = self
                .config
                .execution
                .limits
                .tree
                .max_parallel_child_tasks
                .max(1);
            // ADR 2026-11-24-paused-children-free-child-slots D1: 枠を占めるのは running の kind task の unit のうち、子 task 自身が
            // 一時停止されていないもの（祖先の一時停止で止まっている子は数える）。D2: 再開した子で上限を超えても再開は待たせず、
            // 超えている間は新しい子を作らない。
            let mut self_paused = std::collections::BTreeSet::new();
            for u in units.iter().filter(|u| {
                u.kind == task_core::WorkUnitKind::Task
                    && u.status == task_core::WorkUnitStatus::Running
            }) {
                if let Some(child_id) = u
                    .child_task_id
                    .as_deref()
                    .and_then(|s| s.parse::<TaskId>().ok())
                    && self
                        .store
                        .get(child_id)?
                        .is_some_and(|c| c.paused_at.is_some())
                {
                    self_paused.insert(child_id);
                }
            }
            let mut open_children = task_core::wait::child_slot_holders(&units, &self_paused).len();
            // 候補（現在の段の ready の kind task の unit で子がまだ無いもの、seq 順）は `waits` の枠の待ちと同じ関数。
            for u in task_core::wait::child_creation_candidates(&units) {
                if open_children >= limit {
                    break;
                }
                let Some(unit_spec) = plan.spec.units.iter().find(|s| s.key == u.key) else {
                    continue;
                };
                // ADR-0079 D15（Phase R5b-prep）: `adopt` の unit は新しい子を作らない（既存の task を採用の入口
                // 〈人の計画の採用・`POST /tasks/{id}/tree/adopt`〉が結ぶまで待つ）。
                if unit_spec.adopt.is_some() {
                    continue;
                }
                let Some(decisions) = task_ops::tree::answered_decisions(
                    self.store.as_ref(),
                    task_id,
                    &u.needs_decisions,
                )
                .map_err(ops_to_store)?
                else {
                    // 答えの無い決定を待つ（この unit だけ。兄弟は止めない。ADR-0079 D7）。
                    continue;
                };
                // ADR-0079 D6（Phase R1c）: 子の worktree の基点（段階の基点か、同じ段階の依存先の HEAD）を
                // 子の `tree.base_commit` に書く（`Created` の Task の JSON に入るので replay で同じ値になる）。
                let built = task_ops::tree::build_child_task(
                    self.store.as_ref(),
                    &parent,
                    &plan.id,
                    unit_spec,
                    &decisions,
                    &self.config.roles,
                    &self.config.genres,
                    now,
                )
                .and_then(|(mut child, downgrades)| {
                    let base = self.child_base_commit(&parent, u, &units)?;
                    // ADR-0079 D9（Phase R2b）: 同じ unit から作る何回目の子か（replan が失敗した子の unit を
                    // 同じ key で残したときは attempt + 1）。
                    let attempt = self
                        .store
                        .events_for(task_id)
                        .map(|events| task_ops::tree::child_attempts(&events, &u.key) + 1)
                        .unwrap_or(1);
                    if let Some(tree) = child.tree.as_mut() {
                        tree.base_commit = base;
                        if let Some(pu) = tree.parent_unit.as_mut() {
                            pu.attempt = attempt;
                        }
                    }
                    Ok((child, downgrades))
                });
                match built {
                    Ok((child, downgrades)) => {
                        for reason in &downgrades {
                            tracing::info!(%task_id, child_id = %child.id, %reason, "workspace downgraded to local (ADR-0062 B2)");
                        }
                        let depth = task_core::tree::depth_of(&child);
                        let mut row = u.clone();
                        row.status = task_core::WorkUnitStatus::Running;
                        row.blocked_reason = None;
                        row.child_task_id = Some(child.id.to_string());
                        row.updated_at = rfc3339(now);
                        let events = vec![
                            Event::WorkUnitTransitioned {
                                work_unit_id: u.id.clone(),
                                key: u.key.clone(),
                                from: task_core::WorkUnitStatus::Ready,
                                to: task_core::WorkUnitStatus::Running,
                                reason: "child_created".to_string(),
                                run_id: None,
                            },
                            Event::ChildTaskCreated {
                                plan_id: plan.id.clone(),
                                unit_key: u.key.clone(),
                                child_task_id: child.id,
                                depth,
                            },
                        ];
                        if self
                            .store
                            .tree_child_create(task_id, &child, row, events, None)?
                        {
                            tracing::info!(%task_id, work_unit = %u.key, child_id = %child.id, depth, "child task created from a task unit (ADR-0079 D4 (4))");
                            open_children += 1;
                        }
                    }
                    Err(reason) => {
                        tracing::warn!(%task_id, work_unit = %u.key, %reason, "could not create the child task; the unit fails (ADR-0079 D4 (4))");
                        let mut row = u.clone();
                        row.status = task_core::WorkUnitStatus::Failed;
                        row.updated_at = rfc3339(now);
                        self.store.work_unit_transition(
                            task_id,
                            row,
                            Event::WorkUnitTransitioned {
                                work_unit_id: u.id.clone(),
                                key: u.key.clone(),
                                from: task_core::WorkUnitStatus::Ready,
                                to: task_core::WorkUnitStatus::Failed,
                                reason: "child_create_failed".to_string(),
                                run_id: None,
                            },
                        )?;
                        self.store.append_event(
                            task_id,
                            &Event::worker_progress(
                                String::new(),
                                format!("子 task「{}」を作れませんでした: {reason}", u.spec.title),
                            ),
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    /// ADR-0079 D9（Phase R2b）: kind task の unit の子が基盤の分類（`classify_task_failure` の infra: 基盤の再試行
    /// 〈`InfraRequeue`〉を使い切った harness_error・lease の失効・準備の失敗、供給側の requeue の上限）で `failed`
    /// になった。人への質問にはしない:
    /// - この版で作り直した回数が `MAX_CHILD_INFRA_RETRIES`（1）未満なら、同じ unit から新しい子（attempt + 1、同じ
    ///   基点）を作る。unit は `running` のまま（`WorkUnitTransitioned{child_infra_retry}` と `ChildTaskCreated`）。
    /// - 使い切っていれば unit を `blocked(infra)`（`child_infra_failed`）にし、障害通知（`TaskFailed`、基盤の分類）を
    ///   1 件出す。段階は完了しない（親は `ready` のまま待つ）。同じ段階の他の unit・兄弟の子は止めない。
    pub(super) fn handle_child_infra_failure(
        &self,
        parent: &Task,
        plan: &task_core::ExecutionPlanRow,
        u: &task_core::WorkUnitRow,
        child: &Task,
        failure: &task_ops::tree::ChildFailure,
        now: OffsetDateTime,
    ) -> Result<(), DispatchError> {
        let task_id = parent.id;
        let events = self.store.events_for(task_id)?;
        let retries = task_ops::tree::child_infra_retries(&events, &u.id);
        let child_id = child.id.to_string();
        let mut block_reason = failure.reason.clone();
        if retries < task_core::tree::MAX_CHILD_INFRA_RETRIES {
            let decisions = task_ops::tree::answered_decisions(
                self.store.as_ref(),
                task_id,
                &u.needs_decisions,
            )
            .map_err(ops_to_store)?
            .unwrap_or_default();
            let built = match plan.spec.units.iter().find(|s| s.key == u.key) {
                None => Err(format!("unit {} is not in the active plan", u.key)),
                Some(unit_spec) => task_ops::tree::build_child_task(
                    self.store.as_ref(),
                    parent,
                    &plan.id,
                    unit_spec,
                    &decisions,
                    &self.config.roles,
                    &self.config.genres,
                    now,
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
                    row.updated_at = rfc3339(now);
                    let parent_events = vec![
                        Event::WorkUnitTransitioned {
                            work_unit_id: u.id.clone(),
                            key: u.key.clone(),
                            from: task_core::WorkUnitStatus::Running,
                            to: task_core::WorkUnitStatus::Running,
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
                                child.title, child.id, failure.reason, u.key
                            ),
                        ),
                    ];
                    if self.store.tree_child_create(
                        task_id,
                        &next,
                        row,
                        parent_events,
                        Some(&child_id),
                    )? {
                        tracing::warn!(%task_id, work_unit = %u.key, failed_child = %child.id, child_id = %next.id, attempt, "the child task failed for an infrastructure reason; recreated it from the same unit (ADR-0079 D9)");
                    }
                    return Ok(());
                }
                Err(reason) => {
                    block_reason = format!("{block_reason}（作り直せませんでした: {reason}）");
                }
            }
        }
        let mut row = u.clone();
        row.status = task_core::WorkUnitStatus::Blocked;
        row.blocked_reason = Some(task_core::WorkUnitBlockedReason::Infra);
        row.clear_lease();
        row.updated_at = rfc3339(now);
        let attempts = retries + 1;
        let body = format!(
            "障害（infra）: 子 task「{}」が基盤の失敗で終わりました（自動の作り直し {retries} 回の後。計 {attempts} 回）: {block_reason}。unit {} は blocked(infra)、親「{}」の段階 {} は止まり、兄弟は続きます。再試行は人の操作で（ADR-0079 D9）。",
            child.title,
            u.key,
            parent.title,
            u.phase.as_deref().unwrap_or("-")
        );
        self.store.work_units_apply(
            task_id,
            Vec::new(),
            vec![row],
            vec![
                Event::WorkUnitTransitioned {
                    work_unit_id: u.id.clone(),
                    key: u.key.clone(),
                    from: u.status,
                    to: task_core::WorkUnitStatus::Blocked,
                    reason: task_ops::tree::CHILD_INFRA_FAILED_REASON.to_string(),
                    run_id: None,
                },
                Event::worker_progress(String::new(), body.clone()),
            ],
        )?;
        tracing::error!(%task_id, work_unit = %u.key, %child_id, "the child task failed again for an infrastructure reason; the unit is blocked(infra) and a failure notification is raised (ADR-0079 D9)");
        if let Err(e) = self.store.notification_upsert_pending(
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

    /// ADR-0079（Phase R1b）: 終端（done / failed）になった親に残った kind task の unit を cancelled にする
    /// （`parent_terminal`。子は store の連鎖で中止済みか終端）。
    pub(super) fn close_open_task_units(&self, task: &Task) -> Result<(), DispatchError> {
        let units = self.store.work_units_for(task.id)?;
        let open = units
            .iter()
            .filter(|u| u.kind == task_core::WorkUnitKind::Task && !u.status.is_terminal());
        self.cancel_units(task, open, "parent_terminal")
    }

    /// `units` を cancelled にし、`reason` を `WorkUnitTransitioned` に残す（1 transaction）。
    pub(super) fn cancel_units<'a>(
        &self,
        task: &Task,
        units: impl Iterator<Item = &'a task_core::WorkUnitRow>,
        reason: &str,
    ) -> Result<(), DispatchError> {
        let now = rfc3339(OffsetDateTime::now_utc());
        let (mut rows, mut events) = (Vec::new(), Vec::new());
        for u in units {
            let mut row = u.clone();
            row.status = task_core::WorkUnitStatus::Cancelled;
            row.blocked_reason = None;
            row.clear_lease();
            row.updated_at = now.clone();
            events.push(Event::WorkUnitTransitioned {
                work_unit_id: u.id.clone(),
                key: u.key.clone(),
                from: u.status,
                to: task_core::WorkUnitStatus::Cancelled,
                reason: reason.to_string(),
                run_id: None,
            });
            rows.push(row);
        }
        if !rows.is_empty() {
            self.store
                .work_units_apply(task.id, Vec::new(), rows, events)?;
        }
        Ok(())
    }
}

/// ADR-0079 D3（Phase R2a）: 木の節点か（木の子 task、または /3 の計画を持つ root）。
fn is_tree_node(store: &SqliteStore, task: &Task) -> Result<bool, DispatchError> {
    let v3 = |p: task_core::ExecutionPlanRow| p.spec.schema == task_core::EXECUTION_PLAN_SCHEMA_V3;
    Ok(task.tree.is_some() || store.execution_plan_active(task.id)?.is_some_and(v3))
}

/// ADR-0079 D3（Phase R2a）: `dispatch_one` の gate が起こす run の種類（木の上限の判定 `tree_limit_hold_for` に渡す）。
/// 統合・最終レビュー・「何もしない」は run を起こさないので `None`（木の上限で止めない）。
pub(super) fn next_run(gate: &WuDispatchGate) -> Option<task_core::NextRun> {
    match gate {
        WuDispatchGate::Atomic | WuDispatchGate::RunWorkUnit(_) => Some(task_core::NextRun::Worker),
        WuDispatchGate::RunPlanner { replan } => {
            Some(task_core::NextRun::Planner { replan: *replan })
        }
        WuDispatchGate::StartIntegration(_)
        | WuDispatchGate::FinalReview
        | WuDispatchGate::Skip => None,
    }
}

/// 付記 2026-12-11（pivot-fix4）D4: 書き手に返した承認の要求の進行の 1 行と outcome の文の頭。
pub(super) const RETURNED_PREFIX: &str = "戦略の文書の検査で承認の要求を受け付けず、決定にせず書き手の次の run に返しました（付記 2026-12-11（pivot-fix4）D4。出す前に `celerisctl strategy check <file>` で直す）: ";

/// 付記 2026-12-11（pivot-fix4）D4: 文書の検査だけで承認の要求を受け付けなかった atomic の run（`needed_before: self` の
/// 決定を記録しなかった run）の trigger と outcome の文。done・失敗（`WorkerDone`・`WorkerError`）は `Continue{advance}` に
/// 置き換え、最終レビュー・再試行・失敗に進めず `ready` に戻す（次の run が同じ版を書き直す。回数は節点の run・continuation の
/// 既存の上限が止める）。質問（人が答える）とそれ以外の trigger は残し、文の末尾に返した理由を足す。決定の行・状態・event の
/// 種類は足さない（止めの正本は今どおり decisions の行）。
pub(super) fn return_to_writer(
    trigger: Trigger,
    outcome: &str,
    returned: &[String],
) -> (Trigger, String) {
    let why = format!("{RETURNED_PREFIX}{}", returned.join("; "));
    match trigger {
        Trigger::WorkerDone | Trigger::WorkerError { .. } => (
            Trigger::Continue {
                why: task_core::ContinueWhy::Advance,
            },
            format!("strategy: {why}"),
        ),
        kept => (kept, format!("{outcome}。{why}")),
    }
}
