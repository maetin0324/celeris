---
title: repro-chat — 試行の end の後に案件の CoS の chat run を起こした入力と再現の試験 after_end_chat_（直す前に落ちる）
tasks: [01M9N1PHJKP3VEQVC3MZ1W0M24]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# repro-chat（WU、pivot-fix5）

結論: 試行 1（launcher の log の `C11 new s1`。id は raw の `facts/`・`ops/` の 2 つの file のうち end が achieved の方の file 名）の end の 81 秒後に始まった chat run
`01M9N0PAVXQJF8CZXTE4WPK2TP` は、人の発言ではなく **daemon が自分で積んだ入力**から起きた。raw に chat run の入力（`input_message_id`）が
残っておらず試行の DB は消えたので、入力を 1 つには決められない。code の条件で次の 2 つに絞った。

- 候補 A: **root の完了のまとめ**（`cos_chat/root_done.rs` の `root_done_advance`。root は end の直前の約 850 秒に done）
- 候補 B: **受信箱の件の一次対応**（`cos_chat/triage.rs` の `triage_ingest` → `triage_launch`。案件の task の件は案件の CoS thread に入る）

どちらの経路も、chat run を起こす claim（`cos_chat/launch.rs` の `claim_queued`・`start_thread`、`cos_chat/triage.rs` の `triage_launch`、
task-core の `chat_run_claim_next`・`cos_triage_claim`）が案件の状態（`ProjectStatus::Paused`）を見ないので、driver が end の直後に案件を
pause しても chat run が起きる。両方の候補を、停止中の案件に入力を積んで tick する試験 2 件で再現した。直す前の code で 2 件とも落ちる
（nextest exit 100、TIMEOUT なし）。製品の code は変えていない。LLM・daemon は使っていない。本番には触れていない。

基準は `$CELERIS_WU_BASE`（task の branch の先端）。

## raw の証拠（時刻の並び）

raw: `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-stopped-20261212T1149Z`
（`ops/` と `facts/` の試行 1 の json、`ops/C11-new-s1.log`、`ops/launcher-pivot-run-20261212T1121Z.log`、`trials/` の試行 1 の dir）。

秒は試行の開始からの秒。開始 = end の時刻 11:36:05.691Z − 853.3 秒 = 11:21:52.391Z。ULID の時刻は先頭 10 文字（ミリ秒）を読んだ。

| 秒 | UTC | 出どころ | 出来事 |
|---|---|---|---|
| 571.1 | 11:31:23.4 | ops `strategy_v2_unanswered`、ULID | 決定 `01M9N0B85RXD…`（v2 の承認）が開く。代役は答えない（`standin.unanswered` 1） |
| 622.7 | 11:32:15.1 | ULID `01M9N0CTM8…`、invocations[16] | root の review の reviewer run（0.333 USD） |
| 850 | — | facts `invocations[18]`・`actors` | **CoS の chat run（以下 run 18）が claim された**（`started_at`）。`slot_wait_secs` 60（起動は約 910 秒） |
| 850.5 | 11:36:02.863 | `trials/…/goal-grader/o1/result.json` の `checked_at` | grader の判定（reached） |
| 850.7 | 11:36:03.048 | ULID `01M9N0KS786…`（root の `reviewer_runs[2]`）、invocations[17] | reviewer run（0.420 USD、規則 `pc/checkpoint/evaluate` の親の途中評価） |
| 851.1 | — | ops `state` | root が done |
| 852.2 | — | ops `state` | controller の phase が blocked（規則 `pc/reach-record` の問い） |
| 852.3 | — | ops `reach_record`、facts `human_ops` | driver が到達を記録（status 200） |
| 853.3 | 11:36:05.691 | ops `end`・`pause_after_end` | phase achieved、**試行の end**。直後の pause は status 200・`project_status` paused |
| 856.3〜856.4 | — | ops `wake_after_end`・`set_mode`・`wake_after_off` | 新しい root 0。mode off。off の後の wake は `added: false` |
| 859.4 | — | ops `after_off` | 決定 8 → 8、`pending_wakes` 0 |
| 934.3 | 11:37:26.653 | ops `runs_after_end.chat_runs`、invocations[19] | **chat run `01M9N0PAVXQJ…` が claim された**（以下 run 19）。`slot_wait_secs` 0、0.143 USD、completed |
| 961.7 | — | ops `drain` | drain の終わり（102.3 秒待った。`timed_out` []） |

