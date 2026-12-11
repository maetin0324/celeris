//! ADR-0079 D7・付記（2026-12-08）: 決定の待ちの規則の owner（`decision` の子 module）。節点の unit は、止めている決定（open、
//! または `replan` と答えて次の計画の採用がまだの行）の `needed_before` がその unit か `stage:<段階>` を名指しする間、または
//! `needs_decisions` に回答済みでない key がある間、決定の出どころを問わず待つ（[`held_by_decisions`]）。回答・取り下げの
//! 解放（`decision::release_rows`）、クラスタ job の終了（`cluster_job_wait` の `write_cluster_wait_unit`）、計画の採用と replan（`tree_plan`。版の
//! event と同じ transaction）、`pending` → `ready` の昇格（[`promotions`]・[`hold_promotions`]・[`held_rows`]。後からの採用
//! `tree_adopt::prepare_adopt` と `external_deps::settle_external` を含む）、子 task の作成の候補選び（[`is_held`]）と子の done の
//! 写し（[`write_child_mirror`]。写しの書き込みの transaction の中）、
//! 質問等への回答の再開（[`after_answer`]）は、書く時点で同じ関数を使う。dispatch の前の止め直し（[`ready_holds`]・
//! [`rehold_ready`]。`ready`・`needs_continuation`）は、同じ transaction で規則を当てられない writer
//! （`SqliteStore::recover_work_unit`・credential の再開・repair の行。付記 2026-12-09 10.）のためだけに残る。WorkUnit が答えを待っている決定（[`waiting_decisions`]。前置きの答え待ちの節と出し直しの受け取り。
//! ADR 2026-12-09-worker-decision-reask）も同じ照合（[`names_unit`]）を使う。store を読むだけで、LLM なし。

use std::collections::BTreeSet;

use task_core::decision::{
    self, DecisionEffect, DecisionRow, DecisionStatus, NEEDED_BEFORE_STAGE_PREFIX,
};
use task_core::store::JudgeContext;
use task_core::{
    Event, SqliteStore, StoreError, TaskId, WorkUnitBlockedReason, WorkUnitKind, WorkUnitRow,
    WorkUnitStatus,
};

/// 決定の待ちで unit を `blocked(decision)` にする遷移の理由（replay はこの理由を `blocked(decision)` に写す）。
pub const HOLD_REASON: &str = "decision";

/// 決定の `needed_before` が unit を名指ししているか（その unit の key か `stage:<その段階>`）。待ちの判定
/// （[`held_by_decisions`]）と、決定を出した時点の止め（[`raised_holds`]）が使う。
pub fn names_unit(needed_before: &[String], u: &WorkUnitRow) -> bool {
    needed_before.iter().any(|n| {
        n == &u.key
            || u.phase.as_deref().is_some_and(|p| {
                n.strip_prefix(NEEDED_BEFORE_STAGE_PREFIX)
                    .is_some_and(|s| s == p)
            })
    })
}

/// 決定がまだ unit を止めているか: 未回答、または `replan` で答えてまだ replan が済んでいない（回答の後に
/// 計画が採用されていない）。
pub(crate) fn still_holds(
    row: &DecisionRow,
    answered_after_last_plan: &dyn Fn(&str) -> bool,
) -> bool {
    match row.status {
        DecisionStatus::Open => true,
        DecisionStatus::Answered => {
            row.request.answer.as_ref().is_some_and(|a| {
                decision::answer_effect(row.kind, &a.option) == DecisionEffect::Replan
            }) && answered_after_last_plan(&row.id)
        }
        DecisionStatus::Withdrawn => false,
    }
}

/// 節点の events で、`id` の最後の `DecisionAnswered` が最後の `ExecutionPlanned` より後か（`pending` の回答
/// = これから積むものは常に後）。
pub(crate) fn answered_after_last_plan_fn(
    events: &[(u64, Event)],
    pending: Option<String>,
) -> impl Fn(&str) -> bool + '_ {
    let last_plan = events
        .iter()
        .rposition(|(_, e)| matches!(e, Event::ExecutionPlanned { .. }));
    move |id: &str| {
        if pending.as_deref() == Some(id) {
            return true;
        }
        let answered = events
            .iter()
            .rposition(|(_, e)| matches!(e, Event::DecisionAnswered { id: a, .. } if a == id));
        match (answered, last_plan) {
            (Some(a), Some(p)) => a > p,
            (Some(_), None) => true,
            (None, _) => false,
        }
    }
}

/// 決定が unit を止めているか: 止めている決定（[`still_holds`]）が unit を名指しする（[`names_unit`]）か、
/// `needs_decisions` に未回答のものがある。`rows` は節点の決定の行。回答の解放（`decision::release_rows`）とクラスタ job の
/// 終了による再開（`judge_hold`）が同じ規則を使う。
pub(crate) fn held_by_decisions(
    u: &WorkUnitRow,
    rows: &[DecisionRow],
    answered_after_last_plan: &dyn Fn(&str) -> bool,
) -> bool {
    let held = rows.iter().any(|d| {
        still_holds(d, answered_after_last_plan) && names_unit(&d.request.needed_before, u)
    });
    let needs_ok = u.needs_decisions.iter().all(|k| {
        rows.iter()
            .any(|r| r.status == DecisionStatus::Answered && &r.key == k)
    });
    held || !needs_ok
}

