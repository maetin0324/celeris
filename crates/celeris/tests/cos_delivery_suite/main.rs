#[path = "../../../../tests/support/http_async.rs"]
mod fake_http;
#[path = "../support/git.rs"]
mod git_support;
#[path = "../support/notifier.rs"]
mod notifier;
#[path = "../support/webhook.rs"]
mod webhook;

use celeris::notify;

mod cos_chat_stagnation_notify;
mod cos_chat_triage_notify;
mod cos_chat_triage_scenarios;
mod decision_loop_question_digest;
mod decision_loop_question_inbox_route;
mod deployment_audit;
mod deployment_backup;
mod releases_api;
mod stranded_default_branch;
mod stranded_integration;
