---
title: fix-ctl — 規則 9b の依頼の文と wait の note に『回答を待たず』と strategy-approve-v<n> を書く
tasks: [01M9GYPX19NPZQDVTP1KNT8RF6]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# fix-ctl（WU、pivot-fix3）

結論: control-ts の規則 9b（`pc/review-failed/strategy-replan`、key `strategy_next:<root>`）の依頼の文と wait の note に、
受信箱の root の失敗の件の回答を待たずに次の版の文書 task を起票すること、人の判断は決定 `strategy-approve-v<n>` で受けることを書いた
（付記 2026-12-10（pivot-fix3）D1）。repro-ctl の `strategy_next_replan_` は直す前に exit 100 で落ち、直した後は通る。
規則の判断（いつ replan・wait か、key・reason_code・context_refs・rule id・`next_wake_after_secs`）は変えていない。実 LLM は流していない。本番に触れていない。

## 実装前 brief
1. 根本原因: 規則 9b の question と wait の note が、失敗の件（やり直す・開き直す・諦める）の回答が次の版の起票の条件でないことと、承認の決定の key を
   書いていない。試行 1（seed 1）の CoS は失敗の件を人の判断の待ちと読み、次の版を書かなかった。
2. 責務 owner: `control-ts/src/domains/project_controller.ts` の規則 9b（`replanOnce` の question と `onceDone` の wait の note）。CoS 入力は
   question をそのまま「依頼:」に写す（Rust の `cos_input_text`）ので、Rust 側は変えない。skill は leaf fix-skill の範囲。
3. 既存の再利用先: `launchedWith`・`truncate`・`replanOnce`。試験は repro-ctl の Rust の `strategy_next_replan_…` と、vitest の `pivotReviewFailed`・`v1cp`・`push`・`asDecision`。
4. 選択肢: (a) ADR の例文どおり note に「回答は待たない」と書き、決定の key を戦略の id の後に置く。(b) 「回答を待たず」と決定の key を戦略の id・候補より前に置く。
   (b) を採った。repro-ctl の試験と計画の objective は「回答を待たず」を求める。戦略の id と候補は長さが決まらないので、後ろに置くと 256 字で切られうる。
5. 新しい状態・分岐・fallback・port: 無し。版が不明（`strategy_version` が null）なら key を字 `strategy-approve-v<n>` のまま書く（ADR D1 の指定どおり）。
6. 撤去対象: 旧い question と note の文（試験の期待値も同じ変更で直した）。
7. 不変条件: question は「回答を待たず」・`"parent":"<root>"`・`"project_id":"<案件>"`・「genre は書かない」・`strategy-approve-v<版 + 1>` を含む。
   wait の note は 256 字で切った後も「回答を待たず」と同じ決定の key を含む。確かめる試験は下の 3 つ。

## 変えたもの
- `control-ts/src/domains/project_controller.ts`
  - helper `nextApprovalKey(cp)` を足した（`strategy-approve-v${strategy_version + 1}`、版が不明なら `<n>`）。
  - question: 今の文の後に
    `受信箱の root <r> の失敗の件（やり直す・開き直す・諦める）の回答を待たずに、次の版の文書 task を root <r> の子（body に "parent":"<r>" と "project_id":"<案件 id>" を書き、genre は書かない）に起票する。人の判断は決定 strategy-approve-v<n> で受け、root は承認済みの次の版で controller が起票し直す`
    を足した。案件 id は snapshot の `project.id`（今ある欄）を入れた。pilot の形（id が 26 字）で question は 448 字、note は 186 字で、上限（question 2,000 字の `LONG_TEXT_MAX`、note 256 字）に収まる。
  - wait の note:
    `root <r> は review で不合格（分類 <cls>）。受信箱の root の失敗の件の回答を待たずに次の版を待つ。再開の条件: 人が決定 strategy-approve-v<n> で戦略 <sid> の v<ver> より新しい版を承認し、selected が <cand> と別の候補になる`。
    「回答を待たず」と決定の key は、長さの決まらない戦略の id・候補より前にある。前にあるのは root の id（ULID 26 字）と分類だけなので、256 字で切っても残る。
- `control-ts/src/domains/project_controller.test.ts`
  - 既存の `goal_loop_strategy_root_pivot_review_failed_waits_then_launches_next_version` の question と note の期待値を、定数 `PIVOT_R1_QUESTION`・`PIVOT_R1_NOTE` に移して新しい文にした。
  - 試験 `strategy_next_replan_question_and_wait_note_say_do_not_wait_for_the_failure_item` を足した。守る不変条件: 上の 7。加えて、戦略の id と候補を
    各 200 字にして note が 256 字で切られても「回答を待たず」と `strategy-approve-v2` が残ること、起票時の版が v2 なら `strategy-approve-v3`、版が null なら字 `<n>` のままであること。
    既存の試験で検出できない理由: 既存の試験は文の全文の一致だけを見る。文を変えれば期待値も一緒に変わるので、句の欠けや、長い id で句が切られることを検出しない。
