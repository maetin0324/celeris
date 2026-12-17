//! CoS outbox rendering and the final, deterministic source check.
use std::cell::OnceCell;
use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use task_core::chat::triage::CosTriageSource;
use task_core::{Notification, NotificationKind, SqliteStore};
use task_ops::daemon::DaemonSnapshot;
use task_ops::human_inbox::{HumanInbox, InboxKind};
use task_ops::view::ViewContext;
use time::OffsetDateTime;

use super::{CONTENT_MAX_CHARS, NotifyConfig, clip, excerpt};

/// A missing or invalid web URL is a visible configuration failure, never a sent notification.
pub const NO_WEB_URL: &str = "notify.web_base_url is missing or invalid";

/// One outbox row's structured packet (`task_api::cos::inbox` for an escalation, the dispatcher's
/// `fallback_body` for a fallback). Only these fields enter Discord, whichever text shows them.
/// `shrink` divides every field's limit (1 = the limits of a message of its own).
pub(super) struct Packet {
    kind: NotificationKind,
    value: Value,
}

impl Packet {
    pub(super) fn read(row: &Notification) -> Result<Self, &'static str> {
        if !matches!(
            row.kind,
            NotificationKind::CosEscalation | NotificationKind::CosFallback
        ) {
            return Err("unsupported outbound route");
        }
        let value = serde_json::from_str(&row.body).map_err(|_| "invalid CoS outbox packet")?;
        Ok(Self {
            kind: row.kind,
            value,
        })
    }

    pub(super) fn field(&self, name: &str) -> &str {
        text_of(&self.value, name)
    }

    /// ADR 2026-10-22-cos-fixed-threads D3: the heading says which CoS (general or the project's)
    /// is asking.
    pub(super) fn heading(&self) -> String {
        let heading = match self.kind {
            NotificationKind::CosFallback => "CoS 不在のため直接通知",
            _ if !self.field("headline").is_empty() => self.field("headline"),
            _ => "CoS から判断のお願い",
        };
        let cos = self.field("cos");
        if cos.is_empty() {
            heading.to_owned()
        } else {
            format!("{} {heading}", excerpt(cos, 80))
        }
    }

    /// The choices as (`key: label`, consequence). A fallback carries the source's plain strings.
    pub(super) fn options(&self, shrink: usize) -> Vec<(String, String)> {
        let options = self.value.get("options").and_then(Value::as_array);
        options
            .into_iter()
            .flatten()
            .take(8)
            .map(|x| match x.as_str() {
                Some(plain) => (excerpt(plain, 90 / shrink), String::new()),
                None => (
                    format!(
                        "{}: {}",
                        excerpt(text_of(x, "key"), 32),
                        excerpt(text_of(x, "label"), 90 / shrink)
                    ),
                    excerpt(text_of(x, "consequence"), 120 / shrink),
                ),
            })
            .collect()
    }

    /// D3: 推奨なしは null と理由。理由があれば推奨なしでも落とさない。fallback の推奨は元の待ちのもので、
    /// 誰の推奨かを書いた文（`recommendation_text`）をそのまま出す。
    pub(super) fn recommendation(&self, shrink: usize) -> String {
        let stated = self.field("recommendation_text");
        let recommended = self.field("recommended");
        let reason = self.field("recommendation_reason");
        if !stated.is_empty() {
            excerpt(stated, 180 / shrink)
        } else if recommended.is_empty() && reason.is_empty() {
            "CoS の推奨なし".to_string()
        } else if recommended.is_empty() {
            format!("CoS の推奨なし（{}）", excerpt(reason, 180 / shrink))
        } else if reason.is_empty() {
            excerpt(recommended, 60)
        } else {
            format!(
                "{}（{}）",
                excerpt(recommended, 60),
                excerpt(reason, 180 / shrink)
            )
        }
    }

    /// The absolute link to the item. The URL is supplied by the daemon; the worker cannot provide
    /// an external host.
    pub(super) fn link(&self, config: &NotifyConfig) -> Result<String, &'static str> {
        let base = config.base_url().ok_or(NO_WEB_URL)?;
        let parsed = reqwest::Url::parse(base).map_err(|_| NO_WEB_URL)?;
        if !matches!(parsed.scheme(), "http" | "https")
            || parsed.host_str().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err(NO_WEB_URL);
        }
        let path = self.field("web_path");
        if !path.starts_with('/') || path.starts_with("//") || path.contains(['\r', '\n']) {
            return Err("invalid CoS web path");
        }
        Ok(format!("{base}{path}"))
    }
}

