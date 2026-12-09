---
title: 未回答の決定の needed_before に挙がった WU が段の continue と依存の解決で dispatch される不具合
tasks: [01M9BPT8T211KHY6G8SGVR54E5]
status: done
updated: 2026-12-09
---
# 未回答の決定の needed_before に挙がった WU が段の continue と依存の解決で dispatch される不具合

完了日: 2026-12-09（unit trace・hold-fix は 2026-12-08、closeout・dl-cancel-race・reclose は 2026-12-09 に完了）

## 結論（unit trace）

- real-eval の待ちを落としたのは CoS の PUT（replan v3、seq 787）。`task_ops::execution::plan_replan` が持ち越した行を `blocked(decision)` から
  `pending` に戻し、人・CoS の replan の経路は止め直しの関数 `task_ops::tree_plan::plan_hold_writes` を呼ばない。
- real-eval を `ready` にしたのは dispatch gate の `promote_newly_ready`（seq 1130）。条件は依存と段の障壁だけで、決定を見ない。
- 見立て (A) は不採用（一部だけ正しい）、(B) は中身を訂正して採用。
- 待ちの規則と代償は ADR-0079 の付記（2026-12-08）に書いた。unit trace はコードを変えていない。
- unit hold-fix で直した（下の「## 修正（unit hold-fix）」）。規則は新しい module `task_ops::decision::hold`（`decision` の子 module）の
  1 か所に置き、計画の採用と `pending` → `ready` の昇格と子 task の作成で当てる。planner の replan と初回の採用は採用と同じ書き込みで止め、
  人・CoS の PUT の replan の後は dispatch の前の止め直し（`hold::ready_holds`）で止める（ADR-0079 付記 2026-12-08 の 8.）。
- unit dl-cancel-race で、release gate で落ちた task-worker の download 取り消しの試験の競合を直した（下の「## リリース検証の差し戻し」）。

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

## 試験

試験は `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs`（`tree_decisions.rs` の子 module。親の
`DecisionAdapter`・`run_until_quiet`・`decision_spec`・`answer`・`blocked_by_decision` などをそのまま使う）。偽のアダプタと一時
ディレクトリだけで、実 LLM・外部ネットワークに出ない。判定は落ち着いた後の行と event と、アダプタが受けた run の文脈の数だけを見る
（時刻を比べない。`run_until_quiet` の 20 ms は既存の helper の待ち合わせの間隔で、判定には使わない）。人の replan は
`PUT /tasks/{id}/execution-plan` と同じ `task_ops::execution::replan`（origin human）を呼ぶ。CoS の PUT も同じ `plan_replan` を通り、
同じ行と event を書く（書き込みは task-api の `put_plan_audited` が監査と同じ transaction で `execution_plan_replan_tx` に渡す）。

| 試験 | 筋書き | 守る不変条件 |
|---|---|---|
| `needed_before_hold_stage_continue` | 段 s1（`review: human`）の leaf x の worker が決定 w（`needed_before: ["y"]`、y は段 s2）を出す → 途中確認の待ちの間に人が replan（leaf z を足す。w は計画に載せない）→ continue | (a) continue の後も y は `blocked(decision)`、run 0 本、replan の後に `ready`・`running` への遷移が無い。関係の無い z は done。w は open |
| `needed_before_hold_dependency_ready` | x の worker が w（`needed_before: ["y"]`）を出す → 人が replan で段 s2 に leaf y0 を足して y を y0 に依存させ、w を計画の `decisions` に載せる → y0 が done | (b) 依存の解決の後も y は止まったまま、run 0 本。計画は w を出し直さない（決定は 1 件） |
| `needed_before_hold_after_human_replan` | 本番の形: leaf y の worker が自分の key を `needed_before` に書いた w を出して止まる → 人が replan（leaf z を足し、w を計画に載せる） | replan の後も y は止まったまま、run 1 本のまま。z は done。y の遷移の最後の 2 つが `replan v2`（replan が `ready` に戻す）→ `decision`（dispatch の前の止め直し `ready_holds`）であること |
| `needed_before_hold_answer_releases` | 上の後に w に答える（`manual`） | 回答で y が `decision_answered` で戻り、dispatch され、2 本目の run の前置き（「人の決定」節）に `- w question w: manual entry（推奨と異なる）` が入る。root は done |

