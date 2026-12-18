//! The context a CoS chat run reads besides its thread (ADR 2026-11-11-cos-standing-context D1/D2,
//! ADR 2026-10-27-relayed-instructions D4): the standing context (role, delegated grants, user
//! pages, CoS's memory page, KB entry) and the unexpired relays of the thread. Deterministic: it
//! reads the store, the KB files and the org; no LLM.
//!
//! [`discussion_files`] checks the other way: the draft and summary files a CoS run leaves for its
//! reply (ADR 2026-11-21-chat-discussion-mode D3・D6), against the same store.

use std::path::Path;

/// D3・D6: CoS の返事に付ける案・要約の file の検査と、その引用の書き込み（dispatcher の外）。
pub(crate) mod discussion_files;

use task_core::authority::grant_denial;
use task_core::chat::ChatDiscussionMode;
use task_core::chat::ChatRunSessionMode;
use task_core::chat::ChatThreadKind;
use task_core::store::SqliteStore;
use task_core::{MountKind, OrgKind};
use task_worker::protocol::{
    COS_MEMORY_PAGE, CosChatContext, CosChatInboxItem, CosChatRelayedInstruction,
    CosStandingContext, CosStandingGrant, CosStandingPage, CosThreadRole, RunContext,
    SessionHandle, SkillMount,
};
use time::OffsetDateTime;

/// The KB directory of the user pages (D1).
const USER_DIR: &str = "user/";

/// D1 identity: the role follows the thread kind. A legacy thread is served like the general one.
pub fn thread_role(kind: Option<ChatThreadKind>) -> CosThreadRole {
    match kind {
        Some(ChatThreadKind::Project) => CosThreadRole::Project,
        Some(ChatThreadKind::Review) => CosThreadRole::Review,
        Some(ChatThreadKind::General | ChatThreadKind::Legacy) | None => CosThreadRole::General,
    }
}

/// D2: the standing context of one CoS chat run. `project` is the thread's project in a project
/// thread (only its grants), `None` elsewhere (every project's grants). An unreadable ledger fails
/// the launch (fail closed); a missing KB only leaves the KB sections empty.
pub fn standing_context(
    store: &SqliteStore,
    kb_root: &Path,
    kind: Option<ChatThreadKind>,
    project: Option<&str>,
    now: OffsetDateTime,
) -> Result<CosStandingContext, String> {
    let role = thread_role(kind);
    let projects: Vec<String> = match (role, project) {
        (CosThreadRole::Project, Some(id)) => vec![id.to_owned()],
        (CosThreadRole::Project, None) => Vec::new(),
        _ => store
            .project_list()
            .map_err(|e| format!("projects unavailable: {e}"))?
            .into_iter()
            .map(|p| p.id.to_string())
            .collect(),
    };
    // ADR 2026-11-11-cos-standing-context D2/D4: every thread also reads the global ledger. A
    // project's ledger already lists the global rows, so each grant is taken once.
    let mut ledgers = projects;
    ledgers.push(task_core::authority::GLOBAL_LEDGER.to_owned());
    let mut seen = std::collections::BTreeSet::new();
    let mut grants = Vec::new();
    for id in &ledgers {
        let ledger = store
            .authority_grants(id)
            .map_err(|e| format!("authority ledger unavailable: {e}"))?;
        for grant in ledger
            .into_iter()
            .filter(|g| grant_denial(g, now).is_none() && seen.insert(g.id.clone()))
        {
            let source_excerpt = store
                .authority_source_excerpt(&grant.source)
                .map_err(|e| format!("authority ledger unavailable: {e}"))?;
            grants.push(CosStandingGrant {
                id: grant.id,
                project_id: grant.project_id,
                scope_kind: grant.scope.kind.as_str().to_owned(),
                scope_ref: grant.scope.reference,
                action_class: grant.action_class.as_str().to_owned(),
                expires_at: grant.expires_at,
                budget_remaining: grant.budget - grant.consumed,
                note: grant.note,
                source: format!("{}:{}", grant.source.kind.as_str(), grant.source.reference),
                source_excerpt,
                created_at: grant.created_at,
            });
        }
    }
    // Newest first; the renderer drops from the end.
    grants.sort_by(|a, b| (&b.created_at, &b.id).cmp(&(&a.created_at, &a.id)));
    let org = store
        .org_list()
        .map_err(|e| format!("organization unavailable: {e}"))?;
    let knowledge_scopes = org
        .iter()
        .find(|n| n.kind == OrgKind::Secretary)
        .map(|cos| task_core::resolve_profile(&org, &cos.id).knowledge)
        .unwrap_or_default()
        .into_iter()
        .map(|m| match m.kind {
            MountKind::Kb => m.scope.unwrap_or_default(),
            _ => m.label(),
        })
        .collect();
    let (user_pages, memory) = if task_ops::knowledge::exists(kb_root) {
        let user_pages = task_ops::knowledge::list_pages(kb_root)
            .into_iter()
            .filter(|p| p.starts_with(USER_DIR))
            .filter_map(|p| kb_page(kb_root, &p))
            .collect();
        (user_pages, kb_page(kb_root, COS_MEMORY_PAGE))
    } else {
        (Vec::new(), None)
    };
    Ok(CosStandingContext {
        role,
        grants,
        user_pages,
        memory,
        knowledge_scopes,
    })
}

