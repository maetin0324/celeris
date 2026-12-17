//! ADR 2026-10-15-root-done-cos-summary: root task の完了を CoS がまとめて Discord に知らせるための、
//! **決定的な**部品（LLM なし・I/O なし）。
//!
//! - 対象判定 `is_root_done`（D2。parent なし・木の子でない・support task でない done）はここ 1 か所にある。
//! - 「完了の事実」（D4）は DB の行（task・events・delivery・子 task）と進捗ファイルの本文だけから `collect` が作る。
//!   worker の `worker_finished.outcome`（自己申告）は参考として添えるだけで、単独の根拠にしない。
//! - `facts_block` は CoS スレッドに置く system message（CoS 入力にもなる）、`fallback_body` は CoS が使えない
//!   ときに Discord へ送る短文（D6。題名・統合 commit・成果物の有無・本番への移行節の有無・リンク）。
//!
//! 読み出し（store・`git show`）と送信・CoS run の起動は呼び出し側（dispatcher / notifier）が行う。

use std::collections::BTreeMap;

use task_core::{Delivery, DeliveryState, Event, Status, Task, TaskId};

pub mod objectives;
pub use objectives::{ObjectiveFacts, ObjectiveInputs, read_objectives};

/// D2: root 完了まとめの対象か。done で、`parent_id` が無く、木の子でなく、support task でない。
pub fn is_root_done(task: &Task) -> bool {
    task.status == Status::Done
        && task.parent_id.is_none()
        && !task_core::tree::is_tree_child(task)
        && task_core::support_kind(task).is_none()
}

/// D2: 最後の `Transitioned { to: Done }` の seq（reopen 後の再 done は新しい seq）。
pub fn done_transition_seq(events: &[(u64, Event)]) -> Option<u64> {
    events.iter().rev().find_map(|(seq, e)| match e {
        Event::Transitioned {
            to: Status::Done, ..
        } => Some(*seq),
        _ => None,
    })
}

/// D2: `RootDoneSummary` の重複排除 key（`<task_id>:<done 遷移の seq>`。`notify::transition_key` と同じ形）。
pub fn summary_key(task_id: TaskId, done_seq: u64) -> String {
    format!("{task_id}:{done_seq}")
}

/// 子 task 1 件の事実（題名と状態）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildFact {
    pub title: String,
    pub status: Status,
}

/// 段の統合 1 件（events `phase_integrated`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhaseFact {
    pub phase: String,
    pub head: String,
}

/// 受け入れ条件 1 件の達成と証拠（ADR 2026-12-16-objective-decision-loop D1）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CriterionFact {
    /// 条件の番号（`Task.acceptance` の添字、`review_verdict.criterion_idx`）。
    pub idx: usize,
    /// 条件の文（`Task.acceptance[idx].text`。task に無い番号の判定なら空）。
    pub text: String,
    /// check の種類（`Check` の serde の `type` の名前。`command`・`reviewer` など。task に無い番号の判定なら `None`）。
    pub check: Option<String>,
    /// 最後の判定（`review_verdict`）。判定の記録が無ければ `None`。
    pub pass: Option<bool>,
    /// command の check の結果（最後の `review_command_checked`。例「exit 0、期待 0」）。
    pub command: Option<String>,
    /// reviewer の verdict の 1 行目（最後の `review_verdict.reason`）。
    pub verdict: Option<String>,
}

/// 進捗ファイルの提案 1 件（番号と 1 行目）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalFact {
    pub number: usize,
    pub first_line: String,
}

/// 進捗ファイルの節（D4、ADR 2026-12-16-objective-decision-loop D1）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProgressSections {
    /// 「## 本番への移行」節があり、本文が「なし」「不要」だけではない（人が本番で手を動かす必要がある）。
    pub migration_required: bool,
    /// 「## 未解決事項」節の空でない行（「なし」だけなら空）。
    pub unresolved: Vec<String>,
    /// 「## 提案」節の項目（「なし」だけ・節が無いなら空。提案ゼロは正常）。
    pub proposals: Vec<ProposalFact>,
}

