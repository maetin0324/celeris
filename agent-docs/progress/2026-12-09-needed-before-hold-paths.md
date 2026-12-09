---
title: needed_before の待ちを残りの経路に当てる（走行中・continuation・質問・子 task の unit、後からの採用・settle_external の昇格、採用・replan の止めを版と同じ transaction に）
tasks: [01M9CM3MEY601YK0S9P1311DYG]
status: running
updated: 2026-12-09
---
# needed_before の待ちを残りの経路に当てる

task 01M9CM3MEY601YK0S9P1311DYG。人（rmaeda）の依頼（2026-12-09 05:20Z、operator が取り次ぎ）で、task 01M9BPT8T211KHY6G8SGVR54E5 の記録
`agent-docs/progress/2026-12-08-needed-before-hold.md` の「提案」1 と 3 を実装する。提案 2（同じ問いの決定の出し直し）は task 01M9CM3MEDB5TEFJG2PCTNE1HY の範囲。

規則と代償は ADR-0079 の「付記（2026-12-09）: 残りの経路の needed_before の待ち」（以下「付記」。番号は付記の 1.〜12.）。待ちの判定は付記（2026-12-08）の 1.
（`task_ops::decision::hold` の `held_by_decisions`）のまま。基準は `git merge-base HEAD main`（WU は `$CELERIS_WU_BASE`）。

## 経路の表

01M9BPT8T211 の記録の「## 他の経路」の表 1〜12 を引き継ぎ、13〜16 を足した。「今の挙動」は基準の commit（main「integrate wu/reclose (phase reclose)」）の挙動。
試験の接頭辞は `needed_before_hold_`（表では接頭辞を `_` に略す）。task-dispatch の試験は `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs`、
`_cos_put` は task-api の CoS の `PUT` の試験。「既存」は 01M9BPT8T211 で足した試験で、挙動が変わらないことを確かめる。

