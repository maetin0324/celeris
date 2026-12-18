//! ADR 2026-11-11-cos-skill-sync D3: do the KB's CoS skills fit this daemon's config?
//!
//! The repo (`config/skills/`) is the source of the CoS skills and the KB's `skills/` is where a
//! promotion deploys them (`scripts/selfdeploy/sync-skills.sh`). [`check`] is the pure,
//! deterministic part of the gate before a CoS run is claimed: the triage skill's
//! `metadata.version` must equal `[cos.triage] policy_version`, and every file the Core names
//! ([`CORE_SKILL_FILES`]) or a mounted `SKILL.md` links to (`](name.md)` next to it) must exist.
//! The dispatcher's `task_dispatch::cos_skill_gate::SkillGate` holds the claim and records the
//! notice of a hold that lasts [`HOLD_NOTICE_AFTER_SECS`], numbered by [`hold_episode`] (付記 A2・A3).
//! File reads only, no judgment.

use std::collections::BTreeSet;
use std::path::Path;

/// The CoS skills every CoS run may mount (`cos-operator` always; the triage skill is
/// `[cos.triage] policy_skill`).
pub const OPERATOR_SKILL: &str = "cos-operator";

/// The skill files the Core (`task_worker::cos_chat::core`) tells the CoS to read, `(skill, file)`.
/// `task_dispatch::cos_skill_gate`'s test pins this list to the Core text.
pub const CORE_SKILL_FILES: &[(&str, &str)] = &[
    (OPERATOR_SKILL, "SKILL.md"),
    (OPERATOR_SKILL, "consult.md"),
    (OPERATOR_SKILL, "operations.md"),
    (OPERATOR_SKILL, "deploy.md"),
];

/// ADR 2026-11-11-cos-skill-sync 付記 A2: a hold is noticed once one daemon process has seen it
/// for this long (longer than a promotion's hold, shorter than `fallback_after_secs`).
pub const HOLD_NOTICE_AFTER_SECS: i64 = 300;
/// 付記 A4: the notice group of a hold. The CoS fallback hands its items to the person at once.
pub const HOLD_NOTICE_GROUP: &str = "bad_news:cos:skill_drift";
/// 付記 A5: the notice group of a noticed hold that ended.
pub const HOLD_RESOLVED_GROUP: &str = "auto_recovered:cos:skill_drift";
/// 付記 A3: the source keys of the numbered holds, `cos:skill-hold:<n>[:resolved]`.
pub const HOLD_SOURCE_PREFIX: &str = "cos:skill-hold:";
const RESOLVED_SUFFIX: &str = ":resolved";

/// The source key of the notice of hold `n` (付記 A3).
pub fn hold_source_key(n: u64) -> String {
    format!("{HOLD_SOURCE_PREFIX}{n}")
}

/// The source key of the notice that hold `n` ended (付記 A5).
pub fn hold_resolved_source_key(n: u64) -> String {
    format!("{HOLD_SOURCE_PREFIX}{n}{RESOLVED_SUFFIX}")
}

/// Where the numbered holds stand (付記 A3), read from the recorded source keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldEpisode {
    /// The latest noticed hold, while its end is not recorded.
    pub open: Option<u64>,
    /// The number of the next hold.
    pub next: u64,
}

impl HoldEpisode {
    /// The number a hold seen now belongs to: the open one, else a new one.
    pub fn current(self) -> u64 {
        self.open.unwrap_or(self.next)
    }
}

/// [`HoldEpisode`] from the notice store's source keys under [`HOLD_SOURCE_PREFIX`] (others are ignored).
pub fn hold_episode<'a>(keys: impl IntoIterator<Item = &'a str>) -> HoldEpisode {
    let (mut held, mut resolved) = (BTreeSet::new(), BTreeSet::new());
    for key in keys {
        let Some(rest) = key.strip_prefix(HOLD_SOURCE_PREFIX) else {
            continue;
        };
        match rest.strip_suffix(RESOLVED_SUFFIX) {
            Some(n) => n.parse::<u64>().ok().map(|n| resolved.insert(n)),
            None => rest.parse::<u64>().ok().map(|n| held.insert(n)),
        };
    }
    let last = held.last().copied();
    HoldEpisode {
        open: last.filter(|n| !resolved.contains(n)),
        next: last.map_or(1, |n| n.saturating_add(1)),
    }
}

/// Why the KB's CoS skills do not fit this daemon's config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillDrift {
    pub policy_skill: String,
    /// `metadata.version` of the triage skill (`None`: no `SKILL.md` or no version in it).
    pub skill_version: Option<String>,
    pub policy_version: String,
    /// `<skill>/<file>` paths under the KB's `skills/` that are missing, sorted.
    pub missing: Vec<String>,
}

impl SkillDrift {
    /// One string per distinct drift: the log line is written once per key (the notice is per hold,
    /// 付記 A3).
    pub fn key(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.policy_skill,
            self.skill_version.as_deref().unwrap_or("-"),
            self.policy_version,
            self.missing.join(",")
        )
    }

    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if self.skill_version.as_deref() != Some(self.policy_version.as_str()) {
            parts.push(format!(
                "KB の skill {} の版は {}、config の [cos.triage] policy_version は {}",
                self.policy_skill,
                self.skill_version.as_deref().unwrap_or("（無し）"),
                self.policy_version
            ));
        }
        if !self.missing.is_empty() {
            parts.push(format!(
                "KB の skills/ に無い file: {}",
                self.missing.join(", ")
            ));
        }
        parts.join("。")
    }
}

