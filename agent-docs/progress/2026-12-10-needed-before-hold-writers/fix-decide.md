---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: fix-decide
status: done
completed: 2026-12-11
---
# WU fix-decide: 決定を出す側の止めを、決定の書き込みの transaction の中で読んだ unit で判定する

結論: ADR-0079 付記（2026-12-10）3. の表の 15 を直した。worker の決定の要求（`DecisionRequested`）と、それが名指しした他の
unit の止めを、1 つの IMMEDIATE transaction で書く。止める unit は、その transaction の中で読んだ節点の unit の行から選ぶ。
`needed_before_hold_race_decision_hold`（repro-race）は本文を変えずに通る。基準は `$CELERIS_WU_BASE`（この WU の base。
fix-adopt の後）。前回の run の申告（範囲に store の `judged.rs` と `hold.rs` を足す replan）に従った計画 v5 の範囲の中で直した。

## 実装前 brief

1. 根本原因: `Dispatcher::worker_decisions`（`tree_units.rs`）が節点の unit を transaction の外で読み、その行から止めの行
   （`hold_row_by_run`）を組んでいた。`worker_finish.rs` はその行を `work_units_apply` で書いた。読みと書きの間に別の thread
   （credential の再開・API の解放・replan）が unit を書くと、止めの取りこぼし（読んだ時点で `blocked(waiting_for_auth)` だった
   unit が書く時点で `ready`）と、古い行の書き戻しが起きる。
2. 責務 owner: 決定を出す側の止めの規則は `task_ops::decision::hold`、transaction の中の読みは store（`task_core::store` の
   判定つきの書き込み `judged.rs`）。`worker_decisions` は要求の検証と event の組み立てだけを持つ。
3. 既存の再利用先: `work_units_apply_judged_tx`（fix-port。口に通して書く）、`select_work_units`（transaction の中の unit の読み）、
   `hold::names_unit`・`hold_row_by_run`・`judge_hold`、`apply_rows_tx`、試験は repro-race の `needed_before_hold_race_decision_hold`。
4. 選択肢: (a) store に「transaction の中で節点の unit を読み、呼び出し側の組み立て関数で行を組み、口に通して書く」書き込みを
   足す（採用。Objective の指定。規則は hold.rs に 1 か所のまま、store は決定を解釈しない）。(b) 口の中で `ctx.events` から状態を
   導く（fix-adopt の replan の形）: 渡した行は必ず書かれるので、止めない行の古い行の書き戻しが残る（不採用）。
   (c) 規則を task-dispatch に写す: 二重実装（不採用）。
5. 新しい状態・分岐・fallback・port: port は store の公開の関数 `work_units_judge_node_tx` と型 `Build`（crate の間の Rust の引数。
   wire・HTTP・CLI の欄は足さない）。状態・列・migration・event の種類・設定の欄・fallback は足していない。
6. 撤去対象: `worker_decisions` の止めの行の組み立て（外で読んだ unit から `hold_row_by_run` を呼ぶ loop）、`WorkerDecisions.held_rows`、
   `worker_finish.rs` の `work_units_apply` による決定の書き込み。`tree_adopt_apply_tx` の 1 行ずつの読み直しの loop
   （`work_units_judge_node_tx` に寄せた）。
7. 不変条件: 決定が名指しした `pending`・`ready`・`needs_continuation` の leaf（integrate でない、決定を出した leaf 自身でない）は、
   決定の commit と同じ transaction で `blocked(decision)`（遷移の `run_id` は決定を出した run、`from` は書く時点の状態）。
   `running`・`blocked(*)` の unit は決定の時点で止めない。self の止め・reask は変えない。試験は下の「通過の出力」。

## 直し方と理由

- store（`crates/task-core/src/store/execution/judged.rs`）: `work_units_judge_node_tx(tx, task_id, build, judge)` を足した。
  呼び出し側の IMMEDIATE transaction の中で節点の unit を `select_work_units`（`WHERE task_id = ?1 ORDER BY seq ASC`。
  `work_units_for` と同じ形）で読み、組み立て関数 `Build`（読んだ unit の列 → 足す行・書き換える行・event の tuple）で行を組み、
  `work_units_apply_judged_tx` に渡して 1 行ずつ口に通して書く。`build` が返さない行は書かないので、外で読んだ古い行の書き戻しが
  起きない。`task_core::store` から `Build` と一緒に公開した。既存の `work_units_apply_judged_tx` は残した（段 unify が外の呼び出しを
  替えて公開を消す）。
