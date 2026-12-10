---
title: standin-e2e — LLM 0 の stub で 9b の経路から v2 の代役の承認・試行 2 の root・到達までを確かめる
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: blocked
updated: 2026-12-10
---
# standin-e2e（WU standin-e2e・standin-e2e-b）

attempt 2 は unit standin-e2e-b（計画 v8）。基準は `$CELERIS_WU_BASE`（unit reviewer-zero-usage の直しを含む）。最初に
`git merge --no-edit celeris-wu/01M985CY47M9DDTT43VJNZPJYG/standin-e2e` で attempt 1 の成果を取り込み、同じ check を流し直した。
実 LLM（`--harness config`）は流していない。本番に触れていない。controller の規則・control-ts・crates・C11 の fixtures・approval-item5.json・
pilot_gate.py・check_outcome.py・評価器の prompt は変えていない。

## 結論（attempt 2）
- `test-strategy-pivot-stub.sh` は **exit 1** のまま（この unit の 2 回の run で計 3 回、run の後に celeris が走らせた check も同じ）。attempt 1 の止まり（試行 1 の後の `pc/guard/budget`・`budget:usd_unknown`）は
  unit reviewer-zero-usage の直しで消えた。起動しなかった reviewer の run 3 件は facts の invocations で `cost_usd` 0.0 になり、guard は止めない。
- 規則 9b の CoS 入力 `pc/review-failed/strategy-replan` → 台本の CoS の op `stub_cos_v2` → 代役の op `strategy_v2`（option `approve`、selected
  `raise-write-size` → `defer-dir-fsync`）までは通る。
- その後、controller は `pc/checkpoint/evaluate`（失敗した root の途中評価、trigger `refute:c11-pilot:v2:<証拠>`）を出し、それが最後の判断になる。
  試行 2 の root は起票されず、試行は 300 秒の壁時計で `end=wall_limit`（phase `active`）。受け入れ条件 1 は満たせない。
- 原因（下の『原因』）は crates の側で、この unit の範囲（crates・controller の規則を変えない）の外。1 回目の run は done を返し、run の後の check
  （`test-strategy-pivot-stub.sh` と raw の assert）が同じ `end=wall_limit` で exit 1 になった。2 回目の run（run 01M9ENAPWQ4RDA7W3Y7762A4YQ）は
  コードで原因を確かめ直し、check を流し直して同じ結果を得たので、done を返さず result.json の `yield.plan_issue` で計画の問題を申告した。

## 原因
試行の DB を試験の後始末の前に写して（`sqlite3` の backup）読んだ（Run b2）。
1. 23:52:46.101Z に判断 `pc/checkpoint/evaluate`（効果 `applied`）。消費した wake は `human_changed` 2 件・`decision_answered` 2 件・`children_settled` 1 件。
2. 途中評価の reviewer run が 2 回走った（23:52:46.149Z と .311Z、どちらも `completed`）。1 回目の記録は不正で、daemon.log に
   `parent evaluation invalid below the attempt limit; the next tick retries`。2 回目の後に最終の記録
   `parent-evaluation/<判断の id>.json` の `artifact_produced`（event 188、23:52:46.455Z）が出た。
3. その後、試行の終わりの driver の wake（`external:pilot-after-end`、23:55:49Z）まで `project_wakes` に行が 1 件も無い。
   `project_controller_state.next_wake_at` は NULL。controller の tick が来ないので、規則 1d（`pc/checkpoint/act`）も 9b の
   `pc/review-failed/strategy-next` も判断されない。
4. 途中評価の最終の記録（`artifact_produced`）は wake を作らない。Rust の E2E `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e_strategy_pivot.rs` の
   冒頭の doc にも「評価の記録（`ArtifactProduced` は wake を作らない）の後の判断が起きなかった」とあり、試験は仮想時刻で 6 時間ごとの cron の wake を
   待って先へ進む。試行の daemon には案件の cron の job が無い（`project_wake.rs` の `ProjectWakeKind::Cron` は cron の job からだけ入る）。