/// See the module doc. `skills_root` is the KB's `skills/` directory.
pub fn check(
    skills_root: &Path,
    policy_skill: &str,
    policy_version: &str,
) -> Result<(), SkillDrift> {
    let mut missing = BTreeSet::new();
    for (skill, file) in CORE_SKILL_FILES {
        if !skills_root.join(skill).join(file).is_file() {
            missing.insert(format!("{skill}/{file}"));
        }
    }
    let mut skill_version = None;
    for skill in [OPERATOR_SKILL, policy_skill] {
        let Ok(text) = std::fs::read_to_string(skills_root.join(skill).join("SKILL.md")) else {
            missing.insert(format!("{skill}/SKILL.md"));
            continue;
        };
        for file in sibling_links(&text) {
            if !skills_root.join(skill).join(&file).is_file() {
                missing.insert(format!("{skill}/{file}"));
            }
        }
        if skill == policy_skill {
            skill_version = metadata_version(&text);
        }
    }
    if missing.is_empty() && skill_version.as_deref() == Some(policy_version) {
        return Ok(());
    }
    Err(SkillDrift {
        policy_skill: policy_skill.to_owned(),
        skill_version,
        policy_version: policy_version.to_owned(),
        missing: missing.into_iter().collect(),
    })
}

/// `metadata.version` of a `SKILL.md` front matter (quotes stripped).
pub fn metadata_version(skill_md: &str) -> Option<String> {
    let mut lines = skill_md.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut in_metadata = false;
    for line in lines {
        if line.trim() == "---" {
            return None;
        }
        if !line.starts_with([' ', '\t']) {
            in_metadata = line.trim_end() == "metadata:";
            continue;
        }
        if let Some(value) = in_metadata
            .then(|| line.trim().strip_prefix("version:"))
            .flatten()
        {
            let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
            return (!value.is_empty()).then(|| value.to_owned());
        }
    }
    None
}

/// Markdown links to a file next to `SKILL.md` (`](name.md)`, no directory, no URL, no anchor).
fn sibling_links(skill_md: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for piece in skill_md.split("](").skip(1) {
        let Some(target) = piece.split(')').next() else {
            continue;
        };
        let target = target.split('#').next().unwrap_or_default();
        if target.ends_with(".md") && !target.contains(['/', ':', ' ']) {
            out.insert(target.to_owned());
        }
    }
    out
}

/// A KB `skills/` tree that passes [`check`] for `policy_skill`/`policy_version` (stub bodies).
/// For tests of other crates that start CoS runs; production KBs get the repo's skills.
#[doc(hidden)]
pub fn write_fixture(
    skills_root: &Path,
    policy_skill: &str,
    policy_version: &str,
) -> std::io::Result<()> {
    for (skill, file) in CORE_SKILL_FILES {
        let dir = skills_root.join(skill);
        std::fs::create_dir_all(&dir)?;
        if *file != "SKILL.md" {
            std::fs::write(dir.join(file), format!("# {file}\n"))?;
        }
    }
    std::fs::write(
        skills_root.join(OPERATOR_SKILL).join("SKILL.md"),
        format!("---\nname: {OPERATOR_SKILL}\ndescription: test skill\n---\n# {OPERATOR_SKILL}\n"),
    )?;
    let dir = skills_root.join(policy_skill);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("SKILL.md"),
        format!(
            "---\nname: {policy_skill}\ndescription: test skill\nmetadata:\n  version: \"{policy_version}\"\n---\n# {policy_skill}\n"
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 付記 A3: the open hold keeps its number (a restart or a second daemon records the same key),
    /// and a hold after a recorded end gets the next one.
    #[test]
    fn hold_episodes_are_numbered_from_the_recorded_keys() {
        let none = hold_episode(["cos:skill-drift:old-pair", "other"]);
        assert_eq!((none.open, none.current()), (None, 1));
        let open = hold_episode([
            "cos:skill-hold:1:resolved",
            "cos:skill-hold:1",
            "cos:skill-hold:2",
        ]);
        assert_eq!((open.open, open.current()), (Some(2), 2));
        let ended = hold_episode([
            "cos:skill-hold:2",
            "cos:skill-hold:2:resolved",
            "cos:skill-hold:1",
        ]);
        assert_eq!((ended.open, ended.current()), (None, 3));
        assert_eq!(hold_source_key(3), "cos:skill-hold:3");
        assert_eq!(hold_resolved_source_key(3), "cos:skill-hold:3:resolved");
    }

    #[test]
    fn version_mismatch_and_missing_files_are_drift() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_fixture(dir.path(), "cos-inbox-triage", "10").expect("fixture");
        let drift = check(dir.path(), "cos-inbox-triage", "11").expect_err("drift");
        assert_eq!(drift.skill_version.as_deref(), Some("10"));
        assert!(drift.missing.is_empty());
        assert_eq!(check(dir.path(), "cos-inbox-triage", "10"), Ok(()));

        std::fs::remove_file(dir.path().join("cos-operator/consult.md")).expect("rm");
        std::fs::write(
            dir.path().join("cos-operator/SKILL.md"),
            "---\nname: cos-operator\n---\nsee [x](project-controller.md) and [adr](../a/b.md)\n",
        )
        .expect("skill");
        let drift = check(dir.path(), "cos-inbox-triage", "10").expect_err("missing");
        assert_eq!(
            drift.missing,
            vec![
                "cos-operator/consult.md".to_owned(),
                "cos-operator/project-controller.md".to_owned()
            ]
        );
        assert_ne!(drift.key(), "");
    }

    #[test]
    fn metadata_version_reads_only_the_metadata_block() {
        assert_eq!(
            metadata_version("---\nname: x\nmetadata:\n  author: c\n  version: \"11\"\n---\n"),
            Some("11".into())
        );
        assert_eq!(metadata_version("---\nversion: 3\n---\n"), None);
        assert_eq!(metadata_version("# no front matter\n"), None);
    }
}
