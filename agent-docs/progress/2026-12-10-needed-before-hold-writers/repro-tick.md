---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: repro-tick
status: done
completed: 2026-12-10
---
# WU repro-tick: tick の昇格と回答の再開の競合の再現の試験（直す前に落ちる）

task 01M9E8CT4T25MBRKH0XPH7MZWT の段 race の再現の unit。ADR-0079 付記（2026-12-10）3. の表の 7（dispatch gate の
`promote_newly_ready`）と 9（質問等への回答の再開 `resume_after_answer` → `hold::after_answer`）の、読みと書き込みの間の競合について、
直す前に落ちる決定的な試験を 2 つ置いた。production の差分は `crates/task-dispatch/src/dispatcher/work_units.rs` の `#[cfg(test)]` の
hook だけ。基準は `$CELERIS_WU_BASE`。

## 試験

`crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_tick_race.rs`（`tree_decisions.rs` に mod）。

| 試験 | writer（付記の表の行） | 入口 | hook の時点の y | 直後に見る形 |
|---|---|---|---|---|
| `needed_before_hold_race_promote` | 7 `promote_newly_ready` | `Dispatcher::wu_dispatch_gate`（人の continue の後の最初の dispatch gate） | `pending` | `y pending → ready (dependency_ready)` → `y ready → blocked (decision)` |
| `needed_before_hold_race_after_answer` | 9 `resume_after_answer` → `hold::after_answer` | `Dispatcher::wu_dispatch_gate`（人が質問に答えた後の dispatch gate） | `blocked(question)` | `y blocked → ready (answer)` → `y ready → blocked (decision)` |

- `needed_before_hold_race_promote`: 人の計画 v1（段 s1〈人の途中確認〉に leaf x、段 s2 に leaf y）を採用した root。x が done になり、
  y は `pending` のまま人の continue を待つ。人が continue（`task_ops::phase_gate::phase_gate`）した後、continue 自体は y を上げない
  ことを確かめてから dispatch gate を呼ぶ。`promote_newly_ready` が昇格の行と判定（`hold::promotions`）を読んだ後・書く前の hook
  （`BEFORE_PROMOTE_WRITE`）の中で、y を指す決定 w（origin worker、`needed_before: ["y"]`）を commit する。
- `needed_before_hold_race_after_answer`: 段 s1 に leaf x と y（x に依存）。y の run が質問で終わり、y は `blocked(question)`、root は
  `blocked`。人が質問に答える（`task_ops::gate::answer`。root は `ready`、直前の遷移の理由 `answer`）。dispatch gate の回答の再開が
  `hold::after_answer` で判定を読んだ後・書く前の hook（`BEFORE_ANSWER_RESUME_WRITE`）の中で w を commit する。
- 2 つとも、hook が走ったこと（hook の中で y がまだ書かれていない状態であることも確かめる）と w があることを確かめ、writer の直後に
  y が `blocked(decision)` で、writer の遷移の後に止めの遷移（`from` は `ready`、理由 `decision`）が積まれ、gate が y の run を
  返していないことを見る。w に答えると y は `ready`（止めの遷移の `from`）に戻り（`decision_answered`）、`assert_replay_is_clean` で終える。
- 使った入口と理由（module doc に書いた）:
  - writer の入口は `Dispatcher::wu_dispatch_gate`。tick が `ready` の task ごとに呼ぶ dispatch gate（`dispatch_run.rs`）で、昇格と
    回答の再開を本番と同じ順で通り、run を起こす前に返る。writer の commit の直後の状態を、run・時刻を挟まずに見られる。
  - 決定の commit は `raise_decision_from`（`Event::DecisionRequested` を 1 回の `append_event` で書く。y の行には触れない。
    `needed_before_hold_race.rs` の credential の競合と同じ入口）。表の 7・9 と交わるのは API の経路だけで、tick の (W)
    （`worker_decisions`）は同じ thread で順に走るので読みと書きの間に入らない。hook は dispatcher を借りている間に呼ばれるので、
    dispatcher の入口はそもそも呼べない。(P) の採用・replan を hook の中で呼ぶと、版と unit の行の置き換えも入り、決定の見落とし
    以外の差（古い行の書き戻し）が混ざる。決定を出す側の止めは unit repro-race の範囲。
