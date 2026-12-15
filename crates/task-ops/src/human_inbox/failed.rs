//! 受信箱の failed の件（`AttentionItem::Failed`）。分類と選択肢は ADR-0070 D1・ADR-0131 D7、resume の拒否が続いた本数は
//! ADR 2026-12-15-reviewer-resume-rejected-visible D4、reviewer が判定できなかった件の rereview は ADR
//! 2026-12-15-reviewer-not-judged-failure D2、reviewer の供給側の上限で判定できなかった件は同 ADR 付記 A2・A3。
use task_core::{SqliteStore, Status};

use super::{
    AttentionItem, Builder, Draft, InboxItem, InboxKind, clip, item_task_id, native, opt, ts_part,
};
use crate::derive::FailureClass;
use crate::error::OpsError;
use crate::view::{Action, TaskRef};

/// failed の件の題。reviewer の供給側の上限で判定できなかった失敗（付記 A2）はそう書き、resume の拒否が
/// `[review] max_reviewer_retries` を使い切った失敗（`derive::reviewer_resume_rejection_streak`）は、続いた本数を題に書く。
fn failed_title(title: &str, class: FailureClass, reason: &str, supply_limited: bool) -> String {
    let class = class.as_str();
    if supply_limited {
        return format!("失敗: {title}（{class}・reviewer の供給側の上限）");
    }
    match crate::derive::reviewer_resume_rejection_streak(reason) {
        Some(n) => format!("失敗: {title}（{class}・reviewer の resume の拒否が {n} 回続いた）"),
        None => format!("失敗: {title}（{class}）"),
    }
}

/// failed の件の本文（理由）。resume の拒否が続いた失敗と供給側の上限の失敗は、判定が出ていないことを頭の 1 文で言う（供給側の上限で
/// rereview を推すときは、rereview の後の reviewer run を cooldown の明けまで routing が待たせることも言う）。rereview の後も reviewer が
/// 判定できなかった（`not_judged` が 2 以上）ときは、推奨を付けない理由をさらに前に置く。
fn failed_detail(reason: &str, f: &FailedFacts<'_>) -> String {
    let rejected = crate::derive::reviewer_resume_rejection_streak(reason)
        .filter(|_| f.supply_limited == 0)
        .map(|n| {
            format!(
                "reviewer run が {n} 本続けて部署の Lead session の resume を拒否され、判定できなかった（成果物の不合格ではない）。"
            )
        });
    let supply = (f.supply_limited > 0).then(|| {
        let wait = match f.recommendation() {
            Some(_) => "rereview すると、reviewer run は account・source の cooldown が明けるまで起きない（routing が待つ。cooldown の終わりは GUI の LLM の画面か GET /api/v1/llm/accounts で見る）。",
            None => "",
        };
        format!(
            "reviewer run が供給側の失敗（rate limit・枠切れ・起動の失敗）で続けて延期され、上限（max_requeues）に達して判定できなかった（成果物の不合格ではない）。{wait}"
        )
    });
    let not_judged = f.not_judged();
    let repeated = (not_judged >= 2).then(|| {
        format!(
            "rereview の後も reviewer が判定できなかった（{not_judged} 回続いた）。同じ原因が続いているので推奨を付けない。"
        )
    });
    let head: Vec<String> = repeated.into_iter().chain(supply).chain(rejected).collect();
    match head.is_empty() {
        true => reason.to_owned(),
        false => format!("{}\n\n{reason}", head.join("\n")),
    }
}

/// failed の件の推奨を決める事実（`AttentionItem::Failed` から読む）。
struct FailedFacts<'a> {
    task: &'a TaskRef,
    reason: &'a str,
    at: &'a str,
    class: FailureClass,
    /// `derive::reviewer_not_judged_reviews`（D1）。
    reviewer_not_judged: u32,
    /// `derive::reviewer_supply_limited_reviews`（付記 A1）。
    supply_limited: u32,
}

impl<'a> FailedFacts<'a> {
    fn of(a: &'a AttentionItem) -> Option<Self> {
        let AttentionItem::Failed {
            task,
            reason,
            at,
            class,
            reviewer_not_judged,
            reviewer_supply_limited,
            ..
        } = a
        else {
            return None;
        };
        Some(FailedFacts {
            task,
            reason,
            at,
            class: *class,
            reviewer_not_judged: *reviewer_not_judged,
            supply_limited: *reviewer_supply_limited,
        })
    }

