//! ADR 2026-12-13-tick-git-nfs-stall §23: 結果を使う単位ごとの tick の外の worker（std の thread）と答え（process の中だけ）。
//!
//! 入口は鍵（試行・task）ごとに [`OffTickAnswers::take_or_start`] を呼ぶ。答えがあれば取り出して使い（使った答えは捨てる）、
//! worker が走っていれば見送り、無ければ worker を起こして見送る。仕事が変われば答えを捨ててやり直す（走っている worker は
//! 捨てずに終わりを待つ。鍵ごとに worker は高々 1 本）。使われないまま `STALE_ANSWER` を過ぎた答えは捨てる。答えは DB に書かないので、daemon が入れ替わったら次の daemon が最初からやり直す。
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
    /// 試験用: 次の worker の起動（`thread::spawn`）を失敗させる（thread を起こせない host の再現）。
    #[cfg(test)]
    fail_next_spawn: bool,
}

impl<K, J: OffTickJob> Default for OffTickAnswers<K, J> {
    fn default() -> Self {
        Self {
            flights: HashMap::new(),
            // 試験の既定はその場で待つ（tick を通らない試験も今までと同じ判断を見る）。本番は常に `false`。
            wait_here: cfg!(test),
            #[cfg(test)]
            fail_next_spawn: false,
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
    /// （試験の既定 `wait_here` はその場で待って答えを返す）。仕事が変わったら前の答えを捨てて起こし直すが、前の仕事の worker が
    /// 走っている間は起こさずに `None`（同じ鍵の thread を積み増さない。走っている git の後始末は呼び出し側が終わりを待って行う）。
    pub(crate) fn take_or_start(&mut self, key: &K, job: J) -> Option<Result<J::Answer, String>> {
        self.collect();
        if self
            .flights
            .get(key)
            .is_some_and(|f| f.job != job && f.answer.is_some())
        {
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
        let spawned = self.spawn(move || work.run());
        // 起こせなかったら答えは失敗（`Err`）。この鍵の答えだけをすぐ返し、他の鍵の worker（git）は待たない。
        let (handle, answer) = match spawned {
            Ok(handle) => (Some(handle), None),
            Err(e) => {
                tracing::warn!(what = J::WHAT, ?key, error = %e, "could not start the off-tick worker");
                (
                    None,
                    Some((Instant::now(), Err(format!("{} worker: {e}", J::WHAT)))),
                )
            }
        };
        let failed = handle.is_none();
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
        if failed || self.wait_here {
            // その場で待つのはこの鍵の worker だけ（他の鍵の worker を待たない）。
            if let Some(flight) = self.flights.get_mut(key) {
                Self::reap(flight, true);
            }
            return self.take(key);
        }
        None
    }

    fn spawn<F>(&mut self, work: F) -> std::io::Result<JoinHandle<J::Answer>>
    where
        F: FnOnce() -> J::Answer + Send + 'static,
    {
        #[cfg(test)]
        if std::mem::take(&mut self.fail_next_spawn) {
            return Err(std::io::Error::other("test: no thread"));
        }
        std::thread::Builder::new()
            .name(format!("offtick-{}", J::WHAT))
            .spawn(work)
    }

    /// worker が走っている（答えがまだ無い）鍵の数。
    pub(crate) fn running(&self) -> usize {
        self.flights.values().filter(|f| Self::in_flight(f)).count()
    }

    /// 鍵 `key` の worker が走っているか（その仕事の git がまだ終わっていない）。
    pub(crate) fn is_running(&self, key: &K) -> bool {
        self.flights.get(key).is_some_and(Self::in_flight)
    }

    fn in_flight(flight: &Flight<J>) -> bool {
        flight.handle.as_ref().is_some_and(|h| !h.is_finished())
    }

    /// 試験用: 走っている worker の終わりを待ち、答えを回収する（出来事待ち）。
    #[cfg(test)]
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

    /// 試験用: 次の worker の起動を失敗させる。
    #[cfg(test)]
    pub(crate) fn fail_next_spawn(&mut self) {
        self.fail_next_spawn = true;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::mpsc;

    /// 受け取った合図まで返らない仕事（偽の git の代わり。実時間に依らない出来事待ち）。
    #[derive(Clone)]
    struct Blocking {
        name: &'static str,
        gate: Arc<std::sync::Mutex<mpsc::Receiver<()>>>,
    }

    impl PartialEq for Blocking {
        fn eq(&self, other: &Self) -> bool {
            self.name == other.name
        }
    }

    impl OffTickJob for Blocking {
        const WHAT: &'static str = "blocking";
        type Answer = &'static str;
        fn run(&self) -> &'static str {
            let _ = self.gate.lock().expect("gate").recv();
            self.name
        }
    }

    fn blocking(name: &'static str) -> (Blocking, mpsc::Sender<()>) {
        let (tx, rx) = mpsc::channel();
        (
            Blocking {
                name,
                gate: Arc::new(std::sync::Mutex::new(rx)),
            },
            tx,
        )
    }

    /// 見張り: 試験が `done` を送らないまま 5 s 過ぎたら（tick が a の worker を待って返らない）a の gate を開けて、
    /// 「a の worker はまだ走っている」の assert で落とす（偽の git の試験の見張りと同じ形。直った後は使われない）。
    fn release_if_stuck(release_a: &mpsc::Sender<()>) -> mpsc::Sender<()> {
        let (done, stuck) = mpsc::channel::<()>();
        let release_a = release_a.clone();
        std::thread::spawn(move || {
            if stuck.recv_timeout(Duration::from_secs(5)).is_err() {
                let _ = release_a.send(());
            }
        });
        done
    }

    /// ADR 2026-12-13-tick-git-nfs-stall §23: worker の thread を起こせなかった鍵は失敗の答えをその場で返し、他の鍵の走っている
    /// worker（git）を待たない。守る不変条件: tick は別の単位の git の終わりを待たない。他の試験は thread を起こせる host で走るので
    /// この経路を通らない。直す前は起動の失敗で全部の worker を待った（`join_all`）。
    #[test]
    fn spawn_failure_answers_its_own_key_without_waiting_for_other_workers() {
        let mut table: OffTickAnswers<&'static str, Blocking> = OffTickAnswers::default();
        table.set_wait_here(false);
        let (a, release_a) = blocking("a");
        assert!(
            table.take_or_start(&"a", a.clone()).is_none(),
            "a の worker を起こして見送る"
        );
        assert_eq!(table.running(), 1);

        let (b, _release_b) = blocking("b");
        table.fail_next_spawn();
        let done = release_if_stuck(&release_a);
        let answer = table
            .take_or_start(&"b", b)
            .expect("起こせなかった鍵はその場で答える");
        assert!(
            answer
                .as_ref()
                .is_err_and(|e| e.contains("blocking worker")),
            "{answer:?}"
        );
        assert_eq!(
            table.running(),
            1,
            "a の worker はまだ走っている（待たなかった）"
        );
        done.send(()).expect("stop the guard");

        release_a.send(()).expect("release a");
        table.join_all();
        assert_eq!(table.take_or_start(&"a", a), Some(Ok("a")));
    }

    /// ADR 2026-12-13-tick-git-nfs-stall §23 の付記（attempt 3）: 仕事が変わっても、同じ鍵の worker が走っている間は新しい仕事の
    /// worker を起こさず（鍵ごとに worker は高々 1 本）、走っている worker が終わった後に前の答えを捨てて起こす。守る不変条件:
    /// 走っている git（評価 run の `worktree add`）の後始末を、その git が終わる前に始めない・同じ鍵の thread を積み増さない。
    /// 他の試験は仕事を変えないので検出できない。直す前は走っている worker を捨てて（thread は git を待ち続ける）すぐ起こした。
    #[test]
    fn job_change_waits_for_the_running_worker_of_the_same_key() {
        let mut table: OffTickAnswers<&'static str, Blocking> = OffTickAnswers::default();
        table.set_wait_here(false);
        let (a, release_a) = blocking("a");
        assert!(table.take_or_start(&"k", a).is_none());
        let (b, release_b) = blocking("b");
        release_b.send(()).expect("b returns at once when it runs");
        assert!(
            table.take_or_start(&"k", b.clone()).is_none(),
            "a の worker が走っている間は見送る"
        );
        assert_eq!(table.running(), 1, "走っているのは a の worker だけ");

        release_a.send(()).expect("release a");
        table.join_all();
        assert_eq!(table.running(), 0);
        assert!(
            table.take_or_start(&"k", b.clone()).is_none(),
            "a が終わった後に a の答えを捨てて b を起こす"
        );
        table.join_all();
        assert_eq!(table.take_or_start(&"k", b), Some(Ok("b")));
    }

    /// `wait_here`（試験の既定）でその場で待つのは起こした鍵の worker だけで、他の鍵の走っている worker は待たない。
    #[test]
    fn wait_here_joins_only_the_started_key() {
        let mut table: OffTickAnswers<&'static str, Blocking> = OffTickAnswers::default();
        table.set_wait_here(false);
        let (a, release_a) = blocking("a");
        assert!(table.take_or_start(&"a", a.clone()).is_none());
        table.set_wait_here(true);
        let (b, release_b) = blocking("b");
        release_b.send(()).expect("release b before the start");
        let done = release_if_stuck(&release_a);
        assert_eq!(table.take_or_start(&"b", b), Some(Ok("b")));
        assert_eq!(table.running(), 1, "a の worker はまだ走っている");
        done.send(()).expect("stop the guard");
        release_a.send(()).expect("release a");
        table.join_all();
        assert_eq!(table.take_or_start(&"a", a), Some(Ok("a")));
    }
}