- 寄せ（`tree.rs` の `tree_adopt_apply_tx`）: 結ぶ unit 以外の行を `select_work_unit` で 1 行ずつ読み直す loop を、
  `work_units_judge_node_tx` の組み立て関数（結ぶ unit は CAS で確かめた writer の行、他の行は transaction の中で読んだ今の行、
  消えていれば書かない、`updated` の順を保つ）に替えた。意味は変えていない（task-ops の `needed_before_hold_race_tree_adopt` と
  task-api の `cos_ops_mutations_tree_adopt_is_audited_atomically` が通る）。
- 決定を出す側の口（`crates/task-ops/src/decision/hold.rs`、file の末尾）:
  - `raised_holds(units, events, raiser, run_id, now)`: transaction の中で読んだ `units` のうち、`events` の `DecisionRequested` の
    `needed_before` が名指しする（`names_unit`）`pending`・`ready`・`needs_continuation` の unit（integrate でない、`raiser` でない）を
    `hold_row_by_run` で止める。atomic の run（`raiser` が無い）は unit を止めない。付記 2026-12-09 3. の規則の写しでなく、
    `worker_decisions` にあった条件をそのまま移した（`kind != Integrate`・状態の 3 つ・self を除く）。
  - `write_raised(store, node_id, events, raiser, run_id)`: `SqliteStore::write_tx` の中で `work_units_judge_node_tx` を呼ぶ。
    組み立て関数は `raised_holds` の行を書き換える行にし、event は決定の要求の後ろに止めの遷移を足す。口は `judge_hold`
    （止めた行は `blocked` なので何もしない）。
- task-dispatch:
  - `worker_decisions`（`tree_units.rs`）: 外で読んだ unit から止めの行を組む loop と `now` を消した。外で読む unit は要求の検証
    （指す先の key・段階）だけに使う。hook `AFTER_WORKER_DECISIONS_READ` は同じ位置（読みと組み立ての後、返す直前 = 書き込みの前）。
  - `WorkerDecisions`（`dispatcher.rs`）: `held_rows` を消した。
  - `worker_finish.rs`: 決定の書き込みを `hold::write_raised`（`raiser` は run の unit の key）に替えた。`finish_worker_result_with`
    の本体の行は増やしていない（決定の書き込みの 9 行が 7 行になり、`held_rows: vec![]` の 1 行も消えた）。info の log の `held` の欄は消した（止めは events の遷移で見える）。
- repo health（`size.responsibility-growth`。store の module の本体の行の合計）: 最初の形（`NodeWrites` の struct）は WU base 比
  +31 行で fail した。組み立て関数の戻りを tuple にし、次の既存の書き込みで同じ形の loop を `apply_rows_tx` の再利用に替えて、
  store の本体の行を WU base 比 −2 にした（`plans.rs` の `adopt_plan_tx`、`work_units.rs` の `work_units_replace` は `write_tx` にも
  した）。`work_units_apply_judged_tx` の root の読みを 2 行にし、`tree.rs` の `apply_tree_adoption_tx` の「task not found」を
  `ok_or_else` にした。どれも書く行・event・順序は変えていない。`crate::tree::root_id_of` を使う形は store → tree の新しい依存が
  循環の中に入り `deps.cycle` が fail したので使っていない。

## 直す前の失敗の出力（WU base で実行）

```
$ cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_race_decision_hold$/)'   # exit 100
thread '...needed_before_hold_race_decision_hold' panicked at .../needed_before_hold_race.rs:425:5:
assertion `left == right` failed: y: the decision write holds y resumed between worker_decisions' read and its write (the hold is x's run's, from ready)
  left: [(Blocked, Ready, "credential_resumed", None), (Ready, Blocked, "decision", None)]
 right: [(Blocked, Ready, "credential_resumed", None), (Ready, Blocked, "decision", Some("01M9HF1CTR6HQNBM6BARCT9C00"))]
```

決定の書き込みは y を止めず（外で読んだ y は `blocked(waiting_for_auth)`）、y は後の dispatch の前の止め直し（`run_id` が無い）で
止まった。

## 直した後の通過の出力（提出時の HEAD で実行）

