//! ADR 2026-11-07-health-review-integration D3.3・D3.5・D3.6: 計画の採用前の risk 判定と、高 risk の計画だけの設計
//! review の起動（Dispatcher の状態を使う配線）。task の status を変えない reviewer run（side review）の共通の起動口
//! [`Dispatcher::start_side_review`]・終わり [`Dispatcher::on_side_review_finished`]・`abort_stale_runs` の例外
//! [`Dispatcher::holds_side_review`] もここに置く（ADR 2026-11-22-parent-checkpoint-evaluator D2.3・D11）。
//!
//! 実行中の run（`running`）と完了の channel（`Completion`）は `dispatcher` の private な状態なので、この file は
//! `dispatcher` の子 module として `#[path]` で読む（`dispatcher.rs` の `mod design_gate`）。file を
//! `health_review/` に置くのは、`dispatcher/` が module 全体で repo health の `size.responsibility-growth` の閾値を
//! 超えているため。純粋な判定は [`crate::health_review::design`] にある。LLM は呼ばない（I4）。
//!
//! 流れ（planner の計画 1 つにつき）:
//! 1. [`Dispatcher::design_brief_gate`]: 検証を通った planner の計画が高 risk の class の path を書くのに brief が
//!    無ければ、`DesignBriefMissing` を既存の検証失敗と同じ planner の再試行に回す（D3.3）。
//! 2. [`Dispatcher::design_gate`]（`tree_plan_gate` の後、`adopt_plan_with_children`・`replan` の前）: repo ごとの
//!    判定の最も高い level が `none`・`low` なら今までどおり採用する（追加の run なし。D3.6）。`high`・`unknown` なら
//!    `Event::DesignReviewRequested` を追記し、計画を採用せずに task を `ready` に戻す（D3.5 1.）。
//!    1・2 が使う repo ごとの review 方針は、planner の run の完了の入口（[`Dispatcher::planner_policy_wait`]）が tick の外の
//!    worker（§22 の完了の送り直し）で読み、送り直した完了が取り出す（ADR 2026-12-13-tick-git-nfs-stall §26 付記 design-policy）。
//! 3. [`Dispatcher::design_review_hold`]（`dispatch_one`）: 待っている設計 review がある task には planner も WU も
//!    起こさない。まだ reviewer run を起こしていなければ共通の起動口（`SideReviewKind::Design`）で起こす（D3.5 2.）。
//!    ただし木の run・費用の上限を超えていれば起こさず、`kind: limit` の決定を要求する（`tree_limit_hold_for`。付記 C1）。
//!    reviewer に渡す方針と owner 地図の行は、run の非同期部分が adapter を起こす前に読む（tick は git を読まない。同付記）。
//!    待ちは events だけで決まるので、デーモンの再起動の後も同じ判定になる（I9）。
//! 4. [`Dispatcher::on_side_review_finished`]: side review の run の終わりは `Completion::SideReview` で届き、
//!    `WorkerFinished`（role reviewer）・quota・runs 索引を記録してから、完了の種類（[`SideReviewKind`]）の判定に渡す。
//!    設計 review は `design_verdict::settle_design_review`（`review.json` の `design` → `DesignReviewed` → 採用 / replan /
//!    `PlanGate`。D3.5 3〜5）。task の final review の判定（`on_review_finished`・`review_verdict`）には流さない。

use super::*;
use crate::prompt_ancestors::task_lineage;

/// 設計 review の結果の扱い（採用・replan・人に回す）。この module の子として読む。
#[path = "design_verdict.rs"]
pub(super) mod design_verdict;

use super::clock::git_wait_here;
use crate::health_review::design::{
    brief_required_classes, design_review_in_flight, design_review_runs, merge_risk,
    pending_design_review, plan_summary, planner_run_before, write_paths_by_repo,
};
use crate::health_review::input::requested_policy;
use crate::health_review::policy::base_review_policy;
use crate::repair_finish::{FinishJob, PlanPolicies, Stage};
use crate::review::parent_evaluation as pe;
use crate::run_settlement::run_end_record;
use task_core::ExecutionPlanSpec;
use task_core::design_review::ReviewPolicyState;
use task_ops::tree::SUPPLY_FAILED_END;
use task_worker::protocol::DesignReviewRequest;