/// ADR-0079 付記（2026-12-08）1.: 計画の採用の中で、unit `u` に決定の待ちがあるか（[`held_by_decisions`]）。`rows` は
/// 採用の後の節点の決定の行（この採用で取り下げる行は `withdrawn` にしたもの）。この採用が「次の計画」なので、
/// `replan` と答えた行はもう止めない。
pub(crate) fn held_at_plan_adoption(u: &WorkUnitRow, rows: &[DecisionRow]) -> bool {
    held_by_decisions(u, rows, &|_| false)
}

/// ADR-0079 付記（2026-12-08）1.・3.: 節点 `node_id` の unit `units` のうち、決定の待ちがある（[`held_by_decisions`]。
/// 回答による解放 `decision::release_rows` と同じ規則）ものの id。`pending` → `ready` の昇格と子 task の作成が、行を書く前に
/// 呼ぶ。節点に決定の行が無く、どの unit にも `needs_decisions` が無ければ events を読まない。
pub fn held_unit_ids(
    store: &SqliteStore,
    node_id: TaskId,
    units: &[WorkUnitRow],
) -> Result<BTreeSet<String>, StoreError> {
    let Some(node) = store.get(node_id)? else {
        return Ok(BTreeSet::new());
    };
    let rows: Vec<DecisionRow> = store
        .decisions_list(Some(task_core::tree::root_id_of(&node)))?
        .into_iter()
        .filter(|r| r.task_id == node.id)
        .collect();
    if rows.is_empty() && units.iter().all(|u| u.needs_decisions.is_empty()) {
        return Ok(BTreeSet::new());
    }
    let events = store.events_for(node.id)?;
    let answered_after = answered_after_last_plan_fn(&events, None);
    Ok(units
        .iter()
        .filter(|u| held_by_decisions(u, &rows, &answered_after))
        .map(|u| u.id.clone())
        .collect())
}

/// ADR-0079 付記（2026-12-08）2.: 決定の待ちがある unit `u` を `blocked(decision)` にした行と、その遷移
/// （`from` は `u` の今の状態、理由 [`HOLD_REASON`]）。計画の採用の止め・昇格の止め・決定を出した時点の止め・run の
/// 終わりの止め（[`write_run_end`] の止める形）が同じ形で書く。解放（`decision::release_rows`）は最後の止めの遷移の `from` で戻り先を決める
/// （付記 2026-12-09 5.）。
pub fn hold_row(u: &WorkUnitRow, now: &str) -> (WorkUnitRow, Event) {
    let mut row = u.clone();
    row.status = WorkUnitStatus::Blocked;
    row.blocked_reason = Some(WorkUnitBlockedReason::Decision);
    row.updated_at = now.to_string();
    let event = Event::WorkUnitTransitioned {
        work_unit_id: u.id.clone(),
        key: u.key.clone(),
        from: u.status,
        to: WorkUnitStatus::Blocked,
        reason: HOLD_REASON.to_string(),
        run_id: None,
    };
    (row, event)
}

/// [`hold_row`] の遷移に、止めを起こした run を記す（決定を出した run の止めと、run の終わりの止め。付記 2026-12-09 2.・3.）。
pub fn hold_row_by_run(u: &WorkUnitRow, now: &str, run: &str) -> (WorkUnitRow, Event) {
    let (row, mut event) = hold_row(u, now);
    if let Event::WorkUnitTransitioned { run_id, .. } = &mut event {
        *run_id = Some(run.to_string());
    }
    (row, event)
}

/// ADR-0079 付記（2026-12-09）4.: 人の質問等への回答で `blocked` から戻した行 `resumed`（task-dispatch の
/// `execution_scheduler::resume_after_answer`。`ready` か `needs_continuation`）の書き込み。回答の遷移（[`answer_transition`]）を
/// 残し、決定の待ちがあれば（[`held_rows`]。昇格と同じ規則）止めの遷移（[`hold_row`]。`from` は `resumed` の状態で、解放はそこに
/// 戻る）を続けて積む。書く行と event の列を返し、呼び出し側は 1 回の書き込みで書く。付記（2026-12-10）の後は dispatch gate の
/// 回答の再開はこれを使わない（決定を transaction の外で読むため。[`answer_transition`] と [`write_transitions`] で書く）。
pub fn after_answer(
    store: &SqliteStore,
    node_id: TaskId,
    resumed: WorkUnitRow,
    now: &str,
) -> Result<(WorkUnitRow, Vec<Event>), StoreError> {
    let answer = answer_transition(&resumed);
    let held = held_rows(store, node_id, vec![resumed.clone()])?
        .iter()
        .any(|r| r.status == WorkUnitStatus::Blocked);
    if !held {
        return Ok((resumed, vec![answer]));
    }
    let (row, hold) = hold_row(&resumed, now);
    Ok((row, vec![answer, hold]))
}

