---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: remove-rehold
status: done
completed: 2026-12-11
---
# WU remove-rehold: dispatch の前の止め直し（rehold_ready・ready_holds）を消す

基準は `$CELERIS_WU_BASE`。ADR-0079 付記（2026-12-10）7. の「撤去するもの」の 1 項目目と、書き込みの判定から呼ばれなくなった
`hold.rs` の関数の撤去。

## 実装前 brief

1. 根本原因: 付記（2026-12-09）10. は、待ちの規則を同じ transaction で当てない 5 つの writer のために dispatch の前の止め直しを
   残した。5 つの writer（fix-port・fix-credential・fix-repair）と残りの経路（fix-*・unify-*・fold）は、書き込みの transaction の中で
   止めるように直った。止め直しは呼び出しが残っているだけで、止める対象が無い。
2. 責務 owner: `task_ops::decision::hold`（待ちの規則）と、呼び出し元の `task_dispatch::dispatcher::work_units`（dispatch gate の昇格・
   並列 WU の 2 本目以降の選択）。
3. 既存の再利用先: 昇格は `hold::dependency_promotions`（決定を読まない昇格の行）と `hold::write_transitions`（transaction の中の
   `judge_hold`）。並列 WU の選択の読みは `SqliteStore::work_units_for`（止め直しを入れる前の形）。試験の準備は決定を出した時点の
   書き込み `hold::write_raised`（決定の行と、指した unit の止めを同じ transaction で書く。付記 3. の表の 15）。
4. 選択肢: (a) `promotions` を残して `ready_holds` の部分だけ消す、(b) `promotions` を消して呼び出し元が `dependency_promotions` を
   呼ぶ。(a) は `store`・`node_id` を使わない `dependency_promotions` の別名になり、同じ入出力の関数が 2 つになる
   （`duplicate_implementation`）。(b) を採った。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 下の「消したもの」。
7. 不変条件: 待ちの規則の意味は変えない（書く時点の止めは既存の writer のまま）。`grep -rn -e rehold_ready -e ready_holds crates` が
   0 件。既存の `needed_before_hold_` の試験・replay の一致・関係の無い unit の dispatch は test-affected の全件で確かめた。

## 消したもの

- `crates/task-ops/src/decision/hold.rs`:
  - `rehold_ready`（並列 WU の 2 本目以降の止め直し）、`ready_holds`（`ready`・`needs_continuation` の止め直しの行）。
  - `promotions`（`dependency_promotions` と `ready_holds` を合わせて返す関数）。`ready_holds` を消すと `dependency_promotions` の別名に
    なるので関数ごと消し、呼び出し元を `dependency_promotions` にした。
  - 書き込みの判定から呼ばれなくなっていた `after_answer`（回答の再開の外の判定。dispatch gate は `answer_transition` と
    `write_transitions` で書く）、`hold_promotions`（昇格の外の判定）、`held_rows`（上の 2 つだけが使う）。
  - `held_unit_ids` は `is_held`（子 task の作成の候補選び、付記 3. の表の 17）だけが使うので `pub` を外した。
  - module doc の止め直しの説明を消し、書く時点で止める writer の一覧（採用・replan、昇格の 3 経路、子の作成と写し、決定を出した時点、
    run の終わり、回答の再開とクラスタ job の終了、解放、store の口に `judge_hold` を渡す 5 つの writer）に書き直した。fold が残した
    `decision::holds_unit`（fold で消えた）への参照 2 か所も直した（fold の「closeout への引き継ぎ」の 1 項目目）。
  - `judge_hold`・`judge_promotion`・`dependency_promotions` の doc から消した関数への参照を外した。
- `crates/task-dispatch/src/dispatcher/work_units.rs`:
  - `dispatch_parallel_work_units` の `hold::rehold_ready(&self.store, task.id)` を `self.store.work_units_for(task.id)` に戻した。
  - `promote_newly_ready` を `hold::dependency_promotions(units, &now)` にし、doc の「`ready` も止め直す」を消した。
  - 試験の hook `BEFORE_PROMOTE_WRITE` の doc の `hold::promotions` を `hold::dependency_promotions` に直した。
- doc の参照の直し（挙動の変更なし）: `phase_integration.rs` の `BEFORE_INTEGRATION_PROMOTE_WRITE`（昇格の行は transaction の中で
  `transitions_build` が組む）。`tree_adopt.rs` はこの WU の範囲の外なので変えていない（下の「未解決事項」）。

## 試験の変更

試験の assert は変えていない。準備の書き込みと doc・コメントだけを変えた。

- `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs` の `worker_decision_holds_y`（`_replan_same_tx`・
  `_planner_replan_same_tx` の準備）: `raise_decision_from` + `rehold_ready` を `hold::write_raised`（raiser `x`、run `run-x`）に替えた。
  x の run が w を出して y を止めた形を、本番の決定を出した時点の書き込みで作る。`DecisionRequested` を組む部分を `decision_requested`
  に切り出し、`raise_decision_from` もそれを使う。準備の直後の `blocked_by_decision(&units, "y")` の assert はそのまま。
- `crates/task-api/tests/cos_delivery_suite_a/cos_ops_mutations.rs` の `needed_before_hold_cos_put`: `append_event` + `rehold_ready` を
  `hold::write_raised`（raiser `x`、run `run-x`）に替えた。準備の直後の `assert_eq!(held(&env), blocked)` と、replan の後の assert は
  そのまま。
