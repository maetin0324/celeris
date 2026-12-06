---
title: goal-loop 8 WU grader-review（ADR D2: strategy root の final review の goal_grader）
tasks: [01M94RJWH9PB5WQJCKZ2NXWCDQ]
status: running
updated: 2026-12-06
---
# WU grader-review

ADR [2026-12-06-goal-loop-controller-holder](../../adr/2026-12-06-goal-loop-controller-holder.md) の D2 の実装。基準は `$CELERIS_WU_BASE`。

## 変えた file

- `crates/task-core/src/goal_grader.rs`（新規）: 置き場の名前（`goal-grader/<outcome id>/bundle.json`・`verdict.json`・`result.json`）、
  `celeris.goal-grader-result/1` の型 `GoalGraderResult`、`reason_code` の値、`verdict_ref`。書く側（dispatcher）と読む側（snapshot-reach の D1）が
  同じ定義を使うための module。`lib.rs` に `pub mod goal_grader;`。
- `crates/task-ops/src/project_snapshot.rs`: Outcome の読み口を `current_outcomes`（承認済みの Roadmap を優先、無ければ依頼文の block）と
  `launch_root_metas` に切り出し、`build` もそれを使う（2 つ目の読み方を作らない）。`grader_outcomes`: 案件の root で strategy root か
  controller の root（`outcome:` の key）だけに、名指す・acceptance を全部含む Outcome を返す。
- `crates/task-dispatch/src/review/goal_grader.rs`（新規）: `GoalGrader::for_task`・`judge`（check-verdict を 60 秒の上限で実行、
  goal の一致を文の集合で比較、achieved・not_reached）・`persist`（`result.json` を書き `ArtifactProduced{declared:false}` を返す）。
- `crates/task-dispatch/src/review.rs`: `ReviewExtras.goal_grader`、`CommandCheckRecord.goal_grader`、`review_task` の最後で judge して
  `command_checks` に足す（`verdicts` には足さない）。
- `crates/task-dispatch/src/dispatcher/review_spawn.rs`（組み立て）、`review_verdict.rs`（`persist` の event を同じ events に足す）、
  `dispatcher.rs`（`DispatchConfig.goal_grader_script` と再読み込み）、`crates/celeris/src/config/{dispatch,mod}.rs`（`[review] goal_grader_script`、
  絶対 path の検査）、`Cargo.toml`（tokio の `process`）、DispatchConfig を組む試験と campaign に `goal_grader_script: None`。

## 試験（接頭辞 `goal_grader_`）

`cargo nextest run -p task-dispatch -p task-core -p task-ops -p celeris goal_grader` → 10 passed（提出時の HEAD で未再実行）。

| 試験 | 示すこと |
|---|---|
| `goal_grader_positive_example_is_reached` | 子 3 の examples/positive → reached、exit 0・achieved・goal 一致・sha256 |
| `goal_grader_c08_unmet_is_not_reached_with_the_items` | C08 の cited 判定 → not_reached、not_reached = o1〜o4 |
| `goal_grader_self_grading_is_rejected` | grader.actor を implementers にした判定 → rejected・verdict_rejected（exit 1） |
| `goal_grader_missing_citations_are_rejected` | C08 の uncited 判定 → rejected・verdict_rejected |
| `goal_grader_goal_mismatch_is_rejected` | 別 Outcome の置き場・条件の文の違い → rejected・goal_mismatch |
| `goal_grader_missing_files_make_no_row_or_a_rejected_row` | 両方無い → 行なし、束だけ無い → bundle_missing |
| `goal_grader_records_in_command_checks_without_changing_the_review_verdict` | 未達でも verdicts は合格のまま、行は command_checks だけ、persist の file と sha256 |
| `goal_grader_is_not_attached_without_a_strategy_reference` | strategy の参照の無い root には付かない |
| `goal_grader_is_attached_to_a_strategy_root_only_with_the_script_setting` | 設定が無ければ付かない、親を持つ task に付かない、候補は acceptance を含む Outcome だけ |
| `goal_grader_script_is_optional_and_must_be_absolute`（celeris） | 欄は任意、相対 path は拒否 |
| `goal_grader_names_follow_the_adr_layout`（task-core） | name・verdict_ref・JSON の往復 |

## B の試作から取り込んだ部分と取り込まなかった部分

- 取り込んだ: `review/goal_grader.rs` の置き場、`GoalGrader::for_task` で組み `ReviewExtras` で渡す形、`strategy_task_creates` で strategy root を判定、
  `python3 -I <script> check-verdict --root --bundle` の呼び方、判定の items から reached でない id を拾う処理。
- 取り込まなかった: env の入口 `CELERIS_PROTO_GOAL_GRADER`・`CELERIS_PROTO_GOAL_GRADER_ROOT`（ADR D2: 設定の欄だけ）、
  `review_limits::stop_on_grader`（`ReviewBlocked` で止める。ADR D2: 合否に入れない）、`Verdict` を足す形（`ReviewVerdict` を書かない）、
  成果物 dir 直下の `grader-bundle.json`・`grader-verdict.json`（ADR の Outcome ごとの置き場にした）、不合格の理由に戦略の次の版を書く処理
  （次の行動は controller の D3）。timeout が無かったので 60 秒の上限を足した。

## 未解決（次の run）

- `bash scripts/dev/test-affected.sh` が exit 1（2 回目、run の成果物 logs/test-affected-2.log）: repo-health の size.responsibility-growth が
  fail_grade 5（new 1・worsened 4）。1 回目の 7 件のうち `review_task`・`spawn_review`・`on_review_finished` の増加は直した
  （`ReviewCommandChecked` の map を `review::command_check_events` に、集約 run の `summary.md` の判定を `review::aggregate_summary` に、
  goal_grader の組み立てを `goal_grader_for` に移し、`research` を struct の欄に寄せた）。残り: (a) `Dispatcher` の method 数 375（`goal_grader_for` を
  method にしたため。review_spawn.rs の free fn にする）、(b) `dispatcher.rs` の file 2017（comparison 2012）と `dispatcher` module の合計、
  (c) `campaign/dagbench` module の合計（`DispatchConfig` の欄 `goal_grader_script` を足した行）。(b)(c) は欄の置き方を決め直す
  （増やせないなら理由と人の判断の要否を記録）。health で止まったので crate の試験・web の検査は走っていない。
- snapshot-reach への申し送り: 結果は `ReviewCommandChecked`（`criterion_idx` は goal_grader の番号、`cmd` の path に Outcome の id）と
  同じ `run_id` の `ArtifactProduced`（name `goal-grader/<o>/result.json`）。読む側は `task_core::goal_grader` の名前と型を使う。
  root の Outcome の候補の式（名指す・acceptance を全部含む）は `root_delivers` と同じなので、integrate-core で 1 つにまとめる。
