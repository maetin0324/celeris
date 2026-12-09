---
title: needed_before の待ちを残りの経路に当てる（走行中・continuation・質問・子 task の unit、後からの採用・settle_external の昇格、採用・replan の止めを版と同じ transaction に）
tasks: [01M9CM3MEY601YK0S9P1311DYG]
status: done
updated: 2026-12-09
---
# needed_before の待ちを残りの経路に当てる

完了日: 2026-12-09

task 01M9CM3MEY601YK0S9P1311DYG。人（rmaeda）の依頼（2026-12-09 05:20Z、operator が取り次ぎ）で、task 01M9BPT8T211KHY6G8SGVR54E5 の記録
`agent-docs/progress/2026-12-08-needed-before-hold.md` の「提案」1 と 3 を実装する。提案 2（同じ問いの決定の出し直し）は task 01M9CM3MEDB5TEFJG2PCTNE1HY の範囲。

規則と代償は ADR-0079 の「付記（2026-12-09）: 残りの経路の needed_before の待ち」（以下「付記」。番号は付記の 1.〜12.）。待ちの判定は付記（2026-12-08）の 1.
（`task_ops::decision::hold` の `held_by_decisions`）のまま。基準は `git merge-base HEAD main`（WU は `$CELERIS_WU_BASE`）。

## 経路の表

01M9BPT8T211 の記録の「## 他の経路」の表 1〜12 を引き継ぎ、13〜16 を足した。「今の挙動」は基準の commit（main「integrate wu/reclose (phase reclose)」）の挙動。
「扱い」は closeout の時点の結果で、先頭の語が「直した」「消した」「変更なし」「範囲外に残した」のどれかで、括弧に理由を書く。
01M9BPT8T211 の提案 2（同じ問いの決定の出し直し）は表に載せない。task 01M9CM3MEDB5TEFJG2PCTNE1HY の範囲で、この task では扱っていない。
試験の接頭辞は `needed_before_hold_`（表では接頭辞を `_` に略す）。task-dispatch の試験は `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs`、
`_cos_put` は task-api の CoS の `PUT` の試験。「既存」は 01M9BPT8T211 で足した試験で、挙動が変わらないことを確かめる。

| # | 経路 | 関数 | 今の挙動 | 扱い | unit | 試験 |
|---|---|---|---|---|---|---|
| 1 | 段の途中確認の continue・replan | task の遷移（`phase_continue`・`phase_replan`） | task だけを `ready` にし、unit は直後の dispatch gate の昇格（5）に合流する（01M9BPT8T211 で直った） | 変更なし（01M9BPT8T211 で直った。task の遷移は unit を書かず、unit の昇格は 5 の `hold::promotions` が止める。この task の変更の後も `_stage_continue` が通る） | closeout（既存の試験で確かめる） | `_stage_continue`（既存） |
| 2 | planner の replan | `adopt_prepared` → `replan` → `apply_tree_plan_holds` → `plan_hold_writes` | 規則で止め直すが、採用と別の transaction で、失敗は警告だけ。版の commit と止めの間に待ちのある unit が `pending`・`ready` として記録される | 直した（付記 9.。`TreePlanOutcome` を `replan`・`plan_replan` に渡し、止めを `replan_holds` → `plan_hold_writes` で組み、版の event の後に同じ transaction で積む。replan の後の `apply_tree_plan_holds` の呼び出しは hold-replan、関数そのものは hold-planner が消した） | hold-replan・hold-planner | `_planner_replan_same_tx`・`_replan_gate_combo`・`_replan_failed_child_limit` |
| 3 | 人の PUT・CoS の PUT・celerisctl の replan | `put_execution_plan` → `replan`、`put_plan_audited` → `plan_replan` → `execution_plan_replan_tx` | 計画の決定の要求・取り下げは同じ transaction で積む（`replan_decision_events`）。unit の止めは積まず、dispatch の前の止め直しまで遅れる。commit の時点で待ちのある unit が `ready` として記録される | 直した（付記 9.。止めは `plan_hold_writes` の 1 か所、store の `execution_plan_replan(_tx)` が版の後の event〈`after_events`〉を受け取り、`put_plan_audited` もそれを使う。止める行の「replan vN」は `pending`。`replan_decision_events` は消した） | hold-replan | `_replan_same_tx`・`_cos_put`・`_replan_withdrawn_decision`・`_after_human_replan`（既存。「replan vN → ready → decision」の期待を直す） |
| 4 | 初回の人の採用 | `adopt_human_plan` → `apply_plan_adoptions` → `plan_hold_writes` | 規則で止め、版の event の後に同じ書き込みで積む（01M9BPT8T211 で直した） | 変更なし（01M9BPT8T211 で直り、版と同じ書き込みで止める。同じ採用で取り下げる決定を見るため `hold::promotions` を通さない。付記 8.。hold-planner が止めの組み立てを planner の採用と同じ `tree_plan::adoption_holds` に寄せたが、挙動は変えていない） | hold-promote（変わらないことを確かめる） | `_plan_adoption_withdrawn` |
| 5 | 依存の解決と段の統合の昇格 | `promote_newly_ready`・`finish_phase_integration`・worker の終わりの `dependency_ready`、`tree_adopt::prepare_adopt` の `release_dependents`、`unit_task_deps::settle_external` | 前の 3 つは `hold::promotions`・`held_rows` で止める（01M9BPT8T211 で直した）。`release_dependents` と `settle_external` は決定を見ずに `ready` にする（dispatch の前の止め直しで起こされはしない） | 直した（残りの 2 つ。付記 8.。昇格の行を `hold::dependency_promotions` で組み、`hold::hold_promotions` に通してから書く。`release_dependents` は消し、`settle_external` は循環を避けて `task_ops::external_deps` に移した） | hold-promote | `_tree_adopt`・`_settle_external`・`_dependency_ready`（既存） |
| 6 | leaf の dispatch | `runnable_in_phase`（前に dispatch gate の `promotions` と並列 WU の 2 本目以降の `hold::rehold_ready`） | `ready` を決定を見ずに起こす。dispatch の前の止め直しは `ready` だけを見る。`needs_continuation` の continuation の dispatch には止め直しが無い | 直した（付記 10.）: dispatch に照合は重ねない。止め直し（`hold::ready_holds`）は残し、`needs_continuation` に広げた。dispatch gate の `promotions` と並列 WU の `rehold_ready` は run と continuation を起こす前に呼ぶ | hold-dispatch | `_reclaimed_run` |
| 7 | 子 task の作成と子の写し（kind task の unit） | `child_creation_candidates` → `hold::is_held`、`reconcile_tree_units` → `unit_mirror` | 待ちのある unit は子を作らない（01M9BPT8T211 で直した）。子が `done` になると、unit が指されていても `done` を写す。止めている間の replan は子の結び付きを外す | 直した（子の作成は変更なし。子の `done` の時点で指されていれば `running` → `blocked(decision)`〈`child_task_id` を保つ〉、解放は `running` に戻し次の照合が `done` を写す。止めている間の replan は `carries_child` で `running` で持ち越す。付記 6.） | hold-child | `_child_unit`・`_replan_while_child_held`・`_replan_drops_child_hold` |
| 8 | task の resume・reopen | `task_ops::comment::reopen`、task の resume | task の遷移だけで、後の昇格は 5 に合流する | 変更なし（task の遷移だけで unit を書かず、後の昇格は 5 の規則が止める。止めた unit の戻りは 9 の解放が決める） | closeout（既存の試験で確かめる） | 5 の試験 |
| 9 | 回答・取り下げによる解放 | `task_ops::decision::release_rows` → `held_by_decisions`、`withdraw_rows` | 戻り先は、最後の run がクラスタ job の wait の unit（`waited_units`）なら `needs_continuation`、他は `ready`・`pending`。取り下げは `pending`・`ready`・`blocked` を `cancelled`（doc は「まだ走っていないもの」） | 直した（付記 5.: 戻り先を最後の止めの遷移の `from` で決める。付記 7.: 走った後に止めた unit も `cancelled`〈対象の状態は元から含まれ、doc を直した〉。`waited_units` は残した〈畳む条件は付記 5. の (a)・(b)。「提案」2〉） | hold-running（kind task の `running` への戻りは hold-child が試験する） | `_answer_releases`（既存）・`_withdraw_after_run` |
| 10 | クラスタ job の終了 | `job_end_target` → `holds_unit` → `held_by_decisions` | 正しい（ADR 2026-11-21-cluster-job-wait-worker-decisions）。止めの遷移の `from` は `blocked` で、解放の戻り先は `waited_units` が決める | 変更なし（正しい。止めの遷移の `from` が `blocked` なので解放の戻り先は `waited_units` に残る。畳む条件は付記 5.、後続は「提案」2） | — | 既存の cluster job の wait の試験 |
| 11 | 決定を出した時点の止めと、走行中の unit の run の終わり | `Dispatcher::worker_decisions`、`run_settlement::work_unit` | `pending`・`ready` の unit だけを止める。`running` の unit は run の終わりに決定を見ずに `needs_continuation`・`ready`・`done` に進む。`needs_continuation` の unit はそのまま次の continuation に進む。`blocked(question 等)` の unit は止めない | 直した（付記 2.: run は止めず、run の終わりにまだ待ちがあれば止める〈`hold_for_other_decisions`〉。`done` は記録しない。付記 3.: `needs_continuation` は決定を出した時点で止める。`blocked(question 等)` は理由を保ち、12 の回答の時点で当てる。self の止めは変えない） | hold-running | `_running_unit`・`_running_question`・`_needs_continuation`・`_self_continue_unchanged` |
| 12 | 人の質問等への回答で戻る unit | `dispatcher/work_units.rs` の回答の直後 → `resume_after_answer` | `blocked(question・limit・continuation_cap・plan_issue)` の unit を決定を見ずに `ready`・`needs_continuation` に戻す | 直した（付記 4.: 回答の遷移〈reason `answer`、窓を 0 に戻す〉を残し、まだ待ちがあれば止めの遷移を同じ書き込みに積む。`hold::after_answer`） | hold-answer | `_question_answer`・`_limit_answer` |
| 13 | 持ち主の無い running の WU の回収 | `SqliteStore::recover_work_unit`（`dispatcher/phase_integration.rs` から呼ぶ） | checkpoint の有無で `ready`・`needs_continuation` に戻す。決定を見ない | 範囲外に残した（付記 10.: store は `task_ops` の規則を呼べず〈依存は task-ops → task-core の一方向〉、写すと二重実装で lease の class も変わる）。dispatch の前の止め直しが run・continuation を起こす前に止める（hold-dispatch が `needs_continuation` に広げた）。撤去は「提案」1 | hold-dispatch（止め直しで守ることを確かめる） | `dispatcher/tests/orphan_work_units.rs`（既存）と `_reclaimed_run` |
| 14 | credential の再開 | `credential_resume::requeue_work_unit` | `blocked` を checkpoint があれば `needs_continuation`、無ければ `ready` に戻す。決定を見ない | 範囲外に残した（付記 10.: credential の class で、規則を写すと二重実装）。止め直しが止める。撤去は「提案」1 | hold-dispatch | `credential_resume_tests.rs`（既存）。止め直しの関数は 13 と同じ（`_reclaimed_run`） |
| 15 | repair の行 | store の `review_repair_apply`・`delivery_repair_apply` | repair の WU（`phase` 無し）を足す。決定を見ない | 範囲外に残した（付記 10.: store の class。統合の repair の `Dispatcher::add_integration_repair` も同じ形で、unit hold-dispatch の writer の表で見つけた）。止め直しが止める。撤去は「提案」1 | hold-dispatch | 既存の repair の試験 |
| 16 | planner の採用の後の止め | `Dispatcher::apply_tree_plan_holds`（`health_review/plan_adoption.rs` の `adopt_prepared` から） | 採用の後に別の transaction で `plan_hold_writes` を当てる。失敗は警告だけ | 消した（付記 9.。初回の planner の採用も版の event の後に同じ transaction で止める） | hold-planner | `_planner_adopt_gate`・`_planner_replan_same_tx` |

13〜15 の止め直しの撤去の条件と責任者は付記 10.。後続の task は「## 提案」の 1。

集計: 直した 8 行（2・3・5・6・7・9・11・12。2 は hold-replan と hold-planner の 2 unit）、消した 1 行（16）、変更なし 4 行（1・4・8・10）、範囲外に残した 3 行（13〜15）。

## 設計（unit adr）

- ADR-0079 の末尾に「## 付記（2026-12-09）: 残りの経路の needed_before の待ち」を足した（設計 brief の選択肢 B。不採用の A・C〜H と採用の I の理由は
  付記の「### 選択肢」の表）。付記の 1.〜10. が規則と代償、11. が付記（2026-12-08）の 6.・8. の読み替え、12. が足さないもの（新しい状態・
  `blocked_reason`・DB の列・event の種類・設定の欄は足さない）。
- 質問と決定の両方を持つ unit（付記 1.）、self の止めとの違い（付記 1.）、解放の戻り先（付記 5.）、kind task の unit（付記 6.）、止め直しの撤去の
  条件と責任者（付記 10.）を書いた。`waited_units` はこの task では畳まない（付記 5. に条件）。
- コード（`crates/`・`web/`）は変えていない。

## unit hold-running

付記の 1.・2.・3.・5.・7. を実装した（表の 9・11）。試験は `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs` の 5 本。

### 実装前 brief