- 守る不変条件と、既存の試験で検出できない理由も module doc に書いた。`needed_before_hold.rs` の `_stage_continue`・
  `_dependency_ready`（昇格）と `_question_answer`・`_limit_answer`（回答の再開）は、決定を writer の読みの前に commit する。writer が
  決定を transaction の外で読んでから書く形（読みと書きの間に出た決定を見落とす形）でも、それらの試験は通る。

### hook（production の差分）

`crates/task-dispatch/src/dispatcher/work_units.rs`:
- `#[cfg(test)] thread_local!` の `pub(crate) static BEFORE_PROMOTE_WRITE`・`BEFORE_ANSWER_RESUME_WRITE`
  （`RefCell<Option<Box<dyn FnOnce()>>>`。`credential_resume.rs` の `BEFORE_REQUEUE_WRITE` と同じ形）と、入っている処理を取り出して
  1 回だけ呼ぶ `#[cfg(test)] fn run_write_hook`。
- `promote_newly_ready`: `hold::promotions` の後・`work_unit_transition` の前に `#[cfg(test)] if promoted { run_write_hook(&BEFORE_PROMOTE_WRITE); }`
  （書く行があるときだけ）。
- `wu_dispatch_gate` の回答の再開: `hold::after_answer` の後・`work_unit_transition_with_events` の前に
  `#[cfg(test)] run_write_hook(&BEFORE_ANSWER_RESUME_WRITE);`。
- release build には入らない。hook は store の lock を持たずに呼ぶので、中で store に書ける。source-size の数え方
  （`#[cfg(test)]` の範囲を除く）で file の本体の行は増えない。

## 直す前の失敗の出力（提出時の HEAD で実行）

それぞれ単独で実行して exit 100（試験の失敗。build は通る）。

`cargo nextest run -p task-dispatch --no-fail-fast -E 'test(/::needed_before_hold_race_promote$/)'` → exit 100

```
FAIL [   0.393s] (1/1) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold_tick_race::needed_before_hold_race_promote
panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_tick_race.rs:96:5:
assertion `left == right` failed: y: the decision committed between the writer's read and its write holds y in the same write: [(Pending, Ready, "dependency_ready")]
  left: [(Pending, Ready, "dependency_ready")]
 right: [(Pending, Ready, "dependency_ready"), (Ready, Blocked, "decision")]
Summary [   0.405s] 1 test run: 0 passed, 1 failed, 2099 skipped
```

`cargo nextest run -p task-dispatch --no-fail-fast -E 'test(/::needed_before_hold_race_after_answer$/)'` → exit 100

```
FAIL [   0.449s] (1/1) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold_tick_race::needed_before_hold_race_after_answer
panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_tick_race.rs:96:5:
assertion `left == right` failed: y: the decision committed between the writer's read and its write holds y in the same write: [(Blocked, Ready, "answer")]
  left: [(Blocked, Ready, "answer")]
 right: [(Blocked, Ready, "answer"), (Ready, Blocked, "decision")]
Summary [   0.461s] 1 test run: 0 passed, 1 failed, 2099 skipped
```

### 直した後の形の事前確認（commit していない）

試験の後半（答えで `ready` に戻る、replay）が付記の口の形で直した後に通ることを、一時的な変更で確かめた。`promote_newly_ready` の
書き込みを `hold::dependency_promotions` の行で `write_tx` → `work_units_apply_judged_tx(.., &hold::judge_hold)` に、回答の再開の
書き込みを回答の遷移だけを積んだ同じ judged の書き込みに替えた（判定を書き込みの transaction の中で読む形）。
`cargo nextest run -p task-dispatch --no-fail-fast -E 'test(/needed_before_hold_/)'` → exit 0（30 tests run: 30 passed。この 2 つを含む）。
その変更は戻した（commit した production の差分は hook だけ）。

## 検査（提出時の HEAD で実行）

