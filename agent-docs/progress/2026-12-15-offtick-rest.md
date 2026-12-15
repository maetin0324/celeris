---
title: tick の外へ (e) — root 完了の要約の事実・評価 run の起動・doc gardener の git を blocking worker へ移す（ADR tick-git-nfs-stall §23）
tasks: [01M9TKRZ7966JJ4ZQZ1GJFY6M6]
status: done
updated: 2026-12-15
---
# tick の外へ (e) — root 完了の要約の事実・評価 run の起動・doc gardener の git を blocking worker へ移す（ADR tick-git-nfs-stall §23）

完了日: 2026-12-15

## 結論
- task 01M9T1CGCHWKGSQB93PNDQ4NAR の進捗の「提案」1 の (e)（trace (d) の表の #14・#15・#17）を扱った。3 行とも今の main（基準 `git merge-base HEAD main`）で
  確かめ直し、3 行とも **移した**（下の表）。
- 人の決定（2026-12-15、取り次ぎ 01M9W7ZM8WMX。task 01M9TK04JT56 の進捗 `2026-12-14-git-launch-unify.md` の「提案」1・2）も入れた:
  `local_worktree::git_admin_dirs` は上限つきの起動（`changes::git_with_env`）を通り、`branch_exists` は打ち切りを不明（`None`）として返す。
  本番の呼び出し元の無い `is_git_repo` は撤去した。
- 設計（待つ間の見せ方・daemon の再起動の扱い・`GIT_DIR` などの扱い）は [ADR 2026-12-13-tick-git-nfs-stall §23](../adr/2026-12-13-tick-git-nfs-stall.md)。
- attempt 2（2 本目の review の条件 8 の不合格と、CoS の comment の 2 点）: 評価 run の作業ツリーの場所を用意を始める tick で行に書き、run を
  起こさないまま終端になった試行（取り消し・後の tick の起動の失敗）の作業ツリーと `.git/worktrees` の登録を片付ける（下の「2 本目の review への
  対応」）。worker の thread を起こせないときに tick が他の worker の git を待つ指摘は該当し、直した。「本番への移行」の表の名前を直した。
- attempt 3（3 本目の review の条件 8 の不合格と CoS の comment の 4 点）: 用意の `git worktree add` が**走っている間**に試行が終端（取り消し・後の
  tick の起動の失敗）になる場合と実効の root が変わる場合も、作業ツリーと `.git/worktrees` の登録を片付ける（下の「3 本目の review への対応」）。
  main（596d6b8f）に rebase した。
- 01M9R6N4KZH4 の提案 2（`task_ops::delivery::begin` の打ち切り）・提案 4（D3 の notice・`is_dirty`・D5 の残り）・提案 5（登録 repo の置き場・NFS・host の
  設定）には手を入れていない。DB・config・systemd は変えていない。

## 表の #14・#15・#17 の確かめ直し（基準 `git merge-base HEAD main` の行番号。`crates/` を省く）
| # | trace (d) の行 → 今の main の位置 | git | 単位（tick の段） | 扱い | 理由・移した先 |
|---|---|---|---|---|---|
| 14 | `task-dispatch/src/root_done_probe.rs:276-314`（`progress_markdown`。`:284` の上限なしの `Command::new("git")`）← `facts_with_delivery` ← `facts_unless_delivery_waits`（new の行）・`collect_facts`（queued の行）← `dispatcher/cos_chat/root_done.rs` の `root_done_advance` | grep、show | CoS の root 完了の要約（`tick_cos_chat_launch`） | **移した** | root ごとの worker（`root_done_probe::ProgressReads`、`CosTriageState::root_done_progress`）。答えが無ければ行は new・queued のまま戻り、揃った後の tick が同じ事実で進める。git は上限つき（`GIT_TIMEOUT`） |
| 15 | `task-dispatch/src/dispatcher/eval_trials.rs:705-728`（`eval_prepare_worktree`。`:714` の上限なしの `Command::new("git")`）← `:601` `start_eval_trial` ← `tick_eval_trials` | worktree add | 評価 run の起動（`tick_eval_trials`） | **移した** | 試行ごとの worker（`crate::eval_prepare`、`HostMaintenance::eval_worktrees`）。答えが無ければ試行を `queued` に戻して起動を見送り、揃った後の tick が claim・admission・route をやり直して起こす。git は上限つき（`GIT_WRITE_TIMEOUT`）。作業ツリーの場所は用意を始める tick で行の `worktree_path` に書き、run を起こさないまま終端になった試行は起動の失敗・回復の走査が片付ける（attempt 2） |
| 17 | `celeris/src/doc_gardener.rs:162`（`resolve_default_branch`）と `:164`（`docs_maintenance::audit_with_policy` → `audit`・`run` の `ls-tree`・`show`・`log`。上限つき）← `doc_gardener::tick` ← `daemon/tick_loop.rs` | symbolic-ref、rev-parse（名前の無い repo）、ls-tree・show・log（走査が期限の repo） | `doc_gardener::tick`（tick loop） | **移した** | pass ごと blocking worker（`doc_gardener::spawn_pass`、`SingleFlight`。配送の pass と同じ形）。前の表の「設定されていれば git を呼ばない」は誤りで、監査の git は名前の有無によらず走る（今回の確かめ直しで分かった） |

