//! ADR 2026-12-16-reviewer-infra-backoff: reviewer run 自身の基盤の失敗で延期した review を、次に始めるまでの待ち。
//!
//! 待ちはどこにも保存せず、延期の event から毎回導く（D2）。回数は上限（`max_reviewer_retries`）と同じ数え方
//! （[`task_ops::derive::reviewer_infra_deferrals`]）、起点は最後の延期の event の `ts`。daemon を入れ替えても同じ時刻になる。
//! 呼び元（`spawn_review`）は review の per-task file lock を取った後に呼ぶ。この module は `dispatcher` module を使わない。

use std::time::Duration;

use task_core::{BackoffCause, SqliteStore, StoreError, TaskId, TaskWait};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// D1: `[review] reviewer_backoff_base_secs`・`reviewer_backoff_max_secs`。n 回目の延期の後の待ちは `min(base × 2^(n-1), max)`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewerBackoff {
    pub base: Duration,
    pub max: Duration,
}

impl ReviewerBackoff {
    pub const fn from_secs(base: u64, max: u64) -> Self {
        Self {
            base: Duration::from_secs(base),
            max: Duration::from_secs(max),
        }
    }

    /// `task_id` の review を待たせる理由と終わりの時刻（D4）。延期が無いか、待ちが明けていれば `None`。
    pub(crate) fn wait(
        &self,
        store: &SqliteStore,
        task_id: TaskId,
        now: OffsetDateTime,
    ) -> Result<Option<TaskWait>, StoreError> {
        let events = store.events_for(task_id)?;
        let Some((count, seq)) = task_ops::derive::reviewer_infra_deferrals(&events) else {
            return Ok(None);
        };
        // `after_seq` はその seq を含まない。
        let row = store.event_rows_for(task_id, seq.checked_sub(1), 1)?.pop();
        let deferred_at = row.and_then(|r| OffsetDateTime::parse(&r.ts, &Rfc3339).ok());
        let Some(deferred_at) = deferred_at else {
            // `ts` は store が付ける RFC 3339。読めなければ待ちの終わりを決められないので、止め続けずに始める。
            tracing::warn!(%task_id, seq, "reviewer infra deferral has no readable timestamp; not waiting");
            return Ok(None);
        };
        let until = deferred_at + task_ops::derive::retry_backoff(self.base, self.max, count);
        Ok((now < until).then(|| TaskWait::Backoff {
            until: until.format(&Rfc3339).unwrap_or_default(),
            cause: BackoffCause::ReviewerInfra,
        }))
    }
}
