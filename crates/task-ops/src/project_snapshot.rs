//! ADR 2026-11-04-project-controller（A2）: 案件の [`ProjectSnapshot`] を store から組み立てる。
//!
//! - task ledger: `Project.request`（正本）と、その中の Outcome block（[`parse_outcomes`]）、root の acceptance。
//! - progress ledger: root の状態・reviewer の合格・取り込み・失敗の分類・待ち・子の数を **events と行から毎回**作る。
//!   独立の Goal も別のイベントストアも持たない（D1・I2）。worker の報告・ログの文は入れない（I11）。
//! - controller の状態（revision・human_epoch・mode）と過去の判断は A1 の表が正本なので、呼び出し側が渡す。
//! - controller が起票した root は冪等キー `pc:<project>:<root.key>`（`task_idempotency_keys`）で引き、
//!   その行の `result_json` に起票時の `outcome_ids`・`continues_root_ids`・戦略の参照を持つ（[`LaunchRootMeta`]）。
//! - root の戦略の参照（strategy root の判定）は [`root_strategy_ref`] の 1 か所で読む。
//!
//! 起票の DTO 変換（[`launch_root_spec`]・[`launch_root_claim`]）もここに置く。task の作成そのものは既存の
//! `add::build_task_with_roles` と `SqliteStore::create_task_with`＋`idempotency_record_tx` が行う。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use task_core::local_machine::WorkspaceRoots;
use task_core::parent_checkpoint as pc;
use task_core::project_proposal::{
    self as pp, CONTROLLER_LABEL, LAUNCH_ROOT_OPERATION, Outcome, ProjectSnapshot, RootCheck,
    RootSpec, SnapshotController, SnapshotCriterion, SnapshotDecision, SnapshotLimits,
    SnapshotProject, SnapshotRoot, SnapshotWait, SnapshotWake, parse_outcomes,
};
use task_core::store::{IdempotencyClaim, SqliteStore, StoreError};
use task_core::strategy_ref::StrategyRef;
use task_core::{Check, Event, ProjectId, Status, Task, TaskId};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::OpsError;
use crate::add::{CriterionSpec, NewTaskSpec};

mod strategy_approval;
mod strategy_refs;
pub(crate) mod strategy_series;
pub use strategy_approval::{strategy_approval_check, strategy_document_violations};
pub use strategy_refs::RefReader;
pub use strategy_series::attach_strategy;

/// A7: snapshot の `authority`。判定は Rust が持つので、TS には結果と許可の種類・id だけを渡す
/// （根拠の本文は入れない。I11）。TS はこれで問いを省けるが、起票の可否は Rust がもう一度判定する。
pub fn authority_section(
    store: &SqliteStore,
    project: &str,
    now: OffsetDateTime,
) -> serde_json::Value {
    use task_core::authority::{ActionClass, GrantScope, ScopeKind, grant_denial};
    let launch_root = store.authority_check(
        project,
        ActionClass::LaunchRoot.as_str(),
        &GrantScope {
            kind: ScopeKind::Project,
            reference: project.to_owned(),
        },
        now,
    );
    let grants: Vec<serde_json::Value> = store
        .authority_grants(project)
        .unwrap_or_default()
        .iter()
        .filter(|g| grant_denial(g, now).is_none())
        .map(|g| {
            serde_json::json!({
                "id": g.id,
                "action_class": g.action_class,
                "scope": g.scope,
                "source_kind": g.source.kind,
                "question_key": g.question_key,
                "expires_at": g.expires_at,
                "budget_remaining": g.budget - g.consumed,
            })
        })
        .collect();
    serde_json::json!({
        "launch_root": {"allow": launch_root.allow, "reason": launch_root.reason, "grant_id": launch_root.grant_id},
        "grants": grants,
    })
}

/// 呼び出し側（A1 の tick・試験）が渡す controller の値。
#[derive(Debug, Clone)]
pub struct SnapshotContext {
    pub controller: SnapshotController,
    pub decisions: Vec<SnapshotDecision>,
    pub wakes: Vec<SnapshotWake>,
    pub limits: SnapshotLimits,
    pub now: OffsetDateTime,
}

/// 冪等キーの行の `result_json`（起票時の controller の値）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchRootMeta {
    pub root_key: String,
    pub outcome_ids: Vec<String>,
    pub continues_root_ids: Vec<String>,
    /// 起票時の Outcome の条件の digest（`outcome_id` → [`pp::outcome_spec_digest`]。第 4 フェーズ P4-B）。
    /// 今の版の値と違う・記録が無い Outcome は、この root の `stale_outcome_ids` になる。
    #[serde(default)]
    pub outcome_specs: BTreeMap<String, String>,
    /// 起票時の承認済みの戦略の版（ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-08 の (4)）。起票を決めた snapshot の
    /// `strategy` の `task_id`・`name`・`sha256` と `candidate = selected.id`。後で版が上がっても書き換えない。
    /// 欄の無い古い行と、承認済みの戦略の無い案件の root は `None`（戦略なし。strategy root にならない）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<StrategyRef>,
}

impl LaunchRootMeta {
    /// controller の root の記録。`outcomes` と `strategy` は起票を決めた snapshot の Outcome と承認済みの戦略
    /// （条件の digest と戦略の参照をここで取る。TS の `refs` から逆算しない。`refs` との一致は `validate_launch` が確かめる）。
    pub fn for_root(
        root: &RootSpec,
        outcomes: &[Outcome],
        strategy: Option<&pp::SnapshotStrategy>,
    ) -> Self {
        Self {
            root_key: root.key.clone(),
            outcome_ids: root.outcome_ids.clone(),
            continues_root_ids: root.continues_root_ids.clone(),
            outcome_specs: outcomes
                .iter()
                .filter(|o| root.outcome_ids.contains(&o.id))
                .map(|o| (o.id.clone(), pp::outcome_spec_digest(o)))
                .collect(),
            strategy: strategy.map(|s| StrategyRef {
                task_id: s.task_id.clone(),
                name: s.name.clone(),
                sha256: s.sha256.clone(),
                candidate: Some(s.selected.id.clone()),
            }),
        }
    }

    /// `outcome_ids` のうち、今の Outcome（`outcomes`）の条件が起票時と違うもの。今の版に無い Outcome は数えない。
    pub fn stale_outcome_ids(&self, outcomes: &[Outcome]) -> Vec<String> {
        self.outcome_ids
            .iter()
            .filter(|id| {
                outcomes.iter().any(|o| {
                    &o.id == *id && self.outcome_specs.get(*id) != Some(&pp::outcome_spec_digest(o))
                })
            })
            .cloned()
            .collect()
    }
}

fn check_kind(c: &Check) -> &'static str {
    match c {
        Check::Command { .. } => "command",
        Check::ArtifactExists { .. } => "artifact_exists",
        Check::KnowledgePage { .. } => "knowledge_page",
        Check::Reviewer => "reviewer",
        Check::Human => "human",
    }
}

/// worker の run が毎回書く機械向けの file。I4 の「成果物」に数えない。
const MACHINE_ARTIFACTS: [&str; 4] = [
    "result.json",
    "checkpoint.json",
    "delegate.json",
    "followups.json",
];

/// 今の試行の review の判定（criterion ごとに最新）。終端でも `reviewing` でもない状態への遷移（reopen・retry）で
/// 前の判定を捨てる（I3(b)）。
fn review_verdicts<'a>(events: impl IntoIterator<Item = &'a Event>) -> BTreeMap<usize, bool> {
    let mut verdicts = BTreeMap::new();
    for e in events {
        match e {
            Event::ReviewVerdict {
                criterion_idx,
                pass,
                ..
            } => {
                verdicts.insert(*criterion_idx, *pass);
            }
            Event::Transitioned { to, .. } if !to.is_terminal() && *to != Status::Reviewing => {
                verdicts.clear();
            }
            _ => {}
        }
    }
    verdicts
}

fn criteria_of(task: &Task, verdicts: &BTreeMap<usize, bool>) -> Vec<SnapshotCriterion> {
    task.acceptance
        .iter()
        .enumerate()
        .map(|(i, c)| SnapshotCriterion {
            text: c.text.clone(),
            kind: check_kind(&c.check).to_owned(),
            result: match verdicts.get(&i) {
                Some(true) => "pass",
                Some(false) => "fail",
                None => "unknown",
            }
            .to_owned(),
        })
        .collect()
}