人の決定の 2 件（表の外）:
| 対象（基準の行） | 変えたこと | 呼び出し元の扱い |
|---|---|---|
| `task-worker/src/local_worktree.rs:335-385`（`git_admin_dirs`。`:339` の上限なしの `Command::output()` と `env_remove`） | `git_within`（`changes::git_with_env`、読み取りの上限 30 s）を通す。打ち切りは空と warn。`GIT_DIR`・`GIT_WORK_TREE`・`GIT_COMMON_DIR`・`GIT_INDEX_FILE` を消す扱いは `git_with_env` に移し、上限つきの起動の全部で呼び出し元の値を引き継がない（理由は ADR §23 の決定） | codex の `git_writable_roots`: 空なら `--add-dir` を足さない（今までの「git でない」と同じ） |
| `task-worker/src/local_worktree.rs:545-556`（`branch_exists`）、`:319-321`（`is_git_repo`） | `branch_exists` は `Option<bool>`（exit 0 有る・1 無い・他は不明）、上限は読み取りの 30 s。`is_git_repo` は撤去（本番の呼び出し元が無い。再輸出と試験も消した） | `ensure_tree_blocking`（worktree の作成）: 不明なら作らずに `WorkspaceError::Remote`（WU の用意は backoff でやり直す。task の dispatch は今までの「作業場所を用意できない」と同じ）。`remove_with_branch`（中止の片付け）: 不明なら `CleanupOutcome::Unknown`（片付けの log に「不明」と出し、ブランチを残す。今までは「無い」と読んで片付いたと記録しえた） |

## 変えた行
commit（基準 `git merge-base HEAD main` から）:
- `offtick-rest repro: root 完了の要約の事実・評価 run の起動・doc gardener の pass の git が偽の git で返らない間も tick（tick loop の入口）が返ることを確かめる試験（直す前は落ちる）`
- `offtick-rest fix: root 完了の要約の進捗ファイルの読み・評価 run の起動の worktree を結果を使う単位ごとの tick の外の worker（crate::offtick_answers）へ、doc gardener の pass を SingleFlight の blocking worker へ移す`
- `offtick-rest fix: git_admin_dirs を上限つきの起動（changes::git_with_env）に通し、GIT_DIR などの引き継ぎを git_with_env で消す。branch_exists の打ち切りを不明（None）にし、本番の呼び出し元の無い is_git_repo を消す`
- `offtick-rest record: ADR §23 と進捗を書く`（この file）
- `offtick-rest record: 提出時の HEAD の検査の結果を進捗に書く`
- attempt 2: `offtick-rest repro: 評価 run の作業ツリーを tick の外で用意した後に試行が終端（取り消し・後の tick の起動の失敗）になっても作業ツリーと登録が消えること、worker の thread を起こせない鍵が他の鍵の worker を待たないことを確かめる試験（直す前は落ちる）`
- attempt 2: `offtick-rest fix: 評価 run の作業ツリーの場所を queued に戻す更新で行に書き（EvalUnstartedUpdate::Requeue）、run を起こさないまま終端になった試行の作業ツリーは起動の失敗・回復の走査が片付けて場所を消す（ForgetWorktree）。fail_eval_trial と fail_and_cleanup_eval_trial を 1 つにする。OffTickAnswers は thread を起こせない鍵の答えをその場で返し、他の鍵の worker を待たない`
- attempt 2: `offtick-rest record: 2 本目の review への対応（ADR §23 付記）・本番への移行の表の名前・API の worktree_path の説明・提出時の HEAD の検査を進捗に書く`
- attempt 3: `offtick-rest repro: 評価 run の用意（git worktree add）が走っている間に試行が終端（取り消し・後の tick の起動の失敗）になる・実効の root が変わると作業ツリーと登録が残ること、仕事が変わると同じ鍵の worker を 2 本起こすことを確かめる試験（直す前は 4 件落ちる）`
- attempt 3: `offtick-rest fix: 評価 run の用意の worker（git worktree add）が走っている間は、その場所を片付けず行の場所も消さず（remove_eval_trial_files）、場所を変えない（start_eval_trial は queued に戻すだけ）。worker が終わった後の回復の走査・起動が片付ける。OffTickAnswers は仕事が変わっても同じ鍵の worker が走っている間は新しい worker を起こさない`
- attempt 3: `offtick-rest record: 3 本目の review への対応（ADR §23 の付記 attempt 3 と文の直し、eval_trial_unclaim の置き換えの付記）と進捗`

