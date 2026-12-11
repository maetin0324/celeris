---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: fix-settle
status: done
completed: 2026-12-11
---
# WU fix-settle: run の終わりの止めを transaction の中の 1 回の判定にし、副作用をそれに従わせる

task 01M9E8CT4T25MBRKH0XPH7MZWT の段 settle の修正の unit。ADR-0079 付記（2026-12-10）3. の表の 14（run の終わり）を直した。
基準は `$CELERIS_WU_BASE`。設計は ADR-0079 付記（2026-12-10）の 9.（この unit で足した）、5. の worker-finish・run_settlement の項。

## 結論

- unit repro-settle の 5 つの試験（`needed_before_hold_race_run_end_continuation`・`_run_end_promotion`・`_run_end_done`・
  `_run_end_repair_untrusted` と `needed_before_hold_run_end_done_held`）が、試験の本文を変えずに通る。
- 止めの判定は run の終わりの書き込みの IMMEDIATE transaction の中の 1 回だけになった。transaction の外で読んだ `is_held`・`held_rows` は
  `worker_finish.rs` から消えた（`grep -n "is_held\|held_rows" crates/task-dispatch/src/dispatcher/worker_finish.rs` は 0 件）。
- `needed_before_hold_race_child_done`（表の 13、子の done の写し）は fix-child の担当で、この unit では落ちたまま（直す前と同じ）。

## 直し方と理由

| 変更 | file | 理由 |
|---|---|---|
| `hold::RunEndForms`・`hold::write_run_end` | `crates/task-ops/src/decision/hold.rs` | 規則の owner は `hold`。1 つの `write_tx` で `work_units_judge_node_tx` に通し、口の中で走った unit を `held_by_decisions`（`is_held` と同じ規則）で判定して、止める形か止めない形を書く。止めたかを返す。規則を task-dispatch に写さない |
| `hold::write_run_end_dependents` | 同上 | 依存の伝播（`newly_blocked`・`newly_ready`）を、transaction の中で読んだ行のうち `pending` のものから組み（状態・`blocked_reason`・`updated_at` だけを写す）、昇格は `judge_promotion` で判定する。(2) の「既に止まった b を古い行 `pending` から書き戻す」を直す（repro-settle の引き継ぎ 2.） |
| `run_settlement::held_form`・`run_end_forms`、`WorkUnitSettlement` に `Clone` | `crates/task-dispatch/src/run_settlement/work_unit.rs` | 止める形を写しに `hold_for_other_decisions` を当てて副作用なしで組む。2 つの形の WU の行と遷移（`work_unit_transition`）を `RunEndForms` にする。`ClusterJobWaitStarted`・`WorkUnitCommitted` は止めない形にだけ積む |
| `hold_for_other_decisions` | 同上 | `reset_only` の run でも、止めに依る副作用の欄（`failure`・`integration_repair_exhaust`・`auto_replan`）を消す。止める形を選んだときにどの副作用も起こさないことを、欄の上で保つ。trigger と outcome の文は今のまま `reset_only` で保つ |
| `finish_worker_result_with` | `crates/task-dispatch/src/dispatcher/worker_finish.rs` | 書き込みを WU の段の中（settle の直後）に移した。順は: 止める形を組む → `replan_limits` を読む（読むだけ）→ WU の commit（止めない形の行に `head_commit`）→ `write_run_end` → 止めたら commit を取り消す → `halt_after_wu_transition`（試験）→ 止めなかったら依存の伝播 → 統合の repair の打ち切り・WU の失敗の replan か `replan_exhausted_ask` → 自動 replan の記録 → D15 の要約 → trigger・outcome・write set の `completed`。止めたら選ぶ settlement が止める形で、副作用の欄は空、`plan_complete` は偽なので、どれも起こらない。`WorkUnitCommitted` は `WorkerFinished` の transaction から run の終わりの transaction に移った |
| 試験の build の hook | 同上 | glob を隠す `#[cfg(test)] fn is_held` を `#[cfg(test)] fn write_run_end` に替えた。hook（`AFTER_RUN_END_HOLD_READ`）は外の読みと組み立て（WU の commit を含む）の後、`write_run_end` の transaction の直前に走る。本番の build は glob の `task_ops::decision::hold::write_run_end` を呼ぶ |
| `commit_work_unit` が作った commit を返す、`integration::uncommit`・`MadeCommits` | `crates/task-dispatch/src/dispatcher/work_units.rs`、`crates/task-dispatch/src/integration.rs` | 止めたら、作った commit を `git reset --mixed <commit>^` で取り消す（HEAD がその commit のときだけ。作業ツリーの中身は変えない）。戻せなければ error を log に残し、DB の行は判定のまま |
| ADR-0079 付記（2026-12-10） | `agent-docs/adr/0079-recursive-task-decomposition.md` | 表の 14 と「直す unit の分け方」の `worker_finish.rs` を fix-settle にした。5. に worker-finish（fix-settle）と run_settlement（lease・budget の class）の項、9. に判定と副作用の順を足した |

