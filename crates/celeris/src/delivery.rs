//! ADR-0051: 部署レビュアーのマージ可否判定 → merge → release/verify。
//! 判断は既存の独立したReviewer run。ここは永続状態を決定的に進めるだけで promote は呼ばない。
use crate::config::Config;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use task_core::required_checks::health;
use task_core::{
    Delivery, DeliveryState as State, Event, Message, MessageId, MessageRole, RepairClass,
    SqliteStore, Status, StoreError, Trigger, WorkUnitKind, WorkUnitStatus,
};
use task_ops::changes::{git, git_with_env};
use time::OffsetDateTime;

/// ADR-0051 Phase 106追記: push の待ち時間。ローカルの merge/rev-parse より長め
/// （ssh 越しの origin を想定。`BatchMode=yes` で対話的な認証には絶対に落ちない）。
const PUSH_TIMEOUT: Duration = Duration::from_secs(120);
/// 1度だけ再試行したがなお失敗した `push_error` の目印。通知文では外して見せる
/// （[`push_error_display`]）。この目印が付いていたら以後は触らない。
const PUSH_RETRIED_PREFIX: &str = "[retried] ";
const MERGE_BASE_FAILURE: &str = "[merge-base] ";
/// 承認 SHA の早送り（`git merge --ff-only`）の待ち時間。差分の全ファイルを作業ツリーに書くので、
/// NFS 上の自己リポジトリで数百ファイルの差分だと 20 秒では足りない（2026-09-30: 406 ファイルの
/// 配送が途中で kill され、`index.lock` と書きかけの作業ツリーが残った）。
const MERGE_TIMEOUT: Duration = Duration::from_secs(600);

/// ADR 2026-11-05-drain-waits-for-release-prepare: この process が起動し、まだ終わっていない
/// release 準備（`prepare.sh`）の数。drain 中の daemon はこれが 0 になるまで終了しない
/// （終了すると systemd が unit の cgroup ごと止め、準備の子が SIGTERM で死ぬ）。
static PREPARES_IN_FLIGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// この process が起動して、まだ終わっていない release 準備の数（drain の判定に足す）。
pub fn prepares_in_flight() -> usize {
    PREPARES_IN_FLIGHT.load(std::sync::atomic::Ordering::SeqCst)
}

/// 起動した準備の子を数え、終わるまで別 thread で待つ（終わったら数から外す）。
fn track_prepare(mut child: std::process::Child) {
    PREPARES_IN_FLIGHT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    std::thread::spawn(move || {
        let _ = child.wait();
        PREPARES_IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    });
}

/// 配送で局所修復できる失敗だけを分類する。gate の他の step は従来の Reopen に残す。
fn classify_delivery_failure(
    state: State,
    detail: &str,
    failed_step: Option<&str>,
) -> Option<RepairClass> {
    if state != State::Blocked {
        return None;
    }
    if detail.starts_with(MERGE_BASE_FAILURE) {
        return Some(RepairClass::MergeBase);
    }
    if detail.starts_with("リリース準備に失敗") && failed_step == Some("cargo-fmt-check") {
        return Some(RepairClass::Format);
    }
    None
}

fn git_text(repo: &Path, args: &[&str]) -> Result<String, String> {
    git_text_within(repo, args, PASS_LIMITS.read)
}
fn git_text_within(repo: &Path, args: &[&str], timeout: Duration) -> Result<String, String> {
    let out = git(repo, args, timeout).ok_or("git を起動できません")?;
    if out.ok {
        Ok(out.stdout.trim().into())
    } else if out.timed_out {
        Err(format!(
            "git {} timed out after {}s (killed)",
            args.join(" "),
            timeout.as_secs()
        ))
    } else {
        Err(out.stderr.chars().take(1000).collect())
    }
}
fn sha(repo: &Path, reference: &str) -> Result<String, String> {
    git_text(repo, &["rev-parse", "--verify", reference])
}

/// ADR 2026-12-13-tick-git-nfs-stall D3: Merging の取得の後の git が打ち切られた・起動できなかったときの
/// Blocked の接頭辞。[`classify_delivery_failure`] は局所修復に回さない（rebase しても打ち切りは直らない）。
const MERGE_TIMEOUT_FAILURE: &str = "[merge-timeout] ";

/// ADR 2026-12-13-tick-git-nfs-stall D3: 配送の pass の git の待ち時間。試験は短い値を引数で渡す
/// （`OnceLock`・env は使わない）。
#[derive(Debug, Clone, Copy)]
struct GitLimits {
    /// Merging の取得の前の読み（`rev-parse`・`merge-base --is-ancestor`）と、取り込み後の照合。
    read: Duration,
    /// 承認 SHA の早送り（`merge --ff-only`）。
    merge: Duration,
}

/// 本番の pass の待ち時間（[`spawn_pass`] が渡す）。
const PASS_LIMITS: GitLimits = GitLimits {
    read: Duration::from_secs(20),
    merge: MERGE_TIMEOUT,
};

/// ADR 2026-12-13-tick-git-nfs-stall D3: 答えが得られなかった git の読み（打ち切り・起動失敗・意味の
/// 定義されていない exit）。行を書かず（Merging にも Blocked にもしない）、events も足さず、log を残して
/// 次の pass に回す。中身は log に出す 1 行（引数と区別）。
#[derive(Debug, PartialEq, Eq)]
struct Unknown(String);

impl Unknown {
    fn of(args: &[&str], timeout: Duration, out: Option<&task_ops::changes::CmdOutput>) -> Self {
        let cmd = args.join(" ");
        Unknown(match out {
            None => format!("git {cmd}: cannot spawn git"),
            Some(o) if o.timed_out => format!(
                "git {cmd}: timed out after {}s (killed)",
                timeout.as_secs_f64()
            ),
            Some(o) => format!(
                "git {cmd}: exit {:?}; stderr: {}",
                o.code,
                o.stderr.trim().chars().take(500).collect::<String>()
            ),
        })
    }
}

/// `merge-base --is-ancestor` の答え（0 成立・1 不成立。不明は [`Unknown`]）。
#[derive(Debug, PartialEq, Eq)]
enum Ancestry {
    Ancestor,
    /// git が「ancestor でない」と定義する exit 1。`stderr` は今の Blocked の detail に入れる。
    NotAncestor {
        stderr: String,
    },
}

/// ADR 2026-12-13-tick-git-nfs-stall D3: `merge-base --is-ancestor` の結果の分け方（配送で唯一の判定）。
/// 打ち切られず exit 0 → 成立、打ち切られず exit 1 → 不成立、それ以外（打ち切り・起動失敗・128 ほか）→ 不明。
/// NFS の I/O error（`fatal: unable to read …`）も 128 で出るので、128 を不成立に数えない。
fn ancestry(
    out: Option<task_ops::changes::CmdOutput>,
    args: &[&str],
    timeout: Duration,
) -> Result<Ancestry, Unknown> {
    match out {
        Some(o) if !o.timed_out && o.code == Some(0) => Ok(Ancestry::Ancestor),
        Some(o) if !o.timed_out && o.code == Some(1) => Ok(Ancestry::NotAncestor {
            stderr: o.stderr.chars().take(1000).collect(),
        }),
        out => Err(Unknown::of(args, timeout, out.as_ref())),
    }
}