主な変更:
- `crates/task-dispatch/src/offtick_answers.rs`（新規）: 鍵ごとの worker と答えの表 `OffTickAnswers<K, J: OffTickJob>`（取り出したら捨てる・仕事が
  変われば捨てる・600 s 使われない答えは捨てる・試験の既定はその場で待つ）。#14 と #15 が使う。
- `crates/task-dispatch/src/eval_prepare.rs`（新規）: `EvalWorktreeJob`（前の用意の残りを消して `worktree add --detach`）。
- `crates/task-dispatch/src/root_done_probe.rs`: `ProgressJob`、`facts_*` が答えを待つ間 `None`、`progress_markdown` の git を `changes::git` に。
- `crates/task-dispatch/src/dispatcher/eval_trials.rs`: `start_eval_trial` が `Result<bool, String>`（`false` は見送り）、予約枠に走っている用意を数える、
  `eval_prepare_worktree` を消した。
- `crates/task-dispatch/src/dispatcher/cos_chat/{root_done,triage}.rs`: 答えを待つ間は行の状態のまま戻る、欄 `root_done_progress`。
- `crates/task-dispatch/src/host_maintenance.rs`: 欄 `eval_worktrees` と accessor（構造の guard の一覧も更新）。
- `crates/task-dispatch/src/dispatcher/script_canary.rs`: 試験用の `copy_git_off_tick`（`#[cfg(test)]`）。
- `crates/celeris/src/doc_gardener.rs`・`daemon/tick_loop.rs`: `spawn_pass`、`tick` を private に。
- `crates/task-ops/src/changes.rs`: `git_with_env` が `GIT_DIR` などを消す。
- `crates/task-worker/src/local_worktree.rs`・`lib.rs`: `git_admin_dirs_within`、`branch_exists(_within)`、`is_git_repo` の撤去。
- attempt 2: `crates/task-core/src/routing_eval_trial.rs`・`store/eval_trials.rs`: `EvalUnstartedUpdate`（`Requeue { prepared_worktree }`・
  `ForgetWorktree`）と `eval_trial_update_unstarted`（`eval_trial_unclaim` を置き換える。SqliteStore の method の数は増えない）、条件つき UPDATE の
  helper `update_or_transition_error`（`transition_error` を統合）。migration は無い。
- attempt 2: `crates/task-dispatch/src/dispatcher/eval_trials.rs`: `start_eval_trial` が `queued` に戻す更新で場所を行に書く（前の場所と違えば先に
  片付ける）、`reconcile_eval_trials` に run の無い終端の行の片付けの腕、`remove_eval_trial_files` が run の無い試行の場所を消す、`fail_eval_trial` と
  `fail_and_cleanup_eval_trial` を 1 つに（Dispatcher の method は 2 つ減）、`score_eval_trial` が `wall_secs` を自分で計算（2 か所の同じ計算を 1 つに。
  repo-health の dispatcher module の行を base 以下に保つため）。
- attempt 2: `crates/task-dispatch/src/offtick_answers.rs`: thread を起こせない鍵はその鍵の答えだけをその場で返す（`join_all` を呼ばない）。`wait_here` も
  その鍵の worker だけ待つ。試験用の `fail_next_spawn`。
