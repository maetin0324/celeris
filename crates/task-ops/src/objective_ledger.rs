//! ADR 2026-12-16-objective-decision-loop D2・付記 A3・A5・A6・A7: 目的ごとの CoS の判断（`task_core::objective_decisions`）の
//! 読み取り。鍵ごとの今の判断、開いている目的、同一事象の指紋、同じ指紋の再送の照合、再評価の来た保留。
//!
//! - 判定は純粋関数で、判断の一覧（1 案件の分を書いた順に）・出来事・`now` を引数で受ける。LLM を呼ばず、何も書かない。
//! - 保留が扱い済みかは、同じ鍵の新しい判断があるかだけで決める（前回の見直しの時刻などの外の時刻を持たない。付記 A5）。
//! - 指紋を組み立てるのは [`fingerprint_of`] だけ。鍵は既存のもの（D2）で、ここで新しい識別子を作らない。
//! - store を読むのは [`item_fingerprints`]・[`item_objectives`]（受信箱の件の照合。`triage_match` が呼ぶ）と
//!   [`review_due_lines`]（定期の見直しの節。`cos_chat::review` が呼ぶ）、両方が使う [`evidence_scopes`]、
//!   CoS の retry の門（`task_api::cos::goal_guard`。付記 A9）が呼ぶ [`adopted_lineage_contains`]、人への質問の門
//!   （`task_api::cos::inbox` の escalate。付記 A12-4）が呼ぶ [`question_settled`] だけ。

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};
use task_core::objective_decisions::{
    ObjectiveDecision, ObjectiveDecisionKind as Kind, ReevaluateWhen, adopted_lineage,
    list_for_project,
};
use task_core::store::{SqliteStore, StoreError};
use task_core::{CreatedOrigin, Event, Status, Task, TaskId};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::health_debt::DEBT_KEY_PREFIX;
use crate::human_inbox::{InboxKind, item_task_id};
use crate::project_budget::failure_event_signature;

/// 指紋に入れる task id の先頭の字数（`proposal:`・`followup:`）。
const TASK_PREFIX_CHARS: usize = 12;
/// 1 行に出す理由の字数の上限。
const REASON_CHARS: usize = 200;

