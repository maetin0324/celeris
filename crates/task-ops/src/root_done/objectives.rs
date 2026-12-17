//! ADR 2026-12-16-objective-decision-loop D2・D3・付記 A4・A5: root の完了のまとめの facts に載せる、目的ごとの判断の材料。
//!
//! - 読み（[`read_objectives`]）: 案件の判断の一覧（`task_core::objective_decisions`）、この root の完了と失敗の時刻、
//!   同じ署名の失敗の回数（`project_budget::same_failure_count`。数え始めはその指紋の最後の判断）、案件の待ち。
//!   dispatcher は呼んで `RootDoneInputs` に渡すだけで、自分では読まない。
//! - 判定（[`judge`]）: 純粋関数。指紋ごとの答えは `objective_ledger` の照合（`last_answer`・`settled_answer`・
//!   `due_reevaluations`）だけで決め、ここで別の規則を作らない。LLM を呼ばず、何も書かない。

use std::collections::BTreeSet;

use task_core::objective_decisions::{
    ADOPTED_ROOT_KEY_PREFIX, ObjectiveDecision, list_for_project,
};
use task_core::store::{SqliteStore, StoreError};
use task_core::{Event, Status, Task, TaskId};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::{LIST_MAX, RootDoneFacts, excerpt};
use crate::objective_ledger::{
    DueReevaluation, FingerprintSource, Occurrence, decided_line, due_reevaluations,
    evidence_scopes, fingerprint_of, last_answer, reevaluation_line, settled_answer, task_prefix,
};
use crate::project_budget::{SameFailures, same_failure_count};

/// 1 行に出す判断の理由の字数。
const REASON_CHARS: usize = 200;

/// この root の失敗の署名 1 つ（同じ署名の失敗はまとめる）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureInput {
    pub signature: String,
    /// この root でこの署名の失敗が起きた時刻（古い順）。
    pub at: Vec<OffsetDateTime>,
    /// 新しい証拠として数える範囲（付記 A6。`objective_ledger::evidence_scopes`）。
    pub evidence_scopes: BTreeSet<String>,
    /// 数え始め（この指紋に答えた最後の判断の時刻。判断が無ければ `None` = 全部）。
    pub since: Option<OffsetDateTime>,
    /// 案件の root の同じ署名の失敗（`project_budget::same_failure_count`）。
    pub same: SameFailures,
}

/// 案件の待ちの root 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StalledRoot {
    pub id: TaskId,
    /// `blocked`（人の答え・判断の待ち）か `waiting`（DB の待ち: 依存先・一時停止・案件の停止。`wait::db_waits`）。
    pub state: &'static str,
}

/// [`read_objectives`] が読む材料。案件の無い root には無い。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectiveInputs {
    /// この root の目的の鍵の既定（adopt の判断から作った root はその判断の鍵、ほかは `goal:<root id の先頭 12 字>`）。
    pub goal_key: String,
    /// 案件の判断（書いた順）。
    pub decisions: Vec<ObjectiveDecision>,
    /// 最後の完了の時刻（指紋の出来事の時刻）。
    pub done_at: OffsetDateTime,
    pub failures: Vec<FailureInput>,
    pub stalled: Vec<StalledRoot>,
    pub now: OffsetDateTime,
}

/// 指紋 1 つへの答え。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FingerprintAnswer {
    /// 答えた判断が無い。
    Undecided,
    /// 最後の答えが `close`・`reject`・`hold`（再評価の来ていないもの）: 再起票も再質問もしない（D2）。
    Decided(ObjectiveDecision),
    /// 最後の答えが `adopt`・`integrate`: 仕事は採用・統合済みで、目的はまだ開いている。
    InProgress(ObjectiveDecision),
    /// 最後の答えの `hold` の再評価条件に当たった（付記 A5）。
    Reevaluate(DueReevaluation),
}

impl FingerprintAnswer {
    /// 判断を求める指紋か（答えが無いか、再評価が来た）。
    fn open(&self) -> bool {
        matches!(self, Self::Undecided | Self::Reevaluate(_))
    }

