use super::*;
use std::time::Duration as StdDuration;
use task_core::{
    Budget, Check, Criterion, SqliteStore, Status, Task, TaskId, TaskKind, Tier, WorkspaceSpec,
};

use crate::derive::FailureClass;
use crate::inbox::{ApprovalItem, InboxCounts, PlanApprovalStage, ProjectPlanRef, QuestionItem};

fn view_ctx() -> ViewContext {
    ViewContext {
        workspace_roots: task_core::local_machine::WorkspaceRoots::new(
            std::path::PathBuf::from("/tmp/workspaces"),
            None,
        ),
        retry_backoff_base: StdDuration::from_secs(10),
        retry_backoff_max: StdDuration::from_secs(300),
        max_requeues: 5,
        clusters: Default::default(),
    }
}

fn now() -> OffsetDateTime {
    OffsetDateTime::parse("2026-10-02T15:00:00Z", &Rfc3339).expect("parse now")
}

fn sample_task(kind: TaskKind, status: Status) -> Task {
    let now = now();
    Task {
        harness_id: None,
        requirements: Default::default(),
        tree: None,
        paused_at: None,
        routing: None,
        mode: Default::default(),
        skills: Vec::new(),
        repos: Vec::new(),
        id: TaskId::new(),
        parent_id: None,
        kind,
        title: "do something".to_string(),
        objective: "make it work".to_string(),
        acceptance: vec![Criterion {
            text: "tests pass".to_string(),
            check: Check::Command {
                cmd: "true".to_string(),
                expect_exit: 0,
            },
        }],
        inputs: vec![],
        depends_on: vec![],
        status,
        priority: 0,
        worker_hint: task_core::WorkerHint {
            tier: Tier::Standard,
        },
        workspace: WorkspaceSpec::Local {
            path: "workspace".into(),
            mode: None,
        },
        budget: Budget {
            max_turns: 10,
            max_wall_secs: 600,
            max_retries: 2,
            max_tokens: None,
        },
        attempts: 0,
        lease: None,
        created_at: now,
        updated_at: now,
        role: None,
        genre: None,
        aggregate: false,
        project_id: None,
        milestone_id: None,
        assignee: None,
        conversation: None,
        labels: Vec::new(),
        category: Default::default(),
    }
}

fn no_evidence(_task: &Task, _run_id: &str) -> Vec<EvidenceView> {
    Vec::new()
}

fn empty_inbox() -> Inbox {
    Inbox {
        approvals: Vec::new(),
        questions: Vec::new(),
        drafts: Vec::new(),
        attention: Vec::new(),
        suppressed: Default::default(),
        browser_waits: Vec::new(),
        decisions: Vec::new(),
        counts: InboxCounts {
            approvals: 0,
            questions: 0,
            drafts: 0,
            attention: 0,
            browser_waits: 0,
            decisions: 0,
            by_status: Default::default(),
        },
        disk_full: Vec::new(),
        script_control: Vec::new(),
        credential_waits: Vec::new(),
        stagnation: Vec::new(),
        stagnation_policy: None,
    }
}

const AT: &str = "2026-10-02T13:10:00Z";

fn browser_wait_item(task: &Task, reason: &str) -> crate::browser::BrowserWaitItem {
    let wait: task_core::browser_wait::BrowserWait = serde_json::from_value(serde_json::json!({
        "wait_id": "w1",
        "task_id": task.id,
        "run_id": "r1",
        "session_id": "s1",
        "reason": reason,
        "origin": "https://example.com",
        "purpose": "ログインして一覧を取る",
        "policy_revision": 1,
        "policy_hash": "h",
        "deadline": "2026-10-02T16:00:00Z",
        "resume_key": "k",
        "version": 1,
        "state": "pending",
        "created_at": AT,
    }))
    .expect("browser wait json");
    crate::browser::BrowserWaitItem {
        task: view::task_ref(task),
        run_state: wait.reason.run_state(),
        wait,
    }
}

/// D1 の受信箱側の全種類と、通知側の `requeue_limit_near` を 1 件ずつ持つ `Inbox`。
struct Fixture {
    inbox: Inbox,
    by_id: HashMap<TaskId, Task>,
    task: Task,
    approval_id: task_core::approval::ApprovalId,
}

