//! ワーカープロトコル v1 の型（ADR-0003 D2, `docs/protocol/worker-protocol.md`）。
//! JSON Schema は `schemars` で生成し `docs/protocol/worker-protocol.schema.json` と
//! テストで一致を検証する（ADR-0003 D6）。

use std::path::PathBuf;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use task_core::{
    ArtifactRef, BudgetKind, DelegateTask, GenreSpec, ProgressFields, ProgressKind, Status, Task,
    TaskId, Usage,
};

/// `run.protocol`。v2（ADR-0016 M9）: `delegate` メッセージ、`context.role`、`context.children`、`task.role` / `task.aggregate` を追加。
/// v3（ADR-0027 D1）: `context.available_genres`、`task.genre`、`delegate` の `tasks[].genre` を追加。
/// v4（ADR-0033 D4/D6）: `context.node` / `context.memory` / `context.conversation` / `context.standing_rules` /
/// `context.organization`、`delegate` の `tasks[].assignee`、結果ファイルの `memory` を追加。
/// Phase 28（ADR-0033 D4 追記）: `context.conversation_addressee` を追加（対話 run は返事だけ。委譲不可）。
/// Phase 30（ADR-0033 D4 追記）: `context.work_genre` を追加（対話は常に対話用分野で走るが、担当ノード
/// 自身の仕事の分野があれば「仕事で使う道具」として前置きに渡す）。
/// Phase 33（ADR-0033 D4 追記）: `context.recent_work` を追加（対話 run にだけ、その担当の直近の仕事を渡す。
/// 実機で担当が自分の直近の失敗を知らずに聞き返した事故の再発防止）。
/// Phase 35（ADR-0036 D1/D5）: `run.artifacts_dir` を追加（成果物と結果ファイルの置き場。単独タスクでは
/// 従来の `<workspace>/artifacts` と同じ値なので、これを読まないワーカーも単独タスクではそのまま動く）。
/// Phase 38（ADR-0028 追記）: `context.available_genres[].harness` と `context.subject_genre` を追加
/// （計画とレビュアーに「ハーネスで動く分野の成果物の名前は固定」を伝えるため）。
/// Phase 59（ADR-0046 D1/D4/D6）: `context.profile`（実効 profile）、`context.mode`（進め方）、
/// `context.organization[].skills` / `.harnesses` を追加（版数は据え置き。追加だけなので v4 のまま）。
/// Phase 67（ADR-0054 D1）: `context.session`（継続セッションの手がかり）を追加（版数は据え置き）。
/// ADR 2026-10-06 cos-chat-run-dispatch: `context.cos_chat`（CoS chat run の入力）を追加（版数は据え置き）。
/// v4 までの上の変更は全て追加のみで、v1〜v3 のワーカーはそのまま動いた。
/// v5（ADR 2026-11-21-ancestor-objective-in-prompts D1/D2）: `context.children` を消して `context.lineage.children` に移し、
/// `context.lineage.ancestors` を足した。木の planner の祖先の `objective_excerpt` を消した。既存の形を変えたので版を上げる。
/// daemon とワーカーの production のコードは版を数値で比べない（ワーカーはこの値を検査しない）。
pub const PROTOCOL_VERSION: u32 = 5;

/// 直前のレビュー結果（`context.prior_review[]`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PriorReview {
    pub criterion: usize,
    pub pass: bool,
    pub reason: String,
}

/// `Reviewer` check のための `context.review`（ADR-0007 D5）。`RunRequest.task` は合成した `Review` kind の
/// タスクで、対象タスクの `run` の `done` の内容と、判定すべき条件のインデックスを渡す。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReviewRequest {
    /// 対象 run の `done.summary`。
    pub summary: String,
    /// 対象 run の `done.evidence`。
    pub evidence: Vec<Evidence>,
    /// 判定すべき `task.acceptance` のインデックス（`Check::Reviewer` の条件）。
    pub criteria: Vec<usize>,
    /// 対象 task と祖先で回答済みの人の決定（ADR-0117 D1）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decisions: Vec<ReviewDecision>,
    /// 対象 task と祖先への人の回答（ADR-0117 D1）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<Answer>,
    /// 同じ review で先に workspace で実行した決定的 check（ADR-0117 D2）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<ReviewCheckResult>,
    /// ADR 2026-10-07-worker-no-subagents-no-llm-cli D6: 対象 run で検出された subagent 道具・別 LLM CLI / API の
    /// 起動（dispatcher が `Event::WorkerPolicyViolation` から集める。LLM は関与しない）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub policy_violations: Vec<ReviewPolicyViolation>,
    /// ADR 2026-11-07-health-review-integration D4.1: base（target）→ candidate の diff 統計・owner 地図の行・
    /// repo health の new findings の要約。dispatcher が candidate SHA ごとに 1 回だけ作り、final review
    /// にだけ渡す。`None`（WU の review・review 方針の無い repo・旧 daemon）の `request.json` は従来と同じ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<HealthReviewInput>,
    /// ADR 2026-11-07-health-review-integration D3.5: 採用前の計画の設計 review の run（dispatcher の
    /// `SideReviewKind::Design` の `Completion::SideReview` の経路）だけ `Some`（`summary`・`evidence`・`criteria` は空）。`RunContext` の
    /// 直下でなくここに置く（欄の数の上限。進捗 `2026-11-07-health-v2-g2/dispatch/risk-events.md`）。final review・
    /// WU の review では常に `None`（final review の差分の設計の節は `diff_design`）。
    /// `Box` は `RunContext` を大きくしないため（future の stack。wire の形は変わらない）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<Box<DesignReviewRequest>>,
    /// ADR 2026-11-17-boundary-change-risk-review D3・付記 (i): final review の差分が、採用した計画の設計 review の
    /// 覆わない高 risk の (class, path) の組に触れたとき、dispatcher が付ける設計の節（要約は差分の stat、risk は
    /// 覆われない組の理由、方針は base 側）。final review の run だけが持ち、`design` と同時には付かない。reviewer は
    /// criterion ごとの `verdicts` と並べて `ReviewOutput.design` を書く。`None` の `request.json` は従来と同じ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_design: Option<Box<DesignReviewRequest>>,
    /// ADR 2026-11-22-strategy-review-critic D3.4: 対象 task の run が戦略の文書（`strategy/<id>/v<n>.json`）を作ったとき
    /// だけ dispatcher が付ける Critic の節。final review の run だけが持つ。reviewer は `ReviewOutput.critic` を書く。
    /// `None` の `request.json` と reviewer prompt は従来と同じ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy_critic: Option<Box<StrategyCriticRequest>>,
    /// ADR 2026-11-22-parent-checkpoint-evaluator D3.1: strategy root の checkpoint で dispatcher が起こす親の途中評価の
    /// run だけが持つ（`summary`・`evidence`・`criteria` は空）。reviewer は `verdicts` を空にして
    /// `ReviewOutput.parent_evaluation` を書く。`None` の `request.json` と reviewer prompt は従来と同じ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_checkpoint: Option<Box<ParentCheckpointRequest>>,
    /// ADR 2026-12-07-goal-loop-real-llm-loop D1（reviewer run への入力 2・3）: goal_grader の付く root（controller-holder D2 の
    /// `GoalGrader::for_task` が `Some` で候補の Outcome が 1 件以上）の final review の run だけが持つ。reviewer は受け入れ条件の
    /// 判定に加えて、Outcome ごとに `goal-grader/<outcome id>/` の `bundle.json`・`verdict.json` を書く（独立 grader の run）。
    /// `None` の `request.json` と reviewer prompt は従来と同じ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_grader: Option<Box<GoalGraderReviewRequest>>,
}

/// ADR 2026-12-07-goal-loop-real-llm-loop D1: reviewer run への goal_grader の入力（dispatcher が決定的に組む。LLM は使わない）。
/// 束は reviewer が組み、dispatcher は組まない。固定の指示文の本文は `change_rules::review::GOAL_GRADER_INSTRUCTION`
/// だけにあり、ここには sha256 だけを持つ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GoalGraderReviewRequest {
    /// 候補の Outcome（`GoalGrader.outcomes` の順）。
    pub outcomes: Vec<GoalGraderOutcomeInput>,
    /// 対象 task の worker の run の id（実装の当事者）。reviewer は束の `task` の出典の `implementers` に文字列を変えずに写す。
    pub implementers: Vec<String>,
    /// 固定の指示文の sha256（`change_rules::review::goal_grader_instruction_sha256`）。raw の `summary.json` の
    /// `grader_instruction_sha256` に写す（D4）。
    pub instruction_sha256: String,
}

/// goal_grader の Outcome 1 件（D1 の入力 2）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GoalGraderOutcomeInput {
    pub outcome_id: String,
    /// 受け入れ条件の文（Outcome の順）。goal_grader は束の受け入れ条件の文の集合とこれを比べる（`goal_mismatch`）。
    pub acceptance: Vec<String>,
    /// 書く先。root の成果物 dir からの相対 `goal-grader/<outcome id>/`。
    pub dir: String,
}

/// ADR 2026-11-22-strategy-review-critic D3.4: reviewer への Critic の入力。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyCriticRequest {
    /// 暗黙の条件 `strategy_critic` の番号（D3.3）。合否は `ReviewOutput.critic` だけで決まる。
    pub criterion_idx: usize,
    /// 判定する文書（`strategy_id` ごとに最大の版）。reviewer は workspace の `path` を読む。
    pub subjects: Vec<StrategyCriticSubject>,
    /// 固定の基準（`task_core::strategy_critic::CRITIC_RUBRIC` の写し）。
    pub rubric: Vec<RubricItem>,
}

