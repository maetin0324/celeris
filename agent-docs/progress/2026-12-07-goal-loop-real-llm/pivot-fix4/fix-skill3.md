---
title: fix-skill3 — CoS の skill を版 13 にし、返した承認の要求の上限と戻り方を D8（task の max_retries、使い切れば人に質問）に揃える
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# fix-skill3（WU、pivot-fix4）

結論: skill `cos-operator` の `strategy-review.md` の 4 か所（手順 1 の「返された要求」、「案件の controller から戦略の次の版の依頼」の節の手順 2 と手順 5、
「拒否の code ごとの次の手」の表の前の段落）を、ADR [2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-11（pivot-fix4）D8 に揃え、`metadata.version` を 12 から 13 に上げた。4 か所とも、返した atomic の task は task の retry で次の run に戻り、
返した run は task の `max_retries` で数えられ、使い切ると人への質問（`WorkerQuestion`）で止まる（木の節点か否かに依らない）と書いた。WU の leaf は
WU の retry で戻り、WU の `retries` を task の `max_retries` で数える（D7）。「atomic は ready」「atomic の task は ready」「木の run の上限」の文は消した。
試験 `strategy_rewrite_skill_returned_known_by_check` に足した assert は直す前の skill で落ち、直した後に通る。Rust の本体と ADR は変えていない。LLM 0、本番に触れていない。

## 実装前 brief

1. 根本原因: skill 版 12（leaf fix-skill2）は、付記 D4 の当時の文（atomic の返しは `Continue{advance}` で `ready`、上限は木の run の上限）に従って、
   返した atomic の task を「ready」と書き、書き直しの回数の上限を「atomic は木の run の上限」と書いた。final review の設計の判定が、木の節点でない
   atomic の task には木の上限が掛からず、返しが際限なく続くことを指摘し、leaf adr-atomic が D8（返しを `run_settlement::task_run` で task の
   `max_retries` で数え、使い切れば `WorkerQuestion` で人に聞く）を足した。skill の 4 か所は D8 と食い違い、CoS は上限と止まり方（人への質問）を読み違える。
   design review の指摘は `removal_missing`（旧い説明が残る）。
2. 責務 owner: CoS の手順の正本 `config/skills/cos-operator/strategy-review.md` と `SKILL.md`・`SOURCE.md`（版の規則）。
3. 既存の再利用先: 試験 `crates/task-api/tests/strategy_next.rs` の `strategy_rewrite_skill_returned_known_by_check` と `skill_text()`・`section()`。
   付記 D7・D8 の文、記録 [fix-leaf.md](fix-leaf.md) の WU の使い切りの扱い。
4. 選択肢: (a) 4 か所から「ready」「木の run の上限」を消すだけ — 上限と止まり方が書かれず、書き手と CoS が回数の上限を知らない。採らない。
   (b) 4 か所それぞれに、atomic（task の retry・task の `max_retries`・使い切ると人への質問）と leaf（WU の retry・WU の `retries` を task の `max_retries` で数える）
   を書く。手順 1 は文書 task の objective の正本で、手順 2 はそれを写し、手順 5 と表の前の段落は CoS が読む場面ごとの説明なので、どの節だけを読んでも
   同じ上限が分かる (b) を採った。
5. 新しい状態・分岐・fallback・port: 無し（文書と試験だけ）。
6. 撤去対象: 4 か所の「atomic は ready」「atomic の task は ready」と、手順 1 の「書き直しの回数は既存の上限（atomic は木の run の上限、leaf は task の
   `max_retries`）で止まる」の文。旧い経路・config 欄は無い。
7. 不変条件: 手順の節・次の版の依頼の節・表の前の段落が「返されたかは `celerisctl strategy check` の exit 1 で知る」「done にならず」「WU の retry」に加えて
   「max_retries」「人への質問」を含み、skill の全文に「木の run の上限」「atomic は ready」「atomic の task は ready」が無い
   （`strategy_rewrite_skill_returned_known_by_check`）。既存の `strategy_rewrite_skill_` 2 件・`strategy_next_skill_` 2 件も通る。

## 変えたこと

- `config/skills/cos-operator/strategy-review.md`
  - 手順 1 の「返された要求」: atomic の task は task の retry で戻り、返した run は task の `max_retries` で数えられ、使い切ると人への質問（`WorkerQuestion`）で
    止まる（木の節点か否かに依らない）。WU の leaf は WU の retry で戻り、WU の `retries` を task の `max_retries` で数え、使い切ると WU は `failed` になって
    既存の WU の失敗の扱い（自動 replan か人への確認。integration repair の WU は打ち切り）に乗る（D7 と fix-leaf.md の記録のとおり）。
    「書き直しの回数は既存の上限（atomic は木の run の上限、…）」の文を消した。
  - 「案件の controller から戦略の次の版の依頼」の節: 冒頭の正本の参照を D1〜D4・D7・D8 にした。手順 2 の objective へ写す 3 行の 3 行目と、手順 5 を同じ内容にした
    （手順 5 の参照も D4・D7・D8）。
  - 「拒否の code ごとの次の手」の表の前の段落: 同じ内容にした。
- `config/skills/cos-operator/SKILL.md`: `metadata.version` を 13 にした。表の strategy-review.md の行は意味が変わらないので直していない。
- `config/skills/cos-operator/SOURCE.md`: 2026-12-12（version 13、付記 pivot-fix4 D8）の 1 行を足した（直した節、operations.md の登録表は変えていない、
  本番 KB への取り込みは昇格の `promote.sh` が写す〈昇格は人〉）。版 12 の行は履歴なので書き換えていない。
- `crates/task-api/tests/strategy_next.rs` の `strategy_rewrite_skill_returned_known_by_check`: doc の「atomic は ready」を D8 に直し、既存の試験で検出できない理由
  （返しの上限と止まり方を見ない）を足した。assert に、3 つの節（手順・次の版の依頼・表の前の段落）がそれぞれ「max_retries」と「人への質問」を含むこと、
  skill の全文に「木の run の上限」「atomic は ready」「atomic の task は ready」が無いことを足した。「WU の retry」「done にならず」と知り方の assert は残した。
- 変えていないもの: Rust・TS の本体、ADR、`operations.md` の登録表、runbook（reclose2 の範囲）、C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・
  goal-loop-eval・評価器の prompt・rubric・`approval-item5.json`。

objective との違い: objective は leaf を「WU の `max_retries` で数える」と書くが、D7 と code（`execution_scheduler::failed(wu, units, true, max_retries)`。
`dispatcher/worker_finish.rs` が `run_settlement::return_to_writer` に task の `budget.max_retries` を渡す）は、WU の `retries` を task の `max_retries` で数える。WU に独自の
`max_retries` の欄は無いので、ADR と code のとおり「WU の `retries` を task の `max_retries` で数える」と書いた。

## 証拠（基準は `$CELERIS_WU_BASE`）

- 直す前（試験の assert だけを足した状態の skill 版 12）: `cargo nextest run -p task-api --test strategy_next --status-level pass -E 'test(strategy_rewrite_skill_) | test(strategy_next_skill_)'`
  → exit 100。5 tests run: 4 passed, 1 failed。落ちたのは `strategy_rewrite_skill_returned_known_by_check`
  （`panicked at crates/task-api/tests/strategy_next.rs:640:13: 『手順』に『人への質問』が無い`）。
- 直した後: `cargo nextest run -p task-api --test strategy_next --status-level pass` → exit 0、12 tests run: 12 passed
  （`strategy_rewrite_skill_returned_known_by_check`、`strategy_rewrite_skill_` 2 件、`strategy_next_skill_` 2 件を含む）。
- runbook『pivot の再試行』の確認 4 の 18 行目（`grep -q '返されたかは' … strategy-review.md`）は直した後も当たる（`grep -c` で 4 行）。

### 提出時の HEAD の検査

commit「pivot-fix4 fix-skill3: skill cos-operator を版 13 にし、返した承認の要求の戻り方と上限を付記 D8（…）に揃え、試験に D8 の assert を足す」の上で実行した
（この記録の結果の追記の commit は文書だけ）。

- `bash scripts/dev/test-affected.sh` → exit 0。対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker と web の
  typecheck+unit。nextest `6533 tests run: 6533 passed (13 slow), 33 skipped`（613.954 秒）、doc test pass、script bundle SKIP 0 件、
  web vitest `Test Files 108 passed (108)`・`Tests 777 passed (777)`、`node --test` `tests 110 / pass 110 / fail 0`。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/check-doc-links.sh` → exit 0（`check-doc-links: ok`）。`sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 変えた path は `config/skills/cos-operator/{SKILL.md,SOURCE.md,strategy-review.md}`・`crates/task-api/tests/strategy_next.rs`・
  この記録だけ。

## 未解決事項

- runbook（`agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md`）の 237・274・279 行付近は skill を「版 12」と書く。runbook の更新は leaf reclose2 の範囲で、
  この WU では変えていない。確認 4 の 18 行目は版の番号でなく「返されたかは」で確かめるので、版 13 でも当たる。
- D8 の code（`settle_task_run_decisions`）は leaf fix-atomic が入れる。この WU の時点の base には入っていない（skill は ADR の D8 に合わせた）。

## 提案

- 無し。