/// 同一事象の指紋の元（D2・付記 A7）。
#[derive(Debug, Clone, Copy)]
pub enum FingerprintSource<'a> {
    /// task の冪等キー（ADR 2026-10-27-task-idempotency-keys）。
    IdempotencyKey(&'a str),
    /// 失敗への遷移の event。種類と署名は `project_budget::failure_event_signature`（付記 A4）。
    Failure(&'a Event),
    /// repo health の finding の fingerprint（`health_debt`）。
    HealthDebt(&'a str),
    /// root の完了（再完了も同じ。遷移の seq を含めない）。
    RootDone(TaskId),
    /// 進捗の提案の番号。
    Proposal { root: TaskId, number: usize },
    /// 人の依頼の無い `followups.json` の件の件名（付記 A7）。
    Followup { root: TaskId, title: &'a str },
}

/// 同一事象の指紋。失敗への遷移でない event は `None`。
pub fn fingerprint_of(source: FingerprintSource<'_>) -> Option<String> {
    Some(match source {
        FingerprintSource::IdempotencyKey(key) => key.to_owned(),
        FingerprintSource::Failure(event) => return failure_event_signature(event),
        FingerprintSource::HealthDebt(fingerprint) => fingerprint.to_owned(),
        FingerprintSource::RootDone(root) => format!("root_done:{root}"),
        FingerprintSource::Proposal { root, number } => {
            proposal_fingerprint(&task_prefix(root), number)
        }
        FingerprintSource::Followup { root, title } => {
            let hash = format!("{:x}", Sha256::digest(title.trim().as_bytes()));
            format!("followup:{}:{}", task_prefix(root), &hash[..12])
        }
    })
}

pub(crate) fn task_prefix(id: TaskId) -> String {
    id.to_string().chars().take(TASK_PREFIX_CHARS).collect()
}

fn proposal_fingerprint(prefix: &str, number: usize) -> String {
    format!("proposal:{prefix}:p{number}")
}

/// 鍵ごとの今の（最後の）判断。
pub fn latest_by_key(decisions: &[ObjectiveDecision]) -> BTreeMap<&str, &ObjectiveDecision> {
    decisions
        .iter()
        .map(|d| (d.entry.objective_key.as_str(), d))
        .collect()
}

/// 開いている目的: 今の判断が `close`・`reject` でない鍵（鍵の順）。
pub fn open_objectives(decisions: &[ObjectiveDecision]) -> Vec<&ObjectiveDecision> {
    latest_by_key(decisions)
        .into_values()
        .filter(|d| !matches!(d.entry.kind, Kind::Close | Kind::Reject))
        .collect()
}

/// `fingerprints` のどれかに答えた最後の判断。
pub fn last_answer<'a>(
    decisions: &'a [ObjectiveDecision],
    fingerprints: &[String],
) -> Option<&'a ObjectiveDecision> {
    decisions.iter().rev().find(|d| answers(d, fingerprints))
}

fn answers(decision: &ObjectiveDecision, fingerprints: &[String]) -> bool {
    let answered = &decision.entry.fingerprints;
    fingerprints.iter().any(|f| answered.contains(f))
}

/// 同じ指紋の再送が判断済みか（D2）: 指紋に答えた最後の判断が `close`・`reject`・`hold` なら、その判断。
/// 再評価の来た `hold` かどうかは見ない（[`due_reevaluations`]）。
pub fn settled_answer<'a>(
    decisions: &'a [ObjectiveDecision],
    fingerprints: &[String],
) -> Option<&'a ObjectiveDecision> {
    last_answer(decisions, fingerprints)
        .filter(|d| matches!(d.entry.kind, Kind::Close | Kind::Reject | Kind::Hold))
}

/// 再評価の材料になる出来事 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    pub at: OffsetDateTime,
    /// この出来事の同一事象の指紋（[`fingerprint_of`]）。
    pub fingerprints: Vec<String>,
    /// 新しい証拠（失敗・障害）として数える範囲: 案件の id と、付記 A6 の閉包にこの出来事の task を含む root の id。
    /// 証拠でない出来事（完了・提案・下書き・決定）は空。
    pub evidence_scopes: BTreeSet<String>,
}

/// 保留の再評価の条件に当たったもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReevaluationHit {
    Fingerprint {
        fingerprint: String,
        at: OffsetDateTime,
    },
    Evidence {
        scope: String,
        fingerprint: String,
        at: OffsetDateTime,
    },
    Deadline(OffsetDateTime),
}

/// 再評価の来た保留。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueReevaluation {
    pub hold: ObjectiveDecision,
    pub hit: ReevaluationHit,
}

/// 付記 A5: 再評価の来た保留（鍵の順）。鍵の今の判断が `hold` で、その `reevaluate_when` に当たるものがあるもの:
/// `fingerprint` は `hold` より後の同じ指紋の出来事、`evidence` は `hold` より後の範囲の中の証拠で `hold` が答えた指紋の
/// どれでもないもの、`deadline` は `now` 以前の期限。当たりの後に同じ鍵の新しい判断があれば、その判断が今の判断になるので
/// 返らない（扱い済み）。新しい判断が `hold` なら、その後の当たりをまた数える。
pub fn due_reevaluations(
    decisions: &[ObjectiveDecision],
    occurrences: &[Occurrence],
    now: OffsetDateTime,
) -> Vec<DueReevaluation> {
    latest_by_key(decisions)
        .into_values()
        .filter(|d| d.entry.kind == Kind::Hold)
        .filter_map(|d| {
            Some(DueReevaluation {
                hold: d.clone(),
                hit: hit_of(d, occurrences, now)?,
            })
        })
        .collect()
}

