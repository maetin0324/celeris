//! worker run の終了処理（`finish_worker_result_with` と finalise の失敗の後始末）。同じ transaction の組と `release_quota_if_tracked` はそのまま。ADR-0082 の L3。

use super::clock::{git_wait_here, repair_git_limits};
use super::*;
use crate::integration::MadeCommits;
use crate::repair_finish::{self, FinishJob, RepairFacts, RepairJob, Stage};
use crate::run_settlement::FinishedRun;
use crate::wu_finish_git::{self, AfterRecordJob, CommitJob, write_set::WriteSetJob};
use crate::{run_settlement, sessions};
// 本番の build の `write_run_end` はこの glob の `task_ops::decision::hold::write_run_end`。試験の build だけ、下の同じ名前の関数
// （hook つき）が glob を隠す（`finish_worker_result_with` の行を増やさない。repo health の `size.responsibility-growth` の関数の行）。
use task_ops::decision::hold::*;

/// ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D8: atomic の run の決定の要求の結果（`found`。
/// `Dispatcher::worker_decisions`）と task の retry の数え（`attempts`・`budget.max_retries`）を
/// `run_settlement::settle_task_run_decisions` に渡し、その trigger と outcome の文を返す（判断はそちら。ここは値を詰めるだけ）。
fn atomic_decisions(
    task: &Task,
    found: Option<&WorkerDecisions>,
    trigger: Trigger,
    outcome: String,
) -> (Trigger, String) {
    let held = found.filter(|f| f.self_hold).map(|f| f.count);
    let returned = found.map_or(&[][..], |f| &f.returned[..]);
    let retries = (task.attempts, task.budget.max_retries);
    run_settlement::settle_task_run_decisions(held, returned, retries, trigger, outcome)
}

/// 試験専用の hook の置き場（key の unit を読んだ直後に 1 回だけ呼ぶ処理）。[`run_keyed_hook`] が取り出す。
#[cfg(test)]
pub(super) type KeyedHook = std::cell::RefCell<Option<(String, Box<dyn FnOnce()>)>>;

#[cfg(test)]
thread_local! {
    /// 試験専用の hook（ADR-0079 付記〈2026-12-10〉3. の表の 14〈run の終わり〉の競合の再現。
    /// `tests/tree_decisions/needed_before_hold_settle_race.rs`）。`finish_worker_result_with` が run の終わりの 2 つの形を外で読んだ
    /// 行から組み（WU の commit を含む）、run の終わりの書き込み（`write_run_end`）の transaction を開く直前、
    /// `integration_repair_exhaustion`・`replan_exhausted_ask`・依存の昇格より前に、書く unit の key が置いた key と同じなら 1 回だけ
    /// 呼ぶ。別の thread（API）が外の読みと書き込みの間に決定を commit する形を、sleep・壁時計に頼らずに作る。hook の中で store に
    /// 書いてよい（store の lock を持たずに呼ぶ）。
    pub(super) static AFTER_RUN_END_HOLD_READ: KeyedHook = const { std::cell::RefCell::new(None) };
}

/// `hook` に置いた処理の key が `key` なら、取り出して 1 回だけ呼ぶ（違えば残す）。
#[cfg(test)]
pub(super) fn run_keyed_hook(hook: &'static std::thread::LocalKey<KeyedHook>, key: &str) {
    let taken = hook.with(|h| {
        let mut h = h.borrow_mut();
        if h.as_ref().is_some_and(|(k, _)| k == key) {
            h.take()
        } else {
            None
        }
    });
    if let Some((_, f)) = taken {
        f();
    }
}

/// 試験の build だけの `write_run_end`: [`AFTER_RUN_END_HOLD_READ`] を呼んでから `task_ops::decision::hold::write_run_end` で書く。
/// 書く形と判定は変えない（本番の build は glob の `task_ops::decision::hold::write_run_end` を直接呼ぶ）。
#[cfg(test)]
fn write_run_end(
    store: &SqliteStore,
    node_id: TaskId,
    forms: RunEndForms,
) -> Result<bool, StoreError> {
    run_keyed_hook(&AFTER_RUN_END_HOLD_READ, &forms.free.0.key);
    task_ops::decision::hold::write_run_end(store, node_id, forms)
}

/// ADR-0072 D15: Task の完了。`ReviewSubject.summary` は WU ごとの最終 checkpoint の `completed` を key ごとに 1 段落ずつ並べた決定的な
/// 要約にする（evidence はこの最後の run のものを残す）。checkpoint が無い WU は「完了」とだけ書く。`this` はこの run の checkpoint
/// （無ければ `summary`）。
fn plan_complete_summary(
    store: &SqliteStore,
    (units, wu): (&[task_core::WorkUnitRow], &task_core::WorkUnitRow),
    this: Option<&task_core::Checkpoint>,
    summary: &str,
) -> String {
    let mut paragraphs = Vec::new();
    for u in units {
        if u.id == wu.id {
            continue;
        }
        if !u.status.is_active() || u.status != task_core::WorkUnitStatus::Done {
            continue;
        }
        let completed = u
            .last_run_id
            .as_deref()
            .and_then(|rid| store.run_index_get(rid).ok().flatten())
            .and_then(|r| r.checkpoint)
            .map(|cp| cp.completed.join("; "))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "完了".to_string());
        paragraphs.push(format!("{}: {}", u.spec.title, completed));
    }
    let this_completed = this
        .map(|cp| cp.completed.join("; "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| summary.to_string());
    paragraphs.push(format!("{}: {}", wu.spec.title, this_completed));
    paragraphs.join("\n")
}

/// ADR 2026-12-13-tick-git-nfs-stall §27: 巻き戻し待ちの印を残した確定の段。巻き戻しの worker を起こし、答えの後に同じ run の終わりを
/// 送り直す（`Completion::RepairRollback`）。
fn rollback_later(d: &mut Dispatcher, r: FinishedRun<WorkUnitCheckFailure>, job: RollbackJob) {
    let (tx, wait_here) = (d.coord.completion_sender(), git_wait_here(d));
    tracing::info!(task_id = %r.task_id, run_id = %r.run_id, "integration repair exhausted; rolling the worktree back off the tick before recording it");
    let send = move |r| drop(tx.send(Completion::Resume(r)));
    let waiting = repair_finish::wait_reader(d.store.clone(), r.task_id, r.run_id.clone());
    d.coord
        .processes_mut()
        .repair_finish()
        .start_rollback(job, (r, waiting), send, wait_here);
}

type RollbackJob = (RepairJob, Option<task_core::Checkpoint>);

/// ADR 2026-12-13-tick-git-nfs-stall §30: WU の完了の commit の答え（止めない形に積む `WorkUnitCommitted` と、止めたら取り消す基点）。
/// 答えが無ければ commit の worker の仕事と送り直す結果を内側の `Err` で返す（試験の既定〈`git_wait_here`〉はその場で commit する。
/// done の run は結果を持つ）。送り直しの確定が done にしなかった run の commit（答えか控えの基点から）は、記録の後の worker が取り消す。
type CommitStep = Result<(Vec<Event>, MadeCommits), (CommitJob, RunOutcome)>;

fn commit_step(
    d: &mut Dispatcher,
    task: &Task,
    settled: &mut run_settlement::WorkUnitSettlement,
    (run_id, rerun): (&str, Option<&RunOutcome>),
) -> Result<CommitStep, DispatchError> {
    let answer = d.coord.processes_mut().repair_finish().take_commit(run_id);
    let decision = (settled.decision.as_mut())
        .filter(|x| x.updated.phase.is_some() && x.reason == "completed");
    let Some(wu) = decision.map(|x| &mut x.updated) else {
        let undo = answer.map(|a| a.before).unwrap_or_default();
        undo_commits(d, task.id, run_id, undo, commit_record(d, task, run_id));
        return Ok(Ok((Vec::new(), Vec::new())));
    };
    let answer = match answer {
        Some(answer) => answer,
        None => {
            let trees = d.work_unit_trees(task, wu)?;
            let (Some(dir), true) = (d.task_dir(task), trees.iter().any(|(t, _)| t.is_dir()))
            else {
                return Ok(Ok((Vec::new(), Vec::new())));
            };
            let message = crate::integration::commit_message(&wu.key, &wu.spec.title);
            let record = wu_finish_git::record_path(&dir, run_id);
            let job = CommitJob {
                trees,
                message,
                record,
            };
            match rerun.filter(|_| !git_wait_here(d)) {
                Some(outcome) => return Ok(Err((job, outcome.clone()))),
                None => job.run(),
            }
        }
    };
    Ok(Ok(answer.apply(wu)))
}

/// §30: commit を待つ確定の段。何も書かずに commit の worker を起こし（run は `repair_finish` の表の段 `Commit` として手元にある）、
/// 答えの後に同じ run の終わりを送り直す（`Completion::Resume`）。`carried` の repair の読みの答えは送り直しの確定に返す。
fn commit_later(
    d: &mut Dispatcher,
    r: FinishedRun<WorkUnitCheckFailure>,
    carried: (CommitJob, Option<RepairFacts>),
) {
    let tx = d.coord.completion_sender();
    tracing::info!(task_id = %r.task_id, run_id = %r.run_id, "work unit done; committing its worktree off the tick before recording it");
    let send = move |r| drop(tx.send(Completion::Resume(r)));
    d.coord
        .processes_mut()
        .repair_finish()
        .start_commit(carried, r, send);
}

