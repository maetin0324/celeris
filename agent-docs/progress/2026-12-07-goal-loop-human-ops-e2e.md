---
title: goal-loop human-ops-e2e（人の修正・採否が Web と同じ API から controller の tick と計画の実行に反映される E2E）
tasks: [01M985PAAG1T5AJKKCJXK0KR4Y]
status: done
updated: 2026-12-08
---
# goal-loop human-ops-e2e（人の修正・採否が Web と同じ API から controller の tick と計画の実行に反映される E2E）

完了日: 2026-12-08

## 結論
- `crates/celeris/tests/goal_loop_human_ops_e2e.rs` に接頭辞 `goal_loop_human_ops_e2e_` の試験を 4 本足した。4 本とも
  `CELERIS_SCRIPT_REQUIRE_BUNDLE=1`（bundle が使えないと SKIP でなく失敗）で SKIP なしで通る。
- 4 操作（Roadmap の修正・戦略の承認と却下・計画の決定の回答・controller の問いの待ちの解除）は、どれも task-api の router を
  人の token `human:web` で in-process に呼ぶ HTTP の経路（Web の button と同じ POST）から、本番の `build_dispatcher` の
  controller の tick と `Dispatcher::tick`（計画の実行）まで通る。再起動（`SqliteStore::open` と dispatcher の作り直し）の後の
  root の重複起票 0 を試験 1・2・4 で、unit の走り直し 0 を試験 3 で確かめる。LLM は呼ばない。本番の DB・config・daemon に触れない。
- 製品の code の変更は task-dispatch の feature `test-clock`（壁時計の差し替えと controller の tick の口。ADR
  [2026-12-07-goal-loop-human-ops-e2e-harness](../adr/2026-12-07-goal-loop-human-ops-e2e-harness.md)）だけ。試験を止める製品の
  不具合は無かった。overview と strategy gate の stale の判定の食い違いを 1 件見つけた（未解決 3。範囲外で直していない）。
- 段 e2e の統合は 1 回目に `celeris-campaign::dagbench_process` の止まり（この task の変更と無関係）で落ちた。修復の WorkUnit
  dagbench-stall は止まる順序を再現できず、code を直していない。2 回目の統合は同じ code で通った（経緯・未解決 2）。

## 試験と、守る不変条件・既存の試験で検出できない理由
試験は全部 `crates/celeris/tests/goal_loop_human_ops_e2e.rs`。土台は `crates/celeris/tests/support/human_ops.rs` の `HumanOpsWorld`。

1. `goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject`（WorkUnit harness）
   - 操作: CoS が `POST /api/v1/cos/operations` で Roadmap の版 2（`o1` を取り下げ `o2` を足す）を提案し、人が
     `POST …/roadmap/proposals/2/decide` で承認または却下する。
   - 不変条件: 承認なら次の controller の tick は版 2 の Outcome で判定し（`pc/outcome-open` の `launch_root` が `o2`）、起きた root は
     版 2 を写す。却下なら版 1 のまま（`GET …/roadmap` は版 1、判定は `o1`）。却下は human_epoch を進めないので、次の判定は人の
     `POST …/controller/wake` で求める。どちらも再起動の後の tick で root は 1 件のまま。
   - 既存の試験で検出できない理由: task-api の `authority_ledger_roadmap_*` は API と許可の判定だけで tick を通さない。
     `long_horizon_pilot_`・`project_controller_core_` は Roadmap を store に直接書き、人の token の検査、承認と同じ tx の
     human_epoch の前進、CoS の提案の経路を通さない。
2. `goal_loop_human_ops_e2e_strategy_approve_and_reject`（WorkUnit ops-strategy）
   - 操作: 戦略 review の task が出した決定 `strategy-approve-v<n>` に、人が `POST /api/v1/decisions/{id}/answer` で答える。
   - 不変条件: 回答の前と却下の後は、案件の `GET …/overview` に承認の版が無く（`needs_decision`）、その戦略を参照する CoS の
     `task.create`（欄 `strategy`。strategy gate）は `strategy_unapproved` で止まり task を作らない。承認の後は overview が v1 を
     `confirmed`・`approved_by = human:web` で出し、同じ起票が通る。v2 を人が承認した後は、v1 を参照する起票が `strategy_stale` で
     止まり、v2 の起票は通る。controller の tick は回答の前は判断を記録せず、回答の後は回答の human_epoch と wake
     （`decision_answered`・`human_changed`）で判断する。再起動の後の tick で起票は増えない。
   - 既存の試験で検出できない理由: task-api の `strategy_gate_*` は決定の回答を store の event に直接積み、人の token の回答の経路
     （`plan_answer` の live な節点の検査、回答と同じ tx の human_epoch の前進）、controller の tick、overview を通さない。
     `project_overview_*`（`crates/task-api/tests/project_overview.rs`）は人の回答の HTTP を通すが、実行の入口と tick を通さない。
