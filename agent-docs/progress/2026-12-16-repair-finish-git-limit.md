---
title: 統合の repair の完了処理の repair_git を上限つきの git に揃え、tick に残る巻き戻しの止まりに上限を付ける（ADR tick-git-nfs-stall §25）
tasks: [01M9X57WCH344JV18FQ006PXA2]
status: done
updated: 2026-12-16
---
# 統合の repair の完了処理の repair_git を上限つきの git に揃え、tick に残る巻き戻しの止まりに上限を付ける（ADR tick-git-nfs-stall §25）

完了日: 2026-12-16

起点: [2026-12-14-repair-finish-offtick](2026-12-14-repair-finish-offtick.md) の「提案」2。人（rmaeda）が 2026-12-15 15:25Z に提案 1〜4 を起票すると決めた。
提案 3 の task（[2026-12-15-offtick-switch-unify](2026-12-15-offtick-switch-unify.md)）の後に走った。設計は ADR
[2026-12-13-tick-git-nfs-stall](../adr/2026-12-13-tick-git-nfs-stall.md) §25（末尾に足した新しい節。§18〜§24 の本文は書き換えていない）。

## 結論

- `crate::repair_finish::repair_git` を上限なしの `Command::output()` から `task_ops::changes::git`（§16・§19 の上限つき・切り離しの起動）に替えた。
  上限は §19 の値のまま: 読み `changes::GIT_TIMEOUT` 30 s、巻き戻しの書き込み（`rebase --abort`・`reset --hard`）`changes::GIT_WRITE_TIMEOUT` 300 s。
- 上限に達した git（と起動の失敗）は「答え無し」とし、その後の git は起こさない。
  - 確定の段の巻き戻し（tick の thread に残る。§22 の表の 8e）: `rollback_integration_repair` が `false` を返し、今の失敗の経路
    （`IntegrationRepairExhausted { fallback: false, rollback_to_sha: None }`、task は人の確認）に乗る。
  - worker の読み（`RepairFacts::read`）: 「作業ツリーが読めない」答え（作業ツリーが無いときと同じ）。結果を信じず、打ち切りは git を起こさずに
    `(false, None)`（巻き戻さず人の確認）。
- 確定の tick の止まりは、返らない git があっても 1 本あたり上限 + `KILL_GRACE` 5 s で抑えられ、巻き戻し全体でも 7 × 30 + 2 × 300 + 5 = 815 s が上限
  （ADR §25「tick が止まりうる時間」）。巻き戻しを tick の外へ移すこと（提案 1）はしていない。
- 試験の上限は `TestHooks::repair_git_limits` を `dispatcher/clock.rs` の `repair_git_limits` が読んで job に入れる（§24 の形。`git_off_tick` の写しは
  増やしていない）。

## 変えた行（基準 `git merge-base HEAD main`）

- `crates/task-dispatch/src/repair_finish.rs`:
  - `GitLimits`（`read`・`write`）と本番の値 `GIT_LIMITS`（§19 の値）、module の中だけの `NoAnswer`。
  - `repair_git(dir, args, limit) -> Result<Option<String>, NoAnswer>`: `changes::git` を通し、`timed_out`・起動の失敗は warn
    `integration repair git gave no answer within its limit; treated as a failure` と `Err(NoAnswer)`。
  - `in_rebase(dir, limit) -> Result<bool, NoAnswer>`（答え無しを「rebase の途中でない」に畳まない）。
  - `rollback_integration_repair(&RepairJob) -> bool`（本体は `roll_back`。答え無しは `false`。git の順と判定は今までと同じ）。
  - `RepairJob::limits` と `RepairJob::new`。
  - `RepairFacts { job, tree: Option<TreeFacts> }`: `present: bool` と読めないときの既定値の組を `Option<TreeFacts>` に置き換えた。`TreeFacts::read` は
    答え無しで残りの git を起こさずに返る。`trusted`・`exhaustion` は `tree` が `None` なら信じない・`(false, None)`。
  - module の doc と `exhaustion` の doc の「上限なし」を §25 の記述にした。
- `crates/task-dispatch/src/dispatcher/clock.rs`: `repair_git_limits(&Dispatcher) -> GitLimits`（本番は `GIT_LIMITS`、試験は
  `TestHooks::repair_git_limits`）。
- `crates/task-dispatch/src/dispatcher/worker_finish.rs`: `repair_wait` が `RepairJob::new(wt.dir, wt.branch, before, target, repair_git_limits(self))` で
  job を作る（struct の literal を置き換え、dispatcher module の本体の行を増やしていない）。
