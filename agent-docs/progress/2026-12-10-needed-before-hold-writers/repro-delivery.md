---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: repro-delivery
status: done
completed: 2026-12-10
---
# WU repro-delivery: 配送の repair の行と credential の再開の競合の再現の試験（直す前に落ちる）

task 01M9E8CT4T25MBRKH0XPH7MZWT の段 writers の再現の unit。ADR-0079 付記（2026-12-10）3. の表の 4（`delivery_repair_apply`）と、
表の 2（`credential_resume::requeue_work_unit`）の読みと書き込みの間の競合について、直す前に落ちる決定的な試験を 2 つ置いた。
production の差分は `crates/task-dispatch/src/credential_resume.rs` の `#[cfg(test)]` の hook だけ。基準は `$CELERIS_WU_BASE`。

## 試験

| 試験 | writer（付記の表の行） | 入口 | 決定の `needed_before` | 直後に見る形 |
|---|---|---|---|---|
| `needed_before_hold_delivery_repair`（`crates/celeris/src/delivery/tests.rs`） | 4 `delivery_repair_apply` | `advance`（`delivery::tick` の本体。`make_repair` の呼び出し元。`delivery_repair_apply` を直接呼ばない） | `repair-1` | 計画の版 v1（出どころ repair、unit main・repair-1）→ `repair-1 ready → blocked (decision)` |
| `needed_before_hold_race_credential_resume`（`crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_race.rs`。`tree_decisions.rs` に mod） | 2 `credential_resume::requeue_work_unit` の競合 | `CredentialResumer::process`（検証は常に Valid の偽物） | `y` | `y blocked → ready (credential_resumed)` → `y ready → blocked (decision)` |

- `needed_before_hold_delivery_repair`: 計画を持たない task（`stored_delivery`）の配送が `cargo-fmt-check` の不合格で `blocked`。
  決定 w（origin worker、`needed_before: ["repair-1"]`）を event で記録してから `advance` を呼ぶ。`repair_unit_rows` は計画を持たない
  task では main（done）と repair-1（ready）の版 v1 を書き、repair-1 の遷移の event は無い。直後に、その版の後に止めの遷移
  （`from` は `ready`、理由 `decision`）があり、repair-1 が `blocked(decision)` であることを見る。w に答えると repair-1 は `ready` に
  戻る（`decision_answered`）。計画を持つ task の形（`pending` → `ready` の遷移の後の止め）は repro-writers の
  `needed_before_hold_review_repair` が同じ `repair_unit_rows` で見るので、ここは計画を持たない分岐を見る。
- `needed_before_hold_race_credential_resume`: 人の計画 v1（段 s1 に leaf x・y）を採用した root で、y が credential の登録を待つ
  （`enter_credential_wait`）。`requeue_work_unit` の hook（`BEFORE_REQUEUE_WRITE`。unit を読んだ後・書き込みの transaction の前に
  1 回だけ呼ぶ）の中で、x の決定 w（origin worker、`needed_before: ["y"]`）を commit する。別の thread（API・tick）が読みと書きの間に
  決定を出す競合を、1 thread で sleep・壁時計に頼らずに作る。試験は hook が走ったこと（w がある）を確かめ、再開の直後に y が
  `blocked(decision)` であることを見る。w に答えると y は `ready` に戻り、`assert_replay_is_clean` で終える。
- doc（各試験の doc と race の module doc）に、守る不変条件と既存の試験で検出できない理由を書いた。
  - 配送: 既存の配送の repair の試験は決定の無い task で走る。task-dispatch の `needed_before_hold_*` は `delivery::tick`
    （`Dispatcher::tick` の外）の writer を通らない。dispatch の前の止め直しは次の dispatch の前に止めるので、tick を回す試験では
    commit の直後の `ready` を検出できない。
  - credential: repro-writers の `needed_before_hold_credential_resume` は決定を `process` の前に commit するので、writer が決定を
    transaction の外で読んでから書く形（読みと書きの間に出た決定を見落とす形）でも通る。

### hook（production の差分）

`crates/task-dispatch/src/credential_resume.rs`: `requeue_work_unit` の `store.work_unit_transition` の直前に
`#[cfg(test)] if let Some(hook) = BEFORE_REQUEUE_WRITE.with(|h| h.borrow_mut().take()) { hook(); }` と、`#[cfg(test)] thread_local!` の
`pub(crate) static BEFORE_REQUEUE_WRITE: RefCell<Option<Box<dyn FnOnce()>>>`（`store/project_retention.rs` の `FAIL_AFTER_ARCHIVE` と
同じ形）。release build には入らない。hook は store の lock を持たずに呼ぶので、中で store に書ける。

### replay の既知の差（配送の repair）

`needed_before_hold_delivery_repair` は `assert_replay_is_clean_but_implicit_main` で終える。task・計画・決定の replay と、repair-1 を
含む unit の行は DB と一致し、不一致は暗黙の unit main の `status`（replayed `ready`、stored `done`）だけ。`repair_unit_rows` は main を
遷移の event 無しで `done` の行として書き、replay は計画の版の unit を `ready` から組む。この差は基準の commit から決定の有無によらず
出る（決定の無い既存の試験 `technical_failure_is_repaired_once_with_no_cos_review_or_message` の後に同じ検査を一時的に足して、同じ
1 件の不一致を確かめた。commit していない）。待ちの規則と関係しない（付記 5. で replay は変えない）。repair-1 の止めと解放の遷移は
replay でも DB と同じ状態になる。

