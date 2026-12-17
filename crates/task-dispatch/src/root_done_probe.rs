//! ADR 2026-11-07-root-done-tick-phase-timing: `root_done_tick` の段別計測。
//!
//! 計測は毎 tick 固定の大きさの struct に足すだけで、確保はしない（D4）。`root_done_tick` 全体が閾値を
//! 超えた tick だけ、`cos.root_done.*` の項目を tick_cos_chat_launch の内訳に足す（D3）。slow tick の警告
//! （`tick_steps.rs` の "slow tick phases"）はその列を `steps_us` に出す。時間の項目は µs、行数・回数の項目は
//! 名前の末尾が `_rows`・`_calls`・`_max`。store の呼び出しは処理（この thread の CPU 時間）と待ち（経過時間の
//! 残り。lock・`busy_timeout`・disk・run queue の待ち）に分ける（D2、付記「thread の CPU 時間」）。
//! 測りながら事実を集める `collect_facts`（root_done の D4）と、そこから呼ぶ `progress_markdown` もここに置く。
//! new の行の delivery の待ち（`facts_unless_delivery_waits`）と `progress_markdown` の git の起動回数は
//! ADR 2026-11-07-root-done-tick-fix で決めた（待ちの間は事実を作らない・候補を git grep で絞る）。
//! `progress_markdown` の git は tick の外の worker（[`ProgressReads`]）で走らせ、答えが揃うまで行は今の状態のまま
//! 事実を作らない（ADR 2026-12-13-tick-git-nfs-stall §23）。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use task_core::{Delivery, DeliveryState, SqliteStore, TaskId, WorkspaceSpec};
use task_ops::root_done::{self, ChildFact, RootDoneFacts, RootDoneInputs};

use crate::offtick_answers::{OffTickAnswers, OffTickJob};

/// これを超えた `root_done_tick` だけ内訳を出す（D3）。`CosChatLaunch::root_done_probe_threshold` の既定値。
pub(crate) const ROOT_DONE_PROBE_THRESHOLD: Duration = Duration::from_millis(100);

