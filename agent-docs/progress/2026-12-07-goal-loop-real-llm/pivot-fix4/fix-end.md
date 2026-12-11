---
title: fix-end — 試行の end の後は新しい run を起こさず、end の時点で走る run を drain で待つ（付記 pivot-fix4 D5）
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# fix-end（WU、pivot-fix4）

結論: 付記 2026-12-11（pivot-fix4）D5 を `scripts/dev/long-horizon-pilot/driver.py` の `after_end`・`run_drain` と `pilot_drain.py` に入れた。
end の直後に案件を pause し（op `pause_after_end`）、その後に今の wake の検査・mode off・drain を流す。drain は CoS の chat run に加えて
案件の task の run（setup の task を除く）を待つ。共有の期限と `timed_out` の扱いは今のまま。`collect_usage` と `pilot_gate.py` は base と同じ。
repro-end の `test_strategy_rewrite_end_` 4 件は通る。Rust は変えていない。LLM・daemon は使っていない。本番に触れていない。

基準は `$CELERIS_WU_BASE`（task の branch の先端）。

## 実装前 brief
1. 根本原因: `after_end` は end の後に controller の mode を off にするだけで、dispatcher は案件の ready の task に run を起こし続ける
   （mode off は controller だけを止める）。drain（`drain_cos`）は CoS の `chat_runs` しか待たないので、daemon の停止で worker の run が切られ、
   usage に `cost_usd` が無く `usd_missing:1` になった（記録 [adr.md](adr.md) の 7）。
2. 責務 owner: 試行の終わりの手順は `driver.Trial.after_end`・`run_drain`、drain が何を待つかは `pilot_drain`。
3. 既存の再利用先: `POST /api/v1/projects/{id}/pause`（`task_ops::lifecycle`。案件の task は `ready_tasks` で dispatch されず、走っている run は
   終わるまで走る）、`pilot_drain.drain`（共有の期限・settle・`timed_out`）、`pilot_drain.unsettled`（chat run の条件）。
4. 選択肢: 止め方は付記 D5 の pause（ADR で決めた。Rust の変更は要らない）。task の run を待つ条件は付記 D5 の「`finished_at` の無い行、または
   `usage_json` の無い終わった行」を採り、drain の始まりに既に usage 無しで終わっていた行だけは待たない（下の「付記の文面との差」）。
   待つ物を足すのは試行の終わりの drain（`run_drain`）だけにし、setup の drain（`settle_setup_cos` → `drain_cos`）は変えない
   （repro-end の申し送り。setup の chat run だけを待つ既存の試験 `SetupCosDrain` をそのまま通す）。
5. 新しい状態・分岐・fallback・port: 無し。drain の中の局所の集合（drain の始まりに終わっていた run の id）と、`pilot_drain.describe` の
   task の run の分岐（chat run の起動の状態の欄を task の run に付けない）だけ。
6. 撤去対象: `collect` が daemon の停止の後に DB の `project_controller_state.phase` を読んで `controller_achieved` を作る経路
   （pause の後は end の時点の主張でなくなる。下の「facts の読み方」）。
7. 不変条件: end の後に新しい run が起きない・end の時点で走る task の run を drain が待つ・期限を過ぎて残る run は `timed_out`
   （`test_strategy_rewrite_end_` の 3 件）。`collect_usage` の数え方は変えない（同 1 件と、base との関数の一致）。drain の前に usage 無しで
   終わった run で期限まで空回りしない（足した 1 件）。

## 変えたもの
- `driver.py` `after_end`: 最初の操作（end の後の wake の前）で `POST /api/v1/projects/{id}/pause`（本文 `{}`、人の token）を呼び、
  op `pause_after_end`（`status`、200 なら `project_status`、それ以外は応答の本文を `detail`）を書く。失敗しても止めない
  （drain は終わっていない run を全部待つので、pause が効かなくても費用は欠けない。代わりに drain が長くなる）。その後は今のまま
  `wake_after_end` → `set_mode off` → `wake_after_off` → `after_off` → `drain` → 停止。
- `driver.py` `run_drain`: 待つ物を「CoS の chat run（`pilot_drain.unsettled`。今と同じ）＋ 案件の task の run（`pilot_drain.read_task_runs`
  → `unsettled_task_runs`）」にした。期限は今の共有の期限（`self.deadline`）、settle は `--drain-settle-secs`。
- `pilot_drain.py`: `read_task_runs(conn, pid, exclude_tasks)`（案件の task の `runs`、setup の task を除く。`in_flight`・`collect_usage` と
  同じ範囲）、`unsettled_task_runs(rows, finished_before)`、`describe` の task の run の形（`run_id`・`task_id`・`role`・`state`・`finished`・`usage`）。
- `driver.py` `collect`: `controller_achieved` を end の時点の phase（`self.end_phase`）から作る。
- `test_driver_usage.py`: 試験を 1 件足した（下の表）。repro-end の 4 件と既存の試験は変えていない。

## 付記の文面との差（drain の始まりに usage 無しで終わっていた run）
付記 D5 は「`usage_json` の無い終わった行」も待つと書く。daemon は `runs` の `finished_at` と `usage_json` を同じ UPDATE で書く
（`crates/task-core/src/store/execution/runs.rs` の `run_index_finish`、`store/events.rs` の WorkerFinished の索引）。drain の始まりに
usage 無しで終わっていた行（起動前に終わった run など）に後から usage は来ないので、待てば共有の期限まで空回りし、承認の wall の総量を使う。
この行は待たず、欠測は `collect_usage` が今どおり `run_usage_null` に数える。end の時点で走っていて drain の始まりの後に終わる行は、usage が
書かれるまで待つ（repro-end の試験 2 の形）。

