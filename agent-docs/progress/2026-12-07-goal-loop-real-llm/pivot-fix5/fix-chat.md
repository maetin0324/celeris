---
title: fix-chat — 停止中の案件の CoS thread を人の発言以外の入力で claim せず保留する（after_end_chat_ を通す）
tasks: [01M9N1PHJKP3VEQVC3MZ1W0M24]
status: done
completed: 2026-12-12
updated: 2026-12-12
---
# fix-chat（WU、pivot-fix5）

結論: 付記 2026-12-12（pivot-fix5）D2 のとおり、停止中（`projects.status = 'paused'`、アーカイブでない）の案件の CoS thread では、CoS の chat run を起こす
claim の口 4 つが author のある入力（人の発言）だけを claim する。root の完了のまとめ・受信箱の件・controller の入力・再判断は消さずに queue
（`chat_messages.state='queued'`）と pending（`cos_inbox_items`）に残り、再開の後の tick で今の順に claim される。新しい列・状態・event・config 欄・
migration は足していない。repro の 2 件と新しい 4 件（after_end_chat_）が通る。基準は `$CELERIS_WU_BASE`。

## 実装前 brief
1. 根本原因: claim の口（task-core `chat_run_claim_next`・`cos_triage_claim`・`cos_triage_relay_claim`・`cos_triage_plan_rejudge_claim`）が案件の停止を見ない。症状は試行の end の後の chat run（op `runs_after_end.chat_runs`）。
2. 責務 owner: claim の transaction を持つ task-core `chat`（`run_store.rs`・`triage.rs`・`relay_rejudge.rs`・`plan_rejudge.rs`）。
3. 既存の再利用先: 停止の正本 `projects.status` と `ProjectStatus::Paused.as_str()`、author は既存の `metadata_json.author`（`MessageProvenance`）、順は既存の `queue_order`。
4. 選択肢: 付記 D2 の「claim の口で止める」を採用（積む口で止める案・queue_paused 連動・driver で除く案は付記で却下済み）。
5. 新しい状態・分岐・fallback・port: 無し。判定の helper 2 つ（private / `pub(super)`）と定数 `COS_RECOVER_KEY_PREFIX` だけ。
6. 撤去対象: dispatcher `cos_chat/control.rs` の文字列 `"cos-recover:"` の直書き（定数に置き換え）。付記 pivot-fix4 D5 の「停止で止めない」は付記 D2 が置き換え済み。
7. 不変条件: 停止中は author のある入力からだけ run が起き、他の入力は残り、再開で run になる（下の試験）。

## 変えた file と関数
- `crates/task-core/src/chat/run_store.rs`:
  - 新 `thread_project_paused_tx`（`pub(super)`）: thread の案件が paused かつ `archived_at IS NULL` か。`projects.status` を claim のたびに読む（thread に写さない）。統括の thread・cancelled・アーカイブは保留しない。
  - 新 `queued_message_is_human_tx`（private）: `metadata_json.author` があるか。`cos-recover:` の続き（author 無し）は `reply_to_id` を続きでない入力まで辿り、その author で決める（再帰 CTE）。role は使わない（root の完了のまとめは role `user`・author 無し）。
  - `chat_run_claim_next`: 停止中は `queue_order` の順で最初の人の発言を選ぶ。無ければ `None`。`queue_paused`・`review_blocked` の規則は選んだ候補に今どおり掛かる。
  - 新定数 `COS_RECOVER_KEY_PREFIX`（`chat/mod.rs` で公開）。
- `crates/task-core/src/chat/triage.rs` `cos_triage_claim`、`relay_rejudge.rs` `cos_triage_relay_claim`、`plan_rejudge.rs` `cos_triage_plan_rejudge_claim`: 既存の `if active` に `|| thread_project_paused_tx(..)` を束ねた（production の行は増やさず、理由は fn の上の doc comment）。
- `crates/task-dispatch/src/dispatcher/cos_chat/control.rs`: 続きの `client_message_id` を `COS_RECOVER_KEY_PREFIX` から作る（判定と書き手で同じ定数）。
- `crates/task-dispatch/src/dispatcher/cos_chat/triage.rs`: `TriageSkip::RunInDb` の注釈に停止の保留を足した（注釈だけ）。log の理由は分けない: `launch_skips` は理由が変わったときだけ 1 行書くので、停止の間に log が増えない。新しい variant は閾値を超えた launch の module に行を足すので置かない。
- `launch_rejudge`・`claim_queued`・`triage_launch` の行は変えていない。relay の候補の読み取りで停止中の thread を先に外すことはしない（claim が `None` を返し、`launch_rejudge` は何も書かずに戻る）。

