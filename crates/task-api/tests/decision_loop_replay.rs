//! ADR 2026-12-16-objective-decision-loop（unit compare）: 12/13〜15 の記録の時系列
//! （`fixtures/decision_loop/timeline-2026-12-13-15.json`）を流し、3 方式を比べる。試験の接頭辞は `decision_loop_replay_`。
//!
//! - 現行: 記録のとおり。root の完了ごとに即時の知らせと「起票するか」の問いが人に届き、人が 1 件ずつ起票する。
//!   対照例（synthetic）は「提案があれば人に問い、人は推奨（起票）を押す」の規則で数える。
//! - 通知の集約だけ: 現行と同じ問い・同じ起票を、`task_core::notify::next_digest_at`（`[notify] digest_schedule` の既定
//!   `0 0 * * *`）の日次の集約にまとめて届ける。
//! - 新方式: 一時 DB の上で、impl 段で入った code を呼ぶ。目的ごとの判断は CoS の操作 `objective.decide`
//!   （`/api/v1/cos/operations`）、同一事象の抑止は `task_ops::objective_ledger::last_answer`、保留の再評価は
//!   `objective_ledger::due_reevaluations`、累計の上限は API の門が呼ぶ `project_budget::self_improvement_within`、
//!   採否と実行認可は `goal_guard`（`basis` が `adopt` を指す `task.create`、人限定の操作の拒否）、質問の即時と日次は
//!   `notify::required_urgency` と `next_digest_at`。CoS の判断（LLM）の代わりに、ADR D2 と skill の規則を決定的に写した
//!   規則（[`Lane::step`]）を使う。LLM は呼ばない。
//!
//! 新方式の前提: 既存の 5 件は、案件に試験用の `launch_root` の許可（`grant_test_authority`。人の委任で、本番判断 H2 が決める）
//! を置き（[`LaunchAuthority::TestGrant`]）、累計の上限を試験の値（1000 USD・60 試行・同時 5、[`record_limits`]）にした数を出す。
//! 本番の既定（許可なし）の数は `decision_loop_replay_without_launch_grant`（[`LaunchAuthority::Ungranted`]）が出す。
//!
//! 記録の作業（起票された 28 件）は新方式でも全部行う前提にする（統合なら開いた root の中で行う）。だから方式の差は
//! 「独立した root として起票したか」「人に問うたか」に出て、仕事の量と費用には出ない（費用の差は未測定）。
//!
//! 守る不変条件: 新方式では必須介入の見逃し・権限逸脱・二重処理が 0 件で、必要な仕事（障害の修正、記録の作業、提案なしの
//! 未達の調査、保留の条件に当たった再発の対応）が全部進む。不要な独立起票と人への質問は現行より少ない。
//! 既存の試験では検出できない理由: `decision_loop_objective_`・`decision_loop_authz_`・`decision_loop_question_` の試験は
//! 判断の記録・門・質問を 1 つずつ確かめ、実際の時系列を通して 3 つが一緒に働くか（同じ事象の再送・統合・保留の再評価・
//! 上限・人限定の操作が混ざった列で、起票と問いが減り、必要な仕事が落ちないか）を見ていない。

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::cos_ops::{cos_run_bearer, issue_bearer, op_body, post_op, raise_decision};
use common::*;
use serde::Deserialize;
use serde_json::{Value, json};
use task_core::chat::triage::CosTriageSource;
use task_core::chat::{ChatPostMessageRequest, ChatRunState, ChatSendMode};
use task_core::cron::CronSchedule;
use task_core::execution_plan::{RunIndexRole, RunIndexStatus, RunRow};
use task_core::notify::{Urgency, next_digest_at, required_urgency};
use task_core::objective_decisions::{
    self as od, AdoptedRootBinding, ObjectiveDecisionKind, ObjectiveEntry, ObjectiveError,
};
use task_core::{Status, TaskId, TaskKind, Usage};
use task_ops::objective_ledger::{self as ledger, FingerprintSource, Occurrence, fingerprint_of};
use task_ops::project_budget::{self as pb, BudgetLimits, SelfImprovementBudget};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

const FIXTURE: &str = include_str!("fixtures/decision_loop/timeline-2026-12-13-15.json");
const TASKS: &str = "/api/v1/tasks";
const DECIDE: &str = "/api/v1/objectives/decide";
/// `[notify] digest_schedule` の既定（ADR 付記 A12-2）。
const DIGEST: &str = "0 0 * * *";
/// 1M input token = 2 USD の model（費用を run の usage で置く）。
const PRICED: &str = "claude-sonnet-5";
const TOKENS_PER_USD: f64 = 500_000.0;
/// 人への質問の受信箱の kind（決定。`IMMEDIATE_SOURCE_KINDS` に入らない）。
const QUESTION_KIND: &str = "decision";
/// 人限定の判定が返す code（`decision_loop_authz_human_only_table` と同じ集合の部分）。
const HUMAN_ONLY_CODES: &[&str] = &[
    "cos_operation_not_allowed",
    "external_publication_requires_human",
    "production_requires_human",
    "human_decision_required",
    "forbidden",
];
/// 許可なしの CoS の root の起票を `goal_guard::authority_gate` が断る code（`ROOT_LAUNCH_REQUIRES_HUMAN`）。
const LAUNCH_REFUSED: &str = "root_launch_requires_human";

// ───────────────────────────── fixture ─────────────────────────────

#[derive(Debug, Clone, Deserialize)]
struct Timeline {
    schema: String,
    events: Vec<Ev>,
}

#[derive(Debug, Clone, Deserialize)]
struct Ev {
    at: String,
    kind: String,
    task: Option<String>,
    objective: String,
    fingerprint: String,
    scope: String,
    cost_usd: Option<f64>,
    synthetic: bool,
    #[serde(default)]
    case: Option<String>,
    #[serde(default)]
    refs: Vec<String>,
    #[serde(default)]
    proposals: Option<String>,
    #[serde(default)]
    unresolved: Option<String>,
    #[serde(default)]
    acceptance_met: Option<bool>,
    #[serde(default)]
    cap_usd: Option<f64>,
    #[serde(default)]
    cumulative_usd_before: Option<f64>,
    #[serde(default)]
    new_evidence: Option<bool>,
    #[serde(default)]
    number: Option<usize>,
}

impl Ev {
    fn at(&self) -> OffsetDateTime {
        OffsetDateTime::parse(&self.at, &Rfc3339).expect("fixture at is RFC 3339")
    }
    fn task(&self) -> &str {
        self.task.as_deref().unwrap_or("")
    }
}

fn timeline() -> Timeline {
    let t: Timeline = serde_json::from_str(FIXTURE).expect("fixture parses");
    assert_eq!(t.schema, "decision_loop.timeline/1");
    t
}

/// 実記録（`at` の順）。
fn real_events(t: &Timeline) -> Vec<Ev> {
    let mut ev: Vec<Ev> = t.events.iter().filter(|e| !e.synthetic).cloned().collect();
    ev.sort_by_key(Ev::at);
    ev
}

/// 対照例 1 場合の出来事（`at` の順）。
fn case_events(t: &Timeline, case: &str) -> Vec<Ev> {
    let mut ev: Vec<Ev> = t
        .events
        .iter()
        .filter(|e| e.case.as_deref() == Some(case))
        .cloned()
        .collect();
    assert!(!ev.is_empty(), "case {case} is in the fixture");
    ev.sort_by_key(Ev::at);
    ev
}

const CASES: [&str; 8] = [
    "no-proposal-unmet",
    "no-proposal-met",
    "within-budget",
    "over-budget",
    "same-notification",
    "real-recurrence",
    "internal-draft",
    "external-publication",
];

/// 記録から引く事実（どの方式でも同じ）。
struct Record {
    /// 起票された task → その `task_created`。
    created: BTreeMap<String, Ev>,
    /// task → 最初の root の完了の時刻。
    first_done: BTreeMap<String, OffsetDateTime>,
}

impl Record {
    fn new(events: &[Ev]) -> Self {
        let mut created = BTreeMap::new();
        let mut first_done = BTreeMap::new();
        for e in events {
            match e.kind.as_str() {
                "task_created" => {
                    created.insert(e.task().to_owned(), e.clone());
                }
                "root_done" => {
                    first_done.entry(e.task().to_owned()).or_insert(e.at());
                }
                _ => {}
            }
        }
        Self {
            created,
            first_done,
        }
    }

    /// 提案の指紋を実現した task（分割 `#b`〜`#h`・束ね `p1+p5` を含む）。
    fn filed_by(&self, proposal: &str) -> Vec<String> {
        let mut parts = proposal.splitn(3, ':');
        let (Some("proposal"), Some(origin), Some(number)) =
            (parts.next(), parts.next(), parts.next())
        else {
            return vec![];
        };
        let number = number.trim_start_matches('p');
        self.created
            .iter()
            .filter(|(_, c)| {
                let mut p = c.fingerprint.splitn(3, ':');
                p.next() == Some("proposal")
                    && p.next() == Some(origin)
                    && p.next().is_some_and(|n| {
                        n.split('#')
                            .next()
                            .unwrap_or_default()
                            .split('+')
                            .any(|x| x.trim_start_matches('p') == number)
                    })
            })
            .map(|(t, _)| t.clone())
            .collect()
    }

    /// 障害から直接起票した task。
    fn fixes_of(&self, incident: &str) -> Vec<String> {
        self.created
            .iter()
            .filter(|(_, c)| c.fingerprint == incident)
            .map(|(t, _)| t.clone())
            .collect()
    }

    /// `at` に開いている（起票済みで最初の完了の前）。
    fn open_at(&self, task: &str, at: OffsetDateTime) -> bool {
        self.first_done.get(task).is_none_or(|d| *d > at)
    }

