---
title: pilot の試行の daemon が route を出せなくなったら、driver が理由を raw に書いて試行を止める
tasks: [01M9SV6X6EQ4R03FWK3QS1WSR7]
status: done
updated: 2026-12-14
---
# pilot の試行の daemon が route を出せなくなったら、driver が理由を raw に書いて試行を止める

完了日: 2026-12-14

## 結論
- 試行の一時 daemon が task の run の route を出せない状態（route refused。承認の account の quota による除外 `AccountQuota` など）が
  60 秒続き、案件に走っている run が無ければ、driver は op `route_refused`（task・役割・理由・除外の理由・account の utilization と
  resets_at・最後の quota_estimated）を raw に書いて試行を終え、exit 4 で返す。launcher は残りの試行を起こさず、採点して exit 4 で終わる。
- 設計は [ADR 2026-12-14-pilot-route-refusal-stop](../adr/2026-12-14-pilot-route-refusal-stop.md)（D1 検知、D2 止め方と op の形、
  D3 exit、D4 範囲の外）。
- 実 LLM の試行は流していない。試験は LLM 0（一時 sqlite と偽の時計）。

## 変更（commit は件名『pilot-route-refusal: 』）
- `scripts/dev/long-horizon-pilot/pilot_route.py`（新規）: `parse_refusal`（msg の理由と selection の除外理由、kind
  slot・quota・config・unknown）、`RefusalWatch`（events を追い、D1 の 4 条件が 60 秒続いたら記録を作り、
  `<out>/ops/route-refused-<case>-<arm>-s<seed>.json` に書いて返す）、`EXIT_ROUTE_REFUSED = 4`。
- `scripts/dev/long-horizon-pilot/driver.py`（9 行）: import 1 行、`wait_end` で `RefusalWatch` を作る 3 行と、loop の中で
  `self.route_refusal = route.poll()`・記録があれば `return self.op("route_refused", **self.route_refusal)` の 3 行、`main` の最後に
  `route_refusal` があれば `sys.exit(pilot_route.EXIT_ROUTE_REFUSED)` の 2 行。
- `scripts/dev/long-horizon-pilot-llm.sh`: driver の exit を `rc` に受け、4 なら残りの試行を起こさず（`break 2`）、採点と gate の後に
  exit 4。試行の log を driver の exit によらず `<out>/ops/` に写す。冒頭の説明に exit 4 を足した。
- `scripts/dev/long-horizon-pilot/test_pilot_route.py`（新規、15 件）と `scripts/dev/test-affected.sh` の long-horizon-pilot の単体試験の
  一覧に `test_pilot_route.py` を足した。

## 試験が守る不変条件と、既存の試験で検出できない理由
- 再現（`RouteRefusedTrial`）: 全 migration を当てた一時 DB に 2026-12-13 の形（root の worker の run の後の quota_estimated
  seven_day 0.84→0.97 と `AccountQuota` の route refused、root は reviewing）を置き、driver の `wait_end` を偽の時計で回す。
  直す前の driver（`git merge-base HEAD main` の版）は op `['state', 'wall_limit']` で期限まで待ち、2 件が落ちる
  （`'route_refused' not found in ['state', 'wall_limit']`、`SystemExit not raised`）。直した後は 60 秒前後で op `route_refused` を
  ops と raw の file に書き、`main` は exit 4。
- D1 の条件: 枠の理由がある行は止めない、`worker_started` で捨てる、run を待たなくなった task は捨てる、走っている task の run・
  終わっていない chat run がある間は止めず最後に見た時から数える、account の API が読めなくても止めて `accounts_error` に書く、
  ほかの案件の行は見ない。
- 既存の `test_driver_usage.py`・`test_pilot_drain.py` は集計と drain だけを試し、`wait_end` の終わり方を試す試験が無い。
  実 daemon の `test-long-horizon-pilot.sh` は stub の account に枠切れを作らない。

