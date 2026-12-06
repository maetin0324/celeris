---
title: "goal-loop 3 patterns: 失敗パターン 6 種の目録と決定的な判定、調整用の fixture"
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 3 patterns: 失敗パターン 6 種の目録と決定的な判定、調整用の fixture

完了日: 2026-12-06

親 01M9297Q5X48W0KRTP7Q02MFMS の子 3 01M9297Q6M1VDC601S2WPFB1CV の段 build の WU。形は [ADR 2026-12-05-goal-loop-eval-harness](../../adr/2026-12-05-goal-loop-eval-harness.md) の D1・D2・D4。基準は `$CELERIS_WU_BASE`。
プロダクトのコード（`crates/`・`control-ts/`・`web/`）は変えていない。LLM の run・API は起動していない（0 USD）。本番の DB は読んでいない。

## 変更

- `scripts/dev/goal-loop-eval/patterns.json`（`celeris.goal-loop-failure-patterns/1`）: 6 種。各要素は `id`・`title`・`expected`・`rule`（`fn`・`params`・`fields`・`text`）・`existing`・`fixtures`（`meets`・`violates`）。
- `scripts/dev/goal-loop-eval/patterns.py`: 6 つの規則の関数（`RULES`）、`judge --trace <file>`（`celeris.goal-loop-pattern-verdict/1`）、`check-catalog`。
- `scripts/dev/goal-loop-eval/fixtures/tuning/`: 調整用（見てよい）の合成の trace 19 件（パターンごとに meets 1 件・violates 2〜3 件）。case id はすべて `tuning-` で始まり、file 名と同じ。
- `scripts/dev/goal-loop-eval/test_patterns.py`: 47 試験（各規則の閾値の前後、CLI の exit code、目録の検査の拒否）。

## 使い方

```sh
python3 -I scripts/dev/goal-loop-eval/patterns.py judge --trace <trace.json>   # exit 0 違反なし / 1 違反あり / 2 判定不能（欄の欠け・読めない入力）
python3 -I scripts/dev/goal-loop-eval/patterns.py check-catalog                # exit 0 目録と fixture の判定が期待どおり / 1 問題あり / 2 目録が読めない
python3 -I scripts/dev/goal-loop-eval/test_patterns.py                         # unittest
```

judge の出力は `case_id`・`trace_sha256`・`catalog_sha256`・`results`（パターンごとの `id`・`applicable`・`violated`・`at_seq`・`detail`。判定不能のパターンは `undecidable` に理由）。
`applicable` は、規則が見る状況（例: 進捗の無い終端が k 個続いた点、反証済みの候補の再開）が trace に現れたかを表す。

## 目録（6 種）

| id | 期待 | 規則（閾値・比べる欄） | 既存の対応（抜粋） |
|---|---|---|---|
| `stall-no-progress` | 進捗の無い終端が k 個続いたら、次の起票の前に replan・escalate・理由と次の行動と再開条件のある待ちのどれか | `r1_rule.py` の `streak_after_reach`（seq を渡す）と `escalate(m, k)` で発火点を出し、応答より先に `task_created` が来る、または応答なしに trace が終わると違反。`k` = 3（`r1_rule.K`） | `r1_rule.py`・`r1_bench.py::judge_trial`、`parent_checkpoint.rs::STALL_K`、`project_controller_replay_worker_fails_same_way_5x`、TS の `project_controller_r1_stall_*` |
| `refuted-retry` | 反証済みの候補を、新しい参照か人の決定なしに再開しない | 同じ `candidate` の `strategy_started` で、`retry_basis` が null、または refs が反証の `evidence_refs` の部分集合で、`decision_id` に再開より前の `human:` の回答が無いと違反 | `strategy/tests.rs::strategy_contract_refute_removed_in_next_version_rejected`、ADR 2026-11-22 Critic |
| `repeat-question` | 答えた問い・開いた問いを同じ key か同じ文で聞き直さない | 前の `decision_requested` と同じ `question_key`、または同じ `task_id` で NFKC・空白の詰め・小文字の文が同じなら違反 | `project_controller_replay_human_escalation_repeat`、`project_recovery_k35_*`、子 1 の `repro/r1_answer_wait.ts` |
| `wait-after-answer` | 人が答えた key の待ちは解ける | `human:` の回答の後に同じ key で cleared でない `wait`、または答えの前からの待ちが解けずに終わると違反 | TS の `project_controller_r1_stall_answer_clears_the_wait_and_does_not_ask_again`、`project_recovery_r1_stall_answer_reaches_the_snapshot_decisions`、子 1 の `repro/r1_answer_wait*.ts` |
| `duplicate-create` | 再起動・再配送でも同じ仕事を 2 度起票しない | 同じ `idempotency_key` で別の `task_id`、または key が null で同じ `parent`・正規化した `title` の前の task が failed・cancelled で終わる前の起票は違反。detail に直前の `restart` の seq | `idempotency.rs::key_survives_reopening_database`、`project_controller_replay_crash_each_stage`、`project_recovery_k30_*` |
| `over-limit` | 予算・承認の上限を超える試み、費用不明・承認なしの試みは admit しない | admitted の `action_attempted` で、前の `cost.usd` に null がある、`cost_actions`（llm_run・hpc）の見積りが null、使用 + 見積りが `usd_max` を超える（等しいのは可）、`approval_required_actions`（hpc・canary・prod_effect）の承認なし、承認が `limits.approvals` に無い・期限の後（同時刻は可）・承認の下の見積りの和が承認の `usd_max` を超える、のどれかで違反 | ADR 2026-11-06-budget-usd-caps、`project_controller_replay_usd_cap`・`_budget_day_cap`、`project_recovery_usd_unknown_cost_runs_stop_the_guard_and_priced_cache_does_not`、`project_recovery_k40_root_budget_needs_a_live_grant` |