- facts の `actors` の CoS は 0・2・2・106・410・506・571・**850**・**934** 秒。end の後に始まったのは run 19 だけ（`runs_after_end.chat_runs` 1 件、
  `task_runs` []）。
- 人の操作（facts `human_ops`）は 0 秒の `project_request` と 852 秒の `reach_record` だけ。`reach_record` は roadmap の API で、chat の
  message ではない。driver は end の後に CoS の thread に message を書かない（付記 2026-12-11（pivot-fix4）D5）。
- run 18 は end の前（850 秒）に claim され、枠待ちの後、end の後の約 910 秒に起動した。`runs_after_end` は `started_at`（claim の時刻）で
  比べるので run 18 は数えない。
- 同じ thread に生きた run は 1 本だけ（`chat_run_claim_next`・`cos_triage_claim` が確かめる）。run 18 と run 19 が同じ案件の thread なら、
  run 19 は run 18 が終わった後の最初の tick に claim された。その入力は run 18 が生きている間（850〜934 秒、end の前を含む）に積まれていた
  ことになる。

## 入力の候補と code の位置

chat run を起こす口は、`CosChatLaunch::tick_cos_chat_launch`（`crates/task-dispatch/src/dispatcher/cos_chat/launch.rs:294`）の中で次の順に
呼ばれる。`triage_ingest` → `root_done_tick` → `claim_queued`（launch.rs:429）→ `relay_rejudge`（:473）→ `plan_rejudge`（:512）→
`triage_launch`（triage.rs:706）。どの口も案件の状態を見ない。driver の `read_chat_runs`（`scripts/dev/long-horizon-pilot/pilot_drain.py:54`）は
`chat_threads.project_id` が試行の案件の thread だけを数える。

### 残る候補

- **A: root の完了のまとめ**。`root_done_ingest`（root_done.rs:102）が events の `Transitioned{to: Done}` を読み、`root_done_advance`（root_done.rs:197）の
  `New` の枝が、事実の入力を `cos_thread_for_task`（案件の CoS thread）に `chat_message_post` で置く（`client_message_id` は `root-done:…`。
  API の `chat_message_post_as` を通らないので author を持たない）。同じ tick の `claim_queued` → `start_thread`（launch.rs:562）→
  `chat_run_claim_next`（`crates/task-core/src/chat/run_store.rs:361`）が claim する。`facts_unless_delivery_waits` が取り込み・release の準備を
  待つ間（上限 3600 秒）は入力を置かない。root は約 850 秒に done になったので、待ちが無ければ run 18 がこの入力に当たる（同じ tick で ingest・
  入力・claim が起きる。850 秒の claim と合う）。待ちがあった、または run 18 が別の入力だったなら、まとめは thread が空くまで待って run 19 になる。
- **B: 受信箱の件の一次対応**。`triage_ingest`（triage.rs:369）が派生の受信箱（`task_ops::human_inbox`。events の cursor で触れた task だけ）・
  notice・停滞の見張りの件を `cos_inbox_items` に入れる。件の thread は `item_thread`（`crates/task-core/src/chat/triage.rs:52`）が task の root の
  案件で決め、案件の task の件は案件の CoS thread に入る。`triage_launch`（triage.rs:706）→ `start_thread(ClaimSource::Triage)` →
  `cos_triage_claim`（task-core chat/triage.rs:268）が最大 20 件を 1 本の run に束ねる。thread に生きた run があると件は pending のまま残り、
  run が終わった後の最初の tick で claim される（run 19 の 934.3 秒と合う）。end の前後に案件の task の件が新しく出たか（root の done・
  controller の決定が触れた task の件）は raw に無い。

### 除いた候補（raw と code の条件）

- 人の発言: driver は end の後に message を書かない。`human_ops` に chat の操作が無い。
- controller の CoS 入力（`ProjectEffect::QueueCosInput`、`project_decider_ts.rs:901`。`project_controller_queue_cos_input` が案件の固定 thread に
  `role=system` で積む）: 作るのは `replan` の proposal だけで、試行 1 の規則（ops `rules`）に replan の規則が無い。積む時に
  `effect_gate_open_tx` が案件の状態を見る。