/// `collect` の入力。読み出しは呼び出し側が行う。
#[derive(Debug, Clone, Copy)]
pub struct RootDoneInputs<'a> {
    pub task: &'a Task,
    pub events: &'a [(u64, Event)],
    pub delivery: Option<&'a Delivery>,
    pub children: &'a [ChildFact],
    /// 統合 commit の tree から読んだ、この task の進捗ファイルの本文（無ければ `None`）。
    pub progress_markdown: Option<&'a str>,
    /// 目的ごとの判断の材料（`read_objectives`。案件の無い root と、まとめの投稿を作らない読みは `None`）。
    pub objectives: Option<&'a ObjectiveInputs>,
}

/// D4: 決定的に集めた「完了の事実」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootDoneFacts {
    pub task_id: TaskId,
    pub title: String,
    pub objective: String,
    pub done_seq: Option<u64>,
    pub children: Vec<ChildFact>,
    pub phases: Vec<PhaseFact>,
    /// main への統合 commit（最後の `integration_merged.head_sha`、無ければ delivery が ready の `head`）。
    pub integration_commit: Option<String>,
    pub release: Option<String>,
    /// delivery の状態（`None` は delivery なし）。
    pub delivery_state: Option<DeliveryState>,
    /// 取り込まれなかった理由（最後の `delivery_skipped` の code と詳細）。
    pub delivery_skipped: Option<String>,
    /// 成果物の path（`artifact_produced`、出現順・重複なし）。
    pub artifacts: Vec<String>,
    /// 受け入れ条件ごとの達成と証拠（`Task.acceptance` の全件と、task に無い番号の判定。番号の昇順）。
    pub acceptance: Vec<CriterionFact>,
    /// 進捗ファイルの節（`None` は進捗ファイルが読めなかった）。
    pub progress: Option<ProgressSections>,
    /// 人の依頼が無いので task にしなかった `followups.json` の宣言の件名（出現順・同じ件名は 1 回。ADR-0098 付記）。
    pub followup_proposals: Vec<ProposalFact>,
    /// 参考: worker の最後の完了申告（`done: ` を外したもの）。単独の根拠にしない。
    pub worker_outcome: Option<String>,
    /// 目的ごとの判断（ADR 2026-12-16-objective-decision-loop D2・D3。`objectives::judge`）。材料が無ければ `None`。
    pub objectives: Option<ObjectiveFacts>,
}