すべての試験の最後に `assert_replay_is_clean`（events からの replay が DB の行と一致する）を確かめる。

試験を足す理由: 既存の試験（`worker_declared_decisions`・`withdraw_cancels_the_held_units`・
`unanswered_decision_blocks_only_dependents_and_answers_flow_into_inputs`・`phase_gate_continue_note_*`）は、決定を出した後に
replan を挟まない。決定を出した時点の止め（`worker_decisions`）と planner の採用の止めだけを通るので、人・CoS の replan が止めを消し、
その後の昇格が決定を見ずに `ready` にする経路（本件）を検出できなかった。

### 直す前（試験だけの commit「test: needed_before の待ちの再現」で実行）

`cargo nextest run -p task-dispatch -E 'test(needed_before_hold_)'` → **exit 100**（出力の全文は run の artifacts の `before-fix.txt`）。

```
        FAIL [   0.798s] (1/4) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold::needed_before_hold_stage_continue
    thread '...needed_before_hold_stage_continue' panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs:39:5:
    y: WorkUnitRow { ... key: "y", ... status: Done, blocked_reason: None, ... }
        FAIL [   2.200s] (2/4) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold::needed_before_hold_answer_releases
    thread '...needed_before_hold_answer_releases' panicked at crates/task-dispatch/src/dispatcher/tests/tree_decisions.rs:276:25:
    answer ...: decision ... (open; the node ... is Done) cannot be answered
        FAIL [   2.217s] (3/4) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold::needed_before_hold_after_human_replan
    thread '...needed_before_hold_after_human_replan' panicked at .../needed_before_hold.rs:39:5:
    y: WorkUnitRow { ... key: "y", ... status: Done, blocked_reason: None, ... needs_decisions: ["w"], ... }
        FAIL [   2.257s] (4/4) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold::needed_before_hold_dependency_ready
    thread '...needed_before_hold_dependency_ready' panicked at .../needed_before_hold.rs:39:5:
    y: WorkUnitRow { ... key: "y", ... status: Done, blocked_reason: None, depends_on: ["y0"], ... needs_decisions: ["w"], ... }
     Summary [   2.269s] 4 tests run: 0 passed, 4 failed, 2059 skipped
```

4 本とも、open の決定 w が残ったまま y が走って done になった（answer_releases は木が先に終わって答えられなかった）。

### 直した後（提出時の HEAD で実行）

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_)'` → exit 0（4 tests run: 4 passed）
- `bash scripts/dev/test-affected.sh` → exit 0（対象 crate: celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・
  task-dispatch・task-ops・task-worker と web の typecheck+unit。`Summary 7243 tests run: 7243 passed (9 slow), 33 skipped`。
  repo-health `verdict=pass exit=0 findings=744 fail_grade=0 new=0 worsened=0`）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- 範囲 check（計画の `"scope":true` の command。`sh "$CELERIS_WU_SCOPE_PATHS"` の path を許す正規表現に当てる）→ exit 0（範囲外の path なし）
- 途中の不合格: 組み替えの最初の版は test-affected が exit 1（repo-health の `size.responsibility-growth`・`source-size` が
  `dispatcher/work_units.rs` の行と `Dispatcher` の method の数の増加を検出）。止め直しを task-ops の `hold::promotions`・`rehold_ready` に
  寄せ、dispatcher に行と method を足さない形にして通した。

### 変わらない挙動と、それを守る試験

| 挙動 | 試験（すべて test-affected で pass） |
|---|---|
| 計画が宣言した決定（origin planner）の待ち: 計画の決定は採用で出て、依存する unit だけが止まり、答えで進む | `unanswered_decision_blocks_only_dependents_and_answers_flow_into_inputs`、`limit_raise_answer_resumes_subtree` |
| `needed_before: ["self"]` の決定: 出した leaf・子だけが止まり、答えで再開し、答えが前置きに入る | `worker_declared_decisions`、`needed_before_hold_after_human_replan`・`_answer_releases`、`decision_fail_closed_*` |
| 取り下げた決定: 止めた unit を取り下げる | `withdraw_cancels_the_held_units` |
| 関係の無い WU の dispatch: 決定に指されない unit は走る | `worker_declared_decisions`（b が done）、`needed_before_hold_stage_continue`・`_after_human_replan`（z が done） |
| replan で計画から消えた planner の決定の取り下げ、持ち越した決定を出し直さない | `plan_invalid_replan_feeds_the_note_and_adopts_plan_v2`、`needed_before_hold_dependency_ready`（決定は 1 件のまま） |
| 待ちのある `ready` の unit を起こす前に `blocked(decision)` に戻す（人の replan の直後） | `needed_before_hold_after_human_replan`（y の遷移が `replan v2` → `decision`） |
| 段の途中確認の continue の note の伝達 | `phase_gate_continue_note_reaches_next_stage_leaf_and_child`・`phase_gate_continue_without_note_adds_nothing` |

