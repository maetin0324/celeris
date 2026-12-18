//! ADR 2026-12-16-objective-decision-loop D5・付記 A12-6: 受信箱の各件に、CoS がその件をどこへ回したか（`route`）と、
//! 人に送る速さ（`urgency`）・次の集約の時刻（`digest_at`）を足す。外部の運用者の台本はこれを読み、人に届く件
//! （`escalation`・`fallback`）を拾わない（同じ件を人と外部の運用者に二重に届けない）。
//!
//! 宛先の判定は作らない: `route` は `cos_notification_routes.route`（ADR 2026-11-12-cos-triage-scope D2 の
//! `EscalationPacket.to` が決めた経路の行）、`urgency` は `task_core::notify::urgency_of`、`digest_at` は
//! `task_core::notify::next_digest_at` をそのまま読む。人の受信箱の判定（`task_ops::human_inbox`）は変えない。

use schemars::JsonSchema;
use serde::Serialize;
use task_core::SqliteStore;
use task_core::cron::CronSchedule;
use task_core::notify::{Urgency, next_digest_at, urgency_of};
use task_ops::human_inbox::InboxItem;
use time::format_description::well_known::Rfc3339;

use crate::problem::{ApiProblem, store_problem};

/// ADR-0133 D2 の受信箱項目の共通形（`task_ops::human_inbox::InboxItem`）に A12-6 の 3 欄を足したもの。
/// `GET /api/v1/inbox/items` と `GET /api/v1/inbox/items/{id}` の 1 件（API の型名は `InboxItem`）。
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "InboxItem")]
pub struct InboxItemView {
    #[serde(flatten)]
    pub item: InboxItem,
    /// The `cos_notification_routes.route` of the item's current revision: `escalation` (CoS sent it to
    /// the person), `fallback` (sent to the person because CoS did not decide in time) or `operator`
    /// (only for the external operator; never sent). Null while CoS has not routed it.
    pub route: Option<String>,
    /// How the outbox row of the item is sent (`task_core::notify::urgency_of`): `daily` in the digest,
    /// `immediate` on the next tick. Null without an outbox row (unrouted or `operator`).
    pub urgency: Option<Urgency>,
    /// RFC 3339: when the digest sends the unsent `daily` row (`next_digest_at` over `[notify]
    /// digest_schedule`, UTC). Null when `immediate`, already sent, or without an outbox row.
    pub digest_at: Option<String>,
}

/// 各件に経路・速さ・集約の時刻を足す（順は変えない）。件の鍵は dispatcher の取り込みと同じ
/// `(kind, id, created_at)`（`cos_chat::triage::inbox_source`）。
pub(crate) fn with_routes(
    store: &SqliteStore,
    schedule: &CronSchedule,
    items: Vec<InboxItem>,
) -> Result<Vec<InboxItemView>, ApiProblem> {
    let sources: Vec<(&str, &str, &str)> = items
        .iter()
        .map(|i| (i.kind.as_str(), i.id.as_str(), i.created_at.as_str()))
        .collect();
    let routes = store
        .notification_routes_of(&sources)
        .map_err(store_problem)?;
    items
        .into_iter()
        .zip(routes)
        .map(|(item, found)| {
            let (route, row) = found.map_or((None, None), |f| (Some(f.route), f.notification));
            let urgency = row.as_ref().map(urgency_of);
            let digest_at = match row {
                Some(row) if urgency == Some(Urgency::Daily) && row.sent_at.is_none() => {
                    next_digest_at(schedule, row.created_at)
                        .map_err(|e| ApiProblem::internal(format!("digest_schedule: {e}")))?
                        .map(|at| at.format(&Rfc3339))
                        .transpose()
                        .map_err(|e| ApiProblem::internal(format!("digest_at: {e}")))?
                }
                _ => None,
            };
            Ok(InboxItemView {
                item,
                route,
                urgency,
                digest_at,
            })
        })
        .collect()
}
