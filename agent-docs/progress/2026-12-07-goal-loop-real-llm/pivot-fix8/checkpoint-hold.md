---
title: pivot-fix8 checkpoint-hold — 次の版の文書 task の間と承認の後も、旧 root の途中評価で案件を blocked にしない
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: done
updated: 2026-12-16
---
# pivot-fix8 checkpoint-hold（WU、(d) の修正）

完了日: 2026-12-16

2026-12-16。ADR `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` の付記 pivot-fix8 D3（と同じ節の「実装の補記」）
のとおり、control-ts の規則 6b（`pc/checkpoint/evaluate`）の候補から、review 不合格で終わり規則 9b が次の版を頼んだ
strategy root を外した。driver.py は変えていない。

## 実装前 brief

1. 根本原因: 規則 9b は次の版の文書 task を失敗した root の子に頼む。その v2.json が旧 root の subtree の文書として読めると
   旧 root に途中評価の trigger が立ち、規則 6b が 9b の待ちより先に評価を出す。評価が escalate だけを許すと規則 1d の
   `pc/checkpoint/act` が人に聞き、phase が blocked になる（s2 の 708〜732 秒）。
2. 責務 owner: 規則の順と候補を決める control-ts `src/domains/project_controller.ts` の規則 6b（D3 が選んだ owner）。
3. 既存の再利用先: 規則 9b の `replanOf`（判断の記録）、snapshot の root の `continues_root_ids`、試験は control-ts の
   `pivotReviewFailed`・`v1cp`・`ticks` と dispatcher の `Pilot`（`strategy_pivot` の helper）。
4. 選択肢: (i) D3 の条件（`replanOf(strategy_next:<root>)`）だけ、(ii) (i) に「旧 root を続ける root がある」を足す、
   (iii) Rust の `decision_history` に `strategy_next:` の replan の行を窓の外からも載せる。(i) は判断の履歴の窓（64 件）から
   replan の行が出ると旧 root が評価に戻る（e2e の再起動の手順で確かめた）。(iii) は snapshot の組み立ての契約を広げる。
   (ii) を採った（TS だけで、既存の snapshot の欄から導ける）。
5. 新しい状態・分岐・fallback・port: 新しい状態・一覧・port は無し。規則 6b の候補の条件を 1 つ足した（関数 `nextVersionAsked`）。
   key の組み立て `strategyNextKey` は 9b と 6b の共有（同じ文字列を 2 か所で書かない）。
6. 撤去対象: 規則 9b の `strategy_next:${r.id}` の直書き（`strategyNextKey` に置き換え）。既存の e2e 2 件の「v2 の承認の後に
   旧 root を評価する」期待値（D3 で契約を廃止したので、同じ変更で新しい契約に直した）。
7. 不変条件: 9b が次の版を頼んだ review 不合格の root は、文書 task の間・承認の要求の間・答えの後・次の試行の起票の後
   （判断の履歴の窓を越えても）評価に出ない。replan を出していない root・走っている root・別の key の replan の root の評価、
   規則 1d の写し（replan・escalate）は変わらない。試験は下の 4 件と既存の `parent_checkpoint`・`project_controller` の試験。

## (d) の trigger の種類と直した条件

- trigger の種類: s2 の raw では未確認（判断の行の `triggers` は raw に無い。調査は `pivot-fix8/adr.md` の (d)）で、`refute` と推定。
- 再現の試験は s2 と同じ形（v1 の root が決定的 check の不合格で failed → 9b の replan → 台本の CoS が v2 の文書 task を root の子に
  起票 → その run が A を反証する serde で読める v2.json を書く）で、直す前の bundle では文書 task の間に規則 6b が
  `pc/checkpoint/evaluate` を出した。既存の e2e で同じ形の評価の行動の trigger は `refute:<strategy>:v2:<証拠>` だけ
  （`goal_loop_strategy_root_pivot_review_failed_…` の直す前の期待値）。
- 直した条件は trigger の種類によらない（D3）。control-ts の試験は `refute`・`children`・`child_failed`・`budget` の 4 種で確かめた。

## 試験（接頭辞 `checkpoint_during_next_version_`）

- control-ts `src/domains/project_controller.test.ts`:
  - `checkpoint_during_next_version_doc_task_running_waits_without_evaluating_the_failed_root`（不変条件 (1)、trigger 4 種）
  - `checkpoint_during_next_version_approval_open_and_answered_do_not_evaluate_the_failed_root`（(2)。承認の間は `pc/human-wait`、
    答えの後は 9b の待ち、v2 の承認済みで `pc/review-failed/strategy-next`、起票の後は replan の行が窓の外でも見守り。走っている
    R2 の due は今までどおり評価）
  - `checkpoint_during_next_version_absent_keeps_evaluate_replan_and_escalate`（(3)。replan の無い root・失敗した replan・
    grader 未達の別の key の replan では評価し、写していない評価の escalate は 1d がそのまま写す）
- dispatcher `crates/task-dispatch/src/dispatcher/tests/checkpoint_during_next_version.rs`（`Pilot`、本物の TS bundle、LLM 0）:
  - `checkpoint_during_next_version_failed_root_is_not_evaluated_and_approval_reaches_the_stand_in`: 文書 task の間・
    `strategy-approve-v2` が開いている間・答えの後・Critic の後・試行 2 の起票の後 96 時間で、`pc/checkpoint/*` と escalate が 0、
    phase は blocked でない。承認の問いは driver の `APPROVAL_SUBJECT`（driver.py を python3 で import。写しを置かない）に当たり、
    groups は（`strategy/pivot-e2e/v2.json`、`2`、v2 の sha256）。
