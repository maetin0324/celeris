---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: repro-settle
status: done
completed: 2026-12-11
---
# WU repro-settle: run の終わりと子の done の写しの競合の再現の試験（直す前に落ちる）

task 01M9E8CT4T25MBRKH0XPH7MZWT の段 settle の再現の unit。ADR-0079 付記（2026-12-10）3. の表の 13（子の done の写し）・14（run の
終わり）の、止めの判定の読みと書き込みの間の競合について、試験を 6 つ置いた（実 LLM・sleep・壁時計なし。順は試験専用の hook で
決める）。基準は `$CELERIS_WU_BASE`。

## 結論

- (1)(2)(3)(5)(6) は基準の commit（この WU の HEAD の production）で単独で exit 100。(4) は通る（競合の無い形）。
- attempt 1 の提出では (2) が exit 0 で、計画の check（5 つの試験が単独で exit 100）が落ちた。原因は試験の道具 `commit_decision` が
  `write_raised` に raiser `None` を渡していたこと（`hold::raised_holds` は raiser が無いと atomic の run の決定とみなし、unit を止めない）。
  決定 w は b を止めず、run の終わりの `held_rows`（決定の読みは hook の後）が w を見て b を 1 回だけ止めていた。attempt 1 の記録にあった
  「a の done の run の終わりは b の昇格を書かない」は誤りだった（run の終わりは b を `pending` → `blocked(decision)`、`run_id: None` で
  書いていた。events を出して確かめた）。attempt 2 で `commit_decision` を、API の採用・replan と同じく決定と指した `pending` の unit の
  止めを 1 つの transaction で書く形（leaf でない raiser `API_RAISER`）に直した。詳しくは下の「(2) が落ちる形」。

## production の差分（試験の build だけの hook）

| file | 差分 | 本番の build への影響 |
|---|---|---|
| `crates/task-dispatch/src/dispatcher/worker_finish.rs` | `use task_ops::decision::hold::{HOLD_REASON, held_rows, is_held, write_raised};` を `use task_ops::decision::hold::*;` にした。`#[cfg(test)]` の `KeyedHook`・`AFTER_RUN_END_HOLD_READ`・`run_keyed_hook`・`fn is_held`（hook つき）を足した | 呼ぶ関数は同じ（glob の `task_ops::decision::hold::is_held`）。`finish_worker_result_with` の本文は 1 行も変えていない |
| `crates/task-dispatch/src/dispatcher/tree_units.rs` | `use task_ops::decision::hold::is_held;` を `use task_ops::decision::hold::*;` にした。`#[cfg(test)]` の `AFTER_CHILD_DONE_HOLD_READ`・`fn is_held`（hook つき）を足した | 同上。`reconcile_tree_units` の本文は変えていない |

hook の位置: 試験の build では、`#[cfg(test)]` の `fn is_held` が glob の import を隠す（Rust では、同じ module の item は glob の
import より優先される）。そのため hook は、`finish_worker_result_with` の今の `is_held` の読み（`settled.may_hold_at_end() && is_held(..)`）
の直後に 1 か所だけ走る。`integration_repair_exhaustion`・`replan_exhausted_ask`・`commit_work_unit`・run の終わりの書き込みより前で、
`reconcile_tree_units` でも子の done の写しの判定（`is_held`）の直後、写し・`commit_child_branch`・書き込みより前に走る。hook には
unit の key を置き、key が一致した読みでだけ 1 回走る。

関数の本文に `#[cfg(test)]` の文を足さなかった理由: `finish_worker_result_with`（約 700 行）と `reconcile_tree_units`（257 行）は、
repo health の `size.responsibility-growth` の関数の行の閾値（200）を既に超えている。この検査は関数の行を `#[cfg(test)]` の文も含めて
数えるので、1 行足すだけで worsened になる（unit repro-race の `AFTER_WORKER_DECISIONS_READ` の注釈と同じ制約）。glob にした import の
行は module の行の数（`use` を除く）にも入らない。

tree_units.rs の試験の build の `is_held` は、`task_ops::decision::hold::is_held` の本体と同じ `held_unit_ids` を glob から呼ぶ。
`task_ops::decision::hold::is_held` を path で呼ぶと、試験の build で glob の import が使われず、unused_imports の警告が出るため。

試験側の小さな変更: `needed_before_hold.rs` の `child_running`、`target_sync.rs` の `exhausted_fixture` を `pub(super)` にした（再利用のため）。
`tree_decisions.rs` に `mod needed_before_hold_settle_race;` を足した。

## 試験（`crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_settle_race.rs`）

決定の commit は `commit_decision`（`task_ops::decision::hold::write_raised` に leaf でない raiser `API_RAISER`〈空の key。どの unit とも
一致しない〉を渡す）で行う。決定の行と、それが指す `pending`・`ready`・`needs_continuation` の unit の止めを 1 つの transaction で書く。
API の採用・replan（付記 3. の表の 16）は決定と同じ transaction で指した unit を止める。その効果を、計画の版と行の置き換え（`superseded`・
持ち越し）を伴わずに作る（採用・replan そのものを hook で呼ぶと、古い行の書き戻しの差が混ざる。unit repro-tick と同じ判断）。raiser を
`None` にすると atomic の run の決定とみなされ、unit を止めない。hook は dispatcher を借りている間に呼ばれるので、dispatcher の入口は
呼べない。