/// task の受け入れ条件と、今の試行の review の判定（`pass`・`fail`・`unknown`）。snapshot の root の行（`acceptance`）と
/// 親の途中評価の入力の子の `criteria`（`task_dispatch::review::parent_evaluation`）が同じ組み立てを使う。
pub fn acceptance_criteria<'a>(
    task: &Task,
    events: impl IntoIterator<Item = &'a Event>,
) -> Vec<SnapshotCriterion> {
    criteria_of(task, &review_verdicts(events))
}

/// root の progress ledger の 1 行を events から作る。
///
/// 第 3 フェーズ I3（ADR 2026-11-05-phase3-achievement-invariants、付記 P0-B）:
/// - `reviewer_passed` は「最後の終端遷移が `review_pass` による done」で、かつ最後の review の判定に不合格が無く、
///   `Check::Command` の条件が全部合格のときだけ真。reopen（終端から非終端への遷移）で前の合格と判定を捨てる。
/// - `integrated` は、repo を持つ root では最後の `IntegrationMerged` の後に `IntegrationReopened` が無いこと、
///   repo の無い root（調査の案件）では成果物（機械向けの file 以外の `ArtifactProduced`、または合格した
///   `artifact_exists`・`knowledge_page` の条件）があること（I4）。
fn root_row(
    store: &SqliteStore,
    task: &Task,
    meta: Option<&LaunchRootMeta>,
    now: OffsetDateTime,
    waits: &mut Vec<SnapshotWait>,
) -> Result<SnapshotRoot, OpsError> {
    let events = store.events_for(task.id)?;
    let verdicts = review_verdicts(events.iter().map(|(_, e)| e));
    let mut passed_by_review = false;
    let mut merged = false;
    let mut produced = false;
    let mut last_fail_reason: Option<String> = None;
    let mut attempts = 0u32;
    let mut open_questions: Vec<(String, &'static str)> = Vec::new();
    for (seq, e) in &events {
        match e {
            // A9 D1: repo を持つ案件で取り込み済みと数えるのは IntegrationMerged だけ。見送り（NotGit・NoCommits）や
            // IntegrationNotApplicable は、成果が案件の tree に載ったことを示さない。
            Event::IntegrationMerged { .. } => merged = true,
            Event::IntegrationReopened { .. } => merged = false,
            Event::ArtifactProduced { artifact, .. } => {
                let name = artifact.name.rsplit('/').next().unwrap_or_default();
                if !MACHINE_ARTIFACTS.contains(&name) {
                    produced = true;
                }
            }
            Event::Transitioned { to, reason, .. } => {
                if to.is_terminal() {
                    // I3(b): 最後の終端遷移だけを見る（reopen の前の合格を持ち越さない）。
                    passed_by_review = *to == Status::Done && reason == "review_pass";
                } else if *to != Status::Reviewing {
                    passed_by_review = false;
                }
                if *to == Status::Failed {
                    last_fail_reason = Some(reason.clone());
                }
                if !to.is_terminal() && *to != Status::Reviewing {
                    last_fail_reason = None;
                }
            }
            Event::Retried { .. } => attempts = attempts.saturating_add(1),
            Event::QuestionRaised { .. } => open_questions.push((seq.to_string(), "question")),
            Event::Answered { .. } => {
                open_questions.retain(|(_, k)| *k != "question");
            }
            Event::ApprovalRequested => open_questions.push((seq.to_string(), "approval")),
            Event::ApprovalDecided { .. } => open_questions.retain(|(_, k)| *k != "approval"),
            _ => {}
        }
    }
    // I3(c)・I7: 最後の review に不合格が無く、決定的な検査（command）は全部が合格の判定を持つ。
    let checks_passed = !verdicts.values().any(|p| !p)
        && task
            .acceptance
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(c.check, Check::Command { .. }))
            .all(|(i, _)| verdicts.get(&i) == Some(&true));
    let reviewer_passed = task.status == Status::Done && passed_by_review && checks_passed;
    // I4: repo の無い root の成果物。合格した artifact_exists・knowledge_page の条件も成果物の参照に数える。
    let deliverable = produced
        || task.acceptance.iter().enumerate().any(|(i, c)| {
            matches!(
                c.check,
                Check::ArtifactExists { .. } | Check::KnowledgePage { .. }
            ) && verdicts.get(&i) == Some(&true)
        });
    let status = task.status.as_str().to_string();
    let failure_class = match task.status {
        Status::Failed => Some(
            match last_fail_reason.as_deref() {
                Some("review_fail") => "review_failed",
                _ => "infra",
            }
            .to_owned(),
        ),
        Status::Cancelled => Some("cancelled".to_owned()),
        _ => None,
    };
    let acceptance = criteria_of(task, &verdicts);
    let children = store.children(task.id)?;
    let (leaf_done, leaf_total) = if children.is_empty() {
        (u32::from(task.status == Status::Done), 1)
    } else {
        let done = children.iter().filter(|c| c.status == Status::Done).count();
        (
            u32::try_from(done).unwrap_or(u32::MAX),
            u32::try_from(children.len()).unwrap_or(u32::MAX),
        )
    };
    // 終端の root に開いた質問は残っていても待ちに数えない。
    if task.status.is_terminal() {
        open_questions.clear();
    }
    let age = (now - task.updated_at).whole_seconds().max(0);
    for (seq, kind) in &open_questions {
        waits.push(SnapshotWait {
            kind: (*kind).to_owned(),
            id: format!("{}:{seq}", task.id),
            task_id: task.id.to_string(),
            age_secs: u64::try_from(age).unwrap_or(0),
        });
    }
    Ok(SnapshotRoot {
        id: task.id.to_string(),
        status,
        title: task.title.clone(),
        controller_key: meta.map(|m| m.root_key.clone()),
        outcome_ids: meta.map(|m| m.outcome_ids.clone()).unwrap_or_default(),
        // Outcome の版が決まった後に `build` が埋める。
        stale_outcome_ids: Vec::new(),
        acceptance,
        reviewer_passed,
        integrated: task.status == Status::Done
            && if task.repos.is_empty() {
                deliverable
            } else {
                merged
            },
        failure_class,
        attempts,
        open_waits: open_questions
            .iter()
            .map(|(_, k)| (*k).to_owned())
            .collect(),
        leaf_done,
        leaf_total,
        continues_root_ids: meta
            .map(|m| m.continues_root_ids.clone())
            .unwrap_or_default(),
        // goal_grader の結果は成果物の file を読む足回りの基準が要るので [`attach_graders`] が埋める。
        graders: Vec::new(),
        satisfied_outcome_ids: Vec::new(),
    })
}

/// ADR 2026-12-06-goal-loop-controller-holder D1・D2: snapshot の各 root に goal_grader の結果（`graders`。[`goal_graders`]）を読み、
/// `satisfied_outcome_ids` を [`pp::satisfied_outcome_ids`]（[`pp::root_satisfies`]）で導く。結果の file は root の足回り
/// （`workspace_roots` で解く [`crate::workspace::local_dir`]）からの相対で読む（[`checkpoints`] と同じ基準）。
/// これを呼ばない読み口（人の到達の記録の検査・I1 の数え直し・画面の到達。[`pp::root_delivers`] だけを使う）の snapshot は
/// `graders` が空で、どの Outcome も満たさない（到達にしない側。D5）。
pub fn attach_graders(
    store: &SqliteStore,
    workspace_roots: &WorkspaceRoots,
    snapshot: &mut ProjectSnapshot,
) -> Result<(), OpsError> {
    for root in &mut snapshot.roots {
        let Some(task) = parse_task_id(&root.id)
            .map(|id| store.get(id))
            .transpose()?
            .flatten()
        else {
            continue;
        };
        let events = store.events_for(task.id)?;
        root.graders = goal_graders(events.iter().map(|(_, e)| e), &root.id, &|a| {
            artifact_bytes(store, workspace_roots, &task, a)
        });
        root.satisfied_outcome_ids = pp::satisfied_outcome_ids(root, &snapshot.outcomes);
    }
    Ok(())
}

