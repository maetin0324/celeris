---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: fix-release
status: blocked
updated: 2026-12-10
---
# WU fix-release: 回答・取り下げ・訂正・CoS の解放の判定を書き込みの transaction の中に移す

ADR-0079 付記（2026-12-10）1.〜3. の表の 6（解放）を直した。基準は `$CELERIS_WU_BASE`（この WU の base）。

状態: 実装と検査は済んだ。ただし計画の範囲 check の外の試験 file 4 つ（`crates/celeris/tests/actor_trace_flow2.rs`・
`actor_trace_flow3.rs`・`actor_trace_flow4.rs`・`actor_trace/support.rs`）を変えたので、範囲 check は落ちる。この 4 つは
`plan.rows()`・`plan.events()` を `SqliteStore::decision_resolve_apply_tx_at` に渡しており、`rows()` を消すと compile できない。
範囲に `crates/celeris/tests/actor_trace` を足す replan を申告した（下の「範囲の外の変更」）。

## 直し方と理由（実装前 brief）

1. 根本原因: `plan_answer`・`plan_withdraw`（と CoS の経路）は `plan_effect` の中で節点の unit・events・決定の行を transaction の外で
   読み、`release_rows`・`withdraw_rows` で書く行を組んでいた。書き込み（`decision_resolve_apply(_tx)`）は決定の状態（`expect`）を
   確かめるだけで、外で組んだ行を id で丸ごと書いた。読みと書きの間に別の writer が決定を出す・unit を止めると、古い判定で unit を
   戻し（`release_answer`）、古い行で書き戻した（`release_withdraw`）。
2. 責務 owner: 規則は `task_ops::decision`（`release_rows`・`withdraw_rows`。`hold` の関数を使う）、書き込みは store の
   `SqliteStore::decision_resolve_apply_tx_at`。
3. 既存の再利用先: fix-port の判定の口の形（`instance_register_if` の `admit`・`work_units_apply_judged_tx` と同じ `&dyn Fn`）と、口に渡す
   材料の型 `task_core::store::JudgeContext`（節点の決定の行と events）。store の中の読み `decisions_tx`・`events_tx`・`select_work_units`。
4. 選択肢: (a) store の `decision_resolve_apply_tx_at` が判定の口を受け、IMMEDIATE transaction の中で決定・events・unit を読んで口に
   渡す（採用。付記の案 A。規則は task-ops に残り、store は決定を解釈しない）。(b) task-ops が `write_tx` を開いて読みと書きの `*_tx` を
   並べる（不採用。付記の案 B。unit・events・決定の transaction 版の読みを store の公開 API に足すことになる）。
5. 新しい状態・分岐・fallback・port: 足した port は `decision_resolve_apply_tx_at` の引数 `resolve`（crate の中の API の口。省けない）
   だけ。新しい状態・DB の列・event の種類・設定の欄は無い。
6. 撤去対象: `SqliteStore::decision_resolve_apply`・`decision_resolve_apply_tx`（外で組んだ行を書く 2 つの入口）、
   `decision_resolve_apply_tx_at` の引数 `updated`・`events`、`AnswerPlan::rows()`・`events()`、`Plan` の `rows`・`events`・`resumed`・
   `cancelled`。
7. 不変条件: 解放が書く unit の行と遷移は、書き込みの IMMEDIATE transaction の中で読んだ決定・events・unit から組む。戻り先の規則
   （最後の止めの遷移の `from`。付記 2026-12-09 5.）と `waited_units`、event の順（決定の event → unit の遷移 → 効き目の event）は
   変えない。cos-audit-same-tx: CoS の経路は監査の transaction の中で同じ `apply_plan_tx` を呼ぶ。

## 変更

- store（`crates/task-core/src/store/execution/decisions.rs`）: `decision_resolve_apply_tx_at(tx, task_id, decision_id, expect, resolve, now)
  -> Result<Option<Vec<WorkUnitRow>>, _>`。決定の行が `expect` で節点が `task_id` のときだけ、節点の決定の行（決定の行の `root_id` の木の
  うち `task_id` が節点のもの）・events・unit を `tx` で読み、口 `resolve`（型は private の `Resolve`）が返した unit の行を書き換え、
  event を `now` の時刻で積み、書いた行を返す。違えば何も書かず `None`（API の 409）。`decision_resolve_apply`・`decision_resolve_apply_tx`
  は消した（`SqliteStore` の method が 2 つ減る）。
