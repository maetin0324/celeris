use super::*;

#[test]
fn excerpt_cuts_by_characters_and_flattens_newlines() {
    assert_eq!(excerpt("あいうえお", 3), "あいう…");
    assert_eq!(excerpt("あいう", 3), "あいう");
    assert_eq!(excerpt("a\n b", 10), "a b");
}

#[test]
fn base_url_drops_the_trailing_slash_and_treats_empty_as_absent() {
    let config = NotifyConfig {
        web_base_url: Some("http://h:7720/".into()),
        ..NotifyConfig::default()
    };
    assert_eq!(config.base_url(), Some("http://h:7720"));
    let empty = NotifyConfig {
        web_base_url: Some(String::new()),
        ..NotifyConfig::default()
    };
    assert_eq!(empty.base_url(), None);
    assert_eq!(NotifyConfig::default().base_url(), None);
}

#[test]
fn defaults_match_the_adr() {
    let config = NotifyConfig::default();
    assert_eq!(config.discord_webhook_secret, "discord-webhook");
    assert_eq!(config.interval_secs, 30);
    assert!(config.web_base_url.is_none());
}

#[test]
fn content_is_clamped_to_one_discord_message() {
    let long = "あ".repeat(5_000);
    assert_eq!(clamp_content(&long).chars().count(), CONTENT_MAX_CHARS);
}

#[test]
fn webhook_url_is_none_without_a_secrets_dir_or_file() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e}"));
    assert_eq!(webhook_url(None, "discord-webhook"), None);
    assert_eq!(webhook_url(Some(dir.path()), "discord-webhook"), None);
    std::fs::write(
        dir.path().join("discord-webhook"),
        "https://example.invalid/hook\n",
    )
    .unwrap_or_else(|e| panic!("write: {e}"));
    assert_eq!(
        webhook_url(Some(dir.path()), "discord-webhook").as_deref(),
        Some("https://example.invalid/hook")
    );
    // 空の秘密は「無い」と同じ扱い。
    std::fs::write(dir.path().join("empty"), "\n").unwrap_or_else(|e| panic!("write: {e}"));
    assert_eq!(webhook_url(Some(dir.path()), "empty"), None);
}

#[test]
fn notify_rejects_retired_link_config() {
    let error = toml::from_str::<NotifyConfig>("gui_base_url = 'http://localhost:7700'")
        .expect_err("retired setting must not be silently ignored");
    assert!(error.to_string().contains("unknown field `gui_base_url`"));
    assert!(error.to_string().contains("web_base_url"));
}

fn row(kind: NotificationKind, body: &str, created_at: OffsetDateTime) -> Notification {
    Notification {
        id: NotificationId::new(),
        kind,
        key: "k".into(),
        body: body.into(),
        created_at,
        sent_at: None,
        attempts: 0,
        ok: None,
        error: None,
        project_id: None,
    }
}

/// 守る不変条件（A12-5）: 選ぶのは webhook に届いてよい 3 つの kind の行だけ。即時の行があれば最も古い 1 件、無ければ
/// 集約の時刻を過ぎた日次の行の全部。旧い kind の行は集約の時刻の後も選ばない。
#[test]
fn decision_loop_question_select_send_by_kind_and_time() {
    let created = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(); // 2027-01-15 08:00 UTC
    let fire = OffsetDateTime::from_unix_timestamp(1_800_057_600).unwrap(); // 2027-01-16 00:00 UTC
    let schedule = NotifyConfig::default().digest_cron().unwrap();
    let all: Vec<_> = NotificationKind::ALL
        .into_iter()
        .map(|kind| row(kind, r#"{"urgency":"daily"}"#, created))
        .collect();
    let before = fire - time::Duration::seconds(1);
    assert_eq!(select_send(before, &schedule, &all).unwrap(), None);
    let Some(Selection::Digest(rows)) = select_send(fire, &schedule, &all).unwrap() else {
        panic!("no digest");
    };
    let kinds: Vec<_> = rows.iter().map(|n| n.kind.as_str()).collect();
    assert_eq!(kinds.len(), 3, "{kinds:?}");
    for kind in ["cos_escalation", "cos_fallback", "root_done_summary"] {
        assert!(kinds.contains(&kind), "{kinds:?}");
    }

    let immediate = r#"{"urgency":"immediate"}"#;
    let mut rows = all;
    rows.push(row(NotificationKind::BadNews, immediate, created));
    rows.push(row(NotificationKind::CosFallback, immediate, created));
    rows.push(row(NotificationKind::CosEscalation, immediate, created));
    for now in [before, fire] {
        assert_eq!(
            select_send(now, &schedule, &rows).unwrap(),
            Some(Selection::Immediate(&rows[rows.len() - 2])),
            "the oldest immediate row first"
        );
    }
    assert_eq!(select_send(fire, &schedule, &[]).unwrap(), None);
}
