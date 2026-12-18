use super::super::Config;
use super::*;

fn load(text: &str) -> Result<Config, ConfigError> {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("celeris.toml");
    let text = format!("{text}\n");
    std::fs::write(&path, text).expect("write config");
    Config::load(&path)
}

#[test]
fn chat_config_defaults_follow_adr_d4() {
    let cfg = load("").expect("empty config loads");
    assert_eq!(cfg.cos.stream_retention_days, 30);
    let limits = cfg.chat_attachment_limits();
    assert_eq!(limits.max_file_bytes, 25 * 1024 * 1024);
    assert_eq!(limits.max_message_bytes, 100 * 1024 * 1024);
    assert_eq!(limits.max_files_per_message, 10);
    assert_eq!(limits.max_storage_bytes, 10 * 1024 * 1024 * 1024);
    assert_eq!(limits.orphan_ttl_hours, 24);
    assert_eq!(limits.unreferenced_retention_days, 30);
    // The config defaults and the store defaults are the same contract.
    let store = ChatAttachmentLimits::default();
    assert_eq!(limits.max_file_bytes, store.max_file_bytes);
    assert_eq!(limits.max_storage_bytes, store.max_storage_bytes);
    assert_eq!(cfg.cos.stream_retention(), time::Duration::days(30));
}

#[test]
fn chat_config_overrides_are_read() {
    let cfg = load(
        "[cos]\nstream_retention_days = 7\n\n[cos.attachments]\nmax_file_bytes = 1024\n\
         max_message_bytes = 4096\nmax_files_per_message = 3\nmax_storage_bytes = 65536\n\
         orphan_ttl_hours = 2\nunreferenced_retention_days = 5\n",
    )
    .expect("overrides load");
    assert_eq!(cfg.cos.stream_retention_days, 7);
    let limits = cfg.chat_attachment_limits();
    assert_eq!(limits.max_file_bytes, 1024);
    assert_eq!(limits.max_message_bytes, 4096);
    assert_eq!(limits.max_files_per_message, 3);
    assert_eq!(limits.max_storage_bytes, 65536);
    assert_eq!(limits.orphan_ttl_hours, 2);
    assert_eq!(limits.unreferenced_retention_days, 5);
}

#[test]
fn chat_config_partial_override_keeps_other_defaults() {
    let cfg = load("[cos.attachments]\nmax_files_per_message = 4\n").expect("partial");
    assert_eq!(cfg.cos.attachments.max_files_per_message, 4);
    assert_eq!(cfg.cos.attachments.max_file_bytes, 25 * 1024 * 1024);
    assert_eq!(cfg.cos.stream_retention_days, 30);
}

#[test]
fn chat_config_rejects_invalid_values() {
    for (text, needle) in [
        (
            "[cos]\nstream_retention_days = 0\n",
            "stream_retention_days",
        ),
        ("[cos.attachments]\nmax_file_bytes = 0\n", "max_file_bytes"),
        (
            "[cos.attachments]\nmax_file_bytes = 2048\nmax_message_bytes = 1024\n",
            "max_message_bytes",
        ),
        (
            "[cos.attachments]\nmax_storage_bytes = 1024\n",
            "max_storage_bytes",
        ),
        (
            "[cos.attachments]\nmax_files_per_message = 0\n",
            "max_files_per_message",
        ),
        (
            "[cos.attachments]\norphan_ttl_hours = 0\n",
            "orphan_ttl_hours",
        ),
        (
            "[cos.attachments]\nunreferenced_retention_days = 0\n",
            "unreferenced_retention_days",
        ),
    ] {
        match load(text) {
            Err(ConfigError::Invalid(msg)) => assert!(msg.contains(needle), "{text}: {msg}"),
            other => panic!("{text}: expected Invalid, got {other:?}"),
        }
    }
}

#[test]
fn chat_config_rejects_unknown_and_negative_keys() {
    assert!(matches!(
        load("[cos.attachments]\nbogus = 1\n"),
        Err(ConfigError::Parse(_))
    ));
    assert!(matches!(
        load("[cos.attachments]\nmax_file_bytes = -1\n"),
        Err(ConfigError::Parse(_))
    ));
    assert!(matches!(
        load("[cos]\nstream_retention_days = \"30\"\n"),
        Err(ConfigError::Parse(_))
    ));
}

#[test]
fn chat_config_attachment_data_dir_is_db_dir() {
    assert_eq!(
        CosConfig::attachment_data_dir(Path::new("/var/lib/celeris/celeris.db")),
        PathBuf::from("/var/lib/celeris")
    );
    assert_eq!(
        CosConfig::attachment_data_dir(Path::new("celeris.db")),
        PathBuf::from(".")
    );
}

