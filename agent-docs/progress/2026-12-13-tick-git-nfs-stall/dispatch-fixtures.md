---
title: 非同期repo probe後のdispatcher fixture修復
tasks: [01M9RN5S1F6MTQVJC0ST06BZV8]
status: running
updated: 2026-12-13
---
# dispatcher fixture修復

基準は `$CELERIS_WU_BASE`。完了日: 未完了。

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

task-dispatch全件の現在一覧とowner別の修復。campaign・base・deliveryは各unit担当。D6・task-api・task-ops stranded・DB/configを変更しない。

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

残件の製品側原因はADR `2026-12-13-pending-repo-recovery.md` に実装前briefと設計を記録してから修復する。回復時にpendingを結果欠落と誤認する3経路を見送り、非gitの子taskのRust checkout選択で祖先のpendingをdispatch前へ伝える。既存の回復試験には、初回pending時に終了eventを積まず同じrunを保つassertを追加する。task_dir未確定からの誤requeueはfixture事前待機だけで隠さない。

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