1. 根本原因: 決定を出した時点の止め（`Dispatcher::worker_decisions`）は `pending`・`ready` の unit だけを書き、名指しの判定を `hold::names_unit` と別に写していた。run の終わり（`run_settlement::work_unit`）は他の unit の決定を見ずに `done`・`ready`・`needs_continuation` に進めた。解放（`release_rows`）は戻り先を `waited_units` と昇格の規則だけで決め、走った後に止めた unit の continuation に戻せなかった。
2. 責務 owner: 規則は `task_ops::decision::hold`（`names_unit`・`hold_row`・`is_held`）、解放と取り下げは `task_ops::decision`（`release_rows`・`withdraw_rows`）、run の終わりの遷移は `run_settlement::work_unit`。
3. 既存の再利用先: `hold::names_unit`・`hold_row`・`is_held`（= `held_by_decisions`）、self の止め（`hold_for_worker_decisions`）の形、試験の `DecisionAdapter`・`assert_replay_is_clean`。
4. 選択肢: 付記の選択肢 B（run は止めず、run の終わりに止める。`done` は記録しない）。
5. 新しい状態・分岐・fallback・port: 状態・`blocked_reason`・event の種類は足していない。足した分岐は run の終わりの止め（`hold_for_other_decisions`、行き先が `ready`・`pending`・`done`・`needs_continuation` のときだけ）と、解放の戻り先（止めの遷移の `from`）。足した関数は `hold::hold_row_by_run`（`hold_row` に run を記す）と `run_settlement::work_unit_transition`（run の終わりの遷移の event。`needs_continuation` の止めを同じ書き込みに積む）。
6. 撤去対象: `worker_decisions` の名指しの判定と止めの行の組み立ての写し、古い説明（`worker_decisions` の「まだ走っていないもの」、`hold_for_worker_decisions` の doc〈`note_cluster_wait_decisions` の上に紛れていた〉、`withdraw_rows` の doc）。`dispatcher.rs` の `WorkerDecisions.held_rows` の doc（「`pending` / `ready`」）はこの unit の範囲（check の path）の外なので変えず、下の引き継ぎに書いた。
7. 不変条件: 他の unit の open の決定に指された unit は、決定を出した時点と run の終わりの後に `ready`・`pending`・`needs_continuation`・`done` として commit されない。走っている run は取り消さない。self の止めの戻り先・質問・失敗の行き先・費用の精算・lease の外し方（`running` を離れたら外す）・done の判定は変えない。試験は下の 5 本と既存の `tree_decisions`・`run_settlement` の試験。

### 変更

- `hold::names_unit` を公開し、引数を `needed_before: &[String]` にした（決定の行と worker の決定の要求の両方に当てる）。`decision.rs` の 3 か所の呼び出しを合わせた。
- `Dispatcher::worker_decisions`（`dispatcher/tree_units.rs`）: 名指しの判定を `hold::names_unit`、止めの行を `hold::hold_row_by_run` にし、`needs_continuation` の unit も止める（付記 3.）。
- `run_settlement::work_unit::hold_for_other_decisions`: worker 完了の経路が self の止めの後に `hold::is_held` で確かめて呼ぶ（付記 2.）。行き先が `ready`・`pending`・`done` なら self の止めと同じ形で `running` の行を `blocked(decision)` にする（lease を外し、`plan_complete` を偽、昇格と依存の止めを書かず、`done` も WU の commit も書かない）。行き先が `needs_continuation` なら遷移はそのままで、`work_unit_transition` が止めの遷移（`needs_continuation` → `blocked(decision)`）を同じ書き込みに積む。`blocked(*)`・`failed`・`cancelled` は変えない（質問は畳まない）。task の trigger は `Continue{advance}`、outcome は「decision: WorkUnit <key> は他の unit の決定を待ちます」。状態だけを戻す run（harness_error・取り消し）は WU の行だけを止め、trigger と outcome は変えない。
- `release_rows`（`task_ops::decision`）: 戻り先を unit の最後の止めの遷移（events の `blocked` への `WorkUnitTransitioned`）の `from` で決める（付記 5.）。`needs_continuation` → `needs_continuation`、kind task の unit の `running` → `running`、`blocked`（クラスタ job の終了の止め）か遷移が無く `waited_units` にある unit → `needs_continuation`、他は従来どおり `ready`・`pending`。`waited_units` は畳まずに残した（付記 5. の条件。doc に書いた）。self の止め（leaf の `from` が `running`）は従来どおり `ready`・`pending`。
- `withdraw_rows` の対象は変えていない（`pending`・`ready`・`blocked`。走った後に止めた unit を含む）。doc を付記 7. に合わせた。
- repo health の `size.responsibility-growth` が `Dispatcher::finish_worker_result_with`（閾値 200 行を超える関数）の 9 行の伸びで fail したので、run の終わりの遷移の event の組み立てを `run_settlement::work_unit_transition` に移した。`crates/task-dispatch/src/dispatcher` の本体の行数は基準より減った（`tree_units.rs` +17/−33、`worker_finish.rs` +13/−15）。`dispatcher.rs` は変えていない。

### 直す前

試験だけの commit（件名「test: 走行中・continuation の unit の needed_before の待ちの再現」）で実行した。

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_)'` → exit 100。9 本のうち 6 本が通過、3 本が失敗。
  - `needed_before_hold_running_unit`: 失敗（needed_before_hold.rs:265 の `blocked_by_decision(y)`）。y の run が done で終わり、y は `Done`（runs 1）になった。
  - `needed_before_hold_needs_continuation`: 失敗（:361）。y は continuation の run を走らせて `Done`（runs 2、continuations 1）になった。
  - `needed_before_hold_withdraw_after_run`: 失敗（:472）。y は `Done` で、取り下げの前に止まっていない。
  - `needed_before_hold_running_question`（回帰）: 通過。y は `blocked(question)`、質問は outcome「question: …」に残る。
  - `needed_before_hold_self_continue_unchanged`（回帰）: 通過。答えの後に y は `ready` に戻り、最初から走る。
  - 既存の 4 本（`_stage_continue`・`_dependency_ready`・`_after_human_replan`・`_answer_releases`）: 通過。
- 単独でも `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_running_question)'` → exit 0（1 passed）。

試験の作り: x と y は同じ段の並列の leaf（git の worktree と provider の枠 3）。y の最初の run は試験が `tokio::sync::Notify` を開くまで始まらないので、x の決定を記録する時点で y は必ず `running`。`_needs_continuation` は x の最初の run を同じように止め、drain（`set_accepting_new_work(false)`）の間に y の yield を記録して y を `needs_continuation` に保ってから x の決定を記録する。判定は状態だけで、時刻を比べない（tick の間の 20ms は run の完了を待つ譲りで、既存の `run_until_quiet` と同じ）。各試験の最後に `assert_replay_is_clean`。

### 直した後

提出時の HEAD で実行した（範囲外の `dispatcher.rs` の 1 行を戻した commit の後に下の全部を取り直し、同じ結果だった）。

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_)'` → exit 0。9 tests run: 9 passed。
  - `_running_unit`: y は run の終わりに `blocked(decision)`（lease 無し、最後の遷移の理由 `decision`、`Done` への遷移なし）、y の run は 1 本、root は done でない。w に答えると y が走り（2 本目）、前置きの「人の決定」に「- w question w: manual entry（推奨と異なる）」が入り、root は done。
  - `_needs_continuation`: y は決定を出した時点で `blocked(decision)`（止めの遷移の `from` は `needs_continuation`）、continuation の run は起きない。答えると y は `needs_continuation` に戻り、continuation の run（`continuation` あり）の前置きに答えが入る。
  - `_withdraw_after_run`: 取り下げで y と依存の z が `cancelled`（z の run は 0 本）、root は done。
  - `_running_question`・`_self_continue_unchanged`: 直す前と同じく通過。
- `cargo nextest run -p task-dispatch -p task-ops -E 'test(/tree_decisions|run_settlement|cluster_job|decision|tree_/)'` → exit 0。247 tests run: 247 passed（既存の `tree_decisions`・`run_settlement`・クラスタ job の wait・決定の試験）。
- `bash scripts/dev/test-affected.sh` → exit 0。nextest 7248 tests run: 7248 passed、33 skipped。web の tsc -b と vitest（108 files、777 tests passed）、`repo-health: verdict=pass`（worsened 0）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh` → exit 0（`size.responsibility-growth` pass）。

### 他の unit への引き継ぎ

- hold-child: `release_rows` は kind task の unit の止めの遷移の `from` が `running` なら `running` に戻す（付記 5.・6.）。子の `done` の時点の止め（`running` → `blocked(decision)`）は hold-child が書く。
- hold-answer: 質問の回答の後の止め（付記 4.）の遷移の `from` が `needs_continuation` なら、解放はこの unit の `release_rows` で `needs_continuation` に戻る。
- 状態だけを戻す run（harness_error・取り消し）の終わりも WU の行を `blocked(decision)` にする（付記 2. の「行き先が `ready`」に当てた）。task の trigger と outcome は変えない。
- closeout（または `dispatcher.rs` を範囲に持つ unit）: `crates/task-dispatch/src/dispatcher.rs` の `WorkerDecisions.held_rows` の doc は「`pending` / `ready`」のままで、この unit の後は `needs_continuation` も止める。範囲の check が `dispatcher.rs` を外すので、この unit では直していない（前の run は 1 行を直して範囲の check に落ちた）。「`pending` / `ready` / `needs_continuation`」に直す。→ unit hold-dispatch で直した（「## hold-dispatch」の「### 変更」）。

## unit hold-answer

付記の 1.・4.・5. の回答の側を実装した（表の 12）。試験は `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs` の
`needed_before_hold_question_answer` と `needed_before_hold_limit_answer`。

### 実装前 brief

1. 根本原因: dispatch gate の回答の直後（`dispatcher/work_units.rs`）は、`blocked(question|limit|continuation_cap|plan_issue)` の unit を
   `resume_after_answer` で `ready`・`needs_continuation` に戻し、他の unit の open の決定を見ずに書いていた。直後の dispatch がその unit を起こす。
2. 責務 owner: 待ちの規則と止めの行は `task_ops::decision::hold`（`held_rows`・`hold_row`）。回答の戻り先（D18）は `execution_scheduler::resume_after_answer`。
3. 既存の再利用先: `hold::held_rows`（昇格の止めと同じ規則・同じ kind の除外）、`hold::hold_row`、store の `work_unit_transition_with_events`（行と
   複数の event を 1 transaction）、解放の戻り先（hold-running の `release_rows`。止めの遷移の `from`）、試験の `decision_while_y_runs`・`assert_replay_is_clean`。
4. 選択肢: (a) 回答の遷移を残し、止めの遷移を同じ書き込みに積む（付記 4.。採用）。(b) 待ちのある unit を回答の対象から外し、`blocked(question 等)`
   のまま残す（回答と窓の戻しが events に残らず、決定に答えた後にもう一度質問に答える必要がある。不採用）。(c) 回答の遷移を書かずに直接
   `blocked(decision)` にする（D18 の窓が戻らず、`wu_continuations_since_answer` が数え直さない。不採用）。
5. 新しい状態・分岐・fallback・port: 状態・`blocked_reason`・event の種類は足していない。足した関数は `hold::after_answer`（回答の遷移と、待ちが
   あれば止めの遷移を組む。分岐は待ちの有無の 1 つ）。
6. 撤去対象: `work_units.rs` の回答の遷移の event の組み立て（`hold::after_answer` に移した）。
7. 不変条件: 他の unit の open の決定に指された unit は、質問等への回答の後に `ready`・`needs_continuation` として commit されない。回答の遷移
   （理由 `answer`）は残り、窓は 0 に戻る。決定に答えると unit は止めの遷移の `from`（`ready`・`needs_continuation`）に戻る。決定に指されていない
   unit の回答の再開は変わらない。`task_ops::derive::wu_continuations_since_answer`・`progress_checkpoints_since_answer` は変えていない。

### 変更

- `task_ops::decision::hold::after_answer`: 回答で戻した行を受け、回答の遷移（`blocked` → `ready`・`needs_continuation`、理由 `answer`）を組み、
  `held_rows`（昇格と同じ規則。integrate・task の unit は除く）が止めるなら `hold_row` の止めの遷移（`from` は戻した状態）を続けて積み、書く行と
  event の列を返す。module の doc の利用者の一覧に足した。
- `dispatcher/work_units.rs` の回答の直後: `resume_after_answer` の行を `hold::after_answer` に渡し、`work_unit_transition_with_events` で 1 回に
  書く（回答の遷移と止めの遷移が同じ transaction）。規則は dispatcher に写していない。ファイルは 2053 行 → 2051 行。
- 解放はコードを変えていない: hold-running の `release_rows` が止めの遷移の `from` で戻す（質問 → `ready`、上限 → `needs_continuation`）。

### 試験

- `_question_answer`（`_running_question` の続き）: x の決定 w（`needed_before: ["y"]`）が `running` の y を指し、y の run は質問で終わる。人が
  `task_ops::gate::answer`（`POST /tasks/{id}/answer` と同じ関数）で答えると、y の遷移は「`blocked` → `ready`（answer）」「`ready` → `blocked`（decision）」
  の 2 つだけで seq が連続する（同じ書き込み）。y の run は 1 本のまま。w に答えると y は `ready` に戻り、2 本目の run の前置きに決定の答え
  （「- w question w: manual entry（推奨と異なる）」）と質問の答え（`answers` の「use dataset A」）が入り、root は done。
- `_limit_answer`: `continuation_hard_limit` = 1。y の 1 本目が yield し、continuation の 2 本目を試験が止めている間に x が w を出す。2 本目の yield で
  y は `blocked(continuation_cap)`（付記 1. のとおり理由を保つ）。人が答えると y の遷移は「`blocked` → `needs_continuation`（answer）」
  「`needs_continuation` → `blocked`（decision）」で seq が連続し、`wu_continuations_since_answer` は 0。w に答えると y は `needs_continuation` に戻り、
  3 本目（continuation あり、前置きに w の答え）の終わりは `continue`（`continuation_cap` ではない）、4 本目で done。
- run を止める道具は `NthRunGate`（key の n 本目の run を `tokio::sync::Notify` が開くまで始めない）。実 LLM・sleep による待ち合わせ・壁時計の
  比較は使わない（tick の間の 20ms は既存の `run_until_quiet`・`tick_until` と同じ run の完了待ちの譲り）。両方の最後に `assert_replay_is_clean`。

### 直す前

試験だけの commit（件名「test: 質問の回答で戻る unit の needed_before の待ちの再現」）で実行した。

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_)'` → exit 100。11 tests run: 9 passed, 2 failed。
  - `_question_answer`: 失敗（「y waits for w」、y の run の数 2 ≠ 1）。質問の回答で y が `ready` に戻って走り、run の終わりに hold-running の止めで
    `blocked(decision)` になった（答えを入れずに 1 本走った）。
  - `_limit_answer`: 失敗（「no continuation before w」、y の run の数 3 ≠ 2）。上限の回答で y が `needs_continuation` に戻り、continuation が走った。
  - 既存の 9 本（hold-running の 5 本と 01M9BPT8T211 の 4 本）: 通過。