fn fixture() -> Fixture {
    let mut task = sample_task(TaskKind::Execute, Status::Blocked);
    task.title = "api 葉".to_string();
    let draft = sample_task(TaskKind::Execute, Status::Draft);
    let approval_task = sample_task(TaskKind::Approval, Status::Ready);
    let tref = view::task_ref(&task);
    let approval_id = task_core::approval::ApprovalId::new();
    let project_id = task_core::ProjectId::new();
    let ctx = view_ctx();

    let mut inbox = empty_inbox();
    inbox.decisions.push(crate::decision::DecisionInboxItem {
        id: "01M3YG7Q2Z9X4K8N5T0A1B2C3D".to_string(),
        key: "digest-interval".to_string(),
        kind: task_core::DecisionKind::Choice,
        task_id: task.id,
        root_id: task.id,
        path: Vec::new(),
        question: "通知の要約の既定間隔をどうするか".to_string(),
        options: vec![
            task_core::DecisionOption {
                key: "1h".to_string(),
                label: "1 時間".to_string(),
                consequence: None,
            },
            task_core::DecisionOption {
                key: "6h".to_string(),
                label: "6 時間".to_string(),
                consequence: None,
            },
        ],
        recommended: "1h".to_string(),
        cost_of_reversal: task_core::CostOfReversal::Low,
        cost_note: None,
        needed_before: vec!["outbound".to_string()],
        origin: task_core::DecisionOrigin::Planner,
        created_at: AT.to_string(),
        age_secs: 0,
    });
    inbox.approvals.push(ApprovalItem {
        approval: view::task_ref(&approval_task),
        parent: Some(tref.clone()),
        criterion_text: "画面を目で見て確かめる".to_string(),
        criterion_idx: Some(0),
        attempt: Some(1),
        requested_at: AT.to_string(),
        last_run: None,
        evidence: Vec::new(),
        other_verdicts: Vec::new(),
        artifacts: Vec::new(),
        knowledge_pages: Vec::new(),
        previous_decisions: Vec::new(),
    });
    inbox.questions.push(QuestionItem {
        task: tref.clone(),
        question: "どちらの API を使うか".to_string(),
        asked_at: Some(AT.to_string()),
        run_id: None,
        previous: Vec::new(),
        approval_id: None,
        plan_issue_units: Vec::new(),
    });
    let mut authz_task = sample_task(TaskKind::Execute, Status::Blocked);
    authz_task.title = "cluster への委譲".to_string();
    inbox.questions.push(QuestionItem {
        task: view::task_ref(&authz_task),
        question: "cluster-hpc へ委譲してよいか".to_string(),
        asked_at: Some(AT.to_string()),
        run_id: None,
        previous: Vec::new(),
        approval_id: Some(approval_id),
        plan_issue_units: Vec::new(),
    });
    inbox.drafts.push(DraftGroup {
        parent: Some(tref.clone()),
        plan_summary: Some("子を 1 つ作る".to_string()),
        drafts: vec![view::build_task_summary(&draft, 0, Vec::new(), &ctx, now())],
        project_plan: None,
    });
    inbox.drafts.push(DraftGroup {
        parent: None,
        plan_summary: Some("途中目標 2 つ".to_string()),
        drafts: Vec::new(),
        project_plan: Some(ProjectPlanRef {
            project_id,
            version: 2,
            supersedes: Some(1),
        }),
    });
    inbox.attention = vec![
        AttentionItem::Failed {
            task: tref.clone(),
            reason: "review 不合格".to_string(),
            at: AT.to_string(),
            class: FailureClass::Infra,
            delivered_release: None,
            integration_repair: None,
            reviewer_not_judged: 0,
            reviewer_supply_limited: 0,
        },
        AttentionItem::RequeueLimitNear {
            task: tref.clone(),
            count: 4,
            max: 5,
            at: AT.to_string(),
        },
        AttentionItem::Unroutable {
            task: tref.clone(),
            hint: task.worker_hint.clone(),
            at: AT.to_string(),
        },
        AttentionItem::ClusterUnavailable {
            cluster: "pegasus".to_string(),
            host: "pegasus.example".to_string(),
            at: AT.to_string(),
            tasks: 2,
        },
        AttentionItem::PhaseCheckpoint {
            task: tref.clone(),
            phase: "core".to_string(),
            phase_title: "中核".to_string(),
            phases_done: 1,
            phases_total: 3,
            report_idx: Some(0),
            next_phase: Some("wire".to_string()),
            at: AT.to_string(),
        },
        AttentionItem::PlanApproval {
            task: tref.clone(),
            plan_id: "p1".to_string(),
            plan_version: 2,
            reasons: vec!["decisions:1".to_string()],
            summary: "決定の要求が 1 件ある".to_string(),
            stages: vec![PlanApprovalStage {
                key: "design".to_string(),
                title: "設計".to_string(),
                review_human: false,
                units: vec!["adr: ADR（leaf）".to_string()],
            }],
            decision_ids: vec!["01M3YG7Q2Z9X4K8N5T0A1B2C3D".to_string()],
            at: AT.to_string(),
        },
        AttentionItem::DeliveryPrepareFailed {
            task: tref.clone(),
            head: "head".into(),
            release: "release".into(),
            department: "engineering".into(),
            detail: "gate failed".into(),
            at: AT.to_string(),
        },
        AttentionItem::DeliverySkipped {
            task: tref.clone(),
            reason: task_core::DeliverySkipReason::NoMarker,
            summary: "完了しましたが main への取り込みを開始できませんでした".to_string(),
            detail: "marker が無い".to_string(),
            head: None,
            at: AT.to_string(),
        },
        AttentionItem::IntegrationRequest {
            task: tref.clone(),
            request_id: format!("{}:aaa111:bbb222", task.id),
            request: Box::new(task_core::integration_request::IntegrationRequest {
                target_branch: "main".into(),
                target_sha: "aaa111".into(),
                source_branch: "feature".into(),
                source_sha: "bbb222".into(),
                merge_base: None,
                conflict_files: vec!["src/lib.rs".into()],
                intent: Vec::new(),
                reason: "conflict".into(),
                recommendation: "review".into(),
                actions: Vec::new(),
                candidate_sha: None,
            }),
            integrate_task_offered: false,
            integrate_task_escalated: None,
            at: AT.to_string(),
        },
        AttentionItem::Unintegrated {
            task: tref.clone(),
            repo_id: task_core::RepoId::new(),
            repo: "agent-platform".into(),
            state: task_core::TaskRepoIntegrationStatus::Unintegrated,
            operation_path: "/tmp/op".into(),
            branch: "celeris/x".into(),
            head_sha: "ccc333".into(),
            reason: None,
            at: AT.to_string(),
        },
        AttentionItem::Stalled {
            task: tref.clone(),
            reason: "plan_stalled".into(),
            detail:
                "計画の都合で起こせる unit が無い（現在の段 gap-c、止まっている unit: chat-port）"
                    .into(),
            since: AT.to_string(),
            at: AT.to_string(),
        },
        AttentionItem::ReviewResyncHalted {
            task: tref.clone(),
            repo_id: task_core::RepoId::new(),
            reviewed_sha: "ddd444".into(),
            target_sha: "eee555".into(),
            resyncs: 3,
            at: AT.to_string(),
        },
        AttentionItem::HealthRepeat {
            task: tref.clone(),
            set_sha256: task_core::health_repeat::fingerprint_set_sha256(&["fp-a".into()]),
            fingerprints: vec!["fp-a".into()],
            sources: vec![crate::inbox::health_repeat::HealthRepeatSource {
                task: tref.clone(),
                site: task_core::HealthRepeatSite::Review,
                at: AT.to_string(),
            }],
            at: AT.to_string(),
        },
        AttentionItem::DependentsReopened {
            task: tref.clone(),
            pending: vec![crate::inbox::dependents_reopened::PendingDependent {
                task: tref.clone(),
                depends_on: vec![tref.id],
            }],
            kept: Vec::new(),
            seq: 7,
            at: AT.to_string(),
        },
    ];
    inbox
        .browser_waits
        .push(browser_wait_item(&task, "waiting_for_auth"));
    // ADR 2026-10-07-build-tmp-hygiene D4.3: 使用率が critical の path。
    inbox.disk_full.push(task_core::DiskWatchState {
        path: "/local".to_string(),
        level: task_core::DiskLevel::Critical,
        since: now() - time::Duration::minutes(10),
        last_pct: Some(96.2),
        last_notified_at: Some(now() - time::Duration::minutes(10)),
        updated_at: now(),
    });
    // 付記 S5-7: script-guard が領域を rust に戻した記録 1 件。
    inbox.script_control.push(script_inbox_item());
    // ADR 2026-10-15-mlsys-min D4: 同じ秘密を待つ 2 つの wait は 1 件の item になる。
    for (i, work_unit) in ["wu-a", "wu-b"].into_iter().enumerate() {
        inbox
            .credential_waits
            .push(credential_wait(&task, work_unit, i as i64));
    }
    // ADR 2026-10-27-project-stagnation-inbox: 停滞の 3 種（snapshot の判定）と、閾値 6000 秒で人の操作待ちの長期化 1 件
    // （AT の項目は 6600 秒経過。案件の無い項目は 1 件に束ねる）。
    inbox.stagnation_policy = Some(crate::stagnation::StagnationPolicy {
        human_wait_secs: 6000,
        ..Default::default()
    });
    inbox.stagnation = stagnation_findings(&task, project_id);

    let by_id: HashMap<TaskId, Task> = [task.clone(), draft, approval_task, authz_task]
        .into_iter()
        .map(|t| (t.id, t))
        .collect();
    Fixture {
        inbox,
        by_id,
        task,
        approval_id,
    }
}

