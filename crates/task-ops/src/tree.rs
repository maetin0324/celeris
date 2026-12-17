//! ADR-0079 §7 R1b: 計画（plan/3）の kind task の unit から子 task を作る・子の状態を unit に写す、の
//! 決定的な部品（LLM なし。ADR-0079 D16）。
//!
//! - [`build_child_task`]: unit の spec と親から子 task を組み立てる（D4 (4)。挿入は
//!   `SqliteStore::tree_child_create` が 1 トランザクションで行う）。
//! - [`check_task_unit_repos`]: kind task の unit の `repos` が親の repos の部分集合か（R1a からの持ち越し）。
//! - [`unit_mirror`]: 子の状態 → unit の状態（D4 (5)）。[`mirror_row`]: その状態を写す行と遷移。
//! - [`answered_decisions`] / [`child_objective`]: 子の `objective` の末尾に足す固定の書式（D4 (4)・D7）。
//!
//! - Phase R2a: [`tree_counters`]（木の上限に照らす数を store から集める。D3）、[`decision_path`]
//!   （決定の要求の path。D7）、[`open_decision`]（同じ key の未回答の決定が木にあるか）。
//!
//! I/O は `SqliteStore` の読み取りだけ。

use task_core::{
    DecisionRow, DecisionStatus, DelegateTask, Event, ExecutionPlanSpec, GenreSpec, ParentUnit,
    PlanUnitSpec, RoleSpec, SqliteStore, Status, Task, TaskId, TreeInfo, WorkUnitRow,
    WorkUnitStatus,
};
use time::OffsetDateTime;

use crate::OpsError;

/// 子の `objective` の末尾に足す「木の中の位置」の見出し（固定）。
pub const TREE_PATH_HEADING: &str = "## 木の中の位置（ADR-0079 D4）";
/// 子の `objective` の末尾に足す「人の決定」の見出し（固定。ADR-0079 D7）。
pub const DECISIONS_HEADING: &str = task_core::decision::DECISIONS_HEADING;

/// D4 (5): 子 task の状態から決まる unit の状態と `WorkUnitTransitioned.reason`。子が非終端（走っている・
/// 待っている・人の入力を待つ `blocked` を含む）なら `None`（unit は `running` のまま。子の質問・決定は
/// 子の側で受信箱に出る）。
///
/// 子の `cancelled` も unit を **`failed`** にする（ADR-0079 付記「R1b 実装時の逸脱・明確化」2.:
/// `cancelled` の unit は計画の実行から外れる〈`is_active` でない〉ので、段階が黙って完了してしまう。
/// 失敗として残せば段階は完了せず、親は既存の失敗の経路〈replan〉に入る）。
pub fn unit_mirror(child_status: Status) -> Option<(WorkUnitStatus, &'static str)> {
    match child_status {
        Status::Done => Some((WorkUnitStatus::Done, "child_done")),
        Status::Failed => Some((WorkUnitStatus::Failed, "child_failed")),
        Status::Cancelled => Some((WorkUnitStatus::Failed, "child_cancelled")),
        Status::Draft | Status::Ready | Status::Running | Status::Blocked | Status::Reviewing => {
            None
        }
    }
}

/// D4 (5)・D6（Phase R1c）: `running` の kind task の unit `u` に子の終端（[`unit_mirror`] の `(to, reason)`）を写す行と遷移（lease を
/// 外し、理由を消す）。`commit` は子の done の時点の子のブランチ・その HEAD・子の基点（`task_core::tree::child_base_commit`）で、
/// あれば HEAD を unit の `head_commit`、基点を `base_commit` に残し、`WorkUnitCommitted` を足す（同じ transaction で書く）。子の
/// branch に git で触れる commit は呼び出し側（task-dispatch の `reconcile_tree_units`）が作る。子の done の時点で unit に決定の
/// 待ちがあれば、`decision::hold::write_child_mirror` がこの行を書かずに `hold_row` で止める（ADR-0079 付記 2026-12-09 6.・
/// 付記 2026-12-10 3. の表の 13）。
pub fn mirror_row(
    u: &WorkUnitRow,
    (to, reason): (WorkUnitStatus, &str),
    commit: Option<(String, String, Option<String>)>,
    now: &str,
) -> (WorkUnitRow, Vec<Event>) {
    let mut row = u.clone();
    row.status = to;
    row.blocked_reason = None;
    row.clear_lease();
    row.updated_at = now.to_string();
    let mut events = vec![Event::WorkUnitTransitioned {
        work_unit_id: u.id.clone(),
        key: u.key.clone(),
        from: u.status,
        to,
        reason: reason.to_string(),
        run_id: None,
    }];
    if let Some((branch, head, base)) = commit {
        (row.head_commit, row.base_commit) = (Some(head.clone()), base.clone());
        events.push(Event::WorkUnitCommitted {
            work_unit_id: u.id.clone(),
            key: u.key.clone(),
            branch,
            base,
            commit: head,
        });
    }
    (row, events)
}

