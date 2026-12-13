---
title: driver-trace — driver が代役の答えなかった決定の key・問いの文・出どころを raw の op に写す
tasks: [01M9PGVBDE0TQCM7S1QCSPPV80]
status: done
completed: 2026-12-13
updated: 2026-12-13
---
# driver-trace（WU、pivot-fix6）

結論: `scripts/dev/long-horizon-pilot/driver.py` の代役が答えなかった問いの op 3 つ（`strategy_v2_unanswered`・`rejected_unanswered`・
`no_progress_unanswered`）は、問いの `key`・問いの文 `question`・出どころ `origin`・`task_id`・`run_id` を持つ。3 つの op は同じ helper
`Trial.note_unanswered` で写す。decisions の行の出どころは `project_decisions` が表の json の `raised_by`（`task_core::DecisionRaisedBy`）から読む。
controller の `no_progress:` の問いは decisions の行ではないので、`no_progress_asks` が escalate の `summary` を問いの文にし、`origin` を
`controller`（`task_id`・`run_id` は null、出どころの判断の記録は `decision_id`）にする。代役の答える条件（`APPROVAL_SUBJECT`・
`STRATEGY_V2_KEY`・`strategy_v2_refusal`・`strategy_v2_check`）、`collect_usage`、`pilot_gate.py`、end の後に見るもの（`runs_after_end` 等）は
変えていない。LLM・daemon は使っていない。本番には触れていない。基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: 実 LLM の C11 new の 5 回目の再試行（2026-12-13 01:16:53Z〜01:32:30Z）の試行 2 で、案件の open の決定 `strategy-approve-v2`
   （decision 01M9PGARCEHWSYESSZFAVF1ETE）の問いが `APPROVAL_SUBJECT` に当たらず、代役は答えなかった。driver の op `strategy_v2_unanswered`
   は `decision_id`・`reason`（`question_names_no_v2_document`）しか写さず、`project_decisions` も問いの行の `raised_by` を読まなかった。
   試行の一時 DB は消えるので、問いの文と、決定を開いたのが dispatcher の承認（origin daemon）か worker の要求（origin worker）か planner か、
   作った task と run が raw に残らなかった。
2. 責務 owner: 一時 DB の決定の行を読む `driver.project_decisions` と、op を書く代役の 3 つの関数（`serve_strategy_v2`・`note_rejected`・
   `serve_no_progress`）。controller の問いは `driver.no_progress_asks`。
3. 既存の再利用先: `project_decisions`（3 つの op のうち 2 つが既に使う読み方。ここを広げる）、`no_progress_asks`（controller の判断の記録の
   読み方）、試験は `test_driver_standin.py` の一時 SQLite と偽の `api_status`。
4. 選択肢: (a) `project_decisions` の行に `origin`・`task_id`・`run_id` を足し、行から op の欄を取って op を書く helper を 1 つ置く
   （採用。読み方が 1 つで、3 つの op の欄の名が揃う）。(b) op を書く所で decisions の行を読み直す（却下。同じ読み方が 2 つになる）。(c) `no_progress_unanswered` は
   写さない（却下。人の目的の (2) は「代役が答えなかった決定」で、`no_progress:` も代役の答えない問い。欄を揃えないと raw を読む側が分岐する）。
5. 新しい状態・分岐・fallback・port: 無し。`Trial` の method を 2 つ足した: `note_unanswered`（ops に写すだけ）と `read_db`（一時 DB を
   読み取り専用で開いて読み手を 1 回呼び、閉じる。下の「driver.py の行数」）。`raised_by` が読めない行は欄を null にする（既存の `question` を
   空文字にする読み方と同じ扱い）。
6. 撤去対象: `rejected_unanswered` の `key=ask["key"], question=ask["question"]` の個別の写しと、`no_progress_unanswered` の `key=key` の個別の
   写しを `note_unanswered` に置き換えた（旧い写しは残っていない）。代役と写しの 5 か所（`serve_strategy_v2`・`note_rejected`・
   `serve_no_progress` の 2 つ・`note_stub_cos`・`note_stub_cos_tasks`）の接続を開いて閉じる try/finally を `read_db` の呼び出しに置き換えた。
7. 不変条件と試験（`scripts/dev/long-horizon-pilot/test_driver_standin.py` の (7)）:
   - `test_unanswered_trace_v2_question_without_document_from_planner`: approval_question の形でない問いの `strategy-approve-v2`（origin
     planner、run あり。v2 の文書は作業場所にある）に答えず（API 0 回）、op に key・question・origin planner・task_id・run_id・
     reason `question_names_no_v2_document` が出る。2 回目の呼び出しで op は増えない。
   - `test_unanswered_trace_v2_key_from_a_worker_request`: worker の要求が同じ key を使っても答えず、op の origin は worker、task と run は
     要求を書いた run。他の案件の決定は読まない。
   - `test_unanswered_trace_dispatcher_approval_without_run`: dispatcher の承認（origin daemon）で run の無い決定は run_id が null。
   - `test_unanswered_trace_rejected_summary_names_its_origin`: `rejected` のまとめの決定の op にも出どころが出る。
   - `test_unanswered_trace_no_progress_names_the_controller_question`: controller の `no_progress:` の問いは origin controller、問いの文は
     escalate の summary、decision_id は controller の判断の記録。
   既存の試験で検出できない理由: これまでの試験の決定の行は `raised_by` を持たず、`strategy_v2_unanswered` は `decision_id`・`reason` だけを
   見ていた。

