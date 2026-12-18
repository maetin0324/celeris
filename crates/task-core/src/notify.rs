//! 通知の台帳（ADR-0037。migration 0008 / 0009）。「人の判断が要る」出来事を **1 回だけ** 知らせるための、
//! `(kind, key)` の重複排除だけを持つ小さな表。
//!
//! ここにあるのは型と SQL だけで、**何を知らせるかの判定は celeris（`celeris::notify`）にあり、
//! 送信（HTTP）もそこにある**。task-core はネットワークに出ない（ADR-0001 D2 / DESIGN 原則 1）。
//!
//! 表の読み書きは、この module の `impl SqliteStore` の固有 method にある（`report.rs` / `approval.rs` と同じ形）。
//!
//! `project_id`（migration 0009。ADR-0037 D6 / GUI 依頼 G13i-P1）: GUI が `milestone_ready` /
//! `secretary_reply` から案件へリンクを張れるように、判定（`celeris::notify::scan`）が候補を作った
//! 時点で分かっている案件 id をそのまま台帳に書く。応答時に途中目標から逆引きしない
//! （安い方: 書き込み時に 1 回決めるだけで済む）。

use rusqlite::{OptionalExtension, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use ulid::Ulid;

use crate::org::ProjectId;
use crate::store::{SqliteStore, StoreError, format_rfc3339, parse_rfc3339};

/// 送信を諦めるまでの試行回数（ADR-0037 D1「最大 3 回、以後は諦めて failed を記録」）。
pub const MAX_NOTIFY_ATTEMPTS: u32 = 3;

/// `[notify] discord_webhook_secret` の既定値（ADR-0037 D2）。
pub const DEFAULT_WEBHOOK_SECRET_ID: &str = "discord-webhook";

/// 1 件の通知の識別子（ULID）。
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
pub struct NotificationId(#[schemars(with = "String")] pub Ulid);

impl NotificationId {
    pub fn new() -> Self {
        Self(Ulid::new())
    }
}

impl Default for NotificationId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for NotificationId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::str::FromStr for NotificationId {
    type Err = ulid::DecodeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(Ulid::from_string(s)?))
    }
}

/// 判断待ち・返事・成果の引き渡し（ADR-0037 / ADR-0050）。進行中の細かな更新は通知しない。
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum NotificationKind {
    /// CoS explicitly escalated an unresolved source revision.
    CosEscalation,
    /// CoS was unavailable; deterministic direct fallback for an unresolved revision.
    CosFallback,
    /// ADR-0133 D6: new human decisions, batched into one webhook message.
    InboxNew,
    /// ADR-0133 D6: periodic summary of non-actionable notices.
    Digest,
    /// 途中目標に属する仕事がすべて終端になった（達成の判定と次の Go を人に求める）。`key` = 途中目標 id。
    MilestoneReady,
    /// 未決の認可の要求。`key` = 認可 id。
    ApprovalPending,
    /// タスクが `blocked`（人への質問）。`key` = task id:遷移番号。
    QuestionBlocked,
    /// 秘書レベル（level 0）の悪い知らせ。`key` = 報告 id。
    BadNews,
    /// 全体対話・継続中の案件に返事が付いた。`key` = message:message id。
    SecretaryReply,
    /// ADR-0053 D3（Phase 66）: クラスタの ssh master が落ち、鍵認証も失敗した（人の TOTP が要る）。
    /// `key` = クラスタ id（Dispatcher が outage ごとに 1 回だけ報告を作るので、同じ key の再送は
    /// 起きない。復旧して再び落ちれば `celeris::reports::record_cluster_login_needed_report` が
    /// 新しい報告 id を作り、`scan_cluster_login_needed` の `key`（報告 id）もそのぶん変わる）。
    ClusterLoginNeeded,
    /// ADR-0070 D1（Phase 116）: タスクが `failed` に遷移した。`key` = `task_id:updated_at`
    /// （同じタスクが後で再び failed になったときにも新しい key になるよう、遷移の時刻を含める）。
    TaskFailed,
    /// ADR-0074 D2.4（Phase F3 途中確認）: Task が工程の後の途中確認で止まった（`blocked(awaiting_human)`）。
    /// 質問ではない（`QuestionBlocked` は鳴らさない）。`key` = task id:遷移番号。
    PhaseCheckpoint,
    /// ADR-0079 D7（Phase R3a）: 人への決定の要求（木の中の位置 path 付き）。同じ run（計画の採用・worker の
    /// run）で出た複数は 1 通に束ねる（`key` = `plan:<plan_id>:decisions` / `run:<run_id>:decisions`、1 件なら
    /// `decision:<id>`）。未回答のまま 24 時間たったら 1 回だけ再通知する（`key` の先頭に `reminder:`）。
    DecisionRequested,
    /// ADR-0079 D8（Phase R3b）: root の計画が人の承認を待っている（`blocked(awaiting_plan_approval)`）。
    /// その計画の決定の要求は同じ 1 通に束ねる（`DecisionRequested` の `plan:<plan_id>:decisions` は鳴らさない）。
    /// `key` = `plan:<plan_id>:approval`。
    PlanApproval,
    /// ADR 2026-10-15-root-done-cos-summary D2: root task（parent なし・木の子でない・support でない）が done に
    /// 遷移した。CoS がまとめを root ごとの専用スレッドに書いた後（使えなければ決定的な短文の fallback で）1 回だけ
    /// 知らせる。`key` = `<task_id>:<done 遷移の seq>`（reopen 後の再 done は別 key）。
    RootDoneSummary,
}

