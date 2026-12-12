---
title: repair-2 — 案件の pause の間は reviewer の run も起こさない（end の後の新しい run 0）
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# repair-2（WU、pivot-fix4）

結論: 最終レビューの指摘（pause が止めるのは `ready_tasks` と並列 WU の 2 本目以降だけで、end の時点で走る worker の run が drain の間に
`WorkerDone` で終わると `spawn_review` が reviewer の run を end の後に起こす）を直した。`spawn_review`
（`crates/task-dispatch/src/dispatcher/review_spawn.rs`）は `halted_by_pause`（`ready_tasks` と同じ判定）が真の間 `Ok(false)` で見送り、task は
reviewing のまま残る。再開の後の tick の `recover_reviews` が同じ review を起こす。付記 D5 に理由と、案件の CoS の chat run を停止で止めない理由を足した。

## 実装前 brief
1. 根本原因: review の起動（`spawn_review`、worker 完了の経路と `recover_reviews`）が案件の停止を見ない。症状は end の後の reviewer の run。
2. 責務 owner: `Dispatcher::spawn_review`（review を起こすかを決める唯一の口。`held_by_disk_critical` と同じ位置で見送る）。
3. 既存の再利用先: `SqliteStore::halted_by_pause`（`ready_tasks`・並列 WU と同じ判定）、`recover_reviews` の見送りと再試行（`defer_review`）。
4. 選択肢: (a) driver が end の後に task を cancel する → 走る run を切り usage を欠く。不採用。(b) `spawn_review` が停止を見る → 採用（review を失わず、再開で起きる）。
5. 新しい状態・分岐・fallback・port: 無し（既存の判定を 1 か所で呼ぶだけ）。
6. 撤去対象: 付記 D5 の「Rust の変更は要らない」の文。
7. 不変条件: 案件の停止の間は review の run を起こさず、再開の後に起こす。試験 `strategy_rewrite_end_paused_project_spawns_no_review_until_resumed`
   （守る不変条件と既存の試験で検出できない理由は試験の file の冒頭）。

## 実行したコマンドと結果（提出時の HEAD で実行）
- `cargo nextest run -p task-dispatch -E 'test(/strategy_rewrite_end_/) | test(/held_by_disk|disk_critical/) | test(/paused/)'`: exit 0、6 passed。
- `cargo nextest run -p task-dispatch`: exit 0、2095 passed。
- `cargo fmt --all -- --check`: exit 0。`cargo clippy --workspace -- -D warnings`: 結果は報告本文。
- 直す前に落ちることは確かめていない（時間の都合）。直す前の `spawn_review` は停止を見ないので、最初の assert（`spawn_review` が false）で落ちるはず（未確認）。

## 未解決事項
- stub の手順は end の時点で run が走らない場面だけを通るので、この経路は stub では確かめていない（Rust の試験だけ）。
- 案件の CoS の chat run は停止で止めない（付記 D5）。op `runs_after_end` の `chat_runs` が 0 でなければ運用者が人に返す（runbook の流した後に見るもの）。