## 直す前の失敗

試験だけを足し、`driver.py` を base のまま流した。

```
python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py -v -k unanswered_trace
```

- exit 1。`Ran 5 tests`、`FAILED (failures=5)`。
- 5 件とも op の `key`・`question`・`origin`・`task_id`・`run_id` が None で、期待（例: `'key': 'strategy-approve-v2'`、`'origin': 'planner'`）と
  違う `AssertionError`。答えの API の呼び出しは 0 回（`self.t.calls == []` の assert は通った後に op の比較で落ちた）。

## 直した後の結果（提出時の HEAD で実行）

- `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py -v`: exit 0、`Ran 25 tests`、`OK`（(7) の 5 件を含む。既存の 20 件も通る）。
- `driver` を import する他の試験: `test_driver_usage.py` exit 0（48 件 OK）、`test_stub_cos.py` exit 0（35 件 OK）。
  `test_pilot_gate.py` exit 0（44 件 OK）、`test_copy_goal_grader.py` exit 0（7 件 OK）。
- driver.py は 1996 行（`wc -l`）。
- 受け入れ条件 1（base と同じ）: `driver.py` の `collect_usage`・`APPROVAL_SUBJECT`・`STRATEGY_V2_KEY`・`strategy_v2_refusal`・
  `Trial.strategy_v2_check` の ast を `git show $CELERIS_WU_BASE:scripts/dev/long-horizon-pilot/driver.py` と比べ、5 つとも same（exit 0）。
- 受け入れ条件 2: `git diff --stat $CELERIS_WU_BASE` の変更は `scripts/dev/long-horizon-pilot/driver.py`・`test_driver_standin.py` とこの記録だけ。
  C11 の fixtures（`tests/fixtures/long-horizon/`）・`pilot_gate.py`・評価の script・承認の記録（`approval-item5.json`）に差分は無い。
  `git diff --quiet $CELERIS_WU_BASE -- tests/fixtures/long-horizon scripts/dev/long-horizon-pilot/pilot_gate.py scripts/dev/goal-loop-eval
  agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json` は exit 0。`sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path は上の 3 つだけ。
- `bash scripts/dev/test-affected.sh`: exit 0（301 秒。対象の crate は 0 件、repo-health は verdict=pass・`size.responsibility-growth` pass・
  new 0、long-horizon-pilot の Python の試験も通る）。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。

## driver.py の行数（最初の commit の検査の不合格）

repo health の `size.responsibility-growth` は Python の file の全行（空行・docstring を含む）を数え、閾値は 2000（2000 は通る）。base の
driver.py はちょうど 2000 行。最初の commit（関数 `unanswered_trace` を module に置いた版）は 2026 行で、`bash scripts/dev/test-affected.sh` が
exit 1（`FAIL size.responsibility-growth scripts/dev/long-horizon-pilot/driver.py:1: file の本体の行 2026 が閾値 2000 を超えた`、new 1 件）に
なった。WU の範囲（driver.py・試験・この記録）の外に新しい module を置かず（前の WU pivot-fix5/fix-driver と同じ判断）、driver.py の中で
次のとおり書き直して 1996 行にした。挙動は変えていない（driver の試験 5 file が通る）。
- helper を module の関数から `Trial.note_unanswered`（op を書くところまで持つ）にした。
- 代役と写しの 5 か所の「接続を開く・try・読む・finally・閉じる」を `Trial.read_db` の 1 行にした（同じ形の重複の除去）。`serve_no_progress` は
  `no_progress_asks` と承認済みの v2 の決定を別の接続で読む。元の 1 つの接続も明示の transaction を持たない自動 commit の SELECT 2 回なので、
  読む時点の差は元と同じ。
- `serve_no_progress` の答えない理由 3 つ（root 2 が無い・人の v2 の承認が無い・許可の拒否）を 1 つの `reason` にまとめ、op の行を 1 つにした
  （判定の順と値は元と同じ: root 2 の有無を先に見る）。
- `Trial` の method は 52 → 54（`size.responsibility-growth` の type_methods の閾値 60 以下）。

## op の欄（付記 2026-12-13（pivot-fix6）に写す材料）

| op | 欄（太字が今回足したもの） |
|---|---|
| `strategy_v2_unanswered` | `decision_id`・`reason`・**`key`・`question`・`origin`・`task_id`・`run_id`** |
| `rejected_unanswered` | `decision_id`・`key`・`question`・**`origin`・`task_id`・`run_id`** |
| `no_progress_unanswered` | `key`・`reason`・**`decision_id`（controller の判断の記録）・`question`（escalate の summary）・`origin`（`controller`）・`task_id`・`run_id`（null）** |

`origin` の値: decisions の行は `raised_by.origin` の `daemon`（dispatcher の承認）・`worker`（worker の result.json の要求）・`planner`・`human`。
controller の問いは `controller`。

## 未解決

- ADR 2026-12-07-goal-loop-real-llm-loop の op の欄の表（付記 2026-12-09（unit standin）の `strategy_v2_unanswered`・`no_progress_unanswered` の行、
  付記 2026-12-10（unit pivot-fix2）の `rejected_unanswered` の行）は旧い欄のまま。並行の unit adr（付記 2026-12-13（pivot-fix6））が上の表を
  付記に書く。この WU は ADR を変えていない（他の WU の担当の file）。
- 実 LLM の試行での確認はしていない（実 LLM の run を起こさない task）。stub の手順での確認は unit stub-e2e が行う。
