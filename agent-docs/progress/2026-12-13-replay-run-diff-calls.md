---
title: 1 つの試験の中で replay の run の差を捨てていた呼び出しを、共有の検査か全件の確認に揃える
tasks: [01M9P4WHKPZSEK6H71YPHPH84D]
status: done
updated: 2026-12-13
---
# 1 つの試験の中で replay の run の差を捨てていた呼び出しを、共有の検査か全件の確認に揃える

完了日: 2026-12-13

依頼は人（rmaeda）の決定（運用者が 2026-12-12T22:03:27Z に取り次いだ chat message 01M9P4H8H60959BWATEYNCGN3Q）。中身は task
01M9MYR739890D1XF7VD3RYNTA の進捗 [2026-12-12-replay-parallel-wu-run-rows](2026-12-12-replay-parallel-wu-run-rows.md) の「提案」3。
依存先の提案 2 の task 01M9P4WHKEXK5W06MBXA7KDV3D（進捗 [2026-12-13-replay-check-all-run-rows](2026-12-13-replay-check-all-run-rows.md)。
共有の `tree::assert_replay_is_clean` が run の差を全件で比べる）の commit は base に含まれている（main を取り込む必要は無かった）。
基準は `git merge-base HEAD main`。

## 結論

- base で run の差を捨てていた呼び出しは 30 か所（下の表）。`check_and_apply_execution` の 2 番目の戻り値（run の差）を `_`・`_runs`
  で受ける 21 か所、戻り値を受けない 2 か所、run の差を task・role・欄で絞るか空の run を渡す 5 か所、壊した行の差を「空でない」
  「含む」でしか見ない 2 か所。
- すべてを、共有の `tree::assert_replay_is_clean`（task-dispatch）か、run の差の全件への assert（`is_empty`、または壊した行の差と
  完全に一致）に揃えた。task-ops では `race_tests.rs` の `assert_replay` に run の差の確認を足し、同じ中身の写しだった
  `replan_stale_tests.rs` の `assert_replay` を消してそれを使う形にした。
- 揃えた後に出た差は 0 件（task-dispatch 2134 件、task-ops 692 件がすべて通過）。直した本体のコードは無い。例外・差を捨てる処理・
  assert を弱める変更は足していない。
- 揃えた確認が差を拾うことは、replay の run の `seq` を一時的にずらす変異で確かめた（下の「変異での確認」。base の試験では通る
  12 件が、揃えた試験では落ちる）。
- ついでに見つけた事実: `needed_before_hold_settle_race.rs` の `assert_repair_replays` は、fixture が「work unit の `seq` と `main` の
  `status` に差を出す」ことを理由に work unit の差を repair の行の 2 欄に絞っていたが、今の main ではこの差は出ない（一時の probe で
  全件の assert を当てて 6 件が通過）。この helper も共有の検査に置き換えた（2 つ目の commit）。

## 実装前 brief

1. 根本原因: 1 つの試験の中で replay と DB を突き合わせる呼び出しが、`check_and_apply_execution` の run の差を捨てるか絞っていた。
   多くは、WU に属さない run に replay と DB の既知の差があった頃（task 01M9MYR739890D1XF7VD3RYNTA・01M9P4WHK7NAHD3B8HT09QRS8R の前）に
   書かれた。差が直った今も呼び出しが捨てているので、その試験の run の行に新しい差が出ても検出できない。
2. 責務 owner: 各試験の file の replay の確かめ（試験の中の helper と呼び出し）。共有の検査は task-dispatch の
   `tree::assert_replay_is_clean`（`dispatcher/tests/tree.rs`）。task-ops には共有の helper が無く、`execution/race_tests.rs` の
   `assert_replay`・`replan_stale_tests.rs` の `assert_replay`（写し）・`external_deps_tests.rs` の `assert_replay_is_clean` がある。
3. 既存の再利用先: `tree::assert_replay_is_clean`（task・work unit・計画・run の行の全件・決定）。`check_and_apply_execution` の
   run の差（全欄）。
