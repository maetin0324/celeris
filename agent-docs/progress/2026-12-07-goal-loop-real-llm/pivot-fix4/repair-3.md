---
title: repair-3 — spawn_review の行と dispatcher の module の行を task の base より増やさない（health の size.responsibility-growth）
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# repair-3（WU、pivot-fix4）

結論: repair-2 が `spawn_review` に足した `halted_by_pause` の判定（注釈 2 行と if 3 行）で、health の `size.responsibility-growth` が 2 件 worsened
になった（task の base に対して、関数 `Dispatcher::spawn_review` が 707 → 712 行、module `crates/task-dispatch/src/dispatcher` の本体が 32117 → 32119 行）。
判定を `held_by_disk_critical` と同じ if に `||` で束ね、理由の注釈を関数の doc comment に移した。挙動は変えていない（disk の判定が先、停止の判定が後の順も同じ）。
直した後は 2 件とも existing（関数 707 → 707、module 32117 → 32116）で、verdict pass。

## 実装前 brief
1. 根本原因: repair-2 が閾値を超えた関数と module に行を足した。症状は health の worsened 2 件（`Dispatcher::spawn_review` の関数の行と module `crates/task-dispatch/src/dispatcher` の本体の行）。
2. 責務 owner: `Dispatcher::spawn_review`（`crates/task-dispatch/src/dispatcher/review_spawn.rs`）。判定の置き場所は repair-2 のまま。
3. 既存の再利用先: 既存の `held_by_disk_critical` の見送りの if。
4. 選択肢: (a) 判定を別の module の helper に移す → 新しい口が増える。不採用。(b) 既存の if に束ね、注釈を doc comment に移す → 採用（関数の行は doc comment を数えず、module の行は注釈を数えない）。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 関数の中の注釈 2 行と独立の if（同じ内容を doc comment と束ねた if に移した）。
7. 不変条件: 案件の停止の間は review の run を起こさず、再開の後に起こす。試験 `strategy_rewrite_end_paused_project_spawns_no_review_until_resumed`（repair-2）で確かめる。

## 実行したコマンドと結果（提出時の HEAD で実行）
- `python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base <task の base> --head worktree --policy-version 1 --out $TMPDIR/h.json`:
  直す前は exit 1（`FAIL size.responsibility-growth` 2 件、worsened 4）。直した後は exit 0、verdict pass、2 件とも existing（関数 707/707、module 32116/32117）。
- `cargo nextest run -p task-dispatch -E 'test(/strategy_rewrite_/)'`: exit 0、8 passed。
- `cargo fmt --all -- --check`: exit 0。`bash scripts/dev/test-affected.sh`・`cargo clippy --workspace -- -D warnings`・範囲外差分の検査の結果は報告本文。

## 未解決事項
- 無し（repair-2 の未解決事項はそのまま）。
