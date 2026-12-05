---
title: goal-loop 子 4 — WU docfix（決定を受け付ける run の旧い範囲を書いた説明 5 か所の直し）
tasks: [01M92GVGVFVPG1SH43Y73MEJ1Q]
status: done
updated: 2026-12-05
---
# goal-loop 子 4 — WU docfix（決定を受け付ける run の旧い範囲を書いた説明 5 か所の直し）

完了日: 2026-12-05

結論: 前回の final review が removal_missing として挙げた、決定を受け付ける run を「木の節点の run だけ」と書いた説明 5 か所を、
`Dispatcher::accepts_worker_decisions` の範囲（木の節点と、計画の無い Execute の非対話の task の worker の run）に直した。
書き方は `crates/task-worker/src/preamble.rs` の `decision_requests_section` の doc と `tree_units.rs` の
`accepts_worker_decisions` の doc に揃え、どれも「ADR-0079 D7（Phase R3a）・付記（2026-12-05）」を引き、範囲は
`accepts_worker_decisions` が決めると書いた。差分はコメント・doc の行と、その写しの schema の description 1 行だけで、
コード・試験の主張・欄の型と名前は変えていない。旧い句（「の worker の run だけ」「木の節点の atomic の run の」）は
`crates/`・`docs/` に残っていない（`grep -rn` で 0 件）。

## 変更
- `docfix: 決定を受け付ける run の範囲の説明 5 か所を accepts_worker_decisions の範囲（木の節点と、計画の無い Execute の非対話の task）に直す`
  — 下の 5 か所。

## 直した説明

1. `crates/task-worker/src/protocol.rs` の `RunContext.decision_requests` の doc（3 行のまま）:
   > ADR-0079 D7（Phase R3a）・付記（2026-12-05）: 決定を受け付ける worker の run（木の節点と、計画の無い Execute の
   > 非対話の task の run。dispatcher の `accepts_worker_decisions` が決める）で `true`。前置きに
   > 「`result.json` の `decisions` で人への決定の要求を出せる」節が出る。`false` ならプロンプトは変わらない。
2. `docs/protocol/worker-protocol.schema.json` の `decision_requests` の `description`: 1. の doc の写し。手で書かず
   `UPDATE_SCHEMA=1 cargo nextest run -p task-worker committed_schema_matches_generated` で作り直した（差分は
   `description` の 1 行だけ）。
3. `crates/task-worker/src/claude_code/prompt.rs` の `if context.decision_requests` の前のコメント（1 行 → 2 行）:
   > ADR-0079 D7（Phase R3a）・付記（2026-12-05）: 決定を受け付ける run（木の節点と、計画の無い Execute の非対話の
   > task の run。dispatcher の `accepts_worker_decisions` が決める）で出す（`false` ならプロンプトは変わらない）。
4. `crates/task-dispatch/src/dispatcher/worker_finish.rs` の `run_settlement::task_records_decisions` の前のコメント
   （高 risk の path class worker-finish。コメントだけ。3 行のまま）:
   > ADR-0079 D7（Phase R3a）・付記（2026-12-05）・ADR 2026-11-21-worker-decisions-fail-closed 付記「atomic の規則」:
   > 決定を受け付ける atomic の run（木の節点と、計画の無い Execute の非対話の task の run。範囲は `accepts_worker_decisions` が
   > 決める）の `decisions` を記録し、`self` なら答えまで run を起こさない（`decision_self_hold`。答えは次の run の `answers`）。

   行数を 3 行から増やさなかった理由: このコメントは `Dispatcher::finish_worker_result_with`（既に 763 行で閾値 200 を
   超えている）の中にあり、最初に 5 行へ広げた版では repo health の `size.responsibility-growth` が
   「関数の行 765 が閾値 200 を超えた」（worsened 1）で落ちた。3 行に詰め直して pass にした。旧い文にあった
   「trigger を `hold_task_for_worker_decisions` で替え」は、直下のコードがその関数を呼ぶので文から外した。
5. `crates/task-worker/src/claude_code/tests.rs` の試験 `leaf_prompt_carries_human_decisions_and_the_decision_request_contract`
   の doc（2 行 → 4 行。試験の本体と主張は変えていない）:
   > ADR-0079 D7（Phase R3a）・付記（2026-12-05）: leaf の前置きの「人の決定」節（回答があるときだけ、固定の書式の行）と、
   > 決定を受け付ける run（木の節点と、計画の無い Execute の非対話の task の run。dispatcher の
   > `accepts_worker_decisions` が決める）の「人への決定の要求」節（`decision_requests` のときだけ）。どちらも無ければ
   > プロンプトは変わらない。

差分の行数（`git diff --numstat "$CELERIS_WU_BASE"` のうちこの WU の commit の分）: worker_finish.rs +3/-3、prompt.rs +2/-1、
tests.rs +4/-2、protocol.rs +3/-3、worker-protocol.schema.json +1/-1。

## 検査（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `UPDATE_SCHEMA=1 cargo nextest run -p task-worker committed_schema_matches_generated` → 1 passed（schema を作り直した）
- `cargo nextest run -p task-worker committed_schema_matches_generated leaf_prompt_carries_human_decisions_and_the_decision_request_contract`
  → exit 0、2 tests run: 2 passed
- `bash scripts/dev/test-affected.sh` → exit 0。対象 crate は celeris・celeris-campaign・celerisctl・llm-proxy・task-api・
  task-dispatch・task-worker。repo-health verdict=pass（fail_grade 0・new 0・worsened 0）、
  `6433 tests run: 6433 passed (11 slow), 32 skipped`、script bundle SKIP 0 件
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `grep -rn "の worker の run だけ\|木の節点の atomic の run の" crates docs` → 0 件
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 変えた path は上の 5 file とこの進捗ファイルだけ

## 未解決
- なし。親の進捗 `agent-docs/progress/2026-12-05-goal-loop-nontree-decisions.md` はこの WU では変えていない（closeout-2 が書く）。

## 提案
- なし。
