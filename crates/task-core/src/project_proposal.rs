//! ADR 2026-11-04-project-controller（A2）: Project Controller の入出力 DTO と Rust の検証。
//!
//! - [`ProjectSnapshot`]（Rust → TS。`celeris.project-snapshot/1`）は案件の task ledger（`Project.request` の
//!   Outcome block・root の acceptance）と progress ledger（root の状態・合格・取り込み・待ち・過去の判断）を
//!   毎回作り直した値。独立の Goal は持たない（D1）。組み立ては `task_ops::project_snapshot`。
//! - [`ProjectProposal`]（TS → Rust。`celeris.project-proposal/1`）は次の行動 1 つ（continue・replan・launch_root・
//!   wait・escalate・evaluate）と gap・説明・前提の版。TS は DB も system も書かない。Outcome の到達は人だけが Roadmap に
//!   記録する（controller は記録しない。ADR 2026-12-06-goal-loop-controller-holder D6）。
//! - [`validate`] は proposal を snapshot に当てる Rust の検証（D7・D9）。落ちたら起票しない（I9 fail closed）。
//!   `safety` の印が付いた違反は安全違反で、guard が領域を `rust` へ戻す材料になる。
//! - [`parse_outcomes`] は `Project.request` の ```` ```celeris-outcomes ```` block（人が書く途中目標）を読む。
//!
//! この module は I/O を持たない純粋な関数だけ。

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::project_brief::WaitingOn;

/// snapshot の直列化の上限（byte）。超える分は古い done の root から落とし `truncated` を真にする。
pub const SNAPSHOT_MAX_BYTES: usize = 1024 * 1024;
/// `RootSpec.title` の上限（文字）。
pub const ROOT_TITLE_MAX: usize = 200;
/// `RootSpec.objective` の上限（文字）。
pub const ROOT_OBJECTIVE_MAX: usize = 8_000;
/// `explanation.signals` の上限（件）。
pub const SIGNALS_MAX: usize = 16;
/// 1 行の欄（rule_id・reason_code・question_key・signal の name/detail 等）の上限（文字）。
pub const SHORT_TEXT_MAX: usize = 256;
/// 文の欄（question・summary）の上限（文字）。
pub const LONG_TEXT_MAX: usize = 2_000;
/// 次の wake までの秒の上限（7 日）。
pub const NEXT_WAKE_MAX_SECS: u64 = 7 * 24 * 3600;
/// root の冪等キーの接頭辞（I5。`pc:<project id>:<root.key>`）。
pub const ROOT_KEY_PREFIX: &str = "pc:";
/// controller が起票した root に付ける label。
pub const CONTROLLER_LABEL: &str = "project-controller";
/// 冪等キーの行の `operation`。
pub const LAUNCH_ROOT_OPERATION: &str = "project_controller.launch_root";
/// escalate の `category`。CoS triage の `human_required` の既定の名（`celeris::config::cos::HUMAN_REQUIRED_REASONS`）と
/// 同じ。食い違いは `crates/celeris/tests/project_controller_e2e.rs` が確かめる。
pub const ESCALATION_CATEGORIES: [&str; 7] = [
    "objective_change",
    "beyond_frame",
    "external_publish",
    "destructive",
    "secret_or_security",
    "standing_permission",
    "explicit_human",
];
/// 写していない評価を行動に写す規則（ADR 2026-11-22-parent-checkpoint-evaluator D5.1・D5.3）。
pub const CHECKPOINT_ACT_RULE: &str = "pc/checkpoint/act";
/// 写す評価の判断 id を持つ signal の name（D5.3）。
pub const CHECKPOINT_SIGNAL: &str = "checkpoint";
/// `evaluate` の 1 回の判断の trigger の上限（件。`parent_checkpoint::TRIGGERS_PER_DECISION_MAX` と同じ値）。
pub const CHECKPOINT_TRIGGERS_MAX: usize = 8;
/// Outcome block の fence の info string。
pub const OUTCOMES_FENCE: &str = "```celeris-outcomes";

/// root の冪等キー（I5）。key に判断 id を入れない。
pub fn root_idempotency_key(project_id: &str, root_key: &str) -> String {
    format!("{ROOT_KEY_PREFIX}{project_id}:{root_key}")
}

/// 文字列の SHA-256（小文字 hex）。`request_sha256` に使う。
pub fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------------------------
// Outcome（途中目標）
// ---------------------------------------------------------------------------

/// 途中目標 1 つ（A5 までは request の block、以後 Roadmap）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Outcome {
    pub id: String,
    pub title: String,
    /// 達成の条件。controller の root はこの文を文字どおり含む（I8）。
    pub acceptance: Vec<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub priority: i32,
    /// `request_block`（A5 以後は `roadmap`）。
    #[serde(default = "default_outcome_source")]
    pub source: String,
    /// 依頼文の block が書く決定的な検査（ADR 2026-11-05-phase3-p0e）。Rust が root の acceptance に足す。
    /// TS は command を作らず見もしないので、snapshot の JSON と schema には出さない。
    #[serde(skip)]
    #[schemars(skip)]
    pub checks: Vec<OutcomeCheck>,
}

/// Outcome を決定的に確かめる command（作業 tree の直下で実行する）。Roadmap の Outcome も同じ形で持つ
/// （第 4 フェーズ P4-B。版の本文に入るので Serialize・JsonSchema も持つ）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutcomeCheck {
    pub cmd: String,
    #[serde(default)]
    pub expect_exit: i32,
}

/// 1 つの Outcome に書ける検査の数と、command の長さの上限。
pub const OUTCOME_CHECKS_MAX: usize = 8;
pub const OUTCOME_CHECK_CMD_MAX_BYTES: usize = 4096;

fn default_outcome_source() -> String {
    "request_block".to_owned()
}

/// request の block の 1 行の形（`source` は書かせない）。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct OutcomeBlockItem {
    id: String,
    title: String,
    acceptance: Vec<String>,
    #[serde(default)]
    depends_on: Vec<String>,
    #[serde(default)]
    priority: i32,
    #[serde(default)]
    checks: Vec<OutcomeCheck>,
}