## 修正（unit hold-fix）

### 実装前 brief

1. 根本原因: D7 の「`needed_before` が指す unit は待つ」が、決定を出した時点の `blocked(decision)` の 1 回の書き込みにしか無かった。
   `plan_replan` は持ち越した行の止めを消し、止め直しは planner の経路（`apply_tree_plan_holds`）だけ。昇格（`newly_ready` を使う経路）
   と子の作成は決定を見ない。症状は seq 1130・1139（`dependency_ready` → dispatch）に出た。
2. 責務 owner: 待ちの規則は `task_ops::decision` の `held_by_decisions`（回答の解放・クラスタ job の終了が使う）。止める書き込みは
   計画の採用（`tree_plan`・`execution::plan_replan`）と昇格の各経路と、dispatch の前（gate・並列 WU）。
3. 既存の再利用先: `held_by_decisions`・`still_holds`・`names_unit`・`answered_after_last_plan_fn`（そのまま移した）、`plan_hold_writes` の
   決定の部分、replay の理由 `decision` → `blocked(decision)`、試験の helper（`tree_decisions.rs`）。
4. 選択肢: (i) dispatch（`runnable_in_phase`）で決定を照合し、`ready` のまま見送る → 不採用（trace の 6.。待ちの表現が 2 つになる）。
   (ii) `task_core::newly_ready` に決定を渡す → 不採用（純粋関数に決定の表と events を持ち込み、規則を task-core に二重に書く）。
   (iii) 規則を task-ops の 1 module に置き、行を書く側（採用・昇格・子の作成）で当てる → 採用（ADR 付記 3.）。
   (iv) replan の止めを版の `ExecutionPlanned` の後に同じ transaction で積む → 不採用。前回の run はこれで実装したが、store の
   `execution_plan_replan_tx` は版の event を最後に積み、CoS の PUT の書き込みは task-api にあり、どちらもこの unit の範囲 check の外
   （check の不合格: task-api/src/execution.rs ほか 5 path）。代わりに (v) dispatch の前に `ready` の leaf を照合し、待ちのある unit を
   `ready` → `blocked(decision)` に書き戻す（`hold::ready_holds`）→ 採用。(i) と違い、表現は `blocked(decision)` の 1 つのまま。
   範囲の外の `tree_adopt`・`settle_external` の昇格も同じ止め直しで守る。
5. 新しい状態・分岐・fallback・port: 無し。`decision` の子 module `hold`（規則の移設先）と、`hold::ready_holds`・`hold::rehold_ready`
   （dispatch の前の止め直し）を足した。task・WU の状態・`blocked_reason`・DB の列・event の種類・設定は足していない。
6. 撤去対象: `dispatcher/phase_integration.rs` の `ready_promotions`（`hold::promotions` に置き換え）、`plan_hold_writes` の
   `needs_decisions` だけの止め直しの条件。
7. 不変条件: 決定の待ちがある unit は昇格で `ready` にならず、`ready` に戻されても起こされる前に `blocked(decision)` に戻り、kind task の
   unit は子を作らない（上の 4 本）。replay は DB と一致する（各試験の `assert_replay_is_clean`）。既存の挙動（上の表）。

### 変えたこと

- `crates/task-ops/src/decision/hold.rs`（新規。`decision.rs` の子 module）: 規則（`held_by_decisions` ほか、`decision.rs` から移した）と、
  `held_unit_ids`（節点の決定の行を読んで待ちのある unit を返す）、`hold_row`（`blocked(decision)` の行と遷移 `decision`）、`held_rows`・
  `promotions`（昇格の行に規則を当て、待ちのある `ready` の leaf も止め直す。kind integrate・task は除く）、`ready_holds`・`rehold_ready`
  （dispatch の前の止め直し）、`is_held`（子の作成）、`HOLD_REASON`。`decision.rs` の `release_rows`・`holds_unit`・`job_end_target` はここを使う。