- 実 LLM の C11 でも、9b の経路では同じ所で止まり、1 試行の上限 7200 秒まで待つ見込み（未確認。実 LLM は流していない）。
- driver が途中評価の後に wake を送れば stub の試験は通る見込みだが、原因の owner（途中評価の終わりで controller を起こさない crates）の外の回避策に
  なるので置いていない（変更の規約 1・9）。

## 証拠（提出時の HEAD で実行。秒は command の壁時計）
| 条件 | command | 結果 |
|---|---|---|
| 0 | `git merge --no-edit celeris-wu/01M985CY47M9DDTT43VJNZPJYG/standin-e2e`、`git merge-base --is-ancestor celeris-wu/01M985CY47M9DDTT43VJNZPJYG/standin-e2e HEAD` | merge commit を作った（衝突なし）、ancestor の検査 exit 0 |
| 1 | `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <artifacts>/pivot-stub-b1` | **exit 1**、377 秒（build を含む）。`trial C11 new s1 end=wall_limit phase=active roots=failed wall=306 goal_grader=-`、launcher の FAIL は「trials were cut by the wall limit」 |
| 1 | 同上（Run b2、`<artifacts>/pivot-stub-b2`、試行の DB を写しながら） | **exit 1**、310 秒。同じ end。rules `['pc/outcome-open', 'pc/review-failed/strategy-replan', 'pc/checkpoint/evaluate']`、`pc/review-failed/strategy-next` は無い |
| 1 | 同上（2 回目の run、Run c1、`<artifacts>/pivot-stub-c1`。記録だけを変えた commit の後の HEAD） | **exit 1**、309 秒。同じ end（`wall=306`）・同じ rules。op `stub_cos_v2` 86.9 秒、`strategy_v2` 87.9 秒（approve、`raise-write-size` → `defer-dir-fsync`）、`end` 300.8 秒 |
| 2 | 同上の HEAD で `test-strategy-root-stub.sh <artifacts>/root-stub-c`・`test-real-llm-entry.sh`・`test_driver_standin.py` | exit 0（51 秒、`end=achieved`・o1 reached）、exit 0（317 秒、`test-real-llm-entry: OK`）、exit 0（3 秒、16 件 OK） |
| 2 | `bash scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh <artifacts>/root-stub-b` | exit 0、51 秒。`end=achieved`、rules `['pc/outcome-open', 'pc/reach-record', 'pc/resume/question', 'pc/achieved']`、o1 reached |
| 2 | `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh` | exit 0、318 秒。最後の行 `test-real-llm-entry: OK` |
| 2 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py` | exit 0、3 秒（16 件 OK） |

試行 1 の root の判定（Run b2）: criterion 0 は `not evaluated: a deterministic check failed`、criterion 1（command check `measure C11 o1 && check C11 o1`）は exit 1。
facts の invocations の reviewer（at 38・56・82 秒）は `cost_usd` 0.0（attempt 1 では `usage: null`）。

代役の op の行（Run b2 の `pivot-stub-b2/ops/<trial>.json`。`candidates`・`sha256` は省いた）:
- `{"step": "strategy_v1", "at": 5.0, "setup": true, "harness": "stub", "artifact": "strategy/c11-pilot/v1.json", "selected": ["raise-write-size"], "approval": {"option": "approve", "by": "human:pilot", ...}, ...}`
- `{"step": "stub_cos_v2", "at": 86.9, "utc": "2026-12-09T23:52:16Z", "root": "01M9EKG3T7R9AY53100P20JD8J", "task": "01M9EKHNWP081NCJDMAD9K1X7J", "artifact": "strategy/c11-pilot/v2.json", "controller_decision": "01M9EKHNQ8ES8QPXW9BF17AEP6"}`
- `{"step": "strategy_v2", "at": 87.9, "utc": "2026-12-09T23:52:17Z", "decision_id": "01M9EKHP6YGWGX94RG3F94JJVN", "option": "approve", "by": "human:pilot", "selected_from": "raise-write-size", "selected_to": "defer-dir-fsync"}`
- `{"step": "end", "at": 300.8, "end": "wall_limit", "phase": "active", "secs": 300, "deadline_in": -0.8}`
- `strategy_v2_unanswered`・`no_progress_answer`・`no_progress_unanswered`: 0 行（規則 1b の `pc/no-progress` は出ていない）
- `standin`: `{"counted_in_human_interventions": false, "answered": 1, "unanswered": 0, "answered_utc": ["2026-12-09T23:52:17Z"]}`

Run b1 も同じ op の並び（`stub_cos_v2` 86.9 秒、`strategy_v2` 87.9 秒、`end` 300.8 秒）。

repo の検査（test-affected・clippy・fmt・progress-index）の結果は報告の本文に書く。

## 作ったもの（attempt 1、commit 済み。attempt 2 で取り込んだ）
- `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh`（新）: launcher を `LONG_HORIZON_PILOT_STUB_PIVOT=1` で流し、raw の
  `ops/<trial>.json` で rules（strategy-replan・strategy-next があり retry が無い）、試行 1 の root の不合格、op `stub_cos_v2`・`strategy_v2`
  （approve、試行 2 の root の起票より前）、`pc/no-progress` があれば `no_progress_answer`、end=achieved・o1 reached を assert する。exit 0/1/2。
- `scripts/dev/long-horizon-pilot-llm.sh`: `LONG_HORIZON_PILOT_STUB_PIVOT=1`（stub だけ）→ driver の `--stub-pivot`。
- `scripts/dev/long-horizon-pilot/driver.py`: `--stub-pivot`（`--harness stub` だけ）と台本の CoS `stub_cos_next_version`。開始時の戦略 v1 を置く
  試行（C11）では試行の daemon も `[execution.tree] enabled` にした。
- `scripts/dev/long-horizon-pilot/stub_harness.py`: `--pivot`（戦略 v1 を参照する root は計測の出力だけを commit し、次の版の文書 task の run は v<n> を書く）。
- runbook の確認 1 の『**人手の介入（unit standin で決まった）。**』と『流した後に見るもの』の数え方。ADR の付記 2026-12-09（unit standin-e2e）。

attempt 2 で変えたのは、この記録と runbook の節『pivot の再試行』の確認 1 の最後の項（reviewer-zero-usage が直したことの 1 行と、今の exit 1 の理由）
だけ。上限と費用の累計の数値（13.4151262 USD・46.5848738 USD・12 USD）は変えていない。

## 未解決
1. 途中評価（`pc/checkpoint/evaluate`）の最終の記録の後に controller の wake が無い（crates）。直るまで `test-strategy-pivot-stub.sh` は exit 1 で、
   operator が C11 の new の 2 試行を流しても試行 2 の root に届かない見込み（未確認）。
2. 木の有効化（ADR の付記 2026-12-09（unit standin-e2e）の (1)）が実 LLM の C11 の root の run の振る舞いを変えるかは未確認（attempt 1 から変わらず）。

## 提案
- 計画に crates の修復の unit を置き、その後に standin-e2e-b と同じ check を流し直す。修復の案: 途中評価の最終の記録を書く所
  （`crates/task-dispatch/src/review/parent_evaluation.rs` の終わりの処理）で、案件の controller の wake（例: kind `children_settled` と同じ扱いの
  評価の終わりの wake）を同じ transaction で入れる。試験には「`pc/checkpoint/evaluate` の評価が記録を書いた後、cron の wake なしで次の tick が
  規則 1d と strategy-next に進む」を足す（既存の `goal_loop_impl_e2e_strategy_pivot.rs` は 6 時間ごとの cron の wake で進むので、この不具合を検出しない）。
- 1 回目の途中評価の記録が不正（`invalid below the attempt limit`）になる理由は、stub の reviewer の書く形によるものか未確認。直す unit で合わせて見る。