impl StrategyCriticRequest {
    /// `task_core::strategy_critic::CRITIC_RUBRIC` を wire の形にしたもの（基準の定義はそちらだけ）。
    pub fn fixed_rubric() -> Vec<RubricItem> {
        RubricItem::from_table(&task_core::strategy_critic::CRITIC_RUBRIC)
    }
}

/// Critic の対象 1 件（D3.1）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyCriticSubject {
    pub name: String,
    pub path: String,
    pub sha256: String,
    pub strategy_id: String,
    pub version: u32,
}

/// 固定の基準 1 項目（Critic の `C1`〜`C5`、親の途中評価の `E1`〜`E6`）。定義は task-core の定数の表で、文書や run は
/// 変えられない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RubricItem {
    pub id: String,
    pub text: String,
}

impl RubricItem {
    /// task-core の `(id, 本文)` の定数の表を wire の形にする。
    pub fn from_table(table: &[(&str, &str)]) -> Vec<Self> {
        table
            .iter()
            .map(|(id, text)| Self {
                id: (*id).to_string(),
                text: (*text).to_string(),
            })
            .collect()
    }
}

/// ADR 2026-10-07-worker-no-subagents-no-llm-cli D6: reviewer に見せる検出 1 件（`Event::WorkerPolicyViolation` の写し）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReviewPolicyViolation {
    /// `subagent_tool` / `llm_cli` / `llm_api` / `pattern_kill`。
    pub kind: String,
    /// 道具名（`Bash` / `command_execution` / `Agent` …）。
    pub tool: String,
    /// 一致した語（道具名・CLI 名・API host）。
    pub matched: String,
    /// 起動しようとした command（500 文字まで）。
    pub command: String,
}

/// 人が選んだ決定と、その決定を出した task。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReviewDecision {
    pub task_id: TaskId,
    pub key: String,
    pub question: String,
    /// 選択肢の key。
    pub option: String,
    /// 選択肢の表示名。
    pub option_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// daemon が workspace で実行した決定的 check の結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReviewCheckResult {
    /// acceptance のインデックス。暗黙の条件には無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criterion: Option<usize>,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cmd: Option<String>,
    pub pass: bool,
    /// daemon 側で末尾 1000 文字に切り詰めた verdict の理由。
    pub reason: String,
}

/// 以前の `question` への人間の回答（`context.answers[]`。ADR-0010 D3, P-10）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Answer {
    pub question: String,
    pub answer: String,
}

/// `context.role`（ADR-0016 D1 / M3）: タスクの役割と `[[roles]]` の指示文。アダプタはプロンプトの前置きにする。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RoleContext {
    pub id: String,
    /// 設定に指示文が無ければ空。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instructions: String,
}

/// `context.available_genres[].roles[]`（ADR-0027 D1）: 分野に属する役割の id。指示文までは渡さない
/// （長くなりすぎるため。プロンプトに前置きされる指示文は `context.role` 側の役目）ので `description` は
/// 今のところ常に省略だが、将来役割に説明文を持たせたときのために型としては残す。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GenreRoleContext {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// `context.available_genres[]`（ADR-0027 D1）: 委譲できる run に渡す、使える分野と役割の一覧。
/// 「タスクの分野」ではなく「この run が子に割り当てられる分野の選択肢」を表す。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GenreContext {
    pub id: String,
    pub description: String,
    /// ADR-0028 D1/D2: この分野で「できること」の自由記述。空なら省略される。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
    /// ADR-0028 D1/D2: この分野に渡すもの（目安、自由記述）。空なら省略される。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input_artifacts: Vec<String>,
    /// ADR-0028 D1/D2: この分野から返るもの（目安、自由記述）。空なら省略される。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub output_artifacts: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<GenreRoleContext>,
    /// Phase 38（ADR-0028 追記）: この分野の担当が動くハーネスのアダプタ id
    /// （`default_role` の役割の `adapter`。`GenreSpec::harness_adapter`）。`paperqa` /
    /// `local-deep-research` のとき、成果物の名前は**固定**で担当は別のファイルを書けない
    /// （`is_harness`）。決定的に決まる値で、プロンプトに「成果物の規約」を出すかの判断にだけ使う。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
}

impl GenreContext {
    /// 設定（`[[genres]]` と `[[roles]]`）から組む（Phase 38: `harness` を埋めるため役割も要る）。
    pub fn from_spec(g: &GenreSpec, roles: &[task_core::RoleSpec]) -> Self {
        Self {
            harness: g.harness_adapter(roles).map(str::to_string),
            ..Self::from(g)
        }
    }

    /// Phase 38（ADR-0028 追記）: 成果物の名前を担当が選べない分野か（`harness` が
    /// `task_core::HARNESS_ADAPTERS` のどれか）。
    pub fn is_harness(&self) -> bool {
        self.harness
            .as_deref()
            .is_some_and(|a| task_core::HARNESS_ADAPTERS.contains(&a))
    }

    /// Phase 38（ADR-0028 追記）: `output_artifacts` の `(名前, 説明)`（`名前: 説明` 形式の解釈）。
    pub fn output_artifacts_named(&self) -> Vec<(&str, Option<&str>)> {
        self.output_artifacts
            .iter()
            .map(|a| {
                (
                    task_core::artifact_entry_name(a),
                    task_core::artifact_entry_description(a),
                )
            })
            .collect()
    }
}

impl From<&GenreSpec> for GenreContext {
    fn from(g: &GenreSpec) -> Self {
        Self {
            id: g.id.clone(),
            description: g.description.clone(),
            capabilities: g.capabilities.clone(),
            input_artifacts: g.input_artifacts.clone(),
            output_artifacts: g.output_artifacts.clone(),
            roles: g
                .roles
                .iter()
                .map(|id| GenreRoleContext {
                    id: id.clone(),
                    description: None,
                })
                .collect(),
            harness: None,
        }
    }
}

/// `context.lineage.children[]`（ADR-0016 D3 / M4）: 集約 run に渡す、委譲した子の要約。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChildSummary {
    pub id: TaskId,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub status: Status,
    /// 直近のワーカー run の `WorkerFinished.outcome`（無ければ省略）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    /// 子のワークスペースに残った成果物（`ArtifactProduced` の一覧。パスは子のワークスペース相対）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<ArtifactRef>,
    /// 子のワークスペース（絶対パス。集約 run が成果物を読むため）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<PathBuf>,
    /// ADR-0041 D1: 子が worktree で作業したときのブランチ（`celeris/<child_id>`）。
    /// 親はこのブランチを merge して子の成果を統合する（統合は LLM の仕事。celeris はコミットしない）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

/// `context.node`（ADR-0033 D4 / Phase 24）: この run をしている「人」（組織のノード）。
/// プロンプトの一番前に「あなたは誰で、何の担当か」として置かれる。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NodeContext {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub brief: String,
}

/// `context.memory`（ADR-0033 D6 / Phase 24）: 案件をまたぐ記憶と、この案件の引き出し。
/// どちらも `<memory_dir>/<node_id>/…` のファイルの中身（字数で切ったもの）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryContext {
    /// `notes.md`（クラスタの使い方、人の好み、直近の相談）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// `projects/<project_id>.md`（この案件だけの事）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub project: String,
}

/// `context.conversation[]`（ADR-0033 D4 / Phase 24）: この案件でのこのノードと人の直近のやり取り。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConversationTurn {
    pub role: task_core::MessageRole,
    pub text: String,
}

/// `context.conversation_addressee`（ADR-0033 D4 / Phase 28）: この run が対話用タスクなら、相手が
/// 秘書かそれ以外かを表す。対話でない run では `None`。この値そのものは判断せず、`preamble::render`
/// が対話専用の指示文（作業を始めない・委譲不可）を出し分けるためだけに使う純粋なデータ
/// （判定はディスパッチャが `task.conversation` と組織図から決定的に行う。ADR-0001 D2 原則 1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConversationAddressee {
    Secretary,
    Other,
}

/// ADR-0054 D2（Phase 68）: CoS の対話 run に許す**読み取りだけの道具**（`celerisctl` のサブコマンド。
/// `agent-docs/adr/0054-stateful-sessions-and-streaming-chat.md` D2: 「celerisctl knowledge search|get、
/// タスク・案件の一覧と詳細の read API」）。CoS 以外の対話・作業 run には効かない（`ConversationAddressee`
/// が `Secretary` のときだけ、各アダプタがこの一覧を自分のツール許可の書式に写す）。
/// 書く操作（`add` / `plan` / `approve` / `cancel` 等）は含めない。
pub const CONVERSATION_READONLY_CELERISCTL: &[&str] = &[
    "knowledge search",
    "knowledge get",
    "ls",
    "show",
    "projects ls",
    "projects show",
];

/// `context.recent_work[]`（ADR-0033 D4 / Phase 33: 実機の事故 — 担当が自分の直近の仕事を知らずに
/// 「対象タスク ID が必要です」と聞き返した — の再発防止）。対話 run にだけ、その担当の直近の仕事を渡す。
/// 生成は決定的（ストアのタスクとイベントから組む。LLM は使わない。ADR-0001 D2 原則 1）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecentWork {
    pub task_id: TaskId,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_title: Option<String>,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    /// 終端の要約: `done` なら `summary` の 1 行目、`failed` なら理由、`blocked` なら質問。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    /// この仕事が残した成果物の名前（パスは含まない）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<String>,
}

