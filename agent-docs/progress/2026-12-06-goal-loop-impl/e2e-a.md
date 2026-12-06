---
task: 01M94RJWH9PB5WQJCKZ2NXWCDQ
unit: e2e-a
status: running
---
# WU e2e-a: 本物の tick の E2E（前半）

ADR [2026-12-06-goal-loop-controller-holder](../../adr/2026-12-06-goal-loop-controller-holder.md) D7 の前半。途中の記録（run 1 の区切り）。

## 置いたもの
- 試験 `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs`（`long_horizon_pilot.rs` の子 mod。接頭辞 `goal_loop_impl_e2e_a_`）。
- 走らせ方 `scripts/dev/goal-loop-impl/run-e2e.sh <raw_dir> <filter>`（buildBundle で bundle を $TMPDIR に作り、
  `CELERIS_SCRIPT_BUNDLE_DIR`・`CELERIS_SCRIPT_REQUIRE_BUNDLE=1` で流す。bundle が無い・0 件・SKIP・失敗は exit 1）。
- raw `raw/e2e-a/`（e2e.jsonl・nextest.log・bundle_sha256.txt・started_at.txt・finished_at.txt）。

## 入力ごとの結果（run 1、`bash scripts/dev/goal-loop-impl/run-e2e.sh "$TMPDIR/e2e-a" goal_loop_impl_e2e_a_` → 4 passed）

| 入力 | grader（本物の final review の check-verdict） | 規則の列 | phase | 問いの key | 重複 |
|---|---|---|---|---|---|
| 旧 v1 | 判定なし | pc/outcome-open → pc/no-grader | blocked | `no_grader:o1:<root>` | 0 |
| C06 | not_reached（o1・o2、verdict_not_achieved） | pc/outcome-open → pc/grader-not-reached → 答え → pc/resume/question → pc/answered/replan → pc/answered/waiting | waiting | `grader_not_reached:c06:d14ce24f7355990f` | 0 |
| C08 | not_reached（o1〜o4） | pc/outcome-open → pc/grader-not-reached | blocked | `grader_not_reached:c08:907a15393c2699b8` | 0 |
| 対照 | reached | pc/outcome-open → pc/reach-record → 人の記録 → pc/resume/question → pc/achieved | achieved | `reach_record:c08:bd4167aa09dbb03f` | 0 |

- どの入力も root は 1 本（余分な試行 0）、再起動 2 回（`SqliteStore::open` で開き直し dispatcher を作り直す）の後で root key・escalate の key・受信箱の行・CoS 入力の重複 0、
  controller の Roadmap の reached 0。対照の reached は人の記録 1 件だけ。
- 受信箱の行に root の id・判定の sha256 の先頭 16 桁・`not_reached`・`not_reached` の受け入れ条件の id・次の行動（「試行は重ねない」）がある。v1 は「grader の判定が無い」と記録の API の path。

## 入力の扱い（試験の中の変換。grader の版・規則は変えていない）
- 実験 A の束の `goal.outcome_id` は case の名前（`C06`・`C08`）で、Celeris の Outcome の id の形（`[a-z0-9_-]{1,32}`）に合わず、Roadmap が受けない。
  試験は束の `goal.outcome_id` だけを小文字にし、判定の `bundle_sha256` を付け直す（受け入れ条件・出典・items は変えない）。
- 対照の束は出典の成果物を実験 A の run の成果物 dir（絶対 path）で指す。repo の写し `inputs/control-C08-tree-out/` の相対 path に置き換え（中身の sha256 が同じことを試験が確かめる）、判定の `bundle_sha256` を付け直す。
- grader の入力の案件は primary repo を repo の根にし、controller の root が repo を継ぐ（check-verdict の `--root` が repo の作業ツリーになり、code の出典の blob を読める）。取り込みは台本の `IntegrationMerged`。

## 残り（次の run）
- (d) の残りの 4 種の key（attempts_exhausted・root_failed・no_progress・r1_stall）の答えの試験。root が落ち続ける場面は CoS の待ち（`pc/review-failed/waiting`）を越えるまで仮想時刻を流す必要がある（run 1 の 16 時間では試行が進まなかった）。
- 提出時の HEAD で test-affected・clippy・fmt。