3. `goal_loop_human_ops_e2e_decision_answer_releases_only_waiting_unit`（WorkUnit ops-decision）
   - 操作: 人が `POST /api/v1/tasks/{root}/execution/plan-gate` で計画を承認し、計画の決定 d1 に
     `POST /api/v1/decisions/{id}/answer` で答える。計画は本物の dispatcher が planner の run（worker の stub が `plan.json` を写す）
     から検証・採用する。
   - 不変条件: d1 を `needs_decisions` に持つ unit a だけが `blocked(decision)` から戻り、次の `Dispatcher::tick` から走る。d2 を待つ
     unit b は止まったまま（run 0、`DecisionAnswered` は d1 の 1 件だけ）。決定を待たない unit c は d1 の回答の前に done になる。
     再起動の後も b は止まり、a は走り直さない。
   - 既存の試験で検出できない理由: task-dispatch の `unanswered_decision_blocks_only_dependents_and_answers_flow_into_inputs` は回答を
     `task_ops::decision::answer` の直呼びで、計画の承認も直呼びで入れ、人の token の経路（`require_admin`・
     `publish::check_before_sign`・回答と同じ tx の human_epoch の前進）と本番の組み立て（`build_dispatcher`・config の
     `[execution]`・fake の harness の subprocess）を通さない。task-api の `tests/decisions.rs` は HTTP を通すが、dispatcher の tick と
     WorkUnit の run を通さない。
4. `goal_loop_human_ops_e2e_wait_release_survives_restart`（WorkUnit ops-wait）
   - 操作: root が failed で終わり、controller が `root_failed:<root>` を 1 回聞いて `blocked` で待つ。CoS が人の発言を引いて
     `POST …/authority/proposals` で次の試行の起票の許可を提案し、人が Web の「許可」と同じ `POST …/authority/grants`
     （`proposal_id` つき）か「却下」と同じ `POST …/authority/proposals/{p}/dismiss` で答える。
   - 不変条件: 許可なら次の tick で controller が `pc/resume/question`（根拠 `authority_answered`）で再開し、次の試行の root を
     1 本だけ起こす（`pc/root-ended/answered`）。却下なら再開（根拠 `question_dismissed`）するが、起票の許可が無いので root を
     起こさない（`pc/authority-required`）。どちらも同じ key の問いを再び出さない。再起動を 2 回はさみ、仮想時刻を 12 時間進めて
     tick を重ねても、root の数（許可 2・却下 1）、起票の判断、問いの key が増えない。
   - 既存の試験で検出できない理由: task-dispatch の `goal_loop_impl_e2e_a_root_failed_then_attempts_exhausted_answers_move_on`・
     `goal_loop_effects_root_failed_*` は人の答えを store に直接書き、人の token の検査、根拠の人の発言の確かめ、CoS の提案の受理、
     却下の経路（`dismiss` と同じ tx の human_epoch の前進）、本番の組み立てを通さない。却下の側はどの既存の試験も tick まで
     通していない。`project_controller_core_s7_infra_failure_waits` は問いを聞いて待つまでで、答えの後を見ない。task-api の
     `authority_ledger_*` は同じ HTTP を通すが tick と再開を通さない。検出力の確認: `project_resume.rs` の `authority_answered` の
     再開を一時的に無効にすると、この試験は許可の側で落ちた（WorkUnit ops-wait の記録。変更は戻した）。

## 土台（二重の harness を作らない）
- `HumanOpsWorld`（`crates/celeris/tests/support/human_ops.rs`）: 一時 dir の `SqliteStore`、本番の組み立ての API の router
  （`celeris::api_settings` → `ApiState::new` → `task_api::router`）を `human:web` の token と CoS の run の bearer で `oneshot` で
  呼ぶ。dispatcher は本番の `build_dispatcher` に control-ts の bundle（`support::script_compare`）の `TsProjectDecider` を入れる。
  `project_controller_e2e.rs` の `project_row`・Roadmap の承認・grader の行の作成は support に移し、`project_controller_e2e.rs` は
  それを呼ぶだけ（写しは無い）。
