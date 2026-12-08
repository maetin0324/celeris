---
title: 未回答の決定の needed_before に挙がった WU が段の continue と依存の解決で dispatch される不具合
tasks: [01M9BPT8T211KHY6G8SGVR54E5]
status: running
updated: 2026-12-08
---
# 未回答の決定の needed_before に挙がった WU が段の continue と依存の解決で dispatch される不具合

完了日: 未（unit trace は 2026-12-08 に完了。hold-fix・closeout が続く）

## 結論（unit trace）

- real-eval の待ちを落としたのは CoS の PUT（replan v3、seq 787）。`task_ops::execution::plan_replan` が持ち越した行を `blocked(decision)` から
  `pending` に戻し、人・CoS の replan の経路は止め直しの関数 `task_ops::tree_plan::plan_hold_writes` を呼ばない。
- real-eval を `ready` にしたのは dispatch gate の `promote_newly_ready`（seq 1130）。条件は依存と段の障壁だけで、決定を見ない。
- 見立て (A) は不採用（一部だけ正しい）、(B) は中身を訂正して採用。
- 待ちの規則と代償は ADR-0079 の付記（2026-12-08）に書いた。コードは変えていない。

## 原因の経路

本番 DB `/local/celeris/data/db/celeris.sqlite3` を `sqlite3 -readonly "file:...?mode=ro"` で読んだ（task 01M985CY47M9DDTT43VJNZPJYG の events・
`decisions`・`work_units`）。時刻は UTC。

| seq | 時刻 | 出来事 | 書いた関数と条件 |
|---|---|---|---|
| 226・252 | 12:17 | v1 で real-eval が `dependency_ready` → `running` | 決定はまだ無い。正しい動き |
| 358・359 | 12:21:55 | real-eval の run 01M9ASDFHG2MJ36RPJ9YMWZCAR が決定 real-llm-pilot-run（決定の行 01M9ASMXAHHG22NCB6KWDTKABA、`needed_before: ["real-eval"]`、origin worker）を出し、real-eval は `running` → `blocked(decision)` | `Dispatcher::worker_decisions`（`crates/task-dispatch/src/dispatcher/tree_units.rs`）が `needed_before` に自分の key があるので `self_hold`。leaf 自身は `worker_finish` が止めた。ここでは止めが効いた |
| 725・727・728 | 12:48:27 | replan v2（origin planner）。real-eval は `blocked` → `pending`（`replan v2`）→ `blocked(decision)` | `health_review/plan_adoption.rs` の `adopt_prepared` → `task_ops::execution::replan` → `plan_replan` が持ち越した行の `status` を依存から決め直し、`blocked_reason` を消す。続けて `apply_tree_plan_holds` → `plan_hold_writes` の止め直し（`pending`・`ready` の葉で、`needs_decisions` に回答済みでない key がある）が止め直した。v2 の計画は real-eval の `needs_decisions` に real-llm-pilot-run を書いていた |
| 787・789 | 12:51:37 | replan v3（CoS の PUT、origin human、operation 01M9AVB9K9QK7YNQHJ7VFNKYG5、leaf setup-rates の追加）。real-eval は `blocked` → `pending`（`replan v3`）のまま | `task-api/src/execution.rs` の `put_plan_audited` → `plan_replan` → `SqliteStore::execution_plan_replan_tx`。`plan_replan` は v2 と同じく `blocked_reason` を消し、`needs_decisions` を v3 の計画から作り直した（v3 の計画にも real-llm-pilot-run が残っていたので値は変わらない）。人・CoS の replan の経路（`put_plan_audited` と人の `PUT` の `put_execution_plan` → `replan`）は `plan_hold_writes` を呼ばない。止め直しの条件（`needs_decisions` の未回答）は満たしていたが、関数が呼ばれなかった |
| 788〜1121 | 12:51〜13:52 | real-eval は `pending` のまま | 段 eval の前の段 pilot-fix が終わっていないので、`newly_ready` の段の障壁で上がらない。13:52:20 に integrate-pilot-fix が done、seq 1121 で task は `blocked`（`awaiting_human`、pilot-fix の `review: human`）。R6-1 付記で人の gate の間は昇格しない |
| 1127・1128 | 13:56:48.07 | 人が途中確認に continue。task は `blocked` → `ready`（`phase_continue`） | task の遷移だけで、unit の行には触れない |
| 1129・1130 | 13:56:48.62 | holdout-compare と real-eval が `pending` → `ready`（`dependency_ready`） | dispatch gate（`crates/task-dispatch/src/dispatcher/work_units.rs`、計画の版によらず gate の前に呼ぶ）の `promote_newly_ready` → `phase_integration.rs` の `ready_promotions` → `task_core::newly_ready` → `newly_ready_with` → `wait::UnitWaitJudge::wait_of`。条件は「`status` が `pending`」「kind が integrate でない」「`depends_on` がすべて done（real-eval は空）」「前の段に done でない有効な行が無い（pilot-fix はすべて done）」の 4 つだけで、`needs_decisions_json` も `decisions` の行も見ない |
| 1131〜1139 | 13:56:48.69〜.84 | holdout-compare（seq 1132）、続けて real-eval（seq 1139、run 01M9AZ2N1XYWXY3AQ6REEHW46S）が `running` | `wu_dispatch_gate_v2` → `execution_scheduler::settle_phase` が Advance → `runnable_in_phase`（現在の段の `ready` を `seq` 順。決定を見ない） |
| 1262・1263 | 14:01:37 | run が決定 real-eval-pilot-output（01M9AZBEFNFEA6MDPSVAZ4F139、`needed_before: ["real-eval"]`、origin worker）を出して `blocked(decision)` | 1 回目と同じ `worker_decisions` |
| 1300 | 20:22:06 | 2 件の回答の後、real-eval は `blocked` → `ready`（`decision_answered`） | `task_ops::decision::release_rows`（`held_by_decisions` が偽になった） |

