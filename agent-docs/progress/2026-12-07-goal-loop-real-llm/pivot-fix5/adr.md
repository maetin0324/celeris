---
title: adr — reviewer・planner の run の終端の usage の写し方と、停止中の案件の CoS thread の claim の保留を決め、ADR に付記 pivot-fix5 を書く
tasks: [01M9N1PHJKP3VEQVC3MZ1W0M24]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# adr（WU、pivot-fix5）

結論: [ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の末尾に「付記 2026-12-12（pivot-fix5）」（D1〜D4）を、
[ADR 2026-12-09-unlaunched-reviewer-run-usage](../../../adr/2026-12-09-unlaunched-reviewer-run-usage.md) の末尾に短い付記 2026-12-12（pivot-fix5）を足した。
code・scripts は変えていない。LLM・daemon は使っていない。本番には触れていない。基準は `$CELERIS_WU_BASE`。

- D1: 終端（`task_worker::Terminal`）の usage を返す処理を `Terminal` の method 1 つにまとめ、`run_end_of`（side review・planner）・`run_settlement::settle_terminal`
  （worker）・`review::run_reviewer_inner`（final review）・`cos_chat/rollover.rs` の `outcome_usage`（chat）・`claude_code.rs` の `terminal_usage_slot` の 5 つの
  同じ match を消す。`Err(AdapterError)` は `Spawn` だけを ADR 2026-12-09 D1 と同じ費用 0 にし、他は `None`。費用 0 の値は `task_core::Usage` の構築の関数 1 つ。
- D2: 停止中（`projects.status = 'paused'`）の案件の CoS thread では、`chat_run_claim_next`・`cos_triage_claim`・`cos_triage_relay_claim`・
  `cos_triage_plan_rejudge_claim` が claim の transaction の中で同じ helper を呼び、人の発言（`metadata.author` のある入力）以外を claim しない。入力は queue・
  pending に残り、再開の後に claim される。付記 pivot-fix4 D5 の「CoS の chat run は案件の停止で止めない」を置き換えた。
- D3: driver の op `usage_null_runs`（`kind`・`run_id`・`role`・`status`・`outcome`・`started_at`・`finished_at`、1 本以上のときだけ）。
- D4: 接頭辞 `usage_gap_`（Rust・Python）・`after_end_chat_` の表、stub の手順、変えないもの。

## code で確かめた事実（file:line は提出時の HEAD）

### D1
- `crates/task-dispatch/src/health_review/design_gate.rs:562-612` `run_end_of`: `Err` → `None`、`Terminal::Question` → `None`、`Terminal::Error` → `None`。
  他の variant は usage を返す。呼び出しは `design_gate.rs:428`（`on_side_review_finished`）と `dispatcher/planner_flow.rs:38`。
- `crates/task-dispatch/src/run_settlement.rs:264-378` `settle_terminal`: 全 variant の usage を残す（`:307` に ADR 2026-10-20-mlsys-main2-fixes D5 の注記）。
  `settle_adapter_failure`（`:383-`）は全ての `Err` に `None`。
- `crates/task-dispatch/src/review.rs:1572-1645` `run_reviewer_inner`（final review）: `Question` の枝（`:1577`）だけ `record.usage` を書かない。
- `crates/task-dispatch/src/dispatcher/cos_chat/rollover.rs:329` `outcome_usage`: 全 variant の usage、`Err` は `None`。
- `crates/task-worker/src/claude_code.rs:379-392` `terminal_usage_mut`・`terminal_usage_slot`: 全 variant の欄の可変参照。
- `crates/task-worker/src/adapter.rs:102-117` `AdapterError`: `Spawn` は `#[source]` だけで `From` が無い。`Spawn` を作るのは
  `task-worker/src/subprocess.rs:136`（`spawn_after_notice` の `command.spawn()` の失敗）、`task-dispatch/src/dispatcher/workspaces.rs:64`（`workspace_error_to_adapter` の
  `Unreachable`）、`task-worker/src/acp.rs:638`（`kill_and_classify`、ACP の Phase A の分類できない失敗）の 3 か所だけ（試験を除く grep）。
  `subprocess.rs:133` の起動前通知の失敗は `Other`。
- `crates/task-dispatch/src/dispatcher/review_verdict.rs:41-48` D1 の枝の費用 0 の usage は struct を直接書いている。

### D2
- `crates/task-core/src/chat/run_store.rs:361` `chat_run_claim_next`: `queue_order` の先頭の候補だけを見る。`queue_paused` は interrupt でない先頭を止める（`:401`）。
  案件の状態は読まない。
- `crates/task-core/src/chat/store.rs:464` `queue_order`: role `user`・`system` の queued を interrupt → role `user` → `seq` の順。
- `crates/task-core/src/chat/store.rs:1464-1480` `message_post_with`: role は常に `user`、author は `MessageProvenance.author` があるときだけ `metadata.author` に書く。
  `chat_message_post`（`:880`）は author 無し、`chat_message_post_as`（`:895`）は author あり。`crates/task-core/src/chat/mod.rs:233-237` の `ChatMessage.author` の doc は
  「CoS / system の message と記録の前の message には無い」。
- author を書く口: `crates/task-api/src/chat/mod.rs:304-310`（`post_message`、`caller.actor()`）、`:357`（`post_relay`）、`crates/task-core/src/discussion_exchange/store.rs:470`、
  `crates/task-core/src/proposal_review.rs:249`。`crates/task-api/src/principal.rs:66-73` の `actor()` は `human:`・`operator:`・`mcp:`・`cos:`。
- author の無い入力: `crates/task-dispatch/src/dispatcher/cos_chat/root_done.rs:251`（`chat_message_post`、role `user`、`client_message_id` は `root-done:…`）、
  `crates/task-dispatch/src/dispatcher/cos_chat/control.rs:332-347`（`cos-recover:` の続き、interrupt、`reply_to_id` は元の入力）と `task-core chat/run_store.rs:918`
  `chat_run_takeover`、`crates/task-core/src/chat/project_controller_input.rs:33`（`pc-input:`、role `system`）、`crates/task-core/src/chat/triage.rs:109` `bind_claim_tx`（role `system`）。
- `crates/task-core/src/chat/system_request.rs:72` `chat_thread_has_queued_user` は role `user` を「人の発言」と数える（root の完了のまとめも当たる）。
- `crates/task-core/src/chat/triage.rs:268` `cos_triage_claim`、`chat/relay_rejudge.rs:104` `cos_triage_relay_claim`、`chat/plan_rejudge.rs:58`
  `cos_triage_plan_rejudge_claim`: どれも案件の状態を読まない。`cos_chat/launch.rs` の `launch_rejudge` は claim の closure で後の 2 つを呼ぶ。
- `crates/task-dispatch/src/dispatcher/cos_chat/fallback.rs:655-705`: 失敗した要約の依頼の積み直しと安全網の後のまとめの依頼は統括の thread
  （`cos_general_thread_id`・`cos_general_thread_ensure`）に積む。`fallback.rs:1-30` の安全網は queue が止まっている件も `fallback_after_secs` で人に回す。
- `crates/task-dispatch/src/dispatcher/cos_chat/slot_wait.rs:57` `step`: 期限（`started_at + max_wall_secs`）で `SlotWaitExpired` の失敗として閉じる。
  `cos_chat/launch.rs` の `retry_slot_waits` と `cos_chat/routes.rs:86` の `retry_routes` は claim 済みの run を扱う。
- `crates/task-core/src/store/projects.rs:160` `halted_projects_locked` は paused・cancelled・アーカイブを dispatch の停止に数える（D2 は paused だけを対象にした。理由は付記）。

### D3
- `crates/task-core/migrations/0026_execution.sql:34-44`: `runs` に outcome の列は無い（`status`・`usage_json`・`started_at`・`finished_at` はある）。outcome は
  `WorkerFinished` の event から読む、と付記に書いた。
- `scripts/dev/long-horizon-pilot/driver.py:58` `collect_usage`・`:575` `runs_started_after`・`:1682` `note_runs_after_end` が一時 DB を読む既存の箇所。

## 決めたことと理由（要点。本文は付記）
- D1 の写し方の置き場を `Terminal` の method にしたのは、終端の型の owner が task-worker で、dispatcher（worker・side review・final review・chat）と adapter
  （claude_code）が同じ match を持っていたため。`run_end_of` に Error・Question の枝の usage を足すだけだと、5 つ目の同じ match が残る。
- `Spawn` だけを費用 0 にしたのは、作る 3 か所がどれも prompt の前で、variant の条件で決まるため。`Other` の起動前通知の失敗は文の中身でしか分けられないので
  含めない。worker の run と final review の `Err` は範囲外にした（C11 で観測していない。費用不明で止める側に倒れる）。
- D2 を claim の口に置いたのは、停止の前に積まれた入力（試行 1 の run 19 の並び）も止められ、積む口ごとの二重の判定が要らないため。判定は claim と同じ
  transaction で読むので窓が無い。`cos_chat` の launch の module（閾値超え）に行を足さない。
- 人の発言を author で分けたのは、root の完了のまとめが role `user` で、`client_message_id` は client が選ぶ任意の文字列のため。

## 実行した command と結果（提出時の HEAD で実行）
- 検査の command と exit code は下の「検査」に書いた
- `cargo`・`test-affected.sh` は走らせていない（文書だけの WU。WU の受け入れ条件にも無い）

## 検査

- `sh scripts/dev/check-doc-links.sh && sh scripts/dev/check-adr-numbers.sh` → exit 0（`check-doc-links: ok`、`check-adr-numbers: ok (496 files)`）
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）
- WU の check 1（付記の見出し・`run_end_of`・`usage_gap_`・`after_end_chat_`・`usage_null_runs` の grep）→ exit 0
- 範囲の check（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ 変えた path は `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md`・
  `agent-docs/adr/2026-12-09-unlaunched-reviewer-run-usage.md`・この記録の 3 つだけで、範囲外 0（`crates/`・`scripts/` は変えていない）

## 未解決
- 試行 1 の run 19 の入力が root の完了のまとめと受信箱の件のどちらかは決められない（repro-chat の未解決と同じ）。D2 はどちらも止める。
- worker の run（`settle_adapter_failure`）と final review（`run_reviewer_inner` の `Err`）の `AdapterError::Spawn` は今も `None` で費用不明に数える。
  本番で起動前の失敗が予算の guard を止める例が出たら、別の task で `lease`・`budget` の設計 review を通して同じ判定（`AdapterError` の method）を当てる（提案）。

## 提案
- leaf closeout は、`pivot-fix5.md` の『本番への移行』に D2 の本番の挙動の変化（停止中の案件の CoS の run の保留と、受信箱の件の安全網）を写す。