/// `ancestor` が `descendant` の祖先（または同じ）かを `timeout` までに読む（[`ancestry`] で分ける）。
fn is_ancestor(
    repo: &Path,
    ancestor: &str,
    descendant: &str,
    timeout: Duration,
) -> Result<Ancestry, Unknown> {
    let args = ["merge-base", "--is-ancestor", ancestor, descendant];
    ancestry(git(repo, &args, timeout), &args, timeout)
}

/// 「不成立」を持たない読み（`rev-parse` ほか）。exit 0 以外は全て不明（`rev-parse` の 128 は「ref が無い」と
/// 「NFS が読めない」を分けられない。ADR 2026-12-13-tick-git-nfs-stall D3）。
fn read_text(repo: &Path, args: &[&str], timeout: Duration) -> Result<String, Unknown> {
    match git(repo, args, timeout) {
        Some(o) if o.ok => Ok(o.stdout.trim().into()),
        out => Err(Unknown::of(args, timeout, out.as_ref())),
    }
}

/// `refs/heads/<branch>` の SHA（[`read_text`]）。
fn read_branch(repo: &Path, branch: &str, timeout: Duration) -> Result<String, Unknown> {
    read_text(
        repo,
        &["rev-parse", "--verify", &format!("refs/heads/{branch}")],
        timeout,
    )
}

fn push_error_display(err: &str) -> &str {
    err.strip_prefix(PUSH_RETRIED_PREFIX).unwrap_or(err)
}

/// stderr の末尾 `max` バイト（文字境界を守る）。
fn tail_bytes(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut start = s.len() - max;
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    s[start..].to_string()
}

/// origin が既にこのブランチと同じかそれより先か（省略できるか）。判定できなければ
/// （リモート追跡ブランチが無い等）省略しない。
fn push_already_up_to_date(repo: &Path, remote: &str, branch: &str) -> bool {
    git_text(
        repo,
        &[
            "rev-list",
            "--count",
            &format!("{remote}/{branch}..{branch}"),
        ],
    )
    .map(|s| s.trim() == "0")
    .unwrap_or(false)
}

/// ADR-0051 Phase 106: `ff_merge` が成功した直後、release.sh を起こす前に呼ぶ純粋な git 呼び出し。
/// 非対話（`git()` が既定で `GIT_TERMINAL_PROMPT=0` を設定。ここでは `GIT_SSH_COMMAND` に
/// `-o BatchMode=yes` を足す）。force push はしない。
fn push_merged(repo: &Path, remote: &str, branch: &str, timeout: Duration) -> Result<(), String> {
    if push_already_up_to_date(repo, remote, branch) {
        return Ok(());
    }
    let ssh_command = match std::env::var("GIT_SSH_COMMAND") {
        Ok(existing) if !existing.trim().is_empty() => format!("{existing} -o BatchMode=yes"),
        _ => "ssh -o BatchMode=yes".to_string(),
    };
    let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
    match git_with_env(
        repo,
        &["push", remote, &refspec],
        &[("GIT_SSH_COMMAND", ssh_command.as_str())],
        timeout,
    ) {
        Some(o) if o.ok => Ok(()),
        Some(o) => Err(tail_bytes(o.stderr.trim(), 500)),
        None => Err("git を起動できません".into()),
    }
}

/// push が失敗して（まだ再試行の目印が付いていなければ）1度だけ再試行する。release の準備を
/// 止めないので、これは `advance` の状態遷移そのものではなく独立した CAS 保存。
fn maybe_retry_push(
    store: &SqliteStore,
    config: &Config,
    old: &Delivery,
    now: OffsetDateTime,
    writes: &crate::delivery_writes::DeliveryWrites,
) -> Result<Delivery, StoreError> {
    if !config.selfdeploy.push || old.pushed_at.is_some() {
        return Ok(old.clone());
    }
    let Some(err) = &old.push_error else {
        return Ok(old.clone());
    };
    if err.starts_with(PUSH_RETRIED_PREFIX) {
        return Ok(old.clone());
    }
    let Some(_writing) = writes.try_enter() else {
        return Ok(old.clone());
    };
    let mut next = old.clone();
    match push_merged(
        &delivery_repo(store, config, old),
        &config.selfdeploy.push_remote,
        &old.default_branch,
        PUSH_TIMEOUT,
    ) {
        Ok(()) => {
            next.pushed_at = Some(now);
            next.push_error = None;
        }
        Err(e) => next.push_error = Some(format!("{PUSH_RETRIED_PREFIX}{e}")),
    }
    Ok(if store.delivery_save(Some(old), &next)? {
        next
    } else {
        old.clone()
    })
}
/// この配送の取り込み先（task の repo 行のローカル path）。行が読めなければ自己リポジトリ。
fn delivery_repo(store: &SqliteStore, config: &Config, d: &Delivery) -> PathBuf {
    store
        .repo_list(d.project_id)
        .ok()
        .and_then(|repos| repos.into_iter().find(|r| r.id == d.repo_id))
        .and_then(|r| match r.location {
            task_core::WorkspaceSpec::Local { path, .. } => Some(path),
            _ => None,
        })
        .unwrap_or_else(|| config.selfdeploy.repo.clone())
}

/// ADR 2026-10-16-project-auto-integrate D3: 取り込み先が自己リポジトリなら release 準備へ進む。
fn is_self_repo(config: &Config, repo: &Path) -> bool {
    match (repo.canonicalize(), config.selfdeploy.repo.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// push は取り込み先に `remote` が実在するときだけ（remote の無い repo は push しない）。
fn has_remote(repo: &Path, remote: &str) -> bool {
    git_text(repo, &["remote"])
        .map(|s| s.lines().any(|l| l.trim() == remote))
        .unwrap_or(false)
}

pub(crate) fn spawn_pass(
    store: std::sync::Arc<SqliteStore>,
    config: Config,
    flight: &std::sync::Arc<crate::single_flight::SingleFlight>,
    writes: std::sync::Arc<crate::delivery_writes::DeliveryWrites>,
) {
    let guard = match flight.try_begin() {
        Ok(guard) => guard,
        Err(running) => {
            if running >= MERGE_TIMEOUT {
                tracing::warn!(
                    running_secs = running.as_secs(),
                    "delivery pass still running"
                );
            } else {
                tracing::debug!(
                    running_secs = running.as_secs(),
                    "delivery pass still running"
                );
            }
            return;
        }
    };
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let bundled = task_dispatch::health_review::gate::bundled_checker().map(|b| &b.id);
        if let Err(error) = tick_guarded(
            &store,
            &config,
            OffsetDateTime::now_utc(),
            bundled,
            Pass {
                limits: PASS_LIMITS,
                writes: &writes,
            },
        ) {
            tracing::warn!(%error, "delivery pass failed");
        }
    });
}

#[derive(Clone, Copy)]
struct Pass<'a> {
    limits: GitLimits,
    writes: &'a crate::delivery_writes::DeliveryWrites,
}

#[cfg(test)]
fn tick_with(
    store: &SqliteStore,
    config: &Config,
    now: OffsetDateTime,
    bundled: Option<&health::CheckerId>,
    limits: GitLimits,
) -> Result<(), StoreError> {
    tick_guarded(
        store,
        config,
        now,
        bundled,
        Pass {
            limits,
            writes: &crate::delivery_writes::DeliveryWrites::default(),
        },
    )
}

