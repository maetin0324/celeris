//! ADR 2026-12-16-trusted-login-navigation-reply-wait: while a trusted login waits for its
//! document, a controller reply may take until the login navigation's deadline (ADR-0109, 15 s),
//! not the 5 s CDP reply bound. Real Chromium and the HTTPS fixture of `sso_tests` (no userns).
//!
//! Invariant: a login page whose first response comes after 5 s but inside the login deadline is
//! injected once and submitted, on the daemon path (`complete_trusted_login`) and the launcher path
//! (`run_login`); past the deadline the login fails before any injection. The existing fixture
//! tests could not see this: `ChromeFixture` raises the reply bound to 30 s for slow hosts, and its
//! pages answer at once. These tests put the production 5 s bound back and delay the page.
use super::sso_tests::{ChromeFixture, Fixture, SECRET, TestBroker};
use crate::browser_cdp_sink::{CdpController, LOGIN_NAVIGATION_TIMEOUT, TIMEOUT};
use crate::browser_launcher::backend::{begin_login, run_login};
use crate::browser_launcher::protocol::{AuthenticateArgs, ErrorCode, LoginResult};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Longer than the 5 s CDP reply bound, well inside the 15 s login deadline.
const SLOW: Duration = Duration::from_secs(6);

/// The fixture's login page (a password form on the IdP origin) answered after `delay`.
fn slow_page(delay: Duration) -> String {
    format!("/slow?s={}", delay.as_secs())
}

/// The reply bound of a production controller (the fixtures raise it for slow hosts).
fn production_reply_bound(controller: &Mutex<CdpController>) {
    controller
        .lock()
        .expect("controller")
        .response_timeout_for_test(TIMEOUT);
}

/// The fixture's SP received exactly the injected password (the submit went through).
fn await_received(directory: &Path) {
    let received = directory.join("received");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !received.exists() {
        assert!(
            Instant::now() < deadline,
            "the SP did not receive the login"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(std::fs::read_to_string(received).expect("received"), SECRET);
}

fn launcher_args(origin: &str, path: &str) -> AuthenticateArgs {
    AuthenticateArgs {
        session_id: "launcher-session".into(),
        lease_id: "lease".into(),
        auth_section_id: "auth-slow".into(),
        credential_lease_id: "credlease".into(),
        origin: origin.into(),
        login_url: format!("{origin}{path}"),
        password_selector: "input[name=j_password]".into(),
        submit_selector: Some("button[name=_eventId_proceed]".into()),
        username_selector: None,
        post_login: None,
        report_held_reason: false,
        consent: None,
        report_consent_controls: false,
    }
}

/// Daemon path: a login page answering after 6 s is injected once (before the fix:
/// `navigation_failed` at 5 s, which retired the registered credential).
#[tokio::test]
async fn daemon_login_waits_for_a_slow_login_page_until_the_login_deadline() {
    let fixture = Fixture::new();
    production_reply_bound(&fixture.controller);
    let mut broker = TestBroker::default();
    let start = Instant::now();
    assert_eq!(
        fixture
            .login(&slow_page(SLOW), LOGIN_NAVIGATION_TIMEOUT, &mut broker)
            .await,
        Ok(())
    );
    assert!(start.elapsed() >= SLOW, "the login page was not late");
    assert_eq!(broker.requests.len(), 1, "injected exactly once");
    await_received(fixture.directory.path());
}

/// Daemon path: a login page later than the login deadline fails at the deadline with
/// `navigation_failed` (without waiting for the page) and nothing is injected.
#[tokio::test]
async fn daemon_login_past_the_login_deadline_fails_before_any_injection() {
    let fixture = Fixture::new();
    production_reply_bound(&fixture.controller);
    let mut broker = TestBroker::default();
    let deadline = Duration::from_secs(2);
    let late = Duration::from_secs(30);
    let start = Instant::now();
    assert_eq!(
        fixture.login(&slow_page(late), deadline, &mut broker).await,
        Err("navigation_failed")
    );
    let took = start.elapsed();
    assert!(took >= deadline && took < late, "{took:?}");
    assert!(broker.requests.is_empty(), "no injection request");
    assert!(!fixture.directory.path().join("received").exists());
}

/// Launcher path (`authenticate` → `run_login`, the same controller): a login page answering after
/// 6 s is injected once (before the fix: `LaunchFailed` at 5 s).
#[test]
fn launcher_login_waits_for_a_slow_login_page_until_the_login_deadline() {
    let chrome = ChromeFixture::start();
    production_reply_bound(&chrome.controller);
    let mut section = begin_login(&chrome.controller, "auth-slow").expect("begin");
    let mut broker = TestBroker::default();
    let start = Instant::now();
    assert_eq!(
        run_login(
            &chrome.controller,
            &mut section,
            &launcher_args(&chrome.origin, &slow_page(SLOW)),
            &mut broker,
        ),
        Ok(LoginResult::HELD)
    );
    assert!(start.elapsed() >= SLOW, "the login page was not late");
    assert_eq!(broker.requests.len(), 1, "injected exactly once");
    await_received(chrome.directory.path());
}

/// Launcher path: a login page later than the login deadline (15 s) fails at the deadline with
/// `LaunchFailed` (the worker's summary `launcher_authenticate_failed`) and nothing is injected.
#[test]
fn launcher_login_past_the_login_deadline_fails_before_any_injection() {
    let chrome = ChromeFixture::start();
    production_reply_bound(&chrome.controller);
    let mut section = begin_login(&chrome.controller, "auth-slow").expect("begin");
    let mut broker = TestBroker::default();
    let late = LOGIN_NAVIGATION_TIMEOUT + Duration::from_secs(15);
    let start = Instant::now();
    assert_eq!(
        run_login(
            &chrome.controller,
            &mut section,
            &launcher_args(&chrome.origin, &slow_page(late)),
            &mut broker,
        ),
        Err(ErrorCode::LaunchFailed)
    );
    let took = start.elapsed();
    assert!(took >= LOGIN_NAVIGATION_TIMEOUT && took < late, "{took:?}");
    assert!(broker.requests.is_empty(), "no injection request");
    assert!(!chrome.directory.path().join("received").exists());
}
