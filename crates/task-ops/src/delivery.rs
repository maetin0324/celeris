//! ADR-0051: 既存レビュアーの対象SHAを固定し、同じrunに取り込み条件を追加する。
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};
use task_core::local_machine::WorkspaceRoots;
use task_core::{
    Check, Criterion, Delivery, DeliverySkipReason, DeliveryState, Event, OrgNode, PlanOrigin,
    RepoId, RunIndexRole, SqliteStore, StoreError, Task, TaskId,
};

/// ADR-0118 D4: target 再進行による自動の再 sync→再 check→再 review は初回に加え最大 2 回。
pub const MAX_TARGET_RESYNCS: u32 = 2;
/// ADR-0120 D4: one task may schedule at most two integration repairs.
pub const MAX_INTEGRATION_REPAIRS: u32 = 2;

/// ADR-0118 D4: 直近の「人の再開」以後に記録された、`repo` の target 再進行（`ReviewTargetAdvanced`）の数。
/// 自動の再レビューは `Transitioned{reason:"rereview"}` の直後に同じ transaction で
/// `ReviewTargetAdvanced` を追記するので、その直後に再進行が続かない `rereview`/`reopen` だけを
/// 人の明示的な再開として数え直す。
pub fn target_restale_count(events: &[Event], repo: RepoId) -> u32 {
    let mut count = 0;
    for (i, event) in events.iter().enumerate() {
        match event {
            Event::ReviewTargetAdvanced { repo_id, .. } if *repo_id == repo => count += 1,
            // ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse D4: 再開で数え直す。
            Event::ReviewResyncResumed { .. } => count = 0,
            Event::Transitioned { reason, .. }
                if (reason == "rereview" || reason == "reopen")
                    && !matches!(events.get(i + 1), Some(Event::ReviewTargetAdvanced { .. })) =>
            {
                count = 0
            }
            _ => {}
        }
    }
    count
}

/// ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse D3・D4: 直近の遷移・再開より後に
/// `ReviewResyncHalted` があれば（review を止めている）その event。
pub fn review_resync_halted(events: &[Event]) -> Option<&Event> {
    let mut halted = None;
    for event in events {
        match event {
            Event::ReviewResyncHalted { .. } => halted = Some(event),
            Event::Transitioned { .. } | Event::ReviewResyncResumed { .. } => halted = None,
            _ => {}
        }
    }
    halted
}

/// ADR 2026-11-14-repo-auto-integrate D3: task が自動取り込みの対象か。`prepare`・`tick`・
/// reviewer run の必須判定・再取り込み・受信箱が同じ関数を使う。条件は、`project_id` があり、`task.repos` が
/// 1 件以上あり、すべての repo の案件のリポジトリの行が存在して `auto_integrate = true`（行が無い repo は無効）。
/// support task・木の子を外す条件は呼び出し側に残る。
pub fn auto_integrates(store: &SqliteStore, task: &Task) -> Result<bool, StoreError> {
    let Some(project_id) = task.project_id else {
        return Ok(false);
    };
    if task.repos.is_empty() {
        return Ok(false);
    }
    let rows = store.repo_list(project_id)?;
    Ok(task
        .repos
        .iter()
        .all(|tr| rows.iter().any(|r| r.id == tr.repo_id && r.auto_integrate)))
}

/// 受信箱に DeliverySkipped を出すか。no_commits は正常な no-op、repo_not_enabled は無効のリポジトリの
/// 意図した結果なので出さない。それ以外も、読んだ時点で `auto_integrates` が偽なら出さない。
pub fn skip_needs_attention(
    store: &SqliteStore,
    task: &Task,
    reason: task_core::DeliverySkipReason,
) -> Result<bool, StoreError> {
    use task_core::DeliverySkipReason::{NoCommits, RepoNotEnabled};
    if matches!(reason, NoCommits | RepoNotEnabled) {
        return Ok(false);
    }
    auto_integrates(store, task)
}

#[derive(Debug, Clone, Default)]
pub struct DeliveryPolicy {
    pub default_departments: BTreeMap<String, String>,
}