/// ADR-0079 付記（2026-12-10）: store の判定の口（[`task_core::store::Judge`]）の中身。writer が書く行 `row`（`ready`・
/// `needs_continuation` の leaf）に決定の待ちがあれば（[`held_by_decisions`]。`ctx` は writer の transaction の中で読んだ
/// 節点の決定の行と events）、止めの遷移（[`hold_row`]。`from` は `row` の状態）を writer の event の後ろに足して `blocked(decision)`
/// の行を返す。それ以外の行・event はそのまま返す。integrate・task の unit は止めない（[`held_rows`] と同じ）。
pub fn judge_hold(
    ctx: &JudgeContext,
    row: WorkUnitRow,
    mut events: Vec<Event>,
) -> (WorkUnitRow, Vec<Event>) {
    if !matches!(
        row.status,
        WorkUnitStatus::Ready | WorkUnitStatus::NeedsContinuation
    ) || matches!(row.kind, WorkUnitKind::Integrate | WorkUnitKind::Task)
    {
        return (row, events);
    }
    let answered_after = answered_after_last_plan_fn(&ctx.events, None);
    if !held_by_decisions(&row, &ctx.decisions, &answered_after) {
        return (row, events);
    }
    let now = crate::decision::rfc3339(time::OffsetDateTime::now_utc());
    let (held, hold) = hold_row(&row, &now);
    events.push(hold);
    (held, events)
}

/// ADR-0079 付記（2026-12-09）4.: 人の質問等への回答で `blocked` から戻した行 `resumed` の回答の遷移（`blocked` → `resumed` の
/// 状態、理由 `answer`。D18 の窓を 0 に戻す）。dispatch gate の回答の再開は `resumed` とこの遷移を [`write_transitions`] で書き、決定の
/// 待ちがあれば [`judge_hold`] が同じ transaction で止めの遷移（`from` は `resumed` の状態）を続けて積む（付記 2026-12-10 3. の表の 9）。
pub fn answer_transition(resumed: &WorkUnitRow) -> Event {
    Event::WorkUnitTransitioned {
        work_unit_id: resumed.id.clone(),
        key: resumed.key.clone(),
        from: WorkUnitStatus::Blocked,
        to: resumed.status,
        reason: "answer".to_string(),
        run_id: None,
    }
}

/// ADR-0079 付記（2026-12-10）1.・3. の表の 7〜9: tick の writer（dispatch gate の昇格 `promote_newly_ready`・回答の再開）の
/// 判定つきの書き込み。`writes`（writer が transaction の外で組んだ遷移）を [`transitions_build`] で 1 つの IMMEDIATE transaction
/// （`SqliteStore::write_tx`）の中で読んだ節点の unit に当てて書く。待ちの判定（[`judge_hold`]）は同じ transaction で読んだ節点の
/// 決定の行と events で行い、transaction の外で読んだ決定では `ready`・`needs_continuation` を書かない。遷移が無ければ何もしない。
pub fn write_transitions(
    store: &SqliteStore,
    node_id: TaskId,
    writes: Vec<(WorkUnitRow, Event)>,
) -> Result<(), StoreError> {
    if writes.is_empty() {
        return Ok(());
    }
    let build = transitions_build(&writes, None);
    store
        .write_tx(|tx| task_core::store::work_units_judge_node_tx(tx, node_id, &build, &judge_hold))
}

/// ADR-0079 付記（2026-12-10）1.: 外で組んだ遷移 `writes`（書き換える行と `WorkUnitTransitioned`）を、書き込みの transaction の中で
/// 読んだ節点の unit に当てる組み立て関数（`task_core::store::work_units_judge_node_tx` の `build`）。外で読んだ行は unit の特定
/// （`work_unit_id`）と行き先（[`carry_transition`]）にだけ使い、遷移の `from` が読んだ状態と違う unit（読みの後に replan・解放・
/// 別の writer が書き換えた行）は行も遷移も書かない。`dependency_ready` の昇格は、読んだ unit の集合でまだ
/// [`task_core::newly_ready`] に当たるものだけ書く。`promote_at` が `Some(now)` なら、当てた遷移があるときだけ、それを当てた後の
/// 読んだ集合で依存の満たされた `pending` の昇格（[`dependency_promotions`]）を足す（統合の完了 `finish_phase_integration`。
/// 統合 WU を done にした集合で次の unit を上げ、Task の遷移と同じ transaction で書く）。[`write_transitions`] が使う。
pub fn transitions_build<'a>(
    writes: &'a [(WorkUnitRow, Event)],
    promote_at: Option<&'a str>,
) -> impl Fn(&[WorkUnitRow]) -> (Vec<WorkUnitRow>, Vec<WorkUnitRow>, Vec<Event>) + 'a {
    move |units: &[WorkUnitRow]| {
        let ready_now = task_core::newly_ready(units);
        let (mut updated, mut events) = (Vec::new(), Vec::new());
        for (row, event) in writes {
            let Event::WorkUnitTransitioned {
                work_unit_id,
                from,
                reason,
                ..
            } = event
            else {
                continue;
            };
            let Some(u) = units
                .iter()
                .find(|u| &u.id == work_unit_id && u.status == *from)
            else {
                continue;
            };
            if reason == "dependency_ready" && !ready_now.contains(&u.id) {
                continue;
            }
            updated.push(carry_transition(u, row));
            events.push(event.clone());
        }
        if let Some(now) = promote_at.filter(|_| !updated.is_empty()) {
            let after: Vec<WorkUnitRow> = units
                .iter()
                .map(|u| updated.iter().find(|r| r.id == u.id).unwrap_or(u).clone())
                .collect();
            let (rows, promoted): (Vec<_>, Vec<_>) =
                dependency_promotions(&after, now).into_iter().unzip();
            updated.extend(rows);
            events.extend(promoted);
        }
        (Vec::new(), updated, events)
    }
}