- 計画の採用: `tree_plan::plan_hold_writes` の決定の部分を `plan_decision_writes` に切り出し、止め直しの条件を規則 1.
  （`held_at_plan_adoption`。この採用が次の計画なので `replan` と答えた行は止めない）にした。`execution::plan_replan` は /3 で木が
  有効なら `tree_plan::replan_decision_events` で計画の決定の要求・取り下げを `extra_events`（版の event の前、同じ transaction）に入れる。
  人・CoS の replan も計画の決定を出し、計画から消えた planner / human の決定を取り下げるようになった。unit の止めは replan では積まない
  （ADR 付記 8. の読み替え）。
- 昇格と dispatch の前: dispatch gate の `promote_newly_ready` と `finish_phase_integration` は `hold::promotions`、worker の終わりの
  `dependency_ready` は `held_rows`（遷移の理由は `blocked_reason` から `decision`・`dependency_failed`・`dependency_ready`）、並列 WU の
  2 本目以降は `hold::rehold_ready` で読む。
- 子 task の作成（`reconcile_tree_units`）: `is_held` の unit は子を作らない。
- `execution::plan_replan` の `ExecutionPlanned.reason` の組み立てを `replan_reason` に出した（関数の行数を増やさないため。挙動は同じ）。
- 前回の run の範囲 check の不合格（`crates/task-api/src/execution.rs`・`crates/task-ops/src/decision_hold.rs`・`lib.rs`・`tree_adopt.rs`・
  `unit_task_deps.rs`）: module を `decision/hold.rs` に移し、task-api・`lib.rs`・`tree_adopt.rs`・`unit_task_deps.rs` は base に戻した
  （`ReplanWrite.after_events` と `execution::write_replan_tx` は消した）。

### 他の経路の扱い（trace の表の番号）

1・8（continue・replan・resume・reopen）: 5. の昇格で直った。2・4（planner の replan・初回の採用）: 直した（採用と同じ書き込みで止める）。
3（人・CoS・celerisctl の replan）: 計画の決定は同じ transaction で出す。unit の止めは dispatch の前の止め直し（ADR 付記 8.）。
5（昇格）: gate・`finish_phase_integration`・worker の終わりは直した。`unit_task_deps::settle_external` と `tree_adopt` の昇格はこの unit の
範囲の外で変えていない。待ちのある unit を `ready` にしうるが、dispatch の前の止め直しで起こされない（提案 3.）。
6（dispatch）: `ready` のまま照合はしない。dispatch の前に `blocked(decision)` に書き戻す（gate と並列 WU の 2 本目以降）。
7（子の作成）: 直した。9・10: 規則の正本として使う。11・12: 範囲外のまま（提案 1.）。

## 受け入れ条件との対応

| 条件 | 対応する節・試験 |
|---|---|
| 0. 直す前に落ち、直した後に通る決定的な試験（(a) continue の後、(b) dependency_ready の後） | 「## 試験」の `needed_before_hold_stage_continue`（a）・`needed_before_hold_dependency_ready`（b）。直す前の失敗（exit 100、4 本とも fail）と直した後の通過（exit 0、4 passed）を「### 直す前」「### 直した後」に書いた |
| 1. 回答で ready → dispatch → 答えが run の入力に入る。planner の決定・self・取り下げ・関係の無い WU の挙動は変わらない | `needed_before_hold_answer_releases` と「### 変わらない挙動と、それを守る試験」の表 |
| 2. 原因の説明（seq 1127〜1139 と decisions の行、real-eval を ready にした関数と条件、見立て (A)(B) の採否、他の経路の一覧と扱い） | 「## 原因の経路」「## 見立ての採否」「## 他の経路」「### 他の経路の扱い」「## 範囲外」 |
| 3. 待ちの規則と代償を ADR に書く。task・WU の状態を足さない | ADR-0079 の付記（2026-12-08）。実装前 brief の 5.（状態・`blocked_reason`・列・event の種類・設定は足していない） |
| 4. 提出時の HEAD で test-affected・clippy・fmt が exit 0 | 「## 検査（提出時の HEAD）」 |
| 5. 本番の DB・config・release・daemon と task 01M985CY47M9DDTT43VJNZPJYG に触れていない | 「## 本番と項目 5 に触れていないこと」 |
| 差し戻し（release gate の cargo-test で task-worker の download 取り消しの試験が落ちた） | unit dl-cancel-race が試験の数え方の競合を直した（「## リリース検証の差し戻し」。製品のコードは変えていない）。unit reclose が統合の後の HEAD でその試験と task 全体の検査を流した（「## 検査（提出時の HEAD）」） |
| 前回の final review の助言（removal_missing） | 冒頭の結論の module 名を `task_ops::decision::hold` に直した。消えた関数 `phase_integration::ready_promotions` を挙げる ADR 2026-11-14 の 2 件（dependency-promotion-every-plan-version・phase-integration-finish-one-write）に、置き換え先 `task_ops::decision::hold::promotions` を示す付記（2026-12-09）を足した。過去の本文は変えていない |