- attempt 2: `docs/api/v1/api.md` 3.133.2: `worktree_path` が入る時期と `null` に戻る条件。
- attempt 3: `crates/task-dispatch/src/offtick_answers.rs`: `take_or_start` は仕事が変わっても同じ鍵の worker が走っている間は起こさない（鍵ごとに
  worker は高々 1 本）。`is_running`。
- attempt 3: `crates/task-dispatch/src/host_maintenance.rs`: `eval_worktree_preparing`。`crates/task-dispatch/src/eval_prepare.rs`: `requeue`（`queued` に
  戻す更新と warn。dispatcher の 3 か所の写しを 1 つに）。
- attempt 3: `crates/task-dispatch/src/dispatcher/eval_trials.rs`: `remove_eval_trial_files` は用意の worker が走っている間は作業ツリーの片付けと
  `ForgetWorktree` を見送る。`start_eval_trial` は用意の worker が走っていれば場所を変えずに `queued` に戻す。
- attempt 3: 試験 `crates/task-dispatch/src/dispatcher/tests/eval_trial_dispatch/prep_terminal.rs`（新規、3 件）と `offtick_answers` の 1 件。
- attempt 3: ADR `2026-10-14-eval-trial-skip-full-source.md`・`2026-10-11-llm-source-model-routing-evaluation.md` に `eval_trial_unclaim` の置き換えの付記。

## 試験の結果
- 直す前（commit『offtick-rest repro: …』の時点）: `cargo nextest run -p task-dispatch -p celeris -E 'test(tick_git_stall_eval_start) | test(tick_git_stall_root_done_facts) | test(tick_git_stall_doc_gardener) | test(root_done_row_waiting_on_delivery)'`
  → 4 件中 1 passed・3 failed（exit 100）。3 件とも最初の「tick（`spawn_pass`）は git を待たない」の assert で落ちた（見張りが 5 s で gate を開けた。
  eval 5.4 s、root_done 6.1 s、doc_gardener 5.4 s）。通った 1 件は書き換えた既存の `root_done_row_waiting_on_delivery_*`。
- 直した後: 同じ範囲を広げた `-E '… | test(/root_done/) | test(/eval_trial/) | test(/doc_gardener/) | test(/eval_/)'` → 52 passed。
  task-worker・task-ops の `local_worktree`・`git_admin_dirs`・`branch_exists`・`changes::`・`f5_fix4` → 52 passed。
- attempt 2、直す前（commit『offtick-rest repro: 評価 run の作業ツリーを…』の時点）: `cargo nextest run -p task-dispatch -E 'test(eval_trial_cancelled_after_its_worktree_was_prepared) | test(eval_trial_failing_to_start_after_its_worktree_was_prepared) | test(spawn_failure_answers_its_own_key) | test(wait_here_joins_only_the_started_key)'`
  → 4 件とも failed（exit 100）。dispatcher の 2 件は「用意中の作業ツリーの場所が行にある」の assert（0.4 s）、offtick の 2 件は tick が a の worker を
  待って返らず、5 s の見張りが gate を開けた後の「a の worker はまだ走っている」の assert で落ちた（見張りを足す前は 600 s の timeout）。
- attempt 2、直した後: 同じ 4 件と store の `prepared_worktree_is_recorded_while_queued_and_forgotten_once_removed` → 5 passed。
  `-p task-dispatch -p task-core -E 'test(/eval_trial/) | test(/eval_/) | test(tick_git_stall_eval) | test(/offtick_answers/) | test(/store::eval_trials/)'`
  → 38 passed（store を 1 つの method にまとめた後も同じ）。
- attempt 3、直す前（commit『offtick-rest repro: 評価 run の用意（git worktree add）が走っている間に…』の時点）:
  `cargo nextest run -p task-dispatch --lib -E 'test(prep_terminal) | test(job_change_waits)'` → 4 件とも failed（exit 100）。dispatcher の 3 件は
  「取り消した試行の作業ツリーは消える」「起動に失敗した試行の作業ツリーは消える」「前の場所の作業ツリーは消える」の assert（各 0.4 s。gate を開けて
  worker を join した後も作業ツリーが残った）、offtick の 1 件は「a が終わった後に a の答えを捨てて b を起こす」の assert（走っている a を捨てて b を
  起こしていたので、b の答えが既にあった）。
