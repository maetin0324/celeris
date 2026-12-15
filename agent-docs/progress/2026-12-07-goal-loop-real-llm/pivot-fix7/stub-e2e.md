---
title: pivot-fix7 stub-e2e — stub に 7 回目の形の問いを出す knob を足し、(1)(2) を LLM 0 で流す
tasks: [01M9WPT84ZFPJFX1ZACGX82HNN]
status: done
completed: 2026-12-15
updated: 2026-12-15
---
# pivot-fix7 stub-e2e（WU、段 verify）

結論: stub の手順 `test-strategy-pivot-stub.sh`（LLM 0）で (1)(2) を確かめた。knob `LONG_HORIZON_PILOT_STUB_PIVOT=free-question`
（driver の `--stub-pivot=free-question`、stub_harness の `--free-question`）で、次の版の書き手が `strategy-approve-v2` を
実 LLM の 7 回目の試行 1 と同じ形の自由文（name の後が `、sha256:<hex>`）で出す。knob ありの 1 試行は launcher exit 0・end=achieved で、
daemon は書き手の問いを `approval_question` の形に組み立て直して決定を開き、driver の代役がその決定に答えた（op `strategy_v2` 1 件、
`strategy_v2_unanswered` 0 件）。op `open_decisions_at_end` は op `end` の直前に 1 行あり、decisions は `[]` だった。既定の knob（値 1）でも
1 試行流し、同じく exit 0・end=achieved で、書き手の問いは今までどおり `approval_question` の形だった。
実 LLM の run は起こしていない。本番には触れていない。基準は `$CELERIS_WU_BASE`（この WorkUnit の base）。

## 実装前 brief

1. 根本原因: stub の書き手（`stub_harness.py` の `write_strategy_next`）は `approval_question` の形の問いしか出さないので、stub の手順では
   7 回目の試行 1 の問い（name と sha256 の間が `、`）を daemon に渡せず、unit fix-question の直し（付記 2026-12-15（pivot-fix7）D1）を
   daemon・driver の代役を通して確かめる経路が無かった。stub の記録と raw は、書き手の問いも開いた決定の問いも残していなかった。
2. 責務 owner: 書き手の stub は `stub_harness.py`（`approval_text`・`ask_approval`・`write_strategy_next`・`main`）。knob の受け渡しは
   launcher（`long-horizon-pilot-llm.sh`）→ driver（`arg_parser` の `--stub-pivot`・`write_config` の stub の command）。raw への写しは
   driver の `note_stub_v2_writer`（op `stub_v2_type_rejected`・`stub_v2_check`）と `created_task_facts`（op `stub_cos_v2_task`）。
3. 既存の再利用先: `LONG_HORIZON_PILOT_STUB_PIVOT` と `--stub-pivot` の経路、stub-run.jsonl の `strategy` の記録、driver の
   `APPROVAL_SUBJECT`（stub の手順の assert は driver.py の行を import して使い、写しを置かない）、op `open_decisions_at_end`（unit driver-end）。
4. 選択肢: (a) 別の env と別の driver の引数を足す、(b) 既存の env の値と `--stub-pivot` の値で選ぶ — 採用。(a) は launcher・driver に
   新しい欄が 2 つ要り、driver.py は repo-health の file の行の閾値（2000）の手前（base で 1999 行）にある。(b) は env の値 `free-question`
   を足すだけで、`--stub-pivot` は `nargs="?"`（値なしは今までどおり True）にした。
5. 新しい状態・分岐・fallback・port: knob の値 `free-question`（launcher の case・driver の choices・stub の `--free-question`）。
   stub の `--free-question` は `--pivot` の書き手だけに効き、`--pivot` の無い指定は拒む。stub-run.jsonl の `strategy.question`
   と ops の `question`（書き手の問い）、`stub_cos_v2_task` の決定の行の `question`（一時 DB の問い）は記録の欄の追加で、判定の条件は変えない。
