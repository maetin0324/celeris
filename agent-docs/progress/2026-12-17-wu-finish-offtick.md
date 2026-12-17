---
title: WU の完了処理の commit・取り消し・検査の前の基点・write-set の git を tick の外の worker へ（ADR tick-git-nfs-stall §30）
tasks: [01M9XWG8KAMGRJYKKA1124WN9A]
status: done
updated: 2026-12-17
---
# WU の完了処理の commit・取り消し・検査の前の基点・write-set の git を tick の外の worker へ（ADR tick-git-nfs-stall §30）

完了日: 2026-12-17（attempt 2 を提出。完了の判定は reviewer）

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
- WU の検査の前の範囲の基点の読みは、検査の非同期 task の blocking の thread へ移した。`wu_prepare/scope.rs` の git は上限つきの起動
  （`task_ops::changes::git_with_env`、上限 `GIT_WRITE_TIMEOUT`）にした（attempt 2）。
- attempt 2（attempt 1 の review の差し戻しへの対応）: 控えは run の終わりの全経路（記録した・送り直しで done にならなかった・古い結果として
  捨てた）で消え、commit を採らない run は控えの基点まで戻す。入れ替えの後に決定で止めた run の試験を足した。設計 review の結果は ADR §30 の
  「設計 review の結果と反映」に書いた。

## 表（§20 の進捗の #6b・#7c・#9b。位置は基準 `git merge-base HEAD main` の版の行）

| # | 今の main の位置 | git | 扱い | 理由・移した先 |
|---|---|---|---|---|
| 6b | `dispatcher/work_units.rs:85`（`spawn_work_unit_checks` の `wu_prepare::scope_env(cwd, &wu.id, false)`） | rev-parse ×3（上限なし） | 移した | 検査の非同期 task の `spawn_blocking`（`wu_prepare::check_scope_env`）。検査の entry は tick で立つので run は手元にある。git は上限つきの起動にした（attempt 2。打ち切りも `Err`）。失敗は今までどおり完了処理の失敗 |
| 7c | `dispatcher/work_units.rs:1015`（`commit_work_unit` の `integration::commit_all`） | rev-parse、add、diff --cached、commit | 移した | `repair_finish` の段 `Commit` の worker（`wu_finish_git::CommitJob`）。答えの後に run の終わりを送り直す |
| 7c | `dispatcher/worker_finish.rs:592`（止めたときの `integration::uncommit`） | rev-parse、reset --mixed | 移した | 記録の後の worker（`AfterRecordJob` の `uncommit_since`。基点は控え、無ければ答えの `before`） |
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
- （attempt 2）`wu_finish_git.rs`: `AfterRecordJob.keep` と `undo_base`（採らない run は控えの基点を使う）。`dispatcher/worker_finish.rs`:
  `commit_record`、`undo_commits` が控えを受け取る（`commit_step` の done でない枝と `finish_resumed_run` の古い結果の枝が渡す。
  `tree_units.rs` の子の写しは `None`）。`wu_prepare/scope.rs`: git を上限つきの起動に替えた（`run_git`）。untracked の一覧は
  `-c core.quotePath=true` で今までと同じ引用の形。試験の `tree_decisions.rs`・`needed_before_hold_settle_race.rs`: `commit_decision` を
  §30 の試験から使えるようにした（可視性だけ）。
- `execution_coordination.rs`: `ProcessTable::wu_finish_git`（`in_flight`・`offtick_pending` に足した）。
- `docs/architecture-map.md`: write-set と WU の行の path を直した。

## 試験の結果（提出時の HEAD で実行）

- 新しい試験（ADR §30 の「試験」）: `cargo nextest run -p task-dispatch -E 'test(tick_git_stall_wu_finish) | test(needed_before_hold_off_tick) | test(after_record_undoes) | test(wu_base_)'`
  → 15 passed（§30 の 8 件と、既存の範囲の基点の試験 7 件）。
- 繰り返し: `cargo nextest run -p task-dispatch -E 'test(tick_git_stall_wu_finish_hold_after) | test(tick_git_stall_wu_finish_cancel) | test(tick_git_stall_wu_finish_commit_survives)' --stress-count 20`
  → 20/20 iterations passed。
- 直す前の形の確かめ（attempt 1）: `commit_step` の待ちを無くし（`rerun.filter(|_| false)`）、記録の後の worker を `wait_here = true` にした変異で、
  `tick_git_stall_wu_finish_commit_and_write_set_run_off_the_tick`・`tick_git_stall_wu_finish_cancel_during_the_commit_wait_keeps_no_commit`・
  `needed_before_hold_off_tick_commit_is_undone_after_a_decision_during_the_wait` の 3 件が落ちた（3 failed、5.7〜15.7 s）。元に戻して通る。
  attempt 1 の review は同じ形で 2 件目（入れ替え）も落ちること、基点の読みを tick に戻すと 4 件目が落ちることを確かめた。