fn text_of<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).unwrap_or("")
}

/// `body` cut so that `suffix` (the link) is never cut and the whole stays within `max` characters.
pub(super) fn keep_suffix(body: &str, suffix: &str, max: usize) -> Result<String, &'static str> {
    let room = max.saturating_sub(suffix.chars().count());
    if room == 0 {
        return Err("CoS web link is too long");
    }
    Ok(clip(body, room) + suffix)
}

/// The text of one immediate row, sent as a message of its own. Daily rows are shown by
/// [`super::digest::render`].
pub fn render(row: &Notification, config: &NotifyConfig) -> Result<String, &'static str> {
    let packet = Packet::read(row)?;
    let link = packet.link(config)?;
    let options: Vec<String> = packet.options(1).into_iter().map(|(o, _)| o).collect();
    let options = if options.is_empty() {
        "web で回答".to_owned()
    } else {
        options.join(" / ")
    };
    let blocking = packet.field("blocking");
    let mut body = format!(
        "{}\n要点: {}\n選択肢: {}\n推奨: {}\n止まっている範囲: {}",
        packet.heading(),
        excerpt(packet.field("summary"), 350),
        excerpt(&options, 500),
        packet.recommendation(1),
        if blocking.is_empty() {
            "元の待ち"
        } else {
            blocking
        },
    );
    // ADR 2026-10-30-cos-review-open-waits D3: where the item comes from and what an answer does.
    for (label, name, max) in [
        ("背景", "background", 300),
        ("答えると", "on_answer", 200),
        ("不在理由", "unavailable_reason", 180),
    ] {
        let text = packet.field(name);
        if !text.is_empty() {
            body.push_str(&format!("\n{label}: {}", excerpt(text, max)));
        }
    }
    keep_suffix(
        &body,
        &format!("\n{link}\n回答はリンク先で"),
        CONTENT_MAX_CHARS,
    )
}

fn db(db: &Path) -> Result<Connection, String> {
    Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())
}

/// The source of a CoS outbound row, checked immediately before POST.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceCheck {
    /// The same revision is still unresolved.
    Live,
    /// Closed, superseded by a newer revision, or never linked.
    Resolved,
    /// ADR 2026-10-29-stagnation-triage-notify-wiring D2: a stagnation kind and no stagnation
    /// snapshot. Not knowing is neither live nor resolved.
    Unknown,
}

/// What the tick does with a CoS outbound row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sendable {
    Send,
    /// Marked superseded in the same transaction (and the item resolved if its source closed).
    Withdrawn,
    /// Left pending, untouched: the source could not be checked (stagnation unknown).
    Held,
}

impl Sendable {
    pub fn is_send(self) -> bool {
        self == Sendable::Send
    }
}

/// The check of CoS outbound rows immediately before one POST. The rows of one digest are checked
/// against the same derived inbox, which is read at most once (it walks every task).
pub struct SourceRecheck<'a> {
    store: &'a SqliteStore,
    db_path: &'a Path,
    view: &'a ViewContext,
    /// The daemon's stagnation check (`Dispatcher::stagnation_snapshot`); the stagnation kinds are
    /// `Unknown` without it, never `Resolved`.
    snapshot: Option<&'a DaemonSnapshot>,
    pub(super) now: OffsetDateTime,
    inbox: OnceCell<HumanInbox>,
}

impl<'a> SourceRecheck<'a> {
    pub fn new(
        store: &'a SqliteStore,
        db_path: &'a Path,
        view: &'a ViewContext,
        snapshot: Option<&'a DaemonSnapshot>,
        now: OffsetDateTime,
    ) -> Self {
        Self {
            store,
            db_path,
            view,
            snapshot,
            now,
            inbox: OnceCell::new(),
        }
    }

    fn inbox(&self) -> Result<&HumanInbox, String> {
        if let Some(inbox) = self.inbox.get() {
            return Ok(inbox);
        }
        let inbox = task_ops::human_inbox::human_inbox(
            self.store,
            self.snapshot,
            self.view,
            self.now,
            &|_, _| Vec::new(),
        )
        .map_err(|e| e.to_string())?;
        Ok(self.inbox.get_or_init(|| inbox))
    }

