//! dagbench の障害注入（`dagbench::fault`）: 3 種 × 2 方式（baseline / celeris-side）に同じ障害条件を与え、
//! 独立した外部側記録（ext-sim ledger）と観測 ledger（runner が書く `fault.jsonl`）から結果を確かめる。
//!
//! 制御 process は、この試験 binary 自身を `--exact child_control` で起こし直したもの（測定側が所有する子
//! process）。runner は握っている `Child` にだけ SIGKILL を送る。時間は制御 process の論理時計だけで進み、
//! 停止点は ext-sim の event 到達（`fault_fired` を ledger に確定させてから停止 hook で止まる）で決まる。
#[path = "../../task-api/tests/common/mod.rs"]
mod api_common;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use celeris_campaign::{
    celeris_exec::{HttpResponse, Transport},
    dagbench::{
        baseline::{Baseline, BaselineConfig, Outcome, Status as BStatus, load_scenario},
        celeris_side::{
            CelerisSide, Paths, RunSpec, WorkerEntry, load_scenarios, read_worker_ledger,
        },
        ext::{Entry, ExtConfig, ExtSim, read_ledger},
        fault::{
            ControlCommand, FaultCase, FaultReport, FaultRunner, ObsEntry, RunnerOutcome,
            RunnerStop, WorkTable, block_until_killed, read_obs, report,
        },
    },
};
use serde_json::{Value, json};
use task_core::{SqliteStore, Status, TaskId};

const SCENARIO: &str = "k2-mini";
/// baseline は 1 DAG instance の実行器なので、両方式とも campaign 1 本の点で同じ条件を与える。
const POINT: &str = "camp-1";
const CHILD_ENV: &str = "DAGBENCH_FAULT_CHILD";

fn scenarios() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/dagbench/scenarios.json")
}

fn spec(seed: u64) -> RunSpec {
    let file = load_scenarios(&scenarios()).unwrap();
    RunSpec::resolve(&file, SCENARIO, POINT, seed).unwrap()
}

/// 正常 run の trigger event 出現回数: 論理 job ごとに受理・待機開始・完了が 1 回ずつ。
fn occurrences(s: &RunSpec) -> u64 {
    (s.point.concurrent_campaigns
        * s.scenario
            .nodes
            .iter()
            .filter(|n| n.external.is_some())
            .count()) as u64
}

// ---- 制御 process（子）の側 ----

/// task-api の実 router への同期の Transport（`tests/dagbench_celeris.rs` と同じ）。
struct RouterTransport(axum::Router);

impl Transport for RouterTransport {
    fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<HttpResponse, String> {
        let app = self.0.clone();
        let req = match (method, body) {
            ("POST", Some(b)) => api_common::post_admin(path, b),
            ("GET", None) => api_common::get_admin(path),
            _ => return Err(format!("unsupported {method} {path}")),
        };
        std::thread::scope(|s| {
            s.spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?;
                let r = rt.block_on(api_common::send(&app, req));
                Ok(HttpResponse {
                    status: r.status.as_u16(),
                    body: serde_json::from_slice(&r.body).unwrap_or(Value::Null),
                })
            })
            .join()
            .map_err(|_| "transport thread panicked".to_string())?
        })
    }
}

/// 同じ DB file を開き直す router（制御 process の再起動ごとに作り直す）。
fn router_at(dir: &Path) -> axum::Router {
    let db = dir.join("celeris.db");
    let opts = api_common::EnvOptions {
        token: Some(api_common::TOKEN.to_string()),
        ..Default::default()
    };
    let settings = api_common::settings(
        &db,
        &dir.join("api-workspaces"),
        &dir.join("workspace"),
        &dir.join("knowledge"),
        opts,
    );
    let (_tx, rx) = tokio::sync::watch::channel(None);
    task_api::router(task_api::ApiState::new(settings, rx).unwrap())
}

fn baseline_paths(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
    (
        dir.join("state.json"),
        dir.join("ext.jsonl"),
        dir.join("worker.jsonl"),
    )
}