- 直す前の形の確かめ（attempt 2。どれも 1 行の変異を当てて上の 7 件を流し、`git checkout` で戻した）:
  - commit の worker が控えを読まない（`read_record(&self.record)` → `None`。次の daemon が今の HEAD を基点に控え直す）→
    `tick_git_stall_wu_finish_hold_after_a_replacement_undoes_the_earlier_commit` が `前の daemon の commit を取り消す` で落ちた（1 failed）。
  - `undo_commits` に控えを渡さない（attempt 1 の形）→ `tick_git_stall_wu_finish_cancel_during_the_commit_wait_keeps_no_commit` が
    `古い結果として捨てた run の控えも消す` で落ちた（1 failed）。
  - 記録の後の worker が控えの基点を使わない → `after_record_undoes_to_the_record_unless_kept_and_removes_it` が `控えの基点まで戻す` で落ちた（1 failed）。
  - untracked の一覧の `-c core.quotePath=true` を外す → `wu_base_untracked_list_keeps_quoted_paths` が落ちた（1 failed）。
- 検査の結果（test-affected・clippy・fmt）は下の「提出時の HEAD の検査」。

## 本番への移行（昇格の後に運用者が読むだけで確かめる手順）

- config・DB の変更は無い。migration も無い。
- 昇格の後、WU の done の確定の log に `work unit done; committing its worktree off the tick before recording it`（info）が出ること、
  `slow tick` の段 `drain_completions` に commit の時間が入らないことを journal で読む:
  `journalctl --user -u 'celeris@*' --since '<昇格の時刻>' | grep -E 'committing its worktree off the tick|work unit after-record git still running|slow tick'`。
- 控えの file が残り続けないこと: `ls <workspace_root>/*/.wu-commit-*.json 2>/dev/null | wc -l` が、commit を待っている・記録の後の worker が
  走っている WU の run の数を大きく超えないこと。残りうるのは、記録の後の worker の前に process が SIGKILL・停電で終わった run と、入れ替えの間に
  task が取り消された run だけ（どちらも害はない。task dir と一緒に消える）。
- 範囲の基点の git の打ち切りは log に `git ... did not finish in time` を含む完了処理の失敗として出る:
  `journalctl --user -u 'celeris@*' --since '<昇格の時刻>' | grep 'did not finish in time'`（出なければ打ち切りは起きていない）。
- この版より前に rollback しても読めない event は無い（event を足していない）。

## 未解決事項

- SIGKILL・停電で記録の後の worker が失われると、止めた WU のブランチに commit が残り、write-set の行が書かれない（今までの code で記録と取り消しの
  間に process が終わったときと同じ。live handoff は `in_flight` で待つので失わない）。
- checkpoint の機械的な欄の git（上の「tick の thread に残る git」）は tick に残っている。
- 入れ替えの間（commit の後・記録の前）に task が取り消された run は、孤児の回収が確定し直さない（running の task だけを見る）ので、前の
  daemon の commit が WU のブランチに、控えが task dir に残る（`WorkUnitCommitted`・`head_commit` には書かれない）。task を開き直すと WU の
  run は同じ変更を含む HEAD から始まる。試験は無い（未確認）。
- 範囲の基点の git の上限は `GIT_WRITE_TIMEOUT`（300 s）。NFS がそれより長く止まると、検査の前の基点の読み・WU の用意の基点の作成は失敗に
  なる（今までは待ち続けた）。
- release gate の全体試験（nextest の workspace 一括・dagbench を含む）はこの task では走らせていない（規則どおり release gate だけ）。

## 提案

1. checkpoint の機械的な欄の git（`checkpoint::gather_from`・`gather`）を同じ原則で tick の外へ移す task を起票する（人の判断）。

## 提出時の HEAD の検査

基準: `git merge-base HEAD main`（提出時の HEAD と main の merge-base。この task の branch は作業の始めの main の上にあり、attempt 2 の始めと
提出の直前に main を確かめたが、取り込む変更は無かった。merge-base は main の先頭と同じ）。

attempt 2 の検査は commit「wu-finish-offtick record: ADR §30 に設計 review の結果と反映・…」の上で実行した。その後の commit はこの節を書いた
進捗 file の変更だけ（code・試験・ADR は同じ）。

- `bash scripts/dev/test-affected.sh` → exit 0（repo-health verdict=pass、new=0・worsened=0。対象 crate は celeris・celeris-campaign・celerisctl・
  llm-proxy・task-dispatch。nextest 4359 tests run: 4359 passed（9 slow）、11 skipped。script bundle SKIP 0 件）。
- `cargo clippy --workspace -- -D warnings` → exit 0、`cargo fmt --all -- --check` → exit 0、`cargo clippy -p task-dispatch --all-targets -- -D warnings` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → ok。
- `cargo clippy --workspace --all-targets -- -D warnings` は走らせていない（base の既存の指摘で落ちる。受け入れ条件は `--all-targets` なし）。