/// `context.milestone_review`（ADR-0038 D1。Phase 41）: **途中目標レビューの対話 run** にだけ載る、
/// その途中目標と、そこまでの仕事の成果。人に向けて「得られた結果 → 達成の可否 → 次の提案」を書かせるための
/// 材料で、集めるのは決定的（ストアのタスク・イベントと成果物ファイルを読むだけ。LLM は使わない）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MilestoneReviewContext {
    pub milestone: MilestoneBrief,
    /// その途中目標に属する仕事（裏方は除く。作られた順）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<MilestoneTaskResult>,
}

/// `context.milestone_review.milestone`（ADR-0038 D1）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MilestoneBrief {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// `proposed` / `approved` / `in_progress` / `reached` / `redesigned`。
    pub status: String,
}

/// `context.milestone_review.tasks[]`（ADR-0038 D1）: 1 件の仕事とその終わり方・成果物の抜粋。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MilestoneTaskResult {
    pub title: String,
    pub status: Status,
    /// 終端の要約（`recent_work` と同じ組み立て）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    /// 主な成果物（`answer.md` / `report.md`）の先頭 4,000 字（決定的に切る）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub artifacts_excerpt: String,
}

/// `context.organization[]`（ADR-0033 D4 / Phase 24）: 組織図。分解・委譲できる run に渡し、
/// 「どの課に何を振るか」を `assignee` で指定させる。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OrgNodeContext {
    pub id: String,
    pub name: String,
    /// `secretary` / `department` / `section`。
    pub kind: task_core::OrgKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub brief: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    /// ADR-0046 D2 / D6（Phase 59）: そのノードの**実効** skills（根→葉で継いだ結果）。
    /// CoS の対話 run と分解 run に「誰が何をできるか」を出すために渡す。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// ADR-0046 D3 / D6（Phase 59）: そのノードが受けられる**実効**ハーネスの id。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub harnesses: Vec<String>,
    /// ADR-0046 D8 / Phase 98: そのノードの**実効** tools（`cluster:<id>` を含む）。CoS の対話 run の
    /// 「組織」一覧に添え、CoS が「どのノードにクラスタ作業を流せるか」を前置きから判断できるようにする
    /// （実機障害 2026-09-22: CoS が cluster-hpc の存在を知らず ssh 禁止を理由に断った）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
}

/// `context.clusters[]`（ADR-0059 D6 / Phase 99）: CoS の対話 run にだけ渡す `[[clusters]]` の一覧
/// （id・接続状態・実効の作業ディレクトリ）。CoS が `create_task.workspace` を組むときに、`path` を
/// どのクラスタのどの作業ディレクトリにすればよいか（あるいは登録されていないので `path` を省略すべきか）
/// を前置きから判断できるようにする（実機障害 2026-09-22: `~` をホームとして使い、ホームでは
/// worktree が切れず失敗した）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClusterContext {
    pub id: String,
    /// この tick で `ssh -O check` が成功したか（ADR-0018 D2）。
    pub connected: bool,
    /// 実効の作業ディレクトリ（DB の上書き `cluster_settings` > 設定ファイルの `work_dir`）。
    /// どちらも無ければ `null`（このクラスタへは `path` を明示しないと動かない）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_dir: Option<String>,
}

impl From<&task_core::OrgNode> for OrgNodeContext {
    fn from(n: &task_core::OrgNode) -> Self {
        Self {
            id: n.id.clone(),
            name: n.name.clone(),
            kind: n.kind,
            parent_id: n.parent_id.clone(),
            brief: n.brief.clone(),
            genre: n.genre.clone(),
            skills: Vec::new(),
            harnesses: Vec::new(),
            tools: Vec::new(),
        }
    }
}

impl OrgNodeContext {
    /// ADR-0046 D6: 実効 profile（`task_core::profile::resolve`）から skills / harnesses / tools を
    /// 足した版。
    pub fn with_profile(n: &task_core::OrgNode, effective: &task_core::EffectiveProfile) -> Self {
        Self {
            skills: effective.skills.clone(),
            harnesses: effective.harnesses_allowed.clone(),
            tools: effective.tools.clone(),
            ..Self::from(n)
        }
    }
}

