---
title: fix-skill2 — CoS の skill を版 12 にし、返った承認の要求の知り方と idempotency の衝突の説明を code に揃える
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# fix-skill2（WU、pivot-fix4）

結論: skill `cos-operator` の `strategy-review.md` を ADR [2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-11（pivot-fix4）D4・D7 に合わせ、`metadata.version` を 11 から 12 に上げた。返された承認の要求は「返されたかは `celerisctl strategy check` の
exit 1 で知る」と書き、返った要求は決定にならず、書き手の task は done にならずに次の run に戻る（atomic は ready、leaf は WU の retry）と書いた。
表の `strategy_idempotency_conflict` の行は、key を占めるものを code のとおり「同じ版の承認の要求の決定（開いた・答えたを問わない）」に直した。
足した試験 `strategy_rewrite_skill_returned_known_by_check` は直す前の skill で落ち、直した後に通る。code（Rust の本体・TS）は変えていない。LLM 0、本番に触れていない。

## 実装前 brief

1. 根本原因: skill 版 11（leaf fix-skill）は、付記 D4 の旧い文（返した理由を次の run の前置きに載せる）に従って、書き手が前の run の理由を前置きで読むと
   書いた。leaf fix-leaf が D4 からその文を消し、D7（leaf は WU の retry）を足したので、skill の 4 か所（手順 1 の書き直し、次の版の依頼の節の手順 2・5、
   表の前の段落）が実装と食い違った。書き手は届かない理由を待つことになる。表の `strategy_idempotency_conflict` の行は key を占めるものを
   「人が承認した同じ版」と書いたが、code（`crates/task-ops/src/project_snapshot/strategy_approval.rs` の `key_sha256s`）は、同じ案件・同じ `strategy_id`・
   同じ版の承認の要求の決定（`strategy::approval_request` に当たる決定。状態を問わない）の sha256 を全部足す。
2. 責務 owner: CoS の手順の正本 `config/skills/cos-operator/strategy-review.md` と `SKILL.md`・`SOURCE.md`。
3. 既存の再利用先: 試験 `crates/task-api/tests/strategy_next.rs` の `skill_text()`・`section()`。付記 D4・D7 の文（`agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md`）。
4. 選択肢: (a) 4 か所の文を消すだけ、(b) 手順 1 に「返された要求」の 1 行を置き、次の版の依頼の節の手順 2 で写す行を 3 行にし、手順 5 と表の前の段落にも
   同じ知り方と戻り方を書く。文書 task の objective の正本は手順 1 で、手順 2 はそれを写す形なので (b) を採った。
5. 新しい状態・分岐・fallback・port: 無し（文書と試験だけ）。
6. 撤去対象: 4 か所の、返した理由が次の run に届くという文。`strategy_idempotency_conflict` の行の「人が承認した同じ版」。旧い経路・config 欄は無い。
7. 不変条件: 手順の節・次の版の依頼の節・表の前の段落が「返されたかは `celerisctl strategy check` の exit 1 で知る」・「done にならず」・「WU の retry」を含み、
   skill の全文に返した理由が次の run に届くという文が無い。衝突の行が「承認の要求の決定」を含み「人が承認した同じ版」を含まない
   （`strategy_rewrite_skill_returned_known_by_check`）。既存の `strategy_rewrite_skill_` 2 件と `strategy_next_skill_` 2 件も通る。

## 変えたこと

- `config/skills/cos-operator/strategy-review.md`
  - 手順 1: 「書き直し」の行を検査の違反だけを読む文にした。「返された要求」の行を足した（文書の検査に落ちた `strategy-approve-v<n>` の要求は決定にならず、
    書き手の task は done にならずに次の run に戻る。atomic の task は ready、WU の leaf は WU の retry。返されたかは `celerisctl strategy check` の exit 1 で知る。
    書き直しの回数は既存の上限で止まる）。
  - 「案件の controller から戦略の次の版の依頼」の節: 冒頭の正本の参照を D1〜D4・D7 にした。手順 2 は手順 1 の 3 行（出す前の検査・書き直し・返された要求）を
    写す形にした。手順 5 は返った要求の戻り方と知り方を書き、参照を D4・D7 にした。
  - 「拒否の code ごとの次の手」の表の前の段落: 書き手の task が done にならずに次の run に戻ることと、知り方（check の exit 1。dispatcher と同じ違反を今の DB と file から出す）を書いた。
  - 表の `strategy_idempotency_conflict` の行: key を占める記録を「同じ task の同じ name の先の成果物か、同じ案件の同じ版の承認の要求の決定（開いた・答えたを問わない）」にした。
- `config/skills/cos-operator/SKILL.md`: `metadata.version` を 12 にした。表の strategy-review.md の行（出す前の検査と同じ版の書き直しを写す）は意味が変わらないので直していない。
- `config/skills/cos-operator/SOURCE.md`: 2026-12-11（version 12）の 1 行を足した。
- `crates/task-api/tests/strategy_next.rs`: 試験 `strategy_rewrite_skill_returned_known_by_check` を足した（守る不変条件と、既存の試験で検出できない理由は試験の doc に書いた:
  既存の `strategy_rewrite_skill_` は書き直しの語だけを見て、返った理由の届き方と key を占める決定の範囲を見ない）。
- 変えていないもの: `operations.md` の登録表、Rust・TS の本体、C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・goal-loop-eval・評価器の prompt・
  rubric・`approval-item5.json`、runbook（closeout・reclose の範囲）。本番 KB への取り込みは昇格の `promote.sh` が写す（昇格は人）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- 直す前（試験だけを足した状態）: `cargo nextest run -p task-api --test strategy_next -E 'test(/strategy_rewrite_skill_|strategy_next_skill_/)'` → exit 100。
  5 件中 4 passed・1 failed。落ちたのは `strategy_rewrite_skill_returned_known_by_check`
  （`panicked at crates/task-api/tests/strategy_next.rs:631:13: 『手順』に『返されたかは `celerisctl strategy check` の exit 1 で知る』が無い`）。
- 直した後: `cargo nextest run -p task-api --test strategy_next` → exit 0、12 tests run: 12 passed（新しい試験、`strategy_rewrite_skill_` 2 件、`strategy_next_skill_` 2 件を含む）。
- WU の check（計画 v4）: 計画 v3 の check は nextest の出力から `PASS.*strategy_rewrite_skill_returned_known_by_check` を grep したが、repo の
  `.config/nextest.toml` の `[profile.default]` が `status-level = "fail"` なので通った試験の `PASS` の行が出ず、成果によらず exit 1 だった
  （出力は `Summary [   0.009s] 5 tests run: 5 passed, 7 skipped` だけ）。この WU は plan_issue で申告し、計画 v4 が check の nextest に
  `--status-level pass` を渡す形に直した（`.config/nextest.toml` は変えていない）。直した check
  `cargo nextest run -p task-api --test strategy_next --status-level pass -E 'test(strategy_rewrite_skill_) | test(strategy_next_skill_)'`（rc 0 と
  `PASS.*strategy_rewrite_skill_returned_known_by_check` の grep）→ exit 0。出力:

  ```
  PASS [   0.009s] (1/5) task-api::strategy_next strategy_rewrite_skill_document_objective_checks_before_submitting
  PASS [   0.009s] (2/5) task-api::strategy_next strategy_next_skill_next_version_section_does_not_wait_for_the_failure_item
  PASS [   0.009s] (3/5) task-api::strategy_next strategy_rewrite_skill_returned_known_by_check
  PASS [   0.010s] (4/5) task-api::strategy_next strategy_next_skill_refusal_table_has_the_two_create_codes
  PASS [   0.011s] (5/5) task-api::strategy_next strategy_rewrite_skill_refusal_rows_follow_the_codes
  Summary [   0.011s] 5 tests run: 5 passed, 7 skipped
  ```

- 提出時の HEAD（計画 v4 の retry、記録だけを変えた commit の上）で実行:
  - `bash scripts/dev/test-affected.sh` → exit 0（壁時計 17 分 5 秒）。対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker と web。
    `repo_health_gate: all checks passed`。nextest `Summary [ 660.512s] 6532 tests run: 6532 passed (14 slow), 33 skipped`。web の tsc -b は通り、
    vitest 108 files・777 tests passed、node --test pass 110・fail 0。script bundle SKIP 0 件。
  - `cargo clippy --workspace -- -D warnings` → exit 0。
  - `cargo fmt --all -- --check` → exit 0。

## 提出前の検査

- `sh scripts/dev/check-doc-links.sh` → `check-doc-links: ok`。
- `sh scripts/dev/progress-index.sh --check` → `progress-index --check: ok`。`sh scripts/dev/check-adr-numbers.sh` → `check-adr-numbers: ok (496 files)`。
- 範囲: `git diff --name-only "$CELERIS_WU_BASE" HEAD` は skill の 3 file・試験 1 file・この記録だけ（`sh "$CELERIS_WU_SCOPE_PATHS"` も同じ）。

## commit

- pivot-fix4 fix-skill2: skill cos-operator を版 12 にし、返った承認の要求は celerisctl strategy check の exit 1 で知ると書き、idempotency の衝突の行を code に揃える

## 未解決事項

- runbook『pivot の再試行』の 236 行付近は返しの文を持つが、この WU の範囲の外（reclose が記録 pivot-fix4.md と合わせて見る）。

## 提案

- 無し。
