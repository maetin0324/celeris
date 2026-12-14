---
title: tick-git-stall probe の完了通知と fixture の出来事待ち
tasks: [01M9RN5S1F6MTQVJC0ST06BZV8]
status: blocked
updated: 2026-12-13
---
# probe の完了通知と fixture の出来事待ち

完了日: 未完了（範囲 check の計画修正待ち）

commit: `phase 1: wait for repo probe completion events`

## 守る契約と失敗分類

基準は `$CELERIS_WU_BASE`。継承対象の3件は既に祖先にあるため重ねて取り込まない。`inherit.md` にある指定 continuation 試験の単独成功は、旧offtickの244件・campaign 1件の成功を意味しない。旧失敗群の再分類と fixture 修復は後続 `dispatch-fixtures`、campaign の停止境界は `campaign-boundary` が扱う。

この単位の原因は `wait_for_repo_facts` が非同期 probe の完了を2ms sleepで poll していたこと。probe の完了・世代破棄・query の追加を同じものと扱わず、出来事を受けて既存の準備処理を再確認する必要がある。既存の base 選択試験は答えだけを確認し、読みと待機の間の通知取り逃しや複数待機者を検査していなかった。

## 実装と撤去

設計判断と7項目の実装前 brief は ADR `2026-12-13-tick-git-nfs-stall.md` §11 に先に記録した。

- `repo_facts::Flight::drop` が実行中枠を解放し、その後に完了連番を更新して全待機者へ通知する。publish の成功・エラー・古い世代の破棄のいずれでも drop で通知する。invalidate は枠を解放せず通知もしない。
- 試験用の待機口は既存の `dispatcher/tests/hooks.rs` に置いた。読みの前に連番を取得し、読みが pending なら連番が変わるまで Condvar で待つ。通知済みなら待たずに再読する。30秒の既存上限は延長しない。時刻の経過を成功条件にしない。
- 既存 `try_task_workspaces_for` / `base_for` を再実行し、答えとquery・世代の照合は既存 owner に任せる。完了通知自体は base の答えでも成功でもない。同期git・新たなbase選択・fallbackを追加しない。
- `tests/mod.rs` のsleep pollを撤去。`planned_workspaces` と tree_branches の既存3呼出しがcacheを明示的に渡す。既存assertは保持した。この呼出し変更は新しい待機口への配線のみで、dispatcher fixture 全体の修復を含まない。
- Dispatcher の本体interfaceやTestHooksのfieldは追加しない。D6・task-api・stranded・DB/configは変更しない。

## 証拠（提出時の HEAD で実行）

- `cargo nextest run -p task-dispatch -E 'test(tick_git_stall_repo_) or test(worktree_base_of_a_tree_child) or test(wu_cp_repro_reclaimed_with_zero_continuations_gets_the_checkpoint)'` → exit 100、7件中6 passed・1 failed・2133 skipped。通知とbaseの6件は成功。指定continuationは `wu_continuation_checkpoint.rs:276` の `worker started: Elapsed(())` で失敗。
- 失敗分類: fixture の `dispatch_continuation` は `d.tick()` を1回だけ呼びworker開始を待つ。一方 `dispatch_run.rs:46-48` は `try_task_workspaces_for` が pending なら `Ok(false)` で起動を見送る。probe完了後に次のdispatchを起こす出来事待ちがfixtureに無い。checkpointを渡す処理へ到達する前の失敗であり、checkpointのassertを弱める根拠にはしない。後続 `dispatch-fixtures` は `wait_for_repo_facts(&d.repo_facts, || d.try_task_workspaces_for(task))` による準備後にtickする修復を担当する。非gitのfixtureでは `Ok(None)` も準備完了なので、worktreeの存在を要求する `planned_workspaces` の `expect` は使わない。
- `bash scripts/dev/test-affected.sh --list` → exit 0、celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。web型検査/unitはこの差分では対象外。
- `bash scripts/dev/test-affected.sh`（sandbox）→ exit 2。repo-healthはexit 0、新規/悪化0。試験開始前に `/run/user/1001/celeris/check-slots/slot-0.lock` がread-onlyで停止した。bundleのoffline生成もsandbox内では失敗。製品の試験失敗とは分けて記録する。
- 同じ `bash scripts/dev/test-affected.sh` をホスト検査枠への書込を許可して実行 → exit 100。repo-healthはexit 0、新規/悪化0、検査器自身の試験も成功。bundle生成は成功。nextestは4,196件中3,951 passed・245 failed・11 skipped（509.587秒）。task-dispatch 244件、campaign 1件。doc testはnextest失敗により未到達。webは上記のとおり対象外。終了時に試験一時ディレクトリの `own-eval` 削除 permission denied も出たが、主コマンドのexitは試験失敗の100だった。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（1分39秒）。vendor deno_core の既存deprecated warningは出るが、workspaceの検査は成功。
- `cargo fmt --all -- --check` → exit 0、差分なし。
- `cargo nextest run --workspace -E 'package(=task-dispatch) and (test(tick_git_stall_repo_) or test(worktree_base_of_a_tree_child))'` → exit 0、対象6 passed・2134 skipped。workspaceの全件実行ではなく通知とbase試験だけをfilterした。初回のcontinuation失敗をこの成功へ付け替えていない。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。snapshotからの変更は6 path（repo_facts、tests/hooks・mod・tree_branches、ADR、本記録）。これはpath列挙の成功であり、承認範囲検査の成功ではない。前回の「対象外pathなし」は誤りだった。`git diff --check` → exit 0。
- 最後の同期後から検査までコードの変更・mainの取り込みはない。全体nextest、一括doc testの直接実行、browser/userns、release/verify/promote、本番操作は行っていない。