/// ADR-0121 D1: only an observed owner can supply a department.
fn resolve_department(
    store: &SqliteStore,
    task: &Task,
    policy: &DeliveryPolicy,
    org: &[OrgNode],
) -> Result<Option<String>, StoreError> {
    let department = |id: &str| task_core::department_of(org, id);
    if let Some(found) = task.assignee.as_deref().and_then(department) {
        return Ok(Some(found));
    }

    let events = store.events_for(task.id)?;
    let routed = |run_id: &str, work_unit_id: Option<&str>| {
        events.iter().find_map(|(_, event)| match event {
            Event::RoutingDecided { run_id: id, record }
                if id == run_id && record.work_unit_id.as_deref() == work_unit_id =>
            {
                record.org_node.as_deref().and_then(department)
            }
            _ => None,
        })
    };
    if let Some(plan) = store.execution_plan_active(task.id)?
        && plan.origin == PlanOrigin::Planner
        && let Some(found) = plan
            .planner_run_id
            .as_deref()
            .and_then(|id| routed(id, None))
    {
        return Ok(Some(found));
    }

    let mut votes: BTreeMap<String, usize> = BTreeMap::new();
    for child in store.list(None)? {
        if child.id == task.id
            || child
                .tree
                .as_ref()
                .and_then(|t| t.parent_unit.as_ref())
                .is_none()
        {
            continue;
        }
        let mut ancestor = child.clone();
        let mut seen = std::collections::BTreeSet::<TaskId>::new();
        let mut belongs = false;
        for _ in 0..32 {
            let Some(parent) = ancestor.tree.as_ref().and_then(|t| t.parent_unit.as_ref()) else {
                break;
            };
            if !seen.insert(parent.task_id) {
                break;
            }
            if parent.task_id == task.id {
                belongs = true;
                break;
            }
            let Some(next) = store.get(parent.task_id)? else {
                break;
            };
            ancestor = next;
        }
        if belongs && let Some(found) = child.assignee.as_deref().and_then(department) {
            *votes.entry(found).or_default() += 1;
        }
    }
    for unit in store.work_units_for(task.id)? {
        for run in store.runs_for_work_unit(&unit.id)? {
            if run.task_id == task.id.to_string()
                && run.work_unit_id.as_deref() == Some(unit.id.as_str())
                && run.role == RunIndexRole::Worker
                && let Some(found) = routed(&run.run_id, Some(&unit.id))
            {
                *votes.entry(found).or_default() += 1;
            }
        }
    }
    if let Some((found, _)) = votes
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
    {
        return Ok(Some(found));
    }
    Ok(task
        .project_id
        .and_then(|id| policy.default_departments.get(&id.to_string()))
        .and_then(|id| department(id)))
}

/// ADR-0121 D2: `begin` が delivery を作らない理由。
enum Skip {
    Report {
        reason: DeliverySkipReason,
        detail: String,
        head: Option<String>,
    },
}

fn report(reason: DeliverySkipReason, detail: String) -> Skip {
    Skip::Report {
        reason,
        detail,
        head: None,
    }
}

/// delivery の材料（`begin` の判定を通ったもの）。
struct Prepared {
    project_id: task_core::ProjectId,
    row: task_core::ProjectRepo,
    path: PathBuf,
    branch: String,
    default_branch: String,
    base: String,
    head: String,
    department: String,
    old: Option<Delivery>,
}