**real-eval を ready にした関数と条件**: `Dispatcher::promote_newly_ready`（`dispatcher/work_units.rs`）が `ready_promotions` → `task_core::newly_ready`
を呼び、`pending`・非 integrate・依存がすべて done・前の段が終わっている、の条件だけで `ready` にした（seq 1130）。決定の待ちは条件に入っていない。
葉の `ready` への昇格と dispatch（`runnable_in_phase`）は、待ちを unit の `status` が `blocked(decision)` であることだけで見ている。

**replan v3 で止め直さなかった関数と条件**: `task_api::execution::put_plan_audited`（CoS の PUT）は `task_ops::execution::plan_replan` の書き込みを
そのまま `execution_plan_replan_tx` に渡す。`plan_replan` は持ち越した未完の行を一律に `pending`/`ready` にして `blocked_reason` を消す。止め直しは
planner の経路の `adopt_prepared` → `apply_tree_plan_holds` → `plan_hold_writes`（条件: kind が task・integrate でない `pending`/`ready` の行で、
`needs_decisions` に回答済みでない key がある）にしか無く、人・CoS の replan の経路はこれを呼ばない。初回の人の採用（`adopt_human_plan`）だけは
`plan_hold_writes` を呼ぶ。

**対照（pivot-eval）**: replan v4（20:41:06、origin planner、seq 1610）で、計画の決定 pivot-rerun（origin planner）を `needs_decisions` に持つ
pivot-eval は `plan_hold_writes` が `blocked(decision)` にした（seq 1612）。real-eval との違いは決定の出どころではなく、最後に行を書き直した
replan の経路（planner は止め直す、CoS の PUT は止め直さない）だった。

## 見立ての採否

**(A) 不採用（一部だけ正しい）**。
- 「dispatcher は WU の待ちを `work_units.needs_decisions_json` だけで見ている」は違う。葉の昇格（`newly_ready`）と dispatch（`runnable_in_phase`）は
  `needs_decisions_json` も決定の行も読まない。待ちは `status = blocked(decision)` だけで表される。`needs_decisions_json` を読むのは計画の採用の
  止め（`plan_hold_writes`）、回答による解放（`held_by_decisions`）、クラスタ job の終了（`holds_unit`）、kind task の子の作成（`answered_decisions`）だけ。
- 「worker が出した決定の `needed_before` に挙がった別の WU を待たせていない（照合は self だけ）」も違う。`Dispatcher::worker_decisions` は
  `needed_before` に挙がった `pending`・`ready` の他の unit（integrate を除く）を同じ transaction で `blocked(decision)` にする。self の照合は
  決定を出した leaf 自身の扱いで、本件の決定は real-eval 自身の run が出したので self として止まった（seq 358）。
