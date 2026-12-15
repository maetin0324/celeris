---
title: driver-end — driver が試行の終わりに開いている決定を raw の op open_decisions_at_end に残す
tasks: [01M9WPT84ZFPJFX1ZACGX82HNN]
status: done
completed: 2026-12-15
updated: 2026-12-15
---
# driver-end（WU、pivot-fix7）

結論: `scripts/dev/long-horizon-pilot/driver.py` は、試行の終わり（`finish`。end の種類 achieved・cancelled・blocked・quiet・wall_limit
によらない）に、案件の open の決定（key を問わない）を op `open_decisions_at_end` に 1 回だけ書く。`finish` では op `end` の直前に
書くので、op `end` は今までどおり ops の最後に来る。欄は `end` と `decisions`（各行 `id`・`key`・`question`・`needed_before`・`task_id`・
`origin`・`run_id`、作成順。無ければ `[]`）。一時 DB が読めない（file が無い・decisions の表が無い）ときは `decisions` を null にし、
`error` に理由を書く。end の前に例外（`die` の `SystemExit` を含む）で `main` を抜けた試行も、`main` の終わりで同じ op を書く
（`end` は null）。読み手は既存の `project_decisions`（`key=None` で key を問わない形を足し、行に `needed_before` を足した）と
`read_db` で、新しい SQL の読み手は作っていない。
新しい試験 6 件は直す前に落ち（exit 1）、直した後は通る（exit 0）。代役の照合（`APPROVAL_SUBJECT`・`strategy_v2_check`）、
`collect_usage`、`runs_after_end` の条件、`pilot_gate.py` は変えていない。実 LLM の run は起こしていない。本番には触れていない。
基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: driver は代役が答える key（`strategy-approve-v2`・`rejected`）の決定だけを読み、試行の終わりに開いていた他の決定を raw に
   書かなかった。一時 DB は試行の後に launcher（`long-horizon-pilot-llm.sh` の `cleanup`）が消す。そのため 7 回目の試行 2
   （下の「7 回目の raw の試行 2」）は phase waiting のまま wall_limit で終わり、何を待っていたかが読めなかった。
2. 責務 owner: 試行の終わりを決める `Trial.finish`（`wait_end` の全ての end が通る）と、例外で抜ける経路の `main`。
3. 既存の再利用先: `project_decisions`（案件の決定の読み手。question・raised_by を json から読む）、`read_db`（読み取り専用の接続）、
   `op`（ops と log の 1 行）、`standin_ops`（op の有無）。
4. 選択肢: (a) `finish` で書く（end の時点の決定。daemon は動いている）— 採用。(b) `after_end` の終わりや `collect` で書く — pause・
   mode off の後の状態になり、end の時点の待ちではなくなる。例外の経路も通らない。(c) 新しい SQL の読み手を足す — 規約 2
   （重複実装）に反する。
5. 新しい状態・分岐・fallback・port: `Trial.pid` のクラスの既定値 `None`（案件を作る前に例外で抜けた試行で op を書かない判定）。
   `project_decisions` の `key=None`（key を問わない）。DB が読めないときの op の `error` 欄（`sqlite3.Error` を op に書き、試行の end と
   `main` の後始末を止めない。open の決定が 0 件の `[]` と区別するため `decisions` は null）。切替 flag・互換分岐は無し。
6. 撤去対象: `root_rows`・`watch_events`・`serve_reach_records` の手書きの接続と close（`read_db` に置き換えた。挙動は同じ。
   repo-health の file の行の閾値 2000 に収めるため）。
7. 不変条件と試験: 下の「試験」の 6 件。既存の 5 つの試験 file も変えずに通る（`test_driver_usage.py` は変えていない）。

## 変更（commit の件名）

- `pivot-fix7 driver-end repro: open_decisions_at_end_ tests fail before the driver writes the op`
- `pivot-fix7 driver-end fix: write op open_decisions_at_end at every trial end and on exit`
- `pivot-fix7 driver-end record: trial 2 of the 7th raw and the before/after commands`
- `pivot-fix7 driver-end fix: write op open_decisions_at_end before op end, record an unreadable DB, leave test_driver_usage.py unchanged`
- `pivot-fix7 driver-end record: full trial digest, check fixes and the reruns`
- `pivot-fix7 driver-end record: do not write the bare trial id outside its digest`
- `pivot-fix7 driver-end record: checks at the submitted HEAD`

