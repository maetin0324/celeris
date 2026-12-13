---
title: pivot-fix6 lint-dispatch
tasks: [01M9PGVBDE0TQCM7S1QCSPPV80]
status: done
updated: 2026-12-13
---
# pivot-fix6 lint-dispatch

完了日: 2026-12-13

## 変更
- `pivot-fix6 lint-dispatch:` — 指定された task-dispatch の既存試験 4 file で all-targets clippy が報告した `deprecated`、`clone_on_copy`、`collapsible_if`、`type_complexity` を、意味を変えずに修正した。
  - `goal_loop_impl_e2e.rs`: deprecated `time::format_description::parse` を `parse_borrowed::<2>` に置換した。同じ書式を借用形式で解析し、時刻の表現・試験入力を維持する。
  - `review_unlaunched_reviewer.rs`: `Copy` の `ProjectId` に対する `clone()` を除いた。値は同じ。
  - `human_gates.rs`: 入れ子の `if` を let-chain 条件にまとめた。`nth >= 1` かつ permit 取得成功時だけ `forget()` する条件は同じ。
  - `goal_grader_tests.rs`: `Seen` の局所 type alias を `GraderReviewer` のフィールドにも使った。型と値は同じ。
- 製品コード、試験の契約・入力・assert・試験数、抑止属性、検査除外は変更していない。`cloned_ref_to_slice_refs`・`useless_vec` は今回の対象 crate で報告されなかったため変更していない。

## 実装前 brief
1. 根本原因: 指定された既存試験コードに deprecated API、Copy 値の不要な clone、折り畳める条件、複雑な型注釈があった。
2. 責務 owner: `goal_loop_impl_e2e.rs`、`review_unlaunched_reviewer.rs`、`human_gates.rs`、`goal_grader_tests.rs` の試験関数・型。
3. 既存の再利用先: `parse_borrowed::<2>` の task-ops / celeris 用例、`ProjectId: Copy`、既存の let-chain 構文、試験内の `Seen` alias。
4. 選択肢: lint 抑止、構造変更、同値な表記への修正を検討し、指定どおり同値な現行 API・参照・条件式・局所 alias を選んだ。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 4 件の lint を起こす旧表現だけ。
7. 不変条件: 試験の入力・assert・意味・件数は維持する。all-targets clippy と影響試験で確かめる。

## 証拠（提出時の HEAD で実行。WorkUnit の基準は `$CELERIS_WU_BASE`）
- `cargo clippy -p task-dispatch --all-targets -- -D warnings` → exit 0。対象 4 件の警告なし。vendor `deno_core` の既存 deprecated warning は依存 crate の warning で、コマンドは成功。
- `bash scripts/dev/test-affected.sh --list` → exit 0。`celeris`、`celeris-campaign`、`celerisctl`、`llm-proxy`、`task-dispatch`。
- `bash scripts/dev/test-affected.sh` → exit 0。nextest 4,144 passed、11 skipped、15 slow。doc tests 3 passed、2 ignored。script bundle SKIP 0。初回は sandbox の read-only check-slot path で開始できなかったため、共有 check-slot にアクセス可能な実行で同じコマンドを再実行した。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → 最初に差分を検出。`cargo fmt --all` の後、同 check は exit 0。
- `git diff --check` → exit 0。

## 未解決
- 無し。

## 提案
- 無し。
