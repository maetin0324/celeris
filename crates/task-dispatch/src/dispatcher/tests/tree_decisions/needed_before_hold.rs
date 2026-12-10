//! ADR-0079 付記（2026-12-08）: open の決定の `needed_before` に挙がった unit は、決定の出どころを問わず、状態を
//! 書き直す経路（人・CoS の replan、段の途中確認の continue、依存の解決）の後も `ready`・`running` にならない。
//! 本番（task 01M985CY47M9DDTT43VJNZPJYG、2026-12-08）では、worker が出した決定の待ちを人・CoS の PUT の replan が
//! `blocked(decision)` → `pending` に戻し、段の continue の後の昇格（`dependency_ready`）が決定を見ずに `ready` にして
//! dispatch した。既存の試験（`worker_declared_decisions` など）は replan を挟まないので、これを検出できない。
//! 人の replan は `PUT /tasks/{id}/execution-plan` と同じ `task_ops::execution::replan`（origin human）を呼ぶ（CoS の
//! PUT も同じ `plan_replan` を通り、同じ行と event を書く）。偽のアダプタと一時ディレクトリだけで、実 LLM・外部ネットワークに出ない。
//! 判定は落ち着いた後の行と event だけを見る（時刻を比べない）。

use super::*;

/// 人の replan（`PUT` の本体と同じ関数、origin human）。
fn human_replan(store: &Arc<SqliteStore>, root_id: TaskId, plan: String) {
    let spec: task_core::ExecutionPlanSpec = serde_json::from_str(&plan).unwrap();
    task_ops::execution::replan(
        store.as_ref(),
        root_id,
        spec,
        "replan (human PUT)".to_string(),
        task_core::PlanOrigin::Human,
        None,
        super::super::tree::tree_limits(),
        OffsetDateTime::now_utc(),
        None,
    )
    .unwrap_or_else(|e| panic!("human replan: {e}"));
}

/// unit `key` が決定で止まったままで、worker の run が `runs` 本しか起きていない（replan は行の `runs` を 0 に
/// 戻すので、アダプタが受けた run の文脈で数える）。`ready`・`running` への遷移が replan の後に無いことも見る。
fn assert_still_held(
    adapter: &DecisionAdapter,
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
    runs: usize,
    replanned_at: u64,
) {
    let units = store.work_units_for(root_id).unwrap();
    assert!(
        blocked_by_decision(&units, key),
        "{key}: {:?}",
        unit(&units, key)
    );
    assert_eq!(adapter.work_unit_contexts(key).len(), runs, "{key} runs");
    let id = unit(&units, key).id.clone();
    let woke: Vec<String> = store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .filter(|(seq, _)| *seq > replanned_at)
        .filter_map(|(_, e)| match e {
            Event::WorkUnitTransitioned {
                work_unit_id,
                to,
                reason,
                ..
            } if work_unit_id == id
                && matches!(
                    to,
                    task_core::WorkUnitStatus::Ready | task_core::WorkUnitStatus::Running
                ) =>
            {
                Some(format!("{to:?}:{reason}"))
            }
            _ => None,
        })
        .collect();
    assert!(woke.is_empty(), "{key} woke up after the replan: {woke:?}");
}

fn last_seq(store: &Arc<SqliteStore>, root_id: TaskId) -> u64 {
    store
        .events_for(root_id)
        .unwrap()
        .last()
        .map(|(s, _)| *s)
        .unwrap_or(0)
}

// --- ADR-0079 付記（2026-12-09）2.・3.・5.・7.（unit hold-running）: 決定を出した時点で `running`・`needs_continuation` の
// unit。既存の試験は、決定を出した時点で指された unit がまだ走っていない（`pending`・`ready`）形しか作らないので、
// 走っている unit・continuation を待つ unit が答えを待たずに続くことを検出できない。

/// `DecisionAdapter` の前に置き、`held` の key の最初の run を `gate` が開くまで始めない（x の決定を記録する時点で
/// その unit を `running` に保つ。時刻に頼らず、試験が `gate` を開いた時点で run が進む）。
struct GatedAdapter {
    inner: Arc<DecisionAdapter>,
    held: StdMutex<std::collections::BTreeSet<String>>,
    gate: tokio::sync::Notify,
}

impl GatedAdapter {
    fn new(inner: Arc<DecisionAdapter>, key: &str) -> Self {
        GatedAdapter {
            inner,
            held: StdMutex::new([key.to_string()].into_iter().collect()),
            gate: tokio::sync::Notify::new(),
        }
    }
}

#[async_trait]
impl WorkerAdapter for GatedAdapter {
    fn id(&self) -> &str {
        self.inner.id()
    }
    async fn run(
        &self,
        req: RunRequest,
        run_id: &str,
        limits: RunLimits,
        sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        let gated = req
            .context
            .work_unit
            .as_ref()
            .is_some_and(|w| self.held.lock().unwrap().remove(&w.key));
        if gated {
            self.gate.notified().await;
        }
        self.inner.run(req, run_id, limits, sink).await
    }
}

/// `done` が真になるまで tick する（run の完了を待つ間だけ 20ms 譲る。判定は状態だけ）。
async fn tick_until(
    d: &mut Dispatcher,
    store: &Arc<SqliteStore>,
    what: &str,
    done: impl Fn(&Arc<SqliteStore>) -> bool,
) {
    for _ in 0..1500 {
        d.tick().unwrap();
        if done(store) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never reached: {what}");
}

/// x と y を並列に走らせる木（並列の WU は git の worktree と provider の枠 3 が要る）。`repo` を git の repo にし、
/// root の作業場所にする。
fn parallel_tree(
    repo: &std::path::Path,
    ws: &std::path::Path,
    adapter: Arc<dyn WorkerAdapter>,
) -> (Arc<SqliteStore>, TaskId, Dispatcher) {
    init_test_repo(repo);
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut root = root_task(repo);
    root.workspace = WorkspaceSpec::Local {
        path: repo.to_path_buf(),
        mode: None,
    };
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let mut d = tree_dispatcher(&store, adapter);
    d.config.workspace_roots =
        task_core::local_machine::WorkspaceRoots::new(ws.to_path_buf(), None);
    d.config.execution.max_parallel_work_units = 3;
    d.set_account_limit("implicit", "p1", Some(3)).unwrap();
    (store, root_id, d)
}

fn has_decision(store: &Arc<SqliteStore>, root_id: TaskId, key: &str) -> bool {
    store
        .decisions_list(Some(root_id))
        .unwrap()
        .iter()
        .any(|r| r.key == key)
}

fn unit_status(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
) -> Option<task_core::WorkUnitStatus> {
    store
        .work_units_for(root_id)
        .unwrap()
        .into_iter()
        .find(|u| u.key == key)
        .map(|u| u.status)
}

/// unit `key` の遷移のうち `to` が `done`・`ready`・`needs_continuation` のもの（`seq` が `after` より後）。
fn woke_after(store: &Arc<SqliteStore>, root_id: TaskId, key: &str, after: u64) -> Vec<String> {
    store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .filter(|(seq, _)| *seq > after)
        .filter_map(|(_, e)| match e {
            Event::WorkUnitTransitioned {
                key: k, to, reason, ..
            } if k == key
                && matches!(
                    to,
                    task_core::WorkUnitStatus::Done
                        | task_core::WorkUnitStatus::Ready
                        | task_core::WorkUnitStatus::NeedsContinuation
                ) =>
            {
                Some(format!("{to:?}:{reason}"))
            }
            _ => None,
        })
        .collect()
}

/// 段 s1 の leaf x・y（並列）と、`extra` の leaf。x の worker が決定 w（`needed_before: ["y"]`）を出す時点で y は
/// `running`（y の最初の run は x の決定を記録するまで始まらない）。`y_ask` があれば y の run は質問で終わり、
/// 無ければ done で終わる。
async fn decision_while_y_runs(
    extra: Vec<serde_json::Value>,
    y_ask: Option<&str>,
) -> (
    [tempfile::TempDir; 2],
    Arc<DecisionAdapter>,
    Arc<SqliteStore>,
    TaskId,
    Dispatcher,
) {
    let (repo, ws) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut leaves = vec![leaf("x", "s1", &[]), leaf("y", "s1", &[])];
    leaves.extend(extra);
    let v1 = v3_plan(vec![stage("s1", false)], leaves);
    let mut inner = DecisionAdapter::new(vec![v1])
        .declaring("x", serde_json::json!([decision_spec("w", &["y"])]));
    if let Some(q) = y_ask {
        inner = inner.asking("y", q);
    }
    let inner = Arc::new(inner);
    let gated = Arc::new(GatedAdapter::new(inner.clone(), "y"));
    let (store, root_id, mut d) = parallel_tree(repo.path(), ws.path(), gated.clone());
    tick_until(&mut d, &store, "y running", |s| {
        unit_status(s, root_id, "y") == Some(task_core::WorkUnitStatus::Running)
    })
    .await;
    tick_until(&mut d, &store, "x's decision w", |s| {
        has_decision(s, root_id, "w")
    })
    .await;
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::Running),
        "y runs when x raises w: {:?}",
        store.work_units_for(root_id).unwrap()
    );
    assert!(inner.work_unit_contexts("y").is_empty());
    gated.gate.notify_one();
    run_until_quiet(&mut d, &store, 1500).await;
    ([repo, ws], inner, store, root_id, d)
}

/// 付記 2.: x の決定 w が `running` の y を指す。y の run が done で終わっても y は `done` にならず `blocked(decision)`
/// で止まり、次の run も起きない（run は 1 本だけ）。w に答えると y が dispatch され、run の前置きに答えが入る。
#[tokio::test]
async fn needed_before_hold_running_unit() {
    let (_dir, adapter, store, root_id, mut d) = decision_while_y_runs(vec![], None).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "x").status, task_core::WorkUnitStatus::Done);
    assert!(blocked_by_decision(&units, "y"), "{:?}", unit(&units, "y"));
    assert_eq!(
        adapter.work_unit_contexts("y").len(),
        1,
        "no second run of y"
    );
    assert!(
        unit(&units, "y").lease_run_id.is_none(),
        "{:?}",
        unit(&units, "y")
    );
    let events = store.events_for(root_id).unwrap();
    assert_eq!(
        unit_reasons(&events, "y").last().map(String::as_str),
        Some("decision"),
        "{:?}",
        unit_reasons(&events, "y")
    );
    let woke = woke_after(&store, root_id, "y", 0);
    assert!(!woke.iter().any(|t| t.starts_with("Done")), "{woke:?}");
    assert_ne!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    assert_eq!(
        decision(&store, root_id, "w").status,
        task_core::DecisionStatus::Open
    );

    let w = decision(&store, root_id, "w");
    let outcome = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["y".to_string()]);
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "y").status, task_core::WorkUnitStatus::Done);
    let contexts = adapter.work_unit_contexts("y");
    assert_eq!(
        contexts.len(),
        2,
        "the first run and the run after the answer"
    );
    assert_eq!(
        contexts[1].human_decisions,
        vec!["- w question w: manual entry（推奨と異なる）".to_string()]
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    assert_replay_is_clean(&store);
}