fn hit_of(
    hold: &ObjectiveDecision,
    occurrences: &[Occurrence],
    now: OffsetDateTime,
) -> Option<ReevaluationHit> {
    let earliest = |matches: &dyn Fn(&Occurrence) -> bool| {
        occurrences
            .iter()
            .filter(|o| o.at > hold.created_at && matches(o))
            .min_by_key(|o| o.at)
    };
    match hold.entry.reevaluate_when.as_ref()? {
        ReevaluateWhen::Fingerprint(f) => {
            earliest(&|o| o.fingerprints.contains(f)).map(|o| ReevaluationHit::Fingerprint {
                fingerprint: f.clone(),
                at: o.at,
            })
        }
        ReevaluateWhen::Evidence(scope) => {
            earliest(&|o| o.evidence_scopes.contains(scope) && !answers(hold, &o.fingerprints)).map(
                |o| ReevaluationHit::Evidence {
                    scope: scope.clone(),
                    fingerprint: o.fingerprints.join(" "),
                    at: o.at,
                },
            )
        }
        ReevaluateWhen::Deadline(at) => (*at <= now).then_some(ReevaluationHit::Deadline(*at)),
    }
}

/// 「判断済み: <鍵> <種類> <理由>」（D2。完了のまとめの facts と triage の候補が同じ文を使う）。
pub fn decided_line(decision: &ObjectiveDecision) -> String {
    let e = &decision.entry;
    let reason = e.reason.split_whitespace().collect::<Vec<_>>().join(" ");
    format!(
        "判断済み: {} {} {}",
        e.objective_key,
        e.kind.as_str(),
        task_core::report::truncate_chars(&reason, REASON_CHARS)
    )
}

/// 「再評価: <鍵> <当たった条件>」（付記 A5）。
pub fn reevaluation_line(due: &DueReevaluation) -> String {
    let at = |t: &OffsetDateTime| t.format(&Rfc3339).unwrap_or_else(|_| t.to_string());
    let hit = match &due.hit {
        ReevaluationHit::Fingerprint { fingerprint, at: t } => {
            format!("同じ指紋 {fingerprint} の新しい出来事（{}）", at(t))
        }
        ReevaluationHit::Evidence {
            scope,
            fingerprint,
            at: t,
        } => format!("新しい証拠 {fingerprint}（範囲 {scope}、{}）", at(t)),
        ReevaluationHit::Deadline(t) => format!("期限 {} の到来", at(t)),
    };
    format!("再評価: {} {hit}", due.hold.entry.objective_key)
}

/// 受信箱の件の中の出来事 1 件（失敗した task、下書き 1 件、決定が名指す提案 1 件）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemOccurrence {
    /// 判断を引く案件（出来事の task の案件。CoS の thread の案件ではない: 統括 CoS の thread は案件を持たない）。
    pub project_id: String,
    pub occurrence: Occurrence,
}

/// 件と判断の照合の結果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemObjectives {
    /// 件の出来事が全部判断済みのときの、その判断（出来事の順、同じ判断は 1 回）。1 つでも判断の無い出来事があれば空
    /// （まとめて出る下書きの一部だけが判断済みの件を、その理由で閉じさせない）。
    pub decided: Vec<ObjectiveDecision>,
    /// 件の出来事が当たった、または件の出来事に答えていて期限の来た保留。
    pub due: Vec<DueReevaluation>,
}

/// 付記 A12-4: 人への質問を断る、目的の今の判断。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettledObjective {
    /// 今の判断が `close`・`reject`。
    Decided(ObjectiveDecision),
    /// 今の判断が `hold` で、その再評価がまだ来ていない（[`due_reevaluations`] が返さない）。
    Held(ObjectiveDecision),
}