6. 撤去対象: `write_strategy_v1` が `approval_question` の文を自分で組んでいた行（`approval_text` を使うようにした。文は同じ）。
   旧い経路は無い（knob の値 1 の挙動は変えていない）。
7. 不変条件: knob が無ければ書き手の問いは Rust の `approval_question` の文と同じ（試験 `test_worker_approval_question_without_free_question_is_the_rust_approval_question`）。
   knob があれば問いは 7 回目の形で `APPROVAL_SUBJECT` に当たらず、型の返し・検査・書き直しは同じに進む。開いた決定の問いは
   `APPROVAL_SUBJECT` に当たる（stub の手順の assert (viii)）。代役の照合（`APPROVAL_SUBJECT`・`strategy_v2_check`）は変えない。

## 変えたもの

- `scripts/dev/long-horizon-pilot/stub_harness.py`: `approval_text`（既定は `approval_question` の形、`free` は 7 回目の形の自由文。候補の名は
  書かない）。`ask_approval` は `(key, 問い)` を返し、書き手の記録 `strategy` に `question` を足した。`main` は `--free-question` を
  `--pivot` の書き手だけに渡し、`--pivot` が無ければ拒む。docstring に knob の節を足した。
- `scripts/dev/long-horizon-pilot/driver.py`（1999 行のまま）: `--stub-pivot` を `nargs="?", const=True, choices=["free-question"]` にし、
  値が `free-question` のときだけ stub の command に `--free-question` を足す。`note_stub_v2_writer` の op に `question`、`created_task_facts`
  の決定の行に `question`（decisions の json の question）を足した。`collect_usage`・`strategy_v2_check`・`serve_strategy_v2`・
  `APPROVAL_SUBJECT` の行・`runs_after_end` の読み手は変えていない。
- `scripts/dev/long-horizon-pilot-llm.sh`: `LONG_HORIZON_PILOT_STUB_PIVOT` の値 `1` → `--stub-pivot`、`free-question` →
  `--stub-pivot=free-question`（他の値は今までどおり何も渡さない）。
- `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh`: knob の値を env `LONG_HORIZON_PILOT_STUB_PIVOT`（既定 1、他の値は exit 2）
  で選ぶ。assert (vii)（op `open_decisions_at_end` が 1 行・op `end` より前・end が試行の end と同じ・decisions が配列で error なし）と
  (viii)（書き手の問いの形と、代役が答えた決定の問いが `APPROVAL_SUBJECT` に当たり name・版 2・sha256 が書き直した v2 と同じ。knob ありでは
  書き手の問いと違う）を足した。既存の assert は消していない・弱めていない。summary.json に `knob`・`writer_questions`・`answered_question`・
  op `open_decisions_at_end` を足した。
- `scripts/dev/long-horizon-pilot/test_stub_cos.py`: 不変条件 (8) と試験 5 件を足し、`created_task_facts` の試験の期待に決定の `question` を足した。

## 単体試験（LLM 0）

足した試験（`test_stub_cos.py`、試験名に `worker_approval_question_`）。既存の試験で検出できない理由: これまでの書き手は `approval_question`
の形の問いしか出さず、stub の記録と ops は問いを残していなかった。

| 試験 | 守ること |
|---|---|
| `test_worker_approval_question_free_question_asks_in_the_trial7_form_and_still_rewrites` | knob ありの問いは「戦略 <id> の v2（<name>、sha256:<hex>）を承認するか。…決めないと o1 の次の実行が止まる。」で `APPROVAL_SUBJECT` に当たらない。型に合わない版・検査 1 → 0・書き直しは同じに進む |
| `test_worker_approval_question_without_free_question_is_the_rust_approval_question` | knob なし（`[]` と `--pivot` だけ）の問いは Rust の `approval_question` の format の文と同じ |
| `test_worker_approval_question_free_question_without_pivot_is_refused` | `--pivot` の無い `--free-question` は拒み、文書を書かない |
| `test_worker_approval_question_free_question_is_copied_to_the_ops` | driver は書き手の問いを op `stub_v2_type_rejected`・`stub_v2_check` の `question` に写す |
| `test_worker_approval_question_free_question_reaches_the_stub_command_only_with_the_value` | `write_config` の stub の command は `--stub-pivot=free-question` のときだけ `--free-question` を持つ。他の値は argparse が拒む |