/// `run.context`。未知フィールドは無視する（前方互換）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RunContext {
    /// A supervisor-provisioned CLI; absent on ordinary, planner and reviewer runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<crate::browser::BrowserContext>,
    /// ADR-0080 D1: the task's browser restriction, supplied by dispatch from the task.
    /// Browser-enabled runs without it are refused (`browser_policy_required`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_policy: Option<task_core::BrowserTaskPolicy>,
    /// worker run: 直前の review の判定（ADR-0006 D2。対象が進んで適用しなかった判定の指摘も印付きで後ろに足す）。
    /// final review の reviewer run: 対象が進んで適用しなかった判定の指摘（ADR 2026-12-15-stale-review-findings-carried D3）。
    pub prior_review: Vec<PriorReview>,
    pub inputs: Vec<ArtifactRef>,
    /// `celerisctl answer` で与えられた回答の履歴（時系列）。無ければ省略（ADR-0010 D3）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<Answer>,
    /// `Reviewer` check の run でのみ `Some`（ADR-0007 D5）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<ReviewRequest>,
    /// タスクに役割があるときだけ `Some`（ADR-0016 D1）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<RoleContext>,
    /// ADR 2026-11-21-ancestor-objective-in-prompts D1: この run の task の木の上下（祖先の目的と受入条件の全文、子の
    /// 要約）。dispatcher が store から組む。祖先も子も無い run（親の無い root の task・対話 run）では wire にも
    /// prompt にも出ない。
    #[serde(default, skip_serializing_if = "TaskLineageContext::is_empty")]
    pub lineage: TaskLineageContext,
    /// ADR-0027 D1: 委譲できる run（`build_execute_prompt` を使う run）にだけ、設定済みの分野と
    /// その役割の一覧を渡す。委譲できない run（`Plan`/`Review`）や `[[genres]]` が空の設定では空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub available_genres: Vec<GenreContext>,
    /// ADR-0033 D4: `task.assignee` の組織ノード（担当が無いタスクでは `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<NodeContext>,
    /// ADR-0033 D6: `[memory]` を設定し、担当が決まっている run にだけ載る長期記憶。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<MemoryContext>,
    /// ADR-0033 D4: 担当のノードとのこの案件での直近のやり取り（古い順）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conversation: Vec<ConversationTurn>,
    /// ADR-0033 D5: 「今後ずっと」の認可（永続の認可）。**Phase 26 が埋める。今は常に空**。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub standing_rules: Vec<String>,
    /// ADR-0033 D4: 分解・委譲できる run に渡す組織図（どの課に何を振るかを `assignee` で決めさせる）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub organization: Vec<OrgNodeContext>,
    /// ADR-0059 D6（Phase 99）/ Phase 99b 追記: **CoS の対話 run** にだけ渡す `[[clusters]]` の一覧
    /// （id・接続状態・実効の作業ディレクトリ）。`recent_work` / `knowledge` / `profile` / `role` と
    /// 同じく継続中の run でも毎回渡す（クラスタの登録・接続状態は差分でなく「いまの状態」）。CoS 以外
    /// の run では常に空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clusters: Vec<ClusterContext>,
    /// ADR-0033 D4（Phase 28）: 対話用タスクの run にだけ `Some`。委譲・`Question` を使わせず、
    /// 返事だけを求める前置き（`preamble::conversation_instructions`）を出すための印。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_addressee: Option<ConversationAddressee>,
    /// Phase 30（ADR-0033 D4 追記）: 対話 run で、担当のノードが自分の仕事の分野（`node.genre`）を持つ
    /// ときだけ `Some`。対話そのものは常に対話用分野（`task.genre`）で走るが、その人が自分の得意分野を
    /// 知って答えられるように、前置きに「仕事で使う道具」として渡す（決定的。`[[genres]]` を引くだけ）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_genre: Option<GenreContext>,
    /// Phase 33（ADR-0033 D4 追記。実機の事故の再発防止）: 対話 run にだけ、その担当の直近の仕事
    /// （最大 10 件、更新の新しい順。案件を選んでいる対話ならその案件のものを先に）を渡す。
    /// 通常の run（対話でない）では常に空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_work: Vec<RecentWork>,
    /// Phase 41（ADR-0038 D1）: **途中目標レビューの対話 run** にだけ `Some`。その途中目標と、そこまでの
    /// 仕事の成果（`preamble` が「これまでの結果」の節を出し、ADR D1 の指示文を足す）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestone_review: Option<MilestoneReviewContext>,
    /// Phase 38（ADR-0028 追記）: **レビュー run** にだけ、レビュー対象のタスクの分野の manifest を渡す。
    /// ハーネス系の分野（`GenreContext::is_harness`）なら、レビュアーのプロンプトに「成果物の名前は固定で、
    /// `papers.json` は検索コーパスであって答えではない」という規約を出す（実機で、計画が勝手に決めた
    /// ファイル名を基準にレビュアーが不合格にした事故から）。決定的（設定を引くだけ）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject_genre: Option<GenreContext>,
    /// ADR 2026-11-07-health-review-integration 付記 B1: dispatcher が task の作業場所から決めた、この run の作業場所の
    /// 情報（場所の説明と、repo の review 方針）。どちらも無い run（対話 run・作業場所を決めていない案件の run・
    /// reviewer の run）では `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<RunWorkspaceContext>,
    // ---- ADR-0044 D2（Phase 53）: タスク単位のコメント。ここから ----
    /// ADR-0044 D2: そのタスクのコメントの**最新 20 件**（古い順）。空なら省略され、
    /// 「コメント」の節も出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<CommentContext>,
    /// 直前の run の終わりについてこの run が知ること（人の割り込み・check の不合格・返された理由）。
    #[serde(default, skip_serializing_if = "PreviousRunContext::is_empty")]
    pub previous_run: PreviousRunContext,
    /// ADR-0044 D2: この run はコメントを書ける（`{"type":"comment","body":"…"}`）か。
    /// `true` のときだけ前置きに「短い進捗や判断の記録はコメントに書け」の節を出す。
    /// **仕事の run はすべて true** なので、Phase 53 以降、普通の run の前置きにはこの節が必ず入る
    /// （Phase 52 とバイト単位で同じなのは、この 3 つが既定のまま = レビュー run と対話 run だけ）。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub comments_enabled: bool,
    // ---- ADR-0044 D2（Phase 53）: ここまで ----
    // ---- ADR-0046（Phase 59）: 実効 profile と進め方。ここから ----
    /// ADR-0046 D1: この run の**実効 profile**（担当ノードの根→葉の merge ＋ タスクの上書き）。
    /// 担当が居ない run・profile を持たない組織では `None` で、前置きは Phase 58 までとバイト単位で同じ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<task_core::EffectiveProfile>,
    /// ADR-0046 D4: このタスクの進め方。既定（`production`）は `None` にして渡さない
    /// （前置きを Phase 58 までと変えないため）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<task_core::TaskMode>,
    // ---- ADR-0046（Phase 59）: ここまで ----
    // ---- ADR-0047 D2（Phase 61）: 知識ベース。ここから ----
    /// ADR-0047 D2: マウントされた知識の**索引だけ**（本文は入れない）。ディスパッチャが実効マウントと
    /// `index.json` から決定的に組む。`None` の run の前置きは Phase 60 までと 1 バイトも変わらない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knowledge: Option<KnowledgeContext>,
    // ---- ADR-0047 D2（Phase 61）: ここまで ----
    // ---- ADR-0048 D3（Phase 60b）: CoS の対話に渡す進行中の案件。ここから ----
    /// ADR-0048 D3: **CoS の対話 run** にだけ渡す、進行中の案件（`proposed` / `active`）とその
    /// 途中目標の一覧。`actions` の `create_task.project` を選ぶ材料（ADR-0079 D12〈Phase R5a〉: `milestones` は常に空）
    /// （決定的にストアを読むだけ。CoS 以外の run では常に空）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active_projects: Vec<ActiveProjectContext>,
    // ---- ADR-0048 D3（Phase 60b）: ここまで ----
    // ---- ADR-0054 D1（Phase 67）: ノードごとの継続セッション。ここから ----
    /// ADR-0054 D1: この run が**継続セッション**（CoS の対話、または部門長のレビュー・切り分け run）
    /// のときだけ `Some`。アダプタはこれを見て `--session-id`/`--resume`（claude-code）、
    /// `codex exec resume`/`experimental_resume`（codex）、`session/load`（acp）を選ぶ。継続しない run
    /// （通常の仕事の run）では常に `None` で、前置き・アダプタの起動は Phase 66 までと 1 バイトも変わらない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionHandle>,
    /// ADR-0054 D1: `session` が**継続中**（`resume = true`）の run にだけ渡す、前回の run 以降に
    /// 起きたことの短い箇条書き（新しい人の発言・dispatch したタスクの終端と要約・認可の結果・新しい案件）。
    /// `session` が新規（`resume = false`。rollover・アカウント変更・resume 失敗の後を含む）のときは、
    /// 代わりに「前のセッションの要約」（ADR-0033 D4 の対話履歴の末尾 20 件）をここに入れることがある。
    /// どちらでもない通常の run では常に空で省略される（Phase 66 までと 1 バイトも変わらない）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_diff: Vec<String>,
    // ---- ADR-0054 D1（Phase 67）: ここまで ----
    // ---- ADR-0056 D3（Phase 79）: mount された skills。ここから ----
    /// ADR-0056 D3: 担当ノードの実効 profile が継いだ `skills_mounts`（Phase 78）のうち、KB の
    /// `skills/<name>/` に実在するものだけ（本文は含まない。`path` の `SKILL.md` をアダプタが読む）。
    /// 見つからない名前は run を落とさず、ディスパッチャが `status` の進行イベントを 1 行出して省く
    /// （このフィールドには乗らない）。ADR-0127: `claude-code` は `.claude/skills/<name>/`、
    /// `codex`・`acp` は `.agents/skills/<name>/` へ付属ファイルごとコピーする。後者の
    /// `AGENTS.md` 節・前置きには名前・説明・SKILL.md の相対パスだけを載せる。
    /// 研究系アダプタ（paperqa / local-deep-research / langmem）は無視する。
    /// 空ならコピーを掃除し、以前の `AGENTS.md` の celeris 節も取り除く。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<SkillMount>,
    // ---- ADR-0056 D3（Phase 79）: ここまで ----
    // ---- ADR-0072 D9（Phase E1）: continuation。ここから ----
    /// ADR-0072 D9: この run が予算切れ・yield の続き（continuation）のときだけ `Some`。
    /// `preamble::render` がこれを見て「続きの実行（Run #N）」の節と checkpoint を描く
    /// （`None` の run のプロンプトは D9 の追加分を除きバイト単位で従来どおり）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<ContinuationContext>,
    // ---- ADR-0072 D9（Phase E1）: ここまで ----
    // ---- ADR-0072 D9/D21（Phase E2）: 計画のある Task の WorkUnit の run。ここから ----
    /// ADR-0072 D9/D21: 計画のある Task の WorkUnit の run のときだけ `Some`。`## Objective` は
    /// Task 全体の目的ではなく、この WorkUnit の `objective` に差し替わる（`preamble`/`claude_code`
    /// が読む）。暗黙の WorkUnit（計画の無い Task）の run では常に `None`
    /// （プロンプトは E1 までと 1 バイトも変わらない）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_unit: Option<WorkUnitPromptContext>,
    // ---- ADR-0072 D9/D21（Phase E2）: ここまで ----
    // ---- ADR-0072 D13/D14（Phase E3）: task-local な planner run。ここから ----
    /// ADR-0072 D14: この run が Complexity Gate の compound 判定（または replan）で起こした
    /// planner run のときだけ `Some`。`build_prompt` はこれを見て通常のワーカー用プロンプトの代わりに
    /// 計画の作成を頼むプロンプトを組む（`claude_code::build_execution_plan_prompt`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_planner: Option<ExecutionPlannerContext>,
    // ---- ADR-0072 D13/D14（Phase E3）: ここまで ----
    /// ADR-0079 D7（Phase R3a）・付記（2026-12-05）: 決定を受け付ける worker の run（木の節点と、計画の無い Execute の
    /// 非対話の task の run。dispatcher の `accepts_worker_decisions` が決める）で `true`。前置きに
    /// 「`result.json` の `decisions` で人への決定の要求を出せる」節が出る。`false` ならプロンプトは変わらない。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub decision_requests: bool,
    /// ADR-0124 D4: planner を挟まない直行経路（`route = direct`・shadow でない）の implementation run
    /// だけ `Some`。`build_execute_prompt` が「直行経路（planner なし）」の節を出す。`None` の run の
    /// プロンプトは 1 バイトも変わらない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_route: Option<DirectRouteContext>,
    /// ADR 2026-10-06 cos-chat-run-dispatch: CoS chat run（`chat_runs` の 1 行を worker として
    /// 起こした run）だけ `Some`。`RunRequest.task` はディスパッチャが保存しない一時の Task で、
    /// CoS chat run かどうかはこの欄の有無だけで決める（`is_cos_chat_run`）。`None` の run の
    /// `request.json` とプロンプトは 1 バイトも変わらない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cos_chat: Option<CosChatContext>,
    /// 多目的 routing ADR（2026-10-04）§10 Phase 3: dispatcher が daemon 内の registry に登録した
    /// RoutingContext を指す opaque な参照（期限付き。中身は運ばない）。registry を配線していない
    /// daemon・reviewer run では `None`。adapter が LLM 要求へどう載せるかは task-worker 側が決める。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing_context_ref: Option<String>,
    /// ADR 2026-10-05 cos-chat-home D4: task に pin されたチャット添付（`chat_attachment_refs`
    /// owner_kind=task）の入力 manifest。dispatcher が run 開始時に blob から hash・size を照合して
    /// 作業ツリーの外へ read-only に stage したもの。照合できなかった添付は `delivery = unavailable`
    /// と理由で載り、`path` を持たない。pin の無い run・planner/reviewer・CoS chat run では空で省略
    /// （前置きと `request.json` は従来とバイト単位で同じ）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input_attachments: Vec<InputAttachment>,
    /// propagation §8.5: variant 付き task の run だけ `Some`。dispatcher が run 開始直前に照合した
    /// 固定値（identity・org digest・selected・daemon instance・config hash）。plain な run は `None` で
    /// `request.json` もプロンプトも従来と同じ。保存と再開検査は `campaign_pin`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign: Option<CampaignRunPin>,
}

/// `context.input_attachments` の 1 件（ADR 2026-10-05 cos-chat-home D4 の添付 manifest）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InputAttachment {
    pub id: String,
    /// 元の名前（表示だけ。path には使わない）。
    pub name: String,
    pub media_type: String,
    pub size_bytes: u64,
    /// 小文字 16 進の SHA-256（DB の記録。stage 時に照合した値）。
    pub sha256: String,
    /// read-only に stage した写しの絶対 path。`delivery = unavailable` では `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    pub delivery: InputAttachmentDelivery,
    /// `delivery = unavailable` の理由（hash/size 不一致・blob 欠落・remote 実行など）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// 入力添付の渡し方。`image` は画像読取の道具で読める raster、`file` はそれ以外、