/// 付記 A12-4 の純粋な部分: `objective_key` への人への質問を断るか。今の判断が `close`・`reject` なら断り、`hold` なら
/// 再評価が来ているとき（[`due_reevaluations`] がその鍵を返すとき）だけ通す。判断の無い鍵・`integrate`・`adopt` は通す。
pub fn settled_objective(
    decisions: &[ObjectiveDecision],
    objective_key: &str,
    occurrences: &[Occurrence],
    now: OffsetDateTime,
) -> Option<SettledObjective> {
    let current = latest_by_key(decisions).get(objective_key).copied()?;
    match current.entry.kind {
        Kind::Close | Kind::Reject => Some(SettledObjective::Decided(current.clone())),
        Kind::Hold => {
            let due = due_reevaluations(decisions, occurrences, now);
            let reevaluated = due.iter().any(|d| d.hold.id == current.id);
            (!reevaluated).then(|| SettledObjective::Held(current.clone()))
        }
        Kind::Integrate | Kind::Adopt => None,
    }
}

/// 付記 A12-4: 案件 `project_id` の判断を読み、受信箱の件（[`item_fingerprints`] と同じ `source_kind`・`source_key`）の
/// 出来事を再評価の材料にして [`settled_objective`] を返す。読むだけで何も書かない。
pub fn question_settled(
    store: &SqliteStore,
    project_id: &str,
    objective_key: &str,
    source_kind: &str,
    source_key: &str,
    now: OffsetDateTime,
) -> Result<Option<SettledObjective>, StoreError> {
    let decisions = list_for_project(store, project_id)?;
    let occurrences: Vec<Occurrence> = item_fingerprints(store, source_kind, source_key)?
        .into_iter()
        .filter(|o| o.project_id == project_id)
        .map(|o| o.occurrence)
        .collect();
    Ok(settled_objective(
        &decisions,
        objective_key,
        &occurrences,
        now,
    ))
}

/// 付記 A3 の純粋な部分: 件の出来事を、案件ごとの判断（書いた順）と照合する。
pub fn match_occurrences(
    occurrences: &[ItemOccurrence],
    decisions: &BTreeMap<String, Vec<ObjectiveDecision>>,
    now: OffsetDateTime,
) -> ItemObjectives {
    let of_project = |item: &ItemOccurrence| {
        decisions
            .get(&item.project_id)
            .map(Vec::as_slice)
            .unwrap_or_default()
    };
    let mut due: Vec<DueReevaluation> = Vec::new();
    for item in occurrences {
        let hits = due_reevaluations(
            of_project(item),
            std::slice::from_ref(&item.occurrence),
            now,
        );
        // 件と関わりの無い保留の期限は、定期の見直しが届ける（付記 A5 (3)）。
        let related = |d: &DueReevaluation| {
            !matches!(d.hit, ReevaluationHit::Deadline(_))
                || answers(&d.hold, &item.occurrence.fingerprints)
        };
        for d in hits.into_iter().filter(related) {
            if !due.iter().any(|known| known.hold.id == d.hold.id) {
                due.push(d);
            }
        }
    }
    let mut decided: Vec<ObjectiveDecision> = Vec::new();
    for item in occurrences {
        let answer = settled_answer(of_project(item), &item.occurrence.fingerprints)
            .filter(|d| !due.iter().any(|due| due.hold.id == d.id));
        let Some(d) = answer else {
            decided.clear();
            break;
        };
        if !decided.contains(d) {
            decided.push(d.clone());
        }
    }
    ItemObjectives { decided, due }
}

/// 受信箱の件（`cos_inbox_items.source_kind`・`source_key`、または導出した件の種類と id）を、件の案件の判断と照合する。
pub fn item_objectives(
    store: &SqliteStore,
    source_kind: &str,
    source_key: &str,
    now: OffsetDateTime,
) -> Result<ItemObjectives, StoreError> {
    let occurrences = item_fingerprints(store, source_kind, source_key)?;
    let mut decisions = BTreeMap::new();
    for o in &occurrences {
        if !decisions.contains_key(&o.project_id) {
            let of_project = list_for_project(store, &o.project_id)?;
            decisions.insert(o.project_id.clone(), of_project);
        }
    }
    Ok(match_occurrences(&occurrences, &decisions, now))
}

