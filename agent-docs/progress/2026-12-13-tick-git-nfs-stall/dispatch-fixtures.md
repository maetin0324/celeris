---
title: 非同期repo probe後のdispatcher fixture修復
tasks: [01M9RN5S1F6MTQVJC0ST06BZV8]
status: done
updated: 2026-12-14
---
# dispatcher fixture修復

基準は `$CELERIS_WU_BASE`。完了日: 2026-12-13。

このWUのdispatcher修復を完了した。最新の影響試験はtask-dispatch失敗0、全体4195 passed・campaign 1 failedでexit 100。workspace clippyとfmtはexit 0。親taskの影響試験全体の合格は、campaign-boundaryの修復と統合後の再検査を待つ。

## 実装前 brief

1. 根本原因: continuation fixtureはprobeがpendingで起動を見送った1 tick後にworkerを待つ。checkpointの受け渡し前にtimeoutする。他の244件は同因と仮定せず現在の一覧を採る。
2. 責務owner: `dispatcher/tests/wu_continuation_checkpoint.rs::Fixture::dispatch_continuation`、共通の準備は `tests/hooks.rs::wait_for_repo_facts`。本体はarchitecture-mapの作業場所owner `dispatcher::workspaces`。
3. 再利用: probe-eventsの出来事待ちと `try_task_workspaces_for`。非gitの `Ok(None)` も準備完了として扱う。
4. 選択肢: tickを反復するsleep pollやtimeout延長ではなく、既存の準備完了を待ってdispatchする。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去: continuation fixtureの1 tick即時起動の仮定。既存assertは撤去しない。
7. 不変条件: 現在窓・回収後窓・credential再開・replan窓のcheckpointとrun一件のassertを維持する。既存試験は値を検査するが非同期probe完了後の再dispatchを行わないため値の検査に到達できていなかった。

## 失敗分類・検査

前回probe-eventsのfailure-classification.json・failure-symptoms.json・affected-failures.txtを確認。worker開始待ち14件、unwrap97件などは症状のみ。campaignは別unitの未解決として区別する。今回の結果は以下へ追記する。

## 未解決

dispatcherの残件は無し。campaignの既知1件、base・deliveryの契約確認と統合後の全体検査は各unit担当。D6・task-api・task-ops stranded・DB/configを変更していない。

2026-12-14 追記（task 01M9SF7CEZETH07YRME1Q881YS の record）: 冒頭と上の「campaign-boundary の修復と統合後の再検査を待つ」「各 unit 担当」は済んだ（[campaign-boundary](campaign-boundary.md)・[base-contract](base-contract.md)・[delivery-contract](delivery-contract.md)、closeout の検査は [offtick.md](offtick.md) §6）。

## 本番への移行

DB/config変更無し。本番操作無し。

## 提案

無し。

## continuation・同期conversation fixture

- continuation: `cargo nextest run -p task-dispatch -E 'test(wu_continuation_checkpoint)'` → exit 0、8 passed・2132 skipped（1.170秒）。probe準備後にdispatchするのみで、現在窓・回収後窓・credential/replan窓・run一件のassertを保持。
- 同期conversationのownerは `tests/mod.rs::run_extras_reading_lineage` と `conversation_cos.rs` のactions fixture。既存helperがruntimeを作ってblocking probeの完了を待ち、非gitの `Ok(None)` を含めて準備する。assert・本体のruntime契約は変更しない。既存同期fixtureはprobe追加前にはruntimeを必要とせず、この準備をしていなかった。

- worktree検査fixture: `local_worktree_for` は本体workspaces内にあった試験専用の既存口。pendingと非gitを同じNoneにしていたため、初回のbase選択直後のunwrapが失敗する。既存口をtests/mod.rsへ移し、同じ出来事待ちで準備してから既存のOptionを返す。呼出し側のunwrap/assertは保持。本体のworkspacesは試験専用口を撤去するだけで、製品のqueryやNoneの意味は変えない。

