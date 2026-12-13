---
title: replay が WU に属さない run の行（planner run の role・seq、計画を持たない task の worker run の seq）を DB と揃え、WU の run の seq を lease の run 番号にする
tasks: [01M9P4WHK7NAHD3B8HT09QRS8R]
status: done
updated: 2026-12-12
---
# replay が WU に属さない run の行を DB と揃え、WU の run の seq を lease の run 番号にする

完了日: 2026-12-12

依頼は人（rmaeda）の決定（運用者が 2026-12-12T22:03:27Z に取り次いだ chat message 01M9P4H8H60959BWATEYNCGN3Q）。中身は task
01M9MYR739890D1XF7VD3RYNTA の進捗 [2026-12-12-replay-parallel-wu-run-rows](2026-12-12-replay-parallel-wu-run-rows.md) の「提案」1。
CoS のコメント（2026-12-12 22:18Z。運用者の `replay --check` の報告 chat message 01M9P51HHZE9S4M47RGMCCKWMQ）で、計画の WU の run の
`seq` の 3 行が範囲に足された。規則と理由は [ADR-0072](../adr/0072-task-execution-decomposition.md) の「付記（2026-12-12、WU に属さない
run と lease の run 番号）」（以下「付記」）。基準は `git merge-base HEAD main`。

## 結論

- planner run: replay は role `planner`、`seq` は task の planner run の通し番号（DB の「planner の行の件数 + 1」と同じ）で作る。
- 計画を持たない task の worker run の `seq`: **replay を本番の書き込みに揃えた**（「その run を含めて始まった reviewer 以外の run の数 + 1」）。
  writer（`dispatch_run` の `run_index_start`）は変えていない。本番の既存の行 3081 件が全てこの値で、replay の旧い値と一致する行は 0 件
  だったため（下の「本番の行の数え方」）。本番の行は書き換えていない。
- 計画の WU の run の `seq` の 3 行: 2 つの経路を特定した。
  - p-plan-cur の 1 行は今の writer でも起きた（gate の写しの `runs + 1` を書く）。writer を直した: `start_work_unit_run` は lease・遷移の後に
    WU の行を読み直し、その `runs` を run の行の `seq` にする。
  - post-gates の 2 行は 2026-10-04 の writer だけで起きた（段の統合の完了が古い写しの行を丸ごと書き、running の行の `runs` を 0 に戻した）。
    今の writer では起きないことを試験で確かめ、replay は変えていない（理由は付記 4.）。
- 変えた本体の file: `crates/task-ops/src/replay.rs`、`crates/task-dispatch/src/dispatcher/work_units.rs`。events の形・`runs` の列・
  migration・config・task-core は変えていない。

## 本番の行の数え方（読み取り専用）

本番の DB `/local/celeris/data/db/celeris.sqlite3` を `mode=ro` で開いて数えた（worker の読み取り専用の口。ADR-0095）。運用者の写しは
消えていたので、運用者の出力 `/local/celeris/data/scratch/replay-check-20261212/replay-check.txt`（release a2f281a5a48b の
`celerisctl replay --check`、22:10Z、8933 行）と、写しの時刻（22:03:38Z）より前に始まった `runs` の行を突き合わせた。script は
成果物ディレクトリの `prod-ro-analysis/`（`q.py`・`p.py`・`w.py`・`e.py`）。

- `work_unit_id` を持たない role `worker` の行: 3081 件。全てが `field=seq` の差を持ち、`stored = replayed + 1`。差の無い行は 0 件。
  最初の行 2026-09-25T14:58:28Z、最後の行 2026-12-12T19:35:48Z。この書き込みは導入の commit「phase E3: Complexity Gate と自動 planning」
  （2026-09-25）から `WorkerStarted` の追記の後に `current_run_seq + 1` を書く順で、変わっていない。
- role `planner` の行: 2461 件。全てについて、`worker_started{role: "planner"}` の event を task ごとに数えた番号と `seq` が一致した（差 0 件。
  planner の行に対応する planner の event が無い行も 0 件）。
- 出力の `RUN_MISMATCH` の内訳: `field=role` 2464 行（全て `replayed=worker stored=planner`）、`field=work_unit_id` 308 行ほか。
  `field=seq` 5065 行は、`work_unit_id` を持たない worker run 3082 行（上の 3081 件は写しの時刻より前に始まり presence の差の無い行で数えた）、
  planner run 1673 行、repair・merge の WU の run 307 行（WU の key に repair を含む 274 行と merge- の 33 行）、計画の WU の run 3 行（下の節）。

## 計画の WU の run の seq の 3 行の出どころ

events は本番の DB から読んだ（`w.py`・`e.py`）。どちらの計画も `celeris.execution-plan/3`（段つき、v2 の lease の経路）。