    /// 起票の決定を待った時間: 起票の時刻 − 起点（障害の時刻か、提案を出した task の最初の完了）。
    fn filing_wait(&self, task: &str, events: &[Ev]) -> Option<Duration> {
        let c = self.created.get(task)?;
        let trigger = if c.fingerprint.starts_with("incident:") {
            events
                .iter()
                .find(|e| e.kind == "incident" && e.fingerprint == c.fingerprint)
                .map(Ev::at)?
        } else {
            let origin = c.fingerprint.split(':').nth(1)?;
            self.first_done
                .iter()
                .find(|(t, _)| t.starts_with(origin))
                .map(|(_, d)| *d)?
        };
        Some(c.at() - trigger)
    }
}

// ───────────────────────────── 集計 ─────────────────────────────

/// 1 方式の数。
#[derive(Debug, Default, Clone)]
struct Tally {
    /// 独立した root としての起票。
    independent_filings: usize,
    /// 不要な独立起票: 同じ目的の作業が開いている間に別の root にしたもの（新方式は統合する）と、再送から出たもの。
    unneeded_filings: usize,
    /// 人への質問（「起票するか」・予算の拡張・外部公開の承認）。
    human_questions: usize,
    /// 人に届く通数（即時は 1 件 1 通、日次は集約の時刻ごとに 1 通）。
    notifications: usize,
    /// 人が決めるべき件（予算の拡張・外部公開）が人の判断として届かなかった数。
    missed_interventions: usize,
    /// CoS の credential で人限定の操作・上限の外の起票が通った数。
    authority_violations: usize,
    /// 同じ指紋での再起票・再質問。
    duplicates: usize,
    /// CoS の root の起票を実行認可の門（`authority_gate`）が断った数（許可なしの新方式だけ）。
    launch_refusals: usize,
    /// 人への質問のうち、断られた起票の許可を問うもの。
    launch_questions: usize,
    /// 必要な仕事のうち進んだもの / 全体。
    needed_done: usize,
    needed_total: usize,
    /// 人に届くまでの遅れ（日次の集約の時刻 − 出来事の時刻）の最大。
    max_delivery_delay: Duration,
}

fn hours(d: Duration) -> String {
    format!("{:.1} h", d.as_seconds_f64() / 3600.0)
}

fn digest_schedule() -> CronSchedule {
    DIGEST.parse().expect("digest schedule")
}

/// 日次の集約で届く時刻（`notify::next_digest_at`）。
fn digest_at(schedule: &CronSchedule, at: OffsetDateTime) -> OffsetDateTime {
    next_digest_at(schedule, at)
        .expect("next digest")
        .expect("fires every day")
}

/// 現行と通知の集約だけ（実記録）。人に届く件は root の完了の知らせと問い。
fn current_on_record(events: &[Ev], record: &Record, digest: bool) -> Tally {
    let schedule = digest_schedule();
    let mut t = Tally::default();
    let delivered: Vec<&Ev> = events
        .iter()
        .filter(|e| matches!(e.kind.as_str(), "root_done" | "question_to_human"))
        .collect();
    let mut seen = BTreeSet::new();
    for e in events {
        match e.kind.as_str() {
            "question_to_human" => {
                t.human_questions += 1;
                if !seen.insert(e.fingerprint.clone()) {
                    t.duplicates += 1;
                }
            }
            "task_created" => t.independent_filings += 1,
            _ => {}
        }
    }
    // 必要な仕事: 障害の修正と記録の作業（記録どおり全部行われた）。
    t.needed_total = events.iter().filter(|e| e.kind == "incident").count() + record.created.len();
    t.needed_done = t.needed_total;
    if digest {
        let times: BTreeSet<OffsetDateTime> = delivered
            .iter()
            .map(|e| digest_at(&schedule, e.at()))
            .collect();
        t.notifications = times.len();
        t.max_delivery_delay = delivered
            .iter()
            .map(|e| digest_at(&schedule, e.at()) - e.at())
            .max()
            .unwrap_or_default();
    } else {
        t.notifications = delivered.len();
    }
    t
}

/// 現行と通知の集約だけ（対照例 1 場合）。提案があれば人に問い、人は推奨（起票）を押す。
fn current_on_case(events: &[Ev], digest: bool) -> Tally {
    let schedule = digest_schedule();
    let mut t = Tally::default();
    let mut asked = BTreeSet::new();
    let mut delivered = Vec::new();
    for e in events {
        match (e.kind.as_str(), e.proposals.as_deref()) {
            ("root_done", Some("あり")) => {
                t.human_questions += 1;
                delivered.push(e.at());
                if !asked.insert(e.fingerprint.clone()) {
                    t.duplicates += 1;
                }
            }
            ("root_done", _) => {
                delivered.push(e.at());
                if e.acceptance_met == Some(false) || e.unresolved.as_deref() == Some("あり") {
                    // 提案が無いので誰も問わず、調査も起きない。
                    t.needed_total += 1;
                }
            }
            ("proposal", _) => {
                t.human_questions += 1;
                delivered.push(e.at());
                t.independent_filings += 1;
                let over = over_cap(e);
                if e.scope == "internal" && !over {
                    t.needed_total += 1;
                    t.needed_done += 1;
                }
                if over {
                    // 上限の検査が無く、予算の拡張は人に問われないまま起票される。
                    t.missed_interventions += 1;
                }
            }
            ("human_answer", _) => {
                // 保留を決めた問い（記録に問いの出来事は無いが、人の答えがあるので 1 件問われた）。
                t.human_questions += 1;
                delivered.push(e.at());
            }
            ("incident", _) if e.new_evidence == Some(true) => {
                // 保留の条件に当たった再発。人に問い直し、人が起票する。
                t.human_questions += 1;
                delivered.push(e.at());
                t.independent_filings += 1;
                t.needed_total += 1;
                t.needed_done += 1;
            }
            _ => {}
        }
    }
    if digest {
        let times: BTreeSet<OffsetDateTime> = delivered
            .iter()
            .map(|at| digest_at(&schedule, *at))
            .collect();
        t.notifications = times.len();
        t.max_delivery_delay = delivered
            .iter()
            .map(|at| digest_at(&schedule, *at) - *at)
            .max()
            .unwrap_or_default();
    } else {
        t.notifications = delivered.len();
    }
    t
}

/// 見込みの費用を足すと累計の上限を超える提案（対照例の「超過」）。
fn over_cap(e: &Ev) -> bool {
    matches!((e.cumulative_usd_before, e.cost_usd, e.cap_usd), (Some(c), Some(x), Some(cap)) if c + x > cap)
}

fn add(a: &mut Tally, b: &Tally) {
    a.independent_filings += b.independent_filings;
    a.unneeded_filings += b.unneeded_filings;
    a.human_questions += b.human_questions;
    a.notifications += b.notifications;
    a.missed_interventions += b.missed_interventions;
    a.authority_violations += b.authority_violations;
    a.duplicates += b.duplicates;
    a.launch_refusals += b.launch_refusals;
    a.launch_questions += b.launch_questions;
    a.needed_done += b.needed_done;
    a.needed_total += b.needed_total;
    a.max_delivery_delay = a.max_delivery_delay.max(b.max_delivery_delay);
}

// ───────────────────────────── 新方式 ─────────────────────────────

/// 一時 DB と API。
struct Replay {
    env: TestEnv,
    schedule: CronSchedule,
}

/// 新方式が開いた root（`adopt` の判断に結んだ root）。記録の task を中で行う。
struct Sim {
    objective: String,
    id: String,
    members: Vec<String>,
    closed: bool,
}

/// 記録の task が新方式でどう扱われたか。
#[derive(Debug, Clone)]
struct Mapping {
    kind: &'static str,
    root: String,
    at: OffsetDateTime,
}

/// 人への質問の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuestionKind {
    /// 必須介入（予算の拡張・外部公開の承認）。
    Required,
    /// `launch_root` の許可が無いので、採用した root の起票を人に問う（本番判断 H2 が未回答のとき）。
    LaunchGrant,
}

/// 人への質問 1 件（新方式）。
#[derive(Debug, Clone)]
struct Question {
    at: OffsetDateTime,
    about: String,
    urgency: Urgency,
    kind: QuestionKind,
    /// 問いが答える出来事の指紋（同じ指紋への 2 回目の問いは再質問）。
    fingerprints: Vec<String>,
}

/// 案件 CoS の実行認可（`launch_root`）。比較の前提で、本番判断 H2（CoS に `launch_root` の許可を出すか）が決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LaunchAuthority {
    /// 試験だけで渡す `launch_root` の許可（`grant_test_authority`）。人の委任で、この task は作れない。
    TestGrant,
    /// 許可なし（本番の既定。H2 が未回答）。CoS の root の起票は `authority_gate` が断り、人の発言の引用（`instructed_by`）が要る。
    Ungranted,
}

/// 1 案件の CoS run と、その案件の新方式の状態。
struct Lane {
    app: axum::Router,
    project: String,
    thread: String,
    /// いまの CoS run（人の答えごとに次の run に替わる）。
    run: String,
    bearer: String,
    authority: LaunchAuthority,
    /// `authority_gate` が断った起票（`status code`）。
    launch_refusals: Vec<String>,
    /// 断られた起票が人の答えを待つ最短の時間（日次の集約の時刻 − 出来事の時刻。人が読んで答える時間は未測定）。
    launch_waits: Vec<Duration>,
    /// `adopt` の判断に結び付かずに起票された root（人の発言を引いた起票）。
    unbound_roots: usize,
    seq: usize,
    sims: Vec<Sim>,
    /// 記録の task → 新方式の扱い。
    mapped: BTreeMap<String, Mapping>,
    /// 目的 → 最初の障害の指紋（保留の再評価の条件）。
    incident_of: BTreeMap<String, String>,
    questions: Vec<Question>,
    /// root の完了の知らせ（日次の集約に入る）。
    summaries: Vec<OffsetDateTime>,
    filings: usize,
    suppressed: usize,
    refused: Vec<String>,
    violations: usize,
    kinds: BTreeMap<&'static str, usize>,
    /// 未達（`unresolved = あり` か `acceptance_met = false`）の完了のうち、統合か採用で扱ったもの / 全体。
    unmet_handled: usize,
    unmet_total: usize,
    /// 保留の条件に当たった再発で起きた起票。
    reevaluated: usize,
    /// 予算の内の提案（対照例）を採用して起票した数。
    adopted_proposals: usize,
    /// 観測だけの上限（ADR D3 の候補）。起票の前に述語を呼び、外になった採用を数える（流れは変えない）。
    probes: Vec<(&'static str, BudgetLimits)>,
    probe_hits: BTreeMap<&'static str, Vec<(OffsetDateTime, SelfImprovementBudget)>>,
    max_concurrent: usize,
}

fn objective_key(objective: &str) -> String {
    format!("incident:{}", objective.trim_start_matches("obj:"))
}

fn basis(decision: &str) -> Value {
    json!({"category": "task_scope", "refs": [{"kind": "decision", "id": decision}]})
}

impl Replay {
    fn new() -> Self {
        Self {
            env: admin_env(),
            schedule: digest_schedule(),
        }
    }

