---
title: dagbench の再現試験で External を明示停止する
tasks: [01M9P4M5FG3P6691ACJBP7TN5X]
status: running
updated: 2026-12-12
---
# dagbench の再現試験で External を明示停止する

## 変更

- `phase 1: stop external after dagbench wait stall reproduction` —
  `crates/campaign/tests/dagbench_process.rs` の `recovery_notice_after_wait_stall_repro` の最後の assert 後に
  `ext.stop(Some(&mut || observer.shutdown_server()), "run_done").expect("stop external")` を追加する。
- 元 task の [提案 1](2026-12-12-dagbench-notice-after-wait-stall.md) の実装。製品コード・本番 DB・config は変更しない。

## 実装前 brief

1. 根本原因: 成功時に External へ終了要求を送らず、OwnedProc の Drop が stop_grace 60 秒を待ってから kill していた。
2. 責務 owner: 再現試験自身の終了処理。owner 地図の campaign と DAG 検証の範囲（`docs/architecture-map.md`）。
3. 再利用先: 同じ試験 file の notice_probe の `ext.stop` と `IpcExt::shutdown_server`。
4. 選択肢: 明示的な正常終了を採用する。強制 kill や共通 stop_grace の短縮は不要で、既存試験と同じ終了処理に揃える。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 成功時の Drop 任せの終了。旧設定・API の撤去は無し。
7. 不変条件: wait 後の通知による継続を検出する再現手順・Tripwire・assert・INSURANCE を保持する。
   最後の assert 後だけに 2 行追加し、既存試験で確認する。試験の追加・削除・弱化は無し。製品の設計判断は変えないため新 ADR は不要。

## 修正前後の時間

同じ環境で次を各 1 回実行した。時間は nextest の Summary（ビルドを含まない）。

`cargo nextest run -p celeris-campaign --test dagbench_process -E 'test(=recovery_notice_after_wait_stall_repro)'`

| 状態 | 秒 | 結果 |
|---|---:|---|
| 修正前 | 66.849 | exit 0、1 passed、15 skipped |
| 修正後 | 9.627 | exit 0、1 passed、15 skipped |

修正後は `DAGBENCH_PROCESS_RAW_DIR` を run の artifacts の絶対 path（`after-raw`）に指定して証跡を保存した。
External の `process_stopped` は `cause=run_done, reason=graceful, elapsed_ms=5, killed=false, exit_code=0, graceful_error=null`。
60 秒の stop_grace を使い切る待ちは無い。全体は 57.222 秒短縮した（各 1 回の観測値）。
ログは run の artifacts の `before.log`・`after.log`・`after-raw/*/process-events.jsonl`。

## 検査

基準は `git merge-base HEAD main`。
`bash scripts/dev/test-affected.sh --list` は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
必須検査は実行後に記録する。

## 未解決

必須検査を実行中。

## 提案

無し。

## 本番への移行

無し。