/// 付記 3.・5.: x の決定 w が `needs_continuation` の y を指す。y は決定を出した時点で `blocked(decision)` になり、
/// continuation の run は起きない。w に答えると y は `needs_continuation` に戻り、continuation の run（checkpoint の
/// 続き）の前置きに答えが入る。x の最初の run は yield で終わって w を出す（検査を走らせないので、drain の間に x の
/// 完了を記録できる）。drain（`set_accepting_new_work(false)`）の間は新しい run を起こさないので、y の continuation は
/// x の決定を記録するまで起きない。
#[tokio::test]
async fn needed_before_hold_needs_continuation() {
    let (repo, ws) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let v1 = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("x", "s1", &[]), leaf("y", "s1", &[])],
    );
    let inner = Arc::new(
        DecisionAdapter::new(vec![v1])
            .scripting(
                "x",
                vec![ScriptedRun {
                    yielded: Some(yielded_checkpoint(1)),
                    decisions: Some(serde_json::json!([decision_spec("w", &["y"])])),
                }],
            )
            .scripting(
                "y",
                vec![ScriptedRun {
                    yielded: Some(yielded_checkpoint(1)),
                    decisions: None,
                }],
            ),
    );
    let gated = Arc::new(GatedAdapter::new(inner.clone(), "x"));
    let (store, root_id, mut d) = parallel_tree(repo.path(), ws.path(), gated.clone());
    tick_until(&mut d, &store, "x and y running", |s| {
        unit_status(s, root_id, "x") == Some(task_core::WorkUnitStatus::Running)
            && unit_status(s, root_id, "y") == Some(task_core::WorkUnitStatus::Running)
    })
    .await;
    d.set_accepting_new_work(false);
    tick_until(&mut d, &store, "y needs continuation", |s| {
        unit_status(s, root_id, "y") == Some(task_core::WorkUnitStatus::NeedsContinuation)
    })
    .await;
    gated.gate.notify_one();
    tick_until(&mut d, &store, "x's decision w", |s| {
        has_decision(s, root_id, "w")
    })
    .await;
    d.set_accepting_new_work(true);
    run_until_quiet(&mut d, &store, 1500).await;

    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "y"), "{:?}", unit(&units, "y"));
    assert_eq!(unit(&units, "x").status, task_core::WorkUnitStatus::Done);
    assert_eq!(adapter_runs(&inner, "y"), 1, "no continuation run of y");
    let events = store.events_for(root_id).unwrap();
    let held_from = events.iter().rev().find_map(|(_, e)| match e {
        Event::WorkUnitTransitioned {
            key, from, reason, ..
        } if key == "y" && reason == "decision" => Some(*from),
        _ => None,
    });
    assert_eq!(
        held_from,
        Some(task_core::WorkUnitStatus::NeedsContinuation)
    );

    let w = decision(&store, root_id, "w");
    let outcome = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["y".to_string()]);
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::NeedsContinuation)
    );
    run_until_quiet(&mut d, &store, 1500).await;
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::Done)
    );
    let runs: Vec<task_worker::RunContext> = inner
        .contexts()
        .into_iter()
        .filter(|c| c.work_unit.as_ref().is_some_and(|w| w.key == "y"))
        .collect();
    assert_eq!(
        runs.len(),
        2,
        "the first run and the continuation after the answer"
    );
    assert!(
        runs[1].continuation.is_some(),
        "the run after the answer continues"
    );
    assert_eq!(
        runs[1]
            .work_unit
            .as_ref()
            .map(|w| w.human_decisions.clone()),
        Some(vec![
            "- w question w: manual entry（推奨と異なる）".to_string()
        ])
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    drop((repo, ws));
    assert_replay_is_clean(&store);
}

fn adapter_runs(adapter: &DecisionAdapter, key: &str) -> usize {
    adapter.work_unit_contexts(key).len()
}

/// 回帰（付記 1.）: x の決定 w が `running` の y を指し、y の run は質問で終わる。y は `blocked(question)` のまま
/// 質問が残り（決定の文に畳まない: 畳むのは self の止めだけ）、決定に答える前に `done`・`ready`・
/// `needs_continuation` にならない。直す前も通る。
#[tokio::test]
async fn needed_before_hold_running_question() {
    let question = "Which dataset should y use?";
    let (_dir, adapter, store, root_id, _d) = decision_while_y_runs(vec![], Some(question)).await;
    let units = store.work_units_for(root_id).unwrap();
    let y = unit(&units, "y");
    assert_eq!(y.status, task_core::WorkUnitStatus::Blocked, "{y:?}");
    assert_eq!(
        y.blocked_reason,
        Some(task_core::WorkUnitBlockedReason::Question),
        "{y:?}"
    );
    assert_eq!(adapter_runs(&adapter, "y"), 1);
    let events = store.events_for(root_id).unwrap();
    let outcome = finished_outcome(&events, y.last_run_id.as_deref().expect("y ran"));
    assert!(
        outcome.starts_with("question: ") && outcome.contains(question),
        "the question stays a question: {outcome}"
    );
    assert!(!outcome.contains("止めた質問"), "{outcome}");
    let started = events
        .iter()
        .find_map(|(seq, e)| match e {
            Event::WorkUnitTransitioned { key, to, .. }
                if key == "y" && *to == task_core::WorkUnitStatus::Running =>
            {
                Some(*seq)
            }
            _ => None,
        })
        .expect("y ran");
    assert!(
        woke_after(&store, root_id, "y", started).is_empty(),
        "{:?}",
        woke_after(&store, root_id, "y", started)
    );
    assert_eq!(
        decision(&store, root_id, "w").status,
        task_core::DecisionStatus::Open
    );
    assert_replay_is_clean(&store);
}

/// 付記 7.: run の終わりに止めた y の決定 w を取り下げると、y とそれに依存する `pending` の z が `cancelled` になる。
#[tokio::test]
async fn needed_before_hold_withdraw_after_run() {
    let (_dir, adapter, store, root_id, mut d) =
        decision_while_y_runs(vec![leaf("z", "s1", &["y"])], None).await;
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "y"), "{:?}", unit(&units, "y"));
    assert_eq!(unit(&units, "z").status, task_core::WorkUnitStatus::Pending);
    let w = decision(&store, root_id, "w");
    let outcome = task_ops::decision::withdraw(
        store.as_ref(),
        &w.id,
        Some("not needed any more"),
        "human",
        OffsetDateTime::now_utc(),
    )
    .unwrap();
    assert_eq!(outcome.cancelled, vec!["y".to_string(), "z".to_string()]);
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(
        unit(&units, "y").status,
        task_core::WorkUnitStatus::Cancelled
    );
    assert_eq!(
        unit(&units, "z").status,
        task_core::WorkUnitStatus::Cancelled
    );
    assert_eq!(adapter_runs(&adapter, "y"), 1);
    assert_eq!(adapter_runs(&adapter, "z"), 0);
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    assert_replay_is_clean(&store);
}

/// 回帰（付記 5.）: y の run が yield で終わり、`needed_before: ["self"]` の決定 w を出す（self の止め。止めの遷移の
/// `from` は `running`）。w に答えると y は従来どおり `ready` に戻り（`needs_continuation` ではない）、最初から走る。
/// 直す前も通る。
#[tokio::test]
async fn needed_before_hold_self_continue_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let v1 = v3_plan(vec![stage("s1", false)], vec![leaf("y", "s1", &[])]);
    let adapter = Arc::new(DecisionAdapter::new(vec![v1]).scripting(
        "y",
        vec![ScriptedRun {
            yielded: Some(yielded_checkpoint(1)),
            decisions: Some(serde_json::json!([decision_spec("w", &["self"])])),
        }],
    ));
    let mut d = tree_dispatcher(&store, adapter.clone());
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "y"), "{:?}", unit(&units, "y"));
    assert_eq!(adapter_runs(&adapter, "y"), 1);
    let w = decision(&store, root_id, "w");
    let outcome = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["y".to_string()]);
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::Ready)
    );
    run_until_quiet(&mut d, &store, 1500).await;
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::Done)
    );
    let last = adapter
        .contexts()
        .into_iter()
        .rfind(|c| c.work_unit.as_ref().is_some_and(|w| w.key == "y"))
        .expect("y ran after the answer");
    assert!(
        last.continuation.is_none(),
        "the run after the answer starts over"
    );
    assert_eq!(last.work_unit.map(|w| w.human_decisions.len()), Some(1));
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    assert_replay_is_clean(&store);
}

// --- ADR-0079 付記（2026-12-09）1.・4.・5.（unit hold-answer）: 他の unit の open の決定に指された unit が、質問・continuation の
// 上限で止まり、人がその質問に答える。既存の試験（`_running_question` と `continuation_cap.rs`・`work_units.rs` の回答の
// 試験）は回答の後を見ないか、決定の無い節点で答えるので、回答の再開（`resume_after_answer`）が決定を見ずに unit を
// `ready`・`needs_continuation` に戻して走らせることを検出できない。

/// `DecisionAdapter` の前に置き、`(key, n)` の組ごとに、その key の n 本目（1 始まり）の run を `open` が開くまで
/// 始めない（試験が開いた時点で run が進む。時刻に頼らない）。key は WU の key か、子 task の run なら題名の `Child ` の後。
struct NthRunGate {
    inner: Arc<DecisionAdapter>,
    seen: StdMutex<BTreeMap<String, usize>>,
    gates: BTreeMap<(String, usize), tokio::sync::Notify>,
}

impl NthRunGate {
    fn new(inner: Arc<DecisionAdapter>, gates: &[(&str, usize)]) -> Self {
        NthRunGate {
            inner,
            seen: StdMutex::new(BTreeMap::new()),
            gates: gates
                .iter()
                .map(|(k, n)| ((k.to_string(), *n), tokio::sync::Notify::new()))
                .collect(),
        }
    }

    fn open(&self, key: &str, nth: usize) {
        self.gates[&(key.to_string(), nth)].notify_one();
    }
}

#[async_trait]
impl WorkerAdapter for NthRunGate {
    fn id(&self) -> &str {
        self.inner.id()
    }
    async fn run(
        &self,
        req: RunRequest,
        run_id: &str,
        limits: RunLimits,
        sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        let key = match &req.context.work_unit {
            Some(w) => Some(w.key.clone()),
            None => req.task.title.strip_prefix("Child ").map(str::to_string),
        };
        if let Some(key) = key {
            let nth = {
                let mut seen = self.seen.lock().unwrap();
                let n = seen.entry(key.clone()).or_default();
                *n += 1;
                *n
            };
            if let Some(gate) = self.gates.get(&(key, nth)) {
                gate.notified().await;
            }
        }
        self.inner.run(req, run_id, limits, sink).await
    }
}

