//! reviewer prompt の「対象が進んで適用しなかった判定の指摘」の節（ADR 2026-12-15-stale-review-findings-carried D3）。
//!
//! review の途中で対象（target）が進むと、daemon はその判定を適用せず（ADR-0118 D4 付記の stale。合格でも不合格でもない）、
//! 次の reviewer を起こす。dispatcher はその判定の指摘（不合格の criterion と reason、health の advisory）を reviewer run の
//! `RunContext.prior_review` に入れる。この節は指摘を入力として渡すだけで、判定の基準は変えない。

use crate::protocol::RunContext;

/// reviewer run の `context.prior_review`（対象が進んで適用しなかった判定の指摘）。無ければ空文字列。
pub(super) fn section(context: &RunContext) -> String {
    if context.prior_review.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "## Findings of an earlier review that celeris did not apply (the review target advanced)\n\
         An earlier reviewer judged this task, but the review target advanced before celeris applied its verdict, \
         so celeris discarded that verdict (a stale verdict is neither a pass nor a fail) and asked you to review \
         the current candidate. Its findings are listed below as input, not as verdicts: judge every criterion \
         against the current candidate exactly as usual. For each finding, check whether it still holds on the \
         current candidate and state in the verdict reason of that criterion whether it still holds and why.\n",
    );
    for finding in &context.prior_review {
        let verdict = if finding.pass { "advisory" } else { "fail" };
        out.push_str(&format!(
            "- criterion {}: {verdict}: {}\n",
            finding.criterion, finding.reason
        ));
    }
    out.push('\n');
    out
}
