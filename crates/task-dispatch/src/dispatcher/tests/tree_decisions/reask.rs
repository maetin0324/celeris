//! ADR 2026-12-09-worker-decision-reask: WorkUnit が答えを待っている決定（同じ節点・open・`needed_before` がその unit か
//! その段階、または `needs_decisions`）は、その unit の run の前置きに key・問い・選択肢・推奨の 1 行で出る。worker がその
//! 決定を key と問いを変えずに `result.json` の `decisions` に書くと、新しい決定にはならず unit は答えまで止まる。key の
//! 違う決定は、問いが似ていても今までどおり別の決定として記録され、それぞれ答えられる。
//!
//! 本番（task 01M985CY47M9DDTT43VJNZPJYG、2026-12-08）では、決定 real-llm-pilot-run を待つ real-eval が走り、worker は
//! 待ちを知らずに作業を始め、同じ問いを key real-eval-pilot-output で出し直した。待ちの経路（01M9BPT8T211 と別の task）を
//! 通らずに同じ場面を作るため、unit y の run 1 が決定 w1（`needed_before: self`）を出して止まった後、w1 が open のまま y の
//! run を起こしたときの前置きを dispatcher の関数（`work_unit_prompt_context` → `build_prompt`）で組み、y の run の
//! `result.json` を dispatcher の読み取り（`worker_decisions`）に通す。既存の試験（`worker_declared_decisions`・
//! `needed_before_hold_*`）は止めた unit を答えまで走らせないので、走った run の前置きと出し直しの受け取りを検出できない。
//! 偽のアダプタと一時ディレクトリだけで、実 LLM・外部ネットワーク・壁時計に頼らない（`run_until_quiet` の 20 ms は既存の
//! helper の待ち合わせの間隔で、判定には使わない）。

use super::*;

/// 前置きの答え待ちの節の見出し。
const WAITING_HEADING: &str = "## 答えを待っている決定（ADR 2026-12-09）";

/// 前置きの答え待ちの 1 行（`decision_spec("w1", …)` の key・問い・選択肢・推奨）。
const W1_LINE: &str =
    "- w1 question w1（選択肢: org-vault=org vault / manual=manual entry。推奨: org vault）";

/// 段 s1 に leaf y だけを持つ木で、y の run 1 が決定 w1（`needed_before: self`）を出して止まるまで回す。
async fn held_by_w1(
    dir: &std::path::Path,
) -> (Arc<SqliteStore>, Arc<DecisionAdapter>, Dispatcher, TaskId) {
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let root = root_task(dir);
    let root_id = root.id;
    store.create_task(&root, vec![]).unwrap();
    let v1 = v3_plan(vec![stage("s1", false)], vec![leaf("y", "s1", &[])]);
    let adapter = Arc::new(
        DecisionAdapter::new(vec![v1])
            .declaring("y", serde_json::json!([decision_spec("w1", &["self"])])),
    );
    let mut d = tree_dispatcher(&store, adapter.clone());
    // 決定の無い 1 leaf の計画は root の承認を求めない（`task_core::tree::plan_approval`）。
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "y"), "{units:?}");
    assert_eq!(adapter.work_unit_contexts("y").len(), 1);
    assert_eq!(open_keys(&store), vec!["w1".to_string()]);
    (store, adapter, d, root_id)
}

/// 受信箱の「決定」節（`task_ops::decision::inbox_items`）の key。
fn open_keys(store: &Arc<SqliteStore>) -> Vec<String> {
    task_ops::decision::inbox_items(store.as_ref(), OffsetDateTime::now_utc())
        .unwrap()
        .into_iter()
        .map(|i| i.key)
        .collect()
}

/// y の run を今起こしたときの前置き（dispatcher が WorkUnit の run に渡す文脈 → 全 harness が使う `build_prompt`）。
fn y_prompt(d: &Dispatcher, store: &Arc<SqliteStore>, root_id: TaskId) -> String {
    let units = store.work_units_for(root_id).unwrap();
    let y = unit(&units, "y").clone();
    let wu = d
        .work_unit_prompt_context(root_id, &units, &y, "run-reask")
        .unwrap();
    let task = store.get(root_id).unwrap().unwrap();
    let context = task_worker::RunContext {
        work_unit: Some(wu),
        decision_requests: true,
        ..Default::default()
    };
    task_worker::claude_code::build_prompt(&task, &context, "run-reask", "artifacts")
}