/// 親の「実効の」repos（親が持てばそれ、無ければ案件の primary。子の既定と同じ規則。ADR-0043 D2）の名前。
pub fn parent_repo_names(store: &SqliteStore, parent: &Task) -> Result<Vec<String>, OpsError> {
    if !parent.repos.is_empty() {
        return Ok(parent.repos.iter().map(|r| r.name.clone()).collect());
    }
    let project_repos = crate::delegate::project_repos(store, parent)?;
    Ok(project_repos
        .iter()
        .find(|r| r.is_primary)
        .map(|r| vec![r.name.clone()])
        .unwrap_or_default())
}

/// ADR-0079 D2 / D4 (4)（R1a からの持ち越し）: 計画のすべての kind task の unit について、`repos` が
/// 親の repos の部分集合か。外れていれば `Err`（計画の採用を不正な試行として扱う文言）。
pub fn check_task_unit_repos(
    store: &SqliteStore,
    parent: &Task,
    spec: &ExecutionPlanSpec,
) -> Result<(), String> {
    let names = parent_repo_names(store, parent).map_err(|e| e.to_string())?;
    for unit in spec.units.iter().filter(|u| u.is_task()) {
        if let Some(bad) = unit.repos.iter().find(|r| !names.iter().any(|n| n == *r)) {
            return Err(format!(
                "unit {}: repos {bad:?} is not one of the parent's repos [{}] (a child task's repos must be a subset of its parent's; ADR-0079 D2)",
                unit.key,
                names.join(", ")
            ));
        }
    }
    Ok(())
}

/// D7: `keys` の決定のうち、`task_id` の節点が出して回答済みのもの（`keys` の順）。1 つでも回答が
/// 無ければ `None`（その unit はまだ待つ）。
pub fn answered_decisions(
    store: &SqliteStore,
    task_id: TaskId,
    keys: &[String],
) -> Result<Option<Vec<DecisionRow>>, OpsError> {
    if keys.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let rows = store.decisions_list(None)?;
    let mut out = Vec::with_capacity(keys.len());
    for key in keys {
        match rows
            .iter()
            .filter(|r| r.task_id == task_id && &r.key == key)
            .find(|r| r.status == DecisionStatus::Answered)
        {
            Some(r) => out.push(r.clone()),
            None => return Ok(None),
        }
    }
    Ok(Some(out))
}

/// 親から root までを辿った祖先（root が先頭、`parent` が末尾）。`Task.tree.parent_unit` を辿る
/// （`tree` の無い task は root）。64 hop で打ち切る。
pub fn ancestors_with_self(store: &SqliteStore, parent: &Task) -> Result<Vec<Task>, OpsError> {
    let mut chain = vec![parent.clone()];
    let mut current = parent.clone();
    for _ in 0..64 {
        let Some(up) = current
            .tree
            .as_ref()
            .and_then(|t| t.parent_unit.as_ref())
            .map(|u| u.task_id)
        else {
            break;
        };
        match store.get(up)? {
            Some(t) => {
                chain.push(t.clone());
                current = t;
            }
            None => break,
        }
    }
    chain.reverse();
    Ok(chain)
}

/// ADR-0079 D3（Phase R2a）: 木（`root_id` とその子孫）の上限に照らす数を store の読み取りだけで
/// 集める（`task_core::tree::tree_counters`。run・トークン・定価は `runs` の索引、leaf は `work_units`、
/// replan は `execution_plans` の版の数）。`rates` は単価表に無い model の換算単価（`[budget_rates]`。ADR
/// 2026-11-06-budget-usd-caps D2）。
pub fn tree_counters(
    store: &SqliteStore,
    root_id: TaskId,
    rates: &task_core::pricing::BudgetRates,
) -> Result<task_core::TreeCounters, OpsError> {
    let mut nodes = Vec::new();
    for task in store.tree_tasks(root_id)? {
        nodes.push(task_core::TreeNodeFacts {
            task_id: task.id,
            depth: task_core::tree::depth_of(&task),
            runs: store.runs_for_task(task.id)?,
            work_units: store.work_units_for(task.id)?,
            plan_versions: u32::try_from(store.execution_plan_list(task.id)?.len())
                .unwrap_or(u32::MAX),
        });
    }
    Ok(task_core::tree::tree_counters(Some(root_id), &nodes, rates))
}

/// ADR-0079 D7（Phase R2a）: 決定の要求の `path`（root から `node` まで）。各段は task の id と題名、
/// 次の節点が属する段階（`stage`）、その節点を作った親の unit（`unit`。root は無し）。
pub fn decision_path(
    store: &SqliteStore,
    node: &Task,
) -> Result<Vec<task_core::DecisionPathEntry>, OpsError> {
    let chain = ancestors_with_self(store, node)?;
    let mut out = Vec::with_capacity(chain.len());
    for (i, t) in chain.iter().enumerate() {
        let stage = chain
            .get(i + 1)
            .and_then(|next| next.tree.as_ref())
            .and_then(|tr| tr.parent_unit.as_ref())
            .map(|u| u.stage.clone());
        let unit = t
            .tree
            .as_ref()
            .and_then(|tr| tr.parent_unit.as_ref())
            .map(|u| u.unit_key.clone());
        out.push(task_core::DecisionPathEntry {
            task_id: t.id,
            title: t.title.clone(),
            stage,
            unit,
        });
    }
    Ok(out)
}