pub(crate) fn us(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

/// store の呼び出しの回数・待ち・処理（µs）。
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct StoreSpan {
    pub(crate) calls: u64,
    pub(crate) wait_us: u64,
    pub(crate) work_us: u64,
}

/// この thread がこれまでに使った CPU 時間。読めなければ `None`（そのときは呼び出し全体を処理に数える）。
fn thread_cpu_time() -> Option<Duration> {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` は有効な書き込み先で、`clock_gettime` はそこに値を書くだけ。
    let rc = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    if rc != 0 {
        return None;
    }
    let secs = u64::try_from(ts.tv_sec).ok()?;
    let nanos = u32::try_from(ts.tv_nsec).ok()?;
    Some(Duration::new(secs, nanos))
}

impl StoreSpan {
    /// `f` を 1 回の store の呼び出しとして測る。処理はこの間にこの thread が使った CPU 時間、
    /// 待ちは経過時間から処理を引いた残り（Mutex・読み取りプール・`busy_timeout`・disk・run queue の待ち）。
    pub(crate) fn time<T>(&mut self, f: impl FnOnce() -> T) -> T {
        let cpu_before = thread_cpu_time();
        let started = Instant::now();
        let out = f();
        let elapsed = started.elapsed();
        let work = match (cpu_before, thread_cpu_time()) {
            (Some(before), Some(after)) => after.saturating_sub(before).min(elapsed),
            _ => elapsed,
        };
        self.calls += 1;
        self.wait_us = self
            .wait_us
            .saturating_add(us(elapsed.saturating_sub(work)));
        self.work_us = self.work_us.saturating_add(us(work));
        out
    }

    fn add(&mut self, other: &StoreSpan) {
        self.calls += other.calls;
        self.wait_us = self.wait_us.saturating_add(other.wait_us);
        self.work_us = self.work_us.saturating_add(other.work_us);
    }

    fn total_us(&self) -> u64 {
        self.wait_us.saturating_add(self.work_us)
    }
}

/// `root_done_facts` 1 回分（または合計）の内訳。
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct FactsProbe {
    pub(crate) get: StoreSpan,
    pub(crate) events_for: StoreSpan,
    /// `events_for` が返した件数の最大。
    pub(crate) events_for_max: u64,
    pub(crate) delivery_get: StoreSpan,
    pub(crate) children: StoreSpan,
    pub(crate) repo_get: StoreSpan,
    /// 目的ごとの判断の材料の読み（`root_done::read_objectives`。new の行だけ）。
    pub(crate) objectives: StoreSpan,
    /// `progress_markdown` の時間（git の process を含む）と git の起動回数。
    pub(crate) progress_us: u64,
    pub(crate) progress_git_calls: u64,
    /// delivery の待ちで事実を作らずに戻った行の数（ADR 2026-11-07-root-done-tick-fix D4）。
    pub(crate) delivery_wait_rows: u64,
}

impl FactsProbe {
    pub(crate) fn total_us(&self) -> u64 {
        [
            self.get.total_us(),
            self.events_for.total_us(),
            self.delivery_get.total_us(),
            self.children.total_us(),
            self.repo_get.total_us(),
            self.objectives.total_us(),
            self.progress_us,
        ]
        .into_iter()
        .fold(0, u64::saturating_add)
    }

    fn add(&mut self, other: &FactsProbe) {
        self.get.add(&other.get);
        self.events_for.add(&other.events_for);
        self.events_for_max = self.events_for_max.max(other.events_for_max);
        self.delivery_get.add(&other.delivery_get);
        self.children.add(&other.children);
        self.repo_get.add(&other.repo_get);
        self.objectives.add(&other.objectives);
        self.progress_us = self.progress_us.saturating_add(other.progress_us);
        self.progress_git_calls = self
            .progress_git_calls
            .saturating_add(other.progress_git_calls);
        self.delivery_wait_rows = self
            .delivery_wait_rows
            .saturating_add(other.delivery_wait_rows);
    }
}

/// 1 回の `root_done_tick` の内訳。
#[derive(Debug, Default)]
pub(crate) struct RootDoneProbe {
    pub(crate) ingest_us: u64,
    pub(crate) cursor_get: StoreSpan,
    pub(crate) events_since: StoreSpan,
    pub(crate) events_since_rows: u64,
    /// done 遷移の event を持つ task（頁の中で重複を除いた数）。
    pub(crate) candidate_rows: u64,
    pub(crate) candidate_get: StoreSpan,
    pub(crate) candidate_events_for: StoreSpan,
    pub(crate) candidate_events_for_max: u64,
    pub(crate) insert: StoreSpan,
    pub(crate) cursor_set: StoreSpan,
    pub(crate) advance_us: u64,
    pub(crate) open: StoreSpan,
    pub(crate) open_rows: u64,
    pub(crate) facts: FactsProbe,
    pub(crate) facts_row_max_us: u64,
}

impl RootDoneProbe {
    /// 1 行分の事実づくりを合計に足す。
    pub(crate) fn add_row(&mut self, row: &FactsProbe) {
        self.facts.add(row);
        self.facts_row_max_us = self.facts_row_max_us.max(row.total_us());
    }

    /// 閾値を超えた行の警告（D3）。task・state・段の µs・件数を 1 行に出す。
    pub(crate) fn warn_row(task: TaskId, state: &str, row: &FactsProbe) {
        tracing::warn!(
            task = %task,
            state,
            facts_us = row.total_us(),
            get_wait_us = row.get.wait_us,
            get_work_us = row.get.work_us,
            events_for_wait_us = row.events_for.wait_us,
            events_for_work_us = row.events_for.work_us,
            events_for_rows = row.events_for_max,
            delivery_get_wait_us = row.delivery_get.wait_us,
            delivery_get_work_us = row.delivery_get.work_us,
            children_wait_us = row.children.wait_us,
            children_work_us = row.children.work_us,
            progress_us = row.progress_us,
            progress_git_calls = row.progress_git_calls,
            "slow root-done row"
        );
    }

    /// `cos.root_done.*` の項目（D3）。
    pub(crate) fn parts(&self) -> Vec<(&'static str, u64)> {
        let f = &self.facts;
        let advance_other = self
            .advance_us
            .saturating_sub(self.open.total_us())
            .saturating_sub(f.total_us());
        vec![
            ("cos.root_done.ingest_us", self.ingest_us),
            ("cos.root_done.cursor_get.wait_us", self.cursor_get.wait_us),
            ("cos.root_done.cursor_get.work_us", self.cursor_get.work_us),
            ("cos.root_done.events_since_calls", self.events_since.calls),
            ("cos.root_done.events_since_rows", self.events_since_rows),
            (
                "cos.root_done.events_since.wait_us",
                self.events_since.wait_us,
            ),
            (
                "cos.root_done.events_since.work_us",
                self.events_since.work_us,
            ),
            ("cos.root_done.candidate_rows", self.candidate_rows),
            (
                "cos.root_done.candidate_get.wait_us",
                self.candidate_get.wait_us,
            ),
            (
                "cos.root_done.candidate_get.work_us",
                self.candidate_get.work_us,
            ),
            (
                "cos.root_done.candidate_events_for.wait_us",
                self.candidate_events_for.wait_us,
            ),
            (
                "cos.root_done.candidate_events_for.work_us",
                self.candidate_events_for.work_us,
            ),
            (
                "cos.root_done.candidate_events_for_max",
                self.candidate_events_for_max,
            ),
            ("cos.root_done.insert_calls", self.insert.calls),
            ("cos.root_done.insert.wait_us", self.insert.wait_us),
            ("cos.root_done.insert.work_us", self.insert.work_us),
            ("cos.root_done.cursor_set.wait_us", self.cursor_set.wait_us),
            ("cos.root_done.cursor_set.work_us", self.cursor_set.work_us),
            ("cos.root_done.advance_us", self.advance_us),
            ("cos.root_done.open_rows", self.open_rows),
            ("cos.root_done.open.wait_us", self.open.wait_us),
            ("cos.root_done.open.work_us", self.open.work_us),
            ("cos.root_done.delivery_wait_rows", f.delivery_wait_rows),
            ("cos.root_done.facts_calls", f.get.calls),
            ("cos.root_done.facts.get.wait_us", f.get.wait_us),
            ("cos.root_done.facts.get.work_us", f.get.work_us),
            (
                "cos.root_done.facts.events_for.wait_us",
                f.events_for.wait_us,
            ),
            (
                "cos.root_done.facts.events_for.work_us",
                f.events_for.work_us,
            ),
            ("cos.root_done.facts.events_for_max", f.events_for_max),
            (
                "cos.root_done.facts.delivery_get_calls",
                f.delivery_get.calls,
            ),
            (
                "cos.root_done.facts.delivery_get.wait_us",
                f.delivery_get.wait_us,
            ),
            (
                "cos.root_done.facts.delivery_get.work_us",
                f.delivery_get.work_us,
            ),
            ("cos.root_done.facts.children.wait_us", f.children.wait_us),
            ("cos.root_done.facts.children.work_us", f.children.work_us),
            ("cos.root_done.facts.repo_get.wait_us", f.repo_get.wait_us),
            ("cos.root_done.facts.repo_get.work_us", f.repo_get.work_us),
            (
                "cos.root_done.facts.objectives.wait_us",
                f.objectives.wait_us,
            ),
            (
                "cos.root_done.facts.objectives.work_us",
                f.objectives.work_us,
            ),
            ("cos.root_done.facts.progress_us", f.progress_us),
            (
                "cos.root_done.facts.progress_git_calls",
                f.progress_git_calls,
            ),
            ("cos.root_done.facts.row_max_us", self.facts_row_max_us),
            ("cos.root_done.advance_other_us", advance_other),
        ]
    }
}

/// root（task）ごとの進捗ファイルの読みの worker と答え（`CosChatLaunch` の欄。process の中だけ。§23）。
pub(crate) type ProgressReads = OffTickAnswers<TaskId, ProgressJob>;

/// 1 つの root の進捗ファイルの読みの仕事（delivery の repo と head）。head が変われば答えを捨てて読み直す。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProgressJob {
    repo: PathBuf,
    head: String,
    task_id: TaskId,
}

impl OffTickJob for ProgressJob {
    const WHAT: &'static str = "root-done-progress";
    /// 進捗ファイルの本文（読めなければ `None`）と、起こした git の process の数。
    type Answer = (Option<String>, u64);

    fn run(&self) -> Self::Answer {
        let mut calls = 0;
        let text = progress_markdown(&self.repo, &self.head, self.task_id, &mut calls);
        (text, calls)
    }
}

/// 統合 commit の tree（delivery の head）から、この task を `tasks:` に持つ進捗ファイルを探して本文を返す。
/// 読めなければ `None`（事実には「不明」と出る）。`git_calls` に起こした git の process の数を足す
/// （ADR 2026-11-07-root-done-tick-phase-timing D1）。
///
/// ADR 2026-11-07-root-done-tick-fix D2/D3: `git grep` 1 回で `tasks:` の行にこの id を持つ file だけを候補にし、
/// 候補を tree の名前順に `git show` して front matter を確かめる。git の起動は「1 + 候補の数」で、
/// 進捗ファイルの数に比例しない。返す file は名前順で最初に `tasks:` にこの id を持つ file（今までと同じ）。
fn progress_markdown(
    repo: &std::path::Path,
    head: &str,
    task_id: TaskId,
    git_calls: &mut u64,
) -> Option<String> {
    // 上限は読み取りの `GIT_TIMEOUT`（30 s）。打ち切り・失敗は「読めない」（事実には「不明」と出る）。
    let mut git = |args: &[&str]| -> Option<String> {
        *git_calls += 1;
        let out = task_ops::changes::git(repo, args, task_ops::changes::GIT_TIMEOUT)?;
        out.ok.then_some(out.stdout)
    };
    let pattern = format!("^[[:space:]]*tasks:.*{task_id}");
    let listing = git(&[
        "grep",
        "-l",
        "-z",
        "-E",
        "--no-color",
        "-e",
        &pattern,
        head,
        "--",
        "agent-docs/progress",
    ])?;
    let prefix = format!("{head}:");
    for path in listing
        .split('\0')
        .filter_map(|entry| entry.strip_prefix(&prefix))
        .filter(|p| p.ends_with(".md"))
    {
        let Some(text) = git(&["show", &format!("{head}:{path}")]) else {
            continue;
        };
        if root_done::progress_mentions_task(&text, task_id) {
            return Some(text);
        }
    }
    None
}

/// ADR 2026-11-07-root-done-tick-fix D1: new の行は先に delivery だけを読む。delivery が待ちの状態
/// （取り込み・release 準備）で `within_wait`（待ちの上限の前）なら、事実を作らずに `None` を返す。
/// 待ちでなければ、読んだ delivery をそのまま使って事実を 1 回作る（進捗ファイルの読みの答えを待つ間も `None`。§23）。
/// `wait_here` は [`OffTickAnswers::take_or_start`](crate::offtick_answers::OffTickAnswers::take_or_start) と同じ（§24）。
/// CoS に置く投稿の事実なので、目的ごとの判断の材料（ADR 2026-12-16-objective-decision-loop D2・D3）も `now` で読む。
pub(crate) fn facts_unless_delivery_waits(
    store: &SqliteStore,
    reads: &mut ProgressReads,
    (task_id, now): (TaskId, time::OffsetDateTime),
    within_wait: bool,
    probe: &mut FactsProbe,
    wait_here: bool,
) -> Result<Option<RootDoneFacts>, String> {
    let delivery = probe
        .delivery_get
        .time(|| store.delivery_get(task_id))
        .map_err(|e| e.to_string())?;
    let waiting = matches!(
        delivery.as_ref().map(|d| d.state),
        Some(
            DeliveryState::Reviewing
                | DeliveryState::MergeQueued
                | DeliveryState::Merging
                | DeliveryState::Preparing
        )
    );
    if waiting && within_wait {
        probe.delivery_wait_rows += 1;
        return Ok(None);
    }
    let row = (task_id, Some(now));
    facts_with_delivery(store, reads, row, delivery, probe, wait_here)
}

/// D4: DB の行と進捗ファイルだけから事実を集める。段の時間は `probe` に足す
/// （ADR 2026-11-07-root-done-tick-phase-timing D1）。進捗ファイルの読みの答えを待つ間は `None`（§23）。
pub(crate) fn collect_facts(
    store: &SqliteStore,
    reads: &mut ProgressReads,
    task_id: TaskId,
    probe: &mut FactsProbe,
    wait_here: bool,
) -> Result<Option<RootDoneFacts>, String> {
    let delivery = probe
        .delivery_get
        .time(|| store.delivery_get(task_id))
        .map_err(|e| e.to_string())?;
    facts_with_delivery(store, reads, (task_id, None), delivery, probe, wait_here)
}

/// `collect_facts` の残り（delivery は呼び出し側が読んだもの）。進捗ファイルは delivery の repo と head を
/// tick の外の worker が読み、答えが無ければ（worker を起こして）`None` を返す。`progress_us` はこの thread の時間、
/// `progress_git_calls` は答えを作った worker が起こした git の数（§23）。`objectives_at` があれば、進捗ファイルの答えの後に
/// 目的ごとの判断の材料を 1 回読む（待ちの間は読まない）。
fn facts_with_delivery(
    store: &SqliteStore,
    reads: &mut ProgressReads,
    (task_id, objectives_at): (TaskId, Option<time::OffsetDateTime>),
    delivery: Option<Delivery>,
    probe: &mut FactsProbe,
    wait_here: bool,
) -> Result<Option<RootDoneFacts>, String> {
    let task = probe
        .get
        .time(|| store.get(task_id))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("task {task_id} is gone"))?;
    let events = probe
        .events_for
        .time(|| store.events_for(task_id))
        .map_err(|e| e.to_string())?;
    probe.events_for_max = probe.events_for_max.max(events.len() as u64);
    let children: Vec<ChildFact> = probe
        .children
        .time(|| store.children(task_id))
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|c| ChildFact {
            title: c.title,
            status: c.status,
        })
        .collect();
    let job = delivery.as_ref().and_then(|d| {
        let repo = probe
            .repo_get
            .time(|| store.repo_get(d.repo_id))
            .ok()
            .flatten()?;
        match repo.location {
            WorkspaceSpec::Local { path, .. } => Some(ProgressJob {
                repo: path,
                head: d.head.clone(),
                task_id,
            }),
            _ => None,
        }
    });
    let progress = match job {
        Some(job) => {
            let started = Instant::now();
            let answer = reads.take_or_start(&task_id, job, wait_here);
            probe.progress_us = probe.progress_us.saturating_add(us(started.elapsed()));
            let Some(answer) = answer else {
                return Ok(None);
            };
            let (text, calls) = answer.unwrap_or((None, 0));
            probe.progress_git_calls = probe.progress_git_calls.saturating_add(calls);
            text
        }
        None => None,
    };
    let objectives = match objectives_at {
        Some(now) => probe
            .objectives
            .time(|| root_done::read_objectives(store, &task, &events, now))
            .map_err(|e| e.to_string())?,
        None => None,
    };
    Ok(Some(root_done::collect(RootDoneInputs {
        task: &task,
        events: &events,
        delivery: delivery.as_ref(),
        children: &children,
        progress_markdown: progress.as_deref(),
        objectives: objectives.as_ref(),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// 回数は呼んだ数になる。眠っている間は CPU を使わないので、20 ms 眠る呼び出しは待ちが 10 ms 以上・
    /// 処理が 10 ms 未満になる。眠る時間は下限としてだけ使い、負荷で遅れても結果は変わらない（ADR 付記）。
    #[test]
    fn store_span_counts_calls_and_splits_off_cpu_wait_from_cpu_work() {
        assert!(thread_cpu_time().is_some(), "CLOCK_THREAD_CPUTIME_ID");
        let mut span = StoreSpan::default();
        let v = span.time(|| 7);
        assert_eq!(v, 7);
        assert_eq!(span.calls, 1);
        let mut slept = StoreSpan::default();
        slept.time(|| std::thread::sleep(Duration::from_millis(20)));
        assert_eq!(slept.calls, 1);
        assert!(slept.wait_us + slept.work_us >= 20_000, "elapsed {slept:?}");
        assert!(slept.wait_us >= 10_000, "{slept:?}");
        assert!(slept.work_us < 10_000, "{slept:?}");
    }

    fn git(dir: &std::path::Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// ADR 2026-11-07-root-done-tick-fix D2: `tasks:` の行にこの id を持つ file だけを候補にして、名前順で最初に
    /// front matter の `tasks:` がこの id を持つ file を返す。本文だけで触れる file・別の id の file・`.md` 以外は
    /// show しない。git の起動は grep 1 回 + 候補の数で、別の task の file の数に依らない。
    #[test]
    fn progress_markdown_shows_only_files_whose_tasks_line_has_the_id() {
        let dir = crate::test_support::WritableTempDir::new();
        let repo = dir.path();
        let progress = repo.join("agent-docs/progress");
        std::fs::create_dir_all(progress.join("2026-11-07-wu")).expect("dirs");
        let id = TaskId::new();
        let other = TaskId::new();
        let write = |name: &str, body: String| {
            std::fs::write(progress.join(name), body).expect("write");
        };
        for i in 0..40 {
            write(
                &format!("2026-01-01-other-{i:02}.md"),
                format!("---\ntasks: [{other}]\n---\n# other\n"),
            );
        }
        write(
            "2026-02-01-body.md",
            format!("---\ntasks: [{other}]\n---\n# 前の task {id} の続き\n"),
        );
        // 候補だが front matter の外: show して外す。
        write(
            "2026-03-01-outside.md",
            format!("---\ntasks: [{other}]\n---\n例:\ntasks: [{id}]\n"),
        );
        write("2026-04-01-notes.txt", format!("tasks: [{id}]\n"));
        write(
            "2026-11-07-wu/a.md",
            format!("---\ntasks: [\"{id}\"]\n---\n# 最初の file\n"),
        );
        write(
            "2026-12-31-later.md",
            format!("---\ntasks: [{id}]\n---\n# 後の file\n"),
        );
        git(repo, &["init", "-q"]);
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-q", "-m", "progress"]);
        let head = git(repo, &["rev-parse", "HEAD"]);

        let mut calls = 0;
        let text = progress_markdown(repo, &head, id, &mut calls).expect("found");
        assert!(text.contains("# 最初の file"), "{text}");
        assert_eq!(calls, 3, "grep + outside.md + 2026-11-07-wu/a.md");

        let mut calls = 0;
        assert!(progress_markdown(repo, &head, TaskId::new(), &mut calls).is_none());
        assert_eq!(calls, 1, "grep only");

        let mut calls = 0;
        assert!(progress_markdown(repo, "0000000", id, &mut calls).is_none());
        assert_eq!(calls, 1, "a head git cannot read");
    }

    #[test]
    fn parts_are_prefixed_and_unique() {
        let probe = RootDoneProbe::default();
        let parts = probe.parts();
        let mut names: Vec<_> = parts.iter().map(|(n, _)| *n).collect();
        assert!(names.iter().all(|n| n.starts_with("cos.root_done.")));
        let len = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), len, "duplicate names");
    }
}