/// y の run が `result.json` に `decisions` を書いて終わったとして、dispatcher の読み取り（`worker_decisions`。worker の
/// 終わりと同じ関数）に通す。返すのは (`self_hold`, 記録する決定の key, 進行の 1 行, 全 event)。
fn y_result(
    d: &Dispatcher,
    store: &Arc<SqliteStore>,
    root_id: TaskId,
    decisions: serde_json::Value,
) -> (bool, Vec<String>, Vec<String>, Vec<Event>) {
    let task = store.get(root_id).unwrap().unwrap();
    let units = store.work_units_for(root_id).unwrap();
    let y = unit(&units, "y").clone();
    let site = d
        .work_unit_checkpoint_site(&task, Some(&y))
        .0
        .expect("y has a work dir");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::write(
        site.join("result.json"),
        serde_json::json!({"summary": "s", "evidence": [], "decisions": decisions}).to_string(),
    )
    .unwrap();
    let found = d
        .worker_decisions(&task, Some(&y), "run-reask")
        .unwrap()
        .expect("the run's decisions are read");
    let keys = found
        .events
        .iter()
        .filter_map(|e| match e {
            Event::DecisionRequested { decision } => Some(decision.key.clone()),
            _ => None,
        })
        .collect();
    let progress = found
        .events
        .iter()
        .filter_map(|e| match e {
            Event::WorkerProgress { msg, .. } => Some(msg.clone()),
            _ => None,
        })
        .collect();
    (found.self_hold, keys, progress, found.events)
}

/// 受け入れ条件 1（前置き）: w1 が open のまま y の run を起こすと、前置きに「答えを待っている決定」の節と w1 の key・問い・
/// 選択肢・推奨の 1 行が入る。w1 に答えると答え待ちの節は消え、答えは「人の決定」節に入る。
#[tokio::test]
async fn worker_reask_prompt_lists_waiting_decision() {
    let dir = tempfile::tempdir().unwrap();
    let (store, adapter, mut d, root_id) = held_by_w1(dir.path()).await;

    let prompt = y_prompt(&d, &store, root_id);
    assert!(prompt.contains(WAITING_HEADING), "{prompt}");
    assert!(prompt.contains(W1_LINE), "{prompt}");

    answer(
        &store,
        &decision(&store, root_id, "w1").id,
        Some("manual"),
        None,
    );
    let prompt = y_prompt(&d, &store, root_id);
    assert!(!prompt.contains(WAITING_HEADING), "{prompt}");
    assert!(
        prompt.contains("- w1 question w1: manual entry（推奨と異なる）"),
        "{prompt}"
    );
    run_until_quiet(&mut d, &store, 1500).await;
    let runs = adapter.work_unit_contexts("y");
    assert_eq!(runs.len(), 2, "y runs again after the answer");
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    assert_replay_is_clean(&store);
}