/// `unavailable` は渡していない（読めたと装わない）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InputAttachmentDelivery {
    Image,
    File,
    Unavailable,
}

impl InputAttachmentDelivery {
    /// 安全な decoder で preview できる raster（ADR D4）だけを `image` にする。
    pub fn for_media_type(media_type: &str) -> Self {
        match media_type {
            "image/jpeg" | "image/png" | "image/webp" | "image/gif" => Self::Image,
            _ => Self::File,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::File => "file",
            Self::Unavailable => "unavailable",
        }
    }
}

/// `context.direct_route`（ADR-0124 D4）: 直行と判定した根拠の要約。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DirectRouteContext {
    /// 判定の規則の版（`direct-route/1` 等）。
    pub policy_version: String,
    /// gate の compound/score を直行で上書きしたなら `true`。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub overrode_gate: bool,
    /// 満たした条件を `"<rule_id>: <detail>"` の形で 1 行ずつ。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
}

/// `context.execution_planner`（ADR-0072 D13/D14。Phase E3）: 計画を作らせる run に渡す、
/// gate の判定根拠と D18 の上限。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExecutionPlannerContext {
    /// D13 の gate が当てた規則（`compound/score` 等）。
    pub gate_rule_id: String,
    pub gate_score: i32,
    /// 当たった信号を `"<name>: <detail> (+<weight>)"` の形で 1 行ずつ。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gate_signals: Vec<String>,
    /// D18: 1 つの計画が持てる WorkUnit の数の上限。
    pub max_work_units: usize,
    /// D18: WU の予算の上限（丸め先）。
    pub work_unit_max_turns: u32,
    pub work_unit_max_wall_secs: u64,
    /// D18: WU が予算を書かなかったときの既定（`max(task.budget.*, 既定)`）。
    pub default_max_turns: u32,
    pub default_max_wall_secs: u64,
    /// replan モード（今の計画・WU の状態・checkpoint・起こした理由を渡す。E3 では常に `false`。
    /// Phase E4b で下の 4 欄を実際に埋めるようになった）。
    #[serde(default)]
    pub replan: bool,
    // ---- ADR-0072 D17（Phase E4b 項目1）: replan のときだけ埋める。`replan = false` のときは
    // すべて既定値（空文字列/None/空配列）で、`build_execution_plan_prompt` はこの節を出さないので
    // 初回 planning のプロンプトは 1 バイトも変わらない。---- ここから
    /// replan を起こした理由（WU failed / no-progress・continuation の上限 / 実質的な review 不合格、
    /// のいずれかの決定的な説明文。`replan = false` なら空文字列）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub replan_reason: String,
    /// 直前の（superseded になる）版の番号。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_plan_version: Option<u32>,
    /// 今の計画の WorkUnit ごとの状態を 1 行ずつ（`"<key> (<kind>) status=<status>[blocked:
    /// <reason>]: <完了/失敗の要約>"` の形）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub work_unit_summaries: Vec<String>,
    /// `done` の WorkUnit の key（新しい版でも変えてはいけない。D14「replan のときは done の WU の
    /// key と spec が変わっていないこと」）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preserve_done_keys: Vec<String>,
    // ---- ここまで ----
    /// ADR-0074 D1.1（Phase F2b）: `[execution] parallel = true` のときだけ `true`。planner に
    /// `celeris.execution-plan/2`（工程と並列の WU）を出させる。`false` ならプロンプトは変わらない。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parallel: bool,
    /// ADR-0074 §4: v2 の工程の数の上限（`parallel` のときだけ意味を持つ）。
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub max_phases: usize,
    // ---- Phase F5-fix3: 検証（`task_core::execution_plan::validate`）が使う `ExecutionLimits` の残りの
    // 上限。planner のプロンプトに「計画の上限」として全部出す（dogfood 4 回目で planner は checks の
    // 上限 6 を知らずに 8 本書き、2 回とも拒否された）。0 は「不明」（古い request）で、プロンプト側が
    // `ExecutionLimits::default()` の値に倒す。---- ここから
    /// WU の `title` の文字数上限。
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub max_title_chars: usize,
    /// WU の `objective` の文字数上限。
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub max_objective_chars: usize,
    /// WU の `done_when` の件数上限。
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub max_done_when_items: usize,
    /// WU の `done_when` の 1 件あたりの文字数上限。
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub max_done_when_chars: usize,
    /// WU の `checks` の件数上限。
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub max_checks: usize,
    /// `rationale` の文字数上限。
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub max_rationale_chars: usize,
    /// 計画の JSON 全体の大きさの上限（バイト）。
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub max_plan_json_bytes: usize,
    /// v2 の `children` の件数上限（`parallel` のときだけ意味を持つ）。
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub max_children: usize,
    /// 同じ計画の回（直近の `ExecutionPlanned` の後）で、前の planner run の計画が拒否された理由
    /// （古い順、検証エラーの文字列そのもの）。空なら最初の試行。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previous_attempt_errors: Vec<String>,
    // ---- ここまで ----
    /// ADR-0079 D4 (2) / D12（Phase R2b）: `[execution.tree] enabled` で、この task が /3 の計画を書くとき
    /// （計画が無い・今の計画が /3）だけ `Some`。planner は `celeris.execution-plan/3` を書く。`None` なら
    /// プロンプトは R2b より前と 1 バイトも変わらない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree: Option<TreePlannerContext>,
}

/// `context.workspace`（ADR 2026-11-07-health-review-integration 付記 B1）: この run の作業場所の情報。2 つの欄は
/// どちらも dispatcher が task の作業場所から決定的に決める（LLM は呼ばない）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RunWorkspaceContext {
    /// Phase 43（ADR-0039 D3）: **案件が作業場所を決めている run** にだけ載る説明（そのコードがどこにあるか。
    /// 作業ツリーを切る run はリポジトリ一覧・検査コマンド・成果物の置き場も）。ディスパッチャが
    /// `projects.workspace` から決定的に組む（`preamble::workspace_note`）。前置きの「作業場所」の節になる。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// 付記 B2〜B5・D2.4: repo 固有の review 方針（task の先頭の repo の target（base）側の profile の `[review]`
    /// 節の写し。owner 地図・高 risk の path class・不変条件）。worker の run（atomic task・WU・repair）と planner の
    /// run にだけ、dispatcher が base 側から読めたときだけ `Some`。汎用規約の直後に repo 固有の規約の節として出る。
    /// `[review]` の無い repo・読めない repo（remote workspace を含む）では `None` で、節は出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_policy: Option<task_core::design_review::ReviewPolicy>,
}

impl RunContext {
    /// 作業場所の説明（`workspace.note`）。
    pub fn workspace_note(&self) -> Option<&String> {
        self.workspace.as_ref()?.note.as_ref()
    }

    /// repo の review 方針（`workspace.review_policy`）。
    pub fn review_policy(&self) -> Option<&task_core::design_review::ReviewPolicy> {
        self.workspace.as_ref()?.review_policy.as_ref()
    }
}

/// `context.execution_planner.tree`（ADR-0079 D4 (2) / D12。Phase R2b）: /3 の planner に渡す木の中の位置・
/// 上限の残り・人の段階の名指し。値は dispatcher が `[execution.tree]` と木の数え上げ（`tree_counters`）から
/// 決定的に埋める（検証と同じ `TreeLimits`。F5-fix3 と同じく 1 か所から）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TreePlannerContext {
    /// この task の深さ（task の層数。root = 1）。
    pub depth: u32,
    pub max_depth: u32,
    /// `max_depth − depth`。1 以上なら kind task の unit（子 task）を書ける。0 なら leaf だけ。
    pub remaining_depth: u32,
    /// 計画の上限（検証で拒否）。
    pub max_stages: usize,
    pub max_units_per_stage: usize,
    pub max_child_tasks_per_plan: usize,
    pub max_decisions_per_plan: usize,
    /// 同時に走る子 task の数（超えた分は待つだけ。拒否はしない）。
    pub max_parallel_child_tasks: usize,
    /// 木の残り（上限 − 木の今の数。0 で止まり、人への決定の要求になる）。
    pub leaves_left: u64,
    pub runs_left: u64,
    pub replans_left: u64,
    /// この節点の replan の残り（`[execution] max_replans` − この task の replan の数）。
    pub node_replans_left: u64,
    /// 木の費用の残り（USD 相当。`max_tree_usd` − 木の換算費用。0 で止まる）。`max_tree_usd` を設定したときだけ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usd_left: Option<f64>,
    /// 木の未回答の決定の残り（`max_open_decisions_per_tree` − 未回答の数）。
    pub open_decisions_left: u64,
    /// root からこの task の親まで（root が先頭）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ancestors: Vec<TreeAncestorContext>,
    /// 人が名指しした段階（ADR-0079 D12。構造の強制ではない）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages_hint: Vec<task_core::StageHint>,
}

/// `context.execution_planner.tree.ancestors[]`（ADR-0079 D4 (2)）: 木の祖先 1 つ（題名と段階）。目的と受入条件の全文は
/// `RunContext.lineage.ancestors` が運ぶ（ADR 2026-11-21-ancestor-objective-in-prompts D2。ここに写さない）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TreeAncestorContext {
    pub title: String,
    /// この祖先の計画の中で、次の節点（無ければこの task）が属する段階。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
}