/// 配送 pass の本体。`bundled` は同梱の検査器（[`check_required_evidence`] の適用判定に使う）。
/// `limits` は git の待ち時間（本番は [`PASS_LIMITS`]。試験は打ち切りを作る短い値）。
fn tick_guarded(
    store: &SqliteStore,
    config: &Config,
    now: OffsetDateTime,
    bundled: Option<&health::CheckerId>,
    pass: Pass<'_>,
) -> Result<(), StoreError> {
    for delivery in store.delivery_list()? {
        let Some(task) = store.get(delivery.task_id)? else {
            continue;
        };
        // ADR-0079 D6（Phase R1c）: 木の子 task は main に取り込まない（`task_ops::delivery::begin` が行を
        // 作らない。旧い行が残っていても merge / release に進めない保険）。
        if task_core::tree::is_tree_child(&task) {
            continue;
        }
        // ADR 2026-11-14-repo-auto-integrate D1/D3: 自動取り込みは task の repo ごとの属性（DB）。
        if task_ops::delivery::auto_integrates(store, &task)? {
            advance_guarded(store, config, &delivery, now, bundled, pass)?;
        }
    }
    Ok(())
}

/// ADR-0118 D4: merge 直前に、記録した target と検査済みの merge candidate を照合した結果。
#[derive(Debug, PartialEq, Eq)]
enum Candidate {
    Fresh,
    /// 既定ブランチが進んだ、または候補が検査済み SHA と違う。ff を試みず再 sync→再 check→再 review。
    Stale {
        target: String,
        reason: String,
    },
}

/// 読みが答えを得られなければ [`Unknown`]（ADR 2026-12-13-tick-git-nfs-stall D3）。
fn check_candidate(repo: &Path, d: &Delivery, limit: Duration) -> Result<Candidate, Unknown> {
    let target = read_branch(repo, &d.default_branch, limit)?;
    let head = read_branch(repo, &d.branch, limit)?;
    let reason = match (&d.target_sha, &d.reviewed_sha, &d.merge_candidate_sha) {
        (Some(target_sha), Some(reviewed), Some(candidate)) => {
            if target != *target_sha {
                format!(
                    "既定ブランチ {} が検査時の {target_sha} から {target} へ進みました",
                    d.default_branch
                )
            } else if candidate != reviewed || head != *candidate || d.head != *candidate {
                format!(
                    "ブランチ {} の HEAD {head} が検査済みの候補 {candidate}（reviewed {reviewed}）と一致しません",
                    d.branch
                )
            } else {
                return Ok(Candidate::Fresh);
            }
        }
        // 旧行や未同期の行の NULL は「検査済み」とみなさない。
        _ => {
            // ADR-0118 D6 付記: review 前同期を諦めた行（衝突など）で既定ブランチが HEAD の祖先でなければ、
            // 再レビューしても同じ衝突に戻るだけ。従来どおり validate_candidate の [merge-base] 失敗
            // （局所修復）に任せる。不明（打ち切り・128 ほか）は `?` で行を書かずに次の pass へ。
            if let Ancestry::NotAncestor { .. } = is_ancestor(repo, &target, &head, limit)? {
                return Ok(Candidate::Fresh);
            }
            "検査済みの merge candidate が記録されていません".into()
        }
    };
    Ok(Candidate::Stale { target, reason })
}

/// ADR 2026-10-23-required-checks-bound-to-candidate: 候補の HEAD にある必須検査（`workspace.toml` の
/// `[commands] check`。`mode = prototype` は review と同じく空）が、この配送の基底・候補に束縛された
/// 合格の証跡（`RequiredChecksEvaluated`）で満たされているかを照合する。内側の `Err` は再 review の理由。
///
/// ADR 2026-11-08-health-enforcement-loop D1.2・D2.6: 基底（`target_sha`）の事実と引数の同梱の検査器 `bundled`
/// で適用判定（[`health::applicability`]）を呼ぶ。`Applies` なら health の項目の証跡（候補の tree・検査器の版・
/// Pass）を必須にし、`NotApplicable` なら要らない。`Unavailable` は再 review の理由にする（合格にしない）。
/// 案件・repo 名・`self_improve`・selfdeploy・task の mode では分岐しない（`mode = prototype` が外すのは
/// `workspace.toml` の必須検査だけ）。
fn check_required_evidence(
    store: &SqliteStore,
    repo: &Path,
    d: &Delivery,
    bundled: Option<&health::CheckerId>,
) -> Result<Result<(), String>, StoreError> {
    let (Some(target), Some(reviewed)) = (&d.target_sha, &d.reviewed_sha) else {
        return Ok(Err("検査済みの基底・候補が記録されていません".into()));
    };
    let prototype = store
        .get(d.task_id)?
        .is_some_and(|t| t.mode == task_core::TaskMode::Prototype);
    let required = if prototype {
        Vec::new()
    } else {
        match task_core::required_checks::candidate_required_checks(&d.head, |args| {
            git_text(repo, args)
        }) {
            Ok(required) => required,
            Err(reason) => return Ok(Err(reason)),
        }
    };
    // 配送の行は Celeris が手元で統合する作業ツリーだけにある（remote workspace は配送しない。ADR-0079 D5）。
    let facts = health::repo_facts(true, target, bundled, |args| git_text(repo, args));
    let checker = match health::applicability(&facts) {
        health::HealthApplicability::Applies { checker } => Some(checker),
        health::HealthApplicability::NotApplicable { .. } => None,
        health::HealthApplicability::Unavailable { reason } => {
            return Ok(Err(format!(
                "基底 {target} の repo health を評価できません（{reason}）"
            )));
        }
    };
    let reviewed_tree = match &checker {
        Some(_) => match git_text(repo, &["rev-parse", &format!("{reviewed}^{{tree}}")]) {
            Ok(tree) => tree,
            Err(e) => return Ok(Err(format!("候補 {reviewed} の tree を読めません: {e}"))),
        },
        None => String::new(),
    };
    let requirement = match &checker {
        Some(checker) => task_core::required_checks::HealthRequirement::Applies {
            checker,
            reviewed_tree: &reviewed_tree,
        },
        None => task_core::required_checks::HealthRequirement::NotRequired,
    };
    let events: Vec<Event> = store
        .events_for(d.task_id)?
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    Ok(task_core::required_checks::verify_required_checks(
        &events,
        d.repo_id,
        target,
        reviewed,
        &required,
        requirement,
    )
    .and_then(|()| health_evaluated_target(&events, d.repo_id, target, reviewed)))
}

/// ADR 2026-11-08-health-enforcement-loop D2.6: `(repo, target, reviewed)` に束縛された最新の証跡（
/// `verify_required_checks` が照合したもの）の health の項目は、証跡自身の `base_sha` でも基底 `target` を評価して
/// いなければならない。event の `target_sha` だけが合い、health が別の基底を評価した証跡は再 review の理由にする。
fn health_evaluated_target(
    events: &[Event],
    repo: task_core::RepoId,
    target: &str,
    reviewed: &str,
) -> Result<(), String> {
    let bound = events.iter().rev().find_map(|e| match e {
        Event::RequiredChecksEvaluated {
            repo_id,
            target_sha,
            reviewed_sha,
            results,
            ..
        } if *repo_id == repo && target_sha == target && reviewed_sha == reviewed => Some(results),
        _ => None,
    });
    match bound
        .into_iter()
        .flatten()
        .filter_map(|r| r.health.as_deref())
        .find(|h| h.base_sha != target)
    {
        Some(h) => Err(format!(
            "health の証跡の基底 {} が束縛の基底 {target} と一致しません",
            h.base_sha
        )),
        None => Ok(()),
    }
}