/// side review（task の status を変えない reviewer run）の完了の種類。起動口に渡し、終わりの判定の振り分けに使う。
pub(crate) enum SideReviewKind {
    /// 採用前の計画の設計 review（ADR 2026-11-07-health-review-integration D3.5）。判定は
    /// `design_verdict::settle_design_review`。
    Design,
    /// 親の途中評価（ADR 2026-11-22-parent-checkpoint-evaluator D2.3。中身は判断の id と試行の上限）。判定は
    /// `review::parent_evaluation::settle`。
    ParentEvaluation(pe::Subject),
}

impl SideReviewKind {
    /// log・progress・`WorkerFinished.outcome` の文に入る run の名前。
    fn label(&self) -> &'static str {
        match self {
            Self::Design => "design review",
            Self::ParentEvaluation(_) => "parent evaluation",
        }
    }
}

/// side review の reviewer run の終わり（`Completion::SideReview`）。
pub(super) struct SideReviewEnd {
    pub(super) task_id: TaskId,
    pub(super) run_id: String,
    pub(super) provider: ProviderId,
    pub(super) kind: SideReviewKind,
    pub(super) result: Result<RunOutcome, AdapterError>,
}

/// review 方針を読む base の target（[`Dispatcher::repo_review_base`] が DB と作業場所だけで決める）。
enum BaseTarget {
    /// 案件の repo の無い作業場所: worktree の base の commit。
    Commit(String),
    /// review 前の同期と同じ target の入力（`pre_review_sync::target_spec` の親 branch と repo の行の既定 branch）。
    Spec(Option<String>, Option<String>),
}

/// review 方針を読む base（repo の dir と target の入力）。target の解決（git）と方針の読みは tick の外で
/// [`PolicyBase::read`] が行う（ADR 2026-12-13-tick-git-nfs-stall §26 付記 design-policy）。
pub(super) struct PolicyBase {
    name: String,
    repo: std::path::PathBuf,
    target: BaseTarget,
}

impl PolicyBase {
    /// target を解決する（`pre_review_sync::review_target`。親 branch も既定 branch の設定も無いときだけ git を読む。上限つき）。
    /// 解決できなければ `Unavailable`。blocking。
    fn resolve(self) -> Result<(std::path::PathBuf, String), ReviewPolicyState> {
        let target = match self.target {
            BaseTarget::Commit(sha) => sha,
            BaseTarget::Spec(parent, configured) => {
                crate::pre_review_sync::review_target(parent, configured.as_deref(), &self.repo)
                    .ok_or_else(|| {
                        ReviewPolicyState::Unavailable(format!(
                            "repo {} の target branch を解決できない",
                            self.name
                        ))
                    })?
            }
        };
        Ok((self.repo, target))
    }

    /// base の review 方針（[`base_review_policy`]。`REVIEW_POLICY_TIMEOUT`）。blocking。
    fn read(self) -> ReviewPolicyState {
        self.resolve().map_or_else(|s| s, base_review_policy)
    }
}

/// [`Dispatcher::design_brief_gate`] が読んだ repo ごとの review 方針（採用前の判定で使い回す）と planner run の id。
pub(super) struct DesignPolicies {
    run_id: String,
    states: Vec<(String, ReviewPolicyState)>,
}

impl Dispatcher {
    /// task の repo `name`（`""` は案件の repo の無い作業場所）の review 方針を読む base（repo の dir と target の入力）。target は
    /// review 前の同期と同じ `review_target_ref` の入力（解決は [`PolicyBase::read`]）、案件の repo の無い task は worktree の base。
    /// 読めなければ方針の状態: remote は `Unavailable`、git の repo が無ければ `Absent`（`policy::review_policy_target` と同じ規則を
    /// repo ごとに当てる）。DB と作業場所だけを読み、git は読まない（§26 付記 design-policy）。
    fn repo_review_base(&self, task: &Task, name: &str) -> Result<PolicyBase, ReviewPolicyState> {
        let unavailable = ReviewPolicyState::Unavailable;
        if matches!(task.workspace, WorkspaceSpec::Remote { .. }) {
            return Err(unavailable("remote workspace".into()));
        }
        let Some(workspaces) = self.task_workspaces_for(task) else {
            return Err(match task.repos.is_empty() {
                true => ReviewPolicyState::Absent,
                false => unavailable("作業場所の repo を解決できない".into()),
            });
        };
        let repo = workspaces
            .repos
            .into_iter()
            .enumerate()
            .find(|(i, r)| r.name == name || (name.is_empty() && *i == 0))
            .map(|(_, r)| r);
        let Some(worktree) = repo.and_then(|r| r.worktree) else {
            return Err(ReviewPolicyState::Absent);
        };
        let target = match task.repos.iter().find(|r| r.name == name) {
            Some(reference) => {
                let prefix = &self.config.worktree_branch_prefix;
                let spec = crate::pre_review_sync::target_spec(
                    &self.store,
                    prefix,
                    task,
                    reference.repo_id,
                );
                let (parent, configured) = spec.map_err(|e| {
                    let e = DispatchError::from(e);
                    unavailable(format!("repo {name} の target branch を読めない: {e}"))
                })?;
                BaseTarget::Spec(parent, configured)
            }
            None => BaseTarget::Commit(worktree.base.sha.clone()),
        };
        let (name, repo) = (name.to_string(), worktree.repo);
        Ok(PolicyBase { name, repo, target })
    }

