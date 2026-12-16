---
title: pivot-fix8 open-waits — driver が試行の終わりに終端でない task の待ちと開いている受信箱の件を op open_waits_at_end に残す
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: done
completed: 2026-12-16
updated: 2026-12-16
---
# pivot-fix8 open-waits（WU、付記 pivot-fix8 D5）

結論: `scripts/dev/long-horizon-pilot/driver.py` は、試行の終わり（end の種類によらず、例外で `main` を抜けるときも）に op
`open_waits_at_end` を 1 回だけ書く。`finish` では op `open_decisions_at_end` の後・op `end` の前（op `end` は ops の最後のまま）、
例外の経路では `main` の `finally` の `trial.stop()` の前（daemon が動き、一時 DB がある間）に書く。中身は試行の daemon の API の
値の写しで、案件の終端でない task ごとの `id`・`title`・`status`・`attempts`・`waits`（`GET /api/v1/tasks/{id}` の `TaskDetail.waits`）・
`latest_question`（同じ詳細の欄。`question:` の blocked を含む）・`last_returned`（同じ詳細の `runs` のうち返しの印を持つ最後の run の
`run_id`・理由・`outcome_text`）と、`inbox`（`GET /api/v1/inbox/items?project=<案件>` の `items` のまま）。API が答えなければその欄を
null にし、`error` に理由を書く。driver は待ちの理由・受信箱の件を一時 DB から組み立てない。
新しい試験 7 件（`open_waits_at_end_`）は直す前に落ち（exit 1）、直した後は通る（exit 0）。`APPROVAL_SUBJECT` の行・代役の答える条件・
`collect_usage`・`test_driver_usage.py`・`pilot_gate.py`・`check_outcome.py`・C11 の fixtures は変えていない。実 LLM の run は起こしていない。
本番には触れていない。基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: 試行の終わりの raw は op `open_decisions_at_end`（一時 DB の決定の行）だけで、決定でない待ち（子・枠・依存・backoff・
   memory の M1〜M8）・最後の問い・返した理由・受信箱の件は残らなかった。8 回目の s1 は「書き直しを続けるか」の問いで上限まで待ったが、
   raw からは読めなかった。さらに例外の経路の記録は `main` の `finally` の `trial.stop()` の後にあり、daemon の API を読めなかった。
2. 責務 owner: 試行の終わりを決める `Trial.finish`（`wait_end` の全ての end が通る）と、例外で抜ける経路の `main` の `finally`。
   値の正本は daemon（`task_ops::wait::task_waits` が計算する `TaskDetail.waits`、`task_ops::human_inbox` の受信箱の一覧）。
3. 既存の再利用先: `Trial.api`（試行の daemon の人の token）、`Trial.op`・`standin_ops`（1 回だけの判定）、`project_decisions`・`read_db`
   （op `open_decisions_at_end` の読み手。変えていない）、`RETURNED_MARK`（`returned_facts` と同じ返しの印）。API の
   `TaskDetail.latest_question`（`task_ops::derive::latest_question`。`question:` の outcome と dispatcher の問い）と
   `RunSummary.outcome_text`（error の outcome は全文）をそのまま使う。
4. 選択肢: (a) daemon の API を `finish` の op `end` の前と `main` の `trial.stop()` の前で読む — 採用（付記 D5）。(b) 一時 DB から待ちを
   組み立てる — memory の待ちを読めず、`task_core::wait` と 2 つ目の実装になる（規約 2・4）。(c) `trial.stop()` の後で読む — API が無い。
   driver.py は 1999 行で repo-health の `size.responsibility-growth` の file の行の閾値 2000 にほぼ達していたので、試行の終わりの記録の
   読み手を兄弟の module `pilot_end.py` に置いた（`pilot_drain.py`・`pilot_daemon.py` と同じ形）。op `open_decisions_at_end` の行の写しと
   sqlite の誤りの扱いも同じ module の `open_decisions` に移した（挙動は同じ。driver.py は 2000 行）。
5. 新しい状態・分岐・fallback・port: 欄ごとの `error`（API が読めなければ null と理由。open の待ちが 0 件の `[]` と区別する）。
   例外の型を絞らないのは、この記録が試行の end と daemon の停止より前に走り、ここで投げると試行の本来の終わり方（`die` の理由）と
   daemon の停止を妨げるため。理由は op に残る。`main` の `finally` は記録を入れ子の `try`/`finally` で包み、`trial.stop()` を必ず呼ぶ。
   切替 flag・互換分岐は無し。