fn prepare(
    store: &SqliteStore,
    task: &Task,
    roots: &WorkspaceRoots,
    policy: &DeliveryPolicy,
) -> Result<Result<Prepared, Skip>, StoreError> {
    let Some(project_id) = task.project_id else {
        return Ok(Err(report(
            DeliverySkipReason::NoProject,
            "task に project_id がありません".into(),
        )));
    };
    // ADR-0079 D6（Phase R1c）: 木の子 task は main に取り込まない（成果は親の段階末尾の統合で親の
    // ブランチに入る）。部署の取り込み判定・`deliveries` の行・release は root だけ。
    // ADR 2026-11-14-repo-auto-integrate D3: 自動取り込みは案件のリポジトリの行の欄（DB）。
    if !auto_integrates(store, task)? {
        return Ok(Err(report(
            DeliverySkipReason::RepoNotEnabled,
            format!(
                "task の repo に auto_integrate が有効でないものがある（project {project_id}）"
            ),
        )));
    }
    if task_core::support_kind(task).is_some() {
        return Ok(Err(report(
            DeliverySkipReason::SupportTask,
            "support task は delivery しません".into(),
        )));
    }
    if task_core::tree::is_tree_child(task) {
        return Ok(Err(report(
            DeliverySkipReason::TreeChild,
            "tree child は親 task の統合工程で扱います".into(),
        )));
    }
    if task.repos.len() != 1 {
        return Ok(Err(report(
            DeliverySkipReason::MultipleRepos,
            format!("task の repo が {} 件", task.repos.len()),
        )));
    }
    let task_dir = roots.task_dir(store, &task.id)?;
    let Some(marker) = crate::workspace::read_marker(&task_dir) else {
        return Ok(Err(report(
            DeliverySkipReason::NoMarker,
            format!("{} が読めない", task_dir.join("worktree.json").display()),
        )));
    };
    if marker.repos.len() != 1 {
        return Ok(Err(report(
            DeliverySkipReason::MultipleRepos,
            format!("worktree.json の repo が {} 件", marker.repos.len()),
        )));
    }
    let mr = &marker.repos[0];
    let repo_id = task.repos[0].repo_id;
    let Some(row) = store
        .repo_list(project_id)?
        .into_iter()
        .find(|r| r.id == repo_id)
    else {
        return Ok(Err(report(
            DeliverySkipReason::RepoRowMissing,
            format!("repo {repo_id} が案件に無い"),
        )));
    };
    if mr.name != row.name {
        return Ok(Err(report(
            DeliverySkipReason::MarkerRepoMismatch,
            format!(
                "worktree.json の repo {} / task の repo {}",
                mr.name, row.name
            ),
        )));
    }
    let task_core::WorkspaceSpec::Local { path, .. } = &row.location else {
        return Ok(Err(report(
            DeliverySkipReason::RepoNotLocal,
            format!("repo {} はローカルではない", row.name),
        )));
    };
    // ADR 2026-10-16-project-auto-integrate D2: 取り込み先は task の repo 行の path（自己リポジトリとは限らない）。
    let canonical = path.canonicalize().ok();
    if !path.is_dir() || canonical.is_none() {
        return Ok(Err(report(
            DeliverySkipReason::RepoPathMismatch,
            format!(
                "repo {} の path {} がディレクトリではない",
                row.name,
                path.display()
            ),
        )));
    }
    if Path::new(&mr.source).canonicalize().ok() != canonical {
        return Ok(Err(report(
            DeliverySkipReason::MarkerRepoMismatch,
            format!(
                "worktree.json の source {} / 登録 path {}",
                mr.source,
                path.display()
            ),
        )));
    }
    if mr.kind != "git" {
        return Ok(Err(report(
            DeliverySkipReason::NotGit,
            format!("worktree.json の kind {}", mr.kind),
        )));
    }
    let Some(branch) = mr.branch.clone() else {
        return Ok(Err(report(
            DeliverySkipReason::NoBranch,
            format!("repo {} の worktree にブランチが無い", row.name),
        )));
    };
    if !branch.ends_with(&task.id.to_string()) {
        return Ok(Err(report(
            DeliverySkipReason::BranchNameMismatch,
            format!("branch {branch} が {} で終わらない", task.id),
        )));
    }
    // ADR 2026-10-11-stranded-done-branches F1: sweep と同じ解決。解決できなければ統合しない。
    let default_branch =
        match crate::changes::resolve_default_branch(path, row.default_branch.as_deref()) {
            Ok(branch) => branch,
            Err(error) => {
                return Ok(Err(report(
                    DeliverySkipReason::RefsUnresolvable,
                    format!("{}: {error}", path.display()),
                )));
            }
        };
    let resolve = |r: &str| {
        crate::changes::git(path, &["rev-parse", "--verify", r], Duration::from_secs(10))
            .filter(|o| o.ok)
            .map(|o| o.stdout.trim().to_string())
    };
    let (base, head) = (
        resolve(&format!("refs/heads/{default_branch}")),
        resolve(&format!("refs/heads/{branch}")),
    );
    let (Some(base), Some(head)) = (base, head.clone()) else {
        return Ok(Err(Skip::Report {
            reason: DeliverySkipReason::RefsUnresolvable,
            detail: format!(
                "{}: refs/heads/{default_branch} または refs/heads/{branch} を解決できない",
                path.display()
            ),
            head,
        }));
    };
    // ADR-0121 付記（2026-10-11）: head が base の祖先（同一を含む）なら取り込む commit が無い。
    // 取り込み判定の criterion を足すと reviewer が base 側の既存 commit を審査してしまうので作らない。
    let no_commits = crate::changes::git(
        path,
        &["merge-base", "--is-ancestor", &head, &base],
        Duration::from_secs(10),
    )
    .is_some_and(|o| o.ok);
    if no_commits {
        return Ok(Err(Skip::Report {
            reason: DeliverySkipReason::NoCommits,
            detail: format!(
                "{}: {branch} の head {head} は {default_branch} ({base}) の祖先です",
                path.display()
            ),
            head: Some(head),
        }));
    }
    let old = store.delivery_get(task.id)?;
    if old.as_ref().is_some_and(|d| {
        matches!(d.state, DeliveryState::Merging | DeliveryState::Preparing)
            || (d.state == DeliveryState::Ready && d.head == head)
    }) {
        return Ok(Err(report(
            DeliverySkipReason::RefsUnresolvable,
            "同一 head の delivery が既に進行中または完了しています".into(),
        )));
    }
    let org = store.org_list()?;
    let Some(department) = resolve_department(store, task, policy, &org)? else {
        return Ok(Err(Skip::Report {
            reason: DeliverySkipReason::DepartmentUnresolved,
            detail: format!(
                "assignee {}・計画の担当・子と WU の担当・案件の既定部署のどれからも部が決まらない",
                task.assignee.as_deref().unwrap_or("なし")
            ),
            head: Some(head),
        }));
    };
    Ok(Ok(Prepared {
        project_id,
        path: path.clone(),
        row,
        branch,
        default_branch,
        base,
        head,
        department,
        old,
    }))
}