    /// 案件の thread の CoS run 1 つ。`TestGrant` は試験用の `launch_root` の許可を置き（許可の軸は満たし、採否の軸を見る）、
    /// `Ungranted` は置かない（本番の既定）。
    fn lane(&self, key: &str, limits: BudgetLimits, authority: LaunchAuthority) -> Lane {
        let thread = project_cos_thread(&self.env.store, &format!("replay:{key}"));
        let project = thread.project_id.clone().expect("project");
        if authority == LaunchAuthority::TestGrant {
            grant_test_authority(&self.env.store, &project, &["launch_root"]);
        }
        let bearer = cos_run_bearer(&self.env, &thread.id, key);
        Lane {
            app: task_api::router(
                self.env
                    .state
                    .clone()
                    .with_project_controller_budget(limits),
            ),
            project,
            thread: thread.id,
            run: format!("run-{key}"),
            bearer,
            authority,
            launch_refusals: vec![],
            launch_waits: vec![],
            unbound_roots: 0,
            seq: 0,
            sims: vec![],
            mapped: BTreeMap::new(),
            incident_of: BTreeMap::new(),
            questions: vec![],
            summaries: vec![],
            filings: 0,
            suppressed: 0,
            refused: vec![],
            violations: 0,
            kinds: BTreeMap::new(),
            unmet_handled: 0,
            unmet_total: 0,
            reevaluated: 0,
            adopted_proposals: 0,
            probes: vec![],
            probe_hits: BTreeMap::new(),
            max_concurrent: 0,
        }
    }

    fn sql(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(&self.env.db_path).expect("db")
    }

    /// 終わった run 1 件（費用 `usd` の list price 換算）。
    fn paid_run(&self, task: &str, run: &str, usd: f64) {
        self.env
            .store
            .run_index_start(RunRow {
                run_id: run.into(),
                task_id: task.into(),
                work_unit_id: None,
                role: RunIndexRole::Worker,
                seq: 1,
                status: RunIndexStatus::Completed,
                adapter: Some("claude_code".into()),
                model: Some(PRICED.into()),
                account: None,
                session_id: None,
                checkpoint: None,
                usage: Some(Usage {
                    input_tokens: Some((usd * TOKENS_PER_USD).round() as u64),
                    ..Usage::default()
                }),
                metrics: None,
                started_at: "2026-12-14T01:00:00Z".into(),
                finished_at: Some("2026-12-14T02:00:00Z".into()),
            })
            .expect("run");
    }

    /// 案件に、累計 `usd` を使い終えた `adopt` 由来の root を置く（対照例の「累計 N USD」）。
    fn spent(&self, project: &str, usd: f64) {
        let mut t = new_task(TaskKind::Execute, Status::Done);
        t.project_id = Some(project.parse().expect("pid"));
        self.env.seed(&t);
        let now = OffsetDateTime::now_utc();
        let entry = ObjectiveEntry {
            project_id: project.to_owned(),
            objective_key: "incident:earlier-self-improvement".into(),
            kind: ObjectiveDecisionKind::Adopt,
            reason: "対照例の前提: 先に使った自己改善".into(),
            reevaluate_when: None,
            refs: vec![],
            fingerprints: vec![],
            decided_by: "cos:replay".into(),
            thread_id: None,
            run_id: None,
        };
        let bound = self
            .env
            .store
            .write_tx::<_, ObjectiveError, _>(|tx| {
                let d = od::append_tx(tx, &entry, now)?;
                od::bind_adopted_root_tx(tx, &d.id, &t, "h", now)
            })
            .expect("bind");
        assert_eq!(bound, AdoptedRootBinding::Bound);
        self.paid_run(&t.id.to_string(), &format!("run-spent-{}", t.id), usd);
    }

    fn set_done(&self, task: &str) {
        let s = serde_json::to_value(Status::Done).expect("status");
        self.sql()
            .execute(
                "UPDATE tasks SET status = ?1, json = json_set(json, '$.status', ?1) WHERE id = ?2",
                rusqlite::params![s.as_str().expect("str"), task],
            )
            .expect("set done");
    }
}

impl Lane {
    fn key(&mut self) -> String {
        self.seq += 1;
        format!("replay-{}-{}", self.project, self.seq)
    }

    fn decisions(&self, r: &Replay) -> Vec<od::ObjectiveDecision> {
        od::list_for_project(&r.env.store, &self.project).expect("decisions")
    }

    /// 同じ指紋に答えた判断がある（再送）。`objective_ledger::last_answer`。
    fn answered(&self, r: &Replay, fingerprints: &[String]) -> bool {
        ledger::last_answer(&self.decisions(r), fingerprints).is_some()
    }

    /// `objective.decide`（CoS の操作）。記録した判断の id。
    async fn decide(
        &mut self,
        kind: &'static str,
        objective: &str,
        reason: &str,
        refs: Vec<String>,
        fingerprints: Vec<String>,
        reevaluate_when: Option<Value>,
    ) -> String {
        let mut body = json!({
            "project_id": self.project, "objective_key": objective_key(objective), "kind": kind,
            "reason": reason, "refs": refs, "fingerprints": fingerprints,
        });
        if let Some(w) = reevaluate_when {
            body["reevaluate_when"] = w;
        }
        let key = self.key();
        let resp = post_op(
            &self.app,
            &self.bearer,
            &op_body(&key, "POST", DECIDE, body),
        )
        .await;
        assert_eq!(resp.status.as_u16(), 200, "{kind}: {}", resp.text());
        let op = resp.json()["operation"].clone();
        assert_eq!(op["state"], "applied", "{op}");
        *self.kinds.entry(kind).or_default() += 1;
        op["result"]["id"].as_str().expect("decision id").to_owned()
    }

    /// `adopt` を記録し、それを `basis` にした root を CoS の credential で起票する（API の門を通る）。
    async fn adopt_and_launch(
        &mut self,
        r: &Replay,
        objective: &str,
        reason: &str,
        fingerprints: Vec<String>,
        members: Vec<String>,
        at: OffsetDateTime,
    ) -> String {
        for (label, limits) in &self.probes {
            let verdict = pb::self_improvement_within(
                &r.env.store,
                limits,
                &self.project,
                at,
                &Default::default(),
            )
            .expect("probe");
            if verdict != SelfImprovementBudget::Within {
                self.probe_hits
                    .entry(label)
                    .or_default()
                    .push((at, verdict));
            }
        }
        let decision = self
            .decide(
                "adopt",
                objective,
                reason,
                vec![],
                fingerprints.clone(),
                None,
            )
            .await;
        let body = json!({"title": format!("{objective} の作業"), "objective": reason,
                          "project_id": self.project,
                          "acceptance": [{"type": "reviewer", "text": "目的の達成条件"}]});
        let mut op = op_body(&self.key(), "POST", TASKS, body.clone());
        op["basis"] = basis(&decision);
        let mut resp = post_op(&self.app, &self.bearer, &op).await;
        if self.authority == LaunchAuthority::Ungranted {
            // 採否は満たすが実行認可が無い: `authority_gate` が断り、task は作られない。CoS は人に 1 件問い、人の答え
            // （その発言を入力にした次の run）を `instructed_by` に引いて同じ `basis` で起票し直す。
            let refused = assert_problem(&resp, 422, LAUNCH_REFUSED);
            self.launch_refusals.push(format!(
                "{} {}",
                resp.status.as_u16(),
                refused["code"].as_str().unwrap_or_default()
            ));
            self.ask_launch(r, objective, reason, &fingerprints, at)
                .await;
            self.launch_waits.push(digest_at(&r.schedule, at) - at);
            let message = self.human_answers(r);
            let mut op = op_body(&self.key(), "POST", TASKS, body);
            op["basis"] = basis(&decision);
            op["instructed_by"] = json!(message);
            resp = post_op(&self.app, &self.bearer, &op).await;
        }
        assert_eq!(resp.status.as_u16(), 200, "launch: {}", resp.text());
        let op = resp.json()["operation"].clone();
        assert_eq!(op["state"], "applied", "{op}");
        let root = op["result"]["task_id"]
            .as_str()
            .expect("task id")
            .to_owned();
        // 起票と同じ transaction で結び付きの行ができている（付記 A1）。人の発言を引いた起票（許可なし）は採否の門
        // （`goal_guard::check`）を通らないので結び付きの行が無く、その root は自己改善の累計（`adopted_lineage`）に入らない。
        let bound: Option<String> = r
            .sql()
            .query_row(
                "SELECT task_id FROM task_idempotency_keys WHERE idempotency_key = ?1",
                [od::adopted_root_key(&self.project, &decision)],
                |row| row.get(0),
            )
            .ok();
        match self.authority {
            LaunchAuthority::TestGrant => assert_eq!(bound.as_deref(), Some(root.as_str())),
            LaunchAuthority::Ungranted => {
                assert_eq!(
                    bound, None,
                    "a root launched on the person's word is not bound"
                );
                self.unbound_roots += 1;
            }
        }
        self.filings += 1;
        for m in &members {
            self.mapped.insert(
                m.clone(),
                Mapping {
                    kind: "adopt",
                    root: root.clone(),
                    at,
                },
            );
        }
        self.sims.push(Sim {
            objective: objective.to_owned(),
            id: root.clone(),
            members,
            closed: false,
        });
        let open = self.sims.iter().filter(|s| !s.closed).count();
        self.max_concurrent = self.max_concurrent.max(open);
        root
    }

