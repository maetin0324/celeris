---
title: pilot-loop / trial-cut — 壁時計で切られた stub・config-stub の試行を exit 0 で隠さず、試行の終わり方を出す
tasks: [01M991CERW11MWV2QSNN4GF27X]
status: done
updated: 2026-12-08
---
# pilot-loop / trial-cut（WU）

plan v4 の final review の条件 1（config-stub の new の C11 で `goal-grader/*/result.json` が reached）が 2 回とも `fs=[]` で落ちた件の修復。
基準は `$CELERIS_WU_BASE`。検査は提出時の HEAD で実行した。

## 結論
- driver.py は試行の終わり方 `end`（`achieved`・`cancelled`・`blocked`・`quiet`・`wall_limit`）を `ops/<trial>.json`（`end`・`phase`・`seed`）と
  facts（`end`）に書く。ops には step `end` の 1 行を書く（前の step `wall_limit` を置き換えた）。
- launcher（`scripts/dev/long-horizon-pilot-llm.sh`）は試行ごとに stderr へ
  `long-horizon-pilot-llm: trial <case> <arm> s<seed> end=<end> phase=<phase> roots=<statuses> wall=<秒> goal_grader=<o>:<result>,...` を出す。
  stub・config-stub で `end=wall_limit` の試行があれば、raw を書いて採点した後に exit 1。`--harness config` の停止の exit（3）は変えていない。
- 約 30 秒の空きの出所は `crates/task-api` の wake の coalesce（固定 30 秒）だった。owner は `crates/` にあり、この WU の範囲（`crates/` を変えない）の外なので
  直していない（下の「約 30 秒の空き」）。300 秒の既定も変えていない。
- 前の review の exit 100（`long_horizon_public_contract`）は再現しなかった（下の「fixtures と exit 100」）。
- run 1 の後の check 3 は、stub の C11 new の試行が `end=blocked phase=blocked roots=- wall=300` で終わって落ちた。原因は driver の setup にあり、
  戦略 v1 の setup の daemon を、案件の CoS chat run の途中で止めていた。driver は setup の daemon を止める前に CoS chat run の drain を待つように直した
  （下の「check 3 の不合格: setup の CoS chat run の切断」）。

## commit（件名）
- pilot-loop trial-cut: 試行の終わり方 end を ops・facts に書き、launcher が試行ごとの end の行を出して切られた模擬の試行を exit 1 にする
- pilot-loop trial-cut: ADR D4 の付記と進捗に原因・直した所・約 30 秒の空きの出所・check の結果を書く
- pilot-loop trial-cut: 戦略 v1 の setup の daemon を止める前に案件の CoS chat run の drain を待つ（check 3 の stub C11 new の blocked の修正）
- pilot-loop trial-cut: 進捗に check 3 の不合格の原因・SIGSTOP の再現・修正と提出時の HEAD の check 1〜6 の結果を書く

## 実装前 brief
1. 根本原因: driver の `wait_end` は共有の期限に当たると `drain.wall_limit_hit` を立てるだけで、launcher は試行の終わり方を見ずに exit 0 を返した。
   config-stub の試行が root の作成の前に切られると、goal-grader は無く、pilot-gate は unknown で、launcher は exit 0 になる（planner が
   `--max-wall-secs 15` で同じ出力を再現）。症状は受け入れ条件 1 の glob の `fs=[]` に出たが、原因は「切られた模擬の試行を合格の exit で返す」launcher と、
   終わり方を記録しない driver にある。
2. 責務 owner: 終わり方を決めるのは driver の `wait_end`。exit を決めるのは launcher。判定の読み手は `pilot_gate.py` の drain の検査。
3. 既存の再利用先: `wait_end` の 4 つの戻り口、`collect` の ops・facts の書き出し、launcher の `fail`、`pilot_gate.py` の drain の検査（unknown）。
4. 選択肢:
   - (a) driver が end を記録し、launcher が試行ごとの行を出して stub・config-stub の `wall_limit` を exit 1 にする（採用。切られた試行を確認の合格にしない）。
   - (b) launcher の 300 秒の既定を上げる（不採用。objective が禁止。切られた試行を隠したままになる）。
   - (c) 切られた時点で launcher が即座に落ちる（不採用。`test-pilot-drain.sh` の場面 (4) は切られた 2 本目の facts と pilot-gate を読む。raw を書いて採点した後に exit 1 にする）。
5. 新しい状態・分岐・fallback・port: facts・ops の欄 `end`（`drain.wall_limit_hit` を置き換える。下の 6）。launcher の分岐「stub・config-stub で `end=wall_limit` なら exit 1」。
   config では分岐しない（承認の上限で止まるのは pilot_budget.py の止める条件と gate の意味のまま）。
6. 撤去対象: facts の `drain.wall_limit_hit` と driver の `self.wall_limit_hit`、ops の step `wall_limit`（step `end` の `end=wall_limit` に置き換え）。
   `pilot_gate.py` は `facts.end == "wall_limit"` を読み、`test_pilot_gate.py`・`test-pilot-drain.sh` も `end` を読む。同じ状態を 2 か所に持たない。
