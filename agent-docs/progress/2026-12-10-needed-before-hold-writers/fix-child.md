---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: fix-child
status: done
completed: 2026-12-11
---
# WU fix-child: 子の done の写しの止めを、写しの書き込みの transaction の中で判定する

task 01M9E8CT4T25MBRKH0XPH7MZWT の段 settle の修正の unit。ADR-0079 付記（2026-12-10）3. の表の 13（子の done の写し）を直した。
基準は `$CELERIS_WU_BASE`。設計は ADR-0079 付記（2026-12-10）の 10.（この unit で足した）。

## 結論

- unit repro-settle の `needed_before_hold_race_child_done` が、試験の本文を変えずに通る（直す前は exit 100、直した後は exit 0）。
- 子の done の時点の止めの判定は、写しの書き込みの IMMEDIATE transaction の中の 1 回だけになった（`hold::write_child_mirror`）。
  `reconcile_tree_units` の子の done の写しは transaction の外の `is_held` を呼ばない。`is_held` は子 task の作成の候補選び（表の 17）にだけ残る。
- 子の branch の commit（`commit_child_branch`）は判定に従う。止めた（または何も書かなかった）ら、作った commit を取り消す。
- attempt 2: 前回の run の check の不合格（範囲外の `phase_integration.rs` を変えた・repo health の `size.responsibility-growth` で
  module `crates/task-dispatch/src/dispatcher` の本体の行が 32110 → 32133 に増えた）を直した。`phase_integration.rs` は base のまま。
  写しの行の組み立ては `task_ops::tree::mirror_row`、commit の取り消しは `integration::worktree_heads`・`uncommit_since`（どちらも
  dispatcher の module の外）に置き、dispatcher の module の本体の行は 32110 → 32101、`reconcile_tree_units` は 257 → 247 行になった。

## 実装前 brief

1. 根本原因: `reconcile_tree_units` が子の done を写すか止めるかを、写しの書き込み（`work_units_apply`）の transaction の外の
   `hold::is_held` で決めていた。読みと書きの間に API の thread が t を指す決定を commit すると、t を `done` で書き、`WorkUnitCommitted`
   を書き、子の branch を commit する（症状は試験 (5) の「t が `Done`」）。
2. 責務 owner: 待ちの規則は `task_ops::decision::hold`。写しの書き込みは task-dispatch の `tree_units.rs`。
3. 既存の再利用先: fix-decide の `task_core::store::work_units_judge_node_tx`（節点の unit・決定・events を transaction の中で読み、
   組み立て関数と判定の口で書く）、`hold::held_by_decisions`・`answered_after_last_plan_fn`・`hold_row`、`task_ops::tree::mirror_row`、
   fix-settle の `integration::uncommit`・`MadeCommits`、`integration::commit_all`・`rev_parse`、試験の hook の `run_keyed_hook`。
4. 選択肢: (a) 判定を transaction の中に移し、写しの行を transaction の中で読んだ行から組む（採用。付記 1.・2. の口の形、fix-settle と
   同じ順）。(b) 外の `is_held` を残して transaction の中で読み直す（判定が 2 か所になるので不採用）。(c) 子の branch の commit を
   transaction の後に回す（done と `head_commit`・`WorkUnitCommitted` が別の書き込みになり、間で止まると `head_commit` の無い done が
   残るので不採用）。
5. 新しい状態・分岐・fallback・port: 状態・fallback は無し。`hold::write_child_mirror`（`write_run_end` と同じ口の形の writer）、
   `integration::worktree_heads`・`uncommit_since`（commit の前の HEAD を控え、done を写さなかったら 1 つ先に進んだ worktree だけを
   `uncommit` で戻す）を足した。`commit_child_branch`（`phase_integration.rs`。この unit の範囲の外）は変えていない。作った commit を
   返さないので、作ったかどうかは HEAD の差で見る。
6. 撤去対象: 子の done の写しの `is_held` の呼び出しと、`hold_row`・`mirror_row` を外で選ぶ分岐。試験の build だけの hook つきの
   `fn is_held`（`write_child_mirror` の hook つきの同名の関数に替えた）。
7. 不変条件: 子の done の写しの読みと書きの間に t を指す決定が commit されても、写しの直後に t は `blocked(decision)`（`running` からの
   止めの遷移 1 つ）で、`WorkUnitCommitted` が無く、依存する z は `pending`。答えると `done` に戻り、replay は DB と一致する
   （`needed_before_hold_race_child_done`）。

## 直し方と理由