    fn key(&self) -> Option<&str> {
        match self {
            Self::Undecided => None,
            Self::Decided(d) | Self::InProgress(d) => Some(&d.entry.objective_key),
            Self::Reevaluate(due) => Some(&due.hold.entry.objective_key),
        }
    }
}

/// この root の指紋 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FingerprintFact {
    /// 何の指紋か（「完了」「提案 1」「followups.json 1」「失敗」）。
    pub label: String,
    pub fingerprint: String,
    pub answer: FingerprintAnswer,
}

/// CoS に求める判断。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectiveAsk {
    /// 「要判断（adopt か hold）」: 不合格の条件・未解決事項・障害がある（提案ゼロでも）。
    Judge {
        key: String,
        fingerprint: String,
        reasons: Vec<String>,
    },
    /// 「達成（close を記録）」: 全条件が合格で未解決事項なし。
    Close { key: String, fingerprint: String },
    /// 「未確認」: 判定の記録が無い条件・進捗ファイルが無く、達成とも未達とも決められない。
    Unconfirmed {
        key: String,
        fingerprint: String,
        reasons: Vec<String>,
    },
}

/// 目的ごとの判断の facts。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectiveFacts {
    pub goal_key: String,
    /// 案件の開いている目的（今の判断が `close`・`reject` でない鍵）。
    pub open: Vec<ObjectiveDecision>,
    pub fingerprints: Vec<FingerprintFact>,
    /// 再評価の来た保留のうち、この root の指紋の答えでないもの（期限の到来・この root の新しい証拠）。
    pub other_due: Vec<DueReevaluation>,
    pub asks: Vec<ObjectiveAsk>,
    pub failures: Vec<FailureInput>,
    pub stalled: Vec<StalledRoot>,
}

fn rfc3339(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap_or_else(|_| t.to_string())
}

/// 材料の読み（D2・D3）。`events` は `collect` に渡すのと同じ、この root の events。案件の無い root は `None`。
pub fn read_objectives(
    store: &SqliteStore,
    task: &Task,
    events: &[(u64, Event)],
    now: OffsetDateTime,
) -> Result<Option<ObjectiveInputs>, StoreError> {
    let Some(project) = task.project_id.map(|p| p.to_string()) else {
        return Ok(None);
    };
    let decisions = list_for_project(store, &project)?;
    let scopes = evidence_scopes(store, task)?;
    let mut failures: Vec<FailureInput> = Vec::new();
    for (seq, event) in events {
        let Some(signature) = fingerprint_of(FingerprintSource::Failure(event)) else {
            continue;
        };
        let at = event_time(store, task.id, *seq)?;
        match failures.iter_mut().find(|f| f.signature == signature) {
            Some(f) => f.at.push(at),
            None => failures.push(FailureInput {
                since: last_answer(&decisions, std::slice::from_ref(&signature))
                    .map(|d| d.created_at),
                signature,
                at: vec![at],
                evidence_scopes: scopes.clone(),
                same: SameFailures::default(),
            }),
        }
    }
    for f in &mut failures {
        let since = f.since.map(rfc3339);
        f.same = same_failure_count(store, &project, &f.signature, since.as_deref())?;
    }
    let done_at = match super::done_transition_seq(events) {
        Some(seq) => event_time(store, task.id, seq)?,
        None => task.updated_at,
    };
    Ok(Some(ObjectiveInputs {
        goal_key: goal_key(store, task, &project, &scopes, &decisions)?,
        decisions,
        done_at,
        failures,
        stalled: stalled_roots(store, &project)?,
        now,
    }))
}

/// event 1 件の時刻（`events` の seq から索引で 1 行だけ読む）。
fn event_time(store: &SqliteStore, task: TaskId, seq: u64) -> Result<OffsetDateTime, StoreError> {
    let rows = store.event_rows_for(task, seq.checked_sub(1), 1)?;
    let row = rows
        .into_iter()
        .find(|r| r.seq == seq)
        .ok_or_else(|| StoreError::Invalid(format!("event {seq} of task {task} is gone")))?;
    Ok(OffsetDateTime::parse(&row.ts, &Rfc3339)?)
}

