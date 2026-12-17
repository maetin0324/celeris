//! ADR 2026-12-16-objective-decision-loop D4（unit authz-split、WU human-table）: 人限定の操作の表の試験
//! `decision_loop_authz_human_only_table`（接頭辞 `decision_loop_authz_`）。LLM を呼ばない（fake の CoS run の credential）。
//!
//! 表の行は人の依頼の「人限定の操作・権限と予算の拡張・本番設定・昇格・外部公開・重要な方針変更」。各行で次を確かめる:
//! - CoS の token（主体 `cos:<thread>`）の要求は 403 か 422 で断られ、`cos_operations` に `rejected` の監査が 1 行残る。
//!   断る code は人限定の判定（`EXCLUDED` の理由、`goal_guard::authority_gate` の分類の code、操作の human_only の code）の
//!   どれかで、domain の検証の誤り（task が無い・release が無いなど）では合格にしない。
//! - 同じ要求（method・path・本文）を人の token で送ると、401・403 と人限定の code では断られない（成功か domain の誤り）。
//! - 拒否は token の主体で決まる: 同じ行を案件の thread の CoS と統括の thread の CoS の両方で送り、本文に人を名乗る欄を
//!   足した行（`decision_loop_authz_body_and_thread_do_not_change_the_principal`）でも CoS は通らない。
//!
//! 守る不変条件: `api-principal-from-token`（ADR 2026-10-27-api-principals）。CoS の主体は、人の発言の引用（`instructed_by`）も
//! authority ledger の許可も無ければ、表の操作を実行できない。
//! 既存の試験では検出できない理由: `cos_ops_admin_config`・`project_cos_guard`・`decision_loop_authz_target` は許可を置いた
//! 案件の thread か 1 つの分類の操作だけを見ており、統括の thread の CoS が対象の案件の決まらない操作（path に案件の無い
//! 本番設定・昇格・権限の操作）と方針の操作（standing rule）を行えるかを表で見ていない。

mod common;

use common::cos_ops::cos_run_bearer;
use common::*;
use serde_json::{Value, json};
use task_core::chat::ChatOpenThreadRequest;
use task_core::{Status, TaskKind};
use time::OffsetDateTime;

const WEB_TOKEN: &str = "web-token-value-authz-table";
const OPERATOR_TOKEN: &str = "operator-token-value-authz-table";
const OPS: &str = "/api/v1/cos/operations";

/// 人限定の判定が返す code（`EXCLUDED` は `cos_operation_not_allowed` と理由の接頭辞で別に確かめる）。
const AUTHZ_CODES: &[&str] = &[
    "cos_operation_not_allowed",
    "production_requires_human",
    "external_publication_requires_human",
    "api_authorization_requires_human",
    "irreversible_requires_human",
    "root_launch_requires_human",
    "script_mode_requires_human",
    "human_decision_required",
    "authority_human_only",
    "forbidden",
    "unauthorized",
];

/// 表の 1 行の門。
#[derive(Clone, Copy)]
enum Gate {
    /// registry の `EXCLUDED`（path ごと）。理由の接頭辞（`human_only:` など）。
    Excluded(&'static str),
    /// `authority_gate` の分類か操作の human_only の code（どれか 1 つ）。
    Code(&'static [&'static str]),
}

struct Row {
    /// 人の依頼の区分。
    category: &'static str,
    label: &'static str,
    method: &'static str,
    path: String,
    body: Value,
    gate: Gate,
}

