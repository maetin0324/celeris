---
title: "WU shared: 共有の replay の一致の検査に run の差の検査を足す"
tasks: [01M9MYR739890D1XF7VD3RYNTA]
unit: shared
status: done
updated: 2026-12-12
---
# WU shared: 共有の replay の一致の検査に run の差の検査を足す

完了日: 2026-12-12

共有の `tree::assert_replay_is_clean`（task-dispatch `dispatcher/tests/tree.rs`）は、WU に属す run の行の差が無いことを確かめるように
なった。比べる範囲は DB か replay の行に `work_unit_id` がある run に絞った（新しい helper `tree::wu_run_replay_mismatches`）。run の差を全件
比べると、この helper を使う試験の 113 件が落ちた。差 218 行はすべて WU に属さない run の既知の 2 つの差で、WU に属す run の差は 0 件
だった。本体のコードは変えていない（変えたのは試験の file 5 つとこの記録）。基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: 共有の replay の一致の検査は `check_and_apply_execution` の 2 つ目の戻り値（run の差）を `_runs` で捨てていた。
   並列の WU の run の行の差（WU repro）は、この検査を使う試験では見つからなかった。
2. 責務 owner: 試験の共有の helper `tree::assert_replay_is_clean`（task-dispatch）と、同類の helper（下の表）。
3. 既存の再利用先: `task_ops::replay::check_and_apply_execution`・`rebuild_work_units_and_runs`、`store.runs_for_task`。
   `replay_repair_rows.rs` の `assert_replay_rebuilds_implicit_main` は WU に属さない worker run の `seq` の差を同じ理由で扱っている。
4. 選択肢: (A) run の差を全件比べる。(B) WU に属す run に絞る。(C) 足さない。全件で 113 件が落ちたので (A) は採れない。
   残る差はすべて範囲外の既知の差だったので (B) を採った。
5. 新しい状態・分岐・fallback・port: 無し（試験の helper の関数 1 つ）。
6. 撤去対象: `tree.rs` の古い doc（「`runs` の表は比べない: … 並列 WU の run の `work_unit_id` / `seq` が events から復元しきれない」）。
   この doc は `approve_root_plan` の上に離れて付いていたので、`assert_replay_is_clean` の上に新しい doc を書き、古い doc は消した。
7. 不変条件: WU に属す run の行は replay でも DB と同じ（全欄）。`tree::assert_replay_is_clean` を使う試験 と `tree_branches.rs`・
   `needed_before_hold.rs` の helper を使う試験が守る。

## 試した変更と結果

### 1. 全件の run の差を見る診断（commit しない）

`tree::assert_replay_is_clean` の最後に、run の差を 1 件ずつ次の形で出す assert を一時的に足した: DB の role、replay の role、DB の行の
`work_unit_id` の有無、replay の行の `work_unit_id` の有無、task に WU の行があるか、欄、replayed、stored。

- `cargo nextest run -p task-dispatch --no-fail-fast` → **exit 100**。`2129 tests run: 2016 passed (5 slow), 113 failed, 0 skipped`
  （約 7 分）。113 件すべての panic が診断の assert の行だった（他の assert は落ちていない）。
- 差 218 行（試験ごとの最初の出力で数えた）の内訳:

| run の種類 | 欄 | replayed → stored | 行数 | 試験の数 |
|---|---|---|---|---|
| planner run（WU の行がある task） | `role` | worker → planner | 125 | 97（下の行と合わせて） |
| planner run（WU の行が無い task） | `role` | worker → planner | 6 | （上に含む） |
| planner run（WU の行がある task） | `seq` | worker の通し番号 → planner の行の件数 + 1（例: 3→2、5→1、7→4） | 12 | 7 |
| 計画を持たない task の worker run | `seq` | n → n + 1（1→2 が 50、2→3 が 24、3→4 が 1） | 75 | 46 |
| WU に属す run（DB か replay に `work_unit_id`） | — | — | **0** | 0 |

- どの行も DB と replay の両方で `work_unit_id` が無い。reviewer の run の差は無かった。worker run の `seq` の差はすべて stored =
  replayed + 1 だった（例外 0）。
- 生の一覧（試験名と診断の行）は run の成果物 `shared-diag-run-diffs.tsv` に残した（repo には入れていない）。

### 2. 既知の差の確認

- 計画を持たない task の worker run の `seq`: task の objective が挙げた既知の差（`dispatch_run` の `run_index_start` は `WorkerStarted` を
  積んだ後の `current_run_seq` に 1 を足す）。注記は `review.rs` の `reviewer_run_usage_is_recorded_in_the_runs_index_and_survives_replay_check`
  と `replay_repair_rows.rs` の `assert_replay_rebuilds_implicit_main` にある。
- planner run の `role`・`seq`: objective は名前を挙げていないが、未知の差ではない。ADR-0079「付記: R1b」16. が「planner run の role」を
  既知の差として挙げている。WU fix の記録（`fix.md` の「未解決」）も、replay の planner の run の行が role `worker`、`seq` が worker の
  通し番号のまま（DB は `planner`・planner の行の件数 + 1）であることをコードで確かめている。この task（並列 WU の run）の範囲外で、
  WU の run の結び付きとは関係しない。
- 上の 2 つ以外の差は出なかった。そのため objective の規則どおり、比べる範囲を WU に属す run に絞って helper に足した。

### 3. 採った形（commit した）