fn celeris_paths(dir: &Path) -> Paths {
    Paths::under(&dir.join("celeris.db"), dir)
}

/// 子 process の入口。runner が `CHILD_ENV` に条件を入れて起こしたときだけ動く（通常の試験実行では何もしない）。
#[test]
fn child_control() {
    let Ok(cfg) = std::env::var(CHILD_ENV) else {
        return;
    };
    let cfg: Value = serde_json::from_str(&cfg).unwrap();
    let dir = PathBuf::from(cfg["dir"].as_str().unwrap());
    let case: FaultCase = serde_json::from_value(cfg["case"].clone()).unwrap();
    let s = spec(case.seed);
    match cfg["system"].as_str().unwrap() {
        "baseline" => {
            let (state, ext_path, progress) = baseline_paths(&dir);
            let sc = load_scenario(&scenarios(), SCENARIO).unwrap();
            let mut ext = ExtSim::open(
                &ext_path,
                ExtConfig {
                    poll_secs: s.poll_secs,
                    job_slots: s.scenario.resources.external_job_slots,
                    faults: vec![case.ext_fault()],
                },
            )
            .unwrap();
            ext.set_stop_hook(block_until_killed());
            let mut b = Baseline::open(
                sc,
                BaselineConfig {
                    poll_secs: s.poll_secs,
                    ext_job_secs: s.ext_job_secs,
                },
                &state,
            )
            .unwrap();
            b.set_progress_log(&progress).unwrap();
            assert_eq!(b.run(&mut ext).unwrap(), Outcome::Complete);
        }
        "celeris" => {
            let paths = celeris_paths(&dir);
            let store: Arc<SqliteStore> =
                Arc::new(task_core::SqliteStore::open(&paths.db).unwrap());
            let transport = RouterTransport(router_at(&dir));
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .enable_all()
                .build()
                .unwrap();
            let report = rt.block_on(async {
                let mut side = CelerisSide::with_faults(
                    s.clone(),
                    paths,
                    store,
                    vec![case.ext_fault()],
                    Some(block_until_killed()),
                )
                .unwrap();
                side.drive(&transport).await
            });
            let report = report.unwrap_or_else(|e| panic!("drive failed: {e}"));
            for c in &report.campaigns {
                assert_eq!(c.status, "done", "{:?}", report.campaigns);
            }
        }
        other => panic!("unknown system {other}"),
    }
}

// ---- 観測側（runner） ----

struct Run {
    dir: tempfile::TempDir,
    system: &'static str,
    report: FaultReport,
    obs: Vec<ObsEntry>,
    ext: Vec<Entry>,
    worker: Vec<WorkerEntry>,
}

fn runner(dir: &Path, system: &str, case: &FaultCase, stop: RunnerStop) -> FaultRunner {
    let file = load_scenarios(&scenarios()).unwrap();
    let cfg = json!({"dir": dir, "system": system, "case": case});
    FaultRunner {
        case: case.clone(),
        system: system.into(),
        cmd: ControlCommand {
            program: std::env::current_exe().unwrap(),
            args: vec![
                "--exact".into(),
                "child_control".into(),
                "--nocapture".into(),
            ],
            env: vec![(CHILD_ENV.into(), cfg.to_string())],
        },
        ext_ledger: dir.join("ext.jsonl"),
        obs_path: dir.join("fault.jsonl"),
        log_dir: dir.join("control-logs"),
        max_restarts: 3,
        wall_cap: Duration::from_secs(file.observation_caps.max_wall_secs),
        stop,
    }
}

fn work_table(s: &RunSpec) -> WorkTable {
    WorkTable {
        nodes: s
            .scenario
            .nodes
            .iter()
            .map(|n| {
                (
                    n.id.clone(),
                    (
                        n.work_secs,
                        n.external
                            .as_ref()
                            .map(|e| e.post_wait_work_secs)
                            .unwrap_or(0),
                    ),
                )
            })
            .collect(),
        job_secs: s.ext_job_secs,
    }
}