- 試験:
  - `dispatcher/tests/hooks.rs`: `TestHooks::repair_git_limits`。
  - `dispatcher/tests/tick_git_stall_cleanup.rs`: `GitGate::ignore_kill`（何もしない `kill` を `PATH` の先頭に置く）と `tick_waited_longer_than`
    （`tick_waited_for_git` の観測の上限を引数にした形。`tick_waited_for_git` はこれを `OBSERVE` で呼ぶ）。
  - `dispatcher/tests/tick_git_stall_repair_finish.rs`: 子 module の宣言 `mod limits;` だけ（§22 の既存の 3 件は変えていない）。
  - `dispatcher/tests/tick_git_stall_repair_finish/limits.rs`（新規 4 件。下の「試験の結果」）。
- 文書: ADR §25、この進捗 file。

commit（件名）:
- `repair-finish-git-limit repro: 統合の repair の完了処理の巻き戻しと読みの git が返らないとき、tick と worker が上限の内に失敗で返ることを確かめる試験（直す前は落ちる）`
- `repair-finish-git-limit fix: 統合の repair の完了処理の git（worker の読みと確定の段の巻き戻し）を task_ops::changes::git の上限つき起動に揃え、上限に達した git を失敗として扱う`
- `repair-finish-git-limit record: ADR §25 と進捗を書く`

## 試験の結果

守る不変条件と、既存の試験で検出できない理由は ADR §25 の「試験」と `limits.rs` の module doc に書いた（§22 の 3 件は試験が gate を開けて git を返させ、
`target_sync.rs` の `integration_repair_exhausted_*` は速い local の git を使うので、git が最後まで返らない場合を検出できない）。

- 直す前の code（repro の commit の時点）: `cargo nextest run -p task-dispatch tick_git_stall_repair_finish --no-fail-fast` は 5 件中 3 passed・2 failed。
  - `limits::tick_git_stall_repair_finish_rollback_that_never_returns_is_cut_off_as_a_failure`: 33.1 s で
    「返らない git でも tick は git の上限の内に返る」（30 s の観測の後に見張りが gate を開けた）。
  - `limits::tick_git_stall_repair_finish_read_that_never_returns_is_cut_off_as_a_failure`: 88.1 s で「the condition never held」（読みの答えが出ない）。
  - §22 の既存の 3 件は pass。
- 直した後: `cargo nextest run -p task-dispatch -E 'test(tick_git_stall_repair_finish) | test(untaken_answer)'` は 8 passed（止める git を
  `symbolic-ref` にした版で 3 回続けて 3 回とも pass、6.4 s 前後。表の試験の前提を本番の上限にした最終の版で 1 回 pass、8.4 s）。最終の版の
  `-E 'test(tick_git_stall_repair_finish) | test(integration_repair) | test(untaken_answer) | test(git_wait_here) | test(structure_guard) |
  test(needed_before_hold_settle_race)'` の結果は下の「提出時の HEAD の検査」。
- 変異で確かめた（確かめた後に元に戻した）:
  - `repair_git` の上限を 3600 s にした変異: 新しい 4 件が全部落ちた（表の 2 件は 30 s の観測の超過、tick の巻き戻しは「tick は上限の内に返る」、
    tick の読みは「the condition never held」）。既存の 4 件は pass。
  - `in_rebase` の答え無しを「rebase の途中でない」に畳む変異（`.ok().flatten()`）: 表の 2 件が `rev-parse --git-path rebase-merge` の行で落ちた。
- 作成の途中の版では、tick の読みの試験が読みの 6 本目（`merge-base --is-ancestor`）を止め、読みの上限を 2 s にしていた。load average 52 の下で
  1 回、止める git より前の本物の git が先に打ち切られ、止めた git の印が出ずに落ちた（その版の 5 回の実行のうち 2 回）。止める git を読みの最初の git（`symbolic-ref`）に替え、前の
  git が短い上限で打ち切られる余地を無くした。表の試験も、打ち切りが無い前提の確かめは本番の上限で走らせる形にした。
- `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)`: exit 0、verdict pass、finding 739 件はすべて existing（new 0・worsened 0）。
- 受け入れ条件の検査（test-affected・clippy・fmt）の結果は下の「提出時の HEAD の検査」。

## 本番への移行（昇格後に運用者が読むだけで確かめる手順）

DB・config・systemd の変更は無い。git が答える間の挙動は変わらない。昇格の後に次を読む。

1. 打ち切りの有無: `journalctl --user -u 'celeris@*' --since '<昇格の時刻>' | grep -c 'integration repair git gave no answer'` がふつう 0。
   0 でなければ、同じ行の `dir`・`command`・`limit_secs` で、どの作業ツリーのどの git が上限に達したかを読む。同じ時刻に
   `process did not finish within the grace after SIGKILL; detached` が出ていれば SIGKILL の効かない git（NFS の D state）で、
   `ps -eo pid,stat,etime,args | grep '[g]it '` の `D` が残りを示す（§16・§19 と同じ）。
