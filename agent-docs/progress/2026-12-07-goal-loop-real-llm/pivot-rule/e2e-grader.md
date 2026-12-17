---
title: pivot-rule / e2e-grader — 既存の pivot の E2E を評価の side run を越えて v2 の root が起きる正の形に直す
tasks: [01M9D19SPCQ01B3PPFSSABER87]
status: done
updated: 2026-12-09
completed: 2026-12-09
---
# pivot-rule / e2e-grader（WU）

基準は `$CELERIS_WU_BASE`。[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-09（unit pivot-rule）の (4)(5)(7)(8)(9) に合わせ、task-dispatch の E2E
`goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate`
（`crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e_strategy_pivot.rs`）を正の形に直した。
production の code・control-ts・C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・評価器の prompt・rubric・`approval-item5.json` は変えていない。
LLM の run・実 LLM の pilot は起こしていない。本番に触れていない。

## 結論
- 前の形の 7（v2 の承認の後 48 時間で新しい root 0 件・`launch_root` 1 件の負の assert）を、次の正の形に置き換えた。
  1. v2 の承認と Critic の合格の後、規則 6b が v2 の反証の trigger `refute:pivot-e2e:v2:e-a-not-reached` で `pc/checkpoint/evaluate` を出す。
     評価の記録が出るまで root は 1 本のまま（判断は evaluate か `…/strategy-next/evaluating` だけ）。
  2. 評価の side run を本物の起動口で 1 回通す（新しい助け `Pilot::run_evaluation`、同じ file）。controller の tick の段
     `review::parent_evaluation::launch` → `start_side_review` が reviewer run と試行の記録を起こし、stub reviewer が `review.json` の
     `parent_evaluation` に A の反証（root と v2 の文書の参照）・`off_track`・`pivot` を書き、`drain_completions` → `settle` →
     `check_evaluation` が違反 0 の `checked` の最終の記録を root に書く。
  3. cron の wake で規則 1d が `pc/checkpoint/act`（replan、reason_code `checkpoint_pivot`、参照に最終の記録）を出し、その後の tick で
     規則 9a の cp の枝が `pc/grader-not-reached/strategy-next` で試行 2 の root を起票する。key `outcome:c08:2`、`refs` は v2 の参照、
     objective に v2 の段落（selected B「狭い pilot を E・F と続ける」と B の `stop_when`）と retry の理由（試行 1 の root・v1・A・grader の
     not_reached・v2・B）。A の段落は入らない。起票の記録（`root_strategy_ref`）は v2 の文書と候補 B。
  4. 再起動 2 回（48 時間）の後も判断は `pc/root-in-flight` だけで、root は 2 本、`launch_root` は 2 件、grader の replan 1・act 1・評価 1・
     CoS 入力 1、重複 0。escalate 0、Outcome は残る。
- act の replan の CoS 入力（key `…:checkpoint_pivot`）は効果 `pending`（Busy の延期）のまま。台本の CoS は 1 件目の入力（grader_not_reached）を
  chat で読まない（CoS の run は 0）ので、案件ごとの開いた入力の上限（`max_cos_inputs_open_per_project`）で延期される。付記 (5) のとおり
  起票は act の CoS 入力を待たずに進む。この挙動を assert で固定した（再起動の後も `pending`、CoS 入力は 1 件）。
- 直した理由を file の doc の「直した理由」と不変条件の節に書いた（付記 2026-12-09 (8) が付記 2026-12-08 (5) の結論を置き換え、負の assert が
  規則 (i) と矛盾する。前の形は評価の side run を通していなかった）。

## 実装前 brief
1. 根本原因: 前の形の試験は付記 2026-12-08 (5) の旧い結論（v2 の次の root が起きない）を検査していた。unit ts-rule の規則 9a の cp の枝で
   その結論は成り立たない。また Pilot の dispatcher は並列度 0 で `start_side_review` が run を起こさず、評価の side run と act を通せなかった。
   さらに `approve_strategy` の 60 秒の前進で仮想時刻が 5 分刻みから外れ、`run_until` の cron の wake（開始から 6 時間の倍数）が入らなくなっていた。
2. 責務 owner: 試験 file `goal_loop_impl_e2e_strategy_pivot.rs`（Pilot の pivot の助け）。production の owner（TS の決定器・snapshot）は先の unit が直した。
3. 既存の再利用先: Pilot（`run_until`・`restart`・`launch_actions`・`snapshot_strategy`）、`StubReviewer`（final review の stub）、
   `install_test_routes`（試験の route と adapter の差し替え）、`project_checkpoint.rs` の `finish_runs` と同じ `drain_completions` の待ち、
   本物の `parent_evaluation::launch`・`settle`。
4. 選択肢: (a) 最終の記録を試験が直接書く → 起動口・決着・`check_evaluation` を通らないので不採用。(b) `project_checkpoint.rs` の `EvalAdapter` を
   共有 → 返す評価が固定で参照を持たず、別 module の private の型を広げる必要があるので不採用。(c) `StubReviewer` の `critic` 欄を
   `sections`（`review.json` に足す節の object）に一般化し、同じ stub で `critic` と `parent_evaluation` を書く（採用。adapter の二重実装を作らない。
   `goal_loop_impl_e2e.rs` の行数は 1995 のまま）。
5. 新しい状態・分岐・fallback・port: 無し（試験の助け `Pilot::decisions_after`・`Pilot::run_evaluation` だけ）。
6. 撤去対象: 負の assert（48 時間で root 0 件・`launch_root` 1 件・判断が evaluate か replan/waiting だけ）と raw の `addendum_5_negative`・
   `rules_after_v2_approval`・`evaluate_refute_v2_trigger`。`StubReviewer.critic` は `sections` に置き換えた（呼び出し 2 か所を直した）。
7. 不変条件と試験: 下の表。

## 試験
| 試験 | 守る不変条件（付記 2026-12-09） | 既存の試験で検出できない理由 |
|---|---|---|
| `goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate`（直した） | (4)(5): grader 未達の root の後、承認済みの次の版が出ると評価の side run と act を越えてから試行 2 の root が v2 の B を実行する（評価の実行中は起票しない、act の CoS 入力を待たない）。(7): 再起動 2 回の後も root は 2 本、replan・評価・CoS 入力は重ならない | control-ts の decide の試験は snapshot を手で組み、Rust の snapshot の導出の欄・評価の起動口と決着・起票の効果（`launch_root_claim`・`LaunchRootMeta`）を通らない。前の形のこの試験は評価の side run を通さない負の形だった |

- ts-rule の規則の変化で落ちる他の task-dispatch の `goal_loop_` の E2E は無かった（下の証拠の 23 件が pass。戦略の無い root の試験も変更なしで pass）。

## 証拠（提出時の HEAD で実行）
| 受け入れ条件 | コマンド | 結果 |
|---|---|---|
| 0・1・2 | `d=$(mktemp -d) && bash scripts/dev/goal-loop-impl/run-e2e.sh "$d" goal_loop_strategy_root_pivot_v1_` | exit 0、`1 test run: 1 passed`、raw の判断の列 `pc/outcome-open` → `pc/grader-not-reached/replan` → `…/replan/waiting` → `pc/checkpoint/evaluate` → `pc/checkpoint/act` → `pc/grader-not-reached/strategy-next` → `pc/root-in-flight`…、`root_2.key` `outcome:c08:2`、`counts_after_launch` `{act_effect: pending, roots 2, launch_root 2, grader_replan 1, checkpoint_act 1, evaluate 1, cos_inputs 1}`、`duplicates` の dup 0、`chat_runs` 0 |
| 3 | `d=$(mktemp -d) && bash scripts/dev/goal-loop-impl/run-e2e.sh "$d" goal_loop_` | exit 0、`23 tests run: 23 passed`、`7 traces checked` |
| 3 | `bash scripts/dev/test-affected.sh` | exit 0、`4112 tests run: 4112 passed (19 slow), 11 skipped`、`repo_health_gate: all checks passed`（対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch） |
| 3 | `cargo clippy --workspace -- -D warnings` | exit 0 |
| 3 | `cargo fmt --all -- --check` | exit 0 |
| — | `sh "$CELERIS_WU_SCOPE_PATHS"` | `goal_loop_impl_e2e.rs`・`goal_loop_impl_e2e_strategy_pivot.rs` とこの記録だけ |

## 未解決
- 評価の最終の記録（`ArtifactProduced`）は project の wake を作らない（`project_controller::wakes_for_event`）。評価の後の act と起票は、
  cron の reconcile の wake か次の timer で起きる（この試験は `run_until` の 6 時間ごとの cron の wake で進む）。本番で評価の後の起票が
  cron の間隔だけ遅れる。直すかは後続の判断（この WU の範囲外）。
- 台本の CoS は chat の入力を読まないので、act の CoS 入力は `pending` のまま。CoS が 1 件目を読んだ後に 2 件目が届く経路は、この試験では確かめていない。

## 提案
- 評価の最終の記録を書いたとき（`parent_evaluation::settle`）に、その案件の wake を 1 件積むかを検討する（評価の後の act・起票を cron の間隔に
  依存させない）。