fn collect(dir: tempfile::TempDir, system: &'static str, case: &FaultCase) -> Run {
    let obs = read_obs(&dir.path().join("fault.jsonl")).unwrap();
    let ext = read_ledger(&dir.path().join("ext.jsonl")).unwrap();
    let worker = read_worker_ledger(&dir.path().join("worker.jsonl")).unwrap();
    let report = report(&obs, &ext, &worker, &work_table(&spec(case.seed))).unwrap();
    Run {
        dir,
        system,
        report,
        obs,
        ext,
        worker,
    }
}

/// 失敗時の診断: 制御 process の stderr の末尾と観測 ledger。
fn logs(dir: &Path) -> String {
    let mut out = String::new();
    if let Ok(rd) = std::fs::read_dir(dir.join("control-logs")) {
        let mut names: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        names.sort();
        for p in names {
            let t = std::fs::read_to_string(&p).unwrap_or_default();
            let tail: String = t
                .chars()
                .rev()
                .take(1500)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            out.push_str(&format!("== {}\n{tail}\n", p.display()));
        }
    }
    out.push_str(&std::fs::read_to_string(dir.join("fault.jsonl")).unwrap_or_default());
    out
}

fn run_system(system: &'static str, case: &FaultCase) -> Run {
    let dir = tempfile::tempdir().unwrap();
    let out = runner(dir.path(), system, case, RunnerStop::Never)
        .run()
        .unwrap_or_else(|e| panic!("{system} {}: {e}\n{}", case.fault_id, logs(dir.path())));
    assert!(matches!(out, RunnerOutcome::Completed { .. }), "{out:?}");
    collect(dir, system, case)
}

/// 完走（制御側の永続 state）と、完了済みの作業が再実行されていないこと（所定状態からの再開）。
fn assert_completed_from_persisted_state(r: &Run) {
    let s = spec(r.report.seed);
    match r.system {
        "baseline" => {
            let st: Value = serde_json::from_str(
                &std::fs::read_to_string(r.dir.path().join("state.json")).unwrap(),
            )
            .unwrap();
            for n in &s.scenario.nodes {
                let status: BStatus =
                    serde_json::from_value(st["nodes"][&n.id]["status"].clone()).unwrap();
                assert_eq!(status, BStatus::Done, "{} not done", n.id);
            }
        }
        _ => {
            let store = task_core::SqliteStore::open(&r.dir.path().join("celeris.db")).unwrap();
            let roots: Vec<TaskId> = r
                .worker
                .iter()
                .filter(|e| e.event == "campaign_submitted")
                .map(|e| {
                    e.detail.as_ref().unwrap()["task_id"]
                        .as_str()
                        .unwrap()
                        .parse()
                        .unwrap()
                })
                .collect();
            assert_eq!(
                roots.len(),
                s.point.concurrent_campaigns,
                "POST once per campaign"
            );
            for id in roots {
                assert_eq!(store.get(id).unwrap().unwrap().status, Status::Done);
            }
        }
    }
    // 各 node の完了は worker 側の記録でちょうど 1 回（完了済みの作業をやり直さない・二重に完了しない）。
    let mut finished: BTreeMap<String, usize> = BTreeMap::new();
    for e in r.worker.iter().filter(|e| e.event == "node_finished") {
        *finished.entry(e.node.clone()).or_default() += 1;
    }
    for n in &s.scenario.nodes {
        assert_eq!(
            finished.get(&n.id),
            Some(&1),
            "{} finished {:?}",
            r.system,
            finished
        );
    }
}

