---
title: repro-end — 再現の試験 strategy_rewrite_end_（試行の end の後の run と drain。直す前に落ちる）
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# repro-end（WU、pivot-fix4）

結論: 付記 2026-12-11（pivot-fix4）D5 の再現の試験 4 件を `scripts/dev/long-horizon-pilot/test_driver_usage.py` の class
`StrategyRewriteEnd` に足した。今の code（driver.py・pilot_drain.py を直す前）で 3 件が assert で落ちる（exit 1、`FAILED (failures=3)`）。
残る 1 件は不変条件 (3)（collect_usage の数え方を変えない）の守りで、今の code でも通る。本体（driver.py・pilot_drain.py）は直していない
（直すのは leaf fix-end）。LLM・daemon は使っていない。実 LLM は流していない。本番に触れていない。

基準は `$CELERIS_WU_BASE`（task の branch の先端）。

## 置き場所
- `test_driver_usage.py` に置いた（新しい file にしなかった）。`scripts/dev/test-affected.sh` の long-horizon-pilot の節は試験の file を
  名前で並べており（`test_driver_usage.py` を含む）、新しい file は test-affected で走らない。直した後も test-affected で走るようにした。
- 既存の試験・helper（`db`・`u`・`secs`・`fake_trial_db`）は変えていない。`fake_trial_db` の `runs` には `status` の列が無いので、
  この class は本物の列（`crates/task-core/migrations/0026_execution.sql` の `runs`）を写した自前の一時 SQLite を作る。

## 足した試験（class `StrategyRewriteEnd`）
仕掛け: `Trial.__new__` で試行を作り、`api` を偽の API（呼び出しの順と token を記録。`POST /api/v1/projects/P1/pause` だけが偽の
dispatcher を止める）、`stop` を「止めた時刻と、終わっていない・usage の無い案件の run（setup を除く）を覚える」関数に差し替える。
時計は `driver.time` と `pilot_drain.drain` の `now`・`sleep` に注入した仮想の時計。仮想の時計が進むたびに timeline の DB の書き込みを当て、
偽の dispatcher は案件が pause されていなければ ready の task に worker の run を起こす（mode off では止めない。raw と同じ）。
driver の手順は wait_end が end を記録した後と同じ `finish("blocked", "blocked")` → `after_end()` を流す。欠けは全部集めてから 1 回の
assert で落とす（直す前の失敗の出力に全部の欠けが出る）。

| 試験 | 守る不変条件 | 直す前 |
|---|---|---|
| `test_strategy_rewrite_end_pause_comes_first_and_no_run_starts_after_end` | (1) end の後、after_end の最初の操作（end の後の wake・mode off・drain より前）で `POST /api/v1/projects/{id}/pause` を人の token で 1 回呼び、op `pause_after_end`（`status`）を書く。op の順は `end`→`pause_after_end`→`wake_after_end`→`set_mode`→`wake_after_off`→`after_off`→`drain`（wake の検査は pause の後もそのまま流す）。end の後に新しい run が起きず、停止の時に切られる run が無い | FAIL |
| `test_strategy_rewrite_end_drain_waits_for_a_worker_run_running_at_end` | (2) end の時点で走る案件の task の worker の run（40 秒で終わり、45 秒に usage が書かれる）を drain が待ってから止める。setup の task と他の案件の終わっていない run は待たない（drain の `timed_out` が空） | FAIL |
| `test_strategy_rewrite_end_a_run_left_at_the_deadline_is_listed_as_timed_out` | (2) 共有の期限（end の 20 秒後）を過ぎても終わらない task の run は drain の `timed_out`（op `drain` にも）に出る。期限を超えて待たない | FAIL |
| `test_strategy_rewrite_end_collect_usage_still_counts_a_cut_run_as_usd_missing` | (3) raw の 864 秒の run の usage（`cost_usd` が無い）を collect_usage は今どおり `usd_missing:1`・tokens null に数える（直しで 0 として足さない） | ok（守り） |

既存の試験で検出できない理由（class の doc comment に書いた）: `test_pilot_drain.py` は drain の関数に chat run の行だけを入れ、
`SetupCosDrain` は setup の chat run だけを見る。after_end の手順（wake・mode off・drain・停止の順）を流し、end の後に dispatcher が起こす
run と end の時点で走る task の run を入れた試験が無かった。raw（記録 [adr.md](adr.md) の 7）の順: end 848.7 秒、mode off 851.8 秒、
864 秒に worker の run、drain 854.8〜881.9 秒は CoS の chat run だけを待って終わり、停止で run が切られて `usd_missing:1`。
試験の 1 件目は同じ順（CoS の chat run が end の 31 秒後に終わる、文書 task は ready で end の 15 秒後に dispatcher が拾う）を仮想の秒で置いた。