/// ADR-0079 D3（Phase R2a）: 木（`root_id`）に同じ `key` の未回答の決定があるか（木の上限の決定は木に
/// 1 件だけ開く。同じ超過で tick ごとに増やさない）。
pub fn open_decision(
    store: &SqliteStore,
    root_id: TaskId,
    key: &str,
) -> Result<Option<DecisionRow>, OpsError> {
    Ok(store
        .decisions_list(Some(root_id))?
        .into_iter()
        .find(|r| r.key == key && r.status == DecisionStatus::Open))
}

/// D4 (4) / D7: 子の `objective`（unit の `objective` の後に、祖先の path と回答済みの決定を固定の書式で）。
/// `ancestors` は root が先頭・親が末尾。`gate_notes` は同じ「人の決定」節に足す途中確認の continue のメモ
/// （`crate::phase_gate::continue_note_lines`。ADR-0074 付記 2026-10-02）。
pub fn child_objective(
    unit: &PlanUnitSpec,
    ancestors: &[Task],
    decisions: &[DecisionRow],
    gate_notes: &[String],
) -> String {
    let mut out = unit.objective.trim_end().to_string();
    out.push_str("\n\n");
    out.push_str(TREE_PATH_HEADING);
    for (i, node) in ancestors.iter().enumerate() {
        // この祖先の中で、次の節点（無ければこの unit）が属する段階。
        let stage = ancestors
            .get(i + 1)
            .and_then(|next| next.tree.as_ref())
            .and_then(|t| t.parent_unit.as_ref())
            .map(|u| u.stage.clone())
            .unwrap_or_else(|| unit.stage.clone());
        out.push_str(&format!(
            "\n- 深さ {}: 「{}」（段階 {stage}）",
            i + 1,
            node.title
        ));
    }
    out.push_str(&format!(
        "\n- 深さ {}: この task「{}」（unit {}）",
        ancestors.len() + 1,
        unit.title,
        unit.key
    ));
    if !decisions.is_empty() || !gate_notes.is_empty() {
        out.push_str("\n\n");
        out.push_str(DECISIONS_HEADING);
        // ADR-0079 D7（Phase R3a）: leaf の前置きの「人の決定」節と同じ 1 行（`task_core::decision::answer_line`）。
        let lines = decisions
            .iter()
            .filter_map(|d| task_core::decision::answer_line(&d.request))
            .chain(gate_notes.iter().cloned());
        for line in lines {
            out.push('\n');
            out.push_str(&line);
        }
    }
    out
}