変えた file（`$CELERIS_WU_BASE` との差分）: `driver.py`（`project_decisions`・`Trial.pid`・`finish`・`note_open_decisions_at_end`・
`root_rows`・`root_rows_full`・`watch_events`・`serve_reach_records`・`main`）、`test_driver_standin.py`（試験 6 件と helper）、この記録。

### 前回の run の check の不合格と直し

前回の run（同じ WU）は done を返したが、計画の check が 2 つ落ちた。
- 記録の check（試行 2 の 16 桁の trial id を `grep -q` で探す）: exit 1。前回は進捗の索引の検査（`progress-index.sh --check` は 7〜40 桁の hex の語を
  commit の hash として読む）を避けるため trial id を 4 文字ごとに空白で区切って書いており、16 桁の文字列が記録に無かった。直し:
  trial id を sha256 の全桁（64 桁。40 桁を超えるので hash と読まれない。`agent-docs/guides/progress-files.md` の「digest を書くなら全桁」）
  で書いた。全桁は 16 桁の trial id をそのまま含む。
- 範囲の check: exit 1（`out of scope: scripts/dev/long-horizon-pilot/test_driver_usage.py`）。前回は `test_driver_usage.py` の fixture に
  decisions の表を足し、`t.ops[-1]` を読む試験を書き換えていた。直し: `test_driver_usage.py` を base に戻し、driver 側を既存の試験に
  合わせた。op を op `end` の直前に書き（`t.ops[-1]` は op `end` のまま）、decisions の表の無い DB では `error` を書いて止まらない
  （`test_driver_usage.py` の fake の DB は decisions の表を持たない）。

## 試験（LLM 0。提出時の HEAD で実行）

新しい試験（`test_driver_standin.py` の (8)）。守る不変条件: 試行の終わりに op `open_decisions_at_end` がちょうど 1 行あり、案件の
open の決定の id・key・question・needed_before・task_id（と origin・run_id）を持つ。答えた決定・他の案件の決定は入れない。DB が
読めなければ decisions は null で error がある。試験は op を書いた後に一時 DB の file を消してから op の中身を確かめる（DB を消す前に
self.ops に入っていることの確認）。既存の試験で検出できない理由: どの試験も ops に `open_decisions_at_end` を求めず、代役の読む
2 つの key 以外の決定を読んでいなかった。

| 試験 | end の種類 |
|---|---|
| `test_open_decisions_at_end_achieved` | achieved（open の決定 2 件） |
| `test_open_decisions_at_end_wall_limit` | wall_limit（op が op `end` の直前に来て、op `end` が最後） |
| `test_open_decisions_at_end_blocked_without_open_decisions_is_an_empty_list` | blocked（open の決定が無ければ `[]`） |
| `test_open_decisions_at_end_unreadable_db_records_the_error` | blocked（DB の file が無い。decisions は null、error に理由） |
| `test_open_decisions_at_end_daemon_exit_leaves_main_with_the_op` | 例外: `wait_end` の daemon の停止で `die` → `main` を抜ける（`end` は null） |
| `test_open_decisions_at_end_once_when_main_exits_after_the_end` | blocked の後に `die` で `main` を抜けても 1 行のまま |

