---
title: pivot-fix5 — 試行の reviewer の run の usage が null になる経路と、試行の end の後に起きる案件の CoS の chat run の修復
tasks: [01M9N1PHJKP3VEQVC3MZ1W0M24]
status: done
updated: 2026-12-12
completed: 2026-12-12
---
# pivot-fix5 — 試行の reviewer の run の usage が null になる経路と、試行の end の後の案件の CoS の chat run の修復

完了日: 2026-12-12

人の指示（rmaeda、2026-12-12 11:51Z、operator の取り次ぎ 01M9N1G2N27R「直してから流し直す」）で、pivot-fix4 の直しの上の実 LLM の C11 new の再試行
（2026-12-12 11:21:49Z〜11:49:10Z、raw は `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-stopped-20261212T1149Z`、
launcher の log は `ops/launcher-pivot-run-20261212T1121Z.log`）を止めた 2 つの不具合を直した。launcher は exit 3、`stopped_by=usd_missing` だった。

試行は launcher の名（`C11 new s1`・`C11 new s2`）で書く。試行の id は raw の `ops/`・`facts/` の file 名にある。
基準は `git merge-base HEAD main`（この記録の unit closeout は `$CELERIS_WU_BASE`）。実 LLM の run は起こしていない。本番に触れていない。

## 結論
- (1) 試行 2 の invocations[16]（603 秒、role reviewer、usage null）と [17]（605 秒、0.3855126 USD）は、失敗した root `01M9N0R9ETJW9QP34SZ337JPHW` の
  **親の途中評価**の reviewer run の試行 1・2 である。閉じるときの usage を取る `health_review/design_gate.rs` の `run_end_of` が、`Terminal::Error`・
  `Terminal::Question` で adapter が運んだ usage を捨て、`Err(AdapterError)` に `None` を返していた。この経路は ADR 2026-12-09-unlaunched-reviewer-run-usage の
  D1（final review の `on_review_finished` の枝）を通らない。直しは付記 2026-12-12（pivot-fix5）D1: 終端の usage の取り出しを `Terminal::usage` の 1 か所にまとめ、
  `run_end_of` は Error・Question の usage を残す。`Err` は prompt を送る前と variant で決まる `AdapterError::Spawn` だけを費用 0（`Usage::before_prompt`）で閉じ、
  他の `Err` と usage を返さない終端は今どおり `None`（費用不明で止める。`budget-unknown-cost-stops` を保つ）。
- (2) 試行 1 の end（853.3 秒、11:36:05.691Z）の 81 秒後（11:37:26.653Z）に始まった案件の CoS の chat run `01M9N0PAVXQJF8CZXTE4WPK2TP` は、人の発言ではなく
  daemon が案件の CoS thread に積んだ入力から起きた。候補は root の完了のまとめ（`cos_chat/root_done.rs`）か受信箱の件の一次対応（`cos_chat/triage.rs`）で、
  試行の DB が消えたので 1 つには決められない。どちらも、claim の口が案件の停止（`ProjectStatus::Paused`）を見なかったことが原因である。直しは付記 D2:
  停止中の案件の CoS thread では claim の口 4 つ（`chat_run_claim_next`・`cos_triage_claim`・`cos_triage_relay_claim`・`cos_triage_plan_rejudge_claim`）が
  author のある入力（人の発言）だけを claim する。他の入力は消さずに queue・pending に残り、再開の後に claim される。停止中も人の発言で CoS と話せる。
- driver は usage の無い終わった案件の run が 1 本以上ある試行で、その行（`kind`・`run_id`・`role`・`status`・`outcome`・`started_at`・`finished_at`）を
  raw の op `usage_null_runs` に写す（付記 D3）。`collect_usage` の数え方は変えていない。
- stub の手順（`test-strategy-pivot-stub.sh`）は exit 0。`runs_after_end` の `task_runs`・`chat_runs` は []、`grade/pilot-gate.json` の gaps の `run_usage_null`・
  `usd_missing` は 0、op `usage_null_runs` は無い（下の『stub の手順の結果』）。
- C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・`collect_usage` の数え方・評価器の prompt・rubric・`approval-item5.json`・skill は変えていない。
- 実 LLM の C11 の再試行は未実施。人（運用者）が [runbook.md](runbook.md) の『pivot の再試行』で流す。

## (1) usage の無い reviewer の run の行ができた経路と直し
詳細は [pivot-fix5/repro-usage.md](pivot-fix5/repro-usage.md)・[pivot-fix5/fix-usage.md](pivot-fix5/fix-usage.md)。

### raw の証拠
- `facts/` の試行 2 の `invocations` の reviewer の行: 4（66 秒、0 USD）・6（112）・9（365）・15（546、0.3026161）・**16（603、`usage: null`）**・**17（605、0.3855126）**。
  `usage.missing` は `run_usage_null:1`、`questions` は `["budget:usd_unknown:2026-12-12"]`。
- `ops/` の試行 2 の `reviews[0]`（root `01M9N0R9ETJW9QP34SZ337JPHW`）の `reviewer_runs` の 4・5 本目が `01M9N19M3235XQZMC5YPYN9STW`（ULID の時刻 11:47:58.690Z）と
  `01M9N19P77RHA0YAZWEX8FJADK`（11:48:00.871Z）。試行の t0（11:37:55.088Z）を引くと 603.6・605.8 秒で、invocations 16・17 の `at` と合う。
- op `state`: root は 366.1 秒から `failed`。規則は `pc/checkpoint/evaluate` → `pc/review-failed/strategy-next/evaluating` → `pc/guard/budget`。
  評価の待ちの間に予算の guard が費用不明で案件を `blocked`（666.4 秒）にした。

### 経路（code の位置）
1. `crates/task-dispatch/src/review/parent_evaluation.rs` の `launch_all`: root に実行中の `evaluate` の判断があり、試行が上限（既定 2）未満なら
   `start_side_review(.., SideReviewKind::ParentEvaluation)` を呼ぶ。root の `failed` は条件に入らない。
