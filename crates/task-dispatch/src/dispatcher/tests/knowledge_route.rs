//! ADR 2026-12-10-knowledge-extraction-source-routing D1・D2・D4: harness `langmem` の source・model は
//! `[route_defaults.langmem]` の宣言順で選ぶ。先頭の source（Qwen）が cooldown（接続不能の失敗が記録する）なら
//! 次の宣言の候補へ進み、枠（quota・同時実行）の無い候補には進まず、全部が使えなければ起動しない（fail closed）。
//!
//! 守る不変条件と、既存の試験で検出できなかった理由: 既存の route の試験は claude_code と opencode の候補だけで、
//! langmem の候補列（Qwen → Claude → Codex）と「有料の枠は quota で守られる」ことを確かめていなかった。純関数
//! `route_select` と注入した `RouteState` だけを使い、sleep・ネットワークは無い。

use crate::dispatcher::route_select::{RouteFailure, RouteInput, route_select};
use crate::routing_runtime::route_state::RouteState;
use std::collections::BTreeMap;
use task_core::llm_route::{
    AccountId, CandidateKey, ExclusionReason, HarnessRule, HarnessSpec, LlmRoute, Registry,
    SourceId, SourceSpec,
};

fn source(kind: &str, account: &str, model: &str) -> SourceSpec {
    SourceSpec {
        kind: kind.into(),
        api_format: "openai_compatible".into(),
        accounts: vec![account.into()],
        models: vec![model.into()],
        max_runs: None,
        account_max_runs: BTreeMap::new(),
        quota: None,
        endpoint: None,
        credential_ref: None,
    }
}

fn key(source: &str, model: &str) -> CandidateKey {
    CandidateKey {
        source: source.into(),
        model: model.into(),
    }
}

/// 本番の宣言の形: langmem は proxy 経由（`via = "llm_proxy"`）で Qwen → Claude → Codex の順。
fn registry() -> Registry {
    let mut r = Registry::default();
    r.sources.insert(
        "qwen".into(),
        source("openai_compatible", "shared", "qwen3.8-27b"),
    );
    r.sources.insert(
        "claude_oauth".into(),
        source("claude_oauth", "ca", "claude-sonnet-5-5"),
    );
    r.sources.insert(
        "codex_oauth".into(),
        source("codex_oauth", "xa", "gpt-6-luna"),
    );
    r.harnesses.insert(
        "langmem".into(),
        HarnessSpec {
            kind: "langmem".into(),
            api_formats: ["openai_compatible".into()].into(),
            source_kinds: [
                "openai_compatible".into(),
                "claude_oauth".into(),
                "codex_oauth".into(),
            ]
            .into(),
            capabilities: Default::default(),
            command: None,
            args: vec![],
        },
    );
    for (s, m) in [
        ("claude_oauth", "claude-sonnet-5-5"),
        ("codex_oauth", "gpt-6-luna"),
    ] {
        r.llm_routes.push(LlmRoute {
            harness: "langmem".into(),
            key: key(s, m),
            via: Some("llm_proxy".into()),
            from_api: Some("proxy".into()),
            to_api: Some("openai_compatible".into()),
        });
    }
    r.route_defaults.insert(
        "langmem".into(),
        vec![
            key("qwen", "qwen3.8-27b"),
            key("claude_oauth", "claude-sonnet-5-5"),
            key("codex_oauth", "gpt-6-luna"),
        ],
    );
    r.harness_selection.rules = vec![HarnessRule {
        harness: "langmem".into(),
        ..Default::default()
    }];
    r
}

fn state(r: &Registry) -> RouteState {
    let mut s = RouteState::default();
    for (id, spec) in &r.sources {
        s.accounts
            .available
            .insert(id.clone(), spec.accounts.clone());
    }
    s
}

fn input() -> RouteInput {
    RouteInput {
        task_id: "knowledge-daily".into(),
        harness: task_core::llm_route::HarnessRequest {
            harness: Some("langmem".into()),
            ..Default::default()
        },
        lane: Some("cheap".into()),
        ..Default::default()
    }
}

fn pair(source: &str, account: &str) -> (SourceId, AccountId) {
    (source.into(), account.into())
}

fn picked(r: &Registry, s: &RouteState) -> CandidateKey {
    route_select(&input(), r, s)
        .0
        .expect("a route")
        .candidate
        .key()
}

#[test]
fn qwen_is_used_while_it_is_available() {
    let r = registry();
    assert_eq!(picked(&r, &state(&r)), key("qwen", "qwen3.8-27b"));
}

#[test]
fn an_unreachable_qwen_moves_extraction_to_the_next_declared_source() {
    let r = registry();
    let mut s = state(&r);
    // 接続不能の失敗（`Exhausted`）が記録する source の cooldown。
    s.quota.cooling_down.insert(pair("qwen", "shared"));
    let (pick, trace) = route_select(&input(), &r, &s);
    assert_eq!(
        pick.unwrap().candidate.key(),
        key("claude_oauth", "claude-sonnet-5-5")
    );
    assert!(
        trace
            .rejections
            .iter()
            .any(|x| x.candidate.source == "qwen".into() && x.reason == ExclusionReason::Cooldown)
    );
    // Claude の枠も無ければ Codex。
    s.quota.cooling_down.insert(pair("claude_oauth", "ca"));
    assert_eq!(picked(&r, &s), key("codex_oauth", "gpt-6-luna"));
}

#[test]
fn a_paid_source_without_quota_or_slot_is_not_used() {
    let r = registry();
    let mut s = state(&r);
    s.quota.cooling_down.insert(pair("qwen", "shared"));
    // Claude は quota 枯渇、Codex は同時実行の枠いっぱい: どちらにも進まず起動しない。
    s.quota
        .account_remaining
        .insert(pair("claude_oauth", "ca"), 0.0);
    s.account_max_runs.insert(pair("codex_oauth", "xa"), 1);
    s.reservations
        .account_in_use
        .insert(pair("codex_oauth", "xa"), 1);
    assert!(matches!(
        route_select(&input(), &r, &s).0,
        Err(RouteFailure::NoEligible(_))
    ));
}

#[test]
fn a_candidate_that_is_not_declared_is_never_added() {
    let mut r = registry();
    r.route_defaults
        .insert("langmem".into(), vec![key("qwen", "qwen3.8-27b")]);
    let mut s = state(&r);
    s.quota.cooling_down.insert(pair("qwen", "shared"));
    assert!(matches!(
        route_select(&input(), &r, &s).0,
        Err(RouteFailure::NoEligible(_))
    ));
}
