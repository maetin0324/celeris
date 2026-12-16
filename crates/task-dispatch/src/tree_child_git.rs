//! ADR 2026-12-13-tick-git-nfs-stall §29: 木の子の git（子の作業場所の基点 `tree.base_commit` と、done の子の作業ツリーに残った変更の
//! commit）を tick の外の worker で走らせる。
//!
//! 入口（`Dispatcher::reconcile_tree_units` の子の生成と子の done の写し）は unit ごとに [`OffTickAnswers::take_or_start`] で答えを取る。
//! 答えが無ければその unit は見送り（行は今の状態のまま）、答えが揃った後の tick が今までと同じ判断で行を書く。仕事（DB から決まる
//! 入力）が変われば答えを捨ててやり直す（古い答えで書かない）。答えは DB に書かないので、daemon が入れ替わったら次の daemon が
//! 最初からやり直す（基点は読むだけ、commit は残った変更が無ければ作らず今の HEAD を返すので、二重の commit にならない）。
//! この module は `dispatcher` を使わない（`dispatcher` → ここ の一方向）。

use std::path::PathBuf;

use task_core::TaskId;
use task_worker::local_worktree::LocalWorktree;

use crate::offtick_answers::{OffTickAnswers, OffTickJob};

/// 子の作業場所の基点の worker と答え（鍵は kind task の unit の id）。
pub(crate) type ChildBases = OffTickAnswers<String, ChildBaseJob>;
/// done の子の commit の worker と答え（鍵は kind task の unit の id）。
pub(crate) type ChildCommits = OffTickAnswers<String, ChildCommitJob>;

/// 木の子の git の worker（`ExecutionCoordination` の欄。process の中だけ）。
#[derive(Debug, Default)]
pub(crate) struct TreeChildGit {
    pub(crate) bases: ChildBases,
    pub(crate) commits: ChildCommits,
}

impl TreeChildGit {
    /// 答えを待っているか（`TickReport::offtick_pending`）。
    pub(crate) fn pending(&mut self) -> bool {
        self.bases.pending() | self.commits.pending()
    }

    /// unit `unit` の子の基点の答え。`None` は答えがまだ無い（worker が走っている・起こした。その unit は見送る）。worker の起動の
    /// 失敗・panic は warn を出して `None`（次の tick に起こし直す）。`wait_here` は §24（本番は常に `false`）。
    pub(crate) fn base(
        &mut self,
        unit: &task_core::WorkUnitRow,
        job: ChildBaseJob,
        wait_here: bool,
    ) -> Option<Result<Option<String>, String>> {
        match self.bases.take_or_start(&unit.id, job, wait_here)? {
            Ok(base) => Some(base.map(Some)),
            Err(e) => {
                tracing::warn!(work_unit = %unit.key, error = %e, "could not read the child task's base off the tick; retrying on a later tick");
                None
            }
        }
    }

    /// unit `unit` の done の子 `child` の commit の答え。子の作業場所 `workspaces` が無ければ git を起こさずに空の答え。`None` と
    /// `wait_here` は [`Self::base`] と同じ。
    pub(crate) fn commit(
        &mut self,
        unit: &task_core::WorkUnitRow,
        child: &task_core::Task,
        workspaces: Option<task_worker::TaskWorkspaces>,
        wait_here: bool,
    ) -> Option<ChildCommit> {
        let Some(workspaces) = workspaces else {
            return Some(ChildCommit::default());
        };
        let job = ChildCommitJob {
            child_id: child.id,
            title: child.title.clone(),
            child_updated_at: child.updated_at,
            workspaces,
        };
        match self.commits.take_or_start(&unit.id, job, wait_here)? {
            Ok(answer) => Some(answer),
            Err(e) => {
                tracing::warn!(child_id = %child.id, work_unit = %unit.key, error = %e, "could not commit the child task's changes off the tick; retrying on a later tick");
                None
            }
        }
    }
}

/// ADR-0079 D6: kind task の unit から作る子の worktree の基点を読む仕事。親の Task の worktree を用意してから、同じ段階の
/// 依存先があれば `integration::dependency_base`、無ければ親の task ブランチの HEAD を読む。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChildBaseJob {
    pub(crate) parent_id: TaskId,
    /// 親の先頭の git リポジトリ（元のリポジトリ）。
    pub(crate) source: PathBuf,
    /// 親の Task の worktree（段階の基点のブランチ）。
    pub(crate) task_worktree: LocalWorktree,
    /// 同じ段階の依存先の unit の行。
    pub(crate) intra_dep: Option<task_core::WorkUnitRow>,
    pub(crate) branch_prefix: String,
    /// 答えの鮮度: unit の計画の id と、その task の統合 WU の `(id, 状態, 統合の HEAD)` の列。計画の差し替えと、親のブランチを
    /// 進める段の統合の完了で変わる（古い基点で子を作らない）。
    pub(crate) plan_id: String,
    pub(crate) integrations: Vec<(String, task_core::WorkUnitStatus, Option<String>)>,
}

