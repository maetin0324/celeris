---
title: 共有の replay の一致の検査（task-dispatch の試験）が run の差を全件で比べる
tasks: [01M9P4WHKEXK5W06MBXA7KDV3D]
status: done
updated: 2026-12-13
---
# 共有の replay の一致の検査が run の差を全件で比べる

完了日: 2026-12-13

依頼は人（rmaeda）の決定（運用者が 2026-12-12T22:03:27Z に取り次いだ chat message 01M9P4H8H60959BWATEYNCGN3Q）。中身は task
01M9MYR739890D1XF7VD3RYNTA の進捗 [2026-12-12-replay-parallel-wu-run-rows](2026-12-12-replay-parallel-wu-run-rows.md) の「提案」2。
依存先の task 01M9P4WHK7NAHD3B8HT09QRS8R（提案 1。進捗 [2026-12-12-replay-nonwu-run-rows](2026-12-12-replay-nonwu-run-rows.md)）の
commit は base に含まれている（main を取り込む必要は無かった）。基準は `git merge-base HEAD main`。

## 結論

- task-dispatch の試験の helper `tree::wu_run_replay_mismatches`（run の差のうち WU に属す run の差だけを返す絞り）を消した。
  絞りを外すと中身は「受け取った差をそのまま返す」だけになるので、名前を変えて残さず、呼び出し 3 か所が
  `check_and_apply_execution` の run の差の全件に `assert!(runs.is_empty(), …)` を当てる形にした。
- 全件で比べても、差は 1 件も出なかった（`cargo nextest run -p task-dispatch --no-fail-fast` → 2134 件すべて通過）。
  絞りの理由だった WU に属さない run の 2 つの差（planner run の role・`seq`、計画を持たない task の worker run の `seq`）は、依存先の
  task で replay が writer と同じ値を作るようになって消えていた。直す差が無かったので、本体のコードは変えていない。
- 全件の比較が効いていることは、依存先の task の replay の直しを一時的に戻して確かめた（下の「検査が差を拾うことの確認」。119 件が
  新しい run の assert で落ちた。commit はしていない）。

## 実装前 brief

1. 根本原因: 共有の replay の一致の検査が `wu_run_replay_mismatches` で WU に属さない run の差を捨てていた。絞りを入れた時点（task
   01M9MYR739890D1XF7VD3RYNTA）では WU に属さない run に replay と DB の既知の差が 2 つあり、全件で比べると 113 件が落ちたため。
   2 つの差は依存先の task で直ったが、絞りが残っていたので、WU に属さない run の行に新しい差が出ても木・決定・計画の試験では検出できない。
2. 責務 owner: task-dispatch の試験の共有の helper `tree::assert_replay_is_clean`（`dispatcher/tests/tree.rs`）と、同じ範囲を使う
   `tree_branches.rs` の `assert_replay_is_clean`、`tree_decisions/needed_before_hold.rs` の `assert_replay_is_clean_but`。
3. 既存の再利用先: `task_ops::replay::check_and_apply_execution` の 2 つ目の戻り値（run の差の全件。全欄）。celeris `delivery/tests.rs` の
   `assert_replay_is_clean` は既に全件で `runs.is_empty()` を見ている。
4. 選択肢: (A) helper を「全件を返す」名前（例: `run_replay_mismatches`）に変えて残す。(B) helper を消し、呼び出しが run の差の全件に
   assert を当てる。(B) を採った。絞りを外した helper は入力をそのまま返す関数で、残すと何かを絞っているように読めるため。
   「後継の helper」は全件を比べる `tree::assert_replay_is_clean`（doc に run の行の規則と例外を置かない理由を書いた）。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: `tree::wu_run_replay_mismatches` の関数と doc、`tree_branches.rs`・`needed_before_hold.rs` からの呼び出し、
   `tree_branches.rs` の doc の「WU に属す run の行」「既知の差を比べない理由」、`tree.rs` の `assert_replay_is_clean` の doc の
   「`runs` の表は WU に属す run だけを比べる」。消した helper の名を挙げていた試験の doc 2 か所（下の「変えた file」）。
7. 不変条件: replay は全ての run（WU に属す run、planner run、計画を持たない task の worker run、reviewer run）の行を DB と同じに作る
   （全欄）。上の 3 つの helper を使う試験（task-dispatch の試験の file 22 個、helper の呼び出し 139 か所）が守る。

## 全件で比べた結果

- 提出前の作業ツリー（commit「replay-all-runs: …」の内容）で `cargo nextest run -p task-dispatch --no-fail-fast` → **exit 0**、
  `2134 tests run: 2134 passed (7 slow), 0 skipped`（試験 305 秒、build を含め 8 分 38 秒）。
- 出た差: 0 件。直した箇所: 無し。直せない差: 無し。例外・差を捨てる処理・assert を弱める変更は足していない。

## 検査が差を拾うことの確認（commit しない一時の変更）

`crates/task-ops/src/replay.rs` の `RunSeqs::start` に、依存先の task の直しを戻す 2 か所の変更を一時的に当てた（planner run の role を
`Worker` に、計画を持たない task の worker run の `seq` を `self.worker + 1` から `self.worker` に）。helper を使う 16 の試験 module に
絞って流した:

```
cargo nextest run -p task-dispatch --no-fail-fast -E 'test(/::(cluster_job_wait|finished_plan|human_gates|nontree_decision_scope|nontree_decisions|planner_budget|planner_supply|stage_reopen|tree|tree_approval|tree_branches|tree_decisions|tree_gate|tree_kind_change|tree_replan|work_unit_check_failures)::/)'
→ exit 100。192 tests run: 73 passed, 119 failed, 1942 skipped
```

