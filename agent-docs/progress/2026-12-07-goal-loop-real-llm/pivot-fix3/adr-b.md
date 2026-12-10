---
title: adr-b — leaf adr の記録の取り込みと ADR 付記 pivot-fix3（D1〜D4）の決め直し
tasks: [01M9GYPX19NPZQDVTP1KNT8RF6]
status: done
completed: 2026-12-10
updated: 2026-12-10
---
# adr-b（WU、pivot-fix3）

結論: 止まった leaf adr の記録 [adr.md](adr.md) を取り込み、ADR
[2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の末尾に付記 2026-12-10（pivot-fix3）を書いた。
付記は D1（規則 9b の依頼の文・wait の note・skill に、受信箱の root の失敗の件の回答を待たずに次の版の文書 task を root の子に起票し、人の判断は
決定 `strategy-approve-v<n>` で受けると書く）、D2（案件の thread の CoS の `task.create` を 422 `project_cos_task_needs_project` と
`project_cos_task_unroutable` で書いた run に返す）、D3（unroutable で blocked の task を、どの欄の編集の後でも matching で引き直す）、
D4（stub の示し方と試験の接頭辞 `strategy_next_replan_`・`strategy_next_create_`・`strategy_next_reroute_`・`strategy_next_skill_`）を決める。
code・skill・control-ts・scripts は変えていない。実 LLM は流していない。本番に触れていない。

## したこと
1. `git merge --no-edit celeris-wu/01M9GYPX19NPZQDVTP1KNT8RF6/adr`: exit 0（fast-forward。commit「pivot-fix3 adr: 試行 2 の文書 task が harness doc で振り分け不能になった理由の記録（計画の (b) では直らない）」が HEAD の祖先になった）。
2. adr.md の front matter の status を `blocked` から `done` にし（`completed` を足した）、結論の後に「計画 v2 の D2(ii)・D3 で直す」の段落を 1 つ足した。事実の節は変えていない。
3. ADR に付記 2026-12-10（pivot-fix3）を足した。file:line は基準 `$CELERIS_WU_BASE` の木で `grep -n`・`sed -n` で確かめた
   （`control-ts/src/domains/project_controller.ts:1196`・`:1206`、`config/skills/cos-operator/strategy-review.md:97-122`、
   `crates/task-api/src/handlers/tasks.rs:559-612`、`crates/task-api/src/cos/goal_guard.rs:106-113`・`:280-291`、`crates/task-api/src/cos/operations.rs:785-797`、
   `crates/task-ops/src/matching.rs:67-84`・`:127`、`crates/task-ops/src/edit.rs:302-309`・`:515-559`、
   `crates/task-ops/src/project_snapshot/strategy_approval.rs:93-100`、`scripts/dev/long-horizon-pilot/driver.py:1171`・`:1352`）。

## 決め直しで足した判断（計画の objective に無かったもの）
- D2 は `instructed_by` があっても外れない（`repository_required` と同じ扱い。中継は task の形の欠けも振り分け先の無さも直さない）。action が `task.create` のときだけ当てる。
- D2(i) は body の検査で既存の `repository_required`（repos だけあって案件が無い）より前、D2(ii) は組み立てた task で `repository_required`（`missing_repository_reason`）の後に当てる。
- D2(i) の detail は thread の案件 id を入れて `parent` と `project_id` の両方を求める。理由: `parent` だけの body は (i) に当たらず、親から project_id を継がない
  （`add.rs:864`）ので、その文書 task の `strategy-approve-v<n>` は `strategy_approval_check` の `task.project_id` の違反で決定にならない。
- 422 の後の送り直しは操作の `idempotency_key` を変える（同じ key で別の body は 409 `chat_conflict`）。skill の表に書く（leaf fix-skill）。
- D3 の答えの文は `解決済み（編集した欄: …）`。既存の試験 `a_blocked_unroutable_task_returns_to_ready_when_the_workspace_resolves_it`（assignee のある task。matching は `NotApplicable`）は D3 の後も通る見込み（未実行）。
- D4 の stub の (2) の形は `parent` と `project_id` の両方を足す（`parent` だけだと上の理由で承認の要求が決定にならず、(3) の後の達成まで届かない）。

## 実行した command（提出時の HEAD で実行）
- `sh scripts/dev/progress-index.sh --check`: exit 0（`progress-index --check: ok`）。
- `bash scripts/dev/check-doc-links.sh`: exit 0（`check-doc-links: ok`）。
- `bash scripts/dev/check-adr-numbers.sh`: exit 0（`check-adr-numbers: ok (496 files)`）。
- `python3 scripts/dev/check-human-text.py`: exit 0（0 findings）。
- 範囲の確認 `git diff --name-only "$CELERIS_WU_BASE"` と `sh "$CELERIS_WU_SCOPE_PATHS"`: 変えた path は ADR 1 件と進捗 file 2 件（adr.md・adr-b.md）だけ。
  code・skill・control-ts・scripts の path は 0 件。
- repo の検査（test-affected・clippy・fmt）は流していない（code を変えていない。文書だけ）。

## 未解決事項
- `parent` だけで `project_id` の無い案件の CoS の `task.create` は D2(i) に当たらず作られる。承認の要求の段で止まる形が残る（D1 の依頼の文・skill・(i) の detail が両方を書かせることで防ぐ）。(i) を「project_id が無い」に広げるかは、計画の (i) の定義（parent も project_id も無い）を変えるので、この WU では決めていない。

## 提案
- D2(i) の条件を「`project_id` が無い」に広げる案（`parent` だけの body も 422 にする）。広げると D4 の stub の (2) は今の書き方のまま通る。次の計画の判断に回す。