- task-ops（`crates/task-ops/src/decision.rs`）:
  - `Plan` は決定の event（`decided`）・解放の種類（`Release::Answer { after_row, waited }`・`Withdraw { row }`・`None`）・効き目の
    event（`effects`）・`now` だけを持ち、unit の行を持たない。`plan_effect` は unit・events・決定の行を読まない（`waited_units` は下の
    「残る点」）。
  - `Plan::resolve(ctx, units)` が口の中身: `ctx.decisions` の今回の決定を `after_row` に替えて `release_rows`（回答）か `withdraw_rows`
    （取り下げ）を当て、`decided` → 遷移 → `effects` の順の event を返す（直す前と同じ順）。
  - `apply_plan_tx(tx, &plan) -> Result<Option<Released>, StoreError>`（新しい公開の関数。CoS の監査の transaction から呼ぶ）。
    `apply_plan`・`apply_plan_also` は `write_tx` の中でこれを呼ぶ（`apply_plan` は `apply_plan_also` に `also` 無しで寄せた）。
  - `Released { resumed, cancelled }`: transaction の中で書いた行の key。`finish_answer(store, plan, released, now)` が
    `DecisionOutcome` の `resumed`・`cancelled` に写す。`AnswerPlan::rows()`・`events()` は消した。
- task-api（`crates/task-api/src/decisions.rs` の `resolve_op`）: 監査なしの経路は `apply_plan_also` の結果を、CoS の経路は
  `audit.apply` の中の `apply_plan_tx` の結果を `finish_answer` に渡す。CoS の経路の決定・unit・event・`cos_operations` 行・監査 event は
  1 つの transaction のまま（cos-audit-same-tx）。`task-api/src/cos/` と `hold.rs` は変えていない。
- 試験の呼び出しの直し（期待値は変えていない）: `crates/task-api/tests/cos_delivery_suite_b/cos_triage_override.rs`（`decision_resolve_apply_tx`
  → `decision_resolve_apply_tx_at` に口を渡す）、`crates/celeris/tests/actor_trace_flow2.rs`・`actor_trace_flow3.rs`・`actor_trace_flow4.rs`・
  `actor_trace/support.rs`（`decision_resolve_apply_tx_at(.., plan.rows(), plan.events(), at(n))` → `task_ops::decision::apply_plan_tx(tx, &plan)`、
  `finish_answer` に `released` を渡す。event の時刻は計画の `now` = `at(n)` で、直す前と同じ）。

### 振る舞いの差

- 監査なしの経路（HTTP の人・MCP・`answer`・`withdraw`・`revise`）の event の時刻は、書き込みの時点の `now_utc()` から計画の `now`
  （同じ要求の中で先に取った時刻）になった。unit の行の `updated_at` と event の時刻が揃う（`_tx_at` の doc の「events and derived rows share
  one timestamp」と同じ）。
- それ以外（戻す unit・戻り先・取り下げる unit・event の種類と順・409 の条件）は変えていない。

## 試験

新しい試験は足していない。守る不変条件（解放の書き込みは、読みの後に commit された決定を見て unit を止めたままにし、止めた後の行を
元に書く）は、repro-race の 2 つの試験が試験の本文を変えずに確かめる。

- `needed_before_hold_race_release_answer`: 計画（`plan_answer`）の後・書き込み（`apply_plan`）の前に z の決定 v が y を指す。直す前は
  `apply_plan` の直後に y が `ready`（repro-race.md の直す前の出力。exit 100）。直した後は `blocked(decision)` のまま、v に答えると走る。
- `needed_before_hold_race_release_withdraw`: 計画（`plan_withdraw`）の後に v が q を止める。直す前は取り消しの遷移の `from` が `pending`
  （exit 100）。直した後は `blocked`（止めの後の行を元に書く）。

## 通過の出力（提出時の作業ツリーで実行）

- 2 つの解放の競合の試験: `cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_race_release_(answer|withdraw)$/)'`
  → exit 0、2 tests run: 2 passed。