    /// reviewer が判定できずに続いた review の数（供給側の上限の件は付記 A1 の数、それ以外は D1 の数）。
    fn not_judged(&self) -> u32 {
        match self.supply_limited {
            0 => self.reviewer_not_judged,
            n => n,
        }
    }

    /// rereview を選択肢に足すか: reviewer が判定できなかった件で、task を rereview できる（D2・付記 A2）。
    fn rereview(&self) -> bool {
        self.not_judged() > 0 && self.task.actions.contains(&Action::Rereview)
    }

    /// failed の件の推奨。reviewer が判定できなかった件は、同じ worker の出力で初めてなら（数が 1）rereview できるときだけ
    /// `rereview`、rereview の後も判定できなければ推奨なし（D2・付記 A2）。それ以外は infra なら `retry`、work なら推奨なし（ADR-0070 D1）。
    fn recommendation(&self) -> Option<String> {
        let key = match (self.not_judged(), self.rereview()) {
            (0, _) => (self.class == FailureClass::Infra).then_some("retry"),
            (1, true) => Some("rereview"),
            _ => None,
        };
        key.map(str::to_owned)
    }

    fn id(&self) -> String {
        format!("failed-{}-{}", self.task.id, ts_part(self.at))
    }
}

/// 付記 A4: CoS の照合（`triage_match::MatchInput.recommended`）に渡す、受信箱の failed の件 `item_id` の今の推奨。件の task が failed で
/// ないか、件が今の failed の件でない（task が失敗し直して id が変わった）なら `None`。受信箱の件と同じ `inbox::failed_attention` と
/// [`FailedFacts::recommendation`] から作る。
pub fn failed_item_recommendation(
    store: &SqliteStore,
    item_id: &str,
) -> Result<Option<String>, OpsError> {
    let Some(task) = item_task_id(store, item_id).and_then(|id| store.get(id).transpose()) else {
        return Ok(None);
    };
    let task = task?;
    if task.status != Status::Failed {
        return Ok(None);
    }
    let attention = crate::inbox::failed_attention(store, &task)?;
    Ok(FailedFacts::of(&attention)
        .filter(|f| f.id() == item_id)
        .and_then(|f| f.recommendation()))
}

impl Builder<'_> {
    pub(super) fn failed(&self, a: &AttentionItem) -> Option<InboxItem> {
        let f = FailedFacts::of(a)?;
        let task = f.task;
        // 付記 A2: 供給側の上限の件の rereview は、cooldown の明けを routing が待つ。
        let rereview_label = match f.supply_limited {
            0 => "判定だけやり直す（実装 run を起こさない）",
            _ => "cooldown が明けてから判定だけやり直す（実装 run を起こさない）",
        };
        let rereview_option = f.rereview().then(|| {
            opt(
                "rereview",
                rereview_label,
                false,
                &format!("POST /tasks/{}/rereview", task.id),
            )
        });
        let options = rereview_option.into_iter().chain([
            opt(
                "retry",
                "やり直す（複製）",
                false,
                &format!("POST /tasks/{}/retry", task.id),
            ),
            opt(
                "reopen",
                "同じ task を開き直す",
                false,
                &format!("POST /tasks/{}/reopen", task.id),
            ),
            opt(
                "cancel",
                "諦める",
                false,
                "failed → cancelled（ADR-0131 D7）",
            ),
        ]);
        Some(self.finish(Draft {
            id: f.id(),
            kind: InboxKind::Failed,
            title: failed_title(&task.title, f.class, f.reason, f.supply_limited > 0),
            detail: clip(&failed_detail(f.reason, &f)),
            options: options.collect(),
            recommended: f.recommendation(),
            due_at: None,
            blocking: self.only_task(task),
            blocked_by: Vec::new(),
            native: native("POST", format!("/api/v1/tasks/{}/retry", task.id)),
            project_id: self.project_of(task.id),
            task: Some(task.clone()),
            created_at: f.at.to_owned(),
            links: Vec::new(),
        }))
    }
}