fn stagnation_findings(
    task: &Task,
    project_id: task_core::ProjectId,
) -> Vec<crate::stagnation::StagnationFinding> {
    use crate::stagnation::{StagnationFinding, StagnationKind};
    vec![
        StagnationFinding {
            kind: StagnationKind::ProjectStalled,
            key: format!("project_stalled-{project_id}"),
            project_id: Some(project_id),
            task_id: None,
            subject: "案件 A".to_string(),
            since: AT.to_string(),
            detail: "開いている task が 1 件".to_string(),
        },
        StagnationFinding {
            kind: StagnationKind::ReleaseUnpromoted,
            key: "release_unpromoted-selfdeploy".to_string(),
            project_id: None,
            task_id: None,
            subject: "ca6f52cb0000".to_string(),
            since: AT.to_string(),
            detail: "verify 済み 1 件".to_string(),
        },
        StagnationFinding {
            kind: StagnationKind::TaskUnscheduled,
            key: format!("task_unscheduled-{}", task.id),
            project_id: None,
            task_id: Some(task.id),
            subject: task.title.clone(),
            since: AT.to_string(),
            detail: "ready のまま".to_string(),
        },
    ]
}

/// ADR 2026-10-27-project-stagnation-inbox D1・D2: 人の操作待ちの長期化は閾値で 1 件出て、id（論理キー）と
/// created_at（revision）は再検出で変わらず、最も古い待ちが答えられると created_at だけが進み、全部答えられると消える。
#[test]
fn human_wait_aging_is_one_item_per_project_and_closes_when_answered() {
    let (f, out) = build();
    let item = one(&out, InboxKind::HumanWaitAging);
    assert_eq!(item.id, "human_wait_aging-none");
    assert!(item.options.iter().all(|o| !o.key.is_empty()));
    assert!(item.answer.native.is_none());
    let oldest = item.created_at.clone();
    assert!(!item.blocked_by.is_empty());

    // 同じ状態の再検出（時計が進んでも）: 同じ id・同じ created_at の 1 件。
    let again = from_inbox(&f.inbox, &f.by_id, now() + time::Duration::minutes(5));
    let item2 = one(&again, InboxKind::HumanWaitAging);
    assert_eq!(
        (item2.id.as_str(), &item2.created_at),
        (item.id.as_str(), &oldest)
    );

    // 閾値の手前（時計を戻す）なら出ない。
    let early = from_inbox(&f.inbox, &f.by_id, now() - time::Duration::minutes(15));
    assert!(
        early
            .items
            .iter()
            .all(|i| i.kind != InboxKind::HumanWaitAging)
    );

    // 人の操作待ちが全部答えられると閉じる（policy が無い snapshot でも出ない）。
    let mut answered = f.inbox.clone();
    answered.decisions.clear();
    answered.approvals.clear();
    answered.questions.clear();
    answered.drafts.clear();
    answered.browser_waits.clear();
    answered.credential_waits.clear();
    answered.attention.retain(|a| {
        !matches!(
            a,
            AttentionItem::PlanApproval { .. }
                | AttentionItem::PhaseCheckpoint { .. }
                | AttentionItem::ClusterUnavailable { .. }
                | AttentionItem::IntegrationRequest { .. }
        )
    });
    let closed = from_inbox(&answered, &f.by_id, now());
    assert!(
        closed
            .items
            .iter()
            .all(|i| i.kind != InboxKind::HumanWaitAging)
    );
    let mut off = f.inbox.clone();
    off.stagnation_policy = None;
    let none = from_inbox(&off, &f.by_id, now());
    assert!(
        none.items
            .iter()
            .all(|i| i.kind != InboxKind::HumanWaitAging)
    );
}

/// ADR 2026-10-27-project-stagnation-inbox D2・D5: snapshot の停滞は論理キーを id に、since を created_at にした
/// 1 件ずつで、受信箱では答えない（native なし）。
#[test]
fn stagnation_findings_map_to_items_keyed_by_logical_key() {
    let (f, out) = build();
    let p = one(&out, InboxKind::ProjectStalled);
    assert!(p.id.starts_with("project_stalled-"));
    assert_eq!(p.created_at, AT);
    assert!(p.project_id.is_some());
    let r = one(&out, InboxKind::ReleaseUnpromoted);
    assert_eq!(r.id, "release_unpromoted-selfdeploy");
    assert!(r.title.contains("ca6f52cb0000"));
    let t = one(&out, InboxKind::TaskUnscheduled);
    assert_eq!(t.id, format!("task_unscheduled-{}", f.task.id));
    assert_eq!(t.task.as_ref().map(|x| x.id), Some(f.task.id));
    for i in [p, r, t] {
        assert!(i.answer.native.is_none(), "{}", i.id);
    }
    let mut cleared = f.inbox.clone();
    cleared.stagnation.clear();
    let gone = from_inbox(&cleared, &f.by_id, now());
    assert!(gone.items.iter().all(|i| !matches!(
        i.kind,
        InboxKind::ProjectStalled | InboxKind::ReleaseUnpromoted | InboxKind::TaskUnscheduled
    )));
}

fn credential_wait(task: &Task, work_unit: &str, minutes: i64) -> task_core::CredentialWait {
    task_core::CredentialWait {
        id: minutes + 1,
        work_unit_id: work_unit.to_string(),
        task_id: task.id,
        secret_id: "jev_api_key".to_string(),
        provider: "jev".to_string(),
        purpose: "Jev で依頼を分類する".to_string(),
        state: task_core::CredentialWaitState::Waiting,
        aggregation_key: "credential:jev_api_key".to_string(),
        notice_item_id: None,
        seen_fingerprint: None,
        last_verify_kind: None,
        resumed_at: None,
        created_at: now() - time::Duration::minutes(30 - minutes),
    }
}