## 検査（提出時の HEAD）

unit reclose が提出時の HEAD（最後の同期「integrate wu/dl-cancel-race (phase gate-fix)」の後。reclose は文書だけを変え、`crates/` を変えていない）で
実行した。基準は `git merge-base HEAD main`（main は「integrate wu/closeout (phase close)」。その後の差分は dl-cancel-race の task-worker の
試験 2 file と、進捗・ADR）。

- `cargo fmt --all -- --check` → **exit 0**
- `cargo clippy --workspace -- -D warnings` → **exit 0**（57 s）
- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_)'` → **exit 0**、`4 tests run: 4 passed, 2059 skipped`
  （`needed_before_hold_stage_continue`・`_dependency_ready`・`_after_human_replan`・`_answer_releases`）
- `cargo nextest run -p task-worker -E 'test(daemon_post_login_pair_login_reads_lms_and_refuses_idp_other_and_password_pages)'` → **exit 0**、
  `1 test run: 1 passed, 1346 skipped`（実 Chrome で 5.6 s。飛ばしの経路は無い）
- `CELERIS_WU_BASE=$(git merge-base HEAD main) bash scripts/dev/test-affected.sh` → **exit 0**（957 s。対象 crate: celeris・celeris-campaign・
  celerisctl・llm-proxy・task-api・task-dispatch・task-worker。nextest `Summary 6474 tests run: 6474 passed (12 slow), 32 skipped`、doc test は
  失敗 0、repo-health `verdict=pass`（new=0 worsened=0）・`all checks passed`。web は対象外（task-api とその依存を変えていない））
- `bash scripts/dev/check-doc-links.sh` → exit 0（ok）
- `sh scripts/dev/progress-index.sh --check` → exit 0（ok）
- 範囲: `git diff --name-only $CELERIS_WU_BASE..HEAD` は進捗と ADR 2026-11-14 の 2 件だけで、`crates/` を含まない。

この task の commit（件名。古い順）:
- trace: needed_before の待ちが落ちた経路を本番の events とコードで辿り、待ちの規則を ADR-0079 付記（2026-12-08）に書く
- trace: 進捗に検査の command と exit code を足す
- integrate wu/trace (phase investigate)
- test: needed_before の待ちの再現
- hold-fix: 決定の待ちの規則を task_ops::decision_hold に置き、replan の採用・昇格・子の作成で当てる
- hold-fix: 範囲内に組み替える（規則は task_ops::decision::hold、人・CoS の replan の止めは dispatch の前の止め直しで当てる）
- hold-fix: 止め直しを task_ops::decision::hold の promotions・rehold_ready に寄せ、dispatcher の行と method を増やさない
- hold-fix: dispatcher の行を増やさず、ADR-0079 付記 8. と進捗を範囲内の実装に合わせる
- hold-fix: 進捗に提出時の HEAD の検査の結果を書く
- integrate wu/hold-fix (phase fix)
- closeout: 提出時の HEAD の検査と受け入れ条件の対応・範囲外を進捗に書く
- integrate wu/closeout (phase close)
- dl-cancel-race: 取り消した download の file が消えるのを inotify で待ってから download dir を確かめる
- dl-cancel-race: 進捗に節「リリース検証の差し戻し」を書く
- dl-cancel-race: 進捗に clippy の結果と test-affected を reclose に回したことを書く
- dl-cancel-race: download dir の inotify の待ちを nix::libc で呼び、Cargo.toml の dev-dependency を戻す
- dl-cancel-race: 進捗に attempt 2 の試験と範囲 check の結果を書く
- integrate wu/dl-cancel-race (phase gate-fix)
- reclose: 進捗の冒頭の module 名を task_ops::decision::hold に直し、ADR 2026-11-14 の 2 件に昇格の関数の置き換え先の付記を足す
- reclose: 進捗に提出時の HEAD の検査の結果を書く（この commit）

