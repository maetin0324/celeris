---
title: goal-loop repair-runtime pilot-driver（pilot の driver の auto_integrate を repo の API に替え、pilot の試験の一覧を整える）
tasks: [01M96297AKJ4B744X1PW46R2Y0]
status: done
updated: 2026-12-06
---
# goal-loop repair-runtime pilot-driver（WorkUnit pilot-driver）

完了日: 2026-12-06（replan v2 の受け入れ条件 0〜3 で完了。`test-long-horizon-pilot.sh` の段 2・2b・2c と `test-pilot-drain.sh` の整合は
次の段の子 task pilot-stub-align が担当する。下の「未解決」）

## 結論
- `scripts/dev/long-horizon-pilot/driver.py` は撤去済みの `PATCH /api/v1/projects/{id}` `{"auto_integrate": true}` を送らなくなった。
  同じ関数で引いている自動登録の repo の id に、既存の `PATCH /api/v1/repos/{id}` の 1 行で `default_branch`・`kind` と一緒に
  `"auto_integrate": true` を送る（ADR 2026-11-14-repo-auto-integrate D1・D8。repo の PATCH の `auto_integrate` は
  `crates/task-api/src/repos.rs` の `plan_patch` が受け、local の git だけの条件は store が検証する）。
- `scripts/dev/test-long-horizon-pilot.sh` の仮想時刻の段の raw 検査（`pilot.jsonl`）に、到達の記録の要求（`pc/reach-record`）の数の
  検査を足した。HTTP 422 は出なくなり、stub の段の pilot（`long-horizon-pilot-llm.sh --harness stub`）は最後まで走って facts を書く。
  ただし stub の段の raw 検査は controller-holder（ADR 2026-12-06-goal-loop-controller-holder D6）の契約との食い違いで落ちる。
  直すのは子 task pilot-stub-align（下の「未解決」）。
- 6 つの試験のうち 5 つ（`test_pilot_drain.py`・`test-stub-reviewer.sh`・`test_pilot_compare.py`・`test_pilot_score.py`・
  `test_research.py`）を `scripts/dev/test-affected.sh` の long-horizon-pilot の節に足した。`test-pilot-drain.sh` は実 daemon と
  cargo の build が要るので節に入れない（`test-long-horizon-pilot.sh` の段 4 で走る）。今は落ち、直すのは子 task pilot-stub-align。

## 変えた file
- `scripts/dev/long-horizon-pilot/driver.py`: project の PATCH を削除し、repo の PATCH に `auto_integrate` を足した（path と欄は同じ行）。
- `scripts/dev/test-long-horizon-pilot.sh`: 仮想時刻の段の raw 検査に `pc/reach-record` の数の検査。
- `scripts/dev/test-affected.sh`: long-horizon-pilot の節に 5 試験を足し、`test-pilot-drain.sh` を入れない理由を注記に書いた。

## reach_record_asks の期待値の根拠
raw を作る code は `crates/task-dispatch/src/dispatcher/tests/long_horizon_pilot.rs`。`rules` は判断の行の `rule_id` の列
（`Pilot::rules`）、`reach_record_asks` は `rules` の中の `pc/reach-record` の数（`Pilot::reach_record_asks`）で、
`long_horizon_pilot_three_days_progress_launches_next_roots` と `long_horizon_pilot_cost_cap_stops_until_human_resets` だけが
raw の欄に書く。TS の規則 4（`control-ts/src/domains/project_controller.ts` の `pc/reach-record`）は、grader の判定が reached の
root ごとに key（`reach_record:<o>:<判定の sha256>`）1 つにつき 1 回だけ聞く。grader の判定を置くのは `Pilot::deliver` だけ。

| 試験 | 期待 | 根拠 |
|---|---|---|
| three_days_progress | 3 | o1〜o3 を deliver し、試験が `reach_record_asks() == 3` を assert して raw に書く |
| same_failure | 0 | deliver が無い（root は全部 failed） |
| cost_cap | 2 | o1・o2 を deliver。試験が `== 2` を assert して raw に書く（予算の止まりの間は 0 も assert） |
| cancel_and_rewind | 1 | deliver は o1 の 1 回。o2 は人の root（grader の判定なし）で人が記録する |
| off_rolls_back | 0 | deliver が無い（off の後に root を done にするが grader の判定は置かない） |
| human_check | 0 | deliver が無い（root は reviewing のまま） |
| restart_and_clock_jump | 2 | o1・o2 を deliver。試験が finish の直前に `== 2` を assert（rules は finish の時点の値） |