    /// 計画が書く repo（と task の先頭の repo）の review 方針。`answer` は完了の入口の tick の外の読み
    /// （[`Self::planner_policy_wait`]）。base が git を読まずに決まる repo（remote・git の repo が無い）はその状態、読みの答えに
    /// 無い repo は `Unavailable`（合格にしない。完了の入口は読む repo を全て読むので、本番では起きない）。
    fn plan_review_policies(
        &self,
        task: &Task,
        spec: &ExecutionPlanSpec,
        answer: PlanPolicies,
    ) -> Vec<(String, ReviewPolicyState)> {
        let names = write_paths_by_repo(spec, &primary_repo(task)).into_keys();
        let state = |n: &str| {
            let read = answer.iter().find(|(r, _)| r == n).map(|(_, s)| s.clone());
            read.unwrap_or_else(|| match self.repo_review_base(task, n) {
                Err(state) => state,
                Ok(_) => ReviewPolicyState::Unavailable(format!(
                    "repo {n} の review 方針の読みの答えが無い"
                )),
            })
        };
        names.map(|n| (n.clone(), state(&n))).collect()
    }

    /// §26 付記 design-policy（survey16 の決定 5）: planner の run の完了の入口（`on_worker_finished`。run を手元に残し何も書く前）。
    /// 計画の検証に回る planner の run（[`plan_file_checked`]）で、方針を読む repo（task の先頭の repo と作業場所の全ての repo =
    /// 計画が書きうる repo）のうち git を読むものが 1 つでもあれば、その読みの答えを待つ仕事を返す（呼び元が完了を送り直す worker を
    /// 起こして返る）。答えが揃っている・git を読む repo が無い・planner の run でなければ `None`（確定へ進む）。計画の repo は
    /// 計画の検証の後（run を手元から外した後）に決まるので、ここでは決めずに全部を読む（判定は計画の repo の分だけを使う）。
    pub(super) fn planner_policy_wait(
        &mut self,
        task: &Task,
        run_id: &str,
        result: &Result<RunOutcome, AdapterError>,
    ) -> Result<Option<FinishJob>, DispatchError> {
        if !plan_file_checked(result) || !self.started_as_planner(task.id, run_id)? {
            return Ok(None);
        }
        let mut names = vec![primary_repo(task)];
        let workspaces = self.task_workspaces_for(task).map(|ws| ws.repos);
        for repo in workspaces.into_iter().flatten() {
            if !names.contains(&repo.name) {
                names.push(repo.name);
            }
        }
        let bases: Vec<(String, Result<PolicyBase, ReviewPolicyState>)> = names
            .into_iter()
            .map(|n| (n.clone(), self.repo_review_base(task, &n)))
            .filter(|(_, base)| base.is_ok())
            .collect();
        if bases.is_empty() {
            return Ok(None);
        }
        let read = move || {
            let read = |base: Result<PolicyBase, ReviewPolicyState>| {
                base.map_or_else(|s| s, PolicyBase::read)
            };
            bases.into_iter().map(|(n, base)| (n, read(base))).collect()
        };
        let wait_here = git_wait_here(self);
        let finish = self.coord.processes_mut().repair_finish();
        let job = FinishJob::Policies(Box::new(read));
        Ok(finish.needs_read(run_id, task.id, Stage::RunEnd, job, wait_here))
    }