- 正しい部分: 計画の採用の止め直し（`plan_hold_writes`）は `needs_decisions` だけを見て、open の worker の決定の `needed_before` を見ない。本件は
  planner が v2・v3 の計画に key を写していたので条件は満たしていたが、写さない replan では planner の経路でも待ちが落ちる。hold-fix で直す
  （下の表の 2.）。

**(B) 採用（中身を訂正する）**。
- 12:51:37Z の CoS の PUT（replan v3、seq 787）が待ちを落とした、は正しい。
- ただし落ちたのは `needs_decisions` ではない。`plan_replan` は `needs_decisions` を v3 の計画から作り直したが、v3 の計画にも real-llm-pilot-run が
  あったので値は変わらない。決定の行も open のまま残った（origin worker なので replan の取り下げの対象外）。落ちたのは `status` の
  `blocked(decision)` で、原因は「`plan_replan` が持ち越した行の止めを消す」と「人・CoS の replan の経路が `plan_hold_writes` を呼ばない」の組。
  その後の continue と依存の解決（seq 1127〜1130）は、落ちた待ちを決定を見ずに `ready` にした 2 段目。

## 他の経路

同じ待ちを落としうる経路。「hold-fix」は unit hold-fix で直す、「範囲外」は残す（理由付き）。規則は ADR-0079 付記（2026-12-08）の 1.。

| # | 経路 | 関数 | 今の挙動 | 扱い |
|---|---|---|---|---|
| 1 | 段の途中確認の continue・replan | task の遷移（`phase_continue`・`phase_replan`） | task だけを `ready` にし、unit には触れない。直後の dispatch gate の昇格（5.）に合流する | hold-fix（5. で直る。個別の変更は要らない） |
| 2 | 計画の差し替え（planner の replan） | `adopt_prepared` → `replan` → `apply_tree_plan_holds` → `plan_hold_writes` | `needs_decisions` の未回答だけで止め直す。open の決定の `needed_before` だけで指された unit は止め直さない。止めは採用と別の transaction で、失敗は警告だけ | hold-fix（止め直しの条件を `held_by_decisions` にそろえる） |
| 3 | 計画の差し替え（人の PUT・CoS の PUT・celerisctl） | `put_execution_plan` → `replan`、`put_plan_audited` → `plan_replan` | 止め直さない（本件の seq 787）。unit の段が今の段なら `plan_replan` が直接 `ready` にする | hold-fix |
| 4 | 初回の人の採用 | `adopt_human_plan` → `plan_hold_writes` | `needs_decisions` だけを見る | hold-fix（2. と同じ関数を直せば同じ規則になる） |
| 5 | 依存の解決（`dependency_ready`）と段の統合 | `promote_newly_ready`（dispatch gate・子の状態の写しの後）、`finish_phase_integration` の `ready_promotions`、`worker_finish` の `side_effect_rows`（`execution_scheduler` の `newly_ready`）、`unit_task_deps::settle_external`、`tree_adopt` の昇格 | `newly_ready` が決定を見ない。待ちを落とした `pending` の unit を `ready` にする（本件の seq 1130） | hold-fix |
| 6 | leaf の dispatch | `runnable_in_phase` | `ready` の unit を決定を見ずに起こす | 範囲外（不変条件「待ちのある unit は `pending`・`ready` にならない」を 2〜5 の書き込み側で守る。dispatch に同じ照合を重ねない） |
| 7 | 子 task の作成（kind task の unit） | `tree_units.rs` の `child_creation_candidates` → `task_ops::tree::answered_decisions` | `needs_decisions` だけを見る。`plan_hold_writes` は kind task の unit を止めない（子の作成で待つ前提）ので、replan の後は `needed_before` だけで指された kind task の unit の子が作られうる | hold-fix（子の作成の照合を `held_by_decisions` にそろえる） |
| 8 | task の resume・reopen | `task_ops::comment::reopen`（`Trigger::Reopen`）、task の resume | task の遷移だけで unit の `status` を変えない。後の昇格は 5. に合流する | hold-fix（5. で直る。個別の変更は要らない） |
| 9 | 回答・取り下げによる解放 | `task_ops::decision::release_rows` → `held_by_decisions` | open の `needed_before` と `needs_decisions` の両方を見る。正しい | 変更なし（規則の正本として使う） |
| 10 | クラスタ job の終了 | `job_end_target` → `holds_unit` → `held_by_decisions` | 正しい（ADR 2026-11-21-cluster-job-wait-worker-decisions） | 変更なし |
| 11 | 決定を出した時点の止め | `Dispatcher::worker_decisions` | `pending`・`ready` の unit だけを止める。`running`・`needs_continuation`・`blocked(question 等)` の unit は止めない | 範囲外（提案 1.） |
| 12 | 人の質問への回答で戻る unit | `dispatcher/work_units.rs` の回答の直後の処理 → `resume_after_answer` | `blocked`（question・limit・continuation_cap・plan_issue）の unit を決定を見ずに `ready`・`needs_continuation` に戻す | 範囲外（提案 1.） |