- `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e_strategy_pivot.rs`: `goal_loop_strategy_root_pivot_review_failed_v1_root_then_v2_root_runs_the_other_candidate` の
  `wait_note`（全文の一致）の期待値を新しい文にした。question は部分の一致（root・版・候補・分類・「戦略の次の版」）なので変えていない。
- fixtures・behavior-changes: `control-ts/fixtures/project_controller/invariants.jsonl` と `control-ts/behavior-changes/` に規則 9b の文を固定するものは無い（grep で確認）。変えていない。

## 実行した command（提出時の HEAD で実行）
1. `corepack pnpm@12.6.0 -C control-ts typecheck`: exit 0。
2. `corepack pnpm@12.6.0 -C control-ts test`: exit 0。vitest `Test Files 6 passed (6)`・`Tests 184 passed (184)`、node --test `pass 47`・`fail 0`。
   `vitest run -t strategy_next_replan_`: `1 passed | 183 skipped`。
3. 計画の check `cargo nextest run -p task-dispatch -E 'test(/strategy_next_replan_|goal_loop_impl_e2e_strategy_pivot|goal_loop_eval_wake/)'`（env の bundle なし）:
   exit 0、`3 tests run: 3 passed, 2084 skipped`。走ったのは `strategy_next_replan_…`（試験が自分で bundle を作る）と `goal_loop_eval_wake_` の 2 件。
4. 本物の bundle で strategy_pivot の module 全体: control-ts の `buildBundle` で `$TMPDIR/bundle` を作り、
   `CELERIS_SCRIPT_BUNDLE_DIR="$TMPDIR/bundle" CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p task-dispatch -E 'test(/goal_loop_impl_e2e::strategy_pivot::/)'`:
   exit 0、`5 tests run: 5 passed`（`strategy_next_replan_…`、`goal_loop_strategy_root_pivot_review_failed_v1_root_then_v2_root_runs_the_other_candidate`、
   `goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate`、`goal_loop_eval_wake_` の 2 件）。`REQUIRE_BUNDLE=1` なので skip は失敗になる。
5. `cargo fmt --all -- --check`: exit 0。
6. `cargo clippy --workspace -- -D warnings`: exit 0。
7. `bash scripts/dev/test-affected.sh`: exit 0（941 秒）。crates celeris・celeris-campaign・celeris-script・celerisctl・llm-proxy・task-dispatch で
   `4203 tests run: 4203 passed (16 slow), 11 skipped`、`script bundle SKIP: 0 件`。control-ts の typecheck・test も pass。repo-health は `verdict=pass`
   （`worsened=1` は `dup.contract` の Python の `UsageError` の重複で、この WU が変えていない file）。
8. 範囲の確認 `sh "$CELERIS_WU_SCOPE_PATHS"`: 変えた path は `control-ts/src/domains/` の 2 件、`crates/task-dispatch/src/dispatcher/tests/` の 1 件、この記録だけ。

直す前の失敗（repro-ctl の記録の 3）: 同じ試験が exit 100 で落ちた（question・CoS 入力・note のどれにも「回答を待たず」と `strategy-approve-v2` が無い）。

## commit
- `pivot-fix3 fix-ctl: 規則 9b の依頼の文と wait の note に『回答を待たず』と strategy-approve-v<n> を書く`
- `pivot-fix3 fix-ctl: 記録 fix-ctl.md`

## ADR の例文との違い（3 点。closeout への申し送り）
ADR の付記 pivot-fix3 D1 は文の例を書いている。この WU の範囲 check は ADR を許さないので、ADR は直していない。
1. note: ADR は「受信箱の root の失敗の件の回答は待たない」。repro-ctl の試験と計画の objective は「回答を待たず」を求めるので、「回答を待たずに次の版を待つ」と書いた。
2. note: ADR は決定の key を「戦略 <sid> の v<ver> より新しい版を人が決定 strategy-approve-v<n> で承認し」の位置に置く。戦略の id が長いと 256 字で切られうるので、
   「人が決定 strategy-approve-v<n> で戦略 <sid> の v<ver> より新しい版を承認し」と id の前に置いた。
3. question: ADR は「案件の "project_id"」。snapshot の案件 id を入れて `"project_id":"<案件 id>"` と書いた。末尾は objective の
   「root は承認済みの次の版で controller が起票し直す」にした（ADR は「root の続きは承認済みの版で controller が起票する」）。

## 未解決事項
- 無し（この WU の範囲では）。

## 提案
- closeout か integrate-fix で、ADR D1 の例文と試験の接頭辞の表（`strategy_next_replan_` の行の「回答は待たない」）を上の 3 点に合わせる。
- 計画の check の filter `goal_loop_impl_e2e_strategy_pivot` は試験の名前に一致しない（module の path は `goal_loop_impl_e2e::strategy_pivot`）。
  `goal_loop_eval_wake` も env の bundle が無いと skip で通る。`Pilot` を使う試験の check は `goal_loop_impl_e2e::strategy_pivot::` で絞り、
  bundle を作って `CELERIS_SCRIPT_REQUIRE_BUNDLE=1` を渡す形にすると、skip を合格と読まない。
