//! Reviewer（DESIGN §5.7, ADR-0005 D5, ADR-0007 D4/D5）。
//!
//! - `Command` はワーカーの自己申告を信じず、ワークスペースで実際に再実行する。
//! - `ArtifactExists` はファイル存在と sha256（ディレクトリは通常ファイル 1 件以上で合格、件数と合成ハッシュ）。
//! - `Plan` kind は追加で `artifacts/plan.json` を `PlanOutput` として決定的に検証する（暗黙の条件、
//!   `criterion_idx = acceptance.len()`）。
//! - `Reviewer` は、決定的条件が全て pass のときだけ、ワーカーアダプタ経由の **別 run**（合成した `Review` kind
//!   タスク + `context.review`）を起動し、`artifacts/review.json` の判定を採る。**このモジュールは LLM を呼ばない**
//!   （アダプタに run を依頼するだけ。どのアダプタ／プロバイダを使うかはディスパッチャが tick で決める）。
//! - `Human` は、ディスパッチャが `Approval` 子タスクの結果を `ReviewExtras::human` として渡す
//!   (ADR-0008 D2)。このモジュール自身はストアに触れない。

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use task_core::plan::{PlanLimits, PlanOutput, parse_and_validate};
use task_core::{
    ArtifactRef, Check, GenreSpec, Status, Task, TaskId, TaskKind, Tier, Usage, WorkerHint,
};
use task_worker::artifact::{ArtifactError, sha256_file};

use crate::policy::ProviderOutcome;
use task_worker::protocol::{ReviewCheckResult, ReviewDecision, ReviewPolicyViolation};
use task_worker::{
    Answer, EventSink, Evidence, PROTOCOL_VERSION, PriorReview, ReviewRequest, RunContext,
    RunLimits, RunOutcome, RunRequest, Terminal, WorkerAdapter, Workspace,
};

/// 条件 1 件の判定結果。`Event::ReviewVerdict` にそのまま写す。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub criterion_idx: usize,
    pub pass: bool,
    pub reason: String,
    /// ADR-0072 D16（Phase E4）: `Check::Reviewer` の不合格に reviewer 自身が添えた repair のヒント
    /// （`review.json` の `repair`）。決定的条件（`Command`/`ArtifactExists`/…）の verdict では常に `None`。
    pub repair_hint: Option<task_core::execution::ReviewRepairHint>,
}

/// 対象 run の `done` の内容（`Reviewer` run に `context.review` として渡す。ADR-0007 D5）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewSubject {
    pub summary: String,
    pub evidence: Vec<Evidence>,
}

/// `Reviewer` 条件のためにディスパッチャが選んだ run（ADR-0007 D5 1./3.）。
pub struct ReviewerRun {
    /// Build output shared with the subject task; also used by the run prompt.
    pub cargo_target_dir: Option<std::path::PathBuf>,
    pub node: Option<task_worker::NodeContext>,
    pub profile: Option<task_core::EffectiveProfile>,
    /// Skills mounted by the subject task's assignee for review (ADR-0122 D4).
    pub skills: Vec<task_worker::protocol::SkillMount>,
    pub adapter: Arc<dyn WorkerAdapter>,
    /// 選ばれた harness・source・model・account（ADR 2026-10-11 llm-source-harness-selection）。
    pub llm_route: task_worker::protocol::SelectedLlmRoute,
    pub run_id: String,
    pub limits: RunLimits,
    pub sink: Box<dyn EventSink>,
    /// 合成 `Review` タスクの `worker_hint`（設定 `[reviewer]`。ADR-0010 D9）。
    pub hint: WorkerHint,
    /// Phase 38（ADR-0028 追記）: レビュー対象のタスクの分野の manifest（ディスパッチャが `[[genres]]` と
    /// `[[roles]]` から決定的に組む）。ハーネスで動く分野なら、レビュアーのプロンプトに「成果物の名前は
    /// 固定」の規約が出る（`claude_code::harness_artifacts_section_for_review`）。
    pub subject_genre: Option<task_worker::GenreContext>,
    /// ADR-0054 D1（Phase 67）: 部署の根ノード（engineering/research/operations）の**継続セッション**
    /// （`kind = lead`）の決定（handle・前置きの差分か要約）。対象タスクに部署が無い、またはアダプタが継続に対応しない
    /// ときは空（前置きは Phase 66 までとバイト単位で同じ）。ディスパッチャが `resolve_node_session` で決める。
    /// ADR 2026-12-15-node-session-open-at-launch D1: 新規の行（`open`）は reviewer の process を起こす直前
    /// （[`run_within_token_budget`]）に書く。起こさなかった回（見送り・決定的な条件の不合格）は行を残さない。
    pub session: crate::sessions::NodeSessionChoice,
    /// ADR 2026-10-20-mlsys-main2-fixes D1-3: 対象 task の木に token 予算があれば、この reviewer run を途中の
    /// 累積 usage で止める watch（sink が同じ watch に `UsageProgress` を渡す）。予算が無ければ `None`。
    pub(crate) token_budget: Option<Arc<crate::dispatcher::token_budget::TokenBudgetWatch>>,
    /// final review の材料（`ReviewRequest.health`・`diff_design`）。`spawn_review` が reviewer run の非同期 task の
    /// 中で入れる（`health_review::input`）。WU の review・材料を作らない review では空。
    pub material: FinalReviewMaterial,
}

/// final review の reviewer に渡す材料（`health_review::input::HealthInputJob::attach` が 1 回の材料作りで作る）。
#[derive(Debug, Clone, Default)]
pub struct FinalReviewMaterial {
    /// ADR 2026-11-07-health-review-integration D4: health の材料（`ReviewRequest.health`）。
    pub health: Option<task_worker::protocol::HealthReviewInput>,
    /// ADR 2026-11-17-boundary-change-risk-review D3: 差分の覆われない (class, path) の組への設計の判定の要求
    /// （`ReviewRequest.diff_design`。組が無ければ `None`）。
    pub diff_design: Option<Box<task_worker::protocol::DesignReviewRequest>>,
}

/// `Plan` kind の検証パラメータ（ADR-0007 D2/D4, ADR-0028 D3）。
#[derive(Debug, Clone)]
pub struct PlanCheck {
    /// その Plan 自身を含む祖先 Plan の数。
    pub depth: u32,
    pub limits: PlanLimits,
    /// ADR-0028 D3: `PlanOutput.tasks[].genre` / `role` の整合検証に使う（`[[genres]]`）。
    pub genres: Vec<GenreSpec>,
    /// ADR-0043 D2: その案件のリポジトリの名前（計画の `tasks[].repos` の検証に使う）。
    /// 案件にリポジトリが無ければ空で、そのとき `repos` を書いた計画は差し戻される。
    pub repos: Vec<String>,
}

/// `Reviewer` run が供給側の失敗で判定できなかったこと（ADR-0010 D5, P-29）。
///
/// Phase 113（ADR-0054 追記）: `outcome` を `Option` にした。`Some` は `classify_provider_failure`/
/// `provider_failure_outcome` が分類できた、プロバイダ・アカウントの cooldown に値する失敗
/// （Throttled/Exhausted/AuthFailed。従来どおりディスパッチャが `self.policy.report`/
/// `record_account_failure` を呼ぶ）。`None` は分類できなかった「reviewer run 自身のインフラ都合の
/// 失敗」（`is_error` の結果・プロセス失敗・resume 拒否・分類できなかったレート制限文言など。ADR-0054
/// Phase 113 D2）で、こちらはプロバイダ/アカウントを cooldown にする理由にはしない（成果物の問題でも
/// プロバイダの供給側の問題でもなく、たまたまこの run が失敗しただけなので）。どちらも判定は無効で、
/// ディスパッチャは遷移を適用せず `reviewing` のまま延期する点は変わらない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewerProviderFailure {
    pub outcome: Option<ProviderOutcome>,
    pub message: String,
}

/// `review_task` の結果。
/// ADR-0061（Phase 104）: `ReviewerRunRecord` が `Eq` を落とした（`Usage.cost_usd: Option<f64>`）
/// ので、それを含むこの構造体も `Eq` を落とした。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReviewOutcome {
    pub verdicts: Vec<Verdict>,
    /// `Plan` kind で検証に通った場合の出力（子タスクの生成に使う）。
    pub plan: Option<PlanOutput>,
    /// `Some` のとき判定は無効。ディスパッチャは遷移を適用せず `reviewing` のまま延期する（attempts を消費しない）。
    pub provider_failure: Option<ReviewerProviderFailure>,
    /// Reviewer run を起動した場合の、その run 自身の結果（ADR-0014 D1。ディスパッチャが `WorkerFinished{role: reviewer}` にする）。
    pub reviewer_run: Option<ReviewerRunRecord>,
    /// ADR-0118 D4 付記: 検査中に HEAD か target が review 前同期の snapshot から動いた。判定は無効で、
    /// ディスパッチャは attempts を消費せず再 sync → 再 check → 再 review に回す（上限は D4）。
    pub target_stale: Option<TargetStale>,
    /// 必須検査（`repo_checks`）の結果（cmd ごと。acceptance の同一 cmd・再利用した合格を含む）。
    /// ディスパッチャが `Event::RequiredChecksEvaluated` に候補 SHA・基底 SHA を束ねて残す。
    pub required_checks: Vec<RequiredRepoResult>,
    /// acceptance の `Check::Command` の実行結果。ディスパッチャが `Event::ReviewCommandChecked` に残す。
    pub command_checks: Vec<CommandCheckRecord>,
    /// ADR 2026-12-13-tick-git-nfs-stall §28 付記 review-repair: 修復の objective に載せる diff_stat。review の非同期 task が
    /// snapshot の照合の前に読む（[`crate::checkpoint::RepairFactsSite::read`]）。読まなかった・読めないときは `None`。
    pub repair_diff_stat: Option<String>,
}

/// `Check::Command` 1 件の結果（ADR 2026-11-05-phase3-p0e）。出典は `criterion_idx` と `cmd`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCheckRecord {
    pub criterion_idx: usize,
    pub cmd: String,
    pub expect_exit: i32,
    pub exit: Option<i32>,
    pub timed_out: bool,
    pub pass: bool,
    /// ADR 2026-12-06-goal-loop-controller-holder D2: 暗黙の条件 `goal_grader` の行なら、その Outcome の結果と
    /// dispatcher が書く `result.json` の場所（判定の適用で [`goal_grader::persist`] が書き `ArtifactProduced` にする）。
    /// acceptance の `Check::Command` は `None`。
    pub goal_grader: Option<Box<goal_grader::GoalGraderRecord>>,
}

