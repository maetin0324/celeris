//! ADR 2026-11-11-cos-skill-sync D3: may a CoS chat run start with the skills the KB holds?
//!
//! Before a CoS run is claimed the dispatcher asks [`SkillGate::ready`], which runs the pure
//! [`task_ops::cos_skill_gate::check`]. On drift no run is claimed. 付記 A2–A5: a hold that this
//! process has seen for `HOLD_NOTICE_AFTER_SECS` is noticed once, under the hold number of
//! [`task_ops::cos_skill_gate::hold_episode`] (the source key is durable, so ticks, a restart or a
//! second daemon do not repeat it, and a later hold gets a new number even with the same drift).
//! The CoS fallback hands that notice to the person at once (`HOLD_NOTICE_GROUP`). When a noticed hold
//! ends, one `AutoRecovered` notice says so. Deterministic file reads only, no judgment.

use std::path::Path;

use task_core::SqliteStore;
use task_core::feed::{NoticeEvent, NoticeKind};
use task_ops::cos_skill_gate::{
    HOLD_NOTICE_AFTER_SECS, HOLD_NOTICE_GROUP, HOLD_RESOLVED_GROUP, HOLD_SOURCE_PREFIX,
    HoldEpisode, SkillDrift, check, hold_episode, hold_resolved_source_key, hold_source_key,
};
use time::OffsetDateTime;

/// The CoS gate of one dispatcher. Process-local hints only: the noticed holds are in the notice
/// store (付記 A3).
#[derive(Debug, Default)]
pub(crate) struct SkillGate {
    /// The drift last logged, so a held tick does not log it again.
    logged: Option<String>,
    /// When this process first saw the current hold (付記 A2).
    held_since: Option<OffsetDateTime>,
    /// The noticed hold this process knows is not resolved: `None` until the notice store is read,
    /// then `Some(None)` or `Some(Some(n))`.
    open: Option<Option<u64>>,
}

impl SkillGate {
    /// `true` when CoS runs may start. `kb_root` is `[knowledge] root`.
    pub(crate) fn ready(
        &mut self,
        store: &SqliteStore,
        kb_root: &Path,
        (policy_skill, policy_version): (&str, &str),
        now: OffsetDateTime,
    ) -> bool {
        let root = kb_root.join(task_core::knowledge::SKILLS_DIR);
        match check(&root, policy_skill, policy_version) {
            Ok(()) => {
                self.release(store, now);
                true
            }
            Err(drift) => {
                self.hold(store, &drift, now);
                false
            }
        }
    }

    fn hold(&mut self, store: &SqliteStore, drift: &SkillDrift, now: OffsetDateTime) {
        let key = drift.key();
        if self.logged.as_deref() != Some(key.as_str()) {
            let detail = drift.describe();
            tracing::warn!(%detail, "CoS runs held: the KB's CoS skills do not fit [cos.triage]");
            self.logged = Some(key);
        }
        let since = *self.held_since.get_or_insert(now);
        if matches!(self.open, Some(Some(_)))
            || (now - since).whole_seconds() < HOLD_NOTICE_AFTER_SECS
        {
            return;
        }
        let Some(n) = episode(store).map(HoldEpisode::current) else {
            return;
        };
        let detail = drift.describe();
        let summary = format!(
            "{detail}。この daemon は {} から {} 分、CoS の run を止めています。運用者の作業: repo の skill を KB に写す配備（promote.sh の \
             sync-skills 段、または scripts/selfdeploy/sync-skills.sh）を行うか、[cos.triage] policy_version を skill の版に合わせて \
             reload する。合った次の tick から CoS の run が起きる。",
            rfc3339(since),
            (now - since).whole_minutes()
        );
        let event = notice(
            hold_source_key(n),
            NoticeKind::BadNews,
            HOLD_NOTICE_GROUP,
            "CoS の skill が config と合わないので、CoS の run を止めています",
            summary,
            now,
        );
        if record(store, &event) {
            self.open = Some(Some(n));
        }
    }

    fn release(&mut self, store: &SqliteStore, now: OffsetDateTime) {
        self.logged = None;
        let since = self.held_since.take();
        let open = match self.open {
            Some(open) => open,
            None => match episode(store) {
                Some(e) => e.open,
                None => return,
            },
        };
        let Some(n) = open else {
            self.open = Some(None);
            return;
        };
        let seen = since.map_or_else(String::new, |s| {
            format!(
                "この daemon は {} 分止めていました。",
                (now - s).whole_minutes()
            )
        });
        let event = notice(
            hold_resolved_source_key(n),
            NoticeKind::AutoRecovered,
            HOLD_RESOLVED_GROUP,
            "CoS の skill が config と合ったので、CoS の run を再開しました",
            format!(
                "{}（{}）の止まりが解けました。{seen}運用者の作業はありません。",
                rfc3339(now),
                hold_source_key(n)
            ),
            now,
        );
        if record(store, &event) {
            self.open = Some(None);
        }
    }
}

/// 付記 A3: the numbered holds of the notice store, `None` (logged) when it cannot be read.
fn episode(store: &SqliteStore) -> Option<HoldEpisode> {
    match store.notice_source_keys(HOLD_SOURCE_PREFIX) {
        Ok(keys) => Some(hold_episode(keys.iter().map(String::as_str))),
        Err(error) => {
            tracing::error!(%error, "failed to read the CoS skill hold notices");
            None
        }
    }
}

fn notice(
    source_key: String,
    kind: NoticeKind,
    group: &str,
    title: &str,
    summary: String,
    at: OffsetDateTime,
) -> NoticeEvent {
    NoticeEvent {
        source_key,
        kind,
        group_key: group.to_owned(),
        title: title.to_owned(),
        summary,
        project_id: None,
        task_id: None,
        target: None,
        links: Vec::new(),
        at,
    }
}

/// `true` once the notice store has the event (recorded now or before).
fn record(store: &SqliteStore, event: &NoticeEvent) -> bool {
    match store.notice_record(event) {
        Ok(_) => true,
        Err(error) => {
            tracing::error!(%error, source_key = %event.source_key, "failed to record the CoS skill hold notice");
            false
        }
    }
}

fn rfc3339(at: OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use task_ops::cos_skill_gate::CORE_SKILL_FILES;
    use task_worker::protocol::CosChatContext;

    /// The gate's list of the files the Core names (`CORE_SKILL_FILES`) is exactly the `.md`
    /// files the Core text names, so a new reference in the Core cannot go unchecked before a CoS
    /// run. Not covered elsewhere: the gate's own tests use the list, not the Core text. Lives in
    /// task-dispatch, the one crate that sees both the Core (task-worker) and the list (task-ops).
    #[test]
    fn core_skill_files_follow_the_core_text() {
        let core = task_worker::cos_chat::core(&CosChatContext::default());
        let named: std::collections::BTreeSet<&str> = core
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == '_'))
            .filter(|w| w.ends_with(".md"))
            .collect();
        let listed: std::collections::BTreeSet<&str> = CORE_SKILL_FILES
            .iter()
            .map(|(_, f)| *f)
            .filter(|f| *f != "SKILL.md")
            .collect();
        assert_eq!(named, listed);
    }
}