    /// D3.3: 検証を通った planner の計画が高 risk の class の path を書き、brief が無ければ `DesignBriefMissing` を
    /// 検証失敗の理由にする（既存の planner の再試行・諦めの経路）。通った計画には読んだ方針を添えて返す。
    pub(super) fn design_brief_gate(
        &mut self,
        task: &Task,
        run_id: &str,
        validation: Result<task_core::execution_plan::ValidatedPlan, String>,
    ) -> Result<(task_core::execution_plan::ValidatedPlan, DesignPolicies), String> {
        let finish = self.coord.processes_mut().repair_finish();
        let answer = finish.take_policies(run_id).unwrap_or_default();
        let validated = validation?;
        let states = self.plan_review_policies(task, &validated.spec, answer);
        let by_repo = write_paths_by_repo(&validated.spec, &primary_repo(task));
        let classes = brief_required_classes(&states, &by_repo);
        task_core::execution_plan::require_design_brief(
            &validated.spec,
            task_core::PlanOrigin::Planner,
            &classes,
        )
        .map_err(|e| task_ops::execution::describe_validation_errors(&[e]))?;
        let run_id = run_id.to_string();
        Ok((validated, DesignPolicies { run_id, states }))
    }

    /// D3.5・D3.6: 採用の直前の risk 判定。`none`・`low` は `false` を返し、呼び出し側が今までどおり採用する（追加の
    /// run なし。level と理由は log に残す）。`high`・`unknown` は `events`（`WorkerFinished` と quota）と
    /// `DesignReviewRequested` を追記して task を `ready` に戻し（計画は採用しない）、`true` を返す。設計 review の
    /// run は次の dispatch（[`Self::design_review_hold`]）が起こす。
    pub(super) fn design_gate(
        &self,
        task: &Task,
        gate: DesignPolicies,
        spec: &ExecutionPlanSpec,
        events: [&Event; 2],
    ) -> Result<bool, DispatchError> {
        let DesignPolicies { run_id, states } = gate;
        let by_repo = write_paths_by_repo(spec, &primary_repo(task));
        let (risk, policy_sha256) = merge_risk(&states, &by_repo, spec);
        if !risk.level.needs_design_review() {
            tracing::info!(task_id = %task.id, %run_id, level = ?risk.level, reasons = ?risk.reasons, "plan risk does not need a design review; adopting (ADR 2026-11-07-health-review-integration D3.6)");
            return Ok(false);
        }
        tracing::info!(task_id = %task.id, %run_id, level = ?risk.level, reasons = ?risk.reasons, "plan risk needs a design review before adoption (ADR 2026-11-07-health-review-integration D3.5)");
        let progress = Event::worker_progress(
            run_id.as_str(),
            format!(
                "計画の risk は {:?}（{}）。採用の前に設計 review を起こします。",
                risk.level,
                risk.reasons.join(", ")
            ),
        );
        let requested = Event::DesignReviewRequested {
            plan_sha256: task_core::execution_plan::plan_sha256(spec),
            plan: Box::new(spec.clone()),
            risk,
            policy_sha256,
        };
        let [finished, quota] = events;
        self.store.apply_transition_with_events(
            task.id,
            Trigger::Continue {
                why: task_core::ContinueWhy::Planned,
            },
            vec![finished.clone(), quota.clone(), progress, requested],
        )?;
        Ok(true)
    }