/// unit `key` の遷移（`seq`・`from`・`to`・理由。`seq` が `after` より後）。
fn transitions_after(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
    after: u64,
) -> Vec<(
    u64,
    task_core::WorkUnitStatus,
    task_core::WorkUnitStatus,
    String,
)> {
    store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .filter(|(seq, _)| *seq > after)
        .filter_map(|(seq, e)| match e {
            Event::WorkUnitTransitioned {
                key: k,
                from,
                to,
                reason,
                ..
            } if k == key => Some((seq, from, to, reason)),
            _ => None,
        })
        .collect()
}

/// 人が root の質問に答える（`POST /tasks/{id}/answer` と同じ関数。`Trigger::Answer` と `Event::Answered`）。
fn answer_question(store: &Arc<SqliteStore>, root_id: TaskId, text: &str) -> u64 {
    let before = last_seq(store, root_id);
    task_ops::gate::answer(
        store.as_ref(),
        root_id,
        text.to_string(),
        "human",
        Some(Status::Blocked),
    )
    .unwrap_or_else(|e| panic!("answer the question: {e}"));
    before
}

/// 質問の回答の後の y の遷移が、回答の遷移（`blocked` → `resumed`、理由 `answer`）と、それに続く止めの遷移
/// （`resumed` → `blocked(decision)`）の 2 つだけで、間に他の event が無い（同じ書き込み）。
fn assert_answer_then_hold(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    after: u64,
    resumed: task_core::WorkUnitStatus,
) {
    use task_core::WorkUnitStatus::Blocked;
    let moves = transitions_after(store, root_id, "y", after);
    let shape: Vec<_> = moves
        .iter()
        .map(|(_, from, to, reason)| (*from, *to, reason.as_str()))
        .collect();
    assert_eq!(
        shape,
        vec![(Blocked, resumed, "answer"), (resumed, Blocked, "decision")],
        "{moves:?}"
    );
    assert_eq!(moves[1].0, moves[0].0 + 1, "one write: {moves:?}");
}

/// 付記 1.・4.・5.（`_running_question` の続き）: x の決定 w が `running` の y を指し、y の run は質問で終わる。人が質問に
/// 答えても y は `ready` にならず、回答の遷移の後に止めの遷移が同じ書き込みで積まれて `blocked(decision)` になり、run は
/// 起きない。w に答えると y は `ready` に戻って dispatch され、run の前置きに質問の答え（`answers`）と決定の答え
/// （「人の決定」）の両方が入る。
#[tokio::test]
async fn needed_before_hold_question_answer() {
    let question = "Which dataset should y use?";
    let (_dir, adapter, store, root_id, mut d) =
        decision_while_y_runs(vec![], Some(question)).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(
        unit(&units, "y").blocked_reason,
        Some(task_core::WorkUnitBlockedReason::Question),
        "{:?}",
        unit(&units, "y")
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Blocked);

    let answered_at = answer_question(&store, root_id, "use dataset A");
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "y"), "{:?}", unit(&units, "y"));
    assert_eq!(adapter_runs(&adapter, "y"), 1, "y waits for w");
    assert_answer_then_hold(
        &store,
        root_id,
        answered_at,
        task_core::WorkUnitStatus::Ready,
    );
    assert_ne!(store.get(root_id).unwrap().unwrap().status, Status::Done);

    let w = decision(&store, root_id, "w");
    let outcome = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["y".to_string()]);
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::Ready)
    );
    run_until_quiet(&mut d, &store, 1500).await;
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::Done)
    );
    let runs: Vec<task_worker::RunContext> = adapter
        .contexts()
        .into_iter()
        .filter(|c| c.work_unit.as_ref().is_some_and(|w| w.key == "y"))
        .collect();
    assert_eq!(
        runs.len(),
        2,
        "the first run and the run after both answers"
    );
    assert_eq!(
        runs[1]
            .work_unit
            .as_ref()
            .map(|w| w.human_decisions.clone()),
        Some(vec![
            "- w question w: manual entry（推奨と異なる）".to_string()
        ])
    );
    assert!(
        runs[1]
            .answers
            .iter()
            .any(|a| a.question.contains(question) && a.answer == "use dataset A"),
        "{:?}",
        runs[1].answers
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    assert_replay_is_clean(&store);
}

/// 付記 1.・4.・5.: y の continuation の run が走っている間に x の決定 w が y を指し、その run の終わりに y は
/// continuation の上限（`continuation_hard_limit` = 1）で `blocked(continuation_cap)` になる。人が上限の質問に答えても
/// y は `needs_continuation` にならず、回答の遷移（窓を 0 に戻す）の後に止めの遷移が同じ書き込みで積まれる。w に
/// 答えると y は `needs_continuation` に戻り、続きの run の前置きに答えが入る。その run の終わりは上限ではなく
/// `continue`（回答の窓が 0 に戻っている）。
#[tokio::test]
async fn needed_before_hold_limit_answer() {
    let (repo, ws) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let v1 = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("x", "s1", &[]), leaf("y", "s1", &[])],
    );
    let yielding = |n| ScriptedRun {
        yielded: Some(yielded_checkpoint(n)),
        decisions: None,
    };
    let inner = Arc::new(
        DecisionAdapter::new(vec![v1])
            .declaring("x", serde_json::json!([decision_spec("w", &["y"])]))
            .scripting("y", vec![yielding(1), yielding(2), yielding(3)]),
    );
    let gate = Arc::new(NthRunGate::new(inner.clone(), &[("x", 1), ("y", 2)]));
    let (store, root_id, mut d) = parallel_tree(repo.path(), ws.path(), gate.clone());
    d.config.execution.continuation_hard_limit = 1;
    tick_until(
        &mut d,
        &store,
        "y's continuation running while x waits",
        |s| {
            let units = s.work_units_for(root_id).unwrap();
            units.iter().any(|u| {
                u.key == "y"
                    && u.status == task_core::WorkUnitStatus::Running
                    && u.continuations == 1
            }) && unit_status(s, root_id, "x") == Some(task_core::WorkUnitStatus::Running)
        },
    )
    .await;
    gate.open("x", 1);
    tick_until(&mut d, &store, "x's decision w", |s| {
        has_decision(s, root_id, "w")
    })
    .await;
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::Running)
    );
    gate.open("y", 2);
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(
        unit(&units, "y").blocked_reason,
        Some(task_core::WorkUnitBlockedReason::ContinuationCap),
        "{:?}",
        unit(&units, "y")
    );
    assert_eq!(adapter_runs(&inner, "y"), 2);
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Blocked);

    let answered_at = answer_question(&store, root_id, "続けてください");
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "y"), "{:?}", unit(&units, "y"));
    assert_eq!(adapter_runs(&inner, "y"), 2, "no continuation before w");
    assert_answer_then_hold(
        &store,
        root_id,
        answered_at,
        task_core::WorkUnitStatus::NeedsContinuation,
    );
    let y_id = unit(&units, "y").id.clone();
    assert_eq!(
        task_ops::derive::wu_continuations_since_answer(&store.events_for(root_id).unwrap(), &y_id),
        0,
        "the answer resets the window"
    );

    let w = decision(&store, root_id, "w");
    let released_at = last_seq(&store, root_id);
    let outcome = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["y".to_string()]);
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::NeedsContinuation)
    );
    run_until_quiet(&mut d, &store, 1500).await;
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::Done)
    );
    let reasons: Vec<String> = transitions_after(&store, root_id, "y", released_at)
        .into_iter()
        .map(|(_, _, _, reason)| reason)
        .collect();
    assert!(
        reasons.contains(&"continue".to_string())
            && !reasons.contains(&"continuation_cap".to_string()),
        "{reasons:?}"
    );
    let runs: Vec<task_worker::RunContext> = inner
        .contexts()
        .into_iter()
        .filter(|c| c.work_unit.as_ref().is_some_and(|w| w.key == "y"))
        .collect();
    assert_eq!(
        runs.len(),
        4,
        "two runs before, a continuation and the last run after the answers"
    );
    assert!(
        runs[2].continuation.is_some(),
        "the run after the answer continues"
    );
    assert_eq!(
        runs[2]
            .work_unit
            .as_ref()
            .map(|w| w.human_decisions.clone()),
        Some(vec![
            "- w question w: manual entry（推奨と異なる）".to_string()
        ])
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    drop((repo, ws));
    assert_replay_is_clean(&store);
}

/// (a) 段 s1（`review: human`）の leaf x の worker が決定 w（`needed_before: ["y"]`、y は段 s2 の leaf）を出す。途中確認
/// の待ちの間に人が replan（leaf z を足す。w は計画に載せない）し、continue と答える。y は止まったまま走らず、関係の
/// 無い z は走って done になる。
#[tokio::test]
async fn needed_before_hold_stage_continue() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let stages = || vec![stage("s1", true), stage("s2", false)];
    let v1 = v3_plan(stages(), vec![leaf("x", "s1", &[]), leaf("y", "s2", &[])]);
    let adapter = Arc::new(
        DecisionAdapter::new(vec![v1])
            .declaring("x", serde_json::json!([decision_spec("w", &["y"])])),
    );
    let mut d = tree_dispatcher(&store, adapter.clone());
    quiet_then_approve(&mut d, &store, root_id, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "x").status, task_core::WorkUnitStatus::Done);
    assert!(blocked_by_decision(&units, "y"), "{units:?}");
    let stored = store.get(root_id).unwrap().unwrap();
    let events = store.events_for(root_id).unwrap();
    assert!(
        task_ops::phase_gate::is_awaiting_human(&stored, &events),
        "{events:?}"
    );

    let v2 = v3_plan(
        stages(),
        vec![
            leaf("x", "s1", &[]),
            leaf("y", "s2", &[]),
            leaf("z", "s2", &[]),
        ],
    );
    human_replan(&store, root_id, v2);
    let replanned_at = last_seq(&store, root_id);
    task_ops::phase_gate::phase_gate(
        store.as_ref(),
        root_id,
        task_ops::phase_gate::PhaseGateAction::Continue,
        None,
        "human:test",
    )
    .unwrap();
    run_until_quiet(&mut d, &store, 1500).await;

    assert_still_held(&adapter, &store, root_id, "y", 0, replanned_at);
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "z").status, task_core::WorkUnitStatus::Done);
    assert_eq!(
        decision(&store, root_id, "w").status,
        task_core::DecisionStatus::Open
    );
    assert_replay_is_clean(&store);
}