#[test]
fn human_inbox_credential_wait_is_one_item_per_secret_and_updates_in_place() {
    let (f, out) = build();
    let item = one(&out, InboxKind::CredentialWait);
    assert_eq!(item.id, "credential_wait-jev_api_key");
    assert_eq!(item.blocking.units, ["wu-a", "wu-b"]);
    assert!(item.links.iter().any(|l| l.href == "/accounts"));
    let detail = item.detail.clone().unwrap();
    assert!(detail.contains("Jev で依頼を分類する") && detail.contains("自動で続行"));
    // created_at は最初の wait の時刻で固定（通知の revision が待つ task の増減で変わらない）。
    let first_created = item.created_at.clone();

    // 誤キーで rejected になっても同じ item（id・created_at）で、文面だけが「更新して」に変わる。
    let mut rejected = f.inbox.clone();
    for w in &mut rejected.credential_waits {
        w.state = task_core::CredentialWaitState::Rejected;
        w.last_verify_kind = Some(task_core::CredentialVerifyKind::InvalidKey);
    }
    let out2 = from_inbox(&rejected, &f.by_id, now());
    let item2 = one(&out2, InboxKind::CredentialWait);
    assert_eq!(item2.id, item.id);
    assert_eq!(item2.created_at, first_created);
    assert!(item2.title.contains("更新"), "{}", item2.title);
    assert!(item2.detail.clone().unwrap().contains("無効"));
}

fn build() -> (Fixture, HumanInbox) {
    let f = fixture();
    let out = from_inbox(&f.inbox, &f.by_id, now());
    (f, out)
}

/// D2 の共通形が埋まっている（何を決めるか・選択肢・答え方・id の形）。
fn assert_common(item: &InboxItem) {
    let prefix = item.kind.as_str();
    assert!(
        item.id.starts_with(prefix),
        "id {} must start with kind {prefix}",
        item.id
    );
    assert!(
        item.id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')),
        "id must be URL-safe: {}",
        item.id
    );
    assert!(!item.title.trim().is_empty(), "title: {item:?}");
    assert!(!item.options.is_empty(), "options: {item:?}");
    if let Some(r) = &item.recommended {
        assert!(
            item.options.iter().any(|o| &o.key == r),
            "recommended must be an option key: {item:?}"
        );
    }
    assert!(!item.blocking.summary.is_empty(), "blocking: {item:?}");
    assert_eq!(item.answer.method, "POST");
    assert_eq!(
        item.answer.path,
        format!("/api/v1/inbox/items/{}/answer", item.id)
    );
    assert!(!item.created_at.is_empty());
}

fn one(out: &HumanInbox, kind: InboxKind) -> &InboxItem {
    let found: Vec<&InboxItem> = out.items.iter().filter(|i| i.kind == kind).collect();
    assert_eq!(found.len(), 1, "exactly one {kind:?}: {:?}", out.items);
    assert_common(found[0]);
    found[0]
}

#[test]
fn human_inbox_every_inbox_kind_appears_in_common_form() {
    let (_, out) = build();
    for kind in InboxKind::ALL {
        one(&out, kind);
    }
    assert_eq!(out.counts.total as usize, out.items.len());
    assert_eq!(out.counts.total as usize, InboxKind::ALL.len());
    assert!(out.counts.by_kind.values().all(|n| *n == 1));
}

/// 新しい variant を足すとこの match がコンパイルできず、ALL への追加漏れに気づく。
fn variant_index(kind: InboxKind) -> usize {
    match kind {
        InboxKind::Decision => 0,
        InboxKind::PlanGate => 1,
        InboxKind::PhaseGate => 2,
        InboxKind::Authorization => 3,
        InboxKind::BrowserWait => 4,
        InboxKind::Question => 5,
        InboxKind::AcceptanceCheck => 6,
        InboxKind::DraftAccept => 7,
        InboxKind::ProjectPlan => 8,
        InboxKind::Failed => 9,
        InboxKind::Unroutable => 10,
        InboxKind::ClusterLogin => 11,
        InboxKind::CredentialWait => 12,
        InboxKind::DiskFull => 13,
        InboxKind::DeliverySkipped => 14,
        InboxKind::IntegrationRequest => 15,
        InboxKind::Unintegrated => 16,
        InboxKind::Stalled => 17,
        InboxKind::ProjectStalled => 18,
        InboxKind::HumanWaitAging => 19,
        InboxKind::ReleaseUnpromoted => 20,
        InboxKind::TaskUnscheduled => 21,
        InboxKind::ReviewResyncHalted => 22,
        InboxKind::ScriptControl => 23,
        InboxKind::HealthRepeat => 24,
        InboxKind::DependentsReopened => 25,
        InboxKind::DeliveryPrepareFailed => 26,
    }
}

#[test]
fn human_inbox_all_contains_every_variant_once() {
    let mut seen: Vec<usize> = InboxKind::ALL.iter().map(|k| variant_index(*k)).collect();
    seen.sort_unstable();
    assert_eq!(
        seen,
        (0..=26).collect::<Vec<_>>(),
        "ALL must list every variant once"
    );
}

#[test]
fn human_inbox_notice_kinds_do_not_appear() {
    let (f, out) = build();
    // requeue_limit_near は通知側（D1.1）。
    assert!(route_attention(&f.inbox.attention[1]).is_none());
    assert!(
        out.items
            .iter()
            .all(|i| !i.id.starts_with("requeue_limit_near")),
        "{:?}",
        out.items
    );
    // 通知側だけの Inbox からは何も出ない。
    let mut only_notice = empty_inbox();
    only_notice.attention.push(f.inbox.attention[1].clone());
    let out = from_inbox(&only_notice, &f.by_id, now());
    assert!(out.items.is_empty(), "{:?}", out.items);
    assert_eq!(out.counts.total, 0);
}

#[test]
fn human_inbox_decision_keeps_options_recommended_and_blocked_units() {
    let (f, out) = build();
    let d = one(&out, InboxKind::Decision);
    assert_eq!(d.id, "decision-01M3YG7Q2Z9X4K8N5T0A1B2C3D");
    let keys: Vec<&str> = d.options.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["1h", "6h"]);
    assert_eq!(d.recommended.as_deref(), Some("1h"));
    assert_eq!(d.blocking.units, ["outbound"]);
    assert_eq!(d.due_at.as_deref(), Some("2026-10-03T13:10:00Z"));
    assert_eq!(
        d.answer.native.as_ref().map(|n| n.path.as_str()),
        Some("/api/v1/decisions/01M3YG7Q2Z9X4K8N5T0A1B2C3D/answer")
    );
    assert_eq!(d.task.as_ref().map(|t| t.id), Some(f.task.id));
}

#[test]
fn human_inbox_plan_gate_recommends_approve_and_is_blocked_by_its_decision() {
    let (f, out) = build();
    let p = one(&out, InboxKind::PlanGate);
    assert_eq!(p.id, format!("plan_gate-{}-v2", f.task.id));
    let keys: Vec<&str> = p.options.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["approve", "replan", "withdraw"]);
    assert!(p.options[1].needs_note);
    assert_eq!(p.recommended.as_deref(), Some("approve"));
    assert_eq!(p.blocked_by, ["decision-01M3YG7Q2Z9X4K8N5T0A1B2C3D"]);
    assert_eq!(p.blocking.root.as_ref().map(|r| r.id), Some(f.task.id));
}

