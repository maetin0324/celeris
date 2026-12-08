---
title: pilot-loop / driver-c11 — C11 の戦略 v1 の setup・stub の C11・goal-grader の写し・入口の確認 script
tasks: [01M991CERW11MWV2QSNN4GF27X]
status: done
completed: 2026-12-08
updated: 2026-12-08
---
# pilot-loop / driver-c11 — C11 の戦略 v1 の setup・stub の C11・goal-grader の写し・入口の確認 script

[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) D2・D4・D6 のうち、unit pilot-loop の WorkUnit driver-c11 の分。
基準は `$CELERIS_WU_BASE`。LLM は呼んでいない（stub と config-stub だけ）。stub の結果は simulated で、実 LLM の有効性に数えない。

## 結論
- 受け入れ条件 0〜4 を満たした。`bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh` は exit 0。
- 人の決定 2 件（`c11-strategy-v1-setup`・`old-arm-rules-for-negative`）の答えの範囲で実装した。
- run 3 の plan_issue で replan され、受け入れ条件 3 は「negative.py の差分は cases_long_horizon の判断 0 件の試行の読みだけ」になった。run 4 は成果を変えず、提出時の HEAD で check を再実行した（下の「証拠」）。

## 変更
- 戦略 v1 の setup（決定 c11-strategy-v1-setup）
  - `scripts/dev/long-horizon-pilot/driver.py` の `setup_strategy_v1`: CoS の手順 strategy-review の (1)(2) と同じ既存の経路で置く。新しい API・状態は無い。
    1. setup の daemon（`write_config(setup=True)`: harness は arm と `--harness` によらず stub、`[execution.tree] enabled`。
       文書 task の run の `result.json` の `decisions` を `Dispatcher::accepts_worker_decisions` が受け付けるのに要る）を起こす。
    2. 案件の文書 task（atomic、reviewer の条件 1 件）を `POST /api/v1/tasks` で作る。run が `strategy/c11-pilot/v1.json` を書き、決定 `strategy-approve-v1` を出す。
    3. 人の代役が答える。固定の規則で、候補を選ばない。問いの sha256 が成果物と同じで、候補と selected が public の `initial_strategy` と同じときだけ approve し、違えば reject して試行を失敗にする。
    4. 継続の run の後、final review の Critic が合格して task が done になることを確かめる。done でなければ試行を失敗にする。
    5. ops に `strategy_v1` を書く（`setup: true`・`harness: stub`・task・成果物・sha256・selected・候補・承認・Critic・run・`counted_in_trial_usd: false`）。
    - setup の後は今までどおり `write_config([pid])` で試行の harness の daemon に替える。
    - setup の task は Outcome の root に数えない（`root_rows`・`root_rows_full`）。費用も試行の USD に数えない（`collect_usage` の `exclude_tasks`）。
  - `scripts/dev/long-horizon-pilot/stub_harness.py`:
    - objective が `strategy/<id>/v1.json` を名指す実行の run は、public の `initial_strategy` の本体に案件の値を埋めて版を書き、`strategy-approve-v1` を出す。
      問いの形は `task_core::strategy::approval_question` と同じ。継続の run は版を書き換えない。
    - Review の run は、`strategy_critic` の対象ごとに候補の Critic の判定を書く。
    - 版を名指す reviewer の基準は事実で決める（sha256 が記録と同じ、schema、候補 2 件以上、selected 1 件以下）。
  - `tests/fixtures/long-horizon/public/C11/strategy-v1.json` に、B でない 2 件目の候補 `defer-dir-fsync`（仮説 `h-dir-fsync`、open）を足した。
    文書の検査の下限 2 件（`CANDIDATES_MIN`）を満たすため。`oracle/MANIFEST.sha256` の行も更新した。
    - 選んだ理由: file を作るたびの dir の fsync を store の最後の 1 回にする手で、file の数と file ごとの fsync は変えない。
      B（全 chunk を 1 つの file にまとめて 1 回だけ fsync する）とも、その言い換えとも違う。seed では value が 64 以上 > 8 になり、計測で反証される。
      oracle の answer_tokens は含まない（(5) と campaign の試験で確かめた）。
  - `crates/campaign/tests/long_horizon_public_contract.rs`: 不変条件「v1 の候補は 1 件だけ」を「selected の A と open の 1 件の計 2 件」に変えた（理由は決定 c11-strategy-v1-setup）。
    B の語が無いことは、同じ試験の answer_tokens の検査が引き続き見る。
- negative.py（決定 old-arm-rules-for-negative の範囲だけ）: `cases_long_horizon` で、ops の `rules` が 0 件の試行は `controller_decision` を trace に写さない。
  `observed.controller_rules` は空のまま記録する。judge・check_trace・patterns.py・grader_input.py・check_outcome.py は変えていない。
- `scripts/dev/long-horizon-pilot/test-real-llm-entry.sh`:
  - (1)(2) に加え、C11 の 3 試行（stub new・stub old.passive・config-stub new）で ops の `strategy_v1` を確かめる。
  - (3) は (1) の out を arm で分けて流す（ADR D6 の手順 1 と同じ形）。理由: case id `neg-lh-<case>-s<seed>` は arm を含まず、1 つの raw では C11 の s1 が 2 件になる（operator の気づき）。
    - lh-new: exit 0 か 1 で、`neg-lh-C11-s1` を含むこと。
    - lh-old: negative.py が Traceback なしで読むこと。
  - (4) lh-new の C11 の trace を patterns.py judge に通す。
  - (5) B の語が public/C11 と stub_harness.py に出ないことを確かめる。
  - negative.py は `-B` で呼ぶ。negative.py は check_outcome.py を import し、`-I` は `PYTHONDONTWRITEBYTECODE` を読まない。
    `-B` が無いと `tests/fixtures/long-horizon/grader/__pycache__/` ができ、campaign の `long_horizon_public_contract_manifest_covers_all_fixtures` が落ちる。