### task 01M4FPAYXJWNM4N6R26PK2JM3W の WU p-plan-cur（run 01M4FVRSYFTC68090SCDA7QRNM、DB 3・replay 1）

- DB の run の `seq` は started_at の順に 1・2・3・2、WU の行は `runs` 2・`retries` 1。
- events: seq 689・875 の `dispatch`（run 1・2）→ 898 `plan_issue` で blocked → 940（08:15:38）回答で ready → 954（08:15:49）人の replan
  （human PUT、v2、changed=5）→ 971（08:16:43）`dispatch` run 01M4FVRSYFTC → 1454 `retry` → 1459 `dispatch` run 01M4FWJCKE7Y（DB 2）。
- WU の行の最後の数（`runs` 2・`retries` 1）は、replan が数を 0 に戻した後の `dispatch` 2 回・`retry` 1 回と合う。run 01M4FVRSYFTC の
  `seq` 3 は replan の前の行の `runs`（2）+ 1 で、lease は今の行（0）から `runs` を 1 にした。
- 当時の writer（main の 2026-10-09 07:26Z の commit「integrate wu/merge-ledger-fix2 (phase base)」の `dispatcher/work_units.rs` の
  `start_work_unit_run`）は `seq: wu.runs + 1` で、`wu` は dispatch gate が lease の前に読んだ行。今の main も同じ式だった。
- 今の writer での確認: 試験 `wu_run_row_seq_is_the_run_number_the_lease_wrote`（下）が直す前の commit で `seq` 3（lease の `runs` 1）を
  観測した。writer を直した（付記 3.）。

### task 01M44FP86J0JAAKENF8SGBZ36B の WU post-gates（run 01M44MSJ2ZFV3R105A6Y418C72 DB 1・replay 2、run 01M44N2D8CD7B4K90050EK6WM4 DB 2・replay 3）

- DB の run の `seq` は 1（01M44MSHMGK8、cancelled）・1・2・1（replan v5 の後の run）。
- events: 1072 段 fix の統合 WU done → 1074 post-gates `pending` → `ready` → 1076（23:43:08）`dispatch` run 01M44MSHMGK8 → **1080（23:43:09）
  post-gates `from: pending` → `ready`（`dependency_ready`）**→ 1081 task `running` → `ready`（advance）→ 1082 `phase_integrated` →
  1084 `dispatch` run 01M44MSJ2ZFV → 1088 run 01M44MSHMGK8 が「task no longer running under this lease」で cancelled → 1147 `dispatch`
  run 01M44N2D8CD7 → 1188 `plan_issue` → 1219・1221 replan v5（数を 0 に戻す）→ 1230 `dispatch` run 01M44NDQBTBB（DB 1、replay 1）。
- 1080 は running の行に対して `from: pending` の遷移で、段の統合の完了が先に読んだ写しから書いた行。当時の writer（main の 2026-10-04 21:06Z の
  commit「integrate wu/screens-admin (phase screens)」）の `phase_integration.rs` の `finish_phase_integration` は `promote_newly_ready(task_id,
  &units)` を呼び、`work_units.rs` の `promote_newly_ready` は写しの行を `work_unit_transition`（行を丸ごと差し替える）で書いた。行は
  `ready`・`runs` 0 に戻り、次の lease が `runs` を 1 にして run 01M44MSJ2ZFV の `seq` は 1（重複）、その次の run は 2 になった。replay は
  `dispatch` の遷移を数えるので 2・3。
- 今の writer での確認: `promote_newly_ready` は `hold::write_transitions` で書き込みの transaction の中で読んだ行に当て、状態が遷移の `from`
  と違う行は書かない（commit「unify-dispatch: credential の再開・統合の repair と昇格・tick を transaction の中で読んだ行から書く」、
  2026-12-11）。`finish_phase_integration` も `transitions_build` の `promote_at` で transaction の中で昇格を組む。試験
  `stale_dependency_promotion_keeps_the_leased_unit_row`（下）は直す前も後も通った。旧い writer だけの差なので replay は変えていない。

## 試験（直す前に落ち、直した後に通る）

足した試験:

- task-ops `replay/tests/nonwu_runs.rs`: `nonwu_run_rows_number_planner_and_unplanned_worker_runs_like_the_writer`（planner 2 本・worker 1 本・
  reviewer 1 本の events から、planner は role planner・`seq` 1・2、worker は 3、reviewer は 1）。