| 試験 | 競合 | hook | 直す前の結果 |
|---|---|---|---|
| (1) `needed_before_hold_race_run_end_continuation` | x の run が yield（`needs_continuation`）で終わる。読みの後に x を指す w | `AFTER_RUN_END_HOLD_READ`（key x） | exit 100。x は `needs_continuation`（止まらない） |
| (2) `needed_before_hold_race_run_end_promotion` | a の run が done、依存する b（`pending`）を上げる。読みの後に b を指す w（決定の書き込みが b を止める） | 同（key a） | exit 100。b に `pending` → `blocked` の遷移が 2 つ（w の止めの後に、run の終わりが古い行 `pending` から書き戻す） |
| (3) `needed_before_hold_race_run_end_done` | v2 の WU x（作業ツリーに未 commit の `draft.txt`）の run が done。読みの後に x を指す w | 同（key x） | exit 100。x は `done`（`WorkUnitCommitted` が書かれる） |
| (4) `needed_before_hold_run_end_done_held` | (3) と同じ unit で、w を run の終わりの前に commit | なし | exit 0（直す前も後も通る） |
| (5) `needed_before_hold_race_child_done` | kind task の unit t の子が done。照合の読みの後に t を指す w | `AFTER_CHILD_DONE_HOLD_READ`（key t） | exit 100。t は `done` |
| (6) `needed_before_hold_race_run_end_repair_untrusted` | 統合の repair の WU（integration-repair-1）の run が、信用できない結果（task の branch を `reset --hard HEAD~1`）で done。読みの後にその WU を指す w | `AFTER_RUN_END_HOLD_READ`（key integration-repair-1） | exit 100。WU は `done`、`IntegrationRepairExhausted { reason: ResultUntrusted, rollback_to_sha: Some(before), fallback: true }` が書かれ、task の worktree は before に巻き戻る |

各試験の assert（直した後に通る形）:
- (1) 直後に x が `blocked(decision)`。`before` より後の x の遷移が `running → needs_continuation`・`needs_continuation → blocked`（理由
  `decision`）。答えると `needs_continuation` に戻る。`assert_replay_is_clean`。
- (2) 直後に b が `blocked(decision)`。b の遷移は `pending → blocked`（`decision`）の 1 つだけ。答えると b が走り done。`assert_replay_is_clean`。
- (3)(4) 直後に x が `blocked(decision)`。`head_commit` は run の前と同じ、x の `WorkUnitCommitted` が無い、WU の branch の HEAD が run の前と
  同じ、`git status --porcelain` が `?? draft.txt`。答えると x が走り直して done、そこで `WorkUnitCommitted`。`assert_replay_is_clean`。
- (5) 直後に t が `blocked(decision)`。t の遷移は `running → blocked`（`decision`）だけ。t の `WorkUnitCommitted` が無く、z は `pending`。
  答えると t は次の照合で done。`assert_replay_is_clean`。
- (6) 直後に WU が `blocked(decision)`。`IntegrationRepairExhausted` が無い。task の worktree の HEAD と `git status --porcelain` が run の前と
  同じ。replay は `assert_repair_replays`（決定の replay の不一致 0、repair の行の `status`・`blocked_reason` の不一致 0）。この fixture
  （`exhausted_fixture`）は決定を出さなくても work unit の replay に `("integration-repair-1","seq","0","1")`・`("main","seq","1","0")`・
  `("main","status","ready","done")` の不一致が出る（決定の無い形を一時の試験で走らせて確かめ、その試験は消した）。待ちの規則とは
  関係しないので、その欄は見ない。

直した後の形の確認: (1)(2)(5) は、決定を読みの前に commit する形（`race = false`）を一時の試験で走らせ、全 assert（答えと replay を含む）が
今の code で通ることを確かめた（attempt 2 の `commit_decision` で 3 tests run: 3 passed。その一時の試験は消した）。(3) の直した後の形は
(4) が同じ assert で通る。

### 守る不変条件

run の終わりと子の done の写しは、止めの判定を書き込みの transaction の中で読む。読みと書きの間に、unit を `needed_before` で指す決定が
commit されても、書き込みの直後に unit は `blocked(decision)` で、止めた unit の副作用（WU の commit、統合の repair の打ち切りと git の
巻き戻し、子の done の写しと commit）を起こさない。答えると止めの前の状態に戻り、replay は DB と同じ状態を出す。

### 既存の試験で検出できない理由

