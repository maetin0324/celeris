---
tasks: [01M9RN5S1F6MTQVJC0ST06BZV8]
---
# ADR 2026-12-13: repo probeの未完了を回復時の結果欠落とRust checkout欠落にしない

状態: Accepted。親ADR `2026-12-13-tick-git-nfs-stall.md` D5の不明と非gitの区別を、回復とCargo target選択にも適用する。

## 実装前 brief

1. 原因: 再起動直後の `task_workspaces_for` はprobe pendingをNoneへ畳む。lease/WU回復が誤ったplain pathからresult.jsonを探し、保存済みの結果を欠落とみなしてrequeueする。祖先checkoutを探すCargo target選択もpendingを欠落とみなす。
2. owner: `dispatcher::leases::reclaim_expired_leases`、`dispatcher::work_units::reconcile_parallel_tasks` と `take_over_handed_off_checks`、`workspaces::cargo_target_fallback` と `dispatch_run::dispatch_one`。architecture-mapのdispatcherと作業場所の責務。
3. 再利用: `try_task_workspaces_for` の既存のpending/Ok(None)/worktreeの区別、SQLiteのlease・WU・run行、既存の結果ファイルと祖先探索。
4. 選択: pendingならそのtaskの回復・dispatchを見送り、次tickで同じqueryを再確認する。同期git・sleep・timeout延長、fixtureだけの事前準備で製品の欠陥を隠す案は採らない。
5. 追加: Cargo fallbackの戻り値に既存と同じpendingのResultを伝播する。永続状態・fallback・port・configは追加しない。
6. 撤去: 回復候補と祖先checkoutのpendingを欠落として進む経路。0/1のbase選択・非gitのOk(None)の意味を変えない。
7. 不変条件: lease-single-holder、SQLite正本、events追記専用、保存済み結果を回復してrunを重複させないこと、祖先Rust checkoutのtarget選択。生存run・検査・統合のlease延長は従来の判断を優先し、回収書込の前でprobeを確認する。既存の回復/target_env試験が不具合を検出する。probe pending時の無変更も既存回復試験に加え、初回のqueryが常にpendingを返す性質で決定的に確認する。

D6、task-api、task-ops stranded、DB/configは変更しない。本番操作無し。

## ownerの共通判定

dispatchと回復はいずれも「taskのrepoと、必要なら祖先Rust checkoutのrepo入力が準備済み」を要求する。同じ条件を `workspaces::workspace_facts_ready` にまとめて使う。回復候補の既存の見送り条件へ組み込み、巨大なdispatch_oneとwork_unitsに責務・行を足さない。source-size検査のために意味の違う処理を移さず、同じ入力条件だけをworkspaces ownerへまとめる。

`workspace_facts_ready` はworkspaces内の通常の関数とし、Dispatcherのmethodを追加しない。既存のquery口を使うためのowner内の合成判定で、共通interfaceにhookを足さない。

準備確認とlease取得の間にcache世代が変わりうるため、起動に使うCargo fallbackはroot固定後・lease取得前に既存queryで読み取り、pendingならまだ書込をせず見送る。読み取った値をそのrunへ渡し、lease取得後に再読してpendingをNoneへ畳む経路を残さない。共通関数 `workspace_inputs` は既存のpending Resultと必要な導出値を返し、回復側はその準備成否を使う。