/// ADR-0118 D4: stale な合格を取り込まず、task を再レビュー（同期→checks→reviewer）へ戻す。
/// ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse D5: 回数の上限（[`task_ops::delivery::MAX_TARGET_RESYNCS`]）
/// はここでは見ない。dispatcher の review 入口が `ReviewResyncHalted`（受信箱・通知・自動再開）で扱う。
/// stale はコードの不合格ではないので review の試行回数・ReviewRepair・配送の局所修復に数えない。
fn request_rereview(
    store: &SqliteStore,
    old: &Delivery,
    target: &str,
    reason: &str,
) -> Result<(), StoreError> {
    let events: Vec<Event> = store
        .events_for(old.task_id)?
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    let restale = task_ops::delivery::target_restale_count(&events, old.repo_id);
    let reviewed = old.reviewed_sha.clone().unwrap_or_default();
    let advanced = Event::ReviewTargetAdvanced {
        review_run: old.review_run.clone(),
        repo_id: old.repo_id,
        reviewed_sha: reviewed.clone(),
        target_sha: target.into(),
        attempt: restale + 1,
    };
    let mut d = old.clone();
    d.decision = None;
    d.target_sha = None;
    d.reviewed_sha = None;
    d.merge_candidate_sha = None;
    d.state = State::Reviewing;
    d.detail = format!(
        "target 再進行: {reason}。最新の {} へ再同期し、検査とレビューをやり直します",
        old.default_branch
    );
    if !store.delivery_save(Some(old), &d)? {
        return Ok(());
    }
    // 遷移と再進行の記録は同じ transaction（`target_restale_count` が自動の再開を見分ける）。
    if let Err(e) =
        store.apply_transition_with_events(old.task_id, Trigger::Rereview, vec![advanced.clone()])
    {
        let mut blocked = d.clone();
        blocked.state = State::Blocked;
        blocked.detail =
            format!("[needs-human] target 再進行後の再レビューを開始できません: {reason}: {e}");
        if store.delivery_save(Some(&d), &blocked)? {
            store.append_event(old.task_id, &advanced)?;
        }
    }
    Ok(())
}

/// ADR-0118 D4・ADR 2026-12-13-tick-git-nfs-stall D3: Merging の取得の**前**に行う、取り込み対象と既定ブランチの照合。
/// 取得の後には照合を残さない（取得の後の git は [`ff_merge`] の早送りと直後の照合だけ）。
/// 内側の `Err` は 0・1 の答えで決まった不合格の理由（今と同じ文。呼び出し側が `[merge-base]` の Blocked にする）、
/// 外側の `Err` は答えが得られなかった読み（行を書かず次の pass へ）。
fn validate_candidate(
    repo: &Path,
    d: &Delivery,
    limit: Duration,
) -> Result<Result<(), String>, Unknown> {
    let base_in_head = || -> Result<Result<(), String>, Unknown> {
        Ok(match is_ancestor(repo, &d.base, &d.head, limit)? {
            Ancestry::Ancestor => Ok(()),
            Ancestry::NotAncestor { stderr } => Err(format!(
                "git merge-base --is-ancestor {} {} failed; stderr: {stderr}",
                d.base, d.head
            )),
        })
    };
    // ADR-0118 D6 付記: 同期を諦めた（候補の無い）行は、まず従来の merge-base の照合で理由を出す。
    if d.merge_candidate_sha.is_none()
        && let Err(detail) = base_in_head()?
    {
        return Ok(Err(detail));
    }
    // ADR-0118 D4: 取り込むのは reviewer と checks が見た merge candidate だけ。
    if d.merge_candidate_sha.as_deref() != Some(d.head.as_str())
        || d.reviewed_sha.as_deref() != Some(d.head.as_str())
    {
        return Ok(Err(
            "検査済みの merge candidate と取り込み対象が一致しません。再レビューが必要です".into(),
        ));
    }
    let target = read_branch(repo, &d.default_branch, limit)?;
    if read_branch(repo, &d.branch, limit)? != d.head
        || target != d.base
        || d.target_sha.as_deref() != Some(target.as_str())
    {
        return Ok(Err(
            "対象コミットまたは既定ブランチが変わりました。更新して再レビューが必要です".into(),
        ));
    }
    if let Err(detail) = base_in_head()? {
        return Ok(Err(detail));
    }
    // 早送りは checkout 中の既定ブランチにだけ行う（detached の `HEAD` も不一致）。
    if read_text(repo, &["rev-parse", "--abbrev-ref", "HEAD"], limit)? != d.default_branch {
        return Ok(Err(
            "自己リポジトリが既定ブランチをチェックアウトしていません".into(),
        ));
    }
    Ok(Ok(()))
}

/// 承認した SHA だけを早送り。git 自身が無関係な未コミット変更を保持する。Merging の取得の後に呼ぶ
/// （照合は取得の前の [`validate_candidate`]）。`Err` は Blocked の detail（接頭辞を含む）。
///
/// ADR 2026-12-13-tick-git-nfs-stall D3: 早送りが打ち切られた・起動できなかったときと、取り込み後の照合
/// （`rev-parse HEAD`）が打ち切られた・起動できなかったときは `[merge-timeout]`（局所修復に回さない）。
/// git が exit 0 以外で返ったとき（ff できない・index.lock・SHA の不一致）は今と同じ `[merge-base]`。
fn ff_merge(repo: &Path, d: &Delivery, limits: GitLimits) -> Result<(), String> {
    // `--no-progress`: 進捗行（"Updating files: ..."）が stderr を埋めて本当の失敗理由を隠すのを防ぐ。
    let merge = [
        "-c",
        "core.hooksPath=/dev/null",
        "merge",
        "--ff-only",
        "--no-autostash",
        "--no-progress",
        &d.head,
    ];
    match git(repo, &merge, limits.merge) {
        Some(o) if o.ok => {}
        Some(o) if !o.timed_out => {
            return Err(format!(
                "{MERGE_BASE_FAILURE}{}",
                o.stderr.chars().take(1000).collect::<String>()
            ));
        }
        out => {
            let Unknown(why) = Unknown::of(&merge, limits.merge, out.as_ref());
            return Err(format!("{MERGE_TIMEOUT_FAILURE}{why}"));
        }
    }
    let verify = ["rev-parse", "--verify", "HEAD"];
    match git(repo, &verify, limits.read) {
        Some(o) if o.ok && o.stdout.trim() == d.head => Ok(()),
        Some(o) if o.ok => Err(format!("{MERGE_BASE_FAILURE}取り込み後のSHAが一致しません")),
        Some(o) if !o.timed_out => Err(format!(
            "{MERGE_BASE_FAILURE}{}",
            o.stderr.chars().take(1000).collect::<String>()
        )),
        out => {
            let Unknown(why) = Unknown::of(&verify, limits.read, out.as_ref());
            Err(format!(
                "{MERGE_TIMEOUT_FAILURE}merge は返ったが照合できていません（{why}）。`git -C {} rev-parse HEAD` が {} なら人が再レビューを起こしてください",
                repo.display(),
                d.head
            ))
        }
    }
}