## 試験と守る不変条件
file `crates/task-dispatch/src/dispatcher/tests/after_end_chat.rs`（偽のアダプタ `sh -c`・注入した時計・一時 dir。LLM 0）。
- repro 2 件: `after_end_chat_root_done_summary_of_a_paused_project_starts_no_cos_run`、`after_end_chat_inbox_item_of_a_paused_project_starts_no_triage_run`。
- (a) `after_end_chat_input_queued_before_the_pause_starts_no_run_after_it`: この process の外で claim した run 18 が生きている間に root の完了のまとめと受信箱の件を積み、案件を止め、run 18 を終える。次の tick 2 回で run は増えず、まとめ 1・件 1 が残る（試行 1 の run 19 の並び）。
- (b) `after_end_chat_human_message_of_a_paused_project_still_starts_a_run`: 停止中に人が書くと run が 1 本起き、入力は人の発言、まとめは queue に残る。
- (c) `after_end_chat_held_input_runs_after_the_resume`: 停止中は 0 本、再開の後の tick でまとめの run、その後の tick で件の一次対応の run、保留 0。
- (d) `after_end_chat_recovery_continuation_follows_its_origin_while_paused`: author の無い入力の続きは保留し、人の発言の続き・続きの続きは停止中も claim する。
- 既存の試験で検出できない理由: repro の 2 件は停止の後に積んだ入力だけを見る（積む口で止める直しでも通る）。停止・cos_chat の既存の試験は停止と chat の claim を同時に見ない。判定を外す（`thread_project_paused_tx` を常に false）と 6 件とも落ちることを確かめた（6 failed）。
- 既存の試験の変更: `crates/task-api/tests/routing_budget_suite/project_wake_human.rs` の fixture `cos_bearer` は CoS run の入力を author 無しで置いていた。`Route::Resume` は案件を止めてから呼ぶので、その入力が保留され `project_wake_api_human_cos_is_not_counted` が落ちた（下の test-affected）。入力を `chat_message_post_as(.., "human:web", ..)`（API と同じ author つき。`human_epoch` は数えない）に変えた。試験の契約（CoS の bearer の呼び出しは `human_epoch`・wake に数えない）は変えていない。

## 検査（提出時の HEAD で実行）
- `cargo nextest run -p task-dispatch --lib after_end_chat_`: 6 passed（判定を外すと 6 failed）。
- `cargo nextest run -p task-dispatch -p task-core --lib -E 'test(/cos_chat|after_end_chat_|usage_gap_|triage|relay_rejudge|plan_rejudge|chat::/)'`: 356 passed、exit 0。
- `bash scripts/dev/test-affected.sh`（fixture の直しの前の commit で実行）: exit 100。repo-health verdict=pass（fail_grade 0、new 0、worsened 3 = dup.contract の python `UsageError`・rust `Outcome` と dup.public-surface の `fn check`。この WU はその名の型・関数を足していない）、web tsc + vitest 777 passed、ts-verify 20 passed、nextest 9128 件のうち 9127 passed・1 failed（上の `project_wake_api_human_cos_is_not_counted`）。
- fixture を直した後: `cargo nextest run -p task-api --test routing_budget_suite project_wake_human`: 21 passed。test-affected 全体の再実行はしていない（約 20 分。壁時計が足りない）。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo clippy --workspace --all-targets -- -D warnings`: exit 101、指摘はこの WU が触れていない試験 file だけ（`task-core` の `chat/triage_tests.rs:1038`・`store/project_wake_migration_tests.rs:25`・`strategy/tests.rs`・`parent_checkpoint/tests.rs:381`、`task-ops` の `project_snapshot/*_tests.rs`）。
- `cargo fmt --all -- --check`: exit 0。

## 未解決事項
- test-affected は fixture の直しの後に全体を流し直していない。段の統合（integrate-repro）が repo の検査を流す。
- `--all-targets` の clippy の指摘（上の試験 file）は既存。この WU の範囲外。
