---
title: route-stop-port — route を出せない試行の停止（main の task 01M9SV6X6EQ4）を項目 5 の driver・launcher・pilot_budget に入れる
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
completed: 2026-12-17
updated: 2026-12-17
---
# route-stop-port — route を出せない試行の停止を項目 5 の pilot に入れる

完了日: 2026-12-17。人（rmaeda）の決定（2026-12-14T10:21Z、取り次ぎ message 01M9T14ZPF937AXHCSY50DQQ6X）による。
main に入った task 01M9SV6X6EQ4（記録 agent-docs/progress/2026-12-14-pilot-route-refusal-stop.md、ADR 2026-12-14-pilot-route-refusal-stop。
どちらもこの branch に無いので `git show main:<path>` で読む）の変更を、この branch の long-horizon-pilot に入れた。main は merge していない。
基準は `$CELERIS_WU_BASE`（この WorkUnit の base）。実 LLM は流していない。試験は LLM 0。

## 結論
- 試行の一時 daemon が task の run の route を出せない状態（承認の account の週次枠切れ `AccountQuota` など）が 60 秒続き、案件に走っている
  run が無ければ、driver は op `route_refused` を ops と `<out>/ops/route-refused-<case>-<arm>-s<seed>.json` に書き、試行を
  `end=route_refused` で終え、exit 4 で返す。
- launcher は driver の exit 4 で `pilot_budget.py stop --reason route_refused` を呼び（止めた試行を facts で settle し、`stopped_by` に理由を書く）、
  残りの試行を起こさず、採点と gate の後に exit 4 で終わる（stub の `end=wall_limit` の exit 1 の後、`stopped` の exit 3 の前）。
- runbook の『pivot の再試行』の実行前の確認に 8（承認の account の `seven_day` の `utilization` が 0.97 未満）を、『流した後に見るもの』に
  route を出せずに止めた試行の行を足した。
- driver.py は 2000 行から 1993 行になった（走っている run の数の処理を pilot_route.py に移した）。

## 変えた行
- `scripts/dev/long-horizon-pilot/pilot_route.py`（新規、184 行）: main の版を土台にした。main との違いは 3 つ:
  1. 関数 `in_flight(conn, pid, exclude_tasks=())` を足した。中身は driver の `Trial.in_flight`（old arm の quiet が読む走っている run の数）を
     そのまま移したもの。`RefusalWatch` の止める条件 4（走っている run が無い）もこの関数を読む。main の `RefusalWatch.in_flight` は消した。
     理由: 同じ「走っている run」の判定を 2 つ持たない（規約 2）ため。この branch の driver は chat run を `pilot_drain.in_flight`（起動済みか
     起動前と言い切れない、かつ終わっていない）で数えるが、main の版は `finished_at` が無い行を全て数えた。起動前に終わったと記録された chat run は
     `finished_at` を持ち（`launch_state` が not_launched を返すのは終わった行だけ）、終わっていない行は必ず数えるので、2 つの数え方は同じ値になる。
  2. `RefusalWatch` に `exclude_tasks` を足した。driver は setup の task（戦略 v1 の setup。この branch にだけある）を渡し、その run は止める判定を
     待たせない（driver の `root_rows`・`collect_usage`・old arm の quiet と同じ範囲）。
  3. 関数 `watch(trial)` を足した。driver の試行から `RefusalWatch`（raw の path、account の API、setup の task）を作る。driver の行を減らすため。
