---
title: pivot-fix8 checkpoint-hold — 次の版の文書 task の間と承認の後も、旧 root の途中評価で案件を blocked にしない
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: running
updated: 2026-12-16
---
# pivot-fix8 checkpoint-hold（WU、(d) の修正）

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

## 再検査 2026-12-16（all-targets の check と範囲の check が両立しない。計画の問題として申告）

結論: この WU の check 2（`cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check`）は、
範囲の check 3（許可 path の正規表現）を守ったままでは通せない。落ちる lint はすべて範囲外の 4 crate の既存の code にある。
この WU の実装は変えていない。done を返さず、計画の問題（plan_issue）として申告する。

- `cargo clippy --workspace --all-targets --keep-going --message-format=short -- -D warnings`: exit 101（39 秒）。
  エラーは次の 13 件で、task-dispatch・control-ts・この WU の変えた file には 0 件。
  - `crates/campaign/src/ops_r1_intake_tests.rs:336`（`type_complexity`）
  - `crates/campaign/tests/long_horizon_bench.rs:222`（`explicit_counter_loop`）
  - `crates/campaign/tests/support_cases/mod.rs`（`duplicate_mod`。test `cap_probe`・`lock_cli`・`lock_execution`・`lock_grading` が落ちる）
  - `crates/celeris/src/model_discovery/tests.rs:67`、`crates/celeris/tests/cap_probe_real_daemon.rs:72`、
    `crates/celeris/tests/ops_r1_measure.rs:38`（`empty_line_after_doc_comments`）
  - `crates/task-api/tests/parent_checkpoint_live.rs:664`、`parent_checkpoint_pivot_chain.rs:415`、
    `parent_checkpoint_shadow.rs:574`（`double_ended_iterator_last`）、`parent_checkpoint_shadow.rs:772`・`:978`（`needless_borrows_for_generic_args`）
  - `crates/task-worker/src/adapter.rs:600`（`type_complexity`）、`crates/task-worker/src/cluster_login/tests.rs:1336`（`manual_contains`）
- `git diff --exit-code "$CELERIS_WU_BASE" -- crates/campaign crates/celeris crates/task-api crates/task-worker`: exit 0（4 crate とも差分ゼロ）。
  lint は base からある。repo の標準の検査（`cargo clippy --workspace -- -D warnings`）は test の target を見ないので base でも通る。
- check 3 の許可 path は `crates/task-core/src/parent_checkpoint`・`crates/task-ops/src/(project_snapshot|project_controller_view)`・
  `crates/task-dispatch/src/(checkpoint|project_controller|dispatcher/(project_decider_ts|project_wake|tests/))`・control-ts の
  project_controller・ADR・この進捗だけで、上の 4 crate を含まない。lint を直すと check 3 が落ちる。
- この WU の範囲の検査（提出時の HEAD で実行）:
  - `cargo clippy -p task-dispatch --all-targets -- -D warnings`: exit 0（新しい試験 `checkpoint_during_next_version.rs` を含む）。
  - `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
  - `sh "$CELERIS_WU_SCOPE_PATHS"`: 変更 path は 8 件で、すべて check 3 の許可 path の中。
  - celeris が前回の run の後に流した WU の check（同じ HEAD の実装）: index 0 `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/checkpoint_during_next_version_/)'`
    exit 0、index 1 `bash scripts/dev/test-affected.sh` exit 0（1090 秒）、index 3（範囲）exit 0、index 4（repo-health）exit 0。
    上の「test-affected は未完走」はこの結果で解消した（この run では test-affected を流していない）。

計画への提案（どれか 1 つ）:
1. check 2 を repo の標準の `cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check` にする。試験の lint まで見るなら
   `cargo clippy -p task-dispatch --all-targets -- -D warnings` のように変えた crate だけにする（この WU では exit 0）。
2. 上の 13 件を直す WU（範囲は上の file）を置き、この WU の check 2 をその後に回す。
3. この WU の check 3 の許可 path に上の file を足す。

今回の commit 件名: `phase 1: checkpoint-hold の all-targets の check と範囲の check が両立しないことを記録する`。
