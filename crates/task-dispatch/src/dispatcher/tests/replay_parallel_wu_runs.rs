//! 並列の WU（v2）の run の行を `task_ops::replay` が DB と同じに作ること（ADR-0072 D5/E1 の run の行）。
//!
//! 守る不変条件: v2 の計画の WU の run の行は、replay でも DB と同じ `work_unit_id`（その run を dispatch した WU の行の id）と
//! `seq`（その WU の中の run の通し番号。`dispatch` の遷移ごとに 1 増える WU の `runs` と同じ値）を持つ。WU の lease の
//! `dispatch` の `WorkUnitTransitioned` は `WorkerStarted` より先に積まれるが、replay はその順でも run を WU に結び付ける。
//!
//! 既存の試験で検出できない理由: この試験を足した時点の共有の `tree::assert_replay_is_clean` は `check_and_apply_execution` の run の
//! 差を捨て、`replay_repair_rows.rs` の v2 の試験（`replay_rebuilds_the_integration_repair_row_and_its_run`）は run の行を比べなかった
//! （この差を既知として外していた）。run の差を見る `replay_rebuilds_the_review_repair_row_and_its_run` は逐次の計画（v1）で、
//! `WorkerStarted` の後に `dispatch` が来る順なので差が出ない。
//!
//! 偽のアダプタ・一時ディレクトリ・一時の git repo だけで、実 LLM・外部ネットワーク・壁時計の比較に頼らない。

use super::*;

/// replay の run の差（store の全 task）を `"<WU の key|-> run <DB の seq> <run_id>: field=<f> replayed=<r> stored=<s>"` の
/// 文字列で返す（空なら DB と一致。WU の key と DB の seq は task `task_id` の行から引く）。比較は run の全欄で、WU に属す run の
/// 2 欄（`work_unit_id`・`seq`）に絞らない（直す前の HEAD で観測した差はこの 2 欄だけで、他の欄の差・WU に属さない run の差は
/// 無かった。記録 `agent-docs/progress/2026-12-12-replay-parallel-wu-run-rows/repro.md`）。
fn run_diffs(store: &Arc<SqliteStore>, task_id: TaskId) -> Vec<String> {
    let stored_runs = store.runs_for_task(task_id).unwrap();
    let units = store.work_units_for(task_id).unwrap();
    let (_, runs, _, _) =
        task_ops::replay::check_and_apply_execution(store.as_ref(), false).unwrap();
    runs.iter()
        .map(|m| {
            let stored = stored_runs.iter().find(|r| r.run_id == m.run_id);
            let key = stored
                .and_then(|r| r.work_unit_id.as_deref())
                .and_then(|id| units.iter().find(|u| u.id == id))
                .map_or("-", |u| u.key.as_str());
            let seq = stored.map_or("-".to_string(), |r| r.seq.to_string());
            format!(
                "{key} run {seq} {}: field={} replayed={} stored={}",
                m.run_id, m.field, m.replayed, m.stored
            )
        })
        .collect()
}

/// v2 の計画（段 build に WU a・b）を done まで走らせる。WU a・b は 1 本ずつ run を持つ。replay の WU a・b の run の行は
/// DB と同じ `work_unit_id`（a・b の行の id）と `seq`（どちらも 1）を持つ。
#[tokio::test]
async fn parallel_wu_run_rows_match_the_db_after_a_two_unit_stage() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = parallel_task(repo.path(), "test -f a.txt && test -f b.txt");
    store.insert(&task).unwrap();
    adopt_v2_plan(
        &store,
        task.id,
        &["build"],
        vec![v2_wu("a", "build", &[]), v2_wu("b", "build", &[])],
    );
    let adapter = Arc::new(
        ParallelWuAdapter::new(Duration::from_millis(20))
            .with_file("a", "a.txt", "a")
            .with_file("b", "b.txt", "b"),
    );
    let mut d = parallel_dispatcher(store.clone(), adapter, root.path(), 3, 3, 3);
    run_until_idle(&mut d, 800).await;
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    let units = store.work_units_for(task.id).unwrap();
    for key in ["a", "b"] {
        let u = units.iter().find(|u| u.key == key).unwrap();
        assert_eq!(
            (u.status, u.runs),
            (task_core::WorkUnitStatus::Done, 1),
            "{u:?}"
        );
    }
    let diffs = run_diffs(&store, task.id);
    assert!(
        diffs.is_empty(),
        "replayed runs match the DB:\n{}",
        diffs.join("\n")
    );
}

/// 同じ WU の 2 本目の run: v2 の計画（段 build に WU a・b）で、b の最初の run が再試行できる失敗
/// （`Terminal::Error{retryable: true}`）で終わり、b が `retry` で 2 本目の run を持つ。replay の b の 2 本の run は DB と
/// 同じく b の行に属し、`seq` は 1・2（WU の中の通し番号）。
#[tokio::test]
async fn parallel_wu_run_rows_number_a_retried_unit_run_within_the_unit() {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let root = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let task = parallel_task(repo.path(), "test -f a.txt && test -f b.txt");
    store.insert(&task).unwrap();
    adopt_v2_plan(
        &store,
        task.id,
        &["build"],
        vec![v2_wu("a", "build", &[]), v2_wu("b", "build", &[])],
    );
    let adapter = Arc::new(
        ParallelWuAdapter::new(Duration::from_millis(20))
            .with_file("a", "a.txt", "a")
            .with_file("b", "b.txt", "b")
            .with_script(
                "b",
                vec![Terminal::Error {
                    message: "retry fixture".into(),
                    retryable: true,
                    usage: None,
                }],
            ),
    );
    let mut d = parallel_dispatcher(store.clone(), adapter, root.path(), 3, 3, 3);
    run_until_idle(&mut d, 800).await;
    assert_eq!(store.get(task.id).unwrap().unwrap().status, Status::Done);
    let units = store.work_units_for(task.id).unwrap();
    let b = units.iter().find(|u| u.key == "b").unwrap();
    assert_eq!(
        (b.status, b.runs, b.retries),
        (task_core::WorkUnitStatus::Done, 2, 1),
        "{b:?}"
    );
    let stored_runs = store.runs_for_task(task.id).unwrap();
    let mut b_seqs: Vec<u32> = stored_runs
        .iter()
        .filter(|r| r.work_unit_id.as_deref() == Some(b.id.as_str()))
        .map(|r| r.seq)
        .collect();
    b_seqs.sort_unstable();
    assert_eq!(
        b_seqs,
        vec![1, 2],
        "the DB numbers b's runs within b: {stored_runs:?}"
    );
    let diffs = run_diffs(&store, task.id);
    assert!(
        diffs.is_empty(),
        "replayed runs match the DB:\n{}",
        diffs.join("\n")
    );
}
