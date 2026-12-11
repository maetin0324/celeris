---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: repro-fold
status: done
completed: 2026-12-11
---
# WU repro-fold: クラスタ job の終了と v1 の上限の止めの再現の試験（直す前に落ちる）

task 01M9E8CT4T25MBRKH0XPH7MZWT の段 remove の再現の unit。ADR-0079 付記（2026-12-10）6. (a) の形（クラスタ job の終了の止めを
通常の遷移の後の止めにする。v1 の上限は `blocked(question)` を保つ）について、`crates/task-dispatch/src/dispatcher/tests/cluster_job_wait.rs`
に試験を 2 つ置いた（実 LLM・sleep・壁時計なし。上限は注入時計 `test_hooks.now` で越える）。production のコードは変えていない。
基準は `$CELERIS_WU_BASE`。

## 結論

- 2 つとも基準の production（この WU の HEAD）で単独で exit 100。落ちる位置は、どちらも job の終了・上限の直後の a の遷移の assert。
- 直した後の形は、production を一時的に 6. (a) の形にして確かめた（下の「直した後の形の確認」）。2 つとも通った。一時の変更は戻した。

## 試験

| 試験 | 形 | 直す前の結果 |
|---|---|---|
| `needed_before_hold_cluster_job_end` | v3 の leaf a の run が `needed_before: [a]` の決定を書いて job 42634 の wait で終わる（既存の `WaitDecisionAdapter`・`park_leaf_with_decision`）。job の終了の通知 | exit 100。a の遷移が `[(Blocked, Blocked, "decision")]`（`job_end_target` が `blocked(cluster_jobs)` から直接 `blocked(decision)` を書く） |
| `needed_before_hold_cluster_job_v1_limit` | v1 の計画（`plan_json`、段階なし）の WU a の run が wait で終わり、task は `blocked`（wait）。a が `blocked(cluster_jobs)` の間に a を指す決定 vault を `hold::write_raised` で出す。注入時計で上限（7200 秒）を越える | exit 100。a の遷移が `[(Blocked, Blocked, "decision")]`（v1 の上限の `blocked(question)` を決定で上書きする） |

各試験の assert（直した後に通る形）:
- `needed_before_hold_cluster_job_end`: job の終了の直後に、通知の前より後の a の遷移が `blocked → needs_continuation`（理由
  `cluster_jobs_finished`）・`needs_continuation → blocked`（理由 `decision`）の順。a は `blocked(decision)` で、30 回の tick で run を起こさない。
  決定に答えると `resumed == ["a"]`、a は `needs_continuation`（答えの後の遷移は `blocked → needs_continuation` の 1 つ）。続きの run の前置きは
  `previous_end = "waiting(cluster_jobs)"`・job の状態 `satisfied`（既存の `finish_leaf_as_a_continuation`）。`assert_replay_is_clean`。
- `needed_before_hold_cluster_job_v1_limit`: 決定を出した直後も a は `blocked(cluster_jobs)`。上限の直後の a の遷移は `blocked → blocked`
  （理由 `cluster_jobs_timed_out`）の 1 つで、a は `blocked(question)`、task は `blocked`、質問の文は「上限（7200 秒）」を含む。質問に答える
  （`task_ops::gate::answer`）と、回答の再開が a を `blocked → ready`（理由 `answer`）・`ready → blocked`（理由 `decision`）の順に書き、a は
  `blocked(decision)` で 30 回の tick で run を起こさない。決定に答えると `resumed == ["a"]`、a は `ready`、2 回目の run の後に task が `done`。
  `assert_replay_is_clean`。

### 守る不変条件

- クラスタ job の終了の止めは、回答の再開（付記 2026-12-09 4.）と同じ「通常の遷移 → 止めの遷移」の形で書く。止めの遷移の `from` が
  `needs_continuation` なので、解放は `decision::release_rows` の `waited_units`（最後の run が `Waiting` か）に頼らず、`from` の規則だけで
  job の wait の続き（`needs_continuation`）に戻る（付記 2026-12-10 6. (a)）。
- v1 の上限の質問待ち（`blocked(question)`）は決定の止めで上書きしない（付記 2026-12-09 1. の「理由を保つ」）。止めは質問への回答の再開の
  時点（`hold::judge_hold`）で当て、解放は最後の止めの遷移の `from`（`ready`）に戻す。
- どちらも replay（`task_ops::replay`）は DB の行と一致する。

### 既存の試験で検出できない理由

- `cluster_wait_decisions_job_end_first_holds_the_leaf_until_the_answer` は a の遷移の理由の列（`["dispatch", "cluster_jobs", "decision"]`）と
  答えの後の状態だけを見る。今の形（止めの遷移の `from` が `blocked`）でも、`waited_units` が解放の戻り先を `needs_continuation` にするので通る。
  新しい試験は遷移の `from`・`to` の並びを見る。