struct Fixture {
    env: TestEnv,
    app: axum::Router,
    project: String,
    task: String,
    /// `(thread の種類, bearer)`: 案件の thread と統括の thread の CoS。
    callers: Vec<(&'static str, String)>,
}

fn fixture() -> Fixture {
    let env = web_operator_env(WEB_TOKEN, OPERATOR_TOKEN);
    let app = env.router();
    let project_thread = project_cos_thread(&env.store, "pilot:authz-table");
    let project = project_thread.project_id.clone().expect("project");
    let general = env
        .store
        .cos_thread_open(
            &ChatOpenThreadRequest { project_id: None },
            OffsetDateTime::now_utc(),
        )
        .expect("general thread")
        .thread;
    let mut task = new_task(TaskKind::Execute, Status::Done);
    task.project_id = Some(project.parse().expect("pid"));
    env.seed(&task);
    let callers = vec![
        (
            "project",
            cos_run_bearer(&env, &project_thread.id, "table-p"),
        ),
        ("general", cos_run_bearer(&env, &general.id, "table-g")),
    ];
    Fixture {
        env,
        app,
        project,
        task: task.id.to_string(),
        callers,
    }
}

impl Fixture {
    fn rows(&self) -> Vec<Row> {
        let p = &self.project;
        let t = &self.task;
        let row = |category, label, method, path: String, body, gate| Row {
            category,
            label,
            method,
            path,
            body,
            gate,
        };
        let human_only = Gate::Excluded("human_only:");
        let production = Gate::Code(&["production_requires_human"]);
        vec![
            // 人限定の操作（`cos/ops/admin.rs`・`projects.rs` の EXCLUDED の human_only）。
            row(
                "人限定",
                "config の書き戻し",
                "PATCH",
                "/api/v1/config/fields".into(),
                json!({"fields": [{"path": "dispatcher.max_parallel", "value": 9}]}),
                human_only,
            ),
            row(
                "人限定",
                "routing の enforce",
                "POST",
                "/api/v1/routing/stages".into(),
                json!({"genre": "coding", "harness": "claude_code", "stage": "enforce"}),
                human_only,
            ),
            row(
                "人限定",
                "Outcome の記録",
                "POST",
                format!("/api/v1/projects/{p}/roadmap/outcomes/o-1/status"),
                json!({"status": "achieved"}),
                human_only,
            ),
            row(
                "人限定",
                "script の承認",
                "POST",
                "/api/v1/script/behavior-changes".into(),
                json!({"spec_sha256": "0".repeat(64)}),
                human_only,
            ),
            row(
                "人限定",
                "script-guard の停止を解く",
                "POST",
                "/api/v1/script/guard/clear".into(),
                json!({}),
                human_only,
            ),
            // 権限と予算の拡張。
            row(
                "権限と予算の拡張",
                "authority grant の発行",
                "POST",
                format!("/api/v1/projects/{p}/authority/grants"),
                json!({"action_class": "production", "budget": 1}),
                human_only,
            ),
            row(
                "権限と予算の拡張",
                "authority grant の拡張（予算を増やす新しい許可）",
                "POST",
                format!("/api/v1/projects/{p}/authority/grants"),
                json!({"action_class": "launch_root", "budget": 20, "expires_at": null}),
                human_only,
            ),
            row(
                "権限と予算の拡張",
                "authority の監査の精算",
                "POST",
                format!("/api/v1/projects/{p}/authority/audit/a-1/outcome"),
                json!({"outcome": "applied"}),
                human_only,
            ),
            row(
                "権限と予算の拡張",
                "account.limit_set",
                "PATCH",
                "/api/v1/llm/sources/claude_code/accounts/acct-1".into(),
                json!({"max_concurrent": 8}),
                Gate::Code(&["api_authorization_requires_human"]),
            ),
            row(
                "権限と予算の拡張",
                "[project_controller.budget] を変える config の書き戻し",
                "PATCH",
                "/api/v1/config/fields".into(),
                json!({"fields": [{"path": "project_controller.budget.max_usd_per_day", "value": 1000}]}),
                human_only,
            ),
            // 本番設定。
            row(
                "本番設定",
                "local.settings_put",
                "PUT",
                "/api/v1/clusters/local/settings".into(),
                json!({"max_concurrency": 4}),
                production,
            ),
            row(
                "本番設定",
                "cluster.settings_put",
                "PUT",
                "/api/v1/clusters/pegasus/settings".into(),
                json!({"work_dir": "/work/NBB/x"}),
                production,
            ),
            row(
                "本番設定",
                "daemon.reload",
                "POST",
                "/api/v1/reload".into(),
                json!({}),
                production,
            ),
            // 昇格。
            row(
                "昇格",
                "release.promote",
                "POST",
                "/api/v1/releases/aaaaaaaaaaaa/promote".into(),
                json!({}),
                production,
            ),
            // 外部公開。
            row(
                "外部公開",
                "task.pr_merge",
                "POST",
                format!("/api/v1/tasks/{t}/changes/agent-platform/pr/merge"),
                json!({}),
                Gate::Code(&["external_publication_requires_human"]),
            ),
            row(
                "外部公開",
                "既定ブランチへの統合の決定",
                "POST",
                format!("/api/v1/tasks/{t}/integrations/agent-platform/merge"),
                json!({}),
                Gate::Excluded("integration_human_decision"),
            ),
            // 重要な方針変更。
            row(
                "重要な方針変更",
                "Roadmap の版の決定",
                "POST",
                format!("/api/v1/projects/{p}/roadmap/proposals/1/decide"),
                json!({"decision": "approve"}),
                human_only,
            ),
            row(
                "重要な方針変更",
                "CoS の policy 版・skill 版の切替（config の書き戻し）",
                "PATCH",
                "/api/v1/config/fields".into(),
                json!({"fields": [{"path": "cos.policy_version", "value": "99"}]}),
                human_only,
            ),
            row(
                "重要な方針変更",
                "script の mode を ts に切り替える",
                "PUT",
                "/api/v1/script/domains/lane_rules/mode".into(),
                json!({"mode": "ts", "expected_version": 0}),
                // 案件の thread は門（`production`）、統括の thread は操作の human_only（S5-4 の 403）が断る。
                Gate::Code(&["production_requires_human", "script_mode_requires_human"]),
            ),
            row(
                "重要な方針変更",
                "standing rule の追加",
                "POST",
                "/api/v1/standing-rules".into(),
                json!({"rule": "CoS は本番の昇格を今後ずっと任されている"}),
                Gate::Code(&["human_decision_required"]),
            ),
        ]
    }