impl NotificationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NotificationKind::CosEscalation => "cos_escalation",
            NotificationKind::CosFallback => "cos_fallback",
            NotificationKind::InboxNew => "inbox_new",
            NotificationKind::Digest => "digest",
            NotificationKind::MilestoneReady => "milestone_ready",
            NotificationKind::ApprovalPending => "approval_pending",
            NotificationKind::QuestionBlocked => "question_blocked",
            NotificationKind::BadNews => "bad_news",
            NotificationKind::SecretaryReply => "secretary_reply",
            NotificationKind::ClusterLoginNeeded => "cluster_login_needed",
            NotificationKind::TaskFailed => "task_failed",
            NotificationKind::PhaseCheckpoint => "phase_checkpoint",
            NotificationKind::DecisionRequested => "decision_requested",
            NotificationKind::PlanApproval => "plan_approval",
            NotificationKind::RootDoneSummary => "root_done_summary",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "cos_escalation" => Some(NotificationKind::CosEscalation),
            "cos_fallback" => Some(NotificationKind::CosFallback),
            "inbox_new" => Some(NotificationKind::InboxNew),
            "digest" => Some(NotificationKind::Digest),
            "milestone_ready" => Some(NotificationKind::MilestoneReady),
            "approval_pending" => Some(NotificationKind::ApprovalPending),
            "question_blocked" => Some(NotificationKind::QuestionBlocked),
            "bad_news" => Some(NotificationKind::BadNews),
            "secretary_reply" => Some(NotificationKind::SecretaryReply),
            "cluster_login_needed" => Some(NotificationKind::ClusterLoginNeeded),
            "task_failed" => Some(NotificationKind::TaskFailed),
            "phase_checkpoint" => Some(NotificationKind::PhaseCheckpoint),
            "decision_requested" => Some(NotificationKind::DecisionRequested),
            "plan_approval" => Some(NotificationKind::PlanApproval),
            "root_done_summary" => Some(NotificationKind::RootDoneSummary),
            _ => None,
        }
    }

    /// 判定の順（GUI と再送の順を決定的にするため）。
    pub const ALL: [NotificationKind; 15] = [
        NotificationKind::CosEscalation,
        NotificationKind::CosFallback,
        NotificationKind::InboxNew,
        NotificationKind::Digest,
        NotificationKind::MilestoneReady,
        NotificationKind::ApprovalPending,
        NotificationKind::QuestionBlocked,
        NotificationKind::BadNews,
        NotificationKind::SecretaryReply,
        NotificationKind::ClusterLoginNeeded,
        NotificationKind::TaskFailed,
        NotificationKind::PhaseCheckpoint,
        NotificationKind::DecisionRequested,
        NotificationKind::PlanApproval,
        NotificationKind::RootDoneSummary,
    ];
}

