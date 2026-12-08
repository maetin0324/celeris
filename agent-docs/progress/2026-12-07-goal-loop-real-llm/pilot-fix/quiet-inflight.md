---
title: pilot-fix / quiet-inflight — old arm の quiet を CoS chat run・worker run の実行中に出さない
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-08
---
# pilot-fix / quiet-inflight（WU）

完了日: 2026-12-08

基準は `$CELERIS_WU_BASE`。検査は提出時の HEAD で実行した。LLM の run は起こしていない。

## 結論
- 運用者の実 LLM の pilot（2026-12-08 12:40Z）が C11 old.passive s1 で `stopped_by=usd_missing`（exit 3）で止まった原因は、
  `scripts/dev/long-horizon-pilot/driver.py` の `wait_end` にあった。old arm は「状態が `old_quiet_secs`（既定 10 秒）変わらず、活動中の root が無い」だけで
  quiet として終わり、human_message の後の CoS chat run が走っている間に試行を終えた。
- 直し: old arm の quiet は、案件の CoS chat run のうち起動済み（または起動前と言い切れない）で終わっていない行と、案件の task の runs のうち
  `finished_at` の無い行（setup の task を除く）が 1 件でもある間は出さない。その間は `quiet_since` を今に戻す。
- 終わり方の値（`END_VALUES`）・new arm の判定・費用の欠測を止める規則（`collect_usage` の missing、`pilot_budget.py`・`pilot_gate.py` の `usd_missing`）は変えていない。
- 原因は driver の中にあり、task-worker の usage の記録は直していない（下の「owner の判断」）。

## 原因（出典つき）
出力 dir は `/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-stopped-20261208T1240Z`（以下 `<out>`）。
試行の id `<trial>` は sha256("a9-pilot|C11|old.passive|1") の先頭 16 桁で、全桁は a39e59dabc9543637a3b3bf82ce4ebd56f99bad2fbf54631aab58e27b979737a
（driver の `--salt` の既定 a9-pilot。launcher は `--salt` を渡さない）。16 桁の id をそのまま書くと `progress-index.sh --check` が commit hash として扱うので、全桁で書く。

| 試行の秒 | 出来事 | 出典 |
|---|---|---|
| 5 | 案件の CoS chat run が起動（launch `launched`、output 7804 token、`cost_usd` 0.2940） | `<out>/facts/<trial>.json` の `invocations[3]` |
| 5.5 | driver が人の依頼（human_message）を送る | `<out>/ops/<trial>.json` の `ops` の step `human_message` |
| 5.6 | state: phase `active`、root 無し | 同 step `state` |
| 15.7 | **end `quiet`**（phase `active`）。CoS chat run はまだ走っている | 同 step `end` |
| 18.7 | 終わった後の wake（new_roots 0） | 同 step `wake_after_end` |
| 45 | CoS が root を作る（`created_by` cos、statuses ready → running → ready） | `<out>/facts/<trial>.json` の `roots[0]` |
| 45 | その root の worker run が起動。usage は input 8・output 41・cache_read 100515・cache_creation 29419 token で、`cost_usd` が無い | 同 `invocations[4]`（最後の worker） |
| 63.8 | drain が終わる（CoS chat run を 45.1 秒待った。timed_out は無し） | `<out>/ops/<trial>.json` の step `drain`、facts の `drain` |
| 63.8 以後 | daemon を止めて試行を終える。root は running から ready に戻る | facts の `usage.wall_secs` 63、`roots[0].statuses`、`<out>/ops/C11-old.passive-s1.log` の summary 行（`roots=ready wall=63`） |
| — | `collect_usage` が `usd_missing:1` を出し、`pilot_budget.py` が `stopped_by` `usd_missing` で止める | facts の `usage.missing`、`<out>/pilot-budget.json` の `stop_detail` |

drain（`drain_cos`）が待つのは CoS chat run だけで、worker run は待たない。quiet が早すぎたため、drain の間に CoS が root を作り、worker run が daemon の停止で切られた。

### owner の判断
- worker run の usage に `cost_usd` が無いのは、run が終わる前に試行の後始末（daemon の停止）で切られたからと見ている。worker が費用を書く時点（claude_code の最後の結果）を
  確かめてはいない（未確認）。切られた run の費用は分からないので、欠測として止めるのが正しい（`budget-unknown-cost-stops`）。
- run を切ったのは driver で、切る時点を決めるのは `wait_end` の quiet。よって owner は driver の `wait_end` で、task-worker の usage の記録ではない。

## 直した所
- `scripts/dev/long-horizon-pilot/pilot_drain.py`: `in_flight(row)` を足した。`launch_state(row)` が `not_launched` でなく、`finished_at` が無い行。
  終わった行（usage の無い interrupted も含む）は in_flight ではない。欠測は従来どおり `collect_usage` が数える。
- `scripts/dev/long-horizon-pilot/driver.py`:
  - `Trial.in_flight()`: `pilot_drain.read_chat_runs` の行のうち `in_flight` の数と、案件の task の runs のうち `finished_at IS NULL` の数を返す。
    setup の task（`setup_tasks`）の run は数えない（`root_rows`・`collect_usage` の `exclude_tasks` と同じ範囲）。
  - `wait_end`: old arm だけ、毎回 `in_flight()` を読む。1 件でもあれば `quiet_since` を今に戻し、quiet を出さない。数が変わったら ops に
    step `in_flight`（`chat_runs`・`runs`）を 1 行書く。new arm の分岐と `END_VALUES` は変えていない。run が期限まで終わらなければ従来どおり `wall_limit`。
- 新しい状態・fallback・切替の flag は無い。消した旧い経路は無い（quiet の条件に 1 つ足しただけ）。