- 既存の試験で検出できない理由は各試験の注釈に書いた（9b の試験は checkpoint の due が空、6b の試験は replan の判断が無い、
  e2e は文書 task の承認と Critic を一度に進めてから tick する）。
- 契約を変えた既存の試験（D3 で旧 root の評価を廃止）:
  - `goal_loop_strategy_root_pivot_review_failed_v1_root_then_v2_root_runs_the_other_candidate`: v2 の後は評価・写しを挟まず
    `pc/review-failed/strategy-next` で試行 2。効果つきの判断は 3 件になり、no-progress の問いは出ない。再起動 2 回の後は見守りだけ。
  - `goal_loop_eval_wake_review_failed_pivot_without_cron_launches_attempt_2`: cron 無しで v2 の後に試行 2 を起票することだけを
    見る。評価の記録の wake は同じ file の `goal_loop_eval_wake_final_record_wakes_once_and_nothing_else` が引き続き確かめる。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- 直す前（control-ts の規則 6b を修正の前の commit に戻して実行）:
  - `corepack pnpm@12.6.0 exec vitest run src/domains/project_controller.test.ts -t checkpoint_during_next_version`（control-ts で）:
    exit 1、2 failed（doc_task_running・approval_open）/ 1 passed（absent。変えない動き）。どちらも `pc/checkpoint/evaluate` を受けた。
  - `cargo nextest run -p task-dispatch -E 'test(checkpoint_during_next_version)'`: exit 100。「while the document task runs: …
    ["pc/checkpoint/evaluate"]」。
- 直した後:
  - `corepack pnpm@12.6.0 -C control-ts test`: exit 0（vitest 187 passed、node --test 47 pass）。
  - `corepack pnpm@12.6.0 -C control-ts typecheck`: exit 0。
  - `CELERIS_SCRIPT_BUNDLE_DIR=<修正後の bundle> cargo nextest run -p task-dispatch -E 'test(checkpoint_during_next_version) |
    test(goal_loop_strategy_root_pivot) | test(goal_loop_eval_wake) | test(strategy_next) | test(parent_checkpoint) |
    test(project_controller)'`: exit 0、35 passed。
  - `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
    `sh scripts/dev/progress-index.sh --check`・`bash scripts/dev/check-doc-links.sh`: exit 0。
  - `bash scripts/dev/test-affected.sh`（対象: celeris・celeris-campaign・celeris-script・celerisctl・llm-proxy・task-dispatch と
    control-ts）: 未完走。control-ts の段（型検査・試験）は通り、Rust の段は host の検査の枠（2 本が他の task で使用中）を待ったまま
    1260 秒で打ち切った（exit 124、nextest は始まっていない）。次の session が流し直す。

## 未解決事項

- s2 の評価の判断の `triggers` は raw に無く、trigger の種類は推定のまま（提案 1 は `pivot-fix8/adr.md`）。
- 規則 6b の外の経路（人が手で途中評価を頼む操作など）は見ていない。

## 提案

- 無し。

## 再検査 2026-12-16（前の版の check 2 が範囲の check と両立しなかった件。計画の版で解消）

前の版の check 2（`cargo clippy --workspace --all-targets -- -D warnings`）は、範囲外の 4 crate（campaign・celeris・task-api・
task-worker）の試験の code にある既存の lint 13 件（base と差分ゼロ）で exit 101 になり、範囲の check と両立しなかった。
この WU は計画の問題として申告し、実装は変えなかった。13 件は main の取り込みと一緒に親の task が扱い、この task では直さない。

この版の計画で check 2 は次に直った（本体は workspace、全 target は task-core・task-ops・task-dispatch・celerisctl だけ）:
`cargo clippy --workspace -- -D warnings && cargo clippy -p task-core -p task-ops -p task-dispatch -p celerisctl --all-targets -- -D warnings && cargo fmt --all -- --check`

この run では code を作り直していない（実装の commit は前の run のまま）。

## この版の check の結果（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- check 0 `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/checkpoint_during_next_version_/)'`: exit 0（1 passed、4355 skipped）。
- check 1 `bash scripts/dev/test-affected.sh`: この run では流していない（objective のとおり celeris の WU の check に任せる）。
  前の版の同じ実装の HEAD では celeris の check で exit 0（1090 秒）。
- check 2:
  - `cargo clippy --workspace -- -D warnings`: exit 0。
  - `cargo clippy -p task-core -p task-ops -p task-dispatch -p celerisctl --all-targets -- -D warnings`: exit 0。
  - `cargo fmt --all -- --check`: exit 0。
- check 3 `sh scripts/dev/progress-index.sh --check`: exit 0。
- check 4（範囲）: `sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path は 8 件で、すべて許可 path の中（exit 0）。
- 変えない動きの確認（done_when 1）: `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(checkpoint_during_next_version) |
  test(goal_loop_strategy_root_pivot) | test(goal_loop_eval_wake) | test(strategy_next) | test(parent_checkpoint) | test(project_controller)'`:
  exit 0（79 passed）。
- control-ts（done_when 2）: `corepack pnpm@12.6.0 -C control-ts typecheck`: exit 0。`corepack pnpm@12.6.0 -C control-ts test`: exit 0
  （vitest 6 file・187 passed、node --test 47 pass）。版 12.6.0 は `control-ts/package.json` の `packageManager`。

今回の commit 件名: `checkpoint-hold close: 計画の check の clippy の直りとこの版の check の結果を記録し、進捗を done にする`。