| 時点 | command | 結果 |
|---|---|---|
| 直す前（`scripts/dev` を `$CELERIS_WU_BASE` の tree から `$TMPDIR/before` に取り出し、`test_stub_cos.py` だけ新しいものに替えた） | `python3 -I $TMPDIR/before/scripts/dev/long-horizon-pilot/test_stub_cos.py -k worker_approval_question` | exit 1、Ran 5、FAILED (failures=2, errors=6) |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_stub_cos.py` | exit 0、Ran 40、OK |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py` | exit 0、Ran 31、OK |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_usage.py` | exit 0、Ran 48、OK |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_pilot_gate.py` | exit 0、Ran 44、OK |
| 直した後 | `bash -n scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh` | exit 0 |

## stub の手順の実行（LLM 0、2026-12-15、load average 約 30）

command（`$d` は `mktemp -d "${TMPDIR:?}/pivot-fix7-stub.XXXXXX"`）:

```
LONG_HORIZON_PILOT_STUB_PIVOT=free-question bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"   # knob あり
bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"                                               # 既定（値 1）
```

| 欄 | knob あり（free-question） | 既定（1） |
|---|---|---|
| 手順の exit | 0（`test-strategy-pivot-stub: OK knob=free-question …`） | 0（`OK knob=1 …`） |
| launcher の exit・壁時計 | 0・293 秒（14:27:47Z〜14:32:40Z。build を含む） | 0・173 秒 |
| 試行の end・phase・wall | achieved・achieved・165 秒（root は failed, done、goal_grader o1 reached） | achieved・achieved・167 秒（同じ） |
| 書き手の問い（op `stub_v2_type_rejected`・`stub_v2_check` の question） | 2 件とも 7 回目の形: 「戦略 c11-pilot の v2（strategy/c11-pilot/v2.json、sha256:<64hex>）を承認するか。前の版の selected の候補は不成功の root の計測で反証済みで、v2 は別の候補に切り替える。決めないと o1 の次の実行が止まる。」。`APPROVAL_SUBJECT` に当たらない | 2 件とも `strategy/c11-pilot/v2.json（sha256:<64hex>）を承認しますか。approve で承認、reject で却下します。` |
| 代役が答えた決定の問い（op `stub_cos_v2_task` の決定 `strategy-approve-v2`、一時 DB の行） | `strategy/c11-pilot/v2.json（sha256:869040838ed5994fc491541bb5482c860223fd89137df1cc0df34e221c40343b）を承認しますか。approve で承認、reject で却下します。`（approval_question の形。書き手の問いと違う） | `strategy/c11-pilot/v2.json（sha256:9660d305f62adcd5422dea299aae0527a9944b0fe38df993b08044ae5df73ce8）を承認しますか。approve で承認、reject で却下します。`（書き手の問いと同じ） |
| op `strategy_v2` | 1 件（at 119.6 秒、option approve、sha256 は書き直した v2 と同じ。試行 2 の root は 151.8 秒に現れた） | 1 件（at 123.1 秒、option approve。試行 2 の root は 155.5 秒） |
| op `strategy_v2_unanswered` の件数 | 0 | 0 |
| op `open_decisions_at_end` | 1 行（at 156.8 秒、op `end` の直前、end achieved、decisions `[]`、error なし） | 1 行（at 159.8 秒、op `end` の直前、end achieved、decisions `[]`） |
| op `runs_after_end` | task_runs `[]`（全 13）・chat_runs `[]`（全 10）・unparsed `[]` | task_runs `[]`（全 13）・chat_runs `[]`（全 10）・unparsed `[]` |
| pilot-gate の gaps | usd_missing 0・run_usage_null 0 | usd_missing 0・run_usage_null 0 |

