---
title: release 準備失敗 inbox 修正の提出検査と記録
tasks: [01M9PMAQCTYVK24RWNT3XW2TKF]
status: done
updated: 2026-12-13
---
# release 準備失敗 inbox 修正の提出検査と記録

完了日: 2026-12-13

## 変更

- `prepare-inbox land: 記録と提出検査` — 本ファイルと親 task の進捗へ検査結果、本番への移行手順、未解決事項を記録した。実装 file は変更していない。

## 実装前 brief

この WorkUnit は検査と記録だけを行うため、実装前 brief の対象となる実装修正は無い。検査失敗時は原因を記録し、コードの修正が必要なら repair に回す。

## 証拠（提出時の HEAD で実行。task 全体の基準は `git merge-base HEAD main`）

- 受け入れ条件 0（task 全体の変更に対する試験）: `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh --list` → exit 0。対象は celeris、celeris-campaign、celeris-credentiald、celeris-mcp、celeris-script、celerisctl、e2e、llm-proxy、routing-eval、task-api、task-core、task-dispatch、task-ops、task-worker、web typecheck+unit、ts-verify。
- 受け入れ条件 0（task 全体の変更に対する試験）: `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → exit 2。Rust と repo-health は通過し、web typecheck と Vitest 108 file / 777 tests、gateway Node 110 tests は通過した。offline install は `magic-string@1.4.1` の tarball が store に無く失敗したが、prefer-offline install は完了した。最後の `test-ts-verify.sh` は `/local/celeris/data/scratch/script-runner-cache/...lock` の作成が `Read-only file system` で失敗した。共有 scratch の権限問題として記録し、製品コードは変更していない。
- 受け入れ条件 0: `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（workspace 完了。vendored deno_core の deprecated `TcpStream::set_linger` warning が出たが、許容済み warning）。
- 受け入れ条件 0: `cargo fmt --all -- --check` → exit 0。
- 受け入れ条件 0: `sh scripts/dev/check-doc-links.sh` → exit 0（ok）。
- 受け入れ条件 0: `sh scripts/dev/check-adr-numbers.sh` → exit 0（495 files）。
- 受け入れ条件 0: `sh scripts/dev/progress-index.sh --check` → exit 0（ok）。
- 受け入れ条件 1（再現証拠）: `repro.md` に直す前の `prepare-inbox repro: add regression tests for repeated prepare failures` の件名、2 回目の失敗試験 exit 100、昇格試験 exit 100 を記録済み。初回差し戻し試験は exit 0。
- 受け入れ条件 1（本番への移行）: DB migration と config 変更は無い。昇格後の inbox / CoS inbox の出現、同一 commit を含む release 昇格で `prepare_failure.closed.reason=promoted` となり項目が消えること、旧 release への rollback で開いた項目が消えることを確認項目として記載した。
- 範囲: 変更したのは進捗記録だけ。コード・API・DB・本番 config は変更していない。

## 本番への移行

- DB migration: 無し。DB の schema は変更しない。
- config: 変更無し。
- release script の実行、本番 DB への書き込みはしていない。
- 同じ commit を含む release の昇格後に、`GET /api/v1/inbox/items` で `delivery_prepare_failed` が 1 件、`cos_inbox_items` で `source_kind='delivery_prepare_failed'` が 1 件あることを確認する。昇格後、対象 delivery の `prepare_failure.closed.reason` が `promoted` になり inbox 項目が消えることを確認する。前の release へ戻した場合は開いた項目が消えることを確認する。

## 未解決

- 受け入れ条件 0 の全体検査は exit 2。`test-ts-verify.sh` が共有 scratch の read-only lock file 作成で失敗した。環境側の書き込み可能な cache 配置・権限の修復後に再実行が必要。
- `test-affected.sh` の失敗をこの land leaf で回避する変更は行わない。検査再実行がなお失敗する場合は repair を申告する。

## 提案

- `test-ts-verify.sh` の script-runner cache の scratch 書き込み先をこの実行環境から利用可能にする運用修復を提案する。作業場所の `.pnpm-store` / `node_modules` は install のため更新・生成され得るが、tracked 差分には含めない。
- 「準備をやり直す」API と `gate.json` の読み先は親 task の進捗にある設計提案を維持する。