/// D4 (4): kind task の unit から子 task を組み立てる（挿入はしない）。
///
/// - `parent_id` = 親、`project_id` / `milestone_id` = 親、`kind = execute`、`status = ready`（親の計画が
///   採用済みなので draft を挟まない）、`labels = [child-<key>]`。
/// - `title` / `acceptance` = unit、`objective` = [`child_objective`]。
/// - `genre` / `skills` = unit（無ければ親）、`repos` = unit（親の部分集合。無ければ親と同じ）、
///   `budget` = `max(親, 30 turns / 1,800 秒)`（`task_core::tree::tree_child_budget`。R5b-fix3）、
///   `workspace` = 親（ADR-0062 B2 / D5: 担当が `cluster:<id>` を持たなければ継いだ remote を
///   local に落とす。`task_core::materialize_delegated_logging` の規則をそのまま通す）。ただし親の `Local` が
///   親自身の id なら子は自分の id（[`child_own_workspace`]。R5b-fix3）。
/// - 担当は書かない（matching が決める。ADR-0069 D1）。unit の `features` は `routing.features`（ヒント）。
/// - `tree = {root_id, depth + 1, parent_unit}`（`base_commit` は R1c）。`execution_hint` = `{<unit の gate、
///   無ければ compound>, explicit: true}`（R6-2。R5b-fix3 の「人の計画だけ明示」を改めた。子は最初の dispatch
///   で自分の Complexity Gate を通り、`human/explicit` になる。ADR-0079 D4 (1)）。
///
/// `Err` はこの unit を作れない理由（unit を `failed` にする文言）。
#[allow(clippy::too_many_arguments)]
pub fn build_child_task(
    store: &SqliteStore,
    parent: &Task,
    plan_id: &str,
    unit: &PlanUnitSpec,
    decisions: &[DecisionRow],
    roles: &[RoleSpec],
    genres: &[GenreSpec],
    now: OffsetDateTime,
) -> Result<(Task, Vec<String>), String> {
    if !unit.is_task() {
        return Err(format!("unit {} is not a task unit", unit.key));
    }
    let ops = |e: OpsError| e.to_string();
    // repos ⊆ 親（採用時にも見ているが、親の repos が後から変わった場合の保険）。
    let parent_names = parent_repo_names(store, parent).map_err(ops)?;
    if let Some(bad) = unit
        .repos
        .iter()
        .find(|r| !parent_names.iter().any(|n| n == *r))
    {
        return Err(format!(
            "unit {}: repos {bad:?} is not one of the parent's repos [{}] (ADR-0079 D2)",
            unit.key,
            parent_names.join(", ")
        ));
    }
    let ancestors = ancestors_with_self(store, parent).map_err(ops)?;
    // ADR-0074 付記（2026-10-02）: 前の段の途中確認で人が continue に付けたメモ（D7 の節に同じ形で足す）。
    let gate_notes = crate::phase_gate::continue_note_lines(
        &store.events_for(parent.id).map_err(|e| e.to_string())?,
        &store.work_units_for(parent.id).map_err(|e| e.to_string())?,
        plan_id,
        Some(unit.stage.as_str()),
    );
    let proposal = DelegateTask {
        requirements: unit.requirements.clone(),
        title: unit.title.clone(),
        objective: child_objective(unit, &ancestors, decisions, &gate_notes),
        acceptance: unit.acceptance.clone(),
        role: None,
        genre: unit.genre.clone().or_else(|| parent.genre.clone()),
        depends_on: Vec::new(),
        tier: None,
        assignee: None,
        workspace: None,
    };
    let proposals = [proposal];
    if let Some(Err(e)) = task_core::validate_each(&proposals, genres)
        .into_iter()
        .next()
    {
        return Err(format!("unit {}: {e}", unit.key));
    }
    let org = store.org_list().map_err(|e| e.to_string())?;
    let project_repos = crate::delegate::project_repos(store, parent).map_err(ops)?;
    let home = task_core::home_dir();
    // D4 (4): 子の workspace は親（案件の workspace で上書きしない）。
    let workspace = task_core::WorkspaceContext {
        repos: &project_repos,
        project: None,
        home: home.as_deref(),
    };
    let mut built = task_core::materialize_delegated(
        parent,
        &proposals,
        &[0],
        &org,
        roles,
        genres,
        workspace,
        now,
    );
    let Some(mut child) = built.pop() else {
        return Err(format!(
            "unit {}: the child task could not be built",
            unit.key
        ));
    };
    child.status = Status::Ready;
    // R5b-fix3: 子の予算は `max(親, leaf 1 run の既定 30 turns / 1,800 秒)`（`tree_child_budget`）。
    child.budget = task_core::tree::tree_child_budget(&parent.budget);
    // R6-2: kind task の unit は計画の書き手の明示（unit の `gate`、無ければ compound。書き手を問わない）。
    child
        .routing
        .get_or_insert_with(Default::default)
        .execution_hint = Some(task_core::tree::task_unit_execution_hint(unit.gate));
    child.labels = vec![task_core::child_label(&unit.key)];
    child.skills = if unit.skills.is_empty() {
        parent.skills.clone()
    } else {
        unit.skills.clone()
    };
    task_core::browser::validate_task_requirements(
        &child.skills,
        &child.requirements,
        Some(parent),
    )
    .map_err(|e| format!("unit {}: {e}", unit.key))?;
    // R5b-fix3: 子は自分の作業ディレクトリを持つ（親の `<root>/<parent_id>` を共有しない。R1c 付記 1.）。
    // ADR 2026-10-27-inherited-remote-unassigned-child: 継いだ Remote の降格は、子の skills が決まった
    // ここで 1 回だけ判定する（`materialize_delegated` は skills を空で組むので、そこでの判定を捨てて
    // 親から継いだ値でやり直す。matching の browser の条件が skills を見るため）。
    child.workspace = child_own_workspace(parent, child.id, &parent.workspace);
    if let Some(routing) = child.routing.as_mut() {
        routing.workspace_downgrade = None;
    }
    let downgrades: Vec<String> = task_core::downgrade_inherited_remote(&mut child, false, &org)
        .into_iter()
        .collect();
    if !unit.repos.is_empty() {
        let inherited = workspace.child_repos(parent, &[]);
        child.repos = unit
            .repos
            .iter()
            .filter_map(|name| inherited.iter().find(|r| &r.name == name).cloned())
            .collect();
    }
    if let Some(features) = unit
        .features
        .clone()
        .and_then(|v| serde_json::from_value::<task_core::TaskFeatureHints>(v).ok())
        .filter(|f| !f.is_empty())
    {
        child.routing.get_or_insert_with(Default::default).features = Some(features);
    }
    child.tree = Some(TreeInfo::child_of(
        parent,
        ParentUnit {
            task_id: parent.id,
            plan_id: plan_id.to_string(),
            unit_key: unit.key.clone(),
            stage: unit.stage.clone(),
            attempt: 1,
        },
        None,
    ));
    Ok((child, downgrades))
}

/// R5b-fix3: 子 task の作業場所。親の `Local` の `path` が親自身の id（= 既定の `<root>/<parent_id>`）なら、
/// 子は自分の id（`<root>/<child_id>`）にする（`mode` は親のまま）。それ以外（案件のリポジトリを指す
/// `Local` の絶対パス・`Remote`）は継いだ値をそのまま使う。
pub fn child_own_workspace(
    parent: &Task,
    child_id: task_core::TaskId,
    inherited: &task_core::WorkspaceSpec,
) -> task_core::WorkspaceSpec {
    match inherited {
        task_core::WorkspaceSpec::Local { path, mode }
            if path.as_os_str().is_empty()
                || *path == std::path::Path::new(&parent.id.to_string()) =>
        {
            task_core::WorkspaceSpec::Local {
                path: std::path::PathBuf::from(child_id.to_string()),
                mode: *mode,
            }
        }
        other => other.clone(),
    }
}