### 直した後

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_)'` → exit 0。11 tests run: 11 passed。
- `cargo nextest run -p task-dispatch -p task-ops -E 'test(/tree_decisions|run_settlement|cluster_job|decision|tree_|continuation_cap|resume_after_answer|work_units|tick_and_dispatch|work_unit_dependency_base/)'`
  → exit 0。343 tests run: 343 passed。決定に指されていない unit の回答の再開（受け入れ条件 3）は、決定の無い節点で答える既存の試験
  （`continuation_cap.rs` の WU の上限の回答、`work_units.rs`・`tick_and_dispatch.rs`・`work_unit_dependency_base.rs` の `Trigger::Answer` の試験、
  `execution_scheduler` の `resume_after_answer_*`）が通ることで確かめた。
- `bash scripts/dev/test-affected.sh` → exit 100。nextest 7250 tests run: 7249 passed、1 failed、33 skipped。失敗は `task-api::docs
  pages_are_searched_rendered_and_linked`（docs.rs:313、検索「zzz」の結果が空でない）で、待ちの規則と関係が無い。単独の
  `cargo nextest run -p task-api --test docs -E 'test(pages_are_searched_rendered_and_linked)'` → exit 0（1 passed）。web の tsc -b と vitest（108 files、
  777 tests passed）、`repo-health: verdict=pass`（worsened 0）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh` → exit 0（`verdict=pass`、new 0、worsened 0）。

### 他の unit への引き継ぎ

- closeout: `test-affected.sh` の負荷の下で `task-api::docs pages_are_searched_rendered_and_linked` が 1 回落ちた（単独では通る）。提出時の HEAD で
  取り直す。

## unit hold-child

付記の 5.・6. の kind task の unit を実装した（表の 7）。試験は `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs` の
`needed_before_hold_child_unit`・`needed_before_hold_replan_while_child_held`・`needed_before_hold_replan_drops_child_hold`。

### 実装前 brief

1. 根本原因: 子の終端の写し（`reconcile_tree_units` の `unit_mirror`）は、子が done になると決定を見ずに kind task の unit を `done` にし、
   子の branch を commit して `WorkUnitCommitted`・`head_commit` を書いた。依存の unit が昇格し、段の統合が子の branch を取り込む。
   replan（`task_ops::execution::plan_replan`）は `running` の kind task の unit だけを持ち越し、`blocked(decision)` の unit は `ready`・`pending`
   に戻して `child_task_id`・`head_commit`・`base_commit` を消す。答えの後に子が作り直される。
2. 責務 owner: 待ちの規則は `task_ops::decision::hold`（`is_held`＝`held_by_decisions`、`hold_row`）。子の写しは `reconcile_tree_units` と
   `task_ops::tree`（`unit_mirror`）。持ち越しは `task_ops::execution::plan_replan`。解放は `task_ops::decision::release_rows`（hold-running で
   kind task の unit の `from` が `running` なら `running` に戻すように直してあった）。
3. 既存の再利用先: `hold::is_held`（子の作成の止めと同じ入口）、`hold::hold_row`、`release_rows` の戻り先、replay の `child_alive`
   （持ち越しの遷移の後の行が `running` なら子を保つ）、試験の `NthRunGate`・`parallel_tree`・`transitions_after`・`assert_replay_is_clean`、
   `tree_branches.rs` の `WorkUnitCommitted` の確かめ方。
4. 選択肢: 付記 6. の B と I（子は止めない、子の done の時点で止める、写しの owner は `reconcile_tree_units` の 1 か所、止めている間の
   replan は `running` で持ち越す）。解放の側で done を写す案（選択肢 G）は採らない。
5. 新しい状態・分岐・fallback・port: 状態・`blocked_reason`・event の種類は足していない。足した分岐は子の写しの「done で待ちがあれば
   止める」と、持ち越しの条件の `blocked(decision)`。足した関数は `task_ops::tree::mirror_row`（子の終端を写す行と遷移。dispatcher から移した）と
   `task_ops::execution::carries_child`（持ち越しの条件）。
6. 撤去対象: `reconcile_tree_units` の中の写しの行と遷移の組み立て（`mirror_row` に移した）、`plan_replan` の中の持ち越しの条件の式と
   その注釈（`carries_child` に移した）。
7. 不変条件: 他の unit の open の決定に指された kind task の unit は、子の done の後に `done` として commit されず、`WorkUnitCommitted` も
   書かれない。子は止めない。解放は `running` に戻し、次の照合が同じ子の done を commit 付きで写す。止めている間の replan は子の結び付きを
   保ち、子を作り直さない。子の failed・cancelled の写しと、子が failed の unit を replan が作り直す挙動は変えない。replay は DB と一致する。

### 変更

- `reconcile_tree_units`（`dispatcher/tree_units.rs`）: 子の終端が done で、`hold::is_held` が真なら `hold::hold_row` の行と遷移
  （`running` → `blocked(decision)`、理由 `decision`）を書く。`child_task_id` は行に残り、`commit_child_branch` は呼ばない（commit の条件を
  書く行の状態が `done` のときに変えた）。待ちが無ければ `task_ops::tree::mirror_row` の行と遷移を書く（従来と同じ値）。子の failed・
  cancelled の写しと基盤の失敗の作り直しは変えていない。関数は 260 行 → 257 行（`size.responsibility-growth` の `fn_lines` 200 を超える既存の
  関数なので伸ばさない）。
- `task_ops::tree::mirror_row`: 写しの行と遷移の組み立て（lease を外し、理由を消す）。`task_ops::decision` が `task_ops::tree` を既に読むので、
  `tree` から `decision` を呼ばない形にした（module の循環を足さない）。
- `task_ops::execution::carries_child` と `plan_replan`: 持ち越しの条件を「kind task で `child_task_id` があり、`running`、または
  `blocked(decision)`」に広げた。持ち越しの遷移の行き先は `running`（`child_task_id`・`head_commit`・`base_commit` を保つ）。`replay.rs` は
  変えていない（遷移を版の event の前に当て、`running` の行の子を保つ）。`plan_replan` は 549 行 → 545 行。
- `release_rows` はこの unit では変えていない（hold-running の変更で kind task の unit の `from` が `running` なら `running` に戻す）。
- doc: `hold` の module の利用者の一覧と `is_held`、`reconcile_tree_units` の 1. に子の done の止めを足した。

### 試験

- `needed_before_hold_child_unit`: 段 s1 に leaf x・kind task の unit t（並列）と t に依存する leaf z。`NthRunGate` が x の 1 本目と t の子の 1 本目を止め、
  t の子が `running` になってから x を開き、x の決定 w（`needed_before: ["t"]`）を記録してから子を開く。子は done で終わり（止められない）、
  t は `blocked(decision)` で `child_task_id` を保ち、`head_commit` は無く、`done` への遷移と `WorkUnitCommitted` が無く、z は `pending` で
  run が無く、root は done でない。w に答えると t の遷移は「`blocked` → `running`（decision_answered）」の 1 つで、次の照合で
  「`running` → `done`（child_done）」。`WorkUnitCommitted` は 1 つで、branch `celeris/<子>`・commit はその branch の HEAD・基点は子の
  `tree.base_commit`、t の `head_commit`・`base_commit` が同じ値。「Child t」は 1 つ、z は 1 本走って done、root は done。
- `needed_before_hold_replan_while_child_held`: `needed_before_hold_child_unit` の止めの後に、人が w を残したまま replan（leaf q を足す。`task_ops::execution::replan`、origin
  human）。直後の t の `child_task_id`・`head_commit`・`base_commit` は replan の前と同じで、replay も一致する。落ち着いた後の t の遷移は
  「`blocked` → `running`（replan v2）」「`running` → `blocked`（decision）」で、子は同じ 1 つ、q は done。w に答えると同じ子の done が
  `WorkUnitCommitted` 付きで写る。
- `needed_before_hold_replan_drops_child_hold`: x の決定は無し。t の子が `running` の間に人の replan が計画の決定 w（`needed_before: ["t"]`、origin human）を
  足し、子の done の時点で t は止まる。次の人の replan が w を計画から消す（w は `withdrawn`）。直後の t の結び付きは保たれ、replay も
  一致し、次の照合で同じ子の done が `WorkUnitCommitted` 付きで写る。
- 3 本とも最後に `assert_replay_is_clean`。実 LLM・sleep による待ち合わせ・壁時計の比較は使わない（tick の間の 20ms は既存の
  `run_until_quiet`・`tick_until` と同じ run の完了待ちの譲り）。`NthRunGate` は子 task の run も題名の `Child ` の後の key で止めるようにした
  （既存の試験が止める key は WU の key だけで、挙動は変わらない）。

### 直す前

試験だけの commit（件名「test: 子 task の unit の needed_before の待ちの再現」）で実行した。

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_)'` → exit 100。14 tests run: 11 passed, 3 failed。
  - `needed_before_hold_child_unit`・`needed_before_hold_replan_while_child_held`・`needed_before_hold_replan_drops_child_hold`: 3 本とも needed_before_hold.rs:1171（`assert_child_held` の
    `blocked_by_decision(t)`）で失敗。t は `status: Done`、`head_commit`・`base_commit` は試験の一時 repo の子の branch の
    HEAD と基点の値で、子の done が決定を見ずに写った。
  - 既存の 11 本（hold-running の 5 本、hold-answer の 2 本、01M9BPT8T211 の 4 本）: 通過。
- 写しの止め（`reconcile_tree_units`）だけを入れ、`plan_replan` を直す前の状態で同じ command → exit 100。14 tests run: 12 passed, 2 failed。
  - `needed_before_hold_child_unit`: 通過。
  - `needed_before_hold_replan_while_child_held`: needed_before_hold.rs:1305 で失敗（「the replan keeps the child」、`left: (None, None, None)`、
    `right: (Some("01M9D1RPJCSNDDDWP7KB7WXXW9"), None, None)`）。replan が t を戻して `child_task_id` を消した。
  - `needed_before_hold_replan_drops_child_hold`: needed_before_hold.rs:1369 で同じく失敗（`left: (None, None, None)`、`right: (Some("01M9D1RPMZPT718NPR0RHJ03GP"), None, None)`）。

### 直した後

提出時の HEAD で実行した。

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_)'` → exit 0。14 tests run: 14 passed。
- unit の check（計画の同じ command）: `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_) | test(tree)'` → exit 0
  （154 tests run: 154 passed）。`cargo nextest run -p task-ops -E 'test(tree) | test(decision) | test(replan) | test(replay)'` → exit 0
  （70 tests run: 70 passed）。進捗の試験名の grep と範囲の check（`sh "$CELERIS_WU_SCOPE_PATHS"` の path が範囲の正規表現に入る）→ exit 0。
- `cargo nextest run -p task-dispatch -p task-ops -E 'test(/tree|decision|replan|unit_mirror|child|replay|stage_reopen/)'` → exit 0。413 tests run:
  413 passed。既存の `tree`（`unit_mirrors_child_status` ほか）・`tree_branches`（子の done の commit）・`tree_replan`（子が failed の unit を
  作り直す）・`tree_child_slots`・`tree_decisions`・`stage_reopen`・replay の試験を含む（受け入れ条件 2・3）。
- `bash scripts/dev/test-affected.sh` → exit 0。nextest 7253 tests run: 7253 passed、33 skipped。web の tsc -b と vitest（108 files、777 tests
  passed）、`repo-health: verdict=pass`（new 0、worsened 0）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（`verdict=pass`、new 0、worsened 0）。

### 他の unit への引き継ぎ

- hold-replan: 付記 9. は止めている間の replan の止め（`running` → `blocked(decision)`）を版の event と同じ transaction に積む。今は持ち越した
  kind task の unit を次の照合が止める（`plan_hold_writes` は kind task の unit を見ない）。`needed_before_hold_replan_while_child_held` は replan の後の t の遷移の
  形（「replan v2」で `running`、続いて decision で `blocked`）と結び付きだけを確かめるので、止めを replan の transaction に移しても同じ形で通る。
  持ち越しの条件は `task_ops::execution::carries_child` の 1 か所。
- closeout: 表の 7 は直した。子が `done` でも答えまで親の段は進まない（付記 6. の代償）。

## unit hold-promote

付記の 8. を実装した（表の 4・5）。試験は `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs` の
`needed_before_hold_tree_adopt`・`needed_before_hold_settle_external`・`needed_before_hold_plan_adoption_withdrawn`。

### 実装前 brief

1. 根本原因: 後からの採用（`tree_adopt::prepare_adopt`）は `release_dependents` で依存の unit を決定を見ずに `pending` → `ready` にし、
   採用と同じ書き込みで記録した。`external_deps::settle_external` も `child:`・`task:` の依存が満たされた unit を決定を見ずに `ready` に
   した。どちらも dispatch の前の止め直し（`hold::ready_holds`）が起こす前に止めるが、待ちのある unit が `ready` として記録される。
2. 責務 owner: 待ちの規則は `task_ops::decision::hold`（`held_rows`・昇格に当てる `hold_promotions`）。昇格の行を組むのは
   `tree_adopt`（採用）と `external_deps::settle_external`。
3. 既存の再利用先: `hold::hold_promotions`（dispatch gate・`finish_phase_integration` の昇格と同じ入口）、`hold::promotions` の中の
   `newly_ready` の昇格の組み立て、初回の採用の止め `tree_plan::plan_hold_writes`、試験の `decision_spec`・`answer`・
   `blocked_by_decision`・`assert_replay_is_clean`、`unit_task_deps.rs` の fixture。
4. 選択肢: (A) `release_dependents` に決定を読ませる — 初回の採用で、同じ採用で取り下げる決定に指された unit まで止まる（付記 8.）ので
   不採用。(B) `prepare_adopt` で `hold::promotions` をそのまま呼ぶ — `ready_holds` で採用と関係の無い `ready` の行まで採用の書き込みに
   入るので不採用。(C) 採用: 決定を読まない昇格の組み立てを `hold::dependency_promotions` の 1 か所にし（`promotions` と `tree_adopt` の
   2 か所の同じ組み立てを 1 つにする）、`prepare_adopt` と `settle_external` はその行（`settle_external` は理由 `child_done`・
   `task_dependency_met` の行）を `hold::hold_promotions` に通してから書く。初回の採用は通さない。
5. 新しい状態・分岐・fallback・port: 無し。`hold_promotions` を `pub` にし、`dependency_promotions` を足した（どちらも既存の
   関数の切り出しで、新しい規則は無い）。