/// ADR-0118 D4 付記: 検査後に review snapshot が変わったリポジトリ（`ReviewTargetAdvanced` に残す）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetStale {
    pub repo_id: task_core::RepoId,
    pub reviewed_sha: String,
    pub target_sha: String,
    pub reason: String,
}

/// Reviewer run 自身の終わり方（ADR-0014 D1）。
/// ADR-0061（Phase 104）: `Usage.cost_usd: Option<f64>` を追加したので `Eq` は落とした
/// （`f64` は `Eq` を持てない。`PartialEq` は変わらず使える）。
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewerRunRecord {
    pub run_id: String,
    /// `WorkerFinished.outcome` と同じ接頭辞の規則（`done: ` / `question: ` / `error(retryable=…): ` / `requeue: `）。
    pub outcome: String,
    /// run の `usage`（`done` と、観測できた失敗・予算切れ・yield 等。無ければ `None`）。
    pub usage: Option<Usage>,
}

impl ReviewOutcome {
    pub fn all_pass(&self) -> bool {
        self.verdicts.iter().all(|v| v.pass)
    }

    /// 判定の適用（`try_review_repair`）が修復を試みうるか: 修復できる種類の task で、不合格の判定があるか、reviewer が
    /// 判定できなかった（延期の上限に達すると適用側が reviewer の条件を不合格にする）。policy の承認の門が足す不合格は
    /// 修復できない種類なので数えない。
    pub(crate) fn may_need_repair(&self, kind: task_core::TaskKind) -> bool {
        crate::review_decision::repairable_kind(kind)
            && (!self.all_pass() || self.provider_failure.is_some())
    }

    /// review の非同期 task の終わり（`review_task` の後、判定を送る前）。ADR 2026-12-13-tick-git-nfs-stall §28 付記 review-repair:
    /// 修復の材料（diff_stat）をここで読む（判定の適用の tick は git を起こさない）。ADR-0118 D4 付記: その後で snapshot を照合し、
    /// HEAD か target が動いていれば stale（不合格ではない。attempts を消費しない）にする。材料は照合の前に読むので、読む間に
    /// 動いた材料は判定ごと捨てられる。
    pub(crate) async fn settle(
        &mut self,
        kind: task_core::TaskKind,
        repair_site: crate::checkpoint::RepairFactsSite,
        guards: &[SnapshotGuard],
    ) {
        self.repair_diff_stat = repair_site.read(self.may_need_repair(kind)).await;
        // A command check or reviewer may have changed the branch while the lock was
        // held. Never persist a passing verdict for a different commit or target.
        for (repo_id, worktree, branch, target, target_sha, reviewed_sha) in guards {
            let head = crate::integration::rev_parse(worktree, "HEAD");
            let branch_head = crate::integration::rev_parse(worktree, branch);
            let target_head = crate::integration::rev_parse(worktree, target);
            if head.as_deref() != Some(reviewed_sha.as_str())
                || branch_head != head
                || target_head.as_deref() != Some(target_sha.as_str())
            {
                self.target_stale = Some(TargetStale {
                    repo_id: *repo_id,
                    reviewed_sha: reviewed_sha.clone(),
                    target_sha: target_head.unwrap_or_default(),
                    reason: format!(
                        "review snapshot changed: target={target} expected={target_sha} HEAD={} expected={reviewed_sha}",
                        head.unwrap_or_default()
                    ),
                });
                break;
            }
        }
    }
}

/// ADR-0118: review 前同期が固定した snapshot（`(repo_id, 作業ツリー, branch の ref, target の ref, target の sha, 候補の sha)`）。
/// [`ReviewOutcome::settle`] が照合する。
pub(crate) type SnapshotGuard = (
    task_core::RepoId,
    std::path::PathBuf,
    String,
    String,
    String,
    String,
);

/// `Check::Human` の criterion idx ごとに解決した `(pass, reason)`（ADR-0008 D2）。
pub type HumanVerdicts = HashMap<usize, (bool, String)>;

/// 成果物ディレクトリの中のファイル名（ADR-0036 D2: 置き場はタスクごとの `artifacts_dir`）。
pub const PLAN_FILE_NAME: &str = "plan.json";
pub const REVIEW_FILE_NAME: &str = "review.json";

/// ADR-0007 D5 2.: reviewer run を起動しなかった `Check::Reviewer` の項目の reason（定義は `review_decision`）。
pub(crate) use crate::review_decision::REVIEWER_NOT_EVALUATED_REASON;

/// ADR 2026-11-11 dispatcher-state-ownership D3: `review_decision` の判断が verdict を読む口。
impl crate::review_decision::VerdictView for Verdict {
    fn criterion_idx(&self) -> usize {
        self.criterion_idx
    }
    fn pass(&self) -> bool {
        self.pass
    }
    fn reason(&self) -> &str {
        &self.reason
    }
    fn implicit_check(&self) -> task_core::Check {
        Verdict::implicit_check(self)
    }
    fn repair_hint(&self) -> Option<&task_core::execution::ReviewRepairHint> {
        self.repair_hint.as_ref()
    }
}

const REASON_TAIL: usize = 1024;

fn tail(s: &str, n: usize) -> &str {
    if s.len() <= n {
        return s;
    }
    let mut start = s.len() - n;
    while !s.is_char_boundary(start) {
        start += 1;
    }
    &s[start..]
}

/// `task` に `Check::Reviewer` の条件があるか（ディスパッチャがレビュー run の要否を決めるのに使う）。
pub fn needs_reviewer_run(task: &Task) -> bool {
    task.acceptance
        .iter()
        .any(|c| matches!(c.check, Check::Reviewer))
}

/// reviewer run を起こすか（ADR-0007 D5）。`Check::Reviewer` を持つ task、自動で届ける root task（`auto_integrates` は
/// `task_ops::delivery::auto_integrates` の値。support・tree の子は除く）、毎回新しい reviewer run が要る review
/// （[`fresh_reviewer_run_required`]）。`critic_subjects` が空で `goal_grader` が `None` なら従来と同じ条件で、reviewer run の
/// 数は変わらない。
pub fn reviewer_run_required(
    task: &Task,
    auto_integrates: bool,
    critic_subjects: &[task_core::strategy_critic::CriticSubject],
    goal_grader: Option<&goal_grader::GoalGrader>,
) -> bool {
    let delivery_requires_reviewer_run = auto_integrates
        && task_core::support_kind(task).is_none()
        && !task_core::tree::is_tree_child(task);
    needs_reviewer_run(task)
        || delivery_requires_reviewer_run
        || fresh_reviewer_run_required(critic_subjects, goal_grader)
}

/// reviewer の条件の有無によらず reviewer run を起こし、合格の持ち越し（`reviewer_reuse`。ADR 2026-10-27 D2）で省かない
/// review か。ADR 2026-11-22-strategy-review-critic D3.1・D3.2 の戦略の文書を作った task（同じ run が Critic を判定する）と、
/// ADR 2026-12-07-goal-loop-real-llm-loop D1 の goal_grader の付く root（その reviewer run が独立 grader の run で、省くと
/// grader の run が無くなる）。dispatcher の起こす・持ち越す判定はこれだけを見る。
pub fn fresh_reviewer_run_required(
    critic_subjects: &[task_core::strategy_critic::CriticSubject],
    goal_grader: Option<&goal_grader::GoalGrader>,
) -> bool {
    !critic_subjects.is_empty() || goal_grader.is_some()
}

/// reviewer が判定しなかった条件（`criteria` と Critic）を `reason` で不合格にする（ADR-0007 D5・ADR
/// 2026-11-22-strategy-review-critic D3.3）。
fn not_evaluated(
    criteria: &[usize],
    critic: Option<&critic::Critic>,
    reason: &str,
) -> Vec<Verdict> {
    criteria
        .iter()
        .map(|&idx| Verdict {
            criterion_idx: idx,
            pass: false,
            reason: reason.to_string(),
            repair_hint: None,
        })
        .chain(critic.map(|c| c.fail(reason)))
        .collect()
}

/// reviewer run が無い回の verdict。`reuse` があれば `Check::Reviewer` の条件をその理由で合格にする（ADR 2026-10-27
/// review-resync-halt-visible-and-reviewer-reuse D2）。持ち越しは Critic を覆わない（D3.2）。
fn without_reviewer_run(
    criteria: &[usize],
    critic: Option<&critic::Critic>,
    reuse: Option<&str>,
) -> Vec<Verdict> {
    let Some(reuse) = reuse else {
        return not_evaluated(
            criteria,
            critic,
            "not evaluated: no reviewer run was available",
        );
    };
    criteria
        .iter()
        .map(|&idx| Verdict {
            criterion_idx: idx,
            pass: true,
            reason: format!("reviewer pass reused: {reuse}"),
            repair_hint: None,
        })
        .chain(
            critic
                .map(|c| c.fail("not evaluated: a reused reviewer pass does not cover the Critic")),
        )
        .collect()
}

/// `Reviewer` run に使う `WorkerHint`（DESIGN §5.7: `Standard` tier）。
pub fn reviewer_hint() -> WorkerHint {
    WorkerHint {
        tier: Tier::Standard,
    }
}

mod critic;
pub(crate) use critic::subjects_in as critic_subjects_in;
/// ADR 2026-12-06-goal-loop-controller-holder D2: strategy root の final review の暗黙の条件 `goal_grader`。
pub mod goal_grader;
/// ADR 2026-11-22-parent-checkpoint-evaluator D2.3・D3.4: 親の途中評価の run の起動の条件・試行の記録・決着。
pub(crate) mod parent_evaluation;
mod required;
pub use required::{
    HEALTH_CHECK_ERROR, HealthItem, RepoHealth, RequiredCheckBinding, RequiredRepoChecks,
    RequiredRepoResult,
};