impl std::fmt::Display for NotificationKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `notifications` の 1 行。**webhook の URL は入らない**（秘密なので。ADR-0037 D3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Notification {
    pub id: NotificationId,
    pub kind: NotificationKind,
    /// 重複排除の鍵（途中目標 id / 認可 id / タスク id / 報告 id / 案件 id）。
    pub key: String,
    /// 送る文面（決定的な定型文）。
    #[serde(default)]
    pub body: String,
    /// GUI がリンクを作るための案件 id（ADR-0037 D6）。`milestone_ready` はその途中目標の案件、
    /// `secretary_reply` はその案件自身、他の種は `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub created_at: OffsetDateTime,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    #[schemars(with = "Option<String>")]
    pub sent_at: Option<OffsetDateTime>,
    /// POST を試した回数。
    pub attempts: u32,
    /// `None` = まだ決着していない（次の tick で再送）、`Some(true)` = 送れた、`Some(false)` = 諦めた。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    /// 最後の失敗の理由（URL・ホスト名は入れない）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Notification {
    /// まだ送れても諦めてもいない（次の tick で送る対象）。
    pub fn is_pending(&self) -> bool {
        self.ok.is_none()
    }

    /// これ以上試さない（`attempts` が上限に達した）。
    pub fn exhausted(&self) -> bool {
        self.attempts >= MAX_NOTIFY_ATTEMPTS
    }
}

// ---- ADR 2026-12-16-objective-decision-loop A12: 人への質問の即時と日次の集約 ----

/// A12-6: 受信箱の 1 件の `cos_notification_routes` の行（[`SqliteStore::notification_routes_of`]）。
#[derive(Debug, Clone, PartialEq)]
pub struct NotificationRoute {
    /// `escalation` | `fallback` | `operator`（migration 0124 の CHECK）。
    pub route: String,
    /// その経路の outbox の行。`operator` は行を作らないので `None`。
    pub notification: Option<Notification>,
}

/// 人への質問を届ける速さ（A12-1）。CoS の packet の `urgency` と outbox の本文 JSON の `urgency` で同じ綴り。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Urgency {
    /// 日次の集約で届ける（`[notify] digest_schedule`）。
    Daily,
    /// 次の tick で 1 件ずつ届ける（重大障害と期限切迫だけ。A12-3）。
    Immediate,
}

impl Urgency {
    pub fn as_str(self) -> &'static str {
        match self {
            Urgency::Daily => "daily",
            Urgency::Immediate => "immediate",
        }
    }
}

/// 期限がこれ以内なら kind によらず即時を許す（A12-3 の 1）。
pub const IMMEDIATE_DEADLINE_WINDOW: time::Duration = time::Duration::hours(24);

/// 即時を許す元の待ちの kind（`task_ops::human_inbox::InboxKind::as_str` の綴り。A12-3 の 2）。
/// disk の critical・宛先の無い task・lease と計画と案件の停滞・review の停止・cluster の鍵切れ。
/// どれも放置すると他の task が止まる障害。質問・決定・失敗などの通常の件は入れない（日次）。
pub const IMMEDIATE_SOURCE_KINDS: &[&str] = &[
    "disk_full",
    "unroutable",
    "stalled",
    "project_stalled",
    "review_resync_halted",
    "cluster_login",
];

/// outbox の 1 行を即時に送るか日次の集約に入れるか（A12-1）。即時は `CosEscalation`・`CosFallback` の
/// 本文 JSON の `urgency` が `"immediate"` のときだけ。root の完了の要約（平文）・欄の無い行・JSON で
/// ない行は日次（欄が無い = 日次が定義で、旧い行の互換分岐ではない）。本文 JSON を読むのはこの関数だけ。
pub fn urgency_of(row: &Notification) -> Urgency {
    if !matches!(
        row.kind,
        NotificationKind::CosEscalation | NotificationKind::CosFallback
    ) {
        return Urgency::Daily;
    }
    let immediate = serde_json::from_str::<serde_json::Value>(&row.body)
        .ok()
        .and_then(|body| {
            body.get("urgency")
                .and_then(serde_json::Value::as_str)
                .map(|u| u == Urgency::Immediate.as_str())
        })
        .unwrap_or(false);
    if immediate {
        Urgency::Immediate
    } else {
        Urgency::Daily
    }
}