6. 撤去対象: `tree_adopt::release_dependents`（`dependency_promotions` に置き換え）、`unit_task_deps::settle_external`（`external_deps` に移した）、`unit_task_deps` の `transition`（書き込みを
   呼び出し側に移し、event の組み立て `transition_event` だけ残す）、`hold::ready_holds` の doc の「規則を当てていない昇格
   （`tree_adopt`・`unit_task_deps::settle_external`）」。
7. 不変条件: 後からの採用と `settle_external` の昇格で、open の決定に指された unit は書き込みの直後に `blocked(decision)`（遷移は
   `pending` → `blocked`、理由 `decision`）で、`ready` の遷移は記録されない。答えると戻る。初回の人の採用で、同じ採用で取り下げる
   決定だけに指された unit は止まらず `ready` になる。待ちの無い unit の昇格（行・理由・event）は変わらない。replay は DB と一致する。

### 変更

- `task_ops::decision::hold`: `dependency_promotions`（`newly_ready` の `pending` → `ready{dependency_ready}` の行と遷移。決定を読まない）を
  `promotions` から切り出した。`hold_promotions` を `pub` にし、doc に使う経路と初回の採用が通さない理由を書いた。`ready_holds` の doc
  から「規則を当てていない昇格（`tree_adopt`・`unit_task_deps::settle_external`）」を消した。
- `tree_adopt::prepare_adopt`: 結んだ行の上の `dependency_promotions` を `hold::hold_promotions` に通し、昇格・止めの行と遷移を採用の
  `updated`・`events` に入れる（`tree_adopt_apply(_tx)` の 1 回の書き込み）。
- `tree_adopt::apply_plan_adoptions`: `release_dependents` を `dependency_promotions` に替えた（決定を読まない。止めは同じ採用の
  `plan_hold_writes`）。`release_dependents` は消した。
- `settle_external`（と `ExternalSettle`）を `unit_task_deps` から新しい module `task_ops::external_deps` に移し、dispatcher の
  `resolve_child_dependencies`（`dispatcher/work_units.rs`）の呼び出しの path を替えた（行数は変わらない）。理由は下の「範囲の外の変更」。
  `docs/architecture-map.md` の `task:` 依存の行、ADR 2026-11-11-unit-task-dependencies の D2、ADR-0079 付記（2026-12-09）8. に移した先を書いた。
- `external_deps::settle_external`: 昇格の行（理由 `child_done`・`task_dependency_met`）を集めて `hold::hold_promotions` に通し、1 行ずつ
  `work_unit_transition` で書く。`dependency_failed` の止めは変えていない。
- 試験の fixture（`unit_task_deps.rs`）: `git`・`fixture`・`Fixture` の一部の欄を `pub(super)` にし、依存先と計画を持つ task を
  `create_task`（`Created` の event 付き）で作るようにした（task の replay が「`Created` が無い」で落ちないため。既存の試験の期待は
  変えていない）。

### 試験

- `needed_before_hold_tree_adopt`: 人の計画（段 s1 に kind task の unit p1〈`adopt: <target>`〉と p1 に依存する leaf y）を、target が
  `ready` の間に採用する（p1 は結ばれない）。決定を出した時点の止めを通さずに決定 w（`needed_before: ["y"]`、origin human）を記録し、
  y が `pending` であることを確かめる。target を done にして `task_ops::tree_adopt::adopt`（`POST /tasks/{id}/tree/adopt` と同じ
  `prepare_adopt`）で p1 に結ぶ。dispatcher は回さず、書き込みの直後に y は `blocked(decision)`、y の最後の遷移は `Blocked:decision` で
  `Ready` の遷移は無い。w に答えると `resumed` は `["y"]` で y は `ready`。最後に `assert_replay_is_clean`。
- `needed_before_hold_settle_external`: `unit_task_deps.rs` の fixture（依存先が done で branch を既定 branch に取り込む）で y が
  `task:` の依存を持つ。w を同じく記録し、`task_ops::external_deps::settle_external` を直接呼ぶ。書き込みの直後に y は
  `blocked(decision)` で `Ready` の遷移は無い。w に答えた後の `settle_external` が y を `ready`（`task_dependency_met`）にする。fixture は
  v2 の計画が `task:` の key を受けないので y の行に依存を直接書く。replay はその行の `depends_on`・`spec_json` だけが計画と違うので、
  fixture の直後の work unit の不一致を基準にし、試験の書き込みが新しい不一致を足さないことと、task・計画・決定の replay が空である
  ことを確かめる（`assert_replay_is_clean_but`）。
- `needed_before_hold_plan_adoption_withdrawn`（回帰）: 採用の前に root に決定 w（y を指す、origin human）を記録し、target が done の
  計画を人が初めて採用する。w は計画に無いので同じ採用で `withdrawn` になり、y は止まらず `ready`（遷移は `Ready:dependency_ready`
  だけ）、p1 は `done`。最後に `assert_replay_is_clean`。
- 既存の試験では検出できない理由: 既存の採用の試験（`tree_branches.rs`）・`task:` 依存の試験（`unit_task_deps.rs`）は決定の無い節点の
  昇格しか作らない。`_dependency_ready` は dispatch gate の昇格（`hold::promotions`）しか通らない。dispatch を見る試験では、dispatch の
  前の止め直しが `ready` の y を止めるので、`ready` が記録されたことを検出できない。3 本とも実 LLM・sleep・壁時計を使わない
  （dispatcher を回さず関数を直接呼ぶ）。

### 直す前

試験だけの commit（件名「test: 後からの採用と settle_external の昇格の needed_before の待ちの再現」）で実行した。

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_tree_adopt) | test(needed_before_hold_settle_external) | test(needed_before_hold_plan_adoption_withdrawn)'`
  → exit 100。3 tests run: 1 passed, 2 failed。
  - `needed_before_hold_tree_adopt`: needed_before_hold.rs:1522（`blocked_by_decision(&units, "y")`）で失敗。y は `status: Ready`、
    `blocked_reason: None`（`release_dependents` が決定を見ずに上げた）。
  - `needed_before_hold_settle_external`: needed_before_hold.rs:1567 で失敗。y は `status: Ready`、`depends_on: ["task:<依存先>"]`。
  - `needed_before_hold_plan_adoption_withdrawn`（回帰）: 通過。
- 次の commit（件名「test: settle_external の再現の replay を fixture の基準と比べ、fixture の task を Created 付きで作る」）の試験を、
  `crates/task-ops` の 3 file だけ試験だけの commit の内容に戻して同じ command → exit 100。3 tests run: 1 passed, 2 failed（`_tree_adopt` は
  1522 行、`_settle_external` は 1571 行の同じ assert）。試験の直しは最後の replay の検査だけで、失敗の箇所は変わらない。

### 直した後

- 同じ command（件名「hold-promote: 後からの採用と settle_external の昇格を hold::hold_promotions に通し、初回の採用は plan_hold_writes に任せる」の後）
  → 3 本とも通過。
- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_) | test(/unit_task_dep|task_dependency|plan_validation/)'` → exit 0。
  24 tests run: 24 passed（`needed_before_hold_` の 17 本と、`unit_task_deps.rs` の `task:` 依存・計画の検証の 7 本）。

### 受け入れ条件（unit）との対応

- 0: 上の「直す前」「直した後」。
- 1: `prepare_adopt` の昇格は `hold::hold_promotions` を通る。`settle_external` の `ready` への遷移は `hold::hold_promotions` を通った行だけを
  書く。`grep -n "WorkUnitStatus::Ready" crates/task-ops/src/tree_adopt.rs crates/task-ops/src/external_deps.rs` に残る `Ready` は、
  `settle_external` の昇格の行（`hold_promotions` に通す前）と採用の条件（`Pending | Ready` の unit だけを結ぶ）だけ。
- 2: `apply_plan_adoptions` は `hold::dependency_promotions`（決定を読まない）だけを使い、止めは `adopt_human_plan` の中で続けて呼ぶ
  `tree_plan::plan_hold_writes` が積む（`_plan_adoption_withdrawn`）。
- 3: `dependency_promotions` は `promotions` の昇格と `release_dependents` の昇格と同じ行・event（`updated_at` = 採用の時刻、理由
  `dependency_ready`）。`settle_external` の待ちの無い昇格は従来の理由（`child_done`・`task_dependency_met`）のまま。既存の
  `unit_task_deps.rs`・`tree_branches.rs` の採用・`_dependency_ready` の試験が通る（下の検査）。

### 検査（unit の HEAD で実行）

- `bash scripts/dev/test-affected.sh` → exit 0。nextest 7256 tests run: 7256 passed、33 skipped。`repo-health: verdict=pass`（new 0、worsened 0）。
  module を分ける前の 1 回目は exit 1（`deps.cycle` の worsened 1: `unit_task_deps -> decision` が既存の循環に入った）。
- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0（module を分けた後に実行）。

### settle_external の移動と範囲（計画 v4 で範囲を広げた）

`settle_external` に決定の待ちを当てるため、関数を `unit_task_deps` から新しい module `task_ops::external_deps` に移した。理由:

- `settle_external` を `unit_task_deps` に残して `decision::hold::hold_promotions` を呼ぶと、`unit_task_deps` が `decision`・`tree` の
  循環（`comment`・`daemon`・`decision`・`gate`・`phase_gate`・`plan_gate`・`stagnation`・`tree`・`view`）に入る。`tree.rs:773`
  （`resolve_pending_units`）に辺 `tree -> unit_task_deps` があり、repo health の単位は論理 module の第 1 要素なので `decision::hold`
  も `decision` に数える。最初の実装で `bash scripts/dev/test-affected.sh` の repo health が `deps.cycle` の worsened 1 で exit 1 になった。
- 規則を `unit_task_deps` に写すのは二重実装（規約 2）。`tree_adopt` を経由しても `tree_adopt -> decision` があるので同じ循環に入る。
  `decision/` の下に置くと、子 task・`task:` の依存の解決を決定の module に置くことになり owner が合わない。
- `external_deps` は `unit_task_deps`（読み取り）と `decision::hold` に依存し、循環の module からは読まれない（呼ぶのは dispatcher の
  `resolve_child_dependencies` と試験だけ）ので、循環の外から一方向の辺になる。

計画 v3 の範囲（`crates/task-ops/src/(tree_adopt|unit_task_deps|decision)`・`dispatcher/tests/`・この進捗・ADR-0079）では、この移動に
要る 5 path（`crates/task-ops/src/external_deps.rs`・`crates/task-ops/src/lib.rs`・`crates/task-dispatch/src/dispatcher/work_units.rs`・
`docs/architecture-map.md`・`agent-docs/adr/2026-11-11-unit-task-dependencies.md`）が範囲の外で、範囲の check が exit 1 になった。
1 回目の再試行の run は範囲の中で直す道が無いことを確かめて `plan_issue` を返し、計画 v4 がこの 5 path を範囲に足した。実装は
作り直していない（件名「hold-promote: 後からの採用と settle_external の昇格を hold::hold_promotions に通し、初回の採用は
plan_hold_writes に任せる」と「hold-promote: settle_external を task_ops::external_deps に移し、unit_task_deps と decision の循環に辺を
足さない」の commit のまま）。`dispatcher/work_units.rs` の差分は呼び出しの path の 1 行と doc の 1 行（`git diff --numstat` で 2 行
追加・2 行削除）で、dispatcher の行数は増えていない。

### unit の check（提出時の HEAD で実行）

計画 v4 で範囲を広げた後の run で、件名「hold-promote: 進捗の範囲の節を計画 v4 の範囲の広げ方と external_deps への移動の理由に
書き直す」の commit の HEAD で実行した（この後の commit はこの節の記録だけ）。

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_) | test(unit_task_deps) | test(tree_decisions) | test(tree_adopt)'`
  → exit 0。54 tests run: 54 passed、2022 skipped。
- `cargo nextest run -p task-ops && cargo nextest run -p task-api -E 'test(adopt)'` → exit 0。task-ops 676 tests run: 676 passed
  （1 skipped）、task-api 9 tests run: 9 passed。
- `cargo fmt --all -- --check && cargo clippy --workspace -- -D warnings` → exit 0。
- 進捗の試験名の grep（`needed_before_hold_tree_adopt`・`_settle_external`・`_plan_adoption_withdrawn`）→ 3 本とも見つかる。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0。`verdict=pass`、new 0、worsened 0。
- `bash scripts/dev/test-affected.sh` → exit 0。対象 crate は celeris・celeris-campaign・celeris-mcp・celerisctl・llm-proxy・task-api・
  task-dispatch・task-ops・task-worker。nextest 7256 tests run: 7256 passed、33 skipped。web の tsc -b と unit 試験（vitest 108 file・
  777 tests passed）、script bundle の SKIP 0 件。`repo-health: verdict=pass`（new 0、worsened 0）。
- 範囲: `git diff --name-only "$CELERIS_WU_BASE"` の 12 path は計画 v4 の範囲（`tree_adopt`・`unit_task_deps`・`external_deps`・
  `decision`・`lib.rs`、`dispatcher/work_units.rs` と `dispatcher/tests/`、`docs/architecture-map.md`、この進捗、ADR-0079、
  ADR 2026-11-11-unit-task-dependencies）に収まる。`git diff --numstat "$CELERIS_WU_BASE" -- crates/task-dispatch/src/dispatcher/work_units.rs`
  → `2 2`（呼び出しの path と doc の各 1 行）。`grep -n settle_external crates/task-ops/src/unit_task_deps.rs` → 該当なし（exit 1）。

## unit hold-replan

付記の 9. を replan のすべての origin（planner・人の `PUT`・CoS の `PUT`・celerisctl）に当てた（表の 3 と 16 の replan の部分）。初回の planner の
採用（`apply_tree_plan_holds` の撤去）は unit hold-planner の範囲で、この unit では触っていない（`tree_units.rs` は doc と引数の 1 行だけ）。

### 実装前 brief

1. 根本原因: `execution::plan_replan` は決め直した行の `ready` を版の event の前に書き、unit の止めは積まなかった（計画の決定の要求・取り下げだけを
   `tree_plan::replan_decision_events` が版の前に積んだ）。store の `execution_plan_replan(_tx)` は版の event の後に event を積めず、planner の
   replan は `apply_tree_plan_holds` が別の transaction で止めた。症状は replan の commit の時点で待ちのある unit が `ready` と記録されること。
2. 責務 owner: 止めの組み立ては `task_ops::tree_plan::plan_hold_writes`、版の書き込みは `SqliteStore::execution_plan_replan(_tx)`、
   版の組み立ては `task_ops::execution::plan_replan`。