/// ADR-0079 D9（Phase R2b）: 子 task の失敗の要約（親の replan の planner に渡す・基盤の失敗の再試行を決める）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildFailure {
    /// `classify_task_failure` の分類（子の `cancelled` は常に work。R1b 付記 2.）。
    pub class: crate::derive::FailureClass,
    /// 人が読む 1 行の理由（最終レビューの不合格の理由、worker の失敗の要約、基盤の失敗の文言）。
    pub reason: String,
    /// 子の最後の checkpoint の要約（`completed` / `known_failures` / `next_action`。無ければ `None`）。
    pub checkpoint: Option<String>,
}

/// 文字数で切る（`…` を足す）。
fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect::<String>() + "…"
    }
}

/// D9（Phase R2b）: 子 task の失敗を分類し、最後の checkpoint を要約する（store の読み取りだけ）。
pub fn child_failure(store: &SqliteStore, child: &Task) -> Result<ChildFailure, OpsError> {
    let events = store.events_for(child.id)?;
    let (class, reason) = if child.status == Status::Cancelled {
        let why = events
            .iter()
            .rev()
            .find_map(|(_, e)| match e {
                task_core::Event::Transitioned {
                    to: Status::Cancelled,
                    reason,
                    ..
                } => Some(reason.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "cancel".to_string());
        (
            crate::derive::FailureClass::Work,
            format!("子 task が中止された（{why}）"),
        )
    } else {
        crate::derive::classify_task_failure(&events)
    };
    let checkpoint = store
        .runs_for_task(child.id)?
        .into_iter()
        .rev()
        .find_map(|r| r.checkpoint)
        .map(|cp| {
            let mut parts = Vec::new();
            if !cp.completed.is_empty() {
                parts.push(format!("completed: {}", cp.completed.join("; ")));
            }
            let failures: Vec<String> = cp.known_failures.iter().map(|f| f.what.clone()).collect();
            if !failures.is_empty() {
                parts.push(format!("known failures: {}", failures.join("; ")));
            }
            if !cp.next_action.is_empty() {
                parts.push(format!("next: {}", cp.next_action));
            }
            clip(&parts.join(" / "), 600)
        })
        .filter(|s| !s.is_empty());
    Ok(ChildFailure {
        class,
        reason: clip(&reason, 400),
        checkpoint,
    })
}

/// D9（Phase R2b）: 親の events で、同じ unit から作った子の数（`ChildTaskCreated{unit_key}`。次の子の attempt は
/// これ + 1）。replan で key を変えた unit は別に数える。
pub fn child_attempts(events: &[(u64, task_core::Event)], unit_key: &str) -> u32 {
    events
        .iter()
        .filter(|(_, e)| {
            matches!(e, task_core::Event::ChildTaskCreated { unit_key: k, .. } if k == unit_key)
        })
        .count() as u32
}

/// D9（Phase R2b）: 子が基盤の失敗で終わり、同じ unit から子を作り直したときの `WorkUnitTransitioned.reason`
/// （`running → running`）。
pub const CHILD_INFRA_RETRY_REASON: &str = "child_infra_retry";
/// D9（Phase R2b）: 基盤の失敗の作り直しも失敗して unit を `blocked(infra)` にしたときの reason。
pub const CHILD_INFRA_FAILED_REASON: &str = "child_infra_failed";

/// ADR 2026-12-16-blocked-infra-unit-retry D2: 人が `blocked(infra)` の unit をやり直したときの reason（`blocked → running`）。
pub const CHILD_INFRA_MANUAL_RETRY_REASON: &str = "child_infra_manual_retry";
/// 同 ADR D4: `blocked(infra)` の unit の子が直接 rereview・reopen され、unit が子を追ったときの reason（`blocked → running`）。
pub const CHILD_RESUMED_REASON: &str = "child_resumed";

/// D9（Phase R2b）: 直近の `ExecutionPlanned`（replan の版）より後で、この unit の子を基盤の失敗で作り直した回数
/// （`WorkUnitTransitioned{reason: child_infra_retry}`）。replan で窓を作り直す（ADR-0072 D17 と同じ考え方）。
pub fn child_infra_retries(events: &[(u64, task_core::Event)], work_unit_id: &str) -> u32 {
    transitions_in_plan(events, work_unit_id, CHILD_INFRA_RETRY_REASON)
}

/// ADR 2026-12-16-blocked-infra-unit-retry D5: 同じ窓で、この unit が `blocked(infra)` になった回数。1 以上なら自動の上限は使い切って
/// いて、その後の子の基盤の失敗は自動でやり直さない。
pub fn child_infra_blocks(events: &[(u64, task_core::Event)], work_unit_id: &str) -> u32 {
    transitions_in_plan(events, work_unit_id, CHILD_INFRA_FAILED_REASON)
}

/// 直近の `ExecutionPlanned` より後の、この unit の `reason` の遷移の数。
fn transitions_in_plan(
    events: &[(u64, task_core::Event)],
    work_unit_id: &str,
    reason: &str,
) -> u32 {
    let since = events
        .iter()
        .rposition(|(_, e)| matches!(e, task_core::Event::ExecutionPlanned { .. }))
        .map(|i| i + 1)
        .unwrap_or(0);
    events[since..]
        .iter()
        .filter(|(_, e)| {
            matches!(e, task_core::Event::WorkUnitTransitioned { work_unit_id: id, reason: r, .. }
                if id == work_unit_id && r == reason)
        })
        .count() as u32
}

/// ADR-0072 D14 の「1 回だけ再試行」の進捗の文言（dispatcher が planner の計画を拒否してもう一度試すときに残す）。
/// Phase R3b: 生存確認と dispatch の両方が「再試行が約束されている」ことをここから読む。
pub const PLANNER_RETRY_PREFIX: &str = "計画を採用できませんでした（";
/// [`PLANNER_RETRY_PREFIX`] の末尾。
pub const PLANNER_RETRY_SUFFIX: &str = "）。もう一度だけ試します。";

/// ADR-0079 D10 / R3a 付記 15.（Phase R3b）: 直近の計画の採用より後に、planner の試行が拒否されて「もう一度だけ
/// 試します」が残り、その後に planner run がまだ始まっていない（= 次の run は planner の再試行）。人の replan の
/// 依頼（`ExecutionHintSet{replan: true}`）は 1 回目の試行の `Transitioned{to: running}` で消費されるので、この印が
/// 無いと 2 回目の試行が起きない（R3a で見つけた既存の挙動）。
pub fn planner_retry_pending(events: &[(u64, task_core::Event)]) -> bool {
    let since = events
        .iter()
        .rposition(|(_, e)| matches!(e, task_core::Event::ExecutionPlanned { .. }))
        .map(|i| i + 1)
        .unwrap_or(0);
    for (_, e) in events[since..].iter().rev() {
        match e {
            task_core::Event::WorkerStarted {
                role: Some(task_core::RunRole::Planner),
                ..
            } => return false,
            task_core::Event::WorkerProgress {
                msg, kind: None, ..
            } if msg.starts_with(PLANNER_RETRY_PREFIX) && msg.ends_with(PLANNER_RETRY_SUFFIX) => {
                return true;
            }
            // ADR 2026-11-24-planner-supply-failure-cooldown D2: 供給側の失敗で終わった planner run は試行に数えず、
            // 次の run で planner を起こし直す（replan の依頼は 1 回目の dispatch で消費済み）。
            e if is_supply_failed_planner_finish(e) => return true,
            _ => {}
        }
    }
    false
}

/// ADR 2026-11-24-planner-supply-failure-cooldown D2: 供給側の失敗（認証の失敗・枠切れ・throttle）で終わり、計画の試行に
/// 数えなかった planner run の `WorkerFinished`（`end` が `HarnessError{Supply}`）か。上限に達して不正な試行に数えた
/// 供給側の失敗は `end` を `Supply` にしないので、ここに入らない。
pub fn is_supply_failed_planner_finish(e: &task_core::Event) -> bool {
    matches!(
        e,
        task_core::Event::WorkerFinished {
            role: Some(task_core::RunRole::Planner),
            end: Some(SUPPLY_FAILED_END),
            ..
        }
    )
}

/// [`is_supply_failed_planner_finish`] の run を `run_id` で引く（計画の試行の数から外す）。
pub fn planner_run_supply_failed(events: &[(u64, task_core::Event)], run_id: &str) -> bool {
    events.iter().any(|(_, e)| {
        is_supply_failed_planner_finish(e)
            && matches!(e, task_core::Event::WorkerFinished { run_id: r, .. } if r == run_id)
    })
}

/// ADR 2026-11-24-planner-supply-failure-cooldown D2: 供給側の失敗で終わり試行に数えなかった run の `WorkerFinished.end`
/// （planner と side review の run）。
pub const SUPPLY_FAILED_END: task_core::RunEnd = task_core::RunEnd::HarnessError {
    class: task_core::HarnessErrorClass::Supply,
};

/// Phase F5-fix3: replan の planner が 2 回とも不正だったときの質問の文面（[`planner_rejections_since_last_plan`] が
/// 同じ定数で理由を取り出す）。
pub const PLANNER_BLOCKED_PREFIX: &str = "計画を直せませんでした（";
pub const PLANNER_BLOCKED_SUFFIX: &str = "）。予算を増やして続ける／人が計画を書き直す\n（PUT /tasks/{id}/execution-plan）／中止のいずれかを選んでください。";

pub fn planner_retry_message(reason: &str) -> String {
    format!("{PLANNER_RETRY_PREFIX}{reason}{PLANNER_RETRY_SUFFIX}")
}

/// ADR 2026-11-24-planner-supply-failure-cooldown D2: 供給側の失敗で終わった planner run の進捗の文（計画の拒否の理由
/// ではないので `PLANNER_RETRY_PREFIX` を使わない。次の planner の「前の試行の拒否の理由」に入れない）。
pub fn planner_supply_requeue_message(message: &str) -> String {
    format!(
        "planner の run が供給側の失敗で終わりました（{message}）。計画の試行には数えず、使える account で planner を起こし直します。"
    )
}

pub fn planner_blocked_question(reason: &str) -> String {
    format!("{PLANNER_BLOCKED_PREFIX}{reason}{PLANNER_BLOCKED_SUFFIX}")
}

/// Phase F5-fix3: 直近の `ExecutionPlanned`（無ければ最初）より後で、daemon が planner の計画を拒否した
/// 理由（`planner_retry_message` / `planner_blocked_question` の進捗から、古い順・重複なし）。次の
/// planner run のプロンプトに「前の計画はこの理由で拒否された」として渡す（純粋関数）。
pub fn planner_rejections_since_last_plan(events: &[(u64, task_core::Event)]) -> Vec<String> {
    let since = events
        .iter()
        .rposition(|(_, e)| matches!(e, task_core::Event::ExecutionPlanned { .. }))
        .map(|i| i + 1)
        .unwrap_or(0);
    let mut out: Vec<String> = Vec::new();
    for (_, e) in &events[since..] {
        let task_core::Event::WorkerProgress {
            msg, kind: None, ..
        } = e
        else {
            continue;
        };
        let reason = msg
            .strip_prefix(PLANNER_RETRY_PREFIX)
            .and_then(|r| r.strip_suffix(PLANNER_RETRY_SUFFIX))
            .or_else(|| {
                msg.strip_prefix(PLANNER_BLOCKED_PREFIX)
                    .and_then(|r| r.strip_suffix(PLANNER_BLOCKED_SUFFIX))
            });
        if let Some(reason) = reason
            && !out.iter().any(|r| r == reason)
        {
            out.push(reason.to_string());
        }
    }
    out
}

/// ADR-0079 D7（Phase R3a）: 節点の events で、`plan_invalid` の決定への最後の回答（`DecisionAnswered`）の位置
/// （planner の試行の窓を開け直す境目）。
pub fn plan_invalid_answer_position(events: &[(u64, task_core::Event)]) -> Option<usize> {
    let ids: std::collections::BTreeSet<&str> = events
        .iter()
        .filter_map(|(_, e)| match e {
            task_core::Event::DecisionRequested { decision }
                if decision.kind == task_core::DecisionKind::PlanInvalid =>
            {
                Some(decision.id.as_str())
            }
            _ => None,
        })
        .collect();
    events.iter().rposition(
        |(_, e)| matches!(e, task_core::Event::DecisionAnswered { id, .. } if ids.contains(id.as_str())),
    )
}

/// ADR-0079 D7（Phase R3a）: 最後の計画の採用の後に `plan_invalid` へ「replan」で答えた人の note（planner に
/// 渡す。無ければ `None`）。
pub fn plan_invalid_replan_note(events: &[(u64, task_core::Event)]) -> Option<String> {
    let idx = plan_invalid_answer_position(events)?;
    let last_plan = events
        .iter()
        .rposition(|(_, e)| matches!(e, task_core::Event::ExecutionPlanned { .. }));
    if last_plan.is_some_and(|p| p > idx) {
        return None;
    }
    match &events[idx].1 {
        task_core::Event::DecisionAnswered {
            option, note, by, ..
        } if task_core::answer_effect(task_core::DecisionKind::PlanInvalid, option)
            == task_core::DecisionEffect::Replan =>
        {
            Some(
                match note.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                    Some(n) => format!(
                        "人の指示（{by}、plan_invalid の決定への回答 replan）: {n} — 前の試行の拒否の理由を踏まえ、この指示に従って計画を書き直してください"
                    ),
                    None => format!(
                        "人（{by}）が plan_invalid の決定に replan と答えました。前の試行の拒否の理由を直して計画を書き直してください"
                    ),
                },
            )
        }
        _ => None,
    }
}

/// ADR-0079 D10（Phase R3b）: 計画を持つ節点の次の run が planner になるか（人の replan の依頼・途中確認の
/// replan・不正な試行の後の再試行）。生存確認の「走れる」の 1 つ。
pub fn planner_pending(events: &[(u64, task_core::Event)]) -> bool {
    crate::regate::pending_replan_request(events).is_some()
        || crate::phase_gate::last_transition_reason(events)
            == Some(task_core::PhaseResumeMode::Replan.name())
        || planner_retry_pending(events)
}

/// ADR-0079 D10（Phase R3b）: 木の 1 節点の生存確認の事実を store の読み取りだけで集める（判定は
/// `task_core::tree::liveness`）。`eligible` は `ready_tasks` が返すか、`replans_left` は節点の replan の余地
/// （回答の余裕込み。dispatcher が決める）。`child_slot_limit` は実効の `max_parallel_child_tasks`（ADR
/// 2026-11-24-paused-children-free-child-slots D4: 枠を待つ unit を dispatcher の子の生成と同じ規則で決める）。`reader` は
/// `task:` 依存の取り込みの読み（ADR 2026-12-13-tick-git-nfs-stall §21。dispatcher の worker の答え）。
pub fn node_liveness_facts(
    store: &SqliteStore,
    task: &Task,
    eligible: bool,
    replans_left: bool,
    child_slot_limit: usize,
    reader: crate::dep_integration::DepReader<'_>,
) -> Result<task_core::NodeLivenessFacts, OpsError> {
    use task_core::decision::{NEEDED_BEFORE_SELF, NEEDED_BEFORE_STAGE_PREFIX};
    let events = store.events_for(task.id)?;
    let active_plan = store.execution_plan_active(task.id)?;
    let has_plan = active_plan.is_some();
    // ADR-0074「F5-fix8 実装時の明確化」: 有効な計画が採用の後に最終レビューの判定を既に受けたか。
    let plan_reviewed = active_plan
        .as_ref()
        .is_some_and(|p| !task_core::plan_awaits_final_review(&events, &p.id));
    let root_id = task_core::tree::root_id_of(task);
    let open: Vec<DecisionRow> = store
        .decisions_list(Some(root_id))?
        .into_iter()
        .filter(|d| d.status == DecisionStatus::Open)
        .collect();
    let mine: Vec<&DecisionRow> = open.iter().filter(|d| d.task_id == task.id).collect();
    let open_self_decision = mine
        .iter()
        .any(|d| d.needed_before.iter().any(|n| n == NEEDED_BEFORE_SELF));
    let tree_limit_decision_open = open.iter().any(|d| {
        d.kind == task_core::DecisionKind::Limit
            && task_core::TreeLimitKind::from_decision_key(&d.key)
                .is_some_and(|k| k.is_tree_wide() && k.is_run_time())
    });
    let rows = store.work_units_for(task.id)?;
    // ADR 2026-10-23-stage-order-and-plan-stall D5: 子 task（`child:`）の依存は上の unit の事実で名指しの待ちに
    // なるので空で渡す（`plan_stall` は未完の `child:` 依存があれば None）。未回答の決定は節点の決定で先に見る。
    let plan_stalled = if has_plan {
        task_core::plan_stall(&rows, &Default::default(), &[]).map(|s| s.detail)
    } else {
        None
    };
    // ADR 2026-11-11-unit-task-dependencies D3・D5: pending の unit の `task:` 依存（dispatcher と同じ解決と同じ読み）。
    let task_deps = crate::unit_task_deps::resolve_pending_units(store, task, &rows, reader)?;
    let mut units = Vec::new();
    // ADR 2026-11-24-paused-children-free-child-slots D1: 自分で一時停止した子（枠に数えない）。
    let mut self_paused = std::collections::BTreeSet::new();
    for u in &rows {
        let child = if u.kind == task_core::WorkUnitKind::Task {
            match u.child_task_id.as_deref() {
                Some(raw) => match raw.parse::<TaskId>() {
                    Ok(id) => {
                        let child = store.get(id)?;
                        if child.as_ref().is_some_and(|c| c.paused_at.is_some()) {
                            self_paused.insert(id);
                        }
                        Some((id, child.map(|c| c.status)))
                    }
                    Err(_) => None,
                },
                None => None,
            }
        } else {
            None
        };
        let stage_ref = u
            .phase
            .as_deref()
            .map(|p| format!("{NEEDED_BEFORE_STAGE_PREFIX}{p}"));
        let waits_on_open_decision = mine.iter().any(|d| {
            d.needed_before
                .iter()
                .any(|n| n == &u.key || stage_ref.as_deref() == Some(n.as_str()))
                || u.needs_decisions.iter().any(|k| k == &d.key)
        });
        units.push(task_core::LivenessUnitFacts {
            key: u.key.clone(),
            kind: u.kind,
            status: u.status,
            blocked_reason: u.blocked_reason,
            child,
            waits_on_open_decision,
            waits_on_child_dep: u.status == task_core::WorkUnitStatus::Pending
                && u.depends_on
                    .iter()
                    .any(|d| d.starts_with(task_core::CHILD_DEP_PREFIX)),
            task_dependency: task_deps.cause_of(&u.key),
        });
    }
    Ok(task_core::NodeLivenessFacts {
        task_id: task.id,
        status: task.status,
        last_reason: crate::phase_gate::last_transition_reason(&events).map(str::to_string),
        leased: task.lease.is_some(),
        eligible,
        has_plan,
        // ADR-0074「F5-fix8 実装時の明確化」: 人の replan の依頼・途中確認の replan は `max_replans` の余地が
        // あるときだけ planner を起こす（使い切っていれば dispatcher は今の計画のまま進む）。不正な試行の後の
        // 再試行の約束は余地に関わらず起きる。
        planner_pending: has_plan
            && (planner_retry_pending(&events) || (replans_left && planner_pending(&events))),
        open_self_decision,
        tree_limit_decision_open,
        replans_left,
        plan_reviewed,
        plan_stalled,
        child_slot_waiting: task_core::wait::child_slot_wait(&rows, &self_paused, child_slot_limit)
            .map(|w| w.unit_keys)
            .unwrap_or_default(),
        units,
    })
}

#[cfg(test)]
mod tests;
