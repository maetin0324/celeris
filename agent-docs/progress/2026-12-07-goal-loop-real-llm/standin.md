---
title: standin — driver の人の代役に strategy-approve-v2 と no_progress: の答えを足す
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-09
completed: 2026-12-09
---
# standin（WU）

完了日: 2026-12-09

基準は `$CELERIS_WU_BASE`（task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` の先端。段 rerun-prep の統合の後）。
人の指示（rmaeda、2026-12-09 20:05Z「driver を直してから流す」、[rerun-prep.md](rerun-prep.md) の『提案』の案 (a)）による。
実 LLM（`--harness config`）は流していない。本番に触れていない。runbook は並行の unit standin-e2e が書き直す（この unit は変えていない）。

## 結論
- ADR [2026-12-07-goal-loop-real-llm-loop.md](../../adr/2026-12-07-goal-loop-real-llm-loop.md) に付記『付記 2026-12-09（unit standin）』を書いた（代役の 2 つの規則、
  raw の op の形、人手の介入の数え方）。commit は実装より前。
- `scripts/dev/long-horizon-pilot/driver.py` に 2 つの答えを足した。
  - `serve_strategy_v2`（`wait_end` の巡回、両 arm）: 案件の open の `strategy-approve-v2` の問いの sha256 の v2 の文書を op `strategy_v1` の v1 と照らし
    （`strategy_v2_refusal`）、合うときだけ `POST /api/v1/decisions/<id>/answer`（approve）で答えて op `strategy_v2` を書く。合わなければ op
    `strategy_v2_unanswered`（decision_id・reason）を 1 回書く。
  - `serve_no_progress`（new の arm の `blocked` の終える判定の前）: `no_progress:` の問いより前に `pc/review-failed/strategy-next` か
    `pc/grader-not-reached/strategy-next` が試行 2 の root（`outcome:<o>:2`）を起票したときだけ、人の許可（`POST /authority/grants`、question_key、
    根拠は人が approve した v2 の決定）で答えて op `no_progress_answer`（utc・key・decision_id・option `resume`）を書き、`coalesce_secs` + 5 秒は
    `end=blocked` にしない。それ以外は op `no_progress_unanswered`（key・reason）を 1 回書く。
  - ops の記録（`ops/<trial>.json`）に `standin`（答えた数・答えない数・時刻、`counted_in_human_interventions: false`）を足した。facts は変えていない。
- 試験 `scripts/dev/long-horizon-pilot/test_driver_standin.py`（14 件、LLM 0、一時 sqlite・偽の api）を足した。

## 実装前 brief
1. 根本原因: driver の人の代役は `strategy-approve-v1`（setup）と `reach_record:` にだけ答える。9b の経路では v2 の承認が来ないと試行 2 の root が起票されず、
   起票の後の規則 1b の `pc/no-progress` で phase が `blocked` になると `wait_end` が直ちに `end=blocked` で終える（[rerun-prep.md](rerun-prep.md) の未解決 1・2）。
2. 責務 owner: 人の代役は `driver.py` の `Trial`（`setup_strategy_v1`・`serve_reach_records`・`wait_end`）。controller の規則ではない。
3. 既存の再利用先: `artifact_bytes`（sha256 で成果物を探す。`find_artifact` に分けて、setup は今までどおり die）、`find_action`、判断の記録の規則の名の読み
   （`collect` の式を `rule_of` に出して両方で使う）、`api_status`、到達の記録の猶予（`coalesce_secs` + 5）。答え方は E2E の人の答え（v2 は
   `task_ops::decision::answer` = `POST /decisions/<id>/answer`、`no_progress:` は `goal_loop_impl_e2e` の question_key つきの許可）に合わせた。
4. 選択肢: `no_progress:` の答え方を (i) question_key つきの許可（根拠は v2 の承認の決定）、(ii) 案件の chat に人の発言を置いて根拠にする、(iii) controller の
   wake だけ、で考えた。(ii) は CoS chat run（LLM の費用）を起こし、(iii) は Rust の `pc/resume/question`（`authority_answered`）を満たさない。(i) を採った。
   API は根拠 `human_operation` を断るので、根拠は人が approve で答えた `strategy-approve-v2` の決定にした（`source_problem` の decision の検査を通る）。
5. 新しい状態・分岐・fallback・port: driver の memory の `standin_v2`・`standin_np`（同じ問いに 1 回だけ答えるための記録。`reach_records` と同じ）と
   `last_answer_at`（猶予）。daemon・DB・controller の状態は足さない。
6. 撤去対象: 無し（旧い経路を置き換えない。`artifact_bytes` の探す処理は `find_artifact` に移した）。
7. 不変条件: 条件を満たす v2 にだけ approve、満たさない v2・試行 2 の root より前の `no_progress:` には答えない、答えた後の猶予の間は `end=blocked` にしない、
   同じ問いに 2 回答えない、driver.py に C11 の answer token が無い（`test_driver_standin.py`）。controller の規則・control-ts・crates・C11 の fixtures・
   承認・`pilot_gate.py`・`check_outcome.py`・評価器の prompt の差分 0（下の範囲の確認）。

## 試験が守る不変条件（既存の試験で検出できない理由）
- 既存の `test_driver_usage.py` の代役の試験は `reach_record:` だけを見る。stub の C11 new（`test-strategy-root-stub.sh`）は 1 つ目の root で到達し、9b の経路・
  v2 の承認・`no_progress:` を通らない。`test_driver_standin.py` は、承認する 1 件、答えない 4 件（selected が同じ・反証の evidence が無い・rejected_by が空・
  sha256 が違う）、他の案件と answered の決定を読まない 1 件、`no_progress:` に答える 1 件と答えない 2 件（strategy-next の root より前、別の規則か failed の効果の
  root 2）、偽の時計で `wait_end` が猶予の間に `end=blocked` で終えないこと・猶予の後は終えること・答えなければ直ちに終えること、answer token の不在を確かめる。
- `test_driver_usage.py` の `TrialEnd`・`QuietInFlight` の `Trial` の組み立てに `serve_strategy_v2`・`serve_no_progress` の差し替えと `last_answer_at` を足した
  （`serve_reach_records` の差し替えと同じ。終わり方だけを見る試験で、assert は変えていない）。

## 証拠（提出時の HEAD で実行）
