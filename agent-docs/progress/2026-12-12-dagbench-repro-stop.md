---
title: dagbench の再現試験で External を明示停止する
tasks: [01M9P4M5FG3P6691ACJBP7TN5X]
status: done
updated: 2026-12-13
---
# dagbench の再現試験で External を明示停止する

完了日: 2026-12-12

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

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

- `bash scripts/dev/test-affected.sh --list` → exit 0。celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
- `bash scripts/dev/test-affected.sh` → exit 0。nextest 4166 passed・11 skipped、doc test 成功、script bundle SKIP 0。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0、整形差分なし。
- `git diff $(git merge-base HEAD main) HEAD -- crates/campaign/tests/dagbench_process.rs` と Python での内容比較 →
  停止処理の追加 2 行を除くと基準の file と完全一致。INSURANCE・assert・ignore・再現手順は変更なし。
  旧製品コードで Tripwire の panic により exit 100 となった既存の証跡は [fix の記録](2026-12-12-dagbench-notice-after-wait-stall/fix.md) を参照。
  今回は旧製品コードでの再実行はせず、不具合検出経路の同一性を差分で確認した。
- `git diff --name-only $(git merge-base HEAD main) HEAD` → 対象試験と本進捗の 2 file のみ。
- `sh scripts/dev/progress-index.sh --check` → exit 0。

初回の sandbox 内の test-affected は健全性チェック合格後、検査枠の `/run/user/1001/celeris/check-slots/slot-0.lock`
が読み取り専用で exit 2 となった。検査枠のロックを取得できる環境で再実行して通過した。
再実行の nextest は 641.389 秒。終了時の一時領域 own-eval の Permission denied は試験後の削除警告で、全体は exit 0。
結果記録の commit 後にも提出時の HEAD で必須検査を確認する。ログは run の artifacts に保存する。

commit 件名:
- `phase 1: stop external after dagbench wait stall reproduction`
- `phase 1: record dagbench external shutdown validation`
- `phase 1: record out-of-scope web e2e gate failure for dagbench repro stop`

## 未解決

### release の差し戻し（web-pnpm-e2e、範囲外）

- 2026-12-12T23:36Z に配送（[delivery-repair]）で差し戻された。release 825b32f20c05 の gate が step `web-pnpm-e2e` で exit 1 になった
  （`/local/celeris/state/releases/.deliveries/01M9P4M5FG3P6691ACJBP7TN5X/825b32f20c050aa478741478c7004b25984d0365/prepare.log`、
  `/local/celeris/state/releases/.build/825b32f20c05/gate.json`: `failed_step: web-pnpm-e2e`、cargo-test は 9192 passed・0 failed）。
- 落ちたのは web の e2e の 1 本: `web/e2e/chat/resync.spec.ts:186`「古い頁を足しても見ている位置を保つ（before_seq）」（[functional]、308 passed・1 failed・8 skipped）。
  `resync.spec.ts:201` の「以前のメッセージ」の button の click 中に element が DOM から外れた（element was detached from the DOM）。
- この task の差分（`git diff --name-only a2f281a5 825b32f2`）は `crates/campaign/tests/dagbench_process.rs` と本進捗の 2 file だけで、
  `web/` には 1 file も触れていない（`git diff --name-only a2f281a5 825b32f2 -- web/` は 0 行）。この失敗はこの task の範囲の外で、原因は未確認。
- CoS の指示（2026-12-13T00:38Z）に従い、web の試験・製品コードは変えず、gate の再実行・本番の操作もしていない。
  この記録を足し、branch を main（c94e6ad5 まで。825b32f2 を祖先に含む）へ fast-forward して再提出した。
- 再提出時の HEAD（基準は git merge-base HEAD main）での検査（2026-12-13）:
  - `bash scripts/dev/test-affected.sh` → exit 0。repo-health mode=doc-only・verdict=pass（new 0・worsened 0）、「試験対象の変更なし」。
  - `cargo nextest run -p celeris-campaign --test dagbench_process -E 'test(=recovery_notice_after_wait_stall_repro)'` → exit 0、1 passed・15 skipped、Summary 8.528 秒。
  - `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
  - `cargo fmt --all -- --check` → exit 0。
  - `sh scripts/dev/progress-index.sh --check`・`bash scripts/dev/check-doc-links.sh` → exit 0。

## 提案

無し。

## 本番への移行

無し。
