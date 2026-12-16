//! ADR 2026-12-13-tick-git-nfs-stall §28 付記 review-repair（表の #16 checkpoint / review）: 最終 review の不合格の修復の
//! 材料（`checkpoint::gather_repo_facts` の diff_stat）は review の非同期 task が読み、判定の適用の tick は git を待たない。
//!
//! 守る不変条件: (1) 材料の git が返らない間も tick は返り、判定を適用しない（reviewing のまま。repair WU・遷移・
//! `ReviewVerdict` の event を作らない）。git が返った後の tick は今までと同じ repair WU（同じ diff_stat を載せた objective）を
//! 作る。(2) 読む間に review の対象（target の `main` か task の branch の head）が進んだら、その判定と材料を使わず、既存の
//! stale の扱い（`ReviewTargetAdvanced` に指摘を残し、attempts を使わず reviewing のまま、やり直した review で判定する）に
//! 乗せる。
//! 既存の試験で検出できない理由: review の修復の試験（`review.rs` の `a_format_only_review_failure_is_repaired_*` など）は
//! git repo でない作業場所で材料が空になり、git を止めない。stale の試験（`stale_review_findings.rs`・
//! `cex_review_authority.rs`）は reviewer run を止めて対象を進め、修復の材料の読みを通らない。
use super::cex_review_authority::{claim_all, git_review_task, lines, transitions};
use super::target_sync::commit_file;
use super::tick_git_stall_cleanup::{GitGate, tick_waited_for_git};
use super::*;
use task_core::DiscardedVerdict;

/// format の不合格として修復に回る決定的な検査（`.repair-done` は作らないので落ち続ける）。
const FORMAT_CHECK: &str = "echo 'cargo fmt --check' >/dev/null; test -f .repair-done";

/// worker run は 1 本目だけ作業ツリーの `shared.txt` の 1 行目を変えて commit し、成功を申告して終わる（2 本目以降の
/// repair の run は何も変えない）。reviewer run は起きない（決定的な検査が落ちるので reviewer の条件は未評価）が、
/// 起きたら合格を書く。
struct CommitOnce {
    claims: Vec<Evidence>,
    cwd: StdMutex<Option<PathBuf>>,
}

#[async_trait::async_trait]
impl WorkerAdapter for CommitOnce {
    fn id(&self) -> &str {
        "instant"
    }
    async fn run(
        &self,
        req: RunRequest,
        _run_id: &str,
        _limits: RunLimits,
        _sink: &dyn EventSink,
    ) -> Result<RunOutcome, AdapterError> {
        std::fs::create_dir_all(&req.artifacts_dir).unwrap();
        if req.task.kind == TaskKind::Review {
            std::fs::write(
                req.artifacts_dir.join("review.json"),
                serde_json::json!({"verdicts": [], "health": {"findings": []}}).to_string(),
            )
            .unwrap();
            return Ok(done_outcome());
        }
        let cwd = req.cwd().to_path_buf();
        let first = self.cwd.lock().unwrap().replace(cwd.clone()).is_none();
        if first {
            std::fs::write(cwd.join("shared.txt"), lines("task", "line30")).unwrap();
            git_out(&cwd, &["add", "shared.txt"]);
            git_out(&cwd, &["commit", "-q", "-m", "task change"]);
        }
        std::fs::write(
            req.artifacts_dir.join("result.json"),
            serde_json::json!({"summary": "done", "evidence": self.claims}).to_string(),
        )
        .unwrap();
        Ok(RunOutcome {
            terminal: Terminal::Done {
                summary: "done".into(),
                evidence: self.claims.clone(),
                usage: None,
            },
            exit_code: Some(0),
        })
    }
}

struct Fixture {
    repo: tempfile::TempDir,
    _ws: tempfile::TempDir,
    store: Arc<SqliteStore>,
    id: TaskId,
    adapter: Arc<CommitOnce>,
    d: Dispatcher,
    /// task の branch の分岐点（`main` の先頭）。修復の材料の `git diff --numstat --no-renames <base>` を止める型に使う。
    base: String,
}

fn fixture() -> Fixture {
    let repo = tempfile::tempdir().unwrap();
    init_test_repo(repo.path());
    let base = commit_file(repo.path(), "shared.txt", &lines("line1", "line30"));
    let ws = tempfile::tempdir().unwrap();
    let store: Arc<SqliteStore> = Arc::new(SqliteStore::open_in_memory().unwrap());
    let mut task = git_review_task(repo.path(), &store, FORMAT_CHECK.into());
    // 条件は format の検査だけ（reviewer の条件と配送の組織は置かない。修復の分類を format だけにする）。
    task.acceptance.truncate(1);
    let id = task.id;
    store.insert(&task).unwrap();
    let adapter = Arc::new(CommitOnce {
        claims: claim_all(&task),
        cwd: StdMutex::new(None),
    });
    let d = worktree_dispatcher(store.clone(), adapter.clone(), ws.path(), None);
    Fixture {
        repo,
        _ws: ws,
        store,
        id,
        adapter,
        d,
        base,
    }
}