7. 不変条件: 終わり方は END_VALUES のどれか 1 つで、ops と facts で同じ値。stub・config-stub の切られた試行は exit 1。config の停止の exit は変わらない。
   確かめる試験は `test_driver_usage.py` の `TrialEnd`（5 件）、`test_pilot_gate.py` の `test_wall_limit_end_is_unknown_even_without_open_runs`、
   `test-real-llm-entry.sh` の (6)、`test-pilot-drain.sh` の rc の検査。

## 約 30 秒の空き（root が running になるまで）
- 測った試行（直す前の HEAD、負荷の小さい host。`--harness config-stub --cases C11 --arms new`）: 試行 46 秒、command 全体 118 秒。ops の時刻（試行の開始からの秒）は
  `set_mode enabled` 3.6、次の `state`（root が running）33.9。
- 一時 daemon の log と一時 DB で見た出所: `POST …/controller/wake`（`pilot-start`）が `project_wakes` に入ったのが 09:06:03.219、controller の最初の判断
  （`pc/outcome-open`、root の起票）が 09:06:33.240 で、差は 30.02 秒。案件の状態の `coalesce_until` は wake の時刻 + 30 秒になる。
  API の wake は `crates/task-api/src/handlers/project_controller.rs` の `project_wake_ingest(…, 30, now())` と `project_wake_insert_tx(…, 30, now())`、
  人の操作の wake は `crates/task-api/src/human_epoch.rs` の `COALESCE_SECS = 30`（「API は daemon の設定を持たないので既定の値で畳む」）で、
  daemon の `[project_controller] coalesce_secs = 1`（pilot_daemon・driver の config）は効かない。`coalesce_until` は既に置いてあれば変わらない
  （`COALESCE(coalesce_until, ?)`）ので、直後に daemon が入れた setup の root_done の wake（coalesce 1 秒）でも縮まらない。
- 直したか: 直していない。owner は `crates/task-api`（API の wake の coalesce を daemon の設定から渡す）で、この WU の範囲（`crates/` を変えない）の外。
  driver・pilot_daemon.py の固定の待ちではない。driver の側で API の wake を使わない、DB に wake を直接書く、などの回避は owner の外の特例なので置かない。
  直した後の秒数は無い（試行は 46 秒のまま。この WU の後の check 1 も 46 秒）。
- 影響: config-stub・stub の試行は root の作成までに約 30 秒を使う。300 秒の既定に対しては余裕があるが、final review のように host が重いと
  切られうる。切られた試行は今回から exit 1 と `end=wall_limit` の行で見える。

## fixtures と exit 100
- 前の review の 1 回の test-affected の exit 100（`long_horizon_public_contract`、stderr に public/C11 の hash の表）は再現しなかった。
  この WU で stub・config-stub の試行（check 1・check 2）と python の試験（`scripts/dev/long-horizon-pilot/test_*.py`・`scripts/dev/goal-loop-eval/test_*.py`）を
  流した後、`git status --porcelain --ignored -- tests/fixtures/long-horizon` は空だった。fixtures に書く者は見つからなかった。
- 推測（未確認）: review-fix の前の task root には `grader/__pycache__` の pyc が残っていた（planner が消した）。hash の表は MANIFEST と fixtures の食い違いを
  出す形なので、その名残の可能性がある。final review の TMPDIR と log は残っておらず、確かめられない。未解決に書く。

## check 3 の不合格: setup の CoS chat run の切断
- 症状: run 1 の後の WU の check 3（`test-real-llm-entry.sh` の (1) の stub）で、C11 new の試行の行が
  `trial C11 new s1 end=blocked phase=blocked roots=- wall=300 goal_grader=-` だった。root は 1 つも起票されず、(3) の `negative.py` が
  `neg-lh-C11-s1: not a negative case (not_all_terminal)` で exit 2。同じ run の check 4（同じ stub の command）は `end=achieved wall=46`。
  workspace に残る check の log では、`test-real-llm-entry.sh` の 10 回のうち 1 回だけ落ちた。
- 原因: driver の `setup_strategy_v1` は、setup の task が done になると直ちに戻り、`deploy_ts` が setup の daemon を止めていた。setup の task の
  done・決定の問いと答えは、案件の CoS chat run を起こす（stub では 1 本 50 ms ほど）。停止の時に run が途中だと、試行の daemon が
  その run を `interrupted`（`orphan takeover; continuing in a new run`、`launched_at` あり、usage なし）にする。試行の daemon の controller は
  最初の評価で予算の guard `pc/guard/budget`（`usd_unknown`、`usd_unknown_runs=1`、severity `dangerous`）に当たり、root を起こさずに phase を
  `blocked` にする。試行の終わりの drain は usage の無い run を待ち続け、共有の期限（300 秒）まで待つ。host が重いと run が停止の時に
  途中である確率が上がる。
