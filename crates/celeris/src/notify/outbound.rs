//! outbox の行から次に送る 1 通を作る（daemon の notifier tick の判定。ADR 2026-12-16-objective-decision-loop A12-5）。
//!
//! 行の選択（`select_send`）→ 送信の直前の確認（`triage::SourceRecheck`）→ 文面（即時は `triage::render`、日次は
//! `digest::render`）の順。POST はしない（tick が `spawn_send` で送り、結果を `record` する）。

use task_core::notify::NotificationId;
use task_core::{Notification, NotificationKind};

use super::triage::{self, Sendable, SourceRecheck};
use super::{NotifyConfig, Selection, SendBatch, SendOutcome, SendResult, digest, select_send};

/// 1 tick 分の判定の結果。
#[derive(Debug, Default)]
pub struct NextMessage {
    /// 送る 1 通。無ければこの tick は送らない。
    pub batch: Option<SendBatch>,
    /// 文面を作れなかった行（送らず、失敗として記録する）。
    pub failed: Vec<SendResult>,
    /// 停滞の判定が分からず送れない行。分かるまで選ばない。
    pub held: Vec<NotificationId>,
}

/// `available`（古い順）から次の 1 通を作る。時計は `recheck` の `now`。
pub fn next_message(
    recheck: &SourceRecheck<'_>,
    config: &NotifyConfig,
    available: &[Notification],
) -> Result<NextMessage, String> {
    let mut next = NextMessage::default();
    let schedule = config.digest_cron()?;
    let failed = |id: NotificationId, reason: &str| SendResult {
        ids: vec![id],
        outcome: SendOutcome::Failed(reason.to_owned()),
    };
    match select_send(recheck.now, &schedule, available).map_err(|e| e.to_string())? {
        None => {}
        Some(Selection::Immediate(row)) => {
            if sendable(recheck, row, &mut next.held) {
                match triage::render(row, config) {
                    Ok(content) => {
                        next.batch = Some(SendBatch {
                            ids: vec![row.id],
                            content,
                        });
                    }
                    Err(reason) => next.failed.push(failed(row.id, reason)),
                }
            }
        }
        Some(Selection::Digest(mut rows)) => {
            rows.retain(|row| sendable(recheck, row, &mut next.held));
            let digest = digest::render(&rows, config);
            next.batch = digest.batch;
            next.failed = digest
                .failed
                .into_iter()
                .map(|(id, reason)| failed(id, reason))
                .collect();
        }
    }
    Ok(next)
}

/// 元の待ちがまだ開いているか。閉じていれば行は取り下げられる。確かめられない行は送らず残す（次の tick で見直す）。
fn sendable(
    recheck: &SourceRecheck<'_>,
    row: &Notification,
    held: &mut Vec<NotificationId>,
) -> bool {
    if row.kind == NotificationKind::RootDoneSummary {
        // root の完了の要約には元の待ちが無い（確かめると閉じた待ちと同じ扱いで取り下げてしまう）。
        return true;
    }
    match recheck.withdraw_if_resolved(row) {
        Ok(Sendable::Send) => true,
        Ok(Sendable::Withdrawn) => false,
        Ok(Sendable::Held) => {
            tracing::warn!(notification = %row.id, "notify: CoS wait held, stagnation check unknown");
            held.push(row.id);
            false
        }
        Err(error) => {
            tracing::warn!(notification = %row.id, %error, "notify: could not recheck CoS wait");
            false
        }
    }
}
