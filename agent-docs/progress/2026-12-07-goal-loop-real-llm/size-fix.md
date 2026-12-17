---
title: size-move — WorkerDecisions の定義を dispatcher.rs から tree_units.rs へ移し、source-size と repo health を通す
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
completed: 2026-12-17
updated: 2026-12-17
---
# size-move — WorkerDecisions の定義を dispatcher.rs から tree_units.rs へ移す

完了日: 2026-12-17

段 size-fix の WorkUnit size-move の記録。task の最終 review の不合格（source-size）を直した。実 LLM は流していない。
`approval-item5.json`・評価器・rubric・long-horizon-pilot の script・baseline・source-size の toml・閾値・check の script は変えていない。

## 結論
- `crates/task-dispatch/src/dispatcher.rs` の本体の行（`production_size`）は **2080 → 2062**。許される上限 2074 以下に戻った。
- `python3 scripts/dev/check-source-size.py --root . --base "$(git merge-base HEAD main)" --baseline scripts/dev/source-size-baseline.json` は
  exit 1 → **exit 0**。`bash scripts/dev/check-health.sh` は **exit 0**（verdict=pass、fail_grade 0）。

## 原因
- 最終 review の検査 `check-source-size.py` が、`dispatcher.rs` の `production_size` の値 2080 を許される上限 2074 を超えたとして落とした
  （threshold 2000、baseline 2800、比較の基点 `git merge-base HEAD main` での値 2074。上限は `max(threshold, min(baseline, 基点の値))` = 2074）。
  同じ値で repo health の `source-size` と `size.responsibility-growth` も fail になった。
- 基点から HEAD までに、この task の branch の段が `dispatcher.rs` を 6 行増やした。主なものは pivot-fix4 が `struct WorkerDecisions` に足した
  `#[derive(Default)]` と欄 `returned`（doc comment 3 行を含む）、pivot-fix8 が足した `mod daemon_path`（doc comment を含む 2 行）。

## 変更
- `size-move: WorkerDecisions の定義を dispatcher.rs から tree_units.rs へ移す`
  - `struct WorkerDecisions`（ADR-0079 D7 の doc comment、`#[derive(Default)]`、欄 `events`・`held_rows`・`self_hold`・`count`・`returned` と
    各 doc comment）を、それを組み立てる `Dispatcher::worker_decisions` のある `crates/task-dispatch/src/dispatcher/tree_units.rs` の先頭
    （`use` の直後、`impl Dispatcher` の前）へそのまま移した。可視性は `pub(super) struct` と `pub(super)` の欄にした。欄・型・意味・comment の
    内容は変えていない。
  - `dispatcher.rs` には `use tree_units::WorkerDecisions;` の 1 行だけを置いた。`worker_finish.rs`（高 risk の class `worker-finish`）は
    既存の `use super::*` で読むので変えていない。
  - 移す前と後で、`WorkerDecisions` が見える範囲は同じ（`dispatcher` module とその子）。新しい状態・分岐・fallback・port は無い。

## 行数（`scripts/dev/source-size-report.py` の `analyze_rust_file` の `prod_lines`。check-source-size.py と同じ数え方）
| file | 基点（`git merge-base HEAD main`） | 移す前（この WU の base） | 移した後（提出時の HEAD） |
|---|---|---|---|
| `crates/task-dispatch/src/dispatcher.rs` | 2074 | 2080 | 2062 |
| `crates/task-dispatch/src/dispatcher/tree_units.rs` | 1363 | 1349 | 1368 |

`tree_units.rs` は閾値 2000 より下で、source-size の警告に入らない。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `python3 scripts/dev/check-source-size.py --root . --base "$(git merge-base HEAD main)" --baseline scripts/dev/source-size-baseline.json`
  → 移す前 exit 1（`FAIL crates/task-dispatch/src/dispatcher.rs production_size : value=2080 … allowed=2074`）、移した後 **exit 0**
  （`0 failure(s), 2 debt warning(s), 1 reasoned exception(s)`）。
- `bash scripts/dev/check-health.sh` → **exit 0**（約 3 分）。`repo-health: verdict=pass exit=0 fail_grade=0`、`source-size` と
  `size.responsibility-growth` は pass。new 1・worsened 3 は optional の `dup.contract`・`dup.public-surface` の warning で、path
  （`scripts/dev/long-horizon-pilot/pilot_budget.py`・`crates/campaign/`・`scripts/dev/daemon-soak/` など）はこの WU が変えていない。
  repo_health_gate の自己試験 7 件も OK。
- `bash scripts/dev/test-affected.sh` → **exit 0**（約 15 分）。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
  nextest `4161 tests run: 4161 passed (11 slow), 11 skipped`、doc test は ok、script bundle の SKIP 0 件。
- `cargo clippy --workspace -- -D warnings` → **exit 0**。
- `cargo fmt --all -- --check` → **exit 0**。
- `sh scripts/dev/progress-index.sh --check` → **exit 0**。
- 範囲 `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変えた path は `crates/task-dispatch/src/dispatcher.rs`・`crates/task-dispatch/src/dispatcher/tree_units.rs`・
  この file・`agent-docs/progress/2026-12-07-goal-loop-real-llm.md` の 4 件。

## 本番への移行
- 無い。型の定義の置き場所を移しただけで、挙動・config・DB は変わらない。

## 未解決
- 無い。task 全体の範囲の検査は段の統合（integrate-size-fix）と最終 review が流す。

## 提案
- 無い。
