---
task: 01M9KX27182NFCEEGD255Q2S7H
unit: repro
status: done
completed: 2026-12-12
---
# WU repro: replan と統合の repair の競合で統合 WU の依存が消えることを、直す前に落ちる試験で示す

ADR-0079 付記（2026-12-10）11.（replan の競合、表の 16）の「残る隙間」は実在する。replan の読みと書きの間に daemon が段の統合の
repair を足すと、replan の後の統合 WU の `depends_on`・`spec.depends_on` から repair の key が消える。repair と統合を done にした後、
`task_core::stale_stage_integrations` は段を開き直す（統合をやり直す）と判定し、replay は統合 WU の `depends_on` と `spec_json` で
DB と食い違う。基準は `$CELERIS_WU_BASE`。この WU は production の振る舞いを変えていない（組み立て関数の移動だけ）。

## 実装前 brief

1. 根本原因: `task_ops::execution::plan_replan` は統合 WU の依存を、transaction の外で読んだ行（`current`）の `depends_on` から
   持ち越す（計画の key に無いものを足す）。`execution_plan_replan_tx` は依存を計画の欄として、その値で書く。読みの後に
   `add_integration_repair` が足した repair の key は外の行に無いので消える。症状は統合 WU の依存・段の開き直し・replay の差に出る。
2. 責務 owner: 依存の持ち越しの判定は `plan_replan`（task-ops）。直しは fix の WU が持つ。この WU は再現の試験だけを置く。
3. 既存の再利用先: 書き込みの口 `task_core::store::work_units_judge_node_tx` と `task_ops::decision::hold::judge_hold`、試験専用の
   hook `execution::AFTER_REPLAN_READ`、replay の検査（task-dispatch の `assert_replay_is_clean_but_repair` と同じ形）。
4. 選択肢: (A) 試験の中に repair の行の組み立てを写す。(B) dispatcher の組み立て closure を task-ops の pub 関数に移し、dispatcher と
   試験が同じ関数を同じ口に渡す。(B) を採った（同じ組み立てを二重に持たない。試験が production の組み立てを通る）。
5. 新しい状態・分岐・fallback・port: 無し（`integration_repair_build` は既存の closure の移動で、振る舞いを変えない）。
6. 撤去対象: dispatcher の `add_integration_repair` の中の組み立て closure（task-ops の関数に置き換えた）。
7. 不変条件: daemon が統合 WU に足した repair の依存は replan の後も残り、統合はその repair の done を待ち、統合の後に段を開き直さず、
   replay は repair の行の presence 以外で DB と一致する（`needed_before_hold_race_replan_integration_repair`。直した後に通る）。
   段の統合は段の非統合の行がすべて done になるまで始まらない（`settle_phase_waits_for_stage_integration_repair`）。

## 変えた file

- `crates/task-ops/src/execution/integration_repair.rs`（新規）: `integration_repair_build`。`add_integration_repair` の組み立て
  closure（`running` の統合 WU から `ready` の repair の行・`pending` の統合 WU・3 つの event を組む）を振る舞いを変えずに移した。
- `crates/task-ops/src/execution.rs`: `pub mod integration_repair;` と `#[cfg(test)] mod replan_repair_tests;` を足した。
- `crates/task-dispatch/src/dispatcher/phase_integration.rs`: `add_integration_repair` は `integration_repair_build` を
  `work_units_judge_node_tx(tx, task.id, &build, &judge_hold)` に渡す（closure を消した）。試験 hook `BEFORE_INTEGRATION_REPAIR_WRITE`
  の位置は変えていない。
- `crates/task-ops/src/execution/replan_repair_tests.rs`（新規）: `needed_before_hold_race_replan_integration_repair`。
- `crates/task-dispatch/src/execution_scheduler/tests.rs`: `settle_phase_waits_for_stage_integration_repair` を足した（段の repair の
  行を含む `settle_phase` の試験は無かった）。

変えていない（`git diff --stat $CELERIS_WU_BASE -- …` が空）: `race_tests.rs`・`replan_stale_tests.rs`・`tree_plan.rs`・`replay.rs`・
`crates/task-core/migrations/`・`crates/task-core/src/model/events.rs`。

## 試験の形

段 s1（leaf x）と段 s2（leaf y）の /3 の計画を人が採用する。x を done にし、s1 の統合 WU を `running` にする（この時点で replay は
一致する。試験が assert する）。人の replan（v2。s1 を残し y の objective だけを変える）の hook `AFTER_REPLAN_READ` の中で、
`integration_repair_build`（repair `repair-s1-1`、class `fmt`、reason `integration_check_failed`）を `work_units_judge_node_tx` +
`judge_hold` に渡して commit する。replan の後の統合 WU と repair の行を読み、試験が repair と統合 WU を done にしてから
`stale_stage_integrations` と replay を読む。観測を先に集め、assert の文に全部を入れてから (a) → (b) → (c) の順に assert する。
`newly_ready` は integrate の行を除くので使わない。