/// 既定の目的の鍵: この root（と retry の元・木の root。付記 A6 の閉包）が `adopt` の判断と結び付いていればその判断の鍵
/// （付記 A1 の結び付きの行）、無ければ `goal:<root id の先頭 12 字>`（D2）。
fn goal_key(
    store: &SqliteStore,
    task: &Task,
    project: &str,
    scopes: &BTreeSet<String>,
    decisions: &[ObjectiveDecision],
) -> Result<String, StoreError> {
    let prefix = format!("{ADOPTED_ROOT_KEY_PREFIX}{project}:");
    let bound: Vec<String> = store
        .idempotency_keys_with_prefix(&prefix)?
        .into_iter()
        .filter(|(_, task_id, _)| scopes.contains(task_id))
        .filter_map(|(key, _, _)| key.strip_prefix(&prefix).map(str::to_owned))
        .collect();
    let adopted = decisions.iter().rev().find(|d| bound.contains(&d.id));
    Ok(match adopted {
        Some(d) => d.entry.objective_key.clone(),
        None => format!("goal:{}", task_prefix(task.id)),
    })
}

/// 案件の待ち: `blocked` の root と、DB の待ち（`SqliteStore::db_waits_for`。依存先・一時停止・案件の停止）がある
/// 終端でない root。子 task の進行・計画の unit の待ちは進捗なので数えない（git を読まない）。id の順。
fn stalled_roots(store: &SqliteStore, project: &str) -> Result<Vec<StalledRoot>, StoreError> {
    let mut live: Vec<Task> = Vec::new();
    for status in [
        Status::Blocked,
        Status::Ready,
        Status::Running,
        Status::Reviewing,
    ] {
        live.extend(store.list(Some(status))?.into_iter().filter(|t| {
            task_core::is_root_task(t) && t.project_id.is_some_and(|p| p.to_string() == project)
        }));
    }
    let waits = store.db_waits_for(&live)?;
    let mut out: Vec<StalledRoot> = live
        .iter()
        .filter_map(|t| {
            let state = if t.status == Status::Blocked {
                "blocked"
            } else if waits.get(&t.id).is_some_and(|w| !w.is_empty()) {
                "waiting"
            } else {
                return None;
            };
            Some(StalledRoot { id: t.id, state })
        })
        .collect();
    out.sort_by_key(|s| s.id.to_string());
    Ok(out)
}

/// D2: この root の指紋ごとの答えと、求める判断（純粋関数）。`facts` は材料以外の事実（条件・進捗・followups）。
pub fn judge(m: &ObjectiveInputs, facts: &RootDoneFacts) -> ObjectiveFacts {
    let root = facts.task_id;
    let mut named: Vec<(String, String)> = Vec::new();
    let mut push = |label: String, source: FingerprintSource<'_>| {
        if let Some(f) = fingerprint_of(source) {
            named.push((label, f));
        }
    };
    push("完了".into(), FingerprintSource::RootDone(root));
    for p in facts.progress.iter().flat_map(|p| &p.proposals) {
        push(
            format!("提案 {}", p.number),
            FingerprintSource::Proposal {
                root,
                number: p.number,
            },
        );
    }
    for p in &facts.followup_proposals {
        push(
            format!("followups.json {}", p.number),
            FingerprintSource::Followup {
                root,
                title: &p.first_line,
            },
        );
    }
    let completion: Vec<Occurrence> = named
        .iter()
        .map(|(_, f)| Occurrence {
            at: m.done_at,
            fingerprints: vec![f.clone()],
            evidence_scopes: BTreeSet::new(),
        })
        .collect();
    for f in &m.failures {
        named.push(("失敗".into(), f.signature.clone()));
    }
    let failures = m.failures.iter().flat_map(|f| {
        f.at.iter().map(|at| Occurrence {
            at: *at,
            fingerprints: vec![f.signature.clone()],
            evidence_scopes: f.evidence_scopes.clone(),
        })
    });
    let occurrences: Vec<Occurrence> = completion.into_iter().chain(failures).collect();
    let due = due_reevaluations(&m.decisions, &occurrences, m.now);
    let fingerprints: Vec<FingerprintFact> = named
        .into_iter()
        .map(|(label, fingerprint)| {
            let fps = std::slice::from_ref(&fingerprint);
            let answer = match (
                settled_answer(&m.decisions, fps),
                last_answer(&m.decisions, fps),
            ) {
                (Some(d), _) => match due.iter().find(|x| x.hold.id == d.id) {
                    Some(x) => FingerprintAnswer::Reevaluate(x.clone()),
                    None => FingerprintAnswer::Decided(d.clone()),
                },
                (None, Some(d)) => FingerprintAnswer::InProgress(d.clone()),
                (None, None) => FingerprintAnswer::Undecided,
            };
            FingerprintFact {
                label,
                fingerprint,
                answer,
            }
        })
        .collect();
    let other_due = due
        .iter()
        .filter(|x| {
            !fingerprints.iter().any(
                |f| matches!(&f.answer, FingerprintAnswer::Reevaluate(d) if d.hold.id == x.hold.id),
            )
        })
        .cloned()
        .collect();
    let asks = asks(m, facts, &fingerprints);
    ObjectiveFacts {
        goal_key: m.goal_key.clone(),
        open: crate::objective_ledger::open_objectives(&m.decisions)
            .into_iter()
            .cloned()
            .collect(),
        fingerprints,
        other_due,
        asks,
        failures: m.failures.clone(),
        stalled: m.stalled.clone(),
    }
}