- controller の問い（`pc/reach-record` → `open_escalation`、`project_wake.rs:855`）: notice の `task_id` が None なので `item_thread` は
  統括の thread（`project_id` NULL）に入れる。driver の `chat_runs` に数えられない。
- 失敗した daemon の依頼の積み直し（`fallback.rs:669` の `chat_system_queue_retry_failed`）: facts の `cos_run_failures` が `{}`。
- `relay_rejudge`・`plan_rejudge`: 人の取り次ぎ（relay）か、人が答えた計画の承認が要る。試行 1 で人は決定に答えていない（`standin.answered` 0）。
  可能性は低いが、DB が無いので 0 とは確かめられない（未確認）。

## 付記 pivot-fix4 D5 の仮定が外れた理由

付記 2026-12-11（pivot-fix4）D5 は「案件の CoS の chat run は案件の停止で止めない。driver は end の後に CoS の thread に message を書かない」とし、
end の後に始まる chat run は人の発言からだけ起きると仮定した。実際は次の 2 点で外れた。

1. daemon 自身が案件の CoS thread に入力を積む（root の完了のまとめ・受信箱の件。上の A・B）。どちらも人の発言ではなく、claim の口は案件の
   停止を見ない。
2. end の前に積まれた入力も、thread が空くのを待って end の後に claim される（同じ thread の run 18 が 850〜934 秒に生きていた）。drain は
   走る run を待つが、積まれて待っている入力は待たず、止めもしない。

## 停止中の案件で人以外の入力が chat run になる経路の一覧（直す前の code）

| 口 | code | 入力 | 停止を見るか |
|---|---|---|---|
| root の完了のまとめ | root_done.rs:197 → launch.rs:429 `claim_queued` → run_store.rs:361 | `root-done:` の入力（author 無し） | 見ない（試験 1 で再現） |
| 受信箱の件の一次対応 | triage.rs:369 `triage_ingest` → triage.rs:706 `triage_launch` → task-core chat/triage.rs:268 | 派生の受信箱・notice・停滞の見張り・起動時の照合の件 | 見ない（試験 2 で再現） |
| controller の CoS 入力 | project_wake.rs の `apply` → `project_controller_queue_cos_input` → `claim_queued` | `pc-input:` の `role=system` | 積む時だけ見る。停止の前に積まれた入力は停止の後に claim される |
| 失敗した daemon の依頼の積み直し | fallback.rs:669 → `claim_queued` | `role=system` の依頼の `#<n>` | 見ない |
| 安全網の後のまとめの依頼 | fallback.rs:700 `chat_system_queue_once` → `claim_queued` | `role=system` | 見ない（入る thread は未確認） |
| 取り次ぎ・計画の承認の再判断 | launch.rs:473・512 → `launch_rejudge` | 人が答えた後の件 | 見ない |
| 枠待ち・route の再試行 | launch.rs:386 `retry_slot_waits`、`retry_routes` | 停止の前に claim 済みの run | 見ない（run 18 は end の前に claim され、end の後に起動した） |

## 試験

file: `crates/task-dispatch/src/dispatcher/tests/after_end_chat.rs`（`cos_chat_triage.rs` の子 module。同じ `Fixture`：偽のアダプタ `sh -c`、
CoS 有効、注入した時計、一時ディレクトリ）。どちらも案件と案件の CoS thread を作り、`project_set_status_tx` で案件を `Paused` にした後に入力を積み、
1 tick で案件の thread の `chat_runs` が 0 であることを期待する。

- `after_end_chat_root_done_summary_of_a_paused_project_starts_no_cos_run`（候補 A）: 停止中の案件の root を reviewing から done にする。
- `after_end_chat_inbox_item_of_a_paused_project_starts_no_triage_run`（候補 B）: 停止中の案件の task に問い（`QuestionRaised`、blocked）を置く。

守る不変条件: 停止中の案件の CoS thread では、人の発言でない入力（root の完了のまとめ・受信箱の件）から chat run が起きない（付記 pivot-fix4 D5 の
「end の後の新しい run 0」、runbook『流した後に見るもの』の `runs_after_end.chat_runs` が []）。