3. 既存の再利用先: `plan_hold_writes`（初回の採用と同じ関数）、`execution_plan_adopt_tree` の `after_events` の形、試験の `assert_replay_is_clean`。
4. 選択肢: (i) dispatch の前の止め直しに任せる（今のまま。commit の時点の `ready` が残るので不採用）。(ii) replan の後に別の transaction で止める
   （planner の今の形。途中で落ちると止めが残らないので不採用）。(iii) 採用: 決め直した行を `plan_hold_writes` に渡し、返る event を版の event の後に
   同じ transaction で積む。
5. 新しい状態・分岐・fallback・port: 無し。store の 2 関数と `replan`・`plan_replan` に引数を 1 つずつ足した（crate 内の API。wire・HTTP・CLI の欄は無し）。
6. 撤去対象: `tree_plan::replan_decision_events`、planner の replan の後の `apply_tree_plan_holds` の呼び出し、`execution_plans` の INSERT の重複 3 か所
   （`insert_execution_plan_tx` の 1 か所にした）。
7. 不変条件: replan の commit の時点で待ちのある unit は `blocked(decision)` で `ready` の遷移が無く、止めの遷移は版の event の後。replay は同じ行を作る。
   `leaf_too_large`・`limit` の決定は別の決定で止まった unit も名指しする。試験は次の節。

### 変更

- `SqliteStore::execution_plan_replan`・`_tx`（`crates/task-core/src/store/execution/repair.rs`）: 版の event の後に積む `after_events` を受け取る。
  `execution_plans` の INSERT は `insert_execution_plan_tx`（`plans.rs`）の 1 か所に寄せた。
- `task_ops::tree_plan::replan_holds`: 決め直した後の節点の行（`plan_replan` の `projected_units`）を `plan_hold_writes` に渡す（`leaf_too_large` →
  `limit` → 決定 の順。`outcome` の無い人・CoS・celerisctl は前の 2 つを空で通す）。返る行で同じ id の行を置き換え、止める行に先に積んだ
  「replan vN」の遷移は行き先を `pending` にする（`pending` からの遷移は no-op なので落とす）。止めの遷移の `from` もそれに合わせる。
  返る event（止めの遷移・決定の要求・取り下げ）は `ReplanWrite.after_events` に入る。`replan_decision_events` は消した。
- `execution::replan`・`plan_replan` に `Option<TreePlanOutcome>` を足した。planner の `adopt_prepared`（`health_review/plan_adoption.rs`）は replan に
  `TreePlanOutcome` を渡し、replan の後に `apply_tree_plan_holds` を呼ばない（初回の採用だけが呼ぶ。撤去は hold-planner）。
- task-api の `put_execution_plan`（人）と `put_plan_audited`（CoS）・celerisctl は `None` を渡す。`put_plan_audited` は `after_events` を
  `execution_plan_replan_tx` に渡し、監査の行・版の event・止めの遷移を同じ transaction で書く。
- `decision::hold::ready_holds` の doc を、止め直しが残る理由（同じ transaction で規則を当てられない書き込み。付記 10.）に直した。
- replay（`task_ops::replay`）は変えていない。「replan vN」の遷移が `pending` でも kind task の unit の子の結び付きを外す（`_replan_failed_child_limit`）。
- hold-child の持ち越し（止めた kind task の unit を `running` で持ち越す）は `_replan_while_child_held`・`_replan_drops_child_hold` で通る。

### 試験

`crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs`（どれも最後に `assert_replay_is_clean`）:

- `needed_before_hold_replan_same_tx`: x の決定が `needed_before: ["y"]` で open のまま人の replan（`task_ops::execution::replan`、origin human）が y を
  持ち越す → dispatch の前の y が `blocked(decision)`、`ready` の遷移が無く、止めの遷移は版の event の後。
- `needed_before_hold_planner_replan_same_tx`: 同じことを planner の replan（`adopt_prepared`）で。
- `needed_before_hold_replan_gate_combo`（回帰）: worker の決定 w が `needed_before: ["stage:s2"]` で open のとき planner の replan が s2 に
  `leaf_too_large` の leaf と上限を超える unit を置く → commit の直後どちらも `blocked(decision)` で gate の決定に名指しされ、w に答えても止まった
  まま、gate の決定に答えると戻る。
- `needed_before_hold_replan_withdrawn_decision`（回帰）: 計画から消えた決定だけに指された y は止まらない。
- `needed_before_hold_replan_failed_child_limit`: planner の replan が子の failed の kind task の unit t を持ち越して上限（`ChildTasks`）で止める →
  行に `child_task_id`・`head_commit` が無く、`ready` の遷移が無く、replay が一致する。
- `needed_before_hold_after_human_replan`（既存、期待を直した）: 以前は「replan v2 → `ready`」の後に dispatch の前の止め直し（`ready_holds`）が
  `decision` で止める形を確かめていた。付記 9. で止めは replan の transaction の中に移ったので、y の最後の 2 つの遷移は「`Pending:replan v2`」→
  「`Blocked:decision`」で、replan の後に y の遷移が無いことを確かめる形に直した（同じ不具合〈replan の後の `ready`〉を検出する）。

`crates/task-api/tests/cos_delivery_suite_a/cos_ops_mutations.rs` の `needed_before_hold_cos_put`: CoS の `put_plan_audited`（`execution.put_plan`）の後、y が
`blocked(decision)` で、y の遷移は「`pending:replan v2`」→「`blocked:decision`」だけ。版の event < 止めの遷移 < 監査の `cos_operation`（`applied`）
の順に積まれる（監査の transaction の中で書く）。

### 直す前

件名「test: replan の needed_before の待ちの再現」の commit の `crates/` を作業ツリーに戻して（`git checkout <その commit> -- crates/`）実行し、
後で `git checkout HEAD -- crates/` で戻した。

- `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(needed_before_hold_replan) | test(needed_before_hold_planner_replan) | test(needed_before_hold_after_human_replan)'`
  → exit 100。8 tests run: 5 passed、3 failed。
  - `_replan_same_tx`: y が `status: Ready`（`assert_held_by_the_replan` の `blocked_by_decision`）。
  - `_planner_replan_same_tx`: `y was recorded ready: [(5, "Ready:replan v2"), (8, "Blocked:decision")]`。
  - `_replan_failed_child_limit`: `t was recorded ready: [(18, "Ready:replan v2"), (22, "Blocked:decision")]`。
  - 通った 5 本: `_replan_gate_combo`・`_replan_withdrawn_decision`（回帰）、`_after_human_replan`（直す前の期待のまま）、`_replan_while_child_held`・
    `_replan_drops_child_hold`。
- `cargo nextest run -p task-api --no-fail-fast -E 'test(needed_before_hold_cos_put)'` → exit 100。1 failed。
  `y is held by the CoS replan itself`、left `(Ready, None)`、right `(Blocked, Some(Decision))`。

### 直した後

提出時の HEAD で実行した。

- 同じ task-dispatch の command → exit 0。8 tests run: 8 passed（`_replan_same_tx`・`_planner_replan_same_tx`・`_replan_withdrawn_decision`・
  `_replan_gate_combo`・`_replan_failed_child_limit`・`_replan_drops_child_hold`・`_after_human_replan`・`_replan_while_child_held`）。
- 同じ task-api の command → exit 0。1 passed。
- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold)'` → exit 0。24 passed。
- `cargo nextest run -p task-ops -p task-core -E 'test(replan) | test(replay) | test(execution_plan)'` → exit 0。151 passed。

### 受け入れ条件（unit）との対応

- 0: 上の「直す前」「直した後」。
- 1: `_replan_failed_child_limit`（直す前は `Ready:replan v2` の遷移で落ち、直した後は通る。`assert_replay_is_clean` が一致を確かめる）。
- 2: `replan_holds` が `plan_hold_writes` だけで止めの行と決定を組み、`replan` を呼ぶ経路（人・CoS・celerisctl・planner）はすべて `plan_replan` を通る
  （`_replan_same_tx`・`_planner_replan_same_tx`・`_cos_put`）。`replan_decision_events` は消した。
- 3: `_replan_gate_combo`（w に答えても戻らず、gate の決定に答えると戻る）。
- 4: 範囲の確認は「検査」の節。

### 検査（提出時の HEAD で実行）

- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0（1 回目は `repair.rs` の needless_borrow で exit 101。
  件名「hold-replan: execution_plans の INSERT の呼び出しの借用を clippy に合わせる」の commit で直した）。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の 20 path（と、この進捗）に `docs/api/v1/`・`docs/protocol/`・`web/` は無い。
- `bash scripts/dev/test-affected.sh` → exit 0。1 回目は repo-health の `size.responsibility-growth`（`SqliteStore` の method の数が base より
  1 増えた。`insert_execution_plan_tx` を method にしたため）で exit 1。件名「hold-replan: execution_plans の INSERT を SqliteStore の method でなく
  store の関数にする（method の数を増やさない）」の commit で store の module の関数にして、2 回目は `repo-health: verdict=pass`（new 0、worsened 0、
  `deps.cycle` pass）。nextest 9046 tests run: 9046 passed、35 skipped。web の tsc -b と unit 試験（vitest 108 file・777 tests passed）、
  script bundle の SKIP 0 件。

## unit hold-planner

付記の 9. を初回の planner の採用に当て、採用と別の transaction の止め（表の 16、`Dispatcher::apply_tree_plan_holds`）を消した。

### 実装前 brief

1. 根本原因: 初回の planner の採用（`adopt_prepared` → `adopt_plan_with_children`）は計画・unit の行・版の event を書いた後、
   `apply_tree_plan_holds` が採用の後の行を store から読んで `plan_hold_writes` を当て、2 回目の書き込み（`work_units_apply`）で止めた。
   失敗は警告だけ。症状は、採用の commit から止めの commit までの間、計画の決定に指された unit・`leaf_too_large` の unit・上限を超える unit が
   `ready` として記録されること（落ちれば止めが残らない）。
2. 責務 owner: 止めの組み立ては `task_ops::tree_plan::plan_hold_writes`、版の書き込みは `SqliteStore::execution_plan_adopt_tree_tx`、
   子 task の委譲の書き込みは `SqliteStore::delegate_plan_children_tx`、版の組み立てと 1 transaction への束ねは
   `task_ops::execution::adopt_plan_with_children`。
3. 既存の再利用先: `plan_hold_writes`、人の初回の採用（`prepare_human_plan_adoption`）の「書く前の行に止めを当てて版の後に積む」形、
   store の `execution_plan_adopt_tree_tx`（版の event の後に `after_events` を積む）、試験の `assert_replay_is_clean` と `SqliteStore::lock_counts`。
4. 選択肢: (i) 今のまま別の transaction（commit の間の `ready` が残るので不採用）。(ii) planner の採用を `execution_plan_adopt_tree` に変え、子 task は
   別の書き込みで作る（子の委譲が採用と別の transaction になるので不採用）。(iii) `execution_plan_adopt_delegating` に `after_events` を足し、
   中で `execution_plan_adopt_tree_tx` を呼ぶ（1 回目の run で採ったが、store の module の本体の行が base より 10 行増え、repo health の
   `size.responsibility-growth` が fail になった）。(iv) 採用: `adopt_plan_with_children` が `store.write_tx` の中で
   `execution_plan_adopt_tree_tx`（`adoptions` は空）→ `delegate_plan_children_tx` を呼び、版の event → 止め → 子 task → `Delegated` を
   1 transaction で書く。`execution_plan_adopt_delegating` は消した（task-api の CoS の採用が `execution_plan_adopt_tree_tx` を自分の transaction で
   束ねるのと同じ形。`write_tx` は「他の crate の操作が `*_tx` の書き込みを束ねる」ための入口）。
5. 新しい状態・分岐・fallback・port: 無し。`adopt_plan_with_children` に `Option<TreePlanOutcome>` を足し、store の
   `execution_plan_adopt_delegating` を tx の関数 `delegate_plan_children_tx` に置き換えた（crate 内の API。wire・HTTP・CLI の欄は無し。
   付記 9. の「planner の採用の store 関数は版の event の後に積む event を受け取る」は `execution_plan_adopt_tree_tx` の `after_events`）。
6. 撤去対象: `Dispatcher::apply_tree_plan_holds`（`dispatcher/tree_units.rs`）と `adopt_prepared` の警告だけの呼び出し、`adopt_plan_with_children` の
   子の有無での store 関数の分岐、`SqliteStore::execution_plan_adopt_delegating`（自前の lock・transaction・commit）、人の初回の採用と同じ「止めて行を置き換える」処理の重複（`tree_plan::adoption_holds` の 1 か所にした）。
7. 不変条件: 初回の planner の採用の commit の時点で、止める unit は `blocked(decision)` で、止めの遷移は版の event の後、採用は書き込み接続を 1 回だけ
   取る。replay は同じ行を作る。`leaf_too_large`・`limit`・計画の決定の止めの規則は変わらない。試験は次の節。

### 変更

- `SqliteStore::execution_plan_adopt_delegating`（`crates/task-core/src/store/execution/plans.rs`）を消し、子 task と `Delegated` を呼び出し側の
  transaction で書く `SqliteStore::delegate_plan_children_tx` にした（中身の子の挿入・`Accept`・`Delegated` は同じ。子が無ければ子も `Delegated` も
  書かない）。SqliteStore の method の数は変わらない。
- `task_ops::execution::adopt_plan_with_children`: `tree_plan: Option<TreePlanOutcome>` を足した。あれば書く前に組み立てた行に止めを当て、止めの
  event を `after_events` に渡す。子の有無にかかわらず 1 つの `store.write_tx` で `execution_plan_adopt_tree_tx`（`adoptions` は空なので
  `false` にならない）→ `delegate_plan_children_tx` を呼ぶ。`adopt_plan`（試験・celerisctl・task-api の
  非 /3 の経路）は `None` を渡す（引数は変えていないので呼び出し元は変えていない）。
- `task_ops::tree_plan::adoption_holds`（新）: 書く前の行に `plan_hold_writes` を当て、止めた行で同じ id の行を置き換え、event と出した決定の数を
  返す。run と決定の出どころは版（`planner_run_id`・`origin`）から決める（`replan_holds` と同じ `decision_origin_of`）。planner と人の初回の採用が使う。
- `adopt_prepared`（`health_review/plan_adoption.rs`）: 初回の採用にも `TreePlanOutcome` を渡し、`apply_tree_plan_holds` の呼び出しと警告を消した。
  止めの組み立てに落ちたら採用ごと `Err`（人の初回の採用と同じ）。引数は変えていない（`design_verdict.rs`・`planner_flow.rs` は触っていない）。