2. `crates/task-dispatch/src/health_review/design_gate.rs` の `start_side_review`: `WorkerStarted{role: reviewer}` と `runs` の行を書き、reviewer の adapter を起こす。
3. 同じ file の `on_side_review_finished`: `run_end_of` の usage を `WorkerFinished.usage` と `runs` の行に書く。
4. 同じ file の `run_end_of`（**原因**）: `Err(_)` → `None`、`Terminal::Question` → `None`、`Terminal::Error` → `None`。worker の run の閉じ方
   （`run_settlement.rs` の `settle_terminal`、ADR 2026-10-20-mlsys-main2-fixes D5）は同じ終端の usage を残しており、同じ写し方を別に書いて違う結果を出していた。
5. `parent_evaluation.rs` の `settle` → `finish`: `done` でない終わりは試行が上限未満なら「the next tick retries」で、次の tick が試行 2（run 17）を起こす。

run 16 が `Terminal::Error` と `Err(AdapterError)` のどちらで終わったかは未確認（試行の DB と daemon の log は script が消した）。どちらでも直す前の `run_end_of` は
`None` を返す。除外した経路（`abort_stale_runs`・`reconcile_ownerless_runs`・`close_review_run`・D1 の枝・strategy critic）と除外の理由は repro-usage.md にある。

### D1 が閉じなかった理由
D1 は `dispatcher/review_verdict.rs` の `on_review_finished` の枝で、`spawn_review` が用意した final review の run（`ReviewEntry.review_run_id`）だけを費用 0 で閉じる。
親の途中評価の run は `ReviewEntry` を持たず `Completion::SideReview` で `on_side_review_finished` に届くので、D1 の枝を通らない。また run 16 は adapter を起こしており、
「起動しなかった」ことが条件の D1 の費用 0 を当てるのは誤りである。正しい閉じ方は adapter の usage を書くことである。

### 再現の試験（usage_gap_）
- `usage_gap_parent_evaluation_error_end_keeps_the_adapter_usage`（`crates/task-dispatch/src/dispatcher/tests/project_checkpoint.rs`）: fake の adapter が評価の run の 1 回目を
  usage つきの `Terminal::Error`（`API Error: 529 overloaded`）で、2 回目を usage つきの `done`（0.3855126 USD）で終える。試行 1 の `WorkerFinished.usage`・`runs` の行の usage・
  `usage_on_day` の `usd_unknown_runs == 0` を見る。直す前の code で nextest exit 100（`left: [None]`）。LLM 0。
- `usage_gap_parent_evaluation_adapter_error_zero_only_before_the_prompt`（同じ file、fix-usage）: 1 回目を `Err(AdapterError::Spawn)` と `Err(AdapterError::Io)` で終える。
  `Spawn` だけ費用 0 で `usd_unknown_runs` 0、`Io` は `usage: None` で `usd_unknown_runs` 1（欠測を 0 として足さない）。
- 既存の試験で検出できなかった理由: `review_unlaunched_reviewer_*` は final review の D1 の枝だけを見る。`project_controller_checkpoint_*`・`reviewer_side_run_*` の fake の
  adapter は usage の無い `done` か `Err` で終わり、usage を見ない。

### 直し（付記 D1、leaf fix-usage）
- `crates/task-worker/src/adapter.rs` に `Terminal::usage`・`Terminal::usage_mut`・`AdapterError::ended_before_prompt`（`Spawn` だけ真）、`crates/task-core/src/model.rs` に
  `Usage::before_prompt`（token・cache 0、`cost_usd` 0.0）を足した。
- 同じ match を持っていた 5 か所（`design_gate.rs` の `run_end_of`、`run_settlement.rs` の `settle_terminal`、`review.rs` の `run_reviewer_inner`、`cos_chat/rollover.rs` の
  `outcome_usage`、`claude_code.rs` の `terminal_usage_slot`）を method の呼び出しにし、`claude_code.rs` の `terminal_usage_mut`・`terminal_usage_slot` を消した。
  `review_verdict.rs` の D1 の枝も `Usage::before_prompt` を使う（値は同じ）。production の行の差は合計 −1。
- 範囲: `Spawn` の費用 0 は `run_end_of`（side review と planner の run）だけ。worker の run の `settle_adapter_failure` と final review の `Err` の経路は今どおり `None`。
- 新しい状態・型・config 欄・event の種類・migration は無い。

## (2) end の後の CoS の chat run を起こした入力と選んだ仕組み
詳細は [pivot-fix5/repro-chat.md](pivot-fix5/repro-chat.md)・[pivot-fix5/fix-chat.md](pivot-fix5/fix-chat.md)。

### raw の時刻（試行 1）
秒は試行の開始（11:21:52.391Z）からの秒。

| 秒 | UTC | 出来事 |
|---|---|---|
| 850 | — | CoS の chat run（run 18）が claim された（facts `invocations[18]`、`slot_wait_secs` 60） |
| 851.1 | — | root が done（op `state`） |
| 852.3 | — | driver が到達を記録（op `reach_record`。roadmap の API で、chat の message ではない） |
| 853.3 | 11:36:05.691 | phase achieved、**試行の end**。直後の op `pause_after_end` は status 200・`project_status` paused |
| 856.3〜856.4 | — | op `wake_after_end`・`set_mode`（off）・`wake_after_off`（`added: false`） |
| 934.3 | 11:37:26.653 | **chat run `01M9N0PAVXQJF8CZXTE4WPK2TP` が claim された**（run 19、`slot_wait_secs` 0、0.143 USD、completed） |
| 961.7 | — | op `drain` の終わり（`timed_out` []） |

人の操作（facts `human_ops`）は 0 秒の `project_request` と 852 秒の `reach_record` だけで、driver は end の後に CoS の thread に message を書かない（付記 pivot-fix4 D5）。
同じ thread に生きた run は 1 本だけなので、run 19 の入力は run 18 が生きていた 850〜934 秒（end の前を含む）に積まれ、run 18 が終わった後の最初の tick に claim されたと読める。

### 入力の候補と code の位置
- 候補 A: root の完了のまとめ。`crates/task-dispatch/src/dispatcher/cos_chat/root_done.rs` の `root_done_advance` が、author の無い `chat_message_post`（role `user`、
  `client_message_id` は `root-done:…`）で案件の CoS thread に入力を置き、`cos_chat/launch.rs` の `claim_queued` → `start_thread` →
  task-core `crates/task-core/src/chat/run_store.rs` の `chat_run_claim_next` が claim する。
