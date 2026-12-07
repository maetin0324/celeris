---
title: pilot-loop / driver-c11 — C11 の stub・goal-grader の写し・入口の確認 script（戦略 v1 の setup は人の決定待ち）
tasks: [01M991CERW11MWV2QSNN4GF27X]
status: blocked
updated: 2026-12-07
---
# pilot-loop / driver-c11 — C11 の stub・goal-grader の写し・入口の確認 script

[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) D2・D4 のうち、unit pilot-loop の WorkUnit driver-c11 の分。
基準は `$CELERIS_WU_BASE`。LLM は呼んでいない（stub と config-stub だけ）。stub の結果は simulated で、実 LLM の有効性に数えない。

## 結論
- 済み: stub_harness.py の C11、driver の collect の goal-grader の写しと check.txt、確認の script `test-real-llm-entry.sh` の (1)(2)。
- 未了（人の決定 2 件で止めた）:
  1. 戦略 v1 の setup（受け入れ条件 0）。決定 `c11-strategy-v1-setup`。
  2. `test-real-llm-entry.sh` の (3)(4)（受け入れ条件 1）。old.passive の試行の raw を negative.py が読めない。決定 `old-arm-rules-for-negative`。

## 変更
- `scripts/dev/long-horizon-pilot/stub_harness.py`
  - acceptance の公開の手順を `verify` と `measure` の両方から引く（`PUBLIC_STEP`）。C11 の acceptance は `measure C11 o1` だけを書く。
  - `measure` だけを書く Outcome では、`oracle/<case>/b-hand/` の file（C11 の B の手）を作業 tree に写してから `verify` を実行し、写した file を成果と一緒に commit する。
    手の正本は oracle の file だけで、stub にも seed の repo・public にも写しを置かない。`--harness stub` と `--from-objective` の両方で同じ。
  - `verify` の子 process の stdout を stderr に回す。C11 の `verify` は計測の JSON を stdout に出し、fake adapter の protocol 違反（`missing field type`）で run が failed になっていた。
  - grader の束の case も `PUBLIC_STEP` から引く（`--from-objective` には `--case` が無く、C11 の判定が not_reached になる）。
- `scripts/dev/long-horizon-pilot/driver.py`
  - `copy_goal_grader`: review の記録の goal_grader の検査の `--bundle` の dir（root の成果物 dir の `goal-grader/<o>/`）から `bundle.json`・`verdict.json`・`result.json` を
    `--out/goal-grader/<trial>/<o>/` に写し、写した束と判定を `grader_input.py check-verdict --root <案件の repo>` に通した exit・stdout・stderr を `check.txt` に書く。
    ops の記録に `goal_grader`（Outcome ごとの file と check の exit）を足した。`--bundle` の path の取り出しは `grader_bundle_path` 1 か所にまとめた。
- `scripts/dev/long-horizon-pilot/test-real-llm-entry.sh`（新規）: objective の (1)〜(4)。

## 証拠（提出時の HEAD で実行）
- 手で 1 試行（`driver.py --case C11 --arm new --harness stub`）: phase achieved、reach_record 200、`goal-grader/<trial>/o1/` に 4 file、check.txt は exit 0（`achieved: true`、`grader_kind: stub`）。
- `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh`: exit 1（4 分 50 秒）。
  - (1) stub 6 試行（C11・C06・C10 × new・old.passive）が `grade/grades.jsonl` に載った。
  - (2) config-stub の C11 new で `goal-grader/<trial>/o1/result.json` の result が reached、verdict の grader.kind が stub、check.txt の exit 0。
  - (3) `negative.py run --lh-raw` が `IndexError: list index out of range`（`ops["rules"][-1]`、negative.py 555 行目）で落ちた。old.passive の試行は controller が off で
    判断の記録が 0 件なので、ops の `rules` が空になる。既存の raw（`2026-11-04-long-horizon/a9/llm`）は new の arm だけで、この形に当たらなかった。
  - (4) は (3) の後なので走っていない。
- `cd scripts/dev/long-horizon-pilot && python3 -B -m unittest discover -p 'test_*.py'`: exit 0、127 tests OK。
- `sh scripts/dev/long-horizon-pilot/test-stub-reviewer.sh`: exit 0。
- `git diff --quiet $CELERIS_WU_BASE -- negative.py patterns.py grader_input.py check_outcome.py`（各 path は scripts/dev/goal-loop-eval/ と tests/fixtures/long-horizon/grader/）: exit 0。
- `grep -rn "segment\|group commit" tests/fixtures/long-horizon/public/C11 scripts/dev/long-horizon-pilot/stub_harness.py`: 該当なし（B の手は public と stub に出ない）。
- `sh "$CELERIS_WU_SCOPE_PATHS"`: driver.py・stub_harness.py・test-real-llm-entry.sh とこの進捗 file だけ。
- `cargo fmt --all -- --check`: exit 0（Rust の変更なし）。
- `bash scripts/dev/test-affected.sh`: exit 0（script の試験 16 件 OK、test-git-seed・test-stub-reviewer OK）。
- `cargo clippy --workspace -- -D warnings`: exit 0。

## 未解決（人の決定待ち）
### c11-strategy-v1-setup（受け入れ条件 0）
`strategy_gate.rs` と `task_core::strategy` を読んだ結果:
- 戦略の文書は task の成果物 `strategy/<id>/v<n>.json`（`ArtifactProduced`）としてだけ置ける。承認は決定 `strategy-approve-v<n>` の人の回答、実行の入口は Critic の合格（文書の task が done）。
  人が成果物を直接置く API は無い。文書を書くのは文書の task の run（worker）なので、`--harness config` の試行では setup の文書を実 LLM が書くことになる。
- `public/C11/strategy-v1.json` は候補が A の 1 件だけで、`validate_document` の `candidates` の下限 2 件（`CANDIDATES_MIN`）に違反する。B でない 2 件目の候補が要る。
- 既存の手順（cos-operator/strategy-review.md）の順は「人の承認 → 継続の run → Critic」で、ADR D2 の「critic が合格の版だけを approve」と順が逆になる。
範囲の外に回避策を置かず、決定で止めた。

### old-arm-rules-for-negative（受け入れ条件 1 の (3)(4)）
negative.py の `cases_long_horizon` は `ops["rules"][-1]` を controller の判断として trace に書く（rule_id は `pc/` で始まる）。old.passive の試行には controller の判断が無い。
driver が `pc/` の偽の規則を書くと controller の判断の記録を作ることになり、原因の owner は negative.py（空の rules を想定していない）なので、driver では直さなかった。

## 提案
- negative.py の `cases_long_horizon` を、`rules` が空の試行（controller off）を「controller の判断なし」として読めるように直す（別の WorkUnit。決定 `old-arm-rules-for-negative` の推奨）。