/// 付記 A3: 受信箱の件の指紋。指紋を持つのは次の 3 種だけで、ほかの件・案件の無い task・読めない件は空（今までどおり
/// 判断済みにも再評価にもならない）。
///
/// - `failed`: task の最後の失敗の署名（証拠になる）。
/// - `draft_accept`: 下書きごとに、冪等キー、repo health の起票ならその finding の fingerprint（証拠になる）、worker の
///   run が宣言した後続なら `followup:`。案件計画の提案の下書きが混ざっても、指紋が無いので判断済みにならない側に倒れる。
/// - `decision`: 決定の問いが名指す提案（[`named_proposals`]）ごとに `proposal:`。
pub fn item_fingerprints(
    store: &SqliteStore,
    source_kind: &str,
    source_key: &str,
) -> Result<Vec<ItemOccurrence>, StoreError> {
    match InboxKind::from_name(source_kind) {
        Some(InboxKind::Failed) => failed_occurrence(store, source_key),
        Some(InboxKind::DraftAccept) => draft_occurrences(store, source_key),
        Some(InboxKind::Decision) => decision_occurrences(store, source_key),
        _ => Ok(Vec::new()),
    }
}

fn failed_occurrence(store: &SqliteStore, key: &str) -> Result<Vec<ItemOccurrence>, StoreError> {
    let Some(id) = item_task_id(store, key) else {
        return Ok(Vec::new());
    };
    let Some(task) = store.get(id)?.filter(|t| t.status == Status::Failed) else {
        return Ok(Vec::new());
    };
    let rows = store.event_rows_for(task.id, None, crate::view::ALL_EVENTS)?;
    let failed = rows.iter().rev().find_map(|r| {
        Some((
            r.ts.as_str(),
            fingerprint_of(FingerprintSource::Failure(&r.event))?,
        ))
    });
    let (Some((ts, signature)), Some(project)) = (failed, task.project_id) else {
        return Ok(Vec::new());
    };
    Ok(vec![ItemOccurrence {
        project_id: project.to_string(),
        occurrence: Occurrence {
            at: OffsetDateTime::parse(ts, &Rfc3339)?,
            fingerprints: vec![signature],
            evidence_scopes: evidence_scopes(store, &task)?,
        },
    }])
}

fn draft_occurrences(store: &SqliteStore, key: &str) -> Result<Vec<ItemOccurrence>, StoreError> {
    let parent = match key.strip_prefix("draft_accept-") {
        Some("root") => None,
        Some(id) => match id.parse::<TaskId>() {
            Ok(id) => Some(id),
            Err(_) => return Ok(Vec::new()),
        },
        None => return Ok(Vec::new()),
    };
    let drafts = store.list(Some(Status::Draft))?;
    let drafts: Vec<Task> = drafts
        .into_iter()
        .filter(|t| t.parent_id == parent)
        .collect();
    if drafts.is_empty() {
        return Ok(Vec::new());
    }
    // task から鍵を引く口は store に無い。下書きの件のときだけ、鍵の全部を 1 回読む。
    let keys = store.idempotency_keys_with_prefix("")?;
    let mut out = Vec::new();
    for draft in &drafts {
        let id = draft.id.to_string();
        let mut fingerprints = Vec::new();
        let mut health = false;
        for (key, _, _) in keys.iter().filter(|(_, task, _)| *task == id) {
            fingerprints.extend(fingerprint_of(FingerprintSource::IdempotencyKey(key)));
            if let Some(finding) = debt_finding(key) {
                health = true;
                fingerprints.extend(fingerprint_of(FingerprintSource::HealthDebt(finding)));
            }
        }
        if let Some(root) = followup_root(store, draft)? {
            fingerprints.extend(fingerprint_of(FingerprintSource::Followup {
                root,
                title: &draft.title,
            }));
        }
        out.push(ItemOccurrence {
            // 案件の無い下書きは判断を持てない（どの案件の id とも一致しない）。
            project_id: draft.project_id.map(|p| p.to_string()).unwrap_or_default(),
            occurrence: Occurrence {
                at: draft.created_at,
                fingerprints,
                evidence_scopes: match health {
                    true => evidence_scopes(store, draft)?,
                    false => BTreeSet::new(),
                },
            },
        });
    }
    Ok(out)
}