| # | 経路 | 関数 | 今の挙動 | 扱い | unit | 試験 |
|---|---|---|---|---|---|---|
| 1 | 段の途中確認の continue・replan | task の遷移（`phase_continue`・`phase_replan`） | task だけを `ready` にし、unit は直後の dispatch gate の昇格（5）に合流する（01M9BPT8T211 で直った） | 変更なし | closeout（既存の試験で確かめる） | `_stage_continue`（既存） |
| 2 | planner の replan | `adopt_prepared` → `replan` → `apply_tree_plan_holds` → `plan_hold_writes` | 規則で止め直すが、採用と別の transaction で、失敗は警告だけ。版の commit と止めの間に待ちのある unit が `pending`・`ready` として記録される | 直す（付記 9.。`TreePlanOutcome` を採用の関数に渡し、止めを版の event の後に同じ transaction で積む） | hold-planner | `_planner_replan_same_tx`・`_replan_gate_combo`・`_replan_failed_child_limit` |
| 3 | 人の PUT・CoS の PUT・celerisctl の replan | `put_execution_plan` → `replan`、`put_plan_audited` → `plan_replan` → `execution_plan_replan_tx` | 計画の決定の要求・取り下げは同じ transaction で積む（`replan_decision_events`）。unit の止めは積まず、dispatch の前の止め直しまで遅れる。commit の時点で待ちのある unit が `ready` として記録される | 直す（付記 9.。止めは `plan_hold_writes` の 1 か所、store の replan が版の後の event を受け取り、`put_plan_audited` もそれを使う。止める行の「replan vN」は `pending`） | hold-replan | `_replan_same_tx`・`_cos_put`・`_replan_withdrawn_decision`・`_after_human_replan`（既存。「replan vN → ready → decision」の期待を直す） |
| 4 | 初回の人の採用 | `adopt_human_plan` → `apply_plan_adoptions` → `plan_hold_writes` | 規則で止め、版の event の後に同じ書き込みで積む（01M9BPT8T211 で直した） | 変更なし（同じ採用の取り下げを見るため `hold::promotions` を通さない。付記 8.） | hold-promote（変わらないことを確かめる） | `_plan_adoption_withdrawn` |
| 5 | 依存の解決と段の統合の昇格 | `promote_newly_ready`・`finish_phase_integration`・worker の終わりの `dependency_ready`、`tree_adopt::prepare_adopt` の `release_dependents`、`unit_task_deps::settle_external` | 前の 3 つは `hold::promotions`・`held_rows` で止める（01M9BPT8T211 で直した）。`release_dependents` と `settle_external` は決定を見ずに `ready` にする（dispatch の前の止め直しで起こされはしない） | 残りの 2 つを直す（付記 8.。`hold::promotions` に通す） | hold-promote | `_tree_adopt`・`_settle_external`・`_dependency_ready`（既存） |
| 6 | leaf の dispatch | `runnable_in_phase`（前に dispatch gate の `promotions` と並列 WU の 2 本目以降の `hold::rehold_ready`） | `ready` を決定を見ずに起こす。dispatch の前の止め直しは `ready` だけを見る。`needs_continuation` の continuation の dispatch には止め直しが無い | dispatch に照合は重ねない。止め直しは残し、`needs_continuation` に広げて continuation の dispatch の前にも当てる（付記 10.） | hold-dispatch | 止め直しの試験（名は hold-dispatch が決める） |
| 7 | 子 task の作成と子の写し（kind task の unit） | `child_creation_candidates` → `hold::is_held`、`reconcile_tree_units` → `unit_mirror` | 待ちのある unit は子を作らない（01M9BPT8T211 で直した）。子が `done` になると、unit が指されていても `done` を写す。止めている間の replan は子の結び付きを外す | 子の作成は変更なし。子の `done` の時点で指されていれば `running` → `blocked(decision)`（`child_task_id` を保つ）、解放は `running` に戻し次の照合が `done` を写す。止めている間の replan は `running` で持ち越す（付記 6.） | hold-child | `_child_unit`・`_replan_while_child_held`・`_replan_drops_child_hold` |
| 8 | task の resume・reopen | `task_ops::comment::reopen`、task の resume | task の遷移だけで、後の昇格は 5 に合流する | 変更なし | closeout（既存の試験で確かめる） | 5 の試験 |
| 9 | 回答・取り下げによる解放 | `task_ops::decision::release_rows` → `held_by_decisions`、`withdraw_rows` | 戻り先は、最後の run がクラスタ job の wait の unit（`waited_units`）なら `needs_continuation`、他は `ready`・`pending`。取り下げは `pending`・`ready`・`blocked` を `cancelled`（doc は「まだ走っていないもの」） | 直す（付記 5.: 戻り先を最後の止めの遷移の `from` で決める。付記 7.: 走った後に止めた unit も `cancelled`。`waited_units` は残す） | hold-running（kind task の `running` への戻りは hold-child が試験する） | `_answer_releases`（既存）・`_withdraw_after_run` |
| 10 | クラスタ job の終了 | `job_end_target` → `holds_unit` → `held_by_decisions` | 正しい（ADR 2026-11-21-cluster-job-wait-worker-decisions）。止めの遷移の `from` は `blocked` で、解放の戻り先は `waited_units` が決める | 変更なし（`waited_units` を畳む条件は付記 5.） | — | 既存の cluster job の wait の試験 |
| 11 | 決定を出した時点の止めと、走行中の unit の run の終わり | `Dispatcher::worker_decisions`、`run_settlement::work_unit` | `pending`・`ready` の unit だけを止める。`running` の unit は run の終わりに決定を見ずに `needs_continuation`・`ready`・`done` に進む。`needs_continuation` の unit はそのまま次の continuation に進む。`blocked(question 等)` の unit は止めない | 直す（付記 2.: run は止めず、run の終わりにまだ待ちがあれば止める。`done` は記録しない。付記 3.: `needs_continuation` は決定を出した時点で止める。`blocked(question 等)` は 12 で当てる。self の止めは変えない） | hold-running | `_running_unit`・`_running_question`・`_needs_continuation`・`_self_continue_unchanged` |
| 12 | 人の質問等への回答で戻る unit | `dispatcher/work_units.rs` の回答の直後 → `resume_after_answer` | `blocked(question・limit・continuation_cap・plan_issue)` の unit を決定を見ずに `ready`・`needs_continuation` に戻す | 直す（付記 4.: 回答の遷移〈reason `answer`、窓を 0 に戻す〉を残し、まだ待ちがあれば止めの遷移を同じ書き込みに積む） | hold-answer | 質問の回答と limit の回答の試験（名は hold-answer が決める） |
| 13 | 持ち主の無い running の WU の回収 | `SqliteStore::recover_work_unit`（`dispatcher/phase_integration.rs` から呼ぶ） | checkpoint の有無で `ready`・`needs_continuation` に戻す。決定を見ない | 範囲外に残す（付記 10.: store は `task_ops` の規則を呼べず、lease の class）。dispatch の前の止め直しが起こす前に止める | hold-dispatch（止め直しで守ることを確かめる） | `dispatcher/tests/orphan_work_units.rs`（既存）と止め直しの試験 |
| 14 | credential の再開 | `credential_resume::requeue_work_unit` | `blocked` を checkpoint があれば `needs_continuation`、無ければ `ready` に戻す。決定を見ない | 範囲外に残す（付記 10.: credential の class）。止め直しが止める | hold-dispatch | `credential_resume_tests.rs`（既存）と止め直しの試験 |
| 15 | repair の行 | store の `review_repair_apply`・`delivery_repair_apply` | repair の WU（`phase` 無し）を足す。決定を見ない | 範囲外に残す（付記 10.: store の class）。止め直しが止める | hold-dispatch | 既存の repair の試験 |
| 16 | planner の採用の後の止め | `Dispatcher::apply_tree_plan_holds`（`health_review/plan_adoption.rs` の `adopt_prepared` から） | 採用の後に別の transaction で `plan_hold_writes` を当てる。失敗は警告だけ | 消す（付記 9.。2 と同じ変更） | hold-planner | `_planner_replan_same_tx` |

