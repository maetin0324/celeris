---
title: trial-cos-cap — 試行の daemon の CoS 入力の 1 日の上限を driver が書き、stub の 9b の経路を end=achieved まで通す
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-10
completed: 2026-12-10
---
# trial-cos-cap（WU）

完了日: 2026-12-10

基準は `$CELERIS_WU_BASE`。実 LLM（`--harness config`）は流していない。本番に触れていない。controller の規則・control-ts・crates・C11 の fixtures・
`approval-item5.json`・`pilot_gate.py`・`check_outcome.py`・評価器の prompt は変えていない。設計は
[ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) の付記 2026-12-10（unit trial-cos-cap）。

## 結論
- `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <out>` は **exit 0**。`end=achieved`、rules に `pc/review-failed/strategy-next` があり
  `pc/guard/budget` が無い。[standin-e2e.md](standin-e2e.md) の未解決 1（`budget:cos_inputs` の止まり）はこの unit で直った。
- 直し: `driver.py` の引数 `--max-cos-inputs-per-day`（既定 30）を、試行の daemon の `[project_controller.budget]` の `max_cos_inputs_per_day` に書く。

## 実装前 brief
1. 根本原因: 予算の guard `task_ops::project_budget::exceeded` は案件の CoS の chat run の起動数（`chat_starts`）を `max_cos_inputs_per_day` と比べる。
   試行の daemon の config（`driver.py` の `write_config`）はこの欄を書かず、daemon の既定の 10 になる。9b の経路の stub の試行は CoS の chat run が 10 件
   （受信箱の一次対応 6・root の完了の要約 2・controller の CoS 入力 2）で、試行 2 の root の到達の直後に `pc/guard/budget`（`budget:cos_inputs`）で止まる。
   症状は raw の `end=blocked` と rules の `pc/guard/budget`。
2. 責務 owner: 試行の daemon の config を書く `driver.py` の `write_config` と、試行の上限を受ける driver の引数。
3. 既存の再利用先: 同じ表の `--max-roots-per-day`・`--max-usd-per-day` の形。試験は `test_pilot_gate.py` の `SetupRates` の helper（driver.Trial を作り
   config.toml を tomllib で読む）。
4. 選択肢: (a) driver の引数で試行の daemon の上限を書く（採用。objective の指定。試行の一時 daemon だけが変わる）。(b) guard の `chat_starts` の数え方を crates で
   変える（本番の controller の判断が変わる。path class `budget`。範囲外）。(c) launcher が値を渡す（driver の既定で足り、launcher を変える理由が無い）。
5. 新しい状態・分岐・fallback・port: driver の引数 1 つ。分岐・fallback は無し。引数を取り出すため `main` の argparse を `arg_parser()` に切り出した（試験が既定値を読む）。
6. 撤去対象: 無し（runbook の確認 1 の最後の項の「今の止まり」の文を、この直しの文に置き換えた）。
7. 不変条件: 試行の daemon の config の `[project_controller.budget]` の `max_cos_inputs_per_day` は引数の値（既定 30）で、`max_roots_per_day`（既定 10）・
   `max_usd_per_day`（引数）は今までどおり、表の欄はこの 3 つだけ。試験 `test_pilot_gate.py` の `test_trial_budget_` が確かめる。

## 変更
- `goal-loop trial-cos-cap: 試行の daemon の CoS 入力の 1 日の上限を driver の --max-cos-inputs-per-day（既定 30）で書く、ADR 付記・runbook・記録`
  - `scripts/dev/long-horizon-pilot/driver.py`: 引数 `--max-cos-inputs-per-day`（int、既定 30）、`write_config` の `[project_controller.budget]` に
    `max_cos_inputs_per_day`、`main` の argparse を `arg_parser()` に切り出した（`main` の挙動は同じ）。
  - `scripts/dev/long-horizon-pilot/test_pilot_gate.py`: class `TrialBudget`（`test_trial_budget_cos_inputs_default_is_30`・
    `test_trial_budget_cos_inputs_follows_the_argument`）。`SetupRates` と共有の helper を `TrialConfigCase` に移し、引数を `driver.arg_parser()` で組む
    （`types.SimpleNamespace` をやめた。足した引数が既定値で入る）。
    - 守る不変条件: 上の brief の 7。
    - 既存の試験で検出できなかった理由: `SetupRates` は config の `[budget_rates]` と route だけを読み、`[project_controller.budget]` を読む試験は無かった。
      `test-strategy-pivot-stub.sh` は daemon と cargo の build を伴い、止まりを `end=blocked` としてしか示さない。
    - 直す前の driver で落ちること: 作業 tree の写し（`$TMPDIR` の下）で driver.py を直す前の形（`arg_parser()` の切り出しだけ残し、引数と欄を外す）にして
      `python3 -I <写し>/test_pilot_gate.py TrialBudget SetupRates` を流すと exit 1（`test_trial_budget_cos_inputs_default_is_30` が `AssertionError: None != 30`、
      `…_follows_the_argument` が未知の引数で ERROR、`SetupRates` の 7 件は OK）。
  - ADR の付記 2026-12-10（unit trial-cos-cap）、runbook の節『pivot の再試行』の確認 1 の最後の項、この記録、[standin-e2e.md](standin-e2e.md) の未解決 1 と status。
  - 上限と費用の累計の数値（13.4151262 USD・46.5848738 USD・12 USD）は変えていない。