    /// I9・D3.5 2.: 待っている設計 review がある task には run を起こさない（`true`）。起こした reviewer run がまだ
    /// 終わっていなければその結果を待つ。終わったのに判定が無い（`done` で終わらなかった・失われて孤児の回収が閉じた）
    /// なら `[review] max_reviewer_retries` までもう一度起こし、超えたら不合格として記録する（`record_design_verdict`）。
    /// run を起こす前に木の上限（`tree_limit_hold_for`）を見て、超えていれば起こさない。待っていなければ `false`。
    pub(super) fn design_review_hold(&mut self, task: &Task) -> Result<bool, DispatchError> {
        let events = self.store.events_for(task.id)?;
        let Some((seq, request)) = pending_design_review(&events) else {
            return Ok(false);
        };
        if design_review_in_flight(&events, seq).is_some() {
            return Ok(true);
        }
        let runs = design_review_runs(&events, seq);
        if let Some(last) = runs.last()
            && runs.len() > self.config.max_reviewer_retries as usize
            && let Event::DesignReviewRequested {
                plan_sha256, plan, ..
            } = request
        {
            let planner_run = planner_run_before(&events, seq).unwrap_or(last).to_string();
            let why = format!(
                "設計 review の run が {} 回とも判定を書かずに終わった（最後の run {last}）",
                runs.len()
            );
            self.record_design_verdict(task, &planner_run, plan_sha256, plan, last, Err(why))?;
            return Ok(true);
        }
        // 付記（二度目の final review の差し戻しへの方針）C1: 設計 review の run も木の run・費用の上限に掛ける。判定と
        // `kind: limit` の決定の要求（木に 1 件）は `dispatch_one` と同じ `tree_limit_hold_for`。超えていれば run を
        // 起こさず待つ（人が上限を上げれば次の tick で起きる）。
        if self.tree_limit_hold_for(task, task_core::NextRun::Worker)? {
            return Ok(true);
        }
        let Event::DesignReviewRequested {
            plan,
            risk,
            policy_sha256,
            ..
        } = request
        else {
            return Ok(true);
        };
        // ADR 2026-11-17-boundary-change-risk-review D4: 判定に使った方針と、その repo の base の版の owner 地図の行。tick は
        // base の入力（DB と作業場所）だけを決め、target の解決・方針・owner 地図の git は run の非同期部分が adapter の前に読む
        // （ADR 2026-12-13-tick-git-nfs-stall §26 付記 design-policy。読めなければ今までどおり方針は `None`、行は空）。
        let bases = write_paths_by_repo(plan, &primary_repo(task)).into_iter();
        let bases: Vec<_> = bases
            .filter_map(|(n, paths)| Some((self.repo_review_base(task, &n).ok()?, paths)))
            .collect();
        let (brief, summary) = (plan.design_brief.clone(), plan_summary(plan));
        let (risk, sha) = (risk.clone(), policy_sha256.clone());
        let review = move || {
            let bases = bases
                .into_iter()
                .filter_map(|(b, paths)| Some((b.resolve().ok()?, paths)));
            let (review_policy, owner_rows) =
                requested_policy(bases, sha.as_deref(), &risk.reasons);
            task_worker::ReviewRequest {
                design: Some(Box::new(DesignReviewRequest {
                    brief,
                    plan_summary: summary,
                    risk,
                    review_policy,
                    owner_rows,
                })),
                ..Default::default()
            }
        };
        self.start_side_review(task, review, SideReviewKind::Design)?;
        Ok(true)
    }

    /// `abort_stale_runs` 用: `run_id` がこの task の待っている side review の走っている run なら `true`。side review の
    /// run は task の status を変えずに走り lease を持たないので、lease の有無だけで止めない。設計 review（待っている
    /// `DesignReviewRequested` の、まだ終わっていない reviewer run）と、親の途中評価（最終の記録の無い判断の最後の試行の
    /// run で `WorkerFinished` が無い。`review::parent_evaluation::in_flight`）を見る。判定は events だけで決まる。
    pub(super) fn holds_side_review(
        &self,
        task: &Task,
        run_id: &str,
    ) -> Result<bool, DispatchError> {
        let events = self.store.events_for(task.id)?;
        Ok(pending_design_review(&events)
            .is_some_and(|(seq, _)| design_review_in_flight(&events, seq) == Some(run_id))
            || pe::in_flight(&events, run_id))
    }

