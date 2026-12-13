---
title: pivot-fix6 task-core all-targets lint 修復
tasks: [01M9PGVBDE0TQCM7S1QCSPPV80]
status: complete
updated: 2026-12-13
---
# pivot-fix6 task-core all-targets lint 修復

完了日: 2026-12-13

## 変更
- 指定された task-core の試験 5 ファイルで、cloned_ref_to_slice_refs 1 件、useless_vec 1 件、type_complexity 4 件を抑止なしで修正した。
- `after.clone()` の一要素配列比較を `std::slice::from_ref(&after)` に変更した。比較対象の要素と assert は同じ。
- 固定内容の `children` を `Vec` から配列に変更した。要素と順序は同じ。
- migration row と strategy mutation closure の複合型に局所 type alias を置いた。表現型と値は同じ。
- 製品コード、試験の入力・契約・assert・試験数、migration と event は変更していない。指定外 lint は報告されなかった。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo clippy -p task-core --all-targets -- -D warnings` → exit 0。
- `cargo nextest run -p task-core` → exit 0（1,547 passed、0 skipped）。
- `bash scripts/dev/test-affected.sh --list` → exit 0。workspace の Rust packages、web typecheck/unit、ts-verify が対象。
- `bash scripts/dev/test-affected.sh` → exit 2。repo-health gate は pass、web typecheck は完了、web unit は vitest 777 passed・node 110 passed。続く ts-verify は `/local/celeris/data/scratch/script-runner-cache/...lock` の作成が Read-only file system となり失敗した。node_modules が無かったため規則どおり offline install を先に試したが、axe-core tarball が store に無く失敗し、script の prefer-offline install は完了した。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変更 path はこの WU の対象試験 5 ファイルと本進捗ファイルのみ。
- `git diff --check` → exit 0。

## 未解決
- `test-affected.sh` 全体の exit 2 は ts-verify runner cache の指定外 read-only path による。対象 crate の lint と全 1,547 試験、workspace clippy、fmt は通過した。cache の場所の変更や検査除外は行っていない。

## 提案
- なし。
