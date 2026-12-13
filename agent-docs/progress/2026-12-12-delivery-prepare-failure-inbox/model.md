---
title: prepare-inbox model — 配送の状態と監査イベント
tasks: [01M9PMAQCTYVK24RWNT3XW2TKF]
status: done
updated: 2026-12-13
---
# prepare-inbox model — 配送の状態と監査イベント

完了日: 2026-12-13

## 実装前 brief

1. 根本原因: 配送に再失敗と閉じた記録がなく、行の CAS と監査イベントを同時に保存できない。
2. 責務 owner: `task-core::delivery`。owner の参照は `docs/architecture-map.md` の review の判断・Event からの replay の行、および ADR の配送の入口。
3. 再利用: 既存の JSON CAS、`SqliteStore::write_tx`、`append_event_tx`。
4. 選択肢: 別の状態表を増やさず、Accepted ADR 3.1・3.2 の JSON の任意欄を採用する。
5. 新しい状態・分岐: `prepare_failure` と開閉条件の共通関数。fallback・port は無し。
6. 撤去対象: `delivery_save` 内の CAS を `delivery_save_tx` に移し、実装を一本化する。
7. 不変条件: 旧 JSON が読めること、CAS に負けたイベントが残らないこと、同じ transaction で保存すること。既存試験には任意欄とイベントの同時保存の検証がないため専用試験を追加する。

## 変更

- `Delivery.prepare_failure`、`PrepareFailure`、`PrepareFailureClosed`、`PrepareFailureCloseReason` を追加。時刻は RFC3339、理由は snake_case。
- `Delivery::open_prepare_failure` が Blocked・head 一致・未 close を一括判定する。task の done 判定は呼び出し側が持つ。
- `SqliteStore::delivery_save_tx` は既存の JSON CAS。`delivery_save` はこれを呼ぶ。`delivery_save_with_events` は CAS 成功時だけ同じ transaction で `append_event_tx` を呼ぶ。transaction 内の読み取り口は追加しない。
- 監査イベント `DeliveryPrepareFailed`・`DeliveryPrepareFailureClosed` と API の名前表、web の event kind・invalidation を追加。既存イベントの形は変更しない。store・replay などの既存の汎用無処理 arm がこの2種類にも適用される。
- 既存 Delivery literal は `prepare_failure: None` だけ追加。既存の assert、`advance`、受信箱の実装は変更しない。
- 新規試験は `crates/task-core/src/delivery/prepare_failure_tests.rs` の `prepare_failure_inbox_` 3件。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- `UPDATE_SCHEMA=1 cargo test -p task-core --lib` → exit 0、1543 passed。
- `UPDATE_SCHEMA=1 cargo test -p task-core --lib schema` → exit 0、29 passed（説明コメント訂正後の再生成）。
- `UPDATE_SCHEMA=1 cargo test -p task-api --lib schema` → exit 0、3 passed。
- `cargo test -p task-core --lib schema` → exit 0、29 passed（更新せず一致を検証）。
- `cargo test -p task-core --lib prepare_failure_inbox_` → exit 0、3 passed。
- `cargo test -p task-api --lib schema` → exit 0、3 passed（更新せず一致を検証）。
- `corepack pnpm@12.6.0 -C web run gen:types` と `node web/scripts/gen-types.mjs --check` → exit 0、生成型と schema の差分無し。
- `corepack pnpm@12.6.0 -C web run typecheck` → exit 0（tsc -b）。
- `corepack pnpm@12.6.0 -C web run test` → exit 0、Vitest 108 files / 777 passed、Node 110 passed。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/check-doc-links.sh` → exit 0。
- `sh scripts/dev/check-adr-numbers.sh` → exit 0（495 files）。
- `sh scripts/dev/progress-index.sh --check` → exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` で変更 path を確認。型・schema・生成型・指定の literal・本記録だけで、`advance` と受信箱本体に差分無し。
- commit 件名: `prepare-inbox model: add prepare failure state and atomic audit events`。

workspace 全体の試験・doc test・e2e・release/verify/promote は実行していない。

## 本番への移行

DB migration と config の変更は不要。状態は既存の `deliveries.json` 内の任意欄で、欠けた場合は serde default により None となり、None は書き出さない。SQL の列・index は増やさない。events は既存表への追記だけで、既存イベントは変更しない。この unit だけでは受信箱の項目は出ない。後続 unit の実装・昇格後に、2回目の準備失敗で項目が1件でき、同じ commit を含む release の昇格で消えることを確認する。

## 未解決

- repro の2回目の失敗と昇格の試験は daemon・inbox unit 待ち。指定に従い、この unit では `test-affected.sh` を実行しない。
- `UPDATE_SCHEMA=1 cargo test -p task-api --lib` は exit 101（120 passed・2 failed・2 ignored）。schema の2試験は成功。失敗は `query::tests::cluster_job_wait_event_types_match_their_serde_names` と `routing_feedback_event_types_match_their_serde_names` のイベント種類数90固定（追加後92）。Objective の「試験の assert は変えない」に従い変更しない。
- web offline install は `ERR_PNPM_NO_OFFLINE_TARBALL`（`@radix-ui/react-separator@1.1.15` 不足）で exit 1。その後、指定の `pnpm run gen:types` が依存を自動インストールした。型生成・型検査・unit 試験は成功したため、依存不足は解消済み。

## 提案

無し。