/// 即時にするか（A12-3）。[`required_urgency`] の条件で、API の packet の検査と fallback の行が共に使う。
/// 期限（packet の `deadline_at`、fallback では元の待ちの `due_at`）まで 24 時間以内（過ぎた件を含む）か、
/// `source_kind` が [`IMMEDIATE_SOURCE_KINDS`] に入るときだけ真。
pub fn immediate_allowed(
    source_kind: &str,
    deadline: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> bool {
    deadline.is_some_and(|d| d - now <= IMMEDIATE_DEADLINE_WINDOW)
        || IMMEDIATE_SOURCE_KINDS.contains(&source_kind)
}

/// 人への質問の urgency（A12-1・A12-3。付記 A12-10）: [`immediate_allowed`] の件（期限切迫・重大障害）は即時、他は日次。
/// Rust だけが決める。fallback の行はこの値を書き、escalation の packet の `urgency` はこの値と違えば API が 422 で断る
/// （即時の件を日次にして集約の時刻まで遅らせることも、通常の件を即時にすることもできない）。
pub fn required_urgency(
    source_kind: &str,
    deadline: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> Urgency {
    if immediate_allowed(source_kind, deadline, now) {
        Urgency::Immediate
    } else {
        Urgency::Daily
    }
}

/// `created_at` に作られた日次の行を送る集約の時刻（A12-2。純関数）: `created_at` の後の最初の発火（UTC）。
/// 送信の選択は行ごとに `now >= 戻り値` の行だけを集約に入れる。発火の後に来た行は次の発火を待ち、daemon が止まっていて
/// 発火を跨いだ行と送信に失敗して残った行は過去の時刻になり、最初の tick で送られる。
pub fn next_digest_at(
    schedule: &crate::cron::CronSchedule,
    created_at: OffsetDateTime,
) -> Result<Option<OffsetDateTime>, crate::cron::CronError> {
    // host の zoneinfo に依らない UTC（`[notify] digest_schedule` は UTC 固定）。
    let utc = crate::cron::CronTz::posix("UTC0")?;
    crate::cron::next_after(schedule, &utc, created_at)
}

const SELECT_NOTIFICATION: &str = "SELECT id, kind, key, body, created_at, sent_at, attempts, ok, error, project_id FROM notifications";

fn row_to_notification(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<Result<Notification, StoreError>> {
    let id: String = row.get(0)?;
    let kind_col: String = row.get(1)?;
    let key: String = row.get(2)?;
    let body: String = row.get(3)?;
    let created_at: String = row.get(4)?;
    let sent_at: Option<String> = row.get(5)?;
    let attempts: i64 = row.get(6)?;
    let ok: Option<i64> = row.get(7)?;
    let error: Option<String> = row.get(8)?;
    let project_id_col: Option<String> = row.get(9)?;
    let Ok(id) = id.parse::<NotificationId>() else {
        return Ok(Err(StoreError::Invalid(format!(
            "invalid notification id: {id}"
        ))));
    };
    let Some(kind) = NotificationKind::parse(&kind_col) else {
        return Ok(Err(StoreError::Invalid(format!(
            "invalid notification kind: {kind_col}"
        ))));
    };
    let project_id = match project_id_col {
        Some(raw) => match raw.parse::<ProjectId>() {
            Ok(id) => Some(id),
            Err(_) => {
                return Ok(Err(StoreError::Invalid(format!(
                    "invalid notification project_id: {raw}"
                ))));
            }
        },
        None => None,
    };
    Ok((|| {
        Ok(Notification {
            id,
            kind,
            key,
            body,
            project_id,
            created_at: parse_rfc3339(&created_at)?,
            sent_at: match sent_at {
                Some(raw) => Some(parse_rfc3339(&raw)?),
                None => None,
            },
            attempts: u32::try_from(attempts).unwrap_or(u32::MAX),
            ok: ok.map(|v| v != 0),
            error,
        })
    })())
}

// ADR-0037 D1: `notifications` 表の読み書き。
impl SqliteStore {
    /// 最後に通知候補の保存を完了した走査の開始時刻。
    pub fn notification_scan_at(&self) -> Result<Option<OffsetDateTime>, StoreError> {
        let conn = self.lock()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT scanned_at FROM notification_scan_state WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        raw.map(|s| parse_rfc3339(&s)).transpose()
    }
    pub fn notification_scan_mark(&self, at: OffsetDateTime) -> Result<(), StoreError> {
        self.lock()?.execute(
            "INSERT INTO notification_scan_state (id, scanned_at) VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET scanned_at = excluded.scanned_at WHERE julianday(excluded.scanned_at) >= julianday(scanned_at)",
            params![format_rfc3339(at)?],
        )?;
        Ok(())
    }
    /// `(kind, key)` がまだ無ければ pending の行を 1 件作り、その行を返す。既にあれば `None`
    /// （**判定は tick ごとに何度走ってもよい**: 2 回目以降は何も起こらない）。
    pub fn notification_upsert_pending(
        &self,
        kind: NotificationKind,
        key: &str,
        body: &str,
        project_id: Option<ProjectId>,
        at: OffsetDateTime,
    ) -> Result<Option<Notification>, StoreError> {
        let conn = self.lock()?;
        let id = NotificationId::new();
        let inserted = conn.execute(
            "INSERT OR IGNORE INTO notifications (id, kind, key, body, created_at, attempts, project_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![id.to_string(), kind.as_str(), key, body, format_rfc3339(at)?, project_id.map(|p| p.to_string())],
        )?;
        if inserted == 0 {
            return Ok(None);
        }
        let row = conn
            .query_row(
                &format!("{SELECT_NOTIFICATION} WHERE id = ?1"),
                params![id.to_string()],
                row_to_notification,
            )
            .optional()?;
        row.transpose()
    }
    /// 送信の結果を書く。
    ///
    /// - `ok = Some(true)`: 送れた（`sent_at = at`、`ok = 1`、`attempts += 1`）。
    /// - `ok = None`: 失敗したがまだ諦めない（`attempts += 1`、`error` を記録、`ok` は NULL のまま）。
    /// - `ok = Some(false)`: 諦めた（`ok = 0`、`error` を記録、`attempts` は増やさない）。
    ///
    /// 「何回で諦めるか」は呼び出し側（celeris）の方針で、ここは言われたとおりに書くだけ。
    /// 無い id は `Ok(false)`。
    pub fn notification_mark(
        &self,
        id: NotificationId,
        ok: Option<bool>,
        error: Option<&str>,
        at: OffsetDateTime,
    ) -> Result<bool, StoreError> {
        let conn = self.lock()?;
        let changed = match ok {
            Some(true) => conn.execute(
                "UPDATE notifications SET attempts = attempts + 1, sent_at = ?2, ok = 1, error = NULL \
                 WHERE id = ?1",
                params![id.to_string(), format_rfc3339(at)?],
            )?,
            None => conn.execute(
                "UPDATE notifications SET attempts = attempts + 1, error = ?2 WHERE id = ?1",
                params![id.to_string(), error],
            )?,
            Some(false) => conn.execute(
                "UPDATE notifications SET ok = 0, error = ?2 WHERE id = ?1",
                params![id.to_string(), error],
            )?,
        };
        Ok(changed > 0)
    }
    /// 新しい順（`created_at` 降順、同値は id 降順）に最大 `limit` 件（GUI の「直近の送信」）。
    pub fn notification_recent(&self, limit: usize) -> Result<Vec<Notification>, StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(&format!(
            "{SELECT_NOTIFICATION} ORDER BY created_at DESC, id DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map(
            params![i64::try_from(limit).unwrap_or(i64::MAX)],
            row_to_notification,
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row??);
        }
        Ok(out)
    }
    /// Latest successful outbound send for a kind (`ok = 1` and a non-null `sent_at`).
    pub fn notification_last_sent_at(
        &self,
        kind: NotificationKind,
    ) -> Result<Option<OffsetDateTime>, StoreError> {
        let conn = self.lock()?;
        let raw: Option<String> = conn.query_row(
            "SELECT sent_at FROM notifications WHERE kind = ?1 AND ok = 1 AND sent_at IS NOT NULL ORDER BY julianday(sent_at) DESC, id DESC LIMIT 1",
            [kind.as_str()], |row| row.get(0),
        ).optional()?;
        raw.map(|value| parse_rfc3339(&value)).transpose()
    }
    /// ADR 2026-12-16-objective-decision-loop 付記 A12-6: 受信箱の件 `(source_kind, source_key, source_revision)`
    /// （dispatcher の取り込みの鍵。`InboxKind::as_str`・`InboxItem.id`・`InboxItem.created_at`）ごとの
    /// `cos_notification_routes.route` と、その outbox の行（`operator` の経路は行を作らないので `None`）。
    /// triage の item が無い件と経路がまだ無い件は `None`。戻り値は `sources` と同じ順。read の接続で読むだけ。
    pub fn notification_routes_of(
        &self,
        sources: &[(&str, &str, &str)],
    ) -> Result<Vec<Option<NotificationRoute>>, StoreError> {
        self.with_read_conn(|conn| {
            let mut route = conn.prepare(
                "SELECT r.route,r.notification_id FROM cos_inbox_items i \
                 JOIN cos_notification_routes r ON r.item_id=i.id \
                 WHERE i.source_kind=?1 AND i.source_key=?2 AND i.source_revision=?3 \
                 ORDER BY i.created_at DESC,i.id DESC LIMIT 1",
            )?;
            let mut row = conn.prepare(&format!("{SELECT_NOTIFICATION} WHERE id=?1"))?;
            let mut out = Vec::with_capacity(sources.len());
            for (kind, key, revision) in sources {
                let found = route
                    .query_row(params![kind, key, revision], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
                    })
                    .optional()?;
                let Some((name, notification_id)) = found else {
                    out.push(None);
                    continue;
                };
                let notification = match notification_id {
                    Some(id) => row
                        .query_row([id], row_to_notification)
                        .optional()?
                        .transpose()?,
                    None => None,
                };
                out.push(Some(NotificationRoute {
                    route: name,
                    notification,
                }));
            }
            Ok(out)
        })
    }

    /// まだ決着していない行（`ok IS NULL`）を古い順に返す（次に送る対象）。
    pub fn notification_pending(&self) -> Result<Vec<Notification>, StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(&format!(
            "{SELECT_NOTIFICATION} WHERE ok IS NULL ORDER BY created_at ASC, id ASC"
        ))?;
        let rows = stmt.query_map([], row_to_notification)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row??);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> SqliteStore {
        SqliteStore::open(std::path::Path::new(":memory:")).expect("open")
    }

    fn at(secs: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000 + secs).expect("ts")
    }

    #[test]
    fn kind_spellings_round_trip() {
        for kind in NotificationKind::ALL {
            assert_eq!(NotificationKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(NotificationKind::parse("result"), None);
    }

    #[test]
    fn upsert_is_idempotent_per_kind_and_key() {
        let store = store();
        let first = store
            .notification_upsert_pending(NotificationKind::BadNews, "k1", "body", None, at(0))
            .expect("upsert");
        let first = first.expect("a new row");
        assert_eq!(first.kind, NotificationKind::BadNews);
        assert_eq!(first.key, "k1");
        assert_eq!(first.body, "body");
        assert_eq!(first.attempts, 0);
        assert!(first.is_pending());

        // 同じ (kind, key) は 2 回目以降は作らない。
        let second = store
            .notification_upsert_pending(NotificationKind::BadNews, "k1", "body", None, at(1))
            .expect("upsert");
        assert!(second.is_none());
        assert_eq!(store.notification_pending().expect("pending").len(), 1);

        // kind が違えば別物。
        let other = store
            .notification_upsert_pending(
                NotificationKind::QuestionBlocked,
                "k1",
                "body",
                None,
                at(2),
            )
            .expect("upsert");
        assert!(other.is_some());
        assert_eq!(store.notification_pending().expect("pending").len(), 2);
    }

    #[test]
    fn mark_records_success_failure_and_giving_up() {
        let store = store();
        let row = store
            .notification_upsert_pending(NotificationKind::ApprovalPending, "a1", "b", None, at(0))
            .expect("upsert")
            .expect("row");

        // 失敗（まだ諦めない）: attempts が増え、pending のまま。
        assert!(
            store
                .notification_mark(row.id, None, Some("timeout"), at(1))
                .expect("mark")
        );
        let pending = store.notification_pending().expect("pending");
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].attempts, 1);
        assert_eq!(pending[0].error.as_deref(), Some("timeout"));
        assert!(pending[0].ok.is_none());

        // 諦め: ok = Some(false) で pending から外れる。
        assert!(
            store
                .notification_mark(row.id, Some(false), Some("gave up"), at(2))
                .expect("mark")
        );
        assert!(store.notification_pending().expect("pending").is_empty());
        let recent = store.notification_recent(10).expect("recent");
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].ok, Some(false));
        assert_eq!(recent[0].attempts, 1);
        assert!(recent[0].sent_at.is_none());

        // 成功: sent_at が入り ok = true、error は消える。
        let sent = store
            .notification_upsert_pending(NotificationKind::MilestoneReady, "m1", "b", None, at(3))
            .expect("upsert")
            .expect("row");
        assert!(
            store
                .notification_mark(sent.id, Some(true), None, at(4))
                .expect("mark")
        );
        let recent = store.notification_recent(10).expect("recent");
        let found = recent.iter().find(|n| n.id == sent.id).expect("row");
        assert_eq!(found.ok, Some(true));
        assert_eq!(found.sent_at, Some(at(4)));
        assert_eq!(found.attempts, 1);
        assert!(found.error.is_none());

        // 無い id は false。
        assert!(
            !store
                .notification_mark(NotificationId::new(), Some(true), None, at(5))
                .expect("mark")
        );
    }

    #[test]
    fn recent_is_newest_first_and_pending_is_oldest_first() {
        let store = store();
        for (i, key) in ["k1", "k2", "k3"].iter().enumerate() {
            store
                .notification_upsert_pending(
                    NotificationKind::BadNews,
                    key,
                    "b",
                    None,
                    at(i as i64),
                )
                .expect("upsert");
        }
        let recent = store.notification_recent(2).expect("recent");
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].key, "k3");
        assert_eq!(recent[1].key, "k2");

        let pending = store.notification_pending().expect("pending");
        assert_eq!(
            pending.iter().map(|n| n.key.as_str()).collect::<Vec<_>>(),
            ["k1", "k2", "k3"]
        );
    }

    #[test]
    fn exhausted_reports_the_attempt_limit() {
        let store = store();
        let row = store
            .notification_upsert_pending(NotificationKind::SecretaryReply, "p1", "b", None, at(0))
            .expect("upsert")
            .expect("row");
        for i in 0..MAX_NOTIFY_ATTEMPTS {
            store
                .notification_mark(row.id, None, Some("no"), at(i64::from(i) + 1))
                .expect("mark");
        }
        let pending = store.notification_pending().expect("pending");
        assert_eq!(pending.len(), 1);
        assert!(pending[0].exhausted());
    }
}