release は celeris の取り込みが行う。unit reclose は `scripts/selfdeploy/release.sh`・`verify.sh` を走らせていない。

## 範囲外

trace が範囲外に残した経路と、hold-fix が範囲 check の外で変えなかった経路（番号は「## 他の経路」の表）。

- 11. 決定を出した時点の止め（`Dispatcher::worker_decisions`）: `running`・`needs_continuation`・`blocked(question 等)` の unit は止めない（提案 1.）。
- 12. 人の質問への回答で戻る unit（`resume_after_answer`）: 決定を見ずに `ready`・`needs_continuation` に戻す（提案 1.）。
- 6. leaf の dispatch（`runnable_in_phase`）: 決定の照合を重ねない。待ちは書き込み側と dispatch の前の止め直し（`hold::rehold_ready`）で守る。
- 5. のうち `tree_adopt` の昇格と `unit_task_deps::settle_external`: 範囲 check の外で変えていない。待ちのある unit を `ready` にしうるが、
  dispatch の前の止め直しで起こされない（提案 3.）。
- 3. の人・CoS の replan の unit の止めは版の event と同じ transaction に入らない（store の `execution_plan_replan_tx` と task-api の
  `put_plan_audited` は範囲外。提案 3.）。
- 同じ問いの決定を worker が出し直したこと（real-llm-pilot-run と real-eval-pilot-output の 2 件）と受信箱の表示: 依頼の範囲外（提案 2.）。

## 本番と項目 5 に触れていないこと

- 本番の DB は unit trace が `sqlite3 -readonly "file:...?mode=ro"` で読んだだけで、書いていない。config・release・daemon は変えていない
  （selfdeploy の script・`systemctl`・`~/.config/celeris` を使っていない）。
- task 01M985CY47M9DDTT43VJNZPJYG とその branch・決定・WU に触れていない（決定に答えていない）。試験は一時ディレクトリの DB だけを使う。

## 本番への移行

DB・config の変更は無い。既に `pending`・`ready` で待ちを落としている unit は、release の後の最初の昇格か dispatch の前の止め直しで
`blocked(decision)` に戻る。task 01M985CY47M9DDTT43VJNZPJYG には触れていない。

## 証拠（unit trace。読むだけ）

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
- `tree_adopt`・`settle_external` の昇格は待ちを見ないまま（dispatch の前の止め直しで起こされはしない。提案 3.）。
- 待ちを落とした後の dispatch で、worker が同じ問いの決定（real-eval-pilot-output）を出し直した。受信箱に同じ問いが 2 件出た（範囲外。提案 2.）。

## 提案

1. 決定を出した時点で `running`・`needs_continuation`・`blocked(question 等)` の unit を `needed_before` で指した決定と、人の質問への回答で戻る unit
   （`resume_after_answer`）にも、ADR-0079 付記（2026-12-08）の規則を当てる別 task を起こす。今は指された unit が答えを待たずに続く。
2. worker が同じ unit に同じ問いの決定を出し直したとき（key は違う）、受信箱で前の決定と束ねるか、前の決定が open なら worker の前置きに
   「この unit は決定 <key> の答えを待っている」と出す（今回の 1.88 USD の run は入力が無いことに気づくまでに使われた）。
3. `tree_adopt` の `release_dependents` と `unit_task_deps::settle_external` の昇格に `task_ops::decision::hold::promotions` を当てる（この unit の
   範囲 check の外だった）。人・CoS の replan の unit の止めを版の event と同じ transaction に入れるなら、store の `execution_plan_replan_tx` が
   版の event の後に event を積めるようにし、task-api の `put_plan_audited` もそれを使う（store・task-api の変更を許す unit で）。

## リリース検証の差し戻し