- 決定的な再現（SIGSTOP。CPU の負荷は掛けない）: 観測用の小さな script（repo に置かない）が一時 DB を読み取り専用で 20 ms ごとに読み、
  `pilot setup:` の task が done になった後に新しく起きた `stub_harness.py` の process を SIGSTOP し、8 秒後に SIGCONT する。
  command は `bash scripts/dev/long-horizon-pilot-llm.sh --harness stub --out <dir> --cases C11 --arms new --state-root <dir>`。
  - 直す前（trial-cut の 1 つ目の commit の HEAD）: SIGSTOP 2 件、`trial C11 new s1 end=blocked phase=blocked roots=- wall=300`。一時 DB の chat run の
    1 件が `interrupted`・usage なし、判断は `pc/guard/budget`（`usd_unknown`）の 1 行だけ。check 3 の失敗と同じ行。
  - 直した後: SIGSTOP 1 件、`trial C11 new s1 end=achieved phase=achieved roots=done wall=56 goal_grader=o1:reached`。ops の `strategy_v1` の
    `cos_drain` は `waited_secs` 10.0（SIGSTOP の 8 秒と静止の確認の 2 秒）。
- 直した所（owner は driver の setup）: `setup_strategy_v1` は task の done と承認を確かめた後、`settle_setup_cos` で案件の CoS chat run の drain を待つ。
  待ちは試行の終わりの drain と同じ `pilot_drain.drain` で、`run_drain` の読み取りを `drain_cos` に分けて両方から使う。共有の期限までに
  終わらなければ試行を失敗にする（usage の無い run を試行の daemon に持ち込まない）。ops の `strategy_v1` に `cos_drain`（待った秒数・読んだ回数）を書く。
  `crates/` の予算の guard（費用不明で止める）は変えていない（不変条件 `budget-unknown-cost-stops` のまま）。
- 試験: `test_driver_usage.py` の `SetupCosDrain` 2 件（終わった run だけなら通る、`interrupted`・usage なしの run が残れば試行を失敗にする）。

## check の結果（提出時の HEAD で実行）
計画の check 1〜6 を、3 つ目の commit（setup の CoS chat run の drain）の後の HEAD で流した。全て期待どおりの exit。
- check 1（受け入れ条件 1 と同じ config-stub の command）: exit 0。`trial C11 new s1 end=achieved phase=achieved roots=done wall=48 goal_grader=o1:reached`、
  glob `goal-grader/*/result.json` に reached がある。
- check 2（`--max-wall-secs 1` の config-stub C11 new）: launcher は exit 1、`trial C11 new s1 end=wall_limit phase=- roots=- wall=9 goal_grader=-`。
  検査の式は exit 0。
- check 3: exit 0（403 秒）。`test-real-llm-entry.sh` は (1)〜(6) が OK（(1) の 6 試行は new が achieved、old.passive が quiet。(6) は exit 1 と
  `end=wall_limit`、ops と facts の end が wall_limit）。`scripts/dev/long-horizon-pilot/test_*.py`（`test_driver_usage.py` 31 件。`TrialEnd` 5 件と
  `SetupCosDrain` 2 件を足した）と `scripts/dev/goal-loop-eval/test_*.py` は全て exit 0。その後の fixtures の `git status --porcelain --ignored` は空。
  `long_horizon_public_contract` は 14 件 pass。
- check 4（受け入れ条件 0 と同じ stub の command）: exit 0。6 試行の行は check 3 の (1) と同じ形（C11 new wall=48、C06 new wall=103、C10 new wall=43）。
  pilot-gate は verdict=fail・g7=pending（stub の gate で、exit には効かない。前の review の条件 0 と同じ）。
- check 5: `bash scripts/dev/test-affected.sh` exit 0（226 秒。pilot の単体試験・test-launcher-refusals など）、`cargo clippy --workspace -- -D warnings` exit 0、
  `cargo fmt --all -- --check` exit 0、grader・patterns.py・grader_input.py の `git diff --quiet` exit 0、`check-doc-links.sh`・`check-adr-numbers.sh`（493 files）・
  `progress-index.sh --check` は ok。
- check 6（範囲）: 範囲外の path 0 件。
- 全ての試行と試験の後も、fixtures の `git status --porcelain --ignored -- tests/fixtures/long-horizon` は空。

## 未解決
- 約 30 秒の空きの owner の修復（`crates/task-api` の API の wake の coalesce を daemon の `[project_controller] coalesce_secs` から渡す）はしていない（範囲外）。
- 前の review の exit 100 の原因は未確認（再現しない）。
- setup の CoS chat run の切断の修正は、SIGSTOP の再現（直す前後 1 回ずつ）と単体試験で確かめた。負荷の下の頻度（前は 10 回に 1 回）が 0 になったかは、
  回数を流していないので未確認。
- `test-pilot-drain.sh`（release gate の `test-long-horizon-pilot.sh` が流す。約数分）は rc の検査を `end=wall_limit` に合わせて直したが、この WU では流していない。

## 提案
- `crates/task-api` の `POST …/controller/wake` と人の操作の wake（`human_epoch.rs` の `COALESCE_SECS`）が daemon の `[project_controller] coalesce_secs` を使うようにする
  （API の状態に設定を渡す）。pilot の試行は約 30 秒短くなり、本番でも設定と API の挙動が一致する。後の task で、範囲は `crates/task-api` と `crates/celeris` の配線。