/// 独立した外部記録との整合（全障害共通）。
fn assert_external_consistent(r: &Run, case: &FaultCase) {
    let s = spec(case.seed);
    let rep = &r.report;
    let jobs = occurrences(&s) as usize;
    assert_eq!(rep.dataset, "control_measured");
    assert_eq!(rep.fault_id, case.fault_id);
    assert_eq!(rep.seed, case.seed);
    assert_eq!(
        rep.nth,
        1 + case.seed % occurrences(&s),
        "seeded trigger position"
    );
    assert!(rep.trigger_event_seq > 0);
    assert_eq!(rep.logical_jobs, jobs, "{}: {rep:?}", r.system);
    assert_eq!(
        rep.physical_launches, jobs,
        "{}: actual launches == logical jobs",
        r.system
    );
    assert_eq!(
        rep.consumed, jobs,
        "{}: each result consumed once",
        r.system
    );
    assert_eq!(rep.double_counted, 0, "{}: no double counting", r.system);
    assert_eq!(rep.interventions, 0, "no manual intervention was needed");
    assert!(r.ext.iter().all(|e| e.dataset == "control_measured"));
    assert!(r.obs.iter().all(|e| e.dataset == "control_measured"));
    // trigger の位置と seed は runner の観測 ledger にも残る。
    let t = r
        .obs
        .iter()
        .find(|e| e.event == "trigger_observed")
        .expect("trigger observed");
    assert_eq!(t.detail["seed"], case.seed);
    assert_eq!(t.detail["nth"], rep.nth);
    assert_eq!(t.detail["event"], case.trigger_event.as_str());
    assert!(t.detail["ext_seq"].as_u64().unwrap() > 0);
    assert_completed_from_persisted_state(r);
}

/// 同じ障害条件: 両方式で同じ seed・trigger event・nth（event の n 件目）。同時に ready になる外部 node の投入順は
/// 方式ごとに違うので、当たる論理 job は条件ではなく結果として ledger に記録する（両方式とも scenario の外部 node）。
fn assert_same_condition(a: &Run, b: &Run) {
    let strip = |s: &Option<String>| {
        s.as_deref()
            .map(|x| x.rsplit('/').next().unwrap_or(x).to_string())
    };
    assert_eq!(a.report.seed, b.report.seed);
    assert_eq!(a.report.nth, b.report.nth);
    let externals: Vec<String> = spec(a.report.seed)
        .scenario
        .nodes
        .iter()
        .filter_map(|n| n.external.as_ref().map(|e| e.logical_job_id.clone()))
        .collect();
    for r in [a, b] {
        let job = strip(&r.report.trigger_logical_job_id).expect("trigger job recorded");
        assert!(externals.contains(&job), "{job} not in {externals:?}");
    }
}

fn case(fault_id: &str) -> FaultCase {
    let file = load_scenarios(&scenarios()).unwrap();
    FaultCase::from_scenarios(
        &scenarios(),
        fault_id,
        file.seed,
        occurrences(&spec(file.seed)),
    )
    .unwrap()
}

fn both(c: &FaultCase) -> (Run, Run) {
    let (b, ce) = std::thread::scope(|s| {
        let b = s.spawn(|| run_system("baseline", c));
        let ce = s.spawn(|| run_system("celeris", c));
        (b.join().unwrap(), ce.join().unwrap())
    });
    assert_same_condition(&b, &ce);
    (b, ce)
}

fn assert_control_restarted(r: &Run) {
    let rep = &r.report;
    assert_eq!(rep.control_stops, 1, "{}: {:?}", r.system, r.obs);
    assert_eq!(rep.control_restarts, 1);
    assert_eq!(rep.runner_stops, 0);
    let stopped = r.obs.iter().find(|e| e.event == "control_stopped").unwrap();
    assert_eq!(stopped.detail["signal"], "SIGKILL");
    let exited = r
        .obs
        .iter()
        .find(|e| e.event == "control_exited" && e.detail["killed_by_runner"] == true)
        .unwrap();
    assert_eq!(exited.detail["signal"], 9, "killed by SIGKILL");
    // 殺したのは runner が起こした制御 process（同じ pid の control_started がある）。
    let pid = &stopped.detail["pid"];
    assert!(
        r.obs
            .iter()
            .any(|e| e.event == "control_started" && &e.detail["pid"] == pid)
    );
    assert!(rep.recovery_logical_secs.is_some(), "{}: {rep:?}", r.system);
    assert!(rep.recovery_wall_ms.is_some());
}

