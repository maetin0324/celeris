---
title: reclose — 記録 pivot-fix4.md に leaf の返し・前置き・skill 版 12・ADR の付記の直しを足し、提出時の HEAD で検査と stub の手順を流し直す
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# reclose（WU、pivot-fix4）

結論: task の記録 [pivot-fix4.md](../pivot-fix4.md) に段 leafret の 4 つの leaf（fix-leaf・fix-prompt・fix-skill2・adr-note）を足し、未解決事項と提案から
「付記 D4 の前置きの節が未実装」「実装するか付記から外すかを次の計画で決める」を消して、前置きの節を作らず書き手は返されたかを
`celerisctl strategy check` の exit 1 で知ると決めたこと（付記 D4・D7）に置き換えた。[runbook.md](../runbook.md) の『pivot の再試行』は、確認 4 の 18 行目
（skill の版の番号 `version: "11"`）が skill 版 12 で当たらなくなったので、版 12 の文で確かめる形にした。止める条件は変えていない。
code・skill・試験・script は変えていない。実 LLM の run は起こしていない。本番に触れていない。基準は `$CELERIS_WU_BASE`。

## 変えたもの
- `agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix4.md`:
  - 結論: leaf の返し（WU の retry、付記 D7）、返されたかの知り方（check の exit 1、付記 D4）、前置きの節、skill 版 12、final review の設計の判定と段 leafret の 1 項。
  - 直した owner: 付記を D1〜D7 にし、ADR 2026-11-21・2026-11-18 の付記への link、fix-leaf（D7）・fix-prompt（前置き）・fix-skill2（版 12）・adr-note（例外の付記と D3）の 4 行。
  - 再現の試験と直す前後の結果: `strategy_rewrite_approve_leaf_`・`strategy_rewrite_prompt_`・`strategy_rewrite_skill_returned_known_by_check` の行と、直す前の失敗の出典
    （各 leaf の記録）。決着の試験 `strategy_rewrite_approve_leaf_settlement_replaces_only_the_completion` は「直しと一緒に足した試験」の行に足した。
  - 変更: 4 つの leaf と reclose の commit の件名、段 close・leafret の統合の commit。
  - runbook の節: reclose の確認 4 の直しと、止める条件を変えない理由。
  - 未解決事項・提案: 上の置き換え。付記 D3 の 2 点は adr-note が足したので未解決から外し、D5 の 2 点と D3 の読み手の列挙（adr-note の提案）を残した。
    leaf の書き直しの回数は WU の `max_retries` で止まる（fix-leaf の未解決事項）を足した。
  - 本番への移行: leaf の返しと前置きの文が release の binary に入ること、skill 版 12 は昇格の `promote.sh` が KB に写すこと、config・DB の書き換えが無いこと、
    昇格は人が行うこと。確認の command の skill の版を 12 にし、release の元の commit が段 leafret を含むことを確かめる 2 行を足した。
  - 実行したコマンドと結果: この unit の提出時の HEAD の結果に替えた。
- `agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md`『pivot の再試行』:
  - 確認 4 の 18 行目を `grep -q 'version: "11"' … SKILL.md` から `grep -q '返されたかは' … strategy-review.md` に替え、説明に 18 行目の 1 文を足した。
  - 確認 1 の 05:37Z の (a) と確認 4 の説明の「skill 版 11」を「版 12」にした（(a) に「返された要求は `celerisctl strategy check` の exit 1 で知る」を足した）。
- この記録（新規）。

## runbook を直した理由と、止める条件を変えない理由
- objective は「D7 で止める条件が変わらなければ触らない（変えるなら理由を書く）」。止める条件は変えていない。
- 直した理由: skill 版 12（leaf fix-skill2）で `SKILL.md` の版の行は `version: "12"` になり、確認 4 の 18 行目は何も出さなくなった。確認 4 は「18 行とも `ok`」で、
  「無ければ流さない」ので、運用者は pivot の再試行を始められない。11 行目（pivot-fix3 の skill）と同じく、版の番号でなく版 12 で足した文で確かめる形にした。
  - 提出時の HEAD で `git grep -q 'version: "11"' HEAD -- config/skills/cos-operator/SKILL.md` → exit 1（古い 18 行目は当たらない）。
  - 新しい 18 行目は版 11 の commit（`integrate wu/closeout (phase close)`）の `strategy-review.md` では exit 1、提出時の HEAD では exit 0（版 12 を見分ける）。
- 止める条件（op `rejected_unanswered` で Ctrl-C）を変えない理由: D7 は leaf の run が返した要求を WU の retry にするだけで、`rejected` を作る場面を変えない。
  決定の要求の形・`needed_before`・key の誤りは今どおり `rejected`（`needed_before: self`）、文書の検査で落ちた要求は atomic でも leaf でも `rejected` を作らない。
  runbook の 236 行付近の「同じ task の次の run に返り」は leaf（同じ WU の次の run）にも当たるので直していない。

## 提出時の検査
（下の節を提出時の HEAD の結果で埋める）

## 未解決事項
- [pivot-fix4.md](../pivot-fix4.md) の『未解決事項』のとおり。

## 提案
- [pivot-fix4.md](../pivot-fix4.md) の『提案』のとおり。