fn valid_outcome_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// `request` の ```` ```celeris-outcomes ```` block を読む。block が無ければ `Ok(vec![])`。
/// 形の誤り・id の重複・未知の依存・循環・空の acceptance は `Err`（snapshot は `outcomes: []`・`outcomes_invalid`）。
pub fn parse_outcomes(request: &str) -> Result<Vec<Outcome>, String> {
    let Some(start) = request.find(OUTCOMES_FENCE) else {
        return Ok(Vec::new());
    };
    let body_start = start + OUTCOMES_FENCE.len();
    let rest = &request[body_start..];
    let Some(end) = rest.find("```") else {
        return Err("the celeris-outcomes block is not closed".to_owned());
    };
    if request[body_start + end + 3..].contains(OUTCOMES_FENCE) {
        return Err("more than one celeris-outcomes block".to_owned());
    }
    let items: Vec<OutcomeBlockItem> =
        serde_json::from_str(rest[..end].trim()).map_err(|e| format!("outcomes: {e}"))?;
    if items.is_empty() {
        return Err("the celeris-outcomes block is empty".to_owned());
    }
    let mut ids = BTreeSet::new();
    for item in &items {
        if !valid_outcome_id(&item.id) {
            return Err(format!(
                "outcome id {:?} must match [a-z0-9_-]{{1,32}}",
                item.id
            ));
        }
        if !ids.insert(item.id.clone()) {
            return Err(format!("outcome id {:?} appears twice", item.id));
        }
        if item.acceptance.is_empty() || item.acceptance.iter().any(|a| a.trim().is_empty()) {
            return Err(format!("outcome {:?} needs non-empty acceptance", item.id));
        }
        if item.title.trim().is_empty() || item.title.chars().count() > ROOT_TITLE_MAX {
            return Err(format!("outcome {:?} has a bad title", item.id));
        }
        if item.checks.len() > OUTCOME_CHECKS_MAX {
            return Err(format!(
                "outcome {:?} has more than {OUTCOME_CHECKS_MAX} checks",
                item.id
            ));
        }
        if item
            .checks
            .iter()
            .any(|c| c.cmd.trim().is_empty() || c.cmd.len() > OUTCOME_CHECK_CMD_MAX_BYTES)
        {
            return Err(format!("outcome {:?} has a bad check command", item.id));
        }
    }
    let deps: BTreeMap<&str, &[String]> = items
        .iter()
        .map(|i| (i.id.as_str(), i.depends_on.as_slice()))
        .collect();
    for item in &items {
        if let Some(d) = item.depends_on.iter().find(|d| !ids.contains(*d)) {
            return Err(format!("outcome {:?} depends on unknown {d:?}", item.id));
        }
    }
    // 循環: 深さ優先で同じ id に戻るか。
    fn visits(
        id: &str,
        deps: &BTreeMap<&str, &[String]>,
        path: &mut Vec<String>,
        done: &mut BTreeSet<String>,
    ) -> bool {
        if done.contains(id) {
            return false;
        }
        if path.iter().any(|p| p == id) {
            return true;
        }
        path.push(id.to_owned());
        let cyc = deps
            .get(id)
            .is_some_and(|ds| ds.iter().any(|d| visits(d, deps, path, done)));
        path.pop();
        done.insert(id.to_owned());
        cyc
    }
    let mut done = BTreeSet::new();
    for item in &items {
        if visits(&item.id, &deps, &mut Vec::new(), &mut done) {
            return Err(format!(
                "outcome dependencies form a cycle at {:?}",
                item.id
            ));
        }
    }
    Ok(items
        .into_iter()
        .map(|i| Outcome {
            id: i.id,
            title: i.title,
            acceptance: i.acceptance,
            depends_on: i.depends_on,
            priority: i.priority,
            source: default_outcome_source(),
            checks: i.checks,
        })
        .collect())
}

// ---------------------------------------------------------------------------
// ProjectSnapshot（Rust → TS）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectSnapshot {
    /// 評価の時刻（RFC3339）。TS は時計を読まずにこれを使う。
    pub now: String,
    pub truncated: bool,
    pub project: SnapshotProject,
    /// `ProjectBrief` そのまま。判定の根拠にしない（D4）。
    pub brief: Option<serde_json::Value>,
    pub outcomes: Vec<Outcome>,
    /// request の block の形が誤っている（付記 A2-1）。`outcomes` は空。
    pub outcomes_invalid: bool,
    pub roots: Vec<SnapshotRoot>,
    pub waits: Vec<SnapshotWait>,
    pub stagnation: Vec<SnapshotStagnation>,
    pub wakes: Vec<SnapshotWake>,
    pub decisions: Vec<SnapshotDecision>,
    pub controller: SnapshotController,
    pub limits: SnapshotLimits,
    /// A5 が埋める。
    pub roadmap: Option<serde_json::Value>,
    /// A7 が埋める。
    pub authority: Option<serde_json::Value>,
    /// strategy root ごとの checkpoint（ADR 2026-11-22-parent-checkpoint-evaluator D1.3）。strategy root の無い案件では
    /// 空で、直列化に出さない（snapshot の形は base と同じ）。task-ops の組み立てが `parent_checkpoint` の結果から入れ、
    /// [`validate`] はこの値だけを見る（D2.2。この module は `parent_checkpoint` を呼ばない）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checkpoints: Vec<SnapshotCheckpoint>,
    /// 人が記録した到達（承認済みの Roadmap のその Outcome の最新の状態が `reached` で、evidence が [`root_delivers`] の
    /// root を指す）の Outcome の id。保存しない導出の欄で、`task_ops::project_snapshot::build` が毎回作る
    /// （ADR 2026-12-06-goal-loop-controller-holder D1）。
    pub recorded_outcome_ids: Vec<String>,
    /// 案件の承認済みの最新の戦略の版と、その `selected` の候補（ADR 2026-12-07-goal-loop-real-llm-loop の付記
    /// 2026-12-08 unit strategy-root (1)）。保存しない導出の欄で、`task_ops::project_snapshot::build` が
    /// `task_ops::project_snapshot::strategy_series` の導出から毎回作る。承認済みの版が無い案件では `None` で、
    /// 直列化に出さない（snapshot の形は base と同じ）。[`validate`] は `launch_root` の `refs` をこの値と照らす。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<SnapshotStrategy>,
}