- `a_timed_out_wait_asks_a_human_and_the_answer_resumes` は WU の無い task の上限で、決定が無い。`cluster_wait_decisions_*` は v3 の leaf・atomic の
  節点で job が終わる（上限を過ぎない）形だけを見る。v1 の WU の上限で決定が止める形を走らせる試験は無かった。

### 決定の出し方（v1 の試験）

v1 の計画を持つ task は worker の決定を受け付けない（`Dispatcher::accepts_worker_decisions` が偽。ADR-0079 付記 2026-12-05 2.）。最初の版は
`WaitDecisionAdapter`（a の `result.json` に決定を書く）を使い、決定の行が 0 件で fixture の段で落ちた（`assert_open_worker_decision` の
`left: [] right: ["vault"]`）。そこで決定は、API の採用・replan と同じ書き込み `task_ops::decision::hold::write_raised`（raiser は空の key、
origin `Human`）で出す形に替えた（unit repro-settle の `commit_decision` と同じ判断）。`blocked(cluster_jobs)` の a はこの時点では止まらない
（`hold::raised_holds` は `pending`・`ready`・`needs_continuation` だけを止める）ことを assert している。adapter は既存の `TreeWaitAdapter`
（a の最初の run だけ wait）。`wait_decision_setup` は adapter の型を generic にして、`TreeWaitAdapter` でも使えるようにした（呼び出し側は
変えていない）。

## 直す前の失敗の出力（提出時の HEAD の production で実行）

計画の check と同じ `cargo nextest run -p task-dispatch --lib -E "test(/<試験名>\$/)"` を 1 つずつ実行した。

- `needed_before_hold_cluster_job_end` → exit 100。`1 test run: 0 passed, 1 failed`。
  `panicked at crates/task-dispatch/src/dispatcher/tests/cluster_job_wait.rs:2155:5: assertion `left == right` failed: a: the job end writes the
  normal resume and then the hold` / `left: [(Blocked, Blocked, "decision")]` / `right: [(Blocked, NeedsContinuation, "cluster_jobs_finished"),
  (NeedsContinuation, Blocked, "decision")]`
- `needed_before_hold_cluster_job_v1_limit` → exit 100。`1 test run: 0 passed, 1 failed`。
  `panicked at crates/task-dispatch/src/dispatcher/tests/cluster_job_wait.rs:2317:5: assertion `left == right` failed: a: the v1 limit keeps its
  own transition even though the decision holds a` / `left: [(Blocked, Blocked, "decision")]` / `right: [(Blocked, Blocked, "cluster_jobs_timed_out")]`

## 直した後の形の確認（一時の変更。戻した）

`Dispatcher::cluster_wait_unit_row` を一時的に次の形にした: 行き先が `needs_continuation` で `job_end_target` が止めると判定したら、通常の
遷移（`blocked → needs_continuation`）の後に `hold::hold_row` の止めの遷移を同じ `work_units_apply` に積む。行き先が `blocked(question)`（v1 の
上限）なら `job_end_target` を呼ばずに理由を保つ。この形で
`cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_cluster_job_/)'` → exit 0（`2 tests run: 2 passed`）。同じ形で
`cluster_wait_decisions_*`・`a_timed_out_wait_*`・`a_leaf_unit_waits_alone_*` を含む 10 本を流すと 9 passed・1 failed で、落ちたのは
`cluster_wait_decisions_job_end_first_holds_the_leaf_until_the_answer` の理由の列の assert（`left: ["dispatch", "cluster_jobs",
"cluster_jobs_finished", "decision"]`、`right: ["dispatch", "cluster_jobs", "decision"]`）だけ。一時の変更は `git checkout` で戻し、production の
差分は 0。

## 提出時の検査（提出時の HEAD で実行）

- 計画の check（2 つの試験を単独で実行し、各 exit が 100）→ 上の「直す前の失敗の出力」のとおり、どちらも exit 100。
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `bash scripts/dev/test-affected.sh` → exit 100（Run #2 で全体を流した。所要 約 14 分）。冒頭の check-health は `verdict=pass`（new 0・
  worsened 0・existing 742）。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
  `4149 tests run: 4147 passed (21 slow), 2 failed, 11 skipped`。落ちた 2 つは `needed_before_hold_cluster_job_v1_limit` と
  `needed_before_hold_cluster_job_end` だけで、直す前に落ちる試験なので期待どおり（unit repro-settle 等と同じ扱い）。他の試験は全て通る。
  Run #1 は `timeout 540` で止めた（exit 124、1389/4149 本で SIGTERM）。

## 引き継ぎ（fold へ）

1. fold は `cluster_wait_decisions_job_end_first_holds_the_leaf_until_the_answer` の理由の列を `["dispatch", "cluster_jobs",
   "cluster_jobs_finished", "decision"]` に直す（6. (a) の形の帰結。上の一時の変更で確かめた）。
2. v1 の上限では `job_end_target` を当てない（理由を保つ）。止めは dispatch gate の回答の再開（`hold::write_transitions` → `judge_hold`）が
   既に当てるので、v1 の試験の 3. 以降は今の code のまま通る。