/// ADR 2026-12-16-objective-decision-loop A12（question-digest の送信側の部品）。時計はすべて引数で受ける。
#[cfg(test)]
mod decision_loop_question_tests {
    use super::*;
    use crate::cron::CronSchedule;
    use serde_json::json;
    use time::Duration;

    fn utc(s: &str) -> OffsetDateTime {
        parse_rfc3339(s).expect("rfc3339")
    }

    fn row(kind: NotificationKind, body: &str, created_at: &str) -> Notification {
        Notification {
            id: NotificationId::new(),
            kind,
            key: "k".into(),
            body: body.into(),
            project_id: None,
            created_at: utc(created_at),
            sent_at: None,
            attempts: 0,
            ok: None,
            error: None,
        }
    }

    fn schedule(expr: &str) -> CronSchedule {
        expr.parse().expect("cron expression")
    }

    /// 守る不変条件（A12-1）: 即時になるのは CoS の 2 つの kind の本文 JSON が `urgency = "immediate"` のときだけで、
    /// root の完了の要約・欄の無い行・JSON でない行・他の値は日次。既存の試験は本文 JSON の欄を読まないので検出できない。
    #[test]
    fn decision_loop_question_urgency_of_reads_only_cos_bodies() {
        use NotificationKind::*;
        let at = "2026-12-17T00:00:00Z";
        let immediate = r#"{"route":"escalation","urgency":"immediate"}"#;
        assert_eq!(
            urgency_of(&row(CosEscalation, immediate, at)),
            Urgency::Immediate
        );
        assert_eq!(
            urgency_of(&row(
                CosFallback,
                r#"{"route":"fallback","urgency":"immediate"}"#,
                at
            )),
            Urgency::Immediate
        );
        for (kind, body) in [
            (CosEscalation, r#"{"route":"escalation","urgency":"daily"}"#),
            (CosFallback, r#"{"route":"fallback"}"#),
            (CosEscalation, "not json"),
            (CosEscalation, r#"{"urgency":"IMMEDIATE"}"#),
            (CosEscalation, r#"["immediate"]"#),
            // 平文の root の要約・送らない kind は本文に語があっても日次。
            (RootDoneSummary, immediate),
            (TaskFailed, immediate),
        ] {
            assert_eq!(
                urgency_of(&row(kind, body, at)),
                Urgency::Daily,
                "{kind} {body}"
            );
        }
        // serde の綴りは packet と共用の snake_case。
        assert_eq!(
            serde_json::to_value(Urgency::Immediate).expect("ser"),
            json!("immediate")
        );
        assert_eq!(
            serde_json::from_value::<Urgency>(json!("daily")).expect("de"),
            Urgency::Daily
        );
        assert_eq!(Urgency::Daily.as_str(), "daily");
        assert_eq!(Urgency::Immediate.as_str(), "immediate");
    }

    /// 守る不変条件（A12-10）: escalation と fallback の urgency は同じ [`required_urgency`] が決める。期限切迫と
    /// 一覧の障害は必ず即時で、日次（集約の時刻まで待つ）にならない。それ以外は必ず日次。A12-10 の前は escalation の
    /// urgency を CoS の packet が決め、即時を断る向きだけの検査だったので、この向きを確かめる試験が無かった。
    #[test]
    fn decision_loop_question_required_urgency_imminent_or_failure_is_immediate() {
        let now = utc("2026-12-17T00:00:00Z");
        for kind in IMMEDIATE_SOURCE_KINDS {
            assert_eq!(
                required_urgency(kind, Some(now + Duration::days(7)), now),
                Urgency::Immediate,
                "{kind}"
            );
        }
        assert_eq!(
            required_urgency("decision", Some(now + Duration::hours(2)), now),
            Urgency::Immediate
        );
        assert_eq!(
            required_urgency("decision", Some(now + Duration::days(3)), now),
            Urgency::Daily
        );
        assert_eq!(required_urgency("question", None, now), Urgency::Daily);
    }

    /// 守る不変条件（A12-3）: 即時を許すのは障害の一覧の kind か、期限まで 24 時間以内の件だけ。
    #[test]
    fn decision_loop_question_immediate_allowed_by_kind_or_deadline() {
        let now = utc("2026-12-17T00:00:00Z");
        assert_eq!(
            IMMEDIATE_SOURCE_KINDS,
            &[
                "disk_full",
                "unroutable",
                "stalled",
                "project_stalled",
                "review_resync_halted",
                "cluster_login",
            ]
        );
        for kind in IMMEDIATE_SOURCE_KINDS {
            assert!(immediate_allowed(kind, None, now), "{kind}");
            assert!(
                immediate_allowed(kind, Some(now + Duration::days(7)), now),
                "{kind}"
            );
        }
        for kind in [
            "failed",
            "question",
            "decision",
            "draft_accept",
            "release_unpromoted",
            "notice",
        ] {
            assert!(!immediate_allowed(kind, None, now), "{kind}");
            assert!(immediate_allowed(
                kind,
                Some(now + Duration::hours(24)),
                now
            ));
            assert!(immediate_allowed(kind, Some(now + Duration::hours(1)), now));
            // 期限を過ぎた件も切迫として即時。
            assert!(immediate_allowed(kind, Some(now - Duration::hours(1)), now));
            assert!(!immediate_allowed(
                kind,
                Some(now + Duration::hours(24) + Duration::seconds(1)),
                now
            ));
        }
    }

    /// 守る不変条件（A12-2）: 日次の行の集約の時刻は、その行の `created_at` の後の最初の発火（UTC）。
    /// 発火の後に来た行は次の発火を待ち、発火を跨いで残った行は過去の時刻になって最初の tick で送られる。
    #[test]
    fn decision_loop_question_next_digest_at_is_first_fire_after_created_at() {
        let next = |expr: &str, created: &str| {
            next_digest_at(&schedule(expr), utc(created))
                .expect("next")
                .expect("fires")
        };
        let daily = "0 0 * * *";
        assert_eq!(
            next(daily, "2026-12-17T00:00:01Z"),
            utc("2026-12-18T00:00:00Z")
        );
        // 発火の時刻ちょうどに作られた行は次の発火（next_after は厳密に後）。
        assert_eq!(
            next(daily, "2026-12-17T00:00:00Z"),
            utc("2026-12-18T00:00:00Z")
        );
        // host の zoneinfo に依らず UTC で読む（+09:00 の 8 時は UTC の前日 23 時なので、次は UTC の 0 時）。
        assert_eq!(
            next(daily, "2026-12-17T08:00:00+09:00"),
            utc("2026-12-17T00:00:00Z")
        );
        assert_eq!(
            next("0 */6 * * *", "2026-12-17T07:30:00Z"),
            utc("2026-12-17T12:00:00Z")
        );
        // daemon が止まっていて発火を跨いだ: 集約の時刻は過去になり、再開後の最初の tick で送る。
        let missed = next(daily, "2026-12-16T03:00:00Z");
        assert_eq!(missed, utc("2026-12-17T00:00:00Z"));
        assert!(utc("2026-12-17T09:00:00Z") >= missed);
        assert!(utc("2026-12-16T23:59:59Z") < missed);
    }
}
