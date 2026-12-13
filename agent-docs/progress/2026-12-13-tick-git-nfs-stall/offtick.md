---
title: tick-git-stall offtick — 配送 pass と handoff の排他、repo probe
tasks: [01M9R6N4KZH4GBNCC9F5RAY3WN]
status: running
updated: 2026-12-13
---
# offtick: 配送 pass と handoff の排他、repo probe

未完了。基準は `$CELERIS_WU_BASE`。この記録は実装途中の checkpoint であり、受け入れ検査の合格報告ではない。

## 実装前 brief
1. 根本原因: tick が登録 repo の git を同期に待ち、heartbeat・handoff・dispatch が止まる。
2. owner: `daemon::tick_loop`、`delivery`、`instance::Supervisor`、`dispatcher::workspaces`。
3. 再利用: `SingleFlight`、`spawn_blocking`、配送 CAS、workspace marker。
4. 採用: ADR D2〜D5 の worker・書き込み gate・repo probe。D6 の `delivery::begin` は変更しない。
5. 追加状態: process 内の gate と、git から導く probe の答え。fallback・port は追加しない。
6. 撤去: 同期の配送 pass と、既存 worktree の base の git 再解決。
7. 不変条件: 単一の active、配送・release の判定、DB を正本とすること、events の追記専用。既存 assert は保持する。

## 実装中の変更
- `daemon/tick_loop.rs`: `delivery::tick` の同期呼び出しを削除し、`spawn_pass` を呼ぶ。
- `delivery.rs`: SingleFlight の guard を持つ blocking pass。MergeQueued の claim の後に gate を取得し、Merging CAS〜merge/push/保存/準備起動を同じ guard で守る。push 再試行、他の状態の保存にも gate を配置。
- `delivery_writes.rs`: std の mutex 1 つで closed と writing の印を保持。書き込み段の長さも記録する。
- `instance.rs`: `step` の入力で gate を受け、書き込み中は heartbeat の後 Stay。閉じてから draining を保存し、要求元の再検査で保存しなかったら再び開く。
- `single_flight.rs`: stranded_sweep の SingleFlight をそのまま移動。delivery → daemon の新しい循環を避け、既存の sweep と同じ実装を使う。
- 新しい `tick_git_stall_handoff_*` 単体試験: gate の開閉、書き込み段を保持したまま Supervisor の heartbeat が進むこと、閉じた後の配送行・event・git の不変。

## 検査（途中）
- `cargo check -p celeris --tests`: exit 0（最初の gate 配線時点。以後の追加試験・SingleFlight 移動の後は未確認）。
- `cargo fmt --all`: 実行。最終 `--check` は未実施。
- `cargo nextest run -p celeris --lib -E 'test(tick_git_stall_handoff_)'`: exit 0、3 passed。後続の guard 範囲整理前。

## 未解決・次の作業
- D5 の repo probe と marker 正本の経路は未実装。既存 repro の worktree_base 2 件は未解消。
- 配送の gate 範囲を再点検する。Preparing の JSON 読みと Ready/Blocked の再配送 ref 読みは guard の前へ移動済み。auto_resolve は git の変更を含むため段全体を守るが、limit_request のような読みだけの枝はなお整理・確認が必要。
- gate を開いたまま開始し読みの途中で handoff が成立する実経路の回帰試験、および fake merge を止めた書き込み段の試験を補う。
- 全 `tick_git_stall_*`、配送既存試験、test-affected・clippy・fmt、scope を最終 HEAD で実行する。
- D5 に伴う配送 merge 後の probe cache の破棄を接続する。

## 提案
なし。範囲・方式は既存 ADR と人の決定に従う。

## checkpoint の検査と commit
以下は checkpoint 提出時の HEAD と同じコードで実行（最後の同期以降。基準 `$CELERIS_WU_BASE`）。
- `cargo nextest run -p celeris --lib -E 'test(delivery::) | test(instance::) | test(tick_git_stall_handoff_) | test(stranded_sweep_)'`: exit 0、94 passed、456 skipped。
- `cargo fmt --all -- --check`: exit 0。
- `git diff --check`: exit 0。
- `sh scripts/dev/progress-index.sh --check`: exit 0、ok。
- `sh "$CELERIS_WU_SCOPE_PATHS"`: exit 0。変更は celeris の配送・instance・SingleFlight と task 進捗。task-api・stranded.rs は未変更。
- `test-affected.sh` と workspace clippy は未実施。D5 が未実装なので、この checkpoint では受け入れ完了を申告しない。
- commit 件名: `tick-git-stall offtick: checkpoint delivery worker and handoff write gate`。