/// `review_task` の Phase 5 追加入力（ADR-0007）。
#[derive(Default)]
pub struct ReviewExtras {
    /// 対象 run の `done` の内容（`Reviewer` run に渡す）。
    pub subject: ReviewSubject,
    /// `task.kind == Plan` のときだけ `Some`。
    pub plan: Option<PlanCheck>,
    /// `Reviewer` 条件があり、ディスパッチャが run を用意できたときだけ `Some`。
    pub reviewer: Option<ReviewerRun>,
    /// `Check::Human` の各 criterion idx について、ディスパッチャが `Approval` 子タスクの終端状態から
    /// 解決した `(pass, reason)`（ADR-0008 D2）。呼び出し元は `task.acceptance` の全 `Human` criterion が
    /// 解決済みのときだけ `review_task` を呼ぶ想定（未解決分を待つ間はレビュー全体を延期する）。
    pub human: HumanVerdicts,
    /// ADR-0016 D3 / M4: 集約 run のレビューなら true。暗黙の条件「`<artifacts_dir>/summary.md` が存在する」を
    /// `criterion_idx = acceptance.len()`（Plan の暗黙条件があればその次）に加える。
    pub aggregate: bool,
    /// ADR-0043 D4: 各リポジトリの候補の `[commands] check` と、その repo の実行場所・再利用集合。
    /// 暗黙の必須条件として `exit 0` を期待して実行する。ADR 2026-10-23-required-checks-bound-to-candidate:
    /// タスクの `acceptance` に `Check::Command` があっても**置き換えない**（足すだけ）。acceptance に
    /// `expect_exit = 0` で同じ cmd があるときだけ、同じ workspace の必須検査の結果を使い二重に走らせない。空なら何もしない。
    ///
    /// ADR-0046 D4（Phase 59）: `mode = prototype` のタスクではディスパッチャがこれを**空にする**
    /// （「明示の受け入れ条件だけ。リポジトリの check は使わない」）。
    pub repo_checks: Vec<RequiredRepoChecks>,
    /// ADR-0046 D4（Phase 59）: `mode = research` のタスクだけ true。暗黙の条件として
    /// 「結果に出典（`sources`）か計測の記録がある」を足す（[`research_evidence`] が決定的に判定する）。
    pub research: bool,
    /// ADR-0117 D1: 対象 task と祖先の人の決定・回答と、祖先の目的と受入条件の全文（ディスパッチャが store から集める）。
    pub human_inputs: ReviewHumanInputs,
    /// ADR 2026-10-07-worker-no-subagents-no-llm-cli D6: 対象 run で検出された subagent 道具・別 LLM CLI / API の
    /// 起動（dispatcher が `Event::WorkerPolicyViolation` から集める）。`ReviewRequest.policy_violations` に渡す。
    pub policy_violations: Vec<ReviewPolicyViolation>,
    /// ADR 2026-10-27-review-resync-halt-visible-and-reviewer-reuse D2: `Some(理由)` なら reviewer run を起こさず、
    /// 決定的な条件が全 pass のとき `Check::Reviewer` の条件をその理由で合格にする（同期前の HEAD に束縛された
    /// reviewer の合格を、target の進みが候補の差分と重ならないまま持ち越す）。
    pub reviewer_reuse: Option<String>,
    /// ADR 2026-11-22-strategy-review-critic D3.1・D3.3: 対象 task の run が作った戦略の文書（dispatcher が events から
    /// `critic_subjects` で導く）。空でなければ暗黙の条件 `strategy_critic` を足し、reviewer の同じ run に Critic を求める。
    pub critic_subjects: Vec<task_core::strategy_critic::CriticSubject>,
    /// ADR 2026-12-06-goal-loop-controller-holder D2: strategy root・controller の root で設定に script があれば `Some`。
    /// 暗黙の条件 `goal_grader` を最後に足し、結果を `command_checks` に入れる（`ReviewVerdict` は書かない）。
    pub goal_grader: Option<goal_grader::GoalGrader>,
}

/// `ReviewExtras.human_inputs`: 対象 task から root への列（`prompt_ancestors::chain_to_root`）から store で集めた、人の文脈。
#[derive(Debug, Default)]
pub struct ReviewHumanInputs {
    /// ADR-0117 D1: 対象 task と祖先で回答済みの人の決定。reviewer run の `ReviewRequest.decisions` にそのまま渡す。
    pub decisions: Vec<ReviewDecision>,
    /// ADR-0117 D1: 対象 task と祖先の `question` への人の回答（`ReviewRequest.answers`）。
    pub answers: Vec<Answer>,
    /// reviewer run の `RunContext.lineage`（ADR 2026-11-21-ancestor-objective-in-prompts D3: 祖先（root が先頭、親が末尾）の
    /// objective と受入条件の全文。ADR 2026-11-21-strategy-evidence-contract D5.2: 同じ列の案件の `Project.request`）。
    /// `prompt_ancestors::chain_lineage` が組み、reviewer は子の要約を受け取らない。親も案件も無い task では空。
    pub lineage: task_worker::protocol::TaskLineageContext,
    /// ADR 2026-12-15-stale-review-findings-carried D3: 対象が進んで適用しなかった判定の指摘（`task_ops::derive::
    /// stale_review_findings`）。reviewer run の `RunContext.prior_review` に渡す。
    pub stale_findings: Vec<PriorReview>,
}

/// ADR-0117 D2: `ReviewCheckResult.reason` に残す末尾の文字数。
const CHECK_REASON_TAIL_CHARS: usize = 1000;

fn tail_chars(s: &str, n: usize) -> String {
    let count = s.chars().count();
    if count <= n {
        return s.to_string();
    }
    s.chars().skip(count - n).collect()
}