- `plan_hold_writes` の doc の `units` の説明を「どの経路も書き込みの前に組み立てた行を渡す」に直した。
- 新しい依存の辺は無い（`execution` → `tree_plan` は人の初回の採用が既に使っている）。

### 試験

`crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs` の `needed_before_hold_planner_adopt_gate`（最後に `assert_replay_is_clean`）:
初回の planner の採用（`prepare_adoption` → `adopt_prepared`、replan でない。上限は最後の試行と同じく外して検証）で、段 s1 に x・y・big
（`leaf_too_large`）・extra（`max_units_per_stage = 3` を超える）を置き、計画の決定 p（origin planner、`needed_before: ["y"]`）を宣言する。
`adopt_prepared` の間に書き込み接続を取った回数が 1、y・big・extra が `blocked(decision)` で、それぞれの遷移は版の event の後の
「`Blocked:decision`」1 つだけ、x は `ready`。p・`leaf_too_large:big`・`limit` の決定がそれぞれ y・big・extra を指し、3 つに答えると 3 つとも
`ready` に戻る。守る不変条件は「止めは版と同じ書き込み」。直す前と直した後で event の並びは同じなので、既存の試験（event と落ち着いた後の行を見る）は
別の書き込みを検出できない。書き込みの回数は `SqliteStore::lock_counts`（書き込み接続を取った回数。読み取りは別に数える）で数える。

### 直す前

件名「test: 初回の planner の採用の needed_before の待ちの再現」の commit で実行した。

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_planner_adopt_gate)'` → exit 100。1 failed。
  `assertion left == right failed: the adoption and its holds are one write`、left 2、right 1（採用と `apply_tree_plan_holds` の 2 回）。
- 回帰（直す前も通ることの確認）: `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_) | test(/^dispatcher::tests::tree_gate::/) | test(/^dispatcher::tests::human_gates::/) | test(/^dispatcher::tests::tree_replan::/) | test(/^dispatcher::tests::tree_decisions::/)'`
  → exit 100。76 tests run: 75 passed、1 failed（落ちたのは `_planner_adopt_gate` だけ）。

### 直した後

提出時の HEAD で実行した。

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_planner_adopt_gate)'` → exit 0。1 passed。
- `cargo nextest run -p task-dispatch -E 'test(/^dispatcher::tests::tree_gate::/) | test(/^dispatcher::tests::human_gates::/) | test(/^dispatcher::tests::tree_replan::/) | test(/^dispatcher::tests::tree_decisions::/)'`
  → exit 0。76 passed（tree_gate の `leaf_too_large_at_max_depth_raises_decision`・`plan_limits_raise_limit_decisions_and_hold_only_the_excess`、
  tree_decisions の計画の決定の試験、`needed_before_hold_*` を含む）。

### 受け入れ条件（unit）との対応

- 0: 上の「直す前」「直した後」。
- 1: `grep -rn apply_tree_plan_holds crates` は 0 件（試験の doc の 2 か所の名指しも消した）。止めの組み立ては `plan_hold_writes` だけで、初回の採用は
  `adoption_holds`、replan は `replan_holds` から呼ぶ。
- 2: 「直した後」の 2 本目（tree_gate・human_gates・tree_replan・tree_decisions、76 passed）。
- 3: `plan_hold_writes` の doc の `units` の説明を直した（「変更」の節）。

### 検査（提出時の HEAD で実行）

1 回目の run の後、計画の check `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` が exit 1 だった。`size.responsibility-growth` の
`crates/task-core/src/store` の module の本体の行が base の 16902 から 16912 に増えた（`execution_plan_adopt_delegating` の中の
`execution_plan_adopt_tree_tx` の呼び出しと `after_events` の引数）。件名「hold-planner: 子 task の委譲を tx の関数にし、採用と同じ write_tx で束ねる
（store の行を base より増やさない）」の commit で、実装前 brief の (iv) に直した。次はその後の HEAD で実行した。

- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0。`repo-health: verdict=pass`（new 0、worsened 0）。store の module の本体の行は
  16902 → 16893、`SqliteStore` の method の数は 514 → 514。
- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_) | test(tree_gate) | test(human_gates) | test(tree_replan) | test(tree_decisions) | test(plan_adoption)'`
  → exit 0。86 tests run: 86 passed（`needed_before_hold_planner_adopt_gate` を含む）。
- `cargo nextest run -p task-ops -E 'test(replan) | test(tree_plan) | test(execution)' && cargo nextest run -p task-api -E 'test(execution)' && cargo nextest run -p celerisctl`
  → exit 0。44 passed、16 passed、201 passed。
- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
- `bash scripts/dev/test-affected.sh` → exit 0。`repo-health: verdict=pass`（new 0、worsened 0）。nextest 9047 tests run: 9047 passed、35 skipped。
  web の tsc -b と unit 試験（vitest 108 file・777 tests passed）、ts-verify 20 passed、script bundle の SKIP 0 件。
- 範囲: 計画の範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"` の path を許す正規表現に当てる）→ exit 0。変えた path は 7 つ（この進捗、`store/execution/plans.rs`、
  `needed_before_hold.rs`、`tree_units.rs`、`health_review/plan_adoption.rs`、`task-ops` の `execution.rs`・`tree_plan.rs`）。`design_verdict.rs`・
  `planner_flow.rs`・`docs/api/v1/`・`web/` は無い。
- 高 risk の path class: `crates/task-core/src/store/execution/plans.rs` の `delegate_plan_children_tx`（class `store`。`execution_plan_adopt_delegating`
  を置き換えた）。書き込みは 1 transaction（`write_tx` が書き込み接続を 1 回取る。試験の `lock_counts` が 1）のままで、events は追記だけ
  （`task-state-in-sqlite`・`no-data-loss`・`events-append-only` は変わらない）。付記 9. の「planner の採用の store 関数は版の event の後に積む event を
  受け取る」は `execution_plan_adopt_tree_tx` の `after_events` で満たす。

### 引き継ぎ

- ADR-0079 の古い付記（R2a〜R3b の節）と `agent-docs/adr/2026-11-19-dispatcher-narrow-ops-round2.md` の表は `apply_tree_plan_holds` を当時の
  記録として名指しする。付記 9. が撤去を書いているので書き換えていない。closeout が要ると判断すれば付記に 1 行足す。

## hold-dispatch

付記の 10. を実装した（表の 6・13〜15）。dispatch の前の止め直し（`hold::ready_holds`・`rehold_ready`）を `needs_continuation` に広げ、
解放の戻り先の古い説明を直した。試験は `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs` の
`needed_before_hold_reclaimed_run`。

### 実装前 brief

1. 根本原因: 待ちの規則を同じ transaction で当てられない writer（`SqliteStore::recover_work_unit`・credential の再開）は、unit を
   `ready` だけでなく `needs_continuation`（checkpoint がある unit）にも戻す。dispatch の前の止め直し（`hold::ready_holds`）は `ready` しか
   見ないので、`needs_continuation` に戻った unit は止め直しを通らずに continuation の run を起こす。症状は、他の unit の open の決定に
   指された unit の continuation が答えを待たずに走ること（走り終わりで hold-running の止めが掛かるが、run は 1 本余分に走る）。
2. 責務 owner: 止め直しの規則は `task_ops::decision::hold::ready_holds`（呼び出しは dispatch gate の `promotions` → `promote_newly_ready`
   と、並列 WU の `rehold_ready` → `dispatch_parallel_work_units`）。
3. 既存の再利用先: `hold::held_unit_ids`・`hold_row`（止めの遷移の `from` は今の状態）、解放の `release_rows`（`from` が
   `needs_continuation` なら `needs_continuation` に戻す。unit hold-running）、試験の `NthRunGate`・`transitions_after`・`assert_replay_is_clean`。
4. 選択肢: (i) 採用: `ready_holds` の対象に `needs_continuation` を足す。dispatch の 2 経路は既に run と continuation を起こす前に
   `ready_holds` を呼んでいるので、`dispatcher/` の production の行は変えない。(ii) continuation の dispatch（`work_units.rs` の
   `runnable_in_phase` の後）に別の照合を足す（判定が 2 か所になり、`dispatcher/` の行が増えるので不採用）。(iii) writer 側
   （`recover_work_unit`・`requeue_work_unit`）に規則を写す（付記 10. の選択肢 F。store・lease・credential の class を変えるので不採用）。
5. 新しい状態・分岐・fallback・port: 無し。`ready_holds` の対象の状態に `needs_continuation` を足しただけ。
6. 撤去対象: 古い説明（`dispatcher.rs` の `WorkerDecisions.held_rows` の「`pending` / `ready`」、`decision.rs` の module doc の
   「`blocked(decision)` → `pending` / `ready`」と `DecisionOutcome.resumed` の doc、`docs/api/v1/api.md` の決定の回答の節、`hold.rs` の
   module doc と `ready_holds`・`promotions` の doc の「採用・replan・`tree_adopt`・`settle_external` の後も効く」旨）。
7. 不変条件: 他の unit の open の決定に指された unit は、10. の writer が `ready`・`needs_continuation` に書いた後も、run・continuation を
   起こす前に `blocked(decision)` になる。解放は止めの遷移の `from`（`needs_continuation`）に戻る。他の writer の挙動、self の止め、
   取り下げ、関係の無い unit の dispatch は変わらない。試験は下の「試験」。

### 変更

- `task_ops::decision::hold::ready_holds`: 対象を `ready` の leaf から `ready`・`needs_continuation` の leaf（kind integrate・task を除く）
  に広げた。止めの行は `hold_row`（`from` は今の状態）なので、`needs_continuation` から止めた unit は解放で `needs_continuation` に戻る。
- `hold.rs` の module doc と `ready_holds`・`rehold_ready`・`promotions` の doc を付記 10. に合わせた（止め直しは 10. の 3 つの writer
  〈`recover_work_unit`・credential の再開・repair の行〉のためだけに残る。採用・replan・`tree_adopt`・`settle_external`・決定を出した
  時点・run の終わり・回答の再開・子の done の写しは書く時点で止め、止め直しに頼らない）。
- `dispatcher.rs` の `WorkerDecisions.held_rows` の doc を「`pending` / `ready` / `needs_continuation`」に直した（1 行のまま）。
- `decision.rs` の module doc と `DecisionOutcome.resumed` の doc、`docs/api/v1/api.md` の `POST /decisions/{id}/answer` の節を、戻り先が
  最後の止めの遷移の `from`（`pending`・`ready`・`needs_continuation`、kind task の unit は `running`）の形に直した。`resumed` の doc は
  schema の description に出るので、`UPDATE_SCHEMA=1` の `committed_schema_matches_generated` で `docs/api/v1/api-v1.schema.json` を、
  `node web/scripts/gen-types.mjs` で `web/api/generated/schema.json` を作り直した。
- `crates/task-dispatch/src/dispatcher/` の production の file は変えていない（dispatch の 2 経路は既に `ready_holds` を呼ぶ）。
  `dispatcher.rs` は 1 行を 1 行に直しただけ。`crates/task-core/`・`credential_resume.rs`・`leases.rs`・`ownerless_runs.rs` に差分は無い。

### writer の表（`ready`・`needs_continuation` を書く経路）

「当て方」の「書く時点」は、その writer が待ちの規則を自分の書き込みに積む（待ちのある unit を `ready`・`needs_continuation` として
commit しない）。「dispatch の前」は、writer は規則を当てずに書き、dispatch の前の止め直し（`ready_holds`）が run・continuation を
起こす前に止める。dispatch の前に頼る writer は付記 10. の 3 つ（表の 13〜15）だけで、付記と一致する。付記 10. の「repair の行」は
store の 2 つを名指しするが、`dispatcher/phase_integration.rs` の `add_integration_repair` も統合の repair の行（段を持つので `stage:<段>`
の決定に指されうる）を決定を見ずに `ready` で足すので、同じ「repair の行」として止め直しに頼る（撤去の条件を満たすには、この writer も
規則を当てる必要がある。closeout が「提案」に書く）。

| writer（関数） | 書く状態 | 当て方 | 規則の入口 | 試験 |
|---|---|---|---|---|
| 初回の採用（人: `execution::adopt_human_plan`、planner: `adopt_plan_with_children`） | `ready`・`pending` | 書く時点（版の event の後、同じ transaction） | `tree_plan::adoption_holds` → `plan_hold_writes` | `_plan_adoption_withdrawn`・`_planner_adopt_gate` |
| replan（人・CoS の `PUT`・celerisctl・planner。`execution::replan`・`plan_replan`） | `pending`（「replan vN」） | 書く時点（同上） | `tree_plan::replan_holds` → `plan_hold_writes` | `_replan_same_tx`・`_cos_put`・`_planner_replan_same_tx`・`_after_human_replan` |
| 依存の昇格（dispatch gate の `promote_newly_ready`・`finish_phase_integration`） | `ready` | 書く時点 | `hold::promotions`（`hold_promotions`） | `_stage_continue`・`_dependency_ready` |
| worker の終わりの依存の昇格（`execution_scheduler` の `dependency_ready`） | `ready` | 書く時点 | `hold::held_rows` | `_dependency_ready` |
| 後からの採用（`tree_adopt::prepare_adopt`）・`external_deps::settle_external` | `ready` | 書く時点 | `hold::hold_promotions` | `_tree_adopt`・`_settle_external` |
| 決定を出した時点（`Dispatcher::worker_decisions`） | （`pending`・`ready`・`needs_continuation` を止める） | 書く時点 | `hold::names_unit`・`hold_row_by_run` | `_needs_continuation` |
| run の終わり（`run_settlement::work_unit`） | `ready`・`pending`・`needs_continuation`・`done` | 書く時点 | `hold::is_held` → `hold_for_other_decisions` | `_running_unit`・`_withdraw_after_run`・`_running_question` |
| 質問等への回答の再開（`resume_after_answer`） | `ready`・`needs_continuation` | 書く時点（回答の遷移の後に止め） | `hold::after_answer` | `_question_answer`・`_limit_answer` |
| 回答・取り下げの解放（`decision::release_rows`） | 止めの遷移の `from`（`ready`・`pending`・`needs_continuation`・`running`） | 書く時点（待ちが無い unit だけ戻す） | `hold::held_by_decisions` | `_answer_releases`・`_needs_continuation`・`_reclaimed_run` |
| クラスタ job の終了（`job_end_target`） | `needs_continuation` | 書く時点 | `decision::holds_unit` | 既存の cluster job の wait の試験 |
| 子の done の写し（`reconcile_tree_units`、kind task の unit） | `done` | 書く時点 | `hold::is_held` | `_child_unit`・`_replan_while_child_held` |
| 持ち主の無い run の回収（`SqliteStore::recover_work_unit`。`reconcile_running_work_unit` から: lease を失った run の `close_aborted_run`・lease の回収・`restart_reconcile`・孤児の引き継ぎ・shutdown） | `ready`・`needs_continuation` | dispatch の前 | `hold::ready_holds`（`promotions`・`rehold_ready`） | `_reclaimed_run`（`needs_continuation`）、`orphan_work_units.rs`（既存。決定の無い節点の回収） |
| credential の再開（`credential_resume::requeue_work_unit`） | `ready`・`needs_continuation` | dispatch の前 | `hold::ready_holds` | `credential_resume_tests.rs`（既存）。止め直しの関数は上と同じ |
| repair の行（store の `review_repair_apply`・`delivery_repair_apply`。統合の repair の `Dispatcher::add_integration_repair` も同じ形で `ready` の repair の行を足す） | `ready` | dispatch の前 | `hold::ready_holds` | 既存の repair の試験（`ready` の止め直しは既存の止め直しと同じ関数） |

