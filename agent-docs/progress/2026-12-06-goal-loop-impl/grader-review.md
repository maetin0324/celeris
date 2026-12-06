---
title: goal-loop 8 WU grader-review（ADR D2: strategy root の final review の goal_grader）
tasks: [01M94RJWH9PB5WQJCKZ2NXWCDQ]
status: done
updated: 2026-12-06
---
# WU grader-review

ADR [2026-12-06-goal-loop-controller-holder](../../adr/2026-12-06-goal-loop-controller-holder.md) の D2 の実装。基準は `$CELERIS_WU_BASE`。
変えた path は WU の範囲（`crates/task-dispatch/`・`crates/celeris/src/config`・この dir）だけ。`health_review/`・`dispatcher/worker_finish.rs`・
`scripts/dev/goal-loop-eval/`・`crates/task-core/migrations/`・`crates/task-core/`・`crates/task-ops/`・`crates/campaign/` の差分は 0。

## 変えた file

- `crates/task-dispatch/src/review/goal_grader.rs`（新規）: 置き場の名前（`goal-grader/<outcome id>/bundle.json`・`verdict.json`・`result.json`）、
  結果の型 `GoalGraderResult`（`celeris.goal-grader-result/1`）、`reason_code` の値、`GoalGrader::for_task`・`judge`・`persist`。
  - `for_task`: 案件の root（親の無い task）で、strategy root（`task_core::strategy_reads::strategy_task_creates` に戦略の参照）か controller の root
    （snapshot の `controller_key` が `outcome:` で始まる）だけに付ける。Outcome と root の記録は controller と同じ `task_ops::project_snapshot::build`
    （承認済みの Roadmap を優先）から読む。2 つ目の読み方は作らない（`project_resume.rs`・`task_ops::roadmap` と同じ、mode off の文脈で build する形）。
    候補は今の Outcome のうち、root が名指す（起票時の `outcome_ids`）か acceptance の文を全部含むもの。設定の script が無ければ付けない。
  - `judge`: 束も判定も無い Outcome は行を作らない。片方だけ → `rejected`（`bundle_missing`・`verdict_missing`）。
    `python3 -I <script> check-verdict --root <base> --bundle <bundle> <verdict>` を 60 秒の上限で実行（exit≠0 → `verdict_rejected`、timeout → `timeout`、
    起動できない → `spawn_failed`）。goal の一致（`negative.py` の `goal_mismatch` と同じ条件を受け入れ条件の文の集合で比べる）→ 違えば `goal_mismatch`。
    `achieved` が真 → `reached`、偽 → `not_reached`（reached でない受け入れ条件の id）。`<base>` は final review の作業ツリー（無ければ review の作業場所、
    repo の無い task は root の成果物 dir）。
  - `persist`: 判定の適用のときに `result.json` を書き、`ArtifactProduced{run_id: review の run id, declared: false}` を返す。
- `crates/task-dispatch/src/review.rs`: `ReviewExtras.goal_grader`、`CommandCheckRecord.goal_grader`、`review_task` の最後で `judge` して
  `command_checks` に足す（`verdicts` に足さない＝合否・repair・`ReviewBlocked` に入れない）。`command_check_events`（`ReviewCommandChecked` と
  `persist` の event）、`aggregate_summary`（集約 run の `summary.md` の判定を関数に移した。`review_task` の行の閾値のため）。
- `crates/task-dispatch/src/dispatcher/review_spawn.rs`: free fn `goal_grader_for`（`Dispatcher` の method にしない）で組んで `ReviewExtras` に渡す。
  `research` の判定を struct の欄に寄せた（`spawn_review` の行の閾値のため）。
- `crates/task-dispatch/src/dispatcher/review_verdict.rs`: `command_check_events` の event を verdict と同じ events（同じ tx）に入れる。
- `crates/task-dispatch/src/dispatcher/execution_config.rs`（新規）と `dispatcher.rs`: `ExecutionConfig` を `dispatcher.rs` から子 module に移し
  （中身は同じ、`dispatcher::ExecutionConfig`・`MAX_PARALLEL_WORK_UNITS_CAP` の path は `pub use` で同じ）、欄 `goal_grader_script: Option<PathBuf>`
  （既定 `None`）を足した。
- `crates/celeris/src/config/{dispatch,mod,tests}.rs`: `[review] goal_grader_script`（任意、絶対 path だけ）を `ExecutionConfig.goal_grader_script` に写す。
  本番 config には書かない（欄が無ければ goal_grader は付かない＝D5 の fail-closed）。
- `crates/task-dispatch/Cargo.toml`: tokio の `process`。`dispatcher/tests/review_check_wins.rs`・`review/tests.rs`: `CommandCheckRecord` の新しい欄。

### 設定の欄の置き場（ADR D2 の「dispatch の config の任意の欄 1 つ」）

`DispatchConfig` に欄を足すと、全欄を列挙して組む `crates/campaign/src/dagbench/celeris_side.rs` を変えることになり、WU の範囲の外になる
（前の run の範囲 check の不合格の原因）。`campaign` は `ExecutionConfig` を `..Default::default()` で組むので、欄は `ExecutionConfig` に置いた
（`[sessions] continuation_resume` も同じ形で持つ）。`dispatcher.rs` は source-size の上限（comparison 2012 行）にあり欄を足せないので、
`ExecutionConfig` を同じ module の子 file に移した。