/// ADR-0117 D2: reviewer より先に出た決定的な verdict を `ReviewCheckResult` に写す。
/// `implicit` は暗黙の条件（plan / aggregate / repo check / research）の criterion idx ごとの `(kind, cmd)`。
fn deterministic_check_results(
    task: &Task,
    verdicts: &[Verdict],
    implicit: &HashMap<usize, (&'static str, Option<String>)>,
) -> Vec<ReviewCheckResult> {
    verdicts
        .iter()
        .map(|v| {
            let (criterion, kind, cmd) = match task.acceptance.get(v.criterion_idx) {
                Some(c) => {
                    let (kind, cmd) = match &c.check {
                        Check::Command { cmd, .. } => ("command", Some(cmd.clone())),
                        Check::ArtifactExists { .. } => ("artifact_exists", None),
                        Check::KnowledgePage { .. } => ("knowledge_page", None),
                        Check::Human => ("human", None),
                        Check::Reviewer => ("reviewer", None),
                    };
                    (Some(v.criterion_idx), kind, cmd)
                }
                None => match implicit.get(&v.criterion_idx) {
                    Some((kind, cmd)) => (None, *kind, cmd.clone()),
                    None => (None, "implicit", None),
                },
            };
            ReviewCheckResult {
                criterion,
                kind: kind.to_string(),
                cmd,
                pass: v.pass,
                reason: tail_chars(&v.reason, CHECK_REASON_TAIL_CHARS),
            }
        })
        .collect()
}

/// ADR-0046 D4（Phase 59）: `mode = research` の暗黙の条件。**決定的**（LLM は使わない）。
///
/// `<artifacts_dir>/result.json` を読み、次のどれかがあれば合格:
/// - `sources` が非空の配列（トップレベル、または `done` の下）
/// - `measurements` が非空の配列（計測の記録。同上）
/// - `<artifacts_dir>/sources.json` が非空の配列（PaperQA2 / Local Deep Research が書くファイル）
pub fn research_evidence(artifacts_dir: &Path, artifacts_rel: &str) -> (bool, String) {
    let result_path = artifacts_dir.join("result.json");
    let result_rel = format!("{artifacts_rel}/result.json");
    if let Ok(text) = std::fs::read_to_string(&result_path)
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
    {
        for key in ["sources", "measurements"] {
            if let Some(n) = non_empty_array_len(&value, key) {
                return (
                    true,
                    format!("{result_rel}: {key} に {n} 件（mode = research）"),
                );
            }
            if let Some(done) = value.get("done")
                && let Some(n) = non_empty_array_len(done, key)
            {
                return (
                    true,
                    format!("{result_rel}: done.{key} に {n} 件（mode = research）"),
                );
            }
        }
    }
    let sources_path = artifacts_dir.join("sources.json");
    if let Ok(text) = std::fs::read_to_string(&sources_path)
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
    {
        let n = match &value {
            serde_json::Value::Array(items) => items.len(),
            other => other
                .get("sources")
                .and_then(|s| s.as_array())
                .map(|a| a.len())
                .unwrap_or(0),
        };
        if n > 0 {
            return (
                true,
                format!("{artifacts_rel}/sources.json: 出典 {n} 件（mode = research）"),
            );
        }
    }
    (
        false,
        format!(
            "mode = research だが、結果に出典も計測の記録も無い（{result_rel} の `sources` / `measurements`、             または {artifacts_rel}/sources.json のどれかに 1 件以上必要）"
        ),
    )
}

fn non_empty_array_len(value: &serde_json::Value, key: &str) -> Option<usize> {
    let items = value.get(key)?.as_array()?;
    if items.is_empty() {
        None
    } else {
        Some(items.len())
    }
}

/// ADR-0074 D6.1（Phase F1）: 2 倍の timeout の上限（1,800 秒。無限ループの検査で無駄になる時間を
/// 抑える。U-F9）。
const REVIEW_TIMEOUT_RETRY_CAP_SECS: u64 = 1800;

/// D6.2: `git merge-base --is-ancestor <ref> HEAD` の `<ref>`（決定的な字句解析。cmd に
/// `merge-base` と `--is-ancestor` の両方を含むときだけ、`--is-ancestor` の次のトークンを返す）。
fn merge_base_ancestor_ref(cmd: &str) -> Option<String> {
    let lower = cmd.to_lowercase();
    if !lower.contains("merge-base") || !lower.contains("--is-ancestor") {
        return None;
    }
    let tokens: Vec<&str> = cmd.split_whitespace().collect();
    let idx = tokens.iter().position(|&t| t == "--is-ancestor")?;
    tokens.get(idx + 1).map(|s| s.trim_matches('"').to_string())
}

/// ADR-0079 D6（Phase R1c）: 木の子 task の最終レビューで「既定のブランチ」と読む ref。子の検査では
/// これらを親のブランチに置き換える（子は main ではなく親のブランチに取り込まれる）。
const DEFAULT_BRANCH_REFS: &[&str] = &[
    "main",
    "master",
    "origin/main",
    "origin/master",
    "refs/heads/main",
    "refs/heads/master",
    "origin/HEAD",
];

/// ADR-0079 D6: 子の最終レビューの検査で置き換えた先（見出しの文言にも使う）。
pub const TREE_CHILD_REVIEW_HEADING: &str = "## 取り込み先（ADR-0079 D6）";

/// ADR-0079 D6（Phase R1c）: `cmd` の `merge-base --is-ancestor <ref>` の `<ref>` が既定のブランチ
/// （[`DEFAULT_BRANCH_REFS`]、引用符付きも）なら `parent_branch` に置き換える（すべての出現。決定的な字句の
/// 置き換えで、他の部分は 1 バイトも変えない）。当たらなければ `None`。
pub fn rebase_merge_base_ref(cmd: &str, parent_branch: &str) -> Option<String> {
    let lower = cmd.to_lowercase();
    if !lower.contains("merge-base") || !lower.contains("--is-ancestor") {
        return None;
    }
    const FLAG: &str = "--is-ancestor";
    let mut out = String::with_capacity(cmd.len() + parent_branch.len());
    let mut rest = cmd;
    let mut changed = false;
    while let Some(pos) = rest.find(FLAG) {
        let after_flag = pos + FLAG.len();
        out.push_str(&rest[..after_flag]);
        let tail = &rest[after_flag..];
        let ws_len = tail.len() - tail.trim_start().len();
        let token_start = &tail[ws_len..];
        let token_len = token_start
            .find(char::is_whitespace)
            .unwrap_or(token_start.len());
        let token = &token_start[..token_len];
        out.push_str(&tail[..ws_len]);
        let bare = token.trim_matches(|c| c == '"' || c == '\'');
        if ws_len > 0 && DEFAULT_BRANCH_REFS.contains(&bare) {
            out.push_str(parent_branch);
            changed = true;
        } else {
            out.push_str(token);
        }
        rest = &token_start[token_len..];
    }
    out.push_str(rest);
    changed.then_some(out)
}

/// ADR-0079 R5b-fix2: remote workspace の木の子の取り込み先の注記（ブランチ統合が無いので親のブランチの
/// 行は出さない）。
pub const TREE_CHILD_REMOTE_NOTE: &str =
    "remote workspace: ブランチ統合なし。検査はクラスタ側の worktree（remote-exec）で行う";

/// ADR-0079 D6（Phase R1c）: 最終レビューに渡す対象の task。木の子でなければ `task` をそのまま返す
/// （root は今どおり main と比べる）。親のブランチは段階の途中では動かない（動くのは段階末尾の統合だけ）
/// ので、子の最終レビュー中に基点がずれない（人の決定 4）。
///
/// - 木の子で local: 従来どおり（`merge-base` の相手を親のブランチに置き換え、取り込み先を足す）。
/// - 木の子で remote（`remote` が `Some` か、`task.workspace` が `Remote`）: ADR-0079 D5 のとおり
///   remote は merge しないので、親のブランチ・基点の行は出さず [`TREE_CHILD_REMOTE_NOTE`] を足す
///   （`merge-base` も書き換えない。クラスタ側に親のブランチは無い）。R5b-fix2。
/// - `remote` が `Some` なら（木の子かどうかに関わらず）、worker と同じ `.celeris/remote-exec` の
///   指示を reviewer 向けの文面で足す（`task_worker::remote_exec_reviewer_instructions`）。
pub fn review_view(
    task: Task,
    branch_prefix: &str,
    remote: Option<&task_worker::SshSettings>,
) -> Task {
    let is_remote =
        remote.is_some() || matches!(task.workspace, task_core::WorkspaceSpec::Remote { .. });
    let mut view = match task_core::tree::parent_branch(&task, branch_prefix) {
        None => task,
        Some(_) if is_remote => {
            let mut view = task;
            view.objective.push_str(&format!(
                "\n\n{TREE_CHILD_REVIEW_HEADING}\n\
                 この task は親 task の計画の段階の子 task。{TREE_CHILD_REMOTE_NOTE}。\
                 main や親 task のブランチとの関係は不合格の理由にしない。\n"
            ));
            view
        }
        Some(parent_branch) => {
            let base = task_core::tree::child_base_commit(&task)
                .map(|sha| sha.chars().take(12).collect::<String>())
                .unwrap_or_else(|| "-".to_string());
            let mut view = task;
            for criterion in &mut view.acceptance {
                if let Check::Command { cmd, .. } = &mut criterion.check
                    && let Some(rewritten) = rebase_merge_base_ref(cmd, &parent_branch)
                {
                    *cmd = rewritten;
                }
            }
            view.objective.push_str(&format!(
                "\n\n{TREE_CHILD_REVIEW_HEADING}\n\
                 この task は親 task の計画の段階の子 task。成果は親のブランチ `{parent_branch}` に親の段階末尾の統合で\
                 取り込まれ、main には直接取り込まれない。差分の基点は `{base}`（親の段階の基点）、merge-base / \
                 fast-forward の相手は `{parent_branch}`。main が進んでいることは不合格の理由にしない。\n"
            ));
            view
        }
    };
    if let Some(settings) = remote {
        view.objective
            .push_str(&task_worker::remote_exec_reviewer_instructions(settings));
    }
    view
}

/// 1 回だけ command を実行して判定する（`review_task` と WU の checks の元の判定ロジック）。
/// `label` は理由の頭に付ける接頭辞（`workspace.toml` の check だけ `"workspace.toml check: "`。
/// それ以外は空文字で、既存の文面と 1 バイトも変わらない）。
async fn exec_check_once(
    workspace: &dyn Workspace,
    cmd: &str,
    expect_exit: i32,
    timeout: Duration,
    label: &str,
) -> CheckOutcome {
    match workspace.exec(cmd, timeout).await {
        Err(e) => CheckOutcome {
            pass: false,
            reason: format!("exec failed: {e}"),
            exit: None,
            timed_out: false,
        },
        Ok(r) if r.timed_out => CheckOutcome {
            pass: false,
            reason: format!("command timed out after {}s: {cmd}", timeout.as_secs()),
            exit: None,
            timed_out: true,
        },
        Ok(r) => {
            let pass = r.exit == Some(expect_exit);
            CheckOutcome {
                pass,
                reason: format!(
                    "{label}cmd={cmd:?} exit={:?} expected={expect_exit} stdout_tail={:?} stderr_tail={:?}",
                    r.exit,
                    tail(&r.stdout_tail, REASON_TAIL),
                    tail(&r.stderr_tail, REASON_TAIL)
                ),
                exit: r.exit,
                timed_out: false,
            }
        }
    }
}

/// 決定的な検査 1 件の結果（判定と判定文に、最後に走らせたコマンドの exit・timeout を添える）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckOutcome {
    pub pass: bool,
    pub reason: String,
    pub exit: Option<i32>,
    pub timed_out: bool,
}

/// ADR-0074 D6.1/D6.2（Phase F1）: 決定的な検査を実行し、2 種類の技術的な不合格を daemon が
/// その場で直してから最終判定する（LLM は使わない）。判定と、最後に走らせたコマンドの exit・timeout を返す。
///
/// - **timeout**（`command timed out after` で不合格）: 同じコマンドを 1 回だけ、timeout を 2 倍
///   （上限 [`REVIEW_TIMEOUT_RETRY_CAP_SECS`]）にして再実行する。通れば判定を差し替える。それでも
///   timeout なら、2 倍の timeout を含む理由文言をそのまま返す（`execution::classify_review_failure`
///   が `review_timeout` の repair に倒す）。
/// - **`merge-base --is-ancestor <ref> HEAD` の不成立**: `git merge --no-edit <ref>` を 1 回試す。
///   衝突なく合流できれば同じ検査を再実行して判定を差し替える。衝突（または merge 自体の失敗）なら
///   `git merge --abort` して元の不合格のまま返す（`classify_review_failure` が `merge_base` の
///   repair に倒す）。
pub(crate) async fn exec_check_outcome(
    workspace: &dyn Workspace,
    cmd: &str,
    expect_exit: i32,
    timeout: Duration,
    label: &str,
) -> CheckOutcome {
    let first = exec_check_once(workspace, cmd, expect_exit, timeout, label).await;
    if first.pass {
        return first;
    }
    if first.reason.starts_with("command timed out after") {
        let doubled_secs = timeout
            .as_secs()
            .saturating_mul(2)
            .min(REVIEW_TIMEOUT_RETRY_CAP_SECS);
        if doubled_secs > timeout.as_secs() {
            return exec_check_once(
                workspace,
                cmd,
                expect_exit,
                Duration::from_secs(doubled_secs),
                label,
            )
            .await;
        }
        return first;
    }
    if let Some(ancestor_ref) = merge_base_ancestor_ref(cmd) {
        let merge_cmd = format!("git merge --no-edit {ancestor_ref}");
        let merged_cleanly = matches!(
            workspace.exec(&merge_cmd, timeout).await,
            Ok(r) if r.exit == Some(0)
        );
        if merged_cleanly {
            return exec_check_once(workspace, cmd, expect_exit, timeout, label).await;
        }
        // 衝突、または merge 自体が失敗した: 作業ツリーを元に戻し、元の不合格を返す
        // （repair WU に任せる。ここでは設計判断をしない）。
        let _ = workspace.exec("git merge --abort", timeout).await;
    }
    first
}

/// ADR 2026-11-21-root-review-work-unit-artifacts: 最終 review の `ArtifactExists` が名前を照合する成果物の候補
/// （[`review_task`] の `produced`。後ろほど優先）。`events`・`units` は対象 task のもの（`events_for`・`work_units_for`）。
/// 並びは「同じ task の WorkUnit の run の `ArtifactProduced`（古い順）→ review する run（`run_id`）の
/// `ArtifactProduced`」なので、名前が重なれば review する run の分 → WorkUnit の新しい run の分の順に選ばれる。
/// WorkUnit の run は `WorkUnitTransitioned{to: running, run_id}` の `work_unit_id` が `units` にあるものだけ（子 task に
/// 任せた unit は run_id を持たず、子 task の成果物は子の events にあるので入らない）。計画の無い task では review する
/// run の分だけになる。path が workspace の外を指す候補は [`review_task`] が使わない（[`escapes_workspace`]）。
pub(crate) fn artifact_candidates(
    events: &[(u64, task_core::Event)],
    units: &[task_core::WorkUnitRow],
    run_id: &str,
) -> Vec<ArtifactRef> {
    use task_core::Event;
    let unit_ids: std::collections::HashSet<&str> = units.iter().map(|u| u.id.as_str()).collect();
    let unit_runs: std::collections::HashSet<&str> = events
        .iter()
        .filter_map(|(_, event)| match event {
            Event::WorkUnitTransitioned {
                work_unit_id,
                to: task_core::WorkUnitStatus::Running,
                run_id: Some(unit_run),
                ..
            } if unit_ids.contains(work_unit_id.as_str()) && unit_run != run_id => {
                Some(unit_run.as_str())
            }
            _ => None,
        })
        .collect();
    events
        .iter()
        .filter_map(|(_, event)| match event {
            Event::ArtifactProduced {
                run_id: produced_by,
                artifact,
            } if unit_runs.contains(produced_by.as_str()) => Some(artifact.clone()),
            _ => None,
        })
        .chain(task_ops::derive::artifacts_for_run(events, run_id))
        .collect()
}

