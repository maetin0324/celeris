---
title: pivot-rule / e2e-review — review 不合格の root から v2 の root が起票される E2E を足す
tasks: [01M9D19SPCQ01B3PPFSSABER87]
status: done
updated: 2026-12-09
completed: 2026-12-09
---
# pivot-rule / e2e-review（WU）

基準は `$CELERIS_WU_BASE`。[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-09（unit pivot-rule）の (3)(5)(7) を確かめる E2E
`goal_loop_strategy_root_pivot_review_failed_v1_root_then_v2_root_runs_the_other_candidate` を
`crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e_strategy_pivot.rs` に足した（LLM 0、本物の TS bundle、一時 DB）。
production の code・control-ts・C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・評価器の prompt・rubric・`approval-item5.json` は変えていない。
LLM の run・実 LLM の pilot は起こしていない。本番に触れていない。

## 結論
- 規則 9b の経路は付記どおりに動く。v1 の root が決定的 check の不合格で review に落ちて failed（`failure_class` `review_failed`、分類 `worker_bug`）
  になると、controller は同じ版で直ちに再試行せず（`pc/review-failed/retry` 0 件）、`pc/review-failed/strategy-replan` で CoS 入力を 1 件置き、
  `pc/review-failed/strategy-replan/waiting` で待つ。待ちの note は理由と再開の条件
  （`root <id> は review で不合格（分類 worker_bug）。再開の条件: 戦略 pivot-e2e の v1 より新しい版を人が承認し、selected が cut-min-edges と別の候補になる`）。
  待ちの時間（24 時間）を越える 48 時間と再起動 1 回でも起票は 0 件。
- v2（A を failed の root の参照の `refute` で却下、B を selected）の承認と Critic の合格の後、規則 6b が failed の root を評価し（`pc/checkpoint/evaluate`、
  trigger `refute:pivot-e2e:v2:e-a-not-reached`）、評価の side run を通した後に規則 1d の `pc/checkpoint/act`、続けて 9b の
  `pc/review-failed/strategy-next` が試行 2 の root を 1 件起票した（key `outcome:c08:2`、refs は v2、objective に B と retry の理由、起票の記録の候補は B）。
- 再起動 2 回（48 時間）の後も root は 2 本、`launch_root` 2 件、9b の replan 1・評価 1・act 1・CoS 入力 1 で重複 0。
- **新しく分かったこと**: この経路では試行 2 の起票の後に、規則 1b（runaway guard）が人に 1 回聞く（`pc/no-progress`、key `no_progress:1:0`）。
  試行 1 の root が failed で進捗（`progress_epoch`）が進まないので、効果つきの判断 5 件（launch_root 2・9b の replan 1・evaluate 1・act 1）が
  `max_no_progress_decisions`（既定 5）に達する。受信箱の文は「controller の phase は blocked です。人が問いに答える…まで判断しません」。
  起票は済み、試行 2 の root は `ready` のまま、3 本目は起きない。grader 未達の経路（root は reviewer の合格で done、進捗が進む）では聞かない。
  試験はこの挙動をそのまま assert した（上限を上げて隠していない）。扱いは下の「未解決」と「提案」。

## 実装前 brief
1. 根本原因: 規則 9b の新しい判断（付記 (3)）を、Rust の snapshot（`failure_class`・決定的 check の判定・checkpoint の起票時の版）と本物の TS bundle と
   評価の side run を通して確かめる試験が無かった。control-ts の decide の試験は snapshot を手で組む。
2. 責務 owner: 試験 file `goal_loop_impl_e2e_strategy_pivot.rs`（Pilot の pivot の助け）。production の owner（TS の決定器・snapshot）は先の unit が直した。
3. 既存の再利用先: e2e-grader の助け（`strategy_doc_task`・`strategy_v1`・`strategy_v2`・`produce_strategy`・`approve_strategy`・`critic_review`・
   `cos_create_child`・`run_evaluation`・`decisions_after`・`launch_actions`・`snapshot_strategy`）、`Pilot::fail_by_review`（`goal_loop_impl_e2e_b_root_failed_keeps_outcome_open`
   と同じ review の不合格の流れ）、Outcome の `checks` を root の `Check::Command` にする `launch_root_spec`（`long_horizon_pilot_review.rs` と同じ形）。
   目的の文の `goal_loop_impl_e2e_worker_fail.rs` の流れは worker の run の失敗（`failure_class` `infra`）で review_failed にならないので、review の
   不合格の流れ（`fail_by_review`）を使った。
4. 選択肢: (a) 既存の試験を複製して 9b 用に直す → 手順 1・5・9 と記録の照合の二重実装になるので不採用。(b) 手順 1（v1 の承認）・5（v2 の起票と承認）・
   v2 の記録の照合・再起動 2 回を助け（`approved_v1`・`approved_v2`・`assert_v2_recorded`・`restart_twice_holding`）にし、既存の試験もそれを使う（採用）。
   `strategy_v2` の反証の証拠は `Refute`（終わり方・出典・参照）で受ける。worker_bug は TS が決定的 check を作らないので、依頼の Outcome に `checks`
   を付けて root に `Check::Command` を持たせた（`Pilot::e2e_checked`、repo は置かず check は一時 dir の下の root の作業場所で走る）。
5. 新しい状態・分岐・fallback・port: 無し（試験の助けだけ）。
6. 撤去対象: 既存の試験の手順 1・5・9 と記録の照合の本体（助けに移した）。`snapshot_strategy` は `snapshot` から導く。
7. 不変条件と試験: 下の表。

## 試験
| 試験 | 守る不変条件（付記 2026-12-09） | 既存の試験で検出できない理由 |
|---|---|---|
| `goal_loop_strategy_root_pivot_review_failed_v1_root_then_v2_root_runs_the_other_candidate`（新） | (3): 戦略を持つ root が review_failed・worker_bug で終わると同じ版で直ちに再試行せず、CoS に次の版を 1 回頼み、理由と再開の条件を持つ待ち。承認済みの次の版が出るまで待ちの時間と再起動を越えても起票しない。(3)(5): failed の root でも v2 の反証で評価が起き、評価の実行中は起票せず、act の後に v2 の B で試行 2 を起票。(7): 再起動 2 回の後も root 2 本、replan・評価・CoS 入力は重ならない | `goal_loop_impl_e2e_b_root_failed_keeps_outcome_open` は戦略の無い root で決定的 check も持たず（分類 spec_gap）、旧い `pc/review-failed` → `…/retry` を見る。control-ts の `goal_loop_strategy_root_pivot_review_failed_waits_then_launches_next_version` は snapshot を手で組み、Rust の `failure_class`・check の判定・checkpoint の起票時の版の欄・評価の起動口を通らない。grader 未達の E2E は done の root の 9a の cp の枝だけ |
| `goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate`（助けに置き換え） | 変更なし（e2e-grader の記録のとおり） | — |

## 証拠（提出時の HEAD で実行）
| 受け入れ条件 | コマンド | 結果 |
|---|---|---|
| 0・1 | `d=$(mktemp -d) && bash scripts/dev/goal-loop-impl/run-e2e.sh "$d" goal_loop_strategy_root_pivot_review_failed_` | exit 0、`1 test run: 1 passed`。raw の判断の列: 失敗の後 `pc/review-failed/strategy-replan` → `…/strategy-replan/waiting`、v2 の前の判断 10 件は replan 1・待ち 9、v2 の後 `pc/checkpoint/evaluate`、評価の後 `pc/checkpoint/act` → `pc/review-failed/strategy-next`、再起動の後 `pc/no-progress`。`counts_after_launch` `{act_effect: pending, roots 2, launch_root 2, strategy_replan 1, old_review_failed 0, checkpoint_act 1, evaluate 1, cos_inputs 1}`、`root_2.key` `outcome:c08:2`、dup 0、`chat_runs` 0、`llm_calls` 0 |
| 0・1 | `d=$(mktemp -d) && bash scripts/dev/goal-loop-impl/run-e2e.sh "$d" goal_loop_strategy_root_pivot_` | exit 0、`2 tests run: 2 passed`（既存の grader 未達の試験も pass） |
| 2 | `bash scripts/dev/test-affected.sh` | exit 0、`4113 tests run: 4113 passed (11 slow), 11 skipped`、`repo_health_gate: all checks passed`（対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。health の worsened 1 件は Python の `UsageError` の重複の warning で、この変更と無関係） |
| 2 | `cargo clippy --workspace -- -D warnings` | exit 0 |
| 2 | `cargo fmt --all -- --check` | exit 0 |
| — | `sh "$CELERIS_WU_SCOPE_PATHS"` | `goal_loop_impl_e2e_strategy_pivot.rs` とこの記録だけ |

## 未解決
- 9b の経路（試行 1 の root が review 不合格で failed）では、試行 2 の起票の後に規則 1b の `pc/no-progress` が人に 1 回聞き、controller の phase が
  `blocked` になる（答えるまで判断しない）。試行 2 の root は dispatcher で進むが、その終端の後の判断（grader の判定・到達の記録の要求・次の版）は
  人の答えまで止まる。実 LLM の再試行（C11 の new 2 試行）で試行 1 が review 不合格になると、人手介入が 1 回増える。規則 1b は付記 (5) で
  「変えない」とした規則で、この WU の範囲（試験）では直さない。
- 台本の CoS は chat の入力を読まないので、act の CoS 入力は `pending` のまま（e2e-grader と同じ）。

## 提案
- 承認済みの次の版の起票（`pc/review-failed/strategy-next`・`pc/grader-not-reached/strategy-next`）を規則 1b の連続の数え方でどう扱うかを、
  unit closeout か後続の task で決める。案: (a) 今のまま（failed の後の pivot で人に 1 回聞く。runbook の実行前の確認と人手介入の見込みに書く）、
  (b) 人が承認した新しい版を進捗（`progress_epoch`）に数える（Rust の snapshot の導出の変更）、(c) 規則 1b の上限を戦略を持つ案件で上げる。
  変えるなら ADR の付記と control-ts の試験が要る。