fn make_repair(
    store: &SqliteStore,
    config: &Config,
    d: &Delivery,
    class: RepairClass,
    now: OffsetDateTime,
) -> Result<Option<String>, StoreError> {
    let units = store.work_units_for(d.task_id)?;
    let repairs: Vec<_> = units
        .iter()
        .filter(|u| u.kind == WorkUnitKind::Repair)
        .collect();
    let same_class = repairs
        .iter()
        .filter(|u| {
            u.spec
                .title
                .starts_with(&format!("repair ({}):", class.bucket()))
        })
        .count();
    if repairs.len() as u32 >= config.execution.max_repairs
        || same_class as u32 >= config.execution.max_repairs_per_class
    {
        return Ok(None);
    }
    let repo = delivery_repo(store, config, d);
    let branch_head =
        sha(&repo, &format!("refs/heads/{}", d.branch)).unwrap_or_else(|_| d.head.clone());
    let main_head =
        sha(&repo, &format!("refs/heads/{}", d.default_branch)).unwrap_or_else(|_| d.base.clone());
    let output = if class == RepairClass::Format {
        let log = config
            .selfdeploy
            .releases_dir
            .join(d.release.as_deref().unwrap_or(""))
            .join(".gate-cargo-fmt-check.log");
        std::fs::read_to_string(log)
            .map(|s| tail_bytes(&s, 4000))
            .unwrap_or_default()
    } else {
        tail_bytes(&d.detail, 4000)
    };
    let details = vec![
        format!("対象ブランチ {}: {}", d.branch, branch_head),
        format!("既定ブランチ {}: {}", d.default_branch, main_head),
        format!("失敗した検査の出力:\n{output}"),
    ];
    let n = repairs.len() + 1;
    let key = format!("repair-{n}");
    let spec = task_dispatch::review::bare_unit_spec(
        key.clone(),
        WorkUnitKind::Repair,
        format!("repair ({}): 配送の局所修復", class.bucket()),
        task_core::build_repair_objective(class, &details, "配送", "", None, None),
        Some(class.budget()),
    );
    let stamp = now
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|e| StoreError::Invalid(e.to_string()))?;
    let task = store
        .get(d.task_id)?
        .ok_or_else(|| StoreError::Invalid("task missing".into()))?;
    let (new_plan, rows, event) = task_dispatch::review::repair_unit_rows(
        store.execution_plan_active(d.task_id)?,
        &task,
        &units,
        spec,
        (
            "delivery_repair",
            "delivery repair: 暗黙の WorkUnit を実体化",
        ),
        &stamp,
    );
    // ADR-0074 D6.2・付記（2026-12-12）: repair WU を起こしたこと（class・origin）と、版の外に足す行（`unit`。replay が行を作る）を
    // 行と同じ書き込みに残す。
    let repair = rows
        .last()
        .ok_or_else(|| StoreError::Invalid("delivery repair: no repair work unit row".into()))?;
    let origin = task_core::execution::RepairOrigin::Delivery;
    let scheduled = Event::repair_scheduled(repair, class.bucket(), origin);
    let judge = &task_ops::decision::hold::judge_hold;
    store.delivery_repair_apply(d.task_id, vec![event, scheduled], new_plan, rows, judge)?;
    Ok(Some(key))
}

/// ADR 2026-12-13-tick-git-nfs-stall D3: MergeQueued の行に対する照合の結論（読みは全て Merging の取得の前）。
#[derive(Debug, PartialEq, Eq)]
enum Claim {
    /// 全て成立。Merging を取得して早送りする。
    Merge,
    /// ADR-0118 D4: target 再進行・候補の不一致・必須検査の証跡の不足。ff を試みず再 review へ戻す。
    Rereview { target: String, reason: String },
    /// 0・1 の答えで決まった不合格。今と同じ detail で `[merge-base]` の Blocked（局所修復の対象）にする。
    Block(String),
    /// 答えが得られなかった読み。行を書かず（Merging にも Blocked にもしない）次の pass へ回す。
    Unknown(Unknown),
}

/// ADR-0118 D4: ff を試みる前の照合。target 再進行・候補の不一致は ff-only を試みずに再レビューへ戻す。
/// ADR 2026-12-13-tick-git-nfs-stall D3: 取り込み対象と既定ブランチの照合（[`validate_candidate`]）もここで行い、
/// Merging の取得の後に照合を残さない。読みが答えを得られなければ [`Claim::Unknown`]。
fn claim(
    store: &SqliteStore,
    repo: &Path,
    old: &Delivery,
    bundled: Option<&health::CheckerId>,
    limit: Duration,
) -> Result<Claim, StoreError> {
    match check_candidate(repo, old, limit) {
        Err(unknown) => return Ok(Claim::Unknown(unknown)),
        Ok(Candidate::Stale { target, reason }) => return Ok(Claim::Rereview { target, reason }),
        // ADR 2026-10-23-required-checks-bound-to-candidate: 検査済みの候補でも、必須検査の証跡が
        // 現在の基底・候補に束縛されていなければ ff を試みず再 review（再実行は同じ束縛の合格を再利用）。
        Ok(Candidate::Fresh) if old.merge_candidate_sha.is_some() => {
            if let Err(reason) = check_required_evidence(store, repo, old, bundled)? {
                let target =
                    sha(repo, &format!("refs/heads/{}", old.default_branch)).unwrap_or_default();
                return Ok(Claim::Rereview { target, reason });
            }
        }
        Ok(Candidate::Fresh) => {}
    }
    Ok(match validate_candidate(repo, old, limit) {
        Ok(Ok(())) => Claim::Merge,
        Ok(Err(detail)) => Claim::Block(detail),
        Err(unknown) => Claim::Unknown(unknown),
    })
}