既存の試験で検出できない理由: 停止の試験（`strategy_rewrite_end.rs`・`task_waits.rs`・`project_recovery.rs`）は task の dispatch・review・
controller の評価だけを見て、CoS の chat の tick（`tick_cos_chat_launch`）を通さない。CoS の chat の試験（`cos_chat_root_done.rs`・
`cos_chat_triage.rs`）は案件を止めない。

試験は「停止の後に積んだ入力」だけを見る。「停止の前に積まれ、停止の後に claim される入力」（run 19 の並び）は、claim の口で停止を見る直しなら
同じ試験で通る。積む口だけで止める直しでは通らないので、leaf fix-chat はこの並びの試験も足す（下の提案）。

## 落ちた出力の要点（提出時の HEAD で実行）

```
cargo nextest run -p task-dispatch --lib after_end_chat_
  FAIL dispatcher::tests::cos_chat_triage::after_end_chat::after_end_chat_inbox_item_of_a_paused_project_starts_no_triage_run
    panicked at crates/task-dispatch/src/dispatcher/tests/after_end_chat.rs:104:5:
    assertion `left == right` failed: a paused project's CoS thread started a triage chat run from an inbox item
      left: 1  right: 0
  FAIL dispatcher::tests::cos_chat_triage::after_end_chat::after_end_chat_root_done_summary_of_a_paused_project_starts_no_cos_run
    panicked at crates/task-dispatch/src/dispatcher/tests/after_end_chat.rs:87:5:
    assertion `left == right` failed: a paused project's CoS thread started a chat run from the root-done summary
      left: 1  right: 0
  Summary [0.592s] 2 tests run: 0 passed, 2 failed, 2089 skipped
exit 100（TIMEOUT・保険切れなし）
```

## 検査（提出時の HEAD で実行）

- `cargo fmt --all -- --check`: exit 0（`cargo fmt --all` で mod の並びを直した後）。
- `cargo clippy -p task-dispatch --all-targets -- -D warnings`: exit 101。指摘 4 件は全てこの WU が触れていない file
  （`dispatcher/tests/goal_loop_impl_e2e.rs:1359`、`dispatcher/tests/review_unlaunched_reviewer.rs:112`、`dispatcher/tests/human_gates.rs:759`、
  `review/goal_grader_tests.rs:188`）。`after_end_chat.rs` への指摘は無い。製品の code を変えていないので、task の検査コマンド
  `cargo clippy --workspace -- -D warnings`（試験を含まない）の結果は変わらない。
- `bash scripts/dev/test-affected.sh` は走らせていない（再現の試験が意図して落ちるので exit 100 になる。WU の受け入れ条件にも無い）。
- 変えた file: `crates/task-dispatch/src/dispatcher/tests/after_end_chat.rs`（新規）、`crates/task-dispatch/src/dispatcher/tests/cos_chat_triage.rs`
  （`mod after_end_chat;` の 2 行）、この記録。

## 未解決事項

- run 19 の入力が A と B のどちらかは決められない（試行の DB が消えた。invocations と `runs_after_end` は入力の message を写さない）。
  driver の `runs_after_end` に chat run の入力の種類（`chat_messages.client_message_id` の接頭辞・role・`cos_inbox_items` の件数）を写せば
  次の試行で決まる（提案）。
- 段 repro の統合（integrate-repro）は repo の検査（test-affected.sh）を流すので、この試験と repro-usage の `usage_gap_` の試験で落ちる見込み。

## 提案

- leaf fix-chat: 停止は claim の口で見る（`chat_run_claim_next`・`cos_triage_claim`・`launch_rejudge` の claim と、`retry_slot_waits` の起動）。
  積む口だけで止めると、停止の前に積まれた入力（run 19 の並び）が残る。入力は消さずに待たせ、再開の後に claim する（件を失わない）。
  人の発言は止めない。root の完了のまとめは author を持たない `chat_message_post` で置かれ、人の発言は `chat_message_post_as`（author あり）で
  置かれるので、人の発言かどうかは role だけでなく author か `client_message_id` の接頭辞で分けられるか確かめる。
- leaf fix-chat の試験に「停止の前に積まれ、停止の後に claim される入力」と「停止中でも人の発言は claim される」「再開の後に待っていた入力が
  claim される」を足す。