## 証拠（提出時の HEAD で実行）
- `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_pilot_route.py`: exit 0、Ran 15 tests、OK。
- 直す前の driver で同じ試験: `git show HEAD:<driver.py>` を当てて exit 1、FAILED (failures=2)（上の 2 件）。直した driver に戻して exit 0。
- `bash -n scripts/dev/long-horizon-pilot-llm.sh`: exit 0。launcher の exit 4 の経路は cargo build と実 daemon が要るので、自動の試験は
  無い（未確認。次に人が stub で流す時に見る）。
- `bash scripts/dev/test-affected.sh`・`cargo clippy --workspace --all-targets -- -D warnings`・`cargo fmt --all -- --check`: 結果は
  末尾の節『検査の結果』。
- 変えていないもの: `git diff $(git merge-base HEAD main) -- agent-docs/progress/2026-12-07-goal-loop-real-llm scripts/dev/long-horizon-pilot/pilot_gate.py tests/fixtures/long-horizon scripts/dev/goal-loop-eval`
  が空（approval-item5.json・runbook・上限の case.json・check_outcome.py・評価器の prompt を含む。項目 5 の file は main に無いものもある）。

## 項目 5 の branch に同じ呼び出しを入れる場所
項目 5 の branch `celeris/01M985CY47M9DDTT43VJNZPJYG`（先頭の commit の件名『integrate wu/pivot-fix6 (phase pivot-fix6)』）の
`scripts/dev/long-horizon-pilot/driver.py` では、次の 4 か所に入れる（この task では項目 5 の branch と作業 tree に書いていない）:
1. module の import（`import pilot_effect` の次）: `import pilot_route  # noqa: E402`。
2. `END_VALUES`（module の定数、`("achieved", "cancelled", "blocked", "quiet", "wall_limit")`）に `"route_refused"` を足す。
3. `Trial.wait_end`: loop の前（`answered_at = None` の次）に main と同じ `route = pilot_route.RefusalWatch(...)` の 3 行。loop の中の
   `if self.proc.poll() is not None: die("the daemon exited during the trial")` の直後に
   `self.route_refusal = route.poll()` と、記録があれば `self.op("route_refused", **self.route_refusal)` の後に
   `return self.finish("route_refused", phase)`（op の名を main と同じにするため、記録は `finish` の op `end` に入れない）。
4. `main`（`arg_parser` を使う版）の `try: trial.run() finally: …` の後に main と同じ 2 行（exit 4）。
launcher（項目 5 の branch の `scripts/dev/long-horizon-pilot-llm.sh`）は、試行の loop の driver の呼び出し
（`$trial_args "$@" >"$work/$name.log" 2>&1 || { tail -40 …; fail …; }`）を main と同じく `rc` に受け、log を写した後に
`4) route_refused="$name"; break ;;` とし、採点・gate の後、`cut`（stub の wall_limit、exit 1）の判定の後・`stopped`（exit 3）の前に
exit 4 を置く。end_line の `end=route_refused` は `cut` に当たらない。

## 未解決
- 項目 5 の branch の `pilot_budget.py`（main に無い）は、試行の費用を次の `next` の呼び出しで facts から settle する。launcher が
  exit 4 で `next` を呼ばずに抜けると、route refused で止めた試行の行は ledger で `running` のまま、`usd_spent` にその試行の費用が
  入らない。facts は書かれるので費用は `facts/<trial>.json` の `usage.usd` から読める。直すには `pilot_budget.py` に、走っている試行を
  settle して `stopped_by=route_refused` を書く口（STOPS に `route_refused`）が要る（提案 1）。
- launcher の exit 4 の経路と log の写しは自動の試験が無い（cargo build・実 daemon が要る）。
- 試行の前の setup（項目 5 の branch の戦略 v1 の setup）の待ちは watch していない。setup で route が出ないと setup の待ちの上限まで
  待つ（未確認。setup の待ちの終わり方は読んでいない）。
- 60 秒の猶予と「走っている run が無い」の条件は、実 LLM の試行の route refused の頻度で確かめていない。

## 提案
1. 項目 5 の branch を main に入れる時（親を経て）、上の 4 か所と launcher に加えて、`pilot_budget.py` に
   `stop --ledger <ledger> --out <out> --reason route_refused`（走っている試行を facts で settle し、`stopped_by` に理由を書く）を
   足し、launcher の exit 4 の経路で呼ぶ。