/// 受け入れ条件 1（出し直し）: y の worker が答え待ちの w1 を key と問いを変えずに `decisions` に書くと、新しい決定は記録
/// されず（受信箱は w1 の 1 件のまま）、y は答えまで止まる（`self_hold`）。進行の 1 行が出し直しを残す。w1 に答えると y が
/// 走り、前置きは答えの 1 行を持つ。
#[tokio::test]
async fn worker_reask_redeclare_waits_without_new_decision() {
    let dir = tempfile::tempdir().unwrap();
    let (store, adapter, mut d, root_id) = held_by_w1(dir.path()).await;

    let (self_hold, recorded, progress, _) = y_result(
        &d,
        &store,
        root_id,
        serde_json::json!([decision_spec("w1", &["self"])]),
    );
    assert!(self_hold, "the re-declared w1 holds y: {progress:?}");
    assert!(recorded.is_empty(), "no new decision: {recorded:?}");
    assert!(
        progress
            .iter()
            .any(|m| m.contains("w1") && m.contains("答えを待っている決定")),
        "{progress:?}"
    );
    assert!(
        !progress.iter().any(|m| m.contains("already used")),
        "the re-declaration is not a rejected re-read: {progress:?}"
    );
    assert_eq!(open_keys(&store), vec!["w1".to_string()]);

    answer(
        &store,
        &decision(&store, root_id, "w1").id,
        Some("manual"),
        None,
    );
    run_until_quiet(&mut d, &store, 1500).await;
    let runs = adapter.work_unit_contexts("y");
    assert_eq!(runs.len(), 2, "y runs again after the answer");
    assert_eq!(
        runs[1].human_decisions,
        vec!["- w1 question w1: manual entry（推奨と異なる）".to_string()]
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    assert!(open_keys(&store).is_empty());
    // 答えた後の y の決定は読み直し（今までどおり捨てる）で、y を止めない。
    let (self_hold, recorded, progress, _) = y_result(
        &d,
        &store,
        root_id,
        serde_json::json!([decision_spec("w1", &["self"])]),
    );
    assert!(!self_hold, "{progress:?}");
    assert!(recorded.is_empty());
    assert!(
        progress.iter().any(|m| m.contains("already used")),
        "{progress:?}"
    );
    assert_replay_is_clean(&store);
}

/// 受け入れ条件 2: 判定の規則に当たらない決定は今までどおり別の件になる。y が答えを待っている間に y の run が出した
/// key の違う決定 w2（同じ節点・同じ unit・似た問い）は新しい決定として記録され、受信箱に w1・w2 の 2 件が並び、それぞれ
/// 答えられる。w1 だけ答えても y は w2 を待ち、w2 に答えると y が走って 2 つの答えを前置きに持つ。key が同じで問いが違う
/// 要求は、今までどおり受け付けなかった要求のまとめ（`rejected`）として人に出る（2026-11-18 D3）。
#[tokio::test]
async fn worker_reask_other_question_stays_separate() {
    let dir = tempfile::tempdir().unwrap();
    let (store, adapter, mut d, root_id) = held_by_w1(dir.path()).await;

    let mut changed = decision_spec("w1", &["self"]);
    changed["question"] = serde_json::json!("question w1, asked differently");
    let (self_hold, recorded, _, _) = y_result(&d, &store, root_id, serde_json::json!([changed]));
    assert!(self_hold);
    assert_eq!(recorded, vec!["rejected".to_string()]);

    let (self_hold, recorded, _, events) = y_result(
        &d,
        &store,
        root_id,
        serde_json::json!([decision_spec("w2", &["self"])]),
    );
    assert!(self_hold);
    assert_eq!(recorded, vec!["w2".to_string()]);
    for e in &events {
        store.append_event(root_id, e).unwrap();
    }
    assert_eq!(open_keys(&store), vec!["w1".to_string(), "w2".to_string()]);

    answer(
        &store,
        &decision(&store, root_id, "w1").id,
        Some("manual"),
        None,
    );
    run_until_quiet(&mut d, &store, 1500).await;
    let units = store.work_units_for(root_id).unwrap();
    assert!(blocked_by_decision(&units, "y"), "y still waits for w2");
    assert_eq!(adapter.work_unit_contexts("y").len(), 1);

    answer(
        &store,
        &decision(&store, root_id, "w2").id,
        Some("org-vault"),
        None,
    );
    run_until_quiet(&mut d, &store, 1500).await;
    let runs = adapter.work_unit_contexts("y");
    assert_eq!(runs.len(), 2);
    assert_eq!(
        runs[1].human_decisions,
        vec![
            "- w1 question w1: manual entry（推奨と異なる）".to_string(),
            "- w2 question w2: org vault（推奨どおり）".to_string(),
        ]
    );
    assert_eq!(store.get(root_id).unwrap().unwrap().status, Status::Done);
    assert_replay_is_clean(&store);
}