impl Fixture {
    /// 修復の材料の読み（`task_ops::changes` の `diff --numstat --no-renames <分岐点>`）だけを止める gate。health の入力の
    /// 差分（`--numstat -z`）や他の git には当たらない。
    fn facts_gate(&self) -> GitGate {
        let gate = GitGate::install(&format!("diff --numstat --no-renames {}", self.base));
        gate.arm();
        gate
    }

    /// tick が git を待たないことを毎回確かめながら、修復の材料の git が止まるまで tick を回す（出来事待ち）。
    async fn tick_until_facts_block(&mut self, gate: &GitGate) {
        let deadline = Instant::now() + STATE_WAIT_GUARD;
        while gate.blocked() == 0 {
            assert!(
                !tick_waited_for_git(&mut self.d, gate),
                "the tick waited for the review repair facts git"
            );
            assert!(Instant::now() < deadline, "the repair facts git never ran");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(gate.blocked(), 1);
    }

    fn status(&self) -> Status {
        self.store.get(self.id).unwrap().unwrap().status
    }

    fn attempts(&self) -> u32 {
        self.store.get(self.id).unwrap().unwrap().attempts
    }

    fn repairs(&self) -> Vec<task_core::WorkUnitRow> {
        (self.store.work_units_for(self.id).unwrap().into_iter())
            .filter(|u| u.kind == task_core::WorkUnitKind::Repair)
            .collect()
    }

    fn review_repairs(&self) -> usize {
        (transitions(&self.store, self.id).iter())
            .filter(|(_, reason)| reason == "review_repair")
            .count()
    }

    fn advanced(&self) -> Vec<Vec<DiscardedVerdict>> {
        (events_of(&self.store, self.id).into_iter())
            .filter_map(|e| match e {
                Event::ReviewTargetAdvanced { discarded, .. } => Some(discarded),
                _ => None,
            })
            .collect()
    }

    /// 判定を適用していない: reviewing のまま、repair WU・`review_repair` の遷移・`ReviewVerdict` が無い。
    fn assert_verdict_not_applied(&self) {
        assert_eq!(self.status(), Status::Reviewing);
        assert!(self.repairs().is_empty(), "{:?}", self.repairs());
        assert_eq!(
            self.review_repairs(),
            0,
            "{:?}",
            transitions(&self.store, self.id)
        );
        assert!(
            !events_of(&self.store, self.id)
                .iter()
                .any(|e| matches!(e, Event::ReviewVerdict { .. })),
            "{:?}",
            events_of(&self.store, self.id)
        );
    }

    /// 作業ツリーの今の材料（以前の `try_review_repair` が判定の適用の tick で読んでいたものと同じ関数）。
    fn diff_stat_now(&self) -> String {
        let cwd = self
            .adapter
            .cwd
            .lock()
            .unwrap()
            .clone()
            .expect("worker cwd");
        let branch = git_out(&cwd, &["rev-parse", "--abbrev-ref", "HEAD"]);
        crate::checkpoint::gather_repo_facts(Some(&cwd), &branch)
            .0
            .expect("repo facts")
            .diff_stat
    }

    /// repair WU が 1 つだけあり、その objective に今の材料の diff_stat が載っている。
    fn assert_one_repair_with_current_facts(&self) {
        let repairs = self.repairs();
        assert_eq!(repairs.len(), 1, "{:?}", events_of(&self.store, self.id));
        assert_eq!(self.review_repairs(), 1);
        let stat = self.diff_stat_now();
        assert!(
            repairs[0]
                .spec
                .objective
                .contains(&format!("\n## git diff --stat\n{stat}\n")),
            "{}\n--- expected diff_stat: {stat}",
            repairs[0].spec.objective
        );
        assert!(repairs[0].spec.objective.contains("cargo fmt --check"));
    }
}

/// 不変条件 (1): 修復の材料の git が止まっている間も tick は返り、判定を適用しない。開けた後の tick が今までと同じ repair WU
/// （`1 files changed, 1 insertions(+), 1 deletions(-)` の diff_stat を載せた format の修復）を作り、attempts を使わない。
/// 直す前の code では判定の適用の tick が材料の git を待つので、最初の `tick_waited_for_git` の assert で落ちる。
#[tokio::test]
async fn review_input_offtick_tick_returns_while_facts_read_blocks() {
    let mut f = fixture();
    let gate = f.facts_gate();
    f.tick_until_facts_block(&gate).await;
    f.assert_verdict_not_applied();
    assert!(!tick_waited_for_git(&mut f.d, &gate));
    f.assert_verdict_not_applied();
    let attempts = f.attempts();

    // 材料の読みは止まった git の後も続けて git を起こすので、gate（偽の git の dir）は最後の待ちの後まで残す。
    gate.disarm();
    gate.release(1);
    let (store, id) = (f.store.clone(), f.id);
    let repaired = |s: &Arc<SqliteStore>| {
        (s.work_units_for(id).unwrap().iter()).any(|u| u.kind == task_core::WorkUnitKind::Repair)
            || s.get(id).unwrap().unwrap().status.is_terminal()
    };
    assert!(
        run_until_state(&mut f.d, || repaired(&store)).await,
        "{:?}",
        events_of(&f.store, f.id)
    );
    f.assert_one_repair_with_current_facts();
    assert_eq!(
        f.diff_stat_now(),
        "1 files changed, 1 insertions(+), 1 deletions(-)"
    );
    assert_eq!(f.attempts(), attempts);
    assert!(f.advanced().is_empty(), "{:?}", f.advanced());
}

/// 材料を読む間に進めるもの。
enum Advance {
    /// target（元の repo の `main`）に commit する。
    Target,
    /// task の branch（作業ツリーの HEAD）に commit する。
    Head,
}

/// 不変条件 (2): 材料の git が止まっている間に review の対象が進むと、その判定と材料は使わない。`ReviewTargetAdvanced` に
/// 捨てた判定の指摘（条件 0 の format の不合格）を残し、attempts を使わず reviewing のままで、repair WU を作らない。
/// やり直した review が今の作業ツリーで材料を読み直し、repair WU は 1 つだけ（今の diff_stat）になる。
async fn stale_target_discards_verdict_and_facts(advance: Advance) {
    let mut f = fixture();
    let gate = f.facts_gate();
    f.tick_until_facts_block(&gate).await;
    f.assert_verdict_not_applied();
    let attempts = f.attempts();
    match advance {
        Advance::Target => {
            commit_file(f.repo.path(), "shared.txt", &lines("line1", "changed"));
        }
        Advance::Head => {
            let cwd = f.adapter.cwd.lock().unwrap().clone().expect("worker cwd");
            commit_file(&cwd, "extra.txt", "extra\n");
        }
    }
    // 上の試験と同じく、gate（偽の git の dir）は最後の待ちの後まで残す。
    gate.disarm();
    gate.release(1);

    let (store, id) = (f.store.clone(), f.id);
    let settled = |s: &Arc<SqliteStore>| {
        (events_of(s, id).iter()).any(|e| matches!(e, Event::ReviewTargetAdvanced { .. }))
            || (s.work_units_for(id).unwrap().iter())
                .any(|u| u.kind == task_core::WorkUnitKind::Repair)
            || s.get(id).unwrap().unwrap().status.is_terminal()
    };
    assert!(
        run_until_state(&mut f.d, || settled(&store)).await,
        "{:?}",
        events_of(&f.store, f.id)
    );
    // 古い判定と材料は使わない: stale として捨て、指摘だけを引き継ぐ。
    f.assert_verdict_not_applied();
    assert_eq!(f.attempts(), attempts);
    let advanced = f.advanced();
    assert_eq!(advanced.len(), 1, "{advanced:?}");
    assert!(
        advanced[0]
            .iter()
            .any(|v| v.criterion_idx == 0 && !v.pass && v.reason.contains("cargo fmt --check")),
        "{advanced:?}"
    );

    // やり直した review は今の作業ツリーで材料を読み直して判定する。
    let repaired = |s: &Arc<SqliteStore>| {
        (s.work_units_for(id).unwrap().iter()).any(|u| u.kind == task_core::WorkUnitKind::Repair)
            || s.get(id).unwrap().unwrap().status.is_terminal()
    };
    assert!(
        run_until_state(&mut f.d, || repaired(&store)).await,
        "{:?}",
        events_of(&f.store, f.id)
    );
    f.assert_one_repair_with_current_facts();
    assert_eq!(f.attempts(), attempts);
}

#[tokio::test]
async fn review_input_offtick_target_advance_discards_verdict_and_facts() {
    stale_target_discards_verdict_and_facts(Advance::Target).await;
}

#[tokio::test]
async fn review_input_offtick_head_advance_discards_verdict_and_facts() {
    stale_target_discards_verdict_and_facts(Advance::Head).await;
}
