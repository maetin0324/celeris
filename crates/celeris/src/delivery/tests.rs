use super::*;
use std::fs;
use task_core::required_checks::health::CheckerId;
use task_core::{ProjectId, RepoId, TaskId};

fn record() -> Delivery {
    Delivery {
        task_id: TaskId::new(),
        project_id: ProjectId::new(),
        repo_id: RepoId::new(),
        repo: "test".into(),
        branch: "feature".into(),
        base: String::new(),
        head: String::new(),
        target_sha: None,
        reviewed_sha: None,
        merge_candidate_sha: None,
        default_branch: "main".into(),
        department: "engineering".into(),
        review_run: "review-run".into(),
        worker_run: "worker-run".into(),
        criterion_idx: 0,
        decision: Some(true),
        state: State::Reviewing,
        detail: String::new(),
        release: None,
        prepare_failure: None,
        prepare_pid: None,
        notification: None,
        pushed_at: None,
        push_error: None,
    }
}
pub(super) fn repository() -> (tempfile::TempDir, Delivery) {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    git_text(p, &["init", "-b", "main"]).unwrap();
    git_text(p, &["config", "user.email", "test@example.invalid"]).unwrap();
    git_text(p, &["config", "user.name", "test"]).unwrap();
    fs::write(p.join("base"), "base").unwrap();
    fs::write(p.join("user-file"), "keep").unwrap();
    git_text(p, &["add", "."]).unwrap();
    git_text(p, &["commit", "-m", "base"]).unwrap();
    let mut d = record();
    d.base = sha(p, "HEAD").unwrap();
    git_text(p, &["checkout", "-b", "feature"]).unwrap();
    fs::write(p.join("feature"), "implemented").unwrap();
    git_text(p, &["add", "."]).unwrap();
    git_text(p, &["commit", "-m", "feature"]).unwrap();
    d.head = sha(p, "HEAD").unwrap();
    // ADR-0118 D3: review 前の同期が記録する target / reviewed / merge candidate。
    d.target_sha = Some(d.base.clone());
    d.reviewed_sha = Some(d.head.clone());
    d.merge_candidate_sha = Some(d.head.clone());
    git_text(p, &["checkout", "main"]).unwrap();
    (dir, d)
}
/// `advance` と同じ順で、Merging の取得の前の照合（[`validate_candidate`]）と取得の後の早送り（[`ff_merge`]）を
/// 続けて通す（ADR 2026-12-13-tick-git-nfs-stall D3 で 1 つの関数から 2 段に分けた。照合と早送りの試験用）。
fn merge_reviewed(repo: &Path, d: &Delivery) -> Result<(), String> {
    validate_candidate(repo, d, PASS_LIMITS.read).map_err(|Unknown(why)| why)??;
    ff_merge(repo, d, PASS_LIMITS)
}
#[test]
fn reviewed_merge_preserves_unrelated_user_deletion_and_branch() {
    let (dir, d) = repository();
    fs::remove_file(dir.path().join("user-file")).unwrap();
    merge_reviewed(dir.path(), &d).unwrap();
    assert_eq!(sha(dir.path(), "HEAD").unwrap(), d.head);
    assert!(!dir.path().join("user-file").exists());
    assert_eq!(sha(dir.path(), "feature").unwrap(), d.head);
}
#[test]
fn new_commits_or_moved_base_cannot_reuse_approval() {
    let (dir, d) = repository();
    let p = dir.path();
    git_text(p, &["checkout", "feature"]).unwrap();
    git_text(p, &["commit", "--allow-empty", "-m", "unreviewed"]).unwrap();
    git_text(p, &["checkout", "main"]).unwrap();
    assert!(merge_reviewed(p, &d).is_err());
    assert_eq!(sha(p, "HEAD").unwrap(), d.base);
    let (dir, d) = repository();
    let p = dir.path();
    git_text(p, &["commit", "--allow-empty", "-m", "main moved"]).unwrap();
    let moved = sha(p, "HEAD").unwrap();
    assert!(merge_reviewed(p, &d).is_err());
    assert_eq!(sha(p, "HEAD").unwrap(), moved);
}
#[test]
fn overlapping_untracked_files_block_merge_without_loss() {
    let (dir, d) = repository();
    fs::write(dir.path().join("feature"), "human draft").unwrap();
    assert!(merge_reviewed(dir.path(), &d).is_err());
    assert_eq!(
        fs::read_to_string(dir.path().join("feature")).unwrap(),
        "human draft"
    );
    assert_eq!(sha(dir.path(), "HEAD").unwrap(), d.base);
}
pub(super) fn stored_delivery() -> (task_core::SqliteStore, Delivery) {
    stored_delivery_in_mode(task_core::TaskMode::Production)
}

/// `mode` の task の配送（[`stored_delivery`] と同じ組織・案件）。
fn stored_delivery_in_mode(mode: task_core::TaskMode) -> (task_core::SqliteStore, Delivery) {
    stored_delivery_with(mode, false)
}

