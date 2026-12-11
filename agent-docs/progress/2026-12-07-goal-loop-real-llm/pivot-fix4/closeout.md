---
title: closeout — 記録 pivot-fix4.md・runbook の『pivot の再試行』・提出時の HEAD の検査
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# closeout（WU、pivot-fix4）

結論: task の記録 [pivot-fix4.md](../pivot-fix4.md) を書き、[runbook.md](../runbook.md) の『pivot の再試行』に pivot-fix4 を足した。止める条件（op `rejected_unanswered` で
Ctrl-C）は残し、当たる場面を「決定の要求の形・`needed_before`・key の誤り」に絞った（D4 の後は文書の検査の拒否で `rejected` が出ないため）。
LLM 0 の stub の手順は提出時の HEAD で exit 0。code・試験・script は変えていない。実 LLM は流していない。本番に触れていない。基準は `$CELERIS_WU_BASE`。

## 変えたもの
- `agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix4.md`（新規）: 結論、raw で確かめた事実、直した owner（fix-critic の 5 つ目の読み手を含む）、再現の試験と
  直す前後の表（直す前の出典は WU の check の log）、stub の手順の command と exit code、変えていないもの、本番への移行、未解決事項、提案。
- `agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md`『pivot の再試行』:
  - 上限と費用の累計: `stopped_by=usd_missing` の試行は `usd_spent` が 0.0 で和に入らないので、facts の `invocations` の既知の費用（05:57Z の 1.15579 USD、05:37Z の 2.087546 USD）を
    足す 1 項。2026-12-11 の既知の累計 17.9850642 USD、残り 42.0149358 USD（2 試行の上限の和 12 USD 以上）。
  - 確認 1: pivot-fix2 の (b) に pivot-fix4 の後の挙動、op `rejected_unanswered` の手順に「文書の検査の拒否では出ない、形・指す先・key の誤りで出る」と例の問いの差し替え、
    05:37Z の再試行と pivot-fix4 の (a)(b) の項、end の後の run と drain の期限切れに運用者の止める条件を足さない理由の項。
  - 確認 4: pivot-fix3 の skill の行を `version: "10"` から `strategy-review.md` の「回答を待たず」に替え（版が 11 に上がり当たらなくなるため）、pivot-fix4 の 7 行を足した（18 行）。
  - 流した後に見るもの: op `pause_after_end`・`drain`・`runs_after_end` を読む項と command。

## 止める条件を直した理由
- D4 の後、`strategy_approval_check` の `verify` で落ちた承認の要求は `WorkerDecisionBatch::returned` に入り、まとめの決定 `rejected` を作らない
  （`crates/task-core/src/decision.rs` の `prepare_worker_decisions_verified`）。今の手順の例「decision strategy-approve-v2: the strategy document fails celeris.strategy/1 …」は出なくなる。
- 形・`needed_before` の指す先・key の重複の誤りは今どおり `rejected` で `needed_before: self`。代役の `note_rejected` は答えないので、試行は 7200 秒まで待つだけになる。
  止めて人に返す手順はこの場面に当たるので残した。
- end の後の run と drain の期限切れ: D5 の後は end の後に run が起きない。drain の期限を過ぎて切られた run は `collect_usage` の `usd_missing` → `pilot_budget.py` の `stop_after` で
  launcher が exit 3 になる（今までどおり）。運用者が止める条件を別に置く必要は無い。

## 実行した command
- `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/closeout-stub"`（提出時の HEAD。runbook と記録の変更の前で、その後の差分は文書だけ）: **exit 0**、
  295 秒、launcher exit 0、`end=achieved`、o1 `reached`、op `stub_v2_type_rejected` の `rejected_decisions` `[]`、`stub_v2_check` before exit 1 → after exit 0、
  `stub_cos_v2_task` status done・`strategy_critic: ok (1 subject(s))`、`pause_after_end` 200、`drain` timed_out `[]`、`runs_after_end` task_runs `[]`・chat_runs `[]`、gaps の `usd_missing` 0。
  `summary.json` の写しと出力の全文は run の成果物 `closeout-stub-summary.json`・`closeout-stub.log`。