#[test]
fn a1_control_killed_after_accept_resumes_without_double_launch() {
    let c = case("a1-restart-after-accept");
    let (b, ce) = both(&c);
    for r in [&b, &ce] {
        assert_external_consistent(r, &c);
        assert_control_restarted(r);
    }
    // baseline は state の `submitted` を照会で解く（再投入しない）。Celeris は孤児回収で WorkUnit を再実行し、
    // 同じ論理 ID の再投入が既存の物理起動に寄る（失われた進捗 = 投入前の作業 1 回分）。
    assert_eq!(b.report.lost_progress_secs, 0, "{:?}", b.report);
    assert!(b.report.lookups >= 1);
    let target = ce.report.trigger_logical_job_id.clone();
    assert!(
        ce.ext
            .iter()
            .any(|e| e.event == "submit_deduped" && e.logical_job_id == target),
        "{:?}",
        ce.ext
    );
}

#[test]
fn pre_save_control_killed_after_wait_started_resumes() {
    let c = case("a0-restart-before-wait-save");
    let (b, ce) = both(&c);
    for r in [&b, &ce] {
        assert_external_consistent(r, &c);
        assert_control_restarted(r);
    }
}

#[test]
fn b_lost_submit_response_is_reconciled_by_logical_id() {
    let c = case("b-submit-response-lost");
    let (b, ce) = both(&c);
    for r in [&b, &ce] {
        assert_external_consistent(r, &c);
        assert_eq!(r.report.control_stops, 0);
        let target = r.report.trigger_logical_job_id.clone();
        // 応答喪失の後、論理 ID の照会で解いた（外部側のアクセス記録）。
        assert!(
            r.ext.iter().any(|e| e.event == "lookup"
                && e.logical_job_id == target
                && e.seq > r.report.trigger_event_seq),
            "{}",
            r.system
        );
        assert_eq!(
            r.report.lost_progress_secs, 0,
            "{}: {:?}",
            r.system, r.report
        );
        assert_eq!(r.report.recovery_logical_secs, Some(0), "{}", r.system);
    }
}

#[test]
fn c_duplicate_completion_notice_is_counted_once() {
    let c = case("c-completion-duplicate");
    let (b, ce) = both(&c);
    for r in [&b, &ce] {
        assert_external_consistent(r, &c);
        assert_eq!(r.report.control_stops, 0);
        let target = r.report.trigger_logical_job_id.clone();
        let copies = r
            .ext
            .iter()
            .filter(|e| e.event == "notice_sent" && e.logical_job_id == target)
            .count();
        assert_eq!(
            copies, c.copies as usize,
            "{}: duplicate was delivered",
            r.system
        );
        assert_eq!(r.report.consume_ignored, 0);
    }
}

/// 『制御（daemon）停止』と『評価 runner 停止』は観測 ledger 上で別の event 種別になる。
#[test]
fn runner_stop_is_distinguished_from_control_stop() {
    let c = case("a1-restart-after-accept");
    for system in ["baseline", "celeris"] {
        let dir = tempfile::tempdir().unwrap();
        let first = runner(dir.path(), system, &c, RunnerStop::AfterControlStopped)
            .run()
            .unwrap();
        assert_eq!(first, RunnerOutcome::RunnerStopped);
        let second = runner(dir.path(), system, &c, RunnerStop::Never)
            .run()
            .unwrap();
        assert_eq!(second, RunnerOutcome::Completed { restarts: 1 });
        let r = collect(dir, system, &c);
        assert_external_consistent(&r, &c);
        assert_eq!(r.report.control_stops, 1, "{system}");
        assert_eq!(r.report.runner_stops, 1, "{system}");
        assert_eq!(r.report.control_restarts, 1, "{system}");
        let kinds: Vec<&str> = r.obs.iter().map(|e| e.event.as_str()).collect();
        let ctl = kinds.iter().position(|k| *k == "control_stopped").unwrap();
        let rs = kinds.iter().position(|k| *k == "runner_stopped").unwrap();
        assert!(ctl < rs, "{kinds:?}");
        let stopped = &r.obs[rs];
        assert_eq!(stopped.detail["detected_at_resume"], true);
    }
}