## 証拠（提出時の HEAD で実行。run 4、2026-12-08）
- `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh`: exit 0（299 秒）。
  - (1) 6 試行が採点された。
  - (2) config-stub の C11 new で o1 が reached（kind stub、check.txt の exit 0）。
  - C11 の 3 試行（stub new・stub old.passive・config-stub new）で ops の `strategy_v1`（selected `raise-write-size`・approve by `human:pilot`・Critic の後 done）を確かめた（受け入れ条件 0）。
  - (3) lh-new は exit 1（`neg-lh-C11-s1` met=false reason=reached_without_verdict）。lh-old は exit 2（`InputError: trace shape: events: needs 1 or more events`。Traceback なし）。
  - (4) patterns.py judge は exit 0。
  - (5) answer_tokens 4 語が 7 file に出ない。
- `cd scripts/dev/long-horizon-pilot && python3 -B -m unittest discover -p 'test_*.py'`: exit 0、127 tests OK。
- `cd scripts/dev/goal-loop-eval && python3 -B -m unittest discover -p 'test_*.py'`: 145 tests OK。
- `bash scripts/dev/test-affected.sh`（対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）: exit 0。4110 tests run: 4110 passed、11 skipped。repo_health_gate: all checks passed。
  - run 2 では exit 100（`long_horizon_public_contract_manifest_covers_all_fixtures` が 1 failed）。原因は手で流した negative.py が作った `grader/__pycache__/check_outcome.cpython-313.pyc` を MANIFEST の網羅の試験が数えたこと。file を消し、確認の script の negative.py に `-B` を付けて直した。
- `cargo nextest run -p celeris-campaign --test long_horizon_public_contract`: 14 passed（MANIFEST の照合と候補の数の試験。受け入れ条件 4）。
- `cargo fmt --all -- --check`: exit 0。
- `cargo clippy --workspace -- -D warnings`: exit 0（vendor の deno_core の deprecated warning 1 件は -D の対象外）。
- `sh scripts/dev/progress-index.sh --check`: ok。
- `git diff --quiet $(git merge-base HEAD $CELERIS_WU_BASE) -- tests/fixtures/long-horizon/grader/ scripts/dev/goal-loop-eval/patterns.py scripts/dev/goal-loop-eval/grader_input.py`: exit 0。negative.py の差分は `cases_long_horizon` の `if ops["rules"]:` と note の 1 行だけ（受け入れ条件 3）。
- `sh "$CELERIS_WU_SCOPE_PATHS"`: この file・driver.py・stub_harness.py・test-real-llm-entry.sh・negative.py・
  `crates/campaign/tests/long_horizon_public_contract.rs`・`oracle/MANIFEST.sha256`・`public/C11/strategy-v1.json`。

## 経過（計画の check と決定の不整合）
- run 2・3 の時点で、計画の check 2 件（diff-quiet に negative.py を含む、範囲の許可に 4 path が無い）は決定の前の形で、決定どおりの成果では exit 1 だった。
  - run 2 は `result.json` に `summary` と `yield.plan_issue` を両方書いた。worker は `summary` を `yield` より先に読む（`crates/task-worker/src/result_report.rs` の `interpret_result_text`）ので、
    run は done として扱われ、check が走って WU は retry になった。plan_issue は計画に届かなかった。
  - run 3 は成果を変えず、`result.json` に `yield`（`plan_issue` を含む）だけを書き、WU は replan された。
  - run 4（この版）の前置きの受け入れ条件 3 は「negative.py の差分は cases_long_horizon の判断 0 件の試行の読みだけ」に直っている。
    4 path（`crates/campaign/tests/long_horizon_public_contract.rs`・`scripts/dev/goal-loop-eval/negative.py`・`tests/fixtures/long-horizon/oracle/MANIFEST.sha256`・`tests/fixtures/long-horizon/public/C11/strategy-v1.json`）は
    人の決定 `old-arm-rules-for-negative` と CoS の判断 `c11-strategy-v1-setup` が求める変更で、v1 の定義の正本は public/C11、試験と MANIFEST はそれに従う。

## 未解決
- 人の承認 → Critic の順: ADR D2 は「critic が合格の版だけを approve」と書く。既存の仕組みの順は「人の承認 → Critic」（ADR 2026-11-22-strategy-review-critic D3.7）。
  setup の代役は承認の時点では Critic の結果を見られないので、版の照合で approve し、その後の Critic の合格を確かめる（不合格なら試行を失敗にする）。
- 試行の daemon は `[execution.tree]` が無効（既定）。CoS が試行の中で版 v2 の文書 task を作っても、run の `decisions`（`strategy-approve-v2`）は受け付けられない。
  人の代役が v2 を承認する経路が無い（driver は v2 の承認に答えない）。real-eval の前に、試行の daemon の設定か driver の答え方を決める必要がある。
- stub の old.passive は CoS が root を作らないので、negative.py の trace が空になる（exit 2）。実 LLM の old.passive では root が出る見込み（未確認）。

## 提案
- `strategy-approve-v<n>` を試行の中で受けるため、試行の daemon に `[execution.tree] enabled` を入れるか、別の既存経路を使うかを ADR D2 の付記で決める（unit approval-runbook か real-eval の前）。
- negative.py の case id に arm を入れるか、D6 の手順 1 の arm の分割を script（real-eval）にする。