- task-dispatch `dispatcher/tests/replay_nonwu_runs.rs`（dispatcher を偽のアダプタで走らせ、`check_and_apply_execution` の run の差を全欄で見る）:
  - `nonwu_run_rows_match_the_db_for_an_unplanned_worker_run`（計画を持たない task の worker run 1 本）
  - `nonwu_run_rows_match_the_db_for_a_planner_run`（gate on の compound task の planner run 1 本と WU a・b）
  - `wu_run_row_seq_is_the_run_number_the_lease_wrote`（gate の写しの `runs` 2、lease の前に数を 0 に戻す。run の行の `seq` は lease の `runs`）
  - `stale_dependency_promotion_keeps_the_leased_unit_row`（古い写しの昇格は lease を取った running の行を書き換えない。直す前も後も通る）

結果:

- 直す前（commit「replay-nonwu-runs repro: …」の HEAD）:
  `cargo nextest run -p task-dispatch -p task-ops --no-tests=fail -E 'test(/nonwu_run/) | test(/wu_run_row_seq_is_the_run_number/) | test(/stale_dependency_promotion_keeps/)'`
  → **exit 100**、`5 tests run: 1 passed, 4 failed`。落ちた差:
  - task-ops: replayed `[("p1", 1, Worker), ("r1", 2, Worker), ("rev-1", 1, Reviewer), ("p2", 3, Worker)]`
  - 計画を持たない task: `field=seq replayed=1 stored=2`
  - planner run: `field=role replayed=worker stored=planner`
  - lease: run の行の `seq` 3、WU の行の `runs` 1
  - 通った 1 件は `stale_dependency_promotion_keeps_the_leased_unit_row`（今の writer で post-gates の経路が起きないことの確認）。
- 直した後（commit「replay-nonwu-runs fix: …」の HEAD）: 同じ command → **exit 0**、`5 tests run: 5 passed`。
- writer の直しの形を変えた後（commit「replay-nonwu-runs fix2: …」の HEAD。下の「writer の直しの形」）: 同じ command → **exit 0**、
  `5 tests run: 5 passed`（「提出時の検査」）。
- 期待値を変えた既存の試験（契約の変更。計画を持たない task の worker run の `seq` を replay の旧い値で固定していた）:
  task-ops `replay/tests/parallel_wu_runs.rs` の `parallel_wu_run_rows_leave_runs_of_a_task_without_a_plan`（1・2 → 2・3）、
  `replay/tests.rs` の `rebuild_work_units_and_runs_is_empty_for_a_task_without_a_plan_and_covers_every_run`（1・2 → 2・3）、
  task-dispatch `replay_repair_rows.rs` の `assert_replay_rebuilds_implicit_main`（既知の差の例外を外し、run の差が空であることを見る）。
- `cargo nextest run -p task-core -p task-ops -p task-dispatch --no-fail-fast`（fix の commit の後）→ exit 100、`4382 tests run: 4381 passed,
  1 failed`。落ちた 1 件は上の `rebuild_work_units_and_runs_is_empty_for_a_task_without_a_plan_and_covers_every_run`（旧い値の固定）で、
  期待値を直した後に task-ops の replay の試験は exit 0（`24 tests run: 24 passed`）。全体は下の「提出時の検査」の test-affected.sh で流した。

## writer の直しの形

最初の fix の commit は `acquire_work_unit_lease` の戻り値を `Option<u32>`（書いた run 番号）にし、`dispatch_one` がそれを
`start_work_unit_run` に渡した。test-affected.sh の repo health が fail（exit 1、115 秒）: `size.responsibility-growth` の
`dispatcher/work_units.rs`（本体 2044 行、閾値 2000）・`Dispatcher::dispatch_one`（1018 行、閾値 200）・`dispatcher` module（32042 行、閾値
8000）と、source-size の `work_units.rs`（2045、allowed 2037）がどれも base より増えた。fix2 は戻り値を元に戻し、`start_work_unit_run` が
lease・遷移の後に読む WU の行（既に prompt の文脈のために読んでいた `work_units_for` を run の行の前に移した）の `runs` を `seq` にした。
`dispatch_run.rs` と task-core は base と同じで、`work_units.rs` の行数も base と同じ（3 行の書き換え）。

## 変更（commit の件名）

- `replay-nonwu-runs repro: 直す前に落ちる試験（planner run の role・seq、計画を持たない task の worker run の seq、gate の写しの WU の run の seq）`
- `replay-nonwu-runs fix: replay が planner run を role planner・planner の通し番号で、計画を持たない task の worker run を writer と同じ seq で作り、WU の run の行の seq を lease が書いた run 番号にする`
- `replay-nonwu-runs docs: ADR-0072 付記と進捗、旧い数え方を固定していた試験の期待値`
- `replay-nonwu-runs fix2: WU の run の行の seq を lease・遷移の後に読み直した WU の行の runs から書く（acquire_work_unit_lease は変えない）`
- `replay-nonwu-runs progress: 提出時の HEAD の検査（test-affected.sh・clippy・fmt・文書の検査）の結果を書く`

## 変えていないもの