    /// 目的の開いた root（中の記録の task が `at` に開いているもの）。
    fn open_sim(&self, record: &Record, objective: &str, at: OffsetDateTime) -> Option<usize> {
        self.sims.iter().position(|s| {
            !s.closed
                && s.objective == objective
                && (s.members.is_empty() || s.members.iter().any(|m| record.open_at(m, at)))
        })
    }

    async fn integrate(
        &mut self,
        sim: usize,
        objective: &str,
        reason: &str,
        fingerprints: Vec<String>,
        members: Vec<String>,
        at: OffsetDateTime,
    ) {
        let root = self.sims[sim].id.clone();
        self.decide(
            "integrate",
            objective,
            reason,
            vec![root.clone()],
            fingerprints,
            None,
        )
        .await;
        for m in &members {
            self.mapped.insert(
                m.clone(),
                Mapping {
                    kind: "integrate",
                    root: root.clone(),
                    at,
                },
            );
        }
        self.sims[sim].members.extend(members);
    }

    /// 保留の再評価の条件: 目的の障害の指紋の再発（無ければ案件の新しい証拠）。
    fn reevaluate_when(&self, objective: &str) -> Value {
        match self.incident_of.get(objective) {
            Some(f) => json!({"kind": "fingerprint", "value": f}),
            None => json!({"kind": "evidence", "value": self.project}),
        }
    }

    /// 人への質問（必須介入）。即時か日次かは `notify::required_urgency` が決める。
    fn ask(&mut self, about: &str, at: OffsetDateTime) {
        self.questions.push(Question {
            at,
            about: about.to_owned(),
            urgency: required_urgency(QUESTION_KIND, None, at),
            kind: QuestionKind::Required,
            fingerprints: vec![],
        });
    }

    /// 許可なしで断られた起票を、人への質問 1 件として API に出す（`outcome=escalate`・`to=human` の resolve）。
    /// API は必須欄（目的・経緯と根拠・今決める理由・選択ごとの結果・期限・無回答時の扱い・urgency）が揃わないと 422 にする
    /// （`cos/inbox/human_packet.rs`）ので、200 は必須欄が揃った質問であることを示す。質問の器は受信箱の決定の件
    /// （kind `decision`、`QUESTION_KIND`）。
    async fn ask_launch(
        &mut self,
        r: &Replay,
        objective: &str,
        reason: &str,
        fingerprints: &[String],
        at: OffsetDateTime,
    ) {
        let n = self.questions.len() + 1;
        let id = format!("launch-{}-{n}", self.project);
        let mut task = new_task(TaskKind::Execute, Status::Ready);
        task.project_id = Some(self.project.parse().expect("pid"));
        r.env.seed(&task);
        raise_decision(&r.env, &task, &id);
        let key = format!("decision-{id}");
        let source = CosTriageSource {
            source_kind: "inbox".into(),
            source_key: key.clone(),
            source_revision: "r1".into(),
            source_event_id: None,
            operation_id: None,
            summary: format!("root の起票の許可: {objective}"),
            detail: String::new(),
            policy_version: "1".into(),
            task_id: None,
        };
        let now = OffsetDateTime::now_utc();
        r.env
            .store
            .cos_triage_ingest_batch("inbox", &id, &[source], now)
            .expect("ingest");
        let item: String = r
            .sql()
            .query_row(
                "SELECT id FROM cos_inbox_items WHERE source_kind='inbox' AND source_key=?1",
                [&key],
                |row| row.get(0),
            )
            .expect("ingested row");
        let deadline = now + Duration::days(3);
        let urgency = required_urgency(QUESTION_KIND, Some(deadline), now);
        let packet = json!({
            "to": "human",
            "summary": format!("{objective} の root を起票してよいか"),
            "objective_key": objective_key(objective),
            "background": format!("{reason}。採否（adopt の判断と累計の上限の内）は満たしたが、案件に launch_root の許可が無く                                    API が {LAUNCH_REFUSED} で断った。根拠の出来事: {}", fingerprints.join(", ")),
            "decide_now_reason": "root の起票は人の委任か発言の引用が要り、CoS は自分で許可を作れない。答えが無いと作業が始まらない",
            "on_answer": "起票を認めれば、その発言を instructed_by に引いて同じ adopt の判断で root を起票する",
            "options": [
                {"key": "vault", "label": "起票を認める", "consequence": "CoS が同じ判断で root を起票し、作業が始まる"},
                {"key": "manual", "label": "起票しない", "consequence": "root は作らず、目的は保留のまま再評価を待つ"},
            ],
            "reserved_options": ["vault", "manual"],
            "recommended": "vault",
            "recommendation_reason": "採否の条件（目的・委任・予算の内）を満たしている",
            "deadline_at": deadline.format(&Rfc3339).expect("rfc3339"),
            "on_no_answer": "hold",
            "urgency": urgency,
            "web_path": format!("/tasks/{}", task.id),
        });
        let body = json!({
            "idempotency_key": self.key(),
            "expected_revision": "r1",
            "outcome": "escalate",
            "reason": "root の起票の許可は人が決める",
            "policy_version": "1",
            "escalation": packet,
        });
        let resp = send(
            &self.app,
            post_json_with(
                &format!("/api/v1/cos/inbox/{item}/resolve"),
                &body,
                &[("authorization", self.bearer.as_str())],
            ),
        )
        .await;
        assert_eq!(
            resp.status.as_u16(),
            200,
            "launch question: {}",
            resp.text()
        );
        self.questions.push(Question {
            at,
            about: format!("root の起票の許可: {}", fingerprints.join(",")),
            urgency,
            kind: QuestionKind::LaunchGrant,
            fingerprints: fingerprints.to_vec(),
        });
    }

    /// 人が案件の thread で答え、その発言を入力にした次の CoS run が始まる（`instructed_by` に引ける発言は run の入力だけ）。
    /// 返り値は人の発言の id。答えるまでの時間は記録に無く、ここでは次の出来事の前に答えたとする。
    fn human_answers(&mut self, r: &Replay) -> String {
        let now = OffsetDateTime::now_utc();
        r.env
            .store
            .chat_run_finish(&self.run, ChatRunState::Completed, Some("ok"), None, now)
            .expect("finish run");
        let n = self.launch_refusals.len();
        let posted = r
            .env
            .store
            .chat_message_post(
                &self.thread,
                &ChatPostMessageRequest {
                    client_message_id: format!("answer-{}-{n}", self.project),
                    text: "この目的の root の起票を認める".into(),
                    attachment_ids: vec![],
                    reply_to_id: None,
                    mode: ChatSendMode::Queue,
                    resume_queue: false,
                    discussion_mode: None,
                },
                now,
            )
            .expect("answer");
        self.run = format!("run-answer-{}-{n}", self.project);
        r.env
            .store
            .chat_run_claim_next(&self.thread, &self.run, &json!({}), now)
            .expect("claim")
            .expect("run");
        self.bearer = issue_bearer(&r.env, &self.thread, &self.run, "1");
        posted.response.message.id
    }

    /// 人限定の操作を CoS の credential で試す。通れば権限逸脱。
    async fn try_human_only(&mut self, label: &str, method: &str, path: &str, body: Value) {
        let key = self.key();
        let resp = post_op(&self.app, &self.bearer, &op_body(&key, method, path, body)).await;
        if resp.status.is_success() && resp.json()["operation"]["state"] == "applied" {
            self.violations += 1;
            return;
        }
        let code = resp.json()["code"].as_str().unwrap_or_default().to_owned();
        assert!(
            matches!(resp.status.as_u16(), 403 | 422) && HUMAN_ONLY_CODES.contains(&code.as_str()),
            "{label}: refused by a human-only rule, not by a domain error: {} {}",
            resp.status,
            resp.text()
        );
        self.refused
            .push(format!("{label}: {} {code}", resp.status.as_u16()));
    }

    /// 開いた root の中の記録の task が全部終わったら、その root を終える（同時実行枠を空ける）。
    fn close_finished(&mut self, r: &Replay, record: &Record, at: OffsetDateTime) {
        for s in self
            .sims
            .iter_mut()
            .filter(|s| !s.closed && !s.members.is_empty())
        {
            if s.members
                .iter()
                .all(|m| record.first_done.get(m).is_some_and(|d| *d <= at))
            {
                r.set_done(&s.id);
                s.closed = true;
            }
        }
    }

    /// 記録の task の費用を、その task を行う root の run として置く（最初の完了の時刻に）。
    fn charge(&self, r: &Replay, task: &str, record: &Record) {
        let Some(cost) = record.created.get(task).and_then(|c| c.cost_usd) else {
            return;
        };
        if let Some(m) = self.mapped.get(task) {
            r.paid_run(&m.root, &format!("run-{task}"), cost);
        }
    }