/// transaction の中で読んだ unit `u` に、外で組んだ遷移の行 `to` の行き先（状態・`blocked_reason`・`updated_at`。`done` への遷移は
/// 統合した commit `integrated_commit` も）だけを当てた行。`running` を離れる行は lease を外す（`execution_scheduler` の `now_wu` と
/// 同じ）。[`transitions_build`]・[`write_run_end_dependents`] が使う。
fn carry_transition(u: &WorkUnitRow, to: &WorkUnitRow) -> WorkUnitRow {
    let mut row = u.clone();
    (row.status, row.blocked_reason) = (to.status, to.blocked_reason);
    row.updated_at = to.updated_at.clone();
    if row.status == WorkUnitStatus::Done {
        row.integrated_commit = to.integrated_commit.clone();
    }
    if row.status != WorkUnitStatus::Running {
        row.clear_lease();
    }
    row
}

/// ADR-0079 付記（2026-12-09）8.・付記（2026-12-10）3. の表の 10: [`hold_promotions`] の形の判定の口（`external_deps::settle_external`
/// が store の判定つきの書き込みに渡す）。`pending` → `ready` に上げる行 `row`（その昇格の遷移が `events` に
/// ある）に決定の待ちがあれば（[`judge_hold`] と同じ規則。`ctx` は writer の transaction の中で読んだ節点の決定の行と events）、
/// 昇格の遷移を `pending` → `blocked`（理由 [`HOLD_REASON`]）に替えて `blocked(decision)` の行を返す（`ready` を記録しない。
/// 解放は `pending` に戻し、次の昇格が上げる）。それ以外の行・event はそのまま返す。
pub fn judge_promotion(
    ctx: &JudgeContext,
    row: WorkUnitRow,
    mut events: Vec<Event>,
) -> (WorkUnitRow, Vec<Event>) {
    let promotion = events.iter().position(|e| {
        matches!(e, Event::WorkUnitTransitioned { work_unit_id, from: WorkUnitStatus::Pending, .. }
            if *work_unit_id == row.id)
    });
    let (held, _) = judge_hold(ctx, row.clone(), Vec::new());
    let (Some(i), WorkUnitStatus::Blocked) = (promotion, held.status) else {
        return (row, events);
    };
    let mut from = row;
    from.status = WorkUnitStatus::Pending;
    let (held, hold) = hold_row(&from, &held.updated_at);
    events[i] = hold;
    (held, events)
}

/// ADR-0079 付記（2026-12-08）3.: `pending` → `ready` に上げる行 `rows` のうち、決定の待ちがある unit
/// （[`held_unit_ids`]。kind が integrate・task の unit は除く: integrate は決定に指されず、task の unit は子の作成で
/// 待つ）を `blocked(decision)` に書き換えて返す（[`hold_promotions`]・[`after_answer`]。run の終わりの `dependency_ready` は
/// 付記 2026-12-10 の後は [`write_run_end_dependents`] が書き込みの transaction の中で判定する）。
pub fn held_rows(
    store: &SqliteStore,
    node_id: TaskId,
    mut rows: Vec<WorkUnitRow>,
) -> Result<Vec<WorkUnitRow>, StoreError> {
    let candidates: Vec<WorkUnitRow> = rows
        .iter()
        .filter(|r| !matches!(r.kind, WorkUnitKind::Integrate | WorkUnitKind::Task))
        .cloned()
        .collect();
    let held = held_unit_ids(store, node_id, &candidates)?;
    for r in rows.iter_mut().filter(|r| held.contains(&r.id)) {
        r.status = WorkUnitStatus::Blocked;
        r.blocked_reason = Some(WorkUnitBlockedReason::Decision);
    }
    Ok(rows)
}