2. 実 daemon の試験（`test-long-horizon-pilot.sh`）に、config-stub の account の帳簿（`.celeris-usage.json`）を週次枠 0.97 にして
   route refused を起こし、launcher の exit 4 と raw の file を確かめる段を足す（release gate だけで走る）。

## 本番への移行
本番の daemon・config・DB は変わらない（pilot の driver と launcher だけ）。運用者の手順:
- 項目 5 の pivot の再試行を流すのは今どおり（この task を待たない。流す前に運用者が枠を手で確かめる）。この task の変更は、
  項目 5 の branch が main に入り、上の 4 か所が入ってから効く。
- runbook（`agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md`。項目 5 の branch で変わっているのでこの task では
  書き換えない）の『pivot の再試行』の『流した後に見るもの』に、次の行を足す:
  ~~~
  - **route を出せずに止めた試行（ADR 2026-12-14-pilot-route-refusal-stop）**: launcher が exit 4 で終わったら、試行の daemon が
    task の run の route を出せず（承認の account の枠切れなど）、driver が試行を止め、残りの試行を起こしていない。
    `<out>/ops/route-refused-<case>-<arm>-s<seed>.json`（止めた時点の写し）か `<out>/ops/<trial>.json` の op `route_refused` を読む。
    欄: `task`・`role`（起こせなかった run。`reviewer` か `worker`）・`reason`・`kind`（`quota` = 枠切れ・cooldown・認証、
    `config` = 宣言の不一致など、`unknown` = 理由が読めない）・`exclusions`・`accounts`（各 account の `excluded_reason`、
    `usage.seven_day`・`usage.five_hour` の `utilization` と `resets_at`、`cooldown`）・`quota_estimated`（最後の推定の `before`・`after`・
    `resets_at_utc`）・`refused_ts`・`waited_secs`。`accounts_error` があれば account の状態は読めていない。
    ```
    python3 -I -c 'import json,sys; o=json.load(open(sys.argv[1])); [print(k, o.get(k)) for k in ("task","role","reason","kind","exclusions","refused_ts","waited_secs","accounts_error")]; [print(a["account_id"], a["excluded_reason"], (a.get("usage") or {}).get("seven_day"), (a.get("usage") or {}).get("five_hour"), a.get("cooldown")) for a in o["accounts"]]; [print(q["account"], q["windows"]) for q in o["quota_estimated"]]' <out>/ops/route-refused-<case>-<arm>-s<seed>.json
    ```
    人に返すこと: 止まった時刻（`refused_ts`）、起こせなかった run（`task`・`role`）、account と `excluded_reason`・utilization・
    `resets_at`、止めた試行と起こさなかった残りの試行。流し直すかどうか・いつ流すか（`resets_at` の後か、別の account か）は人が決める
    （運用者は承認の account や上限を変えない）。`kind` が `config` か `unknown` なら枠切れではないので、`reason` と `exclusions` を
    そのまま写し、流し直す前に原因を確かめる。費用は `facts/<trial>.json` の `usage.usd` を既知の累計に足す（`pilot-budget.json` の
    `usd_spent` にはこの試行が入らない。未解決の 1）。
  ~~~

## 検査の結果
提出時の HEAD（基準 `git merge-base HEAD main`、main の同期は無し）で実行:
- `bash scripts/dev/test-affected.sh`: exit 0（989 秒）。long-horizon-pilot の単体試験 6 本（test_driver_usage 18・test_pilot_gate 33・
  test_pilot_effect 21・test_pilot_daemon 11・test_pilot_route 15・parent-eval-blind/test_driver 21、すべて OK）、test-runner-tmp の
  回帰試験、test-ts-verify 20 passed・0 failed、nextest（celeris・celeris-campaign・celeris-script・celerisctl・llm-proxy・task-dispatch）
  4277 passed・11 skipped、script bundle SKIP 0 件。test-affected.sh を変えたので ts-verify と crate の試験も対象になった。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0（86 秒）。
- `cargo fmt --all -- --check`: exit 0。
- `sh scripts/dev/progress-index.sh --check`: exit 0（ok）。