- check 1: `cargo nextest run -p task-dispatch --lib -E '(test(/needed_before_hold_/) | test(/reask/)) - test(/needed_before_hold_race_release_(answer|withdraw)$/)'`
  → exit 0、33 passed（`needed_before_hold_race_decision_hold`・`needed_before_hold_race_credential_resume`・`needed_before_hold_`
  の既存 23 件・writers 4 件・reask 3 件・goal_loop の reask 1 件）。
  `cargo nextest run -p task-ops --lib -E 'not test(/needed_before_hold_race_(adoption_hold|tree_adopt)$/)'` → exit 0、671 passed。
  `cargo nextest run -p task-core --lib` → exit 0、1540 passed（新しい `judged_write_judge_node_builds_from_the_rows_read_in_the_transaction`・
  `judged_write_judge_node_passes_the_built_rows_through_the_judge` を含む）。
- 参考: `cargo nextest run -p task-ops --lib -E 'test(/needed_before_hold_race_(adoption_hold|tree_adopt)$/)'` → exit 0、2 passed。
  `cargo nextest run -p task-api -E 'test(/tree_adopt|adopt/)'` → exit 0、9 passed。
- check 2: `cargo clippy --workspace -- -D warnings` → exit 0、`cargo fmt --all -- --check` → exit 0。
- check 3（`git merge-tree --write-tree --name-only HEAD` を fix-tick・fix-release の branch に）→ exit 0（衝突なし）。hold.rs は
  file の末尾に足し、import の行は変えていない（fix-tick は import の行と `judge_hold` の後を変える）。merge-tree で fix-tick と
  合わせた hold.rs に同名の関数が無いことも確かめた。merge した木の compile は確かめていない（integrate-race が流す）。
- check 4（範囲 check）→ exit 0。変えた path: store の `execution/{judged,plans,tree,work_units}.rs`・`mod.rs`・`judged_write_tests.rs`、
  `hold.rs`、`dispatcher.rs`・`dispatcher/{tree_units,worker_finish}.rs`、この file。
- repo health: `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（verdict pass、new 0・worsened 0）。
- `bash scripts/dev/test-affected.sh` → exit 100。repo health pass、web（tsc -b と vitest 777 passed）pass、test-ts-verify 20 passed、
  nextest 9089 件のうち 9087 passed・2 failed。落ちた 2 件は `needed_before_hold_race_release_answer`・
  `needed_before_hold_race_release_withdraw` で、fix-release が直す repro-race の試験（この unit の check 1 が除く）。落ち方は
  repro-race の記録の「直す前」と同じ（answer は `apply_plan` の直後の y が `ready`、withdraw は q の取り消しの `from` が `pending`）。
  fix-release の branch はこの WU の base に入っていない。

## 守る不変条件と試験

- 決定の commit の直後に、読みと書きの間に `ready` に戻った unit も止まっている（`needed_before_hold_race_decision_hold`）。
- 名指しされた `pending`・`ready`・`needs_continuation` の止め、`running` の unit を run の終わりで止めること、self の止め、
  答えの解放（`needed_before_hold_running_unit`・`needed_before_hold_needs_continuation`・`needed_before_hold_dependency_ready`・
  `needed_before_hold_answer_releases` ほか既存の `needed_before_hold_`）と reask（`worker_reask_*`）の挙動は変わらない。
- store: 組み立て関数は transaction の中の行を受け、外で読んだ後に他の writer が書いた行（lease を取った `running`）を書き戻さない
  （`judged_write_judge_node_builds_from_the_rows_read_in_the_transaction`。既存の `judged_write_*` は呼び出し側が組んだ行を渡す形
  だけで、外の読みと中の読みを区別できない）。組み立ての行は口に通り、口の遷移は組み立ての event の後ろに並ぶ
  （`judged_write_judge_node_passes_the_built_rows_through_the_judge`）。

## 未解決・引き継ぎ

- 表の 13（子の done の写し）と 14（run の終わりの `hold_for_other_decisions`・`dependency_ready` の `held_rows`）は段 settle
  （fix-settle・fix-child）が直す。この unit は変えていない。
- `work_units_judge_node_tx` の組み立て関数は `(足す行, 書き換える行, event)` の tuple を返す（`Build`）。段 unify の unit は
  これを使う。fix-release の `decision_resolve_apply_tx_at` の読みは unify-read が寄せる。
- `needed_before_hold_race.rs` の module doc は直す前の形（`worker_finish.rs` の `work_units_apply`）を書いたまま。試験の本文は変えていない。

## 提案

無し。