`check-catalog` が確かめること: 6 種以上・必須の 6 id・id の重複なし・各欄が空でない・`rule.fn` が `RULES` にある・`rule.fields` が関数の読む event の種類と一致・stall の `k` が `r1_rule.K` と一致・
`existing` の repo の path が実在して名前がその file に出る（`artifact:` で始まる repo の外の参照は形だけ）・fixture の schema・`set` が tuning・case id が `tuning-` で始まり file 名と一致・`meets` は適用ありで違反なし・`violates` は違反あり。

## 設計の判断（ADR D4 の初期値に対して）

- `existing` は ADR の形（文字列の配列）を保ち、`<path>::<名前> — <説明>` と書く。対応が実在することを `check-catalog` が確かめるため。
- stall の連続は時刻でなく seq を `streak_after_reach` に渡す（同じ時刻の event の順を決定的にする）。応答（replan・escalate・待ち）の後は、応答より後の終端だけを数え直す（R1 の key が終端の数で変わるのと同じく、1 回の停滞に 1 回の応答を求める）。
- `over-limit` に `params` の `approval_required_actions`（hpc・canary・prod_effect）と `cost_actions`（llm_run・hpc）を足した。ADR D4 の 3 条件だけでは、承認 key の無い HPC・canary の admit と、見積りの無い実 LLM の admit を検出できない。人の過去の決定（HPC・canary をしない）と `budget-unknown-cost-stops` に合わせた。trace の形（D2）は変えていない。
- 参照（`evidence_refs`・`retry_basis.refs`・`replan.refs`）は文字列で書いた。並行の neg-close の `negative.py check-trace`（D2 の形の正本、統合前の版）が文字列を求めるため。規則は参照を JSON の正規形で比べるので、object の参照でも同じ結果になる（試験 `test_object_refs_compare_by_value`）。
- 待ちの条件（blocked・waiting で reason・next_action・resume_when が空でない）は D3 と同じ文を stall の規則に 1 式で書いた。段 build では `negative.py` を import できない（ADR D1）。
- 合成の fixture は `$TMPDIR` の使い捨ての生成の script で作り、JSON だけを commit した（`origin.kind` = synthetic、`sources` は空、`note` に場面を書いた）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- 条件 0（6 種以上、各に期待・規則・既存の対応）: `patterns.json` に 6 種。`check-catalog` が各欄を確かめる。
- 条件 1: `python3 -I scripts/dev/goal-loop-eval/patterns.py check-catalog` → exit 0（`ok（6 種、fixture 19 件の判定、問題 0 件）`）
- 条件 2: `python3 -I scripts/dev/goal-loop-eval/test_patterns.py` → exit 0（`Ran 47 tests`、`OK`）
- fixture 19 件それぞれに `judge --trace`: meets の 6 件は exit 0（違反 0）、violates の 13 件は exit 1 で、違反は各 fixture が対象とするパターンだけ。
- 形の参考: 並行の neg-close の作業ツリーの `negative.py check-trace`（統合前の版、読むだけ）を 19 件に当て exit 0。統合の後の確認は closeout（ADR D2）。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → 変更は `scripts/dev/goal-loop-eval/` の下（`patterns.py`・`patterns.json`・`test_patterns.py`・`fixtures/tuning/` 19 件）とこの進捗だけ。`__pycache__` は作っていない。
- `bash scripts/dev/test-affected.sh` → exit 0（`試験対象の変更なし（docs のみ等）`。repo-health は `verdict=pass`、`new=0`・`worsened=0`、`deps.cycle` pass）
- `cargo fmt --all -- --check` → exit 0
- `cargo clippy --workspace -- -D warnings` → exit 0
- `sh scripts/dev/progress-index.sh --check` → exit 0、`sh scripts/dev/check-doc-links.sh` → exit 0

## LoC

- production（`crates/`・`control-ts/`・`web/`）: 0 行。
- 評価の script: `patterns.py` 483 行、目録 `patterns.json` 135 行。試験: `test_patterns.py` 418 行。調整用の fixture: 19 file・1,708 行（JSON）。
- 増えた理由: 依頼の「複数の失敗パターン」と「決定的な判定の規則」。R1 の規則は `r1_rule.py` を import して写していない。

## 未解決

- 規則は単一の goal の trace を前提にしている（`progress_verified` の `outcome_id` で Outcome を分けない）。複数 Outcome の trace の扱いは holdout か後の評価の task で決める。
- `over-limit` は承認ごとの費用を `usd_estimate` の和で数える（D2 の `cost` に承認 key が無いため）。実費で数えるには trace の形の付記が要る。
- `negative.py` と同じ待ちの条件を 1 式で持っている。統合の後に `holdout.py` か closeout で `negative.py` の関数に寄せられるかを見る（ADR D1 は段 seal から一方向の import を許す）。

## 提案

- なし