#[test]
fn chat_config_example_toml_carries_the_defaults() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/celeris.example.toml"
    ));
    let text = std::fs::read_to_string(path).expect("example");
    assert!(text.contains("[cos.attachments]"));
    let cfg = Config::load(path).expect("example loads");
    let example = cfg.chat_attachment_limits();
    let defaults = CosAttachmentsConfig::default().limits();
    assert_eq!(example.max_file_bytes, defaults.max_file_bytes);
    assert_eq!(example.max_message_bytes, defaults.max_message_bytes);
    assert_eq!(
        example.max_files_per_message,
        defaults.max_files_per_message
    );
    assert_eq!(example.max_storage_bytes, defaults.max_storage_bytes);
    assert_eq!(example.orphan_ttl_hours, defaults.orphan_ttl_hours);
    assert_eq!(
        example.unreferenced_retention_days,
        defaults.unreferenced_retention_days
    );
    assert_eq!(cfg.cos.stream_retention_days, 30);
}

#[test]
fn cos_chat_config_defaults_to_fixed_harness_and_route_candidates() {
    let cfg = load("").unwrap();
    assert!(cfg.cos.enabled);
    assert_eq!(cfg.cos.harness, CosHarness::ClaudeCode);
    assert!(cfg.cos.route_candidates.is_empty());
    assert_eq!(cfg.cos.max_turns, 70);
    assert_eq!(cfg.cos.max_wall_secs, 900);
    assert_eq!(cfg.cos.triage.policy_skill, "cos-inbox-triage");
}

/// ADR 2026-10-28-cos-routine-delegated-answers D3: the escalation vocabulary and policy version 5.
#[test]
fn cos_triage_human_required_uses_the_routine_answer_vocabulary() {
    let cfg = load("").unwrap();
    assert_eq!(cfg.cos.triage.policy_version, "15");
    assert_eq!(
        cfg.cos.triage.human_required,
        [
            "objective_change",
            "beyond_frame",
            "external_publish",
            "destructive",
            "secret_or_security",
            "standing_permission",
            "explicit_human",
        ]
    );
    for old in [
        "fundamental_change",
        "resource_overrun",
        "security",
        "unknown",
    ] {
        let text = format!("[cos.triage]\nhuman_required = [\"{old}\"]\n");
        let err = load(&text).expect_err(old).to_string();
        assert!(err.contains("unknown reason"), "{old}: {err}");
    }
    assert!(load("[cos.triage]\nhuman_required = [\"beyond_frame\"]\n").is_ok());
}

#[test]
fn cos_chat_config_rejects_legacy_route_fields() {
    for text in [
        "[cos]\nprovider = \"missing\"\n",
        "[cos]\ntier = \"frontier\"\n",
        "[cos]\nmodel = \"old-model\"\n",
        "[cos]\nllm_source = \"claude_oauth\"\n",
        "[[cos.fallbacks]]\nharness = \"codex\"\n",
    ] {
        assert!(matches!(load(text), Err(ConfigError::Parse(_))), "{text}");
    }
    assert!(load("[cos]\nmax_turns = 0\n").is_err());
}

/// ADR 2026-11-11-cos-fallback-timing D1/D5: the safety net of every kind defaults to
/// `max_wall_secs + 300`, follows `max_wall_secs`, an explicit value wins and must be longer than
/// `max_wall_secs`; the removed fields counted from arrival are load errors.
#[test]
fn cos_triage_fallback_safety_net_default_override_and_removed_fields() {
    let cfg = load("").expect("empty config loads");
    assert_eq!(cfg.cos.triage.fallback_after_secs, None);
    assert_eq!(cfg.cos.fallback_after_secs(), 1200);
    let cfg = load("[cos]\nmax_wall_secs = 1800\n").expect("loads");
    assert_eq!(cfg.cos.fallback_after_secs(), 2100);
    let cfg = load("[cos.triage]\nfallback_after_secs = 3600\n").expect("loads");
    assert_eq!(cfg.cos.fallback_after_secs(), 3600);
    let err = load("[cos.triage]\nfallback_after_secs = 120\n")
        .expect_err("not longer than max_wall_secs");
    assert!(
        err.to_string()
            .contains("fallback_after_secs must be greater than [cos] max_wall_secs"),
        "{err}"
    );
    for removed in [
        "[cos.triage]\nunavailable_after_secs = 120\n",
        "[cos.triage]\nauthorization_unavailable_after_secs = 1200\n",
    ] {
        let err = load(removed).expect_err("removed field");
        assert!(
            err.to_string().contains("unknown field"),
            "{removed}: {err}"
        );
    }
    let example = Config::load(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/celeris.example.toml"
    )))
    .expect("example loads");
    assert_eq!(example.cos.fallback_after_secs(), 1200);
}