- 候補 B: 受信箱の件の一次対応。`cos_chat/triage.rs` の `triage_ingest` → `triage_launch` → task-core `chat/triage.rs` の `cos_triage_claim`。案件の task の件は
  `item_thread` が案件の CoS thread に入れる。
- 除いた候補: 人の発言（`human_ops` に無い）、controller の CoS 入力（試行 1 の規則に replan が無い）、controller の問い（統括の thread に入る）、失敗した daemon の依頼の
  積み直し（`cos_run_failures` が `{}`、積む先は統括の thread）、取り次ぎ・計画の承認の再判断（人が決定に答えていない。0 とは確かめられない）。
- どの claim の口も案件の停止を見ず、停止の前に積まれた入力も thread が空いた後に claim される。付記 pivot-fix4 D5 の「end の後に始まる chat run は人の発言からだけ起きる」
  という仮定はこの 2 点で外れた。

### 再現の試験（after_end_chat_）
file `crates/task-dispatch/src/dispatcher/tests/after_end_chat.rs`（偽のアダプタ `sh -c`・注入した時計・一時 dir。LLM 0）。
- repro の 2 件（直す前の code で nextest exit 100、2 件とも `left: 1 right: 0`）:
  `after_end_chat_root_done_summary_of_a_paused_project_starts_no_cos_run`（候補 A）、`after_end_chat_inbox_item_of_a_paused_project_starts_no_triage_run`（候補 B）。
- fix-chat の 4 件: `after_end_chat_input_queued_before_the_pause_starts_no_run_after_it`（run 19 の並び）、`after_end_chat_human_message_of_a_paused_project_still_starts_a_run`
  （停止中も人の発言で CoS と話せる）、`after_end_chat_held_input_runs_after_the_resume`（件を失わない）、`after_end_chat_recovery_continuation_follows_its_origin_while_paused`
  （`cos-recover:` の続きは元の入力の author で決める）。判定を外す（`thread_project_paused_tx` を常に false）と 6 件とも落ちることを fix-chat が確かめた。
- 既存の試験で検出できなかった理由: 停止の試験（`strategy_rewrite_end.rs`・`task_waits.rs`・`project_recovery.rs`）は CoS の chat の tick を通さず、CoS の chat の試験
  （`cos_chat_root_done.rs`・`cos_chat_triage.rs`）は案件を止めない。

### 選んだ仕組み（付記 D2、leaf fix-chat）
- **claim の口で止める。** 停止中（`projects.status = 'paused'`、アーカイブでない）の案件の CoS thread では、claim の transaction の中で task-core の helper
  `thread_project_paused_tx` を読み、`chat_run_claim_next` は `queue_order` の順で最初の人の発言だけを claim し、`cos_triage_claim`・`cos_triage_relay_claim`・
  `cos_triage_plan_rejudge_claim` は `None` を返す。人の発言かどうかは `chat_messages.metadata_json` の `author` で決める（`queued_message_is_human_tx`）。
  root の完了のまとめは role `user` なので role では分けられない。
- 理由（付記 D2 の本文）: 停止の前に積まれた入力（run 19 の並び）も止められ、積む口ごとに同じ判定を書かなくて済む。判定と claim の間に窓が無い。停止の正本は
  `projects.status` の 1 つで、thread に写さない。入力は queue（`chat_messages.state = 'queued'`）と pending（`cos_inbox_items`）に残り、再開の後の tick で今の順に
  claim される。保留の間も受信箱の件は既存の安全網（`fallback.rs`、`fallback_after_secs` 既定 1200 秒）で人に直接回る。
- 却下した案: chat の queue の stop・`queue_paused` の連動（走る run を切る・人の発言も止まる・正本が 2 つ）、driver の `runs_after_end` から除く（runbook の条件を弱める）、
  入力を捨てる（件を失う）、積む口だけで止める（run 19 の並びが残る・二重実装）、driver が入力を消す（製品の挙動が変わらない）。
- 止めないもの: 既に claim された run（走っている run・枠待ち `retry_slot_waits`・route の再試行 `retry_routes`）、統括の thread、cancelled・アーカイブの案件。
- 付記 pivot-fix4 D5 の「案件の CoS の chat run は案件の停止で止めない」を、付記 D2 が置き換えた。
- 試験の fixture の直し: `crates/task-api/tests/routing_budget_suite/project_wake_human.rs` の `cos_bearer` が CoS run の入力を author 無しで置いていたので、
  API と同じ author つき（`chat_message_post_as(.., "human:web", ..)`）にした。

## driver の op `usage_null_runs`（付記 D3、leaf fix-driver）
- `scripts/dev/long-horizon-pilot/driver.py` の `note_runs_after_end`（daemon の停止の後に一時 DB を読み取り専用で読む既存の箇所）が、関数 `usage_null_runs` で
  usage の無い終わった案件の run を読み、1 本以上なら op `runs_after_end` の直後に op `usage_null_runs`（欄 `runs`）を書く。0 本なら書かない。
- task の run は `runs` の行（`finished_at` があり `usage_json` が NULL）で、`outcome` は同じ `run_id` の `worker_finished` の event の outcome（無ければ null）。
  chat の run は `collect_usage` が `cos_usage_null` に数える行（起動前に終わった `not_launched` は除く）で、`role` は cos、`status` は `chat_runs.state`、`outcome` は `chat_runs.reason`。
- 試験（Python、`scripts/dev/long-horizon-pilot/test_driver_usage.py`）: `test_usage_gap_usage_null_runs_copies_the_rows_of_runs_finished_without_usage`（C11 の invocations[16] の形の行が
  欄つきで写る。同じ DB の `collect_usage` は今どおり `run_usage_null:2,cos_usage_null:1`）、`test_usage_gap_no_usage_null_runs_op_when_every_finished_run_has_usage`。
  driver.py だけを base の版に戻すと前者が落ちる（exit 1）。
- driver.py は repo health の閾値 2000 行の内（2000 行）。読み手を別 module に移した版は計画の範囲の check で落ちたので driver.py に戻した（fix-driver.md）。