    /// 共通の起動口（ADR 2026-11-22-parent-checkpoint-evaluator D2.3）: `pick_reviewer` で reviewer を選び、
    /// `run_reviewer_inner` と同じ形の reviewer run を起こす（新しい run 種別は作らない）。文脈は `review`（呼び出し側が
    /// 組む `ReviewRequest` の節。設計 review は `design` だけ）で、task の review の文脈（summary・evidence・criteria）は
    /// 渡さない。`review` は run の非同期部分が adapter を起こす前に blocking の thread で呼ぶ（git を読む文脈も tick を
    /// 止めない。ADR 2026-12-13-tick-git-nfs-stall §26 付記 design-policy）。run は `running` に task の run として入る（並列度・cancel・同じ task の二重 dispatch の抑止）。終わりは
    /// `kind` を持つ `Completion::SideReview` で [`Self::on_side_review_finished`] に届く。起こした run の id を返し、task の
    /// dir が無い・案件の行が無い（ADR 2026-11-21-strategy-evidence-contract 付記 2026-12-05）・reviewer を選べない（routing・
    /// admission・quota・予算）ときは `None`（何も書かない）。
    pub(crate) fn start_side_review(
        &mut self,
        task: &Task,
        review: impl FnOnce() -> task_worker::ReviewRequest + Send + 'static,
        kind: SideReviewKind,
    ) -> Result<Option<String>, DispatchError> {
        let label = kind.label();
        // ADR 2026-11-21-ancestor-objective-in-prompts D3: 対象 task の祖先の目的と受入条件の全文（final review と同じ列）。
        // ADR 2026-11-21-strategy-evidence-contract D5.3 と付記 2026-12-05: 案件の行が無ければ events・予算の watch・
        // `pick_reviewer` より前に `None` で返る（`task_lineage` が warn する。何も書かない）。設計 review は待ちのまま次の
        // dispatch で、親の途中評価は試行を数えずに次の tick で再び試される。案件の行を読む store の失敗は `Err`。
        let Some((dir, lineage)) = self.task_dir(task).zip(task_lineage(&self.store, task)?) else {
            tracing::warn!(task_id = %task.id, kind = label, "side review deferred: the task directory is unknown or the task's project row is missing");
            return Ok(None);
        };
        // `pick_reviewer` の対象の run（progress の宛先と reviewer の sink）は task の最後の planner run。
        let events = self.store.events_for(task.id)?;
        let subject = planner_run_before(&events, u64::MAX).unwrap_or_default();
        // 付記 C2: final review と同じ task 木の token 予算の watch（`run_watch`）を run と sink に付ける。読めなければ
        // run を起こさず次の tick でやり直す（`?`。C1 の判定と同じ扱い）。
        let watch = token_budget::run_watch(self.store.as_ref(), task, None)?;
        let Some(reviewer) = self.pick_reviewer(task, subject, Ok(watch)) else {
            tracing::debug!(task_id = %task.id, kind = label, "side review deferred (no admissible reviewer route)");
            return Ok(None);
        };
        let run = reviewer.run;
        let run_id = run.run_id.clone();
        let source = reviewer.pick.candidate.source.clone();
        let account = reviewer.pick.account.to_string();
        let model = reviewer.pick.candidate.model.to_string();
        self.store.append_event(
            task.id,
            &Event::WorkerStarted {
                run_id: run_id.clone(),
                adapter: run.adapter.id().to_string(),
                model: model.clone(),
                provider: Some(source.to_string()),
                account: Some(account.clone()),
                role: Some(RunRole::Reviewer),
                task_role: None,
            },
        )?;
        let seq = self
            .store
            .runs_for_task(task.id)
            .map(|rs| {
                rs.iter()
                    .filter(|r| r.role == task_core::RunIndexRole::Reviewer)
                    .count() as u32
                    + 1
            })
            .unwrap_or(1);
        let indexed = self.store.run_index_start(task_core::RunRow {
            run_id: run_id.clone(),
            task_id: task.id.to_string(),
            work_unit_id: None,
            role: task_core::RunIndexRole::Reviewer,
            seq,
            status: task_core::RunIndexStatus::Running,
            adapter: Some(run.adapter.id().to_string()),
            model: Some(model),
            account: Some(account.clone()),
            session_id: None,
            checkpoint: None,
            usage: None,
            metrics: None,
            started_at: rfc3339(OffsetDateTime::now_utc()),
            finished_at: None,
        });
        match indexed {
            Ok(()) => {
                if let Err(e) = self.record_route_selection(
                    task.id,
                    Some(&run_id),
                    &reviewer.route_input,
                    &Ok(reviewer.pick.clone()),
                    &reviewer.trace,
                ) {
                    tracing::warn!(task_id = %task.id, %run_id, kind = label, error = %e, "failed to record the side reviewer route selection");
                }
            }
            Err(e) => {
                tracing::warn!(task_id = %task.id, %run_id, kind = label, error = %e, "failed to record the side review run start in the runs index");
            }
        }
        self.quota_begin(Some(&account), reviewer.account_adapter, &run_id);
        let artifacts_dir = self.artifacts_dir(task, &dir);
        let target = task.clone();
        let (task_id, end_run_id, provider) = (task.id, run_id.clone(), source.to_string());
        let tx = self.coord.completion_sender();
        let handle = tokio::spawn(async move {
            let result =
                run_side_reviewer(&target, &dir, &artifacts_dir, review, label, lineage, run).await;
            let _ = tx.send(Completion::SideReview(Box::new(SideReviewEnd {
                task_id,
                run_id: end_run_id,
                provider,
                kind,
                result,
            })));
        });
        self.supervisor.register_run(
            RunKey {
                task: task.id,
                work_unit: None,
            },
            RunEntry {
                run_id: run_id.clone(),
                provider: source.to_string(),
                handle,
                since: OffsetDateTime::now_utc(),
                cluster: None,
                account: Some(account),
                account_adapter: reviewer.account_adapter,
                container: None,
                cos: false,
                route: Some((source, reviewer.pick.account)),
            },
        );
        Ok(Some(run_id))
    }