6. 撤去対象: `Trial.note_open_decisions_at_end`（`note_open_at_end` に置き換え、2 つの op をこの順に書く）と、`main` の `trial.stop()` の後の
   呼び出し。
7. 不変条件と試験: 下の「試験」。既存の `open_decisions_at_end_` の 6 件と `test_driver_usage.py` も通る。

## 変更（commit の件名）

- `pivot-fix8 open-waits repro: open_waits_at_end_ tests fail before the driver writes the op`
- `pivot-fix8 open-waits fix: write op open_waits_at_end from the trial daemon API before op end and before trial.stop()`
- `pivot-fix8 open-waits record: progress and checks`
- `pivot-fix8 open-waits record: clippy at the submitted HEAD`
- `pivot-fix8 open-waits record: the plan's scope check now allows pilot_end.py; checks rerun`
- `pivot-fix8 open-waits record: celeris could not start the scope check (spawn ENOENT); checks rerun`

変えた file（`$CELERIS_WU_BASE` との差分）: `scripts/dev/long-horizon-pilot/driver.py`（import・`Trial.pid` の注釈・`finish`・
`note_open_at_end`・`main`）、`scripts/dev/long-horizon-pilot/pilot_end.py`（新規）、`scripts/dev/long-horizon-pilot/test_driver_standin.py`
（(9) の試験 7 件と helper、`run_main` の `on_stop`、(8) の wall_limit の順の検査）、この記録。

## raw の読み方（op `open_waits_at_end`）

| 欄 | 値 |
|---|---|
| `end` | 試行の end（例外で end の前に抜けたら null） |
| `tasks` | 終端でない task（`status` が draft・ready・running・blocked・reviewing）の行。`waits` は `TaskWait` の配列（`kind` と欄。API の値のまま）、`latest_question` は最後の問い、`last_returned` は `{run_id, reason, outcome_text}` か null |
| `inbox` | `GET /api/v1/inbox/items?project=<案件>` の `items`（id・kind・title・task・links など、API の値のまま） |
| `error` | 読めなかった欄と理由（`tasks: <例外の型>: <理由>`）。読めたときは欄が無い |

## 試験（LLM 0。提出時の HEAD で実行）

守る不変条件: 試行の終わりに op `open_waits_at_end` がちょうど 1 行あり、`finish` では op `open_decisions_at_end` と op `end` の間、
例外の経路では `trial.stop()` の前に書かれる。値は偽の daemon の API の値と一致し（memory にしかない待ちも）、終端の task・他の案件の
task・他の案件の受信箱の件は入らない。API が答えなければ null と error。既存の試験で検出できない理由: どの試験も ops に
`open_waits_at_end` を求めず、(8) の op は一時 DB の決定の行だけを見ていた。例外の経路の記録は `trial.stop()` の後だった。

| 試験 | 場面 |
|---|---|
| `test_open_waits_at_end_achieved` | achieved。終端でない 4 件・受信箱 1 件（終端・他の案件は入らない。一覧は 2 件ずつの頁） |
| `test_open_waits_at_end_blocked_with_a_question_blocked_task` | blocked。問いで blocked の task の `latest_question` と返した理由、その問いの受信箱の件 |
| `test_open_waits_at_end_wall_limit_is_one_op_between_open_decisions_and_end` | wall_limit。op が 1 行で、ops の最後の 3 行が `open_decisions_at_end`・`open_waits_at_end`・`end` |
| `test_open_waits_at_end_memory_only_waits_are_the_api_values` | memory にしかない待ち（`capacity`・`review_awaiting_human`）を偽の API が返し、一時 DB が無くても写る |
| `test_open_waits_at_end_api_not_answering_records_null_and_the_error` | API が接続を拒む。`tasks`・`inbox` は null、`error` に理由、op `end` が最後 |
| `test_open_waits_at_end_exception_exit_writes_before_trial_stop` | end の前に `die` で `main` を抜ける。`trial.stop()` の時点で op があり、値は停止の前に読んだもの |
| `test_open_waits_at_end_once_and_end_last_when_main_exits_after_the_end` | blocked の後に `die` で `main` を抜けても 1 行のまま、op `end` が最後 |

(8) の `test_open_decisions_at_end_wall_limit` の順の検査は `steps[-2:] == [open_decisions_at_end, end]` から
`steps[-3:] == [open_decisions_at_end, open_waits_at_end, end]` に変えた（付記 D5 が間に新しい op を置く。op `open_decisions_at_end` が
op `end` の前にあり op `end` が最後、という元の条件はそのまま含む）。