4. 選択肢: (A) 各呼び出しに `assert!(runs.is_empty())` を足す。(B) 試験の replay の確かめ全体を共有の検査に置き換える。
   task-dispatch で replay の一致を確かめるだけの呼び出しは (B)（同じ中身の helper を増やさない）。壊した行を検出する試験
   （差が出ることを期待する）は (A)（壊していない表の差が空であること、または壊した行の差と完全に一致すること）。task-ops は
   共有の helper が無いので (A)。同じ `execution` の下の 2 つの写しは 1 つにした。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: run の差を捨てる・絞る試験の helper（`replay_repair_rows.rs` の `replay_diffs`・`run_diffs`、`review.rs` の
   `reviewer_only`、`token_budget.rs` の `assert_runs_replay_clean`、`needed_before_hold.rs` の `unit_replay_mismatches`・
   `assert_replay_is_clean_but`、`needed_before_hold_settle_race.rs` の `assert_repair_replays`、`replan_stale_tests.rs` の
   `assert_replay`）と、`review.rs`・`replay_parallel_wu_runs.rs` の古くなった注記（「worker run の `seq` に既知のずれがある」
   「共有の検査は run の差を捨てる」）。
7. 不変条件: replay は全ての run の行（WU に属す run、planner run、計画を持たない task の worker run、reviewer run）を DB と全欄で
   同じに作る（ADR-0072 の付記〈2026-12-12、並列 WU の run〉〈2026-12-12、WU に属さない run と lease の run 番号〉）。下の表の試験が
   それぞれの場面で確かめる。既存の試験で検出できなかった理由は、これらの試験がその場面の run の差を捨てていたこと。

## run の差を捨てていた呼び出しの一覧（base の file と行）と揃え方

行は base（`git merge-base HEAD main`）の行番号。「共有」は `tree::assert_replay_is_clean(&store)` への置き換え。

### task-dispatch（`crates/task-dispatch/src/dispatcher/tests/`）

| file:行 | 捨てていたもの | 揃え方 |
| --- | --- | --- |
| `mod.rs:2645`（`run_three_independent_units`） | `_runs` | 共有 |
| `cex_lease_restart.rs:1028` | `_runs` | 共有 |
| `work_units.rs:1273`（`pause_after_design_blocks_with_awaiting_human`） | `_runs` | 共有（直前の `replay::replay` の確かめも共有に含まれる） |
| `work_unit_dependency_base.rs:87` | `_runs` | 共有 |
| `work_unit_dependency_base.rs:235` | `_runs` | 共有 |
| `tree.rs:1108`（索引を壊す試験） | `(wu, _, _, _)` | run・計画の差が空（壊したのは work unit の行だけ） |
| `tree.rs:1126`（`--apply`） | `(_, _, _, applied)` | 戻り値の work unit・run・計画の差が空 |
| `tree_branches.rs:379`（索引を壊す試験） | `(wu, _, _, _)` | run・計画の差が空 |
| `tree_branches.rs:384`（`--apply`） | 戻り値を受けない | `rewritten` が 1、戻り値の work unit・run・計画の差が空 |
| `tree_decisions/needed_before_hold.rs:1639`（`unit_replay_mismatches`） | `_runs` | `assert_replay_is_clean_but` と 1 つにした `assert_replay_is_clean_but_units`: task・計画・run の行の全件・決定が空、work unit の差だけを返す。fixture の直後（基準）にも run の差を確かめる |
| `tree_decisions/needed_before_hold_settle_race.rs:505`（`assert_repair_replays`） | `_runs`（と計画の差、work unit の差の大半） | 共有（「ついでに見つけた事実」） |
| `replay_repair_rows.rs:25`（`replay_diffs`） | `_runs`（run の差は別の `run_diffs` で確かめていた） | `replay_diffs`・`run_diffs` を消し、共有に置き換えた |
| `replay_nonwu_runs.rs:26`（`run_diffs`） | 他の task の run の差（`.filter(\|m\| m.task_id == task_id)`） | 絞りを外した（store の全 task） |
| `replay_parallel_wu_runs.rs:26`（`task_run_diffs`） | 同上 | 絞りを外し、名を `run_diffs` にした。古い注記を「この試験を足した時点の」に直した |
| `review.rs:534`（`reviewer_run_usage_is_recorded_in_the_runs_index_and_survives_replay_check`） | reviewer 以外の run（`reviewer_only`）。work unit は DB 同士を比べていた | 共有。古い注記（worker run の `seq` の既知のずれ）を消した |
| `token_budget.rs:93`（`assert_runs_replay_clean`） | `usage`・`status` 以外の欄と、replay にだけある行 | 関数を消し、4 か所の呼び出しを共有に置き換えた |

### task-ops（`crates/task-ops/src/`）