/// One KB page without its front matter; the title is the front matter's, else the file name.
fn kb_page(root: &Path, path: &str) -> Option<CosStandingPage> {
    let raw = task_ops::knowledge::read_page(root, path)?;
    let (front, body) = task_core::knowledge::front_matter(&raw);
    let title = front
        .title
        .unwrap_or_else(|| path.rsplit('/').next().unwrap_or(path).to_owned());
    Some(CosStandingPage {
        path: path.to_owned(),
        title,
        body: body.trim().to_owned(),
    })
}

/// ADR 2026-10-27-relayed-instructions D4: the unexpired relays of the thread. A standing forward
/// (ADR 2026-11-11-cos-standing-context D4) is listed only while its grant still backs it, by the
/// same rule the forward passed ([`task_core::authority::forward_gap`]); an unreadable ledger
/// fails the launch (fail closed).
pub fn relayed_instructions(
    store: &SqliteStore,
    thread_id: &str,
    now: OffsetDateTime,
) -> Result<Vec<CosChatRelayedInstruction>, String> {
    let mut out = Vec::new();
    for message in store
        .chat_relayed_instructions(thread_id, now)
        .map_err(|e| format!("relayed instructions unavailable: {e}"))?
    {
        let Some(relay) = message.relay else { continue };
        if let Some(grant) = &relay.grant_id {
            let row = store
                .authority_grant(grant)
                .map_err(|e| format!("authority ledger unavailable: {e}"))?;
            let source = relay.source.as_ref().map_or("", |s| s.message_id.as_str());
            let project = relay.scope.project_id.as_deref();
            if task_core::authority::forward_gap(Some(row), true, project, source, now).is_err() {
                continue;
            }
        }
        out.push(CosChatRelayedInstruction {
            message_id: message.id,
            seq: i64::try_from(message.seq).unwrap_or(i64::MAX),
            text: message.text,
            relayed_by: relay.relayed_by,
            said_at: relay.said_at,
            task_ids: relay.scope.task_ids,
            expires_at: relay.scope.expires_at,
            grant_id: relay.grant_id,
        });
    }
    Ok(out)
}

/// ADR 2026-11-21-chat-discussion-mode D1.2: the run's mode for the CoS prompt hint, derived by
/// [`task_core::discussion_mode::discussion_mode_of_run`]; `None` for `execute`. An unreadable run
/// fails the launch (fail closed). The API refuses the operations whatever the prompt says.
pub fn discussion_mode(
    store: &SqliteStore,
    thread_id: &str,
    run_id: &str,
) -> Result<Option<ChatDiscussionMode>, String> {
    let run = store
        .chat_run_discussion_mode(thread_id, run_id)
        .map_err(|e| format!("discussion mode unavailable: {e}"))?;
    Ok(Some(run.mode).filter(|mode| *mode != ChatDiscussionMode::Execute))
}