| 時点 | command | 結果 |
|---|---|---|
| 直す前（`driver.py` を `git show "$CELERIS_WU_BASE":scripts/dev/long-horizon-pilot/driver.py` で base に戻し、試験は HEAD） | `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py -k open_decisions_at_end` | exit 1、Ran 6、FAILED (failures=6) |
| 直した後 | 同じ command | exit 0、Ran 6、OK |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py` | exit 0、Ran 31、OK |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_usage.py` | exit 0、Ran 48、OK（file は base のまま） |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_stub_cos.py` | exit 0、Ran 35、OK |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_pilot_gate.py` | exit 0、Ran 44、OK |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_copy_goal_grader.py` | exit 0、Ran 7、OK |

提出時の HEAD で実行した検査（この記録の 1 つ前の commit `pivot-fix7 driver-end record: do not write the bare trial id outside its
digest` の時点。後の commit はこの表を書き足すだけ）:

| command | 結果 |
|---|---|
| `bash scripts/dev/test-affected.sh` | exit 0（約 3 分 50 秒。repo-health verdict=pass・new 0・fail_grade 0。worsened 3 は optional の dup.* の warning で、campaign の crate など driver.py 以外の file。long-horizon-pilot の単体試験・test-git-seed・test-stub-reviewer・test-launcher-refusals が OK） |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy --workspace -- -D warnings` | exit 0 |
| `sh scripts/dev/progress-index.sh --check` | exit 0（`progress-index --check: ok`） |
| WU の check 1（記録に `open_decisions_at_end_`・試行 2 の trial id・`未確認` がある） | exit 0 |
| WU の check 2（範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の path が driver.py・test_driver_standin.py・pivot-fix7/ だけ） | exit 0（範囲外の path 無し） |

既存の試験の変更とその理由:
- `test_driver_standin.py` の `test_wait_end_without_strategy_v1_ends_blocked_at_once` は、前回の run で `note_open_decisions_at_end` を
  空にしていた。DB が読めないときに driver が op の `error` を書くようになったので、その差し替えを外し、base と同じ形に戻した。
- `test_driver_usage.py` は変えていない（base と同じ）。

repo-health の `size.responsibility-growth`（Python の file は全ての行を数え、閾値 2000）: base は 1996 行、HEAD は 1999 行。
`root_rows`・`watch_events`・`serve_reach_records` の手書きの接続を `read_db` にまとめて、追加の行を閾値の中に収めた。

守った条件の確認（`$CELERIS_WU_BASE` と比べた）: `strategy_v2_check`・`collect_usage`・`note_runs_after_end`・`runs_started_after`・
`serve_strategy_v2`・`usage_null_runs` の関数の本体は base と同じ（awk で取り出して sha256 を比べた）。`APPROVAL_SUBJECT` の行は同じ。
`pilot_gate.py`・`check_outcome.py`・`tests/fixtures/long-horizon`・`scripts/dev/goal-loop-eval` に差分は無い。

## task の waits を足さない理由

決定でない待ち（task の `waits`）は DB の表に無い。`task_ops::wait::task_waits`（`crates/task-ops/src/wait.rs`）が DB の待ち・計画の待ち・
人の gate（events）・daemon の memory から組み立てる値で、driver が DB から同じものを読むには Rust の規則を Python に写す必要がある
（重複実装）。そのため op に足していない。API の task の view（`crates/task-api/src/types.rs` の `waits`）なら daemon が動いている
end の時点で読めるので、提案 1 に書く。

## 7 回目の raw の試行 2

試行 2 の trial id は sha256("a9-pilot|C11|new|2") の先頭 16 桁で、全桁は
6f27c5afa15bb7ccc290505bdb12f3f70059d06ead6fe351479851b42d407c23。下の `<t2>` はこの先頭 16 桁（raw の file 名）。
試行 1 の trial id は sha256("a9-pilot|C11|new|1") の先頭 16 桁で、全桁は
eb0e3c7b6e54e246c3fae81120003d6de17f54c696408d59fe1c273e9532027e（下の `<t1>`）。
（16 桁だけを書くと、進捗の索引の検査が commit の hash として読んで落ちる。）

raw: `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-done-20261215T1104Z`。読んだ file は
`ops/<t2>.json`・`ops/C11-new-s2.log`・`trials/<t2>/`（dir。repo の写しだけで、goal-grader の dir は無い。`trials/<t2>.json` という
file は無い）・`facts/<t2>.json`。秒は試行の開始からの秒。

読めたこと:
- 試行: case C11・arm new・seed 2・harness config。案件 `01M9WF46TJYGY5H14Z6QBG6MQW`。end=wall_limit（7200.9 秒、`secs` 7200、
  `deadline_in` -0.9）、phase waiting、wall_secs 7206、end_utc 2026-12-15T11:04:23.224Z。root は 1 本で failed。goal_grader は空、
  reach_records 0、approvals 0。