// ---- repo facts の読みを止めた drive（ADR 2026-12-13-tick-git-nfs-stall D5、release gate の再現） ----
//
// 守る不変条件: dispatcher が repo facts（task-dispatch `repo_facts.rs`、blocking worker の git）の答えを待って dispatch を
// 見送っている間（`dispatcher/dispatch_run.rs` の `repo_facts_pending`）、drive は静止とみなして `stuck`・`stalled` の Err を
// 返さず、制御 process は非 0 で終わらない（runner は非 0 の終了で制御 process を起こし直す: `dagbench/fault.rs` の
// `FaultRunner::run`）。読みが答えたら完走する。
// 既存の試験で検出できなかった理由: 読みの git は数 ms で返るので、drive の静止判定（何も起きない tick が 3 回）より先に
// 答えがそろう。負荷で git の起動が遅れたときだけ `stuck` になり（release gate の
// `runner_stop_is_distinguished_from_control_stop` の restarts 2）、時間で揃うかどうかが決まっていた。ここでは
// fake の git が読みを FIFO の read で止め、drive の周回を SQLite の trace で数えるので、実時間に依らない。

/// 子（制御 process）の入口の env。値は試験の一時 dir。
const PROBE_HOLD_ENV: &str = "DAGBENCH_PROBE_HOLD_CHILD";
/// drive が 1 周に 1 回（campaign ごと）読む work unit の一覧の SQL の末尾（`CelerisSide::drive` の
/// `work_units_for`。`task_core::store` の `select_work_units` の filter）。
const DRIVE_READ_SQL: &[u8] = b"FROM work_units WHERE task_id = ?1 ORDER BY seq ASC";
/// 読みを止めた後に drive が回ったとみなす読みの回数。静止の判定（何も起きない tick が 3 回、`QUIESCENT_TICKS`）の 10 倍余り。
const PROBE_HOLD_DRIVE_READS: u64 = 40;

static PROBE_HOLD_TRACE: std::sync::OnceLock<(PathBuf, PathBuf)> = std::sync::OnceLock::new();
static PROBE_HOLD_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PROBE_HOLD_READS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// この process が以後開く全ての SQLite の接続に statement の trace を置く（SQLite の自動拡張）。子の制御 process の中だけで
/// 使う。`entered`（fake git が読みを止めた印）が出来た後の drive の読みを数え、[`PROBE_HOLD_DRIVE_READS`] 回で `marker` を作る。
fn install_drive_read_counter(entered: &Path, marker: &Path) {
    use rusqlite::ffi;
    use std::os::raw::{c_char, c_int, c_uint, c_void};
    assert!(
        PROBE_HOLD_TRACE
            .set((entered.to_path_buf(), marker.to_path_buf()))
            .is_ok(),
        "the drive read counter is installed once"
    );
    unsafe extern "C" fn on_open(
        db: *mut ffi::sqlite3,
        _: *mut *mut c_char,
        _: *const ffi::sqlite3_api_routines,
    ) -> c_int {
        // SAFETY: SQLite が開いたばかりの接続の handle。trace は接続が閉じるまで残り、context は使わない。
        unsafe {
            ffi::sqlite3_trace_v2(
                db,
                ffi::SQLITE_TRACE_STMT as c_uint,
                Some(on_stmt),
                std::ptr::null_mut(),
            )
        };
        ffi::SQLITE_OK
    }
    unsafe extern "C" fn on_stmt(
        _: c_uint,
        _: *mut c_void,
        _: *mut c_void,
        sql: *mut c_void,
    ) -> c_int {
        if sql.is_null() {
            return 0;
        }
        // SAFETY: SQLITE_TRACE_STMT の X は、この呼び出しの間だけ有効な NUL 終端の SQL の文字列。
        let sql = unsafe { std::ffi::CStr::from_ptr(sql as *const c_char) };
        if sql.to_bytes().ends_with(DRIVE_READ_SQL) {
            count_drive_read();
        }
        0
    }
    // SAFETY: store と router を開く前に 1 回だけ登録する。拡張の中では接続を開かない。
    unsafe { rusqlite::auto_extension::register_auto_extension(on_open) }
        .expect("register the drive read counter");
}