| 変更 | file | 理由 |
|---|---|---|
| `hold::write_child_mirror` | `crates/task-ops/src/decision/hold.rs` | 規則の owner は `hold`。1 つの `write_tx` で `work_units_judge_node_tx` に通す。組み立て関数は transaction の中で読んだ unit のうち、`running` で同じ `child_task_id` を持つ行から呼び出し側の写し（`mirror_row` と `head_commit`・`base_commit`・`WorkUnitCommitted`）を組む（無ければ何も書かない）。判定の口は写しが `done` のときだけ `held_by_decisions`（`is_held` と同じ規則）で判定し、待ちがあれば読んだ行を `hold_row` で `running` から止める。止めた・写した・書かなかったを返す。規則を task-dispatch に写さない |
| `is_held` の doc、module doc | 同上 | `is_held` は子 task の作成の候補選びだけに使う、と書き直した |
| `reconcile_tree_units` の子の写し | `crates/task-dispatch/src/dispatcher/tree_units.rs` | 外の `is_held` と `hold_row`/`mirror_row` の選択を消した。子の done なら子の git の worktree の HEAD を控え（`worktree_heads`）、`commit_child_branch` で commit し、`write_child_mirror` で書く。止めた・書かなかったら `uncommit_since` で作った commit を取り消す（戻せなければ error の log。DB の行は判定のまま）。`Dispatcher` の method も module の関数も足さない（repo health の `size.responsibility-growth`: `Dispatcher` の method の数 430、dispatcher の module の本体の行 32110 を増やさない） |
| `mirror_row` が子の commit を受ける | `crates/task-ops/src/tree.rs` | 子の branch・HEAD・基点を受け、あれば `head_commit`・`base_commit` と `WorkUnitCommitted` を足した行と events を返す。今まで `reconcile_tree_units` が外で足していた組み立てを、写しの行の owner に寄せた（dispatcher の module の行を増やさない） |
| `worktree_heads`・`uncommit_since` | `crates/task-dispatch/src/integration.rs` | git の操作の owner。`worktree_heads` は task の git の worktree の HEAD の列、`uncommit_since` はその後に HEAD が 1 つ先に進んだ worktree を `uncommit`（`git reset --mixed <commit>^`、作業ツリーの中身は変えない）で戻し、1 つ先でない worktree は戻さずに `Err` に挙げる |
| 試験の build の hook | `crates/task-dispatch/src/dispatcher/tree_units.rs` | glob を隠す `#[cfg(test)] fn is_held` を `#[cfg(test)] fn write_child_mirror` に替えた。hook（`AFTER_CHILD_DONE_HOLD_READ`）は外の読みと子の branch の commit の後、`write_child_mirror` の transaction の直前に走る。本番の build は glob の `task_ops::decision::hold::write_child_mirror` を呼ぶ |
| 試験 `child_mirror_commit_is_undone_only_when_one_commit_was_made` | `crates/task-dispatch/src/integration/tests.rs` | 下の「足した試験」 |
| ADR-0079 付記（2026-12-10） | `agent-docs/adr/0079-recursive-task-decomposition.md` | 表の 13 の直す unit を fix-child（10.）にし、「直す unit の分け方」の `tree_units.rs` の子の done の写しを fix-child にした。10. に判定と副作用の順（HEAD を控えて取り消す形）を足した |

副作用の扱い: 写しの前に走る副作用は子の worktree の commit（`commit_child_branch`）だけ。子の branch の取り込み（統合）は写しの後の段の
統合が行い、写しの前には走らない。commit は `head_commit` のために書き込みの前に作り、`head_commit`・`base_commit`・`WorkUnitCommitted`
は写しの行にだけ入れる。今までは外の判定が止めないときだけ commit した。今は transaction の判定が止めた・書かなかったときに取り消すので、
止めたときの結果（branch の HEAD は commit の前のまま、変更は未 commit で残る）は今までと同じ。答えで `running` に戻った後の照合が、
同じ変更をもう一度 commit して写す。

変えていないもの: 待ちの規則の意味（付記 2026-12-09 6.: 子の done の時点で待ちがあれば done を写さず `running` から止め、
`child_task_id` を保ち、`head_commit`・`base_commit`・`WorkUnitCommitted` を書かない。解放は `running` に戻す）。子の failed・cancelled の
写しの行き先、基盤の失敗の作り直し（`handle_child_infra_failure`）、子 task の作成（表の 17）、依存の昇格（`promote_newly_ready`）。
新しい task・WU の状態、event の種類、DB の列は足していない。store・高 risk の path class の file は変えていない。
子の failed・cancelled の写しも同じ書き込みを通るので、transaction の中で読んだ行が `running` で同じ子を持たなければ書かない
（付記 1. の「外で読んだ行を書く行の元にしない」）。