## stub の手順の結果（leaf stub-e2e）
- `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh` に「raw に op `usage_null_runs` が無い」assert を足した。既存の assert (v)（`runs_after_end` の `task_runs`・`chat_runs` が 0）と
  (vi)（gaps の `usd_missing`・`run_usage_null` が 0、`drain.timed_out` 0）は変えていない。
- 停止中の CoS 入力の保留は stub の raw からは確かめられない（raw は chat run の入力を写さず、一時 DB は launcher が消す）ので、stub には assert を足さず、Rust の
  `after_end_chat_` の 6 件を再現とした（[pivot-fix5/stub-e2e.md](pivot-fix5/stub-e2e.md) の「保留の assert を足さなかった理由」）。
- 提出時の HEAD の結果は下の『実行したコマンドと結果』の表にある。leaf stub-e2e の 2 回の実行も exit 0 で、`runs_after_end` の `task_runs`・`chat_runs` は []
  （案件の task の run 13 本・CoS の chat run 10 本のうち end の後に始まったもの 0）、gaps の `run_usage_null`・`usd_missing` は 0、op `usage_null_runs` は無かった。

## runbook の『流した後に見るもの』
[runbook.md](runbook.md) を直した。
- 「end の後」の項: op `runs_after_end` は「daemon の停止の後の最後の op」ではなくなった（後ろに op `usage_null_runs` が続くことがある）ので文を直した。付記 D2 の後は
  停止中の案件の CoS thread で人の発言でない入力が保留されるので `chat_runs` は `[]` になること、`[]` でなければ今どおり人に返すことを書いた。**`chat_runs` が [] の条件は弱めていない。**
- 項「usage の無い run」を足した: op `usage_null_runs` が無いことを見る。あれば `runs` の各行（`kind`・`run_id`・`role`・`status`・`outcome`・`started_at`・`finished_at`）を
  引き渡しの note に写し、`outcome` の文と `started_at`（facts の `invocations` の `at` と突き合わせる）で読む。この op がある試行は今どおり `stopped_by=usd_missing` で exit 3 に
  なること、op は `runs_after_end` の代わりではないことを書いた。読む command は 1 行の `python3 -I -c`。
- 起動の形・止める条件・確認 1〜4 は変えていない。

## 受け入れ条件ごとの証拠
task の受け入れ条件（final review で確かめるもの）:
- 0. 変更した crate の試験と clippy・fmt が通る → 下の『実行したコマンドと結果』の test-affected・clippy・fmt。
- 1. 再現の試験がある（試験名に `usage_gap_` と `after_end_chat_`）→ Rust `usage_gap_` 2 件・Python `usage_gap_` 2 件・`after_end_chat_` 6 件。
  提出時の HEAD の `cargo nextest run` の結果は下の表。直す前に落ちたことは repro-usage.md（exit 100）・repro-chat.md（exit 100）・fix-driver.md（exit 1）。
- 2. C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・評価の script・承認の記録を変えていない → 下の『変えていないもの』の `git diff --name-only`（0 行）。
- 3. 文書の link・ADR の番号・進捗の索引の検査が通る → 下の表の `check-doc-links`・`check-adr-numbers`・`progress-index --check`。
- 4. 経路の特定の記録と直し、`budget-unknown-cost-stops`、driver の op、end の後の chat run の入力の特定と仕組み、ADR の付記、runbook、stub の結果、本番への移行 →
  この記録の (1)・(2)・driver の op・stub の手順の結果・runbook・『本番への移行』、ADR の付記
  [2026-12-07-goal-loop-real-llm-loop の付記 2026-12-12（pivot-fix5）](../../adr/2026-12-07-goal-loop-real-llm-loop.md) D1〜D4 と
  [2026-12-09-unlaunched-reviewer-run-usage の付記 2026-12-12（pivot-fix5）](../../adr/2026-12-09-unlaunched-reviewer-run-usage.md)。
  `collect_usage` は task の最初の commit の親と HEAD で関数の本文が同じ（下の表）。

WU closeout の受け入れ条件:
- 0. この記録に結論・経路の特定・仕組み・stub の結果・受け入れ条件ごとの証拠・『本番への移行』がある → 上の節と下の『本番への移行』。
- 1. `check-doc-links`・`check-adr-numbers`・`progress-index --check` が通る → 下の表。
- 2. test-affected・clippy・fmt が提出時の HEAD で通る → 下の表。

WU review-recheck の受け入れ条件（計画 v4）:
- 0. 受け入れ条件 1 の grep が HEAD で exit 0、当たる試験の file と試験名 → 下の節『最終 review の criterion 1 の exec の失敗（再検査）』。
- 1. 節『最終 review の criterion 1 の exec の失敗（再検査）』に理由の文言・code の位置・原因が未確認であること・再検査の command と exit code → 下の同じ節。
- 2. 計画 v3 の check の `--all-targets` が既存の指摘で exit 101 だったこと（件数・この task の行 0 件・main の直しが親のブランチに無いこと）と、計画 v4 で check を
  `cargo clippy --workspace -- -D warnings` に揃えたこと → 下の同じ節の最後の項。
- 3. test-affected・`cargo clippy --workspace -- -D warnings`・`cargo fmt --all -- --check` の exit code と要点 → 下の『実行したコマンドと結果』。
- 4. 変えた file は `agent-docs/progress/2026-12-07-goal-loop-real-llm/` の下だけ（`pivot-fix5.md`）→ 下の表の `sh "$CELERIS_WU_SCOPE_PATHS"` と `git diff --name-only`。
- 5. commit の件名は『pivot-fix5 review-recheck: 』、記録に hash と fingerprint を書いていない → 『commit（件名）』。

## 変えていないもの
- C11 の fixtures（`tests/fixtures/long-horizon`、`check_outcome.py` と oracle を含む）・`scripts/dev/long-horizon-pilot/pilot_gate.py`・`scripts/dev/goal-loop-eval`（評価器の prompt・rubric の
  合格線）・`approval-item5.json`: task の最初の commit「pivot-fix5 repro-usage: 親の途中評価の reviewer run が Error で終わると usage を捨てる経路の再現の試験 usage_gap_ を足す」の親と
  HEAD の `git diff --name-only` が 0 行（下の表）。