#[test]
fn human_inbox_phase_gate_options_and_report_link() {
    let (f, out) = build();
    let p = one(&out, InboxKind::PhaseGate);
    assert_eq!(p.id, format!("phase_gate-{}-core", f.task.id));
    let keys: Vec<&str> = p.options.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["continue", "replan", "withdraw"]);
    assert_eq!(
        p.links[0].href,
        format!("/api/v1/tasks/{}/artifacts/0", f.task.id)
    );
}

#[test]
fn human_inbox_authorization_absorbs_question_with_approval_id() {
    let (f, out) = build();
    let a = one(&out, InboxKind::Authorization);
    assert_eq!(a.id, format!("authorization-{}", f.approval_id));
    let keys: Vec<&str> = a.options.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["once", "standing", "denied"]);
    // 同じ止まりは question として二重に出ない。
    let q = one(&out, InboxKind::Question);
    assert_ne!(q.task.as_ref().map(|t| t.id), a.task.as_ref().map(|t| t.id));
}

#[test]
fn human_inbox_browser_wait_has_deadline_and_native_credential_path() {
    let (f, out) = build();
    let b = one(&out, InboxKind::BrowserWait);
    assert_eq!(b.id, "browser_wait-w1");
    assert_eq!(b.due_at.as_deref(), Some("2026-10-02T16:00:00Z"));
    assert_eq!(
        b.answer.native.as_ref().map(|n| n.path.clone()),
        Some(format!(
            "/api/v1/tasks/{}/browser/waits/w1/credential",
            f.task.id
        ))
    );
    // 承認待ちは approve / deny。
    let mut inbox = empty_inbox();
    inbox
        .browser_waits
        .push(browser_wait_item(&f.task, "waiting_for_approval"));
    let out = from_inbox(&inbox, &f.by_id, now());
    let keys: Vec<&str> = out.items[0]
        .options
        .iter()
        .map(|o| o.key.as_str())
        .collect();
    assert_eq!(keys, ["approve", "deny"]);
}

#[test]
fn human_inbox_question_needs_note_answer() {
    let (f, out) = build();
    let q = one(&out, InboxKind::Question);
    assert_eq!(q.id, format!("question-{}", f.task.id));
    assert!(q.options[0].needs_note);
    assert_eq!(q.detail.as_deref(), Some("どちらの API を使うか"));
}

/// ADR 2026-10-22-plan-issue-answer-replans D5: 計画の問題の申告（`blocked(plan_issue)` の WU がある）は
/// 「回答して再開」と「計画を直す」を分けて出し、「計画を直す」を推奨する。
#[test]
fn human_inbox_plan_issue_question_offers_resume_and_replan() {
    let (f, _) = build();
    let mut inbox = empty_inbox();
    inbox.questions.push(QuestionItem {
        task: view::task_ref(&f.task),
        question: "WorkUnit transfer-ui が計画の問題を申告しました: 範囲 check の許可 path が Objective と矛盾"
            .to_string(),
        asked_at: Some(AT.to_string()),
        run_id: None,
        previous: Vec::new(),
        approval_id: None,
        plan_issue_units: vec!["transfer-ui".to_string()],
    });
    let out = from_inbox(&inbox, &f.by_id, now());
    let q = one(&out, InboxKind::Question);
    let keys: Vec<&str> = q.options.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["answer", "replan"]);
    assert!(q.options.iter().all(|o| o.needs_note));
    assert!(
        q.options[1].effect.contains("intent=replan"),
        "{:?}",
        q.options[1]
    );
    assert!(
        q.options[1].effect.contains("transfer-ui"),
        "{:?}",
        q.options[1]
    );
    assert_eq!(q.recommended.as_deref(), Some("replan"));
}

#[test]
fn human_inbox_acceptance_check_approve_or_reject() {
    let (f, out) = build();
    let a = one(&out, InboxKind::AcceptanceCheck);
    let keys: Vec<&str> = a.options.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["approve", "reject"]);
    assert_eq!(a.task.as_ref().map(|t| t.id), Some(f.task.id));
    assert_eq!(a.detail.as_deref(), Some("画面を目で見て確かめる"));
}

#[test]
fn human_inbox_draft_accept_one_item_per_parent() {
    let (f, out) = build();
    let d = one(&out, InboxKind::DraftAccept);
    assert_eq!(d.id, format!("draft_accept-{}", f.task.id));
    assert_eq!(d.blocking.tasks.len(), 1);
    assert!(d.answer.native.is_some());
}

#[test]
fn human_inbox_project_plan_points_to_version() {
    let (f, out) = build();
    let p = one(&out, InboxKind::ProjectPlan);
    let pp = f.inbox.drafts[1].project_plan.as_ref().expect("plan");
    assert_eq!(p.id, format!("project_plan-{}-v2", pp.project_id));
    assert_eq!(
        p.answer.native.as_ref().map(|n| n.path.clone()),
        Some(format!(
            "/api/v1/projects/{}/project-plan/2/decide",
            pp.project_id
        ))
    );
}

#[test]
fn human_inbox_failed_recommends_retry_only_for_infra() {
    let (f, out) = build();
    let item = one(&out, InboxKind::Failed);
    assert_eq!(item.id, format!("failed-{}-20261002131000", f.task.id));
    let keys: Vec<&str> = item.options.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["retry", "reopen", "cancel"]);
    assert_eq!(item.recommended.as_deref(), Some("retry"));

    let mut inbox = empty_inbox();
    inbox.attention.push(AttentionItem::Failed {
        task: view::task_ref(&f.task),
        reason: "review 不合格".to_string(),
        at: AT.to_string(),
        class: FailureClass::Work,
        delivered_release: None,
        integration_repair: None,
        reviewer_not_judged: 0,
        reviewer_supply_limited: 0,
    });
    let out = from_inbox(&inbox, &f.by_id, now());
    assert_eq!(out.items[0].recommended, None);
    let keys: Vec<&str> = out.items[0]
        .options
        .iter()
        .map(|o| o.key.as_str())
        .collect();
    assert_eq!(keys, ["retry", "reopen", "cancel"]);
}