- attempt 3、直した後: `-E 'test(prep_terminal) | test(offtick_answers) | test(eval_trial) | test(tick_git_stall_eval) | test(eval_)'` → 34 passed。
  `-E 'test(root_done) | test(tick_git_stall)'`（`OffTickAnswers` のもう 1 つの使い手と偽の git の試験）→ 38 passed。
- 提出時の HEAD の検査は下の節。

## 本番への移行（昇格後に運用者が読むだけで確かめる手順）
DB・config・systemd の変更は無い。昇格の後に次を読む。
1. `slow tick` の log（`tick_loop.rs`。`?report` の `step_us`）: 段 `tick_cos_chat_launch` の `cos.root_done.facts.progress_us` と、段 `tick_eval_trials` に
   進捗ファイル・評価 run の worktree の git の時間が入らない。読み・用意が遅い間（NFS の遅れ）は代わりに `off-tick git still running`
   （`what = root-done-progress` か `eval-worktree`、`key`、`running_secs`。600 s 未満は debug、以上は warn）が tick ごとに出る。doc gardener は
   `doc gardener pass still running`（300 s 未満は debug、以上は warn）。
2. active の heartbeat の遅れ: 表 `daemon_instances` の `heartbeat_at`（GUI には出ない。`GET /api/v1/releases` の `instances[]` の `role = "active"` の
   `heartbeat_at` か、`sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT instance_id, role, heartbeat_at FROM daemon_instances WHERE role = 'active'"`
   を 2 回読んで差を見る）が、root task が done になった tick・評価 run を起こす tick・doc gardener の走査の tick に、登録 repo の git が返らなくても
   tick の周期（設定の `tick_ms`。`slow tick` の閾値はその 2 倍）を超えて遅れない。
3. GUI・API: root 完了の要約の行（`root_done_summaries`）は進捗ファイルの読みの間 new（または queued）のまま、評価 run の試行は worktree の用意の間
   `queued` のまま（`GET /api/v1/routing-eval/trials` の `worktree_path` は用意を始めた tick から入る）見え、ふつう次の tick で今までと同じ遷移
   （CoS の入力・fallback の通知、`running`）になる。用意の後に取り消した試行は次の tick の log `removing the prepared work tree of a trial that never ran`
   （info）の後に作業ツリーが消え、`worktree_path` が `null` に戻る。用意の git が走っている間に取り消した・起動に失敗した試行は、git が返るまで
   `cancelled`・`error` のまま `worktree_path` が入って見え（debug log `the work tree is still being prepared`）、git が返った後の tick で同じ log の後に
   消える。
4. codex の run（`workspace-write`）: `git_admin_dirs` が 30 s で打ち切られたら `git admin dirs: git timed out; adding none`（warn）が出て、その run は
   作業ツリーの git 管理領域を `--add-dir` で足さない（commit が read-only で失敗しうる。今までは run の起動そのものが止まっていた）。
5. 中止の片付けで `branch_exists` が答えなかったら、片付けの log に不明（`Unknown`）が出てブランチが残る（今までは片付いたと記録しえた）。

## 範囲の確認
- 01M9R6N4KZH4 の提案 2・4・5 の file（`task-ops/src/delivery.rs` の `begin`、D3 の notice・`is_dirty`、host の設定）は差分に無い
  （`git diff --stat $(git merge-base HEAD main) HEAD` で確かめた）。
- repo-health の `size.responsibility-growth`: helper は dispatcher の外（`offtick_answers`・`eval_prepare`・`root_done_probe`）に置き、Dispatcher に
  method・field を足していない（`copy_git_off_tick` は `#[cfg(test)]`）。`bash scripts/dev/check-health.sh` は exit 0。

## 2 本目の review への対応（attempt 2）
- 条件 8（2 本目の reviewer run 01M9X5ZQQBSD の不合格）: 作業ツリーを tick の外で用意した後、評価 run を起こす前に試行が終端（API の `cancel`・後の
  tick の `eval_admit`・route・root・cargo target の失敗）になると、作業ツリーの dir と `.git/worktrees` の登録が残った。直し方と選択肢は
  ADR §23 の付記 2026-12-15（attempt 2）。要点: 場所を用意を始める tick の `queued` に戻す更新で行の `worktree_path` に書く（`eval_trial_update_unstarted` の
  `Requeue { prepared_worktree }`。claim 済み・run 未記録の行だけ）。run を起こさないまま終端になった試行は `fail_eval_trial`（起動の失敗）と
  `reconcile_eval_trials`（取り消し・前の daemon の残り）が片付け、片付けを回した印に場所を消す（`ForgetWorktree`。run 未記録の行だけ。結果の列は
  触らない）。store は既存の列への条件つき UPDATE 1 つの method で migration は無い。