/// §30: run の終わりの記録の後の git（止めた commit の取り消し・write-set の読みと書き込み・commit の控えの削除）を worker に渡す。
/// `(wu, completed, undo)` は write-set を採る WU の行（自動 commit の後）と、done になったか（commit を採ったか）、取り消す commit の基点。
fn after_record(
    d: &mut Dispatcher,
    task: &Task,
    run_id: &str,
    (wu, completed, undo): (Option<task_core::WorkUnitRow>, bool, MadeCommits),
) {
    let bases = d.coord.take_run_write_bases(run_id);
    let workspaces = d.task_workspaces_for(task);
    // 開始 HEAD が無いときだけ、手元に Git worktree があるか（`unavailable` の理由）を見る。
    let has_local_site = bases.is_none()
        && (workspaces.as_ref())
            .is_some_and(|ws| !crate::run_prepare::git_sites(task, ws).is_empty());
    let work_unit = (wu.clone())
        .filter(|w| completed && w.phase.is_some())
        .zip(workspaces);
    let (task_c, work_unit_id) = (task.clone(), wu.map(|w| w.id));
    let write_sets = WriteSetJob {
        task: task_c,
        work_unit_id,
        bases,
        has_local_site,
        work_unit,
    };
    let record = commit_record(d, task, run_id);
    let (write_sets, run_id) = (Some(write_sets), run_id.to_string());
    let job = AfterRecordJob {
        task_id: task.id,
        run_id,
        undo,
        keep: completed,
        write_sets,
        record,
    };
    start_after_record(d, job);
}

/// §30: run `run_id` の commit の前の HEAD の控え（`wu_finish_git::record_path`。task dir が無ければ `None`）。
fn commit_record(d: &Dispatcher, task: &Task, run_id: &str) -> Option<std::path::PathBuf> {
    d.task_dir(task)
        .map(|dir| wu_finish_git::record_path(&dir, run_id))
}

/// §30: `undo` の基点（控え `record` があれば控えの基点）から 1 つ進んだ commit を記録の後の worker で取り消し、控えを消す（どちらも
/// 無ければ何もしない）。`label` は log の run id。
pub(super) fn undo_commits(
    d: &mut Dispatcher,
    task_id: TaskId,
    label: &str,
    undo: MadeCommits,
    record: Option<std::path::PathBuf>,
) {
    let record = record.filter(|r| r.exists());
    if undo.is_empty() && record.is_none() {
        return;
    }
    let run_id = label.to_string();
    let job = AfterRecordJob {
        task_id,
        run_id,
        undo,
        record,
        ..Default::default()
    };
    start_after_record(d, job);
}

fn start_after_record(d: &mut Dispatcher, job: AfterRecordJob) {
    let (store, wait_here) = (d.store.clone(), git_wait_here(d));
    d.coord
        .processes_mut()
        .wu_finish_git()
        .start(job, store, wait_here);
}

/// §27・§30: 巻き戻しまたは commit の答えの後に送り直された run の終わりを確定する（`Completion::Resume`）。待つ前の確定の段と同じ入力で
/// `finish_worker_result_with` を呼ぶ。待つ間に lease が外れた・WU が遷移した run は古い結果として捨て（`on_worker_finished` と同じ）、
/// 答えを外し、作った commit を取り消して控えを消す。確定に失敗しても残りの完了の処理は続ける（`drain_completions`）。
pub(super) fn finish_resumed(d: &mut Dispatcher, r: FinishedRun<WorkUnitCheckFailure>) {
    let (task_id, run_id) = (r.task_id, r.run_id.clone());
    if let Err(e) = finish_resumed_run(d, r) {
        d.record_finalisation_failure(task_id, &run_id, &e);
    }
    d.record_routing_outcomes(task_id);
}

fn finish_resumed_run(
    d: &mut Dispatcher,
    r: FinishedRun<WorkUnitCheckFailure>,
) -> Result<(), DispatchError> {
    let task = d.store.get(r.task_id)?;
    let record = task.as_ref().and_then(|t| commit_record(d, t, &r.run_id));
    let wu = match &task {
        Some(t) if d.run_holds_lease(t, &r.run_id)? => {
            task_core::WorkUnitRow::running(d.store.work_units_for(t.id)?, &r.run_id)
        }
        _ => None,
    };
    let (Some(task), Some(wu)) = (task, wu) else {
        tracing::warn!(task_id = %r.task_id, run_id = %r.run_id, "stale worker result discarded after the off-tick rollback or commit");
        let made = d.coord.processes_mut().repair_finish().forget(&r.run_id);
        let undo = made.map(|a| a.before).unwrap_or_default();
        undo_commits(d, r.task_id, &r.run_id, undo, record);
        let (account, adapter) = (r.account.0.as_deref(), r.account.1);
        d.release_quota_if_tracked(&r.run_id, account, adapter, &r.provider, r.task_id);
        return Ok(());
    };
    d.finish_worker_result_with(task, Some(wu), r)
}

impl Dispatcher {
    /// ADR 2026-12-13-tick-git-nfs-stall §22: 統合の repair の WU の run の完了処理が読む作業場所（repair の前と取り込む先の commit）を
    /// store から決め（git は使わない）、`stage` の読みの答えを待つなら `Some`（呼び元が完了を送り直す worker を起こして返る）。
    /// repair の WU でない・予定の記録が無い・手元の worktree が無い・答えが揃っていれば `None`（確定へ進む。作業場所が無ければ
    /// 結果は信じず、打ち切りは人の確認）。§27: この run の巻き戻し待ちの印があれば（daemon の入れ替えの後の孤児の回収）、読まずに
    /// 印の答えを置いて `None`（確定の段がそこから巻き戻しを待つ）。
    pub(super) fn repair_wait(
        &mut self,
        task: &Task,
        wu: &task_core::WorkUnitRow,
        run_id: &str,
        stage: Stage,
    ) -> Result<Option<FinishJob>, DispatchError> {
        if !task_core::is_integration_repair_unit(wu.kind, &wu.spec.title) {
            return Ok(None);
        }
        let (events, wait_here) = (self.store.events_for(task.id)?, git_wait_here(self));
        let Some((repo_id, target, before, _)) = repair_finish::scheduled(&events, &wu.id) else {
            return Ok(None);
        };
        let Some(name) = task.repos.iter().find(|r| r.repo_id == repo_id) else {
            return Ok(None);
        };
        let (ws, limits) = (self.task_workspaces_for(task), repair_git_limits(self));
        let Some(job) = RepairJob::in_workspace(ws, &name.name, (before, target), limits) else {
            return Ok(None);
        };
        let pending = repair_finish::pending_rollback(&events, &wu.id, run_id);
        let finish = self.coord.processes_mut().repair_finish();
        Ok(finish.needs_wait(run_id, task.id, stage, job, (wait_here, pending)))
    }

    pub(super) fn on_worker_finished(
        &mut self,
        task_id: TaskId,
        run_id: String,
        provider: ProviderId,
        result: Result<RunOutcome, AdapterError>,
    ) -> Result<(), DispatchError> {
        let task = self.store.get(task_id)?;
        let lease_matches = match &task {
            Some(task) => self.run_holds_lease(task, &run_id)?,
            None => false,
        };
        // ADR-0072 D6（Phase E2）: 計画のある Task で、この run が `running` の WorkUnit のものなら
        // `Some`（`last_run_id` が一致するもの。無ければ暗黙の WorkUnit = 従来どおり `None`）。
        let current_wu = match lease_matches {
            true => task_core::WorkUnitRow::running(self.store.work_units_for(task_id)?, &run_id),
            false => None,
        };
        // ADR 2026-12-13-tick-git-nfs-stall §22: 統合の repair の WU の run は、作業ツリーの事実を tick の外の worker が読み終えるまで
        // 確定しない（run は手元の表に残し、何も書かない）。worker は答えを置いた後にこの完了を送り直す。§28 付記 design-policy:
        // planner の run も、採用前の判定が使う review 方針を同じ worker が読み終えるまで確定しない。
        let finish_job = match (&task, &current_wu) {
            (Some(task), Some(wu)) => self.repair_wait(task, wu, &run_id, Stage::RunEnd)?,
            (Some(task), None) if lease_matches => {
                self.planner_policy_wait(task, &run_id, &result)?
            }
            _ => None,
        };
        if let Some(job) = finish_job {
            let (tx, rid) = (self.coord.completion_sender(), run_id.clone());
            let resend: Box<dyn FnOnce() + Send> = Box::new(move || {
                let _ = tx.send(Completion::Worker {
                    task_id,
                    run_id: rid,
                    provider,
                    result,
                });
            });
            let finish = self.coord.processes_mut().repair_finish();
            finish.start(&run_id, task_id, Stage::RunEnd, job, Some(resend));
            return Ok(());
        }
        // §27: 巻き戻し待ちの印からやり直す run（daemon の入れ替えの後）は、検査の不合格で決まった打ち切りを `result.json` から作り直す。
        let finish = self.coord.processes_mut().repair_finish();
        let result = finish.restarted(&run_id, result);
        // ADR-0024 D2/D4: プールで選んだアカウント（無ければ `None`）。失敗の cooldown をプロバイダかアカウントか
        // どちらに向けるかを後で決める。
        // ADR-0061（Phase 104）: `since`（dispatch した時刻）も一緒に取り出し、run の wall time を計算する。
        let (account, account_adapter, run_since) = self
            .take_running_by_run_id(&run_id)
            .map(|e| (e.account, e.account_adapter, Some(e.since)))
            .unwrap_or((None, None, None));
        let Some(task) = task else {
            tracing::warn!(%task_id, %run_id, "worker finished for unknown task");
            self.release_quota_if_tracked(
                &run_id,
                account.as_deref(),
                account_adapter,
                &provider,
                task_id,
            );
            return Ok(());
        };
        if !lease_matches {
            // ADR-0002 D9 / ADR-0005 D4: リース回収済み・cancel 済みの古い結果は捨てる。
            tracing::warn!(%task_id, %run_id, status = ?task.status, "stale worker result discarded");
            self.release_quota_if_tracked(
                &run_id,
                account.as_deref(),
                account_adapter,
                &provider,
                task_id,
            );
            return Ok(());
        }
        // ADR-0072 D14（Phase E3）: task-local な planner run はここで分岐する（Reviewing への遷移・
        // checkpoint の合成など、通常のワーカー/WU の判定は経由しない）。
        if current_wu.is_none() && self.started_as_planner(task_id, &run_id)? {
            return self.on_planner_finished(
                task_id,
                &task,
                run_id,
                run_since,
                provider,
                (account.as_deref(), account_adapter),
                result,
            );
        }
        // ADR-0072 D14/D6・E4 (g): この WU に決定的な `checks`（`Command`）があり、run が
        // `Terminal::Done` で終わったのなら、WU を `done` にする前にそれらを実行する（`review.rs` の
        // Command 実行を再利用）。checks が無い WU・atomic な run はこれまでどおり即座に
        // `finish_worker_result_with` へ進む。
        if let Some(wu) = &current_wu
            && !wu.spec.checks.is_empty()
            && matches!(
                &result,
                Ok(RunOutcome {
                    terminal: Terminal::Done { .. },
                    ..
                })
            )
            && !(task_core::is_integration_repair_unit(wu.kind, &wu.spec.title)
                && !self.coord.processes_mut().repair_finish().trusted(&run_id))
        {
            // ADR-0040 付記（2026-10-04、WU 検査の引き継ぎ）D1: draining の旧 instance は run の終わりで手を離す。
            if !self.coord.accepting_new_work()
                && self.hand_off_work_unit_checks(
                    &task,
                    wu,
                    &run_id,
                    account.as_deref(),
                    account_adapter,
                    &provider,
                    &result,
                )?
            {
                return Ok(());
            }
            return self.spawn_work_unit_checks(
                task_id,
                run_id,
                wu.clone(),
                account,
                account_adapter,
                run_since,
                provider,
                result,
            );
        }
        let account = (account, account_adapter);
        let r = FinishedRun {
            task_id,
            run_id,
            account,
            run_since,
            provider,
            result,
            check_failure: None,
        };
        self.finish_worker_result_with(task, current_wu, r)
    }