unit dl-cancel-race（2026-12-09）。main（「integrate wu/closeout (phase close)」）の release gate の cargo-test の段が 1 件だけで落ちた。この task の差分（task-dispatch・task-ops・task-core）とは関係の無い task-worker の browser の試験で、試験の数え方の競合を直した。製品のコードは変えていない。

### gate の失敗

- 試験: task-worker の `browser::post_login_tests::daemon_post_login_pair_login_reads_lms_and_refuses_idp_other_and_password_pages`（9080 passed・1 failed、nextest exit 100）。
- 場所: `crates/task-worker/src/browser_post_login_tests.rs:577` の `assert_eq!(read_dir(download_dir).count(), 1)` が left 2・right 1。直前の `tab2.download_by_script("dl-other", "canceled")` は Ok を返していた（取り消しの event は届いていた）。
- 証拠: `/local/celeris/state/releases/.deliveries/01M9BPT8T211KHY6G8SGVR54E5/<sha>/prepare.log` の末尾（`CELERIS_TEST_SUMMARY` の `"passed": 9080, "failed": 1` と `test-parallel: failed: task-worker browser::post_login_tests::daemon_post_login_pair_login_reads_lms_and_refuses_idp_other_and_password_pages`）。gate の試験ログ本体（`.build/<sha12>/.gate-cargo-test.log`）は、この run の開始時には後の release の build で `.build/tree/` が作り直されて残っていなかった。entry の名前は gate の記録からは確かめられない。

### 2 個目の entry の正体

結論: 取り消した他 origin の download の途中の file `<guid>.crdownload`（大きさ 0。fixture は他 origin の本体を 8 秒止める）と見る。gate の記録が無く再現もできなかったので、名前は未確認。根拠は次の 2 つ。

1. Chromium の download の file の流れを strace で記録した（`strace -f -e trace=openat,rename,renameat,renameat2,unlink,unlinkat -e inject=unlink,unlinkat:delay_enter=700000 <task_worker の試験 binary> <上の試験> --exact`、exit 0、71.7 s）。LMS の download は `$TMPDIR/.org.chromium.Chromium.<rand>` に作られ、target が決まると download dir の `<guid>.crdownload` に rename され、完了で `<guid>` に rename された。取り消した他 origin の download は `$TMPDIR/.org.chromium.Chromium.<rand>` のまま unlinkat で消えた（取り消しが target の決定より先だった）。つまり download dir に途中の file が入るのは、取り消しが target の決定の後に届いたときだけで、その file の名前は `<guid>.crdownload` になる。
2. Chromium は取り消しで download item の状態を先に変えて `downloadProgress`（canceled）を出し、途中の file の削除は download の sequence に別に投げる。event の直後に dir を数えると、削除の前なら 2 になる。負荷の下で target の決定が取り消しより先になり、削除が event より遅れたときだけ落ちる（2026-11-11 の `agent-docs/progress/2026-11-11-review-checks-under-load.md`「証拠（attempt 2）」と同じ失敗。単独の再実行は pass）。

決定的な再現はできなかった。試した手順と理由:
- 試験側で取り消しを遅らせる案: 他 origin の download を `setTimeout(()=>click(),0)` で起こし、試験が CDP の event を読まずに download dir に `.crdownload` が現れるのを待つ一時的な改変（commit していない）を、strace で Chromium の unlink を 700 ms 遅らせて走らせた（exit 101、128.6 s）。60 s 待っても `.crdownload` は dir に現れず、他 origin の file は `$TMPDIR/.org.chromium.Chromium.<rand>` のまま消えた。取り消しは試験の event の読みとは別に Chromium へ届いており、試験側から「target の決定の後に取り消しが届く」順を作れなかった。
- 残る手は Chromium の DevTools の pipe の read だけを遅らせることだが、strace の inject は fd で絞れず全 thread の read を遅らせる。製品の sink に試験専用の遅延 hook を足す案は、取り消しを遅らせる hook を D2-6 の経路に置くことになるので採らなかった。

### 製品の不具合の有無（受け入れ条件 3）

取り消しの後も他 origin の data が dir に残り続ける証拠は無い。strace の記録では取り消した download の file は消えている。新しい待ちは、他 origin の file が残り続けると `DOWNLOAD_EVENT_TIMEOUT`（60 s）で entry の名前と大きさを出して落ちるので、試験は緩めていない。`browser_cdp_sink.rs` の D2-6 の経路と ADR は変えていない。

