---
title: release 準備の再失敗を受信箱で検出する再現試験
tasks: [01M9PMAQCTYVK24RWNT3XW2TKF]
status: done
updated: 2026-12-13
---
# release 準備の再失敗を受信箱で検出する再現試験

完了日: 2026-12-13

## 変更

commit 件名: `prepare-inbox repro: add regression tests for repeated prepare failures`

ADR 2026-12-12-delivery-prepare-failure-inbox §10 に従い、新しい file に指定名の3試験を追加した。
`delivery.rs` は test module の宣言だけ、`tests.rs` は fixture 5個の `pub(super)` だけを変更した。
本体の直し・新しい型や欄の参照は無い。基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: 差し戻しを使い切った準備の失敗は、部署 message と notification だけになり受信箱に出ない。
2. 責務 owner: architecture-map の配送の owner、`celeris::delivery::advance`。この leaf は試験だけを変更する。
3. 再利用先: `stored_delivery`・`repository`・`register_repo`・`cfg_for`・`advance_bundled` と `human_inbox_touching`。
4. 選択肢: 既存 tests.rs への追加ではなく ADR 指定の別 file を採用。既存 API のみで compile できる。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 無し。
7. 不変条件: 初回 Reopen、再失敗の項目1件（tick と行の読み直し後も同じ）、対象 head を含む release の昇格後に閉じる。
   既存の配送試験は部署 message だけを検査し、受信箱や昇格後の閉鎖は検査しない。

## 証拠（提出時の HEAD で実行）

- `cargo nextest run -p celeris -E 'test(prepare_failure_inbox_first_failure_reopens_without_an_item)'` → exit 0（1 passed）。system の `[delivery-repair]` comment が1件、task が Ready、受信箱0件。
- `cargo nextest run -p celeris -E 'test(prepare_failure_inbox_second_failure_opens_one_item_per_head)'` → exit 100（1 failed）。部署 message は1件だが `second prepare failure must open one inbox item` が left 0 / right 1。
- `cargo nextest run -p celeris -E 'test(prepare_failure_inbox_later_promoted_release_containing_the_head_closes_it)'` → exit 100（1 failed）。`promotion scenario requires an open second-failure inbox item` が left 0 / right 1。
- `bash scripts/dev/test-affected.sh --list` → exit 0、対象は celeris・celerisctl。
- `bash scripts/dev/test-affected.sh` → exit 100。987 tests run: 985 passed、2 failed（追加した再現試験だけ）、2 skipped。健全性は pass、new=0・worsened=0。
  初回は sandbox の host check slot lock が read-only で exit 2。権限付きで再実行した結果が上記。終了時に試験一時 dir の掃除の Permission denied も出た。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0（差分無し）。

## 未解決

2本は直す前の欠陥を検出するため意図して失敗する。昇格の試験も最初の項目1件の assert で止まるため、
後半の昇格による閉鎖はこの leaf では未実行。後続 daemon leaf の直し後に全行を通す。

## 本番への移行

この leaf は試験だけで、DB・config の変更は無い。本番操作と release script の実行は行わない。

## 提案

無し。後続 unit が ADR に沿って直し、land で検査を完了する。