## 試験
`scripts/dev/long-horizon-pilot/test_driver_usage.py` に class `QuietInFlight`（注入した時計と偽の SQLite。仮想の秒で DB の行を書き換える）を足した。
守る不変条件と、既存の試験が検出できなかった理由は class の docstring に書いた（既存の `TrialEnd` は controller と `root_rows` を lambda にして DB を読まず、
run の行を持たなかった）。

| 試験 | 内容 | 修正前 | 修正後 |
|---|---|---|---|
| `test_quiet_waits_for_the_cos_chat_run_and_the_worker_run_it_starts` | pilot の順（CoS chat run 0〜63 秒、45 秒に root と worker run、worker は 90 秒に終わる）。quiet は 100 秒以降 | FAIL（11.0 秒で quiet） | ok |
| `test_quiet_since_restarts_when_an_in_flight_cos_chat_run_ends` | root も状態の変化も無く、chat run（起動済みと queued）が 30 秒まで走る。quiet は 40 秒以降。ops の `in_flight` は (2,0)→(1,0)→(0,0) | FAIL（11.0 秒） | ok |
| `test_quiet_waits_for_an_unfinished_run_while_no_root_is_active` | root は done、run の行が 25 秒まで終わらない。quiet は 35 秒以降 | FAIL（11.0 秒） | ok |
| `test_quiet_never_comes_while_a_run_stays_in_flight_and_the_deadline_ends_it` | chat run が終わらない。期限で `wall_limit` | FAIL（`quiet`） | ok |
| `test_quiet_is_not_held_by_finished_prelaunch_setup_or_other_project_rows` | usage の無い interrupted・起動前に終わった行・setup の task・他の案件の行は quiet を止めない（11.0 秒で quiet） | ok | ok |
| `test_quiet_check_does_not_change_the_new_arm` | new arm は run が走っていても phase（blocked・achieved）で 0 秒に終わり、`in_flight` の行を書かない | ok | ok |

修正前の確認: base の `driver.py`・`pilot_drain.py`・`pilot_daemon.py`・`pilot_effect.py`（`git show "$CELERIS_WU_BASE:<path>"`）と提出時の試験 file を一時 dir に置いて
`python3 -I -W ignore::ResourceWarning <dir>/test_driver_usage.py -v` を流した → exit 1、`FAILED (failures=4, errors=1)`。failures は上の 4 本（`AssertionError: 11.0 not greater than or equal to 100` など）。
error の 1 件は `CosSkills.test_cos_skills_are_installed_from_the_repo` で、一時 dir に `config/skills` が無いためで、この変更とは関係ない。log は run の artifacts の `test_quiet-base-driver.log`。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_driver_usage.py -v` → exit 0、`Ran 37 tests`、`OK`。`test_quiet_` の 6 本が ok
- `bash scripts/dev/test-affected.sh` → exit 0（3 分 42 秒）。long-horizon-pilot の単体試験（`test_driver_usage.py` 37 本 OK ほか 9 file）、`test-git-seed`・`test-stub-reviewer`・`test-launcher-refusals`（7 refusals）、repo_health_gate（all checks passed）、`check-no-pattern-kill.sh` が通った
- `cargo clippy --workspace -- -D warnings` → exit 0（Rust の変更は無い。警告は依存 crate の deno_core の 1 件だけ）
- `cargo fmt --all -- --check` → exit 0
- WU の範囲の check（`$CELERIS_WU_SCOPE_PATHS`）→ 範囲外の path なし（変えた path は driver.py・pilot_drain.py・test_driver_usage.py・runbook.md・この file）
- `git diff --quiet "$CELERIS_WU_BASE" -- scripts/dev/long-horizon-pilot/pilot_budget.py scripts/dev/long-horizon-pilot/pilot_gate.py` → exit 0（差分なし）。
  `driver.collect_usage` の本体も差分なし（`git diff "$CELERIS_WU_BASE" -- scripts/dev/long-horizon-pilot/driver.py` の hunk は `in_flight` と `wait_end` だけ）
- `sh scripts/dev/progress-index.sh --check` → exit 0

## runbook
[runbook.md](../runbook.md) に節「前の試み（2026-12-08）と再実行の前の確認」を足した。前の 2 回（12:31Z aborted の `usd_spent` 0.0003、12:40Z stopped の 0.440565）、
`--out` が無いことの確認と退避の command、既知の費用の累計（0.440865 USD）を承認の上限 60 USD に数える手順、費用が未確認の試行を 0 として足さないこと。
手順 5 と手順 7 の note もこの節を指す。command は手元で流して、`--out` が無いこと・累計 0.440865 を確かめた（jq はこの host に無いので python3 にした）。

## 未解決
- 終わった後の drain（`drain_cos`）は CoS chat run だけを待ち、worker run を待たない。quiet の後の wake（`wake_after_end`）や off の後に CoS が root を作ると、
  同じ形で worker run が切られうる。今回の pilot では `wake_after_end` の new_roots は 0 だった。範囲（quiet の判定）の外なので直していない。
- 12:31Z の中断と 12:40Z の stopped の C11 old.passive s1 の費用は分からない（前者は facts が無い、後者は worker run の `cost_usd` が無い）。runbook では未確認として扱う。
- 修正後の old arm は、最後の run が終わってから `old_quiet_secs` 待って終わる。実 LLM の old arm の試行は今回より長くなる（何秒かは未確認）。1 試行の上限（C11 7200 秒）は変えていない。

## 提案
- drain の待ちを worker run にも広げるか、試行の後始末の前に in_flight を待つ形にそろえるかを、段 pilot-fix の後の unit で決める（上の未解決の 1 行目）。