- 仮想時刻と controller の tick は feature `test-clock` の `task_dispatch::dispatcher::test_hooks::e2e` の自由関数
  （`set_wall_clock`・`tick_project_controller`・`set_stagnation_checked_at`。`Pilot::start_daemon` と同じ使い方）。feature は
  `crates/celeris/Cargo.toml` の `[dev-dependencies]` だけが有効にする（ADR D3）。API の handler は実時計で行を書くので、仮想時刻は
  実時計の 1 日前から始め、人・CoS の API を呼ぶたびに実時計の今まで進め、tick の前に 5 分進める（WorkUnit harness の記録）。

## WorkUnit の記録
- [clock-port](2026-12-07-goal-loop-human-ops-e2e/clock-port.md)（clock-port と作り直しの clock-port-r2）
- [harness](2026-12-07-goal-loop-human-ops-e2e/harness.md)
- [ops-strategy](2026-12-07-goal-loop-human-ops-e2e/ops-strategy.md)
- [ops-decision](2026-12-07-goal-loop-human-ops-e2e/ops-decision.md)
- [ops-wait](2026-12-07-goal-loop-human-ops-e2e/ops-wait.md)
- [dagbench-stall](2026-12-07-goal-loop-human-ops-e2e/dagbench-stall.md)

## 経緯
- clock-port: feature `test-clock` で `#[cfg(test)]` を `cfg(any(test, …))` に替えると、旧い検査器が隠していた `dispatcher.rs` の
  本体の行が数えられ、repo health の `source-size` と `size.responsibility-growth` の 4 件が fail になった。CoS の指示で split を
  試し、人の決定（clock-port-health-growth = fix-checker、clock-port-module-lines = test-feature-rule）で検査器の直しを別 task
  01M98GVHATZ4 が main に入れた。clock-port-r2 はその基点で作り直し、split を戻して残る module の論理行 +3 を消した。repo health は
  exit 0（fail 級 0）。profile・例外・検査器はこの task で変えていない。
- harness: 計画 v2 の check `cargo clippy -p celeris --tests -- -D warnings` が範囲外の既存 3 file の lint で落ち（exit 101）、
  計画 v3 で check を `cargo clippy -p celeris --test goal_loop_human_ops_e2e --test project_controller_e2e -- -D warnings` と
  `cargo clippy --workspace -- -D warnings` に絞った（未解決 1）。
- 段 e2e の統合（integrate-e2e）の 1 回目: test-affected の nextest 9082 件のうち
  `celeris-campaign::dagbench_process recovery_notice_continuation_celeris_after_wait` だけが FAIL（360.089 s。段
  `control_2_run_to_completion` が保険 240 秒で止まった）。Summary は `9082 tests run: 9081 passed (20 slow), 1 failed, 36 skipped`。
  計画 v4 で段 e2e に修復の WorkUnit dagbench-stall を足した。
- dagbench-stall: 単独の実行、control 1 の wait の確定を待ってからの kill、control 2 への SIGSTOP/SIGCONT（3 通り）、stdout の pipe、
  host の check slot の 5 つの仮説を試し、どれでも止まらなかった（単独で 6.77 s で pass など）。原因を特定できず、objective の指示
  どおり src と試験を変えていない（記録の status は blocked）。保険の延長・retries・`#[ignore]` もしていない。
- 段 e2e の統合の 2 回目: dagbench-stall の差分は記録だけなので、試験と code は 1 回目と同じ。test-affected の nextest は
  `9082 tests run: 9082 passed (10 slow), 36 skipped`、script bundle の SKIP 0 件、dagbench_process の check は 15 passed。
  2 回目の合格は止まりの直しによるものではない。

