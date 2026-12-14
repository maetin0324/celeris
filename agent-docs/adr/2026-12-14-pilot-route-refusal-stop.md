---
tasks: [01M9SV6X6EQ4R03FWK3QS1WSR7]
---
# ADR 2026-12-14: pilot の試行の daemon が route を出せなくなったら、driver が理由を raw に書いて試行を止める

- 状態: 採用。
- 決めた人: task 01M9SV6X6EQ4R03FWK3QS1WSR7 の worker（人 rmaeda の 2026-12-14T08:30:28Z の決定による起票。止め方・op の形・exit は
  この task の設計に任された）。
- 関係: [ADR 2026-11-06-cos-run-launch-accounting-and-drain](2026-11-06-cos-run-launch-accounting-and-drain.md)（枠待ちの判定
  slot_only_wait・drain）、[ADR 2026-11-07-pilot-drain-shared-deadline](2026-11-07-pilot-drain-shared-deadline.md)（共有の期限）。

## 背景
2026-12-13 の項目 5（task 01M985CY47M9DDTT43VJNZPJYG）の pivot の再試行 6 回目（試行の root 01M9RTVKC5PB）で、23:12:54Z に root の
worker の run が終わって reviewing に入った直後、試行の一時 daemon が quota_estimated（承認の account の seven_day 0.84→0.97、
除外の閾値 0.97 に達した）を記録した。daemon は `route refused: no declared route candidate for harness claude_code is eligible`
で reviewer の run を起こさなかった。driver（`scripts/dev/long-horizon-pilot/driver.py`）の `wait_end` は controller の phase と
root の status だけを見て待ち、理由を出さずに約 28 分止まった。人が launcher に SIGINT を送り（exit 130）、launcher が一時 dir を
消したので、止まった理由は raw に残らなかった。

daemon は route を選べなかった task の events に worker_progress を 1 行書く（run_id `routing`、msg
`route refused: <理由>; selection: <JSON>`。`task-dispatch` の `dispatcher/route_select.rs` の `record_route_selection` と
`dispatcher/dispatch_run.rs` の `note_route_refusal`）。同じ task には route が通るまで 1 回だけ書く。selection の `rejections` の
`reason` は `task_core::llm_route::ExclusionReason` の名で、週次枠の枯渇（`accounts::evaluate` の `SevenDayExhausted`）は
`route_state.rs` で account の残り 0 になり `AccountQuota` になる。

## 決定

### D1 検知（`pilot_route.py` の `RefusalWatch`）
driver の `wait_end` が 1 秒ごとに `RefusalWatch.poll()` を呼ぶ。poll は試行の DB を読み取り専用で開き、案件の task の新しい events
（`worker_progress`・`worker_started`・`quota_estimated`）を読む。次の 4 つが **60 秒（`GRACE_SECS`）** 続いたら止める:
1. route refused の行が枠待ちでない。除外理由に枠の理由（`SourceConcurrency`・`AccountConcurrency`・`CosRunLimit`。
   `ExclusionReason::is_slot` が真の理由）が 1 つでもあれば待つ。`admit_source` は account のどれかに枠以外の理由があれば
   候補の理由を枠以外にするので、枠の理由が出る候補はどの account も枠待ちで、走っている run が終われば空く。
2. その task が run を待つ status（`ready` = worker の run、計画の要る task では planner の run。`reviewing` = reviewer の run）の
   まま。違う status になった task の行は捨てる。
3. その task にその後の `worker_started` が無い（route が通れば捨てる）。
4. 案件に走っている run が無い（`runs` の `finished_at` が無い行、`chat_runs` の終わっていない行）。run が走っている間は止めず、
   最後に run を見た時から 60 秒数える（account が複数あり、1 つが枯渇・1 つが使用中のとき、使用中の run が終われば route が通る）。

selection が読めない行は止める側に倒す（kind `unknown`）。60 秒は daemon の次の tick で route が通る余地と、cooldown の短い
切れを待つ幅で、検知までの時間は「route refused の行から 60 秒 + poll 1 回（約 1 秒）」、run が走っていれば「最後の run が終わって
から 60 秒 + 1 秒」。待つ時間は共有の期限を超えない（`wait_end` の loop の条件のまま）。

### D2 止め方と raw の op
- **止めるのはその試行**。driver は op `route_refused` を ops に足して `wait_end` を返し、ほかの終わり方と同じ後始末（`after_end`
  の wake の検査・mode off・drain・daemon の停止）と `collect`（facts・`ops/<trial>.json`）を通す。facts を書くので、止める前に
  走った run の費用は今どおり数える（`collect_usage`・pilot_gate は変えない）。
