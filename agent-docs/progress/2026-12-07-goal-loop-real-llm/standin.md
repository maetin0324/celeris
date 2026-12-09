---
title: standin — driver の人の代役に strategy-approve-v2 と no_progress: の答えを足す
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-09
completed: 2026-12-09
---
# standin（WU）

完了日: 2026-12-09

基準は `$CELERIS_WU_BASE`（task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` の先端。段 rerun-prep の統合の後）。attempt 2 の記録。
人の指示（rmaeda、2026-12-09 20:05Z「driver を直してから流す」、[rerun-prep.md](rerun-prep.md) の『提案』の案 (a)）による。
実 LLM（`--harness config`）は流していない。本番に触れていない。runbook は並行の unit standin-e2e が書き直す（この unit は変えていない）。

## 結論
- ADR [2026-12-07-goal-loop-real-llm-loop.md](../../adr/2026-12-07-goal-loop-real-llm-loop.md) に付記『付記 2026-12-09（unit standin）』を書いた（代役の 2 つの規則、
  働く試行の範囲、raw の op の形、人手の介入の数え方）。付記の commit は実装より前。attempt 2 で見出しを check の文字列どおりにした。
- `scripts/dev/long-horizon-pilot/driver.py` に 2 つの答えを足した。どちらも開始時の戦略 v1 を setup で置いた試行（op `strategy_v1` がある。C11）でだけ働く。
  - `serve_strategy_v2`（`wait_end` の巡回、両 arm）: 案件の open の `strategy-approve-v2` の問いの sha256 の v2 の文書を op `strategy_v1` の v1 と照らし
    （`strategy_v2_refusal`）、合うときだけ `POST /api/v1/decisions/<id>/answer`（approve）で答えて op `strategy_v2`（utc・decision_id・option・by・sha256・
    selected_from・selected_to）を書く。合わなければ op `strategy_v2_unanswered`（decision_id・reason）を 1 回書く。
  - `serve_no_progress`（new の arm の `blocked` の終える判定の前）: `no_progress:` の問いより前に `pc/review-failed/strategy-next` か
    `pc/grader-not-reached/strategy-next` が試行 2 の root（`outcome:<o>:2`）を起票したときだけ、人の許可（`POST /authority/grants`、question_key、
    根拠は人が approve した v2 の決定）で答えて op `no_progress_answer`（utc・key・decision_id・option `resume`）を書き、`coalesce_secs` + 5 秒は
    `end=blocked` にしない。それ以外は op `no_progress_unanswered`（key・reason）を 1 回書く。
  - ops の記録（`ops/<trial>.json`）に `standin`（ops から数えた答えた数・答えない数・時刻、`counted_in_human_interventions: false`）を足した。facts は変えていない。
- 試験 `scripts/dev/long-horizon-pilot/test_driver_standin.py`（16 件、LLM 0、一時 sqlite・偽の api）を足した。既存の `test_driver_usage.py` は変えていない。

## attempt 2 で直したこと（attempt 1 の check の不合格）
attempt 1 は done を返したが、計画の check が 2 つ落ちた。
1. 付記の check（`grep -q '付記 2026-12-09（unit standin）' <ADR>`）が exit 1。見出しが『付記 2026-12-09（unit standin: …）』で、check の文字列と合わなかった。
   見出しを『付記 2026-12-09（unit standin）: …』にした。
2. 範囲の check が `scripts/dev/long-horizon-pilot/test_driver_usage.py` を範囲外として挙げた。attempt 1 は driver に `last_answer_at`・`standin_v2`・
   `standin_np` の状態を足し、`TrialEnd`・`QuietInFlight` の `Trial` の組み立て（`__new__` で欄を手で置く）にその欄と差し替えを足していた。
   attempt 2 では `test_driver_usage.py` を基準の版に戻し、driver を次の形にした。
   - 同じ問いに 2 回答えないための記録は ops だけに持つ（`standin_ops`）。driver の memory の表（`standin_v2`・`standin_np`）は消した（同じ答えを 2 か所に持たない）。
   - 猶予の起点（代役が最後に `no_progress:` に答えた時刻）は `wait_end` の局所の変数にした（`last_answer_at` は消した）。`serve_no_progress` は答えた数を返す。
   - 2 つの規則は op `strategy_v1` が無ければ一時 DB を読まずに 0 を返す。v1 の無い試行には照らす v1 が無く、9b・9a の cp の枝の試行 2 の root も起きない。
     `TrialEnd`・`QuietInFlight` は op `strategy_v1` の無い試行なので、差し替え無しで通る。
   - `reach_record_asks` と `no_progress_asks` が同じ読み方で判断の記録を読むので `controller_records` に出した。時刻の書式は `utc_iso` 1 つにした。

## 実装前 brief
1. 根本原因: driver の人の代役は `strategy-approve-v1`（setup）と `reach_record:` にだけ答える。9b の経路では v2 の承認が来ないと試行 2 の root が起票されず、
   起票の後の規則 1b の `pc/no-progress` で phase が `blocked` になると `wait_end` が直ちに `end=blocked` で終える（[rerun-prep.md](rerun-prep.md) の未解決 1・2）。
2. 責務 owner: 人の代役は `driver.py` の `Trial`（`setup_strategy_v1`・`serve_reach_records`・`wait_end`）。controller の規則ではない。
3. 既存の再利用先: `artifact_bytes`（sha256 で成果物を探す。`find_artifact` に分けて、setup は今までどおり die）、`find_action`、判断の記録の読み
   （`reach_record_asks` の読みを `controller_records` に出して両方で使う）、規則の名の読み（`collect` の式を `rule_of` に出して両方で使う）、`api_status`、
   到達の記録の猶予（`coalesce_secs` + 5）。答え方は E2E の人の答え（v2 は `task_ops::decision::answer` = `POST /decisions/<id>/answer`、`no_progress:` は
   `goal_loop_impl_e2e` の question_key つきの許可）に合わせた。
4. 選択肢: `no_progress:` の答え方を (i) question_key つきの許可（根拠は v2 の承認の決定）、(ii) 案件の chat に人の発言を置いて根拠にする、(iii) controller の
   wake だけ、で考えた。(ii) は CoS chat run（LLM の費用）を起こし、(iii) は Rust の `pc/resume/question`（`authority_answered`）を満たさない。(i) を採った。
   API は根拠 `human_operation` を断るので、根拠は人が approve で答えた `strategy-approve-v2` の決定にした（`source_problem` の decision の検査を通る）。
5. 新しい状態・分岐・fallback・port: driver の memory に状態は足さない（答えた・答えないの記録は ops、猶予の起点は `wait_end` の局所の変数）。分岐は
   「op `strategy_v1` が無ければ 2 つの規則は働かない」の 1 つ（前提条件。fallback ではない）。daemon・DB・controller の状態は足さない。
6. 撤去対象: 無し（旧い経路を置き換えない。`artifact_bytes` の探す処理は `find_artifact` に移した。attempt 1 の memory の表と `last_answer_at` は attempt 2 で消した）。
7. 不変条件: 条件を満たす v2 にだけ approve、満たさない v2・試行 2 の root より前の `no_progress:` には答えない、答えた後の猶予の間は `end=blocked` にしない、
   同じ問いに 2 回答えない、v1 の無い試行では DB を読まない、driver.py に C11 の answer token が無い（`test_driver_standin.py`）。既存の終わり方の規則
   （`test_driver_usage.py` の `TrialEnd`・`QuietInFlight`）は変えない。controller の規則・control-ts・crates・C11 の fixtures・承認・`pilot_gate.py`・
   `check_outcome.py`・評価器の prompt の差分 0（下の範囲の確認）。

## 試験が守る不変条件（既存の試験で検出できない理由）
- 既存の `test_driver_usage.py` の代役の試験は `reach_record:` だけを見る。stub の C11 new（`test-strategy-root-stub.sh`）は 1 つ目の root で到達し、9b の経路・
  v2 の承認・`no_progress:` を通らない。`test_driver_standin.py` は、承認する 1 件、答えない 4 件（selected が同じ・反証の evidence が無い・rejected_by が空・
  sha256 が違う）、他の案件と answered の決定を読まない 1 件、`no_progress:` に答える 1 件と答えない 2 件（strategy-next の root より前、別の規則か failed の効果の
  root 2）、偽の時計で `wait_end` が猶予の間に `end=blocked` で終えないこと・猶予の後は終えること・答えなければ直ちに終えること、v1 の無い試行では DB を
  読まず（無い DB の path でも例外にならない）`wait_end` が直ちに `end=blocked` で終えること、answer token の不在を確かめる。
- `test_driver_usage.py` の `TrialEnd`・`QuietInFlight` は変えずに通る（op `strategy_v1` の無い試行の終わり方）。

## 証拠（提出時の HEAD で実行）
`test-affected.sh`・clippy・fmt は記録の本文だけを書き直す最後の commit の前の HEAD で流した（その後の差分はこの file だけ）。他は最後の commit の後に流した。

| 条件 | command | 結果 |
|---|---|---|
| 0 付記 | 計画の check 1（`grep -q 'strategy-approve-v2'`・`'no_progress:'`・`'strategy_v2_unanswered'`・`'no_progress_answer'` を driver.py に、`'付記 2026-12-09（unit standin）'` を ADR に） | exit 0 |
| 1・2・3 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py` | exit 0、`Ran 16 tests`、`OK` |
| 3 | `python3 -I scripts/dev/long-horizon-pilot/test_driver_usage.py` | exit 0、`Ran 37 tests`、`OK`（file は基準の版のまま） |
| 3 | `python3 -I scripts/dev/long-horizon-pilot/test_copy_goal_grader.py` | exit 0、`Ran 7 tests`、`OK` |
| 検査 | `bash scripts/dev/test-affected.sh` | exit 0、230 秒。`repo_health_gate: all checks passed`（verdict pass・fail_grade 0・new 0・worsened 1。worsened は `dup.contract` の `UsageError` で、この unit が触れていない `pilot_budget.py` などの file）、long-horizon-pilot の単体試験と `test-launcher-refusals: ok (7 refusals, cargo not started)` |
| 検査 | `cargo clippy --workspace -- -D warnings` | exit 0 |
| 検査 | `cargo fmt --all -- --check` | exit 0 |
| 範囲 | 計画の check 2（`sh "$CELERIS_WU_SCOPE_PATHS"` の path を許す 5 つの path と照らす） | exit 0。変えた file は 4 つ（ADR・この記録・driver.py・test_driver_standin.py） |
| 変えないもの | `git diff --name-only $CELERIS_WU_BASE HEAD -- control-ts crates tests/fixtures/long-horizon scripts/dev/goal-loop-eval scripts/dev/long-horizon-pilot/pilot_gate.py scripts/dev/long-horizon-pilot/test_driver_usage.py <承認 approval-item5.json> <runbook.md> \| wc -l` | `0` |

