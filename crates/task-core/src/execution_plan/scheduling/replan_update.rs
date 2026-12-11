//! ADR-0079 付記（2026-12-10）1.・11.: replan が書き換える既存の行の指示（`SqliteStore::execution_plan_replan_tx` の
//! `updated_work_units`）。外で組んだ行のうち store が使う欄と、明示の操作を分けて渡す。store は書き込みの transaction の中で
//! id で読み直した行に [`ReplanUpdate::onto`] で当てて書く（外で読んだ行の他の欄で、読みと書きの間に別の writer が書いた値を
//! 書き戻さない）。

use super::WorkUnitRow;

/// replan が既存の行に当てる明示の操作。外で読んだ行の欄（`None` など）から推さず、replan（`task_ops::execution::plan_replan`）が
/// 決めた指示として渡す。[`ReplanOps::apply`] は replan が組む行（止めと依存の検査が読む採用後の行）と、書き込みの transaction の
/// 中で読み直した行の両方に同じ形で当てる。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReplanOps {
    /// 窓の作り直し（ADR-0072 D17）: `runs`・`continuations`・`retries` を 0、`last_run_id` を `None`。
    pub reset_window: bool,
    /// 依存の変わった葉の作り直し（ADR 2026-10-20-replan-dep-change-wu-rebase D1/D2）: `branch`・`base_commit`・
    /// `head_commit` を消し、`rebase_pending` を立てる。
    pub rebase: bool,
    /// 子の結び付きの解除（ADR-0079 D9・付記 2026-12-09 6.）: `child_task_id`・`head_commit`・`base_commit` を消す。
    pub unlink_child: bool,
}

impl ReplanOps {
    /// 行 `row` に明示の操作を当てる。
    pub fn apply(self, row: &mut WorkUnitRow) {
        if self.reset_window {
            row.runs = 0;
            row.continuations = 0;
            row.retries = 0;
            row.last_run_id = None;
        }
        if self.rebase {
            row.branch = None;
            row.base_commit = None;
            row.head_commit = None;
            row.rebase_pending = true;
        }
        if self.unlink_child {
            row.child_task_id = None;
            row.head_commit = None;
            row.base_commit = None;
        }
    }
}

/// replan が書き換える既存の行。`row` は外で組んだ行で、使うのは id と、計画の欄（`plan_id`・`seq`・`kind`・`depends_on`・
/// `phase`・`spec`・`needs_decisions`）・状態（`status`・`blocked_reason`・`updated_at`）だけ。`ops` は明示の操作。他の欄
/// （`child_task_id`・`head_commit`・`lease_run_id`・`lease_expires_at`・`integrated_commit` など）は、書き込みの transaction の
/// 中で id で読み直した行の値を書く。
#[derive(Debug, Clone)]
pub struct ReplanUpdate {
    pub row: WorkUnitRow,
    pub ops: ReplanOps,
}

impl ReplanUpdate {
    /// `current`（書き込みの transaction の中で id で読み直した行）に、`row` の計画の欄・状態と `ops` を当てた行。
    pub fn onto(&self, mut current: WorkUnitRow) -> WorkUnitRow {
        let row = &self.row;
        current.plan_id = row.plan_id.clone();
        current.seq = row.seq;
        current.kind = row.kind;
        current.depends_on = row.depends_on.clone();
        current.phase = row.phase.clone();
        current.spec = row.spec.clone();
        current.needs_decisions = row.needs_decisions.clone();
        current.status = row.status;
        current.blocked_reason = row.blocked_reason;
        current.updated_at = row.updated_at.clone();
        self.ops.apply(&mut current);
        current
    }
}