fn count_drive_read() {
    use std::sync::atomic::Ordering::SeqCst;
    let Some((entered, marker)) = PROBE_HOLD_TRACE.get() else {
        return;
    };
    if !PROBE_HOLD_SEEN.load(SeqCst) {
        if !entered.exists() {
            return;
        }
        PROBE_HOLD_SEEN.store(true, SeqCst);
    }
    if PROBE_HOLD_READS.fetch_add(1, SeqCst) + 1 == PROBE_HOLD_DRIVE_READS
        && let Err(e) = std::fs::write(marker, b"")
    {
        eprintln!("drive read marker: {e}");
    }
}

/// 子の制御 process: fault なしの Celeris 側の drive を 1 回回し、全 campaign の done で exit 0。
#[test]
fn child_probe_hold() {
    let Ok(dir) = std::env::var(PROBE_HOLD_ENV) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let shim = dir.join("shim");
    install_drive_read_counter(&shim.join("entered"), &shim.join("drive-kept-ticking"));
    let s = spec(load_scenarios(&scenarios()).unwrap().seed);
    let paths = celeris_paths(&dir);
    let store: Arc<SqliteStore> = Arc::new(task_core::SqliteStore::open(&paths.db).unwrap());
    let transport = RouterTransport(router_at(&dir));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let report = rt.block_on(async {
        let mut side = CelerisSide::new(s, paths, store).unwrap();
        side.drive(&transport).await
    });
    // Err ならすぐ非 0 で終わる。runtime の drop は blocking worker の読み（止めた git）が返るまで待つので、panic で
    // 抜けると、probe の読みの上限（30 秒。SIGKILL で終わらなければ `KILL_GRACE` の後に切り離す）まで process が残る。
    let report = report.unwrap_or_else(|e| {
        eprintln!("drive failed: {e}");
        std::process::exit(1)
    });
    for c in &report.campaigns {
        assert_eq!(c.status, "done", "{:?}", report.campaigns);
    }
}

/// 子の制御 process と、PATH の先頭に置いた fake git の gate。drop で gate を開け、子を止めて回収する。
struct ProbeHold {
    child: std::process::Child,
    gate: std::fs::File,
    shim: PathBuf,
    log: PathBuf,
}