/// debt の冪等キー（`health_debt::debt_key`: `health-debt:<repo_id>:<fingerprint>:<head_sha>`）の finding の fingerprint。
fn debt_finding(key: &str) -> Option<&str> {
    let (_repo, rest) = key.strip_prefix(DEBT_KEY_PREFIX)?.split_once(':')?;
    rest.rsplit_once(':')
        .map(|(fingerprint, _head)| fingerprint)
}

/// worker の run が宣言した後続（`Event::Created.origin = worker_run`）の下書きの、宣言した task の root。root は提案を残す先
/// （`followup::absorb_followups_file` の `lineage` の末尾）と同じで、木の親、無ければ `parent_id` を上る。
fn followup_root(store: &SqliteStore, draft: &Task) -> Result<Option<TaskId>, StoreError> {
    let origin = store
        .events_for(draft.id)?
        .into_iter()
        .find_map(|(_, e)| match e {
            Event::Created {
                origin: Some(CreatedOrigin::WorkerRun { task_id, .. }),
                ..
            } => Some(task_id),
            _ => None,
        });
    let Some(mut root) = origin else {
        return Ok(None);
    };
    let mut seen = BTreeSet::from([root]);
    while let Some(task) = store.get(root)? {
        match task_core::tree::tree_parent(&task).or(task.parent_id) {
            Some(up) if seen.insert(up) => root = up,
            _ => break,
        }
    }
    Ok(Some(root))
}

fn decision_occurrences(store: &SqliteStore, key: &str) -> Result<Vec<ItemOccurrence>, StoreError> {
    let Some(id) = key.strip_prefix("decision-") else {
        return Ok(Vec::new());
    };
    let Some(row) = store.decision_get(id)? else {
        return Ok(Vec::new());
    };
    let Some(project) = store.get(row.root_id)?.and_then(|t| t.project_id) else {
        return Ok(Vec::new());
    };
    let at = OffsetDateTime::parse(&row.created_at, &Rfc3339)?;
    Ok(named_proposals(&row.request.question, row.root_id)
        .into_iter()
        .map(|fingerprint| ItemOccurrence {
            project_id: project.to_string(),
            occurrence: Occurrence {
                at,
                fingerprints: vec![fingerprint],
                evidence_scopes: BTreeSet::new(),
            },
        })
        .collect())
}