/// ADR-0079 付記（2026-12-08）3.・付記（2026-12-09）8.: [`held_rows`] を `pending` → `ready` の昇格（行と遷移の event）の列に
/// 当てる。止めた行の event は `pending` → `blocked`（理由 [`HOLD_REASON`]）に替え、待ちの無い昇格はそのまま返す。後からの採用の
/// `tree_adopt::prepare_adopt` は、昇格の行をここに通してから昇格と止めを同じ書き込みにする（付記 2026-12-10 の後は、dispatch gate の
/// 昇格は [`promotions`] と [`judge_hold`]、`external_deps::settle_external` は [`judge_promotion`] で、書き込みの transaction の中で
/// 判定する）。初回の人の採用（`tree_adopt::apply_plan_adoptions`）は通さない（同じ採用で
/// 取り下げる決定を見る `tree_plan::plan_hold_writes` が止める。付記 8.）。
pub fn hold_promotions(
    store: &SqliteStore,
    node_id: TaskId,
    promotions: Vec<(WorkUnitRow, Event)>,
) -> Result<Vec<(WorkUnitRow, Event)>, StoreError> {
    let rows = held_rows(
        store,
        node_id,
        promotions.iter().map(|(r, _)| r.clone()).collect(),
    )?;
    Ok(promotions
        .into_iter()
        .zip(rows)
        .map(|((promoted, event), row)| {
            if row.status == WorkUnitStatus::Blocked {
                let mut from = promoted;
                from.status = WorkUnitStatus::Pending;
                hold_row(&from, &row.updated_at)
            } else {
                (row, event)
            }
        })
        .collect())
}

/// ADR-0079 付記「R6-1」D2・付記（2026-12-10）3. の表の 7・8: `units` の中で [`task_core::newly_ready`] に当たる `pending` の unit を
/// `ready` にした行と `WorkUnitTransitioned{dependency_ready}` の列（[`dependency_promotions`]。決定を読まない）と、決定の待ちが
/// あるのに `ready`・`needs_continuation` の unit を止め直す行（[`ready_holds`]。付記 2026-12-09 10. の writer が書いた行）。
/// 昇格の待ちは呼び出し側の判定つきの書き込みが同じ transaction の中で [`judge_hold`] で判定する（dispatch gate の
/// `promote_newly_ready` は [`write_transitions`]、`finish_phase_integration` は統合の完了と同じ transaction）。
pub fn promotions(
    store: &SqliteStore,
    node_id: TaskId,
    units: &[WorkUnitRow],
    now: &str,
) -> Result<Vec<(WorkUnitRow, Event)>, StoreError> {
    let mut writes = dependency_promotions(units, now);
    writes.extend(ready_holds(store, node_id, units, now)?);
    Ok(writes)
}

/// `units` の中で [`task_core::newly_ready`] に当たる `pending` の unit を `ready` にした行と
/// `WorkUnitTransitioned{dependency_ready}` の列。決定を読まない（待ちの規則は呼び出し側が [`hold_promotions`]・
/// `tree_plan::plan_hold_writes`・書き込みの transaction の中の [`judge_hold`] で当てる）。[`promotions`] と `tree_adopt`（初回の人の採用と後からの採用）が使う。
pub fn dependency_promotions(units: &[WorkUnitRow], now: &str) -> Vec<(WorkUnitRow, Event)> {
    task_core::newly_ready(units)
        .iter()
        .filter_map(|id| units.iter().find(|u| &u.id == id))
        .map(|u| {
            let mut row = u.clone();
            row.status = WorkUnitStatus::Ready;
            row.updated_at = now.to_string();
            let event = Event::WorkUnitTransitioned {
                work_unit_id: u.id.clone(),
                key: u.key.clone(),
                from: WorkUnitStatus::Pending,
                to: WorkUnitStatus::Ready,
                reason: "dependency_ready".to_string(),
                run_id: None,
            };
            (row, event)
        })
        .collect()
}

/// ADR-0079 付記（2026-12-08）8.・付記（2026-12-09）10.: `units` の中で `ready`・`needs_continuation` の leaf（kind が
/// integrate・task でない）のうち、決定の待ちがある（[`held_unit_ids`]）unit を `blocked(decision)` に戻す行と遷移（`from` は
/// 今の状態、理由 [`HOLD_REASON`]。解放 `decision::release_rows` はその `from` に戻す）。dispatch の前（dispatch gate の
/// [`promotions`] と並列 WU の 2 本目以降の [`rehold_ready`]。どちらも run と continuation を起こす前）が当てる。頼る writer は
/// 同じ transaction で規則を当てられない次の 3 つだけ: `SqliteStore::recover_work_unit`（持ち主の無い `running` の WU を
/// `ready`・`needs_continuation` に戻す）、credential の再開（`credential_resume::requeue_work_unit`）、repair の行（store の
/// `review_repair_apply`・`delivery_repair_apply`）。採用・replan・`tree_adopt`・`settle_external`・決定を出した時点・run の終わり・
/// 回答の再開・子の done の写しは書く時点で止めるので、ここに頼らない。撤去の条件と責任者は付記 10.。
pub fn ready_holds(
    store: &SqliteStore,
    node_id: TaskId,
    units: &[WorkUnitRow],
    now: &str,
) -> Result<Vec<(WorkUnitRow, Event)>, StoreError> {
    let candidates: Vec<WorkUnitRow> = units
        .iter()
        .filter(|u| {
            matches!(
                u.status,
                WorkUnitStatus::Ready | WorkUnitStatus::NeedsContinuation
            ) && !matches!(u.kind, WorkUnitKind::Integrate | WorkUnitKind::Task)
        })
        .cloned()
        .collect();
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let held = held_unit_ids(store, node_id, &candidates)?;
    Ok(candidates
        .iter()
        .filter(|u| held.contains(&u.id))
        .map(|u| hold_row(u, now))
        .collect())
}