/// D4: DB の行と進捗ファイルだけから事実を集める（純粋関数）。
pub fn collect(inputs: RootDoneInputs<'_>) -> RootDoneFacts {
    let task = inputs.task;
    let mut phases = Vec::new();
    let mut integration_commit = None;
    let mut delivery_skipped = None;
    let mut artifacts: Vec<String> = Vec::new();
    let mut criteria: BTreeMap<usize, CriterionFact> = task
        .acceptance
        .iter()
        .enumerate()
        .map(|(idx, c)| {
            let fact = CriterionFact {
                idx,
                text: c.text.clone(),
                check: check_type_name(&c.check),
                pass: None,
                command: None,
                verdict: None,
            };
            (idx, fact)
        })
        .collect();
    let mut worker_outcome = None;
    let mut followup_proposals: Vec<ProposalFact> = Vec::new();
    for (_, event) in inputs.events {
        if let Some(title) = crate::followup::proposed_title(event).map(str::trim)
            && !followup_proposals.iter().any(|p| p.first_line == title)
        {
            followup_proposals.push(ProposalFact {
                number: followup_proposals.len() + 1,
                first_line: title.to_string(),
            });
        }
        match event {
            Event::PhaseIntegrated { phase, head, .. } => phases.push(PhaseFact {
                phase: phase.clone(),
                head: head.clone(),
            }),
            Event::IntegrationMerged { head_sha, .. } => {
                integration_commit = Some(head_sha.clone())
            }
            Event::DeliverySkipped { reason, detail, .. } => {
                delivery_skipped = Some(if detail.trim().is_empty() {
                    reason.code().to_string()
                } else {
                    format!("{}: {}", reason.code(), detail.trim())
                })
            }
            Event::ArtifactProduced { artifact, .. } => {
                if !artifacts.contains(&artifact.path) {
                    artifacts.push(artifact.path.clone());
                }
            }
            Event::ReviewVerdict {
                criterion_idx,
                pass,
                reason,
                ..
            } => {
                let c = criterion_at(&mut criteria, *criterion_idx);
                c.pass = Some(*pass);
                c.verdict = reason
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .map(str::to_string);
            }
            Event::ReviewCommandChecked {
                criterion_idx,
                expect_exit,
                exit,
                timed_out,
                ..
            } => {
                let got = match (exit, timed_out) {
                    (_, true) => "timeout".to_string(),
                    (Some(code), false) => format!("exit {code}"),
                    (None, false) => "exit 不明".to_string(),
                };
                criterion_at(&mut criteria, *criterion_idx).command =
                    Some(format!("{got}、期待 {expect_exit}"));
            }
            Event::WorkerFinished {
                outcome,
                role: None,
                ..
            } => {
                if let Some(s) = outcome.strip_prefix("done: ") {
                    worker_outcome = Some(s.to_string());
                }
            }
            _ => {}
        }
    }
    if integration_commit.is_none() {
        integration_commit = inputs
            .delivery
            .filter(|d| d.state == DeliveryState::Ready && d.release.is_some())
            .map(|d| d.head.clone());
    }
    let mut facts = RootDoneFacts {
        task_id: task.id,
        title: task.title.clone(),
        objective: task.objective.clone(),
        done_seq: done_transition_seq(inputs.events),
        children: inputs.children.to_vec(),
        phases,
        integration_commit,
        release: inputs.delivery.and_then(|d| d.release.clone()),
        delivery_state: inputs.delivery.map(|d| d.state),
        delivery_skipped,
        artifacts,
        acceptance: criteria.into_values().collect(),
        progress: inputs.progress_markdown.map(progress_sections),
        followup_proposals,
        worker_outcome,
        objectives: None,
    };
    facts.objectives = inputs.objectives.map(|m| objectives::judge(m, &facts));
    facts
}

/// check の種類の名前。`Check` の serde の tag（`type`）をそのまま使い、名前の表をここに持たない。
fn check_type_name(check: &task_core::Check) -> Option<String> {
    serde_json::to_value(check)
        .ok()?
        .get("type")?
        .as_str()
        .map(str::to_string)
}

/// task に無い番号の判定も行にする（条件の文と check の種類は空）。
fn criterion_at(criteria: &mut BTreeMap<usize, CriterionFact>, idx: usize) -> &mut CriterionFact {
    criteria.entry(idx).or_insert_with(|| CriterionFact {
        idx,
        text: String::new(),
        check: None,
        pass: None,
        command: None,
        verdict: None,
    })
}

/// 進捗ファイルの front matter の `tasks:` に `task_id` があるか（D4: 統合 commit の tree から進捗ファイルを引く）。
pub fn progress_mentions_task(markdown: &str, task_id: TaskId) -> bool {
    let id = task_id.to_string();
    let mut lines = markdown.lines();
    if lines.next().map(str::trim) != Some("---") {
        return false;
    }
    for line in lines {
        let line = line.trim();
        if line == "---" {
            break;
        }
        if let Some(rest) = line.strip_prefix("tasks:") {
            return rest
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .any(|t| t.trim().trim_matches(['"', '\'']) == id);
        }
    }
    false
}

/// 進捗ファイルの節の有無（見出しは `## ` の完全一致で比べる。本文は次の `## ` まで）。
pub fn progress_sections(markdown: &str) -> ProgressSections {
    let mut sections: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut current: Option<&str> = None;
    let mut in_code = false;
    for line in markdown.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
        }
        if !in_code && let Some(h) = line.strip_prefix("## ") {
            let h = h.trim();
            current = Some(h);
            sections.entry(h).or_default();
            continue;
        }
        if !in_code && line.starts_with("# ") {
            current = None;
            continue;
        }
        if let Some(h) = current {
            sections.entry(h).or_default().push(line);
        }
    }
    let body = |name: &str| -> String {
        sections
            .get(name)
            .map(|ls| ls.join("\n").trim().to_string())
            .unwrap_or_default()
    };
    let migration = body("本番への移行");
    let unresolved = body("未解決事項");
    ProgressSections {
        migration_required: !migration.is_empty() && !is_none_note(&migration),
        unresolved: if is_none_note(&unresolved) {
            Vec::new()
        } else {
            unresolved
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.trim_end().to_string())
                .collect()
        },
        proposals: proposal_items(&body("提案")),
    }
}