/// ADR-0121 D3: `DeliverySkipped` を (task, reason, head) ごとに高々 1 件積む。積んだら `true`。
fn record_skip(
    store: &SqliteStore,
    task: &Task,
    reason: DeliverySkipReason,
    detail: String,
    head: Option<String>,
) -> Result<bool, StoreError> {
    let seen = store.events_for(task.id)?.into_iter().any(|(_, e)| {
        matches!(e, Event::DeliverySkipped { reason: r, head: h, .. } if r == reason && h == head)
    });
    if seen {
        return Ok(false);
    }
    store.append_event(
        task.id,
        &Event::DeliverySkipped {
            reason,
            detail,
            head,
        },
    )?;
    Ok(true)
}

pub fn begin(
    store: &SqliteStore,
    task: &mut Task,
    roots: &WorkspaceRoots,
    policy: &DeliveryPolicy,
    worker_run: &str,
    review_run: &str,
) -> Result<Option<Delivery>, StoreError> {
    let Prepared {
        project_id,
        row,
        path,
        branch,
        default_branch,
        base,
        head,
        department,
        old,
    } = match prepare(store, task, roots, policy)? {
        Ok(p) => p,
        Err(Skip::Report {
            reason,
            detail,
            head,
        }) => {
            record_skip(store, task, reason, detail, head)?;
            return Ok(None);
        }
    };
    let criterion_idx = task.acceptance.len();
    task.acceptance.push(Criterion {check:Check::Reviewer,text:format!("【部署内のマージ可否判定】リポジトリ {} の {} ({}) に、コミット {} (ブランチ {}) を取り込めること。審査対象は `git log {base}..{head}` の commit と `git diff {base}...{head}`（merge-base 起点）の差分だけで、コミット {head} 単体の親との差分や base 側の commit は審査対象ではない。その差分の依頼範囲、テスト、移行・設定の互換性、秘密の混入を確認し、対象の実装worktreeに未コミット変更や未解決の欠陥があれば不合格にする。登録元リポジトリにはユーザーの未コミット変更があり得る。対象差分と重ならずfast-forwardで保持できる既存変更は拒否理由にせず、復元・コミット・stashしない。対象差分と衝突する変更は停止理由にする。レビューは部署をまとめる担当 {} がこの独立runで行い、上司やCoSで重複レビューしない。合格すると制御プレーンがマージ・release・verifyまで実行し、最終デプロイだけ人が押す。要件や権限などユーザーに確認しないと判断できない場合は、理由の先頭に [needs-human] と具体的な質問を含める。技術的な不備だけなら部署内で差し戻す。自分でmergeやdeploy、実装変更はしない。",path.display(),default_branch,base,head,branch,department,base=base,head=head) });
    let d = Delivery {
        task_id: task.id,
        project_id,
        repo_id: row.id,
        repo: row.name,
        branch,
        base,
        head,
        target_sha: None,
        reviewed_sha: None,
        merge_candidate_sha: None,
        default_branch,
        department,
        review_run: review_run.into(),
        worker_run: worker_run.into(),
        criterion_idx,
        decision: None,
        state: DeliveryState::Reviewing,
        detail: "部署のレビュアーが実装とマージ可否を確認中です".into(),
        release: None,
        prepare_failure: None,
        prepare_pid: None,
        notification: None,
        pushed_at: None,
        push_error: None,
    };
    if !store.delivery_save(old.as_ref(), &d)? {
        return Err(StoreError::Invalid(
            "delivery review changed concurrently".into(),
        ));
    }
    Ok(Some(d))
}

