---
title: goal-loop 5 識別実験 A（controller-holder、LLM 0、一時 DB と stub harness）
tasks: [01M948W2SXTVQHJQ8Z946QMG8G]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 5 識別実験 A（controller-holder）

完了日: 2026-12-06

親 goal-loop（戦略実行基盤の実用化）の子。戦略の文書 strategy/goal-loop/v2.json（子 1 の成果物、sha256 044dd292711899ed703285de1e576ac38153bd6a3086d52193d1fceb731ee96c）の候補 A の識別実験を 1 回行った。
結果の記録の正本は run の成果物 `goal-loop-exp-controller-holder.md`。同じ写しを [goal-loop-exp-a/goal-loop-exp-controller-holder.md](2026-12-06-goal-loop-exp-a/goal-loop-exp-controller-holder.md) に置いた。
基準は `git merge-base HEAD main`。試作の差分（成果物 `goal-loop-exp-controller-holder.patch`）は commit していない。この branch の差分は、この file と同じ名前の dir（事前の記録・入力・raw）だけ。

## 結論

- h-controller-holder は **support**。未達 3 入力（旧 v1・a9 C06・a9 C08）は 3/3 とも `pc/achieved` にならず、試行の上限の escalate で phase blocked になり、受信箱の行に理由と再開の条件が残った（人の答えで `pc/resume/question` が出て解けた）。合格の対照は 1/1 が `pc/achieved`。再起動 1 回後の効果の重複 0。`crates/task-core/migrations/` の差分 0 行、新しい表・列・phase の値 0。
- 閾値の外の弱点: 待ちの理由が grader の未達を書かない、未達の Outcome ごとに余分な root を 1 本起票する、人が答えても `pc/attempts-exhausted/waiting` が続く、v2.json の「checkpoint の replan」は通らなかった（strategy root でないので checkpoint が無い）。詳細は記録の §6。
- LLM の run 0、CoS の run 0。本番の DB・config・daemon・Roadmap に触れていない。

## 手順と証拠（提出時の HEAD で実行）

| 何 | 命令 | 結果 |
|---|---|---|
| 規則の版の固定（実験の前） | `sha256sum` の 4 file、`grader_input.py check-verdict` を子 3 の C08 の例に | [preregistration.md](2026-12-06-goal-loop-exp-a/preregistration.md)。C08 の例は exit 0・achieved false |
| 入力の準備 | `python3 -I <artifacts>/goal-loop-exp-a/prep_inputs.py --out <artifacts>/goal-loop-exp-a/inputs` | exit 0。check-bundle・check-verdict は C06・C08・対照とも exit 0、achieved は false・false・true。v1 は採点不能（判定なし）。[inputs/inputs.json](2026-12-06-goal-loop-exp-a/inputs/inputs.json) |
| 試作の TS bundle | control-ts の `buildBundle`（試作を当てた tree） | bundle_sha256 0ce9bbd6c570695a432ebea27352567344683a2ef28fd7e89268f69ca97c034d |
| 実験 | `cargo nextest run -p task-dispatch --lib goal_loop_exp_a_controller_holder`（`GOAL_LOOP_EXP_A_INPUTS`・`GOAL_LOOP_EXP_A_OUT`・`CELERIS_SCRIPT_BUNDLE_DIR`・`CELERIS_SCRIPT_REQUIRE_BUNDLE=1`） | exit 0、1 passed、11.45 秒。[raw/](2026-12-06-goal-loop-exp-a/raw/summary.txt) |
| 差分 | `git diff --stat $(git merge-base HEAD main) -- crates/task-core/migrations/`、patch の grep | 0 行、CREATE TABLE・ALTER TABLE・phase の新しい値 0 件 |
| 試作を戻す | `git restore`・`git apply --check <patch>` | 作業 tree は base と同じ、patch は base に当たる |

## 未解決事項

- strategy root の checkpoint の replan に grader の判定を入れる経路は試していない（未確認）。
- 人が `attempts_exhausted` に答えた後に次の行動が出ない（待ちが 24 時間ごとに続く）。本実装の前に、答えの意味（もう 1 回試す・replan・止める）を決める必要がある。
- grader の無い Outcome は到達しない（v1 は採点不能で fail-closed）。本番の Roadmap の o1〜o4 に決定的な採点器は無い。

## 提案

- v3 の起票（CoS）で候補 A を採るなら、本実装の範囲に次を入れる: escalate と wait の evidence_refs に grader の判定の artifact を入れる、grader 未達の done の root を次の試行の起票でなく replan（reason_code を grader 未達）に流す、到達の条件を Rust と TS の 2 か所から 1 か所に寄せる、判定を置く主体（reviewer 側か決定的な採点器）と snapshot が読む検査の範囲を決める。