- `scripts/dev/long-horizon-pilot/driver.py`（2000 → 1993 行）: main の記録の節『項目 5 の branch に同じ呼び出しを入れる場所』の 4 か所。
  1. import `pilot_route`（`import pilot_end`・`pilot_effect` の次）。
  2. `END_VALUES` に `"route_refused"` を足し、上の comment を書き直した（行数は同じ）。
  3. `Trial.wait_end`: loop の前に `route = pilot_route.watch(self)`、loop の中の `die("the daemon exited during the trial")` の直後に
     `self.route_refusal = route.poll()`、記録があれば `self.op("route_refused", **self.route_refusal)` の後に `return self.finish("route_refused", phase)`。
     op `end` の前に `open_decisions_at_end`・`open_waits_at_end` が今どおり書かれる。
  4. `main` の `try/except/finally` の後に、`route_refusal` があれば `sys.exit(pilot_route.EXIT_ROUTE_REFUSED)`（4）。
  - 消した: `Trial.in_flight`（15 行）。old arm の quiet は `self.read_db(pilot_route.in_flight, self.pid, self.setup_tasks)` を読む。
- `scripts/dev/long-horizon-pilot-llm.sh`: driver の exit を `rc` に受け、log は exit によらず `<out>/ops/<case>-<arm>-s<seed>.log` に写す（前は
  失敗の枝と成功の枝の 2 か所で写していた）。`rc` が 0・4 以外なら今どおり exit 1。4 なら summary の行を出した後に
  `pilot_budget.py stop --ledger <ledger> --out <out> --reason route_refused` を呼び、loop を抜ける。採点・gate の後、`cut`（stub・config-stub の
  `end=wall_limit`、exit 1）の判定の後・`stopped`（exit 3）の前に exit 4。冒頭の説明に exit 4 と判定の順を足し、end の値の列挙は「driver の END_VALUES」にした。
- `scripts/dev/long-horizon-pilot/pilot_budget.py`: subcommand `stop --ledger <ledger> --out <out> --reason route_refused` を足した。`STOPS` に
  `route_refused`、理由の選択肢は `STOP_REASONS = ("route_refused",)`。`next` の settle の部分を関数 `settle` に切り出し、`next`（`advance`）と
  `stop`（`stop_running`）が同じ関数を読む。`stop` は走っている試行を facts で settle して費用を `usd_spent` に足し、`stopped_by` に理由、
  `stop_detail` に `running: <case> <arm> s<seed>` を書く。以後の `next` は exit 3（試行を起こさない）。exit 0 = 書いた、2 = 使い方の誤り
  （終わった ledger・選択肢の外の理由）。
- `scripts/dev/test-affected.sh`: long-horizon-pilot の単体試験の一覧に `test_pilot_route.py` を足した。
- `agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md`: 『pivot の再試行』の実行前の確認を 7 → 8 つにし、8 に週次枠の確認を足した。
  『流した後に見るもの』に route を出せずに止めた試行の行（main の記録の『本番への移行』の行を土台に、費用の文を `stop` の後の形に直した。
  main の行の「`usd_spent` にはこの試行が入らない」は、この変更で「`usd_spent` に入る。欠けた費用は足さない」に変わった）。手順 6 に exit 4、
  手順 7 の `stopped` に exit 4 を足した。

### 判断
- `stop` で費用が欠けた（facts の費用の欠測、facts が無い）試行も `stopped_by` は `route_refused` にし、欠測は試行の行の `missing` と
  `stop_detail`（`usd_missing: …` か `facts_missing: …`）に残す。欠けた費用は `usd_spent` に足さない。理由: どちらでも残りの試行は起こさず
  （budget-unknown-cost-stops を弱めない）、止めた直接の理由は route refused なので。runbook は欠けた試行を引き渡しの note に書くよう求める。
- stub・config-stub で facts が無い試行は、`next` は今どおり exit 1（FileNotFoundError）、`stop` は行を `facts_missing` にして書く（止めることが目的なので落とさない）。