/// `context.lineage`（ADR 2026-11-21-ancestor-objective-in-prompts D1）: run の task の木の上下。どちらも store の
/// task の木（祖先は木の親、無ければ `parent_id` を root まで。子は `parent_id`）から dispatcher が組む。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TaskLineageContext {
    /// 祖先（root が先頭、親が末尾）の題名・objective・受入条件の全文。親の無い task では空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ancestors: Vec<AncestorContext>,
    /// 委譲した子の要約。集約 run・子の失敗によるやり直し run・子を起票できる run でだけ非空（ADR-0016 D3）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<ChildSummary>,
    /// ADR 2026-11-21-strategy-evidence-contract D5（U3）: task（無ければ最も近い祖先）が属する案件の `Project.request`
    /// の全文と sha256。案件に属さない task では `None` で、wire にも prompt にも出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectRequestContext>,
}

impl TaskLineageContext {
    pub fn is_empty(&self) -> bool {
        self.ancestors.is_empty() && self.children.is_empty() && self.project.is_none()
    }
}

/// `context.lineage.project`（ADR 2026-11-21-strategy-evidence-contract D5.1）: 人の元の目的の正本である
/// `Project.request` の全文（切り詰めない）と、その sha256（`task_core::project_proposal::sha256_hex`。案件の
/// 判断の記録の `request_sha256` と同じ値）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectRequestContext {
    pub project_id: String,
    pub request: String,
    pub request_sha256: String,
}

impl From<&task_core::org::Project> for ProjectRequestContext {
    fn from(project: &task_core::org::Project) -> Self {
        Self {
            project_id: project.id.to_string(),
            request: project.request.clone(),
            request_sha256: task_core::project_proposal::sha256_hex(&project.request),
        }
    }
}

/// `context.lineage.ancestors[]`（ADR 2026-11-21-ancestor-objective-in-prompts D1）: 祖先の task 1 つの題名・objective・
/// 受入条件（どれも全文。切らない）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AncestorContext {
    pub title: String,
    pub objective: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acceptance: Vec<task_core::Criterion>,
}

impl From<&task_core::Task> for AncestorContext {
    fn from(task: &task_core::Task) -> Self {
        Self {
            title: task.title.clone(),
            objective: task.objective.clone(),
            acceptance: task.acceptance.clone(),
        }
    }
}

fn is_zero_usize(n: &usize) -> bool {
    *n == 0
}

/// `context.work_unit`（ADR-0072 D9/D21。Phase E2）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkUnitPromptContext {
    /// 計画の中の slug。
    pub key: String,
    pub title: String,
    pub objective: String,
    /// D14 の `done_when`（この WU の完了の目安。`## Acceptance criteria` に載る）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub done_when: Vec<String>,
    /// D9: Task 全体の目的の全文（削減目標・禁止事項などを切らない。ADR 2026-11-16-reduction-goal-delivery）。
    pub task_objective: String,
    /// D9: 依存する WU の最終 checkpoint の要約（`"<title>: <completed の最後の1件、または「完了」>"`
    /// の形。依存が無ければ空）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependency_summaries: Vec<String>,
    /// D9: 計画の中の WU 一覧（key・title・status を 1 行ずつ）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plan_overview: Vec<String>,
    /// ADR-0074 D1.2（Phase F2b）: v2 の WU の run が WU ごとの worktree で走るときの作業ブランチ
    /// （`celeris-wu/<task_id>/<key>`）。v1・並列 1 の run では `None`（プロンプトは変わらない）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// ADR-0074 D1.2: 同じ工程で並行しうる他の WU（`"<key>: <title>"`）。`branch` があるときだけ。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parallel_siblings: Vec<String>,
    /// ADR-0079 D7（Phase R3a）: この leaf が待っていた決定（`needs_decisions` と、この leaf を名指しした決定）の
    /// 人の回答（固定の書式 `- <key> <question>: <label>（推奨どおり | 推奨と異なる） — <note>`。前置きの
    /// 「人の決定」節に出す）。無ければ空でプロンプトは変わらない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub human_decisions: Vec<String>,
    /// ADR 2026-12-09-worker-decision-reask D3: この leaf が答えを待っている未回答の決定（同じ節点が出した open の決定で、
    /// `needed_before` がこの leaf かその段階、または key が `needs_decisions` にあるもの）。固定の書式
    /// `- <key> <question>（選択肢: <key>=<label> / …。推奨: <label>）`で、前置きの「答えを待っている決定」節に出す。
    /// 無ければ空でプロンプトは変わらない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_decisions: Vec<String>,
}

/// `context.previous_run`（ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-16（pivot-fix8）D2）: 直前の run の終わりに
/// ついて次の run が知ること。`task-dispatch` の `previous_run::context` が events から組み立てる。すべて空なら省略され、
/// プロンプトは変わらない。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PreviousRunContext {
    /// ADR-0044 D2: **直前の run を止めた人のコメント**（次の run の前置きの先頭に
    /// 「人からの割り込み」として載る）。割り込みの直後の run にだけ入る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interrupt: Option<String>,
    /// ADR-0079 付記 R7-5 D3: この WU の直前の run が `done` を返したのに daemon の `checks` が不合格だったときだけ、
    /// その記録（先頭の行が `cwd: <走らせた所>`、続いて不合格の検査ごとに判定文 1 行）。前置きの
    /// 「前回の run が返された理由」節に出す。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub check_failures: Vec<String>,
    /// 直前の run の承認の要求が戦略の文書の検査だけで受け付けられず、書き手に返された理由（違反の全部。
    /// `task_core::decision::returned_reasons`）。同じ節に出す。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returned: Option<String>,
}

impl PreviousRunContext {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// ADR-0072 D9（Phase E1）: 続きの実行に渡す最小限の文脈。前の run の会話・出力の全文は載せない
/// （checkpoint と、これまでの run の 1 行要約だけ）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ContinuationContext {
    /// これから始まる run の番号（1 始まり。前の run が `run_seq` なら、これは `run_seq + 1`）。
    pub run_seq: u32,
    /// 直前の run の終わり方（`"yielded"` | `"budget_exhausted(turns)"` | …。
    /// `describe_run_end` と同じ書式。人が読む前置き用の文字列であり、遷移の判断には使わない）。
    pub previous_end: String,
    /// 直前の run が確定させた checkpoint（`task_core::Checkpoint` と同じ形。生の JSON のまま
    /// 前置きに埋め込む。celeris 側の型に依存させないため `serde_json::Value`）。
    pub checkpoint: serde_json::Value,
    /// これまでの run の 1 行要約（新しい順、最大 10 件。例: `"Run #2 budget_exhausted(turns)"`）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prior_runs: Vec<String>,
    /// ADR-0090 D2: 直前の run が `wait` でクラスタ job を待った続きのときだけ `Some`（job の最終状態と終了コード）。
    /// 前置きの「クラスタ job の結果」節になる。`None` の run のプロンプトは従来どおり。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cluster_jobs: Option<ClusterJobsContinuation>,
}

/// ADR-0090 D2: continuation の前置きに渡す、待っていたクラスタ job の結果。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClusterJobsContinuation {
    /// `[[clusters]] id`。
    pub cluster: String,
    /// `pbs` | `slurm`。
    pub scheduler: String,
    /// wait の再開理由（`satisfied` | `job_failed` | `queue_stalled` | `timed_out` | `cancelled`）。
    pub state: String,
    /// job ごとの 1 行（`42634: finished (Exit_status 0 / scheduler: F)` の形。申告の順）。
    pub jobs: Vec<String>,
    /// 待つ前の run の要約（`result.json` の `summary`）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
}

/// `context.skills[]`（ADR-0056 D3。Phase 79）: mount された skill 1 件。ディスパッチャが KB から
/// 決定的に解決する（存在確認と frontmatter の `description` を読むだけ。本文はアダプタが `path` から
/// 読む）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SkillMount {
    /// KB の `skills/<name>/` と同じ綴り。
    pub name: String,
    /// 絶対パス。KB の `skills/<name>/`（`SKILL.md` と付属ファイルを含むディレクトリ）。
    pub path: String,
    /// `SKILL.md` の frontmatter の `description`（決まらなければ空文字列）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// `context.session`（ADR-0054 D1。Phase 67）: 継続セッションの手がかり。
/// ディスパッチャが `node_sessions`（`task_core::NodeSession`）から決定的に組む。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionHandle {
    /// このセッションを継続する手段（`claude-code` / `codex` / `acp`）。アダプタは自分の `id()` と
    /// 一致しないときは無視する（別アダプタへ渡り歩くセッションは無い）。
    pub adapter: String,
    /// アダプタに渡す実際の値。`resume = false`（新規）のときはアダプタが**これから使う**セッション id
    /// （claude-code の `--session-id`。固定した ULID）、`resume = true`のときは**続ける**セッション id
    /// （claude-code の `--resume`、codex の resume id、acp の `session/load` の id）。
    pub session_id: String,
    /// `false` = 新規（このセッションの最初の run）。`true` = 続ける（2 回目以降）。
    pub resume: bool,
}

/// `context.active_projects[]`（ADR-0048 D3。Phase 60b）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActiveProjectContext {
    /// Repository names valid for create_task.repos within this project.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repos: Vec<String>,
    pub id: String,
    pub title: String,
    /// `proposed` / `active`。
    pub status: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub milestones: Vec<ActiveMilestoneContext>,
}

/// `context.active_projects[].milestones[]`（ADR-0048 D3。Phase 60b）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActiveMilestoneContext {
    pub id: String,
    pub title: String,
    /// `proposed` / `approved` / `in_progress` / `reached` / `redesigned`。
    pub status: String,
}

/// 知識のマウントと索引。前置きはマウントだけを案内し、PaperQA は索引で比較対象を探す。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KnowledgeContext {
    /// 実効マウント（組織の和 ＋ 案件の `projects/<slug>` ＋ タスクの明示）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mounts: Vec<task_core::KnowledgeMount>,
    /// そのマウントで読めるページの索引（`path` / `title` / `tags` / `scope`）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub index: Vec<task_core::KnowledgeItem>,
}