impl ChildBaseJob {
    /// 親 `parent_id` の作業場所 `workspaces`（WU の worktree を持たない親は `None`）の先頭の git リポジトリで、unit `unit` の子の
    /// 基点を読む仕事。同じ段階の依存先は `units` から引く。親が git の worktree を持たなければ `None`（子もブランチを持たない。D5）。
    pub(crate) fn of(
        parent_id: TaskId,
        workspaces: Option<task_worker::TaskWorkspaces>,
        unit: &task_core::WorkUnitRow,
        units: &[task_core::WorkUnitRow],
        branch_prefix: &str,
    ) -> Option<Self> {
        let (source, task_worktree) = workspaces?
            .repos
            .into_iter()
            .find_map(|r| r.worktree.map(|wt| (r.source, wt)))?;
        let intra_dep = unit.depends_on.iter().find_map(|d| {
            units
                .iter()
                .find(|u| &u.key == d && u.phase.is_some() && u.phase == unit.phase)
        });
        Some(Self {
            parent_id,
            source,
            task_worktree,
            intra_dep: intra_dep.cloned(),
            branch_prefix: branch_prefix.to_string(),
            plan_id: unit.plan_id.clone(),
            integrations: units
                .iter()
                .filter(|u| u.kind == task_core::WorkUnitKind::Integrate)
                .map(|u| (u.id.clone(), u.status, u.integrated_commit.clone()))
                .collect(),
        })
    }
}

impl OffTickJob for ChildBaseJob {
    const WHAT: &'static str = "tree child base";
    /// 基点の sha。`Err` は子を作れない理由（unit を `failed` にする。今までと同じ文）。
    type Answer = Result<String, String>;

    fn run(&self) -> Self::Answer {
        // 親の task ブランチ（段階の基点）を先に用意する（段階の unit が子だけのときはまだ無い）。
        self.task_worktree
            .ensure_blocking()
            .map_err(|e| format!("cannot prepare the parent's worktree: {e}"))?;
        let branch = &self.task_worktree.branch;
        match &self.intra_dep {
            Some(dep) => crate::integration::dependency_base(
                &self.source,
                &self.parent_id.to_string(),
                dep,
                branch,
                &self.branch_prefix,
            ),
            None => crate::integration::rev_parse(&self.source, &format!("refs/heads/{branch}"))
                .ok_or_else(|| format!("the parent's task branch {branch} does not exist")),
        }
    }
}

/// ADR-0079 D6: done になった子の worktree に残った変更を commit する仕事（WU の完了時と同じ `integration::commit_all`、
/// メッセージ `task/<child_id>: <title>`）。commit の前に各 worktree の HEAD を読む（写しを書けなかったら取り消す基点）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChildCommitJob {
    pub(crate) child_id: TaskId,
    pub(crate) title: String,
    /// 子の行を最後に変えた時刻（reopen の後にまた done になった子は答えを作り直す）。
    pub(crate) child_updated_at: time::OffsetDateTime,
    pub(crate) workspaces: task_worker::TaskWorkspaces,
}

/// [`ChildCommitJob`] の答え（子の作業場所が無ければ空）。
#[derive(Debug, Clone, Default)]
pub(crate) struct ChildCommit {
    /// commit の前の各 worktree の HEAD（`integration::uncommit_since` に渡す）。
    pub(crate) before: crate::integration::MadeCommits,
    /// 子のブランチと、先頭の git リポジトリのその HEAD（子がブランチを持たなければ `None`）。
    pub(crate) commit: Option<(String, String)>,
}

impl OffTickJob for ChildCommitJob {
    const WHAT: &'static str = "tree child commit";
    type Answer = ChildCommit;

    fn run(&self) -> Self::Answer {
        let before = crate::integration::worktree_heads(Some(&self.workspaces));
        let mut first: Option<(String, String)> = None;
        for repo in &self.workspaces.repos {
            let Some(wt) = &repo.worktree else {
                continue;
            };
            // 子の worktree が既に無ければブランチの HEAD を元のリポジトリで引く。
            let head = if wt.dir.is_dir() {
                crate::integration::commit_child_worktree(
                    &wt.dir,
                    self.child_id,
                    &self.title,
                    &repo.name,
                )
            } else {
                crate::integration::rev_parse(&wt.repo, &format!("refs/heads/{}", wt.branch))
            };
            if let Some(head) = head {
                first.get_or_insert((wt.branch.clone(), head));
            }
        }
        ChildCommit {
            before,
            commit: first,
        }
    }
}