| file:行 | 捨てていたもの | 揃え方 |
| --- | --- | --- |
| `execution/race_tests.rs:252`（`assert_replay`） | `_runs` | run の差が空。`pub(super)` にして `replan_stale_tests.rs` も使う |
| `execution/replan_stale_tests.rs:172`（`assert_replay`） | `_runs` | 写しを消し、`race_tests::assert_replay` を使う |
| `execution/replan_repair_tests.rs:193`（`replay_diffs`） | `_runs` | 戻り値に run の差（5 番目）を足し、競合の前（全て空）と (c) で空を確かめる |
| `execution/tests.rs:571` | `(wu_mm, _, plan_mm, _)` | run の差が空 |
| `replay/tests.rs:912`（`check_and_apply_execution_fixes_a_corrupted_index`） | `!run_mm.is_empty()` だけ | run の差が壊した `r1` の `status` の 1 件と完全に一致 |
| `replay/tests.rs:1037` | `(_, _, plan_mm, applied)` | work unit・run の差も空 |
| `replay/tests.rs:1222`（索引を壊す） | `(wu_mm, _, _, _)` | run・計画の差が空 |
| `replay/tests.rs:1227`（`--apply`） | 戻り値を受けない | `rewritten` が 1、戻り値の差が空 |
| `replay/tests.rs:1228`（再 check） | `(wu_mm, _, _, applied)` | run・計画の差も空 |
| `replay/tests.rs:1369` | `diff_execution(…, &[], &[])`（run を比べない） | replay の run と DB の run を渡し、run の差が空 |
| `replay/tests.rs:1721`（索引を壊す） | `(wu_mm, _, _, _)` | run・計画の差が空 |
| `replay/tests.rs:1734`（`--apply`） | `(wu_mm, _, _, applied)` | run・計画の差も空 |
| `replay/tests/apply_held.rs:131` | `(wu_mm, _, _, _)` | run の差が空 |
| `replay/tests/apply_held.rs:210` | run の差に `r-orphan` を「含む」（`.any`） | run の差が `r-orphan` の `presence` の 1 件と完全に一致 |

### 変えていない replay の呼び出し（差の比較でないもの）

- `rebuild_work_units_and_runs` で replay の行そのものを期待値と比べる試験（`replay/tests/implicit_main.rs`・`nonwu_runs.rs`・
  `parallel_wu_runs.rs`、`replay/tests.rs` の 778・1454・1674 行、`replay_repair_rows.rs` の 53・217 行）。DB の行との差を作らない
  （`implicit_main.rs` は store を使わない）か、全件の差（`diff_execution` に全 run を渡す、または共有の検査）を別に確かめている。
- 既に全件を見ていた呼び出し: `tree.rs:210`・`tree_branches.rs:248`（共有の検査とその写し）、`external_deps_tests.rs:179`、
  `execution/tests.rs` の 632 行ほか 6 か所、`replay/tests.rs` の 930・953・1054・1077・1107・1207 行、`apply_held.rs:141`、
  celeris `delivery/tests.rs:2321`、task-api `tests/tree_adopt.rs:131`。celerisctl `commands/replay.rs` は本体（全件を出す）。

## 揃えた後に捨てている呼び出しが残っていないこと（git grep）

提出時の HEAD と base で同じ command を流した（`REV` は `git merge-base HEAD main` か `HEAD`）:

```
# (a) check_and_apply_execution の 2 番目（run の差）を _ / _xxx で受ける呼び出しの数
git grep -h -B1 -E 'check_and_apply_execution\(' $REV -- crates | grep -cE 'let \(\s*[a-z_]+\s*,\s*_[a-z_]*\s*,'
  base → 21、HEAD → 0
# (b) 戻り値を受けない呼び出し（呼び出しの行に let が無く、前の行が `=` で終わらない。doc の行・use を除く）
  base → 2 行（tree_branches.rs:384、replay/tests.rs:1227）、HEAD → 0 行
# (c) 空の run を渡す・run の差を task / role で絞る・欄を絞る helper
git grep -nE 'diff_execution\([^)]*&\[\], *&\[\]\)|&reviewer_only\(|\.filter\(\|m\| m\.task_id == task_id\)|fn assert_runs_replay_clean|fn wu_run_replay_mismatches|fn unit_replay_mismatches' $REV -- crates | wc -l
  base → 7（review.rs の 2 行、replay_nonwu_runs.rs・replay_parallel_wu_runs.rs の filter、token_budget.rs・needed_before_hold.rs の
  helper、replay/tests.rs:1369）、HEAD → 0
```

(b) の command の全文（bash）:

```
git grep -n -E 'check_and_apply_execution\(' $REV -- crates ':!crates/task-ops/src/replay.rs' | grep -vE '///|//!' |
  while IFS=: read -r r f n rest; do body=$(git show "$REV:$f"); prev=$(echo "$body" | sed -n "$((n-1))p");
    cur=$(echo "$body" | sed -n "${n}p");
    if ! echo "$cur" | grep -qE 'let |= *(task_ops::replay::|crate::replay::)?check_and_apply_execution|^ *(pub )?use |check_and_apply_execution,'; then
      if ! echo "$prev" | grep -qE '= *$'; then echo "$f:$n:$cur"; fi; fi; done
```