/// (b) 段 s1 の leaf x の worker が決定 w（`needed_before: ["y"]`）を出し、段 s2 の y は止まる。人が replan で
/// 段 s2 に leaf y0 を足して y を y0 に依存させ、w を計画の `decisions` に載せる（y の `needs_decisions` に w が入る）。
/// y0 が done になった後（依存の解決）も y は走らない。
#[tokio::test]
async fn needed_before_hold_dependency_ready() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let stages = || vec![stage("s1", false), stage("s2", false)];
    let v1 = v3_plan(stages(), vec![leaf("x", "s1", &[]), leaf("y", "s2", &[])]);
    let adapter = Arc::new(
        DecisionAdapter::new(vec![v1])
            .declaring("x", serde_json::json!([decision_spec("w", &["y"])])),
    );
    let mut d = tree_dispatcher(&store, adapter.clone());
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "x").status, task_core::WorkUnitStatus::Done);
    assert!(blocked_by_decision(&units, "y"), "{units:?}");

    let v2 = with_decisions(
        v3_plan(
            stages(),
            vec![
                leaf("x", "s1", &[]),
                leaf("y0", "s2", &[]),
                leaf("y", "s2", &["y0"]),
            ],
        ),
        vec![decision_spec("w", &["y"])],
    );
    human_replan(&store, root_id, v2);
    let replanned_at = last_seq(&store, root_id);
    run_until_quiet(&mut d, &store, 1500).await;

    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "y0").status, task_core::WorkUnitStatus::Done);
    assert_eq!(unit(&units, "y").needs_decisions, vec!["w".to_string()]);
    assert_still_held(&adapter, &store, root_id, "y", 0, replanned_at);
    assert_eq!(
        store.decisions_list(Some(root_id)).unwrap().len(),
        1,
        "the plan does not raise w again"
    );
    assert_replay_is_clean(&store);
}

/// 本番の形: 段 s1 の leaf y の worker が自分の key を `needed_before` に書いた決定 w を出して止まる（self）。人が
/// replan（leaf z を足し、w を計画の `decisions` に載せる）する。replan は y を止めたまま残す。
async fn self_decision_then_human_replan() -> (
    tempfile::TempDir,
    Arc<DecisionAdapter>,
    Arc<SqliteStore>,
    TaskId,
    Dispatcher,
    u64,
) {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let v1 = v3_plan(vec![stage("s1", false)], vec![leaf("y", "s1", &[])]);
    let adapter = Arc::new(
        DecisionAdapter::new(vec![v1])
            .declaring("y", serde_json::json!([decision_spec("w", &["y"])])),
    );
    let mut d = tree_dispatcher(&store, adapter.clone());
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "y"), "{units:?}");
    assert_eq!(adapter.work_unit_contexts("y").len(), 1);
    let w = decision(&store, root_id, "w");
    assert_eq!(
        w.request.raised_by.origin,
        task_core::DecisionOrigin::Worker
    );

    let v2 = with_decisions(
        v3_plan(
            vec![stage("s1", false)],
            vec![leaf("y", "s1", &[]), leaf("z", "s1", &[])],
        ),
        vec![decision_spec("w", &["y"])],
    );
    human_replan(&store, root_id, v2);
    let replanned_at = last_seq(&store, root_id);
    run_until_quiet(&mut d, &store, 1500).await;
    (dir, adapter, store, root_id, d, replanned_at)
}

/// (c) 本番の形（決定の `needed_before` が出した unit 自身、人の replan が `blocked` → `pending` に戻した）を再現する。
/// replan の後も y は走らず、関係の無い z は done になる。
#[tokio::test]
async fn needed_before_hold_after_human_replan() {
    let (_dir, adapter, store, root_id, _d, replanned_at) = self_decision_then_human_replan().await;
    assert_still_held(&adapter, &store, root_id, "y", 1, replanned_at);
    // 人の replan は y を「replan v2」で `pending` にし、止め（`decision`）を版の event の後に同じ transaction で積む（付記
    // 2026-12-09 9.。以前は `ready` に戻し、dispatch の前の止め直し `decision::hold::ready_holds` が replan の後に止めた）。
    // replan の書き込みの後に y の遷移は無い。
    let moves = unit_moves(&store, root_id, "y");
    assert_eq!(
        moves.iter().rev().take(2).cloned().collect::<Vec<_>>(),
        vec![
            "Blocked:decision".to_string(),
            "Pending:replan v2".to_string()
        ],
        "{moves:?}"
    );
    assert_eq!(
        moves_after(&store, root_id, "y", replanned_at),
        Vec::<(u64, String)>::new()
    );
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "z").status, task_core::WorkUnitStatus::Done);
    assert_eq!(
        decision(&store, root_id, "w").status,
        task_core::DecisionStatus::Open
    );
    assert_replay_is_clean(&store);
}

/// (d) (c) の後に w に答えると、y が `ready` になって dispatch され、答えが run の前置き（「人の決定」節）に入る。
#[tokio::test]
async fn needed_before_hold_answer_releases() {
    let (_dir, adapter, store, root_id, mut d, _) = self_decision_then_human_replan().await;
    let w = decision(&store, root_id, "w");
    let outcome = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["y".to_string()]);
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "y").status, task_core::WorkUnitStatus::Done);
    let contexts = adapter.work_unit_contexts("y");
    assert_eq!(
        contexts.len(),
        2,
        "the first run and the run after the answer"
    );
    assert_eq!(
        contexts[1].human_decisions,
        vec!["- w question w: manual entry（推奨と異なる）".to_string()]
    );
    let events = store.events_for(root_id).unwrap();
    assert!(
        unit_reasons(&events, "y").contains(&"decision_answered".to_string()),
        "{:?}",
        unit_reasons(&events, "y")
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    assert_replay_is_clean(&store);
}

// --- ADR-0079 付記（2026-12-09）5.・6.（unit hold-child）: kind task の unit t の子が走っている間に、別の決定が t を指す。既存の
// 試験（`tree.rs` の `unit_mirrors_child_status`、`tree_branches.rs` の子の done の commit、01M9BPT8T211 の子の作成の止め）は、
// 決定の無い節点の子の写しか、子がまだ無い unit しか作らない。子の done の写しが決定を見ずに t を `done` にして依存の unit を
// 起こすことと、止めている間の replan が子の結び付きを外して答えの後に子を作り直すことを検出できない。

/// 段 s1 の leaf x と kind task の unit t（並列）、t に依存する leaf z。`decisions` は計画の決定、`extra` は足す unit。
fn child_plan(decisions: Vec<serde_json::Value>, extra: Vec<serde_json::Value>) -> String {
    let mut units = vec![
        leaf("x", "s1", &[]),
        task_unit("t", "s1", &[], "true"),
        leaf("z", "s1", &["t"]),
    ];
    units.extend(extra);
    with_decisions(v3_plan(vec![stage("s1", false)], units), decisions)
}

/// [`child_plan`] の木を `x_declares`（x の worker の `decisions`）付きで走らせ、t の子が `running` になるまで回す。t の子の
/// 最初の run は試験が `open("t", 1)` で開くまで始まらない。`x_declares` があれば x の最初の run も `open("x", 1)` まで
/// 始まらない（子ができる前に x の決定が t を止めないようにする）。
async fn child_running(
    x_declares: Option<serde_json::Value>,
) -> (
    [tempfile::TempDir; 2],
    Arc<DecisionAdapter>,
    Arc<NthRunGate>,
    Arc<SqliteStore>,
    TaskId,
    Dispatcher,
) {
    let (repo, ws) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut inner = DecisionAdapter::new(vec![child_plan(vec![], vec![])]);
    let mut gates = vec![("t", 1)];
    if let Some(decisions) = x_declares {
        inner = inner.declaring("x", decisions);
        gates.push(("x", 1));
    }
    let inner = Arc::new(inner);
    let gated = Arc::new(NthRunGate::new(inner.clone(), &gates));
    let (store, root_id, mut d) = parallel_tree(repo.path(), ws.path(), gated.clone());
    tick_until(&mut d, &store, "t's child running", |s| {
        child_named(s, root_id, "t").is_some_and(|c| c.status == Status::Running)
    })
    .await;
    ([repo, ws], inner, gated, store, root_id, d)
}

/// x の決定 w（`needed_before: ["t"]`）を t の子が `running` の間に出させ、子の run を開いて落ち着くまで回す。
async fn decision_while_child_runs() -> (
    [tempfile::TempDir; 2],
    Arc<DecisionAdapter>,
    Arc<SqliteStore>,
    TaskId,
    Dispatcher,
) {
    let (dirs, adapter, gated, store, root_id, mut d) =
        child_running(Some(serde_json::json!([decision_spec("w", &["t"])]))).await;
    gated.open("x", 1);
    tick_until(&mut d, &store, "x's decision w", |s| {
        has_decision(s, root_id, "w")
    })
    .await;
    assert_eq!(
        unit_status(&store, root_id, "t"),
        Some(task_core::WorkUnitStatus::Running)
    );
    let child = child_named(&store, root_id, "t").unwrap();
    assert_eq!(
        child.status,
        Status::Running,
        "the child runs when x raises w"
    );
    gated.open("t", 1);
    run_until_quiet(&mut d, &store, 1500).await;
    (dirs, adapter, store, root_id, d)
}

/// t の子は done で終わり（止められない）、t は `blocked(decision)` で子の結び付きを保ち、`done`・`WorkUnitCommitted`・
/// `head_commit` が無く、依存の z は `pending` のまま走らない。t の子（作り直されていない 1 つ）を返す。
fn assert_child_held(adapter: &DecisionAdapter, store: &Arc<SqliteStore>, root_id: TaskId) -> Task {
    let children: Vec<Task> = store
        .children(root_id)
        .unwrap()
        .into_iter()
        .filter(|c| c.title == "Child t")
        .collect();
    assert_eq!(children.len(), 1, "t's child is not created again");
    let child = children[0].clone();
    assert_eq!(child.status, Status::Done, "the child is not stopped");
    let units = store.work_units_for(root_id).unwrap();
    let t = unit(&units, "t");
    assert!(blocked_by_decision(&units, "t"), "{t:?}");
    assert_eq!(t.child_task_id, Some(child.id.to_string()), "{t:?}");
    assert_eq!(t.head_commit, None, "{t:?}");
    assert!(committed(store, root_id, "t").is_empty());
    let woke = woke_after(store, root_id, "t", 0);
    assert!(!woke.iter().any(|w| w.starts_with("Done")), "{woke:?}");
    assert_eq!(unit(&units, "z").status, task_core::WorkUnitStatus::Pending);
    assert!(adapter.work_unit_contexts("z").is_empty(), "z never runs");
    assert_ne!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    child
}

/// unit `key` の `WorkUnitCommitted`（branch・commit・基点）。
fn committed(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
) -> Vec<(String, String, Option<String>)> {
    store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkUnitCommitted {
                key: k,
                branch,
                commit,
                base,
                ..
            } if k == key => Some((branch, commit, base)),
            _ => None,
        })
        .collect()
}