/// ADR-0079 付記（2026-12-08）8.・付記（2026-12-09）10.: 並列 WU の 2 本目以降が unit（`ready` と continuation を待つ
/// `needs_continuation`）を選ぶ前に、節点 `node_id` の unit を読み、[`ready_holds`] を書いて（1 行ずつ）、書いたら読み直した行を返す。
pub fn rehold_ready(store: &SqliteStore, node_id: TaskId) -> Result<Vec<WorkUnitRow>, StoreError> {
    let units = store.work_units_for(node_id)?;
    let now = crate::decision::rfc3339(time::OffsetDateTime::now_utc());
    let holds = ready_holds(store, node_id, &units, &now)?;
    if holds.is_empty() {
        return Ok(units);
    }
    for (row, event) in holds {
        store.work_unit_transition(node_id, row, event)?;
    }
    store.work_units_for(node_id)
}

/// ADR 2026-12-09-worker-decision-reask D2: unit `u` が答えを待っている決定（節点 `node_id` が出した open の行で、
/// [`names_unit`] に当たるか key が `u` の `needs_decisions` にあるもの。[`held_by_decisions`] のうち open の行の部分）を
/// 作成の順に返す。`replan` と答えて次の計画を待つ行は含めない（人に問うことが残っていない）。WorkUnit の run の前置きの
/// 答え待ちの節と、run の `result.json` の出し直しの受け取り（`decision::prepare_worker_decisions` の `waiting`）が使う。
pub fn waiting_decisions(
    store: &SqliteStore,
    node_id: TaskId,
    u: &WorkUnitRow,
) -> Result<Vec<DecisionRow>, StoreError> {
    let Some(node) = store.get(node_id)? else {
        return Ok(Vec::new());
    };
    Ok(store
        .decisions_list(Some(task_core::tree::root_id_of(&node)))?
        .into_iter()
        .filter(|r| {
            r.task_id == node.id
                && r.status == DecisionStatus::Open
                && (names_unit(&r.request.needed_before, u) || u.needs_decisions.contains(&r.key))
        })
        .collect())
}

/// ADR 2026-12-09-worker-decision-reask D4: run の unit `u` が答えを待っている決定（[`waiting_decisions`]）の key。
/// atomic の run（`u` が無い）は空。
pub fn waiting_keys(
    store: &SqliteStore,
    node_id: TaskId,
    u: Option<&WorkUnitRow>,
) -> Result<BTreeSet<String>, StoreError> {
    let Some(u) = u else {
        return Ok(BTreeSet::new());
    };
    Ok(waiting_decisions(store, node_id, u)?
        .into_iter()
        .map(|r| r.key)
        .collect())
}

/// kind task の unit `u` に決定の待ちがあるか（[`held_unit_ids`]）。task-dispatch の `reconcile_tree_units` が子 task の作成の
/// 候補選びに呼ぶ（付記 2026-12-10 3. の表の 17。作成は `tree_child_create` が同じ transaction で unit が `ready` で子が無いことを
/// 確かめる）。子の done の写しの判定には使わない（[`write_child_mirror`] が書き込みの transaction の中で判定する）。
pub fn is_held(store: &SqliteStore, node_id: TaskId, u: &WorkUnitRow) -> Result<bool, StoreError> {
    Ok(!held_unit_ids(store, node_id, std::slice::from_ref(u))?.is_empty())
}