/// `with_repo` なら、案件に repo の行（`auto_integrate` は無効）を作って task がそれを使う（取り込み判定の試験用。
/// 位置は `register_repo` が実 repo に直す）。無しなら案件に repo の行が無く、task の `repos` は空。
fn stored_delivery_with(
    mode: task_core::TaskMode,
    with_repo: bool,
) -> (task_core::SqliteStore, Delivery) {
    use task_core::*;
    let store = SqliteStore::open_in_memory().unwrap();
    let now = OffsetDateTime::now_utc();
    for (id, parent, kind) in [
        ("cos", None, OrgKind::Secretary),
        ("engineering", Some("cos"), OrgKind::Department),
    ] {
        store
            .org_upsert(&OrgNode {
                id: id.into(),
                parent_id: parent.map(str::to_string),
                name: id.into(),
                kind,
                genre: None,
                brief: String::new(),
                profile: Default::default(),
                position: 0,
                created_at: now,
                updated_at: now,
            })
            .unwrap();
    }
    let p = Project {
        auto_advance: false,
        slug: None,
        id: ProjectId::new(),
        title: "test".into(),
        request: "fix".into(),
        status: ProjectStatus::Active,
        workspace: None,
        archived_at: None,
        paused_from: None,
        created_at: now,
        updated_at: now,
    };
    store.project_create(&p).unwrap();
    // ADR 2026-11-14-repo-auto-integrate D3: 取り込みの可否は task の repo の行。位置は `register_repo` が実 repo に直す。
    let repo_row = task_core::ProjectRepo {
        id: RepoId::new(),
        project_id: p.id,
        name: "asmr".into(),
        kind: task_core::RepoKind::Git,
        location: task_core::WorkspaceSpec::Local {
            path: std::path::PathBuf::from("/nonexistent/placeholder"),
            mode: None,
        },
        default_branch: Some("main".into()),
        sync: None,
        run: Default::default(),
        auto_integrate: false,
        is_primary: true,
        created_at: now,
    };
    let repos: Vec<&str> = if with_repo {
        store.repo_create(&repo_row).unwrap();
        vec!["asmr"]
    } else {
        vec![]
    };
    let mut spec: task_ops::add::NewTaskSpec = serde_json::from_value(serde_json::json!({"title":"fix","objective":"implement","acceptance":[],"project_id":p.id,"assignee":"engineering","repos":repos})).unwrap();
    spec.mode = Some(mode);
    let task = task_ops::add::create_support_task(&store, spec, &[], &[], now).unwrap();
    for trigger in [Trigger::Dispatch, Trigger::WorkerDone, Trigger::ReviewPass] {
        store.apply_transition(task.id, trigger, None).unwrap();
    }
    let mut d = record();
    d.task_id = task.id;
    d.project_id = p.id;
    if with_repo {
        d.repo_id = repo_row.id;
    }
    (store, d)
}
#[test]
fn delivery_failure_classification_is_limited_to_merge_base_and_format() {
    assert_eq!(
        classify_delivery_failure(State::Blocked, "[merge-base] git failed", None),
        Some(RepairClass::MergeBase)
    );
    assert_eq!(
        classify_delivery_failure(
            State::Blocked,
            "リリース準備に失敗しました",
            Some("cargo-fmt-check")
        ),
        Some(RepairClass::Format)
    );
    assert_eq!(
        classify_delivery_failure(
            State::Blocked,
            "リリース準備に失敗しました",
            Some("cargo-test")
        ),
        None
    );
    assert_eq!(
        classify_delivery_failure(
            State::Blocked,
            "リリース準備に失敗しました",
            Some("pnpm-e2e-mock")
        ),
        None
    );
    assert_eq!(
        classify_delivery_failure(State::Ready, "[merge-base] git failed", None),
        None
    );
}
#[test]
fn preparation_requires_all_gates_and_notifies_cos_only_when_ready() {
    let (store, mut d) = stored_delivery();
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg: Config = toml::from_str("").unwrap();
    cfg.selfdeploy.releases_dir = tmp.path().join("releases");
    d.head = "b".repeat(40);
    d.release = Some("b".repeat(12));
    d.state = State::Preparing;
    let dir = preparation_dir(&cfg, &d);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("result.json"), r#"{"ok":true}"#).unwrap();
    let rel = cfg
        .selfdeploy
        .releases_dir
        .join(d.release.as_ref().unwrap());
    fs::create_dir_all(&rel).unwrap();
    fs::write(rel.join("gate.json"), r#"{"ok":true}"#).unwrap();
    fs::write(rel.join("verify.json"), r#"{"ok":true}"#).unwrap();
    fs::write(rel.join("manifest.json"), r#"{"sha":"wrong"}"#).unwrap();
    store.delivery_save(None, &d).unwrap();
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    let blocked = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(blocked.state, State::Blocked);
    store.delivery_save(Some(&blocked), &d).unwrap();
    fs::write(
        rel.join("manifest.json"),
        serde_json::json!({"sha":d.head}).to_string(),
    )
    .unwrap();
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    let ready = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(ready.state, State::Ready);
    advance_bundled(&store, &cfg, &ready, OffsetDateTime::now_utc()).unwrap();
    let notified = store.delivery_get(d.task_id).unwrap().unwrap();
    advance_bundled(&store, &cfg, &notified, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(
        store
            .message_list("cos", Some(d.project_id), 20)
            .unwrap()
            .len(),
        1
    );
    assert!(!tmp.path().join("current").exists());
}
#[test]
fn other_gate_failure_keeps_legacy_reopen_once() {
    use task_core::Trigger;
    let (store, mut d) = stored_delivery();
    let cfg: Config = toml::from_str("").unwrap();
    d.state = State::Blocked;
    d.detail = "ビルドの検査失敗".into();
    store.delivery_save(None, &d).unwrap();
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(store.get(d.task_id).unwrap().unwrap().status, Status::Ready);
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(store.comments_for(d.task_id).unwrap().len(), 1);
    for trigger in [Trigger::Dispatch, Trigger::WorkerDone, Trigger::ReviewPass] {
        store.apply_transition(d.task_id, trigger, None).unwrap();
    }
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(store.get(d.task_id).unwrap().unwrap().status, Status::Done);
    assert_eq!(
        store
            .message_list("engineering", Some(d.project_id), 20)
            .unwrap()
            .len(),
        1
    );
    assert!(
        store
            .message_list("cos", Some(d.project_id), 20)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn technical_failure_is_repaired_once_with_no_cos_review_or_message() {
    let (store, mut d) = stored_delivery();
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = cfg_for(tmp.path(), &tmp.path().join("releases"));
    cfg.execution.max_repairs_per_class = 1;
    d.state = State::Blocked;
    d.detail = "リリース準備に失敗しました。ログ: prepare.log".into();
    d.head = "a".repeat(40);
    d.release = Some("a".repeat(12));
    let rel = cfg
        .selfdeploy
        .releases_dir
        .join(d.release.as_deref().unwrap());
    fs::create_dir_all(&rel).unwrap();
    fs::write(
        rel.join("gate.json"),
        r#"{"ok":false,"failed_step":"cargo-fmt-check"}"#,
    )
    .unwrap();
    fs::write(
        rel.join(".gate-cargo-fmt-check.log"),
        "Diff in src/main.rs:1",
    )
    .unwrap();
    store.delivery_save(None, &d).unwrap();
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(store.get(d.task_id).unwrap().unwrap().status, Status::Ready);
    let units = store.work_units_for(d.task_id).unwrap();
    assert_eq!(units.len(), 2);
    assert_eq!(units[0].status, WorkUnitStatus::Done);
    assert_eq!(units[1].status, WorkUnitStatus::Ready);
    assert!(units[1].spec.title.starts_with("repair (format):"));
    assert!(units[1].spec.objective.contains("Diff in src/main.rs:1"));
    assert!(!units[1].spec.objective.contains("implement"));
    assert_eq!(
        task_core::next_work_unit(&units),
        task_core::NextStep::RunWorkUnit(units[1].id.clone())
    );
    assert!(
        store
            .comments_for(d.task_id)
            .unwrap()
            .iter()
            .any(|c| c.body.contains("repair-1 class=format"))
    );

    // 同じ class の上限に達した再失敗は人へ戻す。
    for trigger in [
        task_core::Trigger::Dispatch,
        task_core::Trigger::WorkerDone,
        task_core::Trigger::ReviewPass,
    ] {
        store.apply_transition(d.task_id, trigger, None).unwrap();
    }
    let mut completed = units[1].clone();
    completed.status = WorkUnitStatus::Done;
    store
        .work_unit_transition(
            d.task_id,
            completed,
            Event::WorkUnitTransitioned {
                work_unit_id: units[1].id.clone(),
                key: units[1].key.clone(),
                from: WorkUnitStatus::Ready,
                to: WorkUnitStatus::Done,
                reason: "test".into(),
                run_id: None,
            },
        )
        .unwrap();
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    let requeued = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(requeued.state, State::MergeQueued);
    let mut failed_again = requeued.clone();
    failed_again.state = State::Blocked;
    failed_again.detail = d.detail.clone();
    failed_again.release = d.release.clone();
    store.delivery_save(Some(&requeued), &failed_again).unwrap();
    advance_bundled(&store, &cfg, &failed_again, OffsetDateTime::now_utc()).unwrap();
    assert!(
        store
            .delivery_get(d.task_id)
            .unwrap()
            .unwrap()
            .detail
            .starts_with("[needs-human]")
    );
}

#[test]
fn merge_base_repair_revalidates_and_delivers_only_the_repaired_branch() {
    use task_core::Trigger;
    let (store, dir, d) = merge_queued_delivery();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(dir.path(), &tmp.path().join("releases"));
    // The previous run may have a large transcript; it must not enter the repair objective.
    let transcript_marker = "ORIGINAL_RUN_TRANSCRIPT_MARKER";
    store
        .append_event(
            d.task_id,
            &Event::worker_progress("original-run", transcript_marker),
        )
        .unwrap();
    // An untracked file that the reviewed commit would overwrite makes the ff-only merge fail.
    // A moved main is no longer a merge failure: it asks for a re-review (ADR-0118 D4).
    fs::write(dir.path().join("feature"), "human draft").unwrap();
    let main_head = sha(dir.path(), "main").unwrap();
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    let blocked = store.delivery_get(d.task_id).unwrap().unwrap();
    assert!(blocked.detail.starts_with(MERGE_BASE_FAILURE));
    advance_bundled(&store, &cfg, &blocked, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(store.get(d.task_id).unwrap().unwrap().status, Status::Ready);
    let units = store.work_units_for(d.task_id).unwrap();
    assert_eq!(units.len(), 2);
    let repair = &units[1];
    assert_eq!(repair.kind, WorkUnitKind::Repair);
    assert_eq!(repair.status, WorkUnitStatus::Ready);
    assert!(repair.spec.title.starts_with("repair (merge_base):"));
    assert_eq!(
        store
            .execution_plan_active(d.task_id)
            .unwrap()
            .unwrap()
            .status,
        task_core::PlanStatus::Active
    );
    assert!(repair.spec.objective.contains(&d.branch));
    assert!(repair.spec.objective.contains(&main_head));
    assert!(repair.spec.objective.contains(&blocked.detail));
    assert!(!repair.spec.objective.contains(transcript_marker));
    assert!(!repair.spec.objective.contains("implement"));
    assert!(!repair.spec.objective.contains("work_units"));

    // Simulate the repair worker committing a fix after the human moved the draft away.
    fs::remove_file(dir.path().join("feature")).unwrap();
    git_text(dir.path(), &["checkout", "feature"]).unwrap();
    git_text(dir.path(), &["commit", "--allow-empty", "-m", "repair"]).unwrap();
    let repaired_head = sha(dir.path(), "feature").unwrap();
    git_text(dir.path(), &["checkout", "main"]).unwrap();
    let mut done = repair.clone();
    done.status = WorkUnitStatus::Done;
    store
        .work_unit_transition(
            d.task_id,
            done,
            Event::WorkUnitTransitioned {
                work_unit_id: repair.id.clone(),
                key: repair.key.clone(),
                from: WorkUnitStatus::Ready,
                to: WorkUnitStatus::Done,
                reason: "test_repair_completed".into(),
                run_id: None,
            },
        )
        .unwrap();
    for trigger in [Trigger::Dispatch, Trigger::WorkerDone, Trigger::ReviewPass] {
        store.apply_transition(d.task_id, trigger, None).unwrap();
    }
    let now = OffsetDateTime::now_utc();
    advance_bundled(&store, &cfg, &blocked, now).unwrap();
    let requeued = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(requeued.state, State::MergeQueued);
    assert_eq!(requeued.base, main_head);
    assert_eq!(requeued.head, repaired_head);
    // The repaired head was never reviewed: it is not merged and goes back to review.
    advance_bundled(&store, &cfg, &requeued, now).unwrap();
    let rereview = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(rereview.state, State::Reviewing);
    assert_eq!(sha(dir.path(), "main").unwrap(), main_head);
    assert_eq!(
        store.get(d.task_id).unwrap().unwrap().status,
        Status::Reviewing
    );
    // The re-review syncs, checks and reviews the repaired head and records it as the candidate.
    let mut requeued = rereview.clone();
    requeued.state = State::MergeQueued;
    requeued.decision = Some(true);
    requeued.target_sha = Some(main_head.clone());
    requeued.reviewed_sha = Some(repaired_head.clone());
    requeued.merge_candidate_sha = Some(repaired_head.clone());
    assert!(store.delivery_save(Some(&rereview), &requeued).unwrap());
    record_evidence(&store, dir.path(), &requeued, &[]);
    store
        .apply_transition(d.task_id, Trigger::ReviewPass, None)
        .unwrap();
    // A local fake prepare script lets the merge proceed without touching a real release.
    let script = cfg
        .selfdeploy
        .releases_dir
        .parent()
        .unwrap()
        .join("current/scripts/prepare.sh");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
    advance_bundled(&store, &cfg, &requeued, now).unwrap();
    let delivered = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(delivered.state, State::Preparing);
    assert_eq!(sha(dir.path(), "main").unwrap(), repaired_head);
    assert_eq!(delivered.release.as_deref(), Some(&repaired_head[..12]));
}

// ---- ADR-0051 Phase 106追記: merge直後・release前のpush。ここから ----

fn bare_remote() -> tempfile::TempDir {
    let bare = tempfile::tempdir().unwrap();
    git_text(bare.path(), &["init", "--bare", "-b", "main"]).unwrap();
    bare
}

#[test]
fn push_merged_pushes_new_commits_to_a_bare_remote() {
    let (dir, d) = repository();
    let p = dir.path();
    merge_reviewed(p, &d).unwrap();
    let bare = bare_remote();
    git_text(
        p,
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    )
    .unwrap();
    push_merged(p, "origin", "main", Duration::from_secs(20)).unwrap();
    assert_eq!(sha(bare.path(), "refs/heads/main").unwrap(), d.head);
}

#[test]
fn push_merged_reports_failure_reason_when_remote_is_unreachable() {
    let (dir, d) = repository();
    let p = dir.path();
    merge_reviewed(p, &d).unwrap();
    git_text(p, &["remote", "add", "origin", "/no/such/path-phase106"]).unwrap();
    let err = push_merged(p, "origin", "main", Duration::from_secs(20)).unwrap_err();
    assert!(!err.trim().is_empty());
}

#[test]
fn push_merged_skips_when_remote_is_already_up_to_date() {
    let (dir, d) = repository();
    let p = dir.path();
    merge_reviewed(p, &d).unwrap();
    // 実際には壊れたリモートだが、追跡refだけを直接作って「既に同じ」を再現する
    // （ネットワークにもリモートにも触れずに済む）。
    git_text(p, &["remote", "add", "origin", "/no/such/path-phase106"]).unwrap();
    git_text(p, &["update-ref", "refs/remotes/origin/main", &d.head]).unwrap();
    push_merged(p, "origin", "main", Duration::from_secs(5)).unwrap();
}

/// `stored_delivery()`（task がDone・cos/engineeringの組織）と `repository()`（git リポジトリ）を
/// 組み合わせ、`State::MergeQueued` から `advance` を通す。
fn merge_queued_delivery() -> (task_core::SqliteStore, tempfile::TempDir, Delivery) {
    let (store, dir, d) = merge_queued_without_evidence();
    record_evidence(&store, dir.path(), &d, &[]);
    (store, dir, d)
}

fn merge_queued_without_evidence() -> (task_core::SqliteStore, tempfile::TempDir, Delivery) {
    merge_queued_in_mode(task_core::TaskMode::Production)
}

/// `mode` の task の `State::MergeQueued` の配送（証跡なし）。
fn merge_queued_in_mode(
    mode: task_core::TaskMode,
) -> (task_core::SqliteStore, tempfile::TempDir, Delivery) {
    merge_queued_with(mode, false)
}

/// [`merge_queued_in_mode`]。`with_repo` は [`stored_delivery_with`] と同じ。
pub(super) fn merge_queued_with(
    mode: task_core::TaskMode,
    with_repo: bool,
) -> (task_core::SqliteStore, tempfile::TempDir, Delivery) {
    let (store, mut d) = stored_delivery_with(mode, with_repo);
    let (dir, repo_d) = repository();
    d.base = repo_d.base;
    d.head = repo_d.head;
    d.target_sha = repo_d.target_sha;
    d.reviewed_sha = repo_d.reviewed_sha;
    d.merge_candidate_sha = repo_d.merge_candidate_sha;
    d.branch = repo_d.branch;
    d.default_branch = repo_d.default_branch;
    d.state = State::MergeQueued;
    store.delivery_save(None, &d).unwrap();
    (store, dir, d)
}

/// 試験の同梱の検査器。一時 repo の基底には検査器が無いので、適用判定はこの同梱の検査器で `Applies` になる
/// （ADR 2026-11-08-health-enforcement-loop D1.4。process の OnceLock は使わず、`advance` の引数で渡す）。
fn bundled() -> CheckerId {
    CheckerId {
        source: health::CheckerSource::Bundled,
        sha256: "b".repeat(64),
    }
}

/// 同梱の検査器を [`bundled`] にして配送を 1 回進める（`advance` の引数を毎回書かない）。
pub(super) fn advance_bundled(
    store: &task_core::SqliteStore,
    cfg: &Config,
    d: &Delivery,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    advance(store, cfg, d, now, Some(&bundled()), PASS_LIMITS)
}

/// `repo` での `sha` の tree（読めない SHA は空。束縛の違う証跡を作るときに使う）。
fn tree_of(repo: &Path, sha: &str) -> String {
    git_text(repo, &["rev-parse", &format!("{sha}^{{tree}}")]).unwrap_or_default()
}

/// `d` の基底・候補（tree は `repo` で引く）を `checker` で評価した health の証跡（verdict は `verdict`）。
fn health_evidence(
    repo: &Path,
    d: &Delivery,
    checker: &CheckerId,
    verdict: health::HealthVerdict,
) -> health::HealthEvidence {
    let reviewed = d.reviewed_sha.clone().unwrap();
    health::HealthEvidence {
        repo_id: d.repo_id,
        base_sha: d.target_sha.clone().unwrap(),
        head_tree: tree_of(repo, &reviewed),
        head_sha: reviewed,
        policy_sha256: "p".repeat(64),
        checker: Some(checker.clone()),
        report_sha256: "r".repeat(64),
        tool_version: "test".into(),
        verdict,
        blocking: Vec::new(),
        reason: None,
        reused_from: None,
        reviewable: true,
    }
}

/// health の項目（`cmd` は [`health::HEALTH_CHECK_ID`]、合否は verdict が Pass か）。
fn health_item(evidence: health::HealthEvidence) -> task_core::PhaseCheckResult {
    task_core::PhaseCheckResult {
        cmd: health::HEALTH_CHECK_ID.into(),
        pass: evidence.verdict == health::HealthVerdict::Pass,
        summary: String::new(),
        health: Some(Box::new(evidence)),
    }
}

/// review が記録する必須検査の証跡（`d` の基底・候補に束縛）。health の項目は [`bundled`] の Pass。
pub(super) fn record_evidence(
    store: &task_core::SqliteStore,
    repo: &Path,
    d: &Delivery,
    results: &[(&str, bool)],
) {
    record_evidence_with_definition(store, repo, d, results, &[]);
}

fn record_evidence_with_definition(
    store: &task_core::SqliteStore,
    repo: &Path,
    d: &Delivery,
    results: &[(&str, bool)],
    definition: &[String],
) {
    let health = health_item(health_evidence(
        repo,
        d,
        &bundled(),
        health::HealthVerdict::Pass,
    ));
    let mut results: Vec<task_core::PhaseCheckResult> = results
        .iter()
        .map(|(cmd, pass)| task_core::PhaseCheckResult::new((*cmd).into(), *pass, String::new()))
        .collect();
    results.push(health);
    record_results(store, d, results, definition, Some(&bundled()));
}

/// `d` の基底・候補に束縛した `RequiredChecksEvaluated`。定義指紋は `definition` と `checker`（health の項目の
/// 検査器。`None` は health の項目を要らない定義）から作る。
fn record_results(
    store: &task_core::SqliteStore,
    d: &Delivery,
    results: Vec<task_core::PhaseCheckResult>,
    definition: &[String],
    checker: Option<&CheckerId>,
) {
    store
        .append_event(
            d.task_id,
            &Event::RequiredChecksEvaluated {
                review_run: d.review_run.clone(),
                repo_id: d.repo_id,
                target_sha: d.target_sha.clone().unwrap(),
                reviewed_sha: d.reviewed_sha.clone().unwrap(),
                definition_sha256: task_core::required_checks::definition_digest(
                    definition, checker,
                ),
                results,
            },
        )
        .unwrap();
}

/// ADR 2026-10-23-required-checks-bound-to-candidate: 証跡が無い・不合格・別の基底への束縛は ff せず再 review。
/// 束縛どおりの合格なら ff する。
#[test]
fn merge_requires_passing_evidence_bound_to_the_candidate_and_base() {
    let tmp = tempfile::tempdir().unwrap();
    let rejected = |setup: &dyn Fn(&task_core::SqliteStore, &Path, &Delivery), name: &str| {
        let (store, dir, d) = merge_queued_without_evidence();
        setup(&store, dir.path(), &d);
        let cfg = cfg_for(dir.path(), &tmp.path().join(name));
        advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
        assert_eq!(sha(dir.path(), "main").unwrap(), d.base, "{name}");
        let after = store.delivery_get(d.task_id).unwrap().unwrap();
        assert_eq!(after.state, State::Reviewing, "{name}");
        assert_eq!(after.merge_candidate_sha, None, "{name}");
        after.detail
    };
    // 証跡が無い（旧 review）。
    rejected(&|_, _, _| {}, "none");
    // 不合格の証跡。
    let detail = rejected(
        &|s, r, d| record_evidence(s, r, d, &[("cargo fmt", false)]),
        "failed",
    );
    assert!(detail.contains("cargo fmt"), "{detail}");
    // 別の基底・候補に束縛された合格だけがある。
    rejected(
        &|s, r, d| {
            let mut other = d.clone();
            other.target_sha = Some("0".repeat(40));
            record_evidence(s, r, &other, &[]);
            other.target_sha = d.target_sha.clone();
            other.reviewed_sha = Some("1".repeat(40));
            record_evidence(s, r, &other, &[]);
        },
        "other-binding",
    );
    // 束縛どおりの合格は ff する。
    let (store, dir, d) = merge_queued_without_evidence();
    record_evidence(&store, dir.path(), &d, &[]);
    let cfg = cfg_for(dir.path(), &tmp.path().join("ok"));
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(sha(dir.path(), "main").unwrap(), d.head);
}

/// 候補の HEAD の workspace.toml が必須とする検査が証跡に無ければ（acceptance での置換など）ff しない。
#[test]
fn merge_rejects_evidence_missing_a_required_check_of_the_candidate() {
    let tmp = tempfile::tempdir().unwrap();
    let (store, dir, mut d) = merge_queued_delivery();
    // 候補ブランチに必須検査 2 件を宣言する commit を足し、候補をそれに進める。
    let p = dir.path();
    git_text(p, &["checkout", "feature"]).unwrap();
    fs::create_dir_all(p.join(".config/celeris")).unwrap();
    fs::write(
        p.join(".config/celeris/workspace.toml"),
        "[commands]\ncheck = [\"cmd-a\", \"cmd-b\"]\n",
    )
    .unwrap();
    git_text(p, &["add", "."]).unwrap();
    git_text(p, &["commit", "-m", "declare checks"]).unwrap();
    let head = sha(p, "HEAD").unwrap();
    git_text(p, &["checkout", "main"]).unwrap();
    let old = d.clone();
    d.head = head.clone();
    d.reviewed_sha = Some(head.clone());
    d.merge_candidate_sha = Some(head);
    assert!(store.delivery_save(Some(&old), &d).unwrap());
    let cfg = cfg_for(p, &tmp.path().join("releases"));
    // 証跡は cmd-a だけ（cmd-b が acceptance 等で置き換わった）。
    record_evidence_with_definition(
        &store,
        p,
        &d,
        &[("cmd-a", true)],
        &["cmd-a".into(), "cmd-b".into()],
    );
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(sha(p, "main").unwrap(), d.base);
    let after = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(after.state, State::Reviewing);
    assert!(after.detail.contains("cmd-b"));
}

pub(super) fn cfg_for(repo: &Path, releases_dir: &Path) -> Config {
    let mut cfg: Config = toml::from_str("").unwrap();
    cfg.selfdeploy.repo = repo.to_path_buf();
    cfg.selfdeploy.releases_dir = releases_dir.to_path_buf();
    cfg
}

/// 案件のリポジトリ行（`delivery_repo` が取り込み先を引く）を `dir` で登録する。
pub(super) fn register_repo(store: &task_core::SqliteStore, d: &Delivery, dir: &Path) {
    let location = task_core::WorkspaceSpec::Local {
        path: dir.to_path_buf(),
        mode: None,
    };
    if let Some(mut row) = store.repo_get(d.repo_id).unwrap() {
        row.location = location;
        assert!(store.repo_update(&row).unwrap());
        return;
    }
    store
        .repo_create(&task_core::ProjectRepo {
            id: d.repo_id,
            project_id: d.project_id,
            name: "asmr".into(),
            kind: task_core::RepoKind::Git,
            location,
            default_branch: Some("main".into()),
            sync: None,
            run: Default::default(),
            auto_integrate: false,
            is_primary: true,
            created_at: OffsetDateTime::now_utc(),
        })
        .unwrap();
}

/// ADR 2026-10-16-project-auto-integrate D2/D3: 自己リポジトリ以外（remote なし）は既定ブランチへ ff で
/// 取り込んで止まる。release 準備・push は起こさない。
#[test]
fn non_self_repo_is_merged_without_release_or_push() {
    use task_core::IntegrationState;
    let (store, dir, d) = merge_queued_delivery();
    register_repo(&store, &d, dir.path());
    let self_repo = tempfile::tempdir().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let releases = tmp.path().join("releases");
    let cfg = cfg_for(self_repo.path(), &releases);
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    let after = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(after.state, State::Ready);
    assert!(after.release.is_none());
    assert!(after.prepare_pid.is_none());
    assert!(after.pushed_at.is_none() && after.push_error.is_none());
    assert!(after.detail.contains("release なし"), "{}", after.detail);
    assert_eq!(sha(dir.path(), "refs/heads/main").unwrap(), after.head);
    assert!(!releases.exists(), "release 準備の作業場所を作らない");
    let integrations = store
        .integration_list_for_project(d.project_id, 10)
        .unwrap();
    assert!(
        integrations
            .iter()
            .any(|i| i.state == IntegrationState::Done)
    );
    // 次の tick で取り込み完了を人（秘書）に 1 度だけ知らせる。release のリンクは付かない。
    let ready = store.delivery_get(d.task_id).unwrap().unwrap();
    advance_bundled(&store, &cfg, &ready, OffsetDateTime::now_utc()).unwrap();
    let notified = store.delivery_get(d.task_id).unwrap().unwrap();
    assert!(notified.notification.is_some());
    let messages = store.message_list("cos", Some(d.project_id), 10).unwrap();
    assert!(messages.iter().any(|m| m.text.contains("取り込み完了")));
    assert!(messages.iter().all(|m| !m.text.contains("/releases")));
    // ADR 2026-11-17（Console・旧 API・aider の撤去） D2: 同じ tick で案件の CoS スレッドにも写る
    // （daemon の起動時の写しを待たない）。
    let project = d.project_id.to_string();
    let threads = store
        .chat_thread_list(&task_core::chat::ChatThreadQuery::default())
        .unwrap();
    let thread = threads
        .items
        .iter()
        .find(|t| t.project_id.as_deref() == Some(project.as_str()))
        .expect("project CoS thread");
    let chat = store
        .chat_message_list(&thread.id, &task_core::chat::ChatMessageQuery::default())
        .unwrap();
    assert!(chat.items.iter().any(|m| m.text.contains("取り込み完了")));
}

/// remote が実在する自己リポジトリ以外は push する（remote が無ければ上の試験のとおり push しない）。
#[test]
fn non_self_repo_with_a_remote_is_pushed_but_still_has_no_release() {
    let (store, dir, d) = merge_queued_delivery();
    register_repo(&store, &d, dir.path());
    let bare = bare_remote();
    git_text(
        dir.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    )
    .unwrap();
    let self_repo = tempfile::tempdir().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(self_repo.path(), &tmp.path().join("releases"));
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    let after = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(after.state, State::Ready);
    assert!(after.release.is_none() && after.prepare_pid.is_none());
    assert!(after.pushed_at.is_some());
    assert_eq!(sha(bare.path(), "refs/heads/main").unwrap(), after.head);
}

pub(super) fn set_repo_auto_integrate(store: &task_core::SqliteStore, d: &Delivery, on: bool) {
    let mut row = store.repo_get(d.repo_id).unwrap().unwrap();
    row.auto_integrate = on;
    assert!(store.repo_update(&row).unwrap());
}

/// `tick`（[`tick_with`]）は task の repo の `auto_integrate`（DB）が有効な配送だけを進める。無効なら取り込まない。
#[test]
fn tick_advances_only_repos_with_auto_integrate() {
    let (store, dir, d) = merge_queued_with(task_core::TaskMode::Production, true);
    record_evidence(&store, dir.path(), &d, &[]);
    register_repo(&store, &d, dir.path());
    let self_repo = tempfile::tempdir().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(self_repo.path(), &tmp.path().join("releases"));
    let before = sha(dir.path(), "refs/heads/main").unwrap();
    set_repo_auto_integrate(&store, &d, false);
    tick_with(
        &store,
        &cfg,
        OffsetDateTime::now_utc(),
        Some(&bundled()),
        PASS_LIMITS,
    )
    .unwrap();
    let off = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(off.state, State::MergeQueued);
    assert_eq!(sha(dir.path(), "refs/heads/main").unwrap(), before);
    set_repo_auto_integrate(&store, &d, true);
    tick_with(
        &store,
        &cfg,
        OffsetDateTime::now_utc(),
        Some(&bundled()),
        PASS_LIMITS,
    )
    .unwrap();
    let on = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(on.state, State::Ready);
    assert_eq!(sha(dir.path(), "refs/heads/main").unwrap(), on.head);
    assert!(on.release.is_none());
}

/// 不変条件: 走行中に repo が無効化されると、次の tick から配送は進まない（判定は毎 tick に DB から読む）。
/// 有効な間に進んだ後で無効にし、`Preparing` の配送が tick で変わらないことで確かめる。
#[test]
fn tick_stops_advancing_after_repo_is_disabled_mid_run() {
    let (store, dir, d) = merge_queued_with(task_core::TaskMode::Production, true);
    record_evidence(&store, dir.path(), &d, &[]);
    register_repo(&store, &d, dir.path());
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(dir.path(), &tmp.path().join("releases"));
    set_repo_auto_integrate(&store, &d, true);
    tick_with(
        &store,
        &cfg,
        OffsetDateTime::now_utc(),
        Some(&bundled()),
        PASS_LIMITS,
    )
    .unwrap();
    let merged = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(merged.state, State::Preparing);
    set_repo_auto_integrate(&store, &d, false);
    tick_with(
        &store,
        &cfg,
        OffsetDateTime::now_utc(),
        Some(&bundled()),
        PASS_LIMITS,
    )
    .unwrap();
    let after = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(after, merged);
}

#[test]
fn advance_pushes_to_origin_right_after_merge_before_release_prep() {
    let (store, dir, d) = merge_queued_delivery();
    let bare = bare_remote();
    git_text(
        dir.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    )
    .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(dir.path(), &tmp.path().join("releases"));
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    let after = store.delivery_get(d.task_id).unwrap().unwrap();
    assert!(after.pushed_at.is_some());
    assert!(after.push_error.is_none());
    assert_eq!(after.state, State::Preparing);
    assert!(after.prepare_pid.is_some());
    assert_eq!(sha(bare.path(), "refs/heads/main").unwrap(), after.head);
}

#[test]
fn push_failure_after_merge_does_not_block_release_prep_and_retries_once() {
    let (store, dir, d) = merge_queued_delivery();
    git_text(
        dir.path(),
        &["remote", "add", "origin", "/no/such/path-phase106-retry"],
    )
    .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(dir.path(), &tmp.path().join("releases"));

    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    let after_merge = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(after_merge.state, State::Preparing, "release準備は進む");
    assert!(after_merge.pushed_at.is_none());
    let first_err = after_merge
        .push_error
        .clone()
        .expect("push は失敗しているはず");
    assert!(!first_err.starts_with(PUSH_RETRIED_PREFIX));

    // 次のtickで1度だけ再試行。
    advance_bundled(&store, &cfg, &after_merge, OffsetDateTime::now_utc()).unwrap();
    let after_retry = store.delivery_get(d.task_id).unwrap().unwrap();
    assert!(after_retry.pushed_at.is_none());
    let retried_err = after_retry
        .push_error
        .clone()
        .expect("再試行後も失敗しているはず");
    assert!(retried_err.starts_with(PUSH_RETRIED_PREFIX));

    // それでも失敗したら以後は触らない: もう一度 advance しても push_error は変わらない。
    advance_bundled(&store, &cfg, &after_retry, OffsetDateTime::now_utc()).unwrap();
    let after_third = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(after_third.push_error, after_retry.push_error);
    assert!(after_third.pushed_at.is_none());
}

#[test]
fn maybe_retry_push_noop_when_push_disabled() {
    let store = task_core::SqliteStore::open_in_memory().unwrap();
    let mut cfg: Config = toml::from_str("").unwrap();
    cfg.selfdeploy.push = false;
    let mut d = record();
    d.release = Some("a".repeat(12));
    d.push_error = Some("boom".into());
    let out = maybe_retry_push(
        &store,
        &cfg,
        &d,
        OffsetDateTime::now_utc(),
        &crate::delivery_writes::DeliveryWrites::default(),
    )
    .unwrap();
    assert_eq!(out, d, "push=falseなら何もしない");
}

/// Preparing → Ready の通知文に、pushの結果を1行足す（成功）。
#[test]
fn ready_notification_reports_successful_push() {
    let (store, mut d) = stored_delivery();
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg: Config = toml::from_str("").unwrap();
    cfg.selfdeploy.releases_dir = tmp.path().join("releases");
    d.head = "c".repeat(40);
    d.release = Some("c".repeat(12));
    d.state = State::Preparing;
    d.pushed_at = Some(OffsetDateTime::now_utc());
    let dir = preparation_dir(&cfg, &d);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("result.json"), r#"{"ok":true}"#).unwrap();
    let rel = cfg
        .selfdeploy
        .releases_dir
        .join(d.release.as_ref().unwrap());
    fs::create_dir_all(&rel).unwrap();
    fs::write(rel.join("gate.json"), r#"{"ok":true}"#).unwrap();
    fs::write(rel.join("verify.json"), r#"{"ok":true}"#).unwrap();
    fs::write(
        rel.join("manifest.json"),
        serde_json::json!({"sha": d.head}).to_string(),
    )
    .unwrap();
    store.delivery_save(None, &d).unwrap();
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    let ready = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(ready.state, State::Ready);
    advance_bundled(&store, &cfg, &ready, OffsetDateTime::now_utc()).unwrap();
    let messages = store.message_list("cos", Some(d.project_id), 20).unwrap();
    assert_eq!(messages.len(), 1);
    assert!(messages[0].text.contains("origin へ push 済み"));
    assert!(messages[0].text.contains(&d.head));
}

/// Preparing → Ready の通知文に、pushの結果を1行足す（失敗。`[retried]` の目印は見せない）。
#[test]
fn ready_notification_reports_push_failure_without_the_retry_marker() {
    let (store, mut d) = stored_delivery();
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg: Config = toml::from_str("").unwrap();
    cfg.selfdeploy.releases_dir = tmp.path().join("releases");
    d.head = "d".repeat(40);
    d.release = Some("d".repeat(12));
    d.state = State::Preparing;
    d.push_error = Some(format!("{PUSH_RETRIED_PREFIX}fatal: repository not found"));
    let dir = preparation_dir(&cfg, &d);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("result.json"), r#"{"ok":true}"#).unwrap();
    let rel = cfg
        .selfdeploy
        .releases_dir
        .join(d.release.as_ref().unwrap());
    fs::create_dir_all(&rel).unwrap();
    fs::write(rel.join("gate.json"), r#"{"ok":true}"#).unwrap();
    fs::write(rel.join("verify.json"), r#"{"ok":true}"#).unwrap();
    fs::write(
        rel.join("manifest.json"),
        serde_json::json!({"sha": d.head}).to_string(),
    )
    .unwrap();
    store.delivery_save(None, &d).unwrap();
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    let ready = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(ready.state, State::Ready);
    advance_bundled(&store, &cfg, &ready, OffsetDateTime::now_utc()).unwrap();
    let messages = store.message_list("cos", Some(d.project_id), 20).unwrap();
    assert_eq!(messages.len(), 1);
    assert!(messages[0].text.contains("push に失敗"));
    assert!(messages[0].text.contains("fatal: repository not found"));
    assert!(!messages[0].text.contains(PUSH_RETRIED_PREFIX));
}
// ---- ADR-0051 Phase 106追記: ここまで ----

// ---- ADR-0118 D4: merge 直前の target 再進行と merge candidate の照合 ----

fn target_advanced_events(store: &task_core::SqliteStore, d: &Delivery) -> Vec<Event> {
    store
        .events_for(d.task_id)
        .unwrap()
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| matches!(e, Event::ReviewTargetAdvanced { .. }))
        .collect()
}

#[test]
fn target_advanced_before_merge_requests_rereview_instead_of_stale_reviewed_sha() {
    let (store, dir, d) = merge_queued_delivery();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(dir.path(), &tmp.path().join("releases"));
    git_text(dir.path(), &["commit", "--allow-empty", "-m", "main moved"]).unwrap();
    let moved = sha(dir.path(), "main").unwrap();

    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();

    // No ff-only merge and no merge_base repair: the stale review simply does not count.
    assert_eq!(sha(dir.path(), "main").unwrap(), moved);
    assert_eq!(sha(dir.path(), "feature").unwrap(), d.head);
    let after = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(after.state, State::Reviewing);
    assert_eq!(after.decision, None);
    assert_eq!(after.merge_candidate_sha, None);
    assert_eq!(after.reviewed_sha, None);
    assert!(after.detail.contains(&moved));
    assert!(store.work_units_for(d.task_id).unwrap().is_empty());
    let task = store.get(d.task_id).unwrap().unwrap();
    assert_eq!(task.status, Status::Reviewing);
    assert_eq!(
        target_advanced_events(&store, &d),
        vec![Event::ReviewTargetAdvanced {
            review_run: d.review_run.clone(),
            repo_id: d.repo_id,
            reviewed_sha: d.head.clone(),
            target_sha: moved,
            attempt: 1,
            discarded: Vec::new(),
        }]
    );
    // While the task is being re-reviewed the delivery waits; nothing is merged or blocked.
    advance_bundled(&store, &cfg, &after, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(store.delivery_get(d.task_id).unwrap().unwrap(), after);
}

#[test]
fn target_advanced_rereview_beyond_limit_still_requests_rereview() {
    use task_core::Trigger;
    let (store, dir, d) = merge_queued_delivery();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(dir.path(), &tmp.path().join("releases"));
    let now = OffsetDateTime::now_utc();
    let mut current = d.clone();
    // Simulates the dispatcher's re-sync/check/review recording the then-current target.
    let reviewed_again = |current: &Delivery| {
        let mut next = current.clone();
        let target = sha(dir.path(), "main").unwrap();
        next.state = State::MergeQueued;
        next.decision = Some(true);
        next.base = target.clone();
        next.target_sha = Some(target);
        next.reviewed_sha = Some(d.head.clone());
        next.merge_candidate_sha = Some(d.head.clone());
        assert!(store.delivery_save(Some(current), &next).unwrap());
        store
            .apply_transition(d.task_id, Trigger::ReviewPass, None)
            .unwrap();
        next
    };
    for attempt in 1..=task_ops::delivery::MAX_TARGET_RESYNCS {
        git_text(dir.path(), &["commit", "--allow-empty", "-m", "main moved"]).unwrap();
        advance_bundled(&store, &cfg, &current, now).unwrap();
        let after = store.delivery_get(d.task_id).unwrap().unwrap();
        assert_eq!(after.state, State::Reviewing, "attempt {attempt}");
        current = reviewed_again(&after);
    }
    // ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse D5: 上限を超えても delivery は Blocked にせず
    // 再レビューへ戻す。上限は dispatcher の review 入口が `ReviewResyncHalted`（受信箱・通知・自動再開）で扱う。
    git_text(
        dir.path(),
        &["commit", "--allow-empty", "-m", "main moved again"],
    )
    .unwrap();
    let moved = sha(dir.path(), "main").unwrap();
    advance_bundled(&store, &cfg, &current, now).unwrap();
    let again = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(again.state, State::Reviewing);
    assert!(!again.detail.starts_with("[needs-human]"));
    assert_eq!(again.merge_candidate_sha, None);
    assert_eq!(sha(dir.path(), "main").unwrap(), moved);
    assert_eq!(
        store.get(d.task_id).unwrap().unwrap().status,
        Status::Reviewing
    );
    let advanced = target_advanced_events(&store, &d);
    assert_eq!(
        advanced.len() as u32,
        task_ops::delivery::MAX_TARGET_RESYNCS + 1
    );
    assert!(matches!(
        advanced.last(),
        Some(Event::ReviewTargetAdvanced { attempt, target_sha, .. })
            if *attempt == task_ops::delivery::MAX_TARGET_RESYNCS + 1 && *target_sha == moved
    ));
    // While the task is re-reviewed the delivery waits; nothing is merged or blocked.
    advance_bundled(&store, &cfg, &again, now).unwrap();
    assert_eq!(store.delivery_get(d.task_id).unwrap().unwrap(), again);
    assert!(store.work_units_for(d.task_id).unwrap().is_empty());
}

#[test]
fn target_advanced_absent_merges_only_the_matching_reviewed_sha_candidate() {
    // A candidate that differs from the reviewed SHA is never fast-forwarded.
    let (store, dir, d) = merge_queued_delivery();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(dir.path(), &tmp.path().join("releases"));
    let mut mismatched = d.clone();
    mismatched.reviewed_sha = Some(d.base.clone());
    assert!(store.delivery_save(Some(&d), &mismatched).unwrap());
    advance_bundled(&store, &cfg, &mismatched, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(sha(dir.path(), "main").unwrap(), d.base);
    assert_eq!(
        store.delivery_get(d.task_id).unwrap().unwrap().state,
        State::Reviewing
    );
    // A branch that moved after review is not the candidate either.
    let (store, dir, d) = merge_queued_delivery();
    let cfg = cfg_for(dir.path(), &tmp.path().join("releases"));
    git_text(dir.path(), &["checkout", "feature"]).unwrap();
    git_text(dir.path(), &["commit", "--allow-empty", "-m", "unreviewed"]).unwrap();
    git_text(dir.path(), &["checkout", "main"]).unwrap();
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(sha(dir.path(), "main").unwrap(), d.base);
    assert_eq!(
        store.delivery_get(d.task_id).unwrap().unwrap().state,
        State::Reviewing
    );
    // Legacy rows without a recorded candidate are not treated as reviewed.
    let (store, dir, d) = merge_queued_delivery();
    let cfg = cfg_for(dir.path(), &tmp.path().join("releases"));
    let mut legacy = d.clone();
    legacy.target_sha = None;
    legacy.reviewed_sha = None;
    legacy.merge_candidate_sha = None;
    assert!(store.delivery_save(Some(&d), &legacy).unwrap());
    advance_bundled(&store, &cfg, &legacy, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(sha(dir.path(), "main").unwrap(), d.base);
    // The matching candidate on an unchanged target is fast-forwarded exactly.
    let (store, dir, d) = merge_queued_delivery();
    let cfg = cfg_for(dir.path(), &tmp.path().join("releases"));
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(sha(dir.path(), "main").unwrap(), d.head);
    let merged = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(merged.state, State::Preparing);
    assert_eq!(merged.merge_candidate_sha.as_deref(), Some(d.head.as_str()));
    assert!(target_advanced_events(&store, &d).is_empty());
    // merge_reviewed itself refuses a candidate that is not the reviewed SHA.
    let (dir, mut d) = repository();
    d.merge_candidate_sha = Some(d.base.clone());
    assert!(merge_reviewed(dir.path(), &d).is_err());
    assert_eq!(sha(dir.path(), "main").unwrap(), d.base);
}

/// ADR-0118 D6 付記: review 前同期が衝突で諦めた行（merge candidate が NULL）で main が分岐していれば、
/// 再レビューを要求せず（無限の rereview にしない）、従来どおり [merge-base] の Blocked（局所修復の対象）に進む。
#[test]
fn pre_review_sync_conflict_unsynced_candidate_goes_to_merge_base_repair() {
    let (store, dir, mut d) = merge_queued_delivery();
    let mut unsynced = d.clone();
    unsynced.target_sha = None;
    unsynced.reviewed_sha = None;
    unsynced.merge_candidate_sha = None;
    assert!(store.delivery_save(Some(&d), &unsynced).unwrap());
    d = unsynced;
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(dir.path(), &tmp.path().join("releases"));
    fs::write(dir.path().join("base"), "main changed").unwrap();
    git_text(dir.path(), &["commit", "-am", "main diverged"]).unwrap();
    let moved = sha(dir.path(), "main").unwrap();
    // review 開始時の base は分岐後の main（衝突した同期と同じ状況）。
    let mut diverged = d.clone();
    diverged.base = moved.clone();
    assert!(store.delivery_save(Some(&d), &diverged).unwrap());

    advance_bundled(&store, &cfg, &diverged, OffsetDateTime::now_utc()).unwrap();

    assert_eq!(sha(dir.path(), "main").unwrap(), moved);
    assert_eq!(sha(dir.path(), "feature").unwrap(), d.head);
    let after = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(after.state, State::Blocked);
    assert!(
        after.detail.starts_with(MERGE_BASE_FAILURE),
        "{}",
        after.detail
    );
    assert_eq!(
        classify_delivery_failure(after.state, &after.detail, None),
        Some(RepairClass::MergeBase)
    );
    assert!(target_advanced_events(&store, &d).is_empty());
    assert_eq!(store.get(d.task_id).unwrap().unwrap().status, Status::Done);
}

/// ADR-0120 付記（fallback の解除）: IntegrationRepair を打ち切った fallback（未同期 HEAD の review、
/// merge candidate なし）から、[merge-base] 局所修復が main を取り込み、再 review の同期で merge candidate を
/// 記録して配送まで進む。途中で自動の再レビュー上限（[needs-human]）に達せず、review の試行回数も使わない。
///
/// review は dispatcher（review_spawn の `task_ops::delivery::begin` と同期・review_verdict の判定記録）が行う。
/// ここではその delivery 行への書き込みを同じ形で再現し、同期するかは fallback の解除規則（打ち切り時の
/// HEAD から動いた、または target が HEAD の祖先）で決める。配送側（check_candidate・make_repair・
/// validate_candidate・merge）は本物を通す。
#[test]
fn integration_repair_fallback_delivers() {
    use task_core::Trigger;
    let (store, dir, d) = merge_queued_delivery();
    let p = dir.path();
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = cfg_for(p, &tmp.path().join("releases"));
    cfg.selfdeploy.delivery.auto_resolve.enabled = false;
    let attempts = store.get(d.task_id).unwrap().unwrap().attempts;
    // main が同じ行を変えて分岐し、review 前同期の衝突を IntegrationRepair が直せずに打ち切った。
    fs::write(p.join("feature"), "main side").unwrap();
    git_text(p, &["add", "feature"]).unwrap();
    git_text(p, &["commit", "-m", "main diverged"]).unwrap();
    let diverged = sha(p, "main").unwrap();
    store
        .append_event(
            d.task_id,
            &Event::IntegrationRepairExhausted {
                work_unit_id: Some("integration-repair-1".into()),
                repo_id: d.repo_id,
                target_sha: diverged.clone(),
                before_sha: d.head.clone(),
                attempt: task_ops::delivery::MAX_INTEGRATION_REPAIRS,
                reason: task_core::IntegrationRepairExhaustReason::PlanIssue,
                rollback_to_sha: None,
                fallback: true,
            },
        )
        .unwrap();
    // dispatcher の review: begin が行を作り直し、fallback が解けていれば同期の結果を候補に記録し、
    // reviewer の合格で MergeQueued にする。
    let review_pass = |old: &Delivery| -> (Delivery, bool) {
        let main = sha(p, "main").unwrap();
        let head = sha(p, "feature").unwrap();
        let released =
            head != d.head || git_text(p, &["merge-base", "--is-ancestor", &main, &head]).is_ok();
        let mut next = old.clone();
        next.state = State::MergeQueued;
        next.decision = Some(true);
        next.base = main.clone();
        next.head = head.clone();
        next.notification = None;
        (next.target_sha, next.reviewed_sha, next.merge_candidate_sha) = if released {
            (Some(main), Some(head.clone()), Some(head))
        } else {
            (None, None, None)
        };
        assert!(store.delivery_save(Some(old), &next).unwrap());
        store
            .apply_transition(d.task_id, Trigger::ReviewPass, None)
            .unwrap();
        (next, released)
    };
    let current = store.delivery_get(d.task_id).unwrap().unwrap();
    store
        .apply_transition(d.task_id, Trigger::Rereview, None)
        .unwrap();
    let (fallback, released) = review_pass(&current);
    assert!(!released);
    assert_eq!(fallback.merge_candidate_sha, None);

    // 候補なし・target が HEAD の祖先でない: 再レビューに戻さず [merge-base] へ。
    advance_bundled(&store, &cfg, &fallback, OffsetDateTime::now_utc()).unwrap();
    let blocked = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(blocked.state, State::Blocked);
    assert!(
        blocked.detail.starts_with(MERGE_BASE_FAILURE),
        "{}",
        blocked.detail
    );
    assert!(target_advanced_events(&store, &d).is_empty());
    assert_eq!(sha(p, "main").unwrap(), diverged);
    // 局所修復（make_repair）を起こす。
    advance_bundled(&store, &cfg, &blocked, OffsetDateTime::now_utc()).unwrap();
    let units = store.work_units_for(d.task_id).unwrap();
    let repair = units
        .iter()
        .find(|u| u.kind == WorkUnitKind::Repair)
        .unwrap()
        .clone();
    assert!(repair.spec.title.starts_with("repair (merge_base):"));
    assert_eq!(repair.status, WorkUnitStatus::Ready);
    assert_eq!(store.get(d.task_id).unwrap().unwrap().status, Status::Ready);

    // 修復 worker が main を merge して衝突を解く（作業ツリーの未追跡物は無い）。
    git_text(p, &["checkout", "feature"]).unwrap();
    assert!(git_text(p, &["merge", "--no-edit", "main"]).is_err());
    fs::write(p.join("feature"), "implemented on main side").unwrap();
    git_text(p, &["add", "feature"]).unwrap();
    git_text(p, &["commit", "--no-edit"]).unwrap();
    let repaired = sha(p, "feature").unwrap();
    git_text(p, &["checkout", "main"]).unwrap();
    let mut done = repair.clone();
    done.status = WorkUnitStatus::Done;
    store
        .work_unit_transition(
            d.task_id,
            done,
            Event::WorkUnitTransitioned {
                work_unit_id: repair.id.clone(),
                key: repair.key.clone(),
                from: WorkUnitStatus::Ready,
                to: WorkUnitStatus::Done,
                reason: "test_repair_completed".into(),
                run_id: None,
            },
        )
        .unwrap();
    for trigger in [Trigger::Dispatch, Trigger::WorkerDone] {
        store.apply_transition(d.task_id, trigger, None).unwrap();
    }
    // 修復後の review: HEAD が打ち切り時から動き、main を祖先に含むので fallback が解けて候補が記録される。
    let blocked = store.delivery_get(d.task_id).unwrap().unwrap();
    let (synced, released) = review_pass(&blocked);
    assert!(released);
    record_evidence(&store, dir.path(), &synced, &[]);
    assert_eq!(
        synced.merge_candidate_sha.as_deref(),
        Some(repaired.as_str())
    );
    assert_eq!(synced.target_sha.as_deref(), Some(diverged.as_str()));
    // Flatten both validation failures so the original assertion checks the full result.
    let validate_candidate = |repo: &Path, delivery: &Delivery| {
        super::validate_candidate(repo, delivery, PASS_LIMITS.read)
            .map_err(|Unknown(why)| why)
            .and_then(|result| result)
    };
    assert!(validate_candidate(p, &synced).is_ok());
    assert_eq!(
        check_candidate(p, &synced, PASS_LIMITS.read).unwrap(),
        Candidate::Fresh,
        "the repaired, synced candidate must not ask for another re-review"
    );
    let script = cfg
        .selfdeploy
        .releases_dir
        .parent()
        .unwrap()
        .join("current/scripts/prepare.sh");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
    // ADR parallel integration D4 付記: この配送の未回答の統合依頼（上限時などに出たもの）は、main が head を
    // 取り込んだ時点で統合済みとして閉じる。
    {
        let request = task_core::integration_request::IntegrationRequest {
            target_branch: synced.default_branch.clone(),
            target_sha: diverged.clone(),
            source_branch: synced.branch.clone(),
            source_sha: repaired.clone(),
            merge_base: None,
            conflict_files: vec!["feature".into()],
            intent: Vec::new(),
            reason: "局所修復の上限".into(),
            recommendation: "最新 SHA を確認する".into(),
            actions: Vec::new(),
            candidate_sha: None,
        };
        assert!(
            store
                .integration_request_record(d.task_id, &request, "delivery")
                .unwrap()
        );
        assert_eq!(open_integration_count(&store, d.task_id), 1);
    }
    advance_bundled(&store, &cfg, &synced, OffsetDateTime::now_utc()).unwrap();
    let delivered = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(delivered.state, State::Preparing, "{}", delivered.detail);
    assert_eq!(sha(p, "main").unwrap(), repaired);
    assert_eq!(
        open_integration_count(&store, d.task_id),
        0,
        "main が取り込んだ後も配送の統合依頼が受信箱に残る"
    );
    assert_eq!(delivered.release.as_deref(), Some(&repaired[..12]));
    // 自動の再レビューの上限に触れず、review の不合格も試行回数の消費も無い。
    assert!(
        (target_advanced_events(&store, &d).len() as u32) < task_ops::delivery::MAX_TARGET_RESYNCS
    );
    assert!(!delivered.detail.starts_with("[needs-human]"));
    let events: Vec<Event> = store
        .events_for(d.task_id)
        .unwrap()
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::Transitioned { reason, .. } if reason == "review_fail"))
    );
    let task = store.get(d.task_id).unwrap().unwrap();
    assert_eq!(task.status, Status::Done);
    assert_eq!(task.attempts, attempts);
}

// ---- ADR 2026-10-02-parallel-integration-auto-resolve D1d・D2・D5: merge_base 系の失敗の自動解消。ここから ----

/// base に `file` を置き、main と feature がそれぞれ `main_text`・`feature_text` で書き換えた repo と、
/// main が進んだので `merge_base` 失敗で止まった配送（承認済み・task は done）。
fn auto_resolve_blocked(
    file: &str,
    base_text: &str,
    main_text: &str,
    feature_text: &str,
) -> (task_core::SqliteStore, tempfile::TempDir, Delivery) {
    let (store, mut d) = stored_delivery();
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    git_text(p, &["init", "-b", "main"]).unwrap();
    git_text(p, &["config", "user.email", "test@example.invalid"]).unwrap();
    git_text(p, &["config", "user.name", "test"]).unwrap();
    let path = p.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, base_text).unwrap();
    git_text(p, &["add", "."]).unwrap();
    git_text(p, &["commit", "-m", "base"]).unwrap();
    d.base = sha(p, "HEAD").unwrap();
    git_text(p, &["checkout", "-b", "feature"]).unwrap();
    fs::write(&path, feature_text).unwrap();
    git_text(p, &["commit", "-am", "feature edit"]).unwrap();
    d.head = sha(p, "HEAD").unwrap();
    git_text(p, &["checkout", "main"]).unwrap();
    fs::write(&path, main_text).unwrap();
    git_text(p, &["commit", "--allow-empty", "-am", "main edit"]).unwrap();
    d.state = State::Blocked;
    d.detail = format!("{MERGE_BASE_FAILURE}対象コミットまたは既定ブランチが変わりました");
    store.delivery_save(None, &d).unwrap();
    (store, dir, d)
}

fn auto_resolve_comments(store: &task_core::SqliteStore, d: &Delivery) -> Vec<String> {
    store
        .comments_for(d.task_id)
        .unwrap()
        .into_iter()
        .map(|c| c.body)
        .filter(|b| b.starts_with("[delivery-auto-resolve"))
        .collect()
}

/// 未回答の統合の依頼（task の両端の head の組ごとに 1 件）の数。
fn open_integration_count(store: &task_core::SqliteStore, task_id: TaskId) -> usize {
    store
        .open_integration_requests()
        .unwrap()
        .iter()
        .filter(|row| row.task_id == task_id)
        .count()
}

/// 未回答の統合の依頼を 1 件だけ読む（ADR parallel integration D4: 通知ではなく追記事象）。
fn open_integration_request(
    store: &task_core::SqliteStore,
    task_id: TaskId,
) -> task_core::integration_request::IntegrationRequest {
    let rows = store.open_integration_requests().unwrap();
    let rows: Vec<_> = rows.iter().filter(|row| row.task_id == task_id).collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    match &rows[0].event {
        task_core::Event::IntegrationRequested { request, .. } => (**request).clone(),
        other => panic!("integration_requested を期待: {other:?}"),
    }
}

/// 統合の依頼の notice が一般通知に載っていないこと。
fn no_integration_notice(store: &task_core::SqliteStore) -> bool {
    store
        .notice_list(&task_core::NoticeQuery::default())
        .unwrap()
        .items
        .iter()
        .all(|n| {
            n.target
                .as_ref()
                .is_none_or(|t| t.kind != "integration_request")
        })
}

fn no_notice(store: &task_core::SqliteStore) -> bool {
    store
        .notice_list(&task_core::NoticeQuery::default())
        .unwrap()
        .items
        .is_empty()
}

#[test]
fn auto_resolve_progress_append_conflict_is_resolved_and_regated() {
    let (store, dir, d) = auto_resolve_blocked(
        "docs/PROGRESS.md",
        "# PROGRESS\n- old\n",
        "# PROGRESS\n- old\n- main entry\n",
        "# PROGRESS\n- old\n- feature entry\n",
    );
    let p = dir.path();
    let main_before = sha(p, "main").unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(p, &tmp.path().join("releases"));
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();

    let requeued = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(requeued.state, State::MergeQueued);
    assert_eq!(requeued.base, main_before);
    assert_ne!(requeued.head, d.head);
    assert_eq!(requeued.release, None);
    // task branch は新しい候補へ早送りされ、main と旧 head の両方を含む。
    assert_eq!(sha(p, "feature").unwrap(), requeued.head);
    git_text(p, &["merge-base", "--is-ancestor", &d.head, &requeued.head]).unwrap();
    git_text(
        p,
        &["merge-base", "--is-ancestor", &main_before, &requeued.head],
    )
    .unwrap();
    assert_eq!(
        git_text(p, &["show", &format!("{}:docs/PROGRESS.md", requeued.head)]).unwrap(),
        "# PROGRESS\n- old\n- main entry\n- feature entry"
    );
    // 本番 checkout は動かさず、scratch の worktree も残さない。
    assert_eq!(sha(p, "HEAD").unwrap(), main_before);
    assert_eq!(
        git_text(p, &["status", "--porcelain"]).unwrap(),
        "",
        "production checkout must stay clean"
    );
    assert_eq!(
        git_text(p, &["worktree", "list", "--porcelain"])
            .unwrap()
            .lines()
            .filter(|l| l.starts_with("worktree "))
            .count(),
        1
    );
    let comments = auto_resolve_comments(&store, &d);
    assert_eq!(comments.len(), 1, "{comments:?}");
    assert!(comments[0].starts_with("[delivery-auto-resolved] docs/PROGRESS.md (Record)"));
    // 依頼も局所修復も作らない。
    assert!(no_notice(&store));
    assert!(store.work_units_for(d.task_id).unwrap().is_empty());
    assert_eq!(store.get(d.task_id).unwrap().unwrap().status, Status::Done);

    // The auto-resolved commit has not been reviewed. Candidate validation sends it
    // through a fresh review before any ff-only delivery.
    advance_bundled(&store, &cfg, &requeued, OffsetDateTime::now_utc()).unwrap();
    let reviewing = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(reviewing.state, State::Reviewing);
    assert_eq!(reviewing.merge_candidate_sha, None);
    assert_eq!(sha(p, "main").unwrap(), main_before);
}

#[test]
fn auto_resolve_code_conflict_requests_integration_and_aborts_merge() {
    let (store, dir, d) = auto_resolve_blocked(
        "src/lib.rs",
        "fn f() -> u32 { 0 }\n",
        "fn f() -> u32 { 1 }\n",
        "fn f() -> u32 { 2 }\n",
    );
    let p = dir.path();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(p, &tmp.path().join("releases"));
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(sha(p, "feature").unwrap(), d.head);
    assert_eq!(git_text(p, &["status", "--porcelain"]).unwrap(), "");
    let comments = auto_resolve_comments(&store, &d);
    assert_eq!(comments.len(), 1, "{comments:?}");
    assert!(comments[0].starts_with("[delivery-auto-resolve-fallback] 人の判断が必要"));
    assert!(store.work_units_for(d.task_id).unwrap().is_empty());
    let still = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(still.state, State::Blocked);
    assert!(still.detail.starts_with("[needs-human] 統合の依頼:"));
    let request = open_integration_request(&store, d.task_id);
    assert!(request.conflict_files.iter().any(|f| f == "src/lib.rs"));
    assert_eq!(request.source_branch, "feature");
    assert_eq!(request.target_branch, "main");
    assert!(no_integration_notice(&store));
    assert_eq!(
        git_text(p, &["worktree", "list", "--porcelain"])
            .unwrap()
            .lines()
            .filter(|l| l.starts_with("worktree "))
            .count(),
        1
    );
    advance_bundled(&store, &cfg, &still, OffsetDateTime::now_utc()).unwrap();
    // 再 tick でも同じ両端の依頼は 1 件のまま。
    assert_eq!(open_integration_count(&store, d.task_id), 1);
    assert!(no_integration_notice(&store));
}

#[test]
fn auto_resolve_stops_at_max_attempts_and_when_disabled() {
    for disabled in [false, true] {
        let (store, dir, d) = auto_resolve_blocked(
            "docs/PROGRESS.md",
            "# PROGRESS\n",
            "# PROGRESS\n- main\n",
            "# PROGRESS\n- feature\n",
        );
        let p = dir.path();
        let tmp = tempfile::tempdir().unwrap();
        let mut cfg = cfg_for(p, &tmp.path().join("releases"));
        cfg.selfdeploy.delivery.auto_resolve.max_attempts = 1;
        cfg.selfdeploy.delivery.auto_resolve.enabled = !disabled;
        if !disabled {
            // 前の試行が 1 回ある（上限 1 に到達）。
            store
                .comment_add(
                    &task_core::TaskComment {
                        id: task_core::CommentId::new(),
                        task_id: d.task_id,
                        author_kind: task_core::CommentAuthorKind::System,
                        author: None,
                        run_id: None,
                        created_at: OffsetDateTime::now_utc(),
                        body: "[delivery-auto-resolve-fallback] 衝突なしの main 追従".into(),
                    },
                    None,
                )
                .unwrap();
        }
        let before = auto_resolve_comments(&store, &d).len();
        advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
        assert_eq!(sha(p, "feature").unwrap(), d.head, "disabled={disabled}");
        assert_eq!(auto_resolve_comments(&store, &d).len(), before);
        assert_eq!(
            store.delivery_get(d.task_id).unwrap().unwrap().state,
            State::Blocked
        );
        if disabled {
            assert!(
                store
                    .work_units_for(d.task_id)
                    .unwrap()
                    .iter()
                    .any(|u| u.spec.title.starts_with("repair (merge_base):"))
            );
        } else {
            assert!(store.work_units_for(d.task_id).unwrap().is_empty());
            assert!(
                store
                    .delivery_get(d.task_id)
                    .unwrap()
                    .unwrap()
                    .detail
                    .starts_with("[needs-human] 統合の依頼:")
            );
            let request = open_integration_request(&store, d.task_id);
            assert!(request.reason.contains("1 回"));
            assert!(no_integration_notice(&store));
        }
    }
}

#[test]
fn auto_resolve_local_repair_limit_requests_integration() {
    let (store, dir, d) = auto_resolve_blocked(
        "src/lib.rs",
        "fn f() -> u32 { 0 }\n",
        "fn f() -> u32 { 1 }\n",
        "fn f() -> u32 { 2 }\n",
    );
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = cfg_for(dir.path(), &tmp.path().join("releases"));
    cfg.selfdeploy.delivery.auto_resolve.enabled = false;
    cfg.execution.max_repairs = 0;
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    let still = store.delivery_get(d.task_id).unwrap().unwrap();
    assert!(still.detail.starts_with("[needs-human] 統合の依頼:"));
    let request = open_integration_request(&store, d.task_id);
    assert!(request.reason.contains("局所修復が上限"));
    assert!(request.reason.contains("全体 0/0 回"));
    assert!(no_integration_notice(&store));
    assert_eq!(open_integration_count(&store, d.task_id), 1);
    assert!(store.work_units_for(d.task_id).unwrap().is_empty());
    assert_eq!(
        git_text(dir.path(), &["status", "--porcelain"]).unwrap(),
        ""
    );
}

#[test]
fn auto_resolve_clean_main_follow_is_counted_and_left_to_the_legacy_path() {
    let (store, dir, d) = auto_resolve_blocked(
        "docs/PROGRESS.md",
        "# PROGRESS\n",
        "# PROGRESS\n",
        "# PROGRESS\n- feature\n",
    );
    let p = dir.path();
    // main の変更は別ファイル（衝突なし）。
    fs::write(p.join("other"), "x").unwrap();
    git_text(p, &["add", "."]).unwrap();
    git_text(p, &["commit", "-m", "other"]).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(p, &tmp.path().join("releases"));
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(sha(p, "feature").unwrap(), d.head);
    let comments = auto_resolve_comments(&store, &d);
    assert_eq!(comments.len(), 1, "{comments:?}");
    assert!(comments[0].contains("衝突なしの main 追従"));
    assert!(no_notice(&store));
}

// ---- ADR 2026-10-21-cargo-lock-regenerate-on-integrate D4: delivery 経路の Cargo.lock 再生成 ----

fn cargo_metadata(dir: &std::path::Path, locked: bool) {
    let mut cmd = std::process::Command::new("cargo");
    cmd.args(["metadata", "--format-version", "1"]);
    if locked {
        cmd.arg("--locked");
    }
    let out = cmd
        .current_dir(dir)
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn cargo_member(dir: &std::path::Path, name: &str, deps: &str) {
    let crate_dir = dir.join("crates").join(name);
    fs::create_dir_all(crate_dir.join("src")).unwrap();
    fs::write(
        crate_dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n{deps}"
        ),
    )
    .unwrap();
    fs::write(crate_dir.join("src/lib.rs"), "").unwrap();
}

/// main と feature がそれぞれ新しい crate（path 依存だけ）を足し、Cargo.lock の同じ位置が衝突して
/// `merge_base` 失敗で止まった配送。`toml_conflict` なら app の Cargo.toml も両側で変わる。
fn cargo_lock_blocked(
    toml_conflict: bool,
) -> (task_core::SqliteStore, tempfile::TempDir, Delivery) {
    let (store, mut d) = stored_delivery();
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    git_text(p, &["init", "-b", "main"]).unwrap();
    git_text(p, &["config", "user.email", "test@example.invalid"]).unwrap();
    git_text(p, &["config", "user.name", "test"]).unwrap();
    fs::write(
        p.join("Cargo.toml"),
        "[workspace]\nresolver = \"2\"\nmembers = [\"crates/*\"]\n",
    )
    .unwrap();
    cargo_member(p, "app", "");
    cargo_metadata(p, false);
    git_text(p, &["add", "."]).unwrap();
    git_text(p, &["commit", "-m", "base"]).unwrap();
    d.base = sha(p, "HEAD").unwrap();
    let side = |name: &str| {
        cargo_member(p, name, "");
        let deps = if toml_conflict {
            format!("{name} = {{ path = \"../{name}\" }}\n")
        } else {
            String::new()
        };
        cargo_member(p, "app", &deps);
        cargo_metadata(p, false);
        git_text(p, &["add", "."]).unwrap();
        git_text(p, &["commit", "-m", name]).unwrap();
    };
    git_text(p, &["checkout", "-b", "feature"]).unwrap();
    side("new_b");
    d.head = sha(p, "HEAD").unwrap();
    git_text(p, &["checkout", "main"]).unwrap();
    side("new_a");
    d.state = State::Blocked;
    d.detail = format!("{MERGE_BASE_FAILURE}対象コミットまたは既定ブランチが変わりました");
    store.delivery_save(None, &d).unwrap();
    (store, dir, d)
}

#[test]
fn auto_resolve_cargo_lock_conflict_is_regenerated_and_regated() {
    let (store, dir, d) = cargo_lock_blocked(false);
    let p = dir.path();
    let main_before = sha(p, "main").unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(p, &tmp.path().join("releases"));
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();

    let requeued = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(
        requeued.state,
        State::MergeQueued,
        "{} {:?}",
        requeued.detail,
        auto_resolve_comments(&store, &d)
    );
    assert_eq!(sha(p, "feature").unwrap(), requeued.head);
    let lock = git_text(p, &["show", &format!("{}:Cargo.lock", requeued.head)]).unwrap();
    assert!(
        lock.contains("\"new_a\"") && lock.contains("\"new_b\""),
        "{lock}"
    );
    let comments = auto_resolve_comments(&store, &d);
    assert_eq!(comments.len(), 1, "{comments:?}");
    assert!(
        comments[0].contains("Cargo.lock (Generated)"),
        "{comments:?}"
    );
    assert!(store.work_units_for(d.task_id).unwrap().is_empty());
    // 再生成した lock は新しい候補の tree で cargo metadata --locked が通る。
    let check = tmp.path().join("check");
    git_text(
        p,
        &[
            "worktree",
            "add",
            "--detach",
            check.to_str().unwrap(),
            &requeued.head,
        ],
    )
    .unwrap();
    cargo_metadata(&check, true);
    git_text(
        p,
        &["worktree", "remove", "--force", check.to_str().unwrap()],
    )
    .unwrap();
    // 確定は既存の検査（再 review）を通ってから。
    advance_bundled(&store, &cfg, &requeued, OffsetDateTime::now_utc()).unwrap();
    let reviewing = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(reviewing.state, State::Reviewing);
    assert_eq!(sha(p, "main").unwrap(), main_before);
}

#[test]
fn auto_resolve_cargo_lock_with_cargo_toml_conflict_requests_integration() {
    let (store, dir, d) = cargo_lock_blocked(true);
    let p = dir.path();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(p, &tmp.path().join("releases"));
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(sha(p, "feature").unwrap(), d.head);
    assert_eq!(git_text(p, &["status", "--porcelain"]).unwrap(), "");
    let still = store.delivery_get(d.task_id).unwrap().unwrap();
    assert_eq!(still.state, State::Blocked);
    let request = open_integration_request(&store, d.task_id);
    assert!(
        request
            .conflict_files
            .iter()
            .any(|f| f == "crates/app/Cargo.toml"),
        "{:?}",
        request.conflict_files
    );
}

#[test]
fn required_definition_absence_is_allowed_but_git_and_parse_failures_are_rejected() {
    let (store, dir, mut d) = merge_queued_without_evidence();
    record_evidence(&store, dir.path(), &d, &[]);
    // The candidate tree has no config; its own empty definition is valid.
    assert_eq!(
        check_required_evidence(&store, dir.path(), &d, Some(&bundled())).unwrap(),
        Ok(())
    );
    let missing = dir.path().join("missing-repository");
    assert!(
        check_required_evidence(&store, &missing, &d, Some(&bundled()))
            .unwrap()
            .is_err()
    );
    let saved = d.head.clone();
    d.head = "not-a-candidate".into();
    assert!(
        check_required_evidence(&store, dir.path(), &d, Some(&bundled()))
            .unwrap()
            .is_err()
    );
    d.head = saved;
    git_text(dir.path(), &["checkout", "feature"]).unwrap();
    fs::create_dir_all(dir.path().join(".config/celeris")).unwrap();
    fs::write(
        dir.path().join(".config/celeris/workspace.toml"),
        "[commands\n",
    )
    .unwrap();
    git_text(dir.path(), &["add", "."]).unwrap();
    git_text(dir.path(), &["commit", "-m", "malformed check definition"]).unwrap();
    d.head = sha(dir.path(), "HEAD").unwrap();
    let error = check_required_evidence(&store, dir.path(), &d, Some(&bundled()))
        .unwrap()
        .unwrap_err();
    assert!(error.contains("invalid required checks"), "{error}");
}

/// ADR 2026-11-05-drain-waits-for-release-prepare: 起動した準備の子は終わるまで数に入り、
/// 終わったら外れる（drain 中の daemon はこの数が 0 になるまで終了しない）。
#[test]
fn prepare_child_counts_as_in_flight_until_it_exits() {
    use std::io::Write;
    let before = prepares_in_flight();
    let mut child = Command::new("sh")
        .args(["-c", "read line"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    track_prepare(child);
    assert_eq!(prepares_in_flight(), before + 1, "生きている準備は数に入る");
    writeln!(stdin, "done").unwrap();
    drop(stdin);
    // 子の終了という出来事を待つ（長い保険つき。ADR-0125）。
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while prepares_in_flight() != before {
        assert!(
            std::time::Instant::now() < deadline,
            "終わった準備が数から外れない"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// task `task_id` の events のうち `seq` が `after` より後の、計画の版（`ExecutionPlanned`）と unit `key` の遷移を、読める形
/// （`planned v<版> <出どころ> [<unit の key>]`・`<key> <from> -> <to> (<理由>)`）で並べる。
fn plan_and_unit_writes_after(
    store: &task_core::SqliteStore,
    task_id: TaskId,
    key: &str,
    after: u64,
) -> Vec<String> {
    store
        .events_for(task_id)
        .unwrap()
        .into_iter()
        .filter(|(seq, _)| *seq > after)
        .filter_map(|(_, e)| match e {
            Event::ExecutionPlanned {
                version,
                origin,
                plan,
                ..
            } => Some(format!(
                "planned v{version} {origin:?} {:?}",
                plan.work_units
                    .iter()
                    .map(|u| u.key.as_str())
                    .collect::<Vec<_>>()
            )),
            Event::WorkUnitTransitioned {
                key: k,
                from,
                to,
                reason,
                ..
            } if k == key => Some(format!("{k} {from:?} -> {to:?} ({reason})")),
            _ => None,
        })
        .collect()
}

fn last_event_seq(store: &task_core::SqliteStore, task_id: TaskId) -> u64 {
    store
        .events_for(task_id)
        .unwrap()
        .last()
        .map(|(s, _)| *s)
        .unwrap_or(0)
}

/// ADR-0079 付記（2026-12-10）3. の表の 4（`delivery_repair_apply`。`delivery::tick` → `advance` → `make_repair`）: 配送の局所修復は、
/// 他の unit の open の決定（`needed_before` がその repair の key）に指された repair WU を、書き込みの transaction の中で
/// `blocked(decision)` にする。
///
/// 守る不変条件: `make_repair` が repair-1 を足す書き込みの commit の直後（tick・dispatch を挟まない）に、repair-1 は `ready` として
/// 記録されず、repair-1 を `ready` で作る計画の版（計画を持たない task では `repair_unit_rows` が main〈done〉と repair-1〈ready〉の
/// 版 v1・出どころ repair を書く。遷移の event は無い）の後に止めの遷移（`from` は `ready`、理由 `decision`）が積まれている。
/// 決定に答えると repair-1 は止めの `from`（`ready`）に戻り、`task_ops::replay` は DB と同じ状態を出す（暗黙の unit main を含め例外なし。
/// ADR-0074 付記〈2026-12-12、暗黙の main〉）。計画を持つ task の形
/// （`pending` → `ready` の遷移）は task-dispatch の `needed_before_hold_review_repair` が同じ `repair_unit_rows` で確かめる。
///
/// 既存の試験で検出できない理由: 配送の局所修復の試験（`technical_failure_is_repaired_once_with_no_cos_review_or_message`・
/// `merge_base_repair_revalidates_and_delivers_only_the_repaired_branch`）は決定の無い task で走り、repair-1 が `ready` に
/// なることを確かめる。task-dispatch の `needed_before_hold_*` は dispatcher の入口だけを通り、`delivery::tick`（`Dispatcher::tick` の
/// 外）の writer を通らない。commit の後に repair-1 を止める経路は無く、`ready` と記録した repair-1 は次の dispatch で起こされる
/// ので、止めが書き込みの commit に含まれることは commit の直後に `blocked(decision)` と止めの遷移が記録されていることで確かめる。
/// ここは `advance`（`make_repair` の呼び出し元。`delivery_repair_apply` を直接呼ばない）の直後に store を読む。
///
/// 決定 w は task（計画を持たない atomic の節点。局所修復が暗黙の unit main と repair-1 を実体化する）の worker が出した形
/// （origin worker、`needed_before: ["repair-1"]`）を event で記録する。待ちの規則は決定を出した unit を問わず
/// `needed_before` の名指しで止める（`task_ops::decision::hold::held_by_decisions`）。一時 dir と in-memory の DB だけで、
/// git の repo・外部ネットワーク・壁時計の比較・sleep に頼らない。
#[test]
fn needed_before_hold_delivery_repair() {
    let (store, mut d) = stored_delivery();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(tmp.path(), &tmp.path().join("releases"));
    d.state = State::Blocked;
    d.detail = "リリース準備に失敗しました。ログ: prepare.log".into();
    d.head = "a".repeat(40);
    d.release = Some("a".repeat(12));
    let rel = cfg
        .selfdeploy
        .releases_dir
        .join(d.release.as_deref().unwrap());
    fs::create_dir_all(&rel).unwrap();
    fs::write(
        rel.join("gate.json"),
        r#"{"ok":false,"failed_step":"cargo-fmt-check"}"#,
    )
    .unwrap();
    fs::write(
        rel.join(".gate-cargo-fmt-check.log"),
        "Diff in src/main.rs:1",
    )
    .unwrap();
    store.delivery_save(None, &d).unwrap();

    let task = store.get(d.task_id).unwrap().unwrap();
    let spec: task_core::decision::DecisionSpec = serde_json::from_value(serde_json::json!({
        "key": "w",
        "question": "question w",
        "options": [{"key": "org-vault", "label": "org vault"}, {"key": "manual", "label": "manual entry"}],
        "recommended": "org-vault",
        "cost_of_reversal": "medium",
        "needed_before": ["repair-1"],
    }))
    .unwrap();
    let request = task_core::decision::request_from_spec(
        &spec,
        task_ops::tree::decision_path(&store, &task).unwrap(),
        task_core::DecisionRaisedBy {
            task_id: d.task_id,
            run_id: None,
            origin: task_core::DecisionOrigin::Worker,
        },
    );
    store
        .append_event(
            d.task_id,
            &Event::DecisionRequested {
                decision: Box::new(request),
            },
        )
        .unwrap();

    let before = last_event_seq(&store, d.task_id);
    advance_bundled(&store, &cfg, &d, OffsetDateTime::now_utc()).unwrap();
    assert!(
        store
            .comments_for(d.task_id)
            .unwrap()
            .iter()
            .any(|c| c.body.contains("repair-1 class=format")),
        "the delivery repair repair-1 is scheduled"
    );
    let writes = plan_and_unit_writes_after(&store, d.task_id, "repair-1", before);
    assert_eq!(
        writes,
        vec![
            r#"planned v1 Repair ["main", "repair-1"]"#.to_string(),
            "repair-1 Ready -> Blocked (decision)".to_string(),
        ],
        "repair-1: the delivery repair writes it ready (the plan of main and repair-1) and the hold follows \
         in the same write (no tick in between)"
    );
    let units = store.work_units_for(d.task_id).unwrap();
    let repair = units.iter().find(|u| u.key == "repair-1").unwrap();
    assert_eq!(
        (repair.status, repair.blocked_reason),
        (
            WorkUnitStatus::Blocked,
            Some(task_core::WorkUnitBlockedReason::Decision)
        ),
        "repair-1 is held right after the delivery repair"
    );

    let w = store
        .decisions_list(Some(d.task_id))
        .unwrap()
        .into_iter()
        .rfind(|r| r.key == "w")
        .unwrap();
    let released_at = last_event_seq(&store, d.task_id);
    let outcome = task_ops::decision::answer(
        &store,
        &w.id,
        Some("manual"),
        None,
        "human",
        OffsetDateTime::now_utc(),
    )
    .unwrap();
    assert_eq!(outcome.resumed, vec!["repair-1".to_string()]);
    assert_eq!(
        plan_and_unit_writes_after(&store, d.task_id, "repair-1", released_at),
        vec![format!(
            "repair-1 Blocked -> Ready ({})",
            task_ops::decision::RESUME_REASON
        )]
    );
    let units = store.work_units_for(d.task_id).unwrap();
    assert_eq!(
        units.iter().find(|u| u.key == "repair-1").unwrap().status,
        WorkUnitStatus::Ready,
        "repair-1 is back to ready after the answer"
    );

    assert_replay_is_clean(&store);
}

/// ADR-0074 付記（2026-12-12）: 計画を持つ task で配送の局所修復（`advance` → `make_repair` → `delivery_repair_apply`）が計画の
/// 版の外に足した repair WU の行を、`task_ops::replay` が events（`RepairScheduled{origin: delivery}` の `unit`）から作り直す。
///
/// 守る不変条件: 計画（v1、unit x は done）を持つ task の配送の局所修復が repair-1 を足した直後と、repair-1 を走らせて done にした
/// 後のどちらでも、replay（task・work unit・run・計画・決定）は DB と一致する（repair-1 の key・kind・状態・依存・`plan_id`・
/// `seq`・spec・`runs` を含む）。
///
/// 既存の試験で検出できない理由: 配送の局所修復の試験（`technical_failure_is_repaired_once_with_no_cos_review_or_message`・
/// `needed_before_hold_delivery_repair`）は計画を持たない task で走る。そこでは `repair_unit_rows` が repair-1 を計画の版 v1
/// （出どころ repair）に書くので、replay は版から repair-1 を作る。計画を持つ task では repair-1 は版の外の行で、配送の局所修復は
/// その spec を運ぶ event を書いていなかった（replay は行を作らず、`presence` の差になる）。
#[test]
fn replay_rebuilds_the_delivery_repair_row_of_a_planned_task() {
    let (store, mut d) = stored_delivery();
    let now = OffsetDateTime::now_utc();
    let x = task_dispatch::review::bare_unit_spec(
        "x".into(),
        WorkUnitKind::Implement,
        "leaf x".into(),
        "implement x".into(),
        None,
    );
    task_ops::execution::adopt_plan(
        &store,
        d.task_id,
        task_core::ExecutionPlanSpec::v1("one unit".into(), vec![x]),
        task_core::PlanOrigin::Fixture,
        None,
        task_core::ExecutionLimits::default(),
        now,
    )
    .unwrap();
    run_unit_to_done(&store, d.task_id, "x");

    let tmp = tempfile::tempdir().unwrap();
    let cfg = cfg_for(tmp.path(), &tmp.path().join("releases"));
    d.state = State::Blocked;
    d.detail = "リリース準備に失敗しました。ログ: prepare.log".into();
    d.head = "a".repeat(40);
    d.release = Some("a".repeat(12));
    let rel = cfg
        .selfdeploy
        .releases_dir
        .join(d.release.as_deref().unwrap());
    fs::create_dir_all(&rel).unwrap();
    fs::write(
        rel.join("gate.json"),
        r#"{"ok":false,"failed_step":"cargo-fmt-check"}"#,
    )
    .unwrap();
    fs::write(
        rel.join(".gate-cargo-fmt-check.log"),
        "Diff in src/main.rs:1",
    )
    .unwrap();
    store.delivery_save(None, &d).unwrap();
    advance_bundled(&store, &cfg, &d, now).unwrap();

    let units = store.work_units_for(d.task_id).unwrap();
    let repair = units
        .iter()
        .find(|u| u.key == "repair-1")
        .expect("the delivery repair repair-1 is scheduled");
    let plan = store.execution_plan_active(d.task_id).unwrap().unwrap();
    assert_eq!(
        (
            repair.kind,
            repair.status,
            repair.plan_id.as_str(),
            plan.version
        ),
        (
            WorkUnitKind::Repair,
            WorkUnitStatus::Ready,
            plan.id.as_str(),
            1
        ),
        "the planned task keeps its plan v1 and repair-1 is a row outside the plan's units"
    );
    assert_replay_is_clean(&store);

    run_unit_to_done(&store, d.task_id, "repair-1");
    assert_replay_is_clean(&store);
}

/// unit `key` を run 無しで今の状態から `running`（`dispatch`）を経て `done` にする（store の dispatch と同じく `runs` を 1 足す。
/// replay は `dispatch` の遷移を run に数える）。
fn run_unit_to_done(store: &task_core::SqliteStore, task_id: TaskId, key: &str) {
    let units = store.work_units_for(task_id).unwrap();
    let u = units.iter().find(|u| u.key == key).unwrap().clone();
    let mut row = u.clone();
    row.status = WorkUnitStatus::Done;
    row.runs += 1;
    let moved = |from, to, reason: &str| Event::WorkUnitTransitioned {
        work_unit_id: u.id.clone(),
        key: u.key.clone(),
        from,
        to,
        reason: reason.to_string(),
        run_id: None,
    };
    store
        .work_units_apply(
            task_id,
            Vec::new(),
            vec![row],
            vec![
                moved(u.status, WorkUnitStatus::Running, "dispatch"),
                moved(WorkUnitStatus::Running, WorkUnitStatus::Done, "done"),
            ],
        )
        .unwrap();
}

/// `task_ops::replay` が DB と同じ状態を出す（task・work unit・run・計画・決定。例外なし）。
fn assert_replay_is_clean(store: &task_core::SqliteStore) {
    let report = task_ops::replay::replay(store).unwrap();
    assert!(report.mismatches.is_empty(), "{:?}", report.mismatches);
    let (wu, runs, plans, _) = task_ops::replay::check_and_apply_execution(store, false).unwrap();
    assert!(wu.is_empty(), "{wu:?}");
    assert!(runs.is_empty(), "{runs:?}");
    assert!(plans.is_empty(), "{plans:?}");
    let (decisions, _) = task_ops::replay::check_and_apply_decisions(store, false).unwrap();
    assert!(decisions.is_empty(), "{decisions:?}");
}

#[path = "health_evidence_tests.rs"]
mod health_evidence;

#[path = "health_enforce_tests.rs"]
mod health_enforce;

// Existing delivery tests run with an active daemon; none closes admission before a pass.
#[test]
fn tick_git_stall_handoff_closed_pass_preserves_delivery_and_git() {
    let (store, dir, d) = merge_queued_delivery();
    let tmp = tempfile::tempdir().expect("tempdir");
    let cfg = cfg_for(dir.path(), &tmp.path().join("releases"));
    let writes = crate::delivery_writes::DeliveryWrites::default();
    writes
        .close_unless_writing()
        .expect("close before draining");
    let before = store.delivery_get(d.task_id).expect("read");
    let events = last_event_seq(&store, d.task_id);
    advance_guarded(
        &store,
        &cfg,
        &d,
        OffsetDateTime::now_utc(),
        Some(&bundled()),
        Pass {
            limits: PASS_LIMITS,
            writes: &writes,
            repo_facts: None,
        },
    )
    .expect("closed pass");
    assert_eq!(store.delivery_get(d.task_id).expect("read"), before);
    assert_eq!(last_event_seq(&store, d.task_id), events);
    assert_eq!(sha(dir.path(), "main").expect("main"), d.base);
    assert!(!preparation_dir(&cfg, &d).exists());
}
