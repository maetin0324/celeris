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
- （release gate の差し戻しで追加）本番でも、host の負荷で worker の読みの git が 30 s を超えると、信じてよい repair の結果を捨てて人の確認になる。
  下の節の release（main の commit『repair-finish-git-limit record: 提出時の HEAD の検査の結果を進捗に書く』）の gate の負荷では、30 s を超えた git（または起動の失敗）があったとみられる（下の「release gate の差し戻し」）。
- （同）§22 の `tick_git_stall_repair_finish_after_checks_read_blocks_without_stalling_tick` は、WU の検査の command の中の `merge --abort` が検査の
  時間の上限を超えると、作業ツリーが merge の途中で残り `(false, None)` で落ちる（35 s の遅延の注入の 1 か所）。検査の時間の上限による既存の前提で、
  この task の上限とは関係しない。直していない。

## 提案

2. （release gate の差し戻しで追加）worker の読み（`RepairFacts::read`）は tick の外なので、読みの上限を書き込みと同じ `GIT_WRITE_TIMEOUT` 300 s に
   するか、答え無しの読みを 1 回だけ読み直す（その間も tick は止まらない）。host の負荷で 30 s を超えた 1 本の git が、信じてよい repair の結果を
   人の確認に回すことを減らす。上限の値の変更なので、人か設計 review が決める。
3. （同）release gate の cargo-test の log に、落ちた試験の tracing（warn 以上）を残す。今回の gate の失敗では、どの git が上限に達したか（warn
   `integration repair git gave no answer within its limit`）が log に無く、遅延の注入で絞り込む必要があった。

1. 巻き戻しを tick の外へ移す task（§22 の進捗の提案 1）で、`in_rebase` の stat も worker の側に置く（tick の thread に NFS の stat を残さない）。
   読みの答え（`TreeFacts::in_rebase`）を巻き戻しに使い回すと、確定の段の stat は消せる。ただし読みと巻き戻しの間に作業ツリーが変わりうるので、
   設計 review で扱う。

## 提出時の HEAD の検査

この task の 3 commit は、作業の途中で main が進んだ（reviewer-supply-limit の 6 commit と offtick-switch-unify の記録）ので main の先頭に rebase した
（衝突なし）。提出時の HEAD は commit『repair-finish-git-limit record: 提出時の HEAD の検査の結果を進捗に書く』（この節を書く commit。code は
その前の commit『repair-finish-git-limit record: ADR §25 と進捗を書く』と同じ）。main との merge-base は
当時の main の先頭の commit『offtick-switch-unify record: release gate の差し戻し…』。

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


## release gate の差し戻し（delivery-repair、2026-12-16）

main の commit『repair-finish-git-limit record: 提出時の HEAD の検査の結果を進捗に書く』の release（この task の 3 commit を含む main）の gate の cargo-test で、§22 の既存の試験
`tick_git_stall_repair_finish_untrusted_result_rolls_back_after_the_read` が 83.7 s で「the integration repair finish read never reached git」で
落ちた（nextest 9325 passed・1 failed。log は `/local/celeris/state/releases/.build/<その commit の hash の先頭 12 桁>/.gate-cargo-test.log`）。単独では 0.7 s で通り、
load 60 の下で 120 回続けて走らせても再現しなかった。

### 原因の調べ方と結果

`PATH` の先頭に、n 本目の git の呼び出しだけを 35 s 遅らせる偽の git を置き（試験の code は変えない）、n を 1 本ずつずらして走らせた。
- 直す前: 止める `merge-base --is-ancestor <before> HEAD` より前の読み 5 本（`symbolic-ref`・`rev-parse HEAD`・`rev-parse --git-path` ×2・`status`）の
  どれを遅らせても、81〜82 s で gate と同じ message で落ちた（76 か所のうち 11 か所が失敗。残りの失敗は tick の中の git の 35 s が観測 5 s を超えた所と、
  巻き戻しの読みが 30 s で切れて期待と違う結果になった所）。§25 で読みに付けた本番の上限 30 s が試験の途中で切れ、「作業ツリーが読めない」と確定して
  止める git が起きない。gate の log には git ごとの時間が無いので、gate でどの git が 30 s を超えたか（起動の失敗も同じ形）は未確認。
- 同じ調べの途中で、§20 の WU の用意の競合を見つけた。`WuPrepareRuns::answer` は仕事が変わる（登録 repo の main が進んで `BaseRef.sha` が変わる）と、
  走っている worker を表から外して 2 本目を起こす。範囲の基点の 2 本は同じ一時 index を使い、`index.lock` を取り合う。関係する試験の 1 回の実行で
  `prepare_failed: … index.lock': File exists` により WU が止まり、gate と同じ「git に届かない」形で落ちた。偽の git の log には、2 本目の
  `write-tree` が git の空の tree（`git hash-object -t tree /dev/null` の値）を返し、範囲の基点の full がその tree で上書きされた実例がある。

