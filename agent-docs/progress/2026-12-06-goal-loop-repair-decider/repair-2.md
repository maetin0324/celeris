---
title: goal-loop repair-decider repair-2（root_failed の問いの再開の条件から root の reopen を消す）
tasks: [01M96295SEVE35Z63P2KTP70HS]
status: done
updated: 2026-12-06
---
# goal-loop repair-decider repair-2（WorkUnit repair-2）

完了日: 2026-12-06

## 結論
- final review（reviewer 01M96P8BK2FDZ3YYMMWF46VE8J）は条件 0 を不合格にした。付記 R1 と `project_controller.ts` の `root_failed` の
  summary が、再開の条件に「人が root を reopen する」を書いていたが、この操作は効かない。
  - (a) `cancelled` の root は reopen できない（`transition.rs` の `Reopen` は `done | failed → ready` だけ、`task_ops::comment::plan_reopen` は
    「only done or failed tasks can be reopened」で拒む）。
  - (b) `failed` の root を reopen しても、enabled の controller の止まりは解けない（`project_resume.rs` の `question_outcome` は
    `attempts_exhausted`・`reach_record`・`no_grader` の key だけを Outcome の解決として読み、`root_failed` の key は問いの許可・却下でしか解けない）。
- 再開の条件を「人がこの問いに答える（許可・却下。答えの後、試行が残れば次の試行の root を起票、残らなければ試行の上限の問いに進む）」に直した。
  TS の `answered` は kind `resume` の行を見る。Rust の `pc/resume/question` は許可（`authority_answered`）と却下（`question_dismissed`）の
  どちらでもこの行を書くので、どちらでも答えになる。Rust の受信箱の文（`resume_note`）とも矛盾しない。

## 実装前 brief
1. 根本原因: R1 の付記を書いたとき、再開の経路を Rust の再開（`project_resume.rs`）と `Reopen` の受ける状態で確かめずに、reopen を条件に入れた。
   症状は受信箱の行（TS の summary）と付記の文に出た。
2. 責務 owner: 文を作る TS の決定器（`control-ts/src/domains/project_controller.ts` の規則 9 の `root_failed` の `escalateOnce`）と、
   その決定を書く ADR の付記 R1。
3. 既存の再利用先: 既存の TS 試験 `goal_loop_failed_root_asks_root_failed_once`（failed）と
   `goal_loop_cancelled_or_failed_strategy_root_leaves_a_question_instead_of_closing`（cancelled・failed の strategy root）、E2E `run-e2e.sh`。
4. 選択肢: (i) reopen を消して答えだけにする（採用。実際に効く操作だけを書く）。(ii) 状態ごとに文を分け、failed だけ reopen を残す
   （却下: (b) のとおり failed でも reopen では止まりが解けない）。(iii) reopen で `root_failed` を解く経路を Rust に足す（却下: 新しい分岐で、
   この task の範囲と「新しい状態・分岐を足さない」に反する）。
5. 新しい状態・分岐・fallback・port: 無し（文字列だけを変えた）。
6. 撤去対象: 再開の条件の「か、人が root <id> を reopen する」（TS の文、TS の試験の 2 か所の期待値、付記 R1 の文）。
7. 不変条件: `root_failed` の問いの再開の条件は、実際に止まりを解く操作（人の答え）だけを書く。上の 2 件の TS 試験が、failed（分類 infra・flaky・
   other）と cancelled の root の summary に「再開の条件: 人がこの問いに答える（許可・却下。」があり「reopen」が無いことを確かめる。直す前の試験は
   reopen の文が含まれることを確かめるだけで、この誤りを検出できなかった。

## 変えたもの
- `control-ts/src/domains/project_controller.ts`: `root_failed` の `resume` の文から reopen を消し、理由を注記した。
- `control-ts/src/domains/project_controller.test.ts`: 上の 2 件の試験の期待値（reopen を含む → 含まない、答えの文を含む）。
- `agent-docs/adr/2026-12-06-goal-loop-controller-holder.md`: 付記 R1 の受信箱の文の決定を直し、reopen を書かない理由 (a)(b) と試験を足した。
- 進捗: task の進捗、`ts-decider.md`・`effects-e2e.md` の「後の訂正」の節、この file、raw `raw/repair-2/`。

## 確かめた事実（提出時の HEAD で実行）
- `cd control-ts && npx tsc --noEmit`: exit 0。
- `cd control-ts && npx vitest run src/domains/project_controller.test.ts`: exit 0、54 passed。
- `cd control-ts && node scripts/compare.mjs project_controller`: exit 0、19/19 matched（fixture は reopen の文を含まず、変えていない）。
- `bash scripts/dev/goal-loop-impl/run-e2e.sh agent-docs/progress/2026-12-06-goal-loop-repair-decider/raw/repair-2 'goal_loop_impl_e2e_a_|goal_loop_impl_e2e_b_'`:
  exit 0、14 passed、7 traces checked。`e2e.jsonl` の `goal_loop_impl_e2e_b_root_run_failed_keeps_outcome_open`（failed・分類 infra）と
  `goal_loop_impl_e2e_b_root_cancelled_keeps_outcome_open`（cancelled）の受信箱の行は各 1 件、dup_* は全部 0、文は
  「…再開の条件: 人がこの問いに答える（許可・却下。答えの後、…）。controller の phase は blocked です。人が問いに答える（許可・却下）か
  controller の mode を置き直すまで判断しません。…」で reopen を含まない。`grep -c reopen raw/repair-2/traces/*.json` は 7 file とも 0。
- `git grep -n 'を reopen する' -- control-ts`: 0 件（exit 1）。

## 検査（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `bash scripts/dev/test-affected.sh`: exit 0。対象は control-ts の ts-verify だけ（TS だけの変更、cargo 0 回）。typecheck・bundle・unit
  （import グラフで選んだ 5 file、155 件 pass）・golden・safety・integration が通った。`node --test` は 39 pass。
- `cargo clippy --workspace -- -D warnings`: exit 0（warning は vendor の `deno_core` の deprecated 1 件だけ）。
- `cargo fmt --all -- --check`: exit 0。
- `sh scripts/dev/check-doc-links.sh` / `check-adr-numbers.sh` / `progress-index.sh --check`: どれも exit 0。
- 範囲外差分の検査 6 件: 1（migrations・failure_class の導出・grader・eval が不変）は exit 0。2〜6 は exit 1。2〜6 は計画の各 WU
  （adr・closeout・ts-decider・snapshot-shape・effects-e2e）の範囲の検査で、`agent-docs/adr/` と `control-ts/` の両方を許すものは無い。
  review の指摘は付記 R1 の文と TS の文の両方なので、両方を直すと 2〜6 は必ず落ちる（2 と 6 は control-ts の 2 file、4 と 5 は ADR、
  3 は 3 file を出す）。この WU の変更してよい範囲は `agent-docs/adr/` と `control-ts/src/domains/` を含む。