- `collect_usage`（driver.py）の関数の本文、`pilot_drain.py`、op `runs_after_end` の数え方（`runs_started_after`）。
- skill（`skills/`）は変えていない（task 全体の変更の file の一覧に `skills/` が無い）。
- 新しい状態・event の種類・config 欄・DB の migration は無い。
- 代役の答える規則・controller の規則・launcher の止め方（`stopped_by=usd_missing` で exit 3）。

## commit（件名）
- `pivot-fix5 repro-usage: 親の途中評価の reviewer run が Error で終わると usage を捨てる経路の再現の試験 usage_gap_ を足す` と記録 2 件
  （`pivot-fix5 repro-usage: 記録に経路（parent_evaluation → start_side_review → on_side_review_finished → run_end_of）・raw の証拠・試験の落ち方を書く`・
  `pivot-fix5 repro-usage: 記録の試行の id を launcher の名で書き、検査の結果を足す`）
- `pivot-fix5 repro-chat: 停止中の案件の CoS thread に root の完了のまとめ・受信箱の件から chat run が起きる再現の試験 after_end_chat_ と記録を足す`
- `pivot-fix5 adr: 付記 2026-12-12（pivot-fix5）D1〜D4（終端の usage の写し方を 1 つにし Spawn だけ費用 0、停止中の案件の CoS thread は人の発言からだけ claim、op usage_null_runs、試験の接頭辞）と ADR 2026-12-09 の付記、記録 pivot-fix5/adr.md`
- `pivot-fix5 fix-driver: driver が usage の無い終わった run の行を op usage_null_runs に写す（試験 usage_gap_ 2 件、記録 pivot-fix5/fix-driver.md）` と、その後の fix-driver の 3 件
  （`pivot-fix5 fix-driver: usage_null_runs の読み手を pilot_usage_gaps.py に移し driver.py を health の閾値 2000 行の下に収める`・`pivot-fix5 fix-driver: 記録に test-affected・fmt・clippy の結果を足す`・
  `pivot-fix5 fix-driver: usage_null_runs の読み手を driver.py に戻し pilot_usage_gaps.py を消す（範囲の check の不合格の直し。driver.py は 2000 行）`）
- `pivot-fix5 fix-usage: 終端の usage の取り出しを Terminal::usage に 1 つにし、run_end_of が Error・Question の usage を残し Err は Spawn だけ費用 0、試験 usage_gap_parent_evaluation_adapter_error_zero_only_before_the_prompt と記録 pivot-fix5/fix-usage.md`
- `pivot-fix5 fix-chat: 停止中の案件の CoS thread は author のある入力からだけ claim し、他の入力は queue・pending に残す（chat_run_claim_next・cos_triage_claim・cos_triage_relay_claim・cos_triage_plan_rejudge_claim）、試験 after_end_chat_ (a)〜(d)` と、
  その後の fix-chat の 2 件（`pivot-fix5 fix-chat: 停止中の案件で人の発言から CoS run を起こす fixture（project_wake_human の cos_bearer を author つきに）と記録 pivot-fix5/fix-chat.md`・
  `pivot-fix5 fix-chat: repo health の size.responsibility-growth を直す（cos_chat/control.rs の use の塊を base に戻し COS_RECOVER_KEY_PREFIX を path で書く）と記録 pivot-fix5/fix-chat.md の検査の更新`）
- `pivot-fix5 stub-e2e: test-strategy-pivot-stub.sh に op usage_null_runs が raw に無い assert を足し、停止中の CoS 入力の保留をこの流れで確かめない理由を注記する` と記録 2 件
  （`pivot-fix5 stub-e2e: 記録 pivot-fix5/stub-e2e.md（…）`・`pivot-fix5 stub-e2e: 記録に test-affected・progress-index・fmt の結果を足す`）
- `pivot-fix5 closeout: 記録 pivot-fix5.md（本番への移行を含む）と runbook の『流した後に見るもの』に op usage_null_runs の見方を足す` と記録の結果の commit
- `pivot-fix5 review-recheck: 記録に最終 review の criterion 1 の exec の失敗（spawn の ENOENT）と受け入れ条件の command の再検査の結果を書く` と、計画 v4 の 2 件
  （`pivot-fix5 review-recheck: 記録に計画 v3 の check の --all-targets の exit 101 と計画 v4 で check を HEAD の検査の入口に揃えたことを書く`・
  `pivot-fix5 review-recheck: 記録に計画 v4 の HEAD の検査の結果を書く`）
- 統合の commit: `integrate wu/repro-chat (phase repro)`・`integrate wu/fix-driver (phase repro)`・`integrate wu/fix-chat (phase repro)`・`integrate wu/stub-e2e (phase stub)`。
  repro-usage・adr・fix-usage の commit は統合の commit を作らずに task の branch に入った。

## leaf の記録
- [repro-usage.md](pivot-fix5/repro-usage.md)・[repro-chat.md](pivot-fix5/repro-chat.md) — 経路の特定と再現の試験
- [adr.md](pivot-fix5/adr.md) — ADR の付記と code で確かめた事実
- [fix-usage.md](pivot-fix5/fix-usage.md)・[fix-chat.md](pivot-fix5/fix-chat.md)・[fix-driver.md](pivot-fix5/fix-driver.md) — 直し
- [stub-e2e.md](pivot-fix5/stub-e2e.md) — stub の手順

## 最終 review の criterion 1 の exec の失敗（再検査）
unit review-recheck で記録した。この unit は code・script・ADR を変えていない。

- 起きたこと: v2 の最終 review（2026-12-12 21:20Z〜21:52Z）は、task の受け入れ条件 1 の check
  `grep -rqE '(fn|def) (test_)?usage_gap_' crates/ scripts/dev/long-horizon-pilot/ && grep -rqE '(fn|def) (test_)?after_end_chat_' crates/ scripts/dev/long-horizon-pilot/`
  を理由 `exec failed: io error: No such file or directory (os error 2)` で不合格にした。受け入れ条件 4 は「not evaluated: a deterministic check failed」で判定されなかった。
  同じ review の受け入れ条件 0・2・3、workspace.toml の check（clippy・fmt）、health は pass だった。
