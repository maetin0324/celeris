---
title: WU の完了処理の commit・取り消し・検査の前の基点・write-set の git を tick の外の worker へ（ADR tick-git-nfs-stall §30）
tasks: [01M9XWG8KAMGRJYKKA1124WN9A]
status: done
updated: 2026-12-17
---
# WU の完了処理の commit・取り消し・検査の前の基点・write-set の git を tick の外の worker へ（ADR tick-git-nfs-stall §30）

完了日: 2026-12-17（提出。完了の判定は reviewer）

起点: [2026-12-15-offtick-rest](2026-12-15-offtick-rest.md) の「提案」1。人（rmaeda）が 2026-12-15 22:11Z に起票すると決め、CoS が (f)・(g)・(h) に
分けた。この task は (h)（WU の完了処理）。(g)（[2026-12-16-phase-integration-offtick](2026-12-16-phase-integration-offtick.md)）と 01M9X57WCTJP
（[2026-12-16-repair-rollback-offtick](2026-12-16-repair-rollback-offtick.md)、巻き戻し待ち）の完了の後に走った。設計は ADR
[tick-git-nfs-stall](../adr/2026-12-13-tick-git-nfs-stall.md) §30。

## 結論

- WU の done の commit は、確定の段が何も書かずに起こす tick の外の worker（`repair_finish` の段 `Commit`）が作り、答えの後に同じ run の終わりを
  送り直して確定する（§27 の巻き戻し待ちと同じ送り直し `Completion::Resume`）。待ちは DB に置かない: commit の前は何も書いていないので、
  入れ替えの後は孤児の回収が同じ確定をやり直す。commit の前の HEAD は `<task_dir>/.wu-commit-<run_id>.json` に控え、入れ替えの後も同じ基点で
  取り消せる。event・migration は足していない。
- 止めた・done にしなかった・古い結果として捨てた run の commit の取り消し、子の写しを止めたときの取り消し、run と WU の write-set の読みと
  書き込みは、記録の後の worker（`wu_finish_git::AfterRecordJob`）が今までと同じ順で行う。
- WU の検査の前の範囲の基点の読みは、検査の非同期 task の blocking の thread へ移した。

## 表（§20 の進捗の #6b・#7c・#9b。位置は基準 `git merge-base HEAD main` の版の行）

| # | 今の main の位置 | git | 扱い | 理由・移した先 |
|---|---|---|---|---|
| 6b | `dispatcher/work_units.rs:85`（`spawn_work_unit_checks` の `wu_prepare::scope_env(cwd, &wu.id, false)`） | rev-parse ×3（上限なし） | 移した | 検査の非同期 task の `spawn_blocking`（`wu_prepare::check_scope_env`）。検査の entry は tick で立つので run は手元にある。失敗は今までどおり完了処理の失敗 |
| 7c | `dispatcher/work_units.rs:1015`（`commit_work_unit` の `integration::commit_all`） | rev-parse、add、diff --cached、commit | 移した | `repair_finish` の段 `Commit` の worker（`wu_finish_git::CommitJob`）。答えの後に run の終わりを送り直す |
| 7c | `dispatcher/worker_finish.rs:592`（止めたときの `integration::uncommit`） | rev-parse、reset --mixed | 移した | 記録の後の worker（`AfterRecordJob` の `uncommit_since(before)`） |
| 7c | `dispatcher/tree_units.rs:919`（子の写しを止めたときの `integration::uncommit_since`） | rev-parse、reset --mixed | 移した | 記録の後の worker（`worker_finish::undo_commits`） |
| 9b | `dispatcher/write_set_record.rs:42`・`:92`（`committed_write_set` ← `dispatch_run.rs` の `record_run_write_sets`） | rev-parse、diff、status | 移した | 記録の後の worker（`wu_finish_git/write_set.rs` に移した組み立てと、worker の store への書き込み） |

tick の thread に残る git（WU の run の完了処理の中。この task の表の外で、作業の中で見つけたもの）:
- checkpoint の機械的な欄（`checkpoint::gather_from`・`gather` → `task_ops::changes::changes`・`resolve_default_branch`）。yield・予算切れ・waiting で
  終わった run の確定の段（`finish_worker_result_with`）で読む。表の #6b・#7c・#9b には無い。他の tick の git の網羅は確かめていない（未確認）。

## 変えたもの

- 新しい module `crates/task-dispatch/src/wu_finish_git.rs`（`CommitJob`・`CommitAnswer`・`AfterRecordJob`・`AfterRecordRuns`・`record_path`）と
  `wu_finish_git/write_set.rs`（`dispatcher/write_set_record.rs` を移した。`WriteSetJob` を足した。store には触らない）。