/// `context.comments[]`（ADR-0044 D2 / Phase 53）: タスクに付いたコメントの 1 件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CommentContext {
    /// `human` / `node` / `system`。
    pub author_kind: task_core::CommentAuthorKind,
    /// `node` のときの組織ノード id。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub body: String,
    /// RFC 3339。
    pub at: String,
}

impl From<&task_core::TaskComment> for CommentContext {
    fn from(c: &task_core::TaskComment) -> Self {
        Self {
            author_kind: c.author_kind,
            author: c.author.clone(),
            body: c.body.clone(),
            at: c
                .created_at
                .format(&time::format_description::well_known::Rfc3339)
                // 書式化はまず失敗しないが、失敗しても空文字（`- [] 人: …`）にはしない。
                .unwrap_or_else(|_| c.created_at.to_string()),
        }
    }
}

/// `error.provider_failure`（任意）: 供給側の失敗の種別（ADR-0010 D5, P-21）。付いていればディスパッチャは
/// attempts を消費せず `requeue` し、プロバイダを cooldown にする。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProviderFailure {
    Throttled { retry_after_secs: u64 },
    AuthFailed,
    Exhausted,
}

/// ADR-0072 D16（Phase E4）: `review.json` の verdict に添える repair のヒント。reviewer が
/// 「これは局所的に修復できる不合格だ」と申告するための任意欄（`scope = "local"` だけを認識する。
/// それ以外の `scope` は `task_core::execution::classify_review_failure` が substantive として扱う）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReviewRepairHint {
    pub scope: String,
    /// `"format" | "lint" | "test" | "doc" | "other"`。
    pub class: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// `artifacts/review.json` の 1 判定（ADR-0007 D1/D5）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReviewVerdictOut {
    pub criterion: usize,
    pub pass: bool,
    pub reason: String,
    /// ADR-0072 D16（Phase E4）: `pass = false` のときだけ意味を持つ、局所的な修復のヒント（任意）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repair: Option<ReviewRepairHint>,
}

/// `Review` run がワークスペース直下 `artifacts/review.json` に書く出力（ADR-0007 D1/D5）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReviewOutput {
    pub verdicts: Vec<ReviewVerdictOut>,
    /// ADR 2026-11-07-health-review-integration D5.1: 構造化 health verdict。`ReviewRequest.health` を渡した
    /// review では必須（無ければ不合格。I7）。旧 reviewer の `review.json` は省略で読める。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<HealthVerdictOut>,
    /// ADR 2026-11-07-health-review-integration D3.5・ADR 2026-11-17-boundary-change-risk-review 付記 (i): 設計の
    /// 判定。`ReviewRequest.design` を渡した採用前の計画の設計 review（`verdicts` は空）と、`ReviewRequest.diff_design`
    /// を渡した final review（`verdicts` と並べて書く）だけが書く。旧 reviewer の `review.json` は省略で読める。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<DesignVerdictOut>,
    /// ADR 2026-11-22-strategy-review-critic D3.5: Critic の判定。`ReviewRequest.strategy_critic` を渡した final review
    /// だけが書く（無ければ暗黙の条件 `strategy_critic` は不合格）。旧 reviewer の `review.json` は省略で読める。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critic: Option<CriticVerdictOut>,
    /// ADR 2026-11-22-parent-checkpoint-evaluator D3.2: 親の途中評価（`celeris.parent-evaluation/1`）。
    /// `ReviewRequest.parent_checkpoint` を渡した run だけが書く。形の正本は `task_core::parent_checkpoint::ParentEvaluation`
    /// で、schema はそこから作る。wire は JSON の値のまま読み、形と上限の検査（R1〜R7）は
    /// `task_core::parent_checkpoint::check_evaluation` が行う（呼ぶのは dispatcher の結果の写し。ADR D3.4）。形の崩れた
    /// 評価でも `review.json` は読め、検査が違反として記録する。旧 reviewer の `review.json` は省略で読める。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<task_core::parent_checkpoint::ParentEvaluation>")]
    pub parent_evaluation: Option<serde_json::Value>,
}

/// D3.5: Critic の判定（対象ごと）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CriticVerdictOut {
    pub subjects: Vec<CriticSubjectVerdict>,
}

/// 対象 1 件の Critic の判定。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CriticSubjectVerdict {
    pub name: String,
    pub sha256: String,
    /// 文書の `candidates[].id` ごとにちょうど 1 件。
    pub candidates: Vec<CriticCandidateVerdict>,
    /// C4。
    pub comparison: CriticCheckOut,
    /// C5。
    pub revisit: CriticCheckOut,
}

/// 候補 1 件の Critic の判定（C1〜C3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CriticCandidateVerdict {
    pub id: String,
    /// C1 の欠陥（空でもよい。致命でなければ `ok` にできる）。
    #[serde(default)]
    pub defects: Vec<String>,
    /// C2。
    pub falsification: CriticCheckOut,
    /// C3。
    pub experiment: CriticCheckOut,
}

/// 1 観点の判定。`reason` は空でなく 2,000 文字以内。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CriticCheckOut {
    pub ok: bool,
    pub reason: String,
}

/// celeris → ワーカーの `run` メッセージ（1 行）。`{"type":"run", ...}`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename = "run")]
pub struct RunRequest {
    pub protocol: u32,
    pub task: Task,
    /// 絶対パス。`artifact.path` の基準で、`runs/` `inputs/` `artifacts/` の親。
    /// 既定ではワーカーの cwd でもある（`work_dir` が無いとき）。
    pub workspace: PathBuf,
    /// ADR-0041 D1: 絶対パス。ワーカーの cwd（ローカルの作業場所が git リポジトリで
    /// `mode = worktree` のとき、その run 用の worktree `<workspace>/tree`）。
    /// `None` なら `workspace` がそのまま cwd（Phase 48 までと同じ）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_dir: Option<PathBuf>,
    /// 絶対パス。この run の成果物と結果ファイル（`result.json`）の置き場（ADR-0036 D1）。
    /// workspace を自分で所有するタスクは `<workspace>/artifacts`、親から継いだタスク（plan / delegate の子）は
    /// `<workspace>/.taskd/artifacts/<task_id>`。決めるのはディスパッチャで、アダプタはここに書くだけ。
    pub artifacts_dir: PathBuf,
    pub context: RunContext,
    /// Dispatcher-selected execution route. Credentials are references only; secrets never travel
    /// in the protocol payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_route: Option<SelectedLlmRoute>,
    /// ADR-0074 F5-fix: この run に daemon が実際に与えた `CARGO_TARGET_DIR`（共有ビルドキャッシュ。
    /// 並列の WU は WU ごと）。与えていなければ `None`（`request.json` に出ない）。ワーカーは読まなくてよい
    /// （環境変数そのものは別に渡る。ここは監査用の写し）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cargo_target_dir: Option<PathBuf>,
}

/// Concrete route selected for a worker run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SelectedLlmRoute {
    pub harness_id: String,
    pub source_id: String,
    pub model_id: String,
    pub account_id: String,
    pub endpoint: Option<LlmEndpointReference>,
    pub credential: Option<CredentialReference>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LlmEndpointReference {
    pub base_url: Option<String>,
    pub api_format: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CredentialReference {
    Environment {
        name: String,
    },
    /// An OAuth account's login directory and the environment variable the harness reads it from.
    AccountDirectory {
        path: PathBuf,
        env: String,
    },
}

/// How an adapter carried the daemon-issued routing reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ContextTransport {
    Header,
    Unsupported,
}

/// Trusted adapter report stored at `runs/<run_id>/context-transport.json`.
/// Missing fields from earlier runs decode as unknown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RunTransportEvidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_transport: Option<ContextTransport>,
}

impl RunRequest {
    /// ワーカーを動かすディレクトリ（ADR-0041 D1: worktree があればそこ、無ければ `workspace`）。
    pub fn cwd(&self) -> &std::path::Path {
        self.work_dir.as_deref().unwrap_or(&self.workspace)
    }

    /// Direct conversations may finish with a message instead of a result file.
    /// Do not search their cwd (which can be a home directory) for stray reports.
    pub fn requires_result_file(&self) -> bool {
        self.context.work_unit.is_some()
            || (self.context.cos_chat.is_none()
                && !(self.task.kind == task_core::TaskKind::Execute
                    && self.task.conversation.is_some()))
    }

    /// `artifacts_dir` の**ワーカーから見た**表記。
    ///
    /// - 従来（cwd == workspace）: workspace 相対（`artifacts` / `.taskd/artifacts/<task_id>`）。
    ///   単独タスクのプロンプトは Phase 48 までと 1 バイトも変わらない（ADR-0036 D3）。
    /// - WU は共有 cwd の場合も絶対パス（ADR 2026-10-17-wu-result-location）。
    /// - 成果物が workspace の外（reviewer run 等）: 相対 `artifacts/` は cwd 直下を指して誤配置になるので絶対パス。
    /// - worktree（cwd != workspace。ADR-0041 D1）: 成果物は作業ツリーの**外**にあるので絶対パス。
    ///   `..` を書かせない（`artifact.path` の規則 ADR-0003 D5 と衝突させない）。
    /// - reviewer run（`TaskKind::Review`）: 判定のため `repos/<name>` へ cd するので絶対パス
    ///   （ADR 2026-11-06-misplaced-report-recovery-generalized D5）。
    pub fn artifacts_rel(&self) -> String {
        if self.work_dir.is_some()
            || self.context.work_unit.is_some()
            || self.task.kind == task_core::TaskKind::Review
            || !self.artifacts_dir.starts_with(&self.workspace)
        {
            return self.artifacts_dir.to_string_lossy().into_owned();
        }
        task_core::artifacts::rel_from(&self.workspace, &self.artifacts_dir)
    }

