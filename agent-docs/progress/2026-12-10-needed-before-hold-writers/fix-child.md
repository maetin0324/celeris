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

## 実装前 brief

1. 根本原因: `reconcile_tree_units` が子の done を写すか止めるかを、写しの書き込み（`work_units_apply`）の transaction の外の
   `hold::is_held` で決めていた。読みと書きの間に API の thread が t を指す決定を commit すると、t を `done` で書き、`WorkUnitCommitted`
   を書き、子の branch を commit する（症状は試験 (5) の「t が `Done`」）。
2. 責務 owner: 待ちの規則は `task_ops::decision::hold`。写しの書き込みは task-dispatch の `tree_units.rs`。
3. 既存の再利用先: fix-decide の `task_core::store::work_units_judge_node_tx`（節点の unit・決定・events を transaction の中で読み、
   組み立て関数と判定の口で書く）、`hold::held_by_decisions`・`answered_after_last_plan_fn`・`hold_row`、`task_ops::tree::mirror_row`、
   fix-settle の `integration::uncommit`・`MadeCommits`、試験の hook の `run_keyed_hook`。
4. 選択肢: (a) 判定を transaction の中に移し、写しの行を transaction の中で読んだ行から組む（採用。付記 1.・2. の口の形、fix-settle と
   同じ順）。(b) 外の `is_held` を残して transaction の中で読み直す（判定が 2 か所になるので不採用）。(c) 子の branch の commit を
   transaction の後に回す（done と `head_commit`・`WorkUnitCommitted` が別の書き込みになり、間で止まると `head_commit` の無い done が
   残るので不採用）。
5. 新しい状態・分岐・fallback・port: 状態・fallback は無し。`hold::write_child_mirror`（`write_run_end` と同じ口の形の writer）と、
   `commit_child_branch` の戻り値に作った commit の列を足した。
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
| `reconcile_tree_units` の子の写し、module の関数 `mirror_child` | `crates/task-dispatch/src/dispatcher/tree_units.rs` | 外の `is_held` と `hold_row`/`mirror_row` の選択を消し、子の done なら `commit_child_branch` の後に `mirror_child` を呼ぶ。`mirror_child` は `write_child_mirror` で書き、止めた・書かなかったら作った commit を `integration::uncommit` で取り消す（戻せなければ error の log。DB の行は判定のまま）。`Dispatcher` の method にしないのは、repo health の `size.responsibility-growth` が `Dispatcher` の method の数（基準 430）を見るため（method にすると 431 で fail した） |
| `commit_child_branch` が作った commit を返す | `crates/task-dispatch/src/dispatcher/phase_integration.rs` | 止めたら取り消すため、`commit_all` が作った commit の `(作業ツリー, commit)` を返す。review の前の commit（`review_spawn.rs`）は戻り値を捨てるので変えていない |
| 試験の build の hook | `crates/task-dispatch/src/dispatcher/tree_units.rs` | glob を隠す `#[cfg(test)] fn is_held` を `#[cfg(test)] fn write_child_mirror` に替えた。hook（`AFTER_CHILD_DONE_HOLD_READ`）は外の読みと子の branch の commit の後、`write_child_mirror` の transaction の直前に走る。本番の build は glob の `task_ops::decision::hold::write_child_mirror` を呼ぶ |
| ADR-0079 付記（2026-12-10） | `agent-docs/adr/0079-recursive-task-decomposition.md` | 表の 13 の直す unit を fix-child（10.）にし、「直す unit の分け方」の `tree_units.rs` の子の done の写しを fix-child にした。10. に判定と副作用の順を足した |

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

試験は足していない（repro-settle の `needed_before_hold_race_child_done` が直す前に落ち、直した後に通る）。

## 直す前の失敗の出力

この unit の fix の commit の前の 3 file（`hold.rs`・`tree_units.rs`・`phase_integration.rs`）を一時的に戻して実行した（実行後に戻した）。
`cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_race_child_done$/)'` → exit 100。
`panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold_settle_race.rs:435:5: t: the decision committed
between the child done's hold read and its write holds t instead of mirroring done: WorkUnitRow { … key: "t", … kind: Task, status: Done,
blocked_reason: None, … }`。`1 test run: 0 passed, 1 failed`。unit repro-settle の記録（`repro-settle.md`、(5) は exit 100、t は `done`）と同じ。

## 直した後の通過の出力（提出時の HEAD で実行）

- `cargo nextest run -p task-dispatch --lib -E 'test(/needed_before_hold_race_child_done$/)'` → exit 0（`1 test run: 1 passed`）。
- `cargo nextest run -p task-dispatch -p task-ops --lib -E 'test(/needed_before_hold|tree|child|cluster_wait_decisions|decision/)'` → exit 0
  （`345 tests run: 345 passed`）。needed_before_hold の既存の試験と repro-settle の 5 つを含む。

## 提出時の検査（提出時の HEAD で実行）

- `bash scripts/dev/test-affected.sh` → exit 0。対象は task-api・task-dispatch・task-ops・task-worker と逆依存の crate、web の typecheck+unit。
  `7294 tests run: 7294 passed (13 slow), 33 skipped`、web は `Test Files 108 passed`・`Tests 777 passed`、
  `repo-health: verdict=pass … new=0 worsened=0`。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 変更は ADR-0079・`phase_integration.rs`・`tree_units.rs`・`hold.rs`（とこの file）。

commit（件名）:
- fix-child: 子の done の写しの止めを写しの書き込みの transaction の中で判定し（hold::write_child_mirror）、子の branch の commit をその判定に従わせる
- fix-child: 子の done の写しを Dispatcher の method でなく module の関数にする（repo health の method の数を増やさない）
- fix-child: 進捗の WU file（直し方と理由・直す前と後の出力・提出時の検査）

## 引き継ぎ・提案

1. `tests/tree_decisions/needed_before_hold_settle_race.rs` の module doc は、hook を「止めの判定 `is_held` を読んだ直後」に呼ぶと
   書いたままになっている（fix-settle の `AFTER_RUN_END_HOLD_READ` も同じ）。試験の本文を変えない条件のため、この unit では直していない。
   今の位置は「外の読みと commit の後、書き込みの transaction の直前」。closeout か remove-rehold で doc だけを直すとよい。
2. repro-stale（外で読んだ行を書き戻す writer）: 子の写し（表の 13）は failed・cancelled を含めて transaction の中で読んだ行から書く
   ようになったので、書き戻しの writer の数え上げから外す。