/// root の最後の final review の goal_grader の結果（D1 の `graders`。Outcome ごとに 1 行、id の順）。
///
/// - 最後の review の run は最後の `ReviewVerdict` の run（reopen・retry で捨てる。[`review_verdicts`] と同じ）。
/// - その run が `ReviewCommandChecked` を書き、同じ run の `ArtifactProduced` が `goal-grader/<outcome id>/result.json`
///   の結果だけを読む（worker の run は `ReviewCommandChecked` を書けないので、worker が同じ name の file を置いても数えない）。
/// - file を読めない・sha256 が event と違う・形が誤っている・Outcome の id が name と違う結果は `rejected`・
///   `result_unreadable`。
fn goal_graders<'a>(
    events: impl IntoIterator<Item = &'a Event>,
    root_id: &str,
    read: &dyn Fn(&task_core::ArtifactRef) -> Option<Vec<u8>>,
) -> Vec<pp::SnapshotGrader> {
    let mut last_review: Option<&str> = None;
    let mut checked_runs: BTreeSet<&str> = BTreeSet::new();
    let mut results: Vec<(&str, &task_core::ArtifactRef)> = Vec::new();
    for e in events {
        match e {
            Event::ReviewVerdict { run_id, .. } => last_review = Some(run_id),
            Event::ReviewCommandChecked { run_id, .. } => {
                checked_runs.insert(run_id);
            }
            Event::ArtifactProduced { run_id, artifact }
                if pp::goal_grader_result_outcome(&artifact.name).is_some() =>
            {
                results.push((run_id, artifact));
            }
            Event::Transitioned { to, .. } if !to.is_terminal() && *to != Status::Reviewing => {
                last_review = None;
            }
            _ => {}
        }
    }
    let Some(run) = last_review.filter(|r| checked_runs.contains(r)) else {
        return Vec::new();
    };
    // 同じ Outcome の結果が同じ run に複数あれば最後のもの。
    let mut latest: BTreeMap<&str, &task_core::ArtifactRef> = BTreeMap::new();
    for (run_id, artifact) in results {
        if run_id == run
            && let Some(outcome) = pp::goal_grader_result_outcome(&artifact.name)
        {
            latest.insert(outcome, artifact);
        }
    }
    latest
        .into_iter()
        .map(|(outcome, artifact)| goal_grader_row(root_id, outcome, artifact, read))
        .collect()
}

fn goal_grader_row(
    root_id: &str,
    outcome: &str,
    artifact: &task_core::ArtifactRef,
    read: &dyn Fn(&task_core::ArtifactRef) -> Option<Vec<u8>>,
) -> pp::SnapshotGrader {
    let hex = |d: &str| d.strip_prefix("sha256:").unwrap_or(d).to_ascii_lowercase();
    let recorded = hex(&artifact.sha256);
    let parsed = read(artifact)
        .filter(|bytes| hex(&task_core::script_compare::sha256_digest(bytes)) == recorded)
        .and_then(|bytes| serde_json::from_slice::<pp::GoalGraderResult>(&bytes).ok())
        .filter(|r| r.schema == pp::GOAL_GRADER_RESULT_SCHEMA && r.outcome_id == outcome);
    let verdict_ref = pp::goal_grader_verdict_ref(root_id, outcome);
    match parsed {
        Some(r) => pp::SnapshotGrader {
            outcome_id: outcome.to_owned(),
            result: r.result.as_str().to_owned(),
            reason_code: r.reason_code,
            verdict_sha256: r.verdict_sha256,
            verdict_ref,
            not_reached: r.not_reached,
        },
        None => pp::SnapshotGrader {
            outcome_id: outcome.to_owned(),
            result: pp::GRADER_REJECTED.to_owned(),
            reason_code: Some(pp::GRADER_RESULT_UNREADABLE.to_owned()),
            verdict_sha256: String::new(),
            verdict_ref,
            not_reached: Vec::new(),
        },
    }
}

/// 案件 `project_id` の snapshot を作る。上限（1 MiB）を超える分は古い done の root から落とし `truncated` を真にする。
pub fn build(
    store: &SqliteStore,
    project_id: ProjectId,
    ctx: SnapshotContext,
) -> Result<ProjectSnapshot, OpsError> {
    let project = store
        .project_get(project_id)?
        .ok_or(OpsError::ProjectNotFound(project_id))?;
    let pid = project.id.to_string();
    let brief = store
        .project_brief_get(project_id)?
        .and_then(|b| serde_json::to_value(b).ok());
    let authority = authority_section(store, &pid, ctx.now);
    let (mut outcomes, mut outcomes_invalid) = match parse_outcomes(&project.request) {
        Ok(o) => (o, false),
        Err(_) => (Vec::new(), true),
    };
    let metas: BTreeMap<String, LaunchRootMeta> = store
        .idempotency_keys_with_prefix(&format!("{}{pid}:", pp::ROOT_KEY_PREFIX))?
        .into_iter()
        .filter_map(|(_, task_id, json)| {
            let meta: LaunchRootMeta = serde_json::from_str(json.as_deref()?).ok()?;
            Some((task_id, meta))
        })
        .collect();
    let mut tasks: Vec<Task> = store
        .list(None)?
        .into_iter()
        .filter(|t| t.project_id == Some(project_id) && task_core::is_root_task(t))
        .collect();
    tasks.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    let mut waits = Vec::new();
    let mut roots = Vec::with_capacity(tasks.len());
    for t in &tasks {
        roots.push(root_row(
            store,
            t,
            metas.get(&t.id.to_string()),
            ctx.now,
            &mut waits,
        )?);
    }
    // 付記 A5: approved の Roadmap があれば request の block より優先する（block は読まない）。
    let roadmap = match store.roadmap_approved(&pid)? {
        Some(version) => {
            outcomes = task_core::roadmap::snapshot_outcomes(&version);
            outcomes_invalid = false;
            let view = crate::roadmap::view_of(store, &version, &tasks, &metas)?;
            serde_json::to_value(view).ok()
        }
        None => None,
    };
    // N5: 同じ版の条件と実際の command の両方を持つ root だけを根拠にする。
    let captured = store.task_roadmap_specs(&pid)?;
    let versions = if roadmap.is_some() {
        store.task_roadmap_versions(&pid)?
    } else {
        BTreeMap::new()
    };
    for (r, task) in roots.iter_mut().zip(&tasks) {
        if let Some(meta) = metas.get(&r.id) {
            r.stale_outcome_ids = meta.stale_outcome_ids(&outcomes);
        } else if roadmap.is_some() {
            let original = captured.get(&r.id).and_then(|v| versions.get(v));
            r.stale_outcome_ids = outcomes
                .iter()
                // acceptance が一致しない Outcome は元から満たせない。無関係な ID で snapshot を膨らませない。
                .filter(|o| {
                    o.acceptance
                        .iter()
                        .all(|text| task.acceptance.iter().any(|a| &a.text == text))
                })
                .filter(|o| {
                    let same = original
                        .and_then(|specs| specs.iter().find(|s| s.id == o.id))
                        .is_some_and(|s| s.acceptance == o.acceptance && s.checks == o.checks);
                    let commands = o.checks.iter().all(|c| {
                        task.acceptance.iter().any(|a| match &a.check {
                            Check::Command { cmd, expect_exit } => {
                                cmd == &c.cmd && expect_exit == &c.expect_exit
                            }
                            _ => false,
                        })
                    });
                    !same || !commands
                })
                .map(|o| o.id.clone())
                .collect();
        }
    }
    let mut snapshot = ProjectSnapshot {
        now: ctx.now.format(&Rfc3339).unwrap_or_default(),
        truncated: false,
        project: SnapshotProject {
            id: pid,
            title: project.title.clone(),
            status: serde_json::to_value(project.status)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default(),
            request_sha256: pp::sha256_hex(&project.request),
            request: project.request.clone(),
        },
        brief,
        outcomes,
        outcomes_invalid,
        roots,
        waits,
        stagnation: Vec::new(),
        wakes: ctx.wakes,
        decisions: ctx.decisions,
        controller: ctx.controller,
        limits: ctx.limits,
        roadmap,
        authority: Some(authority),
        checkpoints: Vec::new(),
        recorded_outcome_ids: Vec::new(),
        strategy: None,
    };
    while serde_json::to_vec(&snapshot).map_or(0, |v| v.len()) > pp::SNAPSHOT_MAX_BYTES {
        let Some(i) = snapshot.roots.iter().position(|r| r.status == "done") else {
            break;
        };
        snapshot.roots.remove(i);
        snapshot.truncated = true;
    }
    snapshot.recorded_outcome_ids = recorded_outcome_times(store, &snapshot)
        .map_err(OpsError::Validation)?
        .into_keys()
        .collect();
    Ok(snapshot)
}