    /// Whether the source is still the same unresolved revision.
    fn source_unresolved(&self, row: &Notification) -> Result<SourceCheck, String> {
        let conn = db(self.db_path)?;
        let source: Option<(String, String, String)> = conn
            .query_row(
                "SELECT source_kind,source_key,source_revision FROM cos_inbox_items WHERE id=?1",
                [&row.key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((kind, key, revision)) = source else {
            return Ok(SourceCheck::Resolved);
        };
        // ADR 2026-11-12-discord-person-or-operator D1: the same checks as the fallback claim.
        if task_core::cos_revision::superseded(&conn, &row.key).map_err(|e| e.to_string())? {
            return Ok(SourceCheck::Resolved);
        }
        if kind == "notice" {
            // An unknown notice is not sent (nothing to point the person at).
            let open = task_core::feed::notice_revision_open(self.store, &key, &revision)
                .map_err(|e| e.to_string())?;
            return Ok(if open == Some(true) {
                SourceCheck::Live
            } else {
                SourceCheck::Resolved
            });
        }
        if self.snapshot.is_none() && InboxKind::is_stagnation_kind(&kind) {
            return Ok(SourceCheck::Unknown);
        }
        let live = self
            .inbox()?
            .items
            .iter()
            .any(|i| i.kind.as_str() == kind && i.id == key && i.created_at == revision);
        Ok(if live {
            SourceCheck::Live
        } else {
            SourceCheck::Resolved
        })
    }

    /// The store makes the final withdrawal atomic with the notification state.
    pub fn withdraw_if_resolved(&self, row: &Notification) -> Result<Sendable, String> {
        let check = self.source_unresolved(row)?;
        // Unknown is checked as live: an answered/observed/resolved item or a sent row is still
        // withdrawn by the store, but an open one is held instead of sent.
        let sendable = self
            .store
            .cos_triage_outbox_sendable(
                &row.id.to_string(),
                check != SourceCheck::Resolved,
                self.now,
            )
            .map_err(|e| e.to_string())?;
        Ok(match (sendable, check) {
            (false, _) => Sendable::Withdrawn,
            (true, SourceCheck::Unknown) => Sendable::Held,
            (true, _) => Sendable::Send,
        })
    }
}

/// Call once at daemon startup. Legacy unsent rows become CoS input and are
/// superseded in the same transaction as the cos_v1 route marker.
pub fn cutover(store: &SqliteStore, view: &ViewContext, now: OffsetDateTime) -> Result<(), String> {
    if store
        .cos_triage_route_version()
        .map_err(|e| e.to_string())?
        .as_deref()
        == Some("cos_v1")
    {
        return Ok(());
    }
    let inbox = task_ops::human_inbox::human_inbox(store, None, view, now, &|_, _| Vec::new())
        .map_err(|e| e.to_string())?;
    let mut initial: Vec<CosTriageSource> = inbox
        .items
        .iter()
        .map(|i| CosTriageSource {
            source_kind: i.kind.as_str().into(),
            source_key: i.id.clone(),
            source_revision: i.created_at.clone(),
            source_event_id: None,
            operation_id: None,
            summary: i.title.clone(),
            detail: String::new(),
            policy_version: "1".into(),
            task_id: i
                .task
                .iter()
                .chain(i.blocking.root.iter())
                .chain(i.blocking.tasks.iter())
                .map(|t| t.id.to_string())
                .next(),
        })
        .collect();
    let mut legacy = Vec::new();
    for row in store.notification_pending().map_err(|e| e.to_string())? {
        if matches!(
            row.kind,
            NotificationKind::CosEscalation | NotificationKind::CosFallback
        ) {
            continue;
        }
        let key = row.id.to_string();
        initial.push(CosTriageSource {
            source_kind: "legacy_notification".into(),
            source_key: key.clone(),
            source_revision: "1".into(),
            source_event_id: None,
            operation_id: None,
            summary: excerpt(&row.body, 120),
            detail: String::new(),
            policy_version: "1".into(),
            task_id: None,
        });
        legacy.push((
            key,
            "legacy_notification".into(),
            row.id.to_string(),
            "1".into(),
        ));
    }
    let head = store.latest_event_id().map_err(|e| e.to_string())?;
    store
        .cos_triage_cutover("events", &head.to_string(), &initial, &legacy, now)
        .map_err(|e| e.to_string())?;
    Ok(())
}
