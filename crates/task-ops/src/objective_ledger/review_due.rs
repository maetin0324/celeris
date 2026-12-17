//! ADR 2026-12-16-objective-decision-loop 付記 A5 (3): 定期の見直し（`cos_review` の入力）の節「再評価の来た保留」。

use task_core::store::{SqliteStore, StoreError};
use time::OffsetDateTime;

/// 節「再評価の来た保留」の行。
pub fn review_due_lines(
    _store: &SqliteStore,
    _now: OffsetDateTime,
) -> Result<Vec<String>, StoreError> {
    Ok(Vec::new())
}