## 変更（commit の件名。integrate・merge の commit を除く）
- `goal-loop human-ops-e2e clock-port: task-dispatch の feature test-clock で壁時計と controller の tick を crate の外へ出す`
- `goal-loop human-ops-e2e clock-port: 進捗に test-affected の health の結果と数え方の差を書く`
- `goal-loop human-ops-e2e clock-port: TestHooks と E2E の口を dispatcher/tests/hooks.rs に戻し、ADR 2026-11-11 の付記を取り消す`
- `goal-loop human-ops-e2e clock-port: 壁時計の 1 本化をやめて cfg だけを替え、ADR と進捗に health の数え方の未解決を書く`
- `goal-loop human-ops-e2e clock-port: Dispatcher::new と設定の setter を dispatcher/setup.rs へ移し、E2E の口を自由関数 test_clock にする`
- `goal-loop human-ops-e2e clock-port: ADR と進捗を setup.rs への移動・自由関数の口・残る health の 2 件に合わせる`
- `goal-loop human-ops-e2e clock-port: 進捗と ADR の health の指摘を hash でなく指標の名前で書く`
- `goal-loop human-ops-e2e clock-port: 検査器の数え方を直したときの health の実測と、残る module の論理行の決定を進捗に書く`
- `goal-loop human-ops-e2e clock-port-r2: 旧 WU clock-port の成果（ADR・feature test-clock・setup.rs・hooks.rs・進捗）を取り込む`
- `goal-loop human-ops-e2e clock-port-r2: setup.rs の split を戻し test_hooks を pub mod にして dispatcher の module の論理行の +3 を消す`
- `goal-loop human-ops-e2e clock-port-r2: 進捗に test-affected と範囲の確認の結果を書く`
- `goal-loop human-ops-e2e harness: crates/celeris/tests の人の操作の E2E の土台と試験 1（Roadmap の修正の承認・却下）`
- `goal-loop human-ops-e2e harness: 進捗に clippy と test-affected の結果を書く`
- `goal-loop human-ops-e2e harness: 進捗に check 2 が範囲外の既存 3 file の clippy で落ちることと計画の直しの提案を書く`
- `goal-loop human-ops-e2e harness: 計画 v3 の check の結果を進捗に書き、status を done にする`
- `goal-loop human-ops-e2e ops-strategy: 試験 2（戦略の承認・却下・stale が overview と CoS の起票の strategy gate と controller の tick に反映される）`
- `goal-loop human-ops-e2e ops-decision: 試験 3（計画の決定に人が API で答えると needs_decisions の unit だけが本物の Dispatcher::tick で動く）`
- `goal-loop human-ops-e2e ops-decision: 進捗に test-affected の結果を書く`
- `goal-loop human-ops-e2e ops-wait: 試験 4（controller の root_failed の問いに人が Web と同じ authority の POST で許可・却下すると次の tick で再開し、同じ問いを聞き直さず、再起動の後も重複起票 0）`
- `goal-loop human-ops-e2e ops-wait: 進捗に test-affected の結果を書く`
- `goal-loop human-ops-e2e dagbench-stall: 止まる順序の調べ（再現できず。試したこと・未確認の事項・提案）`
- `goal-loop human-ops-e2e closeout: architecture-map の goal-loop の E2E の行に人の操作の E2E を足し、task の進捗をまとめる`
- `goal-loop human-ops-e2e closeout: 進捗に提出時の HEAD の検査の結果を書く`

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）
closeout の run で、この進捗と architecture-map の commit の後に実行した（この節の追記は文書だけで、試験の対象は変わらない）。
- `CELERIS_WU_BASE= bash scripts/dev/test-affected.sh`（基準を `git merge-base HEAD main` にした。`Cargo.lock` の変更で全 crate が
  対象。`timeout 2000` を付けた）→ exit 0、所要 約 22 分。nextest `9082 tests run: 9082 passed (22 slow), 36 skipped`、
  script bundle の SKIP 0 件、repo-health は verdict=pass（fail 級 0・new 0・worsened 0）、`repo_health_gate: all checks passed`、
  web の unit は vitest 777 passed・node --test 110 pass・0 fail、control-ts の unit は vitest 167 passed・node --test 47 pass・0 fail、
  ts-verify 20 passed。`celeris-campaign::dagbench_process` の止まりは今回は起きなかった。
- `bash scripts/dev/test-affected.sh`（WorkUnit の基準 `$CELERIS_WU_BASE`。差分は文書だけ）→ exit 0、
  「試験対象の変更なし（docs のみ等）」、repo-health は verdict=pass。
- `CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p celeris --test goal_loop_human_ops_e2e --test project_controller_e2e --no-fail-fast`
  → exit 0、`17 tests run: 17 passed, 0 skipped`（`goal_loop_human_ops_e2e_` の 4 本と `project_controller_e2e` の 13 本）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo clippy -p celeris --test goal_loop_human_ops_e2e --test project_controller_e2e -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- 文書の検査: `python3 scripts/dev/check-architecture-map.py` → exit 0（1158 件の path を確認）、
  `sh scripts/dev/check-doc-links.sh docs/architecture-map.md agent-docs/progress/2026-12-07-goal-loop-human-ops-e2e.md agent-docs/progress/2026-12-07-goal-loop-human-ops-e2e`
  → ok、`sh scripts/dev/progress-index.sh --check` → ok。