### 直した場所

- `crates/task-worker/src/browser_post_login_tests.rs`: `Agent::download_by_script` が download の guid を返す。新しい helper `wait_download_dir_holds_only(dir, kept, canceled)` は、download dir の名前の集合が完了した download の guid（allowAndName は file を guid で名付ける）だけになるまで待つ。待ちは dir の inotify（IN_CREATE・IN_DELETE・IN_MOVED_FROM・IN_MOVED_TO）を poll で待つ event 待ちで、watch を張ってから見るので見落としが無い。inotify・poll・read は task-worker の既存の依存 nix が再公開する `nix::libc` で呼ぶ（同じ file の既存の試験も `nix::libc::send`・`recv` を使う）。上限は既存の `DOWNLOAD_EVENT_TIMEOUT` だけで、時間を推測した sleep は足していない。上限に達すると、期待した guid・取り消した guid・`download_dir_entries`（各 entry の `名前 (大きさ bytes)`）を出して落ちる。
- 同じ file の試験と `crates/task-worker/src/browser_launcher_run_tests.rs` の `launcher_credential_post_login_pair_login_then_reads_only_the_lms` は、取り消しの event の直後の `read_dir().count()` をやめ、同じ helper を `&[lms]` と取り消した guid で呼ぶ。
- `crates/task-worker/Cargo.toml` は変えていない。attempt 1 は dev-dependencies の nix に `inotify`・`poll` の feature を足し、この unit の範囲 check（変えてよい path は `crates/task-worker/src/browser_`・`agent-docs/progress/`・`agent-docs/adr/`）が `out of scope: crates/task-worker/Cargo.toml`（exit 1）で落ちた。attempt 2 は Cargo.toml を base に戻し、helper を `nix::libc` の直接の呼び出しに書き換えた。
- 守る不変条件: 取り消した他 origin の download の file は dir に残らず、完了した file は LMS の 1 件だけ。旧い数え方は event と Chromium の file の削除の順に依存していたので、負荷の下で偽の失敗を出した。新しい待ちは削除を待つので順に依存しない。

### 試験と検査（この unit の attempt 2 の HEAD で実行）

- `cargo nextest run -p task-worker --lib -E 'test(daemon_post_login_pair_login_reads_lms) | test(launcher_credential_post_login_pair_login_then_reads_only_the_lms)'` → exit 0、2 passed（`nix::libc` に書き換えた後。直す前の HEAD でも exit 0、2 passed。競合は負荷の下でだけ出る）。
- 範囲 check（計画の check と同じ command。`sh "$CELERIS_WU_SCOPE_PATHS"` の path から `crates/task-worker/src/browser_`・`agent-docs/progress/`・`agent-docs/adr/` を除く）→ exit 0。変えた path は `browser_post_login_tests.rs`・`browser_launcher_run_tests.rs`・この進捗の 3 つ。
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- 参考: `cargo clippy -p task-worker --tests -- -D warnings` → exit 101。指摘の 2 件は `crates/task-worker/src/adapter.rs:561`（type_complexity）と `crates/task-worker/src/cluster_login/tests.rs:1336`（manual_contains）で、この unit が変えていない file の既存の指摘。変えた 2 つの試験 file には指摘が無い。
- `bash scripts/dev/test-affected.sh` は、この run の壁時計（3000 s）の中では走らせていない。対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker（`--list`）。計画の unit reclose が統合の後の HEAD で走らせる。
- task-dispatch・task-ops・task-core のコードは変えていない（`git diff --stat $CELERIS_WU_BASE..HEAD` は task-worker の試験の 2 file とこの進捗だけ）。

### 統合の後の HEAD での確認（unit reclose、2026-12-09）

- 直した試験 `daemon_post_login_pair_login_reads_lms_and_refuses_idp_other_and_password_pages` は、統合「integrate wu/dl-cancel-race (phase gate-fix)」の
  後の HEAD で exit 0、1 passed（実 Chrome）。
- dl-cancel-race が回した `test-affected`（基準 `git merge-base HEAD main`、対象に task-worker を含む）と clippy・fmt の結果は「## 検査（提出時の HEAD）」。
- 負荷の下でだけ出る競合なので、単独の pass は修正の証拠にならない。修正の根拠は、待ちが event と file の削除の順に依存しなくなったこと（上の「直した場所」）。