/// 「## 提案」の本文の項目（番号と 1 行目）。項目は行頭の `N.`・`N)`・`-`・`*`（番号の無い項目は出現順の番号）。
/// 項目の記号が無い本文は 1 件の提案とみなす。空・「なし」だけなら空（提案ゼロは正常）。
fn proposal_items(body: &str) -> Vec<ProposalFact> {
    if body.is_empty() || is_none_note(body) {
        return Vec::new();
    }
    let mut items: Vec<ProposalFact> = Vec::new();
    for line in body.lines() {
        let numbered = line
            .split_once(['.', ')'])
            .filter(|(n, rest)| {
                !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) && rest.starts_with(' ')
            })
            .and_then(|(n, rest)| Some((n.parse::<usize>().ok()?, rest)));
        let item = match numbered {
            Some((n, rest)) => Some((n, rest)),
            None => line
                .strip_prefix("- ")
                .or_else(|| line.strip_prefix("* "))
                .map(|rest| (items.len() + 1, rest)),
        };
        if let Some((number, rest)) = item {
            items.push(ProposalFact {
                number,
                first_line: rest.trim().to_string(),
            });
        }
    }
    if items.is_empty()
        && let Some(first) = body.lines().map(str::trim).find(|l| !l.is_empty())
    {
        items.push(ProposalFact {
            number: 1,
            first_line: first.to_string(),
        });
    }
    items
}

/// 節の本文が「なし」「不要」だけか（箇条書きの記号・句点・括弧の補足は無視する）。
fn is_none_note(body: &str) -> bool {
    let first = body.trim().trim_start_matches(['-', '*', ' ']).trim_start();
    ["なし", "無し", "不要", "特になし", "ありません"]
        .iter()
        .any(|w| first.starts_with(w))
        && body.lines().filter(|l| !l.trim().is_empty()).count() == 1
}

fn delivery_state_label(state: DeliveryState) -> &'static str {
    match state {
        DeliveryState::Reviewing => "reviewing",
        DeliveryState::MergeQueued => "merge_queued",
        DeliveryState::Merging => "merging",
        DeliveryState::Preparing => "preparing",
        DeliveryState::Ready => "ready",
        DeliveryState::Blocked => "blocked",
    }
}

fn short_sha(sha: &str) -> &str {
    sha.get(..12).unwrap_or(sha)
}

fn excerpt(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let head: String = flat.chars().take(max).collect();
    format!("{head}…")
}

/// 字数の上限（題名・目的・申告の抜粋）。
const TITLE_CHARS: usize = 120;
const OBJECTIVE_CHARS: usize = 600;
const OUTCOME_CHARS: usize = 300;
/// 事実ブロックに並べる子 task・段・成果物の上限（暴走しないため）。
const LIST_MAX: usize = 20;

/// web のリンク（`<base>/tasks/<id>`）。`base` の末尾の `/` は外す。
pub fn task_url(base_url: &str, task_id: TaskId) -> String {
    format!("{}/tasks/{task_id}", base_url.trim_end_matches('/'))
}

/// D5: スレッドへのリンク（`<base>/?thread=<thread_id>`）。
pub fn thread_url(base_url: &str, thread_id: &str) -> String {
    format!("{}/?thread={thread_id}", base_url.trim_end_matches('/'))
}

fn integration_line(facts: &RootDoneFacts) -> String {
    match (&facts.integration_commit, &facts.release) {
        (Some(c), Some(r)) => format!("{}（release {}）", short_sha(c), short_sha(r)),
        (Some(c), None) => short_sha(c).to_string(),
        (None, _) => match &facts.delivery_skipped {
            Some(why) => format!("取り込みなし（{}）", excerpt(why, TITLE_CHARS)),
            None => match facts.delivery_state {
                Some(state) => format!("取り込み途中（delivery {}）", delivery_state_label(state)),
                None => "取り込みなし".to_string(),
            },
        },
    }
}