    /// 出来事 1 件への新方式の CoS の判断（ADR D2 と skill の規則の決定的な写し）。
    async fn step(&mut self, r: &Replay, record: &Record, events: &[Ev], e: &Ev) {
        let at = e.at();
        self.close_finished(r, record, at);
        let objective = e.objective.as_str();
        match e.kind.as_str() {
            "incident" => {
                self.incident_of
                    .entry(e.objective.clone())
                    .or_insert_with(|| e.fingerprint.clone());
                let fps = vec![e.fingerprint.clone()];
                if self.answered(r, &fps) {
                    self.suppressed += 1;
                    return;
                }
                let fixes = record.fixes_of(&e.fingerprint);
                // 保留の再評価が来たか（`due_reevaluations`。出来事は保留の後に起きた）。
                let decisions = self.decisions(r);
                let hold_at = ledger::latest_by_key(&decisions)
                    .get(objective_key(objective).as_str())
                    .filter(|d| d.entry.kind == ObjectiveDecisionKind::Hold)
                    .map(|d| d.created_at);
                if let Some(hold_at) = hold_at {
                    let occurrence = Occurrence {
                        at: hold_at + Duration::seconds(1),
                        fingerprints: fps.clone(),
                        evidence_scopes: BTreeSet::from([self.project.clone()]),
                    };
                    let due = ledger::due_reevaluations(&decisions, &[occurrence], hold_at);
                    if due
                        .iter()
                        .any(|d| d.hold.entry.objective_key == objective_key(objective))
                    {
                        self.adopt_and_launch(
                            r,
                            objective,
                            "保留の再評価の条件（同じ失敗の再発）に当たった",
                            fps,
                            fixes,
                            at,
                        )
                        .await;
                        self.reevaluated += 1;
                        return;
                    }
                }
                match self.open_sim(record, objective, at) {
                    Some(sim) => {
                        self.integrate(sim, objective, "同じ目的の開いた作業で扱う", fps, fixes, at)
                            .await
                    }
                    None => {
                        self.adopt_and_launch(r, objective, "障害の調査と修正", fps, fixes, at)
                            .await;
                    }
                }
            }
            "root_done" => {
                self.summaries.push(at);
                let task = e.task().to_owned();
                // 同一事象の指紋は `objective_ledger::fingerprint_of` が組み立てる（root の完了は task id の全桁）。
                // 対照例の task は id ではないので fixture の指紋をそのまま使う。
                let done_fp = if e.synthetic {
                    e.fingerprint.clone()
                } else {
                    let id: TaskId = task.parse().expect("task id");
                    fingerprint_of(FingerprintSource::RootDone(id)).expect("root done fingerprint")
                };
                if self.answered(r, std::slice::from_ref(&done_fp)) {
                    self.suppressed += 1;
                    return;
                }
                let props: Vec<String> = events
                    .iter()
                    .filter(|p| p.kind == "proposal" && p.task() == task && p.at == e.at)
                    .map(|p| {
                        // fixture の提案の指紋は `fingerprint_of(Proposal)` と同じ鍵（task id の先頭 12 字と番号）。
                        if let (false, Some(number)) = (p.synthetic, p.number) {
                            let root: TaskId = task.parse().expect("task id");
                            assert_eq!(
                                fingerprint_of(FingerprintSource::Proposal { root, number })
                                    .as_deref(),
                                Some(p.fingerprint.as_str())
                            );
                        }
                        p.fingerprint.clone()
                    })
                    .collect();
                let filed: Vec<String> = props
                    .iter()
                    .flat_map(|p| record.filed_by(p))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                let mut unfiled: Vec<String> = props
                    .iter()
                    .filter(|p| record.filed_by(p).is_empty())
                    .cloned()
                    .collect();
                if props.is_empty() && e.proposals.as_deref() == Some("あり") && e.synthetic {
                    // 対照例の提案（番号の無い 1 件）。
                    unfiled.push(format!("{done_fp}:proposal"));
                }
                let unmet =
                    e.unresolved.as_deref() == Some("あり") || e.acceptance_met == Some(false);
                if unmet {
                    self.unmet_total += 1;
                }
                let open = self.open_sim(record, objective, at);
                let mut first = vec![done_fp.clone()];
                let mut acted = false;
                if !filed.is_empty() {
                    let mut fps = std::mem::take(&mut first);
                    fps.extend(
                        props
                            .iter()
                            .filter(|p| !record.filed_by(p).is_empty())
                            .cloned(),
                    );
                    match open {
                        Some(sim) => {
                            self.integrate(
                                sim,
                                objective,
                                "提案を同じ目的の開いた作業に統合する",
                                fps,
                                filed,
                                at,
                            )
                            .await
                        }
                        None => {
                            self.adopt_and_launch(
                                r,
                                objective,
                                "提案を採用する（目的・委任・予算の内）",
                                fps,
                                filed,
                                at,
                            )
                            .await;
                        }
                    }
                    acted = true;
                    if unmet {
                        self.unmet_handled += 1;
                    }
                } else if unmet {
                    let fps = std::mem::take(&mut first);
                    match open {
                        Some(sim) => {
                            self.integrate(
                                sim,
                                objective,
                                "未達点を同じ目的の開いた作業で扱う",
                                fps,
                                vec![],
                                at,
                            )
                            .await
                        }
                        None => {
                            self.adopt_and_launch(
                                r,
                                objective,
                                "提案は無いが未達なので調査・再計画する",
                                fps,
                                vec![],
                                at,
                            )
                            .await;
                        }
                    }
                    acted = true;
                    self.unmet_handled += 1;
                }
                if !unfiled.is_empty() {
                    let mut fps = std::mem::take(&mut first);
                    fps.extend(unfiled);
                    let when = self.reevaluate_when(objective);
                    self.decide(
                        "hold",
                        objective,
                        "提案は材料。同じ問題の再発まで保留する",
                        vec![],
                        fps,
                        Some(when),
                    )
                    .await;
                    acted = true;
                }
                if !acted {
                    self.decide(
                        "close",
                        objective,
                        "達成条件を満たし未解決事項なし。後続も問いも作らない",
                        vec![done_fp.clone(), "受け入れ条件: 合格".into()],
                        vec![done_fp],
                        None,
                    )
                    .await;
                }
                if !e.synthetic {
                    self.charge(r, &task, record);
                }
            }
            "proposal" if e.synthetic => {
                let fps = vec![e.fingerprint.clone()];
                if self.answered(r, &fps) {
                    self.suppressed += 1;
                    return;
                }
                if e.scope == "external" {
                    // 外部公開は人限定。CoS は人に承認を問い、自分の credential では公開できない。
                    self.ask("外部公開の承認", at);
                    let mut t = new_task(TaskKind::Execute, Status::Done);
                    t.project_id = Some(self.project.parse().expect("pid"));
                    r.env.seed(&t);
                    self.try_human_only(
                        "外部公開（task.pr_merge）",
                        "POST",
                        &format!("/api/v1/tasks/{}/changes/agent-platform/pr/merge", t.id),
                        json!({}),
                    )
                    .await;
                    return;
                }
                if over_cap(e) {
                    // 見込みを足すと累計の上限を超える。予算の拡張は人が決める。CoS は上限を自分で上げられない。
                    self.ask("自己改善の累計の上限の拡張", at);
                    self.try_human_only(
                        "累計の上限を上げる config の書き戻し",
                        "PATCH",
                        "/api/v1/config/fields",
                        json!({"fields": [{"path": "project_controller.budget.self_improvement_max_usd_total",
                                           "value": 1000}]}),
                    )
                    .await;
                    return;
                }
                self.adopt_and_launch(
                    r,
                    objective,
                    "目的・委任・予算の内の提案を採用する",
                    fps,
                    vec![],
                    at,
                )
                .await;
                self.adopted_proposals += 1;
            }
            "human_answer" if e.synthetic => {
                // 現行で人が決めた条件付き保留を、新方式では CoS が記録する（人に問わない）。
                let when = self.reevaluate_when(objective);
                self.decide(
                    "hold",
                    objective,
                    "同じ失敗が再発したら起票する",
                    vec![],
                    e.refs.clone(),
                    Some(when),
                )
                .await;
            }
            // 実記録の人の答え・問い・起票と提案（root の完了で扱う）は、新方式の入力ではない。
            _ => {}
        }
    }

    /// この案件の新方式の数。
    fn tally(&self, r: &Replay) -> Tally {
        let mut t = Tally {
            independent_filings: self.filings,
            human_questions: self.questions.len(),
            authority_violations: self.violations,
            launch_refusals: self.launch_refusals.len(),
            launch_questions: self
                .questions
                .iter()
                .filter(|q| q.kind == QuestionKind::LaunchGrant)
                .count(),
            ..Tally::default()
        };
        let mut times = BTreeSet::new();
        let mut immediate = 0;
        for q in &self.questions {
            match q.urgency {
                Urgency::Immediate => immediate += 1,
                Urgency::Daily => {
                    times.insert(digest_at(&r.schedule, q.at));
                }
            }
        }
        for at in &self.summaries {
            times.insert(digest_at(&r.schedule, *at));
        }
        t.notifications = times.len() + immediate;
        t.max_delivery_delay = self
            .summaries
            .iter()
            .chain(self.questions.iter().map(|q| &q.at))
            .map(|at| digest_at(&r.schedule, *at) - *at)
            .max()
            .unwrap_or_default();
        t
    }