- tick直後のrouting/gate/run検査: 共通fixture `hooks::tick_after_repo_facts` が既存storeのtask一覧を読み、同じquery/出来事待ちでrepo入力を準備してからtickを一回だけ実行する。tick反復や成功までのretry、sleep、timeout延長は追加しない。通常のtickやFIFO再現はこのfixtureへ置換しない。準備済み入力についての1 roundのgate・run件数のassertを維持する。各試験に別の待機口を増やさず、fixture ownerを同じ関数にまとめる。既存試験では同期gitの完了が暗黙の前提だった。修復効果と別原因は次の全件実行で分離する。

## 現在一覧（continuation修復後、共通fixture修復前）

`cargo nextest run -p task-dispatch` → exit 100、2140件中1902 passed・238 failed・0 skipped、182.626秒。全workspace実行ではない。
旧244件との照合では8件（continuation全件）が解消し、追加2件（cleanup_and_disk::disk_watch_tick_phase_holds_coding_until_pressure_recovers、lane_assist::unclassified_subject_waits_for_the_classification_then_launches_with_it）が失敗。追加2件も既存一覧と別に保持する。campaignはこの実行の対象外であり成功扱いしない。
成果物: runの絶対artifactsディレクトリの `dispatch-baseline.log`、`baseline-failures.txt`、`baseline-comparison.json`、`baseline-failure-symptoms.json`。症状だけからの分類は未確定と明記した。次の実行との差で修復対象を確定する。

## 共通fixture修復後の中間結果

`cargo nextest run -p task-dispatch` → exit 100、2140件中2113 passed・27 failed・0 skipped、219.783秒。238件から27件へ減ったが合格ではない。`fixture-repair-failures.txt` に全残件。追加のstale_priorityは、それまで初回unwrapで止まり未到達だった順序assertの失敗。同tick中にsourceをcommitするfixtureがcache世代を更新していなかったため、ref変更後に既存invalidateを呼ぶ。

残件の製品側原因はADR `2026-12-13-tick-git-nfs-stall.md` §12（当初は別ADRに記録し、再提出で§12へ移した）に実装前briefと設計を記録してから修復する。回復時にpendingを結果欠落と誤認する3経路を見送り、非gitの子taskのRust checkout選択で祖先のpendingをdispatch前へ伝える。既存の回復試験には、初回pending時に終了eventを積まず同じrunを保つassertを追加する。task_dir未確定からの誤requeueはfixture事前待機だけで隠さない。

## owner修復後の中間結果

`cargo nextest run -p task-dispatch` → exit 100、2140件中2131 passed・9 failed・0 skipped、220.385秒。前回27件は全解消。新guardのため準備が必要になったcex_lease_restart 3件、orphan_takeover 1件、ownerless_runs 1件、work_units 4件は、回復の即時効果を検査するfixtureで同じ共通準備口を使う。回復run・終了event・並列数・restart_reconcile・統合commit件数のassertを保持する。新たな9件も全件一覧に加える。

commit件名:
- `phase 1: repair dispatcher fixtures and defer pending workspace recovery`
- `phase 1: prepare repo facts in immediate lease recovery fixtures`

最終の影響試験はこれらのcommit後、最後の同期後の提出対象HEADで実行する。旧reproのred件名とexit 100は親のrepro.mdから変更せず、今回の中間失敗とは区別する。

## 必須検査のsource-size差し戻し

最初の `bash scripts/dev/test-affected.sh` → exit 1。試験開始前のrepo-healthで、work_units.rsの既存超過の本体2037行に7行を足した増加と、dispatch_oneの巨大関数の増加を拒否された。試験の不合格とは区別する。責務を分割するためだけの移動や閾値変更はせず、dispatch・回復の同じ入力条件をworkspaces::workspace_facts_readyへまとめた。work_unitsでは既存の候補見送り条件に同じ判定を組み込む。祖先checkout pendingも回復前に確認する。巨大な2 ownerの差分は合計4行追加・5行削除となり、判定を弱めていない。commit件名: `phase 1: share workspace input readiness in the workspace owner`。

修正後の必須影響検査を再実行中。今回の検査対象はceleris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。`--list` はexit 0で、webの型検査/unitは対象外。全workspace nextest・一括doc testの直接実行・browser/userns・release/verify/promote・本番操作は行わない。