/// ADR 2026-12-15-reviewer-not-judged-failure D2: reviewer が判定できなかった failed の件（`reviewer_not_judged` が 1 以上）は、rereview
/// できれば選択肢の先頭に rereview を足し、同じ worker の出力で 1 回目のときだけ推す。2 回目からは推奨なしで、本文の頭が理由を言う。
/// rereview できない task（`actions` に rereview が無い）は推奨も選択肢も足さない。`reviewer_not_judged = 0` の件は上の試験のとおり。
#[test]
fn human_inbox_failed_recommends_rereview_once_when_the_reviewer_could_not_judge() {
    let f = fixture();
    let reason = "done: ok; reviewer infra failure ×3: reviewer(rev-4): reviewer run failed: x";
    let item = |not_judged: u32, rereviewable: bool| {
        let mut task = view::task_ref(&f.task);
        task.actions.retain(|a| *a != view::Action::Rereview);
        if rereviewable {
            task.actions.push(view::Action::Rereview);
        }
        let mut inbox = empty_inbox();
        inbox.attention.push(AttentionItem::Failed {
            task,
            reason: reason.to_string(),
            at: AT.to_string(),
            class: FailureClass::Infra,
            delivered_release: None,
            integration_repair: None,
            reviewer_not_judged: not_judged,
            reviewer_supply_limited: 0,
        });
        from_inbox(&inbox, &f.by_id, now()).items.remove(0)
    };
    let keys = |i: &InboxItem| -> Vec<String> { i.options.iter().map(|o| o.key.clone()).collect() };
    let first = item(1, true);
    assert_eq!(first.title, format!("失敗: {}（infra）", f.task.title));
    assert_eq!(keys(&first), ["rereview", "retry", "reopen", "cancel"]);
    assert_eq!(
        first.options[0].effect,
        format!("POST /tasks/{}/rereview", f.task.id)
    );
    assert_eq!(first.recommended.as_deref(), Some("rereview"));
    assert_eq!(first.detail.as_deref(), Some(reason));

    let again = item(2, true);
    assert_eq!(keys(&again), ["rereview", "retry", "reopen", "cancel"]);
    assert_eq!(again.recommended, None);
    assert_eq!(
        again.detail.as_deref(),
        Some(format!(
            "rereview の後も reviewer が判定できなかった（2 回続いた）。同じ原因が続いているので推奨を付けない。\n\n{reason}"
        ))
        .as_deref()
    );

    let support = item(1, false);
    assert_eq!(keys(&support), ["retry", "reopen", "cancel"]);
    assert_eq!(support.recommended, None);
}

/// ADR 2026-12-15-reviewer-not-judged-failure 付記 A2: reviewer の供給側の上限（`requeue limit (N) reached`）で判定できなかった failed の件
/// （`reviewer_supply_limited` が 1 以上。分類は infra）は、題が `（infra・reviewer の供給側の上限）`、rereview できれば選択肢の先頭に
/// 「cooldown が明けてから判定だけやり直す」を足し、rereview でつながる未判定の review が 1 回目のときだけ推す。本文の頭は判定が出て
/// いないことと、rereview の後の reviewer run を routing が cooldown の明けまで待たせることを言う。2 回目からは推奨なし。rereview できない
/// task は推奨も選択肢も足さない。直す前は推奨なし・題 `（work）` 相当で、この試験は落ちる（分類は `derive` の試験が見る）。
#[test]
fn human_inbox_failed_supply_limit_recommends_rereview_after_the_cooldown() {
    let f = fixture();
    let reason = "done: ok; requeue limit (3) reached: reviewer(rev-4): provider throttled (retry after 60s)";
    let item = |supply_limited: u32, rereviewable: bool| {
        let mut task = view::task_ref(&f.task);
        task.actions.retain(|a| *a != view::Action::Rereview);
        if rereviewable {
            task.actions.push(view::Action::Rereview);
        }
        let mut inbox = empty_inbox();
        inbox.attention.push(AttentionItem::Failed {
            task,
            reason: reason.to_string(),
            at: AT.to_string(),
            class: FailureClass::Infra,
            delivered_release: None,
            integration_repair: None,
            reviewer_not_judged: 0,
            reviewer_supply_limited: supply_limited,
        });
        from_inbox(&inbox, &f.by_id, now()).items.remove(0)
    };
    let keys = |i: &InboxItem| -> Vec<String> { i.options.iter().map(|o| o.key.clone()).collect() };
    let supply_head = "reviewer run が供給側の失敗（rate limit・枠切れ・起動の失敗）で続けて延期され、上限（max_requeues）に達して判定できなかった（成果物の不合格ではない）。";
    let wait = "rereview すると、reviewer run は account・source の cooldown が明けるまで起きない（routing が待つ。cooldown の終わりは GUI の LLM の画面か GET /api/v1/llm/accounts で見る）。";

    let first = item(1, true);
    assert_eq!(
        first.title,
        format!("失敗: {}（infra・reviewer の供給側の上限）", f.task.title)
    );
    assert_eq!(keys(&first), ["rereview", "retry", "reopen", "cancel"]);
    assert_eq!(
        first.options[0].label,
        "cooldown が明けてから判定だけやり直す（実装 run を起こさない）"
    );
    assert_eq!(
        first.options[0].effect,
        format!("POST /tasks/{}/rereview", f.task.id)
    );
    assert_eq!(first.recommended.as_deref(), Some("rereview"));
    assert_eq!(
        first.detail.as_deref(),
        Some(format!("{supply_head}{wait}\n\n{reason}")).as_deref()
    );

    let again = item(2, true);
    assert_eq!(keys(&again), ["rereview", "retry", "reopen", "cancel"]);
    assert_eq!(again.recommended, None);
    assert_eq!(
        again.detail.as_deref(),
        Some(format!(
            "rereview の後も reviewer が判定できなかった（2 回続いた）。同じ原因が続いているので推奨を付けない。\n{supply_head}\n\n{reason}"
        ))
        .as_deref()
    );

    let support = item(1, false);
    assert_eq!(keys(&support), ["retry", "reopen", "cancel"]);
    assert_eq!(support.recommended, None);
    assert_eq!(
        support.detail.as_deref(),
        Some(format!("{supply_head}\n\n{reason}")).as_deref()
    );
}

#[test]
fn human_inbox_unroutable_reassign_or_cancel() {
    let (_, out) = build();
    let u = one(&out, InboxKind::Unroutable);
    let keys: Vec<&str> = u.options.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["reassign", "cancel"]);
}

#[test]
fn human_inbox_cluster_login_names_cluster_and_scope() {
    let (_, out) = build();
    let c = one(&out, InboxKind::ClusterLogin);
    assert_eq!(c.id, "cluster_login-pegasus");
    assert!(c.blocking.summary.contains("2 件"));
}

#[test]
fn human_inbox_delivery_skipped_assign_or_skip() {
    let (_, out) = build();
    let d = one(&out, InboxKind::DeliverySkipped);
    let keys: Vec<&str> = d.options.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["assign", "skip"]);
    assert!(d.detail.as_deref().is_some_and(|s| s.contains("marker")));
}