- 未解決 1 の確認: `cargo clippy -p celeris --tests -- -D warnings` → exit 101（`model_discovery/tests.rs:67` と
  `tests/ops_r1_measure.rs:38` の `empty line after doc comment`。cargo は失敗した unit で止まるので 3 つ目は出ない）、
  `cargo clippy -p celeris --test cap_probe_real_daemon -- -D warnings` → exit 101（`tests/cap_probe_real_daemon.rs:72`）。
- 段 e2e の統合の check の log（`<workspace>/integration-checks/integrate-e2e/`）: 1 回目の test-affected は
  `9082 tests run: 9081 passed (20 slow), 1 failed, 36 skipped`（FAIL は dagbench_process の 1 件）、2 回目は
  `9082 tests run: 9082 passed (10 slow), 36 skipped`・script bundle の SKIP 0 件。2 回とも `goal_loop_human_ops_e2e` と
  `project_controller_e2e` の check は `17 tests run: 17 passed, 0 skipped`。

## 未解決
1. `cargo clippy -p celeris --tests -- -D warnings` は、この task が触っていない既存の 3 file の
   `clippy::empty_line_after_doc_comments`（doc comment の直後が空行で、item に付いていない）で落ちる。3 file は main と同じ内容で、
   main でも同じ理由で落ちる。範囲外なので直していない。release gate の clippy（`cargo clippy --workspace -- -D warnings`）は
   試験 target を検査しないので通る。
   - `crates/celeris/src/model_discovery/tests.rs` 67 行目
   - `crates/celeris/tests/cap_probe_real_daemon.rs` 72 行目
   - `crates/celeris/tests/ops_r1_measure.rs` 38 行目
2. `celeris-campaign::dagbench_process recovery_notice_continuation_celeris_after_wait` は、全 crate の test-affected の並走の中で
   段 `control_2_run_to_completion`（保険 240 秒）で止まることがある。この task では段 e2e の統合の 1 回目で起きた。単独・SIGSTOP の
   下では再現せず、原因（drive のループが終わらない・どこかの呼び出しで塞がる・runtime の後始末で塞がる、のどれか）は未確認。
   統合の check の環境に `DAGBENCH_PROCESS_RAW_DIR` が無いので raw が残っていない。
3. overview と strategy gate の stale の判定が食い違う（範囲外の `crates/task-ops/src/project_overview.rs`）。overview の承認戦略は
   系列（文書を作った task × `strategy_id`）ごとに最新の承認の版を数えるので、v2 を別の review の task で出して人が承認しても、
   v1 の系列は `confirmed`・`stale = []` のまま残る。strategy gate は同じ案件・同じ `strategy_id` の人の承認の最大の版を使うので、
   v1 の起票は `strategy_stale` で止まる。人は overview で v1 と v2 の両方を「承認済み」と読む。試験 2 はこの挙動を主張していない。
4. `cargo clippy -p task-dispatch --all-targets -- -D warnings` は、既存の試験 file `dispatcher/tests/goal_loop_impl_e2e.rs` の
   deprecated の `time::format_description::parse` などで落ちる（WorkUnit clock-port の記録）。この task はその file を変えていない。

## 提案
1. 未解決 1 は別の小さな task で直す。3 file の該当行の `///` を `//` に変える（振る舞いは変わらない）。WorkUnit harness の run 2 で
   3 行を変えると `cargo clippy -p celeris --tests -- -D warnings` が exit 0 になることを確かめ、変更は戻した。
2. 未解決 2 は別 task で扱う。先に統合の check の環境で `DAGBENCH_PROCESS_RAW_DIR` を設定して raw（`notice.jsonl`・`worker.jsonl`・
   `celeris.db`）を残し、保険が切れたときにその path を panic の文に出す（試験の側だけの変更）。raw から止まった枝を判定し、その
   順序に試験専用の遅延フックを置いて決定的に再現してから owner（`crates/campaign/src/dagbench/celeris_side.rs` の
   `CelerisSide::drive` など）を直す。詳しくは WorkUnit dagbench-stall の記録の提案。
3. 未解決 3 は別 task で扱う。overview の `strategy_series` の stale の判定に、strategy gate と同じ「同じ案件・同じ `strategy_id` の
   人の承認の最大の版」を渡す（同じ規則を 2 か所で別に数えない）。直したら、試験 2 の stale の段で v1 の系列が `contradicted` に
   なることを足して確かめる。