    /// `artifacts_dir` 配下のファイルの絶対パス。
    pub fn artifact_path(&self, name: &str) -> PathBuf {
        self.artifacts_dir.join(name)
    }

    /// `artifacts_dir` 配下のファイルの workspace 相対パス（`artifacts/result.json` 等）。
    pub fn artifact_rel_path(&self, name: &str) -> String {
        format!("{}/{name}", self.artifacts_rel())
    }
}

/// `done.evidence[]`。`command` / `exit` / `stdout_tail` は、コマンドを伴わない条件（`ArtifactExists` / `Reviewer` / `Human`）では
/// 存在しないので任意（ADR-0012 D3, P-12。必須 → 任意の緩和なので後方互換）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Evidence {
    pub criterion: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_tail: Option<String>,
}

/// ワーカー → celeris のメッセージ。`done` / `error` / `question` は終端（ADR-0003 D3）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkerMessage {
    /// ADR-0048 D2（Phase 60a）: `msg` は従来どおり人が読む 1 行。`kind` / `tool` / `summary` /
    /// `detail` / `truncated` / `error` は**任意の追加**で、出さないワーカーはそのまま動く
    /// （`PROTOCOL_VERSION` は上げない）。`detail` は 4 KiB で切る（`truncated`）。
    Progress {
        msg: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<ProgressKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        truncated: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        error: bool,
    },
    /// ADR-0044 D2（Phase 53）: タスクのコメント（任意回、非終端）。`progress` と違って**残る**
    /// （`task_comments` に `author_kind = node` で入り、次の run の前置きにも載る）。
    /// **追加のみ**なので `PROTOCOL_VERSION` は上げない（この行を出さないワーカーはそのまま動く）。
    Comment { body: String },
    /// ADR-0016 D2: 実行中の委譲の提案（任意回、非終端）。celeris は検証を通ったものだけ子タスクとして挿入し、
    /// 拒否した提案は理由を `WorkerProgress` に残す。run は失敗しない。
    Delegate { tasks: Vec<DelegateTask> },
    Artifact {
        name: String,
        /// ワークスペース相対。絶対パス・`..`・ワークスペース外は拒否（ADR-0003 D5）。
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
    },
    Question {
        text: String,
        /// question で終わるまでに観測できた usage（取れた値だけ。追加のみ）。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage: Option<Usage>,
    },
    Done {
        summary: String,
        evidence: Vec<Evidence>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage: Option<Usage>,
    },
    Error {
        message: String,
        retryable: bool,
        /// 供給側の失敗なら種別を付ける（ADR-0010 D5）。付いていれば `retryable` に関わらず `requeue` になる。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_failure: Option<ProviderFailure>,
        /// 失敗までに観測できた usage（取れた値だけ。追加のみ）。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage: Option<Usage>,
    },
    /// 非終端: run 内で累積した usage（累積値。単調に増える）。追加のみ
    /// （`PROTOCOL_VERSION` は変えない。この行を出さないワーカーはそのまま動く）。
    UsageProgress { usage: Usage },
    /// ADR-0072 D9/D10（Phase E1）: graceful yield（`result.json` の `{"yield": {...}}`）。`checkpoint`
    /// は checkpoint の意味の欄を寛容に持つ生の JSON（`task_core::WorkerCheckpointInput` と同じ形）。
    /// この行を出さないワーカーはそのまま動く（追加のみ。`PROTOCOL_VERSION` は変えない）。
    Yielded {
        checkpoint: serde_json::Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage: Option<Usage>,
    },
    /// ADR-0072 D7（Phase E1）: turn / wall-clock / context の上限に当たった（予算切れでも usage を運ぶ）。
    /// 追加のみ（`PROTOCOL_VERSION` は変えない）。
    BudgetExhausted {
        kind: BudgetKind,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage: Option<Usage>,
    },
    /// ADR-0090 D1: クラスタ job の終了待ち（`result.json` と同じ形
    /// `{"type": "wait", "kind": "cluster_job", "cluster": .., "jobs": [..], ...}`）。scheduler はクラスタの設定
    /// （`[[clusters]] scheduler`）で決まり、申告には無い（ADR 2026-11-25-cluster-scheduler-from-config D2）。
    /// `yield` と同じく checkpoint を添えるが、continuation の回数・進捗なしの窓・attempts には数えない。
    /// 追加のみ（`PROTOCOL_VERSION` は変えない）。
    Wait {
        /// 常に `"cluster_job"`。
        kind: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cluster: Option<String>,
        jobs: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        poll_secs: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_secs: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checkpoint: Option<serde_json::Value>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        summary: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage: Option<Usage>,
    },
}

impl WorkerMessage {
    /// 終端メッセージか（ADR-0003 D3）。
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            WorkerMessage::Question { .. }
                | WorkerMessage::Done { .. }
                | WorkerMessage::Error { .. }
                | WorkerMessage::Yielded { .. }
                | WorkerMessage::BudgetExhausted { .. }
                | WorkerMessage::Wait { .. }
        )
    }

    /// ADR-0048 D2（Phase 60a）: `progress` 行を組む（`fields` が既定なら従来の文字列だけの行になる）。
    pub fn progress(msg: impl Into<String>, fields: ProgressFields) -> Self {
        WorkerMessage::Progress {
            msg: msg.into(),
            kind: fields.kind,
            tool: fields.tool,
            summary: fields.summary,
            detail: fields.detail,
            truncated: fields.truncated,
            error: fields.error,
        }
    }

    /// ADR-0048 D2: `progress` 行の構造化フィールド（他のメッセージは `None`）。
    pub fn progress_fields(&self) -> Option<ProgressFields> {
        match self {
            WorkerMessage::Progress {
                kind,
                tool,
                summary,
                detail,
                truncated,
                error,
                ..
            } => Some(ProgressFields {
                kind: *kind,
                tool: tool.clone(),
                summary: summary.clone(),
                detail: detail.clone(),
                truncated: *truncated,
                error: *error,
            }),
            _ => None,
        }
    }
}

/// スキーマ生成用のルート。`docs/protocol/worker-protocol.schema.json` の内容と一致する。
#[derive(Debug, JsonSchema)]
#[allow(dead_code)]
pub struct ProtocolSchema {
    pub run: RunRequest,
    pub message: WorkerMessage,
    /// `artifacts/review.json`（ADR-0007 D1）。
    pub review_output: ReviewOutput,
    /// `runs/<run_id>/context-transport.json`。
    pub transport_evidence: Option<RunTransportEvidence>,
}

/// 生成したスキーマ（`serde_json::Value`）。
pub fn schema_value() -> serde_json::Value {
    let schema = schemars::schema_for!(ProtocolSchema);
    serde_json::to_value(schema).unwrap_or(serde_json::Value::Null)
}

mod campaign;
pub use campaign::{CampaignRunPin, CampaignSelected};
mod design_review;
pub use design_review::{DesignReviewRequest, DesignVerdictOut};
mod parent_checkpoint;
#[cfg(test)]
pub(crate) use parent_checkpoint::tests as parent_checkpoint_tests;
pub use parent_checkpoint::{
    ParentCheckpointChild, ParentCheckpointGoal, ParentCheckpointMetrics, ParentCheckpointOutcome,
    ParentCheckpointPrevious, ParentCheckpointRequest,
};
mod health;
pub use health::{
    DiffStat, HealthFindingCounts, HealthFindingKind, HealthFindingOut, HealthFindingsSummary,
    HealthPolicyState, HealthRepoInput, HealthReportFinding, HealthReviewInput, HealthSeverity,
    HealthVerdictOut, OwnerRow, PathStat, PolicyVerdictOut,
};
mod cos_chat;
mod cos_standing;
pub use cos_chat::{
    COS_CHAT_IMAGE_MEDIA_TYPES, COS_RUN_CREDENTIAL_ENV, CosChatAttachment, CosChatContext,
    CosChatDelivery, CosChatHistory, CosChatHistoryMessage, CosChatInboxDecision, CosChatInboxItem,
    CosChatInboxOption, CosChatInput, CosChatProjectSummary, CosChatRelayedInstruction,
    is_cos_chat_run,
};
pub use cos_standing::{
    COS_MEMORY_PAGE, COS_MEMORY_SCOPE, CosStandingContext, CosStandingGrant, CosStandingPage,
    CosThreadRole,
};

/// 試験用の最小の `Task`。他 crate の試験が `RunRequest` を組むために公開している（製品の経路では使わない）。
#[doc(hidden)]
pub fn sample_task_for_tests() -> Task {
    use task_core::*;
    let now = time::OffsetDateTime::now_utc();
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
        kind: TaskKind::Execute,
        title: "t".into(),
        objective: "o".into(),
        acceptance: vec![Criterion {
            text: "c".into(),
            check: Check::Command {
                cmd: "true".into(),
                expect_exit: 0,
            },
        }],
        inputs: vec![],
        depends_on: vec![],
        status: Status::Running,
        priority: 0,
        worker_hint: WorkerHint {
            tier: Tier::Standard,
        },
        workspace: WorkspaceSpec::Local {
            path: PathBuf::from("/tmp/ws"),
            mode: None,
        },
        budget: Budget {
            max_turns: 10,
            max_wall_secs: 60,
            max_retries: 1,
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

#[cfg(test)]
pub(crate) mod tests;