/// 第 3 フェーズ I1・I2: 到達を記録済みの Outcome ごとの到達の時刻（RFC 3339。R1 の入力。ADR 2026-11-27-r1-stall-shadow）。
/// 到達の記録を読むのはこの 1 か所で、[`build`] が snapshot の `recorded_outcome_ids` に写す
/// （ADR 2026-12-06-goal-loop-controller-holder D1）。
/// - approved の Roadmap がある案件: 最後の状態が `reached` で、その evidence 自体が今の条件を満たす root
///   （[`pp::root_delivers`]。人の記録の根拠の検査 `crate::roadmap::check_status` と同じ）を指す。時刻はその Outcome の
///   最後の状態の記録（`project_roadmap_outcome_events` の `kind = 'status'`）の `created_at`。
/// - Roadmap の無い案件: 人が到達を記録する API が無いので、記録は無い（controller は到達を記録しない。
///   ADR 2026-12-06-goal-loop-controller-holder D6）。過去の `mark_milestone` の判断の行は数えない（行は消さない）。
///
/// 同じ Outcome に複数あれば早い方。時刻の無い記録は空文字列（読み手は時刻を読めないとして扱う）。
pub fn recorded_outcome_times(
    store: &SqliteStore,
    snapshot: &ProjectSnapshot,
) -> Result<BTreeMap<String, String>, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut put = |id: String, at: String| {
        out.entry(id)
            .and_modify(|t| {
                if at < *t {
                    t.clone_from(&at);
                }
            })
            .or_insert(at);
    };
    if let Some(view) = &snapshot.roadmap {
        let view: task_core::roadmap::Roadmap =
            serde_json::from_value(view.clone()).map_err(|e| format!("roadmap view: {e}"))?;
        let mut reached = Vec::new();
        for o in view.outcomes {
            if o.status == task_core::roadmap::OutcomeStatus::Reached
                && snapshot
                    .outcomes
                    .iter()
                    .find(|spec| spec.id == o.id)
                    .is_some_and(|spec| {
                        o.evidence.iter().any(|e| {
                            snapshot.roots.iter().any(|r| {
                                e == &format!("task:{}", r.id) && pp::root_delivers(r, spec)
                            })
                        })
                    })
            {
                reached.push(o.id);
            }
        }
        if !reached.is_empty() {
            let events = store
                .roadmap_outcome_events(&snapshot.project.id)
                .map_err(|e| e.to_string())?;
            for id in reached {
                let at = events
                    .iter()
                    .rev()
                    .find(|e| e.outcome_id == id && e.kind == "status")
                    .map(|e| e.created_at.clone())
                    .unwrap_or_default();
                put(id, at);
            }
        }
    }
    Ok(out)
}

/// 案件の判断 1 件（[`checkpoints`] の入力。判断の行の `id`・`effect_state` と記録の proposal）。
#[derive(Debug, Clone, Copy)]
pub struct CheckpointDecisionRow<'a> {
    pub id: &'a str,
    pub effect_state: &'a str,
    pub proposal: &'a pp::ProjectProposal,
}

pub(crate) fn decision_effect(state: &str) -> pc::DecisionEffect {
    match state {
        "pending" => pc::DecisionEffect::Pending,
        "applied" => pc::DecisionEffect::Applied,
        "suppressed" => pc::DecisionEffect::Suppressed,
        _ => pc::DecisionEffect::Other,
    }
}

/// event の順を表す文字列（大域の event id を 20 桁にしたもの。`parent_checkpoint` の `at` は順にだけ使う）。
fn event_order(id: u64) -> String {
    format!("{id:020}")
}

/// root の戦略の参照（strategy root の判定。ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-08 の (4)）。順に
/// (a) CoS が `strategy` 付きで起票した root（ADR 2026-11-22-parent-checkpoint-evaluator D1.1 の
/// `strategy_reads::strategy_task_creates(store, Some(root))` の最初の行）、(b) 無ければ controller が起票した root の
/// 冪等キー `pc:<project>:` の行（`task_id` が root のもの）の [`LaunchRootMeta::strategy`]（起票時の版）。
/// controller の root は `cos_operations` を通らず、CoS の root は冪等キーの行を持たないので、正本は root の種類ごとに 1 つ。
/// 読めない行・欄の無い古い行は戦略なし（`None`）。
pub fn root_strategy_ref(
    store: &SqliteStore,
    root: &Task,
) -> Result<Option<StrategyRef>, StoreError> {
    if let Some((_, sref)) = task_core::strategy_reads::strategy_task_creates(store, Some(root.id))?
        .into_iter()
        .next()
    {
        return Ok(Some(sref));
    }
    let Some(project) = root.project_id else {
        return Ok(None);
    };
    let tid = root.id.to_string();
    Ok(store
        .idempotency_keys_with_prefix(&format!("{}{project}:", pp::ROOT_KEY_PREFIX))?
        .into_iter()
        .filter(|(_, task_id, _)| *task_id == tid)
        .find_map(|(_, _, json)| {
            serde_json::from_str::<LaunchRootMeta>(json.as_deref()?)
                .ok()?
                .strategy
        }))
}