/// ADR-0079 付記（2026-12-10）1.・3. の表の 13: kind task の unit `u`（照合が transaction の外で読んだ候補。判定にも書く行の元にも
/// しない）に子の終端を写す書き込み。1 つの IMMEDIATE transaction（`SqliteStore::write_tx`）で節点の unit・決定の行・events を読み
/// （`task_core::store::work_units_judge_node_tx`）、その中で読んだ `u` の行がまだ `running` で同じ子（`child_task_id`）を持つときだけ、
/// 呼び出し側の写し `mirror`（読んだ行から写しの行と event を組む。`tree::mirror_row` と、子の done なら `head_commit`・
/// `base_commit`・`WorkUnitCommitted`）を書く。写しが `done` で unit に決定の待ちがあれば（[`held_by_decisions`]。[`is_held`] と同じ
/// 規則）、done を写さずに読んだ行を [`hold_row`] で `running` から止める（`child_task_id` は保ち、`head_commit`・`base_commit`・
/// `WorkUnitCommitted` を書かない。付記 2026-12-09 6.。解放は `running` に戻し、次の照合が写す）。戻り値は `Some(true)` が止めた、
/// `Some(false)` が写した、`None` が書かなかった（読みの後に他の writer が unit を書き換えた）。止めに依る副作用（子の branch の
/// commit の取り消し）は、呼び出し側がこの戻り値だけで決める。
pub fn write_child_mirror(
    store: &SqliteStore,
    node_id: TaskId,
    u: &WorkUnitRow,
    mirror: &dyn Fn(&WorkUnitRow) -> (WorkUnitRow, Vec<Event>),
    now: &str,
) -> Result<Option<bool>, StoreError> {
    let written = std::cell::Cell::new(None);
    let running = std::cell::RefCell::new(None::<WorkUnitRow>);
    let build = |units: &[WorkUnitRow]| {
        *running.borrow_mut() = units
            .iter()
            .find(|r| {
                r.id == u.id
                    && r.status == WorkUnitStatus::Running
                    && r.child_task_id == u.child_task_id
            })
            .cloned();
        match running.borrow().as_ref().map(mirror) {
            Some((row, events)) => (Vec::new(), vec![row], events),
            None => (Vec::new(), Vec::new(), Vec::new()),
        }
    };
    let judge = |ctx: &JudgeContext, row: WorkUnitRow, events: Vec<Event>| {
        let answered_after = answered_after_last_plan_fn(&ctx.events, None);
        let held = row.status == WorkUnitStatus::Done
            && held_by_decisions(&row, &ctx.decisions, &answered_after);
        written.set(Some(held));
        match running.borrow().as_ref().filter(|_| held) {
            Some(cur) => {
                let (row, hold) = hold_row(cur, now);
                (row, vec![hold])
            }
            None => (row, events),
        }
    };
    store.write_tx(|tx| task_core::store::work_units_judge_node_tx(tx, node_id, &build, &judge))?;
    Ok(written.get())
}

/// ADR-0079 付記（2026-12-09）3.・付記（2026-12-10）3. の表の 15: 決定を出す側の口（[`write_raised`] が
/// `task_core::store::work_units_judge_node_tx` に渡す組み立て関数の中身）。`units` は決定の書き込みの IMMEDIATE transaction の
/// 中で読んだ節点の unit の行、`events` はその transaction で書く event（`DecisionRequested` を含む）。`DecisionRequested` の
/// `needed_before` が名指しする（[`names_unit`]）unit のうち、まだ走っていないもの（`pending`・`ready`）と continuation を待つもの
/// （`needs_continuation`）を、決定を出した run `run_id` の止め（[`hold_row_by_run`]。`from` は読んだ行の状態）にして返す。
/// integrate の unit、決定を出した leaf 自身（`raiser`。呼び出し側が self の止めで止める）、走っている unit（run の終わりで
/// 止める）、`blocked(*)` の unit（そこから戻る時点で止める。付記 2026-12-09 1.・2.）は止めない。atomic の run（`raiser` が
/// 無い）は unit を止めない。
pub fn raised_holds(
    units: &[WorkUnitRow],
    events: &[Event],
    raiser: Option<&str>,
    run_id: &str,
    now: &str,
) -> Vec<(WorkUnitRow, Event)> {
    let Some(raiser) = raiser else {
        return Vec::new();
    };
    let requested: Vec<&[String]> = events
        .iter()
        .filter_map(|e| match e {
            Event::DecisionRequested { decision } => Some(decision.needed_before.as_slice()),
            _ => None,
        })
        .collect();
    units
        .iter()
        .filter(|u| {
            u.key != raiser
                && u.kind != WorkUnitKind::Integrate
                && matches!(
                    u.status,
                    WorkUnitStatus::Pending
                        | WorkUnitStatus::Ready
                        | WorkUnitStatus::NeedsContinuation
                )
                && requested.iter().any(|n| names_unit(n, u))
        })
        .map(|u| hold_row_by_run(u, now, run_id))
        .collect()
}