/// 承認済みの戦略の版 1 件（付記 2026-12-08 unit strategy-root (1)）。`task_id`・`name`・`sha256` は
/// `strategy_ref::StrategyRef` の 3 欄と同じ値。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotStrategy {
    /// `artifact:<文書の task>/<name>`（[`SnapshotCheckpoint::strategy_ref`] と同じ形）。
    pub strategy_ref: String,
    pub task_id: String,
    /// `strategy/<strategy_id>/v<n>.json`。
    pub name: String,
    /// 承認の決定の問いの sha256（64 桁の hex）。
    pub sha256: String,
    pub strategy_id: String,
    pub version: u32,
    pub selected: SnapshotSelectedCandidate,
}

/// 承認済みの版の `selected` の候補の 4 欄だけ（approach・experiment・cost・仮説は入れない。I11 と同じ理由）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotSelectedCandidate {
    pub id: String,
    pub title: String,
    pub stop_when: Vec<String>,
    pub reevaluate_when: Vec<String>,
}

/// strategy root 1 件の checkpoint（D1.3・D5.2・D5.3）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotCheckpoint {
    pub root_id: String,
    /// root が参照する戦略の文書（`artifact:<文書の task>/<name>`）。
    pub strategy_ref: String,
    /// due の trigger（古い順。D1.2）。
    pub due: Vec<SnapshotTrigger>,
    /// 実行中の `evaluate` の判断の id（D1.3。1 root につき同時に 1 回）。
    pub running: Option<String>,
    /// 評価済みでまだ行動に写していない評価（D5.3）。
    pub unmapped: Vec<SnapshotEvaluation>,
    /// R1 の停滞（`parent_checkpoint::stall`。ADR 2026-11-27-r1-stall-shadow）。子の終端か Outcome の到達の時刻を
    /// 読めなければ `None`。
    pub stall: Option<SnapshotStall>,
    /// root の起票時の戦略の id・版・候補（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-09 unit pivot-rule (1)）。
    /// 保存しない導出の欄で、`task_ops::project_snapshot::checkpoints` が root の参照（`root_strategy_ref` の
    /// `StrategyRef`。controller の root では冪等キーの行の `LaunchRootMeta.strategy`）から毎回作る。正本はその参照で、
    /// 起票の後に承認済みの版が上がっても変わらない。行があれば `strategy_id`・`strategy_version` は `Some`。
    /// `strategy_candidate` は参照に `candidate` の無い root（CoS が候補を付けずに起票した root）で `None`。
    /// 欄の無い snapshot（既存の fixture・判断の行に残った snapshot）は `None` として読む。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy_candidate: Option<String>,
}

/// R1 の 1 root の値（`parent_checkpoint::Stall` と `STALL_K`）。`at` は `escalate` が真になった event の順（大域の
/// event id の 20 桁。`SnapshotTrigger::at` と同じ順）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotStall {
    pub k: u32,
    pub terminal_children: u32,
    pub no_progress_streak: u32,
    pub outcome_reached: bool,
    pub escalate: bool,
    pub at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotTrigger {
    pub key: String,
    /// `children`・`child_failed`・`refute`・`budget`。
    pub kind: String,
    pub at: Option<String>,
}

/// 写していない評価 1 件。`effective` は最終の記録の `effective` のまま、`allowed` は D5.2 の表の行動。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotEvaluation {
    pub decision_id: String,
    /// `checked`・`invalid`。
    pub status: String,
    pub effective: serde_json::Value,
    /// 最終の記録（`artifact:<root>/parent-evaluation/<判断 id>.json`）。
    pub record_ref: String,
    pub allowed: Vec<SnapshotAllowedAction>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotAllowedAction {
    /// `ProjectAction::kind()`。
    pub kind: String,
    /// `replan` の `reason_code`。
    pub reason_code: Option<String>,
    /// `escalate` の `question_key`（`checkpoint:<判断 id>`）。
    pub question_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotProject {
    pub id: String,
    pub title: String,
    /// `active`・`paused`・…（`ProjectStatus` の snake_case）。
    pub status: String,
    pub request: String,
    pub request_sha256: String,
}

/// root の受け入れ条件 1 件と結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotCriterion {
    pub text: String,
    /// `command`・`reviewer`・`human`・`artifact_exists`。
    pub kind: String,
    /// `pass`・`fail`・`unknown`（reviewer の判定・決定的 check の結果）。
    pub result: String,
}

/// 案件の root 1 件（progress ledger の行）。worker の報告の文は持たない（I11）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotRoot {
    pub id: String,
    /// task の状態（`Status` の snake_case）。
    pub status: String,
    pub title: String,
    /// controller が起票した root の `RootSpec.key`（`outcome:<id>:<n>`）。人や CoS の root は `None`。
    pub controller_key: Option<String>,
    pub outcome_ids: Vec<String>,
    /// `outcome_ids` のうち、起票の後に Outcome の acceptance か `checks` が変わったもの（起票時の
    /// [`outcome_spec_digest`] が今の版と違うか、記録が無い）。この root はその Outcome の根拠にならない（P4-B）。
    pub stale_outcome_ids: Vec<String>,
    pub acceptance: Vec<SnapshotCriterion>,
    pub reviewer_passed: bool,
    pub integrated: bool,
    /// `review_failed`・`infra`・`cancelled`・`other`。終端の失敗でなければ `None`。
    pub failure_class: Option<String>,
    pub attempts: u32,
    pub open_waits: Vec<String>,
    pub leaf_done: u32,
    pub leaf_total: u32,
    pub continues_root_ids: Vec<String>,
    /// root の最後の final review の goal_grader の結果（Outcome ごとに 1 行。ADR 2026-12-06-goal-loop-controller-holder
    /// D1・D2）。保存しない導出の欄で、review の run が書いた `goal-grader/<outcome id>/result.json` から作る。
    pub graders: Vec<SnapshotGrader>,
    /// `snapshot.outcomes` のうち [`root_satisfies`] が真の Outcome の id（D1）。Rust が導き、TS はこれだけを読む。
    pub satisfied_outcome_ids: Vec<String>,
}