- `repair_finish.rs`: `Stage::Commit`・`FinishFacts::Commit`・`start_commit`・`take_commit`・`forget`、`take` は commit の flight から repair の答えだけを
  返す、`rerun` は WU の run の `Ok` を全て写す。
- `dispatcher/worker_finish.rs`: `commit_step`・`commit_later`・`after_record`・`undo_commits`・`finish_resumed`（`finish_after_rollback` を改名）。
  `finish_worker_result_with` は commit の待ち・取り消しの基点・記録の後の worker の起動に替えた（関数の行は増やしていない）。
- `dispatcher/work_units.rs`: `commit_work_unit` を消した。`spawn_work_unit_checks` の基点の読みを検査の task へ。`WorkUnitCheckRun.results` を
  `io::Result` にした（`check_item.rs` と試験の 1 か所を合わせた）。
- `dispatcher/dispatch_run.rs`: `record_run_write_sets` を消した。`dispatcher/tree_units.rs`: 写しの取り消しを worker へ。
- `dispatcher/completion.rs`・`dispatcher.rs`: `Completion::RepairRollback` を `Completion::Resume` に改名。
- `execution_coordination.rs`: `ProcessTable::wu_finish_git`（`in_flight`・`offtick_pending` に足した）。
- `docs/architecture-map.md`: write-set と WU の行の path を直した。

## 試験の結果（提出時の HEAD で実行）

- 新しい試験 5 件（ADR §30 の「試験」）: `cargo nextest run -p task-dispatch -E 'test(tick_git_stall_wu_finish) | test(needed_before_hold_off_tick)'` → 5 passed。
- 直す前の形の確かめ: `commit_step` の待ちを無くし（`rerun.filter(|_| false)`）、記録の後の worker を `wait_here = true` にした変異で、
  `tick_git_stall_wu_finish_commit_and_write_set_run_off_the_tick`・`tick_git_stall_wu_finish_cancel_during_the_commit_wait_keeps_no_commit`・
  `needed_before_hold_off_tick_commit_is_undone_after_a_decision_during_the_wait` の 3 件が落ちた（3 failed、5.7〜15.7 s）。元に戻して通る。
- 検査の結果（test-affected・clippy・fmt）は下の「提出時の HEAD の検査」。

## 本番への移行（昇格の後に運用者が読むだけで確かめる手順）

- config・DB の変更は無い。migration も無い。
- 昇格の後、WU の done の確定の log に `work unit done; committing its worktree off the tick before recording it`（info）が出ること、
  `slow tick` の段 `drain_completions` に commit の時間が入らないことを journal で読む:
  `journalctl --user -u 'celeris@*' --since '<昇格の時刻>' | grep -E 'committing its worktree off the tick|work unit after-record git still running|slow tick'`。
- 控えの file が残り続けないこと: `ls <workspace_root>/*/.wu-commit-*.json 2>/dev/null | wc -l` が、走っている WU の数を大きく超えないこと
  （SIGKILL の後だけ残りうる。害はない）。
- この版より前に rollback しても読めない event は無い（event を足していない）。

## 未解決事項

- SIGKILL・停電で記録の後の worker が失われると、止めた WU のブランチに commit が残り、write-set の行が書かれない（今までの code で記録と取り消しの
  間に process が終わったときと同じ。live handoff は `in_flight` で待つので失わない）。
- checkpoint の機械的な欄の git（上の「tick の thread に残る git」）は tick に残っている。
- release gate の全体試験（nextest の workspace 一括・dagbench を含む）はこの task では走らせていない（規則どおり release gate だけ）。

## 提案

1. checkpoint の機械的な欄の git（`checkpoint::gather_from`・`gather`）を同じ原則で tick の外へ移す task を起票する（人の判断）。

## 提出時の HEAD の検査

基準: `git merge-base HEAD main`（提出時の HEAD と main の merge-base。この task の branch は作業の始めの main の上にあり、取り込む変更は無かった）。

- `bash scripts/dev/test-affected.sh` → exit 0（repo-health verdict=pass、new=0・worsened=0。nextest 4356 tests run: 4356 passed、11 skipped。18 分）。
  実行したのは clippy の直し（`return Ok(commit_later(..))` を 2 行に分けた）の 1 つ前の commit。直しは関数の中の 1 文を 2 行にしただけ。
- `cargo clippy --workspace -- -D warnings` → exit 0、`cargo fmt --all -- --check` → exit 0、`cargo clippy -p task-dispatch --all-targets -- -D warnings` → exit 0（提出時の HEAD）。
- `cargo clippy --workspace --all-targets -- -D warnings` は走らせていない（base の既存の指摘で落ちる。受け入れ条件は `--all-targets` なし）。