2. 打ち切られた task: 該当する task の events に `integration_repair_exhausted`（`fallback: false`、`rollback_to_sha` なし）があり、task は
   `question: integration repair <key> needs manual inspection` で人の確認になっている（GUI の task の画面か `celerisctl` の events）。人が続ける前に、
   作業ツリーで `git status` と、作業ツリーの git dir（`git rev-parse --git-dir`）の `index.lock` の有無を見る（打ち切った `reset --hard` が残しうる）。
3. tick の止まり: `journalctl --user -u 'celeris@*' --since '<昇格の時刻>' | grep 'slow tick'` の `report` の `step_us` で、`drain_completions` の
   時間が、巻き戻しの git が返らない場合でも 815 s（ADR §25 の上限）を超えない。ふつうは巻き戻しの git の時間（数 s 未満）だけ。

## 範囲の確認

- 変えた file は `crates/task-dispatch` の 7 file（うち試験 4 file）と ADR §25・この進捗 file（`git diff $(git merge-base HEAD main) --stat`）。
- 巻き戻しを tick の外へ移すこと（提案 1）、RunEnd の読みの間の lease の延長、§22 の試験の tick の間の 10 ms の眠り（人が起票しないと決めた (d) の
  未解決事項）には手を入れていない。上限の値は変えていない。
- 本番の DB・config・systemd は変えていない。

## 未解決事項

- 巻き戻しは tick の thread に残る（提案 1 の task が扱う）。返らない git があっても上限は付いたが、最悪 815 s の間 tick は止まりうる。
- `in_rebase` の `Path::exists`（`rebase-merge`・`rebase-apply` の stat）と worker の `is_dir` は git の上限の外。NFS が止まれば返らない（ADR §25
  「上限の外に残るもの」）。巻き戻しが tick の外へ出れば tick からは外れる。

## 提案

1. 巻き戻しを tick の外へ移す task（§22 の進捗の提案 1）で、`in_rebase` の stat も worker の側に置く（tick の thread に NFS の stat を残さない）。
   読みの答え（`TreeFacts::in_rebase`）を巻き戻しに使い回すと、確定の段の stat は消せる。ただし読みと巻き戻しの間に作業ツリーが変わりうるので、
   設計 review で扱う。

## 提出時の HEAD の検査

この task の 3 commit は、作業の途中で main が進んだ（reviewer-supply-limit の 6 commit と offtick-switch-unify の記録）ので main の先頭に rebase した
（衝突なし）。提出時の HEAD は commit『repair-finish-git-limit record: 提出時の HEAD の検査の結果を進捗に書く』（この節を書く commit。code は
その前の commit『repair-finish-git-limit record: ADR §25 と進捗を書く』と同じ）。main との merge-base は cdde83714512fb05d3fe81dd81e8c95a5a02114e
（main の先頭、commit『offtick-switch-unify record: release gate の差し戻し…』）。

rebase の前の HEAD（基準は当時の main の先頭 74d8ba83293e1e8abcbfcaf26063d0902b300ad5。code の差分は rebase の後と同じ）で実行:
- `bash scripts/dev/test-affected.sh`: exit 0（2717 s、load average 30〜45）。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
  nextest 4255 passed・11 skipped（730 s）、script bundle の SKIP 0 件、repo health は new 0・worsened 0。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0。`cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)`: exit 0、verdict pass、finding 739 件はすべて existing（new 0・worsened 0）。
- `cargo nextest run -p task-dispatch -E 'test(tick_git_stall_repair_finish) | test(integration_repair) | test(untaken_answer) | test(git_wait_here) |
  test(structure_guard) | test(needed_before_hold_settle_race)'`: 54 passed。
- `sh scripts/dev/progress-index.sh --check`: exit 0。

rebase の後の HEAD で実行:
- `bash scripts/dev/test-affected.sh`: この run の壁時計の残りに合わせて `timeout 1150` で走らせ、1150 s で打ち切られた（exit 124。load average 62、
  build の後の nextest の途中。打ち切りまでに出た試験の失敗の行は 0）。結果は未確認。celeris の受け入れの検査（条件 0）が同じ command を再実行する。
- `cargo fmt --all -- --check`: exit 0。clippy は rebase の後には走らせていない（rebase は main の task-ops・task-api・task-dispatch の他の file の
  変更を取り込んだだけで、この task の差分の file と重ならない）。

