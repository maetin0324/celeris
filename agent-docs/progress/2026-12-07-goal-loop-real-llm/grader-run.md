---
title: 独立 grader の run — final review の reviewer run が判定を書き、goal_grader がその run に結び付ける
tasks: [01M9882EG63ENY6CNJKJ80D6CX]
status: done
updated: 2026-12-07
---
# 独立 grader の run — final review の reviewer run が判定を書き、goal_grader がその run に結び付ける

完了日: 2026-12-07

goal-loop 親 01M9297Q5X48W0KRTP7Q02MFMS の子 real-llm-loop（01M985CY47M9DDTT43VJNZPJYG、進捗 [2026-12-07-goal-loop-real-llm](../2026-12-07-goal-loop-real-llm.md)）の
子 grader-run。[ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) D1 を実装した。WorkUnit ごとの記録は同名 dir の
[binding](grader-run/binding.md)・[e2e](grader-run/e2e.md)・[stub-harness](grader-run/stub-harness.md)（unit protocol は記録の file を置いていない。下の「変更」に書いた）。

## 結論
- goal_grader が付く root（候補の Outcome が 1 件以上）の final review では、reviewer run が `goal-grader/<outcome id>/` に `bundle.json` と `verdict.json` を書く。
  goal_grader は判定がその review の reviewer run のものでなければ `rejected`（`grader_run_mismatch`・`no_reviewer_run`）にする。worker の run が置いた判定は
  到達の根拠にならない。
- ADR D2 のまま変えていない点: review の合否に入れない。dispatcher に LLM 呼び出しを入れない。本番 config に `goal_grader_script` を書かない。
  `check-verdict` の規則・`result.json` の欄・`scripts/dev/goal-loop-eval/`・`tests/fixtures/long-horizon/` は変えていない。
- 実 LLM の reviewer が形どおりに書けるかは未確認（下の「未解決」）。この task は stub（LLM 0）でだけ確かめた。

## 変更
基準は `git merge-base HEAD main`。commit は件名で書く（hash は rebase で変わるので書かない）。

- unit protocol（`crates/task-worker` の `protocol.rs`・`change_rules/review.rs`・`claude_code/prompt.rs`、`docs/protocol/worker-protocol.md` と schema）
  - `grader-run protocol: ReviewRequest.goal_grader と reviewer prompt の固定の指示文` — `ReviewRequest.goal_grader`（候補の Outcome ごとの `outcome_id`・
    受け入れ条件の文・書く先の dir・implementers）と、reviewer prompt の固定の指示文（束と判定の schema・出典の 5 種・結び付けの規則・`usd` の扱い）。
    指示文の sha256 を試験 `goal_grader_reviewer_instruction_sha256_matches_instruction` で固定した。
  - `grader-run protocol: prompt.rs の Critic と goal_grader の注釈を 1 つにまとめ source-size の上限 2000 行に収める`
- unit binding（`crates/task-dispatch`。記録 [binding](grader-run/binding.md)）
  - `grader-run binding: goal_grader を reviewer run に結び付け、goal_grader の root は reviewer run を省かない` — `goal_grader::judge` の照合
    （片方だけの file → `no_reviewer_run` → `grader_run_mismatch` → check-verdict）、`review::fresh_reviewer_run_required` を 3 か所で読む、
    reviewer run の env に `CELERIS_RUN_ID`。ADR real-llm-loop に付記（分岐の置き場と実装の細目）を足した。
  - `grader-run binding: review_task と run_reviewer_inner を repo health の関数の行の上限に収める`
  - `grader-run binding: 進捗`
  - `grader-run binding: spawn_review と dispatcher の module を repo health の行の上限（base の値）に収める`
  - `grader-run binding: spawn_review と dispatcher の module を base の行数以下に収める（reviewer の選択の見送りを let-else に）`
  - `grader-run binding: 進捗（repo health の check の直し）`
- unit e2e（`crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs`。記録 [e2e](grader-run/e2e.md)）
  - `grader-run e2e: goal_loop_impl_e2e の判定を stub reviewer の run が書く形にし、worker が置いた判定が rejected になる E2E を足す` — 試験が
    `goal-grader/<o>/` に判定を置く形を撤去し、stub reviewer（試験の `WorkerAdapter`）が env の `CELERIS_RUN_ID` で書く形にした。
    `goal_loop_impl_e2e_a_worker_placed_verdict_is_rejected` を足した。
  - `grader-run e2e: 進捗`
- unit stub-harness（`scripts/dev/long-horizon-pilot/`。記録 [stub-harness](grader-run/stub-harness.md)）
  - `grader-run stub-harness: pilot の stub の束と判定を worker の run から final review の reviewer run（CELERIS_RUN_ID で結ぶ）へ移す` — `stub_harness.py` の
    `write_grader_files` を worker の分岐から Review の分岐へ移した。`test-long-horizon-pilot.sh`（一時 daemon・LLM 0）で `bundle_id` が root の reviewer run に
    結び付くことを確かめた（exit 0、1159 秒。記録 stub-harness の「結果」）。
  - `grader-run stub-harness: 進捗`
- unit closeout（この file）
  - `grader-run closeout: controller-holder ADR に『未解決』の 1 行目の解消の付記、進捗 grader-run.md` — ADR 2026-12-06-goal-loop-controller-holder の末尾に
    付記（2026-12-07、task 01M9882EG63ENY6CNJKJ80D6CX）を足した。『未解決』の 1 行目（本物の root で grader の判定を作る主体が無い）を ADR real-llm-loop D1 で
    解消したと書いた。『未解決』の本文の行は消していない。
  - `grader-run closeout: 進捗に提出時の HEAD の検査の結果を書く` — この file の「証拠」の節。