/// 子 `child` の done が t に写った: t は `done` で、`WorkUnitCommitted` が 1 つ（branch `celeris/<child>`、commit はその HEAD、
/// 基点は子の基点）、t の `head_commit`・`base_commit` が同じ値。依存の z は dispatch されて done、root も done。
fn assert_child_done_mirrored(
    repo: &std::path::Path,
    adapter: &DecisionAdapter,
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    child: &Task,
) {
    let branch = format!("celeris/{}", child.id);
    let head = crate::integration::rev_parse(repo, &format!("refs/heads/{branch}"))
        .unwrap_or_else(|| panic!("no branch {branch}"));
    let base = task_core::tree::child_base_commit(child).map(str::to_string);
    assert!(base.is_some(), "{:?}", child.tree);
    assert_eq!(
        committed(store, root_id, "t"),
        vec![(branch, head.clone(), base.clone())]
    );
    let units = store.work_units_for(root_id).unwrap();
    let t = unit(&units, "t");
    assert_eq!(t.status, task_core::WorkUnitStatus::Done, "{t:?}");
    assert_eq!(t.child_task_id, Some(child.id.to_string()));
    assert_eq!(t.head_commit, Some(head));
    assert_eq!(t.base_commit, base);
    assert_eq!(
        store
            .children(root_id)
            .unwrap()
            .iter()
            .filter(|c| c.title == "Child t")
            .count(),
        1,
        "t's child is not created again"
    );
    assert_eq!(unit(&units, "z").status, task_core::WorkUnitStatus::Done);
    assert_eq!(adapter.work_unit_contexts("z").len(), 1);
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
}

/// 付記 5.・6.: x の決定 w が、子が `running` の kind task の unit t を指す。子は止まらずに done で終わり、t は `done` に
/// ならずに `blocked(decision)` で子の結び付きを保ち、t に依存する z は `ready` にならない。w に答えると t は `running` に
/// 戻り（解放の遷移の行き先が `running`）、次の照合が同じ子の done を `WorkUnitCommitted` 付きで写し、z が dispatch される。
#[tokio::test]
async fn needed_before_hold_child_unit() {
    use task_core::WorkUnitStatus::{Blocked, Done, Running};
    let (dirs, adapter, store, root_id, mut d) = decision_while_child_runs().await;
    let child = assert_child_held(&adapter, &store, root_id);

    let w = decision(&store, root_id, "w");
    let before = last_seq(&store, root_id);
    let outcome = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["t".to_string()]);
    let moves = transitions_after(&store, root_id, "t", before);
    assert_eq!(moves.len(), 1, "{moves:?}");
    assert_eq!(
        (moves[0].1, moves[0].2, moves[0].3.as_str()),
        (Blocked, Running, "decision_answered")
    );
    run_until_quiet(&mut d, &store, 1500).await;
    let moves = transitions_after(&store, root_id, "t", before);
    assert_eq!(
        (moves[1].1, moves[1].2, moves[1].3.as_str()),
        (Running, Done, "child_done"),
        "{moves:?}"
    );
    assert_child_done_mirrored(dirs[0].path(), &adapter, &store, root_id, &child);
    assert_replay_is_clean(&store);
}

/// t の行の子の結び付き（`child_task_id`・`head_commit`・`base_commit`）。
fn child_link(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
) -> (Option<String>, Option<String>, Option<String>) {
    let units = store.work_units_for(root_id).unwrap();
    let t = unit(&units, "t");
    (
        t.child_task_id.clone(),
        t.head_commit.clone(),
        t.base_commit.clone(),
    )
}

/// 付記 6.（選択肢 I）: t を子の done の時点で止めた後、人が w を残したまま replan（leaf q を足す。origin human）する。replan は
/// t を `running` で持ち越して子の結び付きを保ち（新しい子を作らない）、次の照合で t は再び `blocked(decision)` になる。w に
/// 答えると同じ子の done が `WorkUnitCommitted` 付きで写る。
#[tokio::test]
async fn needed_before_hold_replan_while_child_held() {
    use task_core::WorkUnitStatus::{Blocked, Running};
    let (dirs, adapter, store, root_id, mut d) = decision_while_child_runs().await;
    let child = assert_child_held(&adapter, &store, root_id);
    let link = child_link(&store, root_id);

    let before = last_seq(&store, root_id);
    human_replan(
        &store,
        root_id,
        child_plan(vec![], vec![leaf("q", "s1", &[])]),
    );
    assert_eq!(
        child_link(&store, root_id),
        link,
        "the replan keeps the child"
    );
    assert_replay_is_clean(&store);
    run_until_quiet(&mut d, &store, 1500).await;
    let moves = transitions_after(&store, root_id, "t", before);
    let shape: Vec<_> = moves
        .iter()
        .map(|(_, from, to, reason)| (*from, *to, reason.as_str()))
        .collect();
    assert_eq!(
        shape,
        vec![
            (Blocked, Running, "replan v2"),
            (Running, Blocked, "decision")
        ],
        "{moves:?}"
    );
    assert_eq!(assert_child_held(&adapter, &store, root_id).id, child.id);
    assert_eq!(child_link(&store, root_id), link);
    assert_eq!(
        unit_status(&store, root_id, "q"),
        Some(task_core::WorkUnitStatus::Done)
    );

    let w = decision(&store, root_id, "w");
    let outcome = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["t".to_string()]);
    run_until_quiet(&mut d, &store, 1500).await;
    assert_child_done_mirrored(dirs[0].path(), &adapter, &store, root_id, &child);
    assert_replay_is_clean(&store);
}

/// 付記 6.: t の子が `running` の間に人の replan が計画の決定 w（`needed_before: ["t"]`、origin human）を足し、子の done の時点で
/// t は止まる。次の人の replan が w を計画から消す（取り下げ）。replan は t を `running` で持ち越し、次の照合が同じ子の done を
/// `WorkUnitCommitted` 付きで写す（子は作り直さない）。
#[tokio::test]
async fn needed_before_hold_replan_drops_child_hold() {
    let (dirs, adapter, gated, store, root_id, mut d) = child_running(None).await;
    tick_until(&mut d, &store, "x done", |s| {
        unit_status(s, root_id, "x") == Some(task_core::WorkUnitStatus::Done)
    })
    .await;
    human_replan(
        &store,
        root_id,
        child_plan(vec![decision_spec("w", &["t"])], vec![]),
    );
    assert_eq!(
        decision(&store, root_id, "w").request.raised_by.origin,
        task_core::DecisionOrigin::Human
    );
    gated.open("t", 1);
    run_until_quiet(&mut d, &store, 1500).await;
    let child = assert_child_held(&adapter, &store, root_id);
    let link = child_link(&store, root_id);

    human_replan(&store, root_id, child_plan(vec![], vec![]));
    assert_eq!(
        decision(&store, root_id, "w").status,
        task_core::DecisionStatus::Withdrawn
    );
    assert_eq!(
        child_link(&store, root_id),
        link,
        "the replan keeps the child"
    );
    assert_replay_is_clean(&store);
    run_until_quiet(&mut d, &store, 1500).await;
    assert_child_done_mirrored(dirs[0].path(), &adapter, &store, root_id, &child);
    assert_replay_is_clean(&store);
}

// --- ADR-0079 付記（2026-12-09）8.（unit hold-promote）: 後からの採用（`tree_adopt::prepare_adopt` の `release_dependents`）と
// `external_deps::settle_external` の昇格。既存の試験（`tree_branches.rs` の採用、`unit_task_deps.rs` の `task:` 依存、
// 01M9BPT8T211 の `_dependency_ready`）は決定の無い節点の昇格か、dispatch gate の昇格（`hold::promotions`）しか通らない。
// 指された unit を決定を見ずに `ready` と記録しても、dispatch の前の止め直しが起こす前に止めるので、dispatch を見る試験では
// 検出できない。ここでは dispatcher を回さず、書き込みの直後の行と event を見る。

/// 決定を出した時点の止めを通さずに、節点 `node_id` に open の決定 `key`（`needed_before`、origin human）を記録する。
/// 昇格の時点で指された unit がまだ `pending` の形（基準の commit では人・CoS の replan が版の後に止めを積まない。経路 3）を、
/// 他の経路の直し方によらずに作る。
fn raise_unheld_decision(
    store: &Arc<SqliteStore>,
    node_id: TaskId,
    key: &str,
    needed_before: &[&str],
) {
    raise_decision_from(
        store,
        node_id,
        key,
        needed_before,
        task_core::DecisionOrigin::Human,
    );
}

/// [`raise_unheld_decision`] の出どころを選べる形（worker の決定は replan が計画から消えても取り下げない）。
fn raise_decision_from(
    store: &Arc<SqliteStore>,
    node_id: TaskId,
    key: &str,
    needed_before: &[&str],
    origin: task_core::DecisionOrigin,
) {
    let node = store.get(node_id).unwrap().unwrap();
    let spec: task_core::decision::DecisionSpec =
        serde_json::from_value(decision_spec(key, needed_before)).unwrap();
    let request = task_core::decision::request_from_spec(
        &spec,
        task_ops::tree::decision_path(store.as_ref(), &node).unwrap(),
        task_core::DecisionRaisedBy {
            task_id: node_id,
            run_id: None,
            origin,
        },
    );
    store
        .append_event(
            node_id,
            &Event::DecisionRequested {
                decision: Box::new(request),
            },
        )
        .unwrap();
}

/// 案件の root に、kind task の unit p1（`adopt: <target>`）と p1 に依存する leaf y（段 s1）の計画を人が採用する
/// （`PUT /tasks/{id}/execution-plan` と同じ `adopt_human_plan`）。target は `target_status`。`before` の決定は採用の前に
/// root に記録する（[`raise_unheld_decision`]）。
fn adopt_tree(
    dir: &std::path::Path,
    target_status: Status,
    before: &[(&str, &[&str])],
) -> (
    Arc<SqliteStore>,
    TaskId,
    TaskId,
    task_ops::execution::HumanPlanAdopted,
) {
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let now = OffsetDateTime::now_utc();
    let project = task_core::Project {
        auto_advance: false,
        slug: None,
        id: task_core::ProjectId::new(),
        title: "adopt".to_string(),
        request: "do it".into(),
        status: task_core::ProjectStatus::Active,
        workspace: None,
        archived_at: None,
        paused_from: None,
        created_at: now,
        updated_at: now,
    };
    store.project_create(&project).unwrap();
    let mut target = root_task(dir);
    target.title = "already delivered".into();
    target.status = target_status;
    target.project_id = Some(project.id);
    store.create_task(&target, vec![]).unwrap();
    let mut root = root_task(dir);
    root.project_id = Some(project.id);
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    for (key, needed_before) in before {
        raise_unheld_decision(&store, root_id, key, needed_before);
    }
    let mut p1 = task_unit("p1", "s1", &[], "true");
    p1["adopt"] = serde_json::json!(target.id.to_string());
    let plan = v3_plan(vec![stage("s1", false)], vec![p1, leaf("y", "s1", &["p1"])]);
    let outcome = task_ops::execution::adopt_human_plan(
        store.as_ref(),
        root_id,
        serde_json::from_str(&plan).unwrap(),
        super::super::tree::tree_limits(),
        "human",
        now,
    )
    .unwrap_or_else(|e| panic!("adopt the human plan: {e}"));
    (store, root_id, target.id, outcome)
}

/// unit `key` の遷移の `to:reason`（順に）。
fn unit_moves(store: &Arc<SqliteStore>, root_id: TaskId, key: &str) -> Vec<String> {
    store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| match e {
            Event::WorkUnitTransitioned {
                key: k, to, reason, ..
            } if k == key => Some(format!("{to:?}:{reason}")),
            _ => None,
        })
        .collect()
}