/// 問いの文が名指す提案の指紋（出た順、重複なし）。決定的な文字列照合で、意味の解釈はしない:
/// 指紋そのもの（`proposal:<12 字>:p<番号>`）と、「提案 6」「提案 6・7」。「提案」の持ち主は直前の task id（先頭 12 字以上。
/// 「01M9XHZM5SNR の提案 6」）、無ければ決定を出した木の root。持ち主や番号を決められない書き方（「提案 4 の提案 1」
/// 「提案 3 件」）が 1 つでもあれば空（別の提案の判断で閉じさせない）。
fn named_proposals(question: &str, root: TaskId) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |f: String| {
        if !out.contains(&f) {
            out.push(f);
        }
    };
    for (i, marker) in question.match_indices("proposal:") {
        let rest = &question[i + marker.len()..];
        let named = rest.split_once(":p").and_then(|(prefix, n)| {
            let number = leading_number(n)?.0;
            (prefix.len() == TASK_PREFIX_CHARS && is_task_prefix(prefix))
                .then(|| proposal_fingerprint(prefix, number))
        });
        match named {
            Some(f) => push(f),
            None => return Vec::new(),
        }
    }
    for (i, marker) in question.match_indices("提案") {
        let Some((numbers, rest)) = number_list(&question[i + marker.len()..]) else {
            continue;
        };
        let before = question[..i].trim_end();
        let (owned, before) = match before.strip_suffix('の') {
            Some(b) => (true, b),
            None => (false, before),
        };
        let before = before.trim_end_matches(|c: char| c.is_whitespace() || c == '`');
        let word = before
            .rsplit(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap_or_default();
        let owner = if word.len() >= TASK_PREFIX_CHARS && is_task_prefix(word) {
            Some(word[..TASK_PREFIX_CHARS].to_owned())
        } else if !owned || before.ends_with("進捗") || before.ends_with("この task") {
            Some(task_prefix(root))
        } else {
            None
        };
        match owner.filter(|_| !rest.starts_with('件')) {
            Some(owner) => numbers
                .into_iter()
                .for_each(|n| push(proposal_fingerprint(&owner, n))),
            None => return Vec::new(),
        }
    }
    out
}

/// ULID の字（大文字と数字）だけで、数字で始まる。
fn is_task_prefix(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_digit())
        && word
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
}

fn leading_number(text: &str) -> Option<(usize, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    Some((text[..end].parse().ok()?, &text[end..]))
}

/// 「6」「6・7」「6、7 と 8」の番号と、その後ろの文。番号で始まらなければ `None`。
fn number_list(text: &str) -> Option<(Vec<usize>, &str)> {
    let (first, mut rest) = leading_number(text.trim_start())?;
    let mut numbers = vec![first];
    loop {
        rest = rest.trim_start();
        let next = rest
            .strip_prefix(['・', '、', ',', 'と'])
            .and_then(|r| leading_number(r.trim_start()));
        match next {
            Some((n, r)) => {
                numbers.push(n);
                rest = r;
            }
            None => return Some((numbers, rest)),
        }
    }
}

/// 付記 A6: この task の失敗・障害を新しい証拠として数える範囲。案件の id と、付記 A2 と同じ閉包（木の root と
/// `Event::Retried { from }`）にこの task を含む root。閉包は root から下るのと同じ規則を、task から上って辿る。
pub fn evidence_scopes(store: &SqliteStore, task: &Task) -> Result<BTreeSet<String>, StoreError> {
    let mut scopes: BTreeSet<String> = task.project_id.iter().map(|p| p.to_string()).collect();
    let mut pending = vec![task.id];
    while let Some(id) = pending.pop() {
        if !scopes.insert(id.to_string()) {
            continue;
        }
        let Some(t) = store.get(id)? else {
            continue;
        };
        pending.push(task_core::tree::root_id_of(&t));
        pending.extend(
            store
                .events_for(id)?
                .into_iter()
                .filter_map(|(_, e)| match e {
                    Event::Retried { from, .. } => Some(from),
                    _ => None,
                }),
        );
    }
    Ok(scopes)
}

mod review_due;
pub use review_due::review_due_lines;

#[cfg(test)]
#[path = "objective_ledger/tests.rs"]
mod tests;

/// 付記 A9: task `id` が案件の `adopt` 由来の集合（付記 A2。[`adopted_lineage`] が導く）に入るか。読むだけで何も書かない。
/// task-core は crate の外に読みの接続を公開しないので、公開の transaction の helper（`write_tx`）の中で読む（付記 A2 の
/// 「既存の公開の transaction の helper と読みの接続を使う」）。
pub fn adopted_lineage_contains(
    store: &SqliteStore,
    project_id: &str,
    id: TaskId,
) -> Result<bool, StoreError> {
    store.write_tx(|tx| Ok(adopted_lineage(tx, project_id)?.contains(id)))
}