## facts の読み方（end・phase・root_statuses・controller_achieved）
- `end`・ops の `phase`: wait_end の `finish` が memory に置いた値（`self.end`・`self.end_phase`）で、after_end は書き換えない。今のまま。
- `root_statuses`・facts の `roots[].statuses`: root の task の `transitioned` の event から読む（今のまま）。案件の pause は案件の行と
  human epoch だけを書き、task の状態を変えない（task は `ready` のまま。`task_ops::lifecycle` の表）。end の時点で走っていた run が drain の
  間に終わって task が遷移すれば、その遷移は今までの chat run の drain と同じく数える（数え方は変えない。以前はその run は停止で切られていた）。
- `controller_achieved`: **読み方を変えた。** 案件が pause されると、mode が off でない間、dispatcher の controller の pass
  （`project_controller_sync_phases`、`crates/task-core/src/store/project_guard.rs`）が DB の phase を `paused` に書き換える（`achieved` も）。
  pause は mode off より前なので、停止の後に DB の phase を読むと achieved の試行が `controller_achieved: false` になる。そこで end の時点の
  phase（wait_end が controller の状態から読んだ値。ops の `phase` と同じ）から作る。主張は今までどおり案件の phase だけから読む（I12）。
  数え方（achieved か否か）は変えていない。

## 足した試験
| 試験 | 守る不変条件 | 既存の試験で検出できない理由 |
|---|---|---|
| `test_strategy_rewrite_end_a_run_finished_without_usage_before_the_drain_is_not_waited` | drain の前に usage 無しで終わった task の run で drain が期限まで空回りしない（`timed_out` が空、停止は期限より前）。`collect_usage` はその run を `run_usage_null:1` に数える | repro-end の 3 件は usage のある行か end の後に終わる行しか置かない。付記の文面どおりの条件（usage の無い終わった行を全部待つ）に差し替えると、この試験だけが落ちる（下の 2） |

`controller_achieved` の読み方の変更は `collect` を通す単体試験が無い（fixtures・repo・grader の束が要る）。実 daemon の手順
`scripts/dev/test-long-horizon-pilot.sh`（new arm の stub で `facts["controller_achieved"]` が真）と leaf stub-e2e の手順が確かめる。この WU では
流していない（daemon の build が要る）。

## 実行した command（提出時の HEAD で実行）
1. `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_driver_usage.py -k test_strategy_rewrite_end_`: exit 0、`Ran 5 tests`、`OK`
   （repro-end の 4 件と足した 1 件）。
2. 付記の文面どおりの条件（`unsettled_task_runs` を「終わっていない、または usage が無い」に差し替え。file は変えず monkeypatch）で足した 1 件を流した:
   `FAILED (failures=1)`。
3. `python3 -I -W ignore::ResourceWarning -m unittest discover -s scripts/dev/long-horizon-pilot -p 'test_*.py'`: exit 0、`Ran 208 tests`、`OK`。
4. `bash scripts/dev/test-affected.sh`: exit 0（check-health の試験、`check-no-pattern-kill: ok`、long-horizon-pilot の単体試験 10 file が全部 `OK`
   〈`test_driver_usage.py` は `Ran 44 tests`〉、`test-git-seed: OK`、`test-stub-reviewer: OK`、`test-launcher-refusals: ok (7 refusals, cargo not started)`）。
5. `cargo fmt --all -- --check`: exit 0。`cargo clippy --workspace -- -D warnings`: exit 0（Rust は変えていない）。
6. `git diff --quiet "$CELERIS_WU_BASE" -- scripts/dev/long-horizon-pilot/pilot_gate.py`: exit 0（差分 0）。`collect_usage` の関数の本文を base と HEAD で
   ast で切り出して比べた: 一致（`True`）。
7. `sh "$CELERIS_WU_SCOPE_PATHS"`: `driver.py`・`pilot_drain.py`・`test_driver_usage.py` とこの記録 `pivot-fix4/fix-end.md` の 4 件だけ。
8. `sh scripts/dev/progress-index.sh --check`: exit 0。

## 変えていないもの
`collect_usage`・`pilot_gate.py`・`drain_cos`（setup の drain）・`pilot_drain.drain` と共有の期限、C11 の fixtures・oracle・`check_outcome.py`・goal-loop-eval・
評価器の prompt・rubric・`approval-item5.json`、代役の答える規則（`note_rejected` は今どおり答えない）、Rust、既存の試験。

## 未解決事項
- 実 daemon で pause が 200 を返し、end の後に run が起きないことは、この WU では流していない（daemon の build が要る）。leaf stub-e2e が
  `test-strategy-pivot-stub.sh` で示す。人の token は daemon の `token_file`（`driver.py` の `write_config`）で、`require_admin` は認証済みの主体を
  全部通すので 401・403 にはならない（code を読んだ。未実行）。409 は案件が既に paused か終端のときで、op に残して続ける。
- reviewing の task の reviewer run を案件の pause が止めるかは確かめていない（`ready_tasks` は halted な案件を除く。reviewer の起動の経路
  `review_spawn.rs` は読んでいない）。止めなくても drain は終わっていない run を全部待つので、usage は欠けない。stub-e2e が end の後の run の数で見る。
- facts の `drain.timed_out` に task の run が入るようになった（付記 D5 の「期限を過ぎて残る run は今どおり timed_out に書く」）。`pilot_gate.py` は
  `drain.timed_out` が 0 でなければ unknown にする（変えていない）。

## 提案
- 付記 D5 に 2 行を足す（closeout）: (1) drain の始まりに usage 無しで終わっていた task の run は待たない（上の「付記の文面との差」）。
  (2) pause の後は dispatcher が controller の phase を `paused` に書き換えるので、facts の `controller_achieved` は end の時点の phase から読む。