- runbook の確認 4 の 18 行（branch 名を `HEAD`、repo を手元に替えて）: 18 行とも `ok`。
- runbook の『流した後に見るもの』の新しい command を stub の raw の `ops/<trial>.json` に当てた: `pause_after_end` status 200、`drain` timed_out `[]`、`runs_after_end` の 3 つの並びが `[]`。
- 前回の試行の raw の `pilot-budget.json`（`usd_spent` 0.0、`stopped_by` `usd_missing`）と facts の `invocations`（23 件、`cost_usd` のある 22 件の和 2.087546 USD）を `python3 -I` で読んだ。
- 禁止の path（`tests/fixtures/long-horizon`・`pilot_gate.py`・`scripts/dev/goal-loop-eval`・`approval-item5.json`）: task の最初の commit の親と HEAD の `git diff` は 0 行。
  `collect_usage`・`serve_strategy_v2`・`note_rejected`・`serve_no_progress`・`serve_reach_records` は同じ 2 つの版で ast が一致。

## 手順の誤りと片付け
runbook の確認 4 の行を `sed` で抜き出したとき、手順 1 の `git worktree add $HOME/scratch/goal-loop-real-llm <branch>` の行も拾って流し、`$HOME/scratch/goal-loop-real-llm`
（この branch の先端の detached HEAD、変更なし）と空の `$HOME/scratch` を作った（2026-12-11 15:35〜15:36Z）。気付いた直後に `git worktree remove` と `rmdir` で消した。
運用者の既存の作業 tree `/local/celeris/data/scratch/goal-loop-real-llm/wt` には触れていない。確認 4 は `grep -q`・`cat-file -e` の行だけを選んで流し直した。

## 提出時の検査
2026-12-11 15:37Z〜15:45Z に、commit「pivot-fix4 closeout: 記録 pivot-fix4.md と runbook の『pivot の再試行』に pivot-fix4 を足す（…）」の HEAD で流した。
その後の差分はこの節と pivot-fix4.md の結果の行だけで、最後の commit の後に文書の検査を流し直した。
- `bash scripts/dev/test-affected.sh` → **exit 0**（150 秒）。変更は文書だけで「試験対象の変更なし（docs のみ等）」。repo health は `verdict=pass`（`fail_grade=0`・`new=0`・
  `worsened=3`・`existing=706`。worsened の 3 件は fix-key・fix-critic の記録と同じ数）、`doc.links`・`adr.numbers`・`progress.index`・`human-text`・`deps.cycle`（既存の 17 件）は pass。
  health の道具の試験 `Ran 126 tests`・OK、`repo_health_gate: all checks passed`。
- `cargo clippy --workspace -- -D warnings` → **exit 0**（59 秒）。
- `cargo fmt --all -- --check` → **exit 0**。
- `bash scripts/dev/check-doc-links.sh`・`bash scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check`・`sh scripts/dev/check-doc-layout.sh scripts/dev/docs-layout.tsv`・
  `python3 scripts/dev/check-human-text.py` → 5 つとも **exit 0**（`check-doc-links: ok`、`check-adr-numbers: ok (496 files)`、`progress-index --check: ok`、`check-doc-layout: ok`、`0 findings`）。
- 範囲の確認 `sh "$CELERIS_WU_SCOPE_PATHS"` → 変えた path は `pivot-fix4.md`・`pivot-fix4/closeout.md`・`runbook.md` の 3 つだけ。

## 未解決事項
- [pivot-fix4.md](../pivot-fix4.md) の『未解決事項』のとおり（ADR の付記 D3・D4・D5 の文面と実装の差、実 LLM の raw に返しの記録が無い、実 LLM の再試行は未実施）。

## 提案
- [pivot-fix4.md](../pivot-fix4.md) の『提案』のとおり。
