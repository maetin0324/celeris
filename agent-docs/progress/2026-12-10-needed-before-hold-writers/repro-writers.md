---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: repro-writers
status: done
completed: 2026-12-10
---
# WU repro-writers: task-dispatch の 4 writer の再現の試験（直す前に落ちる）

task 01M9E8CT4T25MBRKH0XPH7MZWT の段 writers の再現の unit。ADR-0079 付記（2026-12-10）3. の表の 1・2・3・5 の writer について、
他の unit の open の決定に指された unit を writer が書いた直後（tick を挟まない）の状態を見る試験を
`crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_writers.rs` に置いた（`tree_decisions.rs` に mod を足した）。
production のコードは変えていない。基準は `$CELERIS_WU_BASE`。

## 試験（writer の呼び出し元の入口 → 直後の assert）

各試験は、入口を呼んだ直後に store を読み、unit が `blocked(decision)` で、基準の seq より後の遷移が「writer の遷移」と
「止めの遷移（`from` は writer の書いた状態、理由 `decision`）」の 2 つだけであることを assert する（`assert_held_by_the_writer`）。
その後に決定に答え、unit が止めの `from` に戻ることを確かめ（`answer_and_assert_back`）、replay で終える。

| 試験 | writer（付記の表の行） | 入口 | 決定の `needed_before` | writer の遷移 → 止めの `from` |
|---|---|---|---|---|
| `needed_before_hold_reclaimed_run` | 1 `SqliteStore::recover_work_unit` | `Dispatcher::abort_stale_runs`（→ `close_aborted_run` → `reconcile_work_unit_run` → `reconcile_running_work_unit` → `recover_work_unit`） | `y` | `running` → `needs_continuation`（`aborted`）→ `needs_continuation` |
| `needed_before_hold_credential_resume` | 2 `credential_resume::requeue_work_unit` | `CredentialResumer::process`（検証は常に Valid の偽物） | `y` | `blocked` → `ready`（`credential_resumed`）→ `ready` |
| `needed_before_hold_review_repair` | 3 `review_repair_apply` | `Dispatcher::try_review_repair`（`cargo fmt` の不合格の verdict） | `repair-1` | `pending` → `ready`（`review_repair`）→ `ready` |
| `needed_before_hold_integration_repair` | 5 `Dispatcher::add_integration_repair` | `Dispatcher::on_integration_finished`（→ `schedule_integration_check_repair` → `add_integration_repair`） | `stage:s1` | `pending` → `ready`（`integration_repair`）→ `ready` |

- `needed_before_hold_reclaimed_run` は `needed_before_hold.rs` にあった同名の試験（付記 2026-12-09 10.。回収の後に tick を回し、
  dispatch の前の止め直しが止めた後を見ていた）を書き直して移した。旧い試験は `needed_before_hold.rs` から消した（同じ不具合を、
  回収の直後を見る形で検出する）。答えの後の continuation の run・checkpoint・前置きの答え・root の done の assert は旧い試験と同じ。
  lease の外れた run を止める入口は tick の中の `abort_stale_runs` で、in-flight の run を残さずに `reconcile_running_work_unit` を通る。
- 入口はどれも `Dispatcher` の method か `CredentialResumer::process` で、store の writer を直接呼ばない。fix-port・fix-credential・
  fix-repair が writer の本文（と store の引数）を変えても、試験の本文は変えずに通る。
- 共有の helper（`NthRunGate`・`tick_until`・`parallel_tree`・`transitions_after`・`last_seq`・`raise_decision_from`・`adopt_v1` など）は
  `needed_before_hold.rs` で `pub(super)` にして使った（複製しない）。
- doc に守る不変条件と、既存の試験で検出できない理由を書いた（module doc と各試験の doc）。

### replay の既知の差（review・統合の repair）

`needed_before_hold_review_repair`・`needed_before_hold_integration_repair` は `assert_replay_is_clean` でなく、同じ検査に
「work unit の不一致は repair の行の `presence`（replayed `<missing>`、stored `present`）だけ」を許す `assert_replay_is_clean_but_repair`
で終える。replay（`task_ops::replay` の `rebuild_work_units_and_runs`）は計画の版に無い repair の行を作らず、その行の
`WorkUnitTransitioned` を飛ばす。これは基準の commit からの差で、待ちの規則と関係しない（付記 5. で replay は変えない）。
task・計画・決定の replay と、repair 以外の unit の行は一致する。repair の行の止めと解放は試験が DB の行と event で確かめる。

## 直す前の失敗の出力（基準の commit + この WU の試験だけ）

それぞれ単独で `cargo nextest run -p task-dispatch --lib -E "test(/<name>$/)"` → exit 100（試験の失敗。build は通る）。
4 つとも、writer の遷移の後に止めの遷移が無い（待ちのある unit が `ready`・`needs_continuation` で commit される）。

