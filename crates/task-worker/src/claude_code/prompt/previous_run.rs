//! 「前回の run が返された理由」節（ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-16（pivot-fix8）D2）。
//!
//! 直前の run は終わったが celeris が成果を受け付けずに次の run へ戻したとき、その理由を WU の run と atomic の run の両方に
//! 出す。材料は `context.previous_run`（`task-dispatch` の `previous_run` が events から作る）だけで、どの harness の prompt も
//! `prompt_header` を通してこの 1 か所から出す。

use crate::protocol::RunContext;

/// 節の見出し。
const HEADING: &str = "## 前回の run が返された理由\n";

/// 返された理由（WU の check の不合格・戦略の文書の検査）が無ければ空文字列（プロンプトは 1 バイトも変わらない）。
pub(super) fn section(context: &RunContext, artifacts: &str) -> String {
    let previous = &context.previous_run;
    if previous.check_failures.is_empty() && previous.returned.is_none() {
        return String::new();
    }
    let mut out = String::from(HEADING);
    if !previous.check_failures.is_empty() {
        // ADR-0079 付記 R7-5 D3: 直前の run が done を返したのに daemon の check が落ちた。
        out.push_str(
            "この WorkUnit の前回の run は done を返したが、celeris が run の後に走らせた次の check が不合格だった\
             （check は計画のもので、この run では変えられない）。作業をやり直す前に、まずこの不合格の原因を確かめよ。\
             成果を直し、同じ場所（下の `cwd`）から同じ check を自分で走らせて期待どおりの exit になるのを確かめてから done を返すこと。\n",
        );
        for line in &previous.check_failures {
            out.push_str(&format!("- {line}\n"));
        }
        out.push_str(&format!(
            "check そのものが誤っていて成果をどう直しても通らない（引数の形が違う、存在しない場所を見ている等）なら、done を返さず \
             `{artifacts}/result.json` に `{{\"yield\": {{\"plan_issue\": \"<どの check がなぜ通らないか、どう直すべきか>\"}}}}` を書いて終えよ\
             （計画の問題の申告として replan になる）。\n"
        ));
    }
    if let Some(returned) = &previous.returned {
        out.push_str(&format!(
            "前回の run の承認の要求（`decisions` の `strategy-approve-v<n>`）は、celeris の文書の検査に次の理由で落ち、決定にならなかった。\
             下の違反を全部直し、`celerisctl strategy check <file>` が exit 0 になるのを確かめてから承認の要求を書け。\n- {returned}\n"
        ));
    }
    out.push('\n');
    out
}