## 現在の失敗の分類と後続owner

一覧はこのrunの絶対成果物ディレクトリ `/local/celeris/data/workspaces/01M9RN5S1F6MTQVJC0ST06BZV8/wu/probe-events/artifacts` の `affected-failures.txt`、module集計は `failure-classification.json`、各試験のpanic位置と症状は `failure-symptoms.json` に保存した。rawは `test-affected-authorized.log`。全245件を収録したが、症状の集計を根本原因の確定とは扱わない。

- `dispatch-fixtures`: 指定continuationを含むworker開始待ちtimeoutは14件。ほかに `Option::unwrap(None)` 97件、単純な件数等の `left == right` 46件、`routing_decided` 24件、`execution_gated` 14件などがある。probe前提の不足が疑われるが、個々の契約をownerで確認してから既存assertを保って修復する。通知待機の `repo facts did not finish` は0件。
- `dispatch-fixtures` の conversation owner: `conversation_cos` の7件は `repo_facts.rs:75` の `spawn_blocking` にTokio runtime無しで入ってpanicした。同期fixtureの準備をhooksの同じ待機口へ寄せる必要がある。本番のtickはruntime上なので、これを理由に同期gitを戻さない。
- `campaign-boundary`: `recovery_notice_after_wait_stall_repro` は `dagbench_process.rs:1594` でgit shimが発火せず、control 1がexit 0で先に終了した。撤去されたgit読出しを停止点にする契約の修復が未了。元の保存境界を守る停止点へ直す。
- probe通知/baseの対象6件は全て成功。既存の世代破棄で枠を保持するassert、tree childのbaseを検査するassertは保持した。

## 未解決

旧244件の全件分類・continuation fixture の修復・campaign の停止境界・marker/固定rootの契約・配送の検証は後続ownerの範囲。この単位の成功とは分けて扱う。

## 本番への移行

この単位のDB/config変更は無し。本番hostの変更・再起動は行わない。親taskのcloseoutで昇格後の観測手順をまとめる。

## 提案

無し。

## 再実行: 範囲検査の不合格（計画修正待ち）

基準は `$CELERIS_WU_BASE`。この再実行では実装を変更していない。

- 指定された範囲検査を同じcwdからそのまま実行 → exit 1、`out of scope: crates/task-dispatch/src/dispatcher/tests/tree_branches.rs`。前回の不合格を再現した。
- 原因: `tests/mod.rs` から `tests/hooks.rs` へ移した待機関数は、通知元を明示する `&RepoFacts` 引数が必要。`tree_branches.rs` の既存3呼出しにも同じ引数の追加が必要だが、計画の許可pathにこのfileが無い。差分は3呼出しの引数追加だけで、baseのassertは保持している。
- この3呼出しだけを戻すと新しい関数の引数不足になる。旧sleep pollの併設、別の通知経路、共通interfaceへの局所hookでは回避しない。
- 必要な計画修正: probe-eventsのexpected_write_pathsと範囲checkの両方に `crates/task-dispatch/src/dispatcher/tests/tree_branches.rs` を加える。既存base選択試験の配線修正としてこの単位が所有する。
- 今回は範囲不一致の診断と記録のみ。test-affected・clippy・fmtは再実行しておらず、上記の前回実行結果を今回の合格とは扱わない。245件の既知の失敗と後続ownerは上記のまま。
- commit件名: `phase 1: report probe-events scope check omission`。doneは返さず `yield.plan_issue` を申告する。