fn migration_line(facts: &RootDoneFacts) -> &'static str {
    match &facts.progress {
        Some(p) if p.migration_required => "あり（進捗ファイルの『本番への移行』を見る）",
        Some(_) => "なし",
        None => "不明（進捗ファイルなし）",
    }
}

/// 進捗の未解決事項を facts に写す行数の上限（残りは進捗ファイルを見る）。
const UNRESOLVED_LINES: usize = 12;

fn verdict_label(pass: Option<bool>) -> &'static str {
    match pass {
        Some(true) => "合格",
        Some(false) => "不合格",
        None => "判定の記録なし",
    }
}

/// ADR 2026-12-16-objective-decision-loop D1: 受け入れ条件ごとに番号・条件の文・合否・証拠
/// （check の種類と command の結果、reviewer の verdict の 1 行目）。
fn acceptance_lines(out: &mut String, facts: &RootDoneFacts) {
    if facts.acceptance.is_empty() {
        out.push_str("達成条件: 記録なし\n");
        return;
    }
    out.push_str("達成条件（受け入れ条件ごと）:\n");
    for c in facts.acceptance.iter().take(LIST_MAX) {
        let text = if c.text.trim().is_empty() {
            "（条件の文なし）".to_string()
        } else {
            excerpt(&c.text, OUTCOME_CHARS)
        };
        out.push_str(&format!("- {} {}: {text}\n", c.idx, verdict_label(c.pass)));
        let kind = match (c.check.as_deref(), &c.command) {
            (Some(kind), _) => kind,
            (None, Some(_)) => "command",
            (None, None) => "check 不明",
        };
        let mut evidence = match &c.command {
            Some(result) => format!("{kind}（{result}）"),
            None => kind.to_string(),
        };
        if let Some(v) = &c.verdict {
            evidence.push_str(&format!("。判定: {}", excerpt(v, OUTCOME_CHARS)));
        }
        out.push_str(&format!("  証拠: {evidence}\n"));
    }
}