/// ADR-0079 D7・付記（2026-12-10）1.・3. の表の 15: worker の run `run_id` が出した決定の要求 `events`（進行の行と
/// `DecisionRequested`）と、それが名指しした他の unit の止め（[`raised_holds`]）を、1 つの IMMEDIATE transaction
/// （`SqliteStore::write_tx`）で書く。止める unit は transaction の中で読んだ節点の行から選ぶ（`work_units_judge_node_tx`）ので、
/// 読みの後に他の thread が `ready` に戻した unit も止め、`superseded` にした行・解放した行を古い行で書き戻さない。止めの遷移は
/// `events` の後ろに積む。`raiser` は決定を出した leaf の key（atomic の run は `None`）。
pub fn write_raised(
    store: &SqliteStore,
    node_id: TaskId,
    events: Vec<Event>,
    raiser: Option<&str>,
    run_id: &str,
) -> Result<(), StoreError> {
    let now = crate::decision::rfc3339(time::OffsetDateTime::now_utc());
    let build = |units: &[WorkUnitRow]| {
        let (updated, holds): (Vec<_>, Vec<_>) = raised_holds(units, &events, raiser, run_id, &now)
            .into_iter()
            .unzip();
        (Vec::new(), updated, [events.clone(), holds].concat())
    };
    store
        .write_tx(|tx| task_core::store::work_units_judge_node_tx(tx, node_id, &build, &judge_hold))
}

/// ADR-0079 付記（2026-12-10）3. の表の 14: run の終わりの書き込みの 2 つの形。`free` は止めない形（走った unit の行と、遷移・
/// `ClusterJobWaitStarted`・`WorkUnitCommitted` の event）、`held` は他の unit の決定の待ちで止める形（task-dispatch の
/// `run_settlement::hold_for_other_decisions` を当てた行と遷移。行き先が止めうる状態のときだけ）。どちらも書き込みの前に副作用なしで組む。
pub struct RunEndForms {
    pub free: (WorkUnitRow, Vec<Event>),
    pub held: Option<(WorkUnitRow, Vec<Event>)>,
}

/// ADR-0079 付記（2026-12-10）1.・3. の表の 14: run の終わりの書き込み。1 つの IMMEDIATE transaction（`SqliteStore::write_tx`）で
/// 節点の決定の行と events を読み（`task_core::store::work_units_judge_node_tx`）、走った unit に決定の待ちがあれば
/// （[`held_by_decisions`]。[`is_held`] と同じ規則）`forms.held`、無ければ `forms.free` を書く。止めたら `true` を返す。止めに依る
/// 副作用（依存の昇格・統合の repair の打ち切り・replan・WU の commit の取り消し）は、呼び出し側がこの戻り値だけで決める。
pub fn write_run_end(
    store: &SqliteStore,
    node_id: TaskId,
    forms: RunEndForms,
) -> Result<bool, StoreError> {
    let held = std::cell::Cell::new(false);
    let RunEndForms { free, held: hold } = forms;
    let build = |_: &[WorkUnitRow]| (Vec::new(), vec![free.0.clone()], free.1.clone());
    let judge = |ctx: &JudgeContext, row: WorkUnitRow, events: Vec<Event>| {
        let answered_after = answered_after_last_plan_fn(&ctx.events, None);
        match &hold {
            Some(h) if held_by_decisions(&row, &ctx.decisions, &answered_after) => {
                held.set(true);
                h.clone()
            }
            _ => (row, events),
        }
    };
    store.write_tx(|tx| task_core::store::work_units_judge_node_tx(tx, node_id, &build, &judge))?;
    Ok(held.get())
}

/// ADR-0079 付記（2026-12-10）3. の表の 14: [`write_run_end`] が止めなかった run の終わりの依存の伝播（`rows`: 失敗の伝播の
/// `blocked(dependency_failed)` と昇格の `ready`。外で組んだ行）を、1 つの IMMEDIATE transaction で書く。行は transaction の中で読んだ
/// unit のうちまだ `pending` のものから組み（状態・`blocked_reason`・`updated_at` だけを写す。`pending` でない unit は書かない）、
/// 昇格は [`judge_promotion`] で判定する（待ちがあれば `pending` → `blocked(decision)`）。
pub fn write_run_end_dependents(
    store: &SqliteStore,
    node_id: TaskId,
    rows: &[WorkUnitRow],
) -> Result<(), StoreError> {
    let build = |units: &[WorkUnitRow]| {
        let (mut updated, mut events) = (Vec::new(), Vec::new());
        for r in rows {
            let Some(u) = units
                .iter()
                .find(|u| u.id == r.id && u.status == WorkUnitStatus::Pending)
            else {
                continue;
            };
            let row = carry_transition(u, r);
            let reason = match r.blocked_reason {
                Some(_) => "dependency_failed",
                None => "dependency_ready",
            };
            events.push(Event::WorkUnitTransitioned {
                work_unit_id: u.id.clone(),
                key: u.key.clone(),
                from: WorkUnitStatus::Pending,
                to: r.status,
                reason: reason.to_string(),
                run_id: None,
            });
            updated.push(row);
        }
        (Vec::new(), updated, events)
    };
    let judge = |ctx: &JudgeContext, row: WorkUnitRow, events: Vec<Event>| match row.status {
        WorkUnitStatus::Ready => judge_promotion(ctx, row, events),
        _ => (row, events),
    };
    store.write_tx(|tx| task_core::store::work_units_judge_node_tx(tx, node_id, &build, &judge))
}