/// ADR 2026-11-21-root-review-work-unit-artifacts D4: 成果物の候補の path が workspace の外を指すか。規則は成果物を出す
/// 側の [`task_worker::artifact::resolve`]（空・絶対 path・`..` は `NotRelative`・`Escapes`、symlink で外に出る path は
/// `Escapes`）をそのまま使う。見つからない・読めない path は外とみなさない（`ArtifactExists` が従来どおり判定する）。
fn escapes_workspace(workspace_dir: &Path, artifact: &ArtifactRef) -> bool {
    matches!(
        task_worker::artifact::resolve(workspace_dir, &artifact.name, &artifact.path, None),
        Err(ArtifactError::NotRelative(_) | ArtifactError::Escapes(_))
    )
}

pub const SUMMARY_FILE_NAME: &str = "summary.md";

/// `task.acceptance` を順に判定する。`produced` は `ArtifactExists` の名前の照合に使う成果物の候補で、同じ名前なら後ろの
/// ものを使い、path が workspace の外を指すものは使わない（最終 review では review する run と同じ task の WorkUnit の run
/// の `ArtifactProduced`。組み立ては [`artifact_candidates`]、ADR 2026-11-21-root-review-work-unit-artifacts）。
/// `artifacts_dir` はそのタスクの成果物ディレクトリ（ADR-0036 D1。ディスパッチャが決める）。
/// `plan.json` / `review.json` / `summary.md` と `Check::ArtifactExists` の既定のパスはここを基準にする。
pub async fn review_task(
    task: &Task,
    workspace: &dyn Workspace,
    workspace_dir: &Path,
    artifacts_dir: &Path,
    produced: &[ArtifactRef],
    command_timeout: Duration,
    extras: ReviewExtras,
) -> ReviewOutcome {
    let artifacts_rel = task_core::artifacts::rel_from(workspace_dir, artifacts_dir);
    let ReviewExtras {
        subject,
        plan,
        reviewer,
        human,
        aggregate,
        repo_checks,
        research,
        human_inputs,
        policy_violations,
        reviewer_reuse,
        critic_subjects,
        goal_grader,
    } = extras;
    let mut implicit: HashMap<usize, (&'static str, Option<String>)> = HashMap::new();
    let subject = &subject;
    let mut verdicts = Vec::with_capacity(task.acceptance.len() + 1);
    let mut reviewer_criteria: Vec<usize> = Vec::new();
    let mut command_checks: Vec<CommandCheckRecord> = Vec::new();
    let (required_checks, acceptance_passes) =
        required::evaluate(repo_checks, workspace, command_timeout).await;
    for (idx, criterion) in task.acceptance.iter().enumerate() {
        let (pass, reason) = match &criterion.check {
            Check::Command { cmd, expect_exit } => {
                let result = if *expect_exit == 0
                    && let Some(result) = acceptance_passes.get(cmd)
                {
                    result.clone()
                } else {
                    exec_check_outcome(workspace, cmd, *expect_exit, command_timeout, "").await
                };
                command_checks.push(CommandCheckRecord {
                    criterion_idx: idx,
                    cmd: cmd.clone(),
                    expect_exit: *expect_exit,
                    exit: result.exit,
                    timed_out: result.timed_out,
                    pass: result.pass,
                    goal_grader: None,
                });
                (result.pass, result.reason)
            }
            Check::ArtifactExists { name } => {
                let rel = produced
                    .iter()
                    .rev()
                    .find(|a| &a.name == name && !escapes_workspace(workspace_dir, a))
                    .map(|a| a.path.clone())
                    .unwrap_or_else(|| format!("{artifacts_rel}/{name}"));
                let full = workspace_dir.join(&rel);
                if full.is_file() {
                    match sha256_file(&full) {
                        Ok(sha) => (true, format!("path={rel} sha256={sha}")),
                        Err(e) => (false, format!("path={rel} unreadable: {e}")),
                    }
                } else if full.is_dir() {
                    // ADR 2026-10-18-artifact-exists-directory: 通常ファイルが 1 件以上あれば合格。
                    match dir_artifact_digest(&full) {
                        Ok((0, _, _)) => (
                            false,
                            format!("artifact {name:?} at {rel} is an empty directory"),
                        ),
                        Ok((n, files, sha)) => (
                            true,
                            format!(
                                "path={rel} dir files={n} sha256={sha} [{}]",
                                files.join(", ")
                            ),
                        ),
                        Err(e) => (false, format!("path={rel} unreadable: {e}")),
                    }
                } else {
                    (false, format!("artifact {name:?} not found at {rel}"))
                }
            }
            // ADR-0067 D2: 知識ベースのページ参照。実在の検証は組み立て時にはしない（`ArtifactExists`
            // と違い、人が確認する時点で GUI がリンクを 404 で示せば気付ける。ADR-0067 §2 却下した案）。
            Check::KnowledgePage { path } => (
                true,
                format!("knowledge base page: {path} (existence not checked automatically)"),
            ),
            Check::Reviewer => {
                // 決定的条件の結果を見てから判定する（後段）。
                reviewer_criteria.push(idx);
                continue;
            }
            Check::Human => match human.get(&idx) {
                Some((pass, reason)) => (*pass, reason.clone()),
                // 呼び出し元（dispatcher::spawn_review）は Human criterion が全て解決してから呼ぶので
                // 通常到達しない防御的フォールバック（ADR-0008 D2）。
                None => (false, "human approval state missing".to_string()),
            },
        };
        verdicts.push(Verdict {
            criterion_idx: idx,
            pass,
            reason,
            repair_hint: None,
        });
    }

    // ADR-0007 D4: Plan kind は暗黙の条件「`<artifacts_dir>/plan.json` が PlanOutput として妥当」を追加する。
    let mut plan_output = None;
    if let Some(check) = &plan {
        let (pass, reason, parsed) = check_plan_file(artifacts_dir, &artifacts_rel, check);
        plan_output = parsed;
        implicit.insert(task.acceptance.len(), ("plan", None));
        verdicts.push(Verdict {
            criterion_idx: task.acceptance.len(),
            pass,
            reason,
            repair_hint: None,
        });
    }

    // ADR-0016 D3 / M4: 集約 run は `<artifacts_dir>/summary.md` を作っていなければならない（暗黙の条件）。
    if aggregate {
        let idx = task.acceptance.len() + usize::from(plan.is_some());
        let (pass, reason) = aggregate_summary(artifacts_dir, &artifacts_rel);
        implicit.insert(idx, ("aggregate_summary", None));
        verdicts.push(Verdict {
            criterion_idx: idx,
            pass,
            reason,
            repair_hint: None,
        });
    }

    let base = task.acceptance.len() + usize::from(plan.is_some()) + usize::from(aggregate);
    let mut extra_check_count = 0;
    for repo in &required_checks {
        for result in &repo.results {
            let idx = base + extra_check_count;
            extra_check_count += 1;
            implicit.insert(idx, ("repo_check", Some(result.cmd.clone())));
            verdicts.push(Verdict {
                criterion_idx: idx,
                pass: result.pass,
                reason: result.summary.clone(),
                repair_hint: repo.repair_hint(result),
            });
        }
    }

    // ADR-0046 D4（Phase 59）: `mode = research` は「結果に出典か計測の記録があること」を暗黙の条件に足す。
    if research {
        let idx = base + extra_check_count;
        let (pass, reason) = research_evidence(artifacts_dir, &artifacts_rel);
        implicit.insert(idx, ("research_evidence", None));
        verdicts.push(Verdict {
            criterion_idx: idx,
            pass,
            reason,
            repair_hint: None,
        });
    }

    // ADR 2026-11-22-strategy-review-critic D3.3: 戦略の文書を作った task は暗黙の条件 `strategy_critic` を最後に足す。
    let critic_idx = base + extra_check_count + usize::from(research);
    let critic = critic::Critic::new(critic_idx, critic_subjects, &mut implicit);

    // ADR-0007 D5 2./3.: 決定的条件が全 pass のときだけ LLM レビュー run を起動する（[`fresh_reviewer_run_required`]）。
    let mut provider_failure = None;
    let mut reviewer_run = None;
    if !reviewer_criteria.is_empty() || critic.is_some() || goal_grader.is_some() {
        let deterministic_ok = verdicts.iter().all(|v| v.pass);
        let reviewer_verdicts = if !deterministic_ok {
            not_evaluated(
                &reviewer_criteria,
                critic.as_ref(),
                REVIEWER_NOT_EVALUATED_REASON,
            )
        } else {
            match reviewer {
                None => without_reviewer_run(
                    &reviewer_criteria,
                    critic.as_ref(),
                    reviewer_reuse.as_deref(),
                ),
                Some(run) => {
                    let human_context = ReviewHumanContext {
                        inputs: human_inputs,
                        checks: deterministic_check_results(task, &verdicts, &implicit),
                        policy_violations,
                        critic: critic.as_ref().map(|c| Box::new(c.request())),
                        goal_grader: goal_grader.as_ref().map(|g| Box::new(g.request())),
                    };
                    let (result, record) = run_reviewer(
                        task,
                        workspace_dir,
                        artifacts_dir,
                        &artifacts_rel,
                        produced,
                        subject,
                        &reviewer_criteria,
                        critic.as_ref(),
                        human_context,
                        run,
                    )
                    .await;
                    reviewer_run = Some(record);
                    // ADR-0010 D5（P-29）: provider の失敗は判定そのものが無効。遷移はディスパッチャが適用しない。
                    result.unwrap_or_else(|pf| {
                        provider_failure = Some(pf);
                        Vec::new()
                    })
                }
            }
        };
        verdicts.extend(reviewer_verdicts);
    }
    // goal_grader（ADR 2026-12-06 D2）は最後の暗黙の条件で合否に入れない。結び付く reviewer run は結果のある run（2026-12-07 D1）。
    if let Some(grader) = &goal_grader {
        let idx = critic_idx + usize::from(critic.is_some());
        let judged = reviewer_run.as_ref().filter(|_| provider_failure.is_none());
        let rows = grader.judge(idx, workspace_dir, artifacts_dir, judged);
        command_checks.extend(rows.await);
    }

    verdicts.sort_by_key(|v| v.criterion_idx);
    ReviewOutcome {
        verdicts,
        plan: plan_output,
        provider_failure,
        reviewer_run,
        required_checks,
        command_checks,
        ..Default::default()
    }
}

/// ADR-0016 D3 / M4: 集約 run の `<artifacts_dir>/summary.md` の有無と sha256（`review_task` の暗黙の条件）。
fn aggregate_summary(artifacts_dir: &Path, artifacts_rel: &str) -> (bool, String) {
    let full = artifacts_dir.join(SUMMARY_FILE_NAME);
    let summary_rel = format!("{artifacts_rel}/{SUMMARY_FILE_NAME}");
    if !full.is_file() {
        return (
            false,
            format!("aggregate run did not produce {summary_rel}"),
        );
    }
    match sha256_file(&full) {
        Ok(sha) => (true, format!("path={summary_rel} sha256={sha}")),
        Err(e) => (false, format!("path={summary_rel} unreadable: {e}")),
    }
}

/// `command_checks` の event: 各行の `ReviewCommandChecked` と、goal_grader の行の結果の file の `ArtifactProduced`
/// （ADR 2026-12-06-goal-loop-controller-holder D2。[`goal_grader::persist`] が file を書く）。判定の適用で同じ tx に入れる。
pub(crate) fn command_check_events(
    checks: &[CommandCheckRecord],
    run_id: &str,
) -> Vec<task_core::Event> {
    (checks.iter())
        .map(|c| task_core::Event::ReviewCommandChecked {
            run_id: run_id.to_string(),
            criterion_idx: c.criterion_idx,
            cmd: c.cmd.clone(),
            expect_exit: c.expect_exit,
            exit: c.exit,
            timed_out: c.timed_out,
            pass: c.pass,
        })
        .chain(goal_grader::persist(checks, run_id))
        .collect()
}

fn check_plan_file(
    artifacts_dir: &Path,
    artifacts_rel: &str,
    check: &PlanCheck,
) -> (bool, String, Option<PlanOutput>) {
    match read_plan(artifacts_dir, artifacts_rel, check) {
        Ok(plan) => {
            let n = plan.tasks.len();
            let rel = format!("{artifacts_rel}/{PLAN_FILE_NAME}");
            (
                true,
                format!("{rel} is a valid PlanOutput with {n} tasks"),
                Some(plan),
            )
        }
        Err(why) => (false, why, None),
    }
}

/// Plan kind の `plan.json` の検証のパラメータ（review の暗黙の条件と、子待ちを抜ける Plan の親の読み直しが使う。
/// ADR 2026-12-06-review-children-wait-from-events D4）。Plan kind でなければ `None`。
/// ADR-0074 D3.3（Phase F4a (b)）: 案件計画（マイルストーン DAG）の run は `plan.json` ではなく
/// `project-plan.json` を書くので、`plan.json` の解析・検証（`PlanCheck`）はしない
/// （`finish_project_plan_proposal` が別に読む）。
pub(crate) fn plan_check(
    store: &task_core::SqliteStore,
    task: &Task,
    genres: &[GenreSpec],
) -> Result<Option<PlanCheck>, task_ops::OpsError> {
    if task.kind != TaskKind::Plan || task_core::is_milestones_plan_task(task) {
        return Ok(None);
    }
    Ok(Some(PlanCheck {
        depth: plan_depth(store, task)?,
        limits: PlanLimits::default(),
        genres: genres.to_vec(),
        // ADR-0043 D2: 計画が子に書ける `repos` の名前（案件に登録されているものだけ）。
        repos: task_ops::delegate::project_repos(store, task)?
            .into_iter()
            .map(|r| r.name)
            .collect(),
    }))
}

/// ADR-0007 D2: その Plan 自身を含む祖先 Plan の数。
fn plan_depth(store: &task_core::SqliteStore, task: &Task) -> Result<u32, task_ops::OpsError> {
    let mut depth = 0;
    let mut current = Some(task.clone());
    let mut hops = 0;
    while let Some(t) = current {
        if t.kind == TaskKind::Plan {
            depth += 1;
        }
        hops += 1;
        if hops > 64 {
            break;
        }
        current = match t.parent_id {
            Some(p) => store.get(p)?,
            None => None,
        };
    }
    Ok(depth)
}

/// D4: 子待ちを抜ける Plan kind の親の `<artifacts_dir>/plan.json` を、review の暗黙の条件と同じ検証（[`read_plan`]）で
/// 読み直す。`workspace_dir` はその task の作業場所（無ければ `Err`）。
pub(crate) fn reread_plan(
    task: &Task,
    workspace_dir: Option<std::path::PathBuf>,
    check: &PlanCheck,
) -> Result<PlanOutput, String> {
    let dir = workspace_dir.ok_or_else(|| "the task has no workspace directory".to_string())?;
    let artifacts_dir = task_core::artifacts::artifacts_dir_for(task, &dir);
    let rel = task_core::artifacts::rel_from(&dir, &artifacts_dir);
    read_plan(&artifacts_dir, &rel, check)
}

/// `<artifacts_dir>/plan.json` を読み、`PlanOutput` として検証する（Plan kind の暗黙の条件。子待ちを抜ける Plan の親が
/// 読み直すのも同じ関数。ADR 2026-12-06-review-children-wait-from-events D4）。`Err` は判定の理由の文。
pub fn read_plan(
    artifacts_dir: &Path,
    artifacts_rel: &str,
    check: &PlanCheck,
) -> Result<PlanOutput, String> {
    let rel = format!("{artifacts_rel}/{PLAN_FILE_NAME}");
    let text = std::fs::read_to_string(artifacts_dir.join(PLAN_FILE_NAME))
        .map_err(|e| format!("{rel} not found or unreadable: {e}"))?;
    parse_and_validate(
        &text,
        check.depth,
        &check.limits,
        &check.genres,
        &check.repos,
    )
    .map_err(|e| format!("{rel}: {e}"))
}

/// 依存・完了条件・検査・作業範囲・出力の無い WorkUnit の spec（repair と暗黙の `main`）。`budget` は
/// `(max_turns, max_wall_secs)`（repair は class の既定 `RepairClass::budget`）。
pub fn bare_unit_spec(
    key: String,
    kind: task_core::WorkUnitKind,
    title: String,
    objective: String,
    budget: Option<(u32, u64)>,
) -> task_core::WorkUnitSpec {
    task_core::WorkUnitSpec {
        key,
        kind,
        title,
        objective,
        depends_on: vec![],
        done_when: vec![],
        checks: vec![],
        context: Default::default(),
        harness: None,
        features: None,
        budget: budget.map(|(turns, wall)| task_core::WorkUnitBudget {
            max_turns: Some(turns),
            max_wall_secs: Some(wall),
        }),
        outputs: vec![],
        phase: None,
    }
}

/// ADR-0074 D5・D6: repair の WorkUnit（ready）の行を作る。計画のある Task は既存の seq の続きに足し（事象は
/// `WorkUnitTransitioned`）、atomic な Task は暗黙の WorkUnit を `main`（done）として実体化した計画（origin
/// `Repair`、事象は `ExecutionPlanned`）を作る。行の最後が repair の WorkUnit。review・統合の repair と配送の
/// 局所修復（celeris `delivery`）が同じ形で使う。
pub fn repair_unit_rows(
    active_plan: Option<task_core::ExecutionPlanRow>,
    task: &Task,
    units: &[task_core::WorkUnitRow],
    spec: task_core::WorkUnitSpec,
    (reason, rationale): (&str, &str),
    now: &str,
) -> (
    Option<task_core::ExecutionPlanRow>,
    Vec<task_core::WorkUnitRow>,
    task_core::Event,
) {
    use task_core::WorkUnitStatus::{Done, Pending, Ready};
    let row = |plan_id: &str, seq, spec, status| {
        let (id, task_id) = (task_core::new_id(), task.id.to_string());
        task_core::WorkUnitRow::new(id, task_id, plan_id.into(), seq, spec, status, now.into())
    };
    if let Some(plan) = active_plan {
        let seq = units.iter().map(|u| u.seq).max().unwrap_or(0) + 1;
        let row = row(&plan.id, seq, spec, Ready);
        let ev = task_core::Event::WorkUnitTransitioned {
            work_unit_id: row.id.clone(),
            key: row.key.clone(),
            from: Pending,
            to: Ready,
            reason: reason.to_string(),
            run_id: None,
        };
        return (None, vec![row], ev);
    }
    let plan_id = task_core::new_id();
    let kind = task_core::WorkUnitKind::Implement;
    let (title, objective) = (task.title.clone(), task.objective.clone());
    let main_key = task_core::execution_plan::IMPLICIT_MAIN_KEY.to_string();
    let main = bare_unit_spec(main_key, kind, title, objective, None);
    let rows = vec![
        row(&plan_id, 0, main.clone(), Done),
        row(&plan_id, 1, spec.clone(), Ready),
    ];
    let plan_spec = task_core::ExecutionPlanSpec::v1(rationale.to_string(), vec![main, spec]);
    let plan_row = task_core::ExecutionPlanRow {
        id: plan_id.clone(),
        task_id: task.id.to_string(),
        version: 1,
        origin: task_core::PlanOrigin::Repair,
        planner_run_id: None,
        status: task_core::PlanStatus::Active,
        spec: plan_spec.clone(),
        created_at: now.to_string(),
        superseded_at: None,
    };
    let ev = task_core::Event::ExecutionPlanned {
        plan_id,
        version: 1,
        origin: task_core::PlanOrigin::Repair,
        supersedes: None,
        reason: Some(reason.to_string()),
        plan: Box::new(plan_spec),
    };
    (Some(plan_row), rows, ev)
}

/// 合成した `Review` kind のタスク（永続化しない。ADR-0007 D5 3.）。
pub fn synthetic_review_task(subject_task: &Task, run_id: &str, hint: &WorkerHint) -> Task {
    let now = time::OffsetDateTime::now_utc();
    Task {
        harness_id: None,
        requirements: Default::default(),
        tree: None,
        paused_at: None,
        routing: None,
        repos: Vec::new(),
        id: TaskId::new(),
        parent_id: Some(subject_task.id),
        kind: TaskKind::Review,
        title: format!("Review: {}", subject_task.title),
        objective: subject_task.objective.clone(),
        acceptance: subject_task.acceptance.clone(),
        inputs: vec![],
        depends_on: vec![],
        status: Status::Running,
        priority: subject_task.priority,
        worker_hint: hint.clone(),
        workspace: subject_task.workspace.clone(),
        budget: subject_task.budget,
        // ADR-0046 D4（Phase 59）: 合成したレビューのタスクは対象タスクの進め方を継ぐ
        // （前置きに mode の規則が出る）。
        skills: Vec::new(),
        mode: subject_task.mode,
        attempts: 0,
        lease: Some(task_core::Lease {
            worker_run_id: run_id.to_string(),
            expires_at: now + time::Duration::seconds(subject_task.budget.max_wall_secs as i64),
        }),
        created_at: now,
        updated_at: now,
        role: None,
        genre: None,
        aggregate: false,
        // ADR-0033 D2（監査 D-3）: 派生タスクは親の案件・途中目標・担当を継ぐ。
        project_id: subject_task.project_id,
        milestone_id: subject_task.milestone_id,
        assignee: subject_task.assignee.clone(),
        conversation: None,
        labels: Vec::new(),
        category: Default::default(),
    }
}

/// ADR-0117 D1/D2: `ReviewRequest` に載せる人の決定・回答と、先に出た決定的 check の結果。
struct ReviewHumanContext {
    inputs: ReviewHumanInputs,
    checks: Vec<ReviewCheckResult>,
    /// ADR 2026-10-07-worker-no-subagents-no-llm-cli D6。
    policy_violations: Vec<ReviewPolicyViolation>,
    /// ADR 2026-11-22-strategy-review-critic D3.4。
    critic: Option<Box<task_worker::protocol::StrategyCriticRequest>>,
    /// ADR 2026-12-07-goal-loop-real-llm-loop D1（reviewer run への入力 2・3）。goal_grader の付く root だけ `Some`。
    goal_grader: Option<Box<task_worker::protocol::GoalGraderReviewRequest>>,
}

impl ReviewHumanContext {
    /// reviewer run の `context.review`。対象 run の `done` の内容と人の文脈を 1 つにする。
    fn into_request(
        self,
        subject: &ReviewSubject,
        criteria: &[usize],
        material: FinalReviewMaterial,
    ) -> ReviewRequest {
        ReviewRequest {
            // ADR 2026-11-07-health-review-integration D3.5: 採用前の計画の設計 review の run（`SideReviewKind::Design` の
            // `Completion::SideReview` の経路）だけが持つ。ここは final review なので常に `None`。
            design: None,
            // ADR 2026-11-17-boundary-change-risk-review D3・付記 (i)・(iii): final review の差分の設計の節（覆われない
            // (class, path) の組があるときだけ。`health_review::input` が作る）。
            diff_design: material.diff_design,
            summary: subject.summary.clone(),
            evidence: subject.evidence.clone(),
            criteria: criteria.to_vec(),
            decisions: self.inputs.decisions,
            answers: self.inputs.answers,
            checks: self.checks,
            policy_violations: self.policy_violations,
            // ADR 2026-11-07-health-review-integration D4.2: candidate SHA ごとに 1 回作った材料。
            health: material.health,
            // ADR 2026-11-22-strategy-review-critic D3.4: 戦略の文書を作った task だけ `Some`。
            strategy_critic: self.critic,
            // ADR 2026-11-22-parent-checkpoint-evaluator D3.1: final review は親の途中評価の run ではないので常に `None`。
            parent_checkpoint: None,
            // ADR 2026-12-07-goal-loop-real-llm-loop D1: goal_grader の付く root だけ `Some`。
            goal_grader: self.goal_grader,
        }
    }
}

/// Reviewer run を実行し、判定と、その run 自身の結果（`WorkerFinished` 用。ADR-0014 D1）を返す。
#[allow(clippy::too_many_arguments)]
async fn run_reviewer(
    task: &Task,
    workspace_dir: &Path,
    artifacts_dir: &Path,
    artifacts_rel: &str,
    produced: &[ArtifactRef],
    subject: &ReviewSubject,
    criteria: &[usize],
    critic: Option<&critic::Critic>,
    human_context: ReviewHumanContext,
    run: ReviewerRun,
) -> (
    Result<Vec<Verdict>, ReviewerProviderFailure>,
    ReviewerRunRecord,
) {
    let mut record = ReviewerRunRecord {
        run_id: run.run_id.clone(),
        outcome: String::new(),
        usage: None,
    };
    let result = run_reviewer_inner(
        task,
        workspace_dir,
        artifacts_dir,
        artifacts_rel,
        produced,
        subject,
        criteria,
        critic,
        human_context,
        run,
        &mut record,
    )
    .await;
    (result, record)
}

/// ADR 2026-10-19-cos-registered-project-deploy D5: `runs/<run_id>/tmp` を作って adapter の env
/// （`TMPDIR`・`TMP`・`TEMP`）に重ねる。返す `RunTmpDir` が生きている間だけ dir がある。作れない、
/// または adapter が env を受けないときは元の adapter のまま（警告のみ）。
pub(crate) fn with_run_tmpdir(
    adapter: &Arc<dyn WorkerAdapter>,
    workspace_dir: &Path,
    run_id: &str,
) -> (
    Arc<dyn WorkerAdapter>,
    Option<task_worker::run_tmpdir::RunTmpDir>,
) {
    match task_worker::run_tmpdir::RunTmpDir::create(workspace_dir, run_id) {
        Ok(tmp) => match task_worker::configure_env(adapter, tmp.env()) {
            Ok(wrapped) => (wrapped, Some(tmp)),
            Err(task_worker::EnvNotAccepted) => {
                tracing::warn!(adapter = %adapter.id(), "adapter does not take env; the run TMPDIR was not applied");
                (Arc::clone(adapter), None)
            }
        },
        Err(e) => {
            tracing::warn!(run_id, error = %e, "run tmpdir: could not create; TMPDIR is left unchanged");
            (Arc::clone(adapter), None)
        }
    }
}

/// ADR 2026-12-07-goal-loop-real-llm-loop D1（reviewer run への入力 1）: goal_grader の付く review（`review.goal_grader` が
/// `Some`）の reviewer run の env に `CELERIS_RUN_ID`（worker の run と同じ名前 `task_ops::followup::ENV_RUN_ID`）= reviewer run
/// id を足す。reviewer はこの値で束の `bundle_id`・real_llm の `grader.run_id` を書く。goal_grader の無い review は元の adapter の
/// まま。adapter が env を受けなければ警告して元の adapter のまま（判定は結び付けの照合で `grader_run_mismatch` になり、到達の
/// 根拠に数えない）。
fn with_grader_run_id(
    adapter: Arc<dyn WorkerAdapter>,
    review: Option<&ReviewRequest>,
    run_id: &str,
) -> Arc<dyn WorkerAdapter> {
    if review.is_none_or(|r| r.goal_grader.is_none()) {
        return adapter;
    }
    let env = vec![(
        task_ops::followup::ENV_RUN_ID.to_string(),
        run_id.to_string(),
    )];
    match task_worker::configure_env(&adapter, env) {
        Ok(wrapped) => wrapped,
        Err(task_worker::EnvNotAccepted) => {
            tracing::warn!(adapter = %adapter.id(), run_id, "adapter does not take env; the goal grader run id was not applied");
            adapter
        }
    }
}

/// ADR 2026-10-20-mlsys-main2-fixes D1-3・ADR 2026-11-07-health-review-integration 付記 C3: reviewer の run（final review
/// と設計 review）の adapter を `run.token_budget` の watch の下で走らせる。task 木の token 予算が既に尽きていれば adapter
/// を起こさず、途中で達したら process tree を止める。どちらも `BudgetExhausted{Tokens}`（usage は最後の累積値）で終える。
/// watch は sink（`UsageProgress` を `observe` する）と同じ `Arc` であること。watch が無ければ adapter の run を待つだけ。
pub(crate) async fn run_within_token_budget(
    adapter: &Arc<dyn WorkerAdapter>,
    req: RunRequest,
    run: &ReviewerRun,
) -> Result<RunOutcome, task_worker::AdapterError> {
    let stopped = |watch: &crate::dispatcher::token_budget::TokenBudgetWatch| RunOutcome {
        terminal: watch.terminal(),
        exit_code: None,
    };
    if let Some(watch) = run.token_budget.as_ref().filter(|w| w.exceeded()) {
        return Ok(stopped(watch));
    }
    // ADR 2026-12-15-node-session-open-at-launch D1: 新規の Lead セッションの行は process を起こすここで書く。書けなくても
    // 判定は止めない（行が無ければ次の reviewer run も新規になる）。
    if let Some(Err(e)) = run.session.open.as_ref().map(|o| o.apply()) {
        tracing::warn!(run_id = %run.run_id, error = %e, "failed to record the new lead session; reviewing on it anyway");
    }
    let running = adapter.run(req, &run.run_id, run.limits, run.sink.as_ref());
    let Some(watch) = &run.token_budget else {
        return running.await;
    };
    tokio::pin!(running);
    tokio::select! {
        biased;
        _ = watch.wake.notified() => {
            if task_worker::kill_tree_with(&run.run_id, run.limits.kill_grace, None) {
                tokio::time::sleep(run.limits.kill_grace).await;
            }
            Ok(stopped(watch))
        },
        outcome = &mut running => outcome,
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_reviewer_inner(
    task: &Task,
    workspace_dir: &Path,
    artifacts_dir: &Path,
    artifacts_rel: &str,
    produced: &[ArtifactRef],
    subject: &ReviewSubject,
    criteria: &[usize],
    critic: Option<&critic::Critic>,
    human_context: ReviewHumanContext,
    run: ReviewerRun,
    record: &mut ReviewerRunRecord,
) -> Result<Vec<Verdict>, ReviewerProviderFailure> {
    // ADR 2026-11-22-strategy-review-critic D3.3: 判定できなかった run は Critic も不合格にする。
    let fail_all = |reason: String| -> Result<Vec<Verdict>, ReviewerProviderFailure> {
        Ok(not_evaluated(criteria, critic, &reason))
    };
    let subject_genre = run.subject_genre.clone();
    let review_path = artifacts_dir.join(REVIEW_FILE_NAME);
    let review_rel = format!("{artifacts_rel}/{REVIEW_FILE_NAME}");
    // 前回のレビュー run の出力を今回の結果と誤読しない（ADR-0007 D1）。
    let _ = std::fs::remove_file(&review_path);

    let mut review_task = synthetic_review_task(task, &run.run_id, &run.hint);
    if let Some(node) = &run.node {
        review_task.assignee = Some(node.id.clone());
    }
    let req = RunRequest {
        llm_route: Some(run.llm_route.clone()),
        cargo_target_dir: run.cargo_target_dir.clone(),
        protocol: PROTOCOL_VERSION,
        task: review_task,
        workspace: workspace_dir.to_path_buf(),
        // ADR-0041 D1: Reviewer run は判定だけで編集しないので、worktree ではなく対象タスクの
        // ディレクトリ（成果物と `tree/` がある場所）で動かす。
        work_dir: None,
        // ADR-0036 D2: レビューは対象タスクの成果物についての判定なので、対象タスクの成果物ディレクトリを使う
        // （`review.json` もその中に書かせる）。
        artifacts_dir: artifacts_dir.to_path_buf(),
        context: RunContext {
            node: run.node.clone(),
            profile: run.profile.clone(),
            skills: run.skills.clone(),
            prior_review: human_context.inputs.stale_findings.clone(),
            lineage: human_context.inputs.lineage.clone(),
            inputs: produced.to_vec(),
            // ADR-0117 D1: `RunContext.answers` は worker run 用。人の回答は `ReviewRequest.answers` に載せる。
            answers: vec![],
            review: Some(human_context.into_request(subject, criteria, run.material.clone())),
            role: None,
            // ADR-0027 D1: Reviewer run は委譲しない（M8 相当）。
            available_genres: Vec::new(),
            // Phase 38（ADR-0028 追記）: 対象タスクの分野の manifest だけは渡す（ハーネスで動く分野の
            // 成果物の名前は固定で、`papers.json` は検索コーパスであって答えではない、を伝えるため）。
            subject_genre: subject_genre.clone(),
            // ADR-0054 D1（Phase 67）: 部署の根ノードの継続セッション（`kind = lead`）。部署が無い・
            // アダプタが対応しない run では `None` / 空（Phase 66 までとバイト単位で同じ）。
            session: run.session.handle.clone(),
            session_diff: run.session.diff.clone(),
            // ADR-0033 D4 / D6: Reviewer run は「人」ではなく独立した判定なので、役職・記憶・やり取り・
            // 組織図は渡さない（判定は成果物と条件だけで決める）。
            ..RunContext::default()
        },
    };
    let tag = format!("reviewer({})", run.run_id);
    let review = req.context.review.clone();
    // ADR 2026-11-06-misplaced-report-recovery-generalized D3: 誤配置した review.json の回収の基準時刻。
    let run_started = std::time::SystemTime::now();
    // reviewer の process にも run 専用の `TMPDIR` を与える（この関数を抜けると消える）。
    let (adapter, _run_tmp) = with_run_tmpdir(&run.adapter, workspace_dir, &run.run_id);
    let adapter = with_grader_run_id(adapter, review.as_ref(), &run.run_id);
    run.sink
        .progress(&format!("started (adapter={})", adapter.id()));
    // 予算切れは下の `BudgetExhausted` の経路（次の入口で failed）。
    let result = run_within_token_budget(&adapter, req, &run).await;
    let outcome = match result {
        Ok(o) => o,
        Err(e) => {
            // ADR-0054 D2（Phase 113）: アダプタが分類できた供給側失敗（Throttled/Exhausted/
            // AuthFailed）はこれまでどおり `Some(outcome)`。分類できなかったもの（`Io`/`Serde`/
            // `Other`。spawn 前の UUID 拒否や、プロセス起動そのものの失敗を含む）も、もう
            // `fail_all` しない — 「reviewer run 自身のインフラ都合の失敗」として `None` で返し、
            // ディスパッチャに `max_reviewer_retries` までのやり直しを任せる。
            run.sink.progress(&format!("adapter error: {e}"));
            let outcome = crate::dispatcher::provider_failure_outcome(&e);
            record.outcome = format!("requeue: adapter: {e}");
            return Err(ReviewerProviderFailure {
                outcome,
                message: format!("{tag}: {e}"),
            });
        }
    };
    // ADR 2026-10-20-mlsys-main2-fixes D5: どの終わり方の reviewer run も観測できた usage を残す（無ければ欠測）。
    // 取り出しは終端の型の 1 か所（ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-12（pivot-fix5）D1）。
    record.usage = outcome.terminal.usage();
    match outcome.terminal {
        Terminal::Done { summary, .. } => {
            run.sink.progress(&format!("done: {summary}"));
            record.outcome = format!("done: {summary}");
        }
        Terminal::Question { text, .. } => {
            run.sink.progress(&format!("question: {text}"));
            record.outcome = format!("question: {text}");
            return fail_all(format!(
                "{tag}: reviewer asked a question instead of judging: {text}"
            ));
        }
        Terminal::Error {
            message, retryable, ..
        } => {
            run.sink
                .progress(&format!("error(retryable={retryable}): {message}"));
            // ADR-0054 D2（Phase 113。実機障害 2026-09-23、タスク 01M35X86XTK84F97QW0CN5PGMR）:
            // `is_error` の結果・プロセス失敗・resume 拒否・レート制限文言はここに来る
            // （`terminal_from_result`/`(None, None)` クラッシュ分類が `Terminal::Error` にする）。
            // `retryable` なら「判定できなかっただけ」として `fail_all` せず、ディスパッチャに
            // `max_reviewer_retries` までのやり直しを任せる。`retryable = false`（`paperqa`/
            // `subprocess` の「やり直しても直らない」設定不備等）は従来どおり即座に不合格。
            if retryable {
                record.outcome = format!("requeue: reviewer run failed: {message}");
                return Err(ReviewerProviderFailure {
                    outcome: None,
                    message: format!("{tag}: reviewer run failed: {message}"),
                });
            }
            record.outcome = format!("error(retryable=false): {message}");
            return fail_all(format!("{tag}: reviewer run failed: {message}"));
        }
        // ADR-0072 D7（Phase E1）: reviewer run は continuation の対象外（graceful yield の前置きも
        // 付けない。D10）。同じ claude-code の実行経路を通るので理論上は起こりうるが、起きたときは
        // 「判定できなかっただけ」として reviewer のやり直し（`max_reviewer_retries`）に任せる
        // （`retryable = true` の `Terminal::Error` と同じ扱い）。
        Terminal::BudgetExhausted { kind, message, .. } => {
            run.sink
                .progress(&format!("budget exhausted ({kind:?}): {message}"));
            record.outcome = format!("requeue: reviewer run failed: budget exhausted: {message}");
            return Err(ReviewerProviderFailure {
                outcome: None,
                message: format!("{tag}: reviewer run failed: budget exhausted: {message}"),
            });
        }
        Terminal::Yielded { .. } => {
            run.sink.progress("yielded instead of judging");
            record.outcome = "requeue: reviewer run yielded instead of judging".to_string();
            return Err(ReviewerProviderFailure {
                outcome: None,
                message: format!("{tag}: reviewer run yielded instead of judging"),
            });
        }
        // ADR-0090: reviewer run は job を待たない（wait を書いても判定の代わりにはならない）。やり直しに任せる。
        Terminal::Waiting { .. } => {
            run.sink
                .progress("asked for a cluster job wait instead of judging");
            record.outcome =
                "requeue: reviewer run asked for a cluster job wait instead of judging".to_string();
            return Err(ReviewerProviderFailure {
                outcome: None,
                message: format!(
                    "{tag}: reviewer run asked for a cluster job wait instead of judging"
                ),
            });
        }
    }
    // ADR 2026-11-06-misplaced-report-recovery-generalized D3: 期待 path に無く、run 中に書かれた
    // review.json が探索範囲にちょうど 1 件あれば期待 path へ copy して下の通常の検証にかける。
    // 0 件・古い 1 件は期待 path が空のまま（下の not found）、複数件は推測せず不合格。
    if let Some(Terminal::Error { message, .. }) = task_worker::result_location::misplaced_report(
        REVIEW_FILE_NAME,
        artifacts_dir,
        workspace_dir,
        run_started,
    )
    .await
    {
        return fail_all(format!("{tag}: {message}"));
    }
    let text = match std::fs::read_to_string(&review_path) {
        Ok(t) => t,
        Err(e) => return fail_all(format!("{tag}: {review_rel} not found or unreadable: {e}")),
    };
    // ADR 2026-11-07-health-review-integration D5: health を渡した review は health verdict も読んで写す。
    // ADR 2026-11-17-boundary-change-risk-review D3: `diff_design` を渡した review は `design` の合格も要る。
    // ADR 2026-11-22-strategy-review-critic D3.5: 読めた review は Critic の節も判定する（落ちたら `fail_all` が落とす）。
    Verdict::from_final_review(&text, review.as_ref(), criteria, &tag, &review_rel)
        .map(|mut verdicts| {
            verdicts.extend(critic.map(|c| c.judge(&text, workspace_dir, &tag)));
            verdicts
        })
        .or_else(fail_all)
}

/// ADR 2026-10-18-artifact-exists-directory: ディレクトリの成果物の要約。`dir` 以下の通常ファイル
/// （symlink は辿らず数えない）を再帰で集め、相対 path の辞書順に並べて
/// `"<path>\0<sha256>\n"` を連結したものの sha256 を合成ハッシュとする。戻り値は
/// （件数、並べた相対 path、合成ハッシュ）。
fn dir_artifact_digest(dir: &Path) -> std::io::Result<(usize, Vec<String>, String)> {
    use sha2::{Digest, Sha256};
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            let path = entry.path();
            if ty.is_dir() {
                walk(root, &path, out)?;
            } else if ty.is_file() {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned();
                let sha = sha256_file(&path).map_err(std::io::Error::other)?;
                out.push((rel, sha));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files)?;
    files.sort();
    let mut hasher = Sha256::new();
    for (rel, sha) in &files {
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        hasher.update(sha.as_bytes());
        hasher.update(b"\n");
    }
    let digest = format!("{:x}", hasher.finalize());
    let n = files.len();
    Ok((n, files.into_iter().map(|(rel, _)| rel).collect(), digest))
}

#[cfg(test)]
pub(crate) mod tests;
