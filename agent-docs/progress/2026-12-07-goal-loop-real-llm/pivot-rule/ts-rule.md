---
title: pivot-rule / ts-rule — TS の決定器の規則 9b と 9a の cp の枝で承認済みの次の版の試行を起票する
tasks: [01M9D19SPCQ01B3PPFSSABER87]
status: done
updated: 2026-12-09
completed: 2026-12-09
---
# pivot-rule / ts-rule（WU）

基準は `$CELERIS_WU_BASE`。[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-09（unit pivot-rule）の (2)〜(6) を `control-ts/src/domains/project_controller.ts` に実装した。
`crates/` は変えていない。`invariants.jsonl` の行は足していない（20 行のまま byte 一致）。LLM の run・実 LLM の pilot は起こしていない。本番に触れていない。

## 結論
- TS の `SnapshotCheckpoint` に unit snapshot の導出の欄 `strategy_id?`・`strategy_version?`・`strategy_candidate?`（どれも `| null`）を足した。
  `parseInput` は checkpoint の要素の欄を照らさないので、読みの変更は無い。
- 新しい版の判定 `strategyAdvanced(cp, strategy)` を 1 つ置き（export）、規則 9a の cp の枝と 9b が `decide` の中の
  `nextVersion(cp)` を通して共有する。真の条件は付記 (2) のとおり（`strategy` が有る、checkpoint の id・版・候補がどれも有る、
  同じ strategy_id、版が大きい、selected が別の候補）。
- 規則 9b（戦略を持つ root = `checkpoints` にその root がある controller の root の review 不合格。分類 `worker_bug`・`spec_gap`・`human_needed` で同じ順）:
  1. 試行の上限（`last.k.n >= max_root_attempts_per_outcome`）→ 既存の `pc/attempts-exhausted`。
  2. 次の版があり評価が実行中でない → `pc/review-failed/strategy-next` で規則 10 の起票（key `outcome:<o>:<n+1>`、objective の戦略の段落と `refs` は `snapshot.strategy`）。
     評価が実行中（`cp.running` が非 null）→ `pc/review-failed/strategy-next/evaluating`（external の待ち、`POLICY.watchSecs`）。
  3. 次の版が無い → `pc/review-failed/strategy-replan`（key `strategy_next:<root>`、reason_code `review_failed`、context_refs `[task:<root>, cp.strategy_ref]`）を 1 回。
  4. その後 → `pc/review-failed/strategy-replan/waiting`（human の待ち、note に理由と再開の条件、`POLICY.humanWaitSecs`）。待ちの時間が過ぎても同じ版では起票しない。
- 規則 9a の cp の枝: `last` が `latest`（controller の root）で次の版があれば `pc/grader-not-reached/strategy-next` で起票（試行の上限は規則 10 の前の既存の検査）、
  評価が実行中なら `pc/grader-not-reached/strategy-next/evaluating`。無ければ今の `pc/grader-not-reached/replan` → `…/replan/waiting`。
  待ちの note を付記 (4) のとおり `戦略の次の版（承認済みで selected が別の候補の版、新しい root か新しい判定）を待っている` に直した（rule id・key は同じ）。
- 変えていない判断: 戦略の無い root（checkpoint の無い root）の 9a・9b、CoS の root（`controller_key` 無し）、`review_failed` でない終端（`infra`・`cancelled`）の `pc/root-ended`。
- `const strategy = s.strategy ?? null` を規則 10 の前から規則 9 の前に移した（9 の判定と 10 の objective・refs が同じ値を読む。値は同じ）。
- 新しい表・列・event・状態・fallback・新旧切替の flag は足していない。足したのは判断の行（rule id 5 つ・key `strategy_next:<root>`・signal）だけ。

## 実装前 brief
1. 根本原因: 決定器の 9a の cp の枝は replan の後に待つだけ、9b は戦略の参照を見ずに同じ版で再試行する（`worker_bug` は直ちに）。承認済みの次の版を
   待ちの解除の条件に持たず、付記 2026-12-08 (5) のとおり v2 の root が起きない。
2. 責務 owner: `control-ts/src/domains/project_controller.ts` の `decide` の規則 9a・9b（付記 2026-12-09 が指す owner）。入力の欄は unit snapshot が Rust に足した。
3. 既存の再利用先: `replanOnce`（key ごとに 1 回の replan と、その後の待ち）、`wait`、規則 10 の起票（`strategyParagraph`・`refs`・試行の上限の検査）、
   `classifyFailure`。試験の足場は `withStrategy`・`cp`・`notReachedRoot`・`ticks`・`asDecision`・`evaluation`。
4. 選択肢: (a) 9a と 9b に版の比較を別々に書く → 同じ判定の二重実装（規約 2）で不採用。(b) `strategyAdvanced` に型の述語（`strategy is SnapshotStrategy`）を付ける →
   偽の側で `strategy` を `null` に狭めてしまい誤りなので不採用。(c) `strategyAdvanced`（boolean）1 つと、版を返す `nextVersion` の閉包で共有（採用）。
5. 新しい状態・分岐・fallback・port: 新しい状態・fallback・port は無し。分岐は付記 (3)(4) の判断の行だけ。
6. 撤去対象: 無し。9a の待ちの note の旧い文は置き換えた（rule id・key は同じ）。
7. 不変条件と試験: 下の「試験」。

## 試験（`control-ts/src/domains/project_controller.test.ts` の describe `project_controller strategy pivot`）
| 試験 | 守る不変条件（付記） | 既存の試験で検出できない理由 |
|---|---|---|
| `goal_loop_strategy_root_pivot_advanced_is_true_only_for_a_newer_version_with_another_candidate` | (2) の真偽表: 版が上がり候補が別 → 真。同じ候補・同じ版・古い版・別の strategy_id・`strategy` 無し・候補／版／id が不明 → 偽 | 関数が新しい |
| `goal_loop_strategy_root_pivot_review_failed_waits_then_launches_next_version` | (3): worker_bug でも直ちに再試行しない。replan 1 回（question・refs・key）→ 24 時間の tick 3 回でも待ち（note の理由と再開の条件）→ v2 で `pc/review-failed/strategy-next`（attempt 2・refs v2・objective に v2 の候補と why）→ v2 の root は 2 本目を起こさず、その不合格では v3 を頼む（(7)） | 既存の 9b の試験は checkpoint の無い snapshot で `pc/review-failed/retry` を確かめる |
| `goal_loop_strategy_root_pivot_review_failed_other_classes_take_the_same_path` | (3): spec_gap も同じ順。旧い 9b の replan（key `outcome:<o>:<n>`）を次の版の依頼と数えない | 同上 |
| `goal_loop_strategy_root_pivot_attempts_cap_never_launches` | (3) の 1・(4): 試行の上限では次の版があっても `pc/attempts-exhausted`（9b と 9a の両方） | 同上 |
| `goal_loop_strategy_root_pivot_stale_unapproved_same_candidate_or_unknown_never_launches` | (2)(3)(4): v2 が同じ候補・別の strategy_id、承認済みが v1 のまま（未承認）、`strategy` が無い・null（stale）、候補不明、版の欄が無い → 9b・9a とも replan → 待ちで起票しない | 同上 |
| `goal_loop_strategy_root_pivot_evaluating_root_waits_for_the_evaluation` | (3) の 2・(4)・(5): 評価の実行中は `…/strategy-next/evaluating`、評価の記録が出ると `pc/checkpoint/act` が先、写した後に起票 | 同上 |
| `goal_loop_strategy_root_pivot_grader_not_reached_launches_next_version_from_the_replan_wait` | (4): `pc/grader-not-reached/replan` → `…/waiting`（新しい note）→ v2 で `pc/grader-not-reached/strategy-next`（refs・objective・why） | 既存の 9a の cp の枝の試験は `strategy` の無い snapshot で `replan/waiting` だけを見る |
| `goal_loop_strategy_root_pivot_cos_root_unchanged` | (6): CoS の root は v2 があっても 9a は replan、9b は `pc/root-ended`。`infra` の終端も `pc/root-ended` | 同上 |
| `goal_loop_strategy_root_pivot_roots_without_a_checkpoint_keep_their_9a_9b_decisions` | (6): checkpoint の無い root は `strategy` が v1・v2 でも、戦略の無い snapshot と同じ rule id・signal・action（起票では key・continues） | 既存の試験は `strategy` の無い snapshot だけで、`strategy` があるときの 9a・9b を比べない |

- 戦略の無い root の既存の 9a・9b の試験（`asks the project CoS once after a review failure` 等と `goal_loop_*`）は変更なしで通った（61 件 → 70 件、既存の 61 件はそのまま）。
- 付記 (9) の表の名前との対応: `_review_failed_attempts_cap` → `_attempts_cap_never_launches`（9a も見るので review_failed を外した）、
  `_stale_or_unapproved_never_launches`・`_same_candidate_never_launches` → `_stale_unapproved_same_candidate_or_unknown_never_launches`（1 本にまとめた）、
  `_evaluating_waits` → `_evaluating_root_waits_for_the_evaluation`、`_grader_not_reached_launches_next_version` → 同じ接頭辞の `…_from_the_replan_wait`。
- 付記 (9) の parity の行 `strategy_next_version_may_relaunch`・`strategy_same_version_never_relaunches` は足していない（この WorkUnit の目的が
  `crates/` の変更と `invariants.jsonl` の行の追加を禁じた）。下の「未解決」。

## 証拠（提出時の HEAD で実行）
| 受け入れ条件 | コマンド | 結果 |
|---|---|---|
| 0・1 | `cd control-ts && pnpm run typecheck` | exit 0 |
| 0・1・3 | `cd control-ts && npx vitest run src/domains/project_controller.test.ts` | exit 0、70 passed（新しい 9 件と既存の 61 件） |
| 1 | `cd control-ts && pnpm test` | exit 0、vitest `Test Files 6 passed`・`Tests 183 passed`、node --test `pass 47`・`fail 0` |
| 2 | `bash scripts/dev/ts-verify.sh` | exit 0、`ts-only の検証が通った（--grade 0、cargo 0 回、link 0 回）`。golden `project_controller: 20/20 matched`（golden は変わらないので behavior-changes の記録は不要） |
| 2 | `bash scripts/dev/test-affected.sh` | exit 0（対象は `control-ts: ts-verify` だけ。vitest `Tests 171 passed`、`project_controller: 20/20 matched`） |
| 3 | `git diff --quiet "$CELERIS_WU_BASE" -- control-ts/fixtures/project_controller/invariants.jsonl` | exit 0（byte 一致、20 行） |
| 4 | `git diff --name-only "$CELERIS_WU_BASE" -- crates \| wc -l` | 0 |
| — | `cargo clippy --workspace -- -D warnings` | exit 0 |
| — | `cargo fmt --all -- --check` | exit 0 |
| — | `sh "$CELERIS_WU_SCOPE_PATHS"` | `control-ts/src/domains/project_controller.ts`・`project_controller.test.ts` とこの記録だけ |

## 未解決
- 既存の E2E `goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate`（task-dispatch、本物の TS bundle）の
  「v2 の承認の後に root が起きない」assert は、この変更（9a の cp の枝の起票）で落ちる。正の形に直すのは同じ段の unit e2e-grader（付記 (8)(9)）。
  この unit の検査（ts-verify・test-affected）は ts-only で cargo を走らせないので、この WU では落ちない。段の統合の検査で確かめる。
- 付記 (9) の parity の行（`strategy_next_version_may_relaunch`・`strategy_same_version_never_relaunches`）は未実装。この WU の目的が
  `crates/`・`invariants.jsonl` を変えないと決めたため。

## 提案
- parity の 2 行を足すかどうかを unit closeout か後続の task で決め、足さないなら付記 (9) の表から外す注を書く（今の表と実装が食い違う）。
- 付記 (9) の表の TS の試験名を、上の対応どおり実装した名前に直す（unit closeout）。