script は各行の `rules` の `pc/reach-record` の数を上の表と比べ、raw の `reach_record_asks` がある行ではその値と `rules` の数の一致、
three_days と cost_cap では欄があることを確かめる。実行で通った（下の結果の `virtual raw ok`）。

守る不変条件と既存の検査で見つからなかった理由: 到達の記録の要求は Outcome ごとに 1 回（再起動・予算の止まりをまたいでも増えない）。
Rust の試験は値を assert するが、script は raw の `rules` の数を見ていなかったので、試験の assert を弱めても raw の検査は通った。

## 6 つの試験の結果と扱い（提出前に 1 つずつ単独で実行）
| 試験 | コマンド | exit | 扱い |
|---|---|---|---|
| long-horizon-pilot/test_pilot_drain.py | `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_pilot_drain.py` | 0（15 tests） | 節に足した（注入した時計だけ。daemon・cargo なし） |
| long-horizon-pilot/test-stub-reviewer.sh | `sh scripts/dev/long-horizon-pilot/test-stub-reviewer.sh` | 0（`test-stub-reviewer: OK`） | 節に足した（stub_harness.py と一時の git repo だけ） |
| long-horizon-pilot/test-pilot-drain.sh | `bash scripts/dev/long-horizon-pilot/test-pilot-drain.sh --out $TMPDIR/drain-out`（run 2 で実行、209 秒） | 1（場面 (1) slow CoS で `run_usage_null:1`） | 節に入れない。`long-horizon-pilot-llm.sh` が `cargo build -p celeris …` で celeris を作り、実 daemon（一時 DB）と config-stub で流すので、節の方針（daemon も cargo も使わない）に合わない。`test-long-horizon-pilot.sh` の段 4 が走らせる。落ちる原因は段 2 と同じ（下の「未解決」1）: root が health の `checker_missing` で reviewing → blocked になり、reviewer の usage が null、wall の上限（200 秒）に当たる。直すのは子 task pilot-stub-align |
| parent-eval-blind/test_pilot_compare.py | `python3 -I -W ignore::ResourceWarning scripts/dev/parent-eval-blind/test_pilot_compare.py` | 0（20 tests） | 節に足した（合成の testdata だけ） |
| parent-eval-blind/test_pilot_score.py | `python3 -I -W ignore::ResourceWarning scripts/dev/parent-eval-blind/test_pilot_score.py` | 0（26 tests） | 節に足した |
| parent-eval-blind/test_research.py | `python3 -I -W ignore::ResourceWarning scripts/dev/parent-eval-blind/test_research.py` | 0（16 tests） | 節に足した |

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`。run 4 で再実行）
- WU の check `test -f agent-docs/progress/2026-12-06-goal-loop-repair-runtime/pilot-driver.md && bash scripts/dev/test-affected.sh`:
  exit 0（811 秒）。long-horizon-pilot の節で 9 本の python 試験（18・33・21・11・15・21・20・26・16 tests、全部 OK）、
  `test-git-seed: OK`、`test-stub-reviewer: OK`、`test-ts-verify: 20 passed, 0 failed`。crate（celeris・celeris-campaign・
  celeris-script・celerisctl・llm-proxy・task-dispatch）は nextest `4170 tests run: 4170 passed (10 slow), 11 skipped`、bundle SKIP 0 件。
- run 3 の後の celeris の check の不合格（exit 100）の原因: `crates/campaign/tests/dagbench_process.rs` の
  `recovery_notice_continuation_celeris_after_wait` が段 `control_2_run_to_completion` で保険 240 秒を超えた（child の process が終わらない）。
  この WU の差分に Rust の file は 0 件で、crate は `scripts/dev/test-affected.sh` の変更が `celeris-script` とその逆依存を選ぶので走る。
  run 4 の開始時の host の load average は 23.89（24 core）で、同じ HEAD・同じ command の再実行ではこの試験も通った（失敗 0 件）。
  負荷の下で時間に依存して落ちる不具合で、この WU の変更が原因ではない。
- `cargo fmt --all -- --check`: exit 0。
- `cargo clippy --workspace -- -D warnings`: exit 0（run 3 の build の cache で 1 秒。code は run 3 と同じ）。
- `sh scripts/dev/progress-index.sh --check`: exit 0（`progress-index --check: ok`）。
- `bash scripts/dev/test-long-horizon-pilot.sh --out $TMPDIR/lhp`: exit 1（665 秒）。段 2 は子 task pilot-stub-align の範囲。
  - 段 1: dispatch 7 passed・api 3 passed・review_check 2 passed、`test-stub-reviewer: OK`、
    `test-long-horizon-pilot: virtual raw ok (7 scenarios, 7 gate rows)`（reach_record_asks の検査を含む）。
  - 段 2: stub の pilot は facts を書いた（stub の log に HTTP 422 は 0 件）。raw 検査が `new verdict … fail`（`outcome_reached(o1..o4)` が
    `grader: missing_file`）・`new roots are not all done`（o1:1 が reviewing → blocked、暗黙の条件 3 が `health_check_error: checker_missing`）・
    `new rules ['pc/outcome-open']`・`new achieved_at None` で落ちた。run 1 と同じ。

## 未解決
担当: `test-long-horizon-pilot.sh` の段 2・2b・2c（stub の LLM pilot、C08 の `new`・`old.passive`）と `test-pilot-drain.sh` の整合は、
計画の次の段（integrate-pilot で統合する段）の子 task pilot-stub-align が担当する（replan v2 で移した）。範囲は
`long-horizon-pilot/stub_harness.py` の goal-grader の結果、`driver.py` の health の検査器・Roadmap の版の承認・人の到達の記録、
`test-long-horizon-pilot.sh` の段 2・2b・2c の期待と段 2 の ops の `pc/reach-record` の数、`test-pilot-drain.sh` の場面 (1)。
run 1 で `followups.json` に書いた follow-up は DB に task として起票されていないので、担当は pilot-stub-align だけ。
この unit の範囲（driver の API・段 1 の reach_record_asks の検査・試験の一覧）では code を変えずに残す。

pilot-stub-align に渡す事実（422 を直した後に初めて見えた。run 1・run 2 で確かめた）:
1. root の暗黙の条件 3 が `health_check_error: checker_missing` で、これが決定的な検査の不合格になり、reviewer の条件 0 と暗黙の条件 2（goal_grader）は
   `not evaluated: a deterministic check failed` になる。一時 daemon は `--release` なしで起動するので同梱の検査器が無く（`crates/celeris/src/daemon/repo_health_path.rs`）、
   C08 の seed の repo にも base の検査器が無いので、`task_core::required_checks::health::applicability` が `Unavailable(CheckerMissing)` を返す。
   root は reviewing → blocked で止まる。stub harness の reviewer は `artifacts/goal-grader/<o>/result.json` も書かない。採点も `outcome_reached(o1..o4)` が `grader: missing_file`。
   `test-pilot-drain.sh` の場面 (1) も同じ原因で落ちる（run 2 で単独に実行し exit 1、`run_usage_null:1`）。pilot の repo で health の検査器をどう満たすか
   （seed に入れる・一時 daemon に同梱を渡す・pilot の repo を対象外にする）は設計の判断が要る。
2. D6 で controller は到達を記録せず人に求める（`pc/reach-record`）。driver は Roadmap の版の承認も人の到達の記録もしないので、
   controller は `pc/achieved` を出さない。script の期待（`pc/achieved`・`achieved_at` が int・daemon の root 4 件）は旧い契約のまま。
3. 段 2 の raw（driver の ops の `rules`）で到達の記録の要求の数を確かめる検査は、1・2 を直して root が grader の判定まで届いた後でないと
   意味を持たない（今は 0 件）。この unit では raw の欄 `reach_record_asks` を持つ仮想時刻の段（段 1）に置いた。

## 提案
- 無し（上の未解決の起票だけ）。