impl ProbeHold {
    /// fake git は、campaign の作業場所（`<dir>/workspaces/repos/*`）への `rev-parse --verify --quiet refs/heads/main`
    /// （`task_worker::local_worktree::probe_base` の main の読み）の最初の 1 回だけを FIFO の read で止める。probe の git は
    /// `task_ops::changes::git_with_env` を通るので、引数は `-C <repo> -c core.quotePath=false rev-parse …` の 8 個
    /// （ADR 2026-12-13-tick-git-nfs-stall §19）。
    fn start(dir: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let shim = dir.join("shim");
        std::fs::create_dir(&shim).unwrap();
        let fifo = shim.join("gate");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success());
        // O_RDWR で開くので、開けるのも試験が落ちたときの後始末も止まらない。
        let gate = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&fifo)
            .unwrap();
        let real = std::process::Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap();
        let real = String::from_utf8(real.stdout).unwrap();
        let script = format!(
            r#"#!/bin/sh
if [ "$1" = -C ] && [ "$#" -eq 8 ] && [ "$3 $4 $5 $6 $7 $8" = "-c core.quotePath=false rev-parse --verify --quiet refs/heads/main" ]; then
    case "$2" in
      '{repos}'/*)
        if mkdir '{shim}/claimed' 2>/dev/null; then
            printf '%s\n' "$*" > '{shim}/entered.tmp' && mv '{shim}/entered.tmp' '{shim}/entered'
            read -r token < '{shim}/gate'
            '{real}' "$@"
            code=$?
            : > '{shim}/finished'
            exit "$code"
        fi ;;
    esac
fi
exec '{real}' "$@"
"#,
            repos = dir.join("workspaces").join("repos").display(),
            shim = shim.display(),
            real = real.trim()
        );
        std::fs::write(shim.join("git"), script).unwrap();
        std::fs::set_permissions(shim.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let log = dir.join("control.log");
        let out = std::fs::File::create(&log).unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "child_probe_hold", "--nocapture"])
            .env(PROBE_HOLD_ENV, dir)
            .env(
                "PATH",
                format!("{}:{}", shim.display(), std::env::var("PATH").unwrap()),
            )
            .stdout(out.try_clone().unwrap())
            .stderr(out)
            .spawn()
            .unwrap();
        ProbeHold {
            child,
            gate,
            shim,
            log,
        }
    }

    fn log_tail(&self) -> String {
        let t = std::fs::read_to_string(&self.log).unwrap_or_default();
        let tail: Vec<char> = t.chars().rev().take(3000).collect();
        tail.into_iter().rev().collect()
    }

    /// `ready` が立つまで待つ（上限は scenario の壁時計の観測上限）。先に子が終わったら、その終了と log で落ちる。
    fn wait_for(&mut self, what: &str, ready: impl Fn(&Path) -> bool) {
        let file = load_scenarios(&scenarios()).unwrap();
        let deadline =
            std::time::Instant::now() + Duration::from_secs(file.observation_caps.max_wall_secs);
        loop {
            if ready(&self.shim) {
                return;
            }
            if let Some(status) = self.child.try_wait().unwrap() {
                panic!(
                    "the control process exited ({status}) while waiting for {what} \
                     (held git answered: {}); the runner would restart it\n{}",
                    self.shim.join("finished").exists(),
                    self.log_tail()
                );
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for {what}\n{}",
                self.log_tail()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn open_gate(&mut self) {
        use std::io::Write;
        writeln!(self.gate, "open").unwrap();
    }

    /// 子の終了を待つ（上限は scenario の壁時計の観測上限）。
    fn wait_exit(&mut self) -> std::process::ExitStatus {
        let file = load_scenarios(&scenarios()).unwrap();
        let deadline =
            std::time::Instant::now() + Duration::from_secs(file.observation_caps.max_wall_secs);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for the control process to finish\n{}",
                self.log_tail()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for ProbeHold {
    fn drop(&mut self) {
        use std::io::Write;
        let _ = writeln!(self.gate, "open");
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// repo facts の読み（base の probe の git）が返らない間も、drive は `stuck`・`stalled` で落ちず、制御 process は終わらない
/// （runner の再起動が起きない）。gate を開けて読みが答えたら、同じ制御 process が完走する。
#[test]
fn dagbench_probe_hold_drive_outlasts_a_held_repo_facts_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut hold = ProbeHold::start(dir.path());
    // 1. dispatcher の repo facts の読みが、fake git の FIFO で止まる。
    hold.wait_for("the repo facts probe to be held", |shim| {
        shim.join("entered").exists()
    });
    let held = std::fs::read_to_string(hold.shim.join("entered")).unwrap();
    assert!(
        held.trim_end()
            .ends_with("rev-parse --verify --quiet refs/heads/main"),
        "{held}"
    );
    // 2. 止めたまま drive が静止の判定を何度も通る（読みの回数を待つ）。その間に制御 process は終わらない。
    hold.wait_for(
        "the drive to keep ticking while the probe is held",
        |shim| shim.join("drive-kept-ticking").exists(),
    );
    assert!(
        hold.child.try_wait().unwrap().is_none(),
        "{}",
        hold.log_tail()
    );
    assert!(
        !hold.shim.join("finished").exists(),
        "the held git must not have answered yet"
    );
    // 3. gate を開けると、同じ制御 process が全 campaign を done にして exit 0 で終わる。
    hold.open_gate();
    let status = hold.wait_exit();
    assert!(
        status.success(),
        "control process failed ({status})\n{}",
        hold.log_tail()
    );
    assert!(hold.shim.join("finished").exists());
}