- 落ちた 119 件はすべて新しい run の assert の行（`tree.rs` の `assert_replay_is_clean` 114 件、`tree_branches.rs` の
  `assert_replay_is_clean` 5 件）。出た差は `field: "role", replayed: "worker", stored: "planner"` と `field: "seq"`（replayed 1→stored 2、
  2→3、3→4）だけだった。
- 消した絞りがあれば、この 2 つはどちらも WU に属さない run の差なので捨てられ、119 件は通っていた（絞りの条件は「DB か replay の行に
  `work_unit_id` がある run」）。
- `needed_before_hold.rs` の `assert_replay_is_clean_but` を使う試験（`needed_before_hold_settle_external` の 1 件）は通った。fixture
  （`unit_task_deps::fixture`）は run の行を作らないので、この helper の run の差はもともと空。
- 確認の後に `git checkout -- crates/task-ops/src/replay.rs` で戻した（`git diff --stat` に replay.rs が無いことを確かめた）。

## 変えた file

- `crates/task-dispatch/src/dispatcher/tests/tree.rs`: `wu_run_replay_mismatches` を消し、`assert_replay_is_clean` が run の差の全件に
  assert を当てる。doc に全件を比べること、run の行の規則（ADR-0072 の 2 つの付記）、既存の試験で検出できなかった理由を書いた。
- `crates/task-dispatch/src/dispatcher/tests/tree_branches.rs`: `assert_replay_is_clean` が全件に assert を当てる。doc を合わせた。
- `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs`: `assert_replay_is_clean_but` が全件に assert を当てる。
- `crates/task-dispatch/src/dispatcher/tests/replay_nonwu_runs.rs`・`crates/task-ops/src/replay/tests/nonwu_runs.rs`: 試験の module の doc
  の「既存の試験で検出できない理由」が消した helper の名を挙げていたので、「この試験を足した時点の共有の検査
  （`tree::assert_replay_is_clean`）は WU に属さない run の差を比べなかった」に書き換えた（doc の 1 行ずつ。試験の中身は変えていない）。
  task-ops の file は受け入れ条件 3. の範囲（task-dispatch の試験の helper とその呼び出し）の外だが、消した関数の名を残さないための
  doc の 1 行だけを変えた。
- この記録。

## 変えていないもの

- 本体のコード（試験でない file）、events の形、`runs` の列、migration、config、`docs/`、本番の DB。
- 1 つの試験の中で run の差を捨てている呼び出し（task-dispatch `mod.rs`・`cex_lease_restart.rs`・`work_units.rs`・
  `work_unit_dependency_base.rs`、`review.rs` の `reviewer_only`、task-ops `execution/*tests.rs` ほか）。提案 3 の範囲。
- ADR-0072 の「付記（2026-12-12、WU に属さない run と lease の run 番号）」6. の「変えないもの: … 共有の検査
  `tree::wu_run_replay_mismatches` の絞り（後続の task の範囲）」。その task の時点の記録なので書き換えていない。設計の判断は
  足していないので ADR は足していない。

## 変更（commit の件名）

- `replay-all-runs: 共有の replay の一致の検査が run の差を全件で比べる（WU に属す run への絞り wu_run_replay_mismatches を消す）`
- `replay-all-runs progress: 進捗と提出時の検査`
- `replay-all-runs progress: 提出時の HEAD の検査（test-affected.sh・clippy・fmt）の結果を書く`
- `replay-all-runs progress: commit の件名の一覧に検査の記録の commit を足す`

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

検査の途中で main が 6 commit 進んだ（dagbench の drive の静止。`crates/campaign/src/dagbench/celeris_side.rs`・
`crates/campaign/tests/dagbench_ipc.rs` と進捗 2 つ。この branch の file との重なり 0 件）ので、branch を main に rebase してから流し直した。
以下は rebase の後の HEAD（commit「replay-all-runs progress: …」。この節を書き足した commit は進捗の file だけ）で実行した結果:

```
bash scripts/dev/test-affected.sh                         → exit 0（2443 秒）
  対象: celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・task-dispatch・task-ops・task-worker と web の typecheck+unit
  repo-health: verdict=pass exit=0 findings=742 fail_grade=0 new=0 worsened=0 existing=742、repo_health_gate: all checks passed
  nextest: 7341 tests run: 7341 passed (28 slow), 33 skipped
  web: Test Files 108 passed (108)、Tests 777 passed (777)
  script bundle SKIP: 0 件
cargo clippy --workspace --all-targets -- -D warnings     → exit 0（60 秒）
cargo fmt --all -- --check                                → exit 0（出力 0 行）
sh scripts/dev/progress-index.sh --check                  → exit 0
sh scripts/dev/check-doc-links.sh                         → exit 0
```

- rebase の前の HEAD でも test-affected.sh は exit 0（1337 秒、nextest 7340 passed、web 777 passed、repo health pass）、clippy は exit 0
  （102 秒）、fmt は exit 0 だった。

## 未解決

- 無し（この task の範囲で出た差は 0 件）。依存先の task の「未解決」（v1 の WU の dispatch が gate の写しから行を丸ごと書く、
  `work_unit_continuation_context` の `run_seq`、本番の旧い 3 行）はそのまま残る。

## 提案

1. task 01M9MYR739890D1XF7VD3RYNTA の「提案」3（1 つの試験の中で run の差を捨てている呼び出しを全件の確認に揃える）を別の task で行う。
   WU に属さない run の差が消えたので、`tree::assert_replay_is_clean` と同じ全件の assert に揃えられる見込み（未確認）。