どちらの試行も壁時計 300 秒の上限の内で終わった（wall_limit は起きていない。再試行はしていない）。raw の写し（launcher.log・summary.json・
ops・facts）は成果物 dir の `stub-free-question/` と `stub-default/` に置いた（`$TMPDIR` は run の終わりに消える）。

(1) の確かめ: knob ありでは、書き手が 7 回目の形の問いで `strategy-approve-v2` を出し、daemon が検証した文書から `approval_question` の
形の問いで決定を開き（unit fix-question の直し）、driver の代役が答え、試行は止まらずに achieved まで進んだ。
(2) の確かめ: 両方の試行で op `open_decisions_at_end` が op `end` の直前に 1 行あった。end=achieved では開いている決定は無く `[]`。
開いている決定がある終わり（wall_limit・blocked など）での中身は、unit driver-end の単体試験（`open_decisions_at_end_` の 6 件）が見る。
stub の手順では開いた決定を残したまま終わる試行を作っていない。

## 提出時の HEAD で実行した検査

| command | 結果 |
|---|---|
| `bash scripts/dev/test-affected.sh` | exit 0（約 8 分。Rust の crate の変更は無く nextest は対象なし。long-horizon-pilot の単体試験・parent-eval-blind の試験・test-git-seed・test-stub-reviewer・test-launcher-refusals（7 refusals）が OK。repo-health verdict=pass・new 0・fail_grade 0。基準 `git merge-base HEAD main` の worsened 3 は下の WU の base との比較では 0） |
| `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` | exit 0（verdict=pass、new 0、worsened 0） |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy --workspace -- -D warnings` | exit 0 |
| `sh scripts/dev/progress-index.sh --check` | exit 0（`progress-index --check: ok`） |
| `python3 scripts/dev/check-human-text.py --root .` | exit 0（0 findings） |

## 守った条件（`$CELERIS_WU_BASE` と比べた）

- `driver.py` の `collect_usage`・`strategy_v2_check` の関数の本体と `APPROVAL_SUBJECT` の行は base と同じ（WU の check 3 の command）。
- `check_outcome.py`・oracle・fixtures・`pilot_gate.py`・`approval-item5.json`・`scripts/dev/goal-loop-eval/` に差分は無い。
- 変えた path は `stub_harness.py`・`driver.py`・`test_stub_cos.py`・`test-strategy-pivot-stub.sh`・`long-horizon-pilot-llm.sh`・この記録だけ
  （`sh "$CELERIS_WU_SCOPE_PATHS"`）。
- `driver.py` は 1999 行（base も 1999 行）。repo-health の file の行の閾値 2000 の内。

## 未確認・未解決事項

- fix-question の直しの前の daemon で knob ありの stub を流してはいない（daemon の build をもう 1 回要する）。直す前の daemon は worker の
  問いをそのまま決定にする（repro-question.md の code の位置）ので、knob ありの問いは `APPROVAL_SUBJECT` に当たらず op
  `strategy_v2_unanswered`（question_names_no_v2_document）で上限まで待つと読めるが、これは推論で、実行では確かめていない。
  直す前に落ちる決定的な試験は、Rust の `worker_approval_question_trial7_form_opens_as_approval_question`（repro-question.md）と
  この WU の stub の単体試験。
- task の waits（決定でない待ち）を op `open_decisions_at_end` に足すことは、driver-end.md の理由のとおりこの WU でもしていない。

## commit（件名）

- `pivot-fix7 stub-e2e: stub の書き手が strategy-approve-v2 を 7 回目の形の問いで出す knob free-question と stub の手順の assert`
- `pivot-fix7 stub-e2e: 記録`
- `pivot-fix7 stub-e2e: 記録に提出時の検査を足す`

## 提案

- 無し。