### 試験

`needed_before_hold_reclaimed_run`（最後に `assert_replay_is_clean`）: 段 s1 の並列の leaf x・y。y の最初の run は yield で終わり（checkpoint）、
y の continuation の run（2 本目）は `NthRunGate` で止めたまま、x の最初の run を開いて決定 w（`needed_before: ["y"]`）を出す（y は `running`）。
割り込み（`Trigger::Interrupt`。人のコメントの割り込みと同じ遷移）で task の lease が外れ、次の tick の `abort_stale_runs` が lease を
失った y の run を止め、`close_aborted_run` → `reconcile_work_unit_run` → `SqliteStore::recover_work_unit` が y を `needs_continuation`
（理由 `aborted`）に戻す。その後の y の遷移が「`running` → `needs_continuation`（`aborted`）」「`needs_continuation` → `blocked`
（`decision`）」の 2 つだけで、y の run は 1 本、root は done でないことを見る。w に答えると y は `needs_continuation` に戻り
（`decision_answered`）、`needs_continuation` → `running`（`dispatch`）で continuation の run が起き、前置きの「人の決定」に
「- w question w: manual entry（推奨と異なる）」が入り、y と root は done。守る不変条件は「10. の writer が `needs_continuation` に
戻した待ちのある unit は continuation を起こす前に止まる」。既存の試験は、止め直しの対象を `ready` でしか作らず
（`_after_human_replan` ほか）、回収の試験（`orphan_work_units.rs`）は決定の無い節点で回収するので、これを検出できない。
判定は状態と event の並びだけで、時刻を比べない（tick の間の 20ms は run の完了を待つ譲りで、既存の `tick_until` と同じ）。

### 直す前

件名「test: 回収した run の unit（needs_continuation）の needed_before の待ちの再現」の commit（試験だけ）で実行した。

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_reclaimed_run)'` → exit 100。1 failed。
  `assertion left == right failed: recovered, then held before a continuation`。left は
  `[(Running, NeedsContinuation, "aborted"), (NeedsContinuation, Running, "dispatch"), (Running, Blocked, "decision")]`、right は
  `[(Running, NeedsContinuation, "aborted"), (NeedsContinuation, Blocked, "decision")]`。回収の後、止め直しを通らずに y の continuation の
  run が起き、その run の終わりで hold-running の止めが掛かった（run が 1 本余分に走った）。
- 回帰（直す前も通ることの確認）: `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(needed_before_hold_) | test(unanswered_decision_blocks_only_dependents_and_answers_flow_into_inputs) | test(worker_declared_decisions) | test(withdraw_cancels_the_held_units)'`
  → exit 100。27 tests run: 26 passed、1 failed（落ちたのは `_reclaimed_run` だけ）。origin planner の決定（`unanswered_decision_blocks_only_dependents_and_answers_flow_into_inputs`）、
  `needed_before: self`（`worker_declared_decisions`。同じ段の b は止まらない）、取り下げ（`withdraw_cancels_the_held_units`）、01M9BPT8T211 の 4 本
  （`_stage_continue`・`_dependency_ready`・`_after_human_replan`・`_answer_releases`）と、この task の他の unit の `needed_before_hold_` の試験は通過。

### 直した後

提出時の HEAD で実行した。

- `cargo nextest run -p task-dispatch -E 'test(needed_before_hold_reclaimed_run)'` → exit 0。1 passed。
- `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(needed_before_hold_) | test(unanswered_decision_blocks_only_dependents_and_answers_flow_into_inputs) | test(worker_declared_decisions) | test(withdraw_cancels_the_held_units)'`
  → exit 0。27 tests run: 27 passed（関係の無い unit の dispatch は `_stage_continue` の z、`unanswered_…` の phase-1 の leaf、`worker_declared_decisions` の b が確かめる。
  各試験の最後の `assert_replay_is_clean` で replay の一致も確かめる）。
- `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(tree_decisions) | test(unit_task_deps) | test(stage_reopen) | test(resume_after_answer) | test(orphan_work_units) | test(credential_resume) | test(cluster_job)'`
  → exit 0。112 tests run: 112 passed。
- `cargo nextest run -p task-ops --no-fail-fast` → exit 0。676 passed、1 skipped。
- `cargo nextest run -p task-api --no-fail-fast` → exit 0。1049 passed、6 skipped（`committed_schema_matches_generated` を含む）。
- `node web/scripts/gen-types.mjs --check` → exit 0。

### 受け入れ条件（unit）との対応

- 0: 上の「直す前」「直した後」。
- 1: 上の「writer の表」。dispatch の前の止め直しに頼る writer は `recover_work_unit`・credential の再開・repair の行の 3 つで、付記 10. と一致する。
- 2: 「直した後」の 3〜5 本目（tree_decisions・unit_task_deps・stage_reopen・resume_after_answer と task-ops・task-api）。
- 3: `git diff --stat "$CELERIS_WU_BASE"..HEAD -- crates/task-core crates/task-dispatch/src/credential_resume.rs crates/task-dispatch/src/dispatcher/leases.rs crates/task-dispatch/src/dispatcher/ownerless_runs.rs` は空。
- 4: 「変更」の 3〜4 項目。`committed_schema_matches_generated` は pass、`gen-types.mjs --check` は exit 0。

### 検査（提出時の HEAD で実行）

基準は `$CELERIS_WU_BASE`（WU の base）。

- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0。`repo-health: verdict=pass`（new 0、worsened 0）、`size.responsibility-growth` pass。
- `bash scripts/dev/test-affected.sh` → exit 0。nextest 7264 tests run: 7264 passed、33 skipped。web の tsc -b と unit 試験（vitest 108 files・777 tests passed）、
  `repo-health: verdict=pass`（new 0、worsened 0）、script bundle の SKIP 0 件。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変えた path は 8 つ（この進捗、`dispatcher.rs`、`needed_before_hold.rs`、`task-ops` の `decision.rs`・
  `decision/hold.rs`、`docs/api/v1/api.md`・`api-v1.schema.json`、`web/api/generated/schema.json`）。

## closeout

この unit はコード（`crates/`・`web/`・`docs/api/`）を変えていない。表 1〜16 の「扱い」を結果に書き直し、下の節（commit、受け入れ条件との
対応、足していないもの、本番と goal-loop、本番への移行、未解決、提案）を書き、提出時の HEAD で検査を流した。`docs/architecture-map.md` の
「決定の要求・plan/phase gate」の行に、待ちの規則の owner（`crates/task-ops/src/decision/hold.rs`、採用・replan の止めの組み立ての
`tree_plan::plan_hold_writes`）と試験と不変条件を足した（待ちを当てる時点と、dispatch の前の止め直しが残る理由の説明がこの task で変わったため）。

他の unit の引き継ぎの扱い:
- hold-running の `WorkerDecisions.held_rows` の doc（「`pending` / `ready`」）: unit hold-dispatch が直した。
- hold-answer の `task-api::docs pages_are_searched_rendered_and_linked` の 1 回の失敗（負荷の下、単独では通過）: 提出時の HEAD の
  `test-affected.sh` で取り直した（「## 検査（提出時の HEAD）」）。
- hold-child の「子が `done` でも答えまで親の段は進まない」: 付記 6. の代償として ADR にある。変更なし。
- hold-planner の、ADR-0079 の古い付記（R2a〜R3b）と ADR 2026-11-19-dispatcher-narrow-ops-round2 の表の `apply_tree_plan_holds` の名指し:
  当時の記録で、撤去は付記（2026-12-09）9.・11. が書いているので書き換えない。
- hold-dispatch の `add_integration_repair`（統合の repair の行）と、回収した unit の continuation の前置きの checkpoint: 「## 提案」の 1・3。

## commit（件名）

基準は `git merge-base HEAD main`（main「integrate wu/reclose (phase reclose)」）。段の統合の merge commit（「integrate wu/… (phase …)」）は除く。
「test:」は直す前の commit（試験だけ）。

- adr: 「adr: ADR-0079 に付記 2026-12-09（残りの経路の needed_before の待ち）を足し、進捗に経路の表 1〜16 を置く」
- hold-running: 「test: 走行中・continuation の unit の needed_before の待ちの再現」、「hold-running: 決定を出した時点の needs_continuation と
  run の終わりの止め、解放の戻り先を止めの遷移の from で決める」、「hold-running: WU の run の終わりの遷移の event を
  run_settlement::work_unit_transition に移す（finish_worker_result_with を伸ばさない）」、「hold-running: 範囲外の dispatcher.rs の doc の
  1 行を戻し、直す先を進捗の引き継ぎに書く」、進捗の記録 2 件（「hold-running: 進捗の unit hold-running に直す前・直した後と検査の結果を書く」、
  「hold-running: 進捗の検査の結果を戻した後の HEAD で取り直した旨を書く」）
- hold-answer: 「test: 質問の回答で戻る unit の needed_before の待ちの再現」、「hold-answer: 質問等への回答の再開に、決定の待ちがあれば止めの
  遷移を回答の遷移と同じ書き込みで積む（hold::after_answer）」、「hold-answer: 進捗の unit hold-answer に直す前・直した後と検査の結果を書く」
- hold-child: 「test: 子 task の unit の needed_before の待ちの再現」、「hold-child: 子の done の時点で決定の待ちがある kind task の unit を
  running から止め、止めている間の replan は running で持ち越して子を保つ」、進捗の記録 2 件（「hold-child: 進捗の unit hold-child に直す前・
  直した後と検査の結果を書く」、「hold-child: 進捗の試験名を完全な名前で書き、unit の check の結果を足す」）
- hold-promote: 「test: 後からの採用と settle_external の昇格の needed_before の待ちの再現」、「test: settle_external の再現の replay を fixture の
  基準と比べ、fixture の task を Created 付きで作る」、「hold-promote: 後からの採用と settle_external の昇格を hold::hold_promotions に通し、
  初回の採用は plan_hold_writes に任せる」、「hold-promote: settle_external を task_ops::external_deps に移し、unit_task_deps と decision の
  循環に辺を足さない」、「hold-promote: external_deps への移動を architecture-map と ADR に書き、範囲の外の変更を進捗に記録する」、進捗の
  記録 6 件（「hold-promote: 進捗の unit hold-promote に brief・変更・直す前と直した後を書く」ほか）
- hold-replan: 「test: replan の needed_before の待ちの再現」、「hold-replan: replan の止めを plan_hold_writes で組み、版の event の後に同じ
  transaction で積む」、「hold-replan: replan_holds に決め直した節点の行を渡し、execution_plans の INSERT を 1 か所にする」、「hold-replan:
  execution_plans の INSERT の呼び出しの借用を clippy に合わせる」、「hold-replan: execution_plans の INSERT を SqliteStore の method でなく
  store の関数にする（method の数を増やさない）」、進捗の記録 2 件
- hold-planner: 「test: 初回の planner の採用の needed_before の待ちの再現」、「hold-planner: 初回の planner の採用の止めを版の event と同じ
  transaction に積み、apply_tree_plan_holds を消す」、「hold-planner: 子 task の委譲を tx の関数にし、採用と同じ write_tx で束ねる（store の行を
  base より増やさない）」、進捗の記録 3 件
- hold-dispatch: 「test: 回収した run の unit（needs_continuation）の needed_before の待ちの再現」、「hold-dispatch: dispatch の前の止め直しを
  needs_continuation に広げる（付記 2026-12-09 10.）」、「hold-dispatch: 決定の回答の戻り先の説明を needs_continuation・running に直し、API の
  schema を作り直す」、進捗の記録 2 件
- closeout: 「closeout: 進捗の表 1〜16 の扱いと受け入れ条件の対応を書き、architecture-map の決定の行に待ちの規則の owner を足す」と、検査の
  記録の commit

## 受け入れ条件との対応

試験名の接頭辞 `needed_before_hold_` は `_` に略す。task-dispatch の試験は `dispatcher/tests/tree_decisions/needed_before_hold.rs`（24 本）、
`_cos_put` は `crates/task-api/tests/cos_delivery_suite_a/cos_ops_mutations.rs`。直す前の失敗の出力（exit 100 と assert の文）と直した後の
通過の出力は、各 unit の節の「直す前」「直した後」にある。