- 統合の commit（celeris が作った）: `integrate wu/e2e (phase core)`・`integrate wu/stub-harness (phase pilot)`。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main、WU の範囲は `$CELERIS_WU_BASE`）
Rust・web・script の試験と clippy・fmt は、この節を書く前の closeout の commit で実行した（提出時の HEAD との差分はこの進捗 file だけ）。
文書の検査 3 つと範囲の検査は、この節を書いた後の HEAD で再実行した。task の受け入れ条件ごとに書く。

- 条件 0（`goal_grader_reviewer_`）: `cargo nextest run -p task-dispatch -E 'test(goal_grader_reviewer_)'` → exit 0、8 tests run: 8 passed（2066 skipped）。
- 条件 1（本物の tick の E2E）: `bash scripts/dev/goal-loop-impl/run-e2e.sh <artifacts>/e2e-raw 'goal_loop_impl_e2e_'` → exit 0、15 tests run: 15 passed、
  7 traces checked、`e2e.jsonl` 15 行、`skip.log` なし（SKIP 0）。
- 条件 2（repo の検査）:
  - `bash scripts/dev/test-affected.sh`（基準 `$CELERIS_WU_BASE`。この WU の差分は文書だけ）→ exit 0、「試験対象の変更なし（docs のみ等）」、
    `repo_health_gate: all checks passed`。
  - `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh`（基準 `git merge-base HEAD main`、task の branch 全体）→ exit 0、18 分 27 秒。
    対象 crate 14 個（celeris・celeris-campaign・celeris-credentiald・celeris-mcp・celeris-script・celerisctl・e2e・llm-proxy・routing-eval・task-api・
    task-core・task-dispatch・task-ops・task-worker）、nextest 9046 tests run: 9046 passed・36 skipped、script bundle の SKIP 0 件。
    repo-health は verdict=pass（new 0・worsened 0・existing 742）。web の `tsc -b` と unit 108 files・777 tests passed、control-ts の typecheck と
    167 tests passed、`test-ts-verify` 20 passed・0 failed。
  - `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- 条件 3（文書の link・ADR 番号・進捗の索引）: `sh scripts/dev/check-doc-links.sh` → `check-doc-links: ok`、`sh scripts/dev/check-adr-numbers.sh` →
  `check-adr-numbers: ok (493 files)`、`sh scripts/dev/progress-index.sh --check` → `progress-index --check: ok`（3 つとも exit 0）。
- この unit の check:
  - `test -f agent-docs/progress/2026-12-07-goal-loop-real-llm/grader-run.md && grep -q '01M9882EG63ENY6CNJKJ80D6CX' agent-docs/adr/2026-12-06-goal-loop-controller-holder.md` → exit 0。
  - `git diff --quiet $(git merge-base HEAD main) -- scripts/dev/goal-loop-eval/ tests/fixtures/long-horizon/` → exit 0（差分 0）。
  - 範囲 `sh "$CELERIS_WU_SCOPE_PATHS"` → ADR 2026-12-06-goal-loop-controller-holder とこの進捗の 2 file だけ（範囲外 0）。

## 未解決
- 実 LLM の reviewer が形どおりの束と判定を書けるかは未確認（stub でしか通していない）。書けなければ goal_grader が `rejected` にし、到達に数えない。
  担当: 人（運用者）が ADR real-llm-loop D7 の手順で実 LLM の pilot を流し、unit real-eval が取り込む。再開の条件: 決定 `real-llm-pilot-run` への人の答え。
- `docs/architecture-map.md` の goal_grader の行（「final review の暗黙の条件 goal_grader」）と `scripts/dev/goal-loop-eval/README.md` の goal_grader の説明は、
  reviewer run が書くことと run の結び付け（`grader_run_mismatch`・`no_reviewer_run`）をまだ書いていない。ADR real-llm-loop の「影響」は unit grader-run が直すとしたが、
  binding は範囲の外として残し、e2e・stub-harness・この closeout（範囲は `agent-docs/progress/`・`agent-docs/adr/` だけ）も範囲の外だった。
  担当: real-llm-loop の後の unit（例: unit real-eval か real-llm-loop の closeout）。この task の closeout の check
  （`git diff --quiet $(git merge-base HEAD main) -- scripts/dev/goal-loop-eval/ tests/fixtures/long-horizon/`）がこの task での変更を禁じているので、README は別の task で直す。
- D1 では review ごとに判定の sha256 が変わる（`bundle_id` に reviewer run id が入る）。controller の key `grader_not_reached:<o>:<sha16>` は、新しい reviewer run が
  同じ内容の判定を書き直すたびに新しくなり、人に聞き直す（記録 e2e の『未解決』）。done の root の再 review は reopen の後だけなので今の経路では起きにくい。
- `fail_by_review`（E2E の補助）は reviewer の判定を後から不合格に書き換える形のまま（goal_grader を付けない review なので D1 の撤去の対象外）。
- 試験の build で `goal_loop_impl_e2e.rs` の `time::format_description::parse` が deprecated の warning を出す。main にも同じ行があり、この task の変更ではない。
  `cargo clippy --workspace`（試験を build しない）は通る。直すなら別の task。

## 提案
- controller の grader の key を、判定の file の sha256 でなく、結び付けの欄（`bundle_id`・`bundle_sha256`・`grader.run_id`）を除いた判定の内容
  （`items`・`achieved` など）から導くかを、control-ts を範囲に持つ後の task で決める。決めるまでは `goal_loop_impl_e2e_b_answer_then_same_verdict_does_not_reask`
  が今の挙動（書き直しで 1 回聞く）を固定している。
- architecture-map の goal_grader の行と goal-loop-eval の README の直しを、real-llm-loop の後の unit の範囲に入れる（上の『未解決』の 2 つ目）。