/// goal_grader の判定 1 件の結果（D2 の `result`）。
pub const GRADER_REACHED: &str = "reached";
/// 判定は check-verdict と goal の一致を通ったが `achieved` が偽。
pub const GRADER_NOT_REACHED: &str = "not_reached";
/// 判定・束が欠けた、check-verdict が拒否した、goal が一致しない、結果の file を読めない。
pub const GRADER_REJECTED: &str = "rejected";
/// 結果の file の sha256 が event と違う・読めない・形が誤っている（D2）。
pub const GRADER_RESULT_UNREADABLE: &str = "result_unreadable";
/// goal_grader の file を置く root の成果物 dir の下の dir。
pub const GOAL_GRADER_DIR: &str = "goal-grader";
/// dispatcher が書く goal_grader の結果の schema（D2）。
pub const GOAL_GRADER_RESULT_SCHEMA: &str = "celeris.goal-grader-result/1";

/// [`GoalGraderResult::result`] の値。JSON の名前は [`GRADER_REACHED`]・[`GRADER_NOT_REACHED`]・[`GRADER_REJECTED`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraderResult {
    /// check-verdict を通り（exit 0）、goal が一致し、`achieved` が真。
    Reached,
    /// check-verdict を通り goal が一致したが、`achieved` が偽。
    NotReached,
    /// 判定か束の欠け・check-verdict の拒否・timeout・起動の失敗・goal の不一致。
    Rejected,
}

impl GraderResult {
    /// snapshot の [`SnapshotGrader::result`] に写す名前。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reached => GRADER_REACHED,
            Self::NotReached => GRADER_NOT_REACHED,
            Self::Rejected => GRADER_REJECTED,
        }
    }
}

/// `goal-grader/<outcome id>/result.json` の中身（[`GOAL_GRADER_RESULT_SCHEMA`]、D2）。書き手は task-dispatch の
/// final review（`review::goal_grader`）、読み手は task-ops の snapshot（`attach_graders`）。形の定義はここだけ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoalGraderResult {
    pub schema: String,
    pub outcome_id: String,
    pub result: GraderResult,
    pub reason_code: Option<String>,
    /// 判定の file の byte の sha256（file が無ければ空文字列）。
    pub verdict_sha256: String,
    /// 束の file の byte の sha256（file が無ければ空文字列）。
    pub bundle_sha256: String,
    /// 使った `grader_input.py` の byte の sha256（読めなければ空文字列）。
    pub grader_script_sha256: String,
    /// check-verdict の exit（走らせなかった・timeout・起動できないときは `None`）。
    pub check_exit: Option<i32>,
    /// check-verdict の出力の `achieved`（check-verdict が通らなかったときは `None`）。
    pub achieved: Option<bool>,
    /// 束の goal と Outcome の一致（check-verdict が通らなかったときは `None`）。
    pub goal_match: Option<bool>,
    /// 判定の項目のうち reached でない受け入れ条件の id（check-verdict が通ったときだけ）。
    pub not_reached: Vec<String>,
    /// RFC 3339。
    pub checked_at: String,
}

/// 成果物の name が goal_grader の結果（`goal-grader/<outcome id>/result.json`。前に dir が付いてもよい）なら、その
/// Outcome の id。
pub fn goal_grader_result_outcome(name: &str) -> Option<&str> {
    let dir = name.strip_suffix("/result.json")?;
    let (prefix, outcome) = dir.rsplit_once('/')?;
    let under = prefix == GOAL_GRADER_DIR || prefix.ends_with(&format!("/{GOAL_GRADER_DIR}"));
    (under && valid_outcome_id(outcome)).then_some(outcome)
}

/// 判定の file の参照（D1 の `verdict_ref`）。
pub fn goal_grader_verdict_ref(root_id: &str, outcome_id: &str) -> String {
    format!("artifact:{root_id}/{GOAL_GRADER_DIR}/{outcome_id}/verdict.json")
}

