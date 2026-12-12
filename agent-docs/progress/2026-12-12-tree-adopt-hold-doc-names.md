---
title: tree_adopt.rs の doc 2 か所に残る消した関数 hold::hold_promotions の名を直す
tasks: [01M9KX270X51VEE2B4GFQEQ5FJ]
status: done
updated: 2026-12-12
---
# tree_adopt.rs の doc 2 か所に残る消した関数 hold::hold_promotions の名を直す

完了日: 2026-12-12

task 01M9E8CT4T25MBRKH0XPH7MZWT の進捗 `agent-docs/progress/2026-12-10-needed-before-hold-writers.md` の「提案」1 の実装。
挙動は変えていない（doc comment とコメントの 2 行だけ）。ADR と過去の進捗は当時の記述として書き換えていない。

## 変更
- `tree-adopt-doc: tree_adopt.rs の doc 2 か所の消した関数名を今の関数に直す`
  - `crates/task-ops/src/tree_adopt.rs` の `Promotions::judge` の doc: 「`hold::hold_promotions` と同じ規則」→
    「`hold::judge_promotion` と同じ規則」。`judge_promotion` は止めの判定を `judge_hold` で行い（integrate・task の unit は
    止めない。transaction の中で読んだ節点の決定の行と events で `held_by_decisions` を当てる）、昇格の遷移を
    `pending` → `blocked(decision)` の止めに替える。`Promotions::judge` も同じ条件・同じ `answered_after_last_plan_fn(&ctx.events, None)`・
    `held_by_decisions`・`hold_row` で止めるので、doc の括弧内の説明は code と合っている。
  - 同じ file の `apply_plan_adoptions` のコメント: 「依存の解放は決定を読まない（`hold::hold_promotions` を通さない）」→
    「依存の解放は決定を読まない（`hold::dependency_promotions`）」。直下の code は `hold::dependency_promotions` を呼び、
    その関数は決定を読まない。後半の「待ちの止めは `tree_plan::plan_hold_writes` がこの昇格の後に同じ書き込みで積む」は、
    呼び出し側 `execution::prepare_human_plan_adoption` が `apply_plan_adoptions` の後に `tree_plan::adoption_holds`
    （中で `plan_hold_writes`）の event を `after_events` に続けて積むことと合っている。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）
- `test -z "$(git grep -n hold_promotions -- crates)"` → exit 0
- `git diff $(git merge-base HEAD main) -- crates` → `crates/task-ops/src/tree_adopt.rs` の 2 行（`///` の doc 1 行と `//` のコメント 1 行）だけ
- `cargo fmt --all -- --check` → exit 0
- `cargo clippy --workspace -- -D warnings` → exit 0
- `bash scripts/dev/test-affected.sh` → exit 0（対象 crate: celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・
  task-dispatch・task-ops・task-worker。nextest 7313 passed・33 skipped。web: tsc -b 通過、vitest 108 files・777 tests passed）

## 未解決
- 無し。`hold_promotions` の名は crates には無く、ADR-0079・ADR 2026-11-11-unit-task-dependencies・過去の進捗にだけ
  当時の記述として残る（書き換えない）。

## 提案
- 無し。
