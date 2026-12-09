---
title: grader-src-copy — driver が試行の終わりに grader の束の出典の bytes を goal-grader/<o>/sources/ に写す
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-09
---
# grader-src-copy（WU）

完了日: 2026-12-09

基準は `$CELERIS_WU_BASE`。検査は提出時の HEAD で実行した。LLM の run・daemon は起こしていない。本番に触れていない。
設計: [ADR 2026-12-09-goal-grader-source-copies](../../adr/2026-12-09-goal-grader-source-copies.md) の D1（置き場）。読む側は
WU src-store-read（[記録](src-store-read.md)）。

## 結論

- `scripts/dev/long-horizon-pilot/driver.py` の `copy_goal_grader` が、束（`bundle.json`）を写した後に新しい関数 `copy_grader_sources` を
  呼び、束の出典のうち `artifact`・`code`・`raw` の bytes を `--out/trials/<trial>/goal-grader/<o>/sources/<出典の id>` に写す。
  `task`・`decision` は写さない。
- bytes の読みと照合は `grader_input.py` の `source_problems`（owner）をそのまま使う。`code` は `root`（案件の repo）の
  `git cat-file blob <commit>:<path>`、`artifact`・`raw` は束の `path`（絶対 path か `root` 相対）。driver に読みを二重に書いていない。
- 写さない出典: `source_problems` が中身を返さない出典（欄の欠け・知らない欄・形の誤り・file や blob が無い）、sha256 が束の宣言と
  違う出典、写し先が `sources/` の外になる出典（id の `..`）、他の出典の写しと同じ path になる出典。これらは `check.txt` に
  `copies: incomplete (copied <n>, missing <m>)` と `copy_missing: <id>: <理由>` の行で書く。合格にはしない（取り込んだ raw の
  `negative.py` の `reached_reason` は 5 段 `verdict_rejected` になる）。
- `check.txt` の `check-verdict`（`--root` は案件の repo、`--sources` なし）は今の形のまま流す。`check.txt` の 2 行目に `copies:` の行を
  足しただけで、`source:`・`exit:`・`stdout:`・`stderr:` の行は変えていない。
- 写す時点は今の `copy_goal_grader` と同じ `collect` の中（`run` の最後。`stop` と launcher の一時 dir の削除より前）。root の成果物 dir と
  試行の一時 dir はまだ残っている。
- `copy_goal_grader` の返り値（ops の `goal_grader`）は、束があるときだけ欄 `sources: {"copied": [...], "missing": [...]}` を持つ。
  束が無ければ返り値は今の形（`files`・`check_exit`・`result`）のまま。
- 変えていないもの: driver の他の挙動、C11 の fixtures、`pilot_gate.py`、`check_outcome.py`、評価器の prompt、
  `test-strategy-root-stub.sh`、`grader_input.py`、`negative.py`、既存の試験（`test_driver_usage.py` を含む）。

## 実装前 brief

1. 根本原因: driver の `copy_goal_grader` は束・判定・`result.json` だけを写し、束が引く出典（試行の repo の commit の blob、試行の `/tmp` の
   `check.log` など）を写さない。それらは試行の後に消えるので、取り込んだ raw の `reached_reason` は出典を読めず `verdict_rejected` になる
   （unit real-eval の plan_issue の原因 (2)）。症状は `negative.py run --lh-raw` に出るが、原因は raw を作る driver の写しにある。
2. 責務 owner: 試行の終わりに raw を作る `driver.py` の `copy_goal_grader`。出典の bytes の読みと照合の owner は `grader_input.py` の
   `source_problems`（`content_of`）。
3. 既存の再利用先: `grader_input.source_problems`（欄・形・読み・sha256 の照合）、`grader_input.ID`・`EVIDENCE_KINDS`、
   `negative.goal_grader_ref`・`reached_reason`（試験で写しを読む）、`copy_goal_grader` の check.txt の流れ。
4. 選択肢: (a) driver が `source_problems` で読んで照らし、通った bytes を `sources/<id>` に書く（採用。読みが grader と同じ 1 つの
   関数になり、写しは review の時点に検査された bytes と同じものだけになる）。(b) driver に git と path の読みを別に書く（読みが二重になる）。
   (c) `check.txt` の `check-verdict` を `--sources` に切り替える（目的が「今の形のまま流す」と決めている。写しの欠けは `copies:` の行で
   見える）。(d) 試行の repo の `.git` を写す（`/tmp` の raw は救えない。ADR の却下した案）。
5. 新しい状態・分岐・fallback・port: 関数 `copy_grader_sources` が 1 つ。分岐は「束があるか」だけ（無ければ今と同じく写さず
   `copies: none`）。fallback は無し（読めない出典は写さず欠けにする）。ops の `goal_grader` に欄 `sources` が 1 つ（束があるときだけ）。
6. 撤去対象: 無し（置き換えでなく、写しの追加）。
7. 不変条件と試験: 下の「守る不変条件」と「試験」。