#[test]
fn human_inbox_integration_request_preserves_decision_material() {
    let task = sample_task(TaskKind::Execute, Status::Done);
    let request = task_core::integration_request::IntegrationRequest {
        target_branch: "main".into(),
        target_sha: "aaa111".into(),
        source_branch: "feature".into(),
        source_sha: "bbb222".into(),
        merge_base: Some("base".into()),
        conflict_files: vec!["src/lib.rs".into()],
        intent: vec![task_core::integration_request::FileIntent {
            path: "src/lib.rs".into(),
            target: task_core::integration_request::SideIntent {
                branch: "main".into(),
                path: "src/lib.rs".into(),
                commits: vec![task_core::integration_request::CommitIntent {
                    sha: "aaa111".into(),
                    subject: "keep target behavior".into(),
                }],
                diffstat: None,
                unavailable: None,
            },
            source: task_core::integration_request::SideIntent {
                branch: "feature".into(),
                path: "src/lib.rs".into(),
                commits: vec![task_core::integration_request::CommitIntent {
                    sha: "bbb222".into(),
                    subject: "add source behavior".into(),
                }],
                diffstat: None,
                unavailable: None,
            },
        }],
        reason: "content conflict".into(),
        recommendation: "combine both".into(),
        actions: Vec::new(),
        candidate_sha: Some("ccc333".into()),
    };
    let mut inbox = empty_inbox();
    inbox.attention.push(AttentionItem::IntegrationRequest {
        task: view::task_ref(&task),
        request_id: request.id_for(task.id),
        request: Box::new(request.clone()),
        integrate_task_offered: false,
        integrate_task_escalated: None,
        at: AT.into(),
    });
    let by_id = [(task.id, task.clone())].into();
    let out = from_inbox(&inbox, &by_id, now());
    let item = one(&out, InboxKind::IntegrationRequest);
    assert_eq!(
        item.id,
        format!("integration_request-{}-aaa111-bbb222", task.id)
    );
    assert_eq!(
        item.options
            .iter()
            .map(|o| o.key.as_str())
            .collect::<Vec<_>>(),
        ["integrated", "declined", "retry"]
    );
    let detail = item.detail.as_deref().unwrap();
    for expected in [
        "main",
        "feature",
        "aaa111",
        "bbb222",
        "src/lib.rs",
        "keep target behavior",
        "add source behavior",
        "combine both",
        "ccc333",
    ] {
        assert!(detail.contains(expected), "missing {expected}");
    }
    assert_eq!(
        item.answer.path,
        format!("/api/v1/inbox/items/{}/answer", item.id)
    );
    assert!(item.answer.native.is_none());

    // ADR 2026-10-28-cos-integrate-task D4: 選べる依頼は integrate_task を先頭に出し、native が起票の endpoint。
    let mut offered = empty_inbox();
    offered.attention.push(AttentionItem::IntegrationRequest {
        task: view::task_ref(&task),
        request_id: request.id_for(task.id),
        request: Box::new(request.clone()),
        integrate_task_offered: true,
        integrate_task_escalated: None,
        at: AT.into(),
    });
    let out = from_inbox(&offered, &by_id, now());
    let item = one(&out, InboxKind::IntegrationRequest);
    assert_eq!(item.options[0].key, "integrate_task");
    assert_eq!(item.recommended.as_deref(), Some("integrate_task"));
    assert_eq!(
        item.answer.native.as_ref().map(|n| n.path.clone()),
        Some(crate::human_inbox::integrate_task_path(
            task.id,
            &request.id_for(task.id)
        ))
    );

    // 失敗して人に回した依頼は題と本文で分かり、integrate_task を出さない。
    let mut escalated = empty_inbox();
    escalated.attention.push(AttentionItem::IntegrationRequest {
        task: view::task_ref(&task),
        request_id: request.id_for(task.id),
        request: Box::new(request),
        integrate_task_offered: false,
        integrate_task_escalated: Some("integrate task X が失敗した（failed）".into()),
        at: AT.into(),
    });
    let out = from_inbox(&escalated, &by_id, now());
    let item = one(&out, InboxKind::IntegrationRequest);
    assert!(
        item.title.contains("integrate task が失敗"),
        "{}",
        item.title
    );
    assert!(
        item.detail
            .as_deref()
            .unwrap()
            .starts_with("人の判断が必要")
    );
    assert!(item.options.iter().all(|o| o.key != "integrate_task"));
    assert!(item.answer.native.is_none());
}

#[test]
fn human_inbox_never_has_knowledge_review() {
    // 人の決定 2026-10-08: KB の取り込み待ちは受信箱に出さない（種類ごと無い）。
    assert!(
        InboxKind::ALL
            .iter()
            .all(|k| k.as_str() != "knowledge_review")
    );
    let (_, out) = build();
    assert!(
        out.items
            .iter()
            .all(|i| !i.id.starts_with("knowledge_review")
                && i.kind.as_str() != "knowledge_review"),
        "{:?}",
        out.items
    );
}

#[test]
fn human_inbox_order_is_due_then_kind_then_created() {
    let (_, out) = build();
    // 期限のある decision（翌日）・browser_wait（今日 16:00）が先。近い順。
    assert_eq!(out.items[0].kind, InboxKind::BrowserWait);
    assert_eq!(out.items[1].kind, InboxKind::Decision);
    let rest: Vec<InboxKind> = out.items[2..].iter().map(|i| i.kind).collect();
    let mut sorted = rest.clone();
    sorted.sort();
    assert_eq!(rest, sorted);
}

#[test]
fn human_inbox_answered_items_disappear() {
    let store = SqliteStore::open_in_memory().expect("open store");
    let ctx = view_ctx();

    // 下書き: 受け入れると消える。
    let draft = sample_task(TaskKind::Execute, Status::Draft);
    store.insert(&draft).expect("insert draft");
    // 質問: 答えると消える。
    let blocked = sample_task(TaskKind::Execute, Status::Blocked);
    store.insert(&blocked).expect("insert blocked");

    let before = human_inbox(&store, None, &ctx, now(), &no_evidence).expect("inbox before");
    let draft_id = "draft_accept-root".to_string();
    let question_id = format!("question-{}", blocked.id);
    assert!(
        before.items.iter().any(|i| i.id == draft_id),
        "{:?}",
        before.items
    );
    assert!(
        before.items.iter().any(|i| i.id == question_id),
        "{:?}",
        before.items
    );

    crate::gate::accept(&store, draft.id, None).expect("accept");
    crate::gate::answer(
        &store,
        blocked.id,
        "A を使う".to_string(),
        "human:test",
        None,
    )
    .expect("answer");

    let after = human_inbox(&store, None, &ctx, now(), &no_evidence).expect("inbox after");
    assert!(
        after.items.iter().all(|i| i.id != draft_id),
        "{:?}",
        after.items
    );
    assert!(
        after.items.iter().all(|i| i.id != question_id),
        "{:?}",
        after.items
    );
    assert_eq!(after.counts.total, 0);
}

