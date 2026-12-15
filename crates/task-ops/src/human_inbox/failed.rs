//! 受信箱の failed の件（`AttentionItem::Failed`）。分類と選択肢は ADR-0070 D1・ADR-0131 D7、resume の拒否が続いた本数は
//! ADR 2026-12-15-reviewer-resume-rejected-visible D4、reviewer が判定できなかった件の rereview は ADR
//! 2026-12-15-reviewer-not-judged-failure D2。
use super::{AttentionItem, Builder, Draft, InboxItem, InboxKind, clip, native, opt, ts_part};
use crate::derive::FailureClass;
use crate::view::Action;

/// failed の件の題。resume の拒否が `[review] max_reviewer_retries` を使い切った失敗（`derive::reviewer_resume_rejection_streak`）は、
/// 続いた本数を題に書く。
fn failed_title(title: &str, class: FailureClass, reason: &str) -> String {
    let class = class.as_str();
    match crate::derive::reviewer_resume_rejection_streak(reason) {
        Some(n) => format!("失敗: {title}（{class}・reviewer の resume の拒否が {n} 回続いた）"),
        None => format!("失敗: {title}（{class}）"),
    }
}

/// failed の件の本文（理由）。resume の拒否が続いた失敗は、判定が出ていないことを頭の 1 文で言う。rereview の後も reviewer が判定
/// できなかった（`not_judged` が 2 以上）ときは、推奨を付けない理由をさらに前に置く。
fn failed_detail(reason: &str, not_judged: u32) -> String {
    let rejected = crate::derive::reviewer_resume_rejection_streak(reason).map(|n| {
        format!(
            "reviewer run が {n} 本続けて部署の Lead session の resume を拒否され、判定できなかった（成果物の不合格ではない）。"
        )
    });
    let repeated = (not_judged >= 2).then(|| {
        format!(
            "rereview の後も reviewer が判定できなかった（{not_judged} 回続いた）。同じ原因が続いているので推奨を付けない。"
        )
    });
    match (repeated, rejected) {
        (None, None) => reason.to_owned(),
        (repeated, rejected) => {
            let head: Vec<String> = repeated.into_iter().chain(rejected).collect();
            format!("{}\n\n{reason}", head.join("\n"))
        }
    }
}

/// failed の件の推奨。reviewer が判定できなかった件は、同じ worker の出力で初めてなら（`not_judged == 1`）rereview できるときだけ
/// `rereview`、rereview の後も判定できなければ推奨なし。それ以外は infra なら `retry`、work なら推奨なし（ADR-0070 D1）。
fn failed_recommendation(class: FailureClass, not_judged: u32, rereview: bool) -> Option<String> {
    let key = match (not_judged, rereview) {
        (0, _) => (class == FailureClass::Infra).then_some("retry"),
        (1, true) => Some("rereview"),
        _ => None,
    };
    key.map(str::to_owned)
}

impl Builder<'_> {
    pub(super) fn failed(&self, a: &AttentionItem) -> Option<InboxItem> {
        let AttentionItem::Failed {
            task,
            reason,
            at,
            class,
            reviewer_not_judged,
            ..
        } = a
        else {
            return None;
        };
        let rereview = *reviewer_not_judged > 0 && task.actions.contains(&Action::Rereview);
        let rereview_option = rereview.then(|| {
            opt(
                "rereview",
                "判定だけやり直す（実装 run を起こさない）",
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
            id: format!("failed-{}-{}", task.id, ts_part(at)),
            kind: InboxKind::Failed,
            title: failed_title(&task.title, *class, reason),
            detail: clip(&failed_detail(reason, *reviewer_not_judged)),
            options: options.collect(),
            recommended: failed_recommendation(*class, *reviewer_not_judged, rereview),
            due_at: None,
            blocking: self.only_task(task),
            blocked_by: Vec::new(),
            native: native("POST", format!("/api/v1/tasks/{}/retry", task.id)),
            project_id: self.project_of(task.id),
            task: Some(task.clone()),
            created_at: at.clone(),
            links: Vec::new(),
        }))
    }
}