## 試験（接頭辞 `goal_grader_`）

`cargo nextest run -p task-dispatch -p celeris goal_grader` → 11 passed（task-dispatch 10・celeris 1）。

| 試験 | 示すこと |
|---|---|
| `goal_grader_positive_example_is_reached` | 子 3 の examples/positive → reached、exit 0・achieved・goal 一致・sha256 |
| `goal_grader_c08_unmet_is_not_reached_with_the_items` | C08 の cited 判定 → not_reached、not_reached = o1〜o4 |
| `goal_grader_self_grading_is_rejected` | grader.actor を implementers にした判定 → rejected・verdict_rejected（exit 1） |
| `goal_grader_missing_citations_are_rejected` | C08 の uncited 判定（出典の欠け）→ rejected・verdict_rejected |
| `goal_grader_goal_mismatch_is_rejected` | 別 Outcome の置き場・条件の文の違い → rejected・goal_mismatch |
| `goal_grader_missing_files_make_no_row_or_a_rejected_row` | 両方無い → 行なし、束だけ無い → bundle_missing |
| `goal_grader_records_in_command_checks_without_changing_the_review_verdict` | 未達でも verdicts は合格のまま、行は command_checks だけ、persist の file・sha256・`ArtifactProduced` |
| `goal_grader_result_names_and_fields_follow_the_adr_layout` | 結果の name と欄（JSON の往復） |
| `goal_grader_is_not_attached_without_a_strategy_reference` | strategy の参照の無い root には付かない |
| `goal_grader_is_attached_to_a_strategy_root_only_with_the_script_setting` | 設定が無ければ付かない、親を持つ task に付かない、候補は acceptance を含む Outcome だけ |
| `goal_grader_script_is_optional_and_must_be_absolute`（celeris） | 欄は任意、相対 path は拒否 |

守る不変条件と既存の試験で検出できない理由: 今までの試験は final review に grader の条件が無いことを前提にしていて、記録の有無も中身も検出できない。

## B の試作から取り込んだ部分と取り込まなかった部分

- 取り込んだ: `review/goal_grader.rs` の置き場、`GoalGrader::for_task` で組み `ReviewExtras` で渡す形、`strategy_task_creates` で strategy root を判定、
  `python3 -I <script> check-verdict --root --bundle` の呼び方、判定の items から reached でない id を拾う処理。
- 取り込まなかった: env の入口 `CELERIS_PROTO_GOAL_GRADER`・`CELERIS_PROTO_GOAL_GRADER_ROOT`（ADR D2: 設定の欄だけ）、
  `review_limits::stop_on_grader`（`ReviewBlocked` で止める。ADR D2: 合否に入れない）、`Verdict` を足す形（`ReviewVerdict` を書かない）、
  成果物 dir 直下の `grader-bundle.json`・`grader-verdict.json`（ADR の Outcome ごとの置き場にした）、不合格の理由に戦略の次の版を書く処理
  （次の行動は controller の D3）。試作に timeout が無かったので 60 秒の上限を足した。

## 検査（提出時の HEAD で実行）

基準は `$CELERIS_WU_BASE`（health の基準は `git merge-base HEAD main`）。

| 検査 | 結果 |
|---|---|
| `bash scripts/dev/test-affected.sh` | exit 0。repo-health verdict=pass（fail_grade 0・new 0・worsened 0）、crate celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch、4073 passed・11 skipped、script bundle の SKIP 0 件 |
| `cargo clippy --workspace -- -D warnings` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo nextest run -p task-dispatch -p celeris goal_grader` | 11 passed |
| WU の範囲 check（計画の cmd） | exit 0（範囲外の path なし） |
| `git diff --stat $CELERIS_WU_BASE -- crates/task-dispatch/src/health_review crates/task-dispatch/src/dispatcher/worker_finish.rs scripts/dev/goal-loop-eval crates/task-core/migrations` | 差分 0 |
| `grep -rn 'CELERIS_PROTO_GOAL_GRADER\|stop_on_grader' crates/` | 0 件 |

前の run の不合格（範囲 check で task-core・task-ops・campaign が範囲外、repo-health の size で dispatcher module・dispatcher.rs・
Dispatcher の method 数・campaign/dagbench の増加）は、上の「変えた file」と「設定の欄の置き場」の形にして直した。

## 未解決・申し送り

- snapshot-reach（D1）への申し送り: 結果は `ReviewCommandChecked`（`criterion_idx` は goal_grader の番号、`cmd` の path に Outcome の id）と
  同じ `run_id` の `ArtifactProduced`（name `goal-grader/<o>/result.json`、欄は上の `GoalGraderResult`）。結果の型は WU の範囲の制約で
  `task_dispatch::review::goal_grader` に置いた。task-ops の snapshot は task-dispatch に依存できないので、読む側が task-core に型を置くなら、
  integrate-core の後に書く側をその型に寄せる（同じ形の定義を 2 つ残さない）。
- root の Outcome の候補の式（名指す・acceptance を全部含む）は D1 の `root_delivers` と同じ形なので、integrate-core で 1 つにまとめる。
- `for_task` は review のたびに snapshot を作る。設定の欄が無い daemon（本番）では作らない。