/// D2 の求める判断。目的（完了の指紋）は 1 つの判断、障害（失敗の署名）は署名ごとに 1 つの判断を求める。
fn asks(m: &ObjectiveInputs, facts: &RootDoneFacts, fps: &[FingerprintFact]) -> Vec<ObjectiveAsk> {
    let mut out = Vec::new();
    if let Some(done) = fps.first() {
        let key = done.answer.key().unwrap_or(&m.goal_key).to_owned();
        let fingerprint = done.fingerprint.clone();
        let (unmet, unknown) = goal_state(facts);
        if !unmet.is_empty() {
            if done.answer.open() {
                out.push(ObjectiveAsk::Judge {
                    key,
                    fingerprint,
                    reasons: unmet,
                });
            }
        } else if !unknown.is_empty() {
            if done.answer.open() {
                out.push(ObjectiveAsk::Unconfirmed {
                    key,
                    fingerprint,
                    reasons: unknown,
                });
            }
        } else if !matches!(done.answer, FingerprintAnswer::Decided(_)) {
            out.push(ObjectiveAsk::Close { key, fingerprint });
        }
    }
    for f in &m.failures {
        let Some(fact) = fps.iter().find(|x| x.fingerprint == f.signature) else {
            continue;
        };
        if fact.answer.open() {
            out.push(ObjectiveAsk::Judge {
                key: fact
                    .answer
                    .key()
                    .map_or_else(|| format!("incident:{}", f.signature), str::to_owned),
                fingerprint: f.signature.clone(),
                reasons: vec![format!("障害（この root の失敗 {} 回）", f.at.len())],
            });
        }
    }
    out
}

/// 目的の未達の理由と、達成か未達かを決められない理由。
fn goal_state(facts: &RootDoneFacts) -> (Vec<String>, Vec<String>) {
    let indices = |pass: Option<bool>| {
        let list: Vec<String> = facts
            .acceptance
            .iter()
            .filter(|c| c.pass == pass)
            .map(|c| c.idx.to_string())
            .collect();
        list.join(", ")
    };
    let (failed, unjudged) = (indices(Some(false)), indices(None));
    let mut unmet = Vec::new();
    let mut unknown = Vec::new();
    if !failed.is_empty() {
        unmet.push(format!("不合格の条件 {failed}"));
    }
    match &facts.progress {
        Some(p) if !p.unresolved.is_empty() => {
            unmet.push(format!("未解決事項 {} 行", p.unresolved.len()))
        }
        Some(_) => {}
        None => unknown.push("進捗ファイルなし（未解決事項は不明）".to_owned()),
    }
    if facts.acceptance.is_empty() {
        unknown.push("受け入れ条件の記録なし".to_owned());
    } else if !unjudged.is_empty() {
        unknown.push(format!("判定の記録が無い条件 {unjudged}"));
    }
    (unmet, unknown)
}