fn joined_indices(facts: &RootDoneFacts, pass: Option<bool>) -> String {
    facts
        .acceptance
        .iter()
        .filter(|c| c.pass == pass)
        .map(|c| c.idx.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// D1: 未達点（不合格の条件・判定の記録が無い条件・進捗の未解決事項の抜粋）。どれも無ければ「なし」。
fn unmet_lines(out: &mut String, facts: &RootDoneFacts) {
    let failed = joined_indices(facts, Some(false));
    let unjudged = joined_indices(facts, None);
    let unresolved = facts.progress.as_ref().map(|p| p.unresolved.as_slice());
    if failed.is_empty() && unjudged.is_empty() && unresolved.is_some_and(<[String]>::is_empty) {
        out.push_str("未達点: なし\n");
        return;
    }
    out.push_str("未達点:\n");
    if !failed.is_empty() {
        out.push_str(&format!("- 不合格の条件: {failed}\n"));
    }
    if !unjudged.is_empty() {
        out.push_str(&format!("- 判定の記録が無い条件: {unjudged}\n"));
    }
    match unresolved {
        None => out.push_str("- 未解決事項: 不明（進捗ファイルなし）\n"),
        Some([]) => {}
        Some(lines) => {
            out.push_str("- 未解決事項（進捗の抜粋）:\n");
            for line in lines.iter().take(UNRESOLVED_LINES) {
                let indent = line.len() - line.trim_start().len();
                out.push_str(&format!(
                    "  {}{}\n",
                    &line[..indent],
                    excerpt(line, OUTCOME_CHARS)
                ));
            }
            if lines.len() > UNRESOLVED_LINES {
                out.push_str(&format!(
                    "  …（残り {} 行は進捗ファイルの『未解決事項』）\n",
                    lines.len() - UNRESOLVED_LINES
                ));
            }
        }
    }
}

/// D1: 進捗の提案（番号と 1 行目）と、task にしなかった `followups.json` の件名。提案ゼロは「提案: なし」（正常）。
/// CoS が目的ごとに判断する材料で、人の TODO ではない。
fn proposal_lines(out: &mut String, facts: &RootDoneFacts) {
    let progress = facts.progress.as_ref().map(|p| p.proposals.as_slice());
    let followups = facts.followup_proposals.as_slice();
    match progress {
        None if followups.is_empty() => {
            out.push_str("提案: 不明（進捗ファイルなし）\n");
            return;
        }
        Some([]) if followups.is_empty() => {
            out.push_str("提案: なし\n");
            return;
        }
        None => out.push_str("提案（進捗の提案は不明。進捗ファイルなし）:\n"),
        Some(_) => out.push_str("提案:\n"),
    }
    for (source, items) in [
        ("", progress.unwrap_or_default()),
        ("followups.json ", followups),
    ] {
        for item in items.iter().take(LIST_MAX) {
            out.push_str(&format!(
                "- {source}{}. {}\n",
                item.number,
                excerpt(&item.first_line, OUTCOME_CHARS)
            ));
        }
    }
}

/// D4: CoS スレッドに置く事実ブロック（system message。CoS 入力にもなる）。`base_url` があれば task へのリンクを入れる。
pub fn facts_block(facts: &RootDoneFacts, base_url: Option<&str>) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "root task『{}』が完了しました（{}）。\n",
        excerpt(&facts.title, TITLE_CHARS),
        facts.task_id
    ));
    if let Some(base) = base_url {
        out.push_str(&format!("task: {}\n", task_url(base, facts.task_id)));
    }
    out.push_str(&format!(
        "\n目的: {}\n",
        excerpt(&facts.objective, OBJECTIVE_CHARS)
    ));
    if !facts.phases.is_empty() {
        out.push_str("\n段の統合:\n");
        for p in facts.phases.iter().take(LIST_MAX) {
            let head = if p.head.is_empty() {
                "-"
            } else {
                short_sha(&p.head)
            };
            out.push_str(&format!("- {} → {head}\n", p.phase));
        }
    }
    if !facts.children.is_empty() {
        out.push_str("\n子 task:\n");
        for c in facts.children.iter().take(LIST_MAX) {
            out.push_str(&format!(
                "- {}（{}）\n",
                excerpt(&c.title, TITLE_CHARS),
                c.status.as_str()
            ));
        }
    }
    out.push_str(&format!("\n統合 commit: {}\n", integration_line(facts)));
    if facts.artifacts.is_empty() {
        out.push_str("成果物: なし\n");
    } else {
        out.push_str("成果物:\n");
        for a in facts.artifacts.iter().take(LIST_MAX) {
            out.push_str(&format!("- {a}\n"));
        }
    }
    acceptance_lines(&mut out, facts);
    out.push_str(&format!("本番への移行: {}\n", migration_line(facts)));
    unmet_lines(&mut out, facts);
    proposal_lines(&mut out, facts);
    objectives::objective_lines(&mut out, facts.objectives.as_ref());
    if let Some(o) = &facts.worker_outcome {
        out.push_str(&format!(
            "\n（参考・worker の申告）{}\n",
            excerpt(o, OUTCOME_CHARS)
        ));
    }
    out
}

/// D6: CoS が使えないときの Discord 向け短文（決定的）。`base_url` は必須で、空ならエラー（D5: リンク無しで
/// 成功扱いにしない）。スレッドがあればスレッドへのリンクも付ける。
pub fn fallback_body(
    facts: &RootDoneFacts,
    base_url: &str,
    thread_id: Option<&str>,
) -> Result<String, &'static str> {
    if base_url.trim().is_empty() {
        return Err("notify.web_base_url is missing or invalid");
    }
    let artifacts = if facts.artifacts.is_empty() {
        "なし".to_string()
    } else {
        format!("{} 件", facts.artifacts.len())
    };
    let mut out = format!(
        "完了: {}\n統合 commit: {}\n成果物: {artifacts}\n本番への移行: {}\n（CoS のまとめは無し: 決定的な短文）\n{}",
        excerpt(&facts.title, TITLE_CHARS),
        integration_line(facts),
        migration_line(facts),
        task_url(base_url, facts.task_id)
    );
    if let Some(thread) = thread_id {
        out.push('\n');
        out.push_str(&thread_url(base_url, thread));
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
