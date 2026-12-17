//! daemon の notifier tick（`tick_loop`）の 1 回分: outbox の行から次の 1 通を作り、webhook に POST し、結果を記録する。
//!
//! `#[path]` で読む。この module の親（読む側の module）に `notify`（`celeris::notify`）が要る。時計は呼び手が渡す。

use std::path::Path;

use task_core::{Notification, NotificationKind, SqliteStore};
use task_ops::view::ViewContext;
use time::OffsetDateTime;

use super::notify::{self, NotifyConfig, SendBatch, SendOutcome, SendResult};

pub struct Notifier<'a> {
    pub store: &'a SqliteStore,
    pub db: &'a Path,
    pub view: &'a ViewContext,
    pub config: &'a NotifyConfig,
    pub url: &'a str,
}

impl Notifier<'_> {
    /// `pending` から 1 通まで送る。送った 1 通（行の id と文面）を返す。
    pub async fn tick(&self, pending: &[Notification], now: OffsetDateTime) -> Option<SendBatch> {
        let batch = self.next(pending, now)?;
        let client = notify::client().expect("client");
        let outcome = notify::post_webhook(&client, self.url, &batch.content).await;
        self.record(pending, batch.ids.clone(), outcome, now);
        Some(batch)
    }

    fn record(
        &self,
        pending: &[Notification],
        ids: Vec<task_core::NotificationId>,
        outcome: SendOutcome,
        now: OffsetDateTime,
    ) {
        notify::record(self.store, pending, &SendResult { ids, outcome }, now).expect("record");
    }

    fn next(&self, pending: &[Notification], now: OffsetDateTime) -> Option<SendBatch> {
        let mut batch = notify::select_routes_batch(pending)?;
        let row = pending.iter().find(|n| batch.ids.contains(&n.id))?;
        if row.kind != NotificationKind::RootDoneSummary
            && !notify::triage::withdraw_if_resolved(self.store, self.db, self.view, None, row, now)
                .expect("recheck")
                .is_send()
        {
            return None;
        }
        match notify::triage::render(row, self.config) {
            Ok(content) => {
                batch.content = content;
                Some(batch)
            }
            Err(reason) => {
                self.record(pending, batch.ids, SendOutcome::Failed(reason.into()), now);
                None
            }
        }
    }
}