/// ADR 2026-11-22-parent-checkpoint-evaluator D1: snapshot の root のうち strategy root（[`root_strategy_ref`] が参照を
/// 返す root。CoS の root と、戦略つきで起票した controller の root）ごとの checkpoint。`strategy_ref` は root の参照の版
/// （controller の root では起票時の版）。`strategy_id`・`strategy_version`・`strategy_candidate` も同じ参照から導く
/// （付記 2026-12-09 unit pivot-rule (1)）。状態は判断の行と root の成果物の name だけから
/// `parent_checkpoint::checkpoint_states` で導き（D1.3）、due は `parent_checkpoint::triggers`、写していない評価の行動は
/// `allowed_actions` の表（D5.2）。`decisions` は案件の判断の全件（`evaluate` と `pc/checkpoint/act` を最後まで読む）。
/// `tokens_used` は root の木の使った token（呼び出し側の `token_budget::tree_tokens_used`）。strategy root が無ければ空。
/// `stall` は R1（ADR 2026-11-27-r1-stall-shadow）の `parent_checkpoint::stall` の値で、`reach` は案件の Outcome の
/// 到達の時刻（呼び出し側の `project_controller_view::outcome_reach_times`）。
/// 戦略の文書と評価の記録の bytes は、成果物を記録した task の足回り（`workspace_roots` で解く
/// [`crate::workspace::local_dir`]）を基準に `ArtifactRef.path`（workspace 相対）を引いて読む（API・子 5 の gate と同じ基準）。
pub fn checkpoints(
    store: &SqliteStore,
    workspace_roots: &WorkspaceRoots,
    roots: &[pp::SnapshotRoot],
    decisions: &[CheckpointDecisionRow<'_>],
    settings: &pc::CheckpointSettings,
    reach: &OutcomeReachTimes,
    tokens_used: &mut dyn FnMut(TaskId) -> Result<u64, OpsError>,
) -> Result<Vec<pp::SnapshotCheckpoint>, OpsError> {
    let mut out = Vec::new();
    for root in roots {
        let Some(tid) = parse_task_id(&root.id) else {
            continue;
        };
        let Some(task) = store.get(tid)? else {
            continue;
        };
        let Some(sref) = root_strategy_ref(store, &task)? else {
            continue;
        };
        let Some((strategy_id, version)) =
            task_core::strategy_critic::strategy_artifact(&sref.name)
        else {
            continue;
        };
        let root_events = store.events_for_with_global_ids(tid)?;
        let mut documents = Vec::new();
        let mut children = Vec::new();
        let mut collect_documents = |owner: &Task, events: &[(u64, Event)]| {
            for (gid, e) in events {
                if let Event::ArtifactProduced { artifact, .. } = e
                    && task_core::strategy_critic::strategy_artifact(&artifact.name)
                        .is_some_and(|(sid, _)| sid == strategy_id)
                {
                    documents.push(pc::StrategyDocumentFacts {
                        name: artifact.name.clone(),
                        bytes: artifact_bytes(store, workspace_roots, owner, artifact),
                        at: event_order(*gid),
                    });
                }
            }
        };
        // root の subtree（root と子孫）。直下の子は遷移も集める。
        collect_documents(&task, &root_events);
        let mut seen = BTreeSet::from([tid]);
        let mut stack = vec![tid];
        while let Some(id) = stack.pop() {
            for child in store.children(id)? {
                if !seen.insert(child.id) {
                    continue;
                }
                let events = store.events_for_with_global_ids(child.id)?;
                collect_documents(&child, &events);
                if id == tid {
                    children.push(pc::ChildFacts {
                        task_id: child.id.to_string(),
                        transitions: events
                            .iter()
                            .filter_map(|(gid, e)| match e {
                                Event::Transitioned { to, .. } => Some(pc::ChildTransition {
                                    to: *to,
                                    at: event_order(*gid),
                                }),
                                _ => None,
                            })
                            .collect(),
                    });
                }
                stack.push(child.id);
            }
        }
        // root が参照する文書の task（subtree の外なら、その task の成果物だけ）。
        if let Ok(doc_task) = sref.task_id.parse::<TaskId>()
            && !seen.contains(&doc_task)
            && let Some(owner) = store.get(doc_task)?
        {
            collect_documents(&owner, &store.events_for_with_global_ids(doc_task)?);
        }
        let artifacts: Vec<&task_core::ArtifactRef> = root_events
            .iter()
            .filter_map(|(_, e)| match e {
                Event::ArtifactProduced { artifact, .. } => Some(artifact),
                _ => None,
            })
            .collect();
        let names: Vec<&str> = artifacts.iter().map(|a| a.name.as_str()).collect();
        let mine: Vec<pc::EvaluateDecision> = decisions
            .iter()
            .rev()
            .filter_map(|d| match &d.proposal.action {
                pp::ProjectAction::Evaluate { root_id, triggers } if root_id == &root.id => {
                    Some(pc::EvaluateDecision {
                        id: d.id.to_owned(),
                        triggers: triggers.clone(),
                        effect: decision_effect(d.effect_state),
                    })
                }
                _ => None,
            })
            .collect();
        let states = pc::checkpoint_states(&mine, &names);
        // 付記 2026-12-09 unit pivot-rule (1): checkpoint の起票時の戦略の id（facts に渡す前に写す）。
        let launch_strategy_id = strategy_id.clone();
        let mut facts = pc::TriggerFacts {
            strategy: Some(pc::StrategyFacts {
                strategy_id,
                version,
                documents,
            }),
            children,
            tokens_used: tokens_used(tid)?,
            max_tokens: task.budget.max_tokens,
            evaluated: BTreeSet::new(),
            requested: BTreeSet::new(),
        };
        states.fill(&mut facts);
        let stall = reach_in_event_order(store, &facts.children, reach)?
            .and_then(|r| pc::stall(&facts, &r))
            .map(|s| pp::SnapshotStall {
                k: pc::STALL_K,
                terminal_children: s.terminal_children,
                no_progress_streak: s.no_progress_streak,
                outcome_reached: s.outcome_reached,
                escalate: s.escalate,
                at: s.at,
            });
        let due = pc::triggers(&facts, settings)
            .into_iter()
            .filter(|t| t.state == pc::TriggerState::Due)
            .map(|t| pp::SnapshotTrigger {
                key: t.key,
                kind: serde_json::to_value(t.kind)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default(),
                at: t.at,
            })
            .collect();
        // D5.3: 写しの判断の効果が failed でなければ写し済み（continue・wait の写しは効果 none）。
        let mapped = |id: &str| {
            decisions.iter().any(|d| {
                d.proposal.explanation.rule_id == pp::CHECKPOINT_ACT_RULE
                    && d.proposal
                        .explanation
                        .signals
                        .iter()
                        .any(|s| s.name == pp::CHECKPOINT_SIGNAL && s.detail == id)
                    && d.effect_state != "failed"
            })
        };
        let unmapped = states
            .evaluated_decisions
            .iter()
            .filter(|id| !mapped(id))
            .map(|id| {
                let read =
                    |a: &task_core::ArtifactRef| artifact_bytes(store, workspace_roots, &task, a);
                unmapped_evaluation(&root.id, id, &artifacts, &read)
            })
            .collect();
        out.push(pp::SnapshotCheckpoint {
            root_id: root.id.clone(),
            strategy_ref: format!("artifact:{}/{}", sref.task_id, sref.name),
            due,
            running: states.running.first().cloned(),
            unmapped,
            stall,
            // 付記 2026-12-09 unit pivot-rule (1): root の参照（起票時の版）の導出。
            strategy_id: Some(launch_strategy_id),
            strategy_version: Some(version),
            strategy_candidate: sref.candidate.clone(),
        });
    }
    Ok(out)
}

/// R1 の入力: 案件の Outcome の数と、D6 で到達した Outcome ごとの到達の時刻（RFC 3339。
/// `project_controller_view::outcome_reach_times` が作る）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutcomeReachTimes {
    pub required: usize,
    pub reached_at: Vec<String>,
}

/// R1: 到達の時刻を、子の遷移の `at`（大域の event id の 20 桁）と同じ順に直す。到達 1 件の順は「その時刻までに終端に
/// なった直下の子の終端の event の順の最大」（無ければ空文字列）。終端の子の時刻は events の行の `ts`
/// （`events_since(id - 1, 1)` で同じ id の行を引く）。時刻を読めない終端の子か到達があれば `None`（その root の R1 は
/// 出さない）。
fn reach_in_event_order(
    store: &SqliteStore,
    children: &[pc::ChildFacts],
    reach: &OutcomeReachTimes,
) -> Result<Option<pc::OutcomeReach>, OpsError> {
    let mut terminal: Vec<(OffsetDateTime, &str)> = Vec::new();
    for c in children {
        let Some(last) = c.transitions.last().filter(|t| t.to.is_terminal()) else {
            continue;
        };
        let Ok(id) = last.at.parse::<u64>() else {
            return Ok(None);
        };
        let row = store.events_since(id.saturating_sub(1), 1)?;
        let Some(ts) = row
            .first()
            .filter(|r| r.id == id)
            .and_then(|r| OffsetDateTime::parse(&r.ts, &Rfc3339).ok())
        else {
            return Ok(None);
        };
        terminal.push((ts, last.at.as_str()));
    }
    let mut reached_at = Vec::with_capacity(reach.reached_at.len());
    for at in &reach.reached_at {
        let Ok(t) = OffsetDateTime::parse(at, &Rfc3339) else {
            return Ok(None);
        };
        let before = terminal
            .iter()
            .filter(|(ts, _)| *ts <= t)
            .map(|(_, order)| *order)
            .max()
            .unwrap_or("");
        reached_at.push(before.to_owned());
    }
    Ok(Some(pc::OutcomeReach {
        required: reach.required,
        reached_at,
    }))
}

/// `owner` が記録した成果物の file の bytes。`ArtifactRef.path` は `owner` の足回りからの相対（worker の成果物・
/// dispatcher の評価の記録とも）。足回りを解けない・file が無ければ `None`。
pub(crate) fn artifact_bytes(
    store: &SqliteStore,
    workspace_roots: &WorkspaceRoots,
    owner: &Task,
    artifact: &task_core::ArtifactRef,
) -> Option<Vec<u8>> {
    let dir = crate::workspace::local_dir(store, workspace_roots, owner).ok()?;
    std::fs::read(dir.join(&artifact.path)).ok()
}

/// 写していない評価 1 件。最終の記録が読めなければ `invalid`（表は `escalate` だけ。D5.2 の `invalid` の行）。
fn unmapped_evaluation(
    root_id: &str,
    decision_id: &str,
    artifacts: &[&task_core::ArtifactRef],
    read: &dyn Fn(&task_core::ArtifactRef) -> Option<Vec<u8>>,
) -> pp::SnapshotEvaluation {
    let name = pc::evaluation_artifact_name(decision_id);
    let record: Option<pc::ParentEvaluationRecord> = artifacts
        .iter()
        .rev()
        .find(|a| a.name == name)
        .and_then(|a| read(a))
        .and_then(|b| serde_json::from_slice(&b).ok());
    let (status, effective, allowed) = match &record {
        Some(r) => (
            r.status,
            serde_json::to_value(&r.effective).unwrap_or_default(),
            pc::allowed_actions(r.status, &r.effective),
        ),
        None => (
            pc::RecordStatus::Invalid,
            serde_json::Value::Null,
            vec![pc::AllowedAction::Escalate],
        ),
    };
    pp::SnapshotEvaluation {
        decision_id: decision_id.to_owned(),
        status: match status {
            pc::RecordStatus::Checked => "checked",
            pc::RecordStatus::Invalid => "invalid",
        }
        .to_owned(),
        effective,
        record_ref: format!("artifact:{root_id}/{name}"),
        allowed: allowed
            .iter()
            .map(|a| pp::SnapshotAllowedAction {
                kind: a.kind().to_owned(),
                reason_code: match a {
                    pc::AllowedAction::Replan { reason_code } => Some((*reason_code).to_owned()),
                    _ => None,
                },
                question_key: matches!(a, pc::AllowedAction::Escalate)
                    .then(|| pc::checkpoint_question_key(decision_id)),
            })
            .collect(),
    }
}