/// (c) 後からの採用（`POST /tasks/{id}/tree/adopt` の `tree_adopt::prepare_adopt`）: p1 に終わった task を結ぶと、
/// `release_dependents` が p1 に依存する y を昇格させる。その時点で y は open の決定 w に指されているので、採用の
/// 書き込みの直後に y は `blocked(decision)` で、`ready` の遷移は記録されていない。w に答えると y は `ready` に戻る。
#[tokio::test]
async fn needed_before_hold_tree_adopt() {
    let dir = tempfile::tempdir().unwrap();
    let (store, root_id, target_id, outcome) = adopt_tree(dir.path(), Status::Ready, &[]);
    assert!(!outcome.adoptions[0].adopted, "{:?}", outcome.adoptions);
    raise_unheld_decision(&store, root_id, "w", &["y"]);
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "y").status, task_core::WorkUnitStatus::Pending);
    assert_eq!(unit(&units, "p1").child_task_id, None);

    for trigger in [Trigger::Dispatch, Trigger::WorkerDone, Trigger::ReviewPass] {
        store.apply_transition(target_id, trigger, None).unwrap();
    }
    assert_eq!(store.get(target_id).unwrap().unwrap().status, Status::Done);
    let adopted = task_ops::tree_adopt::adopt(
        store.as_ref(),
        root_id,
        &task_ops::tree_adopt::AdoptRequest {
            task_id: target_id,
            stage: "s1".into(),
            unit_key: "p1".into(),
        },
        &super::super::tree::tree_limits().tree,
        "human",
        OffsetDateTime::now_utc(),
    )
    .unwrap_or_else(|e| panic!("adopt: {e}"));
    assert!(adopted.adopted);

    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "p1").status, task_core::WorkUnitStatus::Done);
    assert!(blocked_by_decision(&units, "y"), "{:?}", unit(&units, "y"));
    let moves = unit_moves(&store, root_id, "y");
    assert_eq!(
        moves.last().map(String::as_str),
        Some("Blocked:decision"),
        "{moves:?}"
    );
    assert!(
        !moves.iter().any(|m| m.starts_with("Ready:")),
        "y was recorded as ready: {moves:?}"
    );

    let w = decision(&store, root_id, "w");
    let released = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(released.resumed, vec!["y".to_string()]);
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "y").status, task_core::WorkUnitStatus::Ready);
    assert_replay_is_clean(&store);
}

/// (c) `external_deps::settle_external`: y の `task:` 依存先が done で既定 branch に入ると、`settle_external` が y を昇格させる。
/// その時点で y は open の決定 w に指されているので、書き込みの直後に y は `blocked(decision)` で、`ready` の遷移は
/// 記録されていない。w に答えると y は戻り、次の `settle_external` が `ready`（`task_dependency_met`）にする。
/// fixture（`unit_task_deps::fixture`）は v2 の計画が `task:` の key を受けないので y の行に依存を直接書く（計画に無い依存）。
/// replay はその行の `depends_on`・`spec_json` だけが計画と違うので、fixture の直後の不一致を基準にし、試験の書き込みが
/// 新しい不一致を足さないことを確かめる（task・計画・決定の replay は [`assert_replay_is_clean`] と同じく空）。
#[tokio::test]
async fn needed_before_hold_settle_external() {
    let dir = tempfile::tempdir().unwrap();
    let fx = super::super::unit_task_deps::fixture(dir.path(), Status::Done, &["y"], &["y"]);
    super::super::unit_task_deps::git(
        &fx.dep_repo,
        &["merge", "--no-ff", "-m", "merge", &fx.branch],
    );
    let (store, owner) = (fx.store.clone(), fx.owner.id);
    let fixture_shape = unit_replay_mismatches(&store);
    raise_unheld_decision(&store, owner, "w", &["y"]);
    let units = store.work_units_for(owner).unwrap();
    assert_eq!(unit(&units, "y").status, task_core::WorkUnitStatus::Pending);

    let settled = task_ops::external_deps::settle_external(
        store.as_ref(),
        owner,
        &units,
        &std::collections::BTreeSet::new(),
    )
    .unwrap();
    assert!(settled.changed);
    let units = store.work_units_for(owner).unwrap();
    assert!(blocked_by_decision(&units, "y"), "{:?}", unit(&units, "y"));
    let moves = unit_moves(&store, owner, "y");
    assert_eq!(
        moves.last().map(String::as_str),
        Some("Blocked:decision"),
        "{moves:?}"
    );
    assert!(
        !moves.iter().any(|m| m.starts_with("Ready:")),
        "y was recorded as ready: {moves:?}"
    );

    let w = decision(&store, owner, "w");
    let released = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(released.resumed, vec!["y".to_string()]);
    let units = store.work_units_for(owner).unwrap();
    task_ops::external_deps::settle_external(
        store.as_ref(),
        owner,
        &units,
        &std::collections::BTreeSet::new(),
    )
    .unwrap();
    let units = store.work_units_for(owner).unwrap();
    assert_eq!(unit(&units, "y").status, task_core::WorkUnitStatus::Ready);
    assert_eq!(
        unit_moves(&store, owner, "y").last().map(String::as_str),
        Some("Ready:task_dependency_met")
    );
    assert_replay_is_clean_but(&store, &fixture_shape);
}

/// work unit の replay の不一致（`Debug` の文字列）。
fn unit_replay_mismatches(store: &Arc<SqliteStore>) -> Vec<String> {
    let (wu, _runs, _plans, _) =
        task_ops::replay::check_and_apply_execution(store.as_ref(), false).unwrap();
    wu.iter().map(|m| format!("{m:?}")).collect()
}

/// [`assert_replay_is_clean`] と同じ検査で、work unit の不一致だけは fixture の基準 `baseline` と同じであること。
fn assert_replay_is_clean_but(store: &Arc<SqliteStore>, baseline: &[String]) {
    let report = task_ops::replay::replay(store.as_ref()).unwrap();
    assert!(report.mismatches.is_empty(), "{:?}", report.mismatches);
    let (_wu, _runs, plans, _) =
        task_ops::replay::check_and_apply_execution(store.as_ref(), false).unwrap();
    assert!(plans.is_empty(), "{plans:?}");
    assert_eq!(unit_replay_mismatches(store), baseline);
    let (decisions, _) =
        task_ops::replay::check_and_apply_decisions(store.as_ref(), false).unwrap();
    assert!(decisions.is_empty(), "{decisions:?}");
}

/// 回帰（付記 8. の `apply_plan_adoptions`）: 人の初回の採用で p1 に終わった task を結ぶ。採用の前に root にあった決定 w
/// （y を指す、origin human）は計画に無いので同じ採用で取り下げられる。y は w だけに指されているので止まらず `ready`
/// になる（昇格の側で先に止めると、同じ採用で取り下げた決定に指された y まで止まる）。
#[tokio::test]
async fn needed_before_hold_plan_adoption_withdrawn() {
    let dir = tempfile::tempdir().unwrap();
    let (store, root_id, _target, outcome) = adopt_tree(dir.path(), Status::Done, &[("w", &["y"])]);
    assert!(outcome.adoptions[0].adopted, "{:?}", outcome.adoptions);
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "p1").status, task_core::WorkUnitStatus::Done);
    assert_eq!(unit(&units, "y").status, task_core::WorkUnitStatus::Ready);
    assert_eq!(
        unit_moves(&store, root_id, "y"),
        vec!["Ready:dependency_ready".to_string()]
    );
    assert_eq!(
        decision(&store, root_id, "w").status,
        task_core::DecisionStatus::Withdrawn
    );
    assert_replay_is_clean(&store);
}

// --- ADR-0079 付記（2026-12-09）9.（unit hold-replan）: replan の止めを版の event と同じ transaction に積む。既存の試験
// （`_after_human_replan` ほか）は replan の後に dispatcher を回し、dispatch の前の止め直し（`hold::ready_holds`）が `ready` の
// unit を止めた後の行しか見ないので、replan が待ちのある unit を `ready` と記録したこと（人・CoS・celerisctl の replan）と、
// planner の replan が止めを採用と別の transaction で積むことを検出できない。ここでは dispatcher を回さず、replan の
// 書き込みの直後の行と event を見る。

/// 人の計画 v1（段 s1 の leaf x・y）を採用し、x の worker の決定 w（`needed_before: ["y"]`）を記録して、dispatch の前の
/// 止め直しで y を `blocked(decision)` にする（x の run が w を出して y を止めた形）。
fn worker_decision_holds_y(dir: &std::path::Path) -> (Arc<SqliteStore>, TaskId) {
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir);
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let v1 = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("x", "s1", &[]), leaf("y", "s1", &[])],
    );
    adopt_v1(&store, root_id, v1);
    raise_decision_from(
        &store,
        root_id,
        "w",
        &["y"],
        task_core::DecisionOrigin::Worker,
    );
    task_ops::decision::hold::rehold_ready(store.as_ref(), root_id).unwrap();
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "y"), "{units:?}");
    (store, root_id)
}

/// 人の計画を初めて採用する（`PUT /tasks/{id}/execution-plan` と同じ `adopt_human_plan`）。
fn adopt_v1(store: &Arc<SqliteStore>, root_id: TaskId, plan: String) {
    task_ops::execution::adopt_human_plan(
        store.as_ref(),
        root_id,
        serde_json::from_str(&plan).unwrap(),
        super::super::tree::tree_limits(),
        "human",
        OffsetDateTime::now_utc(),
    )
    .unwrap_or_else(|e| panic!("adopt v1: {e}"));
}

/// planner の replan（`planner_flow` の採用と同じ `prepare_adoption` → `adopt_prepared`）。計画の上限は最後の試行と同じく
/// 外して検証し、超えた分は `unit_gate_plan` が dispatcher の上限で止める。
fn planner_replan(
    d: &Dispatcher,
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    plan: String,
) -> task_core::ExecutionPlanRow {
    let task = store.get(root_id).unwrap().unwrap();
    let spec: task_core::ExecutionPlanSpec = serde_json::from_str(&plan).unwrap();
    let active = store.execution_plan_active(root_id).unwrap().unwrap();
    let done =
        task_core::replan_done_work_units(&active.spec, &store.work_units_for(root_id).unwrap());
    let limits = task_ops::tree_plan::relaxed_tree_plan_limits(d.config.execution.limits);
    let ctx = task_core::PlanContext {
        origin: task_core::PlanOrigin::Planner,
        depth: task_core::tree::depth_of(&task),
    };
    let validated = task_core::execution_plan::validate_with(&spec, limits, &done, ctx)
        .unwrap_or_else(|e| panic!("validate: {e:?}"));
    let now = OffsetDateTime::now_utc();
    let Ok(prepared) = d.prepare_adoption(&task, validated, true, &done, limits, now) else {
        panic!("prepare the planner replan");
    };
    d.adopt_prepared(&task, "planner-replan", prepared, true, now)
        .unwrap_or_else(|e| panic!("adopt the planner replan: {e}"))
}

