---
title: pivot-fix6 task-ops既存試験のclippy lint修復
tasks: [01M9PGVBDE0TQCM7S1QCSPPV80]
status: complete
updated: 2026-12-13
---
# pivot-fix6 task-ops既存試験のclippy lint修復

完了日: 2026-12-13

## 実装前 brief

1. 根本原因: 指定された2つの既存試験で、クロージャを含む配列型と checkpoint 比較用の入れ子 tuple 型が Clippy の `type_complexity` に該当した。
2. 責務 owner: `task-ops::project_snapshot` の `strategy_tests.rs` と `root_link_tests.rs`。各試験関数内で複雑な型を読みやすくする。
3. 既存の再利用先: 試験の入力・編集クロージャ、`launch_strategy`、assert をそのまま使う。新しい共通実装や試験は不要。
4. 選択肢: 全体の共通 alias、試験関数内の局所 alias、lint 抑止を検討。試験固有の型なので局所 alias を選び、抑止は加えない。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 無し。型注釈の重複表記を局所 alias に置換した。
7. 不変条件: 5 件の edit case、checkpoint の各値・順序、既存の入力と assert を維持する。指定 crate の all-targets clippy と影響試験で確認する。

## 変更

- `strategy_tests.rs`: 5 ケースの `(&str, Box<dyn FnOnce(&mut Value)>)` を `EditCase` とし、同じ5ケースを同じ順で実行する。
- `root_link_tests.rs`: 比較 vector の `(&str, (Option<&str>, Option<u32>, Option<&str>))` を `LaunchStrategy<'_>` とし、`launch_strategy` の値と比較順序は維持した。
- 試験の契約・入力・assert・試験数、製品コード、警告抑止、検査除外は変更していない。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- `cargo clippy -p task-ops --all-targets -- -D warnings` → exit 0。指定ファイルで報告された `type_complexity` 2 件を解消。
- `bash scripts/dev/test-affected.sh --list` → exit 0。celeris、celeris-campaign、celeris-mcp、celerisctl、llm-proxy、task-api、task-dispatch、task-ops、task-worker と web typecheck/unit が対象。
- `bash scripts/dev/test-affected.sh` → 最初の実行は check-slot の共有 lock を sandbox から作成できず exit 2。通常の check-slot を利用して再実行し完了。nextest 7,333 passed・34 skipped、doc test は task-core 3 passed、他は pass または 0 件（2 ignored）。web tsc -b pass、web unit 777 passed、gateway 110 passed、script bundle SKIP 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。

## 未解決

- 対象外の既存 warning が検査出力にあった（`crates/script-runtime/vendor/deno_core/uv_compat/tcp.rs` の deprecated `set_linger`、`crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs` の deprecated `time::format_description::parse`）。この WorkUnit の対象 lint ではないため変更していない。
- `pnpm install --offline --frozen-lockfile` は local store に `@babel/template@7.29.7` が無く失敗し、`test-affected.sh` の `--prefer-offline` install が依存を準備した。テスト自体は外部通信を使っていない。

## 提案

- 無し。