/// `launch_root` の root を `POST /tasks` と同じ DTO にする。acceptance は Outcome の文のまま（I8）、label は
/// `project-controller`。親・依存・担当は持たない（root）。
/// 対象 Outcome の `checks` を `Check::Command` として足す（ADR 2026-11-05-phase3-p0e）。command は依頼文の block が
/// 正本で、TS の proposal からは作らない・落とせない。`outcomes` は判断に使った snapshot の Outcome。
pub fn launch_root_spec(
    project_id: ProjectId,
    root: &RootSpec,
    outcomes: &[Outcome],
) -> Result<NewTaskSpec, OpsError> {
    let mut acceptance: Vec<CriterionSpec> = root
        .acceptance
        .iter()
        .map(|c| match c.check {
            RootCheck::Reviewer => CriterionSpec::Reviewer {
                text: c.text.clone(),
            },
            RootCheck::Human => CriterionSpec::Human {
                text: c.text.clone(),
            },
        })
        .collect();
    let mut seen = BTreeSet::new();
    for check in outcomes
        .iter()
        .filter(|o| root.outcome_ids.contains(&o.id))
        .flat_map(|o| o.checks.iter())
    {
        if seen.insert((check.cmd.as_str(), check.expect_exit)) {
            acceptance.push(CriterionSpec::Command {
                cmd: check.cmd.clone(),
                expect_exit: check.expect_exit,
            });
        }
    }
    let body = serde_json::json!({
        "title": root.title,
        "objective": root.objective,
        "acceptance": acceptance,
        "project_id": project_id,
        "labels": [CONTROLLER_LABEL],
    });
    serde_json::from_value(body).map_err(|e| OpsError::Validation(format!("root spec: {e}")))
}

/// 起票の冪等キーの claim と、行に残す [`LaunchRootMeta`] の JSON。`request_hash` は root の中身の SHA-256
/// （同じ key・同じ中身の再送は既存を返し、中身が違えば衝突）。
pub fn launch_root_claim(
    project_id: ProjectId,
    root: &RootSpec,
    outcomes: &[Outcome],
    strategy: Option<&pp::SnapshotStrategy>,
) -> Result<(IdempotencyClaim, String), OpsError> {
    let body = serde_json::to_string(root).map_err(|e| OpsError::Validation(e.to_string()))?;
    let meta = LaunchRootMeta::for_root(root, outcomes, strategy);
    let meta = serde_json::to_string(&meta).map_err(|e| OpsError::Validation(e.to_string()))?;
    Ok((
        IdempotencyClaim {
            key: pp::root_idempotency_key(&project_id.to_string(), &root.key),
            operation: LAUNCH_ROOT_OPERATION.to_owned(),
            request_hash: pp::sha256_hex(&body),
        },
        meta,
    ))
}

/// `TaskId` の文字列を読む（snapshot の id から）。
pub fn parse_task_id(id: &str) -> Option<TaskId> {
    id.parse().ok()
}

#[cfg(test)]
mod launch_root_spec_tests {
    use super::*;
    use task_core::project_proposal::{OutcomeCheck, RootCriterion};

    fn root(outcome_ids: &[&str]) -> RootSpec {
        RootSpec {
            key: "outcome:o1:1".into(),
            title: "t".into(),
            objective: "o".into(),
            acceptance: vec![RootCriterion {
                text: "A".into(),
                check: RootCheck::Reviewer,
            }],
            stages_hint: vec![],
            continues_root_ids: vec![],
            outcome_ids: outcome_ids.iter().map(|s| (*s).to_owned()).collect(),
            refs: vec![],
        }
    }

    fn outcome(id: &str, cmds: &[&str]) -> Outcome {
        Outcome {
            id: id.into(),
            title: "t".into(),
            acceptance: vec!["A".into()],
            depends_on: vec![],
            priority: 0,
            source: "request_block".into(),
            checks: cmds
                .iter()
                .map(|c| OutcomeCheck {
                    cmd: (*c).into(),
                    expect_exit: 0,
                })
                .collect(),
        }
    }

    fn commands(spec: NewTaskSpec) -> Vec<String> {
        serde_json::to_value(&spec).expect("json")["acceptance"]
            .as_array()
            .expect("acceptance")
            .iter()
            .filter_map(|c| c["cmd"].as_str().map(str::to_owned))
            .collect()
    }

    /// 対象 Outcome の検査だけを足し、同じ command は 1 回にする。TS の proposal には command が無い。
    #[test]
    fn launch_root_spec_adds_the_checks_of_the_named_outcomes_only() {
        let outcomes = [
            outcome("o1", &["check-1", "check-shared"]),
            outcome("o2", &["check-2"]),
            outcome("o3", &["check-shared"]),
        ];
        let id = ProjectId::new();
        let spec = launch_root_spec(id, &root(&["o1", "o3"]), &outcomes).expect("spec");
        assert_eq!(commands(spec), vec!["check-1", "check-shared"]);
        let spec = launch_root_spec(id, &root(&["o9"]), &outcomes).expect("spec");
        assert!(commands(spec).is_empty());
    }

    /// 付記 2026-12-08 unit strategy-root (4): 起票の記録 `LaunchRootMeta.strategy` は起票を決めた snapshot の `strategy`
    /// （`task_id`・`name`・`sha256` と `candidate = selected.id`）で、`refs` は task の作成の DTO（`NewTaskSpec`）に写さない。
    /// `request_hash` は `RootSpec` 全体の hash なので `refs` を含む（同じ key で `refs` の違う再送は衝突）。
    #[test]
    fn goal_loop_strategy_root_launch_meta_records_the_strategy() {
        let strategy = pp::SnapshotStrategy {
            strategy_ref: "artifact:T/strategy/s/v2.json".into(),
            task_id: "T".into(),
            name: "strategy/s/v2.json".into(),
            sha256: "b".repeat(64),
            strategy_id: "s".into(),
            version: 2,
            selected: pp::SnapshotSelectedCandidate {
                id: "raise-write-size".into(),
                title: "書き込みを大きくする".into(),
                stop_when: vec!["x".into()],
                reevaluate_when: vec![],
            },
        };
        let mut with_refs = root(&["o1"]);
        with_refs.refs = vec![strategy.strategy_ref.clone()];
        let meta = LaunchRootMeta::for_root(&with_refs, &[], Some(&strategy));
        assert_eq!(
            meta.strategy,
            Some(StrategyRef {
                task_id: "T".into(),
                name: "strategy/s/v2.json".into(),
                sha256: "b".repeat(64),
                candidate: Some("raise-write-size".into()),
            })
        );
        assert_eq!(
            LaunchRootMeta::for_root(&root(&["o1"]), &[], None).strategy,
            None
        );

        let id = ProjectId::new();
        let spec = serde_json::to_value(launch_root_spec(id, &with_refs, &[]).expect("spec"))
            .expect("json");
        let text = spec.to_string();
        assert!(!text.contains("artifact:T/"), "{text}");
        let (claim, json) = launch_root_claim(id, &with_refs, &[], Some(&strategy)).expect("claim");
        let (bare, _) = launch_root_claim(id, &root(&["o1"]), &[], None).expect("claim");
        assert_ne!(claim.request_hash, bare.request_hash);
        let stored: LaunchRootMeta = serde_json::from_str(&json).expect("meta");
        assert_eq!(stored, meta);
    }
}

#[cfg(test)]
mod root_row_tests {
    use super::*;
    use crate::add::create_task;
    use task_core::DeliverySkipReason;
    use task_core::RepoId;
    use task_core::repos::RepoRef;