/// 初回の planner の採用（`planner_flow` の採用と同じ `prepare_adoption` → `adopt_prepared`、replan でない）。上限は最後の試行と
/// 同じく外して検証する。返すのは採用した版と、`adopt_prepared` の間に書き込み接続を取った回数。
fn planner_adopt_v1(
    d: &Dispatcher,
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    plan: String,
) -> (task_core::ExecutionPlanRow, u64) {
    let task = store.get(root_id).unwrap().unwrap();
    let spec: task_core::ExecutionPlanSpec = serde_json::from_str(&plan).unwrap();
    let limits = task_ops::tree_plan::relaxed_tree_plan_limits(d.config.execution.limits);
    let ctx = task_core::PlanContext {
        origin: task_core::PlanOrigin::Planner,
        depth: task_core::tree::depth_of(&task),
    };
    let validated = task_core::execution_plan::validate_with(&spec, limits, &[], ctx)
        .unwrap_or_else(|e| panic!("validate: {e:?}"));
    let now = OffsetDateTime::now_utc();
    let Ok(prepared) = d.prepare_adoption(&task, validated, false, &[], limits, now) else {
        panic!("prepare the planner adoption");
    };
    let locks = store.lock_counts();
    let plan = d
        .adopt_prepared(&task, "planner-v1", prepared, false, now)
        .unwrap_or_else(|e| panic!("adopt the planner plan: {e}"));
    (plan, store.lock_counts().since(locks).writer)
}

/// 初回の planner の採用（付記 9.、表の 16）: 計画の決定 p（origin planner、`needed_before: ["y"]`）に指された y、`leaf_too_large` の
/// big、段あたりの上限を超える extra は、採用の commit の時点で `blocked(decision)` で、止めの遷移（`ready` → `blocked`）は版の event
/// の後に同じ書き込みで積まれる（`adopt_prepared` は書き込み接続を 1 回だけ取る）。直す前は採用の後の 2 回目の
/// 書き込み（dispatcher の別の関数）で止め、その間は 3 つが `ready` だった（event の並びは同じなので、既存の試験は書き込みの回数を見ずに検出できない）。
/// x は `ready` のまま。決定に答えると戻る。
#[tokio::test]
async fn needed_before_hold_planner_adopt_gate() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let mut d = tree_dispatcher(&store, Arc::new(DecisionAdapter::new(vec![])));
    d.config.execution.limits.tree.max_depth = 1;
    d.config.execution.limits.tree.auto_leaf = false;
    d.config.execution.limits.tree.max_units_per_stage = 3;
    let mut big = leaf("big", "s1", &[]);
    big["features"] = serde_json::json!({"expected_length": "high", "cross_cutting": "high"});
    let units = vec![
        leaf("x", "s1", &[]),
        leaf("y", "s1", &[]),
        big,
        leaf("extra", "s1", &[]),
    ];
    let v1 = with_decisions(
        v3_plan(vec![stage("s1", false)], units),
        vec![decision_spec("p", &["y"])],
    );
    let before = last_seq(&store, root_id);
    let (plan, writes) = planner_adopt_v1(&d, &store, root_id, v1);
    assert_eq!(plan.version, 1);
    assert_eq!(writes, 1, "the adoption and its holds are one write");
    let planned = store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .find(|(_, e)| matches!(e, Event::ExecutionPlanned { .. }))
        .map(|(seq, _)| seq)
        .expect("the version's event");
    let units = store.work_units_for(root_id).unwrap();
    for key in ["y", "big", "extra"] {
        assert!(
            blocked_by_decision(&units, key),
            "{key}: {:?}",
            unit(&units, key)
        );
        let moves = moves_after(&store, root_id, key, before);
        assert_eq!(moves.len(), 1, "{key}: {moves:?}");
        assert_eq!(moves[0].1, "Blocked:decision", "{key}: {moves:?}");
        assert!(moves[0].0 > planned, "{key}: {moves:?}");
    }
    assert_eq!(unit(&units, "x").status, task_core::WorkUnitStatus::Ready);
    let p = decision(&store, root_id, "p");
    assert_eq!(
        p.request.raised_by.origin,
        task_core::DecisionOrigin::Planner
    );
    assert_eq!(p.request.needed_before, vec!["y".to_string()]);
    let too_large = decision(&store, root_id, "leaf_too_large:big");
    assert_eq!(too_large.request.needed_before, vec!["big".to_string()]);
    let limit = store
        .decisions_list(Some(root_id))
        .unwrap()
        .into_iter()
        .find(|r| r.kind == task_core::DecisionKind::Limit)
        .expect("the limit decision");
    assert_eq!(limit.request.needed_before, vec!["extra".to_string()]);
    answer(&store, &p.id, Some("manual"), None);
    answer(&store, &too_large.id, Some("run-as-leaf"), None);
    answer(&store, &limit.id, Some("raise-once"), None);
    let units = store.work_units_for(root_id).unwrap();
    for key in ["y", "big", "extra"] {
        assert_eq!(
            unit(&units, key).status,
            task_core::WorkUnitStatus::Ready,
            "{key}"
        );
    }
    assert_replay_is_clean(&store);
}

/// unit `key` の `seq` が `after` より後の遷移（`seq` と `to:reason`）。
fn moves_after(
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    key: &str,
    after: u64,
) -> Vec<(u64, String)> {
    store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .filter(|(seq, _)| *seq > after)
        .filter_map(|(seq, e)| match e {
            Event::WorkUnitTransitioned {
                key: k, to, reason, ..
            } if k == key => Some((seq, format!("{to:?}:{reason}"))),
            _ => None,
        })
        .collect()
}

/// replan（`seq` が `before` より後）の直後に unit `key` が `blocked(decision)` で、`ready` の遷移が無く、最後の遷移が
/// 版の event（`ExecutionPlanned`）の後の止め（理由 `decision`）。
fn assert_held_by_the_replan(store: &Arc<SqliteStore>, root_id: TaskId, key: &str, before: u64) {
    let units = store.work_units_for(root_id).unwrap();
    assert!(
        blocked_by_decision(&units, key),
        "{key}: {:?}",
        unit(&units, key)
    );
    let planned = store
        .events_for(root_id)
        .unwrap()
        .into_iter()
        .filter(|(seq, _)| *seq > before)
        .find(|(_, e)| matches!(e, Event::ExecutionPlanned { .. }))
        .map(|(seq, _)| seq)
        .expect("the replan's ExecutionPlanned");
    let moves = moves_after(store, root_id, key, before);
    assert!(
        !moves.iter().any(|(_, m)| m.starts_with("Ready:")),
        "{key} was recorded ready: {moves:?}"
    );
    let (hold_seq, last) = moves.last().expect("the hold");
    assert_eq!(last, "Blocked:decision", "{moves:?}");
    assert!(
        *hold_seq > planned,
        "the hold follows the version's event ({planned}): {moves:?}"
    );
}

/// (d) 人の replan（`PUT` の本体、origin human）: x の worker の決定 w が y を指したまま、y を持ち越して z を足す。replan の
/// 書き込みの直後（dispatch の前）に y は `blocked(decision)` で、遷移は「`replan v2` で `pending`」→「`decision` で `blocked`」
/// （版の event の後）。`ready` は記録しない。z は `ready`、w は open のまま。
#[tokio::test]
async fn needed_before_hold_replan_same_tx() {
    let dir = tempfile::tempdir().unwrap();
    let (store, root_id) = worker_decision_holds_y(dir.path());
    let before = last_seq(&store, root_id);
    let v2 = v3_plan(
        vec![stage("s1", false)],
        vec![
            leaf("x", "s1", &[]),
            leaf("y", "s1", &[]),
            leaf("z", "s1", &[]),
        ],
    );
    human_replan(&store, root_id, v2);
    assert_held_by_the_replan(&store, root_id, "y", before);
    let moves: Vec<String> = moves_after(&store, root_id, "y", before)
        .into_iter()
        .map(|(_, m)| m)
        .collect();
    assert_eq!(moves, vec!["Pending:replan v2", "Blocked:decision"]);
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "z").status, task_core::WorkUnitStatus::Ready);
    assert_eq!(
        decision(&store, root_id, "w").status,
        task_core::DecisionStatus::Open
    );
    assert_replay_is_clean(&store);
}

/// (d) planner の replan（`adopt_prepared`）: 同じ形で、止めは採用の後の別の書き込みでなく、版の
/// event の後に同じ transaction で積まれる（`ready` の遷移が無い）。
#[tokio::test]
async fn needed_before_hold_planner_replan_same_tx() {
    let dir = tempfile::tempdir().unwrap();
    let (store, root_id) = worker_decision_holds_y(dir.path());
    let d = tree_dispatcher(&store, Arc::new(DecisionAdapter::new(vec![])));
    let before = last_seq(&store, root_id);
    let v2 = v3_plan(
        vec![stage("s1", false)],
        vec![
            leaf("x", "s1", &[]),
            leaf("y", "s1", &[]),
            leaf("z", "s1", &[]),
        ],
    );
    let plan = planner_replan(&d, &store, root_id, v2);
    assert_eq!(plan.version, 2);
    assert_held_by_the_replan(&store, root_id, "y", before);
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "z").status, task_core::WorkUnitStatus::Ready);
    assert_replay_is_clean(&store);
}