## 直す前の失敗の出力（提出時の HEAD で実行）

それぞれ単独で実行して exit 100（試験の失敗。build は通る）。

`cargo nextest run -p celeris -E 'test(/needed_before_hold_delivery_repair$/)'` → exit 100

```
FAIL [   0.275s] (1/1) celeris delivery::tests::needed_before_hold_delivery_repair
panicked at crates/celeris/src/delivery/tests.rs:2148:5:
assertion `left == right` failed: repair-1: the delivery repair writes it ready (the plan of main and repair-1) and the hold follows in the same write (no tick in between)
  left: ["planned v1 Repair [\"main\", \"repair-1\"]"]
 right: ["planned v1 Repair [\"main\", \"repair-1\"]", "repair-1 Ready -> Blocked (decision)"]
Summary [   0.280s] 1 test run: 0 passed, 1 failed, 781 skipped
```

`cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_race_credential_resume$/)'` → exit 100

```
FAIL [   0.281s] (1/1) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold_race::needed_before_hold_race_credential_resume
panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_race.rs:128:5:
assertion `left == right` failed: y: the decision committed between the requeue's read and its write holds y in the same write: [(Blocked, Ready, "credential_resumed")]
  left: [(Blocked, Ready, "credential_resumed")]
 right: [(Blocked, Ready, "credential_resumed"), (Ready, Blocked, "decision")]
Summary [   0.292s] 1 test run: 0 passed, 1 failed, 2090 skipped
```

### 直した後の形の事前確認（commit していない）

試験の後半（答えで `ready` に戻る、replay）が直した後に通ることを、writer の入口の直後に
`task_ops::decision::hold::rehold_ready(<store>, <task>)` を一時的に 1 行足して確かめた（writer の遷移の直後に止めの遷移を積む形を
別の書き込みで真似る）。2 つとも単独で exit 0（1 passed）。その行は消した（commit した試験には無い）。

## 検査（提出時の HEAD で実行）

基準は `$CELERIS_WU_BASE`。提出時の HEAD は件名「repro-delivery: 配送の repair と credential の再開の競合の needed_before_hold_ 再現の
試験（直す前に落ちる）」の commit（この後の commit はこの file だけ）。

- WU の受け入れ 0: 上の 2 つの単独の実行 → 2 つとも exit 100。
- WU の受け入れ 1: `git diff $CELERIS_WU_BASE -- crates/ ':!*tests*'` の production の差分は `credential_resume.rs` の `#[cfg(test)]` の
  hook（`requeue_work_unit` の中の hook の呼び出しと、`#[cfg(test)] thread_local!` の `BEFORE_REQUEUE_WRITE` の宣言）だけ。他の変更は試験の file（`delivery/tests.rs`・
  `tests/tree_decisions.rs`・`tests/tree_decisions/needed_before_hold_race.rs`）。
- WU の受け入れ 2:
  - `cargo nextest run -p celeris -E 'test(/delivery::/) - test(/needed_before_hold_delivery_repair$/)'` → exit 0（47 tests run: 47 passed）。
  - `cargo nextest run -p task-dispatch -E '(test(/credential/) - test(/needed_before_hold_(race_)?credential_resume$/)) + (test(/needed_before_hold_/) - test(/needed_before_hold_(reclaimed_run|credential_resume|review_repair|integration_repair|race_credential_resume)$/))'`
    → exit 0（66 tests run: 66 passed。credential の試験と、直す前に落ちる 5 つを除いた `needed_before_hold_` の試験）。
- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- `bash scripts/dev/test-affected.sh` → exit 100（対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。4130 tests run:
  4124 passed、6 failed、11 skipped）。落ちたのは repro-writers の 4 つ（`needed_before_hold_reclaimed_run`・`_credential_resume`・
  `_review_repair`・`_integration_repair`）とこの WU の 2 つだけ（直す前に落ちる設計どおり。同じ段の fix-port・fix-credential・
  fix-repair が直し、段の統合 integrate-writers で通る）。`repo-health: verdict=pass exit=0`（new 0、worsened 0）。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → 変えた path は `crates/celeris/src/delivery/tests.rs`・
  `crates/task-dispatch/src/credential_resume.rs`・`crates/task-dispatch/src/dispatcher/tests/tree_decisions.rs`・
  `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_race.rs` とこの file。

## 未解決・引き継ぎ

- fix-credential: `needed_before_hold_race_credential_resume` を本文を変えずに通す。hook `BEFORE_REQUEUE_WRITE` は、
  `requeue_work_unit` が transaction の外で読む最後の読みの後・書き込みの transaction（口つきの writer）の前に残す（transaction の
  中で呼ぶと、hook の書き込みが `SqliteStore::lock` を待って止まる）。判定に使う決定の行・events・unit の行を transaction の中で読めば、
  hook が commit した決定を見て止める。
- fix-repair: `needed_before_hold_delivery_repair` を本文を変えずに通す。計画を持たない task の分岐（`repair_unit_rows` が版と行を
  作る形。repair-1 の遷移の event が無い）でも、版の後に止めの遷移（`from` は `ready`）を同じ書き込みで積む。
- replay が暗黙の unit main を `ready` で組む差（上の「replay の既知の差」）と、計画を持つ task の repair の行を作らない差
  （repro-writers）は、この task の範囲外（付記 5. で replay は変えない）。直すなら別の task。