/// MergeQueued の行を 1 段進める（[`advance`] の一部。task の done と作業ツリーの確認は済んでいる）。
/// ADR 2026-12-13-tick-git-nfs-stall D3: 読みは全て [`claim`]（Merging の取得の前）。取得の後は早送り・取り込みの記録・push・
/// release 準備の起動だけ。
fn advance_merge_queued(
    store: &SqliteStore,
    config: &Config,
    old: &Delivery,
    repo: &Path,
    now: OffsetDateTime,
    bundled: Option<&health::CheckerId>,
    pass: Pass<'_>,
) -> Result<(), StoreError> {
    let mut d = old.clone();
    let self_repo = is_self_repo(config, repo);
    let claim = claim(store, repo, old, bundled, pass.limits.read)?;
    let Some(_writing) = pass.writes.try_enter() else {
        return Ok(());
    };
    match claim {
        Claim::Merge => {}
        Claim::Rereview { target, reason } => {
            return request_rereview(store, old, &target, &reason);
        }
        // 取得の前で不成立が決まった: 今の Merging→Blocked と同じ detail を MergeQueued→Blocked で書く。
        Claim::Block(detail) => {
            d.state = State::Blocked;
            d.detail = format!("{MERGE_BASE_FAILURE}{detail}");
            store.delivery_save(Some(old), &d)?;
            return Ok(());
        }
        // ADR 2026-12-13-tick-git-nfs-stall D3: 答えが無い。行も events も書かず次の pass へ。
        Claim::Unknown(Unknown(why)) => {
            tracing::warn!(
                task_id = %old.task_id,
                repo = %repo.display(),
                reason = %why,
                "delivery: git read gave no answer; row left as merge_queued for the next pass"
            );
            return Ok(());
        }
    }
    d.state = State::Merging;
    if !store.delivery_save(Some(old), &d)? {
        return Ok(());
    }
    let claimed = d.clone();
    match ff_merge(repo, &d, pass.limits) {
        Ok(()) => {
            // ADR parallel integration D4 付記: main が head を含んだので、この配送の未回答の統合依頼は
            // 統合済み。受信箱から消す（回答の記録だけで、配送の再試行は起こさない）。
            store.integration_requests_close(
                d.task_id,
                task_core::integration_request::DELIVERY_ORIGIN,
                task_core::integration_request::INTEGRATED_ANSWER,
                Some(&format!(
                    "統合済み: {} が {} を取り込んだ",
                    d.default_branch, d.head
                )),
                task_core::DAEMON_ACTOR,
            )?;
            if self_repo {
                d.state = State::Preparing;
                d.release = Some(d.head[..12].into());
                d.detail =
                    "部署内レビュー合格・マージ済み。ビルドとリリース検証を実行中です".into();
            } else {
                // ADR 2026-10-16-project-auto-integrate D3: 自己リポジトリ以外は取り込みで止める
                // （release 準備・promote には進まない）。
                d.state = State::Ready;
                d.detail = format!(
                    "部署内レビュー合格・{} へ取り込み済み（release なし）",
                    d.default_branch
                );
            }
            // ADR-0051 Phase 106: release.sh（start_prepare）を起こす前にoriginへpush。
            // 失敗してもrelease準備は止めない（下のstart_prepareはこの結果を待たない）。
            if config.selfdeploy.push && has_remote(repo, &config.selfdeploy.push_remote) {
                match push_merged(
                    repo,
                    &config.selfdeploy.push_remote,
                    &d.default_branch,
                    PUSH_TIMEOUT,
                ) {
                    Ok(()) => d.pushed_at = Some(now),
                    Err(e) => d.push_error = Some(e),
                }
            }
        }
        Err(detail) => {
            d.state = State::Blocked;
            d.detail = detail;
        }
    }
    if !store.delivery_save(Some(&claimed), &d)? {
        return Ok(());
    }
    if matches!(d.state, State::Preparing | State::Ready) {
        let mut integration = task_core::TaskIntegration::new(
            d.task_id,
            Some(d.repo_id),
            &d.repo,
            task_core::IntegrationMethod::Merge,
            task_core::IntegrationState::Done,
            now,
        )
        .with_detail(format!(
            "部署のレビュアーの承認により {} を取り込み。worktreeとブランチは証跡として保持",
            d.head
        ));
        integration.merged_at = Some(now);
        store.integration_put(&integration)?;
        // 2026-11-05 付記 D6: 取り込みの事実は merge をした場所が書く（sweep の 300 秒周期を待たない）。
        // project controller は IntegrationMerged が出るまで root を取り込み済みと数えない。
        store.task_integration_upsert(&task_core::TaskRepoIntegrationState {
            task_id: d.task_id,
            repo_id: d.repo_id,
            branch: d.branch.clone(),
            head_sha: d.head.clone(),
            state: task_core::TaskRepoIntegrationStatus::Integrated,
            reason: None,
            actor: task_core::DAEMON_ACTOR.to_owned(),
            checked_at: now,
            updated_at: now,
        })?;
        if d.state == State::Preparing {
            start_prepare(store, config, &d)?;
        }
    }
    Ok(())
}

/// `bundled` は同梱の検査器（pass が読んで渡す。[`check_required_evidence`] の適用判定に使う）。
#[cfg(test)]
fn advance(
    store: &SqliteStore,
    config: &Config,
    old: &Delivery,
    now: OffsetDateTime,
    bundled: Option<&health::CheckerId>,
    limits: GitLimits,
) -> Result<(), StoreError> {
    advance_guarded(
        store,
        config,
        old,
        now,
        bundled,
        Pass {
            limits,
            writes: &crate::delivery_writes::DeliveryWrites::default(),
        },
    )
}