- CoS の comment の 1（条件 5 の表の名前）: 「本番への移行」2 の `celeris_instances` を `daemon_instances` に直し、GUI に無いので API（`GET /releases`
  の `instances[]`）か読み取り専用の sqlite の問い合わせで確かめる手順にした。
- CoS の comment の 2（1 本目の reviewer の条件 8 の 2 件目）: 該当した。`OffTickAnswers::take_or_start` は thread を起こせないとき `join_all` で
  他の鍵の走っている worker（git）を待っていた（`wait_here` も同じ）。その鍵の答えだけをその場で返すよう直し、`spawn_failure_answers_its_own_key_without_waiting_for_other_workers`・
  `wait_here_joins_only_the_started_key` で確かめる（受け取った合図まで返らない仕事で、実時間に依らない。5 s の見張りは直す前に落とすためだけ）。
- 1 本目の reviewer の条件 8 の 1 件目（用意の間の取り消し）は 2 本目の不合格と同じ欠陥で、上で直した。

## 3 本目の review への対応（attempt 3）
- 条件 8（reviewer run 01M9XF3G4HA0 の不合格）: 用意の `git worktree add` が走っている間の終端で作業ツリーが残った。原因は reviewer の読みどおり
  （取り消しの直後の走査がまだ無い場所を空振りで片付け、`ForgetWorktree` が行の場所を消した）。直し方と選択肢は ADR §23 の付記 2026-12-15（attempt 3）。
  要点: 用意の worker が走っている間は、その試行の場所を片付けない・行の場所を消さない・場所を変えない。worker が終わった後の tick の回復の走査
  （終端の行）か起動（`queued` の行）が片付ける。`OffTickAnswers::take_or_start` は仕事が変わっても同じ鍵の worker が走っている間は起こさない
  （root の変更で走っている worker を捨てていた）。取り消し・(a) 起動の失敗・(b) root の変更のそれぞれに試験を足し、直す前の commit で落ちることを
  確かめた（上の「試験の結果」）。(a)・(b) は予約枠 2 で再現する（枠 1 なら用意の worker が枠を埋め、用意の間の tick は同じ試行を claim しない）。
- 条件 4 の文書の不正確さ 2 点: ADR §23 の attempt 2 の付記の「用意の後に取り消された試行は回復の走査が片付ける」を「用意が終わった後に…（用意の
  間の取り消しは attempt 3 の付記）」に直した。場所 `<root>/eval/<trial_id>/tree` を `repo`（`EVAL_WORKTREE_DIR`）に直した（2 か所）。
- advisory（health:removal_missing）: `eval_trial_unclaim` の置き換えの付記を `2026-10-14-eval-trial-skip-full-source.md` と
  `2026-10-11-llm-source-model-routing-evaluation.md` に足し、§23 の brief の `eval_trial_unclaim` にも置き換えを書いた。
- advisory（health:duplicate_implementation、`doc_gardener/tests.rs` の偽の git）: 直していない（下の未解決事項）。
- main の取り込み: main 596d6b8f に rebase した（衝突なし）。

## release gate の差し戻しへの対応（2026-12-15 21:40Z の delivery-repair）
- 差し戻しの中身: release b6662a972649 の gate の cargo-test で `task-api::browser_h3_injection production_h3_injects_once_without_exposure` だけが
  落ちた（30.5 s。内側の `inner_h3_injection` が run-login の結果 Question「Browser credential registration requested」で assert に落ちた）。
- 原因はこの task の変更の外にある（根拠と再現は下の未解決事項の 1 件目）。この task では browser の code と試験を変えていない。直すかは人が決める。
- main の取り込み: task branch を main f7edb48f（b6662a97 を含む）に fast-forward した。
- reviewer（attempt 3）が書いた細かい点 (1): `crates/task-dispatch/src/lib.rs` で orphan の doc comment（Phase F5-fix6）が `offtick_answers` の上に
  移っていたのを、`pub mod orphan;` の上に戻した。細かい点 (2) は未解決事項に書いた。