## 試験（LLM 0）
試験を足した理由と守る不変条件:
- `test_pilot_route.py`（新規、16 件）: main の 15 件を土台に、この branch の driver に合わせた。再現 `RouteRefusedTrial` は全 migration の一時 DB と
  偽の時計で driver の `wait_end` を回す。人の代役の 2 つ（`serve_reach_records`・`serve_strategy_v2`）だけを 0 を返す関数にし（範囲は
  `test_driver_standin.py`）、op `end` の `end` が `route_refused`・`END_VALUES` に入ること・op `route_refused` が op `end` より前にあることを足した
  （main の `wall_limit_hit` の欄はこの branch に無いので、`end` で確かめる）。足した 1 件 `test_unfinished_setup_run_does_not_hold_the_stop` は、
  setup の task の終わっていない run が止める判定を待たせないこと（違い 2）を守る。main の試験は setup の task を持たないので検出できない。
- `test_pilot_budget.py` の `StopRouteRefused`（4 件）: `stop` が走っている試行を settle して費用を足し、`stopped_by=route_refused` を書き、以後の
  `next` が試行を起こさない。費用の欠測は 0 として足さず `missing` と `stop_detail` に残る。facts が無い試行（config・stub）は `facts_missing`。
  終わった ledger と選択肢の外の理由は exit 2。既存の試験は `next` だけを試し、launcher が exit 4 で `next` を呼ばずに抜けたときの ledger
  （試行の行が `running` のまま、`usd_spent` に入らない。main の記録の未解決 1）を検出できない。
- `test_driver_usage.py`（`TrialEnd`・`QuietInFlight`）・`test_driver_standin.py`・`test_stub_cos.py` の `wait_end` の試験: 関数 `no_route_refusal()`
  で `pilot_route.watch` を止めない偽物に替えた（4 か所の `with` に足しただけ。判定と期待値は変えていない）。理由: これらの試験の偽の DB は
  `events` の表（`task_id`・`ts`）を持たず、本物の見張りは読めずに落ちる。見張りの止め方は `test_pilot_route.py` が全 migration の DB で試す。
  `QuietInFlight` は old arm の quiet の判定を今どおり本物の `in_flight`（`pilot_route.in_flight` に移った処理）で試す。

結果（提出時の HEAD で実行）:
- `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_pilot_route.py`: exit 0、Ran 16 tests、OK。
- 直す前の driver で同じ試験: `git show $CELERIS_WU_BASE:scripts/dev/long-horizon-pilot/driver.py` を当てて exit 1、FAILED (failures=2)
  （`test_wait_end_stops_with_reason_in_raw`: `'route_refused' not found in ['state', 'open_decisions_at_end', 'open_waits_at_end', 'end']`、
  `test_main_exits_4_after_a_route_refusal`: `SystemExit not raised`）。直した driver に戻して exit 0。
- `test_pilot_budget.py`: exit 0、Ran 27 tests、OK。`test_driver_usage.py` 48・`test_driver_standin.py` 42・`test_stub_cos.py` 48・
  `test_pilot_drain.py` 15: どれも exit 0、OK。
- `bash -n scripts/dev/long-horizon-pilot-llm.sh`: exit 0。
- `wc -l scripts/dev/long-horizon-pilot/driver.py`: 1993。
- 検査の結果は末尾の節『検査の結果』。

## launcher の未試験の経路
- launcher の exit 4 の経路（driver の exit 4 → `pilot_budget.py stop` → 採点・gate → exit 4）と、log を exit によらず写す変更は、自動の試験が無い
  （cargo build・control-ts の bundle・実 daemon が要る。`test-launcher-refusals.sh` は build の前の拒否だけを見る）。`bash -n` だけを確かめた。
  確かめるなら、config-stub の account の帳簿を週次枠 0.97 にして route refused を起こす段を実 daemon の試験に足す（main の記録の提案 2。未実施）。
- 試行の前の setup（戦略 v1 の setup）の待ちは見張っていない（main の記録の未解決 3 と同じ。未確認）。