## 直す前の失敗（提出時の HEAD で実行）

command: `cargo nextest run -p task-ops --lib needed_before_hold_race_replan_integration_repair`

- exit 100（`1 test run: 0 passed, 1 failed`）。
- panicked at `crates/task-ops/src/execution/replan_repair_tests.rs:339:5`（assert (a)「the integration unit keeps the repair
  dependency added between plan_replan's read and its write」）。
- 消えた依存: replan の後の統合 WU `integrate-s1` は `status=Pending depends_on=["x"] spec.depends_on=["x"]`。hook の中では
  `depends_on` に `repair-s1-1` があった（hook の assert が通った）。repair の行 `repair-s1-1` は `status=Ready` のまま残る。
- `stale_stage_integrations`（repair と統合を done にした後）: `[("<統合 WU の id>", ["repair-s1-1"])]`（段 s1 を開き直す判定）。
- replay の差:
  - `replay::replay` の mismatches: 空。
  - `check_and_apply_execution` の work unit の差（`(key, field, replayed, stored)`）:
    - `("integrate-s1", "depends_on", "x,repair-s1-1", "x")`
    - `("integrate-s1", "spec_json", <spec.depends_on が ["x","repair-s1-1"]>, <spec.depends_on が ["x"]>)`（他の欄は同じ）
    - `("repair-s1-1", "presence", "<missing>", "present")`（replay が作らない既知の差。ADR-0079 R7-12。試験が許す差）
  - plans の差: 空。decisions の差: 空。

replay は `RepairScheduled` の後の依存を持つので、replan の後も `repair-s1-1` を依存に残す。DB だけが依存を失う。

ログ: run の成果物 `repro-before-fix.log`（同じ command の全出力）。

## 試験の assert が満たせることの確認（commit していない一時の変更）

同じ試験の `replan(` の直前に `run_hook(&AFTER_REPLAN_READ);` を入れ、repair を replan の読みの前に足す形（競合なし）にすると
`1 test run: 1 passed`（exit 0）。(a)・(b)・(c) は競合が無ければ通るので、失敗の原因は読みと書きの間の repair だけ。変更は戻した。

## 段の統合の開始（settle_phase）

`crates/task-dispatch/src/execution_scheduler/tests.rs` に段の repair の行を含む `settle_phase` の試験は無かったので
`settle_phase_waits_for_stage_integration_repair` を足した。統合 WU が repair に依存する形と、依存を失った形の両方で、repair が
`ready` の間は `Advance`、done にすると `Integrate("id-integrate-s1")`。production のままで通る。

command: `cargo nextest run -p task-dispatch --lib settle_phase_waits_for_stage_integration_repair needed_before_hold_integration_repair`
→ exit 0（`2 tests run: 2 passed`）。`needed_before_hold_integration_repair` は組み立て関数の移動の後も通る（振る舞いは不変）。

## 検査（提出時の HEAD で実行）

- `cargo nextest run -p task-dispatch -p task-ops --lib -E 'test(/repair/) | test(/needed_before_hold/) | test(/integration/) | test(/replan/)'`
  → exit 100、`295 tests run: 294 passed, 1 failed`。落ちたのは `needed_before_hold_race_replan_integration_repair`（意図した再現）だけ。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh` は WU の指示で走らせていない（closeout が提出時に走らせる）。
- 参考: `cargo clippy -p task-ops -p task-dispatch --tests -- -D warnings` は exit 101。誤りは 3 件で、どれもこの WU が触れていない
  file（`dispatcher/tests/goal_loop_impl_e2e.rs:1117`・`dispatcher/work_units.rs:21`・`dispatcher/tests/human_gates.rs:759`）にある。

## 未解決事項

- `needed_before_hold_race_replan_integration_repair` は fix の WU が直すまで落ちる（意図した状態。統合の段の test-affected.sh は
  fix と合わせた後に通る見込み。未確認）。
- 依存を失った統合 WU が、依存の昇格（`pending` → `ready`）で repair の done より先に `ready` になるかは、この試験では確かめていない
  （未確認）。`settle_phase` は段の非統合の行で統合の開始を決めるので、統合は repair の done まで始まらない（上の試験）。

## 提案

- fix の WU: 統合 WU の依存のうち計画の key に無いもの（daemon が足した repair）を、書き込みの transaction の中で読み直した行から
  持ち越す。直した後、この試験の (a)・(b)・(c) が通ること、replay の差が repair の presence だけになることを確かめる。