- 計画の check 1: `cargo nextest run -p task-dispatch --lib -E '(test(/needed_before_hold_/) | test(/reask/)) - test(/needed_before_hold_race_decision_hold$/)'`
  → exit 0、34 passed。`cargo nextest run -p task-ops --lib -E 'not test(/needed_before_hold_race_(adoption_hold|tree_adopt)$/)'`
  → exit 0、671 passed（2 skipped）。
- 計画の check 2: `cargo nextest run -p task-core -E 'test(/decision/)'` → exit 0、65 passed。`cargo nextest run -p task-api -E 'test(/decision/)'`
  → exit 0、31 passed。
- 計画の check 3: `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- 参考（計画の check ではない）:
  - `cargo nextest run -p task-dispatch --lib -E 'test(/decision/) - test(/needed_before_hold_race_decision_hold$/)'` → exit 0、123 passed。
  - `cargo nextest run -p task-api -E 'binary(cos_delivery_suite_b)'`（CoS の決定の操作・`cos_triage_override`）→ exit 0、36 passed。
  - `cargo nextest run -p celeris -E 'binary(/^actor_trace/)'`（直した actor trace の 5 binary）→ exit 0、6 passed。
  - `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（verdict pass、new 0・worsened 0）。
  - `grep -rn -e 'decision_resolve_apply(' -e 'decision_resolve_apply_tx(' -e 'plan.rows()' -e 'plan.events()' crates` → 0 件。
- 範囲 check（計画の `scope: true` の command）→ exit 1。範囲外の path は `crates/celeris/tests/actor_trace/support.rs`・
  `crates/celeris/tests/actor_trace_flow2.rs`・`actor_trace_flow3.rs`・`actor_trace_flow4.rs` の 4 つだけ。
- `bash scripts/dev/test-affected.sh` は流していない（段の統合 integrate-race で流す。repro-race の `decision_hold`・`adoption_hold`・
  `tree_adopt` は fix-decide・fix-adopt が直すまで落ちる）。

## 範囲の外の変更（replan の申告）

計画の範囲 check は `crates/celeris/tests/` を許さない。`AnswerPlan::rows()`・`events()` を消し、`decision_resolve_apply_tx_at` に口を
渡す（Objective の「外で組んだ行を書く経路を型で消す」）と、celeris の actor trace の試験 4 file（6 か所）が compile できない。
回避策（`rows()` を空で残す・口の無い `_tx_at` を残す）は外で組んだ行を書く入口を残すので取らなかった。4 file の直しは呼び出しの
置き換えだけで、期待値は変えていない（上の 6 passed）。範囲 check の正規表現に `crates/celeris/tests/actor_trace` を足す replan を求めた。

## 残る点（この WU で変えていないもの）

- `waited_units`（クラスタ job の wait の続き。最後の run が `Waiting` の `blocked(decision)` の unit）は、Objective の「waited_units は
  変えない（fold がする）」に従い、計画の時点（transaction の外）で読んで `Release::Answer` に持たせる。口は store の関数を呼べない
  （`SqliteStore::lock` を持っている）ので、runs の索引を transaction の中で読めない。読みと書きの間に、クラスタ job の終了が unit を
  `blocked(cluster_jobs)` から直接 `blocked(decision)` にすると（付記の表の 12）、その unit は `waited` に入らず、解放の戻り先が
  `needs_continuation` でなく `ready`・`pending` になりうる。fold が job の終了を「通常の遷移 → 止め」の形にして `waited_units` を消すと
  無くなる。
- `self` の取り下げの節点の中止（`finish_answer` → `cancel_node`）は commit の後の別の書き込みで、親の unit を transaction の外で読んで
  `work_units_apply` で書く（`gate::cancel` と同じ。付記の表の 6 の範囲の外）。範囲の file だけでは transaction の中の読みに替えられない
  （task-ops は store の transaction 版の unit の読みを持たない）。
- replan の依頼（`ExecutionHintSet{replan: true}`）を積むかは、計画の時点の `execution_plan_active` で決める（効き目の event。unit の行では
  ない）。

## 提案

- fold: `waited_units` を消すときに、`Release::Answer` の `waited` と `plan_effect` の `waited_units` の呼び出しも消す。
- `cancel_node` の親の unit の取り消しを、親の節点の書き込みの transaction の中で読む形にする（別の WU。store の unit の読みの tx 版か
  判定の口が要る）。