13〜15 の止め直しの撤去の条件と責任者は付記 10.。closeout の unit が「提案」に後続の task を書く。

## 設計（unit adr）

- ADR-0079 の末尾に「## 付記（2026-12-09）: 残りの経路の needed_before の待ち」を足した（設計 brief の選択肢 B。不採用の A・C〜H と採用の I の理由は
  付記の「### 選択肢」の表）。付記の 1.〜10. が規則と代償、11. が付記（2026-12-08）の 6.・8. の読み替え、12. が足さないもの（新しい状態・
  `blocked_reason`・DB の列・event の種類・設定の欄は足さない）。
- 質問と決定の両方を持つ unit（付記 1.）、self の止めとの違い（付記 1.）、解放の戻り先（付記 5.）、kind task の unit（付記 6.）、止め直しの撤去の
  条件と責任者（付記 10.）を書いた。`waited_units` はこの task では畳まない（付記 5. に条件）。
- コード（`crates/`・`web/`）は変えていない。

## unit hold-running

## unit hold-answer

## unit hold-child

## unit hold-promote

## unit hold-replan

## unit hold-planner

## unit hold-dispatch

## closeout

## 受け入れ条件との対応

## 検査（提出時の HEAD）

## 本番への移行

なし（設定・DB の migration・本番の操作は無い）。

## 未解決

- 13〜15 の writer は同じ transaction で規則を当てず、dispatch の前の止め直しに頼る（付記 10.）。
- `waited_units` を最後の止めの遷移の `from` に畳むのは後続の task（付記 5. の条件 (a)・(b)）。

## 提案