commit（件名）:
- goal-loop standin: ADR 2026-12-07-goal-loop-real-llm-loop に付記 2026-12-09（unit standin）を書く
- goal-loop standin: driver の人の代役に strategy-approve-v2 と no_progress: の答えを足す
- goal-loop standin: 記録 standin.md に実装前 brief と結論を書く
- goal-loop standin: 記録 standin.md に証拠と未解決を書く
- goal-loop standin: 代役の記録を ops に一本化し、v1 の無い試行では読まない（範囲外の test_driver_usage.py を戻す）
- goal-loop standin: 記録 standin.md を attempt 2 の形に書き直す

## 未解決
1. **一時 daemon では確かめていない。** 許可の API（`POST /authority/grants`、根拠 decision）が `no_progress:` の問いを `pc/resume/question` で再開させること、
   v2 の承認の後に試行 2 の root が起票されることは、偽の api の単体試験だけで確かめた。stub の 9b の経路の E2E は並行の unit standin-e2e が行う。
2. `test-affected.sh` の long-horizon-pilot の単体試験の一覧（`test_driver_usage.py` 等）に `test_driver_standin.py` と `test_copy_goal_grader.py` が無い。
   この unit の範囲外なので足していない（『提案』）。
3. 規則 1 は両 arm で答える（目的の文が arm を限らないため）。old arm では CoS が v2 を出すことは見込みにくいが、出れば代役が答える。
4. 開始時の戦略 v1 の無い試行（C11 以外）では、`no_progress:` の問いにも op `no_progress_unanswered` を書かない（v1 の無い試行では代役が働かない）。
   その試行の `end=blocked` の理由は、従来どおり controller の判断の記録（ops の記録の `rules`）で読む。

## 提案
- `scripts/dev/test-affected.sh` の long-horizon-pilot の単体試験の一覧に `test_driver_standin.py` と `test_copy_goal_grader.py` を足す（pilot の driver の変更で流れるようにする）。