- events の形（`crates/task-core/src/model/events.rs`）・`runs` の列・migration・`docs/`・config。
- task-dispatch の共有の検査 `tree::wu_run_replay_mismatches` の絞り（後続の task の範囲。doc の理由の節だけ今の事実に合わせた）。
- 試験の中で run の差を捨てている呼び出し（`review.rs` の `reviewer_only` ほか。`review.rs` の「`seq` は … 二重に +1 している」の注記も
  そのまま。後続の task の範囲）。
- 本番の DB・config・release・daemon（読み取り専用で数えただけ）。

## 提出時の検査

検査の途中で main が 2 commit 進んだ（dagbench の進捗と `crates/campaign/tests/dagbench_process.rs`。この branch の file との重なり 0 件）ので、
branch を main に rebase してから流し直した。提出時の HEAD（commit「replay-nonwu-runs fix2: …」の時点。この節を足した commit は進捗の
file だけ）で実行。基準は `git merge-base HEAD main`:

```
bash scripts/dev/test-affected.sh                         → exit 0（1149 秒）
  repo-health: mode=full、verdict=pass exit=0 findings=742 fail_grade=0 new=0 worsened=0 existing=742、repo_health_gate: all checks passed
  nextest: 7340 tests run: 7340 passed (17 slow), 33 skipped
  web（task-ops の変更が web の型の元のため）: tsc -b 通過、Test Files 108 passed (108)、Tests 777 passed (777)
  script bundle SKIP: 0 件
cargo clippy --workspace --all-targets -- -D warnings     → exit 0（90 秒）
cargo fmt --all -- --check                                → exit 0（出力 0 行）
cargo nextest run -p task-dispatch -p task-ops --no-tests=fail -E 'test(/nonwu_run/) | test(/wu_run_row_seq_is_the_run_number/) | test(/stale_dependency_promotion_keeps/)'
                                                          → exit 0。5 tests run: 5 passed
sh scripts/dev/check-doc-links.sh                         → exit 0
sh scripts/dev/check-adr-numbers.sh                       → exit 0
sh scripts/dev/progress-index.sh --check                  → exit 0
```

- rebase の前の HEAD でも test-affected.sh は exit 0（1166 秒、nextest 7340 passed、web 777 passed）、clippy は exit 0（141 秒）だった。
- fix2 の前の HEAD の test-affected.sh は repo health の fail で exit 1（「writer の直しの形」）。

## 未解決

- v1（段の無い計画）の WU の run は、`start_work_unit_run` が gate の写しから行を組んで `work_unit_transition`（行を丸ごと差し替える）で
  書く。写しの後に replan が数を戻すと、run の行の `seq` は写しと合う（自分が書いた `runs`）が、WU の行の数が replan の前の値に戻る。
  今回の 3 行は v2 で、この経路は試験していない。
- `work_unit_continuation_context` の `run_seq`（prompt の「Run #n」）も gate の写しの `runs + 1` のまま。
- 本番の 3 行（p-plan-cur の 1 行、post-gates の 2 行）は旧い行の差として `replay --check` に残る。

## 提案

1. 後続の task で `tree::wu_run_replay_mismatches` の絞りを外し、run の差を全件で比べる（この task で WU に属さない run の 2 つの差は消えた）。
2. v1 の WU の dispatch も v2 と同じく transaction の中で読んだ行から遷移を書く（上の「未解決」1.）。

## 本番への移行

- config の変更は無い。DB の列・migration・events の形も変えていない。本番の既存の行は書き換えない（書き換えの migration は要らない）。
- 人が確かめる手順（この変更を含む release の昇格の後。`--apply` を付けないので DB は書かない）:
  1. 昇格した release の `celerisctl` で `celerisctl replay --check > replay-check.txt; echo $?` を実行する。
  2. `grep -c '^RUN_MISMATCH .* field=role ' replay-check.txt` が 0 であること（昇格の前は planner run の 2464 行）。
  3. `work_unit_id` を持たない run の `field=seq` の行が消えること（昇格の前は worker run 3082 行と planner run 1673 行）。`field=seq` の
     残りは repair・merge の WU の旧い行〈`RepairScheduled.unit` を持たない event。ADR-0074 付記 2026-12-12 の 4.〉の 307 行と下の 3 行の、
     合わせて 310 行の見込み（22:10Z の出力の行で数えた。昇格までに増えた行は含まない）。
  4. 計画の WU の run の `field=seq` の 3 行（run 01M4FVRSYFTC68090SCDA7QRNM、01M44MSJ2ZFV3R105A6Y418C72、01M44N2D8CD7B4K90050EK6WM4）は
     旧い行の差として残る（直しは新しい行にだけ効く）。これ以外の計画の WU の run の `field=seq` の行が新しく出たら、この変更の不具合として報告する。