| command | 結果 |
|---|---|
| 直す前（repro の commit）: `cd scripts/dev/long-horizon-pilot && python3 -I test_driver_standin.py` | exit 1。38 件中 8 件 FAIL（新しい 7 件と (8) の順の検査。どれも op `open_waits_at_end` が無い AssertionError） |
| 直した後: `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py` | exit 0、38 件 OK |
| `python3 -I scripts/dev/long-horizon-pilot/test_driver_usage.py`（変えていない） | exit 0、48 件 OK |
| 同じ dir の他の `test_*.py`（copy_goal_grader・pilot_budget・pilot_daemon・pilot_drain・pilot_effect・pilot_gate・stub_cos） | どれも exit 0 |
| `bash scripts/dev/test-affected.sh`（基準 `$CELERIS_WU_BASE`） | exit 0、508 秒。Rust の crate は対象外。long-horizon-pilot の単体試験・test-launcher-refusals.sh・check-no-pattern-kill.sh などが通る |
| `cargo clippy --workspace -- -D warnings` | exit 0（94 秒。Rust の変更は無い） |
| `cargo fmt --all -- --check` | exit 0 |
| `sh scripts/dev/progress-index.sh --check` | exit 0（`progress-index --check: ok`） |
| `sh "$CELERIS_WU_SCOPE_PATHS"` | 変更 path は上の 4 file だけ |

## 計画の範囲 check の修正と、この版での check の再実行（2026-12-16、run 01MA09PXFYFSY7C6RB2AQKK8YM）

止まった原因: 前の版の計画では、範囲 check（`"scope":true`）が許す path の正規表現に `scripts/dev/long-horizon-pilot/pilot_end.py` が
無かった。driver.py が 2000 行の閾値に達しているので、試行の終わりの記録の読み手をこの兄弟の module に置いたが、その check は
`out of scope: scripts/dev/long-horizon-pilot/pilot_end.py`（exit 1）で落ちた。成果の誤りではない。計画のこの版は、許す path に
`pilot_end.py`・`test_pilot_end.py` を足した（task の計画 `execution-plan.json` の unit open-waits の 4 つ目の check）。この run は成果の code を
作り直さず、変えたのはこの節と「変更」の commit の件名だけ。

この版の計画の check 4 件を、計画の JSON（unit open-waits の `checks`）から取り出した文字列のまま `sh -c` で流した。code は前の run の
fix の commit から変えていないので、提出時の HEAD の code で流したことになる。

| check（計画の順） | 結果 |
|---|---|
| 1. `python3 -I …/test_driver_standin.py -k open_waits_at_end && python3 -I …/test_driver_standin.py && python3 -I …/test_driver_usage.py` | exit 0（7 件 OK、38 件 OK、48 件 OK） |
| 2. 件名 `integrate wu/pivot-fix7 (phase pivot-fix7)` の commit と比べて `APPROVAL_SUBJECT =` の行が同じで、保護する file（check_outcome.py・oracle・fixtures・pilot_gate.py・approval-item5.json・test_driver_usage.py・goal-loop-eval）に差分が無い | exit 0（出力なし） |
| 3. `sh scripts/dev/progress-index.sh --check` | exit 0（`progress-index --check: ok`） |
| 4. 範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"` の path を許す正規表現に当てる） | exit 0（出力なし。変更 path は driver.py・pilot_end.py・test_driver_standin.py・この記録の 4 つ） |

あわせて流したもの:

| command | 結果 |
|---|---|
| 直す前の再現: `git archive <repro の commit> scripts tests` を `$TMPDIR` に展開し、`cd scripts/dev/long-horizon-pilot && python3 -I test_driver_standin.py` | exit 1。38 件中 8 件 FAIL（`open_waits_at_end_` の 7 件と (8) の `test_open_decisions_at_end_wall_limit`）。どれも op `open_waits_at_end` が無い AssertionError（`want one op open_waits_at_end, got [… 'open_decisions_at_end', 'end']` など）。試験の file は repro の commit と HEAD で同じ |
| `bash scripts/dev/test-affected.sh`（基準 `$CELERIS_WU_BASE`） | exit 0、292 秒。Rust の crate は対象外。check-no-pattern-kill.sh・long-horizon-pilot の単体試験・test-launcher-refusals.sh（7 件の拒否、cargo は起動しない）が通る |
| `cargo clippy --workspace -- -D warnings` | exit 0（60 秒。Rust の変更は無い） |
| `cargo fmt --all -- --check` | exit 0 |
| `wc -l scripts/dev/long-horizon-pilot/driver.py` | 2000 行（2000 を超えていない） |
| `git diff $CELERIS_WU_BASE HEAD -- scripts/dev/long-horizon-pilot/driver.py` で `collect_usage`・`APPROVAL_SUBJECT` を含む変更行を探す | 該当なし（grep exit 1） |