## 守る不変条件

- 写しは review の時点の宣言と同じ bytes だけ: `source_problems` が読めて sha256 が束の宣言と合う出典だけを `sources/<id>` に書く。
- 読めない出典を合格にしない: 写せない出典は `check.txt` に `copies: incomplete` と `copy_missing:` で書き、写しを作らない。取り込んだ raw の
  `reached_reason` はその試行を `verdict_rejected` にする。
- 写しは `sources/` の外に書かない（id の `..`）。1 つの path に 2 つの出典を書かない（`open(..., "xb")`）。
- `code` の写しは commit の blob（作業 tree の file ではない）。
- `check.txt` の `check-verdict` は今の command のまま（exit と出力の行が残る）。
- 束が無ければ写さず（`sources/` を作らない）、返り値は今の形のまま。

## 既存の試験で検出できなかった理由

`test_driver_usage.py` の `copy_goal_grader` の試験は `result.json` だけの dir を写し、束の出典を読まない。`test-strategy-root-stub.sh` の
stub の束は出典が案件の repo にある `artifact` だけで、試行の後に消える出典を持たない。1 回目の実 LLM の pilot で出典が消えて
全て `verdict_rejected` になったことを落とす試験は無かった。

## 試験

`scripts/dev/long-horizon-pilot/test_copy_goal_grader.py`（7 件。一時の git repo と一時 dir だけ。`python3 -I` で直接流せる）:

- `test_copies_evidence_sources_and_negative_reads_only_them`: `code`（一時 repo の commit の blob）・`artifact`（root 相対）・
  `raw`（絶対 path）の 3 件が `sources/s1`〜`s3` に写り、`task` は写らない。`check.txt` は `copies: complete` と `exit: 0`。
  試行の一時 dir（repo・成果物 dir・raw）を消した後、`negative.goal_grader_ref` と `reached_reason` が `reached_with_verdict`。
  対照として `sources/` を消すと `verdict_rejected`（読みが写しから来ている）。
- `test_code_source_is_the_commit_blob_not_the_work_tree`: commit の後に作業 tree の file を書き換えても、写しは commit の blob。
- `test_id_with_a_slash_is_copied_under_its_dir`: id `raw/measure.log` は `sources/raw/measure.log` に写り、読みも `reached_with_verdict`。
- `test_source_the_grader_does_not_read_is_missing`: 知らない欄を持つ出典は `source_problems` が読まないので写さず、
  `copy_missing: s2: field_unknown:...` を書く。
- `test_unreadable_mismatched_and_escaping_sources_are_missing`: sha256 が宣言と違う `s2`、試行の終わりに無い raw の `s3`、
  id `s5/../../../escape` は写さず、`sources/` には `s1` だけ（`sources/` の外にも何も書かない）。`check.txt` は
  `copies: incomplete (copied 1, missing 3)` と 3 行の `copy_missing:`、`check-verdict` は今の形で `exit: 1`。`reached_reason` は `verdict_rejected`。
- `test_unreadable_bundle_leaves_an_empty_sources_dir`: JSON でない束は空の `sources/` と `copy_missing: -: bundle_unreadable:`。
- `test_no_bundle_copies_nothing_and_keeps_the_result_shape`: 束が無ければ `sources/` を作らず、返り値は
  `{"files", "check_exit": None, "result"}`（欄 `sources` 無し）、`check.txt` は `copies: none (bundle.json が無い)` と今の `missing:` の行。
  `reached_reason` は `bundle_not_in_sources`。

`test_driver_usage.py` は変えていない（この WU の範囲の外）。その `test_copy_goal_grader_returns_the_result`（`result.json` だけの dir）は
変えないまま pass し、束が無いときの返り値が今の形であることも確かめる。

検出の確認（driver.py を一時的に壊して流し、元に戻した。戻した後に 6 件 pass）:

| 壊したもの | 落ちた試験 |
|---|---|
| `copy_grader_sources` を呼ばない | 当時の 4 件すべて |
| 照合の違反（sha256 の不一致）でも写す | `test_unreadable_mismatched_and_escaping_sources_are_missing` |
| `sources/` の外の判定を外す | `test_unreadable_mismatched_and_escaping_sources_are_missing` |
| `copy_missing:` の行を書かない | `test_unreadable_mismatched_and_escaping_sources_are_missing`・`test_unreadable_bundle_leaves_an_empty_sources_dir` |
| 束が無くても返り値に `"sources": None` を付ける（前回の run の形） | `test_no_bundle_copies_nothing_and_keeps_the_result_shape`・`test_driver_usage.py` の `test_copy_goal_grader_returns_the_result` |

（上の 4 行は試験が 4 件の時点で行った。その後に足した 2 件は id の `/` と、読まない出典の欠けの理由を確かめる。最後の行は 7 件の時点で行った。）

## 前回の run の check の不合格と直し