fn decision_text(d: &ObjectiveDecision) -> String {
    let e = &d.entry;
    format!(
        "{} {} {}",
        e.objective_key,
        e.kind.as_str(),
        excerpt(&e.reason, REASON_CHARS)
    )
}

/// facts_block の節「目的ごとの判断」。`None` は案件の無い root（判断を記録する案件が無い）。
pub(super) fn objective_lines(out: &mut String, facts: Option<&ObjectiveFacts>) {
    let Some(o) = facts else {
        out.push_str("\n目的ごとの判断: 記録先なし（案件の無い root）\n");
        return;
    };
    out.push_str(&format!(
        "\n目的ごとの判断（この root の目的の鍵: {}。Outcome に結び付く root なら outcome:<id>）:\n",
        o.goal_key
    ));
    if o.open.is_empty() {
        out.push_str("- 開いている目的: なし\n");
    } else {
        out.push_str("- 開いている目的:\n");
        for d in o.open.iter().take(LIST_MAX) {
            out.push_str(&format!("  - {}\n", decision_text(d)));
        }
    }
    out.push_str("- この root の指紋:\n");
    for f in o.fingerprints.iter().take(LIST_MAX) {
        let answer = match &f.answer {
            FingerprintAnswer::Undecided => "判断なし".to_owned(),
            FingerprintAnswer::Decided(d) => decided_line(d),
            FingerprintAnswer::InProgress(d) => format!("対応中: {}", decision_text(d)),
            FingerprintAnswer::Reevaluate(due) => reevaluation_line(due),
        };
        out.push_str(&format!("  - {}（{}）: {answer}\n", f.fingerprint, f.label));
    }
    for due in o.other_due.iter().take(LIST_MAX) {
        out.push_str(&format!("- {}\n", reevaluation_line(due)));
    }
    for ask in &o.asks {
        let line = match ask {
            ObjectiveAsk::Judge {
                key,
                fingerprint,
                reasons,
            } => format!(
                "要判断（adopt か hold）: {}。鍵 {key}、指紋 {fingerprint}",
                reasons.join("、")
            ),
            ObjectiveAsk::Close { key, fingerprint } => {
                format!(
                    "達成（close を記録）: 全条件が合格で未解決事項なし。鍵 {key}、指紋 {fingerprint}"
                )
            }
            ObjectiveAsk::Unconfirmed {
                key,
                fingerprint,
                reasons,
            } => format!(
                "未確認（達成とも未達とも決められない）: {}。鍵 {key}、指紋 {fingerprint}",
                reasons.join("、")
            ),
        };
        out.push_str(&format!("- {line}\n"));
    }
    for f in &o.failures {
        let since = f.since.map_or_else(
            || "全期間".to_owned(),
            |t| format!("{} の判断の後", rfc3339(t)),
        );
        let roots: Vec<String> = f
            .same
            .failed_roots
            .iter()
            .take(LIST_MAX)
            .map(TaskId::to_string)
            .collect();
        out.push_str(&format!(
            "- 同じ署名の失敗の回数: {} {} 回（{since}。root: {}）\n",
            f.signature,
            f.same.count,
            if roots.is_empty() {
                "なし".to_owned()
            } else {
                roots.join(", ")
            }
        ));
    }
    if o.stalled.is_empty() {
        out.push_str("- 案件の待ち: なし\n");
    } else {
        let count = |state: &str| o.stalled.iter().filter(|s| s.state == state).count();
        let ids: Vec<String> = o
            .stalled
            .iter()
            .take(LIST_MAX)
            .map(|s| format!("{} {}", s.id, s.state))
            .collect();
        out.push_str(&format!(
            "- 案件の待ち: {} 件（blocked {}、waiting {}）: {}\n",
            o.stalled.len(),
            count("blocked"),
            count("waiting"),
            ids.join(", ")
        ));
    }
}

#[cfg(test)]
mod tests;
