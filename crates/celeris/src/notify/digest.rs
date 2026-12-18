//! 日次の集約の 1 通の文面（ADR 2026-12-16-objective-decision-loop A12-5。純関数）。
//!
//! 件を目的（`objective_key`）ごとに並べ、各件に質問の必須欄（経緯・今決める理由・選択肢と結果・推奨・期限・無回答時・
//! web の link）を出す。1 通に入らない件は入れずに残し、次の tick が送信の直前の確認からやり直して続きの 1 通を作る。

use task_core::notify::NotificationId;
use task_core::{Notification, NotificationKind};
use time::OffsetDateTime;

use super::triage::{Packet, keep_suffix};
use super::{CONTENT_MAX_CHARS, NotifyConfig, SendBatch, clip, excerpt};

/// 先頭の 1 行（件数と続きの件数）に残す字数。
const HEADER_ROOM: usize = 70;
/// 見出しの目的の鍵の上限（`task_core::objective_decisions` の形の最長は 73 字）。
const OBJECTIVE_MAX: usize = 80;
/// 1 件の文の上限。先頭の行・見出し・改行と合わせて必ず 1 通に収まる。
const ITEM_MAX: usize = CONTENT_MAX_CHARS - HEADER_ROOM - OBJECTIVE_MAX - 10;
/// `objective_key` の無い行（CoS 不在の fallback・root の完了の要約）の見出し。
const NO_OBJECTIVE: &str = "（目的なし）";

/// 集約の次の 1 通と、文面を作れなかった行。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Digest {
    pub batch: Option<SendBatch>,
    pub failed: Vec<(NotificationId, &'static str)>,
}

struct Item {
    /// `None` は目的なし。
    objective: Option<String>,
    created_at: OffsetDateTime,
    id: NotificationId,
    text: String,
}

/// 送ってよい日次の行（送信の直前の確認の後）から次の 1 通を作る。
pub fn render(rows: &[&Notification], config: &NotifyConfig) -> Digest {
    let mut failed = Vec::new();
    let mut items = Vec::new();
    for row in rows {
        match item(row, config) {
            Ok(item) => items.push(item),
            Err(reason) => failed.push((row.id, reason)),
        }
    }
    // 目的の鍵の昇順（目的なしは最後）、同じ目的の中は古い順。
    items.sort_by_key(|i| {
        (
            i.objective.is_none(),
            i.objective.clone(),
            i.created_at,
            i.id,
        )
    });

    let mut text = String::new();
    let mut ids = Vec::new();
    let mut last: Option<&Item> = None;
    for item in &items {
        let mut block = String::new();
        if last.is_none_or(|l| l.objective != item.objective) {
            let objective = item.objective.as_deref().unwrap_or(NO_OBJECTIVE);
            block.push_str(&format!("\n## {}", excerpt(objective, OBJECTIVE_MAX)));
        }
        block.push_str(&format!("\n■ {}", item.text));
        let length = text.chars().count() + block.chars().count();
        if last.is_some() && length > CONTENT_MAX_CHARS - HEADER_ROOM {
            break;
        }
        text.push_str(&block);
        ids.push(item.id);
        last = Some(item);
    }
    let batch = (!ids.is_empty()).then(|| {
        let rest = match items.len() - ids.len() {
            0 => String::new(),
            rest => format!("（続きの {rest} 件は次の通で送る）"),
        };
        SendBatch {
            content: format!(
                "日次の集約: {} 件{rest}。回答は各件のリンク先で{text}",
                ids.len()
            ),
            ids,
        }
    });
    Digest { batch, failed }
}

fn item(row: &Notification, config: &NotifyConfig) -> Result<Item, &'static str> {
    let (objective, text) = if row.kind == NotificationKind::RootDoneSummary {
        // dispatcher が行を作るときに本文（CoS のまとめか決定的な短文）と link を確定している（ADR 2026-10-15 D5）。
        (None, clip(&row.body, ITEM_MAX))
    } else {
        let packet = Packet::read(row)?;
        let objective = Some(packet.field("objective_key").to_owned()).filter(|k| !k.is_empty());
        (objective, question(&packet, config)?)
    };
    Ok(Item {
        objective,
        created_at: row.created_at,
        id: row.id,
        text,
    })
}

/// 質問 1 件の文。上限を超えたら各欄の上限を半分にし、それでも超えたら link を残して末尾を切る。
fn question(packet: &Packet, config: &NotifyConfig) -> Result<String, &'static str> {
    let link = format!("\n{}", packet.link(config)?);
    let mut body = fields(packet, 1);
    if body.chars().count() + link.chars().count() > ITEM_MAX {
        body = fields(packet, 2);
    }
    keep_suffix(&body, &link, ITEM_MAX)
}

/// 見出しと必須欄の行。`shrink` は各欄の上限を割る数。packet に無い必須欄は最後の「記載なし」の行に並べる。
fn fields(packet: &Packet, shrink: usize) -> String {
    let mut lines = vec![packet.heading()];
    let mut missing = Vec::new();
    let mut add = |lines: &mut Vec<String>, label: &'static str, text: &str, max: usize| {
        if text.is_empty() {
            missing.push(label);
        } else {
            lines.push(format!("{label}: {}", excerpt(text, max / shrink)));
        }
    };
    add(&mut lines, "要点", packet.field("summary"), 350);
    // CoS 不在の fallback は CoS の書く経緯が無く、代わりに不在の理由がある。
    let absence = packet.field("unavailable_reason");
    if absence.is_empty() {
        add(&mut lines, "経緯", packet.field("background"), 300);
    } else {
        add(&mut lines, "不在理由", absence, 180);
    }
    let reason = packet.field("decide_now_reason");
    add(&mut lines, "今決める理由", reason, 200);
    let options = packet.options(shrink);
    if options.is_empty() {
        lines.push("選択肢: web で回答".to_owned());
    } else {
        lines.push("選択肢:".to_owned());
    }
    for (option, consequence) in options {
        lines.push(if consequence.is_empty() {
            format!("・{option}")
        } else {
            format!("・{option} — {consequence}")
        });
    }
    lines.push(format!("推奨: {}", packet.recommendation(shrink)));
    let on_answer = packet.field("on_answer");
    if !on_answer.is_empty() {
        add(&mut lines, "答えると", on_answer, 200);
    }
    add(&mut lines, "期限", packet.field("deadline_at"), 80);
    let on_no_answer = match packet.field("on_no_answer") {
        "hold" => "保留のまま待つ",
        "recommended" => "推奨どおりに進める",
        "close" => "この件を閉じる",
        other => other,
    };
    add(&mut lines, "無回答時", on_no_answer, 80);
    if !missing.is_empty() {
        lines.push(format!("記載なし: {}", missing.join("・")));
    }
    lines.join("\n")
}