HEAD の `check_and_apply_execution` の呼び出し 38 か所（本体の `replay.rs` を除く。試験 37 か所と celerisctl 1 か所）は、2 番目の戻り値をすべて名前
（`runs`・`run_mm`・`run_mismatches`）で受け、`is_empty` か完全一致の assert に当てる（celerisctl は表示と終了コード）。

## 揃えて出た差

- 0 件。`cargo nextest run -p task-dispatch --no-fail-fast` → exit 0、`2134 tests run: 2134 passed (7 slow), 0 skipped`。
  `cargo nextest run -p task-ops --no-fail-fast` → exit 0、`692 tests run: 692 passed, 1 skipped`（どちらも 1 つ目の commit の内容で実行）。
- 2 つ目の commit の後: `cargo nextest run -p task-dispatch -E 'test(/needed_before_hold_settle_race::/)'` → exit 0、`6 passed`。
- 直せない差: 無し。

## 変異での確認（commit しない一時の変更）

`crates/task-ops/src/replay.rs` の `RunSeqs` に、reviewer 以外の run の行の `seq` を 1 ずらす変異を一時的に当てた（planner run・
WU の run・計画を持たない task の worker run と、`dispatch` の遷移が既にある行に当てる `seq`）。変えた試験の module に絞り、
base の試験の file（`git checkout $(git merge-base HEAD main) -- <変えた 19 file>`）と揃えた試験の file で同じ command を流した:

```
cargo nextest run -p task-dispatch --no-fail-fast -E 'test(/::(cex_lease_restart|work_units|work_unit_dependency_base|tree|tree_branches|needed_before_hold|needed_before_hold_settle_race|replay_repair_rows|replay_nonwu_runs|replay_parallel_wu_runs|review|token_budget)::/)'
  base の試験 → exit 100、162 tests run: 122 passed, 40 failed
  揃えた試験 → exit 100、162 tests run: 111 passed, 51 failed
cargo nextest run -p task-ops --no-fail-fast -E 'test(/::(race_tests|replan_stale_tests|replan_repair_tests|tests|apply_held)::/)'
  base の試験 → exit 100、646 tests run: 640 passed, 6 failed
  揃えた試験 → exit 100、646 tests run: 639 passed, 7 failed
```

- base で落ちた試験はすべて揃えた試験でも落ちた。揃えた試験でだけ落ちたのは 12 件（base では run の差を捨てていたので通っていた）:
  task-dispatch の `cex_lease_restart::cex_two_parallel_work_unit_runs_finishing_in_one_tick_lose_no_update`、
  `review::reviewer_run_usage_is_recorded_in_the_runs_index_and_survives_replay_check`、`token_budget` の 4 件
  （`failed_reviewer_run_records_usage`・`question_run_records_usage`・`token_budget_exhausted_no_continuation_or_review`・
  `token_budget_stops_run_midway`）、`needed_before_hold_settle_race::needed_before_hold_race_run_end_repair_untrusted`、
  `work_unit_dependency_base::a_dependent_of_a_unit_that_committed_on_the_task_branch_dispatches`、`work_units` の 3 件
  （`pause_after_design_blocks_with_awaiting_human`・`three_independent_units_run_in_parallel_and_integrate`・
  `two_parallel_units_at_a_time_when_the_limit_is_two`）、task-ops の `replay::tests::check_and_apply_execution_fixes_a_corrupted_index`。
- 変異で落ちなかった揃えた呼び出しは、その時点の store に変異が変える run（reviewer 以外）の行が無い fixture だった
  （`race_tests.rs`・`replan_stale_tests.rs`・`replan_repair_tests.rs` は `WorkerStarted` も runs の行も作らない。
  `work_unit_dependency_base.rs:235` の時点は a が fixture の done、b が準備の失敗で run が無い。`tree.rs` の索引を壊す試験
  `replay_rebuilds_child_links_and_unit_statuses` と `needed_before_hold_settle_external` も、reviewer 以外の run の行が無い）。run の行を
  作る変更が入れば、同じ assert が差を拾う。`tree_branches.rs` の索引を壊す試験 `integration_merges_child_task_branch` は、同じ試験の中の
  共有の検査で base でも落ちた（40 件に入る）。
- 確認の後に `git checkout HEAD -- crates/` で戻した（`git status --short` が空）。

