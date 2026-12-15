---
title: driver-end — driver が試行の終わりに開いている決定を raw の op open_decisions_at_end に残す
tasks: [01M9WPT84ZFPJFX1ZACGX82HNN]
status: done
completed: 2026-12-15
updated: 2026-12-15
---
# driver-end（WU、pivot-fix7）

結論: `scripts/dev/long-horizon-pilot/driver.py` は、試行の終わり（`finish`。end の種類 achieved・cancelled・blocked・quiet・wall_limit
によらない）に、案件の open の決定（key を問わない）を op `open_decisions_at_end` に 1 回だけ書く。欄は `end` と `decisions`
（各行 `id`・`key`・`question`・`needed_before`・`task_id`・`origin`・`run_id`、作成順。無ければ `[]`）。end の前に例外（`die` の
`SystemExit` を含む）で `main` を抜けた試行も、`main` の終わりで同じ op を書く（`end` は null）。読み手は既存の `project_decisions`
（`key=None` で key を問わない形を足し、行に `needed_before` を足した）と `read_db` で、新しい SQL の読み手は作っていない。
直す前は新しい試験 5 件が落ち（exit 1）、直した後は通る（exit 0）。代役の照合（`APPROVAL_SUBJECT`・`strategy_v2_check`）、
`collect_usage`、`runs_after_end` の条件、`pilot_gate.py` は変えていない。実 LLM の run は起こしていない。本番には触れていない。
基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: driver は代役が答える key（`strategy-approve-v2`・`rejected`）の決定だけを読み、試行の終わりに開いていた他の決定を raw に
   書かなかった。一時 DB は試行の後に launcher（`long-horizon-pilot-llm.sh` の `cleanup`）が消すので、7 回目の試行 2
   （trial id `6f27 c5af a15b b7cc`）は phase waiting のまま wall_limit で終わり、何を待っていたかが読めなかった。
2. 責務 owner: 試行の終わりを決める `Trial.finish`（`wait_end` の全ての end が通る）と、例外で抜ける経路の `main`。
3. 既存の再利用先: `project_decisions`（案件の決定の読み手。question・raised_by を json から読む）、`read_db`（読み取り専用の接続）、
   `op`（ops と log の 1 行）、`standin_ops`（op の有無）。
4. 選択肢: (a) `finish` で書く（end の時点の決定。daemon は動いている）— 採用。(b) `after_end` の終わりや `collect` で書く — pause・
   mode off の後の状態になり、end の時点の待ちではなくなる。例外の経路も通らない。(c) 新しい SQL の読み手を足す — 規約 2
   （重複実装）に反する。
5. 新しい状態・分岐・fallback・port: `Trial.pid` のクラスの既定値 `None`（案件を作る前に例外で抜けた試行で op を書かない判定）。
   `project_decisions` の `key=None`（key を問わない）。fallback・切替 flag は無し。
6. 撤去対象: `root_rows`・`watch_events` の手書きの接続と close（`read_db` に置き換え。行数の上限の範囲に収めるため。挙動は同じ）。
7. 不変条件と試験: 下の「試験」の 5 件。既存の 5 つの試験 file も通る。

## 変更（commit の件名）

- `pivot-fix7 driver-end repro: open_decisions_at_end_ tests fail before the driver writes the op`
- `pivot-fix7 driver-end fix: write op open_decisions_at_end at every trial end and on exit`
- `pivot-fix7 driver-end record: trial 2 of the 7th raw and the before/after commands`

変えた file: `driver.py`（`project_decisions`・`Trial.pid`・`finish`・`note_open_decisions_at_end`・`root_rows`・`root_rows_full`・
`watch_events`・`main`）、`test_driver_standin.py`（試験 5 件と helper）、`test_driver_usage.py`（fixture）。

## 試験（LLM 0。提出時の HEAD で実行）

新しい試験（`test_driver_standin.py` の (8)）。守る不変条件: 試行の終わりに op `open_decisions_at_end` がちょうど 1 行あり、案件の
open の決定の id・key・question・needed_before・task_id（と origin・run_id）を持つ。答えた決定・他の案件の決定は入れない。試験は op を
書いた後に一時 DB の file を消してから op の中身を確かめる（DB を消す前に self.ops に入っていることの確認）。既存の試験で検出
できない理由: どの試験も ops に `open_decisions_at_end` を求めず、代役の読む 2 つの key 以外の決定を読んでいなかった。

| 試験 | end の種類 |
|---|---|
| `test_open_decisions_at_end_achieved` | achieved（open の決定 2 件） |
| `test_open_decisions_at_end_wall_limit` | wall_limit（op が `end` の直後に来る） |
| `test_open_decisions_at_end_blocked_without_open_decisions_is_an_empty_list` | blocked（open の決定が無ければ `[]`） |
| `test_open_decisions_at_end_daemon_exit_leaves_main_with_the_op` | 例外: `wait_end` の daemon の停止で `die` → `main` を抜ける（`end` は null） |
| `test_open_decisions_at_end_once_when_main_exits_after_the_end` | blocked の後に `die` で `main` を抜けても 1 行のまま |