/// ADR 2026-11-11-cos-skill-sync D4: the repo's CoS skills pass the claim gate under the config
/// default of `[cos.triage]`, so raising `policy_version` without the skill's `metadata.version`
/// (or the reverse) fails here before a release. The gate's own tests (task-ops) use fixtures and
/// cannot see this crate's default.
#[test]
fn repo_cos_skills_pass_the_gate_under_the_default_triage_config() {
    let skills = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/skills");
    let triage = CosTriageConfig::default();
    assert_eq!(
        task_ops::cos_skill_gate::check(&skills, &triage.policy_skill, &triage.policy_version),
        Ok(())
    );
}

/// ADR 2026-12-16-objective-decision-loop D6 (unit skills-v15): the CoS skills carry the objective
/// decision rules at the version after C (triage 15, operator 14), the config default and the example
/// follow, C's §3 text stays, and the skills no longer tell CoS to file an operator task or to ask the
/// person whether to file a proposal. The gate test above only compares the version strings and
/// cannot see the text; `cos_operator_skill_table_matches_allowed` (task-api) only sees the table.
#[test]
fn decision_loop_question_skills_v15_carry_the_objective_rules() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |rel: &str| std::fs::read_to_string(repo.join(rel)).expect(rel);
    let version = |text: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix("  version: \""))
            .and_then(|rest| rest.strip_suffix('"'))
            .map(str::to_owned)
            .expect("metadata.version")
    };

    let triage = read("config/skills/cos-inbox-triage/SKILL.md");
    assert_eq!(version(&triage), "15");
    assert_eq!(CosTriageConfig::default().policy_version, "15");
    let example = read("config/celeris.example.toml");
    assert!(example.contains("policy_version = \"15\""), "example toml");
    let operator = read("config/skills/cos-operator/SKILL.md");
    assert_eq!(version(&operator), "14");

    // C (01M9XHZM6FSF, policy 14) の §3 の文は残る。
    assert!(
        triage.contains("reviewer が判定できなかった failed の件（v14"),
        "C's text"
    );
    // v15 の規則: 提案ゼロが正常、5 種の判断と再評価条件、範囲内の起票は CoS が判断、人限定の列挙、
    // 質問の必須欄・日次の集約・即時、二重転送の防止、推奨クリックを委任と推定しない。
    for needle in [
        "提案ゼロ",
        "objective.decide",
        "`integrate`",
        "`adopt`",
        "`hold`",
        "`reject`",
        "`close`",
        "reevaluate_when",
        "root_launch_needs_adopt",
        "self_improvement_budget_exceeded",
        "objective_decided",
        "objective_reevaluate",
        "decide_now_reason",
        "on_no_answer",
        "deadline_at",
        "digest_schedule",
        "cos_escalation_urgency_required",
        "route = operator",
        "委任と推定しない",
    ] {
        assert!(triage.contains(needle), "triage skill lacks {needle}");
    }
    // 人限定の操作の列挙（§0）は残る。
    for needle in [
        "credential の入力",
        "本番 config の変更",
        "有料の追加試行",
        "研究上の判断",
    ] {
        assert!(triage.contains(needle), "triage skill lacks {needle}");
    }
    let objectives = read("config/skills/cos-operator/objectives.md");
    for needle in [
        "提案ゼロ",
        "objective.decide",
        "`basis`",
        "root_launch_needs_adopt",
    ] {
        assert!(
            objectives.contains(needle),
            "cos-operator objectives.md lacks {needle}"
        );
    }
    assert!(
        operator.contains("objectives.md"),
        "SKILL.md の表から objectives.md を引く"
    );
    // 「運用者向け task を起票」「起票するか」を人に問う扱いは消えている。
    for rel in [
        "config/skills/cos-inbox-triage/SKILL.md",
        "config/skills/cos-operator/SKILL.md",
        "config/skills/cos-operator/explaining.md",
        "config/skills/cos-operator/production.md",
        "config/skills/cos-operator/objectives.md",
        "config/skills/cos-operator/consult.md",
    ] {
        let text = read(rel);
        for gone in [
            "運用者向け task を起票",
            "運用者向けの task を起票",
            "起票するかを人に",
            "起票するか人に",
        ] {
            assert!(!text.contains(gone), "{rel} still says {gone}");
        }
    }
}