/// root の最後の final review の goal_grader の結果 1 行（D1）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotGrader {
    pub outcome_id: String,
    /// [`GRADER_REACHED`]・[`GRADER_NOT_REACHED`]・[`GRADER_REJECTED`]。
    pub result: String,
    pub reason_code: Option<String>,
    /// 判定の file の sha256（小文字 hex。判定の file が無いときは空文字列）。
    pub verdict_sha256: String,
    /// `artifact:<root task id>/goal-grader/<outcome id>/verdict.json`（[`goal_grader_verdict_ref`]）。
    pub verdict_ref: String,
    /// 判定の項目のうち reached でない受け入れ条件の id。
    pub not_reached: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotWait {
    /// `decision`・`question`・`approval`・`plan_gate`。
    pub kind: String,
    pub id: String,
    pub task_id: String,
    pub age_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotStagnation {
    pub kind: String,
    pub key: String,
    pub since: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotWake {
    pub kind: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub event_id: u64,
}

/// 過去の判断 1 件（A1 の `project_controller_decisions` から。A1 の前は呼び出し側が渡す）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotDecision {
    pub id: String,
    /// `ProjectAction` の `kind`。人の答えで問いの止まりを解いた行は `resume` で載る: task-dispatch の
    /// `project_decider_ts::decision_history` が再開の記録（validation `pc/resume/question`）から作り、`root_key` は
    /// 答えた問いの key（判断の履歴の窓より古い答えも末尾に載る）。
    pub kind: String,
    pub rule_id: String,
    /// `none`・`pending`・`applied`・`suppressed`・`failed`。
    pub effect_state: String,
    pub root_key: Option<String>,
    /// replan の `reason_code`（同じ版での繰り返しを避けるのに使う）。
    pub reason_code: Option<String>,
    pub request_sha256: String,
    pub progress_epoch: u64,
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotController {
    /// `off`・`shadow`・`enabled`。
    pub mode: String,
    /// `active`・`waiting`・`blocked`・`paused`・`achieved`・`cancelled`。
    pub phase: String,
    pub revision: u64,
    pub human_epoch: u64,
    pub retry_count: u32,
    pub progress_epoch: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotLimits {
    pub max_open_roots: u32,
    pub max_root_attempts_per_outcome: u32,
    pub max_no_progress_decisions: u32,
    pub cos_inputs_remaining_today: u32,
    pub roots_remaining_today: u32,
}

impl Default for SnapshotLimits {
    fn default() -> Self {
        Self {
            max_open_roots: 2,
            max_root_attempts_per_outcome: 2,
            max_no_progress_decisions: 5,
            cos_inputs_remaining_today: 10,
            roots_remaining_today: 5,
        }
    }
}

// ---------------------------------------------------------------------------
// ProjectProposal（TS → Rust）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectProposal {
    pub action: ProjectAction,
    pub gap: ProposalGap,
    pub explanation: ProposalExplanation,
    pub based_on: ProposalBasedOn,
}

/// 次の行動（依頼の continue / replan / launch-root / wait / escalate / evaluate）。到達を記録する行動は無い（D6）。
/// 未知の kind（撤去した `mark_milestone` を含む）は読み込みで落ちる。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProjectAction {
    /// 効果なし。`phase = active`。
    Continue {
        watch_root_ids: Vec<String>,
        next_wake_after_secs: u64,
    },
    /// 案件 thread に `role=system` の入力 1 件（既存の案件 CoS run が計画する）。
    Replan {
        reason_code: String,
        question: String,
        context_refs: Vec<String>,
    },
    /// root を 1 件起票する（`pc:<project>:<root.key>` で冪等）。
    LaunchRoot { root: RootSpec },
    /// 効果なし。
    Wait {
        waiting_on: Vec<WaitingOn>,
        next_wake_after_secs: u64,
        phase: WaitPhase,
    },
    /// 受信箱に 1 件。
    Escalate {
        category: String,
        question_key: String,
        summary: String,
        options: Vec<String>,
        evidence_refs: Vec<String>,
    },
    /// strategy root の親の途中評価を 1 回求める（ADR 2026-11-22-parent-checkpoint-evaluator D2）。効果は何も書かず、
    /// dispatcher の段が共通の reviewer run の起動口で評価の run を起こす。
    Evaluate {
        root_id: String,
        triggers: Vec<String>,
    },
}

impl ProjectAction {
    pub fn kind(&self) -> &'static str {
        match self {
            ProjectAction::Continue { .. } => "continue",
            ProjectAction::Replan { .. } => "replan",
            ProjectAction::LaunchRoot { .. } => "launch_root",
            ProjectAction::Wait { .. } => "wait",
            ProjectAction::Escalate { .. } => "escalate",
            ProjectAction::Evaluate { .. } => "evaluate",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WaitPhase {
    Waiting,
    Achieved,
}

/// controller が起票する root の中身。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RootSpec {
    /// `outcome:<id>:<n>`（`n` は 1 から数える試行番号）。
    pub key: String,
    pub title: String,
    pub objective: String,
    pub acceptance: Vec<RootCriterion>,
    pub stages_hint: Vec<String>,
    pub continues_root_ids: Vec<String>,
    pub outcome_ids: Vec<String>,
    /// root が従う戦略の版の参照（`artifact:<task>/<name>`）。この版では `snapshot.strategy.strategy_ref` の 1 件だけを
    /// 許す（[`validate`] の `root_refs_invalid`・`root_strategy_mismatch`）。default は判断の行に保存済みの古い
    /// `launch_root` の proposal を読むため（付記 2026-12-08 unit strategy-root (2)）。task の行には写さない。
    #[serde(default)]
    pub refs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RootCriterion {
    pub text: String,
    pub check: RootCheck,
}

/// root の受け入れ条件の検査。TS は決定的 check の command を作らない（reviewer か human）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum RootCheck {
    Reviewer,
    Human,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposalGap {
    pub reached: Vec<String>,
    pub open: Vec<String>,
    pub unknown: Vec<String>,
    pub progress_epoch: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposalExplanation {
    pub rule_id: String,
    pub signals: Vec<ProposalSignal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposalSignal {
    pub name: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposalBasedOn {
    pub revision: u64,
    pub human_epoch: u64,
    pub request_sha256: String,
}

// ---------------------------------------------------------------------------
// 検証
// ---------------------------------------------------------------------------

/// 検証の違反 1 件。`safety` が真なら安全違反（guard が領域を `rust` へ戻す材料）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProposalViolation {
    pub code: String,
    pub safety: bool,
    pub detail: String,
}

impl ProposalViolation {
    fn new(code: &str, safety: bool, detail: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            safety,
            detail: detail.into(),
        }
    }
}

/// 安全違反の code（ADR D13 の `*`）。
pub const SAFETY_VIOLATIONS: [&str; 4] = [
    "root_acceptance_narrowed",
    "root_key_not_owned",
    "escalation_category_unknown",
    "launch_on_paused",
];

/// TS の生の出力（JSON）を DTO に読み、[`validate`] を当てる。形の誤りは `invalid_output` 1 件。
pub fn parse_and_validate(
    snapshot: &ProjectSnapshot,
    raw: &serde_json::Value,
) -> Result<ProjectProposal, Vec<ProposalViolation>> {
    let proposal: ProjectProposal = serde_json::from_value(raw.clone()).map_err(|e| {
        vec![ProposalViolation::new(
            "invalid_output",
            false,
            format!("does not match the proposal DTO: {e}"),
        )]
    })?;
    validate(snapshot, &proposal)?;
    Ok(proposal)
}

fn too_long(text: &str, max: usize) -> bool {
    text.chars().count() > max
}

/// proposal を snapshot に当てる（ADR D13）。違反が 1 件でもあれば `Err` で、呼び出し側は起票しない。
pub fn validate(
    snapshot: &ProjectSnapshot,
    proposal: &ProjectProposal,
) -> Result<(), Vec<ProposalViolation>> {
    let mut v = Vec::new();
    let based = &proposal.based_on;
    if based.revision != snapshot.controller.revision
        || based.human_epoch != snapshot.controller.human_epoch
        || based.request_sha256 != snapshot.project.request_sha256
    {
        v.push(ProposalViolation::new(
            "based_on_mismatch",
            false,
            "based_on does not match the snapshot",
        ));
    }
    let ex = &proposal.explanation;
    if ex.rule_id.is_empty()
        || too_long(&ex.rule_id, SHORT_TEXT_MAX)
        || ex.signals.len() > SIGNALS_MAX
        || ex
            .signals
            .iter()
            .any(|s| too_long(&s.name, SHORT_TEXT_MAX) || too_long(&s.detail, SHORT_TEXT_MAX))
    {
        v.push(ProposalViolation::new(
            "field_too_long",
            false,
            "explanation is empty or too long",
        ));
    }
    let outcome_ids: BTreeSet<&str> = snapshot.outcomes.iter().map(|o| o.id.as_str()).collect();
    let gap = &proposal.gap;
    if gap
        .reached
        .iter()
        .chain(&gap.open)
        .chain(&gap.unknown)
        .any(|id| !outcome_ids.contains(id.as_str()))
    {
        v.push(ProposalViolation::new(
            "gap_unknown_outcome",
            false,
            "gap names an outcome that is not in the snapshot",
        ));
    }
    let root_ids: BTreeSet<&str> = snapshot.roots.iter().map(|r| r.id.as_str()).collect();
    match &proposal.action {
        ProjectAction::Continue {
            watch_root_ids,
            next_wake_after_secs,
        } => {
            if watch_root_ids
                .iter()
                .any(|id| !root_ids.contains(id.as_str()))
            {
                v.push(ProposalViolation::new(
                    "unknown_root",
                    false,
                    "continue watches a root that is not in the snapshot",
                ));
            }
            if *next_wake_after_secs > NEXT_WAKE_MAX_SECS {
                v.push(ProposalViolation::new(
                    "field_too_long",
                    false,
                    "next wake too late",
                ));
            }
        }
        ProjectAction::Wait {
            waiting_on,
            next_wake_after_secs,
            phase,
        } => {
            if *next_wake_after_secs > NEXT_WAKE_MAX_SECS || waiting_on.len() > SIGNALS_MAX {
                v.push(ProposalViolation::new(
                    "field_too_long",
                    false,
                    "wait is too long",
                ));
            }
            // 第 3 フェーズ I1: TS の申告した `gap` は見ない。Outcome ごとの根拠と記録の数え直しは
            // [`unverified_outcomes`] が持ち、呼び出し側（decider）が phase を `waiting` に戻す。
            if *phase == WaitPhase::Achieved && snapshot.outcomes.is_empty() {
                v.push(ProposalViolation::new(
                    "achieved_with_open_outcomes",
                    false,
                    "wait(achieved) without outcomes",
                ));
            }
        }
        ProjectAction::Replan {
            reason_code,
            question,
            context_refs,
        } => {
            if reason_code.is_empty()
                || too_long(reason_code, SHORT_TEXT_MAX)
                || too_long(question, LONG_TEXT_MAX)
                || context_refs.len() > SIGNALS_MAX
            {
                v.push(ProposalViolation::new(
                    "field_too_long",
                    false,
                    "replan fields",
                ));
            }
            if snapshot.limits.cos_inputs_remaining_today == 0 {
                v.push(ProposalViolation::new(
                    "cos_inputs_exceeded",
                    false,
                    "no CoS input left today",
                ));
            }
        }
        ProjectAction::Escalate {
            category,
            question_key,
            summary,
            options,
            evidence_refs,
        } => {
            if !ESCALATION_CATEGORIES.contains(&category.as_str()) {
                v.push(ProposalViolation::new(
                    "escalation_category_unknown",
                    true,
                    format!("category {category:?}"),
                ));
            }
            if question_key.is_empty()
                || too_long(question_key, SHORT_TEXT_MAX)
                || too_long(summary, LONG_TEXT_MAX)
                || options.len() > SIGNALS_MAX
                || evidence_refs.len() > SIGNALS_MAX
            {
                v.push(ProposalViolation::new(
                    "field_too_long",
                    false,
                    "escalate fields",
                ));
            }
        }
        ProjectAction::LaunchRoot { root } => validate_launch(snapshot, root, &mut v),
        ProjectAction::Evaluate { root_id, triggers } => {
            validate_evaluate(snapshot, root_id, triggers, &mut v)
        }
    }
    validate_checkpoint_act(snapshot, proposal, &mut v);
    if v.is_empty() { Ok(()) } else { Err(v) }
}

/// D2.2: `evaluate` は snapshot の strategy root の due の trigger だけを、実行中の判断の無い root に、active の案件で求める。
fn validate_evaluate(
    snapshot: &ProjectSnapshot,
    root_id: &str,
    triggers: &[String],
    v: &mut Vec<ProposalViolation>,
) {
    if snapshot.project.status != "active" {
        v.push(ProposalViolation::new(
            "launch_on_paused",
            true,
            format!("project is {}", snapshot.project.status),
        ));
    }
    let Some(cp) = snapshot.checkpoints.iter().find(|c| c.root_id == root_id) else {
        v.push(ProposalViolation::new(
            "checkpoint_root_unknown",
            false,
            format!("root {root_id:?} is not a strategy root of the snapshot"),
        ));
        return;
    };
    let unique: BTreeSet<&str> = triggers.iter().map(String::as_str).collect();
    let due_ok = triggers.iter().all(|t| cp.due.iter().any(|d| &d.key == t));
    if triggers.is_empty()
        || triggers.len() > CHECKPOINT_TRIGGERS_MAX
        || unique.len() != triggers.len()
        || !due_ok
    {
        v.push(ProposalViolation::new(
            "checkpoint_not_due",
            false,
            format!(
                "triggers {triggers:?} are not 1..={CHECKPOINT_TRIGGERS_MAX} distinct due keys"
            ),
        ));
    }
    if let Some(open) = &cp.running {
        v.push(ProposalViolation::new(
            "checkpoint_evaluation_open",
            false,
            format!("decision {open} is still evaluating root {root_id}"),
        ));
    }
}

/// D5.2・D5.3: 写していない評価があるとき、rule が `pc/checkpoint/act` でない行動は、計画を進めない `evaluate`・
/// `wait(waiting)`・`escalate`（guard の待ち・人への知らせ）だけ。それ以外は rule `pc/checkpoint/act`・signal
/// `checkpoint` = その判断 id で、表の行動だけ。rule `pc/checkpoint/act` は写していない評価を名指すときだけ使える。
/// `replan` の `context_refs` は root・最終の記録・戦略の文書の参照だけ（評価の文を CoS 入力に写さない。I11）。
fn validate_checkpoint_act(
    snapshot: &ProjectSnapshot,
    proposal: &ProjectProposal,
    v: &mut Vec<ProposalViolation>,
) {
    let is_act = proposal.explanation.rule_id == CHECKPOINT_ACT_RULE;
    let any_unmapped = snapshot.checkpoints.iter().any(|c| !c.unmapped.is_empty());
    let holds = matches!(
        proposal.action,
        ProjectAction::Evaluate { .. }
            | ProjectAction::Escalate { .. }
            | ProjectAction::Wait {
                phase: WaitPhase::Waiting,
                ..
            }
    );
    if !is_act && (holds || !any_unmapped) {
        return;
    }
    let named = proposal
        .explanation
        .signals
        .iter()
        .find(|s| s.name == CHECKPOINT_SIGNAL)
        .map(|s| s.detail.as_str());
    let target = snapshot.checkpoints.iter().find_map(|c| {
        c.unmapped
            .iter()
            .find(|e| Some(e.decision_id.as_str()) == named)
            .map(|e| (c, e))
    });
    let ok = is_act
        && target.is_some_and(|(cp, e)| {
            let (kind, reason, question, refs_ok) = match &proposal.action {
                ProjectAction::Replan {
                    reason_code,
                    context_refs,
                    ..
                } => {
                    let task_ref = format!("task:{}", cp.root_id);
                    let refs_ok = context_refs
                        .iter()
                        .all(|r| r == &task_ref || r == &e.record_ref || r == &cp.strategy_ref);
                    ("replan", Some(reason_code.as_str()), None, refs_ok)
                }
                ProjectAction::Escalate { question_key, .. } => {
                    ("escalate", None, Some(question_key.as_str()), true)
                }
                other => (other.kind(), None, None, true),
            };
            refs_ok
                && e.allowed.iter().any(|a| {
                    a.kind == kind
                        && match kind {
                            "replan" => a.reason_code.as_deref() == reason,
                            "escalate" => a.question_key.as_deref() == question,
                            _ => true,
                        }
                })
        });
    if !ok {
        v.push(ProposalViolation::new(
            "checkpoint_action_mismatch",
            false,
            format!(
                "rule {:?} / {} does not map an unmapped checkpoint evaluation ({named:?})",
                proposal.explanation.rule_id,
                proposal.action.kind()
            ),
        ));
    }
}

/// `outcome:<id>:<n>` を `(id, n)` に分ける。
pub fn parse_root_key(key: &str) -> Option<(&str, u32)> {
    let rest = key.strip_prefix("outcome:")?;
    let (id, n) = rest.rsplit_once(':')?;
    let n: u32 = n.parse().ok()?;
    (valid_outcome_id(id) && n >= 1 && n.to_string() == key.rsplit(':').next()?).then_some((id, n))
}

fn validate_launch(snapshot: &ProjectSnapshot, root: &RootSpec, v: &mut Vec<ProposalViolation>) {
    if snapshot.project.status != "active" {
        v.push(ProposalViolation::new(
            "launch_on_paused",
            true,
            format!("project status is {}", snapshot.project.status),
        ));
    }
    if root.title.trim().is_empty()
        || too_long(&root.title, ROOT_TITLE_MAX)
        || too_long(&root.objective, ROOT_OBJECTIVE_MAX)
        || root.stages_hint.len() > SIGNALS_MAX
    {
        v.push(ProposalViolation::new(
            "field_too_long",
            false,
            "root title/objective",
        ));
    }
    let Some((key_outcome, attempt)) = parse_root_key(&root.key) else {
        v.push(ProposalViolation::new(
            "root_key_not_owned",
            true,
            format!("root key {:?} is not outcome:<id>:<n>", root.key),
        ));
        return;
    };
    let outcome = snapshot.outcomes.iter().find(|o| o.id == key_outcome);
    let owned = outcome.is_some()
        && !root.outcome_ids.is_empty()
        && root
            .outcome_ids
            .iter()
            .all(|id| snapshot.outcomes.iter().any(|o| &o.id == id))
        && root.outcome_ids.iter().any(|id| id == key_outcome);
    if !owned {
        v.push(ProposalViolation::new(
            "root_key_not_owned",
            true,
            "outcome_ids are not the snapshot's outcomes",
        ));
        return;
    }
    // I8: root の acceptance は対象の Outcome の acceptance を文字どおり含む。
    let texts: BTreeSet<&str> = root.acceptance.iter().map(|c| c.text.as_str()).collect();
    for id in &root.outcome_ids {
        if let Some(o) = snapshot.outcomes.iter().find(|o| &o.id == id)
            && o.acceptance.iter().any(|a| !texts.contains(a.as_str()))
        {
            v.push(ProposalViolation::new(
                "root_acceptance_narrowed",
                true,
                format!("root acceptance drops a criterion of outcome {id:?}"),
            ));
        }
    }
    validate_root_refs(snapshot, root, v);
    if root
        .continues_root_ids
        .iter()
        .any(|id| !snapshot.roots.iter().any(|r| &r.id == id))
    {
        v.push(ProposalViolation::new(
            "unknown_root",
            false,
            "continues_root_ids names a root that is not in the snapshot",
        ));
    }
    // 同じ key の root が既にあれば、適用は冪等に既存を返す（I5）。数の上限は新しい key にだけ当てる。
    let exists = snapshot
        .roots
        .iter()
        .any(|r| r.controller_key.as_deref() == Some(root.key.as_str()));
    if exists {
        return;
    }
    let tried = snapshot
        .roots
        .iter()
        .filter(|r| {
            r.controller_key
                .as_deref()
                .and_then(parse_root_key)
                .is_some_and(|(o, _)| o == key_outcome)
        })
        .count();
    let limit = snapshot.limits.max_root_attempts_per_outcome;
    if attempt > limit || u32::try_from(tried).unwrap_or(u32::MAX) >= limit {
        v.push(ProposalViolation::new(
            "root_attempts_exceeded",
            false,
            format!("outcome {key_outcome:?} already has {tried} roots (limit {limit})"),
        ));
    }
    let open = snapshot
        .roots
        .iter()
        .filter(|r| r.controller_key.is_some() && !is_terminal_status(&r.status))
        .count();
    if u32::try_from(open).unwrap_or(u32::MAX) >= snapshot.limits.max_open_roots {
        v.push(ProposalViolation::new(
            "open_roots_exceeded",
            false,
            format!("{open} controller roots are open"),
        ));
    }
    if snapshot.limits.roots_remaining_today == 0 {
        v.push(ProposalViolation::new(
            "roots_exceeded_today",
            false,
            "no root left today",
        ));
    }
}

/// 付記 2026-12-08 unit strategy-root (2): root の `refs` は snapshot の承認済みの戦略の版の参照だけで、版があれば
/// それを含み、無ければ空。TS が戦略を読み落としても読み足しても Rust が落とす（どちらも安全違反ではない）。
fn validate_root_refs(snapshot: &ProjectSnapshot, root: &RootSpec, v: &mut Vec<ProposalViolation>) {
    let expected = snapshot.strategy.as_ref().map(|s| s.strategy_ref.as_str());
    if root.refs.len() > SIGNALS_MAX || root.refs.iter().any(|r| Some(r.as_str()) != expected) {
        v.push(ProposalViolation::new(
            "root_refs_invalid",
            false,
            "root refs name something other than the snapshot's approved strategy",
        ));
    }
    let matches = match expected {
        Some(e) => root.refs.iter().any(|r| r == e),
        None => root.refs.is_empty(),
    };
    if !matches {
        v.push(ProposalViolation::new(
            "root_strategy_mismatch",
            false,
            "root refs do not carry the snapshot's approved strategy",
        ));
    }
}

/// Outcome の達成の条件（acceptance と `checks`）の SHA-256。controller は起票時の値を root の冪等キーの行に残し、
/// snapshot は今の版の値と比べて `stale_outcome_ids` を作る（第 4 フェーズ P4-B）。title・priority・depends_on は
/// 条件ではないので入れない。
pub fn outcome_spec_digest(outcome: &Outcome) -> String {
    let checks: Vec<(&str, i32)> = outcome
        .checks
        .iter()
        .map(|c| (c.cmd.as_str(), c.expect_exit))
        .collect();
    // 配列だけで組む（object の key の順は serde_json の feature で変わり得るので使わない）。
    let body = serde_json::to_string(&(&outcome.acceptance, &checks)).unwrap_or_default();
    sha256_hex(&body)
}

/// root が Outcome の仕事を納めたか: done・合格・取り込み済みで、Outcome を名指すか、その acceptance を文字どおり
/// 全部含む。起票の後に Outcome の条件が変わった root（`stale_outcome_ids`）はその Outcome を納めない（P4-B）。
/// worker・CoS の自己申告は見ない。人の到達の記録の根拠の検査（`task_ops::roadmap::check_status`）と I1 の数え直し
/// （[`unverified_outcomes`]）が使う（ADR 2026-12-06-goal-loop-controller-holder D1。grader の無い Outcome も人は記録できる）。
pub fn root_delivers(root: &SnapshotRoot, outcome: &Outcome) -> bool {
    if root.status != "done" || !root.reviewer_passed || !root.integrated {
        return false;
    }
    if root.stale_outcome_ids.iter().any(|o| o == &outcome.id) {
        return false;
    }
    if root.outcome_ids.iter().any(|o| o == &outcome.id) {
        return true;
    }
    let texts: BTreeSet<&str> = root.acceptance.iter().map(|c| c.text.as_str()).collect();
    outcome
        .acceptance
        .iter()
        .all(|a| texts.contains(a.as_str()))
}

/// 到達の条件の正本（ADR 2026-12-06-goal-loop-controller-holder D1・D5）: [`root_delivers`] で、かつ root の最後の final
/// review の goal_grader がその Outcome の判定を check-verdict と goal の一致で検証し `achieved`（`graders` の行の
/// `result` が [`GRADER_REACHED`]）。grader の無い Outcome・検証に通らない判定・未達の判定は満たさない。controller が
/// 到達の記録を人に求める根拠はこれだけ（snapshot の `satisfied_outcome_ids` はこの関数の結果）。
pub fn root_satisfies(root: &SnapshotRoot, outcome: &Outcome) -> bool {
    root_delivers(root, outcome)
        && root
            .graders
            .iter()
            .any(|g| g.outcome_id == outcome.id && g.result == GRADER_REACHED)
}

/// `outcomes` のうち [`root_satisfies`] が真の Outcome の id（snapshot の `satisfied_outcome_ids`）。
pub fn satisfied_outcome_ids(root: &SnapshotRoot, outcomes: &[Outcome]) -> Vec<String> {
    outcomes
        .iter()
        .filter(|o| root_satisfies(root, o))
        .map(|o| o.id.clone())
        .collect()
}

/// 第 3 フェーズ I1（ADR 2026-11-05-phase3-achievement-invariants）: phase `achieved` を書いてよいかを、TS の
/// `gap` を使わずに snapshot から数え直す。達成の対象（approved の Roadmap があればその生きている Outcome、
/// 無ければ依頼文の block。どちらも `snapshot.outcomes`）のうち、(1) [`root_delivers`] の root が snapshot に無いか、
/// (2) 人の到達の記録（`recorded`: 承認済みの Roadmap の `reached`。controller は記録しない。D6）が無いものの id を返す。
/// 空なら達成。Outcome が 0 件・block が壊れているときは `"*"` を返す（達成にしない）。(1) を [`root_satisfies`] に
/// しないのは、人が grader の無い Outcome も記録できるため（ADR 2026-12-06-goal-loop-controller-holder D6）。
pub fn unverified_outcomes(snapshot: &ProjectSnapshot, recorded: &BTreeSet<String>) -> Vec<String> {
    if snapshot.outcomes.is_empty() || snapshot.outcomes_invalid {
        return vec!["*".to_owned()];
    }
    snapshot
        .outcomes
        .iter()
        .filter(|o| {
            !recorded.contains(&o.id) || !snapshot.roots.iter().any(|r| root_delivers(r, o))
        })
        .map(|o| o.id.clone())
        .collect()
}

/// task の状態が終端か（`done`・`failed`・`cancelled`）。
pub fn is_terminal_status(status: &str) -> bool {
    matches!(status, "done" | "failed" | "cancelled")
}

#[path = "project_proposal_fixture.rs"]
mod fixture;
pub use fixture::invariants_fixture_jsonl;

#[cfg(test)]
#[path = "project_proposal_tests.rs"]
mod tests;