    /// done の root 1 件と、その events を積んだ store で `integrated` を返す。
    fn integrated(with_repo: bool, events: &[Event]) -> bool {
        let store = SqliteStore::open_in_memory().expect("store");
        let spec: NewTaskSpec = serde_json::from_value(serde_json::json!({
            "title": "t", "objective": "o",
            "acceptance": [{"type": "command", "cmd": "true", "expect_exit": 0}]
        }))
        .expect("spec");
        let mut task = create_task(&store, spec, OffsetDateTime::now_utc()).expect("task");
        for e in events {
            store.append_event(task.id, e).expect("event");
        }
        task.status = Status::Done;
        if with_repo {
            task.repos = vec![RepoRef {
                repo_id: RepoId::new(),
                name: "r".into(),
            }];
        }
        root_row(
            &store,
            &task,
            None,
            OffsetDateTime::now_utc(),
            &mut Vec::new(),
        )
        .expect("row")
        .integrated
    }

    fn skipped(reason: DeliverySkipReason) -> Event {
        Event::DeliverySkipped {
            reason,
            detail: String::new(),
            head: None,
        }
    }

    #[test]
    fn root_row_repo_no_commits_is_not_integrated() {
        assert!(!integrated(true, &[skipped(DeliverySkipReason::NoCommits)]));
    }

    #[test]
    fn root_row_repo_not_git_is_not_integrated() {
        assert!(!integrated(true, &[skipped(DeliverySkipReason::NotGit)]));
    }

    #[test]
    fn root_row_repo_integration_merged_is_integrated() {
        let merged = Event::IntegrationMerged {
            repo_id: RepoId::new(),
            branch: "b".into(),
            head_sha: "0".repeat(40),
            actor: "test".into(),
        };
        assert!(integrated(true, &[merged]));
    }

    #[test]
    fn root_row_repo_not_applicable_is_not_integrated() {
        let na = Event::IntegrationNotApplicable {
            repo_id: RepoId::new(),
            branch: "b".into(),
            head_sha: "0".repeat(40),
            reason: "remote".into(),
            actor: "test".into(),
        };
        assert!(!integrated(true, &[na]));
    }

    fn artifact(name: &str) -> Event {
        Event::ArtifactProduced {
            run_id: "r".into(),
            artifact: task_core::ArtifactRef {
                name: name.into(),
                path: format!("artifacts/{name}"),
                sha256: "0".repeat(64),
                kind: "file".into(),
                declared: true,
            },
        }
    }

    /// K41（I4）: repo の無い調査の root は成果物があれば取り込み済み。
    #[test]
    fn root_row_without_repo_with_deliverable_is_integrated() {
        assert!(integrated(false, &[artifact("report.md")]));
    }

    /// K41（I4）: repo の無い root に成果物が無い（機械向けの result.json だけ）なら取り込み済みにしない。
    #[test]
    fn root_row_without_repo_without_deliverable_is_not_integrated() {
        assert!(!integrated(false, &[]));
        assert!(!integrated(
            false,
            &[artifact("result.json"), artifact("checkpoint.json")]
        ));
    }

    fn transitioned(from: Status, to: Status, reason: &str) -> Event {
        Event::Transitioned {
            from,
            to,
            reason: reason.into(),
        }
    }

    fn verdict(idx: usize, pass: bool) -> Event {
        Event::ReviewVerdict {
            run_id: "rev".into(),
            criterion_idx: idx,
            pass,
            reason: String::new(),
        }
    }

    /// done の root の行（acceptance は command 1 件と reviewer 1 件）。
    fn done_row(events: &[Event]) -> SnapshotRoot {
        let store = SqliteStore::open_in_memory().expect("store");
        let spec: NewTaskSpec = serde_json::from_value(serde_json::json!({
            "title": "t", "objective": "o",
            "acceptance": [{"type": "command", "cmd": "true", "expect_exit": 0},
                           {"type": "reviewer", "text": "成果が要件を満たす"}]
        }))
        .expect("spec");
        let mut task = create_task(&store, spec, OffsetDateTime::now_utc()).expect("task");
        for e in events {
            store.append_event(task.id, e).expect("event");
        }
        task.status = Status::Done;
        root_row(
            &store,
            &task,
            None,
            OffsetDateTime::now_utc(),
            &mut Vec::new(),
        )
        .expect("row")
    }

    /// I3(b)(c): review で全部合格して done になった root は合格。
    #[test]
    fn root_row_review_pass_with_checks_is_passed() {
        let row = done_row(&[
            transitioned(Status::Running, Status::Reviewing, "worker_done"),
            verdict(0, true),
            verdict(1, true),
            transitioned(Status::Reviewing, Status::Done, "review_pass"),
        ]);
        assert!(row.reviewer_passed);
    }

    /// K3（I3(c)・I7）: reviewer は合格でも command の検査が落ちていれば合格にしない。
    #[test]
    fn root_row_command_check_fail_is_not_passed() {
        let row = done_row(&[
            transitioned(Status::Running, Status::Reviewing, "worker_done"),
            verdict(0, false),
            verdict(1, true),
            transitioned(Status::Reviewing, Status::Done, "review_pass"),
        ]);
        assert!(!row.reviewer_passed);
        // command の判定が無い（検査が走っていない）ときも合格にしない（fail closed）。
        let row = done_row(&[
            transitioned(Status::Running, Status::Reviewing, "worker_done"),
            verdict(1, true),
            transitioned(Status::Reviewing, Status::Done, "review_pass"),
        ]);
        assert!(!row.reviewer_passed);
    }

    /// K9（I3(b)）: done の root を reopen し、2 回目の review が落ちたら前の合格を持ち越さない。
    #[test]
    fn root_row_reopen_drops_previous_pass() {
        let first = [
            transitioned(Status::Running, Status::Reviewing, "worker_done"),
            verdict(0, true),
            verdict(1, true),
            Event::ReviewerPassed {
                review_run: "rev".into(),
                repo_id: task_core::RepoId::new(),
                target_sha: "0".repeat(40),
                reviewed_sha: "0".repeat(40),
                criteria: vec![0, 1],
            },
            transitioned(Status::Reviewing, Status::Done, "review_pass"),
            transitioned(Status::Done, Status::Ready, "reopen"),
            transitioned(Status::Running, Status::Reviewing, "worker_done"),
            verdict(0, true),
            verdict(1, false),
            transitioned(Status::Reviewing, Status::Failed, "review_fail"),
        ];
        assert!(!done_row(&first).reviewer_passed);
        // reopen の後に終端へ来ていない（review 待ち）なら、前の合格は使わない。
        assert!(!done_row(&first[..6]).reviewer_passed);
        // reopen の後に review で合格し直せば合格。
        let mut again = first[..6].to_vec();
        again.extend([
            transitioned(Status::Running, Status::Reviewing, "worker_done"),
            verdict(0, true),
            verdict(1, true),
            transitioned(Status::Reviewing, Status::Done, "review_pass"),
        ]);
        assert!(done_row(&again).reviewer_passed);
    }

    /// I3(b): review を通らない done（理由が `review_pass` でない）は合格にしない。
    #[test]
    fn root_row_done_without_review_pass_is_not_passed() {
        let row = done_row(&[
            verdict(0, true),
            verdict(1, true),
            transitioned(Status::Ready, Status::Done, "approve"),
        ]);
        assert!(!row.reviewer_passed);
    }
}

#[cfg(test)]
mod stall_tests;

#[cfg(test)]
mod reach_tests;

#[cfg(test)]
mod strategy_tests;

#[cfg(test)]
mod strategy_rewrite_tests;

#[cfg(test)]
mod root_link_tests;

#[cfg(test)]
mod checkpoint_tests {
    //! ADR 2026-11-22-parent-checkpoint-evaluator D5.3 の「写し済み」の試験（prefix `project_controller_checkpoint_`）。
    //! 守る不変条件: continue の行の評価を continue・wait（効果 `none`）で写した判断の後は、その評価は写し済みになり、
    //! 既存の規則（起票・milestone）が `checkpoint_action_mismatch` で落ちない。効果が `failed` の写しは写し済みに数えない。
    //! task-core の試験は snapshot の `unmapped` を手で置くので、snapshot の組み立てが写しを数えないことを検出できない。
    use super::*;
    use crate::add::create_task;
    use task_core::chat::{AuditContext, ChatActor};
    use task_core::project_proposal::ProjectAction;

    fn proposal(action: ProjectAction, rule: &str, signal: Option<&str>) -> pp::ProjectProposal {
        pp::ProjectProposal {
            action,
            gap: pp::ProposalGap {
                reached: vec![],
                open: vec!["o1".into()],
                unknown: vec![],
                progress_epoch: 0,
            },
            explanation: pp::ProposalExplanation {
                rule_id: rule.into(),
                signals: signal
                    .map(|d| pp::ProposalSignal {
                        name: pp::CHECKPOINT_SIGNAL.into(),
                        detail: d.into(),
                    })
                    .into_iter()
                    .collect(),
            },
            based_on: pp::ProposalBasedOn {
                revision: 0,
                human_epoch: 0,
                request_sha256: String::new(),
            },
        }
    }

