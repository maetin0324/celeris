//! daemon の notifier tick（`tick_loop`）の 1 回分: outbox の行から次の 1 通を作り、webhook に POST し、結果を記録する。
//!
//! `#[path]` で読む。この module の親（読む側の module）に `notify`（`celeris::notify`）が要る。時計は呼び手が渡す。
//! 読み手: `cos_delivery_suite`・`root_done_summary.rs`・`credential_wait_notify.rs`・celeris の unit 試験
//! `daemon::classify_tick::e2e`。

use std::path::Path;

use task_core::{Notification, SqliteStore};
use task_ops::view::ViewContext;
use time::OffsetDateTime;

use super::notify::{self, NotifyConfig, SendBatch, SendResult};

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
        let recheck = notify::triage::SourceRecheck::new(self.store, self.db, self.view, None, now);
        let next =
            notify::outbound::next_message(&recheck, self.config, pending).expect("next message");
        let record = |result: &SendResult| {
            notify::record(self.store, pending, result, now).expect("record");
        };
        next.failed.iter().for_each(record);
        let batch = next.batch?;
        let client = notify::client().expect("client");
        let outcome = notify::post_webhook(&client, self.url, &batch.content).await;
        record(&SendResult {
            ids: batch.ids.clone(),
            outcome,
        });
        Some(batch)
    }
}