- 文言が作られる所（code の位置）:
  - `crates/task-dispatch/src/review.rs:633` の `exec_check_once` は、`Workspace::exec` が `Err` を返すと `exit: None` で理由 `exec failed: {e}` を作る（641〜646 行）。
    `exec_check_outcome`（697 行〜）が再実行するのは timeout と `merge-base --is-ancestor` の不成立だけで、`exec failed:` は再実行しない。
  - `crates/task-worker/src/workspace.rs:229` の `LocalWorkspace::exec` は `sh -c <cmd>` を worktree（235 行の `current_dir(self.work_dir())`）で起動する。
    272 行の `command.spawn()?` の `io::Error` が `WorkspaceError::Io`（表示は `io error: …`、15 行）になる。
  - `crates/task-worker/src/db_guard.rs:502` の `apply` は、daemon にガード（ADR-0095）が入っていれば spawn に `pre_exec` を付ける（519 行の `Plan::enter`。計画を作れなければ
    530 行で errno を返す）。fork の後・exec の前の `Plan::enter`（289 行）の bind が失敗すると、spawn はその errno で失敗する。keep の子の ENOENT は `bind_keep`（368 行）が
    飛ばすが、`bus_paths`・`read_only` の bind と守る DB のディレクトリの bind は ENOENT をそのまま返す。
- command は走っていない: 理由が `exec failed:` で始まり `exit` が無い。`sh` が起動して grep が当たらなければ、理由は終了コードの不一致（exit 1）になる。
- 原因は未確認。候補は 2 つで、どちらも試していない。
  - (a) guard が `plan` の時に挙げた path（`bus_paths`・`read_only` など）が、`pre_exec` の bind の時に消えた。
  - (b) spawn の chdir（std は `pre_exec` より前に `current_dir` へ移る）の時に worktree が無かった。同じ review の他の check は同じ worktree で起動できたので、
    (b) なら worktree が一時的に無かったことになる。
  - planner の確認では、daemon の log（21:20〜21:52Z）に該当の WARN・ERROR の行は無い。`apply` が計画を作れなかった場合の ERROR
    （`cannot prepare the read-only namespace`）も、守る DB が無い場合の WARN も出ていないと読める。
- HEAD の位置: `git log --oneline HEAD..celeris/01M985CY47M9DDTT43VJNZPJYG | wc -l` は 0（親のブランチに対し遅れ 0）。task の branch
  `celeris/01M9N1PHJKP3VEQVC3MZ1W0M24` に対しても 0。
- 再検査（unit review-recheck の HEAD で実行。結果の全体は下の『実行したコマンドと結果』）:

| command | exit | 要点 |
|---|---|---|
| 上の受け入れ条件 1 の grep（worktree の直下で `sh -c` で実行） | **0** | 当たる試験は下の 10 件 |
| `git log --oneline HEAD..celeris/01M985CY47M9DDTT43VJNZPJYG \| wc -l` | 0 | 0 行 |

- 受け入れ条件 1 の grep に当たる試験（file と試験名）:
  - `crates/task-dispatch/src/dispatcher/tests/project_checkpoint.rs`: `usage_gap_parent_evaluation_error_end_keeps_the_adapter_usage`（825 行）・
    `usage_gap_parent_evaluation_adapter_error_zero_only_before_the_prompt`（899 行）
  - `scripts/dev/long-horizon-pilot/test_driver_usage.py`: `test_usage_gap_usage_null_runs_copies_the_rows_of_runs_finished_without_usage`（1002 行）・
    `test_usage_gap_no_usage_null_runs_op_when_every_finished_run_has_usage`（1050 行）
  - `crates/task-dispatch/src/dispatcher/tests/after_end_chat.rs`: `after_end_chat_root_done_summary_of_a_paused_project_starts_no_cos_run`（145 行）・
    `after_end_chat_inbox_item_of_a_paused_project_starts_no_triage_run`（162 行）・`after_end_chat_input_queued_before_the_pause_starts_no_run_after_it`（179 行）・
    `after_end_chat_human_message_of_a_paused_project_still_starts_a_run`（216 行）・`after_end_chat_held_input_runs_after_the_resume`（237 行）・
    `after_end_chat_recovery_continuation_follows_its_origin_while_paused`（269 行）
- 計画 v3 の check の clippy と計画 v4: 計画 v3 の unit review-recheck の check `cargo clippy --workspace --all-targets -- -D warnings` は、この task が変えていない既存の試験コードの指摘
  （16 target・28 件、21 file の 24 か所。この task の commit が変えた行は 0 件）で exit 101 だった。直しは main の commit『clippy-tests fix: …』2 件にあり、親のブランチ
  `celeris/01M985CY47M9DDTT43VJNZPJYG` と HEAD の祖先ではない。計画 v4 は check の clippy を HEAD の検査の入口（`.config/celeris/workspace.toml`・`CLAUDE.md`・`release.sh` の段 `cargo-clippy`）と task の受け入れ条件 0 と同じ `cargo clippy --workspace -- -D warnings` に揃えた。

## 実行したコマンドと結果（提出時の HEAD で実行）
unit review-recheck（計画 v4）で 2026-12-12 23:14Z〜23:19Z に、commit「pivot-fix5 review-recheck: 記録に計画 v3 の check の --all-targets の exit 101 と計画 v4 で
check を HEAD の検査の入口に揃えたことを書く」の上で流した。code・script は段 close の統合 `integrate wu/closeout (phase close)` と同じで、この unit が変えたのはこの記録だけ。
`--all-targets` の 2 行は計画 v3 の check で、前の run（21:59Z〜22:15Z）の結果（計画 v4 では流していない）。この表を書いた commit の上で流し直した結果は WU の報告（`result.json` の evidence）に書く。

