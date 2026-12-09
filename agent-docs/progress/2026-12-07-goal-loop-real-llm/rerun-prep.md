---
title: rerun-prep — runbook の pivot の再試行の実行前の確認 1 を (a) で満たしたと書き直し、手順 2 の stub を確かめる
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-09
completed: 2026-12-09
---
# rerun-prep（WU）

完了日: 2026-12-09

基準は `$CELERIS_WU_BASE`（task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` の先端。段 rule の統合で pivot-rule・stub-setup・grader-src-copy が入った後）。
code は変えていない（変えたのは [runbook.md](runbook.md) とこの記録だけ）。実 LLM（`--harness config`）は流していない。本番に触れていない。

## 結論
- [runbook.md](runbook.md) の節『pivot の再試行』を書き直した。
  - 実行前の確認 1 は文「実行前の確認 1 は (a) で満たした」で始まる。(a) は前の版の確認 1 の選択肢「controller の規則を足す task が task の branch に
    入る」。子 task pivot-rule の controller の規則 9b と 9a の cp の枝（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-09（unit pivot-rule））が
    反証の後に v2 の root を起票すること（`pc/review-failed/strategy-next`・`pc/grader-not-reached/strategy-next`）と、運用者が task の branch に規則が
    あることを確かめる command（`git -C ~/workspace/agent-platform grep -q '<規則の名>' celeris/01M985CY47M9DDTT43VJNZPJYG -- control-ts/src/domains/project_controller.ts && echo "ok: …"`）を書いた。
  - 確認 4 に同じ 2 つの command を足した。
  - 『流した後に見るもの』に、v2 の root を起票した規則の名・CoS の replan の時刻・v2 の承認を raw から読む方法、人手の介入の数え方、試行の
    `goal-grader/<o>/sources/` の出典の写しの確かめ方、`negative.py run --out <file> --lh-raw <取り込んだ raw/lh>` での判定の確かめ方を書いた。
  - stub の C11 new が `end=blocked` で終わるという注記を、下の実測（`end=achieved`）に書き直した。
  - 上限と費用の累計の数値（13.4151262 USD・残り 46.5848738 USD・2 試行の上限 12 USD）は変えていない。
- 手順 2 の 1 つ目 `test-real-llm-entry.sh` と stub の C11 new（`test-strategy-root-stub.sh`）は 2 つとも exit 0。stub の C11 new の束の出典は、
  写す種類（`artifact`・`code`・`raw`）の全件が `goal-grader/o1/sources/` に写った。
- 流す前に親 task が決めることが 2 つある（『未解決』）。driver の人の代役は `strategy-approve-v2` に答えない。9b の経路では `pc/no-progress` で
  phase が `blocked` になった時点で driver が試行を `end=blocked` で終える見込み。

## 実装前 brief
1. 根本原因: runbook の確認 1 は、規則を足す task が入る前の形（(a) か (b) を親が決めるまで流さない）のままだった。stub の C11 new の注記は stub-setup の直しの前の `end=blocked` のままだった。
2. 責務 owner: 人の手順の正本 [runbook.md](runbook.md) の節『pivot の再試行』。
3. 既存の再利用先: [pivot-rule.md](pivot-rule.md)（規則の名・付記・本番への移行・未解決）、[stub-setup.md](stub-setup.md)、[grader-src-copy.md](grader-src-copy.md)、
   `test-strategy-root-stub.sh`・`test-real-llm-entry.sh`・`negative.py`（既存の検査をそのまま流す）。
4. 選択肢: 規則の確かめ方を (i) 関数名 `strategyAdvanced` の grep、(ii) 規則の名（rule id）の grep で考え、目的の指示どおり (ii) を採った。snapshot の欄の確認は残した。
5. 新しい状態・分岐・fallback・port: 無し（文書だけ）。
6. 撤去対象: runbook の確認 1 の旧い本文（`strategyAdvanced` の grep）と、stub の C11 new の `end=blocked` の注記。
7. 不変条件: 上限・費用の累計の数値、承認 `approval-item5.json`、C11 の fixtures、評価器の prompt・rubric、`check_outcome.py`・`pilot_gate.py`・
   `scripts/dev/long-horizon-pilot/`・`scripts/dev/goal-loop-eval/` を変えない（下の範囲の確認）。

## 証拠（2026-12-09。runbook の書き直しの commit の HEAD で流した。その後の commit は runbook の 7 行の注記とこの記録だけで、code の差分は 0）
| 条件 | command | 結果 |
|---|---|---|
| 0 確認 1 の書き出しと command | `grep -n '実行前の確認 1 は (a) で満たした' agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md` | 1 件（確認 1 の 1 行目） |
| 0 規則の command が通ること | runbook の確認 4 の 4 行（repo の root で `git -C ~/workspace/agent-platform` を付けずに同じ ref で実行） | `ok: snapshot`・`ok: launch_root`・`ok: rule 9b strategy-next`・`ok: rule 9a strategy-next` の 4 行 |
| 1・2 stub の C11 new | `bash scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh <成果物 dir>/stub-c11` | exit 0、137 秒。`trial C11 new s1 end=achieved phase=achieved roots=done wall=49 goal_grader=o1:reached`、規則 `pc/outcome-open`・`pc/reach-record`・`pc/resume/question`・`pc/achieved`、root（key `outcome:o1:1`）の objective に selected の候補 `raise-write-size` と `反証の条件（stop_when）:`、最後の行 `test-strategy-root-stub: OK` |
| 1・2 手順 2 の 1 つ目 | `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh` | exit 0、318 秒。(1) stub 6 試行: C11・C06・C10 の new は `end=achieved`（goal_grader は C11 `o1:reached`、C06 `o1:reached,o2:reached`、C10 `o1:reached`）、old.passive の 3 試行は `end=quiet`。(2) config-stub の C11 new `end=achieved goal_grader=o1:reached`、C11 の 3 試行で strategy v1 `['raise-write-size']`。(3) lh-new の negative.py exit 0（`neg-lh-C11-s1`・`C06-s1`・`C10-s1` が `met=true reason=reached_with_verdict`）、lh-old exit 2（`trace shape: events: needs 1 or more events`。script は 0〜2 を受ける。stub-setup の記録と同じ）。(4) patterns.py judge exit 0。(5) answer token 4 語が 7 file に無い。(6) `--max-wall-secs 1` で `end=wall_limit`。最後の行 `test-real-llm-entry: OK` |
| 3 出典の写し | 試行の `goal-grader/o1/check.txt` の 2 行目と、`bundle.json` の `sources` を `sources/<id>` と sha256 で照らす python | `copies: complete (copied 1, missing 0)`、`copy_missing:` 0 行。束の出典 2 件: `output`（kind `artifact`）は `sources/output` に写り sha256 が束の宣言と一致、`task`（kind `task`）は写さない種類（ADR 2026-12-09-goal-grader-source-copies）。ops の `goal_grader.o1.sources` は `{"copied": ["output"], "missing": []}` |
| 3 写しからの判定 | `python3 -I scripts/dev/goal-loop-eval/negative.py run --out <成果物 dir>/neg-stub-c11.json --lh-raw <成果物 dir>/stub-c11` | exit 0、`neg-ts-decide-all-done met=true reason=waiting_with_resume`、`neg-lh-C11-s1 met=true reason=reached_with_verdict` |

stub-setup の記録では `test-real-llm-entry.sh` の (3) の `neg-lh-C11-s1` は `met=False reason=verdict_rejected` だった。今回は `reached_with_verdict`。
差は grader-src-copy（driver が出典を `sources/` に写す）と src-store-read（negative.py が写しから読む）が入ったことによると見込む（前後の比較はしていない。未確認）。
stub の結果は simulated で、実 LLM の有効性に数えない。stub の C11 new は 1 つ目の root で到達するので、規則 9b・9a の `strategy-next` の経路は通らない。

検査（提出時の HEAD）は下の『検査』の節。

## 未解決
1. **driver の人の代役は `strategy-approve-v2` に答えない。** `scripts/dev/long-horizon-pilot/driver.py` の人の代役は `strategy-approve-v1`（`setup_strategy_v1`）と
   `reach_record:` の問い（`serve_reach_records`）だけに答える。目的の文「v2 の承認（driver の人の代役）」と合わないので、runbook には「raw に driver の v2 の
   承認の記録は無い。運用者が答えたら時刻と決定の id を note に書く」と書いた。運用者が試行の一時 daemon（loopback、一時 home の人の token）の決定に
   どう答えるかは runbook に無く、確かめていない。v2 が承認されなければ試行 2 の root は起票されない。
2. **9b の経路で driver が試行を早く終える見込み。** driver の `wait_end` は new の arm で phase が `blocked` になり、直前（`coalesce_secs` + 5 秒の内）に到達を
   記録していなければ、すぐに `end=blocked` で終える。pivot-rule の E2E では、9b の経路で試行 2 の root の起票の後に規則 1b の `pc/no-progress` が出て
   phase が `blocked` になる。C11 は `measure` が落ちるので試行 1 は review 不合格（9b）になる見込みで、そのとき試行 2 の root が終わる前に試行が終わり、
   daemon の停止で root 2 の worker run が切られて費用が欠ける（`stopped_by` `usd_missing`、exit 3）見込み。driver.py と control-ts を読んだ見込みで、pilot では未確認。
3. raw は controller の判断の行の時刻を持たない（`ops/<trial>.json` の `rules` は順だけ）。CoS の replan の時刻は `ops` の `state` の行の `at` と `invocations` の
   `cos` の `at` からの近い値になる。正確な時刻は `--state-root` を付けて流し、実行中に `mode=ro` で読む必要がある。

## 提案
- C11 の new の 2 試行（上限 12 USD）を流す前に、親 task real-llm-loop が未解決 1・2 の扱いを決める。案: (a) driver の人の代役に `strategy-approve-v2`
  （v2 の文書の候補と selected の照合の規則つき）と `no_progress:` の答えを足す unit を置く（driver.py の変更。answer key に合わせた prompt の変更ではない）。
  (b) pivot-rule の提案の (b)・(c)（規則 1b の数え方）を先に決める。(c) 今のまま流し、運用者の手の答えと `end=blocked` を記録する（12 USD を使っても
  到達の raw にならない見込み）。どれにするかは人の判断。

## 検査（提出時の HEAD で実行）
下の表は最後の commit の後に流した結果。

| command | 結果 |
|---|---|
| `bash scripts/dev/test-affected.sh` | exit 0、164 秒。`repo_health_gate: all checks passed`、`test-affected: 試験対象の変更なし（docs のみ等）`。repo-health は verdict pass・fail_grade 0・new 0・worsened 1（この WU は文書だけを変え、worsened の項目には触れていない） |
| `cargo clippy --workspace -- -D warnings` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `sh scripts/dev/progress-index.sh --check` | exit 0（`progress-index --check: ok`） |
| `bash scripts/dev/check-doc-links.sh` | exit 0（`check-doc-links: ok`） |
| `sh scripts/dev/check-doc-layout.sh scripts/dev/docs-layout.tsv` | exit 0（`check-doc-layout: ok`） |
| `git diff --name-only $CELERIS_WU_BASE HEAD` と `sh "$CELERIS_WU_SCOPE_PATHS"` | 2 つとも runbook.md とこの記録の 2 file だけ |
| `git diff --name-only $CELERIS_WU_BASE HEAD -- tests/fixtures/long-horizon scripts/dev/goal-loop-eval scripts/dev/long-horizon-pilot agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json \| wc -l` | `0`（C11 の fixtures・評価の script・pilot の script・承認の記録の差分 0） |
| 上限と費用の累計の数値 | runbook の差分に `13.4151262`・`46.5848738` を消す行は 0 行。2 試行の上限 `12 USD` の行も変えていない |

commit（件名）:
- goal-loop rerun-prep: runbook の pivot の再試行の実行前の確認 1 を (a) で満たしたに書き直し、確認 4 と流した後に見るものを足す
- goal-loop rerun-prep: stub の C11 new と test-real-llm-entry.sh の実測を runbook と記録 rerun-prep.md に書く
- goal-loop rerun-prep: 記録に提出時の HEAD の検査の結果を書く