基準は `$CELERIS_WU_BASE`。commit は「repro-tick: tick の昇格と回答の再開の競合の needed_before_hold_ 再現の試験（直す前に落ちる）」、
「repro-tick: hook の行を cfg(test) の helper に寄せ、file の本体の行を増やさない」、この file の commit。

- WU の受け入れ 0: 上の 2 つの単独の実行 → 2 つとも exit 100。
- WU の受け入れ 1: `git diff $CELERIS_WU_BASE -- crates/ ':!*tests*'` の production の差分は `work_units.rs` の `#[cfg(test)]` の hook
  （上の 3 か所）だけ。他の変更は試験の file（`tests/tree_decisions.rs`・`tests/tree_decisions/needed_before_hold_tick_race.rs`）とこの file。
- WU の受け入れ 2: `cargo nextest run -p task-dispatch --no-fail-fast --status-level pass -E 'test(/needed_before_hold_/) - test(/::needed_before_hold_race_(promote|after_answer)$/)'`
  → exit 0（28 tests run: 28 passed）。
- WU の受け入れ 3: この file の「直す前の失敗の出力」。
- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- `bash scripts/dev/test-affected.sh` → exit 1。冒頭の `check-health.sh` が下の repo-health の 1 件（`wu_dispatch_gate` の 202 行）で
  落ち、`set -e` で試験の前に止まる。source-size の gate はこの run の中で通る。
- 同じ対象（celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）を test-affected と同じ呼び方で流した:
  `cargo nextest run --workspace --no-fail-fast -E 'package(=celeris) | package(=celeris-campaign) | package(=celerisctl) | package(=llm-proxy) | package(=task-dispatch)'`
  → exit 100（4132 tests run: 4130 passed、2 failed、11 skipped）。落ちたのはこの WU の 2 つだけ（直す前に落ちる設計どおり。
  同じ段の fix-tick が直し、段の統合 integrate-race で通る）。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → 変えた path は `work_units.rs`・`tests/tree_decisions.rs`・
  `tests/tree_decisions/needed_before_hold_tick_race.rs` とこの file。

## 未解決・引き継ぎ

- **repo-health の `size.responsibility-growth`（fix-tick へ）**: `bash scripts/dev/check-health.sh` → exit 1、
  `FAIL ... work_units.rs:422: 関数の行 202 が閾値 200 を超えた（単位 crates/task-dispatch/src/dispatcher::Dispatcher::wu_dispatch_gate）`
  （new 1、worsened 0）。`wu_dispatch_gate` は基準で 200 行ちょうどで、関数の行は `#[cfg(test)]` の行も数える。回答の再開の hook は
  objective のとおり `hold::after_answer` の後・書く前（`wu_dispatch_gate` の中）に置くしかなく、rustfmt は属性を別の行にするので
  最小でも 2 行増える。関数の構造を変えるのはこの WU の「production の差分は hook だけ」に反するので、hook を 2 行にとどめた
  （file の本体の行と source-size の gate は増やしていない: `python3 scripts/dev/check-source-size.py ... --base <merge-base>` → exit 0）。
  fix-tick は回答の再開の判定を書き込みの transaction の中に移すときに、この block（`resumable` の再開の loop）を別の method に
  出すなどして `wu_dispatch_gate` を 200 行以下にし、hook（`run_write_hook(&BEFORE_ANSWER_RESUME_WRITE)`）は判定つきの書き込みの
  transaction の前に残す。段の統合 integrate-race の repo の検査はこの finding で落ちる。
- fix-tick: 2 つの試験を本文を変えずに通す。hook は 2 つとも、書き込みの transaction（判定の口つきの writer）の前に残す（transaction の
  中で呼ぶと、hook の書き込みが `SqliteStore::lock` を待って止まる）。判定に使う決定の行・events・unit の行を transaction の中で読めば、
  hook が commit した決定を見て止める。試験は writer の遷移の後に止めの遷移（`from` は `ready`）を積む形（`judge_hold` の形）を求める。
  昇格の止めを `hold_promotions` の形（`pending` → `blocked` の 1 遷移）で書くと `needed_before_hold_race_promote` は通らない。