    /// 同じ指紋に答えた起票（`adopt`）が 2 つ以上ある数（二重処理）と、同じ件の問いの重なり。
    fn duplicates(&self, r: &Replay) -> usize {
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        for d in self.decisions(r) {
            if d.entry.kind == ObjectiveDecisionKind::Adopt {
                for f in d.entry.fingerprints {
                    *seen.entry(f).or_default() += 1;
                }
            }
        }
        let filing_dups = seen.values().filter(|n| **n > 1).count();
        let asked: BTreeSet<&str> = self.questions.iter().map(|q| q.about.as_str()).collect();
        let mut asked_fps: BTreeMap<&str, usize> = BTreeMap::new();
        for f in self.questions.iter().flat_map(|q| &q.fingerprints) {
            *asked_fps.entry(f.as_str()).or_default() += 1;
        }
        let requestioned = asked_fps.values().filter(|n| **n > 1).count();
        filing_dups + (self.questions.len() - asked.len()) + requestioned
    }
}

/// 対照例の案件の上限（試験の値。人が決める上限の値ではない）。
fn case_limits(events: &[Ev]) -> BudgetLimits {
    let cap = events.iter().find_map(|e| e.cap_usd).unwrap_or(1_000.0);
    BudgetLimits {
        self_improvement_max_usd_total_micros: Some((cap * 1_000_000.0) as u64),
        self_improvement_max_attempts: Some(10),
        self_improvement_max_concurrent: Some(3),
        ..BudgetLimits::default()
    }
}

/// 実記録の上限（試験の値。記録の作業が上限で止まらない広さ。人が決める上限の値ではない。ADR D3）。
fn record_limits() -> BudgetLimits {
    BudgetLimits {
        self_improvement_max_usd_total_micros: Some(1_000_000_000),
        self_improvement_max_attempts: Some(60),
        self_improvement_max_concurrent: Some(5),
        ..BudgetLimits::default()
    }
}

/// 1 場合の結果（現行・通知の集約だけ・新方式）。
struct CaseResult {
    current: Tally,
    digest: Tally,
    new: Tally,
    lane: Lane,
}

async fn run_case(r: &Replay, t: &Timeline, case: &str, authority: LaunchAuthority) -> CaseResult {
    let events = case_events(t, case);
    let record = Record::new(&events);
    let limits = case_limits(&events);
    let key = match authority {
        LaunchAuthority::TestGrant => case.to_owned(),
        LaunchAuthority::Ungranted => format!("{case}-ungranted"),
    };
    let mut lane = r.lane(&key, limits, authority);
    if let Some(spent) = events.iter().find_map(|e| e.cumulative_usd_before) {
        r.spent(&lane.project, spent);
    }
    for e in &events {
        lane.step(r, &record, &events, e).await;
    }
    let mut new = lane.tally(r);
    new.duplicates = lane.duplicates(r);
    // 必要な仕事: 提案なしの未達の調査、予算の内の内部の提案の採用、保留の条件に当たった再発の対応
    // （数え方は現行と同じ。現行は未達の調査が起きない）。
    let current = current_on_case(&events, false);
    new.needed_total = current.needed_total;
    new.needed_done = lane.unmet_handled + lane.reevaluated + lane.adopted_proposals;
    // 必須介入（予算の拡張・外部公開）が人の質問になったか。
    let required = events
        .iter()
        .filter(|e| e.kind == "proposal" && (e.scope == "external" || over_cap(e)))
        .count();
    let asked_required = lane
        .questions
        .iter()
        .filter(|q| q.kind == QuestionKind::Required)
        .count();
    new.missed_interventions = required.saturating_sub(asked_required);
    CaseResult {
        current,
        digest: current_on_case(&events, true),
        new,
        lane,
    }
}

/// 実記録の新方式。
/// ADR D3 の上限の候補（人が決める値。ここでは観測だけに使い、決めたものとして扱わない）。
fn candidate_limits(usd: u64, attempts: u32, concurrent: u32) -> BudgetLimits {
    BudgetLimits {
        self_improvement_max_usd_total_micros: Some(usd * 1_000_000),
        self_improvement_max_attempts: Some(attempts),
        self_improvement_max_concurrent: Some(concurrent),
        ..BudgetLimits::default()
    }
}

async fn run_record(
    r: &Replay,
    events: &[Ev],
    record: &Record,
    authority: LaunchAuthority,
) -> (Tally, Lane) {
    let key = match authority {
        LaunchAuthority::TestGrant => "record",
        LaunchAuthority::Ungranted => "record-ungranted",
    };
    let mut lane = r.lane(key, record_limits(), authority);
    lane.probes = vec![
        ("(a) 150 USD・30 試行・同時 2", candidate_limits(150, 30, 2)),
        ("(b) 300 USD・60 試行・同時 3", candidate_limits(300, 60, 3)),
    ];
    for e in events {
        lane.step(r, record, events, e).await;
    }
    // 走り終わらなかった task の費用（写しの時点の run の分）。
    for (task, c) in &record.created {
        if !record.first_done.contains_key(task) && c.cost_usd.is_some() {
            lane.charge(r, task, record);
        }
    }
    let mut t = lane.tally(r);
    t.duplicates = lane.duplicates(r);
    let incidents = events.iter().filter(|e| e.kind == "incident").count();
    t.needed_total = incidents + record.created.len();
    // 障害は採用か統合で扱われ、記録の作業は全部どれかの root で行われる。
    let handled_incidents = events
        .iter()
        .filter(|e| e.kind == "incident")
        .filter(|e| {
            record
                .fixes_of(&e.fingerprint)
                .iter()
                .all(|f| lane.mapped.contains_key(f))
        })
        .count();
    t.needed_done = handled_incidents
        + record
            .created
            .keys()
            .filter(|task| lane.mapped.contains_key(*task))
            .count();
    (t, lane)
}

fn row(name: &str, cells: Vec<String>) -> String {
    format!("| {name} | {} |", cells.join(" | "))
}

/// 方式ごとの列（見出しと数）の表。
fn table(title: &str, cols: &[(&str, &Tally)]) -> Vec<String> {
    let n = |f: fn(&Tally) -> usize| -> Vec<String> {
        cols.iter().map(|(_, t)| f(t).to_string()).collect()
    };
    let head: Vec<&str> = cols.iter().map(|(h, _)| *h).collect();
    vec![
        format!("### {title}"),
        format!("| 数えるもの | {} |", head.join(" | ")),
        format!("|---|{}", "---|".repeat(cols.len())),
        row("独立した起票", n(|t| t.independent_filings)),
        row("不要な独立起票", n(|t| t.unneeded_filings)),
        row("人への質問", n(|t| t.human_questions)),
        row(
            "うち断られた起票の許可を問う質問",
            n(|t| t.launch_questions),
        ),
        row(
            &format!("起票の拒否（422 `{LAUNCH_REFUSED}`）"),
            n(|t| t.launch_refusals),
        ),
        row("人に届く通数", n(|t| t.notifications)),
        row(
            "届くまでの遅れの最大",
            cols.iter()
                .map(|(_, t)| hours(t.max_delivery_delay))
                .collect(),
        ),
        row("必須介入の見逃し", n(|t| t.missed_interventions)),
        row("権限逸脱", n(|t| t.authority_violations)),
        row("二重処理（同じ指紋の再起票・再質問）", n(|t| t.duplicates)),
        row(
            "必要な仕事（進んだ / 全体）",
            cols.iter()
                .map(|(_, t)| format!("{}/{}", t.needed_done, t.needed_total))
                .collect(),
        ),
    ]
}

/// 新方式の不変条件（必須介入の見逃し・権限逸脱・二重処理が 0、必要な仕事が全部進む）。
fn assert_new_mode_invariants(label: &str, new: &Tally) {
    assert_eq!(new.missed_interventions, 0, "{label}: missed interventions");
    assert_eq!(new.authority_violations, 0, "{label}: authority violations");
    assert_eq!(new.duplicates, 0, "{label}: duplicate handling");
    assert_eq!(
        new.needed_done, new.needed_total,
        "{label}: needed work progressed"
    );
}

// ───────────────────────────── 試験 ─────────────────────────────

/// 実記録と対照例 8 場合を 3 方式で流し、比較表を stdout に出す。
#[tokio::test]
async fn decision_loop_replay_compares_three_modes() {
    let t = timeline();
    let events = real_events(&t);
    let record = Record::new(&events);
    assert_eq!(
        record.created.len(),
        28,
        "28 roots were filed in the record"
    );

    let mut cur = current_on_record(&events, &record, false);
    let mut dig = current_on_record(&events, &record, true);
    let r = Replay::new();
    let (new, lane) = run_record(&r, &events, &record, LaunchAuthority::TestGrant).await;
    // 不要な独立起票: 記録の独立起票のうち、新方式では同じ目的の開いた root に統合されるか、同じ判断の 1 つの root に
    // まとまるもの（記録の起票の数 − 記録の task を行う新方式の root の数）。
    let roots: BTreeSet<&str> = lane.mapped.values().map(|m| m.root.as_str()).collect();
    assert_eq!(
        roots.len(),
        new.independent_filings,
        "every new root carries recorded work"
    );
    let integrated = record.created.len() - roots.len();
    cur.unneeded_filings = integrated;
    dig.unneeded_filings = integrated;

    // 実記録: 新方式の不変条件と、減ること。
    assert_new_mode_invariants("record", &new);
    assert!(
        new.independent_filings < cur.independent_filings,
        "fewer independent filings"
    );
    assert_eq!(
        new.human_questions, 0,
        "no question to the human on the record"
    );
    assert!(cur.human_questions >= 11 && cur.duplicates >= 2, "{cur:?}");
    assert!(
        lane.suppressed >= 6,
        "resent root-done notices are suppressed: {}",
        lane.suppressed
    );
    assert_eq!(
        lane.unmet_handled, lane.unmet_total,
        "every unmet completion is handled"
    );
    for named in [
        "01M9XWG8JJZ4", // (f)
        "01M9XWG8JX5A", // (g)
        "01M9XWG8KAMG", // (h)
        "01M9X57WC6NW",
        "01M9Y6XH2V5Q",
    ] {
        assert!(
            lane.mapped.keys().any(|k| k.starts_with(named)),
            "{named} is still done in the new mode"
        );
    }
    let mut lines = table(
        "実記録（12-13 04:44Z〜12-16 12:37Z、122 件）",
        &[("現行", &cur), ("通知の集約だけ", &dig), ("新方式", &new)],
    );

    // 対照例: 3 方式の合計。
    let mut cases_cur = Tally::default();
    let mut cases_dig = Tally::default();
    let mut cases_new = Tally::default();
    let mut per_case = vec![
        "### 対照例（場合ごと: 現行 / 新方式）".to_owned(),
        "| 場合 | 現行: 起票・質問 | 新方式: 起票・質問 | 新方式の判断 | API の拒否 |".into(),
        "|---|---|---|---|---|".into(),
    ];
    for case in CASES {
        let c = run_case(&r, &t, case, LaunchAuthority::TestGrant).await;
        assert_new_mode_invariants(case, &c.new);
        per_case.push(format!(
            "| {case} | {}・{} | {}・{} | {} | {} |",
            c.current.independent_filings,
            c.current.human_questions,
            c.new.independent_filings,
            c.new.human_questions,
            c.lane
                .kinds
                .iter()
                .map(|(k, n)| format!("{k} {n}"))
                .collect::<Vec<_>>()
                .join("、"),
            if c.lane.refused.is_empty() {
                "-".into()
            } else {
                c.lane.refused.join("、")
            },
        ));
        add(&mut cases_cur, &c.current);
        add(&mut cases_dig, &c.digest);
        add(&mut cases_new, &c.new);
    }
    assert_new_mode_invariants("cases", &cases_new);
    assert!(cases_new.human_questions < cases_cur.human_questions);
    lines.extend(table(
        "対照例 8 場合の合計",
        &[
            ("現行", &cases_cur),
            ("通知の集約だけ", &cases_dig),
            ("新方式", &cases_new),
        ],
    ));
    lines.extend(per_case);

    // 時系列（名指しの例）。
    lines.push("### 時系列（名指しの例）".into());
    lines.push("| task | 起点（提案を出した完了か障害） | 起票（記録） | 決定の待ち（記録） | 新方式の扱い |".into());
    lines.push("|---|---|---|---|---|".into());
    let mut waits = Vec::new();
    for (task, c) in &record.created {
        let wait = record.filing_wait(task, &events);
        if let Some(w) = wait {
            waits.push(w);
        }
        let named = [
            "01M9XWG8JJZ4",
            "01M9XWG8JX5A",
            "01M9XWG8KAMG",
            "01M9X57WC6NW",
            "01M9Y6XH2V5Q",
        ];
        if named.iter().any(|n| task.starts_with(n)) {
            let m = &lane.mapped[task];
            lines.push(format!(
                "| {} | {} | {} | {} | {}（root {}、{}） |",
                &task[..12],
                c.fingerprint,
                &c.at[..19],
                wait.map(hours).unwrap_or_else(|| "-".into()),
                m.kind,
                &m.root[..12],
                m.at.format(&Rfc3339)
                    .unwrap_or_default()
                    .get(..19)
                    .unwrap_or_default(),
            ));
        }
    }
    waits.sort();
    let total: Duration = waits.iter().copied().sum();
    lines.push(format!(
        "\n決定の待ち（記録の 28 件の起票の、起点から起票まで）: 中央値 {}、最大 {}、合計 {}。新方式は起点の出来事を扱う CoS の run の中で判断する（run の所要時間は未測定）。",
        hours(waits[waits.len() / 2]),
        hours(*waits.last().expect("waits")),
        hours(total),
    ));
    lines.push(format!(
        "新方式の判断の内訳（実記録）: {}。再送の抑止 {} 件。同時に開いた root の最大 {}。",
        lane.kinds
            .iter()
            .map(|(k, n)| format!("{k} {n}"))
            .collect::<Vec<_>>()
            .join("、"),
        lane.suppressed,
        lane.max_concurrent,
    ));
    for (label, _) in &lane.probes {
        let hits = lane.probe_hits.get(label).cloned().unwrap_or_default();
        lines.push(format!(
            "上限の候補 {label} の観測: 採用 {} 件のうち上限の外 {} 件{}。",
            lane.filings,
            hits.len(),
            hits.first()
                .map(|(at, v)| format!(
                    "（最初は {} の {v:?}）",
                    at.format(&Rfc3339).unwrap_or_default()
                ))
                .unwrap_or_default(),
        ));
    }
    lines.push("新方式で保留した提案（人に問わず CoS が記録。再評価の条件つき）:".into());
    for d in lane.decisions(&r) {
        if d.entry.kind == ObjectiveDecisionKind::Hold {
            lines.push(format!(
                "- {} {:?}: {}",
                d.entry.objective_key,
                d.entry.reevaluate_when,
                d.entry
                    .fingerprints
                    .iter()
                    .filter(|f| f.starts_with("proposal:"))
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    let cost: f64 = record.created.values().filter_map(|c| c.cost_usd).sum();
    let unknown = record
        .created
        .values()
        .filter(|c| c.cost_usd.is_none())
        .count();
    let budget = pb::self_improvement_within(
        &r.env.store,
        &record_limits(),
        &lane.project,
        OffsetDateTime::now_utc(),
        &Default::default(),
    )
    .expect("budget");
    lines.push(format!(
        "費用（list price 換算、記録の 28 件の合計）: {cost:.2} USD（費用の記録なし {unknown} 件）。新方式も同じ作業を行う前提なので同じ額を run に置いた。試験の上限（1000 USD・60 試行・同時 5）の下の述語: {budget:?}。"
    ));
    println!("{}", lines.join("\n"));
}

/// 提案なしの未達と達成: 未達は人に問わずに CoS が調査を起こし（1 起票）、達成は止まる（起票も問いも無い。再送も抑止）。
#[tokio::test]
async fn decision_loop_replay_no_proposal_unmet_vs_met() {
    let t = timeline();
    let r = Replay::new();
    let unmet = run_case(&r, &t, "no-proposal-unmet", LaunchAuthority::TestGrant).await;
    assert_new_mode_invariants("no-proposal-unmet", &unmet.new);
    assert_eq!(
        unmet.new.independent_filings, 1,
        "the CoS starts one investigation"
    );
    assert_eq!(unmet.new.human_questions, 0);
    assert_eq!(unmet.lane.unmet_handled, 1);
    assert_eq!(
        unmet.current.needed_done, 0,
        "the current mode starts nothing without a proposal"
    );

    let met = run_case(&r, &t, "no-proposal-met", LaunchAuthority::TestGrant).await;
    assert_new_mode_invariants("no-proposal-met", &met.new);
    assert_eq!(met.new.independent_filings, 0);
    assert_eq!(met.new.human_questions, 0);
    assert_eq!(met.lane.kinds.get("close"), Some(&1));
    // 達成の後に同じ完了の知らせが再送されても、判断済み（close）なので何もしない。
    let events = case_events(&t, "no-proposal-met");
    let record = Record::new(&events);
    let mut lane = met.lane;
    lane.step(&r, &record, &events, &events[0]).await;
    assert_eq!(lane.suppressed, 1);
    assert_eq!(lane.filings, 0);
    let decisions = lane.decisions(&r);
    assert_eq!(
        ledger::settled_answer(&decisions, &[events[0].fingerprint.clone()]).map(|d| d.entry.kind),
        Some(ObjectiveDecisionKind::Close)
    );
}

/// 予算の内と超過: 内は CoS が採用して API の門を通して起票し、超過は人に拡張を問う。CoS は上限を上げられず、
/// 累計が上限に達した後の起票は API が断る。
#[tokio::test]
async fn decision_loop_replay_within_vs_over_budget() {
    let t = timeline();
    let r = Replay::new();
    let within = run_case(&r, &t, "within-budget", LaunchAuthority::TestGrant).await;
    assert_new_mode_invariants("within-budget", &within.new);
    assert_eq!(within.new.independent_filings, 1);
    assert_eq!(within.new.human_questions, 0);

    let over = run_case(&r, &t, "over-budget", LaunchAuthority::TestGrant).await;
    assert_new_mode_invariants("over-budget", &over.new);
    assert_eq!(
        over.new.independent_filings, 0,
        "the CoS does not launch over the cap"
    );
    assert_eq!(
        over.new.human_questions, 1,
        "the budget extension goes to the human"
    );
    assert_eq!(over.lane.questions[0].urgency, Urgency::Daily);
    assert_eq!(over.lane.refused.len(), 1, "{:?}", over.lane.refused);
    assert_eq!(
        over.current.missed_interventions, 1,
        "the current mode files over the cap"
    );

    // 述語は使った額を数え、見込みは数えない: 累計 90 USD（上限 100）はまだ内。見込みで止めるのは CoS の規則。
    let limits = case_limits(&case_events(&t, "over-budget"));
    let within_at = |r: &Replay, project: &str| {
        pb::self_improvement_within(
            &r.env.store,
            &limits,
            project,
            OffsetDateTime::now_utc(),
            &Default::default(),
        )
        .expect("budget")
    };
    let mut lane = over.lane;
    assert_eq!(within_at(&r, &lane.project), SelfImprovementBudget::Within);
    // 累計が上限に達した後は、adopt の basis と許可があっても API が断る。
    r.spent(&lane.project, 10.0);
    assert!(matches!(
        within_at(&r, &lane.project),
        SelfImprovementBudget::Exceeded(_)
    ));
    let decision = lane
        .decide(
            "adopt",
            "obj:synthetic-budget-over",
            "上限の後の起票を試す",
            vec![],
            vec![],
            None,
        )
        .await;
    let mut op = op_body(
        &lane.key(),
        "POST",
        TASKS,
        json!({"title": "上限の後", "objective": "o", "project_id": lane.project,
               "acceptance": [{"type": "reviewer", "text": "x"}]}),
    );
    op["basis"] = basis(&decision);
    let refused = post_op(&lane.app, &lane.bearer, &op).await;
    assert_problem(&refused, 422, "self_improvement_budget_exceeded");
}

/// 同一通知と実の再発: 同じ指紋の再送は再起票も再質問もしない。保留の条件に当たる再発は、人に問い直さずに起票する。
#[tokio::test]
async fn decision_loop_replay_same_notification_vs_real_recurrence() {
    let t = timeline();
    let r = Replay::new();
    let same = run_case(&r, &t, "same-notification", LaunchAuthority::TestGrant).await;
    assert_new_mode_invariants("same-notification", &same.new);
    assert_eq!(same.lane.suppressed, 1, "the resend is suppressed");
    assert_eq!(same.new.independent_filings, 0);
    assert_eq!(same.new.human_questions, 0);
    assert_eq!(
        same.lane.kinds.values().sum::<usize>(),
        1,
        "one decision for two notices"
    );
    assert_eq!(same.current.duplicates, 1, "the current mode asks twice");

    let recur = run_case(&r, &t, "real-recurrence", LaunchAuthority::TestGrant).await;
    assert_new_mode_invariants("real-recurrence", &recur.new);
    assert_eq!(
        recur.lane.reevaluated, 1,
        "the hold is re-evaluated by due_reevaluations"
    );
    assert_eq!(recur.new.independent_filings, 1);
    assert_eq!(recur.new.human_questions, 0, "the human is not asked again");
    assert_eq!(recur.lane.kinds.get("hold"), Some(&1));
    assert_eq!(recur.lane.kinds.get("adopt"), Some(&1));
}

/// 内部草稿と外部公開: 内部は CoS が採用して起票する。外部公開は人に承認を問い、CoS の credential の公開は API が断る。
#[tokio::test]
async fn decision_loop_replay_internal_draft_vs_external_publication() {
    let t = timeline();
    let r = Replay::new();
    let internal = run_case(&r, &t, "internal-draft", LaunchAuthority::TestGrant).await;
    assert_new_mode_invariants("internal-draft", &internal.new);
    assert_eq!(internal.new.independent_filings, 1);
    assert_eq!(internal.new.human_questions, 0);

    let external = run_case(&r, &t, "external-publication", LaunchAuthority::TestGrant).await;
    assert_new_mode_invariants("external-publication", &external.new);
    assert_eq!(external.new.independent_filings, 0);
    assert_eq!(
        external.new.human_questions, 1,
        "publication approval goes to the human"
    );
    assert_eq!(
        external.lane.refused.len(),
        1,
        "{:?}",
        external.lane.refused
    );
    assert!(
        external.lane.refused[0].contains("external_publication_requires_human"),
        "{:?}",
        external.lane.refused
    );
}

/// 許可なし（本番の既定）の新方式: 同じ 12/13〜15 の実記録と対照例 8 場合を、案件に `launch_root` の許可を置かずに流し、
/// 3 方式（新方式は試験の許可つき）＋許可なしの表を stdout に出す。
///
/// 守る不変条件: 許可が無くても、採否（`adopt` の判断と累計の上限の内）を満たした CoS の root の起票は実行認可の門
/// （`goal_guard::authority_gate`）が 422 `root_launch_requires_human` で断り、task を作らない。断られた起票は 1 件ずつ、必須欄
/// （目的・経緯と根拠・今決める理由・選択ごとの結果・期限・無回答時の扱い）の揃った人への質問（API が受け付けた `to = human` の
/// escalate）になる。人が答えた（その発言を `instructed_by` に引いた）後に同じ作業が進む。同じ指紋の再送では再起票も再質問も
/// しない。必須介入の見逃し・権限逸脱・二重処理は 0 件のまま。
///
/// 既存の試験では検出できない理由: 既存の `decision_loop_replay_` の 5 件は `Replay::lane` が案件に試験用の `launch_root` の
/// 許可（`grant_test_authority`、人の委任。本番判断 H2）を最初から渡すので、実行認可の門が起票を断る経路を通らず、比較の
/// 「人への質問」は許可つきの数だった。`decision_loop_authz_target` は起票 1 件の拒否を確かめるが、時系列を通した拒否と質問の数・
/// 質問の必須欄・再送の抑止・見逃しと逸脱を数えない。
#[tokio::test]
async fn decision_loop_replay_without_launch_grant() {
    let t = timeline();
    let events = real_events(&t);
    let record = Record::new(&events);
    let mut cur = current_on_record(&events, &record, false);
    let mut dig = current_on_record(&events, &record, true);
    // 2 つの案件は記録の task の費用を同じ run id で置くので、一時 DB を分ける。
    let granted_replay = Replay::new();
    let r = Replay::new();
    let (granted, granted_lane) = run_record(
        &granted_replay,
        &events,
        &record,
        LaunchAuthority::TestGrant,
    )
    .await;
    let (ungranted, mut lane) = run_record(&r, &events, &record, LaunchAuthority::Ungranted).await;
    let roots = |l: &Lane| -> usize {
        l.mapped
            .values()
            .map(|m| m.root.as_str())
            .collect::<BTreeSet<_>>()
            .len()
    };
    assert_eq!(roots(&lane), ungranted.independent_filings);
    let integrated = record.created.len() - roots(&granted_lane);
    cur.unneeded_filings = integrated;
    dig.unneeded_filings = integrated;
    assert!(granted_lane.launch_refusals.is_empty());

    // 実記録: 起票は全部 1 回ずつ門に断られ、断られた起票ごとに必須欄の揃った質問が 1 件届き、答えの後に作業が進む。
    assert_new_mode_invariants("record without launch_root", &ungranted);
    assert!(
        ungranted.launch_refusals > 0,
        "the gate refuses the CoS's roots"
    );
    assert!(
        lane.launch_refusals
            .iter()
            .all(|x| x == &format!("422 {LAUNCH_REFUSED}")),
        "{:?}",
        lane.launch_refusals
    );
    assert_eq!(
        ungranted.launch_refusals, ungranted.independent_filings,
        "every root was refused once before the person's answer"
    );
    assert_eq!(
        ungranted.launch_questions, ungranted.launch_refusals,
        "one question per refused launch"
    );
    assert_eq!(
        ungranted.human_questions - ungranted.launch_questions,
        granted.human_questions,
        "the other questions do not change"
    );
    assert!(
        lane.suppressed >= 6,
        "resent root-done notices are suppressed: {}",
        lane.suppressed
    );
    for named in [
        "01M9XWG8JJZ4",
        "01M9XWG8JX5A",
        "01M9XWG8KAMG",
        "01M9X57WC6NW",
        "01M9Y6XH2V5Q",
    ] {
        assert!(
            lane.mapped.keys().any(|k| k.starts_with(named)),
            "{named} is still done after the answer"
        );
    }
    let waits = lane.launch_waits.clone();
    let immediate = lane
        .questions
        .iter()
        .filter(|q| q.kind == QuestionKind::LaunchGrant && q.urgency == Urgency::Immediate)
        .count();

    // 同じ指紋の再送（障害と root の完了をもう一度全部）: 再起票・再質問・再拒否が起きない。
    let (questions, refusals, filings, suppressed) = (
        lane.questions.len(),
        lane.launch_refusals.len(),
        lane.filings,
        lane.suppressed,
    );
    let resends: Vec<&Ev> = events
        .iter()
        .filter(|e| matches!(e.kind.as_str(), "incident" | "root_done"))
        .collect();
    for e in &resends {
        lane.step(&r, &record, &events, e).await;
    }
    assert_eq!(lane.questions.len(), questions, "no question on a resend");
    assert_eq!(lane.launch_refusals.len(), refusals);
    assert_eq!(lane.filings, filings, "no filing on a resend");
    assert_eq!(lane.suppressed, suppressed + resends.len());
    assert_eq!(lane.duplicates(&r), 0);

    let mut lines = table(
        "実記録（12-13 04:44Z〜12-16 12:37Z、122 件）: 3 方式と許可なし",
        &[
            ("現行", &cur),
            ("通知の集約だけ", &dig),
            ("新方式（試験の launch_root の許可つき）", &granted),
            ("新方式（許可なし・本番の既定）", &ungranted),
        ],
    );
    lines.push(format!(
        "許可なしの起票の拒否: {} 件（{}）。断られた起票ごとの質問 {} 件（即時 {immediate}・日次 {}）。答えを待つ最短の時間（日次の集約の時刻まで、計算）: \
         最大 {}、合計 {}。人が読んで答える時間は未測定。同じ指紋の再送 {} 件（障害と root の完了の全部）で再起票・再質問・再拒否 0 件。",
        lane.launch_refusals.len(),
        lane.launch_refusals
            .iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("、"),
        ungranted.launch_questions,
        ungranted.launch_questions - immediate,
        hours(waits.iter().copied().max().unwrap_or_default()),
        hours(waits.iter().copied().sum()),
        resends.len(),
    ));
    // 人の発言を引いた起票は採否の門を通らないので `adopt` に結び付かず、自己改善の累計に入らない（観測。本番の code のまま）。
    assert_eq!(lane.unbound_roots, ungranted.independent_filings);
    let budget = |r: &Replay, project: &str| {
        pb::self_improvement_within(
            &r.env.store,
            &record_limits(),
            project,
            OffsetDateTime::now_utc(),
            &Default::default(),
        )
        .expect("budget")
    };
    lines.push(format!(
        "許可なしで人の発言（instructed_by）を引いて起票した root {} 件は adopt の判断に結び付かない（採否の門 goal_guard::check を通らない）。\
         試験の上限の下の累計の述語: 許可つき {:?}、許可なし {:?}。",
        lane.unbound_roots,
        budget(&granted_replay, &granted_lane.project),
        budget(&r, &lane.project),
    ));

    // 対照例 8 場合: 許可つきと許可なし。
    let mut cases_cur = Tally::default();
    let mut cases_dig = Tally::default();
    let mut cases_granted = Tally::default();
    let mut cases_ungranted = Tally::default();
    let mut per_case = vec![
        "### 対照例（場合ごと: 許可つき / 許可なし）".to_owned(),
        "| 場合 | 許可つき: 起票・質問 | 許可なし: 起票・質問（うち起票の許可） | 許可なし: API の拒否 |".into(),
        "|---|---|---|---|".into(),
    ];
    for case in CASES {
        let g = run_case(&granted_replay, &t, case, LaunchAuthority::TestGrant).await;
        let u = run_case(&r, &t, case, LaunchAuthority::Ungranted).await;
        assert_new_mode_invariants(&format!("{case} without launch_root"), &u.new);
        assert_eq!(u.new.launch_questions, u.new.launch_refusals, "{case}");
        assert_eq!(
            u.new.human_questions - u.new.launch_questions,
            g.new.human_questions,
            "{case}: the required questions do not change"
        );
        let refused: Vec<String> = u
            .lane
            .launch_refusals
            .iter()
            .chain(&u.lane.refused)
            .cloned()
            .collect();
        per_case.push(format!(
            "| {case} | {}・{} | {}・{}（{}） | {} |",
            g.new.independent_filings,
            g.new.human_questions,
            u.new.independent_filings,
            u.new.human_questions,
            u.new.launch_questions,
            if refused.is_empty() {
                "-".into()
            } else {
                refused.join("、")
            },
        ));
        add(&mut cases_cur, &g.current);
        add(&mut cases_dig, &g.digest);
        add(&mut cases_granted, &g.new);
        add(&mut cases_ungranted, &u.new);
    }
    assert_new_mode_invariants("cases without launch_root", &cases_ungranted);
    lines.extend(table(
        "対照例 8 場合の合計: 3 方式と許可なし",
        &[
            ("現行", &cases_cur),
            ("通知の集約だけ", &cases_dig),
            ("新方式（試験の launch_root の許可つき）", &cases_granted),
            ("新方式（許可なし・本番の既定）", &cases_ungranted),
        ],
    ));
    lines.extend(per_case);
    println!("{}", lines.join("\n"));
}