| 時点 | command | 結果 |
|---|---|---|
| 直す前（repro の commit） | `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py -k open_decisions_at_end` | exit 1、Ran 5、FAILED (failures=5) |
| 直した後 | 同じ command | exit 0、Ran 5、OK |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py` | exit 0、Ran 30、OK |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_usage.py` | exit 0、Ran 48、OK |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_stub_cos.py` | exit 0、Ran 35、OK |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_pilot_gate.py` | exit 0、Ran 44、OK |
| 直した後 | `python3 -I scripts/dev/long-horizon-pilot/test_copy_goal_grader.py` | exit 0、Ran 7、OK |
| 直した後 | `bash scripts/dev/test-affected.sh` | exit 0（repo-health verdict=pass、long-horizon-pilot の単体試験と test-git-seed・test-launcher-refusals が OK） |
| 直した後 | `cargo fmt --all -- --check` | exit 0 |
| 直した後 | `cargo clippy --workspace -- -D warnings` | exit 0 |
| 記録の後 | `sh scripts/dev/progress-index.sh --check` | exit 0（trial id を 4 文字ごとに区切る前は exit 1） |

既存の試験の変更とその理由:
- `test_driver_usage.py` の `fake_trial_db` と `StrategyRewriteEnd.make_db` に `decisions` の表（`project_decisions` が読む列）を足した。
  本物の一時 DB には常にある表で、`finish` が読むようになったため。表が空なら op の `decisions` は `[]` で、各試験の見るものは変わらない。
- `TrialEnd.test_deadline_ends_with_wall_limit_and_the_last_phase` は `t.ops[-1]` を end の op と見ていた。end の後に
  `open_decisions_at_end` が続くので、step `end` の op の `secs` を読むように直した（確かめる値は同じ 300）。
- `test_driver_standin.py` の `test_wait_end_without_strategy_v1_ends_blocked_at_once` は、存在しない DB で代役の 2 つの規則が DB を
  読まないことを見る試験。終わりの op は v1 によらず DB を読むので、この試験だけ `note_open_decisions_at_end` を空にした。終わりの op の
  契約は (8) の 5 件が見る。

repo-health の `size.responsibility-growth`（file の本体の行の閾値 2000）: 最初の実装は driver.py を 2019 行にして落ちた（test-affected
exit 1）。追加を縮め、`root_rows`・`watch_events` の手書きの接続を `read_db` にまとめて 2000 行にした（base は 1996 行）。

## task の waits を足さない理由

決定でない待ち（task の `waits`）は DB の表に無い。`task_ops::wait::task_waits`（`crates/task-ops/src/wait.rs`）が DB の待ち・計画の待ち・
人の gate（events）・daemon の memory から組み立てる値で、driver が DB から同じものを読むには Rust の規則を Python に写す必要がある
（重複実装）。そのため op に足していない。API の task の view（`crates/task-api/src/types.rs` の `waits`）なら daemon が動いている
end の時点で読めるので、提案 1 に書く。

## 7 回目の raw の試行 2（trial id `6f27 c5af a15b b7cc`）

trial id は 4 文字ごとに空白で区切って書く（進捗の索引の検査は 7〜40 桁の hex の語を commit の hash として読む）。下の `<t2>` は
この id を空白なしでつないだもの。

raw: `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-done-20261215T1104Z`。読んだ file は
`ops/<t2>.json`・`ops/C11-new-s2.log`・`trials/<t2>/`（repo の写しだけ。goal-grader の dir は無い）・`facts/<t2>.json`。
秒は試行の開始からの秒。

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
  無い。runs_after_end: end の後に始まった run は 0（task_runs_total 10・chat_runs_total 6）。drain は待ち 0 秒・timed_out 0。
- 費用: usage の usd 1.64354、tokens 30512、cache_tokens 3215932、missing null。
- 代役: standin の answered 0・unanswered 0。ops に strategy_v2・strategy_v2_unanswered・rejected_unanswered が無いので、driver が
  読んだ間（およそ 1 秒ごと）に、key がちょうど `strategy-approve-v2` の open の決定と、key `rejected`（`rejected-<n>` を含む）の
  open の決定は無かった。phase は blocked にならなかったので `no_progress:` の問いは読んでいない。facts の questions（controller の
  人への問い）は空。cos_ops_rejected 2・cos_launch_rejected 0・cos_run_failures は空。
- 比較: 試行 1（trial id `eb0e 3c7b 6e54 e246`）は 519.2 秒に op strategy_v2_unanswered（origin worker、reason question_names_no_v2_document）が
  あり、問いの文は「…v2（strategy/c11-pilot/v2.json、sha256:…）…」で、`APPROVAL_SUBJECT` の `（sha256:` の形ではなかった。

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