    /// strategy root 1 件と、その判断 `D1` の最終の記録（on_track・continue）を置いた store。
    pub(super) fn strategy_root(dir: &std::path::Path) -> (SqliteStore, pp::SnapshotRoot) {
        let store = SqliteStore::open_in_memory().expect("store");
        let spec: NewTaskSpec = serde_json::from_value(serde_json::json!({
            "title": "t", "objective": "o",
            "acceptance": [{"type": "command", "cmd": "true", "expect_exit": 0}]
        }))
        .expect("spec");
        let now = OffsetDateTime::now_utc();
        let task = create_task(&store, spec, now).expect("task");
        let ctx = AuditContext {
            actor: ChatActor::Cos,
            thread_id: "thread".into(),
            run_id: "run".into(),
            operation_id: "01M80000000000000000000001".into(),
            reason: "checkpoint test".into(),
            policy_version: "v1".into(),
        };
        let payload = serde_json::json!({
            "method": "POST", "path": "/api/v1/tasks", "body": {"title": "t"},
            "strategy": {"task_id": "S", "name": "strategy/s1/v1.json",
                         "sha256": format!("sha256:{}", "a".repeat(64)), "candidate": null}
        });
        store
            .cos_operation_apply_at(
                &ctx,
                "01M80000000000000000000001",
                "hash",
                "task",
                &task.id.to_string(),
                None,
                "task.create",
                &payload,
                now,
                |_, _| Ok(serde_json::json!({})),
            )
            .expect("cos op");
        let checked = pc::CheckedEvaluation {
            status: pc::RecordStatus::Checked,
            effective: pc::Effective {
                verdict: pc::Verdict::OnTrack,
                next: pc::Next::Continue,
                axes: pc::Axes {
                    execution: pc::ExecutionAxis::Succeeded,
                    epistemic: pc::EpistemicAxis::Advanced,
                    goal: pc::GoalAxis::Unknown,
                },
                unsupported: 0,
                negative_result: false,
            },
            violations: vec![],
        };
        let record = pc::ParentEvaluationRecord::new("D1", &task.id.to_string(), None, &checked);
        // 記録は root の足回りからの相対 path（dispatcher の `write_record` と同じ形）。
        let ws = crate::workspace::local_dir(&store, &roots(dir), &task).expect("workspace");
        let rel = format!("artifacts/{}", pc::evaluation_artifact_name("D1"));
        std::fs::create_dir_all(ws.join(&rel).parent().expect("parent")).expect("dir");
        std::fs::write(ws.join(&rel), serde_json::to_vec(&record).expect("record")).expect("write");
        store
            .append_event(
                task.id,
                &Event::ArtifactProduced {
                    run_id: "r".into(),
                    artifact: task_core::ArtifactRef {
                        name: pc::evaluation_artifact_name("D1"),
                        path: rel,
                        sha256: "0".repeat(64),
                        kind: "file".into(),
                        declared: true,
                    },
                },
            )
            .expect("artifact");
        let row = root_row(&store, &task, None, now, &mut Vec::new()).expect("row");
        (store, row)
    }

    pub(super) fn roots(dir: &std::path::Path) -> WorkspaceRoots {
        WorkspaceRoots::new(dir.to_path_buf(), None)
    }

    fn unmapped(
        dir: &std::path::Path,
        store: &SqliteStore,
        root: &pp::SnapshotRoot,
        rows: &[(&str, &str, &pp::ProjectProposal)],
    ) -> Vec<pp::SnapshotCheckpoint> {
        let rows: Vec<CheckpointDecisionRow<'_>> = rows
            .iter()
            .map(|(id, effect_state, proposal)| CheckpointDecisionRow {
                id,
                effect_state,
                proposal,
            })
            .collect();
        checkpoints(
            store,
            &roots(dir),
            std::slice::from_ref(root),
            &rows,
            &pc::CheckpointSettings::default(),
            &OutcomeReachTimes::default(),
            &mut |_| Ok(0),
        )
        .expect("checkpoints")
    }

    #[test]
    fn project_controller_checkpoint_continue_maps_none_effect_and_returns_to_rules() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (store, root) = strategy_root(dir.path());
        let evaluate = proposal(
            ProjectAction::Evaluate {
                root_id: root.id.clone(),
                triggers: vec!["children:2".into()],
            },
            "pc/checkpoint/evaluate",
            None,
        );
        let watch = proposal(
            ProjectAction::Continue {
                watch_root_ids: vec![root.id.clone()],
                next_wake_after_secs: 60,
            },
            pp::CHECKPOINT_ACT_RULE,
            Some("D1"),
        );
        let wait = proposal(
            ProjectAction::Wait {
                waiting_on: vec![],
                next_wake_after_secs: 60,
                phase: pp::WaitPhase::Waiting,
            },
            pp::CHECKPOINT_ACT_RULE,
            Some("D1"),
        );
        // 写す前: 評価 D1 は写していない評価で、表は continue・wait。
        let before = unmapped(dir.path(), &store, &root, &[("D1", "applied", &evaluate)]);
        assert_eq!(before.len(), 1);
        let ids: Vec<&str> = before[0]
            .unmapped
            .iter()
            .map(|e| e.decision_id.as_str())
            .collect();
        assert_eq!(ids, vec!["D1"]);
        let kinds: Vec<&str> = before[0].unmapped[0]
            .allowed
            .iter()
            .map(|a| a.kind.as_str())
            .collect();
        assert_eq!(kinds, vec!["continue", "wait"]);
        // 効果 none の continue・wait で写した後は写し済み。
        for mapping in [&watch, &wait] {
            let after = unmapped(
                dir.path(),
                &store,
                &root,
                &[("D2", "none", mapping), ("D1", "applied", &evaluate)],
            );
            assert!(after[0].unmapped.is_empty(), "{:?}", mapping.action);
            // 既存の規則に戻る: 計画を進める提案（continue。写していない間は落ちる）は checkpoint_action_mismatch で落ちない。
            let mut snapshot = snapshot_with(after);
            snapshot.roots = vec![root.clone()];
            let progress = proposal(
                ProjectAction::Continue {
                    watch_root_ids: vec![root.id.clone()],
                    next_wake_after_secs: 60,
                },
                "pc/root-in-flight",
                None,
            );
            let codes: Vec<String> = pp::validate(&snapshot, &progress)
                .err()
                .unwrap_or_default()
                .into_iter()
                .map(|v| v.code)
                .collect();
            assert!(
                !codes.contains(&"checkpoint_action_mismatch".to_string()),
                "{codes:?}"
            );
        }
        // 効果が failed の写しは写し済みに数えない（次の判断で写し直す）。
        let failed = unmapped(
            dir.path(),
            &store,
            &root,
            &[("D2", "failed", &watch), ("D1", "applied", &evaluate)],
        );
        assert_eq!(failed[0].unmapped.len(), 1);
    }

    pub(super) fn snapshot_with(checkpoints: Vec<pp::SnapshotCheckpoint>) -> ProjectSnapshot {
        const REQUEST: &str = "依頼\n```celeris-outcomes\n[{\"id\":\"o1\",\"title\":\"t\",\"acceptance\":[\"A\"]}]\n```\n";
        ProjectSnapshot {
            now: "2026-11-23T00:00:00Z".into(),
            truncated: false,
            project: pp::SnapshotProject {
                id: "P".into(),
                title: "p".into(),
                status: "active".into(),
                request: REQUEST.into(),
                request_sha256: pp::sha256_hex(REQUEST),
            },
            brief: None,
            outcomes: parse_outcomes(REQUEST).expect("outcomes"),
            outcomes_invalid: false,
            roots: vec![],
            waits: vec![],
            stagnation: vec![],
            wakes: vec![],
            decisions: vec![],
            controller: SnapshotController {
                mode: "enabled".into(),
                phase: "active".into(),
                revision: 0,
                human_epoch: 0,
                retry_count: 0,
                progress_epoch: 0,
            },
            limits: SnapshotLimits::default(),
            roadmap: None,
            authority: None,
            checkpoints,
            recorded_outcome_ids: Vec::new(),
            strategy: None,
        }
    }
}