    /// side review の run の終わり。`WorkerFinished`（role reviewer）・quota・runs 索引を記録し、`review.json` の扱いは
    /// 完了の種類で振り分ける（設計 review は `design_verdict::settle_design_review`: `design` → `DesignReviewed` →
    /// 採用 / replan / `PlanGate`）。task の final review の判定（`on_review_finished`・`review_verdict`）には流さない。
    pub(super) fn on_side_review_finished(
        &mut self,
        end: SideReviewEnd,
    ) -> Result<(), DispatchError> {
        let (task_id, run_id, kind) = (end.task_id, end.run_id, end.kind);
        let (account, account_adapter, since) = self
            .take_running_by_run_id(&run_id)
            .map(|e| (e.account, e.account_adapter, Some(e.since)))
            .unwrap_or((None, None, None));
        let (run_end, outcome, usage) = run_end_of(&end.result, kind.label());
        // ADR 2026-11-24-planner-supply-failure-cooldown D4: 供給側の失敗は worker・planner の run と同じ関数で account か
        // source を cooldown にし、`end` を `HarnessError{Supply}` にして判定（設計 review・親の途中評価）に流さない。
        // 起こし直しは判定の無い side review を次の dispatch が起こす既存の経路（cooldown の account は admission が外す）。
        let e = end.result.as_ref().err();
        let supply = e.and_then(|e| provider_failure_reason(e).zip(provider_failure_outcome(e)));
        let cooldown = supply.as_ref().and_then(|(reason, outcome)| {
            let account = (account.as_deref(), account_adapter);
            record_supply_failure(self, account, &end.provider, reason, outcome)
        });
        let run_end = supply.as_ref().map(|_| SUPPLY_FAILED_END).or(run_end);
        let model = self.started_model_of(task_id, &run_id);
        let quota = self.routing.settle_quota(
            &self.store,
            task_id,
            &run_id,
            None,
            account.as_deref().zip(account_adapter),
            end.provider.to_string(),
            &model,
            usage.as_ref(),
        );
        let metrics = since.map(|since| task_core::RunMetrics {
            wall_ms: wall_ms_since(since),
            retries: 0,
            ..Default::default()
        });
        tracing::info!(%task_id, %run_id, kind = kind.label(), %outcome, "side review run finished (the verdict is read by its kind, not by the final review)");
        let role = Some(RunRole::Reviewer);
        let finished = run_end_record(&run_id, outcome, usage, role, metrics, run_end);
        for ev in [&finished, &quota].into_iter().chain(&cooldown) {
            self.store.append_event(task_id, ev)?;
        }
        let status = run_end
            .map(task_core::RunIndexStatus::from_run_end)
            .unwrap_or(task_core::RunIndexStatus::HarnessError);
        if let Err(e) = self.store.run_index_finish(
            &run_id,
            status,
            None,
            usage,
            metrics,
            OffsetDateTime::now_utc(),
        ) {
            tracing::warn!(%task_id, %run_id, kind = kind.label(), error = %e, "failed to finish the runs index row for the side review run");
        }
        if supply.is_some() {
            return Ok(());
        }
        match kind {
            SideReviewKind::Design => self.settle_design_review(task_id, &run_id, &end.result),
            SideReviewKind::ParentEvaluation(s) => {
                pe::settle(self, task_id, &run_id, s, &end.result)
            }
        }
    }
}

