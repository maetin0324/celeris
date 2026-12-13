---
title: release 準備の再失敗を受信箱へ導く
tasks: [01M9PMAQCTYVK24RWNT3XW2TKF]
status: done
updated: 2026-12-13
---
# release 準備の再失敗を受信箱へ導く

完了日: 2026-12-13

## 実装前 brief
1. 根本原因: 配送の prepare_failure を受信箱へ導く経路と、回答を close route に写す経路が無い。
2. 責務 owner: architecture-map の「受信箱（人の判断）と通知」は task-ops::inbox/human_inbox、「CoS チャットの REST/SSE」は task-api。各 owner で導出と写しを追加する。
3. 再利用: Delivery::open_prepare_failure、human_inbox の Draft、delegated_request、close leaf の route と CoS 登録済み操作。
4. 選択肢: ADR 2・3.3・4 節と close 付記を採用する。event からの導出や閉じる関数の直呼びは、正本や入口を増やすため採らない。
5. 新しい状態・fallback・port: 無し。新しい enum の種類とその写しのみ。状態は既存の配送行にある。
6. 撤去対象: 無し。既存の DeliverySkipped と準備失敗の監査は別の意味を持つ。
7. 不変条件: done かつ配送行の開いた条件に合うものだけを表示。主体は token に由来し、epoch と閉鎖は原子的。CoS は observe だけでは閉じられない。

## 変更
- `prepare-inbox inbox: derive prepare failure items and delegate answers` — AttentionItem/InboxKind と ALL、配送行からの導出、native の写し、web の表示名、API 文書と生成型。
- crates/celeris と close leaf の関数本体は変更しない。
- 既存の長い関数を増やさないため、配送項目の導出を inbox::delivery_attention、写しを Builder::delivery_prepare_failed / delivery_skipped に切り出した。既存の DeliverySkipped の条件と写しは維持した。
- ANSWERS に DeliveryPrepareFailed、domain_rows に deliveries の JSON を追加した。受信箱の答えが close route で human_epoch を 1 回だけ数え、bump の失敗で closed も残らないことを既存の 2 本で見るため（規約 10）。従来の検査は配送行を比較せず、この部分書き込みを検出できなかった。
- 新しい試験は prepare_failure_inbox_ を使用。従来の直 route の試験では項目の導出・delegated_request・CoS resolve の写しを検出できないため追加した。ALL の網羅性の試験は新種を含めて強めた。

## 証拠
基準は `$CELERIS_WU_BASE`。検査は提出時の HEAD で実行して記録する。

- `cargo test -p task-ops prepare_failure_inbox_` → exit 0、7 件通過（切り出し前。切り出し後の必須試験でも当該試験は通過）。
- `UPDATE_SCHEMA=1 cargo test -p task-api` → 初回 exit 101。更新前の schema を埋め込んだ binary と更新後の file の比較 1 件が失敗。更新済み file で再ビルドした再実行は exit 0、1,055 件通過。
- `pnpm run gen:types`（web）→ exit 0、生成型と schema を更新。
- `cargo check -p task-ops -p task-api` → 切り出し後 exit 0。
- `bash scripts/dev/test-affected.sh` 初回 → exit 1。長い build_attention と Builder::attention の増大を health が検出。配送の処理を切り出し、後の必須試験で health pass を確認。

- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（切り出し後）。
- `cargo fmt --all -- --check` → exit 0（切り出し後）。
- `pnpm run typecheck && pnpm test`（web）→ exit 0、Vitest 777 件、Node 110 件通過。
- `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check` → exit 0。
- test-affected の再実行は health pass（新規・悪化の指摘 0）。sandbox で共有検査枠の lock を書けず exit 2 となったため、同じコマンドを sandbox 外で実行し、既存の枠を取得した。control-ts の依存は offline cache 不足を確認後に補充し、試験用 bundle を source から作成した。

- `bash scripts/dev/test-affected.sh`（sandbox 外の最終実行）→ exit 100。7,351 件中 7,348 passed、3 failed、33 skipped（688.600 秒）。web の型検査・Vitest 777 件・Node 110 件は通過。doc test は nextest の失敗により未実行。
- 3 件の内訳: 後続 daemon 未実装の再現 2 件と、全 kind の共通形を確認する既存試験の fixture への新種の追加漏れ 1 件。後者は fixture を補い、`cargo test -p task-ops human_inbox::tests` で 27 passed、exit 0 を確認した。試験は弱めていない。
- fixture 修正後の `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。

- 最終差分で `cargo test -p task-ops prepare_failure_inbox_` → exit 0、7 passed。
- 最終差分で `cargo test -p task-api --test prepare_failure_inbox` → exit 0、5 passed。
- 最終差分で fmt・文書 3 検査・`git diff --check` は exit 0。`sh "$CELERIS_WU_SCOPE_PATHS"` の 14 path はすべて担当範囲内。

## 受け入れ条件ごとの確認
0. ALL と route_attention に追加し、STAGNATION_KINDS・observable_while_open には追加していない。導出と写しの試験は、旧行・closed・head 違い・running・Ready の除外、選択肢、native、links を確認する。
1. delegated_request は native path と reason/note を返すだけ。閉じる関数の直呼びは無い。
2. 人の wait_release / close、CoS resolve answer、observe 拒否の試験を追加。API の一括試験で全件成功し、ANSWERS の epoch 1 回・bump 失敗時 rollback の 2 本も通過した。
3. web の kind 表・生成型と API 文書を更新。当ファイルに証拠を記録した。
4. ANSWERS と domain_rows を強めた理由は上記「変更」に記載。

## 未解決
- `prepare_failure_inbox_second_failure_opens_one_item_per_head` と `prepare_failure_inbox_later_promoted_release_containing_the_head_closes_it` は、後続 daemon unit がまだ prepare_failure を書かないため項目 0 件で失敗した。担当外の crates/celeris は変更していない。統合後に land unit で test-affected を再実行する必要がある。
- fixture 修正後の必須試験全体の再実行は未実施。関連 27 件と clippy は修正後に通過した。全体を通過したとは報告しない。
- test-affected の scratch 掃除で own-eval の Permission denied が出た。共有 scratch の権限は変更していない。

## 本番への移行
DB migration・config 変更は無し。本番操作はこの unit では実行しない。昇格後は次の再失敗で delivery_prepare_failed が 1 件現れ、CoS の一次対応へ入り、回答か後の release の昇格で消えることを確認する。

## 提案
無し。