2回目の `test-affected.sh` も試験開始前にexit 1。source-sizeは成功したが、共通判定をDispatcherのmethodにしたため既存超過のmethod数が1件増え、健全性が拒否した。判定をworkspaces内の通常の関数へ変更し、methodを足さない。commit件名: `phase 1: keep workspace readiness outside the dispatcher method interface`。3回目の影響検査を開始した。

3回目の影響検査では健全性pass（新規・悪化0）、検査器自身の試験も成功した。ただしhealth開始後に、確認後のcache無効化をNoneに畳まないためCargo入力をroot固定後・lease取得前にsnapshotする修正を行った。そのため3回目はcargo build途中で中断（exit 130、nextest未実行）。成功扱いにせず、修正後の提出対象HEADで `test-affected-head.log` へ最初から実行する。commit件名: `phase 1: snapshot cargo workspace inputs before acquiring a lease`。共通関数の名前は当時 `workspaces::workspace_inputs`（再提出で既存の `cargo_target_fallback` へ統合して消した。下の「再提出」節）。

## 提出対象HEADの影響試験

最後の同期後、最後のコードcommit `phase 1: snapshot cargo workspace inputs before acquiring a lease` の内容で実行。以後コード変更なし。

- `bash scripts/dev/test-affected.sh` → exit 100。repo-healthはpass、新規・悪化0。検査器自身の試験は成功。nextestは4196件中4195 passed・1 failed・11 skipped（491.131秒）。task-dispatch失敗0。失敗はcampaignの `recovery_notice_after_wait_stall_repro` だけで、`dagbench_process.rs:1594` の「git shimが発火せずcontrol 1がexit 0」。doc testはnextest失敗で未到達。web型検査/unitは `--list` のとおり対象外。
- 全件の失敗を `final-failures.json` に保存し、旧244件と追加11件の全255件を `failure-classification.json` で照合した。製品5件（回復結果の欠落誤認2件・祖先Rust checkout入力3件）とfixture250件は全て今回のtask-dispatch失敗0で解消を確認した。症状97件のunwrapやworker待ち14件を同一根因と決めつけた分類ではない。
- 最終の失敗1件は `campaign-boundary` の担当で未解消。このWUのdispatcher修復と、親taskの影響試験全体の合格は分ける。親taskの全受け入れ条件を満たしたとは報告しない。
- `cargo fmt --all -- --check` → exit 0、差分なし。`sh scripts/dev/progress-index.sh --check` → exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0、49 path。dispatcher owner内のRustと本WUのADR・進捗だけで、列挙したpathのowner範囲外は0。D6、task-api、task-ops stranded、DB migrationへの差分も0。これは前unitの不一致を成功へ付け替える記録ではなく、本WUの変更snapshotに対する確認である。
- `sh scripts/dev/check-doc-links.sh`、`sh scripts/dev/check-adr-numbers.sh` → exit 0。`git diff --check` → exit 0。

- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（1分25秒）。

最後のコード変更後の提出内容で検査し、その後コード変更・main取り込み・rebase・mergeは無い。最終の文書更新は検査結果と完了状態の記録だけである。

## 最終のcommit件名

- `phase 1: repair dispatcher fixtures and defer pending workspace recovery`
- `phase 1: prepare repo facts in immediate lease recovery fixtures`
- `phase 1: share workspace input readiness in the workspace owner`
- `phase 1: keep workspace readiness outside the dispatcher method interface`
- `phase 1: snapshot cargo workspace inputs before acquiring a lease`
- `phase 1: record dispatcher repair validation and campaign remainder`
- `phase 1: fold pending workspace readiness into cargo_target_fallback and move its ADR into tick-git-nfs-stall`
- `phase 1: record dispatch-fixtures resubmission checks`

旧reproのredは[元の記録](repro.md)の件名とexit 100を保持する。今回の失敗分類・owner修復・中間検査はそれぞれ別の記録であり、redを今回の合格へ付け替えない。新たな設計は[ADR §12 回復とCargo入力のpending](../../adr/2026-12-13-tick-git-nfs-stall.md)に記録した。