| # | 条件 | 節 | 試験・証拠 |
|---|---|---|---|
| 0 (a) | 決定を出した時点で指された unit が `running`・`needs_continuation`・`blocked(question 等)` のとき、答えまで次の run・continuation が起きない | unit hold-running・hold-answer・hold-child・hold-dispatch の「直す前」「直した後」 | `running`: `_running_unit`・`_withdraw_after_run`（kind task の unit は `_child_unit`）。`needs_continuation`: `_needs_continuation`、回収で戻った `needs_continuation` は `_reclaimed_run`。`blocked(question)`・`blocked(continuation_cap)`: `_question_answer`・`_limit_answer`（質問の理由を保つのは `_running_question`） |
| 0 (b) | 人の質問への回答で戻る unit が open の決定に指されていれば `ready`・`needs_continuation` にならない | unit hold-answer | `_question_answer`・`_limit_answer`（回答の遷移と止めの遷移の seq が連続する＝同じ書き込み） |
| 0 (c) | `tree_adopt` の昇格と `settle_external` の昇格で待ちのある unit が `ready` にならない | unit hold-promote | `_tree_adopt`・`_settle_external`（書き込みの直後に `Ready` の遷移が無い） |
| 0 (d) | 人・CoS の `PUT` の replan の後、待ちのある unit が `ready` として記録されない（版の event と同じ transaction で止まる） | unit hold-replan・hold-planner | 人: `_replan_same_tx`・`_after_human_replan`。CoS: `_cos_put`（版の event < 止めの遷移 < 監査の `cos_operation`）。planner: `_planner_replan_same_tx`・`_replan_failed_child_limit`。初回の planner の採用（表 16）: `_planner_adopt_gate`（書き込み接続 1 回） |
| 1 | 答えると止めた unit が戻って dispatch され、答えが run の入力に入る | 各 unit の「試験」 | 前置きの「人の決定」に答えが入る: `_running_unit`・`_needs_continuation`・`_question_answer`・`_limit_answer`・`_reclaimed_run`。kind task の unit は `running` に戻り子の `done` を写す: `_child_unit` |
| 1 | origin planner の決定・`needed_before: ["self"]`・取り下げ・関係の無い unit・01M9BPT8T211 の経路・replay | unit hold-dispatch の「直す前」「直した後」の回帰の command と、下の「## 検査（提出時の HEAD）」 | origin planner: `unanswered_decision_blocks_only_dependents_and_answers_flow_into_inputs`（`tree_decisions.rs`）・`_planner_adopt_gate`・`_replan_gate_combo`。self: `_self_continue_unchanged`・`worker_declared_decisions`。取り下げ: `_withdraw_after_run`・`withdraw_cancels_the_held_units`・`_replan_withdrawn_decision`・`_plan_adoption_withdrawn`・`_replan_drops_child_hold`。関係の無い unit: `_stage_continue` の z、`worker_declared_decisions` の b、`_planner_adopt_gate` の x。01M9BPT8T211 の経路: `_stage_continue`・`_dependency_ready`・`_after_human_replan`（期待を直した理由は unit hold-replan の「試験」）・`_answer_releases`。replay: task-dispatch の 24 本はどれも `assert_replay_is_clean`（`_settle_external` は fixture の基準と比べる `assert_replay_is_clean_but`）を呼ぶ。`_cos_put` は replay を見ず、event の順と状態を見る |
| 2 | ADR-0079 の付記に、走行中の unit・質問の回答で戻る unit・replan の止めの transaction・止め直しの規則と代償がある。新しい状態を足していない | 「## 設計（unit adr）」、下の「## 足していないもの」 | ADR-0079「付記（2026-12-09）: 残りの経路の needed_before の待ち」の 2.（run は止めない、`done` で終わったら `blocked(decision)`、代償は run が 1 本増える）、3.、4.（質問の回答）、5.（戻り先）、9.（版の event の後に同じ transaction）、10.（止め直しを残し `needs_continuation` に広げる、代償、撤去の条件と責任者）、12.（足さないもの） |
| 3 | 01M9BPT8T211 の表 1〜12 を引き継いだ表に、各経路を直したか範囲外に残したか（理由付き） | 「## 経路の表」 | 表 1〜16 の「扱い」。直した 8 行・消した 1 行・変更なし 4 行・範囲外 3 行 |
| 4 | 提出時の HEAD で test-affected・clippy・fmt が exit 0 | 「## 検査（提出時の HEAD）」 | command と exit code |
| 5 | 本番の DB・config・release・daemon と goal-loop の task・branch・決定・WU に触れていない | 「## 本番と goal-loop に触れていないこと」 | 差分の path と commit の件名 |

## 足していないもの

付記 12. のとおり、新しい task・WU の状態、`blocked_reason`、DB の列・表・migration、event の種類、設定の欄、新旧の切替は足していない。
待ちは既存の `blocked(decision)` で表し、戻り先は止めの `WorkUnitTransitioned` の `from` から導く。確かめた command（基準は `git merge-base HEAD main`）:

- `git diff --stat <基準> -- crates/task-core` → 3 file だけ（`store/execution/plans.rs`・`store/execution/repair.rs`・`store/tests.rs`、49 行追加・79 行削除）。
  `crates/task-core/migrations/` と `crates/task-core/src/model/`（event の種類）に差分は無い。
- `git diff <基準> -- crates | grep -cE '^\+.*\benum\b'` → 0（enum の追加は無い）。
- `git diff --name-only <基準> -- crates/celeris/src/config scripts/selfdeploy crates/task-core/migrations` → 空。
- API の wire は変わらない。`docs/api/v1/api-v1.schema.json` と `web/api/generated/schema.json` の差分は `POST /decisions/{id}/answer` の `resumed`
  の description の 1 行ずつ（unit hold-dispatch）。

## 本番と goal-loop に触れていないこと

- 差分の path（`git diff --name-only <基準>`）は repo の中の 39 path（`crates/` 32、`docs/` 3、`web/api/generated/` 1、`agent-docs/` 3〈ADR 2 件と
  この進捗〉）だけで、本番の config（`~/.config/celeris`）・release（`~/.local/celeris/releases`・`/local/celeris/state/releases`）・DB・
  systemd の unit は repo の外にある。各 unit の記録の command は `cargo`・`git`・`node web/scripts/gen-types.mjs`・`scripts/dev/` の script だけで、
  daemon の再起動・本番 DB への書き込み・release の作成はしていない。
- `git log --format=%s <基準>..HEAD` の commit は上の「## commit（件名）」の adr・hold-*・test・closeout と段の統合だけで、goal-loop の branch
  （`celeris/01M9297Q5X48W0KRTP7Q02MFMS`・`celeris/01M985CY47M9DDTT43VJNZPJYG` とその子孫・WU の branch）の commit を含まない。
- `git diff <基準>` の追加行に task id 01M9297Q5X48W0KRTP7Q02MFMS・01M985CY47M9DDTT43VJNZPJYG は 0 件。この task の進捗の記録と commit に、goal-loop の
  task・決定・WU への API・`celerisctl` の操作は無い（決定に答えたのは試験の一時 DB の中だけ）。closeout の run も `git`・`cargo`・`scripts/dev/` の
  script だけを実行した。

## 本番への移行

- 設定の変更は無い（設定の欄を足していない・消していない）。DB の migration は無い。API の欄は変わらない。
- main への取り込みの後の release の作成・検証（`scripts/selfdeploy/release.sh`・`verify.sh`）と本番への昇格（GUI の「リリース」画面）は人が行う。
  この task の run は行っていない。
- 昇格の後に変わる挙動: 他の unit の open の決定に指された unit は、run の終わり・質問等への回答・後からの採用・`settle_external`・replan・
  初回の planner の採用の時点で `blocked(decision)` になる。`done` で終わった run の unit も答えの後にもう 1 本 run を起こす（付記 2. の代償）。
  kind task の unit は子が `done` でも答えまで `done` を写さない（付記 6. の代償）。本番に既にある `blocked(decision)` の行は、解放の時点で
  最後の止めの遷移の `from` で戻り先が決まる。この task の前の形の止め（`pending`・`ready` からの止め、self の止め、クラスタ job の終了の止め）の
  戻り先は従来と同じ（`release_rows` の規則。unit hold-running の「変更」）。

## 検査（提出時の HEAD）

提出時の HEAD（件名「closeout: 進捗の表 1〜16 の扱いと受け入れ条件の対応を書き、architecture-map の決定の行に待ちの規則の owner を足す」の commit。
この後の commit はこの節の記録だけ）で実行した。基準は `git merge-base HEAD main`（main「integrate wu/reclose (phase reclose)」）。WU の
`$CELERIS_WU_BASE` との差分は 0 path で `test-affected.sh` の対象が空になるので、`CELERIS_WU_BASE` を外して task 全体の差分に当てた。
この unit は main を取り込んでいない（「## 未解決」の最後の項目）。

- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → exit 0（1096 秒）。
  - 対象 crate: celeris・celeris-campaign・celeris-credentiald・celeris-mcp・celeris-script・celerisctl・e2e・llm-proxy・routing-eval・task-api・
    task-core・task-dispatch・task-ops・task-worker。nextest 9048 tests run: 9048 passed（17 slow）、35 skipped。doc test は全 crate で失敗 0。
  - web: `pnpm install --offline --frozen-lockfile`、`tsc -b`（出力なし）、vitest 108 files・777 tests passed と `node --test server/*.test.mjs`。
    ログの「Terminated」は各段が終わった後に上限の見張りの sleep を止めた表示で、上限の超過（「… 秒で終わらない」）と「失敗した」の行は無い。
  - `test-ts-verify`: 20 passed、0 failed。script bundle の SKIP 0 件。
  - `repo-health: verdict=pass exit=0`（new 0、worsened 0、base は基準の commit）。
  - hold-answer が負荷の下で 1 回落ちたと書いた `task-api::docs pages_are_searched_rendered_and_linked` も、この 9048 本の中で通過した。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0（出力なし）。
- この task の試験を名前で: `cargo nextest run --workspace --no-fail-fast --status-level pass -E 'test(needed_before_hold_) | test(unanswered_decision_blocks_only_dependents_and_answers_flow_into_inputs) | test(worker_declared_decisions) | test(withdraw_cancels_the_held_units) | test(pages_are_searched_rendered_and_linked)'`
  → exit 0。29 tests run: 29 passed（task-dispatch の `needed_before_hold_` 24 本、task-api の `needed_before_hold_cos_put`、`tree_decisions.rs` の 3 本、
  docs の 1 本）。
- `python3 -I scripts/dev/check-architecture-map.py` → exit 0（1145 件の path を確認）。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変えた path はこの進捗と `docs/architecture-map.md` の 2 つで、`crates/` に closeout の差分は無い。

## 未解決

- 表の 13〜15 の writer（`SqliteStore::recover_work_unit`・`credential_resume::requeue_work_unit`・store の `review_repair_apply`・`delivery_repair_apply`）
  と統合の repair の `Dispatcher::add_integration_repair` は同じ transaction で規則を当てず、dispatch の前の止め直し（`hold::ready_holds`）に頼る
  （付記 10.）。commit から次の dispatch までは、待ちのある unit が `ready`・`needs_continuation` として DB・GUI に見えうる（起こされはしない）。
- `waited_units` を最後の止めの遷移の `from` に畳む作業は残した（付記 5. の条件 (a)・(b)）。
- 回収（`recover_work_unit`）で `needs_continuation` に戻った unit の continuation の run は、前置きの checkpoint（`RunContext.continuation`）が
  空になる。`recover_work_unit` は「どれかの run に checkpoint がある」で `needs_continuation` を選ぶが、`Dispatcher::work_unit_continuation_context`
  （`dispatcher/work_units.rs`）は最後の run（止めた run。checkpoint が無い）の checkpoint しか見ない。決定の待ちと関係の無い既存の挙動で、
  `_reclaimed_run` の答えの後の run で見つけた。
- 決定を出した時点で走っていた run は止めない（付記 2.）。その run が同じ問いの決定を別の key で出すと、受信箱に 2 件並びうる（ADR
  2026-12-09-worker-decision-reask の「範囲の外」の 1 項目目。task 01M9CM3MEDB5TEFJG2PCTNE1HY の記録はこれを「提案 1・3 の task」に回している）。
  この task は run の終わりに unit を止めるところまでで、走っていた run の出す決定は束ねていない。
- main は基準の後に task 01M9CM3MEDB5TEFJG2PCTNE1HY の commit（件名「fix: 出し直しの止めと進行の 1 行を WorkerDecisionBatch に、答え待ちの key を
  hold::waiting_keys に置き、dispatcher の行を増やさない」ほか）を含んで進んだ。`crates/task-ops/src/decision/hold.rs`・`decision.rs`・
  `dispatcher/tree_units.rs`・`dispatcher/work_units.rs` が両方で変わっている。review の前の main の同期で衝突しうるので、同期の後に検査を
  取り直す（この unit は main を取り込んでいない）。

## 提案

1. **dispatch の前の止め直しを撤去する後続の task**（付記 10. の撤去の条件と責任者）。起票は人（rmaeda）か operator。
   - やること: 表の 13〜15 の writer（`SqliteStore::recover_work_unit`・`credential_resume::requeue_work_unit`・`review_repair_apply`・
     `delivery_repair_apply`）と `Dispatcher::add_integration_repair` に、同じ transaction で待ちの規則を当てる。store は `task_ops` を呼べないので、
     書き込みを task-ops に移すか、task-ops が組んだ止めの行・event（`hold::held_rows`・`hold_row`）を store の `*_tx` に渡す。writer ごとに、直す前に
     落ちる決定的な試験（`needed_before_hold_` の形。`_reclaimed_run` を writer の直後の状態を見る形に直すことを含む）を置く。
   - その後に消すもの: `hold::rehold_ready`・`hold::ready_holds`・`dispatcher/work_units.rs` の `rehold_ready` の呼び出し・`hold::promotions` の
     `ready` の部分、`hold.rs` の module doc の止め直しの説明、付記 10. を置き換える付記。
   - 受け入れ条件の案: writer ごとの試験が直す前の commit で落ちて直した後に通る。`grep -rn "rehold_ready\|ready_holds" crates` が 0 件。
     `needed_before_hold_` の既存の試験がすべて通る。store・lease・credential の class を変えるので設計 review を通す。
   - それまでは `task_ops::decision::hold` を変える unit が止め直しの範囲（上の writer と `needs_continuation`）を保つ（付記 10.）。
2. **`waited_units` を畳む**（付記 5. の条件）。クラスタ job の終了の止め（`job_end_target`）を 4. と同じ形（通常の遷移 → `needs_continuation`
   の後に止めの遷移）にし、本番の DB に旧い形の行（`blocked(decision)` で最後の止めの遷移の `from` が `blocked`、最後の run が `Waiting`）が
   無いことを読み取り専用で確かめてから、`release_rows` の `waited_units` を消す。1 と同じ task に入れてよい。
3. **回収した unit の continuation の前置き**（「## 未解決」の 3 項目目）。`recover_work_unit` が `needs_continuation` を選ぶ条件と
   `work_unit_continuation_context` が読む checkpoint を一致させる（どちらかを直す）。決定の待ちと関係の無い既存の不具合なので別の task にする。