- `tree::wu_run_replay_mismatches(store, runs)`（新規、`pub(super)`）: run の差のうち、DB（`runs_for_task`）か replay
  （`rebuild_work_units_and_runs`）の行に `work_unit_id` がある run の差だけを返す。doc に、範囲を絞る理由（上の 2 つの既知の差と
  その根拠）、全件で比べたときの結果（113 件・218 行・WU の run の差 0）、既存の試験で検出できない理由を書いた。
- `tree::assert_replay_is_clean`: `_runs` を捨てず、`wu_run_replay_mismatches` が空であることを確かめる。
- `cargo nextest run -p task-dispatch --no-fail-fast` → **exit 0**、`2129 tests run: 2129 passed (5 slow), 0 skipped`（約 5 分）。

## 同類の helper の扱い

| helper | 扱い | 理由 |
|---|---|---|
| task-dispatch `tree.rs` の `assert_replay_is_clean` | 足した（WU に属す run） | 上の 1〜3。 |
| task-dispatch `tree_branches.rs` の `assert_replay_is_clean` | 足した（WU に属す run。`super::tree::wu_run_replay_mismatches` を使う） | git の木の試験で planner run があるので全件は比べられない。範囲の規則を二重に書かないよう tree の関数を使った。 |
| task-dispatch `tree_decisions/needed_before_hold.rs` の `assert_replay_is_clean_but` | 足した（WU に属す run。`super::super::tree::wu_run_replay_mismatches` を使う） | 同上。work unit の差だけを fixture の基準と比べる helper で、run の差の基準は要らなかった（WU に属す run の差は 0）。 |
| task-ops `external_deps_tests.rs` の `assert_replay_is_clean` | 足した（全件） | 2 試験とも run の行を書かない fixture で、run の差は 0。全件で比べられるので範囲を絞らない（task-dispatch の試験の helper は別 crate から使えず、範囲の規則を写す必要も無い）。 |
| task-api `tests/tree_adopt.rs` の `assert_replay_is_clean` | 足した（全件） | 6 試験とも人の `PUT` と採用だけで run の行を書かず、run の差は 0。理由は上と同じ。 |
| celeris `delivery/tests.rs` の `assert_replay_is_clean` | 変えていない | 既に `runs.is_empty()` を全件で確かめている（例外なし）。 |

- この WU は objective が挙げた共有の helper だけを見た。1 つの試験の中で `check_and_apply_execution` の run の差を捨てている箇所
  （task-dispatch `mod.rs`・`cex_lease_restart.rs`・`work_units.rs`・`work_unit_dependency_base.rs`、task-ops `execution/*tests.rs` ほか）は
  変えていない（「提案」に書いた）。

## 変えた file

- `crates/task-dispatch/src/dispatcher/tests/tree.rs`: `assert_replay_is_clean` に run の差の確認、`wu_run_replay_mismatches` を新規。
  `approve_root_plan` の上に離れて付いていた古い doc を消した。
- `crates/task-dispatch/src/dispatcher/tests/tree_branches.rs`: `assert_replay_is_clean` に run の差の確認と doc。
- `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs`: `assert_replay_is_clean_but` に run の差の確認。
- `crates/task-ops/src/external_deps_tests.rs`、`crates/task-api/tests/tree_adopt.rs`: `assert_replay_is_clean` に `runs.is_empty()`。
- この記録。本体のコード（試験でない file）は変えていない。

## 証拠（commit「replay-wu-runs shared: …」の作業ツリーで実行。基準は `$CELERIS_WU_BASE`）

- `cargo nextest run -p task-dispatch --no-fail-fast` → exit 0、`2129 tests run: 2129 passed (5 slow), 0 skipped`
- `cargo nextest run -p task-ops --no-fail-fast -E 'test(/external_deps/)'` → exit 0、`2 tests run: 2 passed, 690 skipped`
- `cargo nextest run -p task-api --test tree_adopt --no-fail-fast` → exit 0、`6 tests run: 6 passed, 0 skipped`
- `cargo fmt --all -- --check` → exit 0
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（1 分 40 秒）
- `bash scripts/dev/test-affected.sh` → 下の節。

## test-affected.sh（commit「replay-wu-runs shared: 共有の replay の一致の検査…」の作業ツリーで実行）

- `bash scripts/dev/test-affected.sh` → **exit 0**（16 分 47 秒）。対象は celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・
  task-api・task-dispatch・task-ops・task-worker と web の typecheck+unit（task-api・task-ops の変更が web の型の元になるため）。
  - repo health: `verdict=pass exit=0 findings=742 fail_grade=0 new=0 worsened=0 existing=742`、`repo_health_gate: all checks passed`
  - nextest: `7333 tests run: 7333 passed (13 slow), 33 skipped`
  - web: `Test Files 108 passed (108)`、`Tests 777 passed (777)`
  - 終わりの `rm: cannot remove …/own-eval: Permission denied` は scratch の後片付けの出力で、exit は 0 のまま。
- この後に変えたのはこの記録だけ（試験の対象の file は変えていない）。

## 未解決

- WU に属さない run の 2 つの差（planner run の role・seq、計画を持たない task の worker run の seq）は残る。この task の範囲外。

## 提案

- 1 つの試験の中で run の差を捨てている `check_and_apply_execution` の呼び出し（上の一覧）も、`tree::wu_run_replay_mismatches` か
  全件の確認に揃えると、WU の run の行の差を広く見張れる。