## 証拠（提出時の HEAD で実行。秒は command の壁時計）
`<artifacts>` は run の成果物 dir（`/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/wu/trial-cos-cap/artifacts`）。

| 条件 | command | 結果 |
|---|---|---|
| 0 | `python3 -I scripts/dev/long-horizon-pilot/test_pilot_gate.py` | exit 0、0.1 秒。42 件 OK（`TrialBudget` 2 件を含む） |
| 1 | `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <artifacts>/pivot-stub-t1` | **exit 0**、202 秒。`end=achieved phase=achieved roots=failed,done wall=130 goal_grader=o1:reached`。最後の行 `test-strategy-pivot-stub: OK` |
| 2 | `bash scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh <artifacts>/root-stub-t1` | exit 0、51 秒。`end=achieved`、rules `['pc/outcome-open', 'pc/reach-record', 'pc/resume/question', 'pc/achieved']`、o1 reached |
| 2 | `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh` | exit 0、317 秒。最後の行 `test-real-llm-entry: OK` |
| 2 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py` | exit 0、3.4 秒（16 件 OK） |
| 2 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_usage.py` | exit 0、4.0 秒（37 件 OK） |
| 2 | `python3 -I scripts/dev/long-horizon-pilot/test_pilot_gate.py` | 条件 0 の行と同じ |

`test-strategy-pivot-stub.sh` の raw（`<artifacts>/pivot-stub-t1/ops/<trial>.json`）:
- rules: `['pc/outcome-open', 'pc/review-failed/strategy-replan', 'pc/checkpoint/evaluate', 'pc/checkpoint/act', 'pc/review-failed/strategy-next', 'pc/reach-record', 'pc/resume/question', 'pc/achieved']`
  （`pc/guard/budget`・`pc/review-failed/retry`・`pc/no-progress` は無い）。
- 試行 1 の root の判定: criterion 0 は `not evaluated: a deterministic check failed`、criterion 1（command check `measure C11 o1 && check C11 o1`）は不合格。
- 試行 2 の root が現れたのは 118.5 秒（`strategy_v2` の 87.9 秒の後）。
- facts の `invocations` の role は cos 10・worker 6・reviewer 6。cos の 10 件は直す前の既定の上限 10 に届く数で、上限 30 では guard に当たらなかった
  （試行の DB は試験の後始末で消えるので、guard の `chat_starts` の値そのものは読んでいない）。

代役の op の行（`candidates`・`sha256`・`approval`・`runs`・`critic`・`cos_drain` は省いた）:
- `{"step": "strategy_v1", "at": 5.1, "setup": true, "harness": "stub", "artifact": "strategy/c11-pilot/v1.json", "selected": ["raise-write-size"], "counted_in_trial_usd": false}`
- `{"step": "stub_cos_v2", "at": 86.9, "utc": "2026-12-10T04:26:40Z", "root": "01M9F36JRQZ69TJB2B9TVHD3K1", "task": "01M9F384V4VCYK6TJX8JMADJ5A", "artifact": "strategy/c11-pilot/v2.json", "controller_decision": "01M9F384AHADYY97EPBQW3TCSS"}`
- `{"step": "strategy_v2", "at": 87.9, "utc": "2026-12-10T04:26:41Z", "decision_id": "01M9F3855BWMJ7F2SAMVSEJQN4", "option": "approve", "by": "human:pilot", "selected_from": "raise-write-size", "selected_to": "defer-dir-fsync"}`
- `{"step": "reach_record", "at": 121.7, "outcome": "o1", "root": "01M9F393JK9VXNNWB01KJ5P0X6", "status": 200, "code": null, "checks": 1}`
- `{"step": "end", "at": 122.7, "end": "achieved", "phase": "achieved"}`
- `strategy_v2_unanswered`・`no_progress_answer`・`no_progress_unanswered`: 0 行
- `standin`: `{"counted_in_human_interventions": false, "answered": 1, "unanswered": 0, "answered_utc": ["2026-12-10T04:26:41Z"]}`

## repo の検査
- `bash scripts/dev/test-affected.sh` → exit 0、231 秒。repo-health `verdict=pass exit=0`（required の規則は全て pass。`doc.links`・`progress.index` pass。
  worsened 1 件は optional の `dup.contract`（`UsageError`。この unit が触っていない `pilot_budget.py` などの既存の重複）。long-horizon-pilot の単体試験・
  `test-git-seed`・`test-stub-reviewer`・`test-launcher-refusals`（7 refusals）・`check-no-pattern-kill` が OK。
- `cargo clippy --workspace -- -D warnings` → exit 0、57 秒。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 変更の path は driver.py・test_pilot_gate.py・ADR・runbook・standin-e2e.md・この記録の 6 つ。

## 未解決
1. 実 LLM の C11 の 9b の経路で CoS の chat run が試行の中で何件になるかは未確認（実 LLM は流していない）。1 回目の pilot（12 試行）の facts では 1 試行で
   最大 7 件、stub の 9b の経路では 10 件。30 に達したら試行は今までどおり `budget:cos_inputs` で `blocked` になり、raw に残る。
2. [standin-e2e.md](standin-e2e.md) の未解決 2・3（木の有効化が実 LLM の root の run を変えるか、stub の reviewer の反証の無い途中評価）は変わらず未確認。

## 提案
- 無し（運用者は runbook の節『pivot の再試行』の手順どおり C11 の new の 2 試行を流せる。流す command は変わらない）。
