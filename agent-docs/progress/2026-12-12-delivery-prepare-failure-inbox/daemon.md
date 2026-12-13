---
title: 配送 daemon の準備失敗記録と昇格による閉鎖
tasks: [01M9PMAQCTYVK24RWNT3XW2TKF]
status: done
updated: 2026-12-13
---
# 配送 daemon の準備失敗記録と昇格による閉鎖

完了日: 2026-12-13

## 実装前 brief
1. 根本原因: 再失敗では部署の message と notification だけを書き、通知済みの早期 return が昇格後の確認も止めていた。
2. 責務 owner: celeris::delivery::advance。architecture-map の配送関連の検査 owner は celeris::delivery::check_required_evidence（「repo health の強制」行）。今回の失敗通知と状態進行も delivery が担当する。
3. 再利用: delivery_save_with_events、Delivery::open_prepare_failure、releases::scan、task_ops::delivery::close_prepare_failure。
4. 選択肢: 採用済み ADR §5・6 に従う。promoted.json の直接読み取りや閉鎖状態の直接書き込みは責務を二重にするため採らない。
5. 新しい状態・fallback・port: 無し。既存の prepare_failure を記録・確認する分岐のみ。
6. 撤去対象: 無し。部署 message と Ready の経路、release の無い Blocked の意味は維持する。
7. 不変条件: 初回は Reopen、再失敗の記録は通知と同じ CAS で一度だけ、祖先を含む昇格だけで閉鎖。再現3本と既存 delivery 試験で確認する。

## 変更
- `prepare-inbox daemon: record prepare failures and close after promotion` — advance の通知前に昇格を確認。scan の promoted_at と配送 repo の merge-base 成功だけを根拠に既存の close_prepare_failure（PlainWrites、by daemon）を呼ぶ。CAS 競合・非 open は次 tick に任せる。human_epoch は加算しない。
- 通知保存を小関数に分け、ADR の条件に合う行の prepare_failure と DeliveryPrepareFailed を同じ CAS transaction に保存する。
- 既存の tests.rs の本文は変更していない。再現 file の2本を強化した（規約10）: 受信箱の件数だけでは重複 event や閉鎖理由の誤りを検出できないため、event 1件・closed.reason=promoted・closed.release・by=daemon を追加で検査する。既存の検査は弱めていない。

## 証拠
基準は `$CELERIS_WU_BASE`。以下は提出時の HEAD のコードで実行（最後の同期後、以後コード変更無し）。

- `cargo nextest run -p celeris -E 'test(delivery::)'` → exit 0、52 passed、734 skipped（最終実行 6.461 秒）。再現3本、other_gate_failure_keeps_legacy_reopen_once、technical_failure_is_repaired_once_with_no_cos_review_or_message、Ready の試験を含む。
- `cargo nextest run -p celeris -E 'test(prepare_failure_inbox_)'` → exit 0、3 passed、783 skipped。初回 Reopen・再失敗1項目とevent1件・無関係の昇格では残り子孫の昇格で閉じることを確認。上記52件はその後の clippy 指摘修正後にも再実行して通過。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0、変更は delivery.rs・prepare_failure_inbox_tests.rs・本ファイルのみ。
- `git diff --check` → exit 0。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（最終実行 1分10秒）。vendor deno_core の既存 deprecated warning 1件あり、コマンドは成功。
- clippy 初回は collapsible_if で exit 101。指摘の入れ子を let 条件にまとめ、意味を維持した。

## 未解決
test-affected は Objective の指定どおり land leaf と段の統合が実行する。全 workspace 試験・release.sh・verify.sh・promote.sh は実行していない。

## 本番への移行
DB migration・config 変更は無い。本番操作は行わない。昇格後は、repair を使い切った done の準備失敗が受信箱に1件現れ、同じ commit を含む release の昇格で消えることを確認する。

## 提案
無し。

## 再提出（責務増大の修正）

前回の `celeris:repo-health/1` は `size.responsibility-growth`（`delivery.rs` の `fn advance`）で不合格だった。
通知済みの早期 return 前の昇格確認はそのままに、既存の通知送信から通知保存までを、同じ file の `notify_delivery_result` に移した。
通知本文・宛先・重複の照合・CAS までの順序を維持し、移動元の処理は削除した。新しい状態・分岐・fallback・port は無い。
設計は既存 ADR §5・6・8 のままで、新しい設計判断は無い。既存試験と再現試験の本文は変更していない。
commit: `prepare-inbox daemon: extract delivery result notification from advance`。

提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`（最後の同期後）。

- `cargo nextest run -p celeris -E 'test(delivery::)'` → exit 0、52 passed、734 skipped、5.277 秒。再現3本も全て exit 0。初回 Reopen、再失敗の1項目・event1件、昇格の閉鎖理由とrelease、および既存の局所修復・Ready の試験を含む。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0、13.53 秒。vendor deno_core の既存 deprecated warning 1件。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0。
- `git diff --check` と `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。scope は delivery.rs・再現試験・daemon.md の3 path。
- `test-affected.sh` は指定どおり land leaf と段の統合が実行する。本番操作・release script の実行は無し。
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base "$CELERIS_WU_BASE" --head worktree --policy-version 1 --out <成果物ディレクトリ>/daemon-health.json` → exit 0、verdict=pass、fail_grade=0、new=0、worsened=0。`celeris:repo-health/1` と同じ検査器の report を確認し、`size.responsibility-growth` を含む必須 rule は全て pass。