fn advance_guarded(
    store: &SqliteStore,
    config: &Config,
    old: &Delivery,
    now: OffsetDateTime,
    bundled: Option<&health::CheckerId>,
    pass: Pass<'_>,
) -> Result<(), StoreError> {
    // ADR-0051 Phase 106追記: mergeが既に済んでいてpushが未成功・未再試行なら、状態遷移とは独立に
    // 1度だけ再試行する（`old` を最新の永続状態に差し替えてから通常の遷移へ進む）。
    let retried = maybe_retry_push(store, config, old, now, pass.writes)?;
    let old = &retried;
    let mut d = old.clone();
    let repo_buf = delivery_repo(store, config, old);
    let repo = &repo_buf;
    if old.state == State::MergeQueued {
        if !store
            .get(old.task_id)?
            .is_some_and(|t| t.status == Status::Done)
        {
            // 委譲した子や集約待ちを含め、元の仕事のdoneを待つ。
            return Ok(());
        }
        if let Some(marker) = task_ops::workspace::read_marker(
            &config.workspace_roots().task_dir(store, &old.task_id)?,
        ) && marker
            .repos
            .iter()
            .any(|r| task_ops::changes::is_dirty(Path::new(&r.dir)) != Some(false))
        {
            d.state = State::Blocked;
            d.detail = format!(
                "{MERGE_BASE_FAILURE}実装の作業ツリーに未コミットの変更があります。コミット後に再レビューしてください"
            );
            let Some(_writing) = pass.writes.try_enter() else {
                return Ok(());
            };
            store.delivery_save(Some(old), &d)?;
            return Ok(());
        }
    }
    match old.state {
        State::Reviewing => {
            let Some(_writing) = pass.writes.try_enter() else {
                return Ok(());
            };
            if store
                .get(old.task_id)?
                .is_some_and(|t| t.status.is_terminal())
            {
                d.state = State::Blocked;
                d.detail = "レビュアーのマージ判定が記録されず終了しました。部署内で実行結果を確認してください".into();
                store.delivery_save(Some(old), &d)?;
            }
        }
        State::MergeQueued => {
            advance_merge_queued(store, config, old, repo, now, bundled, pass)?;
        }
        State::Merging => {
            let Some(_writing) = pass.writes.try_enter() else {
                return Ok(());
            };
            // 再起動を跨いだ外部操作は自動で再実行しない。
            d.state = State::Blocked;
            d.detail = "取り込み処理が中断しました。gitと承認SHAの照合が必要です".into();
            store.delivery_save(Some(old), &d)?;
        }
        State::Preparing => {
            let dir = preparation_dir(config, old);
            if let Some(result) = read_json(&dir.join("result.json")) {
                let rel = config
                    .selfdeploy
                    .releases_dir
                    .join(old.release.as_deref().unwrap_or(""));
                let verified = read_json(&rel.join("verify.json")).is_some_and(|v| v["ok"] == true);
                let built = read_json(&rel.join("gate.json")).is_some_and(|v| v["ok"] == true);
                let same = read_json(&rel.join("manifest.json"))
                    .is_some_and(|v| v["sha"].as_str() == Some(&old.head));
                if result["ok"] == true && built && verified && same {
                    d.state = State::Ready;
                    d.detail = "部署内レビュー、マージ、ビルド、検証が完了しました。リリース画面のデプロイ操作を待っています（本番は未変更）".into();
                } else {
                    d.state = State::Blocked;
                    d.detail = format!(
                        "リリース準備に失敗しました。ログ: {}",
                        dir.join("prepare.log").display()
                    );
                }
                let Some(_writing) = pass.writes.try_enter() else {
                    return Ok(());
                };
                store.delivery_save(Some(old), &d)?;
            } else if !old.prepare_pid.is_some_and(crate::instance::pid_alive) {
                d.state = State::Blocked;
                d.detail = format!(
                    "リリース準備が中断しました。ログ: {}",
                    dir.join("prepare.log").display()
                );
                let Some(_writing) = pass.writes.try_enter() else {
                    return Ok(());
                };
                store.delivery_save(Some(old), &d)?;
            }
        }
        State::Ready | State::Blocked => {
            close_promoted_prepare_failure(store, config, old, repo, now, pass.writes)?;
            if old.notification.is_some() {
                return Ok(());
            }
            // repair WU とそのレビューが終わったら、新しい ref で配送を再検証する。
            let latest_repair = store
                .work_units_for(old.task_id)?
                .into_iter()
                .filter(|u| u.kind == WorkUnitKind::Repair)
                .max_by_key(|u| u.seq);
            let repaired_and_not_requeued = latest_repair
                .as_ref()
                .is_some_and(|u| u.status == WorkUnitStatus::Done)
                && !store.comments_for(old.task_id)?.iter().any(|c| {
                    latest_repair
                        .as_ref()
                        .is_some_and(|u| c.body == format!("[delivery-repair-requeued] {}", u.key))
                });
            if old.state == State::Blocked
                && old.decision == Some(true)
                && store
                    .get(old.task_id)?
                    .is_some_and(|t| t.status == Status::Done)
                && repaired_and_not_requeued
            {
                d.base = sha(repo, &format!("refs/heads/{}", d.default_branch))
                    .unwrap_or_else(|_| old.base.clone());
                d.head = sha(repo, &format!("refs/heads/{}", d.branch))
                    .unwrap_or_else(|_| old.head.clone());
                d.state = State::MergeQueued;
                d.release = None;
                d.prepare_pid = None;
                d.detail = "局所修復後の配送を再検証します".into();
                let Some(_writing) = pass.writes.try_enter() else {
                    return Ok(());
                };
                if store.delivery_save(Some(old), &d)?
                    && let Some(u) = latest_repair
                {
                    store.comment_add(
                        &task_core::TaskComment {
                            id: task_core::CommentId::new(),
                            task_id: old.task_id,
                            author_kind: task_core::CommentAuthorKind::System,
                            author: None,
                            run_id: None,
                            created_at: now,
                            body: format!("[delivery-repair-requeued] {}", u.key),
                        },
                        None,
                    )?;
                }
                return Ok(());
            }
            let needs_user =
                old.state == State::Ready || old.detail.trim_start().starts_with("[needs-human]");
            let node = if needs_user {
                store
                    .org_list()?
                    .into_iter()
                    .find(|n| n.kind == task_core::OrgKind::Secretary)
            } else {
                store.org_get(&old.department)?
            };
            let Some(node) = node else { return Ok(()) };
            // 技術的な差し戻しは通常のworker再試行が先。最終失敗/準備失敗だけを部署に戻す。
            if !needs_user
                && store
                    .get(old.task_id)?
                    .is_some_and(|t| !t.status.is_terminal())
            {
                return Ok(());
            }
            // マージ/ビルドの技術的な不備は実装担当へ一度だけ戻す。コメントと再開は同一transaction。
            const REPAIR: &str = "[delivery-repair]";
            if !needs_user
                && old.decision == Some(true)
                && store
                    .get(old.task_id)?
                    .is_some_and(|t| t.status == Status::Done)
            {
                let rel = config
                    .selfdeploy
                    .releases_dir
                    .join(old.release.as_deref().unwrap_or(""));
                let gate = read_json(&rel.join("gate.json"));
                let failed_step = gate
                    .as_ref()
                    .filter(|v| v["ok"] == false)
                    .and_then(|v| v["failed_step"].as_str());
                if let Some(class) = classify_delivery_failure(old.state, &old.detail, failed_step)
                {
                    let Some(_writing) = pass.writes.try_enter() else {
                        return Ok(());
                    };
                    // ADR 2026-10-02-parallel-integration-auto-resolve D2: merge_base 系は局所修復を作る前に定型衝突の自動解消を試す。
                    if class == RepairClass::MergeBase {
                        match auto_resolve::attempt(store, config, old)? {
                            auto_resolve::Outcome::Resolved {
                                base,
                                head,
                                actions,
                            } => {
                                auto_resolve::requeue(store, old, base, head, &actions, now)?;
                                return Ok(());
                            }
                            auto_resolve::Outcome::Fallback(fallback) => {
                                if auto_resolve::fall_back(store, config, old, &fallback, now)? {
                                    return Ok(());
                                }
                            }
                        }
                    }
                    if let Some(key) = make_repair(store, config, old, class, now)? {
                        store.comment_add(&task_core::TaskComment {
                            id: task_core::CommentId::new(), task_id: old.task_id,
                            author_kind: task_core::CommentAuthorKind::System, author: None,
                            run_id: None, created_at: now,
                            body: format!("{REPAIR} {key} class={}。対象ブランチと既定ブランチ、失敗した検査だけを渡して局所修復します。", class.bucket()),
                        }, None)?;
                    } else {
                        let repairs = store.work_units_for(old.task_id)?;
                        let total = repairs
                            .iter()
                            .filter(|u| u.kind == WorkUnitKind::Repair)
                            .count();
                        let same_class = repairs
                            .iter()
                            .filter(|u| {
                                u.kind == WorkUnitKind::Repair
                                    && u.spec
                                        .title
                                        .starts_with(&format!("repair ({}):", class.bucket()))
                            })
                            .count();
                        let request = auto_resolve::limit_request(
                            store,
                            config,
                            old,
                            format!(
                                "配送の局所修復が上限に達しました: {} (全体 {total}/{} 回、同分類 {same_class}/{} 回)",
                                class.bucket(),
                                config.execution.max_repairs,
                                config.execution.max_repairs_per_class
                            ),
                        );
                        auto_resolve::record_request(store, old, &request)?;
                    }
                    return Ok(());
                }
            }
            let Some(_writing) = pass.writes.try_enter() else {
                return Ok(());
            };
            if !needs_user
                && old.decision == Some(true)
                && store
                    .get(old.task_id)?
                    .is_some_and(|t| t.status == Status::Done)
                && !store.comments_for(old.task_id)?.iter().any(|c| {
                    c.author_kind == task_core::CommentAuthorKind::System
                        && c.body.starts_with(REPAIR)
                })
            {
                store.comment_add(&task_core::TaskComment {
                    id:task_core::CommentId::new(),task_id:old.task_id,author_kind:task_core::CommentAuthorKind::System,author:None,run_id:None,created_at:now,
                    body:format!("{REPAIR} 部署内の取り込み・リリース検証で差し戻し。元の実装依頼を保持し、次の問題を修正してコミットと検証まで行ってください。必要なら自分のworktreeに現在の既定ブランチを取り込んでください。元のチェックアウトや本番サービスは変更せず、デプロイも実行しないでください。\n{}",old.detail)
                },Some((task_core::Trigger::Reopen,Vec::new())))?;
                return Ok(());
            }
            notify_delivery_result(store, old, &mut d, &node.id, needs_user, now)?;
        }
    }
    Ok(())
}