| command | exit | 要点 |
|---|---|---|
| `bash scripts/dev/test-affected.sh` | **0** | 260 秒。「試験対象の変更なし（docs のみ等）」。repo health（base は main の merge-base、mode=full）`verdict=pass`・`fail_grade=0`・`new=0`・`worsened=3`・`existing=706`（worsened の 3 件は unit closeout の時と同じ数）、health の道具の試験 `Ran 126 tests`・OK、`repo_health_gate: all checks passed` |
| `cargo clippy --workspace -- -D warnings`（HEAD の検査の入口・task の受け入れ条件 0・計画 v4 の check） | **0** | 1 秒（前の run の検査の結果を使い回した。前の run では 53 秒で exit 0） |
| `cargo clippy --workspace --all-targets -- -D warnings`（計画 v3 の check、前の run） | **101** | 48 秒。最初に落ちた `task-core`（lib test、6 件）と `task-ops`（lib test、2 件）で止まる。指摘は `type_complexity` 6 件・`useless_vec` 1 件・`cloned_ref_to_slice_refs` 1 件 |
| `cargo clippy --workspace --all-targets --keep-going -- -D warnings`（全数を数えるため、前の run） | **101** | 54 秒。16 の target で 28 件、位置は 21 file の 24 か所。24 か所とも、この task の commit が変えた行ではない（`git blame` の件名に `pivot-fix5` が 0 件）。この task が変えた file に当たるのは `crates/task-worker/src/adapter.rs:600` の 1 か所で、その行の commit は「phase 1: fold WorkerAdapter with_* into configure(AdapterSettings)」 |
| `cargo fmt --all -- --check` | **0** | 差分 0 |
| 受け入れ条件 1 の grep（上の節） | **0** | 当たる試験 10 件（Rust `usage_gap_` 2 件・Python `usage_gap_` 2 件・`after_end_chat_` 6 件） |
| `cargo nextest run -p task-dispatch -p task-core -E 'test(after_end_chat_) \| test(usage_gap_)'` | **0** | 4 秒（build は前の run の物を使い回した）。`8 tests run: 8 passed, 3642 skipped` |
| `cd scripts/dev/long-horizon-pilot && python3 -I -W ignore::ResourceWarning test_driver_usage.py -k usage_gap_` | **0** | `Ran 2 tests`・OK |
| `git diff --quiet $(git merge-base HEAD celeris/01M985CY47M9DDTT43VJNZPJYG) -- tests/fixtures/long-horizon scripts/dev/long-horizon-pilot/pilot_gate.py scripts/dev/goal-loop-eval agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json`（受け入れ条件 2、C11 の物） | **0** | 差分 0 |
| `sh scripts/dev/check-doc-links.sh && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/progress-index.sh --check`（受け入れ条件 3） | **0** | `check-doc-links: ok`、`check-adr-numbers: ok (496 files)`、`progress-index --check: ok` |
| `git log --oneline HEAD..celeris/01M985CY47M9DDTT43VJNZPJYG \| wc -l` | 0 | 0 行 |
| `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"`（unit closeout で流した結果。その後に変わったのは記録だけ） | **0** | 225 秒。試行 `C11 new s1`、end=achieved、o1 reached。op `runs_after_end` の `task_runs` []（0/13）・`chat_runs` []（0/10）。`grade/pilot-gate.json` の gaps は `run_usage_null` 0・`usd_missing` 0、`drain.timed_out` 0、op `usage_null_runs` は無い（詳細は [pivot-fix5/stub-e2e.md](pivot-fix5/stub-e2e.md)） |
| `sh "$CELERIS_WU_SCOPE_PATHS"` | 0 | この unit が変えた path は `agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix5.md` だけ |
| `git diff --name-only <段 close の統合> HEAD -- crates scripts docs agent-docs/adr \| wc -l` | 0 | 0 行（crates/・scripts/・docs/・ADR に差分なし） |
| `git log --oneline HEAD..celeris/01M9N1PHJKP3VEQVC3MZ1W0M24 \| wc -l` | 0 | 0 行（task の branch に対し遅れ 0） |

## 未解決事項
- 試行 1 の run 19 の入力が root の完了のまとめと受信箱の件のどちらかは決められない（試行の DB が消えた。raw は chat run の入力を写さない）。付記 D2 はどちらも止める。
- 試行 2 の run 16 が `Terminal::Error` と `Err(AdapterError)` のどちらで終わったかは未確認。直した後の driver の op `usage_null_runs` が次の試行で outcome を写す。
- worker の run（`run_settlement::settle_adapter_failure`）と final review（`run_reviewer_inner` の `Err`）の `AdapterError::Spawn` は今も `None` で費用不明に数える
  （付記 D1 の範囲の外。`lease`・`budget` の設計 review が要る）。
- 停止中の案件の CoS thread で人の発言でない入力が保留されたことは、stub の raw では確かめていない（Rust の `after_end_chat_` 6 件だけ）。stub の試行 2 の root の完了のまとめが
  保留されたかどうかも未確認（stub-e2e.md）。
- `cargo clippy --workspace --all-targets -- -D warnings` は、この task が変えていない行の既存の指摘（28 件、21 file の 24 か所）で exit 101 になる（下の表）。直しは main の『clippy-tests fix: …』にあり親のブランチに無いので、計画 v4 で unit の check を HEAD の検査の入口の `cargo clippy --workspace -- -D warnings`（試験を含まない）に揃えた。こちらは通る。
- 最終 review の criterion 1 の `exec failed: io error: No such file or directory (os error 2)` の原因は未確認（上の節『最終 review の criterion 1 の exec の失敗（再検査）』）。同じ command は HEAD で exit 0。
- 実 LLM の C11 の pivot の再試行は未実施。人（運用者）が [runbook.md](runbook.md) の『pivot の再試行』で流す（この task の branch が親 task の branch に取り込まれた後）。

## 提案
- driver の `note_runs_after_end` が、案件の CoS thread に残った保留の入力（`chat_messages` の `state='queued'` の行の `client_message_id` の接頭辞と author の有無、
  `cos_inbox_items` の pending の件数）を raw に写す。stub と実 LLM の試行の両方で、end の後に人の発言でない入力が保留されたことと入力の種類を raw で確かめられる
  （repro-chat.md・stub-e2e.md の提案）。driver.py は 2000 行の閾値の際にあるので、置き場は計画で決める。