hold-fix への引き継ぎ（実装前 brief の材料）:
- 既存の再利用先: 規則は `task_ops::decision::held_by_decisions`（今は private。`holds_unit` が公開の入口）。試験は
  `crates/task-dispatch/src/dispatcher/tests/tree_decisions.rs`（`worker_declared_decisions`・`withdraw_cancels_the_held_units`・
  `phase_gate_continue_note_reaches_next_stage_leaf_and_child`、補助 `blocked_by_decision`）と、CoS の PUT は `task-api` の `cos/ops/tasks.rs` の経路。
- 再現の形: 木の task で leaf A の run が `needed_before: ["B"]` の決定を出す → 人か CoS の PUT で replan（B を持ち越す）→ (a) 段の途中確認の continue、
  (b) B の依存の WU の完了、のそれぞれで B が `ready`・`running` にならないことを見る。直す前は 3. と 5. の組で落ちるはず（未確認。hold-fix が確かめる）。
- `task_core::newly_ready` は純粋関数で決定の表を読めない。規則を task-core に二重に書かず、昇格を書く task-ops・task-dispatch の側で
  `held_by_decisions` を当てる形が規約 2・3 に沿う（判断は hold-fix に任せる）。
- replay（`task_ops::replay`）は `WorkUnitTransitioned` の reason `decision` を `blocked(decision)` に写す。止めを event で残せば replay は同じ結果を出す
  はず（未確認。hold-fix が試験で確かめる）。

## 証拠（読むだけ。提出時の HEAD で実行）

- `sqlite3 -readonly "file:/local/celeris/data/db/celeris.sqlite3?mode=ro"` で task 01M985CY47M9DDTT43VJNZPJYG の events（seq 220〜1621 の real-eval・
  pivot-eval の遷移、`execution_planned`、`transitioned`、`decision_*`）、`decisions`（4 行）、`work_units`（17 行）、seq 727・789 の計画の
  `units[].needs_decisions` を読んだ → いずれも exit 0。v2・v3 とも real-eval の `needs_decisions` は `["real-llm-pilot-run"]`。
- コードは base（`$CELERIS_WU_BASE`）の作業ツリーで読んだ。コードは変えていない。
- `bash scripts/dev/test-affected.sh` → exit 0（「試験対象の変更なし（docs のみ等）」、repo-health verdict=pass、new=0 worsened=0）
- `cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/progress-index.sh --check` → exit 0（ok）
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0（変えた path は ADR-0079 とこの進捗ファイルの 2 件）
- `cargo clippy --workspace -- -D warnings` は走らせていない（この unit は Rust を変えていない。closeout が提出時の HEAD で流す）

## 未解決

- 11・12 の経路（範囲外）。
- 待ちを落とした後の dispatch で、worker が同じ問いの決定（real-eval-pilot-output）を出し直した。受信箱に同じ問いが 2 件出た（範囲外。提案 2.）。

## 提案

1. 決定を出した時点で `running`・`needs_continuation`・`blocked(question 等)` の unit を `needed_before` で指した決定と、人の質問への回答で戻る unit
   （`resume_after_answer`）にも、ADR-0079 付記（2026-12-08）の規則を当てる別 task を起こす。今は指された unit が答えを待たずに続く。
2. worker が同じ unit に同じ問いの決定を出し直したとき（key は違う）、受信箱で前の決定と束ねるか、前の決定が open なら worker の前置きに
   「この unit は決定 <key> の答えを待っている」と出す（今回の 1.88 USD の run は入力が無いことに気づくまでに使われた）。