/// D2: the `RunContext` of a CoS chat run. Every field is written out: a CoS run carries its thread
/// context, the standing context and the mounted skills in `cos_chat`/`skills`/`session`, and none
/// of the task-run sections (node memory, standing rules, organization, …), whose CoS counterparts
/// are in `cos_chat.standing`.
pub fn cos_run_context(
    chat: CosChatContext,
    skills: Vec<SkillMount>,
    session_id: &str,
    mode: ChatRunSessionMode,
) -> RunContext {
    RunContext {
        browser: None,
        browser_policy: None,
        prior_review: Vec::new(),
        inputs: Vec::new(),
        answers: Vec::new(),
        review: None,
        role: None,
        // ADR 2026-11-21-ancestor-objective-in-prompts D1: CoS の対話の task は木の中に無い（祖先も子も持たない）。
        lineage: Default::default(),
        available_genres: Vec::new(),
        node: None,
        memory: None,
        conversation: Vec::new(),
        standing_rules: Vec::new(),
        organization: Vec::new(),
        clusters: Vec::new(),
        conversation_addressee: None,
        work_genre: None,
        recent_work: Vec::new(),
        subject_genre: None,
        workspace: None,
        comments: Vec::new(),
        previous_run: Default::default(),
        comments_enabled: false,
        profile: None,
        mode: None,
        knowledge: None,
        active_projects: Vec::new(),
        session: Some(SessionHandle {
            adapter: "claude-code".to_owned(),
            session_id: session_id.to_owned(),
            resume: mode == ChatRunSessionMode::Resumed,
        }),
        session_diff: Vec::new(),
        skills,
        continuation: None,
        work_unit: None,
        execution_planner: None,
        decision_requests: false,
        direct_route: None,
        cos_chat: Some(chat),
        routing_context_ref: None,
        input_attachments: Vec::new(),
        campaign: None,
    }
}

/// ADR 2026-11-12-cos-triage-scope D4: attach the deterministic match (`task_ops::triage_match`, the
/// same function the resolve API uses) to each inbox item handed to a CoS run. The project of an
/// item is its thread's; the recommendation of a `failed` item is the derived item's (ADR
/// 2026-12-15-reviewer-not-judged-failure 付記 A4). Reads the store only; no LLM. A store error
/// fails the launch.
pub fn with_triage_match(
    store: &SqliteStore,
    mut items: Vec<CosChatInboxItem>,
    now: OffsetDateTime,
) -> Result<Vec<CosChatInboxItem>, String> {
    let mut projects: std::collections::HashMap<String, Option<String>> = Default::default();
    for item in &mut items {
        let thread = item.thread_id.clone().unwrap_or_default();
        if !projects.contains_key(&thread) {
            let project = store
                .chat_thread_get(&thread)
                .map_err(|e| format!("CoS inbox thread unavailable: {e}"))?
                .and_then(|t| t.project_id);
            projects.insert(thread.clone(), project);
        }
        // ADR 2026-12-15-reviewer-not-judged-failure 付記 A4: the match reads the recommendation of `failed` items only.
        let recommended = match task_ops::human_inbox::InboxKind::from_name(&item.source_kind) {
            Some(task_ops::human_inbox::InboxKind::Failed) => {
                task_ops::human_inbox::failed_item_recommendation(store, &item.source_key)
                    .map_err(|e| format!("CoS triage match unavailable (failed item): {e}"))?
            }
            _ => None,
        };
        let input = task_ops::triage_match::MatchInput {
            source_kind: &item.source_kind,
            source_key: &item.source_key,
            title: &item.summary,
            body: &item.detail,
            project_id: projects.get(&thread).and_then(|p| p.as_deref()),
            recommended: recommended.as_deref(),
        };
        item.triage_match = task_ops::triage_match::match_item(store, input, now)
            .map_err(|e| format!("CoS triage match unavailable (authority ledger): {e}"))?
            .prompt_line();
    }
    Ok(items)
}

#[cfg(test)]
mod tests;
