//! ADR 2026-12-13-tick-git-nfs-stall §23: 結果を使う単位ごとの tick の外の worker（std の thread）と答え（process の中だけ）。
//!
//! 入口は鍵（試行・task）ごとに [`OffTickAnswers::take_or_start`] を呼ぶ。答えがあれば取り出して使い（使った答えは捨てる）、
//! worker が走っていれば見送り、無ければ worker を起こして見送る。仕事が変われば答えを捨ててやり直す。使われないまま
//! `STALE_ANSWER` を過ぎた答えは捨てる。答えは DB に書かないので、daemon が入れ替わったら次の daemon が最初からやり直す。
//! 使い手: 評価 run の起動の worktree（`crate::eval_prepare`）と root 完了の要約の進捗ファイルの読み（`crate::root_done_probe`）。
//! この module は `dispatcher` を使わない。

use std::collections::HashMap;
use std::hash::Hash;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// 使われない答えを捨てるまでの時間、走り続ける worker を warn に上げるまでの時間（§17・§18・§20 と同じ値）。
const STALE_ANSWER: Duration = Duration::from_secs(600);

/// tick の外で走らせる仕事（git を含む）。`run` は worker の thread で 1 回呼ばれる。
pub(crate) trait OffTickJob: Clone + PartialEq + Send + 'static {
    /// log の名前。
    const WHAT: &'static str;
    type Answer: Send + 'static;
    fn run(&self) -> Self::Answer;
}

struct Flight<J: OffTickJob> {
    job: J,
    started: Instant,
    handle: Option<JoinHandle<J::Answer>>,
    /// 回収した時刻と答え（`Err` は worker の起動の失敗か panic）。
    answer: Option<(Instant, Result<J::Answer, String>)>,
}

/// 鍵ごとの worker と答え。鍵ごとに worker は高々 1 本。
pub(crate) struct OffTickAnswers<K, J: OffTickJob> {
    flights: HashMap<K, Flight<J>>,
    /// 試験の既定（`TestHooks::git_off_tick` が `false`）: 起こした worker の終わりをその場で待つ。本番は常に `false`。
    wait_here: bool,
}

impl<K, J: OffTickJob> Default for OffTickAnswers<K, J> {
    fn default() -> Self {
        Self {
            flights: HashMap::new(),
            // 試験の既定はその場で待つ（tick を通らない試験も今までと同じ判断を見る）。本番は常に `false`。
            wait_here: cfg!(test),
        }
    }
}

impl<K, J: OffTickJob> std::fmt::Debug for OffTickAnswers<K, J> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OffTickAnswers")
            .field("what", &J::WHAT)
            .field("flights", &self.flights.len())
            .field("wait_here", &self.wait_here)
            .finish()
    }
}

impl<K: Eq + Hash + Clone + std::fmt::Debug, J: OffTickJob> OffTickAnswers<K, J> {
    /// 鍵 `key` の答えがあれば取り出して返す（`Some`）。worker が走っていれば `None`、無ければ `job` の worker を起こして `None`
    /// （試験の既定 `wait_here` はその場で待って答えを返す）。
    pub(crate) fn take_or_start(&mut self, key: &K, job: J) -> Option<Result<J::Answer, String>> {
        self.collect();
        if self.flights.get(key).is_some_and(|f| f.job != job) {
            self.flights.remove(key);
        }
        if let Some(flight) = self.flights.get(key) {
            if flight.answer.is_some() {
                return self.take(key);
            }
            let running = flight.started.elapsed();
            if running >= STALE_ANSWER {
                tracing::warn!(
                    what = J::WHAT,
                    ?key,
                    running_secs = running.as_secs(),
                    "off-tick git still running"
                );
            } else {
                tracing::debug!(
                    what = J::WHAT,
                    ?key,
                    running_secs = running.as_secs(),
                    "off-tick git still running"
                );
            }
            return None;
        }
        let work = job.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("offtick-{}", J::WHAT))
            .spawn(move || work.run());
        let (handle, answer) = match spawned {
            Ok(handle) => (Some(handle), None),
            Err(e) => (
                None,
                Some((Instant::now(), Err(format!("{} worker: {e}", J::WHAT)))),
            ),
        };
        tracing::debug!(what = J::WHAT, ?key, "started off the tick");
        self.flights.insert(
            key.clone(),
            Flight {
                job,
                started: Instant::now(),
                handle,
                answer,
            },
        );
        if self.wait_here || self.flights.get(key).is_some_and(|f| f.handle.is_none()) {
            self.join_all();
            return self.take(key);
        }
        None
    }

    /// worker が走っている（答えがまだ無い）鍵の数。
    pub(crate) fn running(&self) -> usize {
        self.flights
            .values()
            .filter(|f| f.handle.as_ref().is_some_and(|h| !h.is_finished()))
            .count()
    }

    /// 走っている worker の終わりを待ち、答えを回収する（出来事待ち。試験と `wait_here`）。
    pub(crate) fn join_all(&mut self) {
        for flight in self.flights.values_mut() {
            Self::reap(flight, true);
        }
    }

    /// 試験用: `TestHooks::git_off_tick` の写し（tick の始めに置く）。
    #[cfg(test)]
    pub(crate) fn set_wait_here(&mut self, wait_here: bool) {
        self.wait_here = wait_here;
    }

    fn take(&mut self, key: &K) -> Option<Result<J::Answer, String>> {
        self.flights
            .remove(key)
            .and_then(|f| f.answer)
            .map(|(_, a)| a)
    }

    /// 終わった worker の答えを回収し、使われないまま `STALE_ANSWER` を過ぎた答えを捨てる。
    fn collect(&mut self) {
        for flight in self.flights.values_mut() {
            Self::reap(flight, false);
        }
        self.flights.retain(|key, f| {
            let stale = f
                .answer
                .as_ref()
                .is_some_and(|(at, _)| at.elapsed() >= STALE_ANSWER);
            if stale {
                tracing::info!(what = J::WHAT, ?key, "off-tick answer unused; dropped");
            }
            !stale
        });
    }

    fn reap(flight: &mut Flight<J>, block: bool) {
        if !block && !flight.handle.as_ref().is_some_and(JoinHandle::is_finished) {
            return;
        }
        if let Some(handle) = flight.handle.take() {
            let answer = handle
                .join()
                .map_err(|_| format!("{} worker panicked", J::WHAT));
            flight.answer = Some((Instant::now(), answer));
        }
    }
}