    /// `on_worker_finished`（checks が無い、または atomic な run）と `on_work_unit_checks_finished`
    /// （WU の checks が終わった後）の共通の後段。`task`/`current_wu` は呼び出し側が確定させたもの。
    /// `check_failure` は WU の checks が不合格で `Terminal::Done` を
    /// `Terminal::Error` にすり替えた run だけ `Some`（ADR-0079 付記 R7-5: 記録・outcome の要約・usage）。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_worker_result_with(
        &mut self,
        task: Task,
        current_wu: Option<task_core::WorkUnitRow>,
        r: FinishedRun<WorkUnitCheckFailure>,
    ) -> Result<(), DispatchError> {
        let (task_id, run_id) = (task.id, r.run_id.clone());
        // ADR-0013 D9: 供給側失敗なら種別（ProviderThrottled.reason）を、result を消費する前に取っておく。
        let failure_reason = r.result.as_ref().err().and_then(provider_failure_reason);
        // ADR-0033 D3 / ADR-0034 D2（監査 M-1〜M-3）: 報告の材料も、result を消費する前に取る。
        // `terminal_report` は `Ok(RunOutcome)` の内容（question / worker 自身が返した error）。
        // `adapter_error_text` は `Err(AdapterError)`（アダプタ／供給側の失敗）の表示文字列。
        // どちらも「報告するかどうか」は後で `outcome.next` を見て決める（run の終端ではなくタスクの終端状態）。
        let terminal_report = crate::reports::terminal_report(&r.result);
        let adapter_error_text = r.result.as_ref().err().map(|e| e.to_string());
        let current_wu_id = current_wu.as_ref().map(|w| w.id.clone());
        let rerun = crate::repair_finish::rerun(current_wu.as_ref(), &r.result); // §27: 巻き戻しを待つなら送り直す結果
        // ADR 2026-11-11 dispatcher-state-ownership D3: run の終わり方は `run_settlement::settle` が決める。ここでは
        // events（部をまたぐ質問・連続 requeue 数）・供給側の失敗の分類・cluster job の wait の検証を読んで渡す。
        let cluster_wait_checked = match &r.result {
            Ok(RunOutcome {
                terminal:
                    Terminal::Waiting {
                        request,
                        checkpoint,
                        ..
                    },
                ..
            }) => Some(self.cluster_job_wait_for(
                &task,
                &run_id,
                current_wu_id.as_deref(),
                request,
                checkpoint.clone(),
            )),
            _ => None,
        };
        let supply_failure = r.result.as_ref().err().and_then(provider_failure_outcome);
        let browser_code = r
            .result
            .as_ref()
            .err()
            .and_then(|e| browser_prereq::worker_error_code(&e.to_string()));
        let events_now = self.store.events_for(task_id)?;
        // ADR 2026-11-15-research-adapter-deadline D2: checkpoint から続けられない run は continuation・auto-leaf に乗せない。
        let adapters = self.routing.harness_adapters().map(|(_, a)| a.as_ref());
        let continues = sessions::run_continues_from_checkpoint(adapters, &events_now, &run_id);
        let infra_n = consecutive_infra_requeues(&events_now) + 1;
        let proposal = crate::run_settlement::settle(run_settlement::RunFinishInput {
            result: r.result,
            events: &events_now,
            run_id: &run_id,
            conversation: task_core::is_conversation(&task),
            work_unit: current_wu.is_some(),
            supply_failure,
            browser_prereq: browser_code,
            cluster_wait: cluster_wait_checked,
            max_requeues: self.config.max_requeues,
            infra_retry: (
                infra_n,
                infra_retry_after(infra_n, self.config.max_infra_retries),
            ),
            check_failure: r.check_failure.as_ref().map(|f| (f.usage, f.summary())),
        });
        let misplaced_result = proposal.misplaced;
        let cross_department = proposal.cross_department;
        let check_failure_suffix = proposal.check_failure_suffix;
        let mut subject = ReviewSubject {
            summary: proposal.done_summary,
            evidence: proposal.done_evidence,
        };
        // ADR-0070 D3（Phase 116）: `Trigger::InfraRequeue` を選んだときだけ `Some((n, 待ち時間))`。遷移の後に
        // `RunSupervisor` の infra backoff のバックオフ期限を立てるのに使う。
        let mut infra_requeue = proposal.infra_requeue;
        // ADR 2026-10-08-browser-prod-enablement D2: `BrowserPrereqBlock` と同じトランザクションで残す event。
        let mut browser_prereq_event = proposal.browser_prereq;
        // ADR-0072 D7（Phase E1）: この run の構造化した終わり方（`WorkerFinished.end` に写す）。
        let run_end = proposal.run_end;
        // ADR-0072 D9: `Terminal::Yielded` の生の checkpoint JSON（`result.json` の `yield`）。
        let yield_checkpoint_json = proposal.yield_checkpoint;
        // ADR-0090 D1/D2: `Terminal::Waiting` を検証して組んだクラスタ job の wait（`ClusterJobWaitStarted` にする）。
        let mut cluster_wait = proposal.cluster_wait;
        let (mut trigger, mut outcome_str) = (proposal.trigger, proposal.outcome);
        let (usage, provider_outcome) = (proposal.usage, proposal.provider_outcome);
        // ADR-0072 D7/D8/D9/D11/D18（Phase E1/E2）: 予算切れ・yield の続き（continuation）。
        // checkpoint は常に合成して残す（(b)）。continuation そのものの可否・上限到達の扱いは
        // `[execution]` で決める。無効化・上限到達のときは trigger/outcome_str を従来の形に戻す。
        let mut checkpoint_event: Option<Event> = None;
        // ADR-0072 D5（Phase E2）: `runs` 索引の `finish` に使う（`(g)`。atomic/WU どちらの run にも
        // 書く）。
        let mut checkpoint_for_index: Option<task_core::Checkpoint> = None;
        // ADR-0130 D2: actual write-set を採る WU の行（自動 commit 後）と、done になったか。
        let mut write_set_wu: Option<(task_core::WorkUnitRow, bool, MadeCommits)> = None;
        let mut integration_exhausted_event: Option<Event> = None;
        // ADR 2026-10-22-stalled-auto-replan D1: WU の失敗から起こす自動 replan の記録。
        let mut auto_replan_event: Option<Event> = None;
        // ADR-0079 D7（Phase R3a）: worker が `result.json` の `decisions` で出した決定の要求（記録と止める unit）。
        let mut worker_decisions: Option<WorkerDecisions> = None;
        // ADR-0090 D2: WU を `blocked(cluster_jobs)` にした。
        let mut wu_parked_on_cluster_jobs = false;
        if let Some(wu) = &current_wu {
            // ADR-0072 D6（Phase E2）: WU の run。`end` が無い run の扱いは `run_settlement::work_unit_run_end`。
            let effective_end = run_settlement::work_unit_run_end(run_end);
            let tree = self.config.execution.limits.tree;
            let auto_counts = if tree.enabled && tree.auto_leaf && continues {
                auto_leaf::counts(
                    &self.store.events_for(task_id)?,
                    wu,
                    &run_id,
                    Some(effective_end),
                )
            } else {
                None
            };
            let auto_exceeded = auto_counts
                .as_ref()
                .is_some_and(|counts| counts.exceeded(tree));
            // ADR 2026-12-13-tick-git-nfs-stall §22: tick の外の worker が読んだ作業ツリーの事実（入口が揃うまで確定を待った）。
            let facts = self.coord.processes_mut().repair_finish().take(&run_id);
            let mut checkpoint_opt: Option<task_core::Checkpoint> = None;
            let mut prev_checkpoint_opt: Option<task_core::Checkpoint> = None;
            let mut no_progress_before = 0u32;
            let mut continuations_since_answer = 0u32;
            let mut progress_checkpoints = 0u32;
            if run_settlement::work_unit_saves_checkpoint(
                effective_end,
                self.config.execution.continuation && continues,
                auto_exceeded,
            ) {
                let events_so_far = self.store.events_for(task_id)?;
                // ADR-0074 D1.6（Phase F2b）: v2 の WU は WU の worktree・ブランチ・base で取る。
                let (artifacts_dir, cwd_buf, branch, base) =
                    self.work_unit_checkpoint_site(&task, Some(wu));
                let cwd = cwd_buf.as_deref();
                let activity = tool_activity(&events_so_far, &run_id);
                let mechanical =
                    crate::checkpoint::gather_from(cwd, &branch, base.as_deref(), &activity);
                let worker_checkpoint = worker_checkpoint_input(
                    yield_checkpoint_json.as_ref(),
                    artifacts_dir.as_deref(),
                );
                let checkpoint_end = effective_end
                    .as_checkpoint_end()
                    .unwrap_or(task_core::CheckpointEnd::BudgetExhausted);
                let ctx = task_core::CheckpointContext {
                    task_id: task_id.to_string(),
                    work_unit: Some(wu.key.clone()),
                    run_id: run_id.clone(),
                    run_seq: wu.runs,
                    end: checkpoint_end,
                    created_at: rfc3339(OffsetDateTime::now_utc()),
                };
                let checkpoint = task_core::merge_checkpoint(worker_checkpoint, mechanical, ctx);
                let checkpoint = repair_finish::saved_checkpoint_or(facts.as_ref(), checkpoint); // §27
                prev_checkpoint_opt =
                    task_ops::derive::latest_progress_checkpoint(&events_so_far, Some(&wu.id));
                no_progress_before = no_progress_streak(&events_so_far, Some(&wu.id));
                continuations_since_answer =
                    task_ops::derive::wu_continuations_since_answer(&events_so_far, &wu.id);
                progress_checkpoints = task_ops::derive::progress_checkpoints_since_answer(
                    &events_so_far,
                    Some(&wu.id),
                );
                checkpoint_event = Some(Event::CheckpointSaved {
                    run_id: run_id.clone(),
                    work_unit_id: Some(wu.id.clone()),
                    checkpoint: Box::new(checkpoint.clone()),
                });
                checkpoint_opt = Some(checkpoint);
            }
            checkpoint_for_index = checkpoint_opt.clone();
            // ADR 2026-11-11 dispatcher-state-ownership D3: WU の遷移と task の trigger・outcome の文は
            // `run_settlement::settle_work_unit` が決める（遷移の正本は `execution_scheduler`）。ここでは WU の行・auto-leaf
            // の決定の要求・integration repair の結果の信頼を読んで渡し、提案の副作用を今と同じ順で行う。
            let units = self.store.work_units_for(task_id)?;
            let auto_leaf_request = match auto_counts.as_ref().filter(|c| c.exceeded(tree)) {
                Some(counts) => Some(self.auto_leaf_decision(
                    &task,
                    wu,
                    &run_id,
                    counts,
                    checkpoint_opt.as_ref(),
                )?),
                None => None,
            };
            let integration_repair_trusted =
                task_core::is_integration_repair_unit(wu.kind, &wu.spec.title)
                    .then(|| facts.as_ref().is_some_and(RepairFacts::trusted));
            let mut settled = run_settlement::settle_work_unit(run_settlement::WorkUnitRunInput {
                end: effective_end,
                run_id: &run_id,
                wu,
                units: &units,
                continuation: run_settlement::ContinuationInputs {
                    checkpoint: checkpoint_opt.as_ref(),
                    prev_checkpoint: prev_checkpoint_opt.as_ref(),
                    no_progress_before,
                    continuations_since_answer,
                    progress_checkpoints,
                },
                continuation_enabled: self.config.execution.continuation && continues,
                continuation_hard_limit: self.config.execution.continuation_hard_limit,
                no_progress_limit: self.config.execution.no_progress_limit,
                max_retries: task.budget.max_retries,
                auto_leaf_measured: auto_counts.is_some(),
                auto_leaf_request,
                integration_repair_trusted,
                trigger,
                outcome: outcome_str,
                check_failure_suffix: &check_failure_suffix,
                check_failure_signature: r.check_failure.as_ref().map(|f| f.failure_signature()),
                misplaced: misplaced_result,
            });
            // ADR-0079 D7・ADR 2026-11-21-worker-decisions-fail-closed 付記 2026-11-21: leaf の決定の要求は WU の失敗の処理より
            // 先に読み、`needed_before: self` なら leaf を `blocked(decision)` にして失敗の処理を起こさない。auto-leaf の上限の
            // 決定の要求は同じ記録に入れる。他の unit を指した決定はその unit だけを止め、この run の遷移は変えない。
            let mut found = if settled.records_worker_decisions() {
                self.worker_decisions(&task, Some(wu), &run_id)?
            } else {
                None
            };
            if let Some(f) = found.as_ref().filter(|f| f.self_hold) {
                run_settlement::hold_for_worker_decisions(&mut settled, wu, f.count);
            } else if let Some(f) = &found {
                let retries = task.budget.max_retries;
                run_settlement::return_to_writer(&mut settled, wu, &units, retries, &f.returned);
            }
            if let Some(request) = settled.auto_leaf_request.take() {
                let f = found.get_or_insert_with(|| WorkerDecisions {
                    self_hold: true,
                    ..WorkerDecisions::default()
                });
                f.events.push(Event::DecisionRequested {
                    decision: Box::new(request),
                });
                (f.self_hold, f.count) = (true, f.count + 1);
            }
            worker_decisions = found;
            // ADR-0079 付記（2026-12-10）3. の表の 14: 止めない形と止める形（`held_form`）を書き込みの前に副作用なしで組み、run の
            // 終わりの書き込み（`write_run_end`）の transaction の中の判定がどちらを書くかを選ぶ。WU の commit（ADR-0074 D1.2）は
            // `head_commit` のために先に作り、`head_commit`・`WorkUnitCommitted` は判定が done のときだけ書く。止めたら commit を取り消す。
            let held_form = run_settlement::held_form(&settled, wu);
            let limits = match &settled.failure {
                Some(f) => Some(self.replan_limits(task_id, Some((&wu.key, &f.failure)), None)?),
                None => None,
            };
            // ADR 2026-12-13-tick-git-nfs-stall §30: commit は tick の外の worker が作る（答えが無ければ起こし、答えの後に送り直す）。
            let (mut extra, made) =
                match commit_step(self, &task, &mut settled, (&run_id, rerun.as_ref()))? {
                    Ok(done) => done,
                    Err((job, outcome)) => {
                        let r = FinishedRun {
                            result: Ok(outcome),
                            ..r
                        };
                        commit_later(self, r, (job, facts));
                        return Ok(());
                    }
                };
            wu_parked_on_cluster_jobs = settled.parks_on_cluster_jobs();
            // ADR-0090 D2: `blocked(cluster_jobs)` への遷移と wait 行の作成は同じトランザクションにする。
            if let Some(wait) = cluster_wait.take_if(|_| wu_parked_on_cluster_jobs) {
                extra.push(Event::ClusterJobWaitStarted {
                    wait: Box::new(wait),
                });
            }
            let forms = run_settlement::run_end_forms(
                &settled,
                held_form.as_ref(),
                wu.status,
                &run_id,
                extra,
            );
            // ADR 2026-12-13-tick-git-nfs-stall §27: 打ち切りが決まり巻き戻しが要れば、WU を遷移させずに巻き戻し待ちの印だけを残す。
            let exhaust = settled.integration_repair_exhaust;
            let (forms, rollback) =
                repair_finish::rollback_forms(forms, (wu, &run_id), exhaust, rerun, facts.as_ref());
            let held = forms.map(|f| write_run_end(&self.store, task_id, f)).transpose().unwrap_or_else(|e| {
                tracing::warn!(%task_id, %run_id, error = %e, "failed to record the work unit transition");
                None
            }) == Some(true);
            if let (Some(outcome), Some(f), false) = (rollback, &facts, held) {
                let r = FinishedRun {
                    result: Ok(outcome),
                    ..r
                };
                rollback_later(self, r, (f.job().clone(), checkpoint_for_index));
                return Ok(());
            }
            #[cfg(test)]
            if self.test_hooks.halt_after_wu_transition {
                return Ok(());
            }
            let mut settled = held_form.filter(|_| held).map_or(settled, |(h, _)| h);
            if let Some(d) = settled.decision.as_ref().filter(|_| !held)
                && let Err(e) = write_run_end_dependents(
                    &self.store,
                    task_id,
                    &[d.newly_blocked.clone(), d.newly_ready.clone()].concat(),
                )
            {
                tracing::warn!(%task_id, %run_id, error = %e, "failed to record the dependent work unit transitions");
            }
            if let Some(reason) = settled.integration_repair_exhaust {
                let (fallback, event) =
                    repair_finish::exhaustion_record(&events_now, &wu.id, reason, facts.as_ref())?;
                integration_exhausted_event = event;
                (settled.trigger, settled.outcome) =
                    run_settlement::integration_repair_exhausted(&wu.key, fallback);
            }
            if let Some(limits) = limits.filter(|_| settled.failure.is_some()) {
                match run_settlement::settle_work_unit_failure(&mut settled, limits) {
                    run_settlement::WorkUnitFailureStep::Settled => {}
                    run_settlement::WorkUnitFailureStep::Stalled { stalled } => {
                        tracing::warn!(%task_id, key = %wu.key, stalled, "the same work unit failure repeated without progress; asking a human instead of replanning (ADR 2026-10-22-stalled-auto-replan)");
                    }
                    run_settlement::WorkUnitFailureStep::AskExhausted { why, used } => {
                        (settled.trigger, settled.outcome) =
                            self.replan_exhausted_ask(&task, &why, used)?;
                    }
                }
            }
            auto_replan_event = settled.auto_replan.take();
            if let Some(decision) = &settled.decision
                && !settled.reset_only
                && decision.plan_complete
            {
                let this = checkpoint_for_index.as_ref();
                subject.summary =
                    plan_complete_summary(&self.store, (&units, wu), this, &subject.summary);
            }
            trigger = settled.trigger;
            outcome_str = settled.outcome;
            let undo = if held { made } else { Vec::new() }; // §30: 止めたら記録の後の worker が commit を取り消す
            write_set_wu = settled
                .decision
                .map(|d| (d.updated, !held && d.reason == "completed", undo));
        } else if let Some(end) = run_end
            && end.saves_checkpoint()
        {
            // atomic task の run。続け方は `run_settlement::settle_task_run` が決める。ここでは checkpoint を組み立て、
            // events と委譲した子（ADR 2026-10-18-parent-waits-for-children）を読んで渡す。
            let events_so_far = self.store.events_for(task_id)?;
            let run_seq = current_run_seq(&events_so_far);
            let workspace_dir = self.task_dir(&task);
            let artifacts_dir = workspace_dir.as_ref().map(|d| self.artifacts_dir(&task, d));
            let workspaces = self.task_workspaces_for(&task);
            let cwd = workspaces.as_ref().and_then(|w| w.cwd());
            let branch = workspaces
                .as_ref()
                .and_then(|w| w.repos.first())
                .and_then(|r| r.branch())
                .unwrap_or_default();
            let mechanical =
                crate::checkpoint::gather(cwd, branch, &tool_activity(&events_so_far, &run_id));
            // D9: 優先順位は `result.json.yield` > `checkpoint.json` > mechanical。
            let worker_checkpoint =
                worker_checkpoint_input(yield_checkpoint_json.as_ref(), artifacts_dir.as_deref());
            let children_pending = end != task_core::RunEnd::Waiting
                && !self.awaited_children(task_id, true)?.is_empty();
            let ctx = task_core::CheckpointContext {
                task_id: task_id.to_string(),
                work_unit: None,
                run_id: run_id.clone(),
                run_seq,
                end: run_settlement::task_checkpoint_end(end, children_pending),
                created_at: rfc3339(OffsetDateTime::now_utc()),
            };
            let checkpoint = task_core::merge_checkpoint(worker_checkpoint, mechanical, ctx);
            let settled = run_settlement::settle_task_run(run_settlement::TaskRunInput {
                end,
                events: &events_so_far,
                run_seq,
                checkpoint: &checkpoint,
                children_pending,
                continuation_enabled: self.config.execution.continuation && continues,
                continuation_hard_limit: self.config.execution.continuation_hard_limit,
                no_progress_limit: self.config.execution.no_progress_limit,
                trigger,
                outcome: outcome_str,
            });
            (trigger, outcome_str) = (settled.trigger, settled.outcome);
            if settled.saves_checkpoint {
                checkpoint_for_index = Some(checkpoint.clone());
                checkpoint_event = Some(Event::CheckpointSaved {
                    run_id: run_id.clone(),
                    work_unit_id: None,
                    checkpoint: Box::new(checkpoint),
                });
            }
        }
        // ADR-0033 D6（Phase 24）: 結果ファイルの `memory` を、この run の担当の記憶に追記する（run の終わり方に依らず。ファイル I/O
        // だけ）。§27 の巻き戻し待ち（送り直して確定し直す）で 2 回追記しないよう、確定した run の終わりでだけ追記する。
        self.absorb_memory(&task);
        // ADR-0079 D7（Phase R3a）・付記（2026-12-05）・ADR 2026-11-21-worker-decisions-fail-closed 付記「atomic の規則」:
        // 決定を受け付ける atomic の run（木の節点と、計画の無い Execute の非対話の task の run。範囲は `accepts_worker_decisions` が
        // 決める）の `decisions` を記録し、`self` なら答えまで run を起こさない（`decision_self_hold`。答えは次の run の `answers`）。
        if current_wu.is_none() && run_settlement::task_records_decisions(run_end, &trigger) {
            worker_decisions = self.worker_decisions(&task, None, &run_id)?;
            (trigger, outcome_str) =
                atomic_decisions(&task, worker_decisions.as_ref(), trigger, outcome_str);
        }
        // ADR-0054 D1（Phase 67）: CoS の対話 run（継続セッション）は、この run の usage を
        // `node_sessions.approx_tokens` に積む（rollover 判定の材料。turns も 1 進む）。継続セッションの
        // 対象でない run（`node_sessions` の行が無い）では `node_session_touch` が no-op で返るだけ。
        if task_core::is_conversation(&task) && task.assignee.as_deref() == Some(task_core::COS_ID)
        {
            let tokens = usage
                .as_ref()
                .map(|u| u.input_tokens.unwrap_or(0) + u.output_tokens.unwrap_or(0))
                .unwrap_or(0);
            if let Err(e) = self.store.node_session_touch(
                task_core::COS_ID,
                task_core::SessionKind::Conversation,
                None,
                tokens as i64,
                OffsetDateTime::now_utc(),
            ) {
                tracing::warn!(%task_id, error = %e, "failed to record session usage");
            }
        }
        // ADR-0140 D2: WU（と atomic task。付記 session-container）の継続 session を使った run は、その usage を `approx_tokens` に積む
        // （判断表 #10 の rollover の材料）。継続 session を持たない run（`runs.session_id` が無い）は何もしない。
        if let Ok(Some(row)) = self.store.run_index_get(&run_id)
            && row.session_id.is_some()
            && let Some(adapter) = row.adapter.as_deref()
        {
            let tokens = usage
                .as_ref()
                .map(|u| u.input_tokens.unwrap_or(0) + u.output_tokens.unwrap_or(0))
                .unwrap_or(0);
            if let Err(e) = self.store.work_unit_session_touch(
                task_id,
                row.work_unit_id.as_deref(),
                adapter,
                row.account.as_deref(),
                tokens as i64,
                OffsetDateTime::now_utc(),
            ) {
                tracing::warn!(%task_id, error = %e, "failed to record continuation session usage");
            }
        }
        // ADR-0033 D4: 部をまたぐ委譲の質問は、run の自己申告の終わり方より優先する（子は作られていない）。
        // Phase 27: 人に見せる質問は 1 件の部またぎにつき 1 つ（`approvals` の行の単位）。
        let asked = run_settlement::questions_of_run(&trigger, &outcome_str, &cross_department);
        if let Some(outcome) = asked.replaced_outcome {
            trigger = Trigger::WorkerQuestion;
            outcome_str = outcome;
            subject = ReviewSubject::default();
        }
        let mut questions = asked.questions;

        // ADR-0061（Phase 104）: `retries` はこの run が始まった時点でタスクが既に消費していた試行回数
        // （= 遷移前の `task.attempts`）。
        let metrics = r.run_since.map(|since| task_core::RunMetrics {
            wall_ms: wall_ms_since(since),
            retries: task.attempts,
            knowledge: crate::kb_use(self.work_unit_checkpoint_site(&task, current_wu.as_ref())),
            ..Default::default()
        });
        // ADR-0130 D2・§30: WU の自動 commit の後に、この run（と done になった WU）の確定差分を記録の後の worker が残す（止めた commit の
        // 取り消しの後）。git が読めなくても `unavailable` を残すだけで、run の遷移は変えない。
        let write_set_wu = write_set_wu.map(|(w, done, undo)| (Some(w), done, undo));
        after_record(
            self,
            &task,
            &run_id,
            write_set_wu.unwrap_or((current_wu.clone(), false, vec![])),
        );
        // ADR-0079 D7（Phase R3a）・付記（2026-12-10）3. の表の 15: worker の決定の要求（`DecisionRequested`、path 付き）と、それが
        // 指した他の unit の `blocked(decision)`（同じ transaction の中で読んだ unit から組む）を 1 トランザクションで残す（工程の
        // 判定〈下の `settle_phase`〉より前）。
        if let Some(found) = worker_decisions.take() {
            tracing::info!(%task_id, %run_id, decisions = found.count, self_hold = found.self_hold, "the worker asked humans for decisions (ADR-0079 D7)");
            let raiser = current_wu.as_ref().map(|w| w.key.as_str());
            if let Err(e) = write_raised(&self.store, task_id, found.events, raiser, &run_id) {
                tracing::warn!(%task_id, %run_id, error = %e, "failed to record the worker's decision requests");
            }
        }
        // ADR-0072 D5（Phase E2）: `runs` 索引の finish（(g): 全タスクの run について書く）。
        {
            let index_status = run_end
                .map(task_core::RunIndexStatus::from_run_end)
                .unwrap_or(task_core::RunIndexStatus::HarnessError);
            if let Err(e) = self.store.run_index_finish(
                &run_id,
                index_status,
                checkpoint_for_index.clone(),
                usage,
                metrics,
                OffsetDateTime::now_utc(),
            ) {
                tracing::warn!(%task_id, %run_id, error = %e, "failed to finish the runs index row");
            }
        }
        // ADR-0074 D1.6（Phase F2b）: v2 の WU の run。段の進み方は WU の行を書いた後に
        // `run_settlement::phase_step_after_write` が決める。ここでは WU の行を読み直し、兄弟が走っている間に止まった
        // unit の trigger と質問（`deferred_work_unit_trigger`。events の追記を伴う）を適用する。
        let mut phase_step: Option<run_settlement::PhaseStep> = None;
        if let Some(wu) = &current_wu
            && wu.phase.is_some()
        {
            let units_now = self.store.work_units_for(task_id)?;
            let step = run_settlement::phase_step_after_write(&units_now, &wu.id, &trigger);
            if step.clear_questions {
                questions.clear();
            }
            if let Some(t) = step.trigger.clone() {
                trigger = t;
            }
            if let Some(id) = &step.deferred_unit {
                let (t, _outcome, q) = self.deferred_work_unit_trigger(task_id, &units_now, id)?;
                trigger = t;
                questions = q;
            }
            phase_step = Some(step);
        }
        // ADR 2026-10-20-mlsys-main2-fixes D1-4: 次の run（continuation・retry・requeue・次の unit・replan）や
        // reviewer を起こす終わり方でも、task 木の消費（この run を含む）が `max_tokens` に達していたら起こさず、
        // task を failed にする（人には聞かない）。兄弟の unit が走っている間（task を遷移させない）は最後の 1 本で決める。
        let stays_running = phase_step
            .as_ref()
            .is_some_and(run_settlement::PhaseStep::stays_running);
        if run_settlement::needs_tree_tokens(&trigger, stays_running)
            && let Some((root, max)) = token_budget::budget_scope(self.store.as_ref(), &task)?
        {
            let prior = token_budget::tree_tokens_used(self.store.as_ref(), root, Some(&run_id))?;
            let tokens = run_settlement::TreeTokens {
                prior,
                run: usage,
                max,
            };
            if let Some(stop) = run_settlement::stop_at_token_budget(tokens) {
                let (used, max) = (stop.used, stop.max);
                tracing::info!(%task_id, %run_id, used, max, previous = %outcome_str, "token budget reached; no continuation, retry or review (ADR 2026-10-20-mlsys-main2-fixes D1-4)");
                trigger = stop.trigger;
                outcome_str = stop.outcome;
                questions.clear();
                infra_requeue = None;
            }
        }
        let finished = run_settlement::run_end_record(
            &run_id,
            outcome_str.clone(),
            usage,
            None,
            metrics,
            run_end,
        );
        let mut events = vec![finished];
        if let Some(event) = integration_exhausted_event {
            events.push(event);
        }
        if let Some(event) = auto_replan_event {
            events.push(event);
        }
        // ADR-0079 付記 R7-5 D1: WU の checks の不合格（どの check が・どこで・どう落ちたか）を同じトランザクションで残す。
        if let (Some(f), Some(wu)) = (&r.check_failure, &current_wu) {
            events.push(f.event(&run_id, wu));
        }
        // ADR-0072 D5/D8（Phase E1）: `CheckpointSaved` は `WorkerFinished` と同じトランザクションで残す。
        if let Some(checkpoint_event) = checkpoint_event {
            events.push(checkpoint_event);
        }
        // ADR-0090 D2: wait を開く（`cluster_job_waits` の行は同じトランザクションで作られる）。atomic の run は task を
        // `ClusterJobWait` で止めるときだけ、WU の run は unit を `blocked(cluster_jobs)` にしたときだけ。
        if let Some(wait) = cluster_wait.take() {
            let parked = match &current_wu {
                None => matches!(trigger, Trigger::ClusterJobWait),
                Some(_) => wu_parked_on_cluster_jobs,
            };
            if parked {
                events.push(Event::ClusterJobWaitStarted {
                    wait: Box::new(wait),
                });
            } else {
                tracing::warn!(%task_id, %run_id, "the run asked for a cluster job wait, but another outcome took precedence; not waiting (ADR-0090)");
            }
        }
        if let Some(ev) = browser_prereq_event.take() {
            events.push(ev);
        }
        // ADR-0074 D4（Phase F3 quota）: この run の quota 消費を見積もる（`WorkerFinished` と同じ
        // トランザクションで残す。重なった run のグループがこれで閉じれば、他のメンバー分は
        // `RoutingRuntime::settle_quota` の中で別タスクへ直接書く）。
        {
            let model_for_quota = self.started_model_of(task_id, &run_id);
            let quota_event = self.routing.settle_quota(
                &self.store,
                task_id,
                &run_id,
                current_wu.as_ref().map(|wu| wu.id.clone()),
                r.account.0.as_deref().zip(r.account.1),
                r.provider.to_string(),
                &model_for_quota,
                usage.as_ref(),
            );
            events.push(quota_event);
        }
        if let Some(reason) = failure_reason {
            // ADR-0024 D4 / ADR-0013 D9: アカウント（または source の暗黙アカウント）の cooldown。source の記録は
            // 遷移と同じトランザクションで残す。
            events.extend(record_supply_failure(
                self,
                (r.account.0.as_deref(), r.account.1),
                &r.provider,
                reason,
                &provider_outcome,
            ));
        }
        // ADR-0033 D5（Phase 26 / Phase 27）: `Question` で終わった run（部をまたぐ委譲の質問への置き換えも
        // 含む）は、既存の `answers[]` の経路（`Status::Blocked`）に加えて `approvals` にも 1 件ずつ残す
        // （部またぎは 1 件の委譲につき 1 行。同じ質問がまだ未決なら増やさない）。
        for text in &questions {
            if let Err(e) = crate::approvals::record_question_approval(
                self.store.as_ref(),
                &task,
                text,
                OffsetDateTime::now_utc(),
            ) {
                tracing::warn!(%task_id, %run_id, error = %e, "failed to record the approval for this question");
            }
        }
        // ADR-0074 D1.6（Phase F2b）: 兄弟が走っている／工程の統合を始めるなら、Task は遷移させない
        // （events だけを残す）。
        if let Some(step) = phase_step.as_ref().filter(|step| step.stays_running()) {
            for ev in &events {
                self.store.append_event(task_id, ev)?;
            }
            tracing::info!(%task_id, %run_id, settle = ?step.phase, outcome = %outcome_str, "work unit finished (task stays running)");
            // ADR-0040 付記（2026-10-04、WU 検査の引き継ぎ）D1: draining の旧 instance は統合を始めない。段の WU が
            // 全部済んだ Task は lease の照合（ADR-0074 D1.7）で ready に戻り、新しい active の dispatch が統合を始める。
            if let Some(id) = step.integration()
                && self.coord.accepting_new_work()
            {
                self.start_integration(&task, id)?;
            }
            return Ok(());
        }
        match self
            .store
            .apply_transition_with_events(task_id, trigger, events)
        {
            Ok(outcome) => {
                tracing::info!(%task_id, %run_id, next = ?outcome.next, attempts = outcome.attempts, outcome = %outcome_str, "worker finished");
                // ADR-0070 D3（Phase 116）: `InfraRequeue` は `dispatch_ready` がすぐ拾わないよう、
                // バックオフの期限を立てる（30秒/2分/5分。`infra_backoff_delay`）。
                if let Some((n, delay)) = infra_requeue {
                    let until = OffsetDateTime::now_utc() + delay;
                    tracing::warn!(%task_id, %run_id, attempt = n, until = %until, "infra failure; requeued with backoff (attempts not consumed; ADR-0070 D3)");
                    self.supervisor.start_infra_backoff(task_id, until);
                }
                // ADR-0033 D4（Phase 24 / 監査 M-5）: 対話用タスクの run なら、`summary`（質問なら本文、
                // 失敗なら理由）をそのノードの返事として `messages` に残す。**「返事できませんでした」は
                // タスクが `Failed` に落ちたときだけ**（requeue / まだ試行が残る失敗では書かない）。
                self.record_conversation_reply(&task, &run_id, &outcome_str, outcome.next);
                // ADR-0038 D1 の `milestone_proposal` の取り込みは ADR-0079 D13（Phase R5a）で廃止（途中目標は凍結）。
                // ADR-0034 D2（監査 M-1〜M-3）: `question` は run の終端でそのまま届ける。`done` はレビューを
                // 通って `Status::Done` になってから（`on_review_finished` 側）作るので、ここでは作らない。
                // Phase 28: 対話 run の `Question` は `Done` 扱い（上の match）なので、ここでは報告しない
                // （レビューが通れば `on_review_finished` 側が通常の `Done` 報告を作る）。
                if !task_core::is_conversation(&task)
                    && matches!(
                        terminal_report,
                        Some(crate::reports::TerminalReport::Question { .. })
                    )
                    && let Some(question) = terminal_report.as_ref()
                    && let Err(e) = crate::reports::record_run_report(
                        self.store.as_ref(),
                        &task,
                        &run_id,
                        question,
                        None,
                        OffsetDateTime::now_utc(),
                    )
                {
                    tracing::warn!(%task_id, %run_id, error = %e, "failed to record the report for this run");
                }
                // `bad_news` は `Status::Failed` に遷移したときだけ、原因を問わず作る（ワーカー自身の `error`、
                // 供給側失敗が requeue 上限に達した場合のどちらも含む。監査 M-1）。
                if outcome.next == Status::Failed {
                    let bad_news = match &terminal_report {
                        Some(t @ crate::reports::TerminalReport::Error { .. }) => Some(t.clone()),
                        _ => adapter_error_text.as_ref().map(|message| {
                            crate::reports::TerminalReport::Error {
                                message: message.clone(),
                                retryable: true,
                            }
                        }),
                    };
                    if let Some(terminal) = bad_news.as_ref()
                        && let Err(e) = crate::reports::record_run_report(
                            self.store.as_ref(),
                            &task,
                            &run_id,
                            terminal,
                            None,
                            OffsetDateTime::now_utc(),
                        )
                    {
                        tracing::warn!(%task_id, %run_id, error = %e, "failed to record the report for this run");
                    }
                }
                if outcome.next == Status::Reviewing
                    && !self.spawn_review(task_id, run_id, &subject)?
                {
                    // Reviewer run の枠が無い: 次 tick の recover_reviews で再試行する。
                    self.coord.defer_review(task_id, subject);
                }
            }
            Err(StoreError::InvalidTransition(e)) => {
                tracing::warn!(%task_id, %run_id, error = %e, "worker result could not be applied");
            }
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    /// ADR-0033 D6（Phase 24）: 結果ファイル（`<artifacts_dir>/result.json`）の `memory` を担当の記憶に追記する。
    /// `[memory]` を設定していない・担当がいない・`memory` が無いときは何もしない。失敗しても run は壊さない。
    pub(super) fn absorb_memory(&self, task: &Task) {
        let (Some(dir), Some(node_id)) = (&self.config.memory_dir, task.assignee.as_deref()) else {
            return;
        };
        let Some(workspace) = self.task_dir(task) else {
            return;
        };
        // ADR-0036 D2: 結果ファイルはそのタスクの成果物ディレクトリの中。
        let Some(update) = task_worker::read_result_memory(&self.artifacts_dir(task, &workspace))
        else {
            return;
        };
        let today = OffsetDateTime::now_utc().date().to_string();
        let project = task.project_id.map(|p| p.to_string());
        if let Err(e) = MemoryDir::new(dir).append(node_id, project.as_deref(), &update, &today) {
            tracing::warn!(task_id = %task.id, error = %e, "failed to append to the node's memory");
        }
    }

    /// ADR-0033 D4（Phase 24 / 監査 M-5）: 対話用タスクの run の終わりを、そのノードの返事として
    /// `messages` に残す。`outcome_str` は `done: <summary>` / `question: <text>` /
    /// `error(...): <message>` のいずれか。`next` は遷移後の状態で、**失敗の返事は `Failed` のときだけ**
    /// 書く（retryable な途中失敗や requeue では、同じ問いに何度も「返事できませんでした」が並ばない）。
    pub(super) fn record_conversation_reply(
        &self,
        task: &Task,
        run_id: &str,
        outcome_str: &str,
        next: Status,
    ) {
        if !task_core::is_conversation(task) {
            return;
        }
        let mut metadata = None;
        let text = if let Some(summary) = outcome_str.strip_prefix("done: ") {
            let mut text = summary.to_string();
            // ADR-0048 D3（Phase 60b）: CoS が `done` で返ってきたときだけ、結果ファイルの `actions` を
            // 決定的に実行する。実行できなかった action があれば返事に節を足し、実行結果は metadata に残す。
            if let Some(outcome) = self.absorb_console_actions(task, run_id) {
                if let Some(note) = outcome.failure_note() {
                    text.push_str(&note);
                }
                metadata = outcome.to_metadata();
            }
            text
        } else if let Some(question) = outcome_str.strip_prefix("question: ") {
            // 質問は人への問いかけそのものなので、返事としてもそのまま見せる（`approvals` にも 1 行入る）。
            question.to_string()
        } else if next == Status::Failed {
            task_core::failure_reply(outcome_str)
        } else {
            return;
        };
        if let Err(e) = task_ops::conversation::record_reply_with_metadata(
            self.store.as_ref(),
            task,
            run_id,
            &text,
            metadata,
            OffsetDateTime::now_utc(),
        ) {
            tracing::warn!(task_id = %task.id, error = %e, "failed to record the conversation reply");
        }
    }

    /// ADR-0048 D3（Phase 60b）: CoS（根ノード。`OrgKind::Secretary`）の対話 run の結果ファイルの
    /// `actions` を決定的に実行する。CoS 以外の対話・対話でない run・宣言が無い run では何もしない
    /// （`None`）。冪等（`task_ops::actions::execute` が `run_id` を記録し、2 回目は `None`）。
    /// 失敗しても run は壊さない。
    pub(super) fn absorb_console_actions(
        &self,
        task: &Task,
        run_id: &str,
    ) -> Option<task_ops::actions::ActionsOutcome> {
        if !task_core::is_conversation(task) {
            return None;
        }
        let assignee = task.assignee.as_deref()?;
        let org = self.store.org_list().ok()?;
        let node = org.iter().find(|n| n.id == assignee)?;
        if node.kind != OrgKind::Secretary {
            return None;
        }
        let workspace = self.task_dir(task)?;
        let artifacts_dir = self.artifacts_dir(task, &workspace);
        let parsed = task_worker::read_result_actions(&artifacts_dir);
        if parsed.is_empty() {
            return None;
        }
        // Phase 98（ADR-0018）: `create_task.workspace` がクラスタを指すときに `[[clusters]]` へ照らして
        // 検証するため、既知のクラスタ id を渡す。
        let known_clusters: Vec<String> = self.config.clusters.keys().cloned().collect();
        match task_ops::actions::execute(
            self.store.as_ref(),
            &org,
            &self.config.roles,
            &self.config.genres,
            &known_clusters,
            task,
            run_id,
            &parsed.valid,
            &parsed.malformed,
            OffsetDateTime::now_utc(),
        ) {
            Ok(outcome) => outcome,
            Err(e) => {
                tracing::warn!(task_id = %task.id, %run_id, error = %e, "failed to execute console actions");
                None
            }
        }
    }

    /// ADR-0072 D15（Phase E2）: `run_id` の run が「まだ `running` の WU」に属していたら、
    /// checkpoint があれば `needs_continuation`、無ければ `ready` に戻す
    /// （`WorkUnitTransitioned{reason}`）。属していなければ何もしない（`Ok(())`）。
    /// ADR-0074 D1.5（Phase F2）: `run_id` の run がまだこの Task の lease を持っているか。
    /// v1・atomic は従来どおり Task の lease の保持者と比べる。v2（工程の lease）では WU の
    /// `lease_run_id` と比べる（lease を失った WU の run の結果を捨てる判定）。
    /// Phase F5-fix2: run の完了（`on_worker_finished` / `on_work_unit_checks_finished`）の確定が
    /// エラーで終わった。`drain_completions` が `?` で tick ごと抜けると受信済みの完了が消え、run は
    /// `running` のまま lease 切れまで残る。ここでエラーを event に残し、run を「インフラ都合の失敗」
    /// （ADR-0070 D3 の `InfraRequeue`、上限を超えたら `infra failure ×N`）として閉じる。記録にも
    /// 失敗したら ERROR だけ残す（lease 切れの経路が拾い、`runs/<run_id>/result.json` があれば
    /// そこから確定させる）。
    pub(super) fn record_finalisation_failure(
        &mut self,
        task_id: TaskId,
        run_id: &str,
        error: &DispatchError,
    ) {
        tracing::error!(%task_id, %run_id, %error, "failed to finalise a finished run; recording it as an infra failure (Phase F5-fix2)");
        if let Err(e) = self.close_run_after_finalisation_failure(task_id, run_id, error) {
            tracing::error!(%task_id, %run_id, error = %e, "could not record the finalisation failure either; the lease expiry will reclaim the run");
        }
    }

    pub(super) fn close_run_after_finalisation_failure(
        &mut self,
        task_id: TaskId,
        run_id: &str,
        error: &DispatchError,
    ) -> Result<(), DispatchError> {
        let Some(task) = self.store.get(task_id)? else {
            return Ok(());
        };
        // 途中まで書けていて、既に run が lease を手放している（Task の遷移まで済んだ）なら何もしない。
        if !self.run_holds_lease(&task, run_id)? {
            return Ok(());
        }
        let Some(lease) = task.lease.clone() else {
            return Ok(());
        };
        let now = OffsetDateTime::now_utc();
        let events = self.store.events_for(task_id)?;
        let infra_end = task_core::RunEnd::HarnessError {
            class: task_core::HarnessErrorClass::Infra,
        };
        let finished = |outcome: String| {
            run_settlement::run_end_record(run_id, outcome, None, None, None, Some(infra_end))
        };
        if let Err(e) = self.store.run_index_finish(
            run_id,
            task_core::RunIndexStatus::HarnessError,
            None,
            None,
            None,
            now,
        ) {
            tracing::warn!(%task_id, %run_id, error = %e, "failed to finish the runs index row");
        }
        if is_phase_lease_holder(&lease.worker_run_id) {
            // ADR-0074 D1.5/D1.7: 工程の lease（v2）。兄弟の WU の run を巻き込まないよう Task は
            // 遷移させず、この WU だけを戻す（何も走っていなければ `reconcile_parallel_tasks` が
            // Task を ready に戻す）。同じ WU で `max_infra_retries` を超えたら WU を failed にする
            // （ADR-0072 D12/D17: replan の余地があれば replan、無ければ Task の失敗）。
            let wu = self.store.work_units_for(task_id)?.into_iter().find(|u| {
                u.status == task_core::WorkUnitStatus::Running
                    && u.lease_run_id.as_deref() == Some(run_id)
            });
            let Some(wu) = wu else {
                return Ok(());
            };
            let failures_so_far = events
                .iter()
                .filter(|(_, e)| {
                    matches!(
                        e,
                        Event::WorkUnitTransitioned { work_unit_id, reason, .. }
                            if work_unit_id == &wu.id && reason == FINALISE_FAILED_REASON
                    )
                })
                .count() as u32;
            let infra_n = failures_so_far + 1;
            let exhausted = infra_retry_after(infra_n, self.config.max_infra_retries).is_none();
            let outcome = if exhausted {
                format!("{INFRA_FAILURE_MARKER}{infra_n}: finalisation failed: {error}")
            } else {
                format!("infra_requeue: finalisation failed: {error}")
            };
            self.store.append_event(task_id, &finished(outcome))?;
            if exhausted {
                let mut updated = wu.clone();
                updated.status = task_core::WorkUnitStatus::Failed;
                updated.clear_lease();
                updated.updated_at = rfc3339(now);
                self.store.work_unit_transition(
                    task_id,
                    updated,
                    Event::WorkUnitTransitioned {
                        work_unit_id: wu.id.clone(),
                        key: wu.key.clone(),
                        from: task_core::WorkUnitStatus::Running,
                        to: task_core::WorkUnitStatus::Failed,
                        reason: FINALISE_FAILED_REASON.to_string(),
                        run_id: Some(run_id.to_string()),
                    },
                )?;
            } else {
                self.reconcile_work_unit_run(task_id, run_id, FINALISE_FAILED_REASON)?;
            }
            return Ok(());
        }
        // Task の lease をこの run が持つ（atomic・v1 の WU の run）: lease 切れの回収と同じ遷移。
        let infra_n = consecutive_infra_requeues(&events) + 1;
        let retry = infra_retry_after(infra_n, self.config.max_infra_retries);
        let (trigger, outcome) = if retry.is_some() {
            (
                Trigger::InfraRequeue,
                format!("infra_requeue: finalisation failed: {error}"),
            )
        } else {
            (
                Trigger::WorkerError { retryable: false },
                format!("{INFRA_FAILURE_MARKER}{infra_n}: finalisation failed: {error}"),
            )
        };
        self.store.apply_transition_with_events(
            task_id,
            trigger.clone(),
            vec![finished(outcome)],
        )?;
        if let Some(delay) = retry {
            self.supervisor.start_infra_backoff(task_id, now + delay);
        }
        self.reconcile_work_unit_run(task_id, run_id, FINALISE_FAILED_REASON)?;
        Ok(())
    }

    /// Phase F5-fix2（P-F5-3 の result.json の部分）: lease（または WU の lease）が切れた run で、
    /// このインスタンスが抱えていない（`running`/`checking` に無い）もののうち、
    /// `runs/<run_id>/result.json` に終端が残っているものは、requeue せずにその内容で確定させる
    /// （`on_worker_finished` と同じ経路。WU の `checks` があればここから走り直す）。
    /// 本番では draining の旧デーモンが WU の検査の途中で exit し、完了した run が `lease expired`
    /// で捨てられてやり直しになった。確定させた（または確定の失敗を記録した）ら `true`。
    pub(super) fn finalise_from_result_json(&mut self, task: &Task, run_id: &str) -> bool {
        if ownerless_runs::holds_run_or_check(&self.supervisor, &self.coord, run_id) {
            return false;
        }
        let Some(dir) = self.task_dir(task) else {
            return false;
        };
        let Some(terminal) = terminal_from_run_dir(&dir, run_id) else {
            return false;
        };
        let provider = self
            .store
            .events_for(task.id)
            .ok()
            .and_then(|events| {
                events.iter().rev().find_map(|(_, e)| match e {
                    Event::WorkerStarted {
                        run_id: r,
                        provider,
                        ..
                    } if r == run_id => provider.clone(),
                    _ => None,
                })
            })
            .unwrap_or_default();
        tracing::warn!(task_id = %task.id, %run_id, "the run's lease expired (or its daemon is gone) but it left a terminal result.json; finalising from it instead of requeueing (Phase F5-fix2 / F5-fix6)");
        if let Err(e) = self.on_worker_finished(
            task.id,
            run_id.to_string(),
            provider,
            Ok(RunOutcome {
                terminal,
                exit_code: None,
            }),
        ) {
            self.record_finalisation_failure(task.id, run_id, &e);
        }
        true
    }
}

/// ADR-0072 D5（E2b の指摘、Phase E3 で配線）: reviewer run の `runs` 索引の finish。`completed_review_run`
/// が `None`（Reviewer run を起動しなかった判定）なら何もしない。失敗しても run は壊さない（警告のみ）。
///
/// ADR-0074 §6 F1 (k)（Phase F1 で直した逸脱）: 以前はここで `usage` を常に `None` に固定しており、
/// reviewer run の `runs` 索引の行が（`WorkerFinished` に実際の usage があっても）`usage_json` を
/// 持たないまま確定していた（E6 report 問題 3、`celerisctl replay --check` で
/// `rebuild_work_units_and_runs` の usage と食い違う）。`usage` を引数で受け取り、そのまま渡す。
pub(super) fn finish_reviewer_run_index(
    store: &SqliteStore,
    completed_review_run: &Option<String>,
    status: task_core::RunIndexStatus,
    usage: Option<task_core::Usage>,
    metrics: Option<task_core::RunMetrics>,
) {
    let Some(run_id) = completed_review_run else {
        return;
    };
    if let Err(e) = store.run_index_finish(
        run_id,
        status,
        None,
        usage,
        metrics,
        OffsetDateTime::now_utc(),
    ) {
        tracing::warn!(%run_id, error = %e, "failed to finish the reviewer run in the runs index");
    }
}

/// (k): `reviewer_finished`（`Some(Event::WorkerFinished{..})` なら）が運ぶ `usage` を取り出す
/// （`finish_reviewer_run_index` に渡すため。move で消費する前に呼ぶ）。
pub(super) fn worker_finished_usage(event: &Option<Event>) -> Option<task_core::Usage> {
    match event {
        Some(Event::WorkerFinished { usage, .. }) => *usage,
        _ => None,
    }
}

/// ADR-0074 §6 F1 (k)（Phase F1 で直した逸脱）: reviewer run の `WorkerFinished.end` は今まで常に
/// `None` だった（`task_ops::replay::rebuild_work_units_and_runs` はこれを `HarnessError` として
/// 復元するので、`celerisctl replay --check` は reviewer run のたびに `status` の食い違いを報告して
/// いた）。この関数が最終的に決めた `RunIndexStatus` と同じ `RunEnd` を event 自身にも書き戻す。
pub(super) fn set_worker_finished_end(event: &mut Option<Event>, end: task_core::RunEnd) {
    if let Some(Event::WorkerFinished { end: slot, .. }) = event.as_mut() {
        *slot = Some(end);
    }
}

/// ADR-0072 D9（Phase E1）: この run が continuation（予算切れ・yield の続き）なら、次の run の
/// `RunContext.continuation` に渡す最小限の文脈を events から純粋に組み立てる。`events` には、
/// これから始まる run 自身の `WorkerStarted`（run_seq の計算に使う）が既に入っている前提
/// （`run_worker` が `dispatch` の遷移と `WorkerStarted` の追記のあとに呼ばれるため）。
/// continuation でなければ `None`（前の run の会話・出力の全文は載せない。D9）。
pub(super) fn build_continuation_context(
    events: &[(u64, Event)],
) -> Option<task_worker::ContinuationContext> {
    let after_wait = cluster_job_wait::last_worker_run_waited(events);
    if consecutive_continuations(events) == 0 && !after_wait {
        return None;
    }
    let checkpoint = latest_checkpoint(events, None)?;
    let run_seq = current_run_seq(events);
    let previous_end = events
        .iter()
        .rev()
        .find_map(|(_, ev)| match ev {
            Event::WorkerFinished {
                role: None,
                end: Some(e),
                ..
            } => Some(run_settlement::describe_run_end(*e)),
            _ => None,
        })
        .unwrap_or_else(|| "budget_exhausted".to_string());
    // これまでの run の 1 行要約（古い順、最大 10 件）。
    let mut seq_by_run: HashMap<&str, u32> = HashMap::new();
    let mut n = 0u32;
    for (_, ev) in events {
        if let Event::WorkerStarted {
            run_id, role: None, ..
        } = ev
        {
            n += 1;
            seq_by_run.insert(run_id.as_str(), n);
        }
    }
    let mut prior_runs: Vec<String> = Vec::new();
    for (_, ev) in events {
        if let Event::WorkerFinished {
            run_id,
            role: None,
            end: Some(e),
            ..
        } = ev
            && let Some(seq) = seq_by_run.get(run_id.as_str())
        {
            prior_runs.push(format!(
                "Run #{seq} {}",
                run_settlement::describe_run_end(*e)
            ));
        }
    }
    if prior_runs.len() > 10 {
        let start = prior_runs.len() - 10;
        prior_runs = prior_runs.split_off(start);
    }
    let checkpoint_json = serde_json::to_value(&checkpoint).ok()?;
    Some(task_worker::ContinuationContext {
        run_seq,
        previous_end,
        checkpoint: checkpoint_json,
        prior_runs,
        cluster_jobs: if after_wait {
            cluster_job_wait::cluster_jobs_from_events(events)
        } else {
            None
        },
    })
}

/// ADR-0072 D8: checkpoint の `tests_run`（最大 10 件）と `recent_activity`（最大 20 行）の材料。この run の
/// `WorkerProgress{kind: tool_use}` と、それに続く `tool_result` の組（WU の run と atomic task の run で同じ）。
fn tool_activity(events: &[(u64, Event)], run_id: &str) -> Vec<crate::checkpoint::ToolActivity> {
    events
        .iter()
        .filter_map(|(_, ev)| match ev {
            Event::WorkerProgress {
                run_id: r,
                kind: Some(task_core::ProgressKind::ToolUse),
                tool,
                summary,
                ..
            } if r == run_id => Some(crate::checkpoint::ToolActivity::Use {
                tool: tool.clone(),
                summary: summary.clone(),
            }),
            Event::WorkerProgress {
                run_id: r,
                kind: Some(task_core::ProgressKind::ToolResult),
                error,
                ..
            } if r == run_id => Some(crate::checkpoint::ToolActivity::Result { error: *error }),
            _ => None,
        })
        .collect()
}

/// ADR-0072 D9: worker が書いた checkpoint。優先順位は `result.json.yield` > `checkpoint.json`。
fn worker_checkpoint_input(
    yield_checkpoint: Option<&serde_json::Value>,
    artifacts_dir: Option<&Path>,
) -> Option<task_core::WorkerCheckpointInput> {
    yield_checkpoint
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .or_else(|| artifacts_dir.and_then(crate::checkpoint::read_worker_checkpoint))
}