/// ADR 2026-10-28-cos-inbox-chat-summary D1: a long authorization (選択肢 A〜C の本文が 600 字の後ろ)
/// keeps a clipped `detail` for the list, the whole text in `detail_full`, and a link to the full text.
#[test]
fn human_inbox_long_authorization_keeps_full_text_and_link() {
    let mut f = fixture();
    let filler = "委譲の背景。".repeat(120);
    let question = format!(
        "{filler}\nA: cluster-hpc へ今回だけ委譲する\nB: software-engineering が自分で実行する\nC: 委譲をやめて人が手で行う"
    );
    for q in &mut f.inbox.questions {
        if q.approval_id.is_some() {
            q.question = question.clone();
        }
    }
    let out = from_inbox(&f.inbox, &f.by_id, now());
    let a = one(&out, InboxKind::Authorization);
    let detail = a.detail.as_deref().expect("detail");
    assert!(detail.ends_with('…'), "{detail}");
    assert_eq!(detail.chars().count(), DETAIL_CLIP_CHARS + 1);
    assert!(!detail.contains("C: 委譲をやめて"), "clipped for the list");
    assert_eq!(a.detail_full.as_deref(), Some(question.as_str()));
    let task = a.task.as_ref().expect("task");
    assert!(
        a.links
            .iter()
            .any(|l| l.label == FULL_TEXT_LINK_LABEL
                && l.href == format!("/api/v1/tasks/{}", task.id)),
        "{:?}",
        a.links
    );
    // 短い本文は切らず、全文の link も足さない。
    let q = one(&out, InboxKind::Question);
    assert_eq!(q.detail, q.detail_full);
    assert!(q.links.iter().all(|l| l.label != FULL_TEXT_LINK_LABEL));
}

fn script_inbox_item() -> task_core::ScriptInboxItem {
    task_core::ScriptInboxItem {
        id: "domain-7".to_string(),
        source: task_core::script_inbox::ScriptInboxSource::Domain,
        event_id: 7,
        event_type: "script_domain_mode_changed".to_string(),
        domain: Some("lane_rules".to_string()),
        generation_id: Some("gen-b".to_string()),
        change: Some("canary → rust".to_string()),
        actor: "system:script-guard".to_string(),
        reason: "guard_mismatch: mismatch=1 calls=40".to_string(),
        code: "guard_mismatch".to_string(),
        created_at: now() - time::Duration::minutes(3),
    }
}

/// 付記 S5-7: `script_control` は記録 1 件に 1 件、本文に領域・generation・reason の code を出し、答えない。
#[test]
fn script_inbox_item_shows_domain_generation_and_code() {
    let (_, out) = build();
    let item = one(&out, InboxKind::ScriptControl);
    assert_eq!(item.id, "script_control-domain-7");
    assert!(item.title.contains("lane_rules"), "{}", item.title);
    assert!(item.title.contains("guard_mismatch"), "{}", item.title);
    let detail = item.detail_full.as_deref().unwrap_or_default();
    for want in [
        "領域: lane_rules",
        "generation: gen-b",
        "reason の code: guard_mismatch",
        "system:script-guard",
    ] {
        assert!(detail.contains(want), "{want} not in {detail}");
    }
    assert!(item.answer.native.is_none());
    assert!(item.blocking.tasks.is_empty());
}

/// 配送行だけから開いた失敗を導き、回答の入口を 1 本に保つ。
/// 既存の DeliverySkipped の試験は event を正本とし、この条件や回答可能性を検査しない。
#[test]
fn prepare_failure_inbox_derives_only_open_done_rows_and_maps_answer() {
    for case in ["open", "legacy", "closed", "head", "running", "ready"] {
        let store = SqliteStore::open_in_memory().unwrap();
        let task = sample_task(
            TaskKind::Execute,
            if case == "running" {
                Status::Running
            } else {
                Status::Done
            },
        );
        store.insert(&task).unwrap();
        let mut value = serde_json::json!({
            "task_id":task.id, "project_id":task_core::ProjectId::new(), "repo_id":task_core::RepoId::new(),
            "repo":"repo", "branch":"feature", "base":"base", "head":"head",
            "default_branch":"main", "department":"engineering", "review_run":"review", "worker_run":"worker",
            "criterion_idx":0, "decision":true, "state":"blocked", "detail":"gate failed; prepare.log", "release":"release",
            "prepare_pid":null, "notification":null,
            "prepare_failure":{"head":"head", "release":"release", "at":AT}
        });
        match case {
            "legacy" => {
                value.as_object_mut().unwrap().remove("prepare_failure");
            }
            "closed" => {
                value["prepare_failure"]["closed"] =
                    serde_json::json!({"at":AT,"reason":"wait_release","by":"human:test"})
            }
            "head" => value["prepare_failure"]["head"] = serde_json::json!("other"),
            "ready" => value["state"] = serde_json::json!("ready"),
            _ => {}
        }
        let delivery = serde_json::from_value(value).unwrap();
        store.delivery_save(None, &delivery).unwrap();
        let out = human_inbox(&store, None, &view_ctx(), now(), &|_, _| vec![]).unwrap();
        let items: Vec<_> = out
            .items
            .iter()
            .filter(|i| i.kind == InboxKind::DeliveryPrepareFailed)
            .collect();
        assert_eq!(items.len(), usize::from(case == "open"), "{case}");
        if case != "open" {
            continue;
        }
        let item = items[0];
        assert_eq!(
            item.id,
            format!("delivery_prepare_failed-{}-release", task.id)
        );
        assert_eq!(item.title, format!("release 準備の再失敗: {}", task.title));
        assert!(
            item.detail
                .as_deref()
                .unwrap()
                .contains("gate failed; prepare.log")
        );
        assert!(
            item.detail
                .as_deref()
                .unwrap()
                .contains("main には取り込み済み（head）")
        );
        assert_eq!(item.created_at, AT);
        assert_eq!(
            item.options
                .iter()
                .map(|o| (o.key.as_str(), o.needs_note))
                .collect::<Vec<_>>(),
            vec![("wait_release", false), ("close", true)]
        );
        assert_eq!(item.recommended.as_deref(), Some("wait_release"));
        let native = item.answer.native.as_ref().unwrap();
        assert_eq!(native.method, "POST");
        assert_eq!(
            native.path,
            format!(
                "/api/v1/tasks/{}/delivery/prepare-failure/release/close",
                task.id
            )
        );
        assert_eq!(
            item.links
                .iter()
                .map(|l| l.href.clone())
                .collect::<Vec<_>>(),
            vec![
                "/releases".to_string(),
                format!("/tasks/{}?tab=changes", task.id)
            ]
        );
        assert!(InboxKind::ALL.contains(&item.kind));
        assert!(!InboxKind::STAGNATION_KINDS.contains(&item.kind));
        assert!(!item.kind.observable_while_open());
        assert_eq!(
            route_attention(&AttentionItem::DeliveryPrepareFailed {
                task: item.task.clone().unwrap(),
                head: "head".into(),
                release: "release".into(),
                department: "engineering".into(),
                detail: String::new(),
                at: AT.into()
            }),
            Some(item.kind)
        );
    }
}