```
FAIL [   0.844s] (1/1) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold_writers::needed_before_hold_reclaimed_run
panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_writers.rs:56:5:
assertion `left == right` failed: y: the writer's transition is followed by the hold in the same write (no tick in between): [(Running, NeedsContinuation, "aborted")]
left: [(Running, NeedsContinuation, "aborted")]
right: [(Running, NeedsContinuation, "aborted"), (NeedsContinuation, Blocked, "decision")]
Summary [   0.856s] 1 test run: 0 passed, 1 failed, 2089 skipped

FAIL [   0.277s] (1/1) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold_writers::needed_before_hold_credential_resume
panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_writers.rs:56:5:
assertion `left == right` failed: y: the writer's transition is followed by the hold in the same write (no tick in between): [(Blocked, Ready, "credential_resumed")]
left: [(Blocked, Ready, "credential_resumed")]
right: [(Blocked, Ready, "credential_resumed"), (Ready, Blocked, "decision")]
Summary [   0.289s] 1 test run: 0 passed, 1 failed, 2089 skipped

FAIL [   0.275s] (1/1) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold_writers::needed_before_hold_review_repair
panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_writers.rs:56:5:
assertion `left == right` failed: repair-1: the writer's transition is followed by the hold in the same write (no tick in between): [(Pending, Ready, "review_repair")]
left: [(Pending, Ready, "review_repair")]
right: [(Pending, Ready, "review_repair"), (Ready, Blocked, "decision")]
Summary [   0.286s] 1 test run: 0 passed, 1 failed, 2089 skipped

FAIL [   0.276s] (1/1) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold_writers::needed_before_hold_integration_repair
panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_writers.rs:56:5:
assertion `left == right` failed: repair-s1-1: the writer's transition is followed by the hold in the same write (no tick in between): [(Pending, Ready, "integration_repair")]
left: [(Pending, Ready, "integration_repair")]
right: [(Pending, Ready, "integration_repair"), (Ready, Blocked, "decision")]
Summary [   0.287s] 1 test run: 0 passed, 1 failed, 2089 skipped
```

### 直した後の形の事前確認（commit していない）

試験の後半（答えで `from` に戻る、replay）が直した後に通ることを、`assert_held_by_the_writer` の先頭に一時的に
`task_ops::decision::hold::rehold_ready(store.as_ref(), root_id)` を 1 行足して確かめた（writer の遷移の直後に止めの遷移を積む形を
別の書き込みで真似る）。`cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_(reclaimed_run|credential_resume|review_repair|integration_repair)$/)'`
→ exit 0、4 passed。その 1 行は消した（commit した試験には無い）。

## 検査（提出時の HEAD で実行）

基準は `$CELERIS_WU_BASE`。提出時の HEAD は件名「repro-writers: 4 writer の直後を見る needed_before_hold_ の再現の試験（直す前に落ちる）」の commit。

- WU の check 1: 4 つの試験をそれぞれ単独で `cargo nextest run -p task-dispatch --lib -E "test(/<name>$/)"` → 4 つとも exit 100。
- WU の check 2: `cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_/) - test(/needed_before_hold_(reclaimed_run|credential_resume|review_repair|integration_repair)$/)'`
  → exit 0（23 tests run: 23 passed）。`cargo fmt --all -- --check` → exit 0。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → 変えた path は `crates/task-dispatch/src/dispatcher/tests/tree_decisions.rs`・
  `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs`・
  `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_writers.rs` とこの file。production の差分は無い。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `bash scripts/dev/test-affected.sh` → exit 100（対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。4128 tests run:
  4124 passed、4 failed、11 skipped）。落ちたのはこの WU の 4 つの再現の試験だけ（直す前に落ちる設計どおり。同じ段の fix-port・
  fix-credential・fix-repair が直し、段の統合 integrate-writers で通る）。`repo-health: verdict=pass exit=0`（new 0、worsened 0）。

## 未解決・引き継ぎ

- fix-port・fix-credential・fix-repair: この 4 つの試験を本文を変えずに通す。止めの遷移は writer の遷移の直後に同じ書き込みで積む
  （間に他の unit の遷移があっても、試験は unit ごとの遷移だけを見る）。
- 配送の repair（付記の表の 4、`delivery_repair_apply`）と credential の再開の競合は repro-delivery が扱う（この WU の範囲外）。
- remove-rehold: `needed_before_hold.rs` の `worker_decision_holds_y` は `hold::rehold_ready` を呼ぶ（この WU は触れていない）。
- replay が daemon の足した repair の行を作らない差は、この task の範囲外（付記 5. で replay は変えない）。直すなら別の task。