## main に入るときの衝突の扱い
項目 5 の branch が（親を経て）main に入るとき、次の file は main 側（task 01M9SV6X6EQ4）とこの branch の両方が変えているので衝突する。
**この branch の版を取る**（この branch の版は main の変更を含み、この branch の driver・setup・pilot_budget に合わせてある）:
- `scripts/dev/long-horizon-pilot/pilot_route.py`・`test_pilot_route.py`（両方で新規。add/add）。
- `scripts/dev/long-horizon-pilot/driver.py`・`scripts/dev/long-horizon-pilot-llm.sh`・`scripts/dev/test-affected.sh`（long-horizon-pilot の一覧の行）。
main の記録 2026-12-14-pilot-route-refusal-stop.md と ADR 2026-12-14-pilot-route-refusal-stop はこの branch に無いので衝突しない。main に入った後、
その記録の未解決 1（`usd_spent` に入らない）と提案 1（`pilot_budget.py stop`）はこの unit で済んだ。

## 変えていないもの
代役の規則、`approval-item5.json`、`check_outcome.py`、`pilot_gate.py`、評価器の prompt、上限、`runs_after_end` の条件。確かめ方は『検査の結果』の
`git diff` の行。

## 未解決
- launcher の exit 4 の経路は自動の試験が無い（上の節）。
- 60 秒の猶予と「走っている run が無い」の条件は、実 LLM の試行の route refused の頻度で確かめていない（main の記録の未解決 4 と同じ）。

## 提案
1. 実 daemon の試験（`test-long-horizon-pilot.sh` か `test-strategy-pivot-stub.sh`）に、config-stub の account の帳簿を週次枠 0.97 にして route refused を
   起こし、launcher の exit 4・`stopped_by=route_refused`・raw の file を確かめる段を足す（release gate だけで走る。main の記録の提案 2 と同じ）。

## 本番への移行
本番の daemon・config・DB は変わらない（pilot の driver・launcher・pilot_budget と runbook だけ）。運用者は次の再試行の前に runbook の実行前の確認 8 を見る。

## 検査の結果
提出時の HEAD（基準 `$CELERIS_WU_BASE`、main の同期は無し。この節を足した commit の前の commit で実行し、その後に変えたのはこの記録だけ）で実行:
- `bash scripts/dev/test-affected.sh`: exit 0（1163 秒）。long-horizon-pilot の単体試験（test_driver_usage 48・test_pilot_gate・test_pilot_budget 27・
  test_pilot_effect・test_pilot_daemon・test_pilot_drain 15・test_pilot_route 16、すべて OK）、parent-eval-blind の試験、test-git-seed・test-stub-reviewer、
  `test-launcher-refusals.sh`、`test_worker_env_probe.py`（4 tests OK、78 秒）、test-runner-tmp の回帰試験、test-ts-verify 20 passed・0 failed、
  nextest（celeris・celeris-campaign・celeris-script・celerisctl・llm-proxy・task-dispatch）4241 passed・11 skipped、script bundle SKIP 0 件。
  test-affected.sh を変えたので ts-verify と crate の試験も対象になった。
- `cargo clippy --workspace -- -D warnings`: exit 0（57 秒）。
- `cargo fmt --all -- --check`: exit 0。
- `sh scripts/dev/progress-index.sh --check`: exit 0（ok）。
- 範囲: `git diff --name-only $CELERIS_WU_BASE HEAD` と `sh $CELERIS_WU_SCOPE_PATHS` は同じ 12 path（scripts/dev/long-horizon-pilot/ の 8 file、
  launcher、test-affected.sh、runbook、この記録）。
- 変えていないもの: `git diff --stat $CELERIS_WU_BASE HEAD -- agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json scripts/dev/long-horizon-pilot/pilot_gate.py scripts/dev/goal-loop-eval tests/fixtures/long-horizon`
  が空（C11 の fixtures と check_outcome.py を含む）。crates の変更は無い（評価器の prompt・controller の規則・代役の規則は変えていない）。driver.py の
  差分は上の 4 か所と `Trial.in_flight` の移動だけで、`serve_*`（代役）と `runs_after_end` の行に触れていない。
