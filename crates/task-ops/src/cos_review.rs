//! 定期の見直しの入力（ADR 2026-10-27-cron-cos-review・2026-10-30-cos-review-open-waits D1）の一覧の整形。
//!
//! 入力を組み立てるのは `task_dispatch::dispatcher::cos_chat::review::review_text`。ここは純粋な文字列の関数だけで、
//! store を読まず、LLM を呼ばない。

use task_core::chat::triage::CosTriageItemReport;

/// Items of each list an input carries (the rest is counted, CoS reads details on demand).
const REVIEW_LIST_MAX: usize = 20;

/// `text` on one line, at most `max` characters (`…` marks a cut).
pub fn cut(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut out: String = flat.chars().take(max).collect();
    out.push('…');
    out
}

/// One wait: kind, source (the task id for task items), state, opened time and title.
pub fn wait_line(item: &CosTriageItemReport) -> String {
    format!(
        "- {} {} [{}] 開いた {} {}",
        item.source_kind,
        item.source_key,
        item.state,
        item.created_at,
        cut(&item.title(), 80)
    )
}

/// One section of the input: the heading with the count, then the items (`- なし` when empty).
pub fn push_list(out: &mut String, heading: &str, items: &[String]) {
    out.push_str(&format!("\n{heading}（{} 件）\n", items.len()));
    if items.is_empty() {
        out.push_str("- なし\n");
        return;
    }
    for item in items.iter().take(REVIEW_LIST_MAX) {
        out.push_str(item);
        out.push('\n');
    }
    if items.len() > REVIEW_LIST_MAX {
        out.push_str(&format!("- ほか {} 件\n", items.len() - REVIEW_LIST_MAX));
    }
}