- worker の run と final review の `AdapterError::Spawn` にも同じ判定（`AdapterError::ended_before_prompt`）を当てるかを、本番で起動前の失敗が予算の guard を止める例が出たときに
  別の task で設計 review を通して決める（adr.md の提案）。
- review の check の spawn が ENOENT で落ちる原因を別の task で調べる。`Plan::enter` のどの bind（`bus_paths`・`read_only`・守る DB のディレクトリ）または spawn の chdir が ENOENT を返したかを log で区別できるようにし、`exec failed:` を再実行するかどうかも同じ task で決める。`crates/task-worker/src/db_guard.rs` は高 risk の path class `sandbox`（不変条件 `worker-db-read-only`）に当たるので、計画に設計 brief を置く。
- 親のブランチ `celeris/01M985CY47M9DDTT43VJNZPJYG` を main に同期した後（main の『clippy-tests fix: …』2 件と『clippy-tests entry: …』が入る）、検査の入口と unit の check の clippy を
  `cargo clippy --workspace --all-targets -- -D warnings` にする（親 task の担当）。同期の前は既存の試験コードの指摘で exit 101 になる（task 01M9MMY3BZQET7XR9T5YVF9FQT が main で直した）。

## 本番への移行
- **release の手順と昇格は人が行う。** 本番に効く変更は release の binary に入る: task-worker（`Terminal::usage`・`Terminal::usage_mut`・`AdapterError::ended_before_prompt`、
  `claude_code.rs`）、task-core（`Usage::before_prompt`、`chat/run_store.rs` の `thread_project_paused_tx`・`queued_message_is_human_tx`・`COS_RECOVER_KEY_PREFIX` と
  `chat_run_claim_next`、`chat/triage.rs`・`chat/relay_rejudge.rs`・`chat/plan_rejudge.rs` の claim）、task-dispatch（`design_gate.rs` の `run_end_of`、`run_settlement.rs`、`review.rs`、
  `cos_chat/rollover.rs`・`cos_chat/control.rs`、`review_verdict.rs`）。人が `scripts/selfdeploy/release.sh` と `verify.sh` を流し、GUI の「リリース」画面（または `promote.sh`）で昇格する。
  この task は本番の daemon・DB・config・release に触れていない。
- **本番の DB・config の書き換えは無い。** config の欄・DB の migration・新しい状態・event の種類は無い。既に記録された events と `runs` の行の `usage_json` は書き換えない
  （過去に usage 無しで閉じた run は今どおり費用不明のまま）。skill は変えていないので KB の写しも要らない。
- **昇格の後の挙動の変化。**
  - 停止中の案件の CoS の run: 人が案件を停止（GUI・`POST /api/v1/projects/{id}/pause`）している間、その案件の CoS thread では、root の完了のまとめ・受信箱の件の一次対応・
    controller の CoS 入力・取り次ぎと計画の承認の再判断の CoS の run が**再開まで起きない**。入力は消えず queue・pending に残り、再開の後の tick で今の順に claim される。
    受信箱の件は保留の間も、件の拾える時刻から `fallback_after_secs`（既定 1200 秒）を過ぎると今の安全網で人に直接回る（統括の thread にまとめの依頼が入る）。
    人の発言（GUI の chat・取り次ぎ・採否・外部の議論の受信。author のある入力）は停止中も CoS の run を起こし、保留中の入力より先に答える。
    既に claim された run（走っている run・枠待ち・route の再試行）は終わりまで走る。統括の thread と cancelled・アーカイブの案件は変わらない。
  - reviewer・planner の run の usage の表示: 親の途中評価・設計 review の reviewer run と planner の run が `Terminal::Error`・`Terminal::Question` で終わったとき、adapter が観測した
    usage が `WorkerFinished.usage` と `runs` の行に入る（今は空）。final review の reviewer run の `Terminal::Question` も usage を残す。side review・planner の run が
    `AdapterError::Spawn`（prompt を送る前の起動の失敗）で終わったときは費用 0 の usage で閉じる。この結果、案件の controller の欄（`GET /api/v1/projects/{id}/controller` の
    `budget_today.usd_unknown_runs`、GUI の「費用不明の run N 件（上限に達したものとして止まる）」）にこれらの run が数えられなくなり、予算の guard（`pc/guard/budget`）が
    `budget:usd_unknown` で案件を止める場面が減る。adapter が usage を返さなかった run と `Spawn` 以外の adapter の失敗は今どおり費用不明に数え、止める。
- **人の確認の手順**（昇格の後、人が実行する。どれも読むだけ）:
  ```
  sha12=$(basename "$(readlink "${CELERIS_STATE_DIR:-$HOME/.local/celeris}/current")")
  rel="${CELERIS_STATE_DIR:-$HOME/.local/celeris}/releases/$sha12"
  python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["source_commit"])' "$rel/script-bundle/manifest.json"   # <source_commit>
  ```
  変更は binary の中にあり file では確かめられないので、release の元の commit が pivot-fix5 を含むことを次の 3 行で確かめる（3 行とも `ok`）:
  ```
  git -C ~/workspace/agent-platform grep -q 'fn ended_before_prompt' <source_commit> -- crates/task-worker/src/adapter.rs && echo ok
  git -C ~/workspace/agent-platform grep -q 'fn thread_project_paused_tx' <source_commit> -- crates/task-core/src/chat/run_store.rs && echo ok
  git -C ~/workspace/agent-platform grep -q 'fn before_prompt' <source_commit> -- crates/task-core/src/model.rs && echo ok
  ```
  挙動の確認は、既に停止している案件があるときだけ行う（確認のために案件を停止しない）: その案件の CoS thread（GUI の案件の chat）で、停止の後に root の完了のまとめや
  受信箱の件から CoS の返事が出ないこと、人が書くと CoS が返事をすること、再開の後に保留していた入力への CoS の返事が出ること。controller の欄の「費用不明の run」は、
  昇格の後に `Terminal::Error`・`Terminal::Question` で終わった reviewer・planner の run を数えない（adapter が usage を返した場合）。adapter が usage を返さない run は今どおり数える。
- pilot の driver・stub の手順・runbook の変更は一時 daemon・一時 DB だけで使うもので、本番の移行は要らない。