- doc・コメントの語を、止め直しを消した後の形に直した:
  - `needed_before_hold_writers.rs` の module doc: 「commit の直後を見る理由」（writer の後に止める経路は無く、`ready` と記録した unit は
    次の dispatch で起こされるので、commit の直後の `blocked(decision)` と止めの遷移でしか確かめられない）を足し、
    `needed_before_hold_reclaimed_run` の説明を「直す前は回収の後に tick を回した後の状態だけを見ていた」に直した。
  - `crates/celeris/src/delivery/tests.rs` の `needed_before_hold_delivery_repair` の「既存の試験で検出できない理由」: `hold::ready_holds`
    の説明を、commit の直後に `blocked(decision)` と止めの遷移が記録されていることで確かめる理由に替えた。
  - `needed_before_hold.rs` のコメント 3 か所（hold-replan と hold-promote の節の説明、`_after_human_replan` のコメント）。
  - 前の unit が書いた同じ語: `needed_before_hold_settle_race.rs`（`set_accepting_new_work(false)` の理由を「止めなかった x の
    continuation を次の dispatch が起こすと直後の状態が見えなくなる」に。module doc と (2) の現行の判定の名を `write_run_end`・
    `write_run_end_dependents`・`write_child_mirror` に）、`needed_before_hold_tick_race.rs`（`hold::after_answer` →
    `hold::write_transitions`）、`needed_before_hold_stale.rs`（`hold::promotions` → `dependency_promotions`・`transitions_build`）。
    `settle_race.rs` (2) の「基準の commit で落ちる形」の `held_rows` は、基準の commit の挙動の記録なので残した。

## 提出時の検査

提出時の HEAD（commit「remove-rehold: 範囲外の tree_adopt.rs の doc の変更を戻し、未解決事項と提案に書く」の後。最後の同期の前の
WU の HEAD）で実行:
- 範囲 check（計画の check と同じ command。`CELERIS_WU_SCOPE_PATHS` の変更 path を許可の正規表現に当てる）→ exit 0。前回の run は
  `crates/task-ops/src/tree_adopt.rs` が範囲の外で exit 1 だった。
- `grep -rn -e rehold_ready -e ready_holds crates | wc -l` → `0`。
- `bash scripts/dev/test-affected.sh` → exit 0。対象 crate: celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・
  task-dispatch・task-ops・task-worker と web。`7306 tests run: 7306 passed (11 slow), 33 skipped`、web は tsc -b が通り
  `Test Files 108 passed (108)`・`Tests 777 passed (777)`、doc test は全部 ok、script bundle の SKIP は 0 件。repo-health は
  `verdict=pass`（fail_grade 0・new 0・worsened 0）。
- 変えた試験の個別の実行（前回の run。この run で変えたのは `tree_adopt.rs` の doc を戻しただけで、上の test-affected に含まれる）:
  `cargo nextest run -p task-dispatch -p task-api -p celeris -E 'test(needed_before_hold_cos_put) |
  test(needed_before_hold_delivery_repair) | test(needed_before_hold_replan_same_tx) | test(needed_before_hold_planner_replan_same_tx) |
  test(/needed_before_hold_writers/) | test(needed_before_hold_race_after_answer)'` → `9 tests run: 9 passed`。
- `cargo clippy --workspace -- -D warnings` → exit 0（警告は依存の `deno_core` の 1 件だけで、workspace の crate には無い）。
- `cargo fmt --all -- --check` → exit 0。

## 未解決事項

- `crates/task-ops/src/tree_adopt.rs` の doc 2 か所（`Promotions::judge` の doc〈95 行付近〉の「`hold::hold_promotions` と同じ規則」と、
  `apply_plan_adoptions` のコメント〈412 行付近〉の「`hold::hold_promotions` を通さない」）が、この WU が消した `hold_promotions` の名を
  残している。挙動の変更は無い（backtick だけで intra-doc link ではないので rustdoc も落ちない）。この WU の範囲 check
  （`crates/task-ops/src/decision` 等）が `tree_adopt.rs` を含まないので、前回の run の直しを戻した。closeout か統合で
  「`hold::judge_promotion` と同じ規則」と「`hold::dependency_promotions`。決定を読まない」に直す（下の「提案」）。

- `cargo clippy --workspace --all-targets -- -D warnings` は `task-core` の lib test で 5 件の lint で落ちる。この WU は task-core を
  変えていない。repo の検査は `--all-targets` を付けないので、この WU では扱わない。

## 提案

- closeout（または統合）で `crates/task-ops/src/tree_adopt.rs` の上の 2 か所を直す。`Promotions::judge` の doc は
  「`hold::judge_promotion` と同じ規則」に、`apply_plan_adoptions` のコメントは「依存の解放は決定を読まない
  （`hold::dependency_promotions`）」にする。`docs/architecture-map.md` の決定の行（`hold_promotions`・`after_answer`・`ready_holds`・
  `rehold_ready` と止め直しの説明）も同じ closeout で今の関数の名に直す。

- ADR-0079 付記（2026-12-10）7. は「`promotions` は昇格だけを返す」と書いている。この WU は `promotions` を消して呼び出し元を
  `dependency_promotions` にした（上の brief の 4.）。closeout で 7. の文言を「`promotions` を消し、dispatch gate は
  `dependency_promotions` を呼ぶ」に合わせる。