## 直す前の失敗の要点（提出時の HEAD で実行）
`python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_driver_usage.py -v -k test_strategy_rewrite_end_`:
**exit 1**、`Ran 4 tests`、`FAILED (failures=3)`。assert の要点:
- `pause_comes_first_and_no_run_starts_after_end`: `POST /api/v1/projects/P1/pause was called 0 times (want 1)`（呼び出しは
  decisions の GET → wake の POST（end+0 秒）→ controller の GET・PUT（mode off、end+3 秒）→ wake の POST → GET だけ）、
  `op order ['end', 'wake_after_end', 'set_mode', 'wake_after_off', 'after_off', 'drain'] != [... 'pause_after_end' ...]`、
  `no op pause_after_end with a status`、`runs started after end (end + secs, task): [(15.0, 'DOC')]`、
  `the daemon stopped at end+33.0s with unsettled runs ['w-DOC']`。raw と同じく、end の後に起きた run が drain の後の停止で切られる。
- `drain_waits_for_a_worker_run_running_at_end`: `the daemon stopped at end+8.0s with unsettled runs ['w1']`、
  `stopped at end+8.0s, before w1's usage was written (end+45s)`。drain は chat run が無いので settle の 2 秒で終わる。
- `a_run_left_at_the_deadline_is_listed_as_timed_out`: `drain timed_out [] lacks the unfinished worker run w1`。
- 出力の全文は run の成果物 `repro-end-before.log`（artifacts。repo には置かない）。

## 試験が直しで通ることの確かめ（commit していない）
D5 の形の最小の直しを作業 tree の `driver.py` に一時的に当て（`after_end` の最初で `api_status("POST", ".../pause")` と op
`pause_after_end`、`drain_cos` の pending に案件の task の `runs` のうち `finished_at` か `usage_json` の無い行（setup の task を除く）を足す）、
`test_driver_usage.py` を流した: 足した 4 件は通った。同じ一時の直しでは既存の `SetupCosDrain` の 2 件が ERROR になった（`settle_setup_cos` も
`drain_cos` を使い、その試験の一時 DB には `runs`・`tasks` の表も `setup_tasks` も無い）。確かめた後 `git checkout -- driver.py` で戻した。
leaf fix-end への申し送り: task の run を待つのは試行の終わりの drain（`run_drain`）の経路に置くか、`settle_setup_cos` の既存の試験を
変えずに通る形にする（既存の試験はそのまま。不変条件 (3)）。

## 実行した command（提出時の HEAD で実行）
1. `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_driver_usage.py -v -k test_strategy_rewrite_end_`: exit 1、
   `Ran 4 tests`、`FAILED (failures=3)`（上の要点）。
2. `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_driver_usage.py -v`: exit 1、`Ran 43 tests`、`FAILED (failures=3)`。
   落ちたのは足した 3 件だけで、既存の 39 件と守りの 1 件は ok。
3. 一時の直しを当てた `test_driver_usage.py`: exit 1、`Ran 43 tests`、`FAILED (errors=2)`（`SetupCosDrain` の 2 件だけ。足した 4 件は ok）。戻した後
   `git status --short` は `test_driver_usage.py` だけ。
4. `bash scripts/dev/test-affected.sh`: **exit 1**。check-health の試験（`Ran 126 tests` OK）・required rules の 7 件・
   `check-no-pattern-kill.sh` は通り、long-horizon-pilot の節の `test_driver_usage.py` で足した 3 件が落ちて止まった（`Ran 43 tests`、
   `FAILED (failures=3)`。再現の試験が直す前に落ちる、という期待どおりの失敗）。同じ節の後の file（`test_pilot_gate.py` など）は 5 で流した。
5. `python3 -I -W ignore::ResourceWarning -m unittest discover -s scripts/dev/long-horizon-pilot -p 'test_*.py'`: exit 1、`Ran 207 tests`、
   `FAILED (failures=3)`。落ちたのは足した 3 件だけ。
6. `cargo fmt --all -- --check`: exit 0。`cargo clippy --workspace -- -D warnings`: exit 0（Rust は変えていない）。
7. `sh scripts/dev/progress-index.sh --check`: exit 0（`progress-index --check: ok`）。

## 変えていないもの
driver.py・pilot_drain.py（直すのは fix-end）、C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・goal-loop-eval・評価器の prompt・rubric・
`approval-item5.json`、既存の試験。

## 未解決事項
- raw の 864 秒の run の task id・run id は raw に無く未確認（[adr.md](adr.md) の 7）。試験は文書 task（ready に戻った task）と置いた。
- pause の応答の形（`POST /api/v1/projects/{id}/pause` の body）は試験では使わない。人の token で 403・409 になる場合の扱いは fix-end が決める（付記 D5）。