1 回目の run は返り値に欄 `sources` を常に足し（束が無ければ `None`）、そのために範囲外の `test_driver_usage.py` の期待値を書き換えた。
run の後の範囲 check（変えてよい path は driver.py・test_copy_goal_grader.py・この記録）が `out of scope: test_driver_usage.py` で
exit 1 になった。直し: 欄 `sources` を束があるときだけ付け、束が無いときの返り値を今の形に戻した。`test_driver_usage.py` は base の
内容に戻した（差分 0）。束が無いときの形は `test_copy_goal_grader.py` の 7 件目で確かめる。

## 実の pilot の束との照合（LLM 0。既存の raw を読んだだけ）

1 回目の実 LLM の pilot の new の試行の raw（task の成果物 dir の `real-llm/trials/*/goal-grader/o*/`、C06・C10・C11 の 8 件）を読んだ。
束の出典は `code`（`out/<o>.txt`・`README.md`・`minichunk.py`、試行の commit）と `raw`（試行の `/tmp` の絶対 path）と `task` で、
`artifact` は無い。id は `s1`・`s-measure`・`out` などで、`/` や `..` を持たない。8 件とも当時の `check.txt` の `check-verdict`
（`--root` は案件の repo、試行の終わりに実行）が `exit: 0` だった。`copy_grader_sources` は同じ時点・同じ `root` で同じ読み
（`source_problems`）を使うので、同じ形の束なら写しは作れると見込む。実の daemon の試行での写しの作成は未確認（rerun-prep が stub の
C11 で、pivot-eval が実 LLM の再試行で確かめる）。

## 検査（提出時の HEAD で実行）

| command | 結果 |
|---|---|
| `python3 -I scripts/dev/long-horizon-pilot/test_copy_goal_grader.py` | exit 0、7 tests OK |
| `for f in scripts/dev/long-horizon-pilot/test_*.py; do python3 -I "$f"; done` | 7 file すべて exit 0（copy_goal_grader 7・driver_usage 37・pilot_budget 23・pilot_daemon 11・pilot_drain 15・pilot_effect 21・pilot_gate 40） |
| `for f in scripts/dev/goal-loop-eval/test_*.py; do python3 -I "$f"; done` | 5 file すべて exit 0（grader_input 31・holdout 18・metrics 23・negative 40・patterns 49） |
| `bash scripts/dev/test-affected.sh --list` | 対象の crate 無し（Python と文書だけの変更） |
| `bash scripts/dev/test-affected.sh` | exit 0（repo-health verdict pass・fail_grade 0・new 0、long-horizon-pilot の単体試験・test-git-seed・test-stub-reviewer・test-launcher-refusals が OK）。基準 `git merge-base HEAD main` との比較で worsened 1 は dup.contract の `UsageError`（pilot_budget.py ほか。この WU は触れていない） |
| `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` | exit 0、verdict pass、fail_grade 0、new 0、worsened 0 |
| `cargo clippy --workspace -- -D warnings` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `sh scripts/dev/progress-index.sh --check` | exit 0（ok） |
| `sh "$CELERIS_WU_SCOPE_PATHS"` | 変えた path は driver.py・test_copy_goal_grader.py・この記録だけ |
| 計画の範囲 check（`grep -vE '^(scripts/dev/long-horizon-pilot/(driver\.py\|test_copy_goal_grader\.py)\|<この記録>)'`） | exit 0（範囲外 0） |

commit: 「goal-loop grader-src-copy: driver が試行の終わりに grader の束の出典の bytes を goal-grader/<o>/sources/ に写す」、
「goal-loop grader-src-copy: 記録の検査の表に pilot_gate の試験数と health の new 0 を書く」、
「goal-loop grader-src-copy: 束が無いときの返り値を今の形に戻し、範囲外の test_driver_usage.py の変更を取り消す」、
「goal-loop grader-src-copy: 記録の検査の表に test-affected.sh の結果を書く」。

## 未解決

- `artifact`・`raw` の相対 path は `copy_goal_grader` の `root`（案件の repo。取り込みの後の tree）から読む。daemon の goal_grader は final
  review の時点に root の作業ツリーを `--root` にしていた。作業ツリーにだけあって案件の repo に取り込まれない file を相対 path で引く束は、
  写せずに `copy_missing:` になる（合格にはならない）。1 回目の pilot の束は相対 path の `artifact`・`raw` を持たなかった。
- 同じ Outcome に root が複数あれば、写すのは今と同じく後の root の束とその出典だけ。

## 提案

1. WU real-eval-b: 1 回目の pilot の raw に写しを足すときは、この `copy_grader_sources` を同じ束と `root` に当てれば `check.txt` の
   `copies:` の行と同じ形の欠けの記録が残る（試行の repo と `/tmp` が残っていなければ全件が `copy_missing:` になる）。
2. WU rerun-prep・pivot-eval: 試行の `check.txt` の 2 行目が `copies: complete` か、`ops/<trial>.json` の `goal_grader.<o>.sources.missing` が
   空かを、取り込みの前に確かめる。