#[cfg(test)]
mod tests;

/// 閉じる理由。昇格の確認は呼び出し側が行う。
#[derive(Debug, Clone)]
pub enum PrepareFailureClose {
    WaitRelease,
    Dismissed { note: String },
    Promoted { release: String },
}

pub fn prepare_failure_conflict(task: TaskId) -> crate::OpsError {
    crate::OpsError::InvalidState {
        id: task,
        context: "prepare failure changed or is not open".into(),
        action: "closed".into(),
    }
}

/// 書き込み transaction の外で検証し、通常操作と CoS が同じ CAS の入力を使う。
pub fn prepare_close_prepare_failure(
    store: &SqliteStore,
    task: TaskId,
    release: &str,
    close: PrepareFailureClose,
    by: &str,
    now: time::OffsetDateTime,
) -> Result<(Delivery, Delivery, Event), crate::OpsError> {
    let row = store.get(task)?.ok_or(crate::OpsError::NotFound(task))?;
    let previous = store
        .delivery_get(task)?
        .ok_or_else(|| prepare_failure_conflict(task))?;
    let failure = previous
        .open_prepare_failure()
        .filter(|f| f.release == release)
        .filter(|_| row.status == task_core::Status::Done)
        .ok_or_else(|| prepare_failure_conflict(task))?;
    let (reason, promoted, note) = match close {
        PrepareFailureClose::WaitRelease => (
            task_core::PrepareFailureCloseReason::WaitRelease,
            None,
            None,
        ),
        PrepareFailureClose::Dismissed { note } => {
            if note.trim().is_empty() {
                return Err(crate::OpsError::Validation(
                    "dismissed requires a non-empty note".into(),
                ));
            }
            (
                task_core::PrepareFailureCloseReason::Dismissed,
                None,
                Some(note),
            )
        }
        PrepareFailureClose::Promoted { release } => (
            task_core::PrepareFailureCloseReason::Promoted,
            Some(release),
            None,
        ),
    };
    let event = Event::DeliveryPrepareFailureClosed {
        head: failure.head.clone(),
        reason,
        by: by.into(),
        release: promoted.clone(),
        note: note.clone(),
    };
    let mut next = previous.clone();
    if let Some(failure) = next.prepare_failure.as_mut() {
        failure.closed = Some(task_core::PrepareFailureClosed {
            at: now,
            reason,
            by: by.into(),
            release: promoted,
            note,
        });
    }
    Ok((previous, next, event))
}

#[allow(clippy::too_many_arguments)]
pub fn close_prepare_failure_via(
    store: &SqliteStore,
    writes: &dyn crate::op_writes::OpWrites,
    task: TaskId,
    release: &str,
    close: PrepareFailureClose,
    by: &str,
    now: time::OffsetDateTime,
) -> Result<Delivery, crate::OpsError> {
    let (previous, next, event) =
        prepare_close_prepare_failure(store, task, release, close, by, now)?;
    if !writes.delivery_save(Some(&previous), &next, &[event])? {
        return Err(prepare_failure_conflict(task));
    }
    Ok(next)
}

pub fn close_prepare_failure(
    store: &SqliteStore,
    task: TaskId,
    release: &str,
    close: PrepareFailureClose,
    by: &str,
    now: time::OffsetDateTime,
) -> Result<Delivery, crate::OpsError> {
    close_prepare_failure_via(
        store,
        &crate::op_writes::PlainWrites(store),
        task,
        release,
        close,
        by,
        now,
    )
}

#[cfg(test)]
#[path = "delivery/prepare_failure_inbox_tests.rs"]
mod prepare_failure_inbox_tests;