## 変えた file

- task-dispatch の試験（`crates/task-dispatch/src/dispatcher/tests/`）: `mod.rs`・`cex_lease_restart.rs`・`work_units.rs`・
  `work_unit_dependency_base.rs`・`tree.rs`・`tree_branches.rs`・`tree_decisions/needed_before_hold.rs`・
  `tree_decisions/needed_before_hold_settle_race.rs`・`replay_repair_rows.rs`・`replay_nonwu_runs.rs`・`replay_parallel_wu_runs.rs`・
  `review.rs`・`token_budget.rs`。
- task-ops の試験: `execution/race_tests.rs`・`execution/replan_stale_tests.rs`・`execution/replan_repair_tests.rs`・
  `execution/tests.rs`・`replay/tests.rs`・`replay/tests/apply_held.rs`。
- この記録。
- 差分は 19 file、135 行の追加・189 行の削除（記録を除く。`git diff --stat $(git merge-base HEAD main) HEAD`）。

## 変えていないもの

- 本体のコード（試験でない file）、events の形、`runs` の列、migration、config、`docs/`、ADR、本番の DB。
  `git diff --name-only $(git merge-base HEAD main) HEAD | grep -vE '/tests/|_tests\.rs$|/tests\.rs$|^agent-docs/progress/'` → 0 行。
- `tree_branches.rs` の `assert_replay_is_clean`（共有の検査の写しで、決定の replay を見ない）と、task-ops の
  `external_deps_tests.rs` の `assert_replay_is_clean`（`race_tests::assert_replay` と同じ中身）。どちらも run の差は全件で見ているので
  この task の範囲（run の差を捨てる呼び出し）の外。「提案」に書いた。

## 変更（commit の件名）

- `replay-run-diff-calls: 1 つの試験の中で replay の run の差を捨てていた呼び出しを共有の検査か全件の確認に揃える`
- `replay-run-diff-calls: needed_before_hold_settle_race の repair の replay の確かめを共有の検査に揃える（work unit の欄の絞りは fixture の差が消えて不要）`
- `replay-run-diff-calls progress: 進捗（呼び出しの一覧・揃え方・git grep・変異での確認）`
- `replay-run-diff-calls progress: 提出時の HEAD の検査（test-affected.sh・clippy・fmt）の結果を書く`

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

検査の途中で main が 10 commit 進んだ（credentiald の call_raw の task。`crates/celeris-credentiald/` と進捗・ADR。この branch の file との
重なり 0 件）ので、branch を main に rebase してから流し直した。以下は rebase の後の HEAD（commit「replay-run-diff-calls progress: 進捗…」。
この節を書き足した commit は進捗の file だけ）で実行した結果:

```
bash scripts/dev/test-affected.sh                         → exit 0（1266 秒）
  対象: celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・task-dispatch・task-ops・task-worker と web の typecheck+unit
  repo-health: verdict=pass exit=0 findings=742 fail_grade=0 new=0 worsened=0 existing=742、repo_health_gate: all checks passed
  nextest: 7341 tests run: 7341 passed (30 slow), 33 skipped
  web: Test Files 108 passed (108)、Tests 777 passed (777)
  script bundle SKIP: 0 件
  終わりの rm の own-eval の Permission denied は scratch の後片付けの出力で、exit は 0 のまま
cargo clippy --workspace --all-targets -- -D warnings     → exit 0（70 秒）
cargo fmt --all -- --check                                → exit 0（出力 0 行）
git grep の (a)・(b)・(c)（上の節）                         → 0・0 行・0
git diff --name-only $(git merge-base HEAD main) HEAD | grep -vE '/tests/|_tests\.rs$|/tests\.rs$|^agent-docs/progress/' → 0 行
sh scripts/dev/progress-index.sh --check                  → exit 0
sh scripts/dev/check-doc-links.sh                         → exit 0
```

- rebase の前の HEAD でも test-affected.sh は exit 0（1302 秒、nextest 7341 passed、web 777 passed、repo health pass）、clippy は exit 0
  （109 秒）、fmt は exit 0 だった。

## 未解決

- 無し（この task の範囲で出た差は 0 件）。

## 提案

1. `tree_branches.rs` の `assert_replay_is_clean`（決定の replay を見ない写し）を共有の `tree::assert_replay_is_clean` に置き換える。
   task-ops の `external_deps_tests.rs` の `assert_replay_is_clean` と `execution/race_tests.rs` の `assert_replay` も 1 つにする
   （task-ops の試験に共有の置き場が要る）。どちらも run の差は全件で見ているので、この task では変えていない。