## 未解決事項
- release gate の H3 試験の失敗（上の差し戻し）。原因はこの task の外（browser の trusted login の待ちの上限）で、直していない。
  - 仕組み: run-login で controller が login page へ `Page.navigate` を送り、応答を `crates/task-worker/src/browser_cdp_sink.rs` の `TIMEOUT`（5 s）まで
    待つ（`read_response`。controller の command は `AGENT_TIMEOUT` 25 s の対象外で、`begin_login_navigation` の期限 15 s との小さい方）。Chrome は
    固定の HTTPS server の応答が来るまで `Page.navigate` に答えない。応答が 5 s を超えると `inject_h3` が `navigation_failed` を返し、`browser.rs` の
    credential_segment の Err の腕が `credential_failure_reentry` を呼ぶ。これが登録済みの credential を無効にして登録の wait を開き、run は
    Question「Browser credential registration requested」で終わる。login の文書を待つ 15 s の loop（`complete_trusted_login`）の期限切れも
    同じ `navigation_failed` になる。
  - 再現（決定的）: 試験の run-login の dispatch の前に固定の server（python）の pid に SIGSTOP を送り、戻った後に SIGCONT を送り、worker の出力の
    `browser.credential_use` の行を stderr に出す変更（commit しない。task の成果物 `/local/celeris/data/workspaces/01M9TKRZ7966JJ4ZQZ1GJFY6M6/artifacts/h3-fixture-stop-repro.patch`）を当て、
    `CELERIS_USERNS_TESTS=1 H3_STOP_FIXTURE=1 cargo nextest run -p task-api --test browser_h3_injection -E 'test(production_h3)'` を実行した。
    結果は FAIL（25.5 s）、run-login は 5.6 s、出力は `browser.credential_use: failure … "summary":"navigation_failed"`、gate と同じ Question と同じ
    assert（`inner_h3_test` の Done の assert）。
  - gate で落ちた commit: 1e5d90bab196（12-13 04:13Z、この task の commit を含まない。nextest 1195.5 s）と b6662a972649（12-15 21:40Z、nextest 1237.5 s）。
    同じ試験が走って通った gate: dc05227b8b35・9ac82755e996・58b330d8c605・596d6b8fb159・1f05dd681220（nextest 705〜986 s）と、b6662a97 を含む
    main f7edb48fadc7（22:03Z に cargo-test exit 0、9309 passed・failed 0・skipped 28、nextest 745 s）。落ちた 2 回は、nextest の時間が最も長い
    2 回（host の負荷が高い時）だった。
  - 手元: 止めない試験は HEAD（main f7edb48f）で通った（123.6 s、load 約 25）。
  - この task の差分（`git diff 1f05dd681220 b6662a97`）は browser・task-api・celeris-credentiald の file を含まない。H3 の経路の file
    （`browser.rs`・`browser_auth.rs`・`browser_cdp_sink.rs`・`browser_h3_injection.rs`・`celeris-credentiald/src`）は 1e5d90bab196 と HEAD で同じ
    （`git diff --stat` が空）。git の起動の変更（`git_with_env`・`git_admin_dirs`・`branch_exists`）は browser の経路から呼ばれていない（grep で 0 件）。
  - 未確認: gate の log には worker の出力が無い（試験は失敗時に出力を出さない）ので、gate で効いたのが 5 s（`Page.navigate`）か 15 s
    （login の文書待ち）かは確かめていない。どちらも login page の応答の遅れで `navigation_failed` になる経路である。
- 評価の試行で、run を起こさないまま終端になった試行の場所が今の実効の root の外（root を 2 度変えた場合など）だと、`ForgetWorktree` されず、
  回復の走査が tick ごとに warn を出す（reviewer attempt 3 の細かい点 (2)）。root の外の場所は消さない規則なので、記録を残すため直していない。
- `crates/celeris/src/doc_gardener/tests.rs` の偽の git は task-dispatch の `GitGate` と同じ形の写し（reviewer の advisory）。crate が違い、
  `GitGate` は task-dispatch の `#[cfg(test)]` の中にあるので、共有するには試験用の crate か feature が要る。この task では寄せていない。