`needed_before_hold.rs` の `_running_unit`・`_needs_continuation`・`_dependency_ready`・`_child_unit` と、`target_sync.rs` の
`integration_repair_exhausted_*` は、決定を run の終わり・子の done の写しの読みの前に commit する（または決定が無い）。判定を書き込みの
transaction の外で読む形でも通る。ここでは hook の中で決定を commit して、読みと書きの間に入る競合を 1 thread で決定的に作る。

### (2) が落ちる形

run の終わりは、依存の昇格の行（`decision.newly_ready`）を、a の止めの判定（hook）より前に読んだ節点の行（`units`）から組む。
`held_rows` の決定の読みは hook の後なので、w が b を止めない形（attempt 1 の `commit_decision`、`raise_decision_from`）では、run の終わりが
w を見て b を `pending` → `blocked(decision)` で 1 回だけ書き、直す前でも通る（attempt 1 で exit 0）。API の採用・replan のように w が
同じ transaction で b を止めると、run の終わりは既に `blocked(decision)` の b に、古い行（`pending`）から `pending` → `blocked` の遷移と
行をもう一度書く（`from` が DB の状態と違う、外で読んだ行の書き戻し。付記 2026-12-10 1. の「外で読んだ行は書く行の元にしない」に反する）。
直した後（fix-settle）は、run の終わりが transaction の中で読んだ b（`blocked(decision)`）を上げないので、b の遷移は w の止め 1 つになる。

## 直す前の失敗の出力（提出時の HEAD の production で実行）

計画の check と同じ `cargo nextest run -p task-dispatch --lib -E "test(/<試験名>\$/)"` を 1 つずつ実行した。

- (1) `needed_before_hold_race_run_end_continuation` → exit 100。`panicked at …needed_before_hold_settle_race.rs:231:5: x: the decision committed
  between the run end's hold read and its write holds x in the run end's write: WorkUnitRow { … key: "x", … status: NeedsContinuation,
  blocked_reason: None, … continuations: 1 …`
- (2) `needed_before_hold_race_run_end_promotion` → exit 100。`panicked at …:306:5: assertion `left == right` failed: b: a's run end, written
  after w held b, does not write b again from the row it read before w (pending): [(Pending, Blocked, "decision"), (Pending, Blocked, "decision")]`
- (3) `needed_before_hold_race_run_end_done` → exit 100。`panicked at …:354:5: x is held right after its run end: WorkUnitRow { … key: "x", …
  status: Done, blocked_reason: None …`（`WorkUnitCommitted` が書かれる）
- (4) `needed_before_hold_run_end_done_held` → exit 0（`1 test run: 1 passed`）
- (5) `needed_before_hold_race_child_done` → exit 100。`panicked at …:426:5: t: the decision committed between the child done's hold read and
  its write holds t instead of mirroring done: WorkUnitRow { … key: "t", … kind: Task, status: Done …`
- (6) `needed_before_hold_race_run_end_repair_untrusted` → exit 100。`panicked at …:475:5: the repair is held right after its run end:
  WorkUnitRow { … key: "integration-repair-1", … status: Done … } exhausted [(15, IntegrationRepairExhausted { … reason: ResultUntrusted,
  rollback_to_sha: Some("<before>"), fallback: true })]`

## 提出時の検査（提出時の HEAD で実行）

- 計画の check（5 つの試験を単独で実行し、各 exit が 100 であることを確かめる）→ exit 0。(1)(2)(3)(5)(6) は各 exit 100、(4) は exit 0。
- 既存の試験: `cargo nextest run -p task-dispatch --lib --no-fail-fast -E '(test(/needed_before_hold/)) | test(/target_sync::integration_repair_exhausted/) | test(/tree::/) | test(/tree_decisions::/)'`
  → 87 tests run: 82 passed, 5 failed。落ちた 5 つは (1)(2)(3)(5)(6) だけ（直す前に落ちる試験）。(4) と既存の試験は全て通る。
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（`verdict=pass`、new 0・worsened 0・existing 742）。
- `bash scripts/dev/test-affected.sh` → exit 100（対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
  `4141 tests run: 4136 passed (26 slow), 5 failed, 11 skipped`）。落ちた 5 つは (1)(2)(3)(5)(6) だけで、直す前に落ちる試験なので
  期待どおり（unit repro-tick と同じ）。他の試験は全て通る。

## 引き継ぎ・提案

1. fix-settle・fix-child は、`is_held` の呼び出しを transaction の中の判定に替えるとき、試験の build の hook（glob を隠す `fn is_held`）を
   新しい判定の口の読みの直後に移す。hook の key・`KeyedHook`・`run_keyed_hook` はそのまま使える。
2. fix-settle は、依存の昇格の行（`newly_ready`）も transaction の中で読んだ行から組む（`pending` でない b を上げない）。外で組んだ行を
   `judge_promotion` に通すだけでは (2) は通らない（既に止まった b を古い行から書き戻す）。
3. (6) の replay は fixture の基準の不一致があるので、`assert_repair_replays` で止めの欄だけを見ている。fixture の不一致
   （`seq`・統合の行 `main` の `status`）は待ちの規則と関係しないが、原因は調べていない（未確認）。