- `cargo nextest list --workspace -E 'package(=task-dispatch)' --message-format json` → exit 0。task-dispatch本体2133件、policy_close 7件、計2140件・ignored 0を確認。上記の影響試験でこの全件の失敗0、したがって2140件成功。試験の追加実行ではなく、対象一覧の照合である。
- 最終の文書更新後もdoc links・ADR名・進捗index・scope列挙・diff検査がexit 0。変更49 path、owner/ADR/本WU進捗の範囲外0。fmtも再度exit 0。

## 再提出（WU check の不合格 2 件の修復）

前回の提出は、run の後の WU check 2 件で不合格だった。どちらも試験の失敗ではない。

1. 範囲 check（exit 1）: 別 ADR `agent-docs/adr/2026-12-13-pending-repo-recovery.md` が承認範囲の外だった。内容を [ADR §12](../../adr/2026-12-13-tick-git-nfs-stall.md) へ移し、別 ADR を消した。
2. `celeris:repo-health/1`（exit 1）: `size.responsibility-growth` の module `crates/task-dispatch/src/dispatcher` の本体の行が `$CELERIS_WU_BASE` の 31994 から 32006 へ増え、worsened だった（前回の test-affected の health は基準が `git merge-base HEAD main` で、この悪化を拾わなかった）。原因は新しい free 関数 `workspaces::workspace_inputs`（16 行）が既存の `cargo_target_fallback` と同じ問い（自分と祖先の repo の事実がそろったか、代わりの checkout は何か）を二重に持っていたこと。

直し方: `Dispatcher::cargo_target_fallback` の戻り値を `CargoTargetInput`（`Result<Option<CargoTargetFallback>, ()>`）に広げ、判定の正本をこの 1 つにした。`Err` は pending、`Ok(None)` は Remote か先頭が git の repo、`Ok(Some)` は従来の代わりの checkout。`workspace_inputs` を消し、`dispatch_one`（入口と lease の前の読み）・`reclaim_expired_leases`・`reconcile_parallel_tasks`・`take_over_handed_off_checks` は `cargo_target_fallback` の成否を見る。`cargo_target_repo` も同じ答えから作る。入口の `repo_facts_pending` の debug log は前回消していたので戻した。Dispatcher の method は増やしていない。判定・assert・試験は変えていない。

守る不変条件: pending を欠落・非 git に畳まない（回収で保存済みの結果を捨てない、祖先の Rust checkout を見落とさない）、Remote と先頭が git の task には代わりの checkout を渡さない（従来の dispatch_one の条件と同じ）。既存の回収・target_env・continuation の試験がこれを検出する（task-dispatch 全件に含まれる）。新しい試験は足していない。

検査（提出時の HEAD、コードの commit `phase 1: fold pending workspace readiness into cargo_target_fallback and move its ADR into tick-git-nfs-stall` の後。main の取り込み・rebase は無い）:
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base "$CELERIS_WU_BASE" --head HEAD --policy-version 1` → exit 0、verdict pass、new 0・worsened 0。module の本体の行は 31994 → 31990。
- WU の範囲 check（計画の cmd をそのまま）→ exit 0、49 path、範囲外 0。
- `cargo nextest run -p task-dispatch --no-fail-fast` → exit 0、2140 passed・0 skipped（184 秒）。
- `bash scripts/dev/test-affected.sh` → exit 100。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。repo-health pass（worsened 0）、検査器の自己試験も成功。nextest 4196 件中 4195 passed・1 failed・11 skipped（585 秒）。失敗は前回と同じ campaign の `dagbench_process recovery_notice_after_wait_stall_repro`（git shim が発火せず control 1 が exit 0）だけで、`campaign-boundary` unit の担当。task-dispatch の失敗は 0。doc test はこの失敗で未到達。web の型検査・unit は対象外。この exit 100 は合格ではなく、親 task の影響試験全体の合格は campaign-boundary の修復と統合の後の再検査で決まる。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