test-affected のログには `open_waits_at_end {"tasks": null, "inbox": null, "error": "tasks: AttributeError: 'Trial' object has no attribute 'base'; …"}`
の行が出る。`base`（daemon の URL）を持たない偽の Trial で試行の終わりを通す既存の試験が出す行で、API が読めないときは null と error を
書く、という想定どおりの動き。試験はどれも通る。

## celeris の範囲 check が起動できなかった件（run 01MA09PXFYFSY7C6RB2AQKK8YM の後、2026-12-16 20:57Z）

run 01MA09PXFYFSY7C6RB2AQKK8YM の done の後、celeris は check を 5 件走らせた。index 0〜2 と repo-health（index 4）は合格した。
範囲 check（index 3）だけが 61 ms で `exec failed: io error: No such file or directory (os error 2)`（exit なし）になり、WU は retry（1/2）になった。
check の中身が落ちたのではなく、`sh -c` の process を起動できなかった。

- 起動の失敗である根拠: `task_worker::LocalWorkspace::exec` は spawn の後に出力ログ（`work-unit-checks/open-waits/<attempt>-<index>.log`）を開く。
  この試みのログは `-0`〜`-2.log` だけで、`-3.log` が無い。前の版の計画で同じ範囲 check（index 2）が起動したときは
  `-2.log` に `out of scope:` の 58 バイトが残っている。
- 同じ cwd・env・`LocalWorkspace` で直前の 3 件は起動している。今の本番の current release（`~/.local/celeris/current` が指す release）の WU の check の経路
  （`dispatcher/work_units.rs::spawn_work_unit_checks` → `phase_integration::run_integration_checks` → `review::exec_check_outcome`）に、
  範囲 check（`scope: true`）だけの別の扱いは無い。
- spawn の ENOENT が出うる所は、`db_guard::apply` が掛ける `pre_exec`（`Plan::enter` の bind・tmpfs・read-only の remount・`chdir(cwd)`）と
  `sh` の exec。`Plan::enter` が ENOENT を許すのは、数えた後に消えた直下の子の bind（`bind_keep`、付記 2026-12-07）だけ。
  daemon の journal（20:57:15〜30Z）に、準備の失敗（`cannot prepare the read-only namespace`）の error の行は無い。
  どの system call が ENOENT を返したかは未確認。
- この WU の範囲（driver.py・pilot_end.py・試験・記録）からは直せない。`crates/task-worker/src/db_guard.rs` は高 risk の path class
  `sandbox` にあたる。

この run（01MA0BPCF8Q3WWJ9PP451AN2Y9）では code を変えず、同じ check を同じ cwd で流し直した（下の表）。

| command（計画の JSON の文字列のまま、提出時の HEAD） | 結果 |
|---|---|
| check 1（standin `-k open_waits_at_end`・standin・usage） | exit 0（7 件 OK、38 件 OK、48 件 OK） |
| check 2（`APPROVAL_SUBJECT` と保護する file） | exit 0 |
| check 3（`sh scripts/dev/progress-index.sh --check`） | exit 0（`progress-index --check: ok`） |
| check 4（範囲 check） | exit 0（出力なし） |

## 未解決事項

- `test-affected.sh` の long-horizon-pilot の節は `test_driver_standin.py` と `test_stub_cos.py` を走らせない（このWU の範囲外。下の提案 1）。
- 実 daemon の API の応答で op を確かめた試行はまだ無い（stub の手順は unit stub-e2e、runbook の読み方は closeout が足す）。

## 提案

1. `scripts/dev/test-affected.sh` の long-horizon-pilot の節に `test_driver_standin.py` と `test_stub_cos.py` を足す（代役と台本の CoS の
   試験が既定の検査で走らない）。
2. closeout の runbook の『流した後に見るもの』に、上の「raw の読み方」の表を足す（既存の条件は変えない）。
3. WU の check の spawn が `pre_exec` の ENOENT で落ちた場合に、どの system call と path かを判定文に残す（今は
   `exec failed: io error: No such file or directory` だけで、`db_guard::Plan::enter` のどの段か分からない。上の「celeris の範囲 check が
   起動できなかった件」。`crates/task-worker/src/db_guard.rs` は sandbox の class なので、この WU では触らない）。