- root の状態の移り（op state、driver が 1 秒ごとに読んだもの）: 5.6 秒 active・root 無し → 36.0 running → 54.3 reviewing → 55.3 ready
  → 65.5 running → 82.8 ready → 103.2 running → 120.5 failed → 121.5 phase waiting（root failed）。その後 end まで op state は無い
  （phase と root の状態は 7200.9 秒まで変わらなかった）。facts の root の statuses は ready・running・reviewing を 3 回繰り返して failed。
- root の review: 最後の review で検査の command が exit 1、reviewer の基準 0 は「not evaluated: a deterministic check failed」。
- controller の判断の記録の rule: `pc/outcome-open`・`pc/review-failed/strategy-replan`・`pc/review-failed/strategy-replan/waiting`。
  op after_off の `decisions_at_end` 3・`decisions_after` 3 はこの controller の判断の記録の数（`/controller/decisions`）で、task の
  決定（decisions の表）の数ではない。`pending_wakes` 0。
- run の起動（facts の invocations、`at` は起動の秒）: CoS 6 本（0・2・2・119・148・607 秒）、worker 7 本（35・65・102・185・362・392・
  565 秒）、reviewer 3 本（54・81・119 秒、cost 0.0）。root は 1 本なので、185〜565 秒の worker 4 本は root 以外の task の run。
  最後の起動は 607 秒の CoS run（cost_usd 0.2602517、output_tokens 4559、session_resumed true）で、その後 end まで新しい run の起動は
  無い。runs_after_end: end の後に始まった run は 0（task_runs `[]`・chat_runs `[]`、task_runs_total 10・chat_runs_total 6）。drain は
  待ち 0 秒・timed_out 0。
- 費用: usage の usd 1.64354、tokens 30512、cache_tokens 3215932、missing null。
- 代役: standin の answered 0・unanswered 0。ops に strategy_v2・strategy_v2_unanswered・rejected_unanswered が無いので、driver が
  読んだ間（およそ 1 秒ごと）に、key がちょうど `strategy-approve-v2` の open の決定と、key `rejected`（`rejected-<n>` を含む）の
  open の決定は無かった。phase は blocked にならなかったので `no_progress:` の問いは読んでいない。facts の questions（controller の
  人への問い）は空。cos_ops_rejected 2・cos_launch_rejected 0・cos_run_failures は空。
- 比較: 試行 1（`<t1>`）は 519.2 秒に op strategy_v2_unanswered（origin worker、reason question_names_no_v2_document）があり、問いの
  文は「…v2（strategy/c11-pilot/v2.json、sha256:…）…」で、`APPROVAL_SUBJECT` の `（sha256:` の形ではなかった。

未確認（一時 DB が消えて raw に無い）:
- 試行 2 の end の時点で開いていた決定の有無と中身（id・key・問い・needed_before・出した task）。`strategy-approve-v2` と
  `rejected` 以外の key の決定（例えば接尾辞つきの `strategy-approve-v2-2`）は driver が読んでいなかった。
- phase waiting（rule `pc/review-failed/strategy-replan/waiting`）が何を待っていたか。task の waits。
- 185〜565 秒の worker 4 本がどの task の run で、どう終わったか（v2 の文書を書いたか）。
- 607 秒の CoS run が何をしたか、いつ終わったか（facts の invocations は起動の秒だけを持つ）。cos_ops_rejected 2 の中身。

この WU の後の試行では、op `open_decisions_at_end` が end の時点の open の決定を raw の `ops/<trial>.json` に残す。

## 未解決事項

- 例外で `main` を抜けた試行は `collect` に届かないので `ops/<trial>.json` が書かれない。op は driver の stdout（log）に出るが、
  `op` は log の行を 200 文字で切り、launcher は失敗した試行の log を `tail -40` だけ stderr に出して作業 dir ごと消す。例外の経路では
  op の中身が一部しか残らない。
- stub の手順（`test-strategy-pivot-stub.sh`）での確認は、この WU では流していない（WU stub-e2e の担当）。

## 提案

1. task の waits を op に足すなら、end の時点（daemon が動いている）に API の task の view の `waits` を読む。DB から読むのは
   `task_ops::wait::task_waits` の重複になる。
2. 例外の経路の raw: driver が例外で抜けたときも ops を `ops/<trial>.json` に書くか、launcher が失敗した試行の log を `out/ops/` に
   写す。