足した試験: `integration::tests::child_mirror_commit_is_undone_only_when_one_commit_was_made`。守る不変条件は「止めた子の branch に
commit が残らず（HEAD は控えた基点のまま）、残った変更は作業ツリーに未 commit で残る。commit を作らなかった worktree には触れず、
1 つ先でない worktree は戻さない」。既存の試験で検出できない理由: repro-settle の `needed_before_hold_race_child_done` は DB の行と
events だけを見て git を見ない。その fixture の子は review の前の commit（`review_spawn.rs` の `commit_child_branch`）で変更を commit 済みで、
写しの前の commit が空になるので、取り消しが無くても通る。重複の fixture を作らないように、既存の `make_child` を新しい
`child_worktree`（`LocalWorktree` を返す）の上に置いた。

## 直す前の失敗の出力

この unit の変更の前の file（`tree_units.rs`・`hold.rs`・`tree.rs`・`integration.rs`・`integration/tests.rs`）を、fix-settle の最後の commit
（件名「fix-settle: 進捗の WU file（直し方と理由・直す前と後の出力・提出時の検査）」。この unit の base の内容）の版に一時的に戻して
実行した（`git checkout <その commit> -- …`。実行後に戻した）。
`cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_race_child_done$/)'` → exit 100。
`panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_settle_race.rs:435:5: t: the decision committed
between the child done's hold read and its write holds t instead of mirroring done: WorkUnitRow { … key: "t", … kind: Task, status: Done,
blocked_reason: None, … head_commit: Some(…) … } [(Running, Done, "child_done")]`。`1 test run: 0 passed, 1 failed`。unit repro-settle の
記録（`repro-settle.md`、(5) は exit 100、t は `done`）と同じ。

## 直した後の通過の出力（提出時の HEAD で実行）

- `cargo nextest run -p task-dispatch -E 'test(child_mirror_commit_is_undone) | test(merge_candidate) | test(child_task_branches) | test(cargo_lock) | test(needed_before_hold_race_child_done)'`
  → exit 0（`15 tests run: 15 passed`）。`needed_before_hold_race_child_done` は本文を変えずに通る。
- `cargo nextest run -p task-dispatch -p task-ops -E 'test(needed_before_hold) | test(tree) | test(mirror) | test(child)'` → exit 0
  （`292 tests run: 292 passed`）。needed_before_hold の既存の試験と repro-settle の 5 つを含む。

## 提出時の検査（提出時の HEAD で実行）

- `bash scripts/dev/test-affected.sh` → exit 0。対象は celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・task-dispatch・task-ops・
  task-worker と web の typecheck+unit（task-ops の変更のため）。`7295 tests run: 7295 passed (11 slow), 33 skipped`、web は `Test Files 108 passed`・
  `Tests 777 passed`、`repo-health: verdict=pass … new=0 worsened=0`。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base "$CELERIS_WU_BASE" --head worktree --policy-version 1` → verdict=pass、
  fail 級 0。`size.responsibility-growth` の module `crates/task-dispatch/src/dispatcher` の本体の行は 32110（base）→ 32101、
  `Dispatcher::reconcile_tree_units` は 257 → 247 行、`Dispatcher` の method の数は 430 のまま。
- 範囲の check（計画の check と同じ command。`sh "$CELERIS_WU_SCOPE_PATHS"` の path を許す path の正規表現で引く）→ 範囲外 0。変更は
  ADR-0079・この file・`tree_units.rs`・`integration.rs`・`integration/tests.rs`・`hold.rs`・`tree.rs`。

commit（件名）:
- fix-child: 子の done の写しの止めを写しの書き込みの transaction の中で判定し（hold::write_child_mirror）、子の branch の commit をその判定に従わせる
- fix-child: 子の done の写しを Dispatcher の method でなく module の関数にする（repo health の method の数を増やさない）
- fix-child: 進捗の WU file（直し方と理由・直す前と後の出力・提出時の検査）
- fix-child: phase_integration.rs を base に戻し、写しの行を tree::mirror_row、commit の取り消しを integration::worktree_heads・uncommit_since に置く（範囲の check と dispatcher の module の行）
- fix-child: 進捗の WU file を attempt 2 の形と提出時の検査に直す

## 引き継ぎ・提案

1. `tests/tree_decisions/needed_before_hold_settle_race.rs` の module doc は、hook を「止めの判定 `is_held` を読んだ直後」に呼ぶと
   書いたままになっている（fix-settle の `AFTER_RUN_END_HOLD_READ` も同じ）。試験の本文を変えない条件のため、この unit では直していない。
   今の位置は「外の読みと commit の後、書き込みの transaction の直前」。closeout か remove-rehold で doc だけを直すとよい。
2. repro-stale（外で読んだ行を書き戻す writer）: 子の写し（表の 13）は failed・cancelled を含めて transaction の中で読んだ行から書く
   ようになったので、書き戻しの writer の数え上げから外す。