依存の伝播を run の終わりの書き込みと同じ transaction にしなかった理由: `cex_same_tick`・`cex_lease_restart` の試験は
`halt_after_wu_transition` で「WU の done を書いた直後、依存の昇格の前」で止めた状態から再起動し、dispatch gate の昇格が拾うことを固定している。
同じ transaction にすると、その停止点が無くなる。伝播は判定（止めなかった）の後の 1 つの transaction で、その transaction の中で読んだ行で書く。

変えていないもの: done の判定（checks・reviewer）、`settle`・`settle_work_unit` の行き先と trigger、費用の精算（`settle_quota`・token の上限）、
lease の外し方、self の止め（`hold_for_worker_decisions`）、worker の決定の要求の書き込み（`write_raised`）。新しい task・WU の状態、
event の種類、DB の列は足していない。書き込みが失敗したときは今と同じく log を残して止めない形として続ける。

### 守る不変条件と試験

run の終わりに、走った unit を他の unit の open の決定が指していれば、その判定は書き込みの transaction の中で行い、unit は書き込みの直後に
`blocked(decision)` で、止めた unit の副作用（WU の commit と `WorkUnitCommitted`、依存の昇格、統合の repair の打ち切りと git の巻き戻し、
replan）は起こらない。依存の昇格は transaction の中で `pending` の行だけを上げる。試験は repro-settle の 5 つ（直す前は (1)(2)(3)(6) が
exit 100。下）。試験は足していない（repro-settle の試験が直す前に落ち、直した後に通る）。

## 直す前の失敗の出力

unit repro-settle の記録（`repro-settle.md` の「直す前の失敗の出力」。基準の production で実行）:
- (1) `needed_before_hold_race_run_end_continuation` → exit 100。x は `needs_continuation`（止まらない）。
- (2) `needed_before_hold_race_run_end_promotion` → exit 100。b の遷移が `[(Pending, Blocked, "decision"), (Pending, Blocked, "decision")]`。
- (3) `needed_before_hold_race_run_end_done` → exit 100。x は `Done`（`WorkUnitCommitted` が書かれる）。
- (4) `needed_before_hold_run_end_done_held` → exit 0。
- (6) `needed_before_hold_race_run_end_repair_untrusted` → exit 100。WU は `Done`、`IntegrationRepairExhausted { reason: ResultUntrusted, rollback_to_sha: Some(<before>), fallback: true }`。

## 直した後の通過の出力（提出時の HEAD で実行）

`cargo nextest run -p task-dispatch --lib -E "test(/<試験名>\$/)"` を 1 つずつ:
- `needed_before_hold_race_run_end_continuation` → exit 0（`1 test run: 1 passed`）
- `needed_before_hold_race_run_end_promotion` → exit 0（`1 test run: 1 passed`）
- `needed_before_hold_race_run_end_done` → exit 0（`1 test run: 1 passed`）
- `needed_before_hold_run_end_done_held` → exit 0（`1 test run: 1 passed`）
- `needed_before_hold_race_run_end_repair_untrusted` → exit 0（`1 test run: 1 passed`）

関係する既存の試験: `cargo nextest run -p task-dispatch --lib --no-fail-fast -E 'test(/needed_before_hold/) | test(/target_sync::/) | test(/tree::/) | test(/tree_decisions::/) | test(/cex_/) | test(/cluster_job_wait/) | test(/run_settlement/) | test(/integration_repair/)'`
→ `208 tests run: 207 passed, 1 failed`。落ちたのは `needed_before_hold_race_child_done`（fix-child の担当）だけ。

## 提出時の検査（提出時の HEAD で実行）

- `bash scripts/dev/test-affected.sh` → exit 100。対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-ops・
  task-worker と web。`7294 tests run: 7293 passed (21 slow), 1 failed, 33 skipped`。落ちたのは `needed_before_hold_race_child_done` だけ
  （fix-child の担当の、直す前に落ちる試験）。web は `Test Files 108 passed`・`Tests 777 passed`。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → 下の「health」。

## 引き継ぎ・提案

1. fix-child は `tree_units.rs` の試験の build の `fn is_held`（hook つき）をそのまま使う。この unit は `tree_units.rs` に触れていない。
2. `work_units.rs` は file の本体の行の閾値（2000）を超えている（基準 2040）。`commit_work_unit` の変更は行を増やさない形にした
   （`check-source-size.py` が基準より増えると落ちる）。後の unit も同じ制約を受ける。