/// 回帰（付記 9. の順）: worker の決定 w が段 s2 を指して open のとき、planner の replan が s2 に `leaf_too_large` の leaf big と
/// 段あたりの上限を超える unit extra を置く。commit の直後に big・extra は `blocked(decision)` で、gate の決定
/// （`leaf_too_large:big`・`limit`）に名指しされる（決定の止めを先に積むと gate の止めの対象から外れる）。w に答えても
/// 止まったままで、gate の決定に答えると戻る。
#[tokio::test]
async fn needed_before_hold_replan_gate_combo() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let stages = || vec![stage("s1", false), stage("s2", false)];
    adopt_v1(
        &store,
        root_id,
        v3_plan(stages(), vec![leaf("x", "s1", &[]), leaf("a", "s2", &[])]),
    );
    raise_decision_from(
        &store,
        root_id,
        "w",
        &["stage:s2"],
        task_core::DecisionOrigin::Worker,
    );
    let mut d = tree_dispatcher(&store, Arc::new(DecisionAdapter::new(vec![])));
    d.config.execution.limits.tree.max_depth = 1;
    d.config.execution.limits.tree.auto_leaf = false;
    d.config.execution.limits.tree.max_units_per_stage = 2;
    let mut big = leaf("big", "s2", &[]);
    big["features"] = serde_json::json!({"expected_length": "high", "cross_cutting": "high"});
    let v2 = v3_plan(
        stages(),
        vec![
            leaf("x", "s1", &[]),
            leaf("a", "s2", &[]),
            big,
            leaf("extra", "s2", &[]),
        ],
    );
    let before = last_seq(&store, root_id);
    planner_replan(&d, &store, root_id, v2);
    let units = store.work_units_for(root_id).unwrap();
    for key in ["a", "big", "extra"] {
        assert!(
            blocked_by_decision(&units, key),
            "{key}: {:?}",
            unit(&units, key)
        );
        let moves = moves_after(&store, root_id, key, before);
        assert!(
            !moves.iter().any(|(_, m)| m.starts_with("Ready:")),
            "{key}: {moves:?}"
        );
    }
    let too_large = decision(&store, root_id, "leaf_too_large:big");
    assert_eq!(too_large.request.needed_before, vec!["big".to_string()]);
    let limit = store
        .decisions_list(Some(root_id))
        .unwrap()
        .into_iter()
        .find(|r| r.kind == task_core::DecisionKind::Limit)
        .expect("the limit decision");
    assert_eq!(limit.request.needed_before, vec!["extra".to_string()]);
    let w = decision(&store, root_id, "w");
    answer(&store, &w.id, Some("manual"), None);
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "big"), "{units:?}");
    assert!(blocked_by_decision(&units, "extra"), "{units:?}");
    assert_eq!(unit(&units, "a").status, task_core::WorkUnitStatus::Pending);
    answer(&store, &too_large.id, Some("run-as-leaf"), None);
    answer(&store, &limit.id, Some("raise-once"), None);
    let units = store.work_units_for(root_id).unwrap();
    for key in ["big", "extra"] {
        assert_eq!(
            unit(&units, key).status,
            task_core::WorkUnitStatus::Pending,
            "{key}"
        );
    }
    assert_replay_is_clean(&store);
}

/// 回帰: 計画の決定 p（origin human、`needed_before: ["y"]`）に止められた y は、p を計画から消す人の replan の後に止まらない
/// （p は同じ replan で取り下げられ、止めは取り下げた後の決定の行で判定する）。
#[tokio::test]
async fn needed_before_hold_replan_withdrawn_decision() {
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir.path());
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let units = || vec![leaf("x", "s1", &[]), leaf("y", "s1", &[])];
    adopt_v1(
        &store,
        root_id,
        with_decisions(
            v3_plan(vec![stage("s1", false)], units()),
            vec![decision_spec("p", &["y"])],
        ),
    );
    assert!(blocked_by_decision(
        &store.work_units_for(root_id).unwrap(),
        "y"
    ));
    human_replan(&store, root_id, v3_plan(vec![stage("s1", false)], units()));
    assert_eq!(
        decision(&store, root_id, "p").status,
        task_core::DecisionStatus::Withdrawn
    );
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "y").status, task_core::WorkUnitStatus::Ready);
    assert_replay_is_clean(&store);
}

/// (d) planner の replan が子の failed な kind task の unit t を持ち越し、子 task の上限（`ChildTasks`）で止める。replan の
/// 直後の t は `blocked(decision)` で `child_task_id`・`head_commit` が無く（同じ unit から次の子を作る）、`ready` の遷移が
/// 無く、replay は同じ行を作る（「replan v2」の遷移が `pending` でも replay は子の結び付きを外す）。
#[tokio::test]
async fn needed_before_hold_replan_failed_child_limit() {
    let (repo, ws) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let v1 = v3_plan(
        vec![stage("s1", false)],
        vec![task_unit("t", "s1", &[], "false")],
    );
    let adapter = Arc::new(DecisionAdapter::new(vec![v1]));
    let (store, root_id, mut d) = parallel_tree(repo.path(), ws.path(), adapter);
    d.config.execution.max_replans = 0;
    tick_until(&mut d, &store, "t failed", |s| {
        unit_status(s, root_id, "t") == Some(task_core::WorkUnitStatus::Failed)
    })
    .await;
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert_eq!(unit(&units, "t").status, task_core::WorkUnitStatus::Failed);
    assert!(unit(&units, "t").child_task_id.is_some(), "{units:?}");
    d.config.execution.limits.tree.max_child_tasks_per_plan = 0;
    let before = last_seq(&store, root_id);
    planner_replan(
        &d,
        &store,
        root_id,
        v3_plan(
            vec![stage("s1", false)],
            vec![task_unit("t", "s1", &[], "true")],
        ),
    );
    assert_held_by_the_replan(&store, root_id, "t", before);
    let units = store.work_units_for(root_id).unwrap();
    let t = unit(&units, "t");
    assert_eq!(
        (t.child_task_id.clone(), t.head_commit.clone()),
        (None, None)
    );
    let limit = store
        .decisions_list(Some(root_id))
        .unwrap()
        .into_iter()
        .rfind(|r| r.kind == task_core::DecisionKind::Limit)
        .expect("the limit decision");
    assert!(
        limit.request.needed_before.contains(&"t".to_string()),
        "{:?}",
        limit.request
    );
    assert_replay_is_clean(&store);
}

// --- ADR-0079 付記（2026-12-09）10.（unit hold-dispatch）: 待ちの規則を同じ transaction で当てられない writer
// （`SqliteStore::recover_work_unit`・credential の再開・repair の行）が書いた unit は、dispatch の前の止め直し
// （`hold::ready_holds`・`rehold_ready`）が起こす前に止める。既存の止め直しの試験は `ready` の unit しか作らない
// （`orphan_work_units.rs` の回収の試験は決定の無い節点で回収する）ので、`recover_work_unit` が checkpoint のある unit を
// `needs_continuation` に戻すと、止め直しを通らずに continuation の run が答えを待たずに起きることを検出できない。

/// 付記 10.・5.: y の continuation の run が走っている間に x の決定 w（`needed_before: ["y"]`）が出る。割り込み
/// （`Trigger::Interrupt`。人のコメントの割り込みと同じ遷移）で task の lease が外れ、次の tick の `abort_stale_runs` が
/// lease を失った y の run を止めて `close_aborted_run` → `SqliteStore::recover_work_unit` が y を `needs_continuation` に
/// 戻す（y の最初の run の checkpoint がある）。continuation の run は起きず、dispatch の前の止め直しが y を
/// `blocked(decision)` にする（止めの遷移の `from` は `needs_continuation`）。w に答えると y は `needs_continuation` に戻り、
/// continuation の run の前置きに答えが入る。
#[tokio::test]
async fn needed_before_hold_reclaimed_run() {
    let (repo, ws) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let v1 = v3_plan(
        vec![stage("s1", false)],
        vec![leaf("x", "s1", &[]), leaf("y", "s1", &[])],
    );
    let inner = Arc::new(
        DecisionAdapter::new(vec![v1])
            .declaring("x", serde_json::json!([decision_spec("w", &["y"])]))
            .scripting(
                "y",
                vec![ScriptedRun {
                    yielded: Some(yielded_checkpoint(1)),
                    decisions: None,
                }],
            ),
    );
    // y の 2 本目（continuation）は開かない（割り込みで止める）。
    let gate = Arc::new(NthRunGate::new(inner.clone(), &[("x", 1), ("y", 2)]));
    let (store, root_id, mut d) = parallel_tree(repo.path(), ws.path(), gate.clone());
    tick_until(
        &mut d,
        &store,
        "y's continuation running while x waits",
        |s| {
            let units = s.work_units_for(root_id).unwrap();
            units.iter().any(|u| {
                u.key == "y"
                    && u.status == task_core::WorkUnitStatus::Running
                    && u.continuations == 1
            }) && unit_status(s, root_id, "x") == Some(task_core::WorkUnitStatus::Running)
        },
    )
    .await;
    gate.open("x", 1);
    tick_until(&mut d, &store, "x done with its decision w", |s| {
        has_decision(s, root_id, "w")
            && unit_status(s, root_id, "x") == Some(task_core::WorkUnitStatus::Done)
    })
    .await;
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::Running),
        "y's continuation runs when x raises w"
    );
    let interrupted_at = last_seq(&store, root_id);
    store
        .apply_transition(root_id, Trigger::Interrupt, None)
        .unwrap();
    run_until_quiet(&mut d, &store, 1500).await;

    let moves = transitions_after(&store, root_id, "y", interrupted_at);
    let shape: Vec<_> = moves
        .iter()
        .map(|(_, from, to, reason)| (*from, *to, reason.as_str()))
        .collect();
    use task_core::WorkUnitStatus::{Blocked, NeedsContinuation, Running};
    assert_eq!(
        shape,
        vec![
            (Running, NeedsContinuation, "aborted"),
            (NeedsContinuation, Blocked, "decision"),
        ],
        "recovered, then held before a continuation: {moves:?}"
    );
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "y"), "{:?}", unit(&units, "y"));
    assert_eq!(adapter_runs(&inner, "y"), 1, "no continuation run before w");
    assert_ne!(store.get(root_id).unwrap().unwrap().status, Status::Done);

    let w = decision(&store, root_id, "w");
    let released_at = last_seq(&store, root_id);
    let outcome = answer(&store, &w.id, Some("manual"), None);
    assert_eq!(outcome.resumed, vec!["y".to_string()]);
    assert_eq!(unit_status(&store, root_id, "y"), Some(NeedsContinuation));
    run_until_quiet(&mut d, &store, 1500).await;
    assert_eq!(
        unit_status(&store, root_id, "y"),
        Some(task_core::WorkUnitStatus::Done)
    );
    // 答えの後の run は `needs_continuation` から起きる（continuation の run）。前置きの checkpoint
    // （`RunContext.continuation`）は、窓の中で checkpoint を持つ最後の run（y の最初の run。割り込みで止めた 2 本目は
    // checkpoint を持たない）から組む（ADR 2026-12-09-wu-continuation-checkpoint D4。`recover_work_unit` が
    // `needs_continuation` を選んだのと同じ導出）。
    let after_answer = transitions_after(&store, root_id, "y", released_at);
    assert_eq!(
        after_answer
            .iter()
            .map(|(_, from, to, reason)| (*from, *to, reason.as_str()))
            .take(2)
            .collect::<Vec<_>>(),
        vec![
            (
                Blocked,
                NeedsContinuation,
                task_ops::decision::RESUME_REASON
            ),
            (NeedsContinuation, Running, "dispatch"),
        ],
        "{after_answer:?}"
    );
    let runs: Vec<task_worker::RunContext> = inner
        .contexts()
        .into_iter()
        .filter(|c| c.work_unit.as_ref().is_some_and(|w| w.key == "y"))
        .collect();
    assert_eq!(
        runs.len(),
        2,
        "the first run and the continuation after the answer"
    );
    assert_eq!(
        runs[1]
            .continuation
            .as_ref()
            .map(|c| c.checkpoint["completed"].clone()),
        Some(serde_json::json!(["step 0"])),
        "the continuation after the answer carries the checkpoint of y's first run"
    );
    assert_eq!(
        runs[1]
            .work_unit
            .as_ref()
            .map(|w| w.human_decisions.clone()),
        Some(vec![
            "- w question w: manual entry（推奨と異なる）".to_string()
        ])
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    drop((repo, ws));
    assert_replay_is_clean(&store);
}