/// `run_reviewer_inner` と同じ形で reviewer の adapter を起こす（合成の `Review` task・対象 task の dir・成果物 dir・
/// run 専用の `TMPDIR`）。文脈は起動口に渡された `ReviewRequest` の節だけで、adapter の前に blocking の thread で組む
/// （設計 review の方針・owner 地図の git。§26 付記 design-policy）。前の `review.json` は消してから起こす。
/// `label` は progress の文に入る run の名前（[`SideReviewKind`]）。
async fn run_side_reviewer(
    task: &Task,
    workspace_dir: &Path,
    artifacts_dir: &Path,
    review: impl FnOnce() -> task_worker::ReviewRequest + Send + 'static,
    label: &str,
    lineage: task_worker::protocol::TaskLineageContext,
    run: crate::review::ReviewerRun,
) -> Result<RunOutcome, AdapterError> {
    let review = tokio::task::spawn_blocking(review)
        .await
        .map_err(|e| AdapterError::Other(format!("{label} の文脈を組めない: {e}")))?;
    let _ = std::fs::remove_file(artifacts_dir.join(crate::review::REVIEW_FILE_NAME));
    let mut review_task = crate::review::synthetic_review_task(task, &run.run_id, &run.hint);
    if let Some(node) = &run.node {
        review_task.assignee = Some(node.id.clone());
    }
    let req = RunRequest {
        llm_route: Some(run.llm_route.clone()),
        cargo_target_dir: run.cargo_target_dir.clone(),
        protocol: task_worker::PROTOCOL_VERSION,
        task: review_task,
        workspace: workspace_dir.to_path_buf(),
        work_dir: None,
        artifacts_dir: artifacts_dir.to_path_buf(),
        context: RunContext {
            node: run.node.clone(),
            profile: run.profile.clone(),
            skills: run.skills.clone(),
            review: Some(review),
            subject_genre: run.subject_genre.clone(),
            session: run.session.handle.clone(),
            session_diff: run.session.diff.clone(),
            // ADR 2026-11-21-ancestor-objective-in-prompts D3: 対象 task の祖先の目的と受入条件の全文。
            lineage,
            ..RunContext::default()
        },
    };
    let (adapter, _run_tmp) =
        crate::review::with_run_tmpdir(&run.adapter, workspace_dir, &run.run_id);
    run.sink
        .progress(&format!("{label} started (adapter={})", adapter.id()));
    // 付記 C3・C4: final review と同じ watch の処理。予算で止めた run（`BudgetExhausted{Tokens}`）は `done` で終わらない
    // run として種類の判定（設計 review は `settle_design_review`）が次の dispatch の起こし直しに回す（予算が尽きた後の
    // run は adapter を起こさない）。
    crate::review::run_within_token_budget(&adapter, req, &run).await
}

/// task の先頭の repo の名前（worker の cwd。案件の repo の無い task は `""`）。
fn primary_repo(task: &Task) -> String {
    task.repos
        .first()
        .map(|r| r.name.clone())
        .unwrap_or_default()
}

/// ADR 2026-11-09-planner-turn-limit-and-comment-interrupt D1: planner run の終わり方のうち、`artifacts/execution-plan.json`
/// を検証（と設計 review）にかけるもの。完了と turn の上限（claude-code の `--max-turns` は turn を終えてから止まるので、
/// file の書き込みは途中で切れない）。壁時計・context・token の上限、yield・質問・error は不正な試行のまま。
pub(super) fn plan_file_checked(result: &Result<RunOutcome, AdapterError>) -> bool {
    matches!(
        result,
        Ok(RunOutcome {
            terminal: Terminal::Done { .. }
                | Terminal::BudgetExhausted {
                    kind: task_core::BudgetKind::Turns,
                    ..
                },
            ..
        })
    )
}

/// planner run と side review の run の終わり方（`RunEnd`・`WorkerFinished.outcome` の文・usage）。どちらの run も
/// 続き（continuation）にも job の待ちにもならないので、yield と job の待ち（ADR-0090）は不正な試行として扱う。
/// `role` は文に入る run の名前（`planner` など）。
pub(super) fn run_end_of(
    result: &Result<RunOutcome, AdapterError>,
    role: &str,
) -> (Option<task_core::RunEnd>, String, Option<task_core::Usage>) {
    use task_core::RunEnd;
    let Ok(RunOutcome { terminal, .. }) = result else {
        let e = result
            .as_ref()
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        return (None, format!("infra error: {e}"), None);
    };
    match terminal {
        Terminal::Done { summary, usage, .. } => {
            (Some(RunEnd::Completed), format!("done: {summary}"), *usage)
        }
        Terminal::Question { text, .. } => {
            (Some(RunEnd::Question), format!("question: {text}"), None)
        }
        Terminal::Error {
            message, retryable, ..
        } => (
            Some(RunEnd::Failed {
                retryable: *retryable,
            }),
            format!("error(retryable={retryable}): {message}"),
            None,
        ),
        Terminal::Yielded { usage, .. } => (
            Some(RunEnd::Yielded),
            format!("yielded ({role} runs are not continued; treated as an invalid attempt)"),
            *usage,
        ),
        Terminal::Waiting { usage, .. } => (
            Some(RunEnd::Failed { retryable: true }),
            format!(
                "error(retryable=true): {role} runs cannot wait for cluster jobs; treated as an invalid attempt"
            ),
            *usage,
        ),
        Terminal::BudgetExhausted {
            kind,
            message,
            usage,
        } => (
            Some(RunEnd::BudgetExhausted { kind: *kind }),
            format!("budget_exhausted({kind:?}): {message}"),
            *usage,
        ),
    }
}