/// 配送結果を記録し、通知と準備失敗の保存へ進む。
fn notify_delivery_result(
    store: &SqliteStore,
    old: &Delivery,
    d: &mut Delivery,
    node_id: &str,
    needs_user: bool,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    // review run由来の固定MessageIdで、追記後に落ちても重複しない。
    let id = MessageId(ulid::Ulid::from(
        u128::from(d.review_run.parse::<ulid::Ulid>().unwrap_or(d.task_id.0))
            ^ 0x64656c6976657279u128,
    ));
    if !store
        .message_list(node_id, Some(d.project_id), 1000)?
        .iter()
        .any(|m| m.id == id)
    {
        let title = store.get(d.task_id)?.map(|t| t.title).unwrap_or_default();
        let label = notice_label(d);
        let release = d
            .release
            .as_ref()
            .map(|s| format!("\n[リリース {s} を確認してデプロイ](/releases#release-{s})"))
            .unwrap_or_default();
        // ADR-0051 Phase 106追記: origin への push 状況を 1 行足す（push=false で試みていなければ足さない）。
        let push_line = if let Some(head) = d.pushed_at.is_some().then(|| d.head.clone()) {
            format!("\norigin へ push 済み: {head}")
        } else if let Some(err) = d.push_error.as_deref().map(push_error_display) {
            format!("\n**push に失敗**: {err}。人が `git push` してください")
        } else {
            String::new()
        };
        store.message_append(&Message { id, node_id: node_id.to_owned(), project_id: Some(d.project_id), role: MessageRole::Node, text: format!("【{label}・自動引き渡し結果】{title}\n{}\n[タスクと部署レビュー](/tasks/{}?tab=changes){}{}", d.detail, d.task_id, release, push_line), run_id: None, task_id: Some(d.task_id), metadata: None, created_at: now })?;
        needs_user
            .then(|| store.cos_messages_project())
            .transpose()?;
    }
    d.notification = Some(id);
    save_notification(store, old, d, needs_user, now)
}

/// 通知と準備失敗の項目・監査を同じ CAS で記録する。
fn save_notification(
    store: &SqliteStore,
    old: &Delivery,
    next: &mut Delivery,
    needs_user: bool,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    let mut events = Vec::new();
    if !needs_user
        && old.state == State::Blocked
        && old.decision == Some(true)
        && store
            .get(old.task_id)?
            .is_some_and(|t| t.status == Status::Done)
        && let Some(release) = &old.release
    {
        next.prepare_failure = Some(task_core::PrepareFailure {
            head: old.head.clone(),
            release: release.clone(),
            at: now,
            closed: None,
        });
        events.push(Event::DeliveryPrepareFailed {
            head: old.head.clone(),
            release: release.clone(),
            detail: old.detail.clone(),
        });
    }
    store.delivery_save_with_events(Some(old), next, &events)?;
    Ok(())
}

/// 昇格の事実だけを使う。通知済みでも開いた項目の確認は続ける。
fn close_promoted_prepare_failure(
    store: &SqliteStore,
    config: &Config,
    old: &Delivery,
    repo: &Path,
    now: OffsetDateTime,
    writes: &crate::delivery_writes::DeliveryWrites,
) -> Result<(), StoreError> {
    let Some(failure) = old.open_prepare_failure() else {
        return Ok(());
    };
    for release in crate::releases::scan(&config.selfdeploy.releases_dir, None).items {
        if release.promoted_at.is_none() {
            continue;
        }
        // ADR 2026-12-13-tick-git-nfs-stall D6: 不成立と不明はこの release では何も書かない（不明は log に残す）。
        match is_ancestor(repo, &old.head, &release.sha12, PASS_LIMITS.read) {
            Ok(Ancestry::Ancestor) => {}
            Ok(Ancestry::NotAncestor { .. }) => continue,
            Err(Unknown(why)) => {
                tracing::warn!(
                    task_id = %old.task_id,
                    release = %release.sha12,
                    reason = %why,
                    "delivery: cannot tell whether the promoted release contains the head; left for the next pass"
                );
                continue;
            }
        }
        let Some(_writing) = writes.try_enter() else {
            return Ok(());
        };
        match task_ops::delivery::close_prepare_failure(
            store,
            old.task_id,
            &failure.release,
            task_ops::delivery::PrepareFailureClose::Promoted {
                release: release.sha12,
            },
            "daemon",
            now,
        ) {
            Ok(_) | Err(task_ops::OpsError::InvalidState { .. }) => return Ok(()),
            Err(task_ops::OpsError::Store(error)) => return Err(error),
            Err(error) => return Err(StoreError::Invalid(error.to_string())),
        }
    }
    Ok(())
}
/// 自動引き渡しの通知の見出し。
fn notice_label(d: &Delivery) -> &'static str {
    if d.state == State::Ready && d.release.is_none() {
        "取り込み完了"
    } else if d.state == State::Ready {
        "デプロイ準備完了"
    } else {
        "取り込み・リリース準備の確認が必要"
    }
}
fn read_json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}
fn preparation_dir(config: &Config, d: &Delivery) -> std::path::PathBuf {
    config
        .selfdeploy
        .releases_dir
        .join(".deliveries")
        .join(d.task_id.to_string())
        .join(&d.head)
}
fn start_prepare(store: &SqliteStore, config: &Config, old: &Delivery) -> Result<(), StoreError> {
    let dir = preparation_dir(config, old);
    let spawn = || -> std::io::Result<std::process::Child> {
        std::fs::create_dir_all(&dir)?;
        let log = std::fs::File::create(dir.join("prepare.log"))?;
        let mut cmd = Command::new("bash");
        cmd.arg(
            config
                .selfdeploy
                .releases_dir
                .parent()
                .unwrap_or(Path::new("."))
                .join("current/scripts/prepare.sh"),
        )
        .arg(&old.head)
        .arg(&dir)
        .env("SD_REPO", &config.selfdeploy.repo)
        .env(
            "CELERIS_STATE_DIR",
            config
                .selfdeploy
                .releases_dir
                .parent()
                .unwrap_or(Path::new(".")),
        )
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
        if let Some(path) = &config.source_path {
            cmd.env("CELERIS_CONFIG", path);
        }
        cmd.spawn()
    };
    let mut next = old.clone();
    match spawn() {
        Ok(child) => {
            next.prepare_pid = Some(child.id());
            track_prepare(child);
        }
        Err(e) => {
            next.state = State::Blocked;
            next.detail = format!("リリース準備を起動できません: {e}");
        }
    }
    store.delivery_save(Some(old), &next)?;
    Ok(())
}

mod auto_resolve;

#[cfg(test)]
#[path = "delivery/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "delivery/git_unknown_tests.rs"]
mod git_unknown_tests;
#[cfg(test)]
#[path = "delivery/prepare_failure_inbox_tests.rs"]
mod prepare_failure_inbox_tests;