- **pilot 全体も止める**。driver は exit 4 で返し、launcher は残りの試行を起こさない（同じ承認の account を使うので、後の試行も
  route が出ない）。
- 止める時、`RefusalWatch` は同じ記録を `<out>/ops/route-refused-<case>-<arm>-s<seed>.json` に直ちに書く。drain が長い・後の手順が
  落ちる・人が途中で止めるときにも理由を raw に残すため。正本は `ops/<trial>.json` の op で、この file は止めた時点の写し
  （書き換えない）。
- op `route_refused` の欄（driver の op の `step`・`at` に加えて）:
  - `task`・`title`・`root`（親の無い task か）・`task_status`・`role`（`worker` か `reviewer`）: 起こせなかった run。
  - `refused_event_id`・`refused_ts`（daemon が書いた時刻）・`reason`（`route refused:` の後の理由の文）・`harness`・
    `kind`（`quota` = 除外理由に `SourceQuota`・`AccountQuota`・`Cooldown`・`AuthFailed`・`CosReservation` がある、
    `config` = それ以外（候補が無い・宣言の不一致など）、`unknown` = selection が読めない）・`exclusions`（`source`・`model`・`reason`）。
  - `grace_secs`・`waited_secs`（行を見てから止めるまでの秒）。
  - `accounts`: 止める時に daemon の `GET /api/v1/llm/accounts` を 1 回読み、各 account の `source_id`・`account_id`・`implicit`・
    `in_use`・`excluded_reason`（`seven_day_exhausted` など）・`cooldown`（`until`・`reason`）・`usage`（`five_hour`・`seven_day`・
    `one_month` の `utilization`・`resets_at`、`status`・`observed_at`・`source`）を写す。account の dir は写さない。読めなければ
    `accounts` は空で、`accounts_error` に理由を書く（止める判定は変えない）。
  - `quota_estimated`: 案件の task の最後の quota_estimated（source・account ごと）の `run_id`・`task`・`source`・`account`・
    `windows`（`window`・`before`・`after`・`used_pct`・`resets_at` と UTC の `resets_at_utc`）。

### D3 exit
- driver: route refused で止めた試行は、`collect` まで済ませてから **exit 4**。ほかは今どおり（0 = 書いた、1 = 失敗）。
- launcher（`scripts/dev/long-horizon-pilot-llm.sh`）: driver の exit 4 で残りの試行を起こさず、終わった試行を採点し（grade・
  pilot_gate judge）、**exit 4** で終わる。採点と gate の失敗（exit 1）は exit 4 より先に出る。gate が pass でなくても exit 4 を返す
  （gate の結果は `grade/pilot-gate.json`）。既存の意味と重ならない: 0 = 全試行が終わり採点できた、1 = 失敗、2 = 使い方の誤り・
  承認が無い、3 = gate が pass でない（項目 5 の branch の launcher では止める条件で止めた場合も）、130 = 人の SIGINT（shell の既定）。
- launcher は試行の log（`<out>/ops/<case>-<arm>.log`）を driver の exit によらず `<out>` に写す（前は成功の時だけ写し、失敗の時は
  一時 dir と一緒に消えた）。

### D4 範囲の外
- CoS の chat run の route の失敗は扱わない。daemon は route を選べない chat run を起動前の失敗（`prelaunch_reason`
  `route_unavailable`）で閉じるので、試行は黙って待たない（`cos_run_failures` に数える）。
- 枠待ちだけの行（D1-1）が長く続く場合（使用中の run が戻らない等）は止めない。共有の期限（`wall_limit`）が上限になる。
- 試行の前の setup（項目 5 の branch の戦略 v1 の setup の待ち）は watch しない（本 task の main の driver に setup は無い）。
- daemon・本番の DB・config は変えない。代役の規則・承認（approval-item5.json）・上限（USD・壁時計）・runs_after_end の条件・
  pilot_gate.py・check_outcome.py・評価器の prompt は変えない。

## 試験
`scripts/dev/long-horizon-pilot/test_pilot_route.py`（LLM 0、`test-affected.sh` の long-horizon-pilot の単体試験に足した）:
全 migration を当てた一時 DB に 2026-12-13 の形（worker の run の後の quota_estimated と `AccountQuota` の route refused、root は
reviewing）を置き、driver の `wait_end` を偽の時計（`time.time`・`time.sleep` を差し替え、sleep は時計を進めるだけ）で回す。
直す前の driver は期限まで待って op `wall_limit` だけを書き（落ちる）、直した後は 60 秒前後で op `route_refused`（account・
utilization・resets_at・役割・task）を ops と raw の file に書いて返り、`main` は exit 4 になる。D1 の各条件（枠の理由・route の通過・
status の変化・走っている run と chat run・API の失敗・他の案件）も同じ file で試す。
