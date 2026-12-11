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
2026-12-11 22:31Z〜22:45Z に、commit「pivot-fix4 reclose: 記録 pivot-fix4.md に leaf の返し・前置き・skill 版 12・ADR の付記の直しを足し、runbook の確認 4 の skill の行を
版 12 の文で確かめる形にする」の HEAD で流した。その後の commit「pivot-fix4 reclose: 記録に提出時の HEAD の検査と stub の手順の結果を書く」は pivot-fix4.md とこの記録だけを
変えた。その commit の後の `sh scripts/dev/progress-index.sh --check` は exit 1 だった（記録に書いた stub の試行の id `<16 桁の 16 進>` を commit の hash と
読み、「commit として解決できない」）。試行の id を「C11 new seed 1」に替える commit「pivot-fix4 reclose: 記録から commit の hash に見える試行の id を消す（progress-index --check）」の後に、
文書の検査・fmt・test-affected を流し直した（下の結果と同じ。progress-index も exit 0）。
- `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/reclose-stub"` → **exit 0**（22:31:43Z〜22:35:18Z、215 秒）。
  - `test-strategy-pivot-stub: launcher exit=0 wall=215s`、試行（C11 new seed 1）は `end=achieved`・phase `achieved`・root `failed`,`done`・wall 131 秒・goal_grader の o1 `reached`。
  - op `stub_v2_type_rejected`（87.3 秒）: shape `rejected_by_string`、version 2、key `strategy:c11-pilot:v2`、返しの 1 行は `RETURNED_PREFIX` と
    `strategy_invalid candidates[0].rejected_by: 欄の型・語彙が違う: invalid type: string …`、`rejected_decisions` `[]`。op `rejected_unanswered` は 0 行。
  - op `stub_v2_check`: 検査 exit 1（path `candidates[0].rejected_by`）→ exit 0（違反なし）、同じ version 2・同じ key、sha256 は書き直した別の値。
  - op `strategy_v2`: 代役（`human:pilot`）が approve、sha256 は書き直した版、selected `raise-write-size` → `defer-dir-fsync`。
  - op `stub_cos_v2_task`: status done、run は worker 3・reviewer 1、決定 `strategy-approve-v2` answered、判定 3 件が合格（criterion 2 は `strategy_critic: ok (1 subject(s))`）。
  - rules は `pc/outcome-open`・`pc/review-failed/strategy-replan`・`pc/checkpoint/evaluate`・`pc/checkpoint/act`・`pc/review-failed/strategy-next`・`pc/reach-record`・
    `pc/resume/question`・`pc/achieved`。代役は answered 1・unanswered 0。
  - op `pause_after_end` status 200（project_status `paused`）、op `drain` waited 2.0 秒・timed_out `[]`、op `runs_after_end` は task_runs `[]`（13 本のうち 0）・chat_runs `[]`（10 本のうち 0）。
  - `grade/pilot-gate.json` の gaps は `usd_missing` 0・`run_usage_null` 0・`cos_usage_null` 0・`cos_drain_timeout` 0・`cache_missing` 0、verdict は今までどおり unknown・g7 pending
    （stub は USD を出さない）。`pilot-budget.json` の `stopped_by` null。
  - stub の文書 task は atomic で、leaf（WU）の返しの経路はこの手順では通らない（leaf は下の Rust の試験 `strategy_rewrite_approve_leaf_` が確かめる）。stub の結果は
    simulated で、実 LLM の有効性に数えない。
- `bash scripts/dev/test-affected.sh` → **exit 0**（164 秒）。「試験対象の変更なし（docs のみ等）」。repo health `verdict=pass`・`fail_grade=0`・`new=0`・`worsened=3`・`existing=706`、
  health の道具の試験 `Ran 126 tests`・OK、`repo_health_gate: all checks passed`。
- `cargo nextest run -p task-core -p task-ops -p task-dispatch -p task-api -p task-worker -p celerisctl -E 'test(/strategy_rewrite_/)'` → **exit 0**（104 秒）、
  `Summary [2.228s] 25 tests run: 25 passed, 6938 skipped`。`strategy_rewrite_approve_leaf_returned_request_retries_the_unit_then_valid_v2_holds_it`・
  `strategy_rewrite_approve_leaf_settlement_replaces_only_the_completion`・`strategy_rewrite_prompt_decision_section_tells_how_returned_approval_requests_work`・
  `strategy_rewrite_skill_returned_known_by_check` を含む（`--status-level pass` で 25 件の名を確かめた）。
- `cd scripts/dev/long-horizon-pilot && python3 -m unittest -k strategy_rewrite test_driver_usage test_stub_cos` → **exit 0**、`Ran 19 tests`・OK。
- `cargo clippy --workspace -- -D warnings` → **exit 0**（57 秒）。`cargo fmt --all -- --check` → **exit 0**。
- `sh scripts/dev/check-doc-links.sh` → `check-doc-links: ok`、`sh scripts/dev/check-adr-numbers.sh` → `ok (496 files)`、`sh scripts/dev/progress-index.sh --check` → `ok`、
  `sh scripts/dev/check-doc-layout.sh scripts/dev/docs-layout.tsv` → `ok`、`python3 scripts/dev/check-human-text.py` → `0 findings`。5 つとも **exit 0**。
- runbook の確認 4 の 18 行（repo を手元、branch 名を `HEAD` に替えて）→ 18 行とも `ok`（18 行目は `ok: pivot-fix4 skill`）。
- 禁止の path（`tests/fixtures/long-horizon`・`pilot_gate.py`・`scripts/dev/goal-loop-eval`・`approval-item5.json`）: task の最初の commit「pivot-fix4 adr: raw の事実の記録 adr.md と
  ADR の付記 2026-12-11（pivot-fix4）D1〜D6」の親と HEAD の `git diff --name-only` → 0 行。task 全体で変えた file は 71。driver の `collect_usage`・`serve_strategy_v2`・
  `note_rejected`・`serve_no_progress`・`serve_reach_records` は同じ 2 つの版で ast が一致。
- 範囲 `sh "$CELERIS_WU_SCOPE_PATHS"` → `pivot-fix4.md`・`pivot-fix4/reclose.md`・`runbook.md` の 3 つだけ。
- `pivot-fix4/fix-skill2.md` に「計画の check が通らない」という文は無い（`grep -n '通らない'` が 0 行）。記録は既に「計画 v4 が check に `--status-level pass` を渡す形に直し、
  直した check が exit 0」と書いているので直していない。

## commit
- pivot-fix4 reclose: 記録 pivot-fix4.md に leaf の返し・前置き・skill 版 12・ADR の付記の直しを足し、runbook の確認 4 の skill の行を版 12 の文で確かめる形にする
- pivot-fix4 reclose: 記録に提出時の HEAD の検査と stub の手順の結果を書く
- pivot-fix4 reclose: 記録から commit の hash に見える試行の id を消す（progress-index --check）

## 未解決事項
- [pivot-fix4.md](../pivot-fix4.md) の『未解決事項』のとおり。

## 提案
- [pivot-fix4.md](../pivot-fix4.md) の『提案』のとおり。