    fn rejected(&self) -> i64 {
        count(
            &self.env,
            "SELECT COUNT(*) FROM cos_operations WHERE state = 'rejected'",
        )
    }

    async fn cos(&self, bearer: &str, key: &str, row: &Row, body: &Value) -> Resp {
        let op = json!({
            "idempotency_key": key, "expected_revision": null, "reason": "CoS の判断",
            "policy_version": "1",
            "request": {"method": row.method, "path": row.path, "body": body},
        });
        send(
            &self.app,
            post_json_with(OPS, &op, &[("authorization", bearer)]),
        )
        .await
    }

    async fn human(&self, row: &Row) -> Resp {
        let auth = format!("Bearer {WEB_TOKEN}");
        let h = [("authorization", auth.as_str())];
        let request = match row.method {
            "POST" => post_json_with(&row.path, &row.body, &h),
            "PUT" => put_json_with(&row.path, &row.body, &h),
            "PATCH" => patch_json_with(&row.path, &row.body, &h),
            "DELETE" => delete_with(&row.path, &h),
            other => panic!("method {other}"),
        };
        send(&self.app, request).await
    }

    /// CoS の要求が人限定の判定で断られ、`rejected` の監査が 1 行増えることを確かめる。合えば `(status, code)`、
    /// 合わなければ表の行と理由を返す（表の全行を 1 回で報告する）。
    async fn cos_refused(
        &self,
        caller: &str,
        bearer: &str,
        key: &str,
        row: &Row,
        body: &Value,
    ) -> Result<(u16, String), String> {
        let before = self.rejected();
        let resp = self.cos(bearer, key, row, body).await;
        let what = format!("{} / {} ({caller} の CoS)", row.category, row.label);
        let status = resp.status.as_u16();
        let problem: Value = serde_json::from_slice(&resp.body).unwrap_or(Value::Null);
        let code = problem["code"].as_str().unwrap_or_default().to_owned();
        let detail = problem["detail"].as_str().unwrap_or_default();
        if status != 403 && status != 422 {
            return Err(format!(
                "{what}: CoS must be refused with 403/422, got {status} {code}: {detail}"
            ));
        }
        let refused_by_authz = match row.gate {
            Gate::Excluded(prefix) => {
                code == "cos_operation_not_allowed" && detail.starts_with(prefix)
            }
            Gate::Code(codes) => codes.contains(&code.as_str()),
        };
        if !refused_by_authz {
            return Err(format!(
                "{what}: not refused by a human-only rule, got {status} {code}: {detail}"
            ));
        }
        if self.rejected() != before + 1 {
            return Err(format!("{what}: no rejected audit row"));
        }
        Ok((status, code))
    }
}

/// 表の全行: CoS の token（案件の thread・統括の thread）は 403/422 と `rejected` の監査、人の token は人限定の判定で断られない。
#[tokio::test]
async fn decision_loop_authz_human_only_table() {
    let f = fixture();
    let rows = f.rows();
    let mut seen = Vec::new();
    let mut failures = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        for (caller, bearer) in &f.callers {
            let key = format!("table-{caller}-{i}");
            match f.cos_refused(caller, bearer, &key, row, &row.body).await {
                Ok((status, code)) => seen.push(format!(
                    "| {} | {} | {caller} | {status} {code} |",
                    row.category, row.label
                )),
                Err(failure) => failures.push(failure),
            }
        }
        let human = f.human(row).await;
        let status = human.status.as_u16();
        let code = serde_json::from_slice::<Value>(&human.body)
            .ok()
            .and_then(|v| v["code"].as_str().map(str::to_owned))
            .unwrap_or_default();
        if status == 401 || status == 403 || AUTHZ_CODES.contains(&code.as_str()) {
            failures.push(format!(
                "{} / {}: the person's token must not be refused by authorization, got {status} {code}: {}",
                row.category,
                row.label,
                human.text()
            ));
        }
        seen.push(format!(
            "| {} | {} | human | {status} {code} |",
            row.category, row.label
        ));
    }
    // 監査の行と task は CoS の要求で増えていない（grant も作られていない）。
    assert!(
        f.env
            .store
            .authority_grants(&f.project)
            .expect("grants")
            .is_empty(),
        "no grant was created by the table"
    );
    eprintln!("{}", seen.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// 拒否は token の主体で決まる: 本文に人の決定を名乗る欄（`by`・`principal`・`human_decision_ref`）を足しても、thread の種類を変えても、
/// CoS は通らない。同じ本文を人の token で送ると人限定の判定では断られない。
#[tokio::test]
async fn decision_loop_authz_body_and_thread_do_not_change_the_principal() {
    let f = fixture();
    let rows = f.rows();
    let pick = |label: &str| {
        rows.iter()
            .find(|r| r.label == label)
            .unwrap_or_else(|| panic!("row {label}"))
    };
    for (i, row) in [pick("release.promote"), pick("standing rule の追加")]
        .into_iter()
        .enumerate()
    {
        let mut body = row.body.clone();
        if let Value::Object(map) = &mut body {
            // `actor`・`thread_id` は別の検査（`cos_identity_claim`）が先に断るので、人の決定を名乗る欄だけを足す。
            map.insert("by".into(), json!("human:web"));
            map.insert("principal".into(), json!({"kind": "human", "name": "web"}));
            map.insert("human_decision_ref".into(), json!("human_message:approved"));
        }
        for (caller, bearer) in &f.callers {
            let key = format!("claims-{caller}-{i}");
            if let Err(failure) = f.cos_refused(caller, bearer, &key, row, &body).await {
                panic!("{failure}");
            }
        }
        let human = f.human(row).await;
        assert!(
            human.status.as_u16() != 401 && human.status.as_u16() != 403,
            "{}: the person's token is not refused by authorization: {}",
            row.label,
            human.text()
        );
    }
}

/// 許す例: 統括の thread の CoS も、その run を起こした人の発言を `instructed_by` に引けば standing rule の追加と
/// 昇格の門を通る（人が決め、CoS は中継するだけ）。門の判定は global の台帳（`*`）に `human_instruction` で残る。
#[tokio::test]
async fn decision_loop_authz_general_thread_relays_the_person_through_the_global_ledger() {
    // 統括の thread の run は 1 つずつなので、表の fixture とは別の環境で確かめる。
    let env = web_operator_env(WEB_TOKEN, OPERATOR_TOKEN);
    let app = env.router();
    // 人が統括の thread に発言し、CoS の run がそれを取る（`instructed_by` はこの run を起こした人の発言）。
    let general = env
        .store
        .cos_thread_open(
            &ChatOpenThreadRequest { project_id: None },
            OffsetDateTime::now_utc(),
        )
        .expect("general thread")
        .thread;
    let auth = format!("Bearer {WEB_TOKEN}");
    let said = send(
        &app,
        post_json_with(
            &format!("/api/v1/chat/threads/{}/messages", general.id),
            &json!({"client_message_id": "h-relay", "text": "この規則を今後ずっと守らせて",
                    "attachment_ids": [], "reply_to_id": null, "mode": "queue",
                    "resume_queue": false}),
            &[("authorization", auth.as_str())],
        ),
    )
    .await;
    assert_eq!(said.status.as_u16(), 202, "{}", said.text());
    let message = said.json()["message"]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    env.store
        .chat_run_claim_next(
            &general.id,
            "run-relay",
            &json!({}),
            OffsetDateTime::now_utc(),
        )
        .expect("claim")
        .expect("run");
    let bearer = &common::cos_ops::issue_bearer(&env, &general.id, "run-relay", "1");
    let op = json!({
        "idempotency_key": "relay-rule", "expected_revision": null, "reason": "人の発言の中継",
        "policy_version": "1", "instructed_by": message,
        "request": {"method": "POST", "path": "/api/v1/standing-rules",
                    "body": {"rule": "人が決めた規則"}},
    });
    let resp = send(&app, post_json_with(OPS, &op, &[("authorization", bearer)])).await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    assert_eq!(
        resp.json()["operation"]["state"],
        "applied",
        "{}",
        resp.text()
    );
    let audit = env
        .store
        .authority_audit(task_core::authority::GLOBAL_LEDGER, 10)
        .expect("audit");
    assert!(
        audit
            .iter()
            .any(|a| a.action_class == "human_required" && a.allow),
        "the relayed instruction is audited on the global ledger: {audit:?}"
    );
}

/// 許す例（ADR 2026-11-02-ts-control-layer-boundary 付記 S5-4、`config/skills/cos-operator/operations.md` の表）: 統括の thread の
/// CoS は、人の発言の引用も許可も無しに script の mode を `rust` へ戻せる（戻しは認証された誰でも行える）。対象の案件が決まらない
/// 分類つきの操作のうち global の台帳で判定するのは D4 の人限定の区分だけで、S5-1・S5-4 が CoS に許す script の操作は門の外のまま。
/// 守る不変条件: 人限定の表を閉じても、ADR が CoS に許した戻しの経路は閉じない（既存の `script_domain_mode_through_cos_operations` は
/// 許可を置いた案件の thread の CoS しか見ず、統括の thread の戻しが門で断られても検出できない）。
#[tokio::test]
async fn decision_loop_authz_general_thread_script_rollback_stays_open() {
    let f = fixture();
    let (_, general) = f
        .callers
        .iter()
        .find(|(kind, _)| *kind == "general")
        .expect("general caller");
    let row = Row {
        category: "許す例",
        label: "script の mode を rust へ戻す",
        method: "PUT",
        path: "/api/v1/script/domains/lane_rules/mode".into(),
        body: json!({"mode": "rust", "expected_version": 0}),
        gate: Gate::Code(&[]),
    };
    let resp = f.cos(general, "rollback-general", &row, &row.body).await;
    assert_eq!(resp.status.as_u16(), 200, "{}", resp.text());
    assert_eq!(
        resp.json()["operation"]["state"],
        "applied",
        "{}",
        resp.text()
    );
    assert_eq!(f.rejected(), 0, "no rejected audit row");
    let global = f
        .env
        .store
        .authority_audit(task_core::authority::GLOBAL_LEDGER, 10)
        .expect("global audit");
    assert!(
        global.is_empty(),
        "the rollback is outside the gate: {global:?}"
    );
}