- main の進捗 `2026-12-14-dep-wait-offtick.md:89` と `2026-12-14-repair-finish-offtick.md:92` の「本番への移行」も存在しない表 `celeris_instances` を
  指している（正しくは `daemon_instances`）。別の task の進捗なのでこの task では直していない。
- 実効の root（local-machine settings）が用意と起動の間に変わった試行は、前の root の用意の git が終わるのを待ち、前の場所を片付けてから新しい root に
  用意し直す。前の root が
  今の実効の root でも固定なしの root でもなければ、今までの終端の片付けと同じく root の外として消さずに warn だけ残す。
- 表の #16（review の判定の材料）・#18（run の文脈の `repo_doc_items`）と、§20 が残した段の統合・WU の完了処理の git は tick に残る。
- live handoff の間に旧い daemon の評価 run の用意の git が残り、新しい daemon の用意と同じ worktree に重なると、試行が `error` になりうる（ADR §23）。
- `offtick_answers` に寄せたのは #14・#15 だけ。§18・§20〜§22 の表（`ReviewSyncRuns`・`WuPrepareRuns`・`DepIntegrationReads`・`RepairFinishRuns`）は
  単位ごとの規則を持つので寄せていない。

## 提案
1. 表の #16・#18 と §20 の残り（段の統合・WU の完了処理）を同じ原則で移す task。
2. §18・§20〜§22 の worker の表のうち、規則が同じ部分（鍵ごとの worker・答え・捨てる時刻・試験の既定）を `offtick_answers` に寄せる整理。
3. 評価 run の用意と handoff の重なり（上の未解決事項）: 試行の dir に用意の印（pid と instance id）を置き、別の instance の用意が生きている間は
   消さずに待つ。
4. H3 試験の失敗（上の未解決事項）を別の task にするなら、次を人が決める: (a) controller の login の `Page.navigate` の待ちを login navigation の
   期限（15 s）まで延ばすか。本番の daemon 経路（`browser.rs`）も同じ code を通るので、login page の最初の応答が 5 s を超えるだけで登録済みの credential が無効になり、
   再登録を求められる（launcher の経路は確かめていない）。
   (b) 試験が失敗時に worker の出力（`browser.credential_use` の summary）を assert の文に出すようにする（gate の log だけで原因の code が分かる）。
5. root の外に残った終端の試行（上の未解決事項）の warn を、場所の記録を残したまま 1 回に絞る。

## 提出時の HEAD の検査（release gate の差し戻しへの対応。main f7edb48f への fast-forward の後、commit『offtick-rest record: release gate の H3 試験の
失敗の原因と根拠を進捗に書き、…』の HEAD で実行。その後の commit はこの節だけ）
- `bash scripts/dev/test-affected.sh` → exit 0（960 s）。基準 `git merge-base HEAD main`（差分は `task-dispatch/src/lib.rs` の doc comment と進捗）。
  対象 crate: celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。nextest 4244 passed（16 slow）・11 skipped。script bundle の SKIP 0 件。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（171 s）。`cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → ok。
- H3 の試験（`CELERIS_USERNS_TESTS=1 cargo nextest run -p task-api --test browser_h3_injection`）→ 3 passed（main f7edb48f の HEAD、変更前に実行。
  この後の変更は doc comment と進捗だけ）。
- 下の attempt 3 の検査は前の提出の記録で、上の実行が置き換える。

## 提出時の HEAD の検査（attempt 3。main 596d6b8f への rebase の後、commit『offtick-rest record: 3 本目の review への対応…』の HEAD で実行。
その後の commit はこの節だけ）
- `bash scripts/dev/test-affected.sh` → exit 0（1300 s）。対象 crate: celeris・celeris-campaign・celeris-credentiald・celeris-mcp・celeris-script・celerisctl・
  e2e・llm-proxy・routing-eval・task-api・task-core・task-dispatch・task-ops・task-worker。nextest 9250 passed（12 slow）・35 skipped。web の typecheck
  （tsc -b）と unit 試験、`test-ts-verify.sh` も走った。script bundle の SKIP 0 件。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（109 s）。`cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh` → exit 0（`repo-health: verdict=pass … new=0 worsened=0`、base 596d6b8f）。
- `sh scripts/dev/progress-index.sh --check` → ok。
- attempt 1・2 の検査（基準 dc05227b・9ac82755）は前の提出の記録で、上の実行が置き換える。
