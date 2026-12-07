---
title: goal-loop repair-decider adr（決定器の契約の修復の ADR 付記）
tasks: [01M96295SEVE35Z63P2KTP70HS]
status: done
updated: 2026-12-06
---
# goal-loop repair-decider adr（WorkUnit adr）

完了日: 2026-12-06

## 結論
- [ADR 2026-12-06-goal-loop-controller-holder](../../adr/2026-12-06-goal-loop-controller-holder.md) の末尾に
  付記「決定器の契約の修復」（R1〜R3）を足した。実装はしていない（unit ts-decider・snapshot-shape・effects-e2e が実装する）。
- R1: failed の root は、controller の root の review 不合格を除き、取消と同じ `root_failed:<root>` の問い（`pc/root-ended`）に進める。
  TS の `pc/infra-wait` と `POLICY.infraBackoffSecs` を撤去する。Rust の `failure_class` の導出は変えない。
- R2: 規則 7（`pc/root-in-flight`）が規則 9 の全分岐より先に当たる今の順を契約にした。
- R3: `SnapshotDecision.outcome_id` を型・構築 10 か所（7 file）・TS の型・fixture から撤去する。DB の列・migration は変えない。
- [ADR 2026-11-04-project-controller](../../adr/2026-11-04-project-controller.md) の末尾に、この付記を指す付記を 1 行足した
  （A2 の E2E の表の `s7_infra` が基盤の失敗で `wait` を書いていたため）。本文の行は消していない。

## 受け入れ条件ごとの証拠
- 条件 0（付記が (1)(2)(3) の決定・理由・却下した案・撤去・試験名を書いている）: 付記の R1・R2・R3 の節。試験名は
  TS `goal_loop_failed_root_asks_root_failed_once`・`goal_loop_root_in_flight_precedes_no_grader`、Rust の効果の単体
  `goal_loop_effects_failed_root_question_once`（接頭辞 `goal_loop_effects_`）、E2E `goal_loop_impl_e2e_b_root_run_failed_keeps_outcome_open`。
  R3 は新しい試験を足さず、既存の `script_fixtures_project_controller_match_committed_fixture` と snapshot-shape の check の grep で確かめる。
- 条件 1（Failed が終端で dispatcher が再試行しない根拠の行）: 付記の R1 の「根拠」。`crates/task-core/src/model.rs:83`、
  `crates/task-core/src/transition.rs` の 72-77（`InfraRequeue`）・239-252（`retry_or_fail`）・260-280（`Cancel`）・294-305（`Requeue`/`InfraRequeue`）・
  364-386（`Rereview`）・388-398（`Reopen`）・461-477（`WorkerError`）・479-485（`LeaseExpired`）・499-505（`ReviewFail`）・630-640（`BrowserFail`）・
  665-678（`TokenBudgetExhausted`）。`Failed` を元にする遷移は `grep -n 'Status::Failed' crates/task-core/src/transition.rs` の 266・365・389 行の 3 つだけと確かめた。
  `Reopen` の呼び元は `grep -rn 'Trigger::Reopen' crates` で確かめた（人の API・コメント・chat の override・`task_unblocks` の発火・配送（部署内の取り込み・リリース検証）の差し戻し）。
- 条件 2（他の ADR の infra の待ちの記述に付記）: `grep -rn 'infra' agent-docs/adr/*.md docs/ops/project-controller.md` で、controller の
  基盤の失敗の待ちを書くのは ADR 2026-11-04-project-controller の 352 行（`s7_infra` → `wait`）だけだった。同 ADR の末尾に付記を 1 行足した。
  ADR-0079 D9 の基盤の失敗は木の子の作り直しで root に働かないため変えていない。`docs/ops/project-controller.md` に infra の待ちの記述は無い。

## 後の訂正（unit repair-1）
- 上の「構築 10 か所（7 file）」・Rust の効果の単体の名前 `goal_loop_effects_failed_root_question_once`・E2E の置き場所 `goal_loop_impl_e2e.rs`・
  「s7 の試験は ts-decider が直す」は、実装の後に final review が付記と実装の食い違いとして挙げた。unit repair-1 が付記を実装に合わせて
  直した（構築 8 か所（7 file）、効果の単体 2 件、E2E は `goal_loop_impl_e2e_worker_fail.rs`、s7 の置き換えは snapshot-shape）。
  記録は [repair-1.md](repair-1.md)。この節より上は adr の unit の時点の記録のまま残す。

## 後続の unit への申し送り
- ts-decider: TS の試験 `waits with backoff after an infrastructure failure`（`control-ts/src/domains/project_controller.test.ts`）と、
  Rust の `crates/celeris/tests/project_controller_e2e.rs` の `project_controller_core_s7_infra_failure_waits`（`wait`・1800 秒を確かめる）は
  `pc/infra-wait` の契約の試験で、TS の変更と同じ変更で置き換える必要がある。後者を残すと test-affected の celeris の試験が落ちる。
- snapshot-shape: TS の `parseInput` は `decisions` の要素の欄を検査しないので、TS の型に `outcome_id` が残っても試験は落ちない。check に grep を置く。

## 検査（提出時の HEAD で実行）
- 変更は文書だけ（`agent-docs/adr/` の 2 file と、この記録）。基準は `$CELERIS_WU_BASE`。
- `bash scripts/dev/test-affected.sh`: exit 0。repo-health verdict=pass（new 0・worsened 0、doc.links・adr.numbers・progress.index・human-text が pass）。
  「試験対象の変更なし（docs のみ等）」。
- `cargo fmt --all -- --check`: exit 0。
- `cargo clippy --workspace -- -D warnings`: exit 0。
- `sh scripts/dev/progress-index.sh --check`: ok（exit 0）。
- `sh "$CELERIS_WU_SCOPE_PATHS"`: 変更 path は上の 3 file だけ。

## 未解決
- なし（実装は後続の unit）。

## 提案
- なし。