### したこと（ADR §25 の付記「release gate の差し戻し」）

- 試験: `exhausted_fixture`（`target_sync.rs`）が `TestHooks::repair_git_limits` に `REPAIR_GIT_NEVER_CUT`（3600 s。`dispatcher/tests/hooks.rs`）を渡す。
  `limits.rs` の上限の試験は、確かめる段だけを短い上限にし、他の段は切れない上限にした。§22・§25 の tick の待ちを `tick_until` の 1 つにし
  （`limits.rs` の `tick_within_limit_until` を消した）、観測を 120 s、回数の上限を 24000 回にし、切れたら状態（task・repair の WU・最後の events）を
  添えて落とす。止める git に届く前に打ち切りが記録されたら、その場で落とす。本番の上限の値は変えていない。
- 本体: `crates/task-dispatch/src/wu_prepare.rs` の `WuPrepareRuns::answer` は、同じ WU と種類の worker が走っている間は、仕事が変わっても見送る
  （`None`）。終わった後の入口が今の仕事でやり直す。試験用の `WuPrepareRuns::scope_job`（`cfg(test)`）を足した。
- 試験: `tick_git_stall_wu_prepare.rs` の `tick_git_stall_wu_prepare_job_change_waits_for_the_running_worker`。守る不変条件は「同じ WU と種類の用意の
  worker は高々 1 本」で、既存の試験は worker が走っている間に仕事を変えないので検出できない。

### 試験の結果

- 新しい試験は、直す前の `answer`（走っている worker を外す判断）で落ちる: `scope_job` が変わった後の仕事を指した（left: `…/not-created`、
  right: 1 本目の dir）。直した後は通る。
- 35 s の遅延の注入（直した後）: `…_untrusted_result_rolls_back_after_the_read` は 76 か所すべてで通った（直す前は 11 か所で失敗）。
  `…_tick_returns_while_trust_read_blocks`・`limits::…_rollback_that_never_returns_…`・`limits::…_read_that_never_returns_…` は 81 か所すべてで通った。
  `…_after_checks_read_blocks_without_stalling_tick` は 81 か所のうち 1 か所（WU の検査の command の中の `merge --abort`）で落ちた（未解決事項）。
- 直した後の偽の git の log では、範囲の基点の `commit-tree` は 1 本の worker の 2 本（tracked・full）だけだった（直す前は 2 本の worker の 4 本）。
- `cargo nextest run -p task-dispatch --lib -E 'test(tick_git_stall_repair_finish) | test(integration_repair) | test(untaken_answer) |
  test(needed_before_hold_settle_race) | test(git_wait_here) | test(structure_guard)'`: 54 passed。
  `-E 'test(tick_git_stall_wu_prepare) | test(scope_checks) | test(wu_prepare) | test(work_unit_dependency_base)'`: 24 passed。

commit（件名）:
- `repair-finish-git-limit fix: release gate の差し戻し（§22 の試験の never reached git）を直す。完了処理の git が最後に返る試験は切れない上限で走らせ、WU の用意の worker は同じ WU と種類で高々 1 本にする`
- `repair-finish-git-limit record: release gate の差し戻しの原因・直し・提出時の HEAD の検査を ADR §25 の付記と進捗に書く`

### 提出時の HEAD の検査（release gate の差し戻しの後）

main はこの task の 3 commit を含み、その後に cos-skill-rereview-answer の 3 commit が入っていた。task branch を main に fast-forward し
（`git merge --ff-only main`）、その上に直しの 2 commit を作った。`git merge-base HEAD main` は main の先頭（commit
『cos-skill-rereview-answer record: 提出時の HEAD の検査の結果を進捗に書く』）。結果は下に書く。

提出時の HEAD（commit『repair-finish-git-limit record: release gate の差し戻しの原因・直し・提出時の HEAD の検査を ADR §25 の付記と進捗に書く』。
code はその前の commit『repair-finish-git-limit fix: release gate の差し戻し…』と同じ）で実行:
- `cargo fmt --all -- --check`: exit 0。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0（2 分 13 秒）。
- `sh scripts/dev/progress-index.sh --check`: exit 0。
- `bash scripts/dev/test-affected.sh`（対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）: この run の残り時間に合わせて
  `timeout 3300` で走らせ、3300 s で打ち切られた（exit 124）。最初の repo-health は verdict pass（new 0・worsened 0・existing 739）。その後は
  host の検査の枠（2 本とも他の task の test-affected と review が使用中）を待ち続け、nextest は始まらなかった。結果は未確認で、celeris の受け入れの
  検査（条件 0）が同じ command を再実行する。
- 関係する試験は上の「試験の結果」（54 passed・24 passed、直す前に新しい試験が落ちること、35 s の遅延の注入）。
